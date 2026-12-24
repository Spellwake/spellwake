//! Strictly-typed `v2::ir` token creation and object-copy lowering.
//!
//! Lowers `v2::TokenSpec`, `v2::PredefinedToken`, `v2::CopyException`, and
//! `v2::Effect::CopyObject` into native `spellwake_engine` token definitions,
//! `Instruction::CreateTokens`, `MutateObjectSpec::create_token_copy`, and
//! `Instruction::StackOp` without raw text inspection.

use std::collections::{BTreeMap, BTreeSet};

use spellwake_contracts::{
    RulesInteger,
    creature_types::{CreatureTypeId, CreatureTypeVocabulary},
    names::EnglishCardName,
};
use spellwake_engine::{
    activated::{
        ActivatedAbility, ActivatedAbilityId, ActivationRestriction, DiscardCostMode, SourceCost,
    },
    attachment::{AttachmentKind, EnchantRestriction},
    characteristics::{
        AbilityChange, Color, ControllerSelector, DefiningPart, DefiningParts,
        InstructionSubtypeOperand, KeywordAbility, NumericExpression, NumericPair,
        PermanentSelector, PowerToughness, PrintedPowerToughness, PrintedStat, ResolvedDuration,
        ResolvedPartSpec, ResolvedPartsSpec, StaticAbilityId, StaticContinuousAbility, StaticPart,
        StaticParts, SubtypeOperation, TypeChangeSpec, TypeOperation,
    },
    effects::CounterKind as EngineCounterKind,
    land::LandType,
    mana::{
        ManaAbility, ManaAbilityId, ManaCost, ManaOutput, ManaOutputModifier, ManaRestriction,
        ManaSacrificeCost, ManaType,
    },
    program::{
        AffectedPlayers, ArtifactSubtype, BodyTarget, CardType, Comparison, CopyExceptions,
        DiesTriggerMode, EnchantmentSubtype, EntryCounterAbility, ExecutableBody, Instruction,
        LibrarySearch, MoveSubjectRef, ObjectFilter as EngineObjectFilter, ObjectStatKind,
        PermanentDefinition, PlayerStatExpr, Program, ProgramKind, ResolutionCondition,
        ResolvingPlayer, SearchBattlefieldPostEntry, SearchCardMatcher, SearchCount,
        SearchDestination, SearchSource, StackCopyTarget, TriggerEvent, TriggerGrouping,
        TriggerSpec, TriggeredAbility, TriggeredAbilityId, ValueExpr as EngineValueExpr,
        ValueObjectRef,
    },
    token::{
        AttackingDefenderScope, TokenCreation, TokenDefinition, TokenName, TokenRecipients,
        TokenSize, TokenSubtype,
    },
    toolbox::{
        AdjustLifeSpec, ApplyContinuousSpec, BindingId, CopyPtTransform, CounterOp, DrawCardsSpec,
        MutateObjectSpec, MutatePlayerSpec, ObjectMutation as EngineObjectMutation, ObjectQuery,
        OrientationOp, PlayerSelector, QuerySlice, QueryZone, StackOpSpec, TokenCopyModification,
        TokenCopySpec, ZoneDest as EngineZoneDest, ZoneOpSpec,
    },
};
use spellwake_oracle_compiler::{ast, v2::ir as v2};

use crate::v2_lowering::{
    atoms, card,
    ctx::{BodyAcc, LowerCtx},
    effect,
    error::{LowerResult, LoweringError},
    keywords as kw_lowering, value,
};

/// Lower `Effect::CreateToken` into `Instruction::CreateTokens` or an attached Aura token op.
pub(crate) fn lower_token_creation(
    controller: v2::PlayerRef,
    count: &v2::ValueExpr,
    spec: &v2::TokenSpec,
    modifiers: &v2::EntryModifiers,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if modifiers.combined_into_one || modifiers.as_shields {
        return Err(LoweringError::Unsupported("v2:entry-modifiers-exotic"));
    }
    if matches!(controller, v2::PlayerRef::Targeted { .. }) && !ctx.in_loop_player {
        let selector = atoms::lower_player_ref(controller, acc, ctx)?;
        let prev_loop = ctx.in_loop_player;
        ctx.in_loop_player = true;
        let mut sub_acc = BodyAcc::new();
        let res = lower_token_creation(
            v2::PlayerRef::ThatPlayer,
            count,
            spec,
            modifiers,
            &mut sub_acc,
            ctx,
        );
        ctx.in_loop_player = prev_loop;
        res?;
        if sub_acc.target_set {
            return Err(LoweringError::Unsupported(
                "v2:token-targeted-player-nested-target",
            ));
        }
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(selector),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(ExecutableBody::new(BodyTarget::None, sub_acc.instructions)),
        });
        return Ok(());
    }
    if controller == v2::PlayerRef::EachPlayer
        && !ctx.in_loop_player
        && ctx.per_player_life_paid_track.is_some()
        && matches!(
            count,
            v2::ValueExpr::PriorActionCount(v2::PriorActionKind::LifeLostThisWay)
        )
    {
        let prev_loop = ctx.in_loop_player;
        ctx.in_loop_player = true;
        let mut sub_acc = BodyAcc::new();
        let res = lower_token_creation(
            v2::PlayerRef::ThatPlayer,
            count,
            spec,
            modifiers,
            &mut sub_acc,
            ctx,
        );
        ctx.in_loop_player = prev_loop;
        res?;
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(ExecutableBody::new(BodyTarget::None, sub_acc.instructions)),
        });
        return Ok(());
    }
    match spec {
        v2::TokenSpec::CopyOf { source, exceptions } => lower_copy_object_inner(
            controller, source, count, modifiers, exceptions, false, acc, ctx,
        ),
        v2::TokenSpec::Predefined(kind) => {
            lower_predefined_token_creation(controller, count, *kind, modifiers, acc, ctx)
        }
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
            chosen_color,
            chosen_creature_type,
            name_choices,
        } => lower_custom_token_creation(
            controller,
            count,
            power.as_ref(),
            toughness.as_ref(),
            *colors,
            un_colors,
            *card_types,
            *supertypes,
            subtypes,
            keywords,
            abilities,
            name.as_deref(),
            *chosen_color,
            *chosen_creature_type,
            name_choices,
            modifiers,
            acc,
            ctx,
        ),
    }
}

/// Lower `Effect::CopyObject` into either stack copy (`Instruction::StackOp`) or token copy
/// (`MutateObjectSpec::create_token_copy`).
pub(crate) fn lower_copy_object(
    actor: v2::PlayerRef,
    subject: &v2::SubjectRef,
    count: &v2::ValueExpr,
    modifiers: &v2::EntryModifiers,
    exceptions: &[v2::CopyException],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    lower_copy_object_inner(actor, subject, count, modifiers, exceptions, true, acc, ctx)
}

// Parameters mirror `lower_copy_object` plus the explicit stack-copy admission flag.
#[allow(clippy::too_many_arguments)]
fn lower_copy_object_inner(
    actor: v2::PlayerRef,
    subject: &v2::SubjectRef,
    count: &v2::ValueExpr,
    modifiers: &v2::EntryModifiers,
    exceptions: &[v2::CopyException],
    allow_stack_copy: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if allow_stack_copy
        && let Some(stack_op) =
            try_lower_stack_copy(actor, subject, count, modifiers, exceptions, acc, ctx)?
    {
        acc.push(Instruction::StackOp(Box::new(stack_op)));
        return Ok(());
    }

    if modifiers.face_down {
        return Err(LoweringError::Unsupported("v2:token-copy-face-down"));
    }
    if modifiers.transformed {
        return Err(LoweringError::Unsupported("v2:token-copy-transformed"));
    }
    let attach_to = match &modifiers.attached_to {
        Some(host_subj) => Some(Box::new(atoms::lower_subject_to_query(
            host_subj, acc, ctx,
        )?)),
        None => None,
    };

    let named_donor = match subject {
        v2::SubjectRef::Group(filter)
            if filter.zones.is_empty()
                && filter.any_card
                && filter.predicates.as_slice() == [v2::FilterPredicate::OfChosenName] =>
        {
            ctx.bindings.last_chosen_card_name_binding
        }
        _ => None,
    };
    let raw_source = if named_donor.is_some() {
        // The creating ability owns this mutation. Its name binding supplies the donor.
        ObjectQuery::Source
    } else if let v2::SubjectRef::OneOfThem(val_expr) = subject {
        let pool_q = if let Some(slot) = ctx.resolve_one_of_them_binding() {
            ObjectQuery::Bound(slot)
        } else if let Some(slot) = ctx.last_moved_binding {
            ObjectQuery::Bound(slot)
        } else if acc.target_set && atoms::target_is_object_like(&acc.target) {
            ObjectQuery::Targets
        } else if ctx.in_trigger && ctx.trigger_is_spell_cast {
            ObjectQuery::TriggeringSpellTargets {
                filter: ctx.intervening_if_object_filter.map(Box::new),
            }
        } else if ctx.in_trigger && ctx.trigger_has_object_subject {
            ObjectQuery::TriggerSubject
        } else if ctx.link_exiles_to_source {
            ObjectQuery::LinkedExile { group: None }
        } else {
            return Err(LoweringError::Unsupported("v2:subject:one-of-them"));
        };
        effect::register_value_expr_player_targets(val_expr, acc, ctx)?;
        let amt = value::lower_value_expr(val_expr, ctx)?;
        let chosen_slot = ctx.alloc_binding()?;
        acc.push(Instruction::PromptChoice(Box::new(
            spellwake_engine::toolbox::PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: spellwake_engine::toolbox::PromptDomain::Objects {
                    query: pool_q,
                    min: Box::new(amt.clone()),
                    max: Box::new(amt),
                    constraint: None,
                    max_total_power: None,
                    min_total_power: None,
                    hidden: false,
                    append_bindings: false,
                },
                category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                bind_to: chosen_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            },
        )));
        ObjectQuery::Bound(chosen_slot)
    } else if matches!(subject, v2::SubjectRef::Anaphora(_))
        && let Some(loop_slot) = ctx.in_loop_object
        && attach_to.as_deref() == Some(&ObjectQuery::Bound(loop_slot))
        && (ctx.last_moved_binding.is_some() || acc.target_set)
    {
        let prev_loop = ctx.in_loop_object.take();
        let res = atoms::lower_subject_to_query(subject, acc, ctx);
        ctx.in_loop_object = prev_loop;
        res?
    } else {
        atoms::lower_subject_to_query(subject, acc, ctx)?
    };
    let source = if raw_source.to_move_subject().is_some() {
        raw_source
    } else {
        acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
            raw_source,
            EngineZoneDest::None,
        ))));
        ObjectQuery::LastMoved
    };
    effect::register_value_expr_player_targets(count, acc, ctx)?;
    let amount = value::lower_value_expr(count, ctx)?;

    let mut copy_spec = TokenCopySpec {
        count: amount,
        recipients: TokenRecipients::Controller,
        enters_tapped: modifiers.tapped,
        enters_attacking: modifiers.attacking,
        haste: false,
        sacrifice_at_end_step: false,
        exile_at_end_step: false,
        nonlegendary: false,
        extra_types: BTreeSet::new(),
        extra_subtypes: BTreeSet::new(),
        extra_keywords: BTreeSet::new(),
        override_pt: None,
        extra_colors: BTreeSet::new(),
        override_colors: None,
        strip_mana_cost: false,
        defender_scope: AttackingDefenderScope::AnyLegal,
        extra_activated: Vec::new(),
        extra_triggered: Vec::new(),
        extra_static: Vec::new(),
        extra_mana: Vec::new(),
        extra_counters: Vec::new(),
        keep_name: false,
        replace_subtypes: false,
        replace_types: false,
        extra_supertypes: BTreeSet::new(),
        override_name: None,
        attach_to,
        mod_ext: TokenCopyModification {
            named_donor,
            ..TokenCopyModification::default()
        },
    };

    if let Some((counter_kind, counter_count)) = &modifiers.with_counter {
        let engine_kind = atoms::lower_counter_kind(counter_kind)?;
        let n = u8::try_from(*counter_count)
            .map_err(|_| LoweringError::Unsupported("v2:token-copy-counter-count-overflow"))?;
        if n == 0 {
            return Err(LoweringError::Unsupported("v2:token-copy-zero-counters"));
        }
        copy_spec.extra_counters.push((engine_kind, n));
    }

    apply_copy_exceptions_to_token_copy(exceptions, &mut copy_spec, ctx)?;

    emit_with_token_recipients(actor, acc, ctx, |recipients| {
        let mut spec = copy_spec.clone();
        spec.recipients = recipients;
        Instruction::MutateObject(Box::new(MutateObjectSpec::create_token_copy(
            source.clone(),
            Box::new(spec),
        )))
    })
}

/// Lower a well-known MTG predefined token (`v2::PredefinedToken`) into a validated
/// [`TokenDefinition`].
pub(crate) fn lower_predefined_token_def(
    kind: v2::PredefinedToken,
    vocab: &CreatureTypeVocabulary,
) -> LowerResult<TokenDefinition> {
    let (program, name) = build_predefined_token_program(kind, vocab)?;
    TokenDefinition::new(program, name, vocab)
        .map_err(|_| LoweringError::Unsupported("v2:predefined-token-validation-failed"))
}

/// Lower a static (non-dynamic-size, unattached) `v2::TokenSpec` into a validated
/// [`TokenDefinition`] for static bonus-token replacement rules (e.g. Chatterfang, Queen Allenal).
pub(crate) fn lower_static_token_def(
    spec: &v2::TokenSpec,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<TokenDefinition> {
    match spec {
        v2::TokenSpec::Predefined(kind) => lower_predefined_token_def(*kind, ctx.vocab),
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
            chosen_color,
            chosen_creature_type,
            name_choices,
        } => {
            if !name_choices.is_empty() {
                return Err(LoweringError::Unsupported("v2:token:name-choices"));
            }
            let mut dummy_acc = BodyAcc::new();
            let (definition, base_size, is_aura) = build_custom_token_definition(
                power.as_ref(),
                toughness.as_ref(),
                *colors,
                un_colors,
                *card_types,
                *supertypes,
                subtypes,
                keywords,
                abilities,
                None,
                name.as_deref(),
                &mut dummy_acc,
                ctx,
            )?;
            let definition = definition
                .with_source_chosen_color(*chosen_color)
                .with_source_chosen_creature_type(*chosen_creature_type);
            if base_size.is_some()
                || is_aura
                || dummy_acc.target_set
                || !dummy_acc.instructions.is_empty()
            {
                return Err(LoweringError::Unsupported(
                    "v2:replacement-token-bonus-spec",
                ));
            }
            Ok(definition)
        }
        v2::TokenSpec::CopyOf { .. } => Err(LoweringError::Unsupported(
            "v2:replacement-token-bonus-spec",
        )),
    }
}

/// Lower `v2::CopyException` clauses into [`CopyExceptions`] for Layer 1 permanent copy effects.
pub(crate) fn lower_copy_exceptions(
    exceptions: &[v2::CopyException],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<CopyExceptions> {
    let mut out = CopyExceptions::default();
    for exc in exceptions {
        match exc {
            v2::CopyException::AddKeywords(kws) => {
                let parts = kw_lowering::lower_granted_keywords(kws, ctx)?;
                if parts.ability_change.granted_toxic.is_some()
                    || parts.ability_change.grants_unblockable
                    || parts.ability_change.doesnt_untap
                    || parts.ability_change.removal.is_some()
                    || !parts.ability_change.removed_keywords.is_empty()
                    || !parts.ability_change.suppressed_keywords.is_empty()
                    || parts.ability_change.suppressed_activations.is_some()
                {
                    return Err(LoweringError::Unsupported(
                        "v2:copy-exception-unsupported-keyword-grant",
                    ));
                }
                out.extra_keywords
                    .extend(parts.ability_change.granted_keywords);
                for ctk in parts.ability_change.granted_combat_keywords {
                    out.extra_triggered.push(TriggeredAbility::combat_keyword(
                        ctx.alloc_triggered_id(),
                        ctk,
                    ));
                }
                for _ in 0..parts.ability_change.granted_exalted {
                    out.extra_triggered
                        .push(TriggeredAbility::exalted(ctx.alloc_triggered_id()));
                }
                out.extra_triggered
                    .extend(parts.ability_change.granted_triggers);
                out.extra_triggered.extend(parts.extra_triggers);
                if !parts.extra_activated_restricted.is_empty() {
                    return Err(LoweringError::Unsupported(
                        "v2:copy-exception-restricted-activated-keyword",
                    ));
                }
                for (mut ab, restriction) in parts.extra_activated {
                    if restriction.is_some() {
                        return Err(LoweringError::Unsupported(
                            "v2:copy-exception-restricted-activated-keyword",
                        ));
                    }
                    ab.id = ctx.alloc_activated_id();
                    out.extra_activated.push(ab);
                }
            }
            v2::CopyException::NotLegendary => {
                out.nonlegendary = true;
            }
            v2::CopyException::AddTypes(mask) => {
                out.extra_types.extend(atoms::lower_card_type_set(*mask));
            }
            v2::CopyException::AddAbility(face) => {
                let granted = card::lower_granted_face(face, ctx)?;
                if !granted.static_conditions.is_empty() {
                    return Err(LoweringError::Unsupported(
                        "v2:granted:auxiliary-program-state",
                    ));
                }
                if !granted.zone_replacements.is_empty() {
                    return Err(LoweringError::Unsupported("v2:granted:replacements"));
                }
                if !granted.mana.is_empty()
                    || !granted
                        .statics
                        .iter()
                        .all(spellwake_engine::characteristics::StaticContinuousAbility::allowed_as_additional)
                {
                    return Err(LoweringError::Unsupported(
                        "v2:copy-exception-static-or-mana-ability",
                    ));
                }
                out.extra_keywords.extend(granted.keywords);
                out.extra_activated.extend(granted.activated);
                out.extra_triggered.extend(granted.triggered);
                out.extra_statics.extend(granted.statics);
            }
            v2::CopyException::KeepOwnName => {
                out.keep_name = true;
            }
            v2::CopyException::KeepOwnOtherAbilities => {
                out.keep_abilities = true;
            }
            v2::CopyException::SetBasePTAndTypes {
                power,
                toughness,
                subtypes,
                types,
                keep_existing_types,
            } => {
                match (power, toughness) {
                    (Some(p), Some(t)) => {
                        out.override_pt = Some(PowerToughness {
                            power: RulesInteger::from(i64::from(*p)),
                            toughness: RulesInteger::from(i64::from(*t)),
                        });
                    }
                    (None, None) => {}
                    _ => {
                        return Err(LoweringError::Unsupported("v2:copy-exception-partial-pt"));
                    }
                }
                if *keep_existing_types {
                    out.keep_types = true;
                }
                if !types.is_empty() {
                    if !*keep_existing_types {
                        out.replace_types = true;
                    }
                    out.extra_types.extend(atoms::lower_card_type_set(*types));
                }
                if !subtypes.is_empty() && !*keep_existing_types {
                    out.replace_subtypes = true;
                }
                for raw in subtypes {
                    if let Some(ct) = ctx.lookup_creature_type(raw) {
                        out.extra_creature_subtypes.insert(ct);
                    } else if let Some(art) = LowerCtx::lookup_artifact_subtype(raw) {
                        out.extra_artifact_subtypes.insert(art);
                    } else {
                        return Err(LoweringError::Unsupported(
                            "v2:copy-exception-unknown-subtype",
                        ));
                    }
                }
            }
            v2::CopyException::HasThisAbility => {
                if ctx.has_only_single_ability {
                    out.keep_abilities = true;
                } else {
                    out.keep_resolving_ability = true;
                }
            }
            v2::CopyException::EntersWithCounters { .. } => {
                return Err(LoweringError::Unsupported(
                    "v2:copy-exception-enters-with-counters",
                ));
            }
            v2::CopyException::AddKeywordsConditional { .. } => {
                return Err(LoweringError::Unsupported(
                    "v2:copy-exception-conditional-keywords",
                ));
            }
            v2::CopyException::AddSupertypes {
                supertypes,
                keep_existing_types,
            } => {
                if *keep_existing_types {
                    out.keep_types = true;
                }
                out.extra_supertypes
                    .extend(atoms::lower_supertype_set(*supertypes));
            }
            v2::CopyException::SetColor(mask) => {
                out.override_colors = Some(atoms::lower_color_set(*mask));
            }
            v2::CopyException::RemoveSubtypes(_) => {
                return Err(LoweringError::Unsupported(
                    "v2:copy-exception-remove-subtypes",
                ));
            }
            v2::CopyException::RemoveKeywords(_) => {
                return Err(LoweringError::Unsupported(
                    "v2:copy-exception-remove-keywords",
                ));
            }
            v2::CopyException::NoManaCost => {
                return Err(LoweringError::Unsupported("v2:copy-exception-no-mana-cost"));
            }
            v2::CopyException::SetName(name) => {
                out.override_name = Some(expand_copy_override_name(name, ctx.face_name));
            }
            v2::CopyException::SetColorWithKeep {
                colors,
                keep_existing,
            } => {
                let lowered = atoms::lower_color_set(*colors);
                if *keep_existing {
                    if let Some(override_set) = &mut out.override_colors {
                        override_set.extend(lowered);
                    } else {
                        out.extra_colors.extend(lowered);
                    }
                } else {
                    out.extra_colors.clear();
                    out.override_colors = Some(lowered);
                }
            }
            v2::CopyException::SetBasePTColorsAndTypes {
                power,
                toughness,
                colors,
                keep_existing_colors,
                subtypes,
                types,
                keep_existing_types,
            } => {
                match (power, toughness) {
                    (Some(p), Some(t)) => {
                        out.override_pt = Some(spellwake_engine::characteristics::PowerToughness {
                            power: RulesInteger::from(i64::from(*p)),
                            toughness: RulesInteger::from(i64::from(*t)),
                        });
                    }
                    (None, None) => {}
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:copy-exception-set-pt-colors-types",
                        ));
                    }
                }
                let lowered_colors = atoms::lower_color_set(*colors);
                if *keep_existing_colors {
                    if let Some(override_set) = &mut out.override_colors {
                        override_set.extend(lowered_colors);
                    } else {
                        out.extra_colors.extend(lowered_colors);
                    }
                } else {
                    out.extra_colors.clear();
                    out.override_colors = Some(lowered_colors);
                }
                if *keep_existing_types {
                    out.keep_types = true;
                }
                if !types.is_empty() {
                    if !*keep_existing_types {
                        out.replace_types = true;
                    }
                    out.extra_types.extend(atoms::lower_card_type_set(*types));
                }
                if !subtypes.is_empty() && !*keep_existing_types {
                    out.replace_subtypes = true;
                }
                for st in subtypes {
                    if let Some(ct_id) = ctx.lookup_creature_type(st) {
                        out.extra_creature_subtypes.insert(ct_id);
                    } else if let Some(art_st) = LowerCtx::lookup_artifact_subtype(st) {
                        out.extra_artifact_subtypes.insert(art_st);
                    } else {
                        return Err(LoweringError::Unsupported(
                            "v2:copy-exception-unknown-subtype",
                        ));
                    }
                }
            }
            v2::CopyException::DontCopyColor => {
                out.keep_colors = true;
            }
            v2::CopyException::KeepSelfPowerToughness => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:copy-exception-keep-self-power-toughness",
                ));
            }
            v2::CopyException::HalfSourcePowerToughness { .. } => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:copy-exception-half-source-power-toughness",
                ));
            }
            v2::CopyException::TotalPowerToughnessOf(_) => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:copy-exception-total-power-toughness-of",
                ));
            }
            v2::CopyException::StartingLoyalty(_) => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:copy-exception-starting-loyalty",
                ));
            }
            v2::CopyException::ConditionalExceptions { .. } => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:copy-exception-conditional-exceptions",
                ));
            }
            v2::CopyException::EntersWithAdditionalCountersOfOtherPower => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:copy-exception-enters-with-additional-counters-of-other-power",
                ));
            }
            v2::CopyException::CopyCountersFromCopied => {
                return Err(LoweringError::Unsupported(
                    "v2:copy-exception-copy-counters-from-copied",
                ));
            }
            v2::CopyException::SetColorToLoopColor => {
                return Err(LoweringError::Unsupported("v2:copy-exception-loop-color"));
            }
        }
    }
    Ok(out)
}

fn lower_token_combat_scope(
    modifiers: &v2::EntryModifiers,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<AttackingDefenderScope>> {
    if let Some(attacker) = &modifiers.blocking {
        return match attacker.as_ref() {
            v2::SubjectRef::TargetObject { .. } => {
                let (bt, tc) = atoms::lower_subject_to_target(attacker, ctx)?;
                acc.register_target(bt, tc)?;
                ctx.has_object_target = true;
                Ok(Some(AttackingDefenderScope::BlockingTarget))
            }
            v2::SubjectRef::Anaphora(_) if acc.target_set => {
                Ok(Some(AttackingDefenderScope::BlockingTarget))
            }
            v2::SubjectRef::Anaphora(_) if ctx.in_trigger && ctx.trigger_has_object_subject => {
                Ok(Some(AttackingDefenderScope::BlockingTriggerSubject))
            }
            _ => Ok(None),
        };
    }
    if !modifiers.attacking {
        return Ok(None);
    }
    if let Some((def_player, or_pw)) = modifiers.attacking_defender
        && let Ok(rp) = atoms::lower_resolving_player(def_player, acc, ctx)
    {
        return Ok(Some(if or_pw {
            AttackingDefenderScope::PlayerOrTheirPlaneswalker(rp)
        } else {
            AttackingDefenderScope::Player(rp)
        }));
    }
    Ok(Some(AttackingDefenderScope::AnyLegal))
}

fn lower_predefined_token_creation(
    controller: v2::PlayerRef,
    count: &v2::ValueExpr,
    kind: v2::PredefinedToken,
    modifiers: &v2::EntryModifiers,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if modifiers.face_down {
        return Err(LoweringError::Unsupported("v2:token-face-down"));
    }
    if modifiers.transformed {
        return Err(LoweringError::Unsupported("v2:token-transformed"));
    }

    let (mut program, name) = build_predefined_token_program(kind, ctx.vocab)?;
    if let Some((counter_kind, counter_count)) = &modifiers.with_counter {
        attach_entry_counter(&mut program, counter_kind, *counter_count)?;
    }
    let definition = TokenDefinition::new(program, name, ctx.vocab)
        .map_err(|_| LoweringError::Unsupported("v2:predefined-token-validation-failed"))?;

    if let Some(host_subj) = &modifiers.attached_to {
        return lower_attached_aura_token(
            controller, count, definition, modifiers, host_subj, acc, ctx,
        );
    }

    effect::register_value_expr_player_targets(count, acc, ctx)?;
    let amount = value::lower_value_expr(count, ctx)?;
    let attacking_defender = lower_token_combat_scope(modifiers, acc, ctx)?;

    ctx.bindings.has_created_tokens = true;
    emit_with_token_recipients(controller, acc, ctx, |recipients| {
        Instruction::CreateTokens {
            creations: vec![TokenCreation {
                enters_tapped: modifiers.tapped,
                definition: definition.clone(),
                amount: amount.clone(),
                base_size: None,
                recipients,
                attacking_defender,
            }],
        }
    })
}

// Parameters mirror the orthogonal fields of `v2::TokenSpec::Creature`.
#[allow(clippy::too_many_arguments)]
fn lower_custom_token_creation(
    controller: v2::PlayerRef,
    count: &v2::ValueExpr,
    power: Option<&v2::ValueExpr>,
    toughness: Option<&v2::ValueExpr>,
    colors: ast::ColorMask,
    un_colors: &[v2::UnColor],
    card_types_mask: ast::CardTypeMask,
    supertypes: ast::SupertypeMask,
    subtypes: &[String],
    keywords: &[v2::KeywordSpec],
    abilities: &[v2::CompiledFaceV2],
    name: Option<&str>,
    chosen_color: bool,
    chosen_creature_type: bool,
    name_choices: &[String],
    modifiers: &v2::EntryModifiers,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if modifiers.face_down {
        return Err(LoweringError::Unsupported("v2:token-face-down"));
    }
    if modifiers.transformed {
        return Err(LoweringError::Unsupported("v2:token-transformed"));
    }

    if !name_choices.is_empty() {
        let mut branches = Vec::with_capacity(name_choices.len());
        for choice in name_choices {
            let mut branch_acc = BodyAcc::new();
            let (definition, base_size, _is_aura) = build_custom_token_definition(
                power,
                toughness,
                colors,
                un_colors,
                card_types_mask,
                supertypes,
                subtypes,
                keywords,
                abilities,
                modifiers.with_counter.as_ref(),
                Some(choice.as_str()),
                &mut branch_acc,
                ctx,
            )?;
            let definition = definition
                .with_source_chosen_color(chosen_color)
                .with_source_chosen_creature_type(chosen_creature_type);
            if let Some(host_subj) = &modifiers.attached_to {
                lower_attached_aura_token(
                    controller,
                    count,
                    definition,
                    modifiers,
                    host_subj,
                    &mut branch_acc,
                    ctx,
                )?;
            } else {
                effect::register_value_expr_player_targets(count, &mut branch_acc, ctx)?;
                let amount = value::lower_value_expr(count, ctx)?;
                let attacking_defender = lower_token_combat_scope(modifiers, &mut branch_acc, ctx)?;
                emit_with_token_recipients(controller, &mut branch_acc, ctx, |recipients| {
                    Instruction::CreateTokens {
                        creations: vec![TokenCreation {
                            enters_tapped: modifiers.tapped,
                            definition: definition.clone(),
                            amount: amount.clone(),
                            base_size: base_size.clone(),
                            recipients,
                            attacking_defender,
                        }],
                    }
                })?;
            }
            if branch_acc.target_set {
                return Err(LoweringError::Unsupported("v2:token:name-choices"));
            }
            branches.push(ExecutableBody::new(
                BodyTarget::None,
                branch_acc.instructions,
            ));
        }
        ctx.bindings.has_created_tokens = true;
        let options: Vec<(String, ExecutableBody)> =
            name_choices.iter().cloned().zip(branches).collect();
        let spec = spellwake_engine::toolbox::PromptChoiceSpec::choose_option(
            atoms::lower_resolving_player(controller, acc, ctx)?,
            options,
        );
        acc.push(Instruction::PromptChoice(Box::new(spec)));
        return Ok(());
    }

    let (definition, base_size, _is_aura) = build_custom_token_definition(
        power,
        toughness,
        colors,
        un_colors,
        card_types_mask,
        supertypes,
        subtypes,
        keywords,
        abilities,
        modifiers.with_counter.as_ref(),
        name,
        acc,
        ctx,
    )?;
    let definition = definition
        .with_source_chosen_color(chosen_color)
        .with_source_chosen_creature_type(chosen_creature_type);

    if let Some(host_subj) = &modifiers.attached_to {
        return lower_attached_aura_token(
            controller, count, definition, modifiers, host_subj, acc, ctx,
        );
    }

    effect::register_value_expr_player_targets(count, acc, ctx)?;
    let amount = value::lower_value_expr(count, ctx)?;
    let attacking_defender = lower_token_combat_scope(modifiers, acc, ctx)?;

    ctx.bindings.has_created_tokens = true;
    emit_with_token_recipients(controller, acc, ctx, |recipients| {
        Instruction::CreateTokens {
            creations: vec![TokenCreation {
                enters_tapped: modifiers.tapped,
                definition: definition.clone(),
                amount: amount.clone(),
                base_size: base_size.clone(),
                recipients,
                attacking_defender,
            }],
        }
    })
}

// Parameters mirror the orthogonal fields of `v2::TokenSpec::Creature` plus optional entry counter.
#[allow(clippy::too_many_arguments)]
fn build_custom_token_definition(
    power: Option<&v2::ValueExpr>,
    toughness: Option<&v2::ValueExpr>,
    colors: ast::ColorMask,
    un_colors: &[v2::UnColor],
    card_types_mask: ast::CardTypeMask,
    supertypes: ast::SupertypeMask,
    subtypes: &[String],
    keywords: &[v2::KeywordSpec],
    abilities: &[v2::CompiledFaceV2],
    with_counter: Option<&(v2::CounterKind, u16)>,
    specified_name: Option<&str>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(TokenDefinition, Option<TokenSize>, bool)> {
    let mut card_types = atoms::lower_card_type_set(card_types_mask);
    if card_types.is_empty() && (power.is_some() || toughness.is_some()) {
        card_types.insert(CardType::Creature);
    }
    if card_types.is_empty() || !card_types.iter().all(|ct| ct.is_permanent()) {
        return Err(LoweringError::Unsupported("v2:token-invalid-card-types"));
    }

    let is_creature = card_types.contains(&CardType::Creature);
    let is_kindred = card_types.contains(&CardType::Kindred);
    let is_artifact = card_types.contains(&CardType::Artifact);
    let is_enchantment = card_types.contains(&CardType::Enchantment);
    let is_land = card_types.contains(&CardType::Land);
    let has_pt_artifact_subtype = is_artifact
        && subtypes
            .iter()
            .any(|s| s.eq_ignore_ascii_case("vehicle") || s.eq_ignore_ascii_case("spacecraft"));

    let lower_pt_pair = |p_ir: &v2::ValueExpr,
                         t_ir: &v2::ValueExpr,
                         acc: &mut BodyAcc,
                         ctx: &mut LowerCtx<'_>|
     -> LowerResult<(Option<PrintedPowerToughness>, Option<TokenSize>)> {
        if let (Some(p_c), Some(t_c)) = (
            value::lower_value_const(p_ir),
            value::lower_value_const(t_ir),
        ) {
            Ok((
                Some(
                    PowerToughness {
                        power: RulesInteger::from(i64::from(p_c)),
                        toughness: RulesInteger::from(i64::from(t_c)),
                    }
                    .into(),
                ),
                None,
            ))
        } else {
            effect::register_value_expr_player_targets(p_ir, acc, ctx)?;
            effect::register_value_expr_player_targets(t_ir, acc, ctx)?;
            let p_expr = value::lower_value_expr(p_ir, ctx)?;
            let t_expr = value::lower_value_expr(t_ir, ctx)?;
            let size = if p_expr == t_expr {
                TokenSize::AtCreation(p_expr)
            } else {
                TokenSize::AtCreationPair {
                    power: Box::new(p_expr),
                    toughness: Box::new(t_expr),
                }
            };
            Ok((Some(PowerToughness::zero().into()), Some(size)))
        }
    };

    let (printed_pt, base_size) = if is_creature {
        match (power, toughness) {
            (Some(p_ir), Some(t_ir)) => lower_pt_pair(p_ir, t_ir, acc, ctx)?,
            (None, None)
                if abilities.iter().any(|face| {
                    face.statics.iter().any(|st| {
                        matches!(
                            st,
                            v2::StaticAbility::DynamicBasePT {
                                power: Some(_),
                                toughness: Some(_),
                                ..
                            }
                        )
                    })
                }) =>
            {
                // CR 208.2a: `*/*` creature tokens carry a characteristic-defining ability
                // (`DynamicBasePT`) that sets both power and toughness in Layer 7a.
                (Some(PowerToughness::zero().into()), None)
            }
            _ => {
                return Err(LoweringError::Unsupported("v2:token-creature-missing-pt"));
            }
        }
    } else if power.is_some() || toughness.is_some() {
        // CR 208.3 / 301.7: Vehicles and Spacecraft carry printed P/T boxes that stay dormant
        // on the battlefield until the permanent becomes a creature.
        if has_pt_artifact_subtype && let (Some(p_ir), Some(t_ir)) = (power, toughness) {
            lower_pt_pair(p_ir, t_ir, acc, ctx)?
        } else {
            return Err(LoweringError::Unsupported("v2:token-noncreature-has-pt"));
        }
    } else {
        (None, None)
    };

    let mut creature_subtypes: BTreeSet<CreatureTypeId> = BTreeSet::new();
    let mut land_subtypes: BTreeSet<LandType> = BTreeSet::new();
    let mut artifact_subtypes: BTreeSet<ArtifactSubtype> = BTreeSet::new();
    let mut enchantment_subtypes: BTreeSet<EnchantmentSubtype> = BTreeSet::new();
    let mut supplemental_subtypes: BTreeSet<spellwake_engine::program::SupplementalSubtype> =
        BTreeSet::new();
    let mut extra_colors: BTreeSet<spellwake_engine::characteristics::ExtraColor> = un_colors
        .iter()
        .map(|uc| match uc {
            v2::UnColor::Pink => spellwake_engine::characteristics::ExtraColor::Pink,
        })
        .collect();
    let mut ordered_subtypes: Vec<TokenSubtype> = Vec::new();
    let mut seen_ordered: BTreeSet<TokenSubtype> = BTreeSet::new();
    let mut is_aura = false;

    for raw in subtypes {
        if raw.eq_ignore_ascii_case("aura") && is_enchantment {
            is_aura = true;
            continue;
        }
        if raw.eq_ignore_ascii_case("gold") && is_creature && !is_artifact {
            extra_colors.insert(spellwake_engine::characteristics::ExtraColor::Gold);
            continue;
        }
        let token_sub = if (is_creature || is_kindred)
            && let Some(ct) = ctx.lookup_creature_type(raw)
        {
            creature_subtypes.insert(ct);
            TokenSubtype::Creature(ct)
        } else if (is_creature || is_kindred)
            && let Some(sup) =
                spellwake_engine::program::SupplementalSubtype::from_creature_token(raw)
        {
            supplemental_subtypes.insert(sup);
            TokenSubtype::Supplemental(sup)
        } else if is_artifact && let Some(art) = LowerCtx::lookup_artifact_subtype(raw) {
            artifact_subtypes.insert(art);
            TokenSubtype::Artifact(art)
        } else if is_enchantment && let Some(ench) = LowerCtx::lookup_enchantment_subtype(raw) {
            enchantment_subtypes.insert(ench);
            TokenSubtype::Enchantment(ench)
        } else if is_land && let Some(land) = LowerCtx::lookup_land_type(raw) {
            land_subtypes.insert(land);
            TokenSubtype::Land(land)
        } else {
            return Err(LoweringError::Unsupported("v2:token-unknown-subtype"));
        };
        if seen_ordered.insert(token_sub) {
            ordered_subtypes.push(token_sub);
        }
    }

    let has_explicit_enchant = keywords
        .iter()
        .chain(abilities.iter().flat_map(|f| f.keywords.iter()))
        .any(|kw| kw.kind == v2::KeywordKind::Enchant);
    let attachment = if is_aura && !has_explicit_enchant {
        Some(AttachmentKind::aura(EnchantRestriction::Permanent))
    } else if artifact_subtypes.contains(&ArtifactSubtype::Equipment) {
        Some(AttachmentKind::Equipment)
    } else if artifact_subtypes.contains(&ArtifactSubtype::Fortification) {
        Some(AttachmentKind::Fortification)
    } else {
        None
    };

    let mut program = Program::new(
        card_types,
        creature_subtypes,
        land_subtypes,
        ProgramKind::Permanent(PermanentDefinition {
            as_enters_body: None,
            entry_tap_unless_pay_life: None,
            x_mana_allowed_types: std::collections::BTreeSet::new(),
            x_mana_max_one_per_color: false,
            entry_tap: None,
            attachment,
            printed_pt,
            casting_cost: None,
        }),
    );
    program.supertypes = atoms::lower_supertype_set(supertypes);
    program.artifact_subtypes = artifact_subtypes;
    program.enchantment_subtypes = enchantment_subtypes;
    program.supplemental_subtypes = supplemental_subtypes;
    program.effect_defined_colors = Some(atoms::lower_color_set(colors));
    program.extra_colors = extra_colors;

    for kw in keywords {
        if let Err(err) = kw_lowering::apply_face_keyword(kw, &mut program, ctx) {
            if let Ok(parts) = kw_lowering::lower_granted_keywords(std::slice::from_ref(kw), ctx) {
                if parts.ability_change.grants_unblockable
                    || parts.ability_change.doesnt_untap
                    || parts.ability_change.removal.is_some()
                    || !parts.ability_change.removed_keywords.is_empty()
                    || !parts.ability_change.suppressed_keywords.is_empty()
                    || parts.ability_change.suppressed_activations.is_some()
                {
                    return Err(err);
                }
                program
                    .printed_keywords
                    .extend(parts.ability_change.granted_keywords);
                for ctk in parts.ability_change.granted_combat_keywords {
                    program.triggered.push(TriggeredAbility::combat_keyword(
                        ctx.alloc_triggered_id(),
                        ctk,
                    ));
                }
                for _ in 0..parts.ability_change.granted_exalted {
                    program
                        .triggered
                        .push(TriggeredAbility::exalted(ctx.alloc_triggered_id()));
                }
                program
                    .triggered
                    .extend(parts.ability_change.granted_triggers);
                program.triggered.extend(parts.extra_triggers);
                for (mut ab, restriction) in parts.extra_activated {
                    let id = ctx.alloc_activated_id();
                    ab.id = id;
                    program.activated.push(ab);
                    if let Some(restriction) = restriction {
                        program
                            .activation_tables
                            .restrictions
                            .insert(id, restriction);
                    }
                }
                for mut entry in parts.extra_activated_restricted {
                    let id = ctx.alloc_activated_id();
                    entry.ability.id = id;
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
                if let Some(toxic) = parts.ability_change.granted_toxic {
                    let stat = StaticContinuousAbility::Battlefield {
                        id: ctx.alloc_static_id(),
                        selector: PermanentSelector {
                            controller: ControllerSelector::SourceItself,
                            ..PermanentSelector::default()
                        },
                        parts: StaticParts(vec![StaticPart::Abilities(AbilityChange {
                            granted_toxic: Some(toxic),
                            ..AbilityChange::default()
                        })]),
                    };
                    if program.continuous.is_none() {
                        program.continuous = Some(Box::new(stat));
                    } else {
                        program.additional_battlefield_abilities.push(stat);
                    }
                }
            } else {
                return Err(err);
            }
        }
    }

    for face in abilities {
        let has_face_enchant = face
            .keywords
            .iter()
            .any(|kw| kw.kind == v2::KeywordKind::Enchant);
        let granted_face_owned;
        let face_to_lower = if has_face_enchant {
            let mut remaining = Vec::with_capacity(face.keywords.len());
            for kw in &face.keywords {
                if kw.kind == v2::KeywordKind::Enchant {
                    kw_lowering::apply_face_keyword(kw, &mut program, ctx)?;
                } else {
                    remaining.push(kw.clone());
                }
            }
            granted_face_owned = v2::CompiledFaceV2 {
                keywords: remaining,
                ..face.clone()
            };
            &granted_face_owned
        } else {
            face
        };
        let (granted, restricted) = card::lower_granted_face_with_restrictions(face_to_lower, ctx)?;
        if !granted.static_conditions.is_empty() {
            return Err(LoweringError::Unsupported(
                "v2:granted:auxiliary-program-state",
            ));
        }
        if !granted.zone_replacements.is_empty() {
            return Err(LoweringError::Unsupported("v2:granted:replacements"));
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
        for stat in granted.statics {
            if program.continuous.is_none() {
                program.continuous = Some(Box::new(stat));
            } else {
                program.additional_battlefield_abilities.push(stat);
            }
        }
    }

    if let Some((counter_kind, counter_count)) = with_counter {
        attach_entry_counter(&mut program, counter_kind, *counter_count)?;
    }

    let token_name = if let Some(name_str) = specified_name {
        let name = EnglishCardName::new(name_str.to_owned())
            .map_err(|_| LoweringError::Unsupported("v2:custom-token-validation-failed"))?;
        TokenName::Specified(name)
    } else {
        TokenName::Default { ordered_subtypes }
    };
    let definition = TokenDefinition::new(program, token_name, ctx.vocab)
        .map_err(|_| LoweringError::Unsupported("v2:custom-token-validation-failed"))?;

    Ok((definition, base_size, is_aura))
}

fn lower_attached_aura_token(
    controller: v2::PlayerRef,
    count: &v2::ValueExpr,
    definition: TokenDefinition,
    modifiers: &v2::EntryModifiers,
    host_subj: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let aura_restriction = definition
        .program()
        .permanent()
        .and_then(|perm| perm.attachment.as_ref())
        .and_then(AttachmentKind::aura_restriction);
    let Some(aura_restriction) = aura_restriction else {
        return Err(LoweringError::Unsupported("v2:token-non-aura-attached"));
    };
    if modifiers.tapped || modifiers.attacking || modifiers.with_counter.is_some() {
        return Err(LoweringError::Unsupported(
            "v2:token-attached-unsupported-modifiers",
        ));
    }
    if controller != v2::PlayerRef::You {
        return Err(LoweringError::Unsupported(
            "v2:token-attached-non-controller",
        ));
    }
    if value::lower_value_const(count) != Some(1) {
        return Err(LoweringError::Unsupported(
            "v2:token-attached-count-not-one",
        ));
    }
    if atoms::is_player_subject(host_subj) {
        if *aura_restriction != spellwake_engine::attachment::EnchantRestriction::Player {
            return Err(LoweringError::Unsupported("v2:token-non-aura-attached"));
        }
        let player_host = atoms::lower_subject_to_player_selector(host_subj, acc, ctx)?;
        acc.push(Instruction::MutateObject(Box::new(
            MutateObjectSpec::create_aura_token_attached_to_player(
                player_host,
                Box::new(definition),
            ),
        )));
        return Ok(());
    }
    let up_to_one = matches!(
        host_subj,
        v2::SubjectRef::TargetObject {
            count: v2::TargetCount::UpTo(1),
            ..
        }
    );
    let host = atoms::lower_subject_to_query(host_subj, acc, ctx)?;
    acc.push(Instruction::MutateObject(Box::new(
        MutateObjectSpec::create_aura_token_attached(host, Box::new(definition), up_to_one),
    )));
    Ok(())
}

fn attach_entry_counter(
    program: &mut Program,
    counter_kind: &v2::CounterKind,
    count: u16,
) -> LowerResult<()> {
    if count == 0 {
        return Err(LoweringError::Unsupported("v2:token-zero-entry-counters"));
    }
    let engine_kind = atoms::lower_counter_kind(counter_kind)?;
    let amount: RulesInteger = i64::from(count).into();
    let ability = match engine_kind {
        EngineCounterKind::PlusOne => EntryCounterAbility::FixedPlusOne(amount),
        EngineCounterKind::MinusOne => EntryCounterAbility::FixedMinusOne(amount),
        EngineCounterKind::Charge => EntryCounterAbility::FixedCharge(amount),
        EngineCounterKind::Loyalty => EntryCounterAbility::FixedLoyalty(amount),
        other => EntryCounterAbility::FixedNamed {
            kind: other,
            amount,
        },
    };
    program.entry_counter_abilities.push(ability);
    Ok(())
}

fn emit_with_token_recipients(
    controller: v2::PlayerRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
    build_instruction: impl FnOnce(TokenRecipients) -> Instruction,
) -> LowerResult<()> {
    match controller {
        v2::PlayerRef::You => {
            acc.push(build_instruction(TokenRecipients::Controller));
            Ok(())
        }
        v2::PlayerRef::EachPlayer => {
            acc.push(build_instruction(TokenRecipients::EachPlayer));
            Ok(())
        }
        v2::PlayerRef::EachOpponent => {
            acc.push(build_instruction(TokenRecipients::EachOpponent));
            Ok(())
        }
        v2::PlayerRef::EachOtherPlayer => {
            let inner = ExecutableBody::new(
                BodyTarget::None,
                vec![build_instruction(TokenRecipients::Player(
                    ResolvingPlayer::LoopPlayer,
                ))],
            );
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(PlayerSelector::Group(AffectedPlayers::EachOtherPlayer)),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(inner),
            });
            Ok(())
        }
        v2::PlayerRef::EachTeammate | v2::PlayerRef::EachPlayerOnYourTeam => {
            let inner = ExecutableBody::new(
                BodyTarget::None,
                vec![build_instruction(TokenRecipients::Player(
                    ResolvingPlayer::LoopPlayer,
                ))],
            );
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(PlayerSelector::TeamMembers {
                    include_self: matches!(controller, v2::PlayerRef::EachPlayerOnYourTeam),
                }),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(inner),
            });
            Ok(())
        }
        v2::PlayerRef::ItsControllersOpponents | v2::PlayerRef::ThatPlayersOpponents => {
            let base_ref = if controller == v2::PlayerRef::ItsControllersOpponents {
                v2::PlayerRef::ItsController
            } else {
                v2::PlayerRef::ThatPlayer
            };
            let base = atoms::lower_resolving_player(base_ref, acc, ctx)?;
            let inner = ExecutableBody::new(
                BodyTarget::None,
                vec![build_instruction(TokenRecipients::Player(
                    ResolvingPlayer::LoopPlayer,
                ))],
            );
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(PlayerSelector::Group(AffectedPlayers::OpponentsOf(base))),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(inner),
            });
            Ok(())
        }
        other => {
            let rp = atoms::lower_resolving_player(other, acc, ctx)?;
            acc.push(build_instruction(TokenRecipients::Player(rp)));
            Ok(())
        }
    }
}

/// Collapses `ForEach(Object(cast this way), [Copy(ThatSpell, n)])` after an immediate cast
/// into a single `StackOp(Copy { target: CastThisResolution, count: n })` rather than scanning
/// the battlefield.
pub(super) fn try_lower_for_each_copy_cast_spells(
    over: &v2::ForEachDomain,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if !ctx.cast_spell_in_body {
        return Ok(false);
    }
    let v2::ForEachDomain::Object(flt) = over else {
        return Ok(false);
    };
    let is_cast_spells = flt.any_spell
        || flt.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::AffectedByPriorAction(
                    v2::PriorActionKind::CastThisWay | v2::PriorActionKind::PlayedOrCastThisWay
                )
            )
        });
    if !is_cast_spells {
        return Ok(false);
    }
    let [
        v2::Effect::CopyObject {
            actor,
            subject,
            count,
            modifiers,
            exceptions,
            ..
        },
    ] = body
    else {
        return Ok(false);
    };
    if !exceptions.is_empty() {
        return Ok(false);
    }
    if let Some(spec) =
        try_lower_stack_copy(*actor, subject, count, modifiers, exceptions, acc, ctx)?
    {
        acc.push(spellwake_engine::program::Instruction::StackOp(Box::new(
            spec,
        )));
        return Ok(true);
    }
    Ok(false)
}

fn body_has_immediate_cast(instructions: &[spellwake_engine::program::Instruction]) -> bool {
    use spellwake_engine::program::Instruction;
    use spellwake_engine::toolbox::StackOpKind;
    instructions.iter().any(|ins| match ins {
        Instruction::StackOp(spec) => matches!(spec.op, StackOpKind::ImmediateCast(_)),
        Instruction::RepeatLoop(spec) => body_has_immediate_cast(&spec.body.instructions),
        Instruction::ForEach { body, .. } => body_has_immediate_cast(&body.instructions),
        _ => false,
    })
}

fn lower_stack_copy_controller(
    actor: v2::PlayerRef,
    acc: &mut BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<Option<PlayerSelector>> {
    match actor {
        v2::PlayerRef::You => Ok(None),
        v2::PlayerRef::EachPlayer
        | v2::PlayerRef::EachOpponent
        | v2::PlayerRef::EachOtherPlayer
        | v2::PlayerRef::EachOtherOpponent
        | v2::PlayerRef::EachTeammate
        | v2::PlayerRef::EachPlayerOnYourTeam
            if ctx.in_loop_player =>
        {
            Ok(Some(PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer)))
        }
        other => Ok(Some(atoms::lower_player_ref(other, acc, ctx)?)),
    }
}

fn try_lower_stack_copy(
    actor: v2::PlayerRef,
    subject: &v2::SubjectRef,
    count: &v2::ValueExpr,
    modifiers: &v2::EntryModifiers,
    exceptions: &[v2::CopyException],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<StackOpSpec>> {
    let is_plain_spell_group = |f: &v2::ObjectFilter| {
        f.any_spell
            && !f.any_permanent
            && !f.any_card
            && f.all_types.is_empty()
            && f.any_types.is_empty()
            && f.forbidden_types.is_empty()
            && f.subtypes.is_empty()
            && f.predicates.is_empty()
            && f.controller.is_none()
            && f.owner.is_none()
    };
    let is_stack_subject = match subject {
        v2::SubjectRef::TargetObject { filter, .. } => is_stack_only_filter(filter),
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSpell | v2::AnaphoraRef::ThisAbility) => true,
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatObject | v2::AnaphoraRef::It)
            if ctx.has_spell_target
                || (acc.target_set
                    && (matches!(
                        acc.target,
                        BodyTarget::Spell { .. } | BodyTarget::StackEntry(_)
                    ) || matches!(
                        &acc.target,
                        BodyTarget::MultiTarget(spec)
                            if spec.slots.iter().any(|s| matches!(
                                s.kind,
                                spellwake_engine::program::SingleTargetKind::Spell { .. }
                                    | spellwake_engine::program::SingleTargetKind::StackEntry(_)
                            ))
                    ))) =>
        {
            true
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatObject)
            if ctx.in_trigger && (ctx.trigger_is_spell_cast || ctx.trigger_is_stack_entry) =>
        {
            true
        }
        v2::SubjectRef::Compound(parts)
            if ctx.in_trigger
                && ctx.trigger_is_stack_entry
                && parts.len() == 2
                && parts.iter().all(|p| {
                    matches!(
                        p,
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::ThatSpell
                                | v2::AnaphoraRef::ThatObject
                                | v2::AnaphoraRef::It
                        )
                    )
                }) =>
        {
            true
        }
        v2::SubjectRef::Group(f)
            if is_plain_spell_group(f)
                && (ctx.has_spell_target
                    || (acc.target_set
                        && matches!(
                            acc.target,
                            BodyTarget::Spell { .. } | BodyTarget::StackEntry(_)
                        ))) =>
        {
            true
        }
        v2::SubjectRef::Group(f)
            if (f.any_spell || f.is_ability)
                && f.predicates
                    .iter()
                    .any(|p| matches!(p, v2::FilterPredicate::CausedDieRoll { .. })) =>
        {
            true
        }
        v2::SubjectRef::All(f) if f.any_spell || f.is_ability => true,
        v2::SubjectRef::SelfObject if !ctx.in_trigger && ctx.is_spell_body => true,
        _ => false,
    };
    if !is_stack_subject {
        return Ok(None);
    }

    if modifiers.tapped
        || modifiers.attacking
        || modifiers.face_down
        || modifiers.transformed
        || modifiers.with_counter.is_some()
        || modifiers.attached_to.is_some()
    {
        return Err(LoweringError::Unsupported("v2:copy-stack-with-modifiers"));
    }
    let lowered_exceptions = if exceptions.is_empty() {
        None
    } else {
        Some(Box::new(lower_copy_exceptions(exceptions, ctx)?))
    };

    effect::register_value_expr_player_targets(count, acc, ctx)?;
    let amount = value::lower_value_expr(count, ctx)?;
    let mut spec = match subject {
        v2::SubjectRef::TargetObject { filter, .. } => {
            let (target, t_count) = atoms::lower_subject_to_target(subject, ctx)?;
            acc.register_target(target, t_count)?;
            let copy_controller = lower_stack_copy_controller(actor, acc, ctx)?;
            let is_one = value::lower_value_const(count) == Some(1);
            if filter.is_ability && !filter.any_spell {
                if is_one && copy_controller.is_none() {
                    Ok(Some(StackOpSpec::copy_targeted_ability()))
                } else {
                    Ok(Some(StackOpSpec::copy_stack_for(
                        StackCopyTarget::TargetAbility,
                        amount,
                        true,
                        copy_controller,
                    )))
                }
            } else if filter.is_ability && filter.any_spell {
                Ok(Some(StackOpSpec::copy_stack_for(
                    StackCopyTarget::TargetSpellOrAbility,
                    amount,
                    true,
                    copy_controller,
                )))
            } else if is_one && copy_controller.is_none() {
                Ok(Some(StackOpSpec::copy_targeted_spell()))
            } else {
                Ok(Some(StackOpSpec::copy_stack_for(
                    StackCopyTarget::TargetSpell,
                    amount,
                    true,
                    copy_controller,
                )))
            }
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatObject | v2::AnaphoraRef::It)
            if ctx.has_spell_target
                || (acc.target_set
                    && (matches!(
                        acc.target,
                        BodyTarget::Spell { .. } | BodyTarget::StackEntry(_)
                    ) || matches!(
                        &acc.target,
                        BodyTarget::MultiTarget(spec)
                            if spec.slots.iter().any(|s| matches!(
                                s.kind,
                                spellwake_engine::program::SingleTargetKind::Spell { .. }
                                    | spellwake_engine::program::SingleTargetKind::StackEntry(_)
                            ))
                    ))) =>
        {
            let copy_controller = lower_stack_copy_controller(actor, acc, ctx)?;
            let copy_target = if matches!(
                acc.target,
                BodyTarget::Spell {
                    include_abilities: true,
                    ..
                }
            ) || matches!(
                &acc.target,
                BodyTarget::MultiTarget(spec)
                    if spec.slots.iter().any(|s| matches!(
                        s.kind,
                        spellwake_engine::program::SingleTargetKind::Spell {
                            include_abilities: true,
                            ..
                        } | spellwake_engine::program::SingleTargetKind::StackEntry(_)
                    ))
            ) {
                StackCopyTarget::TargetSpellOrAbility
            } else {
                StackCopyTarget::TargetSpell
            };
            Ok(Some(StackOpSpec::copy_stack_for(
                copy_target,
                amount,
                true,
                copy_controller,
            )))
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSpell) => {
            let copy_controller = lower_stack_copy_controller(actor, acc, ctx)?;
            if ctx.in_trigger {
                Ok(Some(StackOpSpec::copy_stack_for(
                    StackCopyTarget::TriggeringSpell,
                    amount,
                    true,
                    copy_controller,
                )))
            } else if ctx.has_spell_target
                || (acc.target_set
                    && matches!(
                        acc.target,
                        BodyTarget::Spell { .. } | BodyTarget::StackEntry(_)
                    ))
            {
                Ok(Some(StackOpSpec::copy_stack_for(
                    StackCopyTarget::TargetSpell,
                    amount,
                    true,
                    copy_controller,
                )))
            } else if ctx.cast_spell_in_body || body_has_immediate_cast(&acc.instructions) {
                Ok(Some(StackOpSpec::copy_stack_for(
                    StackCopyTarget::CastThisResolution,
                    amount,
                    true,
                    copy_controller,
                )))
            } else {
                Err(LoweringError::Unsupported(
                    "v2:copy-that-spell-outside-trigger",
                ))
            }
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatObject)
            if ctx.in_trigger && (ctx.trigger_is_spell_cast || ctx.trigger_is_stack_entry) =>
        {
            let copy_controller = lower_stack_copy_controller(actor, acc, ctx)?;
            let target = if ctx.trigger_is_spell_cast {
                StackCopyTarget::TriggeringSpell
            } else {
                StackCopyTarget::TriggeringAbility
            };
            Ok(Some(StackOpSpec::copy_stack_for(
                target,
                amount,
                true,
                copy_controller,
            )))
        }
        v2::SubjectRef::Compound(parts)
            if ctx.in_trigger
                && ctx.trigger_is_stack_entry
                && parts.len() == 2
                && parts.iter().all(|p| {
                    matches!(
                        p,
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::ThatSpell
                                | v2::AnaphoraRef::ThatObject
                                | v2::AnaphoraRef::It
                        )
                    )
                }) =>
        {
            let copy_controller = lower_stack_copy_controller(actor, acc, ctx)?;
            let target = if ctx.trigger_is_spell_cast {
                StackCopyTarget::TriggeringSpell
            } else {
                StackCopyTarget::TriggeringAbility
            };
            Ok(Some(StackOpSpec::copy_stack_for(
                target,
                amount,
                true,
                copy_controller,
            )))
        }
        v2::SubjectRef::Group(f)
            if is_plain_spell_group(f)
                && (ctx.has_spell_target
                    || (acc.target_set
                        && matches!(
                            acc.target,
                            BodyTarget::Spell { .. } | BodyTarget::StackEntry(_)
                        ))) =>
        {
            let copy_controller = lower_stack_copy_controller(actor, acc, ctx)?;
            Ok(Some(StackOpSpec::copy_stack_for(
                StackCopyTarget::TargetSpell,
                amount,
                true,
                copy_controller,
            )))
        }
        v2::SubjectRef::Group(f)
            if (f.any_spell || f.is_ability)
                && f.predicates
                    .iter()
                    .any(|p| matches!(p, v2::FilterPredicate::CausedDieRoll { .. })) =>
        {
            let copy_controller = lower_stack_copy_controller(actor, acc, ctx)?;
            Ok(Some(StackOpSpec {
                target: spellwake_engine::toolbox::StackTargetSelector::Matching {
                    filter: None,
                    include_spells: f.any_spell,
                    include_abilities: f.is_ability,
                    opponents_only: false,
                    controlled_only: false,
                },
                op: spellwake_engine::toolbox::StackOpKind::Copy {
                    count: amount,
                    may_choose_new_targets: true,
                    interactive_retarget: true,
                    ability_mode: f.is_ability && !f.any_spell,
                    copy_controller,
                    exceptions: None,
                    forced_target: None,
                    forced_target_player: None,
                },
            }))
        }
        v2::SubjectRef::All(f) if f.any_spell || f.is_ability => {
            let copy_controller = lower_stack_copy_controller(actor, acc, ctx)?;
            let opponents_only = matches!(
                f.controller,
                Some(
                    spellwake_oracle_compiler::ast::ControllerRelation::Opponent
                        | spellwake_oracle_compiler::ast::ControllerRelation::Opponents
                )
            );
            let controlled_only = matches!(
                f.controller,
                Some(spellwake_oracle_compiler::ast::ControllerRelation::You)
            );
            let mut stripped = f.as_ref().clone();
            stripped.controller = None;
            stripped.is_ability = false;
            stripped.any_spell = false;
            stripped.flags.0 &= !v2::FilterFlags::EXCLUDE_SELF.0;
            let sf = super::filter::lower_spell_filter(&stripped, ctx)?;
            let filter_opt =
                (sf != spellwake_engine::program::SpellFilter::any()).then(|| Box::new(sf));
            Ok(Some(StackOpSpec::copy_matching(
                spellwake_engine::toolbox::StackTargetSelector::Matching {
                    filter: filter_opt,
                    include_spells: f.any_spell,
                    include_abilities: f.is_ability,
                    opponents_only,
                    controlled_only,
                },
                amount,
                true,
                copy_controller,
            )))
        }
        v2::SubjectRef::SelfObject if !ctx.in_trigger && ctx.is_spell_body => {
            let copy_controller = lower_stack_copy_controller(actor, acc, ctx)?;
            Ok(Some(StackOpSpec::copy_stack_for(
                StackCopyTarget::ResolvingSpell,
                amount,
                true,
                copy_controller,
            )))
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThisAbility) => {
            let copy_controller = lower_stack_copy_controller(actor, acc, ctx)?;
            Ok(Some(StackOpSpec::copy_stack_for(
                StackCopyTarget::ResolvingSpell,
                amount,
                false,
                copy_controller,
            )))
        }
        _ => Ok(None),
    }?;
    if let (Some(spec_val), Some(exc)) = (spec.as_mut(), lowered_exceptions)
        && let spellwake_engine::toolbox::StackOpKind::Copy { exceptions, .. } = &mut spec_val.op
    {
        *exceptions = Some(exc);
    }
    Ok(spec)
}

fn is_stack_only_filter(filter: &v2::ObjectFilter) -> bool {
    if filter.zones.iter().any(|z| z.zone != v2::ZoneKind::Stack) {
        return false;
    }
    if filter.any_spell || filter.is_ability {
        return true;
    }
    let spell_bits = ast::CardTypeMask::INSTANT.union(ast::CardTypeMask::SORCERY);
    let has_spell_types =
        (filter.all_types.0 & spell_bits.0) != 0 || (filter.any_types.0 & spell_bits.0) != 0;
    let has_perm_types = (filter.all_types.0 & ast::CardTypeMask::PERMANENT.0) != 0
        || (filter.any_types.0 & ast::CardTypeMask::PERMANENT.0) != 0;
    has_spell_types && !has_perm_types && !filter.any_card && !filter.any_permanent
}

fn apply_copy_exceptions_to_token_copy(
    exceptions: &[v2::CopyException],
    spec: &mut TokenCopySpec,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    for exc in exceptions {
        match exc {
            v2::CopyException::AddKeywords(kws) => {
                let parts = kw_lowering::lower_granted_keywords(kws, ctx)?;
                if parts.ability_change.grants_unblockable
                    || parts.ability_change.doesnt_untap
                    || parts.ability_change.removal.is_some()
                    || !parts.ability_change.removed_keywords.is_empty()
                    || !parts.ability_change.suppressed_keywords.is_empty()
                    || parts.ability_change.suppressed_activations.is_some()
                {
                    return Err(LoweringError::Unsupported(
                        "v2:token-copy-unsupported-keyword-grant",
                    ));
                }
                if parts
                    .ability_change
                    .granted_keywords
                    .contains(&KeywordAbility::Haste)
                {
                    spec.haste = true;
                }
                spec.extra_keywords
                    .extend(parts.ability_change.granted_keywords);
                for ctk in parts.ability_change.granted_combat_keywords {
                    spec.extra_triggered.push(TriggeredAbility::combat_keyword(
                        ctx.alloc_triggered_id(),
                        ctk,
                    ));
                }
                for _ in 0..parts.ability_change.granted_exalted {
                    spec.extra_triggered
                        .push(TriggeredAbility::exalted(ctx.alloc_triggered_id()));
                }
                spec.extra_triggered
                    .extend(parts.ability_change.granted_triggers);
                spec.extra_triggered.extend(parts.extra_triggers);
                let mut self_static_parts = Vec::new();
                if let Some(toxic) = parts.ability_change.granted_toxic {
                    self_static_parts.push(StaticPart::Abilities(AbilityChange {
                        granted_toxic: Some(toxic),
                        ..AbilityChange::default()
                    }));
                }
                for (mut ab, restriction) in parts.extra_activated {
                    ab.id = ctx.alloc_activated_id();
                    if let Some(restriction) = restriction {
                        self_static_parts.push(StaticPart::GrantActivatedRestricted {
                            ability: Box::new(ab),
                            restriction: Some(Box::new(restriction)),
                            extra_costs: Vec::new(),
                            hybrid_symbols: Vec::new(),
                            cost_reduction: None,
                        });
                    } else {
                        spec.extra_activated.push(ab);
                    }
                }
                for mut entry in parts.extra_activated_restricted {
                    entry.ability.id = ctx.alloc_activated_id();
                    self_static_parts.push(StaticPart::GrantActivatedRestricted {
                        ability: Box::new(entry.ability),
                        restriction: entry.restriction.map(Box::new),
                        extra_costs: entry.extra_costs,
                        hybrid_symbols: entry.hybrid_symbols,
                        cost_reduction: entry.cost_reduction.map(Box::new),
                    });
                }
                if !self_static_parts.is_empty() {
                    spec.extra_static
                        .push(StaticContinuousAbility::Battlefield {
                            id: ctx.alloc_static_id(),
                            selector: PermanentSelector {
                                controller: ControllerSelector::SourceItself,
                                ..PermanentSelector::default()
                            },
                            parts: StaticParts(self_static_parts),
                        });
                }
            }
            v2::CopyException::NotLegendary => {
                spec.nonlegendary = true;
            }
            v2::CopyException::AddTypes(mask) => {
                spec.extra_types.extend(atoms::lower_card_type_set(*mask));
            }
            v2::CopyException::AddAbility(face) => {
                let granted = card::lower_granted_face(face, ctx)?;
                if !granted.static_conditions.is_empty() {
                    return Err(LoweringError::Unsupported(
                        "v2:granted:auxiliary-program-state",
                    ));
                }
                if !granted.zone_replacements.is_empty() {
                    return Err(LoweringError::Unsupported("v2:granted:replacements"));
                }
                spec.extra_keywords.extend(granted.keywords);
                spec.extra_activated.extend(granted.activated);
                spec.extra_triggered.extend(granted.triggered);
                spec.extra_static.extend(granted.statics);
                spec.extra_mana.extend(granted.mana);
            }
            v2::CopyException::KeepOwnName => {
                spec.keep_name = true;
            }
            v2::CopyException::EntersWithCounters {
                kind,
                count,
                condition,
            } => {
                if condition.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:token-copy-conditional-counters",
                    ));
                }
                let engine_kind = atoms::lower_counter_kind(kind)?;
                let Some(val) = value::lower_value_const(count) else {
                    return Err(LoweringError::Unsupported("v2:token-copy-dynamic-counters"));
                };
                let n = u8::try_from(val)
                    .map_err(|_| LoweringError::Unsupported("v2:token-copy-counter-count-range"))?;
                if n == 0 {
                    return Err(LoweringError::Unsupported("v2:token-copy-zero-counters"));
                }
                spec.extra_counters.push((engine_kind, n));
            }
            v2::CopyException::SetColor(mask) => {
                spec.override_colors = Some(atoms::lower_color_set(*mask));
            }
            v2::CopyException::SetBasePTAndTypes {
                power,
                toughness,
                subtypes,
                types,
                keep_existing_types,
            } => {
                match (power, toughness) {
                    (Some(p), Some(t)) => {
                        spec.override_pt = Some((
                            RulesInteger::from(i64::from(*p)),
                            RulesInteger::from(i64::from(*t)),
                        ));
                    }
                    (None, None) => {}
                    _ => {
                        return Err(LoweringError::Unsupported("v2:token-copy-partial-pt"));
                    }
                }
                apply_copy_types_and_subtypes(spec, *types, subtypes, *keep_existing_types, ctx)?;
            }
            v2::CopyException::HasThisAbility => {
                return Err(LoweringError::Unsupported("v2:token-copy-has-this-ability"));
            }
            v2::CopyException::AddKeywordsConditional { .. } => {
                return Err(LoweringError::Unsupported(
                    "v2:token-copy-conditional-keywords",
                ));
            }
            v2::CopyException::AddSupertypes { supertypes, .. } => {
                spec.extra_supertypes
                    .extend(atoms::lower_supertype_set(*supertypes));
            }
            v2::CopyException::KeepOwnOtherAbilities => {
                return Err(LoweringError::Unsupported(
                    "v2:token-copy-keep-own-abilities",
                ));
            }
            v2::CopyException::NoManaCost => {
                spec.strip_mana_cost = true;
            }
            v2::CopyException::SetColorWithKeep {
                colors,
                keep_existing,
            } => {
                let lowered = atoms::lower_color_set(*colors);
                if *keep_existing {
                    if let Some(override_set) = &mut spec.override_colors {
                        override_set.extend(lowered);
                    } else {
                        spec.extra_colors.extend(lowered);
                    }
                } else {
                    spec.extra_colors.clear();
                    spec.override_colors = Some(lowered);
                }
            }
            v2::CopyException::SetBasePTColorsAndTypes {
                power,
                toughness,
                colors,
                keep_existing_colors,
                subtypes,
                types,
                keep_existing_types,
            } => {
                match (power, toughness) {
                    (Some(p), Some(t)) => {
                        spec.override_pt = Some((
                            RulesInteger::from(i64::from(*p)),
                            RulesInteger::from(i64::from(*t)),
                        ));
                    }
                    (None, None) => {}
                    _ => {
                        return Err(LoweringError::Unsupported("v2:token-copy-partial-pt"));
                    }
                }
                let lowered_colors = atoms::lower_color_set(*colors);
                if *keep_existing_colors {
                    if let Some(override_set) = &mut spec.override_colors {
                        override_set.extend(lowered_colors);
                    } else {
                        spec.extra_colors.extend(lowered_colors);
                    }
                } else {
                    spec.extra_colors.clear();
                    spec.override_colors = Some(lowered_colors);
                }
                apply_copy_types_and_subtypes(spec, *types, subtypes, *keep_existing_types, ctx)?;
            }
            v2::CopyException::RemoveSubtypes(_) => {
                return Err(LoweringError::Unsupported("v2:token-copy-remove-subtypes"));
            }
            v2::CopyException::RemoveKeywords(kws) => {
                for kw_spec in kws {
                    if kw_spec.param.is_some() {
                        return Err(LoweringError::Unsupported("v2:token-copy-remove-keywords"));
                    }
                    if let Ok(kw) = atoms::lower_keyword_kind_plain(kw_spec.kind) {
                        spec.mod_ext.remove_keywords.insert(kw);
                    } else if kw_spec.kind == v2::KeywordKind::Soulbond {
                        spec.mod_ext
                            .remove_keyword_tags
                            .insert(spellwake_engine::program::KeywordTag::Soulbond);
                    } else {
                        return Err(LoweringError::Unsupported("v2:token-copy-remove-keywords"));
                    }
                }
            }
            v2::CopyException::SetName(name) => {
                if name.trim().is_empty() {
                    return Err(LoweringError::Unsupported("v2:token-copy-set-name"));
                }
                spec.override_name =
                    Some(expand_copy_override_name(name, ctx.face_name).into_boxed_str());
            }
            v2::CopyException::DontCopyColor => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:token-copy-dont-copy-color",
                ));
            }
            v2::CopyException::KeepSelfPowerToughness => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:token-copy-keep-self-power-toughness",
                ));
            }
            v2::CopyException::HalfSourcePowerToughness { round_up } => {
                spec.mod_ext.pt_transform = Some(if *round_up {
                    CopyPtTransform::HalfRoundUp
                } else {
                    CopyPtTransform::HalfRoundDown
                });
            }
            v2::CopyException::TotalPowerToughnessOf(subj) => {
                if matches!(
                    subj.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::ThoseCreatures
                            | v2::AnaphoraRef::Them
                            | v2::AnaphoraRef::ThosePermanents
                    )
                ) && let Some(pool_slot) =
                    ctx.resolve_one_of_them_binding().or(ctx.last_moved_binding)
                {
                    spec.mod_ext.pt_transform = Some(CopyPtTransform::TotalOfBinding(pool_slot));
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:token-copy-total-power-toughness-of",
                    ));
                }
            }
            v2::CopyException::StartingLoyalty(val_expr) => {
                let Some(n) = value::lower_value_const(val_expr) else {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:token-copy-starting-loyalty",
                    ));
                };
                if n < 0 {
                    return Err(LoweringError::Unsupported(
                        "v2:stage4c:token-copy-starting-loyalty",
                    ));
                }
                spec.mod_ext.override_starting_loyalty = Some(RulesInteger::from(i64::from(n)));
            }
            v2::CopyException::ConditionalExceptions { .. } => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:token-copy-conditional-exceptions",
                ));
            }
            v2::CopyException::EntersWithAdditionalCountersOfOtherPower => {
                return Err(LoweringError::Unsupported(
                    "v2:stage4c:token-copy-enters-with-additional-counters-of-other-power",
                ));
            }
            v2::CopyException::CopyCountersFromCopied => {
                return Err(LoweringError::Unsupported(
                    "v2:token-copy-counters-from-copied",
                ));
            }
            v2::CopyException::SetColorToLoopColor => {
                return Err(LoweringError::Unsupported("v2:copy-exception-loop-color"));
            }
        }
    }
    Ok(())
}

/// Fuse `[CreateToken(Creature { power: None, toughness: None, .. }), MutateObject(It, SetDynamicBasePT { power, toughness, .. }, Permanent)]`
/// so tokens whose P/T is stated in the following sentence enter with that dynamic P/T directly.
pub(crate) fn try_fuse_token_dynamic_pt(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let v2::Effect::CreateToken {
        controller,
        count,
        spec:
            v2::TokenSpec::Creature {
                power: None,
                toughness: None,
                colors,
                un_colors,
                card_types,
                supertypes,
                subtypes,
                keywords,
                abilities,
                name,
                chosen_color,
                chosen_creature_type,
                name_choices,
            },
        modifiers,
    } = &effects[i]
    else {
        return Ok(None);
    };
    if !name_choices.is_empty() {
        return Ok(None);
    }
    let Some(v2::Effect::MutateObject {
        subject:
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It | v2::AnaphoraRef::ThatToken | v2::AnaphoraRef::ThatCreature,
            ),
        mutation:
            v2::ObjectMutation::SetDynamicBasePT {
                power,
                toughness,
                add_types,
                ..
            },
        duration: v2::Duration::Permanent | v2::Duration::Instant,
    }) = effects.get(i + 1)
    else {
        return Ok(None);
    };
    if !add_types.is_empty() {
        return Ok(None);
    }
    let fused_spec = v2::TokenSpec::Creature {
        power: Some(power.clone()),
        toughness: Some(toughness.clone()),
        colors: *colors,
        un_colors: un_colors.clone(),
        card_types: *card_types,
        supertypes: *supertypes,
        subtypes: subtypes.clone(),
        keywords: keywords.clone(),
        abilities: abilities.clone(),
        name: name.clone(),
        chosen_color: *chosen_color,
        chosen_creature_type: *chosen_creature_type,
        name_choices: name_choices.clone(),
    };
    lower_token_creation(*controller, count, &fused_spec, modifiers, acc, ctx)?;
    Ok(Some(i + 2))
}

fn apply_copy_types_and_subtypes(
    spec: &mut TokenCopySpec,
    types: ast::CardTypeMask,
    subtypes: &[String],
    keep_existing_types: bool,
    ctx: &LowerCtx<'_>,
) -> LowerResult<()> {
    if !types.is_empty() {
        let lowered = atoms::lower_card_type_set(types);
        if !keep_existing_types {
            spec.replace_types = true;
            spec.extra_types = lowered;
        } else {
            spec.extra_types.extend(lowered);
        }
    }
    if !subtypes.is_empty() {
        if !keep_existing_types {
            spec.replace_subtypes = true;
        }
        for raw in subtypes {
            if let Some(ct) = ctx.lookup_creature_type(raw) {
                spec.extra_subtypes.insert(ct);
            } else if let Some(art) = LowerCtx::lookup_artifact_subtype(raw) {
                spec.mod_ext.extra_artifact_subtypes.insert(art);
            } else if let Some(ench) = LowerCtx::lookup_enchantment_subtype(raw) {
                spec.mod_ext.extra_enchantment_subtypes.insert(ench);
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:token-copy-non-creature-subtype",
                ));
            }
        }
    }
    Ok(())
}

fn build_predefined_token_program(
    kind: v2::PredefinedToken,
    vocab: &CreatureTypeVocabulary,
) -> LowerResult<(Program, TokenName)> {
    match kind {
        v2::PredefinedToken::Treasure => {
            let mut p = Program::artifact(None, Vec::new());
            p.artifact_subtypes.insert(ArtifactSubtype::Treasure);
            p.effect_defined_colors = Some(BTreeSet::new());
            p.mana.push(ManaAbility {
                id: ManaAbilityId(1),
                output: ManaOutput::ChooseColor {
                    amount: 1.into(),
                    colors: ManaOutput::all_colors(),
                }
                .with_modifier(ManaOutputModifier::Sacrifice(
                    ManaSacrificeCost::Source { tap: true },
                )),
            });
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Treasure)],
                },
            ))
        }
        v2::PredefinedToken::Clue => {
            let mut p = Program::artifact(
                None,
                vec![ActivatedAbility {
                    id: ActivatedAbilityId(1),
                    mana_cost: ManaCost::generic(2.into()),
                    source_cost: SourceCost::Sacrifice,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                            PlayerSelector::Resolving(ResolvingPlayer::Controller),
                            EngineValueExpr::literal(1),
                        )))],
                    ),
                }],
            );
            p.artifact_subtypes.insert(ArtifactSubtype::Clue);
            p.effect_defined_colors = Some(BTreeSet::new());
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Clue)],
                },
            ))
        }
        v2::PredefinedToken::Food => {
            let mut p = Program::artifact(
                None,
                vec![ActivatedAbility {
                    id: ActivatedAbilityId(1),
                    mana_cost: ManaCost::generic(2.into()),
                    source_cost: SourceCost::TapSacrifice,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                            PlayerSelector::Resolving(ResolvingPlayer::Controller),
                            EngineValueExpr::literal(3),
                        )))],
                    ),
                }],
            );
            p.artifact_subtypes.insert(ArtifactSubtype::Food);
            p.effect_defined_colors = Some(BTreeSet::new());
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Food)],
                },
            ))
        }
        v2::PredefinedToken::Blood => {
            let mut p = Program::artifact(
                None,
                vec![ActivatedAbility {
                    id: ActivatedAbilityId(1),
                    mana_cost: ManaCost::generic(1.into()),
                    source_cost: SourceCost::Discard {
                        mode: DiscardCostMode::SelectedOne,
                        tap_source: true,
                        sacrifice_source: true,
                    },
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                            PlayerSelector::Resolving(ResolvingPlayer::Controller),
                            EngineValueExpr::literal(1),
                        )))],
                    ),
                }],
            );
            p.artifact_subtypes.insert(ArtifactSubtype::Blood);
            p.effect_defined_colors = Some(BTreeSet::new());
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Blood)],
                },
            ))
        }
        v2::PredefinedToken::Map => {
            let act_id = ActivatedAbilityId(1);
            let mut p = Program::artifact(
                None,
                vec![ActivatedAbility {
                    id: act_id,
                    mana_cost: ManaCost::generic(1.into()),
                    source_cost: SourceCost::TapSacrifice,
                    body: ExecutableBody::new(
                        BodyTarget::filtered_permanent(EngineObjectFilter::creature().controlled()),
                        vec![Instruction::MutateObject(Box::new(
                            MutateObjectSpec::explore(ObjectQuery::from_move_subject(
                                MoveSubjectRef::TargetObject,
                            )),
                        ))],
                    ),
                }],
            );
            p.activation_tables
                .restrictions
                .insert(act_id, ActivationRestriction::Sorcery);
            p.artifact_subtypes.insert(ArtifactSubtype::Map);
            p.effect_defined_colors = Some(BTreeSet::new());
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Map)],
                },
            ))
        }
        v2::PredefinedToken::Powerstone => {
            let mut p = Program::artifact(None, Vec::new());
            p.artifact_subtypes.insert(ArtifactSubtype::Powerstone);
            p.effect_defined_colors = Some(BTreeSet::new());
            p.mana.push(ManaAbility {
                id: ManaAbilityId(1),
                output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Colourless, 1.into())]))
                    .restricted(ManaRestriction::NotNonartifactSpell),
            });
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Powerstone)],
                },
            ))
        }
        v2::PredefinedToken::Shard => {
            let mut p = Program::enchantment(None);
            p.activated.push(ActivatedAbility {
                id: ActivatedAbilityId(1),
                mana_cost: ManaCost::generic(2.into()),
                source_cost: SourceCost::Sacrifice,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![
                        Instruction::MutatePlayer(Box::new(MutatePlayerSpec::scry(
                            ResolvingPlayer::Controller,
                            EngineValueExpr::literal(1),
                        ))),
                        Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                            PlayerSelector::Resolving(ResolvingPlayer::Controller),
                            EngineValueExpr::literal(1),
                        ))),
                    ],
                ),
            });
            p.enchantment_subtypes.insert(EnchantmentSubtype::Shard);
            p.effect_defined_colors = Some(BTreeSet::new());
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Enchantment(EnchantmentSubtype::Shard)],
                },
            ))
        }
        v2::PredefinedToken::Lander => {
            let mut p = Program::artifact(
                None,
                vec![ActivatedAbility {
                    id: ActivatedAbilityId(1),
                    mana_cost: ManaCost::generic(2.into()),
                    source_cost: SourceCost::TapSacrifice,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::SearchLibrary {
                            filter: Box::new(LibrarySearch {
                                searcher: ResolvingPlayer::Controller,
                                source: SearchSource::OwnLibrary,
                                matcher: SearchCardMatcher::BasicLand,
                                mana_value: None,
                                count: SearchCount::UpTo(1),
                                pair_constraint: None,
                                destination: SearchDestination::Battlefield {
                                    tapped: true,
                                    post_entry: SearchBattlefieldPostEntry::None,
                                },
                                reveal: false,
                                shuffle: true,
                                conjunctive_slots: Vec::new(),
                            }),
                        }],
                    ),
                }],
            );
            p.artifact_subtypes.insert(ArtifactSubtype::Lander);
            p.effect_defined_colors = Some(BTreeSet::new());
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Lander)],
                },
            ))
        }
        v2::PredefinedToken::Junk => {
            let act_id = ActivatedAbilityId(1);
            let bind_id = BindingId(1);
            let mut exile_spec = ZoneOpSpec::move_all(
                ObjectQuery::ZoneScan {
                    zone: QueryZone::Library(Box::new(PlayerSelector::Resolving(
                        ResolvingPlayer::Controller,
                    ))),
                    filter: Box::new(EngineObjectFilter::any()),
                    slice: QuerySlice::Top(Box::new(EngineValueExpr::literal(1))),
                },
                EngineZoneDest::exile(),
            );
            exile_spec.bind_moved = Some(bind_id);
            let mut p = Program::artifact(
                None,
                vec![ActivatedAbility {
                    id: act_id,
                    mana_cost: ManaCost::free(),
                    source_cost: SourceCost::TapSacrifice,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![
                            Instruction::ZoneOp(Box::new(exile_spec)),
                            Instruction::ApplyContinuous(Box::new(
                                ApplyContinuousSpec::play_permission(
                                    ObjectQuery::Bound(bind_id),
                                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                                    ResolvedDuration::UntilEndOfTurn,
                                    false,
                                    false,
                                    false,
                                ),
                            )),
                        ],
                    ),
                }],
            );
            p.activation_tables
                .restrictions
                .insert(act_id, ActivationRestriction::Sorcery);
            p.artifact_subtypes.insert(ArtifactSubtype::Junk);
            p.effect_defined_colors = Some(BTreeSet::new());
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Junk)],
                },
            ))
        }
        v2::PredefinedToken::Gold => {
            let mut p = Program::artifact(None, Vec::new());
            p.artifact_subtypes.insert(ArtifactSubtype::Gold);
            p.effect_defined_colors = Some(BTreeSet::new());
            p.mana.push(ManaAbility {
                id: ManaAbilityId(1),
                output: ManaOutput::ChooseColor {
                    amount: 1.into(),
                    colors: ManaOutput::all_colors(),
                }
                .with_modifier(ManaOutputModifier::Sacrifice(
                    ManaSacrificeCost::Source { tap: false },
                )),
            });
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Gold)],
                },
            ))
        }
        v2::PredefinedToken::Incubator => {
            let phyrexian = vocab
                .resolve_label("Phyrexian")
                .ok_or(LoweringError::Unsupported(
                    "v2:predefined-token-missing-phyrexian",
                ))?;
            let mut back = Program::creature(None, 0.into(), 0.into(), BTreeSet::from([phyrexian]));
            back.card_types.insert(CardType::Artifact);
            back.effect_defined_colors = Some(BTreeSet::new());
            if let Ok(name) = EnglishCardName::new("Phyrexian Token".to_string()) {
                back.names = spellwake_contracts::names::ObjectNames::single(name);
            }
            let mut p = Program::artifact(
                None,
                vec![ActivatedAbility {
                    id: ActivatedAbilityId(1),
                    mana_cost: ManaCost::generic(2.into()),
                    source_cost: SourceCost::None,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                            ObjectQuery::Source,
                            EngineObjectMutation::Orientation(OrientationOp::Transform),
                        )))],
                    ),
                }],
            );
            p.artifact_subtypes.insert(ArtifactSubtype::Incubator);
            p.effect_defined_colors = Some(BTreeSet::new());
            p.transform_back = Some(Box::new(back));
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Incubator)],
                },
            ))
        }
        v2::PredefinedToken::Walker => {
            let zombie = vocab
                .resolve_label("Zombie")
                .ok_or(LoweringError::Unsupported(
                    "v2:predefined-token-missing-zombie",
                ))?;
            let mut p = Program::creature(None, 2.into(), 2.into(), BTreeSet::from([zombie]));
            p.effect_defined_colors = Some(BTreeSet::from([Color::Black]));
            let name = EnglishCardName::new("Walker".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::Mutagen => {
            let act_id = ActivatedAbilityId(1);
            let mut p = Program::artifact(
                None,
                vec![ActivatedAbility {
                    id: act_id,
                    mana_cost: ManaCost::generic(1.into()),
                    source_cost: SourceCost::TapSacrifice,
                    body: ExecutableBody::new(
                        BodyTarget::SINGLE_CREATURE,
                        vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                            ObjectQuery::Targets,
                            EngineObjectMutation::Counters(CounterOp::Add {
                                kind: EngineCounterKind::PlusOne,
                                amount: EngineValueExpr::literal(1),
                            }),
                        )))],
                    ),
                }],
            );
            p.activation_tables
                .restrictions
                .insert(act_id, ActivationRestriction::Sorcery);
            p.artifact_subtypes.insert(ArtifactSubtype::Mutagen);
            p.effect_defined_colors = Some(BTreeSet::new());
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Mutagen)],
                },
            ))
        }
        v2::PredefinedToken::WickedRole
        | v2::PredefinedToken::MonsterRole
        | v2::PredefinedToken::RoyalRole
        | v2::PredefinedToken::SorcererRole
        | v2::PredefinedToken::CursedRole
        | v2::PredefinedToken::YoungHeroRole
        | v2::PredefinedToken::VirtuousRole => build_role_token_program(kind),
        v2::PredefinedToken::Role => Err(LoweringError::Unsupported(
            "v2:predefined-token-generic-role",
        )),
        v2::PredefinedToken::Tarmogoyf => {
            let lhurgoyf = vocab
                .resolve_label("Lhurgoyf")
                .ok_or(LoweringError::Unsupported(
                    "v2:predefined-token-missing-lhurgoyf",
                ))?;
            let cost = ManaCost {
                generic: 1.into(),
                required: BTreeMap::from([(ManaType::Green, 1.into())]),
            };
            let mut p =
                Program::creature(Some(cost), 0.into(), 1.into(), BTreeSet::from([lhurgoyf]));
            if let ProgramKind::Permanent(def) = &mut p.kind {
                def.printed_pt = Some(PrintedPowerToughness {
                    power: PrintedStat::Star {
                        multiplier: 1.into(),
                        offset: 0.into(),
                    },
                    toughness: PrintedStat::Star {
                        multiplier: 1.into(),
                        offset: 1.into(),
                    },
                });
            }
            let types_count = EngineValueExpr::PlayerStat(
                PlayerStatExpr::GraveyardDistinctCardTypes(AffectedPlayers::EachPlayer),
            );
            let power_expr = NumericExpression::Eval(Box::new(types_count.clone()));
            let toughness_expr = NumericExpression::Add(
                Box::new(NumericExpression::Eval(Box::new(types_count))),
                Box::new(NumericExpression::Literal(1.into())),
            );
            p.continuous = Some(Box::new(StaticContinuousAbility::CharacteristicDefining {
                id: StaticAbilityId(1),
                parts: DefiningParts(vec![DefiningPart::PowerToughness {
                    power: Some(Box::new(power_expr)),
                    toughness: Some(Box::new(toughness_expr)),
                }]),
            }));
            let name = EnglishCardName::new("Tarmogoyf".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::Heartwood => {
            let mut p = Program::artifact(None, Vec::new());
            p.artifact_subtypes.insert(ArtifactSubtype::Heartwood);
            p.effect_defined_colors = Some(BTreeSet::from([Color::Red, Color::Green]));
            p.mana.push(ManaAbility {
                id: ManaAbilityId(1),
                output: ManaOutput::ChooseColor {
                    amount: 1.into(),
                    colors: BTreeSet::from([ManaType::Red, ManaType::Green]),
                },
            });
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Heartwood)],
                },
            ))
        }
        v2::PredefinedToken::Vibranium => {
            let mut p = Program::artifact(None, Vec::new());
            p.artifact_subtypes.insert(ArtifactSubtype::Vibranium);
            p.printed_keywords.insert(KeywordAbility::Indestructible);
            p.effect_defined_colors = Some(BTreeSet::new());
            p.mana.push(ManaAbility {
                id: ManaAbilityId(1),
                output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Colourless, 1.into())]))
                    .restricted(ManaRestriction::NotNonartifactSpell),
            });
            Ok((
                p,
                TokenName::Default {
                    ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Vibranium)],
                },
            ))
        }
        v2::PredefinedToken::Mutavault => {
            let all_creature_types: BTreeSet<CreatureTypeId> = vocab
                .members()
                .iter()
                .filter_map(|m| vocab.resolve_label(m))
                .collect();
            if all_creature_types.is_empty() {
                return Err(LoweringError::Unsupported("v2:predefined-token-mutavault"));
            }
            let mut p = Program::land(
                BTreeSet::new(),
                vec![ManaAbility {
                    id: ManaAbilityId(1),
                    output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Colourless, 1.into())])),
                }],
            );
            p.effect_defined_colors = Some(BTreeSet::new());
            p.activated.push(ActivatedAbility {
                id: ActivatedAbilityId(1),
                mana_cost: ManaCost::generic(1.into()),
                source_cost: SourceCost::None,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::resolved_parts(
                            ObjectQuery::Source,
                            ResolvedPartsSpec(vec![
                                ResolvedPartSpec::Type(TypeChangeSpec {
                                    land_subtypes: SubtypeOperation::Keep,
                                    supertypes: TypeOperation::Keep,
                                    types: TypeOperation::Add(BTreeSet::from([CardType::Creature])),
                                    subtypes: SubtypeOperation::Add(
                                        InstructionSubtypeOperand::Literal(all_creature_types),
                                    ),
                                }),
                                ResolvedPartSpec::SetPT(PowerToughness {
                                    power: 2.into(),
                                    toughness: 2.into(),
                                }),
                            ]),
                            ResolvedDuration::UntilEndOfTurn,
                        ),
                    ))],
                ),
            });
            let name = EnglishCardName::new("Mutavault".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::Gingerbrute => {
            let golem = vocab
                .resolve_label("Golem")
                .ok_or(LoweringError::Unsupported("v2:predefined-token-no-golem"))?;
            let haste_filter = EngineObjectFilter::creature().with_keyword(KeywordAbility::Haste);
            let mut p = Program::creature(
                Some(ManaCost::generic(1.into())),
                1.into(),
                1.into(),
                BTreeSet::from([golem]),
            );
            p.printed_keywords.insert(KeywordAbility::Haste);
            p.card_types.insert(CardType::Artifact);
            p.artifact_subtypes.insert(ArtifactSubtype::Food);
            p.effect_defined_colors = Some(BTreeSet::new());
            p.activated.push(ActivatedAbility {
                id: ActivatedAbilityId(1),
                mana_cost: ManaCost::generic(1.into()),
                source_cost: SourceCost::None,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::resolved_parts(
                            ObjectQuery::Source,
                            spellwake_engine::characteristics::ResolvedPartsSpec(vec![
                                spellwake_engine::characteristics::ResolvedPartSpec::BlockingRestriction(
                                    spellwake_engine::characteristics::BlockingRestriction::OnlyBlockedByMatching(
                                        haste_filter,
                                    ),
                                ),
                            ]),
                            ResolvedDuration::UntilEndOfTurn,
                        ),
                    ))],
                ),
            });
            p.activated.push(ActivatedAbility {
                id: ActivatedAbilityId(2),
                mana_cost: ManaCost::generic(2.into()),
                source_cost: SourceCost::TapSacrifice,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        EngineValueExpr::literal(3),
                    )))],
                ),
            });
            let name = EnglishCardName::new("Gingerbrute".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::SpellgorgerWeird => {
            let weird = vocab
                .resolve_label("Weird")
                .ok_or(LoweringError::Unsupported("v2:predefined-token-no-weird"))?;
            let (cost, _, _) = atoms::lower_mana_cost(&v2::ManaCost {
                symbols: vec![v2::ManaSymbol::Generic(2), v2::ManaSymbol::Red],
            })?;
            let mut p = Program::creature(Some(cost), 2.into(), 2.into(), BTreeSet::from([weird]));
            p.effect_defined_colors = Some(BTreeSet::from([Color::Red]));
            p.triggered.push(TriggeredAbility {
                id: TriggeredAbilityId(1),
                condition: TriggerSpec::new(TriggerEvent::SpellCast {
                    caster: spellwake_engine::program::TriggerPlayerScope::Relation(
                        spellwake_engine::program::PlayerRelation::Controller,
                    ),
                    filter: spellwake_engine::program::SpellFilter::noncreature(),
                    self_cast: false,
                    include_copy: false,
                    min_mana_value: None,
                }),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Source,
                        EngineObjectMutation::Counters(CounterOp::Add {
                            kind: EngineCounterKind::PlusOne,
                            amount: EngineValueExpr::literal(1),
                        }),
                    )))],
                ),
            });
            let name = EnglishCardName::new("Spellgorger Weird".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::GiantBadger => {
            let badger = vocab
                .resolve_label("Badger")
                .ok_or(LoweringError::Unsupported("v2:predefined-token-no-badger"))?;
            let (cost, _, _) = atoms::lower_mana_cost(&v2::ManaCost {
                symbols: vec![
                    v2::ManaSymbol::Generic(1),
                    v2::ManaSymbol::Green,
                    v2::ManaSymbol::Green,
                ],
            })?;
            let mut p = Program::creature(Some(cost), 2.into(), 2.into(), BTreeSet::from([badger]));
            p.effect_defined_colors = Some(BTreeSet::from([Color::Green]));
            p.triggered.push(TriggeredAbility {
                id: TriggeredAbilityId(1),
                condition: TriggerSpec::new(TriggerEvent::BlocksOrBlocked {
                    subject: EngineObjectFilter::self_object(),
                    kind: spellwake_engine::program::BlockTriggerKind::Blocks,
                }),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::resolved_parts(
                            ObjectQuery::Source,
                            ResolvedPartsSpec(vec![ResolvedPartSpec::ModifyPT(PowerToughness {
                                power: 2.into(),
                                toughness: 2.into(),
                            })]),
                            ResolvedDuration::UntilEndOfTurn,
                        ),
                    ))],
                ),
            });
            let name = EnglishCardName::new("Giant Badger".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::BlackLotus => {
            let mut p = Program::artifact(Some(ManaCost::free()), Vec::new());
            p.effect_defined_colors = Some(BTreeSet::new());
            p.mana.push(ManaAbility {
                id: ManaAbilityId(1),
                output: ManaOutput::ChooseColor {
                    amount: 3.into(),
                    colors: ManaOutput::all_colors(),
                }
                .with_modifier(ManaOutputModifier::Sacrifice(
                    ManaSacrificeCost::Source { tap: true },
                )),
            });
            let name = EnglishCardName::new("Black Lotus".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::FerozsBan => {
            let mut p = Program::artifact(Some(ManaCost::generic(6.into())), Vec::new());
            p.effect_defined_colors = Some(BTreeSet::new());
            p.additional_battlefield_abilities
                .push(StaticContinuousAbility::CostModifier {
                    id: StaticAbilityId(1),
                    modifier: spellwake_engine::characteristics::SpellCostModifier::Increase {
                        controller: ControllerSelector::Any,
                        matching: spellwake_engine::program::SpellFilter::creature(),
                        amount: spellwake_engine::characteristics::SpellDiscount::Fixed(
                            std::num::NonZeroU8::new(2).expect("2 is non-zero"),
                        ),
                    },
                });
            let name = EnglishCardName::new("Feroz's Ban".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::ScrybSprites => {
            let faerie = vocab
                .resolve_label("Faerie")
                .ok_or(LoweringError::Unsupported("v2:predefined-token-no-faerie"))?;
            let (cost, _, _) = atoms::lower_mana_cost(&v2::ManaCost {
                symbols: vec![v2::ManaSymbol::Green],
            })?;
            let mut p = Program::creature(Some(cost), 1.into(), 1.into(), BTreeSet::from([faerie]));
            p.effect_defined_colors = Some(BTreeSet::from([Color::Green]));
            p.printed_keywords.insert(KeywordAbility::Flying);
            let name = EnglishCardName::new("Scryb Sprites".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::BaneslayerAngel => {
            let angel = vocab
                .resolve_label("Angel")
                .ok_or(LoweringError::Unsupported("v2:predefined-token-no-angel"))?;
            let demon = vocab
                .resolve_label("Demon")
                .ok_or(LoweringError::Unsupported("v2:predefined-token-no-demon"))?;
            let dragon = vocab
                .resolve_label("Dragon")
                .ok_or(LoweringError::Unsupported("v2:predefined-token-no-dragon"))?;
            let (cost, _, _) = atoms::lower_mana_cost(&v2::ManaCost {
                symbols: vec![
                    v2::ManaSymbol::Generic(3),
                    v2::ManaSymbol::White,
                    v2::ManaSymbol::White,
                ],
            })?;
            let mut p = Program::creature(Some(cost), 5.into(), 5.into(), BTreeSet::from([angel]));
            p.effect_defined_colors = Some(BTreeSet::from([Color::White]));
            p.printed_keywords.insert(KeywordAbility::Flying);
            p.printed_keywords.insert(KeywordAbility::FirstStrike);
            p.printed_keywords.insert(KeywordAbility::Lifelink);
            p.printed_keywords
                .insert(KeywordAbility::ProtectionFromSubtype(
                    spellwake_engine::characteristics::SubtypeProtection {
                        subtype: demon,
                        creatures_only: false,
                        exclude_subtype: false,
                    },
                ));
            p.printed_keywords
                .insert(KeywordAbility::ProtectionFromSubtype(
                    spellwake_engine::characteristics::SubtypeProtection {
                        subtype: dragon,
                        creatures_only: false,
                        exclude_subtype: false,
                    },
                ));
            let name = EnglishCardName::new("Baneslayer Angel".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::AkromaAngelOfWrath => {
            let angel = vocab
                .resolve_label("Angel")
                .ok_or(LoweringError::Unsupported("v2:predefined-token-no-angel"))?;
            let (cost, _, _) = atoms::lower_mana_cost(&v2::ManaCost {
                symbols: vec![
                    v2::ManaSymbol::Generic(5),
                    v2::ManaSymbol::White,
                    v2::ManaSymbol::White,
                    v2::ManaSymbol::White,
                ],
            })?;
            let mut p = Program::creature(Some(cost), 6.into(), 6.into(), BTreeSet::from([angel]));
            p.supertypes
                .insert(spellwake_engine::program::Supertype::Legendary);
            p.effect_defined_colors = Some(BTreeSet::from([Color::White]));
            p.printed_keywords.insert(KeywordAbility::Flying);
            p.printed_keywords.insert(KeywordAbility::FirstStrike);
            p.printed_keywords.insert(KeywordAbility::Vigilance);
            p.printed_keywords.insert(KeywordAbility::Trample);
            p.printed_keywords.insert(KeywordAbility::Haste);
            p.printed_keywords
                .insert(KeywordAbility::ProtectionFromBlack);
            p.printed_keywords.insert(KeywordAbility::ProtectionFromRed);
            let name = EnglishCardName::new("Akroma, Angel of Wrath".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::LordOfThePit => {
            let demon = vocab
                .resolve_label("Demon")
                .ok_or(LoweringError::Unsupported("v2:predefined-token-no-demon"))?;
            let (cost, _, _) = atoms::lower_mana_cost(&v2::ManaCost {
                symbols: vec![
                    v2::ManaSymbol::Generic(4),
                    v2::ManaSymbol::Black,
                    v2::ManaSymbol::Black,
                    v2::ManaSymbol::Black,
                ],
            })?;
            let mut p = Program::creature(Some(cost), 7.into(), 7.into(), BTreeSet::from([demon]));
            p.effect_defined_colors = Some(BTreeSet::from([Color::Black]));
            p.printed_keywords.insert(KeywordAbility::Flying);
            p.printed_keywords.insert(KeywordAbility::Trample);
            let other_creature_query = ObjectQuery::ZoneScan {
                zone: QueryZone::Battlefield,
                filter: Box::new(
                    EngineObjectFilter::creature()
                        .controlled()
                        .other_than_trigger_source(),
                ),
                slice: QuerySlice::All,
            };
            let mut sac_op = ZoneOpSpec::sacrifice(
                AffectedPlayers::One(ResolvingPlayer::Controller),
                EngineValueExpr::literal(1),
                spellwake_engine::program::PermanentTypeFilter {
                    any_types: BTreeSet::from([CardType::Creature]),
                    required_types: BTreeSet::new(),
                    forbidden_types: BTreeSet::new(),
                    object_filter: None,
                },
            );
            sac_op.source = other_creature_query;
            sac_op.bind_succeeded = Some(BindingId(1));
            p.triggered.push(TriggeredAbility {
                id: TriggeredAbilityId(1),
                condition: TriggerSpec::new(TriggerEvent::StepBegan {
                    step: spellwake_engine::turn::Step::Upkeep,
                    player: spellwake_engine::program::TriggerPlayerScope::Relation(
                        spellwake_engine::program::PlayerRelation::Controller,
                    ),
                }),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![
                        Instruction::ZoneOp(Box::new(sac_op)),
                        Instruction::BranchCondition {
                            condition: Box::new(spellwake_engine::toolbox::ConditionExpr::Not(
                                Box::new(spellwake_engine::toolbox::ConditionExpr::BoundBool(
                                    BindingId(1),
                                )),
                            )),
                            destination: 3,
                        },
                        Instruction::DealDamage(Box::new(
                            spellwake_engine::toolbox::DealDamageSpec::new(
                                spellwake_engine::toolbox::DamageSourceQuery::Objects(
                                    ObjectQuery::Source,
                                ),
                                spellwake_engine::toolbox::DamageTargetQuery::Players(
                                    PlayerSelector::Group(AffectedPlayers::One(
                                        ResolvingPlayer::Controller,
                                    )),
                                ),
                                spellwake_engine::program::DamageAmountSpec::Expr(
                                    EngineValueExpr::literal(7),
                                ),
                            ),
                        )),
                    ],
                ),
            });
            let name = EnglishCardName::new("Lord of the Pit".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::DeepDishPizza => {
            let mut p = Program::artifact(
                None,
                vec![ActivatedAbility {
                    id: ActivatedAbilityId(1),
                    mana_cost: ManaCost::generic(3.into()),
                    source_cost: SourceCost::TapSacrifice,
                    body: ExecutableBody::new(
                        BodyTarget::None,
                        vec![
                            Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                                EngineValueExpr::literal(3),
                            ))),
                            Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                                EngineValueExpr::literal(1),
                            ))),
                        ],
                    ),
                }],
            );
            p.artifact_subtypes.insert(ArtifactSubtype::Food);
            p.effect_defined_colors = Some(BTreeSet::new());
            let name = EnglishCardName::new("Deep Dish Pizza".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::Wastes => {
            let mut p = Program::land(
                BTreeSet::new(),
                vec![ManaAbility {
                    id: ManaAbilityId(1),
                    output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Colourless, 1.into())])),
                }],
            );
            p.effect_defined_colors = Some(BTreeSet::new());
            let name = EnglishCardName::new("Wastes".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::ManaConfluence => {
            let mut p = Program::land(
                BTreeSet::new(),
                vec![ManaAbility {
                    id: ManaAbilityId(1),
                    output: ManaOutput::ChooseColor {
                        amount: 1.into(),
                        colors: BTreeSet::from([
                            ManaType::White,
                            ManaType::Blue,
                            ManaType::Black,
                            ManaType::Red,
                            ManaType::Green,
                        ]),
                    }
                    .with_modifier(ManaOutputModifier::PayLife(1.into())),
                }],
            );
            p.effect_defined_colors = Some(BTreeSet::new());
            let name = EnglishCardName::new("Mana Confluence".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
        v2::PredefinedToken::QuestingRole => build_role_token_program(kind),
        v2::PredefinedToken::LorthosTheTidemaker => {
            let mut creature_subtypes = BTreeSet::new();
            if let Some(id) = vocab.resolve_label("Octopus") {
                creature_subtypes.insert(id);
            }
            let mut casting_cost = ManaCost::generic(RulesInteger::from(5));
            casting_cost
                .required
                .insert(ManaType::Blue, RulesInteger::from(3));
            let mut p = Program::new(
                BTreeSet::from([CardType::Creature]),
                creature_subtypes,
                BTreeSet::new(),
                ProgramKind::Permanent(PermanentDefinition {
                    as_enters_body: None,
                    entry_tap_unless_pay_life: None,
                    x_mana_allowed_types: BTreeSet::new(),
                    x_mana_max_one_per_color: false,
                    entry_tap: None,
                    attachment: None,
                    printed_pt: Some(PrintedPowerToughness::from(PowerToughness {
                        power: RulesInteger::from(8),
                        toughness: RulesInteger::from(8),
                    })),
                    casting_cost: Some(casting_cost),
                }),
            );
            p.supertypes
                .insert(spellwake_engine::program::Supertype::Legendary);
            p.effect_defined_colors = Some(BTreeSet::from([Color::Blue]));
            // Whenever Lorthos, the Tidemaker attacks, you may pay {8}. If you do, tap up to eight
            // target permanents. Those permanents don't untap during their controllers' next untap steps.
            let targets_slot = spellwake_engine::toolbox::BindingId(0);
            let attack_body = ExecutableBody::new(
                BodyTarget::None,
                vec![
                    Instruction::PromptChoice(Box::new(
                        spellwake_engine::toolbox::PromptChoiceSpec::offer_dynamic_mana_payment(
                            ResolvingPlayer::Controller,
                            ManaCost::generic(RulesInteger::from(8)),
                            EngineValueExpr::literal(0),
                            1,
                            4,
                        ),
                    )),
                    Instruction::PromptChoice(Box::new(
                        spellwake_engine::toolbox::PromptChoiceSpec {
                            chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                            domain: spellwake_engine::toolbox::PromptDomain::Objects {
                                query: ObjectQuery::zone(
                                    QueryZone::Battlefield,
                                    EngineObjectFilter::any(),
                                ),
                                min: Box::new(EngineValueExpr::literal(0)),
                                max: Box::new(EngineValueExpr::literal(8)),
                                constraint: None,
                                max_total_power: None,
                                min_total_power: None,
                                hidden: false,
                                append_bindings: false,
                            },
                            category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                            bind_to: targets_slot,
                            bind_unchosen: None,
                            tag_partition: None,
                            auto_resolve_trivial: false,
                            option_branches: Vec::new(),
                        },
                    )),
                    Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Bound(targets_slot),
                        EngineObjectMutation::TapState(spellwake_engine::toolbox::TapStateOp::Set(
                            true,
                        )),
                    ))),
                    Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Bound(targets_slot),
                        EngineObjectMutation::TapState(
                            spellwake_engine::toolbox::TapStateOp::SkipNextUntap,
                        ),
                    ))),
                ],
            );
            p.triggered.push(TriggeredAbility {
                id: TriggeredAbilityId(1),
                condition: TriggerSpec::new(TriggerEvent::Attacks {
                    subject: EngineObjectFilter::self_object(),
                    mode: spellwake_engine::program::AttackTriggerMode::Individual {
                        capture_defender: false,
                    },
                }),
                grouping: TriggerGrouping::EachOccurrence,
                body: attack_body,
            });
            let name = EnglishCardName::new("Lorthos, the Tidemaker".to_string())
                .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
            Ok((p, TokenName::Specified(name)))
        }
    }
}

fn build_role_token_program(kind: v2::PredefinedToken) -> LowerResult<(Program, TokenName)> {
    let mut p = Program::aura(None, EnchantRestriction::Creature);
    p.enchantment_subtypes.insert(EnchantmentSubtype::Role);
    p.effect_defined_colors = Some(BTreeSet::new());

    let attached_sel = PermanentSelector {
        attached_to_source: true,
        controller: ControllerSelector::Any,
        ..PermanentSelector::default()
    };
    let plus_one_pair = NumericPair {
        power: NumericExpression::Literal(1.into()),
        toughness: NumericExpression::Literal(1.into()),
    };

    let role_name = match kind {
        v2::PredefinedToken::CursedRole => {
            p.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
                id: StaticAbilityId(1),
                selector: attached_sel,
                parts: StaticParts(vec![StaticPart::SetPT(plus_one_pair)]),
            }));
            "Cursed"
        }
        v2::PredefinedToken::MonsterRole => {
            p.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
                id: StaticAbilityId(1),
                selector: attached_sel,
                parts: StaticParts(vec![
                    StaticPart::ModifyPT(plus_one_pair),
                    StaticPart::Abilities(AbilityChange::grant_keywords([KeywordAbility::Trample])),
                ]),
            }));
            "Monster"
        }
        v2::PredefinedToken::RoyalRole => {
            let ward = TriggeredAbility::ward(TriggeredAbilityId(1), ManaCost::generic(1.into()));
            p.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
                id: StaticAbilityId(1),
                selector: attached_sel,
                parts: StaticParts(vec![
                    StaticPart::ModifyPT(plus_one_pair),
                    StaticPart::GrantTrigger(Box::new(ward)),
                ]),
            }));
            "Royal"
        }
        v2::PredefinedToken::SorcererRole => {
            let scry_trig = TriggeredAbility {
                id: TriggeredAbilityId(1),
                condition: TriggerSpec::self_attacks(),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::scry(
                        ResolvingPlayer::Controller,
                        EngineValueExpr::literal(1),
                    )))],
                ),
            };
            p.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
                id: StaticAbilityId(1),
                selector: attached_sel,
                parts: StaticParts(vec![
                    StaticPart::ModifyPT(plus_one_pair),
                    StaticPart::GrantTrigger(Box::new(scry_trig)),
                ]),
            }));
            "Sorcerer"
        }
        v2::PredefinedToken::WickedRole => {
            p.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
                id: StaticAbilityId(1),
                selector: attached_sel,
                parts: StaticParts(vec![StaticPart::ModifyPT(plus_one_pair)]),
            }));
            p.triggered.push(TriggeredAbility {
                id: TriggeredAbilityId(1),
                condition: TriggerSpec::new(TriggerEvent::Dies {
                    subject: EngineObjectFilter::self_object(),
                    mode: DiesTriggerMode::Permanent,
                }),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::lose(
                        PlayerSelector::Group(AffectedPlayers::EachOpponent),
                        EngineValueExpr::literal(1),
                    )))],
                ),
            });
            "Wicked"
        }
        v2::PredefinedToken::YoungHeroRole => {
            let attack_trig = TriggeredAbility {
                id: TriggeredAbilityId(1),
                condition: TriggerSpec::self_attacks().only_if_rechecked(
                    spellwake_engine::toolbox::ConditionExpr::from_resolution(
                        ResolutionCondition {
                            left: EngineValueExpr::ObjectStat {
                                subject: ValueObjectRef::AbilitySource,
                                stat: ObjectStatKind::Toughness,
                            },
                            comparison: Comparison::LessOrEqual,
                            right: EngineValueExpr::literal(3),
                        },
                    ),
                ),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Source,
                        EngineObjectMutation::Counters(CounterOp::Add {
                            kind: EngineCounterKind::PlusOne,
                            amount: EngineValueExpr::literal(1),
                        }),
                    )))],
                ),
            };
            p.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
                id: StaticAbilityId(1),
                selector: attached_sel,
                parts: StaticParts(vec![StaticPart::GrantTrigger(Box::new(attack_trig))]),
            }));
            "Young Hero"
        }
        v2::PredefinedToken::VirtuousRole => {
            let ench_count = NumericExpression::Count {
                selector: PermanentSelector {
                    controller: ControllerSelector::SourceController,
                    required_types: BTreeSet::from([CardType::Enchantment]),
                    ..PermanentSelector::default()
                },
                multiplier: 1.into(),
                offset: 0.into(),
            };
            p.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
                id: StaticAbilityId(1),
                selector: attached_sel,
                parts: StaticParts(vec![StaticPart::ModifyPT(NumericPair {
                    power: ench_count.clone(),
                    toughness: ench_count,
                })]),
            }));
            "Virtuous"
        }
        v2::PredefinedToken::QuestingRole => {
            let mut small_blocker_clause = spellwake_engine::program::ObjectClause::creature();
            small_blocker_clause.power = spellwake_engine::program::PowerFilter::AtMost(2);
            let mut pw_clause = spellwake_engine::program::ObjectClause::any();
            pw_clause.required_types = spellwake_engine::program::CardTypeMask::PLANESWALKER;
            pw_clause.controller = spellwake_engine::program::ControllerFilter::RelatedPlayer;
            let pw_damage_trig = TriggeredAbility {
                id: TriggeredAbilityId(1),
                condition: TriggerSpec::new(TriggerEvent::DealsDamage {
                    source: EngineObjectFilter::self_object(),
                    recipient: spellwake_engine::program::DamageTriggerRecipient::Opponent,
                    combat_only: true,
                }),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::filtered_permanent(EngineObjectFilter::Clause(pw_clause)),
                    vec![Instruction::DealDamage(Box::new(
                        spellwake_engine::toolbox::DealDamageSpec::new(
                            spellwake_engine::toolbox::DamageSourceQuery::Objects(
                                ObjectQuery::Source,
                            ),
                            spellwake_engine::toolbox::DamageTargetQuery::Objects(
                                ObjectQuery::from_move_subject(MoveSubjectRef::TargetObject),
                            ),
                            spellwake_engine::program::DamageAmountSpec::Expr(
                                EngineValueExpr::EventValue(
                                    spellwake_engine::program::EventValueKind::CombatDamageToPlayer,
                                ),
                            ),
                        ),
                    ))],
                ),
            };
            p.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
                id: StaticAbilityId(1),
                selector: attached_sel,
                parts: StaticParts(vec![
                    StaticPart::Abilities(AbilityChange::grant_keywords([
                        KeywordAbility::Vigilance,
                        KeywordAbility::Deathtouch,
                        KeywordAbility::Haste,
                    ])),
                    StaticPart::BlockingRestriction(
                        spellwake_engine::characteristics::BlockingRestriction::CannotBeBlockedByMatching(
                            EngineObjectFilter::Clause(small_blocker_clause),
                        ),
                    ),
                    StaticPart::GrantStatic(Box::new(StaticContinuousAbility::DamageRule {
                        id: StaticAbilityId(2),
                        rule: spellwake_engine::characteristics::StaticDamageRule::CombatDamageCannotBePrevented {
                            controlled_creatures_only: true,
                        },
                    })),
                    StaticPart::GrantTrigger(Box::new(pw_damage_trig)),
                ]),
            }));
            "Questing"
        }
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:predefined-token-unknown-role",
            ));
        }
    };

    let name = EnglishCardName::new(role_name.to_string())
        .map_err(|_| LoweringError::Unsupported("v2:predefined-token-name-invalid"))?;
    Ok((p, TokenName::Specified(name)))
}

/// Expand card self-reference tilde `~` inside a `CopyException::SetName` payload
/// (e.g., `"~'s Warform"` on `"Mishra, Eminent One"` -> `"Mishra's Warform"`).
fn expand_copy_override_name(raw: &str, face_name: &str) -> String {
    if !raw.contains('~') {
        return raw.to_string();
    }
    let replacement = if raw.contains("~'s") {
        face_name
            .split_once(',')
            .map_or(face_name, |(short, _)| short.trim())
    } else {
        face_name
    };
    raw.replace('~', replacement)
}
