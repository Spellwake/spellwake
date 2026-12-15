//! Paid special actions that move a hand card to a fresh exile incarnation.
use super::*;
use crate::program::ExileAction;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExileHandAction {
    Plot,
    Foretell,
    Suspend,
}

impl EffectWindow {
    /// Turn on which this exact face-up card became plotted.
    pub fn plotted_on(&self, object: ObjectId) -> Option<u64> {
        self.plotted.get(&object).copied()
    }

    /// Return the turn on which this exact currently exiled card was foretold.
    /// The owner may inspect the card while it remains face down in exile.
    pub fn foretold_on(&self, object: ObjectId) -> Option<u64> {
        self.window
            .cards()
            .get(object)
            .filter(|card| card.zone() == ObjectZone::Exile)?;
        self.characteristics.foretold.get(&object).copied()
    }

    pub(super) fn keyword_special_action_cost_modifier(
        &self,
        current: &EvaluatedCharacteristics,
        actor: SeatId,
        kind: crate::characteristics::CastKeywordCostKind,
    ) -> (i64, bool, Option<ManaCost>) {
        let mut net_delta: i64 = 0;
        let mut allow_any_turn = false;
        let mut override_cost: Option<ManaCost> = None;
        let foretold_count = self
            .characteristics
            .foretold_this_turn
            .get(&actor)
            .copied()
            .unwrap_or(0);
        let matches_ctrl = |rel: crate::program::PlayerRelation, ctrl: SeatId| match rel {
            crate::program::PlayerRelation::Controller => ctrl == actor,
            crate::program::PlayerRelation::Opponent => ctrl != actor,
            crate::program::PlayerRelation::AnyParticipant => true,
        };
        let mut apply_mod = |modifier: &crate::characteristics::SpellCostModifier, ctrl: SeatId| {
            if let crate::characteristics::SpellCostModifier::KeywordCastCost {
                keyword,
                controller,
                delta,
                less,
                any_players_turn,
                first_each_turn,
                set_cost,
            } = modifier
                && *keyword == kind
                && matches_ctrl(*controller, ctrl)
            {
                if *first_each_turn
                    && !(kind == crate::characteristics::CastKeywordCostKind::Foretell
                        && foretold_count == 0)
                {
                    return;
                }
                if let Some(cost) = set_cost {
                    override_cost = Some((**cost).clone());
                }
                if *less {
                    net_delta -= i64::from(*delta);
                } else {
                    net_delta += i64::from(*delta);
                }
                if *any_players_turn {
                    allow_any_turn = true;
                }
            }
        };
        for permanent in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = permanent.controller else {
                continue;
            };
            for rule in permanent.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::CostModifier {
                    modifier,
                    ..
                } = rule
                {
                    apply_mod(modifier, ctrl);
                }
            }
        }
        for (seat, rule) in &current.emblem_rules {
            if let crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier, ..
            } = rule
            {
                apply_mod(modifier, *seat);
            }
        }
        for active in &self.temporary_rules {
            if let Some(crate::characteristics::StaticContinuousAbility::CostModifier {
                modifier,
                ..
            }) = self.active_temporary_static(active, current)
            {
                apply_mod(modifier, active.controller);
            }
        }
        (net_delta, allow_any_turn, override_cost)
    }

    pub(crate) fn exile_from_hand(
        &self,
        action: ExileHandAction,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        payment: Option<&ManaPayment>,
        turn: &TurnScheduler,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        let revision = self.next_revision(expected)?;
        self.ensure_resolution_or_idle()?;
        let current = self.evaluated_characteristics()?;
        let card = current.get(source).ok_or(EffectError::UnknownObject)?;
        let is_library_top = card.zone == ObjectZone::Library(actor)
            && self.window.cards().library(actor).first() == Some(&source);
        let plot_from_library_top = matches!(action, ExileHandAction::Plot)
            && is_library_top
            && current.objects.values().any(|perm| {
                perm.zone == ObjectZone::Battlefield
                    && perm.controller == Some(actor)
                    && perm.active_battlefield_rules().any(|rule| {
                        let crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                crate::characteristics::CastPermissionRule::ZoneCastExt(spec),
                            ..
                        } = rule
                        else {
                            return false;
                        };
                        spec.plot_from_zone
                            && spec
                                .zones
                                .contains(&crate::characteristics::CastPermissionZone::LibraryTop)
                            && self.zone_cast_max_mv_ok(
                                spec.max_mv.as_deref(),
                                Some(card),
                                actor,
                                perm.object,
                                &current,
                            )
                            && self.matches_object_filter(
                                *spec.filter,
                                card,
                                actor,
                                Some(perm.object),
                                &std::collections::BTreeSet::new(),
                                &current,
                            )
                    })
            });
        if card.zone != ObjectZone::Hand(actor) && !plot_from_library_top {
            return Err(EffectError::NotOwnHand);
        }
        let mut time = 0;
        let mut grant_suspend_on_exile = false;
        let free_suspend_cost = ManaCost::free();
        let mut foretell_cost = ManaCost::generic(2.into());
        let mut plot_cost_adjusted;
        let mut suspend_x_cost;
        let mut granted_foretell_discount: Option<u8> = None;
        let price = match action {
            ExileHandAction::Plot => {
                validate_main_phase(&self.window, Some(turn), actor)?;
                let granted_plot = !card.has_type(CardType::Land)
                    && current.objects.values().any(|perm| {
                        perm.zone == ObjectZone::Battlefield
                            && perm.controller == Some(actor)
                            && perm.active_battlefield_rules().any(|rule| {
                                let crate::characteristics::StaticContinuousAbility::CastPermission {
                                    permission:
                                        crate::characteristics::CastPermissionRule::ZoneCastExt(
                                            spec,
                                        ),
                                    ..
                                } = rule
                                else {
                                    return false;
                                };
                                let zone_ok = (plot_from_library_top
                                    && spec.zones.contains(
                                        &crate::characteristics::CastPermissionZone::LibraryTop,
                                    ))
                                    || (card.zone == ObjectZone::Hand(actor)
                                        && spec.zones.contains(
                                            &crate::characteristics::CastPermissionZone::Hand,
                                        ));
                                spec.grant_plot_equal_to_mana_cost
                                    && zone_ok
                                    && self.zone_cast_max_mv_ok(
                                        spec.max_mv.as_deref(),
                                        Some(card),
                                        actor,
                                        perm.object,
                                        &current,
                                    )
                                    && self.matches_object_filter(
                                        *spec.filter,
                                        card,
                                        actor,
                                        Some(perm.object),
                                        &std::collections::BTreeSet::new(),
                                        &current,
                                    )
                            })
                    });
                let base = if let Some(printed) = card.printed_text.plot.as_ref() {
                    printed
                } else if granted_plot {
                    self.copiable_program(card.object)
                        .and_then(|p| p.printed_mana_cost())
                        .ok_or(EffectError::InvalidCastResource)?
                } else {
                    return Err(EffectError::InvalidCastResource);
                };
                let (delta, _, _) = self.keyword_special_action_cost_modifier(
                    &current,
                    actor,
                    crate::characteristics::CastKeywordCostKind::Plot,
                );
                if delta != 0 {
                    plot_cost_adjusted = base.clone();
                    let adjusted = plot_cost_adjusted.generic.plus(&delta.into());
                    plot_cost_adjusted.generic = if adjusted.is_positive() {
                        adjusted
                    } else {
                        0.into()
                    };
                    &plot_cost_adjusted
                } else {
                    base
                }
            }
            ExileHandAction::Foretell => {
                let (delta, allow_any_turn, override_cost) = self
                    .keyword_special_action_cost_modifier(
                        &current,
                        actor,
                        crate::characteristics::CastKeywordCostKind::Foretell,
                    );
                if allow_any_turn {
                    self.window.validate_action_actor(actor)?;
                } else {
                    crate::actions::validate_land_timing(&self.window, Some(turn), actor, true)?;
                }
                let printed_foretell = !card.abilities.cast_abilities_removed
                    && matches!(
                        card.printed_text.exile_action,
                        Some(ExileAction::Foretell { .. })
                    );
                if !printed_foretell {
                    let discount = card.keywords.iter().find_map(|kw| match kw {
                        KeywordAbility::ForetellReduced { generic_discount } => {
                            Some(*generic_discount)
                        }
                        _ => None,
                    });
                    let Some(discount) = discount else {
                        return Err(EffectError::InvalidCastResource);
                    };
                    granted_foretell_discount = Some(discount);
                }
                if let Some(cost) = override_cost {
                    foretell_cost = cost;
                }
                if delta != 0 {
                    let adjusted = foretell_cost.generic.plus(&delta.into());
                    foretell_cost.generic = if adjusted.is_positive() {
                        adjusted
                    } else {
                        0.into()
                    };
                }
                &foretell_cost
            }
            ExileHandAction::Suspend => {
                self.check_split_second(&current)?;
                self.validate_legendary_spell_cast(source, actor, &current)?;
                let active_plane_ids: Vec<ObjectId> = self
                    .planechase
                    .as_ref()
                    .map(|pc| pc.active_planes().iter().map(|p| p.object_id).collect())
                    .unwrap_or_default();
                let granted_free_suspend = current.objects.values().any(|perm| {
                    let is_active_plane = perm.zone == ObjectZone::Command
                        && active_plane_ids.contains(&perm.object);
                    let controller_ok = if is_active_plane {
                        self.window.active_player() == actor
                    } else {
                        perm.zone == ObjectZone::Battlefield && perm.controller == Some(actor)
                    };
                    if !controller_ok {
                        return false;
                    }
                    let check_rule = |rule: &crate::characteristics::StaticContinuousAbility| {
                        let crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                crate::characteristics::CastPermissionRule::SuspendFromHandAtManaValue {
                                    filter,
                                },
                            ..
                        } = rule
                        else {
                            return false;
                        };
                        self.matches_object_filter(
                            **filter,
                            card,
                            actor,
                            Some(perm.object),
                            &std::collections::BTreeSet::new(),
                            &current,
                        )
                    };
                    if is_active_plane {
                        perm.has_active_plane_rule(check_rule)
                    } else {
                        perm.active_battlefield_rules().any(check_rule)
                    }
                });
                let use_granted_free = granted_free_suspend
                    && (!matches!(
                        card.printed_text.exile_action,
                        Some(ExileAction::Suspend { .. } | ExileAction::SuspendX { .. })
                    ) || payment.is_none());
                if use_granted_free {
                    // Sorcery-speed special action (e.g. Talon Gates: "Any time you could cast a
                    // sorcery, you may exile a nonland card from your hand with X time counters on
                    // it, where X is its mana value. If the exiled card doesn't have suspend, it
                    // gains suspend.")
                    validate_main_phase(&self.window, Some(turn), actor)?;
                    let mv = card.defined.mana_value.to_usize().unwrap_or(0);
                    time = u16::try_from(mv).map_err(|_| EffectError::InvalidCastResource)?;
                    grant_suspend_on_exile = true;
                    &free_suspend_cost
                } else {
                    if !self.card_has_cast_flash_permission(&current, card, actor) {
                        validate_main_phase(&self.window, Some(turn), actor)?;
                    } else {
                        self.window.validate_action_actor(actor)?;
                    }
                    match &card.printed_text.exile_action {
                        Some(ExileAction::Suspend { counters, price }) => {
                            time = *counters;
                            price
                        }
                        Some(ExileAction::SuspendX {
                            price,
                            x_symbols,
                            x_non_zero,
                        }) => {
                            let base_mv = price.total().to_usize().unwrap_or(0);
                            let x_syms = usize::from(*x_symbols);
                            let x_nonzero = *x_non_zero
                                || self
                                    .window
                                    .cards()
                                    .get(source)
                                    .and_then(|obj| obj.card_id())
                                    .and_then(|cid| self.programs.get(&cid))
                                    .and_then(|prog| prog.cast_timing.as_ref())
                                    .is_some_and(|r| {
                                        matches!(r, crate::program::CastTimingRestriction::XNonZero)
                                            || matches!(
                                                r,
                                                crate::program::CastTimingRestriction::All(items)
                                                    if items.iter().any(|it| matches!(it, crate::program::CastTimingRestriction::XNonZero))
                                            )
                                    });
                            let x_val: usize = if let Some(pay) = payment {
                                let total_paid: usize =
                                    pay.spend.iter().filter_map(|s| s.amount.to_usize()).sum();
                                if total_paid < base_mv
                                    || !(total_paid - base_mv).is_multiple_of(x_syms)
                                {
                                    return Err(EffectError::InvalidCastResource);
                                }
                                (total_paid - base_mv) / x_syms
                            } else if x_nonzero {
                                1
                            } else {
                                0
                            };
                            if x_nonzero && x_val == 0 {
                                return Err(EffectError::InvalidCastResource);
                            }
                            time = u16::try_from(x_val)
                                .map_err(|_| EffectError::InvalidCastResource)?;
                            suspend_x_cost = price.clone();
                            let extra_gen = i64::try_from(x_val * x_syms)
                                .map_err(|_| EffectError::InvalidCastResource)?;
                            suspend_x_cost.generic = suspend_x_cost.generic.plus(&extra_gen.into());
                            &suspend_x_cost
                        }
                        _ => return Err(EffectError::InvalidCastResource),
                    }
                }
            }
        };
        let (spend, restricted_spend) = if matches!(action, ExileHandAction::Foretell) {
            self.prepare_special_action_mana_payment(
                price,
                payment,
                actor,
                crate::mana::ManaSpecialAction::Foretell,
            )?
        } else {
            (
                self.prepare_mana_payment(price, payment, actor)?,
                Vec::new(),
            )
        };
        let previous = self.rules_snapshot(Some(turn))?;
        let (window, moved) = if plot_from_library_top {
            self.window
                .exile_library_top_special_action(actor, source)?
        } else {
            self.window.exile_hand_special_action(actor, source)?
        };
        let mut next = Self {
            revision,
            window,
            ..self.clone()
        };
        let payment = ManaPayment {
            from_lots: payment.map_or_else(Default::default, |p| p.from_lots.clone()),
            spend,
        };
        next.spend_mana_lots(
            actor,
            &payment.spend,
            &restricted_spend,
            Some(&payment.from_lots),
        )?;
        next.debit_restricted_mana(actor, &restricted_spend)?;
        next.debit_mana(actor, &payment.spend);
        use crate::occurrence::{EventCause, ZoneReason};
        let (cause, reason) = match action {
            ExileHandAction::Plot => {
                next.plotted
                    .insert(moved.after.id(), turn.position().number);
                (
                    EventCause::Plot {
                        actor,
                        source,
                        payment,
                    },
                    ZoneReason::Plot,
                )
            }
            ExileHandAction::Foretell => {
                next.characteristics
                    .foretold
                    .insert(moved.after.id(), turn.position().number);
                let count = next
                    .characteristics
                    .foretold_this_turn
                    .entry(actor)
                    .or_insert(0);
                *count = count.saturating_add(1);
                if let Some(discount) = granted_foretell_discount {
                    next.characteristics
                        .foretold_granted_discount
                        .insert(moved.after.id(), discount);
                }
                (
                    EventCause::Foretell {
                        actor,
                        source,
                        payment,
                    },
                    ZoneReason::Foretell,
                )
            }
            ExileHandAction::Suspend => {
                next.set_time_counters(moved.after.id(), i64::from(time).into());
                if grant_suspend_on_exile
                    && !matches!(
                        card.printed_text.exile_action,
                        Some(ExileAction::Suspend { .. } | ExileAction::SuspendX { .. })
                    )
                {
                    next.characteristics
                        .granted_suspend
                        .insert(moved.after.id());
                }
                (
                    EventCause::Suspend {
                        actor,
                        source,
                        payment,
                    },
                    ZoneReason::Suspend,
                )
            }
        };
        let mut append = RulesJournal::default();
        next.emit_from(
            cause,
            &previous,
            Some(turn),
            &mut append,
            |old, new, controllers| {
                Ok(vec![zone_occurrence_at(
                    old,
                    new,
                    &moved,
                    reason,
                    controllers,
                )?])
            },
        )?;
        Ok(RulesTransition::new(next, (), append))
    }

    /// Execute a CR 116.2 special action to discard a card with
    /// `StaticModifierRule::DiscardFromHandAnyTimeAsInstant` from the actor's hand whenever
    /// they have priority (e.g. Circling Vultures). Does not use the stack.
    pub(crate) fn discard_from_hand_special_action(
        &self,
        expected: u64,
        actor: SeatId,
        source: ObjectId,
        turn: &TurnScheduler,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_work.is_some() {
            return Err(EffectError::WrongPhase);
        }
        let evaluated = self.evaluated_characteristics()?;
        let card = evaluated
            .get(source)
            .filter(|c| c.zone == ObjectZone::Hand(actor))
            .ok_or(EffectError::InvalidCastResource)?;
        let has_rule = card
            .printed_text
            .continuous
            .iter()
            .chain(&card.printed_text.additional_battlefield_abilities)
            .any(|ab| {
                matches!(
                    ab,
                    crate::characteristics::StaticContinuousAbility::Modifier {
                        rule: crate::characteristics::StaticModifierRule::DiscardFromHandAnyTimeAsInstant,
                        ..
                    }
                )
            });
        if !has_rule {
            return Err(EffectError::InvalidCastResource);
        }
        let previous = self.rules_snapshot(Some(turn))?;
        let cause = crate::occurrence::EventCause::DiscardSpecialAction { actor, source };
        let mut batch =
            self.begin_zone_replacements(super::zone_replacement::AuthorizedZoneBatch {
                cause: cause.clone(),
                action: crate::program::ZoneActionKind::DiscardCost,
                intents: vec![super::zone_replacement::ZoneMoveIntent {
                    before: source,
                    reason: crate::occurrence::ZoneReason::Discard { player: actor },
                }],
            })?;
        batch.progress(revision)?;
        let dest = match batch.destination(source)? {
            crate::program::PublicZoneDestination::Graveyard => ObjectDestination::Graveyard,
            crate::program::PublicZoneDestination::Exile => ObjectDestination::Exile,
            crate::program::PublicZoneDestination::Hand => ObjectDestination::Hand,
            crate::program::PublicZoneDestination::Command => ObjectDestination::Command,
            crate::program::PublicZoneDestination::Library => ObjectDestination::LibraryBottom,
            crate::program::PublicZoneDestination::Battlefield => {
                ObjectDestination::Battlefield { controller: actor }
            }
        };
        let (window, moved) = self
            .window
            .discard_hand_special_action(actor, source, dest)?;
        let mut next = Self {
            revision,
            window,
            ..self.clone()
        };
        if moved.after.zone() == ObjectZone::Battlefield
            && moved.before.zone() != ObjectZone::Battlefield
        {
            next.characteristics
                .register_battlefield_entry(moved.after.id())?;
        }
        let mut append = RulesJournal::default();
        next.emit_from(
            cause,
            &previous,
            Some(turn),
            &mut append,
            |old, new, controllers| {
                Ok(vec![occurrence_flow::madness_replaced(
                    zone_occurrence_at(
                        old,
                        new,
                        &moved,
                        crate::occurrence::ZoneReason::Discard { player: actor },
                        controllers,
                    )?,
                    batch.used_madness(source),
                )])
            },
        )?;
        Ok(RulesTransition::new(next, (), append))
    }

    /// CR 103.2b / 702.139a / 727.5: Reveal a companion card from outside the game / command zone
    /// if the actor's starting deck (library + hand + commanders, excluding Karn-exempted exiled or
    /// battlefield permanents under CR 727.5) satisfies its companion constraint.
    pub(crate) fn reveal_companion(
        &self,
        expected: u64,
        actor: SeatId,
        card: ObjectId,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        let revision = self.next_revision(expected)?;
        self.ensure_resolution_or_idle()?;
        let obj = self
            .window
            .cards()
            .get(card)
            .ok_or(EffectError::UnknownObject)?;
        if obj.owner() != actor
            || !(obj.zone() == ObjectZone::Command
                || matches!(obj.zone(), ObjectZone::OutsideTheGame(owner) if owner == actor))
        {
            return Err(EffectError::InvalidCastResource);
        }
        let prog = self
            .copiable_program(card)
            .ok_or(EffectError::InvalidCastResource)?;
        let constraint = prog
            .continuous
            .iter()
            .chain(&prog.additional_battlefield_abilities)
            .find_map(|ab| match ab {
                crate::characteristics::StaticContinuousAbility::Companion {
                    constraint, ..
                } => Some(constraint),
                _ => None,
            })
            .ok_or(EffectError::InvalidCastResource)?;

        let evaluated = self.evaluated_characteristics()?;
        // Build actor's starting deck summary: cards in Library(actor), Hand(actor), and
        // designated commanders in Command (never counting the companion itself or cards exempted
        // in Exile / Battlefield after a CR 727.5 Karn Liberated restart).
        let mut deck: Vec<crate::characteristics::CompanionDeckCard> = Vec::new();
        for o in self.window.cards().physical_objects() {
            if o.id() == card || o.owner() != actor {
                continue;
            }
            let is_commander = evaluated
                .get(o.id())
                .is_some_and(|v| v.commander_owner == Some(actor));
            let in_starting_deck = o.zone() == ObjectZone::Library(actor)
                || o.zone() == ObjectZone::Hand(actor)
                || (o.zone() == ObjectZone::Command && is_commander);
            if !in_starting_deck {
                continue;
            }
            let Some(p) = self.copiable_program(o.id()) else {
                continue;
            };
            let has_basic_land_mana = p.land_subtypes.iter().any(|lt| {
                matches!(
                    lt,
                    crate::land::LandType::Plains
                        | crate::land::LandType::Island
                        | crate::land::LandType::Swamp
                        | crate::land::LandType::Mountain
                        | crate::land::LandType::Forest
                )
            });
            let has_activated_ability = !p.activated.is_empty()
                || !p.mana.is_empty()
                || !p.face_up_abilities.is_empty()
                || has_basic_land_mana;
            let mana_value = p
                .printed_mana_cost()
                .map(|c| c.total().to_usize().unwrap_or(0) as u16)
                .unwrap_or(0);
            let max_duplicate_mana_symbol = p
                .printed_mana_cost()
                .map(|c| {
                    c.required
                        .values()
                        .map(|n| n.to_usize().unwrap_or(0).min(usize::from(u8::MAX)) as u8)
                        .max()
                        .unwrap_or(0)
                })
                .unwrap_or(0);
            deck.push(crate::characteristics::CompanionDeckCard {
                name: p
                    .names
                    .iter()
                    .next()
                    .map(ToString::to_string)
                    .unwrap_or_default(),
                mana_value,
                card_types: p.card_types.clone(),
                creature_types: p.creature_subtypes.clone(),
                has_activated_ability,
                max_duplicate_mana_symbol,
                has_non_common_expansion_symbol: false,
            });
        }
        if !constraint.satisfies_starting_deck(&deck, 0) {
            return Err(EffectError::InvalidCastResource);
        }
        let mut next = Self {
            revision,
            ..self.clone()
        };
        next.revealed_companions.insert(actor, card);
        Ok(RulesTransition::new(next, (), RulesJournal::default()))
    }

    /// CR 116.2g / 702.139a / 702.139d / 903.11a: Pay `{3}` at sorcery speed once per game to
    /// put a revealed companion from outside the game / command zone into its owner's hand.
    pub(crate) fn companion_put_into_hand(
        &self,
        expected: u64,
        actor: SeatId,
        card: ObjectId,
        payment: Option<&ManaPayment>,
        turn: &TurnScheduler,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        let revision = self.next_revision(expected)?;
        self.ensure_resolution_or_idle()?;
        validate_main_phase(&self.window, Some(turn), actor)?;
        if self.used_companion_action.contains(&actor) {
            return Err(EffectError::InvalidCastResource);
        }
        let evaluated = self.evaluated_characteristics()?;
        let comp = evaluated.get(card).ok_or(EffectError::UnknownObject)?;
        if comp.owner != actor
            || !(comp.zone == ObjectZone::Command
                || matches!(comp.zone, ObjectZone::OutsideTheGame(owner) if owner == actor))
        {
            return Err(EffectError::InvalidCastResource);
        }
        if let Some(&revealed) = self.revealed_companions.get(&actor)
            && revealed != card
        {
            return Err(EffectError::InvalidCastResource);
        }
        let has_companion = comp
            .printed_text
            .continuous
            .iter()
            .chain(&comp.printed_text.additional_battlefield_abilities)
            .any(|ab| {
                matches!(
                    ab,
                    crate::characteristics::StaticContinuousAbility::Companion { .. }
                )
            });
        if !has_companion {
            return Err(EffectError::InvalidCastResource);
        }

        // CR 903.11a & CR 108.2: In Commander, a companion cannot be brought into the game if
        // its owner currently owns any object in the game with the same current evaluated name
        // (respecting Layer 1a copy renames under CR 707.2).
        let is_commander_game = self.commander_format
            || evaluated
                .objects
                .values()
                .any(|v| v.commander_owner.is_some());
        if is_commander_game {
            let companion_names = &comp.current_names;
            let has_name_collision = evaluated.objects.values().any(|other| {
                if other.object == card || other.owner != actor {
                    return false;
                }
                if matches!(other.zone, ObjectZone::OutsideTheGame(_)) {
                    return false;
                }
                if other.zone == ObjectZone::Command && other.commander_owner != Some(actor) {
                    return false;
                }
                companion_names
                    .iter()
                    .any(|n| self.name_rules.has_name(&other.current_names, n))
            });
            if has_name_collision {
                return Err(EffectError::InvalidCastResource);
            }
        }

        let price = ManaCost::generic(3.into());
        let spend = self.prepare_mana_payment(&price, payment, actor)?;
        let previous = self.rules_snapshot(Some(turn))?;
        let (window, moved) = self.window.companion_to_hand_special_action(actor, card)?;
        let mut next = Self {
            revision,
            window,
            ..self.clone()
        };
        let payment = ManaPayment {
            from_lots: payment.map_or_else(Default::default, |p| p.from_lots.clone()),
            spend,
        };
        next.spend_mana_lots(actor, &payment.spend, &[], Some(&payment.from_lots))?;
        next.debit_mana(actor, &payment.spend);
        next.used_companion_action.insert(actor);
        let mut append = RulesJournal::default();
        next.emit_from(
            crate::occurrence::EventCause::CompanionToHand {
                actor,
                source: card,
                payment,
            },
            &previous,
            Some(turn),
            &mut append,
            |old, new, controllers| {
                Ok(vec![zone_occurrence_at(
                    old,
                    new,
                    &moved,
                    crate::occurrence::ZoneReason::Companion,
                    controllers,
                )?])
            },
        )?;
        Ok(RulesTransition::new(next, (), append))
    }
}
