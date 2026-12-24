//! Domain 1: Engine-owned priority & mana-decision discovery (lands, mana sources,
//! spells across all zones, activated abilities via `EffectiveAbility`, and special actions).
pub(crate) mod spells;
pub(crate) use spells::*;

use super::{
    DecisionSession,
    cast_variants::{probe_prepared, probe_spell_object},
    mana_solver::solve_mana_plan_from_pool_checked_with_policy,
    target_search::quote_targets,
    types::*,
};
use crate::{
    actions::TimingError,
    activated::{ActivationOrigin, ExtraActivationCost, SourceCost},
    characteristics::{
        ActivatedAbilityKey, EffectiveAbilityKind, EvaluatedCharacteristics, ObjectCharacteristics,
        StaticContinuousAbility, StaticModifierRule,
    },
    effects::EffectError,
    face_down::{FaceDownKind, FaceUpAbility},
    game::{GameCommand, GameError, GameState, RuleFrame},
    mana::{CastMode, ManaAbilityRef, ManaCost, ManaType},
    object_identity::{ObjectId, ObjectZone},
    priority::SeatId,
    program::{BodyTarget, CardType, ExileAction, Program, Supertype},
    stack_window::StackWindowError,
    targets::TargetRef,
    turn::TurnError,
};
use spellwake_contracts::RulesInteger;
use std::collections::{BTreeMap, BTreeSet};

impl DecisionSession<'_> {
    /// Query all verified legal priority actions for `self.actor`.
    pub fn query_priority(&self) -> Result<PrioritySurface, DecisionSessionError> {
        self.query_priority_inner(false)
    }

    /// Query only verified legal mana abilities during a mana-payment or combat-tax decision.
    pub fn query_mana_decision(&self) -> Result<PrioritySurface, DecisionSessionError> {
        self.query_priority_inner(true)
    }

    fn query_priority_inner(
        &self,
        mana_only: bool,
    ) -> Result<PrioritySurface, DecisionSessionError> {
        let mut out = PrioritySurface::default();
        if self.state.outcome().is_some()
            || (!mana_only
                && (self.state.pending_decision().is_some()
                    || !self.state.execution().window().has_priority(self.actor)))
        {
            return Ok(out);
        }

        let evaluated = self.evaluated()?;
        let game = self.state.execution();
        let cards = game.window().cards();
        let mana_actor = match self.state.mana_activation_actor(self.actor) {
            Ok(actor) => actor,
            Err(_) if mana_only => return Ok(out),
            Err(_) => self.actor,
        };
        let before_pool = Self::pool_of(self.state, mana_actor);
        let external_mana = game.external_mana_tap_candidates(mana_actor, &evaluated);
        let visible = self.visible_object_ids();

        let own_hand: Vec<ObjectId> = visible
            .iter()
            .copied()
            .filter(|&id| {
                cards
                    .get(id)
                    .is_some_and(|c| c.zone() == ObjectZone::Hand(self.actor))
            })
            .collect();

        // =====================================================================
        // Pass 1: Lands (ALL zones) and Mana Abilities (ALL zones, via EffectiveAbility)
        // =====================================================================
        for &id in &visible {
            let Some(card) = cards.get(id) else {
                continue;
            };
            let zone = card.zone();
            let native_char = evaluated.get(id);
            let native_prog = self.printed_program(id);

            if !mana_only
                && game.is_active_seat(self.actor)
                && !matches!(zone, ObjectZone::Battlefield | ObjectZone::Stack)
                && is_potential_land(native_char, native_prog)
                && let Some(land_cmd) = self.probe_land_play(id, &own_hand)
            {
                out.basic_commands.push(land_cmd.clone());
                out.land_plays.push(LegalLandPlay {
                    source: id,
                    zone,
                    command: land_cmd,
                });
            }

            let controller = native_char
                .and_then(|c| c.controller)
                .or_else(|| card.controller());
            if card.owner() == self.actor
                || controller == Some(self.actor)
                || controller == Some(mana_actor)
                || external_mana.contains(&id)
            {
                let is_creature =
                    native_char.is_some_and(|c| c.current_types.contains(&CardType::Creature));
                let is_snow =
                    native_char.is_some_and(|c| c.defined.supertypes.contains(&Supertype::Snow));

                if let Some(current) = native_char {
                    for ability in current.mana_abilities() {
                        let cmd = GameCommand::ActivateMana {
                            source: id,
                            ability,
                        };
                        if let Ok(cand) = self.validate_command(&cmd) {
                            let info = classify_mana_source(
                                id,
                                ability,
                                &before_pool,
                                cand.state(),
                                mana_actor,
                                is_creature,
                                is_snow,
                            );
                            out.basic_commands.push(cmd);
                            out.mana_sources.push(info);
                        } else {
                            self.probe_explicit_mana_ability(id, ability, current, &mut out);
                        }
                    }
                }
            }
        }

        if mana_only {
            self.check_error()?;
            out.price_queries = self.take_price_queries();
            out.target_queries = self.take_target_queries();
            return Ok(out);
        }

        let candidate_targets = self.collect_candidate_targets(&visible, &evaluated);
        let own_battlefield: Vec<ObjectId> = visible
            .iter()
            .copied()
            .filter(|&id| {
                cards
                    .get(id)
                    .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                    && evaluated.get(id).and_then(|v| v.controller) == Some(self.actor)
            })
            .collect();
        let own_graveyard: Vec<ObjectId> = visible
            .iter()
            .copied()
            .filter(|&id| {
                cards
                    .get(id)
                    .is_some_and(|c| c.zone() == ObjectZone::Graveyard(self.actor))
            })
            .collect();

        // =====================================================================
        // Pass 2: Spells across ALL legal zones
        // =====================================================================
        for &id in &visible {
            let Some(card) = cards.get(id) else {
                continue;
            };
            let zone = card.zone();
            let native_char = evaluated.get(id);
            let native_prog = self.printed_program(id);

            if zone == ObjectZone::Battlefield {
                if native_char.and_then(|v| v.controller) == Some(self.actor)
                    && let Some(prepared) = native_prog.and_then(|p| p.prepare_spell.as_deref())
                    && let Some(spell) =
                        probe_prepared(self, id, prepared, &out.mana_sources, &candidate_targets)
                {
                    out.castable_spells.push(spell);
                }
                continue;
            }
            if !self.is_castable_zone(id, zone, card.owner(), &evaluated) {
                continue;
            }

            if card.owner() == self.actor
                && (zone == ObjectZone::Hand(self.actor)
                    || zone == ObjectZone::Command
                    || (zone == ObjectZone::Exile && game.warped_on(id).is_some()))
            {
                self.probe_cast_face_down(
                    id,
                    native_char,
                    &out.mana_sources,
                    &mut out.action_offers,
                    &mut out.special_commands,
                );
            }

            if is_pure_land_without_spell_face(native_char, native_prog) {
                continue;
            }

            if let Some(spell) = probe_spell_object(
                self,
                id,
                zone,
                native_prog,
                &evaluated,
                &out.mana_sources,
                &candidate_targets,
                &own_hand,
                &own_graveyard,
                &own_battlefield,
            ) {
                if zone == ObjectZone::Hand(self.actor) {
                    out.castable_hand.push(id);
                }
                out.castable_spells.push(spell);
            }
        }

        // =====================================================================
        // Pass 3: Activated Abilities across ALL zones via PR A2.1 `EffectiveAbility`
        // =====================================================================
        let own_untapped_creatures: Vec<ObjectId> = own_battlefield
            .iter()
            .copied()
            .filter(|&id| {
                cards.get(id).is_some_and(|c| c.tapped() == Some(false))
                    && evaluated
                        .get(id)
                        .is_some_and(|v| v.current_types.contains(&CardType::Creature))
            })
            .collect();
        let own_battlefield_creatures: Vec<ObjectId> = own_battlefield
            .iter()
            .copied()
            .filter(|&id| {
                evaluated
                    .get(id)
                    .is_some_and(|v| v.current_types.contains(&CardType::Creature))
            })
            .collect();

        for &id in &visible {
            let Some(card) = cards.get(id) else {
                continue;
            };
            let zone = card.zone();
            if zone == ObjectZone::Stack {
                continue;
            }
            let Some(native_char) = evaluated.get(id) else {
                continue;
            };
            let is_own_battlefield =
                zone == ObjectZone::Battlefield && native_char.controller == Some(self.actor);
            let is_opponent_battlefield = zone == ObjectZone::Battlefield && !is_own_battlefield;
            if zone != ObjectZone::Battlefield && card.owner() != self.actor {
                continue;
            }
            // Enumerate all activated abilities uniformly via PR A2.1's `effective_abilities`.
            let is_face_down = card.face_down().is_some();
            let abilities =
                game.effective_abilities(&evaluated, native_char, Some(self.actor), is_face_down);
            for effective in abilities {
                let crate::characteristics::EffectiveAbilityId::Activated(key) = effective.id
                else {
                    continue;
                };
                if effective.exhausted {
                    continue;
                }
                if is_opponent_battlefield
                    && !native_char.effective_activated_allows_non_controller(key)
                {
                    continue;
                }
                self.probe_activated_ability(
                    id,
                    key,
                    &effective,
                    native_char,
                    &evaluated,
                    &out.mana_sources,
                    &candidate_targets,
                    &own_untapped_creatures,
                    &own_battlefield_creatures,
                    &mut out.activatable_abilities,
                    &mut out.activation_offers,
                    &mut out.object_cost_offers,
                    &mut out.unfunded_activations,
                    &mut out.power_offers,
                    &mut out.action_offers,
                    &mut out.special_commands,
                );
            }
        }

        // =====================================================================
        // Pass 4: Special Actions (Foretell, Plot, Suspend, TurnFaceUp, Emblems, Planar)
        // =====================================================================
        for &id in &visible {
            let Some(card) = cards.get(id) else {
                continue;
            };
            let zone = card.zone();
            let native_char = evaluated.get(id);
            let native_prog = self.printed_program(id);

            if zone == ObjectZone::Hand(self.actor) && card.owner() == self.actor {
                self.probe_hand_special_actions(
                    id,
                    native_prog,
                    &own_battlefield_creatures,
                    &out.mana_sources,
                    &mut out.action_offers,
                    &mut out.special_commands,
                );
            }

            if matches!(zone, ObjectZone::OutsideTheGame(_) | ObjectZone::Command)
                && card.owner() == self.actor
            {
                self.probe_companion_special_actions(
                    id,
                    native_prog,
                    &out.mana_sources,
                    &mut out.action_offers,
                    &mut out.special_commands,
                );
            }

            if zone == ObjectZone::Battlefield {
                self.probe_pay_to_ignore_static(
                    id,
                    native_char,
                    &out.mana_sources,
                    &mut out.action_offers,
                    &mut out.special_commands,
                );
            }

            if zone == ObjectZone::Battlefield
                && native_char.and_then(|v| v.controller) == Some(self.actor)
                && card.face_down().is_some()
            {
                self.probe_turn_face_up(
                    id,
                    &evaluated,
                    &out.mana_sources,
                    &mut out.action_offers,
                    &mut out.special_commands,
                );
            }
        }

        if self.state.planechase().is_some()
            && self.validate_command(&GameCommand::RollPlanarDie).is_ok()
        {
            out.special_commands.push(GameCommand::RollPlanarDie);
        }

        self.probe_emblem_activations(
            &own_battlefield_creatures,
            &out.mana_sources,
            &mut out.action_offers,
            &mut out.special_commands,
        );

        out.has_any_legal_non_pass = !out.land_plays.is_empty()
            || !out.castable_spells.is_empty()
            || !out.activatable_abilities.is_empty()
            || !out.special_commands.is_empty();

        self.check_error()?;
        out.price_queries = self.take_price_queries();
        out.target_queries = self.take_target_queries();
        Ok(out)
    }

    fn is_castable_zone(
        &self,
        id: ObjectId,
        zone: ObjectZone,
        owner: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let game = self.state.execution();
        match zone {
            ObjectZone::Hand(_) => owner == self.actor,
            ObjectZone::Graveyard(_) => true,
            ObjectZone::Exile => {
                game.may_play_from_exile(id, self.actor)
                    || game.may_cast_from_granted_exile(id, self.actor)
                    || game.may_cast_free_from_exile(id, self.actor)
                    || game.foretold_on(id).is_some()
                    || game.plotted_on(id).is_some()
                    || game.warped_on(id).is_some()
                    || owner == self.actor
            }
            ObjectZone::Command => owner == self.actor,
            ObjectZone::Library(lib_owner) => {
                game.window().cards().library(lib_owner).first() == Some(&id)
                    && game
                        .library_top_access(evaluated, lib_owner, self.actor)
                        .playable
            }
            ObjectZone::Battlefield
            | ObjectZone::Stack
            | ObjectZone::OutsideTheGame(_)
            | ObjectZone::Ante
            | ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => false,
        }
    }

    fn collect_candidate_targets(
        &self,
        visible: &[ObjectId],
        evaluated: &EvaluatedCharacteristics,
    ) -> Vec<TargetRef> {
        let game = self.state.execution();
        let cards = game.window().cards();
        let mut targets = Vec::new();
        for &seat in game.window().original_participants() {
            if seat != self.actor {
                targets.push(TargetRef::Player(seat));
            }
        }
        for &id in visible {
            if cards
                .get(id)
                .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                && evaluated.get(id).and_then(|v| v.controller) != Some(self.actor)
            {
                targets.push(TargetRef::Object(id));
            }
        }
        for &id in visible {
            if cards
                .get(id)
                .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                && evaluated.get(id).and_then(|v| v.controller) == Some(self.actor)
            {
                targets.push(TargetRef::Object(id));
            }
        }
        for entry in game.window().entries() {
            targets.push(TargetRef::Stack(entry.id()));
        }
        for &id in visible {
            if cards
                .get(id)
                .is_some_and(|c| matches!(c.zone(), ObjectZone::Graveyard(_)))
            {
                targets.push(TargetRef::Object(id));
            }
        }
        for &id in visible {
            if cards.get(id).is_some_and(|c| c.zone() == ObjectZone::Exile)
                && game.face_down_exile_viewer(id).is_none()
                && game.foretold_on(id).is_none()
            {
                targets.push(TargetRef::Object(id));
            }
        }
        targets.push(TargetRef::Player(self.actor));
        targets
    }

    fn probe_land_play(&self, source: ObjectId, own_hand: &[ObjectId]) -> Option<GameCommand> {
        let basic = GameCommand::PlayLand { land: source };
        let Err(error) = self.validate_command(&basic) else {
            return Some(basic);
        };
        if let DecisionSessionError::Native(cause) = &error
            && matches!(
                cause.as_ref(),
                GameError::Turn(TurnError::LandLimitReached)
                    | GameError::Effect(
                        EffectError::NotOwnHand | EffectError::CastingFromZoneProhibited
                    )
                    | GameError::Effect(EffectError::Timing(
                        TimingError::MainPhaseRequired | TimingError::StackNotEmpty
                    ))
            )
        {
            return None;
        }
        for color in [
            ManaType::White,
            ManaType::Blue,
            ManaType::Black,
            ManaType::Red,
            ManaType::Green,
        ] {
            let cmd = GameCommand::PlayLandWithEntryColor {
                land: source,
                color,
            };
            if self.validate_command(&cmd).is_ok() {
                return Some(cmd);
            }
        }
        let reveal_none = GameCommand::PlayLandWithEntryReveal {
            land: source,
            reveal: None,
        };
        if self.validate_command(&reveal_none).is_ok() {
            return Some(reveal_none);
        }
        for &hand_card in own_hand {
            if hand_card == source {
                continue;
            }
            let cmd = GameCommand::PlayLandWithEntryReveal {
                land: source,
                reveal: Some(hand_card),
            };
            if self.validate_command(&cmd).is_ok() {
                return Some(cmd);
            }
        }
        None
    }

    fn probe_cast_face_down(
        &self,
        spell_id: ObjectId,
        native_char: Option<&ObjectCharacteristics>,
        mana_sources: &[ManaSourceInfo],
        action_offers: &mut Vec<ActionOffer>,
        special_commands: &mut Vec<GameCommand>,
    ) {
        let has_face_down = native_char.is_some_and(|c| {
            !c.abilities.face_up.is_empty() && !c.printed_text.face_up_abilities.is_empty()
        });
        if !has_face_down {
            return;
        }
        let game = self.state.execution();
        let turn = self.state.turn();
        for kind in [FaceDownKind::Morph, FaceDownKind::Disguise] {
            let Some(quoted) = game.quote_cast_mana_cost(
                self.actor,
                spell_id,
                None,
                crate::mana::CastingPayment::default(),
                Some(kind),
                turn,
            ) else {
                continue;
            };
            let cost = ParsedManaCost::from_native(&quoted, &[], 0);
            let (plans, plans_overflow) =
                self.face_down_spell_mana_plans(spell_id, kind, &cost, mana_sources);
            let mut offered = false;
            for plan in plans {
                let pay_opt =
                    (!plan.payment.payment.spend.is_empty()).then(|| plan.payment.payment.clone());
                let cmd = GameCommand::CastFaceDown {
                    spell: spell_id,
                    kind,
                    payment: pay_opt,
                    restricted_mana: plan.payment.restricted_mana.clone(),
                };
                if !self
                    .validate_candidates_with_plan(&plan, std::slice::from_ref(&cmd))
                    .is_empty()
                {
                    if !self.push_action_offer(
                        action_offers,
                        special_commands,
                        ActionOffer {
                            command: cmd,
                            taps: plan.taps.clone(),
                            quote_mana_output: false,
                            mana_inputs: Vec::new(),
                            mana_bundle: None,
                            object_candidates: Vec::new(),
                            object_cost_steps: Vec::new(),
                            sacrifice_to_turn_up: false,
                            payment: (!plan.payment.is_empty()).then_some(plan.payment),
                        },
                    ) {
                        return;
                    }
                    offered = true;
                    break;
                }
            }
            if !offered && plans_overflow {
                self.record_capacity_exceeded();
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn probe_activated_ability(
        &self,
        source: ObjectId,
        key: ActivatedAbilityKey,
        effective: &crate::characteristics::EffectiveAbility,
        native_char: &ObjectCharacteristics,
        evaluated: &EvaluatedCharacteristics,
        mana_sources: &[ManaSourceInfo],
        candidate_targets: &[TargetRef],
        own_untapped_creatures: &[ObjectId],
        own_battlefield_creatures: &[ObjectId],
        activatable_abilities: &mut Vec<(ObjectId, ActivatedAbilityKey)>,
        activation_offers: &mut Vec<((ObjectId, ActivatedAbilityKey), CastOffer)>,
        object_cost_offers: &mut BTreeMap<(ObjectId, ActivatedAbilityKey), ActivationObjectOffer>,
        unfunded_activations: &mut BTreeSet<(ObjectId, ActivatedAbilityKey)>,
        power_offers: &mut Vec<((ObjectId, ActivatedAbilityKey), PowerCostOffer)>,
        action_offers: &mut Vec<ActionOffer>,
        special_commands: &mut Vec<GameCommand>,
    ) {
        let effective_activated = native_char
            .effective_activated(key)
            .map(|(ab, terms)| (native_char, ab, terms));
        let native_ability = effective_activated.as_ref().map(|(_, ab, _)| *ab);
        let tapped = self
            .state
            .execution()
            .window()
            .cards()
            .get(source)
            .is_some_and(|c| c.tapped() == Some(true));
        if tapped && native_ability.is_some_and(|ab| matches!(ab.source_cost, SourceCost::Tap)) {
            return;
        }

        let x_syms = effective_activated.as_ref().map_or(0, |(_, ab, terms)| {
            ab.source_cost
                .generic_x_symbols()
                .unwrap_or(terms.x_mana_symbols)
        });
        let base_extras = effective_activated
            .as_ref()
            .map(|(_, _, terms)| terms.extra_costs.clone())
            .unwrap_or_default();
        let modal_spec = effective_activated
            .as_ref()
            .and_then(|(_, _, terms)| terms.modes());
        let game = self.state.execution();

        let quote_at_x = |x: u32| {
            let Some((current, ab, terms)) = effective_activated.as_ref() else {
                return ParsedManaCost::default();
            };
            let quoted = game.activation_base_price(
                evaluated,
                current,
                ab,
                terms,
                self.actor,
                (None, &i64::from(x).into()),
            );
            ParsedManaCost::from_native(&quoted, &terms.hybrid_symbols, 0)
        };
        let ability_cost = quote_at_x(0);
        let mut on_target = false;
        let quoted_extras = native_ability.and_then(|ab| {
            let minimum = ab.body.permanent_target_bounds().map_or_else(
                || {
                    usize::from(
                        !matches!(*ab.body.target, BodyTarget::None)
                            && !ab.body.is_up_to_one_target(),
                    )
                },
                |(min, _)| min,
            );
            let quote = |count, printed| {
                game.activation_extra_costs(self.actor, evaluated, native_char, ab, count, printed)
                    .ok()
            };
            if !ab.source_cost.uses_selected_cost_origin()
                && (ab.body.is_up_to_one_target()
                    || ab.body.permanent_target_bounds() == Some((0, 1)))
            {
                let zero = quote(0, base_extras.clone())?;
                if !zero.iter().any(|cost| cost.uses_selected_objects())
                    && let Some(one) = quote(1, base_extras)
                    && one.iter().any(|cost| cost.uses_selected_objects())
                {
                    on_target = true;
                    return Some(one);
                }
                return Some(zero);
            }
            quote(minimum, base_extras)
        });
        let native_extra_costs = quoted_extras.as_deref().unwrap_or_default();

        let funded = |price: &ParsedManaCost, has_x| {
            let (current, selected, terms) = effective_activated.as_ref()?;
            self.activation_floating_plan(current, selected, terms, price, has_x)
        };
        let act_policy = game.activation_mana_spend_policy(self.actor, source);
        let (plans, plans_overflow) = if ability_cost.total() > 0 || !ability_cost.hybrid.is_empty()
        {
            let (mut plans, plans_overflow) = self.activation_mana_plans_checked(
                source,
                effective_activated.as_ref(),
                x_syms > 0,
                &ability_cost,
                mana_sources,
            );
            if let Some(plan) = funded(&ability_cost, x_syms > 0)
                && !plans.contains(&plan)
            {
                plans.insert(0, plan);
            }
            (plans, plans_overflow)
        } else {
            (vec![ManaPlan::free()], false)
        };

        if plans.is_empty()
            && mana_sources.is_empty()
            && effective.input.as_ref().is_some_and(|input| {
                input.selected_cost && !input.needs_target && !input.chosen_x && !input.loyalty_x
            })
            && self.actor_pool().is_empty()
            && let Some(ab) = native_ability
            && let Some(extras) = quoted_extras.as_deref()
        {
            let selection = self.activation_object_selections(source, ab.source_cost, extras);
            if let [step] = selection.steps.as_slice()
                && step.count == 1
                && !step.candidates.is_empty()
                && step.candidates.iter().all(|&candidate| {
                    let cmd = activation_command(
                        source,
                        key,
                        ActivationOrigin::SelectedCost {
                            target: None,
                            objects: vec![candidate],
                        },
                        None,
                        None,
                    );
                    matches!(
                        self.validate_command(&cmd),
                        Err(DecisionSessionError::Native(cause))
                            if matches!(
                                cause.as_ref(),
                                GameError::Effect(EffectError::InsufficientMana)
                            )
                    )
                })
            {
                unfunded_activations.insert((source, key));
            }
        }

        let mut offered_ability = false;
        let actor_pool = self.actor_pool();
        let zone = native_char.zone;
        let id_pair = (source, key);

        for plan in plans {
            let before = (
                activatable_abilities.len(),
                action_offers.len(),
                special_commands.len(),
                power_offers.len(),
            );
            let payment_opt = (!plan.payment.payment.spend.is_empty()
                || !plan.payment.restricted_mana.is_empty())
            .then(|| plan.payment.clone());

            let make_offer = |x_choices: Vec<CastXOffer>| {
                (
                    id_pair,
                    CastOffer {
                        target_query: None,
                        target_plans: Vec::new(),
                        hybrid_choices: Vec::new(),
                        source,
                        zone,
                        untargeted: true,
                        legal_targets: Vec::new(),
                        slots: None,
                        use_slot_targets: false,
                        modes: None,
                        choose: None,
                        kicker_options: None,
                        x_choices: (!x_choices.is_empty()).then_some(x_choices),
                        x_resources: Vec::new(),
                        cost_options: None,
                        resources: Vec::new(),
                        cost_text: String::new(),
                        pay_sources: plan.pay_sources(),
                        taps: plan.taps.clone(),
                        payment: payment_opt.clone(),
                        sample_command: None,
                    },
                )
            };

            let ability_max_x = || {
                let mut lo = 0u32;
                let mut hi = MAX_OFFERED_X;
                let mut overflow = false;
                while lo < hi {
                    let mid = lo + (hi - lo).div_ceil(2);
                    if solve_mana_plan_from_pool_checked_with_policy(
                        &quote_at_x(mid),
                        &actor_pool,
                        mana_sources,
                        &act_policy,
                        &mut overflow,
                    )
                    .is_some()
                    {
                        lo = mid;
                    } else {
                        hi = mid - 1;
                    }
                }
                (lo, overflow)
            };

            let mut done = false;
            match effective.kind {
                EffectiveAbilityKind::Cycling => {
                    done = true;
                    if x_syms > 0 {
                        let mut choices = Vec::new();
                        let (max_x, mut x_overflow) = ability_max_x();
                        for x in 0..=max_x {
                            let x_cost = quote_at_x(x);
                            let Some(x_plan) = (if x_cost.total() > 0 {
                                funded(&x_cost, true).or_else(|| {
                                    solve_mana_plan_from_pool_checked_with_policy(
                                        &x_cost,
                                        &actor_pool,
                                        mana_sources,
                                        &act_policy,
                                        &mut x_overflow,
                                    )
                                })
                            } else {
                                Some(ManaPlan::free())
                            }) else {
                                continue;
                            };
                            let x_pay = (!x_plan.payment.payment.spend.is_empty()
                                || !x_plan.payment.restricted_mana.is_empty())
                            .then(|| x_plan.payment.clone());
                            let cmd = activation_command(
                                source,
                                key,
                                ActivationOrigin::Cycling,
                                Some(i64::from(x).into()),
                                x_pay.as_ref(),
                            );
                            if !self
                                .validate_candidates_with_plan(&x_plan, std::slice::from_ref(&cmd))
                                .is_empty()
                            {
                                if choices.is_empty() {
                                    special_commands.push(cmd);
                                }
                                choices.push(CastXOffer {
                                    slots: None,
                                    target_query: None,
                                    target_plans: Vec::new(),
                                    use_slot_targets: false,
                                    x,
                                    hybrid_choices: Vec::new(),
                                    cost: x_cost.format_mana_text(),
                                    taps: x_plan.taps.clone(),
                                    pay_sources: x_plan.pay_sources(),
                                    payment: x_pay,
                                    targets: None,
                                });
                            }
                        }
                        if max_x == MAX_OFFERED_X {
                            let next_x = MAX_OFFERED_X.saturating_add(1);
                            let x_cost = quote_at_x(next_x);
                            let mut next_overflow = false;
                            if let Some(x_plan) = if x_cost.total() > 0 {
                                funded(&x_cost, true).or_else(|| {
                                    solve_mana_plan_from_pool_checked_with_policy(
                                        &x_cost,
                                        &actor_pool,
                                        mana_sources,
                                        &act_policy,
                                        &mut next_overflow,
                                    )
                                })
                            } else {
                                Some(ManaPlan::free())
                            } {
                                let x_pay = (!x_plan.payment.payment.spend.is_empty()
                                    || !x_plan.payment.restricted_mana.is_empty())
                                .then(|| x_plan.payment.clone());
                                let cmd = activation_command(
                                    source,
                                    key,
                                    ActivationOrigin::Cycling,
                                    Some(i64::from(next_x).into()),
                                    x_pay.as_ref(),
                                );
                                if !self
                                    .validate_candidates_with_plan(
                                        &x_plan,
                                        std::slice::from_ref(&cmd),
                                    )
                                    .is_empty()
                                {
                                    self.record_capacity_exceeded();
                                }
                            } else if next_overflow {
                                self.record_capacity_exceeded();
                            }
                        } else if x_overflow && (!choices.is_empty() || max_x == 0) {
                            self.record_capacity_exceeded();
                        }
                        if !choices.is_empty() {
                            activatable_abilities.push(id_pair);
                            activation_offers.push(make_offer(choices));
                        }
                    } else {
                        let cmd = activation_command(
                            source,
                            key,
                            ActivationOrigin::Cycling,
                            None,
                            payment_opt.as_ref(),
                        );
                        if !self
                            .validate_candidates_with_plan(&plan, std::slice::from_ref(&cmd))
                            .is_empty()
                        {
                            activatable_abilities.push(id_pair);
                            activation_offers.push(make_offer(Vec::new()));
                            special_commands.push(cmd);
                        }
                    }
                }
                EffectiveAbilityKind::Transmute => {
                    done = true;
                    let cmd = activation_command(
                        source,
                        key,
                        ActivationOrigin::Transmute,
                        None,
                        payment_opt.as_ref(),
                    );
                    if !self
                        .validate_candidates_with_plan(&plan, std::slice::from_ref(&cmd))
                        .is_empty()
                    {
                        activatable_abilities.push(id_pair);
                        activation_offers.push(make_offer(Vec::new()));
                        special_commands.push(cmd);
                    }
                }
                EffectiveAbilityKind::Ninjutsu => {
                    done = true;
                    let candidates: Vec<GameCommand> = own_battlefield_creatures
                        .iter()
                        .map(|&attacker| {
                            activation_command(
                                source,
                                key,
                                ActivationOrigin::Ninjutsu(attacker),
                                None,
                                payment_opt.as_ref(),
                            )
                        })
                        .collect();
                    let accepted = self.validate_candidates_with_plan(&plan, &candidates);
                    if let Some(&idx) = accepted.first() {
                        activatable_abilities.push(id_pair);
                        activation_offers.push(make_offer(Vec::new()));
                        special_commands.push(candidates[idx].clone());
                    }
                }
                EffectiveAbilityKind::Crew
                | EffectiveAbilityKind::Saddle
                | EffectiveAbilityKind::Station => {
                    done = true;
                    if let Some((kind, minimum)) =
                        native_ability.and_then(|ab| ab.source_cost.power_cost())
                    {
                        let required =
                            RulesInteger::from(i64::try_from(minimum).unwrap_or(i64::MAX));
                        let mut contributors = Vec::new();
                        let mut positive = Vec::new();
                        let mut candidates = Vec::new();
                        let is_station = effective.kind == EffectiveAbilityKind::Station;
                        for &member in &self.visible_object_ids() {
                            let power = game
                                .normal_power_contribution(
                                    kind, source, self.actor, member, evaluated,
                                )
                                .ok();
                            let alternative = game
                                .matching_alternative_power_cost(
                                    kind,
                                    source,
                                    self.actor,
                                    &[member],
                                    evaluated,
                                )
                                .map(|(counter_kind, n)| (counter_kind, u32::from(n)));
                            if power.is_none() && alternative.is_none() {
                                continue;
                            }
                            if power.as_ref().is_some_and(RulesInteger::is_positive) {
                                positive.push(member);
                            }
                            if alternative.is_some() {
                                candidates.push(activation_command(
                                    source,
                                    key,
                                    ActivationOrigin::PowerCounter(member),
                                    None,
                                    None,
                                ));
                            }
                            if is_station || power.as_ref().is_some_and(|n| n >= &required) {
                                candidates.push(activation_command(
                                    source,
                                    key,
                                    ActivationOrigin::Contributors(vec![member]),
                                    None,
                                    None,
                                ));
                            }
                            contributors.push(PowerContributor {
                                source: member,
                                power,
                                alternative,
                            });
                        }
                        if positive.len() > 1 && !is_station {
                            candidates.push(activation_command(
                                source,
                                key,
                                ActivationOrigin::Contributors(positive),
                                None,
                                None,
                            ));
                        }
                        if minimum == 0 && !is_station {
                            candidates.push(activation_command(
                                source,
                                key,
                                ActivationOrigin::Contributors(Vec::new()),
                                None,
                                None,
                            ));
                        }
                        if let Some(&idx) = self
                            .validate_candidates_with_plan(&ManaPlan::free(), &candidates)
                            .first()
                        {
                            activatable_abilities.push(id_pair);
                            special_commands.push(candidates[idx].clone());
                            power_offers.push((
                                id_pair,
                                PowerCostOffer {
                                    minimum_power: u32::try_from(minimum).unwrap_or(u32::MAX),
                                    contributors,
                                },
                            ));
                        }
                    }
                }
                EffectiveAbilityKind::TapChosenPermanent => {
                    done = true;
                    let eligible: Vec<ObjectId> = own_untapped_creatures
                        .iter()
                        .copied()
                        .filter(|&h| h != source)
                        .collect();
                    let mut candidates = Vec::new();
                    for &c in &eligible {
                        candidates.push(activation_command(
                            source,
                            key,
                            ActivationOrigin::Contributors(vec![c]),
                            None,
                            None,
                        ));
                    }
                    if eligible.len() >= 2 {
                        candidates.push(activation_command(
                            source,
                            key,
                            ActivationOrigin::Contributors(eligible),
                            None,
                            None,
                        ));
                    }
                    if let Some(&idx) = self
                        .validate_candidates_with_plan(&ManaPlan::free(), &candidates)
                        .first()
                    {
                        activatable_abilities.push(id_pair);
                        special_commands.push(candidates[idx].clone());
                    }
                }
                _ => {}
            }

            if !done {
                // Selected object-cost activations (multi-step `object_payment`).
                if let Some(ab) = native_ability
                    && (ab.source_cost.uses_selected_cost_origin()
                        || native_extra_costs
                            .iter()
                            .any(|cost| cost.uses_selected_objects()))
                {
                    let selection = self.activation_object_selections(
                        source,
                        ab.source_cost,
                        native_extra_costs,
                    );
                    if let Some(objects) = selection.examples.first() {
                        let untargeted = matches!(*ab.body.target, BodyTarget::None);
                        let optional = ab.body.is_up_to_one_target()
                            || ab.body.permanent_target_bounds() == Some((0, 1));
                        let mut candidates = Vec::new();
                        if untargeted || optional {
                            candidates.push(if on_target {
                                activation_command(
                                    source,
                                    key,
                                    ActivationOrigin::PermanentTargets(Vec::new()),
                                    None,
                                    payment_opt.as_ref(),
                                )
                            } else {
                                activation_command(
                                    source,
                                    key,
                                    ActivationOrigin::SelectedCost {
                                        target: None,
                                        objects: objects.clone(),
                                    },
                                    None,
                                    payment_opt.as_ref(),
                                )
                            });
                        }
                        if !untargeted {
                            candidates.extend(candidate_targets.iter().map(|&t| {
                                activation_command(
                                    source,
                                    key,
                                    ActivationOrigin::SelectedCost {
                                        target: Some(t),
                                        objects: objects.clone(),
                                    },
                                    None,
                                    payment_opt.as_ref(),
                                )
                            }));
                        }
                        let accepted = self.validate_candidates_with_plan(&plan, &candidates);
                        if let Some(&first) = accepted.first()
                            && (!on_target || accepted.iter().any(|&i| i > 0))
                        {
                            let (pair, mut offer) = make_offer(Vec::new());
                            let targets: Vec<TargetRef> = accepted
                                .iter()
                                .filter_map(|&i| match &candidates[i] {
                                    GameCommand::ActivateWithCostObjects { target, .. } => *target,
                                    GameCommand::ActivateWithRestrictedMana {
                                        origin: ActivationOrigin::SelectedCost { target, .. },
                                        ..
                                    } => *target,
                                    _ => None,
                                })
                                .collect();
                            if !targets.is_empty() {
                                if optional && first == 0 {
                                    offer.slots = Some(vec![CastSlotOffer {
                                        group: Some(0),
                                        minimum: Some(0),
                                        maximum: None,
                                        targets,
                                        ask: "Target".into(),
                                        tuples: Vec::new(),
                                        second_target_masks: Vec::new(),
                                        third_target_masks: Vec::new(),
                                        distinct_slots: false,
                                        require_each_of: Vec::new(),
                                        division: None,
                                    }]);
                                } else {
                                    offer.untargeted = false;
                                    offer.legal_targets = targets;
                                }
                            }
                            object_cost_offers.insert(
                                pair,
                                ActivationObjectOffer {
                                    steps: selection.steps,
                                    on_target: on_target && first == 0,
                                },
                            );
                            activation_offers.push((pair, offer));
                            activatable_abilities.push(id_pair);
                            special_commands.push(candidates[first].clone());
                            done = true;
                        }
                    }

                    // Fallback single-object probe if multi-step domain couldn't prove a witness.
                    if !done {
                        let targetless = matches!(*ab.body.target, BodyTarget::None);
                        let optional = ab.body.is_up_to_one_target()
                            || ab.body.permanent_target_bounds() == Some((0, 1));
                        let visible_ids = self.visible_object_ids();
                        if let Some((Some(cmd), targets)) =
                            self.with_plan_validator(&plan, |validate| {
                                let mut first = None;
                                let mut targets = Vec::new();
                                for target in std::iter::once(None)
                                    .filter(|_| targetless || optional)
                                    .chain(
                                        candidate_targets
                                            .iter()
                                            .filter(|_| !targetless)
                                            .copied()
                                            .map(Some),
                                    )
                                {
                                    for &cost_id in &visible_ids {
                                        let cand = activation_command(
                                            source,
                                            key,
                                            ActivationOrigin::SelectedCost {
                                                target,
                                                objects: vec![cost_id],
                                            },
                                            None,
                                            payment_opt.as_ref(),
                                        );
                                        if validate(&cand).is_ok() {
                                            first.get_or_insert(cand);
                                            if let Some(t) = target {
                                                targets.push(t);
                                            }
                                            break;
                                        }
                                    }
                                }
                                (first, targets)
                            })
                        {
                            let (pair, mut offer) = make_offer(Vec::new());
                            offer.hybrid_choices.clone_from(&plan.hybrid_choices);
                            if !targets.is_empty() {
                                offer.untargeted = false;
                                offer.legal_targets = targets;
                            }
                            activation_offers.push((pair, offer));
                            activatable_abilities.push(id_pair);
                            special_commands.push(cmd);
                            done = true;
                        }
                    }
                }
            }

            if !done && let Some(spec) = modal_spec {
                done = true;
                let mut m_cands = Vec::new();
                for mode_idx in 0..=u8::try_from(spec.additional.len()).unwrap_or(u8::MAX) {
                    m_cands.push(activation_command(
                        source,
                        key,
                        ActivationOrigin::Modal(vec![CastMode {
                            mode: mode_idx,
                            target: None,
                            targets: Vec::new(),
                        }]),
                        None,
                        payment_opt.as_ref(),
                    ));
                    for &target in candidate_targets {
                        m_cands.push(activation_command(
                            source,
                            key,
                            ActivationOrigin::Modal(vec![CastMode {
                                mode: mode_idx,
                                target: Some(target),
                                targets: Vec::new(),
                            }]),
                            None,
                            payment_opt.as_ref(),
                        ));
                    }
                }
                let accepted = self.validate_candidates_with_plan(&plan, &m_cands);
                if !accepted.is_empty() {
                    activatable_abilities.push(id_pair);
                    for idx in accepted {
                        if !self.push_action_offer(
                            action_offers,
                            special_commands,
                            ActionOffer {
                                command: m_cands[idx].clone(),
                                taps: plan.taps.clone(),
                                quote_mana_output: false,
                                mana_inputs: Vec::new(),
                                mana_bundle: None,
                                object_candidates: Vec::new(),
                                object_cost_steps: Vec::new(),
                                sacrifice_to_turn_up: false,
                                payment: payment_opt.clone(),
                            },
                        ) {
                            return;
                        }
                    }
                }
            }

            if !done {
                let uses_x = native_extra_costs.iter().any(|c| c.uses_chosen_x())
                    || effective_activated.as_ref().is_some_and(|(_, ab, terms)| {
                        terms.variable_loyalty || ab.source_cost.uses_chosen_x()
                    })
                    || x_syms > 0;
                if uses_x {
                    let mut choices = Vec::new();
                    let (max_x, mut x_overflow) = if x_syms > 0 {
                        ability_max_x()
                    } else {
                        let visible_ids = self.visible_object_ids();
                        let counters = visible_ids
                            .iter()
                            .filter(|&&id| {
                                evaluated.get(id).and_then(|v| v.controller) == Some(self.actor)
                            })
                            .map(|&id| rules_int_to_u32(&game.permanent_total_counters(id)))
                            .max()
                            .unwrap_or(0);
                        let life = game
                            .life_total(self.actor)
                            .and_then(|v| v.to_usize())
                            .and_then(|n| u32::try_from(n).ok())
                            .unwrap_or(0);
                        let player_counters = game
                            .player_counters(self.actor)
                            .map(|(_, n)| rules_int_to_u32(n))
                            .chain(std::iter::once(rules_int_to_u32(
                                &game.poison_counters(self.actor),
                            )))
                            .max()
                            .unwrap_or(0);
                        let lib_count =
                            u32::try_from(game.window().cards().library(self.actor).len())
                                .unwrap_or(u32::MAX);
                        (
                            counters
                                .max(life)
                                .max(player_counters)
                                .max(lib_count)
                                .max(visible_ids.len() as u32)
                                .clamp(24, MAX_OFFERED_X),
                            false,
                        )
                    };
                    for x in 0..=max_x {
                        let x_cost = quote_at_x(x);
                        let Some(x_plan) = funded(&x_cost, true).or_else(|| {
                            solve_mana_plan_from_pool_checked_with_policy(
                                &x_cost,
                                &actor_pool,
                                mana_sources,
                                &act_policy,
                                &mut x_overflow,
                            )
                        }) else {
                            continue;
                        };
                        let x_pay = (!x_plan.payment.payment.spend.is_empty()
                            || !x_plan.payment.restricted_mana.is_empty())
                        .then(|| x_plan.payment.clone());
                        let x_int: RulesInteger = i64::from(x).into();
                        let mut x_cands = vec![activation_command(
                            source,
                            key,
                            ActivationOrigin::Untargeted,
                            Some(x_int.clone()),
                            x_pay.as_ref(),
                        )];
                        for &target in candidate_targets {
                            x_cands.push(activation_command(
                                source,
                                key,
                                ActivationOrigin::Targeted(target),
                                Some(x_int.clone()),
                                x_pay.as_ref(),
                            ));
                        }
                        let accepted = self.validate_candidates_with_plan(&x_plan, &x_cands);
                        if let Some(&idx) = accepted.first() {
                            if choices.is_empty() {
                                special_commands.push(x_cands[idx].clone());
                            }
                            choices.push(CastXOffer {
                                slots: None,
                                target_query: None,
                                target_plans: Vec::new(),
                                use_slot_targets: false,
                                x,
                                hybrid_choices: Vec::new(),
                                cost: x_cost.format_mana_text(),
                                taps: x_plan.taps.clone(),
                                pay_sources: x_plan.pay_sources(),
                                payment: x_pay,
                                targets: (idx != 0).then(|| {
                                    accepted
                                        .iter()
                                        .filter_map(|i| {
                                            i.checked_sub(1).map(|j| candidate_targets[j])
                                        })
                                        .collect()
                                }),
                            });
                        }
                    }
                    if max_x == MAX_OFFERED_X {
                        let next_x = MAX_OFFERED_X.saturating_add(1);
                        let x_cost = quote_at_x(next_x);
                        let mut next_overflow = false;
                        if let Some(x_plan) = funded(&x_cost, true).or_else(|| {
                            solve_mana_plan_from_pool_checked_with_policy(
                                &x_cost,
                                &actor_pool,
                                mana_sources,
                                &act_policy,
                                &mut next_overflow,
                            )
                        }) {
                            let x_pay = (!x_plan.payment.payment.spend.is_empty()
                                || !x_plan.payment.restricted_mana.is_empty())
                            .then(|| x_plan.payment.clone());
                            let x_int: RulesInteger = i64::from(next_x).into();
                            let mut x_cands = vec![activation_command(
                                source,
                                key,
                                ActivationOrigin::Untargeted,
                                Some(x_int.clone()),
                                x_pay.as_ref(),
                            )];
                            for &target in candidate_targets {
                                x_cands.push(activation_command(
                                    source,
                                    key,
                                    ActivationOrigin::Targeted(target),
                                    Some(x_int.clone()),
                                    x_pay.as_ref(),
                                ));
                            }
                            if !self
                                .validate_candidates_with_plan(&x_plan, &x_cands)
                                .is_empty()
                            {
                                self.record_capacity_exceeded();
                            }
                        } else if next_overflow {
                            self.record_capacity_exceeded();
                        }
                    } else if x_overflow && (!choices.is_empty() || max_x == 0) {
                        self.record_capacity_exceeded();
                    }
                    if !choices.is_empty() {
                        activatable_abilities.push(id_pair);
                        activation_offers.push(make_offer(choices));
                        done = true;
                    }
                }
            }

            if !done {
                let independent = native_ability.and_then(|ab| {
                    independent_activation_slots(self, source, &ab.body, &plan, candidate_targets)
                });
                let search = if independent.is_none() {
                    native_ability.and_then(|ab| {
                        announcement_plans(self, source, &plan, None, &ab.body, candidate_targets)
                    })
                } else {
                    None
                };
                if independent.is_some() || search.is_some() {
                    let grouped = search.as_ref().is_some_and(|(grouped, _)| *grouped);
                    let make = |groups: &super::target_search::NativeTargetPlan| {
                        let origin = if grouped {
                            ActivationOrigin::slot_targets(groups.clone())
                        } else {
                            ActivationOrigin::PermanentTargets(groups[0].clone())
                        };
                        activation_command(source, key, origin, None, payment_opt.as_ref())
                    };
                    let (pair, mut offer) = make_offer(Vec::new());
                    offer.use_slot_targets = grouped;
                    let witness = if let Some((_, search)) = search {
                        quote_targets(self, &plan, search, None, make, &mut false).map(|quoted| {
                            offer.target_query = quoted.query;
                            offer.target_plans = quoted.plans;
                            quoted.witness
                        })
                    } else if let Some(flat) = independent {
                        let proposals = flat.witnesses();
                        let candidates: Vec<_> = proposals.iter().map(make).collect();
                        let accepted = self.validate_candidates_with_plan(&plan, &candidates);
                        if accepted.len() == proposals.len() {
                            offer.slots = Some(flat.slots(self, evaluated));
                        } else {
                            offer.target_plans =
                                accepted.iter().map(|&i| proposals[i].clone()).collect();
                        }
                        accepted.first().map(|&i| candidates[i].clone())
                    } else {
                        None
                    };
                    if let Some(first) = witness {
                        activation_offers.push((pair, offer));
                        activatable_abilities.push(id_pair);
                        special_commands.push(first);
                        done = true;
                    }
                }
            }

            if !done {
                let untargeted = [activation_command(
                    source,
                    key,
                    ActivationOrigin::Untargeted,
                    None,
                    payment_opt.as_ref(),
                )];
                let mut untargeted_blocked = false;
                let untargeted_ok = !self
                    .validate_plan_batch(
                        &plan,
                        &untargeted,
                        |_, _, _| false,
                        |error| {
                            if (is_target_independent_activation_error(error)
                                || matches!(
                                    error,
                                    DecisionSessionError::Native(cause)
                                        if matches!(
                                            cause.as_ref(),
                                            GameError::Effect(EffectError::InvalidCastResource)
                                        )
                                ))
                                && !matches!(
                                    error,
                                    DecisionSessionError::Native(cause)
                                        if matches!(
                                            cause.as_ref(),
                                            GameError::Effect(EffectError::UnexpectedTarget)
                                        )
                                )
                            {
                                untargeted_blocked = true;
                            }
                        },
                    )
                    .is_empty();
                if untargeted_ok {
                    let (pair, mut offer) = make_offer(Vec::new());
                    offer.hybrid_choices.clone_from(&plan.hybrid_choices);
                    activation_offers.push((pair, offer));
                    activatable_abilities.push(id_pair);
                } else if !untargeted_blocked
                    && !native_extra_costs.iter().any(|c| c.uses_selected_objects())
                    && !candidate_targets.is_empty()
                {
                    let targeted_cands: Vec<GameCommand> = candidate_targets
                        .iter()
                        .map(|&target| {
                            activation_command(
                                source,
                                key,
                                ActivationOrigin::Targeted(target),
                                None,
                                payment_opt.as_ref(),
                            )
                        })
                        .collect();
                    let accepted = self.validate_plan_batch(
                        &plan,
                        &targeted_cands,
                        |idx, _, error| {
                            idx == 0
                                && (is_target_independent_activation_error(error)
                                    || matches!(
                                        error,
                                        DecisionSessionError::Native(cause)
                                            if matches!(
                                                cause.as_ref(),
                                                GameError::Effect(
                                                    EffectError::InvalidCastResource
                                                        | EffectError::InsufficientMana
                                                        | EffectError::ManaPaymentRequired
                                                        | EffectError::InvalidManaPayment(_)
                                                )
                                            )
                                    ))
                        },
                        |_| {},
                    );
                    if !accepted.is_empty() {
                        let legal_targets: Vec<TargetRef> =
                            accepted.into_iter().map(|i| candidate_targets[i]).collect();
                        let (pair, mut offer) = make_offer(Vec::new());
                        offer.hybrid_choices.clone_from(&plan.hybrid_choices);
                        offer.untargeted = false;
                        offer.legal_targets = legal_targets;
                        activation_offers.push((pair, offer));
                        activatable_abilities.push(id_pair);
                    }
                }
            }

            if before
                != (
                    activatable_abilities.len(),
                    action_offers.len(),
                    special_commands.len(),
                    power_offers.len(),
                )
            {
                offered_ability = true;
                break;
            }
        }
        if !offered_ability && plans_overflow {
            self.record_capacity_exceeded();
        }
    }

    fn probe_hand_special_actions(
        &self,
        source: ObjectId,
        native_prog: Option<&Program>,
        own_battlefield_creatures: &[ObjectId],
        mana_sources: &[ManaSourceInfo],
        action_offers: &mut Vec<ActionOffer>,
        special_commands: &mut Vec<GameCommand>,
    ) {
        if let Some(ExileAction::Foretell { .. }) =
            native_prog.and_then(|p| p.exile_action.as_ref())
        {
            let cost = ParsedManaCost {
                generic: 2,
                ..ParsedManaCost::default()
            };
            if let Some(plan) = self.solve_mana_plan_general(&cost, mana_sources) {
                let cmd = GameCommand::Foretell {
                    source,
                    payment: Some(plan.payment.payment.clone()),
                };
                if !self
                    .validate_candidates_with_plan(&plan, std::slice::from_ref(&cmd))
                    .is_empty()
                {
                    self.push_action_offer(
                        action_offers,
                        special_commands,
                        ActionOffer {
                            command: cmd,
                            taps: plan.taps,
                            quote_mana_output: false,
                            mana_inputs: Vec::new(),
                            mana_bundle: None,
                            object_candidates: Vec::new(),
                            object_cost_steps: Vec::new(),
                            sacrifice_to_turn_up: false,
                            payment: Some(plan.payment),
                        },
                    );
                }
            }
        }

        if let Some(ExileAction::Suspend { price, .. } | ExileAction::SuspendX { price, .. }) =
            native_prog.and_then(|p| p.exile_action.as_ref())
        {
            let cost = ParsedManaCost::from_native(price, &[], 0);
            if let Some(plan) = self.solve_mana_plan_general(&cost, mana_sources) {
                let pay =
                    (!plan.payment.payment.spend.is_empty()).then(|| plan.payment.payment.clone());
                let cmd = GameCommand::Suspend {
                    source,
                    payment: pay,
                };
                if !self
                    .validate_candidates_with_plan(&plan, std::slice::from_ref(&cmd))
                    .is_empty()
                {
                    self.push_action_offer(
                        action_offers,
                        special_commands,
                        ActionOffer {
                            command: cmd,
                            taps: plan.taps,
                            quote_mana_output: false,
                            mana_inputs: Vec::new(),
                            mana_bundle: None,
                            object_candidates: Vec::new(),
                            object_cost_steps: Vec::new(),
                            sacrifice_to_turn_up: false,
                            payment: (!plan.payment.is_empty()).then_some(plan.payment),
                        },
                    );
                }
            }
        }

        if let Some(plot_price) = native_prog.and_then(|p| p.plot.as_ref()) {
            let cost = ParsedManaCost::from_native(plot_price, &[], 0);
            if let Some(plan) = self.solve_mana_plan_general(&cost, mana_sources) {
                let pay =
                    (!plan.payment.payment.spend.is_empty()).then(|| plan.payment.payment.clone());
                let cmd = GameCommand::Plot {
                    source,
                    payment: pay,
                };
                if !self
                    .validate_candidates_with_plan(&plan, std::slice::from_ref(&cmd))
                    .is_empty()
                {
                    self.push_action_offer(
                        action_offers,
                        special_commands,
                        ActionOffer {
                            command: cmd,
                            taps: plan.taps,
                            quote_mana_output: false,
                            mana_inputs: Vec::new(),
                            mana_bundle: None,
                            object_candidates: Vec::new(),
                            object_cost_steps: Vec::new(),
                            sacrifice_to_turn_up: false,
                            payment: (!plan.payment.is_empty()).then_some(plan.payment),
                        },
                    );
                }
            }
        }

        if native_prog.is_some_and(|p| {
            p.continuous
                .as_deref()
                .into_iter()
                .chain(&p.additional_battlefield_abilities)
                .any(|ab| {
                    matches!(
                        ab,
                        StaticContinuousAbility::Modifier {
                            rule: StaticModifierRule::DiscardFromHandAnyTimeAsInstant,
                            ..
                        }
                    )
                })
        }) {
            let cmd = GameCommand::DiscardSpecialAction { source };
            if self.validate_command(&cmd).is_ok() {
                self.push_action_offer(
                    action_offers,
                    special_commands,
                    ActionOffer {
                        command: cmd,
                        taps: Vec::new(),
                        quote_mana_output: false,
                        mana_inputs: Vec::new(),
                        mana_bundle: None,
                        object_candidates: Vec::new(),
                        object_cost_steps: Vec::new(),
                        sacrifice_to_turn_up: false,
                        payment: None,
                    },
                );
            }
        }

        if let Some(aug) = native_prog.and_then(|p| p.augment.as_deref()) {
            let cost = ParsedManaCost::from_native(&aug.cost, &[], 0);
            if let Some(plan) = self.solve_mana_plan_general(&cost, mana_sources) {
                let pay =
                    (!plan.payment.payment.spend.is_empty()).then(|| plan.payment.payment.clone());
                let candidates: Vec<GameCommand> = own_battlefield_creatures
                    .iter()
                    .map(|&host| GameCommand::Augment {
                        source,
                        host,
                        payment: pay.clone(),
                    })
                    .collect();
                for idx in self.validate_candidates_with_plan(&plan, &candidates) {
                    if !self.push_action_offer(
                        action_offers,
                        special_commands,
                        ActionOffer {
                            command: candidates[idx].clone(),
                            taps: plan.taps.clone(),
                            quote_mana_output: false,
                            mana_inputs: Vec::new(),
                            mana_bundle: None,
                            object_candidates: Vec::new(),
                            object_cost_steps: Vec::new(),
                            sacrifice_to_turn_up: false,
                            payment: (!plan.payment.is_empty()).then(|| plan.payment.clone()),
                        },
                    ) {
                        return;
                    }
                }
            }
        }
    }

    fn probe_companion_special_actions(
        &self,
        card: ObjectId,
        native_prog: Option<&Program>,
        mana_sources: &[ManaSourceInfo],
        action_offers: &mut Vec<ActionOffer>,
        special_commands: &mut Vec<GameCommand>,
    ) {
        let has_companion = native_prog.is_some_and(|p| {
            p.continuous
                .as_deref()
                .into_iter()
                .chain(&p.additional_battlefield_abilities)
                .any(|ab| matches!(ab, StaticContinuousAbility::Companion { .. }))
        });
        if !has_companion {
            return;
        }
        let reveal = GameCommand::RevealCompanion { card };
        if self.validate_command(&reveal).is_ok()
            && !self.push_action_offer(
                action_offers,
                special_commands,
                ActionOffer {
                    command: reveal,
                    taps: Vec::new(),
                    quote_mana_output: false,
                    mana_inputs: Vec::new(),
                    mana_bundle: None,
                    object_candidates: Vec::new(),
                    object_cost_steps: Vec::new(),
                    sacrifice_to_turn_up: false,
                    payment: None,
                },
            )
        {
            return;
        }
        let cost = ParsedManaCost::from_native(&ManaCost::generic(3.into()), &[], 0);
        if let Some(plan) = self.solve_mana_plan_general(&cost, mana_sources) {
            let pay =
                (!plan.payment.payment.spend.is_empty()).then(|| plan.payment.payment.clone());
            let cmd = GameCommand::CompanionPutIntoHand { card, payment: pay };
            if !self
                .validate_candidates_with_plan(&plan, std::slice::from_ref(&cmd))
                .is_empty()
            {
                self.push_action_offer(
                    action_offers,
                    special_commands,
                    ActionOffer {
                        command: cmd,
                        taps: plan.taps,
                        quote_mana_output: false,
                        mana_inputs: Vec::new(),
                        mana_bundle: None,
                        object_candidates: Vec::new(),
                        object_cost_steps: Vec::new(),
                        sacrifice_to_turn_up: false,
                        payment: (!plan.payment.is_empty()).then_some(plan.payment),
                    },
                );
            }
        }
    }

    fn probe_pay_to_ignore_static(
        &self,
        source: ObjectId,
        native_char: Option<&ObjectCharacteristics>,
        mana_sources: &[ManaSourceInfo],
        action_offers: &mut Vec<ActionOffer>,
        special_commands: &mut Vec<GameCommand>,
    ) {
        let Some(ch) = native_char else {
            return;
        };
        for ab in ch
            .printed_text
            .continuous
            .as_deref()
            .into_iter()
            .chain(&ch.printed_text.additional_battlefield_abilities)
        {
            let is_active = ch.abilities.continuous == Some(ab.id())
                || ch
                    .abilities
                    .additional_battlefield_abilities
                    .contains(&ab.id());
            if !is_active {
                continue;
            }
            let StaticContinuousAbility::IgnorableStatic { id, cost, .. } = ab else {
                continue;
            };
            match cost.as_ref() {
                ExtraActivationCost::PayMana(mc) => {
                    let parsed = ParsedManaCost::from_native(mc, &[], 0);
                    if let Some(plan) = self.solve_mana_plan_general(&parsed, mana_sources) {
                        let pay = (!plan.payment.payment.spend.is_empty())
                            .then(|| plan.payment.payment.clone());
                        let cmd = GameCommand::PayToIgnoreStatic {
                            source,
                            ability: *id,
                            payment: pay,
                        };
                        if !self
                            .validate_candidates_with_plan(&plan, std::slice::from_ref(&cmd))
                            .is_empty()
                            && !self.push_action_offer(
                                action_offers,
                                special_commands,
                                ActionOffer {
                                    command: cmd,
                                    taps: plan.taps,
                                    quote_mana_output: false,
                                    mana_inputs: Vec::new(),
                                    mana_bundle: None,
                                    object_candidates: Vec::new(),
                                    object_cost_steps: Vec::new(),
                                    sacrifice_to_turn_up: false,
                                    payment: (!plan.payment.is_empty()).then_some(plan.payment),
                                },
                            )
                        {
                            return;
                        }
                    }
                }
                ExtraActivationCost::SacrificePermanent { .. }
                | ExtraActivationCost::ExileObjects { .. } => {
                    let cmd = GameCommand::PayToIgnoreStatic {
                        source,
                        ability: *id,
                        payment: None,
                    };
                    if self.validate_command(&cmd).is_ok()
                        && !self.push_action_offer(
                            action_offers,
                            special_commands,
                            ActionOffer {
                                command: cmd,
                                taps: Vec::new(),
                                quote_mana_output: false,
                                mana_inputs: Vec::new(),
                                mana_bundle: None,
                                object_candidates: Vec::new(),
                                object_cost_steps: Vec::new(),
                                sacrifice_to_turn_up: false,
                                payment: None,
                            },
                        )
                    {
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    fn probe_turn_face_up(
        &self,
        source: ObjectId,
        evaluated: &EvaluatedCharacteristics,
        mana_sources: &[ManaSourceInfo],
        action_offers: &mut Vec<ActionOffer>,
        special_commands: &mut Vec<GameCommand>,
    ) {
        let game = self.state.execution();
        let Ok(Some(preview)) = game.face_up_preview(source) else {
            return;
        };
        let mut options: Vec<(usize, ManaCost, Option<u8>)> = preview
            .abilities
            .face_up
            .iter()
            .filter_map(|&index| {
                let rule = preview.printed_text.face_up_abilities.get(index)?;
                let price = game.face_up_mana_cost(evaluated, self.actor, source, rule);
                let x_count = match rule {
                    FaceUpAbility::VariableX { x_count, .. } => Some((*x_count).max(1)),
                    _ => None,
                };
                Some((index, price, x_count))
            })
            .collect();
        if let Some(price) = game.manifest_face_up_cost(source) {
            options.push((
                preview.printed_text.face_up_abilities.len(),
                price.clone(),
                None,
            ));
        }

        let face_up_policy = game.general_mana_spend_policy(self.actor);
        let pool = self.actor_pool();
        for (ability_idx, price, x_count) in options {
            let extras = preview
                .printed_text
                .face_up_abilities
                .get(ability_idx)
                .map_or(&[][..], FaceUpAbility::extra_costs);
            let selections = self.extra_cost_object_selections(source, extras, true);
            if selections.examples.is_empty() {
                continue;
            }
            let cost = ParsedManaCost::from_native(&price, &[], x_count.unwrap_or(0));
            let (max_x, x_overflow) = super::mana_solver::max_affordable_x_checked_with_policy(
                &cost,
                &pool,
                mana_sources,
                &face_up_policy,
            );
            let mut offered_any = false;
            for x in 0..=max_x {
                let (plans, plans_overflow) =
                    self.action_mana_plans_checked(&cost.with_x(x), mana_sources);
                let mut offered_for_x = false;
                for selected_objects in &selections.examples {
                    for plan in &plans {
                        let cmd = GameCommand::TurnFaceUp {
                            permanent: source,
                            ability: ability_idx,
                            payment: (!plan.payment.payment.spend.is_empty())
                                .then(|| plan.payment.payment.clone()),
                            selected_objects: selected_objects.clone(),
                        };
                        if !self
                            .validate_candidates_with_plan(plan, std::slice::from_ref(&cmd))
                            .is_empty()
                        {
                            if !self.push_action_offer(
                                action_offers,
                                special_commands,
                                ActionOffer {
                                    command: cmd,
                                    taps: plan.taps.clone(),
                                    quote_mana_output: false,
                                    mana_inputs: Vec::new(),
                                    mana_bundle: None,
                                    object_candidates: selections.candidates.clone(),
                                    object_cost_steps: selections.steps.clone(),
                                    sacrifice_to_turn_up: selections.sacrifice,
                                    payment: (!plan.payment.payment.spend.is_empty()).then(|| {
                                        NativePayment {
                                            payment: plan.payment.payment.clone(),
                                            ..NativePayment::default()
                                        }
                                    }),
                                },
                            ) {
                                return;
                            }
                            offered_any = true;
                            offered_for_x = true;
                            break;
                        }
                    }
                }
                if !offered_for_x && plans_overflow {
                    self.record_capacity_exceeded();
                }
            }
            if cost.has_x && max_x == MAX_OFFERED_X {
                let next_x = MAX_OFFERED_X.saturating_add(1);
                let (plans, plans_overflow) =
                    self.action_mana_plans_checked(&cost.with_x(next_x), mana_sources);
                let overflow = plans_overflow
                    || selections.examples.iter().any(|selected_objects| {
                        plans.iter().any(|plan| {
                            let cmd = GameCommand::TurnFaceUp {
                                permanent: source,
                                ability: ability_idx,
                                payment: (!plan.payment.payment.spend.is_empty())
                                    .then(|| plan.payment.payment.clone()),
                                selected_objects: selected_objects.clone(),
                            };
                            !self
                                .validate_candidates_with_plan(plan, std::slice::from_ref(&cmd))
                                .is_empty()
                        })
                    });
                if overflow {
                    self.record_capacity_exceeded();
                }
            } else if cost.has_x && x_overflow && (offered_any || max_x == 0) {
                self.record_capacity_exceeded();
            }
        }
    }

    fn probe_emblem_activations(
        &self,
        own_battlefield_creatures: &[ObjectId],
        mana_sources: &[ManaSourceInfo],
        offers: &mut Vec<ActionOffer>,
        special_commands: &mut Vec<GameCommand>,
    ) {
        if own_battlefield_creatures.is_empty() {
            return;
        }
        for emblem in self
            .state
            .execution()
            .emblems()
            .filter(|e| e.controller == self.actor)
        {
            let Some(cost) = emblem.definition.sacrifice_activation_cost() else {
                continue;
            };
            let parsed = ParsedManaCost::from_native(&cost, &[], 0);
            let mut accepted = BTreeSet::new();
            let (plans, plans_overflow) = self.action_mana_plans_checked(&parsed, mana_sources);
            for plan in plans {
                if !plan.payment.restricted_mana.is_empty() {
                    continue;
                }
                let candidates: Vec<GameCommand> = own_battlefield_creatures
                    .iter()
                    .copied()
                    .filter(|c| !accepted.contains(c))
                    .map(|creature| GameCommand::ActivateEmblem {
                        emblem: emblem.id,
                        creature,
                        payment: Some(plan.payment.payment.clone()),
                    })
                    .collect();
                for i in self.validate_candidates_with_plan(&plan, &candidates) {
                    if let GameCommand::ActivateEmblem { creature, .. } = &candidates[i] {
                        if accepted.is_empty() {
                            special_commands.push(candidates[i].clone());
                        }
                        accepted.insert(*creature);
                        if offers.len() >= MAX_DECISION_ITEMS {
                            self.record_capacity_exceeded();
                            return;
                        }
                        offers.push(ActionOffer {
                            command: candidates[i].clone(),
                            taps: plan.taps.clone(),
                            quote_mana_output: false,
                            mana_inputs: Vec::new(),
                            mana_bundle: None,
                            object_candidates: Vec::new(),
                            object_cost_steps: Vec::new(),
                            sacrifice_to_turn_up: false,
                            payment: Some(plan.payment.clone()),
                        });
                    }
                }
            }
            if accepted.is_empty() && plans_overflow {
                self.record_capacity_exceeded();
            }
        }
    }
}

pub(crate) fn activation_command(
    source: ObjectId,
    key: ActivatedAbilityKey,
    origin: ActivationOrigin,
    chosen_x: Option<RulesInteger>,
    payment: Option<&NativePayment>,
) -> GameCommand {
    let has_restricted = payment.is_some_and(|p| !p.restricted_mana.is_empty());
    let plain = payment.map(|p| p.payment.clone());
    let restricted = payment
        .map(|p| p.restricted_mana.clone())
        .unwrap_or_default();

    if key.is_granted() || has_restricted {
        return GameCommand::ActivateWithRestrictedMana {
            source,
            ability: key.ability_id(),
            granting_effect: key.granting_effect(),
            origin,
            chosen_x,
            payment: plain,
            restricted_mana: restricted,
        };
    }

    match (origin, chosen_x) {
        (ActivationOrigin::Untargeted, None) => GameCommand::ActivateUntargetedAbility {
            source,
            ability: key.ability_id(),
            payment: plain,
        },
        (ActivationOrigin::Untargeted, Some(x)) => GameCommand::ActivateWithRestrictedMana {
            source,
            ability: key.ability_id(),
            granting_effect: None,
            origin: ActivationOrigin::Untargeted,
            chosen_x: Some(x),
            payment: plain,
            restricted_mana: Vec::new(),
        },
        (ActivationOrigin::Targeted(target), None) => GameCommand::ActivateAbility {
            source,
            ability: key.ability_id(),
            target,
            payment: plain,
        },
        (ActivationOrigin::Targeted(target), Some(x)) => GameCommand::ActivateLoyaltyX {
            source,
            ability: key.ability_id(),
            target,
            chosen_x: x,
            payment: plain,
        },
        (ActivationOrigin::Cycling, None) => GameCommand::Cycle {
            source,
            ability: key.ability_id(),
            payment: plain,
        },
        (ActivationOrigin::Cycling, Some(x)) => GameCommand::CycleWithX {
            source,
            ability: key.ability_id(),
            chosen_x: x,
            payment: plain,
        },
        (ActivationOrigin::Ninjutsu(attacker), _) => GameCommand::Ninjutsu {
            source,
            ability: key.ability_id(),
            attacker,
            payment: plain,
        },
        (ActivationOrigin::Transmute, _) => GameCommand::Transmute {
            source,
            ability: key.ability_id(),
            payment: plain,
        },
        (ActivationOrigin::Contributors(creatures), _) => GameCommand::ActivateWithCreatures {
            source,
            ability: key.ability_id(),
            creatures,
        },
        (ActivationOrigin::SelectedCost { target, objects }, None) => {
            GameCommand::ActivateWithCostObjects {
                source,
                ability: key.ability_id(),
                granting_effect: None,
                target,
                objects,
                payment: plain,
            }
        }
        (ActivationOrigin::PermanentTargets(targets), None) => {
            GameCommand::ActivatePermanentTargets {
                source,
                ability: key.ability_id(),
                targets,
                payment: plain,
            }
        }
        (
            ActivationOrigin::SlotTargets {
                slot_targets,
                objects,
                extra_objects,
            },
            None,
        ) if objects.is_empty() && extra_objects.is_empty() => GameCommand::ActivateSlotTargets {
            source,
            ability: key.ability_id(),
            slot_targets,
            payment: plain,
        },
        (ActivationOrigin::Modal(modes), None) => GameCommand::ActivateModalAbility {
            source,
            ability: key.ability_id(),
            modes,
            payment: plain,
        },
        (origin, chosen_x) => GameCommand::ActivateWithRestrictedMana {
            source,
            ability: key.ability_id(),
            granting_effect: key.granting_effect(),
            origin,
            chosen_x,
            payment: plain,
            restricted_mana: restricted,
        },
    }
}

fn is_potential_land(
    native_char: Option<&ObjectCharacteristics>,
    native_prog: Option<&Program>,
) -> bool {
    if native_char.is_some_and(|c| c.current_types.contains(&CardType::Land)) {
        return true;
    }
    if native_prog.is_some_and(|p| {
        p.card_types.contains(&CardType::Land)
            || p.modal_back
                .as_deref()
                .is_some_and(|b| b.card_types.contains(&CardType::Land))
    }) {
        return true;
    }
    false
}

fn is_pure_land_without_spell_face(
    native_char: Option<&ObjectCharacteristics>,
    native_prog: Option<&Program>,
) -> bool {
    let is_land = native_char.is_some_and(|c| c.current_types.contains(&CardType::Land))
        || native_prog.is_some_and(|p| p.card_types.contains(&CardType::Land));
    if !is_land {
        return false;
    }
    if let Some(p) = native_prog
        && (p.adventure.is_some()
            || p.split.is_some()
            || p.modal_back
                .as_deref()
                .is_some_and(|b| !b.card_types.contains(&CardType::Land)))
    {
        return false;
    }
    true
}

fn classify_mana_source(
    source: ObjectId,
    ability: ManaAbilityRef,
    before_pool: &BTreeMap<ManaType, u32>,
    after_state: &GameState,
    actor: SeatId,
    is_creature: bool,
    is_snow: bool,
) -> ManaSourceInfo {
    if let Some(pending) = after_state.pending_decision()
        && let RuleFrame::ManaColor(frame) = pending.frame()
    {
        let colors: BTreeSet<ManaType> = frame.colors().iter().copied().collect();
        let amount = rules_int_to_u32(frame.amount());
        return ManaSourceInfo::choose_color(source, ability, amount, colors, is_creature, is_snow);
    }

    let after_pool = DecisionSession::pool_of(after_state, actor);
    let mut diff: BTreeMap<ManaType, u32> = BTreeMap::new();
    for (color, after_amt) in after_pool {
        let before_amt = before_pool.get(&color).copied().unwrap_or(0);
        if after_amt > before_amt {
            diff.insert(color, after_amt - before_amt);
        }
    }
    ManaSourceInfo::fixed_bundle(source, ability, diff, is_creature, is_snow)
}

fn is_target_independent_activation_error(error: &DecisionSessionError) -> bool {
    matches!(
        error,
        DecisionSessionError::Native(cause)
            if matches!(
                cause.as_ref(),
                GameError::Effect(
                    EffectError::UnexpectedTarget
                        | EffectError::Timing(_)
                        | EffectError::NotAbilitySource
                        | EffectError::UnknownActivatedAbility
                        | EffectError::NotOwnHand
                        | EffectError::SplitSecond
                        | EffectError::OpponentActionProhibited
                        | EffectError::ArtifactActivationProhibited
                        | EffectError::CreatureTapRestricted
                        | EffectError::LoyaltyAlreadyActivated
                        | EffectError::InsufficientLoyalty
                        | EffectError::AlreadyExhausted
                        | EffectError::ActivationConditionNotMet
                        | EffectError::WrongPhase
                        | EffectError::Window(
                            StackWindowError::NotOwnHand
                                | StackWindowError::WrongController
                                | StackWindowError::SourceTapped
                                | StackWindowError::NotInPriority
                                | StackWindowError::Priority(_)
                                | StackWindowError::Objects(_)
                        )
                )
            )
    )
}
