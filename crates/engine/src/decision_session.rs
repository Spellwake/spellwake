//! Authoritative engine-owned interactive decision interface (`DecisionSession` /
//! `LegalActionQuery`) covering all four domains:
//!
//! 1. Priority casting & activated abilities (built on `EffectiveAbility`)
//! 2. Resolution / mid-resolution casting (impulse/madness/suspend/rebound/cascade/split/adventure)
//! 3. Structured interactive combat declarations & combat damage/trample allocation
//! 4. Multi-step object costs (`object_payment`) & mana-input / restricted-lot steps
//!
//! `services/application` delegates all rules discovery, mana planning, target search,
//! price paging, combat legality, and AI affordance verification here, remaining thin
//! viewer privacy filtering, opaque handle binding, and wire DTO mapping.
pub mod cast_variants;
pub mod combat;
pub mod mana_choices;
pub mod mana_solver;
pub mod object_costs;
pub mod prices;
pub mod priority;
pub mod resolution_cast;
pub mod target_search;
pub mod types;

pub use mana_solver::{
    IndexedManaPlan, additional_cost_is_kicked, build_payment_from_pool, hybrid_costs,
    mana_plans_with_restricted_indexed, max_affordable_x, max_affordable_x_indexed,
    solve_concrete_cost_checked_indexed, solve_mana_plan,
    solve_mana_plan_from_pool_checked_indexed, solve_mana_plan_indexed,
};
pub use prices::{NativePriceQuery, PricePage, PricePosition, ResolvedPricePage};
pub use priority::spells::carve_base_payment;
pub use target_search::{
    NativePlanPage, NativePlanSearch, NativeTargetPlan, NativeTargetQuery, TargetSearchPage,
    TargetSearchPosition,
};
pub use types::*;

use crate::{
    characteristics::EvaluatedCharacteristics,
    combat::CombatDecision,
    effects::EffectError,
    game::{DecisionReply, GameCommand, GameError, GameInput, GameState, RuleFrame},
    mana::{CastingPayment, ManaType},
    object_identity::{ObjectId, ObjectZone},
    priority::SeatId,
    program::Program,
};
use std::{
    cell::{OnceCell, RefCell},
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

type PostTapCacheMap = BTreeMap<Vec<PlannedTap>, Option<Arc<GameState>>>;

/// Immutable engine-owned interactive decision session bound to one `(GameState, SeatId)` cut.
///
/// Holds an instance-local evaluated characteristics cache and an instance-local post-tap
/// state cache (zero global `thread_local!` caches, zero wire types, zero `scope.propose`).
pub struct DecisionSession<'a> {
    pub(crate) state: &'a GameState,
    pub(crate) actor: SeatId,
    /// Optional caller-supplied viewer-visible objects (in projection order) so privacy
    /// boundaries are respected directly inside engine discovery. When `None`, derives
    /// default engine visibility for `actor`.
    visible_order: Option<Vec<ObjectId>>,
    visible_set: Option<BTreeSet<ObjectId>>,
    /// Optional caller-supplied display names / rules text for human-readable labels.
    display_names: BTreeMap<ObjectId, String>,
    rules_texts: BTreeMap<ObjectId, String>,
    split_names: BTreeMap<ObjectId, [String; 2]>,
    evaluated: OnceCell<Arc<EvaluatedCharacteristics>>,
    post_tap_cache: RefCell<PostTapCacheMap>,
    error: RefCell<Option<DecisionSessionError>>,
    target_queries: RefCell<Vec<Arc<NativeTargetQuery>>>,
    price_queries: RefCell<BTreeMap<ObjectId, Arc<NativePriceQuery>>>,
}

impl<'a> DecisionSession<'a> {
    /// Open a new authoritative decision session on `state` for `actor`.
    #[must_use]
    pub fn new(state: &'a GameState, actor: SeatId) -> Self {
        Self {
            state,
            actor,
            visible_order: None,
            visible_set: None,
            display_names: BTreeMap::new(),
            rules_texts: BTreeMap::new(),
            split_names: BTreeMap::new(),
            evaluated: OnceCell::new(),
            post_tap_cache: RefCell::new(BTreeMap::new()),
            error: RefCell::new(None),
            target_queries: RefCell::new(Vec::new()),
            price_queries: RefCell::new(BTreeMap::new()),
        }
    }

    /// Constrain object discovery to an explicit viewer-authorized visible object list
    /// (preserving projection order for deterministic candidate ordering).
    #[must_use]
    pub fn with_visible_objects(mut self, visible: Vec<ObjectId>) -> Self {
        let set: BTreeSet<ObjectId> = visible.iter().copied().collect();
        self.visible_order = Some(visible);
        self.visible_set = Some(set);
        self
    }

    /// Supply optional presentation labels (card names, rules text, split face names)
    /// so generated cost-option and modal labels match viewer display text without
    /// coupling `crates/engine` to application display layers.
    #[must_use]
    pub fn with_display_metadata(
        mut self,
        names: BTreeMap<ObjectId, String>,
        rules_texts: BTreeMap<ObjectId, String>,
        split_names: BTreeMap<ObjectId, [String; 2]>,
    ) -> Self {
        self.display_names = names;
        self.rules_texts = rules_texts;
        self.split_names = split_names;
        self
    }

    /// Seed an existing target-query registry when paging continuation prices.
    pub(crate) fn with_target_queries(self, queries: Vec<Arc<NativeTargetQuery>>) -> Self {
        *self.target_queries.borrow_mut() = queries;
        self
    }

    #[must_use]
    pub fn state(&self) -> &'a GameState {
        self.state
    }

    #[must_use]
    pub fn actor(&self) -> SeatId {
        self.actor
    }

    /// Unified top-level query across all interactive decision domains.
    pub fn query(&self) -> Result<LegalActionQuery, DecisionSessionError> {
        if self.state.outcome().is_some() {
            return Ok(LegalActionQuery::Inactive);
        }
        if let Some(pending) = self.state.pending_decision() {
            if pending.chooser() != self.actor {
                return Ok(LegalActionQuery::Inactive);
            }
            return match pending.frame() {
                RuleFrame::OptionalEffect(frame) if frame.exile_cast().is_some() => {
                    match self.query_resolution_cast()? {
                        Some(q) => Ok(LegalActionQuery::ResolutionCast(Box::new(q))),
                        None => Ok(LegalActionQuery::OtherDecision),
                    }
                }
                RuleFrame::Combat(CombatDecision::Attackers(f)) if f.payment().is_none() => {
                    match self.query_combat_declaration(None)? {
                        Some(q) => Ok(LegalActionQuery::CombatDeclaration(Box::new(q))),
                        None => Ok(LegalActionQuery::OtherDecision),
                    }
                }
                RuleFrame::Combat(CombatDecision::Blockers(f)) if f.payment().is_none() => {
                    match self.query_combat_declaration(None)? {
                        Some(q) => Ok(LegalActionQuery::CombatDeclaration(Box::new(q))),
                        None => Ok(LegalActionQuery::OtherDecision),
                    }
                }
                RuleFrame::Combat(CombatDecision::DamageAssignments(_)) => {
                    match self.query_combat_damage(None)? {
                        Some(q) => Ok(LegalActionQuery::CombatDamage(Box::new(q))),
                        None => Ok(LegalActionQuery::OtherDecision),
                    }
                }
                RuleFrame::ResolutionPayment(_)
                | RuleFrame::CastRecovery(_)
                | RuleFrame::Combat(CombatDecision::Attackers(_) | CombatDecision::Blockers(_)) => {
                    Ok(LegalActionQuery::ManaPayment(Box::new(
                        self.query_mana_decision()?,
                    )))
                }
                _ => Ok(LegalActionQuery::OtherDecision),
            };
        }
        if self.state.execution().window().has_priority(self.actor) {
            return Ok(LegalActionQuery::Priority(Box::new(self.query_priority()?)));
        }
        Ok(LegalActionQuery::Inactive)
    }

    /// True when the active pending decision permits mana activations (payment or attack/block tax).
    #[must_use]
    pub fn is_mana_decision(&self) -> bool {
        let Some(pending) = self.state.pending_decision() else {
            return false;
        };
        if pending.chooser() != self.actor {
            return false;
        }
        matches!(
            pending.frame(),
            RuleFrame::ResolutionPayment(_) | RuleFrame::CastRecovery(_)
        ) || matches!(
            pending.frame(),
            RuleFrame::Combat(CombatDecision::Attackers(f)) if f.payment().is_some()
        ) || matches!(
            pending.frame(),
            RuleFrame::Combat(CombatDecision::Blockers(f)) if f.payment().is_some()
        )
    }

    pub(crate) fn evaluated(&self) -> Result<Arc<EvaluatedCharacteristics>, DecisionSessionError> {
        if let Some(existing) = self.evaluated.get() {
            return Ok(Arc::clone(existing));
        }
        let computed = self
            .state
            .execution()
            .evaluated_characteristics_shared()
            .map_err(DecisionSessionError::Observation)?;
        let _ = self.evaluated.set(Arc::clone(&computed));
        Ok(computed)
    }

    pub(crate) fn is_visible(&self, id: ObjectId) -> bool {
        if let Some(set) = &self.visible_set {
            return set.contains(&id);
        }
        let Some(card) = self.state.execution().window().cards().get(id) else {
            return false;
        };
        match card.zone() {
            ObjectZone::Battlefield
            | ObjectZone::Stack
            | ObjectZone::Graveyard(_)
            | ObjectZone::Exile
            | ObjectZone::Command => true,
            ObjectZone::Hand(owner) | ObjectZone::OutsideTheGame(owner) => owner == self.actor,
            ObjectZone::Library(owner) => {
                owner == self.actor
                    && self
                        .state
                        .execution()
                        .window()
                        .cards()
                        .library(owner)
                        .first()
                        == Some(&id)
                    && self.evaluated().is_ok_and(|ev| {
                        self.state
                            .execution()
                            .library_top_access(&ev, owner, self.actor)
                            .playable
                    })
            }
            ObjectZone::Ante | ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => false,
        }
    }

    pub(crate) fn visible_object_ids(&self) -> Vec<ObjectId> {
        if let Some(order) = &self.visible_order {
            return order.clone();
        }
        self.state
            .execution()
            .window()
            .cards()
            .iter()
            .map(|c| c.id())
            .filter(|&id| self.is_visible(id))
            .collect()
    }

    pub(crate) fn object_name(&self, id: ObjectId) -> String {
        if let Some(name) = self.display_names.get(&id) {
            return name.clone();
        }
        if let Ok(ev) = self.evaluated()
            && let Some(view) = ev.get(id)
            && let Some(first) = view.current_names.iter().next()
        {
            return first.as_str().to_owned();
        }
        "card".to_owned()
    }

    pub(crate) fn rules_text(&self, id: ObjectId) -> Option<&str> {
        self.rules_texts.get(&id).map(String::as_str)
    }

    pub(crate) fn split_face_names(&self, id: ObjectId) -> Option<&[String; 2]> {
        self.split_names.get(&id)
    }

    pub(crate) fn printed_program(&self, id: ObjectId) -> Option<&'a Program> {
        let physical = self.state.execution().window().cards().get(id)?;
        self.state.execution().printed_face(physical)
    }

    pub(crate) fn record_capacity_exceeded(&self) {
        let mut slot = self.error.borrow_mut();
        if slot.is_none() {
            *slot = Some(DecisionSessionError::CapacityExceeded);
        }
    }

    pub(crate) fn observe_game_error(&self, cause: &GameError) {
        if is_probe_resource_failure(cause) {
            let mut slot = self.error.borrow_mut();
            if slot.is_none() {
                *slot = Some(DecisionSessionError::Native(Box::new(cause.clone())));
            }
        }
    }

    pub(crate) fn check_error(&self) -> Result<(), DecisionSessionError> {
        if let Some(err) = self.error.borrow().as_ref() {
            return Err(err.clone());
        }
        Ok(())
    }

    pub(crate) fn register_target_query(&self, query: NativeTargetQuery) -> Option<u32> {
        let mut list = self.target_queries.borrow_mut();
        let key = u32::try_from(list.len()).ok()?;
        list.push(Arc::new(query));
        Some(key)
    }

    pub(crate) fn register_price_query(&self, source: ObjectId, query: NativePriceQuery) {
        self.price_queries
            .borrow_mut()
            .insert(source, Arc::new(query));
    }

    pub(crate) fn take_target_queries(&self) -> Vec<Arc<NativeTargetQuery>> {
        std::mem::take(&mut *self.target_queries.borrow_mut())
    }

    pub(crate) fn take_price_queries(&self) -> BTreeMap<ObjectId, Arc<NativePriceQuery>> {
        std::mem::take(&mut *self.price_queries.borrow_mut())
    }

    pub(crate) fn actor_pool(&self) -> BTreeMap<ManaType, u32> {
        Self::pool_of(self.state, self.actor)
    }

    pub(crate) fn pool_of(state: &GameState, actor: SeatId) -> BTreeMap<ManaType, u32> {
        let mut pool = BTreeMap::new();
        for kind in ManaType::ALL {
            let amt = rules_int_to_u32(&state.execution().mana(actor, kind));
            if amt > 0 {
                pool.insert(kind, amt);
            }
        }
        pool
    }

    pub(crate) fn validate_command_on(
        &self,
        state: &GameState,
        command: &GameCommand,
    ) -> Result<crate::game::NativeCandidate, DecisionSessionError> {
        let input = GameInput {
            basis: state.basis().clone(),
            actor: self.actor,
            command: command.clone(),
        };
        state.advance(input).map_err(|cause| {
            self.observe_game_error(&cause);
            DecisionSessionError::Native(Box::new(cause))
        })
    }

    pub(crate) fn validate_command(
        &self,
        command: &GameCommand,
    ) -> Result<crate::game::NativeCandidate, DecisionSessionError> {
        self.validate_command_on(self.state, command)
    }

    /// Execute `taps` on a cloned engine state, automatically resolving `RuleFrame::ManaColor`
    /// with each tap's `chosen_color`, cached in this session's instance-local prefix cache.
    pub(crate) fn resolve_post_tap_state(&self, taps: &[PlannedTap]) -> Option<Arc<GameState>> {
        let mut prefix_len = 0usize;
        let mut cached_start: Option<Arc<GameState>> = None;
        {
            let cache = self.post_tap_cache.borrow();
            if let Some(found) = cache.get(taps) {
                return found.clone();
            }
            for len in (1..taps.len()).rev() {
                if let Some(entry) = cache.get(&taps[..len]) {
                    let state = entry.as_ref()?;
                    prefix_len = len;
                    cached_start = Some(Arc::clone(state));
                    break;
                }
            }
        }

        let mut state = match cached_start {
            Some(prefix_state) => (*prefix_state).clone(),
            None => self.state.clone(),
        };
        for (offset, tap) in taps[prefix_len..].iter().enumerate() {
            let step_len = prefix_len + offset + 1;
            let cmd = GameCommand::ActivateMana {
                source: tap.source,
                ability: tap.ability,
            };
            let Ok(cand) = self.validate_command_on(&state, &cmd) else {
                self.post_tap_cache
                    .borrow_mut()
                    .insert(taps[..step_len].to_vec(), None);
                return None;
            };
            state = cand.into_state();

            if let Some(pending) = state.pending_decision() {
                if let RuleFrame::ManaColor(frame) = pending.frame() {
                    let desired = tap.chosen_color.filter(|c| frame.colors().contains(c));
                    let Some(color) = desired else {
                        self.post_tap_cache
                            .borrow_mut()
                            .insert(taps[..step_len].to_vec(), None);
                        return None;
                    };
                    let reply = GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::ManaColor(color),
                    };
                    let Ok(cand) = self.validate_command_on(&state, &reply) else {
                        self.post_tap_cache
                            .borrow_mut()
                            .insert(taps[..step_len].to_vec(), None);
                        return None;
                    };
                    state = cand.into_state();
                } else {
                    self.post_tap_cache
                        .borrow_mut()
                        .insert(taps[..step_len].to_vec(), None);
                    return None;
                }
            }
            let step_arc = Arc::new(state.clone());
            self.post_tap_cache
                .borrow_mut()
                .insert(taps[..step_len].to_vec(), Some(step_arc));
        }

        let final_arc = Arc::new(state);
        self.post_tap_cache
            .borrow_mut()
            .insert(taps.to_vec(), Some(Arc::clone(&final_arc)));
        Some(final_arc)
    }

    pub(crate) fn with_plan_validator<R>(
        &self,
        plan: &ManaPlan,
        visit: impl FnOnce(&mut dyn FnMut(&GameCommand) -> Result<(), DecisionSessionError>) -> R,
    ) -> Option<R> {
        if plan.taps.len() > MAX_CAST_BATCH_TAPS {
            self.record_capacity_exceeded();
            return None;
        }
        if plan.taps.is_empty() {
            let mut validator = |cmd: &GameCommand| self.validate_command(cmd).map(|_| ());
            return Some(visit(&mut validator));
        }
        let post_state = self.resolve_post_tap_state(&plan.taps)?;
        let mut validator =
            |cmd: &GameCommand| self.validate_command_on(&post_state, cmd).map(|_| ());
        Some(visit(&mut validator))
    }

    pub(crate) fn validate_plan_batch(
        &self,
        plan: &ManaPlan,
        candidates: &[GameCommand],
        exhausted: impl Fn(usize, &GameCommand, &DecisionSessionError) -> bool,
        mut on_error: impl FnMut(&DecisionSessionError),
    ) -> Vec<usize> {
        if candidates.is_empty() {
            return Vec::new();
        }
        self.with_plan_validator(plan, |validate| {
            let mut accepted = Vec::new();
            for (idx, candidate) in candidates.iter().enumerate() {
                match validate(candidate) {
                    Ok(()) => accepted.push(idx),
                    Err(error) => {
                        on_error(&error);
                        if error.is_resource_limit() || exhausted(idx, candidate, &error) {
                            break;
                        }
                    }
                }
            }
            accepted
        })
        .unwrap_or_default()
    }

    pub fn validate_candidates_with_plan(
        &self,
        plan: &ManaPlan,
        candidates: &[GameCommand],
    ) -> Vec<usize> {
        self.validate_plan_batch(plan, candidates, |_, _, _| false, |_| {})
    }

    pub(crate) fn push_action_offer(
        &self,
        action_offers: &mut Vec<ActionOffer>,
        special_commands: &mut Vec<GameCommand>,
        offer: ActionOffer,
    ) -> bool {
        if action_offers.len() >= MAX_DECISION_ITEMS {
            self.record_capacity_exceeded();
            return false;
        }
        special_commands.push(offer.command.clone());
        action_offers.push(offer);
        true
    }

    /// Engine-native cast-while-searching-library offer (e.g. Panglacial Wurm).
    pub fn query_search_cast(
        &self,
        source: ObjectId,
    ) -> Result<Option<SearchCastOffer>, DecisionSessionError> {
        let Some(program) = self.state.execution().copiable_program(source) else {
            return Ok(None);
        };
        let cost = priority::program_mana_cost(program);
        let payment = self
            .spell_mana_plans(source, false, &cost, &[])
            .into_iter()
            .find_map(|plan| {
                let cmd = GameCommand::CastUntargeted {
                    spell: source,
                    payment: Some(plan.payment.payment.clone()),
                };
                self.validate_command(&cmd).ok().map(|_| plan.payment)
            });
        if payment.is_none() {
            let announcement = GameCommand::CastWithResources {
                spell: source,
                target: None,
                payment: CastingPayment {
                    open_mana_window: true,
                    ..CastingPayment::default()
                },
            };
            let Ok(offered) = self.validate_command(&announcement) else {
                self.check_error()?;
                return Ok(None);
            };
            if !matches!(
                offered.state().pending_decision().map(|d| d.frame()),
                Some(RuleFrame::CastRecovery(frame)) if frame.chooser() == self.actor
            ) {
                return Ok(None);
            }
        }
        self.check_error()?;
        Ok(Some(SearchCastOffer { source, payment }))
    }

    /// Authoritative engine action verifier & tap planner for AI affordances.
    ///
    /// Replaces bitmask decoding (`match_resource_sample`) and `independent_picks` in
    /// `services/application/src/ai_runtime/affordances.rs`: given a candidate `GameCommand`
    /// (with or without explicit mana payment), finds a verified `(GameCommand, Vec<PlannedTap>)`
    /// directly against `self.state` using the mana sources & quoted prices from `surface`.
    pub fn verify_action_and_taps(
        &self,
        command: &GameCommand,
        mana_sources: &[ManaSourceInfo],
        candidate_plans: &[(&ManaPlan, bool)],
    ) -> Result<Option<(GameCommand, Vec<PlannedTap>)>, DecisionSessionError> {
        // 1. If the command already specifies an explicit payment (or needs none), check it
        //    directly on the current state first, then with any matching candidate tap plans.
        let command_has_payment = command_explicit_payment(command);
        if command_has_payment && self.validate_command(command).is_ok() {
            self.check_error()?;
            return Ok(Some((command.clone(), Vec::new())));
        }

        // 2. Try each candidate `(ManaPlan, allow_override_payment)` against the engine.
        for &(plan, allow_override) in candidate_plans {
            let mut candidate = command.clone();
            if !command_has_payment && allow_override {
                apply_native_payment_to_command(&mut candidate, &plan.payment);
            }
            if !self
                .validate_candidates_with_plan(plan, std::slice::from_ref(&candidate))
                .is_empty()
            {
                self.check_error()?;
                return Ok(Some((candidate, plan.taps.clone())));
            }
        }

        // 3. Direct engine cost quote fallback for `CastWithResources` / `CastUntargeted` / `CastPaid`
        //    when the AI chose valid targets/X/additional costs whose mana cost wasn't in the
        //    first candidate plan (e.g., conditional target price or X-value).
        if let GameCommand::CastWithResources {
            spell,
            target,
            payment,
        } = command
            && payment.mana.is_none()
            && !payment.open_mana_window
        {
            let game = self.state.execution();
            let turn = self.state.turn();
            if let Some(quoted) =
                game.quote_cast_mana_cost(self.actor, *spell, *target, payment.clone(), None, turn)
            {
                let parsed = ParsedManaCost::from_native(&quoted, &[], 0);
                let flags = crate::effects::SpellRestrictedSpendFlags {
                    flashback: payment.use_granted_flashback,
                    kicked: !payment.additional.is_empty(),
                    paid_alternative: payment.use_alternative || payment.disturb,
                    face_down: None,
                    chosen_x: payment.chosen_x.as_ref().map(rules_int_to_u32),
                };
                for plan in self.spell_mana_plans_with_flags(*spell, flags, &parsed, mana_sources) {
                    let mut candidate = command.clone();
                    apply_native_payment_to_command(&mut candidate, &plan.payment);
                    if !self
                        .validate_candidates_with_plan(&plan, std::slice::from_ref(&candidate))
                        .is_empty()
                    {
                        self.check_error()?;
                        return Ok(Some((candidate, plan.taps)));
                    }
                }
            }
        }

        self.check_error()?;
        Ok(None)
    }
}

fn command_explicit_payment(cmd: &GameCommand) -> bool {
    match cmd {
        GameCommand::CastWithResources { payment, .. } => {
            payment.mana.is_some() || !payment.restricted_mana.is_empty()
        }
        GameCommand::CastUntargeted { payment, .. }
        | GameCommand::CastFaceDown { payment, .. }
        | GameCommand::TurnFaceUp { payment, .. }
        | GameCommand::Plot { payment, .. }
        | GameCommand::Foretell { payment, .. }
        | GameCommand::Suspend { payment, .. }
        | GameCommand::PayToIgnoreStatic { payment, .. }
        | GameCommand::CompanionPutIntoHand { payment, .. }
        | GameCommand::Cycle { payment, .. }
        | GameCommand::CycleWithX { payment, .. }
        | GameCommand::Ninjutsu { payment, .. }
        | GameCommand::Transmute { payment, .. }
        | GameCommand::Augment { payment, .. }
        | GameCommand::ActivateWithCostObjects { payment, .. }
        | GameCommand::ActivateWithRestrictedMana { payment, .. }
        | GameCommand::ActivateUntargetedAbility { payment, .. }
        | GameCommand::ActivateEmblem { payment, .. }
        | GameCommand::ActivatePermanentTargets { payment, .. }
        | GameCommand::ActivateSlotTargets { payment, .. }
        | GameCommand::ActivateGranted { payment, .. }
        | GameCommand::ActivateLoyaltyX { payment, .. }
        | GameCommand::ActivateAbility { payment, .. }
        | GameCommand::ActivateModalAbility { payment, .. } => payment.is_some(),
        GameCommand::CastPaid { .. } => true,
        _ => false,
    }
}

fn apply_native_payment_to_command(cmd: &mut GameCommand, native: &NativePayment) {
    let pay_opt = (!native.payment.spend.is_empty() || !native.payment.from_lots.is_empty())
        .then(|| native.payment.clone());
    match cmd {
        GameCommand::CastWithResources { payment, .. } => {
            payment.mana = pay_opt;
            payment.restricted_mana.clone_from(&native.restricted_mana);
            if payment.exile_cast_type.is_none() {
                payment.exile_cast_type = native.exile_cast_type;
            }
            if payment.graveyard_permission.is_none() {
                payment.graveyard_permission = native.graveyard_permission;
            }
            if payment.alternative_cost_source.is_none() {
                payment.alternative_cost_source = native.alternative_cost_source;
            }
            payment.use_granted_flashback |= native.use_granted_flashback;
        }
        GameCommand::CastUntargeted { payment, .. }
        | GameCommand::TurnFaceUp { payment, .. }
        | GameCommand::Plot { payment, .. }
        | GameCommand::Foretell { payment, .. }
        | GameCommand::Suspend { payment, .. }
        | GameCommand::PayToIgnoreStatic { payment, .. }
        | GameCommand::CompanionPutIntoHand { payment, .. }
        | GameCommand::Cycle { payment, .. }
        | GameCommand::CycleWithX { payment, .. }
        | GameCommand::Ninjutsu { payment, .. }
        | GameCommand::Transmute { payment, .. }
        | GameCommand::Augment { payment, .. }
        | GameCommand::ActivateWithCostObjects { payment, .. }
        | GameCommand::ActivateUntargetedAbility { payment, .. }
        | GameCommand::ActivateEmblem { payment, .. }
        | GameCommand::ActivatePermanentTargets { payment, .. }
        | GameCommand::ActivateSlotTargets { payment, .. }
        | GameCommand::ActivateGranted { payment, .. }
        | GameCommand::ActivateLoyaltyX { payment, .. }
        | GameCommand::ActivateAbility { payment, .. }
        | GameCommand::ActivateModalAbility { payment, .. } => {
            *payment = pay_opt;
        }
        GameCommand::CastFaceDown {
            payment,
            restricted_mana,
            ..
        }
        | GameCommand::ActivateWithRestrictedMana {
            payment,
            restricted_mana,
            ..
        } => {
            *payment = pay_opt;
            restricted_mana.clone_from(&native.restricted_mana);
        }
        GameCommand::Cast { spell, target } => {
            if let Some(p) = pay_opt {
                *cmd = GameCommand::CastPaid {
                    spell: *spell,
                    target: *target,
                    payment: p,
                };
            }
        }
        _ => {}
    }
}

pub(crate) fn is_mana_payment_error(error: &DecisionSessionError) -> bool {
    matches!(
        error,
        DecisionSessionError::Native(cause)
            if matches!(
                cause.as_ref(),
                GameError::Effect(
                    EffectError::InsufficientMana
                        | EffectError::ManaPaymentRequired
                        | EffectError::InvalidManaPayment(_)
                )
            )
    )
}

pub fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_owned();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

#[cfg(test)]
mod tests;
