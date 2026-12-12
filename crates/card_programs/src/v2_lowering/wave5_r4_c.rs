//! Lowering for Stage 2 Round 4 Lane 3 (Wave 5 Effects Batch C — 13 cards).
//!
//! Strictly orthogonal, semantically faithful lowering for:
//! - `GuessNotedWordOrLetter` (`Hangman`)
//! - `CheckOffCompletedObjective` (`Map to Lorthos's Temple`)
//! - `SameIsTrueForAbility` (`Oddric, Lunar Marquis`)
//! - `RemoveFromMatch` (`Jester's Sombrero`)
//! - `DeleteFirstLetterOfName` (`Stet, Draconic Proofreader`)
//! - `CastCopyOfNamedSpell` (`Discord, Lord of Disharmony`)
//! - `SimultaneousZones` (`Masterful Ninja`)
//! - `AssignCreaturesToBattlefieldSide` & `CreaturesEnterOnBattlefieldSide` (`Problematic Volcano`)
//! - `CombineWithHost` (`Teacher's Pet`)
//! - `ModifyNumberOrWordOnObject` (`Truss, Chief Engineer`)
//! - `DealLibraryIntoLibraries` & `ShuffleLibrariesTogether` (`Split Screen`)
//! - `OrderAndRevealHandUntilStopThenDiscardLast` (`Zyym, Mesmeric Lord`)
//! - `AdjustValueChoice` (`Scooch`)

use spellwake_contracts::RulesInteger;
use spellwake_engine::{
    activated::{ActivatedAbility, ActivatedAbilityId, SourceCost},
    characteristics::{PowerToughness, ResolvedDuration, ResolvedPartSpec, ResolvedPartsSpec},
    mana::ManaCost,
    program::{
        AffectedPlayers, AnyTargetKind, BodyTarget, ExecutableBody, Instruction, MultiTargetSpec,
        ObjectFilter as EngineObjectFilter, PlayerTargetFilter, ResolvingPlayer, SingleTargetKind,
        TargetBound, TargetSlotSpec, TriggerEvent, TriggerFromZone, TriggerSpec,
        ValueExpr as EngineValueExpr, ZoneKind as EngineZoneKind,
    },
    toolbox::{
        AdjustLifeSpec, ApplyContinuousSpec, ChoiceCategory, ConditionExpr as EngineConditionExpr,
        ExecValue, GraveyardSemantics, MutateObjectSpec, MutatePlayerSpec,
        ObjectMutation as EngineObjectMutation, ObjectQuery, ObjectStateMarkerOp,
        PlayerMutation as EnginePlayerMutation, PlayerSelector, PromptChoiceSpec, PromptDomain,
        QueryZone, ZoneDest as EngineZoneDest, ZoneOpSpec, ZoneSelection,
    },
};
use spellwake_oracle_compiler::v2::ir as v2;

use crate::v2_lowering::{
    atoms,
    ctx::{BodyAcc, LowerCtx},
    effect,
    error::{LowerResult, LoweringError},
    filter, value,
};

fn lower_zone_kind(z: v2::ZoneKind) -> Option<EngineZoneKind> {
    match z {
        v2::ZoneKind::Battlefield => Some(EngineZoneKind::Battlefield),
        v2::ZoneKind::Hand => Some(EngineZoneKind::Hand),
        v2::ZoneKind::Graveyard => Some(EngineZoneKind::Graveyard),
        v2::ZoneKind::Library => Some(EngineZoneKind::Library),
        v2::ZoneKind::Exile => Some(EngineZoneKind::Exile),
        v2::ZoneKind::Stack => Some(EngineZoneKind::Stack),
        _ => None,
    }
}

/// Fallback lowering for Round 4 Lane 3 Wave 5 effects.
pub(crate) fn lower_wave5_r4_c_effect(
    eff: &v2::Effect,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match eff {
        // 1. Hangman: target player who doesn't control this creature guesses the noted word or an
        //    unguessed letter (uses `PlayerTargetFilter::ExcludeSourceController` so any activator
        //    can target any player other than the permanent's controller).
        v2::Effect::GuessNotedWordOrLetter {
            player,
            exclude_controller,
        } => {
            let guesser_sel = if *exclude_controller && *player == v2::PlayerRef::TargetPlayer {
                let target_slot = ctx.alloc_binding()?;
                acc.register_target(
                    BodyTarget::MultiTarget(Box::new(MultiTargetSpec::new(vec![
                        TargetSlotSpec::new(
                            SingleTargetKind::PlayerFiltered(
                                PlayerTargetFilter::ExcludeSourceController,
                            ),
                            TargetBound::Fixed(1),
                            TargetBound::Fixed(1),
                            target_slot,
                        ),
                    ]))),
                    v2::TargetCount::Exact(1),
                )?;
                PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer)
            } else {
                atoms::lower_player_ref(*player, acc, ctx)?
            };
            let guess_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: guesser_sel.clone(),
                domain: PromptDomain::text("Guess the noted word or an unguessed letter"),
                category: ChoiceCategory::Generic,
                bind_to: guess_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            let result_slot = ctx.alloc_binding()?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::EvaluateNotedWordGuess {
                    guess_binding: guess_slot,
                    guesser: Box::new(guesser_sel),
                    result_binding: result_slot,
                }),
            ))));
            ctx.bindings.last_guess_correct_binding = Some(result_slot);
            ctx.last_guess_binding = Some(result_slot);
            Ok(())
        }

        // 2. Map to Lorthos's Temple: sync the checked-off objective count from distinct completed
        //    objectives recorded on source.
        v2::Effect::CheckOffCompletedObjective => {
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::CheckOffCompletedObjective),
            ))));
            Ok(())
        }

        // 3. Oddric, Lunar Marquis: creatures you control gain an activated ability until end of
        //    turn if a creature you control has that activated ability.
        v2::Effect::SameIsTrueForAbility { ability } => {
            let v2::Ability::Activated {
                cost: ab_cost,
                body: ab_body,
                restrictions: _,
            } = ability.as_ref()
            else {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            };
            let mut mana_cost = ManaCost::free();
            let mut source_cost = SourceCost::None;
            for c in ab_cost {
                match c {
                    v2::Cost::Mana(mc) => {
                        mana_cost = atoms::lower_mana_cost(mc)?.0;
                    }
                    v2::Cost::TapSelf => {
                        source_cost = match source_cost {
                            SourceCost::None => SourceCost::Tap,
                            SourceCost::Sacrifice => SourceCost::TapSacrifice,
                            other => other,
                        };
                    }
                    v2::Cost::SacrificeSelf => {
                        source_cost = match source_cost {
                            SourceCost::None => SourceCost::Sacrifice,
                            SourceCost::Tap => SourceCost::TapSacrifice,
                            other => other,
                        };
                    }
                    _ => return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")),
                }
            }
            let mut sub_ctx = LowerCtx::new(ctx.vocab, ctx.face_name, ctx.face_name);
            sub_ctx.allow_tabletop_honor_system = ctx.allow_tabletop_honor_system;
            let mut sub_acc = BodyAcc::default();
            effect::lower_effects_into(ab_body, &mut sub_acc, &mut sub_ctx)?;
            let exec_body = sub_acc.into_body()?;
            let eng_ability = ActivatedAbility {
                id: ActivatedAbilityId(0),
                mana_cost,
                source_cost,
                body: exec_body,
            };
            let creature_filter = filter::lower_object_filter(
                &v2::ObjectFilter {
                    any_types: spellwake_oracle_compiler::ast::CardTypeMask::CREATURE,
                    controller: Some(spellwake_oracle_compiler::ast::ControllerRelation::You),
                    ..Default::default()
                },
                ctx,
            )?;
            let creatures_you_control = ObjectQuery::zone(QueryZone::Battlefield, creature_filter);

            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::AnyObjectHasActivatedAbility {
                    query: Box::new(creatures_you_control.clone()),
                    ability: Box::new(eng_ability.clone()),
                }),
                destination: 0,
            });
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    creatures_you_control,
                    ResolvedPartsSpec(vec![ResolvedPartSpec::GrantActivated(Box::new(
                        eng_ability,
                    ))]),
                    ResolvedDuration::UntilEndOfTurn,
                ),
            )));
            let after = acc.instructions.len();
            if let Instruction::BranchCondition { destination, .. } =
                &mut acc.instructions[branch_idx]
            {
                *destination = after;
            }
            Ok(())
        }

        // 4. Jester's Sombrero: permanently remove selected cards from the match (exiling them and
        //    recording their `CardId` in `removed_from_match` so `QueryZone::OutsideTheGame`
        //    excludes them for the remainder of the match).
        v2::Effect::RemoveFromMatch { subject } => {
            let query = match subject {
                v2::SubjectRef::Anaphora(_) => {
                    if let Some(slot) = ctx.last_moved_binding {
                        ObjectQuery::Bound(slot)
                    } else if ctx.has_object_target {
                        ObjectQuery::Targets
                    } else {
                        return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
                    }
                }
                v2::SubjectRef::SelfObject => ObjectQuery::Source,
                v2::SubjectRef::TargetObject { .. } => {
                    let (target, count) = atoms::lower_subject_to_target(subject, ctx)?;
                    acc.register_target(target, count)?;
                    ctx.has_object_target = true;
                    ObjectQuery::Targets
                }
                _ => return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")),
            };
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                query,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::RemoveFromMatch),
            ))));
            Ok(())
        }

        // 5. Stet, Draconic Proofreader: delete the first letter of target permanent or player's
        //    name until end of turn.
        v2::Effect::DeleteFirstLetterOfName { target, duration } => {
            if atoms::lower_duration(duration)? != ResolvedDuration::UntilEndOfTurn {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            let (body_target, count) = match target {
                v2::SubjectRef::Compound(parts)
                    if parts.iter().any(|p| matches!(p, v2::SubjectRef::Player(_)))
                        && parts
                            .iter()
                            .any(|p| matches!(p, v2::SubjectRef::TargetObject { .. })) =>
                {
                    (
                        BodyTarget::AnyTarget(AnyTargetKind::PermanentOrPlayer),
                        v2::TargetCount::Exact(1),
                    )
                }
                _ => atoms::lower_subject_to_target(target, ctx)?,
            };
            acc.register_target(body_target, count)?;
            ctx.has_object_target = true;
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::TargetIsPlayer),
                destination: 0,
            });
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::TargetController),
                EnginePlayerMutation::DeleteFirstLetterOfName,
            ))));
            let jump_idx = acc.instructions.len();
            acc.push(Instruction::Jump { destination: 0 });
            let obj_start = acc.instructions.len();
            if let Instruction::BranchCondition { destination, .. } =
                &mut acc.instructions[branch_idx]
            {
                *destination = obj_start;
            }
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Targets,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::DeleteFirstLetterOfName),
            ))));
            let after = acc.instructions.len();
            if let Instruction::Jump { destination } = &mut acc.instructions[jump_idx] {
                *destination = after;
            }
            Ok(())
        }

        // 6. Discord, Lord of Disharmony: conjure a copy of the randomly chosen named spell into
        //    exile and grant permission to cast it with mana of any type for `duration`.
        v2::Effect::CastCopyOfNamedSpell {
            player,
            duration,
            any_type_mana,
        } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let dur = atoms::lower_duration(duration)?;
            let Some(name_slot) = ctx.bindings.last_random_card_name_binding else {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            };
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::GrantCastCopyOfNamedCard {
                    card_name_binding: name_slot,
                    duration: dur,
                    any_type_mana: *any_type_mana,
                },
            ))));
            Ok(())
        }

        // 7. Masterful Ninja: permanent is on the battlefield and in your hand until end of turn.
        v2::Effect::SimultaneousZones {
            subject,
            zones,
            duration,
        } => {
            let eng_dur = atoms::lower_duration(duration)?;
            if eng_dur != ResolvedDuration::UntilEndOfTurn {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            let query = match subject.as_ref() {
                v2::SubjectRef::SelfObject => ObjectQuery::Source,
                v2::SubjectRef::Anaphora(_) => {
                    if let Some(slot) = ctx.last_moved_binding {
                        ObjectQuery::Bound(slot)
                    } else {
                        ObjectQuery::Source
                    }
                }
                _ => return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")),
            };
            let extra_zones: Vec<EngineZoneKind> = zones
                .iter()
                .filter_map(|zr| lower_zone_kind(zr.zone))
                .filter(|z| *z != EngineZoneKind::Battlefield)
                .collect();
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                query,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::EnterSimultaneousZones {
                    extra_zones,
                    duration: eng_dur,
                }),
            ))));
            Ok(())
        }

        // 8a. Problematic Volcano: starting with `starting_player`, each player assigns their
        //     creatures to the left or right of the volcano.
        v2::Effect::AssignCreaturesToBattlefieldSide { starting_player } => {
            let start_ps = atoms::lower_player_ref(*starting_player, acc, ctx)?;
            let rest_ps = if *starting_player == v2::PlayerRef::You {
                PlayerSelector::Group(AffectedPlayers::EachOpponent)
            } else {
                PlayerSelector::Group(AffectedPlayers::EachPlayer)
            };
            for selector in [start_ps, rest_ps] {
                let player_slot = ctx.alloc_binding()?;
                let creature_slot = ctx.alloc_binding()?;
                let side_slot = ctx.alloc_binding()?;
                let creature_filter = filter::lower_object_filter(
                    &v2::ObjectFilter {
                        any_types: spellwake_oracle_compiler::ast::CardTypeMask::CREATURE,
                        controller: Some(
                            spellwake_oracle_compiler::ast::ControllerRelation::ThatPlayer,
                        ),
                        ..Default::default()
                    },
                    ctx,
                )?;
                let assign_body = ExecutableBody::new(
                    BodyTarget::None,
                    vec![
                        Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                            chooser: PlayerSelector::Bound(player_slot),
                            domain: PromptDomain::Options {
                                labels: vec!["Left".to_owned(), "Right".to_owned()],
                                min: 1,
                                max: 1,
                                allow_repeat: false,
                                secret: false,
                                exclude_used_on_source: false,
                                dynamic_count: None,
                            },
                            category: ChoiceCategory::Generic,
                            bind_to: side_slot,
                            bind_unchosen: None,
                            tag_partition: None,
                            auto_resolve_trivial: false,
                            option_branches: Vec::new(),
                        })),
                        Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                            ObjectQuery::Bound(creature_slot),
                            EngineObjectMutation::StateMarker(
                                ObjectStateMarkerOp::AssignBattlefieldSide {
                                    side_binding: side_slot,
                                },
                            ),
                        ))),
                    ],
                );
                let per_player_body = ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::ForEach {
                        query: Box::new(ObjectQuery::zone(QueryZone::Battlefield, creature_filter)),
                        bind_item: creature_slot,
                        body: Box::new(assign_body),
                    }],
                );
                acc.push(Instruction::ForEachPlayerQuery {
                    selector: Box::new(selector),
                    bind_player: player_slot,
                    body: Box::new(per_player_body),
                });
            }
            Ok(())
        }

        // 8b. Problematic Volcano: creatures enter to the left or right of the volcano (real
        //     delayed ETB trigger active while Problematic Volcano remains on the battlefield).
        v2::Effect::CreaturesEnterOnBattlefieldSide => {
            let side_slot = ctx.alloc_binding()?;
            let entry_body = ExecutableBody::new(
                BodyTarget::None,
                vec![
                    Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: PlayerSelector::Resolving(
                            ResolvingPlayer::TriggerSubjectController,
                        ),
                        domain: PromptDomain::Options {
                            labels: vec!["Left".to_owned(), "Right".to_owned()],
                            min: 1,
                            max: 1,
                            allow_repeat: false,
                            secret: false,
                            exclude_used_on_source: false,
                            dynamic_count: None,
                        },
                        category: ChoiceCategory::Generic,
                        bind_to: side_slot,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    })),
                    Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::TriggerSubject,
                        EngineObjectMutation::StateMarker(
                            ObjectStateMarkerOp::AssignBattlefieldSide {
                                side_binding: side_slot,
                            },
                        ),
                    ))),
                ],
            );
            acc.push(Instruction::ScheduleDelayedEventTrigger {
                trigger: Box::new(TriggerSpec::new(TriggerEvent::Enters {
                    subject: EngineObjectFilter::creature(),
                    from_zone: TriggerFromZone::Any,
                    cast_origin: None,
                    attached_to_creature: false,
                })),
                extra_triggers: Vec::new(),
                grouping: spellwake_engine::program::TriggerGrouping::EachOccurrence,
                body: Box::new(entry_body),
                expires: ResolvedDuration::WhileAbilitySourceOnBattlefield,
                once: false,
                bind_target: false,
                bind_player_target: false,
                bind_objects: None,
                bind_env_objects: Vec::new(),
            });
            Ok(())
        }

        // 9. Teacher's Pet: combine searched augment card with target host you control.
        v2::Effect::CombineWithHost {
            source,
            source_zone: _,
            host,
        } => {
            let (host_target, count) = atoms::lower_subject_to_target(host, ctx)?;
            acc.register_target(host_target, count)?;
            ctx.has_object_target = true;
            let augment_query = match source.as_ref() {
                v2::SubjectRef::Anaphora(_) => {
                    if let Some(slot) = ctx.last_moved_binding {
                        ObjectQuery::Bound(slot)
                    } else {
                        return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
                    }
                }
                v2::SubjectRef::SelfObject => ObjectQuery::Source,
                _ => return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")),
            };
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Targets,
                EngineObjectMutation::StateMarker(ObjectStateMarkerOp::CombineWithHostQuery {
                    augment_query: Box::new(augment_query),
                }),
            ))));
            Ok(())
        }

        // 10. Truss, Chief Engineer: add or subtract X from a number or number word on target spell
        //     or permanent until end of turn (minimum `min_value`). Strictly isolated THS prompt.
        v2::Effect::ModifyNumberOrWordOnObject {
            target,
            delta,
            min_value,
            duration,
        } => {
            ctx.require_tabletop_honor_system()?;
            if atoms::lower_duration(duration)? != ResolvedDuration::UntilEndOfTurn {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            let (body_target, count) = atoms::lower_subject_to_target(target, ctx)?;
            acc.register_target(body_target, count)?;
            ctx.has_object_target = true;
            let delta_expr = value::lower_value_expr(delta, ctx)?;
            let controller = PlayerSelector::Resolving(ResolvingPlayer::Controller);
            let sub_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: controller.clone(),
                domain: PromptDomain::Options {
                    labels: vec!["Add X".to_owned(), "Subtract X".to_owned()],
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                    secret: false,
                    exclude_used_on_source: false,
                    dynamic_count: None,
                },
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: sub_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            let label_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: controller,
                domain: PromptDomain::text(format!(
                    "Choose a number or number word on the target spell or permanent (minimum {min_value})"
                )),
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: label_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Targets,
                EngineObjectMutation::StateMarker(
                    ObjectStateMarkerOp::RecordTextNumberAdjustment {
                        delta: Box::new(delta_expr),
                        subtract_binding: sub_slot,
                        label_binding: label_slot,
                        min_value: *min_value,
                    },
                ),
            ))));
            Ok(())
        }

        // 11a. Split Screen: shuffle your library and deal it into `count` libraries.
        v2::Effect::DealLibraryIntoLibraries { player, count } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::SplitLibrary { count: *count },
            ))));
            Ok(())
        }

        // 11b. Split Screen: shuffle your libraries together.
        v2::Effect::ShuffleLibrariesTogether { player } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::MergeLibraries,
            ))));
            Ok(())
        }

        // 12. Zyym, Mesmeric Lord: target opponent chooses an order for the cards in their hand,
        //     then reveals them one by one until `stopper` says stop; opponent discards the most
        //     recently revealed card.
        v2::Effect::OrderAndRevealHandUntilStopThenDiscardLast { player, stopper } => {
            let opp_ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let stopper_ps = atoms::lower_player_ref(*stopper, acc, ctx)?;
            let iter_slot = ctx.alloc_binding()?;
            let remaining_slot = ctx.alloc_binding()?;
            let revealed_slot = ctx.alloc_binding()?;
            let stop_slot = ctx.alloc_binding()?;

            let hand_query = ObjectQuery::zone(
                QueryZone::Hand(Box::new(opp_ps.clone())),
                EngineObjectFilter::default(),
            );
            let empty_guard_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::NonEmpty(Box::new(hand_query.clone()))),
                destination: 0,
            });
            acc.push(Instruction::BindEnv {
                binding: stop_slot,
                value: Box::new(ExecValue::Bool(false)),
            });
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: opp_ps.clone(),
                domain: PromptDomain::Objects {
                    query: hand_query.clone(),
                    min: Box::new(EngineValueExpr::literal(1)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    max_total_power: None,
                    min_total_power: None,
                    hidden: false,
                    append_bindings: false,
                },
                category: ChoiceCategory::Generic,
                bind_to: revealed_slot,
                bind_unchosen: Some(remaining_slot),
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            let step_body = ExecutableBody::new(
                BodyTarget::None,
                vec![
                    Instruction::BranchCondition {
                        condition: Box::new(EngineConditionExpr::And(vec![
                            EngineConditionExpr::Not(Box::new(EngineConditionExpr::BoundBool(
                                stop_slot,
                            ))),
                            EngineConditionExpr::NonEmpty(Box::new(ObjectQuery::Bound(
                                remaining_slot,
                            ))),
                        ])),
                        destination: 4,
                    },
                    Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: stopper_ps,
                        domain: PromptDomain::yes_no(
                            "Stop revealing cards and have opponent discard the revealed card?",
                        ),
                        category: ChoiceCategory::Generic,
                        bind_to: stop_slot,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    })),
                    Instruction::BranchCondition {
                        condition: Box::new(EngineConditionExpr::Not(Box::new(
                            EngineConditionExpr::BoundBool(stop_slot),
                        ))),
                        destination: 4,
                    },
                    Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: opp_ps,
                        domain: PromptDomain::Objects {
                            query: ObjectQuery::Bound(remaining_slot),
                            min: Box::new(EngineValueExpr::literal(1)),
                            max: Box::new(EngineValueExpr::literal(1)),
                            constraint: None,
                            max_total_power: None,
                            min_total_power: None,
                            hidden: false,
                            append_bindings: false,
                        },
                        category: ChoiceCategory::Generic,
                        bind_to: revealed_slot,
                        bind_unchosen: Some(remaining_slot),
                        tag_partition: None,
                        auto_resolve_trivial: true,
                        option_branches: Vec::new(),
                    })),
                ],
            );
            acc.push(Instruction::ForEach {
                query: Box::new(hand_query),
                bind_item: iter_slot,
                body: Box::new(step_body),
            });
            acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec {
                source: ObjectQuery::Bound(revealed_slot),
                selection: ZoneSelection::All,
                destination: EngineZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Discard,
                },
                bind_moved: None,
                bind_snapshots: None,
                bind_unchosen: None,
                bind_succeeded: None,
                tag_moved: None,
                shuffle_library: None,
                attacking_defender: None,
                blocking_attacker: None,
                append_bindings: false,
                conditional_entering_counters: Vec::new(),
                enter_with_noted_counters: false,
                post_exile_grant: None,
                actor: None,
                require_exact_min: false,
            })));
            let after = acc.instructions.len();
            if let Instruction::BranchCondition { destination, .. } =
                &mut acc.instructions[empty_guard_idx]
            {
                *destination = after;
            }
            Ok(())
        }

        // 13. Scooch: add or subtract `delta` from target creature's power, target player's life
        //     total, or target die roll's result (real cast-time targeting for creature/player).
        v2::Effect::AdjustValueChoice { delta, targets } => {
            let controller = PlayerSelector::Resolving(ResolvingPlayer::Controller);
            let d = i64::from(*delta);
            let d_i8 = i8::try_from(*delta)
                .map_err(|_| LoweringError::Unsupported("v2:effect:wave5-unsupported"))?;
            let has_creature = targets.contains(&v2::AdjustableTarget::TargetCreaturePower);
            let has_player = targets.contains(&v2::AdjustableTarget::TargetPlayerLifeTotal);
            let has_die = targets.contains(&v2::AdjustableTarget::TargetDieRollResult);
            if !has_creature && !has_player && !has_die {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            if has_creature && has_player {
                acc.register_target(
                    BodyTarget::AnyTarget(AnyTargetKind::CreatureOrPlayer),
                    v2::TargetCount::Exact(1),
                )?;
                ctx.has_object_target = true;
            } else if has_creature {
                acc.register_target(BodyTarget::SINGLE_CREATURE, v2::TargetCount::Exact(1))?;
                ctx.has_object_target = true;
            } else if has_player {
                acc.register_target(
                    BodyTarget::Player {
                        opponents_only: false,
                    },
                    v2::TargetCount::Exact(1),
                )?;
            }

            let build_die_options =
                |labels: &mut Vec<String>, branches: &mut Vec<ExecutableBody>| {
                    if has_die {
                        for (label, signed) in [
                            (format!("Add {d} to die roll's result"), d_i8),
                            (format!("Subtract {d} from die roll's result"), -d_i8),
                        ] {
                            labels.push(label);
                            branches.push(ExecutableBody::new(
                                BodyTarget::None,
                                vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                                    controller.clone(),
                                    EnginePlayerMutation::AdjustLastDieRoll { delta: signed },
                                )))],
                            ));
                        }
                    }
                };

            let player_mode_slot = ctx.alloc_binding()?;
            let creature_mode_slot = ctx.alloc_binding()?;
            let target_player_sel = if has_creature {
                PlayerSelector::Resolving(ResolvingPlayer::TargetController)
            } else {
                PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer)
            };

            let mut player_labels = Vec::new();
            let mut player_branches = Vec::new();
            if has_player {
                player_labels.push(format!("Add {d} to target player's life total"));
                player_branches.push(ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                        target_player_sel.clone(),
                        EngineValueExpr::literal(d),
                    )))],
                ));
                player_labels.push(format!("Subtract {d} from target player's life total"));
                player_branches.push(ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::lose(
                        target_player_sel,
                        EngineValueExpr::literal(d),
                    )))],
                ));
            }
            build_die_options(&mut player_labels, &mut player_branches);

            let mut creature_labels = Vec::new();
            let mut creature_branches = Vec::new();
            if has_creature {
                for (label, signed) in [
                    (format!("Add {d} to target creature's power"), d),
                    (format!("Subtract {d} from target creature's power"), -d),
                ] {
                    creature_labels.push(label);
                    creature_branches.push(ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::ApplyContinuous(Box::new(
                            ApplyContinuousSpec::resolved_parts(
                                ObjectQuery::Targets,
                                ResolvedPartsSpec(vec![ResolvedPartSpec::ModifyPT(
                                    PowerToughness {
                                        power: RulesInteger::from(signed),
                                        toughness: RulesInteger::from(0),
                                    },
                                )]),
                                ResolvedDuration::UntilEndOfTurn,
                            ),
                        ))],
                    ));
                }
            }
            build_die_options(&mut creature_labels, &mut creature_branches);

            if has_creature && has_player {
                let branch_idx = acc.instructions.len();
                acc.push(Instruction::BranchCondition {
                    condition: Box::new(EngineConditionExpr::TargetIsPlayer),
                    destination: 0,
                });
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: controller.clone(),
                    domain: PromptDomain::Options {
                        labels: player_labels,
                        min: 1,
                        max: 1,
                        allow_repeat: false,
                        secret: false,
                        exclude_used_on_source: false,
                        dynamic_count: None,
                    },
                    category: ChoiceCategory::Modal,
                    bind_to: player_mode_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: player_branches,
                })));
                let jump_idx = acc.instructions.len();
                acc.push(Instruction::Jump { destination: 0 });
                let creature_start = acc.instructions.len();
                if let Instruction::BranchCondition { destination, .. } =
                    &mut acc.instructions[branch_idx]
                {
                    *destination = creature_start;
                }
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: controller,
                    domain: PromptDomain::Options {
                        labels: creature_labels,
                        min: 1,
                        max: 1,
                        allow_repeat: false,
                        secret: false,
                        exclude_used_on_source: false,
                        dynamic_count: None,
                    },
                    category: ChoiceCategory::Modal,
                    bind_to: creature_mode_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: creature_branches,
                })));
                let after = acc.instructions.len();
                if let Instruction::Jump { destination } = &mut acc.instructions[jump_idx] {
                    *destination = after;
                }
            } else if has_creature {
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: controller,
                    domain: PromptDomain::Options {
                        labels: creature_labels,
                        min: 1,
                        max: 1,
                        allow_repeat: false,
                        secret: false,
                        exclude_used_on_source: false,
                        dynamic_count: None,
                    },
                    category: ChoiceCategory::Modal,
                    bind_to: creature_mode_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: creature_branches,
                })));
            } else {
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: controller,
                    domain: PromptDomain::Options {
                        labels: player_labels,
                        min: 1,
                        max: 1,
                        allow_repeat: false,
                        secret: false,
                        exclude_used_on_source: false,
                        dynamic_count: None,
                    },
                    category: ChoiceCategory::Modal,
                    bind_to: player_mode_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: player_branches,
                })));
            }
            Ok(())
        }

        _ => Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")),
    }
}
