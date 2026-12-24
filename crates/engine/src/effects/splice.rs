//! Copy splice text only onto the spell on the stack (CR 702.47).
use super::*;
use crate::mana::SpliceChoice;
use crate::program::SpliceQuality;

pub(super) struct SplicedText {
    pub card: GameObject,
    pub card_names: Option<spellwake_contracts::names::ObjectNames>,
    pub body: ExecutableBody,
    pub targets: Vec<TargetRef>,
    pub cost: ManaCost,
}

impl EffectWindow {
    pub(super) fn prepare_splice(
        &self,
        choices: &[SpliceChoice],
        actor: SeatId,
        host: &ObjectCharacteristics,
        current: &EvaluatedCharacteristics,
    ) -> Result<Vec<SplicedText>, EffectError> {
        let mut revealed = BTreeSet::new();
        choices
            .iter()
            .map(|choice| {
                let card = self
                    .window
                    .cards()
                    .get(choice.card)
                    .filter(|card| {
                        card.zone() == ObjectZone::Hand(actor)
                            && card.id() != host.object
                            && revealed.insert(card.id())
                    })
                    .ok_or(EffectError::InvalidCastResource)?;
                let program = self
                    .copiable_program(card.id())
                    .ok_or(EffectError::InvalidCastResource)?;
                let ability = program
                    .splice
                    .as_ref()
                    .ok_or(EffectError::InvalidCastResource)?;
                let eligible = match ability.quality {
                    SpliceQuality::Arcane => host
                        .current_spell_subtypes
                        .contains(&crate::program::SpellSubtype::Arcane),
                    SpliceQuality::InstantOrSorcery => {
                        host.has_type(CardType::Instant) || host.has_type(CardType::Sorcery)
                    }
                };
                if !eligible {
                    return Err(EffectError::InvalidCastResource);
                }
                let ProgramKind::Spell(spell) = &program.kind else {
                    return Err(EffectError::InconsistentProgram);
                };
                let chosen_targets: Vec<TargetRef> = if let Some((min, max)) =
                    spell.body.permanent_target_bounds()
                {
                    let targets: Vec<TargetRef> = choice
                        .target
                        .into_iter()
                        .chain(choice.extra_targets.iter().copied())
                        .collect();
                    if targets.len() < min {
                        return Err(EffectError::TargetRequired);
                    }
                    if targets.len() > max {
                        return Err(EffectError::UnexpectedTarget);
                    }
                    let mut distinct = BTreeSet::new();
                    if !targets.iter().all(|target| distinct.insert(*target)) {
                        return Err(EffectError::IllegalTarget);
                    }
                    let source =
                        super::protection::ProtectionSource::from(host).with_controller(actor);
                    for &target in &targets {
                        if self.protected_target_in_window(target, &source, current)
                            || !self.legal_body_target_in(&spell.body, target, actor, current)
                        {
                            return Err(EffectError::IllegalTarget);
                        }
                    }
                    targets
                } else {
                    if !choice.extra_targets.is_empty() {
                        return Err(EffectError::UnexpectedTarget);
                    }
                    match (spell.body.target.as_ref().clone(), choice.target) {
                        (BodyTarget::None, None) => Vec::new(),
                        (BodyTarget::None, Some(_)) => return Err(EffectError::UnexpectedTarget),
                        (_, None) => return Err(EffectError::TargetRequired),
                        (_, Some(target))
                            if self.protected_target_in_window(
                                target,
                                &super::protection::ProtectionSource::from(host)
                                    .with_controller(actor),
                                current,
                            ) || !self.legal_body_target_in(
                                &spell.body,
                                target,
                                actor,
                                current,
                            ) =>
                        {
                            return Err(EffectError::IllegalTarget);
                        }
                        (_, Some(target)) => vec![target],
                    }
                };
                let card_names = current
                    .get(card.id())
                    .map(|view| view.current_names.clone());
                Ok(SplicedText {
                    card: card.clone(),
                    card_names,
                    body: spell.body.clone(),
                    targets: chosen_targets,
                    cost: ability.cost.clone(),
                })
            })
            .collect()
    }
}

/// A single independent target clause may name the same object as another clause.
pub(super) fn append_splice_text(
    payload: &mut StackPayload,
    text: &[SplicedText],
    clauses: &mut Vec<TargetClause>,
    targets: &mut Vec<TargetChoice>,
) -> Result<(), EffectError> {
    if text.is_empty() {
        return Ok(());
    }
    let StackPayload::Instructions(payload) = payload else {
        return Err(EffectError::InvalidCastResource);
    };
    if payload.modes.is_empty() {
        for target in targets.iter() {
            payload
                .splice_target_bodies
                .insert(target.id, payload.body.clone());
        }
        payload.modes.push(modes::SelectedMode::splice(
            0,
            payload.body.instructions.len(),
            targets
                .iter()
                .map(|choice| (choice.id, payload.body.target.as_ref().clone())),
        ));
    }
    for addition in text {
        if let Some(names) = &addition.card_names {
            payload
                .spliced_cards
                .push((addition.card.id(), names.clone()));
        }
        let start = payload.body.instructions.len();
        payload
            .body
            .instructions
            .extend(addition.body.instructions.iter().cloned());
        let mut clause_targets = Vec::new();
        if !addition.targets.is_empty() {
            let ordinal = clauses
                .iter()
                .map(|clause| clause.id.0)
                .max()
                .map_or(Some(0), |n| n.checked_add(1))
                .ok_or(EffectError::InvalidCastResource)?;
            let clause = TargetClauseId(ordinal);
            let (min, max) = addition.body.permanent_target_bounds().unwrap_or((1, 1));
            clauses.push(TargetClause {
                id: clause,
                minimum: min,
                maximum: max,
            });
            for &target in &addition.targets {
                let id = TargetId(
                    u32::try_from(targets.len()).map_err(|_| EffectError::InvalidCastResource)?,
                );
                targets.push(TargetChoice { id, clause, target });
                payload
                    .splice_target_bodies
                    .insert(id, addition.body.clone());
                clause_targets.push((id, addition.body.target.as_ref().clone()));
            }
        }
        payload.modes.push(modes::SelectedMode::splice(
            start,
            payload.body.instructions.len(),
            clause_targets.into_iter(),
        ));
    }
    Ok(())
}
