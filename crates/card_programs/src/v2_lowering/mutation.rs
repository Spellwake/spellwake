//! Strictly-typed `v2::ir` object and player mutation lowering.
//!
//! Lowers `v2::ObjectMutation` and `v2::PlayerMutation` into native
//! `spellwake_engine` toolbox instructions (`Instruction::MutateObject`,
//! `Instruction::MutatePlayer`, `Instruction::ApplyContinuous`,
//! `Instruction::AdjustLife`, `Instruction::DealDamage`, `Instruction::StackOp`,
//! `Instruction::SideDeckOp`, `Instruction::CreateTokens`).

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU16;

use spellwake_contracts::{
    RulesInteger,
    creature_types::{CreatureTypeId, CreatureTypeVocabulary},
    names::EnglishCardName,
};
use spellwake_engine::{
    activated::{ActivatedAbility, ActivatedAbilityId, SourceCost},
    attachment::{AttachmentKind, EnchantRestriction},
    characteristics::{
        AbilityChange, AbilityRemoval, ActivationSuppression, BlockingRestriction,
        CastPermissionRule, Color, ColorOperation, CombatDeclarationTax, ControllerSelector,
        DefiningPart, DefiningParts, InstructionSubtypeOperand, KeywordAbility,
        LibraryTopPermission, NameFilter, NumericExpression, NumericPair, PermanentSelector,
        PowerToughness, ResolvedDuration, ResolvedPartSpec, ResolvedPartsSpec, SpellCostModifier,
        SpellDiscount, StaticContinuousAbility, StaticDamageRule, StaticDrawRule,
        StaticModifierRule, StaticPart, StaticParts, StaticRestriction, StaticUntapRule,
        StaticZone, SubtypeOperation, TypeChangeSpec, TypeOperation,
    },
    day_night::DayNight,
    effects::CounterKind as EngineCounterKind,
    emblem::EmblemDefinition,
    land::LandType,
    mana::{
        ManaCost, ManaOutputRestriction, ManaRestriction, ManaSpendPredicate, ManaSpendRider,
        ManaSpendRiderKind, SpellColorRule, SpellManaClause,
    },
    program::{
        AffectedPlayers, ArtifactSubtype, BodyTarget, CardType, CardTypeMask as EngineCardTypeMask,
        CoinFlipMode, ColorMask as EngineColorMask, CombatUntapGroup, Comparison,
        CounterSubjectRef, CreatureTypeSlot, DieRollMode, EffectManaYield, EnchantmentSubtype,
        ExecutableBody, Instruction, ObjectClause, ObjectFilter as EngineObjectFilter,
        PermanentDefinition, PlaneswalkerSubtype, PlayerRelation, PlayerStatExpr, Program,
        ProgramKind, ProtectionRecipients, RepeatLoopSpec, ResolvingPlayer, SingleTargetKind,
        Supertype, TargetSlotSpec, TargetZone, TemporaryRuleKind, TriggeredAbility,
        ValueExpr as EngineValueExpr,
    },
    token::{TokenCreation, TokenDefinition, TokenName, TokenRecipients, TokenSize, TokenSubtype},
    toolbox::{
        AdjustLifeSpec, ApplyContinuousSpec, AttachOp, BindingId, ChoiceCategory,
        ConditionExpr as EngineConditionExpr, ContinuousPayload, ControlOp, CounterOp,
        DealDamageSpec, DrawCardsSpec, EachCounterKindOp, ExecValue, GraveyardSemantics,
        ImmediateCastSpec, LibraryTopAction, MutateObjectSpec, MutatePlayerSpec, ObjectCombatOp,
        ObjectMutation as EngineObjectMutation, ObjectQuery, ObjectStateMarkerOp, OrientationOp,
        PlayerDesignationOp, PlayerKeywordAction, PlayerMutation as EnginePlayerMutation,
        PlayerSelector, PromptChoiceSpec, PromptDomain, QuerySlice, QueryZone, SelectionConstraint,
        SideDeckKind, SideDeckOpKind, SideDeckOpSpec, StackOpKind, StackOpSpec,
        StackTargetSelector, StickerKind as EngineStickerKind, SubtypeChoiceKind, TapStateOp,
        TokenAttachOp, ZoneDest as EngineZoneDest, ZoneOpSpec, ZoneSelection,
    },
};
use spellwake_oracle_compiler::{ast, v2::ir as v2};

use crate::v2_lowering::{
    atoms, card, cost,
    ctx::{BodyAcc, LowerCtx},
    effect,
    error::{LowerResult, LoweringError},
    filter, keywords, token, value,
};

/// Lower `Effect::MutateObject` into one or more toolbox instructions on `acc`.
pub(crate) fn lower_object_mutation(
    subject: &v2::SubjectRef,
    mutation: &v2::ObjectMutation,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if matches!(subject, v2::SubjectRef::SelfObject) {
        ctx.self_antecedent = true;
    }
    match mutation {
        v2::ObjectMutation::Tap => {
            require_instant_duration(duration, "v2:tap-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::TapState(TapStateOp::Set(true)),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::Untap => {
            require_instant_duration(duration, "v2:untap-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::TapState(TapStateOp::Set(false)),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::ModifyPT {
            power: v2::PtDelta::HalfUnits(ph),
            toughness: v2::PtDelta::HalfUnits(th),
            scale: None,
        } => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::ModifyPTHalf {
                        power_halves: i64::from(*ph).into(),
                        toughness_halves: i64::from(*th).into(),
                    }]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::ModifyPT {
            power,
            toughness,
            scale,
        } => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            if let Some(s) = scale {
                effect::register_value_expr_player_targets(s, acc, ctx)?;
            }
            let prev_chosen_letter = if scale
                .as_deref()
                .is_some_and(value::value_expr_needs_inline_letter_choice)
            {
                let letter_slot = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    domain: PromptDomain::Letter {
                        consonants_only: false,
                    },
                    category: ChoiceCategory::Generic,
                    bind_to: letter_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })));
                let prev = ctx.bindings.last_chosen_letter;
                ctx.bindings.last_chosen_letter = Some(letter_slot);
                Some(prev)
            } else {
                None
            };
            let pt_res = (|| -> LowerResult<_> {
                let p_expr = value::lower_pt_delta(*power, scale.as_deref(), ctx)?;
                let t_expr = value::lower_pt_delta(*toughness, scale.as_deref(), ctx)?;
                Ok((p_expr, t_expr))
            })();
            if let Some(prev) = prev_chosen_letter {
                ctx.bindings.last_chosen_letter = prev;
            }
            let (p_expr, t_expr) = pt_res?;
            let part = match (&p_expr, &t_expr) {
                (EngineValueExpr::Literal(p), EngineValueExpr::Literal(t)) => {
                    ResolvedPartSpec::ModifyPT(PowerToughness {
                        power: p.clone(),
                        toughness: t.clone(),
                    })
                }
                _ => ResolvedPartSpec::ModifyPTExpr {
                    power: Box::new(p_expr),
                    toughness: Box::new(t_expr),
                },
            };
            let binds_affected = matches!(
                query,
                ObjectQuery::ZoneScan { .. } | ObjectQuery::Filtered { .. }
            );
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(vec![part]),
                    dur,
                ),
            )));
            if binds_affected {
                ctx.last_moved_binding = Some(BindingId::LAST_CONTINUOUS_AFFECTED);
                ctx.last_antecedent_is_source = false;
            }
            Ok(())
        }
        v2::ObjectMutation::SetDynamicBasePT {
            power,
            toughness,
            add_types,
            keep_existing_types,
        } => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let keep_power = matches!(
                power,
                v2::ValueExpr::ObjectStat {
                    subject: stat_subj,
                    stat: spellwake_oracle_compiler::ast::StatKind::Power,
                } if matches!(stat_subj.as_ref(), v2::SubjectRef::Anaphora(v2::AnaphoraRef::It))
            );
            let keep_toughness = matches!(
                toughness,
                v2::ValueExpr::ObjectStat {
                    subject: stat_subj,
                    stat: spellwake_oracle_compiler::ast::StatKind::Toughness,
                } if matches!(stat_subj.as_ref(), v2::SubjectRef::Anaphora(v2::AnaphoraRef::It))
            );
            let mut parts = Vec::new();
            if !add_types.is_empty() {
                let types_set = atoms::lower_card_type_set(*add_types);
                // CR 205.1b: "Some effects state that an object becomes an 'artifact creature';
                // these effects also allow the object to retain all of its prior card types and
                // subtypes."
                let effective_keep_existing = *keep_existing_types
                    || ((add_types.0 & ast::CardTypeMask::ARTIFACT.0) != 0
                        && (add_types.0 & ast::CardTypeMask::CREATURE.0) != 0);
                let type_op = if effective_keep_existing {
                    TypeOperation::Add(types_set)
                } else {
                    TypeOperation::Set(types_set)
                };
                parts.push(ResolvedPartSpec::Type(TypeChangeSpec {
                    land_subtypes: SubtypeOperation::Keep,
                    supertypes: TypeOperation::Keep,
                    types: type_op,
                    subtypes: SubtypeOperation::Keep,
                }));
            }
            let pt_part = if keep_toughness && !keep_power {
                effect::register_value_expr_player_targets(power, acc, ctx)?;
                let p_expr = value::lower_value_expr(power, ctx)?;
                ResolvedPartSpec::SetPower(Box::new(p_expr))
            } else if keep_power && !keep_toughness {
                effect::register_value_expr_player_targets(toughness, acc, ctx)?;
                let t_expr = value::lower_value_expr(toughness, ctx)?;
                ResolvedPartSpec::SetToughness(Box::new(t_expr))
            } else {
                effect::register_value_expr_player_targets(power, acc, ctx)?;
                effect::register_value_expr_player_targets(toughness, acc, ctx)?;
                let p_expr = value::lower_value_expr(power, ctx)?;
                let t_expr = value::lower_value_expr(toughness, ctx)?;
                match (&p_expr, &t_expr) {
                    (EngineValueExpr::Literal(p), EngineValueExpr::Literal(t)) => {
                        ResolvedPartSpec::SetPT(PowerToughness {
                            power: p.clone(),
                            toughness: t.clone(),
                        })
                    }
                    _ => ResolvedPartSpec::SetPTExpr {
                        power: Box::new(p_expr),
                        toughness: Box::new(t_expr),
                    },
                }
            };
            parts.push(pt_part);
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(parts),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::GrantKeywords(kws) => {
            if let [kw] = kws.as_slice()
                && kw.kind == v2::KeywordKind::Landwalk
                && let Some(v2::KeywordParam::Filter(flt)) = &kw.param
            {
                let chosen_src = match flt.predicates.as_slice() {
                    [v2::FilterPredicate::OfChosenCreatureType] => Some(
                        spellwake_engine::characteristics::ChosenLandwalkSource::ResolutionChosenBasicLandType,
                    ),
                    [
                        v2::FilterPredicate::SharesPropertyWith {
                            property: v2::SharedProperty::LandType,
                            negated: false,
                            ..
                        },
                    ] => Some(
                        spellwake_engine::characteristics::ChosenLandwalkSource::SacrificedLandTypes,
                    ),
                    _ => None,
                };
                if let Some(src) = chosen_src {
                    let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
                    let query = lower_mutation_subject_query(subject, acc, ctx)?;
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::resolved_parts(
                            resolved_parts_query(query, acc),
                            ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(AbilityChange {
                                grant_chosen_landwalk: Some(src),
                                ..AbilityChange::default()
                            })]),
                            dur,
                        ),
                    )));
                    return Ok(());
                }
            }
            if kws.len() == 1
                && kws[0].kind == v2::KeywordKind::Flashback
                && matches!(
                    duration,
                    v2::Duration::Instant | v2::Duration::UntilEndOfTurn
                )
            {
                if kws[0].param.is_none() {
                    let (source, selection) =
                        lower_mutation_source_and_selection(subject, acc, ctx)?;
                    return emit_object_mutation_selected(
                        source,
                        selection,
                        EngineObjectMutation::StateMarker(ObjectStateMarkerOp::GrantFlashback),
                        acc,
                        ctx,
                    );
                }
                if let Some(v2::KeywordParam::Cost(costs)) = &kws[0].param
                    && let Some(mana_cost) = extract_fixed_mana_cost_from_keyword_costs(costs)
                {
                    let (source, selection) =
                        lower_mutation_source_and_selection(subject, acc, ctx)?;
                    return emit_object_mutation_selected(
                        source,
                        selection,
                        EngineObjectMutation::StateMarker(ObjectStateMarkerOp::GrantFlashbackCost(
                            mana_cost,
                        )),
                        acc,
                        ctx,
                    );
                }
            }
            if kws.len() == 1
                && kws[0].param.is_none()
                && matches!(
                    duration,
                    v2::Duration::Instant | v2::Duration::UntilEndOfTurn
                )
            {
                let graveyard_kw = match kws[0].kind {
                    v2::KeywordKind::Encore => {
                        Some(spellwake_engine::toolbox::GraveyardGrantedKeyword::Encore)
                    }
                    v2::KeywordKind::Embalm => {
                        let zombie_type = ctx
                            .vocab
                            .resolve_label("Zombie")
                            .ok_or(LoweringError::Unsupported("v2:kw:zombie-subtype-missing"))?;
                        Some(spellwake_engine::toolbox::GraveyardGrantedKeyword::Embalm {
                            zombie_type,
                        })
                    }
                    _ => None,
                };
                if let Some(kind) = graveyard_kw {
                    let (source, selection) =
                        lower_mutation_source_and_selection(subject, acc, ctx)?;
                    return emit_object_mutation_selected(
                        source,
                        selection,
                        EngineObjectMutation::StateMarker(
                            ObjectStateMarkerOp::GrantGraveyardKeyword(kind),
                        ),
                        acc,
                        ctx,
                    );
                }
            }
            if kws.len() == 1
                && kws[0].param.is_none()
                && matches!(duration, v2::Duration::Permanent | v2::Duration::Instant)
            {
                match kws[0].kind {
                    v2::KeywordKind::Suspend => {
                        let adjusted = strip_forbidden_suspend_from_subject(subject);
                        let (source, selection) =
                            lower_mutation_source_and_selection(&adjusted, acc, ctx)?;
                        return emit_object_mutation_selected(
                            source,
                            selection,
                            EngineObjectMutation::StateMarker(ObjectStateMarkerOp::GrantSuspend),
                            acc,
                            ctx,
                        );
                    }
                    v2::KeywordKind::Foretell => {
                        let (source, selection) =
                            lower_mutation_source_and_selection(subject, acc, ctx)?;
                        return emit_object_mutation_selected(
                            source,
                            selection,
                            EngineObjectMutation::StateMarker(ObjectStateMarkerOp::MarkForetold),
                            acc,
                            ctx,
                        );
                    }
                    v2::KeywordKind::Plot => {
                        let (source, selection) =
                            lower_mutation_source_and_selection(subject, acc, ctx)?;
                        return emit_object_mutation_selected(
                            source,
                            selection,
                            EngineObjectMutation::StateMarker(ObjectStateMarkerOp::MarkPlotted),
                            acc,
                            ctx,
                        );
                    }
                    _ => {}
                }
            }
            if kws.len() == 1
                && kws[0].kind == v2::KeywordKind::Protection
                && let Some(v2::KeywordParam::Filter(flt)) = &kws[0].param
                && flt.predicates.len() == 1
                && let v2::FilterPredicate::SharesPropertyWith {
                    property: v2::SharedProperty::Color,
                    reference,
                    negated: false,
                } = &flt.predicates[0]
            {
                let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
                let ref_query = atoms::lower_subject_to_query(reference, acc, ctx)?;
                let target_query = lower_mutation_subject_query(subject, acc, ctx)?;
                let resolved_target = resolved_parts_query(target_query, acc);
                for (color, prot_kw) in [
                    (
                        spellwake_engine::characteristics::Color::White,
                        KeywordAbility::ProtectionFromWhite,
                    ),
                    (
                        spellwake_engine::characteristics::Color::Blue,
                        KeywordAbility::ProtectionFromBlue,
                    ),
                    (
                        spellwake_engine::characteristics::Color::Black,
                        KeywordAbility::ProtectionFromBlack,
                    ),
                    (
                        spellwake_engine::characteristics::Color::Red,
                        KeywordAbility::ProtectionFromRed,
                    ),
                    (
                        spellwake_engine::characteristics::Color::Green,
                        KeywordAbility::ProtectionFromGreen,
                    ),
                ] {
                    let has_color = spellwake_engine::toolbox::ConditionExpr::NonEmpty(Box::new(
                        ObjectQuery::Filtered {
                            source: Box::new(ref_query.clone()),
                            filter: Box::new(EngineObjectFilter::any().with_color(
                                spellwake_engine::program::ObjectColorFilter::has(color),
                            )),
                        },
                    ));
                    let branch_idx = acc.instructions.len();
                    acc.push(Instruction::BranchCondition {
                        condition: Box::new(has_color),
                        destination: branch_idx + 2,
                    });
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::resolved_parts(
                            resolved_target.clone(),
                            ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(
                                AbilityChange::grant_keywords([prot_kw]),
                            )]),
                            dur.clone(),
                        ),
                    )));
                }
                return Ok(());
            }
            if kws.iter().any(|kw| {
                kw.kind == v2::KeywordKind::Protection
                    && matches!(kw.param, Some(v2::KeywordParam::ArtistOfYourChoice))
            }) {
                let bind_to = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    domain: PromptDomain::Artist,
                    category: ChoiceCategory::Generic,
                    bind_to,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })));
            }
            if kws.len() == 1
                && kws[0].kind == v2::KeywordKind::Protection
                && matches!(kws[0].param, Some(v2::KeywordParam::ChosenColor))
            {
                let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
                if matches!(subject, v2::SubjectRef::Player(v2::PlayerRef::You)) {
                    let colors = [
                        ("White", KeywordAbility::ProtectionFromWhite),
                        ("Blue", KeywordAbility::ProtectionFromBlue),
                        ("Black", KeywordAbility::ProtectionFromBlack),
                        ("Red", KeywordAbility::ProtectionFromRed),
                        ("Green", KeywordAbility::ProtectionFromGreen),
                    ];
                    let labels = colors.iter().map(|(l, _)| (*l).to_string()).collect();
                    let option_branches = colors
                        .iter()
                        .map(|(_, kw)| {
                            let mut kw_set = BTreeSet::new();
                            kw_set.insert(*kw);
                            ExecutableBody::new(
                                BodyTarget::None,
                                vec![Instruction::ApplyContinuous(Box::new(
                                    ApplyContinuousSpec::temporary_rule(
                                        TemporaryRuleKind::PlayerGrantKeyword {
                                            players: AffectedPlayers::One(
                                                ResolvingPlayer::Controller,
                                            ),
                                            keywords: kw_set,
                                        },
                                        dur.clone(),
                                    ),
                                ))],
                            )
                        })
                        .collect();
                    let bind_to = ctx.alloc_binding()?;
                    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        domain: PromptDomain::Options {
                            labels,
                            min: 1,
                            max: 1,
                            allow_repeat: false,
                            secret: false,
                            exclude_used_on_source: false,
                            dynamic_count: None,
                        },
                        category: ChoiceCategory::Generic,
                        bind_to,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches,
                    })));
                    return Ok(());
                }
                if let v2::SubjectRef::Compound(parts) = subject
                    && !parts.is_empty()
                    && !parts.iter().any(atoms::is_player_subject)
                {
                    for part in parts {
                        let recipients = lower_chosen_color_protection_recipients(part, acc, ctx)?;
                        acc.push(Instruction::ApplyContinuous(Box::new(
                            ApplyContinuousSpec::chosen_color_protection(recipients, dur.clone()),
                        )));
                    }
                    return Ok(());
                }
                let recipients = lower_chosen_color_protection_recipients(subject, acc, ctx)?;
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::chosen_color_protection(recipients, dur),
                )));
                return Ok(());
            }
            if kws.is_empty() {
                return Err(LoweringError::Unsupported("v2:grant-keywords-empty"));
            }
            if matches!(duration, v2::Duration::Permanent | v2::Duration::Instant)
                && is_created_token_anaphora_subject(subject)
                && try_fold_aura_token_keywords(kws, acc, ctx)?
            {
                return Ok(());
            }
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            if try_lower_player_keyword_grant(subject, kws, dur.clone(), acc, ctx)? {
                return Ok(());
            }
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let granted = lower_granted_keywords_preserving_ctx(kws, ctx)?;
            let mut parts = Vec::new();
            append_granted_keyword_parts(&mut parts, granted);
            if parts.is_empty() {
                return Err(LoweringError::Unsupported("v2:grant-keywords-empty"));
            }
            if let [ResolvedPartSpec::Abilities(ac)] = parts.as_slice()
                && !ac.granted_keywords.is_empty()
                && *ac
                    == spellwake_engine::characteristics::AbilityChange::grant_keywords(
                        ac.granted_keywords.clone(),
                    )
                && let Some(Instruction::ApplyContinuous(prev)) = acc.instructions.last_mut()
                && prev.selector.as_ref() == Some(&query)
                && prev.duration == dur
                && prev.condition.is_none()
                && !prev.one_shot
                && prev.as_emblem.is_none()
                && let spellwake_engine::toolbox::ContinuousPayload::BecomeCopy {
                    exceptions, ..
                } = &mut prev.payload
            {
                exceptions
                    .extra_keywords
                    .extend(ac.granted_keywords.iter().copied());
                return Ok(());
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(parts),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::RemoveKeywords(kws) => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            if kws.is_empty() {
                return Err(LoweringError::Unsupported("v2:remove-keywords-empty"));
            }
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let mut removed = BTreeSet::new();
            let mut remove_families = BTreeSet::new();
            for kw in kws {
                if kw.param.is_none() {
                    match kw.kind {
                        v2::KeywordKind::Protection => {
                            remove_families.insert(
                                spellwake_engine::characteristics::KeywordFamily::Protection,
                            );
                            continue;
                        }
                        v2::KeywordKind::Ward => {
                            remove_families
                                .insert(spellwake_engine::characteristics::KeywordFamily::Ward);
                            continue;
                        }
                        v2::KeywordKind::Landwalk => {
                            remove_families
                                .insert(spellwake_engine::characteristics::KeywordFamily::Landwalk);
                            continue;
                        }
                        _ => {}
                    }
                }
                removed.extend(atoms::lower_keyword_abilities(kw, ctx)?);
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(AbilityChange {
                        removed_keywords: removed,
                        remove_families,
                        ..AbilityChange::default()
                    })]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::RemoveAllKeywordAbilities => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(AbilityChange::remove(
                        AbilityRemoval::AllKeywords,
                    ))]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::RemoveAllAbilities => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(AbilityChange::remove(
                        AbilityRemoval::All,
                    ))]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::GrantAbility(face) => {
            if let Some((grant_player, cast_only, free, zone_kind, cond_opt)) =
                extract_self_zone_cast_permission(face)
            {
                if let Some(cond) = cond_opt {
                    let exile_anaphora = zone_kind == v2::ZoneKind::Exile
                        && (subject_matches_cast_zone(subject, zone_kind)
                            || ctx.last_moved_binding.is_some());
                    if (subject_matches_cast_zone(subject, zone_kind) || exile_anaphora)
                        && matches!(
                            duration,
                            v2::Duration::Permanent
                                | v2::Duration::Instant
                                | v2::Duration::ForAsLongAsExiled
                                | v2::Duration::ForTheRestOfTheGame
                        )
                    {
                        let ps = atoms::lower_player_ref(grant_player, acc, ctx)?;
                        let query = lower_mutation_subject_query(subject, acc, ctx)?;
                        let engine_cond = super::condition::lower_condition_expr(cond, ctx)?;
                        let spec = ApplyContinuousSpec::impulse_play_permission(
                            query,
                            ps,
                            spellwake_engine::program::ImpulsePlayDuration::WhileCondition(
                                Box::new(engine_cond),
                            ),
                            cast_only,
                            free,
                            false,
                        );
                        acc.push(Instruction::ApplyContinuous(Box::new(spec)));
                        return Ok(());
                    }
                } else if subject_matches_cast_zone(subject, zone_kind) {
                    return lower_grant_play_permission(
                        grant_player,
                        cast_only,
                        subject,
                        free,
                        false,
                        false,
                        duration,
                        acc,
                        ctx,
                    );
                }
            }
            if face.is_ok()
                && face.abilities.is_empty()
                && face.spell_effects.is_empty()
                && face.statics.is_empty()
                && face.replacements.is_empty()
                && let [
                    v2::KeywordSpec {
                        kind: v2::KeywordKind::Escape,
                        param: Some(v2::KeywordParam::Cost(costs)),
                    },
                ] = face.keywords.as_slice()
                && let v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) =
                    subject
                && f.zones.len() == 1
                && f.zones[0].zone == v2::ZoneKind::Graveyard
                && matches!(
                    f.zones[0].owner,
                    v2::ZoneOwner::You | v2::ZoneOwner::Default
                )
            {
                let (cost, exile) = super::static_ability::extract_escape_cost_for_grant(costs)?;
                let mut spell_f = f.clone();
                spell_f.zones.clear();
                let matching = super::filter::lower_spell_filter(&spell_f, ctx)?;
                let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
                let static_rule = StaticContinuousAbility::CastPermission {
                    id: ctx.alloc_static_id(),
                    permission:
                        spellwake_engine::characteristics::CastPermissionRule::GrantSpellAbility {
                            any_player: false,
                            matching,
                            grant: Box::new(
                                spellwake_engine::characteristics::GrantedSpellKeyword::Escape {
                                    cost,
                                    exile,
                                },
                            ),
                        },
                };
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(static_rule),
                        dur,
                    ),
                )));
                return Ok(());
            }
            if matches!(duration, v2::Duration::Permanent | v2::Duration::Instant)
                && is_created_token_anaphora_subject(subject)
                && try_fold_aura_token_ability(face, acc, ctx)?
            {
                return Ok(());
            }
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let mut granted_enchant: Option<EnchantRestriction> = None;
            let mut clean_face = face.clone();
            let mut remaining_kws = Vec::with_capacity(clean_face.keywords.len());
            for kw in clean_face.keywords {
                if kw.kind == v2::KeywordKind::Enchant {
                    if granted_enchant.is_some() {
                        return Err(LoweringError::Unsupported("v2:kw:duplicate-attachment"));
                    }
                    granted_enchant = Some(lower_enchant_spec(&kw, ctx)?);
                } else {
                    remaining_kws.push(kw);
                }
            }
            clean_face.keywords = remaining_kws;
            let mut record_chosen_player: Option<PlayerSelector> = None;
            if let Some(outer_rp) = ctx.last_player_target.or_else(|| {
                (ctx.in_trigger && ctx.trigger_has_object_subject)
                    .then_some(ResolvingPlayer::TriggerSubjectController)
            }) && rewrite_granted_that_player_to_chosen(&mut clean_face)
            {
                record_chosen_player = Some(PlayerSelector::Resolving(outer_rp));
            }
            let (granted, activated_restricted) = ctx
                .with_granted_ability_ctx(true, |inner_ctx| {
                    card::lower_granted_face_with_restrictions(&clean_face, inner_ctx)
                })?;
            if !granted.static_conditions.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:granted:auxiliary-program-state",
                ));
            }
            let mut parts = Vec::new();
            let mut used_buckets = BTreeSet::new();
            let mut extra_continuous = Vec::new();
            let mut ability_change = if granted.keywords.is_empty() {
                None
            } else {
                Some(AbilityChange::grant_keywords(granted.keywords))
            };
            if let Some(enchant) = granted_enchant {
                ability_change
                    .get_or_insert_with(AbilityChange::default)
                    .granted_attachment = Some(AttachmentKind::aura(enchant));
            }
            for mut act in granted.activated {
                act.id = ActivatedAbilityId(0);
                parts.push(ResolvedPartSpec::GrantActivated(Box::new(act)));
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
            for trig in granted.triggered {
                parts.push(ResolvedPartSpec::GrantTrigger(Box::new(trig)));
            }
            for mana in granted.mana {
                parts.push(ResolvedPartSpec::GrantMana(Box::new(mana.output)));
            }
            for zr in granted.zone_replacements {
                let extra = granted
                    .zone_replacement_extras
                    .get(&zr.id)
                    .cloned()
                    .map(Box::new);
                parts.push(ResolvedPartSpec::GrantZoneReplacement {
                    ability: Box::new(zr),
                    extra,
                });
            }
            let is_non_bf_query = matches!(
                &query,
                ObjectQuery::ZoneScan { zone, .. }
                    if !matches!(
                        zone,
                        QueryZone::Battlefield | QueryZone::BattlefieldControlledBy(_)
                    )
            );
            for st in granted.statics {
                if !is_non_bf_query
                    && can_lower_granted_static_into_parts(
                        &st,
                        ability_change.as_ref(),
                        &used_buckets,
                    )
                {
                    lower_granted_static_into_parts(
                        st,
                        &mut parts,
                        &mut ability_change,
                        &mut used_buckets,
                    )?;
                } else {
                    extra_continuous.push(lower_granted_static_continuous(
                        st,
                        &query,
                        dur.clone(),
                        acc,
                        ctx,
                    )?);
                }
            }
            if let Some(change) = ability_change {
                parts.push(ResolvedPartSpec::Abilities(change));
            }
            if parts.is_empty() && extra_continuous.is_empty() {
                return Err(LoweringError::Unsupported("v2:grant-ability-empty"));
            }
            if !parts.is_empty() {
                let mut spec = ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(parts),
                    dur.clone(),
                );
                spec.record_chosen_player = record_chosen_player;
                acc.push(Instruction::ApplyContinuous(Box::new(spec)));
            }
            for spec in extra_continuous {
                acc.push(Instruction::ApplyContinuous(Box::new(spec)));
            }
            Ok(())
        }
        v2::ObjectMutation::PutCounters { kind, count } => {
            require_instant_duration(duration, "v2:put-counters-unexpected-duration")?;
            if matches!(kind, v2::CounterKind::Any) {
                if !ctx.in_trigger
                    && (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
                    && let Some((permanent, opponents_only, tc)) =
                        try_extract_permanent_or_player_target(subject, ctx)?
                {
                    return emit_permanent_or_player_counter_branch(
                        permanent,
                        opponents_only,
                        tc,
                        acc,
                        ctx,
                        |slot, out| {
                            let mut p_sub = BodyAcc::new();
                            let end_dest = ALL_PLAYER_COUNTER_KINDS.len() * 3;
                            for &ek in &ALL_PLAYER_COUNTER_KINDS {
                                let has_cnt = EngineConditionExpr::Compare {
                                    left: Box::new(EngineValueExpr::CounterCount {
                                        subject: CounterSubjectRef::PlayerCounter(
                                            ResolvingPlayer::LoopPlayer,
                                            ek,
                                        ),
                                        kind: Some(ek),
                                    }),
                                    op: Comparison::Greater,
                                    right: Box::new(EngineValueExpr::literal(0)),
                                };
                                let skip_dest = p_sub.instructions.len() + 3;
                                p_sub.push(Instruction::BranchCondition {
                                    condition: Box::new(has_cnt),
                                    destination: skip_dest,
                                });
                                p_sub.push(Instruction::MutatePlayer(Box::new(
                                    MutatePlayerSpec::add_counter(
                                        PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer),
                                        ek,
                                        EngineValueExpr::literal(1),
                                    ),
                                )));
                                p_sub.push(Instruction::Jump {
                                    destination: end_dest,
                                });
                            }
                            out.push(Instruction::ForEachPlayerQuery {
                                selector: Box::new(PlayerSelector::Bound(slot)),
                                bind_player: BindingId::LOOP_PLAYER,
                                body: Box::new(p_sub.into_body()?),
                            });
                            Ok(())
                        },
                        |slot, out, c| {
                            emit_object_mutation_selected(
                                ObjectQuery::Bound(slot),
                                ZoneSelection::All,
                                EngineObjectMutation::Counters(CounterOp::EachKind(
                                    EachCounterKindOp::AddOneChosenPresent,
                                )),
                                out,
                                c,
                            )
                        },
                    );
                }
                let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
                if let Some(kind_binding) = ctx.last_chosen_counter_kind_binding {
                    effect::register_value_expr_player_targets(count, acc, ctx)?;
                    let amount = value::lower_value_expr(count, ctx)?;
                    return emit_object_mutation_selected(
                        source,
                        selection,
                        EngineObjectMutation::Counters(CounterOp::AddBoundKind {
                            kind_binding,
                            amount,
                        }),
                        acc,
                        ctx,
                    );
                }
                let each_op = if ctx.in_trigger {
                    EachCounterKindOp::CopyFromTriggerEvent
                } else {
                    EachCounterKindOp::AddOneChosenPresent
                };
                return emit_object_mutation_selected(
                    source,
                    selection,
                    EngineObjectMutation::Counters(CounterOp::EachKind(each_op)),
                    acc,
                    ctx,
                );
            }
            if matches!(kind, v2::CounterKind::Chosen) {
                let Some(kind_binding) = ctx.last_chosen_counter_kind_binding else {
                    return Err(LoweringError::Unsupported("v2:counter:un-set"));
                };
                let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
                effect::register_value_expr_player_targets(count, acc, ctx)?;
                let amount = value::lower_value_expr(count, ctx)?;
                return emit_object_mutation_selected(
                    source,
                    selection,
                    EngineObjectMutation::Counters(CounterOp::AddBoundKind {
                        kind_binding,
                        amount,
                    }),
                    acc,
                    ctx,
                );
            }
            let engine_kind = atoms::lower_counter_kind(kind)?;
            if engine_kind.is_player_counter()
                && (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
                && let Some((permanent, opponents_only, tc)) =
                    try_extract_permanent_or_player_target(subject, ctx)?
            {
                effect::register_value_expr_player_targets(count, acc, ctx)?;
                let amount = value::lower_value_expr(count, ctx)?;
                return emit_permanent_or_player_counter_branch(
                    permanent,
                    opponents_only,
                    tc,
                    acc,
                    ctx,
                    |slot, out| {
                        out.push(Instruction::MutatePlayer(Box::new(
                            MutatePlayerSpec::add_counter(
                                PlayerSelector::Bound(slot),
                                engine_kind,
                                amount.clone(),
                            ),
                        )));
                        Ok(())
                    },
                    |slot, out, c| {
                        emit_object_mutation_selected(
                            ObjectQuery::Bound(slot),
                            ZoneSelection::All,
                            EngineObjectMutation::Counters(CounterOp::Add {
                                kind: engine_kind,
                                amount: amount.clone(),
                            }),
                            out,
                            c,
                        )
                    },
                );
            }
            if engine_kind.is_player_counter()
                && subject_is_player_counter_target(subject, true, acc, ctx)
            {
                effect::register_value_expr_player_targets(count, acc, ctx)?;
                let amount = value::lower_value_expr(count, ctx)?;
                return emit_player_counter_op(subject, acc, ctx, |rp, out| {
                    out.push(Instruction::MutatePlayer(Box::new(
                        MutatePlayerSpec::add_counter(
                            PlayerSelector::Resolving(rp),
                            engine_kind,
                            amount,
                        ),
                    )));
                    Ok(())
                });
            }
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let amount = value::lower_value_expr(count, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Counters(CounterOp::Add {
                    kind: engine_kind,
                    amount,
                }),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::PutUpToCounters { kind, count } => {
            require_instant_duration(duration, "v2:put-counters-unexpected-duration")?;
            let engine_kind = atoms::lower_counter_kind(kind)?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let max_amount = value::lower_value_expr(count, ctx)?;
            let chosen_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::Number {
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(max_amount),
                },
                category: ChoiceCategory::Generic,
                bind_to: chosen_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Counters(CounterOp::Add {
                    kind: engine_kind,
                    amount: EngineValueExpr::BoundInt(chosen_slot),
                }),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::RemoveCounters { kind, count, all } => {
            require_instant_duration(duration, "v2:remove-counters-unexpected-duration")?;
            let explicit_player_kind = match kind {
                v2::CounterKind::Any | v2::CounterKind::ReferencedByObject => None,
                other => {
                    let ek = atoms::lower_counter_kind(other)?;
                    ek.is_player_counter().then_some(ek)
                }
            };
            if (matches!(kind, v2::CounterKind::Any) || explicit_player_kind.is_some())
                && (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
                && let Some((permanent, opponents_only, tc)) =
                    try_extract_permanent_or_player_target(subject, ctx)?
            {
                let engine_kind = match kind {
                    v2::CounterKind::Any => None,
                    other => Some(atoms::lower_counter_kind(other)?),
                };
                let amount_opt = if *all {
                    None
                } else {
                    Some(match count {
                        Some(expr) => {
                            effect::register_value_expr_player_targets(expr, acc, ctx)?;
                            value::lower_value_expr(expr, ctx)?
                        }
                        None => EngineValueExpr::literal(1),
                    })
                };
                let kinds: &[EngineCounterKind] = if let Some(ref ek) = explicit_player_kind {
                    std::slice::from_ref(ek)
                } else {
                    &ALL_PLAYER_COUNTER_KINDS
                };
                return emit_permanent_or_player_counter_branch(
                    permanent,
                    opponents_only,
                    tc,
                    acc,
                    ctx,
                    |slot, out| {
                        let mut p_sub = BodyAcc::new();
                        for &ek in kinds {
                            let current = EngineValueExpr::CounterCount {
                                subject: CounterSubjectRef::PlayerCounter(
                                    ResolvingPlayer::LoopPlayer,
                                    ek,
                                ),
                                kind: Some(ek),
                            };
                            let pay_amt = if let Some(ref amt) = amount_opt {
                                EngineValueExpr::Conditional {
                                    left: Box::new(current.clone()),
                                    comparison: Comparison::Less,
                                    right: Box::new(amt.clone()),
                                    then_value: Box::new(current),
                                    else_value: Box::new(amt.clone()),
                                }
                            } else {
                                current
                            };
                            p_sub.push(Instruction::MutatePlayer(Box::new(
                                MutatePlayerSpec::pay_counter(
                                    PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer),
                                    ek,
                                    pay_amt,
                                ),
                            )));
                        }
                        out.push(Instruction::ForEachPlayerQuery {
                            selector: Box::new(PlayerSelector::Bound(slot)),
                            bind_player: BindingId::LOOP_PLAYER,
                            body: Box::new(p_sub.into_body()?),
                        });
                        Ok(())
                    },
                    |slot, out, c| {
                        let obj_op = if let Some(ref amt) = amount_opt {
                            CounterOp::Remove {
                                kind: engine_kind,
                                amount: amt.clone(),
                            }
                        } else {
                            CounterOp::Clear { kind: engine_kind }
                        };
                        emit_object_mutation_selected(
                            ObjectQuery::Bound(slot),
                            ZoneSelection::All,
                            EngineObjectMutation::Counters(obj_op),
                            out,
                            c,
                        )
                    },
                );
            }
            if (matches!(kind, v2::CounterKind::Any) || explicit_player_kind.is_some())
                && subject_is_player_counter_target(
                    subject,
                    explicit_player_kind.is_some(),
                    acc,
                    ctx,
                )
            {
                let kinds: &[EngineCounterKind] = if let Some(ref ek) = explicit_player_kind {
                    std::slice::from_ref(ek)
                } else {
                    &ALL_PLAYER_COUNTER_KINDS
                };
                if *all {
                    return emit_player_counter_op(subject, acc, ctx, |rp, out| {
                        for &ek in kinds {
                            let current = EngineValueExpr::CounterCount {
                                subject: CounterSubjectRef::PlayerCounter(rp, ek),
                                kind: Some(ek),
                            };
                            out.push(Instruction::MutatePlayer(Box::new(
                                MutatePlayerSpec::pay_counter(
                                    PlayerSelector::Resolving(rp),
                                    ek,
                                    current,
                                ),
                            )));
                        }
                        Ok(())
                    });
                }
                let amount = match count {
                    Some(expr) => {
                        effect::register_value_expr_player_targets(expr, acc, ctx)?;
                        value::lower_value_expr(expr, ctx)?
                    }
                    None => EngineValueExpr::literal(1),
                };
                return emit_player_counter_op(subject, acc, ctx, |rp, out| {
                    for &ek in kinds {
                        let current = EngineValueExpr::CounterCount {
                            subject: CounterSubjectRef::PlayerCounter(rp, ek),
                            kind: Some(ek),
                        };
                        let capped = EngineValueExpr::Conditional {
                            left: Box::new(current.clone()),
                            comparison: Comparison::Less,
                            right: Box::new(amount.clone()),
                            then_value: Box::new(current),
                            else_value: Box::new(amount.clone()),
                        };
                        out.push(Instruction::MutatePlayer(Box::new(
                            MutatePlayerSpec::pay_counter(
                                PlayerSelector::Resolving(rp),
                                ek,
                                capped,
                            ),
                        )));
                    }
                    Ok(())
                });
            }
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            let engine_kind = match kind {
                v2::CounterKind::Any => None,
                v2::CounterKind::ReferencedByObject => {
                    acc.instructions.iter().rev().find_map(|ins| match ins {
                        Instruction::MutateObject(m) => match &m.op {
                            EngineObjectMutation::Counters(
                                CounterOp::Add { kind, .. }
                                | CounterOp::Remove {
                                    kind: Some(kind), ..
                                }
                                | CounterOp::RemoveExact {
                                    kind: Some(kind), ..
                                }
                                | CounterOp::Clear { kind: Some(kind) },
                            ) => Some(*kind),
                            _ => None,
                        },
                        Instruction::BranchCondition { condition, .. } => {
                            fn find_cond_counter_kind(
                                cond: &EngineConditionExpr,
                            ) -> Option<EngineCounterKind> {
                                match cond {
                                    EngineConditionExpr::Compare { left, right, .. } => {
                                        for e in [left.as_ref(), right.as_ref()] {
                                            if let EngineValueExpr::CounterCount {
                                                kind: Some(k),
                                                ..
                                            } = e
                                            {
                                                return Some(*k);
                                            }
                                        }
                                        None
                                    }
                                    EngineConditionExpr::Resolution(rc) => {
                                        for e in [&rc.left, &rc.right] {
                                            if let EngineValueExpr::CounterCount {
                                                kind: Some(k),
                                                ..
                                            } = e
                                            {
                                                return Some(*k);
                                            }
                                        }
                                        None
                                    }
                                    EngineConditionExpr::And(cs) | EngineConditionExpr::Or(cs) => {
                                        cs.iter().find_map(find_cond_counter_kind)
                                    }
                                    EngineConditionExpr::Not(inner) => {
                                        find_cond_counter_kind(inner)
                                    }
                                    _ => None,
                                }
                            }
                            find_cond_counter_kind(condition)
                        }
                        _ => None,
                    })
                }
                other => Some(atoms::lower_counter_kind(other)?),
            };
            ctx.last_counter_removed_in_body = true;
            let op = if *all {
                CounterOp::Clear { kind: engine_kind }
            } else {
                let amount = match count {
                    Some(expr) => {
                        effect::register_value_expr_player_targets(expr, acc, ctx)?;
                        value::lower_value_expr(expr, ctx)?
                    }
                    None => EngineValueExpr::literal(1),
                };
                if ctx.exact_remove_counters {
                    CounterOp::RemoveExact {
                        kind: engine_kind,
                        amount,
                    }
                } else {
                    CounterOp::Remove {
                        kind: engine_kind,
                        amount,
                    }
                }
            };
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Counters(op),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::MoveCounters {
            from,
            to,
            kind,
            count,
            any_number,
        } => {
            require_instant_duration(duration, "v2:move-counters-unexpected-duration")?;
            // CR 122.8: In a triggered ability with an object subject ("Whenever a creature you
            // control leaves the battlefield, if it had counters on it, put those counters on ~"),
            // `put those counters on <dest>` duplicates the departed permanent's LKI counters onto
            // `<dest>` without clearing them from the departed object (e.g. The Ozolith).
            if ctx.in_trigger
                && ctx.trigger_has_object_subject
                && !ctx.last_counter_removed_in_body
                && matches!(from.as_ref(), v2::SubjectRef::SelfObject)
                && *kind == v2::CounterKind::Any
                && matches!(
                    count,
                    Some(v2::ValueExpr::PriorActionCount(
                        v2::PriorActionKind::ThatMany
                    ))
                )
            {
                let to_q = lower_mutation_subject_query(to, acc, ctx)?;
                return emit_object_mutation(
                    to_q,
                    EngineObjectMutation::Counters(CounterOp::TransferFromTriggeringLki),
                    acc,
                    ctx,
                );
            }
            let engine_kind = match kind {
                v2::CounterKind::Any => None,
                v2::CounterKind::ReferencedByObject => {
                    acc.instructions.iter().rev().find_map(|ins| match ins {
                        Instruction::MutateObject(m) => match &m.op {
                            EngineObjectMutation::Counters(
                                CounterOp::Add { kind, .. }
                                | CounterOp::Remove {
                                    kind: Some(kind), ..
                                }
                                | CounterOp::RemoveExact {
                                    kind: Some(kind), ..
                                }
                                | CounterOp::Clear { kind: Some(kind) },
                            ) => Some(*kind),
                            _ => None,
                        },
                        Instruction::BranchCondition { condition, .. } => {
                            fn find_cond_counter_kind(
                                cond: &EngineConditionExpr,
                            ) -> Option<EngineCounterKind> {
                                match cond {
                                    EngineConditionExpr::Compare { left, right, .. } => {
                                        for e in [left.as_ref(), right.as_ref()] {
                                            if let EngineValueExpr::CounterCount {
                                                kind: Some(k),
                                                ..
                                            } = e
                                            {
                                                return Some(*k);
                                            }
                                        }
                                        None
                                    }
                                    EngineConditionExpr::Resolution(rc) => {
                                        for e in [&rc.left, &rc.right] {
                                            if let EngineValueExpr::CounterCount {
                                                kind: Some(k),
                                                ..
                                            } = e
                                            {
                                                return Some(*k);
                                            }
                                        }
                                        None
                                    }
                                    EngineConditionExpr::And(cs) | EngineConditionExpr::Or(cs) => {
                                        cs.iter().find_map(find_cond_counter_kind)
                                    }
                                    EngineConditionExpr::Not(inner) => {
                                        find_cond_counter_kind(inner)
                                    }
                                    _ => None,
                                }
                            }
                            find_cond_counter_kind(condition)
                        }
                        _ => None,
                    })
                }
                other => Some(atoms::lower_counter_kind(other)?),
            };
            let amount = match count {
                Some(expr) => {
                    effect::register_value_expr_player_targets(expr, acc, ctx)?;
                    Some(value::lower_value_expr(expr, ctx)?)
                }
                None => None,
            };
            if (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
                && matches!(from.as_ref(), v2::SubjectRef::TargetObject { .. })
                && let v2::SubjectRef::TargetObject {
                    filter: to_filter,
                    count: to_count,
                    another: to_another,
                } = to.as_ref()
            {
                let (bt1, tc1) = atoms::lower_subject_to_target(from, ctx)?;
                // On the second target of a two-target pair ("onto a second/another target creature"),
                // `another` means distinct from the first target, not other than the ability's source.
                let to_without_self_exclude = v2::SubjectRef::TargetObject {
                    filter: to_filter.clone(),
                    count: *to_count,
                    another: false,
                };
                let (bt2, tc2) = atoms::lower_subject_to_target(&to_without_self_exclude, ctx)?;
                if let (Some(k1), Some(k2)) = (
                    SingleTargetKind::from_body_target(&bt1),
                    SingleTargetKind::from_body_target(&bt2),
                ) {
                    let (min1, max1) = atoms::lower_target_count_bounds(tc1)?;
                    let (min2, max2) = atoms::lower_target_count_bounds(tc2)?;
                    let s1 = ctx.alloc_binding()?;
                    let s2 = ctx.alloc_binding()?;
                    let idx1 = acc.register_multi_slot(TargetSlotSpec::new(k1, min1, max1, s1))?;
                    let mut slot2 = TargetSlotSpec::new(k2, min2, max2, s2);
                    if *to_another {
                        slot2 = slot2.with_relation(
                            spellwake_engine::program::TargetSlotRelation::DistinctFromSlot(idx1),
                        );
                    }
                    acc.register_multi_slot(slot2)?;
                    ctx.has_object_target = true;
                    return emit_object_mutation(
                        ObjectQuery::Bound(s1),
                        EngineObjectMutation::Counters(CounterOp::Move {
                            to: ObjectQuery::Bound(s2),
                            kind: engine_kind,
                            amount,
                        }),
                        acc,
                        ctx,
                    );
                }
            }
            if !acc.target_set && try_emit_two_target_pair(from, to, acc, ctx)? {
                return emit_object_mutation(
                    ObjectQuery::LinkedTarget { index: 0 },
                    EngineObjectMutation::Counters(CounterOp::Move {
                        to: ObjectQuery::LinkedTarget { index: 1 },
                        kind: engine_kind,
                        amount,
                    }),
                    acc,
                    ctx,
                );
            }
            let from_q = lower_mutation_subject_query(from, acc, ctx)?;
            let to_q = lower_mutation_subject_query(to, acc, ctx)?;
            if *any_number
                && amount.is_none()
                && let Some(ck) = engine_kind
                && matches!(
                    to.as_ref(),
                    v2::SubjectRef::Group(_) | v2::SubjectRef::Counted { .. }
                )
            {
                let counter_subject = match from_q {
                    ObjectQuery::Source => {
                        Some(spellwake_engine::program::CounterSubjectRef::AbilitySource)
                    }
                    ObjectQuery::Targets => {
                        Some(spellwake_engine::program::CounterSubjectRef::TargetObject)
                    }
                    _ => None,
                };
                if let Some(c_subj) = counter_subject {
                    let keep_going = ctx.alloc_binding()?;
                    let dest_slot = ctx.alloc_binding()?;
                    let amt_slot = ctx.alloc_binding()?;
                    let remaining_counters = EngineValueExpr::CounterCount {
                        subject: c_subj,
                        kind: Some(ck),
                    };
                    acc.push(Instruction::BindEnv {
                        binding: keep_going,
                        value: Box::new(spellwake_engine::toolbox::ExecValue::Bool(true)),
                    });
                    let mut move_spec = MutateObjectSpec::all(
                        from_q.clone(),
                        EngineObjectMutation::Counters(CounterOp::Move {
                            to: ObjectQuery::Bound(dest_slot),
                            kind: Some(ck),
                            amount: Some(EngineValueExpr::BoundInt(amt_slot)),
                        }),
                    );
                    move_spec.bind_succeeded = Some(keep_going);
                    let loop_instructions = vec![
                        Instruction::PromptChoice(Box::new(
                            spellwake_engine::toolbox::PromptChoiceSpec {
                                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                                domain: spellwake_engine::toolbox::PromptDomain::Objects {
                                    query: to_q.clone(),
                                    min: Box::new(EngineValueExpr::literal(0)),
                                    max: Box::new(EngineValueExpr::literal(1)),
                                    constraint: None,
                                    max_total_power: None,
                                    min_total_power: None,
                                    hidden: false,
                                    append_bindings: false,
                                },
                                category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                                bind_to: dest_slot,
                                bind_unchosen: None,
                                tag_partition: None,
                                auto_resolve_trivial: false,
                                option_branches: Vec::new(),
                            },
                        )),
                        Instruction::BranchCondition {
                            condition: Box::new(EngineConditionExpr::AnyMatch {
                                query: Box::new(ObjectQuery::Bound(dest_slot)),
                                filter: Box::new(EngineObjectFilter::any()),
                            }),
                            destination: 4,
                        },
                        Instruction::PromptChoice(Box::new(
                            spellwake_engine::toolbox::PromptChoiceSpec {
                                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                                domain: spellwake_engine::toolbox::PromptDomain::Number {
                                    min: Box::new(EngineValueExpr::literal(1)),
                                    max: Box::new(remaining_counters.clone()),
                                },
                                category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                                bind_to: amt_slot,
                                bind_unchosen: None,
                                tag_partition: None,
                                auto_resolve_trivial: false,
                                option_branches: Vec::new(),
                            },
                        )),
                        Instruction::MutateObject(Box::new(move_spec)),
                    ];
                    acc.push(Instruction::RepeatLoop(Box::new(
                        spellwake_engine::program::RepeatLoopSpec {
                            body: ExecutableBody::new(BodyTarget::None, loop_instructions),
                            count: None,
                            continue_if: Some(EngineConditionExpr::And(vec![
                                EngineConditionExpr::BoundBool(keep_going),
                                EngineConditionExpr::Compare {
                                    left: Box::new(remaining_counters),
                                    op: Comparison::GreaterOrEqual,
                                    right: Box::new(EngineValueExpr::literal(1)),
                                },
                                EngineConditionExpr::AnyMatch {
                                    query: Box::new(to_q),
                                    filter: Box::new(EngineObjectFilter::any()),
                                },
                            ])),
                            check_before_first: true,
                            optional_repeat_by: None,
                            reset_continue_slot: Some(keep_going),
                            player_rebind: None,
                            max_iterations: 256,
                            completed_iterations: 0,
                        },
                    )));
                    ctx.bindings.second_permanent_binding = Some(dest_slot);
                    return Ok(());
                }
            }
            if matches!(
                to.as_ref(),
                v2::SubjectRef::Group(_) | v2::SubjectRef::Counted { .. }
            ) {
                let dest_slot = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(
                    spellwake_engine::toolbox::PromptChoiceSpec {
                        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        domain: spellwake_engine::toolbox::PromptDomain::Objects {
                            query: to_q,
                            min: Box::new(EngineValueExpr::literal(1)),
                            max: Box::new(EngineValueExpr::literal(1)),
                            constraint: None,
                            max_total_power: None,
                            min_total_power: None,
                            hidden: false,
                            append_bindings: false,
                        },
                        category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                        bind_to: dest_slot,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    },
                )));
                ctx.bindings.second_permanent_binding = Some(dest_slot);
                return emit_object_mutation(
                    from_q,
                    EngineObjectMutation::Counters(CounterOp::Move {
                        to: ObjectQuery::Bound(dest_slot),
                        kind: engine_kind,
                        amount,
                    }),
                    acc,
                    ctx,
                );
            }
            emit_object_mutation(
                from_q,
                EngineObjectMutation::Counters(CounterOp::Move {
                    to: to_q,
                    kind: engine_kind,
                    amount,
                }),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::DistributeCounters { kind, count, up_to } => {
            require_instant_duration(duration, "v2:distribute-counters-unexpected-duration")?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let engine_kind = atoms::lower_counter_kind(kind)?;
            if engine_kind.is_player_counter() {
                return Err(LoweringError::Unsupported("v2:distribute-counters-player"));
            }
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let total = value::lower_value_expr(count, ctx)?;
            if let EngineValueExpr::Literal(ref n) = total
                && !n.is_positive()
            {
                return Err(LoweringError::Unsupported("v2:distribute-counters-zero"));
            }
            acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::distribute_counters_among(query, engine_kind, total, *up_to),
            )));
            Ok(())
        }
        v2::ObjectMutation::DoubleCounters { kind } => {
            require_instant_duration(duration, "v2:double-counters-unexpected-duration")?;
            let engine_kind = match kind {
                None | Some(v2::CounterKind::Any) => None,
                Some(k) => Some(atoms::lower_counter_kind(k)?),
            };
            let explicit_player_kind = engine_kind.filter(|k| k.is_player_counter());
            if (engine_kind.is_none() || explicit_player_kind.is_some())
                && (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
                && let Some((permanent, opponents_only, tc)) =
                    try_extract_permanent_or_player_target(subject, ctx)?
            {
                let kinds: &[EngineCounterKind] = if let Some(ref ek) = explicit_player_kind {
                    std::slice::from_ref(ek)
                } else {
                    &ALL_PLAYER_COUNTER_KINDS
                };
                return emit_permanent_or_player_counter_branch(
                    permanent,
                    opponents_only,
                    tc,
                    acc,
                    ctx,
                    |slot, out| {
                        let mut p_sub = BodyAcc::new();
                        for &ek in kinds {
                            let current = EngineValueExpr::CounterCount {
                                subject: CounterSubjectRef::PlayerCounter(
                                    ResolvingPlayer::LoopPlayer,
                                    ek,
                                ),
                                kind: Some(ek),
                            };
                            p_sub.push(Instruction::MutatePlayer(Box::new(
                                MutatePlayerSpec::add_counter(
                                    PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer),
                                    ek,
                                    current,
                                ),
                            )));
                        }
                        out.push(Instruction::ForEachPlayerQuery {
                            selector: Box::new(PlayerSelector::Bound(slot)),
                            bind_player: BindingId::LOOP_PLAYER,
                            body: Box::new(p_sub.into_body()?),
                        });
                        Ok(())
                    },
                    |slot, out, c| {
                        emit_object_mutation_selected(
                            ObjectQuery::Bound(slot),
                            ZoneSelection::All,
                            EngineObjectMutation::Counters(CounterOp::Double { kind: engine_kind }),
                            out,
                            c,
                        )
                    },
                );
            }
            if (engine_kind.is_none() || explicit_player_kind.is_some())
                && subject_is_player_counter_target(
                    subject,
                    explicit_player_kind.is_some(),
                    acc,
                    ctx,
                )
            {
                let kinds: &[EngineCounterKind] = if let Some(ref ek) = explicit_player_kind {
                    std::slice::from_ref(ek)
                } else {
                    &ALL_PLAYER_COUNTER_KINDS
                };
                return emit_player_counter_op(subject, acc, ctx, |rp, out| {
                    for &ek in kinds {
                        let current = EngineValueExpr::CounterCount {
                            subject: CounterSubjectRef::PlayerCounter(rp, ek),
                            kind: Some(ek),
                        };
                        out.push(Instruction::MutatePlayer(Box::new(
                            MutatePlayerSpec::add_counter(
                                PlayerSelector::Resolving(rp),
                                ek,
                                current,
                            ),
                        )));
                    }
                    Ok(())
                });
            }
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Counters(CounterOp::Double { kind: engine_kind }),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::DoubleStat { power, toughness } => {
            if !*power && !*toughness {
                return Err(LoweringError::Unsupported("v2:double-stat-neither"));
            }
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::double_pt(query, *power, *toughness, dur),
            )));
            ctx.last_moved_binding = Some(BindingId::LAST_CONTINUOUS_AFFECTED);
            ctx.last_antecedent_is_source = false;
            Ok(())
        }
        v2::ObjectMutation::ScaleStat {
            power,
            toughness,
            factor,
        } => {
            if !*power && !*toughness {
                return Err(LoweringError::Unsupported("v2:scale-stat-neither"));
            }
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::scale_pt(query, *power, *toughness, *factor, dur),
            )));
            ctx.last_moved_binding = Some(BindingId::LAST_CONTINUOUS_AFFECTED);
            ctx.last_antecedent_is_source = false;
            Ok(())
        }
        v2::ObjectMutation::BecomeCopy { source, exceptions } => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            if let v2::SubjectRef::Group(flt) = source.as_ref()
                && flt.zones.is_empty()
                && flt.any_card
                && flt
                    .predicates
                    .iter()
                    .any(|p| matches!(p, v2::FilterPredicate::OfChosenName))
            {
                let target_query = lower_mutation_subject_query(subject, acc, ctx)?;
                let eng_exceptions =
                    crate::v2_lowering::token::lower_copy_exceptions(exceptions, ctx)?;
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec {
                        selector: Some(target_query),
                        duration: dur,
                        payload: ContinuousPayload::BecomeCopyOfChosenName {
                            name_binding: ctx.bindings.last_chosen_card_name_binding,
                            exceptions: Box::new(eng_exceptions),
                        },
                        condition: None,
                        as_emblem: None,
                        emblem_label: None,
                        one_shot: false,
                        record_chosen_player: None,
                    },
                )));
                return Ok(());
            }
            if (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
                && matches!(subject, v2::SubjectRef::TargetObject { .. })
                && matches!(source.as_ref(), v2::SubjectRef::TargetObject { .. })
            {
                let (bt1, tc1) = atoms::lower_subject_to_target(subject, ctx)?;
                let (bt2, tc2) = atoms::lower_subject_to_target(source, ctx)?;
                if let (Some(k1), Some(k2)) = (
                    SingleTargetKind::from_body_target(&bt1),
                    SingleTargetKind::from_body_target(&bt2),
                ) {
                    let (min1, max1) = atoms::lower_target_count_bounds(tc1)?;
                    let (min2, max2) = atoms::lower_target_count_bounds(tc2)?;
                    let s1 = ctx.alloc_binding()?;
                    let s2 = ctx.alloc_binding()?;
                    let idx1 = acc.register_multi_slot(TargetSlotSpec::new(k1, min1, max1, s1))?;
                    let mut slot2 = TargetSlotSpec::new(k2, min2, max2, s2);
                    if matches!(
                        source.as_ref(),
                        v2::SubjectRef::TargetObject { another: true, .. }
                    ) {
                        slot2 = slot2.with_relation(
                            spellwake_engine::program::TargetSlotRelation::DistinctFromSlot(idx1),
                        );
                    }
                    acc.register_multi_slot(slot2)?;
                    ctx.has_object_target = true;
                    let exc = ctx.with_granted_ability_ctx(false, |inner_ctx| {
                        token::lower_copy_exceptions(exceptions, inner_ctx)
                    })?;
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::become_copy(
                            ObjectQuery::Bound(s1),
                            ObjectQuery::Bound(s2),
                            dur,
                            exc,
                        ),
                    )));
                    return Ok(());
                }
            }
            let receiver = lower_mutation_subject_query(subject, acc, ctx)?;
            let donor = lower_mutation_subject_query(source, acc, ctx)?;
            let exc = ctx.with_granted_ability_ctx(false, |inner_ctx| {
                token::lower_copy_exceptions(exceptions, inner_ctx)
            })?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::become_copy(receiver, donor, dur, exc),
            )));
            Ok(())
        }
        v2::ObjectMutation::BecomeColors {
            colors,
            keep_existing_colors,
        } => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let color_set = atoms::lower_color_set(*colors);
            let op = if *keep_existing_colors {
                ColorOperation::Add(color_set)
            } else {
                ColorOperation::Set(color_set)
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Color(op)]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::BecomeCreatureTypes {
            subtypes,
            add_types,
            keep_existing_types,
            base_pt,
            keywords,
        } => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            lower_become_types(
                query,
                subtypes,
                *add_types,
                *keep_existing_types,
                *base_pt,
                keywords,
                dur,
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::BecomeChosen(kind) => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let part = match kind {
                v2::CharacteristicKind::Color => {
                    let has_color_choice = acc.instructions.iter().any(|ins| {
                        matches!(
                            ins,
                            Instruction::PromptChoice(spec)
                                if matches!(spec.domain, PromptDomain::Color { .. })
                        )
                    });
                    if !has_color_choice {
                        acc.push(Instruction::PromptChoice(Box::new(
                            PromptChoiceSpec::choose_value(
                                ResolvingPlayer::Controller,
                                PromptDomain::Color {
                                    allowed: spellwake_engine::program::ColorMask::EMPTY,
                                },
                            ),
                        )));
                    }
                    ResolvedPartSpec::ChosenColor { add: false }
                }
                v2::CharacteristicKind::BasicLandType => {
                    let has_land_choice = acc.instructions.iter().any(|ins| {
                        matches!(
                            ins,
                            Instruction::PromptChoice(spec)
                                if matches!(
                                    spec.domain,
                                    PromptDomain::Subtype {
                                        kind: SubtypeChoiceKind::BasicLand,
                                        ..
                                    }
                                )
                        )
                    });
                    if !has_land_choice {
                        acc.push(Instruction::PromptChoice(Box::new(
                            PromptChoiceSpec::choose_value(
                                ResolvingPlayer::Controller,
                                PromptDomain::basic_land_type(),
                            ),
                        )));
                    }
                    ResolvedPartSpec::ChosenBasicLandType { add: false }
                }
                v2::CharacteristicKind::CreatureType => {
                    let slot = resolve_or_emit_creature_type_choice(acc);
                    ResolvedPartSpec::Type(TypeChangeSpec {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Set(InstructionSubtypeOperand::Chosen(slot)),
                    })
                }
                v2::CharacteristicKind::CardType | v2::CharacteristicKind::CardTypeFrom(_) => {
                    return Err(LoweringError::Unsupported("v2:become-chosen-card-type"));
                }
                v2::CharacteristicKind::CardName
                | v2::CharacteristicKind::NonlandCardName
                | v2::CharacteristicKind::CardNameExceptBasicLand => {
                    return Err(LoweringError::Unsupported("v2:become-chosen-card-name"));
                }
                v2::CharacteristicKind::NonbasicLandCardName => {
                    return Err(LoweringError::Unsupported(
                        "v2:become-chosen-nonbasic-land-card-name",
                    ));
                }
                v2::CharacteristicKind::LandType => {
                    return Err(LoweringError::Unsupported("v2:become-chosen-land-type"));
                }
                v2::CharacteristicKind::ColorWord => {
                    return Err(LoweringError::Unsupported("v2:become-chosen-color-word"));
                }
                v2::CharacteristicKind::BasicLandTypes(_) => {
                    return Err(LoweringError::Unsupported(
                        "v2:become-chosen-basic-land-types",
                    ));
                }
                v2::CharacteristicKind::OddOrEven => {
                    return Err(LoweringError::Unsupported("v2:become-chosen-odd-or-even"));
                }
                v2::CharacteristicKind::BinaryMode => {
                    return Err(LoweringError::Unsupported("v2:become-chosen-binary-mode"));
                }
                v2::CharacteristicKind::Number | v2::CharacteristicKind::NumberRange { .. } => {
                    return Err(LoweringError::Unsupported("v2:become-chosen-number"));
                }
                v2::CharacteristicKind::CreatureCardName => {
                    return Err(LoweringError::Unsupported(
                        "v2:become-chosen-creature-card-name",
                    ));
                }
                v2::CharacteristicKind::NonbasicLandType => {
                    return Err(LoweringError::Unsupported(
                        "v2:become-chosen-nonbasic-land-type",
                    ));
                }
                v2::CharacteristicKind::Direction => {
                    return Err(LoweringError::Unsupported("v2:become-chosen-direction"));
                }
                v2::CharacteristicKind::PlaneswalkerType => {
                    return Err(LoweringError::Unsupported(
                        "v2:become-chosen-planeswalker-type",
                    ));
                }
                v2::CharacteristicKind::ArtifactCardName => {
                    return Err(LoweringError::Unsupported(
                        "v2:become-chosen-artifact-card-name",
                    ));
                }
                v2::CharacteristicKind::Artist
                | v2::CharacteristicKind::Watermark
                | v2::CharacteristicKind::Rarity
                | v2::CharacteristicKind::Border
                | v2::CharacteristicKind::PrintedCounterKind
                | v2::CharacteristicKind::KeywordOrAbilityWord
                | v2::CharacteristicKind::Consonant
                | v2::CharacteristicKind::TurnPhase => {
                    return Err(LoweringError::Unsupported("v2:become-chosen-un-set"));
                }
                v2::CharacteristicKind::EnchantmentCardName => {
                    return Err(LoweringError::Unsupported(
                        "v2:become-chosen-enchantment-card-name",
                    ));
                }
                v2::CharacteristicKind::InstantOrSorceryCardName => {
                    return Err(LoweringError::Unsupported(
                        "v2:become-chosen-instant-or-sorcery-card-name",
                    ));
                }
                v2::CharacteristicKind::LandCardName => {
                    return Err(LoweringError::Unsupported(
                        "v2:become-chosen-land-card-name",
                    ));
                }
                v2::CharacteristicKind::PermanentType => {
                    return Err(LoweringError::Unsupported(
                        "v2:become-chosen-permanent-type",
                    ));
                }
                v2::CharacteristicKind::NonartifactNonlandCardName => {
                    return Err(LoweringError::Unsupported(
                        "v2:become-chosen-nonartifact-nonland-card-name",
                    ));
                }
                v2::CharacteristicKind::Word => {
                    return Err(LoweringError::Unsupported("v2:wave6:choose-word"));
                }
                v2::CharacteristicKind::Letter => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:become-chosen-letter",
                    ));
                }
                v2::CharacteristicKind::NumberInRange { .. } => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:become-chosen-number-in-range",
                    ));
                }
                v2::CharacteristicKind::NumberAtLeast(_) => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:become-chosen-number-at-least",
                    ));
                }
                v2::CharacteristicKind::NumberAtMost(_) => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:become-chosen-number-at-most",
                    ));
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(query, ResolvedPartsSpec(vec![part]), dur),
            )));
            Ok(())
        }
        v2::ObjectMutation::GainControl { controller } => {
            if let v2::Duration::DuringNextTurnOf(_)
            | v2::Duration::DuringNextCombatOf(_)
            | v2::Duration::UntilEndOfNextTurn = duration
                && atoms::is_player_subject(subject)
            {
                let scope = match duration {
                    v2::Duration::DuringNextCombatOf(_) => {
                        spellwake_engine::toolbox::TurnControlScope::NextCombatPhase
                    }
                    _ => spellwake_engine::toolbox::TurnControlScope::NextTurn,
                };
                let target_sel = atoms::lower_subject_to_player_selector(subject, acc, ctx)?;
                let ctrl_sel = atoms::lower_player_ref(*controller, acc, ctx)?;
                acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    target_sel,
                    EnginePlayerMutation::TurnFlow(
                        spellwake_engine::toolbox::TurnFlowOp::ControlPlayerTurn {
                            controller: ctrl_sel,
                            scope,
                            extra_turn_after: false,
                        },
                    ),
                ))));
                return Ok(());
            }
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            if *controller == v2::PlayerRef::EachPlayer {
                // Simultaneous directional control rotation of objects chosen one-per-player from
                // the next player in the chosen direction (e.g. Order of Succession:
                // "Each player gains control of the creature they chose.").
                if let Some(dir_slot) = ctx.bindings.last_chosen_direction
                    && let Some(chosen_slot) = ctx.last_moved_binding
                    && match subject {
                        v2::SubjectRef::Group(flt)
                        | v2::SubjectRef::All(flt)
                        | v2::SubjectRef::Each(flt)
                        | v2::SubjectRef::Counted { filter: flt, .. } => {
                            flt.predicates.iter().any(|p| {
                                matches!(
                                    p,
                                    v2::FilterPredicate::AffectedByPriorAction(
                                        v2::PriorActionKind::ChosenThisWay
                                    ) | v2::FilterPredicate::OfChosenPlayer(_)
                                        | v2::FilterPredicate::AlreadyChosen
                                )
                            })
                        }
                        v2::SubjectRef::LastChosenCard
                        | v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::ChosenObject
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent,
                        ) => true,
                        _ => false,
                    }
                {
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec {
                            selector: Some(ObjectQuery::Bound(chosen_slot)),
                            duration: dur,
                            payload: ContinuousPayload::RotateControl {
                                from_left: true,
                                direction_binding: Some(dir_slot),
                            },
                            condition: None,
                            as_emblem: None,
                            emblem_label: None,
                            one_shot: false,
                            record_chosen_player: None,
                        },
                    )));
                    return Ok(());
                }
                // Simultaneous directional control rotation (e.g. Aminatou, the Fateshifter -6:
                // "Each player gains control of all nonland permanents other than Aminatou
                // controlled by the next player in the chosen direction.")
                if let v2::SubjectRef::All(flt) = subject
                    && matches!(
                        flt.controller,
                        Some(
                            ast::ControllerRelation::NextPlayerInDirection
                                | ast::ControllerRelation::PlayerToLeft
                                | ast::ControllerRelation::PlayerToRight
                        )
                    )
                {
                    let (from_left, direction_binding) = match flt.controller {
                        Some(ast::ControllerRelation::NextPlayerInDirection) => (
                            true,
                            Some(ctx.bindings.last_chosen_direction.ok_or(
                                LoweringError::Unsupported("v2:controller:next-direction"),
                            )?),
                        ),
                        Some(ast::ControllerRelation::PlayerToLeft) => (true, None),
                        Some(ast::ControllerRelation::PlayerToRight) => (false, None),
                        _ => unreachable!(),
                    };
                    let mut stripped = flt.clone();
                    stripped.controller = None;
                    let engine_filter = filter::lower_object_filter(&stripped, ctx)?;
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec {
                            selector: Some(ObjectQuery::zone(
                                QueryZone::Battlefield,
                                engine_filter,
                            )),
                            duration: dur,
                            payload: ContinuousPayload::RotateControl {
                                from_left,
                                direction_binding,
                            },
                            condition: None,
                            as_emblem: None,
                            emblem_label: None,
                            one_shot: false,
                            record_chosen_player: None,
                        },
                    )));
                    return Ok(());
                }
                // Simultaneous per-player chosen control rotation (e.g. Inniaz, the Gale Force:
                // "each player gains control of a nonland permanent of your choice controlled
                // by the player to their right.")
                if let v2::SubjectRef::Group(flt) = subject
                    && matches!(
                        flt.controller,
                        Some(
                            ast::ControllerRelation::PlayerToRight
                                | ast::ControllerRelation::PlayerToLeft
                        )
                    )
                    && flt.predicates.iter().any(|p| {
                        matches!(p, v2::FilterPredicate::OfPlayerChoice(v2::PlayerRef::You))
                    })
                {
                    let from_left = flt.controller == Some(ast::ControllerRelation::PlayerToLeft);
                    let mut stripped = flt.clone();
                    stripped.controller = None;
                    stripped.predicates.retain(|p| {
                        !matches!(p, v2::FilterPredicate::OfPlayerChoice(v2::PlayerRef::You))
                    });
                    let engine_filter = filter::lower_object_filter(&stripped, ctx)?;
                    let chosen_slot = ctx.alloc_binding()?;
                    let loop_slot = ctx.alloc_binding()?;
                    let choose_one = Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        domain: PromptDomain::Objects {
                            query: ObjectQuery::zone(
                                QueryZone::BattlefieldControlledBy(Box::new(
                                    PlayerSelector::Bound(loop_slot),
                                )),
                                engine_filter,
                            ),
                            min: Box::new(EngineValueExpr::literal(1)),
                            max: Box::new(EngineValueExpr::literal(1)),
                            constraint: None,
                            max_total_power: None,
                            min_total_power: None,
                            hidden: false,
                            append_bindings: true,
                        },
                        category: ChoiceCategory::Generic,
                        bind_to: chosen_slot,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: true,
                        option_branches: Vec::new(),
                    }));
                    let mut loop_body = BodyAcc::new();
                    loop_body.push(choose_one);
                    acc.push(Instruction::ForEachPlayerQuery {
                        selector: Box::new(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
                        bind_player: loop_slot,
                        body: Box::new(loop_body.into_body()?),
                    });
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec {
                            selector: Some(ObjectQuery::Bound(chosen_slot)),
                            duration: dur,
                            payload: ContinuousPayload::RotateControl {
                                from_left,
                                direction_binding: None,
                            },
                            condition: None,
                            as_emblem: None,
                            emblem_label: None,
                            one_shot: false,
                            record_chosen_player: None,
                        },
                    )));
                    return Ok(());
                }
            }
            if *controller == v2::PlayerRef::You && dur == ResolvedDuration::NoStatedDuration {
                if matches!(
                    subject,
                    v2::SubjectRef::TargetObject {
                        filter,
                        count: v2::TargetCount::Exact(1),
                        ..
                    } if filter.any_spell && !filter.any_permanent && !filter.is_ability
                ) {
                    let (bt, tc) = atoms::lower_subject_to_target(subject, ctx)?;
                    if matches!(
                        bt,
                        BodyTarget::Spell {
                            include_abilities: false,
                            ..
                        }
                    ) && tc == v2::TargetCount::Exact(1)
                    {
                        acc.register_target(bt, tc)?;
                        acc.push(Instruction::StackOp(Box::new(StackOpSpec::gain_control())));
                        return Ok(());
                    }
                }
                if matches!(
                    subject,
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatSpell
                            | v2::AnaphoraRef::SameTarget
                    )
                ) && acc.target_set
                    && matches!(
                        acc.target,
                        BodyTarget::Spell {
                            include_abilities: false,
                            ..
                        }
                    )
                    && acc.target_bounds.is_none()
                    && !acc.x_target_count
                    && !acc.up_to_x_target_count
                {
                    acc.push(Instruction::StackOp(Box::new(StackOpSpec::gain_control())));
                    return Ok(());
                }
            }
            if (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
                && matches!(
                    controller,
                    v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
                )
                && let v2::SubjectRef::TargetObject { count: obj_tc, .. } = subject
                && !matches!(obj_tc, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
            {
                let (obj_bt, _) = atoms::lower_subject_to_target(subject, ctx)?;
                if let Some(
                    obj_kind @ SingleTargetKind::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    },
                ) = SingleTargetKind::from_body_target(&obj_bt)
                {
                    let (min, max) = atoms::lower_target_count_bounds(*obj_tc)?;
                    let player_slot = ctx.alloc_binding()?;
                    let obj_slot = ctx.alloc_binding()?;
                    acc.register_multi_slot(TargetSlotSpec::single(
                        SingleTargetKind::Player {
                            opponents_only: *controller == v2::PlayerRef::TargetOpponent,
                        },
                        player_slot,
                    ))?;
                    acc.register_multi_slot(TargetSlotSpec::new(obj_kind, min, max, obj_slot))?;
                    ctx.has_object_target = true;
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                    return emit_object_mutation(
                        ObjectQuery::Bound(obj_slot),
                        EngineObjectMutation::Control(ControlOp::Gain {
                            controller: PlayerSelector::Bound(player_slot),
                            duration: dur,
                        }),
                        acc,
                        ctx,
                    );
                }
            }
            if !acc.target_set
                && matches!(
                    controller,
                    v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
                )
                && matches!(
                    subject,
                    v2::SubjectRef::TargetObject {
                        count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
                        ..
                    }
                )
            {
                let (obj_bt, obj_tc) = atoms::lower_subject_to_target(subject, ctx)?;
                if matches!(
                    obj_bt,
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    }
                ) {
                    let player_slot = ctx.alloc_binding()?;
                    let mut c1 = BodyAcc::new();
                    c1.register_target(
                        BodyTarget::Player {
                            opponents_only: *controller == v2::PlayerRef::TargetOpponent,
                        },
                        v2::TargetCount::Exact(1),
                    )?;
                    c1.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        domain: PromptDomain::Players {
                            selector: PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer),
                            min: 1,
                            max: 1,
                            random: false,
                            append_to: None,
                        },
                        category: ChoiceCategory::Generic,
                        bind_to: player_slot,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: true,
                        option_branches: Vec::new(),
                    })));
                    let mut c2 = BodyAcc::new();
                    c2.register_target(obj_bt, obj_tc)?;
                    emit_object_mutation_selected(
                        ObjectQuery::Targets,
                        ZoneSelection::All,
                        EngineObjectMutation::Control(ControlOp::Gain {
                            controller: PlayerSelector::Bound(player_slot),
                            duration: dur,
                        }),
                        &mut c2,
                        ctx,
                    )?;
                    acc.push(Instruction::FixedTargetClause(Box::new(c1.into_body()?)));
                    acc.push(Instruction::FixedTargetClause(Box::new(c2.into_body()?)));
                    ctx.has_object_target = false;
                    return Ok(());
                }
            }
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            let ctrl = lower_player_ref_or_choose_opponent(*controller, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Control(ControlOp::Gain {
                    controller: ctrl,
                    duration: dur,
                }),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::AttachTo(host_subject) => {
            if !matches!(duration, v2::Duration::Instant | v2::Duration::Permanent) {
                return Err(LoweringError::Unsupported(
                    "v2:attach-to-unexpected-duration",
                ));
            }
            if (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
                && !matches!(subject, v2::SubjectRef::TargetObject { .. })
                && let Some((permanent, opponents_only, tc)) =
                    try_extract_permanent_or_player_target(host_subject, ctx)?
            {
                let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
                let (min, max) = atoms::lower_target_count_bounds(tc)?;
                let host_slot = ctx.alloc_binding()?;
                acc.register_multi_slot(TargetSlotSpec::new(
                    SingleTargetKind::PermanentOrPlayer {
                        permanent,
                        opponents_only,
                    },
                    min,
                    max,
                    host_slot,
                ))?;
                ctx.has_object_target = true;
                let branch_idx = acc.instructions.len();
                acc.push(Instruction::BranchCondition {
                    condition: Box::new(EngineConditionExpr::TargetIsPlayer),
                    destination: 0,
                });
                emit_object_mutation_selected(
                    source.clone(),
                    selection.clone(),
                    EngineObjectMutation::Attach(AttachOp::ToPlayer {
                        player: PlayerSelector::Bound(host_slot),
                    }),
                    acc,
                    ctx,
                )?;
                let jump_idx = acc.instructions.len();
                acc.push(Instruction::Jump { destination: 0 });
                let obj_start = acc.instructions.len();
                emit_object_mutation_selected(
                    source,
                    selection,
                    EngineObjectMutation::Attach(AttachOp::ToObject {
                        host: Box::new(ObjectQuery::Bound(host_slot)),
                        ability: None,
                    }),
                    acc,
                    ctx,
                )?;
                let after_all = acc.instructions.len();
                if let Some(Instruction::BranchCondition { destination, .. }) =
                    acc.instructions.get_mut(branch_idx)
                {
                    *destination = obj_start;
                }
                if let Some(Instruction::Jump { destination }) = acc.instructions.get_mut(jump_idx)
                {
                    *destination = after_all;
                }
                return Ok(());
            }
            if !acc.target_set && try_emit_two_target_pair(subject, host_subject, acc, ctx)? {
                return emit_object_mutation(
                    ObjectQuery::LinkedTarget { index: 0 },
                    EngineObjectMutation::Attach(AttachOp::ToObject {
                        host: Box::new(ObjectQuery::LinkedTarget { index: 1 }),
                        ability: None,
                    }),
                    acc,
                    ctx,
                );
            }
            if (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
                && matches!(subject, v2::SubjectRef::TargetObject { .. })
                && matches!(
                    host_subject.as_ref(),
                    v2::SubjectRef::TargetObject {
                        count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
                        ..
                    }
                )
            {
                let (bt1, tc1) = atoms::lower_subject_to_target(subject, ctx)?;
                let (bt2, tc2) = atoms::lower_subject_to_target(host_subject, ctx)?;
                if let (Some(k1), Some(k2)) = (
                    SingleTargetKind::from_body_target(&bt1),
                    SingleTargetKind::from_body_target(&bt2),
                ) {
                    let (min1, max1) = atoms::lower_target_count_bounds(tc1)?;
                    let (min2, max2) = atoms::lower_target_count_bounds(tc2)?;
                    let equip_id = ctx.alloc_binding()?;
                    let host_id = ctx.alloc_binding()?;
                    acc.register_multi_slot(TargetSlotSpec::new(k1, min1, max1, equip_id))?;
                    acc.register_multi_slot(TargetSlotSpec::new(k2, min2, max2, host_id))?;
                    ctx.has_object_target = true;
                    emit_object_mutation(
                        ObjectQuery::Bound(equip_id),
                        EngineObjectMutation::Attach(AttachOp::ToObject {
                            host: Box::new(ObjectQuery::Bound(host_id)),
                            ability: None,
                        }),
                        acc,
                        ctx,
                    )?;
                    ctx.last_moved_binding = Some(host_id);
                    return Ok(());
                }
            }
            if !acc.target_set
                && matches!(
                    subject,
                    v2::SubjectRef::TargetObject {
                        count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
                        ..
                    }
                )
                && let Some((opp_only, p_tc)) = match host_subject.as_ref() {
                    v2::SubjectRef::TargetPlayer {
                        opponent_only,
                        count: tc @ (v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1)),
                    } => Some((*opponent_only, *tc)),
                    v2::SubjectRef::Player(v2::PlayerRef::TargetPlayer) => {
                        Some((false, v2::TargetCount::Exact(1)))
                    }
                    v2::SubjectRef::Player(v2::PlayerRef::TargetOpponent) => {
                        Some((true, v2::TargetCount::Exact(1)))
                    }
                    _ => None,
                }
            {
                let (obj_bt, obj_tc) = atoms::lower_subject_to_target(subject, ctx)?;
                if matches!(
                    obj_bt,
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    }
                ) {
                    let player_slot = ctx.alloc_binding()?;
                    let mut c1 = BodyAcc::new();
                    c1.register_target(
                        BodyTarget::Player {
                            opponents_only: opp_only,
                        },
                        p_tc,
                    )?;
                    c1.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        domain: PromptDomain::Players {
                            selector: PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer),
                            min: 1,
                            max: 1,
                            random: false,
                            append_to: None,
                        },
                        category: ChoiceCategory::Generic,
                        bind_to: player_slot,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: true,
                        option_branches: Vec::new(),
                    })));
                    let mut c2 = BodyAcc::new();
                    c2.register_target(obj_bt, obj_tc)?;
                    emit_object_mutation_selected(
                        ObjectQuery::Targets,
                        ZoneSelection::All,
                        EngineObjectMutation::Attach(AttachOp::ToPlayer {
                            player: PlayerSelector::Bound(player_slot),
                        }),
                        &mut c2,
                        ctx,
                    )?;
                    acc.push(Instruction::FixedTargetClause(Box::new(c1.into_body()?)));
                    acc.push(Instruction::FixedTargetClause(Box::new(c2.into_body()?)));
                    ctx.has_object_target = false;
                    return Ok(());
                }
            }
            let prev_target_set = acc.target_set;
            let prev_has_obj_target = ctx.has_object_target;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            let subject_just_registered_target = !prev_target_set && acc.target_set;
            let attach_op = match host_subject.as_ref() {
                v2::SubjectRef::Player(player_ref) => AttachOp::ToPlayer {
                    player: lower_player_ref_or_choose_opponent(*player_ref, acc, ctx)?,
                },
                v2::SubjectRef::TargetPlayer {
                    opponent_only,
                    count,
                } => {
                    acc.register_target(
                        BodyTarget::Player {
                            opponents_only: *opponent_only,
                        },
                        *count,
                    )?;
                    AttachOp::ToPlayer {
                        player: PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer),
                    }
                }
                other if atoms::is_player_subject(other) => AttachOp::ToPlayer {
                    player: atoms::lower_subject_to_player_selector(other, acc, ctx)?,
                },
                other => {
                    // When `subject` (e.g. `target Equipment`) just registered this ability's sole
                    // target, an anaphoric `host_subject` (`it` / `that Cat` / `enchanted creature`)
                    // refers to the prior antecedent (`Source`/`AttachedHost`/`TriggerSubject`),
                    // NOT the Equipment itself.
                    let host_res = if subject_just_registered_target
                        && matches!(other, v2::SubjectRef::Anaphora(_))
                    {
                        let saved_ts = acc.target_set;
                        let saved_hot = ctx.has_object_target;
                        acc.target_set = prev_target_set;
                        ctx.has_object_target = prev_has_obj_target;
                        let res = lower_mutation_subject_query(other, acc, ctx);
                        acc.target_set = saved_ts;
                        ctx.has_object_target = saved_hot;
                        res
                    } else {
                        let res = lower_mutation_subject_query(other, acc, ctx);
                        // CR 301.5c / 303.4d: An attachment cannot attach to itself. When the
                        // attachment (`source`) bound `last_moved_binding` (e.g. returning an
                        // Equipment/Aura to the battlefield before "then attach it to that
                        // creature"), an anaphoric host colliding with `source` refers to the
                        // prior antecedent (such as `TriggerSubject`) rather than the moved
                        // attachment itself.
                        if let Ok(ref host_q) = res
                            && *host_q == source
                            && matches!(source, ObjectQuery::Bound(_))
                            && matches!(other, v2::SubjectRef::Anaphora(_))
                            && ctx.last_moved_binding.is_some()
                        {
                            let saved_moved = ctx.last_moved_binding.take();
                            let alt = lower_mutation_subject_query(other, acc, ctx);
                            ctx.last_moved_binding = saved_moved;
                            if alt.is_ok() { alt } else { res }
                        } else {
                            res
                        }
                    };
                    AttachOp::ToObject {
                        host: Box::new(host_res?),
                        ability: None,
                    }
                }
            };
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Attach(attach_op),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::Unattach => {
            require_instant_duration(duration, "v2:unattach-unexpected-duration")?;
            if let v2::SubjectRef::Group(f) = subject
                && f.predicates
                    .iter()
                    .any(|p| matches!(p, v2::FilterPredicate::FromSource(_)))
            {
                let ef = filter::lower_object_filter(f, ctx)?;
                let source = ObjectQuery::zone(QueryZone::Battlefield, ef);
                let selection = ZoneSelection::Prompt {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    min: Box::new(EngineValueExpr::Literal(1.into())),
                    max: Box::new(EngineValueExpr::Literal(1.into())),
                    constraint: None,
                    category: ChoiceCategory::Generic,
                    hidden: false,
                };
                return emit_object_mutation_selected(
                    source,
                    selection,
                    EngineObjectMutation::Attach(AttachOp::UnattachFromHost),
                    acc,
                    ctx,
                );
            }
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Attach(AttachOp::Unattach),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::ApplyRule(rule) => {
            lower_apply_rule_mutation(subject, rule, duration, acc, ctx)
        }
        v2::ObjectMutation::CantBeRegenerated => {
            let dur = duration_default_eot(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::CannotBeRegenerated,
                    )]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::StateAction(action) => {
            lower_object_state_action(subject, *action, duration, acc, ctx)
        }
        v2::ObjectMutation::KeywordAction { kind, amount } => {
            lower_object_keyword_action(subject, *kind, amount, duration, acc, ctx)
        }
        v2::ObjectMutation::CanBlockAdditional(extra) => {
            if *extra == 0 {
                return Err(LoweringError::Unsupported("v2:can-block-additional-zero"));
            }
            let dur = duration_default_eot(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let parts =
                vec![
                    ResolvedPartSpec::BlockingRestriction(BlockingRestriction::AdditionalBlock);
                    usize::from(*extra)
                ];
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(query, ResolvedPartsSpec(parts), dur),
            )));
            Ok(())
        }
        v2::ObjectMutation::Fight(other) => {
            require_instant_duration(duration, "v2:fight-unexpected-duration")?;
            if let BodyTarget::MultiTarget(spec) = &acc.target
                && matches!(
                    subject,
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::ThoseCreatures
                            | v2::AnaphoraRef::Them
                            | v2::AnaphoraRef::ThosePermanents
                    )
                )
            {
                let obj_slots: Vec<BindingId> = spec
                    .slots
                    .iter()
                    .filter(|s| {
                        !matches!(
                            s.kind,
                            SingleTargetKind::Player { .. }
                                | spellwake_engine::program::SingleTargetKind::PlayerFiltered(_)
                        )
                    })
                    .map(|s| s.bind_to)
                    .collect();
                if obj_slots.len() == 2 {
                    acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::fight(
                        ObjectQuery::Bound(obj_slots[0]),
                        ObjectQuery::Bound(obj_slots[1]),
                    ))));
                    return Ok(());
                }
            }
            if !acc.target_set && try_emit_two_target_pair(subject, other, acc, ctx)? {
                if let v2::SubjectRef::TargetObject { filter, .. } = other.as_ref() {
                    match filter.controller {
                        Some(ast::ControllerRelation::PlayerToLeft) => {
                            ctx.bindings.that_player_selector =
                                Some(PlayerSelector::SeatingNeighbor {
                                    base: Box::new(PlayerSelector::Resolving(
                                        ResolvingPlayer::Controller,
                                    )),
                                    left: true,
                                });
                        }
                        Some(ast::ControllerRelation::PlayerToRight) => {
                            ctx.bindings.that_player_selector =
                                Some(PlayerSelector::SeatingNeighbor {
                                    base: Box::new(PlayerSelector::Resolving(
                                        ResolvingPlayer::Controller,
                                    )),
                                    left: false,
                                });
                        }
                        _ => {}
                    }
                }
                acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::fight(
                    ObjectQuery::LinkedTarget { index: 0 },
                    ObjectQuery::LinkedTarget { index: 1 },
                ))));
                return Ok(());
            }
            let first = lower_mutation_subject_query(subject, acc, ctx)?;
            let second = lower_mutation_subject_query(other, acc, ctx)?;
            acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::fight(
                first, second,
            ))));
            Ok(())
        }
        v2::ObjectMutation::RetainTypes(mask) => {
            if mask.is_empty() {
                return Err(LoweringError::Unsupported("v2:retain-types-empty"));
            }
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let types_set = atoms::lower_card_type_set(*mask);
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Type(TypeChangeSpec {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Add(types_set),
                        subtypes: SubtypeOperation::Keep,
                    })]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::MustBlockThisTurn(Some(target_subj))
            if matches!(duration, v2::Duration::UntilEndOfCombat)
                && matches!(
                    target_subj.as_ref(),
                    v2::SubjectRef::Group(flt)
                        if flt.combat == Some(ast::CombatState::Attacking)
                            && flt.predicates.iter().any(|p| matches!(
                                p,
                                v2::FilterPredicate::OfPlayerChoice(_)
                            ))
                ) =>
        {
            let v2::SubjectRef::Group(flt) = target_subj.as_ref() else {
                unreachable!()
            };
            let chooser_ref = flt
                .predicates
                .iter()
                .find_map(|p| match p {
                    v2::FilterPredicate::OfPlayerChoice(p) => Some(*p),
                    _ => None,
                })
                .unwrap_or(v2::PlayerRef::You);
            let chooser = atoms::lower_player_ref(chooser_ref, acc, ctx)?;
            let mut stripped = flt.clone();
            stripped
                .predicates
                .retain(|p| !matches!(p, v2::FilterPredicate::OfPlayerChoice(_)));
            let attacker_filter = filter::lower_object_filter(&stripped, ctx)?;
            let blocker_query = lower_mutation_subject_query(subject, acc, ctx)?;
            let slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser,
                domain: PromptDomain::Objects {
                    query: ObjectQuery::zone(QueryZone::Battlefield, attacker_filter),
                    min: Box::new(EngineValueExpr::literal(1)),
                    max: Box::new(EngineValueExpr::literal(1)),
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
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                blocker_query,
                EngineObjectMutation::Combat(ObjectCombatOp::PutBlockingTarget(Box::new(
                    ObjectQuery::Bound(slot),
                ))),
            ))));
            Ok(())
        }
        v2::ObjectMutation::MustBlockThisTurn(blocker_target) => {
            let dur = duration_default_eot(duration, ctx)?;
            if !acc.target_set
                && matches!(
                    subject,
                    v2::SubjectRef::TargetObject {
                        count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
                        ..
                    }
                )
                && let Some(target_subj) = blocker_target
                && matches!(
                    target_subj.as_ref(),
                    v2::SubjectRef::TargetObject {
                        count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
                        ..
                    }
                )
            {
                let (bt1, tc1) = atoms::lower_subject_to_target(subject, ctx)?;
                let (bt2, tc2) = atoms::lower_subject_to_target(target_subj, ctx)?;
                if let (Some(k1), Some(k2)) = (
                    SingleTargetKind::from_body_target(&bt1),
                    SingleTargetKind::from_body_target(&bt2),
                ) {
                    let (min1, max1) = atoms::lower_target_count_bounds(tc1)?;
                    let (min2, max2) = atoms::lower_target_count_bounds(tc2)?;
                    let blocker_id = ctx.alloc_binding()?;
                    let attacker_id = ctx.alloc_binding()?;
                    acc.register_multi_slot(TargetSlotSpec::new(k1, min1, max1, blocker_id))?;
                    acc.register_multi_slot(TargetSlotSpec::new(k2, min2, max2, attacker_id))?;
                    ctx.has_object_target = true;
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::resolved_parts(
                            ObjectQuery::Bound(blocker_id),
                            ResolvedPartsSpec(vec![ResolvedPartSpec::MustBlockSubject(
                                spellwake_engine::program::MoveSubjectRef::Bound(attacker_id),
                            )]),
                            dur,
                        ),
                    )));
                    return Ok(());
                }
            }
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let part = match blocker_target {
                None => ResolvedPartSpec::BlockingRestriction(
                    BlockingRestriction::MustBlockEachCombatIfAble,
                ),
                Some(target_subj) => match target_subj.as_ref() {
                    v2::SubjectRef::SelfObject => {
                        ResolvedPartSpec::BlockingRestriction(BlockingRestriction::MustBlockSource)
                    }
                    v2::SubjectRef::Each(f)
                        if f.combat
                            == Some(spellwake_oracle_compiler::ast::CombatState::Attacking)
                            && (f.any_types
                                == spellwake_oracle_compiler::ast::CardTypeMask::CREATURE
                                && f.all_types.is_empty()
                                || f.all_types
                                    == spellwake_oracle_compiler::ast::CardTypeMask::CREATURE
                                    && f.any_types.is_empty())
                            && f.forbidden_types.is_empty()
                            && f.subtypes.is_empty()
                            && f.forbidden_subtypes.is_empty()
                            && f.controller.is_none()
                            && f.owner.is_none()
                            && f.tapped.is_none()
                            && f.token.is_none()
                            && f.required_keywords.is_empty()
                            && f.forbidden_keywords.is_empty()
                            && f.stat_bounds.is_empty()
                            && f.flags.is_empty()
                            && f.predicates.is_empty() =>
                    {
                        ResolvedPartSpec::BlockingRestriction(
                            BlockingRestriction::MustBlockAllAttackers,
                        )
                    }
                    other => {
                        let target_q = lower_mutation_subject_query(other, acc, ctx)?;
                        let Some(move_ref) = target_q.to_move_subject() else {
                            return Err(LoweringError::Unsupported(
                                "v2:must-block-complex-subject",
                            ));
                        };
                        ResolvedPartSpec::MustBlockSubject(move_ref)
                    }
                },
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(query, ResolvedPartsSpec(vec![part]), dur),
            )));
            Ok(())
        }
        v2::ObjectMutation::ChangeText(kind) => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            match kind {
                v2::CharacteristicKind::CreatureType => {
                    let from_ord = next_free_creature_type_slot_ordinal(acc);
                    let from_slot = CreatureTypeSlot::new(from_ord);
                    acc.push(Instruction::PromptChoice(Box::new(
                        PromptChoiceSpec::choose_creature_type(from_slot, BTreeSet::new()),
                    )));
                    let to_slot = CreatureTypeSlot::new(from_ord.saturating_add(1));
                    acc.push(Instruction::PromptChoice(Box::new(
                        PromptChoiceSpec::choose_creature_type(to_slot, BTreeSet::new()),
                    )));
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::resolved_parts(
                            query,
                            ResolvedPartsSpec(vec![ResolvedPartSpec::Text(
                                spellwake_engine::characteristics::CreatureTypeTextChangeSpec {
                                    from:
                                        spellwake_engine::characteristics::CreatureTypeWord::Chosen(
                                            from_slot,
                                        ),
                                    to: spellwake_engine::characteristics::CreatureTypeWord::Chosen(
                                        to_slot,
                                    ),
                                },
                            )]),
                            dur,
                        ),
                    )));
                    Ok(())
                }
                v2::CharacteristicKind::Color | v2::CharacteristicKind::ColorWord => {
                    let from_slot = ctx.alloc_binding()?;
                    let to_slot = ctx.alloc_binding()?;
                    let mut p1 = PromptChoiceSpec::choose_value(
                        ResolvingPlayer::Controller,
                        PromptDomain::Color {
                            allowed: spellwake_engine::program::ColorMask::EMPTY,
                        },
                    );
                    p1.bind_to = from_slot;
                    let mut p2 = PromptChoiceSpec::choose_value(
                        ResolvingPlayer::Controller,
                        PromptDomain::Color {
                            allowed: spellwake_engine::program::ColorMask::EMPTY,
                        },
                    );
                    p2.bind_to = to_slot;
                    acc.push(Instruction::PromptChoice(Box::new(p1)));
                    acc.push(Instruction::PromptChoice(Box::new(p2)));
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::resolved_parts(
                            query,
                            ResolvedPartsSpec(vec![ResolvedPartSpec::WordTextChange(
                                spellwake_engine::characteristics::WordTextChangeSpec::Color {
                                    from: from_slot,
                                    to: to_slot,
                                },
                            )]),
                            dur,
                        ),
                    )));
                    Ok(())
                }
                v2::CharacteristicKind::BasicLandType => {
                    let from_slot = ctx.alloc_binding()?;
                    let to_slot = ctx.alloc_binding()?;
                    let mut p1 = PromptChoiceSpec::choose_value(
                        ResolvingPlayer::Controller,
                        PromptDomain::basic_land_type(),
                    );
                    p1.bind_to = from_slot;
                    let mut p2 = PromptChoiceSpec::choose_value(
                        ResolvingPlayer::Controller,
                        PromptDomain::basic_land_type(),
                    );
                    p2.bind_to = to_slot;
                    acc.push(Instruction::PromptChoice(Box::new(p1)));
                    acc.push(Instruction::PromptChoice(Box::new(p2)));
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::resolved_parts(
                            query,
                            ResolvedPartsSpec(vec![ResolvedPartSpec::WordTextChange(
                                spellwake_engine::characteristics::WordTextChangeSpec::BasicLandType {
                                    from: from_slot,
                                    to: to_slot,
                                },
                            )]),
                            dur,
                        ),
                    )));
                    Ok(())
                }
                _ => Err(LoweringError::Unsupported("v2:object-mutation-change-text")),
            }
        }
        v2::ObjectMutation::RetargetTo(dest) => {
            if matches!(
                subject,
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::TheCopy | v2::AnaphoraRef::TheCopies)
            ) {
                let (dest_obj_query, dest_player_sel): (
                    Option<ObjectQuery>,
                    Option<PlayerSelector>,
                ) = match dest.as_ref() {
                    v2::SubjectRef::Player(p_ref) => {
                        (None, Some(atoms::lower_player_ref(*p_ref, acc, ctx)?))
                    }
                    v2::SubjectRef::Compound(parts)
                        if parts.len() == 2 && matches!(&parts[0], v2::SubjectRef::Player(_)) =>
                    {
                        let v2::SubjectRef::Player(p_ref) = &parts[0] else {
                            unreachable!()
                        };
                        let p_sel = if *p_ref == v2::PlayerRef::ChosenPlayer && ctx.in_loop_player {
                            PlayerSelector::Bound(BindingId::LOOP_PLAYER)
                        } else {
                            atoms::lower_player_ref(*p_ref, acc, ctx)?
                        };
                        let o_query = lower_mutation_subject_query(&parts[1], acc, ctx)?;
                        (Some(o_query), Some(p_sel))
                    }
                    _ => (Some(lower_mutation_subject_query(dest, acc, ctx)?), None),
                };
                for ins in acc.instructions.iter_mut().rev().take(4) {
                    if let Instruction::StackOp(spec) = ins
                        && let StackOpKind::Copy {
                            may_choose_new_targets,
                            interactive_retarget,
                            forced_target,
                            forced_target_player,
                            ..
                        } = &mut spec.op
                    {
                        *may_choose_new_targets = false;
                        *interactive_retarget = false;
                        *forced_target = dest_obj_query.map(Box::new);
                        *forced_target_player = dest_player_sel;
                        return Ok(());
                    }
                }
            }
            Err(LoweringError::Unsupported("v2:object-mutation-retarget-to"))
        }
        v2::ObjectMutation::RemoveSubtypes(subtypes) => {
            if subtypes.is_empty() {
                return Err(LoweringError::Unsupported("v2:remove-subtypes-empty"));
            }
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let mut creature_subs: BTreeSet<CreatureTypeId> = BTreeSet::new();
            let mut land_subs: BTreeSet<LandType> = BTreeSet::new();
            let mut artifact_subs: BTreeSet<ArtifactSubtype> = BTreeSet::new();
            let mut enchantment_subs: BTreeSet<EnchantmentSubtype> = BTreeSet::new();
            for raw in subtypes {
                if let Some(lt) = LowerCtx::lookup_land_type(raw) {
                    land_subs.insert(lt);
                } else if let Some(at) = LowerCtx::lookup_artifact_subtype(raw) {
                    artifact_subs.insert(at);
                } else if let Some(et) = LowerCtx::lookup_enchantment_subtype(raw) {
                    enchantment_subs.insert(et);
                } else if let Some(ct) = ctx.lookup_creature_type(raw) {
                    creature_subs.insert(ct);
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:remove-subtypes-unknown-subtype",
                    ));
                }
            }
            let base_change = TypeChangeSpec {
                land_subtypes: if land_subs.is_empty() {
                    SubtypeOperation::Keep
                } else {
                    SubtypeOperation::Remove(land_subs)
                },
                supertypes: TypeOperation::Keep,
                types: TypeOperation::Keep,
                subtypes: if creature_subs.is_empty() {
                    SubtypeOperation::Keep
                } else {
                    SubtypeOperation::Remove(creature_subs)
                },
            };
            let part = if artifact_subs.is_empty() && enchantment_subs.is_empty() {
                ResolvedPartSpec::Type(base_change)
            } else {
                ResolvedPartSpec::TypeWithSubtypes {
                    base: base_change,
                    artifact_subtypes: if artifact_subs.is_empty() {
                        SubtypeOperation::Keep
                    } else {
                        SubtypeOperation::Remove(artifact_subs)
                    },
                    enchantment_subtypes: if enchantment_subs.is_empty() {
                        SubtypeOperation::Keep
                    } else {
                        SubtypeOperation::Remove(enchantment_subs)
                    },
                }
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(vec![part]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::TripleStat { power, toughness } => {
            if !*power && !*toughness {
                return Err(LoweringError::Unsupported("v2:triple-stat-neither"));
            }
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::triple_pt(query, *power, *toughness, dur),
            )));
            Ok(())
        }
        v2::ObjectMutation::PhaseOutUntil(phase_dur) => {
            if !matches!(
                duration,
                v2::Duration::Instant
                    | v2::Duration::Permanent
                    | v2::Duration::UntilSourceLeaves
                    | v2::Duration::ForAsLongAs(_)
                    | v2::Duration::UntilRollAtMostWhileVisitingAttractions { .. }
                    | v2::Duration::UntilAPlayerPlaneswalks
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:phase-out-unexpected-duration",
                ));
            }
            if matches!(phase_dur, v2::Duration::UntilAPlayerPlaneswalks) {
                let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
                return emit_object_mutation_selected(
                    source,
                    selection,
                    EngineObjectMutation::Orientation(OrientationOp::PhaseOutUntilPlaneswalk),
                    acc,
                    ctx,
                );
            }
            if let v2::Duration::UntilRollAtMostWhileVisitingAttractions { player, max_roll } =
                phase_dur
            {
                let roller = atoms::lower_resolving_player(*player, acc, ctx)?;
                let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
                return emit_object_mutation_selected(
                    source,
                    selection,
                    EngineObjectMutation::Orientation(
                        OrientationOp::PhaseOutUntilAttractionRollAtMost {
                            player: roller,
                            max_roll: *max_roll,
                        },
                    ),
                    acc,
                    ctx,
                );
            }
            let until_source_leaves = matches!(phase_dur, v2::Duration::UntilSourceLeaves)
                || matches!(
                    phase_dur,
                    v2::Duration::ForAsLongAs(cond)
                        if matches!(
                            cond.as_ref(),
                            v2::ConditionExpr::InZone { subject, zone }
                                if matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                                    && zone.zone == v2::ZoneKind::Battlefield
                        )
                );
            if !until_source_leaves {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:object-mutation-phase-out-until",
                ));
            }
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Orientation(OrientationOp::PhaseOutUntilSourceLeaves {
                    tap_on_phase_in: false,
                }),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::LoseQuotedAbility(face) => {
            let is_enchant_only = face.is_ok()
                && face.keywords.len() == 1
                && face.keywords[0].kind == v2::KeywordKind::Enchant
                && face.abilities.is_empty()
                && face.spell_effects.is_empty()
                && face.statics.is_empty()
                && face.replacements.is_empty();
            if is_enchant_only {
                // Enchant restriction replacement (e.g. Animate Dead / Dance of the Dead) is
                // applied atomically by the immediately following GrantAbility(Enchant ...) via
                // AbilityChange.granted_attachment, which replaces the Aura's attachment_kind in Layer 6.
                return Ok(());
            }
            let is_damage_prevention_only = face.is_ok()
                && face.keywords.is_empty()
                && face.abilities.is_empty()
                && face.spell_effects.is_empty()
                && face.replacements.is_empty()
                && !face.statics.is_empty()
                && face.statics.iter().all(|s| {
                    matches!(
                        s,
                        v2::StaticAbility::PreventDamageStatic {
                            source: None,
                            target: Some(v2::SubjectRef::SelfObject),
                            ..
                        }
                    )
                });
            if !is_damage_prevention_only {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:object-mutation-lose-quoted-ability",
                ));
            }
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(AbilityChange::remove(
                        AbilityRemoval::DamagePrevention,
                    ))]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::LoseAllBandsWithOther => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(AbilityChange::remove(
                        AbilityRemoval::BandsWithOther,
                    ))]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::ModifyBasePTFromModalChoice => Err(LoweringError::Unsupported(
            "v2:stage4c:object-mutation-modify-base-pt-from-modal-choice",
        )),
        v2::ObjectMutation::PutSticker {
            kind,
            free,
            max_ticket_cost,
        } => {
            require_instant_duration(duration, "v2:put-sticker-unexpected-duration")?;
            let (source, raw_selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            let max_cost = max_ticket_cost
                .as_ref()
                .map(|expr| value::lower_value_expr(expr, ctx))
                .transpose()?
                .map(Box::new);
            let selection = if matches!(subject, v2::SubjectRef::Group(_))
                && raw_selection == ZoneSelection::All
            {
                ZoneSelection::Prompt {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    min: Box::new(EngineValueExpr::literal(1)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    category: ChoiceCategory::Generic,
                    hidden: false,
                }
            } else {
                raw_selection
            };
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::PutSticker {
                    kind: lower_sticker_kind(*kind),
                    optional: false,
                    free: *free,
                    max_ticket_cost: max_cost,
                }),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::DistributeStickers {
            kind,
            max_count,
            up_to,
        } => {
            // CR 701.51: Distribute `max_count` (or up to `max_count`) stickers among eligible
            // permanents by prompting for 1 recipient per sticker so multiple stickers may be
            // placed on the same permanent or split across distinct permanents.
            let (source, _) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            let count = (*max_count).max(1);
            for _ in 0..count {
                let selection = ZoneSelection::Prompt {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    min: Box::new(EngineValueExpr::literal(if *up_to { 0 } else { 1 })),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    category: ChoiceCategory::Generic,
                    hidden: false,
                };
                emit_object_mutation_selected(
                    source.clone(),
                    selection,
                    EngineObjectMutation::StateMarker(ObjectStateMarkerOp::PutSticker {
                        kind: lower_sticker_kind(*kind),
                        optional: false,
                        free: false,
                        max_ticket_cost: None,
                    }),
                    acc,
                    ctx,
                )?;
            }
            Ok(())
        }
        v2::ObjectMutation::MoveCounterOfEachMissingKind { from, not_on: _ } => {
            require_instant_duration(duration, "v2:move-counters-unexpected-duration")?;
            let from_q = lower_mutation_subject_query(from, acc, ctx)?;
            let to_q = lower_mutation_subject_query(subject, acc, ctx)?;
            emit_object_mutation(
                to_q,
                EngineObjectMutation::Counters(CounterOp::EachKind(
                    EachCounterKindOp::FromObjects {
                        from: Box::new(from_q),
                        missing_only: true,
                        move_from_source: true,
                    },
                )),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::MoveAnyNumberCounters { from, to, .. } => {
            require_instant_duration(duration, "v2:move-counters-unexpected-duration")?;
            let from_q = lower_mutation_subject_query(from, acc, ctx)?;
            let to_q = lower_mutation_subject_query(to, acc, ctx)?;
            emit_object_mutation(
                from_q,
                EngineObjectMutation::Counters(CounterOp::Move {
                    to: to_q,
                    kind: None,
                    amount: None,
                }),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::RemoveChosenCounter => {
            require_instant_duration(duration, "v2:remove-counters-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Counters(CounterOp::Remove {
                    kind: None,
                    amount: EngineValueExpr::literal(1),
                }),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::AddChosenCounter => {
            require_instant_duration(duration, "v2:put-counters-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Counters(CounterOp::EachKind(
                    EachCounterKindOp::AddOneChosenPresent,
                )),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::BecomeFoodArtifactWithAbility(face) => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let (granted, activated_restricted) = ctx
                .with_granted_ability_ctx(true, |inner_ctx| {
                    card::lower_granted_face_with_restrictions(face, inner_ctx)
                })?;
            if !granted.static_conditions.is_empty()
                || !granted.statics.is_empty()
                || !granted.keywords.is_empty()
            {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:object-mutation-become-food-artifact-with-ability",
                ));
            }
            let mut parts = vec![ResolvedPartSpec::TypeWithSubtypes {
                base: TypeChangeSpec {
                    land_subtypes: SubtypeOperation::Set(BTreeSet::new()),
                    supertypes: TypeOperation::Keep,
                    types: TypeOperation::Set(BTreeSet::from([CardType::Artifact])),
                    subtypes: SubtypeOperation::Set(
                        spellwake_engine::characteristics::InstructionSubtypeOperand::Literal(
                            BTreeSet::new(),
                        ),
                    ),
                },
                artifact_subtypes: SubtypeOperation::Set(BTreeSet::from([ArtifactSubtype::Food])),
                enchantment_subtypes: SubtypeOperation::Set(BTreeSet::new()),
            }];
            for mut act in granted.activated {
                act.id = ActivatedAbilityId(0);
                parts.push(ResolvedPartSpec::GrantActivated(Box::new(act)));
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
            for trig in granted.triggered {
                parts.push(ResolvedPartSpec::GrantTrigger(Box::new(trig)));
            }
            for mana in granted.mana {
                parts.push(ResolvedPartSpec::GrantMana(Box::new(mana.output)));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(parts),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::SetBasePTFromStickers { power, toughness } => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let pow_expr = value::lower_value_expr(power, ctx)?;
            let resolved_tgh = match (power.as_ref(), toughness.as_ref()) {
                (
                    v2::ValueExpr::StickerStatTotal {
                        filter: pow_filter, ..
                    },
                    v2::ValueExpr::StickerStatTotal {
                        filter: tgh_filter,
                        stat,
                    },
                ) if tgh_filter.predicates == [v2::FilterPredicate::AmongPriorCards]
                    && tgh_filter.all_types.is_empty()
                    && tgh_filter.any_types.is_empty()
                    && tgh_filter.subtypes.is_empty()
                    && tgh_filter.controller.is_none() =>
                {
                    v2::ValueExpr::StickerStatTotal {
                        filter: pow_filter.clone(),
                        stat: *stat,
                    }
                }
                _ => (**toughness).clone(),
            };
            let tgh_expr = value::lower_value_expr(&resolved_tgh, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(vec![ResolvedPartSpec::SetPTExpr {
                        power: Box::new(pow_expr),
                        toughness: Box::new(tgh_expr),
                    }]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::StopBlockingAndBlockOther {
            old: Some(old_attackers),
            new_target,
        } if matches!(
            duration,
            v2::Duration::Instant | v2::Duration::UntilEndOfCombat
        ) && matches!(
            new_target.as_ref(),
            v2::SubjectRef::Anaphora(_) | v2::SubjectRef::Each(_)
        ) =>
        {
            let blk_query = atoms::lower_subject_to_query(subject, acc, ctx)?;
            let atk_query = atoms::lower_subject_to_query(old_attackers, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                blk_query,
                EngineObjectMutation::Combat(
                    spellwake_engine::toolbox::ObjectCombatOp::SwapBlockersBetweenAttackers {
                        attackers: Box::new(atk_query),
                    },
                ),
            ))));
            Ok(())
        }
        v2::ObjectMutation::StopBlockingAndBlockOther { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:object-mutation-stop-blocking-and-block-other",
        )),
        v2::ObjectMutation::BlockCreaturesOtherWasBlocking { .. }
            if matches!(
                duration,
                v2::Duration::Instant | v2::Duration::UntilEndOfCombat
            ) =>
        {
            let query = atoms::lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                query,
                EngineObjectMutation::Combat(
                    spellwake_engine::toolbox::ObjectCombatOp::ExchangeBlockerAssignments,
                ),
            ))));
            Ok(())
        }
        v2::ObjectMutation::BlockCreaturesOtherWasBlocking { .. } => {
            Err(LoweringError::Unsupported(
                "v2:stage4c:object-mutation-block-creatures-other-was-blocking",
            ))
        }
        v2::ObjectMutation::AttackingTarget(defender_subj)
            if matches!(
                duration,
                v2::Duration::Instant | v2::Duration::UntilEndOfCombat
            ) =>
        {
            let (defender_player, defender_object) = if let Some(slot) =
                ctx.last_chosen_defender_binding
                && matches!(
                    defender_subj.as_ref(),
                    v2::SubjectRef::Compound(_)
                        | v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
                        | v2::SubjectRef::Anaphora(_)
                ) {
                (
                    Some(PlayerSelector::Bound(slot)),
                    Some(Box::new(ObjectQuery::Bound(slot))),
                )
            } else {
                match defender_subj.as_ref() {
                    v2::SubjectRef::Player(p) => {
                        (Some(atoms::lower_player_ref(*p, acc, ctx)?), None)
                    }
                    v2::SubjectRef::TargetPlayer { .. } => {
                        let (bt, tc) = atoms::lower_subject_to_target(defender_subj, ctx)?;
                        acc.register_target(bt, tc)?;
                        ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                        (
                            Some(PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer)),
                            None,
                        )
                    }
                    _ => (
                        None,
                        Some(Box::new(lower_mutation_subject_query(
                            defender_subj,
                            acc,
                            ctx,
                        )?)),
                    ),
                }
            };
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::with_selection(
                    source,
                    selection,
                    EngineObjectMutation::Combat(
                        spellwake_engine::toolbox::ObjectCombatOp::PutAttackingTarget {
                            defender_player,
                            defender_object,
                        },
                    ),
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::AttackingTarget(defender_subj)
        | v2::ObjectMutation::MustAttackTarget(defender_subj) => {
            if let v2::Duration::DuringNextTurnOf(p)
            | v2::Duration::UntilNextTurnOf(p)
            | v2::Duration::UntilEndOfPlayersNextTurn(p)
            | v2::Duration::UntilPlayersNextEndStep(p) = duration
            {
                match p {
                    v2::PlayerRef::TargetPlayer => {
                        acc.register_target(
                            BodyTarget::Player {
                                opponents_only: false,
                            },
                            v2::TargetCount::Exact(1),
                        )?;
                        ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                    }
                    v2::PlayerRef::TargetOpponent => {
                        acc.register_target(
                            BodyTarget::Player {
                                opponents_only: true,
                            },
                            v2::TargetCount::Exact(1),
                        )?;
                        ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                    }
                    _ => {}
                }
            }
            let resolved_dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let (defender_player, defender_object) = match defender_subj.as_ref() {
                v2::SubjectRef::Player(p) => (Some(atoms::lower_player_ref(*p, acc, ctx)?), None),
                v2::SubjectRef::TargetPlayer { .. } => {
                    let (bt, tc) = atoms::lower_subject_to_target(defender_subj, ctx)?;
                    acc.register_target(bt, tc)?;
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                    (
                        Some(PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer)),
                        None,
                    )
                }
                _ => (
                    None,
                    Some(Box::new(lower_mutation_subject_query(
                        defender_subj,
                        acc,
                        ctx,
                    )?)),
                ),
            };
            let (source, selection, attacker_controller) = if let v2::SubjectRef::Group(f)
            | v2::SubjectRef::All(f)
            | v2::SubjectRef::Each(f) = subject
                && let Some(ctrl_rel) = f.controller
                && f.subtypes.is_empty()
                && f.predicates.is_empty()
                && f.stat_bounds.is_empty()
                && f.flags.0 == 0
                && f.required_keywords.is_empty()
                && f.forbidden_keywords.is_empty()
            {
                let ctrl_ref = match ctrl_rel {
                    ast::ControllerRelation::You => Some(v2::PlayerRef::You),
                    ast::ControllerRelation::ThatPlayer => Some(v2::PlayerRef::ThatPlayer),
                    ast::ControllerRelation::TargetPlayer => Some(v2::PlayerRef::TargetPlayer),
                    ast::ControllerRelation::TargetOpponent => Some(v2::PlayerRef::TargetOpponent),
                    ast::ControllerRelation::Opponent => Some(v2::PlayerRef::EachOpponent),
                    _ => None,
                };
                if let Some(p_ref) = ctrl_ref {
                    let ps = atoms::lower_player_ref(p_ref, acc, ctx)?;
                    (ObjectQuery::Source, ZoneSelection::All, Some(ps))
                } else {
                    let (src, sel) = lower_mutation_source_and_selection(subject, acc, ctx)?;
                    (src, sel, None)
                }
            } else {
                let (src, sel) = lower_mutation_source_and_selection(subject, acc, ctx)?;
                (src, sel, None)
            };
            acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::with_selection(
                    source,
                    selection,
                    EngineObjectMutation::Combat(
                        spellwake_engine::toolbox::ObjectCombatOp::MustAttackTarget {
                            defender_player,
                            defender_object,
                            attacker_controller,
                            duration: resolved_dur,
                        },
                    ),
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::BecomeTypeOfSecondChosen => Err(LoweringError::Unsupported(
            "v2:stage4c:object-mutation-become-type-of-second-chosen",
        )),
        v2::ObjectMutation::GainAbilityFromChosenAndLose { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:object-mutation-gain-ability-from-chosen-and-lose",
        )),
        v2::ObjectMutation::EnterAsNonAuraEnchantment => {
            let query = if matches!(subject, v2::SubjectRef::SelfObject)
                && let Some(slot) = ctx.last_moved_binding
            {
                ObjectQuery::Bound(slot)
            } else {
                atoms::lower_subject_to_query(subject, acc, ctx)?
            };
            let resolved_dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let part = ResolvedPartSpec::TypeWithSubtypes {
                base: TypeChangeSpec {
                    land_subtypes: SubtypeOperation::Keep,
                    supertypes: TypeOperation::Keep,
                    types: TypeOperation::Add(BTreeSet::from([CardType::Enchantment])),
                    subtypes: SubtypeOperation::Keep,
                },
                artifact_subtypes: SubtypeOperation::Keep,
                enchantment_subtypes: SubtypeOperation::Remove(BTreeSet::from([
                    EnchantmentSubtype::Aura,
                ])),
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(vec![part]),
                    resolved_dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::EnterWithNotedCounters => {
            require_instant_duration(duration, "v2:enter-with-noted-counters-duration")?;
            if let Some(Instruction::ZoneOp(spec)) = acc.instructions.last_mut()
                && matches!(
                    spec.destination,
                    spellwake_engine::toolbox::ZoneDest::Battlefield { .. }
                )
            {
                spec.enter_with_noted_counters = true;
                return Ok(());
            }
            Err(LoweringError::Unsupported(
                "v2:stage4c:object-mutation-enter-with-noted-counters",
            ))
        }
        v2::ObjectMutation::ToggleTapUntapAll(flt) => {
            require_instant_duration(duration, "v2:toggle-tap-untap-unexpected-duration")?;
            effect::register_filter_player_targets(flt, acc, ctx)?;
            let mut tapped_v2 = flt.clone();
            tapped_v2.tapped = Some(true);
            let mut untapped_v2 = flt.clone();
            untapped_v2.tapped = Some(false);
            let tapped_ef = filter::lower_object_filter(&tapped_v2, ctx)?;
            let untapped_ef = filter::lower_object_filter(&untapped_v2, ctx)?;
            let tapped_slot = ctx.alloc_binding()?;
            let untapped_slot = ctx.alloc_binding()?;

            // Snapshot both sets before mutating either so the toggle is simultaneous.
            let mut snap_tapped = ZoneOpSpec::move_all(
                ObjectQuery::zone(QueryZone::Battlefield, tapped_ef),
                EngineZoneDest::None,
            );
            snap_tapped.bind_moved = Some(tapped_slot);
            acc.push(Instruction::ZoneOp(Box::new(snap_tapped)));

            let mut snap_untapped = ZoneOpSpec::move_all(
                ObjectQuery::zone(QueryZone::Battlefield, untapped_ef),
                EngineZoneDest::None,
            );
            snap_untapped.bind_moved = Some(untapped_slot);
            acc.push(Instruction::ZoneOp(Box::new(snap_untapped)));

            emit_object_mutation(
                ObjectQuery::Bound(tapped_slot),
                EngineObjectMutation::TapState(TapStateOp::Set(false)),
                acc,
                ctx,
            )?;
            emit_object_mutation(
                ObjectQuery::Bound(untapped_slot),
                EngineObjectMutation::TapState(TapStateOp::Set(true)),
                acc,
                ctx,
            )
        }
        v2::ObjectMutation::GainIndicatedAbilityFromDieTable => Err(LoweringError::Unsupported(
            "v2:stage4c:object-mutation-gain-indicated-ability-from-die-table",
        )),
        v2::ObjectMutation::BecomeCopyOfOriginalSpellOnStack => Err(LoweringError::Unsupported(
            "v2:stage4c:object-mutation-become-copy-of-original-spell-on-stack",
        )),
        v2::ObjectMutation::GainThatAbility => {
            if let Some(slot) = ctx.bindings.last_chosen_keyword_text_binding {
                ctx.require_tabletop_honor_system()?;
                let query = lower_mutation_subject_query(subject, acc, ctx)?;
                acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    query,
                    EngineObjectMutation::StateMarker(
                        spellwake_engine::toolbox::ObjectStateMarkerOp::GrantKeywordFromTextBinding(
                            slot,
                        ),
                    ),
                ))));
                Ok(())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:stage4c:object-mutation-gain-that-ability",
                ))
            }
        }
        v2::ObjectMutation::Connive(amount) => {
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            effect::register_value_expr_player_targets(amount, acc, ctx)?;
            let count = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                query,
                EngineObjectMutation::Connive { count: Some(count) },
            ))));
            Ok(())
        }
        v2::ObjectMutation::AssembleContraptions { count } => {
            require_instant_duration(duration, "v2:assemble-contraptions-duration")?;
            let assembler_query = lower_mutation_subject_query(subject, acc, ctx)?;
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let amount = value::lower_value_expr(count, ctx)?;
            acc.push(Instruction::SideDeckOp(Box::new(SideDeckOpSpec {
                owner: None,
                kind: SideDeckKind::Contraption,
                op: SideDeckOpKind::AssembleContraption {
                    count: Box::new(amount),
                    assembler: Some(Box::new(assembler_query)),
                    sprocket: None,
                },
                bind_succeeded: None,
            })));
            Ok(())
        }
        v2::ObjectMutation::ReassembleContraption { assembler } => {
            require_instant_duration(duration, "v2:reassemble-contraption-duration")?;
            let target_query = lower_mutation_subject_query(subject, acc, ctx)?;
            let assembler_query = match assembler {
                Some(subj) => Some(Box::new(lower_mutation_subject_query(subj, acc, ctx)?)),
                None => None,
            };
            acc.push(Instruction::SideDeckOp(Box::new(SideDeckOpSpec {
                owner: Some(PlayerSelector::Resolving(
                    spellwake_engine::program::ResolvingPlayer::Controller,
                )),
                kind: SideDeckKind::Contraption,
                op: SideDeckOpKind::ReassembleContraption {
                    target: Box::new(target_query),
                    assembler: assembler_query,
                    sprocket: None,
                },
                bind_succeeded: None,
            })));
            Ok(())
        }
        v2::ObjectMutation::SetArtist { artist } => {
            let until_end_of_turn = matches!(duration, v2::Duration::UntilEndOfTurn);
            let target_query = lower_mutation_subject_query(subject, acc, ctx)?;
            let (artist_binding, fixed_artist) = match artist {
                v2::ArtistSpec::OfYourChoice => {
                    let bind_to = ctx.alloc_binding()?;
                    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: PlayerSelector::Resolving(
                            spellwake_engine::program::ResolvingPlayer::Controller,
                        ),
                        domain: PromptDomain::Artist,
                        category: ChoiceCategory::Generic,
                        bind_to,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    })));
                    (Some(bind_to), None)
                }
                v2::ArtistSpec::Chosen => (None, None),
                v2::ArtistSpec::Named(name) => (None, Some(name.clone())),
            };
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                target_query,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::SetArtist {
                    artist_binding,
                    fixed_artist,
                    until_end_of_turn,
                }),
            ))));
            Ok(())
        }
        v2::ObjectMutation::BecomeCopyOfNamedCard { card_name } => {
            let target_query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                target_query,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::BecomeCopyOfNamedCard {
                    card_name: card_name.clone(),
                }),
            ))));
            Ok(())
        }
        v2::ObjectMutation::BecomeCommander(player) => {
            let target_query = lower_mutation_subject_query(subject, acc, ctx)?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                target_query,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::BecomeCommander {
                    player: Box::new(ps),
                }),
            ))));
            Ok(())
        }
        v2::ObjectMutation::JumpInALog => {
            let target_query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                target_query,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::JumpInALog),
            ))));
            Ok(())
        }
        v2::ObjectMutation::AlsoAttackSameTargetAs(reference) => {
            let target_query = lower_mutation_subject_query(subject, acc, ctx)?;
            let ref_query = lower_mutation_subject_query(reference, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                target_query,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::AlsoAttackSameTargetAs {
                    reference: Box::new(ref_query),
                }),
            ))));
            Ok(())
        }
        v2::ObjectMutation::BecomeChosenCardName => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let name_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::card_name(false),
                category: ChoiceCategory::Generic,
                bind_to: name_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(vec![ResolvedPartSpec::BoundCardName(name_slot)]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectMutation::BecomeChosenCard => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let until_end_of_turn = matches!(dur, ResolvedDuration::UntilEndOfTurn);
            let target_query = lower_mutation_subject_query(subject, acc, ctx)?;
            let existing_name_slot = acc.instructions.iter().rev().find_map(|inst| match inst {
                Instruction::PromptChoice(p)
                    if matches!(
                        p.domain,
                        PromptDomain::CardName { .. } | PromptDomain::Text { .. }
                    ) =>
                {
                    Some(p.bind_to)
                }
                _ => None,
            });
            let name_slot = if let Some(slot) = existing_name_slot {
                slot
            } else {
                ctx.require_tabletop_honor_system()?;
                let slot = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    domain: PromptDomain::card_name(false),
                    category: ChoiceCategory::TabletopHonorSystem,
                    bind_to: slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })));
                slot
            };
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                target_query,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::BecomeChosenCard {
                    name_binding: name_slot,
                    until_end_of_turn,
                }),
            ))));
            Ok(())
        }
        v2::ObjectMutation::BecomeColorsOfChoice => {
            lower_become_colors_of_choice(subject, duration, 0, false, acc, ctx)
        }
        v2::ObjectMutation::BecomeColorOrColorsOfChoice {
            keep_existing_colors,
        } => lower_become_colors_of_choice(subject, duration, 1, *keep_existing_colors, acc, ctx),
        v2::ObjectMutation::BecomeExpansionSymbolOfChoice => {
            ctx.require_tabletop_honor_system()?;
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let until_end_of_turn = matches!(dur, ResolvedDuration::UntilEndOfTurn);
            let target_query = lower_mutation_subject_query(subject, acc, ctx)?;
            let sym_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::Text {
                    prompt: "Choose an expansion symbol".to_owned(),
                },
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: sym_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                target_query,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::SetExpansionSymbol {
                    symbol_binding: sym_slot,
                    until_end_of_turn,
                }),
            ))));
            Ok(())
        }
        v2::ObjectMutation::BecomeModalDoubleFacedCard => {
            if ctx.bindings.combined_mdfc_slot.is_some() {
                // Already combined into a real MDFC by the preceding `PutBackToBackInSameSleeve`.
                Ok(())
            } else {
                Err(LoweringError::Unsupported("v2:object-mutation:contraption"))
            }
        }
    }
}

/// Preserve every printed-name qualifier on one selected face. Object predicates that
/// have no meaning in the public name vocabulary must never broaden the choice.
fn lower_name_filter(
    filter: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<PromptDomain> {
    use spellwake_engine::toolbox::choice::CardNameFilter;
    let mut rest = filter.clone();
    let terms = |mask: ast::CardTypeMask| -> Vec<&'static str> {
        [
            (ast::CardTypeMask::CREATURE, "Creature"),
            (ast::CardTypeMask::INSTANT, "Instant"),
            (ast::CardTypeMask::SORCERY, "Sorcery"),
            (ast::CardTypeMask::ARTIFACT, "Artifact"),
            (ast::CardTypeMask::LAND, "Land"),
            (ast::CardTypeMask::ENCHANTMENT, "Enchantment"),
            (ast::CardTypeMask::PLANESWALKER, "Planeswalker"),
            (ast::CardTypeMask::KINDRED, "Kindred"),
            (ast::CardTypeMask::BATTLE, "Battle"),
        ]
        .into_iter()
        .filter_map(|(flag, label)| (mask.0 & flag.0 != 0).then_some(label))
        .collect()
    };
    let mut required = terms(std::mem::take(&mut rest.all_types));
    let alternatives = terms(std::mem::take(&mut rest.any_types));
    let mut excluded = terms(std::mem::take(&mut rest.forbidden_types));
    for (output, mask) in [
        (&mut required, &mut rest.required_supertypes),
        (&mut excluded, &mut rest.forbidden_supertypes),
    ] {
        if mask.0 & ast::SupertypeMask::HISTORIC.0 != 0 {
            return Err(LoweringError::Unsupported("v2:card-name:historic"));
        }
        output.splice(
            0..0,
            atoms::lower_supertype_set(std::mem::take(mask))
                .into_iter()
                .map(Supertype::wire_label),
        );
    }
    rest.any_card = false;
    let same_cost_as_host = rest
        .predicates
        .contains(&v2::FilterPredicate::IdenticalManaCostToAttached);
    rest.predicates
        .retain(|predicate| !matches!(predicate, v2::FilterPredicate::IdenticalManaCostToAttached));
    let mana_value = match rest.predicates.as_slice() {
        [
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::ManaValue,
                reference,
                negated: false,
            },
        ] => {
            let value = value::lower_value_expr(
                &v2::ValueExpr::ObjectStat {
                    subject: reference.clone(),
                    stat: ast::StatKind::ManaValue,
                },
                ctx,
            )?;
            rest.predicates.clear();
            Some(value)
        }
        _ => None,
    };
    if !rest.is_empty() || rest.is_triggered_ability || rest.is_source {
        return Err(LoweringError::Unsupported("v2:card-name:filter"));
    }
    Ok(PromptDomain::filtered_card_name(CardNameFilter {
        same_cost_as_host,
        required,
        alternatives,
        excluded,
        mana_value,
    }))
}

/// Lower `Effect::MutatePlayer` into one or more toolbox instructions on `acc`.
pub(crate) fn lower_player_mutation(
    player: v2::PlayerRef,
    mutation: &v2::PlayerMutation,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if player == v2::PlayerRef::AnyOpponent {
        effect::emit_choose_any_opponent(acc, ctx)?;
        return lower_player_mutation(v2::PlayerRef::ChosenPlayer, mutation, duration, acc, ctx);
    }
    if !ctx.in_loop_player
        && let Some(group_selector) = match player {
            v2::PlayerRef::EachPlayer => Some(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
            v2::PlayerRef::EachOpponent => {
                Some(PlayerSelector::Group(AffectedPlayers::EachOpponent))
            }
            v2::PlayerRef::EachOtherPlayer => {
                Some(PlayerSelector::Group(AffectedPlayers::EachOtherPlayer))
            }
            v2::PlayerRef::EachDefendingPlayer => Some(PlayerSelector::EachDefendingPlayer),
            _ => None,
        }
    {
        let saved_acc = acc.clone();
        let prev_last_player_target = ctx.last_player_target;
        let prev_last_moved = ctx.last_moved_binding;
        let prev_last_unchosen = ctx.last_unchosen_binding;
        let prev_last_succeeded = ctx.last_succeeded_binding;
        match lower_player_mutation_inner(player, mutation, duration, acc, ctx) {
            Ok(()) => return Ok(()),
            Err(LoweringError::Unsupported(
                "v2:player:world-group-as-single" | "v2:player:group-as-single",
            )) => {
                *acc = saved_acc;
                ctx.last_player_target = prev_last_player_target;
                ctx.last_moved_binding = prev_last_moved;
                ctx.last_unchosen_binding = prev_last_unchosen;
                ctx.last_succeeded_binding = prev_last_succeeded;
                let mut sub_acc = BodyAcc::new();
                ctx.in_loop_player = true;
                let res = lower_player_mutation_inner(
                    v2::PlayerRef::ThatPlayer,
                    mutation,
                    duration,
                    &mut sub_acc,
                    ctx,
                );
                ctx.in_loop_player = false;
                ctx.last_player_target = prev_last_player_target;
                ctx.last_moved_binding = prev_last_moved;
                ctx.last_unchosen_binding = prev_last_unchosen;
                ctx.last_succeeded_binding = prev_last_succeeded;
                res?;
                if sub_acc.target_set || sub_acc.target != BodyTarget::None {
                    return Err(LoweringError::Unsupported("v2:player:group-as-single"));
                }
                let sub_body = sub_acc.into_body()?;
                acc.push(Instruction::ForEachPlayerQuery {
                    selector: Box::new(group_selector),
                    bind_player: BindingId::LOOP_PLAYER,
                    body: Box::new(sub_body),
                });
                return Ok(());
            }
            Err(err) => return Err(err),
        }
    }
    lower_player_mutation_inner(player, mutation, duration, acc, ctx)
}

fn lower_player_ref_or_choose_opponent(
    player: v2::PlayerRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<PlayerSelector> {
    if player == v2::PlayerRef::AnyOpponent {
        let player_slot = ctx.alloc_binding()?;
        acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
            chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
            domain: PromptDomain::Players {
                selector: PlayerSelector::Group(AffectedPlayers::EachOpponent),
                min: 1,
                max: 1,
                random: false,
                append_to: None,
            },
            category: ChoiceCategory::Generic,
            bind_to: player_slot,
            bind_unchosen: None,
            tag_partition: None,
            auto_resolve_trivial: true,
            option_branches: Vec::new(),
        })));
        ctx.last_player_target = Some(ResolvingPlayer::ChosenPlayer);
        return Ok(PlayerSelector::Bound(player_slot));
    }
    atoms::lower_player_ref(player, acc, ctx)
}

fn lower_player_mutation_inner(
    player: v2::PlayerRef,
    mutation: &v2::PlayerMutation,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match mutation {
        v2::PlayerMutation::AddMana(spec) => {
            require_instant_duration(duration, "v2:add-mana-unexpected-duration")?;
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            if let Some(count_expr) = extract_any_combination_mana_count(spec, ctx)? {
                let single_choice =
                    Instruction::MutatePlayer(Box::new(MutatePlayerSpec::add_mana(
                        rp,
                        spellwake_engine::program::EffectManaYield::Choice {
                            colors: all_five_mana_colors_set(),
                            amount: EngineValueExpr::literal(1),
                        },
                    )));
                if let EngineValueExpr::Literal(ref n) = count_expr
                    && let Some(k) = n.to_usize()
                    && (1..=10).contains(&k)
                {
                    for _ in 0..k {
                        acc.push(single_choice.clone());
                    }
                    return Ok(());
                }
                acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec::counted(
                    count_expr,
                    ExecutableBody::new(BodyTarget::None, vec![single_choice]),
                ))));
                return Ok(());
            }
            if let v2::ManaSpec::ColorFromDomain {
                domain: v2::ManaColorDomain::OnPlayerClothing { .. },
                amount,
            } = spec
            {
                ctx.require_tabletop_honor_system()?;
                let amt_expr = value::lower_value_expr(amount, ctx)?;
                let mut labels = Vec::with_capacity(6);
                let mut option_branches = Vec::with_capacity(6);
                for (label, mt) in [
                    ("White", spellwake_engine::mana::ManaType::White),
                    ("Blue", spellwake_engine::mana::ManaType::Blue),
                    ("Black", spellwake_engine::mana::ManaType::Black),
                    ("Red", spellwake_engine::mana::ManaType::Red),
                    ("Green", spellwake_engine::mana::ManaType::Green),
                ] {
                    labels.push(label.to_string());
                    let mut bundle = std::collections::BTreeMap::new();
                    bundle.insert(mt, RulesInteger::from(1));
                    let yield_kind = if amt_expr == EngineValueExpr::literal(1) {
                        spellwake_engine::program::EffectManaYield::Fixed(bundle)
                    } else {
                        spellwake_engine::program::EffectManaYield::Counted {
                            kind: mt,
                            amount: amt_expr.clone(),
                        }
                    };
                    option_branches.push(ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutatePlayer(Box::new(
                            MutatePlayerSpec::add_mana(rp, yield_kind),
                        ))],
                    ));
                }
                labels.push("None".to_string());
                option_branches.push(ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::Jump { destination: 1 }],
                ));
                let bind_to = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(rp),
                    domain: PromptDomain::Options {
                        labels,
                        min: 1,
                        max: 1,
                        allow_repeat: false,
                        secret: false,
                        exclude_used_on_source: false,
                        dynamic_count: None,
                    },
                    category: ChoiceCategory::TabletopHonorSystem,
                    bind_to,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches,
                })));
                return Ok(());
            }
            let yield_kind = atoms::lower_mana_spec(spec, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::add_mana(rp, yield_kind),
            )));
            Ok(())
        }
        v2::PlayerMutation::ManaRule(rule) => {
            if let v2::ManaRuleKind::KeepColorAcrossSteps(mask) = rule {
                let players = match player {
                    v2::PlayerRef::You => PlayerRelation::Controller,
                    v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent => {
                        PlayerRelation::Opponent
                    }
                    v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => {
                        PlayerRelation::AnyParticipant
                    }
                    _ => return Err(LoweringError::Unsupported("v2:player-mutation-mana-rule")),
                };
                let dur = duration_default_eot(duration, ctx)?;
                let id = ctx.alloc_static_id();
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(StaticContinuousAbility::Modifier {
                            id,
                            rule: StaticModifierRule::RetainMana {
                                colors: atoms::lower_color_mask(*mask),
                                include_colorless: mask.is_empty(),
                                players,
                            },
                        }),
                        dur,
                    ),
                )));
                return Ok(());
            }
            let restriction = match rule {
                v2::ManaRuleKind::SpendOnlyColorOnX(_) => None,
                other => match cost::try_lower_mana_spend_rule(other, ctx) {
                    Some(ManaOutputRestriction::Fixed(r)) => Some(r),
                    Some(ManaOutputRestriction::ChosenCreatureType(scope)) => Some(match scope {
                        spellwake_engine::mana::ChosenTypeManaScope::CreatureSpell => {
                            ManaRestriction::CreatureSpellOfType(None)
                        }
                        spellwake_engine::mana::ChosenTypeManaScope::CreatureSpellUncounterable => {
                            ManaRestriction::CreatureSpellOfTypeUncounterable(None)
                        }
                        spellwake_engine::mana::ChosenTypeManaScope::CreatureSpellOrAbility => {
                            ManaRestriction::CreatureSpellOrAbilityOfType(None)
                        }
                    }),
                    _ => None,
                },
            };
            if let Some(restriction) = restriction
                && try_apply_mana_restriction_to_instructions(&mut acc.instructions, &restriction)
            {
                return Ok(());
            }
            Err(LoweringError::Unsupported("v2:player-mutation-mana-rule"))
        }
        v2::PlayerMutation::AddManaSpendRider {
            spell_filter,
            rider,
        } => {
            if player == v2::PlayerRef::You
                && let Some(lowered_rider) = try_lower_mana_spend_rider(spell_filter, rider, ctx)
                && try_apply_mana_spend_rider_to_acc(acc, lowered_rider)
            {
                return Ok(());
            }
            Err(LoweringError::Unsupported(
                "v2:player-mutation-mana-spend-rider",
            ))
        }
        v2::PlayerMutation::GainCounters { kind, count } => {
            require_instant_duration(duration, "v2:player-gain-counters-unexpected-duration")?;
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let engine_kind = atoms::lower_counter_kind(kind)?;
            let amount = value::lower_value_expr(count, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::add_counter(ps, engine_kind, amount),
            )));
            Ok(())
        }
        v2::PlayerMutation::Action(action) => {
            lower_player_action(player, *action, duration, acc, ctx)
        }
        v2::PlayerMutation::ScaledAction { kind, amount } => {
            lower_scaled_player_action(player, *kind, amount, duration, acc, ctx)
        }
        v2::PlayerMutation::Amass { subtype, amount } => {
            require_instant_duration(duration, "v2:amass-unexpected-duration")?;
            effect::register_value_expr_player_targets(amount, acc, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let army = ctx
                .lookup_creature_type("Army")
                .ok_or(LoweringError::Unsupported("v2:amass-missing-army-type"))?;
            let sub_id = ctx
                .lookup_creature_type(subtype)
                .ok_or(LoweringError::Unsupported("v2:amass-unknown-subtype"))?;
            let amount_expr = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::amass_dynamic(ps, army, sub_id, amount_expr),
            )));
            ctx.last_amassed_army = true;
            Ok(())
        }
        v2::PlayerMutation::RetargetAtRandom { subject } => {
            require_instant_duration(duration, "v2:retarget-random-unexpected-duration")?;
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:retarget-random-non-controller",
                ));
            }
            let target_sel = match subject.as_ref() {
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSpell | v2::AnaphoraRef::It)
                    if ctx.trigger_is_stack_entry || ctx.trigger_is_spell_cast =>
                {
                    spellwake_engine::toolbox::StackTargetSelector::Triggering
                }
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThatSpell | v2::AnaphoraRef::It | v2::AnaphoraRef::SameTarget,
                ) if acc.target_set
                    && matches!(
                        acc.target,
                        BodyTarget::Spell { .. } | BodyTarget::StackEntry(_)
                    ) =>
                {
                    spellwake_engine::toolbox::StackTargetSelector::Targeted
                }
                _ => {
                    return Err(LoweringError::Unsupported("v2:retarget-random-subject"));
                }
            };
            acc.push(Instruction::StackOp(Box::new(
                spellwake_engine::toolbox::StackOpSpec {
                    target: target_sel,
                    op: spellwake_engine::toolbox::StackOpKind::RetargetAtRandom {
                        exclude_controller_and_controlled: false,
                        include_recent_copies: false,
                        single_target_only: false,
                    },
                },
            )));
            Ok(())
        }
        v2::PlayerMutation::Retarget {
            subject,
            new_target,
        } => {
            require_instant_duration(duration, "v2:retarget-unexpected-duration")?;
            let retarget_chooser = if player == v2::PlayerRef::You {
                None
            } else {
                Some(atoms::lower_resolving_player(player, acc, ctx)?)
            };
            let (
                lowered_new_target,
                lowered_new_target_player,
                force_change_other,
                new_target_player_only,
            ) = match new_target.as_deref() {
                None => (None, None, false, false),
                Some(v2::SubjectRef::Player(v2::PlayerRef::AnyPlayer)) => (None, None, false, true),
                Some(v2::SubjectRef::Player(v2::PlayerRef::PlayerWithLowestDieResult)) => (
                    None,
                    Some(Box::new(PlayerSelector::StatExtremum {
                        base: Box::new(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
                        stat: spellwake_engine::toolbox::PlayerExtremumStat::LastDieRoll,
                        highest: false,
                    })),
                    false,
                    false,
                ),
                Some(v2::SubjectRef::SelfObject) => {
                    (Some(Box::new(ObjectQuery::Source)), None, false, false)
                }
                Some(v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EnchantedPermanent
                    | v2::AnaphoraRef::EnchantedCreature
                    | v2::AnaphoraRef::EquippedCreature,
                )) => (
                    Some(Box::new(ObjectQuery::AttachedHost)),
                    None,
                    false,
                    false,
                ),
                Some(
                    v2::SubjectRef::Group(f)
                    | v2::SubjectRef::All(f)
                    | v2::SubjectRef::Each(f)
                    | v2::SubjectRef::Counted { filter: f, .. },
                ) => {
                    let is_other = f.flags.contains(v2::FilterFlags::EXCLUDE_SELF);
                    let mut cleaned = f.clone();
                    cleaned.flags =
                        v2::FilterFlags(cleaned.flags.0 & !v2::FilterFlags::EXCLUDE_SELF.0);
                    let ef = filter::lower_object_filter(&cleaned, ctx)?;
                    (
                        Some(Box::new(ObjectQuery::zone(QueryZone::Battlefield, ef))),
                        None,
                        is_other,
                        false,
                    )
                }
                Some(_) => {
                    return Err(LoweringError::Unsupported("v2:retarget-fixed-new-target"));
                }
            };
            let is_anaphoric_stack_subject = match subject.as_ref() {
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSpell | v2::AnaphoraRef::SameTarget,
                ) => true,
                v2::SubjectRef::Compound(parts) if parts.len() == 2 => parts.iter().all(|p| {
                    matches!(
                        p,
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::ThatSpell
                                | v2::AnaphoraRef::ThatObject
                                | v2::AnaphoraRef::It
                        )
                    )
                }),
                _ => false,
            };
            if is_anaphoric_stack_subject {
                if (acc.target_set
                    && matches!(
                        acc.target,
                        BodyTarget::Spell { .. } | BodyTarget::StackEntry(_)
                    )
                    && acc.target_bounds.is_none()
                    && !acc.x_target_count
                    && !acc.up_to_x_target_count)
                    || (!acc.target_set && ctx.has_spell_target)
                {
                    if new_target_player_only
                        && lowered_new_target.is_none()
                        && let Some(Instruction::StackOp(prev)) = acc.instructions.last_mut()
                        && prev.target == StackTargetSelector::Targeted
                        && let StackOpKind::Retarget {
                            new_target: None,
                            new_target_player_only: ref mut prev_po,
                            ..
                        } = prev.op
                    {
                        *prev_po = true;
                        return Ok(());
                    }
                    acc.push(Instruction::StackOp(Box::new(StackOpSpec {
                        target: StackTargetSelector::Targeted,
                        op: StackOpKind::Retarget {
                            single_target_only: force_change_other,
                            new_target: lowered_new_target,
                            new_target_player: lowered_new_target_player,
                            new_target_player_only,
                            chooser: retarget_chooser,
                            suppress_trigger_source_name: None,
                        },
                    })));
                    return Ok(());
                }
                if acc.target_set
                    && let BodyTarget::MultiTarget(spec) = &acc.target
                    && let Some(slot) = spec.slots.iter().rev().find(|s| {
                        matches!(
                            s.kind,
                            SingleTargetKind::Spell { .. } | SingleTargetKind::StackEntry(_)
                        )
                    })
                {
                    acc.push(Instruction::StackOp(Box::new(StackOpSpec {
                        target: StackTargetSelector::Bound(slot.bind_to),
                        op: StackOpKind::Retarget {
                            single_target_only: force_change_other,
                            new_target: lowered_new_target,
                            new_target_player: lowered_new_target_player,
                            new_target_player_only,
                            chooser: retarget_chooser,
                            suppress_trigger_source_name: None,
                        },
                    })));
                    return Ok(());
                }
            }
            if lowered_new_target.is_none()
                && lowered_new_target_player.is_none()
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(v2::AnaphoraRef::TheCopy | v2::AnaphoraRef::TheCopies)
                )
            {
                for ins in acc.instructions.iter_mut().rev().take(12) {
                    if try_enable_copy_retarget(ins) {
                        return Ok(());
                    }
                }
            }
            if matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSpell)
            ) && ctx.in_trigger
                && ctx.trigger_is_spell_cast
            {
                acc.push(Instruction::StackOp(Box::new(StackOpSpec {
                    target: StackTargetSelector::Triggering,
                    op: StackOpKind::Retarget {
                        single_target_only: force_change_other,
                        new_target: lowered_new_target,
                        new_target_player: lowered_new_target_player,
                        new_target_player_only,
                        chooser: None,
                        suppress_trigger_source_name: None,
                    },
                })));
                return Ok(());
            }
            if let v2::SubjectRef::Counted { filter: f, count } = subject.as_ref()
                && count.any_number
                && (f.any_spell || f.is_ability)
            {
                let opponents_only = matches!(
                    f.controller,
                    Some(ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents)
                );
                let controlled_only = matches!(f.controller, Some(ast::ControllerRelation::You));
                acc.push(Instruction::StackOp(Box::new(StackOpSpec {
                    target: StackTargetSelector::Matching {
                        filter: None,
                        include_spells: f.any_spell,
                        include_abilities: f.is_ability,
                        opponents_only,
                        controlled_only,
                    },
                    op: StackOpKind::Retarget {
                        single_target_only: force_change_other
                            || f.flags.contains(v2::FilterFlags::SINGLE_TARGET),
                        new_target: lowered_new_target,
                        new_target_player: lowered_new_target_player,
                        new_target_player_only,
                        chooser: None,
                        suppress_trigger_source_name: None,
                    },
                })));
                return Ok(());
            }
            if let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) =
                subject.as_ref()
                && (f.any_spell || f.is_ability)
            {
                let opponents_only = matches!(
                    f.controller,
                    Some(ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents)
                );
                let controlled_only = matches!(f.controller, Some(ast::ControllerRelation::You));
                acc.push(Instruction::StackOp(Box::new(StackOpSpec {
                    target: StackTargetSelector::Matching {
                        filter: None,
                        include_spells: f.any_spell,
                        include_abilities: f.is_ability,
                        opponents_only,
                        controlled_only,
                    },
                    op: StackOpKind::Retarget {
                        single_target_only: force_change_other
                            || f.flags.contains(v2::FilterFlags::SINGLE_TARGET),
                        new_target: lowered_new_target,
                        new_target_player: lowered_new_target_player,
                        new_target_player_only,
                        chooser: None,
                        suppress_trigger_source_name: None,
                    },
                })));
                return Ok(());
            }
            if let Some(binding) = ctx.in_loop_object
                && matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatObject
                    )
                )
                && lowered_new_target.is_none()
                && lowered_new_target_player.is_none()
            {
                acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::Bound(binding),
                    EngineObjectMutation::Combat(
                        spellwake_engine::toolbox::ObjectCombatOp::ReselectAttackDefender,
                    ),
                ))));
                return Ok(());
            }
            if matches!(
                subject.as_ref(),
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
            ) && !ctx.is_spell_body
            {
                acc.push(Instruction::StackOp(Box::new(StackOpSpec {
                    target: StackTargetSelector::Source,
                    op: StackOpKind::Retarget {
                        single_target_only: force_change_other,
                        new_target: lowered_new_target,
                        new_target_player: lowered_new_target_player,
                        new_target_player_only,
                        chooser: None,
                        suppress_trigger_source_name: None,
                    },
                })));
                return Ok(());
            }
            if !matches!(subject.as_ref(), v2::SubjectRef::TargetObject { .. }) {
                return Err(LoweringError::Unsupported("v2:retarget-non-target-subject"));
            }
            if let v2::SubjectRef::TargetObject { filter, count, .. } = subject.as_ref()
                && *count == v2::TargetCount::Exact(1)
                && filter.combat == Some(ast::CombatState::Attacking)
                && lowered_new_target.is_none()
                && lowered_new_target_player.is_none()
            {
                let (target, t_count) = atoms::lower_subject_to_target(subject, ctx)?;
                acc.register_target(target, t_count)?;
                ctx.has_object_target = true;
                acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::Targets,
                    EngineObjectMutation::Combat(
                        spellwake_engine::toolbox::ObjectCombatOp::ReselectAttackDefender,
                    ),
                ))));
                return Ok(());
            }
            let single_target_only = force_change_other
                || matches!(
                    subject.as_ref(),
                    v2::SubjectRef::TargetObject { filter, .. }
                        if filter.flags.contains(v2::FilterFlags::SINGLE_TARGET)
                );
            let (target, t_count) = atoms::lower_subject_to_target(subject, ctx)?;
            if t_count != v2::TargetCount::Exact(1)
                || !matches!(target, BodyTarget::Spell { .. } | BodyTarget::StackEntry(_))
            {
                return Err(LoweringError::Unsupported("v2:retarget-non-single-spell"));
            }
            acc.register_target(target, t_count)?;
            acc.push(Instruction::StackOp(Box::new(StackOpSpec {
                target: StackTargetSelector::Targeted,
                op: StackOpKind::Retarget {
                    single_target_only,
                    new_target: lowered_new_target,
                    new_target_player: lowered_new_target_player,
                    new_target_player_only,
                    chooser: retarget_chooser,
                    suppress_trigger_source_name: None,
                },
            })));
            Ok(())
        }
        v2::PlayerMutation::RollDie { sides, count } => {
            require_instant_duration(duration, "v2:roll-die-unexpected-duration")?;
            let Some(nz_sides) = NonZeroU16::new(u16::from(*sides)) else {
                return Err(LoweringError::Unsupported("v2:roll-die-zero-sides"));
            };
            if *count == 0 {
                return Err(LoweringError::Unsupported("v2:roll-die-zero-count"));
            }
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::roll_die(
                    rp,
                    nz_sides,
                    EngineValueExpr::literal(i64::from(*count)),
                    DieRollMode::Sum,
                    Vec::new(),
                ),
            )));
            Ok(())
        }
        v2::PlayerMutation::SkipNextStep(
            spellwake_oracle_compiler::ast::TurnStepAst::CleanupStep,
        ) if matches!(duration, v2::Duration::Instant) => {
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::end_turn(),
            )));
            Ok(())
        }
        v2::PlayerMutation::SkipNextStep(step_ast) => {
            let step = atoms::lower_step(*step_ast)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let mut spec = ApplyContinuousSpec::skip_step(ps, step);
            match duration {
                v2::Duration::Instant | v2::Duration::Permanent => {}
                v2::Duration::UntilEndOfTurn => {
                    spec.duration = ResolvedDuration::UntilEndOfTurn;
                    spec.one_shot = true;
                }
                v2::Duration::UntilEndOfNextTurn
                | v2::Duration::UntilEndOfPlayersNextTurn(_)
                | v2::Duration::DuringNextTurnOf(_) => {
                    spec.duration = ResolvedDuration::ThroughControllerNextTurn;
                    spec.one_shot = matches!(step, spellwake_engine::turn::Step::Untap);
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:skip-next-step-unexpected-duration",
                    ));
                }
            }
            acc.push(Instruction::ApplyContinuous(Box::new(spec)));
            Ok(())
        }
        v2::PlayerMutation::AdditionalLandPlay(extra) => {
            let dur = duration_default_eot(duration, ctx)?;
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            if *extra == 0 {
                // `AdditionalLandPlay(0)` represents "X additional lands" (e.g. Nahiri's Lithoforming).
                let one_land = ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::temporary_rule(
                            TemporaryRuleKind::AdditionalLandPlay {
                                player: rp,
                                count: 1,
                            },
                            dur,
                        ),
                    ))],
                );
                let x_expr = value::lower_value_expr(&v2::ValueExpr::Var(v2::VarName::X), ctx)?;
                acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec {
                    body: one_land,
                    count: Some(x_expr),
                    continue_if: None,
                    check_before_first: false,
                    optional_repeat_by: None,
                    reset_continue_slot: None,
                    player_rebind: None,
                    max_iterations: 256,
                    completed_iterations: 0,
                })));
                return Ok(());
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::AdditionalLandPlay {
                        player: rp,
                        count: *extra,
                    },
                    dur,
                ),
            )));
            Ok(())
        }
        v2::PlayerMutation::AdditionalCombat { followed_by_main } => {
            if !matches!(
                duration,
                v2::Duration::Instant
                    | v2::Duration::UntilEndOfTurn
                    | v2::Duration::UntilEndOfCombat
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:additional-combat-unexpected-duration",
                ));
            }
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported(
                    "v2:additional-combat-non-controller",
                ));
            }
            let spec = if *followed_by_main {
                MutatePlayerSpec::additional_combat(CombatUntapGroup::None)
            } else {
                MutatePlayerSpec::additional_combat_only(CombatUntapGroup::None)
            };
            acc.push(Instruction::MutatePlayer(Box::new(spec)));
            Ok(())
        }
        v2::PlayerMutation::PayCost(cost) => {
            require_instant_duration(duration, "v2:pay-cost-unexpected-duration")?;
            lower_inline_pay_cost(player, cost, acc, ctx)
        }
        v2::PlayerMutation::GrantPlayPermission {
            cast_only,
            subject,
            free,
        } => lower_grant_play_permission(
            player, *cast_only, subject, *free, false, false, duration, acc, ctx,
        ),
        v2::PlayerMutation::CreateEmblem(face) => {
            require_instant_duration(duration, "v2:create-emblem-unexpected-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            if is_prevent_all_but_one_emblem_face(face) {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::emblem(ps, EmblemDefinition::PreventAllButOne),
                )));
                return Ok(());
            }
            if is_sacrifice_creature_gain_life_draw_emblem_face(face) {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::emblem(
                        ps,
                        EmblemDefinition::SacrificeCreatureGainLifeDraw,
                    ),
                )));
                return Ok(());
            }
            let (mut granted, activated_entries) = ctx
                .with_granted_ability_ctx(false, |inner_ctx| {
                    card::lower_granted_face_with_restrictions(face, inner_ctx)
                })?;
            // Fold "if a spell cast this way would be put into your graveyard, exile it instead"
            // directly onto an accompanying graveyard cast permission (e.g. Jaya Ballard's emblem).
            if granted.zone_replacements.len() == 1 {
                let zr = &granted.zone_replacements[0];
                if zr.destination == spellwake_engine::program::PublicZoneDestination::Graveyard
                    && zr.replace_with == spellwake_engine::program::PublicZoneDestination::Exile
                    && zr.choice == spellwake_engine::program::ZoneReplacementChoice::Mandatory
                {
                    let mut folded = false;
                    for st in &mut granted.statics {
                        if let StaticContinuousAbility::CastPermission { permission, .. } = st {
                            match permission {
                                spellwake_engine::characteristics::CastPermissionRule::ZoneCastExt(
                                    spec,
                                ) if spec.zones.contains(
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
                        granted.zone_replacements.clear();
                    }
                }
            }
            let mut emblem_activated = Vec::new();
            for ab in granted.activated {
                emblem_activated.push(spellwake_engine::emblem::EmblemActivatedAbility {
                    ability: ab,
                    extra_costs: Vec::new(),
                });
            }
            for entry in activated_entries {
                if entry.restriction.is_some() || !entry.hybrid_symbols.is_empty() {
                    return Err(LoweringError::Unsupported(
                        "v2:emblem-unsupported-ability-kind",
                    ));
                }
                emblem_activated.push(spellwake_engine::emblem::EmblemActivatedAbility {
                    ability: entry.ability,
                    extra_costs: entry.extra_costs,
                });
            }
            if !granted.keywords.is_empty()
                || !granted.zone_replacements.is_empty()
                || !granted
                    .mana
                    .iter()
                    .all(|ab| emblem_mana_output_is_supported(&ab.output))
            {
                return Err(LoweringError::Unsupported(
                    "v2:emblem-unsupported-ability-kind",
                ));
            }
            if granted.statics.iter().any(|st| {
                matches!(
                    st,
                    StaticContinuousAbility::Battlefield { selector, .. }
                        if selector
                            .source_condition
                            .as_ref()
                            .is_some_and(|c| !emblem_static_condition_is_safe(c))
                )
            }) || !granted
                .static_conditions
                .values()
                .all(emblem_static_condition_is_safe)
            {
                return Err(LoweringError::Unsupported(
                    "v2:granted:auxiliary-program-state",
                ));
            }
            if granted.statics.is_empty()
                && granted.triggered.is_empty()
                && emblem_activated.is_empty()
                && granted.mana.is_empty()
            {
                return Err(LoweringError::Unsupported("v2:emblem-empty"));
            }
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::emblem(
                    ps,
                    EmblemDefinition::Authored {
                        label: ctx.face_name.to_string(),
                        continuous: granted.statics,
                        static_conditions: granted.static_conditions,
                        triggered: granted.triggered,
                        activated: emblem_activated,
                        mana: granted.mana,
                    },
                ),
            )));
            Ok(())
        }
        v2::PlayerMutation::Behold(obj_filter) => {
            require_instant_duration(duration, "v2:behold-unexpected-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let ef = filter::lower_object_filter(obj_filter, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::Behold {
                    filter: Box::new(ef),
                    optional: false,
                },
            ))));
            Ok(())
        }
        v2::PlayerMutation::GameIsDraw => {
            require_instant_duration(duration, "v2:game-is-draw-unexpected-duration")?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::draw_game(),
            )));
            Ok(())
        }
        v2::PlayerMutation::Empower {
            planeswalker,
            amount,
        } => lower_empower(player, planeswalker, amount, duration, acc, ctx),
        v2::PlayerMutation::XMaxBound(_) => {
            Err(LoweringError::Unsupported("v2:player-mutation-x-max-bound"))
        }
        v2::PlayerMutation::OpenAttractions(count) => {
            require_instant_duration(duration, "v2:open-attraction-duration")?;
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let amount = value::lower_value_expr(count, ctx)?;
            let single = Instruction::SideDeckOp(Box::new(SideDeckOpSpec {
                owner: Some(ps),
                kind: SideDeckKind::Attraction,
                op: SideDeckOpKind::OpenToBattlefield,
                bind_succeeded: None,
            }));
            acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec::counted(
                amount,
                ExecutableBody::new(BodyTarget::None, vec![single]),
            ))));
            Ok(())
        }
        v2::PlayerMutation::ReduceSpeed { amount, floor } => {
            require_instant_duration(duration, "v2:stage4c:player-mutation-reduce-speed")?;
            let v2::ValueExpr::Const(n) = amount else {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:player-mutation-reduce-speed",
                ));
            };
            let Ok(amt) = u8::try_from(*n) else {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:player-mutation-reduce-speed",
                ));
            };
            let selector = super::effect::lower_player_selector(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                selector,
                EnginePlayerMutation::Designation(PlayerDesignationOp::ReduceSpeed {
                    amount: amt,
                    floor: *floor,
                }),
            ))));
            Ok(())
        }
        v2::PlayerMutation::StartSpeedIfNone => {
            require_instant_duration(duration, "v2:stage4c:player-mutation-start-speed-if-none")?;
            let selector = super::effect::lower_player_selector(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                selector,
                EnginePlayerMutation::Designation(PlayerDesignationOp::StartSpeedIfNone),
            ))));
            Ok(())
        }
        v2::PlayerMutation::AdjustLoyaltyInline(delta) => {
            require_instant_duration(duration, "v2:adjust-loyalty-inline-duration")?;
            let op = match delta {
                v2::LoyaltyDelta::Fixed(n) if *n > 0 => Some(CounterOp::Add {
                    kind: EngineCounterKind::Loyalty,
                    amount: EngineValueExpr::literal(i64::from(*n)),
                }),
                v2::LoyaltyDelta::Fixed(n) if *n < 0 => Some(CounterOp::Remove {
                    kind: Some(EngineCounterKind::Loyalty),
                    amount: EngineValueExpr::literal(i64::from(-*n)),
                }),
                v2::LoyaltyDelta::Fixed(_) => None,
                v2::LoyaltyDelta::MinusX => Some(CounterOp::Remove {
                    kind: Some(EngineCounterKind::Loyalty),
                    amount: EngineValueExpr::EventValue(
                        spellwake_engine::program::EventValueKind::ChosenX,
                    ),
                }),
            };
            if let Some(op) = op {
                acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::Source,
                    EngineObjectMutation::Counters(op),
                ))));
            }
            Ok(())
        }
        v2::PlayerMutation::NoteCharacteristic(v2::NoteKind::LifeTotal) => {
            require_instant_duration(duration, "v2:note-characteristic-duration")?;
            let life_expr = value::lower_value_expr(
                &v2::ValueExpr::PlayerStat {
                    player,
                    stat: ast::PlayerStatKind::LifeTotal,
                },
                ctx,
            )?;
            acc.push(Instruction::UpdateStateTrack {
                key: Box::new(spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                        ObjectQuery::Source,
                    )),
                    name: "noted_life_total".to_string(),
                }),
                op: spellwake_engine::toolbox::StateTrackOp::SetInt(Box::new(life_expr)),
            });
            Ok(())
        }
        v2::PlayerMutation::NoteCharacteristic(kind) => match kind {
            v2::NoteKind::ManaTypeSpent | v2::NoteKind::ManaTypeAndAmountSpent => {
                require_instant_duration(duration, "v2:note-characteristic-duration")?;
                let actor = atoms::lower_player_ref(player, acc, ctx)?;
                acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    actor,
                    EnginePlayerMutation::KeywordAction(
                        spellwake_engine::toolbox::PlayerKeywordAction::NoteCharacteristic(
                            spellwake_engine::toolbox::NoteCharacteristicAction::ActivationMana,
                        ),
                    ),
                ))));
                Ok(())
            }
            v2::NoteKind::UnnotedCreatureType => {
                require_instant_duration(duration, "v2:note-characteristic-duration")?;
                let actor = atoms::lower_player_ref(player, acc, ctx)?;
                acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    actor,
                    EnginePlayerMutation::KeywordAction(
                        spellwake_engine::toolbox::PlayerKeywordAction::NoteCharacteristic(
                            spellwake_engine::toolbox::NoteCharacteristicAction::UnnotedCreatureTypeFromTrigger,
                        ),
                    ),
                ))));
                Ok(())
            }
            v2::NoteKind::NumberAndKindOfCounters => {
                require_instant_duration(duration, "v2:note-characteristic-duration")?;
                let actor = atoms::lower_player_ref(player, acc, ctx)?;
                acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    actor,
                    EnginePlayerMutation::KeywordAction(
                        spellwake_engine::toolbox::PlayerKeywordAction::NoteCharacteristic(
                            spellwake_engine::toolbox::NoteCharacteristicAction::CountersOnTarget,
                        ),
                    ),
                ))));
                Ok(())
            }
            _ => Err(LoweringError::Unsupported(
                "v2:stage4c:player-mutation-note-characteristic",
            )),
        },
        v2::PlayerMutation::RollDieAndIgnore {
            sides,
            count,
            keep_highest_only,
            ignore_lowest,
            subtract,
        } => {
            require_instant_duration(duration, "v2:roll-die-unexpected-duration")?;
            let Some(nz_sides) = NonZeroU16::new(u16::from(*sides)) else {
                return Err(LoweringError::Unsupported("v2:roll-die-zero-sides"));
            };
            let count_expr = value::lower_value_expr(count, ctx)?;
            let mode = if *keep_highest_only {
                DieRollMode::KeepHighest
            } else if *ignore_lowest {
                DieRollMode::IgnoreLowest
            } else {
                DieRollMode::Sum
            };
            let bonus = match subtract {
                Some(sub_expr) => Some(EngineValueExpr::Sub(
                    Box::new(EngineValueExpr::literal(0)),
                    Box::new(value::lower_value_expr(sub_expr, ctx)?),
                )),
                None => None,
            };
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(rp),
                EnginePlayerMutation::RandomEvent(
                    spellwake_engine::toolbox::RandomEventOp::RollDie {
                        sides: nz_sides,
                        count: count_expr,
                        mode,
                        bonus,
                        bands: Vec::new(),
                    },
                ),
            ))));
            Ok(())
        }
        v2::PlayerMutation::RollDieAndStore {
            sides,
            count,
            target,
        } => {
            require_instant_duration(duration, "v2:roll-die-and-store-duration")?;
            let nz_sides = std::num::NonZeroU16::new(u16::from(*sides)).ok_or(
                LoweringError::Unsupported("v2:stage4c:player-mutation-roll-die-and-store"),
            )?;
            let count_expr = value::lower_value_expr(count, ctx)?;
            let target_query = match target.as_ref() {
                v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It) => {
                    ObjectQuery::Source
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:player-mutation-roll-die-and-store",
                    ));
                }
            };
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(rp),
                EnginePlayerMutation::RandomEvent(
                    spellwake_engine::toolbox::RandomEventOp::RollDieAndStore {
                        sides: nz_sides,
                        count: count_expr,
                        target: Box::new(target_query),
                    },
                ),
            ))));
            Ok(())
        }
        v2::PlayerMutation::ChooseFromNamedOptions {
            options,
            secret,
            unique_not_chosen,
        } => {
            require_instant_duration(duration, "v2:choose-named-options-duration")?;
            if options.is_empty() || options.len() > usize::from(u8::MAX) {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:player-mutation-choose-from-named-options",
                ));
            }
            if *secret && !*unique_not_chosen {
                let chooser = atoms::lower_player_ref(player, acc, ctx)?;
                acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    chooser,
                    EnginePlayerMutation::KeywordAction(
                        spellwake_engine::toolbox::PlayerKeywordAction::SecretChoice {
                            domain: spellwake_engine::toolbox::SecretChoiceDomain::NamedOptions(
                                options.clone(),
                            ),
                            include_target_player: false,
                        },
                    ),
                ))));
                return Ok(());
            }
            let chooser = atoms::lower_player_ref(player, acc, ctx)?;
            let bind_to = ctx.alloc_binding()?;
            ctx.bindings.last_option_labels = options.clone();
            ctx.bindings.last_option_choice_binding = Some(bind_to);
            ctx.bindings.last_option_chooser = Some(player);
            let mut option_branches = Vec::new();
            if options.len() == 2
                && options[0].eq_ignore_ascii_case("land")
                && options[1].eq_ignore_ascii_case("nonland")
            {
                let is_land_slot = ctx.alloc_binding()?;
                option_branches.push(ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::BindEnv {
                        binding: is_land_slot,
                        value: Box::new(ExecValue::Bool(true)),
                    }],
                ));
                option_branches.push(ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::BindEnv {
                        binding: is_land_slot,
                        value: Box::new(ExecValue::Bool(false)),
                    }],
                ));
                ctx.last_chosen_land_nonland_binding = Some(is_land_slot);
            }
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser,
                domain: PromptDomain::Options {
                    labels: options.clone(),
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                    secret: *secret,
                    exclude_used_on_source: *unique_not_chosen,
                    dynamic_count: None,
                },
                category: ChoiceCategory::Generic,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches,
            })));
            Ok(())
        }
        v2::PlayerMutation::GuessCardNameOnDraft { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-guess-card-name-on-draft",
        )),
        v2::PlayerMutation::GuessNumberChosen => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-guess-number-chosen",
        )),
        v2::PlayerMutation::RedistributeLifeTotals => {
            require_instant_duration(duration, "v2:redistribute-life-totals-duration")?;
            let chooser = atoms::lower_player_ref(player, acc, ctx)?;
            let players = PlayerSelector::Group(AffectedPlayers::EachPlayer);
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser,
                domain: PromptDomain::Players {
                    selector: players.clone(),
                    min: u8::MAX,
                    max: u8::MAX,
                    random: false,
                    append_to: None,
                },
                category: ChoiceCategory::LifeRedistribution,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::AdjustLife(Box::new(AdjustLifeSpec::new(
                players,
                spellwake_engine::toolbox::LifeOp::RedistributeTotals {
                    assignment: bind_to,
                },
            ))));
            Ok(())
        }
        v2::PlayerMutation::RepeatProcessSameWay { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-repeat-process-same-way",
        )),
        v2::PlayerMutation::PayLifeAnyTimeAsManaAbility { life, add } => {
            if *life == 0 {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:player-mutation-pay-life-any-time-as-mana-ability",
                ));
            }
            let add_mana = super::cost::lower_v2_fixed_mana_cost(add)?;
            if add_mana.required.is_empty() && !add_mana.generic.is_positive() {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:player-mutation-pay-life-any-time-as-mana-ability",
                ));
            }
            let dur = atoms::lower_duration(duration)?;
            let players = atoms::lower_affected_players(player, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::TemporaryStatic {
                        ability: Box::new(StaticContinuousAbility::PayLifeAsManaAbility {
                            id: ctx.alloc_static_id(),
                            life: *life,
                            add: add_mana,
                        }),
                        condition: None,
                        one_shot: false,
                        players: Some(players),
                        choose_damage_source: false,
                    },
                    dur,
                ),
            )));
            Ok(())
        }
        v2::PlayerMutation::PayCostAnyTimeAsInstant { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-pay-cost-any-time-as-instant",
        )),
        v2::PlayerMutation::ActivateLoyaltyAsThoughUnactivated(_) => {
            if !matches!(duration, v2::Duration::UntilEndOfTurn) {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:player-mutation-activate-loyalty-as-though-unactivated",
                ));
            }
            let players = effect::lower_player_selector(player, acc, ctx)?;
            acc.instructions
                .push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    players,
                    EnginePlayerMutation::TurnFlow(
                        spellwake_engine::toolbox::TurnFlowOp::AdditionalLoyaltyActivation,
                    ),
                ))));
            Ok(())
        }
        v2::PlayerMutation::PaySuspendCostInsteadOfManaCost => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-pay-suspend-cost-instead-of-mana-cost",
        )),
        v2::PlayerMutation::PlayFromOtherGraveyardsAsOwn => {
            let players = atoms::lower_affected_players(player, acc, ctx)?;
            let dur = atoms::lower_duration(duration)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::TemporaryPlayerRestriction {
                        players,
                        kind: spellwake_engine::program::TempPlayerRestrictionKind::PlayFromOtherGraveyardsAsOwn,
                    },
                    dur,
                ),
            )));
            Ok(())
        }
        v2::PlayerMutation::ControlPlayerDuring { target, duration } => {
            let scope = match duration {
                v2::Duration::DuringNextCombatOf(_) => {
                    spellwake_engine::toolbox::TurnControlScope::NextCombatPhase
                }
                v2::Duration::DuringNextTurnOf(_) => {
                    spellwake_engine::toolbox::TurnControlScope::NextTurn
                }
                v2::Duration::UntilSourceFinishesResolving => {
                    spellwake_engine::toolbox::TurnControlScope::UntilSourceFinishesResolving
                }
                v2::Duration::WhileSpellIsResolving(subj)
                    if matches!(
                        subj.as_ref(),
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::ThatCard
                                | v2::AnaphoraRef::ThatSpell
                                | v2::AnaphoraRef::It
                        )
                    ) =>
                {
                    spellwake_engine::toolbox::TurnControlScope::WhileLastCastSpellResolves
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:player-mutation-control-player-during",
                    ));
                }
            };
            let target_sel = atoms::lower_player_ref(*target, acc, ctx)?;
            let ctrl_sel = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                target_sel,
                EnginePlayerMutation::TurnFlow(
                    spellwake_engine::toolbox::TurnFlowOp::ControlPlayerTurn {
                        controller: ctrl_sel,
                        scope,
                        extra_turn_after: false,
                    },
                ),
            ))));
            Ok(())
        }
        v2::PlayerMutation::PlaysChosenCardIfAble => {
            require_instant_duration(
                duration,
                "v2:stage4c:player-mutation-plays-chosen-card-if-able",
            )?;
            lower_plays_chosen_card_if_able(player, false, acc, ctx)
        }
        v2::PlayerMutation::DivideCreaturesIntoLabeledPiles { filter, labels } => {
            require_instant_duration(duration, "v2:divide-creatures-into-labeled-piles-duration")?;
            if labels.is_empty() || labels.len() > usize::from(u8::MAX) {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:player-mutation-divide-creatures-into-labeled-piles",
                ));
            }
            let tag_id = match &ctx.bindings.last_labeled_pile_tag {
                Some((existing_id, existing_labels)) if existing_labels == labels => *existing_id,
                _ => {
                    let slot = ctx.alloc_binding()?;
                    ctx.bindings.last_labeled_pile_tag = Some((slot.0, labels.clone()));
                    slot.0
                }
            };
            let pile_slot = ctx.alloc_binding()?;
            let part_key = spellwake_engine::toolbox::TagKey::Partition(tag_id);
            acc.push(Instruction::SetObjectTag {
                query: Box::new(ObjectQuery::Tagged {
                    key: part_key.clone(),
                    value: None,
                    zone: None,
                    filter: None,
                }),
                key: part_key,
                value: None,
            });
            if matches!(
                player,
                v2::PlayerRef::EachDefendingPlayer
                    | v2::PlayerRef::EachPlayer
                    | v2::PlayerRef::EachOpponent
                    | v2::PlayerRef::EachOtherPlayer
            ) && !ctx.in_loop_player
            {
                let group_sel = atoms::lower_player_ref(player, acc, ctx)?;
                let mut sub_acc = BodyAcc::new();
                ctx.in_loop_player = true;
                let ef_res = filter::lower_object_filter(filter, ctx);
                ctx.in_loop_player = false;
                let ef = ef_res?;
                sub_acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer),
                    domain: PromptDomain::Partition {
                        query: ObjectQuery::zone(QueryZone::Battlefield, ef),
                        pile_count: labels.len() as u8,
                        min_per_pile: 0,
                    },
                    category: ChoiceCategory::PileSplit,
                    bind_to: pile_slot,
                    bind_unchosen: None,
                    tag_partition: Some(spellwake_engine::toolbox::TagKey::Partition(tag_id)),
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })));
                let sub_body = sub_acc.into_body()?;
                acc.push(Instruction::ForEachPlayerQuery {
                    selector: Box::new(group_sel),
                    bind_player: BindingId::LOOP_PLAYER,
                    body: Box::new(sub_body),
                });
            } else {
                let chooser = atoms::lower_player_ref(player, acc, ctx)?;
                let ef = filter::lower_object_filter(filter, ctx)?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser,
                    domain: PromptDomain::Partition {
                        query: ObjectQuery::zone(QueryZone::Battlefield, ef),
                        pile_count: labels.len() as u8,
                        min_per_pile: 0,
                    },
                    category: ChoiceCategory::PileSplit,
                    bind_to: pile_slot,
                    bind_unchosen: None,
                    tag_partition: Some(spellwake_engine::toolbox::TagKey::Partition(tag_id)),
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })));
            }
            Ok(())
        }
        v2::PlayerMutation::ChooseOneOfTwoPiles { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-choose-one-of-two-piles",
        )),
        v2::PlayerMutation::TurnChosenPileFaceUp => {
            let Some((pile_a, pile_b)) = ctx.bindings.last_explicit_piles else {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:player-mutation-turn-chosen-pile-face-up",
                ));
            };
            let chooser = atoms::lower_player_ref(player, acc, ctx)?;
            let choice_slot = ctx.alloc_binding()?;
            let make_turn_up_branch = |pile: BindingId| -> ExecutableBody {
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Bound(pile),
                        EngineObjectMutation::Orientation(
                            spellwake_engine::toolbox::OrientationOp::TurnFaceUp,
                        ),
                    )))],
                )
            };
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser,
                domain: PromptDomain::Options {
                    labels: vec!["Pile 1".to_string(), "Pile 2".to_string()],
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                    secret: false,
                    exclude_used_on_source: false,
                    dynamic_count: None,
                },
                category: ChoiceCategory::PileSplit,
                bind_to: choice_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: vec![make_turn_up_branch(pile_a), make_turn_up_branch(pile_b)],
            })));
            Ok(())
        }
        v2::PlayerMutation::ChooseOpponentControlsPermanentRotate(_) => {
            Err(LoweringError::Unsupported(
                "v2:stage4c:player-mutation-choose-opponent-controls-permanent-rotate",
            ))
        }
        v2::PlayerMutation::ChooseCreaturesOneAtATimeUntilAllChosen(_) => {
            Err(LoweringError::Unsupported(
                "v2:stage4c:player-mutation-choose-creatures-one-at-a-time-until-all-chosen",
            ))
        }
        v2::PlayerMutation::BalanceKeepFewest { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-balance-keep-fewest",
        )),
        v2::PlayerMutation::ChooseWhichCreaturesAttack => {
            if player == v2::PlayerRef::You
                && matches!(
                    duration,
                    v2::Duration::Instant
                        | v2::Duration::UntilEndOfCombat
                        | v2::Duration::DuringThatCombat
                        | v2::Duration::UntilEndOfTurn
                )
            {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::block_declarations(
                        spellwake_engine::program::BlockDeclarationRule::ControllerChoosesAttackers,
                    ),
                )));
                Ok(())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:stage4c:player-mutation-choose-which-creatures-attack",
                ))
            }
        }
        v2::PlayerMutation::LookAtDraftPackOrNextCard(_) => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-look-at-draft-pack-or-next-card",
        )),
        v2::PlayerMutation::RerollDiceWithCost { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-reroll-dice-with-cost",
        )),
        v2::PlayerMutation::SkipEachInstanceOfChosenStepOrPhase => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-skip-each-instance-of-chosen-step-or-phase",
        )),
        v2::PlayerMutation::CountColors(subj)
            if matches!(
                subj.as_ref(),
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::SacrificedObject)
            ) =>
        {
            require_instant_duration(duration, "v2:count-colors-duration")?;
            Ok(())
        }
        v2::PlayerMutation::CountColors(_) => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-count-colors",
        )),
        v2::PlayerMutation::RepeatProcessForKeywords(_) => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-repeat-process-for-keywords",
        )),
        v2::PlayerMutation::PutLastLookedCardsOnTopInAnyOrder => {
            let Some(slot) = ctx.last_moved_binding else {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:player-mutation-put-last-looked-cards-on-top-in-any-order",
                ));
            };
            let chooser = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::simple(
                ObjectQuery::Bound(slot),
                spellwake_engine::toolbox::ZoneSelection::Prompt {
                    chooser,
                    min: Box::new(EngineValueExpr::literal(i64::from(u16::MAX))),
                    max: Box::new(EngineValueExpr::literal(i64::from(u16::MAX))),
                    constraint: None,
                    category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                    hidden: false,
                },
                EngineZoneDest::Library {
                    position: spellwake_engine::toolbox::LibraryOrderPos::Top,
                },
            ))));
            Ok(())
        }
        v2::PlayerMutation::CastFaceDownAsCreatureWithoutPaying {
            subject,
            power: 2,
            toughness: 2,
            turn_up_replacement: _,
        } => {
            let query = lower_grant_play_subject_query(subject, acc, ctx)?;
            let caster = effect::lower_player_selector(player, acc, ctx)?;
            let mut spec = spellwake_engine::toolbox::ImmediateCastSpec::new(
                query, caster, false, true, false,
            );
            spec.face_down_creature = true;
            acc.push(Instruction::StackOp(Box::new(
                spellwake_engine::toolbox::StackOpSpec {
                    target: spellwake_engine::toolbox::StackTargetSelector::Source,
                    op: spellwake_engine::toolbox::StackOpKind::ImmediateCast(Box::new(spec)),
                },
            )));
            ctx.cast_spell_in_body = true;
            Ok(())
        }
        v2::PlayerMutation::CastFaceDownAsCreatureWithoutPaying { .. } => {
            Err(LoweringError::Unsupported(
                "v2:stage4c:player-mutation-cast-face-down-as-creature-without-paying",
            ))
        }
        v2::PlayerMutation::BidLife { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-bid-life",
        )),
        v2::PlayerMutation::CreateCopyOfCardWithName { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-create-copy-of-card-with-name",
        )),
        v2::PlayerMutation::ExchangeDieResultWithBaseStat { .. } => {
            Err(LoweringError::Unsupported(
                "v2:stage4c:player-mutation-exchange-die-result-with-base-stat",
            ))
        }
        v2::PlayerMutation::DoTheSameWith(_) => Err(LoweringError::Unsupported(
            "v2:stage4c:player-mutation-do-the-same-with",
        )),
        v2::PlayerMutation::LifePayMaxBound(bound_expr) => {
            let bound = value::lower_value_expr(bound_expr, ctx)?;
            let mut patched = false;
            for ins in acc.instructions.iter_mut().rev().take(3) {
                if let Instruction::PromptChoice(spec) = ins
                    && let PromptDomain::Number { max, .. } = &mut spec.domain
                {
                    let prev_max = max.as_ref().clone();
                    **max = EngineValueExpr::conditional(
                        prev_max.clone(),
                        Comparison::LessOrEqual,
                        bound.clone(),
                        prev_max,
                        bound.clone(),
                    );
                    patched = true;
                    break;
                }
            }
            if patched {
                Ok(())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:stage4c:player-mutation-life-pay-max-bound",
                ))
            }
        }
        v2::PlayerMutation::SetSchemesInMotion {
            count,
            repeat_subject,
            again,
        } => {
            if *again
                && *count == v2::ValueExpr::Const(1)
                && ctx.in_trigger
                && ctx.trigger_is_scheme_set_in_motion
                && matches!(
                    repeat_subject.as_deref(),
                    Some(v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatObject
                            | v2::AnaphoraRef::ThatCard
                            | v2::AnaphoraRef::SameTarget
                    ))
                )
            {
                let ps = atoms::lower_player_ref(player, acc, ctx)?;
                acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    ps,
                    EnginePlayerMutation::Designation(
                        spellwake_engine::toolbox::PlayerDesignationOp::SetTriggeringSchemeInMotionAgain,
                    ),
                ))));
                Ok(())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:player-mutation:set-schemes-in-motion",
                ))
            }
        }
        v2::PlayerMutation::SwapNamedChoice { first, second } => {
            let players = effect::lower_player_selector(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                players,
                EnginePlayerMutation::SwapNamedChoice {
                    first: first.clone(),
                    second: second.clone(),
                },
            ))));
            Ok(())
        }
        v2::PlayerMutation::LoseAllCounters(ck) => {
            let kind = atoms::lower_counter_kind(ck)?;
            if kind.is_permanent() {
                return Err(LoweringError::Unsupported(
                    "v2:player-mutation:lose-all-permanent-counters",
                ));
            }
            let players = effect::lower_player_selector(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                players,
                EnginePlayerMutation::LoseAllCounters(kind),
            ))));
            Ok(())
        }
        v2::PlayerMutation::AssembleContraptions { count } => {
            require_instant_duration(duration, "v2:assemble-contraptions-duration")?;
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let amount = value::lower_value_expr(count, ctx)?;
            acc.push(Instruction::SideDeckOp(Box::new(SideDeckOpSpec {
                owner: Some(ps),
                kind: SideDeckKind::Contraption,
                op: SideDeckOpKind::AssembleContraption {
                    count: Box::new(amount),
                    assembler: None,
                    sprocket: None,
                },
                bind_succeeded: None,
            })));
            Ok(())
        }
        v2::PlayerMutation::DrawFromLibrary {
            count,
            library_owner,
        } => {
            require_instant_duration(duration, "v2:draw-from-library-duration")?;
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let amount = value::lower_value_expr(count, ctx)?;
            let lib_owner_sel = match library_owner {
                v2::PlayerRef::AnyOpponent => {
                    if player != v2::PlayerRef::You {
                        return Err(LoweringError::Unsupported("v2:player-mutation:wave3"));
                    }
                    let opp_slot = ctx.alloc_binding()?;
                    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: ps.clone(),
                        domain: PromptDomain::player(true),
                        category: ChoiceCategory::Generic,
                        bind_to: opp_slot,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    })));
                    PlayerSelector::Bound(opp_slot)
                }
                v2::PlayerRef::AnyPlayer => {
                    if player != v2::PlayerRef::You {
                        return Err(LoweringError::Unsupported("v2:player-mutation:wave3"));
                    }
                    let p_slot = ctx.alloc_binding()?;
                    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: ps.clone(),
                        domain: PromptDomain::player(false),
                        category: ChoiceCategory::Generic,
                        bind_to: p_slot,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    })));
                    PlayerSelector::Bound(p_slot)
                }
                other => atoms::lower_player_ref(*other, acc, ctx)?,
            };
            let drawn_bind = ctx.alloc_binding()?;
            acc.push(Instruction::DrawCards(Box::new(
                spellwake_engine::toolbox::DrawCardsSpec {
                    players: ps,
                    amount,
                    library_owner: Some(lib_owner_sel),
                    bind_drawn: Some(drawn_bind),
                },
            )));
            ctx.last_moved_binding = Some(drawn_bind);
            Ok(())
        }
        v2::PlayerMutation::IncreaseSpeed(amount) => {
            require_instant_duration(duration, "v2:increase-speed-duration")?;
            let v2::ValueExpr::Const(n) = amount else {
                return Err(LoweringError::Unsupported("v2:player-mutation:wave3"));
            };
            if *n <= 0 || *n > 4 {
                return Err(LoweringError::Unsupported("v2:player-mutation:wave3"));
            }
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            for _ in 0..*n {
                acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    ps.clone(),
                    EnginePlayerMutation::Designation(PlayerDesignationOp::IncreaseSpeed),
                ))));
            }
            Ok(())
        }
        v2::PlayerMutation::ChooseFilteredCardName { filter } => {
            require_instant_duration(duration, "v2:choose-filtered-card-name-duration")?;
            let domain = lower_name_filter(filter, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps,
                domain,
                category: ChoiceCategory::Generic,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            ctx.bindings.last_chosen_card_name_binding = Some(bind_to);
            Ok(())
        }
        v2::PlayerMutation::LoseFinger => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps,
                domain: PromptDomain::text(
                    "Choose a finger you lose until this permanent leaves the battlefield",
                ),
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            Ok(())
        }
        v2::PlayerMutation::AddTapSymbols(count) => {
            require_instant_duration(duration, "v2:add-tap-symbols-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::AddTapSymbols(*count),
            ))));
            Ok(())
        }
        v2::PlayerMutation::StealPhaseNextTurn { target_player } => {
            require_instant_duration(duration, "v2:steal-phase-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let victim = atoms::lower_player_ref(*target_player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::StealPhaseNextTurn {
                    target_player: Box::new(victim),
                    phase_binding: None,
                },
            ))));
            Ok(())
        }
        v2::PlayerMutation::ChooseRandomCardName { filter } => {
            require_instant_duration(duration, "v2:choose-random-card-name-duration")?;
            let nonland_only = (filter.forbidden_types.0 & ast::CardTypeMask::LAND.0) != 0
                || (!filter.all_types.is_empty()
                    && (filter.all_types.0 & ast::CardTypeMask::LAND.0) == 0);
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::ChooseRandomCardName {
                    nonland_only,
                    bind_to,
                },
            ))));
            ctx.bindings.last_random_card_name_binding = Some(bind_to);
            Ok(())
        }
        v2::PlayerMutation::TurnedToStone => {
            let dur = atoms::lower_duration(duration)?;
            let players = atoms::lower_affected_players(player, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::TurnedToStone { players },
                    dur,
                ),
            )));
            Ok(())
        }
        v2::PlayerMutation::PlaneswalkTo { .. }
        | v2::PlayerMutation::TriggerChaosOn { .. }
        | v2::PlayerMutation::ChooseAdditionalMode => {
            Err(LoweringError::Unsupported("v2:player-mutation:wave3"))
        }
    }
}

pub(crate) fn merge_scoped_duration<'a>(
    outer: &'a v2::Duration,
    inner: &'a v2::Duration,
) -> LowerResult<&'a v2::Duration> {
    if matches!(inner, v2::Duration::Instant | v2::Duration::Permanent)
        || inner == outer
        || (matches!(
            inner,
            v2::Duration::UntilEndOfTurn
                | v2::Duration::UntilEndOfCombat
                | v2::Duration::DuringThatCombat
                | v2::Duration::DuringNextCombatOf(_)
                | v2::Duration::UntilEndOfThatTurn
        ) && matches!(
            outer,
            v2::Duration::UntilEndOfCombat
                | v2::Duration::UntilYourNextTurn
                | v2::Duration::UntilYourNextEndStep
                | v2::Duration::UntilYourNextUpkeep
                | v2::Duration::UntilEndOfNextTurn
                | v2::Duration::UntilEndOfPlayersNextTurn(_)
                | v2::Duration::UntilNextTurnOf(_)
                | v2::Duration::UntilPlayersNextEndStep(_)
                | v2::Duration::DuringNextTurnOf(_)
                | v2::Duration::ForAsLongAs(_)
                | v2::Duration::ForAsLongAsExiled
                | v2::Duration::DuringAnyTurnWhenCondition(_)
                | v2::Duration::UntilAPlayerPlaneswalks
        ))
        || (matches!(outer, v2::Duration::UntilEndOfTurn)
            && matches!(inner, v2::Duration::WhileRemainsOnTopOfLibrary(_)))
        || (matches!(outer, v2::Duration::ForAsLongAs(_))
            && matches!(
                inner,
                v2::Duration::UntilYourNextTurn
                    | v2::Duration::UntilYourNextEndStep
                    | v2::Duration::UntilYourNextUpkeep
                    | v2::Duration::UntilEndOfNextTurn
                    | v2::Duration::UntilSourceLeaves
            ))
        || (matches!(outer, v2::Duration::UntilEndOfNextTurn)
            && matches!(inner, v2::Duration::UntilYourNextTurn))
    {
        Ok(outer)
    } else {
        Err(LoweringError::Unsupported("v2:scoped-duration-conflict"))
    }
}

/// Lower multi-player `Effect::SecretlyChoose` (e.g. Menacing Ogre, Wheel of Misfortune) into
/// [`PlayerKeywordAction::SecretChoice`].
pub(crate) fn try_lower_multiplayer_secret_choice(
    chooser: v2::PlayerRef,
    kind: &v2::ChoiceKind,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if !matches!(
        chooser,
        v2::PlayerRef::EachPlayer | v2::PlayerRef::EachOpponent | v2::PlayerRef::EachOtherPlayer
    ) {
        return Ok(false);
    }
    let min = match kind {
        v2::ChoiceKind::ChooseCharacteristic(v2::CharacteristicKind::Number) => 0u16,
        v2::ChoiceKind::ChooseCharacteristic(v2::CharacteristicKind::NumberAtLeast(n)) => {
            u16::from(*n)
        }
        _ => return Ok(false),
    };
    let players = atoms::lower_player_ref(chooser, acc, ctx)?;
    acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
        players,
        EnginePlayerMutation::KeywordAction(
            spellwake_engine::toolbox::PlayerKeywordAction::SecretChoice {
                domain: spellwake_engine::toolbox::SecretChoiceDomain::Number { min },
                include_target_player: false,
            },
        ),
    ))));
    ctx.bindings.has_secret_number_choice = true;
    Ok(true)
}

/// Lower a life-bidding auction prefix (Pain's Reward, Mages' Contest, Illicit Auction) ending
/// in `Effect::BiddingAction(BiddingActionKind::EndIfHighBidStands)`.
/// Lower `[DealDamage { source: SelfObject, target, amount }, ReplacePrevious([Optional { actor: ThatPlayer, body: [PromptChoice(ChooseObject(filter)), DealDamage { source: SelfObject, target: It, amount }] }])]`
/// (CR 608.2d / 614.9, e.g. Flaming Gambit): the targeted player or targeted planeswalker's
/// controller may choose a matching creature they control to receive the damage instead.
fn try_lower_damage_redirect_sequence(
    effects: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    if acc.target_set {
        return Ok(None);
    }
    let [
        v2::Effect::DealDamage {
            source: v2::SubjectRef::SelfObject,
            amount,
            divided_by: None,
            ..
        },
        v2::Effect::ReplacePrevious(repl_body),
        ..,
    ] = effects
    else {
        return Ok(None);
    };
    let [
        v2::Effect::Optional {
            actor: v2::PlayerRef::ThatPlayer,
            body: opt_body,
        },
    ] = repl_body.as_slice()
    else {
        return Ok(None);
    };
    let [
        v2::Effect::PromptChoice {
            chooser: v2::PlayerRef::ThatPlayer,
            kind: v2::ChoiceKind::ChooseObject(v2::SubjectRef::Group(choose_filter)),
        },
        v2::Effect::DealDamage {
            source: v2::SubjectRef::SelfObject,
            target: v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
            amount: repl_amount,
            divided_by: None,
        },
    ] = opt_body.as_slice()
    else {
        return Ok(None);
    };
    if repl_amount != amount
        || !matches!(
            choose_filter.controller,
            Some(ast::ControllerRelation::ThatPlayer)
        )
    {
        return Ok(None);
    }

    let mut orig_acc = BodyAcc::new();
    super::effect::lower_effects_into(&effects[0..1], &mut orig_acc, ctx)?;
    if !orig_acc.target_set || orig_acc.instructions.len() != 1 {
        return Ok(None);
    }
    let Instruction::DealDamage(ref orig_spec) = orig_acc.instructions[0] else {
        return Ok(None);
    };
    let repl_damage_source = orig_spec.source.clone();
    let repl_damage_amount = orig_spec.amount.clone();

    let mut stripped_filter = choose_filter.clone();
    stripped_filter.controller = None;
    let redirect_filter = filter::lower_object_filter(&stripped_filter, ctx)?;

    let chooser = match &orig_acc.target {
        BodyTarget::MultiTarget(spec) if spec.slots.len() == 1 => {
            PlayerSelector::Bound(spec.slots[0].bind_to)
        }
        _ => PlayerSelector::Resolving(ResolvingPlayer::TargetController),
    };
    acc.target = orig_acc.target;
    acc.target_set = true;
    let candidates = ObjectQuery::zone(
        QueryZone::BattlefieldControlledBy(Box::new(chooser.clone())),
        redirect_filter,
    );
    let chosen_slot = ctx.alloc_binding()?;
    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser,
        domain: PromptDomain::Objects {
            query: candidates,
            min: Box::new(EngineValueExpr::literal(0)),
            max: Box::new(EngineValueExpr::literal(1)),
            constraint: None,
            max_total_power: None,
            min_total_power: None,
            hidden: false,
            append_bindings: false,
        },
        category: ChoiceCategory::Generic,
        bind_to: chosen_slot,
        bind_unchosen: None,
        tag_partition: None,
        auto_resolve_trivial: true,
        option_branches: Vec::new(),
    })));
    let branch_idx = acc.instructions.len();
    acc.push(Instruction::BranchCondition {
        condition: Box::new(EngineConditionExpr::NonEmpty(Box::new(ObjectQuery::Bound(
            chosen_slot,
        )))),
        destination: 0,
    });
    acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::new(
        repl_damage_source,
        spellwake_engine::toolbox::DamageTargetQuery::Objects(ObjectQuery::Bound(chosen_slot)),
        repl_damage_amount,
    ))));
    let jump_idx = acc.instructions.len();
    acc.push(Instruction::Jump { destination: 0 });
    let else_idx = acc.instructions.len();
    if let Some(Instruction::BranchCondition { destination, .. }) =
        acc.instructions.get_mut(branch_idx)
    {
        *destination = else_idx;
    }
    acc.instructions.extend(orig_acc.instructions);
    let end_idx = acc.instructions.len();
    if let Some(Instruction::Jump { destination }) = acc.instructions.get_mut(jump_idx) {
        *destination = end_idx;
    }
    Ok(Some(2))
}

pub(crate) fn try_lower_bidding_sequence(
    effects: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    if let Some(consumed) = try_lower_damage_redirect_sequence(effects, acc, ctx)? {
        return Ok(Some(consumed));
    }
    // Non-secret per-player option choice + `ForEach(PlayerWhoChoseOption(label))` clauses
    // (Master of Ceremonies, Seize the Spotlight): fuse into `ForEachPlayer(chooser, [PromptChoice(Options { option_branches })])`.
    if let Some(v2::Effect::MutatePlayer {
        player:
            chooser @ (v2::PlayerRef::EachOpponent
            | v2::PlayerRef::EachPlayer
            | v2::PlayerRef::EachOtherPlayer),
        mutation:
            v2::PlayerMutation::ChooseFromNamedOptions {
                options,
                secret: false,
                unique_not_chosen: false,
            },
        duration: v2::Duration::Instant,
    }) = effects.first()
        && !options.is_empty()
        && options.len() <= usize::from(u8::MAX)
        && matches!(
            effects.get(1),
            Some(v2::Effect::ForEach {
                over: v2::ForEachDomain::PlayerWhoChoseOption(_),
                ..
            })
        )
    {
        let mut branch_effects: Vec<Vec<v2::Effect>> = vec![Vec::new(); options.len()];
        let mut consumed = 1usize;
        let mut last_opt_idx: Option<usize> = None;
        while let Some(eff) = effects.get(consumed) {
            match eff {
                v2::Effect::ForEach {
                    over: v2::ForEachDomain::PlayerWhoChoseOption(label),
                    body,
                } => {
                    let Some(idx) = options
                        .iter()
                        .position(|o| o.eq_ignore_ascii_case(label.as_str()))
                    else {
                        break;
                    };
                    branch_effects[idx].extend(body.iter().cloned());
                    last_opt_idx = Some(idx);
                    consumed += 1;
                }
                v2::Effect::MutateObject {
                    subject:
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::ThoseCreatures
                            | v2::AnaphoraRef::Them
                            | v2::AnaphoraRef::It,
                        ),
                    ..
                } if last_opt_idx.is_some() => {
                    if let Some(idx) = last_opt_idx {
                        branch_effects[idx].push(eff.clone());
                    }
                    consumed += 1;
                }
                _ => break,
            }
        }
        if consumed > 1 {
            let players = atoms::lower_player_ref(*chooser, acc, ctx)?;
            let prev_loop = ctx.in_loop_player;
            ctx.in_loop_player = true;
            let mut option_branches = Vec::with_capacity(options.len());
            let lower_res = (|| -> LowerResult<()> {
                for body in &branch_effects {
                    let mut sub_acc = BodyAcc::new();
                    effect::lower_effects_into(body, &mut sub_acc, ctx)?;
                    option_branches.push(sub_acc.into_body()?);
                }
                Ok(())
            })();
            ctx.in_loop_player = prev_loop;
            lower_res?;

            let bind_to = ctx.alloc_binding()?;
            let mut loop_acc = BodyAcc::new();
            loop_acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Bound(BindingId::LOOP_PLAYER),
                domain: PromptDomain::Options {
                    labels: options.clone(),
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                    secret: false,
                    exclude_used_on_source: false,
                    dynamic_count: None,
                },
                category: ChoiceCategory::Generic,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches,
            })));
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(players),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(loop_acc.into_body()?),
            });
            return Ok(Some(consumed));
        }
    }

    // Prisoner's Dilemma: `ChooseFromNamedOptions(secret) + RevealChoicesSimultaneously +
    // if each opponent chose A { deal X to them } if each opponent chose B { deal Y to them }
    // otherwise { deal Z to each opponent who chose A }`.
    if let [
        first @ v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::ChooseFromNamedOptions { secret: true, .. },
            ..
        },
        second @ v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::RevealChoicesSimultaneously),
            ..
        },
        v2::Effect::BranchCondition {
            condition: c1 @ v2::ConditionExpr::EachOpponentChoseOption(_),
            then_body: b1,
            else_body: e1,
        },
        v2::Effect::BranchCondition {
            condition: c2 @ v2::ConditionExpr::EachOpponentChoseOption(_),
            then_body: b2,
            else_body: e2,
        },
        v2::Effect::IfPrevious {
            succeeded: false,
            body: b3,
        },
        ..,
    ] = effects
        && e1.is_empty()
        && e2.is_empty()
    {
        let rewrite_them = |body: &[v2::Effect]| -> Vec<v2::Effect> {
            body.iter()
                .map(|eff| match eff {
                    v2::Effect::DealDamage {
                        source,
                        target: v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them),
                        amount,
                        divided_by,
                    } => v2::Effect::DealDamage {
                        source: source.clone(),
                        target: v2::SubjectRef::Player(v2::PlayerRef::EachOpponent),
                        amount: amount.clone(),
                        divided_by: *divided_by,
                    },
                    other => other.clone(),
                })
                .collect()
        };
        let nested = v2::Effect::BranchCondition {
            condition: c1.clone(),
            then_body: rewrite_them(b1),
            else_body: vec![v2::Effect::BranchCondition {
                condition: c2.clone(),
                then_body: rewrite_them(b2),
                else_body: b3.clone(),
            }],
        };
        effect::lower_effects_into(&[first.clone(), second.clone(), nested], acc, ctx)?;
        return Ok(Some(5));
    }
    if let [
        v2::Effect::Optional {
            actor: v2::PlayerRef::UnGamePlayer { .. },
            body,
        },
        v2::Effect::BiddingAction(v2::BiddingActionKind::Start { initial_bid, .. }),
        ..,
    ] = effects
        && let [
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::UnGamePlayer { .. },
                mutation:
                    v2::PlayerMutation::BidLife {
                        target: None,
                        initial_any_number,
                    },
                ..
            },
        ] = body.as_slice()
    {
        ctx.require_tabletop_honor_system()?;
        acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
            PlayerSelector::TabletopUnGamePlayers,
            EnginePlayerMutation::KeywordAction(
                spellwake_engine::toolbox::PlayerKeywordAction::BidLife {
                    initial_bid: *initial_bid,
                    any_initial: *initial_any_number,
                    include_target_controller: false,
                },
            ),
        ))));
        ctx.last_player_target = Some(ResolvingPlayer::ChosenPlayer);
        return Ok(Some(2));
    }
    let Some(end_idx) = effects.iter().take(5).position(|e| {
        matches!(
            e,
            v2::Effect::BiddingAction(v2::BiddingActionKind::EndIfHighBidStands)
        )
    }) else {
        return Ok(None);
    };
    let mut each_player = false;
    let mut any_initial = false;
    let mut initial_bid: u16 = 0;
    let mut target_subj: Option<&v2::SubjectRef> = None;
    let mut include_target_controller = false;
    let mut saw_bid = false;
    for eff in &effects[..end_idx] {
        match eff {
            v2::Effect::Optional { actor, body }
                if matches!(
                    body.as_slice(),
                    [v2::Effect::MutatePlayer {
                        mutation: v2::PlayerMutation::BidLife { .. },
                        ..
                    }]
                ) =>
            {
                saw_bid = true;
                if matches!(actor, v2::PlayerRef::EachPlayer) {
                    each_player = true;
                }
                if let [
                    v2::Effect::MutatePlayer {
                        mutation:
                            v2::PlayerMutation::BidLife {
                                target,
                                initial_any_number,
                            },
                        ..
                    },
                ] = body.as_slice()
                {
                    if *initial_any_number {
                        any_initial = true;
                    }
                    if let Some(t) = target.as_deref() {
                        target_subj = Some(t);
                    }
                }
            }
            v2::Effect::MutatePlayer {
                player,
                mutation:
                    v2::PlayerMutation::BidLife {
                        target,
                        initial_any_number,
                    },
                ..
            } => {
                saw_bid = true;
                if matches!(player, v2::PlayerRef::EachPlayer) {
                    each_player = true;
                }
                if *initial_any_number {
                    any_initial = true;
                }
                if let Some(t) = target.as_deref() {
                    target_subj = Some(t);
                    if !each_player {
                        include_target_controller = true;
                    }
                }
            }
            v2::Effect::BiddingAction(v2::BiddingActionKind::Start {
                initial_bid: start, ..
            }) => {
                initial_bid = *start;
            }
            v2::Effect::StartingWith { body, .. }
                if matches!(
                    body.as_slice(),
                    [v2::Effect::Optional { body: inner, .. }]
                        if matches!(
                            inner.as_slice(),
                            [v2::Effect::BiddingAction(v2::BiddingActionKind::TopHighBid { .. })]
                        )
                ) => {}
            _ => return Ok(None),
        }
    }
    if !saw_bid {
        return Ok(None);
    }
    if let Some(subj) = target_subj {
        let _ = atoms::lower_subject_to_query(subj, acc, ctx)?;
    }
    let bidders = if each_player {
        PlayerSelector::Group(AffectedPlayers::EachPlayer)
    } else {
        PlayerSelector::Resolving(ResolvingPlayer::Controller)
    };
    acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
        bidders,
        EnginePlayerMutation::KeywordAction(
            spellwake_engine::toolbox::PlayerKeywordAction::BidLife {
                initial_bid,
                any_initial,
                include_target_controller,
            },
        ),
    ))));
    Ok(Some(end_idx + 1))
}

/// Lower `PlayerMutation::GrantPlayPermission` with explicit `any_color` / `any_type` mana spending flags.
#[allow(clippy::too_many_arguments)]
pub(crate) fn lower_grant_play_permission(
    player: v2::PlayerRef,
    cast_only: bool,
    subject: &v2::SubjectRef,
    free: bool,
    any_color: bool,
    any_type: bool,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let ps = atoms::lower_player_ref(player, acc, ctx)?;
    // Co-op PvE Boss play-a-card effect (`Savanti Romero, Temporal Rogue`:
    // "the bosses play a card"): cast/play the top card of the Boss deck without paying its mana cost.
    if player == v2::PlayerRef::ChallengeDeck(v2::ChallengeDeckPlayer::Bosses)
        && let v2::SubjectRef::Group(f) | v2::SubjectRef::Counted { filter: f, .. } = subject
        && f.any_card
        && f.zones.is_empty()
        && f.all_types.is_empty()
        && f.any_types.is_empty()
    {
        acc.push(Instruction::StackOp(Box::new(StackOpSpec::immediate_cast(
            ImmediateCastSpec {
                query: ObjectQuery::ZoneScan {
                    zone: QueryZone::Library(Box::new(ps.clone())),
                    filter: Box::new(EngineObjectFilter::any()),
                    slice: spellwake_engine::toolbox::QuerySlice::Top(Box::new(
                        EngineValueExpr::literal(RulesInteger::from(1)),
                    )),
                },
                caster: ps,
                optional: false,
                without_paying_mana_cost: true,
                allow_lands: !cast_only,
                extra_mana_cost: None,
                cost_reduction: None,
                copy_card: false,
                pay_life_equal_to_mv: false,
                pay_suspend_cost: false,
                exile_if_would_go_to_graveyard: false,
                bind_succeeded: None,
                land_mana_abilities_only: false,
                bind_cast_as_spell: None,
                face_down_creature: false,
                bonus_max_modes: 0,
                allow_multiple: false,
                required_mana_value: None,
            },
        ))));
        return Ok(());
    }
    if *duration == v2::Duration::Instant
        && !any_color
        && let v2::SubjectRef::Counted {
            filter: cnt_flt,
            count,
        } = subject
        && (count.any_number || count.up_to)
        && cnt_flt
            .predicates
            .iter()
            .any(|p| matches!(p, v2::FilterPredicate::AmongPriorCards))
        && cnt_flt.zones.is_empty()
        && let Some(total_mv_limit) = cnt_flt.stat_bounds.iter().find_map(|sb| {
            (sb.total && sb.stat == ast::StatKind::ManaValue && sb.op == ast::CompareOp::Le)
                .then(|| value::lower_value_const(&sb.value).and_then(|n| u16::try_from(n).ok()))
                .flatten()
        })
    {
        let mut cleaned = cnt_flt.as_ref().clone();
        cleaned
            .predicates
            .retain(|p| !matches!(p, v2::FilterPredicate::AmongPriorCards));
        if cast_only || cleaned.any_spell {
            cleaned.forbidden_types.0 |= ast::CardTypeMask::LAND.0;
        }
        let base_pool = if let Some(slot) = ctx.last_moved_binding {
            ObjectQuery::Bound(slot)
        } else {
            ObjectQuery::LastMoved
        };
        let ef = filter::lower_object_filter(&cleaned, ctx)?;
        let pool_query = ObjectQuery::Filtered {
            source: Box::new(base_pool),
            filter: Box::new(ef),
        };
        let max_expr = if count.any_number {
            EngineValueExpr::QueryCount(Box::new(pool_query.clone()))
        } else if let Some(n) = value::lower_value_const(&count.count).filter(|&v| v >= 1) {
            EngineValueExpr::literal(RulesInteger::from(i64::from(n)))
        } else {
            EngineValueExpr::QueryCount(Box::new(pool_query.clone()))
        };
        let chosen_slot = ctx.alloc_binding()?;
        let item_slot = ctx.alloc_binding()?;
        acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
            chooser: ps.clone(),
            domain: PromptDomain::Objects {
                query: pool_query,
                min: Box::new(EngineValueExpr::literal(RulesInteger::from(0))),
                max: Box::new(max_expr),
                constraint: Some(
                    spellwake_engine::toolbox::SelectionConstraint::MaxTotalManaValue(
                        total_mv_limit,
                    ),
                ),
                max_total_power: None,
                min_total_power: None,
                hidden: false,
                append_bindings: false,
            },
            category: ChoiceCategory::Generic,
            bind_to: chosen_slot,
            bind_unchosen: None,
            tag_partition: None,
            auto_resolve_trivial: false,
            option_branches: Vec::new(),
        })));
        let cast_ins =
            Instruction::StackOp(Box::new(StackOpSpec::immediate_cast(ImmediateCastSpec {
                query: ObjectQuery::Bound(item_slot),
                caster: ps,
                optional: false,
                without_paying_mana_cost: free,
                allow_lands: !cast_only,
                extra_mana_cost: None,
                cost_reduction: None,
                copy_card: false,
                pay_life_equal_to_mv: false,
                pay_suspend_cost: false,
                exile_if_would_go_to_graveyard: false,
                bind_succeeded: None,
                land_mana_abilities_only: false,
                bind_cast_as_spell: None,
                face_down_creature: false,
                bonus_max_modes: 0,
                allow_multiple: false,
                required_mana_value: None,
            })));
        acc.push(Instruction::ForEach {
            query: Box::new(ObjectQuery::Bound(chosen_slot)),
            bind_item: item_slot,
            body: Box::new(ExecutableBody::new(BodyTarget::None, vec![cast_ins])),
        });
        ctx.cast_spell_in_body = true;
        return Ok(());
    }
    if *duration == v2::Duration::Instant
        && !any_color
        && let Some((exile_query, max_n, up_to)) =
            try_lower_exile_among_prior_cast_subject(subject, cast_only, acc, ctx)?
    {
        if max_n == 1 && !up_to {
            acc.push(Instruction::StackOp(Box::new(StackOpSpec::immediate_cast(
                ImmediateCastSpec {
                    query: exile_query,
                    caster: ps,
                    optional: false,
                    without_paying_mana_cost: free,
                    allow_lands: !cast_only,
                    extra_mana_cost: None,
                    cost_reduction: None,
                    copy_card: false,
                    pay_life_equal_to_mv: false,
                    pay_suspend_cost: false,
                    exile_if_would_go_to_graveyard: false,
                    bind_succeeded: None,
                    land_mana_abilities_only: false,
                    bind_cast_as_spell: None,
                    face_down_creature: false,
                    bonus_max_modes: 0,
                    allow_multiple: false,
                    required_mana_value: None,
                },
            ))));
        } else {
            let chosen_slot = ctx.alloc_binding()?;
            let item_slot = ctx.alloc_binding()?;
            let min_v = if up_to { 0 } else { max_n };
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps.clone(),
                domain: PromptDomain::Objects {
                    query: exile_query,
                    min: Box::new(EngineValueExpr::literal(RulesInteger::from(min_v))),
                    max: Box::new(EngineValueExpr::literal(RulesInteger::from(max_n))),
                    constraint: None,
                    max_total_power: None,
                    min_total_power: None,
                    hidden: false,
                    append_bindings: false,
                },
                category: ChoiceCategory::Generic,
                bind_to: chosen_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            let cast_ins =
                Instruction::StackOp(Box::new(StackOpSpec::immediate_cast(ImmediateCastSpec {
                    query: ObjectQuery::Bound(item_slot),
                    caster: ps,
                    optional: false,
                    without_paying_mana_cost: free,
                    allow_lands: !cast_only,
                    extra_mana_cost: None,
                    cost_reduction: None,
                    copy_card: false,
                    pay_life_equal_to_mv: false,
                    pay_suspend_cost: false,
                    exile_if_would_go_to_graveyard: false,
                    bind_succeeded: None,
                    land_mana_abilities_only: false,
                    bind_cast_as_spell: None,
                    face_down_creature: false,
                    bonus_max_modes: 0,
                    allow_multiple: false,
                    required_mana_value: None,
                })));
            acc.push(Instruction::ForEach {
                query: Box::new(ObjectQuery::Bound(chosen_slot)),
                bind_item: item_slot,
                body: Box::new(ExecutableBody::new(BodyTarget::None, vec![cast_ins])),
            });
        }
        ctx.cast_spell_in_body = true;
        return Ok(());
    }
    let (query, _max_plays_limit) = if let v2::SubjectRef::OneOfThem(val_expr) = subject {
        let limit = value::lower_value_const(val_expr)
            .and_then(|n| u8::try_from(n).ok())
            .filter(|&k| k >= 1)
            .ok_or(LoweringError::Unsupported("v2:subject:one-of-them"))?;
        let pool_q = if let Some(slot) = ctx.resolve_one_of_them_binding() {
            ObjectQuery::Bound(slot)
        } else if let Some(slot) = ctx.last_moved_binding {
            ObjectQuery::Bound(slot)
        } else if ctx.link_exiles_to_source {
            ObjectQuery::LinkedExile { group: None }
        } else if ctx.bindings.has_created_tokens
            || acc
                .instructions
                .iter()
                .any(|ins| matches!(ins, Instruction::CreateTokens { .. }))
        {
            ObjectQuery::CreatedTokens
        } else if let Some(ref cond_q) = ctx.condition_subject_query {
            cond_q.clone()
        } else {
            return Err(LoweringError::Unsupported("v2:subject:one-of-them"));
        };
        (pool_q, Some(limit))
    } else if matches!(duration, v2::Duration::ForAsLongAsExiled)
        && !ctx.has_object_target
        && ctx.in_loop_object.is_none()
        && matches!(
            subject,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ThatSpell
                    | v2::AnaphoraRef::It
                    | v2::AnaphoraRef::Them
                    | v2::AnaphoraRef::ThoseCards
                    | v2::AnaphoraRef::ExiledObject
            )
        )
        && let Some(pool) = ctx.last_exiled_pool_binding
    {
        (ObjectQuery::Bound(pool), None)
    } else {
        (lower_grant_play_subject_query(subject, acc, ctx)?, None)
    };
    if *duration == v2::Duration::Instant && !any_color {
        let mut cast_query = query;
        let mut copy_card = false;
        // CR 707.12: When a preceding `CopyObject` targeted an exiled card (e.g. Spellweaver Helix:
        // "copy the other [imprinted card]. If you do, you may cast the copy without paying its mana cost"),
        // replace the permanent-token `CreateCopy` + `ImmediateCast(CreatedTokens)` pair with a true
        // card-copy cast (`ImmediateCast { query: LastMoved, copy_card: true }`).
        if matches!(cast_query, ObjectQuery::CreatedTokens)
            && acc.instructions.len() >= 2
            && let Some(copy_source) = match acc.instructions.last() {
                Some(Instruction::MutateObject(m))
                    if matches!(m.source, ObjectQuery::LastMoved | ObjectQuery::Bound(_))
                        && matches!(
                            m.op,
                            EngineObjectMutation::TokenAttach(
                                spellwake_engine::toolbox::TokenAttachOp::CreateCopy(_)
                            )
                        ) =>
                {
                    Some(m.source.clone())
                }
                _ => None,
            }
            && {
                let mut prev_idx = acc.instructions.len() - 2;
                if matches!(
                    &acc.instructions[prev_idx],
                    Instruction::BranchCondition { .. }
                ) && prev_idx > 0
                {
                    prev_idx -= 1;
                }
                matches!(
                    &acc.instructions[prev_idx],
                    Instruction::ZoneOp(z)
                        if matches!(z.destination, EngineZoneDest::Exile { .. })
                            || matches!(&z.source, ObjectQuery::LinkedExile { .. })
                            || matches!(
                                &z.source,
                                ObjectQuery::Filtered { source, .. }
                                    if matches!(source.as_ref(), ObjectQuery::LinkedExile { .. })
                            )
                )
            }
        {
            acc.instructions.pop();
            cast_query = copy_source;
            copy_card = true;
        }
        let cast_queries = match cast_query {
            ObjectQuery::Union(parts) if parts.len() >= 2 && !copy_card => parts,
            other => vec![other],
        };
        let any_or_up_to = matches!(
            subject,
            v2::SubjectRef::Counted { count, .. } if count.any_number || count.up_to
        );
        let allow_multiple = matches!(
            subject,
            v2::SubjectRef::Counted { count, .. } if count.any_number
        ) || matches!(
            subject,
            v2::SubjectRef::All(_)
                | v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::OtherPile
                        | v2::AnaphoraRef::TheRest
                        | v2::AnaphoraRef::Them
                        | v2::AnaphoraRef::ThoseCards
                        | v2::AnaphoraRef::TheCopies
                )
        );
        let ok_slot = ctx.alloc_binding().ok();
        for q in cast_queries {
            acc.push(Instruction::StackOp(Box::new(StackOpSpec::immediate_cast(
                ImmediateCastSpec {
                    query: q,
                    caster: ps.clone(),
                    optional: any_or_up_to,
                    without_paying_mana_cost: free,
                    allow_lands: !cast_only,
                    extra_mana_cost: None,
                    cost_reduction: None,
                    copy_card,
                    pay_life_equal_to_mv: false,
                    pay_suspend_cost: false,
                    exile_if_would_go_to_graveyard: false,
                    bind_succeeded: ok_slot,
                    land_mana_abilities_only: false,
                    bind_cast_as_spell: None,
                    face_down_creature: false,
                    bonus_max_modes: 0,
                    allow_multiple,
                    required_mana_value: None,
                },
            ))));
        }
        if let Some(slot) = ok_slot {
            ctx.last_succeeded_binding = Some(slot);
        }
        ctx.cast_spell_in_body = true;
        if ctx.last_unchosen_binding.is_none() && ctx.last_moved_binding.is_some() {
            ctx.last_unchosen_binding = ctx.last_moved_binding;
        }
        return Ok(());
    }
    let impulse = atoms::lower_impulse_duration_with_ctx(duration, ctx)?;
    let owner_only = matches!(
        player,
        v2::PlayerRef::EachPlayer
            | v2::PlayerRef::AnyPlayer
            | v2::PlayerRef::EachOpponent
            | v2::PlayerRef::EachOtherPlayer
            | v2::PlayerRef::EachOtherOpponent
            | v2::PlayerRef::AnyOpponent
    ) && matches!(
        subject,
        v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)
            if matches!(
                f.owner,
                Some(
                    ast::ControllerRelation::ThatPlayer
                        | ast::ControllerRelation::OwnerThatPlayer
                )
            ) || f.flags.contains(v2::FilterFlags::EXILED_BY_ACTING_PLAYER)
    );
    let spec = ApplyContinuousSpec::impulse_play_permission(
        query, ps, impulse, cast_only, free, any_color,
    )
    .with_any_type(any_type)
    .with_owner_only(owner_only);
    acc.push(Instruction::ApplyContinuous(Box::new(spec)));
    Ok(())
}

fn try_lower_exile_among_prior_cast_subject(
    subject: &v2::SubjectRef,
    cast_only: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<(ObjectQuery, i64, bool)>> {
    let (outer_flt, max_n, up_to) = match subject {
        v2::SubjectRef::Group(f) => (f.as_ref(), 1i64, false),
        v2::SubjectRef::Counted { filter, count } if !count.any_number => {
            let Some(n) = value::lower_value_const(&count.count).filter(|&v| v >= 1) else {
                return Ok(None);
            };
            (filter.as_ref(), i64::from(n), count.up_to)
        }
        _ => return Ok(None),
    };
    if !outer_flt.zones.is_empty()
        || !outer_flt.all_types.is_empty()
        || !outer_flt.any_types.is_empty()
        || !outer_flt.forbidden_types.is_empty()
        || !outer_flt.required_supertypes.is_empty()
        || !outer_flt.forbidden_supertypes.is_empty()
        || !outer_flt.subtypes.is_empty()
        || !outer_flt.forbidden_subtypes.is_empty()
        || !outer_flt.any_colors.is_empty()
        || !outer_flt.forbidden_colors.is_empty()
        || outer_flt.color_arity.is_some()
        || outer_flt.controller.is_some()
        || outer_flt.owner.is_some()
        || outer_flt.combat.is_some()
        || outer_flt.tapped.is_some()
        || outer_flt.token.is_some()
        || !outer_flt.required_keywords.is_empty()
        || !outer_flt.forbidden_keywords.is_empty()
        || !outer_flt.stat_bounds.is_empty()
        || !outer_flt.flags.is_empty()
    {
        return Ok(None);
    }
    let mut has_among_prior = false;
    let mut inner_opt: Option<&v2::ObjectFilter> = None;
    for pred in &outer_flt.predicates {
        match pred {
            v2::FilterPredicate::AmongPriorCards => has_among_prior = true,
            v2::FilterPredicate::AnyOf(alts) if alts.len() == 1 && inner_opt.is_none() => {
                inner_opt = Some(&alts[0]);
            }
            _ => return Ok(None),
        }
    }
    let (true, Some(inner)) = (has_among_prior, inner_opt) else {
        return Ok(None);
    };
    let [zone_ref] = inner.zones.as_slice() else {
        return Ok(None);
    };
    if zone_ref.zone != v2::ZoneKind::Exile {
        return Ok(None);
    }
    let mut cleaned = inner.clone();
    cleaned.zones.clear();
    if cast_only || outer_flt.any_spell {
        cleaned.forbidden_types.0 |= ast::CardTypeMask::LAND.0;
    }
    effect::register_filter_player_targets(&cleaned, acc, ctx)?;
    let ef = filter::lower_object_filter(&cleaned, ctx)?;
    Ok(Some((
        ObjectQuery::zone(QueryZone::Exile, ef),
        max_n,
        up_to,
    )))
}

fn lower_grant_play_subject_query(
    subject: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ObjectQuery> {
    if let v2::SubjectRef::Compound(parts) = subject
        && parts.len() >= 2
        && parts
            .iter()
            .all(|p| matches!(p, v2::SubjectRef::TargetObject { .. }))
    {
        let trailing_filter = parts.last().and_then(|p| match p {
            v2::SubjectRef::TargetObject { filter, .. } => Some(filter),
            _ => None,
        });
        let mut qs = Vec::with_capacity(parts.len());
        let mut last_slot = None;
        for part in parts {
            let patched;
            let effective_part = match (part, trailing_filter) {
                (
                    v2::SubjectRef::TargetObject {
                        filter,
                        count,
                        another,
                    },
                    Some(tf),
                ) if (filter.zones.is_empty() && !tf.zones.is_empty())
                    || (filter.stat_bounds.is_empty() && !tf.stat_bounds.is_empty()) =>
                {
                    let mut f = filter.clone();
                    if f.zones.is_empty() {
                        f.zones.clone_from(&tf.zones);
                    }
                    if f.stat_bounds.is_empty() {
                        f.stat_bounds.clone_from(&tf.stat_bounds);
                    }
                    patched = v2::SubjectRef::TargetObject {
                        filter: f,
                        count: *count,
                        another: *another,
                    };
                    &patched
                }
                _ => part,
            };
            let (bt, tc) = atoms::lower_subject_to_target(effective_part, ctx)?;
            let Some(kind) = SingleTargetKind::from_body_target(&bt) else {
                return Err(LoweringError::Unsupported("v2:target:compound-subject"));
            };
            let (min, max) = atoms::lower_target_count_bounds(tc)?;
            let sid = ctx.alloc_binding()?;
            acc.register_multi_slot(TargetSlotSpec::new(kind, min, max, sid))?;
            ctx.has_object_target = true;
            last_slot = Some(sid);
            qs.push(ObjectQuery::Bound(sid));
        }
        ctx.last_moved_binding = last_slot;
        return Ok(ObjectQuery::Union(qs));
    }
    if let v2::SubjectRef::Counted { filter: f, count } = subject
        && count.any_number
    {
        let mut cleaned = (**f).clone();
        let mut from_prior = false;
        let mut from_exiled_this_way = false;
        fn strip_prior_preds(
            flt: &mut v2::ObjectFilter,
            from_prior: &mut bool,
            from_exiled_this_way: &mut bool,
        ) {
            flt.predicates.retain_mut(|p| match p {
                v2::FilterPredicate::AmongPriorCards => {
                    *from_prior = true;
                    false
                }
                v2::FilterPredicate::AffectedByPriorAction(kind) => match kind {
                    v2::PriorActionKind::ExiledThisWay => {
                        *from_prior = true;
                        *from_exiled_this_way = true;
                        false
                    }
                    v2::PriorActionKind::RevealedThisWay
                    | v2::PriorActionKind::MilledThisWay
                    | v2::PriorActionKind::DiscardedThisWay
                    | v2::PriorActionKind::SacrificedThisWay
                    | v2::PriorActionKind::ReturnedThisWay
                    | v2::PriorActionKind::SearchedThisWay => {
                        *from_prior = true;
                        false
                    }
                    _ => true,
                },
                v2::FilterPredicate::AnyOf(branches) => {
                    for b in branches.iter_mut() {
                        strip_prior_preds(b, from_prior, from_exiled_this_way);
                    }
                    true
                }
                _ => true,
            });
        }
        strip_prior_preds(&mut cleaned, &mut from_prior, &mut from_exiled_this_way);
        if cleaned.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
            && (cleaned.zones.is_empty()
                || cleaned.zones.iter().all(|z| z.zone == v2::ZoneKind::Exile))
        {
            cleaned.zones.clear();
            cleaned.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
            let exclude_last_moved = cleaned.flags.contains(v2::FilterFlags::EXCLUDE_SELF)
                && ctx.last_moved_binding.is_some();
            if exclude_last_moved {
                cleaned.flags.0 &= !v2::FilterFlags::EXCLUDE_SELF.0;
            }
            effect::register_filter_player_targets(&cleaned, acc, ctx)?;
            let mut ef = filter::lower_object_filter(&cleaned, ctx)?;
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
        if from_prior && cleaned.zones.is_empty() {
            effect::register_filter_player_targets(&cleaned, acc, ctx)?;
            let ef = filter::lower_object_filter(&cleaned, ctx)?;
            // When casting "from among the <filtered> cards exiled this way" after an
            // exile-until-reveal (e.g. Etali exiling a Land // Adventure card like
            // Lindblum // Mage Siege), query the full exiled pool (`last_scanned_binding`)
            // so `execute_immediate_cast` can evaluate castable Adventure/Split faces
            // against `ef` (CR 601.3e + 715.3a) instead of only the off-stack matched subset.
            let chosen_binding = if from_exiled_this_way
                && ctx.last_scanned_in_exile
                && ef != EngineObjectFilter::any()
                && let Some(scanned) = ctx.last_scanned_binding
            {
                Some(scanned)
            } else {
                ctx.last_moved_binding
            };
            if let Some(binding) = chosen_binding {
                return Ok(if ef == EngineObjectFilter::any() {
                    ObjectQuery::Bound(binding)
                } else {
                    ObjectQuery::BoundFiltered {
                        binding,
                        filter: Box::new(ef),
                    }
                });
            }
            if let Some(prior_q) = effect::resolve_prior_objects_fallback(acc, ctx) {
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
        if !from_prior && !cleaned.zones.is_empty() {
            return lower_mutation_subject_query(
                &v2::SubjectRef::Group(Box::new(cleaned)),
                acc,
                ctx,
            );
        }
    }
    lower_mutation_subject_query(subject, acc, ctx)
}

fn resolve_or_emit_creature_type_choice(acc: &mut BodyAcc) -> CreatureTypeSlot {
    if let Some(Instruction::PromptChoice(spec)) = acc.instructions.last()
        && let PromptDomain::Subtype {
            kind: SubtypeChoiceKind::Creature,
            legacy_slot: Some(slot),
            ..
        } = &spec.domain
    {
        return *slot;
    }
    let next_ord = next_free_creature_type_slot_ordinal(acc);
    let slot = CreatureTypeSlot::new(next_ord);
    acc.push(Instruction::PromptChoice(Box::new(
        PromptChoiceSpec::choose_creature_type(slot, BTreeSet::new()),
    )));
    slot
}

pub(crate) fn next_free_creature_type_slot_ordinal(acc: &BodyAcc) -> u16 {
    let mut max_plus_one: u16 = 0;
    for ins in &acc.instructions {
        if let Instruction::PromptChoice(spec) = ins
            && let PromptDomain::Subtype {
                legacy_slot: Some(slot),
                ..
            } = &spec.domain
        {
            max_plus_one = max_plus_one.max(slot.ordinal().saturating_add(1));
        }
    }
    max_plus_one
}

fn is_player_applicable_keyword(kw: &KeywordAbility) -> bool {
    matches!(
        kw,
        KeywordAbility::Flying
            | KeywordAbility::Hexproof
            | KeywordAbility::HexproofFrom(_)
            | KeywordAbility::Shroud
            | KeywordAbility::ProtectionFromWhite
            | KeywordAbility::ProtectionFromBlue
            | KeywordAbility::ProtectionFromBlack
            | KeywordAbility::ProtectionFromRed
            | KeywordAbility::ProtectionFromGreen
            | KeywordAbility::ProtectionFromMulticolored
            | KeywordAbility::ProtectionFromSubtype(_)
            | KeywordAbility::ProtectionFrom(_)
    )
}

fn lower_player_grant_subject_part(
    subj: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<AffectedPlayers>> {
    match subj {
        v2::SubjectRef::Player(p) => Ok(Some(atoms::lower_affected_players(*p, acc, ctx)?)),
        v2::SubjectRef::TargetPlayer {
            opponent_only,
            count,
        } => {
            acc.register_target(
                BodyTarget::Player {
                    opponents_only: *opponent_only,
                },
                *count,
            )?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            Ok(Some(AffectedPlayers::One(ResolvingPlayer::TargetPlayer)))
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them)
            if !ctx.has_object_target
                && ctx.last_moved_binding.is_none()
                && let Some(rp) = ctx.last_player_target =>
        {
            Ok(Some(AffectedPlayers::One(rp)))
        }
        _ => Ok(None),
    }
}

fn try_lower_player_keyword_grant(
    subject: &v2::SubjectRef,
    kws: &[v2::KeywordSpec],
    dur: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    match subject {
        v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
        | v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them) => {
            // `v2` parses `"They gain <keywords>"` for creatures/tokens/cards as
            // `Player(ThatPlayer)`. Only treat `ThatPlayer` as a player keyword grant
            // when every keyword is player-applicable AND there is an explicit player
            // antecedent without a closer object antecedent.
            let has_player_context = ctx.in_loop_player
                || ctx.last_player_target.is_some()
                || matches!(acc.target, BodyTarget::Player { .. });
            if !has_player_context {
                return Ok(false);
            }
            let mut kw_set = BTreeSet::new();
            for kw in kws {
                let Ok(lowered) = atoms::lower_keyword_abilities(kw, ctx) else {
                    return Ok(false);
                };
                for engine_kw in lowered {
                    if !is_player_applicable_keyword(&engine_kw) {
                        return Ok(false);
                    }
                    kw_set.insert(engine_kw);
                }
            }
            let Some(players) = lower_player_grant_subject_part(subject, acc, ctx)? else {
                return Ok(false);
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::PlayerGrantKeyword {
                        players,
                        keywords: kw_set,
                    },
                    dur,
                ),
            )));
            Ok(true)
        }
        subj if atoms::is_player_subject(subj) => {
            let mut kw_set = BTreeSet::new();
            for kw in kws {
                for engine_kw in atoms::lower_keyword_abilities(kw, ctx)? {
                    if !is_player_applicable_keyword(&engine_kw) {
                        return Err(LoweringError::Unsupported("v2:subject:player-as-object"));
                    }
                    kw_set.insert(engine_kw);
                }
            }
            if let Some(players) = lower_player_grant_subject_part(subj, acc, ctx)? {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::PlayerGrantKeyword {
                            players,
                            keywords: kw_set,
                        },
                        dur,
                    ),
                )));
                return Ok(true);
            }
            let selector = atoms::lower_subject_to_player_selector(subj, acc, ctx)?;
            let mut sub_acc = BodyAcc::new();
            sub_acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::PlayerGrantKeyword {
                        players: AffectedPlayers::One(ResolvingPlayer::LoopPlayer),
                        keywords: kw_set,
                    },
                    dur,
                ),
            )));
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(selector),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(sub_acc.into_body()?),
            });
            Ok(true)
        }
        v2::SubjectRef::Compound(parts) if parts.iter().any(atoms::is_player_subject) => {
            let mut player_kws = BTreeSet::new();
            for kw in kws {
                if let Ok(lowered) = atoms::lower_keyword_abilities(kw, ctx) {
                    for engine_kw in lowered {
                        if is_player_applicable_keyword(&engine_kw) {
                            player_kws.insert(engine_kw);
                        }
                    }
                }
            }
            if player_kws.is_empty() {
                return Err(LoweringError::Unsupported("v2:subject:player-as-object"));
            }
            if (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
                && let Some((permanent, opponents_only, tc)) =
                    try_extract_permanent_or_player_target(subject, ctx)?
            {
                let granted = lower_granted_keywords_preserving_ctx(kws, ctx)?;
                let mut resolved_parts = Vec::new();
                append_granted_keyword_parts(&mut resolved_parts, granted);
                if resolved_parts.is_empty() {
                    return Err(LoweringError::Unsupported("v2:grant-keywords-empty"));
                }
                emit_permanent_or_player_counter_branch(
                    permanent,
                    opponents_only,
                    tc,
                    acc,
                    ctx,
                    |slot, out| {
                        let mut p_sub = BodyAcc::new();
                        p_sub.push(Instruction::ApplyContinuous(Box::new(
                            ApplyContinuousSpec::temporary_rule(
                                TemporaryRuleKind::PlayerGrantKeyword {
                                    players: AffectedPlayers::One(ResolvingPlayer::LoopPlayer),
                                    keywords: player_kws.clone(),
                                },
                                dur.clone(),
                            ),
                        )));
                        out.push(Instruction::ForEachPlayerQuery {
                            selector: Box::new(PlayerSelector::Bound(slot)),
                            bind_player: BindingId::LOOP_PLAYER,
                            body: Box::new(p_sub.into_body()?),
                        });
                        Ok(())
                    },
                    |slot, out, _| {
                        out.push(Instruction::ApplyContinuous(Box::new(
                            ApplyContinuousSpec::resolved_parts(
                                ObjectQuery::Bound(slot),
                                ResolvedPartsSpec(resolved_parts.clone()),
                                dur.clone(),
                            ),
                        )));
                        Ok(())
                    },
                )?;
                return Ok(true);
            }
            let mut player_parts = Vec::new();
            let mut obj_parts = Vec::new();
            for part in parts {
                if atoms::is_player_subject(part) {
                    player_parts.push(part);
                } else {
                    obj_parts.push(part.clone());
                }
            }
            if !obj_parts.is_empty() {
                let obj_subj = if obj_parts.len() == 1 {
                    obj_parts.remove(0)
                } else {
                    v2::SubjectRef::Compound(obj_parts)
                };
                let query = lower_mutation_subject_query(&obj_subj, acc, ctx)?;
                let granted = lower_granted_keywords_preserving_ctx(kws, ctx)?;
                let mut resolved_parts = Vec::new();
                append_granted_keyword_parts(&mut resolved_parts, granted);
                if resolved_parts.is_empty() {
                    return Err(LoweringError::Unsupported("v2:grant-keywords-empty"));
                }
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::resolved_parts(
                        query,
                        ResolvedPartsSpec(resolved_parts),
                        dur.clone(),
                    ),
                )));
            }
            for p_part in player_parts {
                if let Some(players) = lower_player_grant_subject_part(p_part, acc, ctx)? {
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::temporary_rule(
                            TemporaryRuleKind::PlayerGrantKeyword {
                                players,
                                keywords: player_kws.clone(),
                            },
                            dur.clone(),
                        ),
                    )));
                } else {
                    let selector = atoms::lower_subject_to_player_selector(p_part, acc, ctx)?;
                    let mut p_sub = BodyAcc::new();
                    p_sub.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::temporary_rule(
                            TemporaryRuleKind::PlayerGrantKeyword {
                                players: AffectedPlayers::One(ResolvingPlayer::LoopPlayer),
                                keywords: player_kws.clone(),
                            },
                            dur.clone(),
                        ),
                    )));
                    acc.push(Instruction::ForEachPlayerQuery {
                        selector: Box::new(selector),
                        bind_player: BindingId::LOOP_PLAYER,
                        body: Box::new(p_sub.into_body()?),
                    });
                }
            }
            Ok(true)
        }
        _ => Ok(false),
    }
}

// Parameters mirror the orthogonal fields of `v2::ObjectMutation::BecomeCreatureTypes`.
#[allow(clippy::too_many_arguments)]
fn lower_become_types(
    query: ObjectQuery,
    subtypes: &[String],
    add_types: spellwake_oracle_compiler::ast::CardTypeMask,
    keep_existing_types: bool,
    base_pt: Option<(i32, i32)>,
    keywords: &[v2::KeywordSpec],
    duration: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let mut creature_subs: BTreeSet<CreatureTypeId> = BTreeSet::new();
    let mut land_subs: BTreeSet<LandType> = BTreeSet::new();
    let mut artifact_subs: BTreeSet<ArtifactSubtype> = BTreeSet::new();
    let mut enchantment_subs: BTreeSet<EnchantmentSubtype> = BTreeSet::new();

    let prefer_creature =
        (add_types.0 & (ast::CardTypeMask::CREATURE.0 | ast::CardTypeMask::KINDRED.0)) != 0
            && (add_types.0 & ast::CardTypeMask::LAND.0) == 0;
    for raw in subtypes {
        if prefer_creature && let Some(ct) = ctx.lookup_creature_type(raw) {
            creature_subs.insert(ct);
        } else if let Some(lt) = LowerCtx::lookup_land_type(raw) {
            land_subs.insert(lt);
        } else if let Some(at) = LowerCtx::lookup_artifact_subtype(raw) {
            artifact_subs.insert(at);
        } else if let Some(et) = LowerCtx::lookup_enchantment_subtype(raw) {
            enchantment_subs.insert(et);
        } else if let Some(ct) = ctx.lookup_creature_type(raw) {
            creature_subs.insert(ct);
        } else {
            return Err(LoweringError::Unsupported(
                "v2:become-types-unknown-subtype",
            ));
        }
    }

    // CR 205.1b: "Some effects state that an object becomes an 'artifact creature';
    // these effects also allow the object to retain all of its prior card types and subtypes."
    let effective_keep_existing = keep_existing_types
        || ((add_types.0 & ast::CardTypeMask::ARTIFACT.0) != 0
            && (add_types.0 & ast::CardTypeMask::CREATURE.0) != 0);

    let types_op = if add_types.is_empty() {
        TypeOperation::Keep
    } else {
        let set = atoms::lower_card_type_set(add_types);
        if effective_keep_existing {
            TypeOperation::Add(set)
        } else {
            TypeOperation::Set(set)
        }
    };
    let creature_op = if creature_subs.is_empty() {
        if !effective_keep_existing
            && add_types.is_empty()
            && land_subs.is_empty()
            && artifact_subs.is_empty()
            && enchantment_subs.is_empty()
        {
            SubtypeOperation::Set(InstructionSubtypeOperand::Literal(BTreeSet::new()))
        } else {
            SubtypeOperation::Keep
        }
    } else if keep_existing_types {
        SubtypeOperation::Add(InstructionSubtypeOperand::Literal(creature_subs))
    } else {
        SubtypeOperation::Set(InstructionSubtypeOperand::Literal(creature_subs))
    };
    let land_op = if land_subs.is_empty() {
        SubtypeOperation::Keep
    } else if effective_keep_existing {
        SubtypeOperation::Add(land_subs)
    } else {
        SubtypeOperation::Set(land_subs)
    };

    let base_change = TypeChangeSpec {
        land_subtypes: land_op,
        supertypes: TypeOperation::Keep,
        types: types_op,
        subtypes: creature_op,
    };

    let mut parts = Vec::new();
    if artifact_subs.is_empty() && enchantment_subs.is_empty() {
        parts.push(ResolvedPartSpec::Type(base_change));
    } else {
        let art_op = if artifact_subs.is_empty() {
            SubtypeOperation::Keep
        } else if effective_keep_existing {
            SubtypeOperation::Add(artifact_subs)
        } else {
            SubtypeOperation::Set(artifact_subs)
        };
        let ench_op = if enchantment_subs.is_empty() {
            SubtypeOperation::Keep
        } else if effective_keep_existing {
            SubtypeOperation::Add(enchantment_subs)
        } else {
            SubtypeOperation::Set(enchantment_subs)
        };
        parts.push(ResolvedPartSpec::TypeWithSubtypes {
            base: base_change,
            artifact_subtypes: art_op,
            enchantment_subtypes: ench_op,
        });
    }

    if let Some((p, t)) = base_pt {
        parts.push(ResolvedPartSpec::SetPT(PowerToughness {
            power: spellwake_contracts::RulesInteger::from(i64::from(p)),
            toughness: spellwake_contracts::RulesInteger::from(i64::from(t)),
        }));
    }

    if !keywords.is_empty() {
        let granted = lower_granted_keywords_preserving_ctx(keywords, ctx)?;
        append_granted_keyword_parts(&mut parts, granted);
    }

    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::resolved_parts(query, ResolvedPartsSpec(parts), duration),
    )));
    Ok(())
}

fn lower_granted_keywords_preserving_ctx(
    kws: &[v2::KeywordSpec],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<keywords::GrantedKeywordParts> {
    let saved_has_obj = ctx.has_object_target;
    let saved_last_player = ctx.last_player_target;
    let saved_dmg_event = ctx.trigger_damage_event;
    let res = keywords::lower_granted_keywords(kws, ctx);
    ctx.has_object_target = saved_has_obj;
    ctx.last_player_target = saved_last_player;
    ctx.trigger_damage_event = saved_dmg_event;
    res
}

fn append_granted_keyword_parts(
    parts: &mut Vec<ResolvedPartSpec>,
    granted: keywords::GrantedKeywordParts,
) {
    if granted.has_ability_change() {
        parts.push(ResolvedPartSpec::Abilities(granted.ability_change));
    }
    for trig in granted.extra_triggers {
        parts.push(ResolvedPartSpec::GrantTrigger(Box::new(trig)));
    }
    for (act, restriction) in granted.extra_activated {
        match restriction {
            Some(restriction) => parts.push(ResolvedPartSpec::GrantActivatedRestricted {
                ability: Box::new(act),
                restriction: Some(Box::new(restriction)),
                extra_costs: Vec::new(),
                hybrid_symbols: Vec::new(),
                cost_reduction: None,
            }),
            None => parts.push(ResolvedPartSpec::GrantActivated(Box::new(act))),
        }
    }
    for entry in granted.extra_activated_restricted {
        parts.push(ResolvedPartSpec::GrantActivatedRestricted {
            ability: Box::new(entry.ability),
            restriction: entry.restriction.map(Box::new),
            extra_costs: entry.extra_costs,
            hybrid_symbols: entry.hybrid_symbols,
            cost_reduction: entry.cost_reduction.map(Box::new),
        });
    }
    for dyn_prot in granted.dynamic_protections {
        parts.push(ResolvedPartSpec::DynamicProtection(dyn_prot));
    }
}

fn lower_chosen_color_protection_recipients(
    subject: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ProtectionRecipients> {
    match subject {
        v2::SubjectRef::SelfObject => Ok(ProtectionRecipients::AbilitySource),
        v2::SubjectRef::TargetObject { .. } => {
            let (bt, tc) = atoms::lower_subject_to_target(subject, ctx)?;
            if !matches!(
                bt,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:chosen-color-protection-target",
                ));
            }
            acc.register_target(bt, tc)?;
            ctx.has_object_target = true;
            Ok(ProtectionRecipients::TargetPermanent)
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::SameTarget,
        ) if acc.target_set
            && matches!(
                acc.target,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            )
            && acc.target_bounds.is_none()
            && !acc.x_target_count
            && !acc.up_to_x_target_count =>
        {
            Ok(ProtectionRecipients::TargetPermanent)
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCreature | v2::AnaphoraRef::ThatPermanent,
        ) if ctx.self_antecedent => Ok(ProtectionRecipients::AbilitySource),
        v2::SubjectRef::Compound(subs)
            if subs.len() == 2
                && subs
                    .iter()
                    .any(|s| matches!(s, v2::SubjectRef::Player(v2::PlayerRef::You)))
                && subs.iter().any(|s| match s {
                    v2::SubjectRef::Group(flt)
                    | v2::SubjectRef::Each(flt)
                    | v2::SubjectRef::All(flt) => is_plain_permanents_you_control_filter(flt),
                    _ => false,
                }) =>
        {
            Ok(ProtectionRecipients::ControllerAndPermanents)
        }
        v2::SubjectRef::Group(flt) | v2::SubjectRef::Each(flt) | v2::SubjectRef::All(flt) => {
            effect::register_filter_player_targets(flt, acc, ctx)?;
            let ef = filter::lower_object_filter(flt, ctx)?;
            Ok(ProtectionRecipients::Matching(Box::new(ef)))
        }
        _ => Err(LoweringError::Unsupported(
            "v2:chosen-color-protection-subject",
        )),
    }
}

fn lower_apply_rule_mutation(
    subject: &v2::SubjectRef,
    rule: &v2::RuleRestrictionKind,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let dur = duration_default_eot(duration, ctx)?;
    if let v2::RuleRestrictionKind::CantBeAttackedExceptBy(filter) = rule {
        let players = match subject {
            v2::SubjectRef::Player(p) => super::atoms::lower_affected_players(*p, acc, ctx)?,
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:rule-cant-be-attacked-except-by",
                ));
            }
        };
        let allowed_attackers = super::filter::lower_object_filter(filter, ctx)?;
        let ability =
            spellwake_engine::characteristics::StaticContinuousAbility::CombatTargetRule {
                id: ctx.alloc_static_id(),
                selector: spellwake_engine::characteristics::PermanentSelector::default(),
                rule: spellwake_engine::characteristics::CombatTargetRule::ControllerCantBeAttackedExceptBy {
                    filter: Box::new(allowed_attackers),
                },
            };
        let rule_kind = TemporaryRuleKind::temporary_static_for_players(ability, players);
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::temporary_rule(rule_kind, dur),
        )));
        return Ok(());
    }
    if let v2::RuleRestrictionKind::CantEnterBattlefield { from_zones } = rule {
        let map_zone = |zk: v2::ZoneKind| -> Option<spellwake_engine::program::ZoneKind> {
            match zk {
                v2::ZoneKind::Graveyard => Some(spellwake_engine::program::ZoneKind::Graveyard),
                v2::ZoneKind::Library => Some(spellwake_engine::program::ZoneKind::Library),
                v2::ZoneKind::Hand => Some(spellwake_engine::program::ZoneKind::Hand),
                v2::ZoneKind::Exile => Some(spellwake_engine::program::ZoneKind::Exile),
                _ => None,
            }
        };
        let mut zones_out: Vec<spellwake_engine::program::ZoneKind> = Vec::new();
        for zk in from_zones {
            let Some(ez) = map_zone(*zk) else {
                return Err(LoweringError::Unsupported("v2:rule-cant-enter-battlefield"));
            };
            if !zones_out.contains(&ez) {
                zones_out.push(ez);
            }
        }
        let ef = match subject {
            v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt) => {
                for zr in &flt.zones {
                    if !matches!(zr.owner, v2::ZoneOwner::Any | v2::ZoneOwner::Default) {
                        return Err(LoweringError::Unsupported("v2:rule-cant-enter-battlefield"));
                    }
                    let Some(ez) = map_zone(zr.zone) else {
                        return Err(LoweringError::Unsupported("v2:rule-cant-enter-battlefield"));
                    };
                    if !zones_out.contains(&ez) {
                        zones_out.push(ez);
                    }
                }
                let mut stripped = (**flt).clone();
                stripped.zones.clear();
                filter::lower_object_filter(&stripped, ctx)?
            }
            _ => {
                return Err(LoweringError::Unsupported("v2:rule-cant-enter-battlefield"));
            }
        };
        if zones_out.is_empty() {
            return Err(LoweringError::Unsupported("v2:rule-cant-enter-battlefield"));
        }
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::temporary_static(
                    StaticContinuousAbility::ZoneEntryProhibition {
                        id: ctx.alloc_static_id(),
                        filter: Box::new(ef),
                        from_zones: zones_out,
                    },
                ),
                dur,
            ),
        )));
        return Ok(());
    }
    if matches!(
        subject,
        v2::SubjectRef::Group(_) | v2::SubjectRef::All(_) | v2::SubjectRef::Each(_)
    ) && let Some(br) = match rule {
        v2::RuleRestrictionKind::CantAttack => Some(BlockingRestriction::CannotAttack),
        v2::RuleRestrictionKind::CantBlock => Some(BlockingRestriction::CannotBlock),
        v2::RuleRestrictionKind::CantAttackOrBlock => {
            Some(BlockingRestriction::CannotAttackOrBlock)
        }
        v2::RuleRestrictionKind::CantBeBlocked => Some(BlockingRestriction::CannotBeBlocked),
        _ => None,
    } && let Ok(sel) = super::static_ability::lower_subject_to_permanent_selector(subject, ctx)
        && !sel.exclude_source
        && !sel.attached_to_source
        && !matches!(
            sel.controller,
            spellwake_engine::characteristics::ControllerSelector::SourceItself
                | spellwake_engine::characteristics::ControllerSelector::SelfAtMaxSpeed
                | spellwake_engine::characteristics::ControllerSelector::SourcePair
                | spellwake_engine::characteristics::ControllerSelector::EnchantedPlayer
                | spellwake_engine::characteristics::ControllerSelector::ChosenPlayer
                | spellwake_engine::characteristics::ControllerSelector::ChallengeDeck
                | spellwake_engine::characteristics::ControllerSelector::ChallengeHeroes
        )
    {
        // CR 611.2c: Rule-changing continuous effects ("creatures without flying can't block
        // this turn") apply dynamically throughout the duration, including to permanents entering
        // later the same turn.
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::temporary_static(
                    spellwake_engine::characteristics::StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: sel,
                        parts: spellwake_engine::characteristics::StaticParts(vec![
                            spellwake_engine::characteristics::StaticPart::BlockingRestriction(br),
                        ]),
                    },
                ),
                dur,
            ),
        )));
        return Ok(());
    }
    let query = lower_mutation_subject_query(subject, acc, ctx)?;

    let parts: Vec<ResolvedPartSpec> = match rule {
        v2::RuleRestrictionKind::CantAttack => vec![ResolvedPartSpec::BlockingRestriction(
            BlockingRestriction::CannotAttack,
        )],
        v2::RuleRestrictionKind::CantBlock => vec![ResolvedPartSpec::BlockingRestriction(
            BlockingRestriction::CannotBlock,
        )],
        v2::RuleRestrictionKind::CantAttackOrBlock => vec![ResolvedPartSpec::BlockingRestriction(
            BlockingRestriction::CannotAttackOrBlock,
        )],
        v2::RuleRestrictionKind::CantBeBlocked => vec![ResolvedPartSpec::BlockingRestriction(
            BlockingRestriction::CannotBeBlocked,
        )],
        v2::RuleRestrictionKind::CantBeBlockedBy(obj_filter) => {
            let ef = filter::lower_object_filter(obj_filter, ctx)?;
            vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::CannotBeBlockedByMatching(ef),
            )]
        }
        v2::RuleRestrictionKind::CantBeBlockedExceptBy(obj_filter) => {
            let ef = filter::lower_object_filter(obj_filter, ctx)?;
            vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::OnlyBlockedByMatching(ef),
            )]
        }
        v2::RuleRestrictionKind::CantBeBlockedByMoreThan(n) => {
            vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::CannotBeBlockedByMoreThan(*n),
            )]
        }
        v2::RuleRestrictionKind::CantBeChosen => {
            return Err(LoweringError::Unsupported("v2:rule-cant-be-chosen"));
        }
        v2::RuleRestrictionKind::CantBeBlockedExceptByCount(2) => {
            vec![ResolvedPartSpec::Abilities(AbilityChange::grant_keywords(
                [KeywordAbility::Menace],
            ))]
        }
        v2::RuleRestrictionKind::CantBeBlockedExceptByCount(n) if *n >= 3 => {
            vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::AtLeastBlockers(*n),
            )]
        }
        v2::RuleRestrictionKind::CantBeBlockedExceptByCount(_) => {
            return Err(LoweringError::Unsupported(
                "v2:rule-cant-be-blocked-except-count",
            ));
        }
        v2::RuleRestrictionKind::CanBlockOnly(obj_filter) => {
            let ef = filter::lower_object_filter(obj_filter, ctx)?;
            vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::CanBlockOnlyMatching(ef),
            )]
        }
        v2::RuleRestrictionKind::CantAttackAlone => vec![ResolvedPartSpec::BlockingRestriction(
            BlockingRestriction::CannotAttackAlone,
        )],
        v2::RuleRestrictionKind::CantBlockAlone => vec![ResolvedPartSpec::BlockingRestriction(
            BlockingRestriction::CannotBlockAlone,
        )],
        v2::RuleRestrictionKind::CantAttackOrBlockAlone => vec![
            ResolvedPartSpec::BlockingRestriction(BlockingRestriction::CannotAttackAlone),
            ResolvedPartSpec::BlockingRestriction(BlockingRestriction::CannotBlockAlone),
        ],
        v2::RuleRestrictionKind::CanOnlyAttackAlone => vec![ResolvedPartSpec::BlockingRestriction(
            BlockingRestriction::CanOnlyAttackAlone,
        )],
        v2::RuleRestrictionKind::CanOnlyBlockAlone => vec![ResolvedPartSpec::BlockingRestriction(
            BlockingRestriction::CanOnlyBlockAlone,
        )],
        v2::RuleRestrictionKind::CanOnlyAttackOrBlockAlone => vec![
            ResolvedPartSpec::BlockingRestriction(BlockingRestriction::CanOnlyAttackAlone),
            ResolvedPartSpec::BlockingRestriction(BlockingRestriction::CanOnlyBlockAlone),
        ],
        v2::RuleRestrictionKind::MustBeBlocked => vec![ResolvedPartSpec::BlockingRestriction(
            BlockingRestriction::MustBeBlocked,
        )],
        v2::RuleRestrictionKind::CantBecomeUntapped => {
            vec![ResolvedPartSpec::Abilities(AbilityChange {
                doesnt_untap: true,
                ..AbilityChange::default()
            })]
        }
        v2::RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana } => {
            let sup = if *except_mana {
                ActivationSuppression::NonMana
            } else {
                ActivationSuppression::All
            };
            vec![ResolvedPartSpec::Abilities(AbilityChange {
                suppressed_activations: Some(sup),
                ..AbilityChange::default()
            })]
        }
        v2::RuleRestrictionKind::AreGoaded => {
            let goad_duration = match duration {
                v2::Duration::Instant | v2::Duration::UntilYourNextTurn => {
                    ResolvedDuration::UntilControllerNextTurn
                }
                v2::Duration::Permanent | v2::Duration::ForTheRestOfTheGame => {
                    ResolvedDuration::NoStatedDuration
                }
                other => atoms::lower_duration_with_ctx(other, ctx)?,
            };
            return emit_object_mutation(
                query,
                EngineObjectMutation::Goad {
                    by: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    duration: goad_duration,
                },
                acc,
                ctx,
            );
        }
        v2::RuleRestrictionKind::CantAttackUnlessDefendingControls(obj_filter) => {
            let ef = filter::lower_object_filter(obj_filter, ctx)?;
            vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::CannotAttackUnlessDefenderControls(ef),
            )]
        }
        v2::RuleRestrictionKind::CantBlockSubject(target_subj) => match target_subj.as_ref() {
            v2::SubjectRef::SelfObject => vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::CannotBlockSource,
            )],
            v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt) => {
                let ef = filter::lower_object_filter(flt, ctx)?;
                vec![ResolvedPartSpec::BlockingRestriction(
                    BlockingRestriction::CannotBlockMatching(ef, None),
                )]
            }
            _ => {
                return Err(LoweringError::Unsupported("v2:rule-cant-block-subject"));
            }
        },
        v2::RuleRestrictionKind::DamageCantBePrevented => {
            vec![ResolvedPartSpec::Abilities(AbilityChange::grant_keywords(
                [KeywordAbility::DamageCannotBePrevented],
            ))]
        }
        v2::RuleRestrictionKind::CantBeTargetedBy(obj_filter) => {
            if is_pure_color_filter(obj_filter) {
                let mask = atoms::lower_color_mask(obj_filter.any_colors);
                if matches!(subject, v2::SubjectRef::Group(_) | v2::SubjectRef::All(_))
                    && let Ok(sel) =
                        super::static_ability::lower_subject_to_permanent_selector(subject, ctx)
                {
                    // CR 611.2c: Rule-changing continuous effects ("creatures you control can't be
                    // the targets of blue or black spells this turn") apply dynamically to matching
                    // permanents throughout the duration, including ones entering later.
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::temporary_rule(
                            TemporaryRuleKind::temporary_static(
                                spellwake_engine::characteristics::StaticContinuousAbility::Restriction {
                                    id: ctx.alloc_static_id(),
                                    rule: spellwake_engine::characteristics::StaticRestriction::CantBeTargetedBy {
                                        selector: Box::new(sel),
                                        auras_only: false,
                                        colors: mask,
                                        spells_only: obj_filter.any_spell,
                                    },
                                },
                            ),
                            dur,
                        ),
                    )));
                    return Ok(());
                } else if obj_filter.any_spell {
                    vec![ResolvedPartSpec::CannotBeTargetedBySpellsOfColors(mask)]
                } else {
                    vec![ResolvedPartSpec::CannotBeTargetedByColors(mask)]
                }
            } else if matches!(
                obj_filter.controller,
                Some(
                    spellwake_oracle_compiler::ast::ControllerRelation::Opponent
                        | spellwake_oracle_compiler::ast::ControllerRelation::Opponents
                )
            ) && obj_filter.any_colors.0 == 0
                && obj_filter.forbidden_colors.0 == 0
                && obj_filter.any_types.0 == 0
                && obj_filter.all_types.0 == 0
                && obj_filter.forbidden_types.0 == 0
                && obj_filter.required_supertypes.0 == 0
                && obj_filter.forbidden_supertypes.0 == 0
                && obj_filter.subtypes.is_empty()
                && obj_filter.forbidden_subtypes.is_empty()
                && obj_filter.required_keywords.is_empty()
                && obj_filter.forbidden_keywords.is_empty()
                && obj_filter.stat_bounds.is_empty()
                && obj_filter.flags.0 == 0
                && obj_filter.predicates.is_empty()
                && obj_filter.any_spell
                && obj_filter.is_ability
            {
                vec![ResolvedPartSpec::CannotBeTargetedByOpponents]
            } else if matches!(subject, v2::SubjectRef::Group(_) | v2::SubjectRef::All(_))
                && matches!(
                    obj_filter.controller,
                    Some(
                        spellwake_oracle_compiler::ast::ControllerRelation::Opponent
                            | spellwake_oracle_compiler::ast::ControllerRelation::Opponents
                    )
                )
                && let Ok(sel) =
                    super::static_ability::lower_subject_to_permanent_selector(subject, ctx)
            {
                let opp_colors = atoms::lower_color_mask(obj_filter.any_colors);
                let src_ef = if opp_colors.is_empty() {
                    Some(Box::new(filter::lower_object_filter(obj_filter, ctx)?))
                } else {
                    None
                };
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(
                            spellwake_engine::characteristics::StaticContinuousAbility::Restriction {
                                id: ctx.alloc_static_id(),
                                rule: spellwake_engine::characteristics::StaticRestriction::CantBeTargetedByExtended {
                                    selector: Box::new(sel),
                                    any_spell: false,
                                    any_activated_ability: false,
                                    players: None,
                                    non_colors: EngineColorMask::EMPTY,
                                    opponent_non_colors: EngineColorMask::EMPTY,
                                    opponent_spells_of_colors: opp_colors,
                                    other_auras: false,
                                    source_filter: src_ef,
                                    abilities_from_filter: None,
                                    only_targets_subtype: None,
                                    cant_be_enchanted: false,
                                    cant_be_equipped: false,
                                },
                            },
                        ),
                        dur,
                    ),
                )));
                return Ok(());
            } else {
                return Err(LoweringError::Unsupported("v2:rule-cant-be-targeted-by"));
            }
        }
        v2::RuleRestrictionKind::CantBeCountered => match subject {
            v2::SubjectRef::SelfObject => {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::CantBeCountered {
                            colors: EngineColorMask::EMPTY,
                            filter: None,
                            controller_only: true,
                            next_only: true,
                            target_spell: false,
                            spells_only: false,
                        },
                        dur,
                    ),
                )));
                return Ok(());
            }
            v2::SubjectRef::TargetObject { .. } => {
                let (bt, tc) = atoms::lower_subject_to_target(subject, ctx)?;
                if !matches!(
                    bt,
                    BodyTarget::Spell {
                        include_abilities: false,
                        ..
                    }
                ) || tc != v2::TargetCount::Exact(1)
                {
                    return Err(LoweringError::Unsupported("v2:rule-cant-be-countered"));
                }
                acc.register_target(bt, tc)?;
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::CantBeCountered {
                            colors: EngineColorMask::EMPTY,
                            filter: None,
                            controller_only: false,
                            next_only: false,
                            target_spell: true,
                            spells_only: false,
                        },
                        dur,
                    ),
                )));
                return Ok(());
            }
            v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) => {
                let controller_only = matches!(
                    flt.controller,
                    Some(spellwake_oracle_compiler::ast::ControllerRelation::You)
                );
                let ef = filter::lower_object_filter(flt, ctx)?;
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::CantBeCountered {
                            colors: EngineColorMask::EMPTY,
                            filter: Some(ef),
                            controller_only,
                            next_only: false,
                            target_spell: false,
                            spells_only: false,
                        },
                        dur,
                    ),
                )));
                return Ok(());
            }
            _ => {
                return Err(LoweringError::Unsupported("v2:rule-cant-be-countered"));
            }
        },
        v2::RuleRestrictionKind::CantBlockOrBeBlockedBy(_) => {
            return Err(LoweringError::Unsupported(
                "v2:rule-cant-block-or-be-blocked-by",
            ));
        }
        v2::RuleRestrictionKind::CantBeCast => match subject {
            v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) => {
                let players = match flt.controller {
                    Some(spellwake_oracle_compiler::ast::ControllerRelation::You) => {
                        AffectedPlayers::One(ResolvingPlayer::Controller)
                    }
                    Some(
                        spellwake_oracle_compiler::ast::ControllerRelation::Opponent
                        | spellwake_oracle_compiler::ast::ControllerRelation::Opponents,
                    ) => AffectedPlayers::EachOpponent,
                    None => AffectedPlayers::EachPlayer,
                    _ => return Err(LoweringError::Unsupported("v2:rule-cant-be-cast")),
                };
                let ef = filter::lower_object_filter(flt, ctx)?;
                let is_land_only = ((flt.any_types.0 & ast::CardTypeMask::LAND.0) != 0
                    || (flt.all_types.0 & ast::CardTypeMask::LAND.0) != 0)
                    && !flt.any_spell;
                let rule_kind = if is_land_only {
                    TemporaryRuleKind::CantPlayLands {
                        players,
                        filter: Some(ef),
                    }
                } else {
                    TemporaryRuleKind::CantCastSpells {
                        players,
                        zone: None,
                        filter: Some(ef),
                    }
                };
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(rule_kind, dur),
                )));
                return Ok(());
            }
            _ => return Err(LoweringError::Unsupported("v2:rule-cant-be-cast")),
        },
        v2::RuleRestrictionKind::CantAttackTarget(target) => {
            let targets_controller_or_pw = match target.as_ref() {
                v2::SubjectRef::Player(v2::PlayerRef::You) => true,
                v2::SubjectRef::Compound(parts) => {
                    parts
                        .iter()
                        .any(|p| matches!(p, v2::SubjectRef::Player(v2::PlayerRef::You)))
                        && parts.iter().all(|p| match p {
                            v2::SubjectRef::Player(v2::PlayerRef::You) => true,
                            v2::SubjectRef::Group(f)
                            | v2::SubjectRef::Each(f)
                            | v2::SubjectRef::All(f) => {
                                (f.any_types.0 & ast::CardTypeMask::PLANESWALKER.0) != 0
                                    || (f.all_types.0 & ast::CardTypeMask::PLANESWALKER.0) != 0
                                    || f.any_permanent
                            }
                            _ => false,
                        })
                }
                _ => false,
            };
            if targets_controller_or_pw {
                vec![ResolvedPartSpec::BlockingRestriction(
                    BlockingRestriction::CannotAttackSourceController,
                )]
            } else {
                let targets_that_player_or_pw = ctx.in_loop_player
                    && match target.as_ref() {
                        v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer) => true,
                        v2::SubjectRef::Compound(parts) => {
                            parts.iter().any(|p| {
                                matches!(p, v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer))
                            }) && parts.iter().all(|p| match p {
                                v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer) => true,
                                v2::SubjectRef::Group(f)
                                | v2::SubjectRef::Each(f)
                                | v2::SubjectRef::All(f) => {
                                    (f.any_types.0 & ast::CardTypeMask::PLANESWALKER.0) != 0
                                        || (f.all_types.0 & ast::CardTypeMask::PLANESWALKER.0) != 0
                                        || f.any_permanent
                                }
                                _ => false,
                            })
                        }
                        _ => false,
                    };
                if targets_that_player_or_pw {
                    let rp = if ctx.in_loop_player {
                        ResolvingPlayer::LoopPlayer
                    } else {
                        ResolvingPlayer::UniqueRelatedPlayer
                    };
                    vec![ResolvedPartSpec::CannotAttackResolvingPlayer(rp)]
                } else if matches!(
                    target.as_ref(),
                    v2::SubjectRef::Group(_) | v2::SubjectRef::All(_) | v2::SubjectRef::Each(_)
                ) && let Ok(def_sel) =
                    super::static_ability::lower_subject_to_permanent_selector(target, ctx)
                    && let v2::SubjectRef::Group(att_flt)
                    | v2::SubjectRef::All(att_flt)
                    | v2::SubjectRef::Each(att_flt) = subject
                    && att_flt.any_types.0 == ast::CardTypeMask::CREATURE.0
                    && att_flt.all_types.0 == 0
                    && att_flt.forbidden_types.0 == 0
                    && att_flt.required_supertypes.0 == 0
                    && att_flt.forbidden_supertypes.0 == 0
                    && att_flt.subtypes.is_empty()
                    && att_flt.forbidden_subtypes.is_empty()
                    && att_flt.any_colors.0 == 0
                    && att_flt.forbidden_colors.0 == 0
                    && att_flt.color_arity.is_none()
                    && att_flt.owner.is_none()
                    && att_flt.zones.is_empty()
                    && att_flt.combat.is_none()
                    && att_flt.tapped.is_none()
                    && att_flt.token.is_none()
                    && att_flt.required_keywords.is_empty()
                    && att_flt.forbidden_keywords.is_empty()
                    && att_flt.stat_bounds.is_empty()
                    && att_flt.flags.0 == 0
                    && att_flt.predicates.is_empty()
                {
                    let attacker_players: Option<AffectedPlayers> = match att_flt.controller {
                        None => None,
                        Some(ast::ControllerRelation::You) => {
                            Some(AffectedPlayers::One(ResolvingPlayer::Controller))
                        }
                        Some(
                            ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents,
                        ) => Some(AffectedPlayers::EachOpponent),
                        Some(ast::ControllerRelation::ThatPlayer) => {
                            Some(AffectedPlayers::One(if ctx.in_loop_player {
                                ResolvingPlayer::LoopPlayer
                            } else {
                                ResolvingPlayer::UniqueRelatedPlayer
                            }))
                        }
                        _ => {
                            return Err(LoweringError::Unsupported("v2:rule-cant-attack-target"));
                        }
                    };
                    let ability =
                        spellwake_engine::characteristics::StaticContinuousAbility::CombatTargetRule {
                            id: ctx.alloc_static_id(),
                            selector: def_sel,
                            rule: spellwake_engine::characteristics::CombatTargetRule::CannotBeAttacked,
                        };
                    let rule_kind = match attacker_players {
                        Some(players) => {
                            TemporaryRuleKind::temporary_static_for_players(ability, players)
                        }
                        None => TemporaryRuleKind::temporary_static(ability),
                    };
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::temporary_rule(rule_kind, dur),
                    )));
                    return Ok(());
                } else {
                    return Err(LoweringError::Unsupported("v2:rule-cant-attack-target"));
                }
            }
        }
        v2::RuleRestrictionKind::CantAttackUnless(unless_cond)
        | v2::RuleRestrictionKind::CantBlockUnless(unless_cond)
        | v2::RuleRestrictionKind::CantAttackOrBlockUnless(unless_cond) => {
            if let v2::ConditionExpr::PlayerPaysCost {
                player:
                    v2::PlayerRef::You
                    | v2::PlayerRef::ItsController
                    | v2::PlayerRef::ThatObjectController
                    | v2::PlayerRef::ThatPlayer,
                cost,
                scale,
            } = unless_cond.as_ref()
            {
                let applies_to_attack = matches!(
                    rule,
                    v2::RuleRestrictionKind::CantAttackUnless(_)
                        | v2::RuleRestrictionKind::CantAttackOrBlockUnless(_)
                );
                let applies_to_block = matches!(
                    rule,
                    v2::RuleRestrictionKind::CantBlockUnless(_)
                        | v2::RuleRestrictionKind::CantAttackOrBlockUnless(_)
                );
                if let Some((generic_mana, life)) =
                    super::static_ability::try_lower_combat_declaration_tax_cost(
                        cost,
                        scale.as_deref(),
                        applies_to_block && !applies_to_attack,
                        ctx,
                    )?
                {
                    vec![ResolvedPartSpec::CombatDeclarationTax(Box::new(
                        CombatDeclarationTax {
                            applies_to_attack,
                            applies_to_block,
                            opposing_filter: None,
                            taxes_blockers_of_self: false,
                            defender_scope:
                                spellwake_engine::characteristics::CombatTaxDefenderScope::Any,
                            generic_mana,
                            life,
                            extra_cost: None,
                            tax_controller: None,
                            tax_source: None,
                        },
                    ))]
                } else {
                    return Err(LoweringError::Unsupported(match rule {
                        v2::RuleRestrictionKind::CantAttackUnless(_) => {
                            "v2:rule-cant-attack-unless"
                        }
                        v2::RuleRestrictionKind::CantBlockUnless(_) => "v2:rule-cant-block-unless",
                        _ => "v2:rule-cant-attack-or-block-unless",
                    }));
                }
            } else {
                return Err(LoweringError::Unsupported(match rule {
                    v2::RuleRestrictionKind::CantAttackUnless(_) => "v2:rule-cant-attack-unless",
                    v2::RuleRestrictionKind::CantBlockUnless(_) => "v2:rule-cant-block-unless",
                    _ => "v2:rule-cant-attack-or-block-unless",
                }));
            }
        }
        v2::RuleRestrictionKind::CantBeEnchantedBy(_) => {
            return Err(LoweringError::Unsupported("v2:rule-cant-be-enchanted-by"));
        }
        v2::RuleRestrictionKind::CantPhaseOut => vec![ResolvedPartSpec::Abilities(AbilityChange {
            cant_phase_out: true,
            ..AbilityChange::default()
        })],
        v2::RuleRestrictionKind::CantEnterBattlefield { .. } => {
            return Err(LoweringError::Unsupported("v2:rule-cant-enter-battlefield"));
        }
        v2::RuleRestrictionKind::CantHaveCountersPutOn => {
            if matches!(subject, v2::SubjectRef::Group(_) | v2::SubjectRef::All(_))
                && let Ok(sel) =
                    super::static_ability::lower_subject_to_permanent_selector(subject, ctx)
            {
                let ability =
                    spellwake_engine::characteristics::StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule:
                            spellwake_engine::characteristics::StaticRestriction::PreventCounters {
                                selector: Some(Box::new(sel)),
                                players: None,
                                counter_kind: None,
                                prevent_removal: false,
                                max_counters: None,
                            },
                    };
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(ability),
                        dur,
                    ),
                )));
            } else {
                let ability =
                    spellwake_engine::characteristics::StaticContinuousAbility::Restriction {
                        id: ctx.alloc_static_id(),
                        rule:
                            spellwake_engine::characteristics::StaticRestriction::PreventCounters {
                                selector: None,
                                players: None,
                                counter_kind: None,
                                prevent_removal: false,
                                max_counters: None,
                            },
                    };
                let mut spec = ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(ability),
                    dur,
                );
                spec.selector = Some(query);
                acc.push(Instruction::ApplyContinuous(Box::new(spec)));
            }
            return Ok(());
        }
        v2::RuleRestrictionKind::CanBeTargetedWithoutHexproof => {
            return Err(LoweringError::Unsupported(
                "v2:rule-can-be-targeted-without-hexproof",
            ));
        }
        v2::RuleRestrictionKind::CantCauseSacrificeOrExile { .. } => {
            return Err(LoweringError::Unsupported(
                "v2:mutation-cant-cause-sacrifice",
            ));
        }
        v2::RuleRestrictionKind::CantBeCopied => {
            return Err(LoweringError::Unsupported("v2:rule-cant-be-copied"));
        }
        v2::RuleRestrictionKind::CantCrewVehicles => {
            vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::CannotCrewVehicles,
            )]
        }
        v2::RuleRestrictionKind::MustBeBlockedByAtLeast(1) => {
            vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::MustBeBlocked,
            )]
        }
        v2::RuleRestrictionKind::MustBeBlockedByAtLeast(2) => {
            vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::MustBeBlockedByTwoOrMore,
            )]
        }
        v2::RuleRestrictionKind::MustBeBlockedByAtLeast(_) => {
            return Err(LoweringError::Unsupported(
                "v2:rule-must-be-blocked-by-at-least",
            ));
        }
        v2::RuleRestrictionKind::AllAbleMustBlockSelf(obj_filter) => {
            let ef = filter::lower_object_filter(obj_filter, ctx)?;
            vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::MustBeBlockedByMatching {
                    filter: ef,
                    all: true,
                },
            )]
        }
        v2::RuleRestrictionKind::CantPhaseIn => {
            if matches!(
                duration,
                v2::Duration::UntilSourceLeaves | v2::Duration::ForAsLongAs(_)
            ) {
                for ins in acc.instructions.iter_mut().rev().take(4) {
                    if let Instruction::MutateObject(spec) = ins
                        && let EngineObjectMutation::Orientation(OrientationOp::PhaseOut) =
                            &mut spec.op
                    {
                        spec.op = EngineObjectMutation::Orientation(
                            OrientationOp::PhaseOutUntilSourceLeaves {
                                tap_on_phase_in: false,
                            },
                        );
                        return Ok(());
                    }
                }
            }
            if dur != ResolvedDuration::NoStatedDuration {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::TemporaryPlayerRestriction {
                            players: AffectedPlayers::EachPlayer,
                            kind: spellwake_engine::program::TempPlayerRestrictionKind::CantPhaseIn,
                        },
                        dur,
                    ),
                )));
                return Ok(());
            }
            return Err(LoweringError::Unsupported("v2:rule-cant-phase-in"));
        }
        v2::RuleRestrictionKind::CantBeSacrificed => {
            vec![ResolvedPartSpec::Abilities(AbilityChange {
                cannot_be_sacrificed: true,
                ..AbilityChange::default()
            })]
        }
        v2::RuleRestrictionKind::CantTransform => {
            return Err(LoweringError::Unsupported("v2:rule-cant-transform"));
        }
        v2::RuleRestrictionKind::CantBeTurnedFaceUp { .. } => {
            return Err(LoweringError::Unsupported("v2:rule-cant-be-turned-face-up"));
        }
        v2::RuleRestrictionKind::CantBeEquipped => {
            return Err(LoweringError::Unsupported("v2:rule-cant-be-equipped"));
        }
        v2::RuleRestrictionKind::CantBeEnchanted => {
            return Err(LoweringError::Unsupported("v2:rule-cant-be-enchanted"));
        }
        v2::RuleRestrictionKind::CantHaveSpecificCounters(_) => {
            return Err(LoweringError::Unsupported(
                "v2:rule-cant-have-specific-counters",
            ));
        }
        v2::RuleRestrictionKind::CantHaveMoreThanCounters { .. } => {
            return Err(LoweringError::Unsupported(
                "v2:rule-cant-have-more-than-counters",
            ));
        }
        v2::RuleRestrictionKind::CantBeCounteredBy(counter_filter) => {
            if !is_pure_color_filter(counter_filter) {
                return Err(LoweringError::Unsupported("v2:rule-cant-be-countered-by"));
            }
            let colors = atoms::lower_color_mask(counter_filter.any_colors);
            let spells_only = counter_filter.any_spell && !counter_filter.is_ability;
            match subject {
                v2::SubjectRef::SelfObject => {
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::temporary_rule(
                            TemporaryRuleKind::CantBeCountered {
                                colors,
                                filter: None,
                                controller_only: true,
                                next_only: true,
                                target_spell: false,
                                spells_only,
                            },
                            dur,
                        ),
                    )));
                    return Ok(());
                }
                v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) => {
                    let controller_only = matches!(
                        flt.controller,
                        Some(spellwake_oracle_compiler::ast::ControllerRelation::You)
                    );
                    let unconstrained_spell = flt.any_spell
                        && flt.any_types.0 == 0
                        && flt.all_types.0 == 0
                        && flt.forbidden_types.0 == 0
                        && flt.required_supertypes.0 == 0
                        && flt.forbidden_supertypes.0 == 0
                        && flt.subtypes.is_empty()
                        && flt.forbidden_subtypes.is_empty()
                        && flt.any_colors.0 == 0
                        && flt.forbidden_colors.0 == 0
                        && flt.required_keywords.is_empty()
                        && flt.forbidden_keywords.is_empty()
                        && flt.stat_bounds.is_empty()
                        && flt.flags.0 == 0
                        && flt.predicates.is_empty();
                    let ef = if unconstrained_spell {
                        None
                    } else {
                        Some(filter::lower_object_filter(flt, ctx)?)
                    };
                    acc.push(Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::temporary_rule(
                            TemporaryRuleKind::CantBeCountered {
                                colors,
                                filter: ef,
                                controller_only,
                                next_only: false,
                                target_spell: false,
                                spells_only,
                            },
                            dur,
                        ),
                    )));
                    return Ok(());
                }
                _ => {
                    return Err(LoweringError::Unsupported("v2:rule-cant-be-countered-by"));
                }
            }
        }
        v2::RuleRestrictionKind::CantBeDestroyedByMultipleSources => {
            return Err(LoweringError::Unsupported(
                "v2:rule-cant-be-destroyed-by-multiple-sources",
            ));
        }
        v2::RuleRestrictionKind::CantCauseDiscardOrSacrifice(_) => {
            return Err(LoweringError::Unsupported(
                "v2:rule-cant-cause-discard-or-sacrifice",
            ));
        }
        v2::RuleRestrictionKind::CantCauseSearchLibrary(_) => {
            return Err(LoweringError::Unsupported(
                "v2:rule-cant-cause-search-library",
            ));
        }
        v2::RuleRestrictionKind::ActivatedAbilitiesWithTapCantBeActivated => {
            return Err(LoweringError::Unsupported(
                "v2:rule-activated-abilities-with-tap-cant-be-activated",
            ));
        }
        v2::RuleRestrictionKind::CategoryAbilitiesCantBeActivated(_) => {
            return Err(LoweringError::Unsupported(
                "v2:rule-category-abilities-cant-be-activated",
            ));
        }
        v2::RuleRestrictionKind::CantGainControlOfByOthers => {
            return Err(LoweringError::Unsupported(
                "v2:rule-cant-gain-control-of-by-others",
            ));
        }
        v2::RuleRestrictionKind::CantBecomeSuspected => {
            return Err(LoweringError::Unsupported("v2:rule-cant-become-suspected"));
        }
        v2::RuleRestrictionKind::CantAttackPlayerAlreadyAttackedThisTurn => {
            vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::CannotAttackRestricted {
                    owner: false,
                    during_extra_turns: false,
                    already_attacked_this_turn: true,
                },
            )]
        }
        v2::RuleRestrictionKind::CantAttackDuringExtraTurns => {
            vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::CannotAttackRestricted {
                    owner: false,
                    during_extra_turns: true,
                    already_attacked_this_turn: false,
                },
            )]
        }
        v2::RuleRestrictionKind::MustBeBlockedByFilter(flt) => {
            let ef = filter::lower_object_filter(flt, ctx)?;
            vec![ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::MustBeBlockedByMatching {
                    filter: ef,
                    all: false,
                },
            )]
        }
        v2::RuleRestrictionKind::CountersCantBeRemoved(_) => {
            return Err(LoweringError::Unsupported(
                "v2:rule-counters-cant-be-removed",
            ));
        }
        v2::RuleRestrictionKind::CombatDamageCantBePrevented => {
            return Err(LoweringError::Unsupported(
                "v2:rule-combat-damage-cant-be-prevented",
            ));
        }
        v2::RuleRestrictionKind::DamageNotRemovedDuringCleanup => {
            return Err(LoweringError::Unsupported(
                "v2:rule-damage-not-removed-during-cleanup",
            ));
        }
        v2::RuleRestrictionKind::DamageDoesntCauseLifeLoss => {
            return Err(LoweringError::Unsupported(
                "v2:rule-damage-doesnt-cause-life-loss",
            ));
        }
        v2::RuleRestrictionKind::CanBeTargetedIgnoringHexproof { .. } => {
            return Err(LoweringError::Unsupported(
                "v2:rule-can-be-targeted-ignoring-hexproof",
            ));
        }
        v2::RuleRestrictionKind::CombatDamageByFilterCantBePrevented(_) => {
            return Err(LoweringError::Unsupported(
                "v2:rule-combat-damage-by-filter-cant-be-prevented",
            ));
        }
        v2::RuleRestrictionKind::MustBeBlockedByExactly(_) => {
            return Err(LoweringError::Unsupported(
                "v2:rule-must-be-blocked-by-exactly",
            ));
        }
        v2::RuleRestrictionKind::CantBeAttackedExceptBy(_) => {
            unreachable!("handled before object query")
        }
        v2::RuleRestrictionKind::RevealedAndCantBePlayed => {
            let owner_rp = ctx
                .last_player_target
                .unwrap_or(ResolvingPlayer::Controller);
            let mut spec = ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::TemporaryPlayerRestriction {
                    players: AffectedPlayers::One(owner_rp),
                    kind: spellwake_engine::program::TempPlayerRestrictionKind::RevealedCardCantBePlayed,
                },
                dur,
            );
            spec.selector = Some(query);
            acc.push(Instruction::ApplyContinuous(Box::new(spec)));
            return Ok(());
        }
        v2::RuleRestrictionKind::CantBeBlockedExceptByFlyingAndChosenPile => {
            let Some((tag_id, _)) = &ctx.bindings.last_labeled_pile_tag else {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:rule-cant-be-blocked-except-by-flying-and-chosen-pile",
                ));
            };
            let Some(choice_binding) = ctx.bindings.last_option_choice_binding else {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:rule-cant-be-blocked-except-by-flying-and-chosen-pile",
                ));
            };
            vec![ResolvedPartSpec::OnlyBlockedByFlyingOrBoundPile {
                tag_id: *tag_id,
                choice_binding,
            }]
        }
        v2::RuleRestrictionKind::BlockedOnlyBySameSector => {
            return Err(LoweringError::Unsupported(
                "v2:stage4c:rule-blocked-only-by-same-sector",
            ));
        }
        v2::RuleRestrictionKind::DamageToFilterCantBePreventedOrRedirected { .. } => {
            return Err(LoweringError::Unsupported(
                "v2:stage4c:rule-damage-to-filter-cant-be-prevented-or-redirected",
            ));
        }
        v2::RuleRestrictionKind::CantBeRegenerated { .. } => {
            return Err(LoweringError::Unsupported(
                "v2:stage4c:rule-cant-be-regenerated",
            ));
        }
        v2::RuleRestrictionKind::CantPlayOrCastExpansion(_) => {
            return Err(LoweringError::Unsupported(
                "v2:stage4c:rule-cant-play-or-cast-expansion",
            ));
        }
        v2::RuleRestrictionKind::CantCastSharingColorWithMostRecentSpell => {
            return Err(LoweringError::Unsupported(
                "v2:stage4c:rule-cant-cast-sharing-color-with-most-recent-spell",
            ));
        }
        v2::RuleRestrictionKind::CantDraftRestOfRound => {
            return Err(LoweringError::Unsupported(
                "v2:stage4c:rule-cant-draft-rest-of-round",
            ));
        }
        v2::RuleRestrictionKind::CantLookAtPacksMustDraftRandom => {
            return Err(LoweringError::Unsupported(
                "v2:stage4c:rule-cant-look-at-packs-must-draft-random",
            ));
        }
        v2::RuleRestrictionKind::CantBeSetInMotion => {
            if is_plain_schemes_subject(subject) {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(StaticContinuousAbility::Restriction {
                            id: ctx.alloc_static_id(),
                            rule: StaticRestriction::SchemesCantBeSetInMotion,
                        }),
                        dur,
                    ),
                )));
                return Ok(());
            }
            return Err(LoweringError::Unsupported(
                "v2:rule-unsupported-restriction",
            ));
        }
        v2::RuleRestrictionKind::CantLeaveBattlefield => {
            vec![ResolvedPartSpec::Abilities(AbilityChange {
                cant_leave_battlefield: true,
                ..AbilityChange::default()
            })]
        }
        v2::RuleRestrictionKind::CantBecomeTappedExceptAttacking => {
            vec![ResolvedPartSpec::Abilities(AbilityChange {
                cant_become_tapped_except_attacking: true,
                ..AbilityChange::default()
            })]
        }
        v2::RuleRestrictionKind::CantBeBeamedUp
        | v2::RuleRestrictionKind::CantBeBeamedUpThisWay
        | v2::RuleRestrictionKind::CantDie
        | v2::RuleRestrictionKind::CantProduceMana => {
            return Err(LoweringError::Unsupported(
                "v2:rule-unsupported-restriction",
            ));
        }
    };

    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::resolved_parts(
            resolved_parts_query(query, acc),
            ResolvedPartsSpec(parts),
            dur,
        ),
    )));
    Ok(())
}

pub(crate) fn is_plain_schemes_subject(subject: &v2::SubjectRef) -> bool {
    let (v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)) = subject
    else {
        return false;
    };
    let is_scheme_only = f.all_types.is_empty()
        && f.any_types.is_empty()
        && f.subtypes.len() == 1
        && f.subtypes[0].eq_ignore_ascii_case("scheme");
    is_scheme_only
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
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
        && !f.any_permanent
        && !f.any_card
        && !f.any_spell
        && !f.is_ability
        && !f.is_triggered_ability
        && !f.is_source
}

fn lower_object_state_action(
    subject: &v2::SubjectRef,
    action: v2::ObjectStateAction,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match action {
        v2::ObjectStateAction::Transform => {
            require_instant_duration(duration, "v2:transform-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Orientation(OrientationOp::Transform),
                acc,
                ctx,
            )
        }
        v2::ObjectStateAction::TurnFaceUp => {
            require_instant_duration(duration, "v2:turn-face-up-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Orientation(OrientationOp::TurnFaceUp),
                acc,
                ctx,
            )
        }
        v2::ObjectStateAction::TurnFaceDown => {
            require_instant_duration(duration, "v2:turn-face-down-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Orientation(OrientationOp::TurnFaceDown),
                acc,
                ctx,
            )
        }
        v2::ObjectStateAction::Goad => {
            let goad_duration = match duration {
                v2::Duration::Instant | v2::Duration::UntilYourNextTurn => {
                    ResolvedDuration::UntilControllerNextTurn
                }
                v2::Duration::Permanent | v2::Duration::ForTheRestOfTheGame => {
                    ResolvedDuration::NoStatedDuration
                }
                other => atoms::lower_duration_with_ctx(other, ctx)
                    .map_err(|_| LoweringError::Unsupported("v2:goad-unexpected-duration"))?,
            };
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Goad {
                    by: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    duration: goad_duration,
                },
                acc,
                ctx,
            )
        }
        v2::ObjectStateAction::Regenerate => {
            if !matches!(
                duration,
                v2::Duration::Instant | v2::Duration::UntilEndOfTurn
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:regenerate-unexpected-duration",
                ));
            }
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Regenerate,
                acc,
                ctx,
            )
        }
        v2::ObjectStateAction::DoesntUntapNextUntap => {
            if matches!(
                duration,
                v2::Duration::Instant | v2::Duration::UntilYourNextTurn
            ) {
                let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
                return emit_object_mutation_selected(
                    source,
                    selection,
                    EngineObjectMutation::TapState(TapStateOp::SkipNextUntap),
                    acc,
                    ctx,
                );
            }
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let change = AbilityChange {
                doesnt_untap: true,
                ..Default::default()
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(change)]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectStateAction::MustAttackEachCombat => {
            let mut dur = duration_default_eot(duration, ctx)?;
            if dur == ResolvedDuration::UntilEndOfCombat
                && acc.instructions.iter().any(|ins| {
                    matches!(
                        ins,
                        Instruction::MutatePlayer(mp)
                            if matches!(
                                mp.op,
                                EnginePlayerMutation::TurnFlow(spellwake_engine::toolbox::TurnFlowOp::AdditionalCombat { .. })
                            )
                    )
                })
            {
                dur = ResolvedDuration::UntilEndOfTurn;
            }
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::MustAttackEachCombatIfAble,
                    )]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectStateAction::Exert => {
            require_instant_duration(duration, "v2:exert-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::TapState(TapStateOp::Exert),
                acc,
                ctx,
            )
        }
        v2::ObjectStateAction::PhaseOut => {
            if matches!(duration, v2::Duration::UntilAPlayerPlaneswalks) {
                let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
                return emit_object_mutation_selected(
                    source,
                    selection,
                    EngineObjectMutation::Orientation(OrientationOp::PhaseOutUntilPlaneswalk),
                    acc,
                    ctx,
                );
            }
            require_instant_duration(duration, "v2:phase-out-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Orientation(OrientationOp::PhaseOut),
                acc,
                ctx,
            )
        }
        v2::ObjectStateAction::Prepare => {
            if !matches!(duration, v2::Duration::Instant | v2::Duration::Permanent) {
                return Err(LoweringError::Unsupported("v2:prepare-unexpected-duration"));
            }
            if matches!(subject, v2::SubjectRef::SelfObject) {
                acc.push(Instruction::MutateObject(Box::new(
                    MutateObjectSpec::set_prepared(),
                )));
                return Ok(());
            }
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::SetPrepared),
                acc,
                ctx,
            )
        }
        v2::ObjectStateAction::AssignsNoCombatDamage => {
            let dur = duration_default_eot(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::AssignNoCombatDamage,
                    )]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectStateAction::SwitchPowerAndToughness => {
            let dur = duration_default_eot(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    query,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::SwitchPT]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectStateAction::RemoveFromCombat => {
            require_instant_duration(duration, "v2:remove-from-combat-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Combat(ObjectCombatOp::RemoveFromCombat),
                acc,
                ctx,
            )
        }
        v2::ObjectStateAction::Flip => {
            require_instant_duration(duration, "v2:flip-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Orientation(OrientationOp::Transform),
                acc,
                ctx,
            )
        }
        v2::ObjectStateAction::Suspect => {
            require_instant_duration(duration, "v2:suspect-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Counters(CounterOp::Add {
                    kind: EngineCounterKind::Suspect,
                    amount: EngineValueExpr::literal(1),
                }),
                acc,
                ctx,
            )
        }
        v2::ObjectStateAction::Detain => {
            // CR 701.29a: Until your next turn, that permanent can't attack or block and its
            // activated abilities can't be activated.
            let dur = match duration {
                v2::Duration::Instant | v2::Duration::UntilYourNextTurn => {
                    ResolvedDuration::UntilControllerNextTurn
                }
                other => atoms::lower_duration_with_ctx(other, ctx)?,
            };
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let parts = ResolvedPartsSpec(vec![
                ResolvedPartSpec::BlockingRestriction(BlockingRestriction::CannotAttackOrBlock),
                ResolvedPartSpec::Abilities(AbilityChange {
                    suppressed_activations: Some(ActivationSuppression::All),
                    ..AbilityChange::default()
                }),
            ]);
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(query, parts, dur),
            )));
            Ok(())
        }
        v2::ObjectStateAction::PutSticker => {
            require_instant_duration(duration, "v2:put-sticker-unexpected-duration")?;
            let (source, raw_selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            let selection = if matches!(subject, v2::SubjectRef::Group(_))
                && raw_selection == ZoneSelection::All
            {
                ZoneSelection::Prompt {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    min: Box::new(EngineValueExpr::literal(1)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    category: ChoiceCategory::Generic,
                    hidden: false,
                }
            } else {
                raw_selection
            };
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::PutSticker {
                    kind: EngineStickerKind::Any,
                    optional: false,
                    free: false,
                    max_ticket_cost: None,
                }),
                acc,
                ctx,
            )
        }
        v2::ObjectStateAction::NoLongerSuspected => {
            require_instant_duration(duration, "v2:no-longer-suspected-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::Counters(CounterOp::Clear {
                    kind: Some(EngineCounterKind::Suspect),
                }),
                acc,
                ctx,
            )
        }
        v2::ObjectStateAction::NoLongerSnow => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let part = ResolvedPartSpec::Type(TypeChangeSpec {
                land_subtypes: SubtypeOperation::Keep,
                supertypes: TypeOperation::Remove(BTreeSet::from([Supertype::Snow])),
                types: TypeOperation::Keep,
                subtypes: SubtypeOperation::Keep,
            });
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(vec![part]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectStateAction::BecomeSnow => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let part = ResolvedPartSpec::Type(TypeChangeSpec {
                land_subtypes: SubtypeOperation::Keep,
                supertypes: TypeOperation::Add(BTreeSet::from([Supertype::Snow])),
                types: TypeOperation::Keep,
                subtypes: SubtypeOperation::Keep,
            });
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(vec![part]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectStateAction::RemoveFromEquipmentType => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let part = ResolvedPartSpec::TypeWithSubtypes {
                base: TypeChangeSpec {
                    land_subtypes: SubtypeOperation::Keep,
                    supertypes: TypeOperation::Keep,
                    types: TypeOperation::Keep,
                    subtypes: SubtypeOperation::Keep,
                },
                artifact_subtypes: SubtypeOperation::Remove(BTreeSet::from([
                    ArtifactSubtype::Equipment,
                ])),
                enchantment_subtypes: SubtypeOperation::Keep,
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    resolved_parts_query(query, acc),
                    ResolvedPartsSpec(vec![part]),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::ObjectStateAction::UnlockDoor => {
            lower_unlock_or_lock_door(subject, false, duration, acc, ctx)
        }
        v2::ObjectStateAction::LockOrUnlockDoor => {
            lower_unlock_or_lock_door(subject, true, duration, acc, ctx)
        }
        v2::ObjectStateAction::BecomeSaddled => {
            if !matches!(
                duration,
                v2::Duration::Instant | v2::Duration::UntilEndOfTurn
            ) {
                return Err(LoweringError::Unsupported("v2:state-action-become-saddled"));
            }
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::with_selection(
                    source,
                    selection,
                    EngineObjectMutation::StateMarker(ObjectStateMarkerOp::BecomeSaddled),
                ),
            )));
            Ok(())
        }
        v2::ObjectStateAction::BecomeUnprepared => {
            if !matches!(duration, v2::Duration::Instant | v2::Duration::Permanent) {
                return Err(LoweringError::Unsupported(
                    "v2:unprepare-unexpected-duration",
                ));
            }
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::with_selection(
                    source,
                    selection,
                    EngineObjectMutation::StateMarker(ObjectStateMarkerOp::ClearPrepared),
                ),
            )));
            Ok(())
        }
        v2::ObjectStateAction::BecomeUnblocked => {
            if !matches!(
                duration,
                v2::Duration::Instant | v2::Duration::UntilEndOfCombat | v2::Duration::Permanent
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:become-unblocked-unexpected-duration",
                ));
            }
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let mut spec = ApplyContinuousSpec::combat_action(
                query,
                spellwake_engine::program::CombatActionKind::BecomeUnblocked,
            );
            spec.duration = ResolvedDuration::UntilEndOfCombat;
            acc.push(Instruction::ApplyContinuous(Box::new(spec)));
            Ok(())
        }
        v2::ObjectStateAction::BecomeBlocked => {
            if !matches!(
                duration,
                v2::Duration::Instant | v2::Duration::UntilEndOfCombat | v2::Duration::Permanent
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:become-blocked-unexpected-duration",
                ));
            }
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let mut spec = ApplyContinuousSpec::combat_action(
                query,
                spellwake_engine::program::CombatActionKind::BecomeBlocked,
            );
            spec.duration = ResolvedDuration::UntilEndOfCombat;
            acc.push(Instruction::ApplyContinuous(Box::new(spec)));
            Ok(())
        }
        v2::ObjectStateAction::RemoveAllMarkedDamage => {
            if !matches!(duration, v2::Duration::Instant | v2::Duration::Permanent) {
                return Err(LoweringError::Unsupported(
                    "v2:state-action-remove-all-marked-damage",
                ));
            }
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                query,
                EngineObjectMutation::RemoveAllMarkedDamage,
            ))));
            Ok(())
        }
        v2::ObjectStateAction::AdaptIgnoringCounters => Err(LoweringError::Unsupported(
            "v2:state-action-adapt-ignoring-counters",
        )),
        v2::ObjectStateAction::PreventDestruction => Err(LoweringError::Unsupported(
            "v2:state-action-prevent-destruction",
        )),
        v2::ObjectStateAction::Harness => {
            if !matches!(duration, v2::Duration::Instant | v2::Duration::Permanent) {
                return Err(LoweringError::Unsupported("v2:harness-unexpected-duration"));
            }
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                query,
                spellwake_engine::toolbox::ObjectMutation::StateMarker(
                    spellwake_engine::toolbox::ObjectStateMarkerOp::Harness,
                ),
            ))));
            Ok(())
        }
        v2::ObjectStateAction::Assimilate => {
            if !matches!(duration, v2::Duration::Instant | v2::Duration::Permanent) {
                return Err(LoweringError::Unsupported(
                    "v2:assimilate-unexpected-duration",
                ));
            }
            let borg_id = ctx
                .vocab
                .resolve_label("Borg")
                .ok_or(LoweringError::Unsupported("v2:assimilate-borg-subtype"))?;
            let mut added_types = BTreeSet::new();
            added_types.insert(CardType::Artifact);
            added_types.insert(CardType::Creature);
            let mut borg_subtypes = BTreeSet::new();
            borg_subtypes.insert(borg_id);
            let borg_type_part = ResolvedPartSpec::Type(TypeChangeSpec {
                land_subtypes: SubtypeOperation::Keep,
                supertypes: TypeOperation::Keep,
                types: TypeOperation::Add(added_types),
                subtypes: SubtypeOperation::Set(
                    spellwake_engine::characteristics::InstructionSubtypeOperand::Literal(
                        borg_subtypes,
                    ),
                ),
            });
            let is_non_battlefield = subject_is_non_battlefield_for_assimilate(subject, ctx);
            if is_non_battlefield {
                let prev_reveal_binding = ctx.last_scanned_binding.or(ctx.last_reveal_binding);
                let dest = v2::ZoneDest {
                    zone: v2::ZoneKind::Battlefield,
                    owner: v2::ZoneOwner::Default,
                    library_position: None,
                    library_order: None,
                    under_control: Some(v2::ZoneOwner::You),
                };
                let modifiers = v2::EntryModifiers {
                    with_counter: Some((v2::CounterKind::PlusOnePlusOne, 1)),
                    ..Default::default()
                };
                crate::v2_lowering::zone_op::lower_zone_op(
                    v2::PlayerRef::You,
                    &v2::ZoneOpKind::Move,
                    subject,
                    &[],
                    Some(&dest),
                    &modifiers,
                    None,
                    None,
                    acc,
                    ctx,
                )?;
                let assimilated_q = ctx
                    .last_moved_binding
                    .map_or(ObjectQuery::LastMoved, ObjectQuery::Bound);
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::resolved_parts(
                        assimilated_q.clone(),
                        ResolvedPartsSpec(vec![borg_type_part]),
                        ResolvedDuration::NoStatedDuration,
                    ),
                )));
                acc.push(Instruction::SetObjectTag {
                    query: Box::new(assimilated_q),
                    key: spellwake_engine::toolbox::TagKey::ResolvingSource(
                        "assimilated".to_owned(),
                    ),
                    value: Some(spellwake_engine::toolbox::TagValue::Unit),
                });
                if let Some(rev_slot) = prev_reveal_binding {
                    let rest_slot = ctx.alloc_binding()?;
                    let mut rest_spec = spellwake_engine::toolbox::ZoneOpSpec::move_all(
                        ObjectQuery::Intersect(
                            Box::new(ObjectQuery::Bound(rev_slot)),
                            Box::new(ObjectQuery::zone(
                                QueryZone::Library(Box::new(PlayerSelector::Group(
                                    spellwake_engine::program::AffectedPlayers::EachPlayer,
                                ))),
                                EngineObjectFilter::any(),
                            )),
                        ),
                        spellwake_engine::toolbox::ZoneDest::None,
                    );
                    rest_spec.bind_moved = Some(rest_slot);
                    acc.push(Instruction::ZoneOp(Box::new(rest_spec)));
                    ctx.last_unchosen_binding = Some(rest_slot);
                }
            } else {
                let query = lower_mutation_subject_query(subject, acc, ctx)?;
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::resolved_parts(
                        query.clone(),
                        ResolvedPartsSpec(vec![
                            ResolvedPartSpec::Control(
                                spellwake_engine::characteristics::ControlRecipient::ResolvingController,
                            ),
                            borg_type_part,
                        ]),
                        ResolvedDuration::NoStatedDuration,
                    ),
                )));
                acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    query.clone(),
                    EngineObjectMutation::Counters(CounterOp::Add {
                        kind: spellwake_engine::effects::CounterKind::PlusOne,
                        amount: EngineValueExpr::Literal(1.into()),
                    }),
                ))));
                acc.push(Instruction::SetObjectTag {
                    query: Box::new(query),
                    key: spellwake_engine::toolbox::TagKey::ResolvingSource(
                        "assimilated".to_owned(),
                    ),
                    value: Some(spellwake_engine::toolbox::TagValue::Unit),
                });
            }
            Ok(())
        }
        v2::ObjectStateAction::PhaseIn => {
            require_instant_duration(duration, "v2:phase-in-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::with_selection(
                    source,
                    selection,
                    EngineObjectMutation::Orientation(OrientationOp::PhaseIn),
                ),
            )));
            Ok(())
        }
        v2::ObjectStateAction::NoLongerGoaded => {
            require_instant_duration(duration, "v2:no-longer-goaded-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::with_selection(
                    source,
                    selection,
                    EngineObjectMutation::StateMarker(ObjectStateMarkerOp::ClearGoaded),
                ),
            )));
            Ok(())
        }
        v2::ObjectStateAction::TurnOver => {
            require_instant_duration(duration, "v2:turn-over-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::with_selection(
                    source,
                    selection,
                    EngineObjectMutation::Orientation(OrientationOp::TurnOver),
                ),
            )));
            Ok(())
        }
        v2::ObjectStateAction::Abandon => {
            if matches!(duration, v2::Duration::UntilEndOfCombat)
                && matches!(subject, v2::SubjectRef::SelfObject)
            {
                let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
                let abandon_body = ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::with_selection(
                            source,
                            selection,
                            EngineObjectMutation::StateMarker(ObjectStateMarkerOp::Abandon),
                        ),
                    ))],
                );
                acc.push(Instruction::ScheduleDelayedStepTrigger {
                    step: spellwake_engine::turn::StepTarget::Exact(
                        spellwake_engine::turn::Step::EndCombat,
                    ),
                    own_step_only: false,
                    step_owner: None,
                    skip_current_turn: false,
                    expires_end_of_turn: false,
                    body: Box::new(abandon_body),
                });
                return Ok(());
            }
            require_instant_duration(duration, "v2:abandon-unexpected-duration")?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::with_selection(
                    source,
                    selection,
                    EngineObjectMutation::StateMarker(ObjectStateMarkerOp::Abandon),
                ),
            )));
            Ok(())
        }
    }
}

fn lower_unlock_or_lock_door(
    subject: &v2::SubjectRef,
    allow_lock: bool,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let dur_err = if allow_lock {
        "v2:lock-or-unlock-door-unexpected-duration"
    } else {
        "v2:unlock-door-unexpected-duration"
    };
    require_instant_duration(duration, dur_err)?;
    let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
    match selection {
        ZoneSelection::All => {
            if matches!(
                source,
                ObjectQuery::Source | ObjectQuery::AttachedHost | ObjectQuery::TriggerSubject
            ) {
                acc.push(Instruction::MutateObject(Box::new(
                    MutateObjectSpec::unlock_door(source, None, allow_lock),
                )));
            } else {
                let bind_item = ctx.alloc_binding()?;
                acc.push(Instruction::ForEach {
                    query: Box::new(source),
                    bind_item,
                    body: Box::new(ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutateObject(Box::new(
                            MutateObjectSpec::unlock_door(
                                ObjectQuery::Bound(bind_item),
                                None,
                                allow_lock,
                            ),
                        ))],
                    )),
                });
            }
            Ok(())
        }
        ZoneSelection::Prompt {
            chooser,
            min,
            max,
            constraint,
            category,
            hidden,
        } => {
            let slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser,
                domain: PromptDomain::Objects {
                    query: source,
                    min,
                    max,
                    constraint,
                    max_total_power: None,
                    min_total_power: None,
                    hidden,
                    append_bindings: false,
                },
                category,
                bind_to: slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            let bind_item = ctx.alloc_binding()?;
            acc.push(Instruction::ForEach {
                query: Box::new(ObjectQuery::Bound(slot)),
                bind_item,
                body: Box::new(ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::unlock_door(
                            ObjectQuery::Bound(bind_item),
                            None,
                            allow_lock,
                        ),
                    ))],
                )),
            });
            ctx.last_moved_binding = Some(slot);
            Ok(())
        }
        ZoneSelection::Random { .. } => Err(LoweringError::Unsupported(
            "v2:unlock-door-random-selection",
        )),
    }
}

fn lower_object_keyword_action(
    subject: &v2::SubjectRef,
    kind: v2::ObjectKeywordAction,
    amount: &v2::ValueExpr,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    require_instant_duration(duration, "v2:object-keyword-action-duration")?;
    match kind {
        v2::ObjectKeywordAction::Monstrosity => {
            if !matches!(subject, v2::SubjectRef::SelfObject) {
                return Err(LoweringError::Unsupported("v2:monstrosity-non-self"));
            }
            effect::register_value_expr_player_targets(amount, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::monstrosity(amt),
            )));
            Ok(())
        }
        v2::ObjectKeywordAction::Explore => {
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            if value::lower_value_const(amount) == Some(1) {
                acc.push(Instruction::MutateObject(Box::new(
                    MutateObjectSpec::explore(query),
                )));
                Ok(())
            } else if !query.uses_target() {
                effect::register_value_expr_player_targets(amount, acc, ctx)?;
                let count = value::lower_value_expr(amount, ctx)?;
                let body = ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(
                        MutateObjectSpec::explore(query),
                    ))],
                );
                acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec::counted(
                    count, body,
                ))));
                Ok(())
            } else {
                Err(LoweringError::Unsupported("v2:explore-multi-targeted"))
            }
        }
        v2::ObjectKeywordAction::Adapt => {
            // CR 701.43a: If this permanent has no +1/+1 counters on it, put N +1/+1 counters on it.
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let counter_subject = match &query {
                ObjectQuery::Source => CounterSubjectRef::AbilitySource,
                ObjectQuery::Targets => CounterSubjectRef::TargetObject,
                ObjectQuery::TriggerSubject => CounterSubjectRef::TriggerSubject,
                ObjectQuery::AttachedHost => CounterSubjectRef::AttachedHost,
                _ => {
                    return Err(LoweringError::Unsupported("v2:object-keyword-action-adapt"));
                }
            };
            effect::register_value_expr_player_targets(amount, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            let cond = EngineConditionExpr::Or(vec![
                EngineConditionExpr::Compare {
                    left: Box::new(EngineValueExpr::CounterCount {
                        subject: counter_subject,
                        kind: Some(EngineCounterKind::PlusOne),
                    }),
                    op: Comparison::Equal,
                    right: Box::new(EngineValueExpr::literal(0)),
                },
                EngineConditionExpr::Compare {
                    left: Box::new(EngineValueExpr::StateTrackInt(Box::new(
                        spellwake_engine::toolbox::StateTrackKeySpec {
                            scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                                query.clone(),
                            )),
                            name: "adapt_ignore_plus_one".to_owned(),
                        },
                    ))),
                    op: Comparison::GreaterOrEqual,
                    right: Box::new(EngineValueExpr::literal(1)),
                },
            ]);
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(cond),
                destination: 0,
            });
            emit_object_mutation(
                query.clone(),
                EngineObjectMutation::Counters(CounterOp::Add {
                    kind: EngineCounterKind::PlusOne,
                    amount: amt,
                }),
                acc,
                ctx,
            )?;
            acc.push(Instruction::UpdateStateTrack {
                key: Box::new(spellwake_engine::toolbox::StateTrackKeySpec {
                    scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(query)),
                    name: "adapt_ignore_plus_one".to_owned(),
                }),
                op: spellwake_engine::toolbox::StateTrackOp::SetInt(Box::new(
                    EngineValueExpr::literal(0),
                )),
            });
            let after_add = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = after_add;
            }
            Ok(())
        }
        v2::ObjectKeywordAction::Endure => {
            // CR 701.62a: To have a creature endure N, its controller chooses whether to put
            // N +1/+1 counters on it or create an N/N white Spirit creature token.
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let (chooser_rp, recipients) = match &query {
                ObjectQuery::Source => (ResolvingPlayer::Controller, TokenRecipients::Controller),
                ObjectQuery::Targets => (
                    ResolvingPlayer::TargetController,
                    TokenRecipients::Player(ResolvingPlayer::TargetController),
                ),
                ObjectQuery::TriggerSubject => (
                    ResolvingPlayer::TriggerSubjectController,
                    TokenRecipients::Player(ResolvingPlayer::TriggerSubjectController),
                ),
                ObjectQuery::AttachedHost => (
                    ResolvingPlayer::AttachedHostController,
                    TokenRecipients::Player(ResolvingPlayer::AttachedHostController),
                ),
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:object-keyword-action-endure",
                    ));
                }
            };
            effect::register_value_expr_player_targets(amount, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            let spirit = ctx
                .lookup_creature_type("Spirit")
                .ok_or(LoweringError::Unsupported("v2:endure-missing-spirit-type"))?;
            let (printed_pt, base_size) = if let Some(n) = value::lower_value_const(amount)
                && n >= 0
            {
                (
                    (
                        RulesInteger::from(i64::from(n)),
                        RulesInteger::from(i64::from(n)),
                    ),
                    None,
                )
            } else {
                (
                    (RulesInteger::from(0), RulesInteger::from(0)),
                    Some(TokenSize::AtCreation(amt.clone())),
                )
            };
            let mut tok_prog =
                Program::creature(None, printed_pt.0, printed_pt.1, BTreeSet::from([spirit]));
            tok_prog.effect_defined_colors = Some(BTreeSet::from([Color::White]));
            let definition = TokenDefinition::new(
                tok_prog,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Creature(spirit)],
                },
                ctx.vocab,
            )
            .map_err(|_| LoweringError::Unsupported("v2:endure-token-def"))?;
            let creation = TokenCreation {
                enters_tapped: false,
                definition,
                amount: EngineValueExpr::literal(1),
                base_size,
                recipients,
                attacking_defender: None,
            };
            let branch_counters = ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    query.clone(),
                    EngineObjectMutation::Counters(CounterOp::Add {
                        kind: EngineCounterKind::PlusOne,
                        amount: amt,
                    }),
                )))],
            );
            let branch_token = ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::CreateTokens {
                    creations: vec![creation.clone()],
                }],
            );
            let bind_to = ctx.alloc_binding()?;
            // CR 701.63a: If the enduring permanent is no longer on the battlefield when
            // Endure resolves, its controller must create the N/N white Spirit token without
            // choosing counters.
            let on_battlefield = EngineConditionExpr::NonEmpty(Box::new(ObjectQuery::Intersect(
                Box::new(query),
                Box::new(ObjectQuery::ZoneScan {
                    zone: QueryZone::Battlefield,
                    filter: Box::new(spellwake_engine::program::ObjectFilter::any()),
                    slice: QuerySlice::All,
                }),
            )));
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(on_battlefield),
                destination: 0,
            });
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(chooser_rp),
                domain: PromptDomain::Options {
                    labels: vec![
                        "Put +1/+1 counters on it".to_string(),
                        "Create a white Spirit creature token".to_string(),
                    ],
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                    secret: false,
                    exclude_used_on_source: false,
                    dynamic_count: None,
                },
                category: ChoiceCategory::Generic,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: vec![branch_counters, branch_token],
            })));
            let jump_idx = acc.instructions.len();
            acc.push(Instruction::Jump { destination: 0 });
            let off_bf_start = acc.instructions.len();
            acc.push(Instruction::CreateTokens {
                creations: vec![creation],
            });
            let after_all = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = off_bf_start;
            }
            if let Some(Instruction::Jump { destination }) = acc.instructions.get_mut(jump_idx) {
                *destination = after_all;
            }
            Ok(())
        }
    }
}

fn lower_player_action(
    player: v2::PlayerRef,
    action: v2::PlayerActionKind,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match action {
        v2::PlayerActionKind::PassTheBall => {
            require_instant_duration(duration, "v2:pass-the-ball-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::KeywordAction(PlayerKeywordAction::PassTheBall),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::Proliferate => {
            require_instant_duration(duration, "v2:proliferate-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::KeywordAction(PlayerKeywordAction::Proliferate),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::TimeTravel => {
            // CR 701.54a: For each suspended card the player owns in exile and each permanent
            // the player controls with a time counter on it, independently choose to put a
            // time counter on it (pile 0), remove a time counter from it (pile 1), or leave
            // it unchanged (pile 2).
            require_instant_duration(duration, "v2:time-travel-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let ctrl_rel = match player {
                v2::PlayerRef::You => Some(ast::ControllerRelation::You),
                v2::PlayerRef::TargetPlayer => Some(ast::ControllerRelation::TargetPlayer),
                v2::PlayerRef::TargetOpponent => Some(ast::ControllerRelation::TargetOpponent),
                v2::PlayerRef::ActivePlayer => Some(ast::ControllerRelation::ActivePlayer),
                v2::PlayerRef::DefendingPlayer => Some(ast::ControllerRelation::DefendingPlayer),
                v2::PlayerRef::ThatPlayer => Some(ast::ControllerRelation::ThatPlayer),
                _ => return Err(LoweringError::Unsupported("v2:time-travel-player")),
            };
            let bf_filter = filter::lower_object_filter(
                &v2::ObjectFilter {
                    controller: ctrl_rel,
                    predicates: vec![v2::FilterPredicate::HasCounterKind(v2::CounterKind::Time)],
                    ..Default::default()
                },
                ctx,
            )?;
            let exile_filter = filter::lower_object_filter(
                &v2::ObjectFilter {
                    flags: v2::FilterFlags::SUSPENDED,
                    ..Default::default()
                },
                ctx,
            )?;
            let candidates = ObjectQuery::Union(vec![
                ObjectQuery::ZoneScan {
                    zone: QueryZone::Battlefield,
                    filter: Box::new(bf_filter),
                    slice: QuerySlice::All,
                },
                ObjectQuery::ZoneScan {
                    zone: QueryZone::ExileOwnedBy(Box::new(ps.clone())),
                    filter: Box::new(exile_filter),
                    slice: QuerySlice::All,
                },
            ]);
            let slot = ctx.alloc_binding()?;
            let part_tag = spellwake_engine::toolbox::TagKey::ResolvingInstance(format!(
                "v2:time-travel:{}",
                slot.0
            ));
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps,
                domain: PromptDomain::Partition {
                    query: candidates,
                    pile_count: 3,
                    min_per_pile: 0,
                },
                category: ChoiceCategory::Generic,
                bind_to: slot,
                bind_unchosen: None,
                tag_partition: Some(part_tag.clone()),
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            let add_query = ObjectQuery::Tagged {
                key: part_tag.clone(),
                value: Some(spellwake_engine::toolbox::TagValue::Int(
                    spellwake_contracts::RulesInteger::from(0),
                )),
                zone: None,
                filter: None,
            };
            let remove_query = ObjectQuery::Tagged {
                key: part_tag.clone(),
                value: Some(spellwake_engine::toolbox::TagValue::Int(
                    spellwake_contracts::RulesInteger::from(1),
                )),
                zone: None,
                filter: None,
            };
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                add_query,
                EngineObjectMutation::Counters(CounterOp::Add {
                    kind: EngineCounterKind::Time,
                    amount: EngineValueExpr::literal(1),
                }),
            ))));
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                remove_query,
                EngineObjectMutation::Counters(CounterOp::Remove {
                    kind: Some(EngineCounterKind::Time),
                    amount: EngineValueExpr::literal(1),
                }),
            ))));
            acc.push(Instruction::SetObjectTag {
                query: Box::new(ObjectQuery::Tagged {
                    key: part_tag.clone(),
                    value: None,
                    zone: None,
                    filter: None,
                }),
                key: part_tag,
                value: None,
            });
            Ok(())
        }
        v2::PlayerActionKind::Populate => {
            require_instant_duration(duration, "v2:populate-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::KeywordAction(PlayerKeywordAction::Populate),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::Manifest => {
            require_instant_duration(duration, "v2:manifest-duration")?;
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::manifest_top(rp, EngineValueExpr::literal(1)),
            )));
            Ok(())
        }
        v2::PlayerActionKind::ManifestDread => {
            require_instant_duration(duration, "v2:manifest-dread-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::LibraryTop(LibraryTopAction::ManifestDread),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::VentureIntoDungeon => {
            require_instant_duration(duration, "v2:venture-duration")?;
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::venture_into_dungeon(rp, false),
            )));
            Ok(())
        }
        v2::PlayerActionKind::VentureIntoUndercity => {
            require_instant_duration(duration, "v2:venture-duration")?;
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::venture_into_dungeon(rp, true),
            )));
            Ok(())
        }
        v2::PlayerActionKind::RingTemptsYou => {
            require_instant_duration(duration, "v2:ring-tempts-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::Designation(PlayerDesignationOp::RingTemptsYou),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::FlipCoin => {
            require_instant_duration(duration, "v2:flip-coin-duration")?;
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::flip_coins(rp, CoinFlipMode::Single, None, None, None),
            )));
            Ok(())
        }
        v2::PlayerActionKind::Clash => {
            require_instant_duration(duration, "v2:clash-duration")?;
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::clash(rp),
            )));
            Ok(())
        }
        v2::PlayerActionKind::BecomeMonarch => {
            require_instant_duration(duration, "v2:monarch-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::become_monarch(ps),
            )));
            Ok(())
        }
        v2::PlayerActionKind::ExtraTurn => {
            require_instant_duration(duration, "v2:extra-turn-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::take_extra_turn(ps),
            )));
            Ok(())
        }
        v2::PlayerActionKind::SkipNextTurn => {
            require_instant_duration(duration, "v2:skip-next-turn-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::skip_turns(ps, EngineValueExpr::literal(1)),
            )));
            Ok(())
        }
        v2::PlayerActionKind::WinGame => {
            require_instant_duration(duration, "v2:win-game-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::win_game(ps),
            )));
            Ok(())
        }
        v2::PlayerActionKind::LoseGame => {
            require_instant_duration(duration, "v2:lose-game-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::lose_game(ps),
            )));
            Ok(())
        }
        v2::PlayerActionKind::TakeInitiative => {
            require_instant_duration(duration, "v2:take-initiative-duration")?;
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::take_initiative(rp),
            )));
            Ok(())
        }
        v2::PlayerActionKind::OpenAttraction => {
            require_instant_duration(duration, "v2:open-attraction-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::SideDeckOp(Box::new(SideDeckOpSpec {
                owner: Some(ps),
                kind: SideDeckKind::Attraction,
                op: SideDeckOpKind::OpenToBattlefield,
                bind_succeeded: None,
            })));
            Ok(())
        }
        v2::PlayerActionKind::NoMaxHandSize => {
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let draw_rule = match player {
                v2::PlayerRef::You => StaticDrawRule::NoMaximumHandSize,
                v2::PlayerRef::EachPlayer => StaticDrawRule::AllPlayersNoMaximumHandSize,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:no-max-hand-size-player-scope",
                    ));
                }
            };
            let id = ctx.alloc_static_id();
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::DrawRule {
                        id,
                        rule: draw_rule,
                    }),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::PlayerActionKind::Forage => {
            require_instant_duration(duration, "v2:forage-duration")?;
            lower_inline_pay_cost(player, &v2::Cost::Forage, acc, ctx)
        }
        v2::PlayerActionKind::Learn => {
            require_instant_duration(duration, "v2:learn-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::learn(ps),
            )));
            Ok(())
        }
        v2::PlayerActionKind::KeepManaAcrossSteps => {
            let players = match player {
                v2::PlayerRef::You => PlayerRelation::Controller,
                v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent => {
                    PlayerRelation::Opponent
                }
                v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => {
                    PlayerRelation::AnyParticipant
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:player-action-keep-mana-across-steps",
                    ));
                }
            };
            let _ = players;
            Err(LoweringError::Unsupported(
                "v2:player-action-keep-mana-across-steps",
            ))
        }
        v2::PlayerActionKind::RepeatProcessOnce => Err(LoweringError::Unsupported(
            "v2:player-action-repeat-process-once",
        )),
        v2::PlayerActionKind::Recruit => {
            require_instant_duration(duration, "v2:recruit-unexpected-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let human = ctx
                .lookup_creature_type("Human")
                .ok_or(LoweringError::Unsupported("v2:player-action-recruit"))?;
            let soldier = ctx
                .lookup_creature_type("Soldier")
                .ok_or(LoweringError::Unsupported("v2:player-action-recruit"))?;
            acc.push(Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                ps.clone(),
                EngineValueExpr::literal(1),
            ))));
            let discard_slot = ctx.alloc_binding()?;
            let mut discard_spec = ZoneOpSpec::simple(
                ObjectQuery::zone(
                    QueryZone::Hand(Box::new(ps.clone())),
                    EngineObjectFilter::any(),
                ),
                ZoneSelection::Prompt {
                    chooser: ps.clone(),
                    min: Box::new(EngineValueExpr::literal(1)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    category: ChoiceCategory::Generic,
                    hidden: false,
                },
                EngineZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Discard,
                },
            );
            discard_spec.bind_moved = Some(discard_slot);
            acc.push(Instruction::ZoneOp(Box::new(discard_spec)));
            ctx.last_moved_binding = Some(discard_slot);
            let nonland_clause = ObjectClause {
                forbidden_types: EngineCardTypeMask::from_card_type(CardType::Land),
                ..ObjectClause::default()
            };
            let nonland_filter = EngineObjectFilter::Clause(nonland_clause);
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::AnyMatch {
                    query: Box::new(ObjectQuery::Bound(discard_slot)),
                    filter: Box::new(nonland_filter),
                }),
                destination: 0,
            });
            let mut tok_prog = Program::creature(
                None,
                RulesInteger::from(1),
                RulesInteger::from(1),
                BTreeSet::from([human, soldier]),
            );
            tok_prog.effect_defined_colors = Some(BTreeSet::from([Color::White]));
            let definition = TokenDefinition::new(
                tok_prog,
                TokenName::Default {
                    ordered_subtypes: vec![
                        TokenSubtype::Creature(human),
                        TokenSubtype::Creature(soldier),
                    ],
                },
                ctx.vocab,
            )
            .map_err(|_| LoweringError::Unsupported("v2:player-action-recruit"))?;
            let recipients = match &ps {
                PlayerSelector::Resolving(rp) => TokenRecipients::Player(*rp),
                PlayerSelector::Group(AffectedPlayers::EachPlayer) => TokenRecipients::EachPlayer,
                PlayerSelector::Group(AffectedPlayers::EachOpponent) => {
                    TokenRecipients::EachOpponent
                }

                _ => {
                    return Err(LoweringError::Unsupported("v2:player-action-recruit"));
                }
            };
            acc.push(Instruction::CreateTokens {
                creations: vec![TokenCreation {
                    enters_tapped: false,
                    definition,
                    amount: EngineValueExpr::literal(1),
                    base_size: None,
                    recipients,
                    attacking_defender: None,
                }],
            });
            let after_idx = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = after_idx;
            }
            Ok(())
        }
        v2::PlayerActionKind::FlashbackCostEqualsManaCost => Err(LoweringError::Unsupported(
            "v2:player-action-flashback-cost-equals-mana-cost",
        )),
        v2::PlayerActionKind::SpendManaAsAnyColor | v2::PlayerActionKind::SpendManaAsAnyType => {
            let is_any_type = matches!(action, v2::PlayerActionKind::SpendManaAsAnyType);
            if let Some(Instruction::ApplyContinuous(spec)) = acc.instructions.last_mut()
                && let ContinuousPayload::PlayPermission {
                    any_color,
                    any_type,
                    ..
                } = &mut spec.payload
            {
                *any_color = true;
                *any_type |= is_any_type;
                return Ok(());
            }
            if let Some(Instruction::ForEach { body, .. }) = acc.instructions.last_mut() {
                let mut patched = false;
                for ins in &mut body.instructions {
                    if let Instruction::ApplyContinuous(spec) = ins
                        && let ContinuousPayload::PlayPermission {
                            any_color,
                            any_type,
                            ..
                        } = &mut spec.payload
                    {
                        *any_color = true;
                        *any_type |= is_any_type;
                        patched = true;
                    }
                }
                if patched {
                    return Ok(());
                }
            }
            let rel = match player {
                v2::PlayerRef::You => PlayerRelation::Controller,
                v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent => {
                    PlayerRelation::Opponent
                }
                v2::PlayerRef::EachPlayer
                | v2::PlayerRef::AnyPlayer
                | v2::PlayerRef::ThatPlayer
                | v2::PlayerRef::ItsController => PlayerRelation::AnyParticipant,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:player-action-spend-mana-as-any-type",
                    ));
                }
            };
            let dur = duration_default_eot(duration, ctx)?;
            let id = ctx.alloc_static_id();
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(StaticContinuousAbility::Modifier {
                        id,
                        rule: StaticModifierRule::SpendManaAsAnyColor {
                            player: rel,
                            filter: None,
                            ability_source: None,
                            any_type: is_any_type,
                        },
                    }),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::PlayerActionKind::ChooseSameModeMultiple => Err(LoweringError::Unsupported(
            "v2:player-action-choose-same-mode-multiple",
        )),
        v2::PlayerActionKind::XCantBeZero => Err(LoweringError::Unsupported(
            "v2:player-action-x-cant-be-zero",
        )),
        v2::PlayerActionKind::LifeTotalCantChange => {
            if matches!(duration, v2::Duration::Instant) {
                return Err(LoweringError::Unsupported(
                    "v2:player-action-life-total-cant-change",
                ));
            }
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let players = atoms::lower_affected_players(player, acc, ctx)?;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static_for_players(
                        StaticContinuousAbility::Restriction {
                            id: ctx.alloc_static_id(),
                            rule: StaticRestriction::ControllerLifeTotalCantChange {
                                damage_only: false,
                            },
                        },
                        players,
                    ),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::PlayerActionKind::BecomeNight => {
            require_instant_duration(duration, "v2:become-night-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::Designation(PlayerDesignationOp::SetDayNight(
                    DayNight::Night,
                )),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::BecomeDay => {
            require_instant_duration(duration, "v2:become-day-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::Designation(PlayerDesignationOp::SetDayNight(DayNight::Day)),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::LoseAllUnspentMana => {
            require_instant_duration(duration, "v2:player-action-lose-all-unspent-mana")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::EmptyManaPool,
            ))));
            Ok(())
        }
        v2::PlayerActionKind::ForceActivateAllLandManaAbilities => {
            require_instant_duration(
                duration,
                "v2:player-action-force-activate-all-land-mana-abilities",
            )?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::KeywordAction(
                    spellwake_engine::toolbox::PlayerKeywordAction::ForceActivateAllLandManaAbilities,
                ),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::IgnoreThisEffect => Err(LoweringError::Unsupported(
            "v2:player-action-ignore-this-effect",
        )),
        v2::PlayerActionKind::DoubleAllUnspentMana => Err(LoweringError::Unsupported(
            "v2:player-action-double-all-unspent-mana",
        )),
        v2::PlayerActionKind::ReverseTurnOrder => {
            require_instant_duration(duration, "v2:player-action-reverse-turn-order")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::TurnFlow(
                    spellwake_engine::toolbox::TurnFlowOp::ReverseTurnOrder,
                ),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::RollAgain => {
            Err(LoweringError::Unsupported("v2:player-action-roll-again"))
        }
        v2::PlayerActionKind::DoTheSame => {
            Err(LoweringError::Unsupported("v2:player-action-do-the-same"))
        }
        v2::PlayerActionKind::AddManaLostThisWay => {
            require_instant_duration(duration, "v2:player-action-add-mana-lost-this-way")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::KeywordAction(
                    spellwake_engine::toolbox::PlayerKeywordAction::AddManaLostThisWay,
                ),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::EndCombatPhase => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::TurnFlow(
                    spellwake_engine::toolbox::TurnFlowOp::EndCombatPhase,
                ),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::ChooseHowPlayersVote => {
            if !matches!(
                duration,
                v2::Duration::UntilEndOfTurn | v2::Duration::Instant
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:player-action-choose-how-players-vote",
                ));
            }
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::TurnFlow(
                    spellwake_engine::toolbox::TurnFlowOp::ChooseHowPlayersVote,
                ),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::Planeswalk => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::Designation(
                    spellwake_engine::toolbox::PlayerDesignationOp::Planeswalk,
                ),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::ChaosEnsues => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::Designation(
                    spellwake_engine::toolbox::PlayerDesignationOp::ChaosEnsues,
                ),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::RollPlanarDie => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::Designation(
                    spellwake_engine::toolbox::PlayerDesignationOp::RollPlanarDie,
                ),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::RollToVisitAttractions => {
            require_instant_duration(duration, "v2:roll-to-visit-attractions-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::KeywordAction(
                    spellwake_engine::toolbox::PlayerKeywordAction::RollToVisitAttractions,
                ),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::ClaimAttractionPrize => {
            require_instant_duration(duration, "v2:claim-attraction-prize-duration")?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::KeywordAction(
                    spellwake_engine::toolbox::PlayerKeywordAction::ClaimAttractionPrize,
                ),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::DoubleVariableX => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::KeywordAction(
                    spellwake_engine::toolbox::PlayerKeywordAction::DoubleTriggerSpellX,
                ),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::SetVariableX(val) => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::KeywordAction(
                    spellwake_engine::toolbox::PlayerKeywordAction::SetTriggerStackX(val),
                ),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::DoubleLifeStakesWithEachFlip => Err(LoweringError::Unsupported(
            "v2:stage4c:player-action-double-life-stakes-with-each-flip",
        )),
        v2::PlayerActionKind::DecideWhetherToFlipAgain => Err(LoweringError::Unsupported(
            "v2:stage4c:player-action-decide-whether-to-flip-again",
        )),
        v2::PlayerActionKind::TargetsRemainUnchanged => Err(LoweringError::Unsupported(
            "v2:stage4c:player-action-targets-remain-unchanged",
        )),
        v2::PlayerActionKind::RerollStoredResults => {
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(rp),
                EnginePlayerMutation::RandomEvent(
                    spellwake_engine::toolbox::RandomEventOp::RerollStoredResults {
                        target: Box::new(ObjectQuery::Source),
                    },
                ),
            ))));
            Ok(())
        }
        v2::PlayerActionKind::HideAtLeastOneItem => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::KeywordAction(
                    spellwake_engine::toolbox::PlayerKeywordAction::SecretChoice {
                        domain: spellwake_engine::toolbox::SecretChoiceDomain::Number { min: 1 },
                        include_target_player: false,
                    },
                ),
            ))));
            ctx.bindings.has_secret_number_choice = true;
            Ok(())
        }
        v2::PlayerActionKind::RevealChoicesSimultaneously
        | v2::PlayerActionKind::DetermineHighestAndLowest => Ok(()),
        v2::PlayerActionKind::DraftAdditionalCard => Err(LoweringError::Unsupported(
            "v2:stage4c:player-action-draft-additional-card",
        )),
        v2::PlayerActionKind::RemoveFromDraftFaceDown => Err(LoweringError::Unsupported(
            "v2:stage4c:player-action-remove-from-draft-face-down",
        )),
        v2::PlayerActionKind::RemoveFromDraftFaceUp => Err(LoweringError::Unsupported(
            "v2:stage4c:player-action-remove-from-draft-face-up",
        )),
        v2::PlayerActionKind::AddBoosterPackToDraft => Err(LoweringError::Unsupported(
            "v2:stage4c:player-action-add-booster-pack-to-draft",
        )),
        v2::PlayerActionKind::DraftEntireBoosterPack => Err(LoweringError::Unsupported(
            "v2:stage4c:player-action-draft-entire-booster-pack",
        )),
        v2::PlayerActionKind::PassNextBoosterWithoutDrafting => Err(LoweringError::Unsupported(
            "v2:stage4c:player-action-pass-next-booster-without-drafting",
        )),
        v2::PlayerActionKind::OfferCardInPoolExchange => Err(LoweringError::Unsupported(
            "v2:stage4c:player-action-offer-card-in-pool-exchange",
        )),
        v2::PlayerActionKind::AcceptOneOffer => Err(LoweringError::Unsupported(
            "v2:stage4c:player-action-accept-one-offer",
        )),
        v2::PlayerActionKind::LoseSelfEmblem => {
            let players = effect::lower_player_selector(player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                players,
                EnginePlayerMutation::RemoveSourceEmblem,
            ))));
            Ok(())
        }
        v2::PlayerActionKind::ApplyIndicatedDieTableResult => {
            let has_roll = acc.instructions.iter().any(|ins| {
                matches!(
                    ins,
                    Instruction::MutatePlayer(spec)
                        if matches!(
                            spec.op,
                            EnginePlayerMutation::RandomEvent(
                                spellwake_engine::toolbox::RandomEventOp::RollDie { .. }
                            )
                        )
                )
            });
            if !has_roll {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:player-action-circle-two-colors",
                ));
            }
            ctx.pending_die_table_dispatch = true;
            Ok(())
        }
        v2::PlayerActionKind::CircleTwoColors => Err(LoweringError::Unsupported(
            "v2:stage4c:player-action-circle-two-colors",
        )),
    }
}

fn lower_scaled_player_action(
    player: v2::PlayerRef,
    kind: v2::ScaledPlayerAction,
    amount: &v2::ValueExpr,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    require_instant_duration(duration, "v2:scaled-player-action-duration")?;
    effect::register_value_expr_player_targets(amount, acc, ctx)?;
    match kind {
        v2::ScaledPlayerAction::Scry => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::LibraryTop(LibraryTopAction::Scry(amt)),
            ))));
            Ok(())
        }
        v2::ScaledPlayerAction::Surveil => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::LibraryTop(LibraryTopAction::Surveil(amt)),
            ))));
            Ok(())
        }
        v2::ScaledPlayerAction::Investigate => {
            let clue_def = token::lower_predefined_token_def(v2::PredefinedToken::Clue, ctx.vocab)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            let recipients = match player {
                v2::PlayerRef::You => TokenRecipients::Controller,
                v2::PlayerRef::EachPlayer => TokenRecipients::EachPlayer,
                v2::PlayerRef::EachOpponent => TokenRecipients::EachOpponent,
                other => TokenRecipients::Player(atoms::lower_resolving_player(other, acc, ctx)?),
            };
            acc.push(Instruction::CreateTokens {
                creations: vec![TokenCreation {
                    enters_tapped: false,
                    definition: clue_def,
                    amount: amt,
                    base_size: None,
                    recipients,
                    attacking_defender: None,
                }],
            });
            Ok(())
        }
        v2::ScaledPlayerAction::Incubate => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::KeywordAction(PlayerKeywordAction::Incubate { count: amt }),
            ))));
            Ok(())
        }
        v2::ScaledPlayerAction::Discover => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::StackOp(Box::new(StackOpSpec::discover_for(
                ps, amt,
            ))));
            ctx.last_zone_put = Some((
                v2::ZoneKind::Exile,
                crate::v2_lowering::ctx::ZonePutTracker::LastActionSucceeded,
            ));
            Ok(())
        }
        v2::ScaledPlayerAction::Bolster => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            if let Some(val) = value::lower_value_const(amount) {
                let n = u16::try_from(val)
                    .map_err(|_| LoweringError::Unsupported("v2:bolster-amount-range"))?;
                acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    ps,
                    EnginePlayerMutation::KeywordAction(PlayerKeywordAction::Bolster(n)),
                ))));
                let chosen_slot = ctx.alloc_binding()?;
                let mut bind_spec =
                    ZoneOpSpec::move_all(ObjectQuery::LastMoved, EngineZoneDest::None);
                bind_spec.bind_moved = Some(chosen_slot);
                acc.push(Instruction::ZoneOp(Box::new(bind_spec)));
                ctx.last_moved_binding = Some(chosen_slot);
                return Ok(());
            }
            effect::register_value_expr_player_targets(amount, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            let scope = v2::ObjectFilter {
                any_types: ast::CardTypeMask::CREATURE,
                controller: Some(ast::ControllerRelation::You),
                ..Default::default()
            };
            let mut least_f = scope.clone();
            least_f.predicates.push(v2::FilterPredicate::LeastStat {
                stat: ast::StatKind::Toughness,
                scope: Box::new(scope),
            });
            let ef = filter::lower_object_filter(&least_f, ctx)?;
            let chosen_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps.clone(),
                domain: PromptDomain::Objects {
                    query: ObjectQuery::zone(QueryZone::BattlefieldControlledBy(Box::new(ps)), ef),
                    min: Box::new(EngineValueExpr::literal(1)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    max_total_power: None,
                    min_total_power: None,
                    hidden: false,
                    append_bindings: false,
                },
                category: ChoiceCategory::Generic,
                bind_to: chosen_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            let plus_one = atoms::lower_counter_kind(&v2::CounterKind::PlusOnePlusOne)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Bound(chosen_slot),
                EngineObjectMutation::Counters(CounterOp::Add {
                    kind: plus_one,
                    amount: amt,
                }),
            ))));
            Ok(())
        }
        v2::ScaledPlayerAction::CollectEvidence => {
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::collect_evidence(rp, amt),
            )));
            Ok(())
        }
        v2::ScaledPlayerAction::Blight => {
            effect::register_value_expr_player_targets(amount, acc, ctx)?;
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::blight(rp, amt),
            )));
            ctx.last_moved_binding = None;
            Ok(())
        }
        v2::ScaledPlayerAction::Connive => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported("v2:player-action-connive"));
            }
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::Connive { count: Some(amt) },
            ))));
            Ok(())
        }
        v2::ScaledPlayerAction::Support => {
            // CR 701.35a: Put a +1/+1 counter on each of up to N (other) target creatures.
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported("v2:player-action-support"));
            }
            let target_count = if matches!(amount, v2::ValueExpr::Var(v2::VarName::X)) {
                v2::TargetCount::UpToX
            } else {
                let Some(val) = value::lower_value_const(amount) else {
                    return Err(LoweringError::Unsupported("v2:player-action-support"));
                };
                let n = u16::try_from(val)
                    .ok()
                    .filter(|&v| v > 0)
                    .ok_or(LoweringError::Unsupported("v2:player-action-support"))?;
                v2::TargetCount::UpTo(n)
            };
            let filter = if ctx.is_spell_body {
                EngineObjectFilter::creature()
            } else {
                EngineObjectFilter::creature().other_than_ability_source()
            };
            acc.register_target(BodyTarget::filtered_permanent(filter), target_count)?;
            ctx.has_object_target = true;
            emit_object_mutation(
                ObjectQuery::Targets,
                EngineObjectMutation::Counters(CounterOp::Add {
                    kind: EngineCounterKind::PlusOne,
                    amount: EngineValueExpr::literal(1),
                }),
                acc,
                ctx,
            )
        }
        v2::ScaledPlayerAction::Fateseal => {
            // CR 701.22a: Look at the top N cards of an opponent's library, then put any number
            // of them on the bottom of that library and the rest on top in any order.
            let chooser = atoms::lower_player_ref(player, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            let opp_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: chooser.clone(),
                domain: PromptDomain::Players {
                    selector: PlayerSelector::Group(AffectedPlayers::EachOpponent),
                    min: 1,
                    max: 1,
                    random: false,
                    append_to: None,
                },
                category: ChoiceCategory::Generic,
                bind_to: opp_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            let looked_slot = ctx.alloc_binding()?;
            let mut look_spec = ZoneOpSpec::move_all(
                ObjectQuery::ZoneScan {
                    zone: QueryZone::Library(Box::new(PlayerSelector::Bound(opp_slot))),
                    filter: Box::new(EngineObjectFilter::any()),
                    slice: QuerySlice::Top(Box::new(amt.clone())),
                },
                EngineZoneDest::LookOnly {
                    viewer: chooser.clone(),
                },
            );
            look_spec.bind_moved = Some(looked_slot);
            acc.push(Instruction::ZoneOp(Box::new(look_spec)));
            let bottom_slot = ctx.alloc_binding()?;
            let top_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser,
                domain: PromptDomain::Objects {
                    query: ObjectQuery::Bound(looked_slot),
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(amt),
                    constraint: None,
                    max_total_power: None,
                    min_total_power: None,
                    hidden: true,
                    append_bindings: false,
                },
                category: ChoiceCategory::Generic,
                bind_to: bottom_slot,
                bind_unchosen: Some(top_slot),
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                ObjectQuery::Bound(bottom_slot),
                EngineZoneDest::Library {
                    position: spellwake_engine::toolbox::LibraryOrderPos::Bottom,
                },
            ))));
            acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                ObjectQuery::Bound(top_slot),
                EngineZoneDest::Library {
                    position: spellwake_engine::toolbox::LibraryOrderPos::Top,
                },
            ))));
            Ok(())
        }
        v2::ScaledPlayerAction::Earthbend => {
            if player != v2::PlayerRef::You {
                return Err(LoweringError::Unsupported("v2:earthbend-non-controller"));
            }
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.register_target(
                BodyTarget::filtered_permanent(EngineObjectFilter::land().controlled()),
                v2::TargetCount::Exact(1),
            )?;
            acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::earthbend(amt),
            )));
            Ok(())
        }
    }
}

/// Expand a mana cost containing 1 or 2 hybrid symbols into deduplicated non-hybrid alternatives.
///
/// Returns `None` if there are no hybrid symbols, more than 2 hybrid symbols, any Phyrexian
/// symbol, or any nested hybrid/Phyrexian symbol so callers fail closed on unsupported costs.
pub(crate) fn expand_hybrid_mana_cost(mc: &v2::ManaCost) -> Option<Vec<v2::ManaCost>> {
    let mut hybrid_indices = Vec::new();
    for (idx, sym) in mc.symbols.iter().enumerate() {
        match sym {
            v2::ManaSymbol::Hybrid(a, b) => {
                if matches!(
                    a.as_ref(),
                    v2::ManaSymbol::Hybrid(_, _)
                        | v2::ManaSymbol::Phyrexian(_)
                        | v2::ManaSymbol::AnyPhyrexian
                ) || matches!(
                    b.as_ref(),
                    v2::ManaSymbol::Hybrid(_, _)
                        | v2::ManaSymbol::Phyrexian(_)
                        | v2::ManaSymbol::AnyPhyrexian
                ) {
                    return None;
                }
                hybrid_indices.push(idx);
            }
            v2::ManaSymbol::Phyrexian(_) | v2::ManaSymbol::AnyPhyrexian => return None,
            _ => {}
        }
    }
    if hybrid_indices.is_empty() || hybrid_indices.len() > 2 {
        return None;
    }

    let mut variants: Vec<Vec<v2::ManaSymbol>> = vec![mc.symbols.clone()];
    for idx in hybrid_indices {
        let v2::ManaSymbol::Hybrid(a, b) = &mc.symbols[idx] else {
            return None;
        };
        let mut next_variants = Vec::with_capacity(variants.len() * 2);
        for base in variants {
            let mut left = base.clone();
            left[idx] = (**a).clone();
            let mut right = base;
            right[idx] = (**b).clone();
            next_variants.push(left);
            next_variants.push(right);
        }
        variants = next_variants;
    }

    let mut deduped: Vec<v2::ManaCost> = Vec::with_capacity(variants.len());
    let mut seen: Vec<(spellwake_engine::mana::ManaCost, u8)> = Vec::with_capacity(variants.len());
    for symbols in variants {
        let candidate = v2::ManaCost { symbols };
        let Ok((fixed, x_count, hybrids)) = atoms::lower_mana_cost(&candidate) else {
            return None;
        };
        if !hybrids.is_empty() {
            return None;
        }
        let key = (fixed, x_count);
        if !seen.contains(&key) {
            seen.push(key);
            deduped.push(candidate);
        }
    }
    (deduped.len() >= 2).then_some(deduped)
}

fn describe_inline_cost(cost: &v2::Cost) -> Option<String> {
    fn describe_filter(filter: &v2::ObjectFilter) -> String {
        if let Some(sub) = filter.subtypes.first() {
            return sub.clone();
        }
        if filter.any_card {
            return "card".to_owned();
        }
        "permanent".to_owned()
    }
    match cost {
        v2::Cost::Exile {
            count,
            filter,
            from,
        } => {
            let n = value::lower_value_const(count);
            let noun = describe_filter(filter);
            let plural = if n == Some(1) {
                noun
            } else {
                format!("{noun}s")
            };
            let from_gy = from.iter().any(|z| z.zone == v2::ZoneKind::Graveyard);
            let count_str = match n {
                Some(1) => "a".to_owned(),
                Some(k) => k.to_string(),
                None => "cards".to_owned(),
            };
            if from_gy {
                Some(format!("Exile {count_str} {plural} from your graveyard"))
            } else {
                Some(format!("Exile {count_str} {plural}"))
            }
        }
        v2::Cost::Sacrifice { count, filter } => {
            let n = value::lower_value_const(count);
            let noun = describe_filter(filter);
            if n == Some(1) {
                Some(format!("Sacrifice a {noun}"))
            } else if let Some(k) = n {
                Some(format!("Sacrifice {k} {noun}s"))
            } else {
                Some(format!("Sacrifice {noun}"))
            }
        }
        v2::Cost::Discard { count, .. } => match value::lower_value_const(count) {
            Some(1) => Some("Discard a card".to_owned()),
            Some(k) => Some(format!("Discard {k} cards")),
            None => Some("Discard cards".to_owned()),
        },
        v2::Cost::DiscardHand => Some("Discard your hand".to_owned()),
        v2::Cost::PayLife(amount) => {
            value::lower_value_const(amount).map(|n| format!("Pay {n} life"))
        }
        v2::Cost::SacrificeSelf => Some("Sacrifice this permanent".to_owned()),
        v2::Cost::ExileSelf => Some("Exile this permanent".to_owned()),
        v2::Cost::TapSelf => Some("Tap this permanent".to_owned()),
        _ => None,
    }
}

fn lower_inline_pay_cost(
    player: v2::PlayerRef,
    cost: &v2::Cost,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match cost {
        v2::Cost::PayLife(amount) => {
            effect::register_value_expr_player_targets(amount, acc, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::AdjustLife(Box::new(AdjustLifeSpec::pay(
                ps, amt,
            ))));
            Ok(())
        }
        v2::Cost::PayAnyAmountLife => {
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            let ps = PlayerSelector::Resolving(rp);
            let slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps.clone(),
                domain: PromptDomain::Number {
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerLife(rp))),
                },
                category: ChoiceCategory::Generic,
                bind_to: slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            let mut pay_spec = AdjustLifeSpec::pay(ps, EngineValueExpr::BoundInt(slot));
            pay_spec.bind_amount = Some(slot);
            acc.push(Instruction::AdjustLife(Box::new(pay_spec)));
            if ctx.self_antecedent {
                acc.push(Instruction::UpdateStateTrack {
                    key: Box::new(spellwake_engine::toolbox::StateTrackKeySpec {
                        scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(
                            ObjectQuery::Source,
                        )),
                        name: "life_paid_as_entered".to_owned(),
                    }),
                    op: spellwake_engine::toolbox::StateTrackOp::SetInt(Box::new(
                        EngineValueExpr::BoundInt(slot),
                    )),
                });
            }
            ctx.last_succeeded_binding = None;
            Ok(())
        }
        v2::Cost::PayEnergy(amount) => {
            effect::register_value_expr_player_targets(amount, acc, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::pay_counter(ps, EngineCounterKind::Energy, amt),
            )));
            ctx.last_energy_paid = true;
            Ok(())
        }
        v2::Cost::Mana(mc)
            if !mc.symbols.is_empty()
                && mc
                    .symbols
                    .iter()
                    .all(|sym| matches!(sym, v2::ManaSymbol::Energy)) =>
        {
            let count = i32::try_from(mc.symbols.len())
                .map_err(|_| LoweringError::Unsupported("v2:pay-energy-count-overflow"))?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let amt = EngineValueExpr::literal(i64::from(count));
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::pay_counter(ps, EngineCounterKind::Energy, amt),
            )));
            ctx.last_energy_paid = true;
            Ok(())
        }
        v2::Cost::ScaledMana { base, scale }
            if crate::v2_lowering::cost::is_energy_only_mana_symbols(base) =>
        {
            let Some(amt_kind) =
                crate::v2_lowering::cost::extract_energy_cost_amount_scaled(base, scale, ctx)?
            else {
                return Err(LoweringError::Unsupported("v2:player-pay-cost-unsupported"));
            };
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let amt = match amt_kind {
                crate::v2_lowering::cost::EnergyCostAmt::Fixed(n) => {
                    EngineValueExpr::literal(i64::from(n))
                }
                crate::v2_lowering::cost::EnergyCostAmt::Dynamic(expr) => expr,
            };
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::pay_counter(ps, EngineCounterKind::Energy, amt),
            )));
            ctx.last_energy_paid = true;
            Ok(())
        }
        v2::Cost::Mana(mc)
            if !mc.symbols.is_empty()
                && mc
                    .symbols
                    .iter()
                    .all(|sym| matches!(sym, v2::ManaSymbol::Snow)) =>
        {
            let count = i64::try_from(mc.symbols.len())
                .map_err(|_| LoweringError::Unsupported("v2:mana:snow-overflow"))?;
            let payer_rp = atoms::lower_resolving_player(player, acc, ctx)?;
            let ok = ctx.alloc_binding()?;
            let bind_false_idx = acc.instructions.len();
            acc.push(Instruction::BindEnv {
                binding: ok,
                value: Box::new(ExecValue::Bool(false)),
            });
            let prompt_idx = bind_false_idx + 1;
            acc.push(Instruction::PromptChoice(Box::new(
                PromptChoiceSpec::pay_snow_mana(
                    payer_rp,
                    EngineValueExpr::literal(count),
                    prompt_idx + 1,
                    prompt_idx + 2,
                ),
            )));
            acc.push(Instruction::BindEnv {
                binding: ok,
                value: Box::new(ExecValue::Bool(true)),
            });
            ctx.last_succeeded_binding = Some(ok);
            Ok(())
        }
        v2::Cost::ScaledMana { base, scale }
            if !base.symbols.is_empty()
                && base
                    .symbols
                    .iter()
                    .all(|sym| matches!(sym, v2::ManaSymbol::Snow)) =>
        {
            let unit = i64::try_from(base.symbols.len())
                .map_err(|_| LoweringError::Unsupported("v2:mana:snow-overflow"))?;
            let scale_expr = crate::v2_lowering::value::lower_value_expr(scale, ctx)?;
            let amt = if unit == 1 {
                scale_expr
            } else {
                EngineValueExpr::Scale {
                    expr: Box::new(scale_expr),
                    factor: unit.into(),
                }
            };
            let payer_rp = atoms::lower_resolving_player(player, acc, ctx)?;
            let ok = ctx.alloc_binding()?;
            let bind_false_idx = acc.instructions.len();
            acc.push(Instruction::BindEnv {
                binding: ok,
                value: Box::new(ExecValue::Bool(false)),
            });
            let prompt_idx = bind_false_idx + 1;
            acc.push(Instruction::PromptChoice(Box::new(
                PromptChoiceSpec::pay_snow_mana(payer_rp, amt, prompt_idx + 1, prompt_idx + 2),
            )));
            acc.push(Instruction::BindEnv {
                binding: ok,
                value: Box::new(ExecValue::Bool(true)),
            });
            ctx.last_succeeded_binding = Some(ok);
            Ok(())
        }
        v2::Cost::Mana(_) | v2::Cost::ScaledMana { .. } => {
            if let v2::Cost::Mana(mc) = cost
                && !mc.symbols.is_empty()
                && mc
                    .symbols
                    .iter()
                    .all(|sym| matches!(sym, v2::ManaSymbol::LandDrop))
            {
                let count = u8::try_from(mc.symbols.len())
                    .map_err(|_| LoweringError::Unsupported("v2:cost:land-drop-overflow"))?;
                let ps = atoms::lower_player_ref(player, acc, ctx)?;
                let ok = ctx.alloc_binding()?;
                acc.push(Instruction::BindEnv {
                    binding: ok,
                    value: Box::new(ExecValue::Bool(false)),
                });
                acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    ps,
                    EnginePlayerMutation::KeywordAction(
                        spellwake_engine::toolbox::PlayerKeywordAction::PayLandDrop {
                            count,
                            bind_paid: Some(ok),
                        },
                    ),
                ))));
                ctx.last_succeeded_binding = Some(ok);
                return Ok(());
            }
            if let v2::Cost::Mana(mc) = cost
                && let Some(expanded) = expand_hybrid_mana_cost(mc)
            {
                let mut iter = expanded.into_iter().map(v2::Cost::Mana);
                if let Some(first) = iter.next() {
                    let or_cost = iter.fold(first, |acc_cost, next_cost| {
                        v2::Cost::Or(Box::new(acc_cost), Box::new(next_cost))
                    });
                    return lower_inline_pay_cost(player, &or_cost, acc, ctx);
                }
            }
            let (fixed, extra_generic, snow_required) = if let v2::Cost::Mana(mc) = cost
                && mc
                    .symbols
                    .iter()
                    .any(|sym| matches!(sym, v2::ManaSymbol::Snow))
            {
                let (fixed, x_count, hybrids, snow) =
                    crate::v2_lowering::cost::lower_v2_mana_cost(mc)?;
                if !hybrids.is_empty() {
                    return Err(LoweringError::Unsupported("v2:unless-pay-hybrid-mana"));
                }
                let extra_generic = if x_count == 0 {
                    EngineValueExpr::literal(0)
                } else if x_count == 1 {
                    EngineValueExpr::chosen_x()
                } else {
                    EngineValueExpr::Scale {
                        expr: Box::new(EngineValueExpr::chosen_x()),
                        factor: i64::from(x_count).into(),
                    }
                };
                (
                    fixed,
                    extra_generic,
                    (snow > 0).then(|| EngineValueExpr::literal(i64::from(snow))),
                )
            } else {
                let (fixed, extra_generic) =
                    crate::v2_lowering::zone_op::lower_unless_mana_cost(cost, ctx)?;
                (fixed, extra_generic, None)
            };
            let payer_rp = atoms::lower_resolving_player(player, acc, ctx)?;
            let ok = ctx.alloc_binding()?;
            let bind_false_idx = acc.instructions.len();
            acc.push(Instruction::BindEnv {
                binding: ok,
                value: Box::new(ExecValue::Bool(false)),
            });
            let prompt_idx = bind_false_idx + 1;
            let mut prompt_spec = PromptChoiceSpec::offer_dynamic_mana_payment(
                payer_rp,
                fixed,
                extra_generic,
                prompt_idx + 1,
                prompt_idx + 2,
            );
            if let Some(snow_expr) = snow_required {
                prompt_spec = prompt_spec.with_snow_required(snow_expr);
            }
            acc.push(Instruction::PromptChoice(Box::new(prompt_spec)));
            acc.push(Instruction::BindEnv {
                binding: ok,
                value: Box::new(ExecValue::Bool(true)),
            });
            ctx.last_succeeded_binding = Some(ok);
            Ok(())
        }
        v2::Cost::Or(first, second) => {
            fn collect_or_costs<'a>(c: &'a v2::Cost, out: &mut Vec<&'a v2::Cost>) {
                if let v2::Cost::Or(a, b) = c {
                    collect_or_costs(a, out);
                    collect_or_costs(b, out);
                } else {
                    out.push(c);
                }
            }
            let mut options_ir = Vec::new();
            collect_or_costs(first, &mut options_ir);
            collect_or_costs(second, &mut options_ir);
            if options_ir.len() < 2 || options_ir.len() > usize::from(u8::MAX) {
                return Err(LoweringError::Unsupported("v2:player-pay-cost-unsupported"));
            }
            let chooser_rp = atoms::lower_resolving_player(player, acc, ctx)?;
            let ok = ctx.alloc_binding()?;
            acc.push(Instruction::BindEnv {
                binding: ok,
                value: Box::new(ExecValue::Bool(false)),
            });
            let mut alt_paid_slots: Vec<(v2::Cost, BindingId)> =
                Vec::with_capacity(options_ir.len());
            let mut options: Vec<(String, ExecutableBody)> = Vec::with_capacity(options_ir.len());
            for (idx, opt_cost) in options_ir.iter().enumerate() {
                let alt_slot = ctx.alloc_binding()?;
                acc.push(Instruction::BindEnv {
                    binding: alt_slot,
                    value: Box::new(ExecValue::Bool(false)),
                });
                alt_paid_slots.push(((*opt_cost).clone(), alt_slot));
                let prev_ok = ctx.last_succeeded_binding;
                let prev_moved = ctx.last_moved_binding;
                let prev_unchosen = ctx.last_unchosen_binding;
                let mut branch_acc = BodyAcc::new();
                branch_acc.target = acc.target.clone();
                branch_acc.target_set = acc.target_set;
                let res = lower_inline_pay_cost(player, opt_cost, &mut branch_acc, ctx);
                let sub_ok = ctx.last_succeeded_binding;
                ctx.last_succeeded_binding = prev_ok;
                ctx.last_moved_binding = prev_moved;
                ctx.last_unchosen_binding = prev_unchosen;
                res?;
                if branch_acc.target != acc.target || branch_acc.target_set != acc.target_set {
                    return Err(LoweringError::Unsupported("v2:player-pay-cost-unsupported"));
                }
                if sub_ok != prev_ok
                    && let Some(sub_slot) = sub_ok
                {
                    let after_bind = branch_acc.instructions.len() + 3;
                    branch_acc.push(Instruction::BranchCondition {
                        condition: Box::new(EngineConditionExpr::BoundBool(sub_slot)),
                        destination: after_bind,
                    });
                    branch_acc.push(Instruction::BindEnv {
                        binding: ok,
                        value: Box::new(ExecValue::Bool(true)),
                    });
                    branch_acc.push(Instruction::BindEnv {
                        binding: alt_slot,
                        value: Box::new(ExecValue::Bool(true)),
                    });
                } else {
                    branch_acc.push(Instruction::BindEnv {
                        binding: ok,
                        value: Box::new(ExecValue::Bool(true)),
                    });
                    branch_acc.push(Instruction::BindEnv {
                        binding: alt_slot,
                        value: Box::new(ExecValue::Bool(true)),
                    });
                }
                let body = ExecutableBody::new(BodyTarget::None, branch_acc.instructions);
                let label =
                    describe_inline_cost(opt_cost).unwrap_or_else(|| format!("Option {}", idx + 1));
                options.push((label, body));
            }
            acc.push(Instruction::PromptChoice(Box::new(
                PromptChoiceSpec::choose_option(chooser_rp, options),
            )));
            ctx.last_succeeded_binding = Some(ok);
            ctx.last_paid_cost_option_bindings = alt_paid_slots;
            Ok(())
        }
        v2::Cost::DiscardHand => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let mut spec = ZoneOpSpec::move_all(
                ObjectQuery::zone(QueryZone::Hand(Box::new(ps)), EngineObjectFilter::any()),
                EngineZoneDest::Graveyard {
                    semantics: GraveyardSemantics::DiscardCost,
                },
            );
            let ok = ctx.alloc_binding()?;
            let moved = ctx.alloc_binding()?;
            spec.bind_moved = Some(moved);
            spec.bind_succeeded = Some(ok);
            ctx.last_moved_binding = Some(moved);
            ctx.last_succeeded_binding = Some(ok);
            acc.push(Instruction::ZoneOp(Box::new(spec)));
            Ok(())
        }
        v2::Cost::SacrificeSelf => {
            let mut spec = ZoneOpSpec::move_all(
                ObjectQuery::Source,
                EngineZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Sacrifice,
                },
            );
            let ok = ctx.alloc_binding()?;
            let moved = ctx.alloc_binding()?;
            spec.bind_moved = Some(moved);
            spec.bind_succeeded = Some(ok);
            ctx.last_moved_binding = Some(moved);
            ctx.last_succeeded_binding = Some(ok);
            acc.push(Instruction::ZoneOp(Box::new(spec)));
            Ok(())
        }
        v2::Cost::PutCounters {
            kind,
            count,
            subject: v2::SubjectRef::Player(_),
        } => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let ck = atoms::lower_counter_kind(kind)?;
            let amt = value::lower_value_expr(count, ctx)?;
            let ok = ctx.alloc_binding()?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::add_counter(ps, ck, amt),
            )));
            acc.push(Instruction::BindEnv {
                binding: ok,
                value: Box::new(ExecValue::Bool(true)),
            });
            ctx.last_succeeded_binding = Some(ok);
            Ok(())
        }
        v2::Cost::ExileSelf => {
            let mut spec = ZoneOpSpec::move_all(ObjectQuery::Source, EngineZoneDest::exile());
            let ok = ctx.alloc_binding()?;
            let moved = ctx.alloc_binding()?;
            spec.bind_moved = Some(moved);
            spec.bind_succeeded = Some(ok);
            ctx.last_moved_binding = Some(moved);
            ctx.last_succeeded_binding = Some(ok);
            acc.push(Instruction::ZoneOp(Box::new(spec)));
            Ok(())
        }
        v2::Cost::TapSelf => emit_object_mutation(
            ObjectQuery::Source,
            EngineObjectMutation::TapState(TapStateOp::Set(true)),
            acc,
            ctx,
        ),
        v2::Cost::UntapSelf => emit_object_mutation(
            ObjectQuery::Source,
            EngineObjectMutation::TapState(TapStateOp::Set(false)),
            acc,
            ctx,
        ),
        v2::Cost::Mill(amount) => {
            effect::register_value_expr_player_targets(amount, acc, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            let mut spec = ZoneOpSpec::move_all(
                ObjectQuery::ZoneScan {
                    zone: QueryZone::Library(Box::new(ps)),
                    filter: Box::new(EngineObjectFilter::any()),
                    slice: QuerySlice::Top(Box::new(amt)),
                },
                EngineZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Mill,
                },
            );
            let ok = ctx.alloc_binding()?;
            let moved = ctx.alloc_binding()?;
            spec.bind_moved = Some(moved);
            spec.bind_succeeded = Some(ok);
            ctx.last_moved_binding = Some(moved);
            ctx.last_succeeded_binding = Some(ok);
            acc.push(Instruction::ZoneOp(Box::new(spec)));
            Ok(())
        }
        v2::Cost::ExertSelf => emit_object_mutation(
            ObjectQuery::Source,
            EngineObjectMutation::TapState(TapStateOp::Exert),
            acc,
            ctx,
        ),
        v2::Cost::UnattachSelf => emit_object_mutation(
            ObjectQuery::Source,
            EngineObjectMutation::Attach(AttachOp::Unattach),
            acc,
            ctx,
        ),
        v2::Cost::CollectEvidence(amount) => {
            effect::register_value_expr_player_targets(amount, acc, ctx)?;
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::collect_evidence(rp, amt),
            )));
            Ok(())
        }
        v2::Cost::Blight(amount) => {
            effect::register_value_expr_player_targets(amount, acc, ctx)?;
            let rp = atoms::lower_resolving_player(player, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::blight(rp, amt),
            )));
            Ok(())
        }
        v2::Cost::Behold(obj_filter) => {
            effect::register_filter_player_targets(obj_filter, acc, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let ef = filter::lower_object_filter(obj_filter, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::Behold {
                    filter: Box::new(ef),
                    optional: false,
                },
            ))));
            Ok(())
        }
        v2::Cost::Sacrifice {
            count,
            filter: obj_filter,
        } => {
            let (f1, chosen_player) = strip_of_chosen_player_local(obj_filter);
            let (mut f_clean, is_random) = strip_at_random_local(&f1);
            if !is_random
                && matches!(count, v2::ValueExpr::Var(v2::VarName::X))
                && let Some((cmp_op, bound_val)) =
                    effect::extract_min_total_power_bound(&mut f_clean.stat_bounds)
            {
                effect::register_value_expr_player_targets(&bound_val, acc, ctx)?;
                effect::register_filter_player_targets(&f_clean, acc, ctx)?;
                let mut min_power_expr = value::lower_value_expr(&bound_val, ctx)?;
                if cmp_op == ast::CompareOp::Gt {
                    min_power_expr = EngineValueExpr::Add(
                        Box::new(min_power_expr),
                        Box::new(EngineValueExpr::literal(RulesInteger::from(1i64))),
                    );
                }
                let ef = filter::lower_object_filter(&f_clean, ctx)?;
                let ps = atoms::lower_player_ref(player, acc, ctx)?;
                let chooser = match chosen_player {
                    None | Some(v2::PlayerRef::ThatPlayer) => ps.clone(),
                    Some(cp) if cp == player => ps.clone(),
                    Some(cp) => lower_player_ref_or_choose_opponent(cp, acc, ctx)?,
                };
                let source =
                    ObjectQuery::zone(QueryZone::BattlefieldControlledBy(Box::new(ps)), ef);
                let chosen_slot = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser,
                    domain: PromptDomain::Objects {
                        query: source.clone(),
                        min: Box::new(EngineValueExpr::literal(RulesInteger::from(1i64))),
                        max: Box::new(EngineValueExpr::QueryCount(Box::new(source))),
                        constraint: selection_constraint_local(&f_clean),
                        max_total_power: None,
                        min_total_power: Some(Box::new(min_power_expr)),
                        hidden: false,
                        append_bindings: false,
                    },
                    category: ChoiceCategory::Generic,
                    bind_to: chosen_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: true,
                    option_branches: Vec::new(),
                })));
                return emit_cost_zone_op(
                    ObjectQuery::Bound(chosen_slot),
                    ZoneSelection::All,
                    EngineZoneDest::Graveyard {
                        semantics: GraveyardSemantics::Sacrifice,
                    },
                    acc,
                    ctx,
                );
            }
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            effect::register_filter_player_targets(&f_clean, acc, ctx)?;
            let ef = filter::lower_object_filter(&f_clean, ctx)?;
            let amt = value::lower_value_expr(count, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let chooser = match chosen_player {
                None | Some(v2::PlayerRef::ThatPlayer) => ps.clone(),
                Some(cp) if cp == player => ps.clone(),
                Some(cp) => lower_player_ref_or_choose_opponent(cp, acc, ctx)?,
            };
            let source = ObjectQuery::zone(QueryZone::BattlefieldControlledBy(Box::new(ps)), ef);
            let selection = if is_random {
                ZoneSelection::Random {
                    count: Box::new(amt),
                    chooser,
                }
            } else {
                ZoneSelection::Prompt {
                    chooser,
                    min: Box::new(amt.clone()),
                    max: Box::new(amt),
                    constraint: selection_constraint_local(&f_clean),
                    category: ChoiceCategory::Generic,
                    hidden: false,
                }
            };
            emit_cost_zone_op(
                source,
                selection,
                EngineZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Sacrifice,
                },
                acc,
                ctx,
            )
        }
        v2::Cost::Discard {
            count,
            filter: opt_filter,
            random,
        } => {
            let (clean_filter, chosen_player, filter_random) = match opt_filter {
                Some(f) => {
                    let (f1, cp) = strip_of_chosen_player_local(f);
                    let (f2, rnd) = strip_at_random_local(&f1);
                    (Some(f2), cp, rnd)
                }
                None => (None, None, false),
            };
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            if let Some(f) = clean_filter.as_ref() {
                effect::register_filter_player_targets(f, acc, ctx)?;
            }
            let ef = match clean_filter.as_ref() {
                Some(f) => filter::lower_object_filter(f, ctx)?,
                None => EngineObjectFilter::any(),
            };
            let amt = value::lower_value_expr(count, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let chooser = match chosen_player {
                None | Some(v2::PlayerRef::ThatPlayer) => ps.clone(),
                Some(cp) if cp == player => ps.clone(),
                Some(cp) => lower_player_ref_or_choose_opponent(cp, acc, ctx)?,
            };
            let hidden = chooser == ps;
            let source = ObjectQuery::zone(QueryZone::Hand(Box::new(ps)), ef);
            let selection = if *random || filter_random {
                ZoneSelection::Random {
                    count: Box::new(amt),
                    chooser,
                }
            } else {
                ZoneSelection::Prompt {
                    chooser,
                    min: Box::new(amt.clone()),
                    max: Box::new(amt),
                    constraint: clean_filter.as_ref().and_then(selection_constraint_local),
                    category: ChoiceCategory::Generic,
                    hidden,
                }
            };
            emit_cost_zone_op(
                source,
                selection,
                EngineZoneDest::Graveyard {
                    semantics: GraveyardSemantics::DiscardCost,
                },
                acc,
                ctx,
            )
        }
        v2::Cost::Exile {
            count,
            filter: obj_filter,
            from,
        } => {
            let (f1, chosen_player) = strip_of_chosen_player_local(obj_filter);
            let (f_clean, is_random) = strip_at_random_local(&f1);
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            effect::register_filter_player_targets(&f_clean, acc, ctx)?;
            let ef = filter::lower_object_filter(&f_clean, ctx)?;
            let amt = value::lower_value_expr(count, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let chooser = match chosen_player {
                None | Some(v2::PlayerRef::ThatPlayer) => ps.clone(),
                Some(cp) if cp == player => ps.clone(),
                Some(cp) => lower_player_ref_or_choose_opponent(cp, acc, ctx)?,
            };
            let zones: &[v2::ZoneRef] = if !from.is_empty() {
                from
            } else {
                &f_clean.zones
            };
            let source = if zones.is_empty() {
                if f_clean.any_card && f_clean.all_types.is_empty() && f_clean.any_types.is_empty()
                {
                    return Err(LoweringError::Unsupported("v2:pay-cost-exile-zoneless"));
                }
                ObjectQuery::zone(QueryZone::BattlefieldControlledBy(Box::new(ps)), ef)
            } else if zones.len() == 1 {
                let qz = atoms::lower_zone_ref(zones[0], acc, ctx)?;
                ObjectQuery::zone(qz, ef)
            } else {
                let mut parts = Vec::with_capacity(zones.len());
                for z in zones {
                    let qz = atoms::lower_zone_ref(*z, acc, ctx)?;
                    parts.push(ObjectQuery::zone(qz, ef));
                }
                ObjectQuery::Union(parts)
            };
            let selection = if is_random {
                ZoneSelection::Random {
                    count: Box::new(amt),
                    chooser,
                }
            } else {
                ZoneSelection::Prompt {
                    chooser,
                    min: Box::new(amt.clone()),
                    max: Box::new(amt),
                    constraint: selection_constraint_local(&f_clean),
                    category: ChoiceCategory::Generic,
                    hidden: false,
                }
            };
            emit_cost_zone_op(source, selection, EngineZoneDest::exile(), acc, ctx)
        }
        v2::Cost::TapUntapped {
            count,
            filter: obj_filter,
        } => {
            let mut f = obj_filter.clone();
            if f.tapped.is_none() {
                f.tapped = Some(false);
            }
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            effect::register_filter_player_targets(&f, acc, ctx)?;
            let ef = filter::lower_object_filter(&f, ctx)?;
            let amt = value::lower_value_expr(count, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let source =
                ObjectQuery::zone(QueryZone::BattlefieldControlledBy(Box::new(ps.clone())), ef);
            let selection = ZoneSelection::Prompt {
                chooser: ps,
                min: Box::new(amt.clone()),
                max: Box::new(amt),
                constraint: selection_constraint_local(&f),
                category: ChoiceCategory::Generic,
                hidden: false,
            };
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::TapState(TapStateOp::Set(true)),
                acc,
                ctx,
            )?;
            if let Some(Instruction::MutateObject(spec)) = acc.instructions.last_mut() {
                spec.require_exact_min = true;
            }
            Ok(())
        }
        v2::Cost::UntapTapped {
            count,
            filter: obj_filter,
        } => {
            let mut f = obj_filter.clone();
            if f.tapped.is_none() {
                f.tapped = Some(true);
            }
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            effect::register_filter_player_targets(&f, acc, ctx)?;
            let ef = filter::lower_object_filter(&f, ctx)?;
            let amt = value::lower_value_expr(count, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let source =
                ObjectQuery::zone(QueryZone::BattlefieldControlledBy(Box::new(ps.clone())), ef);
            let selection = ZoneSelection::Prompt {
                chooser: ps,
                min: Box::new(amt.clone()),
                max: Box::new(amt),
                constraint: selection_constraint_local(&f),
                category: ChoiceCategory::Generic,
                hidden: false,
            };
            emit_object_mutation_selected(
                source,
                selection,
                EngineObjectMutation::TapState(TapStateOp::Set(false)),
                acc,
                ctx,
            )?;
            if let Some(Instruction::MutateObject(spec)) = acc.instructions.last_mut() {
                spec.require_exact_min = true;
            }
            Ok(())
        }
        v2::Cost::ExileTop { zone, count } => {
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let qz = atoms::lower_zone_ref(*zone, acc, ctx)?;
            let amt = value::lower_value_expr(count, ctx)?;
            let source = ObjectQuery::ZoneScan {
                zone: qz,
                filter: Box::new(EngineObjectFilter::any()),
                slice: QuerySlice::Top(Box::new(amt)),
            };
            emit_cost_zone_op(
                source,
                ZoneSelection::All,
                EngineZoneDest::exile(),
                acc,
                ctx,
            )
        }
        v2::Cost::RevealFromHand {
            count,
            filter: obj_filter,
        } => {
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            effect::register_filter_player_targets(obj_filter, acc, ctx)?;
            let ef = filter::lower_object_filter(obj_filter, ctx)?;
            let amt = value::lower_value_expr(count, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let source = ObjectQuery::zone(QueryZone::Hand(Box::new(ps.clone())), ef);
            let selection = ZoneSelection::Prompt {
                chooser: ps,
                min: Box::new(amt.clone()),
                max: Box::new(amt),
                constraint: selection_constraint_local(obj_filter),
                category: ChoiceCategory::Generic,
                hidden: true,
            };
            emit_cost_zone_op(source, selection, EngineZoneDest::RevealOnly, acc, ctx)
        }
        v2::Cost::PutSelfFromGraveyard { .. } => Err(LoweringError::Unsupported(
            "v2:cost:put-self-from-graveyard",
        )),
        v2::Cost::PutZone { subject, dest } => {
            let destination =
                atoms::lower_zone_dest(dest, &v2::EntryModifiers::default(), acc, ctx)?;
            let (source, selection) = lower_mutation_source_and_selection(subject, acc, ctx)?;
            emit_cost_zone_op(source, selection, destination, acc, ctx)
        }
        v2::Cost::ReturnToHand { subject } => {
            if let v2::SubjectRef::Counted { filter: f, count } = subject {
                let (f1, chosen_player) = strip_of_chosen_player_local(f);
                let (f_clean, is_random) = strip_at_random_local(&f1);
                effect::register_filter_player_targets(&f_clean, acc, ctx)?;
                let ef = filter::lower_object_filter(&f_clean, ctx)?;
                let ps = atoms::lower_player_ref(player, acc, ctx)?;
                let chooser = match chosen_player {
                    None | Some(v2::PlayerRef::ThatPlayer) => ps.clone(),
                    Some(cp) if cp == player => ps.clone(),
                    Some(cp) => lower_player_ref_or_choose_opponent(cp, acc, ctx)?,
                };
                let source = if f_clean.zones.is_empty() {
                    ObjectQuery::zone(QueryZone::BattlefieldControlledBy(Box::new(ps)), ef)
                } else if f_clean.zones.len() == 1 {
                    ObjectQuery::zone(atoms::lower_zone_ref(f_clean.zones[0], acc, ctx)?, ef)
                } else {
                    let mut parts = Vec::with_capacity(f_clean.zones.len());
                    for z in &f_clean.zones {
                        parts.push(ObjectQuery::zone(atoms::lower_zone_ref(*z, acc, ctx)?, ef));
                    }
                    ObjectQuery::Union(parts)
                };
                let selection = lower_count_selection(
                    count,
                    chooser,
                    is_random,
                    selection_constraint_local(&f_clean),
                    acc,
                    ctx,
                )?;
                return emit_cost_zone_op(source, selection, EngineZoneDest::Hand, acc, ctx);
            }
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            emit_cost_zone_op(query, ZoneSelection::All, EngineZoneDest::Hand, acc, ctx)
        }
        v2::Cost::PutCounters {
            kind,
            count,
            subject,
        } => {
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let query = lower_mutation_subject_query(subject, acc, ctx)?;
            let engine_kind = atoms::lower_counter_kind(kind)?;
            let amount = value::lower_value_expr(count, ctx)?;
            emit_object_mutation(
                query,
                EngineObjectMutation::Counters(CounterOp::Add {
                    kind: engine_kind,
                    amount,
                }),
                acc,
                ctx,
            )
        }
        v2::Cost::RemoveCounters {
            kind,
            count,
            subject,
            all,
        } => {
            if !*all {
                effect::register_value_expr_player_targets(count, acc, ctx)?;
            }
            let query = match subject {
                Some(v2::SubjectRef::Counted {
                    filter: subj_flt, ..
                }) => lower_mutation_subject_query(
                    &v2::SubjectRef::Group(subj_flt.clone()),
                    acc,
                    ctx,
                )?,
                Some(subj) => lower_mutation_subject_query(subj, acc, ctx)?,
                None => ObjectQuery::Source,
            };
            let engine_kind = match kind {
                v2::CounterKind::Any => None,
                v2::CounterKind::ReferencedByObject => {
                    acc.instructions.iter().rev().find_map(|ins| match ins {
                        Instruction::MutateObject(m) => match &m.op {
                            EngineObjectMutation::Counters(
                                CounterOp::Add { kind, .. }
                                | CounterOp::Remove {
                                    kind: Some(kind), ..
                                }
                                | CounterOp::RemoveExact {
                                    kind: Some(kind), ..
                                }
                                | CounterOp::Clear { kind: Some(kind) },
                            ) => Some(*kind),
                            _ => None,
                        },
                        Instruction::BranchCondition { condition, .. } => {
                            fn find_cond_counter_kind(
                                cond: &EngineConditionExpr,
                            ) -> Option<EngineCounterKind> {
                                match cond {
                                    EngineConditionExpr::Compare { left, right, .. } => {
                                        for e in [left.as_ref(), right.as_ref()] {
                                            if let EngineValueExpr::CounterCount {
                                                kind: Some(k),
                                                ..
                                            } = e
                                            {
                                                return Some(*k);
                                            }
                                        }
                                        None
                                    }
                                    EngineConditionExpr::Resolution(rc) => {
                                        for e in [&rc.left, &rc.right] {
                                            if let EngineValueExpr::CounterCount {
                                                kind: Some(k),
                                                ..
                                            } = e
                                            {
                                                return Some(*k);
                                            }
                                        }
                                        None
                                    }
                                    EngineConditionExpr::And(cs) | EngineConditionExpr::Or(cs) => {
                                        cs.iter().find_map(find_cond_counter_kind)
                                    }
                                    EngineConditionExpr::Not(inner) => {
                                        find_cond_counter_kind(inner)
                                    }
                                    _ => None,
                                }
                            }
                            find_cond_counter_kind(condition)
                        }
                        _ => None,
                    })
                }
                other => Some(atoms::lower_counter_kind(other)?),
            };
            let op = if *all {
                CounterOp::Clear { kind: engine_kind }
            } else {
                let amount = value::lower_value_expr(count, ctx)?;
                CounterOp::RemoveExact {
                    kind: engine_kind,
                    amount,
                }
            };
            if let Some(v2::SubjectRef::Counted {
                filter: subj_flt,
                count: subj_count,
            }) = subject
            {
                let ps = atoms::lower_player_ref(player, acc, ctx)?;
                let subj_amt = value::lower_value_expr(&subj_count.count, ctx)?;
                let selection = ZoneSelection::Prompt {
                    chooser: ps,
                    min: Box::new(subj_amt.clone()),
                    max: Box::new(subj_amt),
                    constraint: selection_constraint_local(subj_flt),
                    category: ChoiceCategory::Generic,
                    hidden: false,
                };
                emit_object_mutation_selected(
                    query,
                    selection,
                    EngineObjectMutation::Counters(op),
                    acc,
                    ctx,
                )?;
            } else {
                emit_object_mutation(query, EngineObjectMutation::Counters(op), acc, ctx)?;
            }
            if let Some(Instruction::MutateObject(spec)) = acc.instructions.last_mut() {
                spec.require_exact_min = true;
            }
            Ok(())
        }
        v2::Cost::PayAnyAmountMana => {
            let payer_rp = atoms::lower_resolving_player(player, acc, ctx)?;
            let ps = PlayerSelector::Resolving(payer_rp);
            let slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps,
                domain: PromptDomain::Number {
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::literal(i64::from(i32::MAX))),
                },
                category: ChoiceCategory::Generic,
                bind_to: slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            let ok = ctx.alloc_binding()?;
            let bind_false_idx = acc.instructions.len();
            acc.push(Instruction::BindEnv {
                binding: ok,
                value: Box::new(ExecValue::Bool(false)),
            });
            let prompt_idx = bind_false_idx + 1;
            acc.push(Instruction::PromptChoice(Box::new(
                PromptChoiceSpec::offer_dynamic_mana_payment(
                    payer_rp,
                    ManaCost::free(),
                    EngineValueExpr::BoundInt(slot),
                    prompt_idx + 1,
                    prompt_idx + 3,
                ),
            )));
            acc.push(Instruction::BindEnv {
                binding: ok,
                value: Box::new(ExecValue::Bool(true)),
            });
            acc.push(Instruction::Jump {
                destination: prompt_idx + 4,
            });
            acc.push(Instruction::BindEnv {
                binding: slot,
                value: Box::new(ExecValue::Int(RulesInteger::from(0))),
            });
            if let Some(ref accum_key) = ctx.paid_mana_accumulator_key {
                acc.push(Instruction::UpdateStateTrack {
                    key: Box::new(accum_key.clone()),
                    op: spellwake_engine::toolbox::StateTrackOp::AddInt(Box::new(
                        EngineValueExpr::BoundInt(slot),
                    )),
                });
            }
            ctx.last_succeeded_binding = Some(ok);
            ctx.last_paid_mana_expr = Some(EngineValueExpr::BoundInt(slot));
            Ok(())
        }
        v2::Cost::PayObjectManaCost { subject, reduction } => {
            let extra_generic = match reduction {
                None => EngineValueExpr::literal(0),
                Some(mc) => {
                    let (mana, x, hybrids, snow) =
                        crate::v2_lowering::cost::lower_v2_mana_cost(mc)?;
                    if x != 0 || !hybrids.is_empty() || snow != 0 || !mana.required.is_empty() {
                        return Err(LoweringError::Unsupported("v2:player-pay-cost-unsupported"));
                    }
                    let Some(gen_amt) = mana.generic.to_usize().and_then(|n| i64::try_from(n).ok())
                    else {
                        return Err(LoweringError::Unsupported("v2:player-pay-cost-unsupported"));
                    };
                    EngineValueExpr::literal(-gen_amt)
                }
            };
            let payer_rp = atoms::lower_resolving_player(player, acc, ctx)?;
            let obj_query = lower_mutation_subject_query(subject, acc, ctx)?;
            let ok = ctx.alloc_binding()?;
            let bind_false_idx = acc.instructions.len();
            acc.push(Instruction::BindEnv {
                binding: ok,
                value: Box::new(ExecValue::Bool(false)),
            });
            let prompt_idx = bind_false_idx + 1;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(payer_rp),
                domain: PromptDomain::ManaPayment {
                    fixed: ManaCost::free(),
                    extra_generic: Box::new(extra_generic),
                    snow_required: None,
                    paid_destination: prompt_idx + 1,
                    declined_destination: prompt_idx + 2,
                    from_object: Some(obj_query),
                    scaled_mana: None,
                },
                category: ChoiceCategory::Generic,
                bind_to: BindingId(0),
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::BindEnv {
                binding: ok,
                value: Box::new(ExecValue::Bool(true)),
            });
            ctx.last_succeeded_binding = Some(ok);
            Ok(())
        }
        v2::Cost::ExileTopMatching {
            zone,
            filter,
            count,
        } => {
            if zone.zone != v2::ZoneKind::Graveyard {
                return Err(LoweringError::Unsupported("v2:player-pay-cost-unsupported"));
            }
            let qz = atoms::lower_zone_ref(*zone, acc, ctx)?;
            let ef = filter::lower_object_filter(filter, ctx)?;
            let count_expr = value::lower_value_expr(count, ctx)?;
            let top_query = ObjectQuery::Take {
                source: Box::new(ObjectQuery::zone(qz, ef)),
                count: Box::new(count_expr),
            };
            let ok = ctx.alloc_binding()?;
            let moved = ctx.alloc_binding()?;
            let mut spec = ZoneOpSpec::move_all(top_query, EngineZoneDest::exile());
            spec.bind_moved = Some(moved);
            spec.bind_succeeded = Some(ok);
            acc.push(Instruction::ZoneOp(Box::new(spec)));
            ctx.last_moved_binding = Some(moved);
            ctx.last_succeeded_binding = Some(ok);
            Ok(())
        }
        v2::Cost::DiscardSelf => {
            let ok = ctx.alloc_binding()?;
            let moved = ctx.alloc_binding()?;
            let mut spec = ZoneOpSpec::move_all(
                ObjectQuery::Source,
                EngineZoneDest::Graveyard {
                    semantics: GraveyardSemantics::DiscardCost,
                },
            );
            spec.bind_moved = Some(moved);
            spec.bind_succeeded = Some(ok);
            acc.push(Instruction::ZoneOp(Box::new(spec)));
            ctx.last_moved_binding = Some(moved);
            ctx.last_succeeded_binding = Some(ok);
            Ok(())
        }
        v2::Cost::HavePlayerGainLife {
            player: gain_player,
            amount,
        } => {
            effect::register_value_expr_player_targets(amount, acc, ctx)?;
            let ps = atoms::lower_player_ref(*gain_player, acc, ctx)?;
            let amt = value::lower_value_expr(amount, ctx)?;
            acc.push(Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                ps, amt,
            ))));
            Ok(())
        }
        v2::Cost::Forage => {
            let exile_gy = v2::Cost::Exile {
                count: v2::ValueExpr::Const(3),
                filter: v2::ObjectFilter {
                    any_card: true,
                    ..Default::default()
                },
                from: vec![v2::ZoneRef {
                    zone: v2::ZoneKind::Graveyard,
                    owner: v2::ZoneOwner::You,
                }],
            };
            let sac_food = v2::Cost::Sacrifice {
                count: v2::ValueExpr::Const(1),
                filter: v2::ObjectFilter {
                    subtypes: vec!["Food".to_string()],
                    ..Default::default()
                },
            };
            let or_cost = v2::Cost::Or(Box::new(exile_gy), Box::new(sac_food));
            lower_inline_pay_cost(player, &or_cost, acc, ctx)
        }
        v2::Cost::BeholdCount { count, filter } => {
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            effect::register_filter_player_targets(filter, acc, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let amt = value::lower_value_expr(count, ctx)?;
            let ef = filter::lower_object_filter(filter, ctx)?;
            let single = Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::Behold {
                    filter: Box::new(ef),
                    optional: false,
                },
            )));
            acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec::counted(
                amt,
                ExecutableBody::new(BodyTarget::None, vec![single]),
            ))));
            Ok(())
        }
        v2::Cost::RemoveEitherCounter {
            kind1,
            kind2,
            subject,
        } => {
            let c1 = v2::Cost::RemoveCounters {
                kind: kind1.clone(),
                count: v2::ValueExpr::Const(1),
                subject: subject.clone(),
                all: false,
            };
            let c2 = v2::Cost::RemoveCounters {
                kind: kind2.clone(),
                count: v2::ValueExpr::Const(1),
                subject: subject.clone(),
                all: false,
            };
            let or_cost = v2::Cost::Or(Box::new(c1), Box::new(c2));
            lower_inline_pay_cost(player, &or_cost, acc, ctx)
        }
        v2::Cost::PayCostAnyNumberOfTimes(inner) => {
            lower_inline_pay_cost_repeated(player, inner, 256, acc, ctx)
        }
        v2::Cost::PayCostUpToTimes { cost: inner, max } => {
            lower_inline_pay_cost_repeated(player, inner, u16::from(*max), acc, ctx)
        }
        v2::Cost::ChooseColorFrom(mask) => {
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps,
                domain: PromptDomain::Color {
                    allowed: atoms::lower_color_mask(*mask),
                },
                category: ChoiceCategory::Generic,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            Ok(())
        }
        v2::Cost::UnattachEquipment => {
            let equip_flt = v2::ObjectFilter {
                subtypes: vec!["Equipment".to_string()],
                predicates: vec![v2::FilterPredicate::AttachedTo(Box::new(
                    v2::SubjectRef::SelfObject,
                ))],
                ..Default::default()
            };
            let ef = filter::lower_object_filter(&equip_flt, ctx)?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            emit_object_mutation_selected(
                ObjectQuery::zone(QueryZone::Battlefield, ef),
                ZoneSelection::Prompt {
                    chooser: ps,
                    min: Box::new(EngineValueExpr::literal(1)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    category: ChoiceCategory::Generic,
                    hidden: false,
                },
                EngineObjectMutation::Attach(AttachOp::Unattach),
                acc,
                ctx,
            )
        }
        v2::Cost::Waterbend(mc) => {
            let (mana, x_symbols, hybrids) = atoms::lower_mana_cost(mc)?;
            if !hybrids.is_empty() {
                return Err(LoweringError::Unsupported("v2:player-pay-cost-unsupported"));
            }
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let ok = ctx.alloc_binding()?;
            acc.push(Instruction::BindEnv {
                binding: ok,
                value: Box::new(ExecValue::Bool(false)),
            });
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::KeywordAction(
                    spellwake_engine::toolbox::PlayerKeywordAction::PayWaterbend {
                        mana,
                        x_symbols,
                        optional: true,
                        helpers: None,
                        bind_paid: Some(ok),
                    },
                ),
            ))));
            ctx.last_succeeded_binding = Some(ok);
            Ok(())
        }
        v2::Cost::VocalAction(spec) => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let ok = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps,
                domain: PromptDomain::yes_no(super::cost::format_vocal_cost_prompt(spec)),
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: ok,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            ctx.bindings.last_tabletop_yes_no_binding = Some(ok);
            ctx.last_succeeded_binding = Some(ok);
            Ok(())
        }
        v2::Cost::PhysicalTabletopAction(act) => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let ok = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps,
                domain: PromptDomain::yes_no(super::cost::format_physical_cost_prompt(*act)),
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: ok,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            ctx.bindings.last_tabletop_yes_no_binding = Some(ok);
            ctx.last_succeeded_binding = Some(ok);
            Ok(())
        }
        v2::Cost::ThrowIntoAir {
            min_height_feet,
            while_seated,
            ..
        } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(player, acc, ctx)?;
            let ok = ctx.alloc_binding()?;
            let seated = if *while_seated { " while seated" } else { "" };
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps,
                domain: PromptDomain::yes_no(format!(
                    "Throw this permanent into the air at least {min_height_feet} feet above your head{seated}"
                )),
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: ok,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            ctx.bindings.last_tabletop_yes_no_binding = Some(ok);
            ctx.last_succeeded_binding = Some(ok);
            Ok(())
        }
        _ => Err(LoweringError::Unsupported("v2:player-pay-cost-unsupported")),
    }
}

fn lower_inline_pay_cost_repeated(
    player: v2::PlayerRef,
    inner: &v2::Cost,
    max_iterations: u16,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let ps = atoms::lower_player_ref(player, acc, ctx)?;
    let prev_ok = ctx.last_succeeded_binding;
    let prev_moved = ctx.last_moved_binding;
    let prev_unchosen = ctx.last_unchosen_binding;
    let mut sub_acc = BodyAcc::new();
    sub_acc.target = acc.target.clone();
    sub_acc.target_set = acc.target_set;
    let res = lower_inline_pay_cost(player, inner, &mut sub_acc, ctx);
    let sub_ok = ctx.last_succeeded_binding;
    ctx.last_succeeded_binding = prev_ok;
    ctx.last_moved_binding = prev_moved;
    ctx.last_unchosen_binding = prev_unchosen;
    res?;
    if sub_acc.target != acc.target || sub_acc.target_set != acc.target_set {
        return Err(LoweringError::Unsupported("v2:player-pay-cost-unsupported"));
    }
    let iter_ok = (sub_ok != prev_ok).then_some(sub_ok).flatten();
    let body = ExecutableBody::new(BodyTarget::None, sub_acc.instructions);
    acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec {
        body,
        count: None,
        continue_if: iter_ok.map(EngineConditionExpr::BoundBool),
        check_before_first: false,
        optional_repeat_by: Some(ps),
        reset_continue_slot: iter_ok,
        player_rebind: None,
        max_iterations,
        completed_iterations: 0,
    })));
    Ok(())
}

fn emit_object_mutation(
    query: ObjectQuery,
    op: EngineObjectMutation,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    emit_object_mutation_selected(query, ZoneSelection::All, op, acc, ctx)
}

fn emit_object_mutation_selected(
    source: ObjectQuery,
    selection: ZoneSelection,
    op: EngineObjectMutation,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    // Preserve outer antecedents (such as TriggerSubject on Yorvo) when mutating Source,
    // AttachedHost, or TriggerSubject in place with ZoneSelection::All; always bind group
    // queries and prompted/random selections so downstream "that much" / "tapped this way"
    // references observe the exact mutated objects and LKI snapshots.
    let bind_as_last_moved = matches!(
        source,
        ObjectQuery::ZoneScan { .. }
            | ObjectQuery::Union(_)
            | ObjectQuery::Difference(_, _)
            | ObjectQuery::Intersect(_, _)
            | ObjectQuery::Filtered { .. }
            | ObjectQuery::Take { .. }
    ) || matches!(
        selection,
        ZoneSelection::Prompt { .. } | ZoneSelection::Random { .. }
    ) || (ctx.last_moved_binding.is_none()
        && !matches!(
            source,
            ObjectQuery::Source | ObjectQuery::AttachedHost | ObjectQuery::TriggerSubject
        ));
    let mutates_source_in_place =
        matches!(source, ObjectQuery::Source) && matches!(selection, ZoneSelection::All);
    let mut spec = MutateObjectSpec::with_selection(source, selection, op);
    let ok = ctx.alloc_binding()?;
    if bind_as_last_moved {
        let mutated = ctx.alloc_binding()?;
        spec.bind_mutated = Some(mutated);
        ctx.last_moved_binding = Some(mutated);
        ctx.last_antecedent_is_source = false;
    } else if mutates_source_in_place {
        ctx.last_antecedent_is_source = true;
    }
    spec.bind_succeeded = Some(ok);
    ctx.last_succeeded_binding = Some(ok);
    acc.push(Instruction::MutateObject(Box::new(spec)));
    Ok(())
}

fn emit_cost_zone_op(
    source: ObjectQuery,
    selection: ZoneSelection,
    destination: EngineZoneDest,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let ok = ctx.alloc_binding()?;
    let moved = ctx.alloc_binding()?;
    let unchosen = if matches!(
        selection,
        ZoneSelection::Prompt { .. } | ZoneSelection::Random { .. }
    ) {
        Some(ctx.alloc_binding()?)
    } else {
        None
    };
    let mut spec = ZoneOpSpec::simple(source, selection, destination);
    spec.bind_moved = Some(moved);
    spec.bind_succeeded = Some(ok);
    spec.bind_unchosen = unchosen;
    ctx.last_moved_binding = Some(moved);
    ctx.last_succeeded_binding = Some(ok);
    if let Some(uid) = unchosen {
        ctx.last_unchosen_binding = Some(uid);
    }
    acc.push(Instruction::ZoneOp(Box::new(spec)));
    Ok(())
}

fn lower_become_colors_of_choice(
    subject: &v2::SubjectRef,
    duration: &v2::Duration,
    min_colors: u8,
    add_colors: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> Result<(), LoweringError> {
    let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
    let query = lower_mutation_subject_query(subject, acc, ctx)?;
    let colors_slot = ctx.alloc_binding()?;
    let opt_slot = ctx.alloc_binding()?;
    acc.push(Instruction::BindEnv {
        binding: colors_slot,
        value: Box::new(ExecValue::Colors(EngineColorMask::EMPTY)),
    });
    let color_choices = [
        ("White", Color::White),
        ("Blue", Color::Blue),
        ("Black", Color::Black),
        ("Red", Color::Red),
        ("Green", Color::Green),
    ];
    let labels = color_choices.iter().map(|(l, _)| (*l).to_owned()).collect();
    let option_branches = color_choices
        .iter()
        .map(|(_, c)| {
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::BindEnv {
                    binding: colors_slot,
                    value: Box::new(ExecValue::UnionBoundColor(*c)),
                }],
            )
        })
        .collect();
    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
        domain: PromptDomain::Options {
            labels,
            min: min_colors,
            max: 5,
            allow_repeat: false,
            secret: false,
            exclude_used_on_source: false,
            dynamic_count: None,
        },
        category: ChoiceCategory::Generic,
        bind_to: opt_slot,
        bind_unchosen: None,
        tag_partition: None,
        auto_resolve_trivial: false,
        option_branches,
    })));
    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::resolved_parts(
            resolved_parts_query(query, acc),
            ResolvedPartsSpec(vec![ResolvedPartSpec::BoundColors {
                binding: colors_slot,
                add: add_colors,
            }]),
            dur,
        ),
    )));
    Ok(())
}

fn resolved_parts_query(query: ObjectQuery, acc: &BodyAcc) -> ObjectQuery {
    if matches!(query, ObjectQuery::Targets) && matches!(acc.target, BodyTarget::AnyTarget(_)) {
        ObjectQuery::Filtered {
            source: Box::new(ObjectQuery::Targets),
            filter: Box::new(EngineObjectFilter::any()),
        }
    } else {
        query
    }
}

fn is_plain_source_self_selector(sel: &PermanentSelector) -> bool {
    *sel == PermanentSelector {
        controller: ControllerSelector::SourceItself,
        ..PermanentSelector::default()
    }
}

fn is_source_relative_blocking_restriction(br: &BlockingRestriction) -> bool {
    matches!(
        br,
        BlockingRestriction::BlockerPowerAtLeastSource
            | BlockingRestriction::BlockerPowerAtLeastPowerOf(_)
            | BlockingRestriction::CannotBlockSource
            | BlockingRestriction::CannotBlockObject(_)
            | BlockingRestriction::MustBlockSource
            | BlockingRestriction::MustBlockObject(_)
            | BlockingRestriction::CannotBeBlockedBySource
            | BlockingRestriction::CannotBeBlockedByObject(_)
            | BlockingRestriction::CannotAttackSourceController
            | BlockingRestriction::CannotAttackPlayer(_)
    )
}

fn merge_granted_ability_change(dst: &mut Option<AbilityChange>, src: AbilityChange) -> bool {
    let Some(existing) = dst.as_mut() else {
        *dst = Some(src);
        return true;
    };
    if existing.removal.is_some()
        || src.removal.is_some()
        || (!existing.granted_keywords.is_empty() && !src.removed_keywords.is_empty())
        || existing.suppressed_activations.is_some()
        || src.suppressed_activations.is_some()
        || (existing.granted_toxic.is_some() && src.granted_toxic.is_some())
    {
        return false;
    }
    existing.granted_keywords.extend(src.granted_keywords);
    existing.removed_keywords.extend(src.removed_keywords);
    existing.suppressed_keywords.extend(src.suppressed_keywords);
    existing.doesnt_untap |= src.doesnt_untap;
    existing.granted_exalted = existing.granted_exalted.saturating_add(src.granted_exalted);
    existing.grants_unblockable |= src.grants_unblockable;
    existing.granted_triggers.extend(src.granted_triggers);
    if existing.granted_toxic.is_none() {
        existing.granted_toxic = src.granted_toxic;
    }
    existing
        .granted_combat_keywords
        .extend(src.granted_combat_keywords);
    true
}

const ALL_PLAYER_COUNTER_KINDS: [EngineCounterKind; 4] = [
    EngineCounterKind::Poison,
    EngineCounterKind::Experience,
    EngineCounterKind::Energy,
    EngineCounterKind::Rad,
];

fn subject_is_player_counter_target(
    subject: &v2::SubjectRef,
    explicit_player_counter: bool,
    acc: &BodyAcc,
    ctx: &LowerCtx<'_>,
) -> bool {
    match subject {
        v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer) => {
            if explicit_player_counter {
                return true;
            }
            let has_player_context = ctx.in_loop_player
                || ctx.last_player_target.is_some()
                || matches!(acc.target, BodyTarget::Player { .. });
            has_player_context && !ctx.has_object_target && ctx.last_moved_binding.is_none()
        }
        other if atoms::is_player_subject(other) => true,
        _ => false,
    }
}

fn emit_player_counter_op(
    subject: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
    emit: impl FnOnce(ResolvingPlayer, &mut BodyAcc) -> LowerResult<()>,
) -> LowerResult<()> {
    match subject {
        v2::SubjectRef::Player(v2::PlayerRef::AnyOpponent) => {
            effect::emit_choose_any_opponent(acc, ctx)?;
            emit(ResolvingPlayer::ChosenPlayer, acc)
        }
        v2::SubjectRef::Player(
            p @ (v2::PlayerRef::EachPlayer
            | v2::PlayerRef::EachOpponent
            | v2::PlayerRef::EachOtherPlayer),
        ) if !ctx.in_loop_player => {
            let group = match p {
                v2::PlayerRef::EachPlayer => AffectedPlayers::EachPlayer,
                v2::PlayerRef::EachOpponent => AffectedPlayers::EachOpponent,
                v2::PlayerRef::EachOtherPlayer => AffectedPlayers::EachOtherPlayer,
                _ => unreachable!(),
            };
            let mut sub_acc = BodyAcc::new();
            ctx.in_loop_player = true;
            let res = emit(ResolvingPlayer::LoopPlayer, &mut sub_acc);
            ctx.in_loop_player = false;
            res?;
            let sub_body = sub_acc.into_body()?;
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(PlayerSelector::Group(group)),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(sub_body),
            });
            Ok(())
        }
        v2::SubjectRef::Player(p) => {
            let rp = atoms::lower_resolving_player(*p, acc, ctx)?;
            emit(rp, acc)
        }
        v2::SubjectRef::TargetPlayer {
            opponent_only,
            count,
        } => {
            if matches!(count, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1)) {
                acc.register_target(
                    BodyTarget::Player {
                        opponents_only: *opponent_only,
                    },
                    *count,
                )?;
                ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                return emit(ResolvingPlayer::TargetPlayer, acc);
            }
            let (min, max) = atoms::lower_target_count_bounds(*count)?;
            let slot = ctx.alloc_binding()?;
            acc.register_multi_slot(TargetSlotSpec::new(
                SingleTargetKind::Player {
                    opponents_only: *opponent_only,
                },
                min,
                max,
                slot,
            ))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            let mut sub_acc = BodyAcc::new();
            let prev = ctx.in_loop_player;
            ctx.in_loop_player = true;
            let res = emit(ResolvingPlayer::LoopPlayer, &mut sub_acc);
            ctx.in_loop_player = prev;
            res?;
            let sub_body = sub_acc.into_body()?;
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(PlayerSelector::Group(AffectedPlayers::BoundSlot(slot))),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(sub_body),
            });
            Ok(())
        }
        other if atoms::is_player_subject(other) => {
            let selector = atoms::lower_subject_to_player_selector(other, acc, ctx)?;
            let mut sub_acc = BodyAcc::new();
            let prev = ctx.in_loop_player;
            ctx.in_loop_player = true;
            let res = emit(ResolvingPlayer::LoopPlayer, &mut sub_acc);
            ctx.in_loop_player = prev;
            res?;
            let sub_body = sub_acc.into_body()?;
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(selector),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(sub_body),
            });
            Ok(())
        }
        _ => Err(LoweringError::Unsupported("v2:subject:player-as-object")),
    }
}

fn is_vacuous_exclude_permanent_player_condition(cond: &v2::ConditionExpr) -> bool {
    let v2::ConditionExpr::SubjectMatches { subject, filter } = cond else {
        return false;
    };
    if !matches!(
        subject.as_ref(),
        v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
    ) {
        return false;
    }
    filter.all_types.is_empty()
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
        && filter.zones.is_empty()
        && filter.combat.is_none()
        && filter.tapped.is_none()
        && filter.token.is_none()
        && filter.required_keywords.is_empty()
        && filter.forbidden_keywords.is_empty()
        && filter.stat_bounds.is_empty()
        && filter.flags.is_empty()
        && !filter.any_permanent
        && !filter.any_card
        && !filter.any_spell
        && !filter.is_ability
        && filter.predicates.len() == 1
        && matches!(
            &filter.predicates[0],
            v2::FilterPredicate::Exclude(excl)
                if matches!(
                    excl.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatObject
                    )
                )
        )
}

pub(crate) fn try_extract_permanent_or_player_target(
    subject: &v2::SubjectRef,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<(EngineObjectFilter, bool, v2::TargetCount)>> {
    let v2::SubjectRef::Compound(parts) = subject else {
        return Ok(None);
    };
    let mut obj_parts = Vec::new();
    let mut player_part: Option<(bool, v2::TargetCount)> = None;
    for part in parts {
        match part {
            v2::SubjectRef::TargetObject { .. } => obj_parts.push(part.clone()),
            v2::SubjectRef::TargetPlayer {
                opponent_only,
                count,
            } => {
                if player_part.is_some() {
                    return Ok(None);
                }
                player_part = Some((*opponent_only, *count));
            }
            v2::SubjectRef::Player(v2::PlayerRef::TargetPlayer) => {
                if player_part.is_some() {
                    return Ok(None);
                }
                player_part = Some((false, v2::TargetCount::Exact(1)));
            }
            v2::SubjectRef::Player(v2::PlayerRef::TargetOpponent) => {
                if player_part.is_some() {
                    return Ok(None);
                }
                player_part = Some((true, v2::TargetCount::Exact(1)));
            }
            v2::SubjectRef::PlayerWithCondition {
                player: player @ (v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent),
                condition,
            } if is_vacuous_exclude_permanent_player_condition(condition) => {
                if player_part.is_some() {
                    return Ok(None);
                }
                player_part = Some((
                    *player == v2::PlayerRef::TargetOpponent,
                    v2::TargetCount::Exact(1),
                ));
            }
            _ => return Ok(None),
        }
    }
    let Some((opponents_only, player_count)) = player_part else {
        return Ok(None);
    };
    if obj_parts.is_empty() {
        return Ok(None);
    }
    let obj_subj = if obj_parts.len() == 1 {
        obj_parts.remove(0)
    } else {
        v2::SubjectRef::Compound(obj_parts)
    };
    let (bt, obj_count) = atoms::lower_subject_to_target(&obj_subj, ctx)?;
    let BodyTarget::Object {
        zone: TargetZone::Battlefield,
        filter,
    } = bt
    else {
        return Ok(None);
    };
    let count = if !matches!(obj_count, v2::TargetCount::Exact(1)) {
        obj_count
    } else {
        player_count
    };
    Ok(Some((filter, opponents_only, count)))
}

#[allow(clippy::too_many_arguments)]
fn emit_permanent_or_player_counter_branch(
    permanent: EngineObjectFilter,
    opponents_only: bool,
    tc: v2::TargetCount,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
    emit_player: impl FnOnce(BindingId, &mut BodyAcc) -> LowerResult<()>,
    emit_object: impl FnOnce(BindingId, &mut BodyAcc, &mut LowerCtx<'_>) -> LowerResult<()>,
) -> LowerResult<()> {
    let (min, max) = atoms::lower_target_count_bounds(tc)?;
    let slot = ctx.alloc_binding()?;
    acc.register_multi_slot(TargetSlotSpec::new(
        SingleTargetKind::PermanentOrPlayer {
            permanent,
            opponents_only,
        },
        min,
        max,
        slot,
    ))?;
    ctx.has_object_target = true;
    let branch_idx = acc.instructions.len();
    acc.push(Instruction::BranchCondition {
        condition: Box::new(EngineConditionExpr::TargetIsPlayer),
        destination: 0,
    });
    emit_player(slot, acc)?;
    let jump_idx = acc.instructions.len();
    acc.push(Instruction::Jump { destination: 0 });
    let obj_start = acc.instructions.len();
    emit_object(slot, acc, ctx)?;
    let after_all = acc.instructions.len();
    if let Some(Instruction::BranchCondition { destination, .. }) =
        acc.instructions.get_mut(branch_idx)
    {
        *destination = obj_start;
    }
    if let Some(Instruction::Jump { destination }) = acc.instructions.get_mut(jump_idx) {
        *destination = after_all;
    }
    Ok(())
}

fn try_apply_mana_restriction_to_instructions(
    instructions: &mut [Instruction],
    restriction: &ManaRestriction,
) -> bool {
    let mut applied = false;
    for ins in instructions.iter_mut().rev() {
        match ins {
            Instruction::MutatePlayer(spec) => {
                if let EnginePlayerMutation::AddMana(yield_kind) = &mut spec.op
                    && try_apply_mana_restriction_to_yield(yield_kind, restriction.clone())
                {
                    applied = true;
                    continue;
                }
                if applied {
                    break;
                }
            }
            Instruction::RepeatLoop(spec) => {
                if try_apply_mana_restriction_to_instructions(
                    &mut spec.body.instructions,
                    restriction,
                ) {
                    applied = true;
                    break;
                }
            }
            Instruction::PromptChoice(spec) => {
                let mut branch_applied = false;
                for branch in &mut spec.option_branches {
                    if try_apply_mana_restriction_to_instructions(
                        &mut branch.instructions,
                        restriction,
                    ) {
                        branch_applied = true;
                    }
                }
                if branch_applied {
                    applied = true;
                    break;
                }
            }
            Instruction::ForEach { body, .. }
            | Instruction::ForEachPlayerQuery { body, .. }
            | Instruction::EmitReflexiveTrigger { body, .. } => {
                if try_apply_mana_restriction_to_instructions(&mut body.instructions, restriction) {
                    applied = true;
                    break;
                }
            }
            _ => {
                if applied {
                    break;
                }
            }
        }
    }
    applied
}

fn is_plain_permanents_you_control_filter(flt: &v2::ObjectFilter) -> bool {
    flt.any_permanent
        && !flt.any_card
        && !flt.any_spell
        && !flt.is_ability
        && flt.controller == Some(spellwake_oracle_compiler::ast::ControllerRelation::You)
        && flt.owner.is_none()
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
        && flt.zones.is_empty()
        && flt.combat.is_none()
        && flt.tapped.is_none()
        && flt.token.is_none()
        && flt.required_keywords.is_empty()
        && flt.forbidden_keywords.is_empty()
        && flt.stat_bounds.is_empty()
        && flt.flags.is_empty()
        && flt.predicates.is_empty()
}

fn can_lower_granted_static_into_parts(
    st: &StaticContinuousAbility,
    ability_change: Option<&AbilityChange>,
    used_buckets: &BTreeSet<u8>,
) -> bool {
    match st {
        StaticContinuousAbility::UntapRule {
            rule: StaticUntapRule::SourceSkipsUntap,
            ..
        } => true,
        StaticContinuousAbility::Battlefield {
            selector,
            parts: StaticParts(inner_parts),
            ..
        } if is_plain_source_self_selector(selector) => {
            let mut local_buckets = used_buckets.clone();
            let mut has_change = ability_change.is_some();
            let mut has_removal = ability_change.is_some_and(|c| c.removal.is_some());
            let mut has_suppressed =
                ability_change.is_some_and(|c| c.suppressed_activations.is_some());
            let mut has_toxic = ability_change.is_some_and(|c| c.granted_toxic.is_some());
            for inner_part in inner_parts {
                match inner_part {
                    StaticPart::BlockingRestriction(br)
                        if !is_source_relative_blocking_restriction(br) => {}
                    StaticPart::GrantTrigger(_)
                    | StaticPart::GrantActivated(_)
                    | StaticPart::GrantActivatedRestricted { .. }
                    | StaticPart::GrantLoyalty { .. }
                    | StaticPart::GrantAnyColorMana
                    | StaticPart::GrantFixedColorMana(_)
                    | StaticPart::GrantMana(_) => {}
                    StaticPart::Abilities(change) => {
                        if has_change
                            && (has_removal
                                || change.removal.is_some()
                                || has_suppressed
                                || change.suppressed_activations.is_some()
                                || (has_toxic && change.granted_toxic.is_some()))
                        {
                            return false;
                        }
                        has_change = true;
                        has_removal |= change.removal.is_some();
                        has_suppressed |= change.suppressed_activations.is_some();
                        has_toxic |= change.granted_toxic.is_some();
                    }
                    StaticPart::SetPT(NumericPair {
                        power: NumericExpression::Literal(_),
                        toughness: NumericExpression::Literal(_),
                    }) => {
                        if !local_buckets.insert(4u8) {
                            return false;
                        }
                    }
                    StaticPart::ModifyPT(NumericPair {
                        power: NumericExpression::Literal(_),
                        toughness: NumericExpression::Literal(_),
                    }) => {
                        if !local_buckets.insert(5u8) {
                            return false;
                        }
                    }
                    StaticPart::SwitchPT => {
                        if !local_buckets.insert(6u8) {
                            return false;
                        }
                    }
                    _ => return false,
                }
            }
            true
        }
        other if super::static_ability::is_grantable_static_ability(other) => true,
        _ => false,
    }
}

fn query_is_battlefield_only(query: &ObjectQuery, acc: &BodyAcc, ctx: &LowerCtx<'_>) -> bool {
    match query {
        ObjectQuery::Source => !ctx.is_spell_body,
        ObjectQuery::AttachedHost | ObjectQuery::CreatedTokens => true,
        ObjectQuery::Targets | ObjectQuery::TargetsWithPairedPartner => matches!(
            acc.target,
            BodyTarget::Object {
                zone: TargetZone::Battlefield,
                ..
            }
        ),
        ObjectQuery::ZoneScan { zone, .. } => matches!(
            zone,
            QueryZone::Battlefield | QueryZone::BattlefieldControlledBy(_)
        ),
        ObjectQuery::Filtered { source, .. } | ObjectQuery::Take { source, .. } => {
            query_is_battlefield_only(source, acc, ctx)
        }
        _ => false,
    }
}

fn temporary_static_allowed_with_source(ability: &StaticContinuousAbility) -> bool {
    match ability {
        StaticContinuousAbility::DamageRule { rule, .. } => matches!(
            rule,
            StaticDamageRule::PreventNoncombat
                | StaticDamageRule::PreventHalfIncoming
                | StaticDamageRule::DoubleToOpponents
                | StaticDamageRule::ReplaceSubtypeCombatWithMill(_)
                | StaticDamageRule::LethalUsesPower
                | StaticDamageRule::DamageNotRemovedDuringCleanup
                | StaticDamageRule::LethalRequiresSingleSource
                | StaticDamageRule::DamagedCreaturesCannotBeRegenerated
                | StaticDamageRule::DamageToFilterCantBePreventedOrRedirected(_)
                | StaticDamageRule::DamageCannotBePrevented
                | StaticDamageRule::MinimumLifeTotal { .. }
                | StaticDamageRule::ModifyDamage { .. }
                | StaticDamageRule::ConditionalModifyDamage { .. }
                | StaticDamageRule::RedirectDamage { .. }
        ),
        StaticContinuousAbility::DrawRule { rule, .. } => {
            !matches!(rule, StaticDrawRule::EmptyDrawPutCounters { .. })
        }
        StaticContinuousAbility::UntapRule { rule, .. } => matches!(
            rule,
            StaticUntapRule::UntapMatchingDuringOtherPlayersUntap(_)
                | StaticUntapRule::UntapMatchingDuringEachPlayersUntap(_)
        ),
        StaticContinuousAbility::Restriction { rule, .. } => !matches!(
            rule,
            StaticRestriction::EnchantedPlayerCastLimit
                | StaticRestriction::FlashSacrificeAtCleanup
        ),
        StaticContinuousAbility::Modifier { rule, .. } => matches!(
            rule,
            StaticModifierRule::DoubleCreatedTokens
                | StaticModifierRule::DoublePlacedCounters
                | StaticModifierRule::DoubleActorPlacedCounters
                | StaticModifierRule::OthersEnterWithCounters { .. }
                | StaticModifierRule::OthersEnterWithCountersExpr { .. }
                | StaticModifierRule::ModifyCounters { .. }
                | StaticModifierRule::ModifyTokens { .. }
                | StaticModifierRule::ModifyTokenSubtype { .. }
                | StaticModifierRule::ModifyTokensFiltered { .. }
                | StaticModifierRule::StealCreatedTokens { .. }
                | StaticModifierRule::CrewAndSaddlePowerBonus { .. }
                | StaticModifierRule::ModifyMaxHandSize { .. }
                | StaticModifierRule::ConvertUnspentMana { .. }
                | StaticModifierRule::BonusTokenOnCreate { .. }
                | StaticModifierRule::HalveOpponentCounters
                | StaticModifierRule::HalveTokens { .. }
                | StaticModifierRule::AllPlayersAddMana
                | StaticModifierRule::IgnoreSorceryActivationRestriction { .. }
                | StaticModifierRule::PlayerIsSubtype { .. }
                | StaticModifierRule::ModifyLifeGain { .. }
                | StaticModifierRule::ConditionalModifyLifeGain { .. }
                | StaticModifierRule::IgnoreLegendRule
                | StaticModifierRule::IgnoreLegendForSelector(_)
                | StaticModifierRule::AttachmentRestriction(_)
                | StaticModifierRule::RetainMana { .. }
                | StaticModifierRule::TwiceLoyaltyPerTurn { .. }
                | StaticModifierRule::AdditionalCreatureDeathTrigger
        ),
        StaticContinuousAbility::CostModifier { modifier, .. } => matches!(
            modifier,
            SpellCostModifier::Discount {
                amount: SpellDiscount::Fixed(_)
                    | SpellDiscount::PerExperienceCounter(_)
                    | SpellDiscount::ControlledCreaturesWithPlusOneCounters
                    | SpellDiscount::Dynamic(_),
                ..
            } | SpellCostModifier::IncreaseExceptType { .. }
                | SpellCostModifier::Increase { .. }
                | SpellCostModifier::IncreaseMana { .. }
                | SpellCostModifier::SubtypeDiscountFromCommandOrBattlefield { .. }
                | SpellCostModifier::FreeSubtypeCreatureSpells(_)
                | SpellCostModifier::FreeColorlessHandSpellOnce
                | SpellCostModifier::PayLifeForEnchantmentOwnTurnOnce
                | SpellCostModifier::NonartifactSpellsHaveImprovise
                | SpellCostModifier::HighManaValueProtected { .. }
                | SpellCostModifier::FirstSpellRule { .. }
                | SpellCostModifier::AlternativeForMatching { .. }
        ),
        StaticContinuousAbility::CastPermission { permission, .. } => !matches!(
            permission,
            CastPermissionRule::PlayLibraryTop(LibraryTopPermission::CreatureOfSourceEntryType)
        ),
        StaticContinuousAbility::Battlefield { .. }
        | StaticContinuousAbility::EventReplacement { .. }
        | StaticContinuousAbility::ManaReplacement { .. }
        | StaticContinuousAbility::PlayerKeywordGrant { .. }
        | StaticContinuousAbility::ControlChangeProhibition { .. }
        | StaticContinuousAbility::IgnoreOpponentsPlayerHexproof { .. }
        | StaticContinuousAbility::ManaSpendConversion { .. }
        | StaticContinuousAbility::IgnorableStatic { .. }
        | StaticContinuousAbility::AsBecomesAttachedChoice { .. }
        | StaticContinuousAbility::AdditionalVotes { .. }
        | StaticContinuousAbility::CombatTargetRule { .. }
        | StaticContinuousAbility::FlexibleCombatDamage { .. }
        | StaticContinuousAbility::MustTargetFilter { .. }
        | StaticContinuousAbility::OpponentEffectProhibition { .. }
        | StaticContinuousAbility::CountersRemainOnZoneChange { .. }
        | StaticContinuousAbility::CostSacrificeRestriction { .. }
        | StaticContinuousAbility::CastTargetRestriction { .. } => true,
        StaticContinuousAbility::CharacteristicDefining { .. }
        | StaticContinuousAbility::CommandZoneActive { .. }
        | StaticContinuousAbility::PregameRule { .. }
        | StaticContinuousAbility::SupplementalRule { .. }
        | StaticContinuousAbility::Companion { .. }
        | StaticContinuousAbility::CommanderDeckRule { .. }
        | StaticContinuousAbility::DeckMaxCopies { .. }
        | StaticContinuousAbility::AlternativePowerCost { .. }
        | StaticContinuousAbility::PayLifeAsManaAbility { .. }
        | StaticContinuousAbility::GraveyardCountAsNamed { .. }
        | StaticContinuousAbility::AsYouCascade { .. }
        | StaticContinuousAbility::DynamicCardCopy { .. }
        | StaticContinuousAbility::ZoneEntryProhibition { .. } => false,
    }
}

#[allow(dead_code)]
fn selector_is_source_independent(sel: &PermanentSelector) -> bool {
    matches!(sel.controller, ControllerSelector::Any)
        && sel.owner.is_none()
        && !sel.attached_to_source
        && !sel.exclude_source
        && !sel.matches_source_entry_type
        && !sel.matches_source_entry_color
        && !sel.source_has_imprinted_creature
        && !sel.attached_to_source_permanent
        && !sel.attached_to_source_host
        && !sel.paired_with_source
        && !sel.sole_controlled_creature
        && !sel.while_controlling_own_commander
        && sel.station_at.is_none()
        && sel.source_condition.is_none()
        && sel.controller_type_threshold.is_none()
        && sel.devotion_below.is_none()
        && sel.controlled_creatures_and_typed_tokens.is_none()
        && sel.power_anchor.is_none()
        && !sel.enchanted_by_controller_aura
        && !matches!(
            sel.combat_role,
            Some(spellwake_engine::characteristics::CombatSelector::AttackingChosenPlayer)
        )
        && !matches!(
            sel.name,
            NameFilter::SharesWithSource
                | NameFilter::DifferentFromSource
                | NameFilter::MatchesSourceChosenName
        )
        && sel.any_of.iter().all(selector_is_source_independent)
}

#[allow(dead_code)]
fn numeric_expr_is_source_independent(expr: &NumericExpression) -> bool {
    match expr {
        NumericExpression::Literal(_) => true,
        NumericExpression::ZoneCount { zone, .. } => {
            matches!(zone, StaticZone::AllGraveyards | StaticZone::AnyBattlefield)
        }
        NumericExpression::Count { selector, .. } => selector_is_source_independent(selector),
        NumericExpression::Add(lhs, rhs) => {
            numeric_expr_is_source_independent(lhs) && numeric_expr_is_source_independent(rhs)
        }
        NumericExpression::Scale { expr, .. } | NumericExpression::Cap { expr, .. } => {
            numeric_expr_is_source_independent(expr)
        }
        _ => false,
    }
}

#[allow(dead_code)]
fn static_part_is_source_independent(part: &StaticPart) -> bool {
    match part {
        StaticPart::SetPT(pair) | StaticPart::ModifyPT(pair) => {
            numeric_expr_is_source_independent(&pair.power)
                && numeric_expr_is_source_independent(&pair.toughness)
        }
        StaticPart::SetPower(expr) | StaticPart::SetToughness(expr) => {
            numeric_expr_is_source_independent(expr)
        }
        StaticPart::SetPTToOwnManaValue
        | StaticPart::ModifyPTPerOwnColor { .. }
        | StaticPart::SwitchPT
        | StaticPart::GrantTrigger(_)
        | StaticPart::GrantActivated(_)
        | StaticPart::GrantActivatedRestricted { .. }
        | StaticPart::GrantLoyalty { .. }
        | StaticPart::GrantAnyColorMana
        | StaticPart::GrantFixedColorMana(_)
        | StaticPart::GrantMana(_)
        | StaticPart::Abilities(_)
        | StaticPart::CombatDeclarationTax(_) => true,
        StaticPart::BlockingRestriction(br) => !is_source_relative_blocking_restriction(br),
        StaticPart::GrantRestriction(rule) => !matches!(
            rule.as_ref(),
            StaticRestriction::EnchantedPlayerCastLimit
                | StaticRestriction::FlashSacrificeAtCleanup
        ),
        _ => false,
    }
}

fn lower_granted_static_continuous(
    st: StaticContinuousAbility,
    query: &ObjectQuery,
    dur: ResolvedDuration,
    acc: &BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ApplyContinuousSpec> {
    let source_effective_dur = if dur == ResolvedDuration::NoStatedDuration {
        ResolvedDuration::WhileAbilitySourceOnBattlefield
    } else {
        dur.clone()
    };
    match st {
        StaticContinuousAbility::Battlefield {
            selector,
            parts: StaticParts(parts),
            ..
        } if is_recipient_self_selector(&selector)
            && !parts.is_empty()
            && parts
                .iter()
                .all(|part| matches!(part, StaticPart::CombatDeclarationTax(_)))
            && query_is_battlefield_only(query, acc, ctx) =>
        {
            let bf_static = StaticContinuousAbility::Battlefield {
                id: ctx.alloc_static_id(),
                selector: PermanentSelector::default(),
                parts: StaticParts(parts),
            };
            Ok(ApplyContinuousSpec::static_rule(
                Some(resolved_parts_query(query.clone(), acc)),
                bf_static,
                dur,
            ))
        }
        StaticContinuousAbility::Restriction { rule, .. } => {
            if !matches!(
                rule,
                StaticRestriction::EnchantedPlayerCastLimit
                    | StaticRestriction::FlashSacrificeAtCleanup
            ) && query_is_battlefield_only(query, acc, ctx)
            {
                let bf_static = StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: PermanentSelector::default(),
                    parts: StaticParts(vec![StaticPart::GrantRestriction(Box::new(rule))]),
                };
                Ok(ApplyContinuousSpec::static_rule(
                    Some(resolved_parts_query(query.clone(), acc)),
                    bf_static,
                    dur.clone(),
                ))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:grant-ability-static-unsupported",
                ))
            }
        }
        StaticContinuousAbility::CharacteristicDefining {
            parts: DefiningParts(def_parts),
            ..
        } if query_is_battlefield_only(query, acc, ctx) => {
            let [DefiningPart::PowerToughness { power, toughness }] = def_parts.as_slice() else {
                return Err(LoweringError::Unsupported(
                    "v2:grant-ability-static-unsupported",
                ));
            };
            let pt_part = match (power, toughness) {
                (Some(p), Some(t)) => StaticPart::SetPT(NumericPair {
                    power: (**p).clone(),
                    toughness: (**t).clone(),
                }),
                (Some(p), None) => StaticPart::SetPower((**p).clone()),
                (None, Some(t)) => StaticPart::SetToughness((**t).clone()),
                (None, None) => {
                    return Err(LoweringError::Unsupported(
                        "v2:grant-ability-static-unsupported",
                    ));
                }
            };
            if matches!(query, ObjectQuery::Source) && !ctx.is_spell_body {
                let bf_static = StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: PermanentSelector {
                        controller: ControllerSelector::SourceItself,
                        ..PermanentSelector::default()
                    },
                    parts: StaticParts(vec![pt_part]),
                };
                Ok(ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(bf_static),
                    source_effective_dur,
                ))
            } else {
                let bf_static = StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: PermanentSelector::default(),
                    parts: StaticParts(vec![pt_part]),
                };
                Ok(ApplyContinuousSpec::static_rule(
                    Some(resolved_parts_query(query.clone(), acc)),
                    bf_static,
                    dur,
                ))
            }
        }
        other if matches!(query, ObjectQuery::Source) && !ctx.is_spell_body => {
            if matches!(&other, StaticContinuousAbility::Battlefield { .. })
                && super::static_ability::is_grantable_static_ability(&other)
            {
                let bf_static = StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: PermanentSelector::default(),
                    parts: StaticParts(vec![StaticPart::GrantStatic(Box::new(other))]),
                };
                Ok(ApplyContinuousSpec::static_rule(
                    Some(resolved_parts_query(query.clone(), acc)),
                    bf_static,
                    dur,
                ))
            } else if temporary_static_allowed_with_source(&other) {
                Ok(ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(other),
                    source_effective_dur,
                ))
            } else if super::static_ability::is_grantable_static_ability(&other) {
                let bf_static = StaticContinuousAbility::Battlefield {
                    id: ctx.alloc_static_id(),
                    selector: PermanentSelector::default(),
                    parts: StaticParts(vec![StaticPart::GrantStatic(Box::new(other))]),
                };
                Ok(ApplyContinuousSpec::static_rule(
                    Some(resolved_parts_query(query.clone(), acc)),
                    bf_static,
                    dur,
                ))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:grant-ability-static-unsupported",
                ))
            }
        }
        other
            if super::static_ability::is_grantable_static_ability(&other)
                && query_is_battlefield_only(query, acc, ctx) =>
        {
            let bf_static = StaticContinuousAbility::Battlefield {
                id: ctx.alloc_static_id(),
                selector: PermanentSelector::default(),
                parts: StaticParts(vec![StaticPart::GrantStatic(Box::new(other))]),
            };
            Ok(ApplyContinuousSpec::static_rule(
                Some(resolved_parts_query(query.clone(), acc)),
                bf_static,
                dur,
            ))
        }
        StaticContinuousAbility::CastPermission {
            permission: spellwake_engine::characteristics::CastPermissionRule::ZoneCastExt(perm),
            ..
        } if let ObjectQuery::ZoneScan {
            zone: QueryZone::Graveyard(player_sel),
            filter: gy_filter,
            slice: QuerySlice::All,
        } = query
            && matches!(
                player_sel.as_ref(),
                PlayerSelector::Resolving(ResolvingPlayer::Controller)
            )
            && perm.zones == [spellwake_engine::characteristics::CastPermissionZone::Graveyard] =>
        {
            let mut merged = perm.clone();
            *merged.filter = **gy_filter;
            Ok(ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::temporary_static(StaticContinuousAbility::CastPermission {
                    id: ctx.alloc_static_id(),
                    permission: spellwake_engine::characteristics::CastPermissionRule::ZoneCastExt(
                        merged,
                    ),
                }),
                dur,
            ))
        }
        _ => Err(LoweringError::Unsupported(
            "v2:grant-ability-static-unsupported",
        )),
    }
}

#[allow(dead_code)]
fn is_recipient_self_selector(sel: &PermanentSelector) -> bool {
    if sel.controller != ControllerSelector::SourceItself {
        return false;
    }
    let mut normalized = sel.clone();
    normalized.controller = ControllerSelector::Any;
    selector_is_source_independent(&normalized)
}

fn extract_self_zone_cast_permission(
    face: &v2::CompiledFaceV2,
) -> Option<(
    v2::PlayerRef,
    bool,
    bool,
    v2::ZoneKind,
    Option<&v2::ConditionExpr>,
)> {
    if !face.is_ok()
        || !face.keywords.is_empty()
        || !face.abilities.is_empty()
        || !face.spell_effects.is_empty()
        || !face.replacements.is_empty()
    {
        return None;
    }
    let (player, zone_ref, mode, condition) = match face.statics.as_slice() {
        [
            v2::StaticAbility::ZoneCastPermission {
                player,
                filter: None,
                subject: None | Some(v2::SubjectRef::SelfObject),
                zone: Some(zone_ref),
                mode,
                condition,
            },
        ] => (*player, *zone_ref, mode, condition.as_ref()),
        [
            v2::StaticAbility::ZoneCastPermissionExt {
                player,
                filter: None,
                zones,
                mode,
                spend_as_any_color: false,
                mana_source_filter: None,
                on_cast_rider: None,
                condition,
            },
        ] => {
            let [(zr, false)] = zones.as_slice() else {
                return None;
            };
            (*player, *zr, mode, condition.as_ref())
        }
        _ => return None,
    };
    if !matches!(
        zone_ref.zone,
        v2::ZoneKind::Graveyard | v2::ZoneKind::Exile | v2::ZoneKind::Hand
    ) {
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
    Some((player, cast_only, free, zone_ref.zone, condition))
}

fn subject_matches_cast_zone(subject: &v2::SubjectRef, zone: v2::ZoneKind) -> bool {
    match subject {
        v2::SubjectRef::All(f)
        | v2::SubjectRef::Each(f)
        | v2::SubjectRef::Group(f)
        | v2::SubjectRef::TargetObject { filter: f, .. }
        | v2::SubjectRef::Counted { filter: f, .. } => {
            f.zones.len() == 1 && f.zones[0].zone == zone
        }
        _ => false,
    }
}

fn is_controlled_planeswalker_filter(f: &v2::ObjectFilter) -> bool {
    let pw_mask = spellwake_oracle_compiler::ast::CardTypeMask::PLANESWALKER;
    let ctrl = Some(spellwake_oracle_compiler::ast::ControllerRelation::You);
    *f == v2::ObjectFilter {
        any_types: pw_mask,
        controller: ctrl,
        ..v2::ObjectFilter::default()
    } || *f
        == v2::ObjectFilter {
            all_types: pw_mask,
            controller: ctrl,
            ..v2::ObjectFilter::default()
        }
}

fn is_prevent_all_but_one_emblem_face(face: &v2::CompiledFaceV2) -> bool {
    if !face.is_ok()
        || !face.keywords.is_empty()
        || !face.abilities.is_empty()
        || !face.spell_effects.is_empty()
        || !face.statics.is_empty()
    {
        return false;
    }
    let [
        v2::Replacement::DamageRule(v2::DamageReplacement::PreventAllBut {
            source,
            target: Some(v2::SubjectRef::Compound(targets)),
            remaining: 1,
        }),
    ] = face.replacements.as_slice()
    else {
        return false;
    };
    let source_ok = source
        .as_ref()
        .is_none_or(|f| *f == v2::ObjectFilter::default());
    if !source_ok || targets.len() != 2 {
        return false;
    }
    let has_you = targets
        .iter()
        .any(|t| matches!(t, v2::SubjectRef::Player(v2::PlayerRef::You)));
    let has_pw = targets.iter().any(|t| {
        matches!(
            t,
            v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)
                if is_controlled_planeswalker_filter(f)
        )
    });
    has_you && has_pw
}

/// Returns `true` iff `output` is a command-zone-safe emblem mana ability (CR 114.4 / CR 605.3a)
/// supported by `EffectWindow::activate_emblem_mana_ability`.
fn emblem_mana_output_is_supported(output: &spellwake_engine::mana::ManaOutput) -> bool {
    use spellwake_engine::mana::{ManaOutput, ManaOutputModifier, ManaOutputRestriction};
    let mut skip_source_tap = false;
    let mut cursor = output;
    while let ManaOutput::Modified { output, modifier } = cursor {
        match modifier {
            ManaOutputModifier::SkipSourceTap => {
                skip_source_tap = true;
                cursor = output;
            }
            ManaOutputModifier::PayLife(amount) => {
                if !amount.is_positive() {
                    return false;
                }
                cursor = output;
            }
            ManaOutputModifier::PayMana(cost) => {
                if cost.generic < 0.into()
                    || !cost
                        .required
                        .values()
                        .all(spellwake_contracts::RulesInteger::is_positive)
                {
                    return false;
                }
                cursor = output;
            }
            ManaOutputModifier::Restrict(ManaOutputRestriction::Fixed(_)) => {
                cursor = output;
            }
            _ => return false,
        }
    }
    if !skip_source_tap {
        return false;
    }
    match cursor {
        ManaOutput::Fixed(produced) => {
            !produced.is_empty()
                && produced
                    .values()
                    .all(spellwake_contracts::RulesInteger::is_positive)
        }
        ManaOutput::ChooseColor { amount, colors } => amount.is_positive() && !colors.is_empty(),
        _ => false,
    }
}

fn emblem_static_condition_is_safe(cond: &spellwake_engine::toolbox::ConditionExpr) -> bool {
    !cond.uses_source()
}

fn lower_granted_static_into_parts(
    st: StaticContinuousAbility,
    parts: &mut Vec<ResolvedPartSpec>,
    ability_change: &mut Option<AbilityChange>,
    used_buckets: &mut BTreeSet<u8>,
) -> LowerResult<()> {
    match st {
        StaticContinuousAbility::UntapRule {
            rule: StaticUntapRule::SourceSkipsUntap,
            ..
        } => {
            let change = ability_change.get_or_insert_with(AbilityChange::default);
            change.doesnt_untap = true;
            Ok(())
        }
        StaticContinuousAbility::Battlefield {
            selector: inner_sel,
            parts: StaticParts(inner_parts),
            ..
        } if is_plain_source_self_selector(&inner_sel) => {
            for inner_part in inner_parts {
                match inner_part {
                    StaticPart::BlockingRestriction(br)
                        if !is_source_relative_blocking_restriction(&br) =>
                    {
                        parts.push(ResolvedPartSpec::BlockingRestriction(br));
                    }
                    StaticPart::GrantTrigger(trig) => {
                        parts.push(ResolvedPartSpec::GrantTrigger(trig));
                    }
                    StaticPart::GrantActivated(mut act) => {
                        act.id = ActivatedAbilityId(0);
                        parts.push(ResolvedPartSpec::GrantActivated(act));
                    }
                    StaticPart::GrantActivatedRestricted {
                        mut ability,
                        restriction,
                        extra_costs,
                        hybrid_symbols,
                        cost_reduction,
                    } => {
                        ability.id = ActivatedAbilityId(0);
                        parts.push(ResolvedPartSpec::GrantActivatedRestricted {
                            ability,
                            restriction,
                            extra_costs,
                            hybrid_symbols,
                            cost_reduction,
                        });
                    }
                    StaticPart::GrantLoyalty {
                        mut ability,
                        loyalty,
                        variable_loyalty,
                    } => {
                        ability.id = ActivatedAbilityId(0);
                        parts.push(ResolvedPartSpec::GrantLoyalty {
                            ability,
                            loyalty,
                            variable_loyalty,
                        });
                    }
                    StaticPart::GrantAnyColorMana => {
                        parts.push(ResolvedPartSpec::GrantAnyColorMana);
                    }
                    StaticPart::GrantFixedColorMana(mt) => {
                        parts.push(ResolvedPartSpec::GrantFixedColorMana(mt));
                    }
                    StaticPart::GrantMana(out) => {
                        parts.push(ResolvedPartSpec::GrantMana(out));
                    }
                    StaticPart::CombatDeclarationTax(tax) => {
                        parts.push(ResolvedPartSpec::CombatDeclarationTax(tax));
                    }
                    StaticPart::Abilities(change) => {
                        if !merge_granted_ability_change(ability_change, change) {
                            return Err(LoweringError::Unsupported(
                                "v2:grant-ability-static-unsupported",
                            ));
                        }
                    }
                    StaticPart::SetPT(NumericPair {
                        power: NumericExpression::Literal(p),
                        toughness: NumericExpression::Literal(t),
                    }) => {
                        if !used_buckets.insert(4u8) {
                            return Err(LoweringError::Unsupported(
                                "v2:grant-ability-static-unsupported",
                            ));
                        }
                        parts.push(ResolvedPartSpec::SetPT(PowerToughness {
                            power: p,
                            toughness: t,
                        }));
                    }
                    StaticPart::ModifyPT(NumericPair {
                        power: NumericExpression::Literal(p),
                        toughness: NumericExpression::Literal(t),
                    }) => {
                        if !used_buckets.insert(5u8) {
                            return Err(LoweringError::Unsupported(
                                "v2:grant-ability-static-unsupported",
                            ));
                        }
                        parts.push(ResolvedPartSpec::ModifyPT(PowerToughness {
                            power: p,
                            toughness: t,
                        }));
                    }
                    StaticPart::SwitchPT => {
                        if !used_buckets.insert(6u8) {
                            return Err(LoweringError::Unsupported(
                                "v2:grant-ability-static-unsupported",
                            ));
                        }
                        parts.push(ResolvedPartSpec::SwitchPT);
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:grant-ability-static-unsupported",
                        ));
                    }
                }
            }
            Ok(())
        }
        other if super::static_ability::is_grantable_static_ability(&other) => {
            parts.push(ResolvedPartSpec::GrantStatic(Box::new(other)));
            Ok(())
        }
        _ => Err(LoweringError::Unsupported(
            "v2:grant-ability-static-unsupported",
        )),
    }
}

pub(crate) fn lower_mutation_subject_query_pub(
    subject: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ObjectQuery> {
    lower_mutation_subject_query(subject, acc, ctx)
}

fn lower_mutation_subject_query(
    subject: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ObjectQuery> {
    effect::register_subject_filter_player_targets(subject, acc, ctx)?;
    if matches!(subject, v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)) {
        return atoms::lower_anaphora_to_query(v2::AnaphoraRef::Them, acc, ctx);
    }
    atoms::lower_subject_to_query(subject, acc, ctx)
}

fn lower_mutation_source_and_selection(
    subject: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(ObjectQuery, ZoneSelection)> {
    if let v2::SubjectRef::OneOfThem(val_expr) = subject {
        let source = if let Some(slot) = ctx.resolve_one_of_them_binding() {
            ObjectQuery::Bound(slot)
        } else if let Some(slot) = ctx.last_moved_binding {
            ObjectQuery::Bound(slot)
        } else if acc.target_set && atoms::target_is_object_like(&acc.target) {
            ObjectQuery::Targets
        } else if ctx.in_trigger && ctx.trigger_has_object_subject {
            ObjectQuery::TriggerSubject
        } else if ctx.link_exiles_to_source {
            ObjectQuery::LinkedExile { group: None }
        } else if ctx.bindings.has_created_tokens
            || acc
                .instructions
                .iter()
                .any(|ins| matches!(ins, Instruction::CreateTokens { .. }))
        {
            ObjectQuery::CreatedTokens
        } else if let Some(ref cond_q) = ctx.condition_subject_query {
            cond_q.clone()
        } else {
            return Err(LoweringError::Unsupported("v2:subject:one-of-them"));
        };
        effect::register_value_expr_player_targets(val_expr, acc, ctx)?;
        let amt = value::lower_value_expr(val_expr, ctx)?;
        let selection = ZoneSelection::Prompt {
            chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
            min: Box::new(amt.clone()),
            max: Box::new(amt),
            constraint: None,
            category: ChoiceCategory::Generic,
            hidden: false,
        };
        return Ok((source, selection));
    }
    if let v2::SubjectRef::Counted { filter: f, count } = subject {
        let (f1, chosen_player) = strip_of_chosen_player_local(f);
        let (mut f_clean, is_random) = strip_at_random_local(&f1);
        let had_among_prior = f_clean
            .predicates
            .iter()
            .any(|p| matches!(p, v2::FilterPredicate::AmongPriorCards));
        if had_among_prior {
            f_clean
                .predicates
                .retain(|p| !matches!(p, v2::FilterPredicate::AmongPriorCards));
        }
        let min_total_power = if !is_random {
            effect::extract_min_total_power_bound(&mut f_clean.stat_bounds)
                .map(|(op, val)| -> LowerResult<EngineValueExpr> {
                    effect::register_value_expr_player_targets(&val, acc, ctx)?;
                    let lowered = value::lower_value_expr(&val, ctx)?;
                    Ok(if op == ast::CompareOp::Gt {
                        EngineValueExpr::Add(
                            Box::new(lowered),
                            Box::new(EngineValueExpr::literal(1)),
                        )
                    } else {
                        lowered
                    })
                })
                .transpose()?
        } else {
            None
        };
        effect::register_filter_player_targets(&f_clean, acc, ctx)?;
        let ef = atoms::lower_object_filter_resolving_attached_target(&f_clean, acc, ctx)?;
        let source = if had_among_prior && f_clean.zones.is_empty() {
            if let Some(binding) = ctx.in_loop_object.or(ctx.last_moved_binding) {
                if ef == EngineObjectFilter::any() {
                    ObjectQuery::Bound(binding)
                } else {
                    ObjectQuery::BoundFiltered {
                        binding,
                        filter: Box::new(ef),
                    }
                }
            } else if let Some(prior_q) = effect::resolve_prior_objects_fallback(acc, ctx) {
                if ef == EngineObjectFilter::any() {
                    prior_q
                } else {
                    ObjectQuery::Filtered {
                        source: Box::new(prior_q),
                        filter: Box::new(ef),
                    }
                }
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:among-prior-cards",
                ));
            }
        } else if f_clean.zones.is_empty() {
            if f_clean.flags.contains(v2::FilterFlags::EXILED_WITH_SELF) {
                let mut f_no_ex = f_clean.clone();
                f_no_ex.flags.0 &= !v2::FilterFlags::EXILED_WITH_SELF.0;
                let ef_no_ex =
                    atoms::lower_object_filter_resolving_attached_target(&f_no_ex, acc, ctx)?;
                if ef_no_ex == EngineObjectFilter::any() {
                    ObjectQuery::LinkedExile {
                        group: Some(spellwake_engine::program::LinkedExileGroup::Primary),
                    }
                } else {
                    ObjectQuery::Filtered {
                        source: Box::new(ObjectQuery::LinkedExile {
                            group: Some(spellwake_engine::program::LinkedExileGroup::Primary),
                        }),
                        filter: Box::new(ef_no_ex),
                    }
                }
            } else if f_clean.any_spell {
                ObjectQuery::zone(QueryZone::Stack, ef)
            } else if f_clean.flags.contains(v2::FilterFlags::SUSPENDED) {
                ObjectQuery::zone(QueryZone::Exile, ef)
            } else if f_clean.any_card && f_clean.flags.contains(v2::FilterFlags::ENCHANTED) {
                ObjectQuery::AttachedHost
            } else if f_clean.any_card
                && f_clean.all_types.is_empty()
                && f_clean.any_types.is_empty()
            {
                if let Some(binding) = ctx.in_loop_object.or(ctx.last_moved_binding) {
                    ObjectQuery::BoundFiltered {
                        binding,
                        filter: Box::new(ef),
                    }
                } else if ctx.link_exiles_to_source {
                    ObjectQuery::Filtered {
                        source: Box::new(ObjectQuery::LinkedExile { group: None }),
                        filter: Box::new(ef),
                    }
                } else if let Some(binding) = ctx.last_unchosen_binding {
                    ObjectQuery::BoundFiltered {
                        binding,
                        filter: Box::new(ef),
                    }
                } else {
                    return Err(LoweringError::Unsupported("v2:subject:zoneless-card-group"));
                }
            } else {
                ObjectQuery::zone(QueryZone::Battlefield, ef)
            }
        } else if f_clean.zones.len() == 1 {
            ObjectQuery::zone(atoms::lower_zone_ref(f_clean.zones[0], acc, ctx)?, ef)
        } else {
            let mut parts = Vec::with_capacity(f_clean.zones.len());
            for z in &f_clean.zones {
                parts.push(ObjectQuery::zone(atoms::lower_zone_ref(*z, acc, ctx)?, ef));
            }
            ObjectQuery::Union(parts)
        };
        let chooser = match chosen_player {
            None => ctx
                .bindings
                .optional_actor_selector
                .clone()
                .unwrap_or(PlayerSelector::Resolving(ResolvingPlayer::Controller)),
            Some(cp) => lower_player_ref_or_choose_opponent(cp, acc, ctx)?,
        };
        if let Some(min_tp) = min_total_power {
            let (min_e, max_e) = if count.any_number {
                (
                    EngineValueExpr::literal(0),
                    EngineValueExpr::literal(i64::from(u16::MAX)),
                )
            } else {
                effect::register_value_expr_player_targets(&count.count, acc, ctx)?;
                let max_v = value::lower_value_expr(&count.count, ctx)?;
                let min_v = if count.up_to {
                    EngineValueExpr::literal(0)
                } else {
                    max_v.clone()
                };
                (min_v, max_v)
            };
            let picked = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser,
                domain: PromptDomain::Objects {
                    query: source,
                    min: Box::new(min_e),
                    max: Box::new(max_e),
                    constraint: selection_constraint_local(&f_clean),
                    max_total_power: None,
                    min_total_power: Some(Box::new(min_tp)),
                    hidden: false,
                    append_bindings: false,
                },
                category: ChoiceCategory::Generic,
                bind_to: picked,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            return Ok((ObjectQuery::Bound(picked), ZoneSelection::All));
        }
        let selection = lower_count_selection(
            count,
            chooser,
            is_random,
            selection_constraint_local(&f_clean),
            acc,
            ctx,
        )?;
        return Ok((source, selection));
    }
    Ok((
        lower_mutation_subject_query(subject, acc, ctx)?,
        ZoneSelection::All,
    ))
}

fn lower_count_selection(
    count: &v2::CountSpec,
    chooser: PlayerSelector,
    is_random: bool,
    constraint: Option<SelectionConstraint>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ZoneSelection> {
    if !count.any_number {
        effect::register_value_expr_player_targets(&count.count, acc, ctx)?;
    }
    if is_random {
        if count.up_to || count.any_number {
            return Err(LoweringError::Unsupported("v2:mutation-random-up-to"));
        }
        let amt = value::lower_value_expr(&count.count, ctx)?;
        return Ok(ZoneSelection::Random {
            count: Box::new(amt),
            chooser,
        });
    }
    let (min, max) = if count.any_number {
        (
            EngineValueExpr::literal(0),
            EngineValueExpr::literal(i64::from(u16::MAX)),
        )
    } else {
        let max_e = value::lower_value_expr(&count.count, ctx)?;
        let min_e = if count.up_to {
            EngineValueExpr::literal(0)
        } else {
            max_e.clone()
        };
        (min_e, max_e)
    };
    Ok(ZoneSelection::Prompt {
        chooser,
        min: Box::new(min),
        max: Box::new(max),
        constraint,
        category: ChoiceCategory::Generic,
        hidden: false,
    })
}

fn try_emit_two_target_pair(
    first: &v2::SubjectRef,
    second: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if !matches!(first, v2::SubjectRef::TargetObject { .. })
        || !matches!(second, v2::SubjectRef::TargetObject { .. })
    {
        return Ok(false);
    }
    let (bt1, tc1) = atoms::lower_subject_to_target(first, ctx)?;
    let (bt2, tc2) = atoms::lower_subject_to_target(second, ctx)?;
    if !matches!(
        bt1,
        BodyTarget::Object {
            zone: TargetZone::Battlefield,
            ..
        }
    ) || !matches!(
        bt2,
        BodyTarget::Object {
            zone: TargetZone::Battlefield,
            ..
        }
    ) || bt1 == bt2
        || !matches!(tc1, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
        || !matches!(tc2, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
    {
        return Ok(false);
    }
    let mut c1 = BodyAcc::new();
    c1.register_target(bt1, tc1)?;
    c1.push(Instruction::MutateObject(Box::new(
        MutateObjectSpec::remember_permanent_target(),
    )));
    let mut c2 = BodyAcc::new();
    c2.register_target(bt2, tc2)?;
    c2.push(Instruction::MutateObject(Box::new(
        MutateObjectSpec::remember_permanent_target(),
    )));
    let b1 = c1.into_body()?;
    let b2 = c2.into_body()?;
    acc.push(Instruction::FixedTargetClause(Box::new(b1)));
    acc.push(Instruction::FixedTargetClause(Box::new(b2)));
    Ok(true)
}

fn collect_of_chosen_player_local(
    f: &v2::ObjectFilter,
    found: &mut Option<v2::PlayerRef>,
    conflict: &mut bool,
) {
    for pred in &f.predicates {
        match pred {
            v2::FilterPredicate::OfChosenPlayer(p) | v2::FilterPredicate::OfPlayerChoice(p) => {
                if let Some(prev) = *found {
                    if prev != *p {
                        *conflict = true;
                        return;
                    }
                } else {
                    *found = Some(*p);
                }
            }
            v2::FilterPredicate::AnyOf(subs) => {
                for sub in subs {
                    collect_of_chosen_player_local(sub, found, conflict);
                    if *conflict {
                        return;
                    }
                }
            }
            _ => {}
        }
    }
}

fn remove_of_chosen_player_local(f: &mut v2::ObjectFilter) {
    f.predicates.retain(|p| {
        !matches!(
            p,
            v2::FilterPredicate::OfChosenPlayer(_) | v2::FilterPredicate::OfPlayerChoice(_)
        )
    });
    for pred in &mut f.predicates {
        if let v2::FilterPredicate::AnyOf(subs) = pred {
            for sub in subs {
                remove_of_chosen_player_local(sub);
            }
        }
    }
}

fn strip_of_chosen_player_local(f: &v2::ObjectFilter) -> (v2::ObjectFilter, Option<v2::PlayerRef>) {
    let mut found: Option<v2::PlayerRef> = None;
    let mut conflict = false;
    collect_of_chosen_player_local(f, &mut found, &mut conflict);
    if conflict {
        return (f.clone(), None);
    }
    let Some(player) = found else {
        return (f.clone(), None);
    };
    let mut cleaned = f.clone();
    remove_of_chosen_player_local(&mut cleaned);
    (cleaned, Some(player))
}

fn strip_at_random_local(f: &v2::ObjectFilter) -> (v2::ObjectFilter, bool) {
    if !f.flags.contains(v2::FilterFlags::AT_RANDOM) {
        return (f.clone(), false);
    }
    let mut cleaned = f.clone();
    cleaned.flags = v2::FilterFlags(cleaned.flags.0 & !v2::FilterFlags::AT_RANDOM.0);
    (cleaned, true)
}

fn selection_constraint_local(f: &v2::ObjectFilter) -> Option<SelectionConstraint> {
    if f.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
        Some(SelectionConstraint::DistinctNames)
    } else if f.flags.contains(v2::FilterFlags::DIFFERENT_POWERS) {
        Some(SelectionConstraint::DistinctPowers)
    } else {
        None
    }
}

fn require_instant_duration(duration: &v2::Duration, code: &'static str) -> LowerResult<()> {
    match duration {
        v2::Duration::Instant | v2::Duration::Permanent => Ok(()),
        _ => Err(LoweringError::Unsupported(code)),
    }
}

fn duration_default_eot(
    duration: &v2::Duration,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ResolvedDuration> {
    match duration {
        v2::Duration::Instant => Ok(ResolvedDuration::UntilEndOfTurn),
        other => atoms::lower_duration_with_ctx(other, ctx),
    }
}

fn is_pure_color_filter(f: &v2::ObjectFilter) -> bool {
    !f.any_colors.is_empty()
        && f.all_types.is_empty()
        && f.any_types.is_empty()
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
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
        && !f.any_permanent
        && !f.any_card
        && !f.is_ability
}

fn all_five_mana_colors_set() -> BTreeSet<spellwake_engine::mana::ManaType> {
    use spellwake_engine::mana::ManaType;
    BTreeSet::from([
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
    ])
}

fn try_apply_mana_restriction_to_yield(
    yield_kind: &mut EffectManaYield,
    restriction: ManaRestriction,
) -> bool {
    let current = std::mem::replace(yield_kind, EffectManaYield::Fixed(BTreeMap::new()));
    match current {
        EffectManaYield::Fixed(bundle) => {
            *yield_kind = EffectManaYield::RestrictedFixed {
                bundle,
                restriction,
            };
            true
        }
        EffectManaYield::Choice { colors, amount } => {
            *yield_kind = EffectManaYield::RestrictedChoice {
                colors,
                amount,
                restriction,
            };
            true
        }
        EffectManaYield::Counted { kind, amount } => {
            *yield_kind = EffectManaYield::RestrictedCounted {
                kind,
                amount,
                restriction,
            };
            true
        }
        EffectManaYield::LastNotedMana {
            include_amount,
            restriction: None,
        } => {
            *yield_kind = EffectManaYield::LastNotedMana {
                include_amount,
                restriction: Some(restriction),
            };
            true
        }
        EffectManaYield::AnyCombination {
            colors,
            amount,
            restriction: None,
        } => {
            *yield_kind = EffectManaYield::AnyCombination {
                colors,
                amount,
                restriction: Some(restriction),
            };
            true
        }
        EffectManaYield::DistinctColorsEach {
            count_per_color,
            num_colors,
            restriction: None,
        } => {
            *yield_kind = EffectManaYield::DistinctColorsEach {
                count_per_color,
                num_colors,
                restriction: Some(restriction),
            };
            true
        }
        EffectManaYield::AnyCombinationOfLastMovedColors {
            amount,
            restriction: None,
        } => {
            *yield_kind = EffectManaYield::AnyCombinationOfLastMovedColors {
                amount,
                restriction: Some(restriction),
            };
            true
        }
        EffectManaYield::SourceChosenColor {
            amount,
            restriction: None,
        } => {
            *yield_kind = EffectManaYield::SourceChosenColor {
                amount,
                restriction: Some(restriction),
            };
            true
        }
        EffectManaYield::RetainedUntilCleanup(mut inner) => {
            let applied = try_apply_mana_restriction_to_yield(&mut inner, restriction);
            *yield_kind = EffectManaYield::RetainedUntilCleanup(inner);
            applied
        }
        other => {
            *yield_kind = other;
            false
        }
    }
}

fn extract_any_combination_mana_count(
    spec: &v2::ManaSpec,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<EngineValueExpr>> {
    match spec {
        v2::ManaSpec::AnyColor {
            amount,
            single_color: false,
        } => Ok(Some(value::lower_value_expr(amount, ctx)?)),
        v2::ManaSpec::Scaled { base, scale } => {
            if let v2::ManaSpec::AnyColor {
                amount,
                single_color: false,
            } = base.as_ref()
            {
                let base_factor = value::lower_value_const(amount).filter(|&k| k > 0).ok_or(
                    LoweringError::Unsupported("v2:mana-spec:scaled-nonconst-base"),
                )?;
                let lowered_scale = value::lower_value_expr(scale, ctx)?;
                let total = if base_factor == 1 {
                    lowered_scale
                } else {
                    EngineValueExpr::Scale {
                        expr: Box::new(lowered_scale),
                        factor: spellwake_contracts::RulesInteger::from(i64::from(base_factor)),
                    }
                };
                return Ok(Some(total));
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// Lower `Empower <planeswalker> <amount>` compositionally without dedicated engine instructions.
///
/// Per MTG rules for Empower Jace N:
/// "Put N loyalty counters on a Jace token you control. If you don't control one, first create
/// a blue Jace planeswalker token with '[-1]: Surveil 1' and '[-3]: Draw a card.'"
fn lower_empower(
    player: v2::PlayerRef,
    planeswalker: &str,
    amount: &v2::ValueExpr,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    require_instant_duration(duration, "v2:empower-unexpected-duration")?;
    if !planeswalker.eq_ignore_ascii_case("jace") {
        return Err(LoweringError::Unsupported(
            "v2:empower-unknown-planeswalker",
        ));
    }

    effect::register_value_expr_player_targets(amount, acc, ctx)?;
    let rp = atoms::lower_resolving_player(player, acc, ctx)?;
    let amt = value::lower_value_expr(amount, ctx)?;
    let ps = PlayerSelector::Resolving(rp);
    let recipients = if rp == ResolvingPlayer::Controller {
        TokenRecipients::Controller
    } else {
        TokenRecipients::Player(rp)
    };
    let definition = build_empower_jace_token_def(ctx.vocab)?;

    let jace_filter = EngineObjectFilter::planeswalker()
        .token()
        .with_planeswalker_subtype(PlaneswalkerSubtype::Jace);
    let jace_query = ObjectQuery::zone(
        QueryZone::BattlefieldControlledBy(Box::new(ps.clone())),
        jace_filter,
    );
    let has_no_jace = EngineConditionExpr::Not(Box::new(EngineConditionExpr::NonEmpty(Box::new(
        jace_query.clone(),
    ))));

    let branch_idx = acc.instructions.len();
    acc.push(Instruction::BranchCondition {
        condition: Box::new(has_no_jace),
        destination: 0,
    });
    acc.push(Instruction::CreateTokens {
        creations: vec![TokenCreation {
            enters_tapped: false,
            definition,
            amount: EngineValueExpr::literal(1),
            base_size: None,
            recipients,
            attacking_defender: None,
        }],
    });
    let after_create = acc.instructions.len();
    if let Some(Instruction::BranchCondition { destination, .. }) =
        acc.instructions.get_mut(branch_idx)
    {
        *destination = after_create;
    }

    acc.push(Instruction::MutateObject(Box::new(
        MutateObjectSpec::with_selection(
            jace_query,
            ZoneSelection::Prompt {
                chooser: ps,
                min: Box::new(EngineValueExpr::literal(1)),
                max: Box::new(EngineValueExpr::literal(1)),
                constraint: None,
                category: ChoiceCategory::Generic,
                hidden: false,
            },
            EngineObjectMutation::Counters(CounterOp::Add {
                kind: EngineCounterKind::Loyalty,
                amount: amt,
            }),
        ),
    )));
    Ok(())
}

fn build_empower_jace_token_def(vocab: &CreatureTypeVocabulary) -> LowerResult<TokenDefinition> {
    let mut tok_prog = Program::new(
        BTreeSet::from([CardType::Planeswalker]),
        BTreeSet::new(),
        BTreeSet::new(),
        ProgramKind::Permanent(PermanentDefinition {
            as_enters_body: None,
            entry_tap_unless_pay_life: None,
            x_mana_allowed_types: std::collections::BTreeSet::new(),
            x_mana_max_one_per_color: false,
            entry_tap: None,
            attachment: None,
            printed_pt: None,
            casting_cost: None,
        }),
    );
    tok_prog.planeswalker_subtypes = BTreeSet::from([PlaneswalkerSubtype::Jace]);
    tok_prog.printed_loyalty = Some(RulesInteger::from(0));
    tok_prog.effect_defined_colors = Some(BTreeSet::from([Color::Blue]));

    // [-1]: Surveil 1.
    let surveil_id = ActivatedAbilityId(1);
    tok_prog
        .activation_tables
        .loyalty_costs
        .insert(surveil_id, -1);
    tok_prog.activated.push(ActivatedAbility {
        id: surveil_id,
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EnginePlayerMutation::LibraryTop(LibraryTopAction::Surveil(
                    EngineValueExpr::literal(1),
                )),
            )))],
        ),
    });

    // [-3]: Draw a card.
    let draw_id = ActivatedAbilityId(2);
    tok_prog.activation_tables.loyalty_costs.insert(draw_id, -3);
    tok_prog.activated.push(ActivatedAbility {
        id: draw_id,
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EngineValueExpr::literal(1),
            )))],
        ),
    });

    let name = EnglishCardName::new("Jace Token".to_string())
        .map_err(|_| LoweringError::Unsupported("v2:empower-token-name"))?;
    TokenDefinition::new(tok_prog, TokenName::Specified(name), vocab)
        .map_err(|_| LoweringError::Unsupported("v2:empower-token-def"))
}

fn is_mana_rider_spell_subject(subj: &v2::SubjectRef) -> bool {
    matches!(
        subj,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
                | v2::AnaphoraRef::ThatSpell
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThatCard
                | v2::AnaphoraRef::ThatObject
        )
    )
}

fn lower_positive_u8_const(expr: &v2::ValueExpr) -> Option<u8> {
    let val = value::lower_value_const(expr)?;
    u8::try_from(val).ok().filter(|&n| n > 0)
}

pub(crate) fn try_lower_mana_spend_rider(
    spell_filter: &v2::ObjectFilter,
    rider: &[v2::Effect],
    ctx: &mut LowerCtx<'_>,
) -> Option<ManaSpendRider> {
    if spell_filter.flags.contains(v2::FilterFlags::IS_COMMANDER)
        && let [
            v2::Effect::ApplyReplacement {
                replacement,
                duration: _,
            },
        ] = rider
        && matches!(
            replacement.as_ref(),
            v2::Replacement::EntersWithCounters {
                subject,
                kind: v2::CounterKind::PlusOnePlusOne,
                count: v2::ValueExpr::CommanderCastCount(_),
                ..
            } if subject.as_ref().is_none_or(is_mana_rider_spell_subject)
        )
    {
        return Some(ManaSpendRider {
            spell_clauses: Vec::new(),
            kind: ManaSpendRiderKind::CommanderEntryCounters,
        });
    }

    if spell_filter.flags.contains(v2::FilterFlags::IS_COMMANDER)
        && let [
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation:
                    v2::PlayerMutation::ScaledAction {
                        kind: v2::ScaledPlayerAction::Scry,
                        amount,
                    },
                ..
            },
        ] = rider
        && matches!(
            value::lower_value_expr(amount, ctx),
            Ok(EngineValueExpr::PlayerStat(
                spellwake_engine::program::PlayerStatExpr::CommanderCastCount(_)
            ))
        )
    {
        return Some(ManaSpendRider {
            spell_clauses: Vec::new(),
            kind: ManaSpendRiderKind::CommanderCastCountScry,
        });
    }

    if spell_filter.any_types == ast::CardTypeMask::CREATURE
        && spell_filter.all_types.is_empty()
        && spell_filter.forbidden_types.is_empty()
        && spell_filter.predicates.len() == 1
        && matches!(
            &spell_filter.predicates[0],
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::CreatureType,
                reference,
                negated: false,
            } if matches!(
                reference.as_ref(),
                v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)
                    if f.flags.contains(v2::FilterFlags::IS_COMMANDER)
            )
        )
        && let [
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation:
                    v2::PlayerMutation::ScaledAction {
                        kind: v2::ScaledPlayerAction::Scry,
                        amount,
                    },
                ..
            },
        ] = rider
        && lower_positive_u8_const(amount) == Some(1)
    {
        return Some(ManaSpendRider {
            spell_clauses: Vec::new(),
            kind: ManaSpendRiderKind::SharedCommanderTypeScry,
        });
    }

    let kind = try_lower_mana_spend_rider_kind(spell_filter, rider, ctx)?;
    let mut spell_clauses = lower_mana_rider_spell_clauses(spell_filter, ctx)?;
    spell_clauses.sort();
    spell_clauses.dedup();
    let candidate = ManaSpendRider {
        spell_clauses,
        kind,
    };
    candidate.to_spend_effect()?;
    Some(candidate)
}

fn try_lower_mana_spend_rider_kind(
    spell_filter: &v2::ObjectFilter,
    rider: &[v2::Effect],
    ctx: &LowerCtx<'_>,
) -> Option<ManaSpendRiderKind> {
    match rider {
        [
            v2::Effect::MutateObject {
                subject,
                mutation: v2::ObjectMutation::ApplyRule(v2::RuleRestrictionKind::CantBeCountered),
                ..
            },
        ] if is_mana_rider_spell_subject(subject) => Some(ManaSpendRiderKind::CantBeCountered),

        [
            v2::Effect::MutateObject {
                subject,
                mutation: v2::ObjectMutation::GrantKeywords(kws),
                duration,
            },
        ] if is_mana_rider_spell_subject(subject)
            && kws.len() == 1
            && matches!(
                duration,
                v2::Duration::Instant | v2::Duration::Permanent | v2::Duration::UntilEndOfTurn
            ) =>
        {
            if kws[0].kind == v2::KeywordKind::Riot && kws[0].param.is_none() {
                return Some(ManaSpendRiderKind::GrantRiot);
            }
            let lowered = atoms::lower_keyword_abilities(&kws[0], ctx).ok()?;
            let [keyword] = lowered.as_slice() else {
                return None;
            };
            Some(ManaSpendRiderKind::GrantKeyword {
                keyword: *keyword,
                until_end_of_turn: *duration == v2::Duration::UntilEndOfTurn,
            })
        }

        [
            v2::Effect::ApplyReplacement { replacement, .. },
            v2::Effect::MutateObject {
                subject,
                mutation: v2::ObjectMutation::GrantKeywords(kws),
                duration: v2::Duration::UntilYourNextTurn,
            },
        ] if is_mana_rider_spell_subject(subject)
            && kws.len() == 1
            && kws[0].kind == v2::KeywordKind::Hexproof
            && kws[0].param.is_none()
            && matches!(
                replacement.as_ref(),
                v2::Replacement::EntersWithCounters {
                    subject: rep_subj,
                    kind: v2::CounterKind::PlusOnePlusOne,
                    count,
                    ..
                } if rep_subj.as_ref().is_none_or(is_mana_rider_spell_subject)
                    && lower_positive_u8_const(count) == Some(1)
            ) =>
        {
            Some(ManaSpendRiderKind::EntryPlusOneAndHexproofUntilNextTurn)
        }

        [v2::Effect::ApplyReplacement { replacement, .. }] => {
            let v2::Replacement::EntersWithCounters {
                subject,
                kind: v2::CounterKind::PlusOnePlusOne,
                count,
                ..
            } = replacement.as_ref()
            else {
                return None;
            };
            if !subject.as_ref().is_none_or(is_mana_rider_spell_subject) {
                return None;
            }
            let amount = lower_positive_u8_const(count)?;
            Some(ManaSpendRiderKind::EntryPlusOneCounters { amount })
        }

        [
            v2::Effect::ZoneOp {
                actor: v2::PlayerRef::You,
                op: v2::ZoneOpKind::Draw,
                subject: v2::SubjectRef::Player(v2::PlayerRef::You),
                count,
                ..
            },
        ] => {
            let amount = match count {
                None => 1,
                Some(cs) if !cs.up_to && !cs.any_number => lower_positive_u8_const(&cs.count)?,
                Some(_) => return None,
            };
            Some(ManaSpendRiderKind::CastDraw { amount })
        }

        [
            v2::Effect::AdjustLife {
                player: v2::PlayerRef::You,
                amount,
                op: v2::LifeOp::Gain,
            },
        ] => {
            let amount = lower_positive_u8_const(amount)?;
            Some(ManaSpendRiderKind::CastGainLife { amount })
        }

        [
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation:
                    v2::PlayerMutation::ScaledAction {
                        kind: v2::ScaledPlayerAction::Scry,
                        amount,
                    },
                ..
            },
        ] => {
            let amount = lower_positive_u8_const(amount)?;
            Some(ManaSpendRiderKind::CastScry { amount })
        }

        [
            v2::Effect::CopyObject {
                actor: v2::PlayerRef::You,
                subject,
                count,
                exceptions,
                ..
            },
            rest @ ..,
        ] if is_mana_rider_spell_subject(subject)
            && lower_positive_u8_const(count) == Some(1)
            && exceptions.is_empty()
            && (rest.is_empty() || is_optional_copy_retarget(rest)) =>
        {
            Some(ManaSpendRiderKind::CastCopySpell)
        }

        [
            v2::Effect::CreateToken {
                controller: v2::PlayerRef::You,
                count,
                spec:
                    v2::TokenSpec::Creature {
                        power,
                        toughness,
                        colors,
                        un_colors,
                        card_types,
                        supertypes,
                        subtypes,
                        keywords,
                        abilities,
                        name,
                        chosen_color: false,
                        chosen_creature_type: false,
                        name_choices,
                    },
                modifiers:
                    v2::EntryModifiers {
                        tapped,
                        attacking: false,
                        face_down: false,
                        cloak: false,
                        airbend: false,
                        transformed: false,
                        combined_into_one: false,
                        as_shields: false,
                        with_counter: None,
                        attached_to: None,
                        blocking: None,
                        attacking_defender: None,
                    },
            },
        ] if abilities.is_empty()
            && un_colors.is_empty()
            && supertypes.is_empty()
            && name.is_none()
            && name_choices.is_empty()
            && (card_types.is_empty() || *card_types == ast::CardTypeMask::CREATURE)
            && !subtypes.is_empty() =>
        {
            let count_u8 = lower_positive_u8_const(count)?;
            let p = power
                .as_ref()
                .and_then(value::lower_value_const)
                .and_then(|v| i16::try_from(v).ok())?;
            let t = toughness
                .as_ref()
                .and_then(value::lower_value_const)
                .and_then(|v| i16::try_from(v).ok())?;
            let color_bits = spellwake_engine::mana::ManaSpendCreatureTokenSpec::encode_colors(
                atoms::lower_color_set(*colors),
            );
            let mut creature_types = Vec::with_capacity(subtypes.len());
            for sub in subtypes {
                let ct = ctx.lookup_creature_type(sub)?;
                if !creature_types.contains(&ct) {
                    creature_types.push(ct);
                }
            }
            if creature_types.is_empty() || creature_types.len() > 2 || keywords.len() > 1 {
                return None;
            }
            let keyword = match keywords.as_slice() {
                [] => None,
                [kw] if kw.param.is_none() => Some(atoms::lower_keyword_kind_plain(kw.kind).ok()?),
                _ => return None,
            };
            Some(ManaSpendRiderKind::CastCreateCreatureToken(Box::new(
                spellwake_engine::mana::ManaSpendCreatureTokenSpec {
                    count: count_u8,
                    power: p,
                    toughness: t,
                    color_bits,
                    creature_type: creature_types[0],
                    second_creature_type: creature_types.get(1).copied(),
                    keyword,
                    enters_tapped: *tapped,
                },
            )))
        }

        single if is_exile_spell_on_resolve(spell_filter, single).is_some() => {
            let optional = is_exile_spell_on_resolve(spell_filter, single)?;
            Some(ManaSpendRiderKind::ExileOnResolveLinked { optional })
        }

        _ => None,
    }
}

fn is_optional_copy_retarget(effects: &[v2::Effect]) -> bool {
    let inner = match effects {
        [
            v2::Effect::Optional {
                actor: v2::PlayerRef::You,
                body,
            },
        ] => body.as_slice(),
        other => other,
    };
    matches!(
        inner,
        [v2::Effect::MutatePlayer {
            player: v2::PlayerRef::You,
            mutation: v2::PlayerMutation::Retarget {
                subject,
                new_target: None,
            },
            ..
        }] if matches!(
            subject.as_ref(),
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::TheCopy | v2::AnaphoraRef::It | v2::AnaphoraRef::ThatSpell
            )
        )
    )
}

fn is_exile_spell_on_resolve(
    spell_filter: &v2::ObjectFilter,
    effects: &[v2::Effect],
) -> Option<bool> {
    let (optional, inner) = match effects {
        [
            v2::Effect::Optional {
                actor: v2::PlayerRef::You,
                body,
            },
        ] => {
            // Optional "exile that spell instead of putting it into its owner's graveyard as it
            // resolves" only applies to nonpermanent (instant/sorcery) spells.
            let instant_or_sorcery = ast::CardTypeMask::INSTANT.union(ast::CardTypeMask::SORCERY);
            let types = spell_filter.any_types.union(spell_filter.all_types);
            if types.is_empty() || (types.0 & !instant_or_sorcery.0) != 0 {
                return None;
            }
            (true, body.as_slice())
        }
        other => (false, other),
    };
    let matched = matches!(
        inner,
        [v2::Effect::ZoneOp {
            actor: v2::PlayerRef::You,
            op: v2::ZoneOpKind::ExileOnResolve
                | v2::ZoneOpKind::Exile {
                    face_down: false,
                    counters: None,
                },
            subject,
            ..
        }] if is_mana_rider_spell_subject(subject)
    );
    matched.then_some(optional)
}

fn lower_mana_rider_spell_clauses(
    flt: &v2::ObjectFilter,
    ctx: &LowerCtx<'_>,
) -> Option<Vec<SpellManaClause>> {
    if !flt.forbidden_supertypes.is_empty()
        || flt.forbidden_subtypes.len() > 1
        || !flt.forbidden_colors.is_empty()
        || !matches!(flt.controller, None | Some(ast::ControllerRelation::You))
        || flt.owner.is_some()
        || !flt.zones.is_empty()
        || flt.combat.is_some()
        || flt.tapped.is_some()
        || flt.token.is_some()
        || !flt.required_keywords.is_empty()
        || !flt.forbidden_keywords.is_empty()
        || !flt.flags.is_empty()
        || !flt.predicates.is_empty()
        || flt.any_permanent
        || flt.is_ability
    {
        return None;
    }

    let mut base = SpellManaClause::default();

    if !flt.required_supertypes.is_empty() {
        let supers = atoms::lower_supertype_set(flt.required_supertypes);
        if supers.len() != 1 {
            return None;
        }
        base.supertype = supers.into_iter().next();
    }

    if !flt.forbidden_types.is_empty() {
        let forb = atoms::lower_card_type_set(flt.forbidden_types);
        if forb.len() != 1 {
            return None;
        }
        base.exclude_card_type = forb.into_iter().next();
    }

    if let [forb_sub] = flt.forbidden_subtypes.as_slice() {
        let ct = ctx.lookup_creature_type(forb_sub)?;
        base.exclude_creature_type = Some(ct);
    }

    if !flt.any_colors.is_empty() && flt.color_arity.is_some() {
        return None;
    }
    if !flt.any_colors.is_empty() {
        let colors = atoms::lower_color_set(flt.any_colors);
        if colors.len() != 1 {
            return None;
        }
        base.color_rule = colors.into_iter().next().map(SpellColorRule::ExactColor);
    } else if let Some(arity) = flt.color_arity {
        base.color_rule = Some(match arity {
            ast::ColorArity::Colorless => SpellColorRule::Colorless,
            ast::ColorArity::Colored => SpellColorRule::Colored,
            ast::ColorArity::Multicolored => SpellColorRule::Multicolored,
            ast::ColorArity::Monocolored => return None,
        });
    }

    if flt.stat_bounds.len() > 1 {
        return None;
    }
    if let Some(sb) = flt.stat_bounds.first() {
        if sb.stat != ast::StatKind::ManaValue {
            return None;
        }
        let v2::ValueExpr::Const(n) = sb.value.as_ref() else {
            return None;
        };
        match sb.op {
            ast::CompareOp::Ge if *n >= 0 => {
                base.min_mana_value = Some(u8::try_from(*n).ok()?);
            }
            ast::CompareOp::Gt if *n >= 0 => {
                base.min_mana_value = Some(u8::try_from(n.checked_add(1)?).ok()?);
            }
            ast::CompareOp::Le if *n >= 0 => {
                base.max_mana_value = Some(u8::try_from(*n).ok()?);
            }
            ast::CompareOp::Lt if *n > 0 => {
                base.max_mana_value = Some(u8::try_from(*n - 1).ok()?);
            }
            ast::CompareOp::Eq if *n >= 0 => {
                let exact = u8::try_from(*n).ok()?;
                base.min_mana_value = Some(exact);
                base.max_mana_value = Some(exact);
            }
            _ => return None,
        }
    }

    let type_variants: Vec<Option<CardType>> = if !flt.all_types.is_empty() {
        if !flt.any_types.is_empty() {
            return None;
        }
        let all = atoms::lower_card_type_set(flt.all_types);
        if all.len() != 1 {
            return None;
        }
        vec![all.into_iter().next()]
    } else if !flt.any_types.is_empty() {
        atoms::lower_card_type_set(flt.any_types)
            .into_iter()
            .map(Some)
            .collect()
    } else {
        vec![None]
    };

    let mut clauses = Vec::new();
    for ct_opt in &type_variants {
        let mut with_type = base;
        with_type.card_type = *ct_opt;
        if flt.subtypes.is_empty() {
            clauses.push(with_type);
        } else if flt.subtypes.len() == 1 || flt.subtypes_match_any {
            for raw in &flt.subtypes {
                let mut c = with_type;
                if raw.eq_ignore_ascii_case("aura") {
                    c.is_aura = true;
                } else if let Some(ct) = ctx.lookup_creature_type(raw) {
                    c.creature_type = Some(ct);
                } else if let Some(at) = LowerCtx::lookup_artifact_subtype(raw) {
                    c.artifact_subtype = Some(at);
                } else if let Some(et) = LowerCtx::lookup_enchantment_subtype(raw) {
                    c.enchantment_subtype = Some(et);
                } else if let Some(st) = LowerCtx::lookup_spell_subtype(raw) {
                    c.spell_subtype = Some(st);
                } else {
                    c.planeswalker_subtype = Some(LowerCtx::lookup_planeswalker_subtype(raw)?);
                }
                clauses.push(c);
            }
        } else {
            return None;
        }
    }

    if clauses.len() > 4 {
        return None;
    }
    if clauses.len() == 1 && clauses[0] == SpellManaClause::default() {
        return Some(Vec::new());
    }
    Some(clauses)
}

fn try_apply_mana_spend_rider_to_acc(acc: &mut BodyAcc, rider: ManaSpendRider) -> bool {
    if let Some(Instruction::RepeatLoop(loop_spec)) = acc.instructions.last_mut()
        && let [Instruction::MutatePlayer(spec)] = loop_spec.body.instructions.as_mut_slice()
        && spec.players == PlayerSelector::Resolving(ResolvingPlayer::Controller)
        && let EnginePlayerMutation::AddMana(yield_kind) = &mut spec.op
    {
        return try_apply_mana_spend_rider_to_yield(yield_kind, rider);
    }

    let is_single_any_color_choice = matches!(
        acc.instructions.last(),
        Some(Instruction::MutatePlayer(spec))
            if spec.players == PlayerSelector::Resolving(ResolvingPlayer::Controller)
                && matches!(
                    &spec.op,
                    EnginePlayerMutation::AddMana(EffectManaYield::Choice { colors, amount })
                        if *colors == all_five_mana_colors_set()
                            && *amount == EngineValueExpr::literal(1)
                )
    );
    if is_single_any_color_choice {
        let mut applied_any = false;
        for ins in acc.instructions.iter_mut().rev() {
            let Instruction::MutatePlayer(spec) = ins else {
                break;
            };
            if spec.players != PlayerSelector::Resolving(ResolvingPlayer::Controller) {
                break;
            }
            let EnginePlayerMutation::AddMana(yield_kind) = &mut spec.op else {
                break;
            };
            let matches_choice = matches!(
                yield_kind,
                EffectManaYield::Choice { colors, amount }
                    if *colors == all_five_mana_colors_set()
                        && *amount == EngineValueExpr::literal(1)
            );
            if !matches_choice {
                break;
            }
            if !try_apply_mana_spend_rider_to_yield(yield_kind, rider.clone()) {
                return false;
            }
            applied_any = true;
        }
        return applied_any;
    }

    if let Some(Instruction::MutatePlayer(spec)) = acc.instructions.last_mut()
        && spec.players == PlayerSelector::Resolving(ResolvingPlayer::Controller)
        && let EnginePlayerMutation::AddMana(yield_kind) = &mut spec.op
    {
        return try_apply_mana_spend_rider_to_yield(yield_kind, rider);
    }
    false
}

fn try_apply_mana_spend_rider_to_yield(
    yield_kind: &mut EffectManaYield,
    mut rider: ManaSpendRider,
) -> bool {
    rider.canonicalize();
    if rider.to_spend_effect().is_none() {
        return false;
    }
    match yield_kind {
        EffectManaYield::RetainedUntilCleanup(inner) => {
            try_apply_mana_spend_rider_to_yield(inner, rider)
        }
        EffectManaYield::RestrictedFixed {
            restriction: ManaRestriction::Predicate(pred),
            ..
        }
        | EffectManaYield::RestrictedChoice {
            restriction: ManaRestriction::Predicate(pred),
            ..
        }
        | EffectManaYield::RestrictedCounted {
            restriction: ManaRestriction::Predicate(pred),
            ..
        } if pred.spend_rider.is_none() => {
            pred.spend_rider = Some(rider);
            pred.canonicalize();
            true
        }
        EffectManaYield::RestrictedFixed { restriction, .. }
        | EffectManaYield::RestrictedChoice { restriction, .. }
        | EffectManaYield::RestrictedCounted { restriction, .. }
            if *restriction == ManaRestriction::LegendarySpell =>
        {
            let mut pred = ManaSpendPredicate {
                spell_clauses: vec![SpellManaClause {
                    supertype: Some(Supertype::Legendary),
                    ..SpellManaClause::default()
                }],
                spend_rider: Some(rider),
                ..ManaSpendPredicate::default()
            };
            pred.canonicalize();
            *restriction = ManaRestriction::Predicate(pred);
            true
        }
        _ => {
            let restriction =
                ManaRestriction::Predicate(ManaSpendPredicate::from_spend_rider(rider));
            try_apply_mana_restriction_to_yield(yield_kind, restriction)
        }
    }
}

fn extract_fixed_mana_cost_from_keyword_costs(costs: &[v2::Cost]) -> Option<ManaCost> {
    if costs.is_empty() {
        return None;
    }
    let mut total: Option<ManaCost> = None;
    for c in costs {
        let v2::Cost::Mana(mc) = c else {
            return None;
        };
        let fixed = cost::lower_v2_fixed_mana_cost(mc).ok()?;
        match &mut total {
            Some(existing) => cost::merge_mana_cost(existing, &fixed),
            None => total = Some(fixed),
        }
    }
    total
}

fn strip_forbidden_suspend_from_subject(subject: &v2::SubjectRef) -> v2::SubjectRef {
    let strip = |flt: &v2::ObjectFilter| {
        let mut cleaned = flt.clone();
        cleaned
            .forbidden_keywords
            .retain(|kw| *kw != v2::KeywordKind::Suspend);
        cleaned
    };
    match subject {
        v2::SubjectRef::Group(flt) => v2::SubjectRef::Group(Box::new(strip(flt))),
        v2::SubjectRef::Each(flt) => v2::SubjectRef::Each(Box::new(strip(flt))),
        v2::SubjectRef::All(flt) => v2::SubjectRef::All(Box::new(strip(flt))),
        v2::SubjectRef::Counted { filter, count } => v2::SubjectRef::Counted {
            filter: Box::new(strip(filter)),
            count: count.clone(),
        },
        other => other.clone(),
    }
}

fn is_created_token_anaphora_subject(subject: &v2::SubjectRef) -> bool {
    matches!(
        subject,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
                | v2::AnaphoraRef::Them
                | v2::AnaphoraRef::ThatToken
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThatObject
                | v2::AnaphoraRef::ThatCreature
        )
    )
}

fn has_last_aura_token_definition(acc: &BodyAcc) -> bool {
    match acc.instructions.last() {
        Some(Instruction::MutateObject(spec)) => matches!(
            &spec.op,
            EngineObjectMutation::TokenAttach(TokenAttachOp::CreateAuraAttached {
                definition,
                ..
            }) if definition
                .program()
                .permanent()
                .and_then(|perm| perm.attachment.as_ref())
                .is_some_and(|att| matches!(att, AttachmentKind::Aura(_)))
        ),
        Some(Instruction::CreateTokens { creations }) if creations.len() == 1 => creations[0]
            .definition
            .program()
            .permanent()
            .and_then(|perm| perm.attachment.as_ref())
            .is_some_and(|att| matches!(att, AttachmentKind::Aura(_))),
        _ => false,
    }
}

fn last_aura_token_definition_mut(
    acc: &mut BodyAcc,
) -> Option<(&mut TokenDefinition, Option<(&mut bool, bool)>)> {
    let up_to_one_flag = acc.up_to_one;
    match acc.instructions.last_mut()? {
        Instruction::MutateObject(spec) => {
            let is_target_host = matches!(spec.source, ObjectQuery::Targets);
            match &mut spec.op {
                EngineObjectMutation::TokenAttach(TokenAttachOp::CreateAuraAttached {
                    definition,
                    up_to_one,
                }) if definition
                    .program()
                    .permanent()
                    .and_then(|perm| perm.attachment.as_ref())
                    .is_some_and(|att| matches!(att, AttachmentKind::Aura(_))) =>
                {
                    Some((
                        definition.as_mut(),
                        Some((up_to_one, up_to_one_flag && is_target_host)),
                    ))
                }
                _ => None,
            }
        }
        Instruction::CreateTokens { creations } if creations.len() == 1 => {
            let creation = &mut creations[0];
            if creation
                .definition
                .program()
                .permanent()
                .and_then(|perm| perm.attachment.as_ref())
                .is_some_and(|att| matches!(att, AttachmentKind::Aura(_)))
            {
                Some((&mut creation.definition, None))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn lower_enchant_spec(
    spec: &v2::KeywordSpec,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<EnchantRestriction> {
    match &spec.param {
        None => Ok(EnchantRestriction::Player),
        Some(v2::KeywordParam::Filter(flt)) => {
            if flt.zones.len() == 1
                && flt.zones[0].zone == v2::ZoneKind::Graveyard
                && !flt.any_spell
                && !flt.is_ability
            {
                let mut gy_flt = flt.clone();
                let owner_rel = match gy_flt.zones.remove(0).owner {
                    v2::ZoneOwner::You | v2::ZoneOwner::Default => {
                        Some(spellwake_oracle_compiler::ast::ControllerRelation::You)
                    }
                    v2::ZoneOwner::Opponent => {
                        Some(spellwake_oracle_compiler::ast::ControllerRelation::Opponent)
                    }
                    v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => None,
                    _ => return Err(LoweringError::Unsupported("v2:kw:enchant-non-permanent")),
                };
                if let Some(rel) = owner_rel
                    && gy_flt.owner.is_none()
                {
                    gy_flt.owner = Some(rel);
                }
                gy_flt.any_card = false;
                let obj = filter::lower_object_filter(&gy_flt, ctx)?;
                return Ok(EnchantRestriction::GraveyardCard(obj));
            }
            if flt.zones.len() == 1
                && flt.zones[0].zone == v2::ZoneKind::Hand
                && !flt.any_spell
                && !flt.is_ability
            {
                let mut hand_flt = flt.clone();
                let owner_rel = match hand_flt.zones.remove(0).owner {
                    v2::ZoneOwner::You | v2::ZoneOwner::Default => {
                        Some(spellwake_oracle_compiler::ast::ControllerRelation::You)
                    }
                    v2::ZoneOwner::Opponent => {
                        Some(spellwake_oracle_compiler::ast::ControllerRelation::Opponent)
                    }
                    v2::ZoneOwner::Any | v2::ZoneOwner::All | v2::ZoneOwner::EachPlayer => None,
                    _ => return Err(LoweringError::Unsupported("v2:kw:enchant-non-permanent")),
                };
                if let Some(rel) = owner_rel
                    && hand_flt.owner.is_none()
                {
                    hand_flt.owner = Some(rel);
                }
                hand_flt.any_card = false;
                let obj = filter::lower_object_filter(&hand_flt, ctx)?;
                return Ok(EnchantRestriction::HandCard(obj));
            }
            if ((flt.zones.len() == 1 && flt.zones[0].zone == v2::ZoneKind::Stack)
                || (flt.zones.is_empty() && flt.any_spell))
                && !flt.is_ability
            {
                let mut stack_flt = flt.clone();
                stack_flt.zones.clear();
                stack_flt.any_spell = false;
                stack_flt.any_card = false;
                let obj = filter::lower_object_filter(&stack_flt, ctx)?;
                return Ok(EnchantRestriction::StackSpell(obj));
            }
            if !flt.zones.is_empty() || flt.any_spell || flt.any_card || flt.is_ability {
                return Err(LoweringError::Unsupported("v2:kw:enchant-non-permanent"));
            }
            if flt.predicates == [v2::FilterPredicate::PutOntoBattlefieldWithSelf]
                && flt.any_types == spellwake_oracle_compiler::ast::CardTypeMask::CREATURE
                && flt.all_types.is_empty()
                && flt.forbidden_types.is_empty()
                && flt.subtypes.is_empty()
                && flt.forbidden_subtypes.is_empty()
                && flt.any_colors.is_empty()
                && flt.forbidden_colors.is_empty()
                && flt.controller.is_none()
                && flt.owner.is_none()
            {
                return Ok(EnchantRestriction::CreaturePutOntoBattlefieldBySource);
            }
            let obj = filter::lower_object_filter(flt, ctx)?;
            if obj == EngineObjectFilter::any() {
                return Ok(EnchantRestriction::Permanent);
            }
            if obj == EngineObjectFilter::creature() {
                return Ok(EnchantRestriction::Creature);
            }
            if obj == EngineObjectFilter::creature().controlled() {
                return Ok(EnchantRestriction::CreatureYouControl);
            }
            if obj == EngineObjectFilter::creature().opposing() {
                return Ok(EnchantRestriction::CreatureAnOpponentControls);
            }
            if obj == EngineObjectFilter::artifact() {
                return Ok(EnchantRestriction::Artifact);
            }
            if obj == EngineObjectFilter::enchantment() {
                return Ok(EnchantRestriction::Enchantment);
            }
            if obj == EngineObjectFilter::land() {
                return Ok(EnchantRestriction::Land);
            }
            Ok(EnchantRestriction::Matching(obj))
        }
        other => crate::v2_lowering::keywords::lower_enchant_param(other, ctx),
    }
}

fn try_fold_aura_token_keywords(
    kws: &[v2::KeywordSpec],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if !has_last_aura_token_definition(acc) {
        return Ok(false);
    }
    let mut enchant_restriction: Option<EnchantRestriction> = None;
    let mut other_specs: Vec<v2::KeywordSpec> = Vec::new();
    for kw in kws {
        if kw.kind == v2::KeywordKind::Enchant {
            if enchant_restriction.is_some() {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-attachment"));
            }
            enchant_restriction = Some(lower_enchant_spec(kw, ctx)?);
        } else {
            other_specs.push(kw.clone());
        }
    }
    let granted = if other_specs.is_empty() {
        None
    } else {
        let parts = lower_granted_keywords_preserving_ctx(&other_specs, ctx)?;
        let ac = &parts.ability_change;
        if ac.removal.is_some()
            || !ac.removed_keywords.is_empty()
            || !ac.suppressed_keywords.is_empty()
            || ac.suppressed_activations.is_some()
            || ac.doesnt_untap
            || ac.granted_exalted > 0
            || ac.grants_unblockable
            || ac.granted_toxic.is_some()
        {
            return Err(LoweringError::Unsupported("v2:aura-token-keyword-grant"));
        }
        Some(parts)
    };

    let Some((definition, up_to_one_slot)) = last_aura_token_definition_mut(acc) else {
        return Ok(false);
    };
    let mut program = definition.program().clone();
    if let Some(restriction) = enchant_restriction {
        let ProgramKind::Permanent(def) = &mut program.kind else {
            return Err(LoweringError::Unsupported("v2:kw:enchant-on-spell"));
        };
        def.attachment = Some(AttachmentKind::aura(restriction));
    }
    if let Some(parts) = granted {
        program
            .printed_keywords
            .extend(parts.ability_change.granted_keywords);
        program
            .triggered
            .extend(parts.ability_change.granted_triggers);
        for ckw in parts.ability_change.granted_combat_keywords {
            program.triggered.push(TriggeredAbility::combat_keyword(
                ctx.alloc_triggered_id(),
                ckw,
            ));
        }
        program.triggered.extend(parts.extra_triggers);
        for (mut act, restriction) in parts.extra_activated {
            let id = ctx.alloc_activated_id();
            act.id = id;
            program.activated.push(act);
            if let Some(res) = restriction {
                program.activation_tables.restrictions.insert(id, res);
            }
        }
        for mut entry in parts.extra_activated_restricted {
            let id = ctx.alloc_activated_id();
            entry.ability.id = id;
            program.activated.push(entry.ability);
            if let Some(res) = entry.restriction {
                program.activation_tables.restrictions.insert(id, res);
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
        }
    }
    let updated = TokenDefinition::new(program, definition.name().clone(), ctx.vocab)
        .map_err(|_| LoweringError::Unsupported("v2:custom-token-validation-failed"))?;
    *definition = updated;
    if let Some((flag, should_enable)) = up_to_one_slot
        && should_enable
    {
        *flag = true;
    }
    Ok(true)
}

fn try_fold_aura_token_ability(
    face: &v2::CompiledFaceV2,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if !has_last_aura_token_definition(acc) {
        return Ok(false);
    }
    let mut enchant_restriction: Option<EnchantRestriction> = None;
    let mut clean_face = face.clone();
    let mut remaining_kws = Vec::with_capacity(clean_face.keywords.len());
    for kw in clean_face.keywords {
        if kw.kind == v2::KeywordKind::Enchant {
            if enchant_restriction.is_some() {
                return Err(LoweringError::Unsupported("v2:kw:duplicate-attachment"));
            }
            enchant_restriction = Some(lower_enchant_spec(&kw, ctx)?);
        } else {
            remaining_kws.push(kw);
        }
    }
    clean_face.keywords = remaining_kws;

    let (granted, restricted) = ctx.with_granted_ability_ctx(false, |inner_ctx| {
        card::lower_granted_face_with_restrictions(&clean_face, inner_ctx)
    })?;
    if !granted.static_conditions.is_empty() {
        return Err(LoweringError::Unsupported(
            "v2:granted:auxiliary-program-state",
        ));
    }

    let Some((definition, up_to_one_slot)) = last_aura_token_definition_mut(acc) else {
        return Ok(false);
    };
    let mut program = definition.program().clone();
    if let Some(restriction) = enchant_restriction {
        let ProgramKind::Permanent(def) = &mut program.kind else {
            return Err(LoweringError::Unsupported("v2:kw:enchant-on-spell"));
        };
        def.attachment = Some(AttachmentKind::aura(restriction));
    }
    program.printed_keywords.extend(granted.keywords);
    program.activated.extend(granted.activated);
    for entry in restricted {
        let id = entry.ability.id;
        program.activated.push(entry.ability);
        if let Some(restriction) = entry.restriction {
            program
                .activation_tables
                .restrictions
                .insert(id, restriction);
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
    }
    program.triggered.extend(granted.triggered);
    program.mana.extend(granted.mana);
    program.zone_replacements.extend(granted.zone_replacements);
    for stat in granted.statics {
        if program.continuous.is_none() {
            program.continuous = Some(Box::new(stat));
        } else {
            program.additional_battlefield_abilities.push(stat);
        }
    }
    let updated = TokenDefinition::new(program, definition.name().clone(), ctx.vocab)
        .map_err(|_| LoweringError::Unsupported("v2:custom-token-validation-failed"))?;
    *definition = updated;
    if let Some((flag, should_enable)) = up_to_one_slot
        && should_enable
    {
        *flag = true;
    }
    Ok(true)
}

fn lower_sticker_kind(kind: v2::StickerKind) -> EngineStickerKind {
    match kind {
        v2::StickerKind::Any => EngineStickerKind::Any,
        v2::StickerKind::Name => EngineStickerKind::Name,
        v2::StickerKind::Art => EngineStickerKind::Art,
        v2::StickerKind::Ability => EngineStickerKind::Ability,
        v2::StickerKind::PowerToughness => EngineStickerKind::PowerToughness,
    }
}

fn extract_counter_kind_dest(body: &[v2::Effect]) -> Option<(&v2::SubjectRef, bool)> {
    if body.len() != 1 {
        return None;
    }
    match &body[0] {
        v2::Effect::MutateObject {
            subject,
            mutation: v2::ObjectMutation::PutCounters { .. },
            ..
        } => Some((subject, false)),
        v2::Effect::Optional { body: inner, .. } => extract_counter_kind_dest(inner),
        v2::Effect::PromptChoice {
            kind: v2::ChoiceKind::Modal { modes, .. },
            ..
        } => {
            let mut has_remove = false;
            let mut dest = None;
            for mode in modes {
                for eff in &mode.body {
                    match eff {
                        v2::Effect::MutateObject {
                            subject,
                            mutation: v2::ObjectMutation::PutCounters { .. },
                            ..
                        } => {
                            dest = Some(subject);
                        }
                        v2::Effect::MutateObject {
                            subject,
                            mutation: v2::ObjectMutation::RemoveCounters { .. },
                            ..
                        } => {
                            has_remove = true;
                            if dest.is_none() {
                                dest = Some(subject);
                            }
                        }
                        _ => {}
                    }
                }
            }
            dest.map(|d| (d, has_remove))
        }
        v2::Effect::PromptChoice {
            kind: v2::ChoiceKind::ChooseBranch(branches),
            ..
        } => {
            let mut has_remove = false;
            let mut dest = None;
            for branch in branches {
                for eff in branch {
                    match eff {
                        v2::Effect::MutateObject {
                            subject,
                            mutation: v2::ObjectMutation::PutCounters { .. },
                            ..
                        } => {
                            dest = Some(subject);
                        }
                        v2::Effect::MutateObject {
                            subject,
                            mutation: v2::ObjectMutation::RemoveCounters { .. },
                            ..
                        } => {
                            has_remove = true;
                            if dest.is_none() {
                                dest = Some(subject);
                            }
                        }
                        _ => {}
                    }
                }
            }
            dest.map(|d| (d, has_remove))
        }
        _ => None,
    }
}

/// Lower `ForEach { over: KindOfCounterOn(subj), body }` into `CounterOp::AddOneOfEach` /
/// `CounterOp::EachKind(...)` (and permanent-or-player branches where applicable).
pub(crate) fn lower_for_each_kind_of_counter_on(
    subj: &v2::SubjectRef,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let Some((dest_subj, has_remove)) = extract_counter_kind_dest(body) else {
        return Err(LoweringError::Unsupported("v2:for-each-kind-of-counter-on"));
    };
    if !has_remove
        && (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
        && let Some((permanent, opponents_only, tc)) =
            try_extract_permanent_or_player_target(subj, ctx)?
    {
        return emit_permanent_or_player_counter_branch(
            permanent,
            opponents_only,
            tc,
            acc,
            ctx,
            |slot, out| {
                let mut p_sub = BodyAcc::new();
                for &ek in &ALL_PLAYER_COUNTER_KINDS {
                    let has_cnt = EngineConditionExpr::Compare {
                        left: Box::new(EngineValueExpr::CounterCount {
                            subject: CounterSubjectRef::PlayerCounter(
                                ResolvingPlayer::LoopPlayer,
                                ek,
                            ),
                            kind: Some(ek),
                        }),
                        op: Comparison::Greater,
                        right: Box::new(EngineValueExpr::literal(0)),
                    };
                    let skip_dest = p_sub.instructions.len() + 2;
                    p_sub.push(Instruction::BranchCondition {
                        condition: Box::new(has_cnt),
                        destination: skip_dest,
                    });
                    p_sub.push(Instruction::MutatePlayer(Box::new(
                        MutatePlayerSpec::add_counter(
                            PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer),
                            ek,
                            EngineValueExpr::literal(1),
                        ),
                    )));
                }
                out.push(Instruction::ForEachPlayerQuery {
                    selector: Box::new(PlayerSelector::Bound(slot)),
                    bind_player: BindingId::LOOP_PLAYER,
                    body: Box::new(p_sub.into_body()?),
                });
                Ok(())
            },
            |slot, out, c| {
                emit_object_mutation_selected(
                    ObjectQuery::Bound(slot),
                    ZoneSelection::All,
                    EngineObjectMutation::Counters(CounterOp::AddOneOfEach),
                    out,
                    c,
                )
            },
        );
    }

    let src_query = lower_mutation_subject_query(subj, acc, ctx)?;
    let same_subject = matches!(
        dest_subj,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It | v2::AnaphoraRef::ThatPermanent | v2::AnaphoraRef::ThatCreature
        )
    ) || dest_subj == subj;
    if same_subject {
        let op = if has_remove {
            CounterOp::EachKind(EachCounterKindOp::AddOrRemoveOne)
        } else {
            CounterOp::AddOneOfEach
        };
        return emit_object_mutation(src_query, EngineObjectMutation::Counters(op), acc, ctx);
    }

    if let v2::SubjectRef::OneOfThem(val_expr) = dest_subj
        && value::lower_value_const(val_expr) == Some(1)
    {
        let pool_q = if let Some(slot) = ctx.resolve_one_of_them_binding() {
            ObjectQuery::Bound(slot)
        } else if let Some(slot) = ctx.last_moved_binding {
            ObjectQuery::Bound(slot)
        } else if ctx.bindings.has_created_tokens
            || acc
                .instructions
                .iter()
                .any(|ins| matches!(ins, Instruction::CreateTokens { .. }))
        {
            ObjectQuery::CreatedTokens
        } else if let Some(ref cond_q) = ctx.condition_subject_query {
            cond_q.clone()
        } else {
            return Err(LoweringError::Unsupported("v2:subject:one-of-them"));
        };
        return emit_object_mutation(
            pool_q,
            EngineObjectMutation::Counters(CounterOp::EachKind(
                EachCounterKindOp::ChooseRecipientFromObjects {
                    from: Box::new(src_query),
                },
            )),
            acc,
            ctx,
        );
    }

    let dest_query = lower_mutation_subject_query(dest_subj, acc, ctx)?;
    emit_object_mutation(
        dest_query,
        EngineObjectMutation::Counters(CounterOp::EachKind(EachCounterKindOp::FromObjects {
            from: Box::new(src_query),
            missing_only: false,
            move_from_source: false,
        })),
        acc,
        ctx,
    )
}

fn try_enable_copy_retarget(ins: &mut Instruction) -> bool {
    match ins {
        Instruction::StackOp(spec) => {
            if let StackOpKind::Copy {
                interactive_retarget,
                ..
            } = &mut spec.op
            {
                *interactive_retarget = true;
                true
            } else {
                false
            }
        }
        _ => false,
    }
}

fn is_sacrifice_creature_gain_life_draw_emblem_face(face: &v2::CompiledFaceV2) -> bool {
    if !face.is_ok()
        || !face.keywords.is_empty()
        || !face.spell_effects.is_empty()
        || !face.statics.is_empty()
        || !face.replacements.is_empty()
    {
        return false;
    }
    let [
        v2::Ability::Activated {
            cost,
            body,
            restrictions,
        },
    ] = face.abilities.as_slice()
    else {
        return false;
    };
    if !restrictions.is_empty() {
        return false;
    }
    let [v2::Cost::Mana(mc), v2::Cost::Sacrifice { count, filter }] = cost.as_slice() else {
        return false;
    };
    if mc.symbols != [v2::ManaSymbol::Generic(1), v2::ManaSymbol::Black] {
        return false;
    }
    if value::lower_value_const(count) != Some(1)
        || filter.any_types != spellwake_oracle_compiler::ast::CardTypeMask::CREATURE
    {
        return false;
    }
    let inner_body: &[v2::Effect] = match body.as_slice() {
        [
            v2::Effect::BindVariable {
                var: v2::VarName::X,
                body: inner,
                ..
            },
        ] => inner.as_slice(),
        other => other,
    };
    matches!(
        inner_body,
        [
            v2::Effect::AdjustLife {
                player: v2::PlayerRef::You,
                op: v2::LifeOp::Gain,
                ..
            },
            v2::Effect::ZoneOp {
                actor: v2::PlayerRef::You,
                op: v2::ZoneOpKind::Draw,
                ..
            },
        ]
    )
}

/// Extract a non-controller [`spellwake_engine::program::TargetChooser`] when a `Compound` damage
/// target represents "any target of an opponent's/their choice" (e.g. Cuombajj Witches, Karplusan
/// Minotaur, Pandemonium).
pub(crate) fn try_extract_any_target_of_player_choice(
    parts: &[v2::SubjectRef],
) -> Option<spellwake_engine::program::TargetChooser> {
    if parts.len() < 2 {
        return None;
    }
    let mut chooser: Option<v2::PlayerRef> = None;
    let mut has_player = false;
    let mut has_creature = false;
    for part in parts {
        match part {
            v2::SubjectRef::PlayerWithCondition {
                player: v2::PlayerRef::TargetPlayer,
                condition,
            } => {
                let v2::ConditionExpr::SubjectMatches { subject, filter } = condition.as_ref()
                else {
                    return None;
                };
                if !matches!(
                    subject.as_ref(),
                    v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
                ) {
                    return None;
                }
                let (cleaned, maybe_p) = filter::split_of_chosen_player(filter);
                let p = maybe_p?;
                if !cleaned.is_empty() {
                    return None;
                }
                if let Some(prev) = chooser
                    && prev != p
                {
                    return None;
                }
                chooser = Some(p);
                has_player = true;
            }
            v2::SubjectRef::TargetObject {
                filter,
                count: v2::TargetCount::Exact(1),
                another: false,
            } => {
                let (cleaned, maybe_p) = filter::split_of_chosen_player(filter);
                let p = maybe_p?;
                let only_any_target_types = cleaned.all_types.is_empty()
                    && cleaned.forbidden_types.is_empty()
                    && cleaned.required_supertypes.is_empty()
                    && cleaned.forbidden_supertypes.is_empty()
                    && cleaned.subtypes.is_empty()
                    && cleaned.forbidden_subtypes.is_empty()
                    && cleaned.any_colors.is_empty()
                    && cleaned.forbidden_colors.is_empty()
                    && cleaned.color_arity.is_none()
                    && cleaned.controller.is_none()
                    && cleaned.owner.is_none()
                    && cleaned.zones.is_empty()
                    && cleaned.combat.is_none()
                    && cleaned.tapped.is_none()
                    && cleaned.token.is_none()
                    && cleaned.required_keywords.is_empty()
                    && cleaned.forbidden_keywords.is_empty()
                    && cleaned.stat_bounds.is_empty()
                    && cleaned.flags.is_empty()
                    && cleaned.predicates.is_empty()
                    && !cleaned.any_types.is_empty();
                if !only_any_target_types {
                    return None;
                }
                if let Some(prev) = chooser
                    && prev != p
                {
                    return None;
                }
                chooser = Some(p);
                has_creature = true;
            }
            _ => return None,
        }
    }
    if has_player && has_creature {
        filter::lower_target_chooser(chooser?)
    } else {
        None
    }
}

pub(super) fn lower_vote_effect(
    voter: v2::PlayerRef,
    secret: bool,
    domain: &v2::VoteDomain,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let voters = atoms::lower_player_ref(voter, acc, ctx)?;
    match domain {
        v2::VoteDomain::NamedChoices(options) if options.len() >= 2 => {
            ctx.vote_option_labels = options.clone();
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                voters,
                EnginePlayerMutation::Vote {
                    options: options.clone(),
                    domain: None,
                    secret,
                },
            ))));
            Ok(())
        }
        v2::VoteDomain::Object(flt) => {
            let subj = v2::SubjectRef::All(flt.clone());
            let query = atoms::lower_subject_to_query(&subj, acc, ctx)?;
            let most_slot = ctx.alloc_binding()?;
            let any_slot = ctx.alloc_binding()?;
            ctx.vote_most_binding = Some(most_slot);
            ctx.vote_any_binding = Some(any_slot);
            let allow_abstain = secret && flt.controller.is_none() && flt.zones.is_empty();
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::vote_domain(
                    voters,
                    spellwake_engine::toolbox::VoteDomain::Objects {
                        query: Box::new(query),
                        allow_abstain,
                        bind_most: Some(most_slot),
                        bind_any: Some(any_slot),
                    },
                    secret,
                ),
            )));
            Ok(())
        }
        v2::VoteDomain::Player { exclude_self } => {
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::vote_domain(
                    voters,
                    spellwake_engine::toolbox::VoteDomain::Players {
                        exclude_self: *exclude_self,
                    },
                    secret,
                ),
            )));
            Ok(())
        }
        v2::VoteDomain::Colors(mask) => {
            let engine_mask = atoms::lower_color_mask(*mask);
            if engine_mask.is_empty() {
                return Err(LoweringError::Unsupported("v2:effect-vote-domain"));
            }
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::vote_domain(
                    voters,
                    spellwake_engine::toolbox::VoteDomain::Colors(engine_mask),
                    secret,
                ),
            )));
            Ok(())
        }
        v2::VoteDomain::NamedChoices(_) | v2::VoteDomain::ObjectOrPlayer(_) => {
            Err(LoweringError::Unsupported("v2:effect-vote-domain"))
        }
    }
}

pub(super) fn lower_for_each_vote_received(
    subj: &v2::SubjectRef,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let v2::SubjectRef::Player(player) = subj else {
        return Err(LoweringError::Unsupported("v2:for-each-vote-received"));
    };
    let selector = match player {
        v2::PlayerRef::You => PlayerSelector::Resolving(ResolvingPlayer::Controller),
        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
            atoms::lower_player_ref(v2::PlayerRef::EachOpponent, acc, ctx)?
        }
        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
            atoms::lower_player_ref(v2::PlayerRef::EachPlayer, acc, ctx)?
        }
        other => atoms::lower_player_ref(*other, acc, ctx)?,
    };
    let prev_loop = ctx.in_loop_player;
    ctx.in_loop_player = true;
    let inner_body = crate::v2_lowering::effect::lower_effect_body(body, ctx);
    ctx.in_loop_player = prev_loop;
    let inner_body = inner_body?;
    let count_val =
        EngineValueExpr::StateTrackInt(Box::new(spellwake_engine::toolbox::StateTrackKeySpec {
            scope: spellwake_engine::toolbox::StateTrackScope::Player(Box::new(
                PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer),
            )),
            name: "vote_count".to_owned(),
        }));
    let repeat_body = ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::RepeatLoop(Box::new(
            spellwake_engine::program::RepeatLoopSpec::counted(count_val, inner_body),
        ))],
    );
    acc.push(Instruction::ForEachPlayerQuery {
        selector: Box::new(selector),
        bind_player: BindingId::LOOP_PLAYER,
        body: Box::new(repeat_body),
    });
    Ok(())
}

pub(super) fn lower_for_each_creature_with_votes(
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let Some(any_slot) = ctx.vote_any_binding else {
        return Err(LoweringError::Unsupported(
            "v2:stage4c:for-each-creature-with-votes",
        ));
    };
    let loop_slot = ctx.alloc_binding()?;
    let prev_bound = ctx.last_moved_binding;
    let prev_vote_loop = ctx.vote_loop_object_binding;
    ctx.last_moved_binding = Some(loop_slot);
    ctx.vote_loop_object_binding = Some(loop_slot);
    let sub_body = crate::v2_lowering::effect::lower_effect_body(body, ctx);
    ctx.last_moved_binding = prev_bound;
    ctx.vote_loop_object_binding = prev_vote_loop;
    let sub_body = sub_body?;
    acc.push(Instruction::ForEach {
        query: Box::new(ObjectQuery::Bound(any_slot)),
        bind_item: loop_slot,
        body: Box::new(sub_body),
    });
    Ok(())
}

pub(super) fn rewrite_prevent_damage_replace_previous(
    current: &v2::Effect,
    merged_then: &mut [v2::Effect],
) {
    if let v2::Effect::PreventDamage {
        combat_only,
        source,
        target,
        duration,
        one_shot,
        ..
    } = current
        && let [
            v2::Effect::RestrictionNote(v2::EffectRestrictionNote::PreventDamageInsteadThisWay {
                amount,
            }),
        ] = merged_then
    {
        merged_then[0] = v2::Effect::PreventDamage {
            amount: Some(amount.clone()),
            combat_only: *combat_only,
            source: source.clone(),
            target: target.clone(),
            duration: duration.clone(),
            one_shot: *one_shot,
        };
    }
}

pub(super) fn lower_effect_restriction_note(
    note: &v2::EffectRestrictionNote,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match note {
        v2::EffectRestrictionNote::CantReduceSpeedBelow(min_floor) => {
            for instr in acc.instructions.iter_mut().rev() {
                if let Instruction::MutatePlayer(spec) = instr
                    && let EnginePlayerMutation::Designation(PlayerDesignationOp::ReduceSpeed {
                        floor,
                        ..
                    }) = &mut spec.op
                {
                    *floor = (*floor).max(*min_floor);
                    return Ok(());
                }
            }
            Err(LoweringError::Unsupported(
                "v2:stage4c:effect-restriction-note",
            ))
        }
        v2::EffectRestrictionNote::NewSubtypeCantBe(name) => {
            apply_new_subtype_cant_be_restriction(name, acc, ctx)
        }
        v2::EffectRestrictionNote::ResolvesIfTargetBecomesIllegal => {
            acc.resolves_if_target_illegal = true;
            Ok(())
        }
        v2::EffectRestrictionNote::OwnershipChangePermanent => {
            let has_ownership_op = acc.instructions.iter().any(|instr| {
                matches!(
                    instr,
                    Instruction::MutateObject(spec)
                        if matches!(
                            spec.op,
                            spellwake_engine::toolbox::ObjectMutation::Control(
                                spellwake_engine::toolbox::ControlOp::ChangeOwnership { .. }
                                    | spellwake_engine::toolbox::ControlOp::ExchangeOwnership { .. }
                            )
                        )
                )
            });
            if has_ownership_op {
                Ok(())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:stage4c:effect-restriction-note",
                ))
            }
        }
        v2::EffectRestrictionNote::OnlyCreaturesCanBeEnchanted => {
            for instr in acc.instructions.iter_mut().rev() {
                if let Instruction::ZoneOp(spec) = instr
                    && let EngineZoneDest::Battlefield { attach_to, .. } = &mut spec.destination
                {
                    *attach_to = Some(Box::new(ObjectQuery::zone(
                        QueryZone::Battlefield,
                        EngineObjectFilter::creature(),
                    )));
                    return Ok(());
                }
            }
            Err(LoweringError::Unsupported(
                "v2:stage4c:effect-restriction-note",
            ))
        }
        v2::EffectRestrictionNote::DamageCantBePreventedOrRedirected(subj) => {
            let query = match subj {
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::SameTarget,
                ) if ctx.has_object_target => ObjectQuery::Targets,
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:effect-restriction-note",
                    ));
                }
            };
            let ability = StaticContinuousAbility::DamageRule {
                id: ctx.alloc_static_id(),
                rule: spellwake_engine::characteristics::StaticDamageRule::DamageToFilterCantBePreventedOrRedirected(
                    Box::new(EngineObjectFilter::self_object()),
                ),
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::static_rule(
                    Some(query),
                    ability,
                    ResolvedDuration::UntilEndOfTurn,
                ),
            )));
            Ok(())
        }
        v2::EffectRestrictionNote::DoThisOnlyOnceEachTurn => {
            // Standalone inline "Do this only once each turn." inside nested sub-bodies
            // (e.g., delayed triggers or modal branches) is guarded at the enclosing trigger/ability
            // boundary; wrap the preceding optional/action when encountered inline.
            Ok(())
        }
        _ => Err(LoweringError::Unsupported(
            "v2:stage4c:effect-restriction-note",
        )),
    }
}

pub(super) fn apply_new_subtype_cant_be_restriction(
    name: &str,
    acc: &mut BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<()> {
    let Some(ct_id) = ctx.vocab.resolve_label(name) else {
        return Err(LoweringError::Unsupported(
            "v2:stage4c:effect-restriction-note",
        ));
    };
    for instr in acc.instructions.iter_mut().rev() {
        if let Instruction::PromptChoice(spec) = instr
            && let spellwake_engine::toolbox::PromptDomain::Subtype {
                kind: spellwake_engine::toolbox::SubtypeChoiceKind::Creature,
                excluding,
                ..
            } = &mut spec.domain
        {
            excluding.insert(ct_id);
            return Ok(());
        }
    }
    Err(LoweringError::Unsupported(
        "v2:stage4c:effect-restriction-note",
    ))
}

fn is_cant_be_regenerated_for_prior_destroy(eff: &v2::Effect, allow_destroyed_group: bool) -> bool {
    let v2::Effect::MutateObject {
        subject: mut_subj,
        mutation: v2::ObjectMutation::CantBeRegenerated,
        duration,
    } = eff
    else {
        return false;
    };
    if !matches!(
        duration,
        v2::Duration::Instant | v2::Duration::UntilEndOfTurn
    ) {
        return false;
    }
    let matches_anaphora = matches!(
        mut_subj,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
                | v2::AnaphoraRef::Them
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThoseCreatures
                | v2::AnaphoraRef::ThosePermanents
                | v2::AnaphoraRef::SameTarget
        ) | v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
    );
    if matches_anaphora {
        return true;
    }
    allow_destroyed_group
        && matches!(
            mut_subj,
            v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)
                if f.predicates.iter().any(|p| {
                    matches!(
                        p,
                        v2::FilterPredicate::AffectedByPriorAction(
                            v2::PriorActionKind::DestroyedThisWay
                        )
                    )
                })
        )
}

pub(super) fn try_fuse_destroy_no_regen(
    effects: &[v2::Effect],
    i: usize,
) -> Option<(Vec<v2::Effect>, usize)> {
    if let v2::Effect::Unless {
        body,
        payer,
        cost,
        condition,
    } = &effects[i]
        && body.len() == 1
        && let v2::Effect::ZoneOp {
            actor,
            op: v2::ZoneOpKind::Destroy {
                can_regenerate: true,
            },
            subject,
            from,
            to,
            modifiers,
            except,
            count,
        } = &body[0]
        && effects
            .get(i + 1)
            .is_some_and(|e| is_cant_be_regenerated_for_prior_destroy(e, true))
    {
        let fused_destroy = v2::Effect::ZoneOp {
            actor: *actor,
            op: v2::ZoneOpKind::Destroy {
                can_regenerate: false,
            },
            subject: subject.clone(),
            from: from.clone(),
            to: to.clone(),
            modifiers: modifiers.clone(),
            except: except.clone(),
            count: count.clone(),
        };
        return Some((
            vec![v2::Effect::Unless {
                body: vec![fused_destroy],
                payer: *payer,
                cost: cost.clone(),
                condition: condition.clone(),
            }],
            i + 2,
        ));
    }
    let v2::Effect::ZoneOp {
        actor,
        op: v2::ZoneOpKind::Destroy {
            can_regenerate: true,
        },
        subject,
        from,
        to,
        modifiers,
        except,
        count,
    } = &effects[i]
    else {
        return None;
    };
    let fused_destroy = v2::Effect::ZoneOp {
        actor: *actor,
        op: v2::ZoneOpKind::Destroy {
            can_regenerate: false,
        },
        subject: subject.clone(),
        from: from.clone(),
        to: to.clone(),
        modifiers: modifiers.clone(),
        except: except.clone(),
        count: count.clone(),
    };
    if effects
        .get(i + 1)
        .is_some_and(|e| is_cant_be_regenerated_for_prior_destroy(e, true))
    {
        return Some((vec![fused_destroy], i + 2));
    }
    // Also handle one intervening effect (e.g. Kirtar's Wrath Threshold arm:
    // "destroy all creatures, then create two 1/1 white Spirit creature tokens with flying.
    // Creatures destroyed this way can't be regenerated.").
    if let Some(mid) = effects.get(i + 1)
        && !matches!(
            mid,
            v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Destroy { .. },
                ..
            }
        )
        && effects
            .get(i + 2)
            .is_some_and(|e| is_cant_be_regenerated_for_prior_destroy(e, true))
    {
        return Some((vec![fused_destroy, mid.clone()], i + 3));
    }
    None
}

/// Lower `[PromptChoice(EachOpponent|EachPlayer, ChooseObject(permanent of each permanent type)), ZoneOp(Sacrifice, TheRest)]`
/// (e.g. Liliana, Dreadhorde General -9) into a per-player loop choosing 1 permanent of each of
/// the 6 permanent types and sacrificing the difference.
pub(super) fn try_lower_choose_each_permanent_type_and_sacrifice_rest(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    const PERMANENT_TYPES: [spellwake_engine::program::CardType; 6] = [
        spellwake_engine::program::CardType::Artifact,
        spellwake_engine::program::CardType::Battle,
        spellwake_engine::program::CardType::Creature,
        spellwake_engine::program::CardType::Enchantment,
        spellwake_engine::program::CardType::Land,
        spellwake_engine::program::CardType::Planeswalker,
    ];
    let Some(v2::Effect::PromptChoice {
        chooser,
        kind: v2::ChoiceKind::ChooseObject(v2::SubjectRef::Group(flt)),
    }) = effects.get(i)
    else {
        return Ok(None);
    };
    if !matches!(
        chooser,
        v2::PlayerRef::EachOpponent | v2::PlayerRef::EachPlayer
    ) || !flt.any_permanent
        || !flt.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::SharesPropertyWith {
                    property: v2::SharedProperty::PermanentType,
                    reference,
                    negated: true,
                } if matches!(reference.as_ref(), v2::SubjectRef::Each(inner) if inner.predicates.is_empty())
            )
        })
    {
        return Ok(None);
    }
    let Some(v2::Effect::ZoneOp {
        op: v2::ZoneOpKind::Sacrifice,
        subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::TheRest),
        ..
    }) = effects.get(i + 1)
    else {
        return Ok(None);
    };
    let chooser_sel = atoms::lower_player_ref(*chooser, acc, ctx)?;
    let loop_player = PlayerSelector::Bound(spellwake_engine::toolbox::BindingId::LOOP_PLAYER);
    let mut sub_instrs = Vec::with_capacity(7);
    let mut chosen_slots = Vec::with_capacity(6);
    for ty in PERMANENT_TYPES {
        let slot = ctx.alloc_binding()?;
        let ef = EngineObjectFilter::any().map_clauses(|mut c| {
            c.required_types = c.required_types.with(ty);
            c
        });
        sub_instrs.push(Instruction::PromptChoice(Box::new(
            spellwake_engine::toolbox::PromptChoiceSpec {
                chooser: loop_player.clone(),
                domain: spellwake_engine::toolbox::PromptDomain::Objects {
                    query: ObjectQuery::zone(
                        spellwake_engine::toolbox::QueryZone::BattlefieldControlledBy(Box::new(
                            loop_player.clone(),
                        )),
                        ef,
                    ),
                    min: Box::new(EngineValueExpr::literal(1)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    max_total_power: None,
                    min_total_power: None,
                    hidden: false,
                    append_bindings: false,
                },
                category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                bind_to: slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            },
        )));
        chosen_slots.push(ObjectQuery::Bound(slot));
    }
    let to_sac = ObjectQuery::difference(
        ObjectQuery::zone(
            spellwake_engine::toolbox::QueryZone::BattlefieldControlledBy(Box::new(loop_player)),
            EngineObjectFilter::any(),
        ),
        ObjectQuery::Union(chosen_slots),
    );
    sub_instrs.push(Instruction::ZoneOp(Box::new(
        spellwake_engine::toolbox::ZoneOpSpec::move_all(
            to_sac,
            spellwake_engine::toolbox::ZoneDest::Graveyard {
                semantics: spellwake_engine::toolbox::GraveyardSemantics::Sacrifice,
            },
        ),
    )));
    acc.push(Instruction::ForEachPlayerQuery {
        selector: Box::new(chooser_sel),
        bind_player: spellwake_engine::toolbox::BindingId::LOOP_PLAYER,
        body: Box::new(spellwake_engine::program::ExecutableBody::new(
            spellwake_engine::program::BodyTarget::None,
            sub_instrs,
        )),
    });
    Ok(Some(i + 2))
}

/// Lower `BranchCondition { condition: DieRollExtremeResult { player: AnyOpponent, highest, tied_ok: false }, then_body, else_body: [] }`
/// (e.g. Chaos Dragon) into a `ForEachPlayerQuery` over `PlayerSelector::StatExtremum(EachPlayer, LastDieRoll, highest)`.
pub(super) fn try_lower_die_roll_extreme_branch(
    cond: &v2::ConditionExpr,
    then_body: &[v2::Effect],
    else_body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if !else_body.is_empty() {
        return Ok(false);
    }
    let v2::ConditionExpr::DieRollExtremeResult {
        player: v2::PlayerRef::AnyOpponent,
        highest,
        tied_ok: false,
    } = cond
    else {
        return Ok(false);
    };
    let prev_loop = ctx.in_loop_player;
    ctx.in_loop_player = true;
    let sub_res = effect::lower_effect_body(then_body, ctx);
    ctx.in_loop_player = prev_loop;
    let sub_body = sub_res?;
    if *sub_body.target != spellwake_engine::program::BodyTarget::None {
        return Ok(false);
    }
    acc.push(Instruction::ForEachPlayerQuery {
        selector: Box::new(PlayerSelector::StatExtremum {
            base: Box::new(PlayerSelector::Group(
                spellwake_engine::program::AffectedPlayers::EachPlayer,
            )),
            stat: spellwake_engine::toolbox::PlayerExtremumStat::LastDieRoll,
            highest: *highest,
        }),
        bind_player: spellwake_engine::toolbox::BindingId::LOOP_PLAYER,
        body: Box::new(sub_body),
    });
    Ok(true)
}

/// Wave B25 reusable sequence lowerings (kept out of `effect.rs` to prevent bloat):
/// 1. CR 707.12 card copy + optional cast (+ optional `IfPrevious` followup), e.g. Spellweaver Volute.
/// 2. Temporary `TapFilterForMana` (+ optional `ManaRule(SpendRestriction)`), e.g. Piracy.
pub(super) fn try_lower_special_effect_sequence(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    // 1. CR 707.12 card copy + optional cast without paying mana cost (+ optional IfPrevious),
    // e.g. Spellweaver Volute (enchanted card) and Spellweaver Helix (other imprinted card).
    if let v2::Effect::CopyObject {
        actor: v2::PlayerRef::You,
        subject,
        count: v2::ValueExpr::Const(1),
        exceptions,
        ..
    } = &effects[i]
        && exceptions.is_empty()
        && (matches!(
            subject,
            v2::SubjectRef::Group(f) if f.any_card && f.flags.contains(v2::FilterFlags::ENCHANTED)
        ) || matches!(subject, v2::SubjectRef::Anaphora(v2::AnaphoraRef::TheRest)))
        && let Some(v2::Effect::Optional {
            actor: v2::PlayerRef::You,
            body: opt_body,
        }) = effects.get(i + 1)
        && let [
            v2::Effect::MutatePlayer {
                player: v2::PlayerRef::You,
                mutation:
                    v2::PlayerMutation::GrantPlayPermission {
                        cast_only: true,
                        subject: copy_subj,
                        free,
                    },
                duration: v2::Duration::Instant,
            },
        ] = opt_body.as_slice()
        && matches!(
            copy_subj.as_ref(),
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::TheCopy)
        )
    {
        let mut next_i = i + 2;
        let followup = if let Some(v2::Effect::IfPrevious {
            succeeded: true,
            body: if_body,
        }) = effects.get(i + 2)
        {
            next_i = i + 3;
            Some(if_body.as_slice())
        } else {
            None
        };
        let mut seq_acc = BodyAcc {
            target: acc.target.clone(),
            target_set: acc.target_set,
            ..Default::default()
        };
        let copy_query = if matches!(subject, v2::SubjectRef::Anaphora(v2::AnaphoraRef::TheRest)) {
            atoms::lower_subject_to_query(subject, acc, ctx)?
        } else {
            ObjectQuery::AttachedHost
        };
        let mut spec = spellwake_engine::toolbox::ImmediateCastSpec::new(
            copy_query,
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            false,
            *free,
            false,
        );
        spec.copy_card = true;
        seq_acc.push(Instruction::StackOp(Box::new(
            spellwake_engine::toolbox::StackOpSpec::immediate_cast(spec),
        )));
        if let Some(if_body) = followup {
            super::effect::lower_effects_into(if_body, &mut seq_acc, ctx)?;
        }
        let seq_len = seq_acc.instructions.len();
        acc.push(Instruction::OptionalSequence {
            chooser: ResolvingPlayer::Controller,
            instructions: seq_len,
        });
        acc.instructions.extend(seq_acc.instructions);
        return Ok(Some(next_i));
    }

    // 2. Temporary TapFilterForMana (+ optional ManaRule(SpendRestriction)) -> CastPermissionRule::TapFilterForMana.
    let tap_match: Option<(v2::PlayerRef, &v2::ObjectFilter, &v2::Duration)> = match &effects[i] {
        v2::Effect::ScopedDuration {
            duration: outer_dur,
            body,
        } => match body.as_slice() {
            [
                v2::Effect::Optional {
                    body: inner_body, ..
                },
            ] => match inner_body.as_slice() {
                [v2::Effect::TapFilterForMana { player, filter, .. }] => {
                    Some((*player, filter, outer_dur))
                }
                _ => None,
            },
            [v2::Effect::TapFilterForMana { player, filter, .. }] => {
                Some((*player, filter, outer_dur))
            }
            _ => None,
        },
        v2::Effect::TapFilterForMana {
            player,
            filter,
            duration,
        } => Some((*player, filter, duration)),
        _ => None,
    };
    if let Some((player, filter, dur_v2)) = tap_match {
        let mut next_i = i + 1;
        let mut restriction: Option<Box<spellwake_engine::mana::ManaRestriction>> = None;
        if let Some(v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::ManaRule(v2::ManaRuleKind::SpendRestriction(sr)),
            ..
        }) = effects.get(i + 1)
            && sr.only_for
            && sr.cast_from_zone.is_none()
            && let Some(sf) = &sr.spell_filter
            && sf.any_spell
            && sf.any_types.is_empty()
            && sf.all_types.is_empty()
            && sf.forbidden_types.is_empty()
            && sf.subtypes.is_empty()
        {
            let mut pred = spellwake_engine::mana::ManaSpendPredicate::default();
            pred.spell_clauses
                .push(spellwake_engine::mana::SpellManaClause::default());
            pred.canonicalize();
            restriction = Some(Box::new(
                spellwake_engine::mana::ManaRestriction::Predicate(pred),
            ));
            next_i = i + 2;
        }
        let ef = filter::lower_object_filter(filter, ctx)?;
        let dur = atoms::lower_duration_with_ctx(dur_v2, ctx)?;
        let ps = atoms::lower_player_ref(player, acc, ctx)?;
        let static_rule = StaticContinuousAbility::CastPermission {
            id: ctx.alloc_static_id(),
            permission: spellwake_engine::characteristics::CastPermissionRule::TapFilterForMana {
                filter: Box::new(ef),
                restriction,
            },
        };
        let spec = ApplyContinuousSpec::temporary_rule(
            TemporaryRuleKind::temporary_static(static_rule),
            dur,
        );
        let _ = ps;
        acc.push(Instruction::ApplyContinuous(Box::new(spec)));
        return Ok(Some(next_i));
    }

    Ok(None)
}

#[inline(never)]
pub(super) fn lower_exchange_stat(
    subject1: &v2::SubjectRef,
    stat1: spellwake_oracle_compiler::ast::StatKind,
    subject2: &v2::SubjectRef,
    stat2: spellwake_oracle_compiler::ast::StatKind,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let stat_is_toughness = |s: spellwake_oracle_compiler::ast::StatKind| match s {
        spellwake_oracle_compiler::ast::StatKind::Power => Ok(false),
        spellwake_oracle_compiler::ast::StatKind::Toughness => Ok(true),
        _ => Err(LoweringError::Unsupported("v2:effect-exchange-stat")),
    };
    let first_toughness = stat_is_toughness(stat1)?;
    let second_toughness = stat_is_toughness(stat2)?;
    let eng_dur = atoms::lower_duration(duration)?;

    let resolve_subj = |subj: &v2::SubjectRef,
                        acc: &mut BodyAcc,
                        ctx: &mut LowerCtx<'_>|
     -> LowerResult<ObjectQuery> {
        match subj {
            v2::SubjectRef::SelfObject => Ok(ObjectQuery::Source),
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
                if ctx.self_antecedent || (!ctx.has_object_target && !acc.target_set) =>
            {
                Ok(ObjectQuery::Source)
            }
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
                if acc.target_set && atoms::target_is_object_like(&acc.target) =>
            {
                Ok(ObjectQuery::Targets)
            }
            v2::SubjectRef::TargetObject { .. } => {
                let (bt, tc) = atoms::lower_subject_to_target(subj, ctx)?;
                acc.register_target(bt, tc)?;
                ctx.has_object_target = true;
                Ok(ObjectQuery::Targets)
            }
            _ => Err(LoweringError::Unsupported("v2:effect-exchange-stat")),
        }
    };

    let q1 = resolve_subj(subject1, acc, ctx)?;
    let q2 = resolve_subj(subject2, acc, ctx)?;
    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::exchange_stat(q1, q2, first_toughness, second_toughness, eng_dur),
    )));
    Ok(())
}

#[inline(never)]
pub(super) fn lower_exchange_text_box(
    subject1: &v2::SubjectRef,
    subject2: Option<&v2::SubjectRef>,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let eng_dur = atoms::lower_duration_with_ctx(duration, ctx)?;

    let resolve_subj = |subj: &v2::SubjectRef,
                        acc: &mut BodyAcc,
                        ctx: &mut LowerCtx<'_>|
     -> LowerResult<ObjectQuery> {
        match subj {
            v2::SubjectRef::SelfObject => Ok(ObjectQuery::Source),
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                | v2::AnaphoraRef::ThoseCreatures
                | v2::AnaphoraRef::ThosePermanents
                | v2::AnaphoraRef::Them,
            ) if acc.target_set && atoms::target_is_object_like(&acc.target) => {
                Ok(ObjectQuery::Targets)
            }
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
                if ctx.self_antecedent || (!ctx.has_object_target && !acc.target_set) =>
            {
                Ok(ObjectQuery::Source)
            }
            v2::SubjectRef::TargetObject { .. } => {
                let (bt, tc) = atoms::lower_subject_to_target(subj, ctx)?;
                acc.register_target(bt, tc)?;
                ctx.has_object_target = true;
                Ok(ObjectQuery::Targets)
            }
            v2::SubjectRef::Group(filter) => {
                let ef = filter::lower_object_filter(filter, ctx)?;
                let slot = ctx.alloc_binding()?;
                let mut prompt = spellwake_engine::toolbox::PromptChoiceSpec::choose_value(
                    ResolvingPlayer::Controller,
                    spellwake_engine::toolbox::PromptDomain::Objects {
                        query: ObjectQuery::zone(QueryZone::Battlefield, ef),
                        min: Box::new(EngineValueExpr::literal(1)),
                        max: Box::new(EngineValueExpr::literal(1)),
                        constraint: None,
                        max_total_power: None,
                        min_total_power: None,
                        hidden: false,
                        append_bindings: false,
                    },
                );
                prompt.bind_to = slot;
                acc.push(Instruction::PromptChoice(Box::new(prompt)));
                Ok(ObjectQuery::Bound(slot))
            }
            _ => Err(LoweringError::Unsupported("v2:effect-exchange-text-box")),
        }
    };

    let q1 = resolve_subj(subject1, acc, ctx)?;
    let q2 = match subject2 {
        Some(s2) => Some(resolve_subj(s2, acc, ctx)?),
        None => None,
    };
    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::exchange_text_box(q1, q2, eng_dur),
    )));
    Ok(())
}

pub(super) fn lower_activate_loyalty_twice(
    subject: Option<&v2::SubjectRef>,
    additional: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx,
) -> Result<(), LoweringError> {
    let self_only = match subject {
        None => Some(false),
        Some(v2::SubjectRef::SelfObject) => Some(true),
        Some(v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f))
            if f.all_types.union(f.any_types) == ast::CardTypeMask::PLANESWALKER
                && matches!(f.controller, None | Some(ast::ControllerRelation::You))
                && f.owner.is_none()
                && f.forbidden_types.is_empty()
                && f.subtypes.is_empty()
                && f.forbidden_subtypes.is_empty()
                && f.predicates.is_empty()
                && f.flags.is_empty()
                && f.zones.is_empty() =>
        {
            Some(false)
        }
        _ => None,
    };
    let Some(self_only) = self_only else {
        return Err(LoweringError::Unsupported(
            "v2:effect-activate-loyalty-twice-scoped-subject",
        ));
    };
    if additional {
        let op = if self_only {
            spellwake_engine::toolbox::TurnFlowOp::AdditionalLoyaltyActivationForSource
        } else {
            spellwake_engine::toolbox::TurnFlowOp::AdditionalLoyaltyActivation
        };
        for _ in 0..2 {
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EnginePlayerMutation::TurnFlow(op.clone()),
            ))));
        }
    } else {
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::temporary_static(StaticContinuousAbility::Modifier {
                    id: ctx.alloc_static_id(),
                    rule: StaticModifierRule::TwiceLoyaltyPerTurn {
                        self_only,
                        boast_selector: None,
                    },
                }),
                ResolvedDuration::UntilEndOfTurn,
            ),
        )));
    }
    Ok(())
}

pub(super) fn is_graveyard_to_exile_replacement(repl: &v2::Replacement) -> bool {
    match repl {
        v2::Replacement::EventInstead { event, instead } => {
            // Only fuse spell-scoped "if that spell / a spell cast this way would be put into
            // a graveyard, exile it instead" onto the preceding cast permission. Broad turn-wide
            // graveyard replacements like "If a card would be put into your graveyard from
            // anywhere this turn, exile that card instead" (Yawgmoth's Will / Gaea's Will) must
            // remain standalone turn-scoped zone replacements.
            let is_scoped_cast_gy_event = match event {
                v2::TriggerEvent::ZoneChange {
                    subject,
                    to: Some(v2::ZoneKind::Graveyard),
                    ..
                }
                | v2::TriggerEvent::Dies { subject } => {
                    matches!(
                        subject,
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThatSpell
                                | v2::AnaphoraRef::ThatCard
                                | v2::AnaphoraRef::ThatObject
                                | v2::AnaphoraRef::TheCopy
                        )
                    ) || matches!(
                        subject,
                        v2::SubjectRef::Group(f) | v2::SubjectRef::All(f)
                            if (f.any_spell || !(f.any_types.is_empty() && f.all_types.is_empty()))
                                && f.predicates.iter().any(|p| {
                                    matches!(
                                        p,
                                        v2::FilterPredicate::FromOutsideHand
                                            | v2::FilterPredicate::AffectedByPriorAction(
                                                v2::PriorActionKind::CastThisWay
                                            )
                                    )
                                })
                    )
                }
                _ => false,
            };
            is_scoped_cast_gy_event
                && matches!(
                    instead.as_slice(),
                    [v2::Effect::ZoneOp {
                        op: v2::ZoneOpKind::Exile { .. },
                        ..
                    }]
                )
        }
        v2::Replacement::Rule(v2::ReplacementRuleKind::CastSpellGraveyardExileInstead) => true,
        _ => false,
    }
}

pub(super) fn set_last_immediate_cast_exile_on_graveyard(instructions: &mut [Instruction]) -> bool {
    let mut updated = false;
    for ins in instructions.iter_mut().rev() {
        let hit = match ins {
            Instruction::StackOp(spec) => {
                if let StackOpKind::ImmediateCast(imm) = &mut spec.op {
                    imm.exile_if_would_go_to_graveyard = true;
                    true
                } else {
                    false
                }
            }
            Instruction::ApplyContinuous(spec) => match &mut spec.payload {
                ContinuousPayload::PlayPermission {
                    exile_if_would_go_to_graveyard,
                    ..
                } => {
                    *exile_if_would_go_to_graveyard = true;
                    true
                }
                ContinuousPayload::TemporaryRule(rule) => match rule.as_mut() {
                    TemporaryRuleKind::ZoneCastPermission {
                        exile_if_would_go_to_graveyard,
                        ..
                    } => {
                        *exile_if_would_go_to_graveyard = true;
                        true
                    }
                    TemporaryRuleKind::TemporaryStatic { ability, .. } => {
                        if let spellwake_engine::characteristics::StaticContinuousAbility::CastPermission {
                            permission:
                                spellwake_engine::characteristics::CastPermissionRule::ZoneCastExt(
                                    zspec,
                                ),
                            ..
                        } = ability.as_mut()
                        {
                            zspec.exile_on_gy = true;
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                },
                _ => false,
            },
            Instruction::EmitReflexiveTrigger { body }
            | Instruction::ForEach { body, .. }
            | Instruction::ForEachPlayerQuery { body, .. }
            | Instruction::FixedTargetClause(body)
            | Instruction::ScheduleDelayedEventTrigger { body, .. }
            | Instruction::ScheduleDelayedStepTrigger { body, .. } => {
                set_last_immediate_cast_exile_on_graveyard(&mut body.instructions)
            }
            Instruction::RepeatLoop(loop_spec) => {
                set_last_immediate_cast_exile_on_graveyard(&mut loop_spec.body.instructions)
            }
            _ => false,
        };
        if hit {
            updated = true;
        } else if updated {
            break;
        }
    }
    updated
}

fn rewrite_offer_actor_ref(p: v2::PlayerRef, offer_actor: v2::PlayerRef) -> v2::PlayerRef {
    if p == offer_actor || p == v2::PlayerRef::You {
        v2::PlayerRef::ThatPlayer
    } else {
        p
    }
}

fn rewrite_offer_zone_owner(owner: v2::ZoneOwner) -> v2::ZoneOwner {
    match owner {
        v2::ZoneOwner::You | v2::ZoneOwner::Any => v2::ZoneOwner::ThatPlayer,
        other => other,
    }
}

fn rewrite_offer_subject_ref(subj: &v2::SubjectRef, offer_actor: v2::PlayerRef) -> v2::SubjectRef {
    match subj {
        v2::SubjectRef::Player(p) if *p == offer_actor => {
            v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them) => {
            v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
        }
        v2::SubjectRef::HandOf(p) if *p == offer_actor || *p == v2::PlayerRef::You => {
            v2::SubjectRef::HandOf(v2::PlayerRef::ThatPlayer)
        }
        other => other.clone(),
    }
}

fn rewrite_offer_value_expr(expr: &v2::ValueExpr, offer_actor: v2::PlayerRef) -> v2::ValueExpr {
    match expr {
        v2::ValueExpr::PlayerStat { player, stat } => v2::ValueExpr::PlayerStat {
            player: rewrite_offer_actor_ref(*player, offer_actor),
            stat: *stat,
        },
        v2::ValueExpr::StartingLifeTotal(player) => {
            v2::ValueExpr::StartingLifeTotal(rewrite_offer_actor_ref(*player, offer_actor))
        }
        v2::ValueExpr::HalfStartingLifeTotal { player, rounding } => {
            v2::ValueExpr::HalfStartingLifeTotal {
                player: rewrite_offer_actor_ref(*player, offer_actor),
                rounding: *rounding,
            }
        }
        v2::ValueExpr::Add(a, b) => v2::ValueExpr::Add(
            Box::new(rewrite_offer_value_expr(a, offer_actor)),
            Box::new(rewrite_offer_value_expr(b, offer_actor)),
        ),
        v2::ValueExpr::Sub(a, b) => v2::ValueExpr::Sub(
            Box::new(rewrite_offer_value_expr(a, offer_actor)),
            Box::new(rewrite_offer_value_expr(b, offer_actor)),
        ),
        v2::ValueExpr::Mul(a, b) => v2::ValueExpr::Mul(
            Box::new(rewrite_offer_value_expr(a, offer_actor)),
            Box::new(rewrite_offer_value_expr(b, offer_actor)),
        ),
        v2::ValueExpr::Div {
            expr,
            denom,
            rounding,
        } => v2::ValueExpr::Div {
            expr: Box::new(rewrite_offer_value_expr(expr, offer_actor)),
            denom: *denom,
            rounding: *rounding,
        },
        v2::ValueExpr::DifferenceBetween(a, b) => v2::ValueExpr::DifferenceBetween(
            Box::new(rewrite_offer_value_expr(a, offer_actor)),
            Box::new(rewrite_offer_value_expr(b, offer_actor)),
        ),
        other => other.clone(),
    }
}

fn rewrite_offer_cost(cost: &v2::Cost, offer_actor: v2::PlayerRef) -> v2::Cost {
    match cost {
        v2::Cost::PayLife(val) => v2::Cost::PayLife(rewrite_offer_value_expr(val, offer_actor)),
        v2::Cost::PayEnergy(val) => v2::Cost::PayEnergy(rewrite_offer_value_expr(val, offer_actor)),
        v2::Cost::Mill(val) => v2::Cost::Mill(rewrite_offer_value_expr(val, offer_actor)),
        other => other.clone(),
    }
}

/// CR 702.21a: In a Ward keyword cost (`Ward—<cost>`), second-person pronouns (`you`/`your`)
/// refer to the player paying the Ward cost (`ThatPlayer` / `UniqueRelatedPlayer`), distinct
/// from CR 109.5 controller pronouns in ordinary offer-cost effects.
fn rewrite_ward_controller_rel(rel: ast::ControllerRelation) -> ast::ControllerRelation {
    match rel {
        ast::ControllerRelation::You => ast::ControllerRelation::ThatPlayer,
        ast::ControllerRelation::OwnerYou => ast::ControllerRelation::OwnerThatPlayer,
        other => other,
    }
}

fn rewrite_ward_player_ref(player: v2::PlayerRef) -> v2::PlayerRef {
    match player {
        v2::PlayerRef::You => v2::PlayerRef::ThatPlayer,
        other => other,
    }
}

fn rewrite_ward_zone_owner(owner: v2::ZoneOwner) -> v2::ZoneOwner {
    match owner {
        v2::ZoneOwner::You | v2::ZoneOwner::Default => v2::ZoneOwner::ThatPlayer,
        other => other,
    }
}

fn rewrite_ward_zone_ref(mut zone: v2::ZoneRef) -> v2::ZoneRef {
    zone.owner = rewrite_ward_zone_owner(zone.owner);
    zone
}

fn rewrite_ward_zone_dest(dest: &v2::ZoneDest) -> v2::ZoneDest {
    v2::ZoneDest {
        zone: dest.zone,
        owner: rewrite_ward_zone_owner(dest.owner),
        library_position: dest.library_position,
        library_order: dest.library_order,
        under_control: dest.under_control.map(rewrite_ward_zone_owner),
    }
}

fn rewrite_ward_count_spec(spec: &v2::CountSpec) -> v2::CountSpec {
    v2::CountSpec {
        count: rewrite_ward_value_expr(&spec.count),
        up_to: spec.up_to,
        any_number: spec.any_number,
    }
}

fn rewrite_ward_condition_expr(cond: &v2::ConditionExpr) -> v2::ConditionExpr {
    match cond {
        v2::ConditionExpr::Compare { lhs, op, rhs } => v2::ConditionExpr::Compare {
            lhs: Box::new(rewrite_ward_value_expr(lhs)),
            op: *op,
            rhs: Box::new(rewrite_ward_value_expr(rhs)),
        },
        v2::ConditionExpr::Controls {
            player,
            filter,
            min_count,
        } => v2::ConditionExpr::Controls {
            player: rewrite_ward_player_ref(*player),
            filter: Box::new(rewrite_ward_object_filter(filter)),
            min_count: *min_count,
        },
        v2::ConditionExpr::ControlsSubject { player, subject } => {
            v2::ConditionExpr::ControlsSubject {
                player: rewrite_ward_player_ref(*player),
                subject: Box::new(rewrite_ward_subject_ref(subject)),
            }
        }
        v2::ConditionExpr::ControlsMoreThan {
            player,
            other,
            filter,
        } => v2::ConditionExpr::ControlsMoreThan {
            player: rewrite_ward_player_ref(*player),
            other: rewrite_ward_player_ref(*other),
            filter: Box::new(rewrite_ward_object_filter(filter)),
        },
        v2::ConditionExpr::HasKeyword { subject, keyword } => v2::ConditionExpr::HasKeyword {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            keyword: *keyword,
        },
        v2::ConditionExpr::SubjectState { subject, state } => v2::ConditionExpr::SubjectState {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            state: *state,
        },
        v2::ConditionExpr::SubjectMatches { subject, filter } => {
            v2::ConditionExpr::SubjectMatches {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
                filter: Box::new(rewrite_ward_object_filter(filter)),
            }
        }
        v2::ConditionExpr::SubjectCombatWith { subject, other } => {
            v2::ConditionExpr::SubjectCombatWith {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
                other: Box::new(rewrite_ward_object_filter(other)),
            }
        }
        v2::ConditionExpr::SubjectAttachedTo { subject, target } => {
            v2::ConditionExpr::SubjectAttachedTo {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
                target: Box::new(rewrite_ward_object_filter(target)),
            }
        }
        v2::ConditionExpr::AttachedCount {
            subject,
            filter,
            min_count,
        } => v2::ConditionExpr::AttachedCount {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            filter: Box::new(rewrite_ward_object_filter(filter)),
            min_count: *min_count,
        },
        v2::ConditionExpr::SharesTypeWith {
            subject,
            other,
            kind,
        } => v2::ConditionExpr::SharesTypeWith {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            other: Box::new(rewrite_ward_subject_ref(other)),
            kind: *kind,
        },
        v2::ConditionExpr::HasGreaterStatThan {
            subject,
            other,
            stat,
        } => v2::ConditionExpr::HasGreaterStatThan {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            other: Box::new(rewrite_ward_subject_ref(other)),
            stat: *stat,
        },
        v2::ConditionExpr::TargetsFilter { subject, filter } => v2::ConditionExpr::TargetsFilter {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            filter: Box::new(rewrite_ward_object_filter(filter)),
        },
        v2::ConditionExpr::ManaCostContains { subject, symbol } => {
            v2::ConditionExpr::ManaCostContains {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
                symbol: symbol.clone(),
            }
        }
        v2::ConditionExpr::InZone { subject, zone } => v2::ConditionExpr::InZone {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            zone: rewrite_ward_zone_ref(*zone),
        },
        v2::ConditionExpr::CastFromZone { subject, zone } => v2::ConditionExpr::CastFromZone {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            zone: rewrite_ward_zone_ref(*zone),
        },
        v2::ConditionExpr::ZoneHasCount {
            filter,
            zone,
            min_count,
        } => v2::ConditionExpr::ZoneHasCount {
            filter: Box::new(rewrite_ward_object_filter(filter)),
            zone: rewrite_ward_zone_ref(*zone),
            min_count: *min_count,
        },
        v2::ConditionExpr::TopCardMatches { zone, filter } => v2::ConditionExpr::TopCardMatches {
            zone: rewrite_ward_zone_ref(*zone),
            filter: Box::new(rewrite_ward_object_filter(filter)),
        },
        v2::ConditionExpr::ZoneMetric {
            zone,
            kind,
            min_count,
        } => v2::ConditionExpr::ZoneMetric {
            zone: rewrite_ward_zone_ref(*zone),
            kind: *kind,
            min_count: *min_count,
        },
        v2::ConditionExpr::PlayerTurnEvent {
            player,
            event,
            filter,
            min_count,
        } => v2::ConditionExpr::PlayerTurnEvent {
            player: rewrite_ward_player_ref(*player),
            event: *event,
            filter: filter
                .as_ref()
                .map(|f| Box::new(rewrite_ward_object_filter(f))),
            min_count: *min_count,
        },
        v2::ConditionExpr::PlayerHasCounters {
            player,
            kind,
            min_count,
        } => v2::ConditionExpr::PlayerHasCounters {
            player: rewrite_ward_player_ref(*player),
            kind: kind.clone(),
            min_count: *min_count,
        },
        v2::ConditionExpr::PermanentEnteredThisTurn {
            filter,
            controller,
            min_count,
        } => v2::ConditionExpr::PermanentEnteredThisTurn {
            filter: Box::new(rewrite_ward_object_filter(filter)),
            controller: rewrite_ward_player_ref(*controller),
            min_count: *min_count,
        },
        v2::ConditionExpr::SacrificedPermanentThisTurn { player, filter } => {
            v2::ConditionExpr::SacrificedPermanentThisTurn {
                player: rewrite_ward_player_ref(*player),
                filter: Box::new(rewrite_ward_object_filter(filter)),
            }
        }
        v2::ConditionExpr::PriorActionMatched { action, filter } => {
            v2::ConditionExpr::PriorActionMatched {
                action: *action,
                filter: Box::new(rewrite_ward_object_filter(filter)),
            }
        }
        v2::ConditionExpr::PlayerCheck { player, kind } => v2::ConditionExpr::PlayerCheck {
            player: rewrite_ward_player_ref(*player),
            kind: *kind,
        },
        v2::ConditionExpr::SubjectCheck { subject, kind } => v2::ConditionExpr::SubjectCheck {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            kind: kind.clone(),
        },
        v2::ConditionExpr::FilterCheck {
            filter,
            kind,
            value,
        } => v2::ConditionExpr::FilterCheck {
            filter: Box::new(rewrite_ward_object_filter(filter)),
            kind: *kind,
            value: *value,
        },
        v2::ConditionExpr::Not(inner) => {
            v2::ConditionExpr::Not(Box::new(rewrite_ward_condition_expr(inner)))
        }
        v2::ConditionExpr::And(a, b) => v2::ConditionExpr::And(
            Box::new(rewrite_ward_condition_expr(a)),
            Box::new(rewrite_ward_condition_expr(b)),
        ),
        v2::ConditionExpr::Or(a, b) => v2::ConditionExpr::Or(
            Box::new(rewrite_ward_condition_expr(a)),
            Box::new(rewrite_ward_condition_expr(b)),
        ),
        v2::ConditionExpr::ValueParity { expr, odd } => v2::ConditionExpr::ValueParity {
            expr: Box::new(rewrite_ward_value_expr(expr)),
            odd: *odd,
        },
        v2::ConditionExpr::ValueIsPrime(expr) => {
            v2::ConditionExpr::ValueIsPrime(Box::new(rewrite_ward_value_expr(expr)))
        }
        v2::ConditionExpr::RingTemptedAtLeast { player, min_count } => {
            v2::ConditionExpr::RingTemptedAtLeast {
                player: rewrite_ward_player_ref(*player),
                min_count: *min_count,
            }
        }
        v2::ConditionExpr::PlayerChoseOption {
            player,
            option_name,
        } => v2::ConditionExpr::PlayerChoseOption {
            player: rewrite_ward_player_ref(*player),
            option_name: option_name.clone(),
        },
        v2::ConditionExpr::PlayerPaysCost {
            player,
            cost,
            scale,
        } => v2::ConditionExpr::PlayerPaysCost {
            player: rewrite_ward_player_ref(*player),
            cost: Box::new(rewrite_ward_cost(cost)),
            scale: scale.as_ref().map(|v| Box::new(rewrite_ward_value_expr(v))),
        },
        v2::ConditionExpr::SourcesDealtDamageThisTurn {
            controller,
            min_count,
        } => v2::ConditionExpr::SourcesDealtDamageThisTurn {
            controller: rewrite_ward_player_ref(*controller),
            min_count: *min_count,
        },
        v2::ConditionExpr::CardsPutIntoGraveyardsThisTurn { filter, min_count } => {
            v2::ConditionExpr::CardsPutIntoGraveyardsThisTurn {
                filter: Box::new(rewrite_ward_object_filter(filter)),
                min_count: *min_count,
            }
        }
        v2::ConditionExpr::AttackedWithFilterThisTurn {
            player,
            filter,
            min_count,
        } => v2::ConditionExpr::AttackedWithFilterThisTurn {
            player: rewrite_ward_player_ref(*player),
            filter: Box::new(rewrite_ward_object_filter(filter)),
            min_count: *min_count,
        },
        v2::ConditionExpr::CardsLeftGraveyardThisTurn { player, min_count } => {
            v2::ConditionExpr::CardsLeftGraveyardThisTurn {
                player: rewrite_ward_player_ref(*player),
                min_count: *min_count,
            }
        }
        v2::ConditionExpr::SacrificedCountThisTurn {
            player,
            filter,
            min_count,
        } => v2::ConditionExpr::SacrificedCountThisTurn {
            player: rewrite_ward_player_ref(*player),
            filter: Box::new(rewrite_ward_object_filter(filter)),
            min_count: *min_count,
        },
        v2::ConditionExpr::BothFiltersAttackedThisCombat(a, b) => {
            v2::ConditionExpr::BothFiltersAttackedThisCombat(
                Box::new(rewrite_ward_object_filter(a)),
                Box::new(rewrite_ward_object_filter(b)),
            )
        }
        v2::ConditionExpr::DealtDamageByAnyOf {
            target,
            source,
            combat_only,
        } => v2::ConditionExpr::DealtDamageByAnyOf {
            target: Box::new(rewrite_ward_subject_ref(target)),
            source: Box::new(rewrite_ward_object_filter(source)),
            combat_only: *combat_only,
        },
        v2::ConditionExpr::CardsPutIntoGraveyardExcludingBattlefield {
            filter,
            zone,
            min_count,
        } => v2::ConditionExpr::CardsPutIntoGraveyardExcludingBattlefield {
            filter: Box::new(rewrite_ward_object_filter(filter)),
            zone: rewrite_ward_zone_ref(*zone),
            min_count: *min_count,
        },
        v2::ConditionExpr::DidntDiscardCountThisWay {
            player,
            filter,
            op,
            count,
        } => v2::ConditionExpr::DidntDiscardCountThisWay {
            player: rewrite_ward_player_ref(*player),
            filter: Box::new(rewrite_ward_object_filter(filter)),
            op: *op,
            count: *count,
        },
        v2::ConditionExpr::SubjectEntersThisWay(flt) => {
            v2::ConditionExpr::SubjectEntersThisWay(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ConditionExpr::CastSpellOrPutPermanentLastTurn {
            player,
            spell_filter,
            permanent_filter,
        } => v2::ConditionExpr::CastSpellOrPutPermanentLastTurn {
            player: rewrite_ward_player_ref(*player),
            spell_filter: Box::new(rewrite_ward_object_filter(spell_filter)),
            permanent_filter: Box::new(rewrite_ward_object_filter(permanent_filter)),
        },
        v2::ConditionExpr::HasNegativePower(s) => {
            v2::ConditionExpr::HasNegativePower(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::ConditionExpr::MostCommonColorMatches { filter, tied_ok } => {
            v2::ConditionExpr::MostCommonColorMatches {
                filter: Box::new(rewrite_ward_object_filter(filter)),
                tied_ok: *tied_ok,
            }
        }
        v2::ConditionExpr::CounterPutOnPermanentThisTurn { kind, subject } => {
            v2::ConditionExpr::CounterPutOnPermanentThisTurn {
                kind: kind.clone(),
                subject: Box::new(rewrite_ward_subject_ref(subject)),
            }
        }
        v2::ConditionExpr::CounterRemovedThisTurn { kind, subject } => {
            v2::ConditionExpr::CounterRemovedThisTurn {
                kind: kind.clone(),
                subject: Box::new(rewrite_ward_subject_ref(subject)),
            }
        }
        v2::ConditionExpr::DealtNoncombatDamageThisTurn(s) => {
            v2::ConditionExpr::DealtNoncombatDamageThisTurn(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::ConditionExpr::DieRollExtremeResult {
            player,
            highest,
            tied_ok,
        } => v2::ConditionExpr::DieRollExtremeResult {
            player: rewrite_ward_player_ref(*player),
            highest: *highest,
            tied_ok: *tied_ok,
        },
        v2::ConditionExpr::UnlockedDoorsAtLeast {
            player,
            min_count,
            different_names,
        } => v2::ConditionExpr::UnlockedDoorsAtLeast {
            player: rewrite_ward_player_ref(*player),
            min_count: *min_count,
            different_names: *different_names,
        },
        v2::ConditionExpr::PermanentDestroyedByControllerThisTurn { filter, by } => {
            v2::ConditionExpr::PermanentDestroyedByControllerThisTurn {
                filter: Box::new(rewrite_ward_object_filter(filter)),
                by: rewrite_ward_player_ref(*by),
            }
        }
        v2::ConditionExpr::ReturnedToHandFromBattlefieldThisTurn { filter, hand_owner } => {
            v2::ConditionExpr::ReturnedToHandFromBattlefieldThisTurn {
                filter: Box::new(rewrite_ward_object_filter(filter)),
                hand_owner: rewrite_ward_zone_owner(*hand_owner),
            }
        }
        v2::ConditionExpr::DealtDamageByFilterCountThisTurn { filter, min_count } => {
            v2::ConditionExpr::DealtDamageByFilterCountThisTurn {
                filter: Box::new(rewrite_ward_object_filter(filter)),
                min_count: *min_count,
            }
        }
        v2::ConditionExpr::AttackedWithExactlyOneOther {
            filter,
            this_combat,
        } => v2::ConditionExpr::AttackedWithExactlyOneOther {
            filter: Box::new(rewrite_ward_object_filter(filter)),
            this_combat: *this_combat,
        },
        v2::ConditionExpr::EnteredUnderYourControlLastTurn(flt) => {
            v2::ConditionExpr::EnteredUnderYourControlLastTurn(Box::new(
                rewrite_ward_object_filter(flt),
            ))
        }
        v2::ConditionExpr::PutCountersOnObjectsThisWay {
            player,
            kind,
            filter,
            op,
            count,
        } => v2::ConditionExpr::PutCountersOnObjectsThisWay {
            player: rewrite_ward_player_ref(*player),
            kind: kind.clone(),
            filter: Box::new(rewrite_ward_object_filter(filter)),
            op: *op,
            count: *count,
        },
        v2::ConditionExpr::PutCountersCountThisWay {
            player,
            kind,
            filter,
            op,
            count,
        } => v2::ConditionExpr::PutCountersCountThisWay {
            player: rewrite_ward_player_ref(*player),
            kind: kind.clone(),
            filter: Box::new(rewrite_ward_object_filter(filter)),
            op: *op,
            count: *count,
        },
        v2::ConditionExpr::PutObjectsIntoZoneThisWay {
            player,
            filter,
            dest,
            tapped,
            op,
            count,
        } => v2::ConditionExpr::PutObjectsIntoZoneThisWay {
            player: rewrite_ward_player_ref(*player),
            filter: Box::new(rewrite_ward_object_filter(filter)),
            dest: *dest,
            tapped: *tapped,
            op: *op,
            count: *count,
        },
        v2::ConditionExpr::OwnsSubject(s) => {
            v2::ConditionExpr::OwnsSubject(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::ConditionExpr::FirstLandPlayedFilterThisTurn(flt) => {
            v2::ConditionExpr::FirstLandPlayedFilterThisTurn(Box::new(rewrite_ward_object_filter(
                flt,
            )))
        }
        v2::ConditionExpr::SacrificedFilterToActivate(flt) => {
            v2::ConditionExpr::SacrificedFilterToActivate(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ConditionExpr::OpponentsOfPlayerDealtDamageThisTurn { player, none } => {
            v2::ConditionExpr::OpponentsOfPlayerDealtDamageThisTurn {
                player: rewrite_ward_player_ref(*player),
                none: *none,
            }
        }
        v2::ConditionExpr::PlayerPutCardIntoZoneThisWay {
            player,
            subject,
            dest,
        } => v2::ConditionExpr::PlayerPutCardIntoZoneThisWay {
            player: rewrite_ward_player_ref(*player),
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            dest: rewrite_ward_zone_dest(dest),
        },
        v2::ConditionExpr::RolledExactValueCount {
            player,
            value,
            exact_count,
        } => v2::ConditionExpr::RolledExactValueCount {
            player: rewrite_ward_player_ref(*player),
            value: *value,
            exact_count: *exact_count,
        },
        v2::ConditionExpr::PlayerCycledThisTurn { player, min_count } => {
            v2::ConditionExpr::PlayerCycledThisTurn {
                player: rewrite_ward_player_ref(*player),
                min_count: *min_count,
            }
        }
        v2::ConditionExpr::PlayerRemovedLoyaltyCountersToActivate { player, min_count } => {
            v2::ConditionExpr::PlayerRemovedLoyaltyCountersToActivate {
                player: rewrite_ward_player_ref(*player),
                min_count: *min_count,
            }
        }
        v2::ConditionExpr::SourcesDealtNoncombatDamageThisTurn { filter, min_damage } => {
            v2::ConditionExpr::SourcesDealtNoncombatDamageThisTurn {
                filter: Box::new(rewrite_ward_object_filter(filter)),
                min_damage: *min_damage,
            }
        }
        v2::ConditionExpr::SubjectHasAnotherActivatedAbility(s) => {
            v2::ConditionExpr::SubjectHasAnotherActivatedAbility(Box::new(
                rewrite_ward_subject_ref(s),
            ))
        }
        v2::ConditionExpr::CreatureLeftBattlefieldUnderControlThisTurn(p) => {
            v2::ConditionExpr::CreatureLeftBattlefieldUnderControlThisTurn(rewrite_ward_player_ref(
                *p,
            ))
        }
        v2::ConditionExpr::PlayerWasDealtCombatDamageThisTurn { player, min_damage } => {
            v2::ConditionExpr::PlayerWasDealtCombatDamageThisTurn {
                player: rewrite_ward_player_ref(*player),
                min_damage: *min_damage,
            }
        }
        v2::ConditionExpr::AnySubjectStatEqualsChosenNumber {
            subjects,
            power,
            toughness,
        } => v2::ConditionExpr::AnySubjectStatEqualsChosenNumber {
            subjects: Box::new(rewrite_ward_subject_ref(subjects)),
            power: *power,
            toughness: *toughness,
        },
        v2::ConditionExpr::BlockingComposition {
            target,
            required,
            forbidden,
        } => v2::ConditionExpr::BlockingComposition {
            target: Box::new(rewrite_ward_subject_ref(target)),
            required: Box::new(rewrite_ward_object_filter(required)),
            forbidden: Box::new(rewrite_ward_object_filter(forbidden)),
        },
        v2::ConditionExpr::EachCouldExchangeBlockers {
            subject,
            as_attackers,
        } => v2::ConditionExpr::EachCouldExchangeBlockers {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            as_attackers: *as_attackers,
        },
        v2::ConditionExpr::SubjectAttackingOrBlockingAlone(s) => {
            v2::ConditionExpr::SubjectAttackingOrBlockingAlone(Box::new(rewrite_ward_subject_ref(
                s,
            )))
        }
        v2::ConditionExpr::EntersAsFilter(flt) => {
            v2::ConditionExpr::EntersAsFilter(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ConditionExpr::SubjectBlockedOrBeenBlockedSinceLastUpkeep(s) => {
            v2::ConditionExpr::SubjectBlockedOrBeenBlockedSinceLastUpkeep(Box::new(
                rewrite_ward_subject_ref(s),
            ))
        }
        v2::ConditionExpr::SubjectExploited(a, b) => v2::ConditionExpr::SubjectExploited(
            Box::new(rewrite_ward_subject_ref(a)),
            Box::new(rewrite_ward_subject_ref(b)),
        ),
        v2::ConditionExpr::SubjectRegeneratedThisTurn(s) => {
            v2::ConditionExpr::SubjectRegeneratedThisTurn(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::ConditionExpr::SubjectHasMinColoredManaSymbols { subject, min_count } => {
            v2::ConditionExpr::SubjectHasMinColoredManaSymbols {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
                min_count: *min_count,
            }
        }
        v2::ConditionExpr::SubjectAndOthersAttackedThisCombat {
            subject,
            min_others,
        } => v2::ConditionExpr::SubjectAndOthersAttackedThisCombat {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            min_others: *min_others,
        },
        v2::ConditionExpr::LibraryContainsExactChosenCount { player, filter } => {
            v2::ConditionExpr::LibraryContainsExactChosenCount {
                player: rewrite_ward_player_ref(*player),
                filter: Box::new(rewrite_ward_object_filter(filter)),
            }
        }
        v2::ConditionExpr::PlayerPaidOnlyCost { player, cost } => {
            v2::ConditionExpr::PlayerPaidOnlyCost {
                player: rewrite_ward_player_ref(*player),
                cost: Box::new(rewrite_ward_cost(cost)),
            }
        }
        v2::ConditionExpr::SubjectUnattachedFrom(flt) => {
            v2::ConditionExpr::SubjectUnattachedFrom(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ConditionExpr::SubjectHadFilter(s, flt) => v2::ConditionExpr::SubjectHadFilter(
            Box::new(rewrite_ward_subject_ref(s)),
            Box::new(rewrite_ward_object_filter(flt)),
        ),
        v2::ConditionExpr::SubjectIsOnlyControllerChosenColor(s) => {
            v2::ConditionExpr::SubjectIsOnlyControllerChosenColor(Box::new(
                rewrite_ward_subject_ref(s),
            ))
        }
        v2::ConditionExpr::PlayerGuessedForCardsNamed { player, name } => {
            v2::ConditionExpr::PlayerGuessedForCardsNamed {
                player: rewrite_ward_player_ref(*player),
                name: name.clone(),
            }
        }
        v2::ConditionExpr::RemovedFromDraftWithCardsNamed {
            player,
            name,
            filter,
        } => v2::ConditionExpr::RemovedFromDraftWithCardsNamed {
            player: rewrite_ward_player_ref(*player),
            name: name.clone(),
            filter: Box::new(rewrite_ward_object_filter(filter)),
        },
        v2::ConditionExpr::SubjectNotTurnedFaceUp(s) => {
            v2::ConditionExpr::SubjectNotTurnedFaceUp(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::ConditionExpr::CostPaidTimesAtLeast { player, min_times } => {
            v2::ConditionExpr::CostPaidTimesAtLeast {
                player: rewrite_ward_player_ref(*player),
                min_times: *min_times,
            }
        }
        v2::ConditionExpr::RevealedExactChosenCount { player, filter } => {
            v2::ConditionExpr::RevealedExactChosenCount {
                player: rewrite_ward_player_ref(*player),
                filter: Box::new(rewrite_ward_object_filter(filter)),
            }
        }
        v2::ConditionExpr::FilteredCardsLeftGraveyardThisTurn {
            player,
            filter,
            min_count,
        } => v2::ConditionExpr::FilteredCardsLeftGraveyardThisTurn {
            player: rewrite_ward_player_ref(*player),
            filter: Box::new(rewrite_ward_object_filter(filter)),
            min_count: *min_count,
        },
        v2::ConditionExpr::PutIntoZoneUntilFilterOrCount {
            filter,
            max_cards,
            zone,
        } => v2::ConditionExpr::PutIntoZoneUntilFilterOrCount {
            filter: Box::new(rewrite_ward_object_filter(filter)),
            max_cards: Box::new(rewrite_ward_value_expr(max_cards)),
            zone: rewrite_ward_zone_ref(*zone),
        },
        v2::ConditionExpr::CantPerformAction {
            player,
            sacrifice,
            subject,
        } => v2::ConditionExpr::CantPerformAction {
            player: rewrite_ward_player_ref(*player),
            sacrifice: *sacrifice,
            subject: Box::new(rewrite_ward_subject_ref(subject)),
        },
        v2::ConditionExpr::PlayerChoseOrdinalObject {
            player,
            ordinal,
            filter,
        } => v2::ConditionExpr::PlayerChoseOrdinalObject {
            player: rewrite_ward_player_ref(*player),
            ordinal: *ordinal,
            filter: Box::new(rewrite_ward_object_filter(filter)),
        },
        v2::ConditionExpr::PlayerLastChoseNamedOption { player, option } => {
            v2::ConditionExpr::PlayerLastChoseNamedOption {
                player: rewrite_ward_player_ref(*player),
                option: option.clone(),
            }
        }
        v2::ConditionExpr::ControlledCreatureAttackedAloneThisTurn { player, filter } => {
            v2::ConditionExpr::ControlledCreatureAttackedAloneThisTurn {
                player: rewrite_ward_player_ref(*player),
                filter: Box::new(rewrite_ward_object_filter(filter)),
            }
        }
        v2::ConditionExpr::ObjectArtBy { subject, artist } => v2::ConditionExpr::ObjectArtBy {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            artist: artist.clone(),
        },
        v2::ConditionExpr::ObjectHasWatermark { subject, watermark } => {
            v2::ConditionExpr::ObjectHasWatermark {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
                watermark: watermark.clone(),
            }
        }
        v2::ConditionExpr::ControlDistinctCreaturesFromList { player, count } => {
            v2::ConditionExpr::ControlDistinctCreaturesFromList {
                player: rewrite_ward_player_ref(*player),
                count: rewrite_ward_value_expr(count),
            }
        }
        v2::ConditionExpr::ObjectRefersToAnyCounter(s) => {
            v2::ConditionExpr::ObjectRefersToAnyCounter(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::ConditionExpr::ZoneCardCount { zone, op, value } => v2::ConditionExpr::ZoneCardCount {
            zone: rewrite_ward_zone_ref(*zone),
            op: *op,
            value: Box::new(rewrite_ward_value_expr(value)),
        },
        v2::ConditionExpr::PlayerCount { op, count } => v2::ConditionExpr::PlayerCount {
            op: *op,
            count: rewrite_ward_value_expr(count),
        },
        v2::ConditionExpr::PlayerHasEmblems { player, min_count } => {
            v2::ConditionExpr::PlayerHasEmblems {
                player: rewrite_ward_player_ref(*player),
                min_count: *min_count,
            }
        }
        v2::ConditionExpr::MaximumHandSizeNot { player, size } => {
            v2::ConditionExpr::MaximumHandSizeNot {
                player: rewrite_ward_player_ref(*player),
                size: *size,
            }
        }
        v2::ConditionExpr::WasPlayedFromZone { subject, zone } => {
            v2::ConditionExpr::WasPlayedFromZone {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
                zone: rewrite_ward_zone_ref(*zone),
            }
        }
        v2::ConditionExpr::ObjectHasNonKeywordAbilities(s) => {
            v2::ConditionExpr::ObjectHasNonKeywordAbilities(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::ConditionExpr::ObjectHasRarity { subject, rarities } => {
            v2::ConditionExpr::ObjectHasRarity {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
                rarities: rarities.clone(),
            }
        }
        v2::ConditionExpr::StartingLibraryOverMinimum { player, min_excess } => {
            v2::ConditionExpr::StartingLibraryOverMinimum {
                player: rewrite_ward_player_ref(*player),
                min_excess: *min_excess,
            }
        }
        v2::ConditionExpr::DoesntShareExpansionSymbolWith { subject, others } => {
            v2::ConditionExpr::DoesntShareExpansionSymbolWith {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
                others: others.iter().map(rewrite_ward_object_filter).collect(),
            }
        }
        v2::ConditionExpr::PlayerWayBehind(p) => {
            v2::ConditionExpr::PlayerWayBehind(rewrite_ward_player_ref(*p))
        }
        v2::ConditionExpr::LostGameThisMatch(p) => {
            v2::ConditionExpr::LostGameThisMatch(rewrite_ward_player_ref(*p))
        }
        v2::ConditionExpr::ControlsAllAlphabetLetters(p) => {
            v2::ConditionExpr::ControlsAllAlphabetLetters(rewrite_ward_player_ref(*p))
        }
        v2::ConditionExpr::NotStartingPlayer(p) => {
            v2::ConditionExpr::NotStartingPlayer(rewrite_ward_player_ref(*p))
        }
        v2::ConditionExpr::PlayerHasNoCardsWithChosenNameInHand(p) => {
            v2::ConditionExpr::PlayerHasNoCardsWithChosenNameInHand(rewrite_ward_player_ref(*p))
        }
        v2::ConditionExpr::PlayerDidNotRevealHand(p) => {
            v2::ConditionExpr::PlayerDidNotRevealHand(rewrite_ward_player_ref(*p))
        }
        v2::ConditionExpr::PlayerDidNotTapPermanentThisTurn { player, filter } => {
            v2::ConditionExpr::PlayerDidNotTapPermanentThisTurn {
                player: rewrite_ward_player_ref(*player),
                filter: Box::new(rewrite_ward_object_filter(filter)),
            }
        }
        v2::ConditionExpr::PlayerAfraidOf { player, of } => v2::ConditionExpr::PlayerAfraidOf {
            player: rewrite_ward_player_ref(*player),
            of: rewrite_ward_player_ref(*of),
        },
        v2::ConditionExpr::ObjectSwitchState { subject, on } => {
            v2::ConditionExpr::ObjectSwitchState {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
                on: *on,
            }
        }
        v2::ConditionExpr::CoolnessAtLeast { player, percent } => {
            v2::ConditionExpr::CoolnessAtLeast {
                player: rewrite_ward_player_ref(*player),
                percent: *percent,
            }
        }
        v2::ConditionExpr::PlayerWearingHat { player } => v2::ConditionExpr::PlayerWearingHat {
            player: rewrite_ward_player_ref(*player),
        },
        v2::ConditionExpr::ObjectHasHat { subject } => v2::ConditionExpr::ObjectHasHat {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
        },
        v2::ConditionExpr::PlayerStanding { player } => v2::ConditionExpr::PlayerStanding {
            player: rewrite_ward_player_ref(*player),
        },
        v2::ConditionExpr::PlayerEating { player } => v2::ConditionExpr::PlayerEating {
            player: rewrite_ward_player_ref(*player),
        },
        v2::ConditionExpr::HeldAboveBattlefield { subject } => {
            v2::ConditionExpr::HeldAboveBattlefield {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
            }
        }
        v2::ConditionExpr::PlayerHeightComparison {
            player,
            other,
            taller,
        } => v2::ConditionExpr::PlayerHeightComparison {
            player: rewrite_ward_player_ref(*player),
            other: rewrite_ward_player_ref(*other),
            taller: *taller,
        },
        v2::ConditionExpr::BystanderChoseSameObject { player } => {
            v2::ConditionExpr::BystanderChoseSameObject {
                player: rewrite_ward_player_ref(*player),
            }
        }
        v2::ConditionExpr::CanSeePlayerFromSeat { viewer, target } => {
            v2::ConditionExpr::CanSeePlayerFromSeat {
                viewer: rewrite_ward_player_ref(*viewer),
                target: rewrite_ward_player_ref(*target),
            }
        }
        v2::ConditionExpr::FlipTurnedOver {
            object,
            must_land_face_up,
            negated,
        } => v2::ConditionExpr::FlipTurnedOver {
            object: Box::new(rewrite_ward_subject_ref(object)),
            must_land_face_up: *must_land_face_up,
            negated: *negated,
        },
        v2::ConditionExpr::CaughtWithOneHand { player, object } => {
            v2::ConditionExpr::CaughtWithOneHand {
                player: rewrite_ward_player_ref(*player),
                object: Box::new(rewrite_ward_subject_ref(object)),
            }
        }
        v2::ConditionExpr::PlayerTouchingCards { player } => {
            v2::ConditionExpr::PlayerTouchingCards {
                player: rewrite_ward_player_ref(*player),
            }
        }
        v2::ConditionExpr::PlayerSwatsTableWithinSeconds { player, seconds } => {
            v2::ConditionExpr::PlayerSwatsTableWithinSeconds {
                player: rewrite_ward_player_ref(*player),
                seconds: *seconds,
            }
        }
        v2::ConditionExpr::MorePeopleInRoomOfDifferentGender { player } => {
            v2::ConditionExpr::MorePeopleInRoomOfDifferentGender {
                player: rewrite_ward_player_ref(*player),
            }
        }
        v2::ConditionExpr::HandsTouchingAtLeast { target, min_hands } => {
            v2::ConditionExpr::HandsTouchingAtLeast {
                target: Box::new(rewrite_ward_subject_ref(target)),
                min_hands: *min_hands,
            }
        }
        v2::ConditionExpr::PlayerTouchingOwnHand { player, negated } => {
            v2::ConditionExpr::PlayerTouchingOwnHand {
                player: rewrite_ward_player_ref(*player),
                negated: *negated,
            }
        }
        v2::ConditionExpr::DroppedCardsCompletelyCover { target } => {
            v2::ConditionExpr::DroppedCardsCompletelyCover {
                target: Box::new(rewrite_ward_subject_ref(target)),
            }
        }
        v2::ConditionExpr::ThrownCardTouches { target } => v2::ConditionExpr::ThrownCardTouches {
            target: Box::new(rewrite_ward_subject_ref(target)),
        },
        v2::ConditionExpr::StackedDiceAtLeast { player, min_dice } => {
            v2::ConditionExpr::StackedDiceAtLeast {
                player: rewrite_ward_player_ref(*player),
                min_dice: *min_dice,
            }
        }
        v2::ConditionExpr::SangSongWhileSearchingAndShuffling { player } => {
            v2::ConditionExpr::SangSongWhileSearchingAndShuffling {
                player: rewrite_ward_player_ref(*player),
            }
        }
        v2::ConditionExpr::GuessedCorrectly { player } => v2::ConditionExpr::GuessedCorrectly {
            player: rewrite_ward_player_ref(*player),
        },
        v2::ConditionExpr::SpelledWordCorrectly { player } => {
            v2::ConditionExpr::SpelledWordCorrectly {
                player: rewrite_ward_player_ref(*player),
            }
        }
        v2::ConditionExpr::ArtCracksCompletelyCovered { subject } => {
            v2::ConditionExpr::ArtCracksCompletelyCovered {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
            }
        }
        v2::ConditionExpr::PlayerSees { player, subject } => v2::ConditionExpr::PlayerSees {
            player: rewrite_ward_player_ref(*player),
            subject: Box::new(rewrite_ward_subject_ref(subject)),
        },
        v2::ConditionExpr::SubjectHasNoBodyPart { subject, part } => {
            v2::ConditionExpr::SubjectHasNoBodyPart {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
                part: *part,
            }
        }
        // Pure scalar/contextual condition variants with no embedded player/filter/subject/zone.
        v2::ConditionExpr::LibraryHasAtMost { .. }
        | v2::ConditionExpr::DealtExcessDamageThisWay
        | v2::ConditionExpr::ColoredManaSpent { .. }
        | v2::ConditionExpr::Flag(_)
        | v2::ConditionExpr::EventCheck(_)
        | v2::ConditionExpr::VoteOutcome { .. }
        | v2::ConditionExpr::TwoCardsSharedPropertyMilled { .. }
        | v2::ConditionExpr::CompletedNamedDungeon(_)
        | v2::ConditionExpr::CardsWithDifferentManaValues { .. }
        | v2::ConditionExpr::EitherColorOtherIsnt
        | v2::ConditionExpr::DeckNoCardExceedsDuplicateManaSymbol(_)
        | v2::ConditionExpr::CastAnotherSpellNamedThisGame(_)
        | v2::ConditionExpr::CycledCardNamedThisGame { .. }
        | v2::ConditionExpr::EachOpponentChoseOption(_)
        | v2::ConditionExpr::DamageEventRecipientDealtExact { .. }
        | v2::ConditionExpr::ChosenModeLabel(_)
        | v2::ConditionExpr::BountyTargetDealtCombatDamageThisTurn(_)
        | v2::ConditionExpr::StartingDeckNoExpansionSymbolColors
        | v2::ConditionExpr::RevealedTotalManaValue { .. }
        | v2::ConditionExpr::SharesManaValueWithUncrossedDigit
        | v2::ConditionExpr::AllChosenDigitsCrossedOut { .. }
        | v2::ConditionExpr::ObjectCreatureTypeOnBuddyList
        | v2::ConditionExpr::ItemInArt { .. }
        | v2::ConditionExpr::NotedLetterNotAlreadyNoted
        | v2::ConditionExpr::DieRollResultNotStoredOnSource
        | v2::ConditionExpr::ChosenFaceDownCardIsSelf
        | v2::ConditionExpr::AllChecklistItemsMarked { .. }
        | v2::ConditionExpr::RolledAnyOf(_)
        | v2::ConditionExpr::RolledAnyOtherTotal
        | v2::ConditionExpr::RolledNotedTotal
        | v2::ConditionExpr::NamedCardsCorrectly
        | v2::ConditionExpr::CurrentSeason(_)
        | v2::ConditionExpr::SinglePlayerWonMostGamesToday
        | v2::ConditionExpr::DarkOutdoors
        | v2::ConditionExpr::BystanderAnswered { .. }
        | v2::ConditionExpr::BystanderGuessInCardName
        | v2::ConditionExpr::ExternalObjectHasTrait(_)
        | v2::ConditionExpr::BystanderLaughed
        | v2::ConditionExpr::ClearedJumpedObjects
        | v2::ConditionExpr::OpponentGuessedWrong => cond.clone(),
    }
}

/// Inside `ValueExpr::CountPlayersWithCondition`, `ThatPlayer` denotes the quantified player
/// being counted while `You` denotes the comparison anchor (lowered to `UniqueRelatedPlayer`
/// via `ctx.ward_payer_as_you`). Preserve that distinction instead of collapsing `You` onto
/// `ThatPlayer`, while still rewriting inner filters/zones/sub-conditions.
fn rewrite_ward_quantified_condition_expr(cond: &v2::ConditionExpr) -> v2::ConditionExpr {
    match cond {
        v2::ConditionExpr::ControlsMoreThan {
            player,
            other,
            filter,
        } => v2::ConditionExpr::ControlsMoreThan {
            player: *player,
            other: *other,
            filter: Box::new(rewrite_ward_object_filter(filter)),
        },
        v2::ConditionExpr::Controls {
            player: v2::PlayerRef::You,
            filter,
            min_count,
        } => v2::ConditionExpr::Controls {
            player: v2::PlayerRef::You,
            filter: Box::new(rewrite_ward_object_filter(filter)),
            min_count: *min_count,
        },
        v2::ConditionExpr::Compare { lhs, op, rhs } => {
            let keep_quantified = |expr: &v2::ValueExpr| -> v2::ValueExpr {
                match expr {
                    v2::ValueExpr::PlayerStat {
                        player: v2::PlayerRef::You | v2::PlayerRef::ThatPlayer,
                        ..
                    }
                    | v2::ValueExpr::Count(_) => expr.clone(),
                    v2::ValueExpr::Add(a, b) => v2::ValueExpr::Add(
                        Box::new(match a.as_ref() {
                            v2::ValueExpr::Count(_) => (**a).clone(),
                            _ => rewrite_ward_value_expr(a),
                        }),
                        Box::new(match b.as_ref() {
                            v2::ValueExpr::Count(_) => (**b).clone(),
                            _ => rewrite_ward_value_expr(b),
                        }),
                    ),
                    other => rewrite_ward_value_expr(other),
                }
            };
            v2::ConditionExpr::Compare {
                lhs: Box::new(keep_quantified(lhs)),
                op: *op,
                rhs: Box::new(keep_quantified(rhs)),
            }
        }
        v2::ConditionExpr::Not(inner) => {
            v2::ConditionExpr::Not(Box::new(rewrite_ward_quantified_condition_expr(inner)))
        }
        v2::ConditionExpr::And(a, b) => v2::ConditionExpr::And(
            Box::new(rewrite_ward_quantified_condition_expr(a)),
            Box::new(rewrite_ward_quantified_condition_expr(b)),
        ),
        v2::ConditionExpr::Or(a, b) => v2::ConditionExpr::Or(
            Box::new(rewrite_ward_quantified_condition_expr(a)),
            Box::new(rewrite_ward_quantified_condition_expr(b)),
        ),
        other => rewrite_ward_condition_expr(other),
    }
}

fn rewrite_ward_value_expr(expr: &v2::ValueExpr) -> v2::ValueExpr {
    match expr {
        v2::ValueExpr::Count(flt) => {
            v2::ValueExpr::Count(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ValueExpr::CounterCount { subject, kind } => v2::ValueExpr::CounterCount {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            kind: kind.clone(),
        },
        v2::ValueExpr::PlayerCounterCount { player, kind } => v2::ValueExpr::PlayerCounterCount {
            player: rewrite_ward_player_ref(*player),
            kind: kind.clone(),
        },
        v2::ValueExpr::DistinctCardTypes(zone) => {
            v2::ValueExpr::DistinctCardTypes(rewrite_ward_zone_ref(*zone))
        }
        v2::ValueExpr::DomainCount(player) => {
            v2::ValueExpr::DomainCount(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::PartySize(player) => {
            v2::ValueExpr::PartySize(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::ColorCount(subject) => {
            v2::ValueExpr::ColorCount(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::ObjectStat { subject, stat } => v2::ValueExpr::ObjectStat {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            stat: *stat,
        },
        v2::ValueExpr::AggregateStat { op, stat, filter } => v2::ValueExpr::AggregateStat {
            op: *op,
            stat: *stat,
            filter: Box::new(rewrite_ward_object_filter(filter)),
        },
        v2::ValueExpr::PlayerStat { player, stat } => v2::ValueExpr::PlayerStat {
            player: rewrite_ward_player_ref(*player),
            stat: *stat,
        },
        v2::ValueExpr::EventCountThisTurn {
            event,
            player,
            exclude_first,
        } => v2::ValueExpr::EventCountThisTurn {
            event: *event,
            player: player.map(rewrite_ward_player_ref),
            exclude_first: *exclude_first,
        },
        v2::ValueExpr::ManaSpentFromFilter(flt) => {
            v2::ValueExpr::ManaSpentFromFilter(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ValueExpr::Speed(player) => v2::ValueExpr::Speed(rewrite_ward_player_ref(*player)),
        v2::ValueExpr::DistinctManaValues(zone) => {
            v2::ValueExpr::DistinctManaValues(rewrite_ward_zone_ref(*zone))
        }
        v2::ValueExpr::CommanderCastCount(player) => {
            v2::ValueExpr::CommanderCastCount(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::ObjectIntensity(subject) => {
            v2::ValueExpr::ObjectIntensity(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::DistinctCounterKinds(flt) => {
            v2::ValueExpr::DistinctCounterKinds(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ValueExpr::DistinctCardTypesAmong(flt) => {
            v2::ValueExpr::DistinctCardTypesAmong(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ValueExpr::DamageDealtToPlayerThisTurn(player) => {
            v2::ValueExpr::DamageDealtToPlayerThisTurn(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::StatDifference(subject) => {
            v2::ValueExpr::StatDifference(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::DifferenceBetween(a, b) => v2::ValueExpr::DifferenceBetween(
            Box::new(rewrite_ward_value_expr(a)),
            Box::new(rewrite_ward_value_expr(b)),
        ),
        v2::ValueExpr::Add(a, b) => v2::ValueExpr::Add(
            Box::new(rewrite_ward_value_expr(a)),
            Box::new(rewrite_ward_value_expr(b)),
        ),
        v2::ValueExpr::Sub(a, b) => v2::ValueExpr::Sub(
            Box::new(rewrite_ward_value_expr(a)),
            Box::new(rewrite_ward_value_expr(b)),
        ),
        v2::ValueExpr::Mul(a, b) => v2::ValueExpr::Mul(
            Box::new(rewrite_ward_value_expr(a)),
            Box::new(rewrite_ward_value_expr(b)),
        ),
        v2::ValueExpr::Div {
            expr,
            denom,
            rounding,
        } => v2::ValueExpr::Div {
            expr: Box::new(rewrite_ward_value_expr(expr)),
            denom: *denom,
            rounding: *rounding,
        },
        v2::ValueExpr::StartingLifeTotal(player) => {
            v2::ValueExpr::StartingLifeTotal(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::HalfStartingLifeTotal { player, rounding } => {
            v2::ValueExpr::HalfStartingLifeTotal {
                player: rewrite_ward_player_ref(*player),
                rounding: *rounding,
            }
        }
        v2::ValueExpr::VotesCount {
            option_name,
            for_player,
        } => v2::ValueExpr::VotesCount {
            option_name: option_name.clone(),
            for_player: for_player.map(rewrite_ward_player_ref),
        },
        v2::ValueExpr::ModesChosenCount(subject) => {
            v2::ValueExpr::ModesChosenCount(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::ChromaInManaCost { color, subject } => v2::ValueExpr::ChromaInManaCost {
            color: *color,
            subject: Box::new(rewrite_ward_subject_ref(subject)),
        },
        v2::ValueExpr::ChromaInActivationCosts { color, subject } => {
            v2::ValueExpr::ChromaInActivationCosts {
                color: *color,
                subject: Box::new(rewrite_ward_subject_ref(subject)),
            }
        }
        v2::ValueExpr::ChromaInZone { color, filter } => v2::ValueExpr::ChromaInZone {
            color: *color,
            filter: Box::new(rewrite_ward_object_filter(filter)),
        },
        v2::ValueExpr::MaxPlayerCount {
            filter,
            opponents_only,
        } => v2::ValueExpr::MaxPlayerCount {
            filter: Box::new(rewrite_ward_object_filter(filter)),
            opponents_only: *opponents_only,
        },
        v2::ValueExpr::MinPlayerCount {
            filter,
            opponents_only,
        } => v2::ValueExpr::MinPlayerCount {
            filter: Box::new(rewrite_ward_object_filter(filter)),
            opponents_only: *opponents_only,
        },
        v2::ValueExpr::PlayerPriorActionCount { player, action } => {
            v2::ValueExpr::PlayerPriorActionCount {
                player: rewrite_ward_player_ref(*player),
                action: *action,
            }
        }
        v2::ValueExpr::CountersPutThisTurn {
            player,
            kind,
            filter,
        } => v2::ValueExpr::CountersPutThisTurn {
            player: player.map(rewrite_ward_player_ref),
            kind: kind.clone(),
            filter: Box::new(rewrite_ward_object_filter(filter)),
        },
        v2::ValueExpr::EnergyTurnCount { player, paid, lost } => v2::ValueExpr::EnergyTurnCount {
            player: rewrite_ward_player_ref(*player),
            paid: *paid,
            lost: *lost,
        },
        v2::ValueExpr::ExiledUnderOpponentsControlThisTurn(flt) => {
            v2::ValueExpr::ExiledUnderOpponentsControlThisTurn(Box::new(
                rewrite_ward_object_filter(flt),
            ))
        }
        v2::ValueExpr::RingTemptedCount(player) => {
            v2::ValueExpr::RingTemptedCount(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::SpellsCastByPlayerThisTurn { player, filter } => {
            v2::ValueExpr::SpellsCastByPlayerThisTurn {
                player: rewrite_ward_player_ref(*player),
                filter: Box::new(rewrite_ward_object_filter(filter)),
            }
        }
        v2::ValueExpr::TargetsMatchingCount { spell, filter } => {
            v2::ValueExpr::TargetsMatchingCount {
                spell: Box::new(rewrite_ward_subject_ref(spell)),
                filter: Box::new(rewrite_ward_object_filter(filter)),
            }
        }
        v2::ValueExpr::MaxSharedCreatureTypeCount(flt) => {
            v2::ValueExpr::MaxSharedCreatureTypeCount(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ValueExpr::TokensCreatedThisTurn { player, filter } => {
            v2::ValueExpr::TokensCreatedThisTurn {
                player: rewrite_ward_player_ref(*player),
                filter: filter
                    .as_ref()
                    .map(|f| Box::new(rewrite_ward_object_filter(f))),
            }
        }
        v2::ValueExpr::PermanentsSacrificedThisTurn { player, filter } => {
            v2::ValueExpr::PermanentsSacrificedThisTurn {
                player: rewrite_ward_player_ref(*player),
                filter: Box::new(rewrite_ward_object_filter(filter)),
            }
        }
        v2::ValueExpr::CardsPutIntoGraveyardThisTurn {
            zone_owner,
            from,
            exclude_from,
        } => v2::ValueExpr::CardsPutIntoGraveyardThisTurn {
            zone_owner: rewrite_ward_zone_owner(*zone_owner),
            from: *from,
            exclude_from: *exclude_from,
        },
        v2::ValueExpr::PlayersAttackedThisCombat {
            attacker,
            opponents_only,
        } => v2::ValueExpr::PlayersAttackedThisCombat {
            attacker: rewrite_ward_player_ref(*attacker),
            opponents_only: *opponents_only,
        },
        v2::ValueExpr::PlayersAttackedThisTurn {
            attacker,
            opponents_only,
        } => v2::ValueExpr::PlayersAttackedThisTurn {
            attacker: rewrite_ward_player_ref(*attacker),
            opponents_only: *opponents_only,
        },
        v2::ValueExpr::AttackingPlayersTargetsCount {
            attacker,
            opponents_only,
        } => v2::ValueExpr::AttackingPlayersTargetsCount {
            attacker: rewrite_ward_player_ref(*attacker),
            opponents_only: *opponents_only,
        },
        v2::ValueExpr::TimesDescendedThisTurn(player) => {
            v2::ValueExpr::TimesDescendedThisTurn(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::DistinctColorPairsAmong(flt) => {
            v2::ValueExpr::DistinctColorPairsAmong(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ValueExpr::DistinctSubtypesAmong { filter, category } => {
            v2::ValueExpr::DistinctSubtypesAmong {
                filter: Box::new(rewrite_ward_object_filter(filter)),
                category: *category,
            }
        }
        v2::ValueExpr::DistinctSubtypesOfSubject(subject) => {
            v2::ValueExpr::DistinctSubtypesOfSubject(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::DistinctCounterKindsOfSubject(subject) => {
            v2::ValueExpr::DistinctCounterKindsOfSubject(Box::new(rewrite_ward_subject_ref(
                subject,
            )))
        }
        v2::ValueExpr::TotalTypesAndSubtypes(subject) => {
            v2::ValueExpr::TotalTypesAndSubtypes(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::GenericManaInCost(subject) => {
            v2::ValueExpr::GenericManaInCost(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::MaxDamageDealtBySingleSourceThisTurn {
            source,
            target,
            include_players,
        } => v2::ValueExpr::MaxDamageDealtBySingleSourceThisTurn {
            source: Box::new(rewrite_ward_object_filter(source)),
            target: Box::new(rewrite_ward_object_filter(target)),
            include_players: *include_players,
        },
        v2::ValueExpr::SpellsCastOutsideHandThisTurn(player) => {
            v2::ValueExpr::SpellsCastOutsideHandThisTurn(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::CrimesCommittedThisTurn(player) => {
            v2::ValueExpr::CrimesCommittedThisTurn(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::DistinctCardTypesSacrificedThisTurn { player, filter } => {
            v2::ValueExpr::DistinctCardTypesSacrificedThisTurn {
                player: rewrite_ward_player_ref(*player),
                filter: filter
                    .as_ref()
                    .map(|f| Box::new(rewrite_ward_object_filter(f))),
            }
        }
        v2::ValueExpr::DistinctManaCostsAmong(flt) => {
            v2::ValueExpr::DistinctManaCostsAmong(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ValueExpr::DungeonsCompleted { player, distinct } => v2::ValueExpr::DungeonsCompleted {
            player: rewrite_ward_player_ref(*player),
            distinct: *distinct,
        },
        v2::ValueExpr::KeywordsAmongListCount { filter, keywords } => {
            v2::ValueExpr::KeywordsAmongListCount {
                filter: Box::new(rewrite_ward_object_filter(filter)),
                keywords: keywords.clone(),
            }
        }
        v2::ValueExpr::ExcessOverYourCount {
            player,
            filter,
            your_filter,
        } => v2::ValueExpr::ExcessOverYourCount {
            player: rewrite_ward_player_ref(*player),
            filter: Box::new(rewrite_ward_object_filter(filter)),
            your_filter: Box::new(rewrite_ward_object_filter(your_filter)),
        },
        v2::ValueExpr::DamageDealtToSubjectThisTurn { target, source } => {
            v2::ValueExpr::DamageDealtToSubjectThisTurn {
                target: Box::new(rewrite_ward_subject_ref(target)),
                source: source
                    .as_ref()
                    .map(|f| Box::new(rewrite_ward_object_filter(f))),
            }
        }
        v2::ValueExpr::UnspentManaCount { player, color } => v2::ValueExpr::UnspentManaCount {
            player: rewrite_ward_player_ref(*player),
            color: *color,
        },
        v2::ValueExpr::TimesAttackedThisTurn(subject) => {
            v2::ValueExpr::TimesAttackedThisTurn(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::MatchingChosenColorsCount(subject) => {
            v2::ValueExpr::MatchingChosenColorsCount(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::KeywordNumericValue { subject, keyword } => {
            v2::ValueExpr::KeywordNumericValue {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
                keyword: *keyword,
            }
        }
        v2::ValueExpr::CreaturesLeftBattlefieldThisTurn(player) => {
            v2::ValueExpr::CreaturesLeftBattlefieldThisTurn(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::RingBearerPower(player) => {
            v2::ValueExpr::RingBearerPower(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::ManaByPlayerThisWay { player, lost } => v2::ValueExpr::ManaByPlayerThisWay {
            player: rewrite_ward_player_ref(*player),
            lost: *lost,
        },
        v2::ValueExpr::Pow { base, exp } => v2::ValueExpr::Pow {
            base: *base,
            exp: Box::new(rewrite_ward_value_expr(exp)),
        },
        v2::ValueExpr::Min(a, b) => v2::ValueExpr::Min(
            Box::new(rewrite_ward_value_expr(a)),
            Box::new(rewrite_ward_value_expr(b)),
        ),
        v2::ValueExpr::StickerStatTotal { filter, stat } => v2::ValueExpr::StickerStatTotal {
            filter: Box::new(rewrite_ward_object_filter(filter)),
            stat: *stat,
        },
        v2::ValueExpr::LifeTotalAtTurnStart(player) => {
            v2::ValueExpr::LifeTotalAtTurnStart(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::LifeLostWhenEntered(subject) => {
            v2::ValueExpr::LifeLostWhenEntered(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::ManaProducedBySubject(subject) => {
            v2::ValueExpr::ManaProducedBySubject(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::CappedBy { expr, caps } => v2::ValueExpr::CappedBy {
            expr: Box::new(rewrite_ward_value_expr(expr)),
            caps: caps.iter().map(rewrite_ward_value_expr).collect(),
        },
        v2::ValueExpr::LifeTotalBeforeDamage(subject) => {
            v2::ValueExpr::LifeTotalBeforeDamage(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::LoyaltyBeforeDamage(subject) => {
            v2::ValueExpr::LoyaltyBeforeDamage(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::ItemsRevealed(player) => {
            v2::ValueExpr::ItemsRevealed(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::NumberGuessed(player) => {
            v2::ValueExpr::NumberGuessed(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::TimesRegeneratedThisTurn(subject) => {
            v2::ValueExpr::TimesRegeneratedThisTurn(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::DamageMarkedOn(subject) => {
            v2::ValueExpr::DamageMarkedOn(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::NotedTypesCount { card_name, subject } => v2::ValueExpr::NotedTypesCount {
            card_name: card_name.clone(),
            subject: subject
                .as_ref()
                .map(|s| Box::new(rewrite_ward_subject_ref(s))),
        },
        v2::ValueExpr::PlayerStatDifferenceFromMax { player, stat } => {
            v2::ValueExpr::PlayerStatDifferenceFromMax {
                player: rewrite_ward_player_ref(*player),
                stat: *stat,
            }
        }
        v2::ValueExpr::CountersChangedThisWay {
            kind,
            removed,
            filter,
        } => v2::ValueExpr::CountersChangedThisWay {
            kind: kind.clone(),
            removed: *removed,
            filter: filter
                .as_ref()
                .map(|f| Box::new(rewrite_ward_object_filter(f))),
        },
        v2::ValueExpr::DamageDealtBySourceThisTurn {
            source,
            single_source,
        } => v2::ValueExpr::DamageDealtBySourceThisTurn {
            source: Box::new(rewrite_ward_object_filter(source)),
            single_source: *single_source,
        },
        v2::ValueExpr::CountWatermarks { watermark, filter } => v2::ValueExpr::CountWatermarks {
            watermark: watermark.clone(),
            filter: Box::new(rewrite_ward_object_filter(filter)),
        },
        v2::ValueExpr::TurnsTakenThisGame(player) => {
            v2::ValueExpr::TurnsTakenThisGame(rewrite_ward_player_ref(*player))
        }
        v2::ValueExpr::DistinctNonCreatureSubtypesInZone(zone) => {
            v2::ValueExpr::DistinctNonCreatureSubtypesInZone(rewrite_ward_zone_ref(*zone))
        }
        v2::ValueExpr::MaxWordsInNameAmong(flt) => {
            v2::ValueExpr::MaxWordsInNameAmong(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ValueExpr::UniqueVowelsInName(subject) => {
            v2::ValueExpr::UniqueVowelsInName(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::LinesOfFlavorText(subject) => {
            v2::ValueExpr::LinesOfFlavorText(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::CapitalLettersInRulesText(subject) => {
            v2::ValueExpr::CapitalLettersInRulesText(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::PunctuationMarksInTextBox(subject) => {
            v2::ValueExpr::PunctuationMarksInTextBox(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::LetterCountInName(subject) => {
            v2::ValueExpr::LetterCountInName(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::NumberInTextBox(subject) => {
            v2::ValueExpr::NumberInTextBox(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::DistinctExpansionSymbols(flt) => {
            v2::ValueExpr::DistinctExpansionSymbols(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ValueExpr::MaxSimultaneousDistinctStackSourcesThisTurn(flt) => {
            v2::ValueExpr::MaxSimultaneousDistinctStackSourcesThisTurn(Box::new(
                rewrite_ward_object_filter(flt),
            ))
        }
        v2::ValueExpr::Squared(inner) => {
            v2::ValueExpr::Squared(Box::new(rewrite_ward_value_expr(inner)))
        }
        v2::ValueExpr::CardsRevealedThisTurn { player } => v2::ValueExpr::CardsRevealedThisTurn {
            player: rewrite_ward_player_ref(*player),
        },
        v2::ValueExpr::PlayerAge { player } => v2::ValueExpr::PlayerAge {
            player: rewrite_ward_player_ref(*player),
        },
        v2::ValueExpr::DiceInStack { target } => v2::ValueExpr::DiceInStack {
            target: Box::new(rewrite_ward_subject_ref(target)),
        },
        v2::ValueExpr::CountPeopleWhoSigned { subject } => v2::ValueExpr::CountPeopleWhoSigned {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
        },
        v2::ValueExpr::PlayerAgeInDecades { player } => v2::ValueExpr::PlayerAgeInDecades {
            player: rewrite_ward_player_ref(*player),
        },
        v2::ValueExpr::PlayerHeightInFeet {
            player,
            round_to_nearest_half,
        } => v2::ValueExpr::PlayerHeightInFeet {
            player: rewrite_ward_player_ref(*player),
            round_to_nearest_half: *round_to_nearest_half,
        },
        v2::ValueExpr::PlayerAmericanShoeSize {
            player,
            round_to_nearest_half,
        } => v2::ValueExpr::PlayerAmericanShoeSize {
            player: rewrite_ward_player_ref(*player),
            round_to_nearest_half: *round_to_nearest_half,
        },
        v2::ValueExpr::MagicBrandedItemsWorn { player } => v2::ValueExpr::MagicBrandedItemsWorn {
            player: rewrite_ward_player_ref(*player),
        },
        v2::ValueExpr::DiceStackedAbove { player, threshold } => v2::ValueExpr::DiceStackedAbove {
            player: rewrite_ward_player_ref(*player),
            threshold: *threshold,
        },
        v2::ValueExpr::UntouchedItemsInArt { subject } => v2::ValueExpr::UntouchedItemsInArt {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
        },
        v2::ValueExpr::PeopleWhoHighFived { player, seconds } => {
            v2::ValueExpr::PeopleWhoHighFived {
                player: rewrite_ward_player_ref(*player),
                seconds: *seconds,
            }
        }
        v2::ValueExpr::DistinctArtists(flt) => {
            v2::ValueExpr::DistinctArtists(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::ValueExpr::LetterCountInNameStickers { subject, letter } => {
            v2::ValueExpr::LetterCountInNameStickers {
                subject: Box::new(rewrite_ward_subject_ref(subject)),
                letter: *letter,
            }
        }
        v2::ValueExpr::GreatestStoredResultsOfSameValue(subject) => {
            v2::ValueExpr::GreatestStoredResultsOfSameValue(Box::new(rewrite_ward_subject_ref(
                subject,
            )))
        }
        v2::ValueExpr::StickerCountOn {
            subject,
            kind,
            min_letters,
            max_letters,
            starts_with_chosen_letter,
        } => v2::ValueExpr::StickerCountOn {
            subject: Box::new(rewrite_ward_subject_ref(subject)),
            kind: *kind,
            min_letters: *min_letters,
            max_letters: *max_letters,
            starts_with_chosen_letter: *starts_with_chosen_letter,
        },
        v2::ValueExpr::WordsInName(subject) => {
            v2::ValueExpr::WordsInName(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::LinesOfRulesText(subject) => {
            v2::ValueExpr::LinesOfRulesText(Box::new(rewrite_ward_subject_ref(subject)))
        }
        v2::ValueExpr::CountPlayersWithCondition {
            opponents_only,
            condition,
        } => v2::ValueExpr::CountPlayersWithCondition {
            opponents_only: *opponents_only,
            condition: Box::new(rewrite_ward_quantified_condition_expr(condition)),
        },
        // Pure scalar/contextual variants with no embedded player, zone, subject, or object filter.
        v2::ValueExpr::Const(_)
        | v2::ValueExpr::Var(_)
        | v2::ValueExpr::PriorActionCount(_)
        | v2::ValueExpr::Devotion(_)
        | v2::ValueExpr::TimesKicked
        | v2::ValueExpr::OpponentsCount
        | v2::ValueExpr::SnowManaSpent
        | v2::ValueExpr::ManaPaidThisWay
        | v2::ValueExpr::ColorsOfManaSpent
        | v2::ValueExpr::TargetsBeyondFirst
        | v2::ValueExpr::DamageDealtToOpponentsThisTurn { .. }
        | v2::ValueExpr::MutatedCount
        | v2::ValueExpr::PlayersWhoDidThisTurn { .. }
        | v2::ValueExpr::HighestLifeTotal
        | v2::ValueExpr::ConvokedCount
        | v2::ValueExpr::VisitedAttractionsThisTurn
        | v2::ValueExpr::CoinsHeadsCount
        | v2::ValueExpr::CoinsTailsCount
        | v2::ValueExpr::ManaSymbolSpentOnX(_)
        | v2::ValueExpr::MaxOpponentEventThisTurn { .. }
        | v2::ValueExpr::HighestOpponentLife
        | v2::ValueExpr::LowestOpponentLife
        | v2::ValueExpr::DieRollDistinctResults
        | v2::ValueExpr::FreshDieRoll { .. }
        | v2::ValueExpr::PriorDifference
        | v2::ValueExpr::HighBid
        | v2::ValueExpr::PlayersBeingAttackedCount { .. }
        | v2::ValueExpr::TargetCount
        | v2::ValueExpr::SharedCardTypesWithExiledBySelf
        | v2::ValueExpr::GreatestNotedNumber
        | v2::ValueExpr::ExtremeChosenNumber(_)
        | v2::ValueExpr::ManaGroupSpentToCast(_)
        | v2::ValueExpr::PlayersWhoLostGame
        | v2::ValueExpr::ManaColorsSpentThisWay(_)
        | v2::ValueExpr::OpponentsDealtDamageThisWay { .. }
        | v2::ValueExpr::DevotionToChosenColor
        | v2::ValueExpr::MinimumDeckSize
        | v2::ValueExpr::UniqueVowelsOnSticker
        | v2::ValueExpr::HighestNotedNumberForCardsNamed(_)
        | v2::ValueExpr::CardsRemovedFromDraftWithCardsNamed(_)
        | v2::ValueExpr::DieRollResultIndex(_)
        | v2::ValueExpr::DieRollMatchingCount { .. }
        | v2::ValueExpr::LastNotedLifeTotal
        | v2::ValueExpr::CreaturesChosenBeforeIt
        | v2::ValueExpr::AdditionalCostPaidCount(_)
        | v2::ValueExpr::ThoseCardTypesCount
        | v2::ValueExpr::DilemmasFacedThisTurn
        | v2::ValueExpr::HalfUnits(_)
        | v2::ValueExpr::ManaPaidForTax
        | v2::ValueExpr::ChosenNumber
        | v2::ValueExpr::CountInThatBand
        | v2::ValueExpr::Pi
        | v2::ValueExpr::BingoRowsWithCounter(_)
        | v2::ValueExpr::ChosenLetterOccurrencesInSpellName
        | v2::ValueExpr::StoredDieResultsOnSource
        | v2::ValueExpr::CurrentHourTwelveHour
        | v2::ValueExpr::LettersInSpelledWord
        | v2::ValueExpr::GamesLostToOpponentSinceLastWin
        | v2::ValueExpr::FoldsOnNamedPermanent { .. }
        | v2::ValueExpr::VisibleFromSeatCount { .. }
        | v2::ValueExpr::OutsidePeopleWhoApplauded
        | v2::ValueExpr::ChosenDieResult { .. }
        | v2::ValueExpr::DeckChoiceSlotCount(_) => expr.clone(),
    }
}

fn rewrite_ward_predicate(pred: &v2::FilterPredicate) -> v2::FilterPredicate {
    match pred {
        v2::FilterPredicate::AnyOf(filters) => {
            v2::FilterPredicate::AnyOf(filters.iter().map(rewrite_ward_object_filter).collect())
        }
        v2::FilterPredicate::AnyOfFilters(filters) => v2::FilterPredicate::AnyOfFilters(
            filters.iter().map(rewrite_ward_object_filter).collect(),
        ),
        v2::FilterPredicate::HasAttached(flt) => {
            v2::FilterPredicate::HasAttached(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::FilterPredicate::AttachedTo(subj) => {
            v2::FilterPredicate::AttachedTo(Box::new(rewrite_ward_subject_ref(subj)))
        }
        v2::FilterPredicate::Exclude(subj) => {
            v2::FilterPredicate::Exclude(Box::new(rewrite_ward_subject_ref(subj)))
        }
        v2::FilterPredicate::TargetsSubject(subj) => {
            v2::FilterPredicate::TargetsSubject(Box::new(rewrite_ward_subject_ref(subj)))
        }
        v2::FilterPredicate::SharesPropertyWith {
            property,
            reference,
            negated,
        } => v2::FilterPredicate::SharesPropertyWith {
            property: *property,
            reference: Box::new(rewrite_ward_subject_ref(reference)),
            negated: *negated,
        },
        v2::FilterPredicate::AttackedPlayerThisTurn(p) => {
            v2::FilterPredicate::AttackedPlayerThisTurn(rewrite_ward_player_ref(*p))
        }
        v2::FilterPredicate::DealtDamageToPlayerThisTurn(p) => {
            v2::FilterPredicate::DealtDamageToPlayerThisTurn(rewrite_ward_player_ref(*p))
        }
        v2::FilterPredicate::OfChosenPlayer(p) => {
            v2::FilterPredicate::OfChosenPlayer(rewrite_ward_player_ref(*p))
        }
        v2::FilterPredicate::GreatestStat { stat, scope } => v2::FilterPredicate::GreatestStat {
            stat: *stat,
            scope: Box::new(rewrite_ward_object_filter(scope)),
        },
        v2::FilterPredicate::LeastStat { stat, scope } => v2::FilterPredicate::LeastStat {
            stat: *stat,
            scope: Box::new(rewrite_ward_object_filter(scope)),
        },
        v2::FilterPredicate::DealtDamageBy {
            source,
            combat_only,
            this_turn,
        } => v2::FilterPredicate::DealtDamageBy {
            source: Box::new(rewrite_ward_object_filter(source)),
            combat_only: *combat_only,
            this_turn: *this_turn,
        },
        v2::FilterPredicate::DealtDamageToPlayer {
            player,
            combat_only,
        } => v2::FilterPredicate::DealtDamageToPlayer {
            player: rewrite_ward_player_ref(*player),
            combat_only: *combat_only,
        },
        v2::FilterPredicate::PutCountersOnThisTurn { by, kind } => {
            v2::FilterPredicate::PutCountersOnThisTurn {
                by: by.map(rewrite_ward_player_ref),
                kind: kind.clone(),
            }
        }
        v2::FilterPredicate::CrewedBy(s) => {
            v2::FilterPredicate::CrewedBy(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::CanEnchant(s) => {
            v2::FilterPredicate::CanEnchant(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::CanBeEnchantedBy(s) => {
            v2::FilterPredicate::CanBeEnchantedBy(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::CouldTarget(s) => {
            v2::FilterPredicate::CouldTarget(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::CouldBeTargetedBy(s) => {
            v2::FilterPredicate::CouldBeTargetedBy(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::AttackingTarget(s) => {
            v2::FilterPredicate::AttackingTarget(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::BlockingTarget(s) => {
            v2::FilterPredicate::BlockingTarget(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::BlockedByTarget(s) => {
            v2::FilterPredicate::BlockedByTarget(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::SharesAnyCardTypeWith(s) => {
            v2::FilterPredicate::SharesAnyCardTypeWith(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::SharesChosenTypeWith(s) => {
            v2::FilterPredicate::SharesChosenTypeWith(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::OfPlayerChoice(p) => {
            v2::FilterPredicate::OfPlayerChoice(rewrite_ward_player_ref(*p))
        }
        v2::FilterPredicate::CardsAboveInGraveyard {
            filter,
            min_count,
            directly,
        } => v2::FilterPredicate::CardsAboveInGraveyard {
            filter: Box::new(rewrite_ward_object_filter(filter)),
            min_count: *min_count,
            directly: *directly,
        },
        v2::FilterPredicate::ControlledByPlayerMatching(cond) => {
            v2::FilterPredicate::ControlledByPlayerMatching(Box::new(rewrite_ward_condition_expr(
                cond,
            )))
        }
        v2::FilterPredicate::ControlledByPlayerRef(p) => {
            v2::FilterPredicate::ControlledByPlayerRef(rewrite_ward_player_ref(*p))
        }
        v2::FilterPredicate::PreviouslyDealtDamageBy {
            source,
            combat_only,
        } => v2::FilterPredicate::PreviouslyDealtDamageBy {
            source: Box::new(rewrite_ward_subject_ref(source)),
            combat_only: *combat_only,
        },
        v2::FilterPredicate::ControlledContinuouslySinceTurnStart(p) => {
            v2::FilterPredicate::ControlledContinuouslySinceTurnStart(rewrite_ward_player_ref(*p))
        }
        v2::FilterPredicate::AttackedLastTurn(p) => {
            v2::FilterPredicate::AttackedLastTurn(p.map(rewrite_ward_player_ref))
        }
        v2::FilterPredicate::NotBlockedByOther {
            blocker,
            this_combat,
        } => v2::FilterPredicate::NotBlockedByOther {
            blocker: Box::new(rewrite_ward_object_filter(blocker)),
            this_combat: *this_combat,
        },
        v2::FilterPredicate::ColorNotInCommanderIdentity(p) => {
            v2::FilterPredicate::ColorNotInCommanderIdentity(rewrite_ward_player_ref(*p))
        }
        v2::FilterPredicate::DealtCombatDamageByCount { filter, min_count } => {
            v2::FilterPredicate::DealtCombatDamageByCount {
                filter: Box::new(rewrite_ward_object_filter(filter)),
                min_count: *min_count,
            }
        }
        v2::FilterPredicate::CastByPlayerThisTurn(p) => {
            v2::FilterPredicate::CastByPlayerThisTurn(rewrite_ward_player_ref(*p))
        }
        v2::FilterPredicate::SurveilledThisTurn(p) => {
            v2::FilterPredicate::SurveilledThisTurn(rewrite_ward_player_ref(*p))
        }
        v2::FilterPredicate::EnteredSinceLastTurnEnded(p) => {
            v2::FilterPredicate::EnteredSinceLastTurnEnded(rewrite_ward_player_ref(*p))
        }
        v2::FilterPredicate::AttackingSameTargetAs {
            reference,
            opponents_only,
        } => v2::FilterPredicate::AttackingSameTargetAs {
            reference: Box::new(rewrite_ward_subject_ref(reference)),
            opponents_only: *opponents_only,
        },
        v2::FilterPredicate::PutIntoHandThisWay { actor } => {
            v2::FilterPredicate::PutIntoHandThisWay {
                actor: actor.map(rewrite_ward_player_ref),
            }
        }
        v2::FilterPredicate::FromSource(flt) => {
            v2::FilterPredicate::FromSource(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::FilterPredicate::WithSticker {
            kind,
            min_letters,
            max_letters,
            starts_with_chosen_letter,
            max_ticket_cost,
        } => v2::FilterPredicate::WithSticker {
            kind: *kind,
            min_letters: *min_letters,
            max_letters: *max_letters,
            starts_with_chosen_letter: *starts_with_chosen_letter,
            max_ticket_cost: max_ticket_cost
                .as_ref()
                .map(|v| Box::new(rewrite_ward_value_expr(v))),
        },
        v2::FilterPredicate::BlockedOrWasBlockedThisTurn {
            by,
            only_by,
            negated_other_blocker,
        } => v2::FilterPredicate::BlockedOrWasBlockedThisTurn {
            by: by.as_ref().map(|f| Box::new(rewrite_ward_object_filter(f))),
            only_by: only_by
                .as_ref()
                .map(|s| Box::new(rewrite_ward_subject_ref(s))),
            negated_other_blocker: *negated_other_blocker,
        },
        v2::FilterPredicate::CouldProduceAnyManaOf(s) => {
            v2::FilterPredicate::CouldProduceAnyManaOf(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::TappedToPayForAbilitiesThisTurn(s) => {
            v2::FilterPredicate::TappedToPayForAbilitiesThisTurn(Box::new(
                rewrite_ward_subject_ref(s),
            ))
        }
        v2::FilterPredicate::CycledOrDiscardedThisTurn(p) => {
            v2::FilterPredicate::CycledOrDiscardedThisTurn(rewrite_ward_player_ref(*p))
        }
        v2::FilterPredicate::BlockedBySubjectThisTurn(s) => {
            v2::FilterPredicate::BlockedBySubjectThisTurn(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::PlayerStatComparison {
            stat,
            op,
            reference,
        } => v2::FilterPredicate::PlayerStatComparison {
            stat: *stat,
            op: *op,
            reference: rewrite_ward_player_ref(*reference),
        },
        v2::FilterPredicate::PlayerFilterCountComparison {
            filter,
            op,
            reference,
            is_opponent,
        } => v2::FilterPredicate::PlayerFilterCountComparison {
            filter: Box::new(rewrite_ward_object_filter(filter)),
            op: *op,
            reference: rewrite_ward_player_ref(*reference),
            is_opponent: *is_opponent,
        },
        v2::FilterPredicate::CastBeforeThisTurn(p) => {
            v2::FilterPredicate::CastBeforeThisTurn(rewrite_ward_player_ref(*p))
        }
        v2::FilterPredicate::DealtDamageToSubjectThisTurn(s) => {
            v2::FilterPredicate::DealtDamageToSubjectThisTurn(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::HistoricalBlockerZoneOwner {
            controlled,
            blocker,
        } => v2::FilterPredicate::HistoricalBlockerZoneOwner {
            controlled: Box::new(rewrite_ward_subject_ref(controlled)),
            blocker: Box::new(rewrite_ward_subject_ref(blocker)),
        },
        v2::FilterPredicate::NotTargetedBy(flt) => {
            v2::FilterPredicate::NotTargetedBy(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::FilterPredicate::RevealedBy(p) => {
            v2::FilterPredicate::RevealedBy(rewrite_ward_player_ref(*p))
        }
        v2::FilterPredicate::DealtDamageToPlayerThisCombat {
            player,
            combat_only,
        } => v2::FilterPredicate::DealtDamageToPlayerThisCombat {
            player: rewrite_ward_player_ref(*player),
            combat_only: *combat_only,
        },
        v2::FilterPredicate::CausedDieRoll { roller } => v2::FilterPredicate::CausedDieRoll {
            roller: rewrite_ward_player_ref(*roller),
        },
        v2::FilterPredicate::WordsInNameCount { count, exact } => {
            v2::FilterPredicate::WordsInNameCount {
                count: Box::new(rewrite_ward_value_expr(count)),
                exact: *exact,
            }
        }
        v2::FilterPredicate::FirstAlphabeticallyAmong(flt) => {
            v2::FilterPredicate::FirstAlphabeticallyAmong(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::FilterPredicate::LowestCollectorNumberAmong(flt) => {
            v2::FilterPredicate::LowestCollectorNumberAmong(Box::new(rewrite_ward_object_filter(
                flt,
            )))
        }
        v2::FilterPredicate::RefersToInRulesText(flt) => {
            v2::FilterPredicate::RefersToInRulesText(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::FilterPredicate::FlavorTextLinesCount(val) => {
            v2::FilterPredicate::FlavorTextLinesCount(Box::new(rewrite_ward_value_expr(val)))
        }
        v2::FilterPredicate::SharesCompleteWordInNameWith(s) => {
            v2::FilterPredicate::SharesCompleteWordInNameWith(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::AdjacentTo(s) => {
            v2::FilterPredicate::AdjacentTo(Box::new(rewrite_ward_subject_ref(s)))
        }
        v2::FilterPredicate::TouchedBy {
            source,
            negated,
            as_entered,
        } => v2::FilterPredicate::TouchedBy {
            source: Box::new(rewrite_ward_subject_ref(source)),
            negated: *negated,
            as_entered: *as_entered,
        },
        v2::FilterPredicate::NameLetterCountCompare { op, reference } => {
            v2::FilterPredicate::NameLetterCountCompare {
                op: *op,
                reference: Box::new(rewrite_ward_subject_ref(reference)),
            }
        }
        other => other.clone(),
    }
}

fn rewrite_ward_object_filter(flt: &v2::ObjectFilter) -> v2::ObjectFilter {
    let mut out = flt.clone();
    out.controller = out.controller.map(rewrite_ward_controller_rel);
    out.owner = out.owner.map(rewrite_ward_controller_rel);
    for z in &mut out.zones {
        z.owner = rewrite_ward_zone_owner(z.owner);
    }
    for sb in &mut out.stat_bounds {
        *sb.value = rewrite_ward_value_expr(&sb.value);
    }
    let had_owned_and_controlled_by_you = out
        .predicates
        .iter()
        .any(|p| matches!(p, v2::FilterPredicate::OwnedAndControlledByYou));
    if had_owned_and_controlled_by_you {
        out.controller = Some(ast::ControllerRelation::ThatPlayer);
        out.owner = Some(ast::ControllerRelation::OwnerThatPlayer);
    }
    out.predicates = out
        .predicates
        .iter()
        .filter(|p| !matches!(p, v2::FilterPredicate::OwnedAndControlledByYou))
        .map(rewrite_ward_predicate)
        .collect();
    out
}

fn rewrite_ward_subject_ref(subj: &v2::SubjectRef) -> v2::SubjectRef {
    match subj {
        v2::SubjectRef::Player(v2::PlayerRef::You | v2::PlayerRef::ThatPlayer)
        | v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them) => {
            v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
        }
        v2::SubjectRef::HandOf(v2::PlayerRef::You | v2::PlayerRef::ThatPlayer) => {
            v2::SubjectRef::HandOf(v2::PlayerRef::ThatPlayer)
        }
        v2::SubjectRef::Group(flt) => {
            v2::SubjectRef::Group(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::SubjectRef::All(flt) => v2::SubjectRef::All(Box::new(rewrite_ward_object_filter(flt))),
        v2::SubjectRef::Each(flt) => {
            v2::SubjectRef::Each(Box::new(rewrite_ward_object_filter(flt)))
        }
        v2::SubjectRef::Counted { filter, count } => v2::SubjectRef::Counted {
            filter: Box::new(rewrite_ward_object_filter(filter)),
            count: rewrite_ward_count_spec(count),
        },
        v2::SubjectRef::Compound(items) => {
            v2::SubjectRef::Compound(items.iter().map(rewrite_ward_subject_ref).collect())
        }
        v2::SubjectRef::CompoundChoice { items, and_or } => v2::SubjectRef::CompoundChoice {
            items: items.iter().map(rewrite_ward_subject_ref).collect(),
            and_or: *and_or,
        },
        other => other.clone(),
    }
}

pub(super) fn rewrite_ward_cost(cost: &v2::Cost) -> v2::Cost {
    match cost {
        v2::Cost::PayLife(val) => v2::Cost::PayLife(rewrite_ward_value_expr(val)),
        v2::Cost::PayEnergy(val) => v2::Cost::PayEnergy(rewrite_ward_value_expr(val)),
        v2::Cost::Mill(val) => v2::Cost::Mill(rewrite_ward_value_expr(val)),
        v2::Cost::CollectEvidence(val) => v2::Cost::CollectEvidence(rewrite_ward_value_expr(val)),
        v2::Cost::Blight(val) => v2::Cost::Blight(rewrite_ward_value_expr(val)),
        v2::Cost::Behold(flt) => v2::Cost::Behold(rewrite_ward_object_filter(flt)),
        v2::Cost::Sacrifice { count, filter } => v2::Cost::Sacrifice {
            count: rewrite_ward_value_expr(count),
            filter: rewrite_ward_object_filter(filter),
        },
        v2::Cost::Discard {
            count,
            filter,
            random,
        } => v2::Cost::Discard {
            count: rewrite_ward_value_expr(count),
            filter: filter.as_ref().map(rewrite_ward_object_filter),
            random: *random,
        },
        v2::Cost::Exile {
            count,
            filter,
            from,
        } => v2::Cost::Exile {
            count: rewrite_ward_value_expr(count),
            filter: rewrite_ward_object_filter(filter),
            from: from.iter().copied().map(rewrite_ward_zone_ref).collect(),
        },
        v2::Cost::ExileTop { zone, count } => v2::Cost::ExileTop {
            zone: rewrite_ward_zone_ref(*zone),
            count: rewrite_ward_value_expr(count),
        },
        v2::Cost::TapUntapped { count, filter } => v2::Cost::TapUntapped {
            count: rewrite_ward_value_expr(count),
            filter: rewrite_ward_object_filter(filter),
        },
        v2::Cost::UntapTapped { count, filter } => v2::Cost::UntapTapped {
            count: rewrite_ward_value_expr(count),
            filter: rewrite_ward_object_filter(filter),
        },
        v2::Cost::RevealFromHand { count, filter } => v2::Cost::RevealFromHand {
            count: rewrite_ward_value_expr(count),
            filter: rewrite_ward_object_filter(filter),
        },
        v2::Cost::ReturnToHand { subject } => v2::Cost::ReturnToHand {
            subject: rewrite_ward_subject_ref(subject),
        },
        v2::Cost::PutZone { subject, dest } => v2::Cost::PutZone {
            subject: rewrite_ward_subject_ref(subject),
            dest: dest.clone(),
        },
        v2::Cost::PutCounters {
            kind,
            count,
            subject,
        } => v2::Cost::PutCounters {
            kind: kind.clone(),
            count: rewrite_ward_value_expr(count),
            subject: rewrite_ward_subject_ref(subject),
        },
        v2::Cost::RemoveCounters {
            kind,
            count,
            subject,
            all,
        } => v2::Cost::RemoveCounters {
            kind: kind.clone(),
            count: rewrite_ward_value_expr(count),
            subject: subject.as_ref().map(rewrite_ward_subject_ref),
            all: *all,
        },
        other => other.clone(),
    }
}

fn rewrite_offer_player_mutation(
    mutation: &v2::PlayerMutation,
    offer_actor: v2::PlayerRef,
) -> v2::PlayerMutation {
    match mutation {
        v2::PlayerMutation::PayCost(cost) => {
            v2::PlayerMutation::PayCost(rewrite_offer_cost(cost, offer_actor))
        }
        other => other.clone(),
    }
}

pub(super) fn rewrite_offer_cost_effects(
    offer_actor: v2::PlayerRef,
    effects: &[v2::Effect],
) -> Vec<v2::Effect> {
    effects
        .iter()
        .map(|eff| match eff {
            v2::Effect::ZoneOp {
                actor,
                op,
                subject,
                from,
                to,
                modifiers,
                except,
                count,
            } => v2::Effect::ZoneOp {
                actor: rewrite_offer_actor_ref(*actor, offer_actor),
                op: op.clone(),
                subject: rewrite_offer_subject_ref(subject, offer_actor),
                from: from
                    .iter()
                    .copied()
                    .map(|mut z| {
                        z.owner = rewrite_offer_zone_owner(z.owner);
                        z
                    })
                    .collect(),
                to: to.clone(),
                modifiers: modifiers.clone(),
                except: except.clone(),
                count: count.clone(),
            },
            v2::Effect::AdjustLife { player, amount, op } => v2::Effect::AdjustLife {
                player: rewrite_offer_actor_ref(*player, offer_actor),
                amount: rewrite_offer_value_expr(amount, offer_actor),
                op: *op,
            },
            v2::Effect::MutatePlayer {
                player,
                mutation,
                duration,
            } => v2::Effect::MutatePlayer {
                player: rewrite_offer_actor_ref(*player, offer_actor),
                mutation: rewrite_offer_player_mutation(mutation, offer_actor),
                duration: duration.clone(),
            },
            v2::Effect::DealDamage {
                source,
                target,
                amount,
                divided_by,
            } => v2::Effect::DealDamage {
                source: source.clone(),
                target: rewrite_offer_subject_ref(target, offer_actor),
                amount: rewrite_offer_value_expr(amount, offer_actor),
                divided_by: *divided_by,
            },
            v2::Effect::CreateToken {
                controller,
                count,
                spec,
                modifiers,
            } => v2::Effect::CreateToken {
                controller: rewrite_offer_actor_ref(*controller, offer_actor),
                count: rewrite_offer_value_expr(count, offer_actor),
                spec: spec.clone(),
                modifiers: modifiers.clone(),
            },
            other => other.clone(),
        })
        .collect()
}

/// Lower `[StartingWith(start_player, [Optional(EachPlayer, [MutatePlayer(EachPlayer, PayCost(PayAnyAmountLife))])]), RepeatProcess(until: Not(PlayerPaysCost(AnyPlayer, PayAnyAmountLife)))]`
/// (e.g. Plague of Vermin): resets a per-player cumulative life-paid track, then loops in turn order
/// starting with `start_player` prompting each player to pay 0..=max(0, life) until a full round
/// completes with no player paying life. Records `ctx.per_player_life_paid_track` for follow-up
/// `PriorActionCount(LifeLostThisWay)` expressions.
pub(crate) fn try_lower_repeat_starting_with_pay_life_loop(
    process: &[v2::Effect],
    until_cond: &v2::ConditionExpr,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let v2::ConditionExpr::Not(inner_until) = until_cond else {
        return Ok(false);
    };
    if !matches!(
        inner_until.as_ref(),
        v2::ConditionExpr::PlayerPaysCost {
            player: v2::PlayerRef::AnyPlayer,
            cost,
            scale: None,
        } if matches!(cost.as_ref(), v2::Cost::PayAnyAmountLife)
    ) {
        return Ok(false);
    }
    let [
        v2::Effect::StartingWith {
            player: start_player,
            body: start_body,
        },
    ] = process
    else {
        return Ok(false);
    };
    let [
        v2::Effect::Optional {
            actor: v2::PlayerRef::EachPlayer,
            body: opt_body,
        },
    ] = start_body.as_slice()
    else {
        return Ok(false);
    };
    let [
        v2::Effect::MutatePlayer {
            player: v2::PlayerRef::EachPlayer,
            mutation: v2::PlayerMutation::PayCost(v2::Cost::PayAnyAmountLife),
            duration: v2::Duration::Instant,
        },
    ] = opt_body.as_slice()
    else {
        return Ok(false);
    };
    let players_order = match start_player {
        v2::PlayerRef::You => PlayerSelector::Union(vec![
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            PlayerSelector::Group(AffectedPlayers::EachOpponent),
        ]),
        v2::PlayerRef::ActivePlayer => PlayerSelector::Group(AffectedPlayers::EachPlayer),
        _ => return Ok(false),
    };

    let track_id = ctx.alloc_binding()?;
    let player_track_name = format!("v2:bid_life_paid:{}", track_id.0);
    let round_track_name = format!("v2:bid_life_round:{}", track_id.0);
    let loop_ps = PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer);
    let player_track_key = spellwake_engine::toolbox::StateTrackKeySpec {
        scope: spellwake_engine::toolbox::StateTrackScope::Player(Box::new(loop_ps.clone())),
        name: player_track_name.clone(),
    };
    let round_track_key = spellwake_engine::toolbox::StateTrackKeySpec {
        scope: spellwake_engine::toolbox::StateTrackScope::Global,
        name: round_track_name,
    };

    // Reset per-player cumulative track before the bidding loop so repeat casts start fresh.
    acc.push(Instruction::ForEachPlayerQuery {
        selector: Box::new(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
        bind_player: BindingId::LOOP_PLAYER,
        body: Box::new(ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::UpdateStateTrack {
                key: Box::new(player_track_key.clone()),
                op: spellwake_engine::toolbox::StateTrackOp::SetInt(Box::new(
                    EngineValueExpr::literal(0),
                )),
            }],
        )),
    });

    // Per-player step: choose 0..=max(0, life); if > 0, pay that much life and accumulate tracks.
    let choice_slot = ctx.alloc_binding()?;
    let life_expr =
        EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerLife(ResolvingPlayer::LoopPlayer));
    let max_life_expr = EngineValueExpr::conditional(
        life_expr.clone(),
        Comparison::Greater,
        EngineValueExpr::literal(0),
        life_expr,
        EngineValueExpr::literal(0),
    );
    let mut per_player_ops = Vec::with_capacity(5);
    per_player_ops.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser: loop_ps.clone(),
        domain: PromptDomain::Number {
            min: Box::new(EngineValueExpr::literal(0)),
            max: Box::new(max_life_expr),
        },
        category: ChoiceCategory::Generic,
        bind_to: choice_slot,
        bind_unchosen: None,
        tag_partition: None,
        auto_resolve_trivial: true,
        option_branches: Vec::new(),
    })));
    let branch_idx = per_player_ops.len();
    per_player_ops.push(Instruction::BranchCondition {
        condition: Box::new(EngineConditionExpr::Resolution(Box::new(
            spellwake_engine::program::ResolutionCondition {
                left: EngineValueExpr::BoundInt(choice_slot),
                comparison: Comparison::Greater,
                right: EngineValueExpr::literal(0),
            },
        ))),
        destination: 0,
    });
    let mut pay_spec = AdjustLifeSpec::pay(loop_ps, EngineValueExpr::BoundInt(choice_slot));
    pay_spec.bind_amount = Some(choice_slot);
    per_player_ops.push(Instruction::AdjustLife(Box::new(pay_spec)));
    per_player_ops.push(Instruction::UpdateStateTrack {
        key: Box::new(player_track_key),
        op: spellwake_engine::toolbox::StateTrackOp::AddInt(Box::new(EngineValueExpr::BoundInt(
            choice_slot,
        ))),
    });
    per_player_ops.push(Instruction::UpdateStateTrack {
        key: Box::new(round_track_key.clone()),
        op: spellwake_engine::toolbox::StateTrackOp::AddInt(Box::new(EngineValueExpr::BoundInt(
            choice_slot,
        ))),
    });
    let end_idx = per_player_ops.len();
    if let Instruction::BranchCondition { destination, .. } = &mut per_player_ops[branch_idx] {
        *destination = end_idx;
    }

    let round_body = ExecutableBody::new(
        BodyTarget::None,
        vec![
            Instruction::UpdateStateTrack {
                key: Box::new(round_track_key.clone()),
                op: spellwake_engine::toolbox::StateTrackOp::SetInt(Box::new(
                    EngineValueExpr::literal(0),
                )),
            },
            Instruction::ForEachPlayerQuery {
                selector: Box::new(players_order),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(ExecutableBody::new(BodyTarget::None, per_player_ops)),
            },
        ],
    );
    acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec {
        body: round_body,
        count: None,
        continue_if: Some(EngineConditionExpr::Resolution(Box::new(
            spellwake_engine::program::ResolutionCondition {
                left: EngineValueExpr::StateTrackInt(Box::new(round_track_key)),
                comparison: Comparison::Greater,
                right: EngineValueExpr::literal(0),
            },
        ))),
        check_before_first: false,
        optional_repeat_by: None,
        reset_continue_slot: None,
        player_rebind: None,
        max_iterations: 256,
        completed_iterations: 0,
    })));
    ctx.per_player_life_paid_track = Some(player_track_name);
    Ok(true)
}

/// Lower the optional damage source of a `PreventDamage` effect into
/// `(source_filter, source_is_target, source_chosen_object, bound_source_selector)`.
pub(super) fn lower_prevent_damage_source(
    source: Option<&v2::SubjectRef>,
    allow_prevent_it_as_self: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Option<EngineObjectFilter>, bool, bool, Option<ObjectQuery>)> {
    match source {
        None => Ok((None, false, false, None)),
        Some(v2::SubjectRef::SelfObject) => {
            Ok((Some(EngineObjectFilter::self_object()), false, false, None))
        }
        Some(v2::SubjectRef::GrantingSource) => {
            Ok((None, true, false, Some(ObjectQuery::GrantingSource)))
        }
        Some(v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Group(f)) => {
            effect::register_filter_player_targets(f, acc, ctx)?;
            Ok((
                Some(filter::lower_object_filter(f, ctx)?),
                false,
                false,
                None,
            ))
        }
        Some(subj @ v2::SubjectRef::TargetObject { .. }) => {
            let (bt, tc) = atoms::lower_subject_to_target(subj, ctx)?;
            acc.register_target(bt, tc)?;
            ctx.has_object_target = true;
            Ok((None, true, false, None))
        }
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject,
        )) if ctx.in_loop_object.is_some() => Ok((
            None,
            true,
            false,
            ctx.in_loop_object.map(ObjectQuery::Bound),
        )),
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::SameTarget,
        )) if acc.target_set && ctx.has_object_target => Ok((None, true, false, None)),
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCreature | v2::AnaphoraRef::ThatPermanent,
        )) if allow_prevent_it_as_self => {
            Ok((Some(EngineObjectFilter::self_object()), false, false, None))
        }
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::ThatSource | v2::AnaphoraRef::ThatObject,
        )) if !ctx.has_object_target
            && ctx.last_moved_binding.is_none()
            && ctx.in_loop_object.is_none()
            && !ctx.in_trigger =>
        {
            Ok((None, false, true, None))
        }
        Some(_) => Err(LoweringError::Unsupported("v2:prevent-damage-source")),
    }
}

/// Lower `If <subject> doesn't have "<ability>", it gains that ability` (e.g. Musician):
/// tracks a deterministic per-object state track keyed by the granted ability so repeated
/// activations on the same permanent do not grant duplicate copies of the ability.
pub(super) fn try_lower_dedup_grant_ability_branch(
    cond: &v2::ConditionExpr,
    then_body: &[v2::Effect],
    else_body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if !else_body.is_empty() {
        return Ok(false);
    }
    let v2::ConditionExpr::Not(inner) = cond else {
        return Ok(false);
    };
    let v2::ConditionExpr::SubjectCheck {
        subject: cond_subj,
        kind: v2::SubjectConditionKind::HasAbilityText(cond_face),
    } = inner.as_ref()
    else {
        return Ok(false);
    };
    let [
        v2::Effect::MutateObject {
            subject: mut_subj,
            mutation: v2::ObjectMutation::GrantAbility(grant_face),
            ..
        },
    ] = then_body
    else {
        return Ok(false);
    };
    if cond_subj.as_ref() != mut_subj || cond_face != grant_face {
        return Ok(false);
    }

    // Resolve the object query for the per-object deduplication track.
    let track_query = match mut_subj {
        v2::SubjectRef::SelfObject => ObjectQuery::Source,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::SameTarget,
        ) if ctx.in_loop_object.is_some() => {
            ObjectQuery::Bound(ctx.in_loop_object.expect("checked is_some"))
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::SameTarget,
        ) if acc.target_set => ObjectQuery::Targets,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject,
        ) if ctx.in_trigger && ctx.trigger_has_object_subject => ObjectQuery::TriggerSubject,
        _ => return Ok(false),
    };

    // Deterministic FNV-1a 64-bit hash of the granted ability IR so multiple sources granting
    // the exact same ability share one per-object deduplication key.
    let sig = format!("{grant_face:?}");
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in sig.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let track_key = spellwake_engine::toolbox::StateTrackKeySpec {
        scope: spellwake_engine::toolbox::StateTrackScope::Object(Box::new(track_query)),
        name: format!("dedup_grant_ability:{hash:016x}"),
    };

    let branch_idx = acc.instructions.len();
    acc.push(Instruction::BranchCondition {
        condition: Box::new(EngineConditionExpr::from_resolution(
            spellwake_engine::program::ResolutionCondition {
                left: EngineValueExpr::StateTrackInt(Box::new(track_key.clone())),
                comparison: Comparison::Equal,
                right: EngineValueExpr::literal(0),
            },
        )),
        destination: 0,
    });
    effect::lower_effects_into(then_body, acc, ctx)?;
    acc.push(Instruction::UpdateStateTrack {
        key: Box::new(track_key),
        op: spellwake_engine::toolbox::StateTrackOp::SetInt(Box::new(EngineValueExpr::literal(1))),
    });
    let after_idx = acc.instructions.len();
    if let Instruction::BranchCondition { destination, .. } = &mut acc.instructions[branch_idx] {
        *destination = after_idx;
    }
    Ok(true)
}

/// Lower `For each <filter> <target_player> controls in excess of the number you control,
/// choose a <filter> that player controls, then the chosen permanents phase out`
/// (CR 702.26a / 608.2c, e.g. `Equipoise`).
pub(super) fn lower_for_each_excess_over_your_filter(
    target_player: v2::PlayerRef,
    domain_filter: &v2::ObjectFilter,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let target_rp = match target_player {
        v2::PlayerRef::TargetPlayer => {
            if !acc.target_set {
                acc.register_target(
                    BodyTarget::Player {
                        opponents_only: false,
                    },
                    v2::TargetCount::Exact(1),
                )?;
            }
            ResolvingPlayer::TargetPlayer
        }
        v2::PlayerRef::TargetOpponent => {
            if !acc.target_set {
                acc.register_target(
                    BodyTarget::Player {
                        opponents_only: true,
                    },
                    v2::TargetCount::Exact(1),
                )?;
            }
            ResolvingPlayer::TargetPlayer
        }
        other => atoms::lower_resolving_player(other, acc, ctx)?,
    };
    let prev_last_player = ctx.last_player_target.replace(target_rp);
    let res = (|| {
        let [
            v2::Effect::PromptChoice {
                chooser,
                kind: v2::ChoiceKind::ChooseObject(v2::SubjectRef::Group(choose_flt)),
            },
            v2::Effect::MutateObject {
                subject:
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::SameTarget
                        | v2::AnaphoraRef::ThosePermanents
                        | v2::AnaphoraRef::Them,
                    ),
                mutation: v2::ObjectMutation::StateAction(v2::ObjectStateAction::PhaseOut),
                duration: v2::Duration::Instant,
            },
        ] = body
        else {
            return Err(LoweringError::Unsupported(
                "v2:stage4c:for-each-excess-over-your-filter",
            ));
        };
        let domain_ef = filter::lower_object_filter(domain_filter, ctx)?;
        let target_count = EngineValueExpr::Count {
            zone: spellwake_engine::program::ValueZone::Battlefield,
            filter: Box::new(domain_ef),
            controller_scope: Some(target_rp),
        };
        let your_count = EngineValueExpr::Count {
            zone: spellwake_engine::program::ValueZone::Battlefield,
            filter: Box::new(domain_ef),
            controller_scope: Some(ResolvingPlayer::Controller),
        };
        let excess_expr = EngineValueExpr::Sub(Box::new(target_count), Box::new(your_count));
        let choose_ef = filter::lower_object_filter(choose_flt, ctx)?;
        let chooser_sel = effect::lower_player_selector(*chooser, acc, ctx)?;
        emit_object_mutation_selected(
            ObjectQuery::ZoneScan {
                zone: QueryZone::Battlefield,
                filter: Box::new(choose_ef),
                slice: QuerySlice::All,
            },
            ZoneSelection::Prompt {
                chooser: chooser_sel,
                min: Box::new(excess_expr.clone()),
                max: Box::new(excess_expr),
                constraint: None,
                category: ChoiceCategory::Generic,
                hidden: false,
            },
            EngineObjectMutation::Orientation(OrientationOp::PhaseOut),
            acc,
            ctx,
        )
    })();
    ctx.last_player_target = prev_last_player;
    res
}

/// Rewrite `StepOwner::ThatPlayer` and body `PlayerRef::ThatPlayer` references in a granted
/// triggered ability to `ChosenPlayer` so the outer effect can bind the referenced player via
/// `ApplyContinuousSpec::record_chosen_player` (`entry_player_choices`, e.g. `Takklemaggot`).
fn rewrite_granted_that_player_to_chosen(face: &mut v2::CompiledFaceV2) -> bool {
    let mut changed = false;
    for ab in &mut face.abilities {
        if let v2::Ability::Triggered { trigger, body } = ab {
            let mut trig_had_that = false;
            for ev in &mut trigger.events {
                if let v2::TriggerEvent::StepBegins { owner, .. } = ev
                    && *owner == v2::StepOwner::ThatPlayer
                {
                    *owner = v2::StepOwner::ChosenPlayer;
                    trig_had_that = true;
                }
            }
            if trig_had_that {
                changed = true;
                for eff in body {
                    rewrite_that_player_in_effect(eff);
                }
            }
        }
    }
    changed
}

fn rewrite_that_player_in_effect(eff: &mut v2::Effect) {
    match eff {
        v2::Effect::DealDamage { target, .. } => {
            if let v2::SubjectRef::Player(p) = target
                && *p == v2::PlayerRef::ThatPlayer
            {
                *p = v2::PlayerRef::ChosenPlayer;
            }
        }
        v2::Effect::MutatePlayer { player, .. } => {
            if *player == v2::PlayerRef::ThatPlayer {
                *player = v2::PlayerRef::ChosenPlayer;
            }
        }
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::Unless { body, .. } => {
            for inner in body {
                rewrite_that_player_in_effect(inner);
            }
        }
        _ => {}
    }
}

fn filter_is_non_battlefield_for_assimilate(flt: &v2::ObjectFilter) -> bool {
    let has_non_bf_zone = !flt.zones.is_empty()
        && flt
            .zones
            .iter()
            .all(|z| z.zone != v2::ZoneKind::Battlefield);
    let has_non_bf_pred = flt.predicates.iter().any(|p| {
        matches!(
            p,
            v2::FilterPredicate::AffectedByPriorAction(
                v2::PriorActionKind::ExiledThisWay
                    | v2::PriorActionKind::RevealedThisWay
                    | v2::PriorActionKind::MilledThisWay
                    | v2::PriorActionKind::DiscardedThisWay
            ) | v2::FilterPredicate::AmongPriorCards
        )
    });
    has_non_bf_zone
        || has_non_bf_pred
        || flt.flags.contains(v2::FilterFlags::EXILED_WITH_SELF)
        || flt.any_card
}

fn subject_is_non_battlefield_for_assimilate(
    subject: &v2::SubjectRef,
    _ctx: &LowerCtx<'_>,
) -> bool {
    match subject {
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::ThoseCards) => true,
        v2::SubjectRef::TargetObject { filter, .. }
        | v2::SubjectRef::Counted { filter, .. }
        | v2::SubjectRef::Group(filter)
        | v2::SubjectRef::All(filter)
        | v2::SubjectRef::Each(filter) => filter_is_non_battlefield_for_assimilate(filter),
        _ => false,
    }
}

pub(super) fn lower_plays_chosen_card_if_able(
    player: v2::PlayerRef,
    land_mana_abilities_only: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let caster = atoms::lower_player_ref(player, acc, ctx)?;
    let query = match ctx.last_moved_binding {
        Some(slot) => ObjectQuery::Bound(slot),
        None => ObjectQuery::LastMoved,
    };
    let cast_as_spell_slot = ctx.alloc_binding()?;
    ctx.bindings.last_played_as_spell_binding = Some(cast_as_spell_slot);
    let mut spec =
        spellwake_engine::toolbox::ImmediateCastSpec::new(query, caster, false, false, true);
    spec.land_mana_abilities_only = land_mana_abilities_only;
    spec.bind_cast_as_spell = Some(cast_as_spell_slot);
    acc.push(Instruction::StackOp(Box::new(StackOpSpec::immediate_cast(
        spec,
    ))));
    Ok(())
}

#[cfg(test)]
mod name_tests {
    use super::*;
    #[test]
    fn filtered_name_retains_shared_mana_value_and_type_requirements() {
        use spellwake_oracle_compiler::ast::{CardTypeMask, SupertypeMask};
        let vocab =
            CreatureTypeVocabulary::new("name-test".into(), [0; 32], vec!["Human".to_owned()])
                .unwrap();
        let mut ctx = LowerCtx::new(&vocab, "Test", "Test");
        let mut acc = BodyAcc::new();
        let mut filter = v2::ObjectFilter {
            all_types: CardTypeMask::CREATURE,
            required_supertypes: SupertypeMask::LEGENDARY,
            any_card: true,
            predicates: vec![v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::ManaValue,
                reference: Box::new(v2::SubjectRef::SelfObject),
                negated: false,
            }],
            ..Default::default()
        };
        let instruction = |filter| v2::PlayerMutation::ChooseFilteredCardName {
            filter: Box::new(filter),
        };
        lower_player_mutation(
            v2::PlayerRef::You,
            &instruction(filter.clone()),
            &v2::Duration::Instant,
            &mut acc,
            &mut ctx,
        )
        .unwrap();
        let [Instruction::PromptChoice(spec)] = acc.instructions.as_slice() else {
            panic!("expected a naming prompt")
        };
        let PromptDomain::CardName {
            nonland_only: false,
            filter: Some(restrictions),
        } = &spec.domain
        else {
            panic!("lost the name restrictions");
        };
        assert_eq!(restrictions.required, ["Legendary", "Creature"]);
        assert!(restrictions.mana_value.is_some());

        filter.tapped = Some(true);
        assert!(
            lower_player_mutation(
                v2::PlayerRef::You,
                &instruction(filter),
                &v2::Duration::Instant,
                &mut acc,
                &mut ctx
            )
            .is_err()
        );
    }
}
