//! Strictly-typed `v2::ir` zone-operation lowering.
//!
//! Lowers all 16 `v2::ZoneOpKind` variants into native `spellwake_engine`
//! toolbox instructions (`Instruction::ZoneOp`, `Instruction::DrawCards`,
//! `Instruction::SearchLibrary`, `Instruction::StackOp`,
//! `Instruction::PromptChoice`, `Instruction::ForEachPlayerQuery`).

use std::collections::BTreeSet;
use std::num::NonZeroU8;

use spellwake_contracts::names::EnglishCardName;
use spellwake_engine::{
    land::LandType,
    mana::{HybridAlternative, ManaCost},
    program::{
        AuraSearchHost, BodyTarget, CardType, ControllerFilter, DelayedReturnTiming,
        ExecutableBody, Instruction, LibrarySearch, MoveSubjectRef,
        ObjectFilter as EngineObjectFilter, PlayerStatExpr, ResolvingPlayer,
        SearchBattlefieldPostEntry, SearchCardMatcher, SearchCount, SearchDestination,
        SearchExileLink, SearchPairConstraint, SearchSource, SingleTargetKind, SpellFilter,
        TargetSlotRelation, TargetSlotSpec, TargetZone, ValueExpr as EngineValueExpr,
    },
    toolbox::{
        BindingId, ChoiceCategory, ConditionExpr as EngineConditionExpr, CounterDestination,
        CounterOp, DrawCardsSpec, ExecValue, GraveyardSemantics, LibraryOrderPos, MutateObjectSpec,
        ObjectMutation, ObjectQuery, PlayerSelector, PromptChoiceSpec, PromptDomain, QuerySlice,
        QueryZone, SelectionConstraint, StackOpKind, StackOpSpec, StackTargetSelector, TagKey,
        ZoneController, ZoneDest as EngineZoneDest, ZoneOpSpec, ZoneSelection,
    },
};
use spellwake_oracle_compiler::{ast, v2::ir as v2};

use crate::v2_lowering::{
    atoms,
    ctx::{BodyAcc, LowerCtx},
    effect,
    error::{LowerResult, LoweringError},
    filter, value,
};

/// Lower `Effect::ZoneOp` into native toolbox instructions on `acc`.
// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
pub(crate) fn lower_zone_op(
    actor: v2::PlayerRef,
    op: &v2::ZoneOpKind,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if modifiers.combined_into_one || modifiers.as_shields {
        if modifiers.as_shields && matches!(op, v2::ZoneOpKind::Exile { .. }) {
            let mut clean_mods = modifiers.clone();
            clean_mods.as_shields = false;
            clean_mods.face_down = true;
            let start_len = acc.instructions.len();
            lower_zone_op(
                actor,
                op,
                subject,
                from,
                to,
                &clean_mods,
                except,
                count,
                acc,
                ctx,
            )?;
            for ins in &mut acc.instructions[start_len..] {
                if let Instruction::ZoneOp(spec) = ins
                    && let EngineZoneDest::Exile {
                        face_down,
                        link_to_source,
                        ..
                    } = &mut spec.destination
                {
                    *face_down = true;
                    *link_to_source = true;
                }
            }
            return Ok(());
        }
        if modifiers.combined_into_one
            && matches!(op, v2::ZoneOpKind::Move)
            && matches!(
                to,
                Some(v2::ZoneDest {
                    zone: v2::ZoneKind::Battlefield,
                    ..
                })
            )
        {
            let mut clean_mods = modifiers.clone();
            clean_mods.combined_into_one = false;
            lower_zone_op(
                actor,
                op,
                subject,
                from,
                to,
                &clean_mods,
                except,
                count,
                acc,
                ctx,
            )?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::LastMoved,
                ObjectMutation::StateMarker(
                    spellwake_engine::toolbox::ObjectStateMarkerOp::CombineIntoOne,
                ),
            ))));
            return Ok(());
        }
        return Err(LoweringError::Unsupported("v2:entry-modifiers-exotic"));
    }
    if matches!(
        actor,
        v2::PlayerRef::ItsOwner | v2::PlayerRef::ItsController
    ) && !ctx.is_spell_body
        && !acc.target_set
        && (ctx.last_moved_binding.is_none()
            || (matches!(op, v2::ZoneOpKind::Draw)
                && matches!(subject, v2::SubjectRef::Player(p) if *p == actor)))
        && ctx.in_loop_object.is_none()
        && !(ctx.in_trigger && ctx.trigger_has_object_subject)
    {
        ctx.self_antecedent = true;
        if actor == v2::PlayerRef::ItsOwner {
            ctx.last_player_target = Some(ResolvingPlayer::SourceOwner);
        }
    }
    if matches!(actor, v2::PlayerRef::EnchantedPlayer) {
        ctx.attached_host_antecedent = true;
    }
    if matches!(actor, v2::PlayerRef::DefendingPlayer)
        || from
            .iter()
            .any(|z| matches!(z.owner, v2::ZoneOwner::DefendingPlayer))
        || to.is_some_and(|d| matches!(d.owner, v2::ZoneOwner::DefendingPlayer))
        || matches!(
            subject,
            v2::SubjectRef::TopCardOf(z) | v2::SubjectRef::BottomCardOf(z)
                if matches!(z.owner, v2::ZoneOwner::DefendingPlayer)
        )
        || matches!(
            subject,
            v2::SubjectRef::HandOf(v2::PlayerRef::DefendingPlayer)
                | v2::SubjectRef::Player(v2::PlayerRef::DefendingPlayer)
        )
    {
        ctx.last_player_target = Some(ResolvingPlayer::DefendingPlayer);
        ctx.bindings.that_player_selector =
            Some(PlayerSelector::Resolving(ResolvingPlayer::DefendingPlayer));
    } else if !ctx.in_loop_player
        && !matches!(acc.target, BodyTarget::MultiTarget(_))
        && (acc.target_set || matches!(subject, v2::SubjectRef::TargetObject { .. }))
    {
        match actor {
            v2::PlayerRef::ItsOwner => {
                ctx.bindings.that_player_selector =
                    Some(PlayerSelector::Resolving(ResolvingPlayer::TargetOwner));
            }
            v2::PlayerRef::ItsController => {
                ctx.bindings.that_player_selector =
                    Some(PlayerSelector::Resolving(ResolvingPlayer::TargetController));
            }
            v2::PlayerRef::ThatSpellController => {
                ctx.bindings.that_player_selector = Some(PlayerSelector::Resolving(
                    ResolvingPlayer::TargetSpellController,
                ));
            }
            _ => {}
        }
    }
    if actor == v2::PlayerRef::AnyOpponent {
        effect::emit_choose_any_opponent(acc, ctx)?;
        let rewritten_subj =
            if matches!(subject, v2::SubjectRef::Player(v2::PlayerRef::AnyOpponent)) {
                v2::SubjectRef::Player(v2::PlayerRef::ChosenPlayer)
            } else {
                subject.clone()
            };
        return lower_zone_op(
            v2::PlayerRef::ChosenPlayer,
            op,
            &rewritten_subj,
            from,
            to,
            modifiers,
            except,
            count,
            acc,
            ctx,
        );
    }
    let mut rewritten_subject_storage = None;
    let mut rewritten_from_storage = None;
    let mut rewritten_to_storage = None;
    let defer_multi_target_shuffle = matches!(
        actor,
        v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
    ) && matches!(op, v2::ZoneOpKind::Shuffle)
        && except.is_none()
        && count.is_none()
        && matches!(subject, v2::SubjectRef::TargetObject { .. });
    match actor {
        v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
            if !defer_multi_target_shuffle =>
        {
            let opponent_only = actor == v2::PlayerRef::TargetOpponent;
            let bt = if opponent_only {
                BodyTarget::SINGLE_OPPONENT
            } else {
                BodyTarget::SINGLE_PLAYER
            };
            acc.register_target(bt, v2::TargetCount::Exact(1))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            let mut sub_clone = subject.clone();
            if rewrite_subject_that_player_to_target(&mut sub_clone, opponent_only) {
                rewritten_subject_storage = Some(sub_clone);
            }
            let mut from_clone = from.to_vec();
            let mut from_changed = false;
            for z in &mut from_clone {
                from_changed |=
                    rewrite_zone_owner_that_player_to_target(&mut z.owner, opponent_only);
            }
            if from_changed {
                rewritten_from_storage = Some(from_clone);
            }
            if let Some(dest) = to {
                let mut dest_clone = dest.clone();
                let mut dest_changed =
                    rewrite_zone_owner_that_player_to_target(&mut dest_clone.owner, opponent_only);
                if let Some(uc) = &mut dest_clone.under_control {
                    dest_changed |= rewrite_zone_owner_that_player_to_target(uc, opponent_only);
                }
                if dest_changed {
                    rewritten_to_storage = Some(dest_clone);
                }
            }
        }
        v2::PlayerRef::EnchantedPlayer => {
            ctx.attached_host_antecedent = true;
            ctx.last_antecedent_is_source = false;
            if let Ok(rp) = atoms::lower_resolving_player(actor, acc, ctx) {
                ctx.last_player_target = Some(rp);
            }
        }
        v2::PlayerRef::ItsController
        | v2::PlayerRef::ItsOwner
        | v2::PlayerRef::ThatObjectController
        | v2::PlayerRef::ThatSpellController => {
            if let v2::SubjectRef::TargetObject {
                filter,
                count: target_count,
                another,
            } = subject
            {
                let effective_count = if *target_count == v2::TargetCount::Exact(1)
                    && count.is_some_and(|cs| cs.any_number)
                {
                    v2::TargetCount::AnyNumber
                } else {
                    *target_count
                };
                if atoms::has_target_filter_extras(filter, effective_count, ctx) {
                    let slot_id = atoms::register_target_object_slot(
                        filter,
                        effective_count,
                        *another,
                        acc,
                        ctx,
                    )?;
                    ctx.last_moved_binding = Some(slot_id);
                    rewritten_subject_storage = Some(v2::SubjectRef::Anaphora(v2::AnaphoraRef::It));
                } else {
                    let (target, _) = atoms::lower_subject_to_target(subject, ctx)?;
                    acc.register_target(target, effective_count)?;
                    ctx.has_object_target = true;
                }
            } else if !acc.target_set
                && !ctx.in_trigger
                && !ctx.is_spell_body
                && ctx.last_moved_binding.is_none()
                && matches!(subject, v2::SubjectRef::Anaphora(v2::AnaphoraRef::It))
            {
                // Self-referential activated ability such as "This creature's owner shuffles it into their library."
                ctx.self_antecedent = true;
            }
            if let Ok(rp) = atoms::lower_resolving_player(actor, acc, ctx) {
                if rp == ResolvingPlayer::AttachedHostController {
                    ctx.attached_host_antecedent = true;
                    ctx.last_antecedent_is_source = false;
                }
                ctx.last_player_target = Some(rp);
            }
        }
        v2::PlayerRef::ThatPlayer
            if !acc.target_set
                && !ctx.in_loop_player
                && !ctx.in_trigger
                && ctx.last_player_target.is_none()
                && matches!(subject, v2::SubjectRef::TargetObject { .. }) =>
        {
            if let v2::SubjectRef::TargetObject {
                filter,
                count,
                another,
            } = subject
                && atoms::has_target_filter_extras(filter, *count, ctx)
            {
                let slot_id =
                    atoms::register_target_object_slot(filter, *count, *another, acc, ctx)?;
                ctx.last_moved_binding = Some(slot_id);
                rewritten_subject_storage = Some(v2::SubjectRef::Anaphora(v2::AnaphoraRef::It));
            } else {
                let (target, t_count) = atoms::lower_subject_to_target(subject, ctx)?;
                acc.register_target(target, t_count)?;
                ctx.has_object_target = true;
            }
            if let Ok(rp) = atoms::lower_resolving_player(actor, acc, ctx) {
                ctx.last_player_target = Some(rp);
            }
        }
        _ => {}
    }

    if rewritten_subject_storage.is_none()
        && let v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. } =
            subject
        && parts.iter().any(|p| {
            matches!(
                p,
                v2::SubjectRef::TargetObject { filter, .. } if filter.zones.is_empty()
            )
        })
    {
        let shared_zones: Option<&[v2::ZoneRef]> = if !from.is_empty() {
            Some(from)
        } else if let Some(v2::SubjectRef::TargetObject { filter: last_f, .. }) = parts.last()
            && !last_f.zones.is_empty()
            && parts.iter().all(|p| {
                matches!(
                    p,
                    v2::SubjectRef::TargetObject { filter, .. }
                        if filter.zones.is_empty() || filter.zones == last_f.zones
                )
            })
        {
            Some(last_f.zones.as_slice())
        } else {
            None
        };
        if let Some(zones) = shared_zones {
            let mut patched_parts = parts.clone();
            for p in &mut patched_parts {
                if let v2::SubjectRef::TargetObject { filter, .. } = p
                    && filter.zones.is_empty()
                {
                    filter.zones = zones.to_vec();
                }
            }
            rewritten_subject_storage = Some(v2::SubjectRef::Compound(patched_parts));
        }
    } else if rewritten_subject_storage.is_none()
        && !from.is_empty()
        && let v2::SubjectRef::TargetObject {
            filter,
            count: t_count,
            another,
        } = subject
        && filter.zones.is_empty()
    {
        let mut patched = filter.clone();
        patched.zones = from.to_vec();
        rewritten_subject_storage = Some(v2::SubjectRef::TargetObject {
            filter: patched,
            count: *t_count,
            another: *another,
        });
    }
    let subject = rewritten_subject_storage.as_ref().unwrap_or(subject);
    let from = rewritten_from_storage.as_deref().unwrap_or(from);
    let to = rewritten_to_storage.as_ref().or(to);

    // CR 608.2f + CR 701.24: "Each player shuffles their hand, graveyard, [and permanents they
    // own] into their library" moves all players' cards simultaneously in one zone-change event
    // rather than sequentially per seat (so look-back triggers like CR 603.10a see every library
    // symmetrically regardless of APNAP seat order), then shuffles each player's library.
    if !ctx.in_loop_player
        && actor == v2::PlayerRef::EachPlayer
        && matches!(op, v2::ZoneOpKind::Shuffle)
        && count.is_none()
        && except.is_none()
        && let Some(flat_subject) = try_flatten_each_player_shuffle(subject, from, to, modifiers)
    {
        reject_modifiers(modifiers, "v2:shuffle-with-modifiers")?;
        let flat_from: Vec<v2::ZoneRef> = from
            .iter()
            .copied()
            .map(|mut z| {
                if z.owner == v2::ZoneOwner::ThatPlayer {
                    z.owner = v2::ZoneOwner::EachPlayer;
                }
                z
            })
            .collect();
        let group_sel = atoms::lower_player_ref(actor, acc, ctx)?;
        let built = build_source_and_selection(
            actor,
            &flat_subject,
            &flat_from,
            None,
            None,
            false,
            acc,
            ctx,
        )?;
        let destination = EngineZoneDest::Library {
            position: LibraryOrderPos::ShuffleInto,
        };
        return emit_zone_op_with_prior(built, destination, Some(group_sel), acc, ctx);
    }

    if !ctx.in_loop_player
        && is_multi_player_ref(actor)
        && should_loop_zone_op_per_player(actor, op, subject, from, to, count)
    {
        let group_sel = atoms::lower_player_ref(actor, acc, ctx)?;
        let rewritten_from: Vec<v2::ZoneRef> = from
            .iter()
            .copied()
            .map(|z| rewrite_loop_zone_owner(z, actor))
            .collect();
        let rewritten_subject = match subject {
            v2::SubjectRef::Player(p) if *p == actor => {
                v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
            }
            v2::SubjectRef::HandOf(p) if *p == actor => {
                v2::SubjectRef::HandOf(v2::PlayerRef::ThatPlayer)
            }
            other => other.clone(),
        };
        let prev_loop = ctx.in_loop_player;
        ctx.in_loop_player = true;
        let sub_res = (|| {
            let mut sub_acc = BodyAcc::new();
            lower_zone_op(
                v2::PlayerRef::ThatPlayer,
                op,
                &rewritten_subject,
                &rewritten_from,
                to,
                modifiers,
                except,
                count,
                &mut sub_acc,
                ctx,
            )?;
            sub_acc.into_body()
        })();
        ctx.in_loop_player = prev_loop;
        let mut sub_body = sub_res?;
        for ins in &mut sub_body.instructions {
            if let Instruction::ZoneOp(spec) = ins {
                spec.append_bindings = true;
            }
        }
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(group_sel),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(sub_body),
        });
        if matches!(op, v2::ZoneOpKind::Reveal) && matches!(subject, v2::SubjectRef::HandOf(_)) {
            use spellwake_engine::program::AffectedPlayers;
            ctx.bindings.last_revealed_player_group = match actor {
                v2::PlayerRef::EachOpponent => Some(AffectedPlayers::EachOpponent),
                v2::PlayerRef::EachPlayer => Some(AffectedPlayers::EachPlayer),
                v2::PlayerRef::EachOtherPlayer => Some(AffectedPlayers::EachOtherPlayer),
                _ => ctx.bindings.last_revealed_player_group,
            };
        }
        return Ok(());
    }
    if ctx.in_loop_object.is_none()
        && except.is_none()
        && matches!(
            op,
            v2::ZoneOpKind::Exile { .. }
                | v2::ZoneOpKind::Destroy { .. }
                | v2::ZoneOpKind::Move
                | v2::ZoneOpKind::Sacrifice
        )
    {
        if let v2::SubjectRef::Compound(parts) = subject
            && parts.len() == 2
            && let Some(attached_part) = rewrite_attached_subject_for_loop(&parts[1], false)
        {
            let host_override: Option<v2::SubjectRef> = match (count, &parts[0]) {
                (None, _) => Some(parts[0].clone()),
                (
                    Some(cs),
                    v2::SubjectRef::TargetObject {
                        filter,
                        count: v2::TargetCount::Exact(1),
                        another,
                    },
                ) => count_spec_to_target_count(cs).map(|merged_tc| v2::SubjectRef::TargetObject {
                    filter: filter.clone(),
                    count: merged_tc,
                    another: *another,
                }),
                _ => None,
            };
            if let Some(effective_host) = host_override {
                let host_query = match &effective_host {
                    v2::SubjectRef::TargetObject { .. } => {
                        let (bt, tc) = atoms::lower_subject_to_target(&effective_host, ctx)?;
                        acc.register_target(bt, tc)?;
                        ctx.has_object_target = true;
                        Some(ObjectQuery::Targets)
                    }
                    v2::SubjectRef::Each(_) | v2::SubjectRef::All(_) | v2::SubjectRef::Group(_) => {
                        Some(atoms::lower_subject_to_query(&effective_host, acc, ctx)?)
                    }
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::EnchantedCreature
                        | v2::AnaphoraRef::EquippedCreature
                        | v2::AnaphoraRef::EnchantedPermanent,
                    ) => Some(ObjectQuery::AttachedHost),
                    v2::SubjectRef::SelfObject => Some(ObjectQuery::Source),
                    _ => None,
                };
                if let Some(hq) = host_query {
                    let prev_obj = ctx.in_loop_object;
                    let prev_has_obj = ctx.has_object_target;
                    let prev_moved = ctx.last_moved_binding;
                    ctx.in_loop_object = Some(BindingId::LOOP_OBJECT);
                    ctx.has_object_target = false;
                    ctx.last_moved_binding = None;
                    let attached_res = (|| {
                        let mut sub_acc = BodyAcc::new();
                        lower_zone_op(
                            actor,
                            op,
                            &attached_part,
                            from,
                            to,
                            modifiers,
                            None,
                            None,
                            &mut sub_acc,
                            ctx,
                        )?;
                        sub_acc.into_body()
                    })();
                    ctx.in_loop_object = prev_obj;
                    ctx.has_object_target = prev_has_obj;
                    ctx.last_moved_binding = prev_moved;
                    let attached_body = attached_res?;
                    if *attached_body.target != BodyTarget::None {
                        return Err(LoweringError::Unsupported("v2:filter:pred:attached-to"));
                    }
                    acc.push(Instruction::ForEach {
                        query: Box::new(hq),
                        bind_item: BindingId::LOOP_OBJECT,
                        body: Box::new(attached_body),
                    });
                    return lower_zone_op(
                        actor,
                        op,
                        &effective_host,
                        from,
                        to,
                        modifiers,
                        None,
                        None,
                        acc,
                        ctx,
                    );
                }
            }
        }
        let multi_target =
            acc.target_bounds.is_some() || acc.x_target_count || acc.up_to_x_target_count;
        if count.is_none()
            && acc.target_set
            && atoms::target_is_object_like(&acc.target)
            && let Some(attached_subj) = rewrite_attached_subject_for_loop(subject, !multi_target)
        {
            let prev_obj = ctx.in_loop_object;
            let prev_has_obj = ctx.has_object_target;
            let prev_moved = ctx.last_moved_binding;
            ctx.in_loop_object = Some(BindingId::LOOP_OBJECT);
            ctx.has_object_target = false;
            ctx.last_moved_binding = None;
            let sub_res = (|| {
                let mut sub_acc = BodyAcc::new();
                lower_zone_op(
                    actor,
                    op,
                    &attached_subj,
                    from,
                    to,
                    modifiers,
                    None,
                    None,
                    &mut sub_acc,
                    ctx,
                )?;
                sub_acc.into_body()
            })();
            ctx.in_loop_object = prev_obj;
            ctx.has_object_target = prev_has_obj;
            ctx.last_moved_binding = prev_moved;
            let sub_body = sub_res?;
            if *sub_body.target != BodyTarget::None {
                return Err(LoweringError::Unsupported("v2:filter:pred:attached-to"));
            }
            acc.push(Instruction::ForEach {
                query: Box::new(ObjectQuery::Targets),
                bind_item: BindingId::LOOP_OBJECT,
                body: Box::new(sub_body),
            });
            return Ok(());
        }
    }
    if !ctx.in_loop_player
        && matches!(
            actor,
            v2::PlayerRef::EachPlayer
                | v2::PlayerRef::EachOpponent
                | v2::PlayerRef::EachOtherPlayer
                | v2::PlayerRef::EachOtherOpponent
        )
        && (from.iter().any(|z| z.owner == v2::ZoneOwner::ThatPlayer)
            || to.is_some_and(|d| d.owner == v2::ZoneOwner::ThatPlayer)
            || match subject {
                v2::SubjectRef::HandOf(v2::PlayerRef::ThatPlayer) => true,
                v2::SubjectRef::Group(f)
                | v2::SubjectRef::Each(f)
                | v2::SubjectRef::All(f)
                | v2::SubjectRef::Counted { filter: f, .. } => {
                    f.zones.iter().any(|z| z.owner == v2::ZoneOwner::ThatPlayer)
                        || f.controller
                            == Some(spellwake_oracle_compiler::ast::ControllerRelation::ThatPlayer)
                }
                _ => false,
            })
    {
        let selector = atoms::lower_player_ref(actor, acc, ctx)?;
        let prev_loop = ctx.in_loop_player;
        ctx.in_loop_player = true;
        let mut sub_acc = BodyAcc::new();
        let res = lower_zone_op(
            v2::PlayerRef::ThatPlayer,
            op,
            subject,
            from,
            to,
            modifiers,
            except,
            count,
            &mut sub_acc,
            ctx,
        );
        ctx.in_loop_player = prev_loop;
        res?;
        if sub_acc.target_set {
            return Err(LoweringError::Unsupported("v2:zone-op-loop-player-target"));
        }
        // Accumulate moved/exiled bindings across all loop iterations so subsequent clauses
        // ("puts all cards they exiled this way onto the battlefield") see every player's cards.
        for ins in &mut sub_acc.instructions {
            if let Instruction::ZoneOp(spec) = ins {
                spec.append_bindings = true;
            }
        }
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(selector),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(sub_acc.into_body()?),
        });
        if matches!(op, v2::ZoneOpKind::Reveal) && matches!(subject, v2::SubjectRef::HandOf(_)) {
            use spellwake_engine::program::AffectedPlayers;
            ctx.bindings.last_revealed_player_group = match actor {
                v2::PlayerRef::EachOpponent => Some(AffectedPlayers::EachOpponent),
                v2::PlayerRef::EachPlayer => Some(AffectedPlayers::EachPlayer),
                v2::PlayerRef::EachOtherPlayer => Some(AffectedPlayers::EachOtherPlayer),
                _ => ctx.bindings.last_revealed_player_group,
            };
        }
        return Ok(());
    }

    let prev_that_player = if !ctx.in_loop_player && actor == v2::PlayerRef::DefendingPlayer {
        let prev = ctx.bindings.that_player_selector.clone();
        ctx.bindings.that_player_selector =
            Some(PlayerSelector::Resolving(ResolvingPlayer::DefendingPlayer));
        Some(prev)
    } else {
        None
    };

    let op_result = (|| -> Result<(), LoweringError> {
        match op {
            v2::ZoneOpKind::Move => {
                lower_move(actor, subject, from, to, modifiers, except, count, acc, ctx)
            }
            v2::ZoneOpKind::Destroy { can_regenerate } => lower_destroy(
                actor,
                *can_regenerate,
                subject,
                from,
                to,
                modifiers,
                except,
                count,
                acc,
                ctx,
            ),
            v2::ZoneOpKind::Exile {
                face_down,
                counters,
            } => {
                let prev_len = acc.instructions.len();
                lower_exile(
                    actor,
                    *face_down,
                    counters.as_ref(),
                    subject,
                    from,
                    to,
                    modifiers,
                    except,
                    count,
                    acc,
                    ctx,
                )?;
                if modifiers.airbend {
                    let mut stamped = false;
                    for op in &mut acc.instructions[prev_len..] {
                        if let Instruction::ZoneOp(spec) = op
                            && matches!(spec.destination, EngineZoneDest::Exile { .. })
                        {
                            spec.post_exile_grant =
                                Some(spellwake_engine::toolbox::PostExileGrant {
                                    owner_alt_cost: spellwake_engine::mana::ManaCost::generic(
                                        2.into(),
                                    ),
                                    keyword_action: Some(
                                        spellwake_engine::program::PlayerTriggerAction::Airbended,
                                    ),
                                });
                            stamped = true;
                        }
                    }
                    if !stamped {
                        return Err(LoweringError::Unsupported("v2:zone-op:airbend-exile"));
                    }
                }
                Ok(())
            }
            v2::ZoneOpKind::ExileOnResolve => {
                let built = build_source_and_selection(
                    actor, subject, from, except, count, false, acc, ctx,
                )?;
                let mut spec = ZoneOpSpec::move_all(
                    built.source,
                    EngineZoneDest::ExileOnResolve { on_exiled: None },
                );
                spec.selection = built.selection;
                acc.instructions.push(Instruction::ZoneOp(Box::new(spec)));
                Ok(())
            }
            v2::ZoneOpKind::Sacrifice => {
                lower_sacrifice(actor, subject, from, to, modifiers, except, count, acc, ctx)
            }
            v2::ZoneOpKind::Discard { hand, random } => lower_discard(
                actor, *hand, *random, subject, from, to, modifiers, except, count, acc, ctx,
            ),
            v2::ZoneOpKind::Draw => {
                lower_draw(actor, subject, from, to, modifiers, except, count, acc, ctx)
            }
            v2::ZoneOpKind::Mill => {
                lower_mill(actor, subject, from, to, modifiers, except, count, acc, ctx)
            }
            v2::ZoneOpKind::SearchLibrary {
                reveal,
                shuffle,
                exact,
            } => lower_search_library(
                actor, *reveal, *shuffle, *exact, subject, from, to, modifiers, except, count, acc,
                ctx,
            ),
            v2::ZoneOpKind::Shuffle => {
                lower_shuffle(actor, subject, from, to, modifiers, except, count, acc, ctx)
            }
            v2::ZoneOpKind::LookTop { reveal } => lower_look_top(
                actor, *reveal, subject, from, to, modifiers, except, count, acc, ctx,
            ),
            v2::ZoneOpKind::LookAt => {
                lower_look_at(actor, subject, from, to, modifiers, except, count, acc, ctx)
            }
            v2::ZoneOpKind::Reveal => {
                lower_reveal(actor, subject, from, to, modifiers, except, count, acc, ctx)
            }
            v2::ZoneOpKind::CounterSpell { unless_pay } => lower_counter_spell(
                actor,
                unless_pay.as_deref(),
                subject,
                from,
                to,
                modifiers,
                except,
                count,
                acc,
                ctx,
            ),
            v2::ZoneOpKind::SeparateIntoPiles {
                pile_count,
                face_down_piles,
            } => lower_separate_into_piles(
                actor,
                *pile_count,
                *face_down_piles,
                subject,
                from,
                to,
                modifiers,
                except,
                count,
                acc,
                ctx,
            ),
            v2::ZoneOpKind::ChoosePile => lower_choose_pile(actor, subject, acc, ctx),
            v2::ZoneOpKind::ExileUntilReveal {
                filter: stop_filter,
            } => lower_exile_until_reveal(
                actor,
                stop_filter,
                subject,
                from,
                to,
                modifiers,
                except,
                count,
                acc,
                ctx,
            ),
            v2::ZoneOpKind::MoveExact => {
                let Some(cs) = count else {
                    return Err(LoweringError::Unsupported("v2:zone-op:move-exact"));
                };
                if cs.up_to || cs.any_number {
                    return Err(LoweringError::Unsupported("v2:zone-op:move-exact"));
                }
                let before = acc.instructions.len();
                lower_move(actor, subject, from, to, modifiers, except, count, acc, ctx)?;
                let mut marked = false;
                for ins in &mut acc.instructions[before..] {
                    if let Instruction::ZoneOp(spec) = ins
                        && matches!(spec.selection, ZoneSelection::Prompt { .. })
                    {
                        spec.require_exact_min = true;
                        marked = true;
                    }
                }
                if !marked {
                    return Err(LoweringError::Unsupported("v2:zone-op:move-exact"));
                }
                Ok(())
            }
            v2::ZoneOpKind::DiscardTotal { random } => {
                reject_modifiers(modifiers, "v2:discard-with-modifiers")?;
                let Some(cs) = count else {
                    return Err(LoweringError::Unsupported("v2:zone-op:discard-total"));
                };
                if cs.up_to || cs.any_number {
                    return Err(LoweringError::Unsupported("v2:zone-op:discard-total"));
                }
                let players = atoms::lower_player_ref(actor, acc, ctx)?;
                let total_expr = value::lower_value_expr(&cs.count, ctx)?;
                let src = ObjectQuery::zone(
                    QueryZone::Hand(Box::new(players.clone())),
                    EngineObjectFilter::any(),
                );
                let destination = EngineZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Discard,
                };
                let selection = if *random {
                    ZoneSelection::Random {
                        chooser: players,
                        count: Box::new(total_expr),
                    }
                } else {
                    ZoneSelection::Prompt {
                        chooser: players,
                        min: Box::new(total_expr.clone()),
                        max: Box::new(total_expr),
                        constraint: None,
                        category: ChoiceCategory::Generic,
                        hidden: true,
                    }
                };
                emit_zone_op(src, selection, destination, None, acc, ctx)
            }
            v2::ZoneOpKind::Ante => {
                if let v2::SubjectRef::Counted { filter, count: cs } = subject
                    && let [zref] = filter.zones.as_slice()
                    && zref.zone == v2::ZoneKind::Library
                {
                    let zone = atoms::lower_zone_ref(*zref, acc, ctx)?;
                    let mut stripped = (**filter).clone();
                    stripped.zones.clear();
                    let engine_flt = filter::lower_object_filter(&stripped, ctx)?;
                    let n = value::lower_value_expr(&cs.count, ctx)?;
                    let query = ObjectQuery::ZoneScan {
                        zone,
                        filter: Box::new(engine_flt),
                        slice: QuerySlice::Top(Box::new(n)),
                    };
                    acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                        query,
                        EngineZoneDest::Ante,
                    ))));
                    Ok(())
                } else {
                    let ante_dest = v2::ZoneDest {
                        zone: v2::ZoneKind::Ante,
                        owner: v2::ZoneOwner::Default,
                        library_position: None,
                        library_order: None,
                        under_control: None,
                    };
                    lower_move(
                        actor,
                        subject,
                        from,
                        Some(&ante_dest),
                        modifiers,
                        except,
                        count,
                        acc,
                        ctx,
                    )
                }
            }
            v2::ZoneOpKind::ShuffleTransformed => {
                let query = atoms::lower_subject_to_query(subject, acc, ctx)?;
                acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                    query,
                    EngineZoneDest::Library {
                        position: LibraryOrderPos::ShuffleIntoTransformed,
                    },
                ))));
                Ok(())
            }
        }
    })();
    if let Some(prev) = prev_that_player {
        ctx.bindings.that_player_selector = prev;
    }
    op_result
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_move(
    actor: v2::PlayerRef,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let Some(dest_ir) = to else {
        return Err(LoweringError::Unsupported("v2:zone-move-missing-dest"));
    };
    let prev_moved_binding = ctx.last_moved_binding;
    let player_attach = if dest_ir.zone == v2::ZoneKind::Battlefield
        && let Some(ref host) = modifiers.attached_to
        && atoms::is_player_subject(host)
    {
        Some(atoms::lower_subject_to_player_selector(host, acc, ctx)?)
    } else {
        None
    };
    let eff_modifiers;
    let mods_ref = if player_attach.is_some() {
        eff_modifiers = v2::EntryModifiers {
            attached_to: None,
            ..modifiers.clone()
        };
        &eff_modifiers
    } else {
        modifiers
    };
    let mut built = if mods_ref.face_down
        && except.is_none()
        && let [zref] = from
        && zref.zone == v2::ZoneKind::Library
        && let Some(cs) = count
        && !cs.up_to
        && !cs.any_number
        && let v2::SubjectRef::Group(f) = subject
        && f.any_card
        && f.all_types.0 == 0
        && f.any_types.0 == 0
        && f.forbidden_types.0 == 0
        && f.required_supertypes.0 == 0
        && f.forbidden_supertypes.0 == 0
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.0 == 0
        && f.forbidden_colors.0 == 0
        && f.color_arity.is_none()
        && f.controller.is_none()
        && f.owner.is_none()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.0 == 0
        && f.predicates.is_empty()
    {
        effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
        let amount = value::lower_value_expr(&cs.count, ctx)?;
        let lib_zone = atoms::lower_zone_ref(*zref, acc, ctx)?;
        BuiltZoneSource {
            source: ObjectQuery::ZoneScan {
                zone: lib_zone,
                filter: Box::new(EngineObjectFilter::any()),
                slice: QuerySlice::Top(Box::new(amount)),
            },
            selection: ZoneSelection::All,
            prior_source_binding: None,
            is_one_of_them: false,
            max_total_power: None,
        }
    } else {
        build_source_and_selection(actor, subject, from, except, count, false, acc, ctx)?
    };
    if dest_ir.zone == v2::ZoneKind::Library
        && dest_ir.library_order == Some(v2::LibraryOrder::AnyOrder)
        && matches!(built.selection, ZoneSelection::All)
    {
        let chooser = atoms::lower_player_ref(actor, acc, ctx)?;
        built.selection = ZoneSelection::Prompt {
            chooser,
            min: Box::new(EngineValueExpr::literal(i64::from(u16::MAX))),
            max: Box::new(EngineValueExpr::literal(i64::from(u16::MAX))),
            constraint: None,
            category: ChoiceCategory::Generic,
            hidden: true,
        };
    }
    let mut destination = atoms::lower_zone_dest(dest_ir, mods_ref, acc, ctx)?;
    if actor != v2::PlayerRef::You
        && let EngineZoneDest::Library {
            position:
                spellwake_engine::toolbox::LibraryOrderPos::ChoiceTopOrBottom { ref mut chooser },
        } = destination
    {
        **chooser = atoms::lower_player_ref(actor, acc, ctx)?;
    }
    // CR 110.2a: If an effect instructs a player to put an object onto the battlefield,
    // that object enters the battlefield under that player's control unless the effect
    // states otherwise.
    if dest_ir.zone == v2::ZoneKind::Battlefield
        && dest_ir.under_control.is_none()
        && dest_ir.owner == v2::ZoneOwner::Default
        && actor != v2::PlayerRef::You
        && let EngineZoneDest::Battlefield {
            ref mut controller, ..
        } = destination
    {
        if actor == v2::PlayerRef::ThatPlayer {
            *controller = ZoneController::Player(Box::new(atoms::lower_player_ref(
                v2::PlayerRef::ThatPlayer,
                acc,
                ctx,
            )?));
        } else if matches!(actor, v2::PlayerRef::Targeted { .. })
            && let ZoneSelection::Prompt { ref chooser, .. } = built.selection
        {
            *controller = ZoneController::Player(Box::new(chooser.clone()));
        } else if matches!(
            actor,
            v2::PlayerRef::EachPlayer
                | v2::PlayerRef::EachOpponent
                | v2::PlayerRef::EachOtherPlayer
        ) {
            *controller = ZoneController::Owner;
        } else if let Ok(rp) = atoms::lower_resolving_player(actor, acc, ctx) {
            *controller = ZoneController::Player(Box::new(PlayerSelector::Resolving(rp)));
        }
    }
    emit_zone_op_with_prior(built, destination, None, acc, ctx)?;
    if matches!(
        subject,
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::TheRest | v2::AnaphoraRef::OtherPile)
    ) && prev_moved_binding.is_some()
    {
        ctx.last_moved_binding = prev_moved_binding;
    }
    if let Some(player) = player_attach {
        let moved_q = ctx
            .last_moved_binding
            .map(ObjectQuery::Bound)
            .unwrap_or(ObjectQuery::LastMoved);
        acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
            moved_q,
            spellwake_engine::toolbox::ObjectMutation::Attach(
                spellwake_engine::toolbox::AttachOp::ToPlayer { player },
            ),
        ))));
    }
    Ok(())
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_destroy(
    actor: v2::PlayerRef,
    can_regenerate: bool,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    reject_modifiers(modifiers, "v2:destroy-with-modifiers")?;
    if let Some(dest) = to
        && dest.zone != v2::ZoneKind::Graveyard
    {
        return Err(LoweringError::Unsupported("v2:destroy-non-graveyard-dest"));
    }
    let built = build_source_and_selection(actor, subject, from, except, count, false, acc, ctx)?;
    let destination = EngineZoneDest::Graveyard {
        semantics: GraveyardSemantics::Destroy {
            allow_regenerate: can_regenerate,
        },
    };
    emit_zone_op_with_prior(built, destination, None, acc, ctx)
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_exile(
    actor: v2::PlayerRef,
    face_down: bool,
    counters: Option<&(v2::CounterKind, v2::ValueExpr)>,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let counter_kind_spec = if let Some((ck, val_expr)) = counters {
        effect::register_value_expr_player_targets(val_expr, acc, ctx)?;
        let kind = atoms::lower_counter_kind(ck)?;
        Some((kind, val_expr))
    } else {
        None
    };
    if modifiers.tapped
        || modifiers.attacking
        || modifiers.transformed
        || modifiers.with_counter.is_some()
        || modifiers.attached_to.is_some()
    {
        return Err(LoweringError::Unsupported("v2:exile-with-modifiers"));
    }
    if let Some(dest) = to
        && dest.zone != v2::ZoneKind::Exile
    {
        return Err(LoweringError::Unsupported("v2:exile-non-exile-dest"));
    }
    let prev_exile_binding = ctx.last_moved_binding;
    let is_face_down = face_down || modifiers.face_down;

    // Simultaneous battlefield exile with negated creature-type relation against a dynamic
    // battlefield reference group (e.g. Everything Comes to Dust).
    if except.is_none()
        && from.is_empty()
        && count.is_none()
        && counter_kind_spec.is_none()
        && !is_face_down
        && let v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. } =
            subject
        && parts.len() >= 2
        && let Some((ex_idx, base_flt, ref_flt)) = parts.iter().enumerate().find_map(|(idx, p)| {
            let v2::SubjectRef::All(f) = p else {
                return None;
            };
            let mut found_ref: Option<v2::ObjectFilter> = None;
            let mut other_preds = Vec::new();
            for pred in &f.predicates {
                if found_ref.is_none()
                    && let v2::FilterPredicate::Exclude(ex_subj) = pred
                    && let v2::SubjectRef::Group(ex_flt) = ex_subj.as_ref()
                    && ex_flt.predicates.len() == 1
                    && let v2::FilterPredicate::SharesPropertyWith {
                        property: v2::SharedProperty::CreatureType,
                        reference,
                        negated: false,
                    } = &ex_flt.predicates[0]
                    && let v2::SubjectRef::Group(rf) = reference.as_ref()
                {
                    found_ref = Some((**rf).clone());
                } else {
                    other_preds.push(pred.clone());
                }
            }
            let rf = found_ref?;
            let mut cleaned = (**f).clone();
            cleaned.predicates = other_preds;
            Some((idx, cleaned, rf))
        })
    {
        let base_ef = filter::lower_object_filter(&base_flt, ctx)?;
        let ref_ef = filter::lower_object_filter(&ref_flt, ctx)?;
        let mut other_queries = Vec::new();
        for (idx, p) in parts.iter().enumerate() {
            if idx == ex_idx {
                continue;
            }
            let v2::SubjectRef::All(f) = p else {
                return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
            };
            let ef = filter::lower_object_filter(f, ctx)?;
            other_queries.push(ObjectQuery::zone(QueryZone::Battlefield, ef));
        }
        let ref_slot = ctx.alloc_binding()?;
        let mut bind_ref = ZoneOpSpec::move_all(
            ObjectQuery::zone(QueryZone::Battlefield, ref_ef),
            EngineZoneDest::None,
        );
        bind_ref.bind_moved = Some(ref_slot);
        acc.push(Instruction::ZoneOp(Box::new(bind_ref)));

        let mut filtered_base = base_ef;
        if let EngineObjectFilter::Clause(ref mut clause) = filtered_base {
            clause.relation_predicate = Some(spellwake_engine::program::ObjectRelationPredicate {
                property: spellwake_engine::program::SharedObjectProperty::CreatureType,
                reference: spellwake_engine::program::RelationReference::Bound(ref_slot),
                negated: true,
                match_all: false,
            });
        } else {
            return Err(LoweringError::Unsupported("v2:filter:pred:complex-exclude"));
        }

        let exile_dest = EngineZoneDest::Exile {
            face_down: false,
            viewer: None,
            link_to_source: ctx.link_exiles_to_source,
            delayed_return: None,
            link_group: None,
        };
        let mut convoked_union = vec![ObjectQuery::zone(QueryZone::Battlefield, filtered_base)];
        convoked_union.extend(other_queries.iter().cloned());
        let mut unconvoked_union = vec![ObjectQuery::zone(QueryZone::Battlefield, base_ef)];
        unconvoked_union.extend(other_queries);

        let moved_slot = ctx.alloc_binding()?;
        let mut spec_convoked =
            ZoneOpSpec::move_all(ObjectQuery::Union(convoked_union), exile_dest.clone());
        spec_convoked.bind_moved = Some(moved_slot);
        let mut spec_unconvoked =
            ZoneOpSpec::move_all(ObjectQuery::Union(unconvoked_union), exile_dest);
        spec_unconvoked.bind_moved = Some(moved_slot);

        let has_ref = EngineConditionExpr::Compare {
            left: Box::new(EngineValueExpr::QueryCount(Box::new(ObjectQuery::Bound(
                ref_slot,
            )))),
            op: spellwake_engine::program::Comparison::Greater,
            right: Box::new(EngineValueExpr::literal(0)),
        };
        let false_idx = acc.instructions.len() + 3;
        let end_idx = acc.instructions.len() + 4;
        acc.push(Instruction::BranchCondition {
            condition: Box::new(has_ref),
            destination: false_idx,
        });
        acc.push(Instruction::ZoneOp(Box::new(spec_convoked)));
        acc.push(Instruction::Jump {
            destination: end_idx,
        });
        acc.push(Instruction::ZoneOp(Box::new(spec_unconvoked)));
        ctx.last_moved_binding = Some(moved_slot);
        return Ok(());
    }
    let built = if except.is_none()
        && let [zref] = from
        && zref.zone == v2::ZoneKind::Library
        && let Some(cs) = count
        && !cs.up_to
        && !cs.any_number
        && let v2::SubjectRef::Group(f) = subject
        && f.any_card
        && f.all_types.0 == 0
        && f.any_types.0 == 0
        && f.forbidden_types.0 == 0
        && f.required_supertypes.0 == 0
        && f.forbidden_supertypes.0 == 0
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.0 == 0
        && f.forbidden_colors.0 == 0
        && f.color_arity.is_none()
        && f.controller.is_none()
        && f.owner.is_none()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.0 == 0
        && f.predicates.is_empty()
    {
        effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
        let amount = value::lower_value_expr(&cs.count, ctx)?;
        let lib_zone = atoms::lower_zone_ref(*zref, acc, ctx)?;
        BuiltZoneSource {
            source: ObjectQuery::ZoneScan {
                zone: lib_zone,
                filter: Box::new(EngineObjectFilter::any()),
                slice: QuerySlice::Top(Box::new(amount)),
            },
            selection: ZoneSelection::All,
            prior_source_binding: None,
            is_one_of_them: false,
            max_total_power: None,
        }
    } else {
        build_source_and_selection(actor, subject, from, except, count, false, acc, ctx)?
    };
    let actor_sel = match actor {
        v2::PlayerRef::You => None,
        other => Some(atoms::lower_player_ref(other, acc, ctx)?),
    };
    let inherited_look_viewer = if is_face_down
        && let ObjectQuery::Bound(bound_slot) = &built.source
        && let Some(Instruction::ZoneOp(prev_spec)) = acc.instructions.last()
        && prev_spec.bind_moved == Some(*bound_slot)
        && let EngineZoneDest::LookOnly { viewer } = &prev_spec.destination
    {
        Some(viewer.clone())
    } else {
        None
    };
    let destination = EngineZoneDest::Exile {
        face_down: is_face_down,
        viewer: inherited_look_viewer,
        link_to_source: ctx.link_exiles_to_source,
        delayed_return: None,
        link_group: None,
    };
    let before_len = acc.instructions.len();
    emit_zone_op_with_prior(built, destination, None, acc, ctx)?;
    if let Some(exiler) = actor_sel {
        for ins in &mut acc.instructions[before_len..] {
            if let Instruction::ZoneOp(spec) = ins
                && matches!(spec.destination, EngineZoneDest::Exile { .. })
            {
                spec.actor = Some(exiler.clone());
            }
        }
    }
    if let Some(moved_slot) = ctx.last_moved_binding {
        ctx.last_exiled_pool_binding = Some(moved_slot);
        if !ctx.all_exiled_bindings.contains(&moved_slot) {
            ctx.all_exiled_bindings.push(moved_slot);
        }
    }
    if let Some((kind, val_expr)) = counter_kind_spec {
        let moved_slot = ctx
            .last_moved_binding
            .ok_or(LoweringError::Unsupported("v2:exile-with-counters"))?;
        let amount = value::lower_value_expr(val_expr, ctx)?;
        acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
            ObjectQuery::Bound(moved_slot),
            ObjectMutation::Counters(CounterOp::Add { kind, amount }),
        ))));
    }
    if matches!(
        subject,
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::TheRest | v2::AnaphoraRef::OtherPile)
    ) && prev_exile_binding.is_some()
    {
        ctx.last_moved_binding = prev_exile_binding;
    } else if let (Some(prev), Some(curr)) = (prev_exile_binding, ctx.last_moved_binding)
        && prev != curr
        && ctx.bindings.last_partition.is_none()
    {
        ctx.bindings.last_explicit_piles = Some((prev, curr));
    }
    Ok(())
}

/// Lower `Effect::ZoneOp` (`Exile`) wrapped in `Duration::UntilSourceLeaves` (e.g. Banishing Light).
// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
pub(crate) fn lower_exile_until_source_leaves(
    actor: v2::PlayerRef,
    face_down: bool,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if modifiers.tapped
        || modifiers.attacking
        || modifiers.transformed
        || modifiers.with_counter.is_some()
        || modifiers.attached_to.is_some()
    {
        return Err(LoweringError::Unsupported("v2:exile-with-modifiers"));
    }
    if let Some(dest) = to
        && dest.zone != v2::ZoneKind::Exile
    {
        return Err(LoweringError::Unsupported("v2:exile-non-exile-dest"));
    }
    let is_face_down = face_down || modifiers.face_down;
    let built = build_source_and_selection(actor, subject, from, except, count, false, acc, ctx)?;
    let destination = EngineZoneDest::Exile {
        face_down: is_face_down,
        viewer: None,
        link_to_source: true,
        delayed_return: Some(DelayedReturnTiming::UntilSourceLeaves),
        link_group: None,
    };
    emit_zone_op_with_prior(built, destination, None, acc, ctx)
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_sacrifice(
    actor: v2::PlayerRef,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    reject_modifiers(modifiers, "v2:sacrifice-with-modifiers")?;
    if let Some(dest) = to
        && dest.zone != v2::ZoneKind::Graveyard
    {
        return Err(LoweringError::Unsupported(
            "v2:sacrifice-non-graveyard-dest",
        ));
    }
    if !from.is_empty() && from.iter().any(|z| z.zone != v2::ZoneKind::Battlefield) {
        return Err(LoweringError::Unsupported(
            "v2:sacrifice-non-battlefield-zone",
        ));
    }

    let destination = EngineZoneDest::Graveyard {
        semantics: GraveyardSemantics::Sacrifice,
    };

    if matches!(subject, v2::SubjectRef::OneOfThem(_))
        || subject_has_among_prior(subject)
        || subject_has_in_chosen_pile(subject)
    {
        return if is_multi_player_ref(actor) && !ctx.in_loop_player {
            let group_sel = atoms::lower_player_ref(actor, acc, ctx)?;
            let prev_loop = ctx.in_loop_player;
            ctx.in_loop_player = true;
            let sub_res = (|| {
                let mut sub_acc = BodyAcc::new();
                let built = build_source_and_selection(
                    v2::PlayerRef::ThatPlayer,
                    subject,
                    from,
                    except,
                    count,
                    false,
                    &mut sub_acc,
                    ctx,
                )?;
                emit_zone_op_with_prior(built, destination, None, &mut sub_acc, ctx)?;
                sub_acc.into_body()
            })();
            ctx.in_loop_player = prev_loop;
            let sub_body = sub_res?;
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(group_sel),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(sub_body),
            });
            Ok(())
        } else {
            let built =
                build_source_and_selection(actor, subject, from, except, count, false, acc, ctx)?;
            emit_zone_op_with_prior(built, destination, None, acc, ctx)
        };
    }

    // On an Equipment, `"sacrifice equipped creature"` may parse as
    // `Group(Creature + EQUIPPED)` or `Counted(Creature + EQUIPPED, 1)` rather
    // than `Anaphora(EquippedCreature)`. Route it to `ObjectQuery::AttachedHost`
    // so it sacrifices the creature equipped by *this* Equipment, not any
    // equipped creature you control.
    if ctx.source_is_equipment
        && count.is_none_or(|c| {
            !c.up_to && !c.any_number && value::lower_value_const(&c.count) == Some(1)
        })
        && except.is_none()
        && !is_multi_player_ref(actor)
        && let v2::SubjectRef::Group(f) | v2::SubjectRef::Counted { filter: f, .. } = subject
        && f.flags == v2::FilterFlags::EQUIPPED
        && matches!(f.controller, None | Some(ast::ControllerRelation::You))
        && f.owner.is_none()
        && f.predicates.is_empty()
        && f.subtypes.is_empty()
        && f.any_types == spellwake_oracle_compiler::ast::CardTypeMask::CREATURE
    {
        acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
            ObjectQuery::AttachedHost,
            destination,
        ))));
        return Ok(());
    }

    let (eff_count, choice_filter) = extract_sacrifice_choice_shape(subject, count);
    if let Some((cs_opt, opt_filter)) = choice_filter {
        let (mut clean_filter, chosen_player, is_random) = match opt_filter {
            Some(f) => {
                let (f1, cp) = strip_of_chosen_player(f);
                let (f2, rnd) = strip_at_random(&f1);
                (Some(f2), cp, rnd)
            }
            None => (None, None, false),
        };
        if is_random && cs_opt.is_some_and(|cs| cs.up_to || cs.any_number) {
            return Err(LoweringError::Unsupported("v2:sacrifice-random-up-to"));
        }

        if is_multi_player_ref(actor) {
            let group_sel = atoms::lower_player_ref(actor, acc, ctx)?;
            if let Some(f) = clean_filter.as_mut()
                && (f.controller == Some(ast::ControllerRelation::ThatPlayer)
                    || (matches!(
                        actor,
                        v2::PlayerRef::EachOpponent | v2::PlayerRef::EachOtherOpponent
                    ) && matches!(
                        f.controller,
                        Some(
                            ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents
                        )
                    )))
            {
                f.controller = None;
            }
            let loop_player = PlayerSelector::Bound(BindingId::LOOP_PLAYER);
            let prev_loop = ctx.in_loop_player;
            ctx.in_loop_player = true;
            let inner_res = (|| -> LowerResult<_> {
                let engine_filter = match clean_filter.as_ref() {
                    Some(f) => filter::lower_object_filter(f, ctx)?,
                    None => EngineObjectFilter::any(),
                };
                let constraint = clean_filter
                    .as_ref()
                    .and_then(selection_constraint_from_filter);
                let (min, max) = match cs_opt {
                    Some(cs) => lower_count_bounds(cs, acc, ctx)?,
                    None => (EngineValueExpr::literal(1), EngineValueExpr::literal(1)),
                };
                let exc_q = except
                    .map(|e| atoms::lower_subject_to_query(e, acc, ctx))
                    .transpose()?;
                let chooser = match chosen_player {
                    None | Some(v2::PlayerRef::ThatPlayer) => loop_player.clone(),
                    Some(cp) if is_multi_player_ref(cp) => loop_player.clone(),
                    Some(cp) => atoms::lower_player_ref(cp, acc, ctx)?,
                };
                Ok((engine_filter, constraint, min, max, exc_q, chooser))
            })();
            ctx.in_loop_player = prev_loop;
            let (engine_filter, constraint, min, max, exc_q, chooser) = inner_res?;
            let mut src = ObjectQuery::zone(
                QueryZone::BattlefieldControlledBy(Box::new(loop_player)),
                engine_filter,
            );
            if let Some(eq) = exc_q {
                src = ObjectQuery::difference(src, eq);
            }
            let selection = if is_random {
                ZoneSelection::Random {
                    count: Box::new(max),
                    chooser,
                }
            } else {
                ZoneSelection::Prompt {
                    chooser,
                    min: Box::new(min),
                    max: Box::new(max),
                    constraint,
                    category: ChoiceCategory::Generic,
                    hidden: false,
                }
            };
            let mut inner_spec = ZoneOpSpec::simple(src, selection, destination);
            let moved = ctx.alloc_binding()?;
            let ok = ctx.alloc_binding()?;
            inner_spec.bind_moved = Some(moved);
            inner_spec.bind_succeeded = Some(ok);
            inner_spec.append_bindings = true;
            ctx.last_moved_binding = Some(moved);
            ctx.last_succeeded_binding = Some(ok);
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(group_sel),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::ZoneOp(Box::new(inner_spec))],
                )),
            });
            return Ok(());
        }

        if ctx.in_loop_player
            && actor == v2::PlayerRef::ThatPlayer
            && let Some(f) = clean_filter.as_mut()
            && f.controller == Some(ast::ControllerRelation::ThatPlayer)
        {
            f.controller = None;
        }
        let engine_filter = match clean_filter.as_ref() {
            Some(f) => filter::lower_object_filter(f, ctx)?,
            None => EngineObjectFilter::any(),
        };
        let constraint = clean_filter
            .as_ref()
            .and_then(selection_constraint_from_filter);
        let (min, max) = match cs_opt {
            Some(cs) => lower_count_bounds(cs, acc, ctx)?,
            None => (EngineValueExpr::literal(1), EngineValueExpr::literal(1)),
        };
        let exc_q = except
            .map(|e| atoms::lower_subject_to_query(e, acc, ctx))
            .transpose()?;
        let actor_sel = atoms::lower_player_ref(actor, acc, ctx)?;
        let chooser = resolve_choice_player(actor, chosen_player, &actor_sel, acc, ctx)?;
        let mut src = ObjectQuery::zone(
            QueryZone::BattlefieldControlledBy(Box::new(actor_sel)),
            engine_filter,
        );
        if let Some(eq) = exc_q {
            src = ObjectQuery::difference(src, eq);
        }
        let selection = if is_random {
            ZoneSelection::Random {
                count: Box::new(max),
                chooser,
            }
        } else {
            ZoneSelection::Prompt {
                chooser,
                min: Box::new(min),
                max: Box::new(max),
                constraint,
                category: ChoiceCategory::Generic,
                hidden: false,
            }
        };
        return emit_zone_op(src, selection, destination, None, acc, ctx);
    }

    if eff_count.is_some() {
        let built =
            build_source_and_selection(actor, subject, from, except, eff_count, false, acc, ctx)?;
        return emit_zone_op_with_prior(built, destination, None, acc, ctx);
    }

    let source = if matches!(subject, v2::SubjectRef::Anaphora(v2::AnaphoraRef::It))
        && except.is_none()
        && !ctx.is_spell_body
        && !ctx.in_trigger
        && !acc.target_set
        && ctx.last_moved_binding.is_none()
        && ctx.delayed_tag_key.is_none()
    {
        ctx.self_antecedent = true;
        ObjectQuery::Source
    } else {
        build_source_query(subject, from, except, acc, ctx)?
    };
    emit_zone_op(source, ZoneSelection::All, destination, None, acc, ctx)?;
    if actor != v2::PlayerRef::You {
        let resolved_actor = if matches!(actor, v2::PlayerRef::ItsController) {
            match acc.instructions.last() {
                Some(Instruction::ZoneOp(spec)) => {
                    Some(PlayerSelector::ControllersOf(Box::new(spec.source.clone())))
                }
                _ => None,
            }
        } else {
            atoms::lower_player_ref(actor, acc, ctx).ok()
        };
        if let (Some(ps), Some(Instruction::ZoneOp(spec))) =
            (resolved_actor, acc.instructions.last_mut())
        {
            spec.actor = Some(ps);
        }
    }
    Ok(())
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_discard(
    actor: v2::PlayerRef,
    whole_hand: bool,
    random: bool,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    reject_modifiers(modifiers, "v2:discard-with-modifiers")?;
    if let Some(dest) = to
        && dest.zone != v2::ZoneKind::Graveyard
    {
        return Err(LoweringError::Unsupported("v2:discard-non-graveyard-dest"));
    }
    if !from.is_empty() && from.iter().any(|z| z.zone != v2::ZoneKind::Hand) {
        return Err(LoweringError::Unsupported("v2:discard-non-hand-zone"));
    }

    let destination = EngineZoneDest::Graveyard {
        semantics: GraveyardSemantics::Discard,
    };

    if whole_hand || matches!(subject, v2::SubjectRef::HandOf(_)) {
        let hand_owner = match subject {
            v2::SubjectRef::HandOf(p) => atoms::lower_player_ref(*p, acc, ctx)?,
            _ => atoms::lower_player_ref(actor, acc, ctx)?,
        };
        let mut src = ObjectQuery::zone(
            QueryZone::Hand(Box::new(hand_owner)),
            EngineObjectFilter::any(),
        );
        if let Some(exc) = except {
            let exc_q = atoms::lower_subject_to_query(exc, acc, ctx)?;
            src = ObjectQuery::difference(src, exc_q);
        }
        return emit_zone_op(src, ZoneSelection::All, destination, None, acc, ctx);
    }

    // Explicit targeted, anaphoric, prior-card, or one-of-them discard.
    if matches!(subject, v2::SubjectRef::OneOfThem(_)) || subject_has_among_prior(subject) {
        let built =
            build_source_and_selection(actor, subject, from, except, count, true, acc, ctx)?;
        return emit_zone_op_with_prior(built, destination, None, acc, ctx);
    }
    if matches!(
        subject,
        v2::SubjectRef::Anaphora(_) | v2::SubjectRef::TargetObject { .. }
    ) && count.is_none()
        && !random
    {
        let src = build_source_query(subject, from, except, acc, ctx)?;
        return emit_zone_op(src, ZoneSelection::All, destination, None, acc, ctx);
    }

    let (eff_count, filter_opt) = match subject {
        v2::SubjectRef::Counted {
            filter: f,
            count: c,
        } => (count.or(Some(c)), Some(f.as_ref())),
        v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Group(f) => {
            (count, Some(f.as_ref()))
        }
        v2::SubjectRef::Player(p) if *p == actor => {
            if count.is_none() {
                return Err(LoweringError::Unsupported("v2:discard-missing-count"));
            }
            (count, None)
        }
        v2::SubjectRef::SelfObject => {
            if count.is_none() && !random {
                let src = build_source_query(subject, from, except, acc, ctx)?;
                return emit_zone_op(src, ZoneSelection::All, destination, None, acc, ctx);
            }
            return Err(LoweringError::Unsupported(
                "v2:discard-self-counted-or-random",
            ));
        }
        _ => {
            return Err(LoweringError::Unsupported("v2:discard-unsupported-subject"));
        }
    };

    let (clean_filter, chosen_player, filter_random) = match filter_opt {
        Some(f) => {
            let (f1, cp) = strip_of_chosen_player(f);
            let (f2, rnd) = strip_at_random(&f1);
            (Some(f2), cp, rnd)
        }
        None => (None, None, false),
    };
    let is_random = random || filter_random;

    if is_multi_player_ref(actor) {
        let group_sel = atoms::lower_player_ref(actor, acc, ctx)?;
        let loop_player = PlayerSelector::Bound(BindingId::LOOP_PLAYER);
        let prev_loop = ctx.in_loop_player;
        ctx.in_loop_player = true;
        let inner_res = (|| -> LowerResult<_> {
            let engine_filter = match clean_filter.as_ref() {
                Some(f) => filter::lower_object_filter(f, ctx)?,
                None => EngineObjectFilter::any(),
            };
            let constraint = clean_filter
                .as_ref()
                .and_then(selection_constraint_from_filter);
            let exc_q = except
                .map(|e| atoms::lower_subject_to_query(e, acc, ctx))
                .transpose()?;
            let selection = if is_random {
                let amt = match eff_count {
                    Some(cs) => {
                        if cs.up_to || cs.any_number {
                            return Err(LoweringError::Unsupported("v2:discard-random-up-to"));
                        }
                        let normalized = normalize_loop_player_value_expr(&cs.count);
                        effect::register_value_expr_player_targets(&normalized, acc, ctx)?;
                        value::lower_value_expr(&normalized, ctx)?
                    }
                    None => EngineValueExpr::literal(1),
                };
                ZoneSelection::Random {
                    count: Box::new(amt),
                    chooser: loop_player.clone(),
                }
            } else {
                let (min, max) = match eff_count {
                    Some(cs) => lower_count_bounds(cs, acc, ctx)?,
                    None => (EngineValueExpr::literal(1), EngineValueExpr::literal(1)),
                };
                let (chooser, hidden) = match chosen_player {
                    None | Some(v2::PlayerRef::ThatPlayer) => (loop_player.clone(), true),
                    Some(cp) if is_multi_player_ref(cp) => (loop_player.clone(), true),
                    Some(cp) => (atoms::lower_player_ref(cp, acc, ctx)?, false),
                };
                ZoneSelection::Prompt {
                    chooser,
                    min: Box::new(min),
                    max: Box::new(max),
                    constraint,
                    category: ChoiceCategory::Generic,
                    hidden,
                }
            };
            Ok((engine_filter, exc_q, selection))
        })();
        ctx.in_loop_player = prev_loop;
        let (engine_filter, exc_q, selection) = inner_res?;
        let mut src = ObjectQuery::zone(QueryZone::Hand(Box::new(loop_player)), engine_filter);
        if let Some(eq) = exc_q {
            src = ObjectQuery::difference(src, eq);
        }
        let mut inner_spec = ZoneOpSpec::simple(src, selection, destination);
        let moved = ctx.alloc_binding()?;
        let ok = ctx.alloc_binding()?;
        inner_spec.bind_moved = Some(moved);
        inner_spec.bind_succeeded = Some(ok);
        inner_spec.append_bindings = true;
        ctx.last_moved_binding = Some(moved);
        ctx.last_succeeded_binding = Some(ok);
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(group_sel),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::ZoneOp(Box::new(inner_spec))],
            )),
        });
        return Ok(());
    }

    let engine_filter = match clean_filter.as_ref() {
        Some(f) => filter::lower_object_filter(f, ctx)?,
        None => EngineObjectFilter::any(),
    };
    let constraint = clean_filter
        .as_ref()
        .and_then(selection_constraint_from_filter);
    let exc_q = except
        .map(|e| atoms::lower_subject_to_query(e, acc, ctx))
        .transpose()?;

    if is_random {
        let actor_sel = atoms::lower_player_ref(actor, acc, ctx)?;
        let chooser = resolve_choice_player(actor, chosen_player, &actor_sel, acc, ctx)?;
        let mut src = ObjectQuery::zone(QueryZone::Hand(Box::new(actor_sel)), engine_filter);
        if let Some(eq) = exc_q {
            src = ObjectQuery::difference(src, eq);
        }
        let amt = match eff_count {
            Some(cs) if cs.up_to || cs.any_number => {
                let max_expr = if cs.any_number {
                    value::lower_value_expr(
                        &v2::ValueExpr::PlayerStat {
                            player: actor,
                            stat: ast::PlayerStatKind::CardsInHand,
                        },
                        ctx,
                    )?
                } else if ctx.in_loop_player {
                    let normalized = normalize_loop_player_value_expr(&cs.count);
                    effect::register_value_expr_player_targets(&normalized, acc, ctx)?;
                    value::lower_value_expr(&normalized, ctx)?
                } else {
                    effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
                    value::lower_value_expr(&cs.count, ctx)?
                };
                let count_slot = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: chooser.clone(),
                    domain: PromptDomain::Number {
                        min: Box::new(EngineValueExpr::literal(0)),
                        max: Box::new(max_expr),
                    },
                    category: ChoiceCategory::Generic,
                    bind_to: count_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: true,
                    option_branches: Vec::new(),
                })));
                EngineValueExpr::BoundInt(count_slot)
            }
            Some(cs) => {
                if ctx.in_loop_player {
                    let normalized = normalize_loop_player_value_expr(&cs.count);
                    effect::register_value_expr_player_targets(&normalized, acc, ctx)?;
                    value::lower_value_expr(&normalized, ctx)?
                } else {
                    effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
                    value::lower_value_expr(&cs.count, ctx)?
                }
            }
            None => EngineValueExpr::literal(1),
        };
        return emit_zone_op(
            src,
            ZoneSelection::Random {
                count: Box::new(amt),
                chooser,
            },
            destination,
            None,
            acc,
            ctx,
        );
    }

    if eff_count.is_none() && matches!(subject, v2::SubjectRef::All(_) | v2::SubjectRef::Each(_)) {
        let actor_sel = atoms::lower_player_ref(actor, acc, ctx)?;
        let mut src = ObjectQuery::zone(QueryZone::Hand(Box::new(actor_sel)), engine_filter);
        if let Some(eq) = exc_q {
            src = ObjectQuery::difference(src, eq);
        }
        return emit_zone_op(src, ZoneSelection::All, destination, None, acc, ctx);
    }

    let (min, max) = match eff_count {
        Some(cs) => lower_count_bounds(cs, acc, ctx)?,
        None => (EngineValueExpr::literal(1), EngineValueExpr::literal(1)),
    };

    let actor_sel = atoms::lower_player_ref(actor, acc, ctx)?;
    let chooser = resolve_choice_player(actor, chosen_player, &actor_sel, acc, ctx)?;
    let hidden = chooser == actor_sel;
    let mut src = ObjectQuery::zone(QueryZone::Hand(Box::new(actor_sel)), engine_filter);
    if let Some(eq) = exc_q {
        src = ObjectQuery::difference(src, eq);
    }
    let selection = ZoneSelection::Prompt {
        chooser,
        min: Box::new(min),
        max: Box::new(max),
        constraint,
        category: ChoiceCategory::Generic,
        hidden,
    };
    emit_zone_op(src, selection, destination, None, acc, ctx)
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_draw(
    actor: v2::PlayerRef,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    reject_modifiers(modifiers, "v2:draw-with-modifiers")?;
    let neighbor_library = match from {
        [
            v2::ZoneRef {
                zone: v2::ZoneKind::Library,
                owner: owner @ (v2::ZoneOwner::PlayerToRight | v2::ZoneOwner::PlayerToLeft),
            },
        ] => Some(*owner == v2::ZoneOwner::PlayerToLeft),
        _ => None,
    };
    let from_ok = neighbor_library.is_some()
        || from
            .iter()
            .all(|z| z.zone == v2::ZoneKind::Library && z.owner == v2::ZoneOwner::Default);
    let to_ok = to.is_none_or(|dest| {
        dest.zone == v2::ZoneKind::Hand
            && dest.library_position.is_none()
            && dest.under_control.is_none()
    });
    if !from_ok || !to_ok || except.is_some() {
        return Err(LoweringError::Unsupported("v2:draw-with-zone-clauses"));
    }
    let cs = extract_generic_library_count(actor, subject, count, "v2:draw-unsupported-subject")?;
    if let v2::ValueExpr::NotedTypesCount {
        subject: Some(subj),
        ..
    } = &cs.count
        && matches!(subj.as_ref(), v2::SubjectRef::TargetObject { .. })
    {
        let _ = atoms::lower_subject_to_query(subj, acc, ctx)?;
    }
    let players = atoms::lower_player_ref(actor, acc, ctx)?;
    if let Some(left) = neighbor_library {
        if cs.any_number || cs.up_to {
            return Err(LoweringError::Unsupported("v2:draw-with-zone-clauses"));
        }
        effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
        let amount = value::lower_value_expr(&cs.count, ctx)?;
        let loop_player = PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer);
        let draw_ins = Instruction::DrawCards(Box::new(DrawCardsSpec {
            players: loop_player.clone(),
            amount,
            library_owner: Some(PlayerSelector::SeatingNeighbor {
                base: Box::new(loop_player),
                left,
            }),
            bind_drawn: None,
        }));
        let loop_bind = ctx.alloc_binding()?;
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(players),
            bind_player: loop_bind,
            body: Box::new(ExecutableBody::new(BodyTarget::None, vec![draw_ins])),
        });
        return Ok(());
    }
    let (amount, is_up_to_one) = if cs.any_number {
        return Err(LoweringError::Unsupported("v2:draw-any-number"));
    } else if cs.up_to {
        if value::lower_value_const(&cs.count) == Some(1) {
            (EngineValueExpr::literal(1), true)
        } else {
            effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
            let max_expr = value::lower_value_expr(&cs.count, ctx)?;
            let num_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: players.clone(),
                domain: PromptDomain::Number {
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(max_expr),
                },
                bind_to: num_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                category: ChoiceCategory::Generic,
                option_branches: Vec::new(),
            })));
            (EngineValueExpr::BoundInt(num_slot), false)
        }
    } else {
        effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
        (value::lower_value_expr(&cs.count, ctx)?, false)
    };

    let drawn_bind = ctx.alloc_binding()?;
    ctx.bindings.damage_draw_binding = matches!(
        &amount,
        EngineValueExpr::EventValue(event) if Some(*event) == ctx.trigger_damage_event
    )
    .then_some(drawn_bind);
    let draw_ins = Instruction::DrawCards(Box::new(DrawCardsSpec {
        players,
        amount,
        library_owner: None,
        bind_drawn: Some(drawn_bind),
    }));
    ctx.last_moved_binding = Some(drawn_bind);
    ctx.bindings.last_drawn_binding = Some(drawn_bind);

    if is_up_to_one {
        let chooser = atoms::lower_resolving_player(actor, acc, ctx)?;
        acc.push(Instruction::OptionalSequence {
            chooser,
            instructions: 1,
        });
    }
    acc.push(draw_ins);
    Ok(())
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_mill(
    actor: v2::PlayerRef,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    reject_modifiers(modifiers, "v2:mill-with-modifiers")?;
    if !from.is_empty() && from.iter().any(|z| z.zone != v2::ZoneKind::Library) {
        return Err(LoweringError::Unsupported("v2:mill-non-library-zone"));
    }
    if let Some(dest) = to
        && dest.zone != v2::ZoneKind::Graveyard
    {
        return Err(LoweringError::Unsupported("v2:mill-non-graveyard-dest"));
    }
    if except.is_some() {
        return Err(LoweringError::Unsupported("v2:mill-with-except"));
    }

    let cs = extract_generic_library_count(actor, subject, count, "v2:mill-unsupported-subject")?;
    let amount = if cs.up_to || cs.any_number {
        return Err(LoweringError::Unsupported("v2:mill-variable-bounds"));
    } else {
        effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
        value::lower_value_expr(&cs.count, ctx)?
    };

    let players = atoms::lower_player_ref(actor, acc, ctx)?;
    let source = ObjectQuery::ZoneScan {
        zone: QueryZone::Library(Box::new(players)),
        filter: Box::new(EngineObjectFilter::any()),
        slice: QuerySlice::Top(Box::new(amount)),
    };
    let destination = EngineZoneDest::Graveyard {
        semantics: GraveyardSemantics::Mill,
    };
    emit_zone_op(source, ZoneSelection::All, destination, None, acc, ctx)?;
    ctx.bindings.last_milled_binding = ctx.last_moved_binding;
    Ok(())
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_search_library(
    actor: v2::PlayerRef,
    reveal: bool,
    shuffle: bool,
    exact: bool,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if except.is_some() {
        return Err(LoweringError::Unsupported("v2:search-library-with-except"));
    }

    if try_lower_curse_attach_search(
        actor, reveal, shuffle, exact, subject, from, to, modifiers, count, acc, ctx,
    )? {
        return Ok(());
    }

    if from.iter().any(|z| z.zone == v2::ZoneKind::OutsideTheGame) {
        return lower_extended_library_search_zone_op(
            actor, reveal, shuffle, exact, subject, from, to, modifiers, count, acc, ctx,
        );
    }
    // Pile-scoped search (e.g. Phyrexian Portal: "Exile one of those piles. Search the other pile
    // for a card, put it into your hand, then shuffle the rest of that pile into your library.")
    if from.is_empty()
        && to.is_none()
        && !reveal
        && !shuffle
        && !is_multi_player_ref(actor)
        && let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) = subject
        && f.predicates
            .iter()
            .any(|p| matches!(p, v2::FilterPredicate::InChosenPile))
        && let Some((chosen, other)) = ctx.bindings.last_chosen_pile
    {
        let pile_slot = if ctx.last_moved_binding == Some(chosen) {
            chosen
        } else {
            other
        };
        let chooser = atoms::lower_player_ref(actor, acc, ctx)?;
        let mut stripped = (**f).clone();
        stripped
            .predicates
            .retain(|p| !matches!(p, v2::FilterPredicate::InChosenPile));
        let base = ObjectQuery::Bound(pile_slot);
        let source_query = if stripped.is_empty() || is_any_card_only_filter(&stripped) {
            base
        } else {
            let ef = filter::lower_object_filter(&stripped, ctx)?;
            ObjectQuery::Filtered {
                source: Box::new(base),
                filter: Box::new(ef),
            }
        };
        let (min_expr, max_expr) = match count {
            None => (EngineValueExpr::literal(1), EngineValueExpr::literal(1)),
            Some(cs) if cs.any_number => {
                (EngineValueExpr::literal(0), EngineValueExpr::literal(99))
            }
            Some(cs) => {
                let max_v = value::lower_value_expr(&cs.count, ctx)?;
                let min_v = if cs.up_to {
                    EngineValueExpr::literal(0)
                } else {
                    max_v.clone()
                };
                (min_v, max_v)
            }
        };
        let found_slot = ctx.alloc_binding()?;
        let rest_slot = ctx.alloc_binding()?;
        let mut spec = ZoneOpSpec::simple(
            source_query,
            ZoneSelection::Prompt {
                chooser,
                min: Box::new(min_expr),
                max: Box::new(max_expr),
                constraint: None,
                category: ChoiceCategory::Generic,
                hidden: false,
            },
            EngineZoneDest::None,
        );
        spec.bind_moved = Some(found_slot);
        spec.bind_unchosen = Some(rest_slot);
        acc.push(Instruction::ZoneOp(Box::new(spec)));
        ctx.last_moved_binding = Some(found_slot);
        ctx.last_unchosen_binding = Some(rest_slot);
        return Ok(());
    }
    // Multi-zone bind-only search (e.g. Doomsday: "Search your library and graveyard for five
    // cards and exile the rest. Put the chosen cards on top of your library in any order.")
    if to.is_none()
        && !reveal
        && !shuffle
        && from.len() >= 2
        && from
            .iter()
            .all(|z| matches!(z.zone, v2::ZoneKind::Library | v2::ZoneKind::Graveyard))
        && !is_multi_player_ref(actor)
        && let Some(cs) = count
        && !cs.any_number
        && let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) = subject
    {
        let actor_sel = atoms::lower_player_ref(actor, acc, ctx)?;
        let mut cleaned = (**f).clone();
        let constraint = if cleaned.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
            cleaned.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
            Some(SelectionConstraint::DistinctNames)
        } else {
            None
        };
        let ef = filter::lower_object_filter(&cleaned, ctx)?;
        let mut union_parts = Vec::with_capacity(from.len());
        for zref in from {
            let zone_owner = match zref.owner {
                v2::ZoneOwner::Default | v2::ZoneOwner::You | v2::ZoneOwner::ThatPlayer => {
                    actor_sel.clone()
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:search-library-unsupported-modifiers",
                    ));
                }
            };
            let qz = match zref.zone {
                v2::ZoneKind::Library => QueryZone::Library(Box::new(zone_owner)),
                v2::ZoneKind::Graveyard => QueryZone::Graveyard(Box::new(zone_owner)),
                _ => unreachable!(),
            };
            union_parts.push(ObjectQuery::zone(qz, ef));
        }
        let max_expr = value::lower_value_expr(&cs.count, ctx)?;
        // CR 701.19b: searching for cards with no quality restriction cannot fail to find.
        let is_unrestricted_any_card = cleaned.any_card
            && cleaned.all_types.0 == 0
            && cleaned.any_types.0 == 0
            && cleaned.forbidden_types.0 == 0
            && cleaned.subtypes.is_empty()
            && cleaned.predicates.is_empty()
            && cleaned.flags.0 == 0;
        let min_expr = if cs.up_to && !is_unrestricted_any_card {
            EngineValueExpr::literal(0)
        } else {
            max_expr.clone()
        };
        let chosen_slot = ctx.alloc_binding()?;
        let rest_slot = ctx.alloc_binding()?;
        let mut spec = ZoneOpSpec::simple(
            ObjectQuery::Union(union_parts),
            ZoneSelection::Prompt {
                chooser: actor_sel,
                min: Box::new(min_expr),
                max: Box::new(max_expr),
                constraint,
                category: spellwake_engine::toolbox::ChoiceCategory::Search,
                hidden: true,
            },
            EngineZoneDest::None,
        );
        spec.bind_moved = Some(chosen_slot);
        spec.bind_unchosen = Some(rest_slot);
        acc.push(Instruction::ZoneOp(Box::new(spec)));
        ctx.last_moved_binding = Some(chosen_slot);
        ctx.last_unchosen_binding = Some(rest_slot);
        return Ok(());
    }
    let source = lower_search_source(actor, from, acc, ctx)?;
    if search_needs_zone_op_pipeline(to, modifiers, actor, source) {
        return lower_extended_library_search_zone_op(
            actor, reveal, shuffle, exact, subject, from, to, modifiers, count, acc, ctx,
        );
    }
    let destination = lower_search_destination(to, modifiers, actor, source)?;

    let (matcher, conjunctive_slots, eff_count, pair_constraint, conjunctive_count) =
        if let v2::SubjectRef::Compound(branches)
        | v2::SubjectRef::CompoundChoice {
            items: branches, ..
        } = subject
            && branches.len() >= 2
        {
            let (slots, slot_count) =
                lower_conjunctive_search_slots(branches, exact, count, destination, acc, ctx)?;
            (SearchCardMatcher::Any, slots, None, None, Some(slot_count))
        } else {
            let (matcher, subj_count, pair_constraint) = lower_search_matcher(subject, acc, ctx)?;
            (
                matcher,
                Vec::new(),
                count.or(subj_count),
                pair_constraint,
                None,
            )
        };

    // CR 701.19b: only a search for a card with a stated quality can fail to find.
    // An unrestricted search (`SearchCardMatcher::Any` with no pair/conjunctive quality)
    // requires selecting the requested number of cards unless the text says "up to".
    let effective_exact = exact
        || (matcher == SearchCardMatcher::Any
            && pair_constraint.is_none()
            && conjunctive_slots.is_empty());

    if is_multi_player_ref(actor) {
        let search_count = match conjunctive_count {
            Some(sc) => sc,
            None => lower_search_count(
                eff_count,
                effective_exact,
                source,
                ResolvingPlayer::LoopPlayer,
                acc,
                ctx,
            )?,
        };
        let group_sel = atoms::lower_player_ref(actor, acc, ctx)?;
        let dest_zone = search_dest_zone_kind(destination);
        let search = LibrarySearch {
            searcher: ResolvingPlayer::LoopPlayer,
            source,
            matcher,
            mana_value: None,
            count: search_count,
            pair_constraint,
            destination,
            reveal,
            shuffle,
            conjunctive_slots,
        };
        let mut loop_ins = vec![Instruction::SearchLibrary {
            filter: Box::new(search),
        }];
        if destination == SearchDestination::BindOnly {
            let moved_slot = ctx.alloc_binding()?;
            let mut bind_spec = ZoneOpSpec::move_all(ObjectQuery::LastMoved, EngineZoneDest::None);
            bind_spec.bind_moved = Some(moved_slot);
            loop_ins.push(Instruction::ZoneOp(Box::new(bind_spec)));
            ctx.last_moved_binding = Some(moved_slot);
        }
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(group_sel),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(ExecutableBody::new(BodyTarget::None, loop_ins)),
        });
        if let Some(zk) = dest_zone {
            ctx.last_zone_put = Some((
                zk,
                crate::v2_lowering::ctx::ZonePutTracker::LastActionSucceeded,
            ));
        }
        return Ok(());
    }

    let searcher = atoms::lower_resolving_player(actor, acc, ctx)?;
    let search_count = match conjunctive_count {
        Some(sc) => sc,
        None => lower_search_count(eff_count, effective_exact, source, searcher, acc, ctx)?,
    };
    let dest_zone = search_dest_zone_kind(destination);
    acc.push(Instruction::SearchLibrary {
        filter: Box::new(LibrarySearch {
            searcher,
            source,
            matcher,
            mana_value: None,
            count: search_count,
            pair_constraint,
            destination,
            reveal,
            shuffle,
            conjunctive_slots,
        }),
    });
    if destination == SearchDestination::BindOnly {
        let moved_slot = ctx.alloc_binding()?;
        let ok_slot = ctx.alloc_binding()?;
        let mut bind_spec = ZoneOpSpec::move_all(ObjectQuery::LastMoved, EngineZoneDest::None);
        bind_spec.bind_moved = Some(moved_slot);
        bind_spec.bind_succeeded = Some(ok_slot);
        acc.push(Instruction::ZoneOp(Box::new(bind_spec)));
        ctx.last_moved_binding = Some(moved_slot);
        ctx.last_succeeded_binding = Some(ok_slot);
    }
    if let Some(zk) = dest_zone {
        ctx.last_zone_put = Some((
            zk,
            crate::v2_lowering::ctx::ZonePutTracker::LastActionSucceeded,
        ));
    }
    Ok(())
}

/// Lower a fused split-destination library search (e.g. Kodama's Reach / Cultivate /
/// Flare of Cultivation) using an explicit engine [`SearchDestination`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn lower_split_search_library(
    actor: v2::PlayerRef,
    reveal: bool,
    exact: bool,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    destination: SearchDestination,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if actor == v2::PlayerRef::AnyOpponent {
        effect::emit_choose_any_opponent(acc, ctx)?;
        return lower_split_search_library(
            v2::PlayerRef::ChosenPlayer,
            reveal,
            exact,
            subject,
            from,
            except,
            count,
            destination,
            acc,
            ctx,
        );
    }
    if except.is_some() {
        return Err(LoweringError::Unsupported("v2:search-library-with-except"));
    }
    let source = lower_search_source(actor, from, acc, ctx)?;
    if let SearchSource::MultiZone {
        owner:
            owner @ (ResolvingPlayer::BoundObjectOwner(_) | ResolvingPlayer::BoundObjectController(_)),
        ..
    } = source
    {
        ctx.last_player_target = Some(owner);
    }
    let (matcher, subj_count, pair_constraint) = lower_search_matcher(subject, acc, ctx)?;
    let eff_count = count.or(subj_count);
    if is_multi_player_ref(actor) {
        let search_count = lower_search_count(
            eff_count,
            exact,
            source,
            ResolvingPlayer::LoopPlayer,
            acc,
            ctx,
        )?;
        let group_sel = atoms::lower_player_ref(actor, acc, ctx)?;
        let search = LibrarySearch {
            searcher: ResolvingPlayer::LoopPlayer,
            source,
            matcher,
            mana_value: None,
            count: search_count,
            pair_constraint,
            destination,
            reveal,
            shuffle: true,
            conjunctive_slots: Vec::new(),
        };
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(group_sel),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::SearchLibrary {
                    filter: Box::new(search),
                }],
            )),
        });
        return Ok(());
    }
    let searcher = atoms::lower_resolving_player(actor, acc, ctx)?;
    let search_count = lower_search_count(eff_count, exact, source, searcher, acc, ctx)?;
    acc.push(Instruction::SearchLibrary {
        filter: Box::new(LibrarySearch {
            searcher,
            source,
            matcher,
            mana_value: None,
            count: search_count,
            pair_constraint,
            destination,
            reveal,
            shuffle: true,
            conjunctive_slots: Vec::new(),
        }),
    });
    Ok(())
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_shuffle(
    actor: v2::PlayerRef,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    reject_modifiers(modifiers, "v2:shuffle-with-modifiers")?;
    if let Some(dest) = to
        && dest.zone != v2::ZoneKind::Library
    {
        return Err(LoweringError::Unsupported("v2:shuffle-non-library-dest"));
    }

    if matches!(subject, v2::SubjectRef::Anaphora(v2::AnaphoraRef::OnePile))
        && to.is_none()
        && let Some(binding) = ctx.last_moved_binding
    {
        let mut keep = ZoneOpSpec::move_all(ObjectQuery::Bound(binding), EngineZoneDest::None);
        keep.bind_moved = Some(binding);
        acc.push(Instruction::ZoneOp(Box::new(keep)));
        ctx.last_moved_binding = Some(binding);
        return Ok(());
    }

    let is_pure_library_shuffle =
        from.is_empty() && except.is_none() && count.is_none() && atoms::is_player_subject(subject);
    if is_pure_library_shuffle {
        let players = atoms::lower_subject_to_player_selector(subject, acc, ctx)?;
        acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::shuffle(players))));
        return Ok(());
    }

    if matches!(
        actor,
        v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
    ) && except.is_none()
        && count.is_none()
        && let v2::SubjectRef::TargetObject {
            filter: raw_flt,
            count: tc,
            another,
        } = subject
    {
        if acc.target_set && !matches!(acc.target, BodyTarget::MultiTarget(_)) {
            let promoted_slot = ctx.alloc_binding()?;
            acc.promote_legacy_target_to_multi(promoted_slot)?;
        }
        let mut patched = (**raw_flt).clone();
        if patched.zones.is_empty() && !from.is_empty() {
            patched.zones = from.to_vec();
        }
        for z in &mut patched.zones {
            if matches!(
                z.owner,
                v2::ZoneOwner::ThatPlayer
                    | v2::ZoneOwner::TargetPlayer
                    | v2::ZoneOwner::TargetOpponent
            ) {
                z.owner = v2::ZoneOwner::Any;
            }
        }
        let patched_subj = v2::SubjectRef::TargetObject {
            filter: Box::new(patched),
            count: *tc,
            another: *another,
        };
        let (bt, _) = atoms::lower_subject_to_target(&patched_subj, ctx)?;
        if let Some(SingleTargetKind::Object { zone, mut filter }) =
            SingleTargetKind::from_body_target(&bt)
        {
            if filter.any_clause(|c| {
                matches!(
                    c.controller,
                    ControllerFilter::RelatedPlayer
                        | ControllerFilter::TargetPlayer
                        | ControllerFilter::TargetOpponent
                )
            }) {
                filter = filter.map_clauses(|mut c| {
                    if matches!(
                        c.controller,
                        ControllerFilter::RelatedPlayer
                            | ControllerFilter::TargetPlayer
                            | ControllerFilter::TargetOpponent
                    ) {
                        c.controller = ControllerFilter::Any;
                    }
                    c
                });
            }
            let (min, max) = atoms::lower_target_count_bounds(*tc)?;
            let player_slot = ctx.alloc_binding()?;
            let obj_slot = ctx.alloc_binding()?;
            let opponents_only = actor == v2::PlayerRef::TargetOpponent;
            let p_idx = acc.register_multi_slot(TargetSlotSpec::single(
                SingleTargetKind::Player { opponents_only },
                player_slot,
            ))?;
            let rel = if zone == TargetZone::Battlefield {
                TargetSlotRelation::SameControllerAsSlot(p_idx)
            } else {
                TargetSlotRelation::OwnedByPlayerSlot(p_idx)
            };
            acc.register_multi_slot(
                TargetSlotSpec::new(
                    SingleTargetKind::Object { zone, filter },
                    min,
                    max,
                    obj_slot,
                )
                .with_relation(rel),
            )?;
            ctx.has_object_target = true;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            let mut spec = ZoneOpSpec::move_all(
                ObjectQuery::Bound(obj_slot),
                EngineZoneDest::Library {
                    position: LibraryOrderPos::ShuffleInto,
                },
            );
            spec.shuffle_library = Some(PlayerSelector::Bound(player_slot));
            let moved_slot = ctx.alloc_binding()?;
            spec.bind_moved = Some(moved_slot);
            acc.push(Instruction::ZoneOp(Box::new(spec)));
            ctx.last_moved_binding = Some(moved_slot);
            return Ok(());
        }
    }

    let built = build_source_and_selection(actor, subject, from, except, count, false, acc, ctx)?;
    let destination = EngineZoneDest::Library {
        position: LibraryOrderPos::ShuffleInto,
    };
    emit_zone_op_with_prior(built, destination, None, acc, ctx)
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_look_top(
    actor: v2::PlayerRef,
    reveal: bool,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    reject_modifiers(modifiers, "v2:look-top-with-modifiers")?;
    if to.is_some() || except.is_some() {
        return Err(LoweringError::Unsupported(
            "v2:look-top-with-dest-or-except",
        ));
    }

    let cs = if let (Some(c), v2::SubjectRef::SelfObject) = (count, subject)
        && !from.is_empty()
    {
        c
    } else {
        extract_generic_library_count(actor, subject, count, "v2:look-top-unsupported-subject")?
    };
    let amount = if cs.up_to || cs.any_number {
        return Err(LoweringError::Unsupported("v2:look-top-variable-bounds"));
    } else {
        effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
        value::lower_value_expr(&cs.count, ctx)?
    };

    let viewer = atoms::lower_player_ref(actor, acc, ctx)?;
    if matches!(
        actor,
        v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
    ) {
        ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
    }
    let lib_zone = if let Some(zone_ref) = from.first() {
        if from.len() > 1 || zone_ref.zone != v2::ZoneKind::Library {
            return Err(LoweringError::Unsupported("v2:look-top-non-library-zone"));
        }
        atoms::lower_zone_ref(*zone_ref, acc, ctx)?
    } else {
        QueryZone::Library(Box::new(viewer.clone()))
    };

    let source = ObjectQuery::ZoneScan {
        zone: lib_zone,
        filter: Box::new(EngineObjectFilter::any()),
        slice: QuerySlice::Top(Box::new(amount)),
    };
    let destination = if reveal {
        EngineZoneDest::RevealOnly
    } else {
        EngineZoneDest::LookOnly { viewer }
    };
    emit_zone_op(source, ZoneSelection::All, destination, None, acc, ctx)
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_look_at(
    actor: v2::PlayerRef,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    reject_modifiers(modifiers, "v2:look-at-with-modifiers")?;
    if to.is_some() {
        return Err(LoweringError::Unsupported("v2:look-at-with-dest"));
    }
    let viewer = atoms::lower_player_ref(actor, acc, ctx)?;
    if atoms::is_player_subject(subject) {
        return lower_player_zone_inspect(
            actor,
            subject,
            from,
            except,
            count,
            EngineZoneDest::LookOnly { viewer },
            acc,
            ctx,
        );
    }
    let built = build_source_and_selection(actor, subject, from, except, count, false, acc, ctx)?;
    emit_zone_op_with_prior(built, EngineZoneDest::LookOnly { viewer }, None, acc, ctx)
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_reveal(
    actor: v2::PlayerRef,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    reject_modifiers(modifiers, "v2:reveal-with-modifiers")?;
    if to.is_some() {
        return Err(LoweringError::Unsupported("v2:reveal-with-dest"));
    }
    if atoms::is_player_subject(subject) {
        let res = lower_player_zone_inspect(
            actor,
            subject,
            from,
            except,
            count,
            EngineZoneDest::RevealOnly,
            acc,
            ctx,
        );
        if res.is_ok() && matches!(subject, v2::SubjectRef::HandOf(_)) {
            use spellwake_engine::program::AffectedPlayers;
            ctx.bindings.last_revealed_player_group = match actor {
                v2::PlayerRef::EachOpponent => Some(AffectedPlayers::EachOpponent),
                v2::PlayerRef::EachPlayer => Some(AffectedPlayers::EachPlayer),
                v2::PlayerRef::EachOtherPlayer => Some(AffectedPlayers::EachOtherPlayer),
                _ => ctx.bindings.last_revealed_player_group,
            };
        }
        return res;
    }
    if from.is_empty()
        && except.is_none()
        && count.is_none()
        && let Some(src_slot) = ctx.last_moved_binding
        && let v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. } =
            subject
        && parts.len() >= 2
        && parts.iter().all(|p| {
            matches!(
                p,
                v2::SubjectRef::Group(_)
                    | v2::SubjectRef::Counted {
                        count: v2::CountSpec {
                            count: v2::ValueExpr::Const(1),
                            ..
                        },
                        ..
                    }
            )
        })
    {
        let chooser = atoms::lower_player_ref(actor, acc, ctx)?;
        let mut picked_slots: Vec<BindingId> = Vec::with_capacity(parts.len());
        for part in parts {
            let raw_f = match part {
                v2::SubjectRef::Group(f) | v2::SubjectRef::Counted { filter: f, .. } => f.as_ref(),
                _ => unreachable!(),
            };
            let (f_clean, _) = strip_among_prior_cards(raw_f);
            let ef = atoms::lower_object_filter_resolving_attached_target(&f_clean, acc, ctx)?;
            let base_pool = if picked_slots.is_empty() {
                ObjectQuery::Bound(src_slot)
            } else {
                ObjectQuery::difference(
                    ObjectQuery::Bound(src_slot),
                    ObjectQuery::Union(
                        picked_slots
                            .iter()
                            .copied()
                            .map(ObjectQuery::Bound)
                            .collect(),
                    ),
                )
            };
            let slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: chooser.clone(),
                domain: PromptDomain::Objects {
                    query: ObjectQuery::Filtered {
                        source: Box::new(base_pool),
                        filter: Box::new(ef),
                    },
                    min: Box::new(EngineValueExpr::literal(0)),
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
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            picked_slots.push(slot);
        }
        let moved_id = ctx.alloc_binding()?;
        let ok_id = ctx.alloc_binding()?;
        let mut rev_spec = ZoneOpSpec::move_all(
            ObjectQuery::Union(picked_slots.into_iter().map(ObjectQuery::Bound).collect()),
            EngineZoneDest::RevealOnly,
        );
        rev_spec.bind_moved = Some(moved_id);
        rev_spec.bind_succeeded = Some(ok_id);
        acc.push(Instruction::ZoneOp(Box::new(rev_spec)));

        let rest_slot = ctx.alloc_binding()?;
        let mut rest_spec = ZoneOpSpec::move_all(
            ObjectQuery::difference(ObjectQuery::Bound(src_slot), ObjectQuery::Bound(moved_id)),
            EngineZoneDest::None,
        );
        rest_spec.bind_moved = Some(rest_slot);
        acc.push(Instruction::ZoneOp(Box::new(rest_spec)));

        ctx.last_moved_binding = Some(moved_id);
        ctx.last_scanned_in_exile = false;
        ctx.last_reveal_binding = Some(moved_id);
        ctx.last_look_or_reveal_binding = Some(moved_id);
        ctx.last_succeeded_binding = Some(ok_id);
        ctx.last_unchosen_binding = Some(rest_slot);
        return Ok(());
    }
    let hidden_prompt = from
        .iter()
        .any(|z| matches!(z.zone, v2::ZoneKind::Hand | v2::ZoneKind::OutsideTheGame))
        || matches!(
            subject,
            v2::SubjectRef::Counted { filter, .. }
                | v2::SubjectRef::Group(filter)
                | v2::SubjectRef::Each(filter)
                | v2::SubjectRef::All(filter)
                if filter
                    .zones
                    .iter()
                    .any(|z| matches!(z.zone, v2::ZoneKind::Hand | v2::ZoneKind::OutsideTheGame))
        );
    let built =
        build_source_and_selection(actor, subject, from, except, count, hidden_prompt, acc, ctx)?;
    let res = emit_zone_op_with_prior(built, EngineZoneDest::RevealOnly, None, acc, ctx);
    if res.is_ok() && matches!(subject, v2::SubjectRef::HandOf(_)) {
        use spellwake_engine::program::AffectedPlayers;
        ctx.bindings.last_revealed_player_group = match actor {
            v2::PlayerRef::EachOpponent => Some(AffectedPlayers::EachOpponent),
            v2::PlayerRef::EachPlayer => Some(AffectedPlayers::EachPlayer),
            v2::PlayerRef::EachOtherPlayer => Some(AffectedPlayers::EachOtherPlayer),
            _ => ctx.bindings.last_revealed_player_group,
        };
    }
    res
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_player_zone_inspect(
    actor: v2::PlayerRef,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    destination: EngineZoneDest,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let player_sel = atoms::lower_subject_to_player_selector(subject, acc, ctx)?;

    let mut source = if !from.is_empty() {
        scan_zones_with_filter(from, EngineObjectFilter::any(), acc, ctx)?
    } else {
        ObjectQuery::zone(
            QueryZone::Hand(Box::new(player_sel)),
            EngineObjectFilter::any(),
        )
    };
    if let Some(exc) = except {
        let exc_q = atoms::lower_subject_to_query(exc, acc, ctx)?;
        source = ObjectQuery::difference(source, exc_q);
    }

    let selection = match count {
        Some(cs) => {
            let (min, max) = lower_count_bounds(cs, acc, ctx)?;
            let chooser = atoms::lower_player_ref(actor, acc, ctx)?;
            let hidden = from.is_empty() || from.iter().all(|z| z.zone == v2::ZoneKind::Hand);
            ZoneSelection::Prompt {
                chooser,
                min: Box::new(min),
                max: Box::new(max),
                constraint: None,
                category: ChoiceCategory::Generic,
                hidden,
            }
        }
        None => ZoneSelection::All,
    };
    emit_zone_op(source, selection, destination, None, acc, ctx)
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_counter_spell(
    actor: v2::PlayerRef,
    unless_pay: Option<&v2::Cost>,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    reject_modifiers(modifiers, "v2:counter-spell-with-modifiers")?;
    if actor != v2::PlayerRef::You && !(ctx.in_loop_player && actor == v2::PlayerRef::ThatPlayer) {
        return Err(LoweringError::Unsupported(
            "v2:counter-spell-non-controller",
        ));
    }
    if !from.is_empty() && from.iter().any(|z| z.zone != v2::ZoneKind::Stack) {
        return Err(LoweringError::Unsupported(
            "v2:counter-spell-non-stack-zone",
        ));
    }
    if except.is_some() || count.is_some() {
        return Err(LoweringError::Unsupported(
            "v2:counter-spell-except-or-count",
        ));
    }

    let destination = match to {
        None => CounterDestination::Graveyard,
        Some(dest) => match (dest.zone, dest.library_position) {
            (v2::ZoneKind::Graveyard, None) => CounterDestination::Graveyard,
            (v2::ZoneKind::Exile, None) => CounterDestination::Exile,
            (v2::ZoneKind::Hand, None) => CounterDestination::Hand,
            (v2::ZoneKind::Battlefield, None)
                if matches!(dest.under_control, None | Some(v2::ZoneOwner::You)) =>
            {
                CounterDestination::BattlefieldUnderController
            }
            (v2::ZoneKind::Library, Some(v2::LibraryPosition::Top) | None) => {
                CounterDestination::Library { top: true }
            }
            (v2::ZoneKind::Library, Some(v2::LibraryPosition::Bottom)) => {
                CounterDestination::Library { top: false }
            }
            (v2::ZoneKind::Library, Some(v2::LibraryPosition::TopOrBottom)) => {
                if unless_pay.is_some() {
                    return Err(LoweringError::Unsupported(
                        "v2:zone-op:counter-dest-top-or-bottom",
                    ));
                }
                let selector = match subject {
                    v2::SubjectRef::TargetObject {
                        count: count @ (v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1)),
                        filter: obj_filter,
                        another: false,
                    } => {
                        let spell_filter = filter::lower_spell_filter(obj_filter, ctx)?;
                        let target_kind = BodyTarget::Spell {
                            filter: spell_filter,
                            include_abilities: obj_filter.is_ability,
                        };
                        acc.register_target(target_kind, *count)?;
                        ctx.has_object_target = true;
                        StackTargetSelector::Targeted
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:zone-op:counter-dest-top-or-bottom",
                        ));
                    }
                };
                let bind_to = ctx.alloc_binding()?;
                let top_body = ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::StackOp(Box::new(StackOpSpec {
                        target: selector.clone(),
                        op: StackOpKind::Counter {
                            destination: CounterDestination::Library { top: true },
                            ward_source: false,
                        },
                    }))],
                );
                let bottom_body = ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::StackOp(Box::new(StackOpSpec {
                        target: selector,
                        op: StackOpKind::Counter {
                            destination: CounterDestination::Library { top: false },
                            ward_source: false,
                        },
                    }))],
                );
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    domain: PromptDomain::Options {
                        labels: vec![
                            "Top of library".to_string(),
                            "Bottom of library".to_string(),
                        ],
                        min: 1,
                        max: 1,
                        allow_repeat: false,
                        secret: false,
                        exclude_used_on_source: false,
                        dynamic_count: None,
                    },
                    category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                    bind_to,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: vec![top_body, bottom_body],
                })));
                return Ok(());
            }
            (v2::ZoneKind::Battlefield, None) => {
                return Err(LoweringError::Unsupported("v2:zone-op:counter-dest-bf"));
            }
            _ => return Err(LoweringError::Unsupported("v2:counter-spell-dest")),
        },
    };

    let (selector, default_payer) = match subject {
        v2::SubjectRef::TargetObject {
            count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
            ..
        } => {
            let (target, t_count) = atoms::lower_subject_to_target(subject, ctx)?;
            let is_non_ability_spell = matches!(
                target,
                BodyTarget::Spell {
                    include_abilities: false,
                    ..
                }
            );
            acc.register_target(target, t_count)?;
            if is_non_ability_spell {
                ctx.has_object_target = true;
            }
            (
                StackTargetSelector::Targeted,
                Some(ResolvingPlayer::TargetSpellController),
            )
        }
        v2::SubjectRef::TargetObject {
            count:
                t_count @ (v2::TargetCount::Exact(_)
                | v2::TargetCount::UpTo(_)
                | v2::TargetCount::VariableX
                | v2::TargetCount::UpToX
                | v2::TargetCount::AnyNumber),
            ..
        } if unless_pay.is_none() => {
            let (target, _) = atoms::lower_subject_to_target(subject, ctx)?;
            let single_kind = match target {
                BodyTarget::Spell {
                    filter,
                    include_abilities,
                } => SingleTargetKind::Spell {
                    filter,
                    include_abilities,
                },
                BodyTarget::StackEntry(kind) => SingleTargetKind::StackEntry(kind),
                _ => return Err(LoweringError::Unsupported("v2:counter-spell-subject")),
            };
            let (min, max) = BodyAcc::target_count_to_bounds(*t_count)?;
            let slot = ctx.alloc_binding()?;
            acc.register_multi_slot(TargetSlotSpec::new(single_kind, min, max, slot))?;
            (StackTargetSelector::Bound(slot), None)
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSpell | v2::AnaphoraRef::It)
            if ctx.in_loop_object.is_some() && unless_pay.is_none() =>
        {
            let slot = ctx.in_loop_object.expect("checked is_some");
            (StackTargetSelector::Bound(slot), None)
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::SameTarget | v2::AnaphoraRef::ThatSpell | v2::AnaphoraRef::It,
        ) if acc.target_set
            && matches!(
                acc.target,
                BodyTarget::Spell { .. } | BodyTarget::StackEntry(_)
            ) =>
        {
            (
                StackTargetSelector::Targeted,
                Some(ResolvingPlayer::TargetSpellController),
            )
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::SameTarget | v2::AnaphoraRef::ThatSpell | v2::AnaphoraRef::It,
        ) if let BodyTarget::MultiTarget(spec) = &acc.target
            && let Some(slot) = spec.slots.iter().rev().find(|s| {
                matches!(
                    s.kind,
                    SingleTargetKind::Spell { .. } | SingleTargetKind::StackEntry(_)
                )
            }) =>
        {
            if unless_pay.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:counter-unless-pay-non-single",
                ));
            }
            (StackTargetSelector::Bound(slot.bind_to), None)
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSpell | v2::AnaphoraRef::It)
            if ctx.in_trigger =>
        {
            (
                StackTargetSelector::Triggering,
                Some(ResolvingPlayer::UniqueRelatedPlayer),
            )
        }
        v2::SubjectRef::SelfObject
            if ctx.in_trigger
                && ctx.trigger_is_spell_cast
                && destination == CounterDestination::Graveyard =>
        {
            (
                StackTargetSelector::Triggering,
                Some(ResolvingPlayer::UniqueRelatedPlayer),
            )
        }
        v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) => {
            let sf = filter::lower_spell_filter(f, ctx)?;
            let opponents_only = matches!(
                f.controller,
                Some(ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents)
            );
            let controlled_only = matches!(
                f.controller,
                Some(spellwake_oracle_compiler::ast::ControllerRelation::You)
            );
            let include_abilities = f.is_ability;
            let include_spells = !f.is_ability || f.any_spell;
            let filter_opt = (sf != SpellFilter::any()).then(|| Box::new(sf));
            (
                StackTargetSelector::Matching {
                    filter: filter_opt,
                    include_spells,
                    include_abilities,
                    opponents_only,
                    controlled_only,
                },
                None,
            )
        }
        v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. }
            if parts.len() >= 2 =>
        {
            if let Some(sel) = try_lower_compound_matching_counter(parts, ctx)? {
                (sel, None)
            } else if destination == CounterDestination::Graveyard
                && let Some((target, t_count)) = try_lower_compound_target_counter(parts, ctx)?
            {
                acc.register_target(target, t_count)?;
                (
                    StackTargetSelector::Targeted,
                    Some(ResolvingPlayer::TargetSpellController),
                )
            } else {
                return Err(LoweringError::Unsupported("v2:counter-spell-subject"));
            }
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget) => {
            return Err(LoweringError::Unsupported("v2:subject:unbound-same-target"));
        }
        _ => return Err(LoweringError::Unsupported("v2:counter-spell-subject")),
    };

    if let Some(cost) = unless_pay {
        let Some(payer) = default_payer else {
            return Err(LoweringError::Unsupported(
                "v2:counter-unless-pay-non-single",
            ));
        };
        if let v2::Cost::Mana(mc) = cost
            && mc
                .symbols
                .iter()
                .any(|s| matches!(s, v2::ManaSymbol::HalfGeneric | v2::ManaSymbol::HalfRed))
        {
            let mut whole_syms = Vec::new();
            let mut half_generic: u8 = 0;
            let mut half_red: u8 = 0;
            for sym in &mc.symbols {
                match sym {
                    v2::ManaSymbol::HalfGeneric => {
                        half_generic = half_generic
                            .checked_add(1)
                            .ok_or(LoweringError::Unsupported("v2:mana-cost:chaos-symbol"))?;
                    }
                    v2::ManaSymbol::HalfRed => {
                        half_red = half_red
                            .checked_add(1)
                            .ok_or(LoweringError::Unsupported("v2:mana-cost:chaos-symbol"))?;
                    }
                    other => whole_syms.push(other.clone()),
                }
            }
            let (fixed, x_count, hybrids) = if whole_syms.is_empty() {
                (ManaCost::free(), 0, Vec::new())
            } else {
                atoms::lower_mana_cost(&v2::ManaCost {
                    symbols: whole_syms,
                })?
            };
            if x_count != 0 || !hybrids.is_empty() {
                return Err(LoweringError::Unsupported("v2:mana-cost:chaos-symbol"));
            }
            let mut half_colored = Vec::new();
            if half_red > 0 {
                half_colored.push((spellwake_engine::mana::ManaType::Red, half_red));
            }
            let paid_slot = ctx.alloc_binding()?;
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::BindEnv {
                binding: paid_slot,
                value: Box::new(ExecValue::Bool(false)),
            });
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(payer),
                domain: PromptDomain::Options {
                    labels: vec!["Pay".to_string(), "Decline".to_string()],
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
                option_branches: vec![
                    ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::MutatePlayer(Box::new(
                            spellwake_engine::toolbox::MutatePlayerSpec::new(
                                PlayerSelector::Resolving(payer),
                                spellwake_engine::toolbox::PlayerMutation::KeywordAction(
                                    spellwake_engine::toolbox::PlayerKeywordAction::PayManaWithHalf {
                                        fixed,
                                        half_generic,
                                        half_colored,
                                        bind_paid: Some(paid_slot),
                                    },
                                ),
                            ),
                        ))],
                    ),
                    ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::BindEnv {
                            binding: paid_slot,
                            value: Box::new(ExecValue::Bool(false)),
                        }],
                    ),
                ],
            })));
            let skip_idx = acc.instructions.len() + 2;
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::Not(Box::new(
                    EngineConditionExpr::BoundBool(paid_slot),
                ))),
                destination: skip_idx,
            });
        } else {
            let (options, extra_generic) = lower_unless_mana_cost_options(cost, ctx)?;
            if options.len() == 1 {
                let fixed = options.into_iter().next().unwrap_or_else(ManaCost::free);
                let counter_idx = acc.instructions.len() + 1;
                let skip_idx = acc.instructions.len() + 2;
                acc.push(Instruction::PromptChoice(Box::new(
                    PromptChoiceSpec::offer_dynamic_mana_payment(
                        payer,
                        fixed,
                        extra_generic,
                        skip_idx,
                        counter_idx,
                    ),
                )));
            } else {
                let paid_slot = ctx.alloc_binding()?;
                let bind_to = ctx.alloc_binding()?;
                let mut labels = Vec::with_capacity(options.len() + 1);
                let mut option_branches = Vec::with_capacity(options.len() + 1);
                for (idx, opt_cost) in options.into_iter().enumerate() {
                    labels.push(format!("Pay option {}", idx + 1));
                    option_branches.push(ExecutableBody::new(
                        BodyTarget::None,
                        vec![
                            Instruction::PromptChoice(Box::new(
                                PromptChoiceSpec::offer_dynamic_mana_payment(
                                    payer,
                                    opt_cost,
                                    extra_generic.clone(),
                                    1,
                                    2,
                                ),
                            )),
                            Instruction::BindEnv {
                                binding: paid_slot,
                                value: Box::new(ExecValue::Bool(true)),
                            },
                        ],
                    ));
                }
                labels.push("Decline".to_string());
                option_branches.push(ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::BindEnv {
                        binding: paid_slot,
                        value: Box::new(ExecValue::Bool(false)),
                    }],
                ));
                acc.push(Instruction::BindEnv {
                    binding: paid_slot,
                    value: Box::new(ExecValue::Bool(false)),
                });
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(payer),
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
                let skip_idx = acc.instructions.len() + 2;
                acc.push(Instruction::BranchCondition {
                    condition: Box::new(EngineConditionExpr::Not(Box::new(
                        EngineConditionExpr::BoundBool(paid_slot),
                    ))),
                    destination: skip_idx,
                });
            }
        }
    }

    acc.push(Instruction::StackOp(Box::new(StackOpSpec {
        target: selector,
        op: StackOpKind::Counter {
            destination,
            ward_source: false,
        },
    })));
    Ok(())
}

/// Emit an interactive 2-pile selection prompt against the most recent `SeparateIntoPiles`
/// partition in `ctx.bindings.last_partition`, binding `(chosen_pile, other_pile)`.
pub(crate) fn emit_choose_pile(
    chooser: PlayerSelector,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(BindingId, BindingId)> {
    let choice_slot = ctx.alloc_binding()?;
    let chosen_slot = ctx.alloc_binding()?;
    let other_slot = ctx.alloc_binding()?;

    let (labels, option_branches) =
        if let Some((tag_key, pile_count)) = ctx.bindings.last_partition.clone() {
            if pile_count < 2 {
                return Err(LoweringError::Unsupported("v2:zone-op:choose-pile"));
            }
            let labels: Vec<String> = (1..=pile_count).map(|n| format!("Pile {n}")).collect();
            let branches: Vec<ExecutableBody> = (0..i64::from(pile_count))
                .map(|picked| {
                    let mut s1 = ZoneOpSpec::move_all(
                        ObjectQuery::Tagged {
                            key: tag_key.clone(),
                            value: Some(spellwake_engine::toolbox::TagValue::Int(picked.into())),
                            zone: None,
                            filter: None,
                        },
                        EngineZoneDest::None,
                    );
                    s1.bind_moved = Some(chosen_slot);
                    let mut instrs = vec![Instruction::ZoneOp(Box::new(s1))];
                    if pile_count == 2 {
                        let other_pile = 1 - picked;
                        let mut s2 = ZoneOpSpec::move_all(
                            ObjectQuery::Tagged {
                                key: tag_key.clone(),
                                value: Some(spellwake_engine::toolbox::TagValue::Int(
                                    other_pile.into(),
                                )),
                                zone: None,
                                filter: None,
                            },
                            EngineZoneDest::None,
                        );
                        s2.bind_moved = Some(other_slot);
                        instrs.push(Instruction::ZoneOp(Box::new(s2)));
                    }
                    ExecutableBody::new(BodyTarget::None, instrs)
                })
                .collect();
            (labels, branches)
        } else if let Some((pile_a, pile_b)) = ctx.bindings.last_explicit_piles {
            let make_explicit_branch = |first: BindingId, second: BindingId| -> ExecutableBody {
                let mut s1 = ZoneOpSpec::move_all(ObjectQuery::Bound(first), EngineZoneDest::None);
                s1.bind_moved = Some(chosen_slot);
                let mut s2 = ZoneOpSpec::move_all(ObjectQuery::Bound(second), EngineZoneDest::None);
                s2.bind_moved = Some(other_slot);
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![
                        Instruction::ZoneOp(Box::new(s1)),
                        Instruction::ZoneOp(Box::new(s2)),
                    ],
                )
            };
            (
                vec!["Pile 1".to_string(), "Pile 2".to_string()],
                vec![
                    make_explicit_branch(pile_a, pile_b),
                    make_explicit_branch(pile_b, pile_a),
                ],
            )
        } else {
            return Err(LoweringError::Unsupported("v2:zone-op:choose-pile"));
        };

    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser,
        domain: PromptDomain::Options {
            labels,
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
        option_branches,
    })));
    ctx.last_moved_binding = Some(chosen_slot);
    ctx.last_unchosen_binding = Some(other_slot);
    ctx.bindings.last_chosen_pile = Some((chosen_slot, other_slot));
    Ok((chosen_slot, other_slot))
}

fn lower_choose_pile(
    actor: v2::PlayerRef,
    _subject: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let chooser = atoms::lower_player_ref(actor, acc, ctx)?;
    emit_choose_pile(chooser, acc, ctx)?;
    Ok(())
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_separate_into_piles(
    actor: v2::PlayerRef,
    pile_count: u8,
    _face_down_piles: u8,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    reject_modifiers(modifiers, "v2:separate-piles-with-modifiers")?;

    if pile_count < 2 {
        return Err(LoweringError::Unsupported("v2:separate-piles-count"));
    }
    if to.is_some() || count.is_some() {
        return Err(LoweringError::Unsupported(
            "v2:separate-piles-dest-or-count",
        ));
    }
    let chooser = atoms::lower_player_ref(actor, acc, ctx)?;
    let query = build_source_query(subject, from, except, acc, ctx)?;
    let bind_to = ctx.alloc_binding()?;
    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser,
        domain: PromptDomain::Partition {
            query,
            pile_count,
            min_per_pile: 0,
        },
        category: ChoiceCategory::PileSplit,
        bind_to,
        bind_unchosen: None,
        tag_partition: Some(TagKey::Partition(bind_to.0)),
        auto_resolve_trivial: false,
        option_branches: Vec::new(),
    })));
    ctx.last_moved_binding = Some(bind_to);
    ctx.bindings.last_partition = Some((TagKey::Partition(bind_to.0), pile_count));
    ctx.bindings.last_chosen_pile = None;
    ctx.bindings.last_explicit_piles = None;
    Ok(())
}

/// Rewrite any `LastMoved`-relative flags or relation predicates on `filter` to reference
/// `prev_slot` (`RelationReference::Bound(prev_slot)`) so a subsequent `ZoneOp` (such as
/// `ExileUntilReveal`'s library scan) cannot clobber `last_moved_objects` before a follow-up
/// `BoundFiltered` split re-applies the filter.
fn rebind_last_moved_filter_to_slot(
    filter: EngineObjectFilter,
    prev_slot: BindingId,
) -> EngineObjectFilter {
    use spellwake_engine::program::{
        ObjectClause, ObjectFilterFlags, ObjectRelationPredicate, RelationReference,
        SharedObjectProperty,
    };
    let rewrite_clause = |mut c: ObjectClause| -> ObjectClause {
        if let Some(ref mut rp) = c.relation_predicate
            && rp.reference == RelationReference::LastMoved
        {
            rp.reference = RelationReference::Bound(prev_slot);
        }
        let flag_to_prop = [
            (
                ObjectFilterFlags::SHARES_CARD_TYPE_WITH_LAST_MOVED,
                SharedObjectProperty::CardType,
            ),
            (
                ObjectFilterFlags::SHARES_COLOR_WITH_LAST_SACRIFICED,
                SharedObjectProperty::Color,
            ),
            (
                ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_LAST_MOVED,
                SharedObjectProperty::CreatureType,
            ),
            (
                ObjectFilterFlags::SAME_NAME_AS_LAST_MOVED,
                SharedObjectProperty::Name,
            ),
        ];
        for (flag, prop) in flag_to_prop {
            if c.flags.contains(flag) && c.relation_predicate.is_none() {
                c.flags = c.flags.without(flag);
                c.relation_predicate = Some(ObjectRelationPredicate {
                    property: prop,
                    reference: RelationReference::Bound(prev_slot),
                    negated: false,
                    match_all: false,
                });
            }
        }
        c
    };
    match filter {
        EngineObjectFilter::Clause(c) => EngineObjectFilter::Clause(rewrite_clause(c)),
        EngineObjectFilter::Either(a, b) => {
            EngineObjectFilter::Either(rewrite_clause(a), rewrite_clause(b))
        }
        EngineObjectFilter::AnyOf { mut clauses, len } => {
            for c in clauses.iter_mut().take(usize::from(len).min(4)) {
                *c = rewrite_clause(*c);
            }
            EngineObjectFilter::AnyOf { clauses, len }
        }
    }
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_exile_until_reveal(
    actor: v2::PlayerRef,
    stop_filter: &v2::ObjectFilter,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    reject_modifiers(modifiers, "v2:exile-until-reveal-with-modifiers")?;
    if except.is_some() {
        return Err(LoweringError::Unsupported(
            "v2:exile-until-reveal-with-except",
        ));
    }
    if let Some(dest) = to
        && dest.zone != v2::ZoneKind::Exile
    {
        return Err(LoweringError::Unsupported(
            "v2:exile-until-reveal-non-exile-dest",
        ));
    }

    effect::register_filter_player_targets(stop_filter, acc, ctx)?;
    let ef = filter::lower_object_filter(stop_filter, ctx)?;
    let eff_count = match (count, subject) {
        (Some(c), v2::SubjectRef::Player(p))
            if *p == actor
                || (*p == v2::PlayerRef::ThatPlayer
                    && matches!(
                        actor,
                        v2::PlayerRef::ItsController
                            | v2::PlayerRef::ThatObjectController
                            | v2::PlayerRef::TargetPlayer
                            | v2::PlayerRef::TargetOpponent
                    )) =>
        {
            Some(c)
        }
        (None, v2::SubjectRef::Player(p))
            if *p == actor
                || (*p == v2::PlayerRef::ThatPlayer
                    && matches!(
                        actor,
                        v2::PlayerRef::ItsController
                            | v2::PlayerRef::ThatObjectController
                            | v2::PlayerRef::TargetPlayer
                            | v2::PlayerRef::TargetOpponent
                    )) =>
        {
            None
        }
        (Some(c), v2::SubjectRef::Counted { filter, .. })
            if is_plain_generic_card_filter(filter) =>
        {
            Some(c)
        }
        (None, v2::SubjectRef::Counted { filter, count: c })
            if is_plain_generic_card_filter(filter) =>
        {
            Some(c)
        }
        (c_opt, v2::SubjectRef::Group(filter))
            if is_plain_generic_card_filter(filter)
                || is_plain_generic_library_card_filter(filter) =>
        {
            c_opt
        }
        (c_opt, v2::SubjectRef::TopCardOf(zone_ref)) if zone_ref.zone == v2::ZoneKind::Library => {
            c_opt
        }
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:exile-until-reveal-unsupported-subject",
            ));
        }
    };
    let match_count = match eff_count {
        None => EngineValueExpr::literal(1),
        Some(cs) if cs.up_to || cs.any_number => {
            return Err(LoweringError::Unsupported(
                "v2:exile-until-reveal-variable-bounds",
            ));
        }
        Some(cs) => {
            effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
            value::lower_value_expr(&cs.count, ctx)?
        }
    };

    let effective_from: &[v2::ZoneRef] = if !from.is_empty() {
        from
    } else if let v2::SubjectRef::Group(filter) = subject
        && !filter.zones.is_empty()
    {
        &filter.zones
    } else {
        &[]
    };
    let lib_zone = if let Some(zone_ref) = effective_from.first() {
        if effective_from.len() > 1 || zone_ref.zone != v2::ZoneKind::Library {
            return Err(LoweringError::Unsupported(
                "v2:exile-until-reveal-non-library-zone",
            ));
        }
        atoms::lower_zone_ref(*zone_ref, acc, ctx)?
    } else {
        let players = atoms::lower_player_ref(actor, acc, ctx)?;
        QueryZone::Library(Box::new(players))
    };

    let source = ObjectQuery::ZoneScan {
        zone: lib_zone,
        filter: Box::new(EngineObjectFilter::any()),
        slice: QuerySlice::UntilMatch {
            filter: Box::new(ef),
            count: Box::new(match_count),
            include_non_matches: true,
            max_cards: None,
        },
    };
    let scanned_slot = ctx.alloc_binding()?;
    let scan_dest = if matches!(
        to,
        Some(v2::ZoneDest {
            zone: v2::ZoneKind::Exile,
            ..
        })
    ) {
        EngineZoneDest::Exile {
            face_down: false,
            viewer: None,
            link_to_source: ctx.link_exiles_to_source,
            delayed_return: None,
            link_group: None,
        }
    } else {
        EngineZoneDest::RevealOnly
    };
    let scan_in_exile = matches!(scan_dest, EngineZoneDest::Exile { .. });
    let mut exile_spec = ZoneOpSpec::move_all(source, scan_dest);
    exile_spec.bind_moved = Some(scanned_slot);
    acc.push(Instruction::ZoneOp(Box::new(exile_spec)));

    let matched_filter = if let Some(prev_slot) = ctx.last_moved_binding {
        rebind_last_moved_filter_to_slot(ef, prev_slot)
    } else {
        ef
    };
    let matched_slot = ctx.alloc_binding()?;
    let matched_ok = ctx.alloc_binding()?;
    let mut matched_spec = ZoneOpSpec::move_all(
        ObjectQuery::BoundFiltered {
            binding: scanned_slot,
            filter: Box::new(matched_filter),
        },
        EngineZoneDest::None,
    );
    matched_spec.bind_moved = Some(matched_slot);
    matched_spec.bind_succeeded = Some(matched_ok);
    acc.push(Instruction::ZoneOp(Box::new(matched_spec)));

    let rest_slot = ctx.alloc_binding()?;
    let mut rest_spec = ZoneOpSpec::move_all(
        ObjectQuery::difference(
            ObjectQuery::Bound(scanned_slot),
            ObjectQuery::Bound(matched_slot),
        ),
        EngineZoneDest::None,
    );
    rest_spec.bind_moved = Some(rest_slot);
    acc.push(Instruction::ZoneOp(Box::new(rest_spec)));

    ctx.last_moved_binding = Some(matched_slot);
    if !scan_in_exile {
        ctx.last_reveal_binding = Some(matched_slot);
        ctx.last_look_or_reveal_binding = Some(matched_slot);
    }
    ctx.last_scanned_binding = Some(scanned_slot);
    ctx.last_scanned_in_exile = scan_in_exile;
    ctx.last_unchosen_binding = Some(rest_slot);
    ctx.last_succeeded_binding = Some(matched_ok);
    Ok(())
}

struct BuiltZoneSource {
    source: ObjectQuery,
    selection: ZoneSelection,
    prior_source_binding: Option<BindingId>,
    is_one_of_them: bool,
    max_total_power: Option<Box<EngineValueExpr>>,
}

fn subject_has_hidden_zone(subject: &v2::SubjectRef) -> bool {
    match subject {
        v2::SubjectRef::Counted { filter, .. }
        | v2::SubjectRef::Group(filter)
        | v2::SubjectRef::Each(filter)
        | v2::SubjectRef::All(filter) => filter.zones.iter().any(|z| {
            matches!(
                z.zone,
                v2::ZoneKind::OutsideTheGame | v2::ZoneKind::Hand | v2::ZoneKind::Library
            )
        }),
        v2::SubjectRef::CompoundChoice { items, .. } | v2::SubjectRef::Compound(items) => {
            items.iter().any(subject_has_hidden_zone)
        }
        _ => false,
    }
}

fn is_hidden_zone_source(from: &[v2::ZoneRef], subject: &v2::SubjectRef) -> bool {
    from.iter().any(|z| {
        matches!(
            z.zone,
            v2::ZoneKind::OutsideTheGame | v2::ZoneKind::Hand | v2::ZoneKind::Library
        )
    }) || subject_has_hidden_zone(subject)
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn build_source_and_selection(
    actor: v2::PlayerRef,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    except: Option<&v2::SubjectRef>,
    count: Option<&v2::CountSpec>,
    hidden_prompt: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<BuiltZoneSource> {
    if subject_has_in_chosen_pile(subject) && count.is_none() {
        let query = build_source_query(subject, from, except, acc, ctx)?;
        return Ok(BuiltZoneSource {
            source: query,
            selection: ZoneSelection::All,
            prior_source_binding: None,
            is_one_of_them: false,
            max_total_power: None,
        });
    }
    let hidden_prompt = hidden_prompt || is_hidden_zone_source(from, subject);
    if (count.is_none()
        || matches!(
            count,
            Some(v2::CountSpec {
                count: v2::ValueExpr::Const(1),
                up_to: false,
                any_number: false,
            })
        ))
        && let v2::SubjectRef::CompoundChoice {
            items: parts,
            and_or: true,
        } = subject
        && parts.len() >= 2
        && parts.iter().all(|p| {
            matches!(
                p,
                v2::SubjectRef::Group(_)
                    | v2::SubjectRef::Counted {
                        count: v2::CountSpec {
                            count: v2::ValueExpr::Const(1),
                            ..
                        },
                        ..
                    }
            )
        })
    {
        let part_filters: Vec<&v2::ObjectFilter> = parts
            .iter()
            .map(|p| match p {
                v2::SubjectRef::Group(f) | v2::SubjectRef::Counted { filter: f, .. } => f.as_ref(),
                _ => unreachable!(),
            })
            .collect();
        let any_from_prior = part_filters.iter().any(|f| {
            f.predicates
                .iter()
                .any(|p| matches!(p, v2::FilterPredicate::AmongPriorCards))
        });
        let prior_slot = if any_from_prior && from.is_empty() {
            ctx.last_moved_binding
        } else {
            None
        };
        if !any_from_prior || prior_slot.is_some() {
            let chooser = atoms::lower_player_ref(actor, acc, ctx)?;
            let picked_slot = ctx.alloc_binding()?;
            for (idx, raw_f) in part_filters.into_iter().enumerate() {
                let (f_clean, _) = strip_among_prior_cards(raw_f);
                effect::register_filter_player_targets(&f_clean, acc, ctx)?;
                let ef = atoms::lower_object_filter_resolving_attached_target(&f_clean, acc, ctx)?;
                let mut base_q = if let Some(src_slot) = prior_slot {
                    ObjectQuery::BoundFiltered {
                        binding: src_slot,
                        filter: Box::new(ef),
                    }
                } else if !from.is_empty()
                    && !(from.iter().all(|z| z.owner == v2::ZoneOwner::Default)
                        && !f_clean.zones.is_empty())
                {
                    scan_zones_with_filter(from, ef, acc, ctx)?
                } else {
                    lower_group_with_clean_filter(&f_clean, ef, acc, ctx)?
                };
                if let Some(exc) = except {
                    let exc_q = atoms::lower_subject_to_query(exc, acc, ctx)?;
                    base_q = ObjectQuery::difference(base_q, exc_q);
                }
                let query = if idx == 0 {
                    base_q
                } else {
                    ObjectQuery::difference(base_q, ObjectQuery::Bound(picked_slot))
                };
                let part_hidden = hidden_prompt
                    || f_clean.zones.iter().any(|z| {
                        matches!(z.zone, v2::ZoneKind::Hand | v2::ZoneKind::OutsideTheGame)
                    });
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: chooser.clone(),
                    domain: PromptDomain::Objects {
                        query,
                        min: Box::new(EngineValueExpr::literal(0)),
                        max: Box::new(EngineValueExpr::literal(1)),
                        constraint: None,
                        max_total_power: None,
                        min_total_power: None,
                        hidden: part_hidden,
                        append_bindings: idx > 0,
                    },
                    category: ChoiceCategory::Generic,
                    bind_to: picked_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: true,
                    option_branches: Vec::new(),
                })));
            }
            return Ok(BuiltZoneSource {
                source: ObjectQuery::Bound(picked_slot),
                selection: ZoneSelection::All,
                prior_source_binding: prior_slot,
                is_one_of_them: false,
                max_total_power: None,
            });
        }
    }
    if matches!(
        actor,
        v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
    ) && except.is_none()
        && count.is_none()
        && let v2::SubjectRef::TargetObject {
            filter: raw_flt,
            count: tc,
            another,
        } = subject
    {
        if acc.target_set && !matches!(acc.target, BodyTarget::MultiTarget(_)) {
            let promoted_slot = ctx.alloc_binding()?;
            acc.promote_legacy_target_to_multi(promoted_slot)?;
        }
        let mut patched = (**raw_flt).clone();
        if patched.zones.is_empty() && !from.is_empty() {
            patched.zones = from.to_vec();
        }
        for z in &mut patched.zones {
            if matches!(
                z.owner,
                v2::ZoneOwner::ThatPlayer
                    | v2::ZoneOwner::TargetPlayer
                    | v2::ZoneOwner::TargetOpponent
            ) {
                z.owner = v2::ZoneOwner::Any;
            }
        }
        let patched_subj = v2::SubjectRef::TargetObject {
            filter: Box::new(patched),
            count: *tc,
            another: *another,
        };
        let (bt, _) = atoms::lower_subject_to_target(&patched_subj, ctx)?;
        if let Some(SingleTargetKind::Object { zone, mut filter }) =
            SingleTargetKind::from_body_target(&bt)
        {
            if filter.any_clause(|c| {
                matches!(
                    c.controller,
                    ControllerFilter::RelatedPlayer
                        | ControllerFilter::TargetPlayer
                        | ControllerFilter::TargetOpponent
                )
            }) {
                filter = filter.map_clauses(|mut c| {
                    if matches!(
                        c.controller,
                        ControllerFilter::RelatedPlayer
                            | ControllerFilter::TargetPlayer
                            | ControllerFilter::TargetOpponent
                    ) {
                        c.controller = ControllerFilter::Any;
                    }
                    c
                });
            }
            let (min, max) = atoms::lower_target_count_bounds(*tc)?;
            let player_slot = ctx.alloc_binding()?;
            let obj_slot = ctx.alloc_binding()?;
            let opponents_only = actor == v2::PlayerRef::TargetOpponent;
            let p_idx = acc.register_multi_slot(TargetSlotSpec::single(
                SingleTargetKind::Player { opponents_only },
                player_slot,
            ))?;
            let rel = if zone == TargetZone::Battlefield {
                TargetSlotRelation::SameControllerAsSlot(p_idx)
            } else {
                TargetSlotRelation::OwnedByPlayerSlot(p_idx)
            };
            acc.register_multi_slot(
                TargetSlotSpec::new(
                    SingleTargetKind::Object { zone, filter },
                    min,
                    max,
                    obj_slot,
                )
                .with_relation(rel),
            )?;
            ctx.has_object_target = true;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            let owner_zone = match zone {
                TargetZone::Battlefield | TargetZone::BattlefieldOrAnyGraveyard => {
                    QueryZone::BattlefieldControlledBy(Box::new(PlayerSelector::Bound(player_slot)))
                }
                TargetZone::OwnGraveyard
                | TargetZone::AnyGraveyard { .. }
                | TargetZone::RecentlyDiscardedOrFromLibrary => {
                    QueryZone::Graveyard(Box::new(PlayerSelector::Bound(player_slot)))
                }
                TargetZone::Exile { .. } => {
                    QueryZone::ExileOwnedBy(Box::new(PlayerSelector::Bound(player_slot)))
                }
                TargetZone::OwnGraveyardOrExile => {
                    return Err(LoweringError::Unsupported("v2:target:multi-zone-player"));
                }
                TargetZone::Ante => QueryZone::Ante,
                TargetZone::Stack => QueryZone::Stack,
                TargetZone::Hand { .. } => {
                    QueryZone::Hand(Box::new(PlayerSelector::Bound(player_slot)))
                }
            };
            let source = ObjectQuery::Intersect(
                Box::new(ObjectQuery::Bound(obj_slot)),
                Box::new(ObjectQuery::zone(owner_zone, EngineObjectFilter::any())),
            );
            return Ok(BuiltZoneSource {
                source,
                selection: ZoneSelection::All,
                prior_source_binding: None,
                is_one_of_them: false,
                max_total_power: None,
            });
        }
    }
    if let v2::SubjectRef::OneOfThem(val_expr) = subject {
        let multi_obj_union = if let BodyTarget::MultiTarget(spec) = &acc.target {
            let qs: Vec<ObjectQuery> = spec
                .slots
                .iter()
                .filter(|s| {
                    !matches!(
                        s.kind,
                        SingleTargetKind::Player { .. }
                            | spellwake_engine::program::SingleTargetKind::PlayerFiltered(_)
                    )
                })
                .map(|s| ObjectQuery::Bound(s.bind_to))
                .collect();
            if qs.len() >= 2
                && ctx
                    .last_moved_binding
                    .is_none_or(|b| spec.slots.iter().any(|s| s.bind_to == b))
            {
                Some(ObjectQuery::Union(qs))
            } else {
                None
            }
        } else {
            None
        };
        let mut source = if let Some(u) = multi_obj_union {
            u
        } else if let Some(src_slot) = ctx.resolve_one_of_them_binding() {
            ObjectQuery::Bound(src_slot)
        } else if let Some(src_slot) = ctx.last_moved_binding {
            ObjectQuery::Bound(src_slot)
        } else if acc.target_set && atoms::target_is_object_like(&acc.target) {
            ObjectQuery::Targets
        } else if ctx.in_trigger && ctx.trigger_has_object_subject {
            ObjectQuery::TriggerSubject
        } else if ctx.link_exiles_to_source {
            ObjectQuery::LinkedExile { group: None }
        } else if let Some(flt) = ctx.intervening_if_object_filter {
            ObjectQuery::ZoneScan {
                zone: QueryZone::Battlefield,
                filter: Box::new(flt),
                slice: QuerySlice::All,
            }
        } else {
            return Err(LoweringError::Unsupported("v2:subject:one-of-them"));
        };
        if let Some(exc) = except {
            let exc_q = atoms::lower_subject_to_query(exc, acc, ctx)?;
            source = ObjectQuery::difference(source, exc_q);
        }
        let (min, max) = match count {
            Some(cs) => lower_count_bounds(cs, acc, ctx)?,
            None => {
                effect::register_value_expr_player_targets(val_expr, acc, ctx)?;
                let amt = value::lower_value_expr(val_expr, ctx)?;
                (amt.clone(), amt)
            }
        };
        let chooser = atoms::lower_player_ref(actor, acc, ctx)?;
        return Ok(BuiltZoneSource {
            source,
            selection: ZoneSelection::Prompt {
                chooser,
                min: Box::new(min),
                max: Box::new(max),
                constraint: None,
                category: ChoiceCategory::Generic,
                hidden: hidden_prompt,
            },
            prior_source_binding: None,
            is_one_of_them: true,
            max_total_power: None,
        });
    }

    let eff_count = match (count, subject) {
        (Some(c), _) => Some(c),
        (None, v2::SubjectRef::Counted { count: c, .. }) => Some(c),
        _ => None,
    };

    if let v2::SubjectRef::Counted { filter: f, .. }
    | v2::SubjectRef::Each(f)
    | v2::SubjectRef::All(f)
    | v2::SubjectRef::Group(f) = subject
    {
        let (f1, chosen_player) = strip_of_chosen_player(f);
        let (f2, among_prior) = strip_among_prior_cards(&f1);
        let single_hand_chosen_from = from.len() == 1
            && from[0].zone == v2::ZoneKind::Hand
            && f2.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ChosenThisWay)
                )
            });
        let has_exiled_this_way = f2.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::ExiledThisWay)
            )
        });
        let (f3, prior_action_bound) = strip_prior_action_for_binding(
            &f2,
            (ctx.last_moved_binding.is_some()
                || (has_exiled_this_way && ctx.last_exiled_pool_binding.is_some()))
                && (from.is_empty() || single_hand_chosen_from),
        );
        if prior_action_bound
            && let Some(cp) = chosen_player
            && !ctx.chosen_target_slots.is_empty()
        {
            let matched = ctx
                .chosen_target_slots
                .iter()
                .rev()
                .find(|(slot_chooser, _)| {
                    *slot_chooser == cp
                        || matches!(
                            (slot_chooser, cp),
                            (
                                v2::PlayerRef::ThatPlayer,
                                v2::PlayerRef::AnyOpponent
                                    | v2::PlayerRef::TargetOpponent
                                    | v2::PlayerRef::EachOpponent
                            )
                        )
                })
                .map(|(_, slot)| *slot);
            if let Some(slot_id) = matched {
                return Ok(BuiltZoneSource {
                    source: ObjectQuery::Bound(slot_id),
                    selection: ZoneSelection::All,
                    prior_source_binding: None,
                    is_one_of_them: false,
                    max_total_power: None,
                });
            }
        }
        if let Some(revealed_by) = f3.predicates.iter().find_map(|p| match p {
            v2::FilterPredicate::RevealedBy(pr) => Some(*pr),
            _ => None,
        }) {
            if eff_count.is_some()
                || except.is_some()
                || chosen_player.is_some()
                || f3.flags.contains(v2::FilterFlags::AT_RANDOM)
            {
                return Err(LoweringError::Unsupported("v2:stage4c:filter:pred"));
            }
            let mut stripped = f3.clone();
            stripped
                .predicates
                .retain(|p| !matches!(p, v2::FilterPredicate::RevealedBy(_)));
            stripped.zones.clear();
            let ef = atoms::lower_object_filter_resolving_attached_target(&stripped, acc, ctx)?;
            let ps = atoms::lower_player_ref(revealed_by, acc, ctx)?;
            let base_q = ObjectQuery::RevealedByPlayer(Box::new(ps));
            let source = if ef == EngineObjectFilter::any() {
                base_q
            } else {
                ObjectQuery::filtered(base_q, ef)
            };
            return Ok(BuiltZoneSource {
                source,
                selection: ZoneSelection::All,
                prior_source_binding: None,
                is_one_of_them: false,
                max_total_power: None,
            });
        }
        let (f4, not_chosen_prior) = strip_not_chosen_this_way(&f3);
        let (mut f_clean, is_random) = strip_at_random(&f4);
        let from_prior = among_prior || prior_action_bound;
        let constraint = selection_constraint_from_filter(&f_clean);
        let singular_extremum_group = matches!(subject, v2::SubjectRef::Group(_))
            && eff_count.is_none()
            && !is_random
            && f_clean.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::GreatestStat { .. }
                        | v2::FilterPredicate::LeastStat { .. }
                )
            });
        let singular_outside_the_game = matches!(subject, v2::SubjectRef::Group(_))
            && eff_count.is_none()
            && !is_random
            && (from.iter().any(|z| z.zone == v2::ZoneKind::OutsideTheGame)
                || f_clean
                    .zones
                    .iter()
                    .any(|z| z.zone == v2::ZoneKind::OutsideTheGame));
        let singular_hand_card = matches!(subject, v2::SubjectRef::Group(_))
            && eff_count.is_none()
            && !is_random
            && f_clean.any_card
            && !f_clean.zones.is_empty()
            && f_clean
                .zones
                .iter()
                .all(|z| matches!(z.zone, v2::ZoneKind::Hand | v2::ZoneKind::Graveyard));

        if let v2::SubjectRef::Counted {
            filter: f_raw,
            count,
        } = subject
            && count.up_to
            && !count.any_number
            && value::lower_value_const(&count.count) == Some(1)
            && f_raw.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::SharesPropertyWith {
                        property: v2::SharedProperty::CardType,
                        reference,
                        negated: true,
                    } if matches!(reference.as_ref(), v2::SubjectRef::Each(_))
                )
            })
        {
            let mut f_base = f_raw.as_ref().clone();
            f_base.predicates.retain(|p| {
                !matches!(
                    p,
                    v2::FilterPredicate::SharesPropertyWith {
                        property: v2::SharedProperty::CardType,
                        reference,
                        negated: true,
                    } if matches!(reference.as_ref(), v2::SubjectRef::Each(_))
                )
            });
            let src_zone = if !f_base.zones.is_empty() {
                if f_base.zones.len() != 1 {
                    return Err(LoweringError::Unsupported("v2:zone-op-multi-zone"));
                }
                atoms::lower_zone_ref(f_base.zones[0], acc, ctx)?
            } else if from.len() == 1 {
                atoms::lower_zone_ref(from[0], acc, ctx)?
            } else {
                return Err(LoweringError::Unsupported("v2:zone-op-multi-zone"));
            };
            f_base.zones.clear();
            effect::register_filter_player_targets(&f_base, acc, ctx)?;
            let base_ef = atoms::lower_object_filter_resolving_attached_target(&f_base, acc, ctx)?;
            let chooser = atoms::lower_player_ref(actor, acc, ctx)?;
            let exile_slot = ctx.alloc_binding()?;
            let card_type_masks = [
                spellwake_engine::program::CardTypeMask::ARTIFACT,
                spellwake_engine::program::CardTypeMask::BATTLE,
                spellwake_engine::program::CardTypeMask::CREATURE,
                spellwake_engine::program::CardTypeMask::ENCHANTMENT,
                spellwake_engine::program::CardTypeMask::INSTANT,
                spellwake_engine::program::CardTypeMask::KINDRED,
                spellwake_engine::program::CardTypeMask::LAND,
                spellwake_engine::program::CardTypeMask::PLANESWALKER,
                spellwake_engine::program::CardTypeMask::SORCERY,
            ];
            for (idx, mask) in card_type_masks.into_iter().enumerate() {
                let type_filter = EngineObjectFilter::any_types(mask);
                let base_q = if base_ef == EngineObjectFilter::any() {
                    ObjectQuery::zone(src_zone.clone(), type_filter)
                } else {
                    ObjectQuery::filtered(ObjectQuery::zone(src_zone.clone(), base_ef), type_filter)
                };
                let query = if idx == 0 {
                    base_q
                } else {
                    ObjectQuery::difference(base_q, ObjectQuery::Bound(exile_slot))
                };
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: chooser.clone(),
                    domain: PromptDomain::Objects {
                        query,
                        min: Box::new(EngineValueExpr::literal(0)),
                        max: Box::new(EngineValueExpr::literal(1)),
                        constraint: None,
                        max_total_power: None,
                        min_total_power: None,
                        hidden: hidden_prompt,
                        append_bindings: idx > 0,
                    },
                    category: ChoiceCategory::Generic,
                    bind_to: exile_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: true,
                    option_branches: Vec::new(),
                })));
            }
            return Ok(BuiltZoneSource {
                source: ObjectQuery::Bound(exile_slot),
                selection: ZoneSelection::All,
                prior_source_binding: None,
                is_one_of_them: false,
                max_total_power: None,
            });
        }

        if chosen_player.is_some()
            || from_prior
            || not_chosen_prior
            || is_random
            || singular_extremum_group
            || singular_outside_the_game
            || singular_hand_card
            || matches!(subject, v2::SubjectRef::Counted { .. })
            || (eff_count.is_some() && constraint.is_some())
        {
            if from_prior && not_chosen_prior {
                return Err(LoweringError::Unsupported(
                    "v2:filter:pred:prior-action-kind",
                ));
            }
            let will_prompt = (eff_count.is_some() && !is_random)
                || (eff_count.is_none()
                    && !is_random
                    && (chosen_player.is_some()
                        || singular_extremum_group
                        || singular_outside_the_game
                        || singular_hand_card
                        || (from_prior && matches!(subject, v2::SubjectRef::Group(_)))));
            let mut max_total_power: Option<Box<EngineValueExpr>> = None;
            if will_prompt {
                match constraint {
                    Some(SelectionConstraint::DistinctNames) => {
                        f_clean.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
                    }
                    Some(SelectionConstraint::DistinctPowers) => {
                        f_clean.flags.0 &= !v2::FilterFlags::DIFFERENT_POWERS.0;
                    }
                    Some(SelectionConstraint::DistinctManaValues) => {
                        f_clean
                            .predicates
                            .retain(|p| !is_distinct_mana_values_pred(p));
                    }
                    Some(SelectionConstraint::DistinctCardTypes) => {
                        f_clean
                            .predicates
                            .retain(|p| !is_distinct_card_types_pred(p));
                    }
                    Some(SelectionConstraint::MinDistinctCardTypes(_)) => {
                        f_clean
                            .stat_bounds
                            .retain(|b| !is_min_distinct_card_types_bound(b));
                    }
                    Some(SelectionConstraint::MaxTotalManaValue(_)) => {
                        f_clean
                            .stat_bounds
                            .retain(|b| !is_max_total_mana_value_bound(b));
                    }
                    _ => {}
                }
                if let Some((cmp_op, bound_val)) =
                    effect::extract_max_total_power_bound(&mut f_clean.stat_bounds)
                {
                    effect::register_value_expr_player_targets(&bound_val, acc, ctx)?;
                    let lowered = value::lower_value_expr(&bound_val, ctx)?;
                    let adjusted = match cmp_op {
                        ast::CompareOp::Le => lowered,
                        ast::CompareOp::Lt => match value::lower_value_const(&bound_val) {
                            Some(n) => EngineValueExpr::literal(i64::from(n.saturating_sub(1))),
                            None => EngineValueExpr::Sub(
                                Box::new(lowered),
                                Box::new(EngineValueExpr::literal(1)),
                            ),
                        },
                        _ => {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:dynamic-power-bound",
                            ));
                        }
                    };
                    max_total_power = Some(Box::new(adjusted));
                }
            }
            effect::register_filter_player_targets(&f_clean, acc, ctx)?;
            let ef = atoms::lower_object_filter_resolving_attached_target(&f_clean, acc, ctx)?;
            let moved_was_bf_sacrifice_or_destroy = ctx.last_moved_binding.is_some_and(|b| {
                acc.instructions.iter().rev().any(|ins| {
                    matches!(
                        ins,
                        Instruction::ZoneOp(spec)
                            if spec.bind_moved == Some(b)
                                && matches!(
                                    spec.destination,
                                    EngineZoneDest::Graveyard {
                                        semantics: GraveyardSemantics::Sacrifice
                                            | GraveyardSemantics::Destroy { .. }
                                    }
                                )
                    )
                })
            });
            let prior_source_binding = if from_prior && f_clean.zones.is_empty() {
                if f.flags.contains(v2::FilterFlags::EXCLUDE_SELF)
                    && ctx.last_unchosen_binding.is_some()
                {
                    ctx.last_unchosen_binding
                } else if has_exiled_this_way && ctx.last_exiled_pool_binding.is_some() {
                    ctx.last_exiled_pool_binding
                } else if has_exiled_this_way
                    && ctx.last_scanned_in_exile
                    && ctx.last_scanned_binding.is_some()
                {
                    ctx.last_scanned_binding
                } else if among_prior
                    && moved_was_bf_sacrifice_or_destroy
                    && ctx.last_look_or_reveal_binding.is_some()
                {
                    ctx.last_look_or_reveal_binding
                } else {
                    ctx.last_moved_binding
                }
            } else {
                None
            };
            let prior_source_fallback =
                if from_prior && f_clean.zones.is_empty() && prior_source_binding.is_none() {
                    let resolved = if ctx.inside_as_you_cascade {
                        Some(ObjectQuery::LastMoved)
                    } else {
                        effect::resolve_prior_objects_fallback(acc, ctx)
                    };
                    Some(resolved.ok_or(LoweringError::Unsupported(
                        "v2:filter:pred:among-prior-cards",
                    ))?)
                } else {
                    None
                };
            let mut source = if let Some(prior_q) = prior_source_fallback {
                if ef == EngineObjectFilter::any() {
                    prior_q
                } else {
                    ObjectQuery::Filtered {
                        source: Box::new(prior_q),
                        filter: Box::new(ef),
                    }
                }
            } else if let Some(src_slot) = prior_source_binding {
                let multi_union = if let BodyTarget::MultiTarget(spec) = &acc.target {
                    let qs: Vec<ObjectQuery> =
                        spec.slots
                            .iter()
                            .filter(|s| {
                                !matches!(
                                s.kind,
                                SingleTargetKind::Player { .. }
                                    | spellwake_engine::program::SingleTargetKind::PlayerFiltered(_)
                            )
                            })
                            .map(|s| ObjectQuery::Bound(s.bind_to))
                            .collect();
                    if qs.len() >= 2 && spec.slots.iter().any(|s| s.bind_to == src_slot) {
                        Some(ObjectQuery::Filtered {
                            source: Box::new(ObjectQuery::Union(qs)),
                            filter: Box::new(ef),
                        })
                    } else {
                        None
                    }
                } else {
                    None
                };
                multi_union.unwrap_or_else(|| ObjectQuery::BoundFiltered {
                    binding: src_slot,
                    filter: Box::new(ef),
                })
            } else if not_chosen_prior {
                if let Some(unchosen_slot) = ctx.last_unchosen_binding {
                    ObjectQuery::BoundFiltered {
                        binding: unchosen_slot,
                        filter: Box::new(ef),
                    }
                } else if let Some(chosen_slot) = ctx.last_moved_binding {
                    let base_q = if !from.is_empty()
                        && !(from.iter().all(|z| z.owner == v2::ZoneOwner::Default)
                            && !f_clean.zones.is_empty())
                    {
                        scan_zones_with_filter(from, ef, acc, ctx)?
                    } else {
                        lower_group_with_clean_filter(&f_clean, ef, acc, ctx)?
                    };
                    ObjectQuery::difference(base_q, ObjectQuery::Bound(chosen_slot))
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:filter:pred:prior-action-kind",
                    ));
                }
            } else if !from.is_empty() {
                scan_zones_with_filter(from, ef, acc, ctx)?
            } else {
                lower_group_with_clean_filter(&f_clean, ef, acc, ctx)?
            };
            if let Some(exc) = except {
                let exc_q = atoms::lower_subject_to_query(exc, acc, ctx)?;
                source = ObjectQuery::difference(source, exc_q);
            }

            let actor_sel = atoms::lower_player_ref(actor, acc, ctx)?;
            let chooser = resolve_choice_player(actor, chosen_player, &actor_sel, acc, ctx)?;

            let selection = if let Some(cs) = eff_count {
                if is_random {
                    if cs.up_to || cs.any_number {
                        return Err(LoweringError::Unsupported("v2:zone-op-random-up-to"));
                    }
                    effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
                    let amt = value::lower_value_expr(&cs.count, ctx)?;
                    ZoneSelection::Random {
                        count: Box::new(amt),
                        chooser,
                    }
                } else {
                    let (mut min, mut max) = lower_count_bounds(cs, acc, ctx)?;
                    if matches!(constraint, Some(SelectionConstraint::DistinctCardTypes))
                        && cs.up_to
                        && !cs.any_number
                        && cs.count == v2::ValueExpr::Const(1)
                    {
                        min = EngineValueExpr::literal(0);
                        max = EngineValueExpr::literal(9);
                    } else if matches!(
                        constraint,
                        Some(SelectionConstraint::MinDistinctCardTypes(_))
                    ) && cs.any_number
                    {
                        min = EngineValueExpr::literal(1);
                    }
                    ZoneSelection::Prompt {
                        chooser,
                        min: Box::new(min),
                        max: Box::new(max),
                        constraint,
                        category: ChoiceCategory::Generic,
                        hidden: hidden_prompt,
                    }
                }
            } else if is_random {
                ZoneSelection::Random {
                    count: Box::new(EngineValueExpr::literal(1)),
                    chooser,
                }
            } else if chosen_player.is_some()
                || singular_extremum_group
                || singular_outside_the_game
                || singular_hand_card
                || (from_prior && matches!(subject, v2::SubjectRef::Group(_)))
            {
                ZoneSelection::Prompt {
                    chooser,
                    min: Box::new(EngineValueExpr::literal(1)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint,
                    category: ChoiceCategory::Generic,
                    hidden: hidden_prompt,
                }
            } else {
                ZoneSelection::All
            };

            return Ok(BuiltZoneSource {
                source,
                selection,
                prior_source_binding,
                is_one_of_them: false,
                max_total_power,
            });
        }
    }

    // CR 601.2c / 608.2b: For targeted ZoneOps (`Return up to two target creature cards...`),
    // cardinality belongs on the cast-time target slot, never a redundant resolution-time prompt.
    if let v2::SubjectRef::TargetObject {
        filter,
        count: t_count,
        another,
    } = subject
    {
        let upgraded_target = if *t_count == v2::TargetCount::Exact(1)
            && let Some(cs) = eff_count
            && let Some(tc) = count_spec_to_target_count(cs)
        {
            Some(v2::SubjectRef::TargetObject {
                filter: filter.clone(),
                count: tc,
                another: *another,
            })
        } else {
            None
        };
        let eff_subj = upgraded_target.as_ref().unwrap_or(subject);
        let source = build_source_query(eff_subj, from, except, acc, ctx)?;
        return Ok(BuiltZoneSource {
            source,
            selection: ZoneSelection::All,
            prior_source_binding: None,
            is_one_of_them: false,
            max_total_power: None,
        });
    }

    // CR 608.2c-d: Spells like Wash Out ("of the color of your choice") and Extinction
    // ("of the creature type of your choice") carry an implicit resolution choice on the filter.
    if ctx.is_spell_body
        && let v2::SubjectRef::All(f)
        | v2::SubjectRef::Each(f)
        | v2::SubjectRef::Group(f)
        | v2::SubjectRef::Counted { filter: f, .. } = subject
    {
        if f.predicates.contains(&v2::FilterPredicate::OfChosenColor)
            && ctx.bindings.last_chosen_color.is_none()
        {
            let bind_to = ctx.alloc_binding()?;
            ctx.bindings.last_chosen_color = Some(bind_to);
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::color(),
                category: ChoiceCategory::Generic,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
        }
        if f.predicates
            .contains(&v2::FilterPredicate::OfChosenCreatureType)
            && !ctx.has_chosen_creature_type_in_body
            && !acc.instructions.iter().any(|i| {
                matches!(
                    i,
                    Instruction::PromptChoice(p)
                        if matches!(
                            p.domain,
                            PromptDomain::Subtype {
                                kind: spellwake_engine::toolbox::SubtypeChoiceKind::Creature,
                                ..
                            }
                        )
                )
            })
        {
            ctx.has_chosen_creature_type_in_body = true;
            let bind_to = ctx.alloc_binding()?;
            let slot = spellwake_engine::program::CreatureTypeSlot::new(
                super::mutation::next_free_creature_type_slot_ordinal(acc),
            );
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::Subtype {
                    kind: spellwake_engine::toolbox::SubtypeChoiceKind::Creature,
                    excluding: std::collections::BTreeSet::new(),
                    legacy_slot: Some(slot),
                },
                category: ChoiceCategory::Generic,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
        }
    }

    let source = build_source_query(subject, from, except, acc, ctx)?;

    let Some(cs) = eff_count else {
        let selection = if is_singular_compound_hand_or_object_choice(subject) {
            let chooser = atoms::lower_player_ref(actor, acc, ctx)?;
            ZoneSelection::Prompt {
                chooser,
                min: Box::new(EngineValueExpr::literal(1)),
                max: Box::new(EngineValueExpr::literal(1)),
                constraint: None,
                category: ChoiceCategory::Generic,
                hidden: hidden_prompt,
            }
        } else {
            ZoneSelection::All
        };
        return Ok(BuiltZoneSource {
            source,
            selection,
            prior_source_binding: None,
            is_one_of_them: false,
            max_total_power: None,
        });
    };

    let constraint = match subject {
        v2::SubjectRef::Counted { filter: f, .. }
        | v2::SubjectRef::Each(f)
        | v2::SubjectRef::All(f)
        | v2::SubjectRef::Group(f) => selection_constraint_from_filter(f),
        _ => None,
    };
    let chooser = atoms::lower_player_ref(actor, acc, ctx)?;
    let (min, max) = lower_count_bounds(cs, acc, ctx)?;
    Ok(BuiltZoneSource {
        source,
        selection: ZoneSelection::Prompt {
            chooser,
            min: Box::new(min),
            max: Box::new(max),
            constraint,
            category: ChoiceCategory::Generic,
            hidden: hidden_prompt,
        },
        prior_source_binding: None,
        is_one_of_them: false,
        max_total_power: None,
    })
}

fn emit_zone_op_with_prior(
    built: BuiltZoneSource,
    destination: EngineZoneDest,
    shuffle_library: Option<PlayerSelector>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let Some(src_slot) = built.prior_source_binding else {
        emit_zone_op(
            built.source,
            built.selection,
            destination,
            shuffle_library,
            acc,
            ctx,
        )?;
        if built.is_one_of_them
            && let (Some(moved_id), Some(unchosen_id)) =
                (ctx.last_moved_binding, ctx.last_unchosen_binding)
        {
            ctx.one_of_them_pool = Some((moved_id, unchosen_id));
        }
        return Ok(());
    };

    match built.selection {
        ZoneSelection::Prompt {
            chooser,
            min,
            max,
            constraint,
            category,
            hidden,
        } => {
            let chosen_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser,
                domain: PromptDomain::Objects {
                    query: built.source,
                    min,
                    max,
                    constraint,
                    max_total_power: built.max_total_power,
                    min_total_power: None,
                    hidden,
                    append_bindings: false,
                },
                category,
                bind_to: chosen_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));

            let dest_zone = engine_dest_zone_kind(&destination);
            let is_reveal_only = matches!(destination, EngineZoneDest::RevealOnly);
            let is_look_or_reveal = matches!(
                destination,
                EngineZoneDest::RevealOnly | EngineZoneDest::LookOnly { .. }
            );
            let moved_id = ctx.alloc_binding()?;
            let ok_id = ctx.alloc_binding()?;
            let mut move_spec = ZoneOpSpec::move_all(ObjectQuery::Bound(chosen_slot), destination);
            move_spec.bind_moved = Some(moved_id);
            move_spec.bind_succeeded = Some(ok_id);
            move_spec.shuffle_library = shuffle_library;
            acc.push(Instruction::ZoneOp(Box::new(move_spec)));

            let rest_slot = ctx.alloc_binding()?;
            let mut rest_spec = ZoneOpSpec::move_all(
                ObjectQuery::difference(
                    ObjectQuery::Bound(src_slot),
                    ObjectQuery::Bound(chosen_slot),
                ),
                EngineZoneDest::None,
            );
            rest_spec.bind_moved = Some(rest_slot);
            acc.push(Instruction::ZoneOp(Box::new(rest_spec)));

            ctx.last_moved_binding = Some(moved_id);
            ctx.last_scanned_in_exile = false;
            if is_reveal_only {
                ctx.last_reveal_binding = Some(moved_id);
            }
            if is_look_or_reveal {
                ctx.last_look_or_reveal_binding = Some(moved_id);
            }
            ctx.last_succeeded_binding = Some(ok_id);
            ctx.last_unchosen_binding = Some(rest_slot);
            if let Some(zk) = dest_zone {
                if zk == v2::ZoneKind::Hand {
                    ctx.last_put_into_hand_binding = Some(moved_id);
                }
                ctx.record_zone_move(zk, moved_id);
                ctx.last_zone_put = Some((
                    zk,
                    crate::v2_lowering::ctx::ZonePutTracker::BoundBool(ok_id),
                ));
            }
            Ok(())
        }
        ZoneSelection::All => {
            let matched_slot = ctx.alloc_binding()?;
            let mut snap_spec = ZoneOpSpec::move_all(built.source, EngineZoneDest::None);
            snap_spec.bind_moved = Some(matched_slot);
            acc.push(Instruction::ZoneOp(Box::new(snap_spec)));

            let dest_zone = engine_dest_zone_kind(&destination);
            let is_reveal_only = matches!(destination, EngineZoneDest::RevealOnly);
            let is_look_or_reveal = matches!(
                destination,
                EngineZoneDest::RevealOnly | EngineZoneDest::LookOnly { .. }
            );
            let moved_id = ctx.alloc_binding()?;
            let ok_id = ctx.alloc_binding()?;
            let mut move_spec = ZoneOpSpec::move_all(ObjectQuery::Bound(matched_slot), destination);
            move_spec.bind_moved = Some(moved_id);
            move_spec.bind_succeeded = Some(ok_id);
            move_spec.shuffle_library = shuffle_library;
            acc.push(Instruction::ZoneOp(Box::new(move_spec)));

            let rest_slot = ctx.alloc_binding()?;
            let mut rest_spec = ZoneOpSpec::move_all(
                ObjectQuery::difference(
                    ObjectQuery::Bound(src_slot),
                    ObjectQuery::Bound(matched_slot),
                ),
                EngineZoneDest::None,
            );
            rest_spec.bind_moved = Some(rest_slot);
            acc.push(Instruction::ZoneOp(Box::new(rest_spec)));

            ctx.last_moved_binding = Some(moved_id);
            ctx.last_scanned_in_exile = false;
            if is_reveal_only {
                ctx.last_reveal_binding = Some(moved_id);
            }
            if is_look_or_reveal {
                ctx.last_look_or_reveal_binding = Some(moved_id);
            }
            ctx.last_succeeded_binding = Some(ok_id);
            ctx.last_unchosen_binding = Some(rest_slot);
            if let Some(zk) = dest_zone {
                if zk == v2::ZoneKind::Hand {
                    ctx.last_put_into_hand_binding = Some(moved_id);
                }
                ctx.record_zone_move(zk, moved_id);
                ctx.last_zone_put = Some((
                    zk,
                    crate::v2_lowering::ctx::ZonePutTracker::BoundBool(ok_id),
                ));
            }
            Ok(())
        }
        ZoneSelection::Random { count, chooser } => {
            let picked_slot = ctx.alloc_binding()?;
            let mut pick_spec = ZoneOpSpec::simple(
                built.source,
                ZoneSelection::Random { count, chooser },
                EngineZoneDest::None,
            );
            pick_spec.bind_moved = Some(picked_slot);
            acc.push(Instruction::ZoneOp(Box::new(pick_spec)));

            let dest_zone = engine_dest_zone_kind(&destination);
            let is_reveal_only = matches!(destination, EngineZoneDest::RevealOnly);
            let is_look_or_reveal = matches!(
                destination,
                EngineZoneDest::RevealOnly | EngineZoneDest::LookOnly { .. }
            );
            let moved_id = ctx.alloc_binding()?;
            let ok_id = ctx.alloc_binding()?;
            let mut move_spec = ZoneOpSpec::move_all(ObjectQuery::Bound(picked_slot), destination);
            move_spec.bind_moved = Some(moved_id);
            move_spec.bind_succeeded = Some(ok_id);
            move_spec.shuffle_library = shuffle_library;
            acc.push(Instruction::ZoneOp(Box::new(move_spec)));

            let rest_slot = ctx.alloc_binding()?;
            let mut rest_spec = ZoneOpSpec::move_all(
                ObjectQuery::difference(
                    ObjectQuery::Bound(src_slot),
                    ObjectQuery::Bound(picked_slot),
                ),
                EngineZoneDest::None,
            );
            rest_spec.bind_moved = Some(rest_slot);
            acc.push(Instruction::ZoneOp(Box::new(rest_spec)));

            ctx.last_moved_binding = Some(moved_id);
            ctx.last_scanned_in_exile = false;
            if is_reveal_only {
                ctx.last_reveal_binding = Some(moved_id);
            }
            if is_look_or_reveal {
                ctx.last_look_or_reveal_binding = Some(moved_id);
            }
            ctx.last_succeeded_binding = Some(ok_id);
            ctx.last_unchosen_binding = Some(rest_slot);
            if let Some(zk) = dest_zone {
                if zk == v2::ZoneKind::Hand {
                    ctx.last_put_into_hand_binding = Some(moved_id);
                }
                ctx.record_zone_move(zk, moved_id);
                ctx.last_zone_put = Some((
                    zk,
                    crate::v2_lowering::ctx::ZonePutTracker::BoundBool(ok_id),
                ));
            }
            Ok(())
        }
    }
}

fn lower_group_with_clean_filter(
    f: &v2::ObjectFilter,
    ef: EngineObjectFilter,
    acc: &mut BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<ObjectQuery> {
    if f.zones.is_empty() {
        if f.flags.contains(v2::FilterFlags::EXILED_WITH_SELF) {
            return Ok(if ef == EngineObjectFilter::any() {
                ObjectQuery::LinkedExile { group: None }
            } else {
                ObjectQuery::Filtered {
                    source: Box::new(ObjectQuery::LinkedExile { group: None }),
                    filter: Box::new(ef),
                }
            });
        }
        if f.any_spell {
            return Ok(ObjectQuery::zone(QueryZone::Stack, ef));
        }
        if f.flags.contains(v2::FilterFlags::SUSPENDED) {
            return Ok(ObjectQuery::zone(QueryZone::Exile, ef));
        }
        if f.any_card && f.all_types.is_empty() && f.any_types.is_empty() {
            if let Some(binding) = ctx.in_loop_object.or(ctx.last_moved_binding) {
                return Ok(ObjectQuery::BoundFiltered {
                    binding,
                    filter: Box::new(ef),
                });
            }
            if ctx.link_exiles_to_source {
                return Ok(ObjectQuery::Filtered {
                    source: Box::new(ObjectQuery::LinkedExile { group: None }),
                    filter: Box::new(ef),
                });
            }
            if let Some(binding) = ctx.last_unchosen_binding {
                return Ok(ObjectQuery::BoundFiltered {
                    binding,
                    filter: Box::new(ef),
                });
            }
            if ctx.in_trigger && ctx.trigger_has_object_subject {
                let mut trig_ef = ef;
                if let EngineObjectFilter::Clause(ref mut clause) = trig_ef {
                    clause.flags = clause
                        .flags
                        .difference(spellwake_engine::program::ObjectFilterFlags::ALREADY_CHOSEN);
                }
                return Ok(if trig_ef == EngineObjectFilter::any() {
                    ObjectQuery::TriggerSubject
                } else {
                    ObjectQuery::Filtered {
                        source: Box::new(ObjectQuery::TriggerSubject),
                        filter: Box::new(trig_ef),
                    }
                });
            }
            if acc.target_set && atoms::target_is_object_like(&acc.target) {
                return Ok(if ef == EngineObjectFilter::any() {
                    ObjectQuery::Targets
                } else {
                    ObjectQuery::Filtered {
                        source: Box::new(ObjectQuery::Targets),
                        filter: Box::new(ef),
                    }
                });
            }
            if f.flags.contains(v2::FilterFlags::ENCHANTED) {
                return Ok(ObjectQuery::AttachedHost);
            }
            return Err(LoweringError::Unsupported("v2:subject:zoneless-card-group"));
        }
        return Ok(ObjectQuery::zone(QueryZone::Battlefield, ef));
    }
    scan_zones_with_filter(&f.zones, ef, acc, ctx)
}

fn collect_of_chosen_player(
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
                    collect_of_chosen_player(sub, found, conflict);
                    if *conflict {
                        return;
                    }
                }
            }
            _ => {}
        }
    }
}

fn remove_of_chosen_player(f: &mut v2::ObjectFilter) {
    f.predicates.retain(|p| {
        !matches!(
            p,
            v2::FilterPredicate::OfChosenPlayer(_) | v2::FilterPredicate::OfPlayerChoice(_)
        )
    });
    for pred in &mut f.predicates {
        if let v2::FilterPredicate::AnyOf(subs) = pred {
            for sub in subs {
                remove_of_chosen_player(sub);
            }
        }
    }
}

fn filter_has_of_chosen_player(f: &v2::ObjectFilter) -> bool {
    f.predicates.iter().any(|p| match p {
        v2::FilterPredicate::OfChosenPlayer(_) | v2::FilterPredicate::OfPlayerChoice(_) => true,
        v2::FilterPredicate::AnyOf(subs) => subs.iter().any(filter_has_of_chosen_player),
        _ => false,
    })
}

fn strip_of_chosen_player(f: &v2::ObjectFilter) -> (v2::ObjectFilter, Option<v2::PlayerRef>) {
    let mut found: Option<v2::PlayerRef> = None;
    let mut conflict = false;
    collect_of_chosen_player(f, &mut found, &mut conflict);
    if conflict {
        return (f.clone(), None);
    }
    let Some(player) = found else {
        return (f.clone(), None);
    };
    let mut cleaned = f.clone();
    remove_of_chosen_player(&mut cleaned);
    (cleaned, Some(player))
}

fn strip_among_prior_cards(f: &v2::ObjectFilter) -> (v2::ObjectFilter, bool) {
    if f.predicates
        .iter()
        .any(|p| matches!(p, v2::FilterPredicate::AmongPriorCards))
    {
        let mut cleaned = f.clone();
        cleaned
            .predicates
            .retain(|p| !matches!(p, v2::FilterPredicate::AmongPriorCards));
        return (cleaned, true);
    }
    if f.any_card && f.zones.is_empty() {
        let mut cleaned = f.clone();
        let mut lifted = false;
        for sb in &mut cleaned.stat_bounds {
            if let v2::ValueExpr::Count(inner) = &mut *sb.value
                && inner.zones.is_empty()
                && !inner.any_card
                && inner.controller.is_some()
                && inner
                    .predicates
                    .iter()
                    .any(|p| matches!(p, v2::FilterPredicate::AmongPriorCards))
            {
                inner
                    .predicates
                    .retain(|p| !matches!(p, v2::FilterPredicate::AmongPriorCards));
                lifted = true;
            }
        }
        for pred in &mut cleaned.predicates {
            if let v2::FilterPredicate::SharesPropertyWith { reference, .. } = pred
                && let v2::SubjectRef::Group(inner)
                | v2::SubjectRef::Each(inner)
                | v2::SubjectRef::All(inner) = reference.as_mut()
                && inner.zones.is_empty()
                && !inner.any_card
                && inner.controller.is_some()
                && inner
                    .predicates
                    .iter()
                    .any(|p| matches!(p, v2::FilterPredicate::AmongPriorCards))
            {
                inner
                    .predicates
                    .retain(|p| !matches!(p, v2::FilterPredicate::AmongPriorCards));
                lifted = true;
            }
        }
        if lifted {
            return (cleaned, true);
        }
    }
    (f.clone(), false)
}

pub(crate) fn is_bindable_prior_action(kind: v2::PriorActionKind) -> bool {
    matches!(
        kind,
        v2::PriorActionKind::RevealedThisWay
            | v2::PriorActionKind::ExiledThisWay
            | v2::PriorActionKind::LookedAtScryingThisWay
            | v2::PriorActionKind::MilledThisWay
            | v2::PriorActionKind::DiscardedThisWay
            | v2::PriorActionKind::SacrificedThisWay
            | v2::PriorActionKind::ReturnedThisWay
            | v2::PriorActionKind::SearchedThisWay
            | v2::PriorActionKind::ChosenThisWay
            | v2::PriorActionKind::TappedThisWay
    )
}

fn strip_prior_action_for_binding(
    f: &v2::ObjectFilter,
    can_bind_prior: bool,
) -> (v2::ObjectFilter, bool) {
    let single_zone_prior = f.zones.len() == 1
        && ((f.zones[0].zone == v2::ZoneKind::Graveyard
            && f.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::AffectedByPriorAction(
                        v2::PriorActionKind::ReturnedThisWay
                    )
                )
            }))
            || (f.zones[0].zone == v2::ZoneKind::Hand
                && f.predicates.iter().any(|p| {
                    matches!(
                        p,
                        v2::FilterPredicate::AffectedByPriorAction(
                            v2::PriorActionKind::ChosenThisWay
                        )
                    )
                })));
    if !can_bind_prior
        || (!f.zones.is_empty() && !single_zone_prior)
        || !f.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::AffectedByPriorAction(k) if is_bindable_prior_action(*k)
            )
        })
    {
        return (f.clone(), false);
    }
    let mut cleaned = f.clone();
    if single_zone_prior {
        cleaned.zones.clear();
    }
    cleaned.predicates.retain(|p| {
        !matches!(
            p,
            v2::FilterPredicate::AffectedByPriorAction(k) if is_bindable_prior_action(*k)
        )
    });
    (cleaned, true)
}

fn strip_not_chosen_this_way(f: &v2::ObjectFilter) -> (v2::ObjectFilter, bool) {
    if !f.predicates.iter().any(|p| {
        matches!(
            p,
            v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::NotChosenThisWay)
        )
    }) {
        return (f.clone(), false);
    }
    let mut cleaned = f.clone();
    cleaned.predicates.retain(|p| {
        !matches!(
            p,
            v2::FilterPredicate::AffectedByPriorAction(v2::PriorActionKind::NotChosenThisWay)
        )
    });
    (cleaned, true)
}

fn strip_at_random(f: &v2::ObjectFilter) -> (v2::ObjectFilter, bool) {
    if !f.flags.contains(v2::FilterFlags::AT_RANDOM) {
        return (f.clone(), false);
    }
    let mut cleaned = f.clone();
    cleaned.flags = v2::FilterFlags(cleaned.flags.0 & !v2::FilterFlags::AT_RANDOM.0);
    (cleaned, true)
}

fn subject_has_among_prior(subject: &v2::SubjectRef) -> bool {
    match subject {
        v2::SubjectRef::Counted { filter: f, .. }
        | v2::SubjectRef::Each(f)
        | v2::SubjectRef::All(f)
        | v2::SubjectRef::Group(f) => f.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::AmongPriorCards
                    | v2::FilterPredicate::AffectedByPriorAction(_)
            )
        }),
        _ => false,
    }
}

fn resolve_choice_player(
    actor: v2::PlayerRef,
    chosen: Option<v2::PlayerRef>,
    actor_sel: &PlayerSelector,
    acc: &mut BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<PlayerSelector> {
    match chosen {
        None | Some(v2::PlayerRef::ThatPlayer) => Ok(actor_sel.clone()),
        Some(p) if p == actor => Ok(actor_sel.clone()),
        Some(p) => atoms::lower_player_ref(p, acc, ctx),
    }
}

fn build_source_query(
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    except: Option<&v2::SubjectRef>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ObjectQuery> {
    effect::register_subject_filter_player_targets(subject, acc, ctx)?;
    let mut query = if let Some(branches) = extract_union_any_of_branches(subject) {
        let mut parts = Vec::with_capacity(branches.len());
        for branch in branches {
            if from.is_empty() {
                let branch_subj = v2::SubjectRef::Group(Box::new(branch.clone()));
                parts.push(atoms::lower_subject_to_query(&branch_subj, acc, ctx)?);
            } else {
                let ef = atoms::lower_object_filter_resolving_attached_target(branch, acc, ctx)?;
                parts.push(scan_zones_with_filter(from, ef, acc, ctx)?);
            }
        }
        ObjectQuery::Union(parts)
    } else if from.is_empty() || subject_has_in_chosen_pile(subject) {
        atoms::lower_subject_to_query(subject, acc, ctx)?
    } else {
        match subject {
            v2::SubjectRef::Each(f)
            | v2::SubjectRef::All(f)
            | v2::SubjectRef::Group(f)
            | v2::SubjectRef::Counted { filter: f, .. } => {
                let ef = atoms::lower_object_filter_resolving_attached_target(f, acc, ctx)?;
                scan_zones_with_filter(from, ef, acc, ctx)?
            }
            v2::SubjectRef::HandOf(p) => {
                if from.len() > 1 {
                    scan_zones_with_filter(from, EngineObjectFilter::any(), acc, ctx)?
                } else {
                    let ps = atoms::lower_player_ref(*p, acc, ctx)?;
                    ObjectQuery::zone(QueryZone::Hand(Box::new(ps)), EngineObjectFilter::any())
                }
            }
            v2::SubjectRef::TargetObject {
                filter: f,
                count,
                another,
            } if f.zones.is_empty() => {
                let mut patched = (**f).clone();
                patched.zones = from.to_vec();
                let patched_subj = v2::SubjectRef::TargetObject {
                    filter: Box::new(patched),
                    count: *count,
                    another: *another,
                };
                atoms::lower_subject_to_query(&patched_subj, acc, ctx)?
            }
            v2::SubjectRef::Compound(parts)
                if parts.iter().any(|p| {
                    matches!(p, v2::SubjectRef::TargetObject { filter, .. } if filter.zones.is_empty())
                }) =>
            {
                let patched_parts: Vec<v2::SubjectRef> = parts
                    .iter()
                    .map(|p| match p {
                        v2::SubjectRef::TargetObject {
                            filter,
                            count,
                            another,
                        } if filter.zones.is_empty() => {
                            let mut patched = (**filter).clone();
                            patched.zones = from.to_vec();
                            v2::SubjectRef::TargetObject {
                                filter: Box::new(patched),
                                count: *count,
                                another: *another,
                            }
                        }
                        other => other.clone(),
                    })
                    .collect();
                let patched_subj = v2::SubjectRef::Compound(patched_parts);
                atoms::lower_subject_to_query(&patched_subj, acc, ctx)?
            }
            other => {
                let q = atoms::lower_subject_to_query(other, acc, ctx)?;
                if matches!(q, ObjectQuery::TriggerSubject) && !from.is_empty() {
                    let zone_q =
                        scan_zones_with_filter(from, EngineObjectFilter::any(), acc, ctx)?;
                    ObjectQuery::Intersect(Box::new(q), Box::new(zone_q))
                } else {
                    q
                }
            }
        }
    };

    if let Some(exc) = except {
        let exc_q = atoms::lower_subject_to_query(exc, acc, ctx)?;
        query = ObjectQuery::difference(query, exc_q);
    }
    Ok(query)
}

fn scan_zones_with_filter(
    zones: &[v2::ZoneRef],
    ef: EngineObjectFilter,
    acc: &mut BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<ObjectQuery> {
    if zones.len() == 1 {
        let qz = atoms::lower_zone_ref(zones[0], acc, ctx)?;
        return Ok(ObjectQuery::zone(qz, ef));
    }
    let mut parts = Vec::with_capacity(zones.len());
    for z in zones {
        let qz = atoms::lower_zone_ref(*z, acc, ctx)?;
        parts.push(ObjectQuery::zone(qz, ef));
    }
    Ok(ObjectQuery::Union(parts))
}

fn engine_dest_zone_kind(dest: &EngineZoneDest) -> Option<v2::ZoneKind> {
    match dest {
        EngineZoneDest::Hand => Some(v2::ZoneKind::Hand),
        EngineZoneDest::Battlefield { .. } => Some(v2::ZoneKind::Battlefield),
        EngineZoneDest::Graveyard { .. } => Some(v2::ZoneKind::Graveyard),
        EngineZoneDest::Exile { .. } => Some(v2::ZoneKind::Exile),
        EngineZoneDest::Library { .. } => Some(v2::ZoneKind::Library),
        _ => None,
    }
}

fn search_dest_zone_kind(dest: SearchDestination) -> Option<v2::ZoneKind> {
    match dest {
        SearchDestination::Hand => Some(v2::ZoneKind::Hand),
        SearchDestination::Battlefield { .. } => Some(v2::ZoneKind::Battlefield),
        SearchDestination::Graveyard => Some(v2::ZoneKind::Graveyard),
        SearchDestination::Exile { .. } => Some(v2::ZoneKind::Exile),
        SearchDestination::LibraryTop => Some(v2::ZoneKind::Library),
        SearchDestination::SplitBattlefieldTappedAndHand
        | SearchDestination::BattlefieldIfNamed(_)
        | SearchDestination::HandOrBattlefieldIfCreatureDied
        | SearchDestination::SplitHandAndGraveyard
        | SearchDestination::BindOnly => None,
    }
}

fn emit_zone_op(
    source: ObjectQuery,
    selection: ZoneSelection,
    destination: EngineZoneDest,
    shuffle_library: Option<PlayerSelector>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let dest_zone = engine_dest_zone_kind(&destination);
    let is_reveal_only = matches!(destination, EngineZoneDest::RevealOnly);
    let is_look_or_reveal = matches!(
        destination,
        EngineZoneDest::RevealOnly | EngineZoneDest::LookOnly { .. }
    );
    let moved_id = ctx.alloc_binding()?;
    let ok_id = ctx.alloc_binding()?;
    let unchosen_id = if matches!(
        selection,
        ZoneSelection::Prompt { .. } | ZoneSelection::Random { .. }
    ) {
        Some(ctx.alloc_binding()?)
    } else {
        None
    };

    let mut spec = ZoneOpSpec::simple(source, selection, destination);
    spec.bind_moved = Some(moved_id);
    spec.bind_succeeded = Some(ok_id);
    spec.bind_unchosen = unchosen_id;
    spec.shuffle_library = shuffle_library;

    ctx.last_moved_binding = Some(moved_id);
    ctx.last_scanned_in_exile = false;
    if matches!(
        spec.destination,
        EngineZoneDest::Graveyard {
            semantics: GraveyardSemantics::Discard | GraveyardSemantics::DiscardCost,
        }
    ) {
        ctx.bindings.last_discarded_binding = Some(moved_id);
    }
    if is_reveal_only {
        ctx.last_reveal_binding = Some(moved_id);
    }
    if is_look_or_reveal {
        ctx.last_look_or_reveal_binding = Some(moved_id);
    }
    if let Some(zk) = dest_zone {
        if zk == v2::ZoneKind::Hand {
            ctx.last_put_into_hand_binding = Some(moved_id);
        }
        ctx.record_zone_move(zk, moved_id);
        ctx.last_zone_put = Some((
            zk,
            crate::v2_lowering::ctx::ZonePutTracker::BoundBool(ok_id),
        ));
    }
    ctx.last_succeeded_binding = Some(ok_id);
    if let Some(uid) = unchosen_id {
        ctx.last_unchosen_binding = Some(uid);
    }

    acc.push(Instruction::ZoneOp(Box::new(spec)));
    Ok(())
}

type SacrificeChoiceShape<'a> = (
    Option<&'a v2::CountSpec>,
    Option<(Option<&'a v2::CountSpec>, Option<&'a v2::ObjectFilter>)>,
);

fn extract_sacrifice_choice_shape<'a>(
    subject: &'a v2::SubjectRef,
    count: Option<&'a v2::CountSpec>,
) -> SacrificeChoiceShape<'a> {
    match subject {
        v2::SubjectRef::Counted {
            filter: f,
            count: c,
        } => {
            let eff = count.unwrap_or(c);
            (Some(eff), Some((Some(eff), Some(f.as_ref()))))
        }
        v2::SubjectRef::Group(f) => {
            if let Some(c) = count {
                (Some(c), Some((Some(c), Some(f.as_ref()))))
            } else if f.flags.contains(v2::FilterFlags::AT_RANDOM) || filter_has_of_chosen_player(f)
            {
                (None, Some((None, Some(f.as_ref()))))
            } else {
                (None, None)
            }
        }
        v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
            if let Some(c) = count {
                (Some(c), Some((Some(c), Some(f.as_ref()))))
            } else if f.flags.contains(v2::FilterFlags::AT_RANDOM) || filter_has_of_chosen_player(f)
            {
                (None, Some((None, Some(f.as_ref()))))
            } else {
                (None, None)
            }
        }
        _ => (count, None),
    }
}

fn lower_count_bounds(
    cs: &v2::CountSpec,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(EngineValueExpr, EngineValueExpr)> {
    if cs.any_number {
        return Ok((
            EngineValueExpr::literal(0),
            EngineValueExpr::literal(i64::from(u16::MAX)),
        ));
    }
    let max = if ctx.in_loop_player {
        let normalized = normalize_loop_player_value_expr(&cs.count);
        effect::register_value_expr_player_targets(&normalized, acc, ctx)?;
        value::lower_value_expr(&normalized, ctx)?
    } else {
        effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
        value::lower_value_expr(&cs.count, ctx)?
    };
    let min = if cs.up_to {
        EngineValueExpr::literal(0)
    } else {
        max.clone()
    };
    Ok((min, max))
}

pub(super) fn is_distinct_mana_values_pred(p: &v2::FilterPredicate) -> bool {
    matches!(
        p,
        v2::FilterPredicate::SharesPropertyWith {
            property: v2::SharedProperty::ManaValue,
            reference,
            negated: true,
        } if matches!(
            reference.as_ref(),
            v2::SubjectRef::Each(inner) if **inner == v2::ObjectFilter::default()
        )
    )
}

pub(super) fn is_distinct_card_types_pred(pred: &v2::FilterPredicate) -> bool {
    matches!(
        pred,
        v2::FilterPredicate::SharesPropertyWith {
            property: v2::SharedProperty::CardType,
            reference,
            negated: true,
        } if matches!(
            reference.as_ref(),
            v2::SubjectRef::Each(inner) if **inner == v2::ObjectFilter::default()
        )
    )
}

fn is_min_distinct_card_types_bound(b: &v2::StatBound) -> bool {
    b.stat == ast::StatKind::ManaValue
        && b.op == ast::CompareOp::Ge
        && matches!(
            b.value.as_ref(),
            v2::ValueExpr::Add(lhs, rhs)
                if matches!(lhs.as_ref(), v2::ValueExpr::DistinctCardTypesAmong(_))
                    && matches!(rhs.as_ref(), v2::ValueExpr::Const(n) if *n > 0 && u8::try_from(*n).is_ok())
        )
}

fn extract_min_distinct_card_types(bounds: &[v2::StatBound]) -> Option<u8> {
    bounds.iter().find_map(|b| {
        if b.stat == ast::StatKind::ManaValue
            && b.op == ast::CompareOp::Ge
            && let v2::ValueExpr::Add(lhs, rhs) = b.value.as_ref()
            && matches!(lhs.as_ref(), v2::ValueExpr::DistinctCardTypesAmong(_))
            && let v2::ValueExpr::Const(n) = rhs.as_ref()
            && *n > 0
        {
            u8::try_from(*n).ok()
        } else {
            None
        }
    })
}

fn is_max_total_mana_value_bound(b: &v2::StatBound) -> bool {
    b.total
        && b.stat == ast::StatKind::ManaValue
        && matches!(b.op, ast::CompareOp::Le | ast::CompareOp::Lt)
        && value::lower_value_const(&b.value).is_some()
}

fn extract_max_total_mana_value(bounds: &[v2::StatBound]) -> Option<u16> {
    bounds.iter().find_map(|b| {
        if !b.total || b.stat != ast::StatKind::ManaValue {
            return None;
        }
        let n = value::lower_value_const(&b.value)?;
        let cap = match b.op {
            ast::CompareOp::Le => n,
            ast::CompareOp::Lt => n.saturating_sub(1),
            _ => return None,
        };
        u16::try_from(cap).ok()
    })
}

fn selection_constraint_from_filter(f: &v2::ObjectFilter) -> Option<SelectionConstraint> {
    if f.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
        Some(SelectionConstraint::DistinctNames)
    } else if f.flags.contains(v2::FilterFlags::DIFFERENT_POWERS) {
        Some(SelectionConstraint::DistinctPowers)
    } else if f.predicates.iter().any(is_distinct_mana_values_pred) {
        Some(SelectionConstraint::DistinctManaValues)
    } else if f.predicates.iter().any(is_distinct_card_types_pred) {
        Some(SelectionConstraint::DistinctCardTypes)
    } else if let Some(cap) = extract_max_total_mana_value(&f.stat_bounds) {
        Some(SelectionConstraint::MaxTotalManaValue(cap))
    } else {
        extract_min_distinct_card_types(&f.stat_bounds)
            .map(SelectionConstraint::MinDistinctCardTypes)
    }
}

pub(crate) fn is_multi_player_ref(player: v2::PlayerRef) -> bool {
    matches!(
        player,
        v2::PlayerRef::EachPlayer
            | v2::PlayerRef::EachOpponent
            | v2::PlayerRef::EachOtherPlayer
            | v2::PlayerRef::EachOtherOpponent
            | v2::PlayerRef::Targeted { .. }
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

fn zone_owner_matches_player(owner: v2::ZoneOwner, target: v2::PlayerRef) -> bool {
    matches!(owner, v2::ZoneOwner::ThatPlayer)
        || matches!(
            (target, owner),
            (
                v2::PlayerRef::EachPlayer | v2::PlayerRef::EachOtherPlayer,
                v2::ZoneOwner::EachPlayer
            ) | (
                v2::PlayerRef::EachOpponent | v2::PlayerRef::EachOtherOpponent,
                v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents
            )
        )
}

fn filter_references_player_or_that_player(f: &v2::ObjectFilter, target: v2::PlayerRef) -> bool {
    matches!(
        f.controller,
        Some(ast::ControllerRelation::ThatPlayer | ast::ControllerRelation::OwnerThatPlayer)
    ) || matches!(
        f.owner,
        Some(ast::ControllerRelation::ThatPlayer | ast::ControllerRelation::OwnerThatPlayer)
    ) || f
        .zones
        .iter()
        .any(|z| zone_owner_matches_player(z.owner, target))
        || f.stat_bounds
            .iter()
            .any(|sb| value_expr_references_player_or_that_player(&sb.value, target))
        || f.predicates.iter().any(|p| match p {
            v2::FilterPredicate::OfChosenPlayer(p)
            | v2::FilterPredicate::OfPlayerChoice(p)
            | v2::FilterPredicate::AttackedPlayerThisTurn(p)
            | v2::FilterPredicate::DealtDamageToPlayerThisTurn(p) => {
                *p == v2::PlayerRef::ThatPlayer || *p == target
            }
            v2::FilterPredicate::AttackingTarget(subj) => {
                matches!(
                    subj.as_ref(),
                    v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them)
                        | v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
                ) || matches!(subj.as_ref(), v2::SubjectRef::Player(p) if *p == target)
            }
            v2::FilterPredicate::AnyOf(subs) => subs
                .iter()
                .any(|sub| filter_references_player_or_that_player(sub, target)),
            _ => false,
        })
}

pub(crate) fn value_expr_references_player_or_that_player(
    expr: &v2::ValueExpr,
    target: v2::PlayerRef,
) -> bool {
    match expr {
        v2::ValueExpr::Count(f)
        | v2::ValueExpr::AggregateStat { filter: f, .. }
        | v2::ValueExpr::ManaSpentFromFilter(f)
        | v2::ValueExpr::DistinctCounterKinds(f)
        | v2::ValueExpr::DistinctCardTypesAmong(f) => {
            filter_references_player_or_that_player(f, target)
        }
        v2::ValueExpr::PlayerCounterCount { player, .. }
        | v2::ValueExpr::DomainCount(player)
        | v2::ValueExpr::PartySize(player)
        | v2::ValueExpr::PlayerStat { player, .. }
        | v2::ValueExpr::Speed(player)
        | v2::ValueExpr::CommanderCastCount(player)
        | v2::ValueExpr::DamageDealtToPlayerThisTurn(player)
        | v2::ValueExpr::ItemsRevealed(player) => {
            *player == v2::PlayerRef::ThatPlayer || *player == target
        }
        v2::ValueExpr::EventCountThisTurn {
            player: Some(p), ..
        } => *p == v2::PlayerRef::ThatPlayer || *p == target,
        v2::ValueExpr::DistinctCardTypes(z) | v2::ValueExpr::DistinctManaValues(z) => {
            zone_owner_matches_player(z.owner, target)
        }
        v2::ValueExpr::CounterCount { subject, .. }
        | v2::ValueExpr::ColorCount(subject)
        | v2::ValueExpr::ObjectStat { subject, .. }
        | v2::ValueExpr::StatDifference(subject) => {
            subject_references_player_or_that_player(subject, target)
        }
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            value_expr_references_player_or_that_player(a, target)
                || value_expr_references_player_or_that_player(b, target)
        }
        v2::ValueExpr::Div { expr: inner, .. } => {
            value_expr_references_player_or_that_player(inner, target)
        }
        _ => false,
    }
}

fn subject_references_player_or_that_player(
    subject: &v2::SubjectRef,
    target: v2::PlayerRef,
) -> bool {
    match subject {
        v2::SubjectRef::Player(p) | v2::SubjectRef::HandOf(p) => {
            *p == v2::PlayerRef::ThatPlayer || *p == target
        }
        v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Group(f) => {
            filter_references_player_or_that_player(f, target)
        }
        v2::SubjectRef::Counted { filter: f, count } => {
            filter_references_player_or_that_player(f, target)
                || value_expr_references_player_or_that_player(&count.count, target)
        }
        v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. } => {
            parts
                .iter()
                .any(|part| subject_references_player_or_that_player(part, target))
        }
        _ => false,
    }
}

/// Normalize battlefield `Count(filter)` expressions referencing `ThatPlayer` controller so
/// `value::lower_count_expr` binds `controller_scope: Some(ResolvingPlayer::LoopPlayer)`.
pub(crate) fn normalize_loop_player_value_expr(expr: &v2::ValueExpr) -> v2::ValueExpr {
    match expr {
        v2::ValueExpr::Count(f)
            if f.zones.is_empty() && f.controller == Some(ast::ControllerRelation::ThatPlayer) =>
        {
            let mut patched = (**f).clone();
            patched.controller = None;
            patched.zones.push(v2::ZoneRef {
                zone: v2::ZoneKind::Battlefield,
                owner: v2::ZoneOwner::ThatPlayer,
            });
            v2::ValueExpr::Count(Box::new(patched))
        }
        v2::ValueExpr::Add(a, b) => v2::ValueExpr::Add(
            Box::new(normalize_loop_player_value_expr(a)),
            Box::new(normalize_loop_player_value_expr(b)),
        ),
        v2::ValueExpr::Sub(a, b) => v2::ValueExpr::Sub(
            Box::new(normalize_loop_player_value_expr(a)),
            Box::new(normalize_loop_player_value_expr(b)),
        ),
        v2::ValueExpr::Mul(a, b) => v2::ValueExpr::Mul(
            Box::new(normalize_loop_player_value_expr(a)),
            Box::new(normalize_loop_player_value_expr(b)),
        ),
        v2::ValueExpr::Div {
            expr: inner,
            denom,
            rounding,
        } => v2::ValueExpr::Div {
            expr: Box::new(normalize_loop_player_value_expr(inner)),
            denom: *denom,
            rounding: *rounding,
        },
        other => other.clone(),
    }
}

fn is_attached_host_anaphora(anaph: v2::AnaphoraRef, plural_only: bool) -> bool {
    if plural_only {
        matches!(
            anaph,
            v2::AnaphoraRef::Them
                | v2::AnaphoraRef::ThoseCreatures
                | v2::AnaphoraRef::ThosePermanents
        )
    } else {
        matches!(
            anaph,
            v2::AnaphoraRef::It
                | v2::AnaphoraRef::Them
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThoseCreatures
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThosePermanents
                | v2::AnaphoraRef::ThatLand
                | v2::AnaphoraRef::ThatToken
                | v2::AnaphoraRef::ThatObject
        )
    }
}

pub(crate) fn filter_has_attached_to_anaphora(f: &v2::ObjectFilter, plural_only: bool) -> bool {
    f.predicates.iter().any(|p| match p {
        v2::FilterPredicate::AttachedTo(subj) => matches!(
            subj.as_ref(),
            v2::SubjectRef::Anaphora(anaph) if is_attached_host_anaphora(*anaph, plural_only)
        ),
        v2::FilterPredicate::AnyOf(subs) => subs
            .iter()
            .any(|sub| filter_has_attached_to_anaphora(sub, plural_only)),
        _ => false,
    })
}

pub(crate) fn rewrite_attached_to_plural_anaphora(f: &v2::ObjectFilter) -> v2::ObjectFilter {
    let mut cloned = f.clone();
    for pred in &mut cloned.predicates {
        match pred {
            v2::FilterPredicate::AttachedTo(subj) => {
                if matches!(
                    subj.as_ref(),
                    v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::Them
                            | v2::AnaphoraRef::ThoseCreatures
                            | v2::AnaphoraRef::ThosePermanents
                    )
                ) {
                    **subj = v2::SubjectRef::Anaphora(v2::AnaphoraRef::It);
                }
            }
            v2::FilterPredicate::AnyOf(subs) => {
                for sub in subs {
                    *sub = rewrite_attached_to_plural_anaphora(sub);
                }
            }
            _ => {}
        }
    }
    cloned
}

pub(crate) fn rewrite_attached_subject_for_loop(
    subject: &v2::SubjectRef,
    plural_only: bool,
) -> Option<v2::SubjectRef> {
    match subject {
        v2::SubjectRef::Each(f) if filter_has_attached_to_anaphora(f, plural_only) => Some(
            v2::SubjectRef::Each(Box::new(rewrite_attached_to_plural_anaphora(f))),
        ),
        v2::SubjectRef::All(f) if filter_has_attached_to_anaphora(f, plural_only) => Some(
            v2::SubjectRef::All(Box::new(rewrite_attached_to_plural_anaphora(f))),
        ),
        v2::SubjectRef::Group(f) if filter_has_attached_to_anaphora(f, plural_only) => Some(
            v2::SubjectRef::Group(Box::new(rewrite_attached_to_plural_anaphora(f))),
        ),
        _ => None,
    }
}

fn count_spec_to_target_count(cs: &v2::CountSpec) -> Option<v2::TargetCount> {
    if cs.any_number {
        Some(v2::TargetCount::AnyNumber)
    } else if matches!(cs.count, v2::ValueExpr::Var(v2::VarName::X)) {
        Some(if cs.up_to {
            v2::TargetCount::UpToX
        } else {
            v2::TargetCount::VariableX
        })
    } else if let Some(n) = value::lower_value_const(&cs.count).and_then(|v| u16::try_from(v).ok())
        && n > 0
    {
        Some(if cs.up_to {
            v2::TargetCount::UpTo(n)
        } else {
            v2::TargetCount::Exact(n)
        })
    } else {
        None
    }
}

fn should_loop_zone_op_per_player(
    actor: v2::PlayerRef,
    op: &v2::ZoneOpKind,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    count: Option<&v2::CountSpec>,
) -> bool {
    if matches!(
        op,
        v2::ZoneOpKind::Sacrifice
            | v2::ZoneOpKind::Discard { .. }
            | v2::ZoneOpKind::SearchLibrary { .. }
            | v2::ZoneOpKind::CounterSpell { .. }
            | v2::ZoneOpKind::ChoosePile
    ) {
        return false;
    }
    if matches!(op, v2::ZoneOpKind::Ante) {
        return true;
    }
    if matches!(op, v2::ZoneOpKind::Mill | v2::ZoneOpKind::Draw) {
        let has_per_player_dep = from
            .iter()
            .any(|z| matches!(z.owner, v2::ZoneOwner::ThatPlayer))
            || to.is_some_and(|d| {
                matches!(d.owner, v2::ZoneOwner::ThatPlayer)
                    || matches!(d.under_control, Some(v2::ZoneOwner::ThatPlayer))
            })
            || (!matches!(subject, v2::SubjectRef::Player(p) if *p == actor)
                && subject_references_player_or_that_player(subject, actor))
            || count
                .is_some_and(|cs| value_expr_references_player_or_that_player(&cs.count, actor));
        let draw_up_to = matches!(op, v2::ZoneOpKind::Draw)
            && (count.is_some_and(|cs| cs.up_to)
                || matches!(subject, v2::SubjectRef::Counted { count: cs, .. } if cs.up_to));
        return has_per_player_dep || draw_up_to;
    }
    let has_that_player = from
        .iter()
        .any(|z| matches!(z.owner, v2::ZoneOwner::ThatPlayer))
        || to.is_some_and(|d| {
            matches!(d.owner, v2::ZoneOwner::ThatPlayer)
                || matches!(d.under_control, Some(v2::ZoneOwner::ThatPlayer))
        })
        || subject_references_player_or_that_player(subject, actor)
        || count.is_some_and(|cs| value_expr_references_player_or_that_player(&cs.count, actor));
    if has_that_player {
        return true;
    }
    matches!(
        op,
        v2::ZoneOpKind::Exile { .. }
            | v2::ZoneOpKind::Move
            | v2::ZoneOpKind::LookTop { .. }
            | v2::ZoneOpKind::LookAt
            | v2::ZoneOpKind::Reveal
            | v2::ZoneOpKind::ExileUntilReveal { .. }
    ) && from.iter().any(|z| {
        matches!(
            z.zone,
            v2::ZoneKind::Library
                | v2::ZoneKind::Hand
                | v2::ZoneKind::Graveyard
                | v2::ZoneKind::OutsideTheGame
        ) && matches!(
            z.owner,
            v2::ZoneOwner::EachPlayer
                | v2::ZoneOwner::Opponent
                | v2::ZoneOwner::Opponents
                | v2::ZoneOwner::ThatPlayer
        )
    })
}

fn rewrite_loop_zone_owner(mut z: v2::ZoneRef, actor: v2::PlayerRef) -> v2::ZoneRef {
    let matches_actor = matches!(
        (actor, z.owner),
        (
            v2::PlayerRef::EachPlayer | v2::PlayerRef::EachOtherPlayer,
            v2::ZoneOwner::EachPlayer
        ) | (
            v2::PlayerRef::EachOpponent | v2::PlayerRef::EachOtherOpponent,
            v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents,
        )
    );
    if matches_actor {
        z.owner = v2::ZoneOwner::ThatPlayer;
    }
    z
}

fn lower_search_source(
    actor: v2::PlayerRef,
    from: &[v2::ZoneRef],
    acc: &mut BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<SearchSource> {
    if from.is_empty() {
        return Ok(SearchSource::OwnLibrary);
    }
    if from.len() == 1 {
        let z = from[0];
        if z.zone != v2::ZoneKind::Library {
            return Err(LoweringError::Unsupported("v2:search-non-library-zone"));
        }
        return match z.owner {
            v2::ZoneOwner::Default | v2::ZoneOwner::You | v2::ZoneOwner::EachPlayer => {
                Ok(SearchSource::OwnLibrary)
            }
            v2::ZoneOwner::ThatPlayer => {
                if !matches!(
                    actor,
                    v2::PlayerRef::ThatPlayer
                        | v2::PlayerRef::FirstPlayer
                        | v2::PlayerRef::SecondPlayer
                ) && !is_multi_player_ref(actor)
                {
                    if ctx.in_loop_player {
                        return Ok(SearchSource::MultiZone {
                            owner: ResolvingPlayer::LoopPlayer,
                            graveyard: false,
                            hand: false,
                            library: true,
                        });
                    }
                    if ctx.last_player_target == Some(ResolvingPlayer::TargetPlayer) {
                        return Ok(SearchSource::TargetPlayerLibrary);
                    }
                }
                Ok(SearchSource::OwnLibrary)
            }
            v2::ZoneOwner::TargetOpponent => {
                acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
                Ok(SearchSource::TargetOpponentLibrary)
            }
            v2::ZoneOwner::TargetPlayer => {
                acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
                Ok(SearchSource::TargetPlayerLibrary)
            }
            _ => Err(LoweringError::Unsupported("v2:search-library-owner")),
        };
    }
    let mut graveyard = false;
    let mut hand = false;
    let mut library = false;
    let mut common_owner: Option<v2::ZoneOwner> = None;
    for z in from {
        match z.zone {
            v2::ZoneKind::Graveyard => graveyard = true,
            v2::ZoneKind::Hand => hand = true,
            v2::ZoneKind::Library => library = true,
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:search-multi-zone-unsupported",
                ));
            }
        }
        if z.owner != v2::ZoneOwner::Default {
            match common_owner {
                None => common_owner = Some(z.owner),
                Some(prev) if prev == z.owner => {}
                Some(_) => {
                    return Err(LoweringError::Unsupported(
                        "v2:search-multi-zone-unsupported",
                    ));
                }
            }
        }
    }
    let eff_owner = common_owner.unwrap_or(v2::ZoneOwner::Default);
    if library
        && graveyard
        && !hand
        && matches!(eff_owner, v2::ZoneOwner::Default | v2::ZoneOwner::You)
    {
        return Ok(SearchSource::OwnLibraryOrGraveyard);
    }
    let owner = match eff_owner {
        v2::ZoneOwner::Default | v2::ZoneOwner::You => ResolvingPlayer::Controller,
        v2::ZoneOwner::TargetOpponent => {
            acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
            ResolvingPlayer::TargetPlayer
        }
        v2::ZoneOwner::TargetPlayer => {
            acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
            ResolvingPlayer::TargetPlayer
        }
        v2::ZoneOwner::ThatPlayer => {
            if ctx.in_loop_player {
                ResolvingPlayer::LoopPlayer
            } else if ctx.last_player_target == Some(ResolvingPlayer::TargetPlayer) {
                ResolvingPlayer::TargetPlayer
            } else if ctx.has_object_target {
                if matches!(
                    &acc.target,
                    BodyTarget::Object {
                        zone: TargetZone::OwnGraveyard
                            | TargetZone::AnyGraveyard { .. }
                            | TargetZone::Exile { .. },
                        ..
                    }
                ) {
                    ResolvingPlayer::TargetOwner
                } else {
                    ResolvingPlayer::TargetController
                }
            } else if ctx.in_trigger && ctx.trigger_has_participant {
                ResolvingPlayer::UniqueRelatedPlayer
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:search-multi-zone-unsupported",
                ));
            }
        }
        v2::ZoneOwner::DefendingPlayer => ResolvingPlayer::DefendingPlayer,
        v2::ZoneOwner::ItsOwner if ctx.has_object_target => ResolvingPlayer::TargetOwner,
        v2::ZoneOwner::ItsOwner => {
            if let Some(binding) = ctx.last_moved_binding {
                ResolvingPlayer::BoundObjectOwner(binding)
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:search-multi-zone-unsupported",
                ));
            }
        }
        v2::ZoneOwner::ItsController if ctx.has_object_target => ResolvingPlayer::TargetController,
        v2::ZoneOwner::ItsController => {
            if let Some(binding) = ctx.last_moved_binding {
                ResolvingPlayer::BoundObjectController(binding)
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:search-multi-zone-unsupported",
                ));
            }
        }
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:search-multi-zone-unsupported",
            ));
        }
    };
    Ok(SearchSource::MultiZone {
        owner,
        graveyard,
        hand,
        library,
    })
}

fn lower_conjunctive_search_slots(
    branches: &[v2::SubjectRef],
    exact: bool,
    count: Option<&v2::CountSpec>,
    destination: SearchDestination,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<SearchCardMatcher>, SearchCount)> {
    if exact {
        return Err(LoweringError::Unsupported("v2:search-conjunctive-exact"));
    }
    if destination == SearchDestination::LibraryTop {
        return Err(LoweringError::Unsupported(
            "v2:search-conjunctive-library-top",
        ));
    }
    if let Some(cs) = count
        && (cs.any_number || value::lower_value_const(&cs.count) != Some(1))
    {
        return Err(LoweringError::Unsupported("v2:search-conjunctive-count"));
    }
    let mut slots = Vec::with_capacity(branches.len());
    for branch in branches {
        if !matches!(branch, v2::SubjectRef::Group(_)) {
            return Err(LoweringError::Unsupported("v2:search-conjunctive-branch"));
        }
        let (slot_matcher, branch_count, branch_pair) = lower_search_matcher(branch, acc, ctx)?;
        if branch_count.is_some() || branch_pair.is_some() {
            return Err(LoweringError::Unsupported("v2:search-conjunctive-branch"));
        }
        slots.push(slot_matcher);
    }
    let slot_count = u8::try_from(slots.len())
        .map_err(|_| LoweringError::Unsupported("v2:search-conjunctive-count"))?;
    Ok((slots, SearchCount::UpTo(slot_count)))
}

fn lower_search_matcher<'a>(
    subject: &'a v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(
    SearchCardMatcher,
    Option<&'a v2::CountSpec>,
    Option<SearchPairConstraint>,
)> {
    let (filter_opt, count_opt) = match subject {
        v2::SubjectRef::Counted { filter: f, count } => (Some(f.as_ref()), Some(count)),
        v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Group(f) => {
            (Some(f.as_ref()), None)
        }
        _ => return Err(LoweringError::Unsupported("v2:search-matcher-subject")),
    };

    let Some(raw_f) = filter_opt else {
        return Ok((SearchCardMatcher::Any, count_opt, None));
    };

    let mut cleaned = raw_f.clone();
    let mut pair_constraint = if cleaned.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
        cleaned.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
        Some(SearchPairConstraint::DifferentNames)
    } else if cleaned.flags.contains(v2::FilterFlags::DIFFERENT_POWERS) {
        cleaned.flags.0 &= !v2::FilterFlags::DIFFERENT_POWERS.0;
        Some(SearchPairConstraint::DifferentPowers)
    } else {
        None
    };
    if pair_constraint.is_none() {
        let mut extracted_share_land = false;
        cleaned.predicates.retain(|pred| {
            if !extracted_share_land
                && let v2::FilterPredicate::SharesPropertyWith {
                    property: v2::SharedProperty::LandType,
                    reference,
                    negated: false,
                } = pred
                && matches!(
                    reference.as_ref(),
                    v2::SubjectRef::SelfObject
                        | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatLand)
                )
            {
                extracted_share_land = true;
                false
            } else {
                true
            }
        });
        if extracted_share_land {
            pair_constraint = Some(SearchPairConstraint::ShareLandType);
        }
    }
    let f = &cleaned;

    if f.is_empty() || is_any_card_only_filter(f) {
        return Ok((SearchCardMatcher::Any, count_opt, pair_constraint));
    }

    if is_basic_land_only_filter(f) {
        return Ok((SearchCardMatcher::BasicLand, count_opt, pair_constraint));
    }

    if let Some(land_matcher) = try_pure_land_subtypes_matcher(f) {
        return Ok((land_matcher, count_opt, pair_constraint));
    }

    if let Some(named_matcher) = try_named_search_matcher(f, ctx)? {
        return Ok((named_matcher, count_opt, pair_constraint));
    }

    if let Some(same_name_matcher) = try_same_name_search_matcher(f, acc, ctx)? {
        return Ok((same_name_matcher, count_opt, pair_constraint));
    }

    let ef = filter::lower_object_filter(f, ctx)?;
    Ok((
        SearchCardMatcher::Filtered(Box::new(ef)),
        count_opt,
        pair_constraint,
    ))
}

fn try_same_name_search_matcher(
    f: &v2::ObjectFilter,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<SearchCardMatcher>> {
    let mut same_name_refs: Vec<&v2::SubjectRef> = Vec::new();
    for pred in &f.predicates {
        if let v2::FilterPredicate::SharesPropertyWith {
            property: v2::SharedProperty::Name,
            reference,
            negated: false,
        } = pred
        {
            same_name_refs.push(reference.as_ref());
        }
    }
    let has_prior_name_choice = acc.instructions.iter().any(|i| {
        matches!(
            i,
            Instruction::PromptChoice(p) if matches!(p.domain, PromptDomain::CardName { .. })
        )
    });
    if same_name_refs.is_empty()
        && !has_prior_name_choice
        && ctx.last_moved_binding.is_some()
        && f.predicates
            .iter()
            .any(|p| matches!(p, v2::FilterPredicate::OfChosenName))
    {
        let mut rest = f.clone();
        rest.predicates
            .retain(|p| !matches!(p, v2::FilterPredicate::OfChosenName));
        let extra = if rest.is_empty() || is_any_card_only_filter(&rest) {
            None
        } else {
            effect::register_filter_player_targets(&rest, acc, ctx)?;
            Some(Box::new(filter::lower_object_filter(&rest, ctx)?))
        };
        return Ok(Some(SearchCardMatcher::SameNameAs {
            reference: MoveSubjectRef::LastMoved,
            extra,
        }));
    }
    if same_name_refs.len() != 1 {
        return Ok(None);
    }
    let Some(move_ref) = lower_same_name_reference(same_name_refs[0], acc, ctx)? else {
        return Ok(None);
    };

    let mut rest = f.clone();
    rest.predicates.retain(|p| {
        !matches!(
            p,
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::Name,
                negated: false,
                ..
            }
        )
    });
    let extra = if rest.is_empty() || is_any_card_only_filter(&rest) {
        None
    } else {
        effect::register_filter_player_targets(&rest, acc, ctx)?;
        Some(Box::new(filter::lower_object_filter(&rest, ctx)?))
    };

    Ok(Some(SearchCardMatcher::SameNameAs {
        reference: move_ref,
        extra,
    }))
}

fn lower_same_name_reference(
    reference: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<MoveSubjectRef>> {
    match reference {
        v2::SubjectRef::SelfObject => Ok(Some(MoveSubjectRef::AbilitySource)),
        v2::SubjectRef::TargetObject { .. } => {
            let (bt, tc) = atoms::lower_subject_to_target(reference, ctx)?;
            if !matches!(
                bt,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            ) {
                return Ok(None);
            }
            acc.register_target(bt, tc)?;
            ctx.has_object_target = true;
            Ok(Some(MoveSubjectRef::TargetObject))
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EnchantedPermanent
            | v2::AnaphoraRef::EquippedCreature,
        ) => Ok(Some(MoveSubjectRef::AttachedHost)),
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::RevealedCard) => {
            Ok(Some(MoveSubjectRef::RevealedCard))
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget) => {
            if acc.target_set
                && matches!(
                    acc.target,
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    }
                )
            {
                Ok(Some(MoveSubjectRef::TargetObject))
            } else {
                Ok(None)
            }
        }
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::ThatSpell
            | v2::AnaphoraRef::SacrificedObject
            | v2::AnaphoraRef::ExiledObject
            | v2::AnaphoraRef::DestroyedObject
            | v2::AnaphoraRef::DiscardedObject,
        ) => {
            if acc.target_set
                && matches!(
                    acc.target,
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    }
                )
            {
                Ok(Some(MoveSubjectRef::TargetObject))
            } else if ctx.in_trigger {
                Ok(Some(MoveSubjectRef::TriggeringObject))
            } else if ctx.last_moved_binding.is_some() {
                Ok(Some(MoveSubjectRef::LastMoved))
            } else {
                Ok(None)
            }
        }
        _ => Ok(None),
    }
}

fn try_named_search_matcher(
    f: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<SearchCardMatcher>> {
    let mut named_self = false;
    let mut explicit_names: Vec<&str> = Vec::new();
    for pred in &f.predicates {
        match pred {
            v2::FilterPredicate::NamedSelf => named_self = true,
            v2::FilterPredicate::Named(name) => explicit_names.push(name.as_str()),
            _ => {}
        }
    }
    if !named_self && explicit_names.is_empty() {
        return Ok(None);
    }

    let mut rest = f.clone();
    rest.predicates.retain(|p| {
        !matches!(
            p,
            v2::FilterPredicate::NamedSelf | v2::FilterPredicate::Named(_)
        )
    });
    let rest_is_plain_card = rest.is_empty() || is_any_card_only_filter(&rest);

    if named_self && explicit_names.is_empty() {
        if rest_is_plain_card {
            let name = EnglishCardName::new(ctx.face_name.to_string())
                .map_err(|_| LoweringError::Unsupported("v2:search-invalid-self-name"))?;
            return Ok(Some(SearchCardMatcher::AnyOfNames(vec![name])));
        }
        let extra = filter::lower_object_filter(&rest, ctx)?;
        return Ok(Some(SearchCardMatcher::SameNameAs {
            reference: MoveSubjectRef::AbilitySource,
            extra: Some(Box::new(extra)),
        }));
    }

    if !named_self && rest_is_plain_card {
        let mut names = Vec::with_capacity(explicit_names.len());
        for raw in explicit_names {
            let name = EnglishCardName::new(raw.to_string())
                .map_err(|_| LoweringError::Unsupported("v2:search-invalid-card-name"))?;
            if !names.contains(&name) {
                names.push(name);
            }
        }
        if !names.is_empty() {
            return Ok(Some(SearchCardMatcher::AnyOfNames(names)));
        }
    }

    Ok(None)
}

fn extract_union_any_of_branches(subject: &v2::SubjectRef) -> Option<&[v2::ObjectFilter]> {
    let f = match subject {
        v2::SubjectRef::Counted { filter: f, .. }
        | v2::SubjectRef::Each(f)
        | v2::SubjectRef::All(f)
        | v2::SubjectRef::Group(f) => f.as_ref(),
        _ => return None,
    };
    if f.predicates.len() != 1 {
        return None;
    }
    let v2::FilterPredicate::AnyOf(branches) = &f.predicates[0] else {
        return None;
    };
    if branches.len() <= 2 {
        return None;
    }
    let mut rest = f.clone();
    rest.predicates.clear();
    if (rest.is_empty() || is_any_card_only_filter(&rest))
        && rest.zones.is_empty()
        && !rest.any_permanent
        && !rest.any_spell
        && !rest.is_ability
    {
        Some(branches.as_slice())
    } else {
        None
    }
}

fn is_any_card_only_filter(f: &v2::ObjectFilter) -> bool {
    f.any_card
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
}

fn is_basic_land_only_filter(f: &v2::ObjectFilter) -> bool {
    let land_type = f.all_types == ast::CardTypeMask::LAND && f.any_types.is_empty()
        || f.any_types == ast::CardTypeMask::LAND && f.all_types.is_empty();
    land_type
        && f.required_supertypes == ast::SupertypeMask::BASIC
        && f.forbidden_types.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && f.predicates.is_empty()
}

fn try_pure_land_subtypes_matcher(f: &v2::ObjectFilter) -> Option<SearchCardMatcher> {
    if f.subtypes.is_empty()
        || !f.forbidden_types.is_empty()
        || !f.required_supertypes.is_empty()
        || !f.forbidden_supertypes.is_empty()
        || !f.forbidden_subtypes.is_empty()
        || !f.any_colors.is_empty()
        || !f.forbidden_colors.is_empty()
        || f.color_arity.is_some()
        || !f.stat_bounds.is_empty()
        || !f.flags.is_empty()
        || !f.predicates.is_empty()
    {
        return None;
    }
    let types = atoms::lower_card_type_set(f.all_types.union(f.any_types));
    let require_land_type = if types.is_empty() {
        false
    } else if types.len() == 1 && types.contains(&CardType::Land) {
        true
    } else {
        return None;
    };
    let mut subtypes: BTreeSet<LandType> = BTreeSet::new();
    for raw in &f.subtypes {
        subtypes.insert(LowerCtx::lookup_land_type(raw)?);
    }
    Some(SearchCardMatcher::LandSubtypes {
        subtypes,
        require_land_type,
    })
}

fn lower_search_count(
    count: Option<&v2::CountSpec>,
    exact: bool,
    source: SearchSource,
    searcher: ResolvingPlayer,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<SearchCount> {
    let Some(cs) = count else {
        return Ok(if exact {
            SearchCount::Exact(NonZeroU8::MIN)
        } else {
            SearchCount::UpTo(1)
        });
    };
    if cs.any_number {
        return match source {
            SearchSource::OwnLibrary => Ok(SearchCount::UpToExpr(Box::new(
                EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerLibrarySize(searcher)),
            ))),
            SearchSource::TargetOpponentLibrary | SearchSource::TargetPlayerLibrary => Ok(
                SearchCount::UpToExpr(Box::new(EngineValueExpr::PlayerStat(
                    PlayerStatExpr::PlayerLibrarySize(ResolvingPlayer::TargetPlayer),
                ))),
            ),
            SearchSource::OwnLibraryOrGraveyard | SearchSource::MultiZone { .. } => {
                Ok(SearchCount::UpTo(u8::MAX))
            }
            _ => Err(LoweringError::Unsupported("v2:search-library-any-number")),
        };
    }
    if exact && !cs.up_to {
        if let Some(val) = value::lower_value_const(&cs.count) {
            let n = u8::try_from(val)
                .ok()
                .and_then(NonZeroU8::new)
                .ok_or(LoweringError::Unsupported("v2:search-library-exact-range"))?;
            return Ok(SearchCount::Exact(n));
        }
        effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
        let expr = value::lower_value_expr(&cs.count, ctx)?;
        return Ok(SearchCount::ExactExpr(Box::new(expr)));
    }
    if let Some(val) = value::lower_value_const(&cs.count)
        && let Ok(n) = u8::try_from(val)
        && n > 0
    {
        return Ok(SearchCount::UpTo(n));
    }
    effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
    let expr = value::lower_value_expr(&cs.count, ctx)?;
    Ok(SearchCount::UpToExpr(Box::new(expr)))
}

fn searcher_matches_under_control(
    actor: v2::PlayerRef,
    source: SearchSource,
    under_control: v2::ZoneOwner,
) -> bool {
    match under_control {
        v2::ZoneOwner::Default => true,
        v2::ZoneOwner::You => actor == v2::PlayerRef::You,
        v2::ZoneOwner::ThatPlayer => {
            actor == v2::PlayerRef::ThatPlayer || is_multi_player_ref(actor)
        }
        v2::ZoneOwner::TargetPlayer => actor == v2::PlayerRef::TargetPlayer,
        v2::ZoneOwner::TargetOpponent => actor == v2::PlayerRef::TargetOpponent,
        v2::ZoneOwner::DefendingPlayer => actor == v2::PlayerRef::DefendingPlayer,
        v2::ZoneOwner::ItsOwner | v2::ZoneOwner::TheirOwners => source == SearchSource::OwnLibrary,
        _ => false,
    }
}

fn search_needs_zone_op_pipeline(
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    actor: v2::PlayerRef,
    source: SearchSource,
) -> bool {
    let Some(dest) = to else {
        return false;
    };
    match dest.zone {
        v2::ZoneKind::Battlefield => {
            let custom_ctrl = dest
                .under_control
                .is_some_and(|uc| !searcher_matches_under_control(actor, source, uc));
            custom_ctrl
                || modifiers.with_counter.is_some()
                || modifiers.attached_to.is_some()
                || modifiers.attacking
                || modifiers.transformed
        }
        v2::ZoneKind::Exile => modifiers.face_down,
        _ => false,
    }
}

fn is_pure_curse_filter(f: &v2::ObjectFilter) -> bool {
    let has_curse = f.subtypes.len() == 1 && f.subtypes[0].eq_ignore_ascii_case("curse");
    if !has_curse
        || !f.forbidden_types.is_empty()
        || !f.required_supertypes.is_empty()
        || !f.forbidden_supertypes.is_empty()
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
        return false;
    }
    let types = atoms::lower_card_type_set(f.all_types.union(f.any_types));
    types.is_empty() || (types.len() == 1 && types.contains(&CardType::Enchantment))
}

#[allow(clippy::too_many_arguments)]
fn try_lower_curse_attach_search(
    actor: v2::PlayerRef,
    reveal: bool,
    shuffle: bool,
    exact: bool,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if is_multi_player_ref(actor)
        || modifiers.tapped
        || modifiers.face_down
        || modifiers.transformed
        || modifiers.attacking
        || modifiers.with_counter.is_some()
    {
        return Ok(false);
    }
    let Some(dest) = to else {
        return Ok(false);
    };
    if dest.zone != v2::ZoneKind::Battlefield {
        return Ok(false);
    }
    let Some(attach_host) = &modifiers.attached_to else {
        return Ok(false);
    };
    let is_target_player_host = matches!(
        attach_host.as_ref(),
        v2::SubjectRef::TargetPlayer {
            opponent_only: false,
            count: v2::TargetCount::Exact(1),
        } | v2::SubjectRef::Player(v2::PlayerRef::TargetPlayer)
    );
    if !is_target_player_host {
        return Ok(false);
    }
    let own_library = from.is_empty()
        || (from.len() == 1
            && from[0].zone == v2::ZoneKind::Library
            && matches!(
                from[0].owner,
                v2::ZoneOwner::Default | v2::ZoneOwner::You | v2::ZoneOwner::ThatPlayer
            ));
    if !own_library {
        return Ok(false);
    }
    if dest
        .under_control
        .is_some_and(|uc| !searcher_matches_under_control(actor, SearchSource::OwnLibrary, uc))
    {
        return Ok(false);
    }
    let (filter_ref, subj_count) = match subject {
        v2::SubjectRef::Counted { filter: f, count } => (f.as_ref(), Some(count)),
        v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Group(f) => {
            (f.as_ref(), None)
        }
        _ => return Ok(false),
    };
    if !is_pure_curse_filter(filter_ref) {
        return Ok(false);
    }

    let searcher = atoms::lower_resolving_player(actor, acc, ctx)?;
    acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
    let eff_count = count.or(subj_count);
    let search_count = lower_search_count(
        eff_count,
        exact,
        SearchSource::OwnLibrary,
        searcher,
        acc,
        ctx,
    )?;
    let host = AuraSearchHost::TargetPlayer;
    acc.push(Instruction::SearchLibrary {
        filter: Box::new(LibrarySearch {
            searcher,
            source: SearchSource::OwnLibrary,
            matcher: SearchCardMatcher::CurseForHost(host),
            mana_value: None,
            count: search_count,
            pair_constraint: None,
            destination: SearchDestination::Battlefield {
                tapped: false,
                post_entry: SearchBattlefieldPostEntry::AttachToCurseHost(host),
            },
            reveal,
            shuffle,
            conjunctive_slots: Vec::new(),
        }),
    });
    ctx.last_zone_put = Some((
        v2::ZoneKind::Battlefield,
        crate::v2_lowering::ctx::ZonePutTracker::LastActionSucceeded,
    ));
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
fn lower_extended_library_search_zone_op(
    actor: v2::PlayerRef,
    _reveal: bool,
    shuffle: bool,
    exact: bool,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    count: Option<&v2::CountSpec>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let has_outside_the_game = from.iter().any(|z| z.zone == v2::ZoneKind::OutsideTheGame);
    if to.is_none() && !has_outside_the_game {
        return Err(LoweringError::Unsupported(
            "v2:search-library-unsupported-modifiers",
        ));
    }
    let allowed_from = from.iter().all(|z| {
        matches!(
            z.zone,
            v2::ZoneKind::Library
                | v2::ZoneKind::Graveyard
                | v2::ZoneKind::Hand
                | v2::ZoneKind::OutsideTheGame
        )
    });
    if !allowed_from {
        return Err(LoweringError::Unsupported(
            "v2:search-library-unsupported-modifiers",
        ));
    }

    let (raw_filter, subj_count) = match subject {
        v2::SubjectRef::Counted { filter: f, count } => (f.as_ref(), Some(count)),
        v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Group(f) => {
            (f.as_ref(), None)
        }
        _ => return Err(LoweringError::Unsupported("v2:search-matcher-subject")),
    };
    let mut cleaned = raw_filter.clone();
    let constraint = if cleaned.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
        cleaned.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
        Some(SelectionConstraint::DistinctNames)
    } else {
        None
    };

    let build_for_searcher = |searcher_sel: PlayerSelector,
                              acc: &mut BodyAcc,
                              ctx: &mut LowerCtx<'_>|
     -> LowerResult<ZoneOpSpec> {
        let resolve_search_owner = |owner: v2::ZoneOwner,
                                    acc: &mut BodyAcc,
                                    ctx: &mut LowerCtx<'_>|
         -> LowerResult<PlayerSelector> {
            match owner {
                v2::ZoneOwner::Default => Ok(searcher_sel.clone()),
                v2::ZoneOwner::You => Ok(PlayerSelector::Resolving(ResolvingPlayer::Controller)),
                v2::ZoneOwner::TargetOpponent => {
                    acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                    Ok(PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer))
                }
                v2::ZoneOwner::TargetPlayer => {
                    acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                    Ok(PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer))
                }
                v2::ZoneOwner::ThatPlayer => {
                    if ctx.in_loop_player {
                        Ok(PlayerSelector::Bound(BindingId::LOOP_PLAYER))
                    } else if actor == v2::PlayerRef::ItsController
                        || actor == v2::PlayerRef::ThatObjectController
                        || actor == v2::PlayerRef::ItsOwner
                        || actor == v2::PlayerRef::ThatSpellController
                        || actor == v2::PlayerRef::TargetPlayer
                        || actor == v2::PlayerRef::TargetOpponent
                    {
                        Ok(searcher_sel.clone())
                    } else {
                        atoms::lower_player_ref(v2::PlayerRef::ThatPlayer, acc, ctx)
                    }
                }
                v2::ZoneOwner::EnchantedPlayer => {
                    Ok(PlayerSelector::Resolving(ResolvingPlayer::EnchantedPlayer))
                }
                _ => Err(LoweringError::Unsupported("v2:search-library-owner")),
            }
        };

        effect::register_filter_player_targets(&cleaned, acc, ctx)?;
        let engine_filter = if cleaned.is_empty() || is_any_card_only_filter(&cleaned) {
            EngineObjectFilter::any()
        } else {
            filter::lower_object_filter(&cleaned, ctx)?
        };

        let mut lib_owner_for_shuffle: Option<PlayerSelector> = None;
        let src_query = if from.is_empty() {
            lib_owner_for_shuffle = Some(searcher_sel.clone());
            ObjectQuery::zone(
                QueryZone::Library(Box::new(searcher_sel.clone())),
                engine_filter,
            )
        } else {
            let mut parts = Vec::with_capacity(from.len());
            for z in from {
                let owner_sel = resolve_search_owner(z.owner, acc, ctx)?;
                let qz = match z.zone {
                    v2::ZoneKind::Library => {
                        lib_owner_for_shuffle.get_or_insert_with(|| owner_sel.clone());
                        QueryZone::Library(Box::new(owner_sel))
                    }
                    v2::ZoneKind::Graveyard => QueryZone::Graveyard(Box::new(owner_sel)),
                    v2::ZoneKind::Hand => QueryZone::Hand(Box::new(owner_sel)),
                    v2::ZoneKind::OutsideTheGame => QueryZone::OutsideTheGame(Box::new(owner_sel)),
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:search-library-unsupported-modifiers",
                        ));
                    }
                };
                parts.push(ObjectQuery::zone(qz, engine_filter));
            }
            if parts.len() == 1 {
                parts.remove(0)
            } else {
                ObjectQuery::Union(parts)
            }
        };

        let eff_count = count.or(subj_count);
        let max_expr = match eff_count {
            None => EngineValueExpr::literal(1),
            Some(cs) if cs.any_number => {
                if !has_outside_the_game && let Some(ref lib_owner_sel) = lib_owner_for_shuffle {
                    match lib_owner_sel {
                        PlayerSelector::Resolving(rp) => {
                            EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerLibrarySize(*rp))
                        }
                        PlayerSelector::Bound(b) if *b == BindingId::LOOP_PLAYER => {
                            EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerLibrarySize(
                                ResolvingPlayer::LoopPlayer,
                            ))
                        }
                        _ => EngineValueExpr::literal(i64::from(u8::MAX)),
                    }
                } else {
                    EngineValueExpr::literal(i64::from(u8::MAX))
                }
            }
            Some(cs) => {
                effect::register_value_expr_player_targets(&cs.count, acc, ctx)?;
                value::lower_value_expr(&cs.count, ctx)?
            }
        };
        let is_unrestricted_exact = exact
            && eff_count.is_none_or(|cs| !cs.up_to && !cs.any_number)
            && engine_filter == EngineObjectFilter::any();
        let min_expr = if is_unrestricted_exact {
            max_expr.clone()
        } else {
            EngineValueExpr::literal(0)
        };

        let engine_dest = match to {
            None => {
                reject_modifiers(modifiers, "v2:search-library-unsupported-modifiers")?;
                EngineZoneDest::RevealOnly
            }
            Some(dest) => match dest.zone {
                v2::ZoneKind::Battlefield => {
                    if modifiers.face_down {
                        return Err(LoweringError::Unsupported(
                            "v2:search-library-unsupported-modifiers",
                        ));
                    }
                    let ctrl_owner = dest.under_control.unwrap_or(dest.owner);
                    let controller = match ctrl_owner {
                        v2::ZoneOwner::Default => {
                            ZoneController::Player(Box::new(searcher_sel.clone()))
                        }
                        v2::ZoneOwner::You => ZoneController::Player(Box::new(
                            PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        )),
                        v2::ZoneOwner::ItsOwner
                        | v2::ZoneOwner::TheirOwners
                        | v2::ZoneOwner::ThatCreatureOwner => ZoneController::Owner,
                        v2::ZoneOwner::TargetPlayer => {
                            acc.register_target(
                                BodyTarget::SINGLE_PLAYER,
                                v2::TargetCount::Exact(1),
                            )?;
                            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                            ZoneController::Player(Box::new(PlayerSelector::Resolving(
                                ResolvingPlayer::TargetPlayer,
                            )))
                        }
                        v2::ZoneOwner::TargetOpponent => {
                            acc.register_target(
                                BodyTarget::SINGLE_OPPONENT,
                                v2::TargetCount::Exact(1),
                            )?;
                            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                            ZoneController::Player(Box::new(PlayerSelector::Resolving(
                                ResolvingPlayer::TargetPlayer,
                            )))
                        }
                        v2::ZoneOwner::ThatPlayer => {
                            if ctx.in_loop_player {
                                ZoneController::Player(Box::new(PlayerSelector::Bound(
                                    BindingId::LOOP_PLAYER,
                                )))
                            } else {
                                ZoneController::Player(Box::new(atoms::lower_player_ref(
                                    v2::PlayerRef::ThatPlayer,
                                    acc,
                                    ctx,
                                )?))
                            }
                        }
                        v2::ZoneOwner::DefendingPlayer => ZoneController::Player(Box::new(
                            PlayerSelector::Resolving(ResolvingPlayer::DefendingPlayer),
                        )),
                        v2::ZoneOwner::EnchantedPlayer => ZoneController::Player(Box::new(
                            PlayerSelector::Resolving(ResolvingPlayer::EnchantedPlayer),
                        )),
                        _ => return Err(LoweringError::Unsupported("v2:search-custom-controller")),
                    };
                    let mut entering_counters = Vec::new();
                    if let Some((ref ck, n)) = modifiers.with_counter {
                        if n == 0 {
                            return Err(LoweringError::Unsupported(
                                "v2:search-library-unsupported-modifiers",
                            ));
                        }
                        let kind = atoms::lower_counter_kind(ck)?;
                        entering_counters
                            .push((kind, Box::new(EngineValueExpr::literal(i64::from(n)))));
                    }
                    let attach_to = if let Some(ref host) = modifiers.attached_to
                        && !atoms::is_player_subject(host)
                    {
                        Some(Box::new(atoms::lower_subject_to_query(host, acc, ctx)?))
                    } else {
                        None
                    };
                    EngineZoneDest::Battlefield {
                        controller,
                        tapped: modifiers.tapped,
                        attacking: modifiers.attacking,
                        transformed: modifiers.transformed,
                        face_down: None,
                        entering_counters,
                        attach_to,
                    }
                }
                v2::ZoneKind::Exile => {
                    if modifiers.tapped
                        || modifiers.attacking
                        || modifiers.transformed
                        || modifiers.with_counter.is_some()
                        || modifiers.attached_to.is_some()
                        || dest.under_control.is_some()
                    {
                        return Err(LoweringError::Unsupported(
                            "v2:search-library-unsupported-modifiers",
                        ));
                    }
                    EngineZoneDest::Exile {
                        face_down: modifiers.face_down,
                        viewer: None,
                        link_to_source: ctx.link_exiles_to_source,
                        delayed_return: None,
                        link_group: None,
                    }
                }
                v2::ZoneKind::Hand | v2::ZoneKind::Graveyard | v2::ZoneKind::Library
                    if has_outside_the_game =>
                {
                    atoms::lower_zone_dest(dest, modifiers, acc, ctx)?
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:search-library-unsupported-modifiers",
                    ));
                }
            },
        };

        let selection = ZoneSelection::Prompt {
            chooser: searcher_sel,
            min: Box::new(min_expr),
            max: Box::new(max_expr),
            constraint,
            category: if has_outside_the_game {
                ChoiceCategory::Generic
            } else {
                ChoiceCategory::Search
            },
            hidden: true,
        };
        let mut spec = ZoneOpSpec::simple(src_query, selection, engine_dest);
        spec.shuffle_library = if shuffle { lib_owner_for_shuffle } else { None };
        Ok(spec)
    };

    if is_multi_player_ref(actor) {
        let group_sel = atoms::lower_player_ref(actor, acc, ctx)?;
        let prev_loop = ctx.in_loop_player;
        ctx.in_loop_player = true;
        let inner_res = (|| {
            let mut sub_acc = BodyAcc::new();
            let mut spec = build_for_searcher(
                PlayerSelector::Bound(BindingId::LOOP_PLAYER),
                &mut sub_acc,
                ctx,
            )?;
            let moved = ctx.alloc_binding()?;
            let ok = ctx.alloc_binding()?;
            spec.bind_moved = Some(moved);
            spec.bind_succeeded = Some(ok);
            ctx.last_moved_binding = Some(moved);
            ctx.last_succeeded_binding = Some(ok);
            if let Some(dest) = to {
                ctx.last_zone_put = Some((
                    dest.zone,
                    crate::v2_lowering::ctx::ZonePutTracker::BoundBool(ok),
                ));
            }
            sub_acc.push(Instruction::ZoneOp(Box::new(spec)));
            if to.is_some_and(|d| d.zone == v2::ZoneKind::Battlefield)
                && let Some(ref host) = modifiers.attached_to
                && atoms::is_player_subject(host)
            {
                let player = atoms::lower_subject_to_player_selector(host, &mut sub_acc, ctx)?;
                sub_acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::Bound(moved),
                    spellwake_engine::toolbox::ObjectMutation::Attach(
                        spellwake_engine::toolbox::AttachOp::ToPlayer { player },
                    ),
                ))));
            }
            sub_acc.into_body()
        })();
        ctx.in_loop_player = prev_loop;
        let sub_body = inner_res?;
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(group_sel),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(sub_body),
        });
        return Ok(());
    }

    let searcher_sel = atoms::lower_player_ref(actor, acc, ctx)?;
    let mut spec = build_for_searcher(searcher_sel, acc, ctx)?;
    let moved = ctx.alloc_binding()?;
    let ok = ctx.alloc_binding()?;
    spec.bind_moved = Some(moved);
    spec.bind_succeeded = Some(ok);
    ctx.last_moved_binding = Some(moved);
    ctx.last_succeeded_binding = Some(ok);
    if let Some(dest) = to {
        ctx.last_zone_put = Some((
            dest.zone,
            crate::v2_lowering::ctx::ZonePutTracker::BoundBool(ok),
        ));
    }
    acc.push(Instruction::ZoneOp(Box::new(spec)));
    if to.is_some_and(|d| d.zone == v2::ZoneKind::Battlefield)
        && let Some(ref host) = modifiers.attached_to
        && atoms::is_player_subject(host)
    {
        let player = atoms::lower_subject_to_player_selector(host, acc, ctx)?;
        acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
            ObjectQuery::Bound(moved),
            spellwake_engine::toolbox::ObjectMutation::Attach(
                spellwake_engine::toolbox::AttachOp::ToPlayer { player },
            ),
        ))));
    }
    Ok(())
}

fn try_lower_compound_matching_counter(
    parts: &[v2::SubjectRef],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<StackTargetSelector>> {
    let mut include_spells = false;
    let mut include_abilities = false;
    let mut common_opponents_only: Option<bool> = None;
    let mut common_filter: Option<SpellFilter> = None;
    for part in parts {
        let (v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f)) = part
        else {
            return Ok(None);
        };
        let sf = filter::lower_spell_filter(f, ctx)?;
        let opp = matches!(
            f.controller,
            Some(ast::ControllerRelation::Opponent | ast::ControllerRelation::Opponents)
        );
        match common_opponents_only {
            None => common_opponents_only = Some(opp),
            Some(prev) if prev == opp => {}
            Some(_) => return Ok(None),
        }
        match &common_filter {
            None => common_filter = Some(sf),
            Some(prev) if *prev == sf => {}
            Some(_) => return Ok(None),
        }
        include_abilities |= f.is_ability;
        include_spells |= !f.is_ability || f.any_spell;
    }
    let (Some(opponents_only), Some(sf)) = (common_opponents_only, common_filter) else {
        return Ok(None);
    };
    let filter_opt = (sf != SpellFilter::any()).then(|| Box::new(sf));
    Ok(Some(StackTargetSelector::Matching {
        filter: filter_opt,
        include_spells,
        include_abilities,
        opponents_only,
        controlled_only: false,
    }))
}

fn is_unrestricted_ability_filter(f: &v2::ObjectFilter) -> bool {
    f.is_ability
        && !f.any_spell
        && !f.any_permanent
        && !f.any_card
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

fn try_lower_compound_target_counter(
    parts: &[v2::SubjectRef],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<(BodyTarget, v2::TargetCount)>> {
    let mut ability_count = 0usize;
    let mut spell_filter: Option<&v2::ObjectFilter> = None;
    for part in parts {
        let v2::SubjectRef::TargetObject {
            filter,
            count: v2::TargetCount::Exact(1),
            another: false,
        } = part
        else {
            return Ok(None);
        };
        if is_unrestricted_ability_filter(filter) {
            ability_count += 1;
        } else if filter.any_spell && !filter.is_ability {
            if spell_filter.is_some() {
                return Ok(None);
            }
            spell_filter = Some(filter.as_ref());
        } else {
            return Ok(None);
        }
    }
    // Require at least two ability clauses (e.g. "activated ability, triggered ability, or <spell>")
    // so activated-only counters remain fail-closed rather than broadening to triggered abilities.
    if ability_count < 2 {
        return Ok(None);
    }
    let Some(sf_ir) = spell_filter else {
        return Ok(None);
    };
    let sf = filter::lower_spell_filter(sf_ir, ctx)?;
    Ok(Some((
        BodyTarget::Spell {
            filter: sf,
            include_abilities: true,
        },
        v2::TargetCount::Exact(1),
    )))
}

fn lower_search_destination(
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    actor: v2::PlayerRef,
    source: SearchSource,
) -> LowerResult<SearchDestination> {
    if modifiers.face_down
        || modifiers.transformed
        || modifiers.attacking
        || modifiers.with_counter.is_some()
        || modifiers.attached_to.is_some()
    {
        return Err(LoweringError::Unsupported(
            "v2:search-library-unsupported-modifiers",
        ));
    }
    let Some(dest) = to else {
        reject_modifiers(modifiers, "v2:search-library-unsupported-modifiers")?;
        return Ok(SearchDestination::BindOnly);
    };
    if let Some(uc) = dest.under_control
        && (dest.zone != v2::ZoneKind::Battlefield
            || !searcher_matches_under_control(actor, source, uc))
    {
        return Err(LoweringError::Unsupported("v2:search-custom-controller"));
    }
    match dest.zone {
        v2::ZoneKind::Hand => {
            if modifiers.tapped {
                return Err(LoweringError::Unsupported("v2:search-hand-tapped"));
            }
            Ok(SearchDestination::Hand)
        }
        v2::ZoneKind::Battlefield => Ok(SearchDestination::Battlefield {
            tapped: modifiers.tapped,
            post_entry: SearchBattlefieldPostEntry::None,
        }),
        v2::ZoneKind::Library => {
            if modifiers.tapped {
                return Err(LoweringError::Unsupported("v2:search-library-tapped"));
            }
            match dest.library_position {
                Some(v2::LibraryPosition::Top) | None => Ok(SearchDestination::LibraryTop),
                _ => Err(LoweringError::Unsupported("v2:search-library-position")),
            }
        }
        v2::ZoneKind::Exile => {
            if modifiers.tapped {
                return Err(LoweringError::Unsupported("v2:search-exile-tapped"));
            }
            Ok(SearchDestination::Exile {
                link: SearchExileLink::None,
            })
        }
        v2::ZoneKind::Graveyard => {
            if modifiers.tapped {
                return Err(LoweringError::Unsupported("v2:search-graveyard-tapped"));
            }
            Ok(SearchDestination::Graveyard)
        }
        _ => Err(LoweringError::Unsupported("v2:search-library-dest")),
    }
}

pub(crate) fn lower_unless_mana_cost(
    cost: &v2::Cost,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(ManaCost, EngineValueExpr)> {
    let (mut options, extra_generic) = lower_unless_mana_cost_options(cost, ctx)?;
    if options.len() != 1 {
        return Err(LoweringError::Unsupported("v2:unless-pay-hybrid-mana"));
    }
    Ok((options.remove(0), extra_generic))
}

pub(crate) fn lower_unless_mana_cost_options(
    cost: &v2::Cost,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<(Vec<ManaCost>, EngineValueExpr)> {
    match cost {
        v2::Cost::Mana(mc) => {
            let (fixed, x_count, hybrids) = atoms::lower_mana_cost(mc)?;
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
            if hybrids.is_empty() {
                return Ok((vec![fixed], extra_generic));
            }
            if hybrids.len() > 2
                || !hybrids.iter().all(|h| match h.alternative {
                    HybridAlternative::Mana(_) | HybridAlternative::TwoGeneric => true,
                    // Pure `ManaCost` alternatives cannot express a 2-life payment option (CR 107.4f).
                    HybridAlternative::TwoLife | HybridAlternative::ManaOrTwoLife(_) => false,
                })
            {
                return Err(LoweringError::Unsupported("v2:unless-pay-hybrid-mana"));
            }
            let mut options = vec![fixed];
            for h in &hybrids {
                let mut next = Vec::with_capacity(options.len() * 2);
                for opt in options {
                    next.push(opt.clone());
                    let mut alt = opt;
                    let Some(first_amt) = alt.required.get_mut(&h.first) else {
                        return Err(LoweringError::Unsupported("v2:unless-pay-hybrid-mana"));
                    };
                    if !first_amt.is_positive() {
                        return Err(LoweringError::Unsupported("v2:unless-pay-hybrid-mana"));
                    }
                    *first_amt = first_amt.minus(&1.into());
                    if !first_amt.is_positive() {
                        alt.required.remove(&h.first);
                    }
                    match h.alternative {
                        HybridAlternative::Mana(second) => {
                            let entry = alt.required.entry(second).or_insert_with(|| 0.into());
                            *entry = entry.plus(&1.into());
                        }
                        HybridAlternative::TwoGeneric => {
                            alt.generic = alt.generic.plus(&2.into());
                        }
                        HybridAlternative::TwoLife | HybridAlternative::ManaOrTwoLife(_) => {
                            return Err(LoweringError::Unsupported("v2:unless-pay-hybrid-mana"));
                        }
                    }
                    next.push(alt);
                }
                options = next;
            }
            let mut deduped = Vec::with_capacity(options.len());
            for opt in options {
                if !deduped.contains(&opt) {
                    deduped.push(opt);
                }
            }
            Ok((deduped, extra_generic))
        }
        v2::Cost::ScaledMana { base, scale } => {
            let (fixed, x_count, hybrids) = atoms::lower_mana_cost(base)?;
            if !hybrids.is_empty() || !fixed.required.is_empty() {
                return Err(LoweringError::Unsupported(
                    "v2:unless-pay-scaled-colored-mana",
                ));
            }
            if x_count > 0 {
                if fixed.generic != 0.into() {
                    return Err(LoweringError::Unsupported(
                        "v2:unless-pay-scaled-colored-mana",
                    ));
                }
                let Some(k) = value::lower_value_const(scale) else {
                    return Err(LoweringError::Unsupported(
                        "v2:unless-pay-scaled-colored-mana",
                    ));
                };
                let x_expr = value::lower_value_expr(&v2::ValueExpr::Var(v2::VarName::X), ctx)?;
                let factor = i64::from(x_count).saturating_mul(i64::from(k));
                let extra_generic = EngineValueExpr::Scale {
                    expr: Box::new(x_expr),
                    factor: factor.into(),
                };
                return Ok((vec![ManaCost::free()], extra_generic));
            }
            let scale_expr = value::lower_value_expr(scale, ctx)?;
            let extra_generic = EngineValueExpr::Scale {
                expr: Box::new(scale_expr),
                factor: fixed.generic,
            };
            Ok((vec![ManaCost::free()], extra_generic))
        }
        _ => Err(LoweringError::Unsupported("v2:unless-pay-non-mana-cost")),
    }
}

fn rewrite_zone_owner_that_player_to_target(
    owner: &mut v2::ZoneOwner,
    opponent_only: bool,
) -> bool {
    if *owner == v2::ZoneOwner::ThatPlayer {
        *owner = if opponent_only {
            v2::ZoneOwner::TargetOpponent
        } else {
            v2::ZoneOwner::TargetPlayer
        };
        true
    } else {
        false
    }
}

fn rewrite_filter_that_player_to_target(f: &mut v2::ObjectFilter, opponent_only: bool) -> bool {
    let target_ctrl = if opponent_only {
        ast::ControllerRelation::TargetOpponent
    } else {
        ast::ControllerRelation::TargetPlayer
    };
    let mut changed = false;
    if matches!(
        f.controller,
        Some(ast::ControllerRelation::ThatPlayer | ast::ControllerRelation::OwnerThatPlayer)
    ) {
        f.controller = Some(target_ctrl);
        changed = true;
    }
    if matches!(
        f.owner,
        Some(ast::ControllerRelation::ThatPlayer | ast::ControllerRelation::OwnerThatPlayer)
    ) {
        f.owner = Some(target_ctrl);
        changed = true;
    }
    for z in &mut f.zones {
        changed |= rewrite_zone_owner_that_player_to_target(&mut z.owner, opponent_only);
    }
    for pred in &mut f.predicates {
        match pred {
            v2::FilterPredicate::AnyOf(subs) => {
                for sub in subs {
                    changed |= rewrite_filter_that_player_to_target(sub, opponent_only);
                }
            }
            v2::FilterPredicate::GreatestStat { scope, .. }
            | v2::FilterPredicate::LeastStat { scope, .. } => {
                changed |= rewrite_filter_that_player_to_target(scope, opponent_only);
            }
            v2::FilterPredicate::OfChosenPlayer(p) | v2::FilterPredicate::OfPlayerChoice(p)
                if *p == v2::PlayerRef::ThatPlayer =>
            {
                *p = if opponent_only {
                    v2::PlayerRef::TargetOpponent
                } else {
                    v2::PlayerRef::TargetPlayer
                };
                changed = true;
            }
            _ => {}
        }
    }
    changed
}

fn filter_has_per_player_selection_predicate(preds: &[v2::FilterPredicate]) -> bool {
    preds.iter().any(|p| match p {
        v2::FilterPredicate::GreatestStat { .. }
        | v2::FilterPredicate::LeastStat { .. }
        | v2::FilterPredicate::AmongPriorCards
        | v2::FilterPredicate::AffectedByPriorAction(_)
        | v2::FilterPredicate::OfChosenPlayer(_)
        | v2::FilterPredicate::OfPlayerChoice(_)
        | v2::FilterPredicate::RevealedBy(_) => true,
        v2::FilterPredicate::AnyOf(subs) => subs
            .iter()
            .any(|s| filter_has_per_player_selection_predicate(&s.predicates)),
        _ => false,
    })
}

/// Flatten a per-player `EachPlayer` shuffle subject (e.g., "their hand, graveyard, and all
/// permanents they own") into an equivalent simultaneous cross-player subject so CR 608.2f moves
/// all players' objects in one zone-change event before shuffling each player's library.
fn try_flatten_each_player_shuffle_filter(
    f: &v2::ObjectFilter,
    from: &[v2::ZoneRef],
) -> Option<v2::ObjectFilter> {
    if strip_at_random(f).1 || strip_not_chosen_this_way(f).1 {
        return None;
    }
    if f.zones
        .iter()
        .chain(from.iter())
        .any(|z| z.zone == v2::ZoneKind::OutsideTheGame)
    {
        return None;
    }
    if filter_has_per_player_selection_predicate(&f.predicates) {
        return None;
    }
    // Reject conjunction of controller-bound AND owner-bound `ThatPlayer` ("permanents they both
    // own and control"): stripping both would wrongly include stolen permanents.
    let has_ctrl_that = f.controller == Some(ast::ControllerRelation::ThatPlayer)
        || f.zones
            .iter()
            .chain(from.iter())
            .any(|z| z.zone == v2::ZoneKind::Battlefield && z.owner == v2::ZoneOwner::ThatPlayer);
    let has_owner_that = matches!(
        f.owner,
        Some(ast::ControllerRelation::ThatPlayer | ast::ControllerRelation::OwnerThatPlayer)
    ) || f.controller == Some(ast::ControllerRelation::OwnerThatPlayer)
        || f.zones
            .iter()
            .chain(from.iter())
            .any(|z| z.zone == v2::ZoneKind::Exile && z.owner == v2::ZoneOwner::ThatPlayer);
    if has_ctrl_that && has_owner_that {
        return None;
    }

    let mut cloned = f.clone();
    if matches!(
        cloned.controller,
        Some(ast::ControllerRelation::ThatPlayer | ast::ControllerRelation::OwnerThatPlayer)
    ) {
        cloned.controller = None;
    }
    if matches!(
        cloned.owner,
        Some(ast::ControllerRelation::ThatPlayer | ast::ControllerRelation::OwnerThatPlayer)
    ) {
        cloned.owner = None;
    }
    for z in &mut cloned.zones {
        if z.owner == v2::ZoneOwner::ThatPlayer {
            z.owner = v2::ZoneOwner::EachPlayer;
        }
    }
    if filter_references_player_or_that_player(&cloned, v2::PlayerRef::ThatPlayer) {
        return None;
    }
    Some(cloned)
}

fn try_flatten_each_player_shuffle_subject(
    subj: &v2::SubjectRef,
    from: &[v2::ZoneRef],
) -> Option<v2::SubjectRef> {
    match subj {
        v2::SubjectRef::HandOf(v2::PlayerRef::ThatPlayer | v2::PlayerRef::EachPlayer) => {
            Some(v2::SubjectRef::HandOf(v2::PlayerRef::EachPlayer))
        }
        v2::SubjectRef::All(f) => try_flatten_each_player_shuffle_filter(f, from)
            .map(|nf| v2::SubjectRef::All(Box::new(nf))),
        v2::SubjectRef::Each(f) => try_flatten_each_player_shuffle_filter(f, from)
            .map(|nf| v2::SubjectRef::Each(Box::new(nf))),
        v2::SubjectRef::Compound(parts) => {
            let mut out = Vec::with_capacity(parts.len());
            for part in parts {
                out.push(try_flatten_each_player_shuffle_subject(part, from)?);
            }
            Some(v2::SubjectRef::Compound(out))
        }
        _ => None,
    }
}

fn try_flatten_each_player_shuffle(
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
) -> Option<v2::SubjectRef> {
    if reject_modifiers(modifiers, "v2:shuffle-with-modifiers").is_err() {
        return None;
    }
    if !to.is_none_or(|d| {
        d.zone == v2::ZoneKind::Library
            && matches!(
                d.owner,
                v2::ZoneOwner::ThatPlayer
                    | v2::ZoneOwner::EachPlayer
                    | v2::ZoneOwner::Default
                    | v2::ZoneOwner::Any
            )
    }) {
        return None;
    }
    if from.iter().any(|z| z.zone == v2::ZoneKind::OutsideTheGame) {
        return None;
    }
    try_flatten_each_player_shuffle_subject(subject, from)
}

pub(crate) fn can_flatten_each_player_shuffle(
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
) -> bool {
    try_flatten_each_player_shuffle(subject, from, to, modifiers).is_some()
}

fn rewrite_subject_that_player_to_target(subj: &mut v2::SubjectRef, opponent_only: bool) -> bool {
    match subj {
        v2::SubjectRef::Each(f)
        | v2::SubjectRef::All(f)
        | v2::SubjectRef::Group(f)
        | v2::SubjectRef::Counted { filter: f, .. } => {
            rewrite_filter_that_player_to_target(f, opponent_only)
        }
        v2::SubjectRef::HandOf(p) | v2::SubjectRef::Player(p)
            if *p == v2::PlayerRef::ThatPlayer =>
        {
            *p = if opponent_only {
                v2::PlayerRef::TargetOpponent
            } else {
                v2::PlayerRef::TargetPlayer
            };
            true
        }
        v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. } => {
            let mut changed = false;
            for part in parts {
                changed |= rewrite_subject_that_player_to_target(part, opponent_only);
            }
            changed
        }
        _ => false,
    }
}

fn reject_modifiers(modifiers: &v2::EntryModifiers, code: &'static str) -> LowerResult<()> {
    if modifiers.tapped
        || modifiers.attacking
        || modifiers.face_down
        || modifiers.transformed
        || modifiers.combined_into_one
        || modifiers.as_shields
        || modifiers.with_counter.is_some()
        || modifiers.attached_to.is_some()
    {
        return Err(LoweringError::Unsupported(code));
    }
    Ok(())
}

fn is_singular_compound_hand_or_object_choice(subject: &v2::SubjectRef) -> bool {
    let (v2::SubjectRef::Compound(parts) | v2::SubjectRef::CompoundChoice { items: parts, .. }) =
        subject
    else {
        return false;
    };
    if parts.len() != 2 {
        return false;
    }
    let is_hand_group = |s: &v2::SubjectRef| {
        matches!(
            s,
            v2::SubjectRef::Group(f)
                if f.any_card
                    && f.zones.len() == 1
                    && f.zones[0].zone == v2::ZoneKind::Hand
        )
    };
    let is_single_anaphora = |s: &v2::SubjectRef| {
        matches!(
            s,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::SameTarget
                    | v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
            )
        )
    };
    (is_hand_group(&parts[0]) && is_single_anaphora(&parts[1]))
        || (is_hand_group(&parts[1]) && is_single_anaphora(&parts[0]))
}

fn is_plain_generic_card_filter(filter: &v2::ObjectFilter) -> bool {
    *filter
        == v2::ObjectFilter {
            any_card: filter.any_card,
            ..v2::ObjectFilter::default()
        }
}

fn is_plain_generic_library_card_filter(filter: &v2::ObjectFilter) -> bool {
    filter.zones.len() == 1
        && filter.zones[0].zone == v2::ZoneKind::Library
        && *filter
            == v2::ObjectFilter {
                any_card: filter.any_card,
                zones: filter.zones.clone(),
                ..v2::ObjectFilter::default()
            }
}

fn extract_generic_library_count<'a>(
    actor: v2::PlayerRef,
    subject: &'a v2::SubjectRef,
    count: Option<&'a v2::CountSpec>,
    err_code: &'static str,
) -> LowerResult<&'a v2::CountSpec> {
    match (count, subject) {
        (Some(c), v2::SubjectRef::Player(p)) if *p == actor => Ok(c),
        (Some(c), v2::SubjectRef::Counted { filter, .. })
            if is_plain_generic_card_filter(filter) =>
        {
            Ok(c)
        }
        (None, v2::SubjectRef::Counted { filter, count: c })
            if is_plain_generic_card_filter(filter) =>
        {
            Ok(c)
        }
        _ => Err(LoweringError::Unsupported(err_code)),
    }
}

/// Lower `Effect::ExileAllButBottom { player, keep_count, face_down }`.
pub(crate) fn lower_exile_all_but_bottom(
    player: v2::PlayerRef,
    keep_count: &v2::ValueExpr,
    face_down: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    effect::register_value_expr_player_targets(keep_count, acc, ctx)?;
    let keep = value::lower_value_expr(keep_count, ctx)?;
    let players = atoms::lower_player_ref(player, acc, ctx)?;
    let moved_slot = ctx.alloc_binding()?;
    let mut spec = ZoneOpSpec::move_all(
        ObjectQuery::ZoneScan {
            zone: QueryZone::Library(Box::new(players)),
            filter: Box::new(EngineObjectFilter::any()),
            slice: QuerySlice::AllButBottom(Box::new(keep)),
        },
        EngineZoneDest::Exile {
            face_down,
            viewer: None,
            link_to_source: ctx.link_exiles_to_source,
            delayed_return: None,
            link_group: None,
        },
    );
    spec.bind_moved = Some(moved_slot);
    acc.push(Instruction::ZoneOp(Box::new(spec)));
    ctx.last_moved_binding = Some(moved_slot);
    Ok(())
}

/// Lower `Effect::ExileOrRevealUntil` (e.g., Tasha's Hideous Laughter, Dream Harvest, Thought Dissector).
#[allow(clippy::too_many_arguments)]
pub(crate) fn lower_exile_or_reveal_until(
    actor: v2::PlayerRef,
    target_player: v2::PlayerRef,
    reveal_only: bool,
    until_filter: Option<&v2::ObjectFilter>,
    until_count: Option<&v2::ValueExpr>,
    or_total_cards: Option<&v2::ValueExpr>,
    until_total_mv: Option<&v2::ValueExpr>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let lib_owner = if matches!(target_player, v2::PlayerRef::ThatPlayer) {
        actor
    } else {
        target_player
    };
    let players = atoms::lower_player_ref(lib_owner, acc, ctx)?;
    let mut matched_filter_for_split: Option<EngineObjectFilter> = None;
    let slice = if let Some(mv_expr) = until_total_mv {
        effect::register_value_expr_player_targets(mv_expr, acc, ctx)?;
        let mv = value::lower_value_expr(mv_expr, ctx)?;
        QuerySlice::UntilTotalManaValue(Box::new(mv))
    } else if let Some(flt) = until_filter {
        effect::register_filter_player_targets(flt, acc, ctx)?;
        let ef = filter::lower_object_filter(flt, ctx)?;
        let cnt = match until_count {
            Some(c) => {
                effect::register_value_expr_player_targets(c, acc, ctx)?;
                value::lower_value_expr(c, ctx)?
            }
            None => EngineValueExpr::literal(1),
        };
        let max_cards = match or_total_cards {
            Some(m) => {
                effect::register_value_expr_player_targets(m, acc, ctx)?;
                matched_filter_for_split = Some(ef);
                Some(Box::new(value::lower_value_expr(m, ctx)?))
            }
            None => None,
        };
        QuerySlice::UntilMatch {
            filter: Box::new(ef),
            count: Box::new(cnt),
            include_non_matches: true,
            max_cards,
        }
    } else {
        return Err(LoweringError::Unsupported(
            "v2:stage4c:effect-exile-or-reveal-until",
        ));
    };

    let dest = if reveal_only {
        EngineZoneDest::RevealOnly
    } else {
        EngineZoneDest::Exile {
            face_down: false,
            viewer: None,
            link_to_source: ctx.link_exiles_to_source,
            delayed_return: None,
            link_group: None,
        }
    };
    let moved_slot = ctx.alloc_binding()?;
    let mut spec = ZoneOpSpec::move_all(
        ObjectQuery::ZoneScan {
            zone: QueryZone::Library(Box::new(players)),
            filter: Box::new(EngineObjectFilter::any()),
            slice,
        },
        dest,
    );
    spec.bind_moved = Some(moved_slot);
    acc.push(Instruction::ZoneOp(Box::new(spec)));

    if reveal_only && let Some(match_ef) = matched_filter_for_split {
        let matched_slot = ctx.alloc_binding()?;
        let rest_slot = ctx.alloc_binding()?;
        let mut bind_matched = ZoneOpSpec::move_all(
            ObjectQuery::filtered(ObjectQuery::Bound(moved_slot), match_ef),
            EngineZoneDest::None,
        );
        bind_matched.bind_moved = Some(matched_slot);
        acc.push(Instruction::ZoneOp(Box::new(bind_matched)));

        let mut bind_rest = ZoneOpSpec::move_all(
            ObjectQuery::difference(
                ObjectQuery::Bound(moved_slot),
                ObjectQuery::Bound(matched_slot),
            ),
            EngineZoneDest::None,
        );
        bind_rest.bind_moved = Some(rest_slot);
        acc.push(Instruction::ZoneOp(Box::new(bind_rest)));

        ctx.last_moved_binding = Some(matched_slot);
        ctx.last_unchosen_binding = Some(rest_slot);
    } else {
        ctx.last_moved_binding = Some(moved_slot);
    }
    if reveal_only {
        ctx.last_reveal_binding = ctx.last_moved_binding;
        ctx.last_look_or_reveal_binding = ctx.last_moved_binding;
    }
    Ok(())
}

/// Lower `Effect::ExileFromLibraryPosition` (e.g., The Temporal Anchor, Breeches, Brazen Plunderer).
pub(crate) fn lower_exile_from_library_position(
    actor: v2::PlayerRef,
    zone: &v2::ZoneRef,
    position: v2::LibraryPosition,
    count: &v2::CountSpec,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if zone.zone != v2::ZoneKind::Library || count.up_to || count.any_number {
        return Err(LoweringError::Unsupported(
            "v2:stage4c:effect-exile-from-library-position",
        ));
    }
    effect::register_value_expr_player_targets(&count.count, acc, ctx)?;
    let n = value::lower_value_expr(&count.count, ctx)?;
    let slice = match position {
        v2::LibraryPosition::Top => QuerySlice::Top(Box::new(n)),
        v2::LibraryPosition::Bottom => QuerySlice::Bottom(Box::new(n)),
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:stage4c:effect-exile-from-library-position",
            ));
        }
    };
    let players = lower_zone_owner_selector(zone.owner, actor, acc, ctx)?;
    let moved_slot = ctx.alloc_binding()?;
    let mut spec = ZoneOpSpec::move_all(
        ObjectQuery::ZoneScan {
            zone: QueryZone::Library(Box::new(players)),
            filter: Box::new(EngineObjectFilter::any()),
            slice,
        },
        EngineZoneDest::Exile {
            face_down: false,
            viewer: None,
            link_to_source: true,
            delayed_return: None,
            link_group: None,
        },
    );
    spec.bind_moved = Some(moved_slot);
    acc.push(Instruction::ZoneOp(Box::new(spec)));
    ctx.last_moved_binding = Some(moved_slot);
    Ok(())
}

/// Lower `Effect::ReorderGraveyard` (e.g., Search for Survivors, Fossil Find).
pub(crate) fn lower_reorder_graveyard(
    actor: v2::PlayerRef,
    graveyard: &v2::ZoneRef,
    _at_random: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if graveyard.zone != v2::ZoneKind::Graveyard {
        return Err(LoweringError::Unsupported("v2:effect-reorder-graveyard"));
    }
    let players = lower_zone_owner_selector(graveyard.owner, actor, acc, ctx)?;
    let spec = ZoneOpSpec::move_all(
        ObjectQuery::ZoneScan {
            zone: QueryZone::Graveyard(Box::new(players)),
            filter: Box::new(EngineObjectFilter::any()),
            slice: QuerySlice::All,
        },
        EngineZoneDest::None,
    );
    acc.push(Instruction::ZoneOp(Box::new(spec)));
    Ok(())
}

fn lower_zone_owner_selector(
    owner: v2::ZoneOwner,
    fallback_actor: v2::PlayerRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<PlayerSelector> {
    let pref = match owner {
        v2::ZoneOwner::Default => fallback_actor,
        v2::ZoneOwner::You => v2::PlayerRef::You,
        v2::ZoneOwner::EachPlayer => v2::PlayerRef::EachPlayer,
        v2::ZoneOwner::Opponents | v2::ZoneOwner::Opponent => v2::PlayerRef::EachOpponent,
        v2::ZoneOwner::ThoseOpponents => v2::PlayerRef::ThatPlayer,
        v2::ZoneOwner::ThosePlayers => v2::PlayerRef::ThatPlayer,
        v2::ZoneOwner::TargetPlayer => v2::PlayerRef::TargetPlayer,
        v2::ZoneOwner::TargetOpponent => v2::PlayerRef::TargetOpponent,
        v2::ZoneOwner::TargetPlayers(n) | v2::ZoneOwner::TargetOpponents(n) => {
            if n == 0 {
                return Err(LoweringError::Unsupported("v2:zone-owner-unsupported"));
            }
            let opponents_only = matches!(owner, v2::ZoneOwner::TargetOpponents(_));
            let bind_to = ctx.alloc_binding()?;
            acc.register_multi_slot(spellwake_engine::program::TargetSlotSpec::new(
                spellwake_engine::program::SingleTargetKind::Player { opponents_only },
                spellwake_engine::program::TargetBound::Fixed(u16::from(n)),
                spellwake_engine::program::TargetBound::Fixed(u16::from(n)),
                bind_to,
            ))?;
            return Ok(PlayerSelector::Bound(bind_to));
        }
        v2::ZoneOwner::ThatPlayer => v2::PlayerRef::ThatPlayer,
        v2::ZoneOwner::DefendingPlayer => v2::PlayerRef::DefendingPlayer,
        v2::ZoneOwner::ItsController => v2::PlayerRef::ItsController,
        v2::ZoneOwner::ItsOwner => v2::PlayerRef::ItsOwner,
        _ => return Err(LoweringError::Unsupported("v2:zone-owner-unsupported")),
    };
    atoms::lower_player_ref(pref, acc, ctx)
}

fn subject_has_in_chosen_pile(subject: &v2::SubjectRef) -> bool {
    match subject {
        v2::SubjectRef::All(f)
        | v2::SubjectRef::Group(f)
        | v2::SubjectRef::Each(f)
        | v2::SubjectRef::Counted { filter: f, .. } => f
            .predicates
            .iter()
            .any(|p| matches!(p, v2::FilterPredicate::InChosenPile)),
        _ => false,
    }
}

/// True when an `Optional` body is `[Move(any_number), Move(TheRest)]` (e.g. Search for Blex),
/// where choosing 0 cards in the first prompt already expresses the "may" and moving the rest
/// is unconditional per CR.
pub(crate) fn is_optional_any_number_move_with_rest(body: &[v2::Effect]) -> bool {
    matches!(
        body,
        [
            v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Move,
                count: Some(v2::CountSpec {
                    any_number: true,
                    ..
                }),
                ..
            },
            v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Move,
                subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::TheRest),
                ..
            },
        ]
    )
}

pub(crate) fn is_repeat_process_once_effect(eff: &v2::Effect) -> bool {
    matches!(
        eff,
        v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::RepeatProcessOnce),
            ..
        }
    )
}

pub(crate) fn is_bare_repeat_process_effect(eff: &v2::Effect) -> bool {
    matches!(
        eff,
        v2::Effect::RepeatProcess {
            until: None,
            count: None,
            any_number: false,
            for_filters,
        } if for_filters.is_empty()
    )
}

/// Lower `[setup..., StartingWith(start_player, [PromptChoice(EachPlayer, OneOfThem(1)), Move(EachPlayer, It -> Battlefield under ThatPlayer)]), RepeatProcess(until: AllExiledCardsChosen)]`
/// (e.g. Thieves' Auction): executes `setup` once to populate the exiled pool, then loops in turn order
/// starting with `start_player` until every card exiled that way has left exile.
pub(crate) fn try_lower_repeat_exiled_pool_round_robin(
    process: &[v2::Effect],
    until_cond: &v2::ConditionExpr,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if !matches!(
        until_cond,
        v2::ConditionExpr::Flag(v2::ConditionFlag::AllExiledCardsChosen)
    ) {
        return Ok(false);
    }
    let Some((
        v2::Effect::StartingWith {
            player: start_player,
            body: start_body,
        },
        prefix,
    )) = process.split_last()
    else {
        return Ok(false);
    };
    if prefix.is_empty() {
        return Ok(false);
    }
    let [
        v2::Effect::PromptChoice {
            chooser: v2::PlayerRef::EachPlayer,
            kind: v2::ChoiceKind::ChooseObject(v2::SubjectRef::OneOfThem(v2::ValueExpr::Const(1))),
        },
        v2::Effect::ZoneOp {
            actor: v2::PlayerRef::EachPlayer,
            op: v2::ZoneOpKind::Move,
            subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
            from,
            to: Some(dest),
            modifiers,
            except: None,
            count: None,
        },
    ] = start_body.as_slice()
    else {
        return Ok(false);
    };
    if !from.is_empty()
        || dest.zone != v2::ZoneKind::Battlefield
        || !matches!(
            dest.under_control,
            Some(v2::ZoneOwner::ThatPlayer | v2::ZoneOwner::Default) | None
        )
    {
        return Ok(false);
    }
    let players_order = match start_player {
        v2::PlayerRef::You => PlayerSelector::Union(vec![
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            PlayerSelector::Group(spellwake_engine::program::AffectedPlayers::EachOpponent),
        ]),
        v2::PlayerRef::ActivePlayer => {
            PlayerSelector::Group(spellwake_engine::program::AffectedPlayers::EachPlayer)
        }
        _ => return Ok(false),
    };

    effect::lower_effects_into(prefix, acc, ctx)?;
    let Some(exiled_slot) = ctx.last_moved_binding else {
        return Ok(false);
    };
    let remaining_exiled = ObjectQuery::BoundFiltered {
        binding: exiled_slot,
        filter: Box::new(spellwake_engine::program::ObjectFilter::any()),
    };
    let player_slot = ctx.alloc_binding()?;
    let per_player_move = Instruction::ZoneOp(Box::new(ZoneOpSpec::simple(
        remaining_exiled.clone(),
        ZoneSelection::Prompt {
            chooser: PlayerSelector::Bound(player_slot),
            min: Box::new(EngineValueExpr::literal(1)),
            max: Box::new(EngineValueExpr::literal(1)),
            constraint: None,
            category: ChoiceCategory::Generic,
            hidden: false,
        },
        EngineZoneDest::Battlefield {
            controller: ZoneController::Player(Box::new(PlayerSelector::Bound(player_slot))),
            tapped: modifiers.tapped,
            attacking: modifiers.attacking,
            transformed: modifiers.transformed,
            face_down: None,
            entering_counters: Vec::new(),
            attach_to: None,
        },
    )));
    let round_body = ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::ForEachPlayerQuery {
            selector: Box::new(players_order),
            bind_player: player_slot,
            body: Box::new(ExecutableBody::new(BodyTarget::None, vec![per_player_move])),
        }],
    );
    acc.push(Instruction::RepeatLoop(Box::new(
        spellwake_engine::program::RepeatLoopSpec {
            body: round_body,
            count: None,
            continue_if: Some(EngineConditionExpr::NonEmpty(Box::new(remaining_exiled))),
            check_before_first: true,
            optional_repeat_by: None,
            reset_continue_slot: None,
            player_rebind: None,
            max_iterations: 256,
            completed_iterations: 0,
        },
    )));
    Ok(true)
}
