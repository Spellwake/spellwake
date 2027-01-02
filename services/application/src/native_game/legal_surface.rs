//! Thin viewer-scoped adapter over the authoritative engine `DecisionSession`.
//!
//! All rules discovery, mana planning, target search, price paging, and action
//! verification live in `spellwake_engine::decision_session`. This module owns
//! only viewer privacy filtering, opaque handle binding, and session paging.
use super::translate::{self, translate_wire_payment};
pub(crate) use super::translate::{empty_payment, native_mana_color, wire_mana_color};
use super::*;
use crate::player_wire::{
    ManaColor, PlayerAction, PlayerActionOffer, PlayerCastCostOption, PlayerCastKickerOffer,
    PlayerCastModeOffer, PlayerCastOffer, PlayerCastResource, PlayerCastSlotOffer,
    PlayerCastXOffer, PlayerCommand, PlayerDomain, PlayerHandle, PlayerHybridSide,
    PlayerObjectCostStep, PlayerObjectIdentity, PlayerPayment, PlayerPowerCost,
    PlayerSearchCastOffer, PlayerSnapshot, PlayerTarget, PlayerZoneKind,
};
pub(crate) use ds::rules_int_to_u32;
use spellwake_engine::{
    characteristics::ActivatedAbilityKey,
    decision_session::{
        self as ds, CastOffer, DecisionSession, DecisionSessionError, NativePayment,
        NativePriceQuery, NativeTargetQuery,
    },
    object_identity::ObjectId,
    program::Program,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use uuid::Uuid;

pub const MAX_CAST_BATCH_TAPS: usize = ds::MAX_CAST_BATCH_TAPS;
pub use crate::player_wire::PlayerManaTap as PlannedTap;
pub(crate) type TargetPlan = Vec<Vec<PlayerTarget>>;

#[derive(Clone, PartialEq, Eq)]
pub enum ManaProduction {
    Fixed(BTreeMap<ManaColor, u32>),
    ChooseColor {
        amount: u32,
        colors: BTreeSet<ManaColor>,
    },
}

impl ManaProduction {
    pub fn total_amount(&self) -> u32 {
        match self {
            Self::Fixed(b) => b.values().copied().sum(),
            Self::ChooseColor { amount, .. } => *amount,
        }
    }
    /// Returns the single fixed mana color only when this ability produces
    /// strictly one unit of a single mana type, so reversible 1-mana staged
    /// taps never mis-preview multi-mana producers (e.g. Basalt Monolith,
    /// Sol Ring, Thran Dynamo) as +1 mana.
    pub fn single_fixed_color(&self) -> Option<ManaColor> {
        match self {
            Self::Fixed(b) if b.len() == 1 => b
                .iter()
                .next()
                .and_then(|(&color, &amount)| (amount == 1).then_some(color)),
            _ => None,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ManaSourceInfo {
    pub source: PlayerHandle,
    pub ability: PlayerHandle,
    pub color: Option<ManaColor>,
    pub production: ManaProduction,
    pub is_creature: bool,
    pub is_snow: bool,
    pub needs_color_choice: bool,
}

impl ManaSourceInfo {
    pub fn fixed_one(
        source: PlayerHandle,
        ability: PlayerHandle,
        color: ManaColor,
        is_creature: bool,
        is_snow: bool,
    ) -> Self {
        Self {
            source,
            ability,
            color: Some(color),
            production: ManaProduction::Fixed(BTreeMap::from([(color, 1)])),
            is_creature,
            is_snow,
            needs_color_choice: false,
        }
    }
    pub fn total_amount(&self) -> u32 {
        self.production.total_amount()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HybridPip {
    TwoColors(ManaColor, ManaColor),
    TwoGenericOrColor(ManaColor),
    Phyrexian(ManaColor),
    HybridPhyrexian(ManaColor, ManaColor),
}

#[derive(Default, Clone, PartialEq, Eq)]
pub struct ParsedManaCost {
    pub colored: BTreeMap<ManaColor, u32>,
    pub generic: u32,
    pub snow: u32,
    pub hybrid: Vec<HybridPip>,
    pub has_x: bool,
    pub x_count: u32,
}

impl ParsedManaCost {
    fn from_engine(c: ds::ParsedManaCost) -> Self {
        let w = wire_mana_color;
        Self {
            colored: c.colored.into_iter().map(|(k, v)| (w(k), v)).collect(),
            generic: c.generic,
            snow: c.snow,
            hybrid: c
                .hybrid
                .into_iter()
                .map(|p| match p {
                    ds::HybridPip::TwoColors(a, b) => HybridPip::TwoColors(w(a), w(b)),
                    ds::HybridPip::TwoGenericOrColor(x) => HybridPip::TwoGenericOrColor(w(x)),
                    ds::HybridPip::Phyrexian(x) => HybridPip::Phyrexian(w(x)),
                    ds::HybridPip::HybridPhyrexian(a, b) => HybridPip::HybridPhyrexian(w(a), w(b)),
                })
                .collect(),
            has_x: c.has_x,
            x_count: c.x_count,
        }
    }
    fn to_engine(&self) -> ds::ParsedManaCost {
        let n = native_mana_color;
        ds::ParsedManaCost {
            colored: self.colored.iter().map(|(&k, &v)| (n(k), v)).collect(),
            generic: self.generic,
            snow: self.snow,
            hybrid: self
                .hybrid
                .iter()
                .map(|&p| match p {
                    HybridPip::TwoColors(a, b) => ds::HybridPip::TwoColors(n(a), n(b)),
                    HybridPip::TwoGenericOrColor(x) => ds::HybridPip::TwoGenericOrColor(n(x)),
                    HybridPip::Phyrexian(x) => ds::HybridPip::Phyrexian(n(x)),
                    HybridPip::HybridPhyrexian(a, b) => ds::HybridPip::HybridPhyrexian(n(a), n(b)),
                })
                .collect(),
            has_x: self.has_x,
            x_count: self.x_count,
        }
    }
    pub fn parse(raw: &str) -> Self {
        Self::from_engine(ds::ParsedManaCost::parse(raw))
    }
    pub fn total(&self) -> u32 {
        self.to_engine().total()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ManaPlan {
    pub taps: Vec<PlannedTap>,
    pub payment: PlayerPayment,
    pub hybrid_choices: Vec<PlayerHybridSide>,
    pub requires_color_choice: bool,
}

impl ManaPlan {
    pub fn tap_actions(&self) -> Vec<PlayerAction> {
        self.taps
            .iter()
            .map(|t| PlayerAction::ActivateMana {
                source: t.source.clone(),
                ability: t.ability.clone(),
            })
            .collect()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct LegalLandPlay {
    pub source: PlayerHandle,
    pub zone: PlayerZoneKind,
    pub action: PlayerAction,
}

#[derive(Clone)]
pub struct CastableSpell {
    pub target_query: Option<u32>,
    pub target_plans: Vec<TargetPlan>,
    pub source: PlayerHandle,
    pub zone: PlayerZoneKind,
    pub untargeted: bool,
    pub legal_targets: Vec<PlayerTarget>,
    pub cost_text: String,
    pub pay_sources: Vec<PlayerHandle>,
    pub taps: Vec<PlannedTap>,
    pub payment: Option<PlayerPayment>,
    pub modes: Option<Vec<PlayerCastModeOffer>>,
    pub choose: Option<u8>,
    pub kicker_options: Option<Vec<PlayerCastKickerOffer>>,
    pub x_choices: Option<Vec<PlayerCastXOffer>>,
    pub slots: Option<Vec<PlayerCastSlotOffer>>,
    pub use_slot_targets: bool,
    pub cost_options: Option<Vec<PlayerCastCostOption>>,
    pub x_resources: Vec<PlayerCastResource>,
    pub resources: Vec<PlayerCastResource>,
    pub sample_action: Option<PlayerAction>,
}

#[derive(Clone)]
pub struct ActivationObjectOffer {
    pub steps: Vec<PlayerObjectCostStep>,
    pub on_target: bool,
}

#[doc(hidden)]
#[derive(Clone)]
pub struct EngineActionVerifier {
    state: Arc<GameState>,
    binding: NativeBinding,
    references: Arc<Vec<(PlayerHandle, NativeReference)>>,
    mana_sources: Arc<Vec<ds::ManaSourceInfo>>,
}

impl EngineActionVerifier {
    fn from_scope(scope: &NativeScope<'_>, mana_sources: Vec<ds::ManaSourceInfo>) -> Self {
        Self {
            state: Arc::new(scope.source.clone()),
            binding: scope.binding.clone(),
            references: Arc::new(scope.references.clone()),
            mana_sources: Arc::new(mana_sources),
        }
    }

    pub(crate) fn verify(
        &self,
        action: &PlayerAction,
        candidates: &[(&[PlannedTap], Option<&PlayerPayment>, bool)],
    ) -> Option<(PlayerAction, Vec<PlannedTap>)> {
        let mut scope = NativeScope::new(&self.state, self.binding.clone()).ok()?;
        scope.references = (*self.references).clone();
        let cmd = scope.translate_action(action).ok()?;
        let native_plans: Vec<(ds::ManaPlan, bool)> = candidates
            .iter()
            .filter_map(|&(taps, payment, allow_override)| {
                let native_taps = taps
                    .iter()
                    .map(|tap| {
                        let NativeReference::ManaAbility { source, ability } =
                            scope.reference(&tap.ability).ok()?
                        else {
                            return None;
                        };
                        Some(ds::PlannedTap {
                            source,
                            ability,
                            chosen_color: tap.chosen_color.map(native_mana_color),
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                let native_pay = match payment {
                    Some(p) => translate_wire_payment(&scope, p).ok()?,
                    None => NativePayment::default(),
                };
                Some((
                    ds::ManaPlan {
                        requires_color_choice: native_taps.iter().any(|t| t.chosen_color.is_some()),
                        taps: native_taps,
                        payment: native_pay,
                        hybrid_choices: Vec::new(),
                    },
                    allow_override,
                ))
            })
            .collect();
        let refs: Vec<(&ds::ManaPlan, bool)> = native_plans.iter().map(|(p, a)| (p, *a)).collect();
        let session = DecisionSession::new(&self.state, self.binding.actor);
        let (verified_cmd, verified_taps) = session
            .verify_action_and_taps(&cmd, &self.mana_sources, &refs)
            .ok()??;
        Some((
            translate::command_to_action(&scope, &verified_cmd)?,
            translate::project_taps(&scope, &verified_taps)?,
        ))
    }
}

#[derive(Default, Clone)]
pub struct LegalActionSurface {
    pub(crate) target_queries: Vec<Arc<target_search::TargetQuery>>,
    pub(crate) price_queries: prices::Registry,
    pub(crate) verifier: Option<Arc<EngineActionVerifier>>,
    pub has_any_legal_non_pass: bool,
    pub basic_actions: Vec<PlayerAction>,
    pub land_plays: Vec<LegalLandPlay>,
    pub mana_sources: Vec<ManaSourceInfo>,
    pub castable_hand: Vec<PlayerHandle>,
    pub castable_spells: Vec<CastableSpell>,
    pub activatable_abilities: Vec<(PlayerHandle, PlayerHandle)>,
    pub activation_offers: Vec<(PlayerHandle, PlayerCastOffer)>,
    pub object_cost_offers: BTreeMap<PlayerHandle, ActivationObjectOffer>,
    pub unfunded_activations: BTreeSet<PlayerHandle>,
    pub power_offers: Vec<(PlayerHandle, PlayerPowerCost)>,
    pub special_actions: Vec<PlayerAction>,
    pub action_offers: Vec<PlayerActionOffer>,
}

pub fn mana_color_name(color: ManaColor) -> &'static str {
    match color {
        ManaColor::White => "white",
        ManaColor::Blue => "blue",
        ManaColor::Black => "black",
        ManaColor::Red => "red",
        ManaColor::Green => "green",
        ManaColor::Colourless => "colorless",
    }
}

pub fn current_mana_pool(snapshot: &PlayerSnapshot) -> BTreeMap<ManaColor, u32> {
    let mut pool = BTreeMap::new();
    let Some(seat) = snapshot
        .players
        .iter()
        .find(|p| p.seat_id == snapshot.viewer_seat_id)
    else {
        return pool;
    };
    for entry in &seat.mana_pool {
        if let Ok(amt) = String::from(entry.amount.clone()).parse::<u32>()
            && amt > 0
        {
            *pool.entry(entry.color).or_insert(0) += amt;
        }
    }
    pool
}

pub(crate) fn is_mana_decision(snapshot: &PlayerSnapshot) -> bool {
    snapshot.decisions.iter().any(|d| {
        d.responding_seat_ids.contains(&snapshot.viewer_seat_id)
            && matches!(
                d.domain,
                PlayerDomain::Payment { .. } | PlayerDomain::AttackCost { .. }
            )
    })
}

fn indexed_mana_sources(
    sources: &[ManaSourceInfo],
) -> Vec<(usize, ds::ManaProduction, bool, bool)> {
    let mut perm_ids: HashMap<&str, usize> = HashMap::new();
    sources
        .iter()
        .map(|src| {
            let next = perm_ids.len();
            let perm = *perm_ids.entry(src.source.as_str()).or_insert(next);
            let prod = match &src.production {
                ManaProduction::Fixed(b) => ds::ManaProduction::Fixed(
                    b.iter().map(|(&c, &n)| (native_mana_color(c), n)).collect(),
                ),
                ManaProduction::ChooseColor { amount, colors } => ds::ManaProduction::ChooseColor {
                    amount: *amount,
                    colors: colors.iter().copied().map(native_mana_color).collect(),
                },
            };
            (perm, prod, src.is_creature, src.is_snow)
        })
        .collect()
}

pub fn solve_mana_plan(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
) -> Option<ManaPlan> {
    let pool = current_mana_pool(snapshot)
        .into_iter()
        .map(|(c, n)| (native_mana_color(c), n))
        .collect();
    let (raw_taps, payment, hybrids, requires_color_choice) = ds::solve_mana_plan_indexed(
        &cost.to_engine(),
        &pool,
        &indexed_mana_sources(mana_sources),
    )?;
    let taps = raw_taps
        .into_iter()
        .filter_map(|(idx, color)| {
            let src = mana_sources.get(idx)?;
            Some(PlannedTap {
                source: src.source.clone(),
                ability: src.ability.clone(),
                chosen_color: color.map(wire_mana_color),
            })
        })
        .collect();
    Some(ManaPlan {
        taps,
        payment: translate::project_plain_payment(&payment),
        hybrid_choices: hybrids
            .into_iter()
            .map(translate::project_hybrid_side)
            .collect(),
        requires_color_choice,
    })
}

pub fn build_payment_from_pool(
    cost: &ParsedManaCost,
    pool: &BTreeMap<ManaColor, u32>,
) -> Option<PlayerPayment> {
    let native_pool = pool
        .iter()
        .map(|(&c, &n)| (native_mana_color(c), n))
        .collect();
    ds::build_payment_from_pool(&cost.to_engine(), &native_pool)
        .map(|p| translate::project_plain_payment(&p.payment))
}

pub(crate) fn session_for<'a>(
    scope: &'a NativeScope<'a>,
    snapshot: &PlayerSnapshot,
) -> DecisionSession<'a> {
    let mut visible = Vec::with_capacity(snapshot.visible_objects.len());
    let (mut names, mut rules_texts, mut split_names) =
        (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    for obj in &snapshot.visible_objects {
        let Ok(id) = scope.object(&obj.handle) else {
            continue;
        };
        visible.push(id);
        if let PlayerObjectIdentity::Known {
            characteristics: c, ..
        } = &obj.identity
        {
            names.insert(id, c.name.clone());
            if !c.rules_text.is_empty() {
                rules_texts.insert(id, c.rules_text.clone());
            }
            if let Some((left, right)) = c.name.split_once(" // ") {
                split_names.insert(id, [left.to_owned(), right.to_owned()]);
            }
        }
    }
    DecisionSession::new(scope.source, scope.binding.actor)
        .with_visible_objects(visible)
        .with_display_metadata(names, rules_texts, split_names)
}

pub(crate) fn map_session_error(err: DecisionSessionError) -> NativeBridgeError {
    match err {
        DecisionSessionError::CapacityExceeded => NativeBridgeError::TargetCapacity,
        DecisionSessionError::Observation(e) => NativeBridgeError::Observation(Box::new(e)),
        DecisionSessionError::Native(e) => NativeBridgeError::Native(e),
    }
}

pub fn probe_legal_surface(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
) -> Result<LegalActionSurface, NativeBridgeError> {
    let session = session_for(scope, snapshot);
    let native = if is_mana_decision(snapshot) {
        session.query_mana_decision()
    } else {
        session.query_priority()
    }
    .map_err(map_session_error)?;
    Ok(map_priority_surface(scope, native))
}

pub(crate) fn quote_mana_output(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    viewer_seat_id: Uuid,
    command: &PlayerCommand,
) -> Result<Option<PlayerActionOffer>, NativeBridgeError> {
    if viewer_seat_id != snapshot.viewer_seat_id
        || viewer_seat_id != scope.viewer_seat_id()
        || command.basis != snapshot.basis
        || &snapshot.basis != scope.basis()
    {
        return Ok(None);
    }
    let resolve_ability = |src: &PlayerHandle, ab: &PlayerHandle| {
        let Ok(NativeReference::ManaAbility { source, ability }) = scope.reference(ab) else {
            return None;
        };
        (scope.object(src).ok() == Some(source)).then_some((source, ability))
    };
    let (source, ability, payment, cost_objects) = match &command.action {
        PlayerAction::ActivateManaWithPayment {
            source,
            ability,
            payment,
        } => {
            let Some((s, a)) = resolve_ability(source, ability) else {
                return Ok(None);
            };
            let Ok(p) = translate_wire_payment(scope, payment) else {
                return Ok(None);
            };
            (s, a, Some(p), None)
        }
        PlayerAction::ActivateManaWithCostObjects {
            source,
            ability,
            objects,
            payment,
            ..
        } => {
            let Some((s, a)) = resolve_ability(source, ability) else {
                return Ok(None);
            };
            let Ok(objs) = objects
                .iter()
                .map(|h| scope.object(h))
                .collect::<Result<Vec<_>, _>>()
            else {
                return Ok(None);
            };
            let Ok(pay) = payment
                .as_ref()
                .map(|p| translate_wire_payment(scope, p))
                .transpose()
            else {
                return Ok(None);
            };
            (s, a, pay, Some(objs))
        }
        _ => return Ok(None),
    };
    let quoted = session_for(scope, snapshot)
        .quote_mana_output(source, ability, payment.as_ref(), cost_objects.as_deref())
        .map_err(map_session_error)?;
    Ok(quoted.and_then(|o| translate::project_action_offer(scope, o)))
}

pub(super) fn search_cast_offer(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    source: PlayerHandle,
    _program: &Program,
    label: String,
) -> Option<PlayerSearchCastOffer> {
    let id = scope.object(&source).ok()?;
    let offer = session_for(scope, snapshot).query_search_cast(id).ok()??;
    let payment = opt_map(offer.payment.as_ref(), |p| {
        translate::project_native_payment(scope, p)
    })?;
    Some(PlayerSearchCastOffer {
        source,
        label,
        payment,
    })
}

fn opt_map<T, U>(val: Option<T>, f: impl FnOnce(T) -> Option<U>) -> Option<Option<U>> {
    match val {
        Some(v) => Some(Some(f(v)?)),
        None => Some(None),
    }
}

fn castable_to_offer(m: CastableSpell, has_more_prices: bool) -> PlayerCastOffer {
    let hybrid_choices = match m.sample_action.as_ref() {
        Some(PlayerAction::CastWithResources { hybrid_choices, .. }) => hybrid_choices.clone(),
        _ => Vec::new(),
    };
    PlayerCastOffer {
        has_more_prices,
        target_query: m.target_query,
        target_plans: m.target_plans,
        x_resources: m.x_resources,
        hybrid_choices,
        source: m.source,
        taps: m.taps,
        targets: (!m.untargeted && m.modes.is_none() && m.slots.is_none())
            .then_some(m.legal_targets),
        slots: m.slots,
        use_slot_targets: m.use_slot_targets,
        modes: m.modes,
        choose: m.choose,
        kicker_options: m.kicker_options,
        x_choices: m.x_choices,
        cost_options: m.cost_options,
        resources: m.resources,
        cost: m.cost_text,
        pay_sources: m.pay_sources,
        payment: m.payment,
    }
}

fn map_priority_surface(
    scope: &NativeScope<'_>,
    native: ds::PrioritySurface,
) -> LegalActionSurface {
    let ab_h = |s: ObjectId, a: ActivatedAbilityKey| {
        scope.handle_of(NativeReference::ActivatedAbility {
            source: s,
            ability: a,
        })
    };
    let verifier = Arc::new(EngineActionVerifier::from_scope(
        scope,
        native.mana_sources.clone(),
    ));
    LegalActionSurface {
        target_queries: native
            .target_queries
            .into_iter()
            .map(|q| Arc::new(target_search::TargetQuery(q)))
            .collect(),
        price_queries: native
            .price_queries
            .into_iter()
            .filter_map(|(id, q)| Some((scope.handle_of_object(id)?, Arc::new(prices::Query(q)))))
            .collect(),
        verifier: Some(verifier),
        has_any_legal_non_pass: native.has_any_legal_non_pass,
        basic_actions: native
            .basic_commands
            .iter()
            .filter_map(|c| translate::command_to_action(scope, c))
            .collect(),
        land_plays: native
            .land_plays
            .into_iter()
            .filter_map(|l| {
                Some(LegalLandPlay {
                    source: scope.handle_of_object(l.source)?,
                    zone: translate::project_zone_kind(l.zone),
                    action: translate::command_to_action(scope, &l.command)?,
                })
            })
            .collect(),
        mana_sources: native
            .mana_sources
            .into_iter()
            .filter_map(|m| map_mana_source(scope, m))
            .collect(),
        castable_hand: native
            .castable_hand
            .into_iter()
            .filter_map(|id| scope.handle_of_object(id))
            .collect(),
        castable_spells: native
            .castable_spells
            .into_iter()
            .filter_map(|sp| map_cast_offer(scope, sp))
            .collect(),
        activatable_abilities: native
            .activatable_abilities
            .into_iter()
            .filter_map(|(s, a)| Some((scope.handle_of_object(s)?, ab_h(s, a)?)))
            .collect(),
        activation_offers: native
            .activation_offers
            .into_iter()
            .filter_map(|((s, a), sp)| {
                Some((
                    ab_h(s, a)?,
                    castable_to_offer(map_cast_offer(scope, sp)?, false),
                ))
            })
            .collect(),
        object_cost_offers: native
            .object_cost_offers
            .into_iter()
            .filter_map(|((s, a), o)| {
                Some((
                    ab_h(s, a)?,
                    ActivationObjectOffer {
                        steps: o
                            .steps
                            .into_iter()
                            .filter_map(|st| translate::project_object_step(scope, st))
                            .collect(),
                        on_target: o.on_target,
                    },
                ))
            })
            .collect(),
        unfunded_activations: native
            .unfunded_activations
            .into_iter()
            .filter_map(|(s, a)| ab_h(s, a))
            .collect(),
        power_offers: native
            .power_offers
            .into_iter()
            .filter_map(|((s, a), p)| Some((ab_h(s, a)?, translate::project_power_cost(scope, p)?)))
            .collect(),
        special_actions: native
            .special_commands
            .iter()
            .filter_map(|c| translate::command_to_action(scope, c))
            .collect(),
        action_offers: native
            .action_offers
            .into_iter()
            .filter_map(|o| translate::project_action_offer(scope, o))
            .collect(),
    }
}

fn map_mana_source(s: &NativeScope<'_>, m: ds::ManaSourceInfo) -> Option<ManaSourceInfo> {
    Some(ManaSourceInfo {
        source: s.handle_of_object(m.source)?,
        ability: s.handle_of(NativeReference::ManaAbility {
            source: m.source,
            ability: m.ability,
        })?,
        color: m.color.map(wire_mana_color),
        production: match m.production {
            ds::ManaProduction::Fixed(b) => ManaProduction::Fixed(
                b.into_iter()
                    .map(|(c, n)| (wire_mana_color(c), n))
                    .collect(),
            ),
            ds::ManaProduction::ChooseColor { amount, colors } => ManaProduction::ChooseColor {
                amount,
                colors: colors.into_iter().map(wire_mana_color).collect(),
            },
        },
        is_creature: m.is_creature,
        is_snow: m.is_snow,
        needs_color_choice: m.needs_color_choice,
    })
}

fn map_cast_offer(s: &NativeScope<'_>, sp: CastOffer) -> Option<CastableSpell> {
    Some(CastableSpell {
        target_query: sp.target_query,
        target_plans: translate::project_target_plans(s, &sp.target_plans)?,
        source: s.handle_of_object(sp.source)?,
        zone: translate::project_zone_kind(sp.zone),
        untargeted: sp.untargeted,
        legal_targets: translate::project_targets(s, sp.legal_targets)?,
        cost_text: sp.cost_text,
        pay_sources: translate::project_objs(s, sp.pay_sources)?,
        taps: translate::project_taps(s, &sp.taps)?,
        payment: opt_map(sp.payment.as_ref(), |p| {
            translate::project_native_payment(s, p)
        })?,
        modes: opt_map(sp.modes, |ms| {
            ms.into_iter()
                .map(|m| translate::project_mode_offer(s, m))
                .collect()
        })?,
        choose: sp.choose,
        kicker_options: opt_map(sp.kicker_options, |ks| {
            ks.into_iter()
                .map(|k| translate::project_kicker_offer(s, k))
                .collect()
        })?,
        x_choices: opt_map(sp.x_choices, |xs| {
            xs.into_iter()
                .map(|x| translate::project_x_offer(s, x))
                .collect()
        })?,
        slots: opt_map(sp.slots, |ss| translate::project_slots(s, ss))?,
        use_slot_targets: sp.use_slot_targets,
        cost_options: opt_map(sp.cost_options, |os| {
            os.into_iter()
                .map(|o| translate::project_cost_option(s, o))
                .collect()
        })?,
        x_resources: sp
            .x_resources
            .iter()
            .map(|r| translate::project_cast_resource(s, r))
            .collect::<Option<_>>()?,
        resources: sp
            .resources
            .iter()
            .map(|r| translate::project_cast_resource(s, r))
            .collect::<Option<_>>()?,
        sample_action: sp
            .sample_command
            .as_ref()
            .and_then(|c| translate::command_to_action(s, c)),
    })
}

pub(crate) mod target_search {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub(crate) struct Position {
        picks: Vec<Vec<usize>>,
        slot: usize,
        next: usize,
        tried_end: bool,
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub(crate) struct TargetPage {
        pub(crate) plans: Vec<Vec<Vec<PlayerTarget>>>,
        pub(crate) cursor: Option<Position>,
    }

    pub(crate) struct TargetQuery(pub(super) Arc<NativeTargetQuery>);

    impl TargetQuery {
        pub(crate) fn page(
            &self,
            scope: &NativeScope<'_>,
            position: Option<&Position>,
            prefix: Option<&[Vec<PlayerTarget>]>,
        ) -> Result<Option<TargetPage>, NativeBridgeError> {
            let pos = position.map(|p| ds::TargetSearchPosition {
                picks: p.picks.clone(),
                slot: p.slot,
                next: p.next,
                tried_end: p.tried_end,
            });
            let pref = match prefix {
                Some(groups) => match groups
                    .iter()
                    .map(|g| {
                        g.iter()
                            .map(|t| scope.target(t))
                            .collect::<Result<Vec<_>, _>>()
                    })
                    .collect::<Result<Vec<_>, _>>()
                {
                    Ok(v) => Some(v),
                    Err(_) => return Ok(None),
                },
                None => None,
            };
            let session = DecisionSession::new(scope.source, scope.binding.actor);
            let Some(page) = self
                .0
                .page(&session, pos.as_ref(), pref.as_deref())
                .map_err(map_session_error)?
            else {
                return Ok(None);
            };
            let Some(plans) = translate::project_target_plans(scope, &page.plans) else {
                return Ok(None);
            };
            Ok(Some(TargetPage {
                plans,
                cursor: page.cursor.map(|c| Position {
                    picks: c.picks,
                    slot: c.slot,
                    next: c.next,
                    tried_end: c.tried_end,
                }),
            }))
        }
    }
}

pub(crate) mod prices {
    use super::*;
    use serde::{Deserialize, Serialize};

    pub(crate) type Registry = BTreeMap<PlayerHandle, Arc<Query>>;

    #[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    pub(crate) struct Position {
        family: usize,
        values: Vec<u32>,
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub(crate) struct Page {
        pub(crate) options: Vec<PlayerCastCostOption>,
        pub(crate) cursor: Option<Position>,
    }

    pub(crate) struct Query(pub(super) Arc<NativePriceQuery>);
    pub(crate) struct Resolved {
        pub(crate) page: Page,
        queries: Vec<Arc<target_search::TargetQuery>>,
    }

    impl Resolved {
        pub(crate) fn targets(&self, id: u32) -> Option<&target_search::TargetQuery> {
            self.page
                .options
                .iter()
                .any(|o| o.target_query == Some(id))
                .then(|| self.queries.get(id as usize).map(Arc::as_ref))
                .flatten()
        }
    }

    pub(crate) fn resolve(
        surface: &LegalActionSurface,
        scope: &NativeScope<'_>,
        snapshot: &PlayerSnapshot,
        source: &PlayerHandle,
        cursor: Option<&Position>,
    ) -> Result<Option<Resolved>, NativeBridgeError> {
        let Some(query) = surface.price_queries.get(source) else {
            return Ok(None);
        };
        let Ok(source_id) = scope.object(source) else {
            return Ok(None);
        };
        if !snapshot
            .cast_offers
            .iter()
            .flatten()
            .any(|o| &o.source == source && o.has_more_prices)
        {
            return Ok(None);
        }
        let pos = cursor.map(|c| ds::PricePosition {
            family: c.family,
            values: c.values.clone(),
        });
        let existing: Vec<Arc<NativeTargetQuery>> = surface
            .target_queries
            .iter()
            .map(|q| Arc::clone(&q.0))
            .collect();
        let Some(res) = query
            .0
            .page(
                &session_for(scope, snapshot),
                source_id,
                &existing,
                pos.as_ref(),
            )
            .map_err(map_session_error)?
        else {
            return Ok(None);
        };
        Ok(Some(Resolved {
            page: Page {
                options: res
                    .page
                    .options
                    .into_iter()
                    .filter_map(|o| translate::project_cost_option(scope, o))
                    .collect(),
                cursor: res.page.cursor.map(|c| Position {
                    family: c.family,
                    values: c.values,
                }),
            },
            queries: res
                .target_queries
                .into_iter()
                .map(|q| Arc::new(target_search::TargetQuery(q)))
                .collect(),
        }))
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(super) use tests::search_announcement;
