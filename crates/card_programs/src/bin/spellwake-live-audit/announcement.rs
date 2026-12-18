//! Retry a rejected hand cast using the engine's actual announcement domains.
//! All alternatives start from the original, unchanged game. Only an accepted
//! command followed by stack and prompt settlement counts as gameplay.
use super::*;
use spellwake_engine::{
    mana::CastResource,
    program::{ExecutableBody, Instruction, SplitHalf},
};

#[derive(Clone, Default)]
struct Targets {
    single: Option<TargetRef>,
    fixed: Vec<TargetRef>,
    group: Vec<TargetRef>,
    slots: Vec<Vec<TargetRef>>,
    shares: Vec<u16>,
}

impl Targets {
    fn mode(&self, mode: u8) -> CastMode {
        CastMode {
            mode,
            target: self.single,
            targets: self
                .group
                .iter()
                .chain(&self.fixed)
                .chain(self.slots.iter().flatten())
                .copied()
                .collect(),
        }
    }
}

fn targets(
    game: &GameState,
    source: ObjectId,
    body: &ExecutableBody,
    x: Option<&RulesInteger>,
) -> Vec<Targets> {
    let Ok(Some(slots)) = game
        .execution()
        .spell_target_domains(ALICE, source, body, x)
    else {
        return Vec::new();
    };
    let fixed = body
        .instructions
        .iter()
        .any(|i| matches!(i, Instruction::FixedTargetClause(_)));
    let mut result = Vec::new();
    // Rotate candidates so distinctness and controller constraints can be met
    // without eagerly building a Cartesian product of all the legal domains.
    let rotations = slots
        .iter()
        .map(|s| s.targets.len())
        .max()
        .unwrap_or(1)
        .max(1);
    for offset in 0..rotations {
        let mut p = Targets::default();
        for (i, s) in slots.iter().enumerate() {
            let min = if body.has_x_target_count() {
                x.and_then(RulesInteger::to_usize).unwrap_or(0)
            } else {
                s.minimum
            };
            let count = min.max(usize::from(s.maximum > 0 && !s.targets.is_empty()));
            let chosen: Vec<_> = s
                .targets
                .iter()
                .cycle()
                .skip((offset + i) % s.targets.len().max(1))
                .take(count.min(s.targets.len()))
                .copied()
                .collect();
            let total = if body.target.is_multi_target() {
                // Only the designated slot gets shares. Other slots can have
                // entirely separate targets, for example tapping permanents.
                s.division_total
            } else {
                s.division_total
                    .or_else(|| body.target_division_total())
                    .or_else(|| match body.target_division_expr()? {
                        spellwake_engine::program::ValueExpr::Literal(n) => {
                            n.to_usize()?.try_into().ok()
                        }
                        spellwake_engine::program::ValueExpr::Conditional {
                            else_value, ..
                        } => {
                            if let spellwake_engine::program::ValueExpr::Literal(n) =
                                else_value.as_ref()
                            {
                                n.to_usize()?.try_into().ok()
                            } else {
                                None
                            }
                        }
                        _ => x?.to_usize()?.try_into().ok(),
                    })
            };
            if let Some(total) = total
                && !chosen.is_empty()
                && usize::from(total) >= chosen.len()
            {
                p.shares = vec![1; chosen.len()];
                p.shares[0] = total - u16::try_from(chosen.len() - 1).unwrap_or_default();
            }
            if body.target.is_multi_target() {
                p.slots.push(chosen);
            } else if fixed {
                p.fixed.extend(chosen);
            } else if body.permanent_target_bounds().is_some()
                || body.graveyard_target_bounds().is_some()
                || body.has_x_target_count()
                || body.has_up_to_x_target_count()
                || body.ordered_any_target_bounds().is_some()
            {
                p.group = chosen;
            } else {
                p.single = chosen.first().copied();
            }
        }
        result.push(p);
    }
    result
}

fn resources(game: &GameState, source: ObjectId, program: &Program) -> Vec<Vec<CastResource>> {
    let mut options = vec![vec![]];
    let mut extras = Vec::new();
    for card in game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.id() != source)
    {
        let id = card.id();
        match card.zone() {
            ObjectZone::Hand(ALICE) => {
                if program.discard_cast_cost {
                    options.push(vec![CastResource::DiscardForSpell(id)]);
                }
            }
            ObjectZone::Battlefield if card.controller() == Some(ALICE) => {
                if program.sacrifice_creature_cast_cost
                    || program.sacrifice_cast_cost_filter.is_some()
                {
                    options.push(vec![CastResource::SacrificeForSpell(id)]);
                }
            }
            ObjectZone::Graveyard(ALICE) => {
                if program.graveyard_creature_exile_cost > 0 {
                    options.push(vec![CastResource::ExileGraveyardCreatureForSpell(id)]);
                }
            }
            ObjectZone::Exile => {}
            _ => continue,
        }
        if !program.extra_cast_costs.is_empty() {
            extras.push(CastResource::ExtraCost(id));
        }
    }
    use spellwake_engine::activated::ExtraActivationCost;
    let count: usize = program
        .extra_cast_costs
        .iter()
        .map(|cost| match cost {
            ExtraActivationCost::DiscardCards { count, .. }
            | ExtraActivationCost::TapPermanent { count, .. }
            | ExtraActivationCost::SacrificePermanent { count, .. }
            | ExtraActivationCost::BouncePermanent { count, .. } => {
                count.map_or(1, |n| usize::from(n.get()))
            }
            _ => 1,
        })
        .sum();
    if count > 0 {
        for group in extras.windows(count) {
            options.push(group.to_vec());
        }
    }
    if program.sacrifice_creature_cast_cost && !extras.is_empty() {
        let mut pairs = Vec::new();
        for r in &options {
            if matches!(r.as_slice(), [CastResource::SacrificeForSpell(_)]) {
                for extra in &extras {
                    pairs.push(vec![r[0], *extra]);
                }
            }
        }
        options.extend(pairs);
    }
    options
}

fn announcements(
    game: &GameState,
    source: ObjectId,
    program: &Program,
    x: Option<&RulesInteger>,
) -> Vec<(Option<TargetRef>, CastingPayment)> {
    let ProgramKind::Spell(spell) = &program.kind else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(modes) = &spell.modes {
        let choices: Vec<_> = std::iter::once(&spell.body)
            .chain(&modes.additional)
            .enumerate()
            .filter_map(|(index, body)| {
                Some((u8::try_from(index).ok()?, targets(game, source, body, x)))
            })
            .filter(|(_, ts)| !ts.is_empty())
            .collect();
        let count = usize::from(modes.minimum.max(1));
        if count > choices.len() && !modes.allow_repeat {
            return out;
        }
        for start in 0..choices.len() {
            for offset in 0..choices[start].1.len() {
                let mut payment = CastingPayment::default();
                for i in 0..count {
                    let (index, ts) = &choices[(start + i) % choices.len()];
                    let t = &ts[(offset + i) % ts.len()];
                    payment.modes.push(t.mode(*index));
                    payment.target_division.extend(&t.shares);
                }
                out.push((None, payment));
            }
        }
    } else {
        for t in targets(game, source, &spell.body, x) {
            out.push((
                t.single,
                CastingPayment {
                    permanent_targets: t.group,
                    slot_targets: t.slots,
                    fixed_targets: t.fixed,
                    target_division: t.shares,
                    ..Default::default()
                },
            ));
        }
    }
    out
}

pub(super) fn retry(
    game: &GameState,
    source: ObjectId,
    program: &Program,
    vocab: &CreatureTypeVocabulary,
    rejected: &mut BTreeMap<String, usize>,
) -> Result<Option<GameState>, (String, String)> {
    let mut faces = vec![(program, None)];
    if let Some(split) = &program.split {
        faces = vec![(&split.left, Some(SplitHalf::Left))];
        if !split.aftermath {
            faces.push((&split.right, Some(SplitHalf::Right)));
        }
    }
    for (face, half) in faces {
        let ProgramKind::Spell(spell) = &face.kind else {
            continue;
        };
        let resources = resources(game, source, face);
        let xs = if face.x_mana_symbols > 0
            || face
                .extra_cast_costs
                .iter()
                .any(spellwake_engine::activated::ExtraActivationCost::uses_chosen_x)
        {
            vec![
                Some(1.into()),
                Some(0.into()),
                Some(2.into()),
                Some(3.into()),
            ]
        } else {
            vec![None]
        };
        for x in xs {
            let choices = announcements(game, source, face, x.as_ref());
            for objects in &resources {
                let cost_choices;
                let candidates = if face.division_from_sacrificed_mana_value() {
                    let [CastResource::SacrificeForSpell(id)] = objects.as_slice() else {
                        continue;
                    };
                    let Some(total) = game.execution().permanent_mana_value(*id) else {
                        continue;
                    };
                    cost_choices = announcements(game, source, face, Some(&total));
                    &cost_choices
                } else {
                    &choices
                };
                for (target, template) in candidates {
                    let mut payment = template.clone();
                    payment.split_half = half;
                    payment.chosen_x = x.clone();
                    payment.objects.clone_from(objects);
                    payment.open_mana_window = true;
                    if spell.uncastable_mana_cost {
                        payment.alternative_cost_source =
                            find_card_object(game, scenarios::FREE_CAST);
                    }
                    let attempt = game.advance(GameInput {
                        basis: game.basis().clone(),
                        actor: ALICE,
                        command: GameCommand::CastWithResources {
                            spell: source,
                            target: *target,
                            payment,
                        },
                    });
                    let result = attempt.and_then(|v| {
                        let pending = v.into_state();
                        let Some(decision) = pending.pending_decision() else {
                            return Ok(pending);
                        };
                        let RuleFrame::CastRecovery(frame) = decision.frame() else {
                            return Ok(pending);
                        };
                        let mut cost = frame.mana_cost().clone();
                        if let Some(&mt) = spell.x_mana_allowed_types.first() {
                            let generic = std::mem::replace(&mut cost.generic, 0.into());
                            let required = cost.required.entry(mt).or_insert_with(|| 0.into());
                            *required = required.plus(&generic);
                        }
                        let mana = build_mana_payment_for_cost(&pending, ALICE, &cost, 0);
                        pending
                            .advance(GameInput {
                                basis: pending.basis().clone(),
                                actor: decision.chooser(),
                                command: GameCommand::Reply {
                                    decision: decision.id(),
                                    choice: DecisionReply::CastRecovery(CastRecoveryChoice::Retry(
                                        mana,
                                    )),
                                },
                            })
                            .map(|v| v.into_state())
                    });
                    match result {
                        Ok(after) => {
                            return settle_stack_and_prompts(after, vocab, None, "cast_resolve")
                                .map(Some);
                        }
                        Err(e) if is_engine_invariant_fault(&e) => {
                            return Err(("invariant_fault:announcement".into(), format!("{e:?}")));
                        }
                        Err(e) => {
                            if matches!(e, GameError::Effect(EffectError::Timing(_)))
                                && program.split.is_none()
                            {
                                *rejected.entry(format!("{e:?}")).or_default() += 1;
                                return Ok(None);
                            }
                            let resource_error =
                                matches!(e, GameError::Effect(EffectError::InvalidCastResource));
                            *rejected.entry(format!("{e:?}")).or_default() += 1;
                            if resource_error && !face.extra_cast_costs.is_empty() {
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(None)
}
