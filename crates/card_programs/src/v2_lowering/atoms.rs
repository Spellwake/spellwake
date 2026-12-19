//! Atomic `v2::ir` to `spellwake-engine` lowerers: mana, types, colors, supertypes,
//! counters, static keywords, durations, turn steps, comparisons, players, zones, and subjects.

use std::collections::{BTreeMap, BTreeSet};

use spellwake_contracts::RulesInteger;
use spellwake_engine::{
    characteristics::{
        Color, HexproofQuality, KeywordAbility, ProtectionFromQuality, ResolvedDuration,
        SubtypeProtection,
    },
    effects::{CounterKind as EngineCounterKind, CustomCounterKey},
    face_down::FaceDownKind,
    mana::{HybridAlternative, HybridSymbol, ManaCost, ManaType},
    program::{
        AffectedPlayers, BodyTarget, CardType, CardTypeMask as EngineCardTypeMask,
        ColorMask as EngineColorMask, Comparison, ControllerFilter, EffectManaYield,
        ImpulsePlayDuration, Instruction, ObjectFilter as EngineObjectFilter, ObjectFilterFlags,
        ObjectStatKind, ResolvingPlayer, SingleTargetKind, SourceZoneFilter, SourceZoneKind,
        StackTargetKind, Supertype, SupertypeMask as EngineSupertypeMask, TargetBound,
        TargetChooser, TargetRelationConstraint, TargetSlotRelation, TargetSlotSpec, TargetZone,
        ValueExpr as EngineValueExpr, ValueZone,
    },
    toolbox::{
        BindingId, ChoiceCategory, ConditionExpr as EngineConditionExpr, GraveyardSemantics,
        LibraryOrderPos, NameExtremumKind, ObjectQuery, PlayerSelector, PromptChoiceSpec,
        PromptDomain, QuerySlice, QueryZone, ZoneController, ZoneDest as EngineZoneDest,
        ZoneSelection,
    },
    turn::Step,
};
use spellwake_oracle_compiler::{ast, v2::ir as v2};

use crate::v2_lowering::{
    ctx::{BodyAcc, LowerCtx},
    error::{LowerResult, LoweringError},
    filter::{
        coalesce_disjunctive_clauses, extract_multi_target_constraints, lower_object_filter,
        lower_spell_filter, lower_target_chooser, scan_filter_player_target,
        split_among_prior_cards, split_of_chosen_player,
    },
    value::{lower_value_const, lower_value_expr, scan_value_expr_player_target},
};

/// Extract a single concrete [`ManaType`] from a [`v2::ManaSymbol`].
#[must_use]
pub(crate) fn lower_single_mana_type(symbol: &v2::ManaSymbol) -> Option<ManaType> {
    match symbol {
        v2::ManaSymbol::White => Some(ManaType::White),
        v2::ManaSymbol::Blue => Some(ManaType::Blue),
        v2::ManaSymbol::Black => Some(ManaType::Black),
        v2::ManaSymbol::Red => Some(ManaType::Red),
        v2::ManaSymbol::Green => Some(ManaType::Green),
        v2::ManaSymbol::Colorless => Some(ManaType::Colourless),
        v2::ManaSymbol::Snow
        | v2::ManaSymbol::Generic(_)
        | v2::ManaSymbol::VariableX
        | v2::ManaSymbol::Tap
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
        | v2::ManaSymbol::AnyPhyrexian
        | v2::ManaSymbol::Hybrid(_, _)
        | v2::ManaSymbol::Phyrexian(_) => None,
    }
}

/// Convert a single [`Color`] into its corresponding colored [`ManaType`].
#[must_use]
pub(crate) const fn color_to_mana_type(color: Color) -> ManaType {
    match color {
        Color::White => ManaType::White,
        Color::Blue => ManaType::Blue,
        Color::Black => ManaType::Black,
        Color::Red => ManaType::Red,
        Color::Green => ManaType::Green,
    }
}

/// Lower a [`v2::ManaCost`] into an engine [`ManaCost`], count of `{X}` symbols, and hybrid list.
///
/// Each hybrid or Phyrexian symbol contributes one unit of its primary mana type into
/// `cost.required` so that selecting [`spellwake_engine::mana::HybridSide::Second`] during
/// casting payment replaces that unit with the alternative side cleanly.
pub(crate) fn lower_mana_cost(
    cost: &v2::ManaCost,
) -> LowerResult<(ManaCost, u8, Vec<HybridSymbol>)> {
    let mut generic = RulesInteger::from(0);
    let mut required: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
    let mut x_count: u8 = 0;
    let mut hybrids: Vec<HybridSymbol> = Vec::new();

    for sym in &cost.symbols {
        match sym {
            v2::ManaSymbol::White => add_mana_unit(&mut required, ManaType::White, 1),
            v2::ManaSymbol::Blue => add_mana_unit(&mut required, ManaType::Blue, 1),
            v2::ManaSymbol::Black => add_mana_unit(&mut required, ManaType::Black, 1),
            v2::ManaSymbol::Red => add_mana_unit(&mut required, ManaType::Red, 1),
            v2::ManaSymbol::Green => add_mana_unit(&mut required, ManaType::Green, 1),
            v2::ManaSymbol::Colorless => add_mana_unit(&mut required, ManaType::Colourless, 1),
            v2::ManaSymbol::Generic(amount) => {
                generic = generic.plus(&RulesInteger::from(i64::from(*amount)));
            }
            v2::ManaSymbol::VariableX => {
                x_count = x_count
                    .checked_add(1)
                    .ok_or(LoweringError::Unsupported("v2:mana-cost:x-overflow"))?;
            }
            v2::ManaSymbol::Hybrid(lhs, rhs) => {
                if let (Some(first), Some(second)) =
                    (lower_single_mana_type(lhs), lower_single_mana_type(rhs))
                {
                    add_mana_unit(&mut required, first, 1);
                    hybrids.push(HybridSymbol {
                        first,
                        alternative: HybridAlternative::Mana(second),
                    });
                } else if let (Some(first), v2::ManaSymbol::Phyrexian(inner)) =
                    (lower_single_mana_type(lhs), rhs.as_ref())
                    && let Some(second) = lower_single_mana_type(inner)
                {
                    add_mana_unit(&mut required, first, 1);
                    hybrids.push(HybridSymbol {
                        first,
                        alternative: HybridAlternative::ManaOrTwoLife(second),
                    });
                } else if let (v2::ManaSymbol::Generic(2), Some(first)) =
                    (lhs.as_ref(), lower_single_mana_type(rhs))
                {
                    add_mana_unit(&mut required, first, 1);
                    hybrids.push(HybridSymbol {
                        first,
                        alternative: HybridAlternative::TwoGeneric,
                    });
                } else if let (Some(first), v2::ManaSymbol::Generic(2)) =
                    (lower_single_mana_type(lhs), rhs.as_ref())
                {
                    add_mana_unit(&mut required, first, 1);
                    hybrids.push(HybridSymbol {
                        first,
                        alternative: HybridAlternative::TwoGeneric,
                    });
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:mana-cost:unsupported-hybrid",
                    ));
                }
            }
            v2::ManaSymbol::Phyrexian(inner) => {
                if let v2::ManaSymbol::Hybrid(lhs, rhs) = inner.as_ref()
                    && let (Some(first), Some(second)) =
                        (lower_single_mana_type(lhs), lower_single_mana_type(rhs))
                {
                    add_mana_unit(&mut required, first, 1);
                    hybrids.push(HybridSymbol {
                        first,
                        alternative: HybridAlternative::ManaOrTwoLife(second),
                    });
                } else {
                    let first = lower_single_mana_type(inner).ok_or(LoweringError::Unsupported(
                        "v2:mana-cost:unsupported-phyrexian",
                    ))?;
                    add_mana_unit(&mut required, first, 1);
                    hybrids.push(HybridSymbol {
                        first,
                        alternative: HybridAlternative::TwoLife,
                    });
                }
            }
            v2::ManaSymbol::Snow => {
                return Err(LoweringError::Unsupported("v2:mana-cost:snow"));
            }
            v2::ManaSymbol::Tap => {
                return Err(LoweringError::Unsupported("v2:mana-cost:tap-symbol"));
            }
            v2::ManaSymbol::Untap => {
                return Err(LoweringError::Unsupported("v2:mana-cost:untap-symbol"));
            }
            v2::ManaSymbol::Energy => {
                return Err(LoweringError::Unsupported("v2:mana-cost:energy-symbol"));
            }
            v2::ManaSymbol::Ticket => {
                return Err(LoweringError::Unsupported("v2:mana-cost:ticket-symbol"));
            }
            v2::ManaSymbol::Pawprint => {
                return Err(LoweringError::Unsupported("v2:mana-cost:pawprint-symbol"));
            }
            v2::ManaSymbol::Chaos
            | v2::ManaSymbol::HalfGeneric
            | v2::ManaSymbol::HalfRed
            | v2::ManaSymbol::Infinity
            | v2::ManaSymbol::LandDrop
            | v2::ManaSymbol::MulticolorSource => {
                return Err(LoweringError::Unsupported("v2:mana-cost:chaos-symbol"));
            }
            v2::ManaSymbol::Acorn => {
                return Err(LoweringError::Unsupported("v2:mana-cost:acorn-symbol"));
            }
            v2::ManaSymbol::AnyPhyrexian => {
                return Err(LoweringError::Unsupported("v2:mana-cost:any-phyrexian"));
            }
        }
    }

    Ok((ManaCost { generic, required }, x_count, hybrids))
}

fn add_mana_unit(map: &mut BTreeMap<ManaType, RulesInteger>, mana_type: ManaType, count: i64) {
    let entry = map
        .entry(mana_type)
        .or_insert_with(|| RulesInteger::from(0));
    *entry = entry.plus(&RulesInteger::from(count));
}

/// Lower a concrete produced mana sequence (e.g. `{G}{G}` or `{C}{C}`) into a non-empty bundle map.
pub(crate) fn lower_mana_bundle(
    cost: &v2::ManaCost,
) -> LowerResult<BTreeMap<ManaType, RulesInteger>> {
    let mut bundle: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
    for sym in &cost.symbols {
        let mana_type = match sym {
            v2::ManaSymbol::White => ManaType::White,
            v2::ManaSymbol::Blue => ManaType::Blue,
            v2::ManaSymbol::Black => ManaType::Black,
            v2::ManaSymbol::Red => ManaType::Red,
            v2::ManaSymbol::Green => ManaType::Green,
            v2::ManaSymbol::Colorless => ManaType::Colourless,
            v2::ManaSymbol::Generic(_) => {
                return Err(LoweringError::Unsupported("v2:mana-bundle:generic"));
            }
            v2::ManaSymbol::VariableX => {
                return Err(LoweringError::Unsupported("v2:mana-bundle:variable-x"));
            }
            v2::ManaSymbol::Snow => {
                return Err(LoweringError::Unsupported("v2:mana-bundle:snow"));
            }
            v2::ManaSymbol::Hybrid(_, _) => {
                return Err(LoweringError::Unsupported("v2:mana-bundle:hybrid"));
            }
            v2::ManaSymbol::Phyrexian(_) | v2::ManaSymbol::AnyPhyrexian => {
                return Err(LoweringError::Unsupported("v2:mana-bundle:phyrexian"));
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
            | v2::ManaSymbol::Acorn => {
                return Err(LoweringError::Unsupported("v2:mana-bundle:non-mana-symbol"));
            }
        };
        add_mana_unit(&mut bundle, mana_type, 1);
    }
    if bundle.is_empty() {
        return Err(LoweringError::Unsupported("v2:mana-bundle:empty"));
    }
    Ok(bundle)
}

fn all_five_mana_colors() -> BTreeSet<ManaType> {
    BTreeSet::from([
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
    ])
}

fn single_type_bundle(
    bundle: &BTreeMap<ManaType, RulesInteger>,
) -> Option<(ManaType, RulesInteger)> {
    if bundle.len() == 1 {
        bundle.iter().next().map(|(k, v)| (*k, v.clone()))
    } else {
        None
    }
}

fn lower_bundle_choices(
    bundles: Vec<BTreeMap<ManaType, RulesInteger>>,
) -> LowerResult<EffectManaYield> {
    if bundles.is_empty() {
        return Err(LoweringError::Unsupported("v2:mana-spec:empty-choice"));
    }
    if bundles.len() == 1
        && let Some(only) = bundles.first().cloned()
    {
        return Ok(EffectManaYield::Fixed(only));
    }
    // Collapse uniform single-type choices (e.g. `{W}`, `{U}`, or `{R}{R}`, `{G}{G}`) to `Choice`.
    let mut uniform_amount: Option<RulesInteger> = None;
    let mut colors = BTreeSet::new();
    let mut all_uniform = true;
    for b in &bundles {
        if let Some((mt, amt)) = single_type_bundle(b) {
            if let Some(ref prev) = uniform_amount {
                if *prev != amt {
                    all_uniform = false;
                    break;
                }
            } else {
                uniform_amount = Some(amt);
            }
            colors.insert(mt);
        } else {
            all_uniform = false;
            break;
        }
    }
    if all_uniform && let Some(amt) = uniform_amount {
        return Ok(EffectManaYield::Choice {
            colors,
            amount: EngineValueExpr::literal(amt),
        });
    }
    Ok(EffectManaYield::ChoiceBundle { options: bundles })
}

fn collect_choice_bundles(
    spec: &v2::ManaSpec,
    out: &mut Vec<BTreeMap<ManaType, RulesInteger>>,
) -> LowerResult<()> {
    match spec {
        v2::ManaSpec::Exact(cost) => {
            if cost.symbols.len() == 1
                && let v2::ManaSymbol::Hybrid(a, b) = &cost.symbols[0]
                && let (Some(m1), Some(m2)) = (lower_single_mana_type(a), lower_single_mana_type(b))
            {
                out.push(BTreeMap::from([(m1, RulesInteger::from(1))]));
                out.push(BTreeMap::from([(m2, RulesInteger::from(1))]));
                return Ok(());
            }
            out.push(lower_mana_bundle(cost)?);
            Ok(())
        }
        v2::ManaSpec::Choice(costs) => {
            if costs.is_empty() {
                return Err(LoweringError::Unsupported("v2:mana-spec:empty-choice"));
            }
            for cost in costs {
                out.push(lower_mana_bundle(cost)?);
            }
            Ok(())
        }
        v2::ManaSpec::Either(lhs, rhs) => {
            collect_choice_bundles(lhs, out)?;
            collect_choice_bundles(rhs, out)?;
            Ok(())
        }
        v2::ManaSpec::AnyColor { .. }
        | v2::ManaSpec::ColorFromDomain { .. }
        | v2::ManaSpec::AnyCombination { .. }
        | v2::ManaSpec::DifferentColors(_)
        | v2::ManaSpec::ChosenColor(_)
        | v2::ManaSpec::ThatColor(_)
        | v2::ManaSpec::Scaled { .. }
        | v2::ManaSpec::EqualToObjectManaCost(_) => {
            Err(LoweringError::Unsupported("v2:mana-spec:non-bundle-choice"))
        }
        v2::ManaSpec::CircledColors
        | v2::ManaSpec::LastNotedMana { .. }
        | v2::ManaSpec::AnyCombinationOfSubjectColors { .. }
        | v2::ManaSpec::DistinctColorsEach { .. } => {
            Err(LoweringError::Unsupported("v2:stage4c:mana-spec"))
        }
    }
}

/// Lower a [`v2::ManaSpec`] into an [`EffectManaYield`].
pub(crate) fn lower_mana_spec(
    spec: &v2::ManaSpec,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EffectManaYield> {
    match spec {
        v2::ManaSpec::Exact(cost) => {
            if cost.symbols.len() == 1
                && let v2::ManaSymbol::Hybrid(a, b) = &cost.symbols[0]
                && let (Some(m1), Some(m2)) = (lower_single_mana_type(a), lower_single_mana_type(b))
            {
                return Ok(EffectManaYield::Choice {
                    colors: BTreeSet::from([m1, m2]),
                    amount: EngineValueExpr::literal(RulesInteger::from(1)),
                });
            }
            if cost.symbols.len() == 1 && matches!(cost.symbols[0], v2::ManaSymbol::Infinity) {
                return Ok(EffectManaYield::InfiniteColorless);
            }
            if !cost.symbols.is_empty()
                && cost
                    .symbols
                    .iter()
                    .all(|s| matches!(s, v2::ManaSymbol::HalfRed | v2::ManaSymbol::HalfGeneric))
            {
                let mut halves: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
                for sym in &cost.symbols {
                    let mt = match sym {
                        v2::ManaSymbol::HalfRed => ManaType::Red,
                        v2::ManaSymbol::HalfGeneric => ManaType::Colourless,
                        _ => unreachable!(),
                    };
                    add_mana_unit(&mut halves, mt, 1);
                }
                return Ok(EffectManaYield::HalfFixed(halves));
            }
            Ok(EffectManaYield::Fixed(lower_mana_bundle(cost)?))
        }
        v2::ManaSpec::Choice(costs) => {
            let mut bundles = Vec::with_capacity(costs.len());
            for cost in costs {
                bundles.push(lower_mana_bundle(cost)?);
            }
            lower_bundle_choices(bundles)
        }
        v2::ManaSpec::AnyColor {
            amount,
            single_color,
        } => {
            let lowered = lower_value_expr(amount, ctx)?;
            if *single_color || lower_value_const(amount) == Some(1) {
                Ok(EffectManaYield::Choice {
                    colors: all_five_mana_colors(),
                    amount: lowered,
                })
            } else {
                Ok(EffectManaYield::AnyCombination {
                    colors: all_five_mana_colors(),
                    amount: Box::new(lowered),
                    restriction: None,
                })
            }
        }
        v2::ManaSpec::ColorFromDomain { amount, domain } => {
            let lowered = lower_value_expr(amount, ctx)?;
            lower_mana_color_from_domain(domain, lowered, ctx)
        }
        v2::ManaSpec::AnyCombination { amount, choices } => {
            let mut types = Vec::with_capacity(choices.len());
            for cost in choices {
                let bundle = lower_mana_bundle(cost)?;
                if bundle.len() != 1 {
                    return Err(LoweringError::Unsupported("v2:mana-spec:any-combination"));
                }
                let Some((&mt, qty)) = bundle.iter().next() else {
                    return Err(LoweringError::Unsupported("v2:mana-spec:any-combination"));
                };
                if *qty != RulesInteger::from(1) {
                    return Err(LoweringError::Unsupported("v2:mana-spec:any-combination"));
                }
                if !types.contains(&mt) {
                    types.push(mt);
                }
            }
            if types.is_empty() {
                return Err(LoweringError::Unsupported("v2:mana-spec:any-combination"));
            }
            let lowered = lower_value_expr(amount, ctx)?;
            if types.len() == 1 {
                Ok(EffectManaYield::Counted {
                    kind: types[0],
                    amount: lowered,
                })
            } else if lower_value_const(amount) == Some(1) {
                Ok(EffectManaYield::Choice {
                    colors: types.into_iter().collect(),
                    amount: lowered,
                })
            } else if types.len() == 2 {
                Ok(EffectManaYield::Split {
                    first: types[0],
                    second: types[1],
                    amount: lowered,
                })
            } else {
                Ok(EffectManaYield::AnyCombination {
                    colors: types.into_iter().collect(),
                    amount: Box::new(lowered),
                    restriction: None,
                })
            }
        }
        v2::ManaSpec::DifferentColors(amount) => {
            let lowered = lower_value_expr(amount, ctx)?;
            Ok(EffectManaYield::DistinctColors { amount: lowered })
        }
        v2::ManaSpec::ChosenColor(amount) => {
            let lowered = lower_value_expr(amount, ctx)?;
            Ok(EffectManaYield::SourceChosenColor {
                amount: lowered,
                restriction: None,
            })
        }
        v2::ManaSpec::ThatColor(amount) if ctx.in_trigger => {
            let lowered = lower_value_expr(amount, ctx)?;
            Ok(EffectManaYield::TriggerProducedMana { amount: lowered })
        }
        v2::ManaSpec::ThatColor(amount) if ctx.bindings.last_chosen_color.is_some() => {
            let lowered = lower_value_expr(amount, ctx)?;
            Ok(EffectManaYield::SourceChosenColor {
                amount: lowered,
                restriction: None,
            })
        }
        v2::ManaSpec::ThatColor(_) => Err(LoweringError::Unsupported("v2:mana-spec:that-color")),
        v2::ManaSpec::Either(lhs, rhs) => {
            if let (
                v2::ManaSpec::Scaled {
                    base: b1,
                    scale: s1,
                },
                v2::ManaSpec::Scaled {
                    base: b2,
                    scale: s2,
                },
            ) = (lhs.as_ref(), rhs.as_ref())
                && s1 == s2
            {
                let mut bundles = Vec::new();
                if collect_choice_bundles(b1, &mut bundles).is_ok()
                    && collect_choice_bundles(b2, &mut bundles).is_ok()
                {
                    let scaled = lower_value_expr(s1, ctx)?;
                    return lower_scaled_bundles(bundles, scaled);
                }
            }
            let mut bundles = Vec::new();
            collect_choice_bundles(lhs, &mut bundles)?;
            collect_choice_bundles(rhs, &mut bundles)?;
            lower_bundle_choices(bundles)
        }
        v2::ManaSpec::Scaled { base, scale } => {
            let lowered_scale = lower_value_expr(scale, ctx)?;
            lower_mana_spec_scaled(base, lowered_scale, ctx)
        }
        v2::ManaSpec::EqualToObjectManaCost(subj) => match subj.as_ref() {
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::EnchantedPermanent
                | v2::AnaphoraRef::EnchantedCreature
                | v2::AnaphoraRef::EquippedCreature,
            ) => Ok(EffectManaYield::ObjectManaCost(Box::new(
                spellwake_engine::toolbox::ObjectQuery::AttachedHost,
            ))),
            v2::SubjectRef::SelfObject => Ok(EffectManaYield::ObjectManaCost(Box::new(
                spellwake_engine::toolbox::ObjectQuery::Source,
            ))),
            _ => Err(LoweringError::Unsupported(
                "v2:mana-spec:equal-to-object-mana-cost",
            )),
        },
        v2::ManaSpec::DistinctColorsEach {
            count_per_color,
            num_colors,
        } => {
            if *num_colors == 0 || *num_colors > 5 {
                return Err(LoweringError::Unsupported("v2:stage4c:mana-spec"));
            }
            let per_color = lower_value_expr(count_per_color, ctx)?;
            Ok(EffectManaYield::DistinctColorsEach {
                count_per_color: Box::new(per_color),
                num_colors: *num_colors,
                restriction: None,
            })
        }
        v2::ManaSpec::AnyCombinationOfSubjectColors { subject, amount } => {
            if !matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCard
                        | v2::AnaphoraRef::ThatObject
                        | v2::AnaphoraRef::ThatPermanent
                )
            ) {
                return Err(LoweringError::Unsupported("v2:stage4c:mana-spec"));
            }
            let amt = lower_value_expr(amount, ctx)?;
            Ok(EffectManaYield::AnyCombinationOfLastMovedColors {
                amount: Box::new(amt),
                restriction: None,
            })
        }
        v2::ManaSpec::LastNotedMana { include_amount } => Ok(EffectManaYield::LastNotedMana {
            include_amount: *include_amount,
            restriction: None,
        }),
        v2::ManaSpec::CircledColors => Ok(EffectManaYield::SourceCircledColors {
            amount: EngineValueExpr::literal(RulesInteger::from(1)),
        }),
    }
}

/// Lower a scaled [`v2::ManaSpec`] base with a pre-lowered [`EngineValueExpr`] multiplier
/// (used by [`lower_mana_spec`] and CR 608.2h delayed-trigger scalar snapshots).
pub(crate) fn lower_mana_spec_scaled(
    base: &v2::ManaSpec,
    lowered_scale: EngineValueExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EffectManaYield> {
    match base {
        v2::ManaSpec::Exact(_) | v2::ManaSpec::Choice(_) | v2::ManaSpec::Either(_, _) => {
            let mut bundles = Vec::new();
            collect_choice_bundles(base, &mut bundles)?;
            lower_scaled_bundles(bundles, lowered_scale)
        }
        v2::ManaSpec::AnyColor {
            amount,
            single_color,
        } => {
            let factor =
                lower_value_const(amount)
                    .filter(|&k| k > 0)
                    .ok_or(LoweringError::Unsupported(
                        "v2:mana-spec:scaled-nonconst-base",
                    ))?;
            if !*single_color {
                let total = if factor == 1 {
                    lowered_scale
                } else {
                    EngineValueExpr::Scale {
                        expr: Box::new(lowered_scale),
                        factor: RulesInteger::from(i64::from(factor)),
                    }
                };
                return Ok(EffectManaYield::AnyCombination {
                    colors: all_five_mana_colors(),
                    amount: Box::new(total),
                    restriction: None,
                });
            }
            let total = scale_expr(lowered_scale, factor);
            Ok(EffectManaYield::Choice {
                colors: all_five_mana_colors(),
                amount: total,
            })
        }
        v2::ManaSpec::ChosenColor(amount) => {
            let factor =
                lower_value_const(amount)
                    .filter(|&k| k > 0)
                    .ok_or(LoweringError::Unsupported(
                        "v2:mana-spec:scaled-nonconst-base",
                    ))?;
            let total = scale_expr(lowered_scale, factor);
            Ok(EffectManaYield::SourceChosenColor {
                amount: total,
                restriction: None,
            })
        }
        v2::ManaSpec::DifferentColors(amount) => {
            if lower_value_const(amount) != Some(1) {
                return Err(LoweringError::Unsupported(
                    "v2:mana-spec:scaled-different-colors",
                ));
            }
            Ok(EffectManaYield::DistinctColors {
                amount: lowered_scale,
            })
        }
        v2::ManaSpec::ColorFromDomain { amount, domain } => {
            let factor =
                lower_value_const(amount)
                    .filter(|&k| k > 0)
                    .ok_or(LoweringError::Unsupported(
                        "v2:mana-spec:scaled-nonconst-base",
                    ))?;
            let total = scale_expr(lowered_scale, factor);
            lower_mana_color_from_domain(domain, total, ctx)
        }
        v2::ManaSpec::ThatColor(_)
        | v2::ManaSpec::Scaled { .. }
        | v2::ManaSpec::AnyCombination { .. }
        | v2::ManaSpec::EqualToObjectManaCost(_) => {
            Err(LoweringError::Unsupported("v2:mana-spec:nested-scaled"))
        }
        v2::ManaSpec::CircledColors
        | v2::ManaSpec::LastNotedMana { .. }
        | v2::ManaSpec::AnyCombinationOfSubjectColors { .. }
        | v2::ManaSpec::DistinctColorsEach { .. } => {
            Err(LoweringError::Unsupported("v2:stage4c:mana-spec:scaled"))
        }
    }
}

fn is_plain_land_filter_for_mana(f: &v2::ObjectFilter) -> bool {
    let is_land = (f.all_types == ast::CardTypeMask::LAND && f.any_types.is_empty())
        || (f.any_types == ast::CardTypeMask::LAND && f.all_types.is_empty());
    is_land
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
        && !f.any_spell
        && !f.is_ability
}

fn lower_mana_color_from_domain(
    domain: &v2::ManaColorDomain,
    amount: EngineValueExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EffectManaYield> {
    match domain {
        v2::ManaColorDomain::CommanderColorIdentity => {
            Ok(EffectManaYield::CommanderIdentity { amount })
        }
        v2::ManaColorDomain::OpponentsLandCouldProduce => Ok(EffectManaYield::LandProducible {
            controller: AffectedPlayers::EachOpponent,
            amount,
        }),
        v2::ManaColorDomain::ProducedBySubject {
            subject: subj,
            include_colorless,
        } => match subj.as_ref() {
            v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f)
                if !*include_colorless && is_plain_land_filter_for_mana(f) =>
            {
                let controller = match f.controller {
                    Some(ast::ControllerRelation::You) => {
                        AffectedPlayers::One(ResolvingPlayer::Controller)
                    }
                    Some(
                        ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents,
                    ) => AffectedPlayers::EachOpponent,
                    None => AffectedPlayers::EachPlayer,
                    _ => {
                        return Err(LoweringError::Unsupported("v2:mana-spec:color-from-domain"));
                    }
                };
                Ok(EffectManaYield::LandProducible { controller, amount })
            }
            v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
                let ef = super::filter::lower_object_filter(f, ctx)?;
                Ok(EffectManaYield::FilterProducible {
                    filter: Box::new(ef),
                    amount,
                    include_colorless: *include_colorless,
                })
            }
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThatObject
                | v2::AnaphoraRef::ThatLand,
            ) if ctx.in_trigger => Ok(EffectManaYield::TriggerProducedMana { amount }),
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatLand) => {
                let mut clause = spellwake_engine::program::ObjectClause::any();
                clause.any_types = spellwake_engine::program::CardTypeMask::LAND;
                Ok(EffectManaYield::FilterProducible {
                    filter: Box::new(EngineObjectFilter::Clause(clause)),
                    amount,
                    include_colorless: *include_colorless,
                })
            }
            _ => Err(LoweringError::Unsupported("v2:mana-spec:color-from-domain")),
        },
        v2::ManaColorDomain::Among(f) => {
            if let [v2::FilterPredicate::DraftColorsForCardsNamed(card_name)] =
                f.predicates.as_slice()
                && f.zones.is_empty()
                && f.any_types.is_empty()
                && f.all_types.is_empty()
            {
                return Ok(EffectManaYield::DraftColorsForCardsNamed {
                    card_name: card_name.clone(),
                    amount,
                });
            }
            let zone = if f.zones.len() == 1 {
                match (f.zones[0].zone, f.zones[0].owner) {
                    (v2::ZoneKind::Graveyard, v2::ZoneOwner::You) => {
                        ValueZone::Graveyard(ResolvingPlayer::Controller)
                    }
                    (v2::ZoneKind::Graveyard, v2::ZoneOwner::Any | v2::ZoneOwner::Default) => {
                        ValueZone::AllGraveyards
                    }
                    (v2::ZoneKind::Battlefield, _) => ValueZone::Battlefield,
                    (v2::ZoneKind::Exile, v2::ZoneOwner::You) => {
                        ValueZone::Exile(Some(ResolvingPlayer::Controller))
                    }
                    (v2::ZoneKind::Exile, _) => ValueZone::Exile(None),
                    (v2::ZoneKind::Hand, v2::ZoneOwner::You) => {
                        ValueZone::Hand(ResolvingPlayer::Controller)
                    }
                    _ => return Err(LoweringError::Unsupported("v2:mana-spec:color-from-domain")),
                }
            } else if f.zones.is_empty() {
                ValueZone::Battlefield
            } else {
                return Err(LoweringError::Unsupported("v2:mana-spec:color-from-domain"));
            };
            let mut stripped = f.clone();
            if stripped.zones.len() == 1 && stripped.zones[0].zone == v2::ZoneKind::Graveyard {
                match stripped.zones[0].owner {
                    v2::ZoneOwner::You => {
                        stripped.owner = Some(ast::ControllerRelation::You);
                    }
                    v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents => {
                        stripped.owner = Some(ast::ControllerRelation::Opponent);
                    }
                    _ => {}
                }
                stripped.zones.clear();
            }
            let ef = super::filter::lower_object_filter(&stripped, ctx)?;
            Ok(EffectManaYield::ColorAmong {
                filter: Box::new(ef),
                zone,
                amount,
            })
        }
        _ => Err(LoweringError::Unsupported("v2:mana-spec:color-from-domain")),
    }
}

fn scale_expr(expr: EngineValueExpr, factor: i32) -> EngineValueExpr {
    if factor == 1 {
        expr
    } else {
        EngineValueExpr::Scale {
            expr: Box::new(expr),
            factor: RulesInteger::from(i64::from(factor)),
        }
    }
}

fn lower_scaled_bundles(
    bundles: Vec<BTreeMap<ManaType, RulesInteger>>,
    scale: EngineValueExpr,
) -> LowerResult<EffectManaYield> {
    if bundles.is_empty() {
        return Err(LoweringError::Unsupported("v2:mana-spec:empty-scaled"));
    }
    if bundles.len() == 1 {
        let Some((kind, unit)) = single_type_bundle(&bundles[0]) else {
            return Err(LoweringError::Unsupported("v2:mana-spec:scaled-multi-type"));
        };
        let amount = if unit == RulesInteger::from(1) {
            scale
        } else {
            EngineValueExpr::Scale {
                expr: Box::new(scale),
                factor: unit,
            }
        };
        return Ok(EffectManaYield::Counted { kind, amount });
    }
    let mut uniform_unit: Option<RulesInteger> = None;
    let mut colors = BTreeSet::new();
    for b in &bundles {
        let Some((mt, unit)) = single_type_bundle(b) else {
            return Err(LoweringError::Unsupported(
                "v2:mana-spec:scaled-multi-type-choice",
            ));
        };
        if let Some(ref prev) = uniform_unit {
            if *prev != unit {
                return Err(LoweringError::Unsupported(
                    "v2:mana-spec:scaled-nonuniform-choice",
                ));
            }
        } else {
            uniform_unit = Some(unit);
        }
        colors.insert(mt);
    }
    let Some(unit) = uniform_unit else {
        return Err(LoweringError::Unsupported("v2:mana-spec:empty-scaled"));
    };
    if unit == RulesInteger::from(1) {
        let mut iter = colors.iter().copied();
        if colors.len() == 2
            && let (Some(first), Some(second)) = (iter.next(), iter.next())
        {
            return Ok(EffectManaYield::Split {
                first,
                second,
                amount: scale,
            });
        }
        return Ok(EffectManaYield::AnyCombination {
            colors,
            amount: Box::new(scale),
            restriction: None,
        });
    }
    let amount = EngineValueExpr::Scale {
        expr: Box::new(scale),
        factor: unit,
    };
    Ok(EffectManaYield::Choice { colors, amount })
}

/// Convert an [`ast::CardTypeMask`] into a deterministic [`BTreeSet<CardType>`].
#[must_use]
pub(crate) fn lower_card_type_set(mask: ast::CardTypeMask) -> BTreeSet<CardType> {
    let mut set = BTreeSet::new();
    let bits = mask.0;
    if (bits & ast::CardTypeMask::BATTLE.0) != 0 {
        set.insert(CardType::Battle);
    }
    if (bits & ast::CardTypeMask::PLANESWALKER.0) != 0 {
        set.insert(CardType::Planeswalker);
    }
    if (bits & ast::CardTypeMask::LAND.0) != 0 {
        set.insert(CardType::Land);
    }
    if (bits & ast::CardTypeMask::ARTIFACT.0) != 0 {
        set.insert(CardType::Artifact);
    }
    if (bits & ast::CardTypeMask::CREATURE.0) != 0 {
        set.insert(CardType::Creature);
    }
    if (bits & ast::CardTypeMask::ENCHANTMENT.0) != 0 {
        set.insert(CardType::Enchantment);
    }
    if (bits & ast::CardTypeMask::KINDRED.0) != 0 {
        set.insert(CardType::Kindred);
    }
    if (bits & ast::CardTypeMask::INSTANT.0) != 0 {
        set.insert(CardType::Instant);
    }
    if (bits & ast::CardTypeMask::SORCERY.0) != 0 {
        set.insert(CardType::Sorcery);
    }
    set
}

/// Convert an [`ast::CardTypeMask`] into an engine [`EngineCardTypeMask`].
#[must_use]
pub(crate) fn lower_engine_type_mask(mask: ast::CardTypeMask) -> EngineCardTypeMask {
    let mut out = EngineCardTypeMask::EMPTY;
    let bits = mask.0;
    if (bits & ast::CardTypeMask::BATTLE.0) != 0 {
        out = out.union(EngineCardTypeMask::BATTLE);
    }
    if (bits & ast::CardTypeMask::PLANESWALKER.0) != 0 {
        out = out.union(EngineCardTypeMask::PLANESWALKER);
    }
    if (bits & ast::CardTypeMask::LAND.0) != 0 {
        out = out.union(EngineCardTypeMask::LAND);
    }
    if (bits & ast::CardTypeMask::ARTIFACT.0) != 0 {
        out = out.union(EngineCardTypeMask::ARTIFACT);
    }
    if (bits & ast::CardTypeMask::CREATURE.0) != 0 {
        out = out.union(EngineCardTypeMask::CREATURE);
    }
    if (bits & ast::CardTypeMask::ENCHANTMENT.0) != 0 {
        out = out.union(EngineCardTypeMask::ENCHANTMENT);
    }
    if (bits & ast::CardTypeMask::KINDRED.0) != 0 {
        out = out.union(EngineCardTypeMask::KINDRED);
    }
    if (bits & ast::CardTypeMask::INSTANT.0) != 0 {
        out = out.union(EngineCardTypeMask::INSTANT);
    }
    if (bits & ast::CardTypeMask::SORCERY.0) != 0 {
        out = out.union(EngineCardTypeMask::SORCERY);
    }
    out
}

/// Convert an [`ast::ColorMask`] into an engine [`EngineColorMask`].
#[must_use]
pub(crate) fn lower_color_mask(mask: ast::ColorMask) -> EngineColorMask {
    let mut out = EngineColorMask::EMPTY;
    let bits = mask.0;
    if (bits & ast::ColorMask::WHITE.0) != 0 {
        out = out.union(EngineColorMask::WHITE);
    }
    if (bits & ast::ColorMask::BLUE.0) != 0 {
        out = out.union(EngineColorMask::BLUE);
    }
    if (bits & ast::ColorMask::BLACK.0) != 0 {
        out = out.union(EngineColorMask::BLACK);
    }
    if (bits & ast::ColorMask::RED.0) != 0 {
        out = out.union(EngineColorMask::RED);
    }
    if (bits & ast::ColorMask::GREEN.0) != 0 {
        out = out.union(EngineColorMask::GREEN);
    }
    out
}

/// Convert an [`ast::ColorMask`] into a deterministic [`BTreeSet<Color>`].
#[must_use]
pub(crate) fn lower_color_set(mask: ast::ColorMask) -> BTreeSet<Color> {
    let mut set = BTreeSet::new();
    let bits = mask.0;
    if (bits & ast::ColorMask::WHITE.0) != 0 {
        set.insert(Color::White);
    }
    if (bits & ast::ColorMask::BLUE.0) != 0 {
        set.insert(Color::Blue);
    }
    if (bits & ast::ColorMask::BLACK.0) != 0 {
        set.insert(Color::Black);
    }
    if (bits & ast::ColorMask::RED.0) != 0 {
        set.insert(Color::Red);
    }
    if (bits & ast::ColorMask::GREEN.0) != 0 {
        set.insert(Color::Green);
    }
    set
}

/// Convert an [`ast::SupertypeMask`] into a deterministic [`BTreeSet<Supertype>`].
///
/// Note: `ast::SupertypeMask::HISTORIC` is a batching predicate rather than a card supertype;
/// callers inspecting filter masks must handle `HISTORIC` explicitly via `ObjectFilterFlags::HISTORIC`.
#[must_use]
pub(crate) fn lower_supertype_set(mask: ast::SupertypeMask) -> BTreeSet<Supertype> {
    let mut set = BTreeSet::new();
    let bits = mask.0;
    if (bits & ast::SupertypeMask::BASIC.0) != 0 {
        set.insert(Supertype::Basic);
    }
    if (bits & ast::SupertypeMask::LEGENDARY.0) != 0 {
        set.insert(Supertype::Legendary);
    }
    if (bits & ast::SupertypeMask::SNOW.0) != 0 {
        set.insert(Supertype::Snow);
    }
    if (bits & ast::SupertypeMask::WORLD.0) != 0 {
        set.insert(Supertype::World);
    }
    if (bits & ast::SupertypeMask::ELITE.0) != 0 {
        set.insert(Supertype::Elite);
    }
    if (bits & ast::SupertypeMask::HOST.0) != 0 {
        set.insert(Supertype::Host);
    }
    set
}

/// Convert non-historic [`ast::SupertypeMask`] bits into an engine [`EngineSupertypeMask`].
pub(crate) fn lower_supertype_mask(mask: ast::SupertypeMask) -> LowerResult<EngineSupertypeMask> {
    let mut out = EngineSupertypeMask::EMPTY;
    let mut rem = mask.0 & !ast::SupertypeMask::HISTORIC.0;
    if (rem & ast::SupertypeMask::BASIC.0) != 0 {
        out = out.union(EngineSupertypeMask::BASIC);
        rem &= !ast::SupertypeMask::BASIC.0;
    }
    if (rem & ast::SupertypeMask::LEGENDARY.0) != 0 {
        out = out.union(EngineSupertypeMask::LEGENDARY);
        rem &= !ast::SupertypeMask::LEGENDARY.0;
    }
    if (rem & ast::SupertypeMask::SNOW.0) != 0 {
        out = out.union(EngineSupertypeMask::SNOW);
        rem &= !ast::SupertypeMask::SNOW.0;
    }
    if (rem & ast::SupertypeMask::WORLD.0) != 0 {
        out = out.union(EngineSupertypeMask::WORLD);
        rem &= !ast::SupertypeMask::WORLD.0;
    }
    if (rem & ast::SupertypeMask::ELITE.0) != 0 {
        out = out.union(EngineSupertypeMask::ELITE);
        rem &= !ast::SupertypeMask::ELITE.0;
    }
    if (rem & ast::SupertypeMask::HOST.0) != 0 {
        out = out.union(EngineSupertypeMask::HOST);
        rem &= !ast::SupertypeMask::HOST.0;
    }
    if rem != 0 {
        return Err(LoweringError::Unsupported("v2:supertype:unknown-bit"));
    }
    Ok(out)
}

/// Convert an [`ast::StatKind`] into an engine [`ObjectStatKind`].
#[must_use]
pub(crate) const fn lower_stat_kind(stat: ast::StatKind) -> ObjectStatKind {
    match stat {
        ast::StatKind::Power => ObjectStatKind::Power,
        ast::StatKind::Toughness => ObjectStatKind::Toughness,
        ast::StatKind::ManaValue => ObjectStatKind::ManaValue,
        ast::StatKind::Loyalty => ObjectStatKind::Loyalty,
    }
}

/// Lower a [`v2::CounterKind`] into a concrete engine [`EngineCounterKind`].
pub(crate) fn lower_counter_kind(kind: &v2::CounterKind) -> LowerResult<EngineCounterKind> {
    match kind {
        v2::CounterKind::PlusOnePlusOne => Ok(EngineCounterKind::PlusOne),
        v2::CounterKind::MinusOneMinusOne => Ok(EngineCounterKind::MinusOne),
        v2::CounterKind::Loyalty => Ok(EngineCounterKind::Loyalty),
        v2::CounterKind::Time => Ok(EngineCounterKind::Time),
        v2::CounterKind::Energy => Ok(EngineCounterKind::Energy),
        v2::CounterKind::Poison => Ok(EngineCounterKind::Poison),
        v2::CounterKind::Experience => Ok(EngineCounterKind::Experience),
        v2::CounterKind::Finality => Ok(EngineCounterKind::Finality),
        v2::CounterKind::Stun => Ok(EngineCounterKind::Stun),
        v2::CounterKind::Charge => Ok(EngineCounterKind::Charge),
        v2::CounterKind::Spore => Ok(EngineCounterKind::Spore),
        v2::CounterKind::Slumber => CustomCounterKey::from_label("slumber")
            .map(EngineCounterKind::Custom)
            .ok_or(LoweringError::Unsupported("v2:counter:slumber")),
        v2::CounterKind::Lore => Ok(EngineCounterKind::Lore),
        v2::CounterKind::Shield => Ok(EngineCounterKind::Shield),
        v2::CounterKind::Oil => Ok(EngineCounterKind::Oil),
        v2::CounterKind::StunOrKeyword(kw) => lower_keyword_counter_kind(*kw),
        v2::CounterKind::Pt(1, 1) => Ok(EngineCounterKind::PlusOne),
        v2::CounterKind::Pt(-1, -1) => Ok(EngineCounterKind::MinusOne),
        v2::CounterKind::Pt(power, toughness) => Ok(EngineCounterKind::PtDelta {
            power: *power,
            toughness: *toughness,
        }),
        v2::CounterKind::Any => Err(LoweringError::Unsupported("v2:counter:unspecified-any")),
        v2::CounterKind::Acorn => Ok(EngineCounterKind::Acorn),
        v2::CounterKind::BasePower(n) => i8::try_from(*n)
            .map(EngineCounterKind::BasePower)
            .map_err(|_| LoweringError::Unsupported("v2:counter:un-set")),
        v2::CounterKind::BaseToughness(n) => i8::try_from(*n)
            .map(EngineCounterKind::BaseToughness)
            .map_err(|_| LoweringError::Unsupported("v2:counter:un-set")),
        v2::CounterKind::Chosen | v2::CounterKind::ReferencedByObject => {
            Err(LoweringError::Unsupported("v2:counter:un-set"))
        }
        v2::CounterKind::Named(name) => lower_named_counter_kind(name),
    }
}

fn lower_keyword_counter_kind(kw: v2::KeywordKind) -> LowerResult<EngineCounterKind> {
    match kw {
        // CR 122.1b keyword counters supported directly by the engine.
        v2::KeywordKind::Flying => Ok(EngineCounterKind::Flying),
        v2::KeywordKind::FirstStrike => Ok(EngineCounterKind::FirstStrike),
        v2::KeywordKind::DoubleStrike => Ok(EngineCounterKind::DoubleStrike),
        v2::KeywordKind::Deathtouch => Ok(EngineCounterKind::Deathtouch),
        v2::KeywordKind::Haste => Ok(EngineCounterKind::Haste),
        v2::KeywordKind::Hexproof => Ok(EngineCounterKind::Hexproof),
        v2::KeywordKind::Indestructible => Ok(EngineCounterKind::Indestructible),
        v2::KeywordKind::Lifelink => Ok(EngineCounterKind::Lifelink),
        v2::KeywordKind::Menace => Ok(EngineCounterKind::Menace),
        v2::KeywordKind::Reach => Ok(EngineCounterKind::Reach),
        v2::KeywordKind::Shadow => Ok(EngineCounterKind::Shadow),
        v2::KeywordKind::Trample => Ok(EngineCounterKind::Trample),
        v2::KeywordKind::Vigilance => Ok(EngineCounterKind::Vigilance),
        v2::KeywordKind::Decayed => Ok(EngineCounterKind::Decayed),
        v2::KeywordKind::Defender => Ok(EngineCounterKind::Defender),
        v2::KeywordKind::Shroud => Ok(EngineCounterKind::Shroud),
        v2::KeywordKind::Flash => Ok(EngineCounterKind::Flash),
        // Non-CR-122.1b keyword names used purely as named marker counters on cards
        // (e.g. fuse, plot, training, echo, surge, vanishing, etc.). Route through
        // `lower_named_counter_kind` so canonical variants (Fuse, Plot, Training)
        // match named counters and others become `EngineCounterKind::Custom`.
        v2::KeywordKind::Fuse => lower_named_counter_kind("fuse"),
        v2::KeywordKind::Plot => lower_named_counter_kind("plot"),
        v2::KeywordKind::Training => lower_named_counter_kind("training"),
        v2::KeywordKind::Echo => lower_named_counter_kind("echo"),
        v2::KeywordKind::Surge => lower_named_counter_kind("surge"),
        v2::KeywordKind::Vanishing => lower_named_counter_kind("vanishing"),
        v2::KeywordKind::Fading => lower_named_counter_kind("fading"),
        v2::KeywordKind::Hideaway => lower_named_counter_kind("hideaway"),
        v2::KeywordKind::Exalted => lower_named_counter_kind("exalted"),
        v2::KeywordKind::Soulbond => lower_named_counter_kind("soulbond"),
        v2::KeywordKind::Morph => lower_named_counter_kind("morph"),
        v2::KeywordKind::Disguise => lower_named_counter_kind("disguise"),
        v2::KeywordKind::Suspend => lower_named_counter_kind("suspend"),
        v2::KeywordKind::Madness => lower_named_counter_kind("madness"),
        v2::KeywordKind::Foretell => lower_named_counter_kind("foretell"),
        v2::KeywordKind::Cipher => lower_named_counter_kind("cipher"),
        v2::KeywordKind::Cascade => lower_named_counter_kind("cascade"),
        v2::KeywordKind::Storm => lower_named_counter_kind("storm"),
        v2::KeywordKind::Emerge => lower_named_counter_kind("emerge"),
        v2::KeywordKind::Riot => lower_named_counter_kind("riot"),
        v2::KeywordKind::Kicker => lower_named_counter_kind("kicker"),
        v2::KeywordKind::Flashback => lower_named_counter_kind("flashback"),
        v2::KeywordKind::Cycling => lower_named_counter_kind("cycling"),
        v2::KeywordKind::Convoke => lower_named_counter_kind("convoke"),
        v2::KeywordKind::Delve => lower_named_counter_kind("delve"),
        v2::KeywordKind::Rebound => lower_named_counter_kind("rebound"),
        v2::KeywordKind::Retrace => lower_named_counter_kind("retrace"),
        v2::KeywordKind::Buyback => lower_named_counter_kind("buyback"),
        v2::KeywordKind::Entwine => lower_named_counter_kind("entwine"),
        v2::KeywordKind::Overload => lower_named_counter_kind("overload"),
        v2::KeywordKind::Miracle => lower_named_counter_kind("miracle"),
        v2::KeywordKind::Warp => lower_named_counter_kind("warp"),
        v2::KeywordKind::Escape => lower_named_counter_kind("escape"),
        v2::KeywordKind::Unearth => lower_named_counter_kind("unearth"),
        v2::KeywordKind::Blitz => lower_named_counter_kind("blitz"),
        v2::KeywordKind::Dash => lower_named_counter_kind("dash"),
        v2::KeywordKind::Evoke => lower_named_counter_kind("evoke"),
        v2::KeywordKind::Bestow => lower_named_counter_kind("bestow"),
        v2::KeywordKind::Ninjutsu => lower_named_counter_kind("ninjutsu"),
        v2::KeywordKind::Crew => lower_named_counter_kind("crew"),
        v2::KeywordKind::Saddle => lower_named_counter_kind("saddle"),
        v2::KeywordKind::Station => lower_named_counter_kind("station"),
        v2::KeywordKind::Partner => lower_named_counter_kind("partner"),
        v2::KeywordKind::Companion => lower_named_counter_kind("companion"),
        v2::KeywordKind::Affinity => lower_named_counter_kind("affinity"),
        v2::KeywordKind::Evolve => lower_named_counter_kind("evolve"),
        v2::KeywordKind::Outlast => lower_named_counter_kind("outlast"),
        v2::KeywordKind::Exploit => lower_named_counter_kind("exploit"),
        v2::KeywordKind::Renown => lower_named_counter_kind("renown"),
        v2::KeywordKind::Awaken => lower_named_counter_kind("awaken"),
        v2::KeywordKind::Escalate => lower_named_counter_kind("escalate"),
        v2::KeywordKind::Fabricate => lower_named_counter_kind("fabricate"),
        v2::KeywordKind::Improvise => lower_named_counter_kind("improvise"),
        v2::KeywordKind::Aftermath => lower_named_counter_kind("aftermath"),
        v2::KeywordKind::Embalm => lower_named_counter_kind("embalm"),
        v2::KeywordKind::Eternalize => lower_named_counter_kind("eternalize"),
        v2::KeywordKind::Ascend => lower_named_counter_kind("ascend"),
        v2::KeywordKind::Assist => lower_named_counter_kind("assist"),
        v2::KeywordKind::Mentor => lower_named_counter_kind("mentor"),
        v2::KeywordKind::Spectacle => lower_named_counter_kind("spectacle"),
        v2::KeywordKind::Afterlife => lower_named_counter_kind("afterlife"),
        v2::KeywordKind::Mutate => lower_named_counter_kind("mutate"),
        v2::KeywordKind::Encore => lower_named_counter_kind("encore"),
        v2::KeywordKind::Boast => lower_named_counter_kind("boast"),
        v2::KeywordKind::Disturb => lower_named_counter_kind("disturb"),
        v2::KeywordKind::Cleave => lower_named_counter_kind("cleave"),
        v2::KeywordKind::Reconfigure => lower_named_counter_kind("reconfigure"),
        v2::KeywordKind::Compleated => lower_named_counter_kind("compleated"),
        v2::KeywordKind::Casualty => lower_named_counter_kind("casualty"),
        v2::KeywordKind::Enlist => lower_named_counter_kind("enlist"),
        v2::KeywordKind::Squad => lower_named_counter_kind("squad"),
        v2::KeywordKind::Prototype => lower_named_counter_kind("prototype"),
        v2::KeywordKind::Backup => lower_named_counter_kind("backup"),
        v2::KeywordKind::Bargain => lower_named_counter_kind("bargain"),
        v2::KeywordKind::Craft => lower_named_counter_kind("craft"),
        v2::KeywordKind::Offspring => lower_named_counter_kind("offspring"),
        v2::KeywordKind::Impending => lower_named_counter_kind("impending"),
        v2::KeywordKind::Harmonize => lower_named_counter_kind("harmonize"),
        v2::KeywordKind::Mobilize => lower_named_counter_kind("mobilize"),
        v2::KeywordKind::Rampage => lower_named_counter_kind("rampage"),
        v2::KeywordKind::Bushido => lower_named_counter_kind("bushido"),
        v2::KeywordKind::Modular => lower_named_counter_kind("modular"),
        v2::KeywordKind::Sunburst => lower_named_counter_kind("sunburst"),
        v2::KeywordKind::Dredge => lower_named_counter_kind("dredge"),
        v2::KeywordKind::Bloodthirst => lower_named_counter_kind("bloodthirst"),
        v2::KeywordKind::Graft => lower_named_counter_kind("graft"),
        v2::KeywordKind::Ripple => lower_named_counter_kind("ripple"),
        v2::KeywordKind::Recover => lower_named_counter_kind("recover"),
        v2::KeywordKind::Frenzy => lower_named_counter_kind("frenzy"),
        v2::KeywordKind::Absorb => lower_named_counter_kind("absorb"),
        v2::KeywordKind::Fortify => lower_named_counter_kind("fortify"),
        v2::KeywordKind::Transfigure => lower_named_counter_kind("transfigure"),
        v2::KeywordKind::Champion => lower_named_counter_kind("champion"),
        v2::KeywordKind::Prowl => lower_named_counter_kind("prowl"),
        v2::KeywordKind::Reinforce => lower_named_counter_kind("reinforce"),
        v2::KeywordKind::Conspire => lower_named_counter_kind("conspire"),
        v2::KeywordKind::Devour => lower_named_counter_kind("devour"),
        v2::KeywordKind::Scavenge => lower_named_counter_kind("scavenge"),
        v2::KeywordKind::Unleash => lower_named_counter_kind("unleash"),
        v2::KeywordKind::Tribute => lower_named_counter_kind("tribute"),
        v2::KeywordKind::Melee => lower_named_counter_kind("melee"),
        v2::KeywordKind::Undaunted => lower_named_counter_kind("undaunted"),
        v2::KeywordKind::Ingest => lower_named_counter_kind("ingest"),
        v2::KeywordKind::Meld => lower_named_counter_kind("meld"),
        v2::KeywordKind::Ravenous => lower_named_counter_kind("ravenous"),
        v2::KeywordKind::Demonstrate => lower_named_counter_kind("demonstrate"),
        v2::KeywordKind::Freerunning => lower_named_counter_kind("freerunning"),
        v2::KeywordKind::Splice => lower_named_counter_kind("splice"),
        v2::KeywordKind::Soulshift => lower_named_counter_kind("soulshift"),
        v2::KeywordKind::Firebending => lower_named_counter_kind("firebending"),
        v2::KeywordKind::Replicate => lower_named_counter_kind("replicate"),
        v2::KeywordKind::Sneak => lower_named_counter_kind("sneak"),
        v2::KeywordKind::Teamwork => lower_named_counter_kind("teamwork"),
        v2::KeywordKind::Mayhem => lower_named_counter_kind("mayhem"),
        v2::KeywordKind::Amplify => lower_named_counter_kind("amplify"),
        v2::KeywordKind::Gift => lower_named_counter_kind("gift"),
        v2::KeywordKind::Provoke => lower_named_counter_kind("provoke"),
        v2::KeywordKind::Transmute => lower_named_counter_kind("transmute"),
        v2::KeywordKind::Increment => lower_named_counter_kind("increment"),
        v2::KeywordKind::Paradigm => lower_named_counter_kind("paradigm"),
        v2::KeywordKind::Offering => lower_named_counter_kind("offering"),
        v2::KeywordKind::Haunt => lower_named_counter_kind("haunt"),
        v2::KeywordKind::Storied => lower_named_counter_kind("storied"),
        v2::KeywordKind::Tiered => lower_named_counter_kind("tiered"),
        v2::KeywordKind::Epic => lower_named_counter_kind("epic"),
        v2::KeywordKind::Undying => lower_named_counter_kind("undying"),
        v2::KeywordKind::Persist => lower_named_counter_kind("persist"),
        v2::KeywordKind::Changeling => lower_named_counter_kind("changeling"),
        v2::KeywordKind::Prowess => lower_named_counter_kind("prowess"),
        // Keep CR 122.1b / rules-granting keyword counters (Ward, Toxic,
        // Protection, etc.) strictly fail-closed until supported by `EngineCounterKind`.
        _ => Err(LoweringError::Unsupported("v2:counter:unsupported-keyword")),
    }
}

fn lower_named_counter_kind(raw: &str) -> LowerResult<EngineCounterKind> {
    let lower = raw.to_ascii_lowercase();
    let known = match lower.as_str() {
        "page" => Some(EngineCounterKind::Page),
        "quest" => Some(EngineCounterKind::Quest),
        "verse" => Some(EngineCounterKind::Verse),
        "suspect" => Some(EngineCounterKind::Suspect),
        "charge" => Some(EngineCounterKind::Charge),
        "storage" => Some(EngineCounterKind::Storage),
        "lore" => Some(EngineCounterKind::Lore),
        "loyalty" => Some(EngineCounterKind::Loyalty),
        "defense" => Some(EngineCounterKind::Defense),
        "time" => Some(EngineCounterKind::Time),
        "fade" => Some(EngineCounterKind::Fade),
        "age" => Some(EngineCounterKind::Age),
        "indestructible" => Some(EngineCounterKind::Indestructible),
        "corpse" => Some(EngineCounterKind::Corpse),
        "vow" => Some(EngineCounterKind::Vow),
        "blessing" => Some(EngineCounterKind::Blessing),
        "despair" => Some(EngineCounterKind::Despair),
        "hatchling" => Some(EngineCounterKind::Hatchling),
        "study" => Some(EngineCounterKind::Study),
        "eyeball" => Some(EngineCounterKind::Eyeball),
        "slime" => Some(EngineCounterKind::Slime),
        "oil" => Some(EngineCounterKind::Oil),
        "level" => Some(EngineCounterKind::Level),
        "spore" => Some(EngineCounterKind::Spore),
        "ki" => Some(EngineCounterKind::Ki),
        "soul" => Some(EngineCounterKind::Soul),
        "fuse" => Some(EngineCounterKind::Fuse),
        "depletion" => Some(EngineCounterKind::Depletion),
        "bounty" => Some(EngineCounterKind::Bounty),
        "flood" => Some(EngineCounterKind::Flood),
        "flame" => Some(EngineCounterKind::Flame),
        "hour" => Some(EngineCounterKind::Hour),
        "brick" => Some(EngineCounterKind::Brick),
        "plague" => Some(EngineCounterKind::Plague),
        "doom" => Some(EngineCounterKind::Doom),
        "pressure" => Some(EngineCounterKind::Pressure),
        "feather" => Some(EngineCounterKind::Feather),
        "fate" => Some(EngineCounterKind::Fate),
        "infection" => Some(EngineCounterKind::Infection),
        "ice" => Some(EngineCounterKind::Ice),
        "tide" => Some(EngineCounterKind::Tide),
        "growth" => Some(EngineCounterKind::Growth),
        "divinity" => Some(EngineCounterKind::Divinity),
        "fungus" => Some(EngineCounterKind::Fungus),
        "hit" => Some(EngineCounterKind::Hit),
        "gold" => Some(EngineCounterKind::Gold),
        "blood" => Some(EngineCounterKind::Blood),
        "cage" => Some(EngineCounterKind::Cage),
        "coin" => Some(EngineCounterKind::Coin),
        "credit" => Some(EngineCounterKind::Credit),
        "death" => Some(EngineCounterKind::Death),
        "delay" => Some(EngineCounterKind::Delay),
        "devotion" => Some(EngineCounterKind::Devotion),
        "egg" => Some(EngineCounterKind::Egg),
        "eon" => Some(EngineCounterKind::Eon),
        "fury" => Some(EngineCounterKind::Fury),
        "incubation" => Some(EngineCounterKind::Incubation),
        "knowledge" => Some(EngineCounterKind::Knowledge),
        "luck" => Some(EngineCounterKind::Luck),
        "mine" => Some(EngineCounterKind::Mine),
        "music" => Some(EngineCounterKind::Music),
        "muster" => Some(EngineCounterKind::Muster),
        "net" => Some(EngineCounterKind::Net),
        "omen" => Some(EngineCounterKind::Omen),
        "ore" => Some(EngineCounterKind::Ore),
        "pain" => Some(EngineCounterKind::Pain),
        "petal" => Some(EngineCounterKind::Petal),
        "phylactery" => Some(EngineCounterKind::Phylactery),
        "pin" => Some(EngineCounterKind::Pin),
        "plot" => Some(EngineCounterKind::Plot),
        "prey" => Some(EngineCounterKind::Prey),
        "pupa" => Some(EngineCounterKind::Pupa),
        "shell" => Some(EngineCounterKind::Shell),
        "silver" => Some(EngineCounterKind::Silver),
        "sleep" => Some(EngineCounterKind::Sleep),
        "soot" => Some(EngineCounterKind::Soot),
        "stash" => Some(EngineCounterKind::Stash),
        "strife" => Some(EngineCounterKind::Strife),
        "task" => Some(EngineCounterKind::Task),
        "tower" => Some(EngineCounterKind::Tower),
        "training" => Some(EngineCounterKind::Training),
        "trap" => Some(EngineCounterKind::Trap),
        "treasure" => Some(EngineCounterKind::Treasure),
        "valor" => Some(EngineCounterKind::Valor),
        "velocity" => Some(EngineCounterKind::Velocity),
        "vitality" => Some(EngineCounterKind::Vitality),
        "void" => Some(EngineCounterKind::Void),
        "vortex" => Some(EngineCounterKind::Vortex),
        "wage" => Some(EngineCounterKind::Wage),
        "winch" => Some(EngineCounterKind::Winch),
        "wind" => Some(EngineCounterKind::Wind),
        "wish" => Some(EngineCounterKind::Wish),
        "flying" => Some(EngineCounterKind::Flying),
        "first strike" => Some(EngineCounterKind::FirstStrike),
        "double strike" => Some(EngineCounterKind::DoubleStrike),
        "deathtouch" => Some(EngineCounterKind::Deathtouch),
        "haste" => Some(EngineCounterKind::Haste),
        "hexproof" => Some(EngineCounterKind::Hexproof),
        "lifelink" => Some(EngineCounterKind::Lifelink),
        "menace" => Some(EngineCounterKind::Menace),
        "reach" => Some(EngineCounterKind::Reach),
        "shadow" => Some(EngineCounterKind::Shadow),
        "trample" => Some(EngineCounterKind::Trample),
        "vigilance" => Some(EngineCounterKind::Vigilance),
        "decayed" => Some(EngineCounterKind::Decayed),
        "defender" => Some(EngineCounterKind::Defender),
        "shroud" => Some(EngineCounterKind::Shroud),
        "flash" => Some(EngineCounterKind::Flash),
        "stun" => Some(EngineCounterKind::Stun),
        "shield" => Some(EngineCounterKind::Shield),
        "finality" => Some(EngineCounterKind::Finality),
        "poison" => Some(EngineCounterKind::Poison),
        "experience" => Some(EngineCounterKind::Experience),
        "energy" => Some(EngineCounterKind::Energy),
        "rad" => Some(EngineCounterKind::Rad),
        _ => None,
    };
    if let Some(counter) = known {
        return Ok(counter);
    }
    CustomCounterKey::from_label(&lower)
        .map(EngineCounterKind::Custom)
        .ok_or(LoweringError::Unsupported("v2:counter:invalid-custom-name"))
}

/// Lower a bare [`v2::KeywordKind`] with no parameter into a static [`KeywordAbility`].
pub(crate) fn lower_keyword_kind_plain(kind: v2::KeywordKind) -> LowerResult<KeywordAbility> {
    match kind {
        v2::KeywordKind::Flying => Ok(KeywordAbility::Flying),
        v2::KeywordKind::FirstStrike => Ok(KeywordAbility::FirstStrike),
        v2::KeywordKind::DoubleStrike => Ok(KeywordAbility::DoubleStrike),
        v2::KeywordKind::LastStrike => Ok(KeywordAbility::LastStrike),
        v2::KeywordKind::TripleStrike => Ok(KeywordAbility::TripleStrike),
        v2::KeywordKind::Deathtouch => Ok(KeywordAbility::Deathtouch),
        v2::KeywordKind::Haste => Ok(KeywordAbility::Haste),
        v2::KeywordKind::Flanking => Ok(KeywordAbility::Flanking),
        v2::KeywordKind::Ingest => Ok(KeywordAbility::Ingest),
        v2::KeywordKind::BestInShow => Ok(KeywordAbility::BestInShow),
        v2::KeywordKind::Dethrone => Ok(KeywordAbility::Dethrone),
        v2::KeywordKind::Myriad => Ok(KeywordAbility::Myriad),
        v2::KeywordKind::Undaunted => Ok(KeywordAbility::Undaunted),
        v2::KeywordKind::Sunburst => Ok(KeywordAbility::Sunburst),
        v2::KeywordKind::Hexproof => Ok(KeywordAbility::Hexproof),
        v2::KeywordKind::Indestructible => Ok(KeywordAbility::Indestructible),
        v2::KeywordKind::Lifelink => Ok(KeywordAbility::Lifelink),
        v2::KeywordKind::Menace => Ok(KeywordAbility::Menace),
        v2::KeywordKind::Reach => Ok(KeywordAbility::Reach),
        v2::KeywordKind::Trample => Ok(KeywordAbility::Trample),
        v2::KeywordKind::Vigilance => Ok(KeywordAbility::Vigilance),
        v2::KeywordKind::Defender => Ok(KeywordAbility::Defender),
        v2::KeywordKind::Flash => Ok(KeywordAbility::Flash),
        v2::KeywordKind::Shroud => Ok(KeywordAbility::Shroud),
        v2::KeywordKind::Convoke => Ok(KeywordAbility::Convoke),
        v2::KeywordKind::Delve => Ok(KeywordAbility::Delve),
        v2::KeywordKind::Wither => Ok(KeywordAbility::Wither),
        v2::KeywordKind::Infect => Ok(KeywordAbility::Infect),
        v2::KeywordKind::Fear => Ok(KeywordAbility::Fear),
        v2::KeywordKind::Intimidate => Ok(KeywordAbility::Intimidate),
        v2::KeywordKind::Skulk => Ok(KeywordAbility::Skulk),
        v2::KeywordKind::Daunt => Ok(KeywordAbility::Daunt),
        v2::KeywordKind::Nimble => Ok(KeywordAbility::Nimble),
        v2::KeywordKind::AlphaStrike => Ok(KeywordAbility::AlphaStrike),
        v2::KeywordKind::ArtMenace => Ok(KeywordAbility::ArtMenace),
        v2::KeywordKind::Tantrum => Ok(KeywordAbility::Tantrum),
        v2::KeywordKind::Proliferatelink => Ok(KeywordAbility::Proliferatelink),
        v2::KeywordKind::Rangeling => Ok(KeywordAbility::Rangeling),
        v2::KeywordKind::Deworded => Ok(KeywordAbility::Deworded),
        v2::KeywordKind::Thoughtweft => Ok(KeywordAbility::Thoughtweft),
        v2::KeywordKind::Blurry => Ok(KeywordAbility::Blurry),
        v2::KeywordKind::Denimwalk => Ok(KeywordAbility::Denimwalk),
        v2::KeywordKind::BedtimeStory => Ok(KeywordAbility::BedtimeStory),
        v2::KeywordKind::Aggressive => Ok(KeywordAbility::Aggressive),
        v2::KeywordKind::Hope => Ok(KeywordAbility::Hope),
        v2::KeywordKind::Squirrellink => Ok(KeywordAbility::Squirrellink),
        v2::KeywordKind::Knightlifelink => Ok(KeywordAbility::Knightlifelink),
        v2::KeywordKind::Shadow => Ok(KeywordAbility::Shadow),
        v2::KeywordKind::Horsemanship => Ok(KeywordAbility::Horsemanship),
        v2::KeywordKind::Banding => Ok(KeywordAbility::Banding),
        v2::KeywordKind::Changeling => Ok(KeywordAbility::Changeling),
        v2::KeywordKind::Devoid => Ok(KeywordAbility::Devoid),
        v2::KeywordKind::SplitSecond => Ok(KeywordAbility::SplitSecond),
        v2::KeywordKind::Rebound => Ok(KeywordAbility::Rebound),
        v2::KeywordKind::Retrace => Ok(KeywordAbility::Retrace),
        v2::KeywordKind::Partner => Ok(KeywordAbility::Partner),
        v2::KeywordKind::FriendsForever => {
            Err(LoweringError::Unsupported("v2:keyword:friends-forever"))
        }
        v2::KeywordKind::Plainswalk => Ok(KeywordAbility::Plainswalk),
        v2::KeywordKind::Islandwalk => Ok(KeywordAbility::Islandwalk),
        v2::KeywordKind::Swampwalk => Ok(KeywordAbility::Swampwalk),
        v2::KeywordKind::Mountainwalk => Ok(KeywordAbility::Mountainwalk),
        v2::KeywordKind::Forestwalk => Ok(KeywordAbility::Forestwalk),
        v2::KeywordKind::Improvise => Ok(KeywordAbility::Improvise),
        v2::KeywordKind::JumpStart => Ok(KeywordAbility::JumpStart),
        v2::KeywordKind::Decayed => Ok(KeywordAbility::Decayed),
        v2::KeywordKind::Daybound => Ok(KeywordAbility::Daybound),
        v2::KeywordKind::Nightbound => Ok(KeywordAbility::Nightbound),
        v2::KeywordKind::Bargain => Ok(KeywordAbility::Bargain),
        v2::KeywordKind::StartYourEngines => Ok(KeywordAbility::StartYourEngines),
        v2::KeywordKind::Phasing => Ok(KeywordAbility::Phasing),
        v2::KeywordKind::UmbraArmor => Ok(KeywordAbility::UmbraArmor),
        v2::KeywordKind::ChooseABackground => Ok(KeywordAbility::ChooseABackground),
        v2::KeywordKind::DoctorsCompanion => Ok(KeywordAbility::DoctorsCompanion),
        v2::KeywordKind::Protection => Ok(KeywordAbility::AnyProtection),
        v2::KeywordKind::Landwalk => Ok(KeywordAbility::AnyLandwalk),
        _ => Err(LoweringError::Unsupported("v2:keyword:non-static")),
    }
}

/// Map a non-static [`v2::KeywordKind`] to its printed-text [`ObjectFilterFlags`] bit,
/// returning `None` when the engine has no matching printed-keyword filter flag.
#[must_use]
pub(crate) fn lower_non_static_keyword_flag(kind: v2::KeywordKind) -> Option<ObjectFilterFlags> {
    match kind {
        v2::KeywordKind::Toxic => Some(ObjectFilterFlags::HAS_TOXIC),
        v2::KeywordKind::Flashback => Some(ObjectFilterFlags::HAS_FLASHBACK),
        v2::KeywordKind::Cycling => Some(ObjectFilterFlags::HAS_CYCLING),
        v2::KeywordKind::Mutate => Some(ObjectFilterFlags::HAS_MUTATE),
        v2::KeywordKind::Foretell => Some(ObjectFilterFlags::HAS_FORETELL),
        v2::KeywordKind::Suspend => Some(ObjectFilterFlags::HAS_SUSPEND),
        v2::KeywordKind::Plot => Some(ObjectFilterFlags::HAS_PLOT),
        v2::KeywordKind::Madness => Some(ObjectFilterFlags::HAS_MADNESS),
        v2::KeywordKind::Miracle => Some(ObjectFilterFlags::HAS_MIRACLE),
        v2::KeywordKind::Dash => Some(ObjectFilterFlags::HAS_DASH),
        v2::KeywordKind::Blitz => Some(ObjectFilterFlags::HAS_BLITZ),
        v2::KeywordKind::Warp => Some(ObjectFilterFlags::HAS_WARP),
        v2::KeywordKind::Evoke => Some(ObjectFilterFlags::HAS_EVOKE),
        v2::KeywordKind::Awaken => Some(ObjectFilterFlags::HAS_AWAKEN),
        v2::KeywordKind::Freerunning => Some(ObjectFilterFlags::HAS_FREERUNNING),
        v2::KeywordKind::Prowl => Some(ObjectFilterFlags::HAS_PROWL),
        v2::KeywordKind::Bestow => Some(ObjectFilterFlags::HAS_BESTOW),
        v2::KeywordKind::Harmonize => Some(ObjectFilterFlags::HAS_HARMONIZE),
        v2::KeywordKind::Escape => Some(ObjectFilterFlags::HAS_ESCAPE),
        v2::KeywordKind::Offspring => Some(ObjectFilterFlags::HAS_OFFSPRING),
        _ => None,
    }
}

fn single_color_from_mask(mask: ast::ColorMask) -> Option<Color> {
    let set = lower_color_set(mask);
    if set.len() == 1 {
        set.into_iter().next()
    } else {
        None
    }
}

fn single_card_type_from_filter(f: &v2::ObjectFilter) -> Option<CardType> {
    let all = lower_card_type_set(f.all_types);
    let any = lower_card_type_set(f.any_types);
    if all.len() == 1 && any.is_empty() {
        all.into_iter().next()
    } else if any.len() == 1 && all.is_empty() {
        any.into_iter().next()
    } else {
        None
    }
}

fn has_only_basic_quality_fields(f: &v2::ObjectFilter) -> bool {
    f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.forbidden_colors.is_empty()
        && f.controller.is_none()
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

fn protection_from_color(color: Color) -> KeywordAbility {
    match color {
        Color::White => KeywordAbility::ProtectionFromWhite,
        Color::Blue => KeywordAbility::ProtectionFromBlue,
        Color::Black => KeywordAbility::ProtectionFromBlack,
        Color::Red => KeywordAbility::ProtectionFromRed,
        Color::Green => KeywordAbility::ProtectionFromGreen,
    }
}

/// Lower a [`v2::KeywordSpec`] into one or more static engine [`KeywordAbility`] values.
///
/// Multi-color protection (e.g. `"Protection from red and from blue"`, CR 702.16a) expands into
/// one `ProtectionFrom*` keyword per color bit.
pub(crate) fn lower_keyword_abilities(
    spec: &v2::KeywordSpec,
    ctx: &LowerCtx<'_>,
) -> LowerResult<Vec<KeywordAbility>> {
    match (&spec.kind, &spec.param) {
        (v2::KeywordKind::Protection, Some(param)) => {
            if let Ok(quals) = crate::v2_lowering::keywords::lower_protection_param(param, ctx) {
                return Ok(quals);
            }
        }
        (v2::KeywordKind::Hexproof, Some(param)) => {
            if let Ok(quals) = crate::v2_lowering::keywords::lower_hexproof_from_param(param, ctx) {
                return Ok(quals
                    .into_iter()
                    .map(KeywordAbility::HexproofFrom)
                    .collect());
            }
        }
        _ => {}
    }
    Ok(vec![lower_keyword_ability(spec, ctx)?])
}

/// Lower a [`v2::KeywordSpec`] into a static engine [`KeywordAbility`].
pub(crate) fn lower_keyword_ability(
    spec: &v2::KeywordSpec,
    ctx: &LowerCtx<'_>,
) -> LowerResult<KeywordAbility> {
    match (&spec.kind, &spec.param) {
        (kind, None) => lower_keyword_kind_plain(*kind),
        (v2::KeywordKind::Hexproof, Some(param)) => lower_hexproof_from(param, ctx),
        (v2::KeywordKind::Protection, Some(param)) => lower_protection_from(param, ctx),
        (v2::KeywordKind::Banding, Some(v2::KeywordParam::Filter(filter))) => {
            crate::v2_lowering::keywords::lower_bands_with_other_filter(filter, ctx)
                .map(KeywordAbility::BandsWithOther)
        }
        (v2::KeywordKind::Landwalk, Some(v2::KeywordParam::Filter(filter))) => {
            lower_landwalk_filter(filter)
        }
        (v2::KeywordKind::Bloodthirst, Some(v2::KeywordParam::Number(n))) => u8::try_from(*n)
            .ok()
            .filter(|&v| v > 0)
            .map(KeywordAbility::Bloodthirst)
            .ok_or(LoweringError::Unsupported("v2:keyword:parameterized")),
        (v2::KeywordKind::Modular, Some(v2::KeywordParam::Number(n))) => u8::try_from(*n)
            .ok()
            .filter(|&v| v > 0)
            .map(KeywordAbility::Modular)
            .ok_or(LoweringError::Unsupported("v2:keyword:parameterized")),
        (v2::KeywordKind::Rampage, Some(v2::KeywordParam::Number(n))) => u8::try_from(*n)
            .ok()
            .filter(|&v| v > 0)
            .map(KeywordAbility::Rampage)
            .ok_or(LoweringError::Unsupported("v2:keyword:parameterized")),
        (v2::KeywordKind::Devour, Some(v2::KeywordParam::Number(n))) => u8::try_from(*n)
            .ok()
            .filter(|&v| v > 0)
            .map(KeywordAbility::Devour)
            .ok_or(LoweringError::Unsupported("v2:keyword:parameterized")),
        _ => Err(LoweringError::Unsupported("v2:keyword:parameterized")),
    }
}

fn lower_hexproof_from(
    param: &v2::KeywordParam,
    ctx: &LowerCtx<'_>,
) -> LowerResult<KeywordAbility> {
    match param {
        v2::KeywordParam::Color(mask) => {
            let color = single_color_from_mask(*mask).ok_or(LoweringError::Unsupported(
                "v2:keyword:hexproof-multi-color",
            ))?;
            Ok(KeywordAbility::HexproofFrom(HexproofQuality::Color(color)))
        }
        v2::KeywordParam::Filter(f) => {
            if !has_only_basic_quality_fields(f) || !f.forbidden_subtypes.is_empty() {
                return Err(LoweringError::Unsupported("v2:keyword:hexproof-filter"));
            }
            if f.is_ability
                && f.all_types.is_empty()
                && f.any_types.is_empty()
                && f.subtypes.is_empty()
                && f.any_colors.is_empty()
                && f.color_arity.is_none()
            {
                return Ok(KeywordAbility::HexproofFrom(
                    HexproofQuality::ActivatedOrTriggeredAbility,
                ));
            }
            if let Some(arity) = f.color_arity
                && f.all_types.is_empty()
                && f.any_types.is_empty()
                && f.subtypes.is_empty()
                && f.any_colors.is_empty()
            {
                return match arity {
                    ast::ColorArity::Monocolored => {
                        Ok(KeywordAbility::HexproofFrom(HexproofQuality::Monocolored))
                    }
                    ast::ColorArity::Multicolored => {
                        Ok(KeywordAbility::HexproofFrom(HexproofQuality::Multicolored))
                    }
                    ast::ColorArity::Colorless | ast::ColorArity::Colored => Err(
                        LoweringError::Unsupported("v2:keyword:hexproof-color-arity"),
                    ),
                };
            }
            if !f.any_colors.is_empty()
                && f.all_types.is_empty()
                && f.any_types.is_empty()
                && f.subtypes.is_empty()
                && f.color_arity.is_none()
            {
                let color = single_color_from_mask(f.any_colors).ok_or(
                    LoweringError::Unsupported("v2:keyword:hexproof-multi-color"),
                )?;
                return Ok(KeywordAbility::HexproofFrom(HexproofQuality::Color(color)));
            }
            if f.subtypes.len() == 1
                && f.any_colors.is_empty()
                && f.color_arity.is_none()
                && f.all_types.is_empty()
                && f.any_types.is_empty()
            {
                let ct = ctx
                    .lookup_creature_type(&f.subtypes[0])
                    .ok_or(LoweringError::Unsupported("v2:keyword:hexproof-subtype"))?;
                return Ok(KeywordAbility::HexproofFrom(HexproofQuality::Subtype(ct)));
            }
            if f.subtypes.is_empty()
                && f.any_colors.is_empty()
                && f.color_arity.is_none()
                && let Some(ct) = single_card_type_from_filter(f)
            {
                return Ok(KeywordAbility::HexproofFrom(HexproofQuality::CardType(ct)));
            }
            Err(LoweringError::Unsupported("v2:keyword:hexproof-filter"))
        }
        v2::KeywordParam::ChosenColor => {
            Ok(KeywordAbility::HexproofFrom(HexproofQuality::ChosenColor))
        }
        _ => Err(LoweringError::Unsupported("v2:keyword:hexproof-param")),
    }
}

fn lower_protection_from(
    param: &v2::KeywordParam,
    ctx: &LowerCtx<'_>,
) -> LowerResult<KeywordAbility> {
    match param {
        v2::KeywordParam::Everything => Ok(KeywordAbility::ProtectionFrom(
            ProtectionFromQuality::Everything,
        )),
        v2::KeywordParam::Color(mask) => {
            let color = single_color_from_mask(*mask).ok_or(LoweringError::Unsupported(
                "v2:keyword:protection-multi-color",
            ))?;
            Ok(protection_from_color(color))
        }
        v2::KeywordParam::Filter(f) => {
            if !has_only_basic_quality_fields(f) {
                return Err(LoweringError::Unsupported("v2:keyword:protection-filter"));
            }
            if let Some(arity) = f.color_arity
                && f.all_types.is_empty()
                && f.any_types.is_empty()
                && f.subtypes.is_empty()
                && f.forbidden_subtypes.is_empty()
                && f.any_colors.is_empty()
            {
                return match arity {
                    ast::ColorArity::Multicolored => Ok(KeywordAbility::ProtectionFromMulticolored),
                    ast::ColorArity::Monocolored => Ok(KeywordAbility::ProtectionFrom(
                        ProtectionFromQuality::Monocolored,
                    )),
                    ast::ColorArity::Colorless => Ok(KeywordAbility::ProtectionFrom(
                        ProtectionFromQuality::Colorless,
                    )),
                    ast::ColorArity::Colored => {
                        Err(LoweringError::Unsupported("v2:keyword:protection-colored"))
                    }
                };
            }
            if !f.any_colors.is_empty()
                && f.all_types.is_empty()
                && f.any_types.is_empty()
                && f.subtypes.is_empty()
                && f.forbidden_subtypes.is_empty()
                && f.color_arity.is_none()
            {
                let color = single_color_from_mask(f.any_colors).ok_or(
                    LoweringError::Unsupported("v2:keyword:protection-multi-color"),
                )?;
                return Ok(protection_from_color(color));
            }
            let creatures_only = f.all_types == ast::CardTypeMask::CREATURE
                || f.any_types == ast::CardTypeMask::CREATURE;
            let no_other_types = (f.all_types.is_empty() && f.any_types.is_empty())
                || (creatures_only
                    && (f.all_types.0 | f.any_types.0) == ast::CardTypeMask::CREATURE.0);
            if f.subtypes.len() == 1
                && f.forbidden_subtypes.is_empty()
                && f.any_colors.is_empty()
                && f.color_arity.is_none()
                && no_other_types
            {
                let subtype = ctx
                    .lookup_creature_type(&f.subtypes[0])
                    .ok_or(LoweringError::Unsupported("v2:keyword:protection-subtype"))?;
                return Ok(KeywordAbility::ProtectionFromSubtype(SubtypeProtection {
                    subtype,
                    creatures_only,
                    exclude_subtype: false,
                }));
            }
            if f.forbidden_subtypes.len() == 1
                && f.subtypes.is_empty()
                && f.any_colors.is_empty()
                && f.color_arity.is_none()
                && no_other_types
            {
                let subtype = ctx
                    .lookup_creature_type(&f.forbidden_subtypes[0])
                    .ok_or(LoweringError::Unsupported("v2:keyword:protection-subtype"))?;
                return Ok(KeywordAbility::ProtectionFromSubtype(SubtypeProtection {
                    subtype,
                    creatures_only,
                    exclude_subtype: true,
                }));
            }
            if f.subtypes.is_empty()
                && f.forbidden_subtypes.is_empty()
                && f.any_colors.is_empty()
                && f.color_arity.is_none()
                && let Some(ct) = single_card_type_from_filter(f)
            {
                return Ok(KeywordAbility::ProtectionFrom(
                    ProtectionFromQuality::CardType(ct),
                ));
            }
            Err(LoweringError::Unsupported("v2:keyword:protection-filter"))
        }
        _ => Err(LoweringError::Unsupported("v2:keyword:protection-param")),
    }
}

fn lower_landwalk_filter(f: &v2::ObjectFilter) -> LowerResult<KeywordAbility> {
    if !f.forbidden_types.is_empty()
        || !f.forbidden_subtypes.is_empty()
        || !f.any_colors.is_empty()
        || !f.forbidden_colors.is_empty()
        || f.color_arity.is_some()
        || f.controller.is_some()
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
        return Err(LoweringError::Unsupported("v2:keyword:landwalk-filter"));
    }

    let types = f.all_types.0 | f.any_types.0;
    let is_land_or_empty = types == 0 || types == ast::CardTypeMask::LAND.0;
    let is_artifact_land = types == (ast::CardTypeMask::ARTIFACT.0 | ast::CardTypeMask::LAND.0);

    if is_artifact_land
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
    {
        return Ok(KeywordAbility::ArtifactLandwalk);
    }

    if !is_land_or_empty {
        return Err(LoweringError::Unsupported("v2:keyword:landwalk-types"));
    }

    if f.subtypes.is_empty() {
        if f.forbidden_supertypes == ast::SupertypeMask::BASIC && f.required_supertypes.is_empty() {
            return Ok(KeywordAbility::NonbasicLandwalk);
        }
        if f.required_supertypes == ast::SupertypeMask::LEGENDARY
            && f.forbidden_supertypes.is_empty()
        {
            return Ok(KeywordAbility::LegendaryLandwalk);
        }
        if f.required_supertypes == ast::SupertypeMask::SNOW && f.forbidden_supertypes.is_empty() {
            return Ok(KeywordAbility::SnowLandwalk);
        }
        return Err(LoweringError::Unsupported("v2:keyword:landwalk-supertype"));
    }

    if f.subtypes.len() == 1 && f.forbidden_supertypes.is_empty() {
        if f.required_supertypes.is_empty() && f.subtypes[0].eq_ignore_ascii_case("Desert") {
            return Ok(KeywordAbility::Desertwalk);
        }
        let Some(lt) = LowerCtx::lookup_land_type(&f.subtypes[0]) else {
            return Err(LoweringError::Unsupported("v2:keyword:landwalk-subtype"));
        };
        let snow = f.required_supertypes == ast::SupertypeMask::SNOW;
        if !snow && !f.required_supertypes.is_empty() {
            return Err(LoweringError::Unsupported("v2:keyword:landwalk-supertype"));
        }
        return match (snow, lt) {
            (false, spellwake_engine::land::LandType::Plains) => Ok(KeywordAbility::Plainswalk),
            (false, spellwake_engine::land::LandType::Island) => Ok(KeywordAbility::Islandwalk),
            (false, spellwake_engine::land::LandType::Swamp) => Ok(KeywordAbility::Swampwalk),
            (false, spellwake_engine::land::LandType::Mountain) => Ok(KeywordAbility::Mountainwalk),
            (false, spellwake_engine::land::LandType::Forest) => Ok(KeywordAbility::Forestwalk),
            (false, spellwake_engine::land::LandType::Desert) => Ok(KeywordAbility::Desertwalk),
            (true, spellwake_engine::land::LandType::Plains) => Ok(KeywordAbility::SnowPlainswalk),
            (true, spellwake_engine::land::LandType::Forest) => Ok(KeywordAbility::SnowForestwalk),
            (true, spellwake_engine::land::LandType::Swamp) => Ok(KeywordAbility::SnowSwampwalk),
            _ => Err(LoweringError::Unsupported("v2:keyword:landwalk-subtype")),
        };
    }

    Err(LoweringError::Unsupported("v2:keyword:landwalk-filter"))
}

fn is_controls_self_cond(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::Flag(v2::ConditionFlag::ControlsSelf) => true,
        v2::ConditionExpr::ControlsSubject {
            player: v2::PlayerRef::You,
            subject,
        } => matches!(subject.as_ref(), v2::SubjectRef::SelfObject),
        _ => false,
    }
}

fn is_source_tapped_cond(cond: &v2::ConditionExpr) -> bool {
    matches!(
        cond,
        v2::ConditionExpr::SubjectState {
            subject,
            state: v2::ObjectStateKind::Tapped,
        } if matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
    )
}

fn is_target_permanent_duration_subject(subject: &v2::SubjectRef) -> bool {
    matches!(
        subject,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
                | v2::AnaphoraRef::Them
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThatLand
                | v2::AnaphoraRef::ThatObject
                | v2::AnaphoraRef::ThatToken
                | v2::AnaphoraRef::ThoseCreatures
                | v2::AnaphoraRef::ThosePermanents
        ) | v2::SubjectRef::TargetObject { .. }
    )
}

/// Extract the permanent subject watched by a target-bound `ForAsLongAs` counter,
/// enchanted, or tapped condition, if `cond` has that shape.
pub(crate) fn for_as_long_as_target_subject(cond: &v2::ConditionExpr) -> Option<&v2::SubjectRef> {
    match cond {
        v2::ConditionExpr::Compare { lhs, op, rhs } => {
            if let v2::ValueExpr::CounterCount { subject, .. } = lhs.as_ref()
                && ((matches!(op, ast::CompareOp::Ge | ast::CompareOp::Eq)
                    && matches!(rhs.as_ref(), v2::ValueExpr::Const(1)))
                    || (matches!(op, ast::CompareOp::Gt)
                        && matches!(rhs.as_ref(), v2::ValueExpr::Const(0))))
            {
                return Some(subject.as_ref());
            }
            None
        }
        v2::ConditionExpr::SubjectCheck {
            subject,
            kind: v2::SubjectConditionKind::HasCounters(Some(_)),
        } => Some(subject.as_ref()),
        v2::ConditionExpr::SubjectState {
            subject,
            state: v2::ObjectStateKind::Enchanted | v2::ObjectStateKind::Tapped,
        } => Some(subject.as_ref()),
        v2::ConditionExpr::Not(inner) => match inner.as_ref() {
            v2::ConditionExpr::SubjectState {
                subject,
                state: v2::ObjectStateKind::Untapped,
            } => Some(subject.as_ref()),
            _ => None,
        },
        _ => None,
    }
}

/// Lower a [`v2::Duration`] into an engine [`ResolvedDuration`].
pub(crate) fn lower_duration(dur: &v2::Duration) -> LowerResult<ResolvedDuration> {
    match dur {
        v2::Duration::UntilEndOfTurn => Ok(ResolvedDuration::UntilEndOfTurn),
        v2::Duration::UntilEndOfCombat => Ok(ResolvedDuration::UntilEndOfCombat),
        v2::Duration::UntilYourNextTurn => Ok(ResolvedDuration::UntilControllerNextTurn),
        v2::Duration::UntilYourNextEndStep => Ok(ResolvedDuration::UntilControllerNextEndStep),
        v2::Duration::UntilYourNextUpkeep => Ok(ResolvedDuration::UntilControllerNextUpkeep),
        v2::Duration::UntilEndOfNextTurn => Ok(ResolvedDuration::ThroughControllerNextTurn),
        v2::Duration::UntilSourceLeaves => Ok(ResolvedDuration::WhileAbilitySourceOnBattlefield),
        v2::Duration::Permanent | v2::Duration::ForTheRestOfTheGame => {
            Ok(ResolvedDuration::NoStatedDuration)
        }
        v2::Duration::ForAsLongAs(cond) => {
            if is_controls_self_cond(cond) {
                return Ok(ResolvedDuration::WhileControllingAbilitySource);
            }
            if is_source_tapped_cond(cond) {
                return Ok(ResolvedDuration::WhileAbilitySourceTapped);
            }
            if let v2::ConditionExpr::And(a, b) = cond.as_ref()
                && ((is_controls_self_cond(a) && is_source_tapped_cond(b))
                    || (is_source_tapped_cond(a) && is_controls_self_cond(b)))
            {
                return Ok(ResolvedDuration::WhileControllingTappedAbilitySource);
            }
            if let v2::ConditionExpr::InZone { subject, zone } = cond.as_ref()
                && matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                && zone.zone == v2::ZoneKind::Battlefield
            {
                return Ok(ResolvedDuration::WhileAbilitySourceOnBattlefield);
            }
            if let v2::ConditionExpr::Compare { lhs, op, rhs } = cond.as_ref()
                && let v2::ValueExpr::CounterCount { subject, kind } = lhs.as_ref()
                && is_target_permanent_duration_subject(subject)
                && ((matches!(op, ast::CompareOp::Ge | ast::CompareOp::Eq)
                    && matches!(rhs.as_ref(), v2::ValueExpr::Const(1)))
                    || (matches!(op, ast::CompareOp::Gt)
                        && matches!(rhs.as_ref(), v2::ValueExpr::Const(0))))
            {
                return Ok(ResolvedDuration::WhileTargetHasCounter(lower_counter_kind(
                    kind,
                )?));
            }
            if let v2::ConditionExpr::SubjectCheck {
                subject,
                kind: v2::SubjectConditionKind::HasCounters(Some(kind)),
            } = cond.as_ref()
                && is_target_permanent_duration_subject(subject)
            {
                return Ok(ResolvedDuration::WhileTargetHasCounter(lower_counter_kind(
                    kind,
                )?));
            }
            if let v2::ConditionExpr::ControlsSubject {
                player: v2::PlayerRef::ThatPlayer,
                subject,
            } = cond.as_ref()
                && is_target_permanent_duration_subject(subject)
            {
                return Ok(ResolvedDuration::WhileTargetUnderCurrentControl);
            }
            if let v2::ConditionExpr::SubjectState {
                subject,
                state: v2::ObjectStateKind::Enchanted,
            } = cond.as_ref()
                && is_target_permanent_duration_subject(subject)
            {
                return Ok(ResolvedDuration::WhileTargetEnchanted);
            }
            if let v2::ConditionExpr::SubjectState {
                subject,
                state: v2::ObjectStateKind::Tapped,
            } = cond.as_ref()
                && is_target_permanent_duration_subject(subject)
            {
                return Ok(ResolvedDuration::WhileTargetTapped);
            }
            if let v2::ConditionExpr::Not(inner) = cond.as_ref()
                && let v2::ConditionExpr::SubjectState {
                    subject,
                    state: v2::ObjectStateKind::Untapped,
                } = inner.as_ref()
                && is_target_permanent_duration_subject(subject)
            {
                return Ok(ResolvedDuration::WhileTargetTapped);
            }
            if let v2::ConditionExpr::SubjectCheck {
                kind: v2::SubjectConditionKind::RemainsExiled,
                ..
            } = cond.as_ref()
            {
                return Ok(ResolvedDuration::WhileObjectInZone {
                    zone: SourceZoneFilter::Exile,
                    watched: None,
                });
            }
            if let v2::ConditionExpr::InZone { zone, .. } = cond.as_ref()
                && let Some(szf) = lower_duration_source_zone(*zone)
            {
                return Ok(ResolvedDuration::WhileObjectInZone {
                    zone: szf,
                    watched: None,
                });
            }
            if matches!(cond.as_ref(), v2::ConditionExpr::SubjectAttachedTo { .. })
                || matches!(
                    cond.as_ref(),
                    v2::ConditionExpr::SubjectMatches { filter, .. }
                        if filter
                            .predicates
                            .iter()
                            .any(|p| matches!(p, v2::FilterPredicate::AttachedTo(_)))
                )
            {
                return Ok(ResolvedDuration::WhileBound(
                    spellwake_engine::characteristics::ResolvedBoundDuration::WhileAttached {
                        attachment: None,
                    },
                ));
            }
            if matches!(
                cond.as_ref(),
                v2::ConditionExpr::PlayerCheck {
                    player: v2::PlayerRef::ThatPlayer
                        | v2::PlayerRef::TargetOpponent
                        | v2::PlayerRef::TargetPlayer,
                    kind: v2::PlayerConditionKind::IsMonarch,
                }
            ) {
                return Ok(ResolvedDuration::WhileBound(
                    spellwake_engine::characteristics::ResolvedBoundDuration::WhilePlayerIsMonarch {
                        player: None,
                    },
                ));
            }
            if let v2::ConditionExpr::Compare {
                lhs,
                op: ast::CompareOp::Ge | ast::CompareOp::Gt | ast::CompareOp::Eq,
                rhs,
            } = cond.as_ref()
                && let v2::ValueExpr::CounterCount { subject, kind } = lhs.as_ref()
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Player(
                        v2::PlayerRef::ThatPlayer
                            | v2::PlayerRef::TargetOpponent
                            | v2::PlayerRef::TargetPlayer
                    )
                )
                && matches!(rhs.as_ref(), v2::ValueExpr::Const(1))
            {
                let counter = lower_counter_kind(kind)?;
                return Ok(ResolvedDuration::WhilePlayerHasCounter {
                    player: None,
                    counter,
                });
            }
            if let v2::ConditionExpr::PlayerHasCounters {
                player:
                    v2::PlayerRef::ThatPlayer
                    | v2::PlayerRef::TargetOpponent
                    | v2::PlayerRef::TargetPlayer,
                kind,
                min_count: 1,
            } = cond.as_ref()
            {
                let counter = lower_counter_kind(kind)?;
                return Ok(ResolvedDuration::WhilePlayerHasCounter {
                    player: None,
                    counter,
                });
            }
            if let v2::ConditionExpr::SubjectState {
                state: v2::ObjectStateKind::Haunted,
                ..
            } = cond.as_ref()
            {
                return Ok(ResolvedDuration::WhileTargetHaunted);
            }
            Err(LoweringError::Unsupported("v2:duration:for-as-long-as"))
        }
        v2::Duration::Instant => Ok(ResolvedDuration::NoStatedDuration),
        v2::Duration::ForAsLongAsExiled => Ok(ResolvedDuration::WhileObjectInZone {
            zone: SourceZoneFilter::Exile,
            watched: None,
        }),
        v2::Duration::UntilNextTurnOf(v2::PlayerRef::You) => {
            Ok(ResolvedDuration::UntilControllerNextTurn)
        }
        v2::Duration::UntilEndOfPlayersNextTurn(v2::PlayerRef::You) => {
            Ok(ResolvedDuration::ThroughControllerNextTurn)
        }
        v2::Duration::UntilPlayersNextEndStep(v2::PlayerRef::You) => {
            Ok(ResolvedDuration::UntilControllerNextEndStep)
        }
        v2::Duration::UntilNextTurnOf(p) => {
            if let Some(sel) = lower_duration_player_selector_simple(*p) {
                Ok(ResolvedDuration::UntilPlayerSelectorNextTurn(Box::new(sel)))
            } else {
                Err(LoweringError::Unsupported("v2:duration:until-next-turn-of"))
            }
        }
        v2::Duration::UntilEndOfPlayersNextTurn(p) => {
            if let Some(sel) = lower_duration_player_selector_simple(*p) {
                Ok(ResolvedDuration::DuringPlayerSelectorNextTurn(Box::new(
                    sel,
                )))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:duration:until-end-of-players-next-turn",
                ))
            }
        }
        v2::Duration::UntilPlayersNextEndStep(_) => Err(LoweringError::Unsupported(
            "v2:duration:until-players-next-end-step",
        )),
        v2::Duration::DuringNextTurnOf(p) => {
            if let Some(sel) = lower_duration_player_selector_simple(*p) {
                Ok(ResolvedDuration::DuringPlayerSelectorNextTurn(Box::new(
                    sel,
                )))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:duration:during-next-turn-of",
                ))
            }
        }
        v2::Duration::UntilEndOfThatTurn => Err(LoweringError::Unsupported(
            "v2:duration:until-end-of-that-turn",
        )),
        v2::Duration::DuringThatCombat => {
            Err(LoweringError::Unsupported("v2:duration:during-that-combat"))
        }
        v2::Duration::UntilEndOfYourNextUpkeep => Ok(ResolvedDuration::UntilEndOfNextUpkeep {
            player: None,
            created_in_turn: None,
        }),
        v2::Duration::UntilPlayerCastsSpell { player, filter }
            if *player == v2::PlayerRef::AnyPlayer
                && filter.all_types.is_empty()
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
                && filter.zones.is_empty()
                && filter.combat.is_none()
                && filter.tapped.is_none()
                && filter.token.is_none()
                && filter.required_keywords.is_empty()
                && filter.forbidden_keywords.is_empty()
                && filter.stat_bounds.is_empty()
                && filter.flags.0 == 0
                && filter.predicates.is_empty() =>
        {
            Ok(ResolvedDuration::WhileBound(
                spellwake_engine::characteristics::ResolvedBoundDuration::UntilSpellCast {
                    card_types: lower_engine_type_mask(filter.any_types),
                },
            ))
        }
        v2::Duration::UntilEndOfTurnOrAnyPlayerRolls(value) => Ok(ResolvedDuration::WhileBound(
            spellwake_engine::characteristics::ResolvedBoundDuration::UntilEndOfTurnOrDieRoll {
                value: *value,
            },
        )),
        v2::Duration::UntilAPlayerPlaneswalks => Ok(ResolvedDuration::WhileBound(
            spellwake_engine::characteristics::ResolvedBoundDuration::UntilAPlayerPlaneswalks,
        )),
        v2::Duration::Perpetually => Ok(ResolvedDuration::Perpetually),
        v2::Duration::NextTimeCast { .. } => Ok(ResolvedDuration::WhileBound(
            spellwake_engine::characteristics::ResolvedBoundDuration::UntilNextCast,
        )),
        v2::Duration::ForTheRestOfTheMainGame => Ok(ResolvedDuration::RestOfGame),
        v2::Duration::UntilSourceUnattached => Ok(ResolvedDuration::WhileBound(
            spellwake_engine::characteristics::ResolvedBoundDuration::WhileSourceAttached {
                source: None,
            },
        )),
        v2::Duration::UntilSourceLeavesOrRansomPaid => Ok(ResolvedDuration::WhileBound(
            spellwake_engine::characteristics::ResolvedBoundDuration::UntilSourceLeavesOrRansomPaid {
                source: None,
            },
        )),
        v2::Duration::UntilTurnedFaceDown(_)
        | v2::Duration::UntilPlayerCastsSpell { .. }
        | v2::Duration::UntilRollAtMostWhileVisitingAttractions { .. }
        | v2::Duration::UntilSourceFinishesResolving
        | v2::Duration::WhileSpellIsResolving(_)
        | v2::Duration::DuringNextCombatOf(_)
        | v2::Duration::DuringAnyTurnWhenCondition(_)
        | v2::Duration::WhileRemainsOnTopOfLibrary(_)
        | v2::Duration::RestOfDraftRound => {
            Err(LoweringError::Unsupported("v2:stage4c:duration"))
        }
    }
}

/// Lower a [`v2::Duration`] into an engine [`ResolvedDuration`] with context access for
/// general world-evaluable `ForAsLongAs(cond)` (`ResolvedDuration::WhileCondition`).
pub(crate) fn lower_duration_with_ctx(
    dur: &v2::Duration,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolvedDuration> {
    // Inside a per-player loop (`ForEachPlayerQuery`), "that player's next turn" refers
    // to `ResolvingPlayer::LoopPlayer`, NOT `UniqueRelatedPlayer` (which `lower_duration`
    // otherwise selects for non-loop contexts).
    if ctx.in_loop_player {
        match dur {
            v2::Duration::DuringNextTurnOf(v2::PlayerRef::ThatPlayer)
            | v2::Duration::UntilEndOfPlayersNextTurn(v2::PlayerRef::ThatPlayer) => {
                return Ok(ResolvedDuration::DuringPlayerSelectorNextTurn(Box::new(
                    PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer),
                )));
            }
            v2::Duration::UntilNextTurnOf(v2::PlayerRef::ThatPlayer) => {
                return Ok(ResolvedDuration::UntilPlayerSelectorNextTurn(Box::new(
                    PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer),
                )));
            }
            _ => {}
        }
    }
    match lower_duration(dur) {
        Ok(resolved) => Ok(resolved),
        Err(LoweringError::Unsupported("v2:duration:for-as-long-as")) => {
            if let v2::Duration::ForAsLongAs(cond) = dur {
                let rc = crate::v2_lowering::condition::lower_resolution_condition(cond, ctx)?;
                let ok = if ctx.in_trigger {
                    rc.left.is_trigger_world_evaluable() && rc.right.is_trigger_world_evaluable()
                } else {
                    rc.left.is_world_evaluable() && rc.right.is_world_evaluable()
                };
                if ok {
                    return Ok(ResolvedDuration::WhileCondition(Box::new(rc)));
                }
            }
            Err(LoweringError::Unsupported("v2:duration:for-as-long-as"))
        }
        Err(LoweringError::Unsupported("v2:duration:until-next-turn-of")) => {
            if matches!(
                dur,
                v2::Duration::UntilNextTurnOf(v2::PlayerRef::ThatPlayer)
            ) && let Some(rp) = ctx.last_player_target
            {
                return Ok(ResolvedDuration::UntilPlayerSelectorNextTurn(Box::new(
                    PlayerSelector::Resolving(rp),
                )));
            }
            Err(LoweringError::Unsupported("v2:duration:until-next-turn-of"))
        }
        Err(LoweringError::Unsupported("v2:duration:during-next-turn-of")) => {
            if matches!(
                dur,
                v2::Duration::DuringNextTurnOf(v2::PlayerRef::ThatPlayer)
            ) {
                if ctx.in_loop_player {
                    return Ok(ResolvedDuration::DuringPlayerSelectorNextTurn(Box::new(
                        PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer),
                    )));
                }
                if let Some(rp) = ctx.last_player_target {
                    return Ok(ResolvedDuration::DuringPlayerSelectorNextTurn(Box::new(
                        PlayerSelector::Resolving(rp),
                    )));
                }
            }
            Err(LoweringError::Unsupported(
                "v2:duration:during-next-turn-of",
            ))
        }
        Err(err) => Err(err),
    }
}

/// Lower a [`v2::Duration`] into an [`ImpulsePlayDuration`], with context for conditional turns.
pub(crate) fn lower_impulse_duration_with_ctx(
    dur: &v2::Duration,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ImpulsePlayDuration> {
    if let v2::Duration::DuringAnyTurnWhenCondition(cond) = dur {
        let engine_cond = super::condition::lower_condition_expr(cond, ctx)?;
        return Ok(ImpulsePlayDuration::WhileCondition(Box::new(engine_cond)));
    }
    lower_impulse_duration(dur)
}

/// Lower a [`v2::Duration`] into an [`ImpulsePlayDuration`].
pub(crate) fn lower_impulse_duration(dur: &v2::Duration) -> LowerResult<ImpulsePlayDuration> {
    match dur {
        v2::Duration::UntilEndOfTurn | v2::Duration::Instant => Ok(ImpulsePlayDuration::ThisTurn),
        v2::Duration::UntilEndOfNextTurn
        | v2::Duration::UntilEndOfPlayersNextTurn(v2::PlayerRef::You) => {
            Ok(ImpulsePlayDuration::UntilEndOfNextTurn)
        }
        v2::Duration::UntilYourNextEndStep
        | v2::Duration::UntilPlayersNextEndStep(v2::PlayerRef::You) => {
            Ok(ImpulsePlayDuration::UntilNextEndStep)
        }
        v2::Duration::UntilYourNextUpkeep => Ok(ImpulsePlayDuration::UntilNextUpkeep),
        v2::Duration::ForAsLongAsExiled
        | v2::Duration::ForTheRestOfTheGame
        | v2::Duration::Permanent => Ok(ImpulsePlayDuration::WhileExiled),
        v2::Duration::UntilYourNextTurn => Ok(ImpulsePlayDuration::UntilControllerNextTurn),
        v2::Duration::UntilEndOfCombat => Err(LoweringError::Unsupported(
            "v2:impulse-duration:until-end-of-combat",
        )),
        v2::Duration::UntilSourceLeaves => Ok(ImpulsePlayDuration::WhileSourceOnBattlefield),
        v2::Duration::UntilNextTurnOf(_) => Err(LoweringError::Unsupported(
            "v2:impulse-duration:until-next-turn-of",
        )),
        v2::Duration::UntilEndOfPlayersNextTurn(_) => Err(LoweringError::Unsupported(
            "v2:impulse-duration:until-end-of-players-next-turn",
        )),
        v2::Duration::UntilPlayersNextEndStep(
            v2::PlayerRef::ThatPlayer | v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent,
        ) => Ok(ImpulsePlayDuration::UntilNextEndStep),
        v2::Duration::UntilPlayersNextEndStep(_) => Err(LoweringError::Unsupported(
            "v2:impulse-duration:until-players-next-end-step",
        )),
        v2::Duration::DuringNextTurnOf(v2::PlayerRef::You) => {
            Ok(ImpulsePlayDuration::DuringNextTurn)
        }
        v2::Duration::DuringNextTurnOf(_) => Err(LoweringError::Unsupported(
            "v2:impulse-duration:during-next-turn-of",
        )),
        v2::Duration::UntilEndOfThatTurn => Err(LoweringError::Unsupported(
            "v2:impulse-duration:until-end-of-that-turn",
        )),
        v2::Duration::DuringThatCombat => Err(LoweringError::Unsupported(
            "v2:impulse-duration:during-that-combat",
        )),
        v2::Duration::ForAsLongAs(cond) => {
            if is_controls_self_cond(cond) {
                return Ok(ImpulsePlayDuration::WhileSourceControlled);
            }
            match cond.as_ref() {
                v2::ConditionExpr::InZone { subject, zone }
                    if matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                        && zone.zone == v2::ZoneKind::Battlefield =>
                {
                    Ok(ImpulsePlayDuration::WhileSourceOnBattlefield)
                }
                v2::ConditionExpr::SubjectCheck {
                    subject,
                    kind: v2::SubjectConditionKind::RemainsExiled,
                } if matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::Them
                            | v2::AnaphoraRef::ThatCard
                            | v2::AnaphoraRef::ThoseCards
                            | v2::AnaphoraRef::TheExiledCard
                            | v2::AnaphoraRef::ExiledObject
                    )
                ) =>
                {
                    Ok(ImpulsePlayDuration::WhileExiled)
                }
                v2::ConditionExpr::InZone {
                    subject,
                    zone:
                        v2::ZoneRef {
                            zone: v2::ZoneKind::Exile,
                            owner: v2::ZoneOwner::Default | v2::ZoneOwner::Any | v2::ZoneOwner::All,
                        },
                } if matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::Them
                            | v2::AnaphoraRef::ThatCard
                            | v2::AnaphoraRef::ThoseCards
                            | v2::AnaphoraRef::TheExiledCard
                            | v2::AnaphoraRef::ExiledObject
                    )
                ) =>
                {
                    Ok(ImpulsePlayDuration::WhileExiled)
                }
                _ => Err(LoweringError::Unsupported(
                    "v2:impulse-duration:for-as-long-as",
                )),
            }
        }
        v2::Duration::UntilEndOfYourNextUpkeep => Ok(ImpulsePlayDuration::UntilNextUpkeep),
        v2::Duration::UntilTurnedFaceDown(_)
        | v2::Duration::UntilPlayerCastsSpell { .. }
        | v2::Duration::UntilRollAtMostWhileVisitingAttractions { .. }
        | v2::Duration::UntilEndOfTurnOrAnyPlayerRolls(_)
        | v2::Duration::UntilSourceFinishesResolving
        | v2::Duration::WhileSpellIsResolving(_)
        | v2::Duration::DuringNextCombatOf(_)
        | v2::Duration::DuringAnyTurnWhenCondition(_)
        | v2::Duration::WhileRemainsOnTopOfLibrary(_)
        | v2::Duration::RestOfDraftRound
        | v2::Duration::UntilAPlayerPlaneswalks
        | v2::Duration::Perpetually
        | v2::Duration::NextTimeCast { .. }
        | v2::Duration::ForTheRestOfTheMainGame
        | v2::Duration::UntilSourceLeavesOrRansomPaid
        | v2::Duration::UntilSourceUnattached => {
            Err(LoweringError::Unsupported("v2:stage4c:impulse-duration"))
        }
    }
}

/// Lower an [`ast::TurnStepAst`] into a delayed-trigger [`spellwake_engine::turn::StepTarget`],
/// supporting both concrete steps and generic main phase ("at the beginning of your next main phase").
#[must_use]
pub(crate) fn lower_step_target(step: ast::TurnStepAst) -> spellwake_engine::turn::StepTarget {
    match step {
        ast::TurnStepAst::MainPhase => spellwake_engine::turn::StepTarget::AnyMainPhase,
        other => spellwake_engine::turn::StepTarget::Exact(
            lower_step(other).expect("all non-MainPhase TurnStepAst variants lower to Step"),
        ),
    }
}

/// Lower an [`ast::TurnStepAst`] into a concrete engine [`Step`].
pub(crate) fn lower_step(step: ast::TurnStepAst) -> LowerResult<Step> {
    match step {
        ast::TurnStepAst::UntapStep => Ok(Step::Untap),
        ast::TurnStepAst::Upkeep => Ok(Step::Upkeep),
        ast::TurnStepAst::DrawStep => Ok(Step::Draw),
        ast::TurnStepAst::PrecombatMain => Ok(Step::PrecombatMain),
        ast::TurnStepAst::PostcombatMain => Ok(Step::PostcombatMain),
        ast::TurnStepAst::BeginningOfCombat => Ok(Step::BeginningCombat),
        ast::TurnStepAst::DeclareAttackers => Ok(Step::DeclareAttackers),
        ast::TurnStepAst::DeclareBlockers => Ok(Step::DeclareBlockers),
        ast::TurnStepAst::CombatDamage => Ok(Step::CombatDamage),
        ast::TurnStepAst::EndOfCombat => Ok(Step::EndCombat),
        ast::TurnStepAst::EndStep => Ok(Step::End),
        ast::TurnStepAst::CleanupStep => Ok(Step::Cleanup),
        ast::TurnStepAst::MainPhase => {
            Err(LoweringError::Unsupported("v2:step:generic-main-phase"))
        }
        ast::TurnStepAst::StartOfTurn => Ok(Step::Upkeep),
    }
}

/// Lower an [`ast::CompareOp`] into an engine [`Comparison`].
#[must_use]
pub(crate) fn lower_compare_op(op: ast::CompareOp) -> Comparison {
    match op {
        ast::CompareOp::Lt => Comparison::Less,
        ast::CompareOp::Le => Comparison::LessOrEqual,
        ast::CompareOp::Gt => Comparison::Greater,
        ast::CompareOp::Ge => Comparison::GreaterOrEqual,
        ast::CompareOp::Eq => Comparison::Equal,
    }
}

/// Lower a [`v2::PlayerRef`] into a single [`ResolvingPlayer`], registering target capabilities on `acc`.
pub(crate) fn lower_resolving_player(
    player: v2::PlayerRef,
    acc: &mut BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<ResolvingPlayer> {
    match player {
        v2::PlayerRef::You => Ok(ResolvingPlayer::Controller),
        v2::PlayerRef::TargetPlayer => {
            acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
            Ok(ResolvingPlayer::TargetPlayer)
        }
        v2::PlayerRef::TargetOpponent => {
            acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
            Ok(ResolvingPlayer::TargetPlayer)
        }
        v2::PlayerRef::EachPlayer
        | v2::PlayerRef::EachOpponent
        | v2::PlayerRef::EachOtherPlayer => {
            if ctx.in_loop_player {
                Ok(ResolvingPlayer::LoopPlayer)
            } else {
                Err(LoweringError::Unsupported("v2:player:group-as-single"))
            }
        }
        v2::PlayerRef::EachOtherOpponent => {
            Err(LoweringError::Unsupported("v2:player:each-other-opponent"))
        }
        v2::PlayerRef::ThatPlayer => {
            if ctx.in_loop_player {
                Ok(ResolvingPlayer::LoopPlayer)
            } else if let Some(PlayerSelector::Resolving(rp)) = &ctx.bindings.that_player_selector {
                Ok(*rp)
            } else if let Some(PlayerSelector::Bound(_)) = &ctx.bindings.that_player_selector {
                Ok(ResolvingPlayer::ChosenPlayer)
            } else if acc.target_set {
                match &acc.target {
                    BodyTarget::Player { .. } => Ok(ResolvingPlayer::TargetPlayer),
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield | TargetZone::BattlefieldOrAnyGraveyard,
                        ..
                    }
                    | BodyTarget::SpellOrPermanent { .. }
                    | BodyTarget::AnyTarget(_) => Ok(ResolvingPlayer::TargetController),
                    BodyTarget::Object {
                        zone:
                            TargetZone::OwnGraveyard
                            | TargetZone::OwnGraveyardOrExile { .. }
                            | TargetZone::AnyGraveyard { .. }
                            | TargetZone::Exile { .. }
                            | TargetZone::Ante,
                        ..
                    } => Ok(ResolvingPlayer::TargetOwner),
                    BodyTarget::Spell { .. } | BodyTarget::StackEntry(_) => {
                        Ok(ResolvingPlayer::TargetSpellController)
                    }
                    BodyTarget::MultiTarget(spec)
                        if spec.slots.len() == 1
                            && matches!(
                                spec.slots[0].max,
                                spellwake_engine::program::TargetBound::Fixed(1)
                            ) =>
                    {
                        match &spec.slots[0].kind {
                            spellwake_engine::program::SingleTargetKind::Player { .. }
                            | spellwake_engine::program::SingleTargetKind::PlayerFiltered(_) => {
                                Ok(ResolvingPlayer::TargetPlayer)
                            }
                            spellwake_engine::program::SingleTargetKind::AnyTarget(_)
                            | spellwake_engine::program::SingleTargetKind::Object {
                                zone:
                                    TargetZone::Battlefield | TargetZone::BattlefieldOrAnyGraveyard,
                                ..
                            }
                            | spellwake_engine::program::SingleTargetKind::SpellOrPermanent {
                                ..
                            } => Ok(ResolvingPlayer::TargetController),
                            spellwake_engine::program::SingleTargetKind::Object {
                                zone:
                                    TargetZone::OwnGraveyard
                                    | TargetZone::OwnGraveyardOrExile { .. }
                                    | TargetZone::AnyGraveyard { .. }
                                    | TargetZone::Exile { .. }
                                    | TargetZone::Ante,
                                ..
                            } => Ok(ResolvingPlayer::TargetOwner),
                            spellwake_engine::program::SingleTargetKind::Spell { .. }
                            | spellwake_engine::program::SingleTargetKind::StackEntry(_) => {
                                Ok(ResolvingPlayer::TargetSpellController)
                            }
                            _ => Err(LoweringError::Unsupported("v2:multi-target")),
                        }
                    }
                    BodyTarget::MultiTarget(_) => {
                        Err(LoweringError::Unsupported("v2:multi-target"))
                    }
                    BodyTarget::None
                    | BodyTarget::Object {
                        zone:
                            TargetZone::RecentlyDiscardedOrFromLibrary
                            | TargetZone::Stack
                            | TargetZone::Hand { .. },
                        ..
                    } => {
                        if ctx.in_trigger {
                            Ok(if ctx.trigger_has_participant {
                                ResolvingPlayer::UniqueRelatedPlayer
                            } else {
                                ResolvingPlayer::TriggerSubjectController
                            })
                        } else if let Some(rp) = ctx.last_player_target {
                            Ok(rp)
                        } else {
                            Err(LoweringError::Unsupported("v2:player:unbound-that-player"))
                        }
                    }
                }
            } else if ctx.in_trigger {
                Ok(if ctx.trigger_has_participant {
                    ResolvingPlayer::UniqueRelatedPlayer
                } else {
                    ResolvingPlayer::TriggerSubjectController
                })
            } else if let Some(rp) = ctx.last_player_target {
                Ok(rp)
            } else {
                Err(LoweringError::Unsupported("v2:player:unbound-that-player"))
            }
        }
        v2::PlayerRef::DefendingPlayer => Ok(ResolvingPlayer::DefendingPlayer),
        v2::PlayerRef::ActivePlayer | v2::PlayerRef::AttackingPlayer => {
            Ok(ResolvingPlayer::ActivePlayer)
        }
        v2::PlayerRef::EnchantedPlayer => Ok(ResolvingPlayer::EnchantedPlayer),
        v2::PlayerRef::ItsController | v2::PlayerRef::ThatObjectController => {
            if acc.target_set {
                match acc.target {
                    BodyTarget::Spell { .. } | BodyTarget::StackEntry(_) => {
                        return Ok(ResolvingPlayer::TargetSpellController);
                    }
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    }
                    | BodyTarget::SpellOrPermanent { .. }
                    | BodyTarget::AnyTarget(_) => {
                        return Ok(ResolvingPlayer::TargetController);
                    }
                    BodyTarget::Object {
                        zone:
                            TargetZone::OwnGraveyard
                            | TargetZone::OwnGraveyardOrExile { .. }
                            | TargetZone::AnyGraveyard { .. }
                            | TargetZone::Exile { .. }
                            | TargetZone::Ante,
                        ..
                    } => {
                        return Ok(ResolvingPlayer::TargetOwner);
                    }
                    _ => {}
                }
            }
            if ctx.in_trigger {
                Ok(ResolvingPlayer::TriggerSubjectController)
            } else if !ctx.is_spell_body
                && ctx.last_moved_binding.is_none()
                && matches!(player, v2::PlayerRef::ItsController)
            {
                Ok(ResolvingPlayer::SourceController)
            } else {
                Err(LoweringError::Unsupported(
                    "v2:player:unbound-object-controller",
                ))
            }
        }
        v2::PlayerRef::ThatSpellController => {
            if acc.target_set {
                match acc.target {
                    BodyTarget::Spell { .. } | BodyTarget::StackEntry(_) => {
                        return Ok(ResolvingPlayer::TargetSpellController);
                    }
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    }
                    | BodyTarget::SpellOrPermanent { .. }
                    | BodyTarget::AnyTarget(_) => {
                        return Ok(ResolvingPlayer::TargetController);
                    }
                    BodyTarget::Object {
                        zone:
                            TargetZone::OwnGraveyard
                            | TargetZone::OwnGraveyardOrExile { .. }
                            | TargetZone::AnyGraveyard { .. }
                            | TargetZone::Exile { .. }
                            | TargetZone::Ante,
                        ..
                    } => {
                        return Ok(ResolvingPlayer::TargetOwner);
                    }
                    _ => {}
                }
            }
            if ctx.in_trigger {
                Ok(ResolvingPlayer::TriggerSubjectController)
            } else if !acc.target_set {
                acc.register_target(
                    BodyTarget::Spell {
                        filter: spellwake_engine::program::SpellFilter::any(),
                        include_abilities: false,
                    },
                    v2::TargetCount::Exact(1),
                )?;
                Ok(ResolvingPlayer::TargetSpellController)
            } else {
                Err(LoweringError::Unsupported(
                    "v2:player:unbound-object-controller",
                ))
            }
        }
        v2::PlayerRef::ItsOwner => {
            if acc.target_set {
                match acc.target {
                    BodyTarget::Object {
                        zone:
                            TargetZone::Battlefield
                            | TargetZone::OwnGraveyard
                            | TargetZone::AnyGraveyard { .. }
                            | TargetZone::Exile { .. }
                            | TargetZone::Ante,
                        ..
                    }
                    | BodyTarget::Spell {
                        include_abilities: false,
                        ..
                    }
                    | BodyTarget::SpellOrPermanent { .. }
                    | BodyTarget::AnyTarget(_) => return Ok(ResolvingPlayer::TargetOwner),
                    _ => {}
                }
            }
            if ctx.in_trigger {
                Ok(ResolvingPlayer::TriggerSubjectOwner)
            } else {
                Err(LoweringError::Unsupported("v2:player:unbound-object-owner"))
            }
        }
        v2::PlayerRef::ChosenPlayer => Ok(ResolvingPlayer::ChosenPlayer),
        v2::PlayerRef::AnyOpponent => {
            acc.push(Instruction::PromptChoice(Box::new(
                spellwake_engine::toolbox::PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    domain: spellwake_engine::toolbox::PromptDomain::Players {
                        selector: PlayerSelector::Group(AffectedPlayers::EachOpponent),
                        min: 1,
                        max: 1,
                        random: false,
                        append_to: None,
                    },
                    category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                    bind_to: BindingId(0),
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: true,
                    option_branches: Vec::new(),
                },
            )));
            Ok(ResolvingPlayer::ChosenPlayer)
        }
        v2::PlayerRef::AnyPlayer => {
            acc.push(Instruction::PromptChoice(Box::new(
                spellwake_engine::toolbox::PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    domain: spellwake_engine::toolbox::PromptDomain::Players {
                        selector: PlayerSelector::Group(AffectedPlayers::EachPlayer),
                        min: 1,
                        max: 1,
                        random: false,
                        append_to: None,
                    },
                    category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                    bind_to: BindingId(0),
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: true,
                    option_branches: Vec::new(),
                },
            )));
            Ok(ResolvingPlayer::ChosenPlayer)
        }
        v2::PlayerRef::LowestLifePlayer => Err(LoweringError::Unsupported("v2:player:lowest-life")),
        v2::PlayerRef::ChallengeDeck(_) => Ok(ResolvingPlayer::ChallengeDeck),
        v2::PlayerRef::HighestLifePlayer => {
            Err(LoweringError::Unsupported("v2:player:highest-life"))
        }
        v2::PlayerRef::MostObjectsPlayer => {
            Err(LoweringError::Unsupported("v2:player:most-objects"))
        }
        v2::PlayerRef::SearchedLibraryPlayer => {
            Err(LoweringError::Unsupported("v2:player:searched-library"))
        }
        v2::PlayerRef::PlayerToYourRight
        | v2::PlayerRef::PlayerToYourLeft
        | v2::PlayerRef::PlayerToTheirRight
        | v2::PlayerRef::PlayerToTheirLeft
        | v2::PlayerRef::OpponentToYourRight
        | v2::PlayerRef::OpponentToYourLeft => {
            Err(LoweringError::Unsupported("v2:player:seating-order"))
        }
        v2::PlayerRef::HighBidder => Ok(ResolvingPlayer::ChosenPlayer),
        v2::PlayerRef::OpponentWithMostCardsInHand => {
            Err(LoweringError::Unsupported("v2:player:opponent-most-cards"))
        }
        v2::PlayerRef::OpponentWithMostLife => {
            Err(LoweringError::Unsupported("v2:player:opponent-most-life"))
        }
        v2::PlayerRef::TheVoter => {
            if ctx.in_loop_player {
                Ok(ResolvingPlayer::LoopPlayer)
            } else {
                Err(LoweringError::Unsupported("v2:player:the-voter"))
            }
        }
        v2::PlayerRef::FirstPlayer => {
            if ctx.in_trigger && ctx.trigger_has_participant {
                Ok(ResolvingPlayer::UniqueRelatedPlayer)
            } else {
                Err(LoweringError::Unsupported("v2:player:turn-order-ref"))
            }
        }
        v2::PlayerRef::SecondPlayer => {
            if ctx.last_player_target == Some(ResolvingPlayer::TargetPlayer)
                || (acc.target_set
                    && matches!(
                        acc.target,
                        BodyTarget::Player { .. } | BodyTarget::MultiTarget(_)
                    ))
            {
                Ok(ResolvingPlayer::TargetPlayer)
            } else {
                Err(LoweringError::Unsupported("v2:player:turn-order-ref"))
            }
        }
        v2::PlayerRef::StartingPlayer => {
            Err(LoweringError::Unsupported("v2:player:turn-order-ref"))
        }
        v2::PlayerRef::Monarch => Err(LoweringError::Unsupported("v2:player:monarch")),
        v2::PlayerRef::ItsControllersOpponents | v2::PlayerRef::ThatPlayersOpponents => Err(
            LoweringError::Unsupported("v2:player:other-players-opponents"),
        ),
        v2::PlayerRef::EachTeammate | v2::PlayerRef::EachPlayerOnYourTeam => {
            Err(LoweringError::Unsupported("v2:player:team-member"))
        }
        v2::PlayerRef::AnotherOpponent => {
            Err(LoweringError::Unsupported("v2:player:another-opponent"))
        }
        v2::PlayerRef::NextOpponentInTurnOrder => Err(LoweringError::Unsupported(
            "v2:player:next-opponent-in-turn-order",
        )),
        v2::PlayerRef::PlayerWhoseTurnItIs => Ok(ResolvingPlayer::ActivePlayer),
        v2::PlayerRef::EachDefendingPlayer => {
            Err(LoweringError::Unsupported("v2:player:group-as-single"))
        }
        v2::PlayerRef::TargetSpellController => {
            if acc.target_set
                && matches!(
                    acc.target,
                    BodyTarget::Spell { .. } | BodyTarget::StackEntry(_)
                )
                || ctx.has_spell_target
            {
                Ok(ResolvingPlayer::TargetSpellController)
            } else if ctx.in_trigger && ctx.trigger_is_spell_cast {
                Ok(ResolvingPlayer::TriggerSubjectController)
            } else {
                acc.register_target(
                    BodyTarget::Spell {
                        filter: spellwake_engine::program::SpellFilter::any(),
                        include_abilities: false,
                    },
                    v2::TargetCount::Exact(1),
                )?;
                Ok(ResolvingPlayer::TargetSpellController)
            }
        }
        v2::PlayerRef::Targeted {
            scope,
            count: count @ (v2::PlayerTargetCount::One | v2::PlayerTargetCount::UpToOne),
            filter: v2::PlayerTargetFilter::Any,
        } => {
            let target = match scope {
                v2::PlayerTargetScope::AnyPlayer => BodyTarget::SINGLE_PLAYER,
                v2::PlayerTargetScope::Opponent => BodyTarget::SINGLE_OPPONENT,
            };
            let tc = match count {
                v2::PlayerTargetCount::One => v2::TargetCount::Exact(1),
                v2::PlayerTargetCount::UpToOne => v2::TargetCount::UpTo(1),
                _ => unreachable!(),
            };
            acc.register_target(target, tc)?;
            Ok(ResolvingPlayer::TargetPlayer)
        }
        v2::PlayerRef::Targeted {
            scope: v2::PlayerTargetScope::Opponent,
            count: count @ (v2::PlayerTargetCount::One | v2::PlayerTargetCount::UpToOne),
            filter: v2::PlayerTargetFilter::WhoseTurnItIs,
        } if !acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)) => {
            let bind = alloc_player_target_binding(acc);
            let min = match count {
                v2::PlayerTargetCount::One => TargetBound::Fixed(1),
                v2::PlayerTargetCount::UpToOne => TargetBound::Fixed(0),
                _ => unreachable!(),
            };
            acc.register_multi_slot(TargetSlotSpec::new(
                SingleTargetKind::PlayerFiltered(
                    spellwake_engine::program::PlayerTargetFilter::OpponentWhoseTurnItIs,
                ),
                min,
                TargetBound::Fixed(1),
                bind,
            ))?;
            Ok(ResolvingPlayer::TargetPlayer)
        }
        v2::PlayerRef::Targeted {
            scope: _,
            count: count @ (v2::PlayerTargetCount::One | v2::PlayerTargetCount::UpToOne),
            filter: v2::PlayerTargetFilter::OtherThanThatPlayer,
        } if !acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)) => {
            let bind = alloc_player_target_binding(acc);
            let min = match count {
                v2::PlayerTargetCount::One => TargetBound::Fixed(1),
                v2::PlayerTargetCount::UpToOne => TargetBound::Fixed(0),
                _ => unreachable!(),
            };
            acc.register_multi_slot(TargetSlotSpec::new(
                SingleTargetKind::PlayerFiltered(
                    spellwake_engine::program::PlayerTargetFilter::ExcludeRelated,
                ),
                min,
                TargetBound::Fixed(1),
                bind,
            ))?;
            Ok(ResolvingPlayer::TargetPlayer)
        }
        v2::PlayerRef::OtherChosenPlayer if ctx.in_trigger && ctx.trigger_has_participant => {
            Ok(ResolvingPlayer::UniqueRelatedPlayer)
        }
        v2::PlayerRef::PersonOutsideTheGame | v2::PlayerRef::ChosenPersonOutsideTheGame => {
            ctx.require_tabletop_honor_system()?;
            Ok(ResolvingPlayer::PersonOutsideTheGame)
        }
        v2::PlayerRef::UnGamePlayer { targeted: true, .. } => {
            ctx.require_tabletop_honor_system()?;
            lower_resolving_player(v2::PlayerRef::TargetPlayer, acc, ctx)
        }
        v2::PlayerRef::OtherChosenPlayer
        | v2::PlayerRef::NotedPlayer
        | v2::PlayerRef::AnyOtherPlayer
        | v2::PlayerRef::NextPlayerInChosenDirection
        | v2::PlayerRef::TiedPlayers
        | v2::PlayerRef::EachPlayerWithFewest
        | v2::PlayerRef::EachPlayerWithHighest
        | v2::PlayerRef::EachPlayerNotLowest
        | v2::PlayerRef::Targeted { .. }
        | v2::PlayerRef::ThosePlayers
        | v2::PlayerRef::ThoseOpponents
        | v2::PlayerRef::ExilerOfIt
        | v2::PlayerRef::YourTeam
        | v2::PlayerRef::SubgameWinner
        | v2::PlayerRef::EachSubgameNonWinner
        | v2::PlayerRef::SubgameNonWinner
        | v2::PlayerRef::ExiledCardOwner
        | v2::PlayerRef::PlayerWithLowestDieResult
        | v2::PlayerRef::TargetPlayersTeam
        | v2::PlayerRef::ThatPlayersTeammates
        | v2::PlayerRef::UnGamePlayer {
            targeted: false, ..
        }
        | v2::PlayerRef::StonedPlayers => Err(LoweringError::Unsupported("v2:stage4c:player-ref")),
    }
}

fn alloc_player_target_binding(acc: &BodyAcc) -> spellwake_engine::toolbox::BindingId {
    let used = if let BodyTarget::MultiTarget(spec) = &acc.target {
        spec.slots.len() as u16
    } else {
        0
    };
    spellwake_engine::toolbox::BindingId(61_000u16.saturating_add(used))
}

fn find_multi_target_player_slot(acc: &BodyAcc) -> Option<spellwake_engine::toolbox::BindingId> {
    if let BodyTarget::MultiTarget(spec) = &acc.target {
        spec.slots.iter().rev().find_map(|s| {
            matches!(
                s.kind,
                spellwake_engine::program::SingleTargetKind::Player { .. }
                    | spellwake_engine::program::SingleTargetKind::PlayerFiltered(_)
            )
            .then_some(s.bind_to)
        })
    } else {
        None
    }
}

/// Lower a [`v2::PlayerRef`] into [`AffectedPlayers`], registering target capabilities on `acc`.
pub(crate) fn lower_affected_players(
    player: v2::PlayerRef,
    acc: &mut BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<AffectedPlayers> {
    match player {
        v2::PlayerRef::EachPlayer => Ok(AffectedPlayers::EachPlayer),
        v2::PlayerRef::EachOpponent => Ok(AffectedPlayers::EachOpponent),
        v2::PlayerRef::EachOtherPlayer => Ok(AffectedPlayers::EachOtherPlayer),
        v2::PlayerRef::YourTeam => Ok(AffectedPlayers::YourTeam),
        v2::PlayerRef::StonedPlayers => Ok(AffectedPlayers::StonedPlayers),
        v2::PlayerRef::ChallengeDeck(
            v2::ChallengeDeckPlayer::Heroes | v2::ChallengeDeckPlayer::EachHero,
        ) => Ok(AffectedPlayers::OpponentsOf(ResolvingPlayer::ChallengeDeck)),
        v2::PlayerRef::ItsControllersOpponents => Ok(AffectedPlayers::OpponentsOf(
            lower_resolving_player(v2::PlayerRef::ItsController, acc, ctx)?,
        )),
        v2::PlayerRef::ThatPlayersOpponents => Ok(AffectedPlayers::OpponentsOf(
            lower_resolving_player(v2::PlayerRef::ThatPlayer, acc, ctx)?,
        )),
        v2::PlayerRef::Targeted {
            scope,
            count: count @ (v2::PlayerTargetCount::One | v2::PlayerTargetCount::UpToOne),
            filter: v2::PlayerTargetFilter::Any,
        } if acc.target_set => {
            let bind = alloc_player_target_binding(acc);
            let min = if count == v2::PlayerTargetCount::One {
                spellwake_engine::program::TargetBound::Fixed(1)
            } else {
                spellwake_engine::program::TargetBound::Fixed(0)
            };
            acc.register_multi_slot(spellwake_engine::program::TargetSlotSpec::new(
                spellwake_engine::program::SingleTargetKind::Player {
                    opponents_only: scope == v2::PlayerTargetScope::Opponent,
                },
                min,
                spellwake_engine::program::TargetBound::Fixed(1),
                bind,
            ))?;
            Ok(AffectedPlayers::BoundSlot(bind))
        }
        v2::PlayerRef::Targeted {
            scope,
            count: v2::PlayerTargetCount::AnyNumber,
            filter: v2::PlayerTargetFilter::Any,
        } => {
            let bind = alloc_player_target_binding(acc);
            acc.register_any_number_of_target_players_slot(
                scope == v2::PlayerTargetScope::Opponent,
                bind,
            )?;
            Ok(AffectedPlayers::BoundSlot(bind))
        }
        v2::PlayerRef::Targeted {
            scope: v2::PlayerTargetScope::AnyPlayer,
            count: v2::PlayerTargetCount::AnyNumber,
            filter: v2::PlayerTargetFilter::OtherThanThatPlayer,
        } => {
            let bind = alloc_player_target_binding(acc);
            acc.register_filtered_player_slot(
                spellwake_engine::program::PlayerTargetFilter::ExcludeRelated,
                spellwake_engine::program::TargetBound::Fixed(0),
                spellwake_engine::program::TargetBound::AnyNumber,
                bind,
            )?;
            Ok(AffectedPlayers::BoundSlot(bind))
        }
        v2::PlayerRef::Targeted {
            scope: v2::PlayerTargetScope::Opponent,
            count: count @ (v2::PlayerTargetCount::One | v2::PlayerTargetCount::UpToOne),
            filter: v2::PlayerTargetFilter::WhoseTurnItIs,
        } => {
            let bind = alloc_player_target_binding(acc);
            let min = if count == v2::PlayerTargetCount::One {
                spellwake_engine::program::TargetBound::Fixed(1)
            } else {
                spellwake_engine::program::TargetBound::Fixed(0)
            };
            acc.register_filtered_player_slot(
                spellwake_engine::program::PlayerTargetFilter::OpponentWhoseTurnItIs,
                min,
                spellwake_engine::program::TargetBound::Fixed(1),
                bind,
            )?;
            Ok(AffectedPlayers::BoundSlot(bind))
        }
        v2::PlayerRef::ThosePlayers | v2::PlayerRef::ThoseOpponents => {
            if let Some(slot) = find_multi_target_player_slot(acc) {
                Ok(AffectedPlayers::BoundSlot(slot))
            } else if let Some(group) = ctx.bindings.last_revealed_player_group
                && (matches!(player, v2::PlayerRef::ThosePlayers)
                    || group == AffectedPlayers::EachOpponent)
            {
                Ok(group)
            } else {
                Err(LoweringError::Unsupported("v2:stage4c:player-ref"))
            }
        }
        v2::PlayerRef::ThatPlayer
            if !ctx.in_loop_player
                && let Some(PlayerSelector::Bound(slot)) = &ctx.bindings.that_player_selector =>
        {
            Ok(AffectedPlayers::BoundSlot(*slot))
        }
        v2::PlayerRef::EachOtherOpponent => {
            Err(LoweringError::Unsupported("v2:player:each-other-opponent"))
        }
        other => Ok(AffectedPlayers::One(lower_resolving_player(
            other, acc, ctx,
        )?)),
    }
}

/// Lower a [`v2::PlayerRef`] into a composable [`PlayerSelector`].
pub(crate) fn lower_player_ref(
    player: v2::PlayerRef,
    acc: &mut BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<PlayerSelector> {
    match player {
        v2::PlayerRef::EachPlayer => Ok(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
        v2::PlayerRef::EachOpponent => Ok(PlayerSelector::Group(AffectedPlayers::EachOpponent)),
        v2::PlayerRef::EachOtherPlayer => {
            Ok(PlayerSelector::Group(AffectedPlayers::EachOtherPlayer))
        }
        v2::PlayerRef::StonedPlayers => Ok(PlayerSelector::Group(AffectedPlayers::StonedPlayers)),
        v2::PlayerRef::EachDefendingPlayer => Ok(PlayerSelector::EachDefendingPlayer),
        v2::PlayerRef::ThatPlayer if ctx.bindings.that_player_selector.is_some() => Ok(ctx
            .bindings
            .that_player_selector
            .clone()
            .expect("checked is_some")),
        v2::PlayerRef::PlayerToYourRight | v2::PlayerRef::OpponentToYourRight => {
            Ok(PlayerSelector::SeatingNeighbor {
                base: Box::new(PlayerSelector::Resolving(ResolvingPlayer::Controller)),
                left: false,
            })
        }
        v2::PlayerRef::PlayerToYourLeft | v2::PlayerRef::OpponentToYourLeft => {
            Ok(PlayerSelector::SeatingNeighbor {
                base: Box::new(PlayerSelector::Resolving(ResolvingPlayer::Controller)),
                left: true,
            })
        }
        v2::PlayerRef::PlayerToTheirRight => {
            let base = if ctx.in_loop_player {
                PlayerSelector::Bound(BindingId::LOOP_PLAYER)
            } else {
                PlayerSelector::Resolving(ResolvingPlayer::Controller)
            };
            Ok(PlayerSelector::SeatingNeighbor {
                base: Box::new(base),
                left: false,
            })
        }
        v2::PlayerRef::PlayerToTheirLeft => {
            let base = if ctx.in_loop_player {
                PlayerSelector::Bound(BindingId::LOOP_PLAYER)
            } else {
                PlayerSelector::Resolving(ResolvingPlayer::Controller)
            };
            Ok(PlayerSelector::SeatingNeighbor {
                base: Box::new(base),
                left: true,
            })
        }
        v2::PlayerRef::FirstPlayer if ctx.bindings.first_player_binding.is_some() => Ok(
            PlayerSelector::Bound(ctx.bindings.first_player_binding.expect("checked above")),
        ),
        v2::PlayerRef::SecondPlayer if ctx.bindings.second_player_binding.is_some() => Ok(
            PlayerSelector::Bound(ctx.bindings.second_player_binding.expect("checked above")),
        ),
        v2::PlayerRef::SearchedLibraryPlayer => {
            Ok(PlayerSelector::Bound(BindingId::SEARCHED_LIBRARY_PLAYERS))
        }
        v2::PlayerRef::LowestLifePlayer => Ok(PlayerSelector::StatExtremum {
            base: Box::new(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
            stat: spellwake_engine::toolbox::PlayerExtremumStat::LifeTotal,
            highest: false,
        }),
        v2::PlayerRef::HighestLifePlayer => Ok(PlayerSelector::StatExtremum {
            base: Box::new(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
            stat: spellwake_engine::toolbox::PlayerExtremumStat::LifeTotal,
            highest: true,
        }),
        v2::PlayerRef::OpponentWithMostLife => Ok(PlayerSelector::StatExtremum {
            base: Box::new(PlayerSelector::Group(AffectedPlayers::EachOpponent)),
            stat: spellwake_engine::toolbox::PlayerExtremumStat::LifeTotal,
            highest: true,
        }),
        v2::PlayerRef::OpponentWithMostCardsInHand => Ok(PlayerSelector::StatExtremum {
            base: Box::new(PlayerSelector::Group(AffectedPlayers::EachOpponent)),
            stat: spellwake_engine::toolbox::PlayerExtremumStat::CardsInHand,
            highest: true,
        }),
        v2::PlayerRef::MostObjectsPlayer | v2::PlayerRef::EachPlayerWithHighest => {
            if let Some(stat) = ctx.extremum_player_stat.clone() {
                Ok(PlayerSelector::StatExtremum {
                    base: Box::new(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
                    stat,
                    highest: true,
                })
            } else {
                Err(LoweringError::Unsupported("v2:player:most-objects"))
            }
        }
        v2::PlayerRef::EachOtherOpponent => {
            if (ctx.in_trigger && ctx.trigger_has_participant)
                || (acc.target_set && matches!(acc.target, BodyTarget::Player { .. }))
            {
                Ok(PlayerSelector::EachOtherOpponent)
            } else {
                Err(LoweringError::Unsupported("v2:player:each-other-opponent"))
            }
        }
        v2::PlayerRef::EachTeammate => Ok(PlayerSelector::TeamMembers {
            include_self: false,
        }),
        v2::PlayerRef::EachPlayerOnYourTeam | v2::PlayerRef::YourTeam => {
            Ok(PlayerSelector::TeamMembers { include_self: true })
        }
        v2::PlayerRef::ItsControllersOpponents => {
            Ok(PlayerSelector::Group(AffectedPlayers::OpponentsOf(
                lower_resolving_player(v2::PlayerRef::ItsController, acc, ctx)?,
            )))
        }
        v2::PlayerRef::ThatPlayersOpponents => {
            Ok(PlayerSelector::Group(AffectedPlayers::OpponentsOf(
                lower_resolving_player(v2::PlayerRef::ThatPlayer, acc, ctx)?,
            )))
        }
        v2::PlayerRef::PlayerWithLowestDieResult => Ok(PlayerSelector::StatExtremum {
            base: Box::new(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
            stat: spellwake_engine::toolbox::PlayerExtremumStat::LastDieRoll,
            highest: false,
        }),
        v2::PlayerRef::Targeted {
            scope,
            count: count @ (v2::PlayerTargetCount::One | v2::PlayerTargetCount::UpToOne),
            filter: v2::PlayerTargetFilter::Any,
        } if acc.target_set => {
            let bind = alloc_player_target_binding(acc);
            let min = if count == v2::PlayerTargetCount::One {
                spellwake_engine::program::TargetBound::Fixed(1)
            } else {
                spellwake_engine::program::TargetBound::Fixed(0)
            };
            acc.register_multi_slot(spellwake_engine::program::TargetSlotSpec::new(
                spellwake_engine::program::SingleTargetKind::Player {
                    opponents_only: scope == v2::PlayerTargetScope::Opponent,
                },
                min,
                spellwake_engine::program::TargetBound::Fixed(1),
                bind,
            ))?;
            Ok(PlayerSelector::Bound(bind))
        }
        v2::PlayerRef::Targeted {
            scope,
            count: v2::PlayerTargetCount::AnyNumber,
            filter: v2::PlayerTargetFilter::Any,
        } => {
            let bind = alloc_player_target_binding(acc);
            acc.register_any_number_of_target_players_slot(
                scope == v2::PlayerTargetScope::Opponent,
                bind,
            )?;
            Ok(PlayerSelector::Bound(bind))
        }
        v2::PlayerRef::Targeted {
            scope: v2::PlayerTargetScope::AnyPlayer,
            count: v2::PlayerTargetCount::AnyNumber,
            filter: v2::PlayerTargetFilter::OtherThanThatPlayer,
        } => {
            let bind = alloc_player_target_binding(acc);
            acc.register_filtered_player_slot(
                spellwake_engine::program::PlayerTargetFilter::ExcludeRelated,
                spellwake_engine::program::TargetBound::Fixed(0),
                spellwake_engine::program::TargetBound::AnyNumber,
                bind,
            )?;
            Ok(PlayerSelector::Bound(bind))
        }
        v2::PlayerRef::Targeted {
            scope: v2::PlayerTargetScope::Opponent,
            count: count @ (v2::PlayerTargetCount::One | v2::PlayerTargetCount::UpToOne),
            filter: v2::PlayerTargetFilter::WhoseTurnItIs,
        } => {
            let bind = alloc_player_target_binding(acc);
            let min = if count == v2::PlayerTargetCount::One {
                spellwake_engine::program::TargetBound::Fixed(1)
            } else {
                spellwake_engine::program::TargetBound::Fixed(0)
            };
            acc.register_filtered_player_slot(
                spellwake_engine::program::PlayerTargetFilter::OpponentWhoseTurnItIs,
                min,
                spellwake_engine::program::TargetBound::Fixed(1),
                bind,
            )?;
            Ok(PlayerSelector::Bound(bind))
        }
        v2::PlayerRef::Targeted {
            scope: v2::PlayerTargetScope::AnyPlayer,
            count: v2::PlayerTargetCount::YouAndAnother,
            filter: v2::PlayerTargetFilter::Any,
        } => {
            let bind = alloc_player_target_binding(acc);
            acc.register_filtered_player_slot(
                spellwake_engine::program::PlayerTargetFilter::ExcludeTriggerController,
                spellwake_engine::program::TargetBound::Fixed(1),
                spellwake_engine::program::TargetBound::Fixed(1),
                bind,
            )?;
            Ok(PlayerSelector::Union(vec![
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                PlayerSelector::Bound(bind),
            ]))
        }
        v2::PlayerRef::EachPlayerWithFewest if ctx.bindings.has_secret_number_choice => {
            Ok(PlayerSelector::Filtered {
                base: Box::new(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
                condition: Box::new(EngineConditionExpr::from_resolution(
                    spellwake_engine::program::ResolutionCondition {
                        left: EngineValueExpr::StateTrackInt(Box::new(
                            spellwake_engine::toolbox::StateTrackKeySpec {
                                scope: spellwake_engine::toolbox::StateTrackScope::Player(
                                    Box::new(PlayerSelector::Resolving(
                                        ResolvingPlayer::LoopPlayer,
                                    )),
                                ),
                                name: "secret_chose_unique_min".to_owned(),
                            },
                        )),
                        comparison: Comparison::GreaterOrEqual,
                        right: EngineValueExpr::literal(1),
                    },
                )),
            })
        }
        v2::PlayerRef::EachPlayerWithFewest => {
            Err(LoweringError::Unsupported("v2:stage4c:player-ref"))
        }
        v2::PlayerRef::SubgameWinner => Ok(PlayerSelector::SubgameWinners),
        v2::PlayerRef::EachSubgameNonWinner => Ok(PlayerSelector::SubgameNonWinners),
        v2::PlayerRef::ThatPlayersTeammates => {
            let base = lower_player_ref(v2::PlayerRef::ThatPlayer, acc, ctx)?;
            Ok(PlayerSelector::TeamMembersOf {
                base: Box::new(base),
                include_self: false,
            })
        }
        v2::PlayerRef::TargetPlayersTeam => {
            let base = lower_player_ref(v2::PlayerRef::TargetPlayer, acc, ctx)?;
            Ok(PlayerSelector::TeamMembersOf {
                base: Box::new(base),
                include_self: true,
            })
        }
        v2::PlayerRef::PersonOutsideTheGame | v2::PlayerRef::ChosenPersonOutsideTheGame => {
            ctx.require_tabletop_honor_system()?;
            Ok(PlayerSelector::Resolving(
                ResolvingPlayer::PersonOutsideTheGame,
            ))
        }
        v2::PlayerRef::UnGamePlayer {
            targeted: false, ..
        } => {
            ctx.require_tabletop_honor_system()?;
            Ok(PlayerSelector::TabletopUnGamePlayers)
        }
        v2::PlayerRef::UnGamePlayer { targeted: true, .. } => {
            ctx.require_tabletop_honor_system()?;
            lower_player_ref(v2::PlayerRef::TargetPlayer, acc, ctx)
        }
        v2::PlayerRef::ThosePlayers | v2::PlayerRef::ThoseOpponents => {
            if matches!(player, v2::PlayerRef::ThosePlayers)
                && ctx.bindings.those_players_secret_min_tied
            {
                Ok(PlayerSelector::Filtered {
                    base: Box::new(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
                    condition: Box::new(EngineConditionExpr::from_resolution(
                        spellwake_engine::program::ResolutionCondition {
                            left: EngineValueExpr::StateTrackInt(Box::new(
                                spellwake_engine::toolbox::StateTrackKeySpec {
                                    scope: spellwake_engine::toolbox::StateTrackScope::Player(
                                        Box::new(PlayerSelector::Resolving(
                                            ResolvingPlayer::LoopPlayer,
                                        )),
                                    ),
                                    name: "secret_chose_min".to_owned(),
                                },
                            )),
                            comparison: Comparison::GreaterOrEqual,
                            right: EngineValueExpr::literal(1),
                        },
                    )),
                })
            } else if let Some(slot) = find_multi_target_player_slot(acc) {
                Ok(PlayerSelector::Bound(slot))
            } else if let Some(group) = ctx.bindings.last_revealed_player_group
                && (matches!(player, v2::PlayerRef::ThosePlayers)
                    || group == AffectedPlayers::EachOpponent)
            {
                Ok(PlayerSelector::Group(group))
            } else {
                Err(LoweringError::Unsupported("v2:stage4c:player-ref"))
            }
        }
        v2::PlayerRef::ExilerOfIt => {
            if let Some(binding) = ctx.in_loop_object {
                return Ok(PlayerSelector::ExilersOf(Box::new(ObjectQuery::Bound(
                    binding,
                ))));
            }
            if let Some(binding) = ctx.last_moved_binding {
                return Ok(PlayerSelector::ExilersOf(Box::new(ObjectQuery::Bound(
                    binding,
                ))));
            }
            Err(LoweringError::Unsupported("v2:player-ref:exiler-of-it"))
        }
        v2::PlayerRef::ItsController | v2::PlayerRef::ThatObjectController => {
            if let Some(binding) = ctx.in_loop_object {
                return Ok(PlayerSelector::ControllersOf(Box::new(ObjectQuery::Bound(
                    binding,
                ))));
            }
            if acc.target_set
                && matches!(
                    acc.target,
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield
                            | TargetZone::OwnGraveyard
                            | TargetZone::AnyGraveyard { .. }
                            | TargetZone::Exile { .. }
                            | TargetZone::Ante,
                        ..
                    } | BodyTarget::Spell { .. }
                        | BodyTarget::StackEntry(_)
                        | BodyTarget::SpellOrPermanent { .. }
                        | BodyTarget::AnyTarget(_)
                )
            {
                return Ok(PlayerSelector::Resolving(lower_resolving_player(
                    player, acc, ctx,
                )?));
            }
            if let BodyTarget::MultiTarget(spec) = &acc.target
                && let Some(slot) = spec
                    .slots
                    .iter()
                    .rev()
                    .find(|s| !matches!(s.kind, SingleTargetKind::Player { .. }))
            {
                return Ok(PlayerSelector::ControllersOf(Box::new(ObjectQuery::Bound(
                    slot.bind_to,
                ))));
            }
            if let Some(binding) = ctx.last_moved_binding {
                return Ok(PlayerSelector::ControllersOf(Box::new(ObjectQuery::Bound(
                    binding,
                ))));
            }
            if player == v2::PlayerRef::ItsController && !ctx.is_spell_body && !ctx.in_trigger {
                return Ok(PlayerSelector::ControllersOf(Box::new(ObjectQuery::Source)));
            }
            Ok(PlayerSelector::Resolving(lower_resolving_player(
                player, acc, ctx,
            )?))
        }
        v2::PlayerRef::ItsOwner => {
            if let Some(binding) = ctx.in_loop_object {
                return Ok(PlayerSelector::OwnersOf(Box::new(ObjectQuery::Bound(
                    binding,
                ))));
            }
            if acc.target_set
                && matches!(
                    acc.target,
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield
                            | TargetZone::OwnGraveyard
                            | TargetZone::AnyGraveyard { .. }
                            | TargetZone::Exile { .. }
                            | TargetZone::Ante,
                        ..
                    } | BodyTarget::Spell {
                        include_abilities: false,
                        ..
                    } | BodyTarget::SpellOrPermanent { .. }
                        | BodyTarget::AnyTarget(_)
                )
            {
                return Ok(PlayerSelector::Resolving(lower_resolving_player(
                    player, acc, ctx,
                )?));
            }
            if let BodyTarget::MultiTarget(spec) = &acc.target
                && let Some(slot) = spec
                    .slots
                    .iter()
                    .rev()
                    .find(|s| !matches!(s.kind, SingleTargetKind::Player { .. }))
            {
                return Ok(PlayerSelector::OwnersOf(Box::new(ObjectQuery::Bound(
                    slot.bind_to,
                ))));
            }
            if let Some(binding) = ctx.last_moved_binding {
                return Ok(PlayerSelector::OwnersOf(Box::new(ObjectQuery::Bound(
                    binding,
                ))));
            }
            Ok(PlayerSelector::Resolving(lower_resolving_player(
                player, acc, ctx,
            )?))
        }
        v2::PlayerRef::ThatPlayer => {
            if !ctx.in_loop_player
                && let BodyTarget::MultiTarget(spec) = &acc.target
                && let Some(slot) = spec.slots.iter().rev().find(|s| {
                    matches!(
                        s.kind,
                        SingleTargetKind::Player { .. }
                            | SingleTargetKind::AnyTarget(_)
                            | SingleTargetKind::PermanentOrPlayer { .. }
                    )
                })
            {
                return Ok(PlayerSelector::Bound(slot.bind_to));
            }
            if let Ok(rp) = lower_resolving_player(player, acc, ctx) {
                return Ok(PlayerSelector::Resolving(rp));
            }
            if let Some(binding) = ctx.in_loop_object.or(ctx.last_moved_binding) {
                return Ok(PlayerSelector::ControllersOf(Box::new(ObjectQuery::Bound(
                    binding,
                ))));
            }
            Err(LoweringError::Unsupported("v2:player:unbound-that-player"))
        }
        other => Ok(PlayerSelector::Resolving(lower_resolving_player(
            other, acc, ctx,
        )?)),
    }
}

/// Lower a [`v2::PlayerRef`] in a pure expression/condition context without target registration.
pub(crate) fn lower_world_resolving_player(
    player: v2::PlayerRef,
    ctx: &LowerCtx<'_>,
) -> LowerResult<ResolvingPlayer> {
    match player {
        v2::PlayerRef::You => Ok(ResolvingPlayer::Controller),
        v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent => {
            Ok(ResolvingPlayer::TargetPlayer)
        }
        v2::PlayerRef::DefendingPlayer => Ok(ResolvingPlayer::DefendingPlayer),
        v2::PlayerRef::ActivePlayer | v2::PlayerRef::AttackingPlayer => {
            Ok(ResolvingPlayer::ActivePlayer)
        }
        v2::PlayerRef::EnchantedPlayer => Ok(ResolvingPlayer::EnchantedPlayer),
        v2::PlayerRef::ChosenPlayer => Ok(ResolvingPlayer::SourceChosenPlayer),
        v2::PlayerRef::ThatPlayer => {
            if ctx.in_loop_player {
                Ok(ResolvingPlayer::LoopPlayer)
            } else if let Some(rp) = ctx.last_player_target {
                Ok(rp)
            } else if ctx.in_trigger {
                Ok(if ctx.trigger_has_participant {
                    ResolvingPlayer::UniqueRelatedPlayer
                } else {
                    ResolvingPlayer::TriggerSubjectController
                })
            } else if ctx.has_object_target {
                Ok(ResolvingPlayer::TargetController)
            } else {
                Ok(ResolvingPlayer::TargetPlayer)
            }
        }
        v2::PlayerRef::ItsController | v2::PlayerRef::ThatObjectController => {
            if ctx.has_object_target {
                Ok(ResolvingPlayer::TargetController)
            } else if ctx.in_trigger {
                Ok(ResolvingPlayer::TriggerSubjectController)
            } else {
                Ok(ResolvingPlayer::Controller)
            }
        }
        v2::PlayerRef::ItsOwner => {
            if ctx.has_object_target {
                Ok(ResolvingPlayer::TargetOwner)
            } else if ctx.in_trigger {
                Ok(ResolvingPlayer::TriggerSubjectOwner)
            } else {
                Ok(ResolvingPlayer::SourceOwner)
            }
        }
        v2::PlayerRef::ThatSpellController => {
            if ctx.has_spell_target || ctx.has_object_target {
                Ok(ResolvingPlayer::TargetSpellController)
            } else if ctx.in_trigger {
                Ok(ResolvingPlayer::TriggerSubjectController)
            } else {
                Ok(ResolvingPlayer::Controller)
            }
        }
        v2::PlayerRef::EachPlayer
        | v2::PlayerRef::EachOpponent
        | v2::PlayerRef::EachOtherPlayer => {
            if ctx.in_loop_player {
                Ok(ResolvingPlayer::LoopPlayer)
            } else {
                Err(LoweringError::Unsupported(
                    "v2:player:world-group-as-single",
                ))
            }
        }
        v2::PlayerRef::EachOtherOpponent => {
            Err(LoweringError::Unsupported("v2:player:each-other-opponent"))
        }
        v2::PlayerRef::AnyOpponent => Err(LoweringError::Unsupported("v2:player:any-opponent")),
        v2::PlayerRef::AnyPlayer => Err(LoweringError::Unsupported("v2:player:any-player")),
        v2::PlayerRef::LowestLifePlayer => Err(LoweringError::Unsupported("v2:player:lowest-life")),
        v2::PlayerRef::ChallengeDeck(_) => Ok(ResolvingPlayer::ChallengeDeck),
        v2::PlayerRef::HighestLifePlayer => {
            Err(LoweringError::Unsupported("v2:player:highest-life"))
        }
        v2::PlayerRef::MostObjectsPlayer => {
            Err(LoweringError::Unsupported("v2:player:most-objects"))
        }
        v2::PlayerRef::SearchedLibraryPlayer => {
            Err(LoweringError::Unsupported("v2:player:searched-library"))
        }
        v2::PlayerRef::PlayerToYourRight
        | v2::PlayerRef::PlayerToYourLeft
        | v2::PlayerRef::PlayerToTheirRight
        | v2::PlayerRef::PlayerToTheirLeft
        | v2::PlayerRef::OpponentToYourRight
        | v2::PlayerRef::OpponentToYourLeft => {
            Err(LoweringError::Unsupported("v2:player:seating-order"))
        }
        v2::PlayerRef::HighBidder => Ok(ResolvingPlayer::ChosenPlayer),
        v2::PlayerRef::OpponentWithMostCardsInHand => {
            Err(LoweringError::Unsupported("v2:player:opponent-most-cards"))
        }
        v2::PlayerRef::OpponentWithMostLife => {
            Err(LoweringError::Unsupported("v2:player:opponent-most-life"))
        }
        v2::PlayerRef::TheVoter => {
            if ctx.in_loop_player {
                Ok(ResolvingPlayer::LoopPlayer)
            } else {
                Err(LoweringError::Unsupported("v2:player:the-voter"))
            }
        }
        v2::PlayerRef::FirstPlayer
        | v2::PlayerRef::SecondPlayer
        | v2::PlayerRef::StartingPlayer => {
            Err(LoweringError::Unsupported("v2:player:turn-order-ref"))
        }
        v2::PlayerRef::Monarch => Err(LoweringError::Unsupported("v2:player:monarch")),
        v2::PlayerRef::ItsControllersOpponents | v2::PlayerRef::ThatPlayersOpponents => Err(
            LoweringError::Unsupported("v2:player:other-players-opponents"),
        ),
        v2::PlayerRef::EachTeammate | v2::PlayerRef::EachPlayerOnYourTeam => {
            Err(LoweringError::Unsupported("v2:player:team-member"))
        }
        v2::PlayerRef::AnotherOpponent => {
            Err(LoweringError::Unsupported("v2:player:another-opponent"))
        }
        v2::PlayerRef::NextOpponentInTurnOrder => Err(LoweringError::Unsupported(
            "v2:player:next-opponent-in-turn-order",
        )),
        v2::PlayerRef::PlayerWhoseTurnItIs => Ok(ResolvingPlayer::ActivePlayer),
        v2::PlayerRef::EachDefendingPlayer => {
            Err(LoweringError::Unsupported("v2:player:group-as-single"))
        }
        v2::PlayerRef::TargetSpellController => {
            if ctx.has_spell_target {
                Ok(ResolvingPlayer::TargetSpellController)
            } else if ctx.in_trigger && ctx.trigger_is_spell_cast {
                Ok(ResolvingPlayer::TriggerSubjectController)
            } else {
                Err(LoweringError::Unsupported("v2:stage4c:player-ref"))
            }
        }
        v2::PlayerRef::OtherChosenPlayer if ctx.in_trigger && ctx.trigger_has_participant => {
            Ok(ResolvingPlayer::UniqueRelatedPlayer)
        }
        v2::PlayerRef::PersonOutsideTheGame | v2::PlayerRef::ChosenPersonOutsideTheGame => {
            ctx.require_tabletop_honor_system()?;
            Ok(ResolvingPlayer::PersonOutsideTheGame)
        }
        v2::PlayerRef::OtherChosenPlayer
        | v2::PlayerRef::NotedPlayer
        | v2::PlayerRef::AnyOtherPlayer
        | v2::PlayerRef::NextPlayerInChosenDirection
        | v2::PlayerRef::TiedPlayers
        | v2::PlayerRef::EachPlayerWithFewest
        | v2::PlayerRef::EachPlayerWithHighest
        | v2::PlayerRef::EachPlayerNotLowest
        | v2::PlayerRef::Targeted { .. }
        | v2::PlayerRef::ThosePlayers
        | v2::PlayerRef::ThoseOpponents
        | v2::PlayerRef::ExilerOfIt
        | v2::PlayerRef::YourTeam
        | v2::PlayerRef::SubgameWinner
        | v2::PlayerRef::EachSubgameNonWinner
        | v2::PlayerRef::SubgameNonWinner
        | v2::PlayerRef::ExiledCardOwner
        | v2::PlayerRef::PlayerWithLowestDieResult
        | v2::PlayerRef::TargetPlayersTeam
        | v2::PlayerRef::ThatPlayersTeammates
        | v2::PlayerRef::UnGamePlayer { .. }
        | v2::PlayerRef::StonedPlayers => Err(LoweringError::Unsupported("v2:stage4c:player-ref")),
    }
}

/// Lower a [`v2::PlayerRef`] into [`AffectedPlayers`] in an expression/condition context.
pub(crate) fn lower_world_affected_players(
    player: v2::PlayerRef,
    ctx: &LowerCtx<'_>,
) -> LowerResult<AffectedPlayers> {
    match player {
        v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => Ok(AffectedPlayers::EachPlayer),
        v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent => {
            Ok(AffectedPlayers::EachOpponent)
        }
        v2::PlayerRef::EachOtherPlayer => Ok(AffectedPlayers::EachOtherPlayer),
        v2::PlayerRef::StonedPlayers => Ok(AffectedPlayers::StonedPlayers),
        v2::PlayerRef::ItsControllersOpponents => Ok(AffectedPlayers::OpponentsOf(
            lower_world_resolving_player(v2::PlayerRef::ItsController, ctx)?,
        )),
        v2::PlayerRef::ThatPlayersOpponents => Ok(AffectedPlayers::OpponentsOf(
            lower_world_resolving_player(v2::PlayerRef::ThatPlayer, ctx)?,
        )),
        v2::PlayerRef::EachOtherOpponent => {
            Err(LoweringError::Unsupported("v2:player:each-other-opponent"))
        }
        other => Ok(AffectedPlayers::One(lower_world_resolving_player(
            other, ctx,
        )?)),
    }
}

/// Lower an [`ast::ControllerRelation`] into a [`ControllerFilter`].
pub(crate) fn lower_static_controller(
    rel: ast::ControllerRelation,
) -> LowerResult<ControllerFilter> {
    match rel {
        ast::ControllerRelation::You => Ok(ControllerFilter::You),
        ast::ControllerRelation::NotYou => Ok(ControllerFilter::NotYou),
        ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents => {
            Ok(ControllerFilter::Opponent)
        }
        ast::ControllerRelation::TargetOpponent => Ok(ControllerFilter::TargetOpponent),
        ast::ControllerRelation::TargetPlayer => Ok(ControllerFilter::TargetPlayer),
        ast::ControllerRelation::ThatPlayer => Ok(ControllerFilter::RelatedPlayer),
        ast::ControllerRelation::DefendingPlayer => Ok(ControllerFilter::DefendingPlayer),
        ast::ControllerRelation::EnchantedPlayer => Ok(ControllerFilter::EnchantedPlayer),
        ast::ControllerRelation::ActivePlayer => Ok(ControllerFilter::ActivePlayer),
        ast::ControllerRelation::OwnerYou => Ok(ControllerFilter::OwnerYou),
        ast::ControllerRelation::OwnerOpponent => Ok(ControllerFilter::OwnerOpponent),
        ast::ControllerRelation::YourTeam => Ok(ControllerFilter::YourTeam),
        ast::ControllerRelation::ItsController => {
            Err(LoweringError::Unsupported("v2:controller:its-controller"))
        }
        ast::ControllerRelation::OwnerThatPlayer => Err(LoweringError::Unsupported(
            "v2:controller:owner-that-player",
        )),
        ast::ControllerRelation::ChosenPlayer => {
            Err(LoweringError::Unsupported("v2:controller:chosen-player"))
        }
        ast::ControllerRelation::ThatPlayerOrPlaneswalkerController => {
            Ok(ControllerFilter::FirstTargetController)
        }
        ast::ControllerRelation::NextPlayerInDirection => {
            Err(LoweringError::Unsupported("v2:controller:next-direction"))
        }
        ast::ControllerRelation::PlayerToLeft => Ok(ControllerFilter::PlayerToLeft),
        ast::ControllerRelation::PlayerToRight => Ok(ControllerFilter::PlayerToRight),
    }
}

fn lower_zone_owner_selector(
    owner: v2::ZoneOwner,
    acc: &mut BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<PlayerSelector> {
    match owner {
        v2::ZoneOwner::Default | v2::ZoneOwner::You => {
            Ok(PlayerSelector::Resolving(ResolvingPlayer::Controller))
        }
        v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents | v2::ZoneOwner::SingleOpponent => {
            Ok(PlayerSelector::Group(AffectedPlayers::EachOpponent))
        }
        v2::ZoneOwner::EachPlayer
        | v2::ZoneOwner::Any
        | v2::ZoneOwner::SinglePlayer
        | v2::ZoneOwner::All => Ok(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
        v2::ZoneOwner::TargetOpponent => {
            acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
            Ok(PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer))
        }
        v2::ZoneOwner::UpToOneTargetOpponent => {
            acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::UpTo(1))?;
            Ok(PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer))
        }
        v2::ZoneOwner::TargetPlayer => {
            acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
            Ok(PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer))
        }
        v2::ZoneOwner::DefendingPlayer => {
            Ok(PlayerSelector::Resolving(ResolvingPlayer::DefendingPlayer))
        }
        v2::ZoneOwner::EnchantedPlayer => {
            Ok(PlayerSelector::Resolving(ResolvingPlayer::EnchantedPlayer))
        }
        v2::ZoneOwner::ThatPlayer => lower_player_ref(v2::PlayerRef::ThatPlayer, acc, ctx),
        v2::ZoneOwner::ItsOwner | v2::ZoneOwner::TheirOwners | v2::ZoneOwner::ThatCreatureOwner => {
            lower_player_ref(v2::PlayerRef::ItsOwner, acc, ctx)
        }
        v2::ZoneOwner::ItsController | v2::ZoneOwner::TheirControllers => {
            lower_player_ref(v2::PlayerRef::ItsController, acc, ctx)
        }
        v2::ZoneOwner::ChallengeDeck(_) => {
            Ok(PlayerSelector::Resolving(ResolvingPlayer::ChallengeDeck))
        }
        v2::ZoneOwner::ThoseOpponents
        | v2::ZoneOwner::ThosePlayers
        | v2::ZoneOwner::TargetPlayers(_)
        | v2::ZoneOwner::TargetOpponents(_)
        | v2::ZoneOwner::PlayerToRight
        | v2::ZoneOwner::PlayerToLeft
        | v2::ZoneOwner::SelfOwnersOpponent
        | v2::ZoneOwner::HandContainingSelf => {
            Err(LoweringError::Unsupported("v2:stage4c:zone-owner"))
        }
    }
}

/// Lower a [`v2::ZoneRef`] into a [`QueryZone`], registering any target player on `acc`.
pub(crate) fn lower_zone_ref(
    zone: v2::ZoneRef,
    acc: &mut BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<QueryZone> {
    match zone.zone {
        v2::ZoneKind::Battlefield => match zone.owner {
            v2::ZoneOwner::Default
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::All
            | v2::ZoneOwner::EachPlayer => Ok(QueryZone::Battlefield),
            other => Ok(QueryZone::BattlefieldControlledBy(Box::new(
                lower_zone_owner_selector(other, acc, ctx)?,
            ))),
        },
        v2::ZoneKind::Hand if zone.owner == v2::ZoneOwner::HandContainingSelf => {
            Ok(QueryZone::HandContainingSource)
        }
        v2::ZoneKind::Hand => Ok(QueryZone::Hand(Box::new(lower_zone_owner_selector(
            zone.owner, acc, ctx,
        )?))),
        v2::ZoneKind::Graveyard => Ok(QueryZone::Graveyard(Box::new(lower_zone_owner_selector(
            zone.owner, acc, ctx,
        )?))),
        v2::ZoneKind::Library => Ok(QueryZone::Library(Box::new(lower_zone_owner_selector(
            zone.owner, acc, ctx,
        )?))),
        v2::ZoneKind::Exile => match zone.owner {
            v2::ZoneOwner::Default
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::All
            | v2::ZoneOwner::EachPlayer => Ok(QueryZone::Exile),
            other => Ok(QueryZone::ExileOwnedBy(Box::new(
                lower_zone_owner_selector(other, acc, ctx)?,
            ))),
        },
        v2::ZoneKind::Stack => match zone.owner {
            v2::ZoneOwner::Default
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::SinglePlayer
            | v2::ZoneOwner::All
            | v2::ZoneOwner::EachPlayer => Ok(QueryZone::Stack),
            v2::ZoneOwner::You
            | v2::ZoneOwner::Opponent
            | v2::ZoneOwner::Opponents
            | v2::ZoneOwner::SingleOpponent
            | v2::ZoneOwner::TargetOpponent
            | v2::ZoneOwner::TargetPlayer
            | v2::ZoneOwner::DefendingPlayer
            | v2::ZoneOwner::ThatPlayer
            | v2::ZoneOwner::ItsOwner
            | v2::ZoneOwner::TheirOwners
            | v2::ZoneOwner::ItsController
            | v2::ZoneOwner::TheirControllers
            | v2::ZoneOwner::ThatCreatureOwner
            | v2::ZoneOwner::ThoseOpponents
            | v2::ZoneOwner::ThosePlayers
            | v2::ZoneOwner::TargetPlayers(_)
            | v2::ZoneOwner::TargetOpponents(_)
            | v2::ZoneOwner::UpToOneTargetOpponent
            | v2::ZoneOwner::ChallengeDeck(_)
            | v2::ZoneOwner::PlayerToRight
            | v2::ZoneOwner::PlayerToLeft
            | v2::ZoneOwner::SelfOwnersOpponent
            | v2::ZoneOwner::HandContainingSelf
            | v2::ZoneOwner::EnchantedPlayer => {
                Err(LoweringError::Unsupported("v2:zone:scoped-stack"))
            }
        },
        v2::ZoneKind::CommandZone => match zone.owner {
            v2::ZoneOwner::Default
            | v2::ZoneOwner::You
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::SinglePlayer
            | v2::ZoneOwner::All
            | v2::ZoneOwner::EachPlayer => Ok(QueryZone::Command),
            v2::ZoneOwner::Opponent
            | v2::ZoneOwner::Opponents
            | v2::ZoneOwner::SingleOpponent
            | v2::ZoneOwner::TargetOpponent
            | v2::ZoneOwner::TargetPlayer
            | v2::ZoneOwner::DefendingPlayer
            | v2::ZoneOwner::ThatPlayer
            | v2::ZoneOwner::ItsOwner
            | v2::ZoneOwner::TheirOwners
            | v2::ZoneOwner::ItsController
            | v2::ZoneOwner::TheirControllers
            | v2::ZoneOwner::ThatCreatureOwner
            | v2::ZoneOwner::ThoseOpponents
            | v2::ZoneOwner::ThosePlayers
            | v2::ZoneOwner::TargetPlayers(_)
            | v2::ZoneOwner::TargetOpponents(_)
            | v2::ZoneOwner::UpToOneTargetOpponent
            | v2::ZoneOwner::ChallengeDeck(_)
            | v2::ZoneOwner::PlayerToRight
            | v2::ZoneOwner::PlayerToLeft
            | v2::ZoneOwner::SelfOwnersOpponent
            | v2::ZoneOwner::HandContainingSelf
            | v2::ZoneOwner::EnchantedPlayer => {
                Err(LoweringError::Unsupported("v2:zone:scoped-command"))
            }
        },
        v2::ZoneKind::OutsideTheGame | v2::ZoneKind::Sideboard => Ok(QueryZone::OutsideTheGame(
            Box::new(lower_zone_owner_selector(zone.owner, acc, ctx)?),
        )),
        v2::ZoneKind::Ante => Ok(QueryZone::Ante),
        v2::ZoneKind::PlanarDeck
        | v2::ZoneKind::DraftPool
        | v2::ZoneKind::BoosterPack
        | v2::ZoneKind::Program
        | v2::ZoneKind::EnchantedZone
        | v2::ZoneKind::AbsolutelyRemovedFromTheFreakingGameForever
        | v2::ZoneKind::WhammyDeck => Err(LoweringError::Unsupported("v2:stage4c:zone-kind")),
    }
}

/// Lower a [`v2::ZoneRef`] into a [`QueryZone`] without target registration (for pure queries).
pub(crate) fn lower_world_query_zone(
    zone: v2::ZoneRef,
    ctx: &LowerCtx<'_>,
) -> LowerResult<QueryZone> {
    let owner_sel = |owner: v2::ZoneOwner| -> LowerResult<PlayerSelector> {
        match owner {
            v2::ZoneOwner::Default | v2::ZoneOwner::You => {
                Ok(PlayerSelector::Resolving(ResolvingPlayer::Controller))
            }
            v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents | v2::ZoneOwner::SingleOpponent => {
                Ok(PlayerSelector::Group(AffectedPlayers::EachOpponent))
            }
            v2::ZoneOwner::EachPlayer
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::SinglePlayer
            | v2::ZoneOwner::All => Ok(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
            v2::ZoneOwner::TargetPlayer
            | v2::ZoneOwner::TargetOpponent
            | v2::ZoneOwner::UpToOneTargetOpponent => {
                Ok(PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer))
            }
            v2::ZoneOwner::DefendingPlayer => {
                Ok(PlayerSelector::Resolving(ResolvingPlayer::DefendingPlayer))
            }
            v2::ZoneOwner::EnchantedPlayer => {
                Ok(PlayerSelector::Resolving(ResolvingPlayer::EnchantedPlayer))
            }
            v2::ZoneOwner::ThatPlayer => Ok(PlayerSelector::Resolving(
                lower_world_resolving_player(v2::PlayerRef::ThatPlayer, ctx)?,
            )),
            v2::ZoneOwner::ItsOwner
            | v2::ZoneOwner::TheirOwners
            | v2::ZoneOwner::ThatCreatureOwner => Ok(PlayerSelector::Resolving(
                lower_world_resolving_player(v2::PlayerRef::ItsOwner, ctx)?,
            )),
            v2::ZoneOwner::ItsController | v2::ZoneOwner::TheirControllers => {
                Ok(PlayerSelector::Resolving(lower_world_resolving_player(
                    v2::PlayerRef::ItsController,
                    ctx,
                )?))
            }
            v2::ZoneOwner::ChallengeDeck(_) => {
                Ok(PlayerSelector::Resolving(ResolvingPlayer::ChallengeDeck))
            }
            v2::ZoneOwner::ThoseOpponents
            | v2::ZoneOwner::ThosePlayers
            | v2::ZoneOwner::TargetPlayers(_)
            | v2::ZoneOwner::TargetOpponents(_)
            | v2::ZoneOwner::PlayerToRight
            | v2::ZoneOwner::PlayerToLeft
            | v2::ZoneOwner::SelfOwnersOpponent
            | v2::ZoneOwner::HandContainingSelf => {
                Err(LoweringError::Unsupported("v2:stage4c:zone-owner"))
            }
        }
    };
    match zone.zone {
        v2::ZoneKind::Battlefield => match zone.owner {
            v2::ZoneOwner::Default
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::All
            | v2::ZoneOwner::EachPlayer => Ok(QueryZone::Battlefield),
            other => Ok(QueryZone::BattlefieldControlledBy(Box::new(owner_sel(
                other,
            )?))),
        },
        v2::ZoneKind::Hand => Ok(QueryZone::Hand(Box::new(owner_sel(zone.owner)?))),
        v2::ZoneKind::Graveyard => Ok(QueryZone::Graveyard(Box::new(owner_sel(zone.owner)?))),
        v2::ZoneKind::Library => Ok(QueryZone::Library(Box::new(owner_sel(zone.owner)?))),
        v2::ZoneKind::Exile => match zone.owner {
            v2::ZoneOwner::Default
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::All
            | v2::ZoneOwner::EachPlayer => Ok(QueryZone::Exile),
            other => Ok(QueryZone::ExileOwnedBy(Box::new(owner_sel(other)?))),
        },
        v2::ZoneKind::Stack => match zone.owner {
            v2::ZoneOwner::Default
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::SinglePlayer
            | v2::ZoneOwner::All
            | v2::ZoneOwner::EachPlayer => Ok(QueryZone::Stack),
            v2::ZoneOwner::You
            | v2::ZoneOwner::Opponent
            | v2::ZoneOwner::Opponents
            | v2::ZoneOwner::SingleOpponent
            | v2::ZoneOwner::TargetOpponent
            | v2::ZoneOwner::TargetPlayer
            | v2::ZoneOwner::DefendingPlayer
            | v2::ZoneOwner::ThatPlayer
            | v2::ZoneOwner::ItsOwner
            | v2::ZoneOwner::TheirOwners
            | v2::ZoneOwner::ItsController
            | v2::ZoneOwner::TheirControllers
            | v2::ZoneOwner::ThatCreatureOwner
            | v2::ZoneOwner::ThoseOpponents
            | v2::ZoneOwner::ThosePlayers
            | v2::ZoneOwner::TargetPlayers(_)
            | v2::ZoneOwner::TargetOpponents(_)
            | v2::ZoneOwner::UpToOneTargetOpponent
            | v2::ZoneOwner::ChallengeDeck(_)
            | v2::ZoneOwner::PlayerToRight
            | v2::ZoneOwner::PlayerToLeft
            | v2::ZoneOwner::SelfOwnersOpponent
            | v2::ZoneOwner::HandContainingSelf
            | v2::ZoneOwner::EnchantedPlayer => {
                Err(LoweringError::Unsupported("v2:zone:scoped-stack"))
            }
        },
        v2::ZoneKind::CommandZone => match zone.owner {
            v2::ZoneOwner::Default
            | v2::ZoneOwner::You
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::SinglePlayer
            | v2::ZoneOwner::All
            | v2::ZoneOwner::EachPlayer => Ok(QueryZone::Command),
            v2::ZoneOwner::Opponent
            | v2::ZoneOwner::Opponents
            | v2::ZoneOwner::SingleOpponent
            | v2::ZoneOwner::TargetOpponent
            | v2::ZoneOwner::TargetPlayer
            | v2::ZoneOwner::DefendingPlayer
            | v2::ZoneOwner::ThatPlayer
            | v2::ZoneOwner::ItsOwner
            | v2::ZoneOwner::TheirOwners
            | v2::ZoneOwner::ItsController
            | v2::ZoneOwner::TheirControllers
            | v2::ZoneOwner::ThatCreatureOwner
            | v2::ZoneOwner::ThoseOpponents
            | v2::ZoneOwner::ThosePlayers
            | v2::ZoneOwner::TargetPlayers(_)
            | v2::ZoneOwner::TargetOpponents(_)
            | v2::ZoneOwner::UpToOneTargetOpponent
            | v2::ZoneOwner::ChallengeDeck(_)
            | v2::ZoneOwner::PlayerToRight
            | v2::ZoneOwner::PlayerToLeft
            | v2::ZoneOwner::SelfOwnersOpponent
            | v2::ZoneOwner::HandContainingSelf
            | v2::ZoneOwner::EnchantedPlayer => {
                Err(LoweringError::Unsupported("v2:zone:scoped-command"))
            }
        },
        v2::ZoneKind::OutsideTheGame | v2::ZoneKind::Sideboard => {
            Ok(QueryZone::OutsideTheGame(Box::new(owner_sel(zone.owner)?)))
        }
        v2::ZoneKind::Ante => Ok(QueryZone::Ante),
        v2::ZoneKind::PlanarDeck
        | v2::ZoneKind::DraftPool
        | v2::ZoneKind::BoosterPack
        | v2::ZoneKind::Program
        | v2::ZoneKind::EnchantedZone
        | v2::ZoneKind::AbsolutelyRemovedFromTheFreakingGameForever
        | v2::ZoneKind::WhammyDeck => Err(LoweringError::Unsupported("v2:stage4c:zone-kind")),
    }
}

/// Lower a [`v2::ZoneRef`] into a [`ValueZone`] for [`EngineValueExpr::Count`].
pub(crate) fn lower_value_zone(zone: v2::ZoneRef, ctx: &LowerCtx<'_>) -> LowerResult<ValueZone> {
    let single_owner = |owner: v2::ZoneOwner| -> LowerResult<ResolvingPlayer> {
        match owner {
            v2::ZoneOwner::Default | v2::ZoneOwner::You => Ok(ResolvingPlayer::Controller),
            v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
                Ok(ResolvingPlayer::TargetPlayer)
            }
            v2::ZoneOwner::DefendingPlayer => Ok(ResolvingPlayer::DefendingPlayer),
            v2::ZoneOwner::EnchantedPlayer => Ok(ResolvingPlayer::EnchantedPlayer),
            v2::ZoneOwner::ThatPlayer => {
                lower_world_resolving_player(v2::PlayerRef::ThatPlayer, ctx)
            }
            v2::ZoneOwner::ItsOwner
            | v2::ZoneOwner::TheirOwners
            | v2::ZoneOwner::ThatCreatureOwner => {
                lower_world_resolving_player(v2::PlayerRef::ItsOwner, ctx)
            }
            v2::ZoneOwner::ItsController | v2::ZoneOwner::TheirControllers => {
                lower_world_resolving_player(v2::PlayerRef::ItsController, ctx)
            }
            v2::ZoneOwner::Opponent
            | v2::ZoneOwner::Opponents
            | v2::ZoneOwner::SingleOpponent
            | v2::ZoneOwner::EachPlayer
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::SinglePlayer
            | v2::ZoneOwner::All => {
                Err(LoweringError::Unsupported("v2:value-zone:ambiguous-owner"))
            }
            v2::ZoneOwner::ChallengeDeck(_) => Ok(ResolvingPlayer::ChallengeDeck),
            v2::ZoneOwner::ThoseOpponents
            | v2::ZoneOwner::ThosePlayers
            | v2::ZoneOwner::TargetPlayers(_)
            | v2::ZoneOwner::TargetOpponents(_)
            | v2::ZoneOwner::UpToOneTargetOpponent
            | v2::ZoneOwner::PlayerToRight
            | v2::ZoneOwner::PlayerToLeft
            | v2::ZoneOwner::SelfOwnersOpponent
            | v2::ZoneOwner::HandContainingSelf => {
                Err(LoweringError::Unsupported("v2:stage4c:zone-owner"))
            }
        }
    };

    match zone.zone {
        v2::ZoneKind::Battlefield => Ok(ValueZone::Battlefield),
        v2::ZoneKind::Graveyard => match zone.owner {
            v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => {
                Ok(ValueZone::AllGraveyards)
            }
            v2::ZoneOwner::Opponents => Ok(ValueZone::OpponentsGraveyards),
            other => Ok(ValueZone::Graveyard(single_owner(other)?)),
        },
        v2::ZoneKind::Hand | v2::ZoneKind::Program => match zone.owner {
            v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => {
                Ok(ValueZone::AllHands)
            }
            v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents => Ok(ValueZone::OpponentsHands),
            other => Ok(ValueZone::Hand(single_owner(other)?)),
        },
        v2::ZoneKind::Library => Ok(ValueZone::Library(single_owner(zone.owner)?)),
        v2::ZoneKind::Exile => match zone.owner {
            v2::ZoneOwner::Default
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::All
            | v2::ZoneOwner::EachPlayer => Ok(ValueZone::Exile(None)),
            other => Ok(ValueZone::Exile(Some(single_owner(other)?))),
        },
        v2::ZoneKind::Stack => Ok(ValueZone::Stack),
        v2::ZoneKind::CommandZone => match zone.owner {
            v2::ZoneOwner::Default
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::All
            | v2::ZoneOwner::EachPlayer => Ok(ValueZone::Command(None)),
            other => Ok(ValueZone::Command(Some(single_owner(other)?))),
        },
        v2::ZoneKind::OutsideTheGame => {
            Err(LoweringError::Unsupported("v2:value-zone:unsupported-zone"))
        }
        v2::ZoneKind::PlanarDeck
        | v2::ZoneKind::DraftPool
        | v2::ZoneKind::BoosterPack
        | v2::ZoneKind::Ante
        | v2::ZoneKind::Sideboard
        | v2::ZoneKind::EnchantedZone
        | v2::ZoneKind::AbsolutelyRemovedFromTheFreakingGameForever
        | v2::ZoneKind::WhammyDeck => Err(LoweringError::Unsupported("v2:stage4c:value-zone")),
    }
}

/// Lower a [`v2::ZoneKind`] into a [`SourceZoneKind`].
pub(crate) fn lower_zone_kind_to_source_zone_kind(
    zone: v2::ZoneKind,
) -> LowerResult<SourceZoneKind> {
    match zone {
        v2::ZoneKind::Battlefield => Ok(SourceZoneKind::Battlefield),
        v2::ZoneKind::Graveyard => Ok(SourceZoneKind::Graveyard),
        v2::ZoneKind::Hand => Ok(SourceZoneKind::Hand),
        v2::ZoneKind::Exile => Ok(SourceZoneKind::Exile),
        v2::ZoneKind::CommandZone => Ok(SourceZoneKind::Command),
        v2::ZoneKind::Stack => Ok(SourceZoneKind::Stack),
        v2::ZoneKind::Library => Ok(SourceZoneKind::Library),
        v2::ZoneKind::OutsideTheGame => Err(LoweringError::Unsupported(
            "v2:source-zone:outside-the-game",
        )),
        v2::ZoneKind::PlanarDeck
        | v2::ZoneKind::DraftPool
        | v2::ZoneKind::BoosterPack
        | v2::ZoneKind::Ante
        | v2::ZoneKind::Sideboard
        | v2::ZoneKind::Program
        | v2::ZoneKind::EnchantedZone
        | v2::ZoneKind::AbsolutelyRemovedFromTheFreakingGameForever
        | v2::ZoneKind::WhammyDeck => Err(LoweringError::Unsupported("v2:stage4c:source-zone")),
    }
}

/// Lower a [`v2::ZoneRef`] into a [`SourceZoneFilter`].
pub(crate) fn lower_source_zone_filter(zone: v2::ZoneRef) -> LowerResult<SourceZoneFilter> {
    match (zone.zone, zone.owner) {
        (v2::ZoneKind::Hand, v2::ZoneOwner::Default | v2::ZoneOwner::You) => {
            Ok(SourceZoneFilter::Hand)
        }
        (
            v2::ZoneKind::Hand,
            v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents | v2::ZoneOwner::DefendingPlayer,
        ) => Ok(SourceZoneFilter::OpponentHand),
        (v2::ZoneKind::Hand, v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent) => {
            Ok(SourceZoneFilter::TargetPlayerHand)
        }
        (v2::ZoneKind::Graveyard, v2::ZoneOwner::Default | v2::ZoneOwner::You) => {
            Ok(SourceZoneFilter::Graveyard)
        }
        (
            v2::ZoneKind::Graveyard,
            v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents | v2::ZoneOwner::DefendingPlayer,
        ) => Ok(SourceZoneFilter::OpponentGraveyard),
        (
            v2::ZoneKind::Graveyard,
            v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer,
        ) => Ok(SourceZoneFilter::AnyGraveyard),
        (v2::ZoneKind::Graveyard, v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent) => {
            Ok(SourceZoneFilter::TargetPlayerGraveyard)
        }
        (v2::ZoneKind::Battlefield, v2::ZoneOwner::You) => Ok(SourceZoneFilter::Battlefield),
        (
            v2::ZoneKind::Battlefield,
            v2::ZoneOwner::Default
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::All
            | v2::ZoneOwner::EachPlayer,
        ) => Ok(SourceZoneFilter::AnyBattlefield),
        (
            v2::ZoneKind::Exile,
            v2::ZoneOwner::Default
            | v2::ZoneOwner::You
            | v2::ZoneOwner::Any
            | v2::ZoneOwner::All
            | v2::ZoneOwner::EachPlayer,
        ) => Ok(SourceZoneFilter::Exile),
        (
            v2::ZoneKind::Exile,
            v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents | v2::ZoneOwner::DefendingPlayer,
        ) => Ok(SourceZoneFilter::OpponentExile),
        (v2::ZoneKind::Library, v2::ZoneOwner::Default | v2::ZoneOwner::You) => {
            Ok(SourceZoneFilter::YourLibrary)
        }
        (
            v2::ZoneKind::CommandZone,
            v2::ZoneOwner::Default | v2::ZoneOwner::You | v2::ZoneOwner::Any | v2::ZoneOwner::All,
        ) => Ok(SourceZoneFilter::CommandZone),
        (v2::ZoneKind::OutsideTheGame, v2::ZoneOwner::Default | v2::ZoneOwner::You) => {
            Ok(SourceZoneFilter::OutsideTheGame)
        }
        _ => Err(LoweringError::Unsupported("v2:source-zone:unsupported")),
    }
}

/// Lower a [`v2::ZoneDest`] and [`v2::EntryModifiers`] into a toolbox [`EngineZoneDest`].
pub(crate) fn lower_zone_dest(
    dest: &v2::ZoneDest,
    mods: &v2::EntryModifiers,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineZoneDest> {
    if mods.combined_into_one || mods.as_shields {
        return Err(LoweringError::Unsupported(
            "v2:zone-dest:wave6-entry-modifier",
        ));
    }
    match dest.zone {
        v2::ZoneKind::Battlefield => {
            if dest.library_position.is_some() || dest.library_order.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:zone-dest:library-opts-on-battlefield",
                ));
            }
            let controller = match dest.under_control.unwrap_or(dest.owner) {
                v2::ZoneOwner::Default | v2::ZoneOwner::You => ZoneController::Player(Box::new(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                )),
                v2::ZoneOwner::ItsOwner
                | v2::ZoneOwner::TheirOwners
                | v2::ZoneOwner::ThatCreatureOwner => ZoneController::Owner,
                v2::ZoneOwner::ItsController => ZoneController::Player(Box::new(lower_player_ref(
                    v2::PlayerRef::ItsController,
                    acc,
                    ctx,
                )?)),
                v2::ZoneOwner::TheirControllers => {
                    if ctx.in_loop_object.is_some() {
                        ZoneController::Player(Box::new(lower_player_ref(
                            v2::PlayerRef::ItsController,
                            acc,
                            ctx,
                        )?))
                    } else {
                        return Err(LoweringError::Unsupported("v2:zone-dest:their-controllers"));
                    }
                }
                v2::ZoneOwner::EnchantedPlayer => ZoneController::Player(Box::new(
                    PlayerSelector::Resolving(ResolvingPlayer::EnchantedPlayer),
                )),
                v2::ZoneOwner::TargetPlayer => {
                    acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
                    ZoneController::Player(Box::new(PlayerSelector::Resolving(
                        ResolvingPlayer::TargetPlayer,
                    )))
                }
                v2::ZoneOwner::TargetOpponent => {
                    acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
                    ZoneController::Player(Box::new(PlayerSelector::Resolving(
                        ResolvingPlayer::TargetPlayer,
                    )))
                }
                v2::ZoneOwner::ThatPlayer => ZoneController::Player(Box::new(lower_player_ref(
                    v2::PlayerRef::ThatPlayer,
                    acc,
                    ctx,
                )?)),
                v2::ZoneOwner::DefendingPlayer => ZoneController::Player(Box::new(
                    PlayerSelector::Resolving(ResolvingPlayer::DefendingPlayer),
                )),
                v2::ZoneOwner::Opponent => {
                    super::effect::emit_choose_any_opponent(acc, ctx)?;
                    ZoneController::Player(Box::new(PlayerSelector::Resolving(
                        ResolvingPlayer::ChosenPlayer,
                    )))
                }
                v2::ZoneOwner::Opponents
                | v2::ZoneOwner::SingleOpponent
                | v2::ZoneOwner::EachPlayer
                | v2::ZoneOwner::Any
                | v2::ZoneOwner::SinglePlayer
                | v2::ZoneOwner::All => {
                    return Err(LoweringError::Unsupported(
                        "v2:zone-dest:ambiguous-bf-controller",
                    ));
                }
                v2::ZoneOwner::ChallengeDeck(
                    v2::ChallengeDeckPlayer::Bosses
                    | v2::ChallengeDeckPlayer::Hydra
                    | v2::ChallengeDeckPlayer::Horde
                    | v2::ChallengeDeckPlayer::Xenagos,
                ) => ZoneController::Player(Box::new(PlayerSelector::Resolving(
                    ResolvingPlayer::ChallengeDeck,
                ))),
                v2::ZoneOwner::ThoseOpponents
                | v2::ZoneOwner::ThosePlayers
                | v2::ZoneOwner::TargetPlayers(_)
                | v2::ZoneOwner::TargetOpponents(_)
                | v2::ZoneOwner::UpToOneTargetOpponent
                | v2::ZoneOwner::ChallengeDeck(_)
                | v2::ZoneOwner::PlayerToRight
                | v2::ZoneOwner::PlayerToLeft
                | v2::ZoneOwner::SelfOwnersOpponent
                | v2::ZoneOwner::HandContainingSelf => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:zone-dest:bf-controller",
                    ));
                }
            };
            let mut entering_counters = Vec::new();
            if let Some((ref ck, count)) = mods.with_counter {
                let kind = lower_counter_kind(ck)?;
                entering_counters.push((
                    kind,
                    Box::new(EngineValueExpr::literal(RulesInteger::from(i64::from(
                        count,
                    )))),
                ));
            }
            let attach_to = if let Some(ref host) = mods.attached_to {
                Some(Box::new(lower_subject_to_query(host, acc, ctx)?))
            } else {
                None
            };
            let face_down = if mods.cloak {
                Some(FaceDownKind::Cloak)
            } else if mods.face_down {
                Some(FaceDownKind::Manifest)
            } else {
                None
            };
            Ok(EngineZoneDest::Battlefield {
                controller,
                tapped: mods.tapped,
                attacking: mods.attacking,
                transformed: mods.transformed,
                face_down,
                entering_counters,
                attach_to,
            })
        }
        v2::ZoneKind::Graveyard => {
            if mods.tapped
                || mods.attacking
                || mods.face_down
                || mods.transformed
                || mods.with_counter.is_some()
                || mods.attached_to.is_some()
                || dest.library_position.is_some()
                || dest.library_order.is_some()
                || dest.under_control.is_some()
            {
                return Err(LoweringError::Unsupported(
                    "v2:zone-dest:invalid-graveyard-modifiers",
                ));
            }
            Ok(EngineZoneDest::Graveyard {
                semantics: GraveyardSemantics::Move,
            })
        }
        v2::ZoneKind::Exile => {
            if mods.tapped
                || mods.attacking
                || mods.transformed
                || mods.with_counter.is_some()
                || mods.attached_to.is_some()
                || dest.library_position.is_some()
                || dest.library_order.is_some()
                || dest.under_control.is_some()
            {
                return Err(LoweringError::Unsupported(
                    "v2:zone-dest:invalid-exile-modifiers",
                ));
            }
            Ok(EngineZoneDest::Exile {
                face_down: mods.face_down,
                viewer: None,
                link_to_source: ctx.link_exiles_to_source,
                delayed_return: None,
                link_group: None,
            })
        }
        v2::ZoneKind::Hand => {
            if mods.tapped
                || mods.attacking
                || mods.face_down
                || mods.transformed
                || mods.with_counter.is_some()
                || mods.attached_to.is_some()
                || dest.library_position.is_some()
                || dest.library_order.is_some()
                || dest.under_control.is_some()
            {
                return Err(LoweringError::Unsupported(
                    "v2:zone-dest:invalid-hand-modifiers",
                ));
            }
            Ok(EngineZoneDest::Hand)
        }
        v2::ZoneKind::Library => {
            if mods.tapped
                || mods.attacking
                || mods.face_down
                || mods.transformed
                || mods.with_counter.is_some()
                || mods.attached_to.is_some()
                || dest.under_control.is_some()
            {
                return Err(LoweringError::Unsupported(
                    "v2:zone-dest:invalid-library-modifiers",
                ));
            }
            let position = match (dest.library_position, dest.library_order) {
                (
                    None | Some(v2::LibraryPosition::Top),
                    None | Some(v2::LibraryOrder::AnyOrder),
                ) => LibraryOrderPos::Top,
                (Some(v2::LibraryPosition::Bottom), Some(v2::LibraryOrder::RandomOrder)) => {
                    LibraryOrderPos::BottomRandom
                }
                (Some(v2::LibraryPosition::Bottom), None | Some(v2::LibraryOrder::AnyOrder)) => {
                    LibraryOrderPos::Bottom
                }
                (
                    Some(v2::LibraryPosition::TopOrBottom),
                    None | Some(v2::LibraryOrder::AnyOrder),
                ) => LibraryOrderPos::ChoiceTopOrBottom {
                    chooser: Box::new(PlayerSelector::Resolving(ResolvingPlayer::Controller)),
                },
                (Some(v2::LibraryPosition::Shuffled), None) => LibraryOrderPos::ShuffleInto,
                (
                    Some(v2::LibraryPosition::FromTop(0)),
                    None | Some(v2::LibraryOrder::AnyOrder),
                ) => LibraryOrderPos::Top,
                (
                    Some(v2::LibraryPosition::FromTop(offset)),
                    None | Some(v2::LibraryOrder::AnyOrder),
                ) => LibraryOrderPos::NthFromTop(Box::new(EngineValueExpr::literal(
                    RulesInteger::from(i64::from(offset)),
                ))),
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:zone-dest:unsupported-library-order",
                    ));
                }
            };
            Ok(EngineZoneDest::Library { position })
        }
        v2::ZoneKind::CommandZone => Ok(EngineZoneDest::Command),
        v2::ZoneKind::Ante => Ok(EngineZoneDest::Ante),
        v2::ZoneKind::AbsolutelyRemovedFromTheFreakingGameForever => {
            Ok(EngineZoneDest::AbsolutelyRemovedFromTheFreakingGameForever)
        }
        v2::ZoneKind::Stack => Err(LoweringError::Unsupported("v2:zone-dest:stack")),
        v2::ZoneKind::OutsideTheGame => {
            Err(LoweringError::Unsupported("v2:zone-dest:outside-the-game"))
        }
        v2::ZoneKind::PlanarDeck
        | v2::ZoneKind::DraftPool
        | v2::ZoneKind::BoosterPack
        | v2::ZoneKind::Sideboard
        | v2::ZoneKind::Program
        | v2::ZoneKind::EnchantedZone
        | v2::ZoneKind::WhammyDeck => Err(LoweringError::Unsupported("v2:stage4c:zone-dest")),
    }
}

fn pure_type_target_count(
    subj: &v2::SubjectRef,
    expected: ast::CardTypeMask,
) -> Option<v2::TargetCount> {
    match subj {
        v2::SubjectRef::TargetObject {
            filter,
            count,
            another: false,
        } if is_plain_single_type_filter(filter, expected) => Some(*count),
        _ => None,
    }
}

fn player_target_count(subj: &v2::SubjectRef, opp_only: bool) -> Option<v2::TargetCount> {
    match subj {
        v2::SubjectRef::TargetPlayer {
            opponent_only,
            count,
        } if *opponent_only == opp_only => Some(*count),
        v2::SubjectRef::Player(v2::PlayerRef::TargetPlayer) if !opp_only => {
            Some(v2::TargetCount::Exact(1))
        }
        v2::SubjectRef::Player(v2::PlayerRef::TargetOpponent) if opp_only => {
            Some(v2::TargetCount::Exact(1))
        }
        _ => None,
    }
}

fn merge_compound_target_counts(a: v2::TargetCount, b: v2::TargetCount) -> Option<v2::TargetCount> {
    if a == b {
        return Some(a);
    }
    if matches!(a, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
        && matches!(b, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
    {
        return Some(v2::TargetCount::UpTo(1));
    }
    None
}

fn is_plain_single_type_filter(f: &v2::ObjectFilter, expected: ast::CardTypeMask) -> bool {
    let type_ok = (f.all_types == expected && f.any_types.is_empty())
        || (f.any_types == expected && f.all_types.is_empty());
    type_ok
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.controller.is_none()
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
        && !f.any_spell
        && !f.is_ability
}

pub(crate) fn subject_is_targeting(subj: &v2::SubjectRef) -> bool {
    match subj {
        v2::SubjectRef::AnyTarget
        | v2::SubjectRef::AnyTargetCounted { .. }
        | v2::SubjectRef::TargetPlayer { .. }
        | v2::SubjectRef::TargetObject { .. }
        | v2::SubjectRef::TargetPlayersWithCondition { .. } => true,
        v2::SubjectRef::Player(p) | v2::SubjectRef::HandOf(p) => {
            matches!(
                p,
                v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
            )
        }
        v2::SubjectRef::TopCardOf(z) => {
            matches!(
                z.owner,
                v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent
            )
        }
        v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. } => {
            parts.iter().any(subject_is_targeting)
        }
        _ => false,
    }
}

pub(crate) fn target_is_object_like(target: &BodyTarget) -> bool {
    matches!(
        target,
        BodyTarget::Object { .. }
            | BodyTarget::AnyTarget(_)
            | BodyTarget::Spell { .. }
            | BodyTarget::StackEntry(_)
            | BodyTarget::SpellOrPermanent { .. }
    )
}

pub(crate) fn target_is_spell_like(target: &BodyTarget) -> bool {
    matches!(target, BodyTarget::Spell { .. } | BodyTarget::StackEntry(_))
}

/// Convert a [`v2::TargetCount`] into `(min, max)` [`TargetBound`]s for `BodyTarget::MultiTarget`.
pub(crate) fn lower_target_count_bounds(
    count: v2::TargetCount,
) -> LowerResult<(TargetBound, TargetBound)> {
    match count {
        v2::TargetCount::Exact(n) if n >= 1 => Ok((TargetBound::Fixed(n), TargetBound::Fixed(n))),
        v2::TargetCount::UpTo(n) if n >= 1 => Ok((TargetBound::Fixed(0), TargetBound::Fixed(n))),
        v2::TargetCount::VariableX => Ok((TargetBound::ChosenX, TargetBound::ChosenX)),
        v2::TargetCount::UpToX => Ok((TargetBound::Fixed(0), TargetBound::ChosenX)),
        v2::TargetCount::Range(min, max) if max >= min && max > 0 => {
            Ok((TargetBound::Fixed(min), TargetBound::Fixed(max)))
        }
        v2::TargetCount::OneOrMore => Ok((TargetBound::Fixed(1), TargetBound::AnyNumber)),
        v2::TargetCount::AnyNumber => Ok((TargetBound::Fixed(0), TargetBound::AnyNumber)),
        v2::TargetCount::NamedVariable('Y' | 'y') => {
            Ok((TargetBound::ChosenY, TargetBound::ChosenY))
        }
        v2::TargetCount::NamedVariable('Z' | 'z') => {
            Ok((TargetBound::ChosenZ, TargetBound::ChosenZ))
        }
        _ => Err(LoweringError::Unsupported("v2:invalid-target-count")),
    }
}

/// Whether a [`v2::SubjectRef`] refers directly to one or more players (including filtered player selectors).
#[must_use]
pub(crate) fn is_player_subject(subject: &v2::SubjectRef) -> bool {
    matches!(
        subject,
        v2::SubjectRef::Player(_)
            | v2::SubjectRef::TargetPlayer { .. }
            | v2::SubjectRef::PlayerWithCondition { .. }
            | v2::SubjectRef::PlayerWhoControls { .. }
            | v2::SubjectRef::PlayerOtherThanController { .. }
    )
}

/// Lower a player-typed [`v2::SubjectRef`] (`Player`, `TargetPlayer`, `PlayerWithCondition`,
/// `PlayerWhoControls`, `PlayerOtherThanController`) into a composable [`PlayerSelector`].
pub(crate) fn lower_subject_to_player_selector(
    subject: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<PlayerSelector> {
    match subject {
        v2::SubjectRef::Player(p) => lower_player_ref(*p, acc, ctx),
        v2::SubjectRef::TargetPlayer {
            opponent_only,
            count,
        } => {
            if matches!(acc.target, BodyTarget::MultiTarget(_)) {
                let (min, max) = lower_target_count_bounds(*count)?;
                let slot_id = ctx.alloc_binding()?;
                acc.register_multi_slot(TargetSlotSpec::new(
                    SingleTargetKind::Player {
                        opponents_only: *opponent_only,
                    },
                    min,
                    max,
                    slot_id,
                ))?;
                ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                return Ok(PlayerSelector::Bound(slot_id));
            }
            acc.register_target(
                BodyTarget::Player {
                    opponents_only: *opponent_only,
                },
                *count,
            )?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            Ok(PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer))
        }
        v2::SubjectRef::PlayerWithCondition { player, condition } => {
            if matches!(
                player,
                v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
            ) && (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
                && let Some(ptf) = extract_player_target_filter_for_ref(*player, condition)
            {
                let slot = ctx.alloc_binding()?;
                acc.register_multi_slot(TargetSlotSpec::single(
                    SingleTargetKind::PlayerFiltered(ptf),
                    slot,
                ))?;
                ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                return Ok(PlayerSelector::Bound(slot));
            }
            let is_at_random = matches!(
                condition.as_ref(),
                v2::ConditionExpr::SubjectMatches {
                    subject: cond_subj,
                    filter: cond_flt,
                } if matches!(
                    cond_subj.as_ref(),
                    v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
                ) && cond_flt.flags == v2::FilterFlags::AT_RANDOM
                    && cond_flt.predicates.is_empty()
                    && cond_flt.any_types.is_empty()
                    && cond_flt.all_types.is_empty()
                    && cond_flt.forbidden_types.is_empty()
                    && cond_flt.subtypes.is_empty()
                    && cond_flt.controller.is_none()
                    && cond_flt.zones.is_empty()
            );
            let base = match player {
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    PlayerSelector::Group(AffectedPlayers::EachOpponent)
                }
                v2::PlayerRef::TargetOpponent if is_at_random => {
                    PlayerSelector::Group(AffectedPlayers::EachOpponent)
                }
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                    PlayerSelector::Group(AffectedPlayers::EachPlayer)
                }
                v2::PlayerRef::TargetPlayer if is_at_random => {
                    PlayerSelector::Group(AffectedPlayers::EachPlayer)
                }
                v2::PlayerRef::EachOtherPlayer => {
                    PlayerSelector::Group(AffectedPlayers::EachOtherPlayer)
                }
                v2::PlayerRef::EachOtherOpponent => {
                    lower_player_ref(v2::PlayerRef::EachOtherOpponent, acc, ctx)?
                }
                other => lower_player_ref(*other, acc, ctx)?,
            };
            if let v2::ConditionExpr::SubjectMatches {
                subject: cond_subj,
                filter: cond_flt,
            } = condition.as_ref()
                && matches!(
                    cond_subj.as_ref(),
                    v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
                )
            {
                if cond_flt.flags == v2::FilterFlags::AT_RANDOM
                    && cond_flt.predicates.is_empty()
                    && cond_flt.any_types.is_empty()
                    && cond_flt.all_types.is_empty()
                    && cond_flt.forbidden_types.is_empty()
                    && cond_flt.subtypes.is_empty()
                    && cond_flt.controller.is_none()
                    && cond_flt.zones.is_empty()
                {
                    let slot = ctx.alloc_binding()?;
                    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        domain: PromptDomain::Players {
                            selector: base,
                            min: 1,
                            max: 1,
                            random: true,
                            append_to: None,
                        },
                        category: ChoiceCategory::Generic,
                        bind_to: slot,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    })));
                    ctx.last_player_target = Some(ResolvingPlayer::ChosenPlayer);
                    return Ok(PlayerSelector::Bound(slot));
                }
                if (cond_flt.flags.is_empty() || cond_flt.flags == v2::FilterFlags::AT_RANDOM)
                    && cond_flt.any_types.is_empty()
                    && cond_flt.all_types.is_empty()
                    && cond_flt.forbidden_types.is_empty()
                    && cond_flt.subtypes.is_empty()
                    && cond_flt.controller.is_none()
                    && cond_flt.zones.is_empty()
                    && let [v2::FilterPredicate::NotAttackedBySelfLastCombat] =
                        cond_flt.predicates.as_slice()
                {
                    let cond = EngineConditionExpr::from_resolution(
                        spellwake_engine::program::ResolutionCondition {
                            left: EngineValueExpr::PlayerStat(
                                spellwake_engine::program::PlayerStatExpr::AttackedBySourceLastCombat(
                                    ResolvingPlayer::LoopPlayer,
                                ),
                            ),
                            comparison: Comparison::Equal,
                            right: EngineValueExpr::literal(0),
                        },
                    );
                    return Ok(PlayerSelector::Filtered {
                        base: Box::new(base),
                        condition: Box::new(cond),
                    });
                }
                if cond_flt.flags.is_empty()
                    && cond_flt.any_types.is_empty()
                    && cond_flt.all_types.is_empty()
                    && cond_flt.forbidden_types.is_empty()
                    && cond_flt.subtypes.is_empty()
                    && cond_flt.controller.is_none()
                    && cond_flt.zones.is_empty()
                {
                    match cond_flt.predicates.as_slice() {
                        [v2::FilterPredicate::PlayerDiscardedSharedCardType] => {
                            let cond = EngineConditionExpr::from_resolution(
                                spellwake_engine::program::ResolutionCondition {
                                    left: EngineValueExpr::PlayerStat(
                                        spellwake_engine::program::PlayerStatExpr::DiscardedSharedCardTypeWithController(
                                            ResolvingPlayer::LoopPlayer,
                                        ),
                                    ),
                                    comparison: Comparison::GreaterOrEqual,
                                    right: EngineValueExpr::literal(1),
                                },
                            );
                            return Ok(PlayerSelector::Filtered {
                                base: Box::new(base),
                                condition: Box::new(cond),
                            });
                        }
                        [
                            v2::FilterPredicate::PlayerChoseNumber {
                                highest,
                                lowest,
                                negated,
                                exact_that_number,
                            },
                        ] => {
                            let track_name = if *highest || *exact_that_number {
                                "secret_chose_max"
                            } else if *lowest {
                                "secret_chose_min"
                            } else {
                                return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
                            };
                            let cmp = if *negated {
                                Comparison::Equal
                            } else {
                                Comparison::GreaterOrEqual
                            };
                            let rhs = if *negated { 0 } else { 1 };
                            let cond = EngineConditionExpr::from_resolution(
                                spellwake_engine::program::ResolutionCondition {
                                    left: EngineValueExpr::StateTrackInt(Box::new(
                                        spellwake_engine::toolbox::StateTrackKeySpec {
                                            scope:
                                                spellwake_engine::toolbox::StateTrackScope::Player(
                                                    Box::new(PlayerSelector::Resolving(
                                                        ResolvingPlayer::LoopPlayer,
                                                    )),
                                                ),
                                            name: track_name.to_owned(),
                                        },
                                    )),
                                    comparison: cmp,
                                    right: EngineValueExpr::literal(rhs),
                                },
                            );
                            return Ok(PlayerSelector::Filtered {
                                base: Box::new(base),
                                condition: Box::new(cond),
                            });
                        }
                        [v2::FilterPredicate::PlayerChoseOption(opt)] => {
                            let cond = EngineConditionExpr::from_resolution(
                                spellwake_engine::program::ResolutionCondition {
                                    left: EngineValueExpr::StateTrackInt(Box::new(
                                        spellwake_engine::toolbox::StateTrackKeySpec {
                                            scope:
                                                spellwake_engine::toolbox::StateTrackScope::Player(
                                                    Box::new(PlayerSelector::Resolving(
                                                        ResolvingPlayer::LoopPlayer,
                                                    )),
                                                ),
                                            name: format!("secret_chose_{opt}"),
                                        },
                                    )),
                                    comparison: Comparison::GreaterOrEqual,
                                    right: EngineValueExpr::literal(1),
                                },
                            );
                            return Ok(PlayerSelector::Filtered {
                                base: Box::new(base),
                                condition: Box::new(cond),
                            });
                        }
                        _ => {}
                    }
                }
                if ctx.has_prior_damage
                    && cond_flt.flags.is_empty()
                    && cond_flt.predicates.as_slice()
                        == [v2::FilterPredicate::AffectedByPriorAction(
                            v2::PriorActionKind::DealtDamageThisWay,
                        )]
                    && cond_flt.any_types.is_empty()
                    && cond_flt.all_types.is_empty()
                    && cond_flt.forbidden_types.is_empty()
                    && cond_flt.subtypes.is_empty()
                    && cond_flt.controller.is_none()
                    && cond_flt.zones.is_empty()
                    && matches!(player, v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer)
                {
                    return Ok(PlayerSelector::Bound(BindingId::LAST_DAMAGED_PLAYERS));
                }
            }
            let prev_loop = ctx.in_loop_player;
            ctx.in_loop_player = true;
            let lowered_cond = crate::v2_lowering::condition::lower_condition_expr(condition, ctx);
            ctx.in_loop_player = prev_loop;
            Ok(PlayerSelector::Filtered {
                base: Box::new(base),
                condition: Box::new(lowered_cond?),
            })
        }
        v2::SubjectRef::PlayerWhoControls {
            player,
            filter,
            min_count,
        } => {
            let base = match player {
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    PlayerSelector::Group(AffectedPlayers::EachOpponent)
                }
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                    PlayerSelector::Group(AffectedPlayers::EachPlayer)
                }
                v2::PlayerRef::EachOtherPlayer => {
                    PlayerSelector::Group(AffectedPlayers::EachOtherPlayer)
                }
                other => lower_player_ref(*other, acc, ctx)?,
            };
            let mut cond_filter = (**filter).clone();
            if cond_filter.controller.is_none() {
                cond_filter.controller = Some(ast::ControllerRelation::ThatPlayer);
            }
            let cond = v2::ConditionExpr::Compare {
                lhs: Box::new(v2::ValueExpr::Count(Box::new(cond_filter))),
                op: ast::CompareOp::Ge,
                rhs: Box::new(v2::ValueExpr::Const(i32::from(*min_count))),
            };
            let prev_loop = ctx.in_loop_player;
            ctx.in_loop_player = true;
            let lowered_cond = crate::v2_lowering::condition::lower_condition_expr(&cond, ctx);
            ctx.in_loop_player = prev_loop;
            Ok(PlayerSelector::Filtered {
                base: Box::new(base),
                condition: Box::new(lowered_cond?),
            })
        }
        v2::SubjectRef::PlayerOtherThanController { player, of } => {
            if matches!(of.as_ref(), v2::SubjectRef::SelfObject) {
                match player {
                    v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => {
                        return Ok(PlayerSelector::Group(AffectedPlayers::EachOtherPlayer));
                    }
                    v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent => {
                        return Ok(PlayerSelector::Group(AffectedPlayers::EachOpponent));
                    }
                    _ => {}
                }
            }
            let base = match player {
                v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                    PlayerSelector::Group(AffectedPlayers::EachOpponent)
                }
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                    PlayerSelector::Group(AffectedPlayers::EachPlayer)
                }
                v2::PlayerRef::EachOtherPlayer => {
                    PlayerSelector::Group(AffectedPlayers::EachOtherPlayer)
                }
                other => lower_player_ref(*other, acc, ctx)?,
            };
            let of_query = lower_subject_to_query(of, acc, ctx)?;
            let controls_of = ObjectQuery::Intersect(
                Box::new(of_query),
                Box::new(ObjectQuery::zone(
                    QueryZone::BattlefieldControlledBy(Box::new(PlayerSelector::Resolving(
                        ResolvingPlayer::LoopPlayer,
                    ))),
                    EngineObjectFilter::any(),
                )),
            );
            let cond = EngineConditionExpr::Not(Box::new(EngineConditionExpr::NonEmpty(Box::new(
                controls_of,
            ))));
            Ok(PlayerSelector::Filtered {
                base: Box::new(base),
                condition: Box::new(cond),
            })
        }
        _ => Err(LoweringError::Unsupported("v2:subject:player-as-object")),
    }
}

/// Lower a [`v2::SubjectRef`] into a [`BodyTarget`] and [`v2::TargetCount`].
///
/// Non-targeting subjects return `Ok((BodyTarget::None, TargetCount::Exact(1)))`.
pub(crate) fn lower_subject_to_target(
    subject: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(BodyTarget, v2::TargetCount)> {
    match subject {
        v2::SubjectRef::AnyTarget => {
            ctx.has_object_target = true;
            Ok((BodyTarget::SINGLE_ANY_TARGET, v2::TargetCount::Exact(1)))
        }
        v2::SubjectRef::AnyTargetCounted {
            count,
            another: false,
        } => {
            ctx.has_object_target = true;
            Ok((BodyTarget::SINGLE_ANY_TARGET, *count))
        }
        v2::SubjectRef::AnyTargetCounted { another: true, .. } => {
            Err(LoweringError::Unsupported("v2:target:any-target-counted"))
        }
        v2::SubjectRef::TargetPlayer {
            opponent_only,
            count,
        } => Ok((
            BodyTarget::Player {
                opponents_only: *opponent_only,
            },
            *count,
        )),
        v2::SubjectRef::Player(v2::PlayerRef::TargetPlayer)
        | v2::SubjectRef::HandOf(v2::PlayerRef::TargetPlayer) => {
            Ok((BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1)))
        }
        v2::SubjectRef::Player(v2::PlayerRef::TargetOpponent)
        | v2::SubjectRef::HandOf(v2::PlayerRef::TargetOpponent) => {
            Ok((BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1)))
        }
        v2::SubjectRef::TopCardOf(z) | v2::SubjectRef::BottomCardOf(z)
            if z.owner == v2::ZoneOwner::TargetPlayer =>
        {
            Ok((BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1)))
        }
        v2::SubjectRef::TopCardOf(z) | v2::SubjectRef::BottomCardOf(z)
            if z.owner == v2::ZoneOwner::TargetOpponent =>
        {
            Ok((BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1)))
        }
        v2::SubjectRef::TargetPlayersWithCondition { .. } => Err(LoweringError::Unsupported(
            "v2:target:players-with-condition",
        )),
        v2::SubjectRef::PlayerOtherThanController { player, of }
            if matches!(
                player,
                v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
            ) || subject_is_targeting(of) =>
        {
            Err(LoweringError::Unsupported(
                "v2:target:player-other-than-controller",
            ))
        }
        v2::SubjectRef::TargetObject {
            filter,
            count,
            another,
        } => {
            let mut effective = filter.as_ref().clone();
            if *another {
                effective.flags = effective.flags.union(v2::FilterFlags::EXCLUDE_SELF);
            }
            let target = lower_target_object_filter(&effective, ctx)?;
            if target_is_object_like(&target) {
                ctx.has_object_target = true;
            }
            if target_is_spell_like(&target) {
                ctx.has_spell_target = true;
            }
            Ok((target, *count))
        }
        v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. } => {
            if !parts.iter().any(subject_is_targeting) {
                return Ok((BodyTarget::None, v2::TargetCount::Exact(1)));
            }
            let (target, count) = lower_compound_target(parts, ctx)?;
            if target_is_object_like(&target) {
                ctx.has_object_target = true;
            }
            if target_is_spell_like(&target) {
                ctx.has_spell_target = true;
            }
            Ok((target, count))
        }
        v2::SubjectRef::SelfObject
        | v2::SubjectRef::GrantingSource
        | v2::SubjectRef::Anaphora(_)
        | v2::SubjectRef::Player(_)
        | v2::SubjectRef::AttackedPlayerOrPlaneswalker { .. }
        | v2::SubjectRef::BothPairedCreatures
        | v2::SubjectRef::HandOf(_)
        | v2::SubjectRef::OneOfThem(_)
        | v2::SubjectRef::Each(_)
        | v2::SubjectRef::All(_)
        | v2::SubjectRef::Group(_)
        | v2::SubjectRef::Counted { .. }
        | v2::SubjectRef::PlayersDealtCombatDamageBy { .. }
        | v2::SubjectRef::PlayerWhoControls { .. }
        | v2::SubjectRef::PlayerWithCondition { .. }
        | v2::SubjectRef::PlayerOtherThanController { .. }
        | v2::SubjectRef::TopCardOf(_)
        | v2::SubjectRef::BottomCardOf(_)
        | v2::SubjectRef::LastChosenCard
        | v2::SubjectRef::ExiledCardsUsedToCraft
        | v2::SubjectRef::LastDamageSourceController { .. }
        | v2::SubjectRef::DroppedCards
        | v2::SubjectRef::ClosestPermanentPointedTo
        | v2::SubjectRef::CardFromOutsideGame => Ok((BodyTarget::None, v2::TargetCount::Exact(1))),
    }
}

fn lower_target_object_filter(
    filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<BodyTarget> {
    let stack_zone = filter.zones.len() == 1 && filter.zones[0].zone == v2::ZoneKind::Stack;
    if filter.is_ability && !filter.any_spell {
        let only_stack_or_empty = filter.zones.is_empty() || stack_zone;
        if !only_stack_or_empty {
            return Err(LoweringError::Unsupported("v2:target:ability-non-stack"));
        }
        let single_target_only = filter.flags.contains(v2::FilterFlags::SINGLE_TARGET);
        let extra_flags = filter.flags.0 & !v2::FilterFlags::SINGLE_TARGET.0;
        let no_unsupported_outer = filter.forbidden_types.is_empty()
            && filter.required_supertypes.is_empty()
            && filter.forbidden_supertypes.is_empty()
            && filter.subtypes.is_empty()
            && filter.forbidden_subtypes.is_empty()
            && filter.any_colors.is_empty()
            && filter.forbidden_colors.is_empty()
            && filter.owner.is_none()
            && filter.combat.is_none()
            && filter.tapped.is_none()
            && filter.token.is_none()
            && filter.required_keywords.is_empty()
            && filter.forbidden_keywords.is_empty()
            && filter.stat_bounds.is_empty()
            && extra_flags == 0
            && !filter.any_permanent
            && !filter.any_card;
        if !no_unsupported_outer {
            return Err(LoweringError::Unsupported("v2:target:filtered-ability"));
        }

        let mut loyalty_only = false;
        let extra_preds: Vec<&v2::FilterPredicate> = filter
            .predicates
            .iter()
            .filter(|p| {
                if matches!(p, v2::FilterPredicate::LoyaltyAbility) {
                    loyalty_only = true;
                    return false;
                }
                !matches!(p, v2::FilterPredicate::NotManaAbility)
            })
            .collect();

        // Preserve unambiguous "ability that targets each/all permanent(s) you control"
        // (SubjectRef::Group with controller=You is ambiguous with "from a permanent you control").
        if !single_target_only
            && filter.all_types.is_empty()
            && filter.any_types.is_empty()
            && filter.controller.is_none()
            && filter.color_arity.is_none()
            && let [v2::FilterPredicate::TargetsSubject(subj)] = extra_preds.as_slice()
            && let v2::SubjectRef::Each(tf) | v2::SubjectRef::All(tf) = subj.as_ref()
            && tf.any_permanent
            && tf.controller == Some(ast::ControllerRelation::You)
            && tf.owner.is_none()
            && tf.all_types.is_empty()
            && tf.any_types.is_empty()
            && tf.forbidden_types.is_empty()
            && tf.required_supertypes.is_empty()
            && tf.forbidden_supertypes.is_empty()
            && tf.subtypes.is_empty()
            && tf.forbidden_subtypes.is_empty()
            && tf.any_colors.is_empty()
            && tf.forbidden_colors.is_empty()
            && tf.color_arity.is_none()
            && tf.zones.is_empty()
            && tf.combat.is_none()
            && tf.tapped.is_none()
            && tf.token.is_none()
            && tf.required_keywords.is_empty()
            && tf.forbidden_keywords.is_empty()
            && tf.stat_bounds.is_empty()
            && tf.flags.is_empty()
            && tf.predicates.is_empty()
            && !tf.any_card
            && !tf.any_spell
            && !tf.is_ability
        {
            return Ok(BodyTarget::STACK_ENTRY_TARGETING_CONTROLLED_PERMANENT);
        }

        let controller = match filter.controller {
            None => ControllerFilter::Any,
            Some(ast::ControllerRelation::You) => ControllerFilter::You,
            Some(ast::ControllerRelation::NotYou) => ControllerFilter::NotYou,
            Some(ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents) => {
                ControllerFilter::Opponent
            }
            Some(_) => return Err(LoweringError::Unsupported("v2:target:filtered-ability")),
        };

        let source_filter = if extra_preds.is_empty() {
            if filter.all_types.is_empty()
                && filter.any_types.is_empty()
                && filter.color_arity.is_none()
            {
                None
            } else {
                let outer_src = v2::ObjectFilter {
                    all_types: filter.all_types,
                    any_types: filter.any_types,
                    color_arity: filter.color_arity,
                    ..v2::ObjectFilter::default()
                };
                Some(lower_object_filter(&outer_src, ctx)?)
            }
        } else if !single_target_only
            && filter.all_types.is_empty()
            && filter.any_types.is_empty()
            && filter.color_arity.is_none()
            && let [v2::FilterPredicate::FromSource(src_flt)] = extra_preds.as_slice()
            && src_flt.zones.is_empty()
            && src_flt.controller.is_none()
            && src_flt.owner.is_none()
            && src_flt.predicates.is_empty()
            && !src_flt.any_card
            && !src_flt.any_spell
            && !src_flt.is_ability
            && (!src_flt.all_types.is_empty()
                || !src_flt.any_types.is_empty()
                || !src_flt.forbidden_types.is_empty()
                || !src_flt.required_supertypes.is_empty()
                || !src_flt.forbidden_supertypes.is_empty()
                || !src_flt.any_colors.is_empty()
                || !src_flt.forbidden_colors.is_empty()
                || src_flt.color_arity.is_some()
                || !src_flt.subtypes.is_empty()
                || !src_flt.flags.is_empty())
        {
            Some(lower_object_filter(src_flt, ctx)?)
        } else {
            return Err(LoweringError::Unsupported("v2:target:filtered-ability"));
        };

        if loyalty_only {
            if single_target_only || controller != ControllerFilter::Any {
                return Err(LoweringError::Unsupported("v2:target:filtered-ability"));
            }
            return Ok(BodyTarget::StackEntry(StackTargetKind::LoyaltyAbility {
                source_filter,
            }));
        }
        if !filter.is_triggered_ability
            && source_filter.is_none()
            && !single_target_only
            && controller == ControllerFilter::You
        {
            return Ok(BodyTarget::controlled_ability(false));
        }
        return Ok(BodyTarget::StackEntry(StackTargetKind::FilteredAbility {
            activated_only: false,
            triggered_only: filter.is_triggered_ability,
            controller,
            source_filter,
            single_target_only,
        }));
    }

    if filter.any_spell && filter.any_permanent {
        if !filter.zones.is_empty() || filter.is_ability {
            return Err(LoweringError::Unsupported("v2:target:spell-or-permanent"));
        }
        let mut perm_f = filter.clone();
        perm_f.any_spell = false;
        let permanent = lower_object_filter(&perm_f, ctx)?;
        let mut spell_f = filter.clone();
        spell_f.any_permanent = false;
        let spell = lower_spell_filter(&spell_f, ctx)?;
        return Ok(BodyTarget::SpellOrPermanent { spell, permanent });
    }

    // Disjunctive `"target spell or <permanent-type>"` (e.g. `"target spell or creature"`):
    // `AnyOf([spell_branch, permanent_branch])` on an otherwise-empty outer filter.
    if !filter.any_spell
        && !filter.any_permanent
        && !filter.any_card
        && !filter.is_ability
        && filter.zones.is_empty()
        && filter.all_types.is_empty()
        && filter.any_types.is_empty()
        && filter.forbidden_types.is_empty()
        && filter.required_supertypes.is_empty()
        && filter.forbidden_supertypes.is_empty()
        && filter.subtypes.is_empty()
        && filter.forbidden_subtypes.is_empty()
        && filter.predicates.len() == 1
        && let v2::FilterPredicate::AnyOf(branches) = &filter.predicates[0]
        && branches.len() == 2
        && branches[0].any_spell
        && !branches[0].is_ability
        && !branches[1].any_spell
        && !branches[1].is_ability
    {
        let spell = lower_spell_filter(&branches[0], ctx)?;
        let permanent = lower_object_filter(&branches[1], ctx)?;
        return Ok(BodyTarget::SpellOrPermanent { spell, permanent });
    }

    // "target activated ability, triggered ability, or <filtered> spell" lowers as
    // `AnyOf([bare is_ability, <filtered spell>])` on an otherwise-empty outer filter.
    if !filter.any_permanent
        && !filter.any_card
        && !filter.is_ability
        && (filter.zones.is_empty() || stack_zone)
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
        && let [v2::FilterPredicate::AnyOf(branches)] = filter.predicates.as_slice()
        && branches.len() == 2
    {
        let is_bare_ability = |f: &v2::ObjectFilter| {
            f.is_ability
                && !f.any_spell
                && !f.any_permanent
                && !f.any_card
                && f.zones.is_empty()
                && f.all_types.is_empty()
                && f.any_types.is_empty()
                && f.forbidden_types.is_empty()
                && f.required_supertypes.is_empty()
                && f.forbidden_supertypes.is_empty()
                && f.subtypes.is_empty()
                && f.forbidden_subtypes.is_empty()
                && f.any_colors.is_empty()
                && f.forbidden_colors.is_empty()
                && f.color_arity.is_none()
                && f.controller.is_none()
                && f.owner.is_none()
                && f.combat.is_none()
                && f.tapped.is_none()
                && f.token.is_none()
                && f.required_keywords.is_empty()
                && f.forbidden_keywords.is_empty()
                && f.stat_bounds.is_empty()
                && f.flags.is_empty()
                && f.predicates.is_empty()
        };
        let (ability_branch, spell_branch) = if is_bare_ability(&branches[0])
            && branches[1].any_spell
            && !branches[1].is_ability
        {
            (Some(&branches[0]), Some(&branches[1]))
        } else if is_bare_ability(&branches[1]) && branches[0].any_spell && !branches[0].is_ability
        {
            (Some(&branches[1]), Some(&branches[0]))
        } else {
            (None, None)
        };
        if let (Some(ab), Some(sb)) = (ability_branch, spell_branch) {
            let mut lowered = lower_spell_filter(sb, ctx)?;
            if ab.is_triggered_ability {
                lowered.triggered_only = true;
            }
            return Ok(BodyTarget::single_stack_object(lowered));
        }
    }

    if filter.any_spell || stack_zone {
        let mut spell_f = filter.clone();
        let include_abilities = spell_f.is_ability;
        spell_f.is_ability = false;
        let lowered = lower_spell_filter(&spell_f, ctx)?;
        return Ok(if include_abilities {
            BodyTarget::single_stack_object(lowered)
        } else {
            BodyTarget::single_spell(lowered)
        });
    }

    if filter.zones.len() > 1 {
        return Err(LoweringError::Unsupported("v2:target:multi-zone"));
    }

    if let Some(zone) = filter.zones.first().copied() {
        let mut cleaned = filter.clone();
        cleaned.zones.clear();
        return match zone.zone {
            v2::ZoneKind::Battlefield => {
                apply_zone_owner_to_bf_filter(&mut cleaned, zone.owner)?;
                let has_any_gy_branch = cleaned.predicates.iter().any(|pred| {
                    matches!(
                        pred,
                        v2::FilterPredicate::AnyOf(branches)
                            if branches.iter().any(|b| {
                                b.zones.iter().any(|z| {
                                    z.zone == v2::ZoneKind::Graveyard
                                        && matches!(
                                            z.owner,
                                            v2::ZoneOwner::Default
                                                | v2::ZoneOwner::Any
                                                | v2::ZoneOwner::All
                                                | v2::ZoneOwner::EachPlayer
                                        )
                                })
                            })
                    )
                });
                let obj = lower_object_filter(&cleaned, ctx)?;
                if has_any_gy_branch {
                    Ok(BodyTarget::Object {
                        zone: TargetZone::BattlefieldOrAnyGraveyard,
                        filter: obj,
                    })
                } else {
                    Ok(BodyTarget::filtered_permanent(obj))
                }
            }
            v2::ZoneKind::Graveyard => {
                let obj = lower_object_filter(filter, ctx)?;
                match zone.owner {
                    v2::ZoneOwner::Default | v2::ZoneOwner::You => {
                        Ok(BodyTarget::filtered_own_graveyard(obj))
                    }
                    v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents => {
                        Ok(BodyTarget::filtered_any_graveyard(obj, true))
                    }
                    v2::ZoneOwner::SinglePlayer => {
                        Ok(BodyTarget::filtered_single_graveyard(obj, false))
                    }
                    v2::ZoneOwner::SingleOpponent => {
                        Ok(BodyTarget::filtered_single_graveyard(obj, true))
                    }
                    v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => {
                        Ok(BodyTarget::filtered_any_graveyard(obj, false))
                    }
                    v2::ZoneOwner::TargetPlayer => Ok(BodyTarget::filtered_any_graveyard(
                        obj.with_owner(ControllerFilter::TargetPlayer),
                        false,
                    )),
                    v2::ZoneOwner::TargetOpponent => Ok(BodyTarget::filtered_any_graveyard(
                        obj.with_owner(ControllerFilter::TargetOpponent),
                        true,
                    )),
                    v2::ZoneOwner::DefendingPlayer => Ok(BodyTarget::filtered_any_graveyard(
                        obj.with_owner(ControllerFilter::DefendingPlayer),
                        false,
                    )),
                    v2::ZoneOwner::EnchantedPlayer => Ok(BodyTarget::filtered_any_graveyard(
                        obj.with_owner(ControllerFilter::EnchantedPlayer),
                        false,
                    )),
                    v2::ZoneOwner::ThatPlayer => {
                        if ctx.last_player_target == Some(ResolvingPlayer::TargetPlayer) {
                            Ok(BodyTarget::filtered_any_graveyard(
                                obj.with_owner(ControllerFilter::TargetPlayer),
                                false,
                            ))
                        } else if ctx.in_loop_player
                            || (ctx.in_trigger && ctx.trigger_has_participant)
                        {
                            Ok(BodyTarget::filtered_any_graveyard(
                                obj.with_owner(ControllerFilter::RelatedPlayer),
                                false,
                            ))
                        } else {
                            Err(LoweringError::Unsupported("v2:target:scoped-graveyard"))
                        }
                    }
                    v2::ZoneOwner::ItsOwner
                    | v2::ZoneOwner::TheirOwners
                    | v2::ZoneOwner::ItsController
                    | v2::ZoneOwner::TheirControllers
                    | v2::ZoneOwner::ThatCreatureOwner
                    | v2::ZoneOwner::ThoseOpponents
                    | v2::ZoneOwner::ThosePlayers
                    | v2::ZoneOwner::TargetPlayers(_)
                    | v2::ZoneOwner::TargetOpponents(_)
                    | v2::ZoneOwner::UpToOneTargetOpponent
                    | v2::ZoneOwner::ChallengeDeck(_)
                    | v2::ZoneOwner::PlayerToRight
                    | v2::ZoneOwner::PlayerToLeft
                    | v2::ZoneOwner::SelfOwnersOpponent
                    | v2::ZoneOwner::HandContainingSelf => {
                        Err(LoweringError::Unsupported("v2:target:scoped-graveyard"))
                    }
                }
            }
            v2::ZoneKind::Exile => {
                let mut obj = lower_object_filter(&cleaned, ctx)?;
                match zone.owner {
                    v2::ZoneOwner::Default
                    | v2::ZoneOwner::Any
                    | v2::ZoneOwner::SinglePlayer
                    | v2::ZoneOwner::All
                    | v2::ZoneOwner::EachPlayer => {}
                    v2::ZoneOwner::You => {
                        obj = obj.with_owner(ControllerFilter::OwnerYou);
                    }
                    v2::ZoneOwner::Opponent
                    | v2::ZoneOwner::Opponents
                    | v2::ZoneOwner::SingleOpponent => {
                        obj = obj.with_owner(ControllerFilter::OwnerOpponent);
                    }
                    v2::ZoneOwner::EnchantedPlayer => {
                        obj = obj.with_owner(ControllerFilter::EnchantedPlayer);
                    }
                    v2::ZoneOwner::TargetOpponent
                    | v2::ZoneOwner::TargetPlayer
                    | v2::ZoneOwner::DefendingPlayer
                    | v2::ZoneOwner::ThatPlayer
                    | v2::ZoneOwner::ItsOwner
                    | v2::ZoneOwner::TheirOwners
                    | v2::ZoneOwner::ItsController
                    | v2::ZoneOwner::TheirControllers
                    | v2::ZoneOwner::ThatCreatureOwner
                    | v2::ZoneOwner::ThoseOpponents
                    | v2::ZoneOwner::ThosePlayers
                    | v2::ZoneOwner::TargetPlayers(_)
                    | v2::ZoneOwner::TargetOpponents(_)
                    | v2::ZoneOwner::UpToOneTargetOpponent
                    | v2::ZoneOwner::ChallengeDeck(_)
                    | v2::ZoneOwner::PlayerToRight
                    | v2::ZoneOwner::PlayerToLeft
                    | v2::ZoneOwner::SelfOwnersOpponent
                    | v2::ZoneOwner::HandContainingSelf => {
                        return Err(LoweringError::Unsupported("v2:target:scoped-exile"));
                    }
                }
                Ok(BodyTarget::filtered_exiled(obj))
            }
            v2::ZoneKind::Hand
            | v2::ZoneKind::Library
            | v2::ZoneKind::CommandZone
            | v2::ZoneKind::OutsideTheGame
            | v2::ZoneKind::Stack => Err(LoweringError::Unsupported("v2:target:unsupported-zone")),
            v2::ZoneKind::Ante => {
                let mut stripped = filter.clone();
                stripped.zones.clear();
                let obj = super::filter::lower_object_filter(&stripped, ctx)?;
                Ok(BodyTarget::filtered_ante(obj))
            }
            v2::ZoneKind::PlanarDeck
            | v2::ZoneKind::DraftPool
            | v2::ZoneKind::BoosterPack
            | v2::ZoneKind::Sideboard
            | v2::ZoneKind::Program
            | v2::ZoneKind::EnchantedZone
            | v2::ZoneKind::AbsolutelyRemovedFromTheFreakingGameForever
            | v2::ZoneKind::WhammyDeck => Err(LoweringError::Unsupported("v2:stage4c:target:zone")),
        };
    }

    // Any filter explicitly scoped to cards exiled with self, suspended, or exiled by a prior
    // action targets Exile even when typed (e.g., "target creature card exiled with ~").
    if filter.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
        || filter.flags.contains(v2::FilterFlags::SUSPENDED)
    {
        let obj = lower_object_filter(filter, ctx)?;
        return Ok(BodyTarget::filtered_exiled(obj));
    }
    let has_exiled_pred = filter.predicates.iter().any(|p| {
        matches!(
            p,
            v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ExiledThisWay)
        )
    });
    if has_exiled_pred {
        let mut cleaned = filter.clone();
        cleaned.predicates.retain(|p| {
            !matches!(
                p,
                v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ExiledThisWay)
            )
        });
        let obj = lower_object_filter(&cleaned, ctx)?;
        return Ok(BodyTarget::filtered_exiled(obj));
    }

    if filter.any_card && filter.all_types.is_empty() && filter.any_types.is_empty() {
        if filter.zones.is_empty()
            && let Some(lifted_zones) = filter.predicates.iter().find_map(|p| match p {
                v2::FilterPredicate::Exclude(subj) => match subj.as_ref() {
                    v2::SubjectRef::Group(inner) if !inner.zones.is_empty() => {
                        Some(inner.zones.clone())
                    }
                    _ => None,
                },
                _ => None,
            })
        {
            let mut lifted = filter.clone();
            lifted.zones = lifted_zones;
            for p in &mut lifted.predicates {
                if let v2::FilterPredicate::Exclude(subj) = p
                    && let v2::SubjectRef::Group(inner) = subj.as_mut()
                    && inner.zones == lifted.zones
                {
                    inner.zones.clear();
                }
            }
            return lower_target_object_filter(&lifted, ctx);
        }
        return Err(LoweringError::Unsupported("v2:target:zoneless-card"));
    }

    // Disjunctive target spanning your graveyard and your exiled cards with flashback
    // (e.g. `target instant or sorcery card from your graveyard or exiled card with flashback you own`,
    // Sorceress's Schemes).
    if filter.zones.is_empty()
        && let Some(branches) = filter.predicates.iter().find_map(|p| match p {
            v2::FilterPredicate::AnyOf(b) | v2::FilterPredicate::AnyOfFilters(b)
                if b.len() == 2 =>
            {
                Some(b.as_slice())
            }
            _ => None,
        })
    {
        let is_own_gy = |b: &v2::ObjectFilter| {
            b.zones.len() == 1
                && b.zones[0].zone == v2::ZoneKind::Graveyard
                && matches!(
                    b.zones[0].owner,
                    v2::ZoneOwner::You | v2::ZoneOwner::Default
                )
        };
        let is_owned_exile_flashback = |b: &v2::ObjectFilter| {
            let in_exile = (b.zones.len() == 1 && b.zones[0].zone == v2::ZoneKind::Exile)
                || (b.zones.is_empty()
                    && b.predicates.iter().any(|p| {
                        matches!(
                            p,
                            v2::FilterPredicate::AffectedByPriorAction(
                                v2::PriorActionKind::ExiledThisWay
                            )
                        )
                    }));
            let owned_by_you = matches!(
                b.owner,
                Some(ast::ControllerRelation::You | ast::ControllerRelation::OwnerYou)
            ) || (b.zones.len() == 1
                && matches!(b.zones[0].owner, v2::ZoneOwner::You));
            let has_flashback = b.required_keywords.contains(&v2::KeywordKind::Flashback);
            in_exile && owned_by_you && has_flashback
        };
        let pair = if is_own_gy(&branches[0]) && is_owned_exile_flashback(&branches[1]) {
            Some(&branches[0])
        } else if is_own_gy(&branches[1]) && is_owned_exile_flashback(&branches[0]) {
            Some(&branches[1])
        } else {
            None
        };
        if let Some(gy_branch) = pair {
            let mut gy_only = gy_branch.clone();
            gy_only.zones.clear();
            let gy_filter = lower_object_filter(&gy_only, ctx)?;
            return Ok(BodyTarget::Object {
                zone: TargetZone::OwnGraveyardOrExile {
                    owned_flashback_only: true,
                },
                filter: gy_filter,
            });
        }
    }

    let obj = lower_object_filter(filter, ctx)?;
    Ok(BodyTarget::filtered_permanent(obj))
}

fn apply_zone_owner_to_bf_filter(
    filter: &mut v2::ObjectFilter,
    owner: v2::ZoneOwner,
) -> LowerResult<()> {
    let rel = match owner {
        v2::ZoneOwner::Default
        | v2::ZoneOwner::Any
        | v2::ZoneOwner::SinglePlayer
        | v2::ZoneOwner::All
        | v2::ZoneOwner::EachPlayer => return Ok(()),
        v2::ZoneOwner::You => ast::ControllerRelation::You,
        v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents | v2::ZoneOwner::SingleOpponent => {
            ast::ControllerRelation::Opponent
        }
        v2::ZoneOwner::TargetOpponent => ast::ControllerRelation::TargetOpponent,
        v2::ZoneOwner::TargetPlayer => ast::ControllerRelation::TargetPlayer,
        v2::ZoneOwner::DefendingPlayer => ast::ControllerRelation::DefendingPlayer,
        v2::ZoneOwner::EnchantedPlayer => ast::ControllerRelation::EnchantedPlayer,
        v2::ZoneOwner::ThatPlayer => ast::ControllerRelation::ThatPlayer,
        v2::ZoneOwner::ItsOwner
        | v2::ZoneOwner::TheirOwners
        | v2::ZoneOwner::ItsController
        | v2::ZoneOwner::TheirControllers
        | v2::ZoneOwner::ThatCreatureOwner => {
            return Err(LoweringError::Unsupported("v2:target:bf-owner-ref"));
        }
        v2::ZoneOwner::ThoseOpponents
        | v2::ZoneOwner::ThosePlayers
        | v2::ZoneOwner::TargetPlayers(_)
        | v2::ZoneOwner::TargetOpponents(_)
        | v2::ZoneOwner::UpToOneTargetOpponent
        | v2::ZoneOwner::ChallengeDeck(_)
        | v2::ZoneOwner::PlayerToRight
        | v2::ZoneOwner::PlayerToLeft
        | v2::ZoneOwner::SelfOwnersOpponent
        | v2::ZoneOwner::HandContainingSelf => {
            return Err(LoweringError::Unsupported("v2:stage4c:target:bf-owner-ref"));
        }
    };
    if let Some(existing) = filter.controller {
        if existing != rel {
            return Err(LoweringError::Unsupported(
                "v2:target:conflicting-controller",
            ));
        }
    } else {
        filter.controller = Some(rel);
    }
    Ok(())
}

pub(crate) fn lower_compound_target(
    parts: &[v2::SubjectRef],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(BodyTarget, v2::TargetCount)> {
    let trailing_zones: Option<&[v2::ZoneRef]> = parts.iter().rev().find_map(|p| {
        if let v2::SubjectRef::TargetObject { filter, .. } = p
            && !filter.zones.is_empty()
        {
            Some(filter.zones.as_slice())
        } else {
            None
        }
    });
    let patched_parts: Vec<v2::SubjectRef>;
    let parts: &[v2::SubjectRef] = if let Some(tz) = trailing_zones
        && parts.iter().any(
            |p| matches!(p, v2::SubjectRef::TargetObject { filter, .. } if filter.zones.is_empty()),
        ) {
        patched_parts = parts
            .iter()
            .map(|p| match p {
                v2::SubjectRef::TargetObject {
                    filter,
                    count,
                    another,
                } if filter.zones.is_empty() => {
                    let mut f = (**filter).clone();
                    f.zones = tz.to_vec();
                    v2::SubjectRef::TargetObject {
                        filter: Box::new(f),
                        count: *count,
                        another: *another,
                    }
                }
                other => other.clone(),
            })
            .collect();
        &patched_parts
    } else {
        parts
    };
    if parts.len() == 2 {
        let (a, b) = (&parts[0], &parts[1]);
        if let Some((c1, c2)) = pure_type_target_count(a, ast::CardTypeMask::CREATURE)
            .zip(player_target_count(b, false))
            .or_else(|| {
                player_target_count(a, false)
                    .zip(pure_type_target_count(b, ast::CardTypeMask::CREATURE))
            })
            && let Some(count) = merge_compound_target_counts(c1, c2)
        {
            return Ok((BodyTarget::SINGLE_CREATURE_OR_PLAYER, count));
        }
        if let Some((c1, c2)) = pure_type_target_count(a, ast::CardTypeMask::PLANESWALKER)
            .zip(player_target_count(b, false))
            .or_else(|| {
                player_target_count(a, false)
                    .zip(pure_type_target_count(b, ast::CardTypeMask::PLANESWALKER))
            })
            && let Some(count) = merge_compound_target_counts(c1, c2)
        {
            return Ok((BodyTarget::SINGLE_PLAYER_OR_PLANESWALKER, count));
        }
        if let Some((c1, c2)) = pure_type_target_count(a, ast::CardTypeMask::PLANESWALKER)
            .zip(player_target_count(b, true))
            .or_else(|| {
                player_target_count(a, true)
                    .zip(pure_type_target_count(b, ast::CardTypeMask::PLANESWALKER))
            })
            && let Some(count) = merge_compound_target_counts(c1, c2)
        {
            return Ok((BodyTarget::SINGLE_OPPONENT_OR_PLANESWALKER, count));
        }

        // Merge `target creature(s) or planeswalker(s)` + `target player(s)` into `SINGLE_ANY_TARGET`.
        let cpw_mask = ast::CardTypeMask::CREATURE.union(ast::CardTypeMask::PLANESWALKER);
        let is_cpw_target = |s: &v2::SubjectRef| -> Option<v2::TargetCount> {
            match s {
                v2::SubjectRef::TargetObject {
                    filter,
                    count,
                    another: false,
                } if filter.all_types.is_empty()
                    && filter.any_types == cpw_mask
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
                    && filter.zones.is_empty()
                    && filter.combat.is_none()
                    && filter.tapped.is_none()
                    && filter.token.is_none()
                    && filter.required_keywords.is_empty()
                    && filter.forbidden_keywords.is_empty()
                    && filter.stat_bounds.is_empty()
                    && filter.flags.is_empty()
                    && filter.predicates.is_empty()
                    && !filter.any_spell
                    && !filter.is_ability =>
                {
                    Some(*count)
                }
                _ => None,
            }
        };
        if let Some((c1, c2)) = is_cpw_target(a)
            .zip(player_target_count(b, false))
            .or_else(|| player_target_count(a, false).zip(is_cpw_target(b)))
            && let Some(count) = merge_compound_target_counts(c1, c2)
        {
            return Ok((BodyTarget::SINGLE_ANY_TARGET, count));
        }
    }

    if parts.len() == 3 {
        let creature_c = parts
            .iter()
            .find_map(|s| pure_type_target_count(s, ast::CardTypeMask::CREATURE));
        let pw_c = parts
            .iter()
            .find_map(|s| pure_type_target_count(s, ast::CardTypeMask::PLANESWALKER));
        let player_c = parts.iter().find_map(|s| player_target_count(s, false));
        if let (Some(c1), Some(c2), Some(c3)) = (creature_c, pw_c, player_c)
            && let Some(count) = merge_compound_target_counts(c1, c2)
                .and_then(|c12| merge_compound_target_counts(c12, c3))
        {
            return Ok((BodyTarget::SINGLE_ANY_TARGET, count));
        }
    }

    // Merge object targets in the same zone with identical counts into a coalesced
    // `ObjectFilter` (supporting up to four irreducible disjunctive clauses via `AnyOf`).
    if parts.len() >= 2 {
        let mut common_zone: Option<TargetZone> = None;
        let mut common_tc: Option<v2::TargetCount> = None;
        let mut clauses = Vec::new();
        let mut all_ok = true;
        for part in parts {
            let Ok((BodyTarget::Object { zone, filter }, tc)) = lower_subject_to_target(part, ctx)
            else {
                all_ok = false;
                break;
            };
            match (common_zone, common_tc) {
                (None, None) => {
                    common_zone = Some(zone);
                    common_tc = Some(tc);
                }
                (Some(z), Some(t)) if z == zone && t == tc => {}
                (Some(TargetZone::Battlefield), Some(t))
                    if matches!(
                        zone,
                        TargetZone::AnyGraveyard {
                            opponents_only: false,
                            ..
                        }
                    ) && t == tc =>
                {
                    common_zone = Some(TargetZone::BattlefieldOrAnyGraveyard);
                }
                (
                    Some(TargetZone::AnyGraveyard {
                        opponents_only: false,
                        ..
                    }),
                    Some(t),
                ) if zone == TargetZone::Battlefield && t == tc => {
                    common_zone = Some(TargetZone::BattlefieldOrAnyGraveyard);
                }
                (Some(TargetZone::BattlefieldOrAnyGraveyard), Some(t))
                    if (zone == TargetZone::Battlefield
                        || matches!(
                            zone,
                            TargetZone::AnyGraveyard {
                                opponents_only: false,
                                ..
                            }
                        ))
                        && t == tc => {}
                _ => {
                    all_ok = false;
                    break;
                }
            }
            clauses.extend(filter.iter_clauses().copied());
        }
        if all_ok && let (Some(zone), Some(tc)) = (common_zone, common_tc) {
            let coalesced = coalesce_disjunctive_clauses(clauses);
            if let Some(filter) = EngineObjectFilter::any_of(&coalesced) {
                return Ok((BodyTarget::Object { zone, filter }, tc));
            }
        }
        // Compound target spanning your graveyard + owned exiled card with flashback
        // (e.g. `target instant or sorcery card from your graveyard or exiled card with flashback you own`).
        if parts.len() == 2
            && let (
                Ok((
                    BodyTarget::Object {
                        zone: z0,
                        filter: f0,
                    },
                    tc0,
                )),
                Ok((
                    BodyTarget::Object {
                        zone: z1,
                        filter: f1,
                    },
                    tc1,
                )),
            ) = (
                lower_subject_to_target(&parts[0], ctx),
                lower_subject_to_target(&parts[1], ctx),
            )
            && tc0 == tc1
        {
            let is_exiled_flashback = |z: TargetZone, f: EngineObjectFilter| {
                matches!(
                    z,
                    TargetZone::Exile {
                        owned_flashback_only: true
                    }
                ) || (matches!(z, TargetZone::Exile { .. })
                    && f.iter_clauses().all(|c| {
                        c.flags
                            .contains(spellwake_engine::program::ObjectFilterFlags::HAS_FLASHBACK)
                    }))
            };
            if z0 == TargetZone::OwnGraveyard && is_exiled_flashback(z1, f1) {
                return Ok((
                    BodyTarget::Object {
                        zone: TargetZone::OwnGraveyardOrExile {
                            owned_flashback_only: true,
                        },
                        filter: f0,
                    },
                    tc0,
                ));
            }
            if z1 == TargetZone::OwnGraveyard && is_exiled_flashback(z0, f0) {
                return Ok((
                    BodyTarget::Object {
                        zone: TargetZone::OwnGraveyardOrExile {
                            owned_flashback_only: true,
                        },
                        filter: f1,
                    },
                    tc0,
                ));
            }
        }
    }

    Err(LoweringError::Unsupported("v2:target:compound-subject"))
}

/// Lower a [`v2::SubjectRef`] into a composable toolbox [`ObjectQuery`].
pub(crate) fn lower_subject_to_query(
    subject: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ObjectQuery> {
    ctx.has_object_target = acc.target_set && target_is_object_like(&acc.target);
    ctx.has_spell_target = acc.target_set && target_is_spell_like(&acc.target);
    match subject {
        v2::SubjectRef::SelfObject => Ok(ObjectQuery::Source),
        v2::SubjectRef::GrantingSource => Ok(ObjectQuery::GrantingSource),
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::OnePile) => {
            if let Some((chosen, _)) = ctx.bindings.last_chosen_pile {
                Ok(ObjectQuery::Bound(chosen))
            } else if ctx.bindings.last_partition.is_some()
                || ctx.bindings.last_explicit_piles.is_some()
            {
                let (chosen, _) = crate::v2_lowering::zone_op::emit_choose_pile(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    acc,
                    ctx,
                )?;
                Ok(ObjectQuery::Bound(chosen))
            } else {
                Err(LoweringError::Unsupported("v2:subject:one-pile"))
            }
        }
        v2::SubjectRef::All(f) | v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f)
            if f.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::FirstAlphabeticallyAmong(_)
                        | v2::FilterPredicate::LongestNameAmong
                )
            }) =>
        {
            let mut stripped = (**f).clone();
            let mut extracted: Option<(NameExtremumKind, Option<Box<v2::ObjectFilter>>)> = None;
            let mut idx = 0usize;
            while idx < stripped.predicates.len() {
                match &stripped.predicates[idx] {
                    v2::FilterPredicate::FirstAlphabeticallyAmong(among) => {
                        extracted =
                            Some((NameExtremumKind::FirstAlphabetically, Some(among.clone())));
                        stripped.predicates.remove(idx);
                        break;
                    }
                    v2::FilterPredicate::LongestNameAmong => {
                        extracted = Some((NameExtremumKind::LongestName, None));
                        stripped.predicates.remove(idx);
                        break;
                    }
                    _ => idx += 1,
                }
            }
            let Some((metric, among_opt)) = extracted else {
                return Err(LoweringError::Unsupported("v2:filter:pred:wave3"));
            };
            let stripped_subj = match subject {
                v2::SubjectRef::All(_) => v2::SubjectRef::All(Box::new(stripped)),
                v2::SubjectRef::Group(_) => v2::SubjectRef::Group(Box::new(stripped)),
                v2::SubjectRef::Each(_) => v2::SubjectRef::Each(Box::new(stripped)),
                _ => return Err(LoweringError::Unsupported("v2:filter:pred:wave3")),
            };
            let base = lower_subject_to_query(&stripped_subj, acc, ctx)?;
            let among = match among_opt {
                Some(among_flt) => Some(Box::new(lower_subject_to_query(
                    &v2::SubjectRef::All(among_flt),
                    acc,
                    ctx,
                )?)),
                None => None,
            };
            Ok(ObjectQuery::NameExtremum {
                source: Box::new(base),
                among,
                metric,
            })
        }
        v2::SubjectRef::All(f)
        | v2::SubjectRef::Group(f)
        | v2::SubjectRef::Each(f)
        | v2::SubjectRef::Counted { filter: f, .. }
            if f.predicates
                .iter()
                .any(|p| matches!(p, v2::FilterPredicate::HasMostVotes)) =>
        {
            if let Some(slot) = ctx.vote_most_binding {
                Ok(ObjectQuery::Bound(slot))
            } else {
                Err(LoweringError::Unsupported("v2:filter:pred:has-most-votes"))
            }
        }
        v2::SubjectRef::All(f)
        | v2::SubjectRef::Group(f)
        | v2::SubjectRef::Each(f)
        | v2::SubjectRef::Counted { filter: f, .. }
            if f.predicates
                .iter()
                .any(|p| matches!(p, v2::FilterPredicate::InChosenPile)) =>
        {
            let chosen = if let Some((c, _)) = ctx.bindings.last_chosen_pile {
                c
            } else if ctx.bindings.last_partition.is_some()
                || ctx.bindings.last_explicit_piles.is_some()
            {
                let chooser = if ctx.in_loop_player {
                    PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer)
                } else if let Some(rp) = ctx.last_player_target {
                    PlayerSelector::Resolving(rp)
                } else {
                    PlayerSelector::Resolving(ResolvingPlayer::Controller)
                };
                let (c, _) = crate::v2_lowering::zone_op::emit_choose_pile(chooser, acc, ctx)?;
                c
            } else {
                return Err(LoweringError::Unsupported("v2:filter:pred:in-chosen-pile"));
            };
            let mut stripped = (**f).clone();
            stripped
                .predicates
                .retain(|p| !matches!(p, v2::FilterPredicate::InChosenPile));
            let base = ObjectQuery::Bound(chosen);
            if stripped.all_types.is_empty()
                && stripped.any_types.is_empty()
                && stripped.forbidden_types.is_empty()
                && stripped.subtypes.is_empty()
                && stripped.predicates.is_empty()
                && stripped.controller.is_none()
            {
                Ok(base)
            } else {
                let ef = lower_object_filter_resolving_attached_target(&stripped, acc, ctx)?;
                Ok(ObjectQuery::Filtered {
                    source: Box::new(base),
                    filter: Box::new(ef),
                })
            }
        }
        v2::SubjectRef::All(f)
        | v2::SubjectRef::Group(f)
        | v2::SubjectRef::Each(f)
        | v2::SubjectRef::Counted { filter: f, .. }
            if f.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::Exclude(excl)
                        if matches!(
                            excl.as_ref(),
                            v2::SubjectRef::Group(inner)
                                | v2::SubjectRef::All(inner)
                                | v2::SubjectRef::Each(inner)
                                if inner
                                    .predicates
                                    .iter()
                                    .any(|ip| matches!(ip, v2::FilterPredicate::InChosenPile))
                        )
                )
            }) =>
        {
            let other = if let Some((_, o)) = ctx.bindings.last_chosen_pile {
                o
            } else if ctx.bindings.last_partition.is_some()
                || ctx.bindings.last_explicit_piles.is_some()
            {
                let chooser = if ctx.in_loop_player {
                    PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer)
                } else if let Some(rp) = ctx.last_player_target {
                    PlayerSelector::Resolving(rp)
                } else if ctx.in_trigger {
                    PlayerSelector::Resolving(ResolvingPlayer::ActivePlayer)
                } else {
                    PlayerSelector::Resolving(ResolvingPlayer::Controller)
                };
                let (_, o) = crate::v2_lowering::zone_op::emit_choose_pile(chooser, acc, ctx)?;
                o
            } else {
                return Err(LoweringError::Unsupported("v2:filter:pred:in-chosen-pile"));
            };
            let mut stripped = (**f).clone();
            stripped.predicates.retain(|p| {
                !matches!(
                    p,
                    v2::FilterPredicate::Exclude(excl)
                        if matches!(
                            excl.as_ref(),
                            v2::SubjectRef::Group(inner)
                                | v2::SubjectRef::All(inner)
                                | v2::SubjectRef::Each(inner)
                                if inner
                                    .predicates
                                    .iter()
                                    .any(|ip| matches!(ip, v2::FilterPredicate::InChosenPile))
                        )
                )
            });
            let base = ObjectQuery::Bound(other);
            if stripped.all_types.is_empty()
                && stripped.any_types.is_empty()
                && stripped.forbidden_types.is_empty()
                && stripped.subtypes.is_empty()
                && stripped.predicates.is_empty()
                && stripped.controller.is_none()
            {
                Ok(base)
            } else {
                let ef = lower_object_filter_resolving_attached_target(&stripped, acc, ctx)?;
                Ok(ObjectQuery::Filtered {
                    source: Box::new(base),
                    filter: Box::new(ef),
                })
            }
        }
        v2::SubjectRef::Anaphora(anaph) => lower_anaphora_to_query(*anaph, acc, ctx),
        v2::SubjectRef::AnyTarget => {
            acc.register_target(BodyTarget::SINGLE_ANY_TARGET, v2::TargetCount::Exact(1))?;
            ctx.has_object_target = true;
            Ok(ObjectQuery::Targets)
        }
        v2::SubjectRef::AnyTargetCounted { count, another } => {
            if !acc.target_set && !*another && matches!(count, v2::TargetCount::Exact(1)) {
                acc.register_target(BodyTarget::SINGLE_ANY_TARGET, v2::TargetCount::Exact(1))?;
                ctx.has_object_target = true;
                return Ok(ObjectQuery::Targets);
            }
            if !acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)) {
                let (min, max) = lower_target_count_bounds(*count)?;
                let slot_id = ctx.alloc_binding()?;
                let mut slot =
                    TargetSlotSpec::new(SingleTargetKind::SINGLE_ANY_TARGET, min, max, slot_id);
                if *another
                    && let BodyTarget::MultiTarget(spec) = &acc.target
                    && !spec.slots.is_empty()
                {
                    let prev_idx = u8::try_from(spec.slots.len() - 1)
                        .map_err(|_| LoweringError::Unsupported("v2:multiple-distinct-targets"))?;
                    slot = slot.with_relation(TargetSlotRelation::DistinctFromSlot(prev_idx));
                }
                acc.register_multi_slot(slot)?;
                ctx.has_object_target = true;
                return Ok(ObjectQuery::Bound(slot_id));
            }
            Err(LoweringError::Unsupported("v2:multiple-distinct-targets"))
        }
        v2::SubjectRef::TargetObject {
            filter,
            count,
            another,
        } => {
            if has_target_filter_extras(filter, *count, ctx) {
                let slot_id = register_target_object_slot(filter, *count, *another, acc, ctx)?;
                return Ok(ObjectQuery::Bound(slot_id));
            }
            let (after_chooser, chosen_player) = split_of_chosen_player(filter);
            let stripped_subj;
            let effective_subj = if chosen_player == Some(v2::PlayerRef::You) {
                stripped_subj = v2::SubjectRef::TargetObject {
                    filter: Box::new(after_chooser),
                    count: *count,
                    another: *another,
                };
                &stripped_subj
            } else {
                subject
            };
            let (target, count) = lower_subject_to_target(effective_subj, ctx)?;
            if !acc.target_set {
                acc.first_target_effect_seq = Some(ctx.effect_statement_seq);
            }
            // CR 115.3: Each distinct occurrence of an identical `"target <filter>"` across
            // separate top-level effect statements (e.g. Seeds of Strength's three "Target
            // creature gets +1/+1" paragraphs) is an independent target slot. References within
            // the same statement or distinct two-target templates (Fight, MustBlock) keep their
            // dedicated lowerers.
            let is_distinct_target_statement = acc.target_set
                && (matches!(acc.target, BodyTarget::MultiTarget(_))
                    || (ctx.inside_control_flow_depth == 0
                        && !*another
                        && acc.target == target
                        && matches!(count, v2::TargetCount::Exact(1))
                        && acc
                            .first_target_effect_seq
                            .is_some_and(|first| first != ctx.effect_statement_seq)));
            if is_distinct_target_statement
                && let Some(kind) = SingleTargetKind::from_body_target(&target)
            {
                if !matches!(acc.target, BodyTarget::MultiTarget(_)) {
                    let prev_bind = ctx.alloc_binding()?;
                    acc.promote_legacy_target_to_multi(prev_bind)?;
                }
                let (min, max) = lower_target_count_bounds(count)?;
                let slot_id = ctx.alloc_binding()?;
                let mut slot = TargetSlotSpec::new(kind, min, max, slot_id);
                if *another
                    && let BodyTarget::MultiTarget(spec) = &acc.target
                    && !spec.slots.is_empty()
                {
                    let prev_idx = u8::try_from(spec.slots.len() - 1)
                        .map_err(|_| LoweringError::Unsupported("v2:multiple-distinct-targets"))?;
                    slot = slot.with_relation(TargetSlotRelation::DistinctFromSlot(prev_idx));
                }
                acc.register_multi_slot(slot)?;
                ctx.has_object_target = true;
                return Ok(ObjectQuery::Bound(slot_id));
            }
            acc.register_target(target, count)?;
            ctx.has_object_target = acc.target_set && target_is_object_like(&acc.target);
            ctx.has_spell_target = acc.target_set && target_is_spell_like(&acc.target);
            Ok(ObjectQuery::Targets)
        }
        v2::SubjectRef::Each(filter)
        | v2::SubjectRef::All(filter)
        | v2::SubjectRef::Group(filter) => lower_group_filter_to_query(filter, acc, ctx),
        v2::SubjectRef::Counted { filter, count } => {
            if let Some(target) = scan_value_expr_player_target(&count.count) {
                acc.register_target(target, v2::TargetCount::Exact(1))?;
            }
            let base = lower_group_filter_to_query(filter, acc, ctx)?;
            let max_expr = if count.any_number {
                EngineValueExpr::literal(i64::from(u16::MAX))
            } else {
                lower_value_expr(&count.count, ctx)?
            };
            if count.up_to || count.any_number {
                let chooser = if ctx.in_loop_player
                    && (filter.controller == Some(ast::ControllerRelation::ThatPlayer)
                        || filter
                            .zones
                            .iter()
                            .any(|z| z.owner == v2::ZoneOwner::ThatPlayer))
                {
                    ResolvingPlayer::LoopPlayer
                } else {
                    ResolvingPlayer::Controller
                };
                let slot = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(chooser),
                    domain: PromptDomain::Objects {
                        query: base,
                        min: Box::new(EngineValueExpr::literal(0)),
                        max: Box::new(max_expr),
                        constraint: None,
                        max_total_power: None,
                        min_total_power: None,
                        hidden: false,
                        append_bindings: false,
                    },
                    category: ChoiceCategory::Generic,
                    bind_to: slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })));
                return Ok(ObjectQuery::Bound(slot));
            }
            Ok(ObjectQuery::Take {
                source: Box::new(base),
                count: Box::new(max_expr),
            })
        }
        v2::SubjectRef::HandOf(player) => {
            let ps = lower_player_ref(*player, acc, ctx)?;
            Ok(ObjectQuery::zone(
                QueryZone::Hand(Box::new(ps)),
                EngineObjectFilter::any(),
            ))
        }
        v2::SubjectRef::BothPairedCreatures => {
            if acc.target_set {
                Ok(ObjectQuery::TargetsWithPairedPartner)
            } else if ctx.in_trigger && ctx.trigger_has_object_subject {
                if ctx.attached_host_antecedent || ctx.trigger_host_is_attached {
                    Ok(ObjectQuery::Union(vec![
                        ObjectQuery::AttachedHost,
                        ObjectQuery::TriggerSubject,
                    ]))
                } else if ctx.self_antecedent {
                    Ok(ObjectQuery::Union(vec![
                        ObjectQuery::Source,
                        ObjectQuery::TriggerSubject,
                    ]))
                } else {
                    Err(LoweringError::Unsupported(
                        "v2:subject:both-paired-creatures",
                    ))
                }
            } else {
                Err(LoweringError::Unsupported(
                    "v2:subject:both-paired-creatures",
                ))
            }
        }
        v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. } => {
            if parts.is_empty() {
                return Err(LoweringError::Unsupported("v2:subject:empty-compound"));
            }
            let targeting_count = parts.iter().filter(|p| subject_is_targeting(p)).count();
            if targeting_count == parts.len() {
                let (target, count) = lower_compound_target(parts, ctx)?;
                acc.register_target(target, count)?;
                ctx.has_object_target = acc.target_set && target_is_object_like(&acc.target);
                ctx.has_spell_target = acc.target_set && target_is_spell_like(&acc.target);
                return Ok(ObjectQuery::Targets);
            }
            if targeting_count == 1 {
                // Lower the single targeting part first so subsequent non-targeting parts
                // (e.g. `all other creatures with the same name as that creature`,
                // `all Auras attached to it`, or `this creature`) see `acc.target_set`.
                let mut queries = Vec::with_capacity(parts.len());
                for part in parts.iter().filter(|p| subject_is_targeting(p)) {
                    queries.push(lower_subject_to_query(part, acc, ctx)?);
                }
                for part in parts.iter().filter(|p| !subject_is_targeting(p)) {
                    queries.push(lower_subject_to_query(part, acc, ctx)?);
                }
                return Ok(ObjectQuery::Union(queries));
            }
            if targeting_count > 1 {
                let trailing_zones: Option<&[v2::ZoneRef]> = parts.iter().rev().find_map(|p| {
                    if let v2::SubjectRef::TargetObject { filter, .. } = p
                        && !filter.zones.is_empty()
                    {
                        Some(filter.zones.as_slice())
                    } else {
                        None
                    }
                });
                let patched_parts: Vec<v2::SubjectRef>;
                let effective_parts: &[v2::SubjectRef] = if let Some(tz) = trailing_zones
                    && parts.iter().any(|p| {
                        matches!(p, v2::SubjectRef::TargetObject { filter, .. } if filter.zones.is_empty())
                    })
                {
                    patched_parts = parts
                        .iter()
                        .map(|p| match p {
                            v2::SubjectRef::TargetObject {
                                filter,
                                count,
                                another,
                            } if filter.zones.is_empty() => {
                                let mut f = (**filter).clone();
                                f.zones = tz.to_vec();
                                v2::SubjectRef::TargetObject {
                                    filter: Box::new(f),
                                    count: *count,
                                    another: *another,
                                }
                            }
                            other => other.clone(),
                        })
                        .collect();
                    &patched_parts
                } else {
                    parts
                };
                let (target, count) = lower_compound_target(effective_parts, ctx)?;
                acc.register_target(target, count)?;
                ctx.has_object_target = acc.target_set && target_is_object_like(&acc.target);
                ctx.has_spell_target = acc.target_set && target_is_spell_like(&acc.target);
                return Ok(ObjectQuery::Targets);
            }
            let mut queries = Vec::with_capacity(parts.len());
            if matches!(parts.first(), Some(v2::SubjectRef::SelfObject)) {
                queries.push(lower_subject_to_query(&parts[0], acc, ctx)?);
                let prev_self_ant = ctx.self_antecedent;
                ctx.self_antecedent = true;
                let rest_res: LowerResult<()> = (|| {
                    for part in &parts[1..] {
                        queries.push(lower_subject_to_query(part, acc, ctx)?);
                    }
                    Ok(())
                })();
                ctx.self_antecedent = prev_self_ant;
                rest_res?;
            } else if matches!(
                parts.first(),
                Some(v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EnchantedCreature
                        | v2::AnaphoraRef::EquippedCreature
                        | v2::AnaphoraRef::EnchantedPermanent
                ))
            ) {
                queries.push(lower_subject_to_query(&parts[0], acc, ctx)?);
                let prev_host_ant = ctx.attached_host_antecedent;
                ctx.attached_host_antecedent = true;
                let rest_res: LowerResult<()> = (|| {
                    for part in &parts[1..] {
                        queries.push(lower_subject_to_query(part, acc, ctx)?);
                    }
                    Ok(())
                })();
                ctx.attached_host_antecedent = prev_host_ant;
                rest_res?;
            } else {
                for part in parts {
                    queries.push(lower_subject_to_query(part, acc, ctx)?);
                }
            }
            Ok(ObjectQuery::Union(queries))
        }
        v2::SubjectRef::TargetPlayer { .. } => {
            Err(LoweringError::Unsupported("v2:subject:player-as-object"))
        }
        v2::SubjectRef::Player(_) => Err(LoweringError::Unsupported("v2:subject:player-as-object")),
        v2::SubjectRef::OneOfThem(_) => Err(LoweringError::Unsupported("v2:subject:one-of-them")),
        v2::SubjectRef::PlayersDealtCombatDamageBy { .. } => Err(LoweringError::Unsupported(
            "v2:subject:players-dealt-combat-damage",
        )),
        v2::SubjectRef::PlayerWhoControls { .. } => {
            Err(LoweringError::Unsupported("v2:subject:player-who-controls"))
        }
        v2::SubjectRef::TopCardOf(zone) => {
            if zone.zone != v2::ZoneKind::Library {
                return Err(LoweringError::Unsupported(
                    "v2:subject:top-card-non-library",
                ));
            }
            let qz = lower_zone_ref(*zone, acc, ctx)?;
            Ok(ObjectQuery::ZoneScan {
                zone: qz,
                filter: Box::new(EngineObjectFilter::any()),
                slice: QuerySlice::Top(Box::new(EngineValueExpr::literal(1))),
            })
        }
        v2::SubjectRef::BottomCardOf(zone) => {
            if zone.zone != v2::ZoneKind::Library {
                return Err(LoweringError::Unsupported(
                    "v2:subject:bottom-card-non-library",
                ));
            }
            let qz = lower_zone_ref(*zone, acc, ctx)?;
            Ok(ObjectQuery::ZoneScan {
                zone: qz,
                filter: Box::new(EngineObjectFilter::any()),
                slice: QuerySlice::Bottom(Box::new(EngineValueExpr::literal(1))),
            })
        }
        v2::SubjectRef::PlayerWithCondition { .. } => Err(LoweringError::Unsupported(
            "v2:subject:player-with-condition",
        )),
        v2::SubjectRef::TargetPlayersWithCondition { .. } => Err(LoweringError::Unsupported(
            "v2:subject:target-players-with-condition",
        )),
        v2::SubjectRef::PlayerOtherThanController { .. } => Err(LoweringError::Unsupported(
            "v2:subject:player-other-than-controller",
        )),
        v2::SubjectRef::LastChosenCard => {
            if let Some(binding) = ctx.last_moved_binding {
                Ok(ObjectQuery::Bound(binding))
            } else {
                Err(LoweringError::Unsupported("v2:subject:last-chosen-card"))
            }
        }
        v2::SubjectRef::ExiledCardsUsedToCraft => Err(LoweringError::Unsupported(
            "v2:subject:exiled-cards-used-to-craft",
        )),
        v2::SubjectRef::LastDamageSourceController { .. } => Err(LoweringError::Unsupported(
            "v2:subject:last-damage-source-controller",
        )),
        v2::SubjectRef::DroppedCards => {
            ctx.require_tabletop_honor_system()?;
            if let Some(binding) = ctx.last_moved_binding {
                Ok(ObjectQuery::Bound(binding))
            } else {
                Ok(ObjectQuery::LastMoved)
            }
        }
        v2::SubjectRef::ClosestPermanentPointedTo => {
            ctx.require_tabletop_honor_system()?;
            let slot = ctx.alloc_binding()?;
            let mut domain_clause = spellwake_engine::program::ObjectClause::any();
            domain_clause.source_relation =
                spellwake_engine::program::SourceRelation::OtherThanAbilitySource;
            let domain_filter = EngineObjectFilter::from_clause(domain_clause);
            acc.push(Instruction::PromptChoice(Box::new(
                spellwake_engine::toolbox::PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    domain: spellwake_engine::toolbox::PromptDomain::Objects {
                        query: ObjectQuery::zone(QueryZone::Battlefield, domain_filter),
                        min: Box::new(EngineValueExpr::literal(1)),
                        max: Box::new(EngineValueExpr::literal(1)),
                        constraint: None,
                        max_total_power: None,
                        min_total_power: None,
                        hidden: false,
                        append_bindings: false,
                    },
                    category: spellwake_engine::toolbox::ChoiceCategory::TabletopHonorSystem,
                    bind_to: slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                },
            )));
            ctx.last_moved_binding = Some(slot);
            Ok(ObjectQuery::Bound(slot))
        }
        v2::SubjectRef::AttackedPlayerOrPlaneswalker { .. } => {
            Err(LoweringError::Unsupported("v2:subject:player-as-object"))
        }
        v2::SubjectRef::CardFromOutsideGame => {
            Err(LoweringError::Unsupported("v2:subject:wave5-unsupported"))
        }
    }
}

fn binding_origin_is_draw(instructions: &[Instruction], binding: BindingId) -> bool {
    instructions.iter().any(|ins| match ins {
        Instruction::DrawCards(spec) => spec.bind_drawn == Some(binding),
        Instruction::ForEach { body, .. } | Instruction::ForEachPlayerQuery { body, .. } => {
            binding_origin_is_draw(&body.instructions, binding)
        }
        Instruction::RepeatLoop(spec) => binding_origin_is_draw(&spec.body.instructions, binding),
        _ => false,
    })
}

fn binding_origin_is_battlefield_object_choice(
    instructions: &[Instruction],
    binding: BindingId,
) -> bool {
    instructions.iter().any(|ins| match ins {
        Instruction::PromptChoice(spec) => {
            spec.bind_to == binding
                && matches!(
                    &spec.domain,
                    PromptDomain::Objects {
                        query: ObjectQuery::ZoneScan {
                            zone: QueryZone::Battlefield,
                            ..
                        },
                        ..
                    }
                )
        }
        Instruction::ForEach { body, .. } | Instruction::ForEachPlayerQuery { body, .. } => {
            binding_origin_is_battlefield_object_choice(&body.instructions, binding)
        }
        Instruction::RepeatLoop(spec) => {
            binding_origin_is_battlefield_object_choice(&spec.body.instructions, binding)
        }
        _ => false,
    })
}

fn binding_origin_is_mill(instructions: &[Instruction], binding: BindingId) -> bool {
    instructions.iter().any(|ins| match ins {
        Instruction::ZoneOp(spec) => {
            spec.bind_moved == Some(binding)
                && matches!(
                    spec.destination,
                    EngineZoneDest::Graveyard {
                        semantics: GraveyardSemantics::Mill
                    }
                )
        }
        Instruction::ForEach { body, .. } | Instruction::ForEachPlayerQuery { body, .. } => {
            binding_origin_is_mill(&body.instructions, binding)
        }
        Instruction::RepeatLoop(spec) => binding_origin_is_mill(&spec.body.instructions, binding),
        _ => false,
    })
}

fn binding_origin_is_object_choice(instructions: &[Instruction], binding: BindingId) -> bool {
    instructions.iter().any(|ins| match ins {
        Instruction::PromptChoice(spec) => {
            spec.bind_to == binding && matches!(spec.domain, PromptDomain::Objects { .. })
        }
        Instruction::ForEach { body, .. } | Instruction::ForEachPlayerQuery { body, .. } => {
            binding_origin_is_object_choice(&body.instructions, binding)
        }
        Instruction::RepeatLoop(spec) => {
            binding_origin_is_object_choice(&spec.body.instructions, binding)
        }
        _ => false,
    })
}

fn instruction_creates_tokens(ins: &Instruction) -> bool {
    match ins {
        Instruction::CreateTokens { .. } => true,
        Instruction::MutateObject(spec)
            if matches!(
                spec.op,
                spellwake_engine::toolbox::ObjectMutation::TokenAttach(
                    spellwake_engine::toolbox::TokenAttachOp::CreateCopy(_)
                )
            ) =>
        {
            true
        }
        Instruction::ForEach { body, .. } | Instruction::ForEachPlayerQuery { body, .. } => {
            body.instructions.iter().any(instruction_creates_tokens)
        }
        Instruction::RepeatLoop(spec) => spec
            .body
            .instructions
            .iter()
            .any(instruction_creates_tokens),
        _ => false,
    }
}

fn immediately_preceded_by_create_tokens(instructions: &[Instruction]) -> bool {
    for ins in instructions.iter().rev() {
        match ins {
            Instruction::CreateTokens { .. } => return true,
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    spellwake_engine::toolbox::ObjectMutation::TokenAttach(
                        spellwake_engine::toolbox::TokenAttachOp::CreateCopy(_)
                    )
                ) =>
            {
                return true;
            }
            Instruction::ApplyContinuous(spec)
                if matches!(spec.selector, Some(ObjectQuery::CreatedTokens)) => {}
            Instruction::MutateObject(spec)
                if matches!(spec.source, ObjectQuery::CreatedTokens) => {}
            Instruction::SetObjectTag { query, .. }
                if matches!(&**query, ObjectQuery::CreatedTokens) => {}
            Instruction::ScheduleDelayedStepTrigger { .. }
            | Instruction::BranchCondition { .. } => {}
            Instruction::PromptChoice(spec)
                if matches!(
                    spec.domain,
                    spellwake_engine::toolbox::PromptDomain::Number { .. }
                ) => {}
            _ => return false,
        }
    }
    false
}

pub(crate) fn lower_anaphora_to_query(
    anaph: v2::AnaphoraRef,
    acc: &BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<ObjectQuery> {
    let has_obj_target = acc.target_set && target_is_object_like(&acc.target);
    match anaph {
        v2::AnaphoraRef::It
        | v2::AnaphoraRef::Them
        | v2::AnaphoraRef::ThatCreature
        | v2::AnaphoraRef::ThatPermanent
        | v2::AnaphoraRef::ThatCard
        | v2::AnaphoraRef::ThatSpell
        | v2::AnaphoraRef::ThatToken
        | v2::AnaphoraRef::ThatLand
        | v2::AnaphoraRef::ThatObject
        | v2::AnaphoraRef::ReturnedObject
        | v2::AnaphoraRef::ThoseCreatures
        | v2::AnaphoraRef::ThosePermanents
        | v2::AnaphoraRef::ThoseCards => {
            // Inside a `ForEach` object loop (e.g. "For each of those creatures, its controller
            // reveals cards from the top of their library until they reveal a creature card, puts
            // that card onto the battlefield"), a reveal or choice performed inside the current
            // loop body binds `last_moved_binding` in `acc.instructions`; subsequent `that card` /
            // `those cards` refers to that newly bound card(s) rather than the outer loop object.
            // Guard strictly on `ctx.in_loop_object.is_some()` and use `ctx.last_moved_binding`
            // so outside a loop (or after a subsequent `PromptChoice` like Thoughtseize) an
            // earlier `last_reveal_binding` never shadows a newer chosen-card binding.
            if ctx.in_loop_object.is_some()
                && matches!(
                    anaph,
                    v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::ThoseCards
                )
                && let Some(moved_slot) = ctx.last_moved_binding
                && Some(moved_slot) != ctx.in_loop_object
                && acc.instructions.iter().any(|ins| match ins {
                    Instruction::ZoneOp(spec) => spec.bind_moved == Some(moved_slot),
                    Instruction::PromptChoice(spec) => spec.bind_to == moved_slot,
                    _ => false,
                })
            {
                return Ok(ObjectQuery::Bound(moved_slot));
            }
            if let Some(binding) = ctx.in_loop_object {
                return Ok(ObjectQuery::Bound(binding));
            }
            if let Some(rel_ref) = ctx.paired_partner_antecedent
                && matches!(
                    anaph,
                    v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                )
            {
                return Ok(ObjectQuery::ZoneScan {
                    zone: QueryZone::Battlefield,
                    filter: Box::new(EngineObjectFilter::creature().with_relation_predicate(
                        spellwake_engine::program::ObjectRelationPredicate {
                            property: spellwake_engine::program::SharedObjectProperty::PairedWith,
                            reference: rel_ref,
                            negated: false,
                            match_all: false,
                        },
                    )),
                    slice: QuerySlice::All,
                });
            }
            // An immediate follow-up to `CreateTokens` (e.g. "Target player creates a token.
            // Sacrifice it" or "Create a token. Put a counter on it.") refers to the created
            // token rather than an earlier unconsumed target.
            if matches!(
                anaph,
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::Them
                    | v2::AnaphoraRef::ThatToken
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
                    | v2::AnaphoraRef::ThoseCreatures
                    | v2::AnaphoraRef::ThosePermanents
            ) && immediately_preceded_by_create_tokens(&acc.instructions)
            {
                return Ok(ObjectQuery::CreatedTokens);
            }
            // CR 400.7: An anaphora (`it` / `that spell` / `that card`) following `StackOp(Counter)`
            // refers to the countered card in its new zone (`ObjectQuery::LastMoved`, populated by
            // `StackOpKind::Counter` with the new zone incarnation) rather than the now-gone stack target.
            if matches!(
                anaph,
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatSpell
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ThatObject
            ) && acc.instructions.iter().any(|ins| {
                matches!(
                    ins,
                    Instruction::StackOp(spec)
                        if matches!(spec.op, spellwake_engine::toolbox::StackOpKind::Counter { .. })
                )
            }) {
                return Ok(ObjectQuery::LastMoved);
            }
            // When an explicit target was chosen (e.g. `Choose target ...`) and no instruction
            // has consumed `ObjectQuery::Targets` yet, a non-targeting intervening zone move
            // (such as Mill or Sacrifice on Drown in Filth, Victimize, Daretti) must not shadow
            // the chosen target.
            if has_obj_target && !acc.instructions.iter().any(Instruction::uses_mode_target) {
                return Ok(ObjectQuery::Targets);
            }
            // An immediate follow-up `"it"` after an in-place tap/untap self-mutation (e.g. "untap
            // this creature, then transform it" on Civilized Scholar) refers to `Source` rather than
            // an earlier moved-card binding such as a discarded card.
            if matches!(anaph, v2::AnaphoraRef::It)
                && matches!(
                    acc.instructions.last(),
                    Some(Instruction::MutateObject(spec))
                        if matches!(spec.source, ObjectQuery::Source)
                            && matches!(
                                spec.op,
                                spellwake_engine::toolbox::ObjectMutation::TapState(_)
                            )
                )
            {
                return Ok(ObjectQuery::Source);
            }
            if let Some(binding) = ctx.last_moved_binding {
                if binding_origin_is_draw(&acc.instructions, binding)
                    && let Some(chosen_slot) = ctx.bindings.last_player_chosen_object_binding
                    && (matches!(
                        anaph,
                        v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatLand
                            | v2::AnaphoraRef::ThoseCreatures
                            | v2::AnaphoraRef::ThosePermanents
                    ) || (matches!(anaph, v2::AnaphoraRef::Them | v2::AnaphoraRef::It)
                        && binding_origin_is_battlefield_object_choice(
                            &acc.instructions,
                            chosen_slot,
                        )))
                {
                    return Ok(ObjectQuery::Bound(chosen_slot));
                }
                if has_obj_target
                    && matches!(
                        anaph,
                        v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatLand
                            | v2::AnaphoraRef::ThatObject
                            | v2::AnaphoraRef::ThoseCreatures
                            | v2::AnaphoraRef::ThosePermanents
                    )
                    && binding_origin_is_mill(&acc.instructions, binding)
                {
                    return Ok(ObjectQuery::Targets);
                }
                if (ctx.link_exiles_to_source || ctx.intervening_if_linked_exile)
                    && ctx.in_trigger
                    && matches!(anaph, v2::AnaphoraRef::ThoseCards)
                    && (ctx.intervening_if_linked_exile
                        || acc.instructions.iter().any(|ins| {
                            matches!(
                                ins,
                                Instruction::ZoneOp(spec)
                                    if spec.bind_moved == Some(binding)
                                        && matches!(spec.source, ObjectQuery::Source)
                            )
                        }))
                {
                    return Ok(ObjectQuery::LinkedExile { group: None });
                }
                return Ok(ObjectQuery::Bound(binding));
            }
            if let BodyTarget::MultiTarget(spec) = &acc.target
                && let Some(slot) = spec
                    .slots
                    .iter()
                    .rev()
                    .find(|s| !matches!(s.kind, SingleTargetKind::Player { .. }))
            {
                return Ok(ObjectQuery::Bound(slot.bind_to));
            }
            if has_obj_target {
                return Ok(ObjectQuery::Targets);
            }
            if let Some((tag_key, tag_zone)) = &ctx.delayed_tag_key {
                return Ok(ObjectQuery::Tagged {
                    key: tag_key.clone(),
                    value: Some(spellwake_engine::toolbox::TagValue::Unit),
                    zone: tag_zone.clone(),
                    filter: None,
                });
            }
            if ctx.last_antecedent_is_source
                && matches!(
                    anaph,
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatLand
                        | v2::AnaphoraRef::ThatObject
                )
            {
                return Ok(ObjectQuery::Source);
            }
            if ctx.attached_host_antecedent
                && ctx.self_antecedent
                && matches!(
                    anaph,
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatLand
                        | v2::AnaphoraRef::ThatObject
                )
            {
                return Ok(ObjectQuery::AttachedHost);
            }
            if ctx.self_antecedent
                && matches!(
                    anaph,
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatLand
                        | v2::AnaphoraRef::ThatObject
                )
                && acc.instructions.iter().rev().any(|ins| match ins {
                    Instruction::MutateObject(spec) => {
                        matches!(spec.source, ObjectQuery::AttachedHost)
                    }
                    Instruction::ApplyContinuous(spec) => {
                        matches!(spec.selector, Some(ObjectQuery::AttachedHost))
                    }
                    Instruction::ZoneOp(spec) => matches!(spec.source, ObjectQuery::AttachedHost),
                    _ => false,
                })
            {
                return Ok(ObjectQuery::AttachedHost);
            }
            if matches!(anaph, v2::AnaphoraRef::ThatToken)
                && (ctx.bindings.has_created_tokens
                    || ctx.player_created_tokens_track.is_some()
                    || acc.instructions.iter().any(instruction_creates_tokens))
            {
                if let Some(ref key) = ctx.player_created_tokens_track {
                    return Ok(ObjectQuery::StateTrackObjects {
                        key: Box::new(key.clone()),
                        index: None,
                    });
                }
                return Ok(ObjectQuery::CreatedTokens);
            }
            if ctx.bindings.has_created_tokens
                && matches!(
                    anaph,
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::Them
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                )
                && acc
                    .instructions
                    .iter()
                    .rev()
                    .find(|ins| {
                        !matches!(
                            ins,
                            Instruction::BindEnv { .. }
                                | Instruction::OptionalSequence { .. }
                                | Instruction::BranchCondition { .. }
                        )
                    })
                    .is_some_and(|ins| matches!(ins, Instruction::CreateTokens { .. }))
            {
                if let Some(ref key) = ctx.player_created_tokens_track {
                    return Ok(ObjectQuery::StateTrackObjects {
                        key: Box::new(key.clone()),
                        index: None,
                    });
                }
                return Ok(ObjectQuery::CreatedTokens);
            }
            if ctx.attached_host_antecedent
                && matches!(
                    anaph,
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatLand
                        | v2::AnaphoraRef::ThatObject
                )
            {
                return Ok(ObjectQuery::AttachedHost);
            }
            if ctx.in_trigger && ctx.trigger_has_object_subject {
                return Ok(ObjectQuery::TriggerSubject);
            }
            if matches!(anaph, v2::AnaphoraRef::ThatToken) {
                if let Some(ref key) = ctx.player_created_tokens_track {
                    return Ok(ObjectQuery::StateTrackObjects {
                        key: Box::new(key.clone()),
                        index: None,
                    });
                }
                return Ok(ObjectQuery::CreatedTokens);
            }
            for ins in acc.instructions.iter().rev() {
                match ins {
                    Instruction::CreateTokens { .. }
                        if matches!(
                            anaph,
                            v2::AnaphoraRef::Them
                                | v2::AnaphoraRef::ThoseCreatures
                                | v2::AnaphoraRef::ThosePermanents
                                | v2::AnaphoraRef::ThatCreature
                                | v2::AnaphoraRef::ThatPermanent
                                | v2::AnaphoraRef::ThatObject
                                | v2::AnaphoraRef::It
                        ) =>
                    {
                        return Ok(ObjectQuery::CreatedTokens);
                    }
                    Instruction::MutateObject(spec) => {
                        if let Some(binding) = spec.bind_mutated {
                            return Ok(ObjectQuery::Bound(binding));
                        }
                        if matches!(spec.selection, ZoneSelection::All)
                            && !matches!(spec.source, ObjectQuery::Empty)
                        {
                            return Ok(spec.source.clone());
                        }
                        break;
                    }
                    Instruction::ZoneOp(spec) => {
                        if let Some(binding) = spec.bind_moved {
                            return Ok(ObjectQuery::Bound(binding));
                        }
                        return Ok(ObjectQuery::LastMoved);
                    }
                    Instruction::SearchLibrary { .. } => {
                        return Ok(ObjectQuery::LastMoved);
                    }
                    Instruction::MutatePlayer(spec)
                        if matches!(
                            spec.op,
                            spellwake_engine::toolbox::PlayerMutation::LibraryTop(
                                spellwake_engine::toolbox::LibraryTopAction::Surveil(_)
                                    | spellwake_engine::toolbox::LibraryTopAction::Mill(_)
                            )
                        ) =>
                    {
                        return Ok(ObjectQuery::LastMoved);
                    }
                    Instruction::ApplyContinuous(spec) => {
                        if let Some(sel) = &spec.selector
                            && !matches!(sel, ObjectQuery::Empty)
                        {
                            return Ok(sel.clone());
                        }
                    }
                    _ => {}
                }
            }
            if ctx.self_antecedent
                && matches!(
                    anaph,
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatLand
                        | v2::AnaphoraRef::ThatObject
                        | v2::AnaphoraRef::ThatToken
                        | v2::AnaphoraRef::ThatCard
                )
            {
                return Ok(ObjectQuery::Source);
            }
            if ctx.intervening_if_linked_exile
                && matches!(
                    anaph,
                    v2::AnaphoraRef::Them
                        | v2::AnaphoraRef::ThoseCards
                        | v2::AnaphoraRef::ThosePermanents
                        | v2::AnaphoraRef::ThoseCreatures
                )
            {
                return Ok(ObjectQuery::LinkedExile { group: None });
            }
            if let Some(flt) = ctx.intervening_if_object_filter {
                let is_attached_by_filter = matches!(
                    flt,
                    EngineObjectFilter::Clause(c)
                        if matches!(
                            c.relation_predicate,
                            Some(spellwake_engine::program::ObjectRelationPredicate {
                                property: spellwake_engine::program::SharedObjectProperty::AttachedBy,
                                negated: false,
                                ..
                            })
                        )
                );
                if matches!(
                    anaph,
                    v2::AnaphoraRef::Them
                        | v2::AnaphoraRef::ThosePermanents
                        | v2::AnaphoraRef::ThoseCreatures
                        | v2::AnaphoraRef::ThoseCards
                ) || (is_attached_by_filter
                    && matches!(
                        anaph,
                        v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatLand
                            | v2::AnaphoraRef::ThatObject
                            | v2::AnaphoraRef::It
                    ))
                {
                    return Ok(ObjectQuery::ZoneScan {
                        zone: QueryZone::Battlefield,
                        filter: Box::new(flt),
                        slice: QuerySlice::All,
                    });
                }
            }
            if ctx.last_exiled_cost
                && !ctx.last_sacrificed_cost
                && matches!(
                    anaph,
                    v2::AnaphoraRef::ThatCard
                        | v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatObject
                )
            {
                return Ok(ObjectQuery::LastMoved);
            }
            if ctx.link_exiles_to_source
                && ctx.in_trigger
                && matches!(
                    anaph,
                    v2::AnaphoraRef::Them
                        | v2::AnaphoraRef::ThoseCards
                        | v2::AnaphoraRef::ThatCard
                        | v2::AnaphoraRef::TheExiledCard
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::It
                )
            {
                return Ok(ObjectQuery::LinkedExile { group: None });
            }
            if ctx.last_sacrificed_cost
                && !ctx.last_exiled_cost
                && matches!(
                    anaph,
                    v2::AnaphoraRef::ThatCard
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                        | v2::AnaphoraRef::It
                )
            {
                return Ok(ObjectQuery::SacrificedCost);
            }
            if let Some(died_filter) = ctx.intervening_died_card_filter
                && matches!(
                    anaph,
                    v2::AnaphoraRef::ThatCard
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThoseCards
                        | v2::AnaphoraRef::ThoseCreatures
                )
            {
                return Ok(ObjectQuery::zone(
                    QueryZone::Graveyard(Box::new(PlayerSelector::Group(
                        AffectedPlayers::EachPlayer,
                    ))),
                    died_filter,
                ));
            }
            if ctx.in_trigger
                && ctx.source_is_aura
                && matches!(
                    anaph,
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCard
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                )
            {
                return Ok(ObjectQuery::AttachedHost);
            }
            Err(LoweringError::Unsupported("v2:subject:unbound-anaphora"))
        }
        v2::AnaphoraRef::SameTarget => {
            if let BodyTarget::MultiTarget(spec) = &acc.target
                && let Some(slot) = spec
                    .slots
                    .iter()
                    .rev()
                    .find(|s| !matches!(s.kind, SingleTargetKind::Player { .. }))
            {
                Ok(ObjectQuery::Bound(slot.bind_to))
            } else if acc.target_set && has_obj_target {
                Ok(ObjectQuery::Targets)
            } else if let Some(binding) = ctx.last_moved_binding {
                if let Some(chosen_slot) = ctx.bindings.last_player_chosen_object_binding
                    && (binding_origin_is_draw(&acc.instructions, binding)
                        || binding_origin_is_mill(&acc.instructions, binding))
                {
                    Ok(ObjectQuery::Bound(chosen_slot))
                } else {
                    Ok(ObjectQuery::Bound(binding))
                }
            } else if let Some(chosen_slot) = ctx.bindings.last_player_chosen_object_binding {
                Ok(ObjectQuery::Bound(chosen_slot))
            } else if let Some((tag_key, tag_zone)) = &ctx.delayed_tag_key {
                Ok(ObjectQuery::Tagged {
                    key: tag_key.clone(),
                    value: Some(spellwake_engine::toolbox::TagValue::Unit),
                    zone: tag_zone.clone(),
                    filter: None,
                })
            } else if ctx.has_entry_chosen_permanent {
                Ok(ObjectQuery::EffectSubject(Box::new(
                    spellwake_engine::program::EffectSubject::EntryChosenPermanent,
                )))
            } else {
                Err(LoweringError::Unsupported("v2:subject:unbound-same-target"))
            }
        }
        v2::AnaphoraRef::TheRest | v2::AnaphoraRef::OtherPile => {
            if let Some(binding) = ctx.last_unchosen_binding {
                Ok(ObjectQuery::Bound(binding))
            } else if let Some((_, other)) = ctx.bindings.last_chosen_pile {
                Ok(ObjectQuery::Bound(other))
            } else if let Some((pile_a, pile_b)) = ctx.bindings.last_explicit_piles {
                Ok(ObjectQuery::Union(vec![
                    ObjectQuery::Bound(pile_a),
                    ObjectQuery::Bound(pile_b),
                ]))
            } else if ctx.in_trigger && ctx.link_exiles_to_source && ctx.trigger_is_spell_cast {
                let other_filter = spellwake_engine::program::ObjectFilter::from_clause(
                    spellwake_engine::program::ObjectClause {
                        relation_predicate: Some(
                            spellwake_engine::program::ObjectRelationPredicate {
                                property: spellwake_engine::program::SharedObjectProperty::Name,
                                reference:
                                    spellwake_engine::program::RelationReference::TriggerSubject,
                                negated: true,
                                match_all: false,
                            },
                        ),
                        ..spellwake_engine::program::ObjectClause::default()
                    },
                );
                Ok(ObjectQuery::Filtered {
                    source: Box::new(ObjectQuery::LinkedExile { group: None }),
                    filter: Box::new(other_filter),
                })
            } else {
                Err(LoweringError::Unsupported("v2:subject:unbound-the-rest"))
            }
        }
        v2::AnaphoraRef::TheExiledCard | v2::AnaphoraRef::ExiledObject => {
            let has_exile_in_body = acc.instructions.iter().any(|ins| {
                matches!(
                    ins,
                    Instruction::ZoneOp(spec)
                        if matches!(
                            spec.destination,
                            spellwake_engine::toolbox::ZoneDest::Exile { .. }
                        )
                )
            });
            if let Some((other_key, other_zone)) = &ctx.delayed_other_tag_key
                && ctx.last_moved_binding.is_some()
            {
                Ok(ObjectQuery::Tagged {
                    key: other_key.clone(),
                    value: Some(spellwake_engine::toolbox::TagValue::Unit),
                    zone: other_zone.clone(),
                    filter: None,
                })
            } else if ctx.link_exiles_to_source
                && !ctx.last_exiled_cost
                && !has_exile_in_body
                && ctx.delayed_tag_key.is_none()
            {
                // CR 607.2a / 702.75a: When a linked-exile permanent's ability (e.g. Hideaway)
                // references "the exiled card" without having exiled a card in this same ability
                // body, resolve via `LinkedExile` even if an earlier non-exile move (e.g. mill)
                // set `last_moved_binding`.
                Ok(ObjectQuery::LinkedExile { group: None })
            } else if let Some(binding) = ctx.last_exiled_pool_binding {
                Ok(ObjectQuery::Bound(binding))
            } else if matches!(anaph, v2::AnaphoraRef::ExiledObject)
                && ctx.last_scanned_in_exile
                && let Some(binding) = ctx.last_scanned_binding
            {
                Ok(ObjectQuery::Bound(binding))
            } else if let Some(binding) = ctx.last_moved_binding {
                Ok(ObjectQuery::Bound(binding))
            } else if let Some((tag_key, tag_zone)) = &ctx.delayed_tag_key {
                Ok(ObjectQuery::Tagged {
                    key: tag_key.clone(),
                    value: Some(spellwake_engine::toolbox::TagValue::Unit),
                    zone: tag_zone.clone(),
                    filter: None,
                })
            } else if ctx.in_trigger {
                Ok(ObjectQuery::LinkedExile { group: None })
            } else {
                Ok(ObjectQuery::LastMoved)
            }
        }
        v2::AnaphoraRef::SacrificedObject | v2::AnaphoraRef::DiscardedObject => {
            if let Some(binding) = ctx.last_moved_binding {
                Ok(ObjectQuery::Bound(binding))
            } else {
                Ok(ObjectQuery::LastMoved)
            }
        }
        v2::AnaphoraRef::DestroyedObject => {
            if let Some(binding) = ctx.last_moved_binding {
                Ok(ObjectQuery::Bound(binding))
            } else {
                Ok(ObjectQuery::DestroyedThisWay)
            }
        }
        v2::AnaphoraRef::TheCopy | v2::AnaphoraRef::TheCopies => Ok(ObjectQuery::CreatedTokens),
        v2::AnaphoraRef::RevealedCard => {
            if let Some(binding) = ctx.last_moved_binding {
                Ok(ObjectQuery::Bound(binding))
            } else {
                Ok(ObjectQuery::Revealed)
            }
        }
        v2::AnaphoraRef::EquippedCreature
        | v2::AnaphoraRef::EnchantedCreature
        | v2::AnaphoraRef::EnchantedPermanent => Ok(ObjectQuery::AttachedHost),
        v2::AnaphoraRef::ThatSource => Ok(ObjectQuery::Source),
        v2::AnaphoraRef::OnePile => ctx
            .bindings
            .last_chosen_pile
            .map(|(chosen, _)| ObjectQuery::Bound(chosen))
            .ok_or(LoweringError::Unsupported("v2:subject:one-pile")),
        v2::AnaphoraRef::BlightedCreature => Ok(ObjectQuery::LastMoved),
        v2::AnaphoraRef::ThatDamage => Err(LoweringError::Unsupported("v2:subject:that-damage")),
        v2::AnaphoraRef::ChosenObject => {
            if let Some(chosen_slot) = ctx.bindings.last_player_chosen_object_binding {
                Ok(ObjectQuery::Bound(chosen_slot))
            } else if let Some(binding) = ctx.last_moved_binding
                && binding_origin_is_object_choice(&acc.instructions, binding)
            {
                Ok(ObjectQuery::Bound(binding))
            } else if ctx.has_entry_chosen_permanent {
                Ok(ObjectQuery::EffectSubject(Box::new(
                    spellwake_engine::program::EffectSubject::EntryChosenPermanent,
                )))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:subject:unbound-chosen-object",
                ))
            }
        }
        v2::AnaphoraRef::FirstCreature => {
            if let Some(ref key) = ctx.player_chosen_objects_track {
                Ok(ObjectQuery::StateTrackObjects {
                    key: Box::new(key.clone()),
                    index: Some(0),
                })
            } else if ctx.in_trigger
                && (ctx.attached_host_antecedent || ctx.trigger_host_is_attached)
            {
                Ok(ObjectQuery::AttachedHost)
            } else if ctx.in_trigger && ctx.self_antecedent {
                Ok(ObjectQuery::Source)
            } else {
                Err(LoweringError::Unsupported("v2:subject:first-creature"))
            }
        }
        v2::AnaphoraRef::SecondCreature => {
            if let Some(ref key) = ctx.player_chosen_objects_track {
                Ok(ObjectQuery::StateTrackObjects {
                    key: Box::new(key.clone()),
                    index: Some(1),
                })
            } else {
                Err(LoweringError::Unsupported("v2:subject:second-creature"))
            }
        }
        v2::AnaphoraRef::ThoseTokens => Err(LoweringError::Unsupported(
            "v2:stage4c:subject:those-tokens",
        )),
        v2::AnaphoraRef::EachCreatureInThatBand => Ok(ObjectQuery::TriggerSubject),
        v2::AnaphoraRef::OneOfEnchantedObjects => Ok(ObjectQuery::AttachedHost),
        v2::AnaphoraRef::OtherEnchantedObject => Ok(ObjectQuery::Difference(
            Box::new(ObjectQuery::AttachedHost),
            Box::new(ObjectQuery::TriggerSubject),
        )),
        v2::AnaphoraRef::ThisAbility
        | v2::AnaphoraRef::SecondPermanent
        | v2::AnaphoraRef::MovedCounter
        | v2::AnaphoraRef::EnchantedLibrary => {
            Err(LoweringError::Unsupported("v2:wave6:subject:this-ability"))
        }
    }
}

/// Lower an object filter, resolving an embedded `AttachedTo(TargetObject { count: Exact(1) | UpTo(1) })`
/// or combat `TargetsSubject(TargetObject { count: Exact(1) | UpTo(1) })` predicate by registering
/// that single battlefield target on `acc` and rewriting the predicate to reference `SameTarget`.
pub(crate) fn lower_object_filter_resolving_attached_target(
    flt: &v2::ObjectFilter,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EngineObjectFilter> {
    if !acc.target_set {
        let mut attached_idx: Option<usize> = None;
        for (idx, pred) in flt.predicates.iter().enumerate() {
            if let v2::FilterPredicate::AttachedTo(inner) = pred
                && matches!(
                    inner.as_ref(),
                    v2::SubjectRef::TargetObject {
                        count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
                        ..
                    }
                )
            {
                if attached_idx.is_some() {
                    return Err(LoweringError::Unsupported("v2:filter:pred:attached-to"));
                }
                attached_idx = Some(idx);
            }
        }
        if let Some(idx) = attached_idx
            && let v2::FilterPredicate::AttachedTo(inner) = &flt.predicates[idx]
        {
            let (bt, tc) = lower_subject_to_target(inner, ctx)?;
            if matches!(
                bt,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            ) {
                acc.register_target(bt, tc)?;
                ctx.has_object_target = true;
                let mut cleaned = flt.clone();
                cleaned.predicates[idx] = v2::FilterPredicate::AttachedTo(Box::new(
                    v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget),
                ));
                return lower_object_filter(&cleaned, ctx);
            }
        }

        // Resolve an embedded single battlefield target inside `blocking <target>`,
        // `blocked by <target>`, or `blocking or blocked by <target>` by registering the
        // target (with its full filter predicates) on `acc` and rewriting to `SameTarget`.
        if matches!(
            flt.combat,
            Some(
                ast::CombatState::Blocked
                    | ast::CombatState::Blocking
                    | ast::CombatState::BlockingOrBlockedBy
            )
        ) {
            let mut combat_idx: Option<usize> = None;
            for (idx, pred) in flt.predicates.iter().enumerate() {
                if let v2::FilterPredicate::TargetsSubject(inner) = pred
                    && matches!(
                        inner.as_ref(),
                        v2::SubjectRef::TargetObject {
                            count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
                            ..
                        }
                    )
                {
                    if combat_idx.is_some() {
                        return Err(LoweringError::Unsupported("v2:filter:pred:targets-subject"));
                    }
                    combat_idx = Some(idx);
                }
            }
            if let Some(idx) = combat_idx
                && let v2::FilterPredicate::TargetsSubject(inner) = &flt.predicates[idx]
                && matches!(inner.as_ref(), v2::SubjectRef::TargetObject { .. })
            {
                let (bt, tc) = lower_subject_to_target(inner, ctx)?;
                if matches!(
                    bt,
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    }
                ) {
                    acc.register_target(bt, tc)?;
                    ctx.has_object_target = true;
                    let mut cleaned = flt.clone();
                    cleaned.predicates[idx] = v2::FilterPredicate::TargetsSubject(Box::new(
                        v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget),
                    ));
                    return lower_object_filter(&cleaned, ctx);
                }
            }
        }

        // Resolve an embedded single-target battlefield stat bound (e.g. Fell the Mighty:
        // "all creatures with power greater than target creature's power") by registering
        // the target on `acc` and rewriting the bound's subject to `SameTarget`.
        let mut stat_target_idx: Option<usize> = None;
        let mut multi_stat_targets = false;
        for (idx, bound) in flt.stat_bounds.iter().enumerate() {
            if let v2::ValueExpr::ObjectStat { subject, stat } = bound.value.as_ref()
                && matches!(
                    stat,
                    ast::StatKind::Power | ast::StatKind::Toughness | ast::StatKind::ManaValue
                )
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::TargetObject {
                        count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
                        ..
                    }
                )
            {
                if stat_target_idx.is_some() {
                    multi_stat_targets = true;
                    break;
                }
                stat_target_idx = Some(idx);
            }
        }
        if !multi_stat_targets
            && let Some(idx) = stat_target_idx
            && let v2::ValueExpr::ObjectStat { subject, stat } = flt.stat_bounds[idx].value.as_ref()
        {
            let (bt, tc) = lower_subject_to_target(subject, ctx)?;
            if matches!(
                bt,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            ) {
                acc.register_target(bt, tc)?;
                ctx.has_object_target = true;
                let mut cleaned = flt.clone();
                *cleaned.stat_bounds[idx].value = v2::ValueExpr::ObjectStat {
                    subject: Box::new(v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget)),
                    stat: *stat,
                };
                return lower_object_filter(&cleaned, ctx);
            }
        }
    }
    lower_object_filter(flt, ctx)
}

fn lower_group_filter_to_query(
    filter: &v2::ObjectFilter,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ObjectQuery> {
    if let Some(target) = scan_filter_player_target(filter) {
        acc.register_target(target, v2::TargetCount::Exact(1))?;
    }
    if (filter.zones.is_empty() || filter.zones.iter().all(|z| z.zone == v2::ZoneKind::Exile))
        && filter.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
    {
        let (mut cleaned, _) = split_among_prior_cards(filter);
        cleaned.zones.clear();
        cleaned.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
        let exclude_last_moved = cleaned.flags.contains(v2::FilterFlags::EXCLUDE_SELF)
            && ctx.last_moved_binding.is_some();
        if exclude_last_moved {
            cleaned.flags.0 &= !v2::FilterFlags::EXCLUDE_SELF.0;
        }
        let mut ef = lower_object_filter(&cleaned, ctx)?;
        let ef_excludes_last_moved = ef.iter_clauses().any(|c| {
            c.flags
                .contains(spellwake_engine::program::ObjectFilterFlags::NOT_IN_LAST_MOVED)
        });
        if ef_excludes_last_moved
            && ctx.last_moved_binding.is_some()
            && let EngineObjectFilter::Clause(ref mut clause) = ef
        {
            clause.flags = clause
                .flags
                .difference(spellwake_engine::program::ObjectFilterFlags::NOT_IN_LAST_MOVED);
        }
        let q = ObjectQuery::Filtered {
            source: Box::new(ObjectQuery::LinkedExile {
                group: Some(spellwake_engine::program::LinkedExileGroup::Primary),
            }),
            filter: Box::new(ef),
        };
        if (exclude_last_moved || ef_excludes_last_moved)
            && let Some(b) = ctx.last_moved_binding
        {
            return Ok(ObjectQuery::difference(q, ObjectQuery::Bound(b)));
        }
        return Ok(q);
    }

    let (stripped_prior, had_among_prior) = split_among_prior_cards(filter);
    if had_among_prior && stripped_prior.zones.is_empty() {
        let mut ef = lower_object_filter(&stripped_prior, ctx)?;
        let all_exiled_with_self = ef.iter_clauses().next().is_some()
            && ef.iter_clauses().all(|c| {
                c.flags
                    .contains(spellwake_engine::program::ObjectFilterFlags::EXILED_WITH_SELF)
            });
        if all_exiled_with_self {
            let ef_excludes_last_moved = ef.iter_clauses().any(|c| {
                c.flags
                    .contains(spellwake_engine::program::ObjectFilterFlags::NOT_IN_LAST_MOVED)
            });
            if let EngineObjectFilter::Clause(ref mut clause) = ef {
                clause.flags = clause.flags.difference(
                    spellwake_engine::program::ObjectFilterFlags::EXILED_WITH_SELF
                        .union(spellwake_engine::program::ObjectFilterFlags::NOT_IN_LAST_MOVED),
                );
            }
            let q = ObjectQuery::Filtered {
                source: Box::new(ObjectQuery::LinkedExile { group: None }),
                filter: Box::new(ef),
            };
            if ef_excludes_last_moved && let Some(b) = ctx.last_moved_binding {
                return Ok(ObjectQuery::difference(q, ObjectQuery::Bound(b)));
            }
            return Ok(q);
        }
        if let Some(binding) = ctx.last_moved_binding {
            return Ok(ObjectQuery::BoundFiltered {
                binding,
                filter: Box::new(ef),
            });
        }
        if let Some(prior_q) = super::effect::resolve_prior_objects_fallback(acc, ctx) {
            return Ok(if ef == EngineObjectFilter::any() {
                prior_q
            } else {
                ObjectQuery::Filtered {
                    source: Box::new(prior_q),
                    filter: Box::new(ef),
                }
            });
        }
        return Err(LoweringError::Unsupported(
            "v2:filter:pred:among-prior-cards",
        ));
    }

    if (filter.zones.is_empty()
        || filter
            .zones
            .iter()
            .all(|z| z.zone == v2::ZoneKind::Battlefield))
        && filter.controller == Some(ast::ControllerRelation::ThatPlayerOrPlaneswalkerController)
        && (acc.target_set || ctx.has_object_target || ctx.last_player_target.is_some())
    {
        let mut cleaned = filter.clone();
        cleaned.controller = None;
        let ef = lower_object_filter(&cleaned, ctx)?;
        return Ok(ObjectQuery::zone(
            QueryZone::BattlefieldControlledBy(Box::new(PlayerSelector::Resolving(
                ResolvingPlayer::TargetController,
            ))),
            ef,
        ));
    }

    if filter.zones.is_empty() && filter.flags.contains(v2::FilterFlags::EXILED_WITH_SELF) {
        let mut cleaned = filter.clone();
        cleaned.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
        let exclude_last_moved = cleaned.flags.contains(v2::FilterFlags::EXCLUDE_SELF)
            && ctx.last_moved_binding.is_some();
        if exclude_last_moved {
            cleaned.flags.0 &= !v2::FilterFlags::EXCLUDE_SELF.0;
        }
        let ef = lower_object_filter(&cleaned, ctx)?;
        let q = ObjectQuery::Filtered {
            source: Box::new(ObjectQuery::LinkedExile { group: None }),
            filter: Box::new(ef),
        };
        if exclude_last_moved && let Some(b) = ctx.last_moved_binding {
            return Ok(ObjectQuery::difference(q, ObjectQuery::Bound(b)));
        }
        return Ok(q);
    }

    if filter.zones.is_empty()
        && filter
            .predicates
            .iter()
            .any(|p| matches!(p, v2::FilterPredicate::AssimilatedWithSelf))
    {
        let mut cleaned = filter.clone();
        cleaned
            .predicates
            .retain(|p| !matches!(p, v2::FilterPredicate::AssimilatedWithSelf));
        let ef = lower_object_filter(&cleaned, ctx)?;
        return Ok(ObjectQuery::Tagged {
            key: spellwake_engine::toolbox::TagKey::ResolvingSource("assimilated".to_owned()),
            value: Some(spellwake_engine::toolbox::TagValue::Unit),
            zone: Some(QueryZone::Battlefield),
            filter: (ef != EngineObjectFilter::any()).then(|| Box::new(ef)),
        });
    }

    if filter.zones.is_empty()
        && ctx.has_prior_damage
        && filter.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::DealtDamageThisWay)
            )
        })
    {
        let mut cleaned = filter.clone();
        cleaned.predicates.retain(|p| {
            !matches!(
                p,
                v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::DealtDamageThisWay)
            )
        });
        let ef = lower_object_filter(&cleaned, ctx)?;
        return Ok(ObjectQuery::BoundFiltered {
            binding: BindingId::LAST_DAMAGED_OBJECTS,
            filter: Box::new(ef),
        });
    }

    if filter.zones.is_empty()
        && let Some(ref track_key) = ctx.player_chosen_objects_track
        && filter.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::OfChosenPlayer(v2::PlayerRef::ThatPlayer)
            )
        })
        && filter.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ChosenThisWay)
            )
        })
    {
        let mut cleaned = filter.clone();
        cleaned.predicates.retain(|p| {
            !matches!(
                p,
                v2::FilterPredicate::OfChosenPlayer(v2::PlayerRef::ThatPlayer)
                    | v2::FilterPredicate::AffectedByPriorAction(
                        v2::PriorActionKind::ChosenThisWay
                    )
            )
        });
        let track_key = track_key.clone();
        let ef = lower_object_filter(&cleaned, ctx)?;
        let base = ObjectQuery::StateTrackObjects {
            key: Box::new(track_key),
            index: None,
        };
        return Ok(if ef == EngineObjectFilter::any() {
            base
        } else {
            ObjectQuery::Filtered {
                source: Box::new(base),
                filter: Box::new(ef),
            }
        });
    }

    if (filter.zones.is_empty()
        || filter
            .zones
            .iter()
            .all(|z| z.zone == v2::ZoneKind::Battlefield))
        && filter.controller.is_none()
        && let Some(ctrl_player) = filter.predicates.iter().find_map(|p| match p {
            v2::FilterPredicate::ControlledByPlayerRef(
                pr @ (v2::PlayerRef::PlayerToYourRight
                | v2::PlayerRef::PlayerToYourLeft
                | v2::PlayerRef::PlayerToTheirRight
                | v2::PlayerRef::PlayerToTheirLeft
                | v2::PlayerRef::OpponentToYourRight
                | v2::PlayerRef::OpponentToYourLeft
                | v2::PlayerRef::ChallengeDeck(_)),
            ) => Some(*pr),
            _ => None,
        })
    {
        let mut cleaned = filter.clone();
        cleaned
            .predicates
            .retain(|p| !matches!(p, v2::FilterPredicate::ControlledByPlayerRef(_)));
        cleaned.zones.clear();
        let ctrl_sel = lower_player_ref(ctrl_player, acc, ctx)?;
        let ef = lower_object_filter(&cleaned, ctx)?;
        return Ok(ObjectQuery::zone(
            QueryZone::BattlefieldControlledBy(Box::new(ctrl_sel)),
            ef,
        ));
    }

    if filter.zones.is_empty()
        && let Some(prior_kind) = filter.predicates.iter().find_map(|p| match p {
            v2::FilterPredicate::AffectedByPriorAction(k)
                if *k != v2::PriorActionKind::DealtDamageThisWay =>
            {
                Some(*k)
            }
            _ => None,
        })
    {
        let resolved_prior_query: Option<ObjectQuery> = match prior_kind {
            v2::PriorActionKind::RevealedThisWay => Some(
                ctx.last_moved_binding
                    .map_or(ObjectQuery::Revealed, ObjectQuery::Bound),
            ),
            v2::PriorActionKind::DestroyedThisWay => Some(ObjectQuery::DestroyedThisWay),
            v2::PriorActionKind::CreatedThisWay => Some(ObjectQuery::CreatedTokens),
            v2::PriorActionKind::ExiledThisWay => {
                if ctx.all_exiled_bindings.len() > 1 {
                    Some(ObjectQuery::Union(
                        ctx.all_exiled_bindings
                            .iter()
                            .copied()
                            .map(ObjectQuery::Bound)
                            .collect(),
                    ))
                } else if let Some(binding) = ctx.last_exiled_pool_binding {
                    Some(ObjectQuery::Bound(binding))
                } else if ctx.last_scanned_in_exile
                    && let Some(binding) = ctx.last_scanned_binding
                {
                    Some(ObjectQuery::Bound(binding))
                } else if let Some(binding) = ctx.last_moved_binding {
                    Some(ObjectQuery::Bound(binding))
                } else if filter.owner.is_some()
                    || filter.predicates.iter().any(|p| {
                        !matches!(
                            p,
                            v2::FilterPredicate::AffectedByPriorAction(
                                v2::PriorActionKind::ExiledThisWay
                            )
                        )
                    })
                {
                    // Pre-nominal "an exiled card an opponent owns with a void counter on it"
                    // when no prior instruction exiled anything in this ability: scan Exile zone.
                    let mut cleaned = filter.clone();
                    cleaned.predicates.retain(|p| {
                        !matches!(
                            p,
                            v2::FilterPredicate::AffectedByPriorAction(
                                v2::PriorActionKind::ExiledThisWay
                            )
                        )
                    });
                    let ef = lower_object_filter(&cleaned, ctx)?;
                    return Ok(ObjectQuery::zone(QueryZone::Exile, ef));
                } else {
                    Some(ObjectQuery::LastMoved)
                }
            }
            v2::PriorActionKind::MilledThisWay => Some(
                ctx.bindings
                    .last_milled_binding
                    .or(ctx.last_moved_binding)
                    .map_or(ObjectQuery::LastMoved, ObjectQuery::Bound),
            ),
            v2::PriorActionKind::DrawnThisWay => Some(
                ctx.bindings
                    .last_drawn_binding
                    .or(ctx.last_moved_binding)
                    .map_or(ObjectQuery::LastMoved, ObjectQuery::Bound),
            ),
            v2::PriorActionKind::DiscardedThisWay
            | v2::PriorActionKind::SacrificedThisWay
            | v2::PriorActionKind::ReturnedThisWay
            | v2::PriorActionKind::SearchedThisWay
            | v2::PriorActionKind::PutIntoHandThisWay
            | v2::PriorActionKind::ShuffledThisWay => Some(
                ctx.last_moved_binding
                    .map_or(ObjectQuery::LastMoved, ObjectQuery::Bound),
            ),
            v2::PriorActionKind::ChosenThisWay => ctx
                .bindings
                .last_player_chosen_object_binding
                .or(ctx.last_moved_binding)
                .map(ObjectQuery::Bound),
            v2::PriorActionKind::NotChosenThisWay => {
                if let Some(unchosen) = ctx.last_unchosen_binding {
                    Some(ObjectQuery::Bound(unchosen))
                } else if let Some(chosen) = ctx.last_moved_binding {
                    let mut cleaned = filter.clone();
                    cleaned
                        .predicates
                        .retain(|p| !matches!(p, v2::FilterPredicate::AffectedByPriorAction(_)));
                    let ef = lower_object_filter(&cleaned, ctx)?;
                    return Ok(ObjectQuery::difference(
                        ObjectQuery::zone(QueryZone::Battlefield, ef),
                        ObjectQuery::Bound(chosen),
                    ));
                } else {
                    None
                }
            }
            v2::PriorActionKind::TappedThisWay => {
                // Cost-tapped objects ("the creature tapped to pay this spell's additional cost",
                // e.g. Swallow Whole) must resolve to `ObjectQuery::TappedCost` rather than being
                // shadowed by an earlier `ZoneOp` binding in the spell body!
                if ctx.last_tapped_cost {
                    Some(ObjectQuery::TappedCost)
                } else if let Some(binding) = ctx.last_moved_binding {
                    Some(ObjectQuery::Bound(binding))
                } else if ctx.in_trigger {
                    None
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:prior-action-kind",
                    ));
                }
            }
            v2::PriorActionKind::BecameCreatureThisWay => {
                if let Some(binding) = ctx.last_moved_binding {
                    Some(ObjectQuery::Bound(binding))
                } else if let Some(prior_q) =
                    super::effect::resolve_prior_objects_fallback(acc, ctx)
                {
                    Some(prior_q)
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:prior-action-kind",
                    ));
                }
            }
            v2::PriorActionKind::PlayedOrCastThisWay
            | v2::PriorActionKind::GoadedThisWay
            | v2::PriorActionKind::GainedControlThisWay
            | v2::PriorActionKind::PhasedOutThisWay
            | v2::PriorActionKind::CounteredThisWay
            | v2::PriorActionKind::ThatMany => {
                if let Some(binding) = ctx.last_moved_binding {
                    Some(ObjectQuery::Bound(binding))
                } else if let Some(prior_q) =
                    super::effect::resolve_prior_objects_fallback(acc, ctx)
                {
                    Some(prior_q)
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:prior-action-kind",
                    ));
                }
            }
            v2::PriorActionKind::DieRollResult | v2::PriorActionKind::CastThisWay => None,
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:prior-action-kind",
                ));
            }
        };
        if let Some(prior_query) = resolved_prior_query {
            let mut cleaned = filter.clone();
            cleaned
                .predicates
                .retain(|p| !matches!(p, v2::FilterPredicate::AffectedByPriorAction(_)));
            let ef = lower_object_filter(&cleaned, ctx)?;
            return Ok(ObjectQuery::Filtered {
                source: Box::new(prior_query),
                filter: Box::new(ef),
            });
        }
    }

    if filter
        .predicates
        .iter()
        .any(|p| matches!(p, v2::FilterPredicate::InSectorOfChoice))
    {
        let sector_slot = ctx.alloc_binding()?;
        acc.push(Instruction::PromptChoice(Box::new(
            spellwake_engine::toolbox::PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: spellwake_engine::toolbox::PromptDomain::labeled_option(vec![
                    "Alpha".to_owned(),
                    "Beta".to_owned(),
                    "Gamma".to_owned(),
                ]),
                category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                bind_to: sector_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            },
        )));
        ctx.bindings.last_chosen_sector = Some(sector_slot);
    }

    let obj_filter = lower_object_filter_resolving_attached_target(filter, acc, ctx)?;
    if filter.zones.is_empty() {
        if filter.any_spell {
            return Ok(ObjectQuery::zone(QueryZone::Stack, obj_filter));
        }
        if filter.any_card && filter.flags.contains(v2::FilterFlags::ENCHANTED) {
            return Ok(ObjectQuery::AttachedHost);
        }
        if filter.any_card && filter.all_types.is_empty() && filter.any_types.is_empty() {
            if filter.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
                || filter.flags.contains(v2::FilterFlags::SUSPENDED)
            {
                return Ok(ObjectQuery::zone(QueryZone::Exile, obj_filter));
            }
            if let Some(binding) = ctx.in_loop_object.or(ctx.last_moved_binding) {
                return Ok(ObjectQuery::BoundFiltered {
                    binding,
                    filter: Box::new(obj_filter),
                });
            }
            if ctx.link_exiles_to_source {
                return Ok(ObjectQuery::Filtered {
                    source: Box::new(ObjectQuery::LinkedExile { group: None }),
                    filter: Box::new(obj_filter),
                });
            }
            if let Some(binding) = ctx.last_unchosen_binding {
                return Ok(ObjectQuery::BoundFiltered {
                    binding,
                    filter: Box::new(obj_filter),
                });
            }
            return Err(LoweringError::Unsupported("v2:subject:zoneless-card-group"));
        }
        if matches!(
            filter.controller,
            Some(ast::ControllerRelation::TargetPlayer | ast::ControllerRelation::TargetOpponent)
        ) && let BodyTarget::MultiTarget(spec) = &acc.target
            && let Some(slot) = spec.slots.iter().rev().find(|s| {
                matches!(
                    s.kind,
                    SingleTargetKind::Player { .. } | SingleTargetKind::PlayerFiltered(_)
                )
            })
        {
            let mut cleaned_filter = filter.clone();
            cleaned_filter.controller = None;
            let ef = lower_object_filter(&cleaned_filter, ctx)?;
            return Ok(ObjectQuery::zone(
                QueryZone::BattlefieldControlledBy(Box::new(PlayerSelector::Bound(slot.bind_to))),
                ef,
            ));
        }
        return Ok(ObjectQuery::zone(QueryZone::Battlefield, obj_filter));
    }
    let exclude_last_moved = filter.flags.contains(v2::FilterFlags::EXCLUDE_SELF)
        && filter
            .zones
            .iter()
            .all(|z| !matches!(z.zone, v2::ZoneKind::Battlefield))
        && ctx.last_moved_binding.is_some();
    let wrap_exclude = |q: ObjectQuery| -> ObjectQuery {
        if exclude_last_moved && let Some(b) = ctx.last_moved_binding {
            ObjectQuery::difference(q, ObjectQuery::Bound(b))
        } else {
            q
        }
    };
    if filter.zones.len() == 1 {
        let qz = lower_zone_ref(filter.zones[0], acc, ctx)?;
        return Ok(wrap_exclude(ObjectQuery::zone(qz, obj_filter)));
    }
    let mut parts = Vec::with_capacity(filter.zones.len());
    for z in &filter.zones {
        let qz = lower_zone_ref(*z, acc, ctx)?;
        parts.push(ObjectQuery::zone(qz, obj_filter));
    }
    Ok(wrap_exclude(ObjectQuery::Union(parts)))
}

fn lower_duration_source_zone(zone: v2::ZoneRef) -> Option<SourceZoneFilter> {
    match zone.zone {
        v2::ZoneKind::Exile => Some(match zone.owner {
            v2::ZoneOwner::Opponent
            | v2::ZoneOwner::Opponents
            | v2::ZoneOwner::TargetOpponent
            | v2::ZoneOwner::DefendingPlayer => SourceZoneFilter::OpponentExile,
            _ => SourceZoneFilter::Exile,
        }),
        v2::ZoneKind::Battlefield => Some(match zone.owner {
            v2::ZoneOwner::You => SourceZoneFilter::Battlefield,
            _ => SourceZoneFilter::AnyBattlefield,
        }),
        v2::ZoneKind::Graveyard => Some(match zone.owner {
            v2::ZoneOwner::You => SourceZoneFilter::Graveyard,
            v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents | v2::ZoneOwner::DefendingPlayer => {
                SourceZoneFilter::OpponentGraveyard
            }
            v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
                SourceZoneFilter::TargetPlayerGraveyard
            }
            _ => SourceZoneFilter::AnyGraveyard,
        }),
        v2::ZoneKind::Hand => Some(match zone.owner {
            v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents | v2::ZoneOwner::DefendingPlayer => {
                SourceZoneFilter::OpponentHand
            }
            v2::ZoneOwner::TargetPlayer | v2::ZoneOwner::TargetOpponent => {
                SourceZoneFilter::TargetPlayerHand
            }
            _ => SourceZoneFilter::Hand,
        }),
        v2::ZoneKind::Library => Some(SourceZoneFilter::YourLibrary),
        v2::ZoneKind::CommandZone => Some(SourceZoneFilter::CommandZone),
        v2::ZoneKind::OutsideTheGame => Some(SourceZoneFilter::OutsideTheGame),
        v2::ZoneKind::Stack
        | v2::ZoneKind::PlanarDeck
        | v2::ZoneKind::DraftPool
        | v2::ZoneKind::BoosterPack
        | v2::ZoneKind::Ante
        | v2::ZoneKind::Sideboard
        | v2::ZoneKind::Program
        | v2::ZoneKind::EnchantedZone
        | v2::ZoneKind::AbsolutelyRemovedFromTheFreakingGameForever
        | v2::ZoneKind::WhammyDeck => None,
    }
}

/// Extracted multi-target slot metadata stripped from a `v2::ObjectFilter`.
pub(crate) struct TargetFilterExtras {
    pub cleaned: v2::ObjectFilter,
    pub chooser: Option<TargetChooser>,
    pub constraints: Vec<TargetRelationConstraint>,
}

pub(crate) fn extract_target_filter_extras(
    filter: &v2::ObjectFilter,
    count: v2::TargetCount,
    ctx: &mut LowerCtx<'_>,
) -> TargetFilterExtras {
    let (after_chooser, chosen_player) = split_of_chosen_player(filter);
    let (mut cleaned, chooser) = if let Some(cp) = chosen_player {
        if cp == v2::PlayerRef::You {
            (after_chooser, None)
        } else if let Some(tc) = lower_target_chooser(cp) {
            let mut c = after_chooser;
            if tc == TargetChooser::Opponent
                && c.controller == Some(ast::ControllerRelation::ThatPlayer)
            {
                c.controller = Some(ast::ControllerRelation::Opponent);
            }
            (c, Some(tc))
        } else {
            (filter.clone(), None)
        }
    } else {
        (filter.clone(), None)
    };

    let (after_rel, mut constraints) = extract_multi_target_constraints(&cleaned);
    cleaned = after_rel;

    let is_multi = !matches!(count, v2::TargetCount::Exact(1));
    if is_multi {
        if cleaned.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
            cleaned.flags = v2::FilterFlags(cleaned.flags.0 & !v2::FilterFlags::DIFFERENT_NAMES.0);
            if !constraints.contains(&TargetRelationConstraint::DifferentNames) {
                constraints.push(TargetRelationConstraint::DifferentNames);
            }
        }
        cleaned.predicates.retain(|pred| match pred {
            v2::FilterPredicate::SharesPropertyWith {
                property,
                reference,
                negated: true,
            } if is_self_ref_each_filter(reference) => match property {
                v2::SharedProperty::ManaValue => {
                    if !constraints.contains(&TargetRelationConstraint::DifferentManaValues) {
                        constraints.push(TargetRelationConstraint::DifferentManaValues);
                    }
                    false
                }
                v2::SharedProperty::CardType => {
                    if !constraints.contains(&TargetRelationConstraint::DifferentCardTypes) {
                        constraints.push(TargetRelationConstraint::DifferentCardTypes);
                    }
                    false
                }
                v2::SharedProperty::Name => {
                    if !constraints.contains(&TargetRelationConstraint::DifferentNames) {
                        constraints.push(TargetRelationConstraint::DifferentNames);
                    }
                    false
                }
                _ => true,
            },
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::CardType,
                reference,
                negated: false,
            } if is_self_ref_each_filter(reference) => {
                if !constraints.contains(&TargetRelationConstraint::SharedCardType) {
                    constraints.push(TargetRelationConstraint::SharedCardType);
                }
                false
            }
            _ => true,
        });
        while let Some((op, val)) = extract_total_power_stat_bound(&mut cleaned, ctx) {
            let c = match op {
                ast::CompareOp::Le => TargetRelationConstraint::MaxTotalPower(Box::new(val)),
                ast::CompareOp::Ge => TargetRelationConstraint::MinTotalPower(Box::new(val)),
                _ => continue,
            };
            if !constraints.contains(&c) {
                constraints.push(c);
            }
        }
    }

    TargetFilterExtras {
        cleaned,
        chooser,
        constraints,
    }
}

/// Whether a [`v2::ObjectFilter`] carries chooser or multi-target relation metadata handled
/// by [`register_target_object_slot`].
#[must_use]
pub(crate) fn has_target_filter_extras(
    filter: &v2::ObjectFilter,
    count: v2::TargetCount,
    ctx: &mut LowerCtx<'_>,
) -> bool {
    let ex = extract_target_filter_extras(filter, count, ctx);
    ex.chooser.is_some() || !ex.constraints.is_empty()
}

/// Register a `TargetObject` as a `BodyTarget::MultiTarget` slot (preserving any chooser and
/// relation constraints), promoting an existing legacy single target if needed.
pub(crate) fn register_target_object_slot(
    filter: &v2::ObjectFilter,
    count: v2::TargetCount,
    another: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<BindingId> {
    let extras = extract_target_filter_extras(filter, count, ctx);
    let clean_subj = v2::SubjectRef::TargetObject {
        filter: Box::new(extras.cleaned),
        count,
        another,
    };
    let (bt, tc) = lower_subject_to_target(&clean_subj, ctx)?;
    let Some(kind) = SingleTargetKind::from_body_target(&bt) else {
        return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
    };
    if acc.target_set && !matches!(acc.target, BodyTarget::MultiTarget(_)) {
        let prev_bind = ctx.alloc_binding()?;
        acc.promote_legacy_target_to_multi(prev_bind)?;
    }
    let (min, max) = lower_target_count_bounds(tc)?;
    let slot_id = ctx.alloc_binding()?;
    let mut slot = TargetSlotSpec::new(kind, min, max, slot_id);
    if let Some(chooser) = extras.chooser {
        slot = slot.with_chooser(chooser);
    }
    if another
        && let BodyTarget::MultiTarget(spec) = &acc.target
        && !spec.slots.is_empty()
    {
        let prev_idx = u8::try_from(spec.slots.len() - 1)
            .map_err(|_| LoweringError::Unsupported("v2:multiple-distinct-targets"))?;
        slot = slot.with_relation(TargetSlotRelation::DistinctFromSlot(prev_idx));
    }
    acc.register_multi_slot(slot)?;
    for c in extras.constraints {
        acc.add_target_constraint(c)?;
    }
    ctx.has_object_target = ctx.has_object_target || target_is_object_like(&bt);
    ctx.has_spell_target = ctx.has_spell_target || target_is_spell_like(&bt);
    Ok(slot_id)
}

fn is_self_ref_each_filter(subj: &v2::SubjectRef) -> bool {
    matches!(
        subj,
        v2::SubjectRef::Each(rf) | v2::SubjectRef::All(rf) | v2::SubjectRef::Group(rf)
            if **rf == v2::ObjectFilter::default()
    )
}

fn extract_total_power_stat_bound(
    filter: &mut v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> Option<(ast::CompareOp, EngineValueExpr)> {
    let idx = filter.stat_bounds.iter().position(|sb| {
        sb.stat == ast::StatKind::Power
            && matches!(sb.op, ast::CompareOp::Le | ast::CompareOp::Ge)
            && matches!(
                sb.value.as_ref(),
                v2::ValueExpr::Add(_, rhs)
                    if matches!(
                        rhs.as_ref(),
                        v2::ValueExpr::AggregateStat {
                            op: v2::AggregateOp::Sum,
                            stat: ast::StatKind::Power,
                            filter: sf,
                        } if **sf == v2::ObjectFilter::default()
                    )
            )
    })?;
    let op = filter.stat_bounds[idx].op;
    let v2::ValueExpr::Add(bound, _) = filter.stat_bounds[idx].value.as_ref() else {
        return None;
    };
    let lowered = lower_value_expr(bound, ctx).ok()?;
    filter.stat_bounds.remove(idx);
    Some((op, lowered))
}

fn lower_duration_player_selector_simple(
    p: v2::PlayerRef,
) -> Option<spellwake_engine::toolbox::PlayerSelector> {
    use spellwake_engine::toolbox::PlayerSelector;
    match p {
        v2::PlayerRef::You => Some(PlayerSelector::Resolving(ResolvingPlayer::Controller)),
        v2::PlayerRef::ActivePlayer => {
            Some(PlayerSelector::Resolving(ResolvingPlayer::ActivePlayer))
        }
        v2::PlayerRef::DefendingPlayer => {
            Some(PlayerSelector::Resolving(ResolvingPlayer::DefendingPlayer))
        }
        v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent => {
            Some(PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer))
        }
        v2::PlayerRef::ThatPlayer => Some(PlayerSelector::Resolving(
            ResolvingPlayer::UniqueRelatedPlayer,
        )),
        v2::PlayerRef::EnchantedPlayer => {
            Some(PlayerSelector::Resolving(ResolvingPlayer::EnchantedPlayer))
        }
        v2::PlayerRef::ChallengeDeck(_) => {
            Some(PlayerSelector::Resolving(ResolvingPlayer::ChallengeDeck))
        }

        _ => None,
    }
}

/// Recognize a filtered player target predicate from a `PlayerWithCondition` condition,
/// including Oath-style relative player filters and `PreviouslyDealtDamageBy` source history.
#[must_use]
pub(crate) fn extract_player_target_filter_for_ref(
    player: v2::PlayerRef,
    cond: &v2::ConditionExpr,
) -> Option<spellwake_engine::program::PlayerTargetFilter> {
    if let Some(oath) = extract_oath_player_target_filter(cond) {
        return Some(oath);
    }
    if let v2::ConditionExpr::And(a, b) = cond {
        return extract_player_target_filter_for_ref(player, a)
            .or_else(|| extract_player_target_filter_for_ref(player, b));
    }
    if let v2::ConditionExpr::SubjectMatches { filter: cond_f, .. } = cond {
        for pred in &cond_f.predicates {
            if let v2::FilterPredicate::PreviouslyDealtDamageBy {
                source,
                combat_only,
            } = pred
                && matches!(
                    source.as_ref(),
                    v2::SubjectRef::SelfObject
                        | v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatCreature
                                | v2::AnaphoraRef::ThatPermanent
                                | v2::AnaphoraRef::ThatSource
                        )
                )
            {
                return Some(
                    spellwake_engine::program::PlayerTargetFilter::DealtDamageBySourcePreviously {
                        combat_only: *combat_only,
                        opponents_only: matches!(player, v2::PlayerRef::TargetOpponent),
                    },
                );
            }
        }
    }
    None
}

/// Recognize the five Oath-style relative player target predicates (`MoreLifeThanRelated`,
/// `MoreLandsThanRelated`, `MoreCreaturesThanRelated`, `MoreCardsInHandThanRelated`,
/// `FewerCreaturesInGyThanRelated`) from a `PlayerWithCondition` condition.
#[must_use]
pub(crate) fn extract_oath_player_target_filter(
    cond: &v2::ConditionExpr,
) -> Option<spellwake_engine::program::PlayerTargetFilter> {
    use spellwake_engine::program::PlayerTargetFilter;
    let inner = match cond {
        v2::ConditionExpr::And(a, b) => {
            if let Some(f) = extract_oath_player_target_filter(a) {
                return Some(f);
            }
            return extract_oath_player_target_filter(b);
        }
        other => other,
    };
    if let v2::ConditionExpr::SubjectMatches { filter: cond_f, .. } = inner {
        for pred in &cond_f.predicates {
            match pred {
                v2::FilterPredicate::PlayerStatComparison {
                    stat: ast::PlayerStatKind::LifeTotal,
                    op: ast::CompareOp::Gt,
                    ..
                } => return Some(PlayerTargetFilter::MoreLifeThanRelated),
                v2::FilterPredicate::PlayerStatComparison {
                    stat: ast::PlayerStatKind::CardsInHand,
                    op: ast::CompareOp::Gt,
                    ..
                } => return Some(PlayerTargetFilter::MoreCardsInHandThanRelated),
                v2::FilterPredicate::PlayerFilterCountComparison {
                    filter,
                    op: ast::CompareOp::Gt,
                    ..
                } if filter.zones.is_empty() => {
                    if filter.any_types == ast::CardTypeMask::LAND {
                        return Some(PlayerTargetFilter::MoreLandsThanRelated);
                    } else if filter.any_types == ast::CardTypeMask::CREATURE {
                        return Some(PlayerTargetFilter::MoreCreaturesThanRelated);
                    }
                }
                v2::FilterPredicate::PlayerFilterCountComparison {
                    filter,
                    op: ast::CompareOp::Lt,
                    ..
                } if filter.any_types == ast::CardTypeMask::CREATURE
                    && filter
                        .zones
                        .iter()
                        .any(|z| z.zone == v2::ZoneKind::Graveyard) =>
                {
                    return Some(PlayerTargetFilter::FewerCreaturesInGyThanRelated);
                }
                _ => {}
            }
        }
    }
    let v2::ConditionExpr::Compare { lhs, op, rhs } = inner else {
        return None;
    };
    match (lhs.as_ref(), op, rhs.as_ref()) {
        (
            v2::ValueExpr::PlayerStat {
                stat: ast::PlayerStatKind::LifeTotal,
                ..
            },
            ast::CompareOp::Gt,
            v2::ValueExpr::PlayerStat {
                stat: ast::PlayerStatKind::LifeTotal,
                ..
            },
        ) => Some(PlayerTargetFilter::MoreLifeThanRelated),
        (
            v2::ValueExpr::PlayerStat {
                stat: ast::PlayerStatKind::CardsInHand,
                ..
            },
            ast::CompareOp::Gt,
            v2::ValueExpr::PlayerStat {
                stat: ast::PlayerStatKind::CardsInHand,
                ..
            },
        ) => Some(PlayerTargetFilter::MoreCardsInHandThanRelated),
        (v2::ValueExpr::Count(f1), ast::CompareOp::Gt, v2::ValueExpr::Count(f2))
            if f1.zones.is_empty() && f2.zones.is_empty() =>
        {
            if f1.any_types == ast::CardTypeMask::LAND && f2.any_types == ast::CardTypeMask::LAND {
                Some(PlayerTargetFilter::MoreLandsThanRelated)
            } else if f1.any_types == ast::CardTypeMask::CREATURE
                && f2.any_types == ast::CardTypeMask::CREATURE
            {
                Some(PlayerTargetFilter::MoreCreaturesThanRelated)
            } else {
                None
            }
        }
        (v2::ValueExpr::Count(f1), ast::CompareOp::Lt, v2::ValueExpr::Count(f2))
            if f1.any_types == ast::CardTypeMask::CREATURE
                && f2.any_types == ast::CardTypeMask::CREATURE
                && f1.zones.iter().any(|z| z.zone == v2::ZoneKind::Graveyard)
                && f2.zones.iter().any(|z| z.zone == v2::ZoneKind::Graveyard) =>
        {
            Some(PlayerTargetFilter::FewerCreaturesInGyThanRelated)
        }
        _ => None,
    }
}

pub(crate) const fn any_target_slot_kind(
    exclude_source: bool,
) -> spellwake_engine::program::SingleTargetKind {
    spellwake_engine::program::SingleTargetKind::AnyTarget(if exclude_source {
        spellwake_engine::program::AnyTargetKind::AnyOther
    } else {
        spellwake_engine::program::AnyTargetKind::Any
    })
}

pub(crate) fn is_multi_player_optional_actor(actor: v2::PlayerRef) -> bool {
    matches!(
        actor,
        v2::PlayerRef::EachPlayer
            | v2::PlayerRef::EachOpponent
            | v2::PlayerRef::EachOtherPlayer
            | v2::PlayerRef::EachOtherOpponent
            | v2::PlayerRef::ThatPlayersOpponents
            | v2::PlayerRef::ItsControllersOpponents
            | v2::PlayerRef::Targeted {
                count: v2::PlayerTargetCount::AnyNumber,
                ..
            }
            | v2::PlayerRef::ThosePlayers
            | v2::PlayerRef::ThoseOpponents
            | v2::PlayerRef::YourTeam
            | v2::PlayerRef::SubgameWinner
            | v2::PlayerRef::EachSubgameNonWinner
            | v2::PlayerRef::UnGamePlayer {
                targeted: false,
                ..
            }
    )
}

/// Resolve an anaphoric damage recipient (`ThatCreature` / `ThatPermanent`) inside a multi-source
/// `DealDamage` clause: prefer the targeted object or delayed/reflexive tag before falling back
/// to `EachSourceToItself`.
pub(super) fn resolve_each_source_anaphora_recipient(
    acc: &BodyAcc,
    ctx: &LowerCtx<'_>,
) -> spellwake_engine::toolbox::DamageTargetQuery {
    if acc.target_set && target_is_object_like(&acc.target) {
        spellwake_engine::toolbox::DamageTargetQuery::Targets
    } else if let Some((tag_key, tag_zone)) = &ctx.delayed_tag_key {
        spellwake_engine::toolbox::DamageTargetQuery::Objects(
            spellwake_engine::toolbox::ObjectQuery::Tagged {
                key: tag_key.clone(),
                value: Some(spellwake_engine::toolbox::TagValue::Unit),
                zone: tag_zone.clone(),
                filter: None,
            },
        )
    } else {
        spellwake_engine::toolbox::DamageTargetQuery::Relative(Box::new(
            spellwake_engine::program::DamageRecipientsRef::EachSourceToItself,
        ))
    }
}
