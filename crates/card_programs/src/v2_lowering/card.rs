//! Top-level card and face lowering from `spellwake_oracle_compiler::v2` into validated
//! `spellwake_engine::program::Program` records.
//!
//! Zero string parsing, zero regex, zero raw `oracle_text` inspection. Printed frame metadata is
//! delegated exclusively to `card_meta.rs`; every unhandled `v2::ir` construct fails closed with
//! `LoweringError::Unsupported`.

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use spellwake_content::{CatalogFace, Inventory, InventoryCard};
use spellwake_contracts::{
    RulesInteger,
    creature_types::CreatureTypeVocabulary,
    names::{EnglishCardName, ObjectNames},
};
use spellwake_engine::{
    activated::{ActivatedAbility, ActivatedAbilityId, ActivationRestriction, SourceCost},
    characteristics::{
        AbilityChange, ControllerSelector, KeywordAbility, NumericExpression, NumericPair,
        PermanentSelector, PrintedPowerToughness, PrintedStat, ResolvedDuration, ResolvedPartSpec,
        ResolvedPartsSpec, StaticContinuousAbility, StaticPart, StaticParts, StaticTypeChange,
        StaticUntapRule, SubtypeOperation, TypeOperation,
    },
    effects::CounterKind as EngineCounterKind,
    land::EntryTap,
    mana::{HybridSymbol, ManaAbility, ManaCost, ManaOutput, ManaType},
    program::{
        AugmentDef, AugmentHeader, BodyTarget, CardType, CastTimingRestriction, CounterTriggerKind,
        DieRollBand, Disturb, DungeonDef, DungeonRoomDef, EnchantmentSubtype, ExecutableBody,
        GrowthKeyword, Instruction, ModalUniqueness, ObjectClause, ObjectFilter, PlayerRelation,
        Program, ProgramKind, ResolvingPlayer, SelfFlashPermission, SourceRelation, SpellModes,
        SpellSubtype, SplitCard, StatusTriggerKind, StickerAbilityRow, StickerPtRow,
        StickerSheetDef, TargetZone, TriggerEvent, TriggerGrouping, TriggerSpec, TriggerZone,
        TriggeredAbility, TriggeredModes, ValueExpr as EngineValueExpr,
    },
    toolbox::{
        ApplyContinuousSpec, ChoiceCategory, CounterOp, MutateObjectSpec, ObjectMutation,
        ObjectQuery, PlayerMutation, PlayerSelector, PromptDomain, RandomEventOp, StackOpSpec,
    },
    turn::Step,
};
use spellwake_oracle_compiler::{
    CardInput, FaceInput,
    v2::{
        compile_card_v2,
        ir::{self as v2, CompiledFaceV2},
    },
};

use crate::v2_lowering::{
    atoms::{lower_step, lower_subject_to_target, target_is_object_like},
    card_meta::{FaceMetaOptions, build_base_program, parse_color_indicator, parse_type_line},
    condition::lower_resolution_condition,
    cost::{
        combine_restrictions, extract_conditional_modal_choice, lower_activated_ability,
        lower_activation_cost_parts, lower_activation_restrictions,
        lower_conditional_modal_choice_spec, lower_v2_fixed_mana_cost, lower_v2_mana_cost,
    },
    ctx::{BodyAcc, LowerCtx, cached_oracle_vocab},
    effect::{lower_effect_body, lower_effects_into},
    error::{LowerResult, LoweringError},
    keywords::{apply_face_keyword, lower_granted_keywords, simple_keyword_ability},
    replacement::lower_replacement_into_program,
    static_ability::{lower_static_into_program, push_static_ability},
    trigger::{lower_trigger_events, lower_triggered_ability, lower_triggered_body},
};

/// Lowered ability bundle extracted from a granted sub-face (e.g. token abilities, copy
/// exceptions, emblems, or temporary granted abilities).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct GrantedAbilities {
    pub keywords: BTreeSet<KeywordAbility>,
    pub activated: Vec<ActivatedAbility>,
    pub triggered: Vec<TriggeredAbility>,
    pub statics: Vec<StaticContinuousAbility>,
    pub static_conditions: std::collections::BTreeMap<
        spellwake_engine::characteristics::StaticAbilityId,
        spellwake_engine::toolbox::ConditionExpr,
    >,
    pub mana: Vec<ManaAbility>,
    pub zone_replacements: Vec<spellwake_engine::program::ZoneReplacementAbility>,
    pub zone_replacement_extras: std::collections::BTreeMap<
        spellwake_engine::program::ZoneReplacementAbilityId,
        spellwake_engine::program::ZoneReplacementExtra,
    >,
    pub graveyard_self_cast: Option<spellwake_engine::program::GraveyardSelfCast>,
}

/// Lower a nested `CompiledFaceV2` (such as abilities granted to a creature, token, copy, or
/// emblem) into [`GrantedAbilities`], failing closed on any ability feature that cannot be
/// carried in a granted bundle.
pub(crate) fn lower_granted_face(
    face: &CompiledFaceV2,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<GrantedAbilities> {
    let (granted, _) = lower_granted_face_inner(face, ctx, false, false)?;
    Ok(granted)
}

/// A granted activated ability with optional restriction, extra costs, and hybrid mana symbols.
pub(crate) struct GrantedActivatedEntry {
    pub ability: ActivatedAbility,
    pub restriction: Option<ActivationRestriction>,
    pub extra_costs: Vec<spellwake_engine::activated::ExtraActivationCost>,
    pub hybrid_symbols: Vec<spellwake_engine::mana::HybridSymbol>,
    pub cost_reduction: Option<spellwake_engine::program::ValueExpr>,
}

fn granted_extra_cost_is_safe(
    cost: &spellwake_engine::activated::ExtraActivationCost,
    ab: &ActivatedAbility,
) -> bool {
    match cost {
        spellwake_engine::activated::ExtraActivationCost::PaySnowMana(_)
        | spellwake_engine::activated::ExtraActivationCost::Unattach { self_source: true }
        | spellwake_engine::activated::ExtraActivationCost::ExileSource {
            granting_source: true,
            ..
        }
        | spellwake_engine::activated::ExtraActivationCost::TapPermanent { .. }
        | spellwake_engine::activated::ExtraActivationCost::ExileObjects {
            zone: spellwake_engine::activated::CostExileZone::Hand,
            ..
        } => true,
        // When the granted ability already taps the equipped creature (`{T}` via `ab.cost.tap`),
        // an additional `TapSource` extra cost unambiguously taps the granting Equipment
        // (e.g. Fishing Pole: "{1}, {T}, Tap Fishing Pole: ...").
        spellwake_engine::activated::ExtraActivationCost::TapSource => ab.source_cost.taps_source(),
        _ => false,
    }
}

/// Lower a nested `CompiledFaceV2` into [`GrantedAbilities`] plus any restricted/extended activated
/// abilities (`StaticPart::GrantActivatedRestricted` / `ResolvedPartSpec::GrantActivatedRestricted`),
/// failing closed on any other auxiliary `Program` state.
pub(crate) fn lower_granted_face_with_restrictions(
    face: &CompiledFaceV2,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(GrantedAbilities, Vec<GrantedActivatedEntry>)> {
    lower_granted_face_inner(face, ctx, true, false)
}

fn lower_granted_face_inner(
    face: &CompiledFaceV2,
    ctx: &mut LowerCtx<'_>,
    allow_activation_restrictions: bool,
    allow_graveyard_self_cast: bool,
) -> LowerResult<(GrantedAbilities, Vec<GrantedActivatedEntry>)> {
    if !face.is_ok() {
        return Err(LoweringError::ParseIncomplete);
    }
    if !face.spell_effects.is_empty() {
        return Err(LoweringError::Unsupported("v2:granted:spell-effects"));
    }
    let mut scratch = Program::artifact(None, Vec::new());

    for kw in &face.keywords {
        apply_face_keyword(kw, &mut scratch, ctx)?;
    }
    for rep in &face.replacements {
        lower_replacement_into_program(rep, &mut scratch, ctx)?;
    }
    let mut st_idx = 0usize;
    while st_idx < face.statics.len() {
        if st_idx + 1 < face.statics.len()
            && let Some(reduction) = super::static_ability::try_lower_optional_cost_reduction_pair(
                &face.statics[st_idx],
                &face.statics[st_idx + 1],
                ctx,
            )?
        {
            scratch.cast_reductions.push(reduction);
            st_idx += 2;
            continue;
        }
        lower_static_into_program(&face.statics[st_idx], &mut scratch, ctx)?;
        st_idx += 1;
    }
    for ab in &face.abilities {
        match ab {
            v2::Ability::Activated {
                cost,
                body,
                restrictions,
            } => {
                let fused = fuse_create_token_grant_ability(body);
                lower_activated_ability(cost, &fused, restrictions, &mut scratch, ctx)?;
            }
            v2::Ability::Triggered { trigger, body } => {
                let fused = normalize_triggered_body_effects(trigger, body);
                let lowered = lower_triggered_ability(trigger, &fused, false, ctx)?;
                scratch.triggered.extend(lowered);
            }
            v2::Ability::SagaChapter { chapters, body } => {
                let fused = fuse_create_token_grant_ability(body);
                lower_saga_chapter_ability(chapters, &fused, &mut scratch, ctx)?;
            }
            v2::Ability::CaseSolveCondition(cond) => {
                lower_case_solve_condition(cond, &mut scratch, ctx)?;
            }
            v2::Ability::CaseSolved(subface) => {
                lower_status_gated_subface(
                    subface,
                    spellwake_engine::toolbox::ConditionExpr::source_is_solved(),
                    "v2:ability:case-solve",
                    "v2:ability:case-solved-ungated",
                    &mut scratch,
                    ctx,
                )?;
            }
            v2::Ability::InfinityHarnessed(subface) => {
                lower_status_gated_subface(
                    subface,
                    spellwake_engine::toolbox::ConditionExpr::source_is_harnessed(),
                    "v2:ability:infinity-harnessed",
                    "v2:ability:infinity-harnessed-ungated",
                    &mut scratch,
                    ctx,
                )?;
            }
            v2::Ability::Loyalty { delta, body } => {
                let fused = fuse_create_token_grant_ability(body);
                lower_loyalty_ability(*delta, &fused, &mut scratch, ctx)?;
            }
            v2::Ability::TableRow { .. }
            | v2::Ability::StickerRow { .. }
            | v2::Ability::DungeonRoom { .. }
            | v2::Ability::AugmentTriggerHeader(_)
            | v2::Ability::AugmentActivatedHeader(_) => {
                return Err(LoweringError::Unsupported("v2:granted:unsupported-ability"));
            }
        }
    }

    promote_modal_reflexive_triggers_in_program(&mut scratch);

    if let Some(toxic_amt) = scratch.printed_toxic.take() {
        scratch
            .additional_battlefield_abilities
            .push(StaticContinuousAbility::Battlefield {
                id: ctx.alloc_static_id(),
                selector: PermanentSelector {
                    controller: ControllerSelector::SourceItself,
                    ..PermanentSelector::default()
                },
                parts: StaticParts(vec![StaticPart::Abilities(AbilityChange {
                    granted_toxic: Some(toxic_amt),
                    ..AbilityChange::default()
                })]),
            });
    }

    if let Some(granted_kw) = take_granted_spell_keyword(&mut scratch) {
        scratch
            .additional_battlefield_abilities
            .push(StaticContinuousAbility::CastPermission {
                id: ctx.alloc_static_id(),
                permission:
                    spellwake_engine::characteristics::CastPermissionRule::GrantSpellAbility {
                        any_player: false,
                        matching: spellwake_engine::program::SpellFilter::any(),
                        grant: Box::new(granted_kw),
                    },
            });
    }
    if !scratch.entry_counter_abilities.is_empty() {
        let mut remaining_eca = Vec::new();
        for eca in std::mem::take(&mut scratch.entry_counter_abilities) {
            if let Some(ab) = entry_counter_ability_to_self_static(&eca, ctx) {
                scratch.additional_battlefield_abilities.push(ab);
            } else {
                remaining_eca.push(eca);
            }
        }
        scratch.entry_counter_abilities = remaining_eca;
    }

    if let Some(primary) = &mut scratch.continuous {
        fold_granted_static_condition(primary, &mut scratch.static_conditions);
    }
    for extra in &mut scratch.additional_battlefield_abilities {
        fold_granted_static_condition(extra, &mut scratch.static_conditions);
    }

    // Fail closed if any lowered keyword/ability/static relied on auxiliary Program maps that
    // the caller's granted-ability carrier does not support.
    let unsafe_extra_costs = if allow_activation_restrictions {
        scratch
            .activation_tables
            .extra_costs
            .iter()
            .any(|(id, costs)| {
                let Some(ab) = scratch.activated.iter().find(|a| a.id == *id) else {
                    return true;
                };
                costs.iter().any(|c| !granted_extra_cost_is_safe(c, ab))
            })
    } else {
        !scratch.activation_tables.extra_costs.is_empty()
    };
    if (!allow_activation_restrictions && !scratch.activation_tables.restrictions.is_empty())
        || !scratch.activation_tables.modes.is_empty()
        || (!allow_activation_restrictions && !scratch.activation_tables.hybrid_symbols.is_empty())
        || unsafe_extra_costs
        || (!allow_activation_restrictions && !scratch.activation_tables.cost_reductions.is_empty())
        || !scratch.activation_tables.target_cost_reductions.is_empty()
        || !scratch.entry_counter_abilities.is_empty()
        || !scratch.cast_reductions.is_empty()
        || !scratch.additional_cast_costs.is_empty()
        || !scratch.face_up_abilities.is_empty()
        || scratch.conditional_cost.is_some()
        || scratch.exile_action.is_some()
        || scratch.flashback.is_some()
        || scratch.madness.is_some()
        || scratch.miracle.is_some()
        || scratch.plot.is_some()
        || scratch.gift.is_some()
        || scratch.casualty.is_some()
        || scratch.dredge.is_some()
        || scratch.conspire
        || scratch.assist
        || scratch.cipher
        || scratch.can_be_commander
        || !scratch.continues_until_eot_if_leaves.is_empty()
        || (!allow_graveyard_self_cast && scratch.graveyard_self_cast.is_some())
        || scratch.printed_toxic.is_some()
    {
        return Err(LoweringError::Unsupported(
            "v2:granted:auxiliary-program-state",
        ));
    }

    let mut activated = Vec::with_capacity(scratch.activated.len());
    let mut activated_restricted = Vec::new();
    for mut ab in scratch.activated {
        let ab_id = ab.id;
        if let Some(loyalty_delta) = scratch.activation_tables.loyalty_costs.remove(&ab_id) {
            let variable_loyalty = scratch
                .activation_tables
                .variable_loyalty_costs
                .remove(&ab_id);
            ab.id = ActivatedAbilityId(0);
            scratch
                .additional_battlefield_abilities
                .push(StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: PermanentSelector {
                        controller: ControllerSelector::SourceItself,
                        ..PermanentSelector::default()
                    },
                    parts: StaticParts(vec![StaticPart::GrantLoyalty {
                        ability: Box::new(ab),
                        // A variable cost is still a loyalty cost. Its printed
                        // delta is zero until the chosen X is bound.
                        loyalty: Some(loyalty_delta),
                        variable_loyalty,
                    }]),
                });
            continue;
        }
        let restriction = scratch.activation_tables.restrictions.remove(&ab_id);
        let extra_costs = scratch
            .activation_tables
            .extra_costs
            .remove(&ab_id)
            .unwrap_or_default();
        let hybrid_symbols = scratch
            .activation_tables
            .hybrid_symbols
            .remove(&ab_id)
            .unwrap_or_default();
        let cost_reduction = scratch.activation_tables.cost_reductions.remove(&ab_id);
        if restriction.is_some()
            || !extra_costs.is_empty()
            || !hybrid_symbols.is_empty()
            || cost_reduction.is_some()
        {
            // In Equipment-granted abilities that unattach or tap the granting Equipment
            // (e.g. Razor Boomerang, Fishing Pole), self-object references in zone moves /
            // counter mutations target the granting Equipment (`GrantingSource`), while
            // `{T}` and damage source remain the equipped creature (`Source`).
            let has_unattach_self = extra_costs.iter().any(|c| {
                matches!(
                    c,
                    spellwake_engine::activated::ExtraActivationCost::Unattach {
                        self_source: true
                    }
                )
            });
            let has_tap_granting_source = ab.source_cost.taps_source()
                && extra_costs.iter().any(|c| {
                    matches!(
                        c,
                        spellwake_engine::activated::ExtraActivationCost::TapSource
                    )
                });
            if has_unattach_self || has_tap_granting_source {
                for ins in &mut ab.body.instructions {
                    match ins {
                        spellwake_engine::program::Instruction::ZoneOp(spec)
                            if has_unattach_self
                                && matches!(
                                    spec.source,
                                    spellwake_engine::toolbox::ObjectQuery::Source
                                ) =>
                        {
                            spec.source = spellwake_engine::toolbox::ObjectQuery::GrantingSource;
                        }
                        spellwake_engine::program::Instruction::MutateObject(spec)
                            if has_tap_granting_source
                                && matches!(
                                    spec.source,
                                    spellwake_engine::toolbox::ObjectQuery::Source
                                ) =>
                        {
                            spec.source = spellwake_engine::toolbox::ObjectQuery::GrantingSource;
                        }
                        _ => {}
                    }
                }
            }
            activated_restricted.push(GrantedActivatedEntry {
                ability: ab,
                restriction,
                extra_costs,
                hybrid_symbols,
                cost_reduction,
            });
        } else {
            activated.push(ab);
        }
    }
    if !scratch.activation_tables.restrictions.is_empty()
        || !scratch.activation_tables.extra_costs.is_empty()
        || !scratch.activation_tables.hybrid_symbols.is_empty()
    {
        return Err(LoweringError::Unsupported(
            "v2:granted:auxiliary-program-state",
        ));
    }

    let mut statics = Vec::new();
    if let Some(primary) = scratch.continuous {
        statics.push(*primary);
    }
    statics.extend(scratch.additional_battlefield_abilities);

    Ok((
        GrantedAbilities {
            keywords: scratch.printed_keywords,
            activated,
            triggered: scratch.triggered,
            statics,
            static_conditions: scratch.static_conditions,
            mana: scratch.mana,
            zone_replacements: scratch.zone_replacements,
            zone_replacement_extras: scratch.zone_replacement_extras,
            graveyard_self_cast: scratch.graveyard_self_cast,
        },
        activated_restricted,
    ))
}

fn fold_granted_static_condition(
    ability: &mut StaticContinuousAbility,
    static_conditions: &mut std::collections::BTreeMap<
        spellwake_engine::characteristics::StaticAbilityId,
        spellwake_engine::toolbox::ConditionExpr,
    >,
) {
    let id = ability.id();
    let Some(cond) = static_conditions.get(&id).cloned() else {
        return;
    };
    match ability {
        StaticContinuousAbility::Battlefield { selector, .. } => {
            static_conditions.remove(&id);
            selector.source_condition = match selector.source_condition.take() {
                Some(existing) => Some(spellwake_engine::toolbox::ConditionExpr::and(
                    existing, cond,
                )),
                None => Some(cond),
            };
        }
        StaticContinuousAbility::DamageRule {
            rule:
                spellwake_engine::characteristics::StaticDamageRule::MinimumLifeTotal {
                    require_creature,
                    ..
                },
            ..
        } if !*require_creature
            && cond
                == spellwake_engine::toolbox::ConditionExpr::compare(
                    spellwake_engine::program::ValueExpr::count_battlefield(
                        spellwake_engine::program::ObjectFilter::creature().controlled(),
                    ),
                    spellwake_engine::program::Comparison::GreaterOrEqual,
                    spellwake_engine::program::ValueExpr::Literal(1.into()),
                ) =>
        {
            static_conditions.remove(&id);
            *require_creature = true;
        }
        StaticContinuousAbility::UntapRule {
            rule: StaticUntapRule::SourceSkipsUntap,
            ..
        } => match cond.source_counter_at_least_one() {
            Some(Some(kind)) if kind.is_permanent() => {
                static_conditions.remove(&id);
                *ability = StaticContinuousAbility::Battlefield {
                    id,
                    selector: PermanentSelector {
                        controller: ControllerSelector::SourceItself,
                        required_counter_kind: Some(kind),
                        ..PermanentSelector::default()
                    },
                    parts: StaticParts(vec![StaticPart::Abilities(AbilityChange {
                        doesnt_untap: true,
                        ..AbilityChange::default()
                    })]),
                };
            }
            Some(None) => {
                static_conditions.remove(&id);
                *ability = StaticContinuousAbility::Battlefield {
                    id,
                    selector: PermanentSelector {
                        controller: ControllerSelector::SourceItself,
                        any_counter: true,
                        ..PermanentSelector::default()
                    },
                    parts: StaticParts(vec![StaticPart::Abilities(AbilityChange {
                        doesnt_untap: true,
                        ..AbilityChange::default()
                    })]),
                };
            }
            _ => {}
        },
        _ => {}
    }
}

/// Lower one strictly-compiled `CompiledFaceV2` together with its printed `CatalogFace` metadata
/// into an engine [`Program`]. Caller is responsible for calling `Program::validate`.
pub(crate) fn lower_face_v2(
    card: &InventoryCard,
    face: &CatalogFace,
    compiled: &CompiledFaceV2,
    opts: &FaceMetaOptions,
    vocab: &CreatureTypeVocabulary,
) -> LowerResult<Program> {
    lower_face_v2_inner(
        card,
        face,
        compiled,
        opts,
        vocab,
        FaceLayoutFlags::default(),
    )
}

#[derive(Debug, Clone, Default)]
struct FaceLayoutFlags {
    allow_aftermath: bool,
    allow_fuse: bool,
    allow_disturb: bool,
    meld_partner_name: Option<String>,
}

fn infer_meld_partner_from_face(face: &CompiledFaceV2) -> Option<String> {
    fn from_cond(cond: &v2::ConditionExpr) -> Option<String> {
        match cond {
            v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
                from_cond(a).or_else(|| from_cond(b))
            }
            v2::ConditionExpr::Controls { filter, .. } => {
                let names: Vec<&str> = filter
                    .predicates
                    .iter()
                    .filter_map(|p| match p {
                        v2::FilterPredicate::Named(n) => Some(n.as_str()),
                        _ => None,
                    })
                    .collect();
                if !names.is_empty() {
                    return Some(names.join(" and "));
                }
                None
            }
            v2::ConditionExpr::Compare { lhs, .. } => {
                if let v2::ValueExpr::Count(filter) = lhs.as_ref() {
                    let names: Vec<&str> = filter
                        .predicates
                        .iter()
                        .filter_map(|p| match p {
                            v2::FilterPredicate::Named(n) => Some(n.as_str()),
                            _ => None,
                        })
                        .collect();
                    if !names.is_empty() {
                        return Some(names.join(" and "));
                    }
                }
                None
            }
            v2::ConditionExpr::SubjectCheck { subject, .. }
            | v2::ConditionExpr::SubjectState { subject, .. }
            | v2::ConditionExpr::SubjectMatches { subject, .. }
            | v2::ConditionExpr::ControlsSubject { subject, .. } => {
                fn from_subj(subj: &v2::SubjectRef) -> Option<String> {
                    match subj {
                        v2::SubjectRef::Compound(parts) => parts.iter().find_map(from_subj),
                        v2::SubjectRef::Group(filter)
                        | v2::SubjectRef::All(filter)
                        | v2::SubjectRef::Each(filter)
                        | v2::SubjectRef::Counted { filter, .. } => {
                            let names: Vec<&str> = filter
                                .predicates
                                .iter()
                                .filter_map(|p| match p {
                                    v2::FilterPredicate::Named(n) => Some(n.as_str()),
                                    _ => None,
                                })
                                .collect();
                            (!names.is_empty()).then(|| names.join(" and "))
                        }
                        _ => None,
                    }
                }
                from_subj(subject)
            }
            _ => None,
        }
    }
    fn from_effects(effects: &[v2::Effect]) -> Option<String> {
        for eff in effects {
            match eff {
                v2::Effect::BranchCondition {
                    condition,
                    then_body,
                    else_body,
                } => {
                    if let Some(name) = from_cond(condition)
                        .or_else(|| from_effects(then_body))
                        .or_else(|| from_effects(else_body))
                    {
                        return Some(name);
                    }
                }
                v2::Effect::BindVariable { body, .. } => {
                    if let Some(name) = from_effects(body) {
                        return Some(name);
                    }
                }
                _ => {}
            }
        }
        None
    }
    for ab in &face.abilities {
        match ab {
            v2::Ability::Triggered { trigger, body, .. } => {
                if let Some(name) = trigger
                    .intervening_if
                    .as_ref()
                    .and_then(from_cond)
                    .or_else(|| from_effects(body))
                {
                    return Some(name);
                }
            }
            v2::Ability::Activated { body, .. } => {
                if let Some(name) = from_effects(body) {
                    return Some(name);
                }
            }
            _ => {}
        }
    }
    None
}

fn replacement_chooses_card_type(rep: &v2::Replacement) -> bool {
    match rep {
        v2::Replacement::AsEnters(effects) => effects.iter().any(|eff| {
            matches!(
                eff,
                v2::Effect::PromptChoice {
                    kind: v2::ChoiceKind::ChooseCharacteristic(
                        v2::CharacteristicKind::CardType | v2::CharacteristicKind::CardTypeFrom(_),
                    ) | v2::ChoiceKind::ChooseSharedCardTypeAmongCraftCards { .. },
                    ..
                }
            )
        }),
        v2::Replacement::Compound(parts) => parts.iter().any(replacement_chooses_card_type),
        _ => false,
    }
}

fn face_reads_exiled_with_self(face: &CompiledFaceV2) -> bool {
    if face.statics.iter().any(|s| {
        let inner = match s {
            v2::StaticAbility::Conditional { inner, .. } => inner.as_ref(),
            other => other,
        };
        matches!(
            inner,
            v2::StaticAbility::HasStatsAndTypesOf {
                source: v2::SubjectRef::Group(f),
                ..
            } if f.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
        )
    }) || face
        .keywords
        .iter()
        .any(|k| k.kind == v2::KeywordKind::Hideaway)
        || face.replacements.iter().any(|r| {
            matches!(
                r,
                v2::Replacement::PlayerRule {
                    rule: v2::PlayerReplacementKind::DrawFromExiledPile,
                    ..
                }
            )
        })
    {
        return true;
    }
    fn effects_read(
        effects: &[v2::Effect],
        value_reads_exiled: &dyn Fn(&v2::ValueExpr) -> bool,
    ) -> bool {
        effects.iter().any(|eff| match eff {
            v2::Effect::MutatePlayer { mutation, .. } => match mutation {
                v2::PlayerMutation::AddMana(v2::ManaSpec::ColorFromDomain {
                    domain: v2::ManaColorDomain::ExiledWithSelf,
                    ..
                })
                | v2::PlayerMutation::ManaRule(v2::ManaRuleKind::SpendPurpose(
                    v2::ManaSpendPurpose::CastLastExiledWithSelf,
                )) => true,
                v2::PlayerMutation::GrantPlayPermission { subject, .. }
                | v2::PlayerMutation::RetargetAtRandom { subject }
                | v2::PlayerMutation::RollDieAndStore {
                    target: subject, ..
                }
                | v2::PlayerMutation::ActivateLoyaltyAsThoughUnactivated(subject) => {
                    subject_reads_exiled(subject)
                }
                v2::PlayerMutation::Retarget {
                    subject,
                    new_target,
                } => {
                    subject_reads_exiled(subject)
                        || new_target.as_deref().is_some_and(subject_reads_exiled)
                }
                v2::PlayerMutation::AddManaSpendRider {
                    spell_filter,
                    rider,
                } => filter_reads_exiled(spell_filter) || effects_read(rider, value_reads_exiled),
                v2::PlayerMutation::Behold(flt) => filter_reads_exiled(flt),
                v2::PlayerMutation::ChooseFilteredCardName { filter: flt }
                | v2::PlayerMutation::GuessCardNameOnDraft { filter: flt, .. } => {
                    filter_reads_exiled(flt)
                }
                v2::PlayerMutation::GainCounters { count: amount, .. }
                | v2::PlayerMutation::ScaledAction { amount, .. }
                | v2::PlayerMutation::Amass { amount, .. }
                | v2::PlayerMutation::Empower { amount, .. }
                | v2::PlayerMutation::XMaxBound(amount)
                | v2::PlayerMutation::OpenAttractions(amount)
                | v2::PlayerMutation::ReduceSpeed { amount, .. } => value_reads_exiled(amount),
                _ => false,
            },
            v2::Effect::IntroduceCard { subject, .. } => subject_reads_exiled(subject),
            v2::Effect::ZoneOp {
                subject,
                except,
                count,
                ..
            } => {
                subject_reads_exiled(subject)
                    || except.as_deref().is_some_and(subject_reads_exiled)
                    || count.as_ref().is_some_and(|c| value_reads_exiled(&c.count))
            }
            v2::Effect::CopyObject { subject, count, .. } => {
                subject_reads_exiled(subject) || value_reads_exiled(count)
            }
            v2::Effect::ApplyContinuous { effect, .. } => {
                static_reads_exiled(effect, value_reads_exiled)
            }
            v2::Effect::PromptChoice { kind, .. } | v2::Effect::SecretlyChoose { kind, .. } => {
                choice_kind_reads_exiled(kind, value_reads_exiled)
            }
            v2::Effect::BindVariable { expr, body, .. } => {
                value_reads_exiled(expr) || effects_read(body, value_reads_exiled)
            }
            v2::Effect::DefineVariable { expr, .. } => value_reads_exiled(expr),
            v2::Effect::MutateObject {
                subject, mutation, ..
            } => {
                subject_reads_exiled(subject)
                    || match mutation {
                        v2::ObjectMutation::PutCounters { count, .. }
                        | v2::ObjectMutation::RemoveCounters {
                            count: Some(count), ..
                        } => value_reads_exiled(count),
                        v2::ObjectMutation::ModifyPT { scale: Some(s), .. } => {
                            value_reads_exiled(s)
                        }
                        _ => false,
                    }
            }
            v2::Effect::AdjustLife { amount, .. } => value_reads_exiled(amount),
            v2::Effect::DealDamage {
                source,
                target,
                amount,
                ..
            } => {
                subject_reads_exiled(source)
                    || subject_reads_exiled(target)
                    || value_reads_exiled(amount)
            }
            v2::Effect::CreateToken { count, spec, .. } => {
                value_reads_exiled(count)
                    || match spec {
                        v2::TokenSpec::CopyOf { source, .. } => subject_reads_exiled(source),
                        v2::TokenSpec::Creature {
                            power, toughness, ..
                        } => {
                            power.as_ref().is_some_and(value_reads_exiled)
                                || toughness.as_ref().is_some_and(value_reads_exiled)
                        }
                        _ => false,
                    }
            }
            v2::Effect::Optional { body, .. }
            | v2::Effect::ScopedDuration { body, .. }
            | v2::Effect::IfPrevious { body, .. }
            | v2::Effect::ReflexiveTrigger(body)
            | v2::Effect::ReplacePrevious(body)
            | v2::Effect::DelayedTrigger { body, .. }
            | v2::Effect::StartingWith { body, .. }
            | v2::Effect::RepeatAsManyTimesAsYouChoose { body }
            | v2::Effect::BeforePriorFight(body)
            | v2::Effect::AsATeam(body)
            | v2::Effect::IfDidntPay { body, .. } => effects_read(body, value_reads_exiled),
            v2::Effect::Unless {
                body, condition, ..
            } => {
                effects_read(body, value_reads_exiled)
                    || condition
                        .as_ref()
                        .is_some_and(|c| cond_reads_exiled(c, value_reads_exiled))
            }
            v2::Effect::UnlessEffect { body, unless } => {
                effects_read(body, value_reads_exiled) || effects_read(unless, value_reads_exiled)
            }
            v2::Effect::ForEach { over, body } => {
                for_each_domain_reads_exiled(over, value_reads_exiled)
                    || effects_read(body, value_reads_exiled)
            }
            v2::Effect::FriendOrFoe {
                friend_body,
                foe_body,
            } => {
                effects_read(friend_body, value_reads_exiled)
                    || effects_read(foe_body, value_reads_exiled)
            }
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
                ..
            } => {
                cond_reads_exiled(condition, value_reads_exiled)
                    || effects_read(then_body, value_reads_exiled)
                    || effects_read(else_body, value_reads_exiled)
            }
            v2::Effect::EntersTappedAndAttacking { subject, .. }
            | v2::Effect::EntersBlocking { subject, .. }
            | v2::Effect::EntersFlipped { subject, .. }
            | v2::Effect::PutCardUnderLibraryTop { subject, .. } => subject_reads_exiled(subject),
            v2::Effect::RestartGame {
                keep_exiled: Some(f),
            } => filter_reads_exiled(f),
            _ => false,
        })
    }
    fn choice_kind_reads_exiled(
        kind: &v2::ChoiceKind,
        value_reads_exiled: &dyn Fn(&v2::ValueExpr) -> bool,
    ) -> bool {
        match kind {
            v2::ChoiceKind::ChooseObject(subj)
            | v2::ChoiceKind::ChooseKeywordAndGrant { subject: subj, .. }
            | v2::ChoiceKind::ChooseCounterFromList { subject: subj, .. }
            | v2::ChoiceKind::ChooseCounterOn(subj)
            | v2::ChoiceKind::ChooseRandomMissingCounter { subject: subj, .. } => {
                subject_reads_exiled(subj)
            }
            v2::ChoiceKind::ChooseColorOfFilter(flt)
            | v2::ChoiceKind::ChooseObjectsRange { filter: flt, .. } => filter_reads_exiled(flt),
            v2::ChoiceKind::Modal { modes, .. } => modes
                .iter()
                .any(|m| effects_read(&m.body, value_reads_exiled)),
            v2::ChoiceKind::ModalConditionalUpgrade {
                condition, modes, ..
            } => {
                cond_reads_exiled(condition, value_reads_exiled)
                    || modes
                        .iter()
                        .any(|m| effects_read(&m.body, value_reads_exiled))
            }
            v2::ChoiceKind::Spree { modes } => modes
                .iter()
                .any(|m| effects_read(&m.body, value_reads_exiled)),
            v2::ChoiceKind::VillainousChoice { options }
            | v2::ChoiceKind::ChooseBranch(options) => {
                options.iter().any(|b| effects_read(b, value_reads_exiled))
            }
            _ => false,
        }
    }
    fn for_each_domain_reads_exiled(
        over: &v2::ForEachDomain,
        value_reads_exiled: &dyn Fn(&v2::ValueExpr) -> bool,
    ) -> bool {
        match over {
            v2::ForEachDomain::PlayersMatching(subj) | v2::ForEachDomain::ColorsOfSubject(subj) => {
                subject_reads_exiled(subj)
            }
            v2::ForEachDomain::Object(flt)
            | v2::ForEachDomain::ColorAmong(flt)
            | v2::ForEachDomain::GraveyardWith(flt)
            | v2::ForEachDomain::EachPlayerWhoDidntMoveMatching { filter: flt, .. } => {
                filter_reads_exiled(flt)
            }
            v2::ForEachDomain::EachPlayerWhoDidnt { prior_action, .. } => {
                effects_read(prior_action, value_reads_exiled)
            }
            v2::ForEachDomain::Count(val) | v2::ForEachDomain::EachUnitOfValue(val) => {
                value_reads_exiled(val)
            }
            _ => false,
        }
    }
    fn subject_reads_exiled(subject: &v2::SubjectRef) -> bool {
        match subject {
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::ExiledObject | v2::AnaphoraRef::TheExiledCard,
            )
            | v2::SubjectRef::ExiledCardsUsedToCraft => true,
            v2::SubjectRef::Group(f)
            | v2::SubjectRef::All(f)
            | v2::SubjectRef::Each(f)
            | v2::SubjectRef::Counted { filter: f, .. }
            | v2::SubjectRef::TargetObject { filter: f, .. }
            | v2::SubjectRef::PlayersDealtCombatDamageBy { source: f, .. }
            | v2::SubjectRef::PlayerWhoControls { filter: f, .. }
            | v2::SubjectRef::LastDamageSourceController { source: f, .. } => {
                filter_reads_exiled(f)
            }
            v2::SubjectRef::Compound(parts) => parts.iter().any(subject_reads_exiled),
            v2::SubjectRef::CompoundChoice { items, .. } => items.iter().any(subject_reads_exiled),
            v2::SubjectRef::PlayerOtherThanController { of, .. } => subject_reads_exiled(of),
            _ => false,
        }
    }
    fn filter_reads_exiled(filter: &v2::ObjectFilter) -> bool {
        filter.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
            || filter.predicates.iter().any(|p| match p {
                v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ExiledThisWay) => {
                    true
                }
                v2::FilterPredicate::SharesPropertyWith { reference, .. } => {
                    subject_reads_exiled(reference)
                }
                v2::FilterPredicate::AnyOf(filters) => filters.iter().any(filter_reads_exiled),
                _ => false,
            })
    }
    let value_reads_exiled = |expr: &v2::ValueExpr| -> bool {
        fn rec(e: &v2::ValueExpr) -> bool {
            match e {
                v2::ValueExpr::SharedCardTypesWithExiledBySelf => true,
                v2::ValueExpr::ObjectStat { subject, .. } => subject_reads_exiled(subject),
                v2::ValueExpr::AggregateStat { filter, .. } | v2::ValueExpr::Count(filter) => {
                    filter_reads_exiled(filter)
                }
                v2::ValueExpr::Add(a, b)
                | v2::ValueExpr::Sub(a, b)
                | v2::ValueExpr::Min(a, b)
                | v2::ValueExpr::DifferenceBetween(a, b) => rec(a) || rec(b),
                _ => false,
            }
        }
        rec(expr)
    };
    fn cond_reads_exiled(
        cond: &v2::ConditionExpr,
        value_reads_exiled: &dyn Fn(&v2::ValueExpr) -> bool,
    ) -> bool {
        match cond {
            v2::ConditionExpr::SharesTypeWith { subject, other, .. } => {
                subject_reads_exiled(subject) || subject_reads_exiled(other)
            }
            v2::ConditionExpr::Flag(v2::ConditionFlag::CardsExiledWithSelf) => true,
            v2::ConditionExpr::FilterCheck { filter, .. }
            | v2::ConditionExpr::ZoneHasCount { filter, .. } => filter_reads_exiled(filter),
            v2::ConditionExpr::Compare { lhs, rhs, .. } => {
                value_reads_exiled(lhs) || value_reads_exiled(rhs)
            }
            v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
                cond_reads_exiled(a, value_reads_exiled) || cond_reads_exiled(b, value_reads_exiled)
            }
            v2::ConditionExpr::Not(inner) => cond_reads_exiled(inner, value_reads_exiled),
            _ => false,
        }
    }
    fn trigger_event_reads_exiled(ev: &v2::TriggerEvent) -> bool {
        match ev {
            v2::TriggerEvent::SpellCast { spell, .. }
            | v2::TriggerEvent::SpellCopied { spell, .. } => {
                spell.as_ref().is_some_and(filter_reads_exiled)
            }
            v2::TriggerEvent::ZoneChange { subject, .. } | v2::TriggerEvent::Dies { subject } => {
                subject_reads_exiled(subject)
            }
            v2::TriggerEvent::Attacks { subject, .. } => {
                subject.as_ref().is_some_and(subject_reads_exiled)
            }
            v2::TriggerEvent::DealsDamage { source, target, .. } => {
                source.as_ref().is_some_and(subject_reads_exiled)
                    || target.as_ref().is_some_and(subject_reads_exiled)
            }
            _ => false,
        }
    }
    fn static_reads_exiled(
        st: &v2::StaticAbility,
        value_reads_exiled: &dyn Fn(&v2::ValueExpr) -> bool,
    ) -> bool {
        match st {
            v2::StaticAbility::VisibilityRule {
                kind: v2::VisibilityKind::LookAtExiledWithSelf,
                ..
            }
            | v2::StaticAbility::ZoneCastPermission {
                subject: Some(v2::SubjectRef::Anaphora(v2::AnaphoraRef::TheExiledCard)),
                ..
            } => true,
            v2::StaticAbility::ZoneCastPermission {
                filter, condition, ..
            } => {
                filter.as_ref().is_some_and(filter_reads_exiled)
                    || condition
                        .as_ref()
                        .is_some_and(|c| cond_reads_exiled(c, value_reads_exiled))
            }
            v2::StaticAbility::ZoneCastPermissionExt {
                filter, condition, ..
            } => {
                filter.as_ref().is_some_and(filter_reads_exiled)
                    || condition
                        .as_ref()
                        .is_some_and(|c| cond_reads_exiled(c, value_reads_exiled))
            }
            v2::StaticAbility::CostModifier {
                subject,
                scale,
                condition,
                ..
            } => {
                filter_reads_exiled(subject)
                    || scale.as_ref().is_some_and(value_reads_exiled)
                    || condition
                        .as_ref()
                        .is_some_and(|c| cond_reads_exiled(c, value_reads_exiled))
            }
            v2::StaticAbility::CostModifierMaxCap { inner, .. } => {
                static_reads_exiled(inner, value_reads_exiled)
            }
            v2::StaticAbility::Conditional { condition, inner } => {
                cond_reads_exiled(condition, value_reads_exiled)
                    || static_reads_exiled(inner, value_reads_exiled)
            }
            v2::StaticAbility::SubjectRule {
                rule: v2::SubjectStaticRule::CopyActivatedAbilities(f),
                ..
            } => f.flags.contains(v2::FilterFlags::EXILED_WITH_SELF),
            v2::StaticAbility::DynamicBasePT {
                power, toughness, ..
            } => {
                power.as_ref().is_some_and(value_reads_exiled)
                    || toughness.as_ref().is_some_and(value_reads_exiled)
            }
            v2::StaticAbility::ContinuousModifyPT { scale: Some(s), .. } => value_reads_exiled(s),
            v2::StaticAbility::BindVariable { expr, inner, .. } => {
                value_reads_exiled(expr) || static_reads_exiled(inner, value_reads_exiled)
            }
            v2::StaticAbility::CantCastSpellsMatching {
                filter, condition, ..
            } => {
                filter_reads_exiled(filter)
                    || condition
                        .as_ref()
                        .is_some_and(|c| cond_reads_exiled(c, value_reads_exiled))
            }
            v2::StaticAbility::RuleRestriction {
                subject, condition, ..
            } => {
                subject.as_ref().is_some_and(subject_reads_exiled)
                    || condition
                        .as_ref()
                        .is_some_and(|c| cond_reads_exiled(c, value_reads_exiled))
            }
            v2::StaticAbility::Compound(list) => list
                .iter()
                .any(|s| static_reads_exiled(s, value_reads_exiled)),
            _ => false,
        }
    }
    face.statics
        .iter()
        .any(|st| static_reads_exiled(st, &value_reads_exiled))
        || face.abilities.iter().any(|ab| match ab {
            v2::Ability::Triggered { trigger, body, .. } => {
                effects_read(body, &value_reads_exiled)
                    || trigger.events.iter().any(trigger_event_reads_exiled)
                    || trigger
                        .intervening_if
                        .as_ref()
                        .is_some_and(|c| cond_reads_exiled(c, &value_reads_exiled))
                    || trigger
                        .trigger_time_cond
                        .as_ref()
                        .is_some_and(|c| cond_reads_exiled(c, &value_reads_exiled))
            }
            v2::Ability::Activated {
                body, restrictions, ..
            } => {
                effects_read(body, &value_reads_exiled)
                    || restrictions.iter().any(|r| match r {
                        v2::ActivationRestriction::OnlyIf(c) => {
                            cond_reads_exiled(c, &value_reads_exiled)
                        }
                        _ => false,
                    })
            }
            v2::Ability::Loyalty { body, .. } | v2::Ability::SagaChapter { body, .. } => {
                effects_read(body, &value_reads_exiled)
            }
            _ => false,
        })
}

fn is_self_flash_grant(eff: &v2::Effect) -> bool {
    matches!(
        eff,
        v2::Effect::MutateObject {
            subject: v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
            mutation: v2::ObjectMutation::GrantKeywords(kws),
            ..
        } if matches!(
            kws.as_slice(),
            [v2::KeywordSpec {
                kind: v2::KeywordKind::Flash,
                param: None,
            }]
        )
    )
}

fn extract_spell_conditional_flash(eff: &v2::Effect) -> Option<&v2::ConditionExpr> {
    match eff {
        v2::Effect::MutateObject {
            duration: v2::Duration::ForAsLongAs(cond),
            ..
        } if is_self_flash_grant(eff) => Some(cond.as_ref()),
        v2::Effect::ScopedDuration {
            duration: v2::Duration::ForAsLongAs(cond),
            body,
        } if body.len() == 1 && is_self_flash_grant(&body[0]) => Some(cond.as_ref()),
        _ => None,
    }
}

fn scan_effects_for_entry_choice_labels(effects: &[v2::Effect], out: &mut Vec<String>) {
    if !out.is_empty() {
        return;
    }
    for eff in effects {
        match eff {
            v2::Effect::PromptChoice {
                kind: v2::ChoiceKind::ChooseNamedOptions(labels),
                ..
            } if !labels.is_empty() => {
                *out = labels.clone();
                return;
            }
            v2::Effect::BindVariable { body, .. }
            | v2::Effect::Optional { body, .. }
            | v2::Effect::ScopedDuration { body, .. }
            | v2::Effect::StartingWith { body, .. }
            | v2::Effect::ForEach { body, .. }
            | v2::Effect::IfPrevious { body, .. }
            | v2::Effect::ReflexiveTrigger(body)
            | v2::Effect::ReplacePrevious(body)
            | v2::Effect::Unless { body, .. } => {
                scan_effects_for_entry_choice_labels(body, out);
                if !out.is_empty() {
                    return;
                }
            }
            v2::Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                scan_effects_for_entry_choice_labels(then_body, out);
                if !out.is_empty() {
                    return;
                }
                scan_effects_for_entry_choice_labels(else_body, out);
                if !out.is_empty() {
                    return;
                }
            }
            v2::Effect::UnlessEffect { body, unless } => {
                scan_effects_for_entry_choice_labels(body, out);
                if !out.is_empty() {
                    return;
                }
                scan_effects_for_entry_choice_labels(unless, out);
                if !out.is_empty() {
                    return;
                }
            }
            v2::Effect::ApplyReplacement { replacement, .. } => {
                if let v2::Replacement::AsEnters(inner) = replacement.as_ref() {
                    scan_effects_for_entry_choice_labels(inner, out);
                    if !out.is_empty() {
                        return;
                    }
                }
            }
            _ => {}
        }
    }
}

fn populate_entry_choice_labels(replacements: &[v2::Replacement], ctx: &mut LowerCtx<'_>) {
    for rep in replacements {
        if let v2::Replacement::AsEnters(effects) = rep {
            scan_effects_for_entry_choice_labels(effects, &mut ctx.entry_choice_labels);
            for eff in effects {
                if let v2::Effect::PromptChoice {
                    kind: v2::ChoiceKind::ChooseAbilitiesFromList { count, keywords },
                    ..
                } = eff
                    && ctx.entry_chosen_ability_combos.is_empty()
                    && let Some((labels, combos)) =
                        crate::v2_lowering::replacement::build_ability_choice_combos(
                            *count, keywords, ctx,
                        )
                {
                    ctx.entry_choice_labels = labels;
                    ctx.entry_chosen_ability_combos = combos;
                }
            }
            if !ctx.entry_choice_labels.is_empty() {
                return;
            }
        }
    }
}

fn populate_kicker_costs(
    keywords: &[v2::KeywordSpec],
    statics: &[v2::StaticAbility],
    is_spell: bool,
    program: &Program,
    ctx: &mut LowerCtx<'_>,
) {
    for kw in keywords {
        match kw.kind {
            v2::KeywordKind::Kicker => {
                if let Some(v2::KeywordParam::Cost(costs)) = &kw.param {
                    if costs.len() >= 2 && costs.iter().all(|c| matches!(c, v2::Cost::Mana(_))) {
                        for single in costs {
                            ctx.kicker_costs.push(single.clone());
                        }
                    } else if let Some(first) = costs.first() {
                        ctx.kicker_costs.push(first.clone());
                    }
                }
            }
            v2::KeywordKind::Multikicker => {
                if let Some(v2::KeywordParam::Cost(costs)) = &kw.param
                    && let Some(first) = costs.first()
                {
                    ctx.kicker_costs.push(first.clone());
                }
            }
            v2::KeywordKind::Buyback | v2::KeywordKind::Entwine => {
                // Keep `ctx.kicker_costs` indices aligned with `program.additional_cast_costs`.
                ctx.kicker_costs.push(v2::Cost::TapSelf);
            }
            v2::KeywordKind::Replicate if !program.has_type(CardType::Land) => {
                ctx.kicker_costs.push(v2::Cost::TapSelf);
            }
            v2::KeywordKind::Offspring | v2::KeywordKind::Squad if !is_spell => {
                ctx.kicker_costs.push(v2::Cost::TapSelf);
            }
            _ => {}
        }
    }
    for st in statics {
        if let v2::StaticAbility::AdditionalCost {
            costs,
            optional: true,
            spell_filter: None,
        } = st
            && !costs.is_empty()
            && matches!(
                costs.last(),
                Some(v2::Cost::PayCostAnyNumberOfTimes(inner))
                    if matches!(inner.as_ref(), v2::Cost::Mana(_))
            )
            && costs.iter().all(|c| {
                matches!(c, v2::Cost::Mana(_))
                    || matches!(
                        c,
                        v2::Cost::PayCostAnyNumberOfTimes(inner)
                            if matches!(inner.as_ref(), v2::Cost::Mana(_))
                    )
            })
        {
            for c in costs {
                match c {
                    v2::Cost::Mana(mc) => ctx.kicker_costs.push(v2::Cost::Mana(mc.clone())),
                    v2::Cost::PayCostAnyNumberOfTimes(inner) => {
                        if let v2::Cost::Mana(mc) = inner.as_ref() {
                            ctx.kicker_costs.push(v2::Cost::Mana(mc.clone()));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn is_created_token_anaphora(subject: &v2::SubjectRef) -> bool {
    matches!(
        subject,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
                | v2::AnaphoraRef::Them
                | v2::AnaphoraRef::ThatToken
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThatObject
                | v2::AnaphoraRef::ThoseCreatures
                | v2::AnaphoraRef::ThosePermanents
                | v2::AnaphoraRef::TheCopy
                | v2::AnaphoraRef::TheCopies
        )
    ) || matches!(
        subject,
        v2::SubjectRef::Group(filter)
            if *filter.as_ref()
                == v2::ObjectFilter {
                    token: Some(true),
                    ..Default::default()
                }
    )
}

/// Fuse `[CreateToken(Creature), MutateObject(token_anaphora, GrantAbility(face), Permanent|Instant)]`
/// into `TokenSpec::Creature.abilities` whenever `face` carries static abilities so the token's
/// own `Program` hosts those static abilities natively (CR 707.2), then apply typed `v2::Effect`
/// normalizations (scoped duration push-down, delayed end-of-combat one-shots, dynamic `Unless`
/// mana reduction fusion, temporary `ZoneCastPermission` to `GrantPlayPermission`, redundant
/// face-down exile look-at elision, and counter-removal reflexive trigger fusion).
fn fuse_create_token_grant_ability(effects: &[v2::Effect]) -> Vec<v2::Effect> {
    let fused = fuse_create_token_grant_ability_inner(effects);
    normalize_effects_v2(&fused, false, false)
}

fn normalize_triggered_body_effects(
    trigger: &v2::TriggerSpec,
    effects: &[v2::Effect],
) -> Vec<v2::Effect> {
    let fused = fuse_create_token_grant_ability_inner(effects);
    let self_gy = trigger
        .intervening_if
        .as_ref()
        .is_some_and(cond_requires_self_in_graveyard);
    normalize_effects_v2(&fused, false, self_gy)
}

fn fuse_create_token_grant_ability_inner(effects: &[v2::Effect]) -> Vec<v2::Effect> {
    let mut out = Vec::with_capacity(effects.len());
    let mut i = 0;
    while i < effects.len() {
        let mut current = fuse_create_token_grant_ability_in_effect(&effects[i]);
        if let v2::Effect::CreateToken {
            spec:
                v2::TokenSpec::Creature {
                    keywords,
                    abilities,
                    ..
                },
            ..
        } = &mut current
        {
            while let Some(next_eff) = effects.get(i + 1) {
                match next_eff {
                    v2::Effect::MutateObject {
                        subject,
                        mutation: v2::ObjectMutation::GrantAbility(face),
                        duration: v2::Duration::Permanent | v2::Duration::Instant,
                    } if is_created_token_anaphora(subject)
                        && (!face.statics.is_empty()
                            || !face.replacements.is_empty()
                            || face
                                .keywords
                                .iter()
                                .any(|k| k.kind == v2::KeywordKind::Enchant)) =>
                    {
                        abilities.push(face.as_ref().clone());
                        i += 1;
                    }
                    v2::Effect::MutateObject {
                        subject,
                        mutation: v2::ObjectMutation::GrantKeywords(kws),
                        duration: v2::Duration::Permanent | v2::Duration::Instant,
                    } if is_created_token_anaphora(subject)
                        && kws.iter().any(|k| k.kind == v2::KeywordKind::Enchant) =>
                    {
                        keywords.extend(kws.iter().cloned());
                        i += 1;
                    }
                    _ => break,
                }
            }
        }
        out.push(current);
        i += 1;
    }
    out
}

fn fuse_create_token_grant_ability_in_effect(eff: &v2::Effect) -> v2::Effect {
    match eff {
        v2::Effect::PromptChoice { chooser, kind } => {
            let new_kind = match kind {
                v2::ChoiceKind::Modal { count, modes } => v2::ChoiceKind::Modal {
                    count: *count,
                    modes: modes
                        .iter()
                        .map(|m| v2::ModalMode {
                            body: fuse_create_token_grant_ability_inner(&m.body),
                        })
                        .collect(),
                },
                v2::ChoiceKind::Spree { modes } => v2::ChoiceKind::Spree {
                    modes: modes
                        .iter()
                        .map(|m| v2::SpreeMode {
                            cost: m.cost.clone(),
                            body: fuse_create_token_grant_ability_inner(&m.body),
                        })
                        .collect(),
                },
                v2::ChoiceKind::VillainousChoice { options } => v2::ChoiceKind::VillainousChoice {
                    options: options
                        .iter()
                        .map(|opt| fuse_create_token_grant_ability_inner(opt))
                        .collect(),
                },
                v2::ChoiceKind::ChooseBranch(branches) => v2::ChoiceKind::ChooseBranch(
                    branches
                        .iter()
                        .map(|b| fuse_create_token_grant_ability_inner(b))
                        .collect(),
                ),
                other => other.clone(),
            };
            v2::Effect::PromptChoice {
                chooser: *chooser,
                kind: new_kind,
            }
        }
        v2::Effect::Optional { actor, body } => v2::Effect::Optional {
            actor: *actor,
            body: fuse_create_token_grant_ability_inner(body),
        },
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } => v2::Effect::BranchCondition {
            condition: condition.clone(),
            then_body: fuse_create_token_grant_ability_inner(then_body),
            else_body: fuse_create_token_grant_ability_inner(else_body),
        },
        v2::Effect::IfPrevious { succeeded, body } => v2::Effect::IfPrevious {
            succeeded: *succeeded,
            body: fuse_create_token_grant_ability_inner(body),
        },
        v2::Effect::ReflexiveTrigger(body) => {
            v2::Effect::ReflexiveTrigger(fuse_create_token_grant_ability_inner(body))
        }
        v2::Effect::ReplacePrevious(body) => {
            v2::Effect::ReplacePrevious(fuse_create_token_grant_ability_inner(body))
        }
        v2::Effect::Unless {
            body,
            payer,
            cost,
            condition,
        } => v2::Effect::Unless {
            body: fuse_create_token_grant_ability_inner(body),
            payer: *payer,
            cost: cost.clone(),
            condition: condition.clone(),
        },
        v2::Effect::UnlessEffect { body, unless } => v2::Effect::UnlessEffect {
            body: fuse_create_token_grant_ability_inner(body),
            unless: fuse_create_token_grant_ability_inner(unless),
        },
        v2::Effect::ForEach { over, body } => v2::Effect::ForEach {
            over: over.clone(),
            body: fuse_create_token_grant_ability_inner(body),
        },
        v2::Effect::BindVariable { var, expr, body } => v2::Effect::BindVariable {
            var: *var,
            expr: expr.clone(),
            body: fuse_create_token_grant_ability_inner(body),
        },
        v2::Effect::DelayedTrigger { trigger, body } => v2::Effect::DelayedTrigger {
            trigger: trigger.clone(),
            body: fuse_create_token_grant_ability_inner(body),
        },
        v2::Effect::ScopedDuration { duration, body } => v2::Effect::ScopedDuration {
            duration: duration.clone(),
            body: if matches!(
                duration,
                v2::Duration::Permanent | v2::Duration::ForTheRestOfTheGame
            ) {
                fuse_create_token_grant_ability_inner(body)
            } else {
                body.clone()
            },
        },
        v2::Effect::StartingWith { player, body } => v2::Effect::StartingWith {
            player: *player,
            body: fuse_create_token_grant_ability_inner(body),
        },
        other => other.clone(),
    }
}

fn pure_generic_mana_i32(mc: &v2::ManaCost) -> Option<i32> {
    if mc.symbols.is_empty() {
        return None;
    }
    let mut total: i32 = 0;
    for sym in &mc.symbols {
        match sym {
            v2::ManaSymbol::Generic(n) => {
                total = total.checked_add(i32::from(*n))?;
            }
            _ => return None,
        }
    }
    (total > 0).then_some(total)
}

fn is_face_down_exile_effect(eff: &v2::Effect) -> bool {
    match eff {
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Exile { face_down, .. },
            modifiers,
            ..
        } => *face_down || modifiers.face_down,
        v2::Effect::ZoneOp {
            actor: v2::PlayerRef::You,
            op: v2::ZoneOpKind::SearchLibrary { .. },
            to: Some(dest),
            modifiers,
            ..
        } => dest.zone == v2::ZoneKind::Exile && modifiers.face_down,
        _ => false,
    }
}

fn effect_moves_zone_for_face_down_exile(eff: &v2::Effect) -> bool {
    match eff {
        v2::Effect::ZoneOp { op, .. } => !matches!(
            op,
            v2::ZoneOpKind::Shuffle | v2::ZoneOpKind::LookAt | v2::ZoneOpKind::Reveal
        ),
        v2::Effect::Optional { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ForEach { body, .. }
        | v2::Effect::Unless { body, .. }
        | v2::Effect::StartingWith { body, .. } => {
            body.iter().any(effect_moves_zone_for_face_down_exile)
        }
        v2::Effect::UnlessEffect { body, unless } => {
            body.iter().any(effect_moves_zone_for_face_down_exile)
                || unless.iter().any(effect_moves_zone_for_face_down_exile)
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            then_body.iter().any(effect_moves_zone_for_face_down_exile)
                || else_body.iter().any(effect_moves_zone_for_face_down_exile)
        }
        _ => false,
    }
}

fn is_while_exiled_duration(dur: &v2::Duration) -> bool {
    matches!(dur, v2::Duration::ForAsLongAsExiled)
        || matches!(
            dur,
            v2::Duration::ForAsLongAs(cond)
                if matches!(
                    cond.as_ref(),
                    v2::ConditionExpr::SubjectCheck {
                        kind: v2::SubjectConditionKind::RemainsExiled,
                        ..
                    } | v2::ConditionExpr::InZone {
                        zone: v2::ZoneRef {
                            zone: v2::ZoneKind::Exile,
                            ..
                        },
                        ..
                    }
                )
        )
}

fn is_redundant_face_down_look_at(eff: &v2::Effect) -> bool {
    let v2::Effect::ScopedDuration { duration, body } = eff else {
        return false;
    };
    if !is_while_exiled_duration(duration) {
        return false;
    }
    matches!(
        body.as_slice(),
        [v2::Effect::ZoneOp {
            actor: v2::PlayerRef::You,
            op: v2::ZoneOpKind::LookAt,
            subject: v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::Them
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ThoseCards
                    | v2::AnaphoraRef::TheExiledCard
            ),
            from,
            to: None,
            count: None,
            ..
        }] if from.is_empty()
    )
}

fn try_rewrite_temp_zone_cast_permission(
    eff: &v2::Effect,
    in_scoped_duration: bool,
    self_graveyard_antecedent: bool,
) -> Option<v2::Effect> {
    let v2::Effect::ApplyContinuous { effect, duration } = eff else {
        return None;
    };
    let v2::StaticAbility::ZoneCastPermission {
        player,
        filter: None,
        subject: Some(subj),
        zone: Some(zone_ref),
        mode,
        condition: None,
    } = effect.as_ref()
    else {
        return None;
    };
    if !matches!(
        zone_ref.zone,
        v2::ZoneKind::Exile | v2::ZoneKind::Graveyard | v2::ZoneKind::Hand
    ) {
        return None;
    }
    let valid_duration = matches!(
        duration,
        v2::Duration::UntilEndOfTurn
            | v2::Duration::UntilEndOfNextTurn
            | v2::Duration::UntilYourNextEndStep
            | v2::Duration::UntilYourNextUpkeep
            | v2::Duration::ForAsLongAsExiled
            | v2::Duration::ForAsLongAs(_)
            | v2::Duration::Permanent
            | v2::Duration::ForTheRestOfTheGame
    ) || (in_scoped_duration && *duration == v2::Duration::Instant);
    if !valid_duration {
        return None;
    }
    let (cast_only, free) = match mode {
        v2::CastPermissionMode::CastFromZone => (true, false),
        v2::CastPermissionMode::WithoutPaying => (true, true),
        v2::CastPermissionMode::PlayFromZone {
            top_only: false,
            lands: true,
            spells: true,
        } => (false, false),
        v2::CastPermissionMode::PlayFromZone {
            top_only: false,
            lands: false,
            spells: true,
        } => (true, false),
        _ => return None,
    };
    let rewritten_subj = if self_graveyard_antecedent
        && zone_ref.zone == v2::ZoneKind::Graveyard
        && matches!(subj, v2::SubjectRef::Anaphora(v2::AnaphoraRef::It))
    {
        v2::SubjectRef::SelfObject
    } else {
        subj.clone()
    };
    Some(v2::Effect::MutatePlayer {
        player: *player,
        mutation: v2::PlayerMutation::GrantPlayPermission {
            cast_only,
            subject: Box::new(rewritten_subj),
            free,
        },
        duration: duration.clone(),
    })
}

fn try_fuse_unless_cost_reduction(current: &mut v2::Effect, next: &v2::Effect) -> bool {
    let v2::Effect::Unless {
        cost: cost_slot,
        condition: None,
        ..
    } = current
    else {
        return false;
    };
    let Some(v2::Cost::Mana(base_mc)) = cost_slot.as_ref() else {
        return false;
    };
    let Some(base_generic) = pure_generic_mana_i32(base_mc) else {
        return false;
    };
    let v2::Effect::ApplyContinuous {
        effect: static_eff,
        duration: v2::Duration::Permanent | v2::Duration::Instant,
    } = next
    else {
        return false;
    };
    let v2::StaticAbility::CostModifier {
        subject,
        self_spell: _,
        delta,
        less: true,
        scale,
        min_mana: None,
        condition: None,
    } = static_eff.as_ref()
    else {
        return false;
    };
    if *subject != v2::ObjectFilter::default() {
        return false;
    }
    let Some(delta_generic) = pure_generic_mana_i32(delta) else {
        return false;
    };
    let reduction = match scale {
        None => v2::ValueExpr::Const(delta_generic),
        Some(s) if delta_generic == 1 => s.clone(),
        Some(s) => v2::ValueExpr::Mul(
            Box::new(v2::ValueExpr::Const(delta_generic)),
            Box::new(s.clone()),
        ),
    };
    let net_expr = v2::ValueExpr::Sub(
        Box::new(v2::ValueExpr::Const(base_generic)),
        Box::new(reduction),
    );
    *cost_slot = Some(v2::Cost::ScaledMana {
        base: v2::ManaCost {
            symbols: vec![v2::ManaSymbol::Generic(1)],
        },
        scale: net_expr,
    });
    true
}

fn extract_self_counter_removed_delayed(
    eff: &v2::Effect,
) -> Option<(&v2::CounterKind, &[v2::Effect])> {
    let v2::Effect::DelayedTrigger {
        trigger: v2::DelayedTriggerKind::Event(trig),
        body,
    } = eff
    else {
        return None;
    };
    if !trig.has_no_conditions() {
        return None;
    }
    let [
        v2::TriggerEvent::CounterEvent {
            subject: v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
            kind,
            event:
                v2::CounterTriggerKind::Removed {
                    while_exiled: false,
                    ..
                },
        },
    ] = trig.events.as_slice()
    else {
        return None;
    };
    Some((kind, body.as_slice()))
}

fn self_remove_counter_kind(eff: &v2::Effect) -> Option<&v2::CounterKind> {
    match eff {
        v2::Effect::MutateObject {
            subject: v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
            mutation: v2::ObjectMutation::RemoveCounters { kind, count, all },
            duration: v2::Duration::Instant,
        } if *all || matches!(count, None | Some(v2::ValueExpr::Const(1))) => Some(kind),
        v2::Effect::Optional {
            actor: v2::PlayerRef::You,
            body,
        } => body.last().and_then(self_remove_counter_kind),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum SelfExileReplacementKind {
    Dies,
    LeavesBattlefield,
}

fn extract_self_exile_replacement(rep: &v2::Replacement) -> Option<SelfExileReplacementKind> {
    match rep {
        v2::Replacement::Rule(v2::ReplacementRuleKind::LeaveBattlefieldExileInstead) => {
            Some(SelfExileReplacementKind::LeavesBattlefield)
        }
        v2::Replacement::EventInstead { event, instead } => {
            let [
                v2::Effect::ZoneOp {
                    op:
                        v2::ZoneOpKind::Exile {
                            face_down: false,
                            counters: None,
                        },
                    subject: dest_subj,
                    from,
                    to: None,
                    modifiers,
                    except: None,
                    count: None,
                    ..
                },
            ] = instead.as_slice()
            else {
                return None;
            };
            if !from.is_empty() || !crate::v2_lowering::effect::is_empty_entry_modifiers(modifiers)
            {
                return None;
            }
            if !matches!(
                dest_subj,
                v2::SubjectRef::SelfObject
                    | v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatObject
                            | v2::AnaphoraRef::ThatLand
                            | v2::AnaphoraRef::ThatCard
                    )
            ) {
                return None;
            }
            match event {
                v2::TriggerEvent::Dies {
                    subject:
                        v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                } => Some(SelfExileReplacementKind::Dies),
                v2::TriggerEvent::ZoneChange {
                    from: Some(v2::ZoneKind::Battlefield),
                    exclude_from: None,
                    to: None,
                    subject:
                        v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                    ..
                } => Some(SelfExileReplacementKind::LeavesBattlefield),
                _ => None,
            }
        }
        _ => None,
    }
}

fn build_exile_replacement_effect(
    kind: SelfExileReplacementKind,
    subject: v2::SubjectRef,
    duration: v2::Duration,
) -> v2::Effect {
    let event = match kind {
        SelfExileReplacementKind::Dies => v2::TriggerEvent::Dies { subject },
        SelfExileReplacementKind::LeavesBattlefield => v2::TriggerEvent::ZoneChange {
            from: Some(v2::ZoneKind::Battlefield),
            exclude_from: None,
            to: None,
            subject,
            by_controller_spell_or_ability: false,
            entered_tapped: None,
        },
    };
    let exile_op = v2::Effect::ZoneOp {
        actor: v2::PlayerRef::You,
        op: v2::ZoneOpKind::Exile {
            face_down: false,
            counters: None,
        },
        subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
        from: Vec::new(),
        to: None,
        modifiers: v2::EntryModifiers::default(),
        except: None,
        count: None,
    };
    v2::Effect::ApplyReplacement {
        replacement: Box::new(v2::Replacement::EventInstead {
            event,
            instead: vec![exile_op],
        }),
        duration,
    }
}

fn try_rewrite_grant_self_exile_replacement(eff: &v2::Effect) -> Option<Vec<v2::Effect>> {
    let v2::Effect::MutateObject {
        subject,
        mutation: v2::ObjectMutation::GrantAbility(face),
        duration,
    } = eff
    else {
        return None;
    };
    if !face.is_ok() || !face.spell_effects.is_empty() || face.replacements.len() != 1 {
        return None;
    }
    let kind = extract_self_exile_replacement(&face.replacements[0])?;
    let has_other =
        !face.keywords.is_empty() || !face.abilities.is_empty() || !face.statics.is_empty();
    let repl_subject = match subject {
        v2::SubjectRef::SelfObject => v2::SubjectRef::SelfObject,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatToken
            | v2::AnaphoraRef::ThatCard,
        ) => v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
        v2::SubjectRef::All(_) | v2::SubjectRef::Each(_) | v2::SubjectRef::Group(_) => {
            subject.clone()
        }
        v2::SubjectRef::TargetObject { .. } if has_other => {
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
        }
        _ => return None,
    };
    let apply_repl = build_exile_replacement_effect(kind, repl_subject, duration.clone());
    if has_other {
        let mut rest_face = face.as_ref().clone();
        rest_face.replacements.clear();
        Some(vec![
            v2::Effect::MutateObject {
                subject: subject.clone(),
                mutation: v2::ObjectMutation::GrantAbility(Box::new(rest_face)),
                duration: duration.clone(),
            },
            apply_repl,
        ])
    } else {
        Some(vec![apply_repl])
    }
}

fn normalize_effects_v2(
    effects: &[v2::Effect],
    in_scoped_duration: bool,
    self_graveyard_antecedent: bool,
) -> Vec<v2::Effect> {
    let mut out = Vec::with_capacity(effects.len());
    let mut saw_face_down_exile = false;
    let mut i = 0;
    while i < effects.len() {
        let raw = &effects[i];
        if saw_face_down_exile {
            if is_redundant_face_down_look_at(raw) {
                i += 1;
                continue;
            }
            if let v2::Effect::Optional {
                actor: v2::PlayerRef::You,
                body,
            } = raw
                && body.iter().any(is_redundant_face_down_look_at)
            {
                let remaining: Vec<v2::Effect> = body
                    .iter()
                    .filter(|e| !is_redundant_face_down_look_at(e))
                    .cloned()
                    .collect();
                if !remaining.is_empty() {
                    let norm_rem = normalize_effects_v2(
                        &remaining,
                        in_scoped_duration,
                        self_graveyard_antecedent,
                    );
                    if !norm_rem.is_empty() {
                        out.push(v2::Effect::Optional {
                            actor: v2::PlayerRef::You,
                            body: norm_rem,
                        });
                    }
                }
                i += 1;
                continue;
            }
        }

        if let Some(rewritten) = try_rewrite_grant_self_exile_replacement(raw) {
            out.extend(rewritten);
            i += 1;
            continue;
        }

        let mut current =
            normalize_single_effect_v2(raw, in_scoped_duration, self_graveyard_antecedent);
        if is_face_down_exile_effect(&current) {
            saw_face_down_exile = true;
        } else if effect_moves_zone_for_face_down_exile(&current) {
            saw_face_down_exile = false;
        }

        if let Some(next) = effects.get(i + 1)
            && try_fuse_unless_cost_reduction(&mut current, next)
        {
            i += 1;
        }

        if let Some((ev_kind, follow_body)) = effects
            .get(i + 1)
            .and_then(extract_self_counter_removed_delayed)
        {
            if let v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::ChooseBranch(branches),
            } = &mut current
                && branches.len() >= 2
            {
                let mut matching_idx: Option<usize> = None;
                let mut multiple = false;
                for (b_idx, branch) in branches.iter().enumerate() {
                    if let Some(rem_kind) = branch.last().and_then(self_remove_counter_kind)
                        && (matches!(ev_kind, v2::CounterKind::Any) || ev_kind == rem_kind)
                        && matching_idx.replace(b_idx).is_some()
                    {
                        multiple = true;
                        break;
                    }
                }
                if !multiple && let Some(rem_idx) = matching_idx {
                    branches[rem_idx].push(v2::Effect::ReflexiveTrigger(normalize_effects_v2(
                        follow_body,
                        false,
                        false,
                    )));
                    out.push(current);
                    i += 2;
                    continue;
                }
            } else if let Some(rem_kind) = self_remove_counter_kind(&current)
                && (matches!(ev_kind, v2::CounterKind::Any) || ev_kind == rem_kind)
            {
                out.push(current);
                out.push(v2::Effect::ReflexiveTrigger(normalize_effects_v2(
                    follow_body,
                    false,
                    false,
                )));
                i += 2;
                continue;
            }
        }

        // Fuse `[PromptChoice(Modal(Exact(1), modes)), ScopedDuration(dur, [ModifyBasePTFromModalChoice, ...])]`
        // (e.g. Wild Shape) by applying the shared TargetObject subject and duration to each mode's
        // `Anaphora(It)` characteristic mutation.
        if let v2::Effect::PromptChoice {
            chooser,
            kind:
                v2::ChoiceKind::Modal {
                    count: v2::ChoiceCount::Exact(1),
                    modes,
                },
        } = &current
            && let Some(v2::Effect::ScopedDuration { duration, body }) = effects.get(i + 1)
            && let Some(v2::Effect::MutateObject {
                subject: target_subject @ v2::SubjectRef::TargetObject { .. },
                mutation: v2::ObjectMutation::ModifyBasePTFromModalChoice,
                ..
            }) = body.first()
            && !modes.is_empty()
            && body[1..].iter().all(|eff| {
                matches!(
                    eff,
                    v2::Effect::MutateObject {
                        subject,
                        mutation: v2::ObjectMutation::BecomeChosen(
                            v2::CharacteristicKind::CreatureType,
                        ) | v2::ObjectMutation::GainThatAbility,
                        ..
                    } if subject == target_subject
                        || matches!(
                            subject,
                            v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget)
                        )
                )
            })
            && modes.iter().all(|mode| {
                !mode.body.is_empty()
                    && mode.body.iter().all(|eff| {
                        matches!(
                            eff,
                            v2::Effect::MutateObject {
                                subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                                ..
                            }
                        )
                    })
            })
        {
            let rewritten_modes: Vec<v2::ModalMode> = modes
                .iter()
                .map(|mode| v2::ModalMode {
                    body: mode
                        .body
                        .iter()
                        .map(|eff| match eff {
                            v2::Effect::MutateObject { mutation, .. } => v2::Effect::MutateObject {
                                subject: target_subject.clone(),
                                mutation: mutation.clone(),
                                duration: duration.clone(),
                            },
                            other => other.clone(),
                        })
                        .collect(),
                })
                .collect();
            out.push(v2::Effect::PromptChoice {
                chooser: *chooser,
                kind: v2::ChoiceKind::Modal {
                    count: v2::ChoiceCount::Exact(1),
                    modes: rewritten_modes,
                },
            });
            i += 2;
            continue;
        }

        out.push(current);
        i += 1;
    }
    out
}

fn normalize_single_effect_v2(
    eff: &v2::Effect,
    in_scoped_duration: bool,
    self_graveyard_antecedent: bool,
) -> v2::Effect {
    if let Some(rewritten) =
        try_rewrite_temp_zone_cast_permission(eff, in_scoped_duration, self_graveyard_antecedent)
    {
        return rewritten;
    }
    match eff {
        v2::Effect::ScopedDuration { duration, body } => {
            if let [
                v2::Effect::PromptChoice {
                    chooser,
                    kind: v2::ChoiceKind::ChooseBranch(branches),
                },
            ] = body.as_slice()
                && !branches.is_empty()
                && branches.iter().all(|b| !b.is_empty())
            {
                return v2::Effect::PromptChoice {
                    chooser: *chooser,
                    kind: v2::ChoiceKind::ChooseBranch(
                        branches
                            .iter()
                            .map(|b| {
                                vec![v2::Effect::ScopedDuration {
                                    duration: duration.clone(),
                                    body: normalize_effects_v2(b, true, self_graveyard_antecedent),
                                }]
                            })
                            .collect(),
                    ),
                };
            }
            if let [
                v2::Effect::PromptChoice {
                    chooser,
                    kind: v2::ChoiceKind::VillainousChoice { options },
                },
            ] = body.as_slice()
                && !options.is_empty()
                && options.iter().all(|b| !b.is_empty())
            {
                return v2::Effect::PromptChoice {
                    chooser: *chooser,
                    kind: v2::ChoiceKind::VillainousChoice {
                        options: options
                            .iter()
                            .map(|b| {
                                vec![v2::Effect::ScopedDuration {
                                    duration: duration.clone(),
                                    body: normalize_effects_v2(b, true, self_graveyard_antecedent),
                                }]
                            })
                            .collect(),
                    },
                };
            }
            if *duration == v2::Duration::UntilEndOfCombat
                && !body.is_empty()
                && body.iter().all(|e| {
                    matches!(
                        e,
                        v2::Effect::DealDamage { .. } | v2::Effect::AdjustLife { .. }
                    )
                })
            {
                return v2::Effect::DelayedTrigger {
                    trigger: v2::DelayedTriggerKind::Step {
                        step: spellwake_oracle_compiler::ast::TurnStepAst::EndOfCombat,
                        owner: v2::StepOwner::Next,
                    },
                    body: normalize_effects_v2(body, false, false),
                };
            }
            v2::Effect::ScopedDuration {
                duration: duration.clone(),
                body: normalize_effects_v2(body, true, self_graveyard_antecedent),
            }
        }
        v2::Effect::PromptChoice { chooser, kind } => {
            let new_kind = match kind {
                v2::ChoiceKind::Modal { count, modes } => v2::ChoiceKind::Modal {
                    count: *count,
                    modes: modes
                        .iter()
                        .map(|m| v2::ModalMode {
                            body: normalize_effects_v2(
                                &m.body,
                                in_scoped_duration,
                                self_graveyard_antecedent,
                            ),
                        })
                        .collect(),
                },
                v2::ChoiceKind::Spree { modes } => v2::ChoiceKind::Spree {
                    modes: modes
                        .iter()
                        .map(|m| v2::SpreeMode {
                            cost: m.cost.clone(),
                            body: normalize_effects_v2(
                                &m.body,
                                in_scoped_duration,
                                self_graveyard_antecedent,
                            ),
                        })
                        .collect(),
                },
                v2::ChoiceKind::VillainousChoice { options } => v2::ChoiceKind::VillainousChoice {
                    options: options
                        .iter()
                        .map(|opt| {
                            normalize_effects_v2(opt, in_scoped_duration, self_graveyard_antecedent)
                        })
                        .collect(),
                },
                v2::ChoiceKind::ChooseBranch(branches) => v2::ChoiceKind::ChooseBranch(
                    branches
                        .iter()
                        .map(|b| {
                            normalize_effects_v2(b, in_scoped_duration, self_graveyard_antecedent)
                        })
                        .collect(),
                ),
                other => other.clone(),
            };
            v2::Effect::PromptChoice {
                chooser: *chooser,
                kind: new_kind,
            }
        }
        v2::Effect::Optional { actor, body } => v2::Effect::Optional {
            actor: *actor,
            body: normalize_effects_v2(body, in_scoped_duration, self_graveyard_antecedent),
        },
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } => v2::Effect::BranchCondition {
            condition: condition.clone(),
            then_body: normalize_effects_v2(
                then_body,
                in_scoped_duration,
                self_graveyard_antecedent,
            ),
            else_body: normalize_effects_v2(
                else_body,
                in_scoped_duration,
                self_graveyard_antecedent,
            ),
        },
        v2::Effect::IfPrevious { succeeded, body } => v2::Effect::IfPrevious {
            succeeded: *succeeded,
            body: normalize_effects_v2(body, in_scoped_duration, self_graveyard_antecedent),
        },
        v2::Effect::ReflexiveTrigger(body) => {
            v2::Effect::ReflexiveTrigger(normalize_effects_v2(body, false, false))
        }
        v2::Effect::ReplacePrevious(body) => v2::Effect::ReplacePrevious(normalize_effects_v2(
            body,
            in_scoped_duration,
            self_graveyard_antecedent,
        )),
        v2::Effect::Unless {
            body,
            payer,
            cost,
            condition,
        } => v2::Effect::Unless {
            body: normalize_effects_v2(body, in_scoped_duration, self_graveyard_antecedent),
            payer: *payer,
            cost: cost.clone(),
            condition: condition.clone(),
        },
        v2::Effect::UnlessEffect { body, unless } => v2::Effect::UnlessEffect {
            body: normalize_effects_v2(body, in_scoped_duration, self_graveyard_antecedent),
            unless: normalize_effects_v2(unless, in_scoped_duration, self_graveyard_antecedent),
        },
        v2::Effect::ForEach { over, body } => v2::Effect::ForEach {
            over: over.clone(),
            body: normalize_effects_v2(body, in_scoped_duration, self_graveyard_antecedent),
        },
        v2::Effect::BindVariable { var, expr, body } => v2::Effect::BindVariable {
            var: *var,
            expr: expr.clone(),
            body: normalize_effects_v2(body, in_scoped_duration, self_graveyard_antecedent),
        },
        v2::Effect::DelayedTrigger { trigger, body } => v2::Effect::DelayedTrigger {
            trigger: trigger.clone(),
            body: normalize_effects_v2(body, false, false),
        },
        v2::Effect::StartingWith { player, body } => v2::Effect::StartingWith {
            player: *player,
            body: normalize_effects_v2(body, in_scoped_duration, self_graveyard_antecedent),
        },
        other => other.clone(),
    }
}

fn normalize_static_ability_v2(st: &v2::StaticAbility) -> v2::StaticAbility {
    match st {
        v2::StaticAbility::Compound(items) => {
            v2::StaticAbility::Compound(items.iter().map(normalize_static_ability_v2).collect())
        }
        v2::StaticAbility::Conditional { condition, inner } => v2::StaticAbility::Conditional {
            condition: condition.clone(),
            inner: Box::new(normalize_static_ability_v2(inner)),
        },
        v2::StaticAbility::GrantAbility {
            subject,
            ability: face,
            condition: outer_cond,
        } if matches!(
            subject,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::EquippedCreature
                    | v2::AnaphoraRef::EnchantedCreature
                    | v2::AnaphoraRef::EnchantedPermanent
            )
        ) && face.is_ok()
            && face.keywords.is_empty()
            && face.abilities.is_empty()
            && face.spell_effects.is_empty()
            && face.replacements.is_empty()
            && face.statics.len() == 1 =>
        {
            let extracted = match &face.statics[0] {
                v2::StaticAbility::GrantKeywords {
                    subject: v2::SubjectRef::SelfObject,
                    keywords,
                    condition: Some(inner_cond),
                } => Some((keywords, inner_cond)),
                v2::StaticAbility::Conditional {
                    condition: inner_cond,
                    inner,
                } => match inner.as_ref() {
                    v2::StaticAbility::GrantKeywords {
                        subject: v2::SubjectRef::SelfObject,
                        keywords,
                        condition: None,
                    } => Some((keywords, inner_cond)),
                    _ => None,
                },
                _ => None,
            };
            if let Some((
                keywords,
                v2::ConditionExpr::SubjectState {
                    subject: inner_subj,
                    state: state @ (v2::ObjectStateKind::Untapped | v2::ObjectStateKind::Tapped),
                },
            )) = extracted
                && matches!(
                    inner_subj.as_ref(),
                    v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
                )
            {
                let rebound = v2::ConditionExpr::SubjectState {
                    subject: Box::new(subject.clone()),
                    state: *state,
                };
                let merged_cond = match outer_cond {
                    Some(outer) => {
                        v2::ConditionExpr::And(Box::new(outer.clone()), Box::new(rebound))
                    }
                    None => rebound,
                };
                return v2::StaticAbility::GrantKeywords {
                    subject: subject.clone(),
                    keywords: keywords.clone(),
                    condition: Some(merged_cond),
                };
            }
            st.clone()
        }
        other => other.clone(),
    }
}

fn promote_modal_reflexive_triggers_in_program(program: &mut Program) {
    if let ProgramKind::Spell(spell) = &mut program.kind {
        promote_modal_reflexive_triggers_in_body(&mut spell.body);
        if let Some(modes) = &mut spell.modes {
            if let Some(p) = &mut modes.prefix {
                promote_modal_reflexive_triggers_in_body(p);
            }
            if let Some(s) = &mut modes.suffix {
                promote_modal_reflexive_triggers_in_body(s);
            }
            for m in &mut modes.additional {
                promote_modal_reflexive_triggers_in_body(m);
            }
        }
    }
    for ab in &mut program.activated {
        promote_modal_reflexive_triggers_in_body(&mut ab.body);
    }
    for modes in program.activation_tables.modes.values_mut() {
        if let Some(p) = &mut modes.prefix {
            promote_modal_reflexive_triggers_in_body(p);
        }
        if let Some(s) = &mut modes.suffix {
            promote_modal_reflexive_triggers_in_body(s);
        }
        for m in &mut modes.additional {
            promote_modal_reflexive_triggers_in_body(m);
        }
    }
    for tr in &mut program.triggered {
        promote_modal_reflexive_triggers_in_body(&mut tr.body);
    }
}

fn promote_modal_reflexive_triggers_in_body(body: &mut ExecutableBody) {
    if let Some(modes) = body.triggered_modes_mut() {
        if let Some(prefix) = &mut modes.prefix {
            promote_modal_reflexive_triggers_in_body(prefix);
        }
        if let Some(suffix) = &mut modes.suffix {
            promote_modal_reflexive_triggers_in_body(suffix);
        }
        for opt in &mut modes.options {
            promote_modal_reflexive_triggers_in_body(opt);
        }
    }
    for ins in &mut body.instructions {
        match ins {
            Instruction::EmitReflexiveTrigger { body: ref_body } => {
                promote_modal_reflexive_triggers_in_body(ref_body);
                try_promote_modal_reflexive_body(ref_body);
            }
            Instruction::PromptChoice(spec) => {
                for branch in &mut spec.option_branches {
                    promote_modal_reflexive_triggers_in_body(branch);
                }
            }
            Instruction::ForEach { body: sub, .. }
            | Instruction::ForEachPlayerQuery { body: sub, .. }
            | Instruction::ScheduleDelayedStepTrigger { body: sub, .. }
            | Instruction::ScheduleDelayedEventTrigger { body: sub, .. }
            | Instruction::FixedTargetClause(sub) => {
                promote_modal_reflexive_triggers_in_body(sub);
            }
            Instruction::RepeatLoop(spec) => {
                promote_modal_reflexive_triggers_in_body(&mut spec.body);
            }
            _ => {}
        }
    }
}

fn try_promote_modal_reflexive_body(ref_body: &mut ExecutableBody) {
    let has_graveyard_or_exile_bounds = ref_body.permanent_target_bounds().is_some()
        && matches!(
            *ref_body.target,
            BodyTarget::Object {
                zone: TargetZone::OwnGraveyard
                    | TargetZone::AnyGraveyard { .. }
                    | TargetZone::Exile { .. },
                ..
            }
        );
    let has_incompatible_bounds = ref_body.permanent_target_bounds.is_some()
        || ref_body.ordered_any_target_bounds().is_some()
        || has_graveyard_or_exile_bounds
        || ref_body
            .permanent_target_bounds()
            .is_some_and(|b| !(b == (0, 1) && ref_body.is_up_to_one_target()));
    if ref_body.triggered_modes().is_some()
        || has_incompatible_bounds
        || ref_body.has_x_target_count()
        || ref_body.has_up_to_x_target_count()
        || ref_body.instructions.len() != 1
    {
        return;
    }
    let can_promote = matches!(
        &ref_body.instructions[0],
        Instruction::PromptChoice(spec)
            if spec.category == ChoiceCategory::Modal
                && spec.chooser == PlayerSelector::Resolving(ResolvingPlayer::Controller)
                && matches!(
                    spec.domain,
                    PromptDomain::Options {
                        min,
                        max,
                        allow_repeat,
                        ref dynamic_count,
                        ..
                    } if (min >= 1 || dynamic_count.is_some())
                        && max >= min
                        && spec.option_branches.len() >= 2
                        && (allow_repeat || usize::from(max) <= spec.option_branches.len())
                )
                && spec.option_branches.iter().all(|b| {
                    !b.instructions.is_empty()
                        && b.triggered_modes().is_none()
                        && (*ref_body.target == BodyTarget::None || *b.target == BodyTarget::None)
                })
                && (*ref_body.target == BodyTarget::None
                    || spec
                        .option_branches
                        .iter()
                        .any(|b| b.instructions.iter().any(Instruction::uses_mode_target)))
    );
    if !can_promote {
        return;
    }
    let inherited_target = ref_body.target.clone();
    let up_to_one = ref_body.is_up_to_one_target();
    let Instruction::PromptChoice(spec_box) = ref_body.instructions.remove(0) else {
        return;
    };
    let spec = *spec_box;
    let PromptDomain::Options {
        min,
        max,
        allow_repeat,
        dynamic_count,
        ..
    } = spec.domain
    else {
        return;
    };
    let dynamic_max = match dynamic_count.as_deref() {
        Some(spellwake_engine::program::DynamicModalCount::UpToExpr(expr)) => {
            Some(Box::new(expr.clone()))
        }
        _ => None,
    };
    let mut options = Vec::with_capacity(spec.option_branches.len());
    for mut opt in spec.option_branches {
        if *inherited_target != BodyTarget::None
            && opt.instructions.iter().any(Instruction::uses_mode_target)
        {
            opt.target = inherited_target.clone();
            if up_to_one {
                opt = opt.with_up_to_one_target();
            }
        }
        options.push(opt);
    }
    *ref_body = ExecutableBody::with_triggered_modes(TriggeredModes {
        minimum: min,
        maximum: max,
        distinct_targets: false,
        allow_repeat,
        uniqueness: ModalUniqueness::None,
        prefix: None,
        suffix: None,
        options,
        up_to_x: false,
        random: false,
        dynamic_max,
        optional: false,
        conditional_maximum: None,
    });
}

fn clear_ctx_body_state(ctx: &mut LowerCtx<'_>) {
    ctx.in_trigger = false;
    ctx.has_object_target = false;
    ctx.last_player_target = None;
    ctx.in_loop_player = false;
    ctx.in_loop_object = None;
    ctx.bound_x_slot = None;
    ctx.last_moved_binding = None;
    ctx.last_unchosen_binding = None;
    ctx.last_succeeded_binding = None;
    ctx.self_antecedent = false;
    ctx.attached_host_antecedent = false;
    ctx.trigger_host_is_attached = false;
    ctx.delayed_tag_key = None;
    ctx.is_spell_body = false;
    ctx.last_damage_was_self = false;
    ctx.last_zone_put = None;
    ctx.inside_control_flow_depth = 0;
}

fn extract_spell_delayed_step(
    trigger: &v2::TriggerSpec,
) -> Option<(
    spellwake_oracle_compiler::ast::TurnStepAst,
    bool,
    bool,
    bool,
)> {
    if !trigger.has_no_conditions() {
        return None;
    }
    let [v2::TriggerEvent::StepBegins { step, owner }] = trigger.events.as_slice() else {
        return None;
    };
    match owner {
        v2::StepOwner::YourNext => Some((*step, true, false, false)),
        v2::StepOwner::NextThisTurn => Some((*step, false, false, true)),
        v2::StepOwner::NextTurn => Some((*step, false, true, false)),
        v2::StepOwner::Next
        | v2::StepOwner::The
        | v2::StepOwner::ThatTurn
        | v2::StepOwner::ThatCombat => Some((*step, false, false, false)),
        _ => None,
    }
}

fn is_spell_delayed_event(ev: &v2::TriggerEvent) -> bool {
    match ev {
        v2::TriggerEvent::Blocks { .. }
        | v2::TriggerEvent::BecomesBlocked { .. }
        | v2::TriggerEvent::Attacks { .. } => true,
        v2::TriggerEvent::DealsDamage { source, .. } => {
            !matches!(source, Some(v2::SubjectRef::SelfObject))
        }
        v2::TriggerEvent::SpellCast { caster, spell, .. } => {
            *caster != v2::PlayerRef::You || spell.is_some()
        }
        v2::TriggerEvent::ZoneChange {
            to: Some(v2::ZoneKind::Battlefield),
            subject,
            ..
        } => !matches!(subject, v2::SubjectRef::SelfObject),
        v2::TriggerEvent::Dies { subject } => {
            let is_haunted_creature = matches!(
                subject,
                v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)
                    if matches!(
                        f.predicates.as_slice(),
                        [v2::FilterPredicate::AttachedTo(target)]
                            if matches!(target.as_ref(), v2::SubjectRef::SelfObject)
                    )
            );
            !matches!(subject, v2::SubjectRef::SelfObject) && !is_haunted_creature
        }
        v2::TriggerEvent::ForcedDiscard { subject, .. } => {
            !matches!(subject, v2::SubjectRef::SelfObject)
        }
        v2::TriggerEvent::StepBegins {
            step: spellwake_oracle_compiler::ast::TurnStepAst::BeginningOfCombat,
            owner: v2::StepOwner::Each,
        } => true,
        v2::TriggerEvent::SubjectState {
            event: v2::SubjectTriggerKind::AttacksAndNotBlocked,
            ..
        } => true,
        _ => false,
    }
}

fn body_moves_self_from_hand(body: &[v2::Effect]) -> bool {
    body.iter().any(|eff| match eff {
        v2::Effect::ZoneOp { subject, from, .. } => {
            matches!(subject, v2::SubjectRef::SelfObject)
                && from.iter().any(|z| z.zone == v2::ZoneKind::Hand)
        }
        v2::Effect::ExchangeFromHandWithPermanentOrSpell { .. } => true,
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. } => body_moves_self_from_hand(body),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => body_moves_self_from_hand(then_body) || body_moves_self_from_hand(else_body),
        _ => false,
    })
}

fn body_moves_self_from_command_zone(body: &[v2::Effect]) -> bool {
    body.iter().any(|eff| match eff {
        v2::Effect::ZoneOp { subject, from, .. } => {
            matches!(subject, v2::SubjectRef::SelfObject)
                && from.iter().any(|z| z.zone == v2::ZoneKind::CommandZone)
        }
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. } => body_moves_self_from_command_zone(body),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            body_moves_self_from_command_zone(then_body)
                || body_moves_self_from_command_zone(else_body)
        }
        _ => false,
    })
}

fn body_moves_self_from_exile(body: &[v2::Effect]) -> bool {
    body.iter().any(|eff| match eff {
        v2::Effect::ZoneOp { subject, from, .. } => {
            matches!(subject, v2::SubjectRef::SelfObject)
                && from.iter().any(|z| z.zone == v2::ZoneKind::Exile)
        }
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. } => body_moves_self_from_exile(body),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => body_moves_self_from_exile(then_body) || body_moves_self_from_exile(else_body),
        _ => false,
    })
}

fn body_moves_self_from_graveyard(body: &[v2::Effect]) -> bool {
    body.iter().any(|eff| match eff {
        v2::Effect::ZoneOp { subject, from, .. } => {
            matches!(subject, v2::SubjectRef::SelfObject)
                && from.iter().any(|z| z.zone == v2::ZoneKind::Graveyard)
        }
        v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::GrantPlayPermission { subject, .. },
            ..
        } => matches!(subject.as_ref(), v2::SubjectRef::SelfObject),
        v2::Effect::ApplyContinuous { effect, .. } => matches!(
            effect.as_ref(),
            v2::StaticAbility::ZoneCastPermission {
                subject: Some(v2::SubjectRef::SelfObject),
                zone: Some(z),
                ..
            } if z.zone == v2::ZoneKind::Graveyard
        ),
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::DelayedTrigger { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. } => body_moves_self_from_graveyard(body),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => body_moves_self_from_graveyard(then_body) || body_moves_self_from_graveyard(else_body),
        _ => false,
    })
}

fn body_grants_self_graveyard_cast(body: &[v2::Effect]) -> bool {
    body.iter().any(|eff| match eff {
        v2::Effect::ApplyContinuous { effect, .. } => matches!(
            effect.as_ref(),
            v2::StaticAbility::ZoneCastPermission {
                subject: Some(v2::SubjectRef::SelfObject),
                zone: Some(z),
                ..
            } if z.zone == v2::ZoneKind::Graveyard
        ),
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. } => body_grants_self_graveyard_cast(body),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            body_grants_self_graveyard_cast(then_body) || body_grants_self_graveyard_cast(else_body)
        }
        _ => false,
    })
}

fn is_spell_delayed_event_trigger(trigger: &v2::TriggerSpec) -> bool {
    trigger.has_no_conditions()
        && !trigger.events.is_empty()
        && trigger.events.iter().all(is_spell_delayed_event)
}

fn is_spell_delayed_trigger_ability(ab: &v2::Ability) -> bool {
    matches!(
        ab,
        v2::Ability::Triggered { trigger, body }
            if !body_moves_self_from_graveyard(body)
                && (extract_spell_delayed_step(trigger).is_some()
                    || is_spell_delayed_event_trigger(trigger))
    )
}

#[inline(never)]
fn lower_delay_exile_spell_body(
    target_filter: &v2::ObjectFilter,
    counter_kind: &v2::CounterKind,
    count_expr: &v2::ValueExpr,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ExecutableBody> {
    let engine_counter = super::atoms::lower_counter_kind(counter_kind)?;
    let engine_count = super::value::lower_value_expr(count_expr, ctx)?;
    let mut spell_filter = spellwake_engine::program::SpellFilter::any();
    spell_filter.object = super::filter::lower_object_filter(target_filter, ctx)?;
    Ok(ExecutableBody::new(
        BodyTarget::Spell {
            filter: spell_filter,
            include_abilities: false,
        },
        vec![Instruction::StackOp(Box::new(
            spellwake_engine::toolbox::StackOpSpec::delay_exile_spell(engine_counter, engine_count),
        ))],
    ))
}

/// Structural matcher for a spell that exiles a target spell with N counters of kind K and
/// attaches a recurring upkeep delayed trigger on that spell's controller's upkeeps to remove
/// one K counter and, when none remain, put the card onto the stack as a copy of the original
/// spell (e.g. Ertai's Meddling).
fn try_extract_delay_exile_spell<'a>(
    spell_effects: &'a [v2::Effect],
    abilities: &'a [v2::Ability],
) -> Option<(
    usize,
    &'a v2::ObjectFilter,
    &'a v2::CounterKind,
    &'a v2::ValueExpr,
)> {
    let [
        v2::Effect::ZoneOp {
            actor: v2::PlayerRef::ThatSpellController,
            op:
                v2::ZoneOpKind::Exile {
                    face_down: false,
                    counters: Some((counter_kind, count_expr)),
                },
            subject:
                v2::SubjectRef::TargetObject {
                    filter: target_filter,
                    count: v2::TargetCount::Exact(1),
                    another: false,
                },
            from,
            to: None,
            except: None,
            count: None,
            ..
        },
    ] = spell_effects
    else {
        return None;
    };
    if !from.is_empty() || !target_filter.any_spell {
        return None;
    }
    let ab_idx = abilities.iter().position(|ab| {
        let v2::Ability::Triggered { trigger, body } = ab else {
            return false;
        };
        let [
            v2::TriggerEvent::StepBegins {
                step: spellwake_oracle_compiler::ast::TurnStepAst::Upkeep,
                owner: v2::StepOwner::ThatPlayer,
            },
        ] = trigger.events.as_slice()
        else {
            return false;
        };
        let Some(v2::ConditionExpr::SubjectMatches {
            subject: if_subject,
            filter: if_flt,
        }) = &trigger.intervening_if
        else {
            return false;
        };
        if !matches!(
            if_subject.as_ref(),
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatCard)
        ) || !matches!(
            if_flt.predicates.as_slice(),
            [v2::FilterPredicate::AffectedByPriorAction(
                v2::PriorActionKind::ExiledThisWay
            )]
        ) {
            return false;
        }
        let [
            v2::Effect::MutateObject {
                subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCard),
                mutation:
                    v2::ObjectMutation::RemoveCounters {
                        kind: rm_kind,
                        count: Some(v2::ValueExpr::Const(1)),
                        all: false,
                    },
                duration: v2::Duration::Instant,
            },
            v2::Effect::BranchCondition {
                condition:
                    v2::ConditionExpr::Compare {
                        lhs,
                        op: spellwake_oracle_compiler::ast::CompareOp::Eq,
                        rhs,
                    },
                then_body,
                else_body,
            },
        ] = body.as_slice()
        else {
            return false;
        };
        let v2::ValueExpr::CounterCount {
            subject: cmp_subj,
            kind: cmp_kind,
        } = lhs.as_ref()
        else {
            return false;
        };
        matches!(
            cmp_subj.as_ref(),
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::It)
        ) && rm_kind == counter_kind
            && cmp_kind == counter_kind
            && matches!(rhs.as_ref(), v2::ValueExpr::Const(0))
            && else_body.is_empty()
            && matches!(
                then_body.as_slice(),
                [
                    v2::Effect::ZoneOp {
                        actor: v2::PlayerRef::ThatPlayer,
                        op: v2::ZoneOpKind::Move,
                        subject: v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCard
                        ),
                        to: Some(v2::ZoneDest {
                            zone: v2::ZoneKind::Stack,
                            ..
                        }),
                        ..
                    },
                    v2::Effect::MutateObject {
                        subject: v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCard
                        ),
                        mutation: v2::ObjectMutation::BecomeCopyOfOriginalSpellOnStack,
                        duration: v2::Duration::Instant,
                    },
                ]
            )
    })?;
    Some((ab_idx, target_filter, counter_kind, count_expr))
}

fn is_spell_cast_trigger_keyword(kw: &v2::KeywordSpec) -> bool {
    matches!(
        kw.kind,
        v2::KeywordKind::Cascade
            | v2::KeywordKind::Storm
            | v2::KeywordKind::Gravestorm
            | v2::KeywordKind::Replicate
            | v2::KeywordKind::Demonstrate
    )
}

fn is_spell_self_cast_trigger_ability(ab: &v2::Ability) -> bool {
    matches!(
        ab,
        v2::Ability::Triggered { trigger, .. }
            if !trigger.events.is_empty()
                && trigger.events.iter().all(|ev| matches!(
                    ev,
                    v2::TriggerEvent::SpellCast {
                        caster: v2::PlayerRef::You,
                        spell: None,
                        ..
                    }
                ))
    )
}

fn cond_requires_self_in_graveyard(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::InZone { subject, zone } => {
            matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                && zone.zone == v2::ZoneKind::Graveyard
        }
        v2::ConditionExpr::And(a, b) => {
            cond_requires_self_in_graveyard(a) || cond_requires_self_in_graveyard(b)
        }
        _ => false,
    }
}

fn append_spell_delayed_instructions(
    program: &mut Program,
    instrs: Vec<Instruction>,
) -> LowerResult<()> {
    if instrs.is_empty() {
        return Ok(());
    }
    let ProgramKind::Spell(spell) = &mut program.kind else {
        return Err(LoweringError::Unsupported("v2:spell:delayed-not-spell"));
    };
    if let Some(modes) = &mut spell.modes {
        if let Some(suffix) = &mut modes.suffix {
            suffix.instructions.extend(instrs.clone());
        } else {
            modes.suffix = Some(Box::new(ExecutableBody::new(
                BodyTarget::None,
                instrs.clone(),
            )));
        }
    } else {
        spell.body.instructions.extend(instrs.clone());
    }
    if let Some(spellwake_engine::program::ConditionalCastCost::Overload { each, .. }) =
        &mut program.conditional_cost
    {
        each.instructions.extend(instrs);
    }
    Ok(())
}

fn effect_has_player_choice(eff: &v2::Effect) -> bool {
    match eff {
        v2::Effect::PromptChoice {
            kind:
                v2::ChoiceKind::ChooseObject(v2::SubjectRef::Player(_))
                | v2::ChoiceKind::ChoosePlayerAtRandom(_),
            ..
        } => true,
        v2::Effect::Optional { body, .. } => body.iter().any(effect_has_player_choice),
        _ => false,
    }
}

/// A lowering step can allocate several definitions, including definitions of
/// different kinds. Bind the actual emitted IDs before starting the next step.
#[derive(Default)]
struct OracleStep<'a> {
    text: Option<&'a String>,
    counts: [usize; 4],
}

impl<'a> OracleStep<'a> {
    fn advance(&mut self, program: &mut Program, next: Option<&'a String>) {
        use spellwake_engine::characteristics::PrintedAbilityKind as Id;
        use std::sync::Arc;
        let counts = [
            program.mana.len(),
            program.activated.len(),
            program.triggered.len(),
            usize::from(program.continuous.is_some())
                + program.additional_battlefield_abilities.len(),
        ];
        if let Some(text) = self.text
            && self.counts != counts
        {
            let [mana, act, trig, stat] = self.counts;
            let ids = program
                .mana
                .iter()
                .skip(mana)
                .map(|a| Id::Mana(a.id))
                .chain(
                    program
                        .activated
                        .iter()
                        .skip(act)
                        .map(|a| Id::Activated(a.id)),
                )
                .chain(
                    program
                        .triggered
                        .iter()
                        .skip(trig)
                        .map(|a| Id::Triggered(a.id)),
                )
                .chain(
                    program
                        .continuous
                        .as_deref()
                        .into_iter()
                        .chain(&program.additional_battlefield_abilities)
                        .skip(stat)
                        .map(|a| Id::Continuous(a.id())),
                );
            let wording: Arc<str> = text.as_str().into();
            let texts = Arc::make_mut(&mut program.activation_tables.oracle_text);
            for id in ids {
                texts.insert(id, wording.clone());
            }
        }
        self.counts = counts;
        self.text = next;
    }
}

fn lower_face_v2_inner(
    card: &InventoryCard,
    face: &CatalogFace,
    compiled: &CompiledFaceV2,
    opts: &FaceMetaOptions,
    vocab: &CreatureTypeVocabulary,
    layout_flags: FaceLayoutFlags,
) -> LowerResult<Program> {
    if !compiled.is_ok() {
        return Err(LoweringError::ParseIncomplete);
    }

    let mut program = build_base_program(card, face, opts, vocab)?;
    let mut ctx = LowerCtx::new(vocab, &card.name, &face.name);
    ctx.allow_tabletop_honor_system = !card.required_by_base_formats;
    ctx.card_preceding_subtype_list = compiled.statics.iter().find_map(|st| {
        if let v2::StaticAbility::ContinuousModifyPT {
            subject: v2::SubjectRef::Group(filter) | v2::SubjectRef::Each(filter),
            ..
        } = st
            && filter.subtypes.len() >= 2
        {
            let ids: Vec<_> = filter
                .subtypes
                .iter()
                .filter_map(|s| vocab.resolve_label(s))
                .collect();
            if ids.len() >= 2 {
                return Some(ids);
            }
        }
        None
    });
    ctx.source_has_player_choice = compiled.abilities.iter().any(|ab| {
        matches!(
            ab,
            v2::Ability::Triggered { body, .. } if body.iter().any(effect_has_player_choice)
        )
    }) || compiled.replacements.iter().any(|rep| {
        matches!(
            rep,
            v2::Replacement::AsEnters(effs) if effs.iter().any(effect_has_player_choice)
        )
    });
    if let Some(tl) = face.type_line.as_deref()
        && let Ok(parsed_tl) = parse_type_line(tl, vocab)
    {
        ctx.source_is_aura = parsed_tl.is_aura;
        ctx.source_is_multi_host_aura = parsed_tl.is_aura
            && compiled.keywords.iter().any(|k| {
                k.kind == v2::KeywordKind::Enchant
                    && matches!(k.param, Some(v2::KeywordParam::EnchantMultiple { .. }))
            });
        ctx.source_is_equipment = parsed_tl.is_equipment;
    }
    ctx.meld_partner_name = layout_flags
        .meld_partner_name
        .clone()
        .or_else(|| infer_meld_partner_from_face(compiled));
    ctx.has_only_single_ability = compiled.abilities.len() == 1
        && compiled.keywords.is_empty()
        && compiled.statics.is_empty()
        && compiled.replacements.is_empty();
    ctx.link_exiles_to_source = face_reads_exiled_with_self(compiled);
    ctx.chooses_entry_card_type = compiled
        .replacements
        .iter()
        .any(replacement_chooses_card_type);
    ctx.has_entry_chosen_permanent = compiled.replacements.iter().any(|rep| {
        matches!(
            rep,
            v2::Replacement::AsEnters(effects)
                if effects.iter().any(|eff| matches!(
                    eff,
                    v2::Effect::PromptChoice {
                        kind: v2::ChoiceKind::ChooseObject(_),
                        ..
                    }
                ))
        )
    });
    let is_spell = matches!(program.kind, ProgramKind::Spell(_));
    populate_kicker_costs(
        &compiled.keywords,
        &compiled.statics,
        is_spell,
        &program,
        &mut ctx,
    );
    ctx.card_alternative_mana_cost = compiled.statics.iter().find_map(|st| match st {
        v2::StaticAbility::AlternativeCost(costs)
        | v2::StaticAbility::ZoneCastPermission {
            filter: None,
            zone: None,
            mode: v2::CastPermissionMode::AlternativeCost(costs),
            ..
        } => match costs.as_slice() {
            [v2::Cost::Mana(mc)] => Some(mc.clone()),
            _ => None,
        },
        v2::StaticAbility::Conditional { inner, .. } => match inner.as_ref() {
            v2::StaticAbility::AlternativeCost(costs) => match costs.as_slice() {
                [v2::Cost::Mana(mc)] => Some(mc.clone()),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    });
    populate_entry_choice_labels(&compiled.replacements, &mut ctx);
    for st in &compiled.statics {
        if let v2::StaticAbility::EntersSecretChoiceMatch {
            options,
            fallback_mode,
        } = st
        {
            for opt in options {
                if !ctx
                    .entry_choice_labels
                    .iter()
                    .any(|e| e.eq_ignore_ascii_case(opt))
                {
                    ctx.entry_choice_labels.push(opt.clone());
                }
            }
            if !ctx
                .entry_choice_labels
                .iter()
                .any(|e| e.eq_ignore_ascii_case(fallback_mode))
            {
                ctx.entry_choice_labels.push(fallback_mode.clone());
            }
        }
    }

    // Wire Siege defeated trigger (exile defeated Siege, then cast transformed).
    if program.has_type(CardType::Battle)
        && program
            .permanent()
            .is_some_and(|p| p.entry_tap == Some(EntryTap::SiegeProtector))
    {
        program.triggered.push(TriggeredAbility {
            id: ctx.alloc_triggered_id(),
            grouping: TriggerGrouping::EachOccurrence,
            condition: TriggerSpec::counters_changed(
                ObjectFilter::self_object(),
                CounterTriggerKind::LastDefenseRemoved,
            ),
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![
                    Instruction::MutateObject(Box::new(MutateObjectSpec::exile_defeated_siege())),
                    Instruction::StackOp(Box::new(StackOpSpec::cast_defeated_siege())),
                ],
            ),
        });
    }

    // 1. Lower spell effects for Instant/Sorcery faces (or reject spell effects on permanents).
    let mut consumed_delay_exile_ability: Option<usize> = None;
    let mut spell_exec_effects: Vec<v2::Effect> = Vec::new();
    let mut spell_x_mana_allowed: BTreeSet<spellwake_engine::mana::ManaType> = BTreeSet::new();
    if is_spell {
        let mut spell_restrictions: Vec<v2::ActivationRestriction> = Vec::new();
        let mut spell_x_non_zero = false;
        let mut spell_x_max_bounds: Vec<spellwake_engine::program::ValueExpr> = Vec::new();
        for eff in &compiled.spell_effects {
            if let v2::Effect::Restriction(rs) = eff {
                // Attach trailing activation-only player restrictions (e.g. "Only you may activate
                // this ability." on Martyrdom) onto an immediately preceding granted activated
                // ability rather than treating them as a spell cast restriction (CR 109.5).
                let attached_to_grant = !rs.is_empty()
                    && rs.iter().all(|r| {
                        matches!(r, v2::ActivationRestriction::AllowedPlayer(v2::PlayerRef::You))
                    })
                    && spell_exec_effects.last_mut().is_some_and(|prev| {
                        let face_opt = match prev {
                            v2::Effect::MutateObject {
                                mutation: v2::ObjectMutation::GrantAbility(face),
                                ..
                            } => Some(face.as_mut()),
                            v2::Effect::ScopedDuration { body, .. } => match body.last_mut() {
                                Some(v2::Effect::MutateObject {
                                    mutation: v2::ObjectMutation::GrantAbility(face),
                                    ..
                                }) => Some(face.as_mut()),
                                _ => None,
                            },
                            _ => None,
                        };
                        if let Some(face) = face_opt {
                            let mut attached = false;
                            for ab in &mut face.abilities {
                                if let v2::Ability::Activated { restrictions, .. } = ab {
                                    restrictions.extend(rs.iter().cloned());
                                    attached = true;
                                }
                            }
                            attached
                        } else {
                            false
                        }
                    });
                if !attached_to_grant {
                    spell_restrictions.extend(rs.iter().cloned());
                }
            } else if let v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation: v2::PlayerMutation::ManaRule(v2::ManaRuleKind::SpendOnlyColorOnX(mask)),
                duration: v2::Duration::Instant,
            } = eff
                && !mask.is_empty()
            {
                for color in super::atoms::lower_color_set(*mask) {
                    let mt = match color {
                        spellwake_engine::characteristics::Color::White => {
                            spellwake_engine::mana::ManaType::White
                        }
                        spellwake_engine::characteristics::Color::Blue => {
                            spellwake_engine::mana::ManaType::Blue
                        }
                        spellwake_engine::characteristics::Color::Black => {
                            spellwake_engine::mana::ManaType::Black
                        }
                        spellwake_engine::characteristics::Color::Red => {
                            spellwake_engine::mana::ManaType::Red
                        }
                        spellwake_engine::characteristics::Color::Green => {
                            spellwake_engine::mana::ManaType::Green
                        }
                    };
                    spell_x_mana_allowed.insert(mt);
                }
            } else if matches!(
                eff,
                v2::Effect::MutatePlayer {
                    mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::XCantBeZero),
                    duration: v2::Duration::Instant,
                    ..
                }
            ) {
                spell_x_non_zero = true;
            } else if let v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation: v2::PlayerMutation::XMaxBound(bound_expr),
                duration: v2::Duration::Instant,
            } = eff
            {
                let ve = super::value::lower_value_expr(bound_expr, &mut ctx)?;
                if !ve.is_world_evaluable() {
                    return Err(LoweringError::Unsupported("v2:player-mutation-x-max-bound"));
                }
                spell_x_max_bounds.push(ve);
            } else if matches!(
                eff,
                v2::Effect::MutateObject {
                    subject: v2::SubjectRef::SelfObject,
                    mutation: v2::ObjectMutation::ApplyRule(v2::RuleRestrictionKind::CantBeCopied),
                    ..
                }
            ) {
                program.cannot_be_copied = true;
            } else if let v2::Effect::BranchCondition {
                condition: v2::ConditionExpr::Flag(v2::ConditionFlag::WasKicked),
                then_body,
                else_body,
            } = eff
                && else_body.is_empty()
                && let Some(kws) = {
                    let inner: &[v2::Effect] = match then_body.as_slice() {
                        [v2::Effect::ScopedDuration { body, .. }] => body.as_slice(),
                        other => other,
                    };
                    match inner {
                        [
                            v2::Effect::MutateObject {
                                subject:
                                    v2::SubjectRef::SelfObject
                                    | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                                mutation: v2::ObjectMutation::GrantKeywords(kws),
                                ..
                            },
                        ] => Some(kws.as_slice()),
                        [v2::Effect::ApplyContinuous { effect, .. }] => match effect.as_ref() {
                            v2::StaticAbility::GrantKeywords {
                                subject:
                                    v2::SubjectRef::SelfObject
                                    | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                                keywords,
                                condition: None,
                            } => Some(keywords.as_slice()),
                            _ => None,
                        },
                        _ => None,
                    }
                }
            {
                let mut kw_set = BTreeSet::new();
                for kw in kws {
                    if let Ok(ek) = super::atoms::lower_keyword_ability(kw, &ctx) {
                        kw_set.insert(ek);
                    }
                }
                if !kw_set.is_empty() {
                    let sid = ctx.alloc_static_id();
                    program.additional_battlefield_abilities.push(
                        StaticContinuousAbility::Battlefield {
                            id: sid,
                            selector: spellwake_engine::characteristics::PermanentSelector {
                                controller:
                                    spellwake_engine::characteristics::ControllerSelector::SourceItself,
                                ..Default::default()
                            },
                            parts: spellwake_engine::characteristics::StaticParts(vec![
                                spellwake_engine::characteristics::StaticPart::Abilities(
                                    spellwake_engine::characteristics::AbilityChange::grant_keywords(
                                        kw_set,
                                    ),
                                ),
                            ]),
                        },
                    );
                    program.static_conditions.insert(
                        sid,
                        spellwake_engine::toolbox::ConditionExpr::Compare {
                            left: Box::new(spellwake_engine::program::ValueExpr::EventValue(
                                spellwake_engine::program::EventValueKind::KickerCount(0),
                            )),
                            op: spellwake_engine::program::Comparison::GreaterOrEqual,
                            right: Box::new(spellwake_engine::program::ValueExpr::literal(1)),
                        },
                    );
                }
            } else if let v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } = eff
                && else_body.is_empty()
                && !matches!(
                    condition,
                    v2::ConditionExpr::PriorActionMatched {
                        action: v2::PriorActionKind::CastThisWay,
                        ..
                    }
                )
                && let [
                    v2::Effect::ApplyContinuous {
                        effect,
                        duration: v2::Duration::Instant | v2::Duration::Permanent,
                    },
                ] = then_body.as_slice()
                && let v2::StaticAbility::AlternativeCost(costs) = effect.as_ref()
            {
                crate::v2_lowering::cost::lower_conditional_alternative_cast_costs(
                    condition,
                    costs,
                    &mut program,
                    &mut ctx,
                )?;
            } else if let v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } = eff
                && else_body.is_empty()
                && let [v2::Effect::ApplyContinuous { effect, .. }] = then_body.as_slice()
                && let v2::StaticAbility::CostModifier {
                    subject,
                    self_spell: true,
                    delta,
                    less,
                    scale,
                    min_mana,
                    condition: inner_cond,
                } = effect.as_ref()
            {
                let merged_cond = match inner_cond {
                    Some(ic) => {
                        v2::ConditionExpr::And(Box::new(condition.clone()), Box::new(ic.clone()))
                    }
                    None => condition.clone(),
                };
                let lifted = v2::StaticAbility::CostModifier {
                    subject: subject.clone(),
                    self_spell: true,
                    delta: delta.clone(),
                    less: *less,
                    scale: scale.clone(),
                    min_mana: *min_mana,
                    condition: Some(merged_cond),
                };
                lower_static_into_program(&lifted, &mut program, &mut ctx)?;
            } else if let v2::Effect::ApplyContinuous {
                effect,
                duration: v2::Duration::Instant | v2::Duration::Permanent,
            } = eff
                && matches!(
                    effect.as_ref(),
                    v2::StaticAbility::CostModifier {
                        self_spell: true,
                        ..
                    } | v2::StaticAbility::AdditionalCost {
                        spell_filter: None,
                        ..
                    } | v2::StaticAbility::GlobalFlag(v2::StaticFlagKind::CanBeCommander)
                )
            {
                lower_static_into_program(effect, &mut program, &mut ctx)?;
            } else if let v2::Effect::MutateObject {
                subject: v2::SubjectRef::SelfObject,
                mutation:
                    v2::ObjectMutation::BecomeColors {
                        colors,
                        keep_existing_colors: false,
                    },
                duration: v2::Duration::Permanent,
                ..
            } = eff
            {
                // CR 604.3: Unconditional self-color-setting text on a spell card
                // ("Ghostfire is colorless.") is a characteristic-defining ability
                // functioning in all zones, not a resolution effect.
                let lifted = v2::StaticAbility::SubjectRule {
                    subject: v2::SubjectRef::SelfObject,
                    rule: v2::SubjectStaticRule::SetColors {
                        colors: *colors,
                        keep_existing: false,
                    },
                    condition: None,
                };
                lower_static_into_program(&lifted, &mut program, &mut ctx)?;
            } else if let v2::Effect::ApplyContinuous { effect, duration } = eff
                && let v2::StaticAbility::ZoneCastPermission {
                    player,
                    filter,
                    subject: Some(v2::SubjectRef::SelfObject),
                    zone: Some(zr),
                    mode,
                    condition: inner_cond,
                } = effect.as_ref()
                && zr.zone == v2::ZoneKind::Graveyard
                && matches!(
                    duration,
                    v2::Duration::Instant | v2::Duration::Permanent | v2::Duration::ForAsLongAs(_)
                )
            {
                let merged_cond = match (duration, inner_cond) {
                    (v2::Duration::ForAsLongAs(dur_cond), Some(ic)) => Some(
                        v2::ConditionExpr::And(dur_cond.clone(), Box::new(ic.clone())),
                    ),
                    (v2::Duration::ForAsLongAs(dur_cond), None) => Some((**dur_cond).clone()),
                    (_, ic) => ic.clone(),
                };
                let lifted = v2::StaticAbility::ZoneCastPermission {
                    player: *player,
                    filter: filter.clone(),
                    subject: Some(v2::SubjectRef::SelfObject),
                    zone: Some(*zr),
                    mode: mode.clone(),
                    condition: merged_cond,
                };
                lower_static_into_program(&lifted, &mut program, &mut ctx)?;
            } else if let v2::Effect::ScopedDuration {
                duration: v2::Duration::ForAsLongAs(dur_cond),
                body: scoped_body,
            } = eff
                && let Some(v2::StaticAbility::ZoneCastPermission {
                    player,
                    filter,
                    subject: Some(v2::SubjectRef::SelfObject),
                    zone: Some(zr),
                    mode,
                    condition: inner_cond,
                }) = (match scoped_body.as_slice() {
                    [v2::Effect::ApplyContinuous { effect, .. }] => Some(effect.as_ref()),
                    [
                        v2::Effect::Optional {
                            actor: v2::PlayerRef::You,
                            body: opt_body,
                        },
                    ] => match opt_body.as_slice() {
                        [v2::Effect::ApplyContinuous { effect, .. }] => Some(effect.as_ref()),
                        _ => None,
                    },
                    _ => None,
                })
                && zr.zone == v2::ZoneKind::Graveyard
            {
                let merged_cond = match inner_cond {
                    Some(ic) => v2::ConditionExpr::And(dur_cond.clone(), Box::new(ic.clone())),
                    None => (**dur_cond).clone(),
                };
                let lifted = v2::StaticAbility::ZoneCastPermission {
                    player: *player,
                    filter: filter.clone(),
                    subject: Some(v2::SubjectRef::SelfObject),
                    zone: Some(*zr),
                    mode: mode.clone(),
                    condition: Some(merged_cond),
                };
                lower_static_into_program(&lifted, &mut program, &mut ctx)?;
            } else if let v2::Effect::ScopedDuration {
                duration: v2::Duration::ForAsLongAs(dur_cond),
                body: scoped_body,
            } = eff
                && let [
                    v2::Effect::MutateObject {
                        subject:
                            v2::SubjectRef::SelfObject
                            | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCard),
                        mutation: v2::ObjectMutation::GrantKeywords(kws),
                        ..
                    },
                ] = scoped_body.as_slice()
                && let [
                    v2::KeywordSpec {
                        kind: v2::KeywordKind::Flashback,
                        param: Some(v2::KeywordParam::Cost(costs)),
                    },
                ] = kws.as_slice()
            {
                let is_self_in_gy = |c: &v2::ConditionExpr| {
                    matches!(
                        c,
                        v2::ConditionExpr::InZone {
                            subject,
                            zone: v2::ZoneRef {
                                zone: v2::ZoneKind::Graveyard,
                                owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
                            },
                        } if matches!(
                            subject.as_ref(),
                            v2::SubjectRef::SelfObject
                                | v2::SubjectRef::Anaphora(
                                    v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCard
                                )
                        )
                    )
                };
                let effective_cond = match dur_cond.as_ref() {
                    v2::ConditionExpr::And(lhs, rhs) if is_self_in_gy(rhs) => Some((**lhs).clone()),
                    v2::ConditionExpr::And(lhs, rhs) if is_self_in_gy(lhs) => Some((**rhs).clone()),
                    c if is_self_in_gy(c) => None,
                    other => Some(other.clone()),
                };
                let lifted = v2::StaticAbility::ZoneCastPermission {
                    player: v2::PlayerRef::You,
                    filter: None,
                    subject: Some(v2::SubjectRef::SelfObject),
                    zone: Some(v2::ZoneRef {
                        zone: v2::ZoneKind::Graveyard,
                        owner: v2::ZoneOwner::You,
                    }),
                    mode: v2::CastPermissionMode::AlternativeCost(costs.clone()),
                    condition: effective_cond,
                };
                lower_static_into_program(&lifted, &mut program, &mut ctx)?;
                if let Some(
                    spellwake_engine::program::GraveyardSelfCast::ConditionalAlternative {
                        exile_if_graveyard,
                        ..
                    },
                ) = &mut program.graveyard_self_cast
                {
                    *exile_if_graveyard = true;
                }
            } else if let v2::Effect::Optional {
                actor: v2::PlayerRef::You,
                body,
            } = eff
                && let [v2::Effect::ApplyContinuous { effect, duration }] = body.as_slice()
                && let v2::StaticAbility::ZoneCastPermission {
                    player,
                    filter,
                    subject: Some(v2::SubjectRef::SelfObject),
                    zone: Some(zr),
                    mode,
                    condition: inner_cond,
                } = effect.as_ref()
                && zr.zone == v2::ZoneKind::Graveyard
                && matches!(
                    duration,
                    v2::Duration::Instant | v2::Duration::Permanent | v2::Duration::ForAsLongAs(_)
                )
            {
                let merged_cond = match (duration, inner_cond) {
                    (v2::Duration::ForAsLongAs(dur_cond), Some(ic)) => Some(
                        v2::ConditionExpr::And(dur_cond.clone(), Box::new(ic.clone())),
                    ),
                    (v2::Duration::ForAsLongAs(dur_cond), None) => Some((**dur_cond).clone()),
                    (_, ic) => ic.clone(),
                };
                let lifted = v2::StaticAbility::ZoneCastPermission {
                    player: *player,
                    filter: filter.clone(),
                    subject: Some(v2::SubjectRef::SelfObject),
                    zone: Some(*zr),
                    mode: mode.clone(),
                    condition: merged_cond,
                };
                lower_static_into_program(&lifted, &mut program, &mut ctx)?;
            } else if let v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } = eff
                && else_body.is_empty()
                && let [v2::Effect::ApplyContinuous { effect, .. }] = then_body.as_slice()
                && let v2::StaticAbility::ZoneCastPermission {
                    player,
                    filter,
                    subject: Some(v2::SubjectRef::SelfObject),
                    zone: Some(zr),
                    mode,
                    condition: inner_cond,
                } = effect.as_ref()
                && zr.zone == v2::ZoneKind::Graveyard
            {
                let merged_cond = match inner_cond {
                    Some(ic) => {
                        v2::ConditionExpr::And(Box::new(condition.clone()), Box::new(ic.clone()))
                    }
                    None => condition.clone(),
                };
                let lifted = v2::StaticAbility::ZoneCastPermission {
                    player: *player,
                    filter: filter.clone(),
                    subject: Some(v2::SubjectRef::SelfObject),
                    zone: Some(*zr),
                    mode: mode.clone(),
                    condition: Some(merged_cond),
                };
                lower_static_into_program(&lifted, &mut program, &mut ctx)?;
            } else if matches!(
                eff,
                v2::Effect::ApplyReplacement { replacement, .. }
                    if matches!(
                        replacement.as_ref(),
                        v2::Replacement::Rule(
                            v2::ReplacementRuleKind::CastSpellGraveyardExileInstead,
                        )
                    ) || matches!(
                        replacement.as_ref(),
                        v2::Replacement::EventInstead {
                            event: v2::TriggerEvent::ZoneChange {
                                to: Some(v2::ZoneKind::Graveyard),
                                ..
                            },
                            instead,
                        } if matches!(
                            instead.as_slice(),
                            [v2::Effect::ZoneOp {
                                op: v2::ZoneOpKind::Exile { .. },
                                ..
                            }]
                        )
                    )
            ) && (matches!(
                program.graveyard_self_cast,
                Some(spellwake_engine::program::GraveyardSelfCast::ConditionalAlternative {
                    exile_if_graveyard: false,
                    ..
                })
            ) || program
                .continuous
                .as_deref()
                .into_iter()
                .chain(&program.additional_battlefield_abilities)
                .any(|ab| {
                    matches!(
                        ab,
                        spellwake_engine::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                spellwake_engine::characteristics::CastPermissionRule::GraveyardSelfConditional {
                                    exile_if_graveyard: false,
                                    ..
                                },
                            ..
                        }
                    )
                })) {
                if let Some(
                    spellwake_engine::program::GraveyardSelfCast::ConditionalAlternative {
                        exile_if_graveyard,
                        ..
                    },
                ) = &mut program.graveyard_self_cast
                {
                    *exile_if_graveyard = true;
                } else {
                    for ab in program
                        .continuous
                        .as_deref_mut()
                        .into_iter()
                        .chain(&mut program.additional_battlefield_abilities)
                    {
                        if let spellwake_engine::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                spellwake_engine::characteristics::CastPermissionRule::GraveyardSelfConditional {
                                    exile_if_graveyard,
                                    ..
                                },
                            ..
                        } = ab
                        {
                            *exile_if_graveyard = true;
                        }
                    }
                }
            } else if let Some(cond) = extract_spell_conditional_flash(eff) {
                if program.conditional_flash.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:spell:duplicate-conditional-flash",
                    ));
                }
                let rc = lower_resolution_condition(cond, &mut ctx)?;
                if !rc.is_world_evaluable() {
                    return Err(LoweringError::Unsupported(
                        "v2:spell:conditional-flash-nonworld",
                    ));
                }
                program.conditional_flash = Some(SelfFlashPermission::Condition(Box::new(rc)));
            } else {
                spell_exec_effects.push(eff.clone());
            }
        }
        let mut last_next_spell_filter: Option<v2::ObjectFilter> = None;
        for st in &compiled.statics {
            match st {
                v2::StaticAbility::NextSpellModifier { filter, .. } => {
                    last_next_spell_filter = Some(filter.clone());
                    spell_exec_effects.push(v2::Effect::ApplyContinuous {
                        effect: Box::new(st.clone()),
                        duration: v2::Duration::UntilEndOfTurn,
                    });
                }
                v2::StaticAbility::RuleRestriction {
                    subject: Some(v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSpell)),
                    rule: v2::RuleRestrictionKind::CantBeCountered,
                    condition: None,
                } if last_next_spell_filter.is_some() => {
                    let prev_filter = last_next_spell_filter
                        .as_ref()
                        .expect("guarded by is_some")
                        .clone();
                    spell_exec_effects.push(v2::Effect::ApplyContinuous {
                        effect: Box::new(v2::StaticAbility::NextSpellModifier {
                            filter: prev_filter,
                            effect: Box::new(v2::StaticAbility::RuleRestriction {
                                subject: None,
                                rule: v2::RuleRestrictionKind::CantBeCountered,
                                condition: None,
                            }),
                        }),
                        duration: v2::Duration::UntilEndOfTurn,
                    });
                }
                v2::StaticAbility::EntersWithCountersStatic {
                    subject:
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::ThatCreature | v2::AnaphoraRef::ThatPermanent,
                        ),
                    condition: None,
                    ..
                } if last_next_spell_filter.is_some() => {
                    let prev_filter = last_next_spell_filter
                        .as_ref()
                        .expect("guarded by is_some")
                        .clone();
                    spell_exec_effects.push(v2::Effect::ApplyContinuous {
                        effect: Box::new(v2::StaticAbility::NextSpellModifier {
                            filter: prev_filter,
                            effect: Box::new(st.clone()),
                        }),
                        duration: v2::Duration::UntilEndOfTurn,
                    });
                }
                _ => {}
            }
        }
        if let Some(prev_filter) = last_next_spell_filter.as_ref() {
            for rep in &compiled.replacements {
                if let v2::Replacement::EntersWithCounters {
                    subject:
                        Some(v2::SubjectRef::Anaphora(
                            anaph
                            @ (v2::AnaphoraRef::ThatCreature | v2::AnaphoraRef::ThatPermanent),
                        )),
                    kind,
                    count,
                    additional,
                } = rep
                {
                    spell_exec_effects.push(v2::Effect::ApplyContinuous {
                        effect: Box::new(v2::StaticAbility::NextSpellModifier {
                            filter: prev_filter.clone(),
                            effect: Box::new(v2::StaticAbility::EntersWithCountersStatic {
                                subject: v2::SubjectRef::Anaphora(*anaph),
                                kind: kind.clone(),
                                count: count.clone(),
                                additional: *additional,
                                condition: None,
                            }),
                        }),
                        duration: v2::Duration::UntilEndOfTurn,
                    });
                }
            }
        }
        if spell_restrictions_imply_opponents_turn(&spell_restrictions)
            && !effects_mention_target_player(&spell_exec_effects)
        {
            spell_exec_effects = rewrite_that_player_to_active_player(&spell_exec_effects);
        }
        spell_exec_effects = fuse_create_token_grant_ability(&spell_exec_effects);
        spell_exec_effects = hoist_delayed_trigger_target_subject(&spell_exec_effects);
        let has_spell_delayed_trigger = compiled
            .abilities
            .iter()
            .any(is_spell_delayed_trigger_ability);
        let has_cast_trigger = compiled.keywords.iter().any(is_spell_cast_trigger_keyword)
            || compiled
                .abilities
                .iter()
                .any(is_spell_self_cast_trigger_ability);
        let has_spell_activated = compiled
            .abilities
            .iter()
            .any(|ab| matches!(ab, v2::Ability::Activated { .. }));
        if spell_exec_effects.is_empty()
            && !has_spell_delayed_trigger
            && !has_cast_trigger
            && !has_spell_activated
        {
            return Err(LoweringError::Unsupported("v2:spell:empty-effects"));
        }
        if !spell_restrictions.is_empty() {
            program.cast_timing = lower_cast_timing_restrictions(&spell_restrictions, &mut ctx)?;
        }
        if spell_x_non_zero {
            program.cast_timing = match program.cast_timing.take() {
                None => Some(CastTimingRestriction::XNonZero),
                Some(CastTimingRestriction::All(mut items)) => {
                    items.push(CastTimingRestriction::XNonZero);
                    Some(CastTimingRestriction::All(items))
                }
                Some(existing) => Some(CastTimingRestriction::All(vec![
                    existing,
                    CastTimingRestriction::XNonZero,
                ])),
            };
        }
        for bound in spell_x_max_bounds {
            let entry = CastTimingRestriction::XAtMost(Box::new(bound));
            program.cast_timing = match program.cast_timing.take() {
                None => Some(entry),
                Some(CastTimingRestriction::All(mut items)) => {
                    items.push(entry);
                    Some(CastTimingRestriction::All(items))
                }
                Some(existing) => Some(CastTimingRestriction::All(vec![existing, entry])),
            };
        }
        // Handle `X is <value in an opponent's zone / opponent stat> as you cast this spell`
        // (CR 601.2b; e.g. Spoils of War: "X is the number of artifact and/or creature cards
        // in an opponent's graveyard as you cast this spell.").
        if face
            .mana_cost
            .as_deref()
            .is_some_and(|mc| mc.contains("{X}"))
            && let [
                v2::Effect::BindVariable {
                    var: v2::VarName::X,
                    expr,
                    body: inner_body,
                },
            ] = spell_exec_effects.as_slice()
        {
            let rewritten_expr = match expr {
                v2::ValueExpr::Count(flt)
                    if !flt.zones.is_empty()
                        && flt.zones.iter().all(|z| z.owner == v2::ZoneOwner::Opponent)
                        && flt.controller.is_none()
                        && flt.owner.is_none() =>
                {
                    let mut you_flt = (**flt).clone();
                    for z in &mut you_flt.zones {
                        z.owner = v2::ZoneOwner::You;
                    }
                    Some(v2::ValueExpr::Count(Box::new(you_flt)))
                }
                v2::ValueExpr::PlayerStat {
                    player: v2::PlayerRef::AnyOpponent,
                    stat,
                } => Some(v2::ValueExpr::PlayerStat {
                    player: v2::PlayerRef::You,
                    stat: *stat,
                }),
                _ => None,
            };
            if let Some(you_expr) = rewritten_expr
                && let Ok(lowered) = super::value::lower_value_expr(&you_expr, &mut ctx)
                && lowered.is_world_evaluable()
            {
                let entry = CastTimingRestriction::XEqualsAnyOpponentValue(Box::new(lowered));
                program.cast_timing = match program.cast_timing.take() {
                    None => Some(entry),
                    Some(CastTimingRestriction::All(mut items)) => {
                        items.push(entry);
                        Some(CastTimingRestriction::All(items))
                    }
                    Some(existing) => Some(CastTimingRestriction::All(vec![existing, entry])),
                };
                spell_exec_effects = inner_body.clone();
            }
        }
        if !spell_exec_effects.is_empty() {
            fn cost_has_exile(cost: &v2::Cost) -> bool {
                match cost {
                    v2::Cost::Exile { .. }
                    | v2::Cost::ExileTop { .. }
                    | v2::Cost::ExileTopMatching { .. } => true,
                    v2::Cost::Or(a, b) => cost_has_exile(a) || cost_has_exile(b),
                    _ => false,
                }
            }
            fn cost_has_reveal_or_choose(cost: &v2::Cost) -> bool {
                match cost {
                    v2::Cost::RevealFromHand { .. }
                    | v2::Cost::Behold(_)
                    | v2::Cost::ChooseObject(_)
                    | v2::Cost::ChooseKeyword(_) => true,
                    v2::Cost::Or(a, b) => {
                        cost_has_reveal_or_choose(a) || cost_has_reveal_or_choose(b)
                    }
                    _ => false,
                }
            }
            fn cost_has_sacrifice(cost: &v2::Cost) -> bool {
                match cost {
                    v2::Cost::Sacrifice { .. } => true,
                    v2::Cost::Or(a, b) => cost_has_sacrifice(a) || cost_has_sacrifice(b),
                    _ => false,
                }
            }
            fn cost_has_tap(c: &v2::Cost) -> bool {
                match c {
                    v2::Cost::TapUntapped { .. } => true,
                    v2::Cost::Or(a, b) => cost_has_tap(a) || cost_has_tap(b),
                    _ => false,
                }
            }
            let prev_is_spell = ctx.is_spell_body;
            let prev_exiled_cost = ctx.has_exiled_cost_card;
            let prev_revealed_cost = ctx.has_revealed_cost_card;
            let prev_sacrificed_selected_cost = ctx.last_sacrificed_selected_cost;
            let prev_tapped_cost = ctx.last_tapped_cost;
            ctx.is_spell_body = true;
            ctx.has_exiled_cost_card = compiled.statics.iter().any(|s| {
                matches!(s, v2::StaticAbility::AdditionalCost { costs, .. } if costs.iter().any(cost_has_exile))
            });
            ctx.has_revealed_cost_card = compiled.statics.iter().any(|s| {
                matches!(s, v2::StaticAbility::AdditionalCost { costs, .. } if costs.iter().any(cost_has_reveal_or_choose))
            });
            if compiled.statics.iter().any(|s| {
                matches!(s, v2::StaticAbility::AdditionalCost { costs, .. } if costs.iter().any(cost_has_sacrifice))
            }) {
                ctx.last_sacrificed_selected_cost = true;
            }
            if compiled.statics.iter().any(|s| {
                matches!(s, v2::StaticAbility::AdditionalCost { costs, .. } if costs.iter().any(cost_has_tap))
            }) {
                ctx.last_tapped_cost = true;
            }
            // Fold trailing `If it enters as <filter>, it enters with N <kind> counters`
            // directly into the preceding delayed return trigger so the counter applies to
            // the returning permanent (e.g. Teferi's Time Twist) rather than a future spell.
            if spell_exec_effects.len() >= 2
                && matches!(
                    spell_exec_effects[spell_exec_effects.len() - 2],
                    v2::Effect::DelayedTrigger { .. }
                )
                && let Some(v2::Effect::BranchCondition {
                    condition: v2::ConditionExpr::EntersAsFilter(flt),
                    then_body,
                    else_body,
                }) = spell_exec_effects.last()
                && else_body.is_empty()
                && let [v2::Effect::ApplyReplacement { replacement, .. }] = then_body.as_slice()
                && let v2::Replacement::EntersWithCounters {
                    subject: None,
                    kind,
                    count,
                    ..
                } = replacement.as_ref()
            {
                let folded = v2::Effect::BranchCondition {
                    condition: v2::ConditionExpr::EntersAsFilter(flt.clone()),
                    then_body: vec![v2::Effect::MutateObject {
                        subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                        mutation: v2::ObjectMutation::PutCounters {
                            kind: kind.clone(),
                            count: count.clone(),
                        },
                        duration: v2::Duration::Instant,
                    }],
                    else_body: Vec::new(),
                };
                spell_exec_effects.pop();
                if let Some(v2::Effect::DelayedTrigger { body, .. }) = spell_exec_effects.last_mut()
                {
                    body.push(folded);
                }
            }
            // Hoist unconditional or conditional `this spell can't be countered` out of the
            // spell's resolution body onto `program.cannot_be_countered` /
            // `program.cannot_be_countered_if` so it functions on the stack (CR 113.6b) rather
            // than emitting a resolution-time `TemporaryRuleKind::CantBeCountered { next_only }`.
            hoist_self_cannot_be_countered(&mut spell_exec_effects, None, &mut program, &mut ctx)?;
            // Fold `<Self> deals N damage ... . The damage can't be prevented.` (e.g. Flames of the
            // Blood Hand, Combust, Pinpoint Avalanche) into `KeywordAbility::DamageCannotBePrevented`
            // on the spell so the preceding damage is actually unpreventable without making unrelated
            // later damage unpreventable for the rest of the turn (CR 615.12).
            let mut idx_unprev = 0usize;
            while idx_unprev + 1 < spell_exec_effects.len() {
                let is_self_dmg = matches!(
                    &spell_exec_effects[idx_unprev],
                    v2::Effect::DealDamage {
                        source: v2::SubjectRef::SelfObject,
                        ..
                    }
                );
                let is_unprev = matches!(
                    &spell_exec_effects[idx_unprev + 1],
                    v2::Effect::ApplyContinuous {
                        effect,
                        duration: v2::Duration::UntilEndOfTurn,
                    } if matches!(
                        effect.as_ref(),
                        v2::StaticAbility::RuleRestriction {
                            subject: None,
                            rule: v2::RuleRestrictionKind::DamageCantBePrevented,
                            condition: None,
                        }
                    )
                );
                let is_cond_unprev = matches!(
                    &spell_exec_effects[idx_unprev + 1],
                    v2::Effect::BranchCondition {
                        then_body,
                        else_body,
                        ..
                    } if else_body.is_empty()
                        && matches!(
                            then_body.as_slice(),
                            [v2::Effect::ApplyContinuous {
                                effect,
                                duration: v2::Duration::UntilEndOfTurn,
                            }] if matches!(
                                effect.as_ref(),
                                v2::StaticAbility::RuleRestriction {
                                    subject: None,
                                    rule: v2::RuleRestrictionKind::DamageCantBePrevented,
                                    condition: None,
                                }
                            )
                        )
                );
                if is_self_dmg && is_unprev {
                    program
                        .printed_keywords
                        .insert(KeywordAbility::DamageCannotBePrevented);
                    spell_exec_effects.remove(idx_unprev + 1);
                } else if is_self_dmg && is_cond_unprev {
                    // CR 615.12: Conditional "If X is 5 or more, ... the damage can't be
                    // prevented" (e.g. Banefire) applies only to damage dealt by this spell
                    // (never globally to unrelated damage later in the turn) and must evaluate
                    // before the spell deals its damage.
                    if let v2::Effect::BranchCondition { then_body, .. } =
                        &mut spell_exec_effects[idx_unprev + 1]
                        && let [v2::Effect::ApplyContinuous { effect, .. }] =
                            then_body.as_mut_slice()
                        && let v2::StaticAbility::RuleRestriction { subject, .. } = effect.as_mut()
                    {
                        *subject = Some(v2::SubjectRef::SelfObject);
                    }
                    spell_exec_effects.swap(idx_unprev, idx_unprev + 1);
                    idx_unprev += 2;
                } else {
                    idx_unprev += 1;
                }
            }
            // Hoist a trailing `When <event>, return this card from your graveyard to <zone>`
            // off an instant/sorcery spell body into a true `TriggerZone::Graveyard` triggered
            // ability (e.g. Critical Hit), rather than an UntilEndOfTurn delayed trigger.
            if let Some(v2::Effect::DelayedTrigger {
                trigger: v2::DelayedTriggerKind::Event(_),
                body: trig_body,
            }) = spell_exec_effects.last()
                && trig_body.iter().any(|eff| {
                    matches!(
                        eff,
                        v2::Effect::ZoneOp {
                            op: v2::ZoneOpKind::Move,
                            subject: v2::SubjectRef::SelfObject,
                            from,
                            ..
                        } if from.iter().any(|z| z.zone == v2::ZoneKind::Graveyard)
                    )
                })
            {
                let Some(v2::Effect::DelayedTrigger {
                    trigger: v2::DelayedTriggerKind::Event(trig_spec),
                    body: trig_body,
                }) = spell_exec_effects.pop()
                else {
                    unreachable!()
                };
                let mut hoisted = lower_triggered_ability(&trig_spec, &trig_body, false, &mut ctx)?;
                for tr in &mut hoisted {
                    tr.condition.zone = TriggerZone::Graveyard;
                }
                program.triggered.extend(hoisted);
            }
            spell_exec_effects.retain(|eff| {
                if let v2::Effect::ApplyContinuous {
                    effect,
                    duration: v2::Duration::Permanent,
                } = eff
                    && matches!(
                        effect.as_ref(),
                        v2::StaticAbility::GlobalFlag(
                            v2::StaticFlagKind::RemoveFromDeckUnlessPlayingForAnte
                        )
                    )
                {
                    program.requires_ante = true;
                    false
                } else {
                    true
                }
            });
            // Fuse `[PromptChoice(Modal { count, modes: [TargetOnly(f)..] }), ZoneOp(Move, Group(zone_flt), to)]`
            // (e.g. Call Damage Control: "Choose up to two. Return those cards from your graveyard to your hand.")
            if let [
                v2::Effect::PromptChoice {
                    chooser,
                    kind: v2::ChoiceKind::Modal { count, modes },
                },
                v2::Effect::ZoneOp {
                    actor,
                    op: v2::ZoneOpKind::Move,
                    subject: v2::SubjectRef::Group(zone_flt),
                    from,
                    to: Some(dest),
                    modifiers,
                    except: None,
                    count: None,
                },
            ] = spell_exec_effects.as_slice()
                && !modes.is_empty()
                && !zone_flt.zones.is_empty()
                && zone_flt.any_types.is_empty()
                && zone_flt.all_types.is_empty()
                && zone_flt.subtypes.is_empty()
                && zone_flt.predicates.is_empty()
                && modes
                    .iter()
                    .all(|m| matches!(m.body.as_slice(), [v2::Effect::TargetOnly(_)]))
            {
                let fused_modes: Vec<v2::ModalMode> = modes
                    .iter()
                    .map(|m| {
                        let [v2::Effect::TargetOnly(mode_flt)] = m.body.as_slice() else {
                            unreachable!();
                        };
                        let mut merged = (**mode_flt).clone();
                        if merged.zones.is_empty() {
                            merged.zones.clone_from(&zone_flt.zones);
                        }
                        v2::ModalMode {
                            body: vec![v2::Effect::ZoneOp {
                                actor: *actor,
                                op: v2::ZoneOpKind::Move,
                                subject: v2::SubjectRef::TargetObject {
                                    filter: Box::new(merged),
                                    count: v2::TargetCount::Exact(1),
                                    another: false,
                                },
                                from: from.clone(),
                                to: Some(dest.clone()),
                                modifiers: modifiers.clone(),
                                except: None,
                                count: None,
                            }],
                        }
                    })
                    .collect();
                spell_exec_effects = vec![v2::Effect::PromptChoice {
                    chooser: *chooser,
                    kind: v2::ChoiceKind::Modal {
                        count: *count,
                        modes: fused_modes,
                    },
                }];
            }
            let is_tiered = compiled
                .keywords
                .iter()
                .any(|kw| kw.kind == v2::KeywordKind::Tiered);
            if let Some((ab_idx, target_filter, counter_kind, count_expr)) =
                try_extract_delay_exile_spell(&spell_exec_effects, &compiled.abilities)
            {
                let body = lower_delay_exile_spell_body(
                    target_filter,
                    counter_kind,
                    count_expr,
                    &mut ctx,
                )?;
                ctx.is_spell_body = prev_is_spell;
                ctx.has_exiled_cost_card = prev_exiled_cost;
                ctx.has_revealed_cost_card = prev_revealed_cost;
                if let ProgramKind::Spell(spell) = &mut program.kind {
                    spell.body = body;
                    spell.modes = None;
                    spell.x_mana_allowed_types = spell_x_mana_allowed;
                }
                consumed_delay_exile_ability = Some(ab_idx);
            } else if let Some(letter_ranges_len) = compiled.statics.iter().find_map(|st| {
                if let v2::StaticAbility::AdditionalCost {
                    costs,
                    optional: false,
                    spell_filter: None,
                } = st
                    && let [v2::Cost::ChooseLetterRange { ranges }] = costs.as_slice()
                    && ranges.len() >= 2
                {
                    Some(ranges.len())
                } else {
                    None
                }
            }) {
                let mut lowered_modes = Vec::with_capacity(letter_ranges_len);
                let prev_letter = ctx.bindings.last_chosen_letter;
                for idx in 0..letter_ranges_len {
                    let slot = ctx.alloc_binding()?;
                    ctx.bindings.last_chosen_letter = Some(slot);
                    let mut mb = lower_effect_body(&spell_exec_effects, &mut ctx)?;
                    let mut ins = Vec::with_capacity(mb.instructions.len() + 1);
                    ins.push(Instruction::BindEnv {
                        binding: slot,
                        value: Box::new(spellwake_engine::toolbox::ExecValue::Int(
                            RulesInteger::from(idx as i64),
                        )),
                    });
                    for mut op in mb.instructions {
                        op.shift_jumps(1, 0);
                        ins.push(op);
                    }
                    mb.instructions = ins;
                    lowered_modes.push(mb);
                }
                ctx.bindings.last_chosen_letter = prev_letter;
                ctx.is_spell_body = prev_is_spell;
                ctx.has_exiled_cost_card = prev_exiled_cost;
                ctx.has_revealed_cost_card = prev_revealed_cost;
                ctx.last_sacrificed_selected_cost = prev_sacrificed_selected_cost;
                ctx.last_tapped_cost = prev_tapped_cost;
                let first = lowered_modes.remove(0);
                if let ProgramKind::Spell(spell) = &mut program.kind {
                    spell.body = first;
                    spell.modes = Some(SpellModes {
                        minimum: 1,
                        maximum: 1,
                        conditional_maximum: None,
                        allow_repeat: false,
                        distinct_targets: false,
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
                    });
                    spell.x_mana_allowed_types = spell_x_mana_allowed;
                }
            } else {
                let (normal_effs, alt_unbracketed) =
                    crate::v2_lowering::wave5_r4_a::extract_alternative_cast_ignore_brackets(
                        &spell_exec_effects,
                    );
                let spell_res = lower_spell_effects_v2(&normal_effs, is_tiered, &mut ctx);
                ctx.is_spell_body = prev_is_spell;
                ctx.has_exiled_cost_card = prev_exiled_cost;
                ctx.has_revealed_cost_card = prev_revealed_cost;
                ctx.last_sacrificed_selected_cost = prev_sacrificed_selected_cost;
                ctx.last_tapped_cost = prev_tapped_cost;
                let (body, modes) = spell_res?;
                if let ProgramKind::Spell(spell) = &mut program.kind {
                    spell.body = body;
                    spell.modes = modes;
                    spell.x_mana_allowed_types = spell_x_mana_allowed;
                }
                if let Some((alt_costs, unbracketed_effs)) = alt_unbracketed
                    && let [v2::Cost::Mana(mc)] = alt_costs.as_slice()
                    && program.conditional_cost.is_none()
                {
                    let (alt_mana, alt_x, alt_hybrids, alt_snow) = lower_v2_mana_cost(mc)?;
                    if alt_snow == 0 {
                        let prev_spell = ctx.is_spell_body;
                        ctx.is_spell_body = true;
                        let unb_res = crate::v2_lowering::effect::lower_effect_body(
                            &unbracketed_effs,
                            &mut ctx,
                        );
                        ctx.is_spell_body = prev_spell;
                        let unb_body = unb_res?;
                        program.conditional_cost = Some(if alt_hybrids.is_empty() {
                            spellwake_engine::program::ConditionalCastCost::Cleave {
                                mana: alt_mana,
                                x_symbols: alt_x,
                                unbracketed: Box::new(unb_body),
                            }
                        } else {
                            spellwake_engine::program::ConditionalCastCost::CleaveHybrid {
                                mana: alt_mana,
                                hybrid_symbols: alt_hybrids,
                                x_symbols: alt_x,
                                unbracketed: Box::new(unb_body),
                            }
                        });
                    }
                }
            }
        }
    } else if !compiled.spell_effects.is_empty() {
        return Err(LoweringError::Unsupported("v2:permanent:has-spell-effects"));
    }

    // 2. Lower face keywords, preserving context-dependent hooks (`ReadAhead`, `Prototype`, `Backup`, `Overload`).
    let mut has_read_ahead = false;
    let mut prototype_spec: Option<(ManaCost, u8, Vec<HybridSymbol>, PrintedPowerToughness)> = None;
    let mut augment_cost: Option<ManaCost> = None;
    let mut augment_header: Option<AugmentHeader> = None;
    let mut augment_instant_speed = false;

    let mut oracle = OracleStep::default();
    for (kw_idx, kw) in compiled.keywords.iter().enumerate() {
        oracle.advance(&mut program, compiled.keyword_text.get(kw_idx));
        if kw.kind == v2::KeywordKind::Overload && is_spell {
            let Some(v2::KeywordParam::Cost(costs)) = &kw.param else {
                return Err(LoweringError::Unsupported("v2:kw:overload"));
            };
            let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                return Err(LoweringError::Unsupported("v2:kw:overload"));
            };
            let (overload_mana, overload_x, overload_hybrids, overload_snow) =
                lower_v2_mana_cost(mc)?;
            if !overload_hybrids.is_empty() || overload_snow != 0 {
                return Err(LoweringError::Unsupported("v2:kw:overload"));
            }
            if program.conditional_cost.is_some() {
                return Err(LoweringError::Unsupported("v2:kw:overload"));
            }
            let (rewritten, changed) = rewrite_effects_for_overload(&spell_exec_effects)?;
            if !changed {
                return Err(LoweringError::Unsupported("v2:kw:overload"));
            }
            let prev_is_spell = ctx.is_spell_body;
            let prev_has_obj_target = ctx.has_object_target;
            let prev_last_moved = ctx.last_moved_binding;
            ctx.is_spell_body = true;
            ctx.has_object_target = false;
            ctx.last_moved_binding = None;
            let each_res = crate::v2_lowering::effect::lower_effect_body(&rewritten, &mut ctx);
            ctx.is_spell_body = prev_is_spell;
            ctx.has_object_target = prev_has_obj_target;
            ctx.last_moved_binding = prev_last_moved;
            let each_body = each_res?;
            if *each_body.target != BodyTarget::None
                || each_body
                    .instructions
                    .iter()
                    .any(|op| matches!(op, Instruction::FixedTargetClause(_)))
            {
                return Err(LoweringError::Unsupported("v2:kw:overload"));
            }
            program.conditional_cost =
                Some(spellwake_engine::program::ConditionalCastCost::Overload {
                    mana: overload_mana,
                    x_symbols: overload_x,
                    each: Box::new(each_body),
                });
            continue;
        }
        if kw.kind == v2::KeywordKind::Cleave && is_spell {
            let Some(v2::KeywordParam::Cost(costs)) = &kw.param else {
                return Err(LoweringError::Unsupported("v2:kw:cleave"));
            };
            let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                return Err(LoweringError::Unsupported("v2:kw:cleave"));
            };
            let (cleave_mana, cleave_x, cleave_hybrids, cleave_snow) = lower_v2_mana_cost(mc)?;
            if !cleave_hybrids.is_empty() || cleave_snow != 0 {
                return Err(LoweringError::Unsupported("v2:kw:cleave"));
            }
            if program.conditional_cost.is_some() || compiled.cleave_unbracketed_effects.is_empty()
            {
                return Err(LoweringError::Unsupported("v2:kw:cleave"));
            }
            let unbracketed_effs =
                fuse_create_token_grant_ability(&compiled.cleave_unbracketed_effects);
            let prev_is_spell = ctx.is_spell_body;
            ctx.is_spell_body = true;
            let unbracketed_res =
                crate::v2_lowering::effect::lower_effect_body(&unbracketed_effs, &mut ctx);
            ctx.is_spell_body = prev_is_spell;
            let mut unbracketed_body = unbracketed_res?;
            patch_missing_add_mana_player_target(&unbracketed_effs, &mut unbracketed_body);
            program.conditional_cost =
                Some(spellwake_engine::program::ConditionalCastCost::Cleave {
                    mana: cleave_mana,
                    x_symbols: cleave_x,
                    unbracketed: Box::new(unbracketed_body),
                });
            continue;
        }
        if layout_flags.allow_aftermath
            && kw.kind == v2::KeywordKind::Aftermath
            && kw.param.is_none()
        {
            continue;
        }
        if layout_flags.allow_fuse && kw.kind == v2::KeywordKind::Fuse && kw.param.is_none() {
            continue;
        }
        if layout_flags.allow_disturb && kw.kind == v2::KeywordKind::Disturb {
            continue;
        }
        if kw.kind == v2::KeywordKind::ReadAhead
            && kw.param.is_none()
            && program
                .enchantment_subtypes
                .contains(&EnchantmentSubtype::Saga)
        {
            has_read_ahead = true;
            continue;
        }
        if kw.kind == v2::KeywordKind::Prototype {
            let Some(v2::KeywordParam::CostAndBasePt(costs, p, t)) = &kw.param else {
                return Err(LoweringError::Unsupported("v2:kw:prototype-param"));
            };
            let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                return Err(LoweringError::Unsupported("v2:kw:prototype-cost"));
            };
            let (proto_cost, proto_x, proto_hybrids, proto_snow) = lower_v2_mana_cost(mc)?;
            if proto_snow != 0 {
                return Err(LoweringError::Unsupported("v2:kw:prototype-snow"));
            }
            let proto_pt = PrintedPowerToughness {
                power: PrintedStat::Number(i64::from(*p).into()),
                toughness: PrintedStat::Number(i64::from(*t).into()),
            };
            if prototype_spec
                .replace((proto_cost, proto_x, proto_hybrids, proto_pt))
                .is_some()
            {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-prototype"));
            }
            continue;
        }
        if kw.kind == v2::KeywordKind::Augment && card.layout == "augment" {
            let Some(v2::KeywordParam::Cost(costs)) = &kw.param else {
                return Err(LoweringError::Unsupported("v2:kw:augment-param"));
            };
            let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                return Err(LoweringError::Unsupported("v2:kw:augment-cost"));
            };
            let (aug_mana, aug_x, aug_hybrids, aug_snow) = lower_v2_mana_cost(mc)?;
            if aug_x != 0 || !aug_hybrids.is_empty() || aug_snow != 0 {
                return Err(LoweringError::Unsupported("v2:kw:augment-cost"));
            }
            if augment_cost.replace(aug_mana).is_some() {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-augment"));
            }
            continue;
        }
        if kw.kind == v2::KeywordKind::Backup {
            if !compiled.replacements.is_empty() || !compiled.spell_effects.is_empty() {
                return Err(LoweringError::Unsupported("v2:kw:backup-complex-face"));
            }
            let Some(v2::KeywordParam::Number(n)) = kw.param else {
                return Err(LoweringError::Unsupported("v2:kw:backup-param"));
            };
            if n == 0 {
                return Err(LoweringError::Unsupported("v2:kw:backup-zero"));
            }
            if compiled.abilities.is_empty() && compiled.statics.is_empty() {
                let mut printed_below = BTreeSet::new();
                for next_kw in &compiled.keywords[kw_idx + 1..] {
                    if next_kw.kind == v2::KeywordKind::Backup {
                        continue;
                    }
                    if next_kw.param.is_some() {
                        return Err(LoweringError::Unsupported("v2:kw:backup-param-below"));
                    }
                    let ka = simple_keyword_ability(next_kw.kind)
                        .ok_or(LoweringError::Unsupported("v2:kw:backup-unsupported-below"))?;
                    printed_below.insert(ka);
                }
                program.triggered.push(
                    GrowthKeyword::Backup {
                        amount: i64::from(n).into(),
                        printed_below,
                    }
                    .ability(ctx.alloc_triggered_id()),
                );
            } else {
                let granted_face = CompiledFaceV2 {
                    name: compiled.name.clone(),
                    type_line: compiled.type_line.clone(),
                    keywords: compiled.keywords[kw_idx + 1..]
                        .iter()
                        .filter(|k| k.kind != v2::KeywordKind::Backup)
                        .cloned()
                        .collect(),
                    abilities: compiled.abilities.clone(),
                    statics: compiled.statics.clone(),
                    ..CompiledFaceV2::default()
                };
                let (granted, activated_restricted) =
                    lower_granted_face_with_restrictions(&granted_face, &mut ctx)?;
                if !granted.static_conditions.is_empty() {
                    return Err(LoweringError::Unsupported(
                        "v2:granted:auxiliary-program-state",
                    ));
                }
                if !granted.zone_replacements.is_empty() {
                    return Err(LoweringError::Unsupported("v2:granted:replacements"));
                }
                let mut parts: Vec<ResolvedPartSpec> = Vec::new();
                let self_selector = PermanentSelector {
                    controller: ControllerSelector::SourceItself,
                    ..PermanentSelector::default()
                };
                for st in granted.statics {
                    if let StaticContinuousAbility::Battlefield {
                        selector,
                        parts: st_parts,
                        ..
                    } = st
                        && selector == self_selector
                        && st_parts
                            .0
                            .iter()
                            .all(|p| matches!(p, StaticPart::BlockingRestriction(_)))
                    {
                        for p in st_parts.0 {
                            if let StaticPart::BlockingRestriction(br) = p {
                                parts.push(ResolvedPartSpec::BlockingRestriction(br));
                            }
                        }
                    } else {
                        return Err(LoweringError::Unsupported("v2:kw:backup-complex-face"));
                    }
                }
                if !granted.keywords.is_empty() {
                    parts.push(ResolvedPartSpec::Abilities(AbilityChange::grant_keywords(
                        granted.keywords,
                    )));
                }
                for tr in granted.triggered {
                    parts.push(ResolvedPartSpec::GrantTrigger(Box::new(tr)));
                }
                for mut ab in granted.activated {
                    ab.id = ActivatedAbilityId(0);
                    parts.push(ResolvedPartSpec::GrantActivated(Box::new(ab)));
                }
                for mut entry in activated_restricted {
                    entry.ability.id = ActivatedAbilityId(0);
                    parts.push(ResolvedPartSpec::GrantActivatedRestricted {
                        ability: Box::new(entry.ability),
                        restriction: entry.restriction.map(Box::new),
                        extra_costs: entry.extra_costs,
                        hybrid_symbols: entry.hybrid_symbols,
                        cost_reduction: entry.cost_reduction.map(Box::new),
                    });
                }
                for ma in granted.mana {
                    parts.push(ResolvedPartSpec::GrantMana(Box::new(ma.output)));
                }
                let mut instructions =
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Targets,
                        ObjectMutation::Counters(CounterOp::Add {
                            kind: EngineCounterKind::PlusOne,
                            amount: EngineValueExpr::literal(i64::from(n)),
                        }),
                    )))];
                if !parts.is_empty() {
                    let not_self = ObjectFilter::Clause(ObjectClause {
                        source_relation: SourceRelation::OtherThanAbilitySource,
                        ..ObjectClause::any()
                    });
                    instructions.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::resolved_parts(
                            ObjectQuery::filtered(ObjectQuery::Targets, not_self),
                            ResolvedPartsSpec(parts),
                            ResolvedDuration::UntilEndOfTurn,
                        ),
                    )));
                }
                program.triggered.push(TriggeredAbility {
                    id: ctx.alloc_triggered_id(),
                    condition: TriggerSpec::self_enters(),
                    grouping: TriggerGrouping::EachOccurrence,
                    body: ExecutableBody::new(BodyTarget::SINGLE_CREATURE, instructions),
                });
            }
            continue;
        }
        apply_face_keyword(kw, &mut program, &mut ctx)?;
    }

    oracle.advance(&mut program, None);

    // Verify Aura faces received an `Enchant` attachment restriction.
    if let Some(tl) = face.type_line.as_deref()
        && let Ok(parsed_tl) = parse_type_line(tl, vocab)
        && parsed_tl.is_aura
        && program.permanent().is_some_and(|p| p.attachment.is_none())
    {
        return Err(LoweringError::InvalidMetadata(
            "v2:meta:aura-missing-enchant",
        ));
    }

    // 3. Lower replacement effects.
    let spell_has_next_spell_mod = is_spell
        && compiled
            .statics
            .iter()
            .any(|st| matches!(st, v2::StaticAbility::NextSpellModifier { .. }));
    for rep in &compiled.replacements {
        if spell_has_next_spell_mod
            && matches!(
                rep,
                v2::Replacement::EntersWithCounters {
                    subject: Some(v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::ThatCreature | v2::AnaphoraRef::ThatPermanent
                    )),
                    ..
                }
            )
        {
            continue;
        }
        lower_replacement_into_program(rep, &mut program, &mut ctx)?;
    }

    // 4. Lower static abilities (including lossless Leveler band structures and Class level gates).
    let is_class = program
        .enchantment_subtypes
        .contains(&EnchantmentSubtype::Class);
    let has_leveler_structure = compiled.statics.iter().any(|st| {
        matches!(
            st,
            v2::StaticAbility::LevelStructure(
                v2::LevelMarker::Band { .. } | v2::LevelMarker::BasePT(..)
            )
        )
    });
    if has_leveler_structure {
        lower_leveler_statics(compiled, &mut program, &mut ctx)?;
    } else {
        let mut st_idx = 0usize;
        let mut current_static_class_level: Option<u8> = None;
        let mut last_battlefield_static_ids: Vec<
            spellwake_engine::characteristics::StaticAbilityId,
        > = Vec::new();
        while st_idx < compiled.statics.len() {
            oracle.advance(&mut program, compiled.static_text.get(st_idx));
            let prev_ids_before_slice: BTreeSet<
                spellwake_engine::characteristics::StaticAbilityId,
            > = program
                .continuous
                .as_deref()
                .into_iter()
                .chain(&program.additional_battlefield_abilities)
                .map(StaticContinuousAbility::id)
                .collect();
            if let Some(consumed) = super::static_ability::try_lower_keyword_cost_formula_slice(
                &compiled.statics[st_idx..],
                &mut program,
                &mut ctx,
            )? {
                if is_class && let Some(lvl) = current_static_class_level {
                    let gate =
                        spellwake_engine::toolbox::ConditionExpr::source_class_level_at_least(lvl);
                    let added_ids: Vec<spellwake_engine::characteristics::StaticAbilityId> =
                        program
                            .continuous
                            .as_deref()
                            .into_iter()
                            .chain(&program.additional_battlefield_abilities)
                            .map(StaticContinuousAbility::id)
                            .filter(|id| !prev_ids_before_slice.contains(id))
                            .collect();
                    for id in added_ids {
                        let combined = match program.static_conditions.remove(&id) {
                            Some(prev) => {
                                spellwake_engine::toolbox::ConditionExpr::and(gate.clone(), prev)
                            }
                            None => gate.clone(),
                        };
                        program.static_conditions.insert(id, combined);
                    }
                }
                last_battlefield_static_ids.clear();
                st_idx += consumed;
                continue;
            }
            let st_cur_idx = st_idx;
            let st = &compiled.statics[st_idx];
            st_idx += 1;
            if is_class
                && let v2::StaticAbility::LevelStructure(v2::LevelMarker::ClassLevel(lvl)) = st
                && *lvl >= 2
            {
                current_static_class_level = Some(*lvl);
                last_battlefield_static_ids.clear();
                continue;
            }
            if is_spell
                && matches!(
                    st,
                    v2::StaticAbility::AdditionalCost {
                        costs,
                        optional: false,
                        spell_filter: None,
                    } if matches!(costs.as_slice(), [v2::Cost::ChooseLetterRange { ranges }] if ranges.len() >= 2)
                )
            {
                last_battlefield_static_ids.clear();
                continue;
            }
            if is_spell
                && (matches!(st, v2::StaticAbility::NextSpellModifier { .. })
                    || matches!(
                        st,
                        v2::StaticAbility::RuleRestriction {
                            subject: Some(v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSpell)),
                            rule: v2::RuleRestrictionKind::CantBeCountered,
                            condition: None,
                        } | v2::StaticAbility::EntersWithCountersStatic {
                            subject: v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::ThatCreature | v2::AnaphoraRef::ThatPermanent
                            ),
                            condition: None,
                            ..
                        }
                    ) && compiled.statics[..st_cur_idx]
                        .iter()
                        .any(|prev| matches!(prev, v2::StaticAbility::NextSpellModifier { .. })))
            {
                last_battlefield_static_ids.clear();
                continue;
            }
            if matches!(st, v2::StaticAbility::ActivateAugmentAsInstant) && card.layout == "augment"
            {
                augment_instant_speed = true;
                last_battlefield_static_ids.clear();
                continue;
            }
            if matches!(st, v2::StaticAbility::ContinuesUntilEndOfTurnIfLeaves) {
                if last_battlefield_static_ids.is_empty()
                    || last_battlefield_static_ids
                        .iter()
                        .any(|id| program.static_conditions.contains_key(id))
                {
                    return Err(LoweringError::Unsupported(
                        "v2:static-continues-until-eot-if-leaves",
                    ));
                }
                for id in last_battlefield_static_ids.drain(..) {
                    program.continues_until_eot_if_leaves.insert(id);
                }
                continue;
            }
            let prev_ids: BTreeSet<spellwake_engine::characteristics::StaticAbilityId> = program
                .continuous
                .as_deref()
                .into_iter()
                .chain(&program.additional_battlefield_abilities)
                .map(StaticContinuousAbility::id)
                .collect();
            let normalized = normalize_static_ability_v2(st);
            lower_static_into_program(&normalized, &mut program, &mut ctx)?;
            let added: Vec<(spellwake_engine::characteristics::StaticAbilityId, bool)> = program
                .continuous
                .as_deref()
                .into_iter()
                .chain(&program.additional_battlefield_abilities)
                .filter(|ability| !prev_ids.contains(&ability.id()))
                .map(|ability| {
                    (
                        ability.id(),
                        matches!(ability, StaticContinuousAbility::Battlefield { .. }),
                    )
                })
                .collect();
            if is_class && let Some(lvl) = current_static_class_level {
                let gate =
                    spellwake_engine::toolbox::ConditionExpr::source_class_level_at_least(lvl);
                for &(id, _) in &added {
                    let combined = match program.static_conditions.remove(&id) {
                        Some(prev) => {
                            spellwake_engine::toolbox::ConditionExpr::and(gate.clone(), prev)
                        }
                        None => gate.clone(),
                    };
                    program.static_conditions.insert(id, combined);
                }
            }
            if !added.is_empty() && added.iter().all(|&(_, is_bf)| is_bf) {
                last_battlefield_static_ids = added.into_iter().map(|(id, _)| id).collect();
            } else {
                last_battlefield_static_ids.clear();
            }
        }
    }

    oracle.advance(&mut program, None);

    // Fold card-level "If a spell cast this way would be put into your graveyard, exile it instead"
    // zone replacements directly onto an accompanying graveyard cast permission (CR 614.1, e.g.
    // Kess, Dissident Mage) so the replacement stays bound to that cast even if the source leaves
    // the battlefield and does not leak onto unrelated spells cast from outside hand.
    {
        let mut fold_indices: Vec<usize> = Vec::new();
        for (idx, zr) in program.zone_replacements.iter().enumerate() {
            let is_cast_this_way_gy_exile = zr.destination
                == spellwake_engine::program::PublicZoneDestination::Graveyard
                && zr.replace_with == spellwake_engine::program::PublicZoneDestination::Exile
                && zr.choice == spellwake_engine::program::ZoneReplacementChoice::Mandatory
                && matches!(
                    &zr.subject,
                    spellwake_engine::program::ZoneReplacementSubject::Matching { filter, .. }
                        if matches!(
                            &**filter,
                            spellwake_engine::program::ObjectFilter::Clause(c)
                                if c.flags.contains(
                                    spellwake_engine::program::ObjectFilterFlags::CAST_FROM_OUTSIDE_HAND
                                )
                        )
                );
            if !is_cast_this_way_gy_exile {
                continue;
            }
            let mut folded = false;
            for st in program
                .continuous
                .as_deref_mut()
                .into_iter()
                .chain(program.additional_battlefield_abilities.iter_mut())
            {
                if let StaticContinuousAbility::CastPermission { permission, .. } = st {
                    match permission {
                        spellwake_engine::characteristics::CastPermissionRule::ZoneCastExt(spec)
                            if spec.zones.contains(
                                &spellwake_engine::characteristics::CastPermissionZone::Graveyard,
                            ) =>
                        {
                            spec.exile_on_gy = true;
                            folded = true;
                        }
                        spellwake_engine::characteristics::CastPermissionRule::GraveyardMatching {
                            lands_allowed,
                            filter,
                            once_each_turn,
                        } => {
                            *permission =
                                spellwake_engine::characteristics::CastPermissionRule::ZoneCastExt(
                                    Box::new(
                                        spellwake_engine::characteristics::ZoneCastPermissionSpec {
                                            zones: vec![
                                                spellwake_engine::characteristics::CastPermissionZone::Graveyard,
                                            ],
                                            filter: filter.clone(),
                                            lands_allowed: *lands_allowed,
                                            once_each_turn: *once_each_turn,
                                            own_turn_only: false,
                                            without_paying_mana_cost: false,
                                            pay_life_equal_to_mv: false,
                                            spend_mana_as_any_color: false,
                                            linked_to_source: false,
                                            exiled_this_turn: false,
                                            additional_cost: None,
                                            max_mv: None,
                                            enters_tapped: false,
                                            entry_counter: None,
                                            grant_haste_eot: false,
                                            put_into_gy_this_turn_non_bf: false,
                                            milled_this_turn: false,
                                            from_library_this_turn: false,
                                            any_player: false,
                                            snow_mana_as_any_color: false,
                                            on_cast_trigger: None,
                                            alt_cost: spellwake_engine::characteristics::CastPermissionAltCost::None,
                                            enters_with_counter: None,
                                            exile_on_gy: true,
                                            exile_on_leave_battlefield: false,
                                            any_type: false,
                                            bound_zone_owner: false,
                                            any_zone_owner: false,
                                            plot_from_zone: false,
                                            grant_plot_equal_to_mana_cost: false,
                                            per_permanent_type_each_turn: false,
                                            exiled_with_source_named: None,
                                            granted_triggers: Vec::new(),
                                        },
                                    ),
                                );
                            folded = true;
                        }
                        _ => {}
                    }
                }
            }
            if folded {
                fold_indices.push(idx);
            }
        }
        for idx in fold_indices.into_iter().rev() {
            program.zone_replacements.remove(idx);
        }
    }

    // 5. Lower abilities (activated, triggered, loyalty, saga chapters, class levels, table rows).
    let mut current_class_level: Option<u8> = None;
    let mut table_rows: Vec<(u16, Option<u16>, bool, &v2::TableRowPayload)> = Vec::new();
    let mut die_table_rows_consumed = false;
    let die_keyword_rows: Vec<(u16, u16, &[v2::KeywordSpec])> = compiled
        .abilities
        .iter()
        .filter_map(|ab| match ab {
            v2::Ability::TableRow {
                min,
                max,
                open_ended: false,
                payload: v2::TableRowPayload::Face(subface),
            } if !subface.keywords.is_empty()
                && subface.abilities.is_empty()
                && subface.statics.is_empty()
                && subface.replacements.is_empty()
                && subface.spell_effects.is_empty() =>
            {
                Some((*min, max.unwrap_or(*min), subface.keywords.as_slice()))
            }
            _ => None,
        })
        .collect();
    let mut sticker_sheet = StickerSheetDef::default();
    let mut raw_dungeon_rooms: Vec<(String, Vec<String>, ExecutableBody)> = Vec::new();

    for (ab_idx, ab) in compiled.abilities.iter().enumerate() {
        oracle.advance(&mut program, compiled.ability_text.get(ab_idx));
        if consumed_delay_exile_ability == Some(ab_idx) {
            continue;
        }
        match ab {
            v2::Ability::Activated {
                cost,
                body,
                restrictions,
            } => {
                clear_ctx_body_state(&mut ctx);
                let mut fused_body = fuse_create_token_grant_ability(body);
                if !die_keyword_rows.is_empty()
                    && let Some(expanded) =
                        expand_other_die_result_table_grants(&fused_body, &die_keyword_rows)
                {
                    fused_body = expanded;
                    die_table_rows_consumed = true;
                }
                if let Some(lvl) = extract_class_level_up_level(&fused_body) {
                    lower_activated_ability(
                        cost,
                        &fused_body,
                        restrictions,
                        &mut program,
                        &mut ctx,
                    )?;
                    if is_class {
                        current_class_level = Some(lvl);
                    }
                    continue;
                }
                let prev_act_len = program.activated.len();
                lower_activated_ability(cost, &fused_body, restrictions, &mut program, &mut ctx)?;
                if body_moves_self_from_command_zone(&fused_body)
                    && !body_moves_self_from_graveyard(&fused_body)
                {
                    for added in &program.activated[prev_act_len..] {
                        let existing = program.activation_tables.restrictions.remove(&added.id);
                        program.activation_tables.restrictions.insert(
                            added.id,
                            combine_restrictions(
                                existing,
                                ActivationRestriction::OnlyFromCommandZone,
                            ),
                        );
                    }
                } else if body_moves_self_from_exile(&fused_body)
                    && !body_moves_self_from_graveyard(&fused_body)
                {
                    for added in &program.activated[prev_act_len..] {
                        let existing = program.activation_tables.restrictions.remove(&added.id);
                        program.activation_tables.restrictions.insert(
                            added.id,
                            combine_restrictions(existing, ActivationRestriction::OnlyFromExile),
                        );
                    }
                } else if body_moves_self_from_hand(&fused_body)
                    && !body_moves_self_from_graveyard(&fused_body)
                {
                    for added in &program.activated[prev_act_len..] {
                        if !added.source_cost.discards_source() && !added.source_cost.is_ninjutsu()
                        {
                            let existing = program.activation_tables.restrictions.remove(&added.id);
                            program.activation_tables.restrictions.insert(
                                added.id,
                                combine_restrictions(existing, ActivationRestriction::OnlyFromHand),
                            );
                        }
                    }
                }
                if is_class && let Some(lvl) = current_class_level {
                    for added in &program.activated[prev_act_len..] {
                        let existing = program.activation_tables.restrictions.remove(&added.id);
                        program.activation_tables.restrictions.insert(
                            added.id,
                            combine_restrictions(
                                existing,
                                ActivationRestriction::condition(spellwake_engine::toolbox::ConditionExpr::source_class_level_at_least(lvl)),
                            ),
                        );
                    }
                }
            }
            v2::Ability::Triggered { trigger, body } => {
                let mut fused_body = normalize_triggered_body_effects(trigger, body);
                if !die_keyword_rows.is_empty()
                    && let Some(expanded) =
                        expand_other_die_result_table_grants(&fused_body, &die_keyword_rows)
                {
                    fused_body = expanded;
                    die_table_rows_consumed = true;
                }
                if !is_spell && let Some(rule) = try_lower_triggered_mana_rule(trigger, &fused_body)
                {
                    program.mana.push(ManaAbility {
                        id: ctx.alloc_mana_id(),
                        output: ManaOutput::Triggered(rule),
                    });
                    continue;
                }
                if is_spell
                    && let Some((step, own_step_only, skip_current_turn, expires_end_of_turn)) =
                        extract_spell_delayed_step(trigger)
                {
                    clear_ctx_body_state(&mut ctx);
                    let engine_step = super::atoms::lower_step_target(step);
                    let sub_body = lower_effect_body(&fused_body, &mut ctx)?;
                    append_spell_delayed_instructions(
                        &mut program,
                        vec![Instruction::ScheduleDelayedStepTrigger {
                            step: engine_step,
                            own_step_only,
                            step_owner: None,
                            skip_current_turn,
                            expires_end_of_turn,
                            body: Box::new(sub_body),
                        }],
                    )?;
                    continue;
                }
                if is_spell
                    && is_spell_delayed_event_trigger(trigger)
                    && !body_moves_self_from_graveyard(body)
                    && !body_moves_self_from_graveyard(&fused_body)
                {
                    clear_ctx_body_state(&mut ctx);
                    let mut effective_trigger = trigger.clone();
                    let mut bind_target = false;
                    let mut once = false;
                    if let [v2::TriggerEvent::Dies { subject }] =
                        effective_trigger.events.as_mut_slice()
                    {
                        if let v2::SubjectRef::TargetObject {
                            filter,
                            count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
                            another: false,
                        } = &*subject
                        {
                            let replacement_filter = filter.clone();
                            let (bt, tc) = lower_subject_to_target(subject, &mut ctx)?;
                            if !target_is_object_like(&bt) {
                                return Err(LoweringError::Unsupported(
                                    "v2:spell:delayed-bind-target-kind",
                                ));
                            }
                            let ProgramKind::Spell(spell) = &mut program.kind else {
                                return Err(LoweringError::Unsupported(
                                    "v2:spell:delayed-not-spell",
                                ));
                            };
                            if spell.modes.is_some()
                                || *spell.body.target != BodyTarget::None
                                || program.conditional_cost.is_some()
                            {
                                return Err(LoweringError::Unsupported(
                                    "v2:spell:delayed-bind-target-conflict",
                                ));
                            }
                            *spell.body.target = bt;
                            if tc == v2::TargetCount::UpTo(1) {
                                spell.body = spell.body.clone().with_up_to_one_target();
                            }
                            *subject = v2::SubjectRef::Each(replacement_filter);
                            bind_target = true;
                            once = true;
                        } else if let v2::SubjectRef::Anaphora(
                            anaph @ (v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatObject
                            | v2::AnaphoraRef::ThatCard
                            | v2::AnaphoraRef::ThatToken
                            | v2::AnaphoraRef::ThatLand),
                        ) = &*subject
                        {
                            let anaph = *anaph;
                            let ProgramKind::Spell(spell) = &program.kind else {
                                return Err(LoweringError::Unsupported(
                                    "v2:spell:delayed-not-spell",
                                ));
                            };
                            let single_battlefield_target = spell.modes.is_none()
                                && matches!(
                                    *spell.body.target,
                                    BodyTarget::Object {
                                        zone: TargetZone::Battlefield,
                                        ..
                                    } | BodyTarget::AnyTarget(_)
                                )
                                && spell.body.permanent_target_bounds.is_none()
                                && spell.body.ordered_any_target_bounds().is_none()
                                && spell.body.permanent_target_bounds().is_none_or(|b| {
                                    b == (0, 1) && spell.body.is_up_to_one_target()
                                })
                                && !spell.body.has_x_target_count()
                                && !spell.body.has_up_to_x_target_count()
                                && !spell.body.instructions.iter().any(|ins| {
                                    matches!(
                                        ins,
                                        Instruction::CreateTokens { .. } | Instruction::ZoneOp(_)
                                    )
                                });
                            if !single_battlefield_target
                                || matches!(
                                    anaph,
                                    v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::ThatToken
                                )
                            {
                                return Err(LoweringError::Unsupported(
                                    "v2:spell:delayed-dies-anaphora-subject",
                                ));
                            }
                            let replacement_filter = match anaph {
                                v2::AnaphoraRef::ThatCreature => v2::ObjectFilter {
                                    all_types:
                                        spellwake_oracle_compiler::ast::CardTypeMask::CREATURE,
                                    ..Default::default()
                                },
                                v2::AnaphoraRef::ThatLand => v2::ObjectFilter {
                                    all_types: spellwake_oracle_compiler::ast::CardTypeMask::LAND,
                                    ..Default::default()
                                },
                                _ => v2::ObjectFilter {
                                    any_permanent: true,
                                    ..Default::default()
                                },
                            };
                            *subject = v2::SubjectRef::Each(Box::new(replacement_filter));
                            bind_target = true;
                            once = true;
                        }
                    }
                    let lowered =
                        lower_triggered_ability(&effective_trigger, &fused_body, false, &mut ctx)?;
                    let instrs = lowered
                        .into_iter()
                        .map(|ta| Instruction::ScheduleDelayedEventTrigger {
                            trigger: Box::new(ta.condition),
                            extra_triggers: Vec::new(),
                            grouping: ta.grouping,
                            body: Box::new(ta.body),
                            expires: ResolvedDuration::UntilEndOfTurn,
                            once,
                            bind_target,
                            bind_player_target: false,
                            bind_objects: None,
                            bind_env_objects: Vec::new(),
                        })
                        .collect();
                    append_spell_delayed_instructions(&mut program, instrs)?;
                    continue;
                }
                if is_spell {
                    clear_ctx_body_state(&mut ctx);
                }
                let is_attachment = program
                    .permanent()
                    .and_then(|p| p.attachment.as_ref())
                    .is_some()
                    || compiled
                        .keywords
                        .iter()
                        .any(|k| matches!(k.kind, v2::KeywordKind::Bestow));
                // Resolve linked "When you cast that spell, ..." triggers paired with a permanent
                // `NextSpellModifier` (e.g. "The first spell you cast during each of your turns
                // has assist. When you cast that spell, ..."): inherit the modifier's spell filter,
                // first-spell ordinal, and own-turn condition.
                let linked_next_spell_trigger: Option<v2::TriggerSpec> = if !is_spell
                    && let [
                        v2::TriggerEvent::SpellCast {
                            caster: v2::PlayerRef::You,
                            spell: Some(spell_flt),
                            from_outside_hand: false,
                        },
                    ] = trigger.events.as_slice()
                    && spell_flt.predicates.len() == 1
                    && matches!(
                        spell_flt.predicates[0],
                        v2::FilterPredicate::AmongPriorCards
                    )
                    && let Some(v2::StaticAbility::NextSpellModifier {
                        filter: mod_flt,
                        effect: mod_eff,
                    }) = compiled.statics.iter().find(|st| {
                        matches!(
                            st,
                            v2::StaticAbility::NextSpellModifier { filter, .. }
                                if filter.controller
                                    == Some(spellwake_oracle_compiler::ast::ControllerRelation::You)
                        )
                    }) {
                    let mut rewritten_flt = mod_flt.clone();
                    rewritten_flt.controller = None;
                    rewritten_flt
                        .predicates
                        .push(v2::FilterPredicate::NthSpellCastThisTurn(1));
                    let own_turn_only = matches!(
                        mod_eff.as_ref(),
                        v2::StaticAbility::GrantKeywords {
                            condition: Some(v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)),
                            ..
                        } | v2::StaticAbility::CostModifier {
                            condition: Some(v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)),
                            ..
                        } | v2::StaticAbility::RuleRestriction {
                            condition: Some(v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)),
                            ..
                        } | v2::StaticAbility::ZoneCastPermission {
                            condition: Some(v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)),
                            ..
                        }
                    );
                    let mut rewritten_if = trigger.intervening_if.clone();
                    if own_turn_only {
                        let turn_cond = v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn);
                        rewritten_if = Some(match rewritten_if {
                            Some(prev) => {
                                v2::ConditionExpr::And(Box::new(prev), Box::new(turn_cond))
                            }
                            None => turn_cond,
                        });
                    }
                    Some(v2::TriggerSpec {
                        events: vec![v2::TriggerEvent::SpellCast {
                            caster: v2::PlayerRef::You,
                            spell: Some(rewritten_flt),
                            from_outside_hand: false,
                        }],
                        intervening_if: rewritten_if,
                        trigger_time_cond: trigger.trigger_time_cond.clone(),
                    })
                } else {
                    None
                };
                let effective_trigger = linked_next_spell_trigger.as_ref().unwrap_or(trigger);
                let prev_listed = ctx.listed_control_filters.take();
                ctx.listed_control_filters = effective_trigger
                    .intervening_if
                    .as_ref()
                    .and_then(|cond| extract_listed_control_filters(cond, &mut ctx));
                let lowered_res = lower_triggered_ability(
                    effective_trigger,
                    &fused_body,
                    is_attachment,
                    &mut ctx,
                );
                ctx.listed_control_filters = prev_listed;
                let mut lowered = lowered_res?;
                // On an instant/sorcery spell, "When you discard this card, ..." is lowered from
                // `PlayerAction { You, CardDiscarded }` into a self-matching discard trigger active
                // across zones (e.g. Edgar's Awakening).
                if is_spell
                    && matches!(
                        trigger.events.as_slice(),
                        [v2::TriggerEvent::PlayerAction {
                            player: v2::PlayerRef::You,
                            action: v2::PlayerTriggerKind::CardDiscarded,
                        }]
                    )
                {
                    for tr in &mut lowered {
                        if matches!(
                            *tr.condition.event,
                            TriggerEvent::PlayerAction {
                                action: spellwake_engine::program::PlayerTriggerAction::Discarded,
                                ..
                            }
                        ) {
                            *tr.condition.event = TriggerEvent::PlayerAction {
                                player: PlayerRelation::Controller,
                                action:
                                    spellwake_engine::program::PlayerTriggerAction::DiscardedMatching(
                                        ObjectFilter::self_object(),
                                    ),
                            };
                            tr.condition.zone = TriggerZone::Any;
                        }
                    }
                }
                if trigger
                    .intervening_if
                    .as_ref()
                    .is_some_and(cond_requires_self_in_graveyard)
                    || body_grants_self_graveyard_cast(body)
                {
                    for tr in &mut lowered {
                        let watches_attached = matches!(
                            &*tr.condition.event,
                            TriggerEvent::Dies {
                                subject: ObjectFilter::Clause(c),
                                ..
                            } if c.source_relation == SourceRelation::AttachedToSelf
                        );
                        if !watches_attached && tr.condition.zone == TriggerZone::Battlefield {
                            tr.condition.zone = TriggerZone::Graveyard;
                        }
                    }
                }
                if program.card_types.contains(&CardType::Conspiracy)
                    || program.card_types.contains(&CardType::Plane)
                    || program.card_types.contains(&CardType::Phenomenon)
                    || program.card_types.contains(&CardType::Scheme)
                {
                    for tr in &mut lowered {
                        if tr.condition.zone == TriggerZone::Battlefield {
                            tr.condition.zone = TriggerZone::CommandZone;
                        }
                    }
                }
                if is_class && let Some(lvl) = current_class_level {
                    let gate =
                        spellwake_engine::toolbox::ConditionExpr::source_class_level_at_least(lvl);
                    for tr in &mut lowered {
                        let is_level_reached = matches!(
                            *tr.condition.event,
                            TriggerEvent::StatusChanged {
                                kind: StatusTriggerKind::ClassLevelReached(_),
                                ..
                            }
                        );
                        if !is_level_reached {
                            tr.condition.intervening_if = match tr.condition.intervening_if.take() {
                                Some(existing) => {
                                    Some(spellwake_engine::toolbox::ConditionExpr::and(
                                        gate.clone(),
                                        existing,
                                    ))
                                }
                                None => Some(gate.clone()),
                            };
                        }
                    }
                }
                program.triggered.extend(lowered);
            }
            v2::Ability::Loyalty { delta, body } => {
                let fused_body = fuse_create_token_grant_ability(body);
                lower_loyalty_ability(*delta, &fused_body, &mut program, &mut ctx)?;
            }
            v2::Ability::SagaChapter { chapters, body } => {
                let fused_body = fuse_create_token_grant_ability(body);
                lower_saga_chapter_ability(chapters, &fused_body, &mut program, &mut ctx)?;
            }
            v2::Ability::TableRow {
                min,
                max,
                open_ended,
                payload,
            } => {
                table_rows.push((*min, *max, *open_ended, payload));
            }
            v2::Ability::StickerRow {
                ticket_cost,
                payload,
            } => {
                if program.card_types != BTreeSet::from([CardType::Stickers]) {
                    return Err(LoweringError::Unsupported("v2:ability:sticker-row"));
                }
                match payload {
                    v2::StickerPayload::BasePt(power, toughness) => {
                        sticker_sheet.pt_rows.push(StickerPtRow {
                            ticket_cost: *ticket_cost,
                            power: *power,
                            toughness: *toughness,
                        });
                    }
                    v2::StickerPayload::Face(subface) => {
                        let (mut granted, activated_restricted) =
                            lower_granted_face_inner(subface, &mut ctx, true, true)?;
                        if !granted.static_conditions.is_empty() {
                            return Err(LoweringError::Unsupported(
                                "v2:granted:auxiliary-program-state",
                            ));
                        }
                        if !granted.zone_replacements.is_empty() {
                            return Err(LoweringError::Unsupported("v2:granted:replacements"));
                        }
                        if !granted.mana.is_empty() {
                            let parts = granted
                                .mana
                                .into_iter()
                                .map(|ma| StaticPart::GrantMana(Box::new(ma.output)))
                                .collect();
                            granted.statics.push(StaticContinuousAbility::Battlefield {
                                id: ctx.alloc_static_id(),
                                selector: PermanentSelector {
                                    controller: ControllerSelector::SourceItself,
                                    ..PermanentSelector::default()
                                },
                                parts: StaticParts(parts),
                            });
                        }
                        if !activated_restricted.is_empty() {
                            let parts = activated_restricted
                                .into_iter()
                                .map(|mut entry| {
                                    entry.ability.id = ActivatedAbilityId(0);
                                    StaticPart::GrantActivatedRestricted {
                                        ability: Box::new(entry.ability),
                                        restriction: entry.restriction.map(Box::new),
                                        extra_costs: entry.extra_costs,
                                        hybrid_symbols: entry.hybrid_symbols,
                                        cost_reduction: entry.cost_reduction.map(Box::new),
                                    }
                                })
                                .collect();
                            granted.statics.push(StaticContinuousAbility::Battlefield {
                                id: ctx.alloc_static_id(),
                                selector: PermanentSelector {
                                    controller: ControllerSelector::SourceItself,
                                    ..PermanentSelector::default()
                                },
                                parts: StaticParts(parts),
                            });
                        }
                        sticker_sheet.ability_rows.push(StickerAbilityRow {
                            ticket_cost: *ticket_cost,
                            keywords: granted.keywords,
                            activated: granted.activated,
                            triggered: granted.triggered,
                            continuous: granted.statics,
                            graveyard_self_cast: granted.graveyard_self_cast,
                        });
                    }
                }
            }
            v2::Ability::CaseSolveCondition(cond) => {
                lower_case_solve_condition(cond, &mut program, &mut ctx)?;
            }
            v2::Ability::CaseSolved(subface) => {
                lower_status_gated_subface(
                    subface,
                    spellwake_engine::toolbox::ConditionExpr::source_is_solved(),
                    "v2:ability:case-solve",
                    "v2:ability:case-solved-ungated",
                    &mut program,
                    &mut ctx,
                )?;
            }
            v2::Ability::InfinityHarnessed(subface) => {
                lower_status_gated_subface(
                    subface,
                    spellwake_engine::toolbox::ConditionExpr::source_is_harnessed(),
                    "v2:ability:infinity-harnessed",
                    "v2:ability:infinity-harnessed-ungated",
                    &mut program,
                    &mut ctx,
                )?;
            }
            v2::Ability::DungeonRoom {
                name,
                leads_to,
                body,
            } => {
                if program.card_types != BTreeSet::from([CardType::Dungeon]) {
                    return Err(LoweringError::Unsupported("v2:ability:dungeon-room"));
                }
                if name.trim().is_empty() {
                    return Err(LoweringError::Unsupported("v2:ability:dungeon-room"));
                }
                clear_ctx_body_state(&mut ctx);
                let fused_body = fuse_create_token_grant_ability(body);
                let exec_body = lower_triggered_body(&fused_body, None, &mut ctx)?;
                raw_dungeon_rooms.push((name.clone(), leads_to.clone(), exec_body));
            }
            v2::Ability::AugmentTriggerHeader(trigger) => {
                if card.layout != "augment" || augment_header.is_some() {
                    return Err(LoweringError::Unsupported("v2:ability:augment-header"));
                }
                clear_ctx_body_state(&mut ctx);
                let (specs, grouping, intervening_if) = lower_trigger_events(trigger, &mut ctx)?;
                if specs.is_empty() {
                    return Err(LoweringError::Unsupported("v2:ability:augment-header"));
                }
                augment_header = Some(AugmentHeader::Trigger {
                    specs,
                    grouping,
                    intervening_if: intervening_if.map(Box::new),
                });
            }
            v2::Ability::AugmentActivatedHeader(cost) => {
                if card.layout != "augment" || augment_header.is_some() {
                    return Err(LoweringError::Unsupported("v2:ability:augment-header"));
                }
                clear_ctx_body_state(&mut ctx);
                let (mana_cost, source_cost, hybrid_symbols, extra_costs) =
                    lower_activation_cost_parts(cost, false, &mut ctx)?;
                augment_header = Some(AugmentHeader::Activated {
                    mana_cost,
                    source_cost: Box::new(source_cost),
                    hybrid_symbols,
                    extra_costs,
                });
            }
        }
    }

    oracle.advance(&mut program, None);

    if let ProgramKind::Spell(spell) = &mut program.kind
        && spell.modes.is_none()
        && spell.body.instructions.is_empty()
    {
        let has_self_cast_trigger = program.triggered.iter().any(|t| {
            matches!(
                *t.condition.event,
                TriggerEvent::SpellCast {
                    self_cast: true,
                    ..
                }
            )
        });
        if has_self_cast_trigger || !program.activated.is_empty() {
            spell.body =
                ExecutableBody::new(BodyTarget::None, vec![Instruction::Jump { destination: 1 }]);
        } else {
            return Err(LoweringError::Unsupported("v2:spell:empty-effects"));
        }
    }

    if !sticker_sheet.ability_rows.is_empty() || !sticker_sheet.pt_rows.is_empty() {
        program.sticker_sheet = Some(Box::new(sticker_sheet));
    }

    if !raw_dungeon_rooms.is_empty() {
        if raw_dungeon_rooms.len() > usize::from(u8::MAX) {
            return Err(LoweringError::Unsupported("v2:ability:dungeon-room"));
        }
        let mut room_index_by_name: std::collections::BTreeMap<String, u8> =
            std::collections::BTreeMap::new();
        for (idx, (room_name, _, _)) in raw_dungeon_rooms.iter().enumerate() {
            let key = room_name.trim().to_ascii_lowercase();
            let idx_u8 = u8::try_from(idx)
                .map_err(|_| LoweringError::Unsupported("v2:ability:dungeon-room"))?;
            if room_index_by_name.insert(key, idx_u8).is_some() {
                return Err(LoweringError::Unsupported("v2:ability:dungeon-room"));
            }
        }
        let mut rooms = Vec::with_capacity(raw_dungeon_rooms.len());
        for (room_name, leads_to, body) in raw_dungeon_rooms {
            let mut exits = Vec::with_capacity(leads_to.len());
            for next_name in leads_to {
                let key = next_name.trim().to_ascii_lowercase();
                let Some(&target_idx) = room_index_by_name.get(&key) else {
                    return Err(LoweringError::Unsupported("v2:ability:dungeon-room-link"));
                };
                exits.push(target_idx);
            }
            rooms.push(DungeonRoomDef {
                name: room_name,
                exits,
                body,
            });
        }
        program.dungeon = Some(Box::new(DungeonDef { rooms }));
    }

    if !table_rows.is_empty() && !die_table_rows_consumed {
        let has_station = compiled
            .keywords
            .iter()
            .any(|k| k.kind == v2::KeywordKind::Station);
        let has_level_up = compiled
            .keywords
            .iter()
            .any(|k| k.kind == v2::KeywordKind::LevelUp);
        if has_level_up
            && table_rows
                .iter()
                .all(|(_, _, _, payload)| matches!(payload, v2::TableRowPayload::Face(_)))
        {
            lower_leveler_table_rows(&table_rows, &mut program, &mut ctx)?;
        } else if has_station
            && table_rows.iter().all(|(min, max, open_ended, payload)| {
                *min > 0
                    && max.is_none()
                    && *open_ended
                    && matches!(payload, v2::TableRowPayload::Face(_))
            })
        {
            lower_station_table_rows(&table_rows, &mut program, &mut ctx)?;
        } else if table_rows
            .iter()
            .all(|(_, _, _, payload)| matches!(payload, v2::TableRowPayload::Effects(_)))
            || (ctx.pending_die_table_search.is_some()
                && table_rows
                    .iter()
                    .all(|(_, _, _, payload)| matches!(payload, v2::TableRowPayload::Filter(_))))
        {
            lower_die_roll_table_rows(&table_rows, &mut program, &mut ctx)?;
        } else {
            return Err(LoweringError::Unsupported("v2:ability:table-row"));
        }
    }
    if ctx.pending_die_table_dispatch || ctx.pending_die_table_search.is_some() {
        return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
    }
    if ctx.has_skip_upkeep_dice_rolls {
        for trig in &mut program.triggered {
            if matches!(
                *trig.condition.event,
                spellwake_engine::program::TriggerEvent::StepBegan {
                    step: spellwake_engine::turn::Step::Upkeep,
                    ..
                }
            ) {
                let end_dest = trig.body.instructions.len() + 1;
                let guard = Instruction::BranchCondition {
                    condition: Box::new(spellwake_engine::toolbox::ConditionExpr::compare(
                        EngineValueExpr::StateTrackInt(Box::new(
                            spellwake_engine::toolbox::StateTrackKeySpec {
                                scope: spellwake_engine::toolbox::StateTrackScope::Object(
                                    Box::new(spellwake_engine::toolbox::ObjectQuery::Source),
                                ),
                                name: "skip_upkeep_dice_rolls".to_owned(),
                            },
                        )),
                        spellwake_engine::program::Comparison::Equal,
                        EngineValueExpr::literal(0),
                    )),
                    destination: end_dest,
                };
                // Shift existing jump/branch destinations by +1 before inserting the guard at 0.
                for ins in &mut trig.body.instructions {
                    match ins {
                        Instruction::Jump { destination }
                        | Instruction::BranchCondition { destination, .. } => {
                            *destination += 1;
                        }
                        _ => {}
                    }
                }
                trig.body.instructions.insert(0, guard);
            }
        }
    }

    // 6. Wire post-lowering Saga Read Ahead and Prototype hooks.
    if has_read_ahead {
        let final_chapter = program
            .triggered
            .iter()
            .filter_map(|t| match *t.condition.event {
                spellwake_engine::program::TriggerEvent::CountersChanged {
                    kind: CounterTriggerKind::SagaChapter(n),
                    ..
                } => Some(n),
                _ => None,
            })
            .max()
            .ok_or(LoweringError::Unsupported("v2:saga:read-ahead-no-chapters"))?;
        if let ProgramKind::Permanent(def) = &mut program.kind
            && def
                .entry_tap
                .replace(EntryTap::ReadAhead { final_chapter })
                .is_some()
        {
            return Err(LoweringError::Unsupported("v2:saga:duplicate-entry-tap"));
        }
    }

    // Refine generic entry-chosen-color lands (Thriving lands / Baldur's Gate Gates) to exclude
    // the fixed mana color produced alongside the chosen color, matching Program::validate.
    if let ProgramKind::Permanent(def) = &mut program.kind
        && let Some(entry_tap) = def.entry_tap
        && matches!(
            entry_tap,
            EntryTap::AlwaysChooseColor | EntryTap::ChooseColor
        )
    {
        let mut fixed_colors = program
            .mana
            .iter()
            .filter_map(|ability| ability.output.entry_chosen_fixed_color());
        if let Some(first) = fixed_colors.next()
            && first != ManaType::Colourless
            && fixed_colors.all(|c| c == first)
        {
            def.entry_tap = Some(match entry_tap {
                EntryTap::AlwaysChooseColor => EntryTap::AlwaysChooseColorExcept(first),
                EntryTap::ChooseColor => EntryTap::ChooseColorExcept(first),
                _ => entry_tap,
            });
        }
    }

    promote_modal_reflexive_triggers_in_program(&mut program);

    if let Some((proto_cost, proto_x, proto_hybrids, proto_pt)) = prototype_spec {
        let mut proto = program.clone();
        proto.prototype = None;
        proto.x_mana_symbols = proto_x;
        proto.hybrid_symbols = proto_hybrids;
        if let ProgramKind::Permanent(def) = &mut proto.kind {
            def.casting_cost = Some(proto_cost);
            def.printed_pt = Some(proto_pt);
        } else {
            return Err(LoweringError::Unsupported("v2:kw:prototype-non-permanent"));
        }
        program.prototype = Some(Box::new(proto));
    }

    if card.layout == "augment" {
        let cost = augment_cost.ok_or(LoweringError::Unsupported("v2:ability:augment-missing"))?;
        let header =
            augment_header.ok_or(LoweringError::Unsupported("v2:ability:augment-header"))?;
        let (power_delta, toughness_delta) =
            match program.permanent().and_then(|def| def.printed_pt.as_ref()) {
                Some(PrintedPowerToughness {
                    power: PrintedStat::Number(p),
                    toughness: PrintedStat::Number(t),
                }) => (p.clone(), t.clone()),
                _ => return Err(LoweringError::InvalidMetadata("v2:meta:bad-pt")),
            };
        program.augment = Some(Box::new(AugmentDef {
            cost,
            power_delta,
            toughness_delta,
            header,
            instant_speed: augment_instant_speed,
        }));
        program
            .printed_keywords
            .insert(spellwake_engine::characteristics::KeywordAbility::Augment);
    }

    Ok(program)
}

/// Strictly compile and lower a single-face or multi-face card via `v2` into a validated
/// [`Program`], returning `None` on any error.
#[must_use]
pub fn compile_v2(card: &InventoryCard, vocab: &CreatureTypeVocabulary) -> Option<Program> {
    compile_v2_with_reason(card, vocab).ok()
}

/// Strictly compile and lower a card via `v2` without external inventory metadata (no
/// source-verified planeswalker loyalty, battle defense, or back-face color indicators).
pub fn compile_v2_with_reason(
    card: &InventoryCard,
    vocab: &CreatureTypeVocabulary,
) -> LowerResult<Program> {
    compile_v2_with_inventory(card, None, vocab, false)
}

/// Strictly compile and lower a card via `v2`, optionally consulting `inventory` for
/// source-authenticated planeswalker loyalty, battle defense, and back-face color indicators.
fn filter_reads_linked_exile(f: &spellwake_engine::program::ObjectFilter) -> bool {
    f.any_clause(|c| {
        c.flags
            .contains(spellwake_engine::program::ObjectFilterFlags::EXILED_WITH_SELF)
    })
}

fn target_reads_linked_exile(t: &spellwake_engine::program::BodyTarget) -> bool {
    use spellwake_engine::program::{BodyTarget, SingleTargetKind};
    match t {
        BodyTarget::Object { filter, .. } => filter_reads_linked_exile(filter),
        BodyTarget::SpellOrPermanent { permanent, .. } => filter_reads_linked_exile(permanent),
        BodyTarget::MultiTarget(spec) => spec.slots.iter().any(|slot| match &slot.kind {
            SingleTargetKind::Object { filter, .. } => filter_reads_linked_exile(filter),
            SingleTargetKind::SpellOrPermanent { permanent, .. } => {
                filter_reads_linked_exile(permanent)
            }
            _ => false,
        }),
        _ => false,
    }
}

fn body_reads_linked_exile(body: &spellwake_engine::program::ExecutableBody) -> bool {
    target_reads_linked_exile(&body.target) || instructions_read_linked_exile(&body.instructions)
}

fn query_reads_linked_exile(q: &ObjectQuery) -> bool {
    match q {
        ObjectQuery::LinkedExile { .. } => true,
        ObjectQuery::ZoneScan { filter, .. } => filter_reads_linked_exile(filter),
        ObjectQuery::Union(parts) => parts.iter().any(query_reads_linked_exile),
        ObjectQuery::Difference(a, b) | ObjectQuery::Intersect(a, b) => {
            query_reads_linked_exile(a) || query_reads_linked_exile(b)
        }
        ObjectQuery::Filtered { source, filter } => {
            filter_reads_linked_exile(filter) || query_reads_linked_exile(source)
        }
        ObjectQuery::Take { source, .. } => query_reads_linked_exile(source),
        _ => false,
    }
}

fn instructions_read_linked_exile(insns: &[Instruction]) -> bool {
    insns.iter().any(|ins| match ins {
        Instruction::ZoneOp(spec) => query_reads_linked_exile(&spec.source),
        Instruction::MutateObject(spec) => query_reads_linked_exile(&spec.source),
        Instruction::PromptChoice(spec) => match &spec.domain {
            spellwake_engine::toolbox::PromptDomain::Objects { query, .. }
            | spellwake_engine::toolbox::PromptDomain::Partition { query, .. } => {
                query_reads_linked_exile(query)
            }
            _ => spec
                .option_branches
                .iter()
                .any(|b| instructions_read_linked_exile(&b.instructions)),
        },
        Instruction::ApplyContinuous(spec) => {
            spec.selector.as_ref().is_some_and(query_reads_linked_exile)
                || match &spec.payload {
                    spellwake_engine::toolbox::ContinuousPayload::BecomeCopy { donor, .. } => {
                        query_reads_linked_exile(donor)
                    }
                    _ => false,
                }
        }
        Instruction::RepeatLoop(spec) => instructions_read_linked_exile(&spec.body.instructions),
        Instruction::ForEach { query, body, .. } => {
            query_reads_linked_exile(query) || instructions_read_linked_exile(&body.instructions)
        }
        Instruction::ForEachPlayerQuery { body, .. }
        | Instruction::EmitReflexiveTrigger { body }
        | Instruction::FixedTargetClause(body) => {
            instructions_read_linked_exile(&body.instructions)
        }
        Instruction::ScheduleDelayedStepTrigger { body, .. }
        | Instruction::ScheduleDelayedEventTrigger { body, .. } => {
            instructions_read_linked_exile(&body.instructions)
        }
        Instruction::StackOp(spec) => match &spec.op {
            spellwake_engine::toolbox::StackOpKind::ImmediateCast(ic) => {
                query_reads_linked_exile(&ic.query)
            }
            _ => false,
        },
        Instruction::MutatePlayer(spec) => match &spec.op {
            spellwake_engine::toolbox::PlayerMutation::OfferAnyPlayer {
                cost_body,
                paid_body,
                declined_body,
            } => {
                instructions_read_linked_exile(&cost_body.instructions)
                    || instructions_read_linked_exile(&paid_body.instructions)
                    || declined_body
                        .as_ref()
                        .is_some_and(|b| instructions_read_linked_exile(&b.instructions))
            }
            spellwake_engine::toolbox::PlayerMutation::RandomEvent(
                spellwake_engine::toolbox::RandomEventOp::RollDie { bands, .. },
            ) => bands
                .iter()
                .any(|b| instructions_read_linked_exile(&b.body.instructions)),
            spellwake_engine::toolbox::PlayerMutation::RandomEvent(
                spellwake_engine::toolbox::RandomEventOp::FlipCoins {
                    win_body,
                    lose_body,
                    ..
                },
            ) => {
                win_body
                    .as_deref()
                    .is_some_and(|b| instructions_read_linked_exile(&b.instructions))
                    || lose_body
                        .as_deref()
                        .is_some_and(|b| instructions_read_linked_exile(&b.instructions))
            }
            _ => false,
        },
        _ => false,
    })
}

fn static_ability_reads_linked_exile(s: &StaticContinuousAbility) -> bool {
    match s {
        StaticContinuousAbility::CastPermission { permission, .. } => matches!(
            permission,
            spellwake_engine::characteristics::CastPermissionRule::LookAtSourceExiledCards
                | spellwake_engine::characteristics::CastPermissionRule::ExileMatching {
                    linked_to_source: true,
                    ..
                }
        ),
        StaticContinuousAbility::Modifier { rule, .. } => matches!(
            rule,
            spellwake_engine::characteristics::StaticModifierRule::HasTextBoxOfExiledWithSelf(_)
        ),
        StaticContinuousAbility::DrawRule { rule, .. } => matches!(
            rule,
            spellwake_engine::characteristics::StaticDrawRule::DrawFromExiledPile { .. }
        ),
        StaticContinuousAbility::Battlefield { parts, .. } => parts.0.iter().any(|p| match p {
            spellwake_engine::characteristics::StaticPart::InheritExiledCreatureAbilities => true,
            spellwake_engine::characteristics::StaticPart::Abilities(ab) => ab
                .granted_triggers
                .iter()
                .any(|t| instructions_read_linked_exile(&t.body.instructions)),
            spellwake_engine::characteristics::StaticPart::GrantTrigger(tr) => {
                instructions_read_linked_exile(&tr.body.instructions)
            }
            spellwake_engine::characteristics::StaticPart::GrantActivated(ab) => {
                instructions_read_linked_exile(&ab.body.instructions)
            }
            spellwake_engine::characteristics::StaticPart::GrantActivatedRestricted {
                ability,
                ..
            } => instructions_read_linked_exile(&ability.body.instructions),
            _ => false,
        }),
        _ => false,
    }
}

fn program_reads_linked_exile(program: &Program) -> bool {
    if let ProgramKind::Spell(spell) = &program.kind
        && body_reads_linked_exile(&spell.body)
    {
        return true;
    }
    if let ProgramKind::Permanent(perm) = &program.kind
        && perm
            .as_enters_body
            .as_deref()
            .is_some_and(|b| body_reads_linked_exile(&b.body))
    {
        return true;
    }
    if program
        .continuous
        .as_deref()
        .into_iter()
        .chain(&program.additional_battlefield_abilities)
        .any(static_ability_reads_linked_exile)
    {
        return true;
    }
    if program
        .triggered
        .iter()
        .any(|t| body_reads_linked_exile(&t.body))
        || program
            .activated
            .iter()
            .any(|a| body_reads_linked_exile(&a.body))
    {
        return true;
    }
    for sub in [
        program.transform_back.as_deref(),
        program.nightbound_back.as_deref(),
        program.modal_back.as_deref(),
        program.flip_back.as_deref(),
        program.auxiliary_back.as_deref(),
        program.siege_back.as_deref(),
        program.disturb.as_deref().map(|d| &d.back),
    ]
    .into_iter()
    .flatten()
    {
        if program_reads_linked_exile(sub) {
            return true;
        }
    }
    false
}

fn instructions_have_linked_exile_write(insns: &[Instruction]) -> bool {
    insns.iter().any(|ins| match ins {
        Instruction::ZoneOp(spec) => matches!(
            spec.destination,
            spellwake_engine::toolbox::ZoneDest::Exile {
                link_to_source: true,
                ..
            }
        ),
        Instruction::RepeatLoop(spec) => {
            instructions_have_linked_exile_write(&spec.body.instructions)
        }
        Instruction::ForEach { body, .. }
        | Instruction::ForEachPlayerQuery { body, .. }
        | Instruction::EmitReflexiveTrigger { body }
        | Instruction::FixedTargetClause(body)
        | Instruction::ScheduleDelayedStepTrigger { body, .. }
        | Instruction::ScheduleDelayedEventTrigger { body, .. } => {
            instructions_have_linked_exile_write(&body.instructions)
        }
        Instruction::PromptChoice(spec) => spec
            .option_branches
            .iter()
            .any(|b| instructions_have_linked_exile_write(&b.instructions)),
        _ => false,
    })
}

fn program_has_linked_exile_write(program: &Program) -> bool {
    if let ProgramKind::Spell(spell) = &program.kind
        && instructions_have_linked_exile_write(&spell.body.instructions)
    {
        return true;
    }
    if let ProgramKind::Permanent(perm) = &program.kind
        && perm
            .as_enters_body
            .as_deref()
            .is_some_and(|b| instructions_have_linked_exile_write(&b.body.instructions))
    {
        return true;
    }
    if program
        .triggered
        .iter()
        .any(|t| instructions_have_linked_exile_write(&t.body.instructions))
        || program
            .activated
            .iter()
            .any(|a| instructions_have_linked_exile_write(&a.body.instructions))
    {
        return true;
    }
    for sub in [
        program.transform_back.as_deref(),
        program.nightbound_back.as_deref(),
        program.modal_back.as_deref(),
        program.flip_back.as_deref(),
        program.auxiliary_back.as_deref(),
        program.siege_back.as_deref(),
        program.disturb.as_deref().map(|d| &d.back),
    ]
    .into_iter()
    .flatten()
    {
        if program_has_linked_exile_write(sub) {
            return true;
        }
    }
    false
}

fn mark_exiles_linked_in_instructions(insns: &mut [Instruction]) {
    for ins in insns {
        match ins {
            Instruction::ZoneOp(spec) => {
                if let spellwake_engine::toolbox::ZoneDest::Exile { link_to_source, .. } =
                    &mut spec.destination
                {
                    *link_to_source = true;
                }
            }
            Instruction::RepeatLoop(spec) => {
                mark_exiles_linked_in_instructions(&mut spec.body.instructions);
            }
            Instruction::ForEach { body, .. }
            | Instruction::ForEachPlayerQuery { body, .. }
            | Instruction::EmitReflexiveTrigger { body }
            | Instruction::FixedTargetClause(body)
            | Instruction::ScheduleDelayedStepTrigger { body, .. }
            | Instruction::ScheduleDelayedEventTrigger { body, .. } => {
                mark_exiles_linked_in_instructions(&mut body.instructions);
            }
            Instruction::PromptChoice(spec) => {
                for b in &mut spec.option_branches {
                    mark_exiles_linked_in_instructions(&mut b.instructions);
                }
            }
            Instruction::MutatePlayer(spec) => match &mut spec.op {
                spellwake_engine::toolbox::PlayerMutation::OfferAnyPlayer {
                    cost_body,
                    paid_body,
                    declined_body,
                } => {
                    mark_exiles_linked_in_instructions(&mut cost_body.instructions);
                    mark_exiles_linked_in_instructions(&mut paid_body.instructions);
                    if let Some(b) = declined_body.as_mut() {
                        mark_exiles_linked_in_instructions(&mut b.instructions);
                    }
                }
                spellwake_engine::toolbox::PlayerMutation::RandomEvent(
                    spellwake_engine::toolbox::RandomEventOp::RollDie { bands, .. },
                ) => {
                    for b in bands {
                        mark_exiles_linked_in_instructions(&mut b.body.instructions);
                    }
                }
                spellwake_engine::toolbox::PlayerMutation::RandomEvent(
                    spellwake_engine::toolbox::RandomEventOp::FlipCoins {
                        win_body,
                        lose_body,
                        ..
                    },
                ) => {
                    if let Some(b) = win_body.as_deref_mut() {
                        mark_exiles_linked_in_instructions(&mut b.instructions);
                    }
                    if let Some(b) = lose_body.as_deref_mut() {
                        mark_exiles_linked_in_instructions(&mut b.instructions);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
}

fn mark_exiles_linked_in_program(program: &mut Program) {
    if let ProgramKind::Spell(spell) = &mut program.kind {
        mark_exiles_linked_in_instructions(&mut spell.body.instructions);
    }
    if let ProgramKind::Permanent(perm) = &mut program.kind
        && let Some(b) = perm.as_enters_body.as_deref_mut()
    {
        mark_exiles_linked_in_instructions(&mut b.body.instructions);
    }
    for t in &mut program.triggered {
        mark_exiles_linked_in_instructions(&mut t.body.instructions);
    }
    for a in &mut program.activated {
        mark_exiles_linked_in_instructions(&mut a.body.instructions);
    }
    if let Some(sub) = program.transform_back.as_deref_mut() {
        mark_exiles_linked_in_program(sub);
    }
    if let Some(sub) = program.nightbound_back.as_deref_mut() {
        mark_exiles_linked_in_program(sub);
    }
    if let Some(sub) = program.modal_back.as_deref_mut() {
        mark_exiles_linked_in_program(sub);
    }
    if let Some(sub) = program.flip_back.as_deref_mut() {
        mark_exiles_linked_in_program(sub);
    }
    if let Some(sub) = program.auxiliary_back.as_deref_mut() {
        mark_exiles_linked_in_program(sub);
    }
    if let Some(sub) = program.siege_back.as_deref_mut() {
        mark_exiles_linked_in_program(sub);
    }
    if let Some(d) = program.disturb.as_deref_mut() {
        mark_exiles_linked_in_program(&mut d.back);
    }
}

/// Post-lowering multi-face linked-exile pass: if any face of a compiled `Program` reads
/// cards exiled with source (`LinkedExile` / `EXILED_WITH_SOURCE`) and no face marked its
/// exile instructions `link_to_source: true`, mark those exile destinations linked.
fn finalize_linked_exile_flags(program: &mut Program) {
    if program_reads_linked_exile(program) && !program_has_linked_exile_write(program) {
        mark_exiles_linked_in_program(program);
    }
}

pub fn compile_v2_with_inventory(
    card: &InventoryCard,
    inventory: Option<&Inventory>,
    vocab: &CreatureTypeVocabulary,
    loyalty_source_verified: bool,
) -> LowerResult<Program> {
    let mut program = match card.layout.as_str() {
        "split" => compile_v2_split(card, vocab),
        "adventure" => compile_v2_adventure(card, vocab),
        "transform" => {
            let indicator = card
                .oracle_id
                .as_deref()
                .and_then(|id| inventory.and_then(|inv| inv.back_color_indicator(id)))
                .or_else(|| card.faces.get(1).and_then(|f| f.color_indicator.as_deref()));
            compile_v2_transforming_inner(
                card,
                inventory,
                vocab,
                indicator,
                loyalty_source_verified,
            )
        }
        "modal_dfc" => {
            let indicator = card
                .oracle_id
                .as_deref()
                .and_then(|id| inventory.and_then(|inv| inv.back_color_indicator(id)))
                .or_else(|| card.faces.get(1).and_then(|f| f.color_indicator.as_deref()));
            compile_v2_modal_dfc_inner(card, inventory, vocab, indicator, loyalty_source_verified)
        }
        "flip" => compile_v2_flip(card, vocab),
        "prepare" => compile_v2_prepare(card, vocab),
        "reversible_card" => compile_v2_reversible(card, inventory, vocab, loyalty_source_verified),
        "double_faced_token" => {
            compile_v2_double_faced_token(card, inventory, vocab, loyalty_source_verified)
        }
        "normal" | "saga" | "mutate" | "prototype" | "leveler" | "class" | "case" | "meld"
        | "token" | "emblem" | "planar" | "scheme" | "host" | "augment" => {
            compile_v2_single_face(card, inventory, vocab, loyalty_source_verified)
        }
        _ => Err(LoweringError::InvalidMetadata("v2:meta:unsupported-layout")),
    }?;
    finalize_linked_exile_flags(&mut program);
    Ok(program)
}

/// Strictly compile a transforming double-faced card via `v2` with source-authenticated back-face
/// color indicator, loyalty, and defense.
#[must_use]
pub fn compile_v2_transforming(
    card: &InventoryCard,
    inventory: &Inventory,
    vocab: &CreatureTypeVocabulary,
    indicator: Option<&[String]>,
    loyalty_source_verified: bool,
) -> Option<Program> {
    let mut program = compile_v2_transforming_inner(
        card,
        Some(inventory),
        vocab,
        indicator,
        loyalty_source_verified,
    )
    .ok()?;
    finalize_linked_exile_flags(&mut program);
    Some(program)
}

/// Strictly compile a modal double-faced card via `v2` with optional source-authenticated loyalty
/// and back-face color indicator.
#[must_use]
pub fn compile_v2_modal_dfc(
    card: &InventoryCard,
    inventory: &Inventory,
    vocab: &CreatureTypeVocabulary,
    indicator: Option<&[String]>,
    loyalty_source_verified: bool,
) -> Option<Program> {
    let mut program = compile_v2_modal_dfc_inner(
        card,
        Some(inventory),
        vocab,
        indicator,
        loyalty_source_verified,
    )
    .ok()?;
    finalize_linked_exile_flags(&mut program);
    Some(program)
}

/// Strictly compile a single-face planeswalker card via `v2` with source-authenticated loyalty.
#[must_use]
pub fn compile_v2_planeswalker(
    card: &InventoryCard,
    inventory: &Inventory,
    vocab: &CreatureTypeVocabulary,
    loyalty_source_verified: bool,
) -> Option<Program> {
    if !loyalty_source_verified {
        return None;
    }
    let [face] = card.faces.as_slice() else {
        return None;
    };
    if !matches!(card.layout.as_str(), "normal" | "meld" | "token") || card.name != face.name {
        return None;
    }
    let tl = face.type_line.as_deref()?;
    let parsed_tl = parse_type_line(tl, vocab).ok()?;
    if !parsed_tl.card_types.contains(&CardType::Planeswalker) {
        return None;
    }
    let mut program =
        compile_v2_single_face(card, Some(inventory), vocab, loyalty_source_verified).ok()?;
    finalize_linked_exile_flags(&mut program);
    Some(program)
}

fn compile_v2_single_face(
    card: &InventoryCard,
    inventory: Option<&Inventory>,
    vocab: &CreatureTypeVocabulary,
    loyalty_source_verified: bool,
) -> LowerResult<Program> {
    let [face] = card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata(
            "v2:meta:multi-face-single-layout",
        ));
    };
    if face.name != card.name {
        return Err(LoweringError::InvalidMetadata("v2:meta:face-name-mismatch"));
    }
    let type_line = face
        .type_line
        .as_deref()
        .ok_or(LoweringError::InvalidMetadata("v2:meta:missing-type-line"))?;
    let parsed_tl = parse_type_line(type_line, vocab)?;
    let (printed_loyalty, loyalty_is_x, loyalty_is_star) =
        if loyalty_source_verified && parsed_tl.card_types.contains(&CardType::Planeswalker) {
            lookup_loyalty(inventory, card.oracle_id.as_deref(), 0)
        } else {
            (None, false, false)
        };

    let (meld_partner_name, meld_result_program) = if card.layout == "meld"
        && let Some(inv) = inventory
        && let Some(oracle_id) = card.oracle_id.as_deref()
        && let Some(meld_set) = inv.meld_set(oracle_id)
    {
        let partner = if card.name == meld_set.parts[0] {
            Some(meld_set.parts[1].clone())
        } else if card.name == meld_set.parts[1] {
            Some(meld_set.parts[0].clone())
        } else {
            None
        };
        let back = if partner.is_some()
            && let Some(result_card) = inv
                .cards
                .iter()
                .find(|c| c.layout == "meld" && c.name == meld_set.result)
        {
            Some(compile_v2_meld_result(
                result_card,
                Some(inv),
                vocab,
                loyalty_source_verified,
            )?)
        } else {
            None
        };
        (partner, back)
    } else {
        (None, None)
    };

    let compiled_card = run_v2_compiler(card, &[face], vocab)?;
    let [compiled_face] = compiled_card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata(
            "v2:meta:face-count-mismatch",
        ));
    };

    let mut program = lower_face_v2_inner(
        card,
        face,
        compiled_face,
        &FaceMetaOptions {
            printed_loyalty,
            loyalty_is_x,
            loyalty_is_star,
            allow_missing_loyalty: false,
            printed_defense: None,
            color_indicator: None,
            allow_empty_mana_cost: false,
        },
        vocab,
        FaceLayoutFlags {
            meld_partner_name: meld_partner_name.clone(),
            ..FaceLayoutFlags::default()
        },
    )?;
    if let Some(partner) = meld_partner_name {
        program.meld_partner = Some(
            spellwake_contracts::names::EnglishCardName::new(partner)
                .map_err(|_| LoweringError::InvalidMetadata("v2:meta:invalid-meld-partner"))?,
        );
    }
    if let Some(back) = meld_result_program {
        program.transform_back = Some(Box::new(back));
    }
    program.validate(vocab)?;
    Ok(program)
}

fn compile_v2_meld_result(
    card: &InventoryCard,
    inventory: Option<&Inventory>,
    vocab: &CreatureTypeVocabulary,
    loyalty_source_verified: bool,
) -> LowerResult<Program> {
    let [face] = card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata(
            "v2:meta:multi-face-single-layout",
        ));
    };
    let type_line = face
        .type_line
        .as_deref()
        .ok_or(LoweringError::InvalidMetadata("v2:meta:missing-type-line"))?;
    let parsed_tl = parse_type_line(type_line, vocab)?;
    let (printed_loyalty, loyalty_is_x, loyalty_is_star) =
        if loyalty_source_verified && parsed_tl.card_types.contains(&CardType::Planeswalker) {
            lookup_loyalty(inventory, card.oracle_id.as_deref(), 0)
        } else {
            (None, false, false)
        };
    let compiled_card = run_v2_compiler(card, &[face], vocab)?;
    let [compiled_face] = compiled_card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata(
            "v2:meta:face-count-mismatch",
        ));
    };
    lower_face_v2(
        card,
        face,
        compiled_face,
        &FaceMetaOptions {
            printed_loyalty,
            loyalty_is_x,
            loyalty_is_star,
            allow_missing_loyalty: !loyalty_source_verified,
            printed_defense: None,
            color_indicator: None,
            allow_empty_mana_cost: true,
        },
        vocab,
    )
}

fn compile_v2_split(card: &InventoryCard, vocab: &CreatureTypeVocabulary) -> LowerResult<Program> {
    if card.faces.len() < 2 || card.faces.len() > 2 + usize::from(u8::MAX) {
        return Err(LoweringError::InvalidMetadata("v2:meta:split-face-count"));
    }
    let face_refs: Vec<&CatalogFace> = card.faces.iter().collect();
    let compiled_card = run_v2_compiler(card, &face_refs, vocab)?;
    if compiled_card.faces.len() != card.faces.len() {
        return Err(LoweringError::InvalidMetadata("v2:meta:split-ir-count"));
    }

    let is_two_face = card.faces.len() == 2;
    let aftermath = is_two_face
        && compiled_card.faces[1]
            .keywords
            .iter()
            .any(|k| k.kind == v2::KeywordKind::Aftermath && k.param.is_none());
    let has_fuse = |f: &CompiledFaceV2| {
        f.keywords
            .iter()
            .any(|k| k.kind == v2::KeywordKind::Fuse && k.param.is_none())
    };
    let fuse = is_two_face
        && !aftermath
        && (has_fuse(&compiled_card.faces[0]) || has_fuse(&compiled_card.faces[1]));

    let mut lowered_faces = Vec::with_capacity(card.faces.len());
    for (idx, (face, face_ir)) in card
        .faces
        .iter()
        .zip(compiled_card.faces.iter())
        .enumerate()
    {
        let mut prog = lower_face_v2_inner(
            card,
            face,
            face_ir,
            &FaceMetaOptions::default(),
            vocab,
            FaceLayoutFlags {
                allow_aftermath: idx == 1 && aftermath,
                allow_fuse: fuse,
                allow_disturb: false,
                meld_partner_name: None,
            },
        )?;
        prog.names = single_face_name(&face.name)?;
        lowered_faces.push(prog);
    }

    let mut iter = lowered_faces.into_iter();
    let left = iter
        .next()
        .ok_or(LoweringError::InvalidMetadata("v2:meta:split-face-count"))?;
    let right = iter
        .next()
        .ok_or(LoweringError::InvalidMetadata("v2:meta:split-face-count"))?;
    let extra_faces: Vec<Program> = iter.collect();

    let combined = SplitCard {
        left,
        right,
        extra_faces,
        aftermath,
        fuse,
    }
    .into_program()
    .ok_or(LoweringError::InvalidMetadata(
        "v2:meta:split-combine-failed",
    ))?;
    combined.validate(vocab)?;
    Ok(combined)
}

fn compile_v2_adventure(
    card: &InventoryCard,
    vocab: &CreatureTypeVocabulary,
) -> LowerResult<Program> {
    let [front_face, adv_face] = card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata(
            "v2:meta:adventure-face-count",
        ));
    };
    let compiled_card = run_v2_compiler(card, &[front_face, adv_face], vocab)?;
    let [front_ir, adv_ir] = compiled_card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata("v2:meta:adventure-ir-count"));
    };

    let mut front = lower_face_v2(
        card,
        front_face,
        front_ir,
        &FaceMetaOptions::default(),
        vocab,
    )?;
    let mut adventure = lower_face_v2(card, adv_face, adv_ir, &FaceMetaOptions::default(), vocab)?;
    front.names = single_face_name(&front_face.name)?;
    adventure.names = single_face_name(&adv_face.name)?;
    if !adventure.spell_subtypes.contains(&SpellSubtype::Omen)
        && !adventure.spell_subtypes.contains(&SpellSubtype::Vengeance)
    {
        adventure.spell_subtypes.insert(SpellSubtype::Adventure);
    }
    front.adventure = Some(Box::new(adventure));
    front.validate(vocab)?;
    Ok(front)
}

fn faces_have_identical_characteristics(a: &CatalogFace, b: &CatalogFace) -> bool {
    a.name == b.name
        && a.type_line == b.type_line
        && a.oracle_text == b.oracle_text
        && a.mana_cost == b.mana_cost
        && a.power == b.power
        && a.toughness == b.toughness
        && a.color_indicator == b.color_indicator
}

/// Whether `ir` explicitly transforms `SelfObject` (e.g. transforming double-faced token `Incubator // Phyrexian`, CR 111.10i / CR 712).
fn face_ir_transforms_self(ir: &v2::CompiledFaceV2) -> bool {
    fn effects_transform_self(effects: &[v2::Effect]) -> bool {
        effects.iter().any(|eff| match eff {
            v2::Effect::MutateObject {
                subject,
                mutation: v2::ObjectMutation::StateAction(v2::ObjectStateAction::Transform),
                ..
            } => matches!(
                subject,
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
            ),
            v2::Effect::Optional { body, .. }
            | v2::Effect::IfPrevious { body, .. }
            | v2::Effect::ScopedDuration { body, .. }
            | v2::Effect::ReflexiveTrigger(body) => effects_transform_self(body),
            v2::Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => effects_transform_self(then_body) || effects_transform_self(else_body),
            _ => false,
        })
    }
    ir.abilities.iter().any(|ab| match ab {
        v2::Ability::Activated { body, .. } | v2::Ability::Triggered { body, .. } => {
            effects_transform_self(body)
        }
        _ => false,
    })
}

/// Strictly fail-closed lowering for Scryfall `double_faced_token`:
/// - Verified-identical dual-art tokens/helper cards (same strict invariant as
///   `compile_v2_reversible`) lower as the single underlying face.
/// - Art-only blank `"Token"` reverse faces (e.g. Unstable full-art tokens where face 1 has the
///   same name, `type_line == "Token"`, and no rules text, mana cost, or P/T) lower as face 0.
/// - True transforming double-faced tokens (CR 111.10i / CR 712, where face 0 explicitly
///   transforms itself, e.g. `Incubator // Phyrexian`) lower via `compile_v2_transforming_inner`.
/// - Dual-sided independent token/helper cardboard printings (e.g. `Vampire // Treasure`,
///   `Undercity // The Initiative`) compile and lower BOTH faces strictly and attach face 1 to
///   `Program::auxiliary_back` (never `transform_back`, so transform effects cannot cross faces).
fn compile_v2_double_faced_token(
    card: &InventoryCard,
    inventory: Option<&Inventory>,
    vocab: &CreatureTypeVocabulary,
    loyalty_source_verified: bool,
) -> LowerResult<Program> {
    let [front_face, back_face] = card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata("v2:meta:unsupported-layout"));
    };
    let is_token_or_auxiliary_face = |f: &CatalogFace| {
        f.type_line.as_deref().is_some_and(|tl| {
            tl.split_whitespace().any(|w| {
                matches!(
                    w,
                    "Token" | "Card" | "Dungeon" | "Emblem" | "Plane" | "Phenomenon" | "Scheme"
                )
            })
        })
    };
    if !is_token_or_auxiliary_face(front_face) || !is_token_or_auxiliary_face(back_face) {
        return Err(LoweringError::InvalidMetadata("v2:meta:unsupported-layout"));
    }
    if faces_have_identical_characteristics(front_face, back_face) {
        return compile_v2_reversible(card, inventory, vocab, loyalty_source_verified);
    }
    let back_is_blank_token_art_back = back_face.name == front_face.name
        && back_face.type_line.as_deref().map(str::trim) == Some("Token")
        && back_face
            .oracle_text
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
        && back_face
            .mana_cost
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
        && back_face.power.is_none()
        && back_face.toughness.is_none();
    if back_is_blank_token_art_back {
        let compiled_card = run_v2_compiler(card, &[front_face], vocab)?;
        let [front_ir] = compiled_card.faces.as_slice() else {
            return Err(LoweringError::InvalidMetadata(
                "v2:meta:face-count-mismatch",
            ));
        };
        let mut front = lower_face_v2(
            card,
            front_face,
            front_ir,
            &FaceMetaOptions {
                allow_empty_mana_cost: true,
                ..FaceMetaOptions::default()
            },
            vocab,
        )?;
        front.names = single_face_name(&front_face.name)?;
        front.validate(vocab)?;
        return Ok(front);
    }
    let compiled_card = run_v2_compiler(card, &[front_face, back_face], vocab)?;
    let [front_ir, back_ir] = compiled_card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata("v2:meta:unsupported-layout"));
    };
    if face_ir_transforms_self(front_ir) {
        let indicator = card
            .oracle_id
            .as_deref()
            .and_then(|id| inventory.and_then(|inv| inv.back_color_indicator(id)))
            .or(back_face.color_indicator.as_deref());
        return compile_v2_transforming_inner(
            card,
            inventory,
            vocab,
            indicator,
            loyalty_source_verified,
        );
    }
    let mut front = lower_face_v2(
        card,
        front_face,
        front_ir,
        &FaceMetaOptions {
            allow_empty_mana_cost: true,
            ..FaceMetaOptions::default()
        },
        vocab,
    )?;
    let mut back = lower_face_v2(
        card,
        back_face,
        back_ir,
        &FaceMetaOptions {
            allow_empty_mana_cost: true,
            ..FaceMetaOptions::default()
        },
        vocab,
    )?;
    front.names = single_face_name(&front_face.name)?;
    back.names = single_face_name(&back_face.name)?;
    front.auxiliary_back = Some(Box::new(back));
    front.validate(vocab)?;
    Ok(front)
}

/// Lower a Scryfall `reversible_card` (e.g. Secret Lair reversible alternate-art printings or
/// reversible Adventure/Omen printings). Strictly fail-closed:
/// - If both faces have verified-identical printed characteristics, loyalty, absent back color
///   indicator, and identical compiled IR, lowers as the single underlying card.
/// - If face 1 is an Adventure or Omen spell face (reversible Adventure/Omen card), lowers via
///   `compile_v2_adventure` (which preserves `SpellSubtype::Omen` so resolution shuffles into
///   owner's library per CR 715/Omen rules).
/// - Any other two-face reversible card fails closed with `v2:meta:unsupported-layout`.
fn compile_v2_reversible(
    card: &InventoryCard,
    inventory: Option<&Inventory>,
    vocab: &CreatureTypeVocabulary,
    loyalty_source_verified: bool,
) -> LowerResult<Program> {
    let [front_face, back_face] = card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata(
            "v2:meta:reversible-face-count",
        ));
    };

    if faces_have_identical_characteristics(front_face, back_face) {
        if inventory
            .and_then(|inv| {
                card.oracle_id
                    .as_deref()
                    .and_then(|id| inv.back_color_indicator(id))
            })
            .is_some()
        {
            return Err(LoweringError::InvalidMetadata("v2:meta:unsupported-layout"));
        }
        let type_line = front_face
            .type_line
            .as_deref()
            .ok_or(LoweringError::InvalidMetadata("v2:meta:missing-type-line"))?;
        let parsed_tl = parse_type_line(type_line, vocab)?;
        let (printed_loyalty, loyalty_is_x, loyalty_is_star) =
            if loyalty_source_verified && parsed_tl.card_types.contains(&CardType::Planeswalker) {
                let front_loyalty = lookup_loyalty(inventory, card.oracle_id.as_deref(), 0);
                let back_loyalty = lookup_loyalty(inventory, card.oracle_id.as_deref(), 1);
                if front_loyalty != back_loyalty {
                    return Err(LoweringError::InvalidMetadata("v2:meta:unsupported-layout"));
                }
                front_loyalty
            } else {
                (None, false, false)
            };

        let compiled_card = run_v2_compiler(card, &[front_face, back_face], vocab)?;
        let [front_ir, back_ir] = compiled_card.faces.as_slice() else {
            return Err(LoweringError::InvalidMetadata(
                "v2:meta:face-count-mismatch",
            ));
        };
        if front_ir != back_ir {
            return Err(LoweringError::InvalidMetadata("v2:meta:unsupported-layout"));
        }

        let mut program = lower_face_v2_inner(
            card,
            front_face,
            front_ir,
            &FaceMetaOptions {
                printed_loyalty,
                loyalty_is_x,
                loyalty_is_star,
                allow_missing_loyalty: false,
                printed_defense: None,
                color_indicator: None,
                allow_empty_mana_cost: false,
            },
            vocab,
            FaceLayoutFlags::default(),
        )?;
        program.names = single_face_name(&front_face.name)?;
        program.validate(vocab)?;
        return Ok(program);
    }

    if let Some(back_tl) = back_face.type_line.as_deref()
        && let Ok(back_parsed) = parse_type_line(back_tl, vocab)
        && (back_parsed
            .spell_subtypes
            .contains(&SpellSubtype::Adventure)
            || back_parsed.spell_subtypes.contains(&SpellSubtype::Omen))
    {
        // Scryfall's upstream `reversible_card` export for reversible Adventure/Omen printings
        // sometimes duplicates face 0's permanent oracle text onto face 1. When both faces carry
        // identical oracle text and the inventory contains the canonical `adventure` printing
        // sharing the same `oracle_id` and face names with distinct spell text, compile that
        // canonical printing so the Adventure/Omen spell face retains its true printed effects.
        if front_face.oracle_text == back_face.oracle_text {
            let canonical = inventory.and_then(|inv| {
                let matches_canonical = |other: &InventoryCard| {
                    other.layout == "adventure"
                        && other.faces.len() == 2
                        && other.faces[0].name == front_face.name
                        && other.faces[1].name == back_face.name
                        && other.faces[1].oracle_text != other.faces[0].oracle_text
                };
                if let Some(oid) = card.oracle_id.as_deref() {
                    inv.cards.iter().find(|other| {
                        other.oracle_id.as_deref() == Some(oid) && matches_canonical(other)
                    })
                } else {
                    let mut iter = inv.cards.iter().filter(|other| matches_canonical(other));
                    let first = iter.next();
                    if iter.next().is_none() { first } else { None }
                }
            });
            return if let Some(canonical) = canonical {
                compile_v2_adventure(canonical, vocab)
            } else {
                Err(LoweringError::InvalidMetadata(
                    "v2:meta:reversible-adventure-missing-canonical",
                ))
            };
        }
        return compile_v2_adventure(card, vocab);
    }

    Err(LoweringError::InvalidMetadata("v2:meta:unsupported-layout"))
}

fn compile_v2_transforming_inner(
    card: &InventoryCard,
    inventory: Option<&Inventory>,
    vocab: &CreatureTypeVocabulary,
    indicator: Option<&[String]>,
    loyalty_source_verified: bool,
) -> LowerResult<Program> {
    let [front_face, back_face] = card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata(
            "v2:meta:transform-face-count",
        ));
    };
    if !matches!(card.layout.as_str(), "transform" | "double_faced_token") {
        return Err(LoweringError::InvalidMetadata(
            "v2:meta:transform-invalid-back",
        ));
    }

    let front_tl = front_face
        .type_line
        .as_deref()
        .ok_or(LoweringError::InvalidMetadata("v2:meta:missing-type-line"))?;
    let back_tl = back_face
        .type_line
        .as_deref()
        .ok_or(LoweringError::InvalidMetadata("v2:meta:missing-type-line"))?;
    let front_parsed = parse_type_line(front_tl, vocab)?;
    let back_parsed = parse_type_line(back_tl, vocab)?;

    let (front_loyalty, front_loyalty_is_x, front_loyalty_is_star) =
        if loyalty_source_verified && front_parsed.card_types.contains(&CardType::Planeswalker) {
            lookup_loyalty(inventory, card.oracle_id.as_deref(), 0)
        } else {
            (None, false, false)
        };
    let (back_loyalty, back_loyalty_is_x, back_loyalty_is_star) =
        if loyalty_source_verified && back_parsed.card_types.contains(&CardType::Planeswalker) {
            lookup_loyalty(inventory, card.oracle_id.as_deref(), 1)
        } else {
            (None, false, false)
        };
    let front_defense = if front_parsed.card_types.contains(&CardType::Battle) {
        lookup_defense(inventory, card.oracle_id.as_deref(), 0)
    } else {
        None
    };

    let compiled_card = run_v2_compiler(card, &[front_face, back_face], vocab)?;
    let [front_ir, back_ir] = compiled_card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata("v2:meta:transform-ir-count"));
    };

    let mut disturb_cost: Option<ManaCost> = None;
    for kw in &front_ir.keywords {
        if kw.kind == v2::KeywordKind::Disturb {
            let Some(v2::KeywordParam::Cost(costs)) = &kw.param else {
                return Err(LoweringError::Unsupported("v2:kw:disturb-missing-cost"));
            };
            let [v2::Cost::Mana(mc)] = costs.as_slice() else {
                return Err(LoweringError::Unsupported("v2:kw:disturb-non-mana-cost"));
            };
            let cost = lower_v2_fixed_mana_cost(mc)?;
            if disturb_cost.replace(cost).is_some() {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-disturb"));
            }
        }
    }

    let mut front = lower_face_v2_inner(
        card,
        front_face,
        front_ir,
        &FaceMetaOptions {
            printed_loyalty: front_loyalty,
            loyalty_is_x: front_loyalty_is_x,
            loyalty_is_star: front_loyalty_is_star,
            allow_missing_loyalty: false,
            printed_defense: front_defense,
            color_indicator: None,
            allow_empty_mana_cost: false,
        },
        vocab,
        FaceLayoutFlags {
            allow_aftermath: false,
            allow_fuse: false,
            allow_disturb: disturb_cost.is_some(),
            meld_partner_name: None,
        },
    )?;
    let is_transform_back = disturb_cost.is_none()
        && !front.has_type(CardType::Battle)
        && !(front.printed_keywords.contains(&KeywordAbility::Daybound)
            && back_ir
                .keywords
                .iter()
                .any(|k| k.kind == v2::KeywordKind::Nightbound));
    let mut back = lower_face_v2(
        card,
        back_face,
        back_ir,
        &FaceMetaOptions {
            printed_loyalty: back_loyalty,
            loyalty_is_x: back_loyalty_is_x,
            loyalty_is_star: back_loyalty_is_star,
            allow_missing_loyalty: loyalty_source_verified && is_transform_back,
            printed_defense: None,
            color_indicator: indicator.map(<[String]>::to_vec),
            allow_empty_mana_cost: true,
        },
        vocab,
    )?;

    if let Some(ind) = indicator {
        let colors = parse_color_indicator(ind)?;
        if !colors.is_empty() {
            back.color_indicator = Some(colors);
        }
    }

    front.names = single_face_name(&front_face.name)?;
    back.names = single_face_name(&back_face.name)?;

    if let Some(cost) = disturb_cost {
        front.disturb = Some(Box::new(Disturb { cost, back }));
    } else if front.has_type(CardType::Battle) {
        front.siege_back = Some(Box::new(back));
    } else if front.printed_keywords.contains(&KeywordAbility::Daybound)
        && back.printed_keywords.contains(&KeywordAbility::Nightbound)
    {
        front.nightbound_back = Some(Box::new(back));
    } else {
        front.transform_back = Some(Box::new(back));
    }

    front.validate(vocab)?;
    Ok(front)
}

fn compile_v2_modal_dfc_inner(
    card: &InventoryCard,
    inventory: Option<&Inventory>,
    vocab: &CreatureTypeVocabulary,
    indicator: Option<&[String]>,
    loyalty_source_verified: bool,
) -> LowerResult<Program> {
    let [front_face, back_face] = card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata("v2:meta:mdfc-face-count"));
    };
    if card.layout != "modal_dfc" {
        return Err(LoweringError::InvalidMetadata("v2:meta:not-modal-dfc"));
    }

    let front_tl = front_face
        .type_line
        .as_deref()
        .ok_or(LoweringError::InvalidMetadata("v2:meta:missing-type-line"))?;
    let back_tl = back_face
        .type_line
        .as_deref()
        .ok_or(LoweringError::InvalidMetadata("v2:meta:missing-type-line"))?;
    let front_parsed = parse_type_line(front_tl, vocab)?;
    let back_parsed = parse_type_line(back_tl, vocab)?;

    let (front_loyalty, front_loyalty_is_x, front_loyalty_is_star) =
        if loyalty_source_verified && front_parsed.card_types.contains(&CardType::Planeswalker) {
            lookup_loyalty(inventory, card.oracle_id.as_deref(), 0)
        } else {
            (None, false, false)
        };
    let (back_loyalty, back_loyalty_is_x, back_loyalty_is_star) =
        if loyalty_source_verified && back_parsed.card_types.contains(&CardType::Planeswalker) {
            lookup_loyalty(inventory, card.oracle_id.as_deref(), 1)
        } else {
            (None, false, false)
        };

    let compiled_card = run_v2_compiler(card, &[front_face, back_face], vocab)?;
    let [front_ir, back_ir] = compiled_card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata("v2:meta:mdfc-ir-count"));
    };

    let mut front = lower_face_v2(
        card,
        front_face,
        front_ir,
        &FaceMetaOptions {
            printed_loyalty: front_loyalty,
            loyalty_is_x: front_loyalty_is_x,
            loyalty_is_star: front_loyalty_is_star,
            allow_missing_loyalty: false,
            printed_defense: None,
            color_indicator: None,
            allow_empty_mana_cost: false,
        },
        vocab,
    )?;
    let mut back = lower_face_v2(
        card,
        back_face,
        back_ir,
        &FaceMetaOptions {
            printed_loyalty: back_loyalty,
            loyalty_is_x: back_loyalty_is_x,
            loyalty_is_star: back_loyalty_is_star,
            allow_missing_loyalty: false,
            printed_defense: None,
            color_indicator: indicator.map(<[String]>::to_vec),
            allow_empty_mana_cost: false,
        },
        vocab,
    )?;

    front.names = single_face_name(&front_face.name)?;
    back.names = single_face_name(&back_face.name)?;

    if front.has_type(CardType::Land)
        && back.has_type(CardType::Land)
        && let ProgramKind::Permanent(def) = &mut front.kind
        && def.entry_tap.replace(EntryTap::ChooseModalFace).is_some()
    {
        return Err(LoweringError::Unsupported("v2:mdfc:duplicate-entry-tap"));
    }

    front.modal_back = Some(Box::new(back));
    front.validate(vocab)?;
    Ok(front)
}

fn compile_v2_flip(card: &InventoryCard, vocab: &CreatureTypeVocabulary) -> LowerResult<Program> {
    let [front_face, back_face] = card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata("v2:meta:flip-face-count"));
    };
    let compiled_card = run_v2_compiler(card, &[front_face, back_face], vocab)?;
    let [front_ir, back_ir] = compiled_card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata("v2:meta:flip-ir-count"));
    };

    let mut front = lower_face_v2(
        card,
        front_face,
        front_ir,
        &FaceMetaOptions::default(),
        vocab,
    )?;
    let mut back = lower_face_v2(
        card,
        back_face,
        back_ir,
        &FaceMetaOptions {
            allow_empty_mana_cost: true,
            ..FaceMetaOptions::default()
        },
        vocab,
    )?;

    // CR 710.4: Flipped permanent retains the unflipped half's mana cost and color.
    if let (ProgramKind::Permanent(fdef), ProgramKind::Permanent(bdef)) =
        (&front.kind, &mut back.kind)
    {
        bdef.casting_cost = fdef.casting_cost.clone();
    }
    back.hybrid_symbols = front.hybrid_symbols.clone();
    back.x_mana_symbols = front.x_mana_symbols;
    back.color_indicator = front.color_indicator.clone();
    front.names = single_face_name(&front_face.name)?;
    back.names = single_face_name(&back_face.name)?;
    front.flip_back = Some(Box::new(back));
    front.validate(vocab)?;
    Ok(front)
}

fn compile_v2_prepare(
    card: &InventoryCard,
    vocab: &CreatureTypeVocabulary,
) -> LowerResult<Program> {
    let [front_face, spell_face] = card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata("v2:meta:prepare-face-count"));
    };
    let compiled_card = run_v2_compiler(card, &[front_face, spell_face], vocab)?;
    let [front_ir, spell_ir] = compiled_card.faces.as_slice() else {
        return Err(LoweringError::InvalidMetadata("v2:meta:prepare-ir-count"));
    };

    let mut front = lower_face_v2(
        card,
        front_face,
        front_ir,
        &FaceMetaOptions::default(),
        vocab,
    )?;
    let mut spell = lower_face_v2(
        card,
        spell_face,
        spell_ir,
        &FaceMetaOptions::default(),
        vocab,
    )?;
    front.names = single_face_name(&front_face.name)?;
    spell.names = single_face_name(&spell_face.name)?;
    front.prepare_spell = Some(Box::new(spell));
    front.validate(vocab)?;
    Ok(front)
}

fn run_v2_compiler(
    card: &InventoryCard,
    faces: &[&CatalogFace],
    vocab: &CreatureTypeVocabulary,
) -> LowerResult<v2::CompiledCardV2> {
    let oracle_vocab = cached_oracle_vocab(vocab);
    let mut face_inputs = Vec::with_capacity(faces.len());
    for face in faces {
        let type_line = face
            .type_line
            .as_deref()
            .ok_or(LoweringError::InvalidMetadata("v2:meta:missing-type-line"))?;
        face_inputs.push(FaceInput {
            name: &face.name,
            type_line,
            oracle_text: face.oracle_text.as_deref().unwrap_or(""),
        });
    }
    let input = CardInput {
        oracle_id: card.oracle_id.as_deref().unwrap_or(""),
        name: &card.name,
        layout: &card.layout,
        faces: face_inputs,
    };
    let compiled = compile_card_v2(&input, &oracle_vocab);
    if !compiled.strictly_compiled {
        return Err(LoweringError::ParseIncomplete);
    }
    Ok(compiled)
}

fn scan_mana_spec_player_target(spec: &v2::ManaSpec) -> Option<BodyTarget> {
    use crate::v2_lowering::value::scan_value_expr_player_target;
    match spec {
        v2::ManaSpec::Exact(_)
        | v2::ManaSpec::Choice(_)
        | v2::ManaSpec::ThatColor(_)
        | v2::ManaSpec::EqualToObjectManaCost(_) => None,
        v2::ManaSpec::AnyColor { amount, .. }
        | v2::ManaSpec::ColorFromDomain { amount, .. }
        | v2::ManaSpec::AnyCombination { amount, .. }
        | v2::ManaSpec::DifferentColors(amount)
        | v2::ManaSpec::ChosenColor(amount) => scan_value_expr_player_target(amount),
        v2::ManaSpec::Either(a, b) => {
            scan_mana_spec_player_target(a).or_else(|| scan_mana_spec_player_target(b))
        }
        v2::ManaSpec::Scaled { base, scale } => {
            scan_value_expr_player_target(scale).or_else(|| scan_mana_spec_player_target(base))
        }
        v2::ManaSpec::CircledColors
        | v2::ManaSpec::LastNotedMana { .. }
        | v2::ManaSpec::AnyCombinationOfSubjectColors { .. }
        | v2::ManaSpec::DistinctColorsEach { .. } => None,
    }
}

fn scan_effects_add_mana_player_target(
    effects: &[v2::Effect],
    found: &mut Option<BodyTarget>,
) -> bool {
    for eff in effects {
        match eff {
            v2::Effect::MutatePlayer {
                mutation: v2::PlayerMutation::AddMana(spec),
                ..
            } => {
                if let Some(t) = scan_mana_spec_player_target(spec) {
                    if let Some(prev) = found.as_ref() {
                        if *prev != t {
                            return false;
                        }
                    } else {
                        *found = Some(t);
                    }
                }
            }
            v2::Effect::Optional { body, .. }
            | v2::Effect::ScopedDuration { body, .. }
            | v2::Effect::IfPrevious { body, .. }
            | v2::Effect::BindVariable { body, .. }
            | v2::Effect::ForEach { body, .. } => {
                if !scan_effects_add_mana_player_target(body, found) {
                    return false;
                }
            }
            v2::Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } if !scan_effects_add_mana_player_target(then_body, found)
                || !scan_effects_add_mana_player_target(else_body, found) =>
            {
                return false;
            }
            _ => {}
        }
    }
    true
}

/// Register a player target referenced inside an `AddMana` value expression when
/// `mutation.rs` did not register it on the body accumulator (for example,
/// *Jeska's Will* counting cards in target opponent's hand).
pub(crate) fn patch_missing_add_mana_player_target(
    effects: &[v2::Effect],
    body: &mut ExecutableBody,
) {
    if *body.target != BodyTarget::None {
        return;
    }
    let mut found = None;
    if scan_effects_add_mana_player_target(effects, &mut found)
        && let Some(target) = found
    {
        *body.target = target;
    }
}

fn is_bare_anaphora_group(flt: &v2::ObjectFilter) -> bool {
    if flt
        .predicates
        .contains(&v2::FilterPredicate::AmongPriorCards)
    {
        return true;
    }
    let mut stripped = flt.clone();
    stripped.zones.clear();
    let bare_card = v2::ObjectFilter {
        any_card: true,
        ..Default::default()
    };
    let bare_perm = v2::ObjectFilter {
        any_permanent: true,
        ..Default::default()
    };
    stripped == bare_card || stripped == bare_perm
}

fn substitute_target_only_anaphora(
    eff: &v2::Effect,
    target_filter: &v2::ObjectFilter,
) -> (v2::Effect, bool) {
    let mut out = eff.clone();
    let mut substituted = false;
    match &mut out {
        v2::Effect::ZoneOp { subject, from, .. } => {
            let prior_zones = match subject {
                v2::SubjectRef::Anaphora(_) => Some(Vec::new()),
                v2::SubjectRef::All(flt) | v2::SubjectRef::Group(flt)
                    if is_bare_anaphora_group(flt) =>
                {
                    Some(flt.zones.clone())
                }
                _ => None,
            };
            if let Some(sub_zones) = prior_zones {
                let mut flt = target_filter.clone();
                if flt.zones.is_empty() {
                    if !sub_zones.is_empty() {
                        flt.zones = sub_zones;
                    } else if !from.is_empty() {
                        flt.zones = from.clone();
                    }
                }
                *subject = v2::SubjectRef::TargetObject {
                    count: v2::TargetCount::Exact(1),
                    filter: Box::new(flt),
                    another: false,
                };
                substituted = true;
            }
        }
        v2::Effect::MutateObject { subject, .. } => {
            let is_prior = match subject {
                v2::SubjectRef::Anaphora(_) => true,
                v2::SubjectRef::All(flt) | v2::SubjectRef::Group(flt) => flt
                    .predicates
                    .contains(&v2::FilterPredicate::AmongPriorCards),
                _ => false,
            };
            if is_prior {
                *subject = v2::SubjectRef::TargetObject {
                    count: v2::TargetCount::Exact(1),
                    filter: Box::new(target_filter.clone()),
                    another: false,
                };
                substituted = true;
            }
        }
        _ => {}
    }
    (out, substituted)
}

fn lower_spell_effects_v2(
    effects: &[v2::Effect],
    is_tiered: bool,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(ExecutableBody, Option<SpellModes>)> {
    // 1. Spree / Tiered modal spell (`Effect::PromptChoice(ChoiceKind::Spree)`),
    //    optionally preceded by shared Tiered header effects folded into each single-choice mode.
    if let Some((
        v2::Effect::PromptChoice {
            chooser: v2::PlayerRef::You,
            kind: v2::ChoiceKind::Spree { modes },
        },
        shared_prefix,
    )) = effects.split_last()
        && (shared_prefix.is_empty() || is_tiered)
    {
        if modes.len() < 2 {
            return Err(LoweringError::Unsupported("v2:spell:spree-too-few"));
        }
        let all_pawprints = !modes.is_empty()
            && modes.iter().all(|mode| {
                matches!(
                    mode.cost.as_slice(),
                    [v2::Cost::Mana(mc)]
                        if !mc.symbols.is_empty()
                            && mc
                                .symbols
                                .iter()
                                .all(|s| matches!(s, v2::ManaSymbol::Pawprint))
                )
            });
        if all_pawprints && shared_prefix.is_empty() {
            let mut mode_pawprint_costs = Vec::with_capacity(modes.len());
            let mut bodies = Vec::with_capacity(modes.len());
            let mode_flow_snap = ctx.snapshot_mode_flow_state();
            for mode in modes {
                ctx.restore_mode_flow_state(&mode_flow_snap);
                let [v2::Cost::Mana(mc)] = mode.cost.as_slice() else {
                    unreachable!("checked above");
                };
                let paw_n = u8::try_from(mc.symbols.len())
                    .map_err(|_| LoweringError::Unsupported("v2:spell:pawprint-overflow"))?;
                mode_pawprint_costs.push(paw_n);
                let hoisted_body = hoist_delayed_trigger_target_subject(&mode.body);
                let mut mb = lower_effect_body(&hoisted_body, ctx)?;
                patch_missing_add_mana_player_target(&hoisted_body, &mut mb);
                bodies.push(mb);
            }
            let budget: u8 = 5;
            let first = bodies.remove(0);
            return Ok((
                first,
                Some(SpellModes {
                    minimum: 0,
                    maximum: budget,
                    conditional_maximum: None,
                    allow_repeat: true,
                    distinct_targets: false,
                    uniqueness: ModalUniqueness::None,
                    mode_costs: Vec::new(),
                    escalate_mana: None,
                    escalate_extra_costs: Vec::new(),
                    pawprint_budget: Some(budget),
                    mode_pawprint_costs,
                    prefix: None,
                    suffix: None,
                    additional: bodies,
                    dynamic_count: None,
                    random: false,
                    up_to_x: false,
                    kicked_count: None,
                }),
            ));
        }
        let mut mode_costs = Vec::with_capacity(modes.len());
        let mut bodies = Vec::with_capacity(modes.len());
        let mode_flow_snap = ctx.snapshot_mode_flow_state();
        for mode in modes {
            ctx.restore_mode_flow_state(&mode_flow_snap);
            let [v2::Cost::Mana(mc)] = mode.cost.as_slice() else {
                return Err(LoweringError::Unsupported("v2:spell:spree-non-mana-cost"));
            };
            mode_costs.push(lower_v2_fixed_mana_cost(mc)?);
            let mut combined;
            let body_slice: &[v2::Effect] = if shared_prefix.is_empty() {
                &mode.body
            } else {
                combined = Vec::with_capacity(shared_prefix.len() + mode.body.len());
                combined.extend_from_slice(shared_prefix);
                combined.extend_from_slice(&mode.body);
                &combined
            };
            let mut mb = lower_effect_body(body_slice, ctx)?;
            patch_missing_add_mana_player_target(body_slice, &mut mb);
            bodies.push(mb);
        }
        let max = if is_tiered {
            1
        } else {
            u8::try_from(bodies.len())
                .map_err(|_| LoweringError::Unsupported("v2:spell:spree-too-many"))?
        };
        let first = bodies.remove(0);
        return Ok((
            first,
            Some(SpellModes {
                minimum: 1,
                maximum: max,
                conditional_maximum: None,
                allow_repeat: false,
                distinct_targets: false,
                uniqueness: ModalUniqueness::None,
                mode_costs,
                escalate_mana: None,
                escalate_extra_costs: Vec::new(),
                pawprint_budget: None,
                mode_pawprint_costs: Vec::new(),
                prefix: None,
                suffix: None,
                additional: bodies,
                dynamic_count: None,
                random: false,
                up_to_x: false,
                kicked_count: None,
            }),
        ));
    }

    // 2. Standard or world-conditional modal spell ("Choose one - ...", with optional prefix/suffix).
    if let Some(mc) = extract_conditional_modal_choice(effects) {
        let prefix_effs = mc.prefix;
        let modes = mc.modes;
        let suffix_effs = mc.suffix;
        if modes.len() < 2 {
            return Err(LoweringError::Unsupported("v2:spell:modal-too-few"));
        }
        let modal_spec = lower_conditional_modal_choice_spec(
            mc.base_count,
            mc.conditional_alt,
            modes.len(),
            ctx,
        )?;
        let all_target_only = modes
            .iter()
            .all(|m| matches!(m.body.as_slice(), [v2::Effect::TargetOnly(_)]));
        let shared_for_target_only =
            if all_target_only && (prefix_effs.is_empty() ^ suffix_effs.is_empty()) {
                Some(if !prefix_effs.is_empty() {
                    prefix_effs
                } else {
                    suffix_effs
                })
            } else {
                None
            };
        if let Some(shared) = shared_for_target_only {
            let mut lowered_modes = Vec::with_capacity(modes.len());
            let mut all_modes_fully_substituted = true;
            let mode_flow_snap = ctx.snapshot_mode_flow_state();
            for m in modes {
                ctx.restore_mode_flow_state(&mode_flow_snap);
                let [v2::Effect::TargetOnly(target_flt)] = m.body.as_slice() else {
                    unreachable!("checked above");
                };
                let mut substituted = Vec::with_capacity(shared.len());
                for eff in shared {
                    let (sub, did_sub) = substitute_target_only_anaphora(eff, target_flt);
                    if !did_sub {
                        all_modes_fully_substituted = false;
                        break;
                    }
                    substituted.push(sub);
                }
                if !all_modes_fully_substituted {
                    break;
                }
                let hoisted_mode_body = hoist_delayed_trigger_target_subject(&substituted);
                let mut mb = lower_effect_body(&hoisted_mode_body, ctx)?;
                patch_missing_add_mana_player_target(&substituted, &mut mb);
                if mb.instructions.is_empty() {
                    return Err(LoweringError::Unsupported("v2:spell:modal-empty-mode"));
                }
                lowered_modes.push(mb);
            }
            if !all_modes_fully_substituted {
                return Err(LoweringError::Unsupported(
                    "v2:spell:modal-target-only-unfolded",
                ));
            }
            let first = lowered_modes.remove(0);
            return Ok((
                first,
                Some(SpellModes {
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
                    prefix: None,
                    suffix: None,
                    additional: lowered_modes,
                    dynamic_count: modal_spec.dynamic_count,
                    random: false,
                    up_to_x: false,
                    kicked_count: modal_spec.kicked_count,
                }),
            ));
        }
        let mut inline_prefix_into_modes = false;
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
                if modal_spec.min == 1 && modal_spec.max == 1 {
                    inline_prefix_into_modes = true;
                    None
                } else {
                    return Err(LoweringError::Unsupported("v2:spell:modal-prefix-target"));
                }
            } else {
                Some(Box::new(pb))
            }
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
                return Err(LoweringError::Unsupported("v2:spell:modal-suffix-target"));
            }
            Some(Box::new(sb))
        };
        let mut lowered_modes = Vec::with_capacity(modes.len());
        let mode_flow_snap = ctx.snapshot_mode_flow_state();
        for m in modes {
            ctx.restore_mode_flow_state(&mode_flow_snap);
            let mode_effs: Vec<v2::Effect> = if inline_prefix_into_modes {
                let mut combined = prefix_effs.to_vec();
                combined.extend_from_slice(&m.body);
                combined
            } else {
                m.body.clone()
            };
            let hoisted_mode_body = hoist_delayed_trigger_target_subject(&mode_effs);
            let mut mb = lower_effect_body(&hoisted_mode_body, ctx)?;
            patch_missing_add_mana_player_target(&mode_effs, &mut mb);
            if mb.instructions.is_empty() {
                return Err(LoweringError::Unsupported("v2:spell:modal-empty-mode"));
            }
            lowered_modes.push(mb);
        }
        let first = lowered_modes.remove(0);
        return Ok((
            first,
            Some(SpellModes {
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
            }),
        ));
    }

    // 3. Straight-line spell body.
    match lower_effect_body(effects, ctx) {
        Ok(mut body) => {
            patch_missing_add_mana_player_target(effects, &mut body);
            Ok((body, None))
        }
        Err(LoweringError::Unsupported("v2:multiple-distinct-targets")) => {
            if let Some(mut body) = try_lower_multi_target_spell_fallback(effects, ctx) {
                patch_missing_add_mana_player_target(effects, &mut body);
                Ok((body, None))
            } else {
                Err(LoweringError::Unsupported("v2:multiple-distinct-targets"))
            }
        }
        Err(err) => Err(err),
    }
}

fn lower_loyalty_ability(
    delta: v2::LoyaltyDelta,
    body: &[v2::Effect],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let mut inline_restrictions = Vec::new();
    let mut exec_effects = Vec::with_capacity(body.len());
    for eff in body {
        if let v2::Effect::Restriction(rs) = eff {
            inline_restrictions.extend(rs.iter().cloned());
        } else if matches!(
            eff,
            v2::Effect::RestrictionNote(v2::EffectRestrictionNote::DoThisOnlyOnceEachTurn)
        ) {
            inline_restrictions.push(v2::ActivationRestriction::OnceEachTurn);
        } else {
            exec_effects.push(eff.clone());
        }
    }
    let restriction = lower_activation_restrictions(&inline_restrictions, ctx)?;
    let (exec_body, modes) = if let Some(mc) = extract_conditional_modal_choice(&exec_effects) {
        let prefix_effs = mc.prefix;
        let m_list = mc.modes;
        let suffix_effs = mc.suffix;
        if m_list.len() < 2 {
            return Err(LoweringError::Unsupported("v2:loyalty:modal-too-few"));
        }
        let modal_spec = lower_conditional_modal_choice_spec(
            mc.base_count,
            mc.conditional_alt,
            m_list.len(),
            ctx,
        )?;
        let prefix = if prefix_effs.is_empty() {
            None
        } else {
            let pb = lower_effect_body(prefix_effs, ctx)?;
            if *pb.target != BodyTarget::None {
                return Err(LoweringError::Unsupported("v2:loyalty:modal-prefix-target"));
            }
            Some(Box::new(pb))
        };
        let suffix = if suffix_effs.is_empty() {
            None
        } else {
            let sb = lower_effect_body(suffix_effs, ctx)?;
            if *sb.target != BodyTarget::None {
                return Err(LoweringError::Unsupported("v2:loyalty:modal-suffix-target"));
            }
            Some(Box::new(sb))
        };
        let mut lowered = Vec::with_capacity(m_list.len());
        let mode_flow_snap = ctx.snapshot_mode_flow_state();
        for m in m_list {
            ctx.restore_mode_flow_state(&mode_flow_snap);
            let hoisted_mode_body = hoist_delayed_trigger_target_subject(&m.body);
            let mut mb = lower_effect_body(&hoisted_mode_body, ctx)?;
            patch_missing_add_mana_player_target(&m.body, &mut mb);
            lowered.push(mb);
        }
        ctx.restore_mode_flow_state(&mode_flow_snap);
        let first = lowered.remove(0);
        (
            first,
            Some(SpellModes {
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
                additional: lowered,
                dynamic_count: modal_spec.dynamic_count,
                random: false,
                up_to_x: false,
                kicked_count: modal_spec.kicked_count,
            }),
        )
    } else {
        let hoisted_exec = hoist_delayed_trigger_target_subject(&exec_effects);
        let mut eb = lower_effect_body(&hoisted_exec, ctx)?;
        patch_missing_add_mana_player_target(&exec_effects, &mut eb);
        (eb, None)
    };

    let id = ctx.alloc_activated_id();
    match delta {
        v2::LoyaltyDelta::Fixed(n) => {
            program
                .activation_tables
                .loyalty_costs
                .insert(id, i32::from(n));
        }
        v2::LoyaltyDelta::MinusX => {
            program.activation_tables.loyalty_costs.insert(id, 0);
            program.activation_tables.variable_loyalty_costs.insert(id);
        }
    }
    if let Some(res) = restriction {
        program.activation_tables.restrictions.insert(id, res);
    }
    if let Some(m) = modes {
        program.activation_tables.modes.insert(id, m);
    }
    program.activated.push(ActivatedAbility {
        id,
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: exec_body,
    });
    Ok(())
}

fn is_declare_attackers_step_restriction(r: &v2::ActivationRestriction) -> bool {
    matches!(
        r,
        v2::ActivationRestriction::DuringCombatStep(v2::CombatStepKind::DeclareAttackers)
    ) || matches!(
        r,
        v2::ActivationRestriction::OnlyIf(cond)
            if matches!(
                cond.as_ref(),
                v2::ConditionExpr::EventCheck(v2::EventCheckKind::DuringStep(
                    spellwake_oracle_compiler::ast::TurnStepAst::DeclareAttackers
                ))
            )
    )
}

fn is_you_attacked_this_step_cond(cond: &v2::ConditionExpr) -> bool {
    matches!(
        cond,
        v2::ConditionExpr::PlayerCheck {
            player: v2::PlayerRef::You,
            kind: v2::PlayerConditionKind::AttackedThisStep,
        }
    )
}

fn is_declare_attackers_cond(cond: &v2::ConditionExpr) -> bool {
    matches!(
        cond,
        v2::ConditionExpr::EventCheck(v2::EventCheckKind::DuringStep(
            spellwake_oracle_compiler::ast::TurnStepAst::DeclareAttackers
        ))
    )
}

fn lower_cast_timing_restrictions(
    restrictions: &[v2::ActivationRestriction],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<CastTimingRestriction>> {
    if restrictions.is_empty() {
        return Ok(None);
    }
    let has_declare_attackers = restrictions
        .iter()
        .any(is_declare_attackers_step_restriction);
    let has_attacked_this_step = restrictions.iter().any(|r| {
        matches!(
            r,
            v2::ActivationRestriction::OnlyIf(cond) if is_you_attacked_this_step_cond(cond)
        )
    });
    let combine_attacked_step = has_declare_attackers && has_attacked_this_step;
    let mut emitted_attacked_step = false;
    let mut items = Vec::with_capacity(restrictions.len());
    for r in restrictions {
        if combine_attacked_step
            && (is_declare_attackers_step_restriction(r)
                || matches!(
                    r,
                    v2::ActivationRestriction::OnlyIf(cond) if is_you_attacked_this_step_cond(cond)
                ))
        {
            if !emitted_attacked_step {
                items.push(CastTimingRestriction::DuringDeclareAttackersIfAttacked);
                emitted_attacked_step = true;
            }
            continue;
        }
        items.push(lower_single_cast_timing_restriction(r, ctx)?);
    }
    if items.len() == 1 {
        Ok(items.pop())
    } else {
        Ok(Some(CastTimingRestriction::All(items)))
    }
}

fn lower_single_cast_timing_restriction(
    r: &v2::ActivationRestriction,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<CastTimingRestriction> {
    match r {
        v2::ActivationRestriction::AsSorcery => Ok(CastTimingRestriction::Sorcery),
        v2::ActivationRestriction::AnywhereAnytime => Err(LoweringError::Unsupported(
            "v2:cast-timing:anywhere-anytime",
        )),
        v2::ActivationRestriction::DuringYourTurn => Ok(CastTimingRestriction::DuringYourTurn),
        v2::ActivationRestriction::DuringYourUpkeep => {
            Ok(CastTimingRestriction::DuringOwnStep(Step::Upkeep))
        }
        v2::ActivationRestriction::DuringCombat => Ok(CastTimingRestriction::DuringCombat),
        v2::ActivationRestriction::DuringEndOfCombat => {
            Ok(CastTimingRestriction::DuringStep(Step::EndCombat))
        }
        v2::ActivationRestriction::BeforeCombat => Ok(CastTimingRestriction::BeforeCombat),
        v2::ActivationRestriction::DuringCombatBeforeBlockers => {
            Ok(CastTimingRestriction::DuringCombatBeforeBlockers)
        }
        v2::ActivationRestriction::BeforeAttackers => {
            Ok(CastTimingRestriction::BeforeAttackersDeclared)
        }
        v2::ActivationRestriction::DuringCombatStep(step) => match step {
            v2::CombatStepKind::DeclareAttackers => {
                Ok(CastTimingRestriction::DuringDeclareAttackers)
            }
            v2::CombatStepKind::DeclareBlockers => Ok(CastTimingRestriction::DuringDeclareBlockers),
            v2::CombatStepKind::CombatDamage => {
                Ok(CastTimingRestriction::DuringStep(Step::CombatDamage))
            }
        },
        v2::ActivationRestriction::OnlyIf(cond) => match cond.as_ref() {
            v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn) => {
                Ok(CastTimingRestriction::DuringYourTurn)
            }
            v2::ConditionExpr::Not(inner)
                if matches!(
                    inner.as_ref(),
                    v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)
                ) =>
            {
                Ok(CastTimingRestriction::DuringOpponentsTurn)
            }
            v2::ConditionExpr::EventCheck(v2::EventCheckKind::DuringStep(step)) => {
                Ok(CastTimingRestriction::DuringStep(lower_step(*step)?))
            }
            v2::ConditionExpr::And(a, b)
                if (is_declare_attackers_cond(a) && is_you_attacked_this_step_cond(b))
                    || (is_declare_attackers_cond(b) && is_you_attacked_this_step_cond(a)) =>
            {
                Ok(CastTimingRestriction::DuringDeclareAttackersIfAttacked)
            }
            other => {
                let rc = lower_resolution_condition(other, ctx)?;
                if !rc.is_world_evaluable() {
                    return Err(LoweringError::Unsupported("v2:spell:cast-timing-nonworld"));
                }
                Ok(CastTimingRestriction::Condition(Box::new(rc)))
            }
        },
        v2::ActivationRestriction::Or(a, b) => {
            let lhs = lower_single_cast_timing_restriction(a, ctx)?;
            let rhs = lower_single_cast_timing_restriction(b, ctx)?;
            Ok(CastTimingRestriction::Any(vec![lhs, rhs]))
        }
        v2::ActivationRestriction::OnceEachTurn
        | v2::ActivationRestriction::MaxTimesPerTurn(_)
        | v2::ActivationRestriction::Once
        | v2::ActivationRestriction::PowerUp
        | v2::ActivationRestriction::AllowedPlayer(_)
        | v2::ActivationRestriction::AsInstant
        | v2::ActivationRestriction::ControlledContinuously
        | v2::ActivationRestriction::Boast
        | v2::ActivationRestriction::TimeOfDay { .. }
        | v2::ActivationRestriction::AnyZone => Err(LoweringError::Unsupported(
            "v2:spell:cast-timing-restriction",
        )),
    }
}

fn lower_saga_chapter_ability(
    chapters: &[u8],
    body: &[v2::Effect],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if chapters.is_empty() {
        return Err(LoweringError::Unsupported("v2:saga:empty-chapters"));
    }
    for &ch in chapters {
        if !(1..=6).contains(&ch) {
            return Err(LoweringError::Unsupported("v2:saga:chapter-out-of-range"));
        }
    }
    let exec_body = lower_triggered_body(body, None, ctx)?;

    for &ch in chapters {
        program.triggered.push(TriggeredAbility {
            id: ctx.alloc_triggered_id(),
            condition: TriggerSpec::counters_changed(
                ObjectFilter::self_object(),
                CounterTriggerKind::SagaChapter(ch),
            ),
            grouping: TriggerGrouping::EachOccurrence,
            body: exec_body.clone(),
        });
    }
    Ok(())
}

fn lower_case_solve_condition(
    cond: &v2::ConditionExpr,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if program.permanent().is_none() {
        return Err(LoweringError::Unsupported("v2:ability:case-solve"));
    }
    let prev_in_trigger = ctx.in_trigger;
    let prev_has_participant = ctx.trigger_has_participant;
    let prev_is_spell_cast = ctx.trigger_is_spell_cast;
    let prev_is_stack_entry = ctx.trigger_is_stack_entry;
    let prev_self_antecedent = ctx.self_antecedent;
    ctx.in_trigger = true;
    ctx.trigger_has_participant = false;
    ctx.trigger_is_spell_cast = false;
    ctx.trigger_is_stack_entry = false;
    ctx.self_antecedent = true;
    let rc_res = lower_resolution_condition(cond, ctx);
    ctx.in_trigger = prev_in_trigger;
    ctx.trigger_has_participant = prev_has_participant;
    ctx.trigger_is_spell_cast = prev_is_spell_cast;
    ctx.trigger_is_stack_entry = prev_is_stack_entry;
    ctx.self_antecedent = prev_self_antecedent;
    let rc = rc_res?;
    if !rc.is_trigger_world_evaluable() {
        return Err(LoweringError::Unsupported("v2:ability:case-solve-cond"));
    }
    let gate = spellwake_engine::toolbox::ConditionExpr::and(
        spellwake_engine::toolbox::ConditionExpr::source_is_unsolved(),
        spellwake_engine::toolbox::ConditionExpr::from_resolution(rc),
    );
    program.triggered.push(TriggeredAbility {
        id: ctx.alloc_triggered_id(),
        condition: TriggerSpec::step_began(Step::End, PlayerRelation::Controller)
            .only_if_rechecked(gate),
        grouping: TriggerGrouping::EachOccurrence,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutateObject(Box::new(
                MutateObjectSpec::solve_case(),
            ))],
        ),
    });
    Ok(())
}

fn lower_status_gated_subface(
    subface: &CompiledFaceV2,
    gate_cond: spellwake_engine::toolbox::ConditionExpr,
    unsupported_tag: &'static str,
    ungated_tag: &'static str,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if !subface.is_ok() {
        return Err(LoweringError::ParseIncomplete);
    }
    if program.permanent().is_none() || !subface.spell_effects.is_empty() {
        return Err(LoweringError::Unsupported(unsupported_tag));
    }

    let prev_act_len = program.activated.len();
    let prev_mana_len = program.mana.len();
    let prev_trig_len = program.triggered.len();
    let prev_zone_rep_len = program.zone_replacements.len();
    let prev_entry_counter_len = program.entry_counter_abilities.len();
    let prev_cast_red_len = program.cast_reductions.len();
    let prev_entry_tap = program.permanent().and_then(|p| p.entry_tap);
    let prev_entry_copy = program.entry_copy.clone();
    let prev_entry_tap_unless = program.entry_tap_unless.clone();
    let prev_attack_req = program.attack_requirement;
    let prev_add_attack_reqs = program.additional_attack_requirements.len();
    let prev_combat_limits = program.combat_limits;

    let mut existing_static_ids = BTreeSet::new();
    if let Some(ref c) = program.continuous {
        existing_static_ids.insert(c.id());
    }
    for a in &program.additional_battlefield_abilities {
        existing_static_ids.insert(a.id());
    }

    if !subface.keywords.is_empty() {
        let parts = lower_granted_keywords(&subface.keywords, ctx)?;
        if parts.has_ability_change() {
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: PermanentSelector {
                        controller: ControllerSelector::SourceItself,
                        ..PermanentSelector::default()
                    },
                    parts: StaticParts(vec![StaticPart::Abilities(parts.ability_change)]),
                },
                None,
            )?;
        }
        program.triggered.extend(parts.extra_triggers);
        for (ab, res) in parts.extra_activated {
            if let Some(r) = res {
                program.activation_tables.restrictions.insert(ab.id, r);
            }
            program.activated.push(ab);
        }
        for entry in parts.extra_activated_restricted {
            let id = entry.ability.id;
            if let Some(r) = entry.restriction {
                program.activation_tables.restrictions.insert(id, r);
            }
            if !entry.extra_costs.is_empty() {
                program
                    .activation_tables
                    .extra_costs
                    .insert(id, entry.extra_costs);
            }
            if !entry.hybrid_symbols.is_empty() {
                program
                    .activation_tables
                    .hybrid_symbols
                    .insert(id, entry.hybrid_symbols);
            }
            program.activated.push(entry.ability);
        }
    }

    for rep in &subface.replacements {
        lower_replacement_into_program(rep, program, ctx)?;
    }
    for st in &subface.statics {
        lower_static_into_program(st, program, ctx)?;
    }
    for ab in &subface.abilities {
        match ab {
            v2::Ability::Activated {
                cost,
                body,
                restrictions,
            } => {
                let fused = fuse_create_token_grant_ability(body);
                lower_activated_ability(cost, &fused, restrictions, program, ctx)?;
            }
            v2::Ability::Triggered { trigger, body } => {
                let fused = normalize_triggered_body_effects(trigger, body);
                let is_attachment = program
                    .permanent()
                    .and_then(|p| p.attachment.as_ref())
                    .is_some();
                let lowered = lower_triggered_ability(trigger, &fused, is_attachment, ctx)?;
                program.triggered.extend(lowered);
            }
            v2::Ability::Loyalty { .. }
            | v2::Ability::SagaChapter { .. }
            | v2::Ability::TableRow { .. }
            | v2::Ability::StickerRow { .. }
            | v2::Ability::CaseSolveCondition(_)
            | v2::Ability::CaseSolved(_)
            | v2::Ability::InfinityHarnessed(_)
            | v2::Ability::DungeonRoom { .. }
            | v2::Ability::AugmentTriggerHeader(_)
            | v2::Ability::AugmentActivatedHeader(_) => {
                return Err(LoweringError::Unsupported(unsupported_tag));
            }
        }
    }

    // Fail closed if any gated sub-ability mutated ungated permanent-level fields.
    if program.mana.len() != prev_mana_len
        || program.zone_replacements.len() != prev_zone_rep_len
        || program.entry_counter_abilities.len() != prev_entry_counter_len
        || program.cast_reductions.len() != prev_cast_red_len
        || program.permanent().and_then(|p| p.entry_tap) != prev_entry_tap
        || program.entry_copy != prev_entry_copy
        || program.entry_tap_unless != prev_entry_tap_unless
        || program.attack_requirement != prev_attack_req
        || program.additional_attack_requirements.len() != prev_add_attack_reqs
        || program.combat_limits != prev_combat_limits
    {
        return Err(LoweringError::Unsupported(ungated_tag));
    }

    // Gate every newly added static ability with `gate_cond`.
    let mut added_static_ids = Vec::new();
    if let Some(ref c) = program.continuous
        && !existing_static_ids.contains(&c.id())
    {
        added_static_ids.push(c.id());
    }
    for a in &program.additional_battlefield_abilities {
        if !existing_static_ids.contains(&a.id()) {
            added_static_ids.push(a.id());
        }
    }
    for id in added_static_ids {
        let combined = match program.static_conditions.remove(&id) {
            Some(prev) => spellwake_engine::toolbox::ConditionExpr::and(gate_cond.clone(), prev),
            None => gate_cond.clone(),
        };
        program.static_conditions.insert(id, combined);
    }

    // Gate every newly added activated ability with `ActivationRestriction::condition(gate_cond)`.
    for added in &program.activated[prev_act_len..] {
        let existing = program.activation_tables.restrictions.remove(&added.id);
        program.activation_tables.restrictions.insert(
            added.id,
            combine_restrictions(
                existing,
                ActivationRestriction::condition(gate_cond.clone()),
            ),
        );
    }

    // Gate every newly added triggered ability with `gate_cond` as an intervening-if condition.
    for tr in &mut program.triggered[prev_trig_len..] {
        tr.condition.intervening_if = match tr.condition.intervening_if.take() {
            Some(existing) => Some(spellwake_engine::toolbox::ConditionExpr::and(
                gate_cond.clone(),
                existing,
            )),
            None => Some(gate_cond.clone()),
        };
    }

    Ok(())
}

fn lower_leveler_statics(
    compiled: &CompiledFaceV2,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    // Only lower Leveler faces whose band-gated lines are all carried in `compiled.statics`.
    // When non-LevelUp keywords, abilities, or replacements are present on a Leveler face,
    // `CompiledFaceV2` flattens them out of their level bands, so fail closed honestly.
    let only_level_up_keywords = compiled
        .keywords
        .iter()
        .all(|k| k.kind == v2::KeywordKind::LevelUp);
    if !only_level_up_keywords
        || !compiled.abilities.is_empty()
        || !compiled.replacements.is_empty()
    {
        return Err(LoweringError::Unsupported("v2:static-level-structure"));
    }

    let mut current_band_cond: Option<spellwake_engine::toolbox::ConditionExpr> = None;
    for st in &compiled.statics {
        match st {
            v2::StaticAbility::LevelStructure(v2::LevelMarker::Band { min, max }) => {
                if let Some(hi) = *max
                    && hi < *min
                {
                    return Err(LoweringError::Unsupported("v2:static-level-structure"));
                }
                let at_least_min =
                    spellwake_engine::toolbox::ConditionExpr::source_counter_at_least(
                        EngineCounterKind::Level,
                        u16::from(*min),
                    );
                let cond = if let Some(hi) = *max {
                    let upper_excl = u16::from(hi)
                        .checked_add(1)
                        .ok_or(LoweringError::Unsupported("v2:static-level-structure"))?;
                    spellwake_engine::toolbox::ConditionExpr::and(
                        at_least_min,
                        spellwake_engine::toolbox::ConditionExpr::Not(Box::new(
                            spellwake_engine::toolbox::ConditionExpr::source_counter_at_least(
                                EngineCounterKind::Level,
                                upper_excl,
                            ),
                        )),
                    )
                } else {
                    at_least_min
                };
                current_band_cond = Some(cond);
            }
            v2::StaticAbility::LevelStructure(v2::LevelMarker::BasePT(p, t)) => {
                let Some(cond) = current_band_cond.as_ref() else {
                    return Err(LoweringError::Unsupported("v2:static-level-structure"));
                };
                push_static_ability(
                    program,
                    StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: PermanentSelector {
                            controller: ControllerSelector::SourceItself,
                            ..PermanentSelector::default()
                        },
                        parts: StaticParts(vec![StaticPart::SetPT(NumericPair {
                            power: NumericExpression::Literal(RulesInteger::from(i64::from(*p))),
                            toughness: NumericExpression::Literal(RulesInteger::from(i64::from(
                                *t,
                            ))),
                        })]),
                    },
                    Some(cond.clone()),
                )?;
            }
            v2::StaticAbility::LevelStructure(_) => {
                return Err(LoweringError::Unsupported("v2:static-level-structure"));
            }
            other => {
                if let Some(cond) = current_band_cond.as_ref() {
                    let mut existing_ids = BTreeSet::new();
                    if let Some(ref c) = program.continuous {
                        existing_ids.insert(c.id());
                    }
                    for a in &program.additional_battlefield_abilities {
                        existing_ids.insert(a.id());
                    }
                    lower_static_into_program(other, program, ctx)?;
                    let mut added_ids = Vec::new();
                    if let Some(ref c) = program.continuous
                        && !existing_ids.contains(&c.id())
                    {
                        added_ids.push(c.id());
                    }
                    for a in &program.additional_battlefield_abilities {
                        if !existing_ids.contains(&a.id()) {
                            added_ids.push(a.id());
                        }
                    }
                    if added_ids.is_empty() {
                        return Err(LoweringError::Unsupported("v2:static-level-structure"));
                    }
                    for id in added_ids {
                        if let Some(prev) = program.static_conditions.remove(&id) {
                            program.static_conditions.insert(
                                id,
                                spellwake_engine::toolbox::ConditionExpr::and(prev, cond.clone()),
                            );
                        } else {
                            program.static_conditions.insert(id, cond.clone());
                        }
                    }
                } else {
                    lower_static_into_program(other, program, ctx)?;
                }
            }
        }
    }
    Ok(())
}

fn extract_class_level_up_level(body: &[v2::Effect]) -> Option<u8> {
    let mut found: Option<u8> = None;
    for eff in body {
        match eff {
            v2::Effect::Restriction(_) => {}
            v2::Effect::ApplyContinuous {
                effect,
                duration: v2::Duration::Permanent | v2::Duration::Instant,
            } => match effect.as_ref() {
                v2::StaticAbility::LevelStructure(v2::LevelMarker::ClassLevel(lvl))
                    if *lvl >= 2 =>
                {
                    if found.replace(*lvl).is_some() {
                        return None;
                    }
                }
                v2::StaticAbility::ActivationCostModifier {
                    less: true,
                    condition: None,
                    ..
                } => {}
                _ => return None,
            },
            _ => return None,
        }
    }
    found
}

fn expand_other_die_result_table_grants(
    body: &[v2::Effect],
    rows: &[(u16, u16, &[v2::KeywordSpec])],
) -> Option<Vec<v2::Effect>> {
    let mut expanded = Vec::with_capacity(body.len() + rows.len());
    let mut changed = false;
    for eff in body {
        if let v2::Effect::ForEach {
            over: v2::ForEachDomain::OtherDieResult,
            body: inner,
        } = eff
            && let [
                v2::Effect::MutateObject {
                    subject,
                    mutation: v2::ObjectMutation::GainIndicatedAbilityFromDieTable,
                    duration,
                },
            ] = inner.as_slice()
        {
            for &(min, max, kws) in rows {
                for val in min..=max {
                    let Ok(die_val) = u8::try_from(val) else {
                        return None;
                    };
                    expanded.push(v2::Effect::ForEach {
                        over: v2::ForEachDomain::DieResultValue(die_val),
                        body: vec![v2::Effect::MutateObject {
                            subject: subject.clone(),
                            mutation: v2::ObjectMutation::GrantKeywords(kws.to_vec()),
                            duration: duration.clone(),
                        }],
                    });
                }
            }
            changed = true;
        } else {
            expanded.push(eff.clone());
        }
    }
    changed.then_some(expanded)
}

fn body_has_empty_die_roll(body: &ExecutableBody) -> bool {
    body.instructions.iter().any(|op| {
        matches!(
            op,
            Instruction::MutatePlayer(spec)
                if matches!(
                    &spec.op,
                    PlayerMutation::RandomEvent(RandomEventOp::RollDie { bands, .. })
                        if bands.is_empty()
                )
        )
    })
}

fn find_die_roll_context(program: &Program) -> Option<(bool, BodyTarget)> {
    if let ProgramKind::Spell(spell) = &program.kind {
        if body_has_empty_die_roll(&spell.body) {
            return Some((false, spell.body.target.as_ref().clone()));
        }
        if let Some(modes) = &spell.modes {
            if let Some(p) = modes.prefix.as_deref()
                && body_has_empty_die_roll(p)
            {
                return Some((false, p.target.as_ref().clone()));
            }
            if let Some(s) = modes.suffix.as_deref()
                && body_has_empty_die_roll(s)
            {
                return Some((false, s.target.as_ref().clone()));
            }
            if let Some(m) = modes.additional.iter().find(|b| body_has_empty_die_roll(b)) {
                return Some((false, m.target.as_ref().clone()));
            }
        }
    }
    if let Some(tr) = program
        .triggered
        .iter()
        .find(|tr| body_has_empty_die_roll(&tr.body))
    {
        return Some((true, tr.body.target.as_ref().clone()));
    }
    if let Some(act) = program
        .activated
        .iter()
        .find(|act| body_has_empty_die_roll(&act.body))
    {
        return Some((false, act.body.target.as_ref().clone()));
    }
    None
}

fn attach_die_roll_bands_in_body(body: &mut ExecutableBody, bands: &[DieRollBand]) -> bool {
    let mut attached = false;
    for op in &mut body.instructions {
        if let Instruction::MutatePlayer(spec) = op
            && let PlayerMutation::RandomEvent(RandomEventOp::RollDie {
                bands: target_bands,
                ..
            }) = &mut spec.op
            && target_bands.is_empty()
        {
            *target_bands = bands.to_vec();
            attached = true;
        }
    }
    attached
}

fn attach_die_roll_bands(program: &mut Program, bands: &[DieRollBand]) -> bool {
    let mut attached = false;
    if let ProgramKind::Spell(spell) = &mut program.kind {
        attached |= attach_die_roll_bands_in_body(&mut spell.body, bands);
        if let Some(modes) = &mut spell.modes {
            if let Some(p) = &mut modes.prefix {
                attached |= attach_die_roll_bands_in_body(p, bands);
            }
            if let Some(s) = &mut modes.suffix {
                attached |= attach_die_roll_bands_in_body(s, bands);
            }
            for m in &mut modes.additional {
                attached |= attach_die_roll_bands_in_body(m, bands);
            }
        }
    }
    for tr in &mut program.triggered {
        attached |= attach_die_roll_bands_in_body(&mut tr.body, bands);
    }
    for act in &mut program.activated {
        attached |= attach_die_roll_bands_in_body(&mut act.body, bands);
    }
    attached
}

fn lower_die_roll_band_body(
    effs: &[v2::Effect],
    enclosing_target: BodyTarget,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ExecutableBody> {
    let fused_effs = fuse_create_token_grant_ability(effs);
    if enclosing_target == BodyTarget::None {
        let prev_self = ctx.self_antecedent;
        ctx.self_antecedent = true;
        let res = lower_effect_body(&fused_effs, ctx);
        ctx.self_antecedent = prev_self;
        return res;
    }
    if fused_effs.is_empty() {
        return Err(LoweringError::Unsupported("v2:empty-effect-body"));
    }
    let prev_has_obj = ctx.has_object_target;
    let prev_has_spell = ctx.has_spell_target;
    let prev_player_target = ctx.last_player_target;
    let prev_last_moved = ctx.last_moved_binding;
    let prev_last_unchosen = ctx.last_unchosen_binding;
    let prev_last_succeeded = ctx.last_succeeded_binding;
    let prev_self = ctx.self_antecedent;
    let prev_delayed = ctx.delayed_tag_key.clone();
    let prev_damage_self = ctx.last_damage_was_self;
    let prev_zone_put = ctx.last_zone_put;
    let prev_cf_depth = ctx.inside_control_flow_depth;

    ctx.has_object_target = target_is_object_like(&enclosing_target);
    ctx.has_spell_target = super::atoms::target_is_spell_like(&enclosing_target);
    ctx.last_player_target = matches!(enclosing_target, BodyTarget::Player { .. })
        .then_some(ResolvingPlayer::TargetPlayer);
    ctx.last_moved_binding = None;
    ctx.last_unchosen_binding = None;
    ctx.last_succeeded_binding = None;
    ctx.self_antecedent = false;
    ctx.delayed_tag_key = None;
    ctx.last_damage_was_self = false;
    ctx.last_zone_put = None;
    ctx.inside_control_flow_depth = 0;

    let mut band_acc = BodyAcc::new();
    band_acc.target = enclosing_target.clone();
    band_acc.target_set = true;
    let res = lower_effects_into(&fused_effs, &mut band_acc, ctx);

    ctx.has_object_target = prev_has_obj;
    ctx.has_spell_target = prev_has_spell;
    ctx.last_player_target = prev_player_target;
    ctx.last_moved_binding = prev_last_moved;
    ctx.last_unchosen_binding = prev_last_unchosen;
    ctx.last_succeeded_binding = prev_last_succeeded;
    ctx.self_antecedent = prev_self;
    ctx.delayed_tag_key = prev_delayed;
    ctx.last_damage_was_self = prev_damage_self;
    ctx.last_zone_put = prev_zone_put;
    ctx.inside_control_flow_depth = prev_cf_depth;

    res?;
    if band_acc.target != enclosing_target
        || band_acc.target_bounds.is_some()
        || band_acc.up_to_one
        || band_acc.x_target_count
        || band_acc.up_to_x_target_count
    {
        return Err(LoweringError::Unsupported("v2:ability:table-row-target"));
    }
    // Engine validation requires each die-roll band body to carry BodyTarget::None and inherits
    // the enclosing body's target during validation and resolution.
    band_acc.target = BodyTarget::None;
    band_acc.target_set = false;
    band_acc.into_body()
}

fn lower_die_roll_table_rows(
    table_rows: &[(u16, Option<u16>, bool, &v2::TableRowPayload)],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let Some((in_trigger, enclosing_target)) = find_die_roll_context(program) else {
        return Err(LoweringError::Unsupported("v2:ability:table-row"));
    };
    let mut bands = Vec::with_capacity(table_rows.len());
    let mut prior_band_token: Option<v2::Effect> = None;
    let prev_in_trigger = ctx.in_trigger;
    ctx.in_trigger = in_trigger;
    for &(min, max_opt, open_ended, payload) in table_rows {
        let max = match max_opt {
            Some(hi) => hi,
            None if open_ended => u16::MAX,
            None => min,
        };
        if min > max {
            ctx.in_trigger = prev_in_trigger;
            return Err(LoweringError::Unsupported("v2:ability:table-row-range"));
        }
        let (row_effs_owned, filter_only) = match payload {
            v2::TableRowPayload::Effects(effs) => (effs.clone(), None),
            v2::TableRowPayload::Filter(flt) => (Vec::new(), Some(flt.as_ref())),
            _ => {
                ctx.in_trigger = prev_in_trigger;
                return Err(LoweringError::Unsupported("v2:ability:table-row"));
            }
        };
        if let Some(flt) = filter_only {
            let Some(search_spec) = ctx.pending_die_table_search else {
                ctx.in_trigger = prev_in_trigger;
                return Err(LoweringError::Unsupported("v2:ability:table-row"));
            };
            let dest = match search_spec.destination {
                v2::ZoneKind::Hand => spellwake_engine::toolbox::ZoneDest::Hand,
                _ => {
                    ctx.in_trigger = prev_in_trigger;
                    return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
                }
            };
            let mut band_acc = BodyAcc::new();
            let ps = match crate::v2_lowering::atoms::lower_player_ref(
                search_spec.player,
                &mut band_acc,
                ctx,
            ) {
                Ok(p) => p,
                Err(err) => {
                    ctx.in_trigger = prev_in_trigger;
                    return Err(err);
                }
            };
            let eng_flt = match crate::v2_lowering::filter::lower_object_filter(flt, ctx) {
                Ok(f) => f,
                Err(err) => {
                    ctx.in_trigger = prev_in_trigger;
                    return Err(err);
                }
            };
            band_acc.push(Instruction::ZoneOp(Box::new(
                spellwake_engine::toolbox::ZoneOpSpec {
                    source: spellwake_engine::toolbox::ObjectQuery::zone(
                        spellwake_engine::toolbox::QueryZone::Library(Box::new(ps.clone())),
                        eng_flt,
                    ),
                    selection: spellwake_engine::toolbox::ZoneSelection::Prompt {
                        chooser: ps.clone(),
                        min: Box::new(EngineValueExpr::literal(0)),
                        max: Box::new(EngineValueExpr::literal(1)),
                        constraint: None,
                        category: spellwake_engine::toolbox::ChoiceCategory::Search,
                        hidden: true,
                    },
                    destination: dest,
                    bind_moved: None,
                    bind_snapshots: None,
                    bind_unchosen: None,
                    bind_succeeded: None,
                    tag_moved: None,
                    shuffle_library: if search_spec.shuffle { Some(ps) } else { None },
                    attacking_defender: None,
                    blocking_attacker: None,
                    append_bindings: false,
                    conditional_entering_counters: Vec::new(),
                    enter_with_noted_counters: false,
                    post_exile_grant: None,
                    actor: None,
                    require_exact_min: false,
                },
            )));
            let band_body = match band_acc.into_body() {
                Ok(b) => b,
                Err(err) => {
                    ctx.in_trigger = prev_in_trigger;
                    return Err(err);
                }
            };
            bands.push(DieRollBand {
                min,
                max,
                body: band_body,
                roll_again: None,
                roll_again_times: 1,
            });
            continue;
        }
        let mut row_effs = row_effs_owned;
        let mut roll_again = None;
        let mut roll_again_times: u8 = 1;
        if let Some(last) = row_effs.last() {
            match last {
                v2::Effect::Optional { body, .. }
                    if matches!(
                        body.as_slice(),
                        [v2::Effect::MutatePlayer {
                            mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::RollAgain),
                            ..
                        }]
                    ) =>
                {
                    row_effs.pop();
                    roll_again = Some(true);
                }
                v2::Effect::MutatePlayer {
                    mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::RollAgain),
                    ..
                } => {
                    row_effs.pop();
                    roll_again = Some(false);
                }
                v2::Effect::RepeatProcess {
                    until: None,
                    count: Some(v2::ValueExpr::Const(n)),
                    any_number: false,
                    for_filters,
                } if *n > 0 && for_filters.is_empty() => {
                    if let Ok(times) = u8::try_from(*n) {
                        row_effs.pop();
                        roll_again = Some(false);
                        roll_again_times = times;
                    }
                }
                v2::Effect::ForEach {
                    over: v2::ForEachDomain::Count(v2::ValueExpr::Const(n)),
                    body,
                } if *n > 0
                    && matches!(
                        body.as_slice(),
                        [v2::Effect::MutatePlayer {
                            mutation: v2::PlayerMutation::Action(
                                v2::PlayerActionKind::RepeatProcessOnce
                            ),
                            ..
                        }]
                    ) =>
                {
                    if let Ok(times) = u8::try_from(*n) {
                        row_effs.pop();
                        roll_again = Some(false);
                        roll_again_times = times;
                    }
                }
                _ => {}
            }
        }
        let mut created_in_row = false;
        for eff in &mut row_effs {
            if let v2::Effect::CreateToken {
                count,
                spec: v2::TokenSpec::CopyOf { source, exceptions },
                ..
            } = eff
                && matches!(
                    source.as_ref(),
                    v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatToken)
                )
                && exceptions.is_empty()
                && !created_in_row
                && let Some(v2::Effect::CreateToken {
                    controller: prev_ctrl,
                    spec: prev_spec,
                    modifiers: prev_mods,
                    ..
                }) = &prior_band_token
            {
                let row_count = count.clone();
                *eff = v2::Effect::CreateToken {
                    controller: *prev_ctrl,
                    count: row_count,
                    spec: prev_spec.clone(),
                    modifiers: prev_mods.clone(),
                };
                created_in_row = true;
            } else if matches!(eff, v2::Effect::CreateToken { .. }) {
                prior_band_token = Some(eff.clone());
                created_in_row = true;
            }
        }
        if row_effs.is_empty() && roll_again.is_some() {
            bands.push(DieRollBand {
                min,
                max,
                body: ExecutableBody::new(BodyTarget::None, Vec::new()),
                roll_again,
                roll_again_times,
            });
            continue;
        }
        if matches!(row_effs.as_slice(), [v2::Effect::NoOp]) && roll_again.is_none() {
            continue;
        }
        let body = match lower_die_roll_band_body(&row_effs, enclosing_target.clone(), ctx) {
            Ok(b) => b,
            Err(err) => {
                ctx.in_trigger = prev_in_trigger;
                return Err(err);
            }
        };
        bands.push(DieRollBand {
            min,
            max,
            body,
            roll_again,
            roll_again_times,
        });
    }
    ctx.in_trigger = prev_in_trigger;

    if !attach_die_roll_bands(program, &bands) {
        return Err(LoweringError::Unsupported("v2:ability:table-row"));
    }
    ctx.pending_die_table_dispatch = false;
    ctx.pending_die_table_search = None;
    Ok(())
}

fn lower_leveler_table_rows(
    table_rows: &[(u16, Option<u16>, bool, &v2::TableRowPayload)],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    for &(min, max, _open_ended, payload) in table_rows {
        let v2::TableRowPayload::Face(subface) = payload else {
            return Err(LoweringError::Unsupported("v2:static-level-structure"));
        };
        if let Some(hi) = max
            && hi < min
        {
            return Err(LoweringError::Unsupported("v2:static-level-structure"));
        }
        let at_least_min = spellwake_engine::toolbox::ConditionExpr::source_counter_at_least(
            EngineCounterKind::Level,
            min,
        );
        let band_cond = if let Some(hi) = max {
            let upper_excl = hi
                .checked_add(1)
                .ok_or(LoweringError::Unsupported("v2:static-level-structure"))?;
            spellwake_engine::toolbox::ConditionExpr::and(
                at_least_min,
                spellwake_engine::toolbox::ConditionExpr::Not(Box::new(
                    spellwake_engine::toolbox::ConditionExpr::source_counter_at_least(
                        EngineCounterKind::Level,
                        upper_excl,
                    ),
                )),
            )
        } else {
            at_least_min
        };

        let mut base_pt: Option<(i32, i32)> = None;
        let mut clean_face = subface.as_ref().clone();
        clean_face.statics.retain(|st| {
            if let v2::StaticAbility::LevelStructure(v2::LevelMarker::BasePT(p, t)) = st {
                base_pt = Some((*p, *t));
                false
            } else {
                true
            }
        });
        let row_replacements = std::mem::take(&mut clean_face.replacements);

        let (granted, activated_restricted) =
            lower_granted_face_with_restrictions(&clean_face, ctx)?;
        if !granted.static_conditions.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:granted:auxiliary-program-state",
            ));
        }
        if !granted.zone_replacements.is_empty() {
            return Err(LoweringError::Unsupported("v2:granted:replacements"));
        }
        let mut parts: Vec<StaticPart> = Vec::new();
        if !granted.keywords.is_empty() {
            parts.push(StaticPart::Abilities(AbilityChange::grant_keywords(
                granted.keywords,
            )));
        }
        if let Some((p, t)) = base_pt {
            parts.push(StaticPart::SetPT(NumericPair {
                power: NumericExpression::Literal(RulesInteger::from(i64::from(p))),
                toughness: NumericExpression::Literal(RulesInteger::from(i64::from(t))),
            }));
        }
        for tr in granted.triggered {
            parts.push(StaticPart::GrantTrigger(Box::new(tr)));
        }
        for mut ab in granted.activated {
            ab.id = ActivatedAbilityId(0);
            parts.push(StaticPart::GrantActivated(Box::new(ab)));
        }
        for mut entry in activated_restricted {
            entry.ability.id = ActivatedAbilityId(0);
            parts.push(StaticPart::GrantActivatedRestricted {
                ability: Box::new(entry.ability),
                restriction: entry.restriction.map(Box::new),
                extra_costs: entry.extra_costs,
                hybrid_symbols: entry.hybrid_symbols,
                cost_reduction: entry.cost_reduction.map(Box::new),
            });
        }
        for ma in granted.mana {
            let part = match ma.output {
                ManaOutput::Fixed(ref bundle)
                    if bundle.len() == 1
                        && bundle.values().next() == Some(&RulesInteger::from(1)) =>
                {
                    let Some((&color, _)) = bundle.iter().next() else {
                        return Err(LoweringError::Unsupported("v2:static-level-structure"));
                    };
                    StaticPart::GrantFixedColorMana(color)
                }
                ManaOutput::ChooseColor {
                    ref amount,
                    ref colors,
                } if *amount == 1.into()
                    && colors.len() == 5
                    && !colors.contains(&ManaType::Colourless) =>
                {
                    StaticPart::GrantAnyColorMana
                }
                other => StaticPart::GrantMana(Box::new(other)),
            };
            parts.push(part);
        }

        if !parts.is_empty() {
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: PermanentSelector {
                        controller: ControllerSelector::SourceItself,
                        ..PermanentSelector::default()
                    },
                    parts: StaticParts(parts),
                },
                Some(band_cond.clone()),
            )?;
        }
        for st in granted.statics {
            push_static_ability(program, st, Some(band_cond.clone()))?;
        }
        if !row_replacements.is_empty() {
            let mut rep_scratch = Program::artifact(None, Vec::new());
            for rep in &row_replacements {
                lower_replacement_into_program(rep, &mut rep_scratch, ctx)?;
            }
            if !rep_scratch.zone_replacements.is_empty()
                || !rep_scratch.entry_counter_abilities.is_empty()
                || rep_scratch.entry_copy.is_some()
                || rep_scratch.entry_tap_unless.is_some()
                || rep_scratch.permanent().and_then(|p| p.entry_tap).is_some()
                || !rep_scratch.triggered.is_empty()
                || !rep_scratch.activated.is_empty()
                || !rep_scratch.mana.is_empty()
                || !rep_scratch.printed_keywords.is_empty()
                || !rep_scratch.cast_reductions.is_empty()
                || !rep_scratch.additional_cast_costs.is_empty()
                || rep_scratch.conditional_cost.is_some()
            {
                return Err(LoweringError::Unsupported("v2:granted:replacements"));
            }
            let rep_statics: Vec<_> = rep_scratch
                .continuous
                .map(|c| *c)
                .into_iter()
                .chain(rep_scratch.additional_battlefield_abilities)
                .collect();
            if rep_statics.is_empty() {
                return Err(LoweringError::Unsupported("v2:granted:replacements"));
            }
            for st in rep_statics {
                let effective_cond = match rep_scratch.static_conditions.remove(&st.id()) {
                    Some(inner) => {
                        spellwake_engine::toolbox::ConditionExpr::and(band_cond.clone(), inner)
                    }
                    None => band_cond.clone(),
                };
                push_static_ability(program, st, Some(effective_cond))?;
            }
            if !rep_scratch.static_conditions.is_empty() {
                return Err(LoweringError::Unsupported("v2:granted:replacements"));
            }
        }
    }
    Ok(())
}

fn lower_station_table_rows(
    table_rows: &[(u16, Option<u16>, bool, &v2::TableRowPayload)],
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let printed_base_pt = if !program.has_type(CardType::Creature)
        && let ProgramKind::Permanent(perm) = &mut program.kind
        && let Some(PrintedPowerToughness {
            power: PrintedStat::Number(p),
            toughness: PrintedStat::Number(t),
        }) = perm.printed_pt.clone()
    {
        perm.printed_pt = None;
        Some((p, t))
    } else {
        None
    };

    let creature_threshold = printed_base_pt
        .as_ref()
        .and_then(|_| table_rows.iter().map(|(min, _, _, _)| *min).max());

    for &(min, _, _, payload) in table_rows {
        let Some(nz_min) = NonZeroU16::new(min) else {
            return Err(LoweringError::Unsupported("v2:station:zero-threshold"));
        };
        let v2::TableRowPayload::Face(subface) = payload else {
            return Err(LoweringError::Unsupported("v2:ability:table-row"));
        };
        let (granted, activated_restricted) = lower_granted_face_with_restrictions(subface, ctx)?;
        if !granted.static_conditions.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:granted:auxiliary-program-state",
            ));
        }
        if !granted.zone_replacements.is_empty() {
            return Err(LoweringError::Unsupported("v2:granted:replacements"));
        }
        let mut parts: Vec<StaticPart> = Vec::new();

        if creature_threshold == Some(min)
            && let Some((ref p, ref t)) = printed_base_pt
        {
            parts.push(StaticPart::Type(StaticTypeChange {
                types: TypeOperation::Add(BTreeSet::from([CardType::Creature])),
                supertypes: TypeOperation::Keep,
                subtypes: SubtypeOperation::Keep,
                land_subtypes: SubtypeOperation::Keep,
            }));
            if !granted.keywords.is_empty() {
                parts.push(StaticPart::Abilities(AbilityChange::grant_keywords(
                    granted.keywords,
                )));
            }
            parts.push(StaticPart::SetPT(NumericPair {
                power: NumericExpression::Literal(p.clone()),
                toughness: NumericExpression::Literal(t.clone()),
            }));
        } else if !granted.keywords.is_empty() {
            parts.push(StaticPart::Abilities(AbilityChange::grant_keywords(
                granted.keywords,
            )));
        }

        for tr in granted.triggered {
            parts.push(StaticPart::GrantTrigger(Box::new(tr)));
        }
        for mut ab in granted.activated {
            ab.id = ActivatedAbilityId(0);
            parts.push(StaticPart::GrantActivated(Box::new(ab)));
        }
        for mut entry in activated_restricted {
            entry.ability.id = ActivatedAbilityId(0);
            parts.push(StaticPart::GrantActivatedRestricted {
                ability: Box::new(entry.ability),
                restriction: entry.restriction.map(Box::new),
                extra_costs: entry.extra_costs,
                hybrid_symbols: entry.hybrid_symbols,
                cost_reduction: entry.cost_reduction.map(Box::new),
            });
        }
        for ma in granted.mana {
            let part = match ma.output {
                ManaOutput::Fixed(bundle) if bundle.len() == 1 => {
                    let Some((&color, qty)) = bundle.iter().next() else {
                        return Err(LoweringError::Unsupported("v2:station:complex-mana"));
                    };
                    if *qty != 1.into() {
                        return Err(LoweringError::Unsupported("v2:station:complex-mana"));
                    }
                    StaticPart::GrantFixedColorMana(color)
                }
                ManaOutput::ChooseColor { amount, colors }
                    if amount == 1.into()
                        && colors.len() == 5
                        && !colors.contains(&ManaType::Colourless) =>
                {
                    StaticPart::GrantAnyColorMana
                }
                other => StaticPart::GrantMana(Box::new(other)),
            };
            parts.push(part);
        }

        if !parts.is_empty() {
            push_static_ability(
                program,
                StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: PermanentSelector {
                        station_at: Some(nz_min),
                        ..PermanentSelector::default()
                    },
                    parts: StaticParts(parts),
                },
                None,
            )?;
        }

        if !granted.statics.is_empty() {
            let min_u8 = u8::try_from(min)
                .map_err(|_| LoweringError::Unsupported("v2:station:threshold-u8"))?;
            let cond = spellwake_engine::toolbox::ConditionExpr::source_counter_at_least(
                EngineCounterKind::Charge,
                u16::from(min_u8),
            );
            for st in granted.statics {
                push_static_ability(program, st, Some(cond.clone()))?;
            }
        }
    }

    Ok(())
}

fn single_face_name(name: &str) -> LowerResult<ObjectNames> {
    let english = EnglishCardName::new(name.to_string())
        .map_err(|_| LoweringError::InvalidMetadata("v2:meta:bad-face-name"))?;
    Ok(ObjectNames::single(english))
}

fn lookup_loyalty(
    inventory: Option<&Inventory>,
    oracle_id: Option<&str>,
    face_idx: usize,
) -> (Option<u16>, bool, bool) {
    let Some(raw) = inventory.and_then(|inv| inv.source_loyalty(oracle_id?, face_idx)) else {
        return (None, false, false);
    };
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("X") {
        return (None, true, false);
    }
    if trimmed == "*" {
        return (None, false, true);
    }
    (trimmed.parse::<u16>().ok(), false, false)
}

fn lookup_defense(
    inventory: Option<&Inventory>,
    oracle_id: Option<&str>,
    face_idx: usize,
) -> Option<u16> {
    inventory?
        .source_defense(oracle_id?, face_idx)?
        .parse::<u16>()
        .ok()
}

fn rewrite_player_for_overload(player: v2::PlayerRef, changed: &mut bool) -> v2::PlayerRef {
    match player {
        v2::PlayerRef::TargetPlayer => {
            *changed = true;
            v2::PlayerRef::EachPlayer
        }
        v2::PlayerRef::TargetOpponent => {
            *changed = true;
            v2::PlayerRef::EachOpponent
        }
        other => other,
    }
}

fn rewrite_subject_for_overload(
    subj: &v2::SubjectRef,
    changed: &mut bool,
    last_overloaded_filter: &mut Option<Box<v2::ObjectFilter>>,
) -> LowerResult<v2::SubjectRef> {
    match subj {
        v2::SubjectRef::TargetObject {
            filter,
            count,
            another,
        } => {
            if *another || *count != v2::TargetCount::Exact(1) {
                return Err(LoweringError::Unsupported("v2:kw:overload"));
            }
            *changed = true;
            *last_overloaded_filter = Some(filter.clone());
            Ok(v2::SubjectRef::All(filter.clone()))
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget) => {
            if let Some(filter) = last_overloaded_filter.as_ref() {
                *changed = true;
                Ok(v2::SubjectRef::All(filter.clone()))
            } else {
                Ok(subj.clone())
            }
        }
        v2::SubjectRef::TargetPlayer {
            opponent_only,
            count,
        } => {
            if *count != v2::TargetCount::Exact(1) {
                return Err(LoweringError::Unsupported("v2:kw:overload"));
            }
            *changed = true;
            Ok(v2::SubjectRef::Player(if *opponent_only {
                v2::PlayerRef::EachOpponent
            } else {
                v2::PlayerRef::EachPlayer
            }))
        }
        v2::SubjectRef::Player(p) => Ok(v2::SubjectRef::Player(rewrite_player_for_overload(
            *p, changed,
        ))),
        v2::SubjectRef::AnyTarget | v2::SubjectRef::AnyTargetCounted { .. } => {
            Err(LoweringError::Unsupported("v2:kw:overload"))
        }
        v2::SubjectRef::Compound(parts) => {
            let rewritten = parts
                .iter()
                .map(|p| rewrite_subject_for_overload(p, changed, last_overloaded_filter))
                .collect::<LowerResult<Vec<_>>>()?;
            Ok(v2::SubjectRef::Compound(rewritten))
        }
        other => Ok(other.clone()),
    }
}

fn rewrite_effects_for_overload(effects: &[v2::Effect]) -> LowerResult<(Vec<v2::Effect>, bool)> {
    // Pattern: `Choose target <filter>. For each ... chosen this way, <body>.`
    // Overload replaces "target" with "each", collapsing the choice directly into
    // `ForEach { over: Each(<filter>), body }` (e.g. March of Progress).
    if let [
        v2::Effect::PromptChoice {
            chooser: v2::PlayerRef::You,
            kind:
                v2::ChoiceKind::ChooseObject(v2::SubjectRef::TargetObject {
                    filter,
                    count: v2::TargetCount::Exact(1),
                    another: false,
                }),
        },
        v2::Effect::ForEach {
            over: v2::ForEachDomain::Object(over_subj),
            body,
        },
    ] = effects
        && over_subj.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ChosenThisWay)
            )
        })
    {
        return Ok((
            vec![v2::Effect::ForEach {
                over: v2::ForEachDomain::Object(filter.clone()),
                body: body.clone(),
            }],
            true,
        ));
    }
    let mut changed = false;
    let mut last_overloaded_filter: Option<Box<v2::ObjectFilter>> = None;
    let mut out = Vec::with_capacity(effects.len());
    for eff in effects {
        out.push(rewrite_effect_for_overload(
            eff,
            &mut changed,
            &mut last_overloaded_filter,
        )?);
    }
    Ok((out, changed))
}

fn rewrite_effect_for_overload(
    eff: &v2::Effect,
    changed: &mut bool,
    last_overloaded_filter: &mut Option<Box<v2::ObjectFilter>>,
) -> LowerResult<v2::Effect> {
    let mut cloned = eff.clone();
    match &mut cloned {
        v2::Effect::ZoneOp { actor, subject, .. } => {
            *actor = rewrite_player_for_overload(*actor, changed);
            *subject = rewrite_subject_for_overload(subject, changed, last_overloaded_filter)?;
        }
        v2::Effect::MutateObject { subject, .. } => {
            *subject = rewrite_subject_for_overload(subject, changed, last_overloaded_filter)?;
        }
        v2::Effect::DealDamage { source, target, .. } => {
            *source = rewrite_subject_for_overload(source, changed, last_overloaded_filter)?;
            *target = rewrite_subject_for_overload(target, changed, last_overloaded_filter)?;
        }
        v2::Effect::AdjustLife { player, .. } | v2::Effect::MutatePlayer { player, .. } => {
            *player = rewrite_player_for_overload(*player, changed);
        }
        v2::Effect::PreventDamage { source, target, .. } => {
            if let Some(s) = source {
                *s = rewrite_subject_for_overload(s, changed, last_overloaded_filter)?;
            }
            if let Some(t) = target {
                *t = rewrite_subject_for_overload(t, changed, last_overloaded_filter)?;
            }
        }
        v2::Effect::CreateToken { controller, .. } => {
            *controller = rewrite_player_for_overload(*controller, changed);
        }
        v2::Effect::Optional { actor, body } => {
            *actor = rewrite_player_for_overload(*actor, changed);
            for inner in body.iter_mut() {
                *inner = rewrite_effect_for_overload(inner, changed, last_overloaded_filter)?;
            }
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            for inner in then_body.iter_mut() {
                *inner = rewrite_effect_for_overload(inner, changed, last_overloaded_filter)?;
            }
            for inner in else_body.iter_mut() {
                *inner = rewrite_effect_for_overload(inner, changed, last_overloaded_filter)?;
            }
        }
        v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::BindVariable { body, .. } => {
            for inner in body.iter_mut() {
                *inner = rewrite_effect_for_overload(inner, changed, last_overloaded_filter)?;
            }
        }
        _ => {}
    }
    Ok(cloned)
}

fn is_kicker_or_gift_cond(cond: &v2::ConditionExpr) -> bool {
    matches!(
        cond,
        v2::ConditionExpr::Flag(
            v2::ConditionFlag::WasKicked
                | v2::ConditionFlag::GiftWasPromised
                | v2::ConditionFlag::CastUsingTeamwork
        ) | v2::ConditionExpr::EventCheck(v2::EventCheckKind::KeywordCostPaid(
            v2::KeywordKind::Kicker
                | v2::KeywordKind::Multikicker
                | v2::KeywordKind::Gift
                | v2::KeywordKind::Teamwork
        ))
    )
}

fn effect_uses_prior_anaphora(eff: &v2::Effect) -> bool {
    fn subj_anaphora(s: &v2::SubjectRef) -> bool {
        match s {
            v2::SubjectRef::Anaphora(_) => true,
            v2::SubjectRef::Compound(parts) => parts.iter().any(subj_anaphora),
            _ => false,
        }
    }
    match eff {
        v2::Effect::ZoneOp { subject, .. } | v2::Effect::MutateObject { subject, .. } => {
            subj_anaphora(subject)
        }
        v2::Effect::DealDamage { source, target, .. } => {
            subj_anaphora(source) || subj_anaphora(target)
        }
        v2::Effect::CopyObject { subject, .. } => subj_anaphora(subject),
        v2::Effect::PromptChoice {
            kind: v2::ChoiceKind::ChooseObject(s),
            ..
        } => subj_anaphora(s),
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ForEach { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::DelayedTrigger { body, .. } => body.iter().any(effect_uses_prior_anaphora),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            then_body.iter().any(effect_uses_prior_anaphora)
                || else_body.iter().any(effect_uses_prior_anaphora)
        }
        _ => false,
    }
}

fn try_lower_multi_target_spell_fallback(
    effects: &[v2::Effect],
    ctx: &mut LowerCtx<'_>,
) -> Option<ExecutableBody> {
    // Pattern A: Gift/Kicker/Teamwork target-kind widening or Fight-with-Fire / Chocobo-Kick damage upgrade
    let kicker_pair: Option<(&v2::ConditionExpr, Vec<v2::Effect>, Vec<v2::Effect>)> = match effects
    {
        [
            base_eff,
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            },
            trailing @ ..,
        ] if is_kicker_or_gift_cond(condition) && else_body.is_empty() && !then_body.is_empty() => {
            let mut base_vec = Vec::with_capacity(1 + trailing.len());
            base_vec.push(base_eff.clone());
            base_vec.extend_from_slice(trailing);
            let mut kicked_vec = Vec::with_capacity(then_body.len() + trailing.len());
            for eff in then_body {
                if let v2::Effect::ReplacePrevious(inner) = eff {
                    kicked_vec.extend_from_slice(inner);
                } else {
                    kicked_vec.push(eff.clone());
                }
            }
            kicked_vec.extend_from_slice(trailing);
            Some((condition, base_vec, kicked_vec))
        }
        [
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            },
            trailing @ ..,
        ] if is_kicker_or_gift_cond(condition)
            && !then_body.is_empty()
            && !else_body.is_empty() =>
        {
            let mut base_vec = Vec::with_capacity(else_body.len() + trailing.len());
            base_vec.extend_from_slice(else_body);
            base_vec.extend_from_slice(trailing);
            let mut kicked_vec = Vec::with_capacity(then_body.len() + trailing.len());
            for eff in then_body {
                if let v2::Effect::ReplacePrevious(inner) = eff {
                    kicked_vec.extend_from_slice(inner);
                } else {
                    kicked_vec.push(eff.clone());
                }
            }
            kicked_vec.extend_from_slice(trailing);
            Some((condition, base_vec, kicked_vec))
        }
        _ => None,
    };
    if let Some((cond, base_effs, kicked_effs)) = kicker_pair {
        let saved_base = crate::v2_lowering::effect::CtxFlowSnapshot::capture(ctx);
        let base_res = lower_effect_body(&base_effs, ctx);
        let base_self_ant = ctx.self_antecedent;
        saved_base.restore(ctx);
        ctx.self_antecedent |= base_self_ant;
        let kicked_res = lower_effect_body(&kicked_effs, ctx);
        let cond_expr = crate::v2_lowering::condition::lower_condition_expr(cond, ctx).ok();
        if let (Ok(base_body), Ok(kicked_body)) = (base_res, kicked_res) {
            if let Some(widened) = crate::v2_lowering::ctx::build_kicker_widened_body(
                base_body.clone(),
                kicked_body.clone(),
                cond_expr,
            ) {
                return Some(widened);
            }
            if let Some(fwf) = crate::v2_lowering::ctx::build_kicker_widened_divided_damage_body(
                base_body.clone(),
                kicked_body.clone(),
            ) {
                return Some(fwf);
            }
            // Chocobo Kick: same multi-target shape, kicked replaces damage amount with doubled expr.
            if base_body.target == kicked_body.target
                && let [Instruction::DealDamage(base_dmg)] = base_body.instructions.as_slice()
                && let [Instruction::DealDamage(kicked_dmg)] = kicked_body.instructions.as_slice()
                && base_dmg.source == kicked_dmg.source
                && base_dmg.recipients == kicked_dmg.recipients
                && let (
                    spellwake_engine::program::DamageAmountSpec::Expr(base_amt),
                    spellwake_engine::program::DamageAmountSpec::Expr(kicked_amt),
                ) = (&base_dmg.amount, &kicked_dmg.amount)
            {
                let mut upgraded = base_dmg.clone();
                upgraded.amount = spellwake_engine::program::DamageAmountSpec::Expr(
                    EngineValueExpr::Conditional {
                        left: Box::new(EngineValueExpr::EventValue(
                            spellwake_engine::program::EventValueKind::KickerCount(0),
                        )),
                        comparison: spellwake_engine::program::Comparison::GreaterOrEqual,
                        right: Box::new(EngineValueExpr::literal(1)),
                        then_value: Box::new(kicked_amt.clone()),
                        else_value: Box::new(base_amt.clone()),
                    },
                );
                let mut result = base_body;
                result.instructions = vec![Instruction::DealDamage(upgraded)];
                return Some(result);
            }
        }
    }

    // Pattern B: Multikicker "Choose target X, then choose another target X for each time kicked..."
    if effects.len() >= 3
        && matches!(
            &effects[0],
            v2::Effect::PromptChoice {
                kind: v2::ChoiceKind::ChooseObject(
                    v2::SubjectRef::TargetObject { .. } | v2::SubjectRef::AnyTarget
                ),
                ..
            }
        )
        && matches!(
            &effects[1],
            v2::Effect::PromptChoice {
                kind: v2::ChoiceKind::ChooseObject(
                    v2::SubjectRef::TargetObject { another: true, .. }
                        | v2::SubjectRef::AnyTargetCounted { another: true, .. }
                ),
                ..
            } | v2::Effect::ForEach {
                over: v2::ForEachDomain::Count(v2::ValueExpr::TimesKicked)
                    | v2::ForEachDomain::EachUnitOfValue(v2::ValueExpr::TimesKicked),
                ..
            }
        )
    {
        let mut without_extra = Vec::with_capacity(effects.len() - 1);
        without_extra.push(effects[0].clone());
        without_extra.extend_from_slice(&effects[2..]);
        if let Ok(base_body) = lower_effect_body(&without_extra, ctx)
            && let Some(promoted) = crate::v2_lowering::ctx::build_kicker_count_body(base_body, 1)
        {
            return Some(promoted);
        }
    }

    // Pattern C: Independent multi-clause targets (e.g. Magma Opus)
    if effects.len() >= 2 && effects[1..].iter().all(|e| !effect_uses_prior_anaphora(e)) {
        let mut sub_bodies = Vec::with_capacity(effects.len());
        let mut all_ok = true;
        for eff in effects {
            match lower_effect_body(std::slice::from_ref(eff), ctx) {
                Ok(b) => sub_bodies.push(b),
                Err(_) => {
                    all_ok = false;
                    break;
                }
            }
        }
        if all_ok
            && let Some(merged) =
                crate::v2_lowering::ctx::merge_independent_bodies_into_multi(sub_bodies)
        {
            return Some(merged);
        }
    }

    None
}

pub(crate) fn hoist_delayed_trigger_target_subject(effects: &[v2::Effect]) -> Vec<v2::Effect> {
    let mut out = Vec::with_capacity(effects.len() + 1);
    let mut hoisted = false;
    for eff in effects {
        if !hoisted && let Some((target_subj, rewritten)) = try_hoist_one_delayed_target(eff) {
            out.push(v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::ChooseObject(target_subj),
            });
            out.push(rewritten);
            hoisted = true;
        } else {
            out.push(eff.clone());
        }
    }
    out
}

fn try_hoist_one_delayed_target(eff: &v2::Effect) -> Option<(v2::SubjectRef, v2::Effect)> {
    match eff {
        v2::Effect::DelayedTrigger {
            trigger: v2::DelayedTriggerKind::Event(trig_spec),
            body,
        } => {
            let (target_subj, rewritten_spec) = try_extract_delayed_trigger_target(trig_spec)?;
            Some((
                target_subj,
                v2::Effect::DelayedTrigger {
                    trigger: v2::DelayedTriggerKind::Event(rewritten_spec),
                    body: body.clone(),
                },
            ))
        }
        v2::Effect::ScopedDuration { duration, body } => {
            for (idx, inner) in body.iter().enumerate() {
                if let Some((target_subj, rewritten_inner)) = try_hoist_one_delayed_target(inner) {
                    let mut new_body = body.clone();
                    new_body[idx] = rewritten_inner;
                    return Some((
                        target_subj,
                        v2::Effect::ScopedDuration {
                            duration: duration.clone(),
                            body: new_body,
                        },
                    ));
                }
            }
            None
        }
        _ => None,
    }
}

fn take_single_battlefield_target(subj: &mut v2::SubjectRef) -> Option<v2::SubjectRef> {
    let is_single_bf_target = matches!(
        subj,
        v2::SubjectRef::TargetObject {
            filter,
            count: v2::TargetCount::Exact(1),
            another: false,
        } if filter.zones.is_empty()
    );
    if is_single_bf_target {
        let orig = std::mem::replace(subj, v2::SubjectRef::Anaphora(v2::AnaphoraRef::It));
        Some(orig)
    } else {
        None
    }
}

fn try_extract_delayed_trigger_target(
    spec: &v2::TriggerSpec,
) -> Option<(v2::SubjectRef, v2::TriggerSpec)> {
    if spec.events.len() != 1 {
        return None;
    }
    let mut cloned = spec.clone();
    let extracted = match &mut cloned.events[0] {
        v2::TriggerEvent::ZoneChange { subject, .. }
        | v2::TriggerEvent::Dies { subject }
        | v2::TriggerEvent::PermanentSacrificed { subject, .. }
        | v2::TriggerEvent::BecomesTarget { subject, .. }
        | v2::TriggerEvent::CounterPlaced { subject, .. }
        | v2::TriggerEvent::CounterEvent { subject, .. }
        | v2::TriggerEvent::LastCounterRemoved { subject, .. }
        | v2::TriggerEvent::Blocks { subject, .. }
        | v2::TriggerEvent::BecomesBlocked { subject, .. }
        | v2::TriggerEvent::DealtDamage { subject, .. }
        | v2::TriggerEvent::BecomesAttached { subject, .. }
        | v2::TriggerEvent::SubjectState { subject, .. }
        | v2::TriggerEvent::LoseControl { subject, .. } => take_single_battlefield_target(subject),
        v2::TriggerEvent::Attacks {
            subject: Some(subject),
            ..
        } => take_single_battlefield_target(subject),
        v2::TriggerEvent::DealsDamage {
            source: Some(source),
            ..
        } => take_single_battlefield_target(source),
        _ => None,
    }?;
    Some((extracted, cloned))
}

fn spell_restrictions_imply_opponents_turn(restrictions: &[v2::ActivationRestriction]) -> bool {
    restrictions.iter().any(|r| {
        matches!(
            r,
            v2::ActivationRestriction::OnlyIf(cond)
                if matches!(
                    cond.as_ref(),
                    v2::ConditionExpr::Not(inner)
                        if matches!(
                            inner.as_ref(),
                            v2::ConditionExpr::Flag(v2::ConditionFlag::IsYourTurn)
                        )
                )
        )
    })
}

fn effects_mention_target_player(effects: &[v2::Effect]) -> bool {
    effects.iter().any(|eff| match eff {
        v2::Effect::MutateObject { subject, .. }
        | v2::Effect::ZoneOp { subject, .. }
        | v2::Effect::DealDamage {
            target: subject, ..
        } => matches!(
            subject,
            v2::SubjectRef::TargetPlayer { .. }
                | v2::SubjectRef::Player(
                    v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
                )
        ),
        v2::Effect::AdjustLife { player, .. } | v2::Effect::MutatePlayer { player, .. } => {
            matches!(
                player,
                v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
            )
        }
        v2::Effect::PromptChoice {
            kind: v2::ChoiceKind::ChooseObject(subj),
            ..
        } => matches!(
            subj,
            v2::SubjectRef::TargetPlayer { .. }
                | v2::SubjectRef::Player(
                    v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
                )
        ),
        _ => false,
    })
}

fn rewrite_that_player_in_filter(flt: &mut v2::ObjectFilter) {
    if flt.controller == Some(spellwake_oracle_compiler::ast::ControllerRelation::ThatPlayer) {
        flt.controller = Some(spellwake_oracle_compiler::ast::ControllerRelation::ActivePlayer);
    }
}

fn rewrite_that_player_in_subject(subj: &mut v2::SubjectRef) {
    match subj {
        v2::SubjectRef::TargetObject { filter, .. }
        | v2::SubjectRef::All(filter)
        | v2::SubjectRef::Each(filter)
        | v2::SubjectRef::Group(filter)
        | v2::SubjectRef::Counted { filter, .. } => rewrite_that_player_in_filter(filter),
        v2::SubjectRef::Player(p) if *p == v2::PlayerRef::ThatPlayer => {
            *p = v2::PlayerRef::ActivePlayer;
        }
        v2::SubjectRef::Compound(parts) => {
            for part in parts {
                rewrite_that_player_in_subject(part);
            }
        }
        _ => {}
    }
}

fn rewrite_that_player_to_active_player(effects: &[v2::Effect]) -> Vec<v2::Effect> {
    effects
        .iter()
        .map(|eff| {
            let mut e = eff.clone();
            match &mut e {
                v2::Effect::MutateObject { subject, .. } => {
                    rewrite_that_player_in_subject(subject);
                }
                v2::Effect::ZoneOp { actor, subject, .. } => {
                    if *actor == v2::PlayerRef::ThatPlayer {
                        *actor = v2::PlayerRef::ActivePlayer;
                    }
                    rewrite_that_player_in_subject(subject);
                }
                v2::Effect::DealDamage { source, target, .. } => {
                    rewrite_that_player_in_subject(source);
                    rewrite_that_player_in_subject(target);
                }
                v2::Effect::AdjustLife { player, .. } | v2::Effect::MutatePlayer { player, .. } => {
                    if *player == v2::PlayerRef::ThatPlayer {
                        *player = v2::PlayerRef::ActivePlayer;
                    }
                }
                v2::Effect::PreventDamage { source, target, .. } => {
                    if let Some(s) = source {
                        rewrite_that_player_in_subject(s);
                    }
                    if let Some(t) = target {
                        rewrite_that_player_in_subject(t);
                    }
                }
                v2::Effect::ScopedDuration { body, .. } => {
                    *body = rewrite_that_player_to_active_player(body);
                }
                _ => {}
            }
            e
        })
        .collect()
}

fn entry_counter_ability_to_self_static(
    eca: &spellwake_engine::program::EntryCounterAbility,
    ctx: &mut LowerCtx<'_>,
) -> Option<StaticContinuousAbility> {
    use spellwake_engine::characteristics::StaticModifierRule;
    use spellwake_engine::program::EntryCounterAbility;

    let self_selector = Box::new(PermanentSelector {
        controller: ControllerSelector::SourceItself,
        ..PermanentSelector::default()
    });
    match eca {
        EntryCounterAbility::FixedPlusOne(n) => {
            let count = u8::try_from(n.to_usize()?).ok().filter(|&c| c > 0)?;
            Some(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::OthersEnterWithCounters {
                    selector: self_selector,
                    kind: spellwake_engine::effects::CounterKind::PlusOne,
                    count,
                },
            })
        }
        EntryCounterAbility::FixedMinusOne(n) => {
            let count = u8::try_from(n.to_usize()?).ok().filter(|&c| c > 0)?;
            Some(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::OthersEnterWithCounters {
                    selector: self_selector,
                    kind: spellwake_engine::effects::CounterKind::MinusOne,
                    count,
                },
            })
        }
        EntryCounterAbility::FixedCharge(n) => {
            let count = u8::try_from(n.to_usize()?).ok().filter(|&c| c > 0)?;
            Some(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::OthersEnterWithCounters {
                    selector: self_selector,
                    kind: spellwake_engine::effects::CounterKind::Charge,
                    count,
                },
            })
        }
        EntryCounterAbility::FixedLoyalty(n) => {
            let count = u8::try_from(n.to_usize()?).ok().filter(|&c| c > 0)?;
            Some(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::OthersEnterWithCounters {
                    selector: self_selector,
                    kind: spellwake_engine::effects::CounterKind::Loyalty,
                    count,
                },
            })
        }
        EntryCounterAbility::FixedNamed { kind, amount } => {
            let count = u8::try_from(amount.to_usize()?).ok().filter(|&c| c > 0)?;
            Some(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::OthersEnterWithCounters {
                    selector: self_selector,
                    kind: *kind,
                    count,
                },
            })
        }
        EntryCounterAbility::DynamicCounter { kind, amount } if amount.is_world_evaluable() => {
            Some(StaticContinuousAbility::Modifier {
                id: ctx.alloc_static_id(),
                rule: StaticModifierRule::OthersEnterWithCountersExpr {
                    selector: self_selector,
                    kind: *kind,
                    amount: Box::new(amount.clone()),
                },
            })
        }
        _ => None,
    }
}

fn take_granted_spell_keyword(
    scratch: &mut Program,
) -> Option<spellwake_engine::characteristics::GrantedSpellKeyword> {
    use spellwake_engine::characteristics::GrantedSpellKeyword;
    use spellwake_engine::program::{ConditionalCastCost, EndStepCast};

    if let Some(cc) = scratch.conditional_cost.take() {
        match cc {
            ConditionalCastCost::Escape {
                mana,
                exile,
                entry_counters: 0,
                ..
            } if u8::try_from(exile).is_ok() => {
                return Some(GrantedSpellKeyword::Escape {
                    cost: mana,
                    exile: u8::try_from(exile).unwrap_or(0),
                });
            }
            ConditionalCastCost::Prowl(mana) => return Some(GrantedSpellKeyword::Prowl(mana)),
            ConditionalCastCost::Freerunning {
                mana,
                x_symbols: 0,
                extra_costs,
            } if extra_costs.is_empty() => {
                return Some(GrantedSpellKeyword::Freerunning(mana));
            }
            ConditionalCastCost::Harmonize(mana) => {
                return Some(GrantedSpellKeyword::Harmonize(Some(mana)));
            }
            ConditionalCastCost::EndStep {
                kind: EndStepCast::Dash,
                mana,
                ..
            } => return Some(GrantedSpellKeyword::Dash(Some(mana))),
            ConditionalCastCost::EndStep {
                kind: EndStepCast::Blitz,
                mana,
                ..
            } => return Some(GrantedSpellKeyword::Blitz(Some(mana))),
            other => {
                scratch.conditional_cost = Some(other);
            }
        }
    }
    if scratch.flashback.is_some()
        && scratch.flashback_x_mana_symbols == 0
        && scratch.flashback_sacrifice_creatures == 0
        && scratch.flashback_tap_white_creatures == 0
        && let Some(mana) = scratch.flashback.take()
    {
        return Some(GrantedSpellKeyword::Flashback(Some(mana)));
    }
    if let Some(n) = scratch.dredge.take() {
        return Some(GrantedSpellKeyword::Dredge(n));
    }
    None
}

fn try_lower_triggered_mana_rule(
    trigger: &v2::TriggerSpec,
    body: &[v2::Effect],
) -> Option<spellwake_engine::mana::TriggeredManaRule> {
    if !trigger.has_no_conditions() || trigger.events.len() != 1 || body.len() != 1 {
        return None;
    }
    if let v2::TriggerEvent::LandAbilityAddsMana {
        player,
        chosen_color_only,
    } = &trigger.events[0]
    {
        let controller_only = match player {
            v2::PlayerRef::You => true,
            v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => false,
            _ => return None,
        };
        let v2::Effect::MutatePlayer {
            player: recipient,
            mutation: v2::PlayerMutation::AddMana(spec),
            duration: v2::Duration::Instant,
        } = &body[0]
        else {
            return None;
        };
        let recipient_ok = if controller_only {
            matches!(
                recipient,
                v2::PlayerRef::You | v2::PlayerRef::ThatPlayer | v2::PlayerRef::ItsController
            )
        } else {
            matches!(
                recipient,
                v2::PlayerRef::ThatPlayer | v2::PlayerRef::ItsController
            )
        };
        if !recipient_ok {
            return None;
        }
        if *chosen_color_only && matches!(spec, v2::ManaSpec::ThatColor(v2::ValueExpr::Const(1))) {
            return Some(
                spellwake_engine::mana::TriggeredManaRule::LandTappedChosenColor {
                    controller_only,
                },
            );
        }
        return None;
    }
    let v2::TriggerEvent::PlayerObjectEvent {
        player,
        kind: v2::PlayerObjectTriggerKind::TappedForMana,
        filter,
    } = &trigger.events[0]
    else {
        return None;
    };
    let controller_only = match player {
        v2::PlayerRef::You => true,
        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => false,
        _ => return None,
    };
    let f = filter.as_ref()?;
    let v2::Effect::MutatePlayer {
        player: recipient,
        mutation: v2::PlayerMutation::AddMana(spec),
        duration: v2::Duration::Instant,
    } = &body[0]
    else {
        return None;
    };
    let recipient_ok = if controller_only {
        matches!(
            recipient,
            v2::PlayerRef::You | v2::PlayerRef::ThatPlayer | v2::PlayerRef::ItsController
        )
    } else {
        matches!(
            recipient,
            v2::PlayerRef::ThatPlayer | v2::PlayerRef::ItsController
        )
    };
    if !recipient_ok {
        return None;
    }

    // Enchanted-land triggered mana abilities (CR 605.1b):
    // Utopia Sprawl, Wild Growth, Overgrowth, Verdant Haven, Market Festival, Dawn's Reflection, etc.
    let is_enchanted_land_filter = (f.flags.contains(v2::FilterFlags::ENCHANTED)
        || f.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::AttachedTo(subj)
                    if matches!(subj.as_ref(), v2::SubjectRef::SelfObject)
            )
        }))
        && f.all_types.union(f.any_types) == spellwake_oracle_compiler::ast::CardTypeMask::LAND
        && f.forbidden_types.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty();
    if is_enchanted_land_filter && !controller_only {
        let extra = match spec {
            v2::ManaSpec::Exact(mc) => {
                let bundle = crate::v2_lowering::cost::lower_v2_mana_bundle(mc).ok()?;
                if bundle.is_empty() {
                    return None;
                }
                spellwake_engine::mana::EnchantedLandManaBonus::Fixed(bundle)
            }
            v2::ManaSpec::ChosenColor(v2::ValueExpr::Const(1)) => {
                spellwake_engine::mana::EnchantedLandManaBonus::ChosenColor
            }
            v2::ManaSpec::AnyColor {
                amount: v2::ValueExpr::Const(n),
                ..
            } if *n > 0 => spellwake_engine::mana::EnchantedLandManaBonus::AnyColor {
                count: u8::try_from(*n).ok()?,
            },
            v2::ManaSpec::AnyCombination {
                amount: v2::ValueExpr::Const(n),
                choices,
            } if *n > 0 && choices.is_empty() => {
                spellwake_engine::mana::EnchantedLandManaBonus::AnyCombination {
                    count: u8::try_from(*n).ok()?,
                }
            }
            _ => return None,
        };
        return Some(spellwake_engine::mana::TriggeredManaRule::EnchantedLandTapped { extra });
    }

    if !f.forbidden_types.is_empty()
        || !f.required_supertypes.is_empty()
        || !f.forbidden_supertypes.is_empty()
        || !f.forbidden_subtypes.is_empty()
        || !f.any_colors.is_empty()
        || !f.forbidden_colors.is_empty()
        || f.color_arity.is_some()
        || f.owner.is_some()
        || !f.zones.is_empty()
        || f.combat.is_some()
        || f.tapped.is_some()
        || f.token.is_some()
        || !f.required_keywords.is_empty()
        || !f.forbidden_keywords.is_empty()
        || !f.stat_bounds.is_empty()
        || !f.predicates.is_empty()
        || !f.flags.is_empty()
        || !matches!(
            f.controller,
            None | Some(spellwake_oracle_compiler::ast::ControllerRelation::You)
        )
    {
        return None;
    }
    let types = f.all_types.union(f.any_types);
    let land_subtype = if f.subtypes.is_empty() {
        if types != spellwake_oracle_compiler::ast::CardTypeMask::LAND {
            return None;
        }
        None
    } else if f.subtypes.len() == 1 && !f.subtypes_match_any {
        if !(types.is_empty() || types == spellwake_oracle_compiler::ast::CardTypeMask::LAND) {
            return None;
        }
        let lt = match f.subtypes[0].as_str() {
            "Plains" => spellwake_engine::land::LandType::Plains,
            "Island" => spellwake_engine::land::LandType::Island,
            "Swamp" => spellwake_engine::land::LandType::Swamp,
            "Mountain" => spellwake_engine::land::LandType::Mountain,
            "Forest" => spellwake_engine::land::LandType::Forest,
            "Desert" => spellwake_engine::land::LandType::Desert,
            "Gate" => spellwake_engine::land::LandType::Gate,
            "Locus" => spellwake_engine::land::LandType::Locus,
            "Cave" => spellwake_engine::land::LandType::Cave,
            _ => return None,
        };
        Some(lt)
    } else {
        return None;
    };

    let bonus = match spec {
        v2::ManaSpec::ColorFromDomain {
            amount: v2::ValueExpr::Const(1),
            domain: v2::ManaColorDomain::ProducedBySubject { .. },
        }
        | v2::ManaSpec::ThatColor(v2::ValueExpr::Const(1)) => None,
        v2::ManaSpec::Exact(mc) => {
            let bundle = crate::v2_lowering::cost::lower_v2_mana_bundle(mc).ok()?;
            if bundle.len() == 1 {
                let (&mt, qty) = bundle.iter().next()?;
                if *qty == RulesInteger::from(1) {
                    Some(mt)
                } else {
                    return None;
                }
            } else {
                return None;
            }
        }
        _ => return None,
    };
    Some(spellwake_engine::mana::TriggeredManaRule::LandTappedBonus {
        controller_only,
        land_subtype,
        bonus,
    })
}

/// Extract individual controlled-permanent filters from an enclosing disjunction (e.g.
/// "if you control an Employee, a Performer, or a Robot") so `ConditionFlag::YouControlAllListed`
/// ("if you control all three") lowers into an exact conjunction of `Count >= 1` checks.
fn extract_listed_control_filters(
    cond: &v2::ConditionExpr,
    ctx: &mut LowerCtx<'_>,
) -> Option<Vec<ObjectFilter>> {
    use spellwake_oracle_compiler::ast::ControllerRelation;
    fn collect_raw(cond: &v2::ConditionExpr, out: &mut Vec<v2::ObjectFilter>) -> bool {
        match cond {
            v2::ConditionExpr::Or(a, b) => collect_raw(a, out) && collect_raw(b, out),
            v2::ConditionExpr::Controls {
                player: v2::PlayerRef::You,
                filter,
                min_count,
            } if *min_count == 1 => {
                let mut f = (**filter).clone();
                if f.controller.is_none() {
                    f.controller = Some(ControllerRelation::You);
                }
                if let [v2::FilterPredicate::AnyOf(alts)] = f.predicates.as_slice()
                    && f.all_types.is_empty()
                    && f.any_types.is_empty()
                    && f.forbidden_types.is_empty()
                    && f.subtypes.is_empty()
                {
                    for alt in alts {
                        let mut af = alt.clone();
                        if af.controller.is_none() {
                            af.controller = Some(ControllerRelation::You);
                        }
                        out.push(af);
                    }
                    true
                } else if f.subtypes.len() >= 2 && f.subtypes_match_any {
                    for st in &f.subtypes {
                        let mut sf = f.clone();
                        sf.subtypes = vec![st.clone()];
                        sf.subtypes_match_any = false;
                        out.push(sf);
                    }
                    true
                } else {
                    out.push(f);
                    true
                }
            }
            _ => false,
        }
    }
    let mut raw = Vec::new();
    if !collect_raw(cond, &mut raw) || raw.len() < 2 {
        return None;
    }
    let mut lowered = Vec::with_capacity(raw.len());
    for f in &raw {
        lowered.push(crate::v2_lowering::filter::lower_object_filter(f, ctx).ok()?);
    }
    Some(lowered)
}

/// Hoist unconditional or conditional `this spell can't be countered` effects out of a spell's
/// resolution body onto `program.cannot_be_countered` / `program.cannot_be_countered_if` so the
/// uncounterable rule functions while the spell is on the stack (CR 113.6b).
fn hoist_self_cannot_be_countered(
    effects: &mut Vec<v2::Effect>,
    guard: Option<&v2::ConditionExpr>,
    program: &mut Program,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let mut kept = Vec::with_capacity(effects.len());
    for mut eff in std::mem::take(effects) {
        match &mut eff {
            v2::Effect::MutateObject {
                subject: v2::SubjectRef::SelfObject,
                mutation: v2::ObjectMutation::ApplyRule(v2::RuleRestrictionKind::CantBeCountered),
                ..
            } => {
                if let Some(cond) = guard {
                    let engine_cond =
                        crate::v2_lowering::condition::lower_condition_expr(cond, ctx)?;
                    crate::v2_lowering::static_ability::merge_cannot_be_countered_if(
                        program,
                        engine_cond,
                    );
                } else {
                    program.cannot_be_countered = true;
                    program.cannot_be_countered_if = None;
                }
            }
            v2::Effect::ApplyContinuous { effect, .. }
                if matches!(
                    effect.as_ref(),
                    v2::StaticAbility::RuleRestriction {
                        subject: None | Some(v2::SubjectRef::SelfObject),
                        rule: v2::RuleRestrictionKind::CantBeCountered,
                        ..
                    }
                ) =>
            {
                let v2::StaticAbility::RuleRestriction {
                    condition: inner_cond,
                    ..
                } = effect.as_ref()
                else {
                    unreachable!();
                };
                match (guard, inner_cond.as_ref()) {
                    (None, None) => {
                        program.cannot_be_countered = true;
                        program.cannot_be_countered_if = None;
                    }
                    (Some(g), None) => {
                        let engine_cond =
                            crate::v2_lowering::condition::lower_condition_expr(g, ctx)?;
                        crate::v2_lowering::static_ability::merge_cannot_be_countered_if(
                            program,
                            engine_cond,
                        );
                    }
                    (None, Some(c)) => {
                        let engine_cond =
                            crate::v2_lowering::condition::lower_condition_expr(c, ctx)?;
                        crate::v2_lowering::static_ability::merge_cannot_be_countered_if(
                            program,
                            engine_cond,
                        );
                    }
                    (Some(g), Some(c)) => {
                        let combined =
                            v2::ConditionExpr::And(Box::new(g.clone()), Box::new(c.clone()));
                        let engine_cond =
                            crate::v2_lowering::condition::lower_condition_expr(&combined, ctx)?;
                        crate::v2_lowering::static_ability::merge_cannot_be_countered_if(
                            program,
                            engine_cond,
                        );
                    }
                }
            }
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } => {
                let then_guard = match guard {
                    None => condition.clone(),
                    Some(g) => {
                        v2::ConditionExpr::And(Box::new(g.clone()), Box::new(condition.clone()))
                    }
                };
                hoist_self_cannot_be_countered(then_body, Some(&then_guard), program, ctx)?;
                if !else_body.is_empty() {
                    let not_cond = v2::ConditionExpr::Not(Box::new(condition.clone()));
                    let else_guard = match guard {
                        None => not_cond,
                        Some(g) => v2::ConditionExpr::And(Box::new(g.clone()), Box::new(not_cond)),
                    };
                    hoist_self_cannot_be_countered(else_body, Some(&else_guard), program, ctx)?;
                }
                if !then_body.is_empty() || !else_body.is_empty() {
                    kept.push(eff);
                }
            }
            _ => kept.push(eff),
        }
    }
    *effects = kept;
    Ok(())
}
