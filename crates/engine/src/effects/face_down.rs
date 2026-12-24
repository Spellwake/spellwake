//! CR 702.37/702.168 face-down casting and the turn-face-up special action.
use super::*;
use crate::face_down::{FaceDownKind, FaceUpAbility};
impl EffectWindow {
    /// If `object` is a face-down permanent on the battlefield with a pending
    /// [`crate::face_down::TurnFaceUpBeforeEvents`] replacement matching `event`, turn it face up
    /// immediately before the event occurs (e.g. Illusionary Mask) and emit
    /// [`RulesOccurrence::TurnedFaceUpByEffect`].
    pub(crate) fn turn_face_up_if_pending_before_event(
        &mut self,
        object: ObjectId,
        event: crate::face_down::TurnFaceUpBeforeEventKind,
        cause: crate::occurrence::EventCause,
        append: &mut RulesJournal,
    ) -> Result<bool, EffectError> {
        let Some(&flags) = self.characteristics.turn_face_up_before_events.get(&object) else {
            return Ok(false);
        };
        if !flags.matches(event) {
            return Ok(false);
        }
        let Some(card) = self.window.cards().get(object).cloned() else {
            self.characteristics
                .turn_face_up_before_events
                .remove(&object);
            return Ok(false);
        };
        if card.zone() != ObjectZone::Battlefield || card.face_down().is_none() {
            self.characteristics
                .turn_face_up_before_events
                .remove(&object);
            return Ok(false);
        }
        let underlying = self
            .printed_face(&card)
            .ok_or(EffectError::InconsistentProgram)?;
        if underlying.has_type(CardType::Instant) || underlying.has_type(CardType::Sorcery) {
            return Ok(false);
        }
        let before = self.rules_snapshot(None)?;
        self.characteristics
            .turn_face_up_before_events
            .remove(&object);
        self.window.set_orientation(object, None)?;
        self.emit_from(cause, &before, None, append, |old, new, _| {
            Ok(vec![
                crate::occurrence::RulesOccurrence::TurnedFaceUpByEffect {
                    before: Box::new(
                        old.appearance(object)
                            .ok_or(EffectError::InconsistentProgram)?,
                    ),
                    after: Box::new(
                        new.appearance(object)
                            .ok_or(EffectError::InconsistentProgram)?,
                    ),
                },
            ])
        })?;
        Ok(true)
    }

    /// CR 702.106a: Place a Conspiracy card with Hidden Agenda face down in the command zone
    /// and record its secretly chosen card name. While face down, its abilities do not function
    /// and the secret name is withheld from `named_cards` until turned face up (CR 702.106b).
    ///
    /// # Errors
    /// Returns an error if `object` is not in the command zone or lacks a hidden-agenda ability.
    pub fn configure_hidden_agenda(
        &mut self,
        object: ObjectId,
        chosen_name: impl Into<String>,
    ) -> Result<(), EffectError> {
        let card = self
            .window
            .cards()
            .get(object)
            .ok_or(EffectError::UnknownObject)?;
        if card.zone() != ObjectZone::Command {
            return Err(EffectError::NotAbilitySource);
        }
        let has_hidden_agenda = card
            .card_id()
            .and_then(|cid| self.programs.get(&cid))
            .is_some_and(|prog| {
                prog.continuous
                    .as_deref()
                    .into_iter()
                    .chain(&prog.additional_battlefield_abilities)
                    .any(|rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticContinuousAbility::CommandZoneActive {
                                agenda,
                                ..
                            } if agenda.hidden
                        )
                    })
            });
        if !has_hidden_agenda {
            return Err(EffectError::UnknownActivatedAbility);
        }
        self.window
            .set_orientation(object, Some(FaceDownKind::HiddenAgenda))?;
        self.characteristics
            .hidden_agenda_names
            .insert(object, chosen_name.into());
        Ok(())
    }

    /// Place a Conspiracy with Double Agenda face down in the command zone and secretly note
    /// two distinct card names (CR 702.105b).
    ///
    /// # Errors
    /// Returns an error if `object` is not a Double Agenda conspiracy in the command zone or if
    /// the two chosen card names are identical (case-insensitive).
    pub fn setup_double_agenda(
        &mut self,
        object: ObjectId,
        first_name: impl Into<String>,
        second_name: impl Into<String>,
    ) -> Result<(), EffectError> {
        let first = first_name.into();
        let second = second_name.into();
        if first.trim().is_empty()
            || second.trim().is_empty()
            || first.trim().eq_ignore_ascii_case(second.trim())
        {
            return Err(EffectError::InconsistentProgram);
        }
        let card = self
            .window
            .cards()
            .get(object)
            .ok_or(EffectError::UnknownObject)?;
        if card.zone() != ObjectZone::Command {
            return Err(EffectError::NotAbilitySource);
        }
        let has_double_agenda = card
            .card_id()
            .and_then(|cid| self.programs.get(&cid))
            .is_some_and(|prog| {
                prog.continuous
                    .as_deref()
                    .into_iter()
                    .chain(&prog.additional_battlefield_abilities)
                    .any(|rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticContinuousAbility::CommandZoneActive {
                                agenda,
                                ..
                            } if agenda.hidden && agenda.named_slots >= 2
                        )
                    })
            });
        if !has_double_agenda {
            return Err(EffectError::UnknownActivatedAbility);
        }
        self.window
            .set_orientation(object, Some(FaceDownKind::HiddenAgenda))?;
        self.characteristics
            .hidden_agenda_names
            .insert(object, first);
        self.characteristics
            .hidden_agenda_second_names
            .insert(object, second);
        Ok(())
    }

    /// Borrow the game's draft-phase and pre-game note store.
    #[must_use]
    pub fn draft_notes(&self) -> &crate::draft_notes::DraftNoteStore {
        &self.characteristics.draft_notes
    }

    /// Mutably borrow the game's draft-phase and pre-game note store.
    pub fn draft_notes_mut(&mut self) -> &mut crate::draft_notes::DraftNoteStore {
        &mut self.characteristics.draft_notes
    }

    /// Opt this game into CR 407 ante rules.
    pub fn set_playing_for_ante(&mut self, enabled: bool) {
        self.playing_for_ante = enabled;
    }

    /// Whether CR 407 ante rules are enabled for this game.
    #[must_use]
    pub fn is_playing_for_ante(&self) -> bool {
        self.playing_for_ante
    }

    /// Whether Camouflage's turn-scoped random blocker-pile replacement is active.
    #[must_use]
    pub fn camouflage_blockers_active(&self) -> bool {
        self.turn_camouflage_blockers
    }

    /// Record a pre-game number choice for a Conspiracy with `PregameRule::BeforeOpeningHandNumberChoice`
    /// (e.g. Emissary's Ploy: choose 1, 2, or 3 before drawing opening hand).
    ///
    /// # Errors
    /// Returns `EffectError::InvalidChoice` if `value` is not one of the allowed choices, or
    /// `EffectError::UnknownActivatedAbility` if `object` has no such pregame rule.
    pub fn choose_pregame_number(
        &mut self,
        object: ObjectId,
        value: u8,
    ) -> Result<(), EffectError> {
        let card = self
            .window
            .cards()
            .get(object)
            .ok_or(EffectError::UnknownObject)?;
        if card.zone() != ObjectZone::Command {
            return Err(EffectError::NotAbilitySource);
        }
        let allowed = card
            .card_id()
            .and_then(|cid| self.programs.get(&cid))
            .and_then(|prog| {
                prog.continuous
                    .as_deref()
                    .into_iter()
                    .chain(&prog.additional_battlefield_abilities)
                    .find_map(|rule| match rule {
                        crate::characteristics::StaticContinuousAbility::PregameRule {
                            rule:
                                crate::characteristics::PregameRule::BeforeOpeningHandNumberChoice {
                                    choices,
                                },
                            ..
                        } => Some(choices.clone()),
                        _ => None,
                    })
            })
            .ok_or(EffectError::UnknownActivatedAbility)?;
        if !allowed.contains(&value) {
            return Err(EffectError::InconsistentProgram);
        }
        self.characteristics
            .entry_chosen_numbers
            .insert(object, u32::from(value));
        Ok(())
    }

    /// Net minimum deck size delta for `seat` from face-up Conspiracies in the command zone
    /// (e.g. Advantageous Proclamation: -5).
    #[must_use]
    pub fn minimum_deck_size_delta(&self, seat: SeatId) -> i16 {
        let mut total: i16 = 0;
        for card in self.window.cards().iter() {
            if card.zone() != ObjectZone::Command || card.face_down().is_some() {
                continue;
            }
            let Some(prog) = card.card_id().and_then(|cid| self.programs.get(&cid)) else {
                continue;
            };
            for ab in prog
                .continuous
                .as_deref()
                .into_iter()
                .chain(&prog.additional_battlefield_abilities)
            {
                if let crate::characteristics::StaticContinuousAbility::PregameRule {
                    rule:
                        crate::characteristics::PregameRule::MinimumDeckSizeDelta { player, delta },
                    ..
                } = ab
                {
                    let applies = match player {
                        crate::program::PlayerRelation::Controller => card.owner() == seat,
                        crate::program::PlayerRelation::Opponent => self
                            .opponents_of(card.owner())
                            .is_ok_and(|opps| opps.contains(&seat)),
                        crate::program::PlayerRelation::OtherPlayer => card.owner() != seat,
                        crate::program::PlayerRelation::AnyParticipant => true,
                    };
                    if applies {
                        total = total.saturating_add(*delta);
                    }
                }
            }
        }
        total
    }

    /// Starting hand size override for `seat` from face-up Conspiracies in the command zone
    /// (e.g. Sovereign's Realm: 5).
    #[must_use]
    pub fn starting_hand_size_override(&self, seat: SeatId) -> Option<u8> {
        let mut override_size: Option<u8> = None;
        for card in self.window.cards().iter() {
            if card.zone() != ObjectZone::Command
                || card.face_down().is_some()
                || card.owner() != seat
            {
                continue;
            }
            let Some(prog) = card.card_id().and_then(|cid| self.programs.get(&cid)) else {
                continue;
            };
            for ab in prog
                .continuous
                .as_deref()
                .into_iter()
                .chain(&prog.additional_battlefield_abilities)
            {
                if let crate::characteristics::StaticContinuousAbility::PregameRule {
                    rule:
                        crate::characteristics::PregameRule::StartingDeckRestriction {
                            starting_hand_size: Some(sz),
                            ..
                        },
                    ..
                } = ab
                {
                    override_size = Some(override_size.map_or(*sz, |prev| prev.min(*sz)));
                }
            }
        }
        override_size
    }

    /// Additional opening hands granted to `seat` by face-up Conspiracies in the command zone
    /// (e.g. Backup Plan: one extra hand of 7 cards).
    #[must_use]
    pub fn additional_opening_hands(&self, seat: SeatId) -> Vec<u8> {
        let mut hands = Vec::new();
        for card in self.window.cards().iter() {
            if card.zone() != ObjectZone::Command
                || card.face_down().is_some()
                || card.owner() != seat
            {
                continue;
            }
            let Some(prog) = card.card_id().and_then(|cid| self.programs.get(&cid)) else {
                continue;
            };
            for ab in prog
                .continuous
                .as_deref()
                .into_iter()
                .chain(&prog.additional_battlefield_abilities)
            {
                if let crate::characteristics::StaticContinuousAbility::PregameRule {
                    rule: crate::characteristics::PregameRule::AdditionalOpeningHand { cards, .. },
                    ..
                } = ab
                {
                    hands.push(*cards);
                }
            }
        }
        hands
    }

    /// Seats owning a face-up `Power Play` (or equivalent `YouAreStartingPlayer`) Conspiracy in the command zone.
    #[must_use]
    pub fn starting_player_conspiracy_seats(&self) -> Vec<SeatId> {
        let mut seats = Vec::new();
        for card in self.window.cards().iter() {
            if card.zone() != ObjectZone::Command || card.face_down().is_some() {
                continue;
            }
            let Some(prog) = card.card_id().and_then(|cid| self.programs.get(&cid)) else {
                continue;
            };
            let has_rule = prog
                .continuous
                .as_deref()
                .into_iter()
                .chain(&prog.additional_battlefield_abilities)
                .any(|ab| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::PregameRule {
                            rule: crate::characteristics::PregameRule::YouAreStartingPlayer,
                            ..
                        } | crate::characteristics::StaticContinuousAbility::Modifier {
                            rule: crate::characteristics::StaticModifierRule::YouAreStartingPlayer,
                            ..
                        }
                    )
                });
            if has_rule && !seats.contains(&card.owner()) {
                seats.push(card.owner());
            }
        }
        seats
    }

    /// Privileged view of the prospective face-up characteristics, including layers and copied text.
    /// Public callers must authorize looking at the underlying card separately.
    ///
    /// # Errors
    /// Returns an error if the prospective characteristics cannot be evaluated.
    pub fn face_up_preview(
        &self,
        object: ObjectId,
    ) -> Result<Option<ObjectCharacteristics>, EffectError> {
        let Some(card) = self.window.cards().get(object) else {
            return Ok(None);
        };
        if card.face_down().is_none() {
            return Ok(None);
        }
        let mut next = self.clone();
        next.window.set_orientation(object, None)?;
        Ok(next.evaluated_characteristics()?.get(object).cloned())
    }
    /// Base price before choosing X, using the same board as the turn-face-up action.
    /// Callers must first authorize the controller's private face-up preview.
    pub fn face_up_mana_cost(
        &self,
        evaluated: &EvaluatedCharacteristics,
        actor: SeatId,
        object: ObjectId,
        rule: &FaceUpAbility,
    ) -> ManaCost {
        let morph_delta = if rule.kind() == FaceDownKind::Morph {
            self.keyword_special_action_cost_modifier(
                evaluated,
                actor,
                crate::characteristics::CastKeywordCostKind::Morph,
            )
            .0
        } else {
            0
        };
        let mut adjusted_price = rule.cost().clone();
        if morph_delta != 0 {
            let next_generic = adjusted_price.generic.plus(&morph_delta.into());
            adjusted_price.generic = if next_generic.is_positive() {
                next_generic
            } else {
                0.into()
            };
        }
        if let Some(reduction_expr) = rule.cost_reduction() {
            let ctx = crate::characteristics::WorldEvalCtx {
                active_player: self.window.active_player(),
                step: self.current_step,
                participants: self.window.participants(),
                life: Some(&self.life),
                combat: self.combat.as_ref(),
                cards: self.window.cards(),
                programs: &self.programs,
                state: &self.characteristics,
                objects: &evaluated.objects,
                source: object,
                controller: actor,
                name_rules: &self.name_rules,
                trigger_subject: None,
                related_player: None,
                defending_player: None,
                mana: Some(&self.mana),
            };
            let discount =
                crate::characteristics::eval_world_value_expr(&ctx, reduction_expr).max(0.into());
            adjusted_price.generic = adjusted_price.generic.minus(&discount).max(0.into());
        }
        adjusted_price
    }

    /// Resolve a sacrifice or exile count on the board used to announce the cost.
    /// A missing count with no expression requires a separate choice of X.
    pub fn activation_object_count(
        &self,
        actor: SeatId,
        source: ObjectId,
        cost: &crate::activated::ExtraActivationCost,
    ) -> Option<usize> {
        use crate::activated::ExtraActivationCost;
        match cost {
            ExtraActivationCost::SacrificePermanent {
                count, count_expr, ..
            }
            | ExtraActivationCost::ExileObjects {
                count, count_expr, ..
            } => {
                if let Some(expr) = count_expr {
                    self.resolve_value_expr_with_source(actor, expr, None, Some(source))
                        .ok()?
                        .max(0.into())
                        .to_usize()
                } else {
                    count.map(|n| usize::from(n.get()))
                }
            }
            _ => None,
        }
    }

    /// Mana cost of the actual creature card represented by this manifested or cloaked permanent.
    pub fn manifest_face_up_cost(&self, object: ObjectId) -> Option<&ManaCost> {
        let card = self.window.cards().get(object)?;
        if !matches!(
            card.face_down(),
            Some(FaceDownKind::Manifest | FaceDownKind::Cloak)
        ) || card.zone() != ObjectZone::Battlefield
        {
            return None;
        }
        let program = card.card_id().and_then(|id| self.programs.get(&id))?;
        if !program.has_type(CardType::Creature) {
            return None;
        }
        program.printed_mana_cost()
    }
    pub(crate) fn cast_face_down(
        &self,
        expected: u64,
        actor: SeatId,
        spell: ObjectId,
        kind: FaceDownKind,
        payment: crate::mana::CastingPayment,
        turn: Option<&TurnScheduler>,
    ) -> Result<CastTransition, EffectError> {
        self.next_revision(expected)?;
        let current = self
            .current_characteristics(spell)?
            .ok_or(EffectError::UnknownObject)?;
        if current.zone != ObjectZone::Hand(actor)
            && !self.window.cards().get(spell).is_some_and(|object| {
                self.commander_in_command(object, actor).is_some()
                    || (object.owner() == actor && self.warped_on(spell).is_some())
            })
        {
            return Err(EffectError::NotOwnHand);
        }
        if !current.abilities.face_up.iter().any(|&index| {
            current
                .printed_text
                .face_up_abilities
                .get(index)
                .is_some_and(|rule| rule.kind() == kind)
        }) {
            return Err(EffectError::NotCastableSpell);
        }
        let mut announced = self.clone();
        announced.window.set_orientation(spell, Some(kind))?;
        announced.cast_with_resources(expected, actor, spell, None, payment, turn)
    }
    #[allow(clippy::too_many_arguments)] // Complete turn-face-up special action with optional object cost selections.
    pub(crate) fn turn_face_up_with_objects(
        &self,
        expected: u64,
        actor: SeatId,
        object: ObjectId,
        ability: usize,
        payment: Option<&ManaPayment>,
        selected_objects: &[ObjectId],
        turn: Option<&TurnScheduler>,
    ) -> Result<RulesTransition<Self, ()>, EffectError> {
        let revision = self.next_revision(expected)?;
        self.ensure_resolution_or_idle()?;
        self.window.validate_action_actor(actor)?;
        let evaluated = self.evaluated_characteristics()?;
        let current = evaluated.get(object).ok_or(EffectError::UnknownObject)?;
        // CR 702.106b / CR 116.2i: Turning a face-down Conspiracy with Hidden Agenda in the
        // command zone face up is a special action with {0} cost that does not use the stack
        // and reveals its secretly chosen card name.
        if current.zone == ObjectZone::Command
            && self
                .window
                .cards()
                .get(object)
                .and_then(GameObject::face_down)
                == Some(FaceDownKind::HiddenAgenda)
        {
            if current.owner != actor {
                return Err(EffectError::NotAbilitySource);
            }
            if ability != 0 || !selected_objects.is_empty() {
                return Err(EffectError::InvalidCastResource);
            }
            let prospective = self
                .face_up_preview(object)?
                .ok_or(EffectError::NotAbilitySource)?;
            let has_hidden_agenda = prospective
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&prospective.printed_text.additional_battlefield_abilities)
                .any(|rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticContinuousAbility::CommandZoneActive {
                            agenda,
                            ..
                        } if agenda.hidden
                    )
                });
            if !has_hidden_agenda {
                return Err(EffectError::UnknownActivatedAbility);
            }
            let zero = ManaCost::free();
            let (spend, restricted_spend) = self.prepare_special_action_mana_payment(
                &zero,
                payment,
                actor,
                crate::mana::ManaSpecialAction::TurnFaceUp,
            )?;
            use crate::occurrence::{EventCause, RulesOccurrence};
            let cause = EventCause::TurnFaceUp {
                actor,
                source: object,
                payment: ManaPayment {
                    from_lots: payment.map_or_else(Default::default, |p| p.from_lots.clone()),
                    spend: spend.clone(),
                },
            };
            let mut next = self.clone();
            let mut append = RulesJournal::default();
            let before = next.rules_snapshot(turn)?;
            next.window = next.window.record_turn_face_up(actor, object)?;
            next.characteristics.ext.face_down_overrides.remove(&object);
            if let Some(secret_name) = next.characteristics.hidden_agenda_names.remove(&object) {
                next.characteristics.named_cards.insert(object, secret_name);
            }
            if let Some(second_name) = next
                .characteristics
                .hidden_agenda_second_names
                .remove(&object)
            {
                next.characteristics
                    .second_named_cards
                    .insert(object, second_name);
            }
            next.spend_mana_lots(
                actor,
                &spend,
                &restricted_spend,
                payment.map(|allocation| &allocation.from_lots),
            )?;
            next.debit_restricted_mana(actor, &restricted_spend)?;
            next.debit_mana(actor, &spend);
            next.revision = revision;
            next.emit_from(cause, &before, turn, &mut append, |old, new, _| {
                let prior = old
                    .appearance(object)
                    .ok_or(EffectError::InconsistentProgram)?;
                let after = new
                    .appearance(object)
                    .ok_or(EffectError::InconsistentProgram)?;
                Ok(vec![RulesOccurrence::TurnedFaceUp {
                    before: Box::new(prior),
                    after: Box::new(after),
                    ability,
                    chosen_x: None,
                }])
            })?;
            return Ok(RulesTransition::new(next, (), append));
        }
        if current.zone != ObjectZone::Battlefield || current.controller != Some(actor) {
            return Err(EffectError::NotAbilitySource);
        }
        if self.transform_or_face_up_prohibited(&evaluated, object, true) {
            return Err(EffectError::ActivationConditionNotMet);
        }
        let prospective = self
            .face_up_preview(object)?
            .ok_or(EffectError::NotAbilitySource)?;
        let rule = prospective
            .printed_text
            .face_up_abilities
            .get(ability)
            .filter(|_| prospective.abilities.face_up.contains(&ability));
        let mut adjusted_price = if ability == prospective.printed_text.face_up_abilities.len() {
            self.manifest_face_up_cost(object).cloned()
        } else {
            rule.map(|rule| self.face_up_mana_cost(&evaluated, actor, object, rule))
        }
        .ok_or(EffectError::UnknownActivatedAbility)?;
        let chosen_x = if let Some(FaceUpAbility::VariableX { x_count, .. }) = rule {
            let x_mult = usize::from((*x_count).max(1));
            if let Some(pay) = payment {
                let offered = pay
                    .spend
                    .iter()
                    .fold(RulesInteger::from(0), |acc, s| acc.plus(&s.amount));
                let required_base = adjusted_price
                    .required
                    .values()
                    .fold(adjusted_price.generic.clone(), |acc, v| acc.plus(v));
                let extra = offered.minus(&required_base);
                let extra_usize = extra.to_usize().ok_or(EffectError::InsufficientMana)?;
                if extra_usize % x_mult != 0 {
                    return Err(EffectError::InsufficientMana);
                }
                let x = extra_usize / x_mult;
                if extra_usize > 0 {
                    adjusted_price.generic = adjusted_price
                        .generic
                        .plus(&RulesInteger::from_usize(extra_usize));
                }
                Some(RulesInteger::from_usize(x))
            } else {
                Some(RulesInteger::from(0))
            }
        } else {
            None
        };
        let price = &adjusted_price;
        let turn_up_copy_rule = self
            .window
            .cards()
            .get(object)
            .and_then(|c| c.card_id())
            .and_then(|cid| self.programs.get(&cid))
            .and_then(|prog| prog.entry_copy.as_ref())
            .filter(|r| {
                matches!(
                    r,
                    crate::program::EntryCopyRule::MatchingExt(spec) if spec.on_turn_face_up
                )
            });
        let extra_costs = rule.map_or(&[][..], FaceUpAbility::extra_costs);
        let turn_up_copy = if extra_costs.is_empty() {
            if let Some(copy_rule) = turn_up_copy_rule {
                match selected_objects {
                    [] => None,
                    [donor] => {
                        if let crate::program::EntryCopyRule::MatchingExt(spec) = copy_rule
                            && let Some(donor_view) = evaluated.get(*donor)
                            && !self.matches_object_filter(
                                spec.filter,
                                donor_view,
                                actor,
                                Some(object),
                                &BTreeSet::new(),
                                &evaluated,
                            )
                        {
                            return Err(EffectError::InvalidCastResource);
                        }
                        let pool = super::entry_copy::EntryCopyPool::capture(self, &evaluated)?;
                        if !pool.domain(copy_rule, actor).contains(donor) {
                            return Err(EffectError::InvalidCastResource);
                        }
                        Some(pool.select_for_entrant(
                            copy_rule,
                            actor,
                            *donor,
                            None,
                            Some(object),
                        )?)
                    }
                    _ => return Err(EffectError::InvalidCastResource),
                }
            } else if !selected_objects.is_empty() {
                return Err(EffectError::InvalidCastResource);
            } else {
                None
            }
        } else {
            None
        };
        use crate::mana::ManaSpecialAction;
        let face_up_action = if prospective.is_creature() {
            ManaSpecialAction::TurnCreatureFaceUp
        } else {
            ManaSpecialAction::TurnFaceUp
        };
        // A manifested card can also have morph. The selected cost, even when
        // the two prices match, determines which restricted pools can contribute.
        let mut actions = vec![face_up_action];
        if rule.is_some_and(|ability| ability.kind() == FaceDownKind::Morph) {
            actions.push(ManaSpecialAction::PayMorphCost);
        } else if rule.is_none()
            && self
                .window
                .cards()
                .get(object)
                .and_then(GameObject::face_down)
                == Some(FaceDownKind::Manifest)
        {
            actions.push(ManaSpecialAction::TurnManifestedFaceUp);
        }
        let (spend, restricted_spend) =
            self.prepare_special_action_mana_payment_for(price, payment, actor, &actions)?;
        use crate::occurrence::{EventCause, RulesOccurrence};
        let cause = EventCause::TurnFaceUp {
            actor,
            source: object,
            payment: ManaPayment {
                from_lots: payment.map_or_else(Default::default, |p| p.from_lots.clone()),
                spend: spend.clone(),
            },
        };
        let mut next = self.clone();
        let mut append = RulesJournal::default();
        if !extra_costs.is_empty() {
            next.pay_face_up_extra_costs(
                self,
                actor,
                object,
                &cause,
                extra_costs,
                selected_objects,
                turn,
                &mut append,
            )?;
            if next
                .window
                .cards()
                .get(object)
                .is_none_or(|c| c.zone() != ObjectZone::Battlefield)
            {
                return Err(EffectError::InvalidCastResource);
            }
        }
        let before = next.rules_snapshot(turn)?;
        next.window = next.window.record_turn_face_up(actor, object)?;
        if let Some(copy) = turn_up_copy {
            next.characteristics
                .entry_copies
                .insert(object, copy.definition);
            if copy.until_end_of_turn {
                next.characteristics.until_eot_entry_copies.insert(object);
            }
            if copy.until_turned_face_down {
                next.characteristics
                    .until_turned_face_down_entry_copies
                    .insert(object);
            }
            if copy.extra_counters > 0 {
                let current = next.evaluated_characteristics()?;
                let add = PowerToughnessCounters {
                    plus_one: RulesInteger::from_usize(copy.extra_counters),
                    minus_one: 0.into(),
                };
                let adj = next.adjusted_pt_counters(&current, object, add, None)?;
                if adj.valid_placement() {
                    next.characteristics.place_counters(object, &adj)?;
                }
            }
        }
        next.spend_mana_lots(
            actor,
            &spend,
            &restricted_spend,
            payment.map(|allocation| &allocation.from_lots),
        )?;
        next.debit_restricted_mana(actor, &restricted_spend)?;
        next.debit_mana(actor, &spend);
        let mega = matches!(rule, Some(FaceUpAbility::Megamorph(_)));
        let nega = matches!(rule, Some(FaceUpAbility::Negamorph(_)));
        let counters = if nega {
            PowerToughnessCounters {
                plus_one: 0.into(),
                minus_one: 1.into(),
            }
        } else {
            PowerToughnessCounters {
                plus_one: 1.into(),
                minus_one: 0.into(),
            }
        };
        let counters = if mega || nega {
            let current = next.evaluated_characteristics()?;
            next.adjusted_pt_counters(&current, object, counters, None)?
        } else {
            counters
        };
        if (mega || nega) && counters.valid_placement() {
            next.characteristics.place_counters(object, &counters)?;
        }
        // CR 614.1c/e, 708.8: apply "As this creature is turned face up, put N <kind> counters on it"
        // replacement effects immediately before SBAs are checked.
        let turn_up_counters: Vec<(crate::effects::CounterKind, RulesInteger)> =
            next.window
                .cards()
                .get(object)
                .and_then(|c| c.card_id())
                .and_then(|cid| next.programs.get(&cid))
                .map(|prog| {
                    prog.entry_counter_abilities
                        .iter()
                        .filter_map(|eca| match eca {
                            crate::program::EntryCounterAbility::TurnFaceUpFixed {
                                kind,
                                amount,
                            } if amount.is_positive() => Some((*kind, amount.clone())),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
        if !turn_up_counters.is_empty() {
            let current = next.evaluated_characteristics()?;
            let mut pt_add = PowerToughnessCounters::default();
            for (kind, amount) in turn_up_counters {
                match kind {
                    crate::effects::CounterKind::PlusOne => {
                        pt_add.plus_one = pt_add.plus_one.plus(&amount);
                    }
                    crate::effects::CounterKind::MinusOne => {
                        pt_add.minus_one = pt_add.minus_one.plus(&amount);
                    }
                    other => {
                        let mult =
                            super::permanent_counters::effect_counter_multiplier(&current, object);
                        let adj = amount.times(&mult);
                        if adj.is_positive()
                            && let Some(map) =
                                next.characteristics.named_permanent_counters_mut(other)
                        {
                            let slot = map.entry(object).or_insert_with(|| 0.into());
                            *slot = slot.plus(&adj);
                        }
                    }
                }
            }
            if pt_add.plus_one.is_positive() || pt_add.minus_one.is_positive() {
                let adj = next.adjusted_pt_counters(&current, object, pt_add, None)?;
                if adj.valid_placement() {
                    next.characteristics.place_counters(object, &adj)?;
                }
            }
        }
        next.revision = revision;
        next.characteristics
            .turn_face_up_before_events
            .remove(&object);
        next.emit_from(cause, &before, turn, &mut append, |old, new, _| {
            let prior = old
                .appearance(object)
                .ok_or(EffectError::InconsistentProgram)?;
            let after = new
                .appearance(object)
                .ok_or(EffectError::InconsistentProgram)?;
            let mut records = Vec::new();
            if mega {
                records.push(RulesOccurrence::CountersPlaced {
                    object,
                    before: old.characteristics.counters(object),
                    after: new.characteristics.counters(object),
                    added: counters,
                    before_appearance: Box::new(prior.clone()),
                    after_appearance: Box::new(after.clone()),
                });
            }
            records.push(RulesOccurrence::TurnedFaceUp {
                before: Box::new(prior),
                after: Box::new(after),
                ability,
                chosen_x: chosen_x.clone(),
            });
            Ok(records)
        })?;
        Ok(RulesTransition::new(next, (), append))
    }

    #[allow(clippy::too_many_arguments)] // Atomic special-action extra-cost payment on a cloned EffectWindow.
    fn pay_face_up_extra_costs(
        &mut self,
        announced: &Self,
        actor: SeatId,
        source: ObjectId,
        cause: &crate::occurrence::EventCause,
        extra_costs: &[crate::activated::ExtraActivationCost],
        selected_objects: &[ObjectId],
        turn: Option<&TurnScheduler>,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        use crate::activated::{CostExileZone, ExtraActivationCost, ExtraLifeCost};
        use crate::object_identity::ObjectDestination;
        use crate::occurrence::{RulesOccurrence, ZoneReason};

        let mut cursor = 0usize;
        let take_unique = |cursor: &mut usize, n: usize| -> Result<Vec<ObjectId>, EffectError> {
            let end = cursor
                .checked_add(n)
                .ok_or(EffectError::InvalidCastResource)?;
            if end > selected_objects.len() {
                return Err(EffectError::InvalidCastResource);
            }
            let slice = selected_objects[*cursor..end].to_vec();
            let unique: BTreeSet<_> = slice.iter().copied().collect();
            if unique.len() != slice.len() {
                return Err(EffectError::InvalidCastResource);
            }
            *cursor = end;
            Ok(slice)
        };

        for cost in extra_costs {
            match cost {
                ExtraActivationCost::PayLife(ExtraLifeCost::Fixed(n)) => {
                    let life = RulesInteger::from(i64::from(*n));
                    if life.is_positive() {
                        // CR 116.2b / CR 702.37e: turning a face-down creature face up is a
                        // special action, not casting a spell or activating an ability.
                        self.pay_life_at_cut(actor, life, cause.clone(), turn, append)?;
                    }
                }
                ExtraActivationCost::PayLife(ExtraLifeCost::HalfRoundedUp) => {
                    let total = self
                        .life
                        .get(actor)
                        .cloned()
                        .ok_or(EffectError::InvalidCastResource)?;
                    let half = if total.is_positive() {
                        total.nonnegative_half_rounded_up()
                    } else {
                        0.into()
                    };
                    if half.is_positive() {
                        // CR 116.2b / CR 702.37e: turning a face-down creature face up is a
                        // special action, not casting a spell or activating an ability.
                        self.pay_life_at_cut(actor, half, cause.clone(), turn, append)?;
                    }
                }
                ExtraActivationCost::PayEnergy(expr) => {
                    let needed = self
                        .resolve_value_expr(actor, expr)?
                        .max(RulesInteger::from(0));
                    if needed.is_positive() {
                        let before_energy =
                            self.player_counters_of_kind(actor, CounterKind::Energy);
                        if before_energy < needed {
                            return Err(EffectError::InvalidCastResource);
                        }
                        let after_energy = before_energy.minus(&needed);
                        let snap = self.rules_snapshot(turn)?;
                        let map = self
                            .characteristics
                            .player_counters
                            .entry(CounterKind::Energy)
                            .or_default();
                        if after_energy.is_positive() {
                            map.insert(actor, after_energy.clone());
                        } else {
                            map.remove(&actor);
                        }
                        self.emit_from(cause.clone(), &snap, turn, append, |_, _, _| {
                            Ok(vec![RulesOccurrence::PlayerCounterChanged {
                                player: actor,
                                kind: CounterKind::Energy,
                                before: before_energy.clone(),
                                after: after_energy.clone(),
                            }])
                        })?;
                    }
                }
                ExtraActivationCost::Mill(count) => {
                    let needed = usize::from(count.get());
                    let library = self.window.cards().library(actor);
                    if library.len() < needed {
                        return Err(EffectError::InvalidCastResource);
                    }
                    let moves: Vec<_> = library[..needed]
                        .iter()
                        .map(|&id| (id, ObjectDestination::Graveyard))
                        .collect();
                    let snap = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.record_linked_return_moves(&moves)?;
                    self.window = window;
                    self.emit_from(cause.clone(), &snap, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| {
                                zone_occurrence_at(
                                    old,
                                    cur,
                                    m,
                                    ZoneReason::Mill { player: actor },
                                    ctrls,
                                )
                            })
                            .collect()
                    })?;
                }
                ExtraActivationCost::ExileTopLibrary {
                    count: Some(nz),
                    face_down,
                } => {
                    let needed = usize::from(nz.get());
                    let library = self.window.cards().library(actor);
                    if library.len() < needed {
                        return Err(EffectError::InvalidCastResource);
                    }
                    let moves: Vec<_> = library[..needed]
                        .iter()
                        .map(|&id| (id, ObjectDestination::Exile))
                        .collect();
                    let snap = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.record_linked_return_moves(&moves)?;
                    self.window = window;
                    if *face_down {
                        for movement in &movements {
                            if movement.after.zone() == ObjectZone::Exile {
                                self.face_down_exile.insert(movement.after.id(), actor);
                            }
                        }
                    }
                    self.emit_from(cause.clone(), &snap, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| zone_occurrence_at(old, cur, m, ZoneReason::ExileCost, ctrls))
                            .collect()
                    })?;
                }
                ExtraActivationCost::SacrificePermanent {
                    filter,
                    distinct_names,
                    ..
                } => {
                    let needed = announced
                        .activation_object_count(actor, source, cost)
                        .ok_or(EffectError::InvalidCastResource)?;
                    if needed == 0 {
                        continue;
                    }
                    let ids = take_unique(&mut cursor, needed)?;
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    for &id in &ids {
                        if id == source
                            || evaluated.sacrifice_prohibited(id)
                            || !evaluated.get(id).is_some_and(|view| {
                                view.zone == ObjectZone::Battlefield
                                    && view.controller == Some(actor)
                                    && self.matches_object_filter(
                                        *filter,
                                        view,
                                        actor,
                                        Some(source),
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                        {
                            return Err(EffectError::InvalidCastResource);
                        }
                    }
                    if *distinct_names && !self.objects_have_distinct_names(&ids, &evaluated) {
                        return Err(EffectError::InvalidCastResource);
                    }
                    let moves: Vec<_> = ids
                        .iter()
                        .map(|&id| (id, ObjectDestination::Graveyard))
                        .collect();
                    let snap = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.record_linked_return_moves(&moves)?;
                    self.window = window;
                    self.emit_from(cause.clone(), &snap, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| {
                                zone_occurrence_at(old, cur, m, ZoneReason::SacrificeCost, ctrls)
                            })
                            .collect()
                    })?;
                }
                ExtraActivationCost::BouncePermanent {
                    filter,
                    count,
                    exclude_source: _,
                    for_beam_me_up,
                    for_granted_beam_me_up,
                } => {
                    let Some(nz) = count else {
                        return Err(EffectError::InvalidCastResource);
                    };
                    let ids = take_unique(&mut cursor, usize::from(nz.get()))?;
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    for &id in &ids {
                        if id == source
                            || !evaluated.get(id).is_some_and(|view| {
                                view.zone == ObjectZone::Battlefield
                                    && view.controller == Some(actor)
                                    && !(*for_beam_me_up && view.cant_be_beamed_up)
                                    && !(*for_granted_beam_me_up
                                        && view.cant_be_beamed_up_for_granted)
                                    && self.matches_object_filter(
                                        *filter,
                                        view,
                                        actor,
                                        Some(source),
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                        {
                            return Err(EffectError::InvalidCastResource);
                        }
                    }
                    let moves: Vec<_> = ids
                        .iter()
                        .map(|&id| (id, ObjectDestination::Hand))
                        .collect();
                    let snap = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.record_linked_return_moves(&moves)?;
                    self.window = window;
                    self.emit_from(cause.clone(), &snap, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| {
                                zone_occurrence_at(
                                    old,
                                    cur,
                                    m,
                                    ZoneReason::ReturnToOwnersHand,
                                    ctrls,
                                )
                            })
                            .collect()
                    })?;
                }
                ExtraActivationCost::DiscardCards {
                    filter,
                    count,
                    whole_hand,
                    random,
                    distinct_names: _,
                } => {
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    let ids: Vec<ObjectId> = if *whole_hand {
                        self.window
                            .cards()
                            .iter()
                            .filter(|c| {
                                c.zone() == ObjectZone::Hand(actor) && c.card_id().is_some()
                            })
                            .map(GameObject::id)
                            .collect()
                    } else if *random {
                        let nz = count.ok_or(EffectError::InvalidCastResource)?;
                        let needed = usize::from(nz.get());
                        let matching: Vec<ObjectId> = self
                            .window
                            .cards()
                            .iter()
                            .filter(|c| {
                                c.zone() == ObjectZone::Hand(actor)
                                    && c.card_id().is_some()
                                    && evaluated.get(c.id()).is_some_and(|view| {
                                        self.matches_object_filter(
                                            *filter,
                                            view,
                                            actor,
                                            Some(source),
                                            &excluded,
                                            &evaluated,
                                        )
                                    })
                            })
                            .map(GameObject::id)
                            .collect();
                        if matching.len() < needed {
                            return Err(EffectError::InvalidCastResource);
                        }
                        matching.into_iter().take(needed).collect()
                    } else {
                        let nz = count.ok_or(EffectError::InvalidCastResource)?;
                        take_unique(&mut cursor, usize::from(nz.get()))?
                    };
                    for &id in &ids {
                        if !evaluated.get(id).is_some_and(|view| {
                            view.zone == ObjectZone::Hand(actor)
                                && self.matches_object_filter(
                                    *filter,
                                    view,
                                    actor,
                                    Some(source),
                                    &excluded,
                                    &evaluated,
                                )
                        }) {
                            return Err(EffectError::InvalidCastResource);
                        }
                    }
                    if !ids.is_empty() {
                        let moves: Vec<_> = ids
                            .iter()
                            .map(|&id| (id, ObjectDestination::Graveyard))
                            .collect();
                        let snap = self.rules_snapshot(turn)?;
                        let (window, movements) = self.window.record_linked_return_moves(&moves)?;
                        self.window = window;
                        self.emit_from(cause.clone(), &snap, turn, append, |old, cur, ctrls| {
                            movements
                                .iter()
                                .map(|m| {
                                    zone_occurrence_at(
                                        old,
                                        cur,
                                        m,
                                        ZoneReason::Discard { player: actor },
                                        ctrls,
                                    )
                                })
                                .collect()
                        })?;
                    }
                }
                ExtraActivationCost::ChooseObject { filter, zones } => {
                    let ids = take_unique(&mut cursor, 1)?;
                    let id = ids[0];
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    let view = evaluated.get(id).ok_or(EffectError::InvalidCastResource)?;
                    let in_zone = zones.iter().any(|z| match z {
                        crate::program::SourceZoneKind::Battlefield => {
                            view.zone == ObjectZone::Battlefield
                        }
                        crate::program::SourceZoneKind::Hand => {
                            view.zone == ObjectZone::Hand(actor)
                        }
                        crate::program::SourceZoneKind::Graveyard => {
                            matches!(view.zone, ObjectZone::Graveyard(_))
                        }
                        crate::program::SourceZoneKind::Exile => view.zone == ObjectZone::Exile,
                        crate::program::SourceZoneKind::Library => {
                            matches!(view.zone, ObjectZone::Library(_))
                        }
                        crate::program::SourceZoneKind::Stack => view.zone == ObjectZone::Stack,
                        crate::program::SourceZoneKind::Command => view.zone == ObjectZone::Command,
                    });
                    if !in_zone
                        || !self.matches_object_filter(
                            *filter,
                            view,
                            actor,
                            Some(source),
                            &excluded,
                            &evaluated,
                        )
                    {
                        return Err(EffectError::InvalidCastResource);
                    }
                }
                ExtraActivationCost::RevealHand {
                    filter,
                    count,
                    allow_controlled,
                    whole_hand,
                } => {
                    let ids: Vec<ObjectId> = if *whole_hand {
                        self.window
                            .cards()
                            .iter()
                            .filter(|c| {
                                c.zone() == ObjectZone::Hand(actor) && c.card_id().is_some()
                            })
                            .map(GameObject::id)
                            .collect()
                    } else {
                        let needed = count
                            .map(|n| usize::from(n.get()))
                            .ok_or(EffectError::InvalidCastResource)?;
                        take_unique(&mut cursor, needed)?
                    };
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    let mut revealed = Vec::new();
                    for &id in &ids {
                        let view = evaluated.get(id).ok_or(EffectError::InvalidCastResource)?;
                        let in_hand = view.zone == ObjectZone::Hand(actor);
                        let controlled_bf = *allow_controlled
                            && view.zone == ObjectZone::Battlefield
                            && view.controller == Some(actor);
                        if (!in_hand && !controlled_bf)
                            || !self.matches_object_filter(
                                *filter,
                                view,
                                actor,
                                Some(source),
                                &excluded,
                                &evaluated,
                            )
                        {
                            return Err(EffectError::InvalidCastResource);
                        }
                        if in_hand {
                            revealed.push(
                                self.window
                                    .cards()
                                    .get(id)
                                    .cloned()
                                    .ok_or(EffectError::InvalidCastResource)?,
                            );
                        }
                    }
                    if !revealed.is_empty() {
                        let snap = self.rules_snapshot(turn)?;
                        self.emit_from(cause.clone(), &snap, turn, append, |_, _, _| {
                            Ok(revealed
                                .iter()
                                .map(|card| RulesOccurrence::HandCardRevealed {
                                    object: card.clone(),
                                })
                                .collect())
                        })?;
                    }
                }
                ExtraActivationCost::ExileObjects {
                    zone,
                    filter,
                    distinct_names,
                    ..
                } => {
                    let needed = announced
                        .activation_object_count(actor, source, cost)
                        .ok_or(EffectError::InvalidCastResource)?;
                    if needed == 0 {
                        continue;
                    }
                    let ids = take_unique(&mut cursor, needed)?;
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    for &id in &ids {
                        if id == source {
                            return Err(EffectError::InvalidCastResource);
                        }
                        let view = evaluated.get(id).ok_or(EffectError::InvalidCastResource)?;
                        let zone_ok = match zone {
                            CostExileZone::Hand => view.zone == ObjectZone::Hand(actor),
                            CostExileZone::Graveyard | CostExileZone::GraveyardTopMatching => {
                                view.zone == ObjectZone::Graveyard(actor)
                            }
                            CostExileZone::Battlefield => {
                                view.zone == ObjectZone::Battlefield
                                    && view.controller == Some(actor)
                            }
                            CostExileZone::BattlefieldOrGraveyard => {
                                (view.zone == ObjectZone::Battlefield
                                    && view.controller == Some(actor))
                                    || view.zone == ObjectZone::Graveyard(actor)
                            }
                            CostExileZone::OutsideTheGame => {
                                view.zone == ObjectZone::OutsideTheGame(actor)
                            }
                        };
                        if !zone_ok
                            || !self.matches_object_filter(
                                *filter,
                                view,
                                actor,
                                Some(source),
                                &excluded,
                                &evaluated,
                            )
                        {
                            return Err(EffectError::InvalidCastResource);
                        }
                    }
                    if *distinct_names && !self.objects_have_distinct_names(&ids, &evaluated) {
                        return Err(EffectError::InvalidCastResource);
                    }
                    let moves: Vec<_> = ids
                        .iter()
                        .map(|&id| (id, ObjectDestination::Exile))
                        .collect();
                    let snap = self.rules_snapshot(turn)?;
                    let (window, movements) = self.window.record_linked_return_moves(&moves)?;
                    self.window = window;
                    self.emit_from(cause.clone(), &snap, turn, append, |old, cur, ctrls| {
                        movements
                            .iter()
                            .map(|m| zone_occurrence_at(old, cur, m, ZoneReason::ExileCost, ctrls))
                            .collect()
                    })?;
                }
                _ => return Err(EffectError::InvalidCastResource),
            }
        }
        if cursor != selected_objects.len() {
            return Err(EffectError::InvalidCastResource);
        }
        Ok(())
    }
}
