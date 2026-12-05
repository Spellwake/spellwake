//! Execution engine for the Universal Rules Toolbox primitives.

pub(in crate::effects) mod eval;
mod life_damage;
mod mutate;
mod prompt;
mod stack_op;
mod zone_op;

use super::progress_rules::{RuleStepContext, StepOutcome};
use super::*;
use crate::{
    characteristics::StaticContinuousAbility,
    emblem::EmblemDefinition,
    occurrence::{EventCause, RulesOccurrence},
    program::{Instruction, TemporaryRuleKind},
    stack_window::StackEntry,
    toolbox::{
        ApplyContinuousSpec, ChoiceRecord, ExecValue, PromptChoiceFrame, SideDeckOpKind,
        SideDeckOpSpec, StateTrackOp, StateTrackValue,
    },
};
use std::collections::{BTreeMap, BTreeSet};

impl EffectWindow {
    /// Read-only access to the generic object metadata tag and partition store.
    #[must_use]
    pub fn object_tags(&self) -> &crate::toolbox::ObjectTagStore {
        &self.object_tags
    }

    pub(crate) fn object_tags_mut(&mut self) -> &mut crate::toolbox::ObjectTagStore {
        &mut self.object_tags
    }

    /// Read-only access to the generic state-track store.
    #[must_use]
    pub fn state_tracks(&self) -> &crate::toolbox::StateTrackStore {
        &self.state_tracks
    }

    /// Read-only access to the generic supplemental side-deck store.
    #[must_use]
    pub fn side_decks(&self) -> &crate::toolbox::SideDeckStore {
        &self.side_decks
    }

    /// Mutable access to install supplemental side-decks during setup/tests.
    pub fn side_decks_mut(&mut self) -> &mut crate::toolbox::SideDeckStore {
        &mut self.side_decks
    }

    pub(crate) fn put_ability_sticker_row(
        &mut self,
        object: ObjectId,
        row: crate::program::StickerAbilityRow,
    ) {
        self.characteristics
            .ability_stickers
            .entry(object)
            .or_default()
            .push(row);
    }

    pub(crate) fn put_name_sticker(&mut self, object: ObjectId, name: String) {
        self.characteristics
            .name_stickers
            .entry(object)
            .or_default()
            .push(name);
    }

    pub(crate) fn put_pt_sticker(&mut self, object: ObjectId, power: i64, toughness: i64) {
        self.characteristics
            .pt_stickers
            .entry(object)
            .or_default()
            .push((power, toughness));
        self.object_tags.set(
            object,
            crate::toolbox::TagKey::Label("sticker:power_toughness".to_owned()),
            crate::toolbox::TagValue::Text(format!("{power}/{toughness}")),
        );
        self.object_tags.set(
            object,
            crate::toolbox::TagKey::Label("STICKERED".to_owned()),
            crate::toolbox::TagValue::Flag(true),
        );
    }

    pub(crate) fn note_draft_number(&mut self, seat: SeatId, card_name: String, number: u32) {
        let entry = self
            .characteristics
            .noted_draft_numbers
            .entry((seat, card_name.clone()))
            .or_insert(0);
        if number > *entry {
            *entry = number;
        }
        let best = *entry;
        self.state_tracks.set(
            crate::toolbox::StateTrackKey::Player(seat, format!("draft_noted_max:{card_name}")),
            crate::toolbox::StateTrackValue::Int(RulesInteger::from(i64::from(best))),
        );
    }

    pub(crate) fn record_draft_removed_card(
        &mut self,
        seat: SeatId,
        card_name: String,
        keywords: &[crate::characteristics::KeywordAbility],
    ) {
        let count_key = format!("draft_removed_count:{card_name}");
        let one = RulesInteger::from(1);
        self.state_tracks.add_int(
            crate::toolbox::StateTrackKey::Player(seat, count_key.clone()),
            &one,
        );
        self.characteristics
            .add_player_state_track_int(seat, count_key, &one);
        for &kw in keywords {
            let kw_key = format!("draft_removed_kw:{card_name}:{kw:?}");
            self.state_tracks.set(
                crate::toolbox::StateTrackKey::Player(seat, kw_key.clone()),
                crate::toolbox::StateTrackValue::Int(one.clone()),
            );
            self.characteristics
                .add_player_state_track_int(seat, kw_key, &one);
        }
    }

    pub(crate) fn record_draft_guess_correct(&mut self, seat: SeatId, card_name: String) {
        let key = format!("draft_guessed:{card_name}");
        let one = RulesInteger::from(1);
        self.state_tracks.set(
            crate::toolbox::StateTrackKey::Player(seat, key.clone()),
            crate::toolbox::StateTrackValue::Int(one.clone()),
        );
        self.characteristics
            .add_player_state_track_int(seat, key, &one);
    }

    pub(crate) fn note_draft_creature_type(
        &mut self,
        seat: SeatId,
        card_name: String,
        creature_type: spellwake_contracts::creature_types::CreatureTypeId,
    ) {
        self.characteristics
            .noted_draft_creature_types
            .entry((seat, card_name))
            .or_default()
            .insert(creature_type);
    }

    pub(crate) fn note_draft_player(
        &mut self,
        seat: SeatId,
        card_name: String,
        noted_seat: SeatId,
    ) {
        self.characteristics
            .noted_draft_players
            .entry((seat, card_name))
            .or_default()
            .insert(noted_seat);
    }

    pub(crate) fn note_draft_card_name(
        &mut self,
        seat: SeatId,
        card_name: String,
        noted_card_name: String,
    ) {
        self.characteristics
            .noted_draft_card_names
            .entry((seat, card_name))
            .or_default()
            .insert(noted_card_name);
    }

    pub(crate) fn note_draft_colors(
        &mut self,
        seat: SeatId,
        card_name: String,
        colors: BTreeSet<ManaType>,
    ) {
        self.characteristics
            .noted_draft_colors
            .entry((seat, card_name))
            .or_default()
            .extend(colors);
    }

    pub(crate) fn note_draft_exiled_card(
        &mut self,
        seat: SeatId,
        card_name: String,
        exiled_card: ObjectId,
    ) {
        self.characteristics
            .noted_draft_exiled_cards
            .entry((seat, card_name))
            .or_default()
            .insert(exiled_card);
    }

    pub(crate) fn set_circled_colors(&mut self, object: ObjectId, colors: BTreeSet<ManaType>) {
        self.circled_colors.insert(object, colors);
    }

    /// Read-only access to the recorded interactive choice history.
    #[must_use]
    pub fn choice_history(&self) -> &[ChoiceRecord] {
        &self.choice_history
    }

    fn execute_apply_continuous(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        spec: &ApplyContinuousSpec,
    ) -> Result<StepOutcome, EffectError> {
        use crate::toolbox::ContinuousPayload;
        let controller = entry.controller();
        let source_object = self.entry_source_object(Some(entry));
        if let Some(cond) = &spec.condition
            && !self.eval_condition_expr_at(
                controller,
                Some(entry),
                cond,
                self.resolution_cursor(),
            )?
        {
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }

        if let Some(emblem_players) = &spec.as_emblem {
            let mut definition = match &spec.payload {
                ContinuousPayload::Emblem(def) => (**def).clone(),
                ContinuousPayload::Static(rule) => {
                    let label = spec
                        .emblem_label
                        .clone()
                        .unwrap_or_else(|| "Emblem".to_owned());
                    EmblemDefinition::Authored {
                        label,
                        continuous: vec![(**rule).clone()],
                        static_conditions: std::collections::BTreeMap::new(),
                        triggered: Vec::new(),
                        activated: Vec::new(),
                    }
                }
                _ => return Err(EffectError::InconsistentProgram),
            };
            if let Some(chosen_ct) = self.resolution_cursor().and_then(|c| {
                c.values
                    .get(&crate::program::CreatureTypeSlot::new(0))
                    .copied()
            }) && let EmblemDefinition::Authored { continuous, .. } = &mut definition
            {
                for ability in continuous.iter_mut() {
                    if let crate::characteristics::StaticContinuousAbility::Battlefield {
                        selector,
                        ..
                    } = ability
                        && selector.matches_source_entry_type
                    {
                        selector.matches_source_entry_type = false;
                        selector.creature_subtype = Some(chosen_ct);
                    }
                }
            }
            let seats = self.eval_player_selector_at(
                controller,
                Some(entry),
                emblem_players,
                self.resolution_cursor(),
            )?;
            if !seats.is_empty() {
                let before = self.rules_snapshot(None)?;
                let mut created = Vec::new();
                for seat in seats {
                    if let EmblemDefinition::Authored { label, .. } = &definition
                        && label.starts_with("Paradigm: ")
                        && self.characteristics.emblems.values().any(|e| {
                            e.controller == seat
                                && matches!(&e.definition, EmblemDefinition::Authored { label: existing, .. } if existing.as_str() == label.as_str())
                        })
                    {
                        continue;
                    }
                    let emblem = self
                        .characteristics
                        .create_emblem(seat, definition.clone())?;
                    created.push(crate::occurrence::RulesOccurrence::EmblemCreated { emblem });
                }
                self.emit_from(
                    crate::occurrence::EventCause::Instruction {
                        entry: entry.id(),
                        instruction: index,
                    },
                    &before,
                    None,
                    ctx.append,
                    |_, _, _| Ok(created),
                )?;
            }
            self.advance_instruction()?;
            return Ok(StepOutcome::Continue);
        }

        let locked_objects: Option<BTreeSet<ObjectId>> = match &spec.selector {
            Some(q) => Some(
                self.eval_object_query_at(controller, Some(entry), q, self.resolution_cursor())?
                    .into_iter()
                    .collect(),
            ),
            None => None,
        };
        if let Some(objects) = &locked_objects
            && let Some(cursor) = self.resolution_cursor_mut()
        {
            cursor.env.bind(
                crate::toolbox::BindingId::LAST_CONTINUOUS_AFFECTED,
                crate::toolbox::ExecValue::Objects(objects.iter().copied().collect()),
            );
        }

        match &spec.payload {
            ContinuousPayload::Static(rule) => {
                let Some(resolved_dur) = self.resolve_duration(entry, spec.duration.clone())?
                else {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                };
                if matches!(rule.as_ref(), StaticContinuousAbility::Battlefield { .. }) {
                    let mut materialized = (**rule).clone();
                    if let StaticContinuousAbility::Battlefield { parts, .. } = &mut materialized {
                        for part in &mut parts.0 {
                            if let crate::characteristics::StaticPart::CombatDeclarationTax(tax) =
                                part
                            {
                                if let Some(expr) = tax.generic_mana.as_ref()
                                    && expr.is_chosen_x()
                                {
                                    let v = self.resolve_value_expr(controller, expr)?;
                                    tax.generic_mana = Some(ValueExpr::Literal(v));
                                }
                                if let Some(expr) = tax.life.as_ref()
                                    && expr.is_chosen_x()
                                {
                                    let v = self.resolve_value_expr(controller, expr)?;
                                    tax.life = Some(ValueExpr::Literal(v));
                                }
                            }
                        }
                    }
                    self.characteristics.add_temporary_static_locked(
                        controller,
                        source_object,
                        resolved_dur.clone(),
                        materialized,
                        locked_objects,
                    )?;
                } else if locked_objects.as_ref().is_some_and(BTreeSet::is_empty) {
                    // Selector was explicitly bound to specific objects but resolved to none;
                    // do not register an unfiltered temporary static rule.
                } else {
                    let id = self.next_temp_rule_id;
                    self.next_temp_rule_id = self.next_temp_rule_id.saturating_add(1);
                    let rule_kind = TemporaryRuleKind::TemporaryStatic {
                        ability: rule.clone(),
                        condition: None,
                        one_shot: spec.one_shot,
                        players: None,
                    };
                    let bound_target = self
                        .instruction_target(entry)
                        .ok()
                        .map(|t| t.choice().target);
                    let second_bound_target =
                        entry.targets().targets().get(1).map(|t| t.choice().target);
                    let source_damage = self.resolution_damage_source(entry).ok();
                    let mut resolved_players = BTreeSet::new();
                    if let crate::characteristics::StaticContinuousAbility::EventReplacement {
                        event:
                            crate::characteristics::ReplaceableEvent::LifeGain {
                                player: crate::program::AffectedPlayers::One(rp),
                            }
                            | crate::characteristics::ReplaceableEvent::LifeLoss {
                                player: crate::program::AffectedPlayers::One(rp),
                            },
                        ..
                    } = rule.as_ref()
                        && let Some(tref) = bound_target
                    {
                        match (rp, tref) {
                            (
                                crate::program::ResolvingPlayer::TargetPlayer
                                | crate::program::ResolvingPlayer::TargetController,
                                TargetRef::Player(tp),
                            ) => {
                                resolved_players.insert(tp);
                            }
                            (
                                crate::program::ResolvingPlayer::TargetController,
                                TargetRef::Object(obj),
                            ) => {
                                if let Some(ctrl) = self
                                    .evaluated_characteristics()?
                                    .get(obj)
                                    .and_then(|v| v.controller)
                                {
                                    resolved_players.insert(ctrl);
                                }
                            }
                            _ => {}
                        }
                    }
                    if matches!(
                        rule_kind,
                        crate::program::TemporaryRuleKind::TemporaryStatic { .. }
                    ) && let Some(src_id) = source_object
                        && !self.departed_reflexive_sources.contains_key(&src_id)
                        && let Ok(snap) = self.rules_snapshot(None)
                        && let Some(app) = snap.view().appearance(src_id)
                    {
                        self.departed_reflexive_sources.insert(src_id, app);
                    }
                    self.temporary_rules.push(super::ActiveTemporaryRule {
                        id,
                        controller,
                        source_object,
                        source_damage,
                        source_entry: Some(entry.id()),
                        rule: rule_kind,
                        duration: resolved_dur.clone(),
                        resolved_players,
                        resolved_objects: locked_objects.unwrap_or_default(),
                        target: bound_target,
                        second_target: second_bound_target,
                        consumed: false,
                        spell_cast_baselines: BTreeMap::new(),
                        chosen_card_name: None,
                    });
                }
            }
            ContinuousPayload::TemporaryRule(rule_kind) => {
                if let TemporaryRuleKind::PreventDamageShield {
                    source_chosen_object: true,
                    source,
                    ..
                } = rule_kind.as_ref()
                    && self
                        .resolution_cursor()
                        .and_then(|c| c.chosen_damage_source)
                        .is_none()
                {
                    let filter = match source {
                        Some(f) => crate::damage::DamageSourceChoiceFilter::Matching(Box::new(*f)),
                        None => crate::damage::DamageSourceChoiceFilter::Any,
                    };
                    let sources =
                        self.legal_damage_sources(&filter, entry.controller(), source_object)?;
                    if !sources.is_empty() {
                        let frame = EffectDecision::DamageSourceChoice(
                            crate::effects::DamageSourceChoiceFrame {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: entry.controller(),
                                sources,
                            },
                        );
                        return Ok(StepOutcome::Pending(frame));
                    }
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                self.install_temporary_rule(
                    entry,
                    index,
                    (**rule_kind).clone(),
                    spec.duration.clone(),
                    locked_objects,
                )?;
            }
            ContinuousPayload::ResolvedParts(parts_spec) => {
                let affected = locked_objects.unwrap_or_default();
                if !affected.is_empty() {
                    let chosen_player_seat = spec
                        .record_chosen_player
                        .as_ref()
                        .and_then(|sel| {
                            self.eval_player_selector_at(
                                controller,
                                Some(entry),
                                sel,
                                self.resolution_cursor(),
                            )
                            .ok()
                        })
                        .and_then(|seats| seats.into_iter().next());
                    let locals = self
                        .resolution_state()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .locals()
                        .clone();
                    for obj_id in affected {
                        if let Some(seat) = chosen_player_seat {
                            self.characteristics
                                .entry_player_choices
                                .insert(obj_id, seat);
                        }
                        let Some(card) = self.window.cards().get(obj_id).filter(|c| {
                            matches!(c.zone(), ObjectZone::Battlefield | ObjectZone::Stack)
                        }) else {
                            continue;
                        };
                        let owner = card.owner();
                        let parts = self.materialize_resolved_parts(
                            entry,
                            parts_spec,
                            &locals,
                            owner,
                            source_object,
                        )?;
                        if parts.0.is_empty() {
                            continue;
                        }
                        self.modify_objects_for_duration(
                            entry,
                            index,
                            [obj_id].into(),
                            parts,
                            spec.duration.clone(),
                            ctx.append,
                        )?;
                    }
                }
            }
            ContinuousPayload::DynamicBoost {
                power,
                toughness,
                keywords,
                suppress_keywords,
            } => {
                let affected = locked_objects.unwrap_or_default();
                if !affected.is_empty() {
                    let dp = self.resolve_value_expr_with_source(
                        controller,
                        power,
                        self.resolution_cursor(),
                        source_object,
                    )?;
                    let dt = self.resolve_value_expr_with_source(
                        controller,
                        toughness,
                        self.resolution_cursor(),
                        source_object,
                    )?;
                    let mut parts = Vec::new();
                    if dp != RulesInteger::from(0) || dt != RulesInteger::from(0) {
                        parts.push(crate::characteristics::ResolvedPart::ModifyPT(
                            crate::characteristics::PowerToughness {
                                power: dp,
                                toughness: dt,
                            },
                        ));
                    }
                    if !keywords.is_empty() || !suppress_keywords.is_empty() {
                        parts.push(crate::characteristics::ResolvedPart::Abilities(
                            crate::characteristics::AbilityChange {
                                granted_keywords: keywords.clone(),
                                suppressed_keywords: suppress_keywords.clone(),
                                ..Default::default()
                            },
                        ));
                    }
                    if !parts.is_empty() {
                        self.modify_objects_for_duration(
                            entry,
                            index,
                            affected,
                            crate::characteristics::ResolvedParts(parts),
                            spec.duration.clone(),
                            ctx.append,
                        )?;
                    }
                }
            }
            ContinuousPayload::ScalePt {
                power,
                toughness,
                factor,
            } => {
                if let Some(resolved_dur) = self.resolve_duration(entry, spec.duration.clone())? {
                    let affected = locked_objects.unwrap_or_default();
                    let evaluated = self.evaluated_characteristics()?;
                    let mult: RulesInteger = i64::from(factor.saturating_sub(1)).into();
                    for object in affected {
                        if let Some(pt) = evaluated
                            .get(object)
                            .filter(|o| o.zone == ObjectZone::Battlefield)
                            .and_then(|o| o.power_toughness.clone())
                        {
                            let dp = if *power {
                                pt.derived.power.times(&mult)
                            } else {
                                0.into()
                            };
                            let dt = if *toughness {
                                pt.derived.toughness.times(&mult)
                            } else {
                                0.into()
                            };
                            self.modify_objects_for_duration(
                                entry,
                                index,
                                [object].into(),
                                crate::characteristics::ResolvedParts(vec![
                                    crate::characteristics::ResolvedPart::ModifyPT(
                                        crate::characteristics::PowerToughness {
                                            power: dp,
                                            toughness: dt,
                                        },
                                    ),
                                ]),
                                resolved_dur.clone(),
                                ctx.append,
                            )?;
                        }
                    }
                }
            }
            ContinuousPayload::OrderedIndexBoost {
                binding,
                power,
                toughness,
            } => {
                if let Some(resolved_dur) = self.resolve_duration(entry, spec.duration.clone())? {
                    let ordered: Vec<ObjectId> = self
                        .resolution_cursor()
                        .map(|cur| cur.env.objects(*binding).to_vec())
                        .unwrap_or_default();
                    let evaluated = self.evaluated_characteristics()?;
                    for (pos, object) in ordered.into_iter().enumerate() {
                        if pos == 0 {
                            continue;
                        }
                        if !evaluated
                            .get(object)
                            .is_some_and(|o| o.zone == ObjectZone::Battlefield)
                        {
                            continue;
                        }
                        let scale = RulesInteger::from_usize(pos);
                        let dp = power.times(&scale);
                        let dt = toughness.times(&scale);
                        if dp == RulesInteger::from(0) && dt == RulesInteger::from(0) {
                            continue;
                        }
                        self.modify_objects_for_duration(
                            entry,
                            index,
                            [object].into(),
                            crate::characteristics::ResolvedParts(vec![
                                crate::characteristics::ResolvedPart::ModifyPT(
                                    crate::characteristics::PowerToughness {
                                        power: dp,
                                        toughness: dt,
                                    },
                                ),
                            ]),
                            resolved_dur.clone(),
                            ctx.append,
                        )?;
                    }
                }
            }
            ContinuousPayload::RotateControl {
                from_left,
                direction_binding,
            } => {
                if let Some(resolved_dur) = self.resolve_duration(entry, spec.duration.clone())? {
                    let effective_from_left = direction_binding
                        .and_then(|slot| {
                            self.resolution_cursor()
                                .and_then(|cur| cur.env.get(slot))
                                .and_then(|v| match v {
                                    crate::toolbox::ExecValue::OptionIndex(0) => Some(true),
                                    crate::toolbox::ExecValue::OptionIndex(1) => Some(false),
                                    _ => None,
                                })
                        })
                        .unwrap_or(*from_left);
                    let selected = match &spec.selector {
                        Some(query) => self.eval_object_query_at(
                            controller,
                            Some(entry),
                            query,
                            self.resolution_cursor(),
                        )?,
                        None => Vec::new(),
                    };
                    let evaluated = self.evaluated_characteristics()?;
                    // Snapshot all current controllers before applying any control change so the
                    // rotation is simultaneous per CR 613.1b.
                    let mut by_new_controller: BTreeMap<SeatId, BTreeSet<ObjectId>> =
                        BTreeMap::new();
                    for obj in selected {
                        let Some(cur_ctrl) = evaluated
                            .get(obj)
                            .filter(|o| o.zone == ObjectZone::Battlefield)
                            .and_then(|o| o.controller)
                        else {
                            continue;
                        };
                        // If each player gains control of objects controlled by the player to their
                        // left (effective_from_left == true), each object controlled by `cur_ctrl`
                        // moves to the player to `cur_ctrl`'s right (!effective_from_left).
                        if let Some(new_ctrl) =
                            self.window.seating_neighbor(cur_ctrl, !effective_from_left)
                        {
                            by_new_controller.entry(new_ctrl).or_default().insert(obj);
                        }
                    }
                    for (new_ctrl, affected) in by_new_controller {
                        if !affected.is_empty() {
                            self.modify_objects_for_duration(
                                entry,
                                index,
                                affected,
                                crate::characteristics::ResolvedParts(vec![
                                    crate::characteristics::ResolvedPart::Control(new_ctrl),
                                ]),
                                resolved_dur.clone(),
                                ctx.append,
                            )?;
                        }
                    }
                }
            }
            ContinuousPayload::CombatAction(kind) => {
                let affected: Vec<ObjectId> =
                    locked_objects.unwrap_or_default().into_iter().collect();
                self.apply_combat_action(entry, index, &affected, *kind, ctx.append)?;
            }
            ContinuousPayload::PlayPermission {
                player,
                cast_only,
                free,
                any_color,
                impulse_duration,
            } => {
                let grantee = self
                    .eval_player_selector_at(
                        controller,
                        Some(entry),
                        player,
                        self.resolution_cursor(),
                    )?
                    .into_iter()
                    .next()
                    .unwrap_or(controller);
                let exile_source = match entry.kind() {
                    StackKind::TriggeredAbility { source }
                    | StackKind::ActivatedAbility { source } => Some(source.id()),
                    _ => None,
                };
                let fallback_duration = match spec.duration {
                    crate::characteristics::ResolvedDuration::UntilEndOfTurn
                    | crate::characteristics::ResolvedDuration::UntilEndOfCombat => {
                        CardPlayDuration::ThroughTurn
                    }
                    crate::characteristics::ResolvedDuration::ThroughControllerNextTurn
                    | crate::characteristics::ResolvedDuration::UntilControllerNextTurn
                    | crate::characteristics::ResolvedDuration::ThroughNextTurn { .. }
                    | crate::characteristics::ResolvedDuration::UntilPlayerNextTurn { .. } => {
                        if self.window.active_player() == grantee {
                            CardPlayDuration::ThroughNextOwnTurnSkipCurrent(grantee)
                        } else {
                            CardPlayDuration::ThroughNextOwnTurn(grantee)
                        }
                    }
                    _ => CardPlayDuration::WhileInZone,
                };
                let one_shot_group = spec.one_shot.then(|| self.alloc_play_permission_group());
                for obj in locked_objects.unwrap_or_default() {
                    let Some(card) = self.window.cards().get(obj) else {
                        continue;
                    };
                    if card.card_id().is_none() {
                        continue;
                    }
                    let zone = match card.zone() {
                        ObjectZone::Exile => CardPlayZone::Exile,
                        ObjectZone::Graveyard(_) => CardPlayZone::Graveyard,
                        ObjectZone::Hand(_) => CardPlayZone::Hand,
                        _ => continue,
                    };
                    if *cast_only
                        && self
                            .copiable_program(obj)
                            .is_some_and(|program| program.has_type(CardType::Land))
                    {
                        continue;
                    }
                    let permission = (obj, grantee);
                    if let Some(imp_dur) = impulse_duration.as_ref() {
                        if *imp_dur == crate::program::ImpulsePlayDuration::UntilNextFromSource
                            && zone == CardPlayZone::Exile
                            && let Some(source) = exile_source
                        {
                            self.exile_play_until_next.insert(source, permission);
                            if *free {
                                self.free_exiled_cards.insert(permission);
                            }
                            continue;
                        }
                        let play_duration =
                            self.map_impulse_play_duration(imp_dur.clone(), grantee);
                        self.grant_card_play_permission(CardPlayPermission {
                            zone,
                            object: obj,
                            player: grantee,
                            duration: play_duration,
                            any_color: *any_color,
                            free: *free,
                            cast_only: *cast_only,
                            one_shot_group,
                        });
                        if *free && zone == CardPlayZone::Exile {
                            self.free_exiled_cards.insert(permission);
                        }
                    } else {
                        self.grant_card_play_permission(CardPlayPermission {
                            zone,
                            object: obj,
                            player: grantee,
                            duration: fallback_duration.clone(),
                            any_color: *any_color,
                            free: *free,
                            cast_only: *cast_only,
                            one_shot_group,
                        });
                        if *free && zone == CardPlayZone::Exile {
                            self.free_exiled_cards.insert(permission);
                        }
                    }
                }
            }
            ContinuousPayload::PreventDamage(prev_spec) => {
                return self.apply_turn_prevention_spec(ctx, entry, index, prev_spec);
            }
            ContinuousPayload::SkipTurns { player, count } => {
                let seats = self.eval_player_selector_at(
                    controller,
                    Some(entry),
                    player,
                    self.resolution_cursor(),
                )?;
                let n = self
                    .resolve_value_expr_with_source(
                        controller,
                        count,
                        self.resolution_cursor(),
                        source_object,
                    )?
                    .to_usize()
                    .unwrap_or(0);
                let n_u16 = u16::try_from(n).unwrap_or(u16::MAX);
                if n_u16 > 0 {
                    for seat in seats {
                        if self.window.participants().contains(&seat) {
                            let rem = self.skip_turns_remaining.entry(seat).or_insert(0);
                            *rem = rem.saturating_add(n_u16);
                        }
                    }
                }
            }
            ContinuousPayload::Emblem(def) => {
                self.resolve_create_emblem(entry, index, (**def).clone(), ctx.append)?;
            }
            ContinuousPayload::SkipStep { player, step } => {
                let seats = self.eval_player_selector_at(
                    controller,
                    Some(entry),
                    player,
                    self.resolution_cursor(),
                )?;
                if matches!(
                    spec.duration,
                    crate::characteristics::ResolvedDuration::NoStatedDuration
                ) {
                    for seat in seats {
                        if self.window.participants().contains(&seat) {
                            let rem = self.skip_steps_remaining.entry((seat, *step)).or_insert(0);
                            *rem = rem.saturating_add(1);
                        }
                    }
                } else if let Some(resolved_dur) =
                    self.resolve_duration(entry, spec.duration.clone())?
                {
                    let min_turn = match &resolved_dur {
                        crate::characteristics::ResolvedDuration::ThroughNextTurn {
                            created_in_turn,
                            ..
                        } => created_in_turn.saturating_add(1),
                        _ => self.current_turn_number,
                    };
                    for seat in seats {
                        if self.window.participants().contains(&seat) {
                            let dur = match &resolved_dur {
                                crate::characteristics::ResolvedDuration::ThroughNextTurn {
                                    created_in_turn,
                                    ..
                                } => crate::characteristics::ResolvedDuration::ThroughNextTurn {
                                    player: seat,
                                    created_in_turn: *created_in_turn,
                                },
                                other => other.clone(),
                            };
                            self.timed_skip_steps.push(super::TimedSkipStep {
                                player: seat,
                                step: *step,
                                duration: dur,
                                one_shot: spec.one_shot,
                                min_turn,
                            });
                        }
                    }
                }
            }
            ContinuousPayload::TargetPreventionShield { amount } => {
                let target = self.instruction_target(entry)?.choice().target;
                let protected = match target {
                    TargetRef::Object(id) => DamageEffectTarget::Permanent(id),
                    TargetRef::Player(seat) => DamageEffectTarget::Player(seat),
                    TargetRef::Stack(_) => return Err(EffectError::InconsistentProgram),
                };
                let before = self.rules_snapshot(None)?;
                let shield = self
                    .damage_state
                    .add_shield(entry.id(), protected, amount.clone())?;
                let created = DamageEffectCreation::Prevention {
                    shield,
                    instruction: index,
                };
                ctx.journal.created.push(created.clone());
                self.emit_from(
                    EventCause::Instruction {
                        entry: entry.id(),
                        instruction: index,
                    },
                    &before,
                    None,
                    ctx.append,
                    |_, _, _| Ok(vec![RulesOccurrence::DamageEffectCreated(created)]),
                )?;
            }
            ContinuousPayload::DamageMultiplier { factor } => {
                let target = self.instruction_target(entry)?.choice().target;
                let TargetRef::Object(obj) = target else {
                    return Err(EffectError::InconsistentProgram);
                };
                if !self
                    .window
                    .cards()
                    .get(obj)
                    .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let before = self.rules_snapshot(None)?;
                let (effect_target, source_filter) = if spec.selector.is_some() {
                    (
                        DamageEffectTarget::Any,
                        DamageSourceFilter::Exact(crate::damage::DamageSourceId::Object(obj)),
                    )
                } else {
                    (DamageEffectTarget::Permanent(obj), DamageSourceFilter::Any)
                };
                let multiplier = self.damage_state.add_multiplier(
                    entry.id(),
                    effect_target,
                    factor.clone(),
                    source_filter,
                )?;
                let created = DamageEffectCreation::Multiplier {
                    multiplier,
                    instruction: index,
                };
                ctx.journal.created.push(created.clone());
                self.emit_from(
                    EventCause::Instruction {
                        entry: entry.id(),
                        instruction: index,
                    },
                    &before,
                    None,
                    ctx.append,
                    |_, _, _| Ok(vec![RulesOccurrence::DamageEffectCreated(created.clone())]),
                )?;
            }
            ContinuousPayload::BlockDeclarations(rule) => match rule {
                crate::program::BlockDeclarationRule::EachOpponentOneBlocker => {
                    let opponents = self
                        .combat_rules
                        .opponents(self.window.participants(), controller)?;
                    if let Some(combat) = &mut self.combat {
                        combat.one_blocker_for.extend(opponents);
                    }
                }
                crate::program::BlockDeclarationRule::ControllerChooses => {
                    self.turn_blocking_chooser = Some(controller);
                    if let Some(combat) = &mut self.combat {
                        combat.blocking_chooser = Some(controller);
                    }
                }
                crate::program::BlockDeclarationRule::ControllerChoosesAttackers => {
                    self.turn_attacking_chooser = Some(controller);
                }
                crate::program::BlockDeclarationRule::RandomizeBlockerPiles => {
                    self.turn_randomize_blocker_piles = true;
                }
            },
            ContinuousPayload::ChosenColorProtection { recipients } => {
                use crate::characteristics::Color;
                let vote_colors = self.resolution_cursor_mut().map_or(
                    crate::program::ColorMask::EMPTY,
                    |cursor| {
                        std::mem::replace(
                            &mut cursor.results.winning_vote_colors,
                            crate::program::ColorMask::EMPTY,
                        )
                    },
                );
                let chosen_colors: Vec<Color> = if !vote_colors.is_empty() {
                    [
                        Color::White,
                        Color::Blue,
                        Color::Black,
                        Color::Red,
                        Color::Green,
                    ]
                    .into_iter()
                    .filter(|c| vote_colors.contains(*c))
                    .collect()
                } else {
                    let Some(color) = self
                        .resolution_cursor_mut()
                        .and_then(|cursor| cursor.chosen_effect_color.take())
                    else {
                        let frame =
                            EffectDecision::ResolutionManaColor(ResolutionManaColorChoice {
                                revision: self.revision,
                                entry: entry.id(),
                                instruction: index,
                                chooser: controller,
                                colors: mana_domains::colored_mana(),
                                split: None,
                            });
                        return Ok(StepOutcome::Pending(frame));
                    };
                    let color = Color::from_mana(color).ok_or(EffectError::InconsistentProgram)?;
                    vec![color]
                };
                let keywords: Vec<KeywordAbility> = chosen_colors
                    .iter()
                    .map(|color| match color {
                        Color::White => KeywordAbility::ProtectionFromWhite,
                        Color::Blue => KeywordAbility::ProtectionFromBlue,
                        Color::Black => KeywordAbility::ProtectionFromBlack,
                        Color::Red => KeywordAbility::ProtectionFromRed,
                        Color::Green => KeywordAbility::ProtectionFromGreen,
                    })
                    .collect();
                let Some(resolved_dur) = self.resolve_duration(entry, spec.duration.clone())?
                else {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                };
                let parts = crate::characteristics::ResolvedParts(vec![
                    crate::characteristics::ResolvedPart::Abilities(
                        crate::characteristics::AbilityChange::grant_keywords(keywords),
                    ),
                ]);
                let affected: BTreeSet<ObjectId> = match recipients {
                    crate::program::ProtectionRecipients::TargetPermanent => entry
                        .targets()
                        .targets()
                        .iter()
                        .filter_map(|bound| match bound.choice().target {
                            TargetRef::Object(id)
                                if self
                                    .window
                                    .cards()
                                    .get(id)
                                    .is_some_and(|c| c.zone() == ObjectZone::Battlefield) =>
                            {
                                Some(id)
                            }
                            _ => None,
                        })
                        .collect(),
                    crate::program::ProtectionRecipients::AbilitySource => match source_object {
                        Some(id)
                            if self
                                .window
                                .cards()
                                .get(id)
                                .is_some_and(|c| c.zone() == ObjectZone::Battlefield) =>
                        {
                            BTreeSet::from([id])
                        }
                        _ => BTreeSet::new(),
                    },
                    crate::program::ProtectionRecipients::ControllerAndPermanents => {
                        let before = self.rules_snapshot(None)?;
                        let affected = self.effect_group(
                            entry,
                            crate::program::EffectSubject::Matching(
                                crate::program::ObjectFilter::any().controlled(),
                            ),
                        )?;
                        let effect = if affected.is_empty() {
                            None
                        } else {
                            let eff = self.characteristics.add_effect_for_objects(
                                entry.id(),
                                affected,
                                parts,
                                resolved_dur.clone(),
                            )?;
                            self.characteristics
                                .set_effect_creator_controller(eff.id, controller);
                            Some(eff)
                        };
                        for &c in &chosen_colors {
                            self.characteristics
                                .player_color_protection
                                .entry(controller)
                                .or_default()
                                .insert(c);
                        }
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before,
                            None,
                            ctx.append,
                            |old, current, _| {
                                let mut rows = Vec::new();
                                if let Some(effect) = effect {
                                    let appearances = characteristic_appearance_changes(
                                        old,
                                        current,
                                        effect.affected.iter().copied(),
                                    )?;
                                    rows.push(RulesOccurrence::ContinuousEffectCreated {
                                        effect,
                                        appearances,
                                    });
                                }
                                for &c in &chosen_colors {
                                    rows.push(RulesOccurrence::PlayerProtectionGranted {
                                        player: controller,
                                        color: c,
                                    });
                                }
                                Ok(rows)
                            },
                        )?;
                        self.advance_instruction()?;
                        return Ok(StepOutcome::Continue);
                    }
                    crate::program::ProtectionRecipients::Matching(filter) => {
                        let evaluated = self.evaluated_characteristics()?;
                        evaluated
                            .objects
                            .values()
                            .filter(|p| {
                                p.zone == ObjectZone::Battlefield
                                    && self.object_passes_filter(
                                        p.object,
                                        **filter,
                                        controller,
                                        source_object,
                                        &evaluated,
                                    )
                            })
                            .map(|p| p.object)
                            .collect()
                    }
                };
                if !affected.is_empty() {
                    self.modify_objects_for_duration(
                        entry,
                        index,
                        affected,
                        parts,
                        resolved_dur.clone(),
                        ctx.append,
                    )?;
                }
            }
            ContinuousPayload::ModifyAnyNumber { parts } => {
                let selected = if entry.targets().targets().is_empty() {
                    BTreeSet::new()
                } else {
                    self.legal_permanent_targets()?
                };
                if !selected.is_empty() {
                    let locals = self
                        .resolution_state()
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .locals()
                        .clone();
                    let materialized = self.materialize_resolved_parts(
                        entry,
                        parts,
                        &locals,
                        controller,
                        source_object,
                    )?;
                    if !materialized.0.is_empty() {
                        let before = self.rules_snapshot(None)?;
                        let effect = self.characteristics.add_effect_for_objects(
                            entry.id(),
                            selected,
                            materialized,
                            spec.duration.clone(),
                        )?;
                        self.characteristics
                            .set_effect_creator_controller(effect.id, controller);
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before,
                            None,
                            ctx.append,
                            |old, new, _| {
                                let appearances = characteristic_appearance_changes(
                                    old,
                                    new,
                                    effect.affected.iter().copied(),
                                )?;
                                Ok(vec![RulesOccurrence::ContinuousEffectCreated {
                                    effect,
                                    appearances,
                                }])
                            },
                        )?;
                    }
                }
            }
            ContinuousPayload::BecomeCopy { donor, exceptions } => {
                let donor_id = if matches!(donor.as_ref(), crate::toolbox::ObjectQuery::Targets) {
                    self.instruction_target(entry)
                        .ok()
                        .and_then(|bound| match bound.choice().target {
                            TargetRef::Object(id) => Some(id),
                            _ => None,
                        })
                        .or_else(|| {
                            self.eval_object_query_at(
                                controller,
                                Some(entry),
                                donor,
                                self.resolution_cursor(),
                            )
                            .ok()
                            .and_then(|v| v.into_iter().next())
                        })
                } else {
                    self.eval_object_query_at(
                        controller,
                        Some(entry),
                        donor,
                        self.resolution_cursor(),
                    )?
                    .into_iter()
                    .next()
                };
                if let Some(resolved_dur) = self.resolve_duration(entry, spec.duration.clone())?
                    && let Some(donor_id) = donor_id
                    && let Some(base) = self.copiable_program(donor_id).cloned()
                {
                    let receivers: Vec<ObjectId> = locked_objects
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|id| {
                            self.window
                                .cards()
                                .get(*id)
                                .is_some_and(|obj| obj.zone() == ObjectZone::Battlefield)
                        })
                        .collect();
                    if !receivers.is_empty() {
                        let before = self.rules_snapshot(None)?;
                        let mut created = Vec::new();
                        for recv_id in receivers {
                            let mut copied = base.clone();
                            self.apply_copy_exceptions_with_entry(
                                &mut copied,
                                exceptions,
                                self.copiable_program(recv_id),
                                Some(entry),
                            );
                            let cond_obj = (resolved_dur.is_target_bound() && recv_id != donor_id)
                                .then_some(donor_id);
                            let effect = self.characteristics.add_effect_with_condition(
                                entry.id(),
                                recv_id,
                                cond_obj,
                                crate::characteristics::ResolvedParts(vec![
                                    crate::characteristics::ResolvedPart::Copy(Box::new(copied)),
                                ]),
                                resolved_dur.clone(),
                            )?;
                            created.push(effect);
                        }
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before,
                            None,
                            ctx.append,
                            |old, new, _| {
                                let mut occs = Vec::with_capacity(created.len());
                                for effect in created {
                                    let appearances =
                                        occurrence_flow::characteristic_appearance_changes(
                                            old,
                                            new,
                                            effect.affected.iter().copied(),
                                        )?;
                                    occs.push(RulesOccurrence::ContinuousEffectCreated {
                                        effect,
                                        appearances,
                                    });
                                }
                                Ok(occs)
                            },
                        )?;
                    }
                }
            }
            ContinuousPayload::ExchangeStat {
                other,
                first_toughness,
                second_toughness,
            } => {
                if let Some(resolved_dur) = self.resolve_duration(entry, spec.duration.clone())? {
                    let first_id = locked_objects.and_then(|s| s.into_iter().next());
                    let second_id = self
                        .eval_object_query_at(
                            controller,
                            Some(entry),
                            other,
                            self.resolution_cursor(),
                        )?
                        .into_iter()
                        .next();
                    if let (Some(a), Some(b)) = (first_id, second_id) {
                        let evaluated = self.evaluated_characteristics()?;
                        let pt_a = evaluated
                            .get(a)
                            .filter(|o| o.zone == ObjectZone::Battlefield)
                            .and_then(|o| o.power_toughness.clone());
                        let pt_b = evaluated
                            .get(b)
                            .filter(|o| o.zone == ObjectZone::Battlefield)
                            .and_then(|o| o.power_toughness.clone());
                        if let (Some(pt_a), Some(pt_b)) = (pt_a, pt_b) {
                            let val_a = if *first_toughness {
                                pt_a.derived.toughness
                            } else {
                                pt_a.derived.power
                            };
                            let val_b = if *second_toughness {
                                pt_b.derived.toughness
                            } else {
                                pt_b.derived.power
                            };
                            let part_a = if *first_toughness {
                                crate::characteristics::ResolvedPart::SetToughness(val_b)
                            } else {
                                crate::characteristics::ResolvedPart::SetPower(val_b)
                            };
                            let part_b = if *second_toughness {
                                crate::characteristics::ResolvedPart::SetToughness(val_a)
                            } else {
                                crate::characteristics::ResolvedPart::SetPower(val_a)
                            };
                            self.modify_objects_for_duration(
                                entry,
                                index,
                                [a].into(),
                                crate::characteristics::ResolvedParts(vec![part_a]),
                                resolved_dur.clone(),
                                ctx.append,
                            )?;
                            self.modify_objects_for_duration(
                                entry,
                                index,
                                [b].into(),
                                crate::characteristics::ResolvedParts(vec![part_b]),
                                resolved_dur,
                                ctx.append,
                            )?;
                        }
                    }
                }
            }
            ContinuousPayload::ExchangeTextBox { other } => {
                if let Some(resolved_dur) = self.resolve_duration(entry, spec.duration.clone())? {
                    let (first_id, second_id) = if let Some(other_q) = other {
                        let a = locked_objects.and_then(|s| s.into_iter().next());
                        let b = self
                            .eval_object_query_at(
                                controller,
                                Some(entry),
                                other_q,
                                self.resolution_cursor(),
                            )?
                            .into_iter()
                            .next();
                        (a, b)
                    } else {
                        let mut iter = locked_objects.into_iter().flatten();
                        (iter.next(), iter.next())
                    };
                    if let (Some(a), Some(b)) = (first_id, second_id)
                        && a != b
                    {
                        let evaluated = self.evaluated_characteristics()?;
                        let src_id = source_object;
                        let eligible = |id: ObjectId| {
                            evaluated
                                .get(id)
                                .filter(|o| o.zone == ObjectZone::Battlefield || src_id == Some(id))
                        };
                        if let (Some(ch_a), Some(ch_b)) = (eligible(a), eligible(b)) {
                            let snap_a =
                                crate::characteristics::TextBoxSnapshot::from_characteristics(ch_a);
                            let snap_b =
                                crate::characteristics::TextBoxSnapshot::from_characteristics(ch_b);
                            let part_a = crate::characteristics::ResolvedPart::WordTextChange(
                                crate::characteristics::WordTextChange::ReplaceTextBox(Box::new(
                                    snap_b,
                                )),
                            );
                            let part_b = crate::characteristics::ResolvedPart::WordTextChange(
                                crate::characteristics::WordTextChange::ReplaceTextBox(Box::new(
                                    snap_a,
                                )),
                            );
                            self.modify_objects_for_duration(
                                entry,
                                index,
                                [a].into(),
                                crate::characteristics::ResolvedParts(vec![part_a]),
                                resolved_dur.clone(),
                                ctx.append,
                            )?;
                            self.modify_objects_for_duration(
                                entry,
                                index,
                                [b].into(),
                                crate::characteristics::ResolvedParts(vec![part_b]),
                                resolved_dur,
                                ctx.append,
                            )?;
                        }
                    }
                }
            }
        }

        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }

    // Applies a validated prompt reply and splices option branches when present.
    #[allow(clippy::too_many_arguments)]
    fn finish_prompt_choice_reply(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        actor: SeatId,
        spec: &crate::toolbox::PromptChoiceSpec,
        resolved_domain: &crate::toolbox::ResolvedPromptDomain,
        reply: crate::toolbox::PromptChoiceReply,
    ) -> Result<StepOutcome, EffectError> {
        let chosen_options_for_splice: Option<Vec<u8>> = if !spec.option_branches.is_empty()
            && let crate::toolbox::PromptChoiceReply::Options(ref idxs) = reply
        {
            if let crate::toolbox::PromptDomain::Options {
                labels,
                exclude_used_on_source: true,
                ..
            } = &spec.domain
            {
                let source_id = self.entry_source_object(Some(entry));
                let avail = self.available_option_indices(source_id, labels, true);
                Some(
                    idxs.iter()
                        .filter_map(|&idx| avail.get(usize::from(idx)).copied())
                        .collect(),
                )
            } else {
                Some(idxs.clone())
            }
        } else {
            None
        };
        self.apply_prompt_reply(
            entry,
            index,
            actor,
            spec,
            resolved_domain,
            reply,
            ctx.append,
        )?;
        if let Some(chosen_idxs) = chosen_options_for_splice
            && !chosen_idxs.is_empty()
        {
            let base = isize::try_from(index).map_err(|_| EffectError::InconsistentProgram)?;
            let mut spliced = Vec::new();
            for chosen_idx in chosen_idxs {
                let branch = spec
                    .option_branches
                    .get(usize::from(chosen_idx))
                    .ok_or(EffectError::InconsistentProgram)?;
                let branch_offset =
                    isize::try_from(spliced.len()).map_err(|_| EffectError::InconsistentProgram)?;
                for op in &branch.instructions {
                    let mut cloned = op.clone();
                    cloned.shift_jumps(base + branch_offset, 0);
                    spliced.push(cloned);
                }
            }
            let inserted = spliced.len();
            let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry.id())
            else {
                return Err(EffectError::InconsistentProgram);
            };
            let delta =
                isize::try_from(inserted).map_err(|_| EffectError::InconsistentProgram)? - 1;
            for op in &mut payload.body.instructions {
                op.shift_jumps(delta, index + 1);
            }
            payload.body.instructions.splice(index..=index, spliced);
            for mode in &mut payload.modes {
                mode.shift_for_splice(index, inserted);
            }
            return Ok(StepOutcome::Continue);
        }
        self.advance_instruction()?;
        Ok(StepOutcome::Continue)
    }

    /// Execute any Universal Toolbox [`Instruction`].
    #[inline(never)]
    pub(super) fn progress_toolbox_instruction(
        &mut self,
        ctx: &mut RuleStepContext<'_>,
        entry: &StackEntry,
        index: usize,
        instruction: Instruction,
    ) -> Result<StepOutcome, EffectError> {
        let controller = entry.controller();
        match instruction {
            Instruction::BindEnv { binding, value } => {
                let bound_snaps = if let ExecValue::Objects(ref ids) = *value {
                    let eval = self.evaluated_characteristics()?;
                    Some(
                        ids.iter()
                            .filter_map(|&id| self.capture_object_snapshot(id, &eval))
                            .collect::<Vec<_>>(),
                    )
                } else {
                    None
                };
                if let Some(cur) = self.resolution_cursor_mut() {
                    if binding == crate::toolbox::BindingId::LOOP_PLAYER {
                        cur.results.loop_player = match value.as_ref() {
                            ExecValue::Players(seats) => seats.first().copied(),
                            _ => None,
                        };
                    }
                    cur.env.bind(binding, *value);
                    if let Some(snaps) = bound_snaps {
                        cur.env.bind_snapshots(binding, snaps);
                    }
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            Instruction::SetObjectTag { query, key, value } => {
                let ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    &query,
                    self.resolution_cursor(),
                )?;
                for id in ids {
                    match &value {
                        Some(v) => self.object_tags.set(id, key.clone(), v.clone()),
                        None => {
                            self.object_tags.remove(id, &key);
                        }
                    }
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            Instruction::UpdateStateTrack { key, op } => {
                let resolved_keys = self.eval_state_track_keys(
                    controller,
                    Some(entry),
                    &key,
                    self.resolution_cursor(),
                )?;
                let source_id = self.entry_source_object(Some(entry));
                match op {
                    StateTrackOp::SetInt(expr) => {
                        let v = self.resolve_value_expr_with_source(
                            controller,
                            &expr,
                            self.resolution_cursor(),
                            source_id,
                        )?;
                        let exploited =
                            key.name == "exploited" && !resolved_keys.is_empty() && v.is_positive();
                        for k in resolved_keys {
                            if let crate::toolbox::StateTrackKey::Object(id, ref name) = k {
                                self.characteristics.set_object_state_track_int(
                                    id,
                                    name.clone(),
                                    v.clone(),
                                );
                            }
                            self.state_tracks.set(k, StateTrackValue::Int(v.clone()));
                        }
                        if exploited {
                            let snap = self.rules_snapshot(None)?;
                            self.emit_from(
                                EventCause::Instruction {
                                    entry: entry.id(),
                                    instruction: index,
                                },
                                &snap,
                                None,
                                ctx.append,
                                |_, _, _| {
                                    Ok(vec![RulesOccurrence::KeywordActionPerformed {
                                        player: controller,
                                        action: crate::program::PlayerTriggerAction::Sacrificed(
                                            crate::program::ObjectFilter::any(),
                                        ),
                                    }])
                                },
                            )?;
                        }
                    }
                    StateTrackOp::AddInt(expr) => {
                        let delta = self.resolve_value_expr_with_source(
                            controller,
                            &expr,
                            self.resolution_cursor(),
                            source_id,
                        )?;
                        for k in resolved_keys {
                            if let crate::toolbox::StateTrackKey::Object(id, ref name) = k {
                                self.characteristics.add_object_state_track_int(
                                    id,
                                    name.clone(),
                                    &delta,
                                );
                            }
                            self.state_tracks.add_int(k, &delta);
                        }
                    }
                    StateTrackOp::SetBool(flag) => {
                        for k in resolved_keys {
                            self.state_tracks.set(k, StateTrackValue::Bool(flag));
                        }
                    }
                    StateTrackOp::SetSeat(sel) => {
                        if let Some(seat) = self
                            .eval_player_selector_at(
                                controller,
                                Some(entry),
                                &sel,
                                self.resolution_cursor(),
                            )?
                            .into_iter()
                            .next()
                        {
                            for k in resolved_keys {
                                self.state_tracks.set(k, StateTrackValue::Seat(seat));
                            }
                        }
                    }
                    StateTrackOp::SetLabel(label) => {
                        for k in resolved_keys {
                            self.state_tracks
                                .set(k, StateTrackValue::Label(label.clone()));
                        }
                    }
                    StateTrackOp::Clear => {
                        for k in resolved_keys {
                            if let crate::toolbox::StateTrackKey::Object(id, ref name) = k {
                                self.characteristics.clear_object_state_track_int(id, name);
                            }
                            self.state_tracks.clear(&k);
                        }
                    }
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            Instruction::SideDeckOp(spec) => {
                let SideDeckOpSpec {
                    owner,
                    kind,
                    op,
                    bind_succeeded,
                } = *spec;
                let owner_seat = match owner {
                    Some(sel) => self
                        .eval_player_selector_at(
                            controller,
                            Some(entry),
                            &sel,
                            self.resolution_cursor(),
                        )?
                        .into_iter()
                        .next(),
                    None => None,
                };
                let succeeded = match op {
                    SideDeckOpKind::AdvanceTop => self
                        .side_decks
                        .get_mut_or_default(owner_seat, kind)
                        .advance_top()
                        .is_some(),
                    SideDeckOpKind::CycleToBottom => self
                        .side_decks
                        .get_mut_or_default(owner_seat, kind)
                        .cycle_to_bottom()
                        .is_some(),
                    SideDeckOpKind::OpenToBattlefield => {
                        let popped = {
                            let deck = self.side_decks.get_mut_or_default(owner_seat, kind);
                            if deck.cards.is_empty() {
                                None
                            } else {
                                Some(deck.cards.remove(0))
                            }
                        };
                        if let Some(card_id) = popped {
                            let target_controller = owner_seat.unwrap_or(controller);
                            let existing_obj = self
                                .window
                                .cards()
                                .iter()
                                .find(|c| {
                                    c.card_id() == Some(card_id)
                                        && c.zone() != ObjectZone::Battlefield
                                        && c.owner() == target_controller
                                })
                                .or_else(|| {
                                    self.window.cards().iter().find(|c| {
                                        c.card_id() == Some(card_id)
                                            && c.zone() != ObjectZone::Battlefield
                                    })
                                })
                                .map(GameObject::id);
                            if let Some(obj_id) = existing_obj {
                                let before = self.rules_snapshot(None)?;
                                let (window, movements) =
                                    self.window.record_linked_return_moves(&[(
                                        obj_id,
                                        ObjectDestination::Battlefield {
                                            controller: target_controller,
                                        },
                                    )])?;
                                self.window = window;
                                for mv in &movements {
                                    if mv.after.zone() == ObjectZone::Battlefield {
                                        self.characteristics
                                            .register_battlefield_entry(mv.after.id())?;
                                    }
                                }
                                let moved_ids: Vec<ObjectId> =
                                    movements.iter().map(|m| m.after.id()).collect();
                                self.emit_from(
                                    EventCause::Instruction {
                                        entry: entry.id(),
                                        instruction: index,
                                    },
                                    &before,
                                    None,
                                    ctx.append,
                                    |before_snap, after_snap, _| {
                                        let mut occs = Vec::with_capacity(movements.len());
                                        for mv in &movements {
                                            if let (Some(b), Some(a)) = (
                                                before_snap.appearance(mv.before.id()),
                                                after_snap.appearance(mv.after.id()),
                                            ) {
                                                occs.push(RulesOccurrence::ZoneChange(Box::new(
                                                    crate::occurrence::ZoneOccurrence {
                                                        additional_arrivals: Vec::new(),
                                                        madness: false,
                                                        before: b,
                                                        after: a,
                                                        reason: crate::occurrence::ZoneReason::ExileToBattlefield,
                                                    },
                                                )));
                                            }
                                        }
                                        if kind == crate::toolbox::SideDeckKind::Attraction {
                                            for &id in &moved_ids {
                                                occs.push(RulesOccurrence::AttractionEvent {
                                                    player: target_controller,
                                                    attraction: Some(id),
                                                    kind: crate::occurrence::AttractionEventKind::Opened,
                                                });
                                            }
                                        }
                                        Ok(occs)
                                    },
                                )?;
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.last_moved_objects = moved_ids;
                                    cur.results.last_action_succeeded = true;
                                }
                            } else if let Some(prog) = self
                                .programs
                                .get(&card_id)
                                .filter(|prog| prog.permanent().is_some())
                                .cloned()
                            {
                                let before = self.rules_snapshot(None)?;
                                let (window, objects) = self.window.record_token_creations(
                                    self.window.revision(),
                                    vec![(target_controller, prog)],
                                    &self.creature_vocabulary,
                                )?;
                                self.window = window;
                                let ids: Vec<ObjectId> =
                                    objects.iter().map(GameObject::id).collect();
                                self.characteristics.register_battlefield_entries(&ids)?;
                                for &id in &ids {
                                    self.apply_entry_counters(
                                        &before,
                                        id,
                                        PowerToughnessCounters::default(),
                                        0,
                                    )?;
                                }
                                if kind == crate::toolbox::SideDeckKind::Attraction
                                    && !ids.is_empty()
                                {
                                    let opened_ids = ids.clone();
                                    self.emit_from(
                                        EventCause::Instruction {
                                            entry: entry.id(),
                                            instruction: index,
                                        },
                                        &before,
                                        None,
                                        ctx.append,
                                        |_, _, _| {
                                            Ok(opened_ids
                                                .iter()
                                                .map(|&id| RulesOccurrence::AttractionEvent {
                                                    player: target_controller,
                                                    attraction: Some(id),
                                                    kind: crate::occurrence::AttractionEventKind::Opened,
                                                })
                                                .collect())
                                        },
                                    )?;
                                }
                                if let Some(cur) = self.resolution_cursor_mut() {
                                    cur.results.last_moved_objects = ids;
                                    cur.results.last_action_succeeded = true;
                                }
                            } else {
                                self.side_decks.get_mut_or_default(owner_seat, kind).active =
                                    Some(card_id);
                            }
                            true
                        } else {
                            false
                        }
                    }
                    SideDeckOpKind::ClaimAttractionPrize => {
                        let target_player = owner_seat.unwrap_or(controller);
                        let source_id = match entry.kind() {
                            StackKind::CardSpell(id) => Some(*id),
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            _ => None,
                        };
                        let before = self.rules_snapshot(None)?;
                        self.emit_from(
                            EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &before,
                            None,
                            ctx.append,
                            |_, _, _| {
                                Ok(vec![RulesOccurrence::AttractionEvent {
                                    player: target_player,
                                    attraction: source_id,
                                    kind: crate::occurrence::AttractionEventKind::ClaimedPrize,
                                }])
                            },
                        )?;
                        true
                    }
                    SideDeckOpKind::RecycleDiscardToBottom => {
                        let deck = self.side_decks.get_mut_or_default(owner_seat, kind);
                        if deck.discard.is_empty() {
                            false
                        } else {
                            let drained = std::mem::take(&mut deck.discard);
                            deck.cards.extend(drained);
                            true
                        }
                    }
                };
                if let Some(slot) = bind_succeeded
                    && let Some(cur) = self.resolution_cursor_mut()
                {
                    cur.env.bind(slot, ExecValue::Bool(succeeded));
                }
                self.advance_instruction()?;
                Ok(StepOutcome::Continue)
            }
            Instruction::BranchCondition {
                condition,
                destination,
            } => {
                if let crate::toolbox::ConditionExpr::Resolution(res_cond) = condition.as_ref() {
                    if self.window.resolving() != Some(entry)
                        || self.resolution_cursor().map(|cursor| cursor.entry) != Some(entry.id())
                    {
                        return Err(EffectError::InconsistentProgram);
                    }
                    let zero_target_skip = entry.targets().targets().is_empty()
                        && self
                            .payloads
                            .get(&entry.id())
                            .and_then(StackPayload::body)
                            .is_some_and(ExecutableBody::is_up_to_one_target)
                        && (res_cond.left.uses_target() || res_cond.right.uses_target());
                    if zero_target_skip {
                        self.set_instruction(destination)?;
                        ctx.append.records.push(
                            crate::occurrence::RulesRecord::InstructionBranch {
                                entry: entry.id(),
                                instruction: index,
                                condition: (**res_cond).clone(),
                                left: 0.into(),
                                right: 0.into(),
                                result: false,
                                next: destination,
                            },
                        );
                        return Ok(StepOutcome::Continue);
                    }
                    let left = self.resolve_value_expr(controller, &res_cond.left)?;
                    let right = self.resolve_value_expr(controller, &res_cond.right)?;
                    let result = res_cond.comparison.evaluate(&left, &right);
                    let next = if result {
                        index
                            .checked_add(1)
                            .ok_or(EffectError::InconsistentProgram)?
                    } else {
                        destination
                    };
                    self.set_instruction(next)?;
                    ctx.append
                        .records
                        .push(crate::occurrence::RulesRecord::InstructionBranch {
                            entry: entry.id(),
                            instruction: index,
                            condition: (**res_cond).clone(),
                            left,
                            right,
                            result,
                            next,
                        });
                    if matches!(
                        res_cond.left,
                        crate::program::ValueExpr::EventValue(
                            crate::program::EventValueKind::LastActionSucceeded
                        )
                    ) && let Some((source_id, keyword)) = self
                        .execution_bindings(entry.id())
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| t.upkeep_keyword.map(|kw| (t.source.object.id(), kw)))
                        && matches!(
                            keyword,
                            crate::program::UpkeepKeyword::Echo
                                | crate::program::UpkeepKeyword::CumulativeUpkeep
                        )
                    {
                        let snapshot = self.rules_snapshot(None)?;
                        self.emit_from(
                            crate::occurrence::EventCause::Instruction {
                                entry: entry.id(),
                                instruction: index,
                            },
                            &snapshot,
                            None,
                            ctx.append,
                            |_, _, _| {
                                Ok(vec![
                                    crate::occurrence::RulesOccurrence::UpkeepKeywordOutcome {
                                        object: source_id,
                                        player: controller,
                                        keyword,
                                        paid: !result,
                                    },
                                ])
                            },
                        )?;
                    }
                    return Ok(StepOutcome::Continue);
                }
                let holds = self.eval_condition_expr_at(
                    controller,
                    Some(entry),
                    &condition,
                    self.resolution_cursor(),
                )?;
                if holds {
                    self.advance_instruction()?;
                } else {
                    self.set_instruction(destination)?;
                }
                Ok(StepOutcome::Continue)
            }
            Instruction::ForEach {
                query,
                bind_item,
                body,
            } => {
                let ids = self.eval_object_query_at(
                    controller,
                    Some(entry),
                    &query,
                    self.resolution_cursor(),
                )?;
                if ids.is_empty() || body.instructions.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let mut expanded = Vec::with_capacity(ids.len() * (1 + body.instructions.len()));
                for id in ids {
                    expanded.push(Instruction::BindEnv {
                        binding: bind_item,
                        value: Box::new(ExecValue::Objects(vec![id])),
                    });
                    let iter_offset = isize::try_from(expanded.len())
                        .map_err(|_| EffectError::InconsistentProgram)?;
                    for op in &body.instructions {
                        let mut shifted = op.clone();
                        shifted.shift_jumps(iter_offset, 0);
                        expanded.push(shifted);
                    }
                }
                self.splice_replacing_current(entry.id(), index, &expanded)?;
                Ok(StepOutcome::Continue)
            }
            Instruction::ForEachPlayerQuery {
                selector,
                bind_player,
                body,
            } => {
                let seats = self.eval_player_selector_at(
                    controller,
                    Some(entry),
                    &selector,
                    self.resolution_cursor(),
                )?;
                if seats.is_empty() || body.instructions.is_empty() {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                let mut expanded =
                    Vec::with_capacity(seats.len() * (1 + body.instructions.len()) + 1);
                for seat in seats {
                    expanded.push(Instruction::BindEnv {
                        binding: bind_player,
                        value: Box::new(ExecValue::Players(vec![seat])),
                    });
                    let iter_offset = isize::try_from(expanded.len())
                        .map_err(|_| EffectError::InconsistentProgram)?;
                    for op in &body.instructions {
                        let mut shifted = op.clone();
                        shifted.shift_jumps(iter_offset, 0);
                        expanded.push(shifted);
                    }
                }
                if bind_player == crate::toolbox::BindingId::LOOP_PLAYER {
                    expanded.push(Instruction::BindEnv {
                        binding: bind_player,
                        value: Box::new(ExecValue::Players(Vec::new())),
                    });
                }
                self.splice_replacing_current(entry.id(), index, &expanded)?;
                Ok(StepOutcome::Continue)
            }
            Instruction::PromptChoice(spec)
                if matches!(
                    spec.domain,
                    crate::toolbox::PromptDomain::SnowManaPayment { .. }
                ) =>
            {
                let crate::toolbox::PromptDomain::SnowManaPayment {
                    amount,
                    paid_destination,
                    declined_destination,
                } = &spec.domain
                else {
                    unreachable!();
                };
                let payer = self
                    .eval_player_selector_at(
                        controller,
                        Some(entry),
                        &spec.chooser,
                        self.resolution_cursor(),
                    )?
                    .into_iter()
                    .next()
                    .unwrap_or(controller);
                let needed_val =
                    self.resolve_value_expr_at(controller, amount, self.resolution_cursor())?;
                let mut needed = needed_val.max(RulesInteger::from(0));
                let mut spend = Vec::new();
                for mana_type in crate::mana::ManaType::ALL {
                    if !needed.is_positive() {
                        break;
                    }
                    let available_unrestricted = self.unrestricted_mana(payer, mana_type);
                    let snow_in_pool = self
                        .floating_mana
                        .source_traits
                        .get(&(payer, mana_type))
                        .map_or_else(
                            || RulesInteger::from(0),
                            |traits| {
                                traits
                                    .counts
                                    .get(&crate::program::ManaSourceTrait::Snow)
                                    .cloned()
                                    .unwrap_or_else(|| RulesInteger::from(0))
                            },
                        );
                    let available_snow = snow_in_pool.min(available_unrestricted);
                    if available_snow.is_positive() {
                        let take = needed.clone().min(available_snow);
                        spend.push(crate::mana::ManaSpend {
                            mana_type,
                            amount: take.clone(),
                        });
                        needed = needed.minus(&take);
                    }
                }
                if needed.is_positive() {
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.results.last_action_succeeded = false;
                    }
                    self.set_instruction(*declined_destination)?;
                } else {
                    if !spend.is_empty() {
                        self.spend_mana_lots(payer, &spend, &[], None)?;
                        self.debit_mana(payer, &spend);
                    }
                    if let Some(cur) = self.resolution_cursor_mut() {
                        cur.results.last_action_succeeded = true;
                    }
                    self.set_instruction(*paid_destination)?;
                }
                Ok(StepOutcome::Continue)
            }
            Instruction::PromptChoice(spec)
                if matches!(
                    spec.domain,
                    crate::toolbox::PromptDomain::ManaPayment { .. }
                ) =>
            {
                let declined_dest = match &spec.domain {
                    crate::toolbox::PromptDomain::ManaPayment {
                        declined_destination,
                        ..
                    } => *declined_destination,
                    _ => unreachable!(),
                };
                match self.resolve_mana_payment_spec(entry, &spec)? {
                    Some(resolved) => Ok(StepOutcome::Next(Instruction::PromptChoice(Box::new(
                        resolved,
                    )))),
                    None => {
                        if let Some(cur) = self.resolution_cursor_mut() {
                            cur.results.last_action_succeeded = false;
                        }
                        self.set_instruction(declined_dest)?;
                        Ok(StepOutcome::Continue)
                    }
                }
            }
            Instruction::PromptChoice(spec) => {
                if let crate::toolbox::PromptDomain::Subtype {
                    legacy_slot: Some(slot),
                    ..
                } = &spec.domain
                    && self
                        .resolution_cursor()
                        .is_some_and(|c| c.values.contains_key(slot))
                {
                    return Err(EffectError::InconsistentProgram);
                }
                let actor = self
                    .eval_player_selector_at(
                        controller,
                        Some(entry),
                        &spec.chooser,
                        self.resolution_cursor(),
                    )?
                    .into_iter()
                    .next()
                    .unwrap_or(controller);
                if let crate::toolbox::PromptDomain::Players {
                    selector,
                    random: true,
                    ..
                } = &spec.domain
                {
                    let candidates = self.eval_player_selector_at(
                        controller,
                        Some(entry),
                        selector,
                        self.resolution_cursor(),
                    )?;
                    match candidates.as_slice() {
                        [] => {
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.env.bind(spec.bind_to, ExecValue::Players(Vec::new()));
                            }
                            self.record_choice_and_emit(
                                entry,
                                index,
                                prompt::ChoiceEventMeta {
                                    chooser: actor,
                                    category: spec.category,
                                    option_indices: Vec::new(),
                                    chosen_count: 0,
                                },
                                ctx.append,
                            )?;
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        [only] => {
                            if let Some(cur) = self.resolution_cursor_mut() {
                                cur.chosen_opponent = Some(*only);
                                cur.env.bind(spec.bind_to, ExecValue::Players(vec![*only]));
                            }
                            self.record_choice_and_emit(
                                entry,
                                index,
                                prompt::ChoiceEventMeta {
                                    chooser: actor,
                                    category: spec.category,
                                    option_indices: Vec::new(),
                                    chosen_count: 1,
                                },
                                ctx.append,
                            )?;
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                        _ => {
                            let ready = self
                                .resolution_cursor()
                                .is_some_and(|c| c.results.random_player_ready);
                            if !ready {
                                self.suspend_for_random_resolution(actor)?;
                                return Ok(StepOutcome::Continue);
                            }
                            let chosen_seats: Vec<SeatId> = if let Some(cur) =
                                self.resolution_cursor_mut()
                            {
                                cur.results.random_player_ready = false;
                                let seats: Vec<SeatId> = cur.chosen_opponent.into_iter().collect();
                                cur.env
                                    .bind(spec.bind_to, ExecValue::Players(seats.clone()));
                                seats
                            } else {
                                Vec::new()
                            };
                            self.record_choice_and_emit(
                                entry,
                                index,
                                prompt::ChoiceEventMeta {
                                    chooser: actor,
                                    category: spec.category,
                                    option_indices: Vec::new(),
                                    chosen_count: chosen_seats.len(),
                                },
                                ctx.append,
                            )?;
                            self.advance_instruction()?;
                            return Ok(StepOutcome::Continue);
                        }
                    }
                }
                let mut resolved_domain = self.resolve_prompt_domain(entry, &spec.domain)?;
                if matches!(
                    &resolved_domain,
                    crate::toolbox::ResolvedPromptDomain::CardType { allowed } if allowed.is_empty()
                ) {
                    self.advance_instruction()?;
                    return Ok(StepOutcome::Continue);
                }
                if spec.category == crate::toolbox::ChoiceCategory::VillainousChoice
                    && let crate::toolbox::ResolvedPromptDomain::Options {
                        min,
                        max,
                        allow_repeat,
                        ..
                    } = &mut resolved_domain
                {
                    let new_min = self.apply_villainous_choice_replacements(actor, *min)?;
                    let new_max = self.apply_villainous_choice_replacements(actor, *max)?;
                    if new_min > *min || new_max > *max {
                        *min = new_min;
                        *max = new_max;
                        *allow_repeat = true;
                    }
                }
                if let Some(reply) = self
                    .resolution_cursor_mut()
                    .and_then(|c| c.pending_prompt_reply.take())
                {
                    return self.finish_prompt_choice_reply(
                        ctx,
                        entry,
                        index,
                        actor,
                        &spec,
                        &resolved_domain,
                        reply,
                    );
                }
                if let (
                    crate::toolbox::PromptDomain::Objects {
                        min_total_power: Some(expr),
                        ..
                    },
                    crate::toolbox::ResolvedPromptDomain::Objects {
                        candidates, max, ..
                    },
                ) = (&spec.domain, &resolved_domain)
                    && !self.can_satisfy_min_total_power(entry, candidates, *max, expr)?
                {
                    return self.finish_prompt_choice_reply(
                        ctx,
                        entry,
                        index,
                        actor,
                        &spec,
                        &resolved_domain,
                        crate::toolbox::PromptChoiceReply::Objects(Vec::new()),
                    );
                }
                if spec.auto_resolve_trivial
                    && let Some(auto_reply) = Self::trivial_prompt_reply(&resolved_domain)
                {
                    let constraint_ok = match (&spec.domain, &auto_reply) {
                        (
                            crate::toolbox::PromptDomain::Objects {
                                constraint,
                                max_total_power,
                                min_total_power,
                                ..
                            },
                            crate::toolbox::PromptChoiceReply::Objects(ids),
                        ) => {
                            let c_ok = match constraint {
                                Some(constraint) => {
                                    self.satisfies_selection_constraint(ids, *constraint)?
                                }
                                None => true,
                            };
                            let p_ok = match max_total_power {
                                Some(expr) => self.satisfies_max_total_power(entry, ids, expr)?,
                                None => true,
                            };
                            let min_p_ok = match min_total_power {
                                Some(expr) => self.satisfies_min_total_power(entry, ids, expr)?,
                                None => true,
                            };
                            c_ok && p_ok && min_p_ok
                        }
                        _ => true,
                    };
                    if constraint_ok {
                        return self.finish_prompt_choice_reply(
                            ctx,
                            entry,
                            index,
                            actor,
                            &spec,
                            &resolved_domain,
                            auto_reply,
                        );
                    }
                }
                let frame = PromptChoiceFrame {
                    revision: self.revision,
                    entry: entry.id(),
                    instruction: index,
                    chooser: actor,
                    category: spec.category,
                    domain: resolved_domain,
                };
                if let Some(cur) = self.resolution_cursor_mut() {
                    cur.pending_prompt_frame = Some(frame.clone());
                }
                Ok(StepOutcome::Pending(EffectDecision::PromptChoice(frame)))
            }
            Instruction::ZoneOp(spec)
                if spec.is_delayed_special_op()
                    || spec.as_group_sacrifice().is_some()
                    || spec.as_group_discard().is_some() =>
            {
                Ok(StepOutcome::Next(Instruction::ZoneOp(spec)))
            }
            Instruction::ZoneOp(spec) => self.execute_zone_op(ctx, entry, index, &spec),
            Instruction::ApplyContinuous(spec) => {
                self.execute_apply_continuous(ctx, entry, index, &spec)
            }
            Instruction::DrawCards(spec) => self.execute_draw_cards(ctx, entry, index, &spec),
            Instruction::MutateObject(spec) if spec.is_progress_or_choice_op() => {
                Ok(StepOutcome::Next(Instruction::MutateObject(spec)))
            }
            Instruction::MutateObject(spec) => self.execute_mutate_object(ctx, entry, index, &spec),
            Instruction::AdjustLife(spec) => self.execute_adjust_life(ctx, entry, index, &spec),
            Instruction::DealDamage(spec)
                if matches!(
                    spec.recipients,
                    crate::toolbox::DamageTargetQuery::FromGrantingPermanent
                ) =>
            {
                Ok(StepOutcome::Next(Instruction::DealDamage(spec)))
            }
            Instruction::DealDamage(spec) => self.execute_deal_damage(ctx, entry, index, &spec),
            Instruction::MutatePlayer(spec) if spec.is_progress_or_choice_op() => {
                Ok(StepOutcome::Next(Instruction::MutatePlayer(spec)))
            }
            Instruction::MutatePlayer(spec) => self.execute_mutate_player(ctx, entry, index, &spec),
            Instruction::StackOp(spec) if spec.is_keyword_cast_or_copy_op() => {
                Ok(StepOutcome::Next(Instruction::StackOp(spec)))
            }
            Instruction::StackOp(spec)
                if matches!(
                    spec.op,
                    crate::toolbox::StackOpKind::RetargetAtRandom { .. }
                ) || (!spec.requires_stack_target()
                    && !spec.is_interactive_copy_or_retarget()) =>
            {
                self.execute_non_targeted_stack_op(ctx, entry, index, &spec)
            }
            other => Ok(StepOutcome::Next(other)),
        }
    }
}

impl EffectWindow {
    pub(in crate::effects) fn apply_copy_exceptions_with_entry(
        &self,
        copied: &mut Program,
        exceptions: &crate::program::CopyExceptions,
        receiver_base: Option<&Program>,
        resolving_entry: Option<&StackEntry>,
    ) {
        if exceptions.nonlegendary {
            copied
                .supertypes
                .remove(&crate::program::Supertype::Legendary);
        }
        if let Some(loyalty) = &exceptions.override_starting_loyalty {
            copied.printed_loyalty = Some(loyalty.clone());
            copied.loyalty_is_x = false;
        }
        copied
            .supertypes
            .extend(exceptions.extra_supertypes.iter().copied());
        if let Some(name) = &exceptions.override_name
            && let Ok(card_name) = spellwake_contracts::names::EnglishCardName::new(name.clone())
        {
            copied.names = spellwake_contracts::names::ObjectNames::single(card_name);
        }
        if let Some(orig) = receiver_base {
            if exceptions.keep_name && exceptions.override_name.is_none() {
                copied.names = orig.names.clone();
            }
            if exceptions.keep_colors && exceptions.override_colors.is_none() {
                let own_colors = orig.defined_colors();
                copied.color_indicator = if own_colors.is_empty() {
                    None
                } else {
                    Some(own_colors.clone())
                };
                copied.effect_defined_colors = Some(own_colors);
            }
            if exceptions.keep_types {
                copied.card_types.extend(orig.card_types.iter().copied());
                copied
                    .creature_subtypes
                    .extend(orig.creature_subtypes.iter().copied());
                copied
                    .artifact_subtypes
                    .extend(orig.artifact_subtypes.iter().copied());
                copied
                    .enchantment_subtypes
                    .extend(orig.enchantment_subtypes.iter().copied());
                copied
                    .land_subtypes
                    .extend(orig.land_subtypes.iter().copied());
            }
            if exceptions.keep_abilities {
                copied
                    .printed_keywords
                    .extend(orig.printed_keywords.iter().copied());
                let mut next_trig = copied
                    .triggered
                    .iter()
                    .map(|t| t.id.0)
                    .max()
                    .map_or(0, |m| m.saturating_add(1));
                for tr in &orig.triggered {
                    let mut cloned = tr.clone();
                    cloned.id = crate::program::TriggeredAbilityId(next_trig);
                    next_trig = next_trig.saturating_add(1);
                    copied.triggered.push(cloned);
                }
                let mut next_act = copied
                    .activated
                    .iter()
                    .map(|a| a.id.0)
                    .max()
                    .map_or(0, |m| m.saturating_add(1));
                for act in &orig.activated {
                    let mut cloned = act.clone();
                    cloned.id = crate::activated::ActivatedAbilityId(next_act);
                    next_act = next_act.saturating_add(1);
                    copied.activated.push(cloned);
                }
            } else if exceptions.keep_resolving_ability
                && let Some(entry) = resolving_entry
            {
                match entry.kind() {
                    StackKind::TriggeredAbility { .. } => {
                        if let Some(trig_def) = self
                            .execution_bindings(entry.id())
                            .and_then(|b| b.trigger.as_ref())
                            .map(|t| t.definition)
                            && let Some(tr) = orig.triggered.iter().find(|t| t.id == trig_def)
                        {
                            let next_trig = copied
                                .triggered
                                .iter()
                                .map(|t| t.id.0)
                                .max()
                                .map_or(0, |m| m.saturating_add(1));
                            let mut cloned = tr.clone();
                            cloned.id = crate::program::TriggeredAbilityId(next_trig);
                            copied.triggered.push(cloned);
                        }
                    }
                    StackKind::ActivatedAbility { .. } => {
                        if let Some(body) = self.stack_body(entry.id())
                            && let Some(act) = orig.activated.iter().find(|a| &a.body == body)
                        {
                            let next_act = copied
                                .activated
                                .iter()
                                .map(|a| a.id.0)
                                .max()
                                .map_or(0, |m| m.saturating_add(1));
                            let mut cloned = act.clone();
                            cloned.id = crate::activated::ActivatedAbilityId(next_act);
                            copied.activated.push(cloned);
                        }
                    }
                    _ => {}
                }
            }
        }
        if exceptions.replace_types && !exceptions.extra_types.is_empty() {
            copied.card_types = exceptions.extra_types.clone();
            if !copied.card_types.contains(&CardType::Creature)
                && exceptions.extra_creature_subtypes.is_empty()
            {
                copied.creature_subtypes.clear();
            }
            if !copied.card_types.contains(&CardType::Artifact)
                && exceptions.extra_artifact_subtypes.is_empty()
            {
                copied.artifact_subtypes.clear();
            }
            if !copied.card_types.contains(&CardType::Enchantment) {
                copied.enchantment_subtypes.clear();
            }
            if !copied.card_types.contains(&CardType::Land) {
                copied.land_subtypes.clear();
            }
            if !copied.card_types.contains(&CardType::Planeswalker) {
                copied.planeswalker_subtypes.clear();
            }
        } else {
            copied
                .card_types
                .extend(exceptions.extra_types.iter().copied());
        }
        if exceptions.replace_subtypes {
            copied.creature_subtypes = exceptions.extra_creature_subtypes.clone();
            copied.artifact_subtypes = exceptions.extra_artifact_subtypes.clone();
        } else {
            copied
                .artifact_subtypes
                .extend(exceptions.extra_artifact_subtypes.iter().copied());
            copied
                .creature_subtypes
                .extend(exceptions.extra_creature_subtypes.iter().copied());
        }
        copied
            .printed_keywords
            .extend(exceptions.extra_keywords.iter().copied());
        if let Some(colors) = &exceptions.override_colors {
            copied.color_indicator = Some(colors.clone());
            copied.effect_defined_colors = Some(colors.clone());
        } else if !exceptions.extra_colors.is_empty() {
            let mut merged = copied.defined_colors();
            merged.extend(exceptions.extra_colors.iter().copied());
            copied.effect_defined_colors = Some(merged);
        }
        if let Some(pt) = &exceptions.override_pt
            && let ProgramKind::Permanent(permanent) = &mut copied.kind
        {
            permanent.printed_pt = Some(pt.clone().into());
            if matches!(
                &copied.continuous,
                Some(crate::characteristics::StaticContinuousAbility::CharacteristicDefining {
                    parts,
                    ..
                }) if parts
                    .0
                    .iter()
                    .any(|part| matches!(part, crate::characteristics::DefiningPart::PowerToughness { .. }))
            ) {
                copied.continuous = None;
            }
        }
        if !exceptions.extra_triggered.is_empty() {
            let mut next_trig = copied
                .triggered
                .iter()
                .map(|t| t.id.0)
                .max()
                .map_or(0, |m| m.saturating_add(1));
            for tr in &exceptions.extra_triggered {
                let mut cloned = tr.clone();
                cloned.id = crate::program::TriggeredAbilityId(next_trig);
                next_trig = next_trig.saturating_add(1);
                copied.triggered.push(cloned);
            }
        }
        if !exceptions.extra_activated.is_empty() {
            let mut next_act = copied
                .activated
                .iter()
                .map(|a| a.id.0)
                .max()
                .map_or(0, |m| m.saturating_add(1));
            for act in &exceptions.extra_activated {
                let mut cloned = act.clone();
                cloned.id = crate::activated::ActivatedAbilityId(next_act);
                next_act = next_act.saturating_add(1);
                copied.activated.push(cloned);
            }
        }
        if !exceptions.extra_statics.is_empty() {
            let mut next_stat = copied
                .continuous
                .iter()
                .chain(&copied.additional_battlefield_abilities)
                .map(|ab| ab.id().0)
                .max()
                .map_or(0, |m| m.saturating_add(1));
            for stat in &exceptions.extra_statics {
                copied.additional_battlefield_abilities.push(
                    stat.clone()
                        .with_component_id(crate::characteristics::StaticAbilityId(next_stat)),
                );
                next_stat = next_stat.saturating_add(1);
            }
        }
    }
}
