//! Activated ability, mana ability, casting cost, and activation restriction lowering for `v2_lowering`.
//!
//! Strictly typed over `v2::ir`: zero string parsing, zero regex, zero raw `oracle_text` inspection.
//! Every unhandled cost atom, mana spec, or restriction fails closed with `LoweringError::Unsupported`.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU8;

use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeId};
use spellwake_engine::{
    activated::{
        ActivatedAbility, ActivationRestriction as EngineActivationRestriction, CostExileZone,
        CounterCostDelta, DiscardCostMode, ExtraActivationCost, ExtraLifeCost, GraveyardExileCost,
        HandDiscardKeyword, LifeCostAmount, RevealCostTarget, SelectedSacrificeFilter,
        SourceActivationCost, SourceCost, TapCostCount, TapCostFilter,
    },
    characteristics::{Color, ControllerSelector, PermanentSelector},
    mana::{
        AbilityManaClause, AbilitySpendKind, ChosenTypeManaScope, CounterManaYield,
        DynamicManaYield, HybridAlternative, HybridSymbol, ManaAbility, ManaCost, ManaOutput,
        ManaOutputModifier, ManaOutputRestriction, ManaRestriction, ManaSacrificeCost,
        ManaSideEffect, ManaSpecialAction, ManaSpellKeyword, ManaSpendPredicate, ManaType,
        SpecialColorYield, SpellCastMode, SpellColorRule, SpellManaClause,
    },
    program::{
        BodyTarget, CardType, Comparison, ConditionalCastCost, ControllerFilter, DynamicModalCount,
        EventValueKind, ExecutableBody, Instruction, ModalUniqueness, ObjectClause, ObjectFilter,
        ObjectFilterFlags, PlaneswalkerSubtype, Program, ProgramKind, ResolutionCondition,
        SourceZoneKind, SpellModes, ValueExpr as EngineValueExpr, ValueZone,
    },
    toolbox::MutateObjectSpec,
    turn::Step,
};
use spellwake_oracle_compiler::ast::{
    CardTypeMask as AstCardTypeMask, ColorArity, CompareOp, ControllerRelation, StatKind,
    SupertypeMask,
};
use spellwake_oracle_compiler::v2::ir as v2;

use crate::v2_lowering::{
    atoms::{lower_card_type_set, lower_color_set, lower_supertype_set},
    condition::lower_resolution_condition,
    ctx::LowerCtx,
    effect::lower_effect_body,
    error::{LowerResult, LoweringError},
    filter::{is_no_abilities_predicate, lower_object_filter, lower_permanent_selector},
    value::lower_value_expr,
};

/// Convert a typed `v2::ManaCost` into `(ManaCost, x_count, hybrids, snow_count)`.
pub(crate) fn lower_v2_mana_cost(
    mc: &v2::ManaCost,
) -> LowerResult<(ManaCost, u8, Vec<HybridSymbol>, u8)> {
    let mut cost = ManaCost::free();
    let mut x_count: u8 = 0;
    let mut hybrids = Vec::new();
    let mut snow_count: u8 = 0;

    for sym in &mc.symbols {
        match sym {
            v2::ManaSymbol::White => add_mana(&mut cost, ManaType::White, 1),
            v2::ManaSymbol::Blue => add_mana(&mut cost, ManaType::Blue, 1),
            v2::ManaSymbol::Black => add_mana(&mut cost, ManaType::Black, 1),
            v2::ManaSymbol::Red => add_mana(&mut cost, ManaType::Red, 1),
            v2::ManaSymbol::Green => add_mana(&mut cost, ManaType::Green, 1),
            v2::ManaSymbol::Colorless => add_mana(&mut cost, ManaType::Colourless, 1),
            v2::ManaSymbol::Generic(n) => {
                cost.generic = cost.generic.plus(&i64::from(*n).into());
            }
            v2::ManaSymbol::VariableX => {
                x_count = x_count
                    .checked_add(1)
                    .ok_or(LoweringError::Unsupported("v2:mana:x-overflow"))?;
            }
            v2::ManaSymbol::Snow => {
                snow_count = snow_count
                    .checked_add(1)
                    .ok_or(LoweringError::Unsupported("v2:mana:snow-overflow"))?;
            }
            v2::ManaSymbol::Hybrid(a, b) => {
                let (first, alt) = lower_hybrid_pair(a, b)?;
                hybrids.push(HybridSymbol {
                    first,
                    alternative: alt,
                });
                add_mana(&mut cost, first, 1);
            }
            v2::ManaSymbol::Phyrexian(inner) => {
                let first = lower_single_mana_symbol(inner)?;
                hybrids.push(HybridSymbol {
                    first,
                    alternative: HybridAlternative::TwoLife,
                });
                add_mana(&mut cost, first, 1);
            }
            v2::ManaSymbol::Tap
            | v2::ManaSymbol::Untap
            | v2::ManaSymbol::Energy
            | v2::ManaSymbol::Ticket
            | v2::ManaSymbol::Pawprint
            | v2::ManaSymbol::Chaos
            | v2::ManaSymbol::HalfGeneric
            | v2::ManaSymbol::HalfRed
            | v2::ManaSymbol::Infinity
            | v2::ManaSymbol::LandDrop
            | v2::ManaSymbol::MulticolorSource
            | v2::ManaSymbol::Acorn
            | v2::ManaSymbol::AnyPhyrexian => {
                return Err(LoweringError::Unsupported("v2:mana:special-symbol-in-cost"));
            }
        }
    }

    Ok((cost, x_count, hybrids, snow_count))
}

/// Convert a typed `v2::ManaCost` requiring zero X symbols, zero hybrids, and zero snow symbols.
pub(crate) fn lower_v2_fixed_mana_cost(mc: &v2::ManaCost) -> LowerResult<ManaCost> {
    let (cost, x, hybrids, snow) = lower_v2_mana_cost(mc)?;
    if x != 0 || !hybrids.is_empty() || snow != 0 {
        return Err(LoweringError::Unsupported("v2:mana:non-fixed-mana-cost"));
    }
    Ok(cost)
}

/// Convert a typed `v2::ManaCost` representing produced mana (`Add {G}{G}`) into a mana bundle.
pub(crate) fn lower_v2_mana_bundle(
    mc: &v2::ManaCost,
) -> LowerResult<BTreeMap<ManaType, RulesInteger>> {
    let mut bundle: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
    for sym in &mc.symbols {
        let (mt, qty) = match sym {
            v2::ManaSymbol::White => (ManaType::White, 1i64),
            v2::ManaSymbol::Blue => (ManaType::Blue, 1),
            v2::ManaSymbol::Black => (ManaType::Black, 1),
            v2::ManaSymbol::Red => (ManaType::Red, 1),
            v2::ManaSymbol::Green => (ManaType::Green, 1),
            v2::ManaSymbol::Colorless => (ManaType::Colourless, 1),
            v2::ManaSymbol::Generic(n) if *n > 0 => (ManaType::Colourless, i64::from(*n)),
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:mana:unsupported-output-symbol",
                ));
            }
        };
        let entry = bundle.entry(mt).or_insert_with(|| 0.into());
        *entry = entry.plus(&qty.into());
    }
    if bundle.is_empty() {
        return Err(LoweringError::Unsupported("v2:mana:empty-output-bundle"));
    }
    Ok(bundle)
}

/// Lower a `v2::Ability::Activated` into either `program.mana` (CR 605.1a pure mana ability)
/// or `program.activated` plus auxiliary restriction/cost/hybrid/mode maps.
pub(crate) fn lower_activated_ability(
    cost: &[v2::Cost],
    body: &[v2::Effect],
    restrictions: &[v2::ActivationRestriction],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    // Separate inline `Effect::Restriction` statements and inline self-ability
    // `ActivationCostModifier` clauses from executable body effects.
    let mut all_restrictions: Vec<v2::ActivationRestriction> = restrictions.to_vec();
    let mut exec_effects: Vec<v2::Effect> = Vec::with_capacity(body.len());
    let mut inline_cost_reduction: Option<EngineValueExpr> = None;
    let mut inline_mana_cost_reduction: Option<(ManaCost, Option<ResolutionCondition>)> = None;
    let mut inline_cost_increase: Option<EngineValueExpr> = None;
    let mut inline_target_cost_reduction: Option<
        spellwake_engine::program::ActivationTargetCostReduction,
    > = None;
    let mut spend_only_color_on_x: Option<ManaType> = None;
    let mut x_cant_be_zero = false;
    let mut cant_be_copied = false;
    let mut x_equals_any_opponent_val: Option<EngineValueExpr> = None;
    let mut x_equals_target_mv_multiplier: Option<u8> = None;
    let mut only_spend_entry_chosen_color = false;
    let mut max_per_turn_values: Vec<EngineValueExpr> = Vec::new();
    let mut tap_to_pay_mana_filters: Vec<ObjectFilter> = Vec::new();
    for eff in body {
        if let v2::Effect::Restriction(rs) = eff {
            all_restrictions.extend(rs.iter().cloned());
        } else if matches!(
            eff,
            v2::Effect::RestrictionNote(v2::EffectRestrictionNote::DoThisOnlyOnceEachTurn)
        ) {
            all_restrictions.push(v2::ActivationRestriction::OnceEachTurn);
        } else if let v2::Effect::ActivateLimitByValue { max } = eff {
            let lowered = super::value::lower_value_expr(max, ctx)?;
            max_per_turn_values.push(lowered);
        } else if let v2::Effect::ForEach {
            over: v2::ForEachDomain::ManaInActivationCost,
            body: inner,
        } = eff
            && let [v2::Effect::ApplyContinuous { effect, .. }] = inner.as_slice()
            && let v2::StaticAbility::AlternativeCost(alt_costs) = effect.as_ref()
            && let [
                v2::Cost::TapUntapped {
                    count: v2::ValueExpr::Const(1),
                    filter,
                },
            ] = alt_costs.as_slice()
        {
            let lowered = super::filter::lower_object_filter(filter, ctx)?;
            tap_to_pay_mana_filters.push(lowered);
        } else if matches!(
            eff,
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation: v2::PlayerMutation::ManaRule(v2::ManaRuleKind::SpendPurpose(
                    v2::ManaSpendPurpose::ActivateThisAbilityWithColor,
                )),
                ..
            }
        ) {
            only_spend_entry_chosen_color = true;
        } else if matches!(
            eff,
            v2::Effect::MutatePlayer {
                mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::XCantBeZero),
                duration: v2::Duration::Instant,
                ..
            }
        ) {
            x_cant_be_zero = true;
        } else if matches!(
            eff,
            v2::Effect::MutateObject {
                subject: v2::SubjectRef::SelfObject,
                mutation: v2::ObjectMutation::ApplyRule(v2::RuleRestrictionKind::CantBeCopied),
                ..
            }
        ) {
            cant_be_copied = true;
        } else if let v2::Effect::MutatePlayer {
            player: v2::PlayerRef::You,
            mutation: v2::PlayerMutation::ManaRule(v2::ManaRuleKind::SpendOnlyColorOnX(mask)),
            duration: v2::Duration::Instant,
        } = eff
            && spend_only_color_on_x.is_none()
            && let Some(mt) = single_color_mask_to_mana_type(*mask)
        {
            spend_only_color_on_x = Some(mt);
        } else if let Some((delta, scale, condition)) = extract_inline_self_cost_increase(eff) {
            let mut inc = lower_inline_activation_cost_reduction(delta, scale, ctx)?;
            if let Some(cond) = condition {
                let rc = lower_resolution_condition(cond, ctx)?;
                if !rc.is_world_evaluable() {
                    return Err(LoweringError::Unsupported(
                        "v2:activated:cost-increase-cond-nonworld",
                    ));
                }
                inc = EngineValueExpr::conditional(
                    rc.left,
                    rc.comparison,
                    rc.right,
                    inc,
                    EngineValueExpr::Literal(RulesInteger::from(0)),
                );
            }
            inline_cost_increase = Some(match inline_cost_increase {
                Some(prev) => EngineValueExpr::Add(Box::new(prev), Box::new(inc)),
                None => inc,
            });
        } else if let Some((delta, scale, condition)) = extract_inline_self_cost_reduction(eff) {
            if let Some((target_filter, min_targets)) =
                condition.and_then(extract_self_ability_target_filter)
                && scale.is_none()
            {
                let discount = lower_pure_generic_discount_u8(delta)?;
                let obj_filter = lower_object_filter(target_filter, ctx)?;
                let tred =
                    spellwake_engine::program::ActivationTargetCostReduction::with_min_targets(
                        obj_filter,
                        min_targets,
                        discount,
                    );
                if inline_target_cost_reduction.replace(tred).is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:activated:duplicate-target-cost-reduction",
                    ));
                }
            } else if scale.is_none()
                && let Some(delta_cost) = delta
                && delta_cost
                    .symbols
                    .iter()
                    .any(|s| !matches!(s, v2::ManaSymbol::Generic(_)))
            {
                let (parsed, x_count, hybrids) = super::atoms::lower_mana_cost(delta_cost)?;
                if x_count != 0 || !hybrids.is_empty() {
                    return Err(LoweringError::Unsupported(
                        "v2:activated:cost-reduction-non-generic",
                    ));
                }
                if parsed.total() == 0.into() {
                    return Err(LoweringError::Unsupported(
                        "v2:activated:cost-reduction-zero",
                    ));
                }
                let rc = match condition {
                    None => None,
                    Some(cond) => {
                        let c = lower_resolution_condition(cond, ctx)?;
                        if !c.is_world_evaluable() {
                            return Err(LoweringError::Unsupported(
                                "v2:activated:cost-reduction-cond-nonworld",
                            ));
                        }
                        Some(c)
                    }
                };
                if inline_mana_cost_reduction.replace((parsed, rc)).is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:activated:duplicate-cost-reduction",
                    ));
                }
            } else {
                let mut red = lower_inline_activation_cost_reduction(delta, scale, ctx)?;
                if let Some(cond) = condition {
                    let rc = lower_resolution_condition(cond, ctx)?;
                    if !rc.is_world_evaluable() {
                        return Err(LoweringError::Unsupported(
                            "v2:activated:cost-reduction-cond-nonworld",
                        ));
                    }
                    red = EngineValueExpr::conditional(
                        rc.left,
                        rc.comparison,
                        rc.right,
                        red,
                        EngineValueExpr::Literal(RulesInteger::from(0)),
                    );
                }
                if inline_cost_reduction.replace(red).is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:activated:duplicate-cost-reduction",
                    ));
                }
            }
        } else {
            exec_effects.push(eff.clone());
        }
    }

    // Extract uniform `SpendOnlyColorOnX` present inside every mode of an activated modal ability
    // (e.g. `Atalya, Samite Master`).
    if spend_only_color_on_x.is_none()
        && let [
            v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::Modal { count, modes },
            },
        ] = exec_effects.as_slice()
        && !modes.is_empty()
    {
        let mut uniform_mt: Option<ManaType> = None;
        let mut stripped_modes: Vec<v2::ModalMode> = Vec::with_capacity(modes.len());
        let mut all_match = true;
        for m in modes {
            let mut mode_mt: Option<ManaType> = None;
            let mut kept = Vec::with_capacity(m.body.len());
            for me in &m.body {
                if let v2::Effect::MutatePlayer {
                    player: v2::PlayerRef::You,
                    mutation:
                        v2::PlayerMutation::ManaRule(v2::ManaRuleKind::SpendOnlyColorOnX(mask)),
                    duration: v2::Duration::Instant,
                } = me
                    && mode_mt.is_none()
                    && let Some(mt) = single_color_mask_to_mana_type(*mask)
                {
                    mode_mt = Some(mt);
                } else {
                    kept.push(me.clone());
                }
            }
            match (mode_mt, uniform_mt) {
                (Some(mt), None) if !kept.is_empty() => {
                    uniform_mt = Some(mt);
                    stripped_modes.push(v2::ModalMode { body: kept });
                }
                (Some(mt), Some(prev)) if mt == prev && !kept.is_empty() => {
                    stripped_modes.push(v2::ModalMode { body: kept });
                }
                _ => {
                    all_match = false;
                    break;
                }
            }
        }
        if all_match && let Some(mt) = uniform_mt {
            spend_only_color_on_x = Some(mt);
            exec_effects = vec![v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::Modal {
                    count: *count,
                    modes: stripped_modes,
                },
            }];
        }
    }

    // Extract uniform `XCantBeZero` present inside every mode of an activated modal ability
    // (e.g. `Marath, Will of the Wild`).
    if !x_cant_be_zero
        && let [
            v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::Modal { count, modes },
            },
        ] = exec_effects.as_slice()
        && !modes.is_empty()
    {
        let mut stripped_modes: Vec<v2::ModalMode> = Vec::with_capacity(modes.len());
        let mut all_match = true;
        for m in modes {
            let mut mode_has_x_nonzero = false;
            let mut kept = Vec::with_capacity(m.body.len());
            for me in &m.body {
                if matches!(
                    me,
                    v2::Effect::MutatePlayer {
                        mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::XCantBeZero),
                        duration: v2::Duration::Instant,
                        ..
                    }
                ) {
                    mode_has_x_nonzero = true;
                } else {
                    kept.push(me.clone());
                }
            }
            if mode_has_x_nonzero && !kept.is_empty() {
                stripped_modes.push(v2::ModalMode { body: kept });
            } else {
                all_match = false;
                break;
            }
        }
        if all_match {
            x_cant_be_zero = true;
            exec_effects = vec![v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::Modal {
                    count: *count,
                    modes: stripped_modes,
                },
            }];
        }
    }

    // Extract activation-time `X is <opponent's stat>` binding when `{X}` is in the cost
    // (e.g. `Bargaining Table`: `{X}, {T}: Draw a card. X is the number of cards in an opponent's hand.`).
    let has_x_in_mana_cost = cost.iter().any(|c| {
        matches!(
            c,
            v2::Cost::Mana(mc) if mc.symbols.contains(&v2::ManaSymbol::VariableX)
        )
    });
    if has_x_in_mana_cost
        && x_equals_any_opponent_val.is_none()
        && let [
            v2::Effect::BindVariable {
                var: v2::VarName::X,
                expr:
                    v2::ValueExpr::PlayerStat {
                        player: v2::PlayerRef::AnyOpponent,
                        stat,
                    },
                body: inner_body,
            },
        ] = exec_effects.as_slice()
    {
        let you_expr = v2::ValueExpr::PlayerStat {
            player: v2::PlayerRef::You,
            stat: *stat,
        };
        if let Ok(lowered_stat) = super::value::lower_value_expr(&you_expr, ctx)
            && lowered_stat.is_world_evaluable()
        {
            x_equals_any_opponent_val = Some(lowered_stat);
            exec_effects = inner_body.clone();
        }
    }

    if has_x_in_mana_cost
        && x_equals_target_mv_multiplier.is_none()
        && let [
            v2::Effect::BindVariable {
                var: v2::VarName::X,
                expr,
                body: inner_body,
            },
        ] = exec_effects.as_slice()
    {
        let is_target_mv = |e: &v2::ValueExpr| -> bool {
            matches!(
                e,
                v2::ValueExpr::ObjectStat {
                    subject,
                    stat: spellwake_oracle_compiler::ast::StatKind::ManaValue,
                } if matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::ThatSpell
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::It
                    )
                )
            )
        };
        let mult = if is_target_mv(expr) {
            Some(1u8)
        } else if let v2::ValueExpr::Mul(lhs, rhs) = expr {
            match (lhs.as_ref(), rhs.as_ref()) {
                (v2::ValueExpr::Const(k), other) | (other, v2::ValueExpr::Const(k))
                    if is_target_mv(other) =>
                {
                    u8::try_from(*k).ok().filter(|&m| m > 0)
                }
                _ => None,
            }
        } else {
            None
        };
        if let Some(multiplier) = mult {
            x_equals_target_mv_multiplier = Some(multiplier);
            exec_effects = inner_body.clone();
        }
    }

    // 1. Detect pure mana abilities per CR 605.1a (non-targeted, non-loyalty, produces mana).
    if inline_cost_reduction.is_none()
        && inline_mana_cost_reduction.is_none()
        && inline_cost_increase.is_none()
        && inline_target_cost_reduction.is_none()
        && spend_only_color_on_x.is_none()
        && !x_cant_be_zero
        && x_equals_any_opponent_val.is_none()
        && x_equals_target_mv_multiplier.is_none()
        && let Some(mana_outputs) =
            try_lower_pure_mana_abilities(cost, &exec_effects, &all_restrictions, ctx)?
    {
        for output in mana_outputs {
            program.mana.push(ManaAbility {
                id: ctx.alloc_mana_id(),
                output,
            });
        }
        return Ok(());
    }

    // 2. Standard activated ability lowering.
    let prev_counter_removed_cost = ctx.last_counter_removed_cost;
    let prev_tapped_cost = ctx.last_tapped_cost;
    let prev_energy_paid = ctx.last_energy_paid;
    let prev_exiled_cost = ctx.last_exiled_cost;
    let prev_sacrificed_cost = ctx.last_sacrificed_cost;
    let prev_sacrificed_selected_cost = ctx.last_sacrificed_selected_cost;
    ctx.last_counter_removed_cost = false;
    ctx.last_tapped_cost = false;
    ctx.last_energy_paid = false;
    ctx.last_exiled_cost = false;
    ctx.last_sacrificed_cost = false;
    ctx.last_sacrificed_selected_cost = false;

    let res: LowerResult<()> = (|| {
        let mut restriction = lower_activation_restrictions(&all_restrictions, ctx)?;
        let from_graveyard = is_graveyard_activated_ability(cost, &exec_effects, program);
        let mut choose_keyword_cost: Option<Vec<v2::KeywordKind>> = None;
        let mut filtered_costs: Vec<v2::Cost> = Vec::with_capacity(cost.len());
        let mut put_zone_costs: Vec<spellwake_engine::activated::PutZoneActivationCost> =
            Vec::new();
        let mut pay_object_mana_cost: Option<spellwake_engine::activated::ObjectManaCostSource> =
            None;
        for c in cost {
            if let v2::Cost::PayObjectManaCost {
                subject,
                reduction: None,
            } = c
            {
                let src = match subject {
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::EnchantedCreature
                        | v2::AnaphoraRef::EnchantedPermanent
                        | v2::AnaphoraRef::EquippedCreature,
                    ) => Some(spellwake_engine::activated::ObjectManaCostSource::EnchantedObject),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCard
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatObject,
                    ) if cost
                        .iter()
                        .any(|other| matches!(other, v2::Cost::Exile { .. })) =>
                    {
                        Some(spellwake_engine::activated::ObjectManaCostSource::ExiledCostCard)
                    }
                    _ => None,
                };
                if let Some(src) = src
                    && pay_object_mana_cost.replace(src).is_none()
                {
                    continue;
                }
            }
            if let v2::Cost::ScaledMana { base, scale } = c
                && let Ok(unit) = lower_pure_generic_discount_u8(Some(base))
            {
                let prev_self = ctx.self_antecedent;
                ctx.self_antecedent = true;
                let scale_res = crate::v2_lowering::value::lower_value_expr(scale, ctx);
                ctx.self_antecedent = prev_self;
                let mut scale_expr = scale_res?;
                if scale_expr.is_world_evaluable() {
                    if unit > 1 {
                        scale_expr = EngineValueExpr::Scale {
                            expr: Box::new(scale_expr),
                            factor: RulesInteger::from(i64::from(unit)),
                        };
                    }
                    inline_cost_increase = Some(match inline_cost_increase.take() {
                        Some(prev) => EngineValueExpr::Add(Box::new(prev), Box::new(scale_expr)),
                        None => scale_expr,
                    });
                    continue;
                }
            }
            if let v2::Cost::ChooseKeyword(kws) = c
                && kws.len() >= 2
                && choose_keyword_cost.is_none()
            {
                choose_keyword_cost = Some(kws.clone());
                continue;
            }
            if let v2::Cost::PutSelfFromGraveyard { dest } = c {
                let to_dest = match (dest.zone, dest.library_position) {
                    (v2::ZoneKind::Library, Some(v2::LibraryPosition::Top)) => {
                        spellwake_engine::object_identity::ObjectDestination::LibraryTop
                    }
                    (v2::ZoneKind::Library, Some(v2::LibraryPosition::Bottom)) => {
                        spellwake_engine::object_identity::ObjectDestination::LibraryBottom
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:cost:put-self-from-graveyard",
                        ));
                    }
                };
                put_zone_costs.push(spellwake_engine::activated::PutZoneActivationCost {
                    self_source: true,
                    from_linked_exile: false,
                    from_zone: spellwake_engine::activated::CostExileZone::Graveyard,
                    to_dest,
                    count: NonZeroU8::MIN,
                    filter: None,
                });
                continue;
            }
            if let v2::Cost::PutZone { subject, dest } = c
                && !is_process_exiled_card_cost(subject, dest)
                && let Some(pz) = try_lower_put_zone_activation_cost(subject, dest, ctx)?
            {
                put_zone_costs.push(pz);
                continue;
            }
            filtered_costs.push(c.clone());
        }
        let (mana_cost, source_cost, hybrids, extra_costs) =
            lower_activation_cost_parts(&filtered_costs, from_graveyard, ctx)?;
        if cost.iter().any(|c| matches!(c, v2::Cost::Exile { .. })) {
            ctx.last_exiled_cost = true;
        }
        if cost
            .iter()
            .any(|c| matches!(c, v2::Cost::Sacrifice { .. } | v2::Cost::SacrificeSelf))
        {
            ctx.last_sacrificed_cost = true;
        }
        if cost.iter().any(|c| matches!(c, v2::Cost::Sacrifice { .. })) {
            ctx.last_sacrificed_selected_cost = true;
        }
        if let Some(only_mt) = spend_only_color_on_x {
            let has_snow = extra_costs
                .iter()
                .any(|c| matches!(c, ExtraActivationCost::PaySnowMana(_)));
            let is_pure_x_or_same_color = matches!(source_cost, SourceCost::GenericX { .. })
                && hybrids.is_empty()
                && !has_snow
                && !mana_cost.generic.is_positive()
                && mana_cost.required.keys().all(|&k| k == only_mt);
            if !is_pure_x_or_same_color {
                return Err(LoweringError::Unsupported("v2:player-mutation-mana-rule"));
            }
            restriction = Some(combine_restrictions(
                restriction,
                EngineActivationRestriction::OnlySpendManaType(only_mt),
            ));
        }
        if x_cant_be_zero {
            restriction = Some(combine_restrictions(
                restriction,
                EngineActivationRestriction::XNonZero,
            ));
        }
        if cant_be_copied {
            restriction = Some(combine_restrictions(
                restriction,
                EngineActivationRestriction::CantBeCopied,
            ));
        }
        if let Some(opp_val) = x_equals_any_opponent_val {
            restriction = Some(combine_restrictions(
                restriction,
                EngineActivationRestriction::XEqualsAnyOpponentValue(Box::new(opp_val)),
            ));
        }
        if let Some(multiplier) = x_equals_target_mv_multiplier {
            restriction = Some(combine_restrictions(
                restriction,
                EngineActivationRestriction::XEqualsTargetManaValue { multiplier },
            ));
        }
        if only_spend_entry_chosen_color {
            restriction = Some(combine_restrictions(
                restriction,
                EngineActivationRestriction::OnlySpendEntryChosenColor,
            ));
        }
        for max_expr in max_per_turn_values {
            restriction = Some(combine_restrictions(
                restriction,
                EngineActivationRestriction::MaxPerTurnValue(Box::new(max_expr)),
            ));
        }
        for tap_filter in tap_to_pay_mana_filters {
            restriction = Some(combine_restrictions(
                restriction,
                EngineActivationRestriction::TapToPayMana(Box::new(tap_filter)),
            ));
        }

        // 2a. Class level-up activation (`{cost}: Level N`, CR 716.2a).
        if let [
            v2::Effect::ApplyContinuous {
                effect,
                duration: v2::Duration::Permanent | v2::Duration::Instant,
            },
        ] = exec_effects.as_slice()
            && let v2::StaticAbility::LevelStructure(v2::LevelMarker::ClassLevel(lvl)) =
                effect.as_ref()
            && *lvl >= 2
        {
            if inline_target_cost_reduction.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:activated:class-target-cost-reduction",
                ));
            }
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            if let Some(red) = inline_cost_reduction {
                program.activation_tables.cost_reductions.insert(id, red);
            }
            if let Some(mred) = inline_mana_cost_reduction {
                program
                    .activation_tables
                    .mana_cost_reductions
                    .insert(id, mred);
            }
            let with_sorcery =
                combine_restrictions(restriction, EngineActivationRestriction::Sorcery);
            let full_res = combine_restrictions(
                Some(with_sorcery),
                EngineActivationRestriction::condition(
                    spellwake_engine::toolbox::ConditionExpr::source_class_level_exact(*lvl - 1),
                ),
            );
            program.activation_tables.restrictions.insert(id, full_res);
            program.activated.push(ActivatedAbility {
                id,
                mana_cost,
                source_cost,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::advance_class_level(*lvl),
                    ))],
                ),
            });
            return Ok(());
        }

        // Check for keyword-choice activation cost paired with `GainAbilityFromChosenAndLose`
        // (CR 602.2b / 613.1f, e.g. Phyrexian Splicer): lower as one mode per keyword so
        // the chosen keyword constrains Target 1's legality before targets are chosen.
        if let Some(chosen_kws) = choose_keyword_cost {
            let transfer_spec = match exec_effects.as_slice() {
                [v2::Effect::ScopedDuration { duration, body }] => match body.as_slice() {
                    [
                        v2::Effect::MutateObject {
                            mutation: v2::ObjectMutation::GainAbilityFromChosenAndLose { from, to },
                            ..
                        },
                    ] => Some((from.as_ref(), to.as_ref(), duration)),
                    _ => None,
                },
                [
                    v2::Effect::MutateObject {
                        mutation: v2::ObjectMutation::GainAbilityFromChosenAndLose { from, to },
                        duration,
                        ..
                    },
                ] => Some((from.as_ref(), to.as_ref(), duration)),
                _ => None,
            };
            let Some((from_ref, to_ref, dur)) = transfer_spec else {
                return Err(LoweringError::Unsupported("v2:cost:choose-keyword"));
            };
            let mut lowered_modes: Vec<ExecutableBody> = Vec::with_capacity(chosen_kws.len());
            let mut distinct_targets = false;
            for kw in chosen_kws {
                let mut from_with_kw = from_ref.clone();
                if let v2::SubjectRef::TargetObject { filter, .. } = &mut from_with_kw {
                    filter.required_keywords.push(kw);
                } else {
                    return Err(LoweringError::Unsupported("v2:cost:choose-keyword"));
                }
                let mut to_clean = to_ref.clone();
                if let v2::SubjectRef::TargetObject {
                    filter, another, ..
                } = &mut to_clean
                {
                    if *another {
                        distinct_targets = true;
                        filter.flags =
                            v2::FilterFlags(filter.flags.0 & !v2::FilterFlags::EXCLUDE_SELF.0);
                    }
                } else {
                    return Err(LoweringError::Unsupported("v2:cost:choose-keyword"));
                }
                let kw_spec = v2::KeywordSpec {
                    kind: kw,
                    param: None,
                };
                let clause1 = lower_effect_body(
                    &[v2::Effect::MutateObject {
                        subject: from_with_kw,
                        mutation: v2::ObjectMutation::RemoveKeywords(vec![kw_spec.clone()]),
                        duration: dur.clone(),
                    }],
                    ctx,
                )?;
                let clause2 = lower_effect_body(
                    &[v2::Effect::MutateObject {
                        subject: to_clean,
                        mutation: v2::ObjectMutation::GrantKeywords(vec![kw_spec]),
                        duration: dur.clone(),
                    }],
                    ctx,
                )?;
                let mb = ExecutableBody::new(
                    BodyTarget::None,
                    vec![
                        Instruction::FixedTargetClause(Box::new(clause1)),
                        Instruction::FixedTargetClause(Box::new(clause2)),
                    ],
                );
                lowered_modes.push(mb);
            }
            let first = lowered_modes.remove(0);
            let id = ctx.alloc_activated_id();
            if !hybrids.is_empty() {
                program.activation_tables.hybrid_symbols.insert(id, hybrids);
            }
            if !extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, extra_costs);
            }
            if let Some(red) = inline_cost_reduction {
                program.activation_tables.cost_reductions.insert(id, red);
            }
            if let Some(mred) = inline_mana_cost_reduction {
                program
                    .activation_tables
                    .mana_cost_reductions
                    .insert(id, mred);
            }
            if let Some(tred) = inline_target_cost_reduction {
                program
                    .activation_tables
                    .target_cost_reductions
                    .insert(id, tred);
            }
            if let Some(res) = restriction {
                program.activation_tables.restrictions.insert(id, res);
            }
            program.activation_tables.modes.insert(
                id,
                SpellModes {
                    minimum: 1,
                    maximum: 1,
                    conditional_maximum: None,
                    allow_repeat: false,
                    distinct_targets,
                    uniqueness: spellwake_engine::program::ModalUniqueness::None,
                    mode_costs: Vec::new(),
                    escalate_mana: None,
                    escalate_extra_costs: Vec::new(),
                    pawprint_budget: None,
                    mode_pawprint_costs: Vec::new(),
                    prefix: None,
                    suffix: None,
                    additional: lowered_modes,
                    dynamic_count: None,
                    random: false,
                    up_to_x: false,
                    kicked_count: None,
                },
            );
            program.activated.push(ActivatedAbility {
                id,
                mana_cost,
                source_cost,
                body: first,
            });
            return Ok(());
        }

        // Check for top-level modal activated ability (`Choose one - ...`).
        let prev_self_antecedent = ctx.self_antecedent;
        let cost_energy_paid = ctx.last_energy_paid;
        ctx.self_antecedent = cost_establishes_self_antecedent(cost, &source_cost, &extra_costs);
        if let Some(mc) = extract_conditional_modal_choice(&exec_effects) {
            let prefix_effs = mc.prefix;
            let modes = mc.modes;
            let suffix_effs = mc.suffix;
            let modal_res: LowerResult<()> = (|| {
                let modal_spec = lower_conditional_modal_choice_spec(
                    mc.base_count,
                    mc.conditional_alt,
                    modes.len(),
                    ctx,
                )?;
                let prefix = if prefix_effs.is_empty() {
                    None
                } else {
                    let pb = lower_effect_body(prefix_effs, ctx)?;
                    if *pb.target != BodyTarget::None
                        || pb
                            .instructions
                            .iter()
                            .any(|op| matches!(op, Instruction::FixedTargetClause(_)))
                    {
                        return Err(LoweringError::Unsupported(
                            "v2:activated:modal-prefix-target",
                        ));
                    }
                    Some(Box::new(pb))
                };
                let suffix = if suffix_effs.is_empty() {
                    None
                } else {
                    let sb = lower_effect_body(suffix_effs, ctx)?;
                    if *sb.target != BodyTarget::None
                        || sb
                            .instructions
                            .iter()
                            .any(|op| matches!(op, Instruction::FixedTargetClause(_)))
                    {
                        return Err(LoweringError::Unsupported(
                            "v2:activated:modal-suffix-target",
                        ));
                    }
                    Some(Box::new(sb))
                };

                let mut lowered_modes: Vec<ExecutableBody> = Vec::with_capacity(modes.len());
                let mode_flow_snap = ctx.snapshot_mode_flow_state();
                for mode in modes {
                    ctx.restore_mode_flow_state(&mode_flow_snap);
                    ctx.last_energy_paid = cost_energy_paid;
                    let mut mb = lower_effect_body(&mode.body, ctx)?;
                    crate::v2_lowering::card::patch_missing_add_mana_player_target(
                        &mode.body, &mut mb,
                    );
                    if mb.instructions.is_empty() {
                        return Err(LoweringError::Unsupported("v2:activated:modal-empty-mode"));
                    }
                    lowered_modes.push(mb);
                }
                ctx.restore_mode_flow_state(&mode_flow_snap);
                if lowered_modes.len() < 2 {
                    return Err(LoweringError::Unsupported("v2:activated:modal-too-few"));
                }

                let first = lowered_modes.remove(0);
                let id = ctx.alloc_activated_id();
                if !hybrids.is_empty() {
                    program.activation_tables.hybrid_symbols.insert(id, hybrids);
                }
                if !extra_costs.is_empty() {
                    program
                        .activation_tables
                        .extra_costs
                        .insert(id, extra_costs);
                }
                if let Some(red) = inline_cost_reduction {
                    program.activation_tables.cost_reductions.insert(id, red);
                }
                if let Some(mred) = inline_mana_cost_reduction {
                    program
                        .activation_tables
                        .mana_cost_reductions
                        .insert(id, mred);
                }
                if let Some(tred) = inline_target_cost_reduction {
                    program
                        .activation_tables
                        .target_cost_reductions
                        .insert(id, tred);
                }
                if let Some(res) = restriction {
                    program.activation_tables.restrictions.insert(id, res);
                }
                program.activation_tables.modes.insert(
                    id,
                    SpellModes {
                        minimum: modal_spec.min,
                        maximum: modal_spec.max,
                        conditional_maximum: modal_spec.conditional_maximum,
                        allow_repeat: modal_spec.allow_repeat,
                        distinct_targets: false,
                        uniqueness: modal_spec.uniqueness,
                        mode_costs: Vec::new(),
                        escalate_mana: None,
                        escalate_extra_costs: Vec::new(),
                        pawprint_budget: None,
                        mode_pawprint_costs: Vec::new(),
                        prefix,
                        suffix,
                        additional: lowered_modes,
                        dynamic_count: modal_spec.dynamic_count,
                        random: false,
                        up_to_x: false,
                        kicked_count: modal_spec.kicked_count,
                    },
                );
                program.activated.push(ActivatedAbility {
                    id,
                    mana_cost,
                    source_cost,
                    body: first,
                });
                Ok(())
            })();
            ctx.self_antecedent = prev_self_antecedent;
            return modal_res;
        }

        let prev_discard_cost = ctx.has_discard_cost_card;
        let prev_exiled_cost = ctx.has_exiled_cost_card;
        ctx.has_discard_cost_card = cost
            .iter()
            .any(|c| matches!(c, v2::Cost::Discard { .. } | v2::Cost::DiscardHand));
        ctx.has_exiled_cost_card = cost.iter().any(|c| matches!(c, v2::Cost::Exile { .. }));
        let lowered_body_res = lower_effect_body(&exec_effects, ctx);
        ctx.has_discard_cost_card = prev_discard_cost;
        ctx.has_exiled_cost_card = prev_exiled_cost;
        ctx.self_antecedent = prev_self_antecedent;
        let mut lowered_body = lowered_body_res?;
        crate::v2_lowering::card::patch_missing_add_mana_player_target(
            &exec_effects,
            &mut lowered_body,
        );
        let id = ctx.alloc_activated_id();
        if !hybrids.is_empty() {
            program.activation_tables.hybrid_symbols.insert(id, hybrids);
        }
        if !extra_costs.is_empty() {
            program
                .activation_tables
                .extra_costs
                .insert(id, extra_costs);
        }
        if let Some(red) = inline_cost_reduction {
            program.activation_tables.cost_reductions.insert(id, red);
        }
        if let Some(mred) = inline_mana_cost_reduction {
            program
                .activation_tables
                .mana_cost_reductions
                .insert(id, mred);
        }
        if let Some(inc) = inline_cost_increase {
            program.activation_tables.cost_increases.insert(id, inc);
        }
        if !put_zone_costs.is_empty() {
            program
                .activation_tables
                .put_zone_costs
                .insert(id, put_zone_costs);
        }
        if let Some(src) = pay_object_mana_cost {
            program
                .activation_tables
                .pay_object_mana_cost
                .insert(id, src);
        }
        if let Some(tred) = inline_target_cost_reduction {
            program
                .activation_tables
                .target_cost_reductions
                .insert(id, tred);
        }
        if let Some(res) = restriction {
            program.activation_tables.restrictions.insert(id, res);
        }
        program.activated.push(ActivatedAbility {
            id,
            mana_cost,
            source_cost,
            body: lowered_body,
        });
        Ok(())
    })();

    ctx.last_counter_removed_cost = prev_counter_removed_cost;
    ctx.last_tapped_cost = prev_tapped_cost;
    ctx.last_energy_paid = prev_energy_paid;
    ctx.last_exiled_cost = prev_exiled_cost;
    ctx.last_sacrificed_cost = prev_sacrificed_cost;
    ctx.last_sacrificed_selected_cost = prev_sacrificed_selected_cost;
    res
}

/// Infer graveyard activation (`CR 113.6m`) when an activated ability explicitly moves or exiles
/// `SelfObject` from `Graveyard` in its effect body, or when a Spell card (instant/sorcery, which
/// cannot exist on the battlefield) has `Cost::ExileSelf`.
fn is_graveyard_activated_ability(
    cost: &[v2::Cost],
    body: &[v2::Effect],
    program: &Program,
) -> bool {
    if cost
        .iter()
        .any(|c| matches!(c, v2::Cost::PutSelfFromGraveyard { .. }))
    {
        return true;
    }
    if matches!(
        program.kind,
        spellwake_engine::program::ProgramKind::Spell(_)
    ) && cost.iter().any(|c| matches!(c, v2::Cost::ExileSelf))
    {
        return true;
    }
    body_moves_self_from_graveyard(body)
}

fn body_moves_self_from_graveyard(effects: &[v2::Effect]) -> bool {
    effects.iter().any(|eff| match eff {
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Move | v2::ZoneOpKind::Exile { .. },
            subject: v2::SubjectRef::SelfObject,
            from,
            ..
        } => from.iter().any(|z| z.zone == v2::ZoneKind::Graveyard),
        v2::Effect::Optional { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::ForEach { body, .. } => body_moves_self_from_graveyard(body),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => body_moves_self_from_graveyard(then_body) || body_moves_self_from_graveyard(else_body),
        _ => false,
    })
}

/// True when an activated ability's cost explicitly names its source object (e.g. "Sacrifice this
/// creature:", "Discard this card:", "Exile this artifact:", "Remove a counter from this permanent:"),
/// establishing `SelfObject` as a grammatical antecedent for `"it"` in the effect body.
fn cost_establishes_self_antecedent(
    cost: &[v2::Cost],
    source_cost: &SourceCost,
    extra_costs: &[ExtraActivationCost],
) -> bool {
    if matches!(
        source_cost,
        SourceCost::HandDiscardSelf(_)
            | SourceCost::Sacrifice
            | SourceCost::TapSacrifice
            | SourceCost::Exile { .. }
            | SourceCost::ReturnSelfToHand { .. }
            | SourceCost::Counter { .. }
            | SourceCost::Discard {
                sacrifice_source: true,
                ..
            }
    ) || extra_costs.iter().any(|c| {
        matches!(
            c,
            ExtraActivationCost::SacrificeSource
                | ExtraActivationCost::SourceAction(
                    SourceActivationCost::Discard
                        | SourceActivationCost::ReturnToHand
                        | SourceActivationCost::Exert,
                )
                | ExtraActivationCost::RevealSource(_)
                | ExtraActivationCost::SourceCounter { .. }
                | ExtraActivationCost::ExileSource { .. }
                | ExtraActivationCost::Unattach { self_source: true }
        )
    }) {
        return true;
    }
    cost.iter().any(|c| {
        matches!(
            c,
            v2::Cost::SacrificeSelf
                | v2::Cost::ExileSelf
                | v2::Cost::DiscardSelf
                | v2::Cost::ExertSelf
                | v2::Cost::UnattachSelf
                | v2::Cost::ReturnToHand {
                    subject: v2::SubjectRef::SelfObject,
                }
                | v2::Cost::PutCounters {
                    subject: v2::SubjectRef::SelfObject,
                    ..
                }
                | v2::Cost::RemoveCounters {
                    subject: Some(v2::SubjectRef::SelfObject) | None,
                    ..
                }
                | v2::Cost::RemoveEitherCounter {
                    subject: Some(v2::SubjectRef::SelfObject) | None,
                    ..
                }
                | v2::Cost::PutZone {
                    subject: v2::SubjectRef::SelfObject,
                    ..
                }
        )
    })
}

fn extract_inline_self_cost_increase(
    eff: &v2::Effect,
) -> Option<(
    Option<&v2::ManaCost>,
    Option<&v2::ValueExpr>,
    Option<&v2::ConditionExpr>,
)> {
    match eff {
        v2::Effect::ApplyContinuous {
            effect,
            duration: v2::Duration::Permanent | v2::Duration::Instant,
        } => {
            if let v2::StaticAbility::ActivationCostModifier {
                scope: v2::ActivationCostScope::ThisAbility,
                activator: None,
                delta,
                less: false,
                scale,
                min_mana: None,
                condition,
            } = effect.as_ref()
            {
                return Some((Some(delta), scale.as_ref(), condition.as_ref()));
            }
            None
        }
        _ => None,
    }
}

fn try_lower_put_zone_activation_cost(
    subject: &v2::SubjectRef,
    dest: &v2::ZoneDest,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<spellwake_engine::activated::PutZoneActivationCost>> {
    use spellwake_engine::activated::{CostExileZone, PutZoneActivationCost};
    use spellwake_engine::object_identity::ObjectDestination;

    let to_dest = match (dest.zone, dest.library_position) {
        (v2::ZoneKind::Library, Some(v2::LibraryPosition::Top)) => ObjectDestination::LibraryTop,
        (v2::ZoneKind::Library, Some(v2::LibraryPosition::Bottom)) => {
            ObjectDestination::LibraryBottom
        }
        (v2::ZoneKind::Graveyard, None) => ObjectDestination::Graveyard,
        _ => return Ok(None),
    };

    if matches!(subject, v2::SubjectRef::SelfObject)
        && matches!(
            to_dest,
            ObjectDestination::LibraryTop | ObjectDestination::LibraryBottom
        )
    {
        return Ok(Some(PutZoneActivationCost {
            self_source: true,
            from_linked_exile: false,
            from_zone: CostExileZone::Battlefield,
            to_dest,
            count: NonZeroU8::MIN,
            filter: None,
        }));
    }

    let (flt, count_u8): (&v2::ObjectFilter, u8) = match subject {
        v2::SubjectRef::Group(f) => (f.as_ref(), 1),
        v2::SubjectRef::Counted {
            filter,
            count:
                v2::CountSpec {
                    count: v2::ValueExpr::Const(n),
                    up_to: false,
                    any_number: false,
                },
        } if *n >= 1 => {
            let Ok(n_u8) = u8::try_from(*n) else {
                return Ok(None);
            };
            (filter.as_ref(), n_u8)
        }
        _ => return Ok(None),
    };
    let Some(count) = NonZeroU8::new(count_u8) else {
        return Ok(None);
    };

    let is_linked_exile = flt.flags.contains(v2::FilterFlags::EXILED_WITH_SELF);
    if is_linked_exile && to_dest == ObjectDestination::Graveyard {
        let mut stripped = flt.clone();
        stripped.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
        stripped.zones.clear();
        let obj_filter = if stripped.is_empty()
            || (stripped.any_card
                && stripped.any_types.is_empty()
                && stripped.all_types.is_empty()
                && stripped.forbidden_types.is_empty()
                && stripped.subtypes.is_empty()
                && stripped.predicates.is_empty())
        {
            None
        } else {
            Some(lower_object_filter(&stripped, ctx)?)
        };
        return Ok(Some(PutZoneActivationCost {
            self_source: false,
            from_linked_exile: true,
            from_zone: CostExileZone::Battlefield,
            to_dest,
            count,
            filter: obj_filter,
        }));
    }

    let from_zone = match flt.zones.as_slice() {
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Hand,
                owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
            },
        ] => CostExileZone::Hand,
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Graveyard,
                owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
            },
        ] => CostExileZone::Graveyard,
        _ => return Ok(None),
    };
    let mut stripped = flt.clone();
    stripped.zones.clear();
    let obj_filter = if stripped.is_empty()
        || (stripped.any_card
            && stripped.any_types.is_empty()
            && stripped.all_types.is_empty()
            && stripped.forbidden_types.is_empty()
            && stripped.subtypes.is_empty()
            && stripped.predicates.is_empty())
    {
        None
    } else {
        Some(lower_object_filter(&stripped, ctx)?)
    };
    Ok(Some(PutZoneActivationCost {
        self_source: false,
        from_linked_exile: false,
        from_zone,
        to_dest,
        count,
        filter: obj_filter,
    }))
}

fn extract_inline_self_cost_reduction(
    eff: &v2::Effect,
) -> Option<(
    Option<&v2::ManaCost>,
    Option<&v2::ValueExpr>,
    Option<&v2::ConditionExpr>,
)> {
    match eff {
        v2::Effect::ApplyContinuous {
            effect,
            duration: v2::Duration::Permanent | v2::Duration::Instant,
        } => {
            if let v2::StaticAbility::ActivationCostModifier {
                scope: v2::ActivationCostScope::ThisAbility,
                activator: None,
                delta,
                less: true,
                scale,
                min_mana: None,
                condition,
            } = effect.as_ref()
            {
                return Some((Some(delta), scale.as_ref(), condition.as_ref()));
            }
            None
        }
        v2::Effect::BindVariable {
            var: v2::VarName::X,
            expr,
            body,
        } => {
            if let [
                v2::Effect::ApplyContinuous {
                    effect,
                    duration: v2::Duration::Permanent | v2::Duration::Instant,
                },
            ] = body.as_slice()
                && let v2::StaticAbility::ActivationCostModifier {
                    scope: v2::ActivationCostScope::ThisAbility,
                    activator: None,
                    delta,
                    less: true,
                    scale: None,
                    min_mana: None,
                    condition,
                } = effect.as_ref()
                && matches!(delta.symbols.as_slice(), [v2::ManaSymbol::VariableX])
            {
                return Some((None, Some(expr), condition.as_ref()));
            }
            None
        }
        _ => None,
    }
}

fn extract_self_ability_target_filter(
    condition: &v2::ConditionExpr,
) -> Option<(&v2::ObjectFilter, NonZeroU8)> {
    let is_self_ability = |s: &v2::SubjectRef| {
        matches!(
            s,
            v2::SubjectRef::SelfObject
                | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSource)
        )
    };
    match condition {
        v2::ConditionExpr::TargetsFilter { subject, filter }
            if is_self_ability(subject) && filter.zones.is_empty() =>
        {
            Some((filter, NonZeroU8::MIN))
        }
        v2::ConditionExpr::SubjectMatches { subject, filter } if is_self_ability(subject) => {
            let [v2::FilterPredicate::TargetsSubject(tgt_subj)] = filter.predicates.as_slice()
            else {
                return None;
            };
            let mut bare = filter.as_ref().clone();
            bare.predicates.clear();
            if bare != v2::ObjectFilter::default() {
                return None;
            }
            match tgt_subj.as_ref() {
                v2::SubjectRef::Counted {
                    filter: tf,
                    count:
                        v2::CountSpec {
                            count: v2::ValueExpr::Const(n),
                            up_to: false,
                            any_number: false,
                        },
                } if tf.zones.is_empty() && *n >= 1 => {
                    let min_targets = u8::try_from(*n).ok().and_then(NonZeroU8::new)?;
                    Some((tf.as_ref(), min_targets))
                }
                v2::SubjectRef::Group(tf) | v2::SubjectRef::All(tf) | v2::SubjectRef::Each(tf)
                    if tf.zones.is_empty() =>
                {
                    Some((tf.as_ref(), NonZeroU8::MIN))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn lower_pure_generic_discount_u8(delta: Option<&v2::ManaCost>) -> LowerResult<u8> {
    let Some(delta) = delta else {
        return Ok(1);
    };
    let mut generic_total: u8 = 0;
    for sym in &delta.symbols {
        match sym {
            v2::ManaSymbol::Generic(n) => {
                generic_total = generic_total
                    .checked_add(
                        u8::try_from(*n)
                            .map_err(|_| LoweringError::Unsupported("v2:cost-overflow"))?,
                    )
                    .ok_or(LoweringError::Unsupported(
                        "v2:activated:cost-reduction-overflow",
                    ))?;
            }
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:activated:cost-reduction-non-generic",
                ));
            }
        }
    }
    if generic_total == 0 {
        return Err(LoweringError::Unsupported(
            "v2:activated:cost-reduction-zero",
        ));
    }
    Ok(generic_total)
}

fn lower_inline_activation_cost_reduction(
    delta: Option<&v2::ManaCost>,
    scale: Option<&v2::ValueExpr>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineValueExpr> {
    let generic_total = lower_pure_generic_discount_u8(delta)?;
    match scale {
        None => Ok(EngineValueExpr::Literal(RulesInteger::from(i64::from(
            generic_total,
        )))),
        Some(scale_expr) => {
            let mut ve = lower_value_expr(scale_expr, ctx)?;
            if !ve.is_world_evaluable() {
                return Err(LoweringError::Unsupported(
                    "v2:activated:cost-reduction-nonworld",
                ));
            }
            if generic_total > 1 {
                ve = EngineValueExpr::Scale {
                    expr: Box::new(ve),
                    factor: RulesInteger::from(i64::from(generic_total)),
                };
            }
            Ok(ve)
        }
    }
}

/// Lower one `v2::Cost` atom into an engine [`ExtraActivationCost`].
pub(crate) fn lower_extra_cost_atom(
    cost: &v2::Cost,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ExtraActivationCost> {
    match cost {
        v2::Cost::PayAcorn(expr) => {
            let val = lower_value_expr(expr, ctx)?;
            Ok(ExtraActivationCost::PayAcorn(val))
        }
        v2::Cost::UninstallDieResult { value } => Ok(ExtraActivationCost::UninstallDieResult {
            value: Some(u16::from(*value)),
        }),
        v2::Cost::ChooseLetterRange { .. } => Err(LoweringError::Unsupported("v2:cost:pay-acorn")),
        v2::Cost::TapSelf => Ok(ExtraActivationCost::TapSource),
        v2::Cost::UntapSelf => Ok(ExtraActivationCost::SourceAction(
            SourceActivationCost::Untap,
        )),
        v2::Cost::SacrificeSelf => Ok(ExtraActivationCost::SacrificeSource),
        v2::Cost::ExileSelf => Ok(ExtraActivationCost::ExileSource {
            from_graveyard: false,
            from_hand: false,
            granting_source: false,
        }),
        v2::Cost::ExileGrantingSource => Ok(ExtraActivationCost::ExileSource {
            from_graveyard: false,
            from_hand: false,
            granting_source: true,
        }),
        v2::Cost::ExileSelfFromGraveyard => Ok(ExtraActivationCost::ExileSource {
            from_graveyard: true,
            from_hand: false,
            granting_source: false,
        }),
        v2::Cost::ExileSelfFromHand => Ok(ExtraActivationCost::ExileSource {
            from_graveyard: false,
            from_hand: true,
            granting_source: false,
        }),
        v2::Cost::ExertSelf => Ok(ExtraActivationCost::SourceAction(
            SourceActivationCost::Exert,
        )),
        v2::Cost::UnattachSelf => Ok(ExtraActivationCost::Unattach { self_source: true }),
        v2::Cost::Forage => Ok(ExtraActivationCost::Forage),
        v2::Cost::Mana(mc) if is_energy_only_mana_symbols(mc) => {
            let amt = i64::try_from(mc.symbols.len())
                .map_err(|_| LoweringError::Unsupported("v2:cost:energy-overflow"))?;
            ctx.last_energy_paid = true;
            Ok(ExtraActivationCost::PayEnergy(
                spellwake_engine::program::ValueExpr::literal(amt),
            ))
        }
        v2::Cost::Mana(mc) => {
            let (mana, x, hybrids, snow) = lower_v2_mana_cost(mc)?;
            if x != 0 || !hybrids.is_empty() {
                return Err(LoweringError::Unsupported("v2:cost:extra-complex-mana"));
            }
            if snow > 0 && mana == ManaCost::free() {
                let nz =
                    NonZeroU8::new(snow).ok_or(LoweringError::Unsupported("v2:cost:zero-snow"))?;
                return Ok(ExtraActivationCost::PaySnowMana(nz));
            }
            if snow > 0 {
                return Err(LoweringError::Unsupported("v2:cost:mixed-snow-extra-mana"));
            }
            Ok(ExtraActivationCost::PayMana(mana))
        }
        v2::Cost::PayLife(val) => match val {
            v2::ValueExpr::Const(n) if *n > 0 => {
                let amt = u16::try_from(*n)
                    .map_err(|_| LoweringError::Unsupported("v2:cost:life-overflow"))?;
                Ok(ExtraActivationCost::PayLife(ExtraLifeCost::Fixed(amt)))
            }
            v2::ValueExpr::HalfUnits(h) if *h > 0 => {
                let amt = u16::try_from(*h)
                    .map_err(|_| LoweringError::Unsupported("v2:cost:life-overflow"))?;
                Ok(ExtraActivationCost::PayLife(ExtraLifeCost::HalfUnits(amt)))
            }
            v2::ValueExpr::Var(v2::VarName::X) => {
                Ok(ExtraActivationCost::PayLife(ExtraLifeCost::ChosenX))
            }
            v2::ValueExpr::Div {
                expr,
                denom: 2,
                rounding: _,
            } if matches!(
                expr.as_ref(),
                v2::ValueExpr::PlayerStat {
                    player: v2::PlayerRef::You,
                    stat: spellwake_oracle_compiler::ast::PlayerStatKind::LifeTotal
                }
            ) =>
            {
                Ok(ExtraActivationCost::PayLife(ExtraLifeCost::HalfRoundedUp))
            }
            other => {
                let expr = lower_value_expr(other, ctx)?;
                Ok(ExtraActivationCost::PayLife(ExtraLifeCost::Expr(Box::new(
                    expr,
                ))))
            }
        },
        v2::Cost::PayAnyAmountLife => Ok(ExtraActivationCost::PayLife(ExtraLifeCost::ChosenX)),
        v2::Cost::PayEnergy(val) => match val {
            v2::ValueExpr::Const(n) if *n > 0 => {
                let _ = u16::try_from(*n)
                    .map_err(|_| LoweringError::Unsupported("v2:cost:energy-overflow"))?;
                ctx.last_energy_paid = true;
                Ok(ExtraActivationCost::PayEnergy(
                    spellwake_engine::program::ValueExpr::literal(i64::from(*n)),
                ))
            }
            other => {
                let expr = lower_value_expr(other, ctx)?;
                ctx.last_energy_paid = true;
                Ok(ExtraActivationCost::PayEnergy(expr))
            }
        },
        v2::Cost::Mill(val) => {
            let nz = value_to_nonzero_u8(val, "v2:cost:mill-count")?;
            Ok(ExtraActivationCost::Mill(nz))
        }
        v2::Cost::CollectEvidence(val) => {
            let expr = match val {
                v2::ValueExpr::Const(v) if *v > 0 => EngineValueExpr::literal(i64::from(*v)),
                v2::ValueExpr::Const(_) => {
                    return Err(LoweringError::Unsupported("v2:cost:evidence-overflow"));
                }
                _ => crate::v2_lowering::value::lower_value_expr(val, ctx)?,
            };
            Ok(ExtraActivationCost::CollectEvidence(Box::new(expr)))
        }
        v2::Cost::Blight(val) => {
            let opt_count = value_to_opt_nonzero_u8(val, "v2:cost:blight-count")?;
            Ok(ExtraActivationCost::Blight(opt_count))
        }
        v2::Cost::Waterbend(mc) => {
            let (mana, x_symbols, hybrids, snow) = lower_v2_mana_cost(mc)?;
            if !hybrids.is_empty() || snow != 0 {
                return Err(LoweringError::Unsupported("v2:mana:non-fixed-mana-cost"));
            }
            Ok(ExtraActivationCost::Waterbend { mana, x_symbols })
        }
        v2::Cost::DiscardHand => Ok(ExtraActivationCost::DiscardCards {
            filter: ObjectFilter::any(),
            count: None,
            whole_hand: true,
            random: false,
            distinct_names: false,
        }),
        v2::Cost::Discard {
            count,
            filter,
            random,
        } => {
            let (obj_filter, distinct_names) = match filter {
                Some(f) if f.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) => {
                    let mut cleaned = f.clone();
                    cleaned.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
                    (lower_object_filter(&cleaned, ctx)?, true)
                }
                Some(f) => (lower_object_filter(f, ctx)?, false),
                None => (ObjectFilter::any(), false),
            };
            let opt_count = value_to_opt_nonzero_u8(count, "v2:cost:discard-count")?;
            Ok(ExtraActivationCost::DiscardCards {
                filter: obj_filter,
                count: opt_count,
                whole_hand: false,
                random: *random,
                distinct_names,
            })
        }
        v2::Cost::Sacrifice { count, filter } => {
            let (obj_filter, distinct_names) =
                if filter.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
                    let mut cleaned = filter.clone();
                    cleaned.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
                    (lower_object_filter(&cleaned, ctx)?, true)
                } else {
                    (lower_object_filter(filter, ctx)?, false)
                };
            let (opt_count, count_expr) =
                if let Ok(c) = value_to_opt_nonzero_u8(count, "v2:cost:sacrifice-count") {
                    (c, None)
                } else {
                    let expr = super::value::lower_value_expr(count, ctx)?;
                    if !expr.is_world_evaluable() {
                        return Err(LoweringError::Unsupported("v2:cost:sacrifice-count"));
                    }
                    (None, Some(Box::new(expr)))
                };
            Ok(ExtraActivationCost::SacrificePermanent {
                filter: obj_filter,
                count: opt_count,
                distinct_names,
                count_expr,
            })
        }
        v2::Cost::TapUntapped { count, filter } => {
            let exclude_source = filter.flags.contains(v2::FilterFlags::EXCLUDE_SELF);
            let mut cleaned = filter.clone();
            let min_total_power = if let Some((op, val)) =
                super::effect::extract_min_total_power_bound(&mut cleaned.stat_bounds)
            {
                let base = super::value::lower_value_const(&val)
                    .ok_or(LoweringError::Unsupported("v2:filter:dynamic-power-bound"))?;
                let adjusted = match op {
                    spellwake_oracle_compiler::ast::CompareOp::Ge => base,
                    spellwake_oracle_compiler::ast::CompareOp::Gt => base.saturating_add(1),
                    _ => return Err(LoweringError::Unsupported("v2:filter:dynamic-power-bound")),
                };
                let power = u16::try_from(adjusted)
                    .map_err(|_| LoweringError::Unsupported("v2:filter:dynamic-power-bound"))?;
                Some(power)
            } else {
                None
            };
            let obj_filter = lower_object_filter(&cleaned, ctx)?;
            let opt_count = value_to_opt_nonzero_u8(count, "v2:cost:tap-count")?;
            ctx.last_tapped_cost = true;
            Ok(ExtraActivationCost::TapPermanent {
                filter: obj_filter,
                count: opt_count,
                exclude_source,
                min_total_power,
            })
        }
        v2::Cost::UntapTapped { count, filter } => {
            let exclude_source = filter.flags.contains(v2::FilterFlags::EXCLUDE_SELF);
            let obj_filter = lower_object_filter(filter, ctx)?;
            let nz = value_to_nonzero_u8(count, "v2:cost:untap-count")?;
            Ok(ExtraActivationCost::UntapPermanent {
                filter: obj_filter,
                count: nz,
                exclude_source,
            })
        }
        v2::Cost::ReturnToHand { subject } => match subject {
            v2::SubjectRef::SelfObject => Ok(ExtraActivationCost::SourceAction(
                SourceActivationCost::ReturnToHand,
            )),
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::It) => Ok(ExtraActivationCost::SourceAction(
                SourceActivationCost::ReturnToHand,
            )),
            v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
                let exclude_source = f.flags.contains(v2::FilterFlags::EXCLUDE_SELF);
                let obj_filter = lower_object_filter(f, ctx)?;
                Ok(ExtraActivationCost::BouncePermanent {
                    filter: obj_filter,
                    count: Some(NonZeroU8::MIN),
                    exclude_source,
                    for_beam_me_up: false,
                    for_granted_beam_me_up: false,
                })
            }
            v2::SubjectRef::Counted { filter, count } => {
                if count.up_to || count.any_number {
                    return Err(LoweringError::Unsupported("v2:cost:variable-bounce-cost"));
                }
                let exclude_source = filter.flags.contains(v2::FilterFlags::EXCLUDE_SELF);
                let obj_filter = lower_object_filter(filter, ctx)?;
                let opt_count = value_to_opt_nonzero_u8(&count.count, "v2:cost:bounce-count")?;
                Ok(ExtraActivationCost::BouncePermanent {
                    filter: obj_filter,
                    count: opt_count,
                    exclude_source,
                    for_beam_me_up: false,
                    for_granted_beam_me_up: false,
                })
            }
            _ => Err(LoweringError::Unsupported("v2:cost:return-subject")),
        },
        v2::Cost::Exile {
            count,
            filter,
            from,
        } => {
            let zone = lower_cost_exile_zone(from, filter)?;
            let exclude_source = filter.flags.contains(v2::FilterFlags::EXCLUDE_SELF);
            let (obj_filter, distinct_names) =
                if filter.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
                    let mut cleaned = filter.clone();
                    cleaned.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
                    (lower_object_filter(&cleaned, ctx)?, true)
                } else {
                    (lower_object_filter(filter, ctx)?, false)
                };
            let (opt_count, count_expr) =
                if let Ok(c) = value_to_opt_nonzero_u8(count, "v2:cost:exile-count") {
                    (c, None)
                } else {
                    let expr = super::value::lower_value_expr(count, ctx)?;
                    if !expr.is_world_evaluable() {
                        return Err(LoweringError::Unsupported("v2:cost:exile-count"));
                    }
                    (None, Some(Box::new(expr)))
                };
            ctx.last_exiled_cost = true;
            Ok(ExtraActivationCost::ExileObjects {
                zone,
                filter: obj_filter,
                count: opt_count,
                exclude_source,
                count_expr,
                share_card_type: false,
                distinct_names,
            })
        }
        v2::Cost::ExileTop { zone, count } => {
            if !matches!(zone.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default) {
                return Err(LoweringError::Unsupported("v2:cost:exile-top-zone"));
            }
            match zone.zone {
                v2::ZoneKind::Library => {
                    let opt_count = value_to_opt_nonzero_u8(count, "v2:cost:exile-top-count")?;
                    Ok(ExtraActivationCost::ExileTopLibrary {
                        count: opt_count,
                        face_down: false,
                    })
                }
                v2::ZoneKind::Graveyard => {
                    let opt_count = value_to_opt_nonzero_u8(count, "v2:cost:exile-top-count")?;
                    Ok(ExtraActivationCost::ExileObjects {
                        zone: CostExileZone::GraveyardTopMatching,
                        filter: ObjectFilter::any(),
                        count: opt_count,
                        exclude_source: false,
                        count_expr: None,
                        share_card_type: false,
                        distinct_names: false,
                    })
                }
                _ => Err(LoweringError::Unsupported("v2:cost:exile-top-zone")),
            }
        }
        v2::Cost::RevealFromHand { count, filter } => {
            if matches!(count, v2::ValueExpr::Const(1)) && is_bare_any_card_filter(filter) {
                return Ok(ExtraActivationCost::RevealSource(
                    RevealCostTarget::SourceFromHand,
                ));
            }
            if matches!(count, v2::ValueExpr::Var(v2::VarName::X))
                && is_bare_any_card_filter(filter)
            {
                return Ok(ExtraActivationCost::RevealHand {
                    filter: ObjectFilter::any(),
                    count: None,
                    allow_controlled: false,
                    whole_hand: true,
                });
            }
            let obj_filter = lower_object_filter(filter, ctx)?;
            let opt_count = value_to_opt_nonzero_u8(count, "v2:cost:reveal-count")?;
            Ok(ExtraActivationCost::RevealHand {
                filter: obj_filter,
                count: opt_count,
                allow_controlled: false,
                whole_hand: false,
            })
        }
        v2::Cost::PutCounters {
            kind,
            count,
            subject,
        } => {
            let ck = super::atoms::lower_counter_kind(kind)?;
            if !ck.is_permanent() {
                return Err(LoweringError::Unsupported("v2:cost:non-permanent-counter"));
            }
            let nz = value_to_nonzero_u8(count, "v2:cost:put-counter-count")?;
            match subject {
                v2::SubjectRef::SelfObject => Ok(ExtraActivationCost::SourceCounter {
                    kind: ck,
                    delta: CounterCostDelta::Add(nz),
                }),
                v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) => {
                    let obj_filter = lower_object_filter(f, ctx)?;
                    Ok(ExtraActivationCost::PutPermanentCounters {
                        kind: ck,
                        count: nz,
                        filter: obj_filter,
                    })
                }
                _ => Err(LoweringError::Unsupported("v2:cost:put-counter-subject")),
            }
        }
        v2::Cost::RemoveCounters {
            kind,
            count,
            subject,
            all,
        } => {
            let ck_opt = match kind {
                v2::CounterKind::Any => None,
                other => {
                    let ck = super::atoms::lower_counter_kind(other)?;
                    if !ck.is_permanent() {
                        return Err(LoweringError::Unsupported("v2:cost:non-permanent-counter"));
                    }
                    Some(ck)
                }
            };
            let opt_count = if *all {
                None
            } else {
                value_to_opt_nonzero_u8(count, "v2:cost:remove-counter-count")?
            };
            match subject {
                None | Some(v2::SubjectRef::SelfObject) => {
                    ctx.last_counter_removed_cost = true;
                    if let Some(ck) = ck_opt {
                        let delta = if *all {
                            CounterCostDelta::RemoveAll
                        } else {
                            match opt_count {
                                Some(nz) => CounterCostDelta::Remove(nz),
                                None => CounterCostDelta::RemoveX,
                            }
                        };
                        Ok(ExtraActivationCost::SourceCounter { kind: ck, delta })
                    } else {
                        Ok(ExtraActivationCost::RemovePermanentCounters {
                            kind: None,
                            count: opt_count,
                            all: *all,
                            filter: ObjectFilter::self_object(),
                        })
                    }
                }
                Some(
                    v2::SubjectRef::Group(f)
                    | v2::SubjectRef::Each(f)
                    | v2::SubjectRef::All(f)
                    | v2::SubjectRef::Counted { filter: f, .. },
                ) => {
                    let obj_filter = lower_object_filter(f, ctx)?;
                    ctx.last_counter_removed_cost = true;
                    Ok(ExtraActivationCost::RemovePermanentCounters {
                        kind: ck_opt,
                        count: opt_count,
                        all: *all,
                        filter: obj_filter,
                    })
                }
                Some(
                    v2::SubjectRef::Compound(parts)
                    | v2::SubjectRef::CompoundChoice { items: parts, .. },
                ) if parts.len() == 2 => {
                    fn extract_flt(p: &v2::SubjectRef) -> Option<&v2::ObjectFilter> {
                        match p {
                            v2::SubjectRef::Group(f)
                            | v2::SubjectRef::Counted { filter: f, .. } => Some(f.as_ref()),
                            _ => None,
                        }
                    }
                    let (Some(f1), Some(f2)) = (extract_flt(&parts[0]), extract_flt(&parts[1]))
                    else {
                        return Err(LoweringError::Unsupported("v2:cost:remove-counter-subject"));
                    };
                    let o1 = lower_object_filter(f1, ctx)?;
                    let o2 = lower_object_filter(f2, ctx)?;
                    let (c1, c1_extra) = o1.clauses();
                    let (c2, c2_extra) = o2.clauses();
                    if c1_extra.is_some() || c2_extra.is_some() {
                        return Err(LoweringError::Unsupported("v2:cost:remove-counter-subject"));
                    }
                    let combined = ObjectFilter::any_of(&[c1, c2])
                        .ok_or(LoweringError::Unsupported("v2:cost:remove-counter-subject"))?;
                    ctx.last_counter_removed_cost = true;
                    Ok(ExtraActivationCost::RemovePermanentCounters {
                        kind: ck_opt,
                        count: opt_count,
                        all: *all,
                        filter: combined,
                    })
                }
                Some(_) => Err(LoweringError::Unsupported("v2:cost:remove-counter-subject")),
            }
        }
        v2::Cost::Or(a, b) => {
            if let Some(combined) = try_lower_behold_or_cost(a, b, ctx)? {
                return Ok(combined);
            }
            let left = lower_extra_cost_atom(a, ctx)?;
            let right = lower_extra_cost_atom(b, ctx)?;
            Ok(ExtraActivationCost::Either(Box::new(left), Box::new(right)))
        }
        v2::Cost::RemoveEitherCounter {
            kind1,
            kind2,
            subject,
        } => {
            let left = lower_extra_cost_atom(
                &v2::Cost::RemoveCounters {
                    kind: kind1.clone(),
                    count: v2::ValueExpr::Const(1),
                    subject: subject.clone(),
                    all: false,
                },
                ctx,
            )?;
            let right = lower_extra_cost_atom(
                &v2::Cost::RemoveCounters {
                    kind: kind2.clone(),
                    count: v2::ValueExpr::Const(1),
                    subject: subject.clone(),
                    all: false,
                },
                ctx,
            )?;
            Ok(ExtraActivationCost::Either(Box::new(left), Box::new(right)))
        }
        v2::Cost::ScaledMana { base, scale } => {
            if let Some(amt) = extract_energy_cost_amount_scaled(base, scale, ctx)? {
                ctx.last_energy_paid = true;
                return match amt {
                    EnergyCostAmt::Fixed(n) => Ok(ExtraActivationCost::PayEnergy(
                        spellwake_engine::program::ValueExpr::literal(i64::from(n)),
                    )),
                    EnergyCostAmt::Dynamic(expr) => Ok(ExtraActivationCost::PayEnergy(expr)),
                };
            }
            if let v2::ValueExpr::Const(n) = scale
                && let Ok(times) = usize::try_from(*n)
                && (1..=32).contains(&times)
                && !base.symbols.is_empty()
            {
                let mut repeated = Vec::with_capacity(base.symbols.len().saturating_mul(times));
                for _ in 0..times {
                    repeated.extend(base.symbols.iter().cloned());
                }
                let mc = lower_v2_fixed_mana_cost(&v2::ManaCost { symbols: repeated })?;
                return Ok(ExtraActivationCost::PayMana(mc));
            }
            if !base.symbols.is_empty() {
                let mc = lower_v2_fixed_mana_cost(base)?;
                let prev_self = ctx.self_antecedent;
                ctx.self_antecedent = true;
                let scale_res = crate::v2_lowering::value::lower_value_expr(scale, ctx);
                ctx.self_antecedent = prev_self;
                let scale_expr = scale_res?;
                let _ = (mc, scale_expr);
                return Err(LoweringError::Unsupported("v2:cost:unsupported-atom"));
            }
            Err(LoweringError::Unsupported("v2:cost:unsupported-atom"))
        }
        v2::Cost::Behold(filter) => {
            if !filter.zones.is_empty() || filter.controller.is_some() {
                return Err(LoweringError::Unsupported("v2:cost:behold-scoped"));
            }
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok(ExtraActivationCost::RevealHand {
                filter: obj_filter,
                count: Some(NonZeroU8::MIN),
                allow_controlled: true,
                whole_hand: false,
            })
        }
        v2::Cost::BeholdCount { count, filter } => {
            if !filter.zones.is_empty() || filter.controller.is_some() {
                return Err(LoweringError::Unsupported("v2:cost:behold-scoped"));
            }
            let obj_filter = lower_object_filter(filter, ctx)?;
            let nz = value_to_nonzero_u8(count, "v2:cost:behold-count")?;
            Ok(ExtraActivationCost::RevealHand {
                filter: obj_filter,
                count: Some(nz),
                allow_controlled: true,
                whole_hand: false,
            })
        }
        v2::Cost::DiscardSelf => Ok(ExtraActivationCost::SourceAction(
            SourceActivationCost::Discard,
        )),
        v2::Cost::PutSelfFromGraveyard { .. } => Err(LoweringError::Unsupported(
            "v2:cost:put-self-from-graveyard",
        )),
        v2::Cost::PutZone { subject, dest } => {
            if is_process_exiled_card_cost(subject, dest) {
                Ok(ExtraActivationCost::ProcessExiledCard)
            } else if let Some(count) = extract_move_exiled_with_self_to_gy_count(subject, dest) {
                let _ = count;
                Err(LoweringError::Unsupported("v2:cost:unsupported-atom"))
            } else {
                Err(LoweringError::Unsupported("v2:cost:unsupported-atom"))
            }
        }
        v2::Cost::ExileTopMatching {
            zone,
            filter,
            count,
        } => {
            if zone.zone != v2::ZoneKind::Graveyard
                || !matches!(zone.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
            {
                return Err(LoweringError::Unsupported("v2:cost:exile-top-matching"));
            }
            let obj_filter = lower_object_filter(filter, ctx)?;
            let cnt = match count {
                v2::ValueExpr::Var(v2::VarName::X) => None,
                other => Some(value_to_nonzero_u8(other, "v2:cost:exile-top-matching")?),
            };
            Ok(ExtraActivationCost::ExileObjects {
                zone: CostExileZone::GraveyardTopMatching,
                filter: obj_filter,
                count: cnt,
                exclude_source: false,
                count_expr: None,
                share_card_type: false,
                distinct_names: false,
            })
        }
        v2::Cost::PayObjectManaCost { .. } => {
            Err(LoweringError::Unsupported("v2:cost:pay-object-mana-cost"))
        }
        v2::Cost::RollDie { sides, count } => {
            if *sides < 2 || *count == 0 {
                return Err(LoweringError::Unsupported("v2:cost:roll-die"));
            }
            let Some(sides_nz) = NonZeroU8::new(*sides) else {
                return Err(LoweringError::Unsupported("v2:cost:roll-die"));
            };
            let Some(count_nz) = NonZeroU8::new(*count) else {
                return Err(LoweringError::Unsupported("v2:cost:roll-die"));
            };
            Ok(ExtraActivationCost::RollDie {
                sides: sides_nz,
                count: count_nz,
            })
        }
        v2::Cost::ChooseCharacteristic(v2::CharacteristicKind::CreatureType) => Ok(
            ExtraActivationCost::SourceAction(SourceActivationCost::ChooseCreatureType),
        ),
        v2::Cost::ChooseCharacteristic(_) => {
            Err(LoweringError::Unsupported("v2:cost:choose-characteristic"))
        }
        v2::Cost::ChooseColorFrom(_) => {
            Err(LoweringError::Unsupported("v2:cost:choose-color-from"))
        }
        v2::Cost::PayCostAnyNumberOfTimes(_) => Err(LoweringError::Unsupported(
            "v2:cost:pay-any-number-of-times",
        )),
        v2::Cost::PayCostUpToTimes { .. } => {
            Err(LoweringError::Unsupported("v2:cost:pay-up-to-times"))
        }
        v2::Cost::UnattachEquipment => Ok(ExtraActivationCost::Unattach { self_source: false }),
        v2::Cost::ChooseObject(subject) => lower_choose_object_cost(subject, ctx),
        v2::Cost::ChooseKeyword(_) => Err(LoweringError::Unsupported("v2:cost:choose-keyword")),
        v2::Cost::RevealChosenPlayer => Ok(ExtraActivationCost::RevealSource(
            RevealCostTarget::ChosenPlayer,
        )),
        v2::Cost::MarkUnmarkedNodeOfSelf => Ok(ExtraActivationCost::MarkUnmarkedNodeOfSelf),
        v2::Cost::VocalAction(spec) => {
            ctx.require_tabletop_honor_system()?;
            Ok(ExtraActivationCost::TabletopHonorAction {
                prompt: format_vocal_cost_prompt(spec).into_boxed_str(),
            })
        }
        v2::Cost::ThrowIntoAir {
            min_height_feet,
            while_seated,
            ..
        } => {
            ctx.require_tabletop_honor_system()?;
            let seated = if *while_seated { " while seated" } else { "" };
            Ok(ExtraActivationCost::TabletopHonorAction {
                prompt: format!(
                    "Throw this permanent into the air at least {min_height_feet} feet above your head{seated}"
                )
                .into_boxed_str(),
            })
        }
        v2::Cost::PayAnyAmountMana => Err(LoweringError::Unsupported("v2:cost:unsupported-atom")),
        v2::Cost::HavePlayerGainLife { player, amount } => {
            let recipient = match player {
                v2::PlayerRef::AnyOpponent => {
                    spellwake_engine::activated::LifeGainCostRecipient::AnOpponent
                }
                v2::PlayerRef::EachOtherPlayer => {
                    spellwake_engine::activated::LifeGainCostRecipient::EachOtherPlayer
                }
                v2::PlayerRef::You => {
                    spellwake_engine::activated::LifeGainCostRecipient::Controller
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:cost:have-player-gain-life",
                    ));
                }
            };
            let amt = value_to_nonzero_u8(amount, "v2:stage4c:cost:have-player-gain-life")?.get();
            Ok(ExtraActivationCost::HavePlayerGainLife {
                recipient,
                amount: amt,
            })
        }
        v2::Cost::SkipNextTurn => Err(LoweringError::Unsupported("v2:cost:skip-next-turn")),
        v2::Cost::PhysicalTabletopAction(act) => {
            ctx.require_tabletop_honor_system()?;
            Ok(ExtraActivationCost::TabletopHonorAction {
                prompt: format_physical_cost_prompt(*act).into_boxed_str(),
            })
        }
        v2::Cost::Gobble(expr) => {
            ctx.require_tabletop_honor_system()?;
            let count = match expr {
                v2::ValueExpr::Var(v2::VarName::X) => None,
                other => Some(value_to_nonzero_u8(other, "v2:cost:wave5-unsupported")?),
            };
            Ok(ExtraActivationCost::Gobble { count })
        }
    }
}

pub(crate) fn format_vocal_cost_prompt(spec: &v2::VocalActionSpec) -> String {
    match spec {
        v2::VocalActionSpec::SayPhrase { phrase, .. } => format!("Say \"{phrase}\""),
        v2::VocalActionSpec::SayChosenWord { whispered: true } => {
            "Whisper the chosen word".to_owned()
        }
        v2::VocalActionSpec::SayChosenWord { whispered: false } => "Say the chosen word".to_owned(),
        v2::VocalActionSpec::SayChosenSentence => "Say the chosen sentence".to_owned(),
        v2::VocalActionSpec::SayFlavorText { .. } => "Say its flavor text".to_owned(),
        v2::VocalActionSpec::SayMiddleName { of_player } => match of_player {
            v2::PlayerRef::You => "Say your middle name".to_owned(),
            _ => "Say an opponent's middle name".to_owned(),
        },
        v2::VocalActionSpec::ScreamPhrase { phrase } => {
            format!("Scream \"{phrase}\" at the top of your lungs")
        }
        v2::VocalActionSpec::Growl => "Growl".to_owned(),
        v2::VocalActionSpec::Apologize => "Apologize".to_owned(),
        v2::VocalActionSpec::Compliment { .. } => "Compliment an opponent".to_owned(),
        v2::VocalActionSpec::Insult { .. } => "Insult that creature".to_owned(),
    }
}

pub(crate) fn format_physical_cost_prompt(action: v2::PhysicalCostAction) -> String {
    match action {
        v2::PhysicalCostAction::GiveOpponentNonlandOutsideCard => {
            "Give an opponent a nonland card you own from outside the game".to_owned()
        }
        v2::PhysicalCostAction::DoTheHokeyPokey => "Do the Hokey Pokey".to_owned(),
        v2::PhysicalCostAction::StandUp => "Stand up".to_owned(),
        v2::PhysicalCostAction::FlapYourArms => "Flap your arms".to_owned(),
        v2::PhysicalCostAction::CluckLikeAChicken => "Cluck like a chicken".to_owned(),
        v2::PhysicalCostAction::TellUniqueJokeToBystander => {
            "Tell a joke you haven't told this game to someone outside the game".to_owned()
        }
        v2::PhysicalCostAction::ClapHandsTwice => "Clap your hands twice".to_owned(),
    }
}

fn try_lower_behold_or_cost(
    a: &v2::Cost,
    b: &v2::Cost,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<ExtraActivationCost>> {
    let pair = match (a, b) {
        (
            v2::Cost::RevealFromHand { count, filter },
            v2::Cost::ChooseObject(v2::SubjectRef::Group(choose_f)),
        )
        | (
            v2::Cost::ChooseObject(v2::SubjectRef::Group(choose_f)),
            v2::Cost::RevealFromHand { count, filter },
        ) => (count, filter, choose_f.as_ref()),
        _ => return Ok(None),
    };
    let (count, rev_f, choose_f) = pair;
    if !matches!(count, v2::ValueExpr::Const(1)) {
        return Ok(None);
    }
    if rev_f.controller.is_some()
        || rev_f.any_spell
        || rev_f.is_ability
        || !rev_f.zones.iter().all(|z| {
            z.zone == v2::ZoneKind::Hand
                && matches!(z.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
        })
    {
        return Ok(None);
    }
    if choose_f.controller != Some(ControllerRelation::You)
        || !choose_f.zones.is_empty()
        || choose_f.any_card
        || choose_f.any_spell
        || choose_f.is_ability
    {
        return Ok(None);
    }
    let mut rev_norm = rev_f.clone();
    rev_norm.zones.clear();
    rev_norm.any_card = false;
    let mut choose_norm = choose_f.clone();
    choose_norm.controller = None;
    choose_norm.any_permanent = false;
    let (Ok(rev_ef), Ok(choose_ef)) = (
        lower_object_filter(&rev_norm, ctx),
        lower_object_filter(&choose_norm, ctx),
    ) else {
        return Ok(None);
    };
    if rev_ef != choose_ef {
        return Ok(None);
    }
    Ok(Some(ExtraActivationCost::RevealHand {
        filter: rev_ef,
        count: Some(NonZeroU8::MIN),
        allow_controlled: true,
        whole_hand: false,
    }))
}

fn lower_choose_object_cost(
    subject: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ExtraActivationCost> {
    match subject {
        v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
            let mut zones = Vec::new();
            for zr in &f.zones {
                let sz = match zr.zone {
                    v2::ZoneKind::Battlefield => SourceZoneKind::Battlefield,
                    v2::ZoneKind::Graveyard => SourceZoneKind::Graveyard,
                    v2::ZoneKind::Hand => SourceZoneKind::Hand,
                    v2::ZoneKind::Exile => SourceZoneKind::Exile,
                    v2::ZoneKind::CommandZone => SourceZoneKind::Command,
                    v2::ZoneKind::Stack => SourceZoneKind::Stack,
                    v2::ZoneKind::Library => SourceZoneKind::Library,
                    v2::ZoneKind::OutsideTheGame
                    | v2::ZoneKind::PlanarDeck
                    | v2::ZoneKind::DraftPool
                    | v2::ZoneKind::BoosterPack
                    | v2::ZoneKind::Ante
                    | v2::ZoneKind::Sideboard
                    | v2::ZoneKind::Program
                    | v2::ZoneKind::EnchantedZone
                    | v2::ZoneKind::AbsolutelyRemovedFromTheFreakingGameForever
                    | v2::ZoneKind::WhammyDeck => {
                        return Err(LoweringError::Unsupported("v2:cost:unsupported-atom"));
                    }
                };
                if !zones.contains(&sz) {
                    zones.push(sz);
                }
            }
            if zones.is_empty() {
                zones.push(SourceZoneKind::Battlefield);
            }
            let obj_filter = lower_object_filter(f, ctx)?;
            Ok(ExtraActivationCost::ChooseObject {
                filter: obj_filter,
                zones,
            })
        }
        v2::SubjectRef::Compound(items) | v2::SubjectRef::CompoundChoice { items, .. }
            if !items.is_empty() =>
        {
            let mut iter = items.iter();
            let first = iter
                .next()
                .ok_or(LoweringError::Unsupported("v2:cost:unsupported-atom"))?;
            let mut acc = lower_choose_object_cost(first, ctx)?;
            for next in iter {
                let rhs = lower_choose_object_cost(next, ctx)?;
                acc = ExtraActivationCost::Either(Box::new(acc), Box::new(rhs));
            }
            Ok(acc)
        }
        _ => Err(LoweringError::Unsupported("v2:cost:unsupported-atom")),
    }
}

fn extract_move_exiled_with_self_to_gy_count(
    subject: &v2::SubjectRef,
    dest: &v2::ZoneDest,
) -> Option<u8> {
    if dest.zone != v2::ZoneKind::Graveyard
        || dest.library_position.is_some()
        || dest.under_control.is_some()
        || !matches!(
            dest.owner,
            v2::ZoneOwner::ItsOwner | v2::ZoneOwner::Default | v2::ZoneOwner::ThatPlayer
        )
    {
        return None;
    }
    let (flt, count) = match subject {
        v2::SubjectRef::Group(f) => (f.as_ref(), 1u8),
        v2::SubjectRef::Counted { filter, count } if !count.up_to && !count.any_number => {
            let v2::ValueExpr::Const(n) = count.count else {
                return None;
            };
            let n = u8::try_from(n).ok()?;
            if n == 0 {
                return None;
            }
            (filter.as_ref(), n)
        }
        _ => return None,
    };
    let is_plain_exiled_with_self = flt.flags == v2::FilterFlags::EXILED_WITH_SELF
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && flt.controller.is_none()
        && flt.owner.is_none()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.predicates.is_empty()
        && (flt.zones.is_empty()
            || matches!(
                flt.zones.as_slice(),
                [v2::ZoneRef {
                    zone: v2::ZoneKind::Exile,
                    ..
                }]
            ));
    is_plain_exiled_with_self.then_some(count)
}

fn is_process_exiled_card_cost(subject: &v2::SubjectRef, dest: &v2::ZoneDest) -> bool {
    if dest.zone != v2::ZoneKind::Graveyard
        || dest.library_position.is_some()
        || dest.under_control.is_some()
        || !matches!(
            dest.owner,
            v2::ZoneOwner::ThatPlayer
                | v2::ZoneOwner::ItsOwner
                | v2::ZoneOwner::Opponent
                | v2::ZoneOwner::Default
        )
    {
        return false;
    }
    let flt = match subject {
        v2::SubjectRef::Group(f) => f.as_ref(),
        v2::SubjectRef::Counted { filter, count }
            if !count.up_to
                && !count.any_number
                && matches!(count.count, v2::ValueExpr::Const(1)) =>
        {
            filter.as_ref()
        }
        _ => return false,
    };
    let plain_card = flt.any_card
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && flt.controller.is_none()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
        && flt.predicates.is_empty();
    if !plain_card {
        return false;
    }
    let [zone] = flt.zones.as_slice() else {
        return false;
    };
    if zone.zone != v2::ZoneKind::Exile {
        return false;
    }
    let opponent_owned = matches!(
        flt.owner,
        Some(
            spellwake_oracle_compiler::ast::ControllerRelation::Opponent
                | spellwake_oracle_compiler::ast::ControllerRelation::Opponents
                | spellwake_oracle_compiler::ast::ControllerRelation::OwnerOpponent
        )
    );
    let zone_opponent = matches!(
        zone.owner,
        v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents
    );
    (opponent_owned
        && matches!(
            zone.owner,
            v2::ZoneOwner::Default | v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents
        ))
        || (zone_opponent && flt.owner.is_none())
}

pub(crate) enum EnergyCostAmt {
    Fixed(u16),
    Dynamic(EngineValueExpr),
}

pub(crate) fn is_energy_only_mana_symbols(mc: &v2::ManaCost) -> bool {
    !mc.symbols.is_empty()
        && mc
            .symbols
            .iter()
            .all(|sym| matches!(sym, v2::ManaSymbol::Energy))
}

pub(crate) fn extract_energy_cost_amount_scaled(
    base: &v2::ManaCost,
    scale: &v2::ValueExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<EnergyCostAmt>> {
    if !is_energy_only_mana_symbols(base) {
        return Ok(None);
    }
    let unit = i64::try_from(base.symbols.len())
        .map_err(|_| LoweringError::Unsupported("v2:cost:energy-overflow"))?;
    if let v2::ValueExpr::Const(n) = scale {
        if *n <= 0 {
            return Err(LoweringError::Unsupported("v2:cost:energy-overflow"));
        }
        let total = i64::from(*n)
            .checked_mul(unit)
            .and_then(|v| u16::try_from(v).ok())
            .ok_or(LoweringError::Unsupported("v2:cost:energy-overflow"))?;
        return Ok(Some(EnergyCostAmt::Fixed(total)));
    }
    let mut expr = lower_value_expr(scale, ctx)?;
    if unit > 1 {
        expr = EngineValueExpr::Scale {
            expr: Box::new(expr),
            factor: RulesInteger::from(unit),
        };
    }
    Ok(Some(EnergyCostAmt::Dynamic(expr)))
}

/// Lower mandatory additional casting costs (`As an additional cost to cast this spell, ...`)
/// into `program`.
pub(crate) fn lower_additional_cast_costs(
    costs: &[v2::Cost],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if costs.is_empty() {
        return Err(LoweringError::Unsupported("v2:cost:empty-additional-cast"));
    }
    let mut idx = 0;
    while idx < costs.len() {
        let atom = &costs[idx];
        // "As an additional cost to cast this spell, choose a creature type" on a permanent
        // (e.g. Caller of the Hunt): record the chosen creature type via `EntryTap::ChooseCreatureType`.
        if let v2::Cost::ChooseCharacteristic(v2::CharacteristicKind::CreatureType) = atom
            && let ProgramKind::Permanent(perm) = &mut program.kind
            && perm.entry_tap.is_none()
        {
            perm.entry_tap = Some(spellwake_engine::land::EntryTap::ChooseCreatureType);
            idx += 1;
            continue;
        }
        // "Behold a <filter> and exile it": compiled as `[Behold(filter), ExileSelf]` or
        // `[BeholdCount { count, filter }, ExileSelf]`. Lower to exiling that many matching
        // permanents you control or cards from your hand.
        if let Some(v2::Cost::ExileSelf) = costs.get(idx + 1)
            && let Some((filter, nz)) = match atom {
                v2::Cost::Behold(f) if f.zones.is_empty() && f.controller.is_none() => {
                    Some((f, NonZeroU8::MIN))
                }
                v2::Cost::BeholdCount { count, filter }
                    if filter.zones.is_empty() && filter.controller.is_none() =>
                {
                    let n = value_to_nonzero_u8(count, "v2:cost:behold-count")?;
                    Some((filter, n))
                }
                _ => None,
            }
        {
            let obj_filter = lower_object_filter(filter, ctx)?;
            program.extra_cast_costs.push(ExtraActivationCost::Either(
                Box::new(ExtraActivationCost::ExileObjects {
                    zone: CostExileZone::Battlefield,
                    filter: obj_filter,
                    count: Some(nz),
                    exclude_source: true,
                    count_expr: None,
                    share_card_type: false,
                    distinct_names: false,
                }),
                Box::new(ExtraActivationCost::ExileObjects {
                    zone: CostExileZone::Hand,
                    filter: obj_filter,
                    count: Some(nz),
                    exclude_source: false,
                    count_expr: None,
                    share_card_type: false,
                    distinct_names: false,
                }),
            ));
            idx += 2;
            continue;
        }
        idx += 1;
        if let v2::Cost::PayLife(val) = atom
            && program.additional_life_cost.is_none()
            && !program.has_type(CardType::Land)
        {
            match val {
                v2::ValueExpr::Const(n) if *n > 0 => {
                    program.additional_life_cost = Some(EngineValueExpr::literal(i64::from(*n)));
                    continue;
                }
                v2::ValueExpr::Var(v2::VarName::X) => {
                    program.additional_life_cost =
                        Some(EngineValueExpr::EventValue(EventValueKind::ChosenX));
                    continue;
                }
                other => {
                    if let Ok(expr) = lower_value_expr(other, ctx)
                        && expr.is_world_evaluable()
                    {
                        program.additional_life_cost = Some(expr);
                        continue;
                    }
                }
            }
        }
        if let v2::Cost::RevealFromHand {
            count: v2::ValueExpr::Const(1),
            filter,
        } = atom
            && is_bare_any_card_filter(filter)
        {
            program
                .extra_cast_costs
                .push(ExtraActivationCost::RevealHand {
                    filter: ObjectFilter::any(),
                    count: Some(NonZeroU8::MIN),
                    allow_controlled: false,
                    whole_hand: false,
                });
            continue;
        }
        if let v2::Cost::Sacrifice {
            count: v2::ValueExpr::Const(1),
            filter,
        } = atom
            && matches!(program.kind, ProgramKind::Spell(_))
            && !program.sacrifice_creature_cast_cost
            && !program.tap_creatures_cast_cost
            && !program.reveal_colorless_creature_cast_cost
        {
            let obj_filter = lower_object_filter(filter, ctx)?;
            program.sacrifice_creature_cast_cost = true;
            program.sacrifice_cast_cost_filter = if obj_filter == ObjectFilter::creature() {
                None
            } else {
                Some(Box::new(obj_filter))
            };
            continue;
        }
        let extra = lower_extra_cost_atom(atom, ctx)?;
        if is_battlefield_only_source_cost(&extra) {
            return Err(LoweringError::Unsupported(
                "v2:cost:battlefield-source-cost-on-cast",
            ));
        }
        program.extra_cast_costs.push(extra);
    }
    Ok(())
}

fn lower_alternative_cast_cost_parts(
    costs: &[v2::Cost],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(ManaCost, Vec<ExtraActivationCost>)> {
    let mut mana = ManaCost::free();
    let mut extra = Vec::new();
    let mut idx = 0;
    while idx < costs.len() {
        let atom = &costs[idx];
        // "Behold a <filter> and exile it": compiled as `[Behold(filter), ExileSelf]` or
        // `[BeholdCount { count, filter }, ExileSelf]`. Lower to exiling that many matching
        // permanents you control or cards from your hand.
        if let Some(v2::Cost::ExileSelf) = costs.get(idx + 1)
            && let Some((filter, nz)) = match atom {
                v2::Cost::Behold(f) if f.zones.is_empty() && f.controller.is_none() => {
                    Some((f, NonZeroU8::MIN))
                }
                v2::Cost::BeholdCount { count, filter }
                    if filter.zones.is_empty() && filter.controller.is_none() =>
                {
                    let n = value_to_nonzero_u8(count, "v2:cost:behold-count")?;
                    Some((filter, n))
                }
                _ => None,
            }
        {
            let obj_filter = lower_object_filter(filter, ctx)?;
            extra.push(ExtraActivationCost::Either(
                Box::new(ExtraActivationCost::ExileObjects {
                    zone: CostExileZone::Battlefield,
                    filter: obj_filter,
                    count: Some(nz),
                    exclude_source: true,
                    count_expr: None,
                    share_card_type: false,
                    distinct_names: false,
                }),
                Box::new(ExtraActivationCost::ExileObjects {
                    zone: CostExileZone::Hand,
                    filter: obj_filter,
                    count: Some(nz),
                    exclude_source: false,
                    count_expr: None,
                    share_card_type: false,
                    distinct_names: false,
                }),
            ));
            idx += 2;
            continue;
        }
        idx += 1;
        if let v2::Cost::Mana(mc) = atom {
            let (mut part, x, hybrids, snow) = lower_v2_mana_cost(mc)?;
            if x != 0 {
                return Err(LoweringError::Unsupported("v2:cost:alt-cast-complex-mana"));
            }
            for sym in hybrids {
                let Some(slot) = part.required.get_mut(&sym.first) else {
                    return Err(LoweringError::Unsupported("v2:cost:alt-cast-complex-mana"));
                };
                if !slot.is_positive() {
                    return Err(LoweringError::Unsupported("v2:cost:alt-cast-complex-mana"));
                }
                *slot = slot.minus(&1.into());
                if !slot.is_positive() {
                    part.required.remove(&sym.first);
                }
                let alt = match sym.alternative {
                    spellwake_engine::mana::HybridAlternative::Mana(c) => {
                        ExtraActivationCost::PayMana(ManaCost::one(c))
                    }
                    spellwake_engine::mana::HybridAlternative::TwoGeneric => {
                        ExtraActivationCost::PayMana(ManaCost::generic(2.into()))
                    }
                    spellwake_engine::mana::HybridAlternative::TwoLife => {
                        ExtraActivationCost::PayLife(
                            spellwake_engine::activated::ExtraLifeCost::Fixed(2),
                        )
                    }
                    spellwake_engine::mana::HybridAlternative::ManaOrTwoLife(c) => {
                        ExtraActivationCost::Either(
                            Box::new(ExtraActivationCost::PayMana(ManaCost::one(c))),
                            Box::new(ExtraActivationCost::PayLife(
                                spellwake_engine::activated::ExtraLifeCost::Fixed(2),
                            )),
                        )
                    }
                };
                extra.push(ExtraActivationCost::Either(
                    Box::new(ExtraActivationCost::PayMana(ManaCost::one(sym.first))),
                    Box::new(alt),
                ));
            }
            merge_mana_cost(&mut mana, &part);
            if let Some(nz) = NonZeroU8::new(snow) {
                extra.push(ExtraActivationCost::PaySnowMana(nz));
            }
        } else if let v2::Cost::RevealFromHand {
            count: v2::ValueExpr::Const(1),
            filter,
        } = atom
            && is_bare_any_card_filter(filter)
        {
            extra.push(ExtraActivationCost::RevealHand {
                filter: ObjectFilter::any(),
                count: Some(NonZeroU8::MIN),
                allow_controlled: false,
                whole_hand: false,
            });
        } else {
            let lowered = lower_extra_cost_atom(atom, ctx)?;
            if is_battlefield_only_source_cost(&lowered) {
                return Err(LoweringError::Unsupported(
                    "v2:cost:battlefield-source-cost-on-alt-cast",
                ));
            }
            extra.push(lowered);
        }
    }
    Ok((mana, extra))
}

/// Lower unconditional alternative casting costs (`You may <costs> rather than pay ...`)
/// into `program.conditional_cost`.
pub(crate) fn lower_alternative_cast_costs(
    costs: &[v2::Cost],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if let [v2::Cost::Mana(mc)] = costs {
        ctx.card_alternative_mana_cost = Some(mc.clone());
    }
    let (mana, extra) = lower_alternative_cast_cost_parts(costs, ctx)?;
    if program
        .conditional_cost
        .replace(ConditionalCastCost::Alternative {
            condition: None,
            mana,
            extra,
        })
        .is_some()
    {
        return Err(LoweringError::Unsupported(
            "v2:cost:duplicate-conditional-cost",
        ));
    }
    Ok(())
}

/// Lower conditional alternative casting costs (`If <cond>, you may <costs> rather than pay ...`)
/// into `program.conditional_cost`.
pub(crate) fn lower_conditional_alternative_cast_costs(
    cond: &v2::ConditionExpr,
    costs: &[v2::Cost],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if let [v2::Cost::Mana(mc)] = costs {
        ctx.card_alternative_mana_cost = Some(mc.clone());
    }
    let res_cond = lower_resolution_condition(cond, ctx)?;
    if !res_cond.is_world_evaluable() {
        return Err(LoweringError::Unsupported("v2:cost:alt-cast-nonworld-cond"));
    }
    let (mana, extra) = lower_alternative_cast_cost_parts(costs, ctx)?;
    if program
        .conditional_cost
        .replace(ConditionalCastCost::Alternative {
            condition: Some(Box::new(res_cond)),
            mana,
            extra,
        })
        .is_some()
    {
        return Err(LoweringError::Unsupported(
            "v2:cost:duplicate-conditional-cost",
        ));
    }
    Ok(())
}

/// Lower typed `v2::ActivationRestriction` entries into an optional engine
/// [`EngineActivationRestriction`].
pub(crate) fn lower_activation_restrictions(
    restrictions: &[v2::ActivationRestriction],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<EngineActivationRestriction>> {
    if restrictions.is_empty() {
        return Ok(None);
    }
    let mut combined: Option<EngineActivationRestriction> = None;
    for r in restrictions {
        let lowered = match r {
            v2::ActivationRestriction::AsSorcery => EngineActivationRestriction::Sorcery,
            v2::ActivationRestriction::AnywhereAnytime => {
                EngineActivationRestriction::AnywhereAnytime
            }
            v2::ActivationRestriction::DuringYourTurn => {
                EngineActivationRestriction::DuringYourTurn
            }
            v2::ActivationRestriction::DuringYourUpkeep => EngineActivationRestriction::condition(
                spellwake_engine::toolbox::ConditionExpr::during_own_step(Step::Upkeep),
            ),
            v2::ActivationRestriction::DuringCombat => EngineActivationRestriction::condition(
                spellwake_engine::toolbox::ConditionExpr::during_combat(),
            ),
            v2::ActivationRestriction::DuringEndOfCombat => EngineActivationRestriction::condition(
                spellwake_engine::toolbox::ConditionExpr::during_step(Step::EndCombat),
            ),
            v2::ActivationRestriction::BeforeAttackers => {
                EngineActivationRestriction::OwnTurnBeforeAttackers
            }
            v2::ActivationRestriction::BeforeCombat => EngineActivationRestriction::condition(
                spellwake_engine::toolbox::ConditionExpr::Or(vec![
                    spellwake_engine::toolbox::ConditionExpr::during_step(Step::Untap),
                    spellwake_engine::toolbox::ConditionExpr::during_step(Step::Upkeep),
                    spellwake_engine::toolbox::ConditionExpr::during_step(Step::Draw),
                    spellwake_engine::toolbox::ConditionExpr::during_step(Step::PrecombatMain),
                ]),
            ),
            v2::ActivationRestriction::DuringCombatBeforeBlockers => {
                EngineActivationRestriction::condition(
                    spellwake_engine::toolbox::ConditionExpr::Or(vec![
                        spellwake_engine::toolbox::ConditionExpr::during_step(
                            Step::BeginningCombat,
                        ),
                        spellwake_engine::toolbox::ConditionExpr::during_step(
                            Step::DeclareAttackers,
                        ),
                    ]),
                )
            }
            v2::ActivationRestriction::OnceEachTurn => {
                EngineActivationRestriction::once_each_turn()
            }
            v2::ActivationRestriction::Boast => EngineActivationRestriction::Boast,
            v2::ActivationRestriction::MaxTimesPerTurn(n) => {
                if *n == 0 {
                    return Err(LoweringError::Unsupported("v2:restriction:max-times-zero"));
                }
                EngineActivationRestriction::MaxPerTurn(*n)
            }
            v2::ActivationRestriction::Once => EngineActivationRestriction::Exhaust,
            v2::ActivationRestriction::PowerUp => EngineActivationRestriction::PowerUp,
            v2::ActivationRestriction::DuringCombatStep(step) => match step {
                v2::CombatStepKind::DeclareAttackers => EngineActivationRestriction::condition(
                    spellwake_engine::toolbox::ConditionExpr::during_step(Step::DeclareAttackers),
                ),
                v2::CombatStepKind::DeclareBlockers => EngineActivationRestriction::condition(
                    spellwake_engine::toolbox::ConditionExpr::during_step(Step::DeclareBlockers),
                ),
                v2::CombatStepKind::CombatDamage => EngineActivationRestriction::condition(
                    spellwake_engine::toolbox::ConditionExpr::during_step(Step::CombatDamage),
                ),
            },
            v2::ActivationRestriction::AllowedPlayer(p) => match p {
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                    EngineActivationRestriction::AnyPlayer
                }
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    EngineActivationRestriction::OnlyOpponents
                }
                v2::PlayerRef::You => EngineActivationRestriction::OnlyPlayer(
                    spellwake_engine::program::ResolvingPlayer::Controller,
                ),
                v2::PlayerRef::ItsOwner => EngineActivationRestriction::OnlyPlayer(
                    spellwake_engine::program::ResolvingPlayer::SourceOwner,
                ),
                v2::PlayerRef::DefendingPlayer => EngineActivationRestriction::OnlyPlayer(
                    spellwake_engine::program::ResolvingPlayer::DefendingPlayer,
                ),
                v2::PlayerRef::EnchantedPlayer => EngineActivationRestriction::OnlyPlayer(
                    spellwake_engine::program::ResolvingPlayer::EnchantedPlayer,
                ),
                v2::PlayerRef::ItsController | v2::PlayerRef::ThatObjectController => {
                    EngineActivationRestriction::OnlyPlayer(
                        spellwake_engine::program::ResolvingPlayer::AttachedHostController,
                    )
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:restriction:unsupported-allowed-player",
                    ));
                }
            },
            v2::ActivationRestriction::OnlyIf(cond) => lower_condition_restriction(cond, ctx)?,
            v2::ActivationRestriction::AsInstant => EngineActivationRestriction::Instant,
            v2::ActivationRestriction::ControlledContinuously => {
                let clause = ObjectClause {
                    flags: ObjectFilterFlags::CONTROLLED_CONTINUOUSLY_SINCE_TURN_START,
                    ..ObjectClause::default()
                };
                EngineActivationRestriction::Condition(Box::new(
                    spellwake_engine::toolbox::ConditionExpr::Compare {
                        left: Box::new(EngineValueExpr::object_matches(
                            spellwake_engine::program::MatchObjectRef::AbilitySource,
                            ObjectFilter::from_clause(clause),
                        )),
                        op: Comparison::Equal,
                        right: Box::new(EngineValueExpr::literal(1)),
                    },
                ))
            }
            v2::ActivationRestriction::Or(_, _) => {
                return Err(LoweringError::Unsupported("v2:stage4c:restriction:or"));
            }
            v2::ActivationRestriction::TimeOfDay {
                from_sunrise_to_sunset,
            } => {
                ctx.require_tabletop_honor_system()?;
                EngineActivationRestriction::TabletopHonorTimeOfDay {
                    daytime: *from_sunrise_to_sunset,
                }
            }
            v2::ActivationRestriction::AnyZone => EngineActivationRestriction::AnyZone,
        };
        combined = Some(combine_restrictions(combined, lowered));
    }
    Ok(combined)
}

/// Combine an optional existing activation restriction with an additional restriction.
pub(crate) fn combine_restrictions(
    existing: Option<EngineActivationRestriction>,
    added: EngineActivationRestriction,
) -> EngineActivationRestriction {
    match existing {
        None => added,
        Some(EngineActivationRestriction::All(mut items)) => {
            items.push(added);
            EngineActivationRestriction::All(items)
        }
        Some(prev) => EngineActivationRestriction::All(vec![prev, added]),
    }
}

/// Lower a list of `v2::Cost` atoms into `(ManaCost, SourceCost, Vec<HybridSymbol>, Vec<ExtraActivationCost>)`.
pub(crate) fn lower_activation_cost_parts(
    cost: &[v2::Cost],
    mut from_graveyard: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(
    ManaCost,
    SourceCost,
    Vec<HybridSymbol>,
    Vec<ExtraActivationCost>,
)> {
    let mut expanded_owned: Option<Vec<v2::Cost>> = None;
    let has_multi_named = cost.iter().any(|atom| match atom {
        v2::Cost::Sacrifice {
            count: v2::ValueExpr::Const(1),
            filter,
        }
        | v2::Cost::Exile {
            count: v2::ValueExpr::Const(1),
            filter,
            ..
        } => {
            filter
                .predicates
                .iter()
                .filter(|p| matches!(p, v2::FilterPredicate::Named(_)))
                .count()
                >= 2
        }
        _ => false,
    });
    if has_multi_named {
        let mut expanded = Vec::with_capacity(cost.len() + 2);
        for atom in cost {
            match atom {
                v2::Cost::Sacrifice {
                    count: v2::ValueExpr::Const(1),
                    filter,
                } if filter
                    .predicates
                    .iter()
                    .filter(|p| matches!(p, v2::FilterPredicate::Named(_)))
                    .count()
                    >= 2 =>
                {
                    let mut base = filter.clone();
                    let mut names = Vec::new();
                    base.predicates.retain(|p| {
                        if let v2::FilterPredicate::Named(n) = p {
                            names.push(n.clone());
                            false
                        } else {
                            true
                        }
                    });
                    for name in names {
                        if name == "~" {
                            expanded.push(v2::Cost::SacrificeSelf);
                        } else {
                            let mut f = base.clone();
                            f.predicates.push(v2::FilterPredicate::Named(name));
                            expanded.push(v2::Cost::Sacrifice {
                                count: v2::ValueExpr::Const(1),
                                filter: f,
                            });
                        }
                    }
                }
                v2::Cost::Exile {
                    count: v2::ValueExpr::Const(1),
                    filter,
                    from,
                } if filter
                    .predicates
                    .iter()
                    .filter(|p| matches!(p, v2::FilterPredicate::Named(_)))
                    .count()
                    >= 2 =>
                {
                    let mut base = filter.clone();
                    let mut names = Vec::new();
                    base.predicates.retain(|p| {
                        if let v2::FilterPredicate::Named(n) = p {
                            names.push(n.clone());
                            false
                        } else {
                            true
                        }
                    });
                    for name in names {
                        if name == "~" {
                            expanded.push(v2::Cost::ExileSelf);
                        } else {
                            let mut f = base.clone();
                            f.predicates.push(v2::FilterPredicate::Named(name));
                            expanded.push(v2::Cost::Exile {
                                count: v2::ValueExpr::Const(1),
                                filter: f,
                                from: from.clone(),
                            });
                        }
                    }
                }
                other => expanded.push(other.clone()),
            }
        }
        expanded_owned = Some(expanded);
    }
    let effective_cost: &[v2::Cost] = expanded_owned.as_deref().unwrap_or(cost);

    let mut mana = ManaCost::free();
    let mut x_symbols: u8 = 0;
    let mut hybrids: Vec<HybridSymbol> = Vec::new();
    let mut snow_mana: u8 = 0;
    let mut multicolor_source_mana: u8 = 0;
    let mut tap_self = false;
    let mut untap_self = false;
    let mut sac_self = false;
    let mut exile_self = false;
    let mut non_mana: Vec<&v2::Cost> = Vec::new();

    for atom in effective_cost {
        match atom {
            v2::Cost::Mana(mc) if !is_energy_only_mana_symbols(mc) => {
                let mut filtered_symbols = Vec::with_capacity(mc.symbols.len());
                for sym in &mc.symbols {
                    if matches!(sym, v2::ManaSymbol::MulticolorSource) {
                        multicolor_source_mana = multicolor_source_mana
                            .checked_add(1)
                            .ok_or(LoweringError::Unsupported("v2:cost:snow-overflow"))?;
                    } else {
                        filtered_symbols.push(sym.clone());
                    }
                }
                if !filtered_symbols.is_empty() {
                    let filtered_mc = v2::ManaCost {
                        symbols: filtered_symbols,
                    };
                    let (part, x, hybs, snow) = lower_v2_mana_cost(&filtered_mc)?;
                    merge_mana_cost(&mut mana, &part);
                    x_symbols = x_symbols
                        .checked_add(x)
                        .ok_or(LoweringError::Unsupported("v2:cost:x-overflow"))?;
                    hybrids.extend(hybs);
                    snow_mana = snow_mana
                        .checked_add(snow)
                        .ok_or(LoweringError::Unsupported("v2:cost:snow-overflow"))?;
                }
            }
            v2::Cost::TapSelf if !tap_self => {
                tap_self = true;
            }
            v2::Cost::UntapSelf if !untap_self => {
                untap_self = true;
            }
            v2::Cost::SacrificeSelf if !sac_self => {
                sac_self = true;
            }
            v2::Cost::ExileSelf if !exile_self => {
                exile_self = true;
            }
            v2::Cost::ExileSelfFromGraveyard if !exile_self => {
                exile_self = true;
                from_graveyard = true;
            }
            other => {
                non_mana.push(other);
            }
        }
    }

    let mut extra_costs: Vec<ExtraActivationCost> = Vec::new();
    if let Some(nz_snow) = NonZeroU8::new(snow_mana) {
        extra_costs.push(ExtraActivationCost::PaySnowMana(nz_snow));
    }
    if let Some(nz_mc) = NonZeroU8::new(multicolor_source_mana) {
        extra_costs.push(ExtraActivationCost::PayMulticolorSourceMana(nz_mc));
    }

    // 1. Variable X mana cost uses `SourceCost::GenericX`.
    if x_symbols > 0 {
        if untap_self {
            extra_costs.push(ExtraActivationCost::SourceAction(
                SourceActivationCost::Untap,
            ));
        }
        if sac_self {
            extra_costs.push(ExtraActivationCost::SacrificeSource);
        }
        if exile_self {
            extra_costs.push(ExtraActivationCost::ExileSource {
                from_graveyard,
                from_hand: false,
                granting_source: false,
            });
        }
        let mut used_discard_source = false;
        for atom in non_mana {
            if !tap_self
                && !sac_self
                && !untap_self
                && !exile_self
                && !from_graveyard
                && !used_discard_source
                && let v2::Cost::Discard {
                    count: v2::ValueExpr::Const(1),
                    filter: Some(f),
                    random: false,
                } = atom
                && is_bare_any_card_filter(f)
            {
                extra_costs.push(ExtraActivationCost::SourceAction(
                    SourceActivationCost::Discard,
                ));
                used_discard_source = true;
            } else {
                extra_costs.push(lower_extra_cost_atom(atom, ctx)?);
            }
        }
        let sc = if from_graveyard && !tap_self && !exile_self {
            SourceCost::GenericX {
                symbols: x_symbols,
                tap_source: false,
                from_graveyard: true,
            }
        } else {
            SourceCost::GenericX {
                symbols: x_symbols,
                tap_source: tap_self,
                from_graveyard: false,
            }
        };
        return Ok((mana, sc, hybrids, extra_costs));
    }

    // 2. Graveyard activation path when `from_graveyard` is set.
    if from_graveyard {
        if exile_self && !tap_self && !sac_self && !untap_self {
            for atom in non_mana {
                extra_costs.push(lower_extra_cost_atom(atom, ctx)?);
            }
            return Ok((
                mana,
                SourceCost::Exile {
                    tap_source: false,
                    from_graveyard: true,
                },
                hybrids,
                extra_costs,
            ));
        }
        if !tap_self && !sac_self && !untap_self && !exile_self {
            for atom in non_mana {
                extra_costs.push(lower_extra_cost_atom(atom, ctx)?);
            }
            return Ok((
                mana,
                SourceCost::GraveyardSelf { unearth: false },
                hybrids,
                extra_costs,
            ));
        }
    }

    // 3. Simple single-source-cost fast paths for clean engine representation.
    if non_mana.is_empty() {
        let sc = match (tap_self, untap_self, sac_self, exile_self) {
            (false, false, false, false) => SourceCost::None,
            (true, false, false, false) => SourceCost::Tap,
            (false, true, false, false) => SourceCost::Untap,
            (false, false, true, false) => SourceCost::Sacrifice,
            (true, false, true, false) => SourceCost::TapSacrifice,
            (tap, false, false, true) => SourceCost::Exile {
                tap_source: tap,
                from_graveyard: false,
            },
            _ => {
                if tap_self {
                    extra_costs.push(ExtraActivationCost::TapSource);
                }
                if untap_self {
                    extra_costs.push(ExtraActivationCost::SourceAction(
                        SourceActivationCost::Untap,
                    ));
                }
                if sac_self {
                    extra_costs.push(ExtraActivationCost::SacrificeSource);
                }
                if exile_self {
                    extra_costs.push(ExtraActivationCost::ExileSource {
                        from_graveyard: false,
                        from_hand: false,
                        granting_source: false,
                    });
                }
                SourceCost::None
            }
        };
        return Ok((mana, sc, hybrids, extra_costs));
    }

    // 4. Single non-mana atom + optional tap/sac maps cleanly to primary `SourceCost` variants.
    if non_mana.len() == 1
        && !untap_self
        && !exile_self
        && let Some(sc) = try_lower_primary_source_cost(non_mana[0], tap_self, sac_self, ctx)?
    {
        return Ok((mana, sc, hybrids, extra_costs));
    }

    // 4b. `PayLife` + single `Sacrifice` maps directly to `SourceCost::PayLife { sacrifice }`.
    if non_mana.len() == 2
        && !untap_self
        && !sac_self
        && !exile_self
        && let Some(sc) =
            try_lower_pay_life_sacrifice_cost(non_mana[0], non_mana[1], tap_self, ctx)?
    {
        return Ok((mana, sc, hybrids, extra_costs));
    }

    // 5. General composable multi-cost fallback using `SourceCost` + `extra_activation_costs`.
    let mut primary = match (tap_self, sac_self, untap_self, exile_self) {
        (true, true, false, false) => SourceCost::TapSacrifice,
        (true, false, false, false) => SourceCost::Tap,
        (false, true, false, false) => SourceCost::Sacrifice,
        (false, false, true, false) => SourceCost::Untap,
        (tap, false, false, true) => SourceCost::Exile {
            tap_source: tap,
            from_graveyard: false,
        },
        _ => {
            if tap_self {
                extra_costs.push(ExtraActivationCost::TapSource);
            }
            if sac_self {
                extra_costs.push(ExtraActivationCost::SacrificeSource);
            }
            if untap_self {
                extra_costs.push(ExtraActivationCost::SourceAction(
                    SourceActivationCost::Untap,
                ));
            }
            if exile_self {
                extra_costs.push(ExtraActivationCost::ExileSource {
                    from_graveyard: false,
                    from_hand: false,
                    granting_source: false,
                });
            }
            SourceCost::None
        }
    };
    for atom in non_mana {
        let is_self_discard = matches!(atom, v2::Cost::DiscardSelf)
            || matches!(
                atom,
                v2::Cost::Discard {
                    count: v2::ValueExpr::Const(1),
                    filter: Some(f),
                    random: false,
                } if is_bare_any_card_filter(f)
            );
        if !tap_self
            && !sac_self
            && !untap_self
            && !exile_self
            && matches!(primary, SourceCost::None)
            && is_self_discard
        {
            primary = SourceCost::HandDiscardSelf(HandDiscardKeyword::Channel);
        } else {
            lower_extra_cost_atoms_into(atom, ctx, &mut extra_costs)?;
        }
    }

    Ok((mana, primary, hybrids, extra_costs))
}

fn lower_extra_cost_atoms_into(
    atom: &v2::Cost,
    ctx: &mut LowerCtx<'_>,
    out: &mut Vec<ExtraActivationCost>,
) -> LowerResult<()> {
    match atom {
        v2::Cost::Sacrifice { filter, .. } => {
            let names: Vec<String> = filter
                .predicates
                .iter()
                .filter_map(|p| match p {
                    v2::FilterPredicate::Named(n) => Some(n.clone()),
                    _ => None,
                })
                .collect();
            if names.len() >= 2 {
                let mut base = filter.clone();
                base.predicates
                    .retain(|p| !matches!(p, v2::FilterPredicate::Named(_)));
                for name in names {
                    let mut single = base.clone();
                    single.predicates.push(v2::FilterPredicate::Named(name));
                    let single_atom = v2::Cost::Sacrifice {
                        count: v2::ValueExpr::Const(1),
                        filter: single,
                    };
                    out.push(lower_extra_cost_atom(&single_atom, ctx)?);
                }
                return Ok(());
            }
        }
        v2::Cost::Exile { filter, from, .. } => {
            let names: Vec<String> = filter
                .predicates
                .iter()
                .filter_map(|p| match p {
                    v2::FilterPredicate::Named(n) => Some(n.clone()),
                    _ => None,
                })
                .collect();
            if names.len() >= 2 {
                let mut base = filter.clone();
                base.predicates
                    .retain(|p| !matches!(p, v2::FilterPredicate::Named(_)));
                for name in names {
                    let mut single = base.clone();
                    single.predicates.push(v2::FilterPredicate::Named(name));
                    let single_atom = v2::Cost::Exile {
                        count: v2::ValueExpr::Const(1),
                        filter: single,
                        from: from.clone(),
                    };
                    out.push(lower_extra_cost_atom(&single_atom, ctx)?);
                }
                return Ok(());
            }
        }
        _ => {}
    }
    out.push(lower_extra_cost_atom(atom, ctx)?);
    Ok(())
}

/// True when a `v2::ObjectFilter` is the bare `any_card: true` self-discard sentinel emitted by
/// `oracle_compiler` for `"Discard ~"` (`Discard this card`), distinct from `"Discard a card"`
/// (which emits `filter: None`).
fn is_bare_any_card_filter(f: &v2::ObjectFilter) -> bool {
    *f == v2::ObjectFilter {
        any_card: true,
        ..Default::default()
    }
}

fn single_color_mask_to_mana_type(
    mask: spellwake_oracle_compiler::ast::ColorMask,
) -> Option<ManaType> {
    let colors = lower_color_set(mask);
    if colors.len() != 1 {
        return None;
    }
    match colors.into_iter().next()? {
        Color::White => Some(ManaType::White),
        Color::Blue => Some(ManaType::Blue),
        Color::Black => Some(ManaType::Black),
        Color::Red => Some(ManaType::Red),
        Color::Green => Some(ManaType::Green),
    }
}

fn try_lower_pay_life_sacrifice_cost(
    a: &v2::Cost,
    b: &v2::Cost,
    tap_self: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<SourceCost>> {
    fn pair<'a>(
        life: &v2::Cost,
        sac: &'a v2::Cost,
    ) -> Option<(LifeCostAmount, &'a v2::ObjectFilter)> {
        let amt = match life {
            v2::Cost::PayLife(v2::ValueExpr::Const(n)) if *n > 0 => {
                LifeCostAmount::Fixed(u16::try_from(*n).ok()?)
            }
            v2::Cost::PayLife(v2::ValueExpr::Var(v2::VarName::X)) | v2::Cost::PayAnyAmountLife => {
                LifeCostAmount::ChosenX
            }
            _ => return None,
        };
        let v2::Cost::Sacrifice {
            count: v2::ValueExpr::Const(1),
            filter,
        } = sac
        else {
            return None;
        };
        Some((amt, filter))
    }
    let Some((amount, filter)) = pair(a, b).or_else(|| pair(b, a)) else {
        return Ok(None);
    };
    let obj_filter = lower_object_filter(filter, ctx)?;
    Ok(Some(SourceCost::PayLife {
        amount,
        tap_source: tap_self,
        sacrifice: Some(SelectedSacrificeFilter::Matching(obj_filter)),
    }))
}

fn try_lower_primary_source_cost(
    atom: &v2::Cost,
    tap_self: bool,
    sac_self: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<SourceCost>> {
    match atom {
        v2::Cost::PayLife(v2::ValueExpr::Const(n)) if !sac_self && *n > 0 => {
            let amt = u16::try_from(*n)
                .map_err(|_| LoweringError::Unsupported("v2:cost:life-overflow"))?;
            Ok(Some(SourceCost::PayLife {
                amount: LifeCostAmount::Fixed(amt),
                tap_source: tap_self,
                sacrifice: None,
            }))
        }
        v2::Cost::PayLife(v2::ValueExpr::Var(v2::VarName::X)) | v2::Cost::PayAnyAmountLife
            if !sac_self =>
        {
            Ok(Some(SourceCost::PayLife {
                amount: LifeCostAmount::ChosenX,
                tap_source: tap_self,
                sacrifice: None,
            }))
        }
        v2::Cost::PayEnergy(v2::ValueExpr::Const(n)) if !sac_self && *n > 0 => {
            let amt = u16::try_from(*n)
                .map_err(|_| LoweringError::Unsupported("v2:cost:energy-overflow"))?;
            ctx.last_energy_paid = true;
            Ok(Some(SourceCost::PayEnergy {
                amount: amt,
                tap_source: tap_self,
            }))
        }
        v2::Cost::Mana(mc) if !sac_self && is_energy_only_mana_symbols(mc) => {
            let amt = u16::try_from(mc.symbols.len())
                .map_err(|_| LoweringError::Unsupported("v2:cost:energy-overflow"))?;
            ctx.last_energy_paid = true;
            Ok(Some(SourceCost::PayEnergy {
                amount: amt,
                tap_source: tap_self,
            }))
        }
        v2::Cost::ScaledMana { base, scale } if !sac_self && is_energy_only_mana_symbols(base) => {
            if let Some(EnergyCostAmt::Fixed(amt)) =
                extract_energy_cost_amount_scaled(base, scale, ctx)?
            {
                ctx.last_energy_paid = true;
                Ok(Some(SourceCost::PayEnergy {
                    amount: amt,
                    tap_source: tap_self,
                }))
            } else {
                Ok(None)
            }
        }
        v2::Cost::Mill(val) if !sac_self => {
            let nz = value_to_nonzero_u8(val, "v2:cost:mill-count")?;
            Ok(Some(SourceCost::Mill {
                count: nz,
                tap_source: tap_self,
            }))
        }
        v2::Cost::ReturnToHand {
            subject: v2::SubjectRef::SelfObject,
        } if !sac_self => Ok(Some(SourceCost::ReturnSelfToHand {
            tap_source: tap_self,
        })),
        v2::Cost::DiscardHand => Ok(Some(SourceCost::Discard {
            mode: DiscardCostMode::WholeHand,
            tap_source: tap_self,
            sacrifice_source: sac_self,
        })),
        v2::Cost::Discard {
            count: v2::ValueExpr::Const(1),
            filter: None,
            random: false,
        } => Ok(Some(SourceCost::Discard {
            mode: DiscardCostMode::SelectedOne,
            tap_source: tap_self,
            sacrifice_source: sac_self,
        })),
        v2::Cost::DiscardSelf if !tap_self && !sac_self => Ok(Some(SourceCost::HandDiscardSelf(
            HandDiscardKeyword::Channel,
        ))),
        v2::Cost::Discard {
            count: v2::ValueExpr::Const(1),
            filter: Some(f),
            random: false,
        } if !tap_self && !sac_self && is_bare_any_card_filter(f) => Ok(Some(
            SourceCost::HandDiscardSelf(HandDiscardKeyword::Channel),
        )),
        v2::Cost::Discard {
            count: v2::ValueExpr::Const(n),
            filter: Some(f),
            random: false,
        } if *n > 0
            && *n <= i32::from(u8::MAX)
            && !f.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) =>
        {
            let nz = NonZeroU8::new(*n as u8)
                .ok_or(LoweringError::Unsupported("v2:cost:discard-count"))?;
            let obj_filter = lower_object_filter(f, ctx)?;
            Ok(Some(SourceCost::Discard {
                mode: DiscardCostMode::Filtered {
                    filter: obj_filter,
                    count: nz,
                },
                tap_source: tap_self,
                sacrifice_source: sac_self,
            }))
        }
        v2::Cost::Sacrifice {
            count: v2::ValueExpr::Const(n),
            filter,
        } if !sac_self
            && *n > 0
            && *n <= i32::from(u8::MAX)
            && !filter.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) =>
        {
            let obj_filter = lower_object_filter(filter, ctx)?;
            Ok(Some(SourceCost::SacrificeSelected {
                filter: SelectedSacrificeFilter::Matching(obj_filter),
                count: *n as u8,
                tap_source: tap_self,
                from_graveyard: false,
            }))
        }
        v2::Cost::TapUntapped { count, filter }
            if !sac_self
                && super::effect::extract_min_total_power_bound(
                    &mut filter.stat_bounds.clone(),
                )
                .is_none() =>
        {
            let exclude_source = filter.flags.contains(v2::FilterFlags::EXCLUDE_SELF);
            let obj_filter = lower_object_filter(filter, ctx)?;
            let tap_count = match count {
                v2::ValueExpr::Const(n) if *n > 0 && *n <= i32::from(u8::MAX) => {
                    let nz = NonZeroU8::new(*n as u8)
                        .ok_or(LoweringError::Unsupported("v2:cost:tap-count"))?;
                    TapCostCount::Fixed(nz)
                }
                v2::ValueExpr::Var(v2::VarName::X) => TapCostCount::ChosenX,
                _ => return Ok(None),
            };
            ctx.last_tapped_cost = true;
            Ok(Some(SourceCost::TapPermanents {
                filter: TapCostFilter::Matching(obj_filter),
                count: tap_count,
                tap_source: tap_self,
                exclude_source: exclude_source || tap_self,
            }))
        }
        v2::Cost::Exile {
            count,
            filter,
            from,
        } if !sac_self
            && lower_cost_exile_zone(from, filter).ok() == Some(CostExileZone::Graveyard) =>
        {
            if matches!(count, v2::ValueExpr::Var(v2::VarName::X))
                && let Some(sym_idx) = filter.stat_bounds.iter().position(|sb| {
                    sb.stat == spellwake_oracle_compiler::ast::StatKind::ManaValue
                        && sb.op == spellwake_oracle_compiler::ast::CompareOp::Ge
                        && !sb.total
                        && matches!(
                            sb.value.as_ref(),
                            v2::ValueExpr::Add(lhs, rhs)
                                if matches!(lhs.as_ref(), v2::ValueExpr::Devotion(_))
                                    && matches!(rhs.as_ref(), v2::ValueExpr::Const(n) if *n >= 0 && *n <= i32::from(u16::MAX))
                        )
                })
            {
                let mut cleaned = filter.clone();
                let sb = cleaned.stat_bounds.remove(sym_idx);
                if let v2::ValueExpr::Add(lhs, rhs) = *sb.value
                    && let (v2::ValueExpr::Devotion(cm), v2::ValueExpr::Const(n)) =
                        (lhs.as_ref(), rhs.as_ref())
                {
                    let obj_filter = lower_object_filter(&cleaned, ctx)?;
                    let colors = super::atoms::lower_color_mask(*cm);
                    ctx.last_exiled_cost = true;
                    return Ok(Some(SourceCost::ExileGraveyard {
                        filter: GraveyardExileCost::FilteredWithMinColorSymbols {
                            filter: obj_filter,
                            colors,
                            min_symbols: *n as u16,
                        },
                        tap_source: tap_self,
                    }));
                }
            }
            let obj_filter = lower_object_filter(filter, ctx)?;
            let gy_cost = match count {
                v2::ValueExpr::Const(n) if *n > 0 && *n <= i32::from(u8::MAX) => {
                    let nz = NonZeroU8::new(*n as u8)
                        .ok_or(LoweringError::Unsupported("v2:cost:exile-gy-count"))?;
                    GraveyardExileCost::Filtered {
                        filter: obj_filter,
                        count: nz,
                    }
                }
                v2::ValueExpr::Var(v2::VarName::X) if obj_filter == ObjectFilter::any() => {
                    GraveyardExileCost::AnyCountX
                }
                _ => return Ok(None),
            };
            ctx.last_exiled_cost = true;
            Ok(Some(SourceCost::ExileGraveyard {
                filter: gy_cost,
                tap_source: tap_self,
            }))
        }
        v2::Cost::RemoveCounters {
            kind,
            count,
            subject: None | Some(v2::SubjectRef::SelfObject),
            all,
        } => {
            let Ok(ck) = super::atoms::lower_counter_kind(kind) else {
                return Ok(None);
            };
            if !ck.is_permanent() {
                return Ok(None);
            }
            let delta = if *all {
                CounterCostDelta::RemoveAll
            } else {
                match count {
                    v2::ValueExpr::Const(n) if *n > 0 && *n <= i32::from(u8::MAX) => {
                        let nz = NonZeroU8::new(*n as u8)
                            .ok_or(LoweringError::Unsupported("v2:cost:counter-count"))?;
                        CounterCostDelta::Remove(nz)
                    }
                    v2::ValueExpr::Var(v2::VarName::X) => CounterCostDelta::RemoveX,
                    _ => return Ok(None),
                }
            };
            ctx.last_counter_removed_cost = true;
            Ok(Some(SourceCost::Counter {
                kind: ck,
                delta,
                tap_source: tap_self,
                sacrifice_source: sac_self,
            }))
        }
        v2::Cost::PutCounters {
            kind,
            count: v2::ValueExpr::Const(n),
            subject: v2::SubjectRef::SelfObject,
        } if *n > 0 && *n <= i32::from(u8::MAX) => {
            let Ok(ck) = super::atoms::lower_counter_kind(kind) else {
                return Ok(None);
            };
            if !ck.is_permanent() {
                return Ok(None);
            }
            let nz = NonZeroU8::new(*n as u8)
                .ok_or(LoweringError::Unsupported("v2:cost:counter-count"))?;
            Ok(Some(SourceCost::Counter {
                kind: ck,
                delta: CounterCostDelta::Add(nz),
                tap_source: tap_self,
                sacrifice_source: sac_self,
            }))
        }
        _ => Ok(None),
    }
}

/// Detect and lower pure CR 605.1a mana abilities into one or more [`ManaOutput`] entries.
/// Returns `Ok(None)` when the ability is not a pure mana ability (so the caller falls back to
/// `ActivatedAbility`).
fn try_lower_pure_mana_abilities(
    cost: &[v2::Cost],
    body: &[v2::Effect],
    restrictions: &[v2::ActivationRestriction],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<Vec<ManaOutput>>> {
    if body.is_empty() {
        return Ok(None);
    }

    // Fast path: conditional mana replacement (`Add {G}. If <cond>, add {G}{G} instead.`).
    if body.len() == 2
        && let v2::Effect::MutatePlayer {
            player: v2::PlayerRef::You,
            mutation: v2::PlayerMutation::AddMana(v2::ManaSpec::Exact(normal_mc)),
            duration: v2::Duration::Instant,
        } = &body[0]
        && let v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } = &body[1]
        && else_body.is_empty()
        && then_body.len() == 1
        && let v2::Effect::ReplacePrevious(inner) = &then_body[0]
        && inner.len() == 1
        && let v2::Effect::MutatePlayer {
            player: v2::PlayerRef::You,
            mutation: v2::PlayerMutation::AddMana(v2::ManaSpec::Exact(fulfilled_mc)),
            duration: v2::Duration::Instant,
        } = &inner[0]
        && cost == [v2::Cost::TapSelf]
        && restrictions.is_empty()
        && let Ok(normal) = lower_v2_mana_bundle(normal_mc)
        && let Ok(fulfilled) = lower_v2_mana_bundle(fulfilled_mc)
        && let Ok(cond) = crate::v2_lowering::condition::lower_condition_expr(condition, ctx)
        && cond.is_world_evaluable()
    {
        return Ok(Some(vec![ManaOutput::Dynamic(
            DynamicManaYield::ConditionalBundle {
                condition: Box::new(cond),
                normal,
                fulfilled,
            },
        )]));
    }

    // Fast path: conditional mana replacement to any one color (`Add {C}. If <cond>, instead add one mana of any color.`).
    if body.len() == 2
        && let v2::Effect::MutatePlayer {
            player: v2::PlayerRef::You,
            mutation: v2::PlayerMutation::AddMana(v2::ManaSpec::Exact(normal_mc)),
            duration: v2::Duration::Instant,
        } = &body[0]
        && let v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } = &body[1]
        && else_body.is_empty()
        && then_body.len() == 1
        && let v2::Effect::ReplacePrevious(inner) = &then_body[0]
        && inner.len() == 1
        && let v2::Effect::MutatePlayer {
            player: v2::PlayerRef::You,
            mutation:
                v2::PlayerMutation::AddMana(v2::ManaSpec::AnyColor {
                    amount,
                    single_color: true,
                }),
            duration: v2::Duration::Instant,
        } = &inner[0]
        && cost == [v2::Cost::TapSelf]
        && restrictions.is_empty()
        && let Ok(normal) = lower_v2_mana_bundle(normal_mc)
        && let Some(amt) = super::value::lower_value_const(amount)
        && amt > 0
        && let Ok(cond) = crate::v2_lowering::condition::lower_condition_expr(condition, ctx)
        && cond.is_world_evaluable()
    {
        return Ok(Some(vec![ManaOutput::Dynamic(
            DynamicManaYield::ConditionalAnyColor {
                condition: Box::new(cond),
                normal,
                amount: i64::from(amt).into(),
            },
        )]));
    }

    // CR 605.1a: "{3}, {T}: Double the amount of each type of unspent mana you have." (Doubling Cube)
    if body.len() == 1
        && matches!(
            &body[0],
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::DoubleAllUnspentMana),
                duration: v2::Duration::Instant,
            }
        )
        && restrictions.is_empty()
    {
        let mut output = ManaOutput::Dynamic(DynamicManaYield::DoubleUnspentMana);
        let mut saw_tap = false;
        let mut ok = true;
        for c in cost {
            match c {
                v2::Cost::TapSelf if !saw_tap => saw_tap = true,
                v2::Cost::Mana(mc) => {
                    if let Ok((mana_cost, x_count, hybrids)) =
                        crate::v2_lowering::atoms::lower_mana_cost(mc)
                        && x_count == 0
                        && hybrids.is_empty()
                    {
                        output = output.with_modifier(ManaOutputModifier::PayMana(mana_cost));
                    } else {
                        ok = false;
                    }
                }
                _ => ok = false,
            }
        }
        if ok && saw_tap {
            return Ok(Some(vec![output]));
        }
    }

    // CR 605.1a: "Remove a <named> counter from ~: Add {<mana>}." (e.g. Rasputin Dreamweaver)
    if body.len() == 1
        && restrictions.is_empty()
        && let [
            v2::Cost::RemoveCounters {
                kind: counter_kind,
                count: v2::ValueExpr::Const(1),
                subject: None | Some(v2::SubjectRef::SelfObject),
                all: false,
            },
        ] = cost
        && let v2::Effect::MutatePlayer {
            player: v2::PlayerRef::You,
            mutation: v2::PlayerMutation::AddMana(v2::ManaSpec::Exact(mc)),
            duration: v2::Duration::Instant,
        } = &body[0]
        && let Ok(bundle) = lower_v2_mana_bundle(mc)
        && bundle.len() == 1
        && let Some((&mana_type, qty)) = bundle.iter().next()
        && *qty == 1.into()
        && let Ok(ek) = crate::v2_lowering::atoms::lower_counter_kind(counter_kind)
        && ek.is_permanent()
        && !matches!(
            ek,
            spellwake_engine::effects::CounterKind::PlusOne
                | spellwake_engine::effects::CounterKind::MinusOne
                | spellwake_engine::effects::CounterKind::PtDelta { .. }
        )
    {
        return Ok(Some(vec![ManaOutput::CounterBased(
            CounterManaYield::RemoveCounter {
                kind: ek,
                mana_type,
            },
        )]));
    }

    // Unwrap outer `where X is <expr>` binding so mana abilities like
    // `{2}, {T}: Add X mana of any one color, where X is the number of other Gates you control.`
    // lower as true CR 605.1a mana abilities.
    let (effective_body, bound_x): (&[v2::Effect], Option<&v2::ValueExpr>) = if let [
        v2::Effect::BindVariable {
            var: v2::VarName::X,
            expr,
            body: inner_body,
        },
    ] = body
        && !cost.iter().any(|c| {
            matches!(
                c,
                v2::Cost::Mana(mc) if mc.symbols.contains(&v2::ManaSymbol::VariableX)
            )
        }) {
        (inner_body.as_slice(), Some(expr))
    } else {
        (body, None)
    };

    // Extract AddMana + optional spend rule + optional life-gain/damage-self side effect.
    let mut mana_spec: Option<&v2::ManaSpec> = None;
    let mut chosen_color_filter: Option<&v2::ObjectFilter> = None;
    let mut mana_restriction: Option<ManaOutputRestriction> = None;
    let mut spend_effect: Option<spellwake_engine::mana::ManaSpendEffect> = None;
    let mut side_effect: Option<ManaSideEffect> = None;
    let mut makes_uncounterable = false;
    let mut prompts_choose_color = false;

    for eff in effective_body {
        match eff {
            v2::Effect::ApplyContinuous { effect, .. }
                if matches!(
                    effect.as_ref(),
                    v2::StaticAbility::RuleRestriction {
                        subject: Some(v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::ThatSpell | v2::AnaphoraRef::It
                        )),
                        rule: v2::RuleRestrictionKind::CantBeCountered,
                        condition: None,
                    }
                ) =>
            {
                makes_uncounterable = true;
            }
            v2::Effect::MutateObject {
                subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSpell | v2::AnaphoraRef::It),
                mutation: v2::ObjectMutation::ApplyRule(v2::RuleRestrictionKind::CantBeCountered),
                ..
            } => {
                makes_uncounterable = true;
            }
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation: v2::PlayerMutation::AddMana(spec),
                duration: v2::Duration::Instant,
            } => {
                if mana_spec.is_some() {
                    return Ok(None);
                }
                mana_spec = Some(spec);
            }
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation:
                    v2::PlayerMutation::AddManaSpendRider {
                        spell_filter,
                        rider,
                    },
                duration: _,
            } => {
                if spend_effect.is_some() {
                    return Ok(None);
                }
                let Some(effect) = crate::v2_lowering::mutation::try_lower_mana_spend_rider(
                    spell_filter,
                    rider,
                    ctx,
                )
                .and_then(|r| r.to_spend_effect()) else {
                    return Ok(None);
                };
                spend_effect = Some(effect);
            }
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation: v2::PlayerMutation::ManaRule(rule),
                duration: _,
            } => {
                if mana_restriction.is_some() {
                    return Ok(None);
                }
                let Some(parsed) = try_lower_mana_spend_rule(rule, ctx) else {
                    return Ok(None);
                };
                mana_restriction = Some(parsed);
            }
            v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::ChooseColorOfFilter(flt),
            } => {
                if chosen_color_filter.is_some() {
                    return Ok(None);
                }
                chosen_color_filter = Some(flt);
            }
            v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::ChooseBranch(branches),
            } => {
                if mana_restriction.is_some() {
                    return Ok(None);
                }
                let Some(parsed) = try_lower_mana_spend_choice_branches(branches, ctx) else {
                    return Ok(None);
                };
                mana_restriction = Some(parsed);
            }
            v2::Effect::AdjustLife {
                player: v2::PlayerRef::You,
                amount: v2::ValueExpr::Const(n),
                op: v2::LifeOp::Gain,
            } if *n > 0 => {
                if side_effect.is_some() {
                    return Ok(None);
                }
                side_effect = Some(ManaSideEffect::GainLife(i64::from(*n).into()));
            }
            v2::Effect::AdjustLife {
                player: p @ (v2::PlayerRef::You | v2::PlayerRef::EachPlayer),
                amount: v2::ValueExpr::Const(n),
                op: v2::LifeOp::Lose,
            } if *n > 0 => {
                if side_effect.is_some() {
                    return Ok(None);
                }
                side_effect = Some(ManaSideEffect::LoseLife {
                    each_player: matches!(p, v2::PlayerRef::EachPlayer),
                    amount: i64::from(*n).into(),
                });
            }
            v2::Effect::DealDamage {
                source: v2::SubjectRef::SelfObject,
                target: v2::SubjectRef::Player(v2::PlayerRef::You),
                amount: v2::ValueExpr::Const(n),
                divided_by: None,
            } if *n > 0 => {
                if side_effect.is_some() {
                    return Ok(None);
                }
                side_effect = Some(ManaSideEffect::DamageController(i64::from(*n).into()));
            }
            v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::ChooseCharacteristic(v2::CharacteristicKind::Color),
            } => {
                prompts_choose_color = true;
            }
            v2::Effect::MutateObject {
                subject: v2::SubjectRef::SelfObject,
                mutation:
                    v2::ObjectMutation::StateAction(v2::ObjectStateAction::DoesntUntapNextUntap),
                ..
            } => {
                if side_effect.is_some() {
                    return Ok(None);
                }
                side_effect = Some(ManaSideEffect::SkipNextUntap);
            }
            v2::Effect::MutateObject {
                subject: v2::SubjectRef::SelfObject,
                mutation:
                    v2::ObjectMutation::PutCounters {
                        kind,
                        count: v2::ValueExpr::Const(n),
                    },
                ..
            } if *n > 0 && *n <= i32::from(u8::MAX) => {
                if side_effect.is_some() {
                    return Ok(None);
                }
                let Ok(ck) = super::atoms::lower_counter_kind(kind) else {
                    return Ok(None);
                };
                side_effect = Some(ManaSideEffect::AddCounter {
                    kind: ck,
                    count: *n as u8,
                });
            }
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } if else_body.is_empty() => {
                let sacrifices_self = matches!(
                    then_body.as_slice(),
                    [v2::Effect::ZoneOp {
                        op: v2::ZoneOpKind::Sacrifice,
                        subject: v2::SubjectRef::SelfObject
                            | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                        ..
                    }]
                );
                let is_self_subj = |s: &v2::SubjectRef| {
                    matches!(
                        s,
                        v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
                    )
                };
                let no_counters_kind = match condition {
                    v2::ConditionExpr::Compare { lhs, op, rhs } => {
                        match (lhs.as_ref(), op, rhs.as_ref()) {
                            (
                                v2::ValueExpr::CounterCount { subject, kind },
                                spellwake_oracle_compiler::ast::CompareOp::Eq
                                | spellwake_oracle_compiler::ast::CompareOp::Le,
                                v2::ValueExpr::Const(0),
                            ) if is_self_subj(subject.as_ref()) => Some(kind),
                            _ => None,
                        }
                    }
                    v2::ConditionExpr::Not(inner) => match inner.as_ref() {
                        v2::ConditionExpr::SubjectCheck {
                            subject,
                            kind: v2::SubjectConditionKind::HasCounters(Some(kind)),
                        } if is_self_subj(subject.as_ref()) => Some(kind),
                        v2::ConditionExpr::Compare { lhs, op, rhs } => {
                            match (lhs.as_ref(), op, rhs.as_ref()) {
                                (
                                    v2::ValueExpr::CounterCount { subject, kind },
                                    spellwake_oracle_compiler::ast::CompareOp::Ge,
                                    v2::ValueExpr::Const(1),
                                )
                                | (
                                    v2::ValueExpr::CounterCount { subject, kind },
                                    spellwake_oracle_compiler::ast::CompareOp::Gt,
                                    v2::ValueExpr::Const(0),
                                ) if is_self_subj(subject.as_ref()) => Some(kind),
                                _ => None,
                            }
                        }
                        _ => None,
                    },
                    _ => None,
                };
                if !sacrifices_self || side_effect.is_some() {
                    return Ok(None);
                }
                let Some(kind) = no_counters_kind else {
                    return Ok(None);
                };
                let Ok(ck) = super::atoms::lower_counter_kind(kind) else {
                    return Ok(None);
                };
                side_effect = Some(ManaSideEffect::SacrificeIfNoCounters(ck));
            }
            _ => return Ok(None),
        }
    }

    if makes_uncounterable {
        match &mut mana_restriction {
            Some(ManaOutputRestriction::ChosenCreatureType(
                scope @ ChosenTypeManaScope::CreatureSpell,
            )) => {
                *scope = ChosenTypeManaScope::CreatureSpellUncounterable;
            }
            Some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(pred))) => {
                pred.makes_spell_uncounterable = true;
            }
            _ => return Ok(None),
        }
    }

    let Some(raw_spec) = mana_spec else {
        return Ok(None);
    };
    let resolved_spec_owned;
    let spec = if let Some(x_expr) = bound_x {
        resolved_spec_owned = substitute_var_x_in_mana_spec(raw_spec, x_expr);
        &resolved_spec_owned
    } else {
        raw_spec
    };
    if matches!(spec, v2::ManaSpec::ThatColor(_))
        && !prompts_choose_color
        && chosen_color_filter.is_none()
    {
        return Ok(None);
    }
    if matches!(spec, v2::ManaSpec::ChosenColor(_))
        && !prompts_choose_color
        && !matches!(
            (spec, &mana_restriction),
            (v2::ManaSpec::ChosenColor(v2::ValueExpr::Const(1)), None)
                | (_, Some(ManaOutputRestriction::MonocoloredOfChosenColor))
        )
    {
        return Ok(None);
    }

    // Analyze cost structure for ManaAbility compatibility.
    let mut tap_self = false;
    let mut paid_mana: Option<ManaCost> = None;
    let mut paid_mana_hybrid_alts: Option<Vec<ManaCost>> = None;
    let mut sac_cost: Option<ManaSacrificeCost> = None;
    let mut tap_controlled_artifact = false;
    let mut tap_controlled_permanents: Option<(spellwake_engine::program::ObjectFilter, u8)> = None;
    let mut discard_hand = false;
    let mut pay_life: Option<RulesInteger> = None;
    let mut remove_self_counters: Option<(spellwake_engine::effects::CounterKind, u32)> = None;
    let mut put_self_counters: Option<(spellwake_engine::effects::CounterKind, u8)> = None;

    for atom in cost {
        match atom {
            v2::Cost::TapSelf if !tap_self => {
                tap_self = true;
            }
            v2::Cost::Mana(mc) => {
                if let Ok(fixed) = lower_v2_fixed_mana_cost(mc) {
                    if fixed.total().is_positive() {
                        if let Some(prev) = paid_mana.as_mut() {
                            merge_mana_cost(prev, &fixed);
                        } else {
                            paid_mana = Some(fixed);
                        }
                    }
                } else if paid_mana_hybrid_alts.is_none()
                    && mc
                        .symbols
                        .iter()
                        .filter(|s| matches!(s, v2::ManaSymbol::Hybrid(_, _)))
                        .count()
                        == 1
                {
                    let mut alts = Vec::with_capacity(2);
                    let mut valid = true;
                    for branch in 0..2 {
                        let expanded = v2::ManaCost {
                            symbols: mc
                                .symbols
                                .iter()
                                .map(|s| match s {
                                    v2::ManaSymbol::Hybrid(a, b) => {
                                        if branch == 0 {
                                            (**a).clone()
                                        } else {
                                            (**b).clone()
                                        }
                                    }
                                    other => other.clone(),
                                })
                                .collect(),
                        };
                        if let Ok(fixed) = lower_v2_fixed_mana_cost(&expanded)
                            && fixed.total().is_positive()
                        {
                            alts.push(fixed);
                        } else {
                            valid = false;
                            break;
                        }
                    }
                    if valid && !alts.is_empty() {
                        paid_mana_hybrid_alts = Some(alts);
                    } else {
                        return Ok(None);
                    }
                } else {
                    return Ok(None);
                }
            }
            v2::Cost::SacrificeSelf if sac_cost.is_none() => {
                sac_cost = Some(ManaSacrificeCost::Source { tap: false });
            }
            v2::Cost::Sacrifice {
                count: v2::ValueExpr::Const(1),
                filter,
            } if sac_cost.is_none() => {
                if is_plain_creature_filter(filter) {
                    sac_cost = Some(ManaSacrificeCost::ControlledCreature { tap: false });
                } else if let Some(card_type) = plain_single_card_type_filter(filter) {
                    sac_cost = Some(ManaSacrificeCost::ControlledCardType {
                        card_type,
                        tap: false,
                    });
                } else if filter.subtypes.len() == 1
                    && !filter.subtypes_match_any
                    && (filter.all_types.is_empty() || filter.all_types == AstCardTypeMask::LAND)
                    && filter.any_types.is_empty()
                    && filter.forbidden_types.is_empty()
                    && filter.required_supertypes.is_empty()
                    && filter.forbidden_supertypes.is_empty()
                    && filter.forbidden_subtypes.is_empty()
                    && filter.any_colors.is_empty()
                    && filter.forbidden_colors.is_empty()
                    && filter.color_arity.is_none()
                    && matches!(filter.controller, None | Some(ControllerRelation::You))
                    && filter.owner.is_none()
                    && filter.zones.is_empty()
                    && filter.combat.is_none()
                    && filter.tapped.is_none()
                    && filter.token.is_none()
                    && filter.required_keywords.is_empty()
                    && filter.forbidden_keywords.is_empty()
                    && filter.stat_bounds.is_empty()
                    && filter.flags.is_empty()
                    && filter.predicates.is_empty()
                    && let Some(land_type) = LowerCtx::lookup_land_type(&filter.subtypes[0])
                {
                    sac_cost = Some(ManaSacrificeCost::ControlledLandType {
                        land_type,
                        tap: false,
                    });
                } else if filter.subtypes.len() == 1
                    && !filter.subtypes_match_any
                    && filter.all_types.is_empty()
                    && filter.any_types.is_empty()
                    && filter.forbidden_types.is_empty()
                    && let Some(ct) = ctx.lookup_creature_type(&filter.subtypes[0])
                {
                    sac_cost = Some(ManaSacrificeCost::ControlledSubtype {
                        subtype: ct,
                        tap: false,
                    });
                } else {
                    return Ok(None);
                }
            }
            v2::Cost::TapUntapped {
                count: v2::ValueExpr::Const(1),
                filter,
            } if !tap_controlled_artifact
                && tap_controlled_permanents.is_none()
                && is_plain_controlled_artifact_filter(filter) =>
            {
                tap_controlled_artifact = true;
            }
            v2::Cost::TapUntapped {
                count: v2::ValueExpr::Const(n),
                filter,
            } if *n >= 1
                && !tap_controlled_artifact
                && tap_controlled_permanents.is_none()
                && matches!(filter.controller, None | Some(ControllerRelation::You))
                && filter.zones.is_empty() =>
            {
                let Ok(cnt) = u8::try_from(*n) else {
                    return Ok(None);
                };
                let mut f_clean = filter.clone();
                f_clean.tapped = None;
                let Ok(obj_filter) = super::filter::lower_object_filter(&f_clean, ctx) else {
                    return Ok(None);
                };
                tap_controlled_permanents = Some((obj_filter, cnt));
            }
            v2::Cost::RemoveCounters {
                kind,
                count: v2::ValueExpr::Const(n),
                subject: None | Some(v2::SubjectRef::SelfObject),
                all: false,
            } if *n > 0 && remove_self_counters.is_none() => {
                let Ok(ek) = super::atoms::lower_counter_kind(kind) else {
                    return Ok(None);
                };
                let Ok(cnt) = u32::try_from(*n) else {
                    return Ok(None);
                };
                remove_self_counters = Some((ek, cnt));
            }
            v2::Cost::PutCounters {
                kind,
                count: v2::ValueExpr::Const(n),
                subject: v2::SubjectRef::SelfObject,
            } if *n > 0 && put_self_counters.is_none() && side_effect.is_none() => {
                let Ok(ek) = super::atoms::lower_counter_kind(kind) else {
                    return Ok(None);
                };
                let Ok(cnt) = u8::try_from(*n) else {
                    return Ok(None);
                };
                put_self_counters = Some((ek, cnt));
            }
            v2::Cost::DiscardHand if !discard_hand => {
                discard_hand = true;
            }
            v2::Cost::PayLife(v2::ValueExpr::Const(n)) if *n > 0 && pay_life.is_none() => {
                pay_life = Some(RulesInteger::from(i64::from(*n)));
            }
            _ => return Ok(None),
        }
    }

    // Normalize `{T}, Sacrifice ~` into `ManaSacrificeCost::Source { tap: true }`.
    if tap_self {
        match sac_cost.as_mut() {
            Some(
                ManaSacrificeCost::Source { tap }
                | ManaSacrificeCost::ControlledCreature { tap }
                | ManaSacrificeCost::ControlledSubtype { tap, .. }
                | ManaSacrificeCost::ControlledCardType { tap, .. }
                | ManaSacrificeCost::ControlledLandType { tap, .. },
            ) => {
                *tap = true;
            }
            None => {}
        }
    }

    // Must have a recognized mana-ability activation cost (tap, sacrifice, tap-artifact, counter-remove, or pure mana filter).
    let has_paid_mana = paid_mana.is_some() || paid_mana_hybrid_alts.is_some();
    let remove_one_charge = remove_self_counters
        == Some((spellwake_engine::effects::CounterKind::Charge, 1))
        && !tap_self
        && sac_cost.is_none()
        && !tap_controlled_artifact
        && tap_controlled_permanents.is_none()
        && !has_paid_mana
        && pay_life.is_none()
        && !discard_hand
        && matches!(
            spec,
            v2::ManaSpec::AnyColor {
                amount: v2::ValueExpr::Const(1),
                ..
            }
        );
    if remove_one_charge {
        remove_self_counters = None;
    }
    let pure_mana_filter = !tap_self
        && sac_cost.is_none()
        && !tap_controlled_artifact
        && tap_controlled_permanents.is_none()
        && !remove_one_charge
        && remove_self_counters.is_none()
        && put_self_counters.is_none()
        && has_paid_mana;
    if !tap_self
        && sac_cost.is_none()
        && !tap_controlled_artifact
        && tap_controlled_permanents.is_none()
        && !remove_one_charge
        && remove_self_counters.is_none()
        && put_self_counters.is_none()
        && pay_life.is_none()
        && !discard_hand
        && !pure_mana_filter
    {
        return Ok(None);
    }

    // Activation restrictions on mana abilities cannot include `AnyPlayer`.
    let act_res = lower_activation_restrictions(restrictions, ctx)?;
    if act_res
        .as_ref()
        .is_some_and(EngineActivationRestriction::is_any_player)
    {
        return Ok(None);
    }

    // Lower the base `ManaOutput`(s) from `v2::ManaSpec`.
    let base_outputs = if remove_one_charge {
        vec![ManaOutput::CounterBased(
            CounterManaYield::RemoveChargeForColor,
        )]
    } else if let Some(flt) = chosen_color_filter {
        if !matches!(
            spec,
            v2::ManaSpec::ChosenColor(v2::ValueExpr::Const(1))
                | v2::ManaSpec::ThatColor(v2::ValueExpr::Const(1))
        ) {
            return Ok(None);
        }
        let subj = v2::SubjectRef::Each(Box::new(flt.clone()));
        let Ok(sel) = super::filter::lower_zoned_permanent_selector(&subj, ctx) else {
            return Ok(None);
        };
        vec![ManaOutput::SpecialColor(SpecialColorYield::ColorsAmong(
            Box::new(sel),
        ))]
    } else if sac_cost.is_some()
        && matches!(
            spec,
            v2::ManaSpec::ColorFromDomain {
                amount: v2::ValueExpr::Const(1),
                domain: v2::ManaColorDomain::ProducedBySubject { subject: subj, .. },
            } if matches!(
                subj.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatLand
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                        | v2::AnaphoraRef::SacrificedObject
                )
            )
        )
    {
        vec![ManaOutput::SpecialColor(
            SpecialColorYield::SacrificedPermanentProducible,
        )]
    } else {
        let Some(outs) = try_lower_mana_spec_outputs(spec, ctx)? else {
            return Ok(None);
        };
        outs
    };

    // Apply orthogonal modifiers in valid engine order
    // (tap_artifact -> sacrifice -> restrict -> paid -> side_effect -> activation_condition).
    let mut final_outputs = Vec::with_capacity(base_outputs.len());
    for mut out in base_outputs {
        if tap_controlled_artifact {
            if !matches!(out, ManaOutput::Fixed(_)) {
                return Ok(None);
            }
            out = out.tap_controlled_artifact();
        }
        if let Some((filter, count)) = tap_controlled_permanents {
            out = out.tap_controlled_permanents(filter, count, tap_self);
        }
        if let Some(sac) = sac_cost {
            // Engine `ManaOutput::valid` requires sacrifice inner to be Fixed, ChooseColor,
            // or SacrificedPermanentProducible.
            if !matches!(
                out,
                ManaOutput::Fixed(_)
                    | ManaOutput::ChooseColor { .. }
                    | ManaOutput::SpecialColor(SpecialColorYield::SacrificedPermanentProducible)
            ) {
                return Ok(None);
            }
            out = out.sacrifice(sac);
        }
        if discard_hand {
            out = out.discard_hand();
        }
        if let Some(ref life_cost) = pay_life {
            out = out.pay_life(life_cost.clone());
        }
        if let Some((kind, count)) = remove_self_counters {
            out = out.with_modifier(ManaOutputModifier::RemoveSelfCounters { kind, count });
            if !tap_self {
                out = out.skip_source_tap();
            }
        }
        if let Some((kind, count)) = put_self_counters {
            side_effect = Some(ManaSideEffect::AddCounter { kind, count });
            if !tap_self {
                out = out.skip_source_tap();
            }
        }
        if pure_mana_filter
            || (!tap_self
                && (pay_life.is_some() || discard_hand)
                && sac_cost.is_none()
                && !tap_controlled_artifact
                && tap_controlled_permanents.is_none()
                && !remove_one_charge
                && remove_self_counters.is_none()
                && put_self_counters.is_none())
        {
            out = out.skip_source_tap();
        }
        if let Some(rule) = mana_restriction.clone() {
            out = out.with_modifier(ManaOutputModifier::Restrict(rule));
        }
        if let Some(effect) = spend_effect {
            out = out.spend_effect(effect);
        }
        if let Some(ref alts) = paid_mana_hybrid_alts {
            for alt in alts {
                let mut combined = alt.clone();
                if let Some(ref base_paid) = paid_mana {
                    merge_mana_cost(&mut combined, base_paid);
                }
                let mut variant = out.clone().paid(combined);
                if let Some(se) = side_effect.clone() {
                    variant = variant.side_effect(se);
                }
                if let Some(res) = act_res.clone() {
                    variant = variant.with_activation_condition(res);
                }
                final_outputs.push(variant);
            }
            continue;
        }
        if let Some(paid) = paid_mana.clone() {
            out = out.paid(paid);
        }
        if let Some(se) = side_effect.clone() {
            out = out.side_effect(se);
        }
        if let Some(res) = act_res.clone() {
            out = out.with_activation_condition(res);
        }
        final_outputs.push(out);
    }

    Ok(Some(final_outputs))
}

fn substitute_var_x_in_value_expr(expr: &v2::ValueExpr, x_expr: &v2::ValueExpr) -> v2::ValueExpr {
    match expr {
        v2::ValueExpr::Var(v2::VarName::X) => x_expr.clone(),
        v2::ValueExpr::Add(a, b) => v2::ValueExpr::Add(
            Box::new(substitute_var_x_in_value_expr(a, x_expr)),
            Box::new(substitute_var_x_in_value_expr(b, x_expr)),
        ),
        v2::ValueExpr::Sub(a, b) => v2::ValueExpr::Sub(
            Box::new(substitute_var_x_in_value_expr(a, x_expr)),
            Box::new(substitute_var_x_in_value_expr(b, x_expr)),
        ),
        v2::ValueExpr::Mul(a, b) => v2::ValueExpr::Mul(
            Box::new(substitute_var_x_in_value_expr(a, x_expr)),
            Box::new(substitute_var_x_in_value_expr(b, x_expr)),
        ),
        v2::ValueExpr::Div {
            expr: inner,
            denom,
            rounding,
        } => v2::ValueExpr::Div {
            expr: Box::new(substitute_var_x_in_value_expr(inner, x_expr)),
            denom: *denom,
            rounding: *rounding,
        },
        v2::ValueExpr::Min(a, b) => v2::ValueExpr::Min(
            Box::new(substitute_var_x_in_value_expr(a, x_expr)),
            Box::new(substitute_var_x_in_value_expr(b, x_expr)),
        ),
        other => other.clone(),
    }
}

fn substitute_var_x_in_mana_spec(spec: &v2::ManaSpec, x_expr: &v2::ValueExpr) -> v2::ManaSpec {
    match spec {
        v2::ManaSpec::AnyColor {
            amount,
            single_color,
        } => v2::ManaSpec::AnyColor {
            amount: substitute_var_x_in_value_expr(amount, x_expr),
            single_color: *single_color,
        },
        v2::ManaSpec::ColorFromDomain { amount, domain } => v2::ManaSpec::ColorFromDomain {
            amount: substitute_var_x_in_value_expr(amount, x_expr),
            domain: domain.clone(),
        },
        v2::ManaSpec::AnyCombination { amount, choices } => v2::ManaSpec::AnyCombination {
            amount: substitute_var_x_in_value_expr(amount, x_expr),
            choices: choices.clone(),
        },
        v2::ManaSpec::DifferentColors(amount) => {
            v2::ManaSpec::DifferentColors(substitute_var_x_in_value_expr(amount, x_expr))
        }
        v2::ManaSpec::ChosenColor(amount) => {
            v2::ManaSpec::ChosenColor(substitute_var_x_in_value_expr(amount, x_expr))
        }
        v2::ManaSpec::ThatColor(amount) => {
            v2::ManaSpec::ThatColor(substitute_var_x_in_value_expr(amount, x_expr))
        }
        v2::ManaSpec::Either(a, b) => v2::ManaSpec::Either(
            Box::new(substitute_var_x_in_mana_spec(a, x_expr)),
            Box::new(substitute_var_x_in_mana_spec(b, x_expr)),
        ),
        v2::ManaSpec::Scaled { base, scale } => v2::ManaSpec::Scaled {
            base: Box::new(substitute_var_x_in_mana_spec(base, x_expr)),
            scale: substitute_var_x_in_value_expr(scale, x_expr),
        },
        v2::ManaSpec::AnyCombinationOfSubjectColors { subject, amount } => {
            v2::ManaSpec::AnyCombinationOfSubjectColors {
                subject: subject.clone(),
                amount: substitute_var_x_in_value_expr(amount, x_expr),
            }
        }
        v2::ManaSpec::DistinctColorsEach {
            count_per_color,
            num_colors,
        } => v2::ManaSpec::DistinctColorsEach {
            count_per_color: substitute_var_x_in_value_expr(count_per_color, x_expr),
            num_colors: *num_colors,
        },
        other => other.clone(),
    }
}

fn try_lower_mana_spec_outputs(
    spec: &v2::ManaSpec,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<Vec<ManaOutput>>> {
    match spec {
        v2::ManaSpec::Exact(mc) => {
            let Ok(bundle) = lower_v2_mana_bundle(mc) else {
                return Ok(None);
            };
            Ok(Some(vec![ManaOutput::Fixed(bundle)]))
        }
        v2::ManaSpec::Choice(choices) => {
            if choices.is_empty() {
                return Ok(None);
            }
            // Fast path: all choices are single colored symbols (e.g. `{W}` or `{U}`).
            let mut single_colors = BTreeSet::new();
            let mut all_single_colored = true;
            for ch in choices {
                let Ok(bundle) = lower_v2_mana_bundle(ch) else {
                    all_single_colored = false;
                    break;
                };
                if bundle.len() == 1
                    && let Some((&mt, qty)) = bundle.iter().next()
                    && mt != ManaType::Colourless
                    && *qty == RulesInteger::from(1)
                {
                    single_colors.insert(mt);
                } else {
                    all_single_colored = false;
                    break;
                }
            }
            if all_single_colored && !single_colors.is_empty() {
                return Ok(Some(vec![ManaOutput::ChooseColor {
                    amount: 1.into(),
                    colors: single_colors,
                }]));
            }
            // General choice among distinct fixed bundles (e.g. `{C}` or `{G}`, `{R}{R}` or `{G}{G}`).
            let mut outputs = Vec::with_capacity(choices.len());
            for ch in choices {
                let Ok(bundle) = lower_v2_mana_bundle(ch) else {
                    return Ok(None);
                };
                outputs.push(ManaOutput::Fixed(bundle));
            }
            Ok(Some(outputs))
        }
        v2::ManaSpec::AnyColor {
            amount,
            single_color,
        } => match amount {
            v2::ValueExpr::HalfUnits(h) if *h > 0 && *single_color => {
                Ok(Some(vec![ManaOutput::ChooseColorHalf {
                    half_amount: i64::from(*h).into(),
                    colors: ManaOutput::all_colors(),
                }]))
            }
            v2::ValueExpr::Const(n) if *n > 0 => {
                if *n == 1 || *single_color {
                    Ok(Some(vec![ManaOutput::ChooseColor {
                        amount: i64::from(*n).into(),
                        colors: ManaOutput::all_colors(),
                    }]))
                } else if *n == 2 {
                    Ok(Some(vec![ManaOutput::TwoColors { distinct: false }]))
                } else if let Ok(amt) = u8::try_from(*n) {
                    Ok(Some(vec![ManaOutput::SpecialColor(
                        SpecialColorYield::ColorCombination {
                            amount: amt,
                            colors: ManaOutput::all_colors(),
                        },
                    )]))
                } else {
                    Ok(None)
                }
            }
            v2::ValueExpr::Count(filter) if *single_color => {
                let subj = v2::SubjectRef::Each(filter.clone());
                if let Ok(sel) = lower_permanent_selector(&subj, ctx) {
                    return Ok(Some(vec![ManaOutput::Counted {
                        mana_type: None,
                        permanents: sel,
                    }]));
                }
                if let Ok(ve) = crate::v2_lowering::value::lower_value_expr(amount, ctx)
                    && ve.is_world_evaluable()
                {
                    return Ok(Some(vec![ManaOutput::Dynamic(
                        DynamicManaYield::ChosenColorScaledExpr(Box::new(ve)),
                    )]));
                }
                Ok(None)
            }
            v2::ValueExpr::AggregateStat {
                op: v2::AggregateOp::Max,
                stat: StatKind::Power,
                filter,
            } if is_plain_controlled_creature_filter(filter) => {
                Ok(Some(vec![ManaOutput::Dynamic(
                    DynamicManaYield::GreatestCreaturePower,
                )]))
            }
            other if *single_color => {
                if let Ok(ve) = crate::v2_lowering::value::lower_value_expr(other, ctx)
                    && ve.is_world_evaluable()
                {
                    return Ok(Some(vec![ManaOutput::Dynamic(
                        DynamicManaYield::ChosenColorScaledExpr(Box::new(ve)),
                    )]));
                }
                Ok(None)
            }
            _ => Ok(None),
        },
        v2::ManaSpec::ColorFromDomain { amount, domain } => {
            if !matches!(amount, v2::ValueExpr::Const(1)) {
                return Ok(None);
            }
            match domain {
                v2::ManaColorDomain::CommanderColorIdentity => {
                    Ok(Some(vec![ManaOutput::SpecialColor(
                        SpecialColorYield::CommanderColorIdentity,
                    )]))
                }
                v2::ManaColorDomain::OpponentsLandCouldProduce => {
                    Ok(Some(vec![ManaOutput::SpecialColor(
                        SpecialColorYield::OpponentsLandColors,
                    )]))
                }
                v2::ManaColorDomain::Among(filter) => {
                    if let [zr] = filter.zones.as_slice()
                        && zr.zone != v2::ZoneKind::Battlefield
                        && let Ok(src_zone) =
                            crate::v2_lowering::atoms::lower_source_zone_filter(*zr)
                        && let Ok(ef) = crate::v2_lowering::filter::lower_object_filter(filter, ctx)
                    {
                        return Ok(Some(vec![ManaOutput::SpecialColor(
                            SpecialColorYield::ColorsAmongZone {
                                zone: src_zone,
                                filter: Box::new(ef),
                            },
                        )]));
                    }
                    if let [v2::FilterPredicate::DraftColorsForCardsNamed(card_name)] =
                        filter.predicates.as_slice()
                        && filter.zones.is_empty()
                        && filter.any_types.is_empty()
                        && filter.all_types.is_empty()
                    {
                        return Ok(Some(vec![ManaOutput::SpecialColor(
                            SpecialColorYield::DraftColorsForCardsNamed(card_name.clone()),
                        )]));
                    }
                    let subj = v2::SubjectRef::Each(filter.clone());
                    let Ok(sel) = lower_permanent_selector(&subj, ctx) else {
                        return Ok(None);
                    };
                    Ok(Some(vec![ManaOutput::SpecialColor(
                        SpecialColorYield::ColorsAmong(Box::new(sel)),
                    )]))
                }
                v2::ManaColorDomain::ExiledWithSelf => Ok(Some(vec![ManaOutput::SpecialColor(
                    SpecialColorYield::ExiledWithSource,
                )])),
                v2::ManaColorDomain::ProducedBySubject {
                    subject: subj,
                    include_colorless,
                } => match subj.as_ref() {
                    v2::SubjectRef::SelfObject => Ok(Some(vec![ManaOutput::SpecialColor(
                        SpecialColorYield::ColorsAmong(Box::new(PermanentSelector {
                            controller: ControllerSelector::SourceItself,
                            ..PermanentSelector::default()
                        })),
                    )])),
                    v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f)
                        if !*include_colorless && is_plain_opponents_land_filter(f) =>
                    {
                        Ok(Some(vec![ManaOutput::SpecialColor(
                            SpecialColorYield::OpponentsLandColors,
                        )]))
                    }
                    v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f)
                        if f.zones.is_empty()
                            || f.zones.iter().all(|z| z.zone == v2::ZoneKind::Battlefield) =>
                    {
                        let Ok(ef) = crate::v2_lowering::filter::lower_object_filter(f, ctx) else {
                            return Ok(None);
                        };
                        Ok(Some(vec![ManaOutput::SpecialColor(
                            SpecialColorYield::ProducibleByFilter {
                                filter: Box::new(ef),
                                include_colorless: *include_colorless,
                            },
                        )]))
                    }
                    _ => Ok(None),
                },
                v2::ManaColorDomain::OnPlayerClothing { .. } => Ok(None),
            }
        }
        v2::ManaSpec::AnyCombination { amount, choices } => {
            let v2::ValueExpr::Const(n) = amount else {
                return Ok(None);
            };
            let Ok(amt) = u8::try_from(*n) else {
                return Ok(None);
            };
            if amt == 0 || choices.is_empty() {
                return Ok(None);
            }
            let mut colors = BTreeSet::new();
            for ch in choices {
                let Ok(bundle) = lower_v2_mana_bundle(ch) else {
                    return Ok(None);
                };
                if bundle.len() == 1
                    && let Some((&mt, qty)) = bundle.iter().next()
                    && mt != ManaType::Colourless
                    && *qty == RulesInteger::from(1)
                {
                    colors.insert(mt);
                } else {
                    return Ok(None);
                }
            }
            if colors.is_empty() {
                return Ok(None);
            }
            if amt == 1 {
                return Ok(Some(vec![ManaOutput::ChooseColor {
                    amount: 1.into(),
                    colors,
                }]));
            }
            Ok(Some(vec![ManaOutput::SpecialColor(
                SpecialColorYield::ColorCombination {
                    amount: amt,
                    colors,
                },
            )]))
        }
        v2::ManaSpec::ChosenColor(v2::ValueExpr::Const(n))
            if *n > 1 && *n <= i32::from(u8::MAX) =>
        {
            Ok(Some(vec![ManaOutput::SpecialColor(
                SpecialColorYield::EntryChosenColorOnly { amount: *n as u8 },
            )]))
        }
        v2::ManaSpec::ChosenColor(amount) if !matches!(amount, v2::ValueExpr::Const(_)) => {
            if let Ok(ve) = crate::v2_lowering::value::lower_value_expr(amount, ctx)
                && ve.is_world_evaluable()
            {
                return Ok(Some(vec![ManaOutput::Dynamic(
                    DynamicManaYield::ChosenColorScaledExpr(Box::new(ve)),
                )]));
            }
            Ok(None)
        }
        v2::ManaSpec::ThatColor(amount) => {
            if let Ok(ve) = crate::v2_lowering::value::lower_value_expr(amount, ctx)
                && ve.is_world_evaluable()
            {
                return Ok(Some(vec![ManaOutput::Dynamic(
                    DynamicManaYield::ChosenColorScaledExpr(Box::new(ve)),
                )]));
            }
            Ok(None)
        }
        v2::ManaSpec::DifferentColors(v2::ValueExpr::Const(2)) => {
            Ok(Some(vec![ManaOutput::TwoColors { distinct: true }]))
        }
        v2::ManaSpec::Scaled { base, scale }
            if matches!(
                base.as_ref(),
                v2::ManaSpec::ChosenColor(v2::ValueExpr::Const(1))
                    | v2::ManaSpec::AnyColor {
                        amount: v2::ValueExpr::Const(1),
                        ..
                    }
            ) =>
        {
            if let Ok(ve) = crate::v2_lowering::value::lower_value_expr(scale, ctx)
                && ve.is_world_evaluable()
            {
                return Ok(Some(vec![ManaOutput::Dynamic(
                    DynamicManaYield::ChosenColorScaledExpr(Box::new(ve)),
                )]));
            }
            Ok(None)
        }
        v2::ManaSpec::Scaled { base, scale } => match scale {
            v2::ValueExpr::Count(filter) => {
                let subj = v2::SubjectRef::Each(filter.clone());
                let Ok(sel) = lower_permanent_selector(&subj, ctx) else {
                    return Ok(None);
                };
                match base.as_ref() {
                    v2::ManaSpec::Exact(mc) => {
                        let Ok(bundle) = lower_v2_mana_bundle(mc) else {
                            return Ok(None);
                        };
                        if bundle.len() == 1
                            && let Some((&mt, qty)) = bundle.iter().next()
                            && *qty == RulesInteger::from(1)
                        {
                            Ok(Some(vec![ManaOutput::Counted {
                                mana_type: Some(mt),
                                permanents: sel,
                            }]))
                        } else {
                            Ok(None)
                        }
                    }
                    v2::ManaSpec::AnyColor {
                        amount: v2::ValueExpr::Const(1),
                        ..
                    } => Ok(Some(vec![ManaOutput::Counted {
                        mana_type: None,
                        permanents: sel,
                    }])),
                    _ => Ok(None),
                }
            }
            v2::ValueExpr::CounterCount { subject, kind }
                if matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                    && ((*kind == v2::CounterKind::Charge
                        && matches!(base.as_ref(), v2::ManaSpec::Exact(_)))
                        || matches!(
                            base.as_ref(),
                            v2::ManaSpec::AnyColor {
                                amount: v2::ValueExpr::Const(1),
                                single_color: true,
                            } | v2::ManaSpec::ThatColor(v2::ValueExpr::Const(1))
                                | v2::ManaSpec::ChosenColor(v2::ValueExpr::Const(1))
                        )) =>
            {
                match base.as_ref() {
                    v2::ManaSpec::Exact(mc) if *kind == v2::CounterKind::Charge => {
                        let Ok(bundle) = lower_v2_mana_bundle(mc) else {
                            return Ok(None);
                        };
                        if bundle.len() == 1 && bundle.get(&ManaType::Colourless) == Some(&1.into())
                        {
                            Ok(Some(vec![ManaOutput::CounterBased(
                                CounterManaYield::SourceChargeCounters,
                            )]))
                        } else {
                            Ok(None)
                        }
                    }
                    v2::ManaSpec::AnyColor {
                        amount: v2::ValueExpr::Const(1),
                        single_color: true,
                    }
                    | v2::ManaSpec::ThatColor(v2::ValueExpr::Const(1))
                    | v2::ManaSpec::ChosenColor(v2::ValueExpr::Const(1)) => {
                        let Ok(ck) = super::atoms::lower_counter_kind(kind) else {
                            return Ok(None);
                        };
                        Ok(Some(vec![ManaOutput::CounterBased(
                            CounterManaYield::SourceCountersChosenColor(ck),
                        )]))
                    }
                    _ => Ok(None),
                }
            }
            other_scale => {
                if let v2::ManaSpec::Exact(mc) = base.as_ref()
                    && let Ok(bundle) = lower_v2_mana_bundle(mc)
                    && bundle.len() == 1
                    && let Some((&mt, qty)) = bundle.iter().next()
                    && *qty == RulesInteger::from(1)
                    && let Ok(val) = crate::v2_lowering::value::lower_value_expr(other_scale, ctx)
                    && val.is_world_evaluable()
                {
                    Ok(Some(vec![ManaOutput::Dynamic(
                        DynamicManaYield::ScaledExpr {
                            mana_type: mt,
                            amount: Box::new(val),
                        },
                    )]))
                } else {
                    Ok(None)
                }
            }
        },
        v2::ManaSpec::ChosenColor(v2::ValueExpr::Const(1)) => {
            Ok(Some(vec![ManaOutput::SpecialColor(
                SpecialColorYield::EntryChosenColor { fixed: None },
            )]))
        }
        v2::ManaSpec::Either(a, b) => {
            if let Some(fixed) = extract_entry_chosen_color_pair(a, b) {
                return Ok(Some(vec![ManaOutput::SpecialColor(
                    SpecialColorYield::EntryChosenColor { fixed: Some(fixed) },
                )]));
            }
            let Some(mut left) = try_lower_mana_spec_outputs(a, ctx)? else {
                return Ok(None);
            };
            let Some(right) = try_lower_mana_spec_outputs(b, ctx)? else {
                return Ok(None);
            };
            left.extend(right);
            Ok(Some(left))
        }
        v2::ManaSpec::CircledColors => Ok(Some(vec![ManaOutput::SpecialColor(
            SpecialColorYield::SourceCircledColors,
        )])),
        _ => Ok(None),
    }
}

fn extract_entry_chosen_color_pair(a: &v2::ManaSpec, b: &v2::ManaSpec) -> Option<ManaType> {
    let single_colored = |spec: &v2::ManaSpec| -> Option<ManaType> {
        let v2::ManaSpec::Exact(mc) = spec else {
            return None;
        };
        let bundle = lower_v2_mana_bundle(mc).ok()?;
        if bundle.len() == 1
            && let Some((&mt, qty)) = bundle.iter().next()
            && mt != ManaType::Colourless
            && *qty == RulesInteger::from(1)
        {
            Some(mt)
        } else {
            None
        }
    };
    let is_one_chosen =
        |spec: &v2::ManaSpec| matches!(spec, v2::ManaSpec::ChosenColor(v2::ValueExpr::Const(1)));
    if let Some(mt) = single_colored(a)
        && is_one_chosen(b)
    {
        return Some(mt);
    }
    if let Some(mt) = single_colored(b)
        && is_one_chosen(a)
    {
        return Some(mt);
    }
    None
}

pub(crate) fn try_lower_mana_spend_rule(
    rule: &v2::ManaRuleKind,
    ctx: &mut LowerCtx<'_>,
) -> Option<ManaOutputRestriction> {
    match rule {
        v2::ManaRuleKind::SpendPurpose(purpose) => lower_mana_spend_purpose(purpose, ctx),
        v2::ManaRuleKind::SpendForbidden(purpose) => {
            lower_mana_spend_forbidden(purpose).map(ManaOutputRestriction::Fixed)
        }
        v2::ManaRuleKind::SpendRestriction(sr) if !sr.only_for => {
            if let Some(flt) = &sr.spell_filter
                && sr.cast_from_zone.is_none()
            {
                return lower_mana_spend_forbidden(&v2::ManaSpendPurpose::CastSpells(Some(
                    flt.clone(),
                )))
                .map(ManaOutputRestriction::Fixed);
            }
            if let Some(v2::ZoneKind::Hand) = sr.cast_from_zone
                && sr.spell_filter.is_none()
            {
                return Some(ManaOutputRestriction::Fixed(
                    ManaRestriction::NotSpellFromHand,
                ));
            }
            None
        }
        v2::ManaRuleKind::SpendRestriction(sr) => match (&sr.cast_from_zone, &sr.spell_filter) {
            (Some(zone), None) => {
                let mut pred = ManaSpendPredicate::default();
                let cast_mode = match zone {
                    v2::ZoneKind::Graveyard => SpellCastMode::FromGraveyard,
                    v2::ZoneKind::Exile => SpellCastMode::FromExile,
                    _ => return None,
                };
                pred.spell_clauses.push(SpellManaClause {
                    cast_mode: Some(cast_mode),
                    ..Default::default()
                });
                pred.canonicalize();
                Some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(
                    pred,
                )))
            }
            (None, Some(flt)) => lower_spell_mana_restriction(flt, ctx),
            (Some(zone), Some(flt)) => {
                let cast_mode = match zone {
                    v2::ZoneKind::Graveyard => SpellCastMode::FromGraveyard,
                    v2::ZoneKind::Exile => SpellCastMode::FromExile,
                    _ => return None,
                };
                let mut pred = ManaSpendPredicate::default();
                let clauses = lower_spell_mana_clauses(flt, Some(cast_mode), ctx)?;
                pred.spell_clauses.extend(clauses);
                pred.canonicalize();
                pred.is_non_empty().then_some(ManaOutputRestriction::Fixed(
                    ManaRestriction::Predicate(pred),
                ))
            }
            (None, None) => None,
        },
        v2::ManaRuleKind::SpendOnlyColorOnX(_) => None,
        v2::ManaRuleKind::KeepColorAcrossSteps(_) => None,
    }
}

fn lower_mana_spend_forbidden(purpose: &v2::ManaSpendPurpose) -> Option<ManaRestriction> {
    if matches!(purpose, v2::ManaSpendPurpose::GenericManaCosts) {
        return Some(ManaRestriction::Predicate(ManaSpendPredicate {
            allow_any_spell: true,
            allow_any_ability: true,
            special_actions: ManaSpecialAction::ALL.into_iter().collect(),
            disallow_generic: true,
            ..Default::default()
        }));
    }
    if matches!(purpose, v2::ManaSpendPurpose::CastSpells(None)) {
        return Some(ManaRestriction::Predicate(ManaSpendPredicate {
            allow_any_spell: false,
            allow_any_ability: true,
            special_actions: ManaSpecialAction::ALL.into_iter().collect(),
            ..Default::default()
        }));
    }
    let v2::ManaSpendPurpose::CastSpells(Some(flt)) = purpose else {
        return None;
    };
    let no_extra = flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && flt.controller.is_none()
        && flt.owner.is_none()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
        && flt.predicates.is_empty();
    if !no_extra {
        return None;
    }
    if flt.forbidden_types == AstCardTypeMask::ARTIFACT && flt.zones.is_empty() {
        return Some(ManaRestriction::NotNonartifactSpell);
    }
    if flt.forbidden_types.is_empty() && flt.zones.is_empty() {
        return Some(ManaRestriction::Predicate(ManaSpendPredicate {
            allow_any_spell: false,
            allow_any_ability: true,
            special_actions: ManaSpecialAction::ALL.into_iter().collect(),
            ..Default::default()
        }));
    }
    if flt.forbidden_types.is_empty()
        && matches!(
            flt.zones.as_slice(),
            [v2::ZoneRef {
                zone: v2::ZoneKind::Hand,
                owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
            }]
        )
    {
        return Some(ManaRestriction::NotSpellFromHand);
    }
    None
}

fn lower_mana_spend_purpose(
    purpose: &v2::ManaSpendPurpose,
    ctx: &mut LowerCtx<'_>,
) -> Option<ManaOutputRestriction> {
    match purpose {
        v2::ManaSpendPurpose::CastSpells(None) => {
            Some(ManaOutputRestriction::Fixed(ManaRestriction::CastSpell))
        }
        v2::ManaSpendPurpose::CastSpells(Some(flt)) => lower_spell_mana_restriction(flt, ctx),
        v2::ManaSpendPurpose::CastFromZone(zone) => {
            let cast_mode = match zone {
                v2::ZoneKind::Graveyard => SpellCastMode::FromGraveyard,
                v2::ZoneKind::Exile => SpellCastMode::FromExile,
                _ => return None,
            };
            let mut pred = ManaSpendPredicate::default();
            pred.spell_clauses.push(SpellManaClause {
                cast_mode: Some(cast_mode),
                ..Default::default()
            });
            pred.canonicalize();
            Some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(
                pred,
            )))
        }
        v2::ManaSpendPurpose::ActivateAbilities(None) => Some(ManaOutputRestriction::Fixed(
            ManaRestriction::ActivatedAbility,
        )),
        v2::ManaSpendPurpose::ActivateAbilities(Some(flt)) => {
            if is_chosen_creature_type_only_filter(flt) {
                return None;
            }
            let clauses = lower_ability_mana_clauses(flt, ctx)?;
            if clauses.len() == 1
                && clauses[0].source_creature_type.is_none()
                && !clauses[0].source_colorless
                && clauses[0].kind.is_none()
            {
                if clauses[0].source_card_type == Some(CardType::Artifact) {
                    return Some(ManaOutputRestriction::Fixed(
                        ManaRestriction::ArtifactAbility,
                    ));
                }
                if clauses[0].source_card_type == Some(CardType::Creature) {
                    return Some(ManaOutputRestriction::Fixed(
                        ManaRestriction::CreatureAbility,
                    ));
                }
            }
            let mut pred = ManaSpendPredicate {
                ability_clauses: clauses,
                ..Default::default()
            };
            pred.canonicalize();
            pred.is_non_empty()
                .then_some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(
                    pred,
                )))
        }
        v2::ManaSpendPurpose::Foretell => {
            let mut pred = ManaSpendPredicate::default();
            pred.special_actions.insert(ManaSpecialAction::Foretell);
            Some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(
                pred,
            )))
        }
        v2::ManaSpendPurpose::CostsContainingX => Some(ManaOutputRestriction::Fixed(
            ManaRestriction::CostContainingX,
        )),
        v2::ManaSpendPurpose::CostsContainingColorless => {
            let pred = ManaSpendPredicate {
                allow_cost_containing_colorless: true,
                ..Default::default()
            };
            Some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(
                pred,
            )))
        }
        v2::ManaSpendPurpose::AnyOf(purposes) => {
            if purposes.is_empty() {
                return None;
            }
            if let [a, b] = purposes.as_slice()
                && let Some(res) = extract_min_mv_or_x_spell_restriction(a, b)
            {
                return Some(ManaOutputRestriction::Fixed(res));
            }
            // Check for chosen-creature-type spell or ability patterns.
            let mut has_chosen_spell = false;
            let mut has_chosen_ability = false;
            let mut pred = ManaSpendPredicate::default();
            for p in purposes {
                match p {
                    v2::ManaSpendPurpose::CastSpells(Some(flt))
                        if is_chosen_creature_type_only_filter(flt) =>
                    {
                        has_chosen_spell = true;
                    }
                    v2::ManaSpendPurpose::ActivateAbilities(Some(flt))
                        if is_chosen_creature_type_only_filter(flt) =>
                    {
                        has_chosen_ability = true;
                    }
                    other => {
                        append_purpose_to_predicate(other, &mut pred, ctx)?;
                    }
                }
            }
            pred.canonicalize();
            match (has_chosen_spell, has_chosen_ability, pred.is_non_empty()) {
                (true, true, false) => Some(ManaOutputRestriction::ChosenCreatureType(
                    ChosenTypeManaScope::CreatureSpellOrAbility,
                )),
                (true, false, false) => Some(ManaOutputRestriction::ChosenCreatureType(
                    ChosenTypeManaScope::CreatureSpell,
                )),
                (true, false, true) => Some(ManaOutputRestriction::ChosenCreatureTypeOr(pred)),
                (false, false, true) => Some(ManaOutputRestriction::Fixed(
                    ManaRestriction::Predicate(pred),
                )),
                _ => None,
            }
        }
        v2::ManaSpendPurpose::GainClassLevel => {
            let mut pred = ManaSpendPredicate::default();
            pred.ability_clauses.push(AbilityManaClause {
                kind: Some(AbilitySpendKind::GainClassLevel),
                ..Default::default()
            });
            Some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(
                pred,
            )))
        }
        v2::ManaSpendPurpose::TurnFaceUp(filter) => {
            let action = lower_turn_face_up_action(filter.as_deref())?;
            let mut pred = ManaSpendPredicate::default();
            pred.special_actions.insert(action);
            Some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(
                pred,
            )))
        }
        v2::ManaSpendPurpose::UnlockDoor => {
            let mut pred = ManaSpendPredicate::default();
            pred.special_actions.insert(ManaSpecialAction::UnlockDoor);
            Some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(
                pred,
            )))
        }
        v2::ManaSpendPurpose::PayMorphCost => {
            let mut pred = ManaSpendPredicate::default();
            pred.special_actions.insert(ManaSpecialAction::PayMorphCost);
            Some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(
                pred,
            )))
        }
        v2::ManaSpendPurpose::TurnManifestedFaceUp => {
            let mut pred = ManaSpendPredicate::default();
            pred.special_actions
                .insert(ManaSpecialAction::TurnManifestedFaceUp);
            Some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(
                pred,
            )))
        }
        v2::ManaSpendPurpose::CastLastExiledWithSelf => {
            let mut pred = ManaSpendPredicate {
                only_last_exiled_with_source: true,
                ..Default::default()
            };
            pred.canonicalize();
            Some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(
                pred,
            )))
        }
        v2::ManaSpendPurpose::CastNthSpellInTurn(n) => Some(ManaOutputRestriction::Fixed(
            ManaRestriction::NthSpellInTurn(*n),
        )),
        v2::ManaSpendPurpose::PayUnCosts => {
            Some(ManaOutputRestriction::Fixed(ManaRestriction::UnCosts))
        }
        v2::ManaSpendPurpose::ActivateThisAbilityWithColor
        | v2::ManaSpendPurpose::GenericManaCosts => None,
    }
}

fn lower_turn_face_up_action(filter: Option<&v2::ObjectFilter>) -> Option<ManaSpecialAction> {
    let Some(flt) = filter else {
        return Some(ManaSpecialAction::TurnFaceUp);
    };
    let extra_flags = flt.flags.0 & !v2::FilterFlags::FACE_DOWN.0;
    let no_extra = flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && matches!(flt.controller, None | Some(ControllerRelation::You))
        && flt.owner.is_none()
        && flt.zones.is_empty()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && extra_flags == 0
        && flt.predicates.is_empty()
        && !flt.any_card
        && !flt.any_spell
        && !flt.is_ability;
    if !no_extra {
        return None;
    }
    let is_creature = (flt.all_types == AstCardTypeMask::CREATURE && flt.any_types.is_empty())
        || (flt.any_types == AstCardTypeMask::CREATURE && flt.all_types.is_empty());
    if is_creature && !flt.any_permanent {
        return Some(ManaSpecialAction::TurnCreatureFaceUp);
    }
    if flt.all_types.is_empty() && flt.any_types.is_empty() && flt.any_permanent {
        return Some(ManaSpecialAction::TurnFaceUp);
    }
    None
}

fn append_purpose_to_predicate(
    purpose: &v2::ManaSpendPurpose,
    pred: &mut ManaSpendPredicate,
    ctx: &LowerCtx<'_>,
) -> Option<()> {
    match purpose {
        v2::ManaSpendPurpose::CastSpells(None) => {
            pred.allow_any_spell = true;
            Some(())
        }
        v2::ManaSpendPurpose::CastSpells(Some(flt)) => {
            if flt.flags == v2::FilterFlags::HAS_X_IN_MANA_COST
                && flt.all_types.is_empty()
                && flt.any_types.is_empty()
                && flt.forbidden_types.is_empty()
                && flt.subtypes.is_empty()
            {
                pred.allow_cost_containing_x = true;
                return Some(());
            }
            // Disjunctive spell filter where one or more branches are pure `{X}`-in-mana-cost
            // (e.g. "spells with mana value 5 or greater or spells with {X} in their mana costs"):
            if flt.all_types.is_empty()
                && flt.any_types.is_empty()
                && flt.forbidden_types.is_empty()
                && flt.required_supertypes.is_empty()
                && flt.forbidden_supertypes.is_empty()
                && flt.subtypes.is_empty()
                && flt.forbidden_subtypes.is_empty()
                && flt.any_colors.is_empty()
                && flt.forbidden_colors.is_empty()
                && flt.color_arity.is_none()
                && flt.controller.is_none()
                && flt.owner.is_none()
                && flt.zones.is_empty()
                && flt.combat.is_none()
                && flt.tapped.is_none()
                && flt.token.is_none()
                && flt.required_keywords.is_empty()
                && flt.forbidden_keywords.is_empty()
                && flt.stat_bounds.is_empty()
                && flt.flags.is_empty()
                && flt.predicates.len() == 1
                && let v2::FilterPredicate::AnyOf(branches) = &flt.predicates[0]
                && !branches.is_empty()
                && branches.iter().any(|b| {
                    b.flags == v2::FilterFlags::HAS_X_IN_MANA_COST
                        && b.all_types.is_empty()
                        && b.any_types.is_empty()
                        && b.forbidden_types.is_empty()
                        && b.subtypes.is_empty()
                        && b.stat_bounds.is_empty()
                        && b.predicates.is_empty()
                })
            {
                for branch in branches {
                    if branch.flags == v2::FilterFlags::HAS_X_IN_MANA_COST
                        && branch.all_types.is_empty()
                        && branch.any_types.is_empty()
                        && branch.forbidden_types.is_empty()
                        && branch.subtypes.is_empty()
                        && branch.stat_bounds.is_empty()
                        && branch.predicates.is_empty()
                    {
                        pred.allow_cost_containing_x = true;
                    } else {
                        pred.spell_clauses
                            .extend(lower_spell_mana_clauses(branch, None, ctx)?);
                    }
                }
                return Some(());
            }

            let clauses = lower_spell_mana_clauses(flt, None, ctx)?;
            pred.spell_clauses.extend(clauses);
            Some(())
        }
        v2::ManaSpendPurpose::CastFromZone(zone) => {
            let cast_mode = match zone {
                v2::ZoneKind::Graveyard => SpellCastMode::FromGraveyard,
                v2::ZoneKind::Exile => SpellCastMode::FromExile,
                _ => return None,
            };
            pred.spell_clauses.push(SpellManaClause {
                cast_mode: Some(cast_mode),
                ..Default::default()
            });
            Some(())
        }
        v2::ManaSpendPurpose::ActivateAbilities(None) => {
            pred.allow_any_ability = true;
            Some(())
        }
        v2::ManaSpendPurpose::ActivateAbilities(Some(flt)) => {
            let clauses = lower_ability_mana_clauses(flt, ctx)?;
            pred.ability_clauses.extend(clauses);
            Some(())
        }
        v2::ManaSpendPurpose::Foretell => {
            pred.special_actions.insert(ManaSpecialAction::Foretell);
            Some(())
        }
        v2::ManaSpendPurpose::CostsContainingX => {
            pred.allow_cost_containing_x = true;
            Some(())
        }
        v2::ManaSpendPurpose::CostsContainingColorless => {
            pred.allow_cost_containing_colorless = true;
            Some(())
        }
        v2::ManaSpendPurpose::AnyOf(inner) => {
            for p in inner {
                append_purpose_to_predicate(p, pred, ctx)?;
            }
            Some(())
        }
        v2::ManaSpendPurpose::GainClassLevel => {
            pred.ability_clauses.push(AbilityManaClause {
                kind: Some(AbilitySpendKind::GainClassLevel),
                ..Default::default()
            });
            Some(())
        }
        v2::ManaSpendPurpose::TurnFaceUp(filter) => {
            let action = lower_turn_face_up_action(filter.as_deref())?;
            pred.special_actions.insert(action);
            Some(())
        }
        v2::ManaSpendPurpose::UnlockDoor => {
            pred.special_actions.insert(ManaSpecialAction::UnlockDoor);
            Some(())
        }
        v2::ManaSpendPurpose::PayMorphCost => {
            pred.special_actions.insert(ManaSpecialAction::PayMorphCost);
            Some(())
        }
        v2::ManaSpendPurpose::TurnManifestedFaceUp => {
            pred.special_actions
                .insert(ManaSpecialAction::TurnManifestedFaceUp);
            Some(())
        }
        v2::ManaSpendPurpose::CastLastExiledWithSelf
        | v2::ManaSpendPurpose::ActivateThisAbilityWithColor
        | v2::ManaSpendPurpose::GenericManaCosts
        | v2::ManaSpendPurpose::CastNthSpellInTurn(_)
        | v2::ManaSpendPurpose::PayUnCosts => None,
    }
}

fn is_chosen_creature_type_only_filter(flt: &v2::ObjectFilter) -> bool {
    let types = flt.all_types.union(flt.any_types);
    (types.is_empty() || types == AstCardTypeMask::CREATURE)
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && flt.controller.is_none()
        && flt.owner.is_none()
        && flt.zones.is_empty()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
        && flt.predicates == [v2::FilterPredicate::OfChosenCreatureType]
}

fn is_monocolored_of_chosen_color_filter(flt: &v2::ObjectFilter) -> bool {
    flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity == Some(ColorArity::Monocolored)
        && flt.controller.is_none()
        && flt.owner.is_none()
        && flt.zones.is_empty()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
        && matches!(
            flt.predicates.as_slice(),
            [v2::FilterPredicate::OfThatColor | v2::FilterPredicate::OfChosenColor]
        )
}

fn lower_spell_mana_restriction(
    flt: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> Option<ManaOutputRestriction> {
    if is_chosen_creature_type_only_filter(flt) {
        return Some(ManaOutputRestriction::ChosenCreatureType(
            ChosenTypeManaScope::CreatureSpell,
        ));
    }
    if is_monocolored_of_chosen_color_filter(flt) {
        return Some(ManaOutputRestriction::MonocoloredOfChosenColor);
    }
    if flt.flags == v2::FilterFlags::IS_COMMANDER
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.subtypes.is_empty()
        && flt.predicates.is_empty()
    {
        return Some(ManaOutputRestriction::Fixed(
            ManaRestriction::CommanderSpell,
        ));
    }
    if flt.flags == v2::FilterFlags::HAS_X_IN_MANA_COST
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.subtypes.is_empty()
        && flt.predicates.is_empty()
    {
        return Some(ManaOutputRestriction::Fixed(
            ManaRestriction::CostContainingX,
        ));
    }
    if is_colored_spell_without_x_filter(flt) {
        return Some(ManaOutputRestriction::Fixed(
            ManaRestriction::ColoredSpellWithoutX,
        ));
    }
    if flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.subtypes.is_empty()
        && flt.flags.is_empty()
        && flt.predicates.len() == 1
    {
        match &flt.predicates[0] {
            v2::FilterPredicate::HasWatermark(v2::WatermarkSpec::Any) => {
                return Some(ManaOutputRestriction::Fixed(
                    ManaRestriction::SpellWithWatermark,
                ));
            }
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::Watermark,
                negated: false,
                ..
            } => {
                return Some(ManaOutputRestriction::Fixed(
                    ManaRestriction::SpellSharingWatermarkWithSource,
                ));
            }
            _ => {}
        }
    }
    if flt.any_spell
        && !flt.any_permanent
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.color_arity.is_none()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.controller.is_none()
        && flt.owner.is_none()
        && flt.zones.is_empty()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
        && flt.predicates.is_empty()
    {
        return Some(ManaOutputRestriction::Fixed(ManaRestriction::CastSpell));
    }
    if flt.any_permanent
        && flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.color_arity.is_none()
        && flt.any_colors.is_empty()
        && flt.flags.is_empty()
        && flt.predicates.is_empty()
    {
        return Some(ManaOutputRestriction::Fixed(
            ManaRestriction::PermanentSpell,
        ));
    }

    // Fast paths for common canonical single restrictions.
    if flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.controller.is_none()
        && flt.owner.is_none()
        && flt.zones.is_empty()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
        && flt.predicates.is_empty()
    {
        let types = flt.all_types.union(flt.any_types);
        if flt.subtypes.len() == 1
            && !flt.subtypes_match_any
            && flt.forbidden_types.is_empty()
            && flt.required_supertypes.is_empty()
            && flt.color_arity.is_none()
            && types == AstCardTypeMask::CREATURE
            && let Some(ct) = ctx.lookup_creature_type(&flt.subtypes[0])
        {
            return Some(ManaOutputRestriction::Fixed(
                ManaRestriction::CreatureSpellOfType(Some(ct)),
            ));
        }
        if flt.subtypes.is_empty() && flt.forbidden_supertypes.is_empty() {
            if flt.forbidden_types == AstCardTypeMask::CREATURE
                && types.is_empty()
                && flt.required_supertypes.is_empty()
                && flt.color_arity.is_none()
            {
                return Some(ManaOutputRestriction::Fixed(
                    ManaRestriction::NoncreatureSpell,
                ));
            }
            if flt.forbidden_types.is_empty()
                && flt.required_supertypes.is_empty()
                && flt.color_arity.is_none()
            {
                if types == AstCardTypeMask::CREATURE {
                    return Some(ManaOutputRestriction::Fixed(ManaRestriction::CreatureSpell));
                }
                if types == AstCardTypeMask::ARTIFACT {
                    return Some(ManaOutputRestriction::Fixed(ManaRestriction::ArtifactSpell));
                }
                if types == AstCardTypeMask::ENCHANTMENT {
                    return Some(ManaOutputRestriction::Fixed(
                        ManaRestriction::EnchantmentSpell,
                    ));
                }
                if types == AstCardTypeMask::PLANESWALKER {
                    return Some(ManaOutputRestriction::Fixed(
                        ManaRestriction::PlaneswalkerSpell,
                    ));
                }
                if types == AstCardTypeMask::INSTANT.union(AstCardTypeMask::SORCERY)
                    && flt.all_types.is_empty()
                {
                    return Some(ManaOutputRestriction::Fixed(
                        ManaRestriction::InstantOrSorcerySpell,
                    ));
                }
            }
            if types.is_empty()
                && flt.forbidden_types.is_empty()
                && flt.required_supertypes == SupertypeMask::LEGENDARY
                && flt.color_arity.is_none()
            {
                return Some(ManaOutputRestriction::Fixed(
                    ManaRestriction::LegendarySpell,
                ));
            }
            if types.is_empty()
                && flt.forbidden_types.is_empty()
                && flt.required_supertypes.is_empty()
            {
                if flt.color_arity == Some(ColorArity::Colorless) {
                    return Some(ManaOutputRestriction::Fixed(
                        ManaRestriction::ColorlessSpell,
                    ));
                }
                if flt.color_arity == Some(ColorArity::Multicolored) {
                    return Some(ManaOutputRestriction::Fixed(
                        ManaRestriction::MulticoloredSpell,
                    ));
                }
            }
        }
    }

    // Disjunctive spell filter where one or more branches are pure `{X}`-in-mana-cost
    // (e.g. "spells with mana value 5 or greater or spells with {X} in their mana costs"):
    if flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && flt.controller.is_none()
        && flt.owner.is_none()
        && flt.zones.is_empty()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
        && flt.predicates.len() == 1
        && let v2::FilterPredicate::AnyOf(branches) = &flt.predicates[0]
        && !branches.is_empty()
        && branches.iter().any(|b| {
            b.flags == v2::FilterFlags::HAS_X_IN_MANA_COST
                && b.all_types.is_empty()
                && b.any_types.is_empty()
                && b.forbidden_types.is_empty()
                && b.subtypes.is_empty()
                && b.stat_bounds.is_empty()
                && b.predicates.is_empty()
        })
    {
        let mut pred = ManaSpendPredicate::default();
        for branch in branches {
            if branch.flags == v2::FilterFlags::HAS_X_IN_MANA_COST
                && branch.all_types.is_empty()
                && branch.any_types.is_empty()
                && branch.forbidden_types.is_empty()
                && branch.subtypes.is_empty()
                && branch.stat_bounds.is_empty()
                && branch.predicates.is_empty()
            {
                pred.allow_cost_containing_x = true;
            } else {
                pred.spell_clauses
                    .extend(lower_spell_mana_clauses(branch, None, ctx)?);
            }
        }
        pred.canonicalize();
        return pred.is_non_empty().then_some(ManaOutputRestriction::Fixed(
            ManaRestriction::Predicate(pred),
        ));
    }

    let clauses = lower_spell_mana_clauses(flt, None, ctx)?;
    let mut pred = ManaSpendPredicate {
        spell_clauses: clauses,
        ..Default::default()
    };
    pred.canonicalize();
    pred.is_non_empty()
        .then_some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(
            pred,
        )))
}

fn lower_spell_mana_clauses(
    flt: &v2::ObjectFilter,
    extra_cast_mode: Option<SpellCastMode>,
    ctx: &LowerCtx<'_>,
) -> Option<Vec<SpellManaClause>> {
    // Disjunctive spell filter (e.g. "spells with mana value 5 or greater or spells with {X} in their mana costs"):
    // lower each branch into its own `SpellManaClause` and flatten.
    if flt.all_types.is_empty()
        && flt.any_types.is_empty()
        && flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && flt.controller.is_none()
        && flt.owner.is_none()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
        && flt.predicates.len() == 1
        && let v2::FilterPredicate::AnyOf(branches) = &flt.predicates[0]
        && !branches.is_empty()
    {
        let mut combined = Vec::new();
        for branch in branches {
            combined.extend(lower_spell_mana_clauses(branch, extra_cast_mode, ctx)?);
        }
        return Some(combined);
    }

    if !flt.forbidden_supertypes.is_empty()
        || !flt.forbidden_subtypes.is_empty()
        || !flt.forbidden_colors.is_empty()
        || flt.controller.is_some()
        || !matches!(
            flt.owner,
            None | Some(spellwake_oracle_compiler::ast::ControllerRelation::NotYou)
        )
        || flt.combat.is_some()
        || flt.tapped.is_some()
        || flt.token.is_some()
        || !flt.forbidden_keywords.is_empty()
        || flt.any_permanent
    {
        return None;
    }

    let owner_cast_mode = match flt.owner {
        Some(spellwake_oracle_compiler::ast::ControllerRelation::NotYou) => {
            if extra_cast_mode.is_some() {
                return None;
            }
            Some(SpellCastMode::NotOwned)
        }
        _ => extra_cast_mode,
    };

    let mut base = SpellManaClause {
        cast_mode: owner_cast_mode,
        ..Default::default()
    };

    // Supertypes
    if !flt.required_supertypes.is_empty() {
        let supers = lower_supertype_set(flt.required_supertypes);
        if supers.len() != 1 {
            return None;
        }
        base.supertype = supers.into_iter().next();
    }

    // Forbidden card type
    if !flt.forbidden_types.is_empty() {
        let forb = lower_card_type_set(flt.forbidden_types);
        if forb.len() != 1 {
            return None;
        }
        base.exclude_card_type = forb.into_iter().next();
    }

    // Color / arity
    if !flt.any_colors.is_empty() && flt.color_arity.is_some() {
        return None;
    }
    if !flt.any_colors.is_empty() {
        let colors = lower_color_set(flt.any_colors);
        if colors.len() != 1 {
            return None;
        }
        base.color_rule = colors.into_iter().next().map(SpellColorRule::ExactColor);
    } else if let Some(arity) = flt.color_arity {
        base.color_rule = Some(match arity {
            ColorArity::Colorless => SpellColorRule::Colorless,
            ColorArity::Colored => SpellColorRule::Colored,
            ColorArity::Multicolored => SpellColorRule::Multicolored,
            ColorArity::Monocolored => SpellColorRule::ExactColorCount(1),
        });
    }

    // Keywords
    if flt.required_keywords.len() > 1 {
        return None;
    }
    if let Some(kw) = flt.required_keywords.first() {
        base.keyword = Some(match kw {
            v2::KeywordKind::Devoid => ManaSpellKeyword::Devoid,
            v2::KeywordKind::Freerunning => ManaSpellKeyword::Freerunning,
            v2::KeywordKind::Foretell => ManaSpellKeyword::Foretell,
            v2::KeywordKind::Flashback => ManaSpellKeyword::Flashback,
            v2::KeywordKind::Disturb => ManaSpellKeyword::Disturb,
            _ => return None,
        });
    }

    // Zones -> cast mode
    if !flt.zones.is_empty() {
        if base.cast_mode.is_some() || flt.zones.len() != 1 {
            return None;
        }
        base.cast_mode = Some(match flt.zones[0].zone {
            v2::ZoneKind::Graveyard => SpellCastMode::FromGraveyard,
            v2::ZoneKind::Exile => SpellCastMode::FromExile,
            _ => return None,
        });
    }

    // Flags
    let mut rem_flags = flt.flags.0;
    if rem_flags & v2::FilterFlags::FACE_DOWN.0 != 0 {
        if base.cast_mode.is_some() {
            return None;
        }
        base.cast_mode = Some(SpellCastMode::FaceDown);
        rem_flags &= !v2::FilterFlags::FACE_DOWN.0;
    }
    if rem_flags & v2::FilterFlags::KICKED.0 != 0 {
        if base.cast_mode.is_some() {
            return None;
        }
        base.cast_mode = Some(SpellCastMode::Kicked);
        rem_flags &= !v2::FilterFlags::KICKED.0;
    }
    if rem_flags != 0 {
        return None;
    }

    // Predicates
    let mut any_of_branches: Option<&[v2::ObjectFilter]> = None;
    for pred in &flt.predicates {
        if is_no_abilities_predicate(pred) {
            base.no_abilities = true;
            continue;
        }
        if let v2::FilterPredicate::AnyOf(branches) = pred
            && !branches.is_empty()
            && any_of_branches.is_none()
            && flt.all_types.is_empty()
            && flt.any_types.is_empty()
            && flt.subtypes.is_empty()
        {
            any_of_branches = Some(branches.as_slice());
            continue;
        }
        let cm = match pred {
            v2::FilterPredicate::FromOutsideHand | v2::FilterPredicate::NotCastFromHand => {
                SpellCastMode::NotFromHand
            }
            v2::FilterPredicate::NotOwnedByController => SpellCastMode::NotOwned,
            v2::FilterPredicate::NthSpellCastThisTurn(2) => SpellCastMode::SecondSpellThisTurn,
            _ => return None,
        };
        if base.cast_mode.replace(cm).is_some() {
            return None;
        }
    }
    if let Some(branches) = any_of_branches {
        let mut all_clauses = Vec::new();
        for branch in branches {
            let mut sub_clauses = lower_spell_mana_clauses(branch, base.cast_mode, ctx)?;
            for c in &mut sub_clauses {
                if base.supertype.is_some() {
                    c.supertype = c.supertype.or(base.supertype);
                }
                if base.exclude_card_type.is_some() {
                    c.exclude_card_type = c.exclude_card_type.or(base.exclude_card_type);
                }
                if base.color_rule.is_some() {
                    c.color_rule = c.color_rule.or(base.color_rule);
                }
                if base.keyword.is_some() {
                    c.keyword = c.keyword.or(base.keyword);
                }
                if base.no_abilities {
                    c.no_abilities = true;
                }
            }
            all_clauses.extend(sub_clauses);
        }
        return Some(all_clauses);
    }

    // Stat bounds (min mana value)
    if flt.stat_bounds.len() > 1 {
        return None;
    }
    if let Some(sb) = flt.stat_bounds.first() {
        if sb.stat != StatKind::ManaValue {
            return None;
        }
        let v2::ValueExpr::Const(n) = sb.value.as_ref() else {
            return None;
        };
        let min_mv = match sb.op {
            CompareOp::Ge if *n >= 0 => u8::try_from(*n).ok()?,
            CompareOp::Gt if *n >= 0 => u8::try_from(*n + 1).ok()?,
            _ => return None,
        };
        base.min_mana_value = Some(min_mv);
    }

    // Card types (either single conjunctive type or disjunctive any_types)
    let type_variants: Vec<Option<CardType>> = if !flt.all_types.is_empty() {
        if !flt.any_types.is_empty() {
            return None;
        }
        let all = lower_card_type_set(flt.all_types);
        if all.len() != 1 {
            return None;
        }
        vec![all.into_iter().next()]
    } else if !flt.any_types.is_empty() {
        lower_card_type_set(flt.any_types)
            .into_iter()
            .map(Some)
            .collect()
    } else {
        vec![None]
    };

    // Subtypes (single subtype or disjunctive `subtypes_match_any`)
    // When `any_types` only contains non-creature spell types (e.g. instant/sorcery) alongside
    // creature subtypes (e.g. "instant, sorcery, Demon, and Spirit spells" on Séance Board),
    // treat card types and subtypes as disjunctive alternatives rather than an impossible intersection.
    let disjunctive_type_or_creature_subtype = flt.all_types.is_empty()
        && !flt.any_types.is_empty()
        && !flt.subtypes.is_empty()
        && (flt.subtypes.len() == 1 || flt.subtypes_match_any)
        && (flt.any_types.0 & AstCardTypeMask::CREATURE.0) == 0
        && flt
            .subtypes
            .iter()
            .all(|raw| expand_mana_creature_subtypes(raw, ctx).is_some());

    let mut clauses = Vec::new();
    if disjunctive_type_or_creature_subtype {
        for ct_opt in &type_variants {
            let mut with_type = base;
            with_type.card_type = *ct_opt;
            clauses.push(with_type);
        }
        for raw in &flt.subtypes {
            if let Some(cts) = expand_mana_creature_subtypes(raw, ctx) {
                for ct in cts {
                    let mut c = base;
                    c.creature_type = Some(ct);
                    clauses.push(c);
                }
            }
        }
        return Some(clauses);
    }
    for ct_opt in &type_variants {
        let mut with_type = base;
        with_type.card_type = *ct_opt;
        if flt.subtypes.is_empty() {
            clauses.push(with_type);
        } else if flt.subtypes.len() == 1 || flt.subtypes_match_any {
            for raw in &flt.subtypes {
                if raw.eq_ignore_ascii_case("aura") {
                    let mut c = with_type;
                    c.is_aura = true;
                    clauses.push(c);
                } else if let Some(cts) = expand_mana_creature_subtypes(raw, ctx) {
                    for ct in cts {
                        let mut c = with_type;
                        c.creature_type = Some(ct);
                        clauses.push(c);
                    }
                } else if let Some(at) = LowerCtx::lookup_artifact_subtype(raw) {
                    let mut c = with_type;
                    c.artifact_subtype = Some(at);
                    clauses.push(c);
                } else if let Some(et) = LowerCtx::lookup_enchantment_subtype(raw) {
                    let mut c = with_type;
                    c.enchantment_subtype = Some(et);
                    clauses.push(c);
                } else if let Some(st) = LowerCtx::lookup_spell_subtype(raw) {
                    let mut c = with_type;
                    c.spell_subtype = Some(st);
                    clauses.push(c);
                } else {
                    let pt = PlaneswalkerSubtype::from_label(raw)?;
                    let mut c = with_type;
                    c.planeswalker_subtype = Some(pt);
                    clauses.push(c);
                }
            }
        } else {
            return None;
        }
    }

    if clauses.is_empty() || clauses.iter().all(|c| *c == SpellManaClause::default()) {
        return None;
    }
    Some(clauses)
}

fn lower_ability_mana_clauses(
    flt: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> Option<Vec<AbilityManaClause>> {
    if !flt.forbidden_types.is_empty()
        || !flt.required_supertypes.is_empty()
        || !flt.forbidden_supertypes.is_empty()
        || !flt.forbidden_subtypes.is_empty()
        || !flt.any_colors.is_empty()
        || !flt.forbidden_colors.is_empty()
        || flt.controller.is_some()
        || flt.owner.is_some()
        || !flt.zones.is_empty()
        || flt.combat.is_some()
        || flt.tapped.is_some()
        || flt.token.is_some()
        || !flt.required_keywords.is_empty()
        || !flt.forbidden_keywords.is_empty()
        || !flt.stat_bounds.is_empty()
        || !flt.flags.is_empty()
        || !flt.predicates.is_empty()
    {
        return None;
    }

    let source_colorless = match flt.color_arity {
        None => false,
        Some(ColorArity::Colorless) => true,
        Some(_) => return None,
    };

    let type_variants: Vec<Option<CardType>> = if !flt.all_types.is_empty() {
        if !flt.any_types.is_empty() {
            return None;
        }
        let all = lower_card_type_set(flt.all_types);
        if all.len() != 1 {
            return None;
        }
        vec![all.into_iter().next()]
    } else if !flt.any_types.is_empty() {
        lower_card_type_set(flt.any_types)
            .into_iter()
            .map(Some)
            .collect()
    } else {
        vec![None]
    };

    let mut clauses = Vec::new();
    for ct_opt in &type_variants {
        if flt.subtypes.is_empty() {
            clauses.push(AbilityManaClause {
                source_card_type: *ct_opt,
                source_creature_type: None,
                source_colorless,
                kind: None,
            });
        } else if flt.subtypes.len() == 1 || flt.subtypes_match_any {
            for raw in &flt.subtypes {
                for ct in expand_mana_creature_subtypes(raw, ctx)? {
                    clauses.push(AbilityManaClause {
                        source_card_type: *ct_opt,
                        source_creature_type: Some(ct),
                        source_colorless,
                        kind: None,
                    });
                }
            }
        } else {
            return None;
        }
    }

    if clauses.is_empty() || clauses.iter().all(|c| *c == AbilityManaClause::default()) {
        return None;
    }
    Some(clauses)
}

fn expand_mana_creature_subtypes(raw: &str, ctx: &LowerCtx<'_>) -> Option<Vec<CreatureTypeId>> {
    if raw.eq_ignore_ascii_case("outlaw") {
        let mut out = Vec::with_capacity(5);
        for member in ["Assassin", "Mercenary", "Pirate", "Rogue", "Warlock"] {
            out.push(ctx.lookup_creature_type(member)?);
        }
        return Some(out);
    }
    ctx.lookup_creature_type(raw).map(|ct| vec![ct])
}

pub(crate) fn try_lower_mana_spend_choice_branches(
    branches: &[Vec<v2::Effect>],
    ctx: &LowerCtx<'_>,
) -> Option<ManaOutputRestriction> {
    if branches.len() < 2 {
        return None;
    }
    let mut pred = ManaSpendPredicate::default();
    let mut saw_mana_rule = false;
    for branch in branches {
        match branch.as_slice() {
            [
                v2::Effect::MutatePlayer {
                    player: v2::PlayerRef::You,
                    mutation: v2::PlayerMutation::ManaRule(v2::ManaRuleKind::SpendPurpose(p)),
                    ..
                },
            ] => {
                saw_mana_rule = true;
                append_purpose_to_predicate(p, &mut pred, ctx)?;
            }
            [
                v2::Effect::MutatePlayer {
                    player: v2::PlayerRef::You,
                    mutation:
                        v2::PlayerMutation::GrantPlayPermission {
                            cast_only: true,
                            subject,
                            free: false,
                        },
                    ..
                },
            ] => match subject.as_ref() {
                v2::SubjectRef::Group(flt)
                | v2::SubjectRef::All(flt)
                | v2::SubjectRef::Each(flt) => {
                    pred.spell_clauses
                        .extend(lower_spell_mana_clauses(flt, None, ctx)?);
                }
                _ => return None,
            },
            _ => return None,
        }
    }
    if !saw_mana_rule {
        return None;
    }
    pred.canonicalize();
    let instant_clause = SpellManaClause {
        card_type: Some(CardType::Instant),
        ..Default::default()
    };
    let sorcery_clause = SpellManaClause {
        card_type: Some(CardType::Sorcery),
        ..Default::default()
    };
    if pred.special_actions.len() == 1
        && pred.special_actions.contains(&ManaSpecialAction::Foretell)
        && pred.ability_clauses.is_empty()
        && !pred.allow_any_spell
        && !pred.allow_any_ability
        && !pred.allow_cost_containing_x
        && !pred.allow_cost_containing_colorless
        && pred.spell_clauses.len() == 2
        && pred.spell_clauses.contains(&instant_clause)
        && pred.spell_clauses.contains(&sorcery_clause)
    {
        return Some(ManaOutputRestriction::Fixed(
            ManaRestriction::InstantOrSorceryOrForetell,
        ));
    }
    pred.is_non_empty()
        .then_some(ManaOutputRestriction::Fixed(ManaRestriction::Predicate(
            pred,
        )))
}

fn is_plain_spell_filter_shell(flt: &v2::ObjectFilter) -> bool {
    flt.forbidden_types.is_empty()
        && flt.required_supertypes.is_empty()
        && flt.forbidden_supertypes.is_empty()
        && flt.subtypes.is_empty()
        && flt.forbidden_subtypes.is_empty()
        && flt.any_colors.is_empty()
        && flt.forbidden_colors.is_empty()
        && flt.color_arity.is_none()
        && flt.controller.is_none()
        && flt.owner.is_none()
        && flt.zones.is_empty()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.predicates.is_empty()
        && !flt.any_permanent
        && !flt.is_ability
}

fn extract_min_mv_or_x_spell_restriction(
    a: &v2::ManaSpendPurpose,
    b: &v2::ManaSpendPurpose,
) -> Option<ManaRestriction> {
    let mv_branch = |p: &v2::ManaSpendPurpose| -> Option<(bool, u8)> {
        let v2::ManaSpendPurpose::CastSpells(Some(flt)) = p else {
            return None;
        };
        if !is_plain_spell_filter_shell(flt) || !flt.flags.is_empty() || flt.stat_bounds.len() != 1
        {
            return None;
        }
        let types = flt.all_types.union(flt.any_types);
        let is_creature = if types.is_empty() {
            false
        } else if types == AstCardTypeMask::CREATURE {
            true
        } else {
            return None;
        };
        let sb = &flt.stat_bounds[0];
        if sb.stat != StatKind::ManaValue {
            return None;
        }
        let v2::ValueExpr::Const(n) = sb.value.as_ref() else {
            return None;
        };
        let min_mv = match sb.op {
            CompareOp::Ge if *n >= 0 => u8::try_from(*n).ok()?,
            CompareOp::Gt if *n >= 0 => u8::try_from(*n + 1).ok()?,
            _ => return None,
        };
        Some((is_creature, min_mv))
    };
    let x_branch = |p: &v2::ManaSpendPurpose| -> Option<bool> {
        match p {
            v2::ManaSpendPurpose::CostsContainingX => Some(false),
            v2::ManaSpendPurpose::CastSpells(Some(flt)) => {
                if !is_plain_spell_filter_shell(flt)
                    || !flt.stat_bounds.is_empty()
                    || flt.flags != v2::FilterFlags::HAS_X_IN_MANA_COST
                {
                    return None;
                }
                let types = flt.all_types.union(flt.any_types);
                if types.is_empty() {
                    Some(false)
                } else if types == AstCardTypeMask::CREATURE {
                    Some(true)
                } else {
                    None
                }
            }
            _ => None,
        }
    };
    let check_pair = |mv_p, x_p| -> Option<ManaRestriction> {
        let (mv_creature, min_mv) = mv_branch(mv_p)?;
        let x_creature = x_branch(x_p)?;
        if mv_creature != x_creature {
            return None;
        }
        if mv_creature {
            Some(ManaRestriction::CreatureSpellWithMinManaValueOrX(min_mv))
        } else {
            Some(ManaRestriction::SpellWithMinManaValueOrX(min_mv))
        }
    };
    check_pair(a, b).or_else(|| check_pair(b, a))
}

fn is_colored_spell_without_x_filter(flt: &v2::ObjectFilter) -> bool {
    if flt.color_arity != Some(ColorArity::Colored)
        || !flt.all_types.is_empty()
        || !flt.any_types.is_empty()
        || !flt.forbidden_types.is_empty()
        || !flt.required_supertypes.is_empty()
        || !flt.forbidden_supertypes.is_empty()
        || !flt.subtypes.is_empty()
        || !flt.forbidden_subtypes.is_empty()
        || !flt.any_colors.is_empty()
        || !flt.forbidden_colors.is_empty()
        || flt.controller.is_some()
        || flt.owner.is_some()
        || !flt.zones.is_empty()
        || flt.combat.is_some()
        || flt.tapped.is_some()
        || flt.token.is_some()
        || !flt.required_keywords.is_empty()
        || !flt.forbidden_keywords.is_empty()
        || !flt.stat_bounds.is_empty()
        || !flt.flags.is_empty()
        || flt.any_permanent
        || flt.is_ability
    {
        return false;
    }
    let [v2::FilterPredicate::Exclude(subj)] = flt.predicates.as_slice() else {
        return false;
    };
    let (v2::SubjectRef::Group(excl) | v2::SubjectRef::All(excl) | v2::SubjectRef::Each(excl)) =
        subj.as_ref()
    else {
        return false;
    };
    is_plain_spell_filter_shell(excl)
        && excl.all_types.is_empty()
        && excl.any_types.is_empty()
        && excl.stat_bounds.is_empty()
        && excl.flags == v2::FilterFlags::HAS_X_IN_MANA_COST
}

fn lower_condition_restriction(
    cond: &v2::ConditionExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineActivationRestriction> {
    match cond {
        v2::ConditionExpr::InZone {
            subject,
            zone:
                v2::ZoneRef {
                    zone: v2::ZoneKind::Stack,
                    ..
                },
        } if matches!(subject.as_ref(), v2::SubjectRef::SelfObject) => {
            Ok(EngineActivationRestriction::OnlyFromStack)
        }
        v2::ConditionExpr::InZone {
            subject,
            zone:
                v2::ZoneRef {
                    zone: v2::ZoneKind::Exile,
                    ..
                },
        } if matches!(subject.as_ref(), v2::SubjectRef::SelfObject) => {
            Ok(EngineActivationRestriction::OnlyFromExile)
        }
        v2::ConditionExpr::InZone {
            subject,
            zone:
                v2::ZoneRef {
                    zone: v2::ZoneKind::Hand,
                    ..
                },
        } if matches!(subject.as_ref(), v2::SubjectRef::SelfObject) => {
            Ok(EngineActivationRestriction::OnlyFromHand)
        }
        v2::ConditionExpr::SubjectMatches { subject, filter }
            if matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                && matches!(
                    filter.zones.as_slice(),
                    [v2::ZoneRef {
                        zone: v2::ZoneKind::Exile | v2::ZoneKind::Hand,
                        ..
                    }]
                )
                && filter.all_types.is_empty()
                && filter.any_types.is_empty()
                && filter.forbidden_types.is_empty()
                && filter.required_supertypes.is_empty()
                && filter.forbidden_supertypes.is_empty()
                && filter.subtypes.is_empty()
                && filter.forbidden_subtypes.is_empty()
                && filter.any_colors.is_empty()
                && filter.forbidden_colors.is_empty()
                && filter.color_arity.is_none()
                && filter.controller.is_none()
                && filter.owner.is_none()
                && filter.combat.is_none()
                && filter.tapped.is_none()
                && filter.token.is_none()
                && filter.required_keywords.is_empty()
                && filter.forbidden_keywords.is_empty()
                && filter.stat_bounds.is_empty()
                && filter.flags.is_empty()
                && filter.predicates.is_empty() =>
        {
            if filter.zones[0].zone == v2::ZoneKind::Hand {
                Ok(EngineActivationRestriction::OnlyFromHand)
            } else {
                Ok(EngineActivationRestriction::OnlyFromExile)
            }
        }
        v2::ConditionExpr::SubjectState {
            subject,
            state: v2::ObjectStateKind::Tapped,
        } if matches!(subject.as_ref(), v2::SubjectRef::SelfObject) => {
            Ok(EngineActivationRestriction::condition(
                spellwake_engine::toolbox::ConditionExpr::source_is_tapped(),
            ))
        }
        v2::ConditionExpr::SubjectState {
            subject,
            state: v2::ObjectStateKind::Untapped,
        } if matches!(subject.as_ref(), v2::SubjectRef::SelfObject) => {
            Ok(EngineActivationRestriction::condition(
                spellwake_engine::toolbox::ConditionExpr::source_is_untapped(),
            ))
        }
        v2::ConditionExpr::Flag(v2::ConditionFlag::HasCitysBlessing) => {
            Ok(EngineActivationRestriction::condition(
                spellwake_engine::toolbox::ConditionExpr::has_city_blessing(),
            ))
        }
        v2::ConditionExpr::Flag(v2::ConditionFlag::HasEnduringStory) => {
            Ok(EngineActivationRestriction::condition(
                spellwake_engine::toolbox::ConditionExpr::has_enduring_story(),
            ))
        }
        v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn) => {
            Ok(EngineActivationRestriction::DuringYourTurn)
        }
        v2::ConditionExpr::Not(inner)
            if matches!(
                inner.as_ref(),
                v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)
            ) =>
        {
            Ok(EngineActivationRestriction::condition(
                spellwake_engine::toolbox::ConditionExpr::opponents_turn(),
            ))
        }
        v2::ConditionExpr::Controls {
            player: v2::PlayerRef::You,
            filter,
            min_count,
        } if *min_count > 0 && *min_count <= u16::from(u8::MAX) => {
            if let Ok(obj_filter) = lower_object_filter(filter, ctx) {
                Ok(EngineActivationRestriction::condition(
                    spellwake_engine::toolbox::ConditionExpr::controls_matching(
                        obj_filter, *min_count,
                    ),
                ))
            } else {
                let cond_expr = super::condition::lower_condition_expr(cond, ctx)?;
                if !cond_expr.is_world_evaluable() {
                    return Err(LoweringError::Unsupported(
                        "v2:restriction:nonworld-condition",
                    ));
                }
                Ok(EngineActivationRestriction::condition(cond_expr))
            }
        }
        v2::ConditionExpr::SubjectMatches { subject, filter }
            if matches!(subject.as_ref(), v2::SubjectRef::SelfObject) =>
        {
            let obj_filter = lower_object_filter(filter, ctx)?;
            let cond_restriction = EngineActivationRestriction::condition(
                spellwake_engine::toolbox::ConditionExpr::source_matches(obj_filter),
            );
            if filter.flags.contains(v2::FilterFlags::SUSPENDED) {
                Ok(EngineActivationRestriction::All(vec![
                    EngineActivationRestriction::OnlyFromExile,
                    cond_restriction,
                ]))
            } else {
                Ok(cond_restriction)
            }
        }
        other => {
            let cond_expr = super::condition::lower_condition_expr(other, ctx)?;
            if !cond_expr.is_world_evaluable() {
                return Err(LoweringError::Unsupported(
                    "v2:restriction:nonworld-condition",
                ));
            }
            Ok(EngineActivationRestriction::condition(cond_expr))
        }
    }
}

fn lower_single_mana_symbol(sym: &v2::ManaSymbol) -> LowerResult<ManaType> {
    match sym {
        v2::ManaSymbol::White => Ok(ManaType::White),
        v2::ManaSymbol::Blue => Ok(ManaType::Blue),
        v2::ManaSymbol::Black => Ok(ManaType::Black),
        v2::ManaSymbol::Red => Ok(ManaType::Red),
        v2::ManaSymbol::Green => Ok(ManaType::Green),
        v2::ManaSymbol::Colorless => Ok(ManaType::Colourless),
        _ => Err(LoweringError::Unsupported("v2:mana:bad-hybrid-symbol")),
    }
}

fn lower_hybrid_pair(
    a: &v2::ManaSymbol,
    b: &v2::ManaSymbol,
) -> LowerResult<(ManaType, HybridAlternative)> {
    match (a, b) {
        (v2::ManaSymbol::Generic(2), second) => {
            let first = lower_single_mana_symbol(second)?;
            if first == ManaType::Colourless {
                return Err(LoweringError::Unsupported("v2:mana:bad-twobrid"));
            }
            Ok((first, HybridAlternative::TwoGeneric))
        }
        (first_sym, v2::ManaSymbol::Generic(2)) => {
            let first = lower_single_mana_symbol(first_sym)?;
            if first == ManaType::Colourless {
                return Err(LoweringError::Unsupported("v2:mana:bad-twobrid"));
            }
            Ok((first, HybridAlternative::TwoGeneric))
        }
        (v2::ManaSymbol::Colorless, second) => {
            let first = lower_single_mana_symbol(second)?;
            Ok((first, HybridAlternative::Mana(ManaType::Colourless)))
        }
        (first_sym, second_sym) => {
            let first = lower_single_mana_symbol(first_sym)?;
            let second = lower_single_mana_symbol(second_sym)?;
            Ok((first, HybridAlternative::Mana(second)))
        }
    }
}

fn add_mana(cost: &mut ManaCost, mt: ManaType, qty: i64) {
    let entry = cost.required.entry(mt).or_insert_with(|| 0.into());
    *entry = entry.plus(&qty.into());
}

pub(crate) fn merge_mana_cost(dst: &mut ManaCost, src: &ManaCost) {
    dst.generic = dst.generic.plus(&src.generic);
    for (&mt, amt) in &src.required {
        let entry = dst.required.entry(mt).or_insert_with(|| 0.into());
        *entry = entry.plus(amt);
    }
}

fn value_to_nonzero_u8(val: &v2::ValueExpr, err_code: &'static str) -> LowerResult<NonZeroU8> {
    match val {
        v2::ValueExpr::Const(n) if *n > 0 && *n <= i32::from(u8::MAX) => {
            NonZeroU8::new(*n as u8).ok_or(LoweringError::Unsupported(err_code))
        }
        _ => Err(LoweringError::Unsupported(err_code)),
    }
}

fn value_to_opt_nonzero_u8(
    val: &v2::ValueExpr,
    err_code: &'static str,
) -> LowerResult<Option<NonZeroU8>> {
    match val {
        v2::ValueExpr::Const(n) if *n > 0 && *n <= i32::from(u8::MAX) => {
            let nz = NonZeroU8::new(*n as u8).ok_or(LoweringError::Unsupported(err_code))?;
            Ok(Some(nz))
        }
        v2::ValueExpr::Var(v2::VarName::X) => Ok(None),
        _ => Err(LoweringError::Unsupported(err_code)),
    }
}

fn lower_cost_exile_zone(
    from: &[v2::ZoneRef],
    filter: &v2::ObjectFilter,
) -> LowerResult<CostExileZone> {
    let zone_ref = from.first().or_else(|| filter.zones.first());
    match zone_ref {
        None => Ok(CostExileZone::Battlefield),
        Some(zr) => match zr.zone {
            v2::ZoneKind::Battlefield => Ok(CostExileZone::Battlefield),
            v2::ZoneKind::Graveyard => Ok(CostExileZone::Graveyard),
            v2::ZoneKind::Hand => Ok(CostExileZone::Hand),
            v2::ZoneKind::OutsideTheGame => Ok(CostExileZone::OutsideTheGame),
            _ => Err(LoweringError::Unsupported("v2:cost:exile-unsupported-zone")),
        },
    }
}

pub(crate) fn is_battlefield_only_source_cost(cost: &ExtraActivationCost) -> bool {
    match cost {
        ExtraActivationCost::TapSource
        | ExtraActivationCost::SourceAction(
            SourceActivationCost::Untap
            | SourceActivationCost::ReturnToHand
            | SourceActivationCost::Discard
            | SourceActivationCost::Exert,
        )
        | ExtraActivationCost::SacrificeSource
        | ExtraActivationCost::SourceCounter { .. }
        | ExtraActivationCost::ExileSource { .. }
        | ExtraActivationCost::RevealSource(_)
        | ExtraActivationCost::Unattach { self_source: true } => true,
        ExtraActivationCost::Either(a, b) => {
            is_battlefield_only_source_cost(a) || is_battlefield_only_source_cost(b)
        }
        _ => false,
    }
}

fn is_plain_creature_filter(f: &v2::ObjectFilter) -> bool {
    let types = f.all_types.union(f.any_types);
    types == AstCardTypeMask::CREATURE
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && matches!(f.controller, None | Some(ControllerRelation::You))
        && f.owner.is_none()
        && f.zones.is_empty()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && f.predicates.is_empty()
}

fn is_plain_controlled_creature_filter(f: &v2::ObjectFilter) -> bool {
    is_plain_creature_filter(f) && f.controller == Some(ControllerRelation::You)
}

fn plain_single_card_type_filter(
    f: &v2::ObjectFilter,
) -> Option<spellwake_engine::program::CardType> {
    if !f.forbidden_types.is_empty()
        || !f.required_supertypes.is_empty()
        || !f.forbidden_supertypes.is_empty()
        || !f.subtypes.is_empty()
        || !f.forbidden_subtypes.is_empty()
        || !f.any_colors.is_empty()
        || !f.forbidden_colors.is_empty()
        || f.color_arity.is_some()
        || !matches!(f.controller, None | Some(ControllerRelation::You))
        || f.owner.is_some()
        || !f.zones.is_empty()
        || f.combat.is_some()
        || f.tapped.is_some()
        || f.token.is_some()
        || !f.required_keywords.is_empty()
        || !f.forbidden_keywords.is_empty()
        || !f.stat_bounds.is_empty()
        || !f.flags.is_empty()
        || !f.predicates.is_empty()
    {
        return None;
    }
    let types = f.all_types.union(f.any_types);
    if types == AstCardTypeMask::LAND {
        Some(spellwake_engine::program::CardType::Land)
    } else if types == AstCardTypeMask::ARTIFACT {
        Some(spellwake_engine::program::CardType::Artifact)
    } else if types == AstCardTypeMask::ENCHANTMENT {
        Some(spellwake_engine::program::CardType::Enchantment)
    } else if types == AstCardTypeMask::PLANESWALKER {
        Some(spellwake_engine::program::CardType::Planeswalker)
    } else if types == AstCardTypeMask::BATTLE {
        Some(spellwake_engine::program::CardType::Battle)
    } else {
        None
    }
}

fn is_plain_opponents_land_filter(f: &v2::ObjectFilter) -> bool {
    let types = f.all_types.union(f.any_types);
    types == AstCardTypeMask::LAND
        && !f.any_permanent
        && !f.any_card
        && !f.any_spell
        && !f.is_ability
        && matches!(
            f.controller,
            Some(ControllerRelation::Opponent | ControllerRelation::Opponents)
        )
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.owner.is_none()
        && f.zones.is_empty()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && f.predicates.is_empty()
}

fn is_plain_controlled_artifact_filter(f: &v2::ObjectFilter) -> bool {
    let types = f.all_types.union(f.any_types);
    types == AstCardTypeMask::ARTIFACT
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.controller == Some(ControllerRelation::You)
        && f.owner.is_none()
        && f.zones.is_empty()
        && f.combat.is_none()
        && matches!(f.tapped, None | Some(false))
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && f.predicates.is_empty()
}

pub(crate) type ModalChoiceSlice<'a> = (
    &'a [v2::Effect],
    v2::ChoiceCount,
    &'a [v2::ModalMode],
    &'a [v2::Effect],
);

pub(crate) fn extract_modal_choice(effects: &[v2::Effect]) -> Option<ModalChoiceSlice<'_>> {
    for (idx, eff) in effects.iter().enumerate() {
        match eff {
            v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::Modal { count, modes },
            } => {
                return Some((
                    &effects[..idx],
                    *count,
                    modes.as_slice(),
                    &effects[idx + 1..],
                ));
            }
            v2::Effect::Optional {
                actor: v2::PlayerRef::You,
                body,
            } => {
                if let [
                    v2::Effect::PromptChoice {
                        chooser: v2::PlayerRef::You,
                        kind: v2::ChoiceKind::Modal { count, modes },
                    },
                ] = body.as_slice()
                {
                    let effective = match *count {
                        v2::ChoiceCount::Exact(1) => v2::ChoiceCount::UpTo(1),
                        v2::ChoiceCount::UpTo(n) => v2::ChoiceCount::UpTo(n),
                        v2::ChoiceCount::AnyNumber => v2::ChoiceCount::AnyNumber,
                        _ => continue,
                    };
                    return Some((
                        &effects[..idx],
                        effective,
                        modes.as_slice(),
                        &effects[idx + 1..],
                    ));
                }
            }
            _ => {}
        }
    }
    None
}

#[allow(dead_code)]
pub(crate) fn lower_choice_count(count: v2::ChoiceCount, mode_len: usize) -> LowerResult<(u8, u8)> {
    let cap = u8::try_from(mode_len)
        .map_err(|_| LoweringError::Unsupported("v2:modal:too-many-modes"))?;
    match count {
        v2::ChoiceCount::Exact(n) if n > 0 && n <= cap => Ok((n, n)),
        v2::ChoiceCount::UpTo(n) if n > 0 => Ok((0, n.min(cap))),
        v2::ChoiceCount::OneOrBoth => Ok((1, 2u8.min(cap))),
        v2::ChoiceCount::OneOrMore => Ok((1, cap)),
        v2::ChoiceCount::AnyNumber => Ok((0, cap)),
        v2::ChoiceCount::VariableX
        | v2::ChoiceCount::Exact(_)
        | v2::ChoiceCount::UpTo(_)
        | v2::ChoiceCount::UniqueOne
        | v2::ChoiceCount::UniqueOnePerTurn
        | v2::ChoiceCount::UniqueOneNotChosen
        | v2::ChoiceCount::Repeatable(_)
        | v2::ChoiceCount::RepeatableUpTo(_)
        | v2::ChoiceCount::RepeatableX
        | v2::ChoiceCount::RepeatableUpToX
        | v2::ChoiceCount::OneOrBothWithCommander
        | v2::ChoiceCount::RandomOne
        | v2::ChoiceCount::Random(_)
        | v2::ChoiceCount::UpToX
        | v2::ChoiceCount::UpToThatMany
        | v2::ChoiceCount::EachModeDifferentPlayer { .. } => Err(LoweringError::Unsupported(
            "v2:modal:unsupported-choice-count",
        )),
    }
}

/// Full modal selection specification lowered from [`v2::ChoiceCount`] for [`SpellModes`].
pub(crate) struct ModalChoiceSpec {
    pub min: u8,
    pub max: u8,
    pub allow_repeat: bool,
    pub uniqueness: ModalUniqueness,
    pub conditional_maximum: Option<(Box<ResolutionCondition>, u8)>,
    pub dynamic_count: Option<Box<DynamicModalCount>>,
    pub kicked_count: Option<(u8, u8)>,
}

/// Lower a [`v2::ChoiceCount`] into a full [`ModalChoiceSpec`] supporting repeat, uniqueness,
/// commander conditional maximums, and dynamic mode counts.
pub(crate) fn lower_modal_choice_spec(
    count: v2::ChoiceCount,
    mode_len: usize,
) -> LowerResult<ModalChoiceSpec> {
    let cap = u8::try_from(mode_len)
        .map_err(|_| LoweringError::Unsupported("v2:modal:too-many-modes"))?;
    match count {
        v2::ChoiceCount::Exact(n) if n > 0 && n <= cap => Ok(ModalChoiceSpec {
            min: n,
            max: n,
            allow_repeat: false,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            dynamic_count: None,
            kicked_count: None,
        }),
        v2::ChoiceCount::UpTo(n) if n > 0 => Ok(ModalChoiceSpec {
            min: 0,
            max: n.min(cap),
            allow_repeat: false,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            dynamic_count: None,
            kicked_count: None,
        }),
        v2::ChoiceCount::OneOrBoth => Ok(ModalChoiceSpec {
            min: 1,
            max: 2u8.min(cap),
            allow_repeat: false,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            dynamic_count: None,
            kicked_count: None,
        }),
        v2::ChoiceCount::OneOrMore => Ok(ModalChoiceSpec {
            min: 1,
            max: cap,
            allow_repeat: false,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            dynamic_count: None,
            kicked_count: None,
        }),
        v2::ChoiceCount::AnyNumber => Ok(ModalChoiceSpec {
            min: 0,
            max: cap,
            allow_repeat: false,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            dynamic_count: None,
            kicked_count: None,
        }),
        v2::ChoiceCount::Repeatable(n) if n > 0 => Ok(ModalChoiceSpec {
            min: n,
            max: n,
            allow_repeat: true,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            dynamic_count: None,
            kicked_count: None,
        }),
        v2::ChoiceCount::RepeatableUpTo(n) if n > 0 => Ok(ModalChoiceSpec {
            min: 0,
            max: n,
            allow_repeat: true,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            dynamic_count: None,
            kicked_count: None,
        }),
        v2::ChoiceCount::UniqueOne | v2::ChoiceCount::UniqueOneNotChosen => Ok(ModalChoiceSpec {
            min: 1,
            max: 1,
            allow_repeat: false,
            uniqueness: ModalUniqueness::OncePerGame,
            conditional_maximum: None,
            dynamic_count: None,
            kicked_count: None,
        }),
        v2::ChoiceCount::UniqueOnePerTurn => Ok(ModalChoiceSpec {
            min: 1,
            max: 1,
            allow_repeat: false,
            uniqueness: ModalUniqueness::OncePerTurn,
            conditional_maximum: None,
            dynamic_count: None,
            kicked_count: None,
        }),
        v2::ChoiceCount::OneOrBothWithCommander => {
            let mut cmd_clause = ObjectClause::any();
            cmd_clause.controller = ControllerFilter::You;
            cmd_clause.flags = ObjectFilterFlags::COMMANDER_ONLY;
            let cond = ResolutionCondition {
                left: EngineValueExpr::Count {
                    zone: ValueZone::Battlefield,
                    filter: Box::new(ObjectFilter::Clause(cmd_clause)),
                    controller_scope: None,
                },
                comparison: Comparison::GreaterOrEqual,
                right: EngineValueExpr::literal(1),
            };
            Ok(ModalChoiceSpec {
                min: 1,
                max: 1,
                allow_repeat: false,
                uniqueness: ModalUniqueness::None,
                conditional_maximum: Some((Box::new(cond), 2u8.min(cap))),
                dynamic_count: None,
                kicked_count: None,
            })
        }
        v2::ChoiceCount::VariableX => Ok(ModalChoiceSpec {
            min: 0,
            max: cap,
            allow_repeat: false,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            kicked_count: None,
            dynamic_count: Some(Box::new(DynamicModalCount::ExactExpr(
                EngineValueExpr::EventValue(EventValueKind::ChosenX),
            ))),
        }),
        v2::ChoiceCount::UpToX => Ok(ModalChoiceSpec {
            min: 0,
            max: cap,
            allow_repeat: false,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            kicked_count: None,
            dynamic_count: Some(Box::new(DynamicModalCount::UpToExpr(
                EngineValueExpr::EventValue(EventValueKind::ChosenX),
            ))),
        }),
        v2::ChoiceCount::RepeatableX => Ok(ModalChoiceSpec {
            min: 0,
            max: cap,
            allow_repeat: true,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            kicked_count: None,
            dynamic_count: Some(Box::new(DynamicModalCount::ExactExpr(
                EngineValueExpr::EventValue(EventValueKind::ChosenX),
            ))),
        }),
        v2::ChoiceCount::RepeatableUpToX => Ok(ModalChoiceSpec {
            min: 0,
            max: cap,
            allow_repeat: true,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            kicked_count: None,
            dynamic_count: Some(Box::new(DynamicModalCount::UpToExpr(
                EngineValueExpr::EventValue(EventValueKind::ChosenX),
            ))),
        }),
        v2::ChoiceCount::RandomOne => Ok(ModalChoiceSpec {
            min: 1,
            max: 1,
            allow_repeat: false,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            kicked_count: None,
            dynamic_count: Some(Box::new(DynamicModalCount::Random(1))),
        }),
        v2::ChoiceCount::Random(n) if n > 0 && n <= cap => Ok(ModalChoiceSpec {
            min: n,
            max: n,
            allow_repeat: false,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            kicked_count: None,
            dynamic_count: Some(Box::new(DynamicModalCount::Random(n))),
        }),
        v2::ChoiceCount::UpToThatMany => Ok(ModalChoiceSpec {
            min: 0,
            max: cap,
            allow_repeat: false,
            uniqueness: ModalUniqueness::None,
            conditional_maximum: None,
            kicked_count: None,
            dynamic_count: Some(Box::new(DynamicModalCount::UpToExpr(
                EngineValueExpr::EventValue(EventValueKind::LastActionCount),
            ))),
        }),
        v2::ChoiceCount::EachModeDifferentPlayer { min, max, up_to } => {
            let eff_max = max.unwrap_or(cap).min(cap);
            let eff_min = if up_to { 0 } else { min };
            if eff_max == 0 || eff_min > eff_max {
                return Err(LoweringError::Unsupported(
                    "v2:modal:unsupported-choice-count",
                ));
            }
            Ok(ModalChoiceSpec {
                min: eff_min,
                max: eff_max,
                allow_repeat: false,
                uniqueness: ModalUniqueness::None,
                conditional_maximum: None,
                kicked_count: None,
                dynamic_count: Some(Box::new(DynamicModalCount::EachModeDifferentPlayer)),
            })
        }
        v2::ChoiceCount::Exact(_)
        | v2::ChoiceCount::UpTo(_)
        | v2::ChoiceCount::Repeatable(_)
        | v2::ChoiceCount::RepeatableUpTo(_)
        | v2::ChoiceCount::Random(_) => Err(LoweringError::Unsupported(
            "v2:modal:unsupported-choice-count",
        )),
    }
}

/// Extracted top-level modal choice together with an optional world-conditional alternate count
/// (e.g. "Choose one. If <cond>, [you may] choose one or more / both instead.").
pub(crate) struct ConditionalModalChoice<'a> {
    pub prefix: &'a [v2::Effect],
    pub base_count: v2::ChoiceCount,
    pub modes: &'a [v2::ModalMode],
    pub suffix: &'a [v2::Effect],
    pub conditional_alt: Option<(&'a v2::ConditionExpr, v2::ChoiceCount, bool)>,
}

fn extract_modal_choice_eff(eff: &v2::Effect) -> Option<(v2::ChoiceCount, &[v2::ModalMode], bool)> {
    match eff {
        v2::Effect::PromptChoice {
            chooser: v2::PlayerRef::You,
            kind: v2::ChoiceKind::Modal { count, modes },
        } => Some((*count, modes.as_slice(), false)),
        v2::Effect::Optional {
            actor: v2::PlayerRef::You,
            body,
        } => {
            if let [
                v2::Effect::PromptChoice {
                    chooser: v2::PlayerRef::You,
                    kind: v2::ChoiceKind::Modal { count, modes },
                },
            ] = body.as_slice()
            {
                Some((*count, modes.as_slice(), true))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn extract_replace_modal_count(body: &[v2::Effect]) -> Option<(v2::ChoiceCount, bool)> {
    match body {
        [v2::Effect::ReplacePrevious(inner)] => {
            let [eff] = inner.as_slice() else {
                return None;
            };
            let (count, modes, opt) = extract_modal_choice_eff(eff)?;
            modes.is_empty().then_some((count, opt))
        }
        [
            v2::Effect::Optional {
                actor: v2::PlayerRef::You,
                body: opt_body,
            },
        ] => {
            let [v2::Effect::ReplacePrevious(inner)] = opt_body.as_slice() else {
                return None;
            };
            let [eff] = inner.as_slice() else {
                return None;
            };
            let (count, modes, _) = extract_modal_choice_eff(eff)?;
            modes.is_empty().then_some((count, true))
        }
        _ => None,
    }
}

/// Extract a top-level modal choice, including world-conditional maximum overrides emitted either
/// as `[PromptChoice(Modal), BranchCondition { then: [ReplacePrevious(Modal)], else: [] }]` or
/// `BranchCondition { then: [PromptChoice(Modal)], else: [PromptChoice(Modal)] }`.
pub(crate) fn extract_conditional_modal_choice(
    effects: &[v2::Effect],
) -> Option<ConditionalModalChoice<'_>> {
    for (idx, eff) in effects.iter().enumerate() {
        if let v2::Effect::PromptChoice {
            chooser: v2::PlayerRef::You,
            kind:
                v2::ChoiceKind::ModalConditionalUpgrade {
                    base,
                    upgraded,
                    alt_chooser,
                    alt_optional,
                    condition,
                    modes,
                },
        } = eff
            && alt_chooser.is_none_or(|p| p == v2::PlayerRef::You)
            && !modes.is_empty()
        {
            return Some(ConditionalModalChoice {
                prefix: &effects[..idx],
                base_count: v2::ChoiceCount::Exact(*base),
                modes: modes.as_slice(),
                suffix: &effects[idx + 1..],
                conditional_alt: Some((
                    condition.as_ref(),
                    v2::ChoiceCount::Exact(*upgraded),
                    *alt_optional,
                )),
            });
        }
        if let v2::Effect::PromptChoice {
            chooser: v2::PlayerRef::You,
            kind: v2::ChoiceKind::Modal { count, modes },
        } = eff
            && !modes.is_empty()
            && let Some(v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            }) = effects.get(idx + 1)
            && else_body.is_empty()
            && let Some((alt_count, alt_opt)) = extract_replace_modal_count(then_body)
        {
            return Some(ConditionalModalChoice {
                prefix: &effects[..idx],
                base_count: *count,
                modes: modes.as_slice(),
                suffix: &effects[idx + 2..],
                conditional_alt: Some((condition, alt_count, alt_opt)),
            });
        }
        if let v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } = eff
            && let [then_eff] = then_body.as_slice()
            && let [else_eff] = else_body.as_slice()
            && let Some((alt_count, then_modes, alt_opt)) = extract_modal_choice_eff(then_eff)
            && let Some((base_count, else_modes, base_opt)) = extract_modal_choice_eff(else_eff)
            && !base_opt
            && !else_modes.is_empty()
            && then_modes == else_modes
        {
            return Some(ConditionalModalChoice {
                prefix: &effects[..idx],
                base_count,
                modes: else_modes,
                suffix: &effects[idx + 1..],
                conditional_alt: Some((condition, alt_count, alt_opt)),
            });
        }
    }
    extract_modal_choice(effects).map(|(prefix, base_count, modes, suffix)| {
        ConditionalModalChoice {
            prefix,
            base_count,
            modes,
            suffix,
            conditional_alt: None,
        }
    })
}

/// Lower a base [`v2::ChoiceCount`] plus an optional world-conditional maximum override into a
/// [`ModalChoiceSpec`]. Fails closed when the condition is not world-evaluable or when the
/// alternate count cannot be represented cleanly by `SpellModes.conditional_maximum`.
pub(crate) fn lower_conditional_modal_choice_spec(
    base_count: v2::ChoiceCount,
    conditional_alt: Option<(&v2::ConditionExpr, v2::ChoiceCount, bool)>,
    mode_len: usize,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ModalChoiceSpec> {
    let mut spec = lower_modal_choice_spec(base_count, mode_len)?;
    if let Some((cond, alt_count, alt_optional)) = conditional_alt {
        let alt_spec = lower_modal_choice_spec(alt_count, mode_len)?;
        if spec.conditional_maximum.is_some()
            || alt_spec.conditional_maximum.is_some()
            || alt_spec.allow_repeat != spec.allow_repeat
            || alt_spec.uniqueness != spec.uniqueness
            || (!spec.allow_repeat && usize::from(alt_spec.max) > mode_len)
        {
            return Err(LoweringError::Unsupported(
                "v2:modal:conditional-count-mismatch",
            ));
        }
        let dyn_compatible_for_max = spec.dynamic_count == alt_spec.dynamic_count
            && spec
                .dynamic_count
                .as_deref()
                .is_none_or(|d| matches!(d, DynamicModalCount::EachModeDifferentPlayer));
        let min_compatible = if alt_optional {
            alt_spec.min >= spec.min && alt_spec.min <= spec.max.saturating_add(1)
        } else {
            alt_spec.min == spec.min
        };
        if matches!(cond, v2::ConditionExpr::Flag(v2::ConditionFlag::WasKicked))
            && spec.dynamic_count.is_none()
            && alt_spec.dynamic_count.is_none()
            && !alt_optional
        {
            spec.kicked_count = Some((alt_spec.min, alt_spec.max));
            return Ok(spec);
        }
        if dyn_compatible_for_max && alt_spec.max > spec.max && min_compatible {
            let rc = lower_resolution_condition(cond, ctx)?;
            if !rc.is_world_evaluable() {
                return Err(LoweringError::Unsupported("v2:modal:conditional-nonworld"));
            }
            spec.conditional_maximum = Some((Box::new(rc), alt_spec.max));
        } else if spec.dynamic_count.is_none()
            && alt_spec.dynamic_count.is_none()
            && !alt_optional
            && spec.min == spec.max
            && alt_spec.min == alt_spec.max
        {
            let rc = lower_resolution_condition(cond, ctx)?;
            if !rc.is_world_evaluable() {
                return Err(LoweringError::Unsupported("v2:modal:conditional-nonworld"));
            }
            spec.dynamic_count = Some(Box::new(DynamicModalCount::ExactExpr(
                EngineValueExpr::conditional(
                    rc.left,
                    rc.comparison,
                    rc.right,
                    EngineValueExpr::literal(i64::from(alt_spec.max)),
                    EngineValueExpr::literal(i64::from(spec.max)),
                ),
            )));
        } else if spec.dynamic_count.is_none()
            && alt_spec.dynamic_count.is_none()
            && spec.min == 0
            && alt_spec.min == 0
        {
            let rc = lower_resolution_condition(cond, ctx)?;
            if !rc.is_world_evaluable() {
                return Err(LoweringError::Unsupported("v2:modal:conditional-nonworld"));
            }
            spec.dynamic_count = Some(Box::new(DynamicModalCount::UpToExpr(
                EngineValueExpr::conditional(
                    rc.left,
                    rc.comparison,
                    rc.right,
                    EngineValueExpr::literal(i64::from(alt_spec.max)),
                    EngineValueExpr::literal(i64::from(spec.max)),
                ),
            )));
        } else if spec.dynamic_count.is_none() && alt_spec.dynamic_count.is_none() && !alt_optional
        {
            let rc = lower_resolution_condition(cond, ctx)?;
            if !rc.is_world_evaluable() {
                return Err(LoweringError::Unsupported("v2:modal:conditional-nonworld"));
            }
            spec.dynamic_count = Some(Box::new(DynamicModalCount::RangeExpr {
                min: EngineValueExpr::conditional(
                    rc.left.clone(),
                    rc.comparison,
                    rc.right.clone(),
                    EngineValueExpr::literal(i64::from(alt_spec.min)),
                    EngineValueExpr::literal(i64::from(spec.min)),
                ),
                max: EngineValueExpr::conditional(
                    rc.left,
                    rc.comparison,
                    rc.right,
                    EngineValueExpr::literal(i64::from(alt_spec.max)),
                    EngineValueExpr::literal(i64::from(spec.max)),
                ),
            }));
        } else {
            return Err(LoweringError::Unsupported(
                "v2:modal:conditional-count-mismatch",
            ));
        }
    }
    Ok(spec)
}

/// Ensure unused imports remain clean even when helper paths evolve.
#[allow(dead_code)]
fn _unused_engine_check() {
    let _ = (
        std::any::TypeId::of::<CardType>(),
        std::any::TypeId::of::<ControllerSelector>(),
        std::any::TypeId::of::<PermanentSelector>(),
        std::any::TypeId::of::<ObjectClause>(),
        std::any::TypeId::of::<ManaOutputModifier>(),
        std::any::TypeId::of::<ManaOutputRestriction>(),
        std::any::TypeId::of::<ProgramKind>(),
    );
}
