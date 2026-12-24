//! Engine-owned spell casting, target-group, modal, kicker, resource-backed,
//! and announcement-plan helpers for `DecisionSession`.
use super::super::{
    DecisionSession,
    cast_variants::{compound_groups, required_picks, target_requirements},
    is_mana_payment_error,
    mana_solver::{
        additional_cost_is_kicked, build_spend_vec, max_affordable_x_checked_with_policy,
    },
    target_search::{NativePlanSearch, NativeTargetPlan, grouped_native_picks, quote_targets},
    truncate_utf8_bytes,
    types::*,
};
use crate::{
    actions::TimingError,
    activated::{CostExileZone, ExtraActivationCost, ObjectDemand, object_payment},
    characteristics::{
        AdditionalCostScale, EvaluatedCharacteristics, KeywordAbility, ObjectCharacteristics,
        SpellCostModifier, SpellDiscount, StaticContinuousAbility,
    },
    effects::{EffectError, SpellRestrictedSpendFlags},
    game::{GameCommand, GameError},
    mana::{
        CastMode, CastResource, CastingPayment, HybridSide, ManaCost, ManaPayment, ManaSpendPolicy,
        ManaType, RestrictedManaSpend, SpliceChoice,
    },
    object_identity::{ObjectId, ObjectZone},
    priority::SeatId,
    program::{
        AdditionalCastCost, BodyTarget, CardType, CastReduction, ConditionalCastCost,
        ExecutableBody, ExileAction, GraveyardSelfCast, Instruction, ModalUniqueness,
        MultiTargetSpec, ObjectFilter, ObjectFilterFlags, Program, ProgramKind,
        SelfFlashPermission, SingleTargetKind, SpellTargetShape, TargetBound, TargetPayment,
        TargetSlotRelation, TargetZone, ValueExpr,
    },
    targets::{TargetRef, TargetSearch, TargetSearchSlot, TargetSearchStep},
};
use spellwake_contracts::RulesInteger;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Default)]
pub(crate) struct GroupPrice<'a> {
    pub target_filter: Option<(&'a ObjectFilter, bool)>,
    pub mode_slots: &'a [(u8, bool)],
    pub intent: Option<&'a CastIntent>,
    pub additional: &'a [AdditionalCostChoice],
    pub gift_recipient: Option<SeatId>,
    pub x: Option<u32>,
    pub use_alternative: bool,
}

impl GroupPrice<'_> {
    pub(crate) fn pays(&self, cost: TargetPayment) -> bool {
        match cost {
            TargetPayment::Gift => self.gift_recipient.is_some(),
            TargetPayment::Kicker(index) => self
                .additional
                .iter()
                .any(|a| usize::from(a.index) == index && a.times > 0),
        }
    }
}

pub(crate) fn target_capacity(session: &DecisionSession<'_>, count: usize) -> bool {
    if count <= MAX_DECISION_ITEMS {
        return true;
    }
    session.record_capacity_exceeded();
    false
}

pub(crate) fn program_mana_cost(prog: &Program) -> ParsedManaCost {
    match &prog.kind {
        ProgramKind::Permanent(def) => def
            .casting_cost
            .as_ref()
            .map(|mc| ParsedManaCost::from_native(mc, &prog.hybrid_symbols, prog.x_mana_symbols))
            .unwrap_or_default(),
        ProgramKind::Spell(def) => {
            ParsedManaCost::from_native(&def.cost, &prog.hybrid_symbols, prog.x_mana_symbols)
        }
    }
}

pub(crate) fn object_mana_cost(native_prog: Option<&Program>) -> ParsedManaCost {
    native_prog.map(program_mana_cost).unwrap_or_default()
}

pub(crate) fn object_cost_text(native_prog: Option<&Program>) -> String {
    native_prog
        .map(|p| {
            let mc = program_mana_cost(p);
            if mc.total() == 0 && !mc.has_x && mc.hybrid.is_empty() {
                String::new()
            } else {
                mc.format_mana_text()
            }
        })
        .unwrap_or_default()
}

pub(crate) fn commander_tax_generic(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
) -> u32 {
    if zone != ObjectZone::Command {
        return 0;
    }
    let game = session.state.execution();
    let Some(card_id) = game.window().cards().get(source).and_then(|c| c.card_id()) else {
        return 0;
    };
    let Some(record) = game.commander_record(card_id) else {
        return 0;
    };
    rules_int_to_u32(record.command_zone_casts()).saturating_mul(2)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_casting_payment(
    session: &DecisionSession<'_>,
    use_alternative: bool,
    payment: Option<&NativePayment>,
    resources: &[NativeCastResource],
    additional: &[AdditionalCostChoice],
    intent: Option<&CastIntent>,
    face: Option<CastFace>,
    adventure: bool,
    hybrid_choices: &[HybridSide],
    chosen_x: Option<u32>,
    gift_recipient: Option<SeatId>,
) -> CastingPayment {
    let mut out = CastingPayment {
        use_alternative,
        adventure,
        hybrid_choices: hybrid_choices.to_vec(),
        chosen_x: chosen_x.map(|x| i64::from(x).into()),
        gift_recipient,
        ..CastingPayment::default()
    };
    if let Some(f) = face {
        f.apply_to_payment(&mut out);
    }
    if let Some(p) = payment {
        if !p.payment.spend.is_empty() || !p.payment.from_lots.is_empty() {
            out.mana = Some(p.payment.clone());
        }
        out.restricted_mana.clone_from(&p.restricted_mana);
        out.exile_cast_type = p.exile_cast_type;
        out.graveyard_permission = p.graveyard_permission;
        out.alternative_cost_source = p.alternative_cost_source;
        out.use_granted_flashback = p.use_granted_flashback;
    }
    for &r in resources {
        match r {
            NativeCastResource::Resource(res) => out.objects.push(res),
            NativeCastResource::Splice { card, target } => out.splice.push(SpliceChoice {
                card,
                target,
                extra_targets: Vec::new(),
            }),
        }
    }
    for choice in additional {
        if choice.times > 0 {
            out.additional
                .insert(usize::from(choice.index), i64::from(choice.times).into());
        }
    }
    if let Some(intent) = intent {
        if let Some(src) = intent.life_source {
            out.static_optional_life.insert(src);
        }
        for &src in &intent.extra_life_sources {
            out.static_optional_life.insert(src);
        }
        if let (Some(src), Some(amt)) = (intent.counter_source, intent.counter_mana) {
            out.static_optional_mana.insert(src, i64::from(amt).into());
        }
        for &(src, amt) in &intent.extra_counter_payments {
            out.static_optional_mana.insert(src, i64::from(amt).into());
        }
        if let Some(seat) = intent.assistant_seat {
            out.assist_player = Some(seat);
        }
        if let Some(ct_label) = &intent.creature_type
            && let Some(ct_id) = session
                .state
                .execution()
                .creature_vocabulary()
                .resolve_label(ct_label)
        {
            out.chosen_creature_type = Some(ct_id);
        }
        out.open_mana_window = intent.open_mana_window;
        if intent.open_mana_window {
            out.mana = None;
        }
    }
    out
}

pub(crate) fn fixed_ordered_slots(program: Option<&Program>) -> bool {
    let Some(Program {
        kind: ProgramKind::Spell(def),
        ..
    }) = program
    else {
        return false;
    };
    def.modes.is_none()
        && def.body.target.multi_target().is_some_and(|spec| {
            spec.slots.len() >= 2
                && spec.division_slot.is_none()
                && spec.slots.iter().all(|s| {
                    s.min == TargetBound::Fixed(1)
                        && s.max == TargetBound::Fixed(1)
                        && s.per_player.is_none()
                        && s.chooser.is_none()
                })
        })
}

pub(crate) fn kicker_changes_targets(prog: &Program) -> bool {
    let ProgramKind::Spell(spell) = &prog.kind else {
        return false;
    };
    if matches!(
        spell.body.unpaid_target_bounds,
        Some((TargetPayment::Kicker(_), ..))
    ) {
        return true;
    }
    spell.body.target.multi_target().is_some_and(|spec| {
        spec.slots.iter().any(|s| {
            matches!(
                s.min,
                TargetBound::KickerCount { .. } | TargetBound::Dynamic(_)
            ) || matches!(
                s.max,
                TargetBound::KickerCount { .. } | TargetBound::Dynamic(_)
            )
        })
    })
}

fn fixed_division(program: &Program) -> Option<(bool, CastDivision)> {
    division_for_price(program, None)
}

fn division_for_price(program: &Program, x: Option<u32>) -> Option<(bool, CastDivision)> {
    let ProgramKind::Spell(def) = &program.kind else {
        return None;
    };
    let body = &def.body;
    let (slots, amount, limit) = if let BodyTarget::MultiTarget(spec) = &*body.target {
        let [slot] = spec.slots.as_slice() else {
            return None;
        };
        if !spec.constraints.is_empty()
            || spec.scale_additional_cost_beyond_first
            || slot.per_player.is_some()
            || slot.per_player_condition.is_some()
            || !slot.relations.is_empty()
            || !matches!(slot.min, TargetBound::Fixed(0..=1))
        {
            return None;
        }
        let (0, n) = spec.division_slot.as_ref()? else {
            return None;
        };
        let maximum = match slot.max {
            TargetBound::Fixed(v) => usize::from(v),
            TargetBound::AnyNumber => usize::MAX,
            TargetBound::ChosenX => x? as usize,
            _ => return None,
        };
        (true, n, maximum)
    } else {
        let n = body.target_division_expr()?;
        let (min, max) = body.permanent_target_bounds()?;
        if min > 1 {
            return None;
        }
        (false, n, max)
    };
    let total = match amount {
        ValueExpr::Literal(n) if n.is_positive() => n.clone(),
        expr if expr.is_chosen_x() => i64::from(x?).into(),
        _ => return None,
    };
    let maximum = u16::try_from(
        limit
            .min(MAX_DECISION_ITEMS)
            .min(total.to_usize().unwrap_or(usize::MAX)),
    )
    .ok()?;
    (maximum > 0).then_some((
        slots,
        CastDivision {
            total,
            maximum,
            require_one_of: Vec::new(),
        },
    ))
}

#[derive(Default)]
pub(crate) struct TargetPrice {
    pub identity: bool,
    pub life_per_target: bool,
    pub mana_per_target: bool,
}

pub(crate) fn target_price(
    program: &Program,
    current: &EvaluatedCharacteristics,
    filtered: bool,
) -> TargetPrice {
    let mut price = TargetPrice {
        identity: !filtered
            && program.cast_reductions.iter().any(|r| {
                matches!(
                    r,
                    CastReduction::IfTargets { .. }
                        | CastReduction::ManaDiscount {
                            if_targets: Some(_),
                            ..
                        }
                        | CastReduction::Increase {
                            if_targets: Some(_),
                            ..
                        }
                )
            }),
        ..Default::default()
    };
    for rule in program
        .continuous
        .as_deref()
        .into_iter()
        .chain(&program.additional_battlefield_abilities)
        .chain(
            current
                .objects
                .values()
                .flat_map(|o| o.active_battlefield_rules()),
        )
    {
        let StaticContinuousAbility::CostModifier { modifier, .. } = rule else {
            continue;
        };
        match modifier {
            SpellCostModifier::AdditionalExtraCost {
                filter,
                cost,
                scale,
                is_activation: false,
                ..
            } => {
                let (first, second) = filter.clauses();
                price.identity |= std::iter::once(first)
                    .chain(second)
                    .any(|clause| clause.flags.contains(ObjectFilterFlags::TARGETS_SOURCE));
                if *scale == AdditionalCostScale::PerTarget {
                    if matches!(**cost, ExtraActivationCost::PayLife(_)) {
                        price.life_per_target = true;
                    } else {
                        price.identity = true;
                    }
                }
            }
            SpellCostModifier::Increase {
                matching, amount, ..
            }
            | SpellCostModifier::Discount {
                matching, amount, ..
            } => {
                price.identity |= matching.target_shape != SpellTargetShape::Any;
                price.mana_per_target |= matches!(amount, SpellDiscount::PerTarget(_));
            }
            SpellCostModifier::IncreaseMana { matching, .. }
            | SpellCostModifier::DiscountMana { matching, .. }
            | SpellCostModifier::DiscountHalfGeneric { matching, .. } => {
                price.identity |= matching.target_shape != SpellTargetShape::Any;
            }
            _ => {}
        }
    }
    price
}

pub(crate) fn describe_verified_slot_targets(
    session: &DecisionSession<'_>,
    evaluated: &EvaluatedCharacteristics,
    targets: &[TargetRef],
    slot_index: usize,
) -> String {
    if targets.is_empty() {
        return format!("Choose target {}", slot_index + 1);
    }
    if targets.iter().all(|t| matches!(t, TargetRef::Player(_))) {
        if targets
            .iter()
            .all(|t| matches!(t, TargetRef::Player(seat) if *seat != session.actor))
        {
            return "Choose an opponent".to_owned();
        }
        return "Choose a player".to_owned();
    }
    if targets.iter().all(|t| matches!(t, TargetRef::Stack(_))) {
        return "Choose a spell".to_owned();
    }
    if targets.iter().all(|t| matches!(t, TargetRef::Object(_))) {
        let mut all_creatures = true;
        let mut all_creatures_or_pw = true;
        let mut all_yours = true;
        let mut all_opponents = true;
        for t in targets {
            if let TargetRef::Object(id) = t
                && let Some(view) = evaluated.get(*id)
            {
                let is_creature = view.current_types.contains(&CardType::Creature);
                let is_pw = view.current_types.contains(&CardType::Planeswalker);
                all_creatures &= is_creature;
                all_creatures_or_pw &= is_creature || is_pw;
                all_yours &= view.controller == Some(session.actor);
                all_opponents &=
                    view.controller.is_some() && view.controller != Some(session.actor);
            } else {
                all_creatures = false;
                all_creatures_or_pw = false;
                all_yours = false;
                all_opponents = false;
            }
        }
        if all_creatures && all_yours {
            return "Choose a creature you control".to_owned();
        }
        if all_creatures && all_opponents {
            return "Choose a creature an opponent controls".to_owned();
        }
        if all_creatures {
            return "Choose a creature".to_owned();
        }
        if all_creatures_or_pw && all_opponents {
            return "Choose a creature or planeswalker an opponent controls".to_owned();
        }
        if all_yours {
            return "Choose a permanent you control".to_owned();
        }
        if all_opponents {
            return "Choose a permanent an opponent controls".to_owned();
        }
        return "Choose a permanent".to_owned();
    }
    "Choose a target".to_owned()
}

pub(crate) fn filter_targets_for_single_kind(
    session: &DecisionSession<'_>,
    kind: &SingleTargetKind,
    candidate_targets: &[TargetRef],
    limit: usize,
) -> Vec<TargetRef> {
    let cards = session.state.execution().window().cards();
    let object_zone = |id: ObjectId| cards.get(id).map(|c| c.zone());
    let battlefield = |t: &TargetRef| matches!(t, TargetRef::Object(id) if object_zone(*id) == Some(ObjectZone::Battlefield));
    let filtered = candidate_targets.iter().copied().filter(|t| match kind {
        SingleTargetKind::Player { opponents_only } => match t {
            TargetRef::Player(seat) => !*opponents_only || *seat != session.actor,
            _ => false,
        },
        SingleTargetKind::PlayerFiltered(_) => matches!(t, TargetRef::Player(_)),
        SingleTargetKind::Spell { .. } | SingleTargetKind::StackEntry(_) => {
            matches!(t, TargetRef::Stack(_))
        }
        SingleTargetKind::Object { zone, .. } => match t {
            TargetRef::Object(id) => {
                let obj_z = object_zone(*id);
                match zone {
                    TargetZone::Battlefield => obj_z == Some(ObjectZone::Battlefield),
                    TargetZone::OwnGraveyard | TargetZone::AnyGraveyard { .. } => {
                        matches!(obj_z, Some(ObjectZone::Graveyard(_)))
                    }
                    TargetZone::Exile { .. } => obj_z == Some(ObjectZone::Exile),
                    TargetZone::OwnGraveyardOrExile => {
                        matches!(obj_z, Some(ObjectZone::Graveyard(_) | ObjectZone::Exile))
                    }
                    _ => true,
                }
            }
            _ => false,
        },
        SingleTargetKind::AnyTarget(_) | SingleTargetKind::PermanentOrPlayer { .. } => {
            matches!(t, TargetRef::Player(_)) || battlefield(t)
        }
        SingleTargetKind::SpellOrPermanent { .. } => {
            matches!(t, TargetRef::Stack(_)) || battlefield(t)
        }
    });
    let mut matched = Vec::new();
    for target in filtered {
        if matched.len() >= limit {
            session.record_capacity_exceeded();
            break;
        }
        matched.push(target);
    }
    matched
}

fn body_candidates(
    session: &DecisionSession<'_>,
    body: &ExecutableBody,
    candidates: &[TargetRef],
    limit: usize,
) -> Vec<TargetRef> {
    let Some(kind) = SingleTargetKind::from_body_target(&body.target) else {
        return candidates.to_vec();
    };
    filter_targets_for_single_kind(session, &kind, candidates, limit)
}

pub(crate) struct FlatDomain {
    pub life_per_target: bool,
    pub minimum: usize,
    pub maximum: usize,
    pub targets: Vec<TargetRef>,
    pub requirements: Vec<Vec<TargetRef>>,
    pub required: Vec<TargetRef>,
}

impl FlatDomain {
    pub(crate) fn witnesses(&self) -> Vec<NativeTargetPlan> {
        let others: Vec<TargetRef> = self
            .targets
            .iter()
            .copied()
            .filter(|t| !self.required.contains(t))
            .collect();
        let mut witnesses = Vec::new();
        if self.minimum == 0 {
            witnesses.push(vec![Vec::new()]);
        }
        let least = self.minimum.max(self.required.len()).max(1);
        for size in least..=self.maximum {
            if self.maximum > 8 && size != least && size != self.maximum {
                continue;
            }
            let fill = size - self.required.len();
            let variants = if size == self.maximum && fill > 0 {
                others.len().div_ceil(fill)
            } else {
                1
            };
            for offset in 0..variants {
                let mut picks = self.required.clone();
                picks.extend((0..fill).map(|i| others[(offset * fill + i) % others.len()]));
                witnesses.push(vec![picks]);
            }
        }
        witnesses
    }

    pub(crate) fn slots(
        &self,
        session: &DecisionSession<'_>,
        evaluated: &EvaluatedCharacteristics,
    ) -> Vec<CastSlotOffer> {
        let compact = self.maximum > 8;
        let slots = if compact { 1 } else { self.maximum };
        (0..slots)
            .map(|index| CastSlotOffer {
                require_each_of: if index == 0 {
                    self.requirements.clone()
                } else {
                    Vec::new()
                },
                minimum: (index == 0 && (compact || self.minimum != self.maximum))
                    .then_some(self.minimum as u16),
                maximum: compact.then_some(self.maximum as u16),
                group: Some(0),
                tuples: Vec::new(),
                second_target_masks: Vec::new(),
                third_target_masks: Vec::new(),
                distinct_slots: false,
                division: None,
                ask: describe_verified_slot_targets(session, evaluated, &self.targets, index),
                targets: self.targets.clone(),
            })
            .collect()
    }
}

pub(crate) fn independent_activation_slots(
    session: &DecisionSession<'_>,
    source: ObjectId,
    body: &ExecutableBody,
    plan: &ManaPlan,
    candidates: &[TargetRef],
) -> Option<FlatDomain> {
    let post = if plan.taps.is_empty() {
        None
    } else {
        Some(session.resolve_post_tap_state(&plan.taps)?)
    };
    let game = post.as_deref().unwrap_or(session.state).execution();
    let legal = game.independent_activation_objects(session.actor, source, body)?;
    let targets: Vec<TargetRef> = candidates
        .iter()
        .copied()
        .filter(|t| legal.contains(t))
        .collect();
    let (minimum, maximum) = body.permanent_target_bounds()?;
    let maximum = maximum.min(targets.len());
    if maximum == 0 || minimum > maximum || targets.len() != legal.len() {
        return None;
    }
    if !target_capacity(session, targets.len()) {
        return None;
    }
    let current = game.evaluated_characteristics_shared().ok()?;
    let requirements = target_requirements(
        session,
        &targets,
        game.must_target_sets(session.actor, &current),
        legal,
    )?;
    let required = required_picks(&targets, maximum, &requirements)?;
    Some(FlatDomain {
        minimum,
        maximum,
        targets,
        requirements,
        required,
        life_per_target: false,
    })
}

fn independent_spell_slots(
    session: &DecisionSession<'_>,
    source: ObjectId,
    body: &ExecutableBody,
    plan: &ManaPlan,
    candidates: &[TargetRef],
    price: &GroupPrice<'_>,
) -> Option<FlatDomain> {
    let printed = body.permanent_target_bounds()?;
    let uses_x = body.has_x_target_count() || body.has_up_to_x_target_count();
    if (uses_x && price.x.is_none())
        || !matches!(
            *body.target,
            BodyTarget::Object {
                zone: TargetZone::Battlefield | TargetZone::OwnGraveyard,
                ..
            }
        )
        || body.has_multi_target_constraints()
        || price.intent.is_some()
        || !price.mode_slots.is_empty()
    {
        return None;
    }
    let post = if plan.taps.is_empty() {
        None
    } else {
        Some(session.resolve_post_tap_state(&plan.taps)?)
    };
    let game = post.as_deref().unwrap_or(session.state).execution();
    let current = game.evaluated_characteristics_shared().ok()?;
    let variation = target_price(
        session.printed_program(source)?,
        &current,
        price.target_filter.is_some(),
    );
    if variation.identity || (variation.mana_per_target && printed.0 != printed.1) {
        return None;
    }
    let domains = game
        .spell_target_domains(
            session.actor,
            source,
            body,
            price.x.map(|x| RulesInteger::from(i64::from(x))).as_ref(),
        )
        .ok()??;
    let [domain] = domains.as_slice() else {
        return None;
    };
    let (count, maximum) = (domain.minimum, domain.maximum);
    if (!uses_x && (count, maximum) != printed)
        || domain.division_total.is_some()
        || !domain.relations.is_empty()
        || domain.per_player_seat.is_some()
    {
        return None;
    }
    let mut targets: Vec<TargetRef> = candidates
        .iter()
        .copied()
        .filter(|t| matches!(t, TargetRef::Object(_)) && domain.targets.contains(t))
        .collect();
    let maximum = maximum.min(targets.len());
    if maximum == 0 || count > maximum {
        return None;
    }
    if !target_capacity(session, targets.len()) {
        return None;
    }
    let mut requirements = target_requirements(
        session,
        &targets,
        game.must_target_sets(session.actor, &current),
        domain.targets.iter().copied().collect(),
    )?;
    let mut minimum = count;
    if let Some((filter, applies)) = price.target_filter {
        let matches =
            |t: TargetRef| game.matches_cast_target_filter(t, *filter, session.actor, &current);
        if applies {
            let eligible: Vec<TargetRef> =
                targets.iter().copied().filter(|&t| matches(t)).collect();
            if eligible.is_empty() || !target_capacity(session, requirements.len() + 1) {
                return None;
            }
            requirements.push(eligible);
            minimum = minimum.max(1);
        } else {
            targets.retain(|&t| !matches(t));
            for row in &mut requirements {
                row.retain(|t| targets.contains(t));
            }
        }
    }
    let maximum = maximum.min(targets.len());
    if maximum == 0 || maximum < minimum {
        return None;
    }
    let required = required_picks(&targets, maximum, &requirements)?;
    Some(FlatDomain {
        life_per_target: variation.life_per_target,
        minimum,
        maximum,
        targets,
        requirements,
        required,
    })
}

pub(crate) fn announcement_plans(
    session: &DecisionSession<'_>,
    source: ObjectId,
    plan: &ManaPlan,
    cast: Option<(&GroupPrice<'_>, &[NativeCastResource])>,
    body: &ExecutableBody,
    candidates: &[TargetRef],
) -> Option<(bool, NativePlanSearch)> {
    let x = cast.and_then(|(price, _)| price.x);
    if let BodyTarget::MultiTarget(spec) = &*body.target {
        if spec.division_slot.is_some() {
            return None;
        }
        let post = if plan.taps.is_empty() {
            None
        } else {
            Some(session.resolve_post_tap_state(&plan.taps)?)
        };
        let game = post.as_deref().unwrap_or(session.state).execution();
        let payment = cast.map(|(price, resources)| {
            build_casting_payment(
                session,
                false,
                Some(&plan.payment),
                resources,
                price.additional,
                price.intent,
                None,
                false,
                &plan.hybrid_choices,
                price.x,
                price.gift_recipient,
            )
        });
        let domains = game
            .announcement_target_domains(
                session.actor,
                source,
                spec,
                x.map(|v| RulesInteger::from(i64::from(v))).as_ref(),
                payment.as_ref(),
            )
            .ok()??;
        if domains.is_empty() || !target_capacity(session, domains.len()) {
            return None;
        }
        let sizes: Vec<(usize, usize)> = domains.iter().map(|d| (d.minimum, d.maximum)).collect();
        let slots = domains
            .into_iter()
            .map(|domain| {
                let legal: BTreeSet<TargetRef> = domain.targets.into_iter().collect();
                let targets = candidates
                    .iter()
                    .copied()
                    .filter(|t| legal.contains(t))
                    .collect();
                (domain.minimum, domain.maximum, targets)
            })
            .collect();
        let search =
            NativePlanSearch::new(slots, true).with_power_bounds(session, spec, x, &sizes)?;
        return Some((true, search));
    }
    let (min, max) = if body.has_x_target_count() || body.has_up_to_x_target_count() {
        let max = x.map_or(usize::MAX, |n| n as usize);
        (
            if body.has_x_target_count() && x.is_some() {
                max
            } else {
                0
            },
            max,
        )
    } else {
        body.permanent_target_bounds()
            .or_else(|| body.graveyard_target_bounds())?
    };
    Some((
        false,
        NativePlanSearch::new(
            vec![(
                min,
                max,
                body_candidates(session, body, candidates, MAX_DECISION_ITEMS),
            )],
            !(min == max && min >= 3),
        ),
    ))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn variable_spell(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    prog: Option<&Program>,
    text: &str,
    plan: &ManaPlan,
    resources: &[NativeCastResource],
    targets: &[TargetRef],
    price: GroupPrice<'_>,
) -> Option<CastOffer> {
    let program = prog?;
    let ProgramKind::Spell(def) = &program.kind else {
        return None;
    };
    let bound = def.body.for_target_payment(|cost| price.pays(cost));
    let body = bound.as_ref();
    if let BodyTarget::MultiTarget(spec) = &*body.target
        && spec.division_slot.is_some()
        && spec.slots.len() > 1
    {
        return compound_groups(
            session, source, zone, program, text, plan, resources, targets, &price,
        );
    }
    if let BodyTarget::MultiTarget(spec) = &*body.target
        && spec.slots.len() >= 3
        && let Some(offer) = compound_groups(
            session, source, zone, program, text, plan, resources, targets, &price,
        )
    {
        return Some(offer);
    }
    if body.target_division_expr().is_some() {
        return None;
    }
    let variable = def.body.unpaid_target_bounds.is_some()
        || body.has_x_target_count()
        || body.has_up_to_x_target_count()
        || match &*body.target {
            BodyTarget::MultiTarget(spec) => spec.slots.iter().any(|s| {
                s.min != s.max
                    || !matches!(s.min, TargetBound::Fixed(1 | 2))
                    || spec.slots.len() >= 3
            }),
            _ => body
                .permanent_target_bounds()
                .or_else(|| body.graveyard_target_bounds())
                .is_some_and(|(a, b)| a != b || b >= 2),
        };
    if !variable {
        return None;
    }
    let mut independent = if resources.is_empty()
        && (price.additional.is_empty()
            || (price.additional.len() == 1
                && def
                    .body
                    .unpaid_target_bounds
                    .is_some_and(|(cost, ..)| price.pays(cost))))
        && !matches!(
            program.conditional_flash,
            Some(SelfFlashPermission::IfTargets(_))
        ) {
        independent_spell_slots(session, source, body, plan, targets, &price)
    } else {
        None
    };
    let (grouped, search) = if independent.is_some() {
        (false, None)
    } else {
        let (grouped, search) = announcement_plans(
            session,
            source,
            plan,
            Some((&price, resources)),
            body,
            targets,
        )?;
        (grouped, Some(search))
    };
    let payment = (!plan.payment.payment.spend.is_empty()
        || plan.payment.use_granted_flashback
        || !plan.payment.restricted_mana.is_empty())
    .then(|| plan.payment.clone());
    let make = |groups: &NativeTargetPlan| {
        let mut pay = build_casting_payment(
            session,
            false,
            payment.as_ref(),
            resources,
            price.additional,
            price.intent,
            None,
            false,
            &plan.hybrid_choices,
            price.x,
            price.gift_recipient,
        );
        if grouped {
            pay.slot_targets = groups.clone();
        } else {
            pay.permanent_targets = groups[0].clone();
        }
        GameCommand::CastWithResources {
            spell: source,
            target: None,
            payment: pay,
        }
    };
    let (proposals, accepted, candidates, target_query) = if let Some(search) = search {
        let quoted = quote_targets(session, plan, search, None, make, &mut false)?;
        let accepted = (0..quoted.plans.len()).collect::<Vec<_>>();
        (quoted.plans, accepted, vec![quoted.witness], quoted.query)
    } else {
        let proposals = independent.as_ref()?.witnesses();
        let candidates = proposals.iter().map(make).collect::<Vec<_>>();
        let accepted = session.validate_candidates_with_plan(plan, &candidates);
        (proposals, accepted, candidates, None)
    };
    let first = *accepted.first()?;
    let mut complete = accepted.len() == proposals.len();
    if !complete
        && let Some(flat) = independent.as_mut().filter(|flat| flat.life_per_target)
        && accepted.iter().copied().eq(0..accepted.len())
        && let Some(&last) = accepted.last()
    {
        let mut low = proposals[last][0].len();
        let mut high = proposals[accepted.len()][0].len();
        if low > 0 && low < high {
            while high > low + 1 {
                let mid = low + (high - low) / 2;
                let mut trial = candidates[accepted.len()].clone();
                let GameCommand::CastWithResources { payment: p, .. } = &mut trial else {
                    return None;
                };
                p.permanent_targets.truncate(mid);
                if session
                    .validate_candidates_with_plan(plan, &[trial])
                    .is_empty()
                {
                    high = mid;
                } else {
                    low = mid;
                }
            }
            flat.maximum = low;
            complete = true;
        }
    }
    let evaluated = session.evaluated().ok()?;
    Some(CastOffer {
        source,
        zone,
        untargeted: true,
        legal_targets: Vec::new(),
        cost_text: text.to_owned(),
        pay_sources: plan.pay_sources(),
        taps: plan.taps.clone(),
        payment,
        hybrid_choices: plan.hybrid_choices.clone(),
        modes: None,
        choose: None,
        kicker_options: None,
        x_choices: None,
        slots: independent
            .as_ref()
            .filter(|_| complete)
            .map(|flat| flat.slots(session, &evaluated)),
        use_slot_targets: grouped,
        target_query,
        target_plans: if independent.is_some() && complete {
            Vec::new()
        } else {
            accepted.iter().map(|&i| proposals[i].clone()).collect()
        },
        cost_options: None,
        x_resources: Vec::new(),
        resources: resources.to_vec(),
        sample_command: Some(candidates[first].clone()),
    })
}

fn validate_cast_targets_observing(
    session: &DecisionSession<'_>,
    plan: &ManaPlan,
    candidates: &[GameCommand],
    saw_payment_error: &mut bool,
) -> Vec<usize> {
    session.validate_plan_batch(
        plan,
        candidates,
        |idx, cmd, error| {
            if idx == 1 {
                return matches!(
                    error,
                    DecisionSessionError::Native(cause)
                        if matches!(
                            cause.as_ref(),
                            GameError::Effect(EffectError::UnexpectedTarget)
                        )
                );
            }
            if idx != 0 {
                return false;
            }
            let DecisionSessionError::Native(cause) = error else {
                return false;
            };
            match cause.as_ref() {
                GameError::Effect(
                    EffectError::NotOwnHand | EffectError::CastingFromZoneProhibited,
                ) => true,
                GameError::Effect(EffectError::Timing(
                    TimingError::NotActivePlayer
                    | TimingError::MainPhaseRequired
                    | TimingError::StackNotEmpty,
                )) => {
                    matches!(cmd, GameCommand::CastUntargeted { spell, .. }
                        if session.printed_program(*spell).is_some_and(|prog|
                            prog.split.is_none()
                                && !prog.has_type(CardType::Land)
                                && !matches!(prog.conditional_flash, Some(SelfFlashPermission::IfTargets(_)))))
                }
                _ => false,
            }
        },
        |error| {
            if is_mana_payment_error(error) {
                *saw_payment_error = true;
            }
        },
    )
}

fn validate_cast_targets(
    session: &DecisionSession<'_>,
    plan: &ManaPlan,
    candidates: &[GameCommand],
) -> Vec<usize> {
    let mut ignored = false;
    validate_cast_targets_observing(session, plan, candidates, &mut ignored)
}

fn probe_standard_cast_with_plan(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    cost_text: &str,
    plan: &ManaPlan,
    candidate_targets: &[TargetRef],
) -> Option<CastOffer> {
    let mut ignored = false;
    probe_standard_cast_with_plan_observing(
        session,
        source,
        zone,
        cost_text,
        plan,
        candidate_targets,
        &mut ignored,
    )
}

fn probe_standard_cast_with_plan_observing(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    cost_text: &str,
    plan: &ManaPlan,
    candidate_targets: &[TargetRef],
    saw_payment_error: &mut bool,
) -> Option<CastOffer> {
    let payment_opt = (!plan.payment.payment.spend.is_empty()
        || plan.payment.use_granted_flashback
        || !plan.payment.restricted_mana.is_empty())
    .then(|| plan.payment.clone());
    let has_complex_payment = payment_opt.as_ref().is_some_and(|p| {
        !p.restricted_mana.is_empty()
            || p.exile_cast_type.is_some()
            || p.graveyard_permission.is_some()
            || p.alternative_cost_source.is_some()
            || p.use_granted_flashback
    });
    if has_complex_payment {
        return probe_cast_with_resources_observing(
            session,
            source,
            zone,
            cost_text,
            plan,
            None,
            false,
            None,
            false,
            &[],
            candidate_targets,
            None,
            None,
            &[],
            saw_payment_error,
        );
    }
    let plain_pay = payment_opt.as_ref().map(|p| p.payment.clone());
    let mut candidates = Vec::with_capacity(1 + candidate_targets.len());
    candidates.push(GameCommand::CastUntargeted {
        spell: source,
        payment: plain_pay.clone(),
    });
    for &target in candidate_targets {
        candidates.push(match &plain_pay {
            Some(p) => GameCommand::CastPaid {
                spell: source,
                target,
                payment: p.clone(),
            },
            None => GameCommand::Cast {
                spell: source,
                target,
            },
        });
    }
    let accepted = validate_cast_targets_observing(session, plan, &candidates, saw_payment_error);
    if accepted.is_empty() {
        return None;
    }
    let untargeted = accepted.contains(&0);
    let sample_command = Some(candidates[accepted[0]].clone());
    let legal_targets: Vec<TargetRef> = accepted
        .into_iter()
        .filter(|&i| i > 0)
        .map(|i| candidate_targets[i - 1])
        .collect();
    Some(CastOffer {
        target_query: None,
        target_plans: Vec::new(),
        source,
        zone,
        untargeted,
        legal_targets,
        cost_text: cost_text.to_owned(),
        pay_sources: plan.pay_sources(),
        taps: plan.taps.clone(),
        payment: payment_opt,
        hybrid_choices: plan.hybrid_choices.clone(),
        modes: None,
        choose: None,
        kicker_options: None,
        x_choices: None,
        slots: None,
        use_slot_targets: false,
        x_resources: Vec::new(),
        cost_options: None,
        resources: Vec::new(),
        sample_command,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn probe_cast_with_resources_simple(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    cost_text: &str,
    plan: &ManaPlan,
    face: Option<CastFace>,
    adventure: bool,
    chosen_x: Option<u32>,
    use_alternative: bool,
    resources: &[NativeCastResource],
    candidate_targets: &[TargetRef],
) -> Option<CastOffer> {
    let mut ignored = false;
    probe_cast_with_resources_observing(
        session,
        source,
        zone,
        cost_text,
        plan,
        face,
        adventure,
        chosen_x,
        use_alternative,
        resources,
        candidate_targets,
        None,
        None,
        &[],
        &mut ignored,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn probe_cast_with_resources_observing(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    cost_text: &str,
    plan: &ManaPlan,
    face: Option<CastFace>,
    adventure: bool,
    chosen_x: Option<u32>,
    use_alternative: bool,
    resources: &[NativeCastResource],
    candidate_targets: &[TargetRef],
    gift_recipient: Option<SeatId>,
    intent: Option<&CastIntent>,
    additional: &[AdditionalCostChoice],
    saw_payment_error: &mut bool,
) -> Option<CastOffer> {
    let payment_opt = (!plan.payment.payment.spend.is_empty()
        || plan.payment.use_granted_flashback
        || !plan.payment.restricted_mana.is_empty())
    .then(|| plan.payment.clone());
    let make_cmd = |target: Option<TargetRef>| GameCommand::CastWithResources {
        spell: source,
        target,
        payment: build_casting_payment(
            session,
            use_alternative,
            payment_opt.as_ref(),
            resources,
            additional,
            intent,
            face,
            adventure,
            &plan.hybrid_choices,
            chosen_x,
            gift_recipient,
        ),
    };
    let division = session
        .printed_program(source)
        .and_then(|p| match face {
            Some(CastFace::SplitLeft) => Some(&p.split.as_ref()?.left),
            Some(CastFace::SplitRight) => Some(&p.split.as_ref()?.right),
            Some(CastFace::Prepare) => p.prepare_spell.as_deref(),
            None if adventure => p.adventure.as_deref(),
            None => Some(p),
            _ => None,
        })
        .and_then(|p| division_for_price(p, chosen_x));

    let mut candidates = Vec::with_capacity(1 + candidate_targets.len());
    let (accepted, offset) = if let Some((use_slots, d)) = &division {
        for &target in candidate_targets {
            let mut cmd = make_cmd(None);
            if let GameCommand::CastWithResources { payment: p, .. } = &mut cmd {
                if *use_slots {
                    p.slot_targets.push(vec![target]);
                } else {
                    p.permanent_targets.push(target);
                }
                p.target_division.push(d.total.clone());
            }
            candidates.push(cmd);
        }
        (session.validate_candidates_with_plan(plan, &candidates), 0)
    } else {
        candidates.push(make_cmd(None));
        for &target in candidate_targets {
            candidates.push(make_cmd(Some(target)));
        }
        (
            validate_cast_targets_observing(session, plan, &candidates, saw_payment_error),
            1,
        )
    };
    let sample_command = Some(candidates[*accepted.first()?].clone());
    let untargeted = offset == 1 && accepted.contains(&0);
    let mut legal_targets: Vec<TargetRef> = accepted
        .into_iter()
        .filter(|&i| i >= offset)
        .map(|i| candidate_targets[i - offset])
        .collect();
    let use_slot_targets = division.as_ref().is_some_and(|(slots, _)| *slots);
    let slots = division.map(|(_, d)| {
        vec![CastSlotOffer {
            minimum: None,
            maximum: None,
            group: None,
            require_each_of: Vec::new(),
            ask: format!("Divide {}", String::from(d.total.clone())),
            targets: std::mem::take(&mut legal_targets),
            tuples: Vec::new(),
            second_target_masks: Vec::new(),
            third_target_masks: Vec::new(),
            distinct_slots: false,
            division: Some(d),
        }]
    });
    Some(CastOffer {
        target_query: None,
        target_plans: Vec::new(),
        source,
        zone,
        untargeted,
        legal_targets,
        cost_text: cost_text.to_owned(),
        pay_sources: plan.pay_sources(),
        taps: plan.taps.clone(),
        payment: payment_opt,
        hybrid_choices: plan.hybrid_choices.clone(),
        modes: None,
        choose: None,
        kicker_options: None,
        x_choices: None,
        slots,
        use_slot_targets,
        x_resources: Vec::new(),
        cost_options: None,
        resources: resources.to_vec(),
        sample_command,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn probe_announced_groups(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    native_prog: Option<&Program>,
    cost_text: &str,
    plan: &ManaPlan,
    resources: &[NativeCastResource],
    candidate_targets: &[TargetRef],
    saw_payment_error: &mut bool,
    price: GroupPrice<'_>,
) -> Option<CastOffer> {
    let prog = native_prog?;
    let ProgramKind::Spell(def) = &prog.kind else {
        return None;
    };
    if def
        .body
        .target
        .multi_target()
        .is_some_and(|s| s.slots.len() >= 3)
        && let Some(offer) = compound_groups(
            session,
            source,
            zone,
            prog,
            cost_text,
            plan,
            resources,
            candidate_targets,
            &price,
        )
    {
        return Some(offer);
    }
    let mut groups = Vec::new();
    let (use_slot_targets, mut per_slot_candidates): (bool, Vec<Vec<TargetRef>>) =
        match &*def.body.target {
            BodyTarget::MultiTarget(multi_spec)
                if !multi_spec.slots.is_empty()
                    && target_capacity(session, multi_spec.slots.len())
                    && multi_spec.division_slot.is_none() =>
            {
                let mut per_slot = Vec::new();
                for (idx, slot) in multi_spec.slots.iter().enumerate() {
                    let count = match (&slot.min, &slot.max) {
                        (TargetBound::Fixed(a), TargetBound::Fixed(b)) if a == b => usize::from(*a),
                        (TargetBound::ChosenX, TargetBound::ChosenX) => {
                            usize::try_from(price.x?).ok()?
                        }
                        _ => 1,
                    };
                    if count == 0 || !target_capacity(session, per_slot.len().saturating_add(count))
                    {
                        return None;
                    }
                    let candidates = filter_targets_for_single_kind(
                        session,
                        &slot.kind,
                        candidate_targets,
                        MAX_DECISION_ITEMS,
                    );
                    for _ in 0..count {
                        groups.push(u8::try_from(idx).ok()?);
                        per_slot.push(candidates.clone());
                    }
                }
                (true, per_slot)
            }
            _ if let Some((min, max)) = def
                .body
                .for_target_payment(|cost| price.pays(cost))
                .permanent_target_bounds()
                && min == max
                && min > 0
                && target_capacity(session, min)
                && def.body.target_division_expr().is_none() =>
            {
                let candidates =
                    body_candidates(session, &def.body, candidate_targets, MAX_DECISION_ITEMS);
                groups = vec![0; min];
                (false, vec![candidates; min])
            }
            _ => {
                let fixed_clauses: Vec<&ExecutableBody> = def
                    .body
                    .instructions
                    .iter()
                    .filter_map(|op| match op {
                        Instruction::FixedTargetClause(body) => Some(body.as_ref()),
                        _ => None,
                    })
                    .collect();
                if fixed_clauses.len() < 2 || !target_capacity(session, fixed_clauses.len()) {
                    return None;
                }
                let per_slot = fixed_clauses
                    .iter()
                    .map(|clause| {
                        body_candidates(session, clause, candidate_targets, MAX_DECISION_ITEMS)
                    })
                    .collect();
                (false, per_slot)
            }
        };

    let mut pair_rows = None;
    let plain = price.intent.is_none()
        && price.additional.is_empty()
        && price.gift_recipient.is_none()
        && resources.is_empty();
    let unchanged_pair = fixed_ordered_slots(Some(prog))
        && def.body.unpaid_target_bounds.is_none()
        && !resources
            .iter()
            .any(|r| matches!(r, NativeCastResource::Splice { .. }))
        && def.body.target.multi_target().is_some_and(|spec| {
            spec.slots
                .iter()
                .all(|s| s.kicker_widened_kind.is_none() && s.kicker_widened_max.is_none())
        });
    if (plain || unchanged_pair)
        && price.mode_slots.is_empty()
        && per_slot_candidates.len() > 1
        && (groups.is_empty()
            || groups
                .iter()
                .enumerate()
                .all(|(i, &group)| usize::from(group) == i))
    {
        let post = if plan.taps.is_empty() {
            None
        } else {
            Some(session.resolve_post_tap_state(&plan.taps)?)
        };
        let game = post.as_deref().unwrap_or(session.state).execution();
        let x = price.x.map(|v| RulesInteger::from(i64::from(v)));
        if let Ok(Some(mut domains)) =
            game.spell_target_domains(session.actor, source, &def.body, x.as_ref())
            && domains.len() == per_slot_candidates.len()
            && domains.iter().enumerate().all(|(i, d)| {
                usize::from(d.slot_index) == i
                    && d.per_player_seat.is_none()
                    && d.minimum == 1
                    && d.maximum == 1
            })
        {
            let mut complete = true;
            for (slot, domain) in per_slot_candidates.iter_mut().zip(&mut domains) {
                let legal: BTreeSet<TargetRef> = domain.targets.iter().copied().collect();
                slot.retain(|target| legal.contains(target));
                domain.targets = slot.clone();
                complete &= domain.targets.len() == legal.len();
            }
            if complete
                && domains.len() == 2
                && let BodyTarget::MultiTarget(spec) = &*def.body.target
                && let Ok(current) = game.evaluated_characteristics_shared()
                && {
                    let risk = target_price(prog, &current, price.target_filter.is_some());
                    !risk.identity
                        && (!risk.life_per_target
                            || spec.slots[1]
                                .relations
                                .contains(&TargetSlotRelation::DistinctFromSlot(0)))
                }
                && !matches!(
                    prog.conditional_flash,
                    Some(SelfFlashPermission::IfTargets(_))
                )
            {
                pair_rows = game
                    .spell_target_pair_rows(session.actor, spec, &domains, x.as_ref())
                    .ok()
                    .flatten();
                if let Some((filter, applies)) = price.target_filter
                    && let Some(rows) = &mut pair_rows
                {
                    let matches =
                        |&t| game.matches_cast_target_filter(t, *filter, session.actor, &current);
                    let second: Vec<bool> = domains[1].targets.iter().map(matches).collect();
                    for (row, first) in rows.iter_mut().zip(domains[0].targets.iter().map(matches))
                    {
                        for (legal, &other) in row.iter_mut().zip(&second) {
                            *legal &= (first || other) == applies;
                        }
                    }
                }
            }
        }
    }

    let distinct_pair = matches!(groups.as_slice(), [a, b] if a == b)
        || (groups.as_slice() == [0, 1]
            && matches!(&*def.body.target,
                BodyTarget::MultiTarget(spec) if spec.slots[1].relations.contains(
                    &TargetSlotRelation::DistinctFromSlot(0))));

    probe_target_groups(
        session,
        source,
        zone,
        cost_text,
        plan,
        resources,
        distinct_pair,
        saw_payment_error,
        use_slot_targets,
        per_slot_candidates,
        match &*def.body.target {
            BodyTarget::MultiTarget(spec) if use_slot_targets => Some(spec.as_ref()),
            _ => None,
        },
        pair_rows,
        None,
        false,
        price.use_alternative,
        &groups,
        price,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn probe_target_groups(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    cost_text: &str,
    plan: &ManaPlan,
    resources: &[NativeCastResource],
    distinct_pair: bool,
    saw_payment_error: &mut bool,
    use_slot_targets: bool,
    per_slot_candidates: Vec<Vec<TargetRef>>,
    constraints: Option<&MultiTargetSpec>,
    pair_rows: Option<Vec<Vec<bool>>>,
    face: Option<CastFace>,
    adventure: bool,
    use_alternative: bool,
    groups: &[u8],
    price: GroupPrice<'_>,
) -> Option<CastOffer> {
    let payment_opt = (!plan.payment.payment.spend.is_empty()
        || plan.payment.use_granted_flashback
        || !plan.payment.restricted_mana.is_empty())
    .then(|| plan.payment.clone());

    let make_cmd = |chosen: &[TargetRef]| -> GameCommand {
        let mut picks = chosen.iter().copied();
        let mut pay = build_casting_payment(
            session,
            use_alternative,
            payment_opt.as_ref(),
            resources,
            price.additional,
            price.intent,
            face,
            adventure,
            &plan.hybrid_choices,
            price.x,
            price.gift_recipient,
        );
        if price.mode_slots.is_empty() && groups.is_empty() && !use_slot_targets {
            pay.fixed_targets = chosen.to_vec();
        } else if !groups.is_empty() && !use_slot_targets {
            pay.permanent_targets = chosen.to_vec();
        } else if use_slot_targets {
            pay.slot_targets = grouped_native_picks(chosen, groups);
        }
        pay.modes = price
            .mode_slots
            .iter()
            .map(|&(mode, targeted)| CastMode {
                mode,
                target: if targeted { picks.next() } else { None },
                targets: Vec::new(),
            })
            .collect();
        GameCommand::CastWithResources {
            spell: source,
            target: None,
            payment: pay,
        }
    };

    let allow_compact = use_slot_targets
        && price.mode_slots.is_empty()
        && groups.first() == Some(&0)
        && groups.get(1) == Some(&1);
    let pair_rows = if let Some(rows) = pair_rows {
        let legal_pairs = rows.iter().flatten().filter(|&&ok| ok).count();
        if legal_pairs > MAX_DECISION_ITEMS && !allow_compact {
            None
        } else {
            Some(rows)
        }
    } else if let [left, right] = per_slot_candidates.as_slice()
        && (allow_compact || left.len().saturating_mul(right.len()) <= MAX_DECISION_ITEMS)
    {
        let mut search = TargetSearch::new([left, right].map(|domain| TargetSearchSlot {
            minimum: 1,
            maximum: 1,
            candidates: domain.len(),
        }));
        let mut rows = vec![vec![false; right.len()]; left.len()];
        let mut indices = Vec::new();
        let mut commands = Vec::new();
        loop {
            let mut done = false;
            for _ in 0..256 {
                match search.step(|slot, picks| {
                    !distinct_pair || slot == 0 || left[picks[0][0]] != right[picks[1][0]]
                }) {
                    TargetSearchStep::Pending => {}
                    TargetSearchStep::Exhausted => {
                        done = true;
                        break;
                    }
                    TargetSearchStep::Assignment => {
                        let (i, j) = (search.picks()[0][0], search.picks()[1][0]);
                        indices.push((i, j));
                        commands.push(make_cmd(&[left[i], right[j]]));
                    }
                }
            }
            let accepts = session.validate_plan_batch(
                plan,
                &commands,
                |_, _, _| false,
                |error| {
                    *saw_payment_error |= is_mana_payment_error(error);
                },
            );
            if session.check_error().is_err() {
                return None;
            }
            for index in accepts {
                let (i, j) = indices[index];
                rows[i][j] = true;
            }
            if done {
                break;
            }
            indices.clear();
            commands.clear();
        }
        Some(rows)
    } else {
        None
    };

    let (mut tuples, sample_command, target_query) = if let Some(rows) = &pair_rows {
        let (i, j) = rows
            .iter()
            .enumerate()
            .find_map(|(i, row)| row.iter().position(|&legal| legal).map(|j| (i, j)))?;
        let chosen = vec![per_slot_candidates[0][i], per_slot_candidates[1][j]];
        let cmd = make_cmd(&chosen);
        if validate_cast_targets_observing(
            session,
            plan,
            std::slice::from_ref(&cmd),
            saw_payment_error,
        )
        .is_empty()
        {
            return None;
        }
        (vec![chosen], Some(cmd), None)
    } else {
        let mut search = NativePlanSearch::fixed(&per_slot_candidates, distinct_pair);
        if let Some(spec) = constraints.filter(|s| !s.constraints.is_empty()) {
            search = search.with_power_bounds(
                session,
                spec,
                price.x,
                &vec![(1, 1); per_slot_candidates.len()],
            )?;
        }
        let quoted = quote_targets(
            session,
            plan,
            search,
            Some(groups),
            |row| make_cmd(&row.iter().flatten().copied().collect::<Vec<_>>()),
            saw_payment_error,
        )?;
        (
            quoted
                .plans
                .into_iter()
                .map(|row| row.into_iter().flatten().collect::<Vec<TargetRef>>())
                .collect::<Vec<_>>(),
            Some(quoted.witness),
            quoted.query,
        )
    };

    let witness = tuples.first()?.clone();
    let mut slot_offers = Vec::with_capacity(per_slot_candidates.len());
    let mut second_target_masks = Vec::new();
    let verified_slots: Vec<Vec<TargetRef>> = if let Some(rows) = pair_rows {
        let first = &per_slot_candidates[0];
        let second = &per_slot_candidates[1];
        let columns: Vec<usize> = (0..second.len())
            .filter(|&j| rows.iter().any(|row| row[j]))
            .collect();
        let compact = rows.iter().flatten().filter(|&&ok| ok).count() > MAX_DECISION_ITEMS;
        tuples.clear();
        let mut starts = Vec::new();
        for (&a, row) in first.iter().zip(rows) {
            if !row.iter().any(|&ok| ok) {
                continue;
            }
            starts.push(a);
            if compact {
                let mut mask = vec![0u32; columns.len().div_ceil(32)];
                for (index, &j) in columns.iter().enumerate() {
                    if row[j] {
                        mask[index / 32] |= 1 << (index % 32);
                    }
                }
                second_target_masks.push(mask);
            } else {
                for &j in &columns {
                    if row[j] {
                        tuples.push(vec![a, second[j]]);
                    }
                }
            }
        }
        vec![starts, columns.into_iter().map(|j| second[j]).collect()]
    } else {
        (0..per_slot_candidates.len())
            .map(|slot_idx| {
                let mut verified = vec![witness[slot_idx]];
                for tuple in &tuples {
                    if !verified.contains(&tuple[slot_idx]) {
                        verified.push(tuple[slot_idx]);
                    }
                }
                verified
            })
            .collect()
    };

    let evaluated = session.evaluated().ok()?;
    for (slot_idx, verified) in verified_slots.into_iter().enumerate() {
        let ask = describe_verified_slot_targets(session, &evaluated, &verified, slot_idx);
        slot_offers.push(CastSlotOffer {
            minimum: None,
            maximum: None,
            require_each_of: Vec::new(),
            group: groups.get(slot_idx).copied(),
            ask,
            targets: verified,
            tuples: Vec::new(),
            second_target_masks: Vec::new(),
            third_target_masks: Vec::new(),
            distinct_slots: false,
            division: None,
        });
    }
    if let Some(first) = slot_offers.first_mut() {
        first.tuples = tuples;
        first.second_target_masks = second_target_masks;
    }
    Some(CastOffer {
        target_query,
        target_plans: Vec::new(),
        source,
        zone,
        untargeted: slot_offers.is_empty(),
        legal_targets: Vec::new(),
        cost_text: cost_text.to_owned(),
        pay_sources: plan.pay_sources(),
        taps: plan.taps.clone(),
        payment: payment_opt,
        hybrid_choices: plan.hybrid_choices.clone(),
        modes: None,
        choose: None,
        kicker_options: None,
        x_choices: None,
        slots: (!slot_offers.is_empty()).then_some(slot_offers),
        use_slot_targets,
        x_resources: Vec::new(),
        cost_options: None,
        resources: resources.to_vec(),
        sample_command,
    })
}

#[allow(clippy::too_many_arguments)]
fn probe_multi_target_cast(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    native_prog: Option<&Program>,
    cost_text: &str,
    plan: &ManaPlan,
    resources: &[NativeCastResource],
    candidate_targets: &[TargetRef],
    saw_payment_error: &mut bool,
) -> Option<CastOffer> {
    probe_announced_groups(
        session,
        source,
        zone,
        native_prog,
        cost_text,
        plan,
        resources,
        candidate_targets,
        saw_payment_error,
        GroupPrice::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn probe_cast_with_resources_or_multi(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    native_prog: Option<&Program>,
    cost_text: &str,
    plan: &ManaPlan,
    resources: &[NativeCastResource],
    candidate_targets: &[TargetRef],
) -> Option<CastOffer> {
    let mut ignored = false;
    probe_cast_with_resources_simple(
        session,
        source,
        zone,
        cost_text,
        plan,
        None,
        false,
        None,
        false,
        resources,
        candidate_targets,
    )
    .or_else(|| {
        probe_multi_target_cast(
            session,
            source,
            zone,
            native_prog,
            cost_text,
            plan,
            resources,
            candidate_targets,
            &mut ignored,
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn probe_cast_with_resources_alt(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    native_prog: Option<&Program>,
    cost_text: &str,
    plan: &ManaPlan,
    resources: &[NativeCastResource],
    candidate_targets: &[TargetRef],
) -> Option<CastOffer> {
    let mut ignored = false;
    probe_cast_with_resources_simple(
        session,
        source,
        zone,
        cost_text,
        plan,
        None,
        false,
        None,
        true,
        resources,
        candidate_targets,
    )
    .or_else(|| {
        probe_announced_groups(
            session,
            source,
            zone,
            native_prog,
            cost_text,
            plan,
            resources,
            candidate_targets,
            &mut ignored,
            GroupPrice {
                use_alternative: true,
                ..Default::default()
            },
        )
    })
}

#[allow(clippy::too_many_arguments)]
fn probe_discounted_x(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    base: &ParsedManaCost,
    mana_sources: &[ManaSourceInfo],
    targets: &[TargetRef],
    discount: u32,
) -> Option<CastOffer> {
    if base.x_count == 0 {
        return None;
    }
    let mut minimum = base.clone();
    minimum.generic = minimum.generic.saturating_sub(discount);
    let spell_policy = session
        .state
        .execution()
        .cast_mana_spend_policy(session.actor, source);
    let pool = session.actor_pool();
    let (base_x, x_overflow) =
        max_affordable_x_checked_with_policy(&minimum, &pool, mana_sources, &spell_policy);
    let unclamped =
        base_x.saturating_add(discount.saturating_sub(base.generic).div_ceil(base.x_count));
    let limit = unclamped.min(MAX_OFFERED_X);
    let mut first = None;
    let mut choices = Vec::new();
    let mut alternatives = Vec::new();
    for x in 0..=limit {
        let full = base.with_x(x);
        let mut reduced = full.clone();
        reduced.generic = reduced.generic.saturating_sub(discount);
        let mut found = false;
        for cost in std::iter::once(&full).chain((reduced != full).then_some(&reduced)) {
            let text = cost.format_mana_text();
            let Some(quote) = session
                .spell_mana_plans_with_flags(
                    source,
                    SpellRestrictedSpendFlags {
                        chosen_x: Some(x),
                        ..Default::default()
                    },
                    cost,
                    mana_sources,
                )
                .into_iter()
                .find_map(|plan| {
                    probe_cast_with_resources_simple(
                        session,
                        source,
                        zone,
                        &text,
                        &plan,
                        None,
                        false,
                        Some(x),
                        false,
                        &[],
                        targets,
                    )
                })
            else {
                continue;
            };
            if quote.untargeted || quote.legal_targets.is_empty() {
                return None;
            }
            if found {
                let mut option = spell_to_cost_option(
                    format!("target-x-{x}"),
                    "Reduced cost".into(),
                    &quote,
                    Vec::new(),
                );
                option.x = Some(x);
                alternatives.push(option);
            } else {
                choices.push(CastXOffer {
                    x,
                    cost: text,
                    slots: None,
                    target_query: None,
                    target_plans: Vec::new(),
                    use_slot_targets: false,
                    hybrid_choices: Vec::new(),
                    payment: quote.payment.clone(),
                    taps: quote.taps.clone(),
                    pay_sources: quote.pay_sources.clone(),
                    targets: Some(quote.legal_targets.clone()),
                });
                first = Some(quote);
                found = true;
            }
        }
    }
    if limit == MAX_OFFERED_X {
        let next_x = MAX_OFFERED_X.saturating_add(1);
        let full = base.with_x(next_x);
        let mut reduced = full.clone();
        reduced.generic = reduced.generic.saturating_sub(discount);
        let overflow = std::iter::once(&full)
            .chain((reduced != full).then_some(&reduced))
            .any(|cost| {
                let text = cost.format_mana_text();
                session
                    .spell_mana_plans_with_flags(
                        source,
                        SpellRestrictedSpendFlags {
                            chosen_x: Some(next_x),
                            ..Default::default()
                        },
                        cost,
                        mana_sources,
                    )
                    .into_iter()
                    .any(|plan| {
                        probe_cast_with_resources_simple(
                            session,
                            source,
                            zone,
                            &text,
                            &plan,
                            None,
                            false,
                            Some(next_x),
                            false,
                            &[],
                            targets,
                        )
                        .is_some()
                    })
            });
        if overflow {
            session.record_capacity_exceeded();
        }
    } else if x_overflow && (!choices.is_empty() || base_x == 0) {
        session.record_capacity_exceeded();
    }
    let mut result = first?;
    result.cost_text = object_cost_text(session.printed_program(source));
    result.x_choices = Some(choices);
    result.cost_options = (!alternatives.is_empty()).then_some(alternatives);
    Some(result)
}

#[allow(clippy::too_many_arguments)]
fn probe_target_prices(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    program: &Program,
    base: &ParsedManaCost,
    mana_sources: &[ManaSourceInfo],
    targets: &[TargetRef],
) -> Option<CastOffer> {
    let ProgramKind::Spell(def) = &program.kind else {
        return None;
    };
    if zone != ObjectZone::Hand(session.actor)
        || !base.hybrid.is_empty()
        || program.split.is_some()
        || def.modes.is_some()
        || !program.additional_cast_costs.is_empty()
        || def.body.target_division_expr().is_some()
    {
        return None;
    }
    if base.has_x {
        let [CastReduction::IfTargets { discount, .. }] = program.cast_reductions.as_slice() else {
            return None;
        };
        if program.graveyard_exile_x_cost
            || def.body.permanent_target_bounds().is_some()
            || def.body.target.multi_target().is_some()
        {
            return None;
        }
        return probe_discounted_x(
            session,
            source,
            zone,
            base,
            mana_sources,
            targets,
            u32::from(*discount),
        );
    }
    let (filter, changed) = match program.cast_reductions.as_slice() {
        [CastReduction::IfTargets { filter, discount }] => {
            let mut reduced = base.clone();
            reduced.generic = reduced.generic.saturating_sub(u32::from(*discount));
            (filter, reduced)
        }
        [
            CastReduction::Increase {
                amount,
                condition: None,
                if_targets: Some(filter),
            },
        ] => {
            let ValueExpr::Literal(delta) = amount.as_ref() else {
                return None;
            };
            (filter, base.with_extra_generic(rules_int_to_u32(delta)))
        }
        _ => return None,
    };
    if changed == *base {
        return None;
    }
    let grouped = matches!(&*def.body.target, BodyTarget::MultiTarget(_));
    if grouped
        && (!fixed_ordered_slots(Some(program)) || def.body.target.multi_target()?.slots.len() != 2)
    {
        return None;
    }
    let mut quotes = Vec::new();
    let mut first: Option<CastOffer> = None;
    for (applies, cost) in [(false, base), (true, &changed)] {
        let text = cost.format_mana_text();
        for plan in session.spell_mana_plans(source, false, cost, mana_sources) {
            let price = GroupPrice {
                target_filter: Some((filter.as_ref(), applies)),
                ..Default::default()
            };
            let spell = if grouped {
                probe_announced_groups(
                    session,
                    source,
                    zone,
                    Some(program),
                    &text,
                    &plan,
                    &[],
                    targets,
                    &mut false,
                    price,
                )
            } else if def
                .body
                .permanent_target_bounds()
                .is_some_and(|(min, max)| min != max || max > 1)
            {
                variable_spell(
                    session,
                    source,
                    zone,
                    Some(program),
                    &text,
                    &plan,
                    &[],
                    targets,
                    price,
                )
            } else {
                probe_standard_cast_with_plan(session, source, zone, &text, &plan, targets)
            };
            let Some(spell) = spell else { continue };
            quotes.push(spell_to_cost_option(
                format!("target-price-{}", quotes.len()),
                if !applies {
                    "Printed cost"
                } else if changed.generic < base.generic {
                    "Reduced cost"
                } else {
                    "Increased cost"
                }
                .into(),
                &spell,
                Vec::new(),
            ));
            if let Some(existing) = &mut first {
                for t in spell.legal_targets {
                    if !existing.legal_targets.contains(&t) {
                        existing.legal_targets.push(t);
                    }
                }
            } else {
                first = Some(spell);
            }
            break;
        }
    }
    let mut spell = first?;
    if quotes.len() > 1 {
        spell.cost_options = Some(quotes);
    }
    Some(spell)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn probe_primary_cast(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    native_prog: Option<&Program>,
    evaluated: &EvaluatedCharacteristics,
    mana_sources: &[ManaSourceInfo],
    candidate_targets: &[TargetRef],
    own_hand: &[ObjectId],
    own_graveyard: &[ObjectId],
    own_battlefield: &[ObjectId],
) -> Option<CastOffer> {
    let game = session.state.execution();
    let base_cost = object_mana_cost(native_prog)
        .with_extra_generic(commander_tax_generic(session, source, zone));
    let cost_text = object_cost_text(native_prog);
    if let Some(program) = native_prog
        && let Some(offer) = probe_target_prices(
            session,
            source,
            zone,
            program,
            &base_cost,
            mana_sources,
            candidate_targets,
        )
    {
        return Some(offer);
    }

    let mut standard_costs: Vec<(ParsedManaCost, bool)> = Vec::new();
    let mut x_costs: Vec<ParsedManaCost> = Vec::new();
    let is_plotted = game.plotted_on(source).is_some();
    let is_free_exile = game.may_cast_free_from_exile(source, session.actor);
    if is_plotted || is_free_exile {
        standard_costs.push((ParsedManaCost::default(), false));
    }
    if zone == ObjectZone::Exile
        && game.foretold_on(source).is_some()
        && let Some(ExileAction::Foretell { price, x_symbols }) =
            native_prog.and_then(|p| p.exile_action.as_ref())
    {
        let ft_cost = ParsedManaCost::from_native(price, &[], *x_symbols);
        if ft_cost.has_x {
            x_costs.push(ft_cost);
        } else {
            standard_costs.push((ft_cost, false));
        }
    }
    if matches!(zone, ObjectZone::Graveyard(_))
        && let Some(fb) = native_prog.and_then(|p| p.flashback.as_ref())
    {
        let fb_x = native_prog.map_or(0, |p| p.flashback_x_mana_symbols);
        let fb_cost = ParsedManaCost::from_native(fb, &[], fb_x);
        if fb_cost.has_x {
            x_costs.push(fb_cost);
        } else {
            standard_costs.push((fb_cost, false));
        }
    }
    if matches!(zone, ObjectZone::Graveyard(_))
        && let Some(GraveyardSelfCast::WithAlternativeCost { mana, .. }) =
            native_prog.and_then(|p| p.graveyard_self_cast.as_ref())
    {
        standard_costs.push((ParsedManaCost::from_native(mana, &[], 0), false));
    }
    let exile_for_x = native_prog.is_some_and(|p| p.graveyard_exile_x_cost);
    if base_cost.has_x || exile_for_x {
        x_costs.push(base_cost.clone());
    } else {
        standard_costs.push((base_cost.clone(), false));
    }
    if matches!(zone, ObjectZone::Graveyard(_))
        && !base_cost.has_x
        && native_prog.is_none_or(|p| p.flashback.is_some() || p.split.is_some())
    {
        standard_costs.push((base_cost.clone(), true));
    }

    let is_modal_spell =
        native_prog.is_some_and(|p| matches!(&p.kind, ProgramKind::Spell(s) if s.modes.is_some()));
    let mut stage1_ran_for_base = false;
    let mut stage1_saw_payment_error = false;
    for (cost_variant, use_granted_flashback) in if is_modal_spell {
        Vec::new()
    } else {
        standard_costs
    } {
        for mut plan in
            session.spell_mana_plans(source, use_granted_flashback, &cost_variant, mana_sources)
        {
            if use_granted_flashback {
                plan.payment.use_granted_flashback = true;
            }
            let is_base_variant =
                !base_cost.has_x && !use_granted_flashback && cost_variant == base_cost;
            let mut variant_payment_error = false;
            let base_spell = variable_spell(
                session,
                source,
                zone,
                native_prog,
                &cost_text,
                &plan,
                &[],
                candidate_targets,
                GroupPrice::default(),
            )
            .or_else(|| {
                if fixed_ordered_slots(native_prog) {
                    return None;
                }
                if !plan.hybrid_choices.is_empty()
                    || use_granted_flashback
                    || native_prog.and_then(fixed_division).is_some()
                {
                    probe_cast_with_resources_observing(
                        session,
                        source,
                        zone,
                        &cost_text,
                        &plan,
                        None,
                        false,
                        None,
                        false,
                        &[],
                        candidate_targets,
                        None,
                        None,
                        &[],
                        &mut variant_payment_error,
                    )
                } else {
                    probe_standard_cast_with_plan_observing(
                        session,
                        source,
                        zone,
                        &cost_text,
                        &plan,
                        candidate_targets,
                        &mut variant_payment_error,
                    )
                }
            })
            .or_else(|| {
                probe_multi_target_cast(
                    session,
                    source,
                    zone,
                    native_prog,
                    &cost_text,
                    &plan,
                    &[],
                    candidate_targets,
                    &mut variant_payment_error,
                )
            });
            if is_base_variant {
                stage1_ran_for_base = true;
                stage1_saw_payment_error |= variant_payment_error;
            }
            if let Some(mut spell) = base_spell {
                if let Some(prog) = native_prog {
                    spell.kicker_options = probe_kicker_options(
                        session,
                        source,
                        &cost_variant,
                        prog,
                        mana_sources,
                        candidate_targets,
                    );
                }
                if is_base_variant
                    && spell.kicker_options.is_none()
                    && spell.modes.is_none()
                    && has_delve_ability(session, evaluated, evaluated.get(source))
                    && base_cost.generic > 0
                    && !own_graveyard.is_empty()
                {
                    let delve_opts = probe_delve_cost_options(
                        session,
                        source,
                        zone,
                        native_prog,
                        &base_cost,
                        mana_sources,
                        own_graveyard,
                        candidate_targets,
                    );
                    if !delve_opts.is_empty() {
                        if delve_opts.len() >= MAX_DECISION_ITEMS {
                            session.record_capacity_exceeded();
                            return None;
                        }
                        let mut options = Vec::with_capacity(1 + delve_opts.len());
                        options.push(spell_to_cost_option(
                            "normal".to_owned(),
                            "Cast without Delve".to_owned(),
                            &spell,
                            Vec::new(),
                        ));
                        options.extend(delve_opts);
                        spell.cost_options = Some(options);
                    }
                }
                if matches!(zone, ObjectZone::Graveyard(_))
                    && !base_cost.has_x
                    && !use_granted_flashback
                    && spell.cost_options.is_none()
                    && spell.kicker_options.is_none()
                    && spell.modes.is_none()
                    && let Some(printed) = native_prog.and_then(|p| p.flashback.as_ref())
                    && cost_variant == ParsedManaCost::from_native(printed, &[], 0)
                    && let Some(mut granted) = session
                        .spell_mana_plans(source, true, &base_cost, mana_sources)
                        .into_iter()
                        .next()
                {
                    spell.cost_text = cost_variant.format_mana_text();
                    granted.payment.use_granted_flashback = true;
                    let mut refused = false;
                    if let Some(other) = probe_cast_with_resources_observing(
                        session,
                        source,
                        zone,
                        &cost_text,
                        &granted,
                        None,
                        false,
                        None,
                        false,
                        &[],
                        candidate_targets,
                        None,
                        None,
                        &[],
                        &mut refused,
                    ) {
                        spell.cost_options = Some(vec![
                            spell_to_cost_option(
                                "printed-flashback".into(),
                                "Printed flashback".into(),
                                &spell,
                                Vec::new(),
                            ),
                            spell_to_cost_option(
                                "granted-flashback".into(),
                                "Granted flashback".into(),
                                &other,
                                Vec::new(),
                            ),
                        ]);
                    }
                }
                return Some(spell);
            }
        }
    }

    // 2. X-spells
    let pool = session.actor_pool();
    for x_cost in x_costs {
        let all_exile_pool: Vec<NativeCastResource> = if exile_for_x {
            own_graveyard
                .iter()
                .copied()
                .filter(|&h| h != source)
                .map(|id| {
                    NativeCastResource::Resource(CastResource::ExileGraveyardCardForSpell(id))
                })
                .collect()
        } else {
            Vec::new()
        };
        let exile_pool: Vec<NativeCastResource> = all_exile_pool
            .iter()
            .take(MAX_DECISION_ITEMS.saturating_sub(1))
            .copied()
            .collect();
        let x_spell_policy = game.cast_mana_spend_policy(session.actor, source);
        let (mana_limit, mana_overflow) =
            max_affordable_x_checked_with_policy(&x_cost, &pool, mana_sources, &x_spell_policy);
        let max_x = if exile_for_x {
            let available = u32::try_from(exile_pool.len()).unwrap_or(u32::MAX);
            if x_cost.x_count == 0 {
                available
            } else {
                available.min(mana_limit)
            }
        } else {
            mana_limit
        };
        let mut choices: Vec<CastXOffer> = Vec::new();
        let mut best_spell: Option<CastOffer> = None;
        for x in 0..=max_x {
            let concrete = x_cost.with_x(x);
            let res_slice = &exile_pool[..if exile_for_x { x as usize } else { 0 }];
            for plan in session.spell_mana_plans_with_flags(
                source,
                SpellRestrictedSpendFlags {
                    chosen_x: Some(x),
                    ..Default::default()
                },
                &concrete,
                mana_sources,
            ) {
                if let Some(spell) = variable_spell(
                    session,
                    source,
                    zone,
                    native_prog,
                    &concrete.format_mana_text(),
                    &plan,
                    res_slice,
                    candidate_targets,
                    GroupPrice {
                        x: Some(x),
                        ..Default::default()
                    },
                )
                .or_else(|| {
                    if fixed_ordered_slots(native_prog) {
                        return None;
                    }
                    probe_cast_with_resources_simple(
                        session,
                        source,
                        zone,
                        &concrete.format_mana_text(),
                        &plan,
                        None,
                        false,
                        Some(x),
                        false,
                        res_slice,
                        candidate_targets,
                    )
                })
                .or_else(|| {
                    probe_announced_groups(
                        session,
                        source,
                        zone,
                        native_prog,
                        &concrete.format_mana_text(),
                        &plan,
                        res_slice,
                        candidate_targets,
                        &mut false,
                        GroupPrice {
                            x: Some(x),
                            ..Default::default()
                        },
                    )
                }) {
                    choices.push(CastXOffer {
                        slots: spell.slots.clone(),
                        target_query: spell.target_query,
                        target_plans: spell.target_plans.clone(),
                        use_slot_targets: spell.use_slot_targets,
                        hybrid_choices: plan.hybrid_choices.clone(),
                        x,
                        cost: concrete.format_mana_text(),
                        taps: spell.taps.clone(),
                        pay_sources: spell.pay_sources.clone(),
                        payment: spell.payment.clone(),
                        targets: if spell.untargeted || spell.slots.is_some() {
                            None
                        } else {
                            Some(spell.legal_targets.clone())
                        },
                    });
                    best_spell = Some(spell);
                    break;
                }
            }
        }
        if max_x == MAX_OFFERED_X {
            let next_x = MAX_OFFERED_X.saturating_add(1);
            let next_resources = if exile_for_x {
                all_exile_pool.get(..next_x as usize)
            } else {
                Some(&[][..])
            };
            if let Some(next_resources) = next_resources {
                let concrete = x_cost.with_x(next_x);
                let overflow = session
                    .spell_mana_plans_with_flags(
                        source,
                        SpellRestrictedSpendFlags {
                            chosen_x: Some(next_x),
                            ..Default::default()
                        },
                        &concrete,
                        mana_sources,
                    )
                    .into_iter()
                    .any(|plan| {
                        variable_spell(
                            session,
                            source,
                            zone,
                            native_prog,
                            &concrete.format_mana_text(),
                            &plan,
                            next_resources,
                            candidate_targets,
                            GroupPrice {
                                x: Some(next_x),
                                ..Default::default()
                            },
                        )
                        .or_else(|| {
                            if fixed_ordered_slots(native_prog) {
                                return None;
                            }
                            probe_cast_with_resources_simple(
                                session,
                                source,
                                zone,
                                &concrete.format_mana_text(),
                                &plan,
                                None,
                                false,
                                Some(next_x),
                                false,
                                next_resources,
                                candidate_targets,
                            )
                        })
                        .or_else(|| {
                            probe_announced_groups(
                                session,
                                source,
                                zone,
                                native_prog,
                                &concrete.format_mana_text(),
                                &plan,
                                next_resources,
                                candidate_targets,
                                &mut false,
                                GroupPrice {
                                    x: Some(next_x),
                                    ..Default::default()
                                },
                            )
                        })
                        .is_some()
                    });
                if overflow {
                    session.record_capacity_exceeded();
                }
            }
        } else if mana_overflow
            && (!exile_for_x || all_exile_pool.len() > mana_limit as usize)
            && (best_spell.is_some() || mana_limit == 0)
        {
            session.record_capacity_exceeded();
        }
        if let Some(mut spell) = best_spell {
            if exile_for_x && all_exile_pool.len() >= MAX_DECISION_ITEMS {
                session.record_capacity_exceeded();
            }
            spell.cost_text = cost_text.clone();
            spell.slots = None;
            spell.target_plans.clear();
            spell.use_slot_targets = false;
            spell.x_choices = Some(choices);
            if exile_for_x {
                spell.resources.clear();
                spell.x_resources = exile_pool;
            }
            return Some(spell);
        }
    }

    let modal_base = if is_plotted || is_free_exile {
        ParsedManaCost::default()
    } else {
        base_cost.clone()
    };
    if let Some(spell) = probe_mode_prices(
        session,
        source,
        zone,
        &modal_base,
        mana_sources,
        candidate_targets,
        native_prog,
    ) {
        return Some(spell);
    }

    if let Some(plan) = session
        .spell_mana_plans(source, false, &modal_base, mana_sources)
        .into_iter()
        .next()
        && let Some(spell) = probe_modal_spell(
            session,
            source,
            zone,
            &modal_base.format_mana_text(),
            &plan,
            candidate_targets,
            native_prog,
        )
    {
        return Some(spell);
    }

    if let Some(spell) = probe_resource_backed_cast(
        session,
        source,
        zone,
        native_prog,
        evaluated,
        &base_cost,
        &cost_text,
        mana_sources,
        own_hand,
        own_graveyard,
        own_battlefield,
        candidate_targets,
    ) {
        return Some(spell);
    }

    if !base_cost.has_x
        && let Some(prog) = native_prog
    {
        let mut extra_mana_options: Vec<&ManaCost> = Vec::new();
        for extra in &prog.extra_cast_costs {
            match extra {
                ExtraActivationCost::PayMana(mc) => extra_mana_options.push(mc),
                ExtraActivationCost::Either(a, b) => {
                    if let ExtraActivationCost::PayMana(mc) = a.as_ref() {
                        extra_mana_options.push(mc);
                    }
                    if let ExtraActivationCost::PayMana(mc) = b.as_ref() {
                        extra_mana_options.push(mc);
                    }
                }
                _ => {}
            }
        }
        let spell_policy = game.cast_mana_spend_policy(session.actor, source);
        for extra_mc in extra_mana_options {
            let extra_parsed = ParsedManaCost::from_native(extra_mc, &[], 0);
            let combined_cost = base_cost.with_extra_cost(&extra_parsed);
            if let Some(full_plan) = session
                .spell_mana_plans(source, false, &combined_cost, mana_sources)
                .into_iter()
                .next()
                && let Some(base_payment) =
                    carve_base_payment(&base_cost, &extra_parsed, &full_plan.payment, &spell_policy)
            {
                let combined_plan = ManaPlan {
                    taps: full_plan.taps,
                    payment: base_payment,
                    hybrid_choices: full_plan.hybrid_choices,
                    requires_color_choice: full_plan.requires_color_choice,
                };
                if let Some(spell) = probe_standard_cast_with_plan(
                    session,
                    source,
                    zone,
                    &cost_text,
                    &combined_plan,
                    candidate_targets,
                ) {
                    return Some(spell);
                }
            }
        }
    }

    if !base_cost.has_x && (!stage1_ran_for_base || stage1_saw_payment_error) {
        let is_silent_optional_life = |spell: &CastOffer| {
            let has_life_discount = own_battlefield.iter().any(|&perm_id| {
                evaluated.get(perm_id).is_some_and(|ch| {
                    ch.active_battlefield_rules().any(|rule| {
                        matches!(
                            rule,
                            StaticContinuousAbility::CostModifier {
                                modifier: SpellCostModifier::OptionalPayLifeColorDiscount { .. },
                                ..
                            }
                        )
                    })
                })
            });
            has_life_discount
                && spell
                    .sample_command
                    .as_ref()
                    .and_then(|cmd| session.validate_command(cmd).ok())
                    .is_some_and(|cand| {
                        let before = game.life_total(session.actor);
                        let after = cand.state().execution().life_total(session.actor);
                        before.is_some() && after < before
                    })
        };
        let quoted_costs = quote_effective_cast_costs(session, source, candidate_targets);
        for effective in &quoted_costs {
            if effective == &base_cost {
                continue;
            }
            let effective_text = effective.format_mana_text();
            let mut ignored = false;
            for plan in session.spell_mana_plans(source, false, effective, mana_sources) {
                if let Some(spell) = probe_standard_cast_with_plan(
                    session,
                    source,
                    zone,
                    &effective_text,
                    &plan,
                    candidate_targets,
                )
                .or_else(|| {
                    probe_multi_target_cast(
                        session,
                        source,
                        zone,
                        native_prog,
                        &effective_text,
                        &plan,
                        &[],
                        candidate_targets,
                        &mut ignored,
                    )
                }) {
                    if effective.total() == 0 && is_silent_optional_life(&spell) {
                        continue;
                    }
                    return Some(spell);
                }
            }
        }
        if quoted_costs.is_empty() {
            for reduced_generic in (0..base_cost.generic).rev() {
                let mut reduced = base_cost.clone();
                reduced.generic = reduced_generic;
                let mut ignored = false;
                if let Some(plan) = session
                    .spell_mana_plans(source, false, &reduced, mana_sources)
                    .into_iter()
                    .next()
                    && let Some(spell) = probe_standard_cast_with_plan(
                        session,
                        source,
                        zone,
                        &cost_text,
                        &plan,
                        candidate_targets,
                    )
                    .or_else(|| {
                        probe_multi_target_cast(
                            session,
                            source,
                            zone,
                            native_prog,
                            &cost_text,
                            &plan,
                            &[],
                            candidate_targets,
                            &mut ignored,
                        )
                    })
                {
                    return Some(spell);
                }
            }
            if base_cost.total() > 0 {
                let free_plan = ManaPlan::free();
                let mut ignored = false;
                if let Some(spell) = probe_standard_cast_with_plan(
                    session,
                    source,
                    zone,
                    &cost_text,
                    &free_plan,
                    candidate_targets,
                )
                .or_else(|| {
                    probe_multi_target_cast(
                        session,
                        source,
                        zone,
                        native_prog,
                        &cost_text,
                        &free_plan,
                        &[],
                        candidate_targets,
                        &mut ignored,
                    )
                }) && !is_silent_optional_life(&spell)
                {
                    return Some(spell);
                }
            }
        }
    }

    None
}

fn quote_effective_cast_costs(
    session: &DecisionSession<'_>,
    spell_id: ObjectId,
    candidate_targets: &[TargetRef],
) -> Vec<ParsedManaCost> {
    let game = session.state.execution();
    let turn = session.state.turn();
    let try_target = |target: Option<TargetRef>| {
        game.quote_cast_mana_cost(
            session.actor,
            spell_id,
            target,
            CastingPayment::default(),
            None,
            turn,
        )
        .map(|quoted| ParsedManaCost::from_native(&quoted, &[], 0))
    };
    if let Some(quoted) = try_target(None) {
        return vec![quoted];
    }
    let mut out = Vec::new();
    for &t in candidate_targets {
        if let Some(quoted) = try_target(Some(t))
            && !out.contains(&quoted)
        {
            out.push(quoted);
        }
    }
    out
}

fn has_delve_ability(
    session: &DecisionSession<'_>,
    evaluated: &EvaluatedCharacteristics,
    native_char: Option<&ObjectCharacteristics>,
) -> bool {
    native_char.is_some_and(|c| {
        c.has_keyword(KeywordAbility::Delve)
            || session.state.execution().spell_has_granted_keyword(
                evaluated,
                c,
                session.actor,
                KeywordAbility::Delve,
            )
    })
}

fn probe_kicker_options(
    session: &DecisionSession<'_>,
    source: ObjectId,
    base_cost: &ParsedManaCost,
    prog: &Program,
    mana_sources: &[ManaSourceInfo],
    candidate_targets: &[TargetRef],
) -> Option<Vec<CastKickerOffer>> {
    if prog.additional_cast_costs.is_empty()
        || kicker_changes_targets(prog)
        || fixed_ordered_slots(Some(prog))
    {
        return None;
    }
    let quote = |index: u16, second_index: Option<u16>, times: u32, running: &ParsedManaCost| {
        let kicked = additional_cost_is_kicked(prog, usize::from(index))
            || second_index
                .is_some_and(|second| additional_cost_is_kicked(prog, usize::from(second)));
        session
            .spell_mana_plans_with_flags(
                source,
                SpellRestrictedSpendFlags {
                    kicked,
                    ..Default::default()
                },
                running,
                mana_sources,
            )
            .into_iter()
            .find_map(|plan| {
                let payment_opt = (!plan.payment.payment.spend.is_empty()
                    || plan.payment.use_granted_flashback
                    || !plan.payment.restricted_mana.is_empty())
                .then(|| plan.payment.clone());
                let mut add = vec![AdditionalCostChoice { index, times }];
                if let Some(second) = second_index {
                    add.push(AdditionalCostChoice {
                        index: second,
                        times: 1,
                    });
                }
                let make_cmd = |target: Option<TargetRef>| GameCommand::CastWithResources {
                    spell: source,
                    target,
                    payment: build_casting_payment(
                        session,
                        false,
                        payment_opt.as_ref(),
                        &[],
                        &add,
                        None,
                        None,
                        false,
                        &plan.hybrid_choices,
                        None,
                        None,
                    ),
                };
                let mut candidates = Vec::with_capacity(1 + candidate_targets.len());
                candidates.push(make_cmd(None));
                for &target in candidate_targets {
                    candidates.push(make_cmd(Some(target)));
                }
                let accepted = validate_cast_targets(session, &plan, &candidates);
                if accepted.is_empty() {
                    return None;
                }
                let untargeted = accepted.contains(&0);
                let legal_targets: Vec<TargetRef> = accepted
                    .into_iter()
                    .filter(|&i| i > 0)
                    .map(|i| candidate_targets[i - 1])
                    .collect();
                let label = if second_index.is_some() {
                    "Both kickers".to_owned()
                } else if times == 1 {
                    "Kicked".to_owned()
                } else {
                    format!("Kicked \u{00d7}{times}")
                };
                Some(CastKickerOffer {
                    hybrid_choices: plan.hybrid_choices.clone(),
                    index,
                    second_index,
                    times: u8::try_from(times).unwrap_or(u8::MAX),
                    label,
                    cost: running.format_mana_text(),
                    taps: plan.taps.clone(),
                    pay_sources: plan.pay_sources(),
                    payment: payment_opt,
                    targets: if untargeted {
                        None
                    } else {
                        Some(legal_targets)
                    },
                })
            })
    };

    let mut out = Vec::new();
    let mut independent = Vec::new();
    for (idx, cost) in prog.additional_cast_costs.iter().enumerate() {
        let Ok(index) = u16::try_from(idx) else {
            continue;
        };
        let (kicker_mana, max_times, is_multikicker): (&ManaCost, u32, bool) = match cost {
            AdditionalCastCost::Kicker(mana) => (mana, 1, false),
            AdditionalCastCost::Multikicker(mana) => (mana, u32::from(u8::MAX), true),
            _ => continue,
        };
        let kicker = ParsedManaCost::from_native(kicker_mana, &[], 0);
        let mut running = base_cost.clone();
        let mut reached_max = false;
        for times in 1..=max_times {
            running = running.with_extra_cost(&kicker);
            let Some(option) = quote(index, None, times, &running) else {
                break;
            };
            if out.len() >= MAX_DECISION_ITEMS {
                session.record_capacity_exceeded();
                return None;
            }
            out.push(option);
            if times == max_times {
                reached_max = true;
            }
        }
        if is_multikicker && reached_max {
            let next_running = running.with_extra_cost(&kicker);
            if quote(index, None, max_times.saturating_add(1), &next_running).is_some() {
                session.record_capacity_exceeded();
                return None;
            }
        }
        if max_times == 1 {
            independent.push((index, kicker));
        }
    }
    if let [(first, left), (second, right)] = independent.as_slice() {
        let combined = base_cost.with_extra_cost(left).with_extra_cost(right);
        if let Some(option) = quote(*first, Some(*second), 1, &combined) {
            if out.len() >= MAX_DECISION_ITEMS {
                session.record_capacity_exceeded();
                return None;
            }
            out.push(option);
        }
    }
    (!out.is_empty()).then_some(out)
}

#[allow(clippy::too_many_arguments)]
fn probe_resource_backed_cast(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    native_prog: Option<&Program>,
    evaluated: &EvaluatedCharacteristics,
    base_cost: &ParsedManaCost,
    cost_text: &str,
    mana_sources: &[ManaSourceInfo],
    own_hand: &[ObjectId],
    own_graveyard: &[ObjectId],
    own_battlefield: &[ObjectId],
    candidate_targets: &[TargetRef],
) -> Option<CastOffer> {
    let game = session.state.execution();
    let native_char = evaluated.get(source);

    let has_jump_start = native_char.is_some_and(|c| {
        c.has_keyword(KeywordAbility::JumpStart)
            || game.spell_has_granted_keyword(
                evaluated,
                c,
                session.actor,
                KeywordAbility::JumpStart,
            )
    });
    let has_retrace = native_char.is_some_and(|c| {
        c.has_keyword(KeywordAbility::Retrace)
            || game.spell_has_granted_keyword(evaluated, c, session.actor, KeywordAbility::Retrace)
    });
    if matches!(zone, ObjectZone::Graveyard(_)) && (has_jump_start || has_retrace) {
        let plans = session.spell_mana_plans(source, false, base_cost, mana_sources);
        let mut options = Vec::new();
        let mut first_spell: Option<CastOffer> = None;
        for (is_jump_start, prefix) in [(true, "jump-start"), (false, "retrace")] {
            if (is_jump_start && !has_jump_start) || (!is_jump_start && !has_retrace) {
                continue;
            }
            for (idx, &hand_card) in own_hand.iter().enumerate() {
                let res = NativeCastResource::Resource(if is_jump_start {
                    CastResource::JumpStart(hand_card)
                } else {
                    CastResource::Retrace(hand_card)
                });
                if let Some(spell) = plans.iter().find_map(|plan| {
                    probe_cast_with_resources_or_multi(
                        session,
                        source,
                        zone,
                        native_prog,
                        cost_text,
                        plan,
                        std::slice::from_ref(&res),
                        candidate_targets,
                    )
                }) {
                    if options.len() >= MAX_DECISION_ITEMS {
                        session.record_capacity_exceeded();
                        return None;
                    }
                    let name = session.object_name(hand_card);
                    options.push(spell_to_cost_option(
                        format!("{prefix}-{idx}"),
                        format!("Discard {name}"),
                        &spell,
                        vec![res],
                    ));
                    if first_spell.is_none() {
                        first_spell = Some(spell);
                    }
                }
            }
        }
        if let Some(mut spell) = first_spell {
            if !options.is_empty() {
                spell.cost_options = Some(options);
            }
            return Some(spell);
        }
    }

    if matches!(zone, ObjectZone::Graveyard(_)) {
        let gy_abilities_removed = native_char.is_some_and(|c| c.abilities.cast_abilities_removed);
        let mut escape_routes: Vec<(ParsedManaCost, usize, usize)> = Vec::new();
        if !gy_abilities_removed
            && let Some(ConditionalCastCost::Escape {
                mana,
                exile,
                min_card_types,
                ..
            }) = native_prog.and_then(|p| p.conditional_cost.as_ref())
        {
            escape_routes.push((
                ParsedManaCost::from_native(mana, &[], 0),
                usize::from(*exile),
                usize::from(*min_card_types),
            ));
        }
        if let Some(nc) = native_char {
            for kw in &nc.keywords {
                if let KeywordAbility::EscapeEqualToManaCost { exile } = kw {
                    let route = (base_cost.clone(), usize::from(*exile), 0usize);
                    if !escape_routes.contains(&route) {
                        escape_routes.push(route);
                    }
                }
            }
        }
        if !escape_routes.is_empty() {
            let other_gy: Vec<ObjectId> = own_graveyard
                .iter()
                .copied()
                .filter(|&h| h != source)
                .collect();
            let mut options = Vec::new();
            let mut first_spell: Option<CastOffer> = None;
            for (route_idx, (escape_cost, min_exile, min_card_types)) in
                escape_routes.into_iter().enumerate()
            {
                let Some(witness) =
                    select_escape_witness(session, evaluated, &other_gy, min_exile, min_card_types)
                else {
                    continue;
                };
                let resources: Vec<NativeCastResource> = witness
                    .into_iter()
                    .map(|id| NativeCastResource::Resource(CastResource::Escape(id)))
                    .collect();
                let count = resources.len();
                let escape_cost_text = escape_cost.format_mana_text();
                let plans = session.spell_mana_plans_with_flags(
                    source,
                    SpellRestrictedSpendFlags {
                        paid_alternative: true,
                        ..Default::default()
                    },
                    &escape_cost,
                    mana_sources,
                );
                if let Some(spell) = plans.iter().find_map(|plan| {
                    probe_cast_with_resources_alt(
                        session,
                        source,
                        zone,
                        native_prog,
                        &escape_cost_text,
                        plan,
                        &resources,
                        candidate_targets,
                    )
                }) {
                    if other_gy.len() > MAX_DECISION_ITEMS || options.len() >= MAX_DECISION_ITEMS {
                        session.record_capacity_exceeded();
                        return None;
                    }
                    let mut option = spell_to_cost_option(
                        format!("escape-{route_idx}-{count}"),
                        format!("Escape \u{2014} exile {count}"),
                        &spell,
                        resources,
                    );
                    option.use_alternative = true;
                    option.candidates.clone_from(&other_gy);
                    if first_spell.is_none() {
                        first_spell = Some(spell);
                    }
                    options.push(option);
                }
            }
            if let Some(mut spell) = first_spell {
                spell.cost_options = Some(options);
                return Some(spell);
            }
        }
    }

    if base_cost.generic > 0
        && !own_graveyard.is_empty()
        && has_delve_ability(session, evaluated, native_char)
    {
        let delve_opts = probe_delve_cost_options(
            session,
            source,
            zone,
            native_prog,
            base_cost,
            mana_sources,
            own_graveyard,
            candidate_targets,
        );
        if let Some(first) = delve_opts.first().cloned() {
            return Some(spell_from_cost_options(
                session, source, zone, &first, delve_opts,
            ));
        }
    }

    if native_prog.is_some_and(|p| p.discard_cast_cost)
        && let Some(plan) = session
            .spell_mana_plans(source, false, base_cost, mana_sources)
            .into_iter()
            .next()
    {
        let mut options = Vec::new();
        let mut first_spell: Option<CastOffer> = None;
        for (idx, &hand_card) in own_hand.iter().enumerate() {
            if hand_card == source {
                continue;
            }
            let res = NativeCastResource::Resource(CastResource::DiscardForSpell(hand_card));
            if let Some(spell) = probe_cast_with_resources_or_multi(
                session,
                source,
                zone,
                native_prog,
                cost_text,
                &plan,
                std::slice::from_ref(&res),
                candidate_targets,
            ) {
                if options.len() >= MAX_DECISION_ITEMS {
                    session.record_capacity_exceeded();
                    return None;
                }
                let name = session.object_name(hand_card);
                options.push(spell_to_cost_option(
                    format!("discard-{idx}"),
                    format!("Discard {name}"),
                    &spell,
                    vec![res],
                ));
                if first_spell.is_none() {
                    first_spell = Some(spell);
                }
            }
        }
        if let Some(mut spell) = first_spell {
            if !options.is_empty() {
                spell.cost_options = Some(options);
            }
            return Some(spell);
        }
    }

    if native_prog.is_some_and(|p| p.sacrifice_creature_cast_cost)
        && let Some(plan) = session
            .spell_mana_plans(source, false, base_cost, mana_sources)
            .into_iter()
            .next()
    {
        let mut options = Vec::new();
        let mut first_spell: Option<CastOffer> = None;
        for (idx, &perm) in own_battlefield.iter().enumerate() {
            let res = NativeCastResource::Resource(CastResource::SacrificeForSpell(perm));
            if let Some(spell) = probe_cast_with_resources_or_multi(
                session,
                source,
                zone,
                native_prog,
                cost_text,
                &plan,
                std::slice::from_ref(&res),
                candidate_targets,
            ) {
                if options.len() >= MAX_DECISION_ITEMS {
                    session.record_capacity_exceeded();
                    return None;
                }
                let name = session.object_name(perm);
                options.push(spell_to_cost_option(
                    format!("sac-{idx}"),
                    format!("Sacrifice {name}"),
                    &spell,
                    vec![res],
                ));
                if first_spell.is_none() {
                    first_spell = Some(spell);
                }
            }
        }
        if let Some(mut spell) = first_spell {
            if !options.is_empty() {
                spell.cost_options = Some(options);
            }
            return Some(spell);
        }
    }

    if !base_cost.has_x
        && let Some(prog) = native_prog
        && !prog.extra_cast_costs.is_empty()
    {
        let mut object_branches: Vec<(&'static str, Vec<ObjectId>)> = Vec::new();
        let mut extra_mana_branches: Vec<&ManaCost> = Vec::new();
        collect_extra_cast_branches(
            session,
            &prog.extra_cast_costs,
            source,
            own_hand,
            own_graveyard,
            own_battlefield,
            &mut object_branches,
            &mut extra_mana_branches,
        );
        if !object_branches.is_empty() {
            let mut options = Vec::new();
            let mut first_spell: Option<CastOffer> = None;
            if let Some(plan) = session
                .spell_mana_plans(source, false, base_cost, mana_sources)
                .into_iter()
                .next()
            {
                let mut seen_ids = BTreeSet::new();
                for (branch_idx, (verb, ids)) in object_branches.into_iter().enumerate() {
                    for (obj_idx, id) in ids.into_iter().enumerate() {
                        if !seen_ids.insert((verb, id)) {
                            continue;
                        }
                        let res = NativeCastResource::Resource(CastResource::ExtraCost(id));
                        if let Some(spell) = probe_cast_with_resources_or_multi(
                            session,
                            source,
                            zone,
                            native_prog,
                            cost_text,
                            &plan,
                            std::slice::from_ref(&res),
                            candidate_targets,
                        ) {
                            if options.len() >= MAX_DECISION_ITEMS {
                                session.record_capacity_exceeded();
                                return None;
                            }
                            let name = session.object_name(id);
                            options.push(spell_to_cost_option(
                                format!("extra-{branch_idx}-{obj_idx}"),
                                format!("{verb} {name}"),
                                &spell,
                                vec![res],
                            ));
                            if first_spell.is_none() {
                                first_spell = Some(spell);
                            }
                        }
                    }
                }
            }
            let spell_policy = game.cast_mana_spend_policy(session.actor, source);
            for (mana_idx, extra_mc) in extra_mana_branches.into_iter().enumerate() {
                let extra_parsed = ParsedManaCost::from_native(extra_mc, &[], 0);
                let combined_cost = base_cost.with_extra_cost(&extra_parsed);
                let extra_text = extra_parsed.format_mana_text();
                let combined_text = combined_cost.format_mana_text();
                if let Some(full_plan) = session
                    .spell_mana_plans(source, false, &combined_cost, mana_sources)
                    .into_iter()
                    .next()
                    && let Some(base_payment) = carve_base_payment(
                        base_cost,
                        &extra_parsed,
                        &full_plan.payment,
                        &spell_policy,
                    )
                {
                    let combined_plan = ManaPlan {
                        taps: full_plan.taps,
                        payment: base_payment,
                        hybrid_choices: full_plan.hybrid_choices,
                        requires_color_choice: full_plan.requires_color_choice,
                    };
                    let mut ignored = false;
                    if let Some(spell) = probe_standard_cast_with_plan(
                        session,
                        source,
                        zone,
                        &combined_text,
                        &combined_plan,
                        candidate_targets,
                    )
                    .or_else(|| {
                        probe_multi_target_cast(
                            session,
                            source,
                            zone,
                            native_prog,
                            &combined_text,
                            &combined_plan,
                            &[],
                            candidate_targets,
                            &mut ignored,
                        )
                    }) {
                        if options.len() >= MAX_DECISION_ITEMS {
                            session.record_capacity_exceeded();
                            return None;
                        }
                        options.push(spell_to_cost_option(
                            format!("pay-extra-{mana_idx}"),
                            format!("Pay {extra_text} instead"),
                            &spell,
                            Vec::new(),
                        ));
                        if first_spell.is_none() {
                            first_spell = Some(spell);
                        }
                    }
                }
            }
            if let Some(mut spell) = first_spell {
                if !options.is_empty() {
                    spell.cost_options = Some(options);
                }
                return Some(spell);
            }
        }
    }

    None
}

fn select_escape_witness(
    session: &DecisionSession<'_>,
    evaluated: &EvaluatedCharacteristics,
    other_gy: &[ObjectId],
    min_exile: usize,
    min_card_types: usize,
) -> Option<Vec<ObjectId>> {
    if min_card_types == 0 {
        if min_exile == 0 || other_gy.len() < min_exile {
            return None;
        }
        return Some(other_gy[..min_exile].to_vec());
    }
    let mut picked = Vec::new();
    let mut used = vec![false; other_gy.len()];
    let mut seen_types = BTreeSet::new();
    for (idx, &id) in other_gy.iter().enumerate() {
        if seen_types.len() >= min_card_types {
            break;
        }
        let types: BTreeSet<CardType> = evaluated
            .get(id)
            .map(|c| c.current_types.iter().copied().collect())
            .or_else(|| {
                session
                    .printed_program(id)
                    .map(|p| p.card_types.iter().copied().collect())
            })
            .unwrap_or_default();
        if types.iter().any(|ty| !seen_types.contains(ty)) {
            seen_types.extend(types);
            used[idx] = true;
            picked.push(id);
        }
    }
    if seen_types.len() < min_card_types {
        return None;
    }
    for (idx, &id) in other_gy.iter().enumerate() {
        if picked.len() >= min_exile {
            break;
        }
        if !used[idx] {
            used[idx] = true;
            picked.push(id);
        }
    }
    (picked.len() >= min_exile && !picked.is_empty()).then_some(picked)
}

#[allow(clippy::too_many_arguments)]
fn probe_delve_cost_options(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    native_prog: Option<&Program>,
    base_cost: &ParsedManaCost,
    mana_sources: &[ManaSourceInfo],
    own_graveyard: &[ObjectId],
    candidate_targets: &[TargetRef],
) -> Vec<CastCostOption> {
    let other_gy: Vec<ObjectId> = own_graveyard
        .iter()
        .copied()
        .filter(|&h| h != source)
        .collect();
    let max_delve = other_gy.len().min(base_cost.generic as usize);
    let mut out = Vec::new();
    for count in (1..=max_delve).rev() {
        let mut reduced = base_cost.clone();
        reduced.generic -= count as u32;
        let reduced_text = reduced.format_mana_text();
        let Some(plan) = session
            .spell_mana_plans(source, false, &reduced, mana_sources)
            .into_iter()
            .next()
        else {
            continue;
        };
        if count == 1 && other_gy.len() == 1 {
            for (idx, &card) in other_gy.iter().enumerate() {
                let res = vec![NativeCastResource::Resource(CastResource::Delve(card))];
                if let Some(spell) = probe_cast_with_resources_or_multi(
                    session,
                    source,
                    zone,
                    native_prog,
                    &reduced_text,
                    &plan,
                    &res,
                    candidate_targets,
                ) {
                    if out.len() >= MAX_DECISION_ITEMS {
                        session.record_capacity_exceeded();
                        return Vec::new();
                    }
                    let name = session.object_name(card);
                    out.push(spell_to_cost_option(
                        format!("delve-1-{idx}"),
                        format!("Delve 1 \u{2014} Exile {name}"),
                        &spell,
                        res,
                    ));
                }
            }
        } else {
            let chosen = &other_gy[..count];
            let resources: Vec<NativeCastResource> = chosen
                .iter()
                .copied()
                .map(|id| NativeCastResource::Resource(CastResource::Delve(id)))
                .collect();
            if let Some(spell) = probe_cast_with_resources_or_multi(
                session,
                source,
                zone,
                native_prog,
                &reduced_text,
                &plan,
                &resources,
                candidate_targets,
            ) {
                if other_gy.len() > MAX_DECISION_ITEMS || out.len() >= MAX_DECISION_ITEMS {
                    session.record_capacity_exceeded();
                    return Vec::new();
                }
                let mut option = spell_to_cost_option(
                    format!("delve-{count}"),
                    format!("Delve \u{2014} exile {count}"),
                    &spell,
                    resources,
                );
                option.candidates.clone_from(&other_gy);
                out.push(option);
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn collect_extra_cast_branches<'a>(
    session: &DecisionSession<'_>,
    costs: &'a [ExtraActivationCost],
    source: ObjectId,
    own_hand: &[ObjectId],
    own_graveyard: &[ObjectId],
    own_battlefield: &[ObjectId],
    object_branches: &mut Vec<(&'static str, Vec<ObjectId>)>,
    extra_mana_branches: &mut Vec<&'a ManaCost>,
) {
    let cards = session.state.execution().window().cards();
    for extra in costs {
        match extra {
            ExtraActivationCost::SacrificePermanent { count, .. }
                if count.is_none_or(|c| c.get() == 1) =>
            {
                if !own_battlefield.is_empty() {
                    object_branches.push(("Sacrifice", own_battlefield.to_vec()));
                }
            }
            ExtraActivationCost::DiscardCards {
                count,
                whole_hand: false,
                random: false,
                ..
            } if count.is_none_or(|c| c.get() == 1) => {
                let ids: Vec<ObjectId> =
                    own_hand.iter().copied().filter(|&h| h != source).collect();
                if !ids.is_empty() {
                    object_branches.push(("Discard", ids));
                }
            }
            ExtraActivationCost::ExileObjects { zone, count, .. }
                if count.is_none_or(|c| c.get() == 1) =>
            {
                let ids: Vec<ObjectId> = match zone {
                    CostExileZone::Graveyard => own_graveyard
                        .iter()
                        .copied()
                        .filter(|&h| h != source)
                        .collect(),
                    CostExileZone::Hand => {
                        own_hand.iter().copied().filter(|&h| h != source).collect()
                    }
                    CostExileZone::Battlefield => own_battlefield.to_vec(),
                    _ => Vec::new(),
                };
                if !ids.is_empty() {
                    object_branches.push(("Exile", ids));
                }
            }
            ExtraActivationCost::TapPermanent { count, .. }
                if count.is_none_or(|c| c.get() == 1) =>
            {
                let ids: Vec<ObjectId> = own_battlefield
                    .iter()
                    .copied()
                    .filter(|&id| cards.get(id).is_some_and(|c| c.tapped() == Some(false)))
                    .collect();
                if !ids.is_empty() {
                    object_branches.push(("Tap", ids));
                }
            }
            ExtraActivationCost::BouncePermanent { count, .. }
                if count.is_none_or(|c| c.get() == 1) =>
            {
                if !own_battlefield.is_empty() {
                    object_branches.push(("Return", own_battlefield.to_vec()));
                }
            }
            ExtraActivationCost::PayMana(mc) => extra_mana_branches.push(mc),
            ExtraActivationCost::Either(a, b) => {
                collect_extra_cast_branches(
                    session,
                    std::slice::from_ref(a.as_ref()),
                    source,
                    own_hand,
                    own_graveyard,
                    own_battlefield,
                    object_branches,
                    extra_mana_branches,
                );
                collect_extra_cast_branches(
                    session,
                    std::slice::from_ref(b.as_ref()),
                    source,
                    own_hand,
                    own_graveyard,
                    own_battlefield,
                    object_branches,
                    extra_mana_branches,
                );
            }
            _ => {}
        }
    }
}

pub fn carve_base_payment(
    base_cost: &ParsedManaCost,
    extra_cost: &ParsedManaCost,
    full_payment: &NativePayment,
    policy: &ManaSpendPolicy,
) -> Option<NativePayment> {
    let mut available: BTreeMap<ManaType, u32> = BTreeMap::new();
    for entry in &full_payment.payment.spend {
        let n = rules_int_to_u32(&entry.amount);
        if n > 0 {
            *available.entry(entry.mana_type).or_insert(0) += n;
        }
    }
    let mut base_spend: BTreeMap<ManaType, u32> = BTreeMap::new();
    let supply: [u32; 6] =
        std::array::from_fn(|i| available.get(&ManaType::ALL[i]).copied().unwrap_or(0));
    let base_demand: [u32; 6] = std::array::from_fn(|i| {
        base_cost
            .colored
            .get(&ManaType::ALL[i])
            .copied()
            .unwrap_or(0)
    });
    let extra_demand: [u32; 6] = std::array::from_fn(|i| {
        extra_cost
            .colored
            .get(&ManaType::ALL[i])
            .copied()
            .unwrap_or(0)
    });
    let combined_demand: [u32; 6] =
        std::array::from_fn(|i| base_demand[i].saturating_add(extra_demand[i]));
    let total_demand: u32 = combined_demand.iter().sum();
    if total_demand > 0 {
        const N: usize = 14;
        const SRC: usize = 0;
        const SINK: usize = 13;
        let mut cap = [[0i64; N]; N];
        let mut flow = [[0i64; N]; N];
        for i in 0..6 {
            cap[SRC][1 + i] = i64::from(supply[i]);
            cap[7 + i][SINK] = i64::from(combined_demand[i]);
            for j in 0..6 {
                if policy.can_pay_pip(ManaType::ALL[i], ManaType::ALL[j]) {
                    cap[1 + i][7 + j] = i64::from(supply[i].min(combined_demand[j]));
                }
            }
        }
        let mut pushed = 0i64;
        for i in 0..6 {
            if policy.can_pay_pip(ManaType::ALL[i], ManaType::ALL[i])
                && supply[i] > 0
                && combined_demand[i] > 0
            {
                let take = i64::from(supply[i].min(combined_demand[i]));
                flow[SRC][1 + i] = take;
                flow[1 + i][SRC] = -take;
                flow[1 + i][7 + i] = take;
                flow[7 + i][1 + i] = -take;
                flow[7 + i][SINK] = take;
                flow[SINK][7 + i] = -take;
                pushed += take;
            }
        }
        while pushed < i64::from(total_demand) {
            let mut parent = [None; N];
            let mut queue = VecDeque::new();
            parent[SRC] = Some(SRC);
            queue.push_back(SRC);
            while let Some(u) = queue.pop_front() {
                if u == SINK {
                    break;
                }
                for v in 0..N {
                    if parent[v].is_none() && cap[u][v] > flow[u][v] {
                        parent[v] = Some(u);
                        queue.push_back(v);
                    }
                }
            }
            if parent[SINK].is_none() {
                break;
            }
            let mut aug = i64::MAX;
            let mut v = SINK;
            while v != SRC {
                let u = parent[v].unwrap();
                aug = aug.min(cap[u][v] - flow[u][v]);
                v = u;
            }
            let mut v = SINK;
            while v != SRC {
                let u = parent[v].unwrap();
                flow[u][v] += aug;
                flow[v][u] -= aug;
                v = u;
            }
            pushed += aug;
        }
        if pushed < i64::from(total_demand) {
            return None;
        }
        let mut base_used = [0u32; 6];
        let mut total_pip_used = [0u32; 6];
        for j in 0..6 {
            let mut need_base = base_demand[j];
            for i in 0..6 {
                let edge = flow[1 + i][7 + j].max(0) as u32;
                if edge == 0 {
                    continue;
                }
                total_pip_used[i] = total_pip_used[i].saturating_add(edge);
                let to_base = edge.min(need_base);
                if to_base > 0 {
                    base_used[i] = base_used[i].saturating_add(to_base);
                    need_base -= to_base;
                }
            }
        }
        for (i, &color) in ManaType::ALL.iter().enumerate() {
            if total_pip_used[i] > 0 {
                let avail = available.get_mut(&color)?;
                *avail = avail.checked_sub(total_pip_used[i])?;
            }
            if base_used[i] > 0 {
                *base_spend.entry(color).or_insert(0) += base_used[i];
            }
        }
    }
    let mut generic_left = base_cost.generic;
    for (&color, avail) in &mut available {
        if generic_left == 0 {
            break;
        }
        let take = (*avail).min(generic_left);
        if take > 0 {
            *avail -= take;
            *base_spend.entry(color).or_insert(0) += take;
            generic_left -= take;
        }
    }
    if generic_left > 0 {
        return None;
    }
    let mut restricted_mana = Vec::new();
    let mut restricted_budget = base_spend.clone();
    for lot in &full_payment.restricted_mana {
        let lot_amt = rules_int_to_u32(&lot.amount);
        if let Some(left) = restricted_budget.get_mut(&lot.mana_type) {
            let take = lot_amt.min(*left);
            if take > 0 {
                *left -= take;
                restricted_mana.push(RestrictedManaSpend {
                    mana_type: lot.mana_type,
                    restriction: lot.restriction.clone(),
                    amount: i64::from(take).into(),
                });
            }
        }
    }
    Some(NativePayment {
        payment: ManaPayment {
            from_lots: BTreeMap::new(),
            spend: build_spend_vec(base_spend),
        },
        restricted_mana,
        ..NativePayment::default()
    })
}

pub(crate) fn spell_to_cost_option(
    id: String,
    label: String,
    spell: &CastOffer,
    resources: Vec<NativeCastResource>,
) -> CastCostOption {
    let mut seen_pay = BTreeSet::new();
    let pay_sources: Vec<ObjectId> = spell
        .pay_sources
        .iter()
        .copied()
        .filter(|h| seen_pay.insert(*h))
        .collect();
    let (face, adventure, use_alternative, hybrid_choices, additional, gift_recipient, intent) =
        match &spell.sample_command {
            Some(GameCommand::CastWithResources { payment, .. }) => {
                let face = if payment.fused {
                    Some(CastFace::SplitBoth)
                } else if payment.disturb {
                    Some(CastFace::Disturb)
                } else if payment.modal_back {
                    Some(CastFace::ModalBack)
                } else if payment.prototype {
                    Some(CastFace::Prototype)
                } else if payment.prepare {
                    Some(CastFace::Prepare)
                } else {
                    match payment.split_half {
                        Some(crate::program::SplitHalf::Left) => Some(CastFace::SplitLeft),
                        Some(crate::program::SplitHalf::Right) => Some(CastFace::SplitRight),
                        Some(crate::program::SplitHalf::Extra(index)) => {
                            Some(CastFace::SplitExtra { index })
                        }
                        None => None,
                    }
                };
                let additional: Vec<AdditionalCostChoice> = payment
                    .additional
                    .iter()
                    .filter_map(|(&idx, n)| {
                        let times = rules_int_to_u32(n);
                        (times > 0).then(|| AdditionalCostChoice {
                            index: u16::try_from(idx).unwrap_or(u16::MAX),
                            times,
                        })
                    })
                    .collect();
                let mut intent_val = CastIntent::default();
                for &src in &payment.static_optional_life {
                    if intent_val.life_source.is_none() {
                        intent_val.life_source = Some(src);
                    } else {
                        intent_val.extra_life_sources.push(src);
                    }
                }
                for (&src, amt) in &payment.static_optional_mana {
                    let n = rules_int_to_u32(amt);
                    if intent_val.counter_source.is_none() {
                        intent_val.counter_source = Some(src);
                        intent_val.counter_mana = Some(n);
                    } else {
                        intent_val.extra_counter_payments.push((src, n));
                    }
                }
                intent_val.assistant_seat = payment.assist_player;
                intent_val.open_mana_window = payment.open_mana_window;
                let has_intent = intent_val.life_source.is_some()
                    || intent_val.counter_source.is_some()
                    || intent_val.assistant_seat.is_some()
                    || intent_val.open_mana_window;
                (
                    face,
                    payment.adventure,
                    payment.use_alternative,
                    payment.hybrid_choices.clone(),
                    additional,
                    payment.gift_recipient,
                    has_intent.then_some(intent_val),
                )
            }
            _ => (
                None,
                false,
                false,
                spell.hybrid_choices.clone(),
                Vec::new(),
                None,
                None,
            ),
        };

    CastCostOption {
        mode_slots: Vec::new(),
        target_query: spell.target_query,
        target_plans: spell.target_plans.clone(),
        x: None,
        additional,
        intent,
        gift_recipient,
        face,
        adventure,
        use_alternative,
        hybrid_choices,
        candidates: Vec::new(),
        id,
        label: truncate_utf8_bytes(&label, 256),
        cost: spell.cost_text.clone(),
        taps: spell.taps.clone(),
        pay_sources,
        payment: spell.payment.clone(),
        resources,
        targets: if spell.untargeted || spell.slots.is_some() {
            None
        } else {
            Some(spell.legal_targets.clone())
        },
        slots: spell.slots.clone(),
        use_slot_targets: spell.use_slot_targets,
    }
}

fn spell_from_cost_options(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    first: &CastCostOption,
    options: Vec<CastCostOption>,
) -> CastOffer {
    let slots = first.slots.as_deref().unwrap_or_default();
    let targets: Vec<TargetRef> = slots
        .first()
        .and_then(|slot| slot.tuples.first())
        .cloned()
        .or_else(|| {
            let [first_slot, second_slot] = slots else {
                return None;
            };
            let row = first_slot.second_target_masks.first()?;
            let j = (0..second_slot.targets.len()).find(|j| row[j / 32] & (1 << (j % 32)) != 0)?;
            Some(vec![first_slot.targets[0], second_slot.targets[j]])
        })
        .unwrap_or_else(|| {
            slots
                .iter()
                .filter_map(|slot| slot.targets.first().copied())
                .collect()
        });
    let division = slots.first().and_then(|s| s.division.as_ref());
    let (mut fixed_targets, slot_targets) = if first.use_slot_targets {
        (
            Vec::new(),
            grouped_native_picks(
                &targets,
                &slots.iter().filter_map(|s| s.group).collect::<Vec<_>>(),
            ),
        )
    } else {
        (targets, Vec::new())
    };
    let permanent_targets =
        if division.is_some() || slots.first().is_some_and(|s| s.group.is_some()) {
            std::mem::take(&mut fixed_targets)
        } else {
            Vec::new()
        };
    let mut cast_pay = build_casting_payment(
        session,
        first.use_alternative,
        first.payment.as_ref(),
        &first.resources,
        &first.additional,
        first.intent.as_ref(),
        first.face,
        first.adventure,
        &first.hybrid_choices,
        first.x,
        first.gift_recipient,
    );
    cast_pay.fixed_targets = fixed_targets;
    cast_pay.permanent_targets = permanent_targets;
    cast_pay.slot_targets = slot_targets;
    cast_pay.target_division = division.iter().map(|d| d.total.clone()).collect();
    CastOffer {
        target_query: first.target_query,
        target_plans: first.target_plans.clone(),
        source,
        zone,
        untargeted: first.targets.is_none() && first.slots.is_none(),
        legal_targets: first.targets.clone().unwrap_or_default(),
        cost_text: first.cost.clone(),
        pay_sources: first.pay_sources.clone(),
        taps: first.taps.clone(),
        payment: first.payment.clone(),
        hybrid_choices: first.hybrid_choices.clone(),
        modes: None,
        choose: None,
        kicker_options: None,
        x_choices: None,
        slots: first.slots.clone(),
        use_slot_targets: first.use_slot_targets,
        resources: first.resources.clone(),
        x_resources: Vec::new(),
        cost_options: Some(options),
        sample_command: Some(GameCommand::CastWithResources {
            spell: source,
            target: first.targets.as_ref().and_then(|t| t.first().copied()),
            payment: cast_pay,
        }),
    }
}

fn probe_mode_prices(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    base: &ParsedManaCost,
    sources: &[ManaSourceInfo],
    candidates: &[TargetRef],
    program: Option<&Program>,
) -> Option<CastOffer> {
    let ProgramKind::Spell(spell) = &program?.kind else {
        return None;
    };
    let spec = spell.modes.as_ref()?;
    let count = spec.additional.len() + 1;
    let pawprint_repeat = spec.pawprint_budget.is_some() && spec.allow_repeat;
    if count > 8
        || base.has_x
        || spec.random
        || (spec.allow_repeat && !pawprint_repeat)
        || spec.up_to_x
        || spec.dynamic_count.is_some()
        || spec.kicked_count.is_some()
        || (spec.mode_costs.is_empty()
            && spec.escalate_mana.is_none()
            && spec.escalate_extra_costs.is_empty()
            && spec.minimum == spec.maximum
            && spec.conditional_maximum.is_none()
            && spec.pawprint_budget.is_none()
            && !spec.distinct_targets
            && spec.uniqueness == ModalUniqueness::None
            && (spec.minimum <= 1
                || std::iter::once(&spell.body)
                    .chain(&spec.additional)
                    .filter(|body| matches!(*body.target, BodyTarget::None))
                    .count()
                    >= usize::from(spec.minimum - 1)))
    {
        return None;
    }
    let labels: Vec<&str> = session
        .rules_text(source)
        .map(|text| {
            text.lines()
                .filter_map(|line| {
                    let line = line.trim();
                    line.strip_prefix("\u{2022} ").or_else(|| {
                        line.strip_prefix("+ ")
                            .and_then(|s| s.split_once(" \u{2014} ").map(|(_, l)| l))
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let bodies: Vec<_> = std::iter::once(&spell.body)
        .chain(&spec.additional)
        .collect();
    let mut first = None;
    let mut options = Vec::new();
    let maximum = spec
        .conditional_maximum
        .as_ref()
        .map_or(spec.maximum, |(_, n)| *n);
    let mut combinations: Vec<(String, Vec<usize>)> = Vec::new();
    if let Some(budget) = spec.pawprint_budget
        && spec.allow_repeat
    {
        #[allow(clippy::too_many_arguments)]
        fn collect_pawprints(
            start: usize,
            count: usize,
            budget_left: u8,
            min_len: usize,
            max_len: usize,
            costs: &[u8],
            current: &mut Vec<usize>,
            out: &mut Vec<(String, Vec<usize>)>,
            overflow: &mut bool,
        ) {
            if *overflow {
                return;
            }
            if (min_len..=max_len).contains(&current.len()) && !current.is_empty() {
                if current.len() > 8 || out.len() >= MAX_DECISION_ITEMS {
                    *overflow = true;
                    return;
                }
                let key = current
                    .iter()
                    .map(|idx| idx.to_string())
                    .collect::<Vec<_>>()
                    .join("-");
                out.push((format!("modes-p-{key}"), current.clone()));
            }
            if current.len() >= max_len {
                return;
            }
            for idx in start..count {
                let cost = costs.get(idx).copied().unwrap_or(1).max(1);
                if cost <= budget_left {
                    current.push(idx);
                    collect_pawprints(
                        idx,
                        count,
                        budget_left - cost,
                        min_len,
                        max_len,
                        costs,
                        current,
                        out,
                        overflow,
                    );
                    current.pop();
                    if *overflow {
                        return;
                    }
                }
            }
        }
        let max_len = if maximum == 0 {
            usize::from(budget)
        } else {
            usize::from(maximum)
        };
        let mut current = Vec::new();
        let mut pawprint_overflow = false;
        collect_pawprints(
            0,
            count,
            budget,
            usize::from(spec.minimum),
            max_len,
            &spec.mode_pawprint_costs,
            &mut current,
            &mut combinations,
            &mut pawprint_overflow,
        );
        if pawprint_overflow {
            session.record_capacity_exceeded();
            return None;
        }
    } else {
        for mask in 1u16..(1 << count) {
            if !(spec.minimum..=maximum).contains(&(mask.count_ones() as u8)) {
                continue;
            }
            let picked: Vec<usize> = (0..count).filter(|&i| mask & (1 << i) != 0).collect();
            combinations.push((format!("modes-{mask}"), picked));
        }
    }

    for (combo_id, picked) in combinations {
        let mut price = base.clone();
        let mut mode_slots = Vec::new();
        let mut names = Vec::new();
        let mut slots = Vec::new();
        for index in picked {
            let body = bodies[index];
            if let Some(cost) = spec.mode_costs.get(index) {
                price = price.with_extra_cost(&ParsedManaCost::from_native(cost, &[], 0));
            }
            if !mode_slots.is_empty()
                && let Some(extra) = &spec.escalate_mana
            {
                price = price.with_extra_cost(&ParsedManaCost::from_native(extra, &[], 0));
            }
            let targeted = !matches!(*body.target, BodyTarget::None);
            if targeted {
                slots.push(body_candidates(
                    session,
                    body,
                    candidates,
                    MAX_DECISION_ITEMS,
                ));
            }
            mode_slots.push((index as u8, targeted));
            names.push(
                labels
                    .get(index)
                    .map_or_else(|| format!("Mode {}", index + 1), |s| (*s).to_string()),
            );
        }
        let escalate_costs =
            crate::effects::EffectWindow::escalate_extra_costs_for_modes(spec, mode_slots.len());
        let escalate_selections = if !escalate_costs.is_empty() {
            let sel = session.extra_cost_object_selections(source, &escalate_costs, false);
            if sel.examples.is_empty() {
                continue;
            }
            Some(sel)
        } else {
            None
        };
        let mut escalate_witnesses: Vec<Vec<NativeCastResource>> = Vec::new();
        if let Some(sel) = &escalate_selections {
            let mana_ids: BTreeSet<ObjectId> = sources.iter().map(|s| s.source).collect();
            if !sel.steps.is_empty() {
                let mut reordered_steps = Vec::with_capacity(sel.steps.len());
                for step in &sel.steps {
                    let mut cands: Vec<ObjectId> = step
                        .candidates
                        .iter()
                        .copied()
                        .filter(|h| !mana_ids.contains(h))
                        .collect();
                    cands.extend(
                        step.candidates
                            .iter()
                            .copied()
                            .filter(|h| mana_ids.contains(h)),
                    );
                    reordered_steps.push((step.kind, step.count, cands));
                }
                let demands: Vec<_> = reordered_steps
                    .iter()
                    .map(|(kind, count, cands)| ObjectDemand {
                        candidates: cands.as_slice(),
                        count: usize::from(*count),
                        reveal: *kind == ObjectCostKind::Reveal,
                    })
                    .collect();
                if let Some(alt_ids) = object_payment(&demands) {
                    escalate_witnesses.push(
                        alt_ids
                            .into_iter()
                            .map(|id| NativeCastResource::Resource(CastResource::ExtraCost(id)))
                            .collect(),
                    );
                }
            }
            if let Some(first_ids) = sel.examples.first() {
                let first_res: Vec<NativeCastResource> = first_ids
                    .iter()
                    .copied()
                    .map(|id| NativeCastResource::Resource(CastResource::ExtraCost(id)))
                    .collect();
                if !escalate_witnesses.contains(&first_res) {
                    escalate_witnesses.push(first_res);
                }
            }
        } else {
            escalate_witnesses.push(Vec::new());
        }

        let Some((escalate_resources, spell)) =
            escalate_witnesses.into_iter().find_map(|esc_res| {
                let reserved: BTreeSet<ObjectId> = esc_res.iter().map(|r| r.source()).collect();
                let filtered_sources: Vec<ManaSourceInfo> = if reserved.is_empty() {
                    sources.to_vec()
                } else {
                    sources
                        .iter()
                        .filter(|s| !reserved.contains(&s.source))
                        .cloned()
                        .collect()
                };
                session
                    .spell_mana_plans(source, false, &price, &filtered_sources)
                    .into_iter()
                    .find_map(|plan| {
                        probe_target_groups(
                            session,
                            source,
                            zone,
                            &price.format_mana_text(),
                            &plan,
                            &esc_res,
                            false,
                            &mut false,
                            false,
                            slots.clone(),
                            None,
                            None,
                            None,
                            false,
                            false,
                            &[],
                            GroupPrice {
                                mode_slots: &mode_slots,
                                ..Default::default()
                            },
                        )
                    })
                    .map(|spell| (esc_res, spell))
            })
        else {
            continue;
        };
        if options.len() >= MAX_DECISION_ITEMS {
            session.record_capacity_exceeded();
            return None;
        }
        let mut option =
            spell_to_cost_option(combo_id, names.join(" + "), &spell, escalate_resources);
        if let Some(sel) = escalate_selections {
            if !sel.candidates.is_empty() {
                option.candidates = sel.candidates;
            } else if !sel.steps.is_empty() {
                let mut merged = Vec::new();
                let mut seen = BTreeSet::new();
                for step in sel.steps {
                    for id in step.candidates {
                        if seen.insert(id) {
                            if merged.len() >= MAX_DECISION_ITEMS {
                                session.record_capacity_exceeded();
                                return None;
                            }
                            merged.push(id);
                        }
                    }
                }
                option.candidates = merged;
            }
        }
        option.mode_slots = mode_slots;
        options.push(option);
        first.get_or_insert(spell);
    }
    let mut first = first?;
    first.cost_options = Some(options);
    Some(first)
}

fn probe_modal_spell(
    session: &DecisionSession<'_>,
    source: ObjectId,
    zone: ObjectZone,
    cost_text: &str,
    plan: &ManaPlan,
    candidate_targets: &[TargetRef],
    program: Option<&Program>,
) -> Option<CastOffer> {
    let ProgramKind::Spell(spell) = &program?.kind else {
        return None;
    };
    let spec = spell.modes.as_ref()?;
    let count = spec.additional.len() + 1;
    let mode_count = u8::try_from(count).ok().filter(|&n| n <= 16)?;
    let bullet_labels: Vec<String> = session
        .rules_text(source)
        .map(|text| {
            text.lines()
                .filter_map(|line| {
                    let line = line.trim();
                    line.strip_prefix("\u{2022} ")
                        .map(|rest| rest.trim().to_owned())
                        .filter(|s| !s.is_empty())
                })
                .collect()
        })
        .unwrap_or_default();

    if spec.minimum != spec.maximum
        || spec.minimum > 8
        || spec.distinct_targets
        || spec.uniqueness != ModalUniqueness::None
        || spec.random
        || spec.dynamic_count.is_some()
        || spec.conditional_maximum.is_some()
        || spec.pawprint_budget.is_some()
        || spec.up_to_x
        || !spec.mode_costs.is_empty()
        || spec.escalate_mana.is_some()
        || !spec.escalate_extra_costs.is_empty()
    {
        return None;
    }

    let mut partners = Vec::new();
    let mut choose = 1u8;
    let mut allow_repeat = false;
    if spec.minimum > 1 {
        choose = spec.minimum;
        allow_repeat = spec.allow_repeat;
        for (index, body) in std::iter::once(&spell.body)
            .chain(&spec.additional)
            .enumerate()
        {
            if matches!(*body.target, BodyTarget::None) {
                partners.push(u8::try_from(index).ok()?);
            }
        }
        if !allow_repeat && partners.len() < usize::from(choose - 1) {
            return None;
        }
    }
    let payment_opt = (!plan.payment.payment.spend.is_empty()
        || !plan.payment.restricted_mana.is_empty())
    .then(|| plan.payment.clone());
    let mut candidates = Vec::new();
    for mode_idx in 0u8..mode_count {
        let untargeted = partners.contains(&mode_idx);
        let targets = std::iter::once(None).chain(
            candidate_targets
                .iter()
                .filter(|_| !untargeted)
                .copied()
                .map(Some),
        );
        for target in targets {
            let mut modes: Vec<CastMode> = partners
                .iter()
                .copied()
                .filter(|&mode| mode != mode_idx)
                .take(usize::from(choose - 1))
                .map(|mode| CastMode {
                    mode,
                    target: None,
                    targets: Vec::new(),
                })
                .collect();
            if allow_repeat {
                modes = vec![
                    CastMode {
                        mode: mode_idx,
                        target,
                        targets: Vec::new(),
                    };
                    usize::from(choose - 1)
                ];
            }
            if modes.len() != usize::from(choose - 1) {
                continue;
            }
            modes.push(CastMode {
                mode: mode_idx,
                target,
                targets: Vec::new(),
            });
            modes.sort_by_key(|choice| choice.mode);
            let mut pay = build_casting_payment(
                session,
                false,
                payment_opt.as_ref(),
                &[],
                &[],
                None,
                None,
                false,
                &plan.hybrid_choices,
                None,
                None,
            );
            pay.modes = modes;
            candidates.push(GameCommand::CastWithResources {
                spell: source,
                target: None,
                payment: pay,
            });
        }
    }
    let accepted = session.validate_candidates_with_plan(plan, &candidates);
    let first = *accepted.first()?;
    let mut per_mode_untargeted = vec![false; usize::from(mode_count)];
    let mut per_mode_targets: Vec<Vec<TargetRef>> = vec![Vec::new(); usize::from(mode_count)];
    for &idx in &accepted {
        let GameCommand::CastWithResources { payment, .. } = &candidates[idx] else {
            return None;
        };
        for choice in &payment.modes {
            let slot = usize::from(choice.mode);
            if let Some(target) = choice.target {
                if !per_mode_targets[slot].contains(&target) {
                    per_mode_targets[slot].push(target);
                }
            } else {
                per_mode_untargeted[slot] = true;
            }
        }
    }
    let mode_offers: Vec<CastModeOffer> = (0u8..mode_count)
        .map(|m| {
            let slot = usize::from(m);
            let label = bullet_labels
                .get(slot)
                .cloned()
                .unwrap_or_else(|| format!("Mode {}", m + 1));
            if per_mode_untargeted[slot] {
                CastModeOffer {
                    mode: m,
                    allow_repeat,
                    label,
                    targets: None,
                    unavailable_reason: None,
                }
            } else if !per_mode_targets[slot].is_empty() {
                CastModeOffer {
                    mode: m,
                    allow_repeat,
                    label,
                    targets: Some(per_mode_targets[slot].clone()),
                    unavailable_reason: None,
                }
            } else {
                CastModeOffer {
                    mode: m,
                    allow_repeat,
                    label,
                    targets: Some(Vec::new()),
                    unavailable_reason: Some("No legal targets".to_owned()),
                }
            }
        })
        .collect();
    Some(CastOffer {
        target_query: None,
        target_plans: Vec::new(),
        source,
        zone,
        untargeted: true,
        legal_targets: Vec::new(),
        cost_text: cost_text.to_owned(),
        pay_sources: plan.pay_sources(),
        taps: plan.taps.clone(),
        payment: payment_opt,
        hybrid_choices: plan.hybrid_choices.clone(),
        modes: (!mode_offers.is_empty()).then_some(mode_offers),
        choose: (choose > 1).then_some(choose),
        kicker_options: None,
        x_choices: None,
        slots: None,
        use_slot_targets: false,
        x_resources: Vec::new(),
        cost_options: None,
        resources: Vec::new(),
        sample_command: Some(candidates[first].clone()),
    })
}
