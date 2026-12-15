//! Draw-event replacements apply to a multi-card instruction before its individual draws.
use super::*;
use crate::occurrence::{EventCause, RulesOccurrence, ZoneReason};
use crate::program::ZoneActionKind;
use std::collections::VecDeque;

type DrawAmountModifier = (
    ObjectId,
    crate::characteristics::StaticAbilityId,
    i64,
    u8,
    bool,
);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawReplacementDomain {
    /// Several opponents could replace the same multiple draw.
    Collector(Vec<SeatId>),
    /// Draw normally, or reveal until finding a land or a nonland.
    LandKind,
    /// An exact top card known only to the drawing player until their reply.
    Miracle { card: ObjectId },
    /// All of these publicly revealed cards go to the bottom in the player's order.
    Bottom(Vec<ObjectId>),
    /// Choose which opponent's library to exile the top card from (Shared Fate).
    OpponentLibrary(Vec<SeatId>),
    /// Another player may pay `life_cost` life to put the revealed card into its owner's graveyard
    /// instead of the drawing player drawing it (Zur's Weirding).
    RevealOpponentPayLife { card: ObjectId, life_cost: u8 },
    /// CR 702.52a: Choose a card with Dredge in your graveyard (whose dredge N <= library size)
    /// to mill N and return to hand instead of drawing, or decline to draw normally.
    Dredge(Vec<ObjectId>),
    /// CR 616.1e: Multiple replacement effects apply to this draw event simultaneously;
    /// the affected player chooses which source permanent's replacement effect applies first.
    OrderSources(Vec<ObjectId>),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawReplacementFrame {
    pub revision: u64,
    pub chooser: SeatId,
    pub domain: DrawReplacementDomain,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawReplacementChoice {
    Collector(SeatId),
    Draw,
    Miracle(bool),
    Land,
    Nonland,
    Bottom(Vec<ObjectId>),
    OpponentLibrary(SeatId),
    PayLifeToMill(bool),
    /// `Some(card_id)` dredges that graveyard card; `None` declines dredging for this draw.
    Dredge(Option<ObjectId>),
    /// CR 616.1e: Select the source permanent whose draw replacement effect applies next.
    Source(ObjectId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingWeirding {
    source: ObjectId,
    ability: crate::characteristics::StaticAbilityId,
    card: ObjectId,
    life_cost: u8,
    current_payer: SeatId,
    remaining_payers: VecDeque<SeatId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Chunk {
    player: SeatId,
    count: RulesInteger,
    applied_modifiers: BTreeSet<(ObjectId, crate::characteristics::StaticAbilityId)>,
    alms_applied: bool,
    abundance_first: bool,
}
impl Chunk {
    fn new(player: SeatId, count: RulesInteger) -> Self {
        Self {
            player,
            count,
            applied_modifiers: BTreeSet::new(),
            alms_applied: false,
            abundance_first: false,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct Revealed {
    frozen: Vec<ObjectId>,
    found: Option<ObjectId>,
    bottom: Vec<ObjectId>,
    ordered: bool,
    replacement: Option<ZoneReplacementBatch>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DrawReplacement {
    origin: DrawOrigin,
    library_owner: Option<SeatId>,
    finished: BTreeMap<SeatId, RulesInteger>,
    original: Option<Chunk>,
    queue: VecDeque<Chunk>,
    journal: DrawJournal,
    decision: Option<DrawReplacementFrame>,
    reply: Option<DrawReplacementChoice>,
    revealed: Option<Revealed>,
    miracle: Option<ObjectId>,
    body_decision: Option<OptionalEffectFrame>,
    pending_body: Option<event_replacement::EventBodyReplacement>,
    pending_exile_pile: Option<(ObjectId, crate::characteristics::StaticAbilityId)>,
    pending_skip_draw: Option<(ObjectId, crate::characteristics::StaticAbilityId)>,
    pending_weirding: Option<PendingWeirding>,
    body_reply: Option<OptionalEffectChoice>,
    declined_body: BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
    pending_dredge: bool,
    dredge_declined: bool,
    abundance_declined: bool,
}
impl DrawReplacement {
    fn new(origin: DrawOrigin, library_owner: Option<SeatId>) -> Self {
        Self {
            origin,
            library_owner,
            finished: BTreeMap::new(),
            original: None,
            queue: VecDeque::new(),
            journal: DrawJournal::default(),
            decision: None,
            reply: None,
            revealed: None,
            miracle: None,
            body_decision: None,
            pending_body: None,
            pending_exile_pile: None,
            pending_skip_draw: None,
            pending_weirding: None,
            body_reply: None,
            declined_body: BTreeSet::new(),
            pending_dredge: false,
            dredge_declined: false,
            abundance_declined: false,
        }
    }
    fn spend_one(&mut self) -> Result<(), EffectError> {
        let chunk = self
            .queue
            .front_mut()
            .ok_or(EffectError::InconsistentProgram)?;
        chunk.count = chunk.count.minus(&1.into());
        if !chunk.count.is_positive() {
            self.queue.pop_front();
        }
        self.abundance_declined = false;
        self.declined_body.clear();
        self.dredge_declined = false;
        Ok(())
    }
    fn prompt(
        &mut self,
        revision: u64,
        chooser: SeatId,
        domain: DrawReplacementDomain,
    ) -> EffectDecision {
        let frame = DrawReplacementFrame {
            revision,
            chooser,
            domain,
        };
        self.decision = Some(frame.clone());
        EffectDecision::DrawReplacement(frame)
    }
}
impl EffectWindow {
    /// Library cards currently revealed to every viewer while ordering a replaced draw.
    pub fn draw_reveals(&self, owner: SeatId) -> &[ObjectId] {
        self.draw_replacement
            .as_ref()
            .filter(|w| w.queue.front().is_some_and(|chunk| chunk.player == owner))
            .and_then(|w| w.revealed.as_ref())
            .map_or(&[], |r| r.frozen.as_slice())
    }
    pub(crate) fn take_draw_receipts(&mut self) -> DrawJournal {
        self.draw_replacement
            .as_mut()
            .map_or_else(DrawJournal::default, |work| {
                std::mem::take(&mut work.journal)
            })
    }
    pub(crate) fn draw_decision(&self) -> Option<EffectDecision> {
        let work = self.draw_replacement.as_ref()?;
        if let Some(frame) = &work.body_decision {
            return Some(EffectDecision::OptionalEffect(frame.clone()));
        }
        if let Some(frame) = &work.decision {
            return Some(EffectDecision::DrawReplacement(frame.clone()));
        }
        work.revealed
            .as_ref()?
            .replacement
            .as_ref()?
            .frame(self.revision)
            .map(EffectDecision::ZoneReplacement)
    }
    pub(crate) fn accept_draw_decision(
        &mut self,
        expected: u64,
        frame: &EffectDecision,
        actor: SeatId,
        reply: DecisionReply,
    ) -> Result<(), EffectError> {
        let revision = self.next_revision(expected)?;
        if self.draw_decision().as_ref() != Some(frame) {
            return Err(EffectError::WrongResolutionFrame);
        }
        if frame.chooser() != actor {
            return Err(EffectError::WrongChooser);
        }
        let work = self
            .draw_replacement
            .as_mut()
            .ok_or(EffectError::InconsistentProgram)?;
        match (frame, reply) {
            (EffectDecision::DrawReplacement(frame), DecisionReply::DrawReplacement(reply)) => {
                let valid = match (&frame.domain, &reply) {
                    (DrawReplacementDomain::Miracle { .. }, DrawReplacementChoice::Miracle(_)) => {
                        true
                    }
                    (
                        DrawReplacementDomain::Collector(seats),
                        DrawReplacementChoice::Collector(seat),
                    ) => seats.contains(seat),
                    (
                        DrawReplacementDomain::LandKind,
                        DrawReplacementChoice::Draw
                        | DrawReplacementChoice::Land
                        | DrawReplacementChoice::Nonland,
                    ) => true,
                    (
                        DrawReplacementDomain::Bottom(domain),
                        DrawReplacementChoice::Bottom(order),
                    ) => {
                        domain.len() == order.len()
                            && order.iter().copied().collect::<BTreeSet<_>>()
                                == domain.iter().copied().collect()
                    }
                    (
                        DrawReplacementDomain::OpponentLibrary(seats),
                        DrawReplacementChoice::OpponentLibrary(seat),
                    ) => seats.contains(seat),
                    (
                        DrawReplacementDomain::RevealOpponentPayLife { .. },
                        DrawReplacementChoice::PayLifeToMill(_),
                    ) => true,
                    (DrawReplacementDomain::Dredge(cards), DrawReplacementChoice::Dredge(opt)) => {
                        opt.is_none_or(|id| cards.contains(&id))
                    }
                    (
                        DrawReplacementDomain::OrderSources(sources),
                        DrawReplacementChoice::Source(src),
                    ) => sources.contains(src),
                    _ => false,
                };
                if !valid {
                    return Err(EffectError::InvalidLibraryPartition);
                }
                work.reply = Some(reply);
                work.decision = None;
            }
            (EffectDecision::OptionalEffect(_), DecisionReply::OptionalEffect(choice)) => {
                if !matches!(
                    choice,
                    OptionalEffectChoice::Take | OptionalEffectChoice::Decline
                ) {
                    return Err(EffectError::IllegalOptionalEffect);
                }
                work.body_reply = Some(choice);
                work.body_decision = None;
            }
            (EffectDecision::ZoneReplacement(frame), DecisionReply::ZoneReplacement(reply)) => {
                work.revealed
                    .as_mut()
                    .and_then(|r| r.replacement.as_mut())
                    .ok_or(EffectError::WrongResolutionFrame)?
                    .accept(expected, frame, actor, reply)?;
            }
            _ => return Err(EffectError::WrongDecisionKind),
        }
        self.revision = revision;
        Ok(())
    }
    pub(super) fn draw_replacers(
        &self,
        player: SeatId,
        count: &RulesInteger,
    ) -> Result<(Vec<SeatId>, bool, bool), EffectError> {
        let current = self.evaluated_characteristics()?;
        let opponents = self.opponents_of(player)?;
        let collectors = if *count > 1.into() {
            opponents
                .iter()
                .copied()
                .filter(|&seat| {
                    current.controlled_rules(seat, |rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticContinuousAbility::DrawRule { rule: crate::characteristics::StaticDrawRule::SplitOpponentsMultipleDraw, .. }
                        )
                    }) > 0
                })
                .collect()
        } else {
            vec![]
        };
        let abundance = current.controlled_rules(player, |rule| {
            matches!(
                rule,
                crate::characteristics::StaticContinuousAbility::DrawRule {
                    rule: crate::characteristics::StaticDrawRule::ReplaceWithLandKind,
                    ..
                }
            )
        }) > 0;
        let prohibited = current.objects.values().any(|perm| {
            perm.zone == ObjectZone::Battlefield
                && perm.has_battlefield_rule(|rule| match rule {
                    crate::characteristics::StaticContinuousAbility::DrawRule {
                        rule: crate::characteristics::StaticDrawRule::PlayersCannotDraw,
                        ..
                    } => true,
                    crate::characteristics::StaticContinuousAbility::DrawRule {
                        rule: crate::characteristics::StaticDrawRule::OpponentsCannotDraw,
                        ..
                    } => perm.controller.is_some_and(|c| opponents.contains(&c)),
                    _ => false,
                })
        }) || (self.cards_drawn_this_turn.contains_key(&player)
            && (opponents.iter().any(|&seat| {
                current.controlled_rules(seat, |rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticContinuousAbility::DrawRule {
                            rule: crate::characteristics::StaticDrawRule::OpponentsAtMostOne,
                            ..
                        }
                    )
                }) > 0
            }) || self.window.participants().iter().any(|&seat| {
                current.controlled_rules(seat, |rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticContinuousAbility::DrawRule {
                            rule: crate::characteristics::StaticDrawRule::PlayersAtMostOne,
                            ..
                        }
                    )
                }) > 0
            })));
        Ok((collectors, abundance, prohibited))
    }
    pub(crate) fn draw_with_replacements(
        &mut self,
        player: SeatId,
        count: RulesInteger,
        origin: DrawOrigin,
        append: &mut RulesJournal,
    ) -> Result<Result<DrawJournal, EffectDecision>, EffectError> {
        self.draw_with_replacements_from_library(player, player, count, origin, append)
    }

    pub(crate) fn draw_with_replacements_from_library(
        &mut self,
        player: SeatId,
        library_owner: SeatId,
        count: RulesInteger,
        origin: DrawOrigin,
        append: &mut RulesJournal,
    ) -> Result<Result<DrawJournal, EffectDecision>, EffectError> {
        if let DrawOrigin::Instruction { entry, .. } = origin
            && self
                .window
                .resolving()
                .is_some_and(|resolving| resolving.id() == entry)
            && count >= 0.into()
            && self.window.original_participants().contains(&player)
            && !self.window.participants().contains(&player)
        {
            // The instruction continues without a draw event or an empty-library loss.
            return Ok(Ok(DrawJournal::default()));
        }
        if self
            .draw_replacement
            .as_ref()
            .is_some_and(|work| work.origin != origin && work.original.is_none())
        {
            self.draw_replacement = None;
        }
        if self.draw_replacement.is_none()
            && !self.has_draw_body_replacement_source()
            && !self.programs.values().any(|program| {
                program.miracle.is_some()
                    || program.dredge.is_some()
                    || program
                    .continuous
                    .iter()
                    .chain(&program.additional_battlefield_abilities)
                    .any(|rule| match rule {
                        crate::characteristics::StaticContinuousAbility::DrawRule {
                            rule:
                                crate::characteristics::StaticDrawRule::SplitOpponentsMultipleDraw
                                | crate::characteristics::StaticDrawRule::ReplaceWithLandKind
                                | crate::characteristics::StaticDrawRule::RevealFirstCardDrawn { .. }
                                | crate::characteristics::StaticDrawRule::ExileDrawn { .. }
                                | crate::characteristics::StaticDrawRule::DrawFromExiledPile { .. }
                                | crate::characteristics::StaticDrawRule::RevealOptionalOpponentPayLife { .. }
                                | crate::characteristics::StaticDrawRule::OptionalSkipDraw { .. },
                            ..
                        } => true,
                        crate::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                crate::characteristics::CastPermissionRule::GrantSpellAbility {
                                    grant,
                                    ..
                                },
                            ..
                        } => matches!(
                            grant.as_ref(),
                            crate::characteristics::GrantedSpellKeyword::Dredge(_)
                                | crate::characteristics::GrantedSpellKeyword::Miracle(_)
                        ),
                        _ => false,
                    })
            })
        {
            return Ok(Ok(self.draw_at_cuts_from_library(
                player,
                library_owner,
                count,
                origin,
                append,
            )?));
        }
        self.window
            .validate_draw(self.window.revision(), player, &count)?;
        let mut work = self.draw_replacement.take().unwrap_or_else(|| {
            Box::new(DrawReplacement::new(
                origin,
                (library_owner != player).then_some(library_owner),
            ))
        });
        if work.origin != origin {
            return Err(EffectError::InconsistentProgram);
        }
        if work.finished.contains_key(&player) {
            self.draw_replacement = Some(work);
            return Ok(Ok(DrawJournal::default()));
        }
        if work.original.is_none() {
            work.library_owner = (library_owner != player).then_some(library_owner);
            let chunk = Chunk::new(player, count);
            work.original = Some(chunk.clone());
            if chunk.count.is_positive() {
                work.queue.push_back(chunk);
            }
        }
        let pending = self.continue_replaced_draws(&mut work, append)?;
        let result = if let Some(frame) = pending {
            Err(frame)
        } else {
            let original = work
                .original
                .take()
                .ok_or(EffectError::InconsistentProgram)?;
            work.finished.insert(original.player, original.count);
            Ok(std::mem::take(&mut work.journal))
        };
        self.draw_replacement = Some(work);
        Ok(result)
    }
    fn continue_replaced_draws(
        &mut self,
        work: &mut DrawReplacement,
        append: &mut RulesJournal,
    ) -> Result<Option<EffectDecision>, EffectError> {
        while self.won_by_effect.is_none()
            && let Some(chunk) = work.queue.front().cloned()
        {
            let player = chunk.player;
            let cause = EventCause::Draw {
                player,
                origin: work.origin,
            };
            if work.pending_dredge {
                work.pending_dredge = false;
                let Some(DrawReplacementChoice::Dredge(chosen)) = work.reply.take() else {
                    return Err(EffectError::WrongDecisionKind);
                };
                if let Some(card_id) = chosen {
                    let current = self.evaluated_characteristics()?;
                    let Some(n) = self.dredge_value_for_graveyard_card(&current, player, card_id)
                    else {
                        return Err(EffectError::WrongResolutionFrame);
                    };
                    let lib_cards: Vec<ObjectId> = self
                        .window
                        .cards()
                        .library(player)
                        .iter()
                        .copied()
                        .take(usize::from(n))
                        .collect();
                    if lib_cards.len() < usize::from(n) {
                        return Err(EffectError::WrongResolutionFrame);
                    }
                    if !lib_cards.is_empty() {
                        let mill_moves: Vec<(ObjectId, ObjectDestination)> = lib_cards
                            .iter()
                            .map(|&id| (id, ObjectDestination::Graveyard))
                            .collect();
                        let before = self.rules_snapshot(None)?;
                        let (window, movements) =
                            self.window.record_linked_return_moves(&mill_moves)?;
                        self.window = window;
                        if !movements.is_empty() {
                            self.emit_from(
                                cause.clone(),
                                &before,
                                None,
                                append,
                                |old, new, controllers| {
                                    movements
                                        .iter()
                                        .map(|m| {
                                            zone_occurrence_at(
                                                old,
                                                new,
                                                m,
                                                ZoneReason::Mill { player },
                                                controllers,
                                            )
                                        })
                                        .collect()
                                },
                            )?;
                        }
                    }
                    if self
                        .window
                        .cards()
                        .get(card_id)
                        .is_some_and(|c| c.zone() == ObjectZone::Graveyard(player))
                    {
                        let before = self.rules_snapshot(None)?;
                        let (window, movements) = self
                            .window
                            .record_linked_return_moves(&[(card_id, ObjectDestination::Hand)])?;
                        self.window = window;
                        if !movements.is_empty() {
                            self.emit_from(
                                cause.clone(),
                                &before,
                                None,
                                append,
                                |old, new, controllers| {
                                    movements
                                        .iter()
                                        .map(|m| {
                                            zone_occurrence_at(
                                                old,
                                                new,
                                                m,
                                                ZoneReason::ReturnToOwnersHand,
                                                controllers,
                                            )
                                        })
                                        .collect()
                                },
                            )?;
                        }
                    }
                    work.spend_one()?;
                } else {
                    work.dredge_declined = true;
                }
                continue;
            }
            if let Some((source_id, ability_id)) = work.pending_skip_draw.take() {
                let Some(choice) = work.body_reply.take() else {
                    return Err(EffectError::WrongDecisionKind);
                };
                match choice {
                    OptionalEffectChoice::Take => {
                        work.spend_one()?;
                    }
                    OptionalEffectChoice::Decline => {
                        work.declined_body.insert((Some(source_id), ability_id));
                    }
                    _ => return Err(EffectError::WrongDecisionKind),
                }
                continue;
            }
            if let Some((source_id, ability_id)) = work.pending_exile_pile.take() {
                let Some(choice) = work.body_reply.take() else {
                    return Err(EffectError::WrongDecisionKind);
                };
                match choice {
                    OptionalEffectChoice::Take => {
                        let top_exiled = self
                            .characteristics
                            .linked_exiles
                            .get(&source_id)
                            .and_then(|list| {
                                list.iter().copied().find(|&id| {
                                    self.window
                                        .cards()
                                        .get(id)
                                        .is_some_and(|obj| obj.zone() == ObjectZone::Exile)
                                })
                            });
                        if let Some(card_id) = top_exiled {
                            if let Some(list) =
                                self.characteristics.linked_exiles.get_mut(&source_id)
                            {
                                list.retain(|&id| id != card_id);
                            }
                            self.face_down_exile.remove(&card_id);
                            self.characteristics
                                .linked_exile_no_auto_return
                                .remove(&card_id);
                            self.characteristics.linked_exile_actors.remove(&card_id);
                            let before = self.rules_snapshot(None)?;
                            let (window, movements) =
                                self.window.record_linked_return_moves(&[(
                                    card_id,
                                    ObjectDestination::Hand,
                                )])?;
                            self.window = window;
                            if !movements.is_empty() {
                                self.emit_from(
                                    cause.clone(),
                                    &before,
                                    None,
                                    append,
                                    |old, new, controllers| {
                                        movements
                                            .iter()
                                            .map(|m| {
                                                zone_occurrence_at(
                                                    old,
                                                    new,
                                                    m,
                                                    ZoneReason::LookTopToHand,
                                                    controllers,
                                                )
                                            })
                                            .collect()
                                    },
                                )?;
                            }
                        }
                        work.spend_one()?;
                    }
                    OptionalEffectChoice::Decline => {
                        work.declined_body.insert((Some(source_id), ability_id));
                    }
                    _ => return Err(EffectError::IllegalOptionalEffect),
                }
                continue;
            }
            if let Some(mut weirding) = work.pending_weirding.take() {
                let Some(DrawReplacementChoice::PayLifeToMill(pay)) = work.reply.take() else {
                    return Err(EffectError::WrongDecisionKind);
                };
                if pay {
                    self.pay_life_at_cut(
                        weirding.current_payer,
                        RulesInteger::from(i64::from(weirding.life_cost)),
                        cause.clone(),
                        None,
                        append,
                    )?;
                    if self.window.cards().library(player).first() == Some(&weirding.card) {
                        let before = self.rules_snapshot(None)?;
                        let (window, movements) = self.window.record_linked_return_moves(&[(
                            weirding.card,
                            ObjectDestination::Graveyard,
                        )])?;
                        self.window = window;
                        if !movements.is_empty() {
                            self.emit_from(
                                cause.clone(),
                                &before,
                                None,
                                append,
                                |old, new, controllers| {
                                    movements
                                        .iter()
                                        .map(|m| {
                                            zone_occurrence_at(
                                                old,
                                                new,
                                                m,
                                                ZoneReason::Mill { player },
                                                controllers,
                                            )
                                        })
                                        .collect()
                                },
                            )?;
                        }
                    }
                    work.spend_one()?;
                } else if let Some(next_payer) = weirding.remaining_payers.pop_front() {
                    weirding.current_payer = next_payer;
                    let frame = work.prompt(
                        self.revision,
                        next_payer,
                        DrawReplacementDomain::RevealOpponentPayLife {
                            card: weirding.card,
                            life_cost: weirding.life_cost,
                        },
                    );
                    work.pending_weirding = Some(weirding);
                    return Ok(Some(frame));
                } else {
                    work.declined_body
                        .insert((Some(weirding.source), weirding.ability));
                }
                continue;
            }
            if let Some(rep) = work.pending_body.take() {
                let Some(choice) = work.body_reply.take() else {
                    return Err(EffectError::WrongDecisionKind);
                };
                match choice {
                    OptionalEffectChoice::Take => {
                        let is_final_draw = chunk.count <= 1.into();
                        work.spend_one()?;
                        if !self.try_splice_draw_replacement_library_search(
                            &rep,
                            player,
                            is_final_draw,
                        )? {
                            let prior_inline_draws =
                                std::mem::take(&mut self.inline_replacement_draw_events);
                            let res = self.execute_inline_replacement_body(&rep, cause, append);
                            work.journal
                                .events
                                .append(&mut self.inline_replacement_draw_events);
                            self.inline_replacement_draw_events = prior_inline_draws;
                            res?;
                        }
                    }
                    OptionalEffectChoice::Decline => {
                        work.declined_body.insert((rep.source, rep.ability));
                    }
                    _ => return Err(EffectError::IllegalOptionalEffect),
                }
                continue;
            }
            if let Some(card) = work.miracle.take() {
                let Some(DrawReplacementChoice::Miracle(reveal)) = work.reply.take() else {
                    return Err(EffectError::WrongDecisionKind);
                };
                if self.window.cards().library(player).first() != Some(&card) {
                    return Err(EffectError::WrongResolutionFrame);
                }
                let physical = self
                    .window
                    .cards()
                    .get(card)
                    .and_then(GameObject::card_id)
                    .ok_or(EffectError::UnknownObject)?;
                let lib_owner = work.library_owner.unwrap_or(player);
                let drawn = self.draw_at_cuts_from_library(
                    player,
                    lib_owner,
                    1.into(),
                    work.origin,
                    append,
                )?;
                if reveal {
                    let drawn_id = self
                        .window
                        .cards()
                        .current_identity(physical)
                        .ok_or(EffectError::UnknownObject)?;
                    let before = self.rules_snapshot(None)?;
                    let object = before
                        .view()
                        .appearance(drawn_id)
                        .ok_or(EffectError::UnknownObject)?;
                    if object.object.zone() != ObjectZone::Hand(player) {
                        return Err(EffectError::InconsistentProgram);
                    }
                    self.emit_from(cause, &before, None, append, |_, _, _| {
                        Ok(vec![RulesOccurrence::MiracleRevealed {
                            object: Box::new(object),
                        }])
                    })?;
                }
                work.journal.append(drawn);
                work.spend_one()?;
                continue;
            }
            if let Some(mut shown) = work.revealed.take() {
                if !shown.ordered {
                    if let Some(DrawReplacementChoice::Bottom(order)) = work.reply.take() {
                        shown.bottom = order;
                        shown.ordered = true;
                    } else {
                        let frame = work.prompt(
                            self.revision,
                            player,
                            DrawReplacementDomain::Bottom(shown.bottom.clone()),
                        );
                        work.revealed = Some(shown);
                        return Ok(Some(frame));
                    }
                }
                if let Some(batch) = &mut shown.replacement
                    && let Some(frame) = batch.progress(self.revision)?
                {
                    work.revealed = Some(shown);
                    return Ok(Some(frame));
                }
                let mut moves = Vec::new();
                if let Some(id) = shown.found {
                    let batch = shown
                        .replacement
                        .as_ref()
                        .ok_or(EffectError::InconsistentProgram)?;
                    batch.verify_initial(self.revealed_draw_batch(cause.clone(), id)?)?;
                    moves.push(crate::stack_window::LibraryTopMove {
                        before: id,
                        destination: batch.destination(id)?,
                    });
                }
                let before = self.rules_snapshot(None)?;
                let (window, movements) = self.window.record_revealed_top(
                    self.window.revision(),
                    crate::stack_window::LibraryTopCommit {
                        player,
                        frozen: &shown.frozen,
                        top: &[],
                        bottom: &shown.bottom,
                        moves_application: &moves,
                    },
                )?;
                self.window = window;
                if !movements.is_empty() {
                    self.emit_from(
                        cause.clone(),
                        &before,
                        None,
                        append,
                        |old, new, controllers| {
                            movements
                                .iter()
                                .map(|m| {
                                    zone_occurrence_at(
                                        old,
                                        new,
                                        m,
                                        ZoneReason::LookTopToHand,
                                        controllers,
                                    )
                                })
                                .collect()
                        },
                    )?;
                }
                work.spend_one()?;
                continue;
            }
            let (collectors, abundance, prohibited) = self.draw_replacers(player, &chunk.count)?;
            if prohibited {
                work.queue.pop_front();
                work.dredge_declined = false;
                continue;
            }
            if !matches!(work.origin, DrawOrigin::Opening) && !chunk.abundance_first {
                let current = self.evaluated_characteristics()?;
                let collector_sources = if chunk.alms_applied {
                    Vec::new()
                } else {
                    self.collector_source_objects(&current, player, &chunk.count)?
                };
                let abundance_sources = if work.abundance_declined {
                    Vec::new()
                } else {
                    self.abundance_source_objects(&current, player)
                };
                let amount_modifiers = self.collect_draw_amount_modifiers(
                    &current,
                    player,
                    &chunk.count,
                    work.origin,
                    &chunk.applied_modifiers,
                )?;
                // Collect competing CR 616.1e draw-replacement sources when >= 2 distinct
                // categories/sources apply simultaneously (e.g. Abundance + Teferi's Ageless Insight,
                // or Alms Collector + Quantum Riddler).
                let has_competing = (!amount_modifiers.is_empty()
                    && (!abundance_sources.is_empty() || !collector_sources.is_empty()))
                    || (!collector_sources.is_empty() && !abundance_sources.is_empty())
                    || amount_modifiers.len() > 1;
                if has_competing {
                    let mut source_ids: Vec<ObjectId> = Vec::new();
                    for &(_, oid) in &collector_sources {
                        if !source_ids.contains(&oid) {
                            source_ids.push(oid);
                        }
                    }
                    for &(oid, ..) in &amount_modifiers {
                        if !source_ids.contains(&oid) {
                            source_ids.push(oid);
                        }
                    }
                    for &oid in &abundance_sources {
                        if !source_ids.contains(&oid) {
                            source_ids.push(oid);
                        }
                    }
                    if source_ids.len() > 1 {
                        let chosen = match work.reply.take() {
                            Some(DrawReplacementChoice::Source(src)) => src,
                            None => {
                                return Ok(Some(work.prompt(
                                    self.revision,
                                    player,
                                    DrawReplacementDomain::OrderSources(source_ids),
                                )));
                            }
                            _ => return Err(EffectError::WrongDecisionKind),
                        };
                        if let Some((collector, _)) = collector_sources
                            .iter()
                            .copied()
                            .find(|&(_, oid)| oid == chosen)
                        {
                            let inherited = chunk.applied_modifiers.clone();
                            work.queue.pop_front();
                            work.dredge_declined = false;
                            let seats = self
                                .window
                                .apnap_players()?
                                .filter(|&seat| seat == player || seat == collector)
                                .collect::<Vec<_>>();
                            for seat in seats.into_iter().rev() {
                                let mut sub = Chunk::new(seat, 1.into());
                                sub.alms_applied = true;
                                if seat == player {
                                    sub.applied_modifiers = inherited.clone();
                                }
                                work.queue.push_front(sub);
                            }
                            continue;
                        }
                        if let Some((oid, ab_id, add, multiply, skip_first_draw_step)) =
                            amount_modifiers
                                .iter()
                                .copied()
                                .find(|&(oid, ..)| oid == chosen)
                        {
                            if let Some(front) = work.queue.front_mut() {
                                front.applied_modifiers.insert((oid, ab_id));
                                front.count = Self::apply_single_draw_modifier(
                                    &front.count,
                                    add,
                                    multiply,
                                    skip_first_draw_step,
                                    matches!(work.origin, DrawOrigin::Turn { .. }),
                                );
                            }
                            continue;
                        }
                        if abundance_sources.contains(&chosen) {
                            if let Some(front) = work.queue.front_mut() {
                                front.abundance_first = true;
                            }
                            continue;
                        }
                    }
                }
                if !amount_modifiers.is_empty()
                    && collector_sources.is_empty()
                    && abundance_sources.is_empty()
                    && let Some((oid, ab_id, add, multiply, skip_first_draw_step)) =
                        amount_modifiers.first().copied()
                {
                    if let Some(front) = work.queue.front_mut() {
                        front.applied_modifiers.insert((oid, ab_id));
                        front.count = Self::apply_single_draw_modifier(
                            &front.count,
                            add,
                            multiply,
                            skip_first_draw_step,
                            matches!(work.origin, DrawOrigin::Turn { .. }),
                        );
                    }
                    continue;
                }
            }
            if !collectors.is_empty() && !chunk.alms_applied && !chunk.abundance_first {
                let collector = if collectors.len() == 1 {
                    collectors[0]
                } else if let Some(DrawReplacementChoice::Collector(seat)) = work.reply.take() {
                    seat
                } else {
                    return Ok(Some(work.prompt(
                        self.revision,
                        player,
                        DrawReplacementDomain::Collector(collectors),
                    )));
                };
                let inherited = chunk.applied_modifiers.clone();
                work.queue.pop_front();
                work.dredge_declined = false;
                let seats = self
                    .window
                    .apnap_players()?
                    .filter(|&seat| seat == player || seat == collector)
                    .collect::<Vec<_>>();
                for seat in seats.into_iter().rev() {
                    let mut sub = Chunk::new(seat, 1.into());
                    sub.alms_applied = true;
                    if seat == player {
                        sub.applied_modifiers = inherited.clone();
                    }
                    work.queue.push_front(sub);
                }
                continue;
            }
            if !matches!(work.origin, DrawOrigin::Opening) {
                let current = self.evaluated_characteristics()?;
                if let Some((source_id, from_opponent_library, face_down)) =
                    self.find_exile_drawn_rule(&current, player)
                {
                    let library_owner = if from_opponent_library {
                        let opponents = self.opponents_of(player)?;
                        if opponents.is_empty() {
                            work.spend_one()?;
                            continue;
                        } else if opponents.len() == 1 {
                            opponents[0]
                        } else if let Some(DrawReplacementChoice::OpponentLibrary(seat)) =
                            work.reply.take()
                        {
                            seat
                        } else {
                            return Ok(Some(work.prompt(
                                self.revision,
                                player,
                                DrawReplacementDomain::OpponentLibrary(opponents),
                            )));
                        }
                    } else {
                        player
                    };
                    if let Some(&top_card) = self.window.cards().library(library_owner).first() {
                        let before = self.rules_snapshot(None)?;
                        let (window, movements) = self
                            .window
                            .record_linked_return_moves(&[(top_card, ObjectDestination::Exile)])?;
                        self.window = window;
                        for mv in &movements {
                            let exiled_id = mv.after.id();
                            let linked = self
                                .characteristics
                                .linked_exiles
                                .entry(source_id)
                                .or_default();
                            if !linked.contains(&exiled_id) {
                                linked.push(exiled_id);
                            }
                            self.characteristics
                                .linked_exile_no_auto_return
                                .insert(exiled_id);
                            self.characteristics
                                .linked_exile_actors
                                .insert(exiled_id, player);
                            self.object_tags.set(
                                exiled_id,
                                crate::toolbox::TagKey::LinkedSource(source_id),
                                crate::toolbox::TagValue::Object(source_id),
                            );
                            if face_down {
                                self.face_down_exile.insert(exiled_id, player);
                            }
                        }
                        if !movements.is_empty() {
                            self.emit_from(
                                cause.clone(),
                                &before,
                                None,
                                append,
                                |old, new, controllers| {
                                    movements
                                        .iter()
                                        .map(|m| {
                                            zone_occurrence_at(
                                                old,
                                                new,
                                                m,
                                                ZoneReason::ExiledByEffect,
                                                controllers,
                                            )
                                        })
                                        .collect()
                                },
                            )?;
                        }
                    }
                    work.spend_one()?;
                    continue;
                }
                if let Some((source_id, ability_id)) =
                    self.find_optional_skip_draw_rule(&current, player, &work.declined_body)
                {
                    let frame = OptionalEffectFrame::event_replacement(self.revision, player);
                    work.pending_skip_draw = Some((source_id, ability_id));
                    work.body_decision = Some(frame.clone());
                    return Ok(Some(EffectDecision::OptionalEffect(frame)));
                }
                if let Some((source_id, ability_id)) =
                    self.find_draw_from_exiled_pile_rule(&current, player, &work.declined_body)
                {
                    let frame = OptionalEffectFrame::event_replacement(self.revision, player);
                    work.pending_exile_pile = Some((source_id, ability_id));
                    work.body_decision = Some(frame.clone());
                    return Ok(Some(EffectDecision::OptionalEffect(frame)));
                }
                if let Some((source_id, ability_id, life_cost)) =
                    self.find_reveal_opponent_pay_life_rule(&current, player, &work.declined_body)
                {
                    if let Some(&top_card) = self.window.cards().library(player).first() {
                        let card_obj = self
                            .window
                            .cards()
                            .get(top_card)
                            .ok_or(EffectError::UnknownObject)?
                            .clone();
                        let before = self.rules_snapshot(None)?;
                        self.emit_from(cause.clone(), &before, None, append, |_, _, _| {
                            Ok(vec![RulesOccurrence::LibraryCardRevealed {
                                object: card_obj,
                            }])
                        })?;
                        let req = RulesInteger::from(i64::from(life_cost));
                        let cant_change = self.life_total_cant_change_players(&current);
                        let cant_lose = self.life_loss_prohibitions();
                        let mut payers: VecDeque<SeatId> = self
                            .window
                            .apnap_players()?
                            .filter(|&seat| {
                                seat != player
                                    && self.life.get(seat).is_some_and(|l| *l >= req)
                                    && !cant_change.contains(&seat)
                                    && !cant_lose.contains(&seat)
                            })
                            .collect();
                        if let Some(first_payer) = payers.pop_front() {
                            let frame = work.prompt(
                                self.revision,
                                first_payer,
                                DrawReplacementDomain::RevealOpponentPayLife {
                                    card: top_card,
                                    life_cost,
                                },
                            );
                            work.pending_weirding = Some(PendingWeirding {
                                source: source_id,
                                ability: ability_id,
                                card: top_card,
                                life_cost,
                                current_payer: first_payer,
                                remaining_payers: payers,
                            });
                            return Ok(Some(frame));
                        }
                    }
                    work.declined_body.insert((Some(source_id), ability_id));
                    continue;
                }
                if let Some(rep) = self.find_event_body_replacement(
                    &current,
                    event_replacement::ReplacementEventKind::Draw,
                    player,
                    &work.declined_body,
                )? {
                    if rep.optional {
                        let frame = OptionalEffectFrame::event_replacement(self.revision, player);
                        work.pending_body = Some(rep);
                        work.body_decision = Some(frame.clone());
                        return Ok(Some(EffectDecision::OptionalEffect(frame)));
                    }
                    let is_final_draw = chunk.count <= 1.into();
                    work.spend_one()?;
                    if !self.try_splice_draw_replacement_library_search(
                        &rep,
                        player,
                        is_final_draw,
                    )? {
                        let prior_inline_draws =
                            std::mem::take(&mut self.inline_replacement_draw_events);
                        let res = self.execute_inline_replacement_body(&rep, cause, append);
                        work.journal
                            .events
                            .append(&mut self.inline_replacement_draw_events);
                        self.inline_replacement_draw_events = prior_inline_draws;
                        res?;
                    }
                    continue;
                }
                if !work.dredge_declined {
                    let dredge_ids = self.dredge_candidates(&current, player);
                    if !dredge_ids.is_empty() {
                        work.pending_dredge = true;
                        return Ok(Some(work.prompt(
                            self.revision,
                            player,
                            DrawReplacementDomain::Dredge(dredge_ids),
                        )));
                    }
                }
            }
            let abundance = abundance && !work.abundance_declined;
            if !abundance {
                if let Some(frame) = self.offer_miracle(player, work) {
                    return Ok(Some(frame));
                }
                let lib_owner = work.library_owner.unwrap_or(player);
                let has_draw_replacement = if chunk.count > 1.into() {
                    let eval_draw = self.evaluated_characteristics()?;
                    self.temporary_rules.iter().any(|r| {
                        matches!(
                            self.active_temporary_static(r, &eval_draw),
                            Some(
                                crate::characteristics::StaticContinuousAbility::EventReplacement {
                                    event:
                                        crate::characteristics::ReplaceableEvent::Draw { .. }
                                        | crate::characteristics::ReplaceableEvent::DrawFiltered {
                                            ..
                                        },
                                    ..
                                }
                            )
                        )
                    }) || eval_draw.objects.values().any(|obj| {
                        obj.zone == ObjectZone::Battlefield
                            && obj.active_battlefield_rules().any(|rule| {
                                matches!(
                                    rule,
                                    crate::characteristics::StaticContinuousAbility::EventReplacement {
                                        event:
                                            crate::characteristics::ReplaceableEvent::Draw { .. }
                                            | crate::characteristics::ReplaceableEvent::DrawFiltered {
                                                ..
                                            },
                                        ..
                                    }
                                )
                            })
                    })
                } else {
                    false
                };
                if (!work.declined_body.is_empty()
                    || work.dredge_declined
                    || work.abundance_declined
                    || has_draw_replacement)
                    && chunk.count > 1.into()
                {
                    work.journal
                        .append(self.draw_at_cuts_from_library_post_modifiers(
                            player,
                            lib_owner,
                            1.into(),
                            work.origin,
                            append,
                        )?);
                    work.spend_one()?;
                } else {
                    work.queue.pop_front();
                    work.declined_body.clear();
                    work.dredge_declined = false;
                    work.abundance_declined = false;
                    work.journal
                        .append(self.draw_at_cuts_from_library_post_modifiers(
                            player,
                            lib_owner,
                            chunk.count,
                            work.origin,
                            append,
                        )?);
                }
                continue;
            }
            let land = match work.reply.take() {
                Some(DrawReplacementChoice::Draw) => {
                    if let Some(front) = work.queue.front_mut() {
                        front.abundance_first = false;
                    }
                    // CR 616.1e: Declining Abundance leaves any other applicable draw replacements
                    // (amount modifiers, Alms Collector, Dredge, EventReplacement) eligible for this draw.
                    work.abundance_declined = true;
                    continue;
                }
                Some(DrawReplacementChoice::Land) => {
                    if let Some(front) = work.queue.front_mut() {
                        front.abundance_first = false;
                    }
                    true
                }
                Some(DrawReplacementChoice::Nonland) => {
                    if let Some(front) = work.queue.front_mut() {
                        front.abundance_first = false;
                    }
                    false
                }
                None => {
                    return Ok(Some(work.prompt(
                        self.revision,
                        player,
                        DrawReplacementDomain::LandKind,
                    )));
                }
                _ => return Err(EffectError::WrongDecisionKind),
            };
            let current = self.evaluated_characteristics()?;
            let mut frozen = Vec::new();
            let mut found = None;
            let mut reveals = Vec::new();
            for &id in self.window.cards().library(player) {
                let card = self
                    .window
                    .cards()
                    .get(id)
                    .ok_or(EffectError::UnknownObject)?;
                frozen.push(id);
                reveals.push(RulesOccurrence::LibraryCardRevealed {
                    object: card.clone(),
                });
                if current
                    .get(id)
                    .ok_or(EffectError::UnknownObject)?
                    .has_type(CardType::Land)
                    == land
                {
                    found = Some(id);
                    break;
                }
            }
            if !reveals.is_empty() {
                let before = self.rules_snapshot(None)?;
                self.emit_from(cause.clone(), &before, None, append, |_, _, _| Ok(reveals))?;
            }
            if frozen.is_empty() {
                work.spend_one()?;
                continue;
            }
            let bottom = frozen
                .iter()
                .copied()
                .filter(|id| Some(*id) != found)
                .collect::<Vec<_>>();
            let replacement = found
                .map(|id| self.revealed_draw_batch(cause.clone(), id))
                .transpose()?;
            work.revealed = Some(Revealed {
                frozen,
                found,
                ordered: bottom.len() < 2,
                bottom,
                replacement,
            });
        }
        Ok(None)
    }
    fn draw_rule_applies(
        &self,
        affected: &crate::program::AffectedPlayers,
        controller: SeatId,
        player: SeatId,
    ) -> bool {
        match affected {
            crate::program::AffectedPlayers::One(crate::program::ResolvingPlayer::Controller) => {
                player == controller
            }
            crate::program::AffectedPlayers::EachOpponent
            | crate::program::AffectedPlayers::EachOtherPlayer => player != controller,
            crate::program::AffectedPlayers::YourTeam => {
                crate::variants::are_teammates(&self.seat_teams, controller, player)
            }
            crate::program::AffectedPlayers::StonedPlayers => self.is_player_stoned(player),
            crate::program::AffectedPlayers::EachPlayer
            | crate::program::AffectedPlayers::One(_)
            | crate::program::AffectedPlayers::OpponentsOf(_)
            | crate::program::AffectedPlayers::EachPlayerExcept(_) => true,
            crate::program::AffectedPlayers::BoundSlot(_) => false,
        }
    }

    fn collector_source_objects(
        &self,
        current: &EvaluatedCharacteristics,
        player: SeatId,
        count: &RulesInteger,
    ) -> Result<Vec<(SeatId, ObjectId)>, EffectError> {
        if *count <= 1.into() {
            return Ok(Vec::new());
        }
        let opponents = self.opponents_of(player)?;
        let mut out = Vec::new();
        for perm in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            if !opponents.contains(&ctrl) {
                continue;
            }
            if perm.has_battlefield_rule(|rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticContinuousAbility::DrawRule {
                        rule: crate::characteristics::StaticDrawRule::SplitOpponentsMultipleDraw,
                        ..
                    }
                )
            }) {
                out.push((ctrl, perm.object));
            }
        }
        Ok(out)
    }

    fn abundance_source_objects(
        &self,
        current: &EvaluatedCharacteristics,
        player: SeatId,
    ) -> Vec<ObjectId> {
        current
            .objects
            .values()
            .filter(|p| {
                p.zone == ObjectZone::Battlefield
                    && p.controller == Some(player)
                    && p.has_battlefield_rule(|rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticContinuousAbility::DrawRule {
                                rule: crate::characteristics::StaticDrawRule::ReplaceWithLandKind,
                                ..
                            }
                        )
                    })
            })
            .map(|p| p.object)
            .collect()
    }

    fn apply_single_draw_modifier(
        count: &RulesInteger,
        add: i64,
        multiply: u8,
        skip_first_draw_step: bool,
        is_first_draw_step: bool,
    ) -> RulesInteger {
        if skip_first_draw_step && is_first_draw_step {
            if *count <= 1.into() {
                return count.clone();
            }
            let mut rest = count.minus(&1.into());
            if add != 0 {
                rest = rest.plus(&RulesInteger::from(add)).max(0.into());
            }
            if multiply > 1 {
                rest = rest.times(&RulesInteger::from(i64::from(multiply)));
            }
            return rest.plus(&1.into());
        }
        let mut out = count.clone();
        if add != 0 {
            out = out.plus(&RulesInteger::from(add)).max(0.into());
        }
        if multiply > 1 {
            out = out.times(&RulesInteger::from(i64::from(multiply)));
        }
        out
    }

    fn collect_draw_amount_modifiers(
        &self,
        current: &EvaluatedCharacteristics,
        player: SeatId,
        count: &RulesInteger,
        origin: DrawOrigin,
        applied: &BTreeSet<(ObjectId, crate::characteristics::StaticAbilityId)>,
    ) -> Result<Vec<DrawAmountModifier>, EffectError> {
        let hand_empty = self
            .window
            .cards()
            .iter()
            .all(|obj| obj.zone() != ObjectZone::Hand(player));
        let is_first_draw_step = matches!(origin, DrawOrigin::Turn { .. });
        let opponents = self.opponents_of(player)?;
        let mut out = Vec::new();
        for perm in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(perm_ctrl) = perm.controller else {
                continue;
            };
            for ability in perm.active_battlefield_rules() {
                let key = (perm.object, ability.id());
                if applied.contains(&key) {
                    continue;
                }
                match ability {
                    crate::characteristics::StaticContinuousAbility::DrawRule {
                        id,
                        rule:
                            crate::characteristics::StaticDrawRule::ModifyDraw {
                                add,
                                multiply,
                                skip_first_draw_step,
                                require_empty_hand,
                            },
                    } if perm_ctrl == player => {
                        if *require_empty_hand && !hand_empty {
                            continue;
                        }
                        if *skip_first_draw_step && is_first_draw_step && *count <= 1.into() {
                            continue;
                        }
                        if *add != 0 || *multiply > 1 {
                            out.push((
                                perm.object,
                                *id,
                                i64::from(*add),
                                *multiply,
                                *skip_first_draw_step,
                            ));
                        }
                    }
                    crate::characteristics::StaticContinuousAbility::EventReplacement {
                        id,
                        event:
                            event @ (crate::characteristics::ReplaceableEvent::Draw { .. }
                            | crate::characteristics::ReplaceableEvent::DrawFiltered { .. }),
                        condition,
                        action:
                            crate::characteristics::StaticReplacementAction::ModifyAmount {
                                add,
                                multiply,
                            },
                    } => {
                        let rel = match event {
                            crate::characteristics::ReplaceableEvent::Draw { player: rel } => rel,
                            crate::characteristics::ReplaceableEvent::DrawFiltered {
                                player: rel,
                                except_first_in_draw_step,
                                only_first_each_turn,
                                only_on_opponent_turn,
                            } => {
                                let draws_so_far = self
                                    .cards_drawn_this_turn
                                    .get(&player)
                                    .cloned()
                                    .unwrap_or_else(|| 0.into());
                                let is_first = !draws_so_far.is_positive();
                                if *except_first_in_draw_step && *only_first_each_turn {
                                    let extra_so_far = self
                                        .extra_draws_this_turn
                                        .get(&player)
                                        .cloned()
                                        .unwrap_or_else(|| 0.into());
                                    if extra_so_far.is_positive()
                                        || (is_first_draw_step && *count <= 1.into())
                                        || (*only_on_opponent_turn
                                            && !opponents.contains(&self.window.active_player()))
                                    {
                                        continue;
                                    }
                                } else if (*except_first_in_draw_step && is_first_draw_step)
                                    || (*only_first_each_turn && !is_first)
                                    || (*only_on_opponent_turn
                                        && !opponents.contains(&self.window.active_player()))
                                {
                                    continue;
                                }
                                rel
                            }
                            _ => continue,
                        };
                        let applies = match rel {
                            crate::program::AffectedPlayers::BoundSlot(_) => false,
                            crate::program::AffectedPlayers::One(
                                crate::program::ResolvingPlayer::Controller,
                            ) => player == perm_ctrl,
                            crate::program::AffectedPlayers::EachOpponent
                            | crate::program::AffectedPlayers::EachOtherPlayer => {
                                opponents.contains(&perm_ctrl)
                            }
                            crate::program::AffectedPlayers::YourTeam => {
                                crate::variants::are_teammates(&self.seat_teams, perm_ctrl, player)
                            }
                            crate::program::AffectedPlayers::StonedPlayers => {
                                self.is_player_stoned(player)
                            }
                            crate::program::AffectedPlayers::EachPlayer
                            | crate::program::AffectedPlayers::One(_)
                            | crate::program::AffectedPlayers::OpponentsOf(_)
                            | crate::program::AffectedPlayers::EachPlayerExcept(_) => true,
                        };
                        if !applies {
                            continue;
                        }
                        let cond_ok = condition.as_deref().is_none_or(|cond| {
                            self.eval_static_source_condition_at(
                                current,
                                cond,
                                Some(perm.object),
                                perm_ctrl,
                                Some(player),
                            )
                        });
                        if !cond_ok {
                            continue;
                        }
                        let ctx = crate::characteristics::WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &current.objects,
                            source: perm.object,
                            controller: perm_ctrl,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: None,
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        let add_val = crate::characteristics::eval_world_value_expr(&ctx, add)
                            .to_usize()
                            .map(|u| i64::try_from(u).unwrap_or(i64::MAX))
                            .unwrap_or(0);
                        if add_val != 0 || *multiply > 1 {
                            let skip_first = matches!(
                                event,
                                crate::characteristics::ReplaceableEvent::DrawFiltered {
                                    except_first_in_draw_step: true,
                                    ..
                                }
                            );
                            out.push((perm.object, *id, add_val, *multiply, skip_first));
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(out)
    }

    fn find_exile_drawn_rule(
        &self,
        current: &EvaluatedCharacteristics,
        player: SeatId,
    ) -> Option<(ObjectId, bool, bool)> {
        for perm in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::DrawRule {
                    rule:
                        crate::characteristics::StaticDrawRule::ExileDrawn {
                            player: affected,
                            from_opponent_library,
                            face_down,
                        },
                    ..
                } = ab
                    && self.draw_rule_applies(affected, ctrl, player)
                {
                    return Some((perm.object, *from_opponent_library, *face_down));
                }
            }
        }
        None
    }

    fn find_optional_skip_draw_rule(
        &self,
        current: &EvaluatedCharacteristics,
        player: SeatId,
        declined: &BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
    ) -> Option<(ObjectId, crate::characteristics::StaticAbilityId)> {
        for perm in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::DrawRule {
                    id,
                    rule:
                        crate::characteristics::StaticDrawRule::OptionalSkipDraw { player: affected },
                } = ab
                    && !declined.contains(&(Some(perm.object), *id))
                    && self.draw_rule_applies(affected, ctrl, player)
                {
                    return Some((perm.object, *id));
                }
            }
        }
        None
    }

    fn find_draw_from_exiled_pile_rule(
        &self,
        current: &EvaluatedCharacteristics,
        player: SeatId,
        declined: &BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
    ) -> Option<(ObjectId, crate::characteristics::StaticAbilityId)> {
        for perm in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::DrawRule {
                    id,
                    rule:
                        crate::characteristics::StaticDrawRule::DrawFromExiledPile { player: affected },
                } = ab
                    && !declined.contains(&(Some(perm.object), *id))
                    && self.draw_rule_applies(affected, ctrl, player)
                {
                    return Some((perm.object, *id));
                }
            }
        }
        None
    }

    fn find_reveal_opponent_pay_life_rule(
        &self,
        current: &EvaluatedCharacteristics,
        player: SeatId,
        declined: &BTreeSet<(Option<ObjectId>, crate::characteristics::StaticAbilityId)>,
    ) -> Option<(ObjectId, crate::characteristics::StaticAbilityId, u8)> {
        for perm in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::DrawRule {
                    id,
                    rule:
                        crate::characteristics::StaticDrawRule::RevealOptionalOpponentPayLife {
                            player: affected,
                            life_cost,
                        },
                } = ab
                    && !declined.contains(&(Some(perm.object), *id))
                    && self.draw_rule_applies(affected, ctrl, player)
                {
                    return Some((perm.object, *id, *life_cost));
                }
            }
        }
        None
    }

    fn has_reveal_first_card_drawn(&self, player: SeatId) -> bool {
        let Ok(current) = self.evaluated_characteristics() else {
            return false;
        };
        current.controlled_rules(player, |rule| {
            matches!(
                rule,
                crate::characteristics::StaticContinuousAbility::DrawRule {
                    rule: crate::characteristics::StaticDrawRule::RevealFirstCardDrawn { .. },
                    ..
                }
            )
        }) > 0
            || self.temporary_rules.iter().any(|active| {
                active.controller == player
                    && self.active_temporary_static(active, &current).is_some_and(|rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticContinuousAbility::DrawRule {
                                rule: crate::characteristics::StaticDrawRule::RevealFirstCardDrawn { .. },
                                ..
                            }
                        )
                    })
            })
    }
    pub(super) fn miracle_cost_for_card(
        &self,
        owner: SeatId,
        card: ObjectId,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<crate::mana::ManaCost> {
        if let Some(m) = self.copiable_program(card).and_then(|p| p.miracle.as_ref()) {
            return Some(m.mana.clone());
        }
        let card_view = evaluated.get(card)?;
        let base_cost = self
            .copiable_program(card)
            .and_then(|p| p.printed_mana_cost().cloned())
            .unwrap_or_else(crate::mana::ManaCost::free);
        let excluded = BTreeSet::new();
        for perm in evaluated.objects.values() {
            if perm.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(p_ctrl) = perm.controller else {
                continue;
            };
            for rule in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::GrantSpellAbility {
                            any_player,
                            matching,
                            grant,
                        },
                    ..
                } = rule
                    && let crate::characteristics::GrantedSpellKeyword::Miracle(cost_opt) =
                        grant.as_ref()
                    && (*any_player || p_ctrl == owner)
                    && self.matches_object_filter(
                        matching.object,
                        card_view,
                        p_ctrl,
                        Some(perm.object),
                        &excluded,
                        evaluated,
                    )
                {
                    return Some(cost_opt.clone().unwrap_or_else(|| base_cost.clone()));
                }
            }
        }
        None
    }
    fn offer_miracle(&self, player: SeatId, work: &mut DrawReplacement) -> Option<EffectDecision> {
        if matches!(work.origin, DrawOrigin::Opening)
            || self.cards_drawn_this_turn.contains_key(&player)
        {
            return None;
        }
        let &card = self.window.cards().library(player).first()?;
        let has_miracle = self
            .evaluated_characteristics()
            .ok()
            .and_then(|ev| self.miracle_cost_for_card(player, card, &ev))
            .is_some();
        if !has_miracle && !self.has_reveal_first_card_drawn(player) {
            return None;
        }
        work.miracle = Some(card);
        Some(work.prompt(
            self.revision,
            player,
            DrawReplacementDomain::Miracle { card },
        ))
    }

    fn try_splice_draw_replacement_library_search(
        &mut self,
        rep: &event_replacement::EventBodyReplacement,
        player: SeatId,
        is_final_draw: bool,
    ) -> Result<bool, EffectError> {
        if !is_final_draw {
            return Ok(false);
        }
        let mut found_filter: Option<Box<crate::program::LibrarySearch>> = None;
        let mut saw_shuffle = false;
        for ins in &rep.body.instructions {
            match ins {
                crate::program::Instruction::SearchLibrary { filter } if found_filter.is_none() => {
                    found_filter = Some(filter.clone());
                }
                crate::program::Instruction::ZoneOp(spec)
                    if found_filter.is_none()
                        && matches!(spec.destination, crate::toolbox::ZoneDest::Hand)
                        && spec.shuffle_library.is_some()
                        && let crate::toolbox::ObjectQuery::ZoneScan {
                            zone: crate::toolbox::QueryZone::Library(_),
                            filter,
                            slice: crate::toolbox::QuerySlice::All,
                        } = &spec.source
                        && let crate::toolbox::ZoneSelection::Prompt { max, .. } =
                            &spec.selection
                        && let crate::program::ValueExpr::Literal(max_val) = max.as_ref()
                        && let Some(max_u8) = max_val
                            .to_usize()
                            .and_then(|n| u8::try_from(n).ok())
                            .filter(|&n| n >= 1) =>
                {
                    found_filter = Some(Box::new(crate::program::LibrarySearch {
                        searcher: crate::program::ResolvingPlayer::Controller,
                        source: crate::program::SearchSource::OwnLibrary,
                        matcher: crate::program::SearchCardMatcher::Filtered(filter.clone()),
                        mana_value: None,
                        count: crate::program::SearchCount::UpTo(max_u8),
                        pair_constraint: None,
                        destination: crate::program::SearchDestination::Hand,
                        reveal: false,
                        shuffle: true,
                        conjunctive_slots: Vec::new(),
                    }));
                }
                crate::program::Instruction::ZoneOp(spec)
                    if matches!(spec.destination, crate::toolbox::ZoneDest::None) =>
                {
                    if spec.shuffle_library.is_some() {
                        saw_shuffle = true;
                    }
                }
                crate::program::Instruction::BindEnv { .. } => {}
                _ => return Ok(false),
            }
        }
        let Some(mut resolved_filter) = found_filter else {
            return Ok(false);
        };
        let Some(entry) = self.window.resolving() else {
            return Ok(false);
        };
        let Some(cursor) = self.resolution_cursor() else {
            return Ok(false);
        };
        let entry_id = entry.id();
        if player != entry.controller() {
            return Ok(false);
        }
        let cursor_idx = cursor.instruction;
        let Some(current_op) = self
            .stack_body(entry_id)
            .and_then(|b| b.instructions.get(cursor_idx).cloned())
        else {
            return Ok(false);
        };
        resolved_filter.searcher = crate::program::ResolvingPlayer::Controller;
        if saw_shuffle {
            resolved_filter.shuffle = true;
        }
        self.splice_replacing_current(
            entry_id,
            cursor_idx,
            &[
                current_op,
                crate::program::Instruction::SearchLibrary {
                    filter: resolved_filter,
                },
            ],
        )?;
        Ok(true)
    }

    fn dredge_value_for_graveyard_card(
        &self,
        current: &EvaluatedCharacteristics,
        player: SeatId,
        card_id: ObjectId,
    ) -> Option<u8> {
        let obj = self.window.cards().get(card_id)?;
        if obj.zone() != ObjectZone::Graveyard(player) || obj.card_id().is_none() {
            return None;
        }
        if let Some(n) = self.copiable_program(card_id).and_then(|p| p.dredge)
            && n > 0
        {
            return Some(n);
        }
        let card_view = current.get(card_id)?;
        let excluded = BTreeSet::new();
        for perm in current
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            for ab in perm.active_battlefield_rules() {
                if let crate::characteristics::StaticContinuousAbility::CastPermission {
                    permission:
                        crate::characteristics::CastPermissionRule::GrantSpellAbility {
                            any_player,
                            matching,
                            grant,
                        },
                    ..
                } = ab
                    && (*any_player || perm.controller == Some(player))
                    && matches!(
                        matching.cast_zone,
                        crate::program::SpellCastZoneFilter::Any
                            | crate::program::SpellCastZoneFilter::Graveyard
                    )
                    && let crate::characteristics::GrantedSpellKeyword::Dredge(n) = *grant.as_ref()
                    && n > 0
                    && self.matches_object_filter(
                        matching.object,
                        card_view,
                        player,
                        Some(perm.object),
                        &excluded,
                        current,
                    )
                {
                    return Some(n);
                }
            }
        }
        None
    }

    fn dredge_candidates(
        &self,
        current: &EvaluatedCharacteristics,
        player: SeatId,
    ) -> Vec<ObjectId> {
        let lib_len = self.window.cards().library(player).len();
        let mut out: Vec<ObjectId> = self
            .window
            .cards()
            .iter()
            .filter(|c| c.zone() == ObjectZone::Graveyard(player) && c.card_id().is_some())
            .filter_map(|c| {
                let n = self.dredge_value_for_graveyard_card(current, player, c.id())?;
                (lib_len >= usize::from(n)).then_some(c.id())
            })
            .collect();
        out.sort();
        out
    }

    fn revealed_draw_batch(
        &self,
        cause: EventCause,
        object: ObjectId,
    ) -> Result<ZoneReplacementBatch, EffectError> {
        self.begin_zone_replacements(zone_replacement::AuthorizedZoneBatch {
            cause,
            action: ZoneActionKind::EffectLookToHand,
            intents: vec![zone_replacement::ZoneMoveIntent {
                before: object,
                reason: ZoneReason::LookTopToHand,
            }],
        })
    }
}
