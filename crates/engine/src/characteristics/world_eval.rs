//! Pure world-snapshot evaluator for [`ResolutionCondition`] and [`ValueExpr`], shared by
//! trigger intervening-if checks (`TriggerCondition::Eval`) and static continuous abilities
//! (`StaticSourceCondition::Eval`).
use super::{CharacteristicState, Color, ObjectCharacteristics};
use crate::{
    combat::{BlockStatus, CombatState},
    effects::CounterKind,
    life::LifeState,
    object_identity::{CardId, GameObjects, ObjectId, ObjectZone},
    priority::SeatId,
    program::{
        AttachedCountKind, CardType, CombatFilter, ControllerFilter, CounterSubjectRef,
        DynamicBoundValue, DynamicStatAnchor, EventValueKind, FilterStatKind, ManaValueFilter,
        MatchObjectRef, ObjectClause, ObjectFilter, ObjectFilterFlags, ObjectStatKind,
        PlayerStatExpr, PowerFilter, Program, RelationReference, ResolutionCondition,
        ResolvingPlayer, SharedObjectProperty, SourceRelation, SourceStateExpr, ToughnessFilter,
        ValueExpr, ValueObjectRef, ValueZone,
    },
    targets::TargetRef,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeId, names::NameRules};
use std::collections::{BTreeMap, BTreeSet};

/// Typed non-creature subtype key for CR 205.3 distinct non-creature subtype counting (e.g. Subgoyf).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum NonCreatureSubtype {
    Land(crate::land::LandType),
    Spell(crate::program::SpellSubtype),
    Artifact(crate::program::ArtifactSubtype),
    Enchantment(crate::program::EnchantmentSubtype),
    Planeswalker(crate::program::PlaneswalkerSubtype),
    Planar(crate::program::PlanarSubtype),
}

/// Insert every current non-creature subtype of `obj` into `out`.
pub(crate) fn collect_non_creature_subtypes(
    obj: &ObjectCharacteristics,
    out: &mut BTreeSet<NonCreatureSubtype>,
) {
    out.extend(
        obj.current_land_subtypes
            .iter()
            .copied()
            .map(NonCreatureSubtype::Land),
    );
    out.extend(
        obj.current_spell_subtypes
            .iter()
            .copied()
            .map(NonCreatureSubtype::Spell),
    );
    out.extend(
        obj.current_artifact_subtypes
            .iter()
            .copied()
            .map(NonCreatureSubtype::Artifact),
    );
    out.extend(
        obj.current_enchantment_subtypes
            .iter()
            .copied()
            .map(NonCreatureSubtype::Enchantment),
    );
    out.extend(
        obj.current_planeswalker_subtypes
            .iter()
            .copied()
            .map(NonCreatureSubtype::Planeswalker),
    );
    out.extend(
        obj.current_planar_subtypes
            .iter()
            .copied()
            .map(NonCreatureSubtype::Planar),
    );
    match obj.attachment_kind {
        Some(crate::attachment::AttachmentKind::Aura(_)) => {
            out.insert(NonCreatureSubtype::Enchantment(
                crate::program::EnchantmentSubtype::Aura,
            ));
        }
        Some(crate::attachment::AttachmentKind::Equipment) => {
            out.insert(NonCreatureSubtype::Artifact(
                crate::program::ArtifactSubtype::Equipment,
            ));
        }
        Some(crate::attachment::AttachmentKind::Fortification) => {
            out.insert(NonCreatureSubtype::Artifact(
                crate::program::ArtifactSubtype::Fortification,
            ));
        }
        None => {}
    }
}

/// Borrowed immutable world cut shared by static characteristic evaluation and trigger discovery.
#[derive(Clone, Copy)]
pub(crate) struct WorldEvalCtx<'a> {
    pub active_player: SeatId,
    pub step: Option<crate::turn::Step>,
    pub participants: &'a [SeatId],
    pub life: Option<&'a LifeState>,
    pub combat: Option<&'a CombatState>,
    pub cards: &'a GameObjects,
    pub programs: &'a BTreeMap<CardId, Program>,
    pub state: &'a CharacteristicState,
    pub objects: &'a BTreeMap<ObjectId, ObjectCharacteristics>,
    pub source: ObjectId,
    pub controller: SeatId,
    pub name_rules: &'a NameRules,
    pub trigger_subject: Option<ObjectId>,
    pub related_player: Option<SeatId>,
    pub defending_player: Option<SeatId>,
    pub mana: Option<&'a BTreeMap<(SeatId, crate::mana::ManaType), RulesInteger>>,
}

/// Read printed metadata for `id` from `cards` and `programs`, if present.
pub(crate) fn printing_metadata_for<'a>(
    id: ObjectId,
    cards: &GameObjects,
    programs: &'a BTreeMap<CardId, Program>,
) -> Option<&'a crate::program::PrintingMetadata> {
    let cid = cards.get(id)?.card_id()?;
    programs.get(&cid)?.printing_metadata.as_deref()
}

/// Evaluate printing-metadata and Tabletop Honor System `ObjectStatKind` variants.
/// Returns `Some(value)` when `stat` belongs to this family, `None` otherwise.
pub(crate) fn eval_printing_or_tabletop_stat(
    stat: ObjectStatKind,
    id: ObjectId,
    meta: Option<&crate::program::PrintingMetadata>,
    state: &CharacteristicState,
) -> Option<RulesInteger> {
    match stat {
        ObjectStatKind::LinesOfRulesText => Some(RulesInteger::from_usize(
            meta.map_or(0, |m| m.lines_of_rules_text()),
        )),
        ObjectStatKind::LinesOfFlavorText => Some(RulesInteger::from_usize(
            meta.map_or(0, |m| m.lines_of_flavor_text()),
        )),
        ObjectStatKind::CapitalLettersInRulesText => Some(RulesInteger::from_usize(
            meta.map_or(0, |m| m.capital_letters_in_rules_text()),
        )),
        ObjectStatKind::PunctuationMarksInTextBox => Some(RulesInteger::from_usize(
            meta.map_or(0, |m| m.punctuation_marks_in_text_box()),
        )),
        ObjectStatKind::MaxNumberInTextBox => Some(RulesInteger::from(
            meta.map_or(0, |m| m.max_number_in_text_box()),
        )),
        ObjectStatKind::RefersToAnyCounter => Some(RulesInteger::from(i64::from(
            meta.is_some_and(|m| m.refers_to_any_counter()),
        ))),
        ObjectStatKind::ChecklistAllMarked => Some(RulesInteger::from(i64::from(
            state
                .ext
                .checklist_unmarked_types
                .get(&id)
                .is_some_and(|mask| mask.is_empty()),
        ))),
        ObjectStatKind::HasHat => {
            let has = state.tabletop.objects_with_hat.contains(&id)
                || meta.is_some_and(|m| m.has_art_tag("hat"));
            Some(RulesInteger::from(i64::from(has)))
        }
        ObjectStatKind::HeldAboveBattlefield => Some(RulesInteger::from(i64::from(
            state.tabletop.held_above_battlefield.contains(&id),
        ))),
        ObjectStatKind::HandsTouchingCount => Some(RulesInteger::from(i64::from(
            state
                .tabletop
                .hands_touching_object
                .get(&id)
                .copied()
                .unwrap_or(0),
        ))),
        ObjectStatKind::DiceInStack => Some(RulesInteger::from(i64::from(
            state.tabletop.dice_in_stack.get(&id).copied().unwrap_or(0),
        ))),
        ObjectStatKind::ArtCracksCovered => Some(RulesInteger::from(i64::from(
            state.tabletop.art_cracks_covered.contains(&id),
        ))),
        ObjectStatKind::SignaturesCount => Some(RulesInteger::from(i64::from(
            state
                .tabletop
                .signatures_on_object
                .get(&id)
                .copied()
                .unwrap_or(0),
        ))),
        ObjectStatKind::UntouchedItemsInArtCount => Some(RulesInteger::from(i64::from(
            state
                .tabletop
                .untouched_items_in_art
                .get(&id)
                .copied()
                .unwrap_or(0),
        ))),
        ObjectStatKind::StoredDieResultsCount => {
            Some(RulesInteger::from_usize(state.stored_die_results(id).len()))
        }
        ObjectStatKind::StoredDieResultAt(index) => {
            let val = usize::from(index)
                .checked_sub(1)
                .and_then(|idx| state.stored_die_results(id).get(idx))
                .map_or(0, |&(_, v)| i64::from(v));
            Some(RulesInteger::from(val))
        }
        ObjectStatKind::BingoRowsCompleted => Some(RulesInteger::from(i64::from(
            state.bingo_rows_completed(id),
        ))),
        ObjectStatKind::HasRarityMask(mask) => {
            let ok = meta
                .and_then(|m| m.rarity)
                .is_some_and(|r| (r.mask_bit() & mask) != 0);
            Some(RulesInteger::from(i64::from(ok)))
        }
        _ => None,
    }
}

pub(crate) fn eval_tabletop_flag(
    flag: crate::program::TabletopPlayerFlag,
    seat: SeatId,
    state: &CharacteristicState,
) -> bool {
    match flag {
        crate::program::TabletopPlayerFlag::WearingHat => {
            state.tabletop.wearing_hat_seats.contains(&seat)
        }
        crate::program::TabletopPlayerFlag::Standing => {
            state.tabletop.standing_seats.contains(&seat)
        }
        crate::program::TabletopPlayerFlag::Eating => state.tabletop.eating_seats.contains(&seat),
        crate::program::TabletopPlayerFlag::TouchingOwnHand => {
            state.tabletop.touching_own_hand_seats.contains(&seat)
        }
        crate::program::TabletopPlayerFlag::MoreDifferentGenderInRoom => state
            .tabletop
            .more_different_gender_in_room_seats
            .contains(&seat),
    }
}

pub(crate) fn eval_tabletop_metric(
    metric: crate::program::TabletopPlayerMetric,
    seat: SeatId,
    state: &CharacteristicState,
) -> i64 {
    match metric {
        crate::program::TabletopPlayerMetric::AgeYears => i64::from(
            state
                .tabletop
                .player_age_years
                .get(&seat)
                .copied()
                .unwrap_or(0),
        ),
        crate::program::TabletopPlayerMetric::AgeDecades => i64::from(
            state
                .tabletop
                .player_age_years
                .get(&seat)
                .copied()
                .unwrap_or(0)
                / 10,
        ),
        crate::program::TabletopPlayerMetric::HeightHalfFeet => i64::from(
            state
                .tabletop
                .player_height_half_feet
                .get(&seat)
                .copied()
                .unwrap_or(0),
        ),
        crate::program::TabletopPlayerMetric::ShoeSizeHalves => i64::from(
            state
                .tabletop
                .player_shoe_size_halves
                .get(&seat)
                .copied()
                .unwrap_or(0),
        ),
        crate::program::TabletopPlayerMetric::GamesLostSinceLastWin => i64::from(
            state
                .tabletop
                .games_lost_since_last_win
                .get(&seat)
                .copied()
                .unwrap_or(0),
        ),
        crate::program::TabletopPlayerMetric::PeopleWhoHighFived => i64::from(
            state
                .tabletop
                .people_who_high_fived
                .get(&seat)
                .copied()
                .unwrap_or(0),
        ),
        crate::program::TabletopPlayerMetric::MagicBrandedItemsWorn => i64::from(
            state
                .tabletop
                .magic_branded_items_worn
                .get(&seat)
                .copied()
                .unwrap_or(0),
        ),
        crate::program::TabletopPlayerMetric::VisibleRoomItem(item) => i64::from(
            state
                .tabletop
                .visible_from_seat
                .get(&(seat, item))
                .copied()
                .unwrap_or(0),
        ),
    }
}

pub(crate) fn eval_single_player_won_most_games_today(
    participants: &[SeatId],
    state: &CharacteristicState,
) -> bool {
    let mut best: u32 = 0;
    let mut leaders: usize = 0;
    for &seat in participants {
        let wins = state
            .tabletop
            .games_won_today
            .get(&seat)
            .copied()
            .unwrap_or(0);
        if wins > best {
            best = wins;
            leaders = 1;
        } else if wins == best && wins > 0 {
            leaders += 1;
        }
    }
    best > 0 && leaders == 1
}

pub(crate) fn eval_height_comparison(
    seat: SeatId,
    other: Option<SeatId>,
    participants: &[SeatId],
    taller: bool,
    state: &CharacteristicState,
) -> bool {
    let Some(&my_h) = state.tabletop.player_height_mm.get(&seat) else {
        return false;
    };
    let cmp = |opp_h: u32| if taller { my_h > opp_h } else { my_h < opp_h };
    match other {
        Some(o) => state
            .tabletop
            .player_height_mm
            .get(&o)
            .is_some_and(|&h| cmp(h)),
        None => participants.iter().any(|&p| {
            p != seat
                && state
                    .tabletop
                    .player_height_mm
                    .get(&p)
                    .is_some_and(|&h| cmp(h))
        }),
    }
}

// Internal world-eval helper taking the borrowed game tables directly to avoid an extra wrapper struct.
#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_printing_predicate_on_object(
    subject_id: ObjectId,
    source_id: ObjectId,
    controller: SeatId,
    predicate: &crate::program::ObjectPrintingPredicate,
    cards: &GameObjects,
    programs: &BTreeMap<CardId, Program>,
    state: &CharacteristicState,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
) -> bool {
    let meta = printing_metadata_for(subject_id, cards, programs);
    match predicate {
        crate::program::ObjectPrintingPredicate::ArtBy(expected) => {
            let target_artist = expected
                .as_deref()
                .or_else(|| state.entry_chosen_text(source_id));
            match (target_artist, meta.and_then(|m| m.artist.as_deref())) {
                (Some(want), Some(have)) => have.eq_ignore_ascii_case(want),
                _ => false,
            }
        }
        crate::program::ObjectPrintingPredicate::HasWatermark(expected) => {
            let target_wm = expected
                .as_deref()
                .or_else(|| state.entry_chosen_text(source_id));
            match (target_wm, meta.and_then(|m| m.watermark.as_deref())) {
                (Some(want), Some(have)) => have.eq_ignore_ascii_case(want),
                _ => false,
            }
        }
        crate::program::ObjectPrintingPredicate::HasArtTag(tag) => {
            meta.is_some_and(|m| m.has_art_tag(tag))
        }
        crate::program::ObjectPrintingPredicate::DoesntShareExpansionSymbolWithController {
            check_battlefield,
            check_graveyard,
        } => {
            let Some(subj_set) = state
                .effective_expansion_symbol(subject_id)
                .or_else(|| meta.and_then(|m| m.set_code.as_deref()))
            else {
                return true;
            };
            for (&oid, obj) in objects {
                if oid == subject_id {
                    continue;
                }
                let in_scope = (*check_battlefield
                    && obj.zone == ObjectZone::Battlefield
                    && obj.controller == Some(controller))
                    || (*check_graveyard && obj.zone == ObjectZone::Graveyard(controller));
                if in_scope
                    && let Some(other_set) = state.effective_expansion_symbol(oid).or_else(|| {
                        printing_metadata_for(oid, cards, programs)
                            .and_then(|m| m.set_code.as_deref())
                    })
                    && other_set.eq_ignore_ascii_case(subj_set)
                {
                    return false;
                }
            }
            true
        }
    }
}

/// CR 700.8: compute maximum bipartite matching of controlled creatures onto the four party roles
/// (`[Cleric, Rogue, Warrior, Wizard]`), returning an exact count in `0..=4`.
pub(crate) fn compute_party_size<'a>(
    creatures: impl Iterator<Item = &'a BTreeSet<CreatureTypeId>>,
    roles: [CreatureTypeId; 4],
) -> usize {
    // 16-state DP bitmask: bit `m` is set iff subset `m` of the 4 party roles is achievable.
    let mut reachable: u16 = 1; // empty set (mask 0)
    for subtypes in creatures {
        let mut role_bits: u8 = 0;
        for (i, role) in roles.iter().enumerate() {
            if subtypes.contains(role) {
                role_bits |= 1 << i;
            }
        }
        if role_bits == 0 {
            continue;
        }
        let prev = reachable;
        for mask in 0u8..16 {
            if (prev & (1u16 << mask)) != 0 {
                let mut avail = role_bits & !mask;
                while avail != 0 {
                    let bit = avail.isolate_lowest_one();
                    reachable |= 1u16 << (mask | bit);
                    avail &= !bit;
                }
            }
        }
        if (reachable & (1u16 << 0b1111)) != 0 {
            return 4;
        }
    }
    let mut best = 0usize;
    for mask in 1u8..16 {
        if (reachable & (1u16 << mask)) != 0 {
            best = best.max(mask.count_ones() as usize);
        }
    }
    best
}

/// Evaluate a world-evaluable [`ResolutionCondition`] against a borrowed world cut.
pub(crate) fn eval_world_condition(
    ctx: &WorldEvalCtx<'_>,
    condition: &ResolutionCondition,
) -> bool {
    let left = eval_world_value_expr(ctx, &condition.left);
    let right = eval_world_value_expr(ctx, &condition.right);
    condition.comparison.evaluate(&left, &right)
}

/// Optional trigger-time overlay for [`eval_world_condition_expr_with_overlay`].
#[derive(Clone, Copy, Default)]
pub(crate) struct TriggerEvalOverlay {
    pub previous_turn_casts: Option<crate::program::PreviousTurnCastCondition>,
    pub triggering_ability_is_mana: Option<bool>,
    pub entered_spell_x: Option<i64>,
    pub die_roll_result: Option<u16>,
}

/// Evaluate any world-evaluable [`crate::toolbox::ConditionExpr`] against a borrowed world cut.
pub(crate) fn eval_world_condition_expr(
    ctx: &WorldEvalCtx<'_>,
    condition: &crate::toolbox::ConditionExpr,
) -> bool {
    eval_world_condition_expr_with_overlay(ctx, condition, TriggerEvalOverlay::default())
}

/// Evaluate a [`ValueExpr`] with trigger-time overlay substitutions applied recursively to all operands.
fn eval_world_value_expr_with_overlay(
    ctx: &WorldEvalCtx<'_>,
    expr: &ValueExpr,
    overlay: TriggerEvalOverlay,
) -> RulesInteger {
    if overlay.entered_spell_x.is_none() && overlay.die_roll_result.is_none() {
        return eval_world_value_expr(ctx, expr);
    }
    match expr {
        ValueExpr::EventValue(EventValueKind::EnteredKickerX) => overlay
            .entered_spell_x
            .map(RulesInteger::from)
            .unwrap_or_else(|| eval_world_value_expr(ctx, expr)),
        ValueExpr::EventValue(EventValueKind::LastDieRoll) => overlay
            .die_roll_result
            .map(|r| RulesInteger::from(i64::from(r)))
            .unwrap_or_else(|| eval_world_value_expr(ctx, expr)),
        ValueExpr::PlayerStat(PlayerStatExpr::DieRollResultNotStoredOnSource) => {
            let not_stored = overlay.die_roll_result.is_some_and(|val| {
                !ctx.state
                    .stored_die_results(ctx.source)
                    .iter()
                    .any(|&(_, stored)| stored == val)
            });
            RulesInteger::from(i64::from(not_stored))
        }
        ValueExpr::Scale {
            expr: inner,
            factor,
        } => eval_world_value_expr_with_overlay(ctx, inner, overlay).times(factor),
        ValueExpr::UnaryMath { expr: inner, op } => {
            let value = eval_world_value_expr_with_overlay(ctx, inner, overlay);
            op.evaluate(value).unwrap_or_else(|| 0.into())
        }
        ValueExpr::Add(a, b) => eval_world_value_expr_with_overlay(ctx, a, overlay)
            .plus(&eval_world_value_expr_with_overlay(ctx, b, overlay)),
        ValueExpr::Sub(a, b) => eval_world_value_expr_with_overlay(ctx, a, overlay)
            .minus(&eval_world_value_expr_with_overlay(ctx, b, overlay)),
        ValueExpr::Mul(a, b) => eval_world_value_expr_with_overlay(ctx, a, overlay)
            .times(&eval_world_value_expr_with_overlay(ctx, b, overlay)),
        ValueExpr::Conditional {
            left,
            comparison,
            right,
            then_value,
            else_value,
        } => {
            let lhs = eval_world_value_expr_with_overlay(ctx, left, overlay);
            let rhs = eval_world_value_expr_with_overlay(ctx, right, overlay);
            if comparison.evaluate(&lhs, &rhs) {
                eval_world_value_expr_with_overlay(ctx, then_value, overlay)
            } else {
                eval_world_value_expr_with_overlay(ctx, else_value, overlay)
            }
        }
        _ => eval_world_value_expr(ctx, expr),
    }
}

/// Evaluate any world-evaluable [`crate::toolbox::ConditionExpr`] with an optional trigger overlay.
pub(crate) fn eval_world_condition_expr_with_overlay(
    ctx: &WorldEvalCtx<'_>,
    condition: &crate::toolbox::ConditionExpr,
    overlay: TriggerEvalOverlay,
) -> bool {
    use crate::toolbox::ConditionExpr;
    match condition {
        ConditionExpr::Always(v) => *v,
        ConditionExpr::Compare { left, op, right } => {
            let lhs = eval_world_value_expr_with_overlay(ctx, left, overlay);
            let rhs = eval_world_value_expr_with_overlay(ctx, right, overlay);
            op.evaluate(&lhs, &rhs)
        }
        ConditionExpr::Resolution(rc) => {
            if overlay.entered_spell_x.is_some() || overlay.die_roll_result.is_some() {
                let lhs = eval_world_value_expr_with_overlay(ctx, &rc.left, overlay);
                let rhs = eval_world_value_expr_with_overlay(ctx, &rc.right, overlay);
                rc.comparison.evaluate(&lhs, &rhs)
            } else {
                eval_world_condition(ctx, rc)
            }
        }
        ConditionExpr::And(cs) => cs
            .iter()
            .all(|c| eval_world_condition_expr_with_overlay(ctx, c, overlay)),
        ConditionExpr::Or(cs) => cs
            .iter()
            .any(|c| eval_world_condition_expr_with_overlay(ctx, c, overlay)),
        ConditionExpr::Not(c) => !eval_world_condition_expr_with_overlay(ctx, c, overlay),
        ConditionExpr::RoomDoorUnlocked(half) => ctx
            .state
            .unlocked_doors
            .get(&ctx.source)
            .is_some_and(|doors| doors.is_unlocked(*half)),
        ConditionExpr::ClassLevel { op, level } => {
            let current = RulesInteger::from(i64::from(
                ctx.state
                    .class_levels
                    .get(&ctx.source)
                    .copied()
                    .unwrap_or(1),
            ));
            let target = RulesInteger::from(i64::from(*level));
            op.evaluate(&current, &target)
        }
        ConditionExpr::SelectorCount {
            selector,
            op,
            count,
        } => {
            let battlefield: BTreeSet<ObjectId> = ctx
                .objects
                .values()
                .filter(|o| o.zone == ObjectZone::Battlefield)
                .map(|o| o.object)
                .collect();
            let actual = super::evaluation::count_matching(
                selector,
                ctx.source,
                ctx.controller,
                ctx.objects,
                &battlefield,
                ctx.name_rules,
                ctx.combat,
                Some(ctx.state),
                Some(ctx.participants),
            );
            let target = RulesInteger::from(i64::from(*count));
            op.evaluate(&actual, &target)
        }
        ConditionExpr::AttachedHostMatches(selector) => ctx
            .objects
            .get(&ctx.source)
            .and_then(|src| match src.attached_to {
                Some(TargetRef::Object(host)) => Some(host),
                _ => None,
            })
            .is_some_and(|host| {
                let battlefield: BTreeSet<ObjectId> = ctx
                    .objects
                    .values()
                    .filter(|o| o.zone == ObjectZone::Battlefield)
                    .map(|o| o.object)
                    .collect();
                super::evaluation::select_affected(
                    selector,
                    ctx.source,
                    ctx.controller,
                    ctx.objects,
                    &battlefield,
                    ctx.name_rules,
                    ctx.combat,
                    Some(ctx.state),
                    Some(ctx.cards),
                )
                .contains(&host)
            }),
        ConditionExpr::PreviousTurnCasts(expected) => {
            overlay.previous_turn_casts == Some(*expected)
        }
        ConditionExpr::TriggeringAbilityNotMana => overlay.triggering_ability_is_mana != Some(true),
        ConditionExpr::ControlsMeldPair => false,
        ConditionExpr::PlayerCount {
            selector,
            op,
            count,
        } => {
            let seats = eval_world_player_selector(ctx, selector);
            let actual = RulesInteger::from_usize(seats.len());
            let target = RulesInteger::from(i64::from(*count));
            op.evaluate(&actual, &target)
        }
        ConditionExpr::ControlsSameNameCount { filter, minimum } => {
            let needed = usize::from(*minimum);
            let mut counts: BTreeMap<spellwake_contracts::names::EnglishCardName, usize> =
                BTreeMap::new();
            ctx.objects
                .values()
                .filter(|p| {
                    p.zone == ObjectZone::Battlefield
                        && p.controller == Some(ctx.controller)
                        && matches_world_object_filter(ctx, **filter, p)
                })
                .any(|p| {
                    ctx.name_rules
                        .comparison_forms(&p.current_names)
                        .into_iter()
                        .any(|name| {
                            let entry = counts.entry(name.clone()).or_insert(0usize);
                            *entry += 1;
                            *entry >= needed
                        })
                })
        }
        ConditionExpr::AnyOpponentLostLifeAtLeast(min) => {
            let target = RulesInteger::from(i64::from(*min));
            ctx.state.life_lost_this_turn.iter().any(|(&seat, amount)| {
                ctx.state
                    .is_opponent_of(ctx.participants, ctx.controller, seat)
                    && amount >= &target
            })
        }
        ConditionExpr::TurnDamageSources {
            source_filter,
            recipient_player,
            recipient_object,
            combat_only,
            min_count,
            min_damage,
        } => {
            let allowed_players: Option<BTreeSet<SeatId>> = recipient_player
                .as_deref()
                .map(|sel| eval_world_player_selector(ctx, sel).into_iter().collect());
            let allowed_objects: Option<BTreeSet<ObjectId>> =
                recipient_object.as_deref().map(|q| match q {
                    crate::toolbox::ObjectQuery::Source => {
                        if ctx.source != ObjectId::SENTINEL {
                            BTreeSet::from([ctx.source])
                        } else {
                            BTreeSet::new()
                        }
                    }
                    crate::toolbox::ObjectQuery::AttachedHost => ctx
                        .objects
                        .get(&ctx.source)
                        .and_then(|o| o.attached_to)
                        .and_then(|target| match target {
                            crate::targets::TargetRef::Object(oid) => Some(oid),
                            _ => None,
                        })
                        .into_iter()
                        .collect(),
                    crate::toolbox::ObjectQuery::TriggerSubject => {
                        ctx.trigger_subject.into_iter().collect()
                    }
                    crate::toolbox::ObjectQuery::ZoneScan {
                        zone: crate::toolbox::QueryZone::Battlefield,
                        filter,
                        ..
                    } => ctx
                        .objects
                        .iter()
                        .filter(|&(_, obj)| {
                            obj.zone == ObjectZone::Battlefield
                                && matches_world_object_filter(ctx, **filter, obj)
                        })
                        .map(|(&oid, _)| oid)
                        .collect(),
                    _ => BTreeSet::new(),
                });
            count_matching_turn_damage_sources(
                ctx.state,
                ctx.participants,
                ctx.objects,
                ctx.controller,
                ctx.source,
                source_filter,
                allowed_players.as_ref(),
                allowed_objects.as_ref(),
                *combat_only,
                *min_damage,
                Some(ctx.active_player),
                ctx.defending_player,
            ) >= usize::from(*min_count)
        }
        ConditionExpr::BoundBool(_)
        | ConditionExpr::ObjectHasBoundCounterKind { .. }
        | ConditionExpr::TargetIsPlayer
        | ConditionExpr::NonEmpty(_)
        | ConditionExpr::AllMatch { .. }
        | ConditionExpr::AnyMatch { .. }
        | ConditionExpr::HasTag { .. }
        | ConditionExpr::EachCouldExchangeBlockers { .. }
        | ConditionExpr::SpellWouldDestroy { .. }
        | ConditionExpr::AllShareCardType { .. }
        | ConditionExpr::AnyObjectHasActivatedAbility { .. } => false,
    }
}

pub(crate) fn resolve_world_player(
    ctx: &WorldEvalCtx<'_>,
    role: ResolvingPlayer,
) -> Option<SeatId> {
    match role {
        ResolvingPlayer::Controller => Some(ctx.controller),
        ResolvingPlayer::ActivePlayer => Some(ctx.active_player),
        ResolvingPlayer::ChallengeDeck => ctx.state.challenge_deck_seat,
        ResolvingPlayer::PersonOutsideTheGame => Some(
            ctx.state
                .tabletop_external_chooser_seat
                .unwrap_or(ctx.controller),
        ),
        ResolvingPlayer::EnchantedPlayer | ResolvingPlayer::AttachedHostController => {
            match ctx.state.attachments.get(&ctx.source) {
                Some(TargetRef::Player(seat)) => Some(*seat),
                Some(TargetRef::Object(host)) => ctx.objects.get(host).and_then(|o| o.controller),
                _ => None,
            }
        }
        ResolvingPlayer::UniqueRelatedPlayer => ctx.related_player,
        ResolvingPlayer::DefendingPlayer => ctx.defending_player,
        ResolvingPlayer::TargetController | ResolvingPlayer::TriggerSubjectController => ctx
            .trigger_subject
            .and_then(|id| ctx.objects.get(&id).and_then(|o| o.controller))
            .or(ctx.related_player),
        ResolvingPlayer::TargetOwner | ResolvingPlayer::TriggerSubjectOwner => ctx
            .trigger_subject
            .and_then(|id| ctx.objects.get(&id).map(|o| o.owner))
            .or(ctx.related_player),
        ResolvingPlayer::SourceChosenPlayer => {
            ctx.state.entry_player_choices.get(&ctx.source).copied()
        }
        ResolvingPlayer::SourceOwner => {
            ctx.objects.get(&ctx.source).map(|o| o.owner).or_else(|| {
                ctx.cards
                    .get(ctx.source)
                    .map(crate::object_identity::GameObject::owner)
            })
        }
        ResolvingPlayer::SourceController => ctx
            .objects
            .get(&ctx.source)
            .and_then(|o| o.controller)
            .or(Some(ctx.controller)),
        ResolvingPlayer::CombatDamageSourceController
        | ResolvingPlayer::HighestEntrantController
        | ResolvingPlayer::TriggeringAttackerController
        | ResolvingPlayer::TargetSpellController
        | ResolvingPlayer::ExiledTargetController
        | ResolvingPlayer::DestructionTargetController
        | ResolvingPlayer::TargetPlayer
        | ResolvingPlayer::ChosenPlayer
        | ResolvingPlayer::LoopPlayer
        | ResolvingPlayer::RandomOpponent
        | ResolvingPlayer::BoundObjectOwner(_)
        | ResolvingPlayer::BoundObjectController(_)
        | ResolvingPlayer::GiftRecipient => None,
    }
}

pub(crate) fn source_zone_matches(
    recorded: crate::program::SourceZoneFilter,
    required: crate::program::SourceZoneFilter,
) -> bool {
    use crate::program::SourceZoneFilter;
    if recorded == required {
        return true;
    }
    match required {
        SourceZoneFilter::HandOrGraveyard => matches!(
            recorded,
            SourceZoneFilter::Hand
                | SourceZoneFilter::Graveyard
                | SourceZoneFilter::OpponentGraveyard
                | SourceZoneFilter::AnyGraveyard
                | SourceZoneFilter::HandOrGraveyard
        ),
        SourceZoneFilter::AnyGraveyard => matches!(
            recorded,
            SourceZoneFilter::Graveyard
                | SourceZoneFilter::OpponentGraveyard
                | SourceZoneFilter::AnyGraveyard
        ),
        SourceZoneFilter::Exile => matches!(
            recorded,
            SourceZoneFilter::Exile
                | SourceZoneFilter::OpponentExile
                | SourceZoneFilter::LinkedExile
        ),
        _ => false,
    }
}

pub(crate) fn supertypes_from_mask(
    mask: crate::program::SupertypeMask,
) -> BTreeSet<crate::program::Supertype> {
    use crate::program::Supertype;
    let mut out = BTreeSet::new();
    if !mask.is_empty() {
        for kind in [
            Supertype::Basic,
            Supertype::Legendary,
            Supertype::Ongoing,
            Supertype::Snow,
            Supertype::World,
            Supertype::Elite,
            Supertype::Host,
            Supertype::Poly,
        ] {
            let single = BTreeSet::from([kind]);
            if !mask.matches_none(&single) {
                out.insert(kind);
            }
        }
    }
    out
}

pub(crate) fn colors_from_mask(mask: crate::program::ColorMask) -> BTreeSet<Color> {
    let mut out = BTreeSet::new();
    if !mask.is_empty() {
        for color in [
            Color::White,
            Color::Blue,
            Color::Black,
            Color::Red,
            Color::Green,
        ] {
            if mask.contains(color) {
                out.insert(color);
            }
        }
    }
    out
}

pub(crate) fn matches_compact_clause(
    clause: ObjectClause,
    types: crate::program::CardTypeMask,
    colors: crate::program::ColorMask,
    supertypes: crate::program::SupertypeMask,
    subtypes: &BTreeSet<CreatureTypeId>,
    artifact_subtypes: Option<&BTreeSet<crate::program::ArtifactSubtype>>,
) -> bool {
    use crate::program::{SingleSubtype, SubtypeFilter, Supertype};
    if clause.name_or_draft.is_some()
        || clause.name_contains.is_some()
        || clause.required_counter_kind.is_some()
        || clause.forbidden_counter_kind.is_some()
        || clause.attached_host.is_some()
        || clause.counter_put_not_removed_by_source.is_some()
        || clause.originally_printed_in_expansion.is_some()
        || clause.mana_cost_payable_by_spent_x
        || clause.name_rule.is_some()
        || clause.creature_size.is_some()
        || clause.printing.is_some()
        || clause.tabletop.is_some()
        || !clause.extra_flags.is_empty()
    {
        return false;
    }
    if !clause.any_types.is_empty() && (types.bits() & clause.any_types.bits()) == 0 {
        return false;
    }
    if (types.bits() & clause.required_types.bits()) != clause.required_types.bits() {
        return false;
    }
    if (types.bits() & clause.forbidden_types.bits()) != 0 {
        return false;
    }
    let super_set = supertypes_from_mask(supertypes);
    if !clause.required_supertypes.matches_all(&super_set)
        || !clause.forbidden_supertypes.matches_none(&super_set)
    {
        return false;
    }
    let color_set = colors_from_mask(colors);
    if !clause.color.matches(&color_set) {
        return false;
    }
    let subtype_ok = match clause.subtypes {
        SubtypeFilter::Any => true,
        SubtypeFilter::Has(ct) => subtypes.contains(&ct),
        SubtypeFilter::Lacks(ct) => !subtypes.contains(&ct),
        SubtypeFilter::AnyOf(cts) => cts.iter().any(|ct| subtypes.contains(ct)),
        SubtypeFilter::NoneOf(cts) => cts.iter().all(|ct| !subtypes.contains(ct)),
        SubtypeFilter::Artifact(art) => artifact_subtypes.is_some_and(|set| set.contains(&art)),
        SubtypeFilter::AnyOfList(list) => list.iter().any(|item| match item {
            SingleSubtype::Creature(ct) => subtypes.contains(ct),
            SingleSubtype::Artifact(art) => artifact_subtypes.is_some_and(|set| set.contains(art)),
            _ => false,
        }),
        SubtypeFilter::AllOfList(list) => list.iter().all(|item| match item {
            SingleSubtype::Creature(ct) => subtypes.contains(ct),
            SingleSubtype::Artifact(art) => artifact_subtypes.is_some_and(|set| set.contains(art)),
            _ => false,
        }),
        SubtypeFilter::NoneOfList(list) => list.iter().all(|item| match item {
            SingleSubtype::Creature(ct) => !subtypes.contains(ct),
            SingleSubtype::Artifact(art) => artifact_subtypes.is_some_and(|set| !set.contains(art)),
            _ => false,
        }),
        _ => false,
    };
    if !subtype_ok {
        return false;
    }
    let is_historic =
        types.contains(CardType::Artifact) || super_set.contains(&Supertype::Legendary);
    if clause.flags.contains(ObjectFilterFlags::HISTORIC) && !is_historic {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::NON_HISTORIC) && is_historic {
        return false;
    }
    true
}

pub(crate) fn matches_cast_spell_record(
    filter: ObjectFilter,
    rec: &super::CastSpellTurnRecord,
    from_zone: Option<crate::program::SourceZoneFilter>,
    source: Option<ObjectId>,
) -> bool {
    use crate::program::SourceZoneFilter;
    let zone_ok = match from_zone {
        None => true,
        Some(SourceZoneFilter::Hand) => rec.from_hand,
        Some(
            SourceZoneFilter::Graveyard
            | SourceZoneFilter::AnyGraveyard
            | SourceZoneFilter::OpponentGraveyard,
        ) => rec.from_graveyard,
        Some(SourceZoneFilter::HandOrGraveyard) => rec.from_hand || rec.from_graveyard,
        Some(
            SourceZoneFilter::Exile
            | SourceZoneFilter::OpponentExile
            | SourceZoneFilter::LinkedExile,
        ) => rec.from_exile,
        Some(_) => false,
    };
    if !zone_ok {
        return false;
    }
    let check = |clause: ObjectClause| {
        if matches!(
            clause.source_relation,
            crate::program::SourceRelation::OtherThanAbilitySource
                | crate::program::SourceRelation::OtherThanTriggerSource
        ) && source == Some(rec.object)
        {
            return false;
        }
        matches_compact_clause(
            clause,
            rec.types,
            rec.colors,
            rec.supertypes,
            &rec.subtypes,
            None,
        )
    };
    filter.any_clause(|&c| check(c))
}

pub(crate) fn matches_zone_move_record(
    filter: ObjectFilter,
    rec: &super::ZoneMoveTurnRecord,
    controller: SeatId,
    opponents: &[SeatId],
    seat_teams: &BTreeMap<SeatId, crate::variants::TeamId>,
) -> bool {
    let check = |clause: ObjectClause| {
        let ctrl_ok = match clause.controller {
            ControllerFilter::Any => true,
            ControllerFilter::You => rec.previous_controller == Some(controller),
            ControllerFilter::Opponent => rec
                .previous_controller
                .is_some_and(|seat| opponents.contains(&seat)),
            ControllerFilter::NotYou => rec.previous_controller != Some(controller),
            ControllerFilter::YourTeam => rec
                .previous_controller
                .is_some_and(|seat| crate::variants::are_teammates(seat_teams, controller, seat)),
            ControllerFilter::OwnerYou => rec.owner == controller,
            ControllerFilter::OwnerOpponent => opponents.contains(&rec.owner),
            ControllerFilter::Player(seat) => rec.previous_controller == Some(seat),
            ControllerFilter::EnchantedPlayer
            | ControllerFilter::RelatedPlayer
            | ControllerFilter::TargetPlayer
            | ControllerFilter::TargetOpponent
            | ControllerFilter::ActivePlayer
            | ControllerFilter::DefendingPlayer
            | ControllerFilter::FirstTargetController
            | ControllerFilter::OpponentOf(_)
            | ControllerFilter::OtherOpponent
            | ControllerFilter::PlayerToLeft
            | ControllerFilter::PlayerToRight
            | ControllerFilter::PlayerToLeftOfLoopPlayer
            | ControllerFilter::PlayerToRightOfLoopPlayer
            | ControllerFilter::NextPlayerInDirection(_)
            | ControllerFilter::ChallengeDeck
            | ControllerFilter::ChallengeHeroes
            | ControllerFilter::TargetPlayersTeam => false,
        };
        let owner_ok = match clause.owner {
            ControllerFilter::Any => true,
            ControllerFilter::You | ControllerFilter::OwnerYou => rec.owner == controller,
            ControllerFilter::NotYou => rec.owner != controller,
            ControllerFilter::Opponent | ControllerFilter::OwnerOpponent => {
                opponents.contains(&rec.owner)
            }
            ControllerFilter::YourTeam => {
                crate::variants::are_teammates(seat_teams, controller, rec.owner)
            }
            ControllerFilter::Player(seat) => rec.owner == seat,
            ControllerFilter::EnchantedPlayer
            | ControllerFilter::RelatedPlayer
            | ControllerFilter::TargetPlayer
            | ControllerFilter::TargetOpponent
            | ControllerFilter::ActivePlayer
            | ControllerFilter::DefendingPlayer
            | ControllerFilter::FirstTargetController
            | ControllerFilter::OpponentOf(_)
            | ControllerFilter::OtherOpponent
            | ControllerFilter::PlayerToLeft
            | ControllerFilter::PlayerToRight
            | ControllerFilter::PlayerToLeftOfLoopPlayer
            | ControllerFilter::PlayerToRightOfLoopPlayer
            | ControllerFilter::NextPlayerInDirection(_)
            | ControllerFilter::ChallengeDeck
            | ControllerFilter::ChallengeHeroes
            | ControllerFilter::TargetPlayersTeam => false,
        };
        let token_ok = clause.token.is_none_or(|want| want == rec.is_token);
        ctrl_ok
            && owner_ok
            && token_ok
            && matches_compact_clause(
                clause,
                rec.types,
                rec.colors,
                rec.supertypes,
                &rec.subtypes,
                Some(&rec.artifact_subtypes),
            )
    };
    filter.any_clause(|&c| check(c))
}

fn resolve_world_affected_players(
    ctx: &WorldEvalCtx<'_>,
    players: crate::program::AffectedPlayers,
) -> Vec<SeatId> {
    use crate::program::AffectedPlayers;
    let mut seats: Vec<SeatId> = match players {
        AffectedPlayers::One(role) => resolve_world_player(ctx, role).into_iter().collect(),
        AffectedPlayers::EachPlayer => ctx.participants.to_vec(),
        AffectedPlayers::EachOtherPlayer => ctx
            .participants
            .iter()
            .copied()
            .filter(|&p| p != ctx.controller)
            .collect(),
        AffectedPlayers::EachOpponent => ctx
            .participants
            .iter()
            .copied()
            .filter(|&p| {
                ctx.state
                    .is_opponent_of(ctx.participants, ctx.controller, p)
            })
            .collect(),
        AffectedPlayers::YourTeam => ctx
            .participants
            .iter()
            .copied()
            .filter(|&p| crate::variants::are_teammates(&ctx.state.seat_teams, ctx.controller, p))
            .collect(),
        AffectedPlayers::StonedPlayers => ctx
            .participants
            .iter()
            .copied()
            .filter(|p| ctx.state.stoned_players.contains(p))
            .collect(),
        AffectedPlayers::BoundSlot(_) => Vec::new(),
        AffectedPlayers::EachPlayerExcept(role) => {
            if let Some(base) = resolve_world_player(ctx, role) {
                ctx.participants
                    .iter()
                    .copied()
                    .filter(|&p| p != base)
                    .collect()
            } else {
                Vec::new()
            }
        }
        AffectedPlayers::OpponentsOf(role) => {
            if let Some(base) = resolve_world_player(ctx, role) {
                ctx.participants
                    .iter()
                    .copied()
                    .filter(|&p| ctx.state.is_opponent_of(ctx.participants, base, p))
                    .collect()
            } else {
                Vec::new()
            }
        }
    };
    if ctx.state.range_of_influence.is_some() {
        seats.retain(|&p| {
            ctx.state
                .seats_within_roi(ctx.participants, ctx.controller, p)
        });
    }
    seats
}

fn object_color_mask(colors: &BTreeSet<Color>) -> crate::program::ColorMask {
    colors
        .iter()
        .fold(crate::program::ColorMask::EMPTY, |mask, &c| mask.with(c))
}

fn object_has_tap_activated_ability(p: &ObjectCharacteristics) -> bool {
    if !p.intrinsic_mana.is_empty()
        || !p.granted_any_color_mana.is_empty()
        || !p.granted_fixed_mana.is_empty()
    {
        return true;
    }
    if p.printed_text
        .activated
        .iter()
        .any(|a| p.abilities.activated.contains(&a.id) && a.source_cost.taps_source())
        || p.granted_activated
            .values()
            .any(|a| a.source_cost.taps_source())
    {
        return true;
    }
    p.printed_text
        .mana
        .iter()
        .filter(|a| p.abilities.mana.contains(&a.id))
        .map(|a| &a.output)
        .chain(p.inherited_mana.values())
        .any(|out| !out.is_triggered() && !out.skips_source_tap())
}

fn object_has_nontap_activated_ability(p: &ObjectCharacteristics) -> bool {
    if p.printed_text
        .activated
        .iter()
        .any(|a| p.abilities.activated.contains(&a.id) && !a.source_cost.taps_source())
        || p.granted_activated
            .values()
            .any(|a| !a.source_cost.taps_source())
    {
        return true;
    }
    p.printed_text
        .mana
        .iter()
        .filter(|a| p.abilities.mana.contains(&a.id))
        .map(|a| &a.output)
        .chain(p.inherited_mana.values())
        .any(|out| !out.is_triggered() && out.skips_source_tap())
}

fn object_has_activated_non_mana_ability(p: &ObjectCharacteristics) -> bool {
    p.printed_text
        .activated
        .iter()
        .any(|a| p.abilities.activated.contains(&a.id) && !p.is_printed_activated_mana_ability(a))
        || p.granted_activated.iter().any(|(key, a)| {
            let is_loyalty = p
                .inherited_activation_terms
                .get(key)
                .is_some_and(|t| t.loyalty.is_some() || t.variable_loyalty);
            !a.is_mana_ability(is_loyalty)
        })
}

fn object_has_mana_ability(p: &ObjectCharacteristics) -> bool {
    !p.intrinsic_mana.is_empty()
        || !p.granted_any_color_mana.is_empty()
        || !p.granted_fixed_mana.is_empty()
        || !p.abilities.mana.is_empty()
        || !p.inherited_mana.is_empty()
        || p.printed_text.activated.iter().any(|a| {
            p.abilities.activated.contains(&a.id) && p.is_printed_activated_mana_ability(a)
        })
        || p.granted_activated.iter().any(|(key, a)| {
            let is_loyalty = p
                .inherited_activation_terms
                .get(key)
                .is_some_and(|t| t.loyalty.is_some() || t.variable_loyalty);
            a.is_mana_ability(is_loyalty)
        })
        || p.printed_text
            .triggered
            .iter()
            .any(|t| p.abilities.triggered.contains(&t.id) && t.is_mana_ability())
        || p.granted_triggers
            .values()
            .flatten()
            .any(crate::program::TriggeredAbility::is_mana_ability)
}

pub(crate) fn object_can_produce_mana_in_mask(
    p: &ObjectCharacteristics,
    mask: crate::program::ColorMask,
) -> bool {
    if mask.is_empty() {
        return true;
    }
    if p.intrinsic_mana
        .iter()
        .any(|basic| basic.mana_type().color().is_some_and(|c| mask.contains(c)))
    {
        return true;
    }
    if !p.granted_any_color_mana.is_empty() {
        return true;
    }
    if p.granted_fixed_mana
        .values()
        .any(|mt| mt.color().is_some_and(|c| mask.contains(c)))
    {
        return true;
    }
    p.printed_text
        .mana
        .iter()
        .filter(|a| p.abilities.mana.contains(&a.id))
        .map(|a| &a.output)
        .chain(p.inherited_mana.values())
        .any(|output| match output.base() {
            crate::mana::ManaOutput::Fixed(map) => map
                .keys()
                .any(|mt| mt.color().is_some_and(|c| mask.contains(c))),
            crate::mana::ManaOutput::ChooseColor { colors, .. }
            | crate::mana::ManaOutput::ChooseColorHalf { colors, .. } => colors
                .iter()
                .any(|mt| mt.color().is_some_and(|c| mask.contains(c))),
            crate::mana::ManaOutput::Counted { mana_type, .. } => {
                mana_type.is_none_or(|mt| mt.color().is_some_and(|c| mask.contains(c)))
            }
            crate::mana::ManaOutput::TwoColors { .. }
            | crate::mana::ManaOutput::CounterBased(_)
            | crate::mana::ManaOutput::SpecialColor(_)
            | crate::mana::ManaOutput::Dynamic(_) => true,
            crate::mana::ManaOutput::Triggered(_) | crate::mana::ManaOutput::Modified { .. } => {
                false
            }
        })
}

pub(crate) fn object_can_produce_colorless_mana(p: &ObjectCharacteristics) -> bool {
    if p.granted_fixed_mana
        .values()
        .any(|mt| *mt == crate::mana::ManaType::Colourless)
    {
        return true;
    }
    p.printed_text
        .mana
        .iter()
        .filter(|a| p.abilities.mana.contains(&a.id))
        .map(|a| &a.output)
        .chain(p.inherited_mana.values())
        .any(|output| match output.base() {
            crate::mana::ManaOutput::Fixed(map) => {
                map.contains_key(&crate::mana::ManaType::Colourless)
            }
            crate::mana::ManaOutput::ChooseColor { colors, .. } => {
                colors.contains(&crate::mana::ManaType::Colourless)
            }
            crate::mana::ManaOutput::Counted { mana_type, .. } => {
                *mana_type == Some(crate::mana::ManaType::Colourless)
            }
            _ => false,
        })
}

/// True if `a` and `b` could both produce at least one common type of mana
/// (White, Blue, Black, Red, Green, or Colorless; CR 106.1b / 106.7).
pub(crate) fn objects_share_producible_mana_type(
    a: &ObjectCharacteristics,
    b: &ObjectCharacteristics,
) -> bool {
    if object_can_produce_colorless_mana(a) && object_can_produce_colorless_mana(b) {
        return true;
    }
    [
        super::Color::White,
        super::Color::Blue,
        super::Color::Black,
        super::Color::Red,
        super::Color::Green,
    ]
    .into_iter()
    .any(|color| {
        let mask = crate::program::ColorMask::from_color(color);
        object_can_produce_mana_in_mask(a, mask) && object_can_produce_mana_in_mask(b, mask)
    })
}

pub(crate) fn object_has_keyword_tag(
    p: &ObjectCharacteristics,
    tag: crate::program::KeywordTag,
) -> bool {
    use super::KeywordAbility;
    use crate::{
        activated::{HandDiscardKeyword, PowerAbility, SourceCost},
        face_down::FaceUpAbility,
        program::{
            AdditionalCastCost, CastReduction, CombatTriggerKeyword, ConditionalCastCost,
            EndStepCast, ExileAction, KeywordTag,
        },
    };
    let cast_ok = !p.abilities.cast_abilities_removed;
    let has_activated = |pred: &dyn Fn(&crate::activated::ActivatedAbility) -> bool| {
        p.printed_text
            .activated
            .iter()
            .any(|a| p.abilities.activated.contains(&a.id) && pred(a))
            || p.granted_activated.values().any(pred)
    };
    let has_combat_kw = |pred: &dyn Fn(&CombatTriggerKeyword) -> bool| {
        p.granted_combat_keywords.values().flatten().any(pred)
    };
    match tag {
        KeywordTag::Flashback => {
            (cast_ok && p.printed_text.flashback.is_some())
                || p.has_keyword(KeywordAbility::FlashbackEqualToManaCost)
        }
        KeywordTag::Cycling => has_activated(&|a| {
            matches!(
                a.source_cost,
                SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling)
            )
        }),
        KeywordTag::Transmute => has_activated(&|a| {
            matches!(
                a.source_cost,
                SourceCost::HandDiscardSelf(HandDiscardKeyword::Transmute)
            )
        }),
        KeywordTag::Channel => has_activated(&|a| {
            matches!(
                a.source_cost,
                SourceCost::HandDiscardSelf(HandDiscardKeyword::Channel)
            )
        }),
        KeywordTag::Foretell => {
            (cast_ok
                && matches!(
                    p.printed_text.exile_action,
                    Some(ExileAction::Foretell { .. })
                ))
                || p.keywords
                    .iter()
                    .any(|kw| matches!(kw, KeywordAbility::ForetellReduced { .. }))
        }
        KeywordTag::Suspend => {
            cast_ok
                && matches!(
                    p.printed_text.exile_action,
                    Some(ExileAction::Suspend { .. } | ExileAction::SuspendX { .. })
                )
        }
        KeywordTag::Escape => {
            (cast_ok
                && matches!(
                    p.printed_text.conditional_cost,
                    Some(ConditionalCastCost::Escape { .. })
                ))
                || p.keywords
                    .iter()
                    .any(|kw| matches!(kw, KeywordAbility::EscapeEqualToManaCost { .. }))
        }
        KeywordTag::Plot => cast_ok && p.printed_text.plot.is_some(),
        KeywordTag::Madness => cast_ok && p.printed_text.madness.is_some(),
        KeywordTag::Mutate => {
            cast_ok
                && matches!(
                    p.printed_text.conditional_cost,
                    Some(
                        ConditionalCastCost::Mutate(_)
                            | crate::program::ConditionalCastCost::MutateHybrid(_)
                    )
                )
        }
        KeywordTag::Bestow => {
            cast_ok
                && matches!(
                    p.printed_text.conditional_cost,
                    Some(ConditionalCastCost::Bestow { .. })
                )
        }
        KeywordTag::Cleave => {
            cast_ok
                && matches!(
                    p.printed_text.conditional_cost,
                    Some(
                        ConditionalCastCost::Cleave { .. }
                            | ConditionalCastCost::CleaveHybrid { .. },
                    )
                )
        }
        KeywordTag::Emerge => {
            cast_ok
                && matches!(
                    p.printed_text.conditional_cost,
                    Some(ConditionalCastCost::Emerge { .. })
                )
        }
        KeywordTag::Dash => {
            cast_ok
                && matches!(
                    p.printed_text.conditional_cost,
                    Some(
                        ConditionalCastCost::EndStep {
                            kind: EndStepCast::Dash,
                            ..
                        } | ConditionalCastCost::EndStepExtra {
                            kind: EndStepCast::Dash,
                            ..
                        },
                    )
                )
        }
        KeywordTag::Blitz => {
            cast_ok
                && matches!(
                    p.printed_text.conditional_cost,
                    Some(
                        ConditionalCastCost::EndStep {
                            kind: EndStepCast::Blitz,
                            ..
                        } | ConditionalCastCost::EndStepExtra {
                            kind: EndStepCast::Blitz,
                            ..
                        },
                    )
                )
        }
        KeywordTag::Warp => {
            cast_ok
                && matches!(
                    p.printed_text.conditional_cost,
                    Some(
                        ConditionalCastCost::EndStep {
                            kind: EndStepCast::Warp,
                            ..
                        } | ConditionalCastCost::EndStepExtra {
                            kind: EndStepCast::Warp,
                            ..
                        },
                    )
                )
        }
        KeywordTag::Prowl => {
            cast_ok
                && matches!(
                    p.printed_text.conditional_cost,
                    Some(ConditionalCastCost::Prowl(_))
                )
        }
        KeywordTag::Freerunning => {
            cast_ok
                && matches!(
                    p.printed_text.conditional_cost,
                    Some(ConditionalCastCost::Freerunning { .. })
                )
        }
        KeywordTag::Harmonize => {
            cast_ok
                && matches!(
                    p.printed_text.conditional_cost,
                    Some(ConditionalCastCost::Harmonize(_))
                )
        }
        KeywordTag::Kicker => {
            cast_ok
                && p.printed_text.additional_cast_costs.iter().any(|c| {
                    matches!(
                        c,
                        AdditionalCastCost::Kicker(_)
                            | AdditionalCastCost::KickerX(_)
                            | AdditionalCastCost::KickerExtra { .. }
                            | AdditionalCastCost::Multikicker(_)
                            | AdditionalCastCost::MultikickerExtra { .. }
                    )
                })
        }
        KeywordTag::Buyback => {
            cast_ok
                && p.printed_text.additional_cast_costs.iter().any(|c| {
                    matches!(
                        c,
                        AdditionalCastCost::Buyback(_) | AdditionalCastCost::BuybackExtra { .. }
                    )
                })
        }
        KeywordTag::Convoke => p.has_keyword(KeywordAbility::Convoke),
        KeywordTag::Delve => p.has_keyword(KeywordAbility::Delve),
        KeywordTag::Improvise => p.has_keyword(KeywordAbility::Improvise),
        KeywordTag::Rebound => p.has_keyword(KeywordAbility::Rebound),
        KeywordTag::Banding => {
            p.has_keyword(KeywordAbility::Banding)
                || p.keywords
                    .iter()
                    .any(|kw| matches!(kw, KeywordAbility::BandsWithOther(_)))
        }
        KeywordTag::Affinity => {
            cast_ok
                && p.printed_text
                    .cast_reductions
                    .iter()
                    .any(|r| matches!(r, CastReduction::Affinity(_)))
        }
        KeywordTag::DoubleTeam => {
            has_combat_kw(&|kw| matches!(kw, CombatTriggerKeyword::DoubleTeam))
        }
        KeywordTag::Intensity => p.intensity > 0,
        KeywordTag::Undaunted => {
            cast_ok
                && p.printed_text
                    .cast_reductions
                    .iter()
                    .any(|r| matches!(r, CastReduction::Undaunted))
        }
        KeywordTag::Exalted => p.exalted_instances() > 0,
        KeywordTag::Toxic => p
            .toxic_value
            .as_ref()
            .is_some_and(RulesInteger::is_positive),
        KeywordTag::Prowess => has_combat_kw(&|kw| matches!(kw, CombatTriggerKeyword::Prowess)),
        KeywordTag::Melee => has_combat_kw(&|kw| matches!(kw, CombatTriggerKeyword::Melee)),
        KeywordTag::Flanking => has_combat_kw(&|kw| matches!(kw, CombatTriggerKeyword::Flanking)),
        KeywordTag::Ingest => {
            has_combat_kw(&|kw| matches!(kw, CombatTriggerKeyword::Ingest))
                || p.has_keyword(KeywordAbility::Ingest)
        }
        KeywordTag::Augment => p.has_keyword(KeywordAbility::Augment),
        KeywordTag::BestInShow => p.has_keyword(KeywordAbility::BestInShow),
        KeywordTag::Poisonous => {
            has_combat_kw(&|kw| matches!(kw, CombatTriggerKeyword::Poisonous(_)))
        }
        KeywordTag::Crew => has_activated(&|a| {
            matches!(
                a.source_cost,
                SourceCost::Power {
                    kind: PowerAbility::Crew,
                    ..
                }
            )
        }),
        KeywordTag::Saddle => has_activated(&|a| {
            matches!(
                a.source_cost,
                SourceCost::Power {
                    kind: PowerAbility::Saddle,
                    ..
                }
            )
        }),
        KeywordTag::Unearth => {
            has_activated(&|a| matches!(a.source_cost, SourceCost::GraveyardSelf { unearth: true }))
        }
        KeywordTag::Ninjutsu => {
            has_activated(&|a| matches!(a.source_cost, SourceCost::Ninjutsu { .. }))
        }
        KeywordTag::Morph => p.printed_text.face_up_abilities.iter().any(|f| {
            matches!(
                f,
                FaceUpAbility::Morph(_)
                    | FaceUpAbility::Megamorph(_)
                    | FaceUpAbility::Negamorph(_)
                    | FaceUpAbility::MorphWithExtra { .. }
                    | FaceUpAbility::VariableX {
                        kind: crate::face_down::FaceDownKind::Morph,
                        ..
                    }
                    | FaceUpAbility::Reduced {
                        kind: crate::face_down::FaceDownKind::Morph,
                        ..
                    }
            )
        }),
        KeywordTag::Disguise => p.printed_text.face_up_abilities.iter().any(|f| {
            matches!(
                f,
                FaceUpAbility::Disguise(_)
                    | FaceUpAbility::VariableX {
                        kind: crate::face_down::FaceDownKind::Disguise,
                        ..
                    }
                    | FaceUpAbility::Reduced {
                        kind: crate::face_down::FaceDownKind::Disguise,
                        ..
                    }
            )
        }),
        KeywordTag::Equip => {
            matches!(
                p.attachment_kind,
                Some(crate::attachment::AttachmentKind::Equipment)
            ) && has_activated(&|_| true)
        }
        KeywordTag::Riot
        | KeywordTag::ReadAhead
        | KeywordTag::Cascade
        | KeywordTag::Dredge
        | KeywordTag::Persist
        | KeywordTag::Undying
        | KeywordTag::LivingWeapon
        | KeywordTag::Myriad
        | KeywordTag::Annihilator
        | KeywordTag::Ward
        | KeywordTag::Exploit
        | KeywordTag::Encore
        | KeywordTag::Storm
        | KeywordTag::Conspire
        | KeywordTag::Demonstrate
        | KeywordTag::Casualty
        | KeywordTag::Extort
        | KeywordTag::Evolve
        | KeywordTag::Mentor
        | KeywordTag::Enlist
        | KeywordTag::Outlast
        | KeywordTag::Modular
        | KeywordTag::Vanishing
        | KeywordTag::Tribute
        | KeywordTag::Unleash
        | KeywordTag::Craft
        | KeywordTag::Haunt
        | KeywordTag::Bloodrush
        | KeywordTag::CumulativeUpkeep
        | KeywordTag::Echo
        | KeywordTag::Compleated
        | KeywordTag::Fading
        | KeywordTag::LevelUp
        | KeywordTag::Eternalize
        | KeywordTag::Embalm
        | KeywordTag::Soulbond
        | KeywordTag::Storied
        | KeywordTag::Teamwork
        | KeywordTag::Disturb => false,
        KeywordTag::Dethrone => false,
        KeywordTag::Sunburst => false,
        KeywordTag::Bloodthirst => false,
        KeywordTag::Rampage => false,
    }
}

fn is_controlled_continuously_since_turn_start(ctx: &WorldEvalCtx<'_>, id: ObjectId) -> bool {
    if ctx.state.came_under_control_this_turn.contains(&id) {
        return false;
    }
    ctx.cards
        .get(id)
        .and_then(crate::object_identity::GameObject::has_continuous_control_since_turn_start)
        .unwrap_or_else(|| {
            ctx.state
                .controlled_continuously_since_turn_start
                .contains(&id)
        })
}

fn controller_commander_identity(ctx: &WorldEvalCtx<'_>) -> Option<BTreeSet<Color>> {
    let mut found = false;
    let mut identity = BTreeSet::new();
    for card in ctx.cards.iter() {
        let Some(card_id) = card.card_id() else {
            continue;
        };
        if card.owner() != ctx.controller || !ctx.state.commander_cards.contains(&card_id) {
            continue;
        }
        found = true;
        if let Some(chosen) = ctx.state.commander_chosen_colors.get(&card_id) {
            identity.insert(*chosen);
        }
        if let Some(obj) = ctx.objects.get(&card.id()) {
            identity.extend(obj.defined.colors.iter().copied());
            identity.extend(obj.defined.colored_mana_symbols.keys().copied());
        } else if let Some(prog) = ctx.programs.get(&card_id) {
            identity.extend(prog.defined_colors());
            identity.extend(prog.colored_mana_symbols().into_keys());
        }
    }
    found.then_some(identity)
}

fn object_mana_value(
    ctx: &WorldEvalCtx<'_>,
    object: &ObjectCharacteristics,
) -> Option<RulesInteger> {
    if let Some(physical) = ctx.cards.get(object.object) {
        if physical.face_down().is_some() {
            return Some(0.into());
        }
        if physical.transformed()
            && ctx
                .state
                .copied_definition_in_world(object.object, ctx.cards, ctx.programs)
                .is_none()
        {
            return physical
                .front_program(ctx.programs)
                .map(Program::mana_value);
        }
        return ctx
            .state
            .copiable_definition_in_world(physical, ctx.cards, ctx.programs)
            .map(|(p, _)| p.mana_value());
    }
    Some(object.defined.mana_value.clone())
}

#[inline(never)]
fn matches_world_extended_clause_predicates(
    ctx: &WorldEvalCtx<'_>,
    clause: crate::program::ObjectClause,
    p: &ObjectCharacteristics,
) -> bool {
    if let Some(pf) = clause.printing {
        let ok = if let Some(res) = ctx.state.matches_printing_metadata_with_source(
            pf,
            p.printing_metadata.as_deref(),
            p.extended_printing_metadata.as_deref(),
            Some(p.object),
            Some(ctx.source),
        ) {
            res
        } else {
            match pf {
                crate::program::PrintingFilter::SharesArtistInGroup => {
                    let cand_artist = p
                        .printing_metadata
                        .as_deref()
                        .and_then(|m| m.artist.as_deref())
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    if let Some(artist) = cand_artist {
                        let mut base_clause = clause;
                        base_clause.printing = None;
                        ctx.objects.values().any(|other| {
                            other.object != p.object
                                && other.zone == p.zone
                                && other
                                    .printing_metadata
                                    .as_deref()
                                    .and_then(|m| m.artist.as_deref())
                                    .is_some_and(|oa| oa.trim().eq_ignore_ascii_case(artist))
                                && matches_world_clause(ctx, base_clause, other)
                        })
                    } else {
                        false
                    }
                }
                crate::program::PrintingFilter::MostLinesInTextBox => {
                    let cand_lines = p.extended_printing_metadata.as_deref().map_or(0u16, |e| {
                        u16::from(e.rules_text_lines) + u16::from(e.flavor_text_lines)
                    });
                    let mut base_clause = clause;
                    base_clause.printing = None;
                    let max_lines = ctx
                        .objects
                        .values()
                        .filter(|other| {
                            other.zone == p.zone && matches_world_clause(ctx, base_clause, other)
                        })
                        .map(|other| {
                            other
                                .extended_printing_metadata
                                .as_deref()
                                .map_or(0u16, |e| {
                                    u16::from(e.rules_text_lines) + u16::from(e.flavor_text_lines)
                                })
                        })
                        .max();
                    max_lines == Some(cand_lines)
                }
                crate::program::PrintingFilter::LowestCollectorNumber => {
                    let cand_cn = p
                        .printing_metadata
                        .as_deref()
                        .and_then(crate::program::PrintingMetadata::collector_number_value);
                    let mut base_clause = clause;
                    base_clause.printing = None;
                    let min_cn = ctx
                        .objects
                        .values()
                        .filter(|other| {
                            other.zone == p.zone && matches_world_clause(ctx, base_clause, other)
                        })
                        .filter_map(|other| {
                            other
                                .printing_metadata
                                .as_deref()
                                .and_then(crate::program::PrintingMetadata::collector_number_value)
                        })
                        .min();
                    cand_cn.is_some() && cand_cn == min_cn
                }
                crate::program::PrintingFilter::DoesNotShareArtWithControlledPermanent => {
                    let cand_art = p
                        .extended_printing_metadata
                        .as_deref()
                        .and_then(|e| e.illustration_id.as_deref())
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    !ctx.objects.values().any(|other| {
                        other.zone == ObjectZone::Battlefield
                            && other.controller == Some(ctx.controller)
                            && match cand_art {
                                Some(art) => other
                                    .extended_printing_metadata
                                    .as_deref()
                                    .and_then(|e| e.illustration_id.as_deref())
                                    .is_some_and(|oa| oa.trim().eq_ignore_ascii_case(art)),
                                None => other.current_names == p.current_names,
                            }
                    })
                }
                _ => false,
            }
        };
        if !ok {
            return false;
        }
    }
    if let Some(tf) = clause.tabletop
        && !ctx.state.matches_tabletop_filter(
            tf,
            Some(p.object),
            p.controller.or(Some(p.owner)),
            &p.current_colors,
        )
    {
        return false;
    }
    if clause
        .extra_flags
        .contains(crate::program::ExtraObjectFlags::NOT_PUT_ONTO_BATTLEFIELD_WITH_SOURCE_THIS_TURN)
        && ctx
            .state
            .put_onto_battlefield_by_source_this_turn
            .get(&ctx.source)
            .is_some_and(|set| set.contains(&p.object))
    {
        return false;
    }
    if clause
        .extra_flags
        .contains(crate::program::ExtraObjectFlags::IS_COMBINED)
        && !p.is_combined
    {
        return false;
    }
    if clause
        .extra_flags
        .contains(crate::program::ExtraObjectFlags::IS_OUTLAW)
        && !p.is_outlaw
    {
        return false;
    }
    if clause
        .extra_flags
        .contains(crate::program::ExtraObjectFlags::ON_OTHER_SIDE_OF_SOURCE)
    {
        let side_p = ctx
            .state
            .volcano_side_by_source
            .get(&(ctx.source, p.object))
            .copied();
        let side_ref = ctx.trigger_subject.and_then(|ref_id| {
            ctx.state
                .volcano_side_by_source
                .get(&(ctx.source, ref_id))
                .copied()
        });
        if side_p.is_none() || side_ref.is_none() || side_p == side_ref {
            return false;
        }
    }
    true
}

fn matches_world_clause(
    ctx: &WorldEvalCtx<'_>,
    clause: ObjectClause,
    p: &ObjectCharacteristics,
) -> bool {
    matches_world_clause_with_loop(ctx, None, clause, p)
}

fn matches_world_clause_with_loop(
    ctx: &WorldEvalCtx<'_>,
    loop_player: Option<SeatId>,
    clause: ObjectClause,
    p: &ObjectCharacteristics,
) -> bool {
    let id = p.object;
    let source_ok = match clause.source_relation {
        SourceRelation::Any => true,
        SourceRelation::MatchesNamedAgendaSlot => {
            selector_matches_chosen_card_name(ctx.source, p, ctx.name_rules, Some(ctx.state))
        }
        SourceRelation::SharingNameWithAbilitySource => {
            ctx.objects.get(&ctx.source).is_some_and(|src| {
                ctx.name_rules
                    .shares_name(&p.current_names, &src.current_names)
            })
        }
        SourceRelation::OtherThanAbilitySourceSharingName => {
            id != ctx.source
                && ctx.objects.get(&ctx.source).is_some_and(|src| {
                    ctx.name_rules
                        .shares_name(&p.current_names, &src.current_names)
                })
        }
        SourceRelation::SelfObject => id == ctx.source,
        SourceRelation::AttachedToSelf => ctx
            .state
            .all_attached_hosts(ctx.source)
            .contains(&TargetRef::Object(id)),
        SourceRelation::OtherThanAttachedHost => !ctx
            .state
            .all_attached_hosts(ctx.source)
            .contains(&TargetRef::Object(id)),
        SourceRelation::OtherThanAbilitySourceAndAttachedHost => {
            id != ctx.source
                && !ctx
                    .state
                    .all_attached_hosts(ctx.source)
                    .contains(&TargetRef::Object(id))
        }
        SourceRelation::OtherThanAbilitySource | SourceRelation::OtherThanTriggerSource => {
            id != ctx.source
        }
        SourceRelation::OtherThanTriggerSubject => ctx.trigger_subject != Some(id),
        SourceRelation::OtherThanAbilitySourceAndTriggerSubject => {
            id != ctx.source && ctx.trigger_subject != Some(id)
        }
        SourceRelation::OtherThanBound(bound) => id != bound,
        SourceRelation::ChosenBySource => ctx.state.entry_chosen_permanent(ctx.source) == Some(id),
        SourceRelation::NotPhasedOutWithSelf => !ctx.state.was_phased_out_by_source(ctx.source, id),
        SourceRelation::NotPhasedOutWithBound(src) => !ctx.state.was_phased_out_by_source(src, id),
    };
    if !source_ok {
        return false;
    }
    if let Some(expected_tapped) = clause.tapped
        && p.tapped != Some(expected_tapped)
    {
        return false;
    }
    let controller_ok = match clause.controller {
        ControllerFilter::Any => true,
        ControllerFilter::You => p.controller == Some(ctx.controller),
        ControllerFilter::YourTeam => p.controller.is_some_and(|seat| {
            crate::variants::are_teammates(&ctx.state.seat_teams, ctx.controller, seat)
        }),
        ControllerFilter::TargetPlayersTeam => ctx.related_player.is_some_and(|target_seat| {
            p.controller.is_some_and(|seat| {
                crate::variants::are_teammates(&ctx.state.seat_teams, target_seat, seat)
            })
        }),
        ControllerFilter::Opponent => p.controller.is_some_and(|seat| {
            ctx.state
                .is_opponent_of(ctx.participants, ctx.controller, seat)
        }),
        ControllerFilter::NotYou => p.controller.is_some_and(|seat| seat != ctx.controller),
        ControllerFilter::OwnerYou => p.owner == ctx.controller,
        ControllerFilter::OwnerOpponent => {
            ctx.state
                .is_opponent_of(ctx.participants, ctx.controller, p.owner)
        }
        ControllerFilter::RelatedPlayer
        | ControllerFilter::TargetPlayer
        | ControllerFilter::TargetOpponent => ctx
            .related_player
            .is_some_and(|seat| p.controller == Some(seat)),
        ControllerFilter::Player(seat) => p.controller == Some(seat),
        ControllerFilter::OpponentOf(seat_opt) => {
            seat_opt.or(ctx.related_player).is_some_and(|seat| {
                p.controller
                    .is_some_and(|cand| ctx.state.is_opponent_of(ctx.participants, seat, cand))
            })
        }
        ControllerFilter::ActivePlayer => p.controller == Some(ctx.active_player),
        ControllerFilter::DefendingPlayer => ctx
            .defending_player
            .is_some_and(|seat| p.controller == Some(seat)),
        ControllerFilter::EnchantedPlayer => matches!(
            ctx.state.attachments.get(&ctx.source),
            Some(TargetRef::Player(seat)) if p.controller == Some(*seat)
        ),
        ControllerFilter::ChallengeDeck => {
            ctx.state.challenge_deck_seat.is_some() && p.controller == ctx.state.challenge_deck_seat
        }
        ControllerFilter::ChallengeHeroes => ctx
            .state
            .challenge_deck_seat
            .is_some_and(|cd| p.controller.is_some_and(|c| c != cd)),
        ControllerFilter::FirstTargetController
        | ControllerFilter::OtherOpponent
        | ControllerFilter::PlayerToLeft
        | ControllerFilter::PlayerToRight
        | ControllerFilter::PlayerToLeftOfLoopPlayer
        | ControllerFilter::PlayerToRightOfLoopPlayer
        | ControllerFilter::NextPlayerInDirection(_) => false,
    };
    if !controller_ok {
        return false;
    }
    let owner_ok = match clause.owner {
        ControllerFilter::Any => true,
        ControllerFilter::You | ControllerFilter::OwnerYou => p.owner == ctx.controller,
        ControllerFilter::YourTeam => {
            crate::variants::are_teammates(&ctx.state.seat_teams, ctx.controller, p.owner)
        }
        ControllerFilter::TargetPlayersTeam => ctx.related_player.is_some_and(|target_seat| {
            crate::variants::are_teammates(&ctx.state.seat_teams, target_seat, p.owner)
        }),
        ControllerFilter::Opponent | ControllerFilter::OwnerOpponent => {
            ctx.state
                .is_opponent_of(ctx.participants, ctx.controller, p.owner)
        }
        ControllerFilter::NotYou => p.owner != ctx.controller,
        ControllerFilter::RelatedPlayer
        | ControllerFilter::TargetPlayer
        | ControllerFilter::TargetOpponent => ctx.related_player == Some(p.owner),
        ControllerFilter::Player(seat) => p.owner == seat,
        ControllerFilter::OpponentOf(seat_opt) => seat_opt
            .or(ctx.related_player)
            .is_some_and(|seat| ctx.state.is_opponent_of(ctx.participants, seat, p.owner)),
        ControllerFilter::ActivePlayer => p.owner == ctx.active_player,
        ControllerFilter::DefendingPlayer => ctx.defending_player == Some(p.owner),
        ControllerFilter::EnchantedPlayer => matches!(
            ctx.state.attachments.get(&ctx.source),
            Some(TargetRef::Player(seat)) if p.owner == *seat
        ),
        ControllerFilter::ChallengeDeck => ctx.state.challenge_deck_seat == Some(p.owner),
        ControllerFilter::ChallengeHeroes => ctx
            .state
            .challenge_deck_seat
            .is_some_and(|cd| p.owner != cd),
        ControllerFilter::FirstTargetController
        | ControllerFilter::OtherOpponent
        | ControllerFilter::PlayerToLeft
        | ControllerFilter::PlayerToRight
        | ControllerFilter::PlayerToLeftOfLoopPlayer
        | ControllerFilter::PlayerToRightOfLoopPlayer
        | ControllerFilter::NextPlayerInDirection(_) => false,
    };
    if !owner_ok {
        return false;
    }
    if let Some(expected_token) = clause.token
        && p.is_token != expected_token
    {
        return false;
    }
    let combat_ok = match clause.combat {
        CombatFilter::Any => true,
        CombatFilter::Attacking => ctx.combat.is_some_and(|c| c.attacker(id).is_some()),
        CombatFilter::Blocking => ctx.combat.is_some_and(|c| c.blocker(id).is_some()),
        CombatFilter::AttackingOrBlocking => ctx
            .combat
            .is_some_and(|c| c.attacker(id).is_some() || c.blocker(id).is_some()),
        CombatFilter::Blocked => ctx.combat.is_some_and(|c| {
            c.attacker(id)
                .is_some_and(|a| a.block_status() == BlockStatus::Blocked)
        }),
        CombatFilter::Unblocked => ctx.combat.is_some_and(|c| {
            c.attacker(id)
                .is_some_and(|a| a.block_status() == BlockStatus::Unblocked)
        }),
        CombatFilter::BlockingSource => ctx.combat.is_some_and(|c| {
            c.blocker(id)
                .is_some_and(|b| b.attackers().contains(&ctx.source))
        }),
        CombatFilter::BlockedBySource => ctx.combat.is_some_and(|c| {
            c.blocker(ctx.source)
                .is_some_and(|b| b.attackers().contains(&id))
        }),
        CombatFilter::BlockingOrBlockedBySource => ctx.combat.is_some_and(|c| {
            c.blocker(id)
                .is_some_and(|b| b.attackers().contains(&ctx.source))
                || c.blocker(ctx.source)
                    .is_some_and(|b| b.attackers().contains(&id))
        }),
        CombatFilter::NotAttacking => !ctx.combat.is_some_and(|c| c.attacker(id).is_some()),
        CombatFilter::AttackingController => ctx.combat.is_some_and(|c| {
            c.attacker(id).is_some_and(|a| {
                a.defender() == ctx.controller && a.defending_planeswalker().is_none()
            })
        }),
        CombatFilter::AttackingControllerOrPlaneswalker => ctx.combat.is_some_and(|c| {
            c.attacker(id).is_some_and(|a| {
                a.has_live_attacked_recipient()
                    && !a.attacked_permanent_is_battle()
                    && a.defender() == ctx.controller
            })
        }),
        CombatFilter::AttackingOpponent => ctx.combat.is_some_and(|c| {
            c.attacker(id).is_some_and(|a| {
                ctx.state
                    .is_opponent_of(ctx.participants, ctx.controller, a.defender())
                    && a.defending_planeswalker().is_none()
            })
        }),
        CombatFilter::AttackingOpponentOrPlaneswalker => ctx.combat.is_some_and(|c| {
            c.attacker(id).is_some_and(|a| {
                a.has_live_attacked_recipient()
                    && !a.attacked_permanent_is_battle()
                    && ctx
                        .state
                        .is_opponent_of(ctx.participants, ctx.controller, a.defender())
            })
        }),
        CombatFilter::AttackingPlayer => ctx.combat.is_some_and(|c| {
            c.attacker(id)
                .is_some_and(|a| a.defending_planeswalker().is_none())
        }),
        CombatFilter::BlockingAttachedHost => ctx
            .objects
            .get(&ctx.source)
            .and_then(|src| match src.attached_to {
                Some(TargetRef::Object(host)) => Some(host),
                _ => None,
            })
            .is_some_and(|host| {
                ctx.combat
                    .is_some_and(|c| c.blocker(id).is_some_and(|b| b.attackers().contains(&host)))
            }),
        CombatFilter::BlockedByAttachedHost => ctx
            .objects
            .get(&ctx.source)
            .and_then(|src| match src.attached_to {
                Some(TargetRef::Object(host)) => Some(host),
                _ => None,
            })
            .is_some_and(|host| {
                ctx.combat
                    .is_some_and(|c| c.blocker(host).is_some_and(|b| b.attackers().contains(&id)))
            }),
        CombatFilter::BlockingOrBlockedByAttachedHost => ctx
            .objects
            .get(&ctx.source)
            .and_then(|src| match src.attached_to {
                Some(TargetRef::Object(host)) => Some(host),
                _ => None,
            })
            .is_some_and(|host| {
                ctx.combat.is_some_and(|c| {
                    c.blocker(id).is_some_and(|b| b.attackers().contains(&host))
                        || c.blocker(host).is_some_and(|b| b.attackers().contains(&id))
                })
            }),
        CombatFilter::BlockingTrigger => ctx.trigger_subject.is_some_and(|trig| {
            ctx.combat.is_some_and(|c| {
                c.blocker(id).is_some_and(|b| {
                    b.attackers().contains(&trig)
                        || c.blocker(trig).is_some_and(|tb| {
                            b.attackers().iter().any(|a| tb.attackers().contains(a))
                        })
                })
            })
        }),
        CombatFilter::BlockedByTrigger => ctx.trigger_subject.is_some_and(|trig| {
            ctx.combat
                .is_some_and(|c| c.blocker(trig).is_some_and(|b| b.attackers().contains(&id)))
        }),
        CombatFilter::BlockingOrBlockedByTrigger => ctx.trigger_subject.is_some_and(|trig| {
            ctx.combat.is_some_and(|c| {
                c.blocker(id).is_some_and(|b| b.attackers().contains(&trig))
                    || c.blocker(trig).is_some_and(|b| b.attackers().contains(&id))
            })
        }),
        CombatFilter::BlockingTarget
        | CombatFilter::BlockedByTarget
        | CombatFilter::BlockingOrBlockedByTarget => false,
        CombatFilter::AttackingRelatedPlayer => ctx.related_player.is_some_and(|seat| {
            ctx.combat.is_some_and(|c| {
                c.attacker(id)
                    .is_some_and(|a| a.defender() == seat && a.defending_planeswalker().is_none())
            })
        }),
        CombatFilter::NotAttackingOrBlocking => ctx
            .combat
            .is_none_or(|c| c.attacker(id).is_none() && c.blocker(id).is_none()),
        CombatFilter::AttackingBattle => ctx.combat.is_some_and(|c| {
            c.attacker(id).is_some_and(|a| {
                a.has_live_attacked_recipient()
                    && a.defending_planeswalker().is_some_and(|def_id| {
                        ctx.objects
                            .get(&def_id)
                            .is_some_and(|o| o.has_type(CardType::Battle))
                    })
            })
        }),
        CombatFilter::AttackingOwner => ctx.objects.get(&ctx.source).is_some_and(|src| {
            ctx.combat.is_some_and(|c| {
                c.attacker(id).is_some_and(|a| {
                    a.has_live_attacked_recipient()
                        && (a.defender() == src.owner
                            || a.defending_planeswalker().is_some_and(|def_id| {
                                ctx.objects
                                    .get(&def_id)
                                    .is_some_and(|o| o.controller == Some(src.owner))
                            }))
                })
            })
        }),
        CombatFilter::AttackingOpponentOrPermanent => ctx.combat.is_some_and(|c| {
            c.attacker(id).is_some_and(|a| {
                a.has_live_attacked_recipient()
                    && (ctx
                        .state
                        .is_opponent_of(ctx.participants, ctx.controller, a.defender())
                        || a.defending_planeswalker().is_some_and(|def_id| {
                            ctx.objects.get(&def_id).is_some_and(|o| {
                                o.controller.is_some_and(|ctrl| {
                                    ctx.state
                                        .is_opponent_of(ctx.participants, ctx.controller, ctrl)
                                })
                            })
                        }))
            })
        }),
    };
    if !combat_ok {
        return false;
    }
    if let Some(exact) = clause.exact_name()
        && !exact.matches_with_rules(&p.current_names, ctx.name_rules)
        && !graveyard_card_counts_as_named(p, exact, ctx.objects.get(&ctx.source), ctx.name_rules)
    {
        return false;
    }
    if let Some(substr) = clause.name_contains
        && !substr.matches_with_rules(&p.current_names, ctx.name_rules)
    {
        return false;
    }
    if let Some(kind) = clause.required_counter_kind {
        let min_needed = RulesInteger::from(i64::from(clause.required_counter_min.max(1)));
        if ctx.state.permanent_counter_count(id, kind) < min_needed {
            return false;
        }
    }
    if let Some(kind) = clause.forbidden_counter_kind
        && ctx.state.permanent_counter_count(id, kind).is_positive()
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::WITHOUT_COUNTERS)
        && ctx.state.total_permanent_counters(id).is_positive()
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::WITH_ANY_COUNTER) && !p.has_any_counter {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::WITH_PLUS_ONE_COUNTER)
        && !p.has_plus_one_counter
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::EQUIPPED)
        && !ctx.objects.values().any(|att| {
            att.zone == ObjectZone::Battlefield
                && att.attached_to == Some(TargetRef::Object(id))
                && matches!(
                    att.attachment_kind,
                    Some(crate::attachment::AttachmentKind::Equipment)
                )
        })
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::NOT_EQUIPPED)
        && ctx.objects.values().any(|att| {
            att.zone == ObjectZone::Battlefield
                && att.attached_to == Some(TargetRef::Object(id))
                && matches!(
                    att.attachment_kind,
                    Some(crate::attachment::AttachmentKind::Equipment)
                )
        })
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::ENCHANTED)
        && !ctx.objects.values().any(|att| {
            att.zone == ObjectZone::Battlefield
                && att.attached_to == Some(TargetRef::Object(id))
                && matches!(
                    att.attachment_kind,
                    Some(crate::attachment::AttachmentKind::Aura(_))
                )
        })
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::NOT_ENCHANTED)
        && ctx.objects.values().any(|att| {
            att.zone == ObjectZone::Battlefield
                && att.attached_to == Some(TargetRef::Object(id))
                && matches!(
                    att.attachment_kind,
                    Some(crate::attachment::AttachmentKind::Aura(_))
                )
        })
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::MODIFIED) {
        let modified = p.has_any_counter
            || ctx.objects.values().any(|att| {
                att.zone == ObjectZone::Battlefield
                    && att.attached_to == Some(TargetRef::Object(id))
                    && (matches!(
                        att.attachment_kind,
                        Some(crate::attachment::AttachmentKind::Equipment)
                    ) || (matches!(
                        att.attachment_kind,
                        Some(crate::attachment::AttachmentKind::Aura(_))
                    ) && att.controller == p.controller))
            });
        if !modified {
            return false;
        }
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DEALT_DAMAGE_THIS_TURN)
        && !ctx
            .state
            .object_damage_taken_this_turn
            .get(&id)
            .is_some_and(RulesInteger::is_positive)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::ATTACKED_THIS_TURN)
        && !ctx.state.attacked_objects_this_turn.contains(&id)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::BLOCKED_THIS_TURN)
        && !ctx.state.blocked_objects_this_turn.contains(&id)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::PAIRED_WITH_SELF)
        && !(ctx.state.paired_creatures.get(&ctx.source) == Some(&id)
            || ctx.state.paired_creatures.get(&id) == Some(&ctx.source))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DID_NOT_ATTACK_THIS_TURN)
        && ctx.state.attacked_objects_this_turn.contains(&id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::COULD_ATTACK_THIS_TURN)
        && !ctx.state.could_attack_this_turn.contains(&id)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::ENTERED_THIS_TURN)
        && !ctx.state.entered_objects_this_turn.contains(&id)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::COMMANDER_ONLY) && p.commander_owner.is_none() {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::NOT_COMMANDER) && p.commander_owner.is_some() {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::FACE_DOWN)
        && !ctx
            .cards
            .get(id)
            .is_some_and(|card| card.face_down().is_some())
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::EXILED_WITH_SELF)
        && !(ctx
            .state
            .imprinted_cards
            .get(&ctx.source)
            .is_some_and(|list| list.contains(&id))
            || ctx
                .state
                .ability_donors_in_exile
                .get(&ctx.source)
                .is_some_and(|list| list.contains(&id))
            || ctx
                .state
                .linked_exiles
                .get(&ctx.source)
                .is_some_and(|list| list.contains(&id)))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN)
        && !ctx
            .state
            .creature_damage_pairs
            .as_ref()
            .is_some_and(|pairs| pairs.contains(&(ctx.source, id)))
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::DIED_THIS_TURN)
        && !ctx.state.died_this_turn.contains(&id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::PUT_INTO_GY_THIS_TURN)
        && !ctx.state.put_into_gy_this_turn.contains(&id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::PUT_INTO_GY_FROM_LIBRARY_THIS_TURN)
        && !ctx.state.put_into_gy_from_library_this_turn.contains(&id)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::KICKED)
        && !(ctx.state.kicked.contains(&id)
            || ctx
                .state
                .kicker_counts
                .get(&id)
                .is_some_and(|counts| !counts.is_empty()))
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::RENOWNED) && !ctx.state.renowned.contains(&id) {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::SADDLED) && !ctx.state.saddled.contains(&id) {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::MONSTROUS) && !ctx.state.monstrous.contains(&id) {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::SUSPECTED)
        && !ctx
            .state
            .suspect_counters
            .get(&id)
            .is_some_and(RulesInteger::is_positive)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::GOADED) && !ctx.state.goaded_objects.contains(&id) {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::SOLVED) && !ctx.state.solved_cases.contains(&id) {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::PREPARED) && !ctx.state.prepared.contains(&id) {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::EXERTED)
        && !ctx.state.exerted_objects_this_turn.contains(&id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::WITH_MINUS_ONE_COUNTER)
        && !p.has_minus_one_counter
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::HAS_ADVENTURE) && !p.defined.has_adventure {
        return false;
    }
    if !p.matches_non_static_keyword_flags(clause.flags) {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::HAS_ENCHANT_CREATURE)
        && !matches!(
            p.attachment_kind
                .as_ref()
                .and_then(crate::attachment::AttachmentKind::aura_restriction),
            Some(
                crate::attachment::EnchantRestriction::Creature
                    | crate::attachment::EnchantRestriction::NonblackCreature
                    | crate::attachment::EnchantRestriction::CreatureYouControl
                    | crate::attachment::EnchantRestriction::CreatureAnOpponentControls
            )
        )
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DEALT_DAMAGE_BY_THIS_TURN)
        && !ctx.state.objects_that_dealt_damage_this_turn.contains(&id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DEALT_DAMAGE_TO_CONTROLLER_THIS_TURN)
        && !ctx
            .state
            .damage_dealt_to_players_this_turn
            .get(&id)
            .is_some_and(|players| players.contains(&ctx.controller))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::MATCHES_CHOSEN_EFFECT_COLOR)
        || clause
            .flags
            .contains(ObjectFilterFlags::ATTACHED_TO_LOOP_OBJECT)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::HAS_X_IN_COST) && !p.defined.has_x_in_cost {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::HAS_PHYREXIAN_IN_COST)
        && !p.defined.has_phyrexian_in_cost
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::HAS_TOXIC)
        && !p
            .toxic_value
            .as_ref()
            .is_some_and(RulesInteger::is_positive)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::NO_ABILITIES) && !p.has_no_abilities() {
        return false;
    }
    if let Some(name_rule) = clause.name_rule {
        let matched = if let Some(static_ok) = name_rule.matches_static(&p.current_names) {
            static_ok
        } else if matches!(
            name_rule,
            crate::program::NameRuleFilter::WordCountEqualsChosenNumber { slot: None, .. }
        ) {
            ctx.state
                .entry_chosen_number(ctx.source)
                .is_some_and(|chosen| {
                    name_rule.matches_with_chosen_number(&p.current_names, i64::from(chosen))
                })
        } else if name_rule.needs_chosen_letter() && name_rule.letter_binding().is_none() {
            ctx.state
                .object_state_track_ints
                .get(&(ctx.source, "chosen_letter".to_string()))
                .and_then(RulesInteger::to_usize)
                .and_then(crate::program::decode_chosen_letter)
                .is_some_and(|ch| name_rule.matches_with_letter(&p.current_names, ch))
        } else if let crate::program::NameRuleFilter::LetterCountCompareSource(op) = name_rule {
            ctx.objects.get(&ctx.source).is_some_and(|src| {
                op.evaluate(
                    &RulesInteger::from_usize(crate::program::count_letters_in_names(
                        &p.current_names,
                    )),
                    &RulesInteger::from_usize(crate::program::count_letters_in_names(
                        &src.current_names,
                    )),
                )
            })
        } else {
            false
        };
        if !matched {
            return false;
        }
    }
    if let Some(size) = clause.creature_size {
        let Some(pt) = p.power_toughness.as_ref() else {
            return false;
        };
        if !size.matches_pt(&pt.derived.power, &pt.derived.toughness) {
            return false;
        }
    }
    if (clause.printing.is_some() || clause.tabletop.is_some() || !clause.extra_flags.is_empty())
        && !matches_world_extended_clause_predicates(ctx, clause, p)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::NOT_OWNED_BY_CONTROLLER)
        && !p.controller.is_some_and(|ctrl| p.owner != ctrl)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::EVEN_MANA_VALUE)
        && !object_mana_value(ctx, p)
            .and_then(|mv| mv.to_usize())
            .is_some_and(|n| n.is_multiple_of(2))
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::ODD_MANA_VALUE)
        && !object_mana_value(ctx, p)
            .and_then(|mv| mv.to_usize())
            .is_some_and(|n| !n.is_multiple_of(2))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::HAS_BASIC_LAND_TYPE)
        && p.current_land_subtypes.is_empty()
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::SAME_TOTAL_PT)
        && !p
            .power_toughness
            .as_ref()
            .is_some_and(|pt| pt.derived.power == pt.derived.toughness)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::TOUGHNESS_GREATER_THAN_POWER)
        && !p
            .power_toughness
            .as_ref()
            .is_some_and(|pt| pt.derived.toughness > pt.derived.power)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::POWER_GREATER_THAN_TOUGHNESS)
        && !p
            .power_toughness
            .as_ref()
            .is_some_and(|pt| pt.derived.power > pt.derived.toughness)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::HAS_ACTIVATED_ABILITY)
        && !p.has_activated_ability()
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::NO_ACTIVATED_ABILITIES)
        && p.has_activated_ability()
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_COLOR_WITH_SOURCE)
        && !ctx.objects.get(&ctx.source).is_some_and(|src_view| {
            p.current_colors
                .iter()
                .any(|c| src_view.current_colors.contains(c))
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_SOURCE)
        && !ctx.objects.get(&ctx.source).is_some_and(|src_view| {
            p.current_creature_subtypes
                .iter()
                .any(|st| src_view.current_creature_subtypes.contains(st))
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_SOURCE)
        && !ctx.objects.get(&ctx.source).is_some_and(|src_view| {
            p.current_types
                .iter()
                .any(|t| src_view.current_types.contains(t))
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SAME_NAME_AS_SOURCE)
        && !ctx.objects.get(&ctx.source).is_some_and(|src_view| {
            ctx.name_rules
                .shares_name(&p.current_names, &src_view.current_names)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DIFFERENT_NAME_FROM_SOURCE)
        && ctx.objects.get(&ctx.source).is_some_and(|src_view| {
            ctx.name_rules
                .shares_name(&p.current_names, &src_view.current_names)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::UNIQUE_NAME_AMONG_CONTROLLED)
        && ctx.objects.values().any(|other| {
            other.object != id
                && other.zone == ObjectZone::Battlefield
                && other.controller == Some(ctx.controller)
                && ctx
                    .name_rules
                    .shares_name(&p.current_names, &other.current_names)
        })
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::SUSPENDED)
        && !(p.zone == ObjectZone::Exile
            && ctx
                .state
                .permanent_counter_count(id, CounterKind::Time)
                .is_positive()
            && (matches!(
                p.printed_text.exile_action,
                Some(
                    crate::program::ExileAction::Suspend { .. }
                        | crate::program::ExileAction::SuspendX { .. }
                )
            ) || ctx.state.granted_suspend.contains(&id)))
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::FACE_UP)
        && !ctx
            .cards
            .get(id)
            .is_some_and(|card| card.face_down().is_none())
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::ATTACHED_TO_SOURCE)
        && p.attached_to != Some(TargetRef::Object(ctx.source))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ATTACHED_TO_TRIGGER)
        && !ctx
            .trigger_subject
            .is_some_and(|tid| p.attached_to == Some(TargetRef::Object(tid)))
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::ATTACHED_TO_HOST)
        && !ctx
            .objects
            .get(&ctx.source)
            .and_then(|src| src.attached_to)
            .is_some_and(|host| p.attached_to == Some(host))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ATTACHED_TO_CREATURE)
        && !matches!(
            p.attached_to,
            Some(TargetRef::Object(host))
                if ctx
                    .objects
                    .get(&host)
                    .is_some_and(|h| h.zone == ObjectZone::Battlefield && h.is_creature())
        )
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::ATTACHED_TO_LAND)
        && !matches!(
            p.attached_to,
            Some(TargetRef::Object(host))
                if ctx
                    .objects
                    .get(&host)
                    .is_some_and(|h| h.zone == ObjectZone::Battlefield && h.has_type(CardType::Land))
        )
    {
        return false;
    }
    if clause.mana_cost_payable_by_spent_x {
        return false;
    }
    if let Some(kind) = clause.counter_put_not_removed_by_source
        && (ctx.source == ObjectId::SENTINEL
            || !ctx
                .state
                .has_counter_put_not_removed_by_source(ctx.source, kind, p.object))
    {
        return false;
    }
    if let Some(host_filter) = clause.attached_host {
        let host_clause = host_filter.to_clause();
        let attached_ok = match host_filter.direction {
            crate::program::AttachmentDirection::AttachedToHost => matches!(
                p.attached_to,
                Some(TargetRef::Object(host))
                    if ctx.objects.get(&host).is_some_and(|h| {
                        h.zone == ObjectZone::Battlefield
                            && matches_world_clause_with_loop(ctx, loop_player, host_clause, h)
                    })
            ),
            crate::program::AttachmentDirection::HasAttached => ctx.objects.values().any(|att| {
                att.zone == ObjectZone::Battlefield
                    && att.attached_to == Some(TargetRef::Object(p.object))
                    && matches_world_clause_with_loop(ctx, loop_player, host_clause, att)
            }),
        };
        if !attached_ok {
            return false;
        }
    }
    let global_stat = clause
        .flags
        .contains(ObjectFilterFlags::GREATEST_STAT_GLOBAL);
    let opponents_stat = clause
        .flags
        .contains(ObjectFilterFlags::GREATEST_STAT_OPPONENTS);
    let in_stat_scope = |o: &ObjectCharacteristics| -> bool {
        if global_stat {
            match p.zone {
                ObjectZone::Graveyard(_) => matches!(o.zone, ObjectZone::Graveyard(_)),
                _ => o.zone == p.zone,
            }
        } else if opponents_stat {
            o.zone == p.zone
                && o.controller.is_some_and(|c| {
                    ctx.state
                        .is_opponent_of(ctx.participants, ctx.controller, c)
                })
        } else {
            o.zone == p.zone && o.controller == p.controller
        }
    };
    if clause.flags.contains(ObjectFilterFlags::GREATEST_POWER) {
        let Some(pt) = p.power_toughness.as_ref() else {
            return false;
        };
        let max_p = ctx
            .objects
            .values()
            .filter(|o| in_stat_scope(o) && o.has_type(CardType::Creature))
            .filter_map(|o| o.power_toughness.as_ref().map(|s| &s.derived.power))
            .max();
        if max_p != Some(&pt.derived.power) {
            return false;
        }
    }
    if clause.flags.contains(ObjectFilterFlags::LEAST_POWER) {
        let Some(pt) = p.power_toughness.as_ref() else {
            return false;
        };
        let min_p = ctx
            .objects
            .values()
            .filter(|o| in_stat_scope(o) && o.has_type(CardType::Creature))
            .filter_map(|o| o.power_toughness.as_ref().map(|s| &s.derived.power))
            .min();
        if min_p != Some(&pt.derived.power) {
            return false;
        }
    }
    if clause.flags.contains(ObjectFilterFlags::GREATEST_TOUGHNESS) {
        let Some(pt) = p.power_toughness.as_ref() else {
            return false;
        };
        let max_t = ctx
            .objects
            .values()
            .filter(|o| in_stat_scope(o) && o.has_type(CardType::Creature))
            .filter_map(|o| o.power_toughness.as_ref().map(|s| &s.derived.toughness))
            .max();
        if max_t != Some(&pt.derived.toughness) {
            return false;
        }
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::GREATEST_MANA_VALUE)
    {
        let Some(my_mv) = object_mana_value(ctx, p) else {
            return false;
        };
        let max_mv = ctx
            .objects
            .values()
            .filter(|o| {
                in_stat_scope(o)
                    && clause.any_types.matches_any(&o.current_types)
                    && clause.required_types.matches_all(&o.current_types)
                    && clause.forbidden_types.matches_none(&o.current_types)
            })
            .filter_map(|o| object_mana_value(ctx, o))
            .max();
        if max_mv.as_ref() != Some(&my_mv) {
            return false;
        }
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_COLOR_WITH_TRIGGER)
        && !ctx
            .trigger_subject
            .and_then(|tid| ctx.objects.get(&tid))
            .is_some_and(|tv| {
                p.current_colors
                    .iter()
                    .any(|c| tv.current_colors.contains(c))
            })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::COULD_PRODUCE_ANY_MANA_OF_TRIGGER_SUBJECT)
        && !ctx
            .trigger_subject
            .and_then(|tid| ctx.objects.get(&tid))
            .is_some_and(|tv| objects_share_producible_mana_type(p, tv))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_TRIGGER)
        && !ctx
            .trigger_subject
            .and_then(|tid| ctx.objects.get(&tid))
            .is_some_and(|tv| {
                p.current_creature_subtypes
                    .iter()
                    .any(|st| tv.current_creature_subtypes.contains(st))
            })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_TRIGGER)
        && !ctx
            .trigger_subject
            .and_then(|tid| ctx.objects.get(&tid))
            .is_some_and(|tv| p.current_types.iter().any(|t| tv.current_types.contains(t)))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SAME_NAME_AS_TRIGGER)
        && !ctx
            .trigger_subject
            .and_then(|tid| ctx.objects.get(&tid))
            .is_some_and(|tv| {
                ctx.name_rules
                    .shares_name(&p.current_names, &tv.current_names)
            })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_COLOR_WITH_TARGET)
        || clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_TARGET)
        || clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_TARGET)
        || clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_TARGET)
        || clause.flags.contains(ObjectFilterFlags::IN_LAST_MOVED)
        || clause.flags.contains(ObjectFilterFlags::ATTACHED_TO_TARGET)
        || clause
            .flags
            .contains(ObjectFilterFlags::SHARES_COLOR_WITH_LAST_SACRIFICED)
        || clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_LAST_MOVED)
        || clause
            .flags
            .contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_LAST_MOVED)
        || clause
            .flags
            .contains(ObjectFilterFlags::SAME_NAME_AS_LAST_MOVED)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_COLOR)
    {
        let chosen_mask = ctx.state.entry_chosen_color_mask(ctx.source);
        if !p.current_colors.iter().any(|c| chosen_mask.contains(*c)) {
            return false;
        }
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_TYPE)
        && !(ctx
            .objects
            .get(&ctx.source)
            .and_then(|src| src.entry_creature_type)
            .is_some_and(|kind| p.current_creature_subtypes.contains(&kind))
            || ctx
                .state
                .entry_planeswalker_types
                .get(&ctx.source)
                .is_some_and(|pw| p.current_planeswalker_subtypes.contains(pw))
            || ctx
                .state
                .entry_land_types
                .get(&ctx.source)
                .is_some_and(|lt| p.current_land_subtypes.contains(lt)))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::NOT_MATCHES_SOURCE_ENTRY_TYPE)
        && (ctx
            .objects
            .get(&ctx.source)
            .and_then(|src| src.entry_creature_type)
            .is_some_and(|kind| p.current_creature_subtypes.contains(&kind))
            || ctx
                .state
                .entry_planeswalker_types
                .get(&ctx.source)
                .is_some_and(|pw| p.current_planeswalker_subtypes.contains(pw))
            || ctx
                .state
                .entry_land_types
                .get(&ctx.source)
                .is_some_and(|lt| p.current_land_subtypes.contains(lt)))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ATTACHED_TO_CONTROLLER)
        && p.attached_to != Some(TargetRef::Player(ctx.controller))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SAME_NAME_AS_OWN_GRAVEYARD_CARD)
        && !ctx.objects.values().any(|other| {
            other.zone == ObjectZone::Graveyard(ctx.controller)
                && ctx
                    .name_rules
                    .shares_name(&p.current_names, &other.current_names)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SAME_NAME_AS_OBJECT_CONTROLLER_GRAVEYARD_CARD)
    {
        let seat = p.controller.unwrap_or(p.owner);
        if !ctx.objects.values().any(|other| {
            other.zone == ObjectZone::Graveyard(seat)
                && ctx
                    .name_rules
                    .shares_name(&p.current_names, &other.current_names)
        }) {
            return false;
        }
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SAME_NAME_AS_CONTROLLED_PERMANENT)
        && !ctx.objects.values().any(|other| {
            other.zone == ObjectZone::Battlefield
                && other.controller == Some(ctx.controller)
                && ctx
                    .name_rules
                    .shares_name(&p.current_names, &other.current_names)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SAME_NAME_AS_CONTROLLED_LEGENDARY_PERMANENT)
        && !ctx.objects.values().any(|other| {
            other.zone == ObjectZone::Battlefield
                && other.controller == Some(ctx.controller)
                && other
                    .current_supertypes
                    .contains(&crate::program::Supertype::Legendary)
                && ctx
                    .name_rules
                    .shares_name(&p.current_names, &other.current_names)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SAME_NAME_AS_ANY_NONTOKEN_PERMANENT)
        && !ctx.objects.values().any(|other| {
            other.zone == ObjectZone::Battlefield
                && !other.is_token
                && ctx
                    .name_rules
                    .shares_name(&p.current_names, &other.current_names)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SAME_NAME_AS_LINKED_EXILE)
        && !ctx.state.linked_exiles.get(&ctx.source).is_some_and(|ids| {
            ids.iter().filter_map(|oid| ctx.objects.get(oid)).any(|ex| {
                ctx.name_rules
                    .shares_name(&p.current_names, &ex.current_names)
            })
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_LINKED_EXILE)
    {
        let matches_linked = ctx.state.linked_exiles.get(&ctx.source).is_some_and(|ids| {
            ids.iter()
                .filter_map(|oid| ctx.objects.get(oid))
                .any(|ex| p.current_types.iter().any(|t| ex.current_types.contains(t)))
        }) || ctx
            .state
            .imprinted_cards
            .get(&ctx.source)
            .is_some_and(|ids| {
                ids.iter()
                    .filter_map(|oid| ctx.objects.get(oid))
                    .any(|ex| p.current_types.iter().any(|t| ex.current_types.contains(t)))
            });
        if !matches_linked {
            return false;
        }
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_CONTROLLED_CREATURE)
        && !ctx.objects.values().any(|other| {
            other.zone == ObjectZone::Battlefield
                && other.controller == Some(ctx.controller)
                && other.is_creature()
                && p.current_creature_subtypes
                    .iter()
                    .any(|st| other.current_creature_subtypes.contains(st))
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_HOST)
        && !ctx
            .objects
            .get(&ctx.source)
            .and_then(|src| match src.attached_to {
                Some(TargetRef::Object(host)) => ctx.objects.get(&host),
                _ => None,
            })
            .is_some_and(|host| {
                p.current_creature_subtypes
                    .iter()
                    .any(|st| host.current_creature_subtypes.contains(st))
            })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_COLOR_WITH_CONTROLLED_LEGENDARY_CREATURE)
        && !ctx.objects.values().any(|other| {
            other.zone == ObjectZone::Battlefield
                && other.controller == Some(ctx.controller)
                && other.is_creature()
                && other
                    .current_supertypes
                    .contains(&crate::program::Supertype::Legendary)
                && p.current_colors
                    .iter()
                    .any(|c| other.current_colors.contains(c))
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::NO_SHARED_LAND_TYPE_WITH_CONTROLLED_LAND)
        && ctx.objects.values().any(|other| {
            other.zone == ObjectZone::Battlefield
                && other.controller == Some(ctx.controller)
                && other.has_type(CardType::Land)
                && p.current_land_subtypes
                    .iter()
                    .any(|lt| other.current_land_subtypes.contains(lt))
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SAME_NAME_AS_OTHER_CARD_IN_SAME_ZONE)
        && !ctx.objects.values().any(|other| {
            other.object != id
                && other.zone == p.zone
                && ctx
                    .name_rules
                    .shares_name(&p.current_names, &other.current_names)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::MATCHES_CHOSEN_CARD_TYPE)
    {
        let chosen_type = match ctx.state.entry_option_choices.get(&ctx.source).copied() {
            Some(0) => Some(CardType::Artifact),
            Some(1) => Some(CardType::Battle),
            Some(2) => Some(CardType::Creature),
            Some(3) => Some(CardType::Enchantment),
            Some(4) => Some(CardType::Instant),
            Some(5) => Some(CardType::Land),
            Some(6) => Some(CardType::Planeswalker),
            Some(7) => Some(CardType::Sorcery),
            _ => None,
        };
        if !chosen_type.is_some_and(|ct| p.has_type(ct)) {
            return false;
        }
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::MATCHES_CHOSEN_NAME)
        && !ctx.state.named_cards.get(&ctx.source).is_some_and(|name| {
            spellwake_contracts::names::EnglishCardName::new(name.clone())
                .ok()
                .is_some_and(|card_name| ctx.name_rules.has_name(&p.current_names, &card_name))
        })
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::DOUBLE_FACED)
        && !ctx
            .cards
            .get(id)
            .and_then(|c| c.front_program(ctx.programs))
            .is_some_and(|prog| {
                prog.nightbound_back.is_some()
                    || prog.transform_back.is_some()
                    || prog.modal_back.is_some()
            })
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::FORETOLD) && !ctx.state.foretold.contains_key(&id) {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::PLOTTED) {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::WAS_TURNED_FACE_UP_THIS_TURN)
        && !ctx.state.turned_face_up_this_turn.contains(&id)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::ATTACKING_ALONE)
        && !ctx
            .combat
            .is_some_and(|c| c.attacker(id).is_some() && c.attackers().count() == 1)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::BLOCKING_ALONE)
        && !ctx
            .combat
            .is_some_and(|c| c.blocker(id).is_some() && c.blockers().count() == 1)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::CAST_THIS_TURN)
        && !((ctx.state.cast_summaries.contains_key(&id)
            || ctx.state.cast_by_controller_objects.contains(&id))
            && (p.zone == ObjectZone::Stack || ctx.state.entered_objects_this_turn.contains(&id)))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::NOT_CONTROLLED_CONTINUOUSLY)
        && is_controlled_continuously_since_turn_start(ctx, id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::CONTROLLED_CONTINUOUSLY_SINCE_TURN_START)
        && !is_controlled_continuously_since_turn_start(ctx, id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::WITHOUT_TAP_IN_ACTIVATION_COST)
        && !object_has_nontap_activated_ability(p)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::WITH_TAP_ACTIVATED_ABILITY)
        && !object_has_tap_activated_ability(p)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ACTIVATED_THIS_TURN)
        && !(ctx.state.activated_this_turn.contains(&id)
            || ctx
                .state
                .activated_sources_this_turn
                .get(&id)
                .copied()
                .unwrap_or(0)
                > 0)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ATTACKED_THIS_COMBAT)
        && !ctx.combat.is_some_and(|c| c.attacker(id).is_some())
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DEALT_COMBAT_DAMAGE_THIS_TURN)
        && !(ctx.state.dealt_combat_damage_this_turn.contains(&id)
            || ctx
                .state
                .combat_damage_dealt_to_player_this_turn
                .contains(&id))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DEALT_COMBAT_DAMAGE_TO_PLAYER_THIS_COMBAT)
        && !ctx.state.dealt_damage_to_any_player_this_combat(id, true)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DEALT_DAMAGE_TO_PLAYER_THIS_COMBAT)
        && !ctx.state.dealt_damage_to_any_player_this_combat(id, false)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::MILLED_THIS_TURN)
        && !ctx.state.milled_this_turn.contains(&id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SURVEILLED_THIS_TURN)
        && !ctx.state.surveilled_this_turn.contains(&id)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::TARGET_OF_SPELL)
        || clause.flags.contains(ObjectFilterFlags::ALREADY_CHOSEN)
        || clause.flags.contains(ObjectFilterFlags::HAS_MOST_VOTES)
        || clause.flags.contains(ObjectFilterFlags::CONVOKED_SELF)
        || clause.flags.contains(ObjectFilterFlags::BANDED_WITH_SELF)
        || clause
            .flags
            .contains(ObjectFilterFlags::VOTED_SAME_CHOICE_AS_YOU)
        || clause
            .flags
            .contains(ObjectFilterFlags::VOTED_DIFFERENT_CHOICE_FROM_YOU)
        || clause
            .flags
            .contains(ObjectFilterFlags::MANA_VALUE_OF_CHOSEN_QUALITY)
        || clause
            .flags
            .contains(ObjectFilterFlags::MANA_VALUE_OTHER_THAN_CHOSEN)
        || clause
            .flags
            .contains(ObjectFilterFlags::SHARES_COLOR_WITH_MANA_PRODUCED)
        || clause.flags.contains(ObjectFilterFlags::STICKERED)
        || clause.required_sticker_kind.is_some()
    {
        return false;
    }
    // `NOT_ALREADY_CHOSEN` and `NOT_IN_LAST_MOVED` hold trivially in pure world snapshots.
    let _ = clause.flags.contains(ObjectFilterFlags::NOT_ALREADY_CHOSEN);
    let _ = clause.flags.contains(ObjectFilterFlags::NOT_IN_LAST_MOVED);
    if clause.flags.contains(ObjectFilterFlags::OTHER_THAN_CHOSEN)
        && ctx.state.entry_chosen_permanent(ctx.source) == Some(id)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::USED_TO_CRAFT)
        && !(ctx
            .state
            .linked_exiles
            .get(&ctx.source)
            .is_some_and(|list| list.contains(&id))
            || ctx
                .state
                .imprinted_cards
                .get(&ctx.source)
                .is_some_and(|list| list.contains(&id)))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SADDLED_SELF_THIS_TURN)
        && !ctx
            .state
            .saddled_by_this_turn
            .get(&ctx.source)
            .is_some_and(|s| s.contains(&id))
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::FOUGHT_THIS_TURN)
        && !ctx.state.fought_this_turn.contains(&id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::BLOCKED_BY_ONLY_SELF)
        && !ctx.combat.is_some_and(|c| {
            let mut blockers = c.blockers().filter(|b| b.attackers().contains(&id));
            matches!(
                (blockers.next(), blockers.next()),
                (Some(only), None) if only.combatant().object() == ctx.source
            )
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::PUT_COUNTERS_ON_THIS_TURN)
        && !ctx.state.counters_put_on_objects_this_turn.contains(&id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ENTERED_SINCE_LAST_TURN_ENDED)
        && !ctx.state.entered_objects_this_turn.contains(&id)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::ATTACKED_LAST_TURN)
        && !ctx.state.attacked_objects_last_turn.contains(&id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::CAME_UNDER_CONTROL_THIS_TURN)
        && !ctx.state.came_under_control_this_turn.contains(&id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::TAPPED_LAND_FOR_MANA_THIS_TURN)
        && !ctx.state.tapped_land_for_mana_this_turn.contains(&id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::COLOR_NOT_IN_COMMANDER_IDENTITY)
        && !controller_commander_identity(ctx)
            .is_some_and(|identity| p.current_colors.iter().any(|c| !identity.contains(c)))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_ALL_CARD_TYPES)
        && !ctx.objects.get(&ctx.source).is_some_and(|src| {
            !src.current_types.is_empty() && p.current_types == src.current_types
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_COLOR_WITH_MANA_SPENT)
        && !ctx
            .state
            .cast_summaries
            .get(&ctx.source)
            .is_some_and(|summary| {
                p.current_colors
                    .iter()
                    .any(|c| summary.colors_spent.contains(c))
            })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SHARES_COLOR_WITH_MOST_RECENT_SPELL)
        && !p
            .current_colors
            .iter()
            .any(|c| ctx.state.most_recent_spell_colors.contains(c))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::EXILED_BY_SOURCE_YOU_CONTROLLED)
        && !(p.zone == ObjectZone::Exile
            && ctx
                .state
                .linked_exiles
                .iter()
                .chain(ctx.state.imprinted_cards.iter())
                .chain(ctx.state.ability_donors_in_exile.iter())
                .any(|(src_id, ids)| {
                    ids.contains(&id)
                        && ctx
                            .objects
                            .get(src_id)
                            .is_some_and(|src| src.controller == Some(ctx.controller))
                }))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::WAS_BLOCKED_THIS_TURN)
        && !(ctx.state.was_blocked_this_turn.contains(&id)
            || ctx.combat.is_some_and(|c| {
                c.attacker(id)
                    .is_some_and(|a| matches!(a.block_status(), BlockStatus::Blocked))
            }))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::CAME_UNDER_YOUR_CONTROL_THIS_TURN)
        && !(ctx.state.came_under_control_this_turn.contains(&id)
            || (p.controller == Some(ctx.controller)
                && !is_controlled_continuously_since_turn_start(ctx, id)))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::STAT_DIFFERS_FROM_BASE)
        && !p.power_toughness.as_ref().is_some_and(|pt| {
            pt.derived.power != pt.base.power || pt.derived.toughness != pt.base.toughness
        })
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::IS_RING_BEARER)
        && !ctx.state.ring_bearer.values().any(|&rb| rb == id)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::IS_HAUNTED)
        && !ctx.state.haunting_target.values().any(|&h| h == id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::STUCK_TOGETHER_FORMING_SOURCE)
        && !ctx.state.is_stuck_together_with(id, ctx.source)
    {
        return false;
    }
    let was_cast = ctx.state.cast_summaries.contains_key(&id)
        || ctx.state.cast_by_controller_objects.contains(&id)
        || ctx.state.cast_from_hand_objects.contains(&id);
    if clause.flags.contains(ObjectFilterFlags::WAS_CAST) && !was_cast {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::WAS_NOT_CAST) && was_cast {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::NOT_MATCHES_CHOSEN_NAME)
        && ctx.state.named_cards.get(&ctx.source).is_some_and(|name| {
            spellwake_contracts::names::EnglishCardName::new(name.clone())
                .ok()
                .is_some_and(|card_name| ctx.name_rules.has_name(&p.current_names, &card_name))
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ATTACHED_TO_CONTROLLED_CREATURE)
        && !matches!(
            p.attached_to,
            Some(TargetRef::Object(host))
                if ctx.objects.get(&host).is_some_and(|h| {
                    h.zone == ObjectZone::Battlefield
                        && h.is_creature()
                        && h.controller == Some(ctx.controller)
                })
        )
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ENCHANTED_BY_CONTROLLER_AURA)
        && !ctx.objects.values().any(|att| {
            att.zone == ObjectZone::Battlefield
                && att.attached_to == Some(TargetRef::Object(id))
                && att.controller == Some(ctx.controller)
                && att.has_type(CardType::Enchantment)
                && matches!(
                    att.attachment_kind,
                    Some(crate::attachment::AttachmentKind::Aura(_))
                )
        })
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::TRANSFORMED)
        && !ctx
            .cards
            .get(id)
            .is_some_and(crate::object_identity::GameObject::transformed)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::LEAST_TOUGHNESS) {
        let Some(pt) = p.power_toughness.as_ref() else {
            return false;
        };
        let min_t = ctx
            .objects
            .values()
            .filter(|o| in_stat_scope(o) && o.has_type(CardType::Creature))
            .filter_map(|o| o.power_toughness.as_ref().map(|s| &s.derived.toughness))
            .min();
        if min_t != Some(&pt.derived.toughness) {
            return false;
        }
    }
    if clause.flags.contains(ObjectFilterFlags::LEAST_MANA_VALUE) {
        let Some(my_mv) = object_mana_value(ctx, p) else {
            return false;
        };
        let min_mv = ctx
            .objects
            .values()
            .filter(|o| {
                in_stat_scope(o)
                    && clause.any_types.matches_any(&o.current_types)
                    && clause.required_types.matches_all(&o.current_types)
                    && clause.forbidden_types.matches_none(&o.current_types)
            })
            .filter_map(|o| object_mana_value(ctx, o))
            .min();
        if min_mv.as_ref() != Some(&my_mv) {
            return false;
        }
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::HAS_NONBASIC_LAND_TYPE)
        && !p
            .current_land_subtypes
            .iter()
            .any(|lt| lt.basic().is_none())
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_GAME)
        && !ctx
            .state
            .dealt_damage_by_source_this_game
            .get(&ctx.source)
            .is_some_and(|set| set.contains(&id))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::CREWED_SOURCE_THIS_TURN)
        && !ctx
            .state
            .crewers_this_turn(ctx.source)
            .is_some_and(|set| set.contains(&id))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ATTACHED_TO_ENCHANTED_PLAYER)
        && !ctx.state.attachments.get(&ctx.source).is_some_and(|host| {
            matches!(host, TargetRef::Player(_)) && p.attached_to == Some(*host)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::NOT_ENTERED_THIS_TURN)
        && ctx.state.entered_objects_this_turn.contains(&id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DEALT_DAMAGE_TO_SOURCE_THIS_TURN)
        && !ctx.state.damaged_by_source_this_turn(id, ctx.source)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DIDNT_ATTACK_EXCEPT_SUMMONING_SICK)
    {
        let summoning_sick = p.is_creature()
            && !p.has_keyword(super::KeywordAbility::Haste)
            && !p.has_keyword(super::KeywordAbility::SuperHaste)
            && !ctx
                .state
                .controlled_continuously_since_turn_start
                .contains(&id);
        if ctx.state.attacked_objects_this_turn.contains(&id) || summoning_sick {
            return false;
        }
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::MANA_VALUE_EQUALS_CHOSEN_NUMBER)
    {
        let Some(chosen) = ctx.state.entry_chosen_number(ctx.source) else {
            return false;
        };
        let Some(mv) = object_mana_value(ctx, p) else {
            return false;
        };
        if mv != i64::from(chosen).into() {
            return false;
        }
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DEALT_DAMAGE_BY_ATTACHED_HOST_THIS_TURN)
    {
        let host = ctx
            .objects
            .get(&ctx.source)
            .and_then(|src| match src.attached_to {
                Some(TargetRef::Object(h)) => Some(h),
                _ => None,
            });
        if !host.is_some_and(|h| ctx.state.damaged_by_source_this_turn(h, id)) {
            return false;
        }
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ENTERED_OR_CAST_FROM_GRAVEYARD)
        && !ctx.state.entered_or_cast_from_graveyard(id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ENTERED_OR_CAST_FROM_EXILE)
        && !ctx.state.entered_or_cast_from_exile(id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ATTACHED_TO_ANY_PERMANENT)
        && !matches!(p.attached_to, Some(TargetRef::Object(_)))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::HAS_LEGENDARY_EQUIPMENT_ATTACHED)
        && !ctx.objects.values().any(|att| {
            att.zone == ObjectZone::Battlefield
                && att.attached_to == Some(TargetRef::Object(id))
                && att
                    .current_supertypes
                    .contains(&crate::program::Supertype::Legendary)
                && att.has_type(CardType::Artifact)
                && att
                    .current_artifact_subtypes
                    .contains(&crate::program::ArtifactSubtype::Equipment)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::CAN_PRODUCE_COLORLESS_MANA)
        && !object_can_produce_colorless_mana(p)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::CYCLED_OR_DISCARDED_THIS_TURN)
        && !ctx.state.cycled_or_discarded_this_turn(id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SAME_NAME_AS_ANOTHER_CONTROLLED)
        && !ctx.objects.values().any(|other| {
            other.zone == ObjectZone::Battlefield
                && other.object != id
                && other.controller == Some(ctx.controller)
                && ctx
                    .name_rules
                    .shares_name(&p.current_names, &other.current_names)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DIFFERENT_NAME_FROM_EACH_CONTROLLED)
        && ctx.objects.values().any(|other| {
            other.zone == ObjectZone::Battlefield
                && other.object != id
                && other.controller == Some(ctx.controller)
                && ctx
                    .name_rules
                    .shares_name(&p.current_names, &other.current_names)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::NO_SHARED_CREATURE_TYPE_WITH_CONTROLLED_OR_GY)
        && !p.current_creature_subtypes.is_empty()
        && ctx.objects.values().any(|other| {
            other.object != id
                && ((other.zone == ObjectZone::Battlefield
                    && other.controller == Some(ctx.controller))
                    || other.zone == ObjectZone::Graveyard(ctx.controller))
                && !p
                    .current_creature_subtypes
                    .is_disjoint(&other.current_creature_subtypes)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::CONTROLLER_DEALT_COMBAT_DAMAGE_BY_SOURCE)
        && !p.controller.is_some_and(|ctrl| {
            ctx.state
                .combat_damage_dealt_to_player_this_turn
                .contains(&ctx.source)
                && ctx
                    .state
                    .damage_dealt_to_players_this_turn
                    .get(&ctx.source)
                    .is_some_and(|players| players.contains(&ctrl))
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::CAN_BE_ENCHANTED_BY_SOURCE)
        && !ctx
            .objects
            .get(&ctx.source)
            .and_then(|src| match &src.attachment_kind {
                Some(crate::attachment::AttachmentKind::Aura(restriction)) => Some(**restriction),
                _ => None,
            })
            .is_some_and(|restriction| {
                restriction.permits(p, ctx.controller, Some(&ctx.state.seat_teams))
            })
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::CAN_ENCHANT_SOURCE)
        && !ctx.objects.get(&ctx.source).is_some_and(|src| {
            matches!(
                &p.attachment_kind,
                Some(crate::attachment::AttachmentKind::Aura(restriction))
                    if restriction.permits(
                        src,
                        p.controller.unwrap_or(p.owner),
                        Some(&ctx.state.seat_teams),
                    )
            )
        })
    {
        return false;
    }
    if !matches_object_filter_state_flags(
        clause.flags,
        clause.turn_history,
        clause.graveyard_position,
        id,
        p,
        ctx.controller,
        Some(ctx.state),
        ctx.combat,
        Some(ctx.cards),
        Some(ctx.objects),
    ) {
        return false;
    }
    if matches!(
        clause.turn_history,
        Some(
            crate::program::ObjectTurnHistory::AttackingMostLifePlayer
                | crate::program::ObjectTurnHistory::AttackingOpponentWithMostLife
        )
    ) {
        let Some(defender) = ctx
            .combat
            .and_then(|c| c.attacker(id))
            .filter(|a| a.defending_planeswalker().is_none() && a.has_live_attacked_recipient())
            .map(|a| a.defender())
        else {
            return false;
        };
        let Some(life) = ctx.life else {
            return false;
        };
        let opponents_only = matches!(
            clause.turn_history,
            Some(crate::program::ObjectTurnHistory::AttackingOpponentWithMostLife)
        );
        if opponents_only
            && !ctx
                .state
                .is_opponent_of(ctx.participants, ctx.controller, defender)
        {
            return false;
        }
        let Some(def_life) = life.get(defender) else {
            return false;
        };
        let max_life = ctx
            .participants
            .iter()
            .copied()
            .filter(|&seat| {
                !opponents_only
                    || ctx
                        .state
                        .is_opponent_of(ctx.participants, ctx.controller, seat)
            })
            .filter_map(|seat| life.get(seat))
            .max();
        if max_life != Some(def_life) {
            return false;
        }
    }
    if matches!(
        clause.turn_history,
        Some(
            crate::program::ObjectTurnHistory::CrewedSourceThisTurn
                | crate::program::ObjectTurnHistory::TappedForSourceAbilitiesThisTurn
        )
    ) && !ctx
        .state
        .crewed_by_this_turn
        .get(&ctx.source)
        .is_some_and(|set| set.contains(&id))
    {
        return false;
    }
    if matches!(
        clause.turn_history,
        Some(crate::program::ObjectTurnHistory::AttackedLoopPlayer)
    ) {
        let attacked_loop = loop_player.is_some_and(|seat| {
            ctx.state
                .attacked_by_objects_this_turn
                .get(&seat)
                .is_some_and(|ids| ids.contains(&id))
                || ctx.combat.is_some_and(|c| {
                    c.attacker(id).is_some_and(|a| {
                        a.defending_planeswalker().is_none() && a.defender() == seat
                    })
                })
        });
        if !attacked_loop {
            return false;
        }
    }
    if let Some(crate::program::ObjectTurnHistory::NthSpellCastThisTurn {
        ordinal,
        card_types,
        subtype,
    }) = clause.turn_history
    {
        let target_ord = usize::from(ordinal);
        let obj_card = ctx.cards.get(id).and_then(|c| c.card_id());
        let ok = target_ord > 0
            && p.controller
                .and_then(|ctrl| ctx.state.cast_spells_this_turn.get(&ctrl))
                .is_some_and(|records| {
                    let mut matched_idx = 0usize;
                    for rec in records {
                        if !card_types.is_empty()
                            && (rec.types.bits() & card_types.bits()) != card_types.bits()
                        {
                            continue;
                        }
                        if let Some(sub) = subtype
                            && !rec.subtypes.contains(&sub)
                        {
                            continue;
                        }
                        matched_idx = matched_idx.saturating_add(1);
                        if rec.object == id || (obj_card.is_some() && obj_card == rec.card) {
                            return matched_idx == target_ord;
                        }
                    }
                    false
                });
        if !ok {
            return false;
        }
    }
    if matches!(
        clause.turn_history,
        Some(crate::program::ObjectTurnHistory::BlockedOrBlockedByTargetThisTurn)
    ) {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::COIN_FLIP_TAILS_THIS_WAY)
        && ctx.state.last_coin_flip_results.last() != Some(&false)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::DEALT_COMBAT_DAMAGE_TO_CONTROLLER_THIS_TURN)
        && !ctx
            .state
            .has_dealt_combat_damage_to_player_this_turn(id, ctx.controller)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::DRAWN_THIS_TURN)
        && !ctx.state.objects_drawn_this_turn.contains(&id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::CAST_FROM_OUTSIDE_HAND)
        && !ctx.state.cast_summaries.get(&id).is_some_and(|summary| {
            summary.cast_from_outside_hand || summary.cast_from_graveyard || summary.cast_from_exile
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ATTACHED_TO_CONTROLLED_PERMANENT)
        && !matches!(
            p.attached_to,
            Some(TargetRef::Object(host))
                if ctx.objects.get(&host).is_some_and(|h| {
                    h.zone == ObjectZone::Battlefield && h.controller == Some(ctx.controller)
                })
        )
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::CONTROLLED_BY_CHOSEN_PLAYER)
        && !ctx
            .state
            .entry_player_choices
            .get(&ctx.source)
            .copied()
            .is_some_and(|seat| p.controller == Some(seat))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::HAS_AT_LEAST_ONE_TARGET)
        || clause
            .flags
            .contains(ObjectFilterFlags::SINGLE_TARGET_SPELL)
        || clause
            .flags
            .contains(ObjectFilterFlags::TARGETS_CONTROLLED_PERMANENT)
        || clause.flags.contains(ObjectFilterFlags::TARGETS_COMMANDER)
        || clause
            .extra_flags
            .contains(crate::program::ExtraObjectFlags::TARGETS_SINGLE_PLAYER)
        || clause.flags.contains(ObjectFilterFlags::TARGETS_SOURCE)
        || clause.flags.contains(ObjectFilterFlags::EXCLUDE_TARGET)
        || clause.target_requirement.is_some()
        || clause.targeted_by.is_some()
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ATTACKED_CONTROLLER_THIS_TURN)
        && !(ctx
            .state
            .attacked_by_objects_this_turn
            .get(&ctx.controller)
            .is_some_and(|set| set.contains(&id))
            || ctx
                .combat
                .and_then(|c| c.attacker(id))
                .is_some_and(|a| a.defender() == ctx.controller))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ATTACKED_OPPONENT_THIS_TURN)
        && !(ctx
            .state
            .attacked_by_objects_this_turn
            .iter()
            .any(|(&victim, set)| {
                ctx.state
                    .is_opponent_of(ctx.participants, ctx.controller, victim)
                    && set.contains(&id)
            })
            || ctx.combat.and_then(|c| c.attacker(id)).is_some_and(|a| {
                ctx.state
                    .is_opponent_of(ctx.participants, ctx.controller, a.defender())
            }))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::BLOCKED_BY_SOURCE_THIS_COMBAT)
        && !ctx.combat.is_some_and(|c| {
            c.blockers()
                .any(|b| b.combatant().object() == ctx.source && b.attackers().contains(&id))
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::BLOCKED_BY_TARGET_THIS_TURN)
        && !ctx
            .trigger_subject
            .is_some_and(|blocker| ctx.state.was_blocked_by_this_turn(id, blocker))
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::BLOCKED_OR_BLOCKED_BY_TARGET_THIS_TURN)
        && !ctx.trigger_subject.is_some_and(|other| {
            ctx.state.was_blocked_by_this_turn(id, other)
                || ctx.state.was_blocked_by_this_turn(other, id)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::CONTROLLED_BY_ACTIVE_PLAYER)
    {
        let active = ctx.state.active_player_seat.unwrap_or(ctx.active_player);
        if p.controller != Some(active) {
            return false;
        }
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::NOT_PUT_INTO_GY_THIS_COMBAT)
        && ctx.state.was_put_into_gy_this_combat(id)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ATTACKING_OWNER_OR_OWNED_PERMANENT)
        && !ctx.combat.and_then(|c| c.attacker(id)).is_some_and(|a| {
            if !a.has_live_attacked_recipient() {
                return false;
            }
            match a.defending_planeswalker() {
                Some(pw_id) => ctx
                    .objects
                    .get(&pw_id)
                    .is_some_and(|pw| pw.owner == p.owner),
                None => a.defender() == p.owner,
            }
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::ATTACKING_LOOP_PLAYER)
        && !loop_player.or(ctx.related_player).is_some_and(|seat| {
            ctx.combat.and_then(|c| c.attacker(id)).is_some_and(|a| {
                a.has_live_attacked_recipient()
                    && (a.defender() == seat
                        || a.defending_planeswalker().is_some_and(|def_id| {
                            ctx.objects
                                .get(&def_id)
                                .is_some_and(|o| o.controller == Some(seat))
                        }))
            })
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::HAS_ACTIVATED_NON_MANA_ABILITY)
        && !object_has_activated_non_mana_ability(p)
    {
        return false;
    }
    if clause.flags.contains(ObjectFilterFlags::HAS_MANA_ABILITY) && !object_has_mana_ability(p) {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::SAME_NAME_AS_ANOTHER_BATTLEFIELD)
        && !ctx.objects.values().any(|other| {
            other.zone == ObjectZone::Battlefield
                && other.object != id
                && ctx
                    .name_rules
                    .shares_name(&p.current_names, &other.current_names)
        })
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::POWER_GREATER_THAN_BASE)
        && !p
            .power_toughness
            .as_ref()
            .is_some_and(|pt| pt.derived.power > pt.base.power)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::POWER_DIFFERENT_FROM_BASE)
        && !p
            .power_toughness
            .as_ref()
            .is_some_and(|pt| pt.derived.power != pt.base.power)
    {
        return false;
    }
    if clause
        .flags
        .contains(ObjectFilterFlags::TOUGHNESS_DIFFERENT_FROM_BASE)
        && !p
            .power_toughness
            .as_ref()
            .is_some_and(|pt| pt.derived.toughness != pt.base.toughness)
    {
        return false;
    }
    if let Some(land_type) = clause.controller_controls_land_type
        && !p.controller.is_some_and(|seat| {
            ctx.objects.values().any(|other| {
                other.zone == ObjectZone::Battlefield
                    && other.controller == Some(seat)
                    && other.has_type(CardType::Land)
                    && other.current_land_subtypes.contains(&land_type)
            })
        })
    {
        return false;
    }
    let _ = clause
        .flags
        .contains(ObjectFilterFlags::NOT_CHOSEN_THIS_WAY);
    if let Some(tag) = clause.required_keyword_tag
        && !object_has_keyword_tag(p, tag)
    {
        return false;
    }
    if let Some(tag) = clause.forbidden_keyword_tag
        && object_has_keyword_tag(p, tag)
    {
        return false;
    }
    if let Some(min_types) = clause.min_card_types
        && p.current_types.len() < usize::from(min_types)
    {
        return false;
    }
    if let Some(min_subtypes) = clause.min_creature_types
        && p.current_creature_subtypes.len() < usize::from(min_subtypes)
    {
        return false;
    }
    if let Some(mask) = clause.can_produce_mana
        && !object_can_produce_mana_in_mask(p, mask)
    {
        return false;
    }
    if let Some(mask) = clause.exact_colors
        && object_color_mask(&p.current_colors) != mask
    {
        return false;
    }
    if !clause.all_colors_required.is_empty()
        && !colors_from_mask(clause.all_colors_required).is_subset(&p.current_colors)
    {
        return false;
    }
    let eval_anchor = |anchor: DynamicStatAnchor| -> Option<RulesInteger> {
        eval_dynamic_stat_anchor(ctx, p, anchor)
    };
    if let PowerFilter::CompareAnchor { op, anchor } = clause.power
        && !p
            .power_toughness
            .as_ref()
            .zip(eval_anchor(anchor))
            .is_some_and(|(stats, bound)| op.evaluate(&stats.derived.power, &bound))
    {
        return false;
    }
    if let ToughnessFilter::CompareAnchor { op, anchor } = clause.toughness
        && !p
            .power_toughness
            .as_ref()
            .zip(eval_anchor(anchor))
            .is_some_and(|(stats, bound)| op.evaluate(&stats.derived.toughness, &bound))
    {
        return false;
    }
    if let ManaValueFilter::CompareAnchor { op, anchor } = clause.mana_value
        && !object_mana_value(ctx, p)
            .zip(eval_anchor(anchor))
            .is_some_and(|(mv, bound)| op.evaluate(&mv, &bound))
    {
        return false;
    }
    if matches!(clause.power, PowerFilter::AtMostControlledCreatureCount)
        && !p.power_toughness.as_ref().is_some_and(|stats| {
            let count = ctx
                .objects
                .values()
                .filter(|c| {
                    c.zone == ObjectZone::Battlefield
                        && c.is_creature()
                        && c.controller == Some(ctx.controller)
                })
                .count();
            stats.derived.power <= RulesInteger::from_usize(count)
        })
    {
        return false;
    }
    if let Some(bound) = clause.dynamic_stat_bound {
        let cand_val = match bound.stat {
            FilterStatKind::IsModal => {
                let is_modal = ctx
                    .cards
                    .get(p.object)
                    .and_then(|phys| {
                        ctx.state
                            .copiable_definition_in_world(phys, ctx.cards, ctx.programs)
                    })
                    .is_some_and(|(prog, _)| prog.is_modal_spell());
                Some(RulesInteger::from(i64::from(is_modal)))
            }
            FilterStatKind::ObjectControllerGraveyardSize => {
                let seat = p.controller.unwrap_or(p.owner);
                Some(RulesInteger::from_usize(
                    ctx.cards
                        .iter()
                        .filter(|o| o.zone() == ObjectZone::Graveyard(seat))
                        .count(),
                ))
            }
            FilterStatKind::ObjectControllerLandCount => {
                let seat = p.controller.unwrap_or(p.owner);
                let count = ctx
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.controller == Some(seat)
                            && o.has_type(CardType::Land)
                    })
                    .count();
                Some(RulesInteger::from_usize(count))
            }
            FilterStatKind::ObjectControllerCombatDamageSourcesOfSubtype(ct) => {
                let seat = p.controller.unwrap_or(p.owner);
                let sources: BTreeSet<ObjectId> = ctx
                    .state
                    .turn_damage_records
                    .iter()
                    .filter(|rec| {
                        rec.combat
                            && rec.amount > 0
                            && rec.target_player == Some(seat)
                            && rec.source_subtypes.contains(&ct)
                            && ctx.state.turn_damage_record_within_roi(
                                ctx.participants,
                                ctx.controller,
                                rec,
                                Some(ctx.objects),
                            )
                    })
                    .map(|rec| rec.source)
                    .collect();
                Some(RulesInteger::from_usize(sources.len()))
            }
            FilterStatKind::Loyalty => {
                if p.zone == ObjectZone::Battlefield {
                    let has_printed_loyalty = ctx
                        .cards
                        .get(p.object)
                        .and_then(|phys| {
                            ctx.state
                                .copiable_definition_in_world(phys, ctx.cards, ctx.programs)
                        })
                        .is_some_and(|(prog, _)| prog.printed_loyalty.is_some());
                    if p.has_type(CardType::Planeswalker) || has_printed_loyalty {
                        Some(ctx.state.permanent_counter_count(
                            p.object,
                            crate::effects::CounterKind::Loyalty,
                        ))
                    } else {
                        None
                    }
                } else {
                    ctx.cards
                        .get(p.object)
                        .and_then(|phys| {
                            ctx.state
                                .copiable_definition_in_world(phys, ctx.cards, ctx.programs)
                        })
                        .and_then(|(prog, _)| prog.printed_loyalty.clone())
                }
            }
            stat => eval_object_stat(p, stat, || object_mana_value(ctx, p)),
        };
        let rhs_val: Option<RulesInteger> = match bound.value {
            DynamicBoundValue::Const(n) => Some(RulesInteger::from(i64::from(n))),
            DynamicBoundValue::Devotion(colors) => {
                let mut total: usize = 0;
                for o in ctx.objects.values() {
                    if o.zone != ObjectZone::Battlefield || o.controller != Some(ctx.controller) {
                        continue;
                    }
                    if let Some(phys) = ctx.cards.get(o.object)
                        && let Some((prog, _)) =
                            ctx.state
                                .copiable_definition_in_world(phys, ctx.cards, ctx.programs)
                    {
                        total = total.saturating_add(program_color_mana_symbols(prog, colors));
                    }
                }
                if !colors.is_empty() {
                    total = total.saturating_add(super::evaluation::devotion_bonus_for(
                        ctx.controller,
                        ctx.objects,
                    ));
                }
                Some(RulesInteger::from_usize(total))
            }
            DynamicBoundValue::ControllerDomain => {
                let mut basic_types = BTreeSet::new();
                for o in ctx.objects.values() {
                    if o.zone == ObjectZone::Battlefield
                        && o.controller == Some(ctx.controller)
                        && o.has_type(CardType::Land)
                    {
                        for sub in &o.current_land_subtypes {
                            if let Some(basic) = sub.basic() {
                                basic_types.insert(basic);
                            }
                        }
                    }
                }
                Some(RulesInteger::from_usize(basic_types.len()))
            }
            DynamicBoundValue::ObjectControllerHandSize => {
                let owner_or_ctrl = p.controller.unwrap_or(p.owner);
                Some(RulesInteger::from_usize(
                    ctx.cards
                        .iter()
                        .filter(|o| o.zone() == ObjectZone::Hand(owner_or_ctrl))
                        .count(),
                ))
            }
            DynamicBoundValue::CandidateCounters(kind) => {
                Some(ctx.state.permanent_counter_count(id, kind))
            }
            DynamicBoundValue::OpponentsLifeLostThisTurn => {
                let mut total: RulesInteger = 0.into();
                for seat in ctx.participants {
                    if ctx
                        .state
                        .is_opponent_of(ctx.participants, ctx.controller, *seat)
                    {
                        total = total.plus(
                            ctx.state
                                .life_lost_this_turn
                                .get(seat)
                                .unwrap_or(&RulesInteger::from(0)),
                        );
                    }
                }
                Some(total)
            }
            DynamicBoundValue::AttachedHostStat(stat) => ctx
                .objects
                .get(&ctx.source)
                .and_then(|s| match s.attached_to {
                    Some(TargetRef::Object(host_id)) => ctx.objects.get(&host_id),
                    _ => None,
                })
                .and_then(|host| eval_object_stat(host, stat, || object_mana_value(ctx, host))),
            DynamicBoundValue::ControllerSubtypeUnionCount(first, second) => {
                let count = ctx
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.controller == Some(ctx.controller)
                            && (o.current_creature_subtypes.contains(&first)
                                || second.is_some_and(|s| o.current_creature_subtypes.contains(&s)))
                    })
                    .count();
                Some(RulesInteger::from_usize(count))
            }
            DynamicBoundValue::TriggerSubjectStat(stat) => ctx
                .trigger_subject
                .and_then(|tid| ctx.objects.get(&tid))
                .and_then(|to| eval_object_stat(to, stat, || object_mana_value(ctx, to))),
            DynamicBoundValue::CandidateColorManaSymbols(colors) => {
                ctx.cards.get(id).and_then(|phys| {
                    ctx.state
                        .copiable_definition_in_world(phys, ctx.cards, ctx.programs)
                        .map(|(prog, _)| {
                            RulesInteger::from_usize(program_color_mana_symbols(prog, colors))
                        })
                })
            }
            DynamicBoundValue::EntryChosenNumber(None) => ctx
                .state
                .entry_chosen_number(ctx.source)
                .map(|n| RulesInteger::from(i64::from(n))),
            DynamicBoundValue::EntryChosenNumber(Some(_)) => None,
            DynamicBoundValue::ObjectControllerGraveyardTypeCount(card_type) => {
                let seat = p.controller.unwrap_or(p.owner);
                let count = ctx
                    .cards
                    .iter()
                    .filter(|o| {
                        o.zone() == ObjectZone::Graveyard(seat)
                            && ctx.objects.get(&o.id()).map_or_else(
                                || {
                                    ctx.state
                                        .copiable_definition_in_world(o, ctx.cards, ctx.programs)
                                        .is_some_and(|(prog, _)| prog.has_type(card_type))
                                },
                                |view| view.has_type(card_type),
                            )
                    })
                    .count();
                Some(RulesInteger::from_usize(count))
            }
            DynamicBoundValue::LastMovedStatOffset { .. }
            | DynamicBoundValue::CoinFlipsWon
            | DynamicBoundValue::CoinFlipsLost => None,
            DynamicBoundValue::SourceDraftNotedMaxNumber => {
                let max_val = ctx
                    .objects
                    .get(&ctx.source)
                    .map(|src_obj| {
                        src_obj
                            .current_names
                            .iter()
                            .map(|n| {
                                ctx.state
                                    .draft_notes
                                    .highest_noted_number(ctx.controller, n.as_str())
                            })
                            .max()
                            .unwrap_or(0)
                    })
                    .unwrap_or(0);
                Some(i64::from(max_val).into())
            }
        };
        if !cand_val
            .zip(rhs_val)
            .is_some_and(|(lhs, rhs)| bound.op.evaluate(&lhs, &rhs))
        {
            return false;
        }
    }
    if let Some(da) = clause.draft_or_agenda() {
        use crate::program::DraftOrAgendaFilter;
        let matched = match da {
            DraftOrAgendaFilter::NotedCardName(key) => p.current_names.iter().any(|n| {
                ctx.state
                    .draft_notes
                    .has_noted_card_name(ctx.controller, key.as_str(), n.as_str())
            }),
            DraftOrAgendaFilter::NotedCreatureType(key) => {
                ctx.state.draft_notes.has_noted_creature_type(
                    ctx.controller,
                    key.as_str(),
                    &p.current_creature_subtypes,
                )
            }
            DraftOrAgendaFilter::DraftColors(key) => {
                let mask = ctx
                    .state
                    .draft_notes
                    .noted_colors(ctx.controller, key.as_str());
                p.current_colors.iter().any(|c| mask.contains(*c))
            }
            DraftOrAgendaFilter::ExiledWithCardsNamed(key) => ctx
                .state
                .draft_notes
                .is_exiled_with_named(ctx.controller, key.as_str(), id),
            DraftOrAgendaFilter::SourceDoubleAgendaAnyName => {
                let first = ctx.state.named_cards.get(&ctx.source);
                let second = ctx.state.second_named_cards.get(&ctx.source);
                first.is_some_and(|n| {
                    p.current_names
                        .iter()
                        .any(|cn| cn.as_str().eq_ignore_ascii_case(n))
                }) || second.is_some_and(|n| {
                    p.current_names
                        .iter()
                        .any(|cn| cn.as_str().eq_ignore_ascii_case(n))
                })
            }
            DraftOrAgendaFilter::SourceDoubleAgendaOtherName => {
                let first = ctx.state.named_cards.get(&ctx.source);
                let second = ctx.state.second_named_cards.get(&ctx.source);
                first.is_some_and(|n| {
                    p.current_names
                        .iter()
                        .any(|cn| cn.as_str().eq_ignore_ascii_case(n))
                }) || second.is_some_and(|n| {
                    p.current_names
                        .iter()
                        .any(|cn| cn.as_str().eq_ignore_ascii_case(n))
                })
            }
            DraftOrAgendaFilter::TouchedBySourceFlip => ctx
                .state
                .last_physical_flip_touched
                .get(&ctx.source)
                .is_some_and(|touched| touched.contains(&id)),
            other => {
                ctx.state
                    .matches_extended_draft_filter(other, p, Some(ctx.source), None, None)
            }
        };
        if !matched {
            return false;
        }
    }
    if let Some(rel_pred) = clause.relation_predicate {
        let mut refs: Vec<&ObjectCharacteristics> = Vec::new();
        match rel_pred.reference {
            RelationReference::Source => {
                if let Some(o) = ctx.objects.get(&ctx.source) {
                    refs.push(o);
                }
            }
            RelationReference::TriggerSubject => {
                if let Some(o) = ctx.trigger_subject.and_then(|tid| ctx.objects.get(&tid)) {
                    refs.push(o);
                }
            }
            RelationReference::AttachedHost => {
                if let Some(o) = ctx
                    .objects
                    .get(&ctx.source)
                    .and_then(|s| match s.attached_to {
                        Some(TargetRef::Object(host_id)) => ctx.objects.get(&host_id),
                        _ => None,
                    })
                {
                    refs.push(o);
                }
            }
            RelationReference::AnotherBattlefieldPermanent => {
                for (oid, o) in ctx.objects {
                    if *oid != id
                        && o.zone == ObjectZone::Battlefield
                        && ctx.state.object_within_roi(
                            ctx.participants,
                            ctx.controller,
                            o.object,
                            o.controller,
                            o.owner,
                        )
                    {
                        refs.push(o);
                    }
                }
            }
            RelationReference::AnotherSameControllerPermanent => {
                for (oid, o) in ctx.objects {
                    if *oid != id
                        && o.zone == ObjectZone::Battlefield
                        && p.controller.is_some()
                        && o.controller == p.controller
                        && ctx.state.object_within_roi(
                            ctx.participants,
                            ctx.controller,
                            o.object,
                            o.controller,
                            o.owner,
                        )
                    {
                        refs.push(o);
                    }
                }
            }
            RelationReference::ControllerTopLibraryCard => {
                if let Some(top_id) = ctx.cards.library(ctx.controller).first().copied()
                    && let Some(o) = ctx.objects.get(&top_id)
                {
                    refs.push(o);
                }
            }
            RelationReference::AnyTopLibraryCard => {
                for top_id in ctx.cards.top_library_cards() {
                    if let Some(o) = ctx.objects.get(&top_id)
                        && ctx.state.object_within_roi(
                            ctx.participants,
                            ctx.controller,
                            o.object,
                            o.controller,
                            o.owner,
                        )
                    {
                        refs.push(o);
                    }
                }
            }
            RelationReference::ExiledWithSource => {
                for list in [
                    ctx.state.imprinted_cards.get(&ctx.source),
                    ctx.state.ability_donors_in_exile.get(&ctx.source),
                    ctx.state.linked_exiles.get(&ctx.source),
                ]
                .into_iter()
                .flatten()
                {
                    for &eid in list {
                        if let Some(o) = ctx.objects.get(&eid)
                            && o.zone == ObjectZone::Exile
                        {
                            refs.push(o);
                        }
                    }
                }
            }
            RelationReference::BattlefieldMatching {
                card_type,
                controller: ref_ctrl,
                exclude_self,
            } => {
                for (oid, o) in ctx.objects {
                    if o.zone != ObjectZone::Battlefield || (exclude_self && *oid == id) {
                        continue;
                    }
                    if let Some(ct) = card_type
                        && !o.current_types.contains(&ct)
                    {
                        continue;
                    }
                    if !ctx.state.object_within_roi(
                        ctx.participants,
                        ctx.controller,
                        o.object,
                        o.controller,
                        o.owner,
                    ) {
                        continue;
                    }
                    let ctrl_ok = match ref_ctrl {
                        ControllerFilter::Any => true,
                        ControllerFilter::You => o.controller == Some(ctx.controller),
                        ControllerFilter::Opponent => o.controller.is_some_and(|c| {
                            c != ctx.controller
                                && !crate::variants::are_teammates(
                                    &ctx.state.seat_teams,
                                    ctx.controller,
                                    c,
                                )
                        }),
                        ControllerFilter::Player(seat) => o.controller == Some(seat),
                        _ => false,
                    };
                    if ctrl_ok {
                        refs.push(o);
                    }
                }
            }
            RelationReference::GraveyardMatching {
                card_type,
                owner: ref_owner,
            } => {
                for o in ctx.objects.values() {
                    let ObjectZone::Graveyard(gy_owner) = o.zone else {
                        continue;
                    };
                    if let Some(ct) = card_type
                        && !o.current_types.contains(&ct)
                    {
                        continue;
                    }
                    if !ctx.state.object_within_roi(
                        ctx.participants,
                        ctx.controller,
                        o.object,
                        o.controller,
                        o.owner,
                    ) {
                        continue;
                    }
                    let owner_ok = match ref_owner {
                        ControllerFilter::Any => true,
                        ControllerFilter::You => gy_owner == ctx.controller,
                        ControllerFilter::Opponent => {
                            ctx.state
                                .is_opponent_of(ctx.participants, ctx.controller, gy_owner)
                        }
                        ControllerFilter::Player(seat) => gy_owner == seat,
                        _ => false,
                    };
                    if owner_ok {
                        refs.push(o);
                    }
                }
            }
            RelationReference::Target
            | RelationReference::LastMoved
            | RelationReference::Bound(_)
            | RelationReference::AnotherInLastMoved
            | RelationReference::AnotherInBound(_)
            | RelationReference::SpellCastThisTurn
            | RelationReference::ConvokedSource
            | RelationReference::SplicedOntoTargetSpell => {}
        }
        let matched = eval_relation_predicate(
            p,
            &refs,
            rel_pred,
            ctx.name_rules,
            ctx.controller,
            ctx.combat,
            Some(ctx.state),
        );
        if !matched {
            return false;
        }
    }
    let excluded = BTreeSet::new();
    // Exact-name and name-substring matching already ran above with NameRules (interchangeable names).
    let mut static_clause = clause;
    static_clause.clear_exact_name();
    static_clause.name_contains = None;
    static_clause.name_rule = None;
    static_clause.matches_static_characteristics(p, &excluded, || object_mana_value(ctx, p))
}

pub(crate) fn matches_world_object_filter(
    ctx: &WorldEvalCtx<'_>,
    filter: ObjectFilter,
    p: &ObjectCharacteristics,
) -> bool {
    if !ctx.state.object_within_roi(
        ctx.participants,
        ctx.controller,
        p.object,
        p.controller,
        p.owner,
    ) {
        return false;
    }
    filter.any_clause(|&clause| matches_world_clause(ctx, clause, p))
}

#[allow(dead_code)]
fn matches_world_object_filter_with_loop(
    ctx: &WorldEvalCtx<'_>,
    loop_player: Option<SeatId>,
    filter: ObjectFilter,
    p: &ObjectCharacteristics,
) -> bool {
    if !ctx.state.object_within_roi(
        ctx.participants,
        ctx.controller,
        p.object,
        p.controller,
        p.owner,
    ) {
        return false;
    }
    filter.any_clause(|&clause| matches_world_clause_with_loop(ctx, loop_player, clause, p))
}

fn count_zone_for_seat(
    ctx: &WorldEvalCtx<'_>,
    zone: ValueZone,
    filter: ObjectFilter,
    seat: SeatId,
) -> usize {
    match zone {
        ValueZone::Battlefield => {
            let scoped = filter.of_player(seat);
            ctx.objects
                .values()
                .filter(|o| {
                    o.zone == ObjectZone::Battlefield && matches_world_object_filter(ctx, scoped, o)
                })
                .count()
        }
        ValueZone::Graveyard(_) => ctx
            .objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Graveyard(seat) && matches_world_object_filter(ctx, filter, o)
            })
            .count(),
        ValueZone::Hand(_) => ctx
            .objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Hand(seat) && matches_world_object_filter(ctx, filter, o)
            })
            .count(),
        ValueZone::Library(_) => ctx
            .objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Library(seat) && matches_world_object_filter(ctx, filter, o)
            })
            .count(),
        ValueZone::Exile(_) => ctx
            .objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Exile
                    && o.owner == seat
                    && matches_world_object_filter(ctx, filter, o)
            })
            .count(),
        ValueZone::Stack => ctx
            .objects
            .values()
            .filter(|o| o.zone == ObjectZone::Stack && matches_world_object_filter(ctx, filter, o))
            .count(),
        ValueZone::Command(_) => ctx
            .objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Command
                    && o.owner == seat
                    && matches_world_object_filter(ctx, filter, o)
            })
            .count(),
        ValueZone::AllGraveyards => ctx
            .objects
            .values()
            .filter(|o| {
                matches!(o.zone, ObjectZone::Graveyard(_))
                    && matches_world_object_filter(ctx, filter, o)
            })
            .count(),
        ValueZone::AllHands => ctx
            .objects
            .values()
            .filter(|o| {
                matches!(o.zone, ObjectZone::Hand(_)) && matches_world_object_filter(ctx, filter, o)
            })
            .count(),
        ValueZone::OpponentsHands => ctx
            .objects
            .values()
            .filter(|o| {
                matches!(o.zone, ObjectZone::Hand(s) if ctx.state.is_opponent_of(ctx.participants, ctx.controller, s))
                    && matches_world_object_filter(ctx, filter, o)
            })
            .count(),
        ValueZone::OpponentsGraveyards => ctx
            .objects
            .values()
            .filter(|o| {
                matches!(o.zone, ObjectZone::Graveyard(s) if ctx.state.is_opponent_of(ctx.participants, ctx.controller, s))
                    && matches_world_object_filter(ctx, filter, o)
            })
            .count(),
        ValueZone::LinkedExile => ctx
            .objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Exile
                    && (ctx
                        .state
                        .imprinted_cards
                        .get(&ctx.source)
                        .is_some_and(|list| list.contains(&o.object))
                        || ctx
                            .state
                            .ability_donors_in_exile
                            .get(&ctx.source)
                            .is_some_and(|list| list.contains(&o.object))
                        || ctx
                            .state
                            .linked_exiles
                            .get(&ctx.source)
                            .is_some_and(|list| list.contains(&o.object)))
                    && matches_world_object_filter(ctx, filter, o)
            })
            .count(),
        ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => 0,
    }
}

/// Evaluate a single [`ObjectStatKind`] on a world-snapshot object.
fn eval_world_object_stat(
    ctx: &WorldEvalCtx<'_>,
    o: &ObjectCharacteristics,
    stat: ObjectStatKind,
) -> Option<RulesInteger> {
    match stat {
        ObjectStatKind::Power => o
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.power.clone()),
        ObjectStatKind::Toughness => o
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.toughness.clone()),
        ObjectStatKind::BasePower => o.power_toughness.as_ref().map(|pt| pt.base.power.clone()),
        ObjectStatKind::BaseToughness => o
            .power_toughness
            .as_ref()
            .map(|pt| pt.base.toughness.clone()),
        ObjectStatKind::ManaValue => object_mana_value(ctx, o),
        ObjectStatKind::Loyalty => Some(
            ctx.state
                .permanent_counter_count(o.object, CounterKind::Loyalty),
        ),
        ObjectStatKind::ColorCount => Some(RulesInteger::from_usize(o.current_colors.len())),
        ObjectStatKind::MutatedCount => Some(RulesInteger::from_usize(
            ctx.cards.get(o.object).map_or(0, |c| c.times_mutated()),
        )),
        ObjectStatKind::Intensity => Some(RulesInteger::from(i64::from(o.intensity))),
        ObjectStatKind::TimesAttackedThisTurn => Some(RulesInteger::from(i64::from(
            ctx.state.times_attacked_this_turn(o.object),
        ))),
        ObjectStatKind::EntryChosenNumber => Some(RulesInteger::from(i64::from(
            ctx.state.entry_chosen_number(o.object).unwrap_or(0),
        ))),
        ObjectStatKind::ColoredManaSymbols => Some(o.defined.total_colored_mana_symbols.clone()),
        ObjectStatKind::ManaSymbolsOfColor(color) => Some(
            o.defined
                .colored_mana_symbols
                .get(&color)
                .cloned()
                .unwrap_or_else(|| 0.into()),
        ),
        ObjectStatKind::TimesRegeneratedThisTurn => Some(RulesInteger::from(i64::from(
            ctx.state.regenerated_this_turn(o.object),
        ))),
        ObjectStatKind::TotalToxic => Some(o.toxic_value.clone().unwrap_or_else(|| 0.into())),
        ObjectStatKind::ModesChosen => Some(RulesInteger::from_usize(
            ctx.state
                .spell_chosen_mode_counts
                .get(&o.object)
                .copied()
                .unwrap_or(0),
        )),
        ObjectStatKind::HasNonKeywordAbilities => {
            Some(RulesInteger::from(i64::from(o.has_non_keyword_abilities())))
        }
        ObjectStatKind::WordsInName => Some(RulesInteger::from_usize(
            crate::program::count_words_in_names(&o.current_names),
        )),
        ObjectStatKind::UniqueVowelsInName => Some(RulesInteger::from_usize(
            crate::program::count_unique_vowels_in_names(&o.current_names),
        )),
        ObjectStatKind::ChosenLetterCountInName(slot) => {
            let letter_num = if slot.is_some() {
                None
            } else {
                ctx.state
                    .object_state_track_ints
                    .get(&(ctx.source, "chosen_letter".to_string()))
            };
            let count = letter_num
                .and_then(RulesInteger::to_usize)
                .and_then(crate::program::decode_chosen_letter)
                .map_or(0, |ch| {
                    crate::program::count_letter_occurrences_in_names(&o.current_names, ch)
                });
            Some(RulesInteger::from_usize(count))
        }
        other @ (ObjectStatKind::LinesOfRulesText
        | ObjectStatKind::LinesOfFlavorText
        | ObjectStatKind::CapitalLettersInRulesText
        | ObjectStatKind::PunctuationMarksInTextBox
        | ObjectStatKind::MaxNumberInTextBox
        | ObjectStatKind::RefersToAnyCounter
        | ObjectStatKind::ChecklistAllMarked
        | ObjectStatKind::TriggeredAbilityCount
        | ObjectStatKind::HasHat
        | ObjectStatKind::HeldAboveBattlefield
        | ObjectStatKind::HandsTouchingCount
        | ObjectStatKind::DiceInStack
        | ObjectStatKind::ArtCracksCovered
        | ObjectStatKind::SignaturesCount
        | ObjectStatKind::UntouchedItemsInArtCount
        | ObjectStatKind::StoredDieResultsCount
        | ObjectStatKind::StoredDieResultAt(_)
        | ObjectStatKind::BingoRowsCompleted
        | ObjectStatKind::HasRarityMask(_)) => {
            let meta = printing_metadata_for(o.object, ctx.cards, ctx.programs);
            eval_printing_or_tabletop_stat(other, o.object, meta, ctx.state)
        }
        ObjectStatKind::SharedCardTypesWithSourceExiled => {
            let mut exiled_types = BTreeSet::new();
            for list in [
                ctx.state.linked_exiles.get(&ctx.source),
                ctx.state.imprinted_cards.get(&ctx.source),
            ]
            .into_iter()
            .flatten()
            {
                for exiled_id in list {
                    if let Some(exiled) = ctx.objects.get(exiled_id)
                        && exiled.zone == ObjectZone::Exile
                    {
                        for ty in &exiled.current_types {
                            exiled_types.insert(*ty);
                        }
                    }
                }
            }
            let shared = o
                .current_types
                .iter()
                .filter(|ty| exiled_types.contains(ty))
                .count();
            Some(RulesInteger::from_usize(shared))
        }
        ObjectStatKind::SharedColorsWithSourceChosen => {
            let chosen_mask = ctx.state.entry_chosen_color_mask(ctx.source);
            let shared = o
                .current_colors
                .iter()
                .filter(|c| chosen_mask.contains(**c))
                .count();
            Some(RulesInteger::from_usize(shared))
        }
        ObjectStatKind::ExcessDamageDealtThisResolution | ObjectStatKind::MarkedDamage => {
            Some(0.into())
        }
    }
}

/// Evaluate a world-evaluable [`ValueExpr`] against a borrowed world cut.
pub(crate) fn eval_world_value_expr(ctx: &WorldEvalCtx<'_>, expr: &ValueExpr) -> RulesInteger {
    let opponents = || {
        ctx.participants.iter().copied().filter(|&p| {
            ctx.state
                .is_opponent_of(ctx.participants, ctx.controller, p)
        })
    };
    match expr {
        ValueExpr::Literal(v) => v.clone(),
        ValueExpr::StateTrackInt(spec) => match &spec.scope {
            crate::toolbox::StateTrackScope::Object(q)
                if matches!(q.as_ref(), crate::toolbox::ObjectQuery::Source) =>
            {
                ctx.state.object_state_track_int(ctx.source, &spec.name)
            }
            _ => 0.into(),
        },
        ValueExpr::ChoiceHistoryCount {
            category: Some(crate::toolbox::ChoiceCategory::Modal),
            chooser,
            this_turn_only: true,
        } => {
            let total: u64 = match chooser {
                Some(sel) => eval_world_player_selector(ctx, sel)
                    .into_iter()
                    .map(|seat| {
                        u64::from(
                            ctx.state
                                .modal_choices_this_turn
                                .get(&seat)
                                .copied()
                                .unwrap_or(0),
                        )
                    })
                    .sum(),
                None => ctx
                    .state
                    .modal_choices_this_turn
                    .values()
                    .map(|&n| u64::from(n))
                    .sum(),
            };
            RulesInteger::from(total.min(i64::MAX as u64) as i64)
        }
        ValueExpr::BoundInt(_)
        | ValueExpr::BoundCount { .. }
        | ValueExpr::BoundStat { .. }
        | ValueExpr::ChoiceHistoryCount { .. }
        | ValueExpr::LastCountersPlaced { .. } => 0.into(),
        ValueExpr::QueryCount(query) => {
            RulesInteger::from_usize(eval_world_object_query(ctx, query).len())
        }
        ValueExpr::QueryAggregate { query, op } => {
            let ids = eval_world_object_query(ctx, query);
            eval_world_query_aggregate_op(ctx, &ids, *op)
        }
        ValueExpr::TurnEvent(query) => eval_world_turn_event_query(ctx, query),
        ValueExpr::Scale { expr, factor } => eval_world_value_expr(ctx, expr).times(factor),
        ValueExpr::UnaryMath { expr, op } => {
            let value = eval_world_value_expr(ctx, expr);
            op.evaluate(value).unwrap_or_else(|| 0.into())
        }
        ValueExpr::Add(a, b) => eval_world_value_expr(ctx, a).plus(&eval_world_value_expr(ctx, b)),
        ValueExpr::Mul(a, b) => eval_world_value_expr(ctx, a).times(&eval_world_value_expr(ctx, b)),
        ValueExpr::Sub(a, b) => eval_world_value_expr(ctx, a).minus(&eval_world_value_expr(ctx, b)),
        ValueExpr::Conditional {
            left,
            comparison,
            right,
            then_value,
            else_value,
        } => {
            let lhs = eval_world_value_expr(ctx, left);
            let rhs = eval_world_value_expr(ctx, right);
            if comparison.evaluate(&lhs, &rhs) {
                eval_world_value_expr(ctx, then_value)
            } else {
                eval_world_value_expr(ctx, else_value)
            }
        }
        ValueExpr::DomainCount(player) => {
            let Some(seat) = resolve_world_player(ctx, *player) else {
                return 0.into();
            };
            let mut basic_types = BTreeSet::new();
            for p in ctx.objects.values() {
                if p.zone == ObjectZone::Battlefield
                    && p.controller == Some(seat)
                    && p.has_type(CardType::Land)
                {
                    for sub in &p.current_land_subtypes {
                        if let Some(basic) = sub.basic() {
                            basic_types.insert(basic);
                        }
                    }
                }
            }
            RulesInteger::from_usize(basic_types.len())
        }
        ValueExpr::OpponentsCount => RulesInteger::from_usize(opponents().count()),
        ValueExpr::Devotion(colors) => {
            let mut total: usize = 0;
            let matches_mana = |mt: crate::mana::ManaType| match mt {
                crate::mana::ManaType::White => colors.contains(Color::White),
                crate::mana::ManaType::Blue => colors.contains(Color::Blue),
                crate::mana::ManaType::Black => colors.contains(Color::Black),
                crate::mana::ManaType::Red => colors.contains(Color::Red),
                crate::mana::ManaType::Green => colors.contains(Color::Green),
                // `ColorMask::EMPTY` represents colorless devotion (`{C}` symbols).
                crate::mana::ManaType::Colourless => colors.is_empty(),
            };
            for p in ctx.objects.values() {
                if p.zone != ObjectZone::Battlefield || p.controller != Some(ctx.controller) {
                    continue;
                }
                let Some(physical) = ctx.cards.get(p.object) else {
                    continue;
                };
                let Some((program, _)) =
                    ctx.state
                        .copiable_definition_in_world(physical, ctx.cards, ctx.programs)
                else {
                    continue;
                };
                let Some(cost) = program
                    .permanent()
                    .and_then(|perm| perm.casting_cost.as_ref())
                else {
                    continue;
                };
                for (mt, cnt) in &cost.required {
                    if matches_mana(*mt) {
                        total = total.saturating_add(cnt.to_usize().unwrap_or(0));
                    }
                }
                for hybrid in &program.hybrid_symbols {
                    let first_match = matches_mana(hybrid.first);
                    let second_match = matches!(
                        hybrid.alternative,
                        crate::mana::HybridAlternative::Mana(mt)
                        | crate::mana::HybridAlternative::ManaOrTwoLife(mt)
                            if matches_mana(mt)
                    );
                    if first_match || second_match {
                        total = total.saturating_add(1);
                    }
                }
            }
            if !colors.is_empty() {
                total = total.saturating_add(super::evaluation::devotion_bonus_for(
                    ctx.controller,
                    ctx.objects,
                ));
            }
            RulesInteger::from_usize(total)
        }
        ValueExpr::DevotionToChosenColor => {
            let mask = ctx.state.entry_chosen_color_mask(ctx.source);
            if mask.is_empty() {
                return RulesInteger::from(0);
            }
            eval_world_value_expr(ctx, &ValueExpr::Devotion(mask))
        }
        ValueExpr::CommanderStat { player, stat } => {
            let Some(owner) = resolve_world_player(ctx, *player) else {
                return RulesInteger::from(0);
            };
            let mut best: Option<RulesInteger> = None;
            for o in ctx.objects.values() {
                if matches!(o.zone, ObjectZone::OutsideTheGame(_)) {
                    continue;
                }
                let Some(physical) = ctx.cards.get(o.object) else {
                    continue;
                };
                if physical.owner() != owner {
                    continue;
                }
                let Some(card_id) = physical.card_id() else {
                    continue;
                };
                if !ctx.state.commander_cards.contains(&card_id) {
                    continue;
                }
                if let Some(val) = eval_world_object_stat(ctx, o, *stat) {
                    best = Some(match best {
                        Some(cur) if cur >= val => cur,
                        _ => val,
                    });
                }
            }
            best.unwrap_or_else(|| RulesInteger::from(0))
        }
        ValueExpr::Count {
            zone,
            filter,
            controller_scope,
        } => {
            let mut bound_filter = **filter;
            let count = match *zone {
                ValueZone::Battlefield => {
                    if let Some(role) = controller_scope {
                        let Some(seat) = resolve_world_player(ctx, *role) else {
                            return 0.into();
                        };
                        bound_filter = bound_filter.of_player(seat);
                    }
                    ctx.objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && matches_world_object_filter(ctx, bound_filter, o)
                        })
                        .count()
                }
                ValueZone::Graveyard(role) => {
                    let Some(seat) = resolve_world_player(ctx, role) else {
                        return 0.into();
                    };
                    count_zone_for_seat(ctx, ValueZone::Graveyard(role), bound_filter, seat)
                }
                ValueZone::Hand(role) => {
                    let Some(seat) = resolve_world_player(ctx, role) else {
                        return 0.into();
                    };
                    count_zone_for_seat(ctx, ValueZone::Hand(role), bound_filter, seat)
                }
                ValueZone::Library(role) => {
                    let Some(seat) = resolve_world_player(ctx, role) else {
                        return 0.into();
                    };
                    count_zone_for_seat(ctx, ValueZone::Library(role), bound_filter, seat)
                }
                ValueZone::AllGraveyards => ctx
                    .objects
                    .values()
                    .filter(|o| {
                        matches!(o.zone, ObjectZone::Graveyard(_))
                            && matches_world_object_filter(ctx, bound_filter, o)
                    })
                    .count(),
                ValueZone::AllHands => ctx
                    .objects
                    .values()
                    .filter(|o| {
                        matches!(o.zone, ObjectZone::Hand(_))
                            && matches_world_object_filter(ctx, bound_filter, o)
                    })
                    .count(),
                ValueZone::OpponentsHands => ctx
                    .objects
                    .values()
                    .filter(|o| {
                        matches!(o.zone, ObjectZone::Hand(s) if ctx.state.is_opponent_of(ctx.participants, ctx.controller, s))
                            && matches_world_object_filter(ctx, bound_filter, o)
                    })
                    .count(),
                ValueZone::OpponentsGraveyards => ctx
                    .objects
                    .values()
                    .filter(|o| {
                        matches!(o.zone, ObjectZone::Graveyard(s) if ctx.state.is_opponent_of(ctx.participants, ctx.controller, s))
                            && matches_world_object_filter(ctx, bound_filter, o)
                    })
                    .count(),
                ValueZone::Exile(owner_role) => {
                    let req_owner = match owner_role {
                        None => None,
                        Some(role) => match resolve_world_player(ctx, role) {
                            Some(seat) => Some(seat),
                            None => return 0.into(),
                        },
                    };
                    ctx.objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Exile
                                && req_owner.is_none_or(|seat| o.owner == seat)
                                && matches_world_object_filter(ctx, bound_filter, o)
                        })
                        .count()
                }
                ValueZone::Stack => ctx
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Stack
                            && matches_world_object_filter(ctx, bound_filter, o)
                    })
                    .count(),
                ValueZone::Command(owner_role) => {
                    let req_owner = match owner_role {
                        None => None,
                        Some(role) => match resolve_world_player(ctx, role) {
                            Some(seat) => Some(seat),
                            None => return 0.into(),
                        },
                    };
                    ctx.objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Command
                                && req_owner.is_none_or(|seat| o.owner == seat)
                                && matches_world_object_filter(ctx, bound_filter, o)
                        })
                        .count()
                }
                ValueZone::LinkedExile => ctx
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Exile
                            && (ctx
                                .state
                                .imprinted_cards
                                .get(&ctx.source)
                                .is_some_and(|list| list.contains(&o.object))
                                || ctx
                                    .state
                                    .ability_donors_in_exile
                                    .get(&ctx.source)
                                    .is_some_and(|list| list.contains(&o.object))
                                || ctx
                                    .state
                                    .linked_exiles
                                    .get(&ctx.source)
                                    .is_some_and(|list| list.contains(&o.object)))
                            && matches_world_object_filter(ctx, bound_filter, o)
                    })
                    .count(),
                ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => 0,
            };
            RulesInteger::from_usize(count)
        }
        ValueExpr::OpponentMaxCount { zone, filter } => {
            let max_count = opponents()
                .map(|opp| count_zone_for_seat(ctx, *zone, **filter, opp))
                .max()
                .unwrap_or(0);
            RulesInteger::from_usize(max_count)
        }
        ValueExpr::AnyPlayerMaxCount { zone, filter } => {
            let max_count = ctx
                .participants
                .iter()
                .copied()
                .map(|seat| count_zone_for_seat(ctx, *zone, **filter, seat))
                .max()
                .unwrap_or(0);
            RulesInteger::from_usize(max_count)
        }
        ValueExpr::OpponentMinCount { zone, filter } => {
            let min_count = opponents()
                .map(|opp| count_zone_for_seat(ctx, *zone, **filter, opp))
                .min()
                .unwrap_or(0);
            RulesInteger::from_usize(min_count)
        }
        ValueExpr::PartyCount(roles) => {
            let creatures = ctx.objects.values().filter_map(|o| {
                (o.zone == ObjectZone::Battlefield
                    && o.controller == Some(ctx.controller)
                    && o.is_creature())
                .then_some(&o.current_creature_subtypes)
            });
            RulesInteger::from_usize(compute_party_size(creatures, **roles))
        }
        ValueExpr::LastActionMatchingCount(_) => 0.into(),
        ValueExpr::DistinctColors { filter } => {
            let mut colors = BTreeSet::new();
            for o in ctx.objects.values() {
                if o.zone == ObjectZone::Battlefield
                    && matches_world_object_filter(ctx, **filter, o)
                {
                    colors.extend(o.current_colors.iter().copied());
                }
            }
            RulesInteger::from_usize(colors.len())
        }
        ValueExpr::DistinctManaValuesInGraveyard(role) => {
            let Some(seat) = resolve_world_player(ctx, *role) else {
                return 0.into();
            };
            let mut mvs = BTreeSet::new();
            for o in ctx.objects.values() {
                if o.zone == ObjectZone::Graveyard(seat)
                    && let Some(mv) = object_mana_value(ctx, o)
                {
                    mvs.insert(mv);
                }
            }
            RulesInteger::from_usize(mvs.len())
        }
        ValueExpr::SourceState(kind) => match kind {
            SourceStateExpr::EnteredThisTurn => {
                i64::from(ctx.state.entered_objects_this_turn.contains(&ctx.source)).into()
            }
            SourceStateExpr::AttackedThisTurn => {
                i64::from(ctx.state.attacked_objects_this_turn.contains(&ctx.source)).into()
            }
            SourceStateExpr::AttackedOrBlockedThisTurn => i64::from(
                ctx.state.attacked_objects_this_turn.contains(&ctx.source)
                    || ctx.state.blocked_objects_this_turn.contains(&ctx.source),
            )
            .into(),
            SourceStateExpr::AttackedOrBlockedThisCombat => {
                i64::from(ctx.combat.is_some_and(|c| {
                    c.attacker(ctx.source).is_some() || c.blocker(ctx.source).is_some()
                }))
                .into()
            }
            SourceStateExpr::AttackingAlone => {
                i64::from(ctx.combat.is_some_and(|c| {
                    c.attacker(ctx.source).is_some() && c.attackers().count() == 1
                }))
                .into()
            }
            SourceStateExpr::Saddled => i64::from(ctx.state.saddled.contains(&ctx.source)).into(),
            SourceStateExpr::Renowned => i64::from(ctx.state.renowned.contains(&ctx.source)).into(),
            SourceStateExpr::Paired => {
                i64::from(ctx.state.paired_creatures.contains_key(&ctx.source)).into()
            }
            SourceStateExpr::DamageDealtThisTurn => ctx
                .state
                .object_damage_taken_this_turn
                .get(&ctx.source)
                .cloned()
                .unwrap_or_else(|| 0.into()),
            SourceStateExpr::AbilityActivatedThisTurn => i64::from(
                ctx.state
                    .activated_sources_this_turn
                    .get(&ctx.source)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            SourceStateExpr::AbilityResolvedCountThisTurn => i64::from(
                ctx.state
                    .ability_resolutions_by_source_this_turn
                    .get(&ctx.source)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            SourceStateExpr::ManaSpentToCast => ctx
                .state
                .cast_summaries
                .get(&ctx.source)
                .map_or_else(|| 0.into(), |s| s.total_mana.clone()),
            SourceStateExpr::ColorsSpentToCast => {
                ctx.state.cast_summaries.get(&ctx.source).map_or_else(
                    || 0.into(),
                    |s| RulesInteger::from_usize(s.colors_spent.len()),
                )
            }
            SourceStateExpr::ManaTypeSpentToCast(mt) => ctx
                .state
                .cast_summaries
                .get(&ctx.source)
                .and_then(|s| s.mana_by_type.get(mt))
                .cloned()
                .unwrap_or_else(|| 0.into()),
            SourceStateExpr::ManaSpentFromTrait(trait_kind) => {
                ctx.state.cast_summaries.get(&ctx.source).map_or_else(
                    || 0.into(),
                    |s| s.mana_spent_from_for_source(*trait_kind, Some(ctx.source)),
                )
            }
            SourceStateExpr::CastFromOutsideHand => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.cast_from_outside_hand),
            )
            .into(),
            SourceStateExpr::CastFromExile => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.cast_from_exile),
            )
            .into(),
            SourceStateExpr::CastFromGraveyard => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.cast_from_graveyard),
            )
            .into(),
            SourceStateExpr::CastDuringMainPhase => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.cast_during_own_main),
            )
            .into(),
            SourceStateExpr::Bargained => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.bargained),
            )
            .into(),
            SourceStateExpr::PaidEmergeCost => {
                i64::from(ctx.state.emerge_sacrificed_pt.contains_key(&ctx.source)).into()
            }
            SourceStateExpr::EscapeExiledCreatureHadKeyword(kw) => i64::from(
                ctx.state
                    .escape_exiled_creature_keywords
                    .get(&ctx.source)
                    .is_some_and(|kws| kws.contains(kw)),
            )
            .into(),
            SourceStateExpr::GiftPromised => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.gift_promised),
            )
            .into(),
            SourceStateExpr::Cleaved => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.cleaved),
            )
            .into(),
            SourceStateExpr::EvidenceCollected => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.evidence_collected),
            )
            .into(),
            SourceStateExpr::Monstrous => {
                i64::from(ctx.state.monstrous.contains(&ctx.source)).into()
            }
            SourceStateExpr::TributePaid => {
                i64::from(ctx.state.tribute_paid.contains(&ctx.source)).into()
            }
            SourceStateExpr::Suspected => i64::from(
                ctx.state
                    .suspect_counters
                    .get(&ctx.source)
                    .is_some_and(RulesInteger::is_positive),
            )
            .into(),
            SourceStateExpr::Solved => {
                i64::from(ctx.state.solved_cases.contains(&ctx.source)).into()
            }
            SourceStateExpr::Prepared => i64::from(ctx.state.prepared.contains(&ctx.source)).into(),
            SourceStateExpr::Harnessed => {
                i64::from(ctx.state.harnessed.contains(&ctx.source)).into()
            }
            SourceStateExpr::Motivated => {
                i64::from(ctx.state.motivated.contains(&ctx.source)).into()
            }
            SourceStateExpr::EntryOptionChosen(expected) => {
                i64::from(ctx.state.entry_option_choices.get(&ctx.source) == Some(expected)).into()
            }
            SourceStateExpr::Goaded => 0.into(),
            SourceStateExpr::ExertedThisTurn => {
                i64::from(ctx.state.exerted_objects_this_turn.contains(&ctx.source)).into()
            }
            SourceStateExpr::InZone(expected) => {
                use crate::program::SourceZoneKind;
                let in_z = ctx.objects.get(&ctx.source).is_some_and(|o| {
                    matches!(
                        (o.zone, expected),
                        (ObjectZone::Battlefield, SourceZoneKind::Battlefield)
                            | (ObjectZone::Graveyard(_), SourceZoneKind::Graveyard)
                            | (ObjectZone::Hand(_), SourceZoneKind::Hand)
                            | (ObjectZone::Exile, SourceZoneKind::Exile)
                            | (ObjectZone::Command, SourceZoneKind::Command)
                            | (ObjectZone::Stack, SourceZoneKind::Stack)
                            | (ObjectZone::Library(_), SourceZoneKind::Library)
                    )
                });
                i64::from(in_z).into()
            }
            SourceStateExpr::InOwnersOpponentHand => {
                let in_opp_hand = ctx.objects.get(&ctx.source).is_some_and(
                    |o| matches!(o.zone, ObjectZone::Hand(holder) if holder != o.owner),
                );
                i64::from(in_opp_hand).into()
            }
            SourceStateExpr::IsRingBearer => i64::from(
                ctx.state.ring_bearer.get(&ctx.controller) == Some(&ctx.source)
                    && ctx.objects.get(&ctx.source).is_some_and(|o| {
                        o.zone == ObjectZone::Battlefield && o.controller == Some(ctx.controller)
                    }),
            )
            .into(),
            SourceStateExpr::EnteredFromGraveyard => {
                i64::from(ctx.state.entered_from_graveyard.contains(&ctx.source)).into()
            }
            SourceStateExpr::PaidAlternative => i64::from(
                ctx.state.paid_alternative_objects.contains(&ctx.source)
                    || ctx
                        .state
                        .cast_summaries
                        .get(&ctx.source)
                        .is_some_and(|s| s.paid_alternative),
            )
            .into(),
            SourceStateExpr::ImpendingPaid => {
                i64::from(ctx.state.impending_paid.contains(&ctx.source)).into()
            }
            SourceStateExpr::WasCast {
                by_controller,
                from_hand,
            } => {
                let on_stack = ctx
                    .objects
                    .get(&ctx.source)
                    .is_some_and(|o| o.zone == ObjectZone::Stack);
                let was_cast = on_stack
                    || ctx.state.cast_summaries.contains_key(&ctx.source)
                    || ctx.state.cast_by_controller_objects.contains(&ctx.source)
                    || ctx.state.cast_from_hand_objects.contains(&ctx.source);
                let ctrl_ok = !*by_controller
                    || ctx.state.cast_by_controller_objects.contains(&ctx.source)
                    || (on_stack
                        && ctx
                            .objects
                            .get(&ctx.source)
                            .is_some_and(|o| o.controller == Some(ctx.controller)));
                let hand_ok = !*from_hand
                    || ctx.state.cast_from_hand_objects.contains(&ctx.source)
                    || ctx
                        .state
                        .cast_summaries
                        .get(&ctx.source)
                        .is_some_and(|s| !s.cast_from_outside_hand);
                i64::from(was_cast && ctrl_ok && hand_ok).into()
            }
            SourceStateExpr::EnteredFromZone(zone) => {
                let matched = match ctx.state.entered_from_zone.get(&ctx.source) {
                    Some(recorded) => source_zone_matches(*recorded, *zone),
                    None => {
                        ctx.state.entered_from_graveyard.contains(&ctx.source)
                            && source_zone_matches(
                                crate::program::SourceZoneFilter::Graveyard,
                                *zone,
                            )
                    }
                };
                i64::from(matched).into()
            }
            SourceStateExpr::PlayedFromZone(zone) => {
                let matched = match ctx.state.played_from_zone.get(&ctx.source) {
                    Some(recorded) => source_zone_matches(*recorded, *zone),
                    None => {
                        if let Some(summary) = ctx.state.cast_summaries.get(&ctx.source) {
                            if summary.cast_from_graveyard {
                                source_zone_matches(
                                    crate::program::SourceZoneFilter::Graveyard,
                                    *zone,
                                )
                            } else if summary.cast_from_exile {
                                source_zone_matches(crate::program::SourceZoneFilter::Exile, *zone)
                            } else if !summary.cast_from_outside_hand {
                                source_zone_matches(crate::program::SourceZoneFilter::Hand, *zone)
                            } else {
                                false
                            }
                        } else {
                            ctx.state.cast_from_hand_objects.contains(&ctx.source)
                                && source_zone_matches(
                                    crate::program::SourceZoneFilter::Hand,
                                    *zone,
                                )
                        }
                    }
                };
                i64::from(matched).into()
            }
            SourceStateExpr::DonorControlledByController => {
                i64::from(ctx.related_player == Some(ctx.controller)).into()
            }
            SourceStateExpr::KickedIndex(idx) => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.kicker_indices_paid.contains(idx)),
            )
            .into(),
        },
        ValueExpr::CountOtherSharingSourceSubtype => {
            let subtypes = ctx
                .objects
                .get(&ctx.source)
                .map(|o| &o.current_creature_subtypes);
            let count = ctx
                .objects
                .values()
                .filter(|o| {
                    o.object != ctx.source
                        && o.zone == ObjectZone::Battlefield
                        && o.controller == Some(ctx.controller)
                        && o.is_creature()
                        && subtypes
                            .is_some_and(|types| !o.current_creature_subtypes.is_disjoint(types))
                })
                .count();
            RulesInteger::from_usize(count)
        }
        ValueExpr::CountAttackingController => {
            RulesInteger::from_usize(ctx.combat.map_or(0, |c| {
                c.attackers()
                    .filter(|a| {
                        a.defender() == ctx.controller && a.defending_planeswalker().is_none()
                    })
                    .count()
            }))
        }
        ValueExpr::Aggregate { filter, stat, op } => {
            let values = ctx.objects.values().filter_map(|o| {
                if o.zone != ObjectZone::Battlefield
                    || !matches_world_object_filter(ctx, **filter, o)
                {
                    return None;
                }
                eval_world_object_stat(ctx, o, *stat)
            });
            op.evaluate(values)
        }
        ValueExpr::StickerStatTotal { filter, toughness } => {
            let mut total: i64 = 0;
            for o in ctx.objects.values() {
                if o.zone != ObjectZone::Battlefield
                    || !matches_world_object_filter(ctx, **filter, o)
                {
                    continue;
                }
                if let Some(rows) = ctx.state.pt_stickers.get(&o.object) {
                    for (_, pt) in rows {
                        let v = if *toughness { pt.toughness } else { pt.power };
                        total = total.saturating_add(i64::from(v));
                    }
                }
            }
            RulesInteger::from(total)
        }
        ValueExpr::ZoneAggregate {
            zone,
            filter,
            stat,
            op,
        } => {
            if matches!(
                zone,
                ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects
            ) {
                return 0.into();
            }
            let target_zones: Vec<ObjectZone> = match zone {
                ValueZone::Battlefield => vec![ObjectZone::Battlefield],
                ValueZone::Graveyard(rp) => resolve_world_player(ctx, *rp)
                    .map(|s| vec![ObjectZone::Graveyard(s)])
                    .unwrap_or_default(),
                ValueZone::Hand(rp) => resolve_world_player(ctx, *rp)
                    .map(|s| vec![ObjectZone::Hand(s)])
                    .unwrap_or_default(),
                ValueZone::Library(rp) => resolve_world_player(ctx, *rp)
                    .map(|s| vec![ObjectZone::Library(s)])
                    .unwrap_or_default(),
                ValueZone::AllGraveyards => ctx
                    .participants
                    .iter()
                    .copied()
                    .map(ObjectZone::Graveyard)
                    .collect(),
                ValueZone::AllHands => ctx
                    .participants
                    .iter()
                    .copied()
                    .map(ObjectZone::Hand)
                    .collect(),
                ValueZone::OpponentsHands => opponents().map(ObjectZone::Hand).collect(),
                ValueZone::OpponentsGraveyards => opponents().map(ObjectZone::Graveyard).collect(),
                ValueZone::Exile(_) | ValueZone::LinkedExile => vec![ObjectZone::Exile],
                ValueZone::Stack => vec![ObjectZone::Stack],
                ValueZone::Command(_) => vec![ObjectZone::Command],
                ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                    Vec::new()
                }
            };
            let owner_filter = match zone {
                ValueZone::Exile(Some(rp)) | ValueZone::Command(Some(rp)) => {
                    resolve_world_player(ctx, *rp)
                }
                _ => None,
            };
            let linked_only = matches!(zone, ValueZone::LinkedExile);
            let values = ctx.objects.values().filter_map(|o| {
                if !target_zones.contains(&o.zone) {
                    return None;
                }
                if let Some(req_owner) = owner_filter
                    && o.owner != req_owner
                {
                    return None;
                }
                if linked_only
                    && !(ctx
                        .state
                        .linked_exiles
                        .get(&ctx.source)
                        .is_some_and(|ids| ids.contains(&o.object))
                        || ctx
                            .state
                            .imprinted_cards
                            .get(&ctx.source)
                            .is_some_and(|ids| ids.contains(&o.object))
                        || ctx
                            .state
                            .ability_donors_in_exile
                            .get(&ctx.source)
                            .is_some_and(|ids| ids.contains(&o.object)))
                {
                    return None;
                }
                if !matches_world_object_filter(ctx, **filter, o) {
                    return None;
                }
                eval_world_object_stat(ctx, o, *stat)
            });
            op.evaluate(values)
        }
        ValueExpr::ObjectStat { subject, stat } => match subject {
            ValueObjectRef::AbilitySource | ValueObjectRef::TriggerSource => ctx
                .objects
                .get(&ctx.source)
                .and_then(|o| eval_world_object_stat(ctx, o, *stat))
                .unwrap_or_else(|| 0.into()),
            ValueObjectRef::AttachedHost => ctx
                .objects
                .get(&ctx.source)
                .and_then(|s| match s.attached_to {
                    Some(TargetRef::Object(host)) => ctx.objects.get(&host),
                    _ => None,
                })
                .and_then(|o| eval_world_object_stat(ctx, o, *stat))
                .unwrap_or_else(|| 0.into()),
            ValueObjectRef::TriggerSubject
            | ValueObjectRef::TargetObject
            | ValueObjectRef::DyingCreature
            | ValueObjectRef::EnteringPermanent
            | ValueObjectRef::TriggeringSpell => ctx
                .trigger_subject
                .and_then(|id| ctx.objects.get(&id))
                .and_then(|o| eval_world_object_stat(ctx, o, *stat))
                .unwrap_or_else(|| 0.into()),
            _ => 0.into(),
        },
        ValueExpr::CounterCount { subject, kind } => match subject {
            CounterSubjectRef::AbilitySource
            | CounterSubjectRef::GrantingSource
            | CounterSubjectRef::TriggerSource => match kind {
                Some(k) => ctx.state.permanent_counter_count(ctx.source, *k),
                None => ctx.state.total_permanent_counters(ctx.source),
            },
            CounterSubjectRef::TriggerSubject => ctx
                .trigger_subject
                .map(|id| {
                    let live = match kind {
                        Some(k) => ctx.state.permanent_counter_count(id, *k),
                        None => ctx.state.total_permanent_counters(id),
                    };
                    if live.is_positive() {
                        live
                    } else if let Some(departed) = ctx.state.last_departed_counters.get(&id) {
                        match kind {
                            Some(k) => departed.get(k).cloned().unwrap_or_else(|| 0.into()),
                            None => departed
                                .values()
                                .fold(RulesInteger::from(0), |acc, v| acc.plus(v)),
                        }
                    } else {
                        live
                    }
                })
                .unwrap_or_else(|| 0.into()),
            CounterSubjectRef::AttachedHost => ctx
                .objects
                .get(&ctx.source)
                .and_then(|s| match s.attached_to {
                    Some(TargetRef::Object(host)) => Some(match kind {
                        Some(k) => ctx.state.permanent_counter_count(host, *k),
                        None => ctx.state.total_permanent_counters(host),
                    }),
                    _ => None,
                })
                .unwrap_or_else(|| 0.into()),
            CounterSubjectRef::ControllerExperience => ctx
                .state
                .experience
                .get(&ctx.controller)
                .cloned()
                .unwrap_or_else(|| 0.into()),
            CounterSubjectRef::ControllerEnergy => ctx
                .state
                .player_counters
                .get(&CounterKind::Energy)
                .and_then(|m| m.get(&ctx.controller))
                .cloned()
                .unwrap_or_else(|| 0.into()),
            CounterSubjectRef::ControllerPoison => ctx
                .state
                .player_counters
                .get(&CounterKind::Poison)
                .and_then(|m| m.get(&ctx.controller))
                .cloned()
                .unwrap_or_else(|| 0.into()),
            CounterSubjectRef::PlayerCounter(role, counter_kind) => {
                resolve_world_player(ctx, *role).map_or_else(
                    || 0.into(),
                    |seat| match counter_kind {
                        CounterKind::Experience => ctx
                            .state
                            .experience
                            .get(&seat)
                            .cloned()
                            .unwrap_or_else(|| 0.into()),
                        _ => ctx
                            .state
                            .player_counters
                            .get(counter_kind)
                            .and_then(|m| m.get(&seat))
                            .cloned()
                            .unwrap_or_else(|| 0.into()),
                    },
                )
            }
            _ => 0.into(),
        },
        ValueExpr::AttachedCount(kind) => match kind {
            AttachedCountKind::EquipmentOnSource => RulesInteger::from_usize(
                ctx.objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.attached_to == Some(TargetRef::Object(ctx.source))
                            && o.attachment_kind
                                == Some(crate::attachment::AttachmentKind::Equipment)
                            && o.has_type(CardType::Artifact)
                    })
                    .count(),
            ),
            AttachedCountKind::AurasAndEquipmentOnSource => RulesInteger::from_usize(
                ctx.objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.attached_to == Some(TargetRef::Object(ctx.source))
                            && match o.attachment_kind {
                                Some(crate::attachment::AttachmentKind::Equipment) => {
                                    o.has_type(CardType::Artifact)
                                }
                                Some(crate::attachment::AttachmentKind::Aura(_)) => {
                                    o.has_type(CardType::Enchantment)
                                }
                                _ => false,
                            }
                    })
                    .count(),
            ),
            AttachedCountKind::CursesOnRelatedPlayer => 0.into(),
            AttachedCountKind::MatchingOnHost {
                host,
                filter,
                exclude_source,
            } => {
                let host_id = match host {
                    ValueObjectRef::AbilitySource => Some(ctx.source),
                    ValueObjectRef::AttachedHost => ctx
                        .objects
                        .get(&ctx.source)
                        .and_then(|o| o.attached_to)
                        .and_then(|t| match t {
                            TargetRef::Object(id) => Some(id),
                            _ => None,
                        }),
                    _ => None,
                };
                match host_id {
                    Some(hid) => RulesInteger::from_usize(
                        ctx.objects
                            .iter()
                            .filter(|&(&oid, o)| {
                                o.zone == ObjectZone::Battlefield
                                    && o.attached_to == Some(TargetRef::Object(hid))
                                    && (!*exclude_source || oid != ctx.source)
                                    && matches_world_object_filter(ctx, **filter, o)
                            })
                            .count(),
                    ),
                    None => 0.into(),
                }
            }
        },
        ValueExpr::ObjectMatches { subject, filter } => match subject {
            MatchObjectRef::AbilitySource => i64::from(
                ctx.objects
                    .get(&ctx.source)
                    .is_some_and(|o| matches_world_object_filter(ctx, **filter, o)),
            )
            .into(),
            MatchObjectRef::AttachedHost => i64::from(
                ctx.objects
                    .get(&ctx.source)
                    .and_then(|s| match s.attached_to {
                        Some(TargetRef::Object(host)) => ctx.objects.get(&host),
                        _ => None,
                    })
                    .is_some_and(|o| matches_world_object_filter(ctx, **filter, o)),
            )
            .into(),
            MatchObjectRef::TriggerSubject | MatchObjectRef::DyingCreature => i64::from(
                ctx.trigger_subject
                    .and_then(|id| ctx.objects.get(&id))
                    .is_some_and(|o| matches_world_object_filter(ctx, **filter, o)),
            )
            .into(),
            MatchObjectRef::LibraryTop(role) => i64::from(
                resolve_world_player(ctx, *role)
                    .and_then(|seat| ctx.cards.library(seat).first().copied())
                    .and_then(|id| ctx.objects.get(&id))
                    .is_some_and(|o| matches_world_object_filter(ctx, **filter, o)),
            )
            .into(),
            MatchObjectRef::GraveyardTop(role) => i64::from(
                resolve_world_player(ctx, *role)
                    .and_then(|seat| ctx.cards.graveyard(seat).first().copied())
                    .and_then(|id| ctx.objects.get(&id))
                    .is_some_and(|o| matches_world_object_filter(ctx, **filter, o)),
            )
            .into(),
            _ => 0.into(),
        },
        ValueExpr::EventValue(kind) => match kind {
            EventValueKind::CreaturesDiedThisTurn => {
                i64::from(ctx.state.creatures_died_this_turn_count).into()
            }
            EventValueKind::SourceAttackedThisTurn => {
                i64::from(ctx.state.attacked_objects_this_turn.contains(&ctx.source)).into()
            }
            EventValueKind::ManaSpentToCast => ctx
                .state
                .cast_summaries
                .get(&ctx.source)
                .map_or_else(|| 0.into(), |s| s.total_mana.clone()),
            EventValueKind::ColorsSpentToCast => {
                ctx.state.cast_summaries.get(&ctx.source).map_or_else(
                    || 0.into(),
                    |s| RulesInteger::from_usize(s.colors_spent.len()),
                )
            }
            EventValueKind::ManaTypeSpentToCast(mt) => ctx
                .state
                .cast_summaries
                .get(&ctx.source)
                .and_then(|s| s.mana_by_type.get(mt))
                .cloned()
                .unwrap_or_else(|| 0.into()),
            EventValueKind::ManaSpentFromTrait {
                source,
                triggering_spell: false,
            } => ctx.state.cast_summaries.get(&ctx.source).map_or_else(
                || 0.into(),
                |s| s.mana_spent_from_for_source(*source, Some(ctx.source)),
            ),
            EventValueKind::CastFromOutsideHand => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.cast_from_outside_hand),
            )
            .into(),
            EventValueKind::CastFromExile => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.cast_from_exile),
            )
            .into(),
            EventValueKind::DistinctCardTypesCastThisTurn => RulesInteger::from_usize(
                ctx.state
                    .cast_spell_types_this_turn
                    .get(&ctx.controller)
                    .map_or(0, BTreeMap::len),
            ),
            EventValueKind::DistinctCardTypesSacrificedThisTurn => {
                let mut types = BTreeSet::new();
                if let Some(records) = ctx.state.sacrificed_this_turn.get(&ctx.controller) {
                    for rec in records {
                        for ct in [
                            CardType::Artifact,
                            CardType::Battle,
                            CardType::Creature,
                            CardType::Enchantment,
                            CardType::Instant,
                            CardType::Kindred,
                            CardType::Land,
                            CardType::Planeswalker,
                            CardType::Sorcery,
                        ] {
                            if rec.types.contains(ct) {
                                types.insert(ct);
                            }
                        }
                    }
                }
                RulesInteger::from_usize(types.len())
            }
            EventValueKind::CastFromGraveyard => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.cast_from_graveyard),
            )
            .into(),
            EventValueKind::CastDuringOwnMain => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.cast_during_own_main),
            )
            .into(),
            EventValueKind::Bargained => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.bargained),
            )
            .into(),
            EventValueKind::GiftPromised => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.gift_promised),
            )
            .into(),
            EventValueKind::Cleaved => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.cleaved),
            )
            .into(),
            EventValueKind::EvidenceCollected => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.evidence_collected),
            )
            .into(),
            EventValueKind::PaidAlternative => i64::from(
                ctx.state.paid_alternative_objects.contains(&ctx.source)
                    || ctx
                        .state
                        .cast_summaries
                        .get(&ctx.source)
                        .is_some_and(|s| s.paid_alternative),
            )
            .into(),
            EventValueKind::Escaped => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.cast_with_escape),
            )
            .into(),
            EventValueKind::KickerCount(idx) => ctx
                .state
                .kicker_counts
                .get(&ctx.source)
                .and_then(|m| m.get(idx))
                .or_else(|| {
                    ctx.trigger_subject
                        .and_then(|id| ctx.state.kicker_counts.get(&id))
                        .and_then(|m| m.get(idx))
                })
                .cloned()
                .unwrap_or_else(|| {
                    if *idx == 0 && ctx.state.kicked.contains(&ctx.source) {
                        1.into()
                    } else {
                        0.into()
                    }
                }),
            EventValueKind::TriggeringSpellManaSpent => ctx
                .trigger_subject
                .and_then(|id| ctx.state.cast_summaries.get(&id))
                .map_or_else(|| 0.into(), |s| s.total_mana.clone()),
            EventValueKind::ManaSpentFromTrait {
                source,
                triggering_spell: true,
            } => ctx
                .trigger_subject
                .and_then(|id| ctx.state.cast_summaries.get(&id))
                .map_or_else(
                    || 0.into(),
                    |s| s.mana_spent_from_for_source(*source, Some(ctx.source)),
                ),
            EventValueKind::AdditionalCostPaid => i64::from(
                ctx.state
                    .cast_summaries
                    .get(&ctx.source)
                    .is_some_and(|s| s.additional_cost_paid),
            )
            .into(),
            EventValueKind::SharesCardTypeWithLinkedExile(subject) => {
                let mut exiled_types = BTreeSet::new();
                for list in [
                    ctx.state.imprinted_cards.get(&ctx.source),
                    ctx.state.ability_donors_in_exile.get(&ctx.source),
                ]
                .into_iter()
                .flatten()
                {
                    for id in list {
                        if let Some(card) = ctx.objects.get(id)
                            && card.zone == ObjectZone::Exile
                        {
                            exiled_types.extend(card.current_types.iter().copied());
                        }
                    }
                }
                if exiled_types.is_empty() {
                    0.into()
                } else {
                    let subj_obj = match subject {
                        MatchObjectRef::AbilitySource => ctx.objects.get(&ctx.source),
                        MatchObjectRef::AttachedHost => {
                            ctx.objects
                                .get(&ctx.source)
                                .and_then(|s| match s.attached_to {
                                    Some(TargetRef::Object(host)) => ctx.objects.get(&host),
                                    _ => None,
                                })
                        }
                        MatchObjectRef::TriggerSubject | MatchObjectRef::DyingCreature => {
                            ctx.trigger_subject.and_then(|id| ctx.objects.get(&id))
                        }
                        MatchObjectRef::LibraryTop(role) => resolve_world_player(ctx, *role)
                            .and_then(|seat| ctx.cards.library(seat).first().copied())
                            .and_then(|id| ctx.objects.get(&id)),
                        MatchObjectRef::GraveyardTop(role) => resolve_world_player(ctx, *role)
                            .and_then(|seat| ctx.cards.graveyard(seat).first().copied())
                            .and_then(|id| ctx.objects.get(&id)),
                        _ => None,
                    };
                    i64::from(subj_obj.is_some_and(|o| !o.current_types.is_disjoint(&exiled_types)))
                        .into()
                }
            }
            EventValueKind::PaidEnergy
            | EventValueKind::TriggerEventCount
            | EventValueKind::TriggerSpellManaSpent => 0.into(),
            // DamagePreventedThisWay, DealtDamageThisWay, and other resolution-local values are 0 outside resolution.
            _ => 0.into(),
        },
        ValueExpr::PlayerStat(stat) => match stat {
            PlayerStatExpr::ControllerLife => ctx
                .life
                .and_then(|l| l.get(ctx.controller))
                .cloned()
                .unwrap_or_else(|| 0.into()),
            PlayerStatExpr::StartingLife(role) => resolve_world_player(ctx, *role)
                .and_then(|seat| ctx.life.and_then(|l| l.starting_total(seat)).cloned())
                .unwrap_or_else(|| 0.into()),
            PlayerStatExpr::ControllerLifeAboveStarting => ctx
                .life
                .and_then(|l| {
                    let cur = l.get(ctx.controller)?;
                    let start = l.starting_total(ctx.controller)?;
                    Some(cur.minus(start))
                })
                .unwrap_or_else(|| 0.into()),
            PlayerStatExpr::OpponentMaxLife => ctx
                .life
                .and_then(|l| opponents().filter_map(|p| l.get(p)).max().cloned())
                .unwrap_or_else(|| {
                    ctx.life
                        .and_then(|l| l.get(ctx.controller))
                        .cloned()
                        .unwrap_or_else(|| 0.into())
                }),
            PlayerStatExpr::OpponentMinLife => ctx
                .life
                .and_then(|l| {
                    opponents()
                        .filter(|&p| {
                            !crate::variants::are_teammates(
                                &ctx.state.seat_teams,
                                ctx.controller,
                                p,
                            )
                        })
                        .filter_map(|p| l.get(p))
                        .min()
                        .cloned()
                })
                .unwrap_or_else(|| 0.into()),
            PlayerStatExpr::OpponentMaxCounter(kind) => opponents()
                .map(|opp| {
                    if *kind == CounterKind::Experience {
                        ctx.state
                            .experience
                            .get(&opp)
                            .cloned()
                            .unwrap_or_else(|| 0.into())
                    } else {
                        ctx.state
                            .player_counters
                            .get(kind)
                            .and_then(|m| m.get(&opp))
                            .cloned()
                            .unwrap_or_else(|| 0.into())
                    }
                })
                .max()
                .unwrap_or_else(|| 0.into()),
            PlayerStatExpr::OpponentStatThisTurn(stat) => {
                use crate::program::OpponentTurnStat;
                let any_opp = opponents().any(|opp| match stat {
                    OpponentTurnStat::Discarded => {
                        ctx.state
                            .cards_discarded_this_turn
                            .get(&opp)
                            .copied()
                            .unwrap_or(0)
                            > 0
                    }
                    OpponentTurnStat::Sacrificed => {
                        ctx.state
                            .permanents_sacrificed_this_turn
                            .get(&opp)
                            .copied()
                            .unwrap_or(0)
                            > 0
                    }
                    OpponentTurnStat::CastSpells => {
                        ctx.state
                            .spells_cast_this_turn
                            .get(&opp)
                            .copied()
                            .unwrap_or(0)
                            > 0
                    }
                    OpponentTurnStat::DrewCards => {
                        ctx.state
                            .cards_drawn_this_turn_counts
                            .get(&opp)
                            .copied()
                            .unwrap_or(0)
                            > 0
                    }
                    OpponentTurnStat::Attacked => {
                        ctx.state.attacked_this_turn_players.contains(&opp)
                    }
                    OpponentTurnStat::GainedLife => ctx
                        .state
                        .life_gained_this_turn
                        .get(&opp)
                        .is_some_and(RulesInteger::is_positive),
                    OpponentTurnStat::LostLife => ctx
                        .state
                        .life_lost_this_turn
                        .get(&opp)
                        .is_some_and(RulesInteger::is_positive),
                    OpponentTurnStat::PlayedLand => {
                        ctx.state
                            .lands_played_this_turn
                            .get(&opp)
                            .copied()
                            .unwrap_or(0)
                            > 0
                    }
                    OpponentTurnStat::CreatureEntered => {
                        ctx.state
                            .creatures_entered_this_turn
                            .get(&opp)
                            .copied()
                            .unwrap_or(0)
                            > 0
                    }
                    OpponentTurnStat::PermanentLeft => {
                        ctx.state
                            .permanents_left_battlefield_this_turn
                            .get(&opp)
                            .copied()
                            .unwrap_or(0)
                            > 0
                    }
                    OpponentTurnStat::SearchedLibrary => {
                        ctx.state.searched_library_this_turn.contains(&opp)
                    }
                    OpponentTurnStat::DealtNoncombatDamageLastTurn => {
                        ctx.state.dealt_noncombat_damage_last_turn.contains(&opp)
                    }
                    OpponentTurnStat::AttackedControllerLastTurn => ctx
                        .state
                        .attacked_player_last_turn
                        .contains(&(opp, ctx.controller)),
                });
                i64::from(any_opp).into()
            }
            PlayerStatExpr::DayNightState => match ctx.cards.day_night {
                crate::day_night::DayNight::Neither => 0.into(),
                crate::day_night::DayNight::Day => 1.into(),
                crate::day_night::DayNight::Night => 2.into(),
            },
            PlayerStatExpr::BountyRewardLevel => {
                i64::from(ctx.state.bounty_reward_level.clamp(1, 4)).into()
            }
            PlayerStatExpr::BountyTargetDealtCombatDamageThisTurn(kind) => {
                let hit = match kind {
                    crate::program::BountyTargetKind::NearestOpponentLeft => {
                        let target_seat = ctx
                            .state
                            .turn_start_left_opponent
                            .get(&ctx.controller)
                            .copied()
                            .or_else(|| {
                                let pos =
                                    ctx.participants.iter().position(|&p| p == ctx.controller)?;
                                (1..ctx.participants.len()).find_map(|offset| {
                                    let cand =
                                        ctx.participants[(pos + offset) % ctx.participants.len()];
                                    ctx.state
                                        .is_opponent_of(ctx.participants, ctx.controller, cand)
                                        .then_some(cand)
                                })
                            });
                        target_seat.is_some_and(|s| {
                            ctx.state.players_dealt_combat_damage_this_turn.contains(&s)
                        })
                    }
                    crate::program::BountyTargetKind::NearestOpponentRight => {
                        let target_seat = ctx
                            .state
                            .turn_start_right_opponent
                            .get(&ctx.controller)
                            .copied()
                            .or_else(|| {
                                let pos =
                                    ctx.participants.iter().position(|&p| p == ctx.controller)?;
                                let len = ctx.participants.len();
                                (1..len).find_map(|offset| {
                                    let cand = ctx.participants[(pos + len - offset) % len];
                                    ctx.state
                                        .is_opponent_of(ctx.participants, ctx.controller, cand)
                                        .then_some(cand)
                                })
                            });
                        target_seat.is_some_and(|s| {
                            ctx.state.players_dealt_combat_damage_this_turn.contains(&s)
                        })
                    }
                    crate::program::BountyTargetKind::MostLifeOrTied => {
                        if !ctx.state.turn_start_most_life_seats.is_empty() {
                            ctx.state.turn_start_most_life_seats.iter().any(|s| {
                                ctx.state.players_dealt_combat_damage_this_turn.contains(s)
                            })
                        } else {
                            let max_life = ctx
                                .participants
                                .iter()
                                .filter_map(|&p| ctx.life.and_then(|l| l.get(p)))
                                .max();
                            max_life.is_some_and(|max| {
                                ctx.participants.iter().any(|&p| {
                                    ctx.life.and_then(|l| l.get(p)) == Some(max)
                                        && ctx
                                            .state
                                            .players_dealt_combat_damage_this_turn
                                            .contains(&p)
                                })
                            })
                        }
                    }
                    crate::program::BountyTargetKind::MostCardsInHandOrTied => {
                        if !ctx.state.turn_start_most_hand_seats.is_empty() {
                            ctx.state.turn_start_most_hand_seats.iter().any(|s| {
                                ctx.state.players_dealt_combat_damage_this_turn.contains(s)
                            })
                        } else {
                            let hand_count = |seat: SeatId| {
                                ctx.cards
                                    .iter()
                                    .filter(|o| o.zone() == ObjectZone::Hand(seat))
                                    .count()
                            };
                            let max_hand = ctx.participants.iter().map(|&p| hand_count(p)).max();
                            max_hand.is_some_and(|max| {
                                ctx.participants.iter().any(|&p| {
                                    hand_count(p) == max
                                        && ctx
                                            .state
                                            .players_dealt_combat_damage_this_turn
                                            .contains(&p)
                                })
                            })
                        }
                    }
                };
                i64::from(hit).into()
            }
            PlayerStatExpr::ControlledCreatureAttackedAloneThisTurn { player, filter } => {
                let target_seat = resolve_world_player(ctx, *player);
                let matched = target_seat.is_some_and(|seat| {
                    ctx.state
                        .attacked_alone_this_turn
                        .iter()
                        .any(|(&obj_id, &atk_ctrl)| {
                            atk_ctrl == seat
                                && ctx.objects.get(&obj_id).is_some_and(|view| {
                                    matches_world_object_filter(ctx, **filter, view)
                                })
                        })
                });
                i64::from(matched).into()
            }
            PlayerStatExpr::MinLibrarySize => RulesInteger::from_usize(
                ctx.participants
                    .iter()
                    .copied()
                    .filter(|&p| {
                        ctx.state
                            .seats_within_roi(ctx.participants, ctx.controller, p)
                    })
                    .map(|p| ctx.cards.library(p).len())
                    .min()
                    .unwrap_or(0),
            ),
            PlayerStatExpr::OpponentsLifeLostThisTurn => ctx
                .state
                .life_lost_this_turn
                .iter()
                .filter(|(p, _)| {
                    ctx.state
                        .is_opponent_of(ctx.participants, ctx.controller, **p)
                })
                .fold(0.into(), |acc: RulesInteger, (_, v)| acc.plus(v)),
            PlayerStatExpr::OpponentLostLifeLastTurn => ctx
                .state
                .life_lost_last_turn
                .iter()
                .filter(|(p, _)| {
                    ctx.state
                        .is_opponent_of(ctx.participants, ctx.controller, **p)
                })
                .fold(0.into(), |acc: RulesInteger, (_, v)| acc.plus(v)),
            PlayerStatExpr::OpponentsCardsDrawnThisTurn => ctx
                .state
                .cards_drawn_this_turn_counts
                .iter()
                .filter(|(p, _)| {
                    ctx.state
                        .is_opponent_of(ctx.participants, ctx.controller, **p)
                })
                .fold(0.into(), |acc: RulesInteger, (_, v)| {
                    acc.plus(&i64::from(*v).into())
                }),
            PlayerStatExpr::CardsDrawnThisTurn => i64::from(
                ctx.state
                    .cards_drawn_this_turn_counts
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::PlayerCardsDrawnThisTurn(role) => resolve_world_player(ctx, *role)
                .map_or_else(
                    || 0.into(),
                    |seat| {
                        i64::from(
                            ctx.state
                                .cards_drawn_this_turn_counts
                                .get(&seat)
                                .copied()
                                .unwrap_or(0),
                        )
                        .into()
                    },
                ),
            PlayerStatExpr::CommanderCastCount(role) => resolve_world_player(ctx, *role)
                .and_then(|seat| ctx.state.commander_casts_by_seat.get(&seat).cloned())
                .unwrap_or_else(|| 0.into()),
            PlayerStatExpr::OpponentMaxGraveyardSize => RulesInteger::from_usize(
                opponents()
                    .map(|opp| ctx.cards.graveyard(opp).len())
                    .max()
                    .unwrap_or(0),
            ),
            PlayerStatExpr::LargestHandSize => {
                let mut sizes: BTreeMap<SeatId, usize> = BTreeMap::new();
                for o in ctx.cards.iter() {
                    if let ObjectZone::Hand(p) = o.zone() {
                        *sizes.entry(p).or_insert(0) += 1;
                    }
                }
                RulesInteger::from_usize(sizes.into_values().max().unwrap_or(0))
            }
            PlayerStatExpr::ControllerIsMonarch => {
                i64::from(ctx.state.monarch == Some(ctx.controller)).into()
            }
            PlayerStatExpr::OpponentIsMonarch => i64::from(ctx.state.monarch.is_some_and(|m| {
                ctx.state
                    .is_opponent_of(ctx.participants, ctx.controller, m)
            }))
            .into(),
            PlayerStatExpr::NoMonarch => i64::from(ctx.state.monarch.is_none()).into(),
            PlayerStatExpr::ControlsGreatestCreature => {
                let max = ctx
                    .objects
                    .values()
                    .filter(|p| p.zone == ObjectZone::Battlefield && p.is_creature())
                    .filter_map(|p| {
                        p.power_toughness
                            .as_ref()
                            .map(|pt| (&pt.derived.power, p.controller == Some(ctx.controller)))
                    })
                    .max();
                i64::from(max.is_some_and(|(_, ours)| ours)).into()
            }
            PlayerStatExpr::PlayerIsActivePlayer(role) => i64::from(
                resolve_world_player(ctx, *role)
                    .is_some_and(|seat| ctx.state.is_active_seat(ctx.active_player, seat)),
            )
            .into(),
            PlayerStatExpr::LastCoinFlipOutcome(_) => (-1).into(),
            PlayerStatExpr::DiscardedSharedCardTypeWithController(_) => 0.into(),
            PlayerStatExpr::AttackedBySourceLastCombat(_) => 0.into(),
            PlayerStatExpr::TrackedStat(role, stat) => {
                let Some(seat) = resolve_world_player(ctx, *role) else {
                    return 0.into();
                };
                eval_tracked_player_stat(
                    ctx.state,
                    ctx.cards,
                    ctx.participants,
                    ctx.controller,
                    seat,
                    ctx.objects.get(&ctx.source).map(|o| &o.current_names),
                    *stat,
                    ctx.mana,
                )
            }
            PlayerStatExpr::ControllerIsAttacking => i64::from(
                ctx.state.is_active_seat(ctx.active_player, ctx.controller)
                    && ctx.combat.is_some_and(|c| c.attackers().next().is_some()),
            )
            .into(),
            PlayerStatExpr::ControllerIsDefending => i64::from(
                ctx.combat
                    .is_some_and(|c| c.attackers().any(|a| a.defender() == ctx.controller)),
            )
            .into(),
            PlayerStatExpr::PlayerSpeed(players) => {
                let max_speed = resolve_world_affected_players(ctx, *players)
                    .into_iter()
                    .map(|seat| ctx.state.speed.get(&seat).copied().unwrap_or(0))
                    .max()
                    .unwrap_or(0);
                i64::from(max_speed).into()
            }
            PlayerStatExpr::GraveyardDistinctCardTypes(players) => {
                let seats: BTreeSet<SeatId> = resolve_world_affected_players(ctx, *players)
                    .into_iter()
                    .collect();
                let mut types = BTreeSet::new();
                for o in ctx.objects.values().filter(
                    |c| matches!(c.zone, ObjectZone::Graveyard(owner) if seats.contains(&owner)),
                ) {
                    types.extend(o.current_types.iter().copied());
                }
                RulesInteger::from_usize(types.len())
            }
            PlayerStatExpr::TurnsTakenThisGame(players) => {
                let total: u64 = resolve_world_affected_players(ctx, *players)
                    .into_iter()
                    .map(|seat| {
                        u64::from(
                            ctx.state
                                .turns_started_by_seat
                                .get(&seat)
                                .copied()
                                .unwrap_or(0),
                        )
                    })
                    .sum();
                i64::try_from(total).unwrap_or(i64::MAX).into()
            }
            PlayerStatExpr::ActivePlayerCount => RulesInteger::from_usize(
                ctx.participants
                    .iter()
                    .copied()
                    .filter(|&p| {
                        ctx.state
                            .seats_within_roi(ctx.participants, ctx.controller, p)
                    })
                    .count(),
            ),
            PlayerStatExpr::EmblemCount(role) => {
                let Some(seat) = resolve_world_player(ctx, *role) else {
                    return 0.into();
                };
                let count = ctx
                    .state
                    .emblems
                    .values()
                    .filter(|e| e.controller == seat)
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::HasMaxHandSizeOtherThan { player, size } => {
                let Some(seat) = resolve_world_player(ctx, *player) else {
                    return 0.into();
                };
                let emblem_no_limit_ts = ctx
                    .state
                    .emblems
                    .values()
                    .filter(|emblem| match &emblem.definition {
                        crate::emblem::EmblemDefinition::UnlimitedHandWithGraveyardReturn => {
                            emblem.controller == seat
                        }
                        crate::emblem::EmblemDefinition::Authored { continuous, .. } => {
                            continuous.iter().any(|ab| match ab {
                                crate::characteristics::StaticContinuousAbility::DrawRule {
                                    rule: crate::characteristics::StaticDrawRule::NoMaximumHandSize,
                                    ..
                                } => emblem.controller == seat,
                                crate::characteristics::StaticContinuousAbility::DrawRule {
                                    rule:
                                        crate::characteristics::StaticDrawRule::AllPlayersNoMaximumHandSize,
                                    ..
                                } => true,
                                _ => false,
                            })
                        }
                        _ => false,
                    })
                    .map(|emblem| emblem.timestamp)
                    .max();
                let mut best_setting: Option<(
                    crate::characteristics::CharacteristicTimestamp,
                    Option<usize>,
                )> = None;
                for ts in [
                    emblem_no_limit_ts,
                    ctx.state.no_max_hand_size_players.get(&seat).copied(),
                    ctx.state.temp_no_max_hand_size_players.get(&seat).copied(),
                ]
                .into_iter()
                .flatten()
                {
                    if best_setting.is_none_or(|(prev_ts, _)| ts >= prev_ts) {
                        best_setting = Some((ts, None));
                    }
                }
                let mut delta: i32 = ctx
                    .state
                    .temp_max_hand_size_deltas
                    .get(&seat)
                    .copied()
                    .unwrap_or(0);
                for object in ctx.objects.values() {
                    if object.zone != ObjectZone::Battlefield {
                        continue;
                    }
                    let Some(ctrl) = object.controller else {
                        continue;
                    };
                    for ability in object.active_battlefield_rules() {
                        match ability {
                            crate::characteristics::StaticContinuousAbility::DrawRule {
                                rule: crate::characteristics::StaticDrawRule::NoMaximumHandSize,
                                ..
                            } if ctrl == seat => {
                                if let Some(ts) = ctx.state.object_timestamp(object.object)
                                    && best_setting.is_none_or(|(prev_ts, _)| ts >= prev_ts)
                                {
                                    best_setting = Some((ts, None));
                                }
                            }
                            crate::characteristics::StaticContinuousAbility::DrawRule {
                                rule:
                                    crate::characteristics::StaticDrawRule::AllPlayersNoMaximumHandSize,
                                ..
                            } => {
                                if let Some(ts) = ctx.state.object_timestamp(object.object)
                                    && best_setting.is_none_or(|(prev_ts, _)| ts >= prev_ts)
                                {
                                    best_setting = Some((ts, None));
                                }
                            }
                            crate::characteristics::StaticContinuousAbility::DrawRule {
                                rule: crate::characteristics::StaticDrawRule::MaxHandSize(limit),
                                ..
                            } if ctrl == seat => {
                                if let Some(ts) = ctx.state.object_timestamp(object.object)
                                    && best_setting.is_none_or(|(prev_ts, _)| ts >= prev_ts)
                                {
                                    best_setting = Some((ts, Some(usize::from(*limit))));
                                }
                            }
                            crate::characteristics::StaticContinuousAbility::DrawRule {
                                rule:
                                    crate::characteristics::StaticDrawRule::MaxHandSizeExpr {
                                        player: affected,
                                        value,
                                    },
                                ..
                            } => {
                                let applies = match affected {
                                    crate::program::AffectedPlayers::One(
                                        crate::program::ResolvingPlayer::Controller,
                                    ) => seat == ctrl,
                                    crate::program::AffectedPlayers::One(
                                        crate::program::ResolvingPlayer::SourceChosenPlayer,
                                    ) => {
                                        ctx.state.entry_player_choices.get(&object.object).copied()
                                            == Some(seat)
                                    }
                                    crate::program::AffectedPlayers::EachOpponent => {
                                        seat != ctrl
                                            && !crate::variants::are_teammates(
                                                &ctx.state.seat_teams,
                                                ctrl,
                                                seat,
                                            )
                                    }
                                    crate::program::AffectedPlayers::EachOtherPlayer => {
                                        seat != ctrl
                                    }
                                    crate::program::AffectedPlayers::EachPlayer => true,
                                    _ => false,
                                };
                                if applies
                                    && let Some(ts) = ctx.state.object_timestamp(object.object)
                                    && best_setting.is_none_or(|(prev_ts, _)| ts >= prev_ts)
                                {
                                    let sub_ctx = WorldEvalCtx {
                                        source: object.object,
                                        controller: ctrl,
                                        related_player: Some(seat),
                                        ..*ctx
                                    };
                                    let val = eval_world_value_expr(&sub_ctx, value);
                                    best_setting = Some((ts, Some(val.to_usize().unwrap_or(0))));
                                }
                            }
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule:
                                    crate::characteristics::StaticModifierRule::ModifyMaxHandSize {
                                        player: rel,
                                        delta: d,
                                    },
                                ..
                            } => {
                                let applies = match rel {
                                    crate::program::PlayerRelation::Controller => seat == ctrl,
                                    crate::program::PlayerRelation::Opponent => {
                                        seat != ctrl
                                            && !crate::variants::are_teammates(
                                                &ctx.state.seat_teams,
                                                ctrl,
                                                seat,
                                            )
                                    }
                                    crate::program::PlayerRelation::OtherPlayer => seat != ctrl,
                                    crate::program::PlayerRelation::AnyParticipant => true,
                                };
                                if applies {
                                    delta = delta.saturating_add(i32::from(*d));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                let base_limit = match best_setting {
                    Some((_, None)) => return 1.into(),
                    Some((_, Some(l))) => l,
                    None => 7usize,
                };
                let adjusted = i64::try_from(base_limit)
                    .unwrap_or(i64::MAX)
                    .saturating_add(i64::from(delta))
                    .max(0);
                let effective = usize::try_from(adjusted).unwrap_or(0);
                i64::from(effective != usize::from(*size)).into()
            }
            PlayerStatExpr::ControlsAllAlphabetLetters(role) => {
                let Some(seat) = resolve_world_player(ctx, *role) else {
                    return 0.into();
                };
                let mut mask = 0u32;
                for o in ctx.objects.values() {
                    if o.zone == ObjectZone::Battlefield && o.controller == Some(seat) {
                        mask |= crate::program::alphabet_letter_mask(&o.current_names);
                        if mask == (1u32 << 26) - 1 {
                            return 1.into();
                        }
                    }
                }
                i64::from(mask == (1u32 << 26) - 1).into()
            }
            PlayerStatExpr::MaxSimultaneousDistinctStackSourcesThisTurn => 0.into(),
            PlayerStatExpr::DistinctNonCreatureSubtypesInZone(zone) => {
                let target_zones: Vec<ObjectZone> = match zone {
                    ValueZone::Battlefield => vec![ObjectZone::Battlefield],
                    ValueZone::Graveyard(rp) => resolve_world_player(ctx, *rp)
                        .map(|s| vec![ObjectZone::Graveyard(s)])
                        .unwrap_or_default(),
                    ValueZone::Hand(rp) => resolve_world_player(ctx, *rp)
                        .map(|s| vec![ObjectZone::Hand(s)])
                        .unwrap_or_default(),
                    ValueZone::Library(rp) => resolve_world_player(ctx, *rp)
                        .map(|s| vec![ObjectZone::Library(s)])
                        .unwrap_or_default(),
                    ValueZone::AllGraveyards => ctx
                        .participants
                        .iter()
                        .copied()
                        .map(ObjectZone::Graveyard)
                        .collect(),
                    ValueZone::AllHands => ctx
                        .participants
                        .iter()
                        .copied()
                        .map(ObjectZone::Hand)
                        .collect(),
                    ValueZone::OpponentsHands => opponents().map(ObjectZone::Hand).collect(),
                    ValueZone::OpponentsGraveyards => {
                        opponents().map(ObjectZone::Graveyard).collect()
                    }
                    ValueZone::Exile(_) | ValueZone::LinkedExile => vec![ObjectZone::Exile],
                    ValueZone::Stack => vec![ObjectZone::Stack],
                    ValueZone::Command(_) => vec![ObjectZone::Command],
                    ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                        Vec::new()
                    }
                };
                let owner_filter = match zone {
                    ValueZone::Exile(Some(rp)) | ValueZone::Command(Some(rp)) => {
                        resolve_world_player(ctx, *rp)
                    }
                    _ => None,
                };
                let linked_only = matches!(zone, ValueZone::LinkedExile);
                let mut distinct: BTreeSet<NonCreatureSubtype> = BTreeSet::new();
                for o in ctx.objects.values() {
                    if !target_zones.contains(&o.zone) {
                        continue;
                    }
                    if let Some(req_owner) = owner_filter
                        && o.owner != req_owner
                    {
                        continue;
                    }
                    if linked_only
                        && !(ctx
                            .state
                            .linked_exiles
                            .get(&ctx.source)
                            .is_some_and(|ids| ids.contains(&o.object)))
                    {
                        continue;
                    }
                    collect_non_creature_subtypes(o, &mut distinct);
                }
                RulesInteger::from_usize(distinct.len())
            }
            PlayerStatExpr::ControllerLifeLostThisTurn => ctx
                .state
                .life_lost_this_turn
                .get(&ctx.controller)
                .cloned()
                .unwrap_or_else(|| 0.into()),
            PlayerStatExpr::ControllerLifeGainedThisTurn => ctx
                .state
                .life_gained_this_turn
                .get(&ctx.controller)
                .cloned()
                .unwrap_or_else(|| 0.into()),
            PlayerStatExpr::ControllerSpellsCastThisTurn => i64::from(
                ctx.state
                    .spells_cast_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::CastSpellTypeThisTurn(kind) => i64::from(
                ctx.state
                    .cast_spell_types_this_turn
                    .get(&ctx.controller)
                    .and_then(|m| m.get(kind))
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::CastNoncreatureSpellsThisTurn => i64::from(
                ctx.state
                    .noncreature_spells_cast_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::CastSpellsFromHandThisTurn => i64::from(
                ctx.state
                    .spells_cast_from_hand_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::ControllerAttackedThisTurn => i64::from(
                ctx.state
                    .attacked_this_turn_players
                    .contains(&ctx.controller),
            )
            .into(),
            PlayerStatExpr::AttackingCreaturesThisTurn => RulesInteger::from_usize(
                ctx.state
                    .attacking_creatures_this_turn
                    .get(&ctx.controller)
                    .map_or(0, BTreeSet::len),
            ),
            PlayerStatExpr::ControllerDiscardedThisTurn => i64::from(
                ctx.state
                    .cards_discarded_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::ControllerSacrificedThisTurn => i64::from(
                ctx.state
                    .permanents_sacrificed_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::PermanentLeftBattlefieldThisTurn => i64::from(
                ctx.state
                    .permanents_left_battlefield_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::NonlandPermanentLeftBattlefieldThisTurn => i64::from(
                ctx.state
                    .nonland_permanents_left_battlefield_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::AnyNonlandPermanentLeftBattlefieldThisTurn => ctx
                .state
                .nonland_permanents_left_battlefield_this_turn
                .values()
                .copied()
                .map(i64::from)
                .sum::<i64>()
                .into(),
            PlayerStatExpr::AnySpellWarpedThisTurn => {
                i64::from(ctx.state.any_spell_warped_this_turn).into()
            }
            PlayerStatExpr::EnteredPermanentThisTurn => i64::from(
                ctx.state
                    .permanents_entered_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::EnteredTypeThisTurn(kind) => i64::from(
                ctx.state
                    .entered_types_this_turn
                    .get(&ctx.controller)
                    .and_then(|m| m.get(kind))
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::CreatureEnteredUnderControlThisTurn => i64::from(
                ctx.state
                    .creatures_entered_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::PlayedLandThisTurn => i64::from(
                ctx.state
                    .lands_played_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::CardsLeftGraveyardThisTurn => i64::from(
                ctx.state
                    .cards_left_graveyard_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::CreaturesDiedThisTurn => {
                i64::from(ctx.state.creatures_died_this_turn_count).into()
            }
            PlayerStatExpr::ControlledCreatureDiedThisTurn => i64::from(
                ctx.state
                    .controlled_creatures_died_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::CreatedTokensThisTurn => i64::from(
                ctx.state
                    .tokens_created_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::OpponentDealtDamageThisTurn { noncombat_only } => {
                let set = if *noncombat_only {
                    &ctx.state.players_dealt_noncombat_damage_this_turn
                } else {
                    &ctx.state.players_dealt_damage_this_turn
                };
                i64::from(opponents().any(|opp| set.contains(&opp))).into()
            }
            PlayerStatExpr::DescendedThisTurn => {
                i64::from(ctx.state.descended_this_turn.contains(&ctx.controller)).into()
            }
            PlayerStatExpr::CommittedCrimeThisTurn => i64::from(
                ctx.state
                    .committed_crime_this_turn
                    .contains(&ctx.controller),
            )
            .into(),
            PlayerStatExpr::DistinctElementalBendsThisTurn => i64::from(
                ctx.state
                    .elemental_bends_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0)
                    .count_ones(),
            )
            .into(),
            PlayerStatExpr::ControllerHasDesignation(kind) => {
                let has = match kind {
                    crate::characteristics::ThresholdDesignation::CitysBlessing => {
                        ctx.state.city_blessing.contains(&ctx.controller)
                    }
                    crate::characteristics::ThresholdDesignation::EnduringStory => {
                        ctx.state.has_enduring_story(ctx.controller)
                    }
                };
                i64::from(has).into()
            }
            PlayerStatExpr::PlayerLife(role) => resolve_world_player(ctx, *role)
                .and_then(|seat| ctx.life?.get(seat).cloned())
                .unwrap_or_else(|| 0.into()),
            PlayerStatExpr::CrimesCommittedThisTurn(role) => resolve_world_player(ctx, *role)
                .map_or_else(
                    || 0.into(),
                    |seat| {
                        i64::from(
                            ctx.state
                                .crimes_committed_this_turn
                                .get(&seat)
                                .copied()
                                .unwrap_or(0),
                        )
                        .into()
                    },
                ),
            PlayerStatExpr::LandsCanProduceColor { .. } => 0.into(),
            PlayerStatExpr::PlayerHandSize(role) => resolve_world_player(ctx, *role).map_or_else(
                || 0.into(),
                |seat| {
                    RulesInteger::from_usize(
                        ctx.cards
                            .iter()
                            .filter(|o| o.zone() == ObjectZone::Hand(seat))
                            .count(),
                    )
                },
            ),
            PlayerStatExpr::PlayerLibrarySize(role) => resolve_world_player(ctx, *role)
                .map_or_else(
                    || 0.into(),
                    |seat| RulesInteger::from_usize(ctx.cards.library(seat).len()),
                ),
            PlayerStatExpr::PlayerGraveyardSize(role) => resolve_world_player(ctx, *role)
                .map_or_else(
                    || 0.into(),
                    |seat| RulesInteger::from_usize(ctx.cards.graveyard(seat).len()),
                ),
            PlayerStatExpr::AnyOpponentPoisoned => i64::from(opponents().any(|opp| {
                ctx.state
                    .player_counters
                    .get(&CounterKind::Poison)
                    .and_then(|m| m.get(&opp))
                    .is_some_and(RulesInteger::is_positive)
            }))
            .into(),
            PlayerStatExpr::CardsShortOfHandSize(required) => {
                let count = ctx
                    .cards
                    .iter()
                    .filter(|o| o.zone() == ObjectZone::Hand(ctx.controller))
                    .count();
                RulesInteger::from_usize(usize::from(*required).saturating_sub(count))
            }
            PlayerStatExpr::LoyaltyActivatedThisTurn => {
                i64::from(ctx.state.loyalty_activators.contains(&ctx.controller)).into()
            }
            PlayerStatExpr::IsOwnMainPhase => i64::from(
                ctx.state.is_active_seat(ctx.active_player, ctx.controller)
                    && matches!(
                        ctx.step,
                        Some(crate::turn::Step::PrecombatMain | crate::turn::Step::PostcombatMain)
                    ),
            )
            .into(),
            PlayerStatExpr::ExhaustActivatedThisTurn => {
                i64::from(ctx.state.exhaust_activated_this_turn(ctx.controller)).into()
            }
            PlayerStatExpr::CompletedDungeons => i64::from(
                ctx.state
                    .dungeons
                    .get(&ctx.controller)
                    .map_or(0, |d| d.completed),
            )
            .into(),
            PlayerStatExpr::RingLevel => i64::from(
                ctx.state
                    .ring_level
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::HasInitiative => {
                i64::from(ctx.state.initiative == Some(ctx.controller)).into()
            }
            PlayerStatExpr::CombatPhasesThisTurn => {
                i64::from(ctx.state.combat_phases_this_turn).into()
            }
            PlayerStatExpr::CardsEnteredGraveyardThisTurn => i64::from(
                ctx.state
                    .cards_entered_graveyard_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::CountersPlacedOnCreaturesThisTurn => i64::from(
                ctx.state
                    .counters_placed_on_creatures_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::LandsEnteredThisTurn(role) => resolve_world_player(ctx, *role)
                .map_or_else(
                    || 0.into(),
                    |seat| {
                        i64::from(
                            ctx.state
                                .lands_entered_this_turn
                                .get(&seat)
                                .copied()
                                .unwrap_or(0),
                        )
                        .into()
                    },
                ),
            PlayerStatExpr::DiceRolledThisTurn => i64::from(
                ctx.state
                    .dice_rolled_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            PlayerStatExpr::OtherSpellsCastManaValueThisTurn => {
                let total = ctx
                    .state
                    .other_spells_mv_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0);
                let own_mv = ctx
                    .objects
                    .get(&ctx.source)
                    .filter(|o| o.zone == ObjectZone::Stack && o.controller == Some(ctx.controller))
                    .and_then(|o| object_mana_value(ctx, o))
                    .and_then(|mv| mv.to_usize())
                    .map_or(0u32, |n| u32::try_from(n).unwrap_or(u32::MAX));
                i64::from(total.saturating_sub(own_mv)).into()
            }
            PlayerStatExpr::OtherSpellsCastThisTurn => {
                let total = ctx
                    .state
                    .spells_cast_this_turn
                    .get(&ctx.controller)
                    .copied()
                    .unwrap_or(0);
                let self_on_stack = u16::from(ctx.objects.get(&ctx.source).is_some_and(|o| {
                    o.zone == ObjectZone::Stack && o.controller == Some(ctx.controller)
                }));
                i64::from(total.saturating_sub(self_on_stack)).into()
            }
            PlayerStatExpr::MaxPlayerLifeLostThisTurn => ctx
                .state
                .life_lost_this_turn
                .values()
                .max()
                .cloned()
                .unwrap_or_else(|| 0.into()),
            PlayerStatExpr::SpellsCastMatchingThisTurn {
                players,
                filter,
                from_zone,
            } => {
                let seats = resolve_world_affected_players(ctx, *players);
                let mut count = 0usize;
                for seat in seats {
                    if let Some(records) = ctx.state.cast_spells_this_turn.get(&seat) {
                        count += records
                            .iter()
                            .filter(|rec| {
                                matches_cast_spell_record(
                                    **filter,
                                    rec,
                                    *from_zone,
                                    Some(ctx.source),
                                )
                            })
                            .count();
                    }
                }
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn {
                players,
                filter,
                from_zone,
            } => {
                let trigger_seq = ctx.trigger_subject.and_then(|trig_obj| {
                    ctx.state
                        .cast_spells_this_turn
                        .values()
                        .flatten()
                        .find(|rec| rec.object == trig_obj)
                        .map(|rec| rec.cast_seq)
                });
                let seats = resolve_world_affected_players(ctx, *players);
                let mut count = 0usize;
                for seat in seats {
                    if let Some(records) = ctx.state.cast_spells_this_turn.get(&seat) {
                        count += records
                            .iter()
                            .filter(|rec| trigger_seq.is_none_or(|seq| rec.cast_seq < seq))
                            .filter(|rec| {
                                matches_cast_spell_record(
                                    **filter,
                                    rec,
                                    *from_zone,
                                    Some(ctx.source),
                                )
                            })
                            .count();
                    }
                }
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::ActivatedGraveyardAbilityThisTurn(role) => {
                i64::from(resolve_world_player(ctx, *role).is_some_and(|seat| {
                    ctx.state
                        .activated_graveyard_ability_this_turn
                        .contains(&seat)
                }))
                .into()
            }
            PlayerStatExpr::PlayerLifeLostLastTurn(role) => resolve_world_player(ctx, *role)
                .and_then(|seat| ctx.state.life_lost_last_turn.get(&seat).cloned())
                .unwrap_or_else(|| 0.into()),
            PlayerStatExpr::CardsDrawnLastTurn(role) => resolve_world_player(ctx, *role)
                .and_then(|seat| ctx.state.cards_drawn_last_turn.get(&seat).copied())
                .map_or_else(|| 0.into(), |n| i64::from(n).into()),
            PlayerStatExpr::CastSpellSinceControllerLastTurnEnded(role) => {
                let cast = resolve_world_player(ctx, *role).is_some_and(|seat| {
                    ctx.state
                        .spells_cast_since_last_turn_ended
                        .get(&ctx.controller)
                        .is_some_and(|casters| casters.contains(&seat))
                });
                i64::from(cast).into()
            }
            PlayerStatExpr::AnyOpponentCastSpellSinceControllerLastTurnEnded => {
                let cast = ctx
                    .state
                    .spells_cast_since_last_turn_ended
                    .get(&ctx.controller)
                    .is_some_and(|casters| {
                        opponents().any(|opp| {
                            !crate::variants::are_teammates(
                                &ctx.state.seat_teams,
                                ctx.controller,
                                opp,
                            ) && casters.contains(&opp)
                        })
                    });
                i64::from(cast).into()
            }
            PlayerStatExpr::PlaneswalkedToSourceThisTurn(role) => {
                let walked = resolve_world_player(ctx, *role).is_some_and(|seat| {
                    ctx.state
                        .planeswalked_to_this_turn
                        .contains(&(seat, ctx.source))
                });
                i64::from(walked).into()
            }
            PlayerStatExpr::CardsExiledThisTurn => {
                i64::from(ctx.state.cards_exiled_this_turn).into()
            }
            PlayerStatExpr::SpellsCastLastTurn => ctx
                .state
                .spells_cast_last_turn
                .values()
                .fold(RulesInteger::from(0), |acc, n| acc.plus(n)),
            PlayerStatExpr::MaxPlayerSpellsCastLastTurn => ctx
                .state
                .spells_cast_last_turn
                .values()
                .max()
                .cloned()
                .unwrap_or_else(|| 0.into()),
            PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                filter,
                from_battlefield_only,
                controller: ctrl_role,
            } => {
                let req_ctrl = match ctrl_role {
                    None => None,
                    Some(role) => match resolve_world_player(ctx, *role) {
                        Some(seat) => Some(seat),
                        None => return 0.into(),
                    },
                };
                let opp_vec: Vec<SeatId> = opponents().collect();
                let count = ctx
                    .state
                    .cards_put_into_graveyard_this_turn
                    .iter()
                    .filter(|rec| {
                        (!*from_battlefield_only || rec.from_battlefield)
                            && req_ctrl.is_none_or(|seat| {
                                rec.previous_controller == Some(seat)
                                    || (rec.previous_controller.is_none() && rec.owner == seat)
                            })
                            && matches_zone_move_record(
                                **filter,
                                rec,
                                ctx.controller,
                                &opp_vec,
                                &ctx.state.seat_teams,
                            )
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::SacrificedMatchingThisTurn { players, filter } => {
                let seats = resolve_world_affected_players(ctx, *players);
                let opp_vec: Vec<SeatId> = opponents().collect();
                let mut count = 0usize;
                for seat in seats {
                    if let Some(records) = ctx.state.sacrificed_this_turn.get(&seat) {
                        count += records
                            .iter()
                            .filter(|rec| {
                                matches_zone_move_record(
                                    **filter,
                                    rec,
                                    ctx.controller,
                                    &opp_vec,
                                    &ctx.state.seat_teams,
                                )
                            })
                            .count();
                    }
                }
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::DamageDealtThisTurn {
                subject,
                to_opponent_only,
                combat_only,
            } => {
                let target_id = match subject {
                    ValueObjectRef::AbilitySource | ValueObjectRef::TriggerSource => {
                        Some(ctx.source)
                    }
                    ValueObjectRef::AttachedHost => {
                        ctx.objects
                            .get(&ctx.source)
                            .and_then(|s| match s.attached_to {
                                Some(TargetRef::Object(host)) => Some(host),
                                _ => None,
                            })
                    }
                    ValueObjectRef::TriggerSubject
                    | ValueObjectRef::DyingSource
                    | ValueObjectRef::DyingCreature
                    | ValueObjectRef::EnteringPermanent
                    | ValueObjectRef::TriggeringSpell => ctx.trigger_subject,
                    _ => None,
                };
                let Some(id) = target_id else {
                    return 0.into();
                };
                if *combat_only {
                    if !ctx
                        .state
                        .combat_damage_dealt_to_player_this_turn
                        .contains(&id)
                    {
                        return 0.into();
                    }
                    if *to_opponent_only
                        && !ctx
                            .state
                            .damage_dealt_to_opponents_this_turn
                            .get(&id)
                            .is_some_and(|s| !s.is_empty())
                    {
                        return 0.into();
                    }
                    ctx.state
                        .damage_dealt_this_turn_by
                        .get(&id)
                        .cloned()
                        .filter(RulesInteger::is_positive)
                        .unwrap_or_else(|| 1.into())
                } else if *to_opponent_only {
                    match ctx.state.damage_dealt_to_opponents_this_turn.get(&id) {
                        Some(opps) if !opps.is_empty() => ctx
                            .state
                            .damage_dealt_this_turn_by
                            .get(&id)
                            .cloned()
                            .filter(RulesInteger::is_positive)
                            .unwrap_or_else(|| RulesInteger::from_usize(opps.len())),
                        _ => 0.into(),
                    }
                } else {
                    ctx.state
                        .damage_dealt_this_turn_by
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| 0.into())
                }
            }
            PlayerStatExpr::DamageReceivedThisTurn {
                subject,
                excess_only,
            } => {
                let target_id = match subject {
                    ValueObjectRef::AbilitySource | ValueObjectRef::TriggerSource => {
                        Some(ctx.source)
                    }
                    ValueObjectRef::AttachedHost => {
                        ctx.objects
                            .get(&ctx.source)
                            .and_then(|s| match s.attached_to {
                                Some(TargetRef::Object(host)) => Some(host),
                                _ => None,
                            })
                    }
                    ValueObjectRef::TriggerSubject
                    | ValueObjectRef::DyingSource
                    | ValueObjectRef::DyingCreature
                    | ValueObjectRef::EnteringPermanent
                    | ValueObjectRef::TriggeringSpell => ctx.trigger_subject,
                    _ => None,
                };
                let Some(id) = target_id else {
                    return 0.into();
                };
                if *excess_only {
                    ctx.state
                        .excess_damage_received_this_turn
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| 0.into())
                } else {
                    ctx.state
                        .object_damage_taken_this_turn
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| 0.into())
                }
            }
            PlayerStatExpr::ControlsGreatestStat {
                player,
                filter,
                stat,
            } => {
                let Some(seat) = resolve_world_player(ctx, *player) else {
                    return 0.into();
                };
                let mut best: Option<(RulesInteger, bool)> = None;
                for o in ctx.objects.values() {
                    if o.zone != ObjectZone::Battlefield
                        || !matches_world_object_filter(ctx, **filter, o)
                    {
                        continue;
                    }
                    let val = eval_world_object_stat(ctx, o, *stat);
                    let Some(val) = val else {
                        continue;
                    };
                    let ours = o.controller == Some(seat);
                    best = Some(match best {
                        None => (val, ours),
                        Some((cur_max, cur_ours)) => match val.cmp(&cur_max) {
                            std::cmp::Ordering::Greater => (val, ours),
                            std::cmp::Ordering::Equal => (cur_max, cur_ours || ours),
                            std::cmp::Ordering::Less => (cur_max, cur_ours),
                        },
                    });
                }
                i64::from(best.is_some_and(|(_, ours)| ours)).into()
            }
            PlayerStatExpr::PlayerHasMostLife { player, allow_tie } => {
                let Some(seat) = resolve_world_player(ctx, *player) else {
                    return 0.into();
                };
                if !ctx.participants.is_empty() && !ctx.participants.contains(&seat) {
                    return 0.into();
                }
                let Some(life) = ctx.life else {
                    return 0.into();
                };
                let Some(own_life) = life.get(seat) else {
                    return 0.into();
                };
                let is_most = ctx
                    .participants
                    .iter()
                    .copied()
                    .filter(|&other| other != seat)
                    .filter_map(|other| life.get(other))
                    .all(|other_life| {
                        if *allow_tie {
                            own_life >= other_life
                        } else {
                            own_life > other_life
                        }
                    });
                i64::from(is_most).into()
            }
            PlayerStatExpr::PlayerControlsMost {
                player,
                zone,
                filter,
                allow_tie,
            } => {
                let Some(seat) = resolve_world_player(ctx, *player) else {
                    return 0.into();
                };
                if !ctx.participants.is_empty() && !ctx.participants.contains(&seat) {
                    return 0.into();
                }
                let own = count_zone_for_seat(ctx, *zone, **filter, seat);
                let is_most = ctx
                    .participants
                    .iter()
                    .copied()
                    .filter(|&other| other != seat)
                    .all(|other| {
                        let other_count = count_zone_for_seat(ctx, *zone, **filter, other);
                        if *allow_tie {
                            own >= other_count
                        } else {
                            own > other_count
                        }
                    });
                i64::from(is_most).into()
            }
            PlayerStatExpr::IsInStep { step, player } => {
                let step_ok = ctx.step == Some(*step);
                let player_ok = player.is_none_or(|role| {
                    resolve_world_player(ctx, role)
                        .is_some_and(|seat| ctx.state.is_active_seat(ctx.active_player, seat))
                });
                i64::from(step_ok && player_ok).into()
            }
            PlayerStatExpr::IsInPhase { phase, player } => {
                use crate::program::PhaseCheck;
                use crate::turn::Step;
                let phase_ok = ctx.step.is_some_and(|step| match phase {
                    PhaseCheck::Beginning => {
                        matches!(step, Step::Untap | Step::Upkeep | Step::Draw)
                    }
                    PhaseCheck::Main => {
                        matches!(step, Step::PrecombatMain | Step::PostcombatMain)
                    }
                    PhaseCheck::Combat => matches!(
                        step,
                        Step::BeginningCombat
                            | Step::DeclareAttackers
                            | Step::DeclareBlockers
                            | Step::CombatDamage
                            | Step::EndCombat
                    ),
                    PhaseCheck::Ending => matches!(step, Step::End | Step::Cleanup),
                });
                let player_ok = player.is_none_or(|role| {
                    resolve_world_player(ctx, role)
                        .is_some_and(|seat| ctx.state.is_active_seat(ctx.active_player, seat))
                });
                i64::from(phase_ok && player_ok).into()
            }
            PlayerStatExpr::IsStartingPlayer(role) => {
                let is_starting = resolve_world_player(ctx, *role)
                    .zip(ctx.state.starting_player_seat)
                    .is_some_and(|(seat, start)| ctx.state.is_active_seat(start, seat));
                i64::from(is_starting).into()
            }
            PlayerStatExpr::DraftNotedMaxNumber { player, card_name } => {
                let n = resolve_world_player(ctx, *player).map_or(0, |seat| {
                    ctx.state.draft_notes.highest_noted_number(seat, card_name)
                });
                i64::from(n).into()
            }
            PlayerStatExpr::DraftRemovedCardCount { player, card_name } => {
                let n = resolve_world_player(ctx, *player).map_or(0, |seat| {
                    ctx.state
                        .draft_notes
                        .removed_from_draft_count(seat, card_name)
                });
                RulesInteger::from_usize(n)
            }
            PlayerStatExpr::DraftGuessedCorrectly { player, card_name } => {
                let ok = resolve_world_player(ctx, *player)
                    .is_some_and(|seat| ctx.state.draft_notes.guessed_correctly(seat, card_name));
                i64::from(ok).into()
            }
            PlayerStatExpr::DraftRemovedWithKeyword {
                player,
                card_name,
                keyword,
                creature_only,
            } => {
                let ok = resolve_world_player(ctx, *player).is_some_and(|seat| {
                    ctx.state.draft_notes.removed_from_draft_with_keyword(
                        seat,
                        card_name,
                        *keyword,
                        *creature_only,
                    )
                });
                i64::from(ok).into()
            }
            PlayerStatExpr::AllPoolCardsInLibraryOrCommand(role) => {
                let ok = resolve_world_player(ctx, *role).is_some_and(|seat| {
                    !ctx.state.draft_notes.pool_has_excluded_cards(seat)
                        && !ctx.objects.values().any(|o| {
                            o.zone == crate::object_identity::ObjectZone::OutsideTheGame(seat)
                        })
                });
                i64::from(ok).into()
            }
            PlayerStatExpr::PhysicalFlipTurnedOver => {
                let ok = ctx
                    .state
                    .last_physical_flip_turned_over
                    .get(&ctx.source)
                    .copied()
                    .unwrap_or(false);
                i64::from(ok).into()
            }
            PlayerStatExpr::CardsRevealedThisTurn(role) => {
                let count = resolve_world_player(ctx, *role)
                    .and_then(|seat| ctx.state.cards_revealed_this_turn.get(&seat).copied())
                    .unwrap_or(0);
                i64::from(count).into()
            }
            PlayerStatExpr::TappedPermanentThisTurn {
                player,
                nonland_only,
            } => {
                let tapped = resolve_world_player(ctx, *player).is_some_and(|seat| {
                    if *nonland_only {
                        ctx.state.tapped_nonland_this_turn.contains(&seat)
                    } else {
                        ctx.state.tapped_permanent_this_turn.contains(&seat)
                    }
                });
                i64::from(tapped).into()
            }
            PlayerStatExpr::SinglePlayerWonMostGamesToday => i64::from(
                eval_single_player_won_most_games_today(ctx.participants, ctx.state),
            )
            .into(),
            PlayerStatExpr::CurrentSeasonIs(season) => {
                i64::from(ctx.state.tabletop.current_season == Some(*season)).into()
            }
            PlayerStatExpr::CurrentHourTwelveHour => {
                i64::from(ctx.state.tabletop.current_hour_twelve.unwrap_or(12)).into()
            }
            PlayerStatExpr::DarkOutdoors => i64::from(ctx.state.tabletop.dark_outdoors).into(),
            PlayerStatExpr::TabletopPlayerFlag {
                player,
                flag,
                negated,
            } => {
                let ok = match player {
                    Some(rp) => resolve_world_player(ctx, *rp)
                        .is_some_and(|seat| eval_tabletop_flag(*flag, seat, ctx.state) ^ *negated),
                    None => ctx.participants.iter().any(|&seat| {
                        seat != ctx.controller
                            && (eval_tabletop_flag(*flag, seat, ctx.state) ^ *negated)
                    }),
                };
                i64::from(ok).into()
            }
            PlayerStatExpr::TabletopPlayerHeightComparison {
                player,
                other,
                taller,
            } => {
                let ok = resolve_world_player(ctx, *player).is_some_and(|seat| {
                    let other_seat = other.and_then(|o| resolve_world_player(ctx, o));
                    if other.is_some() && other_seat.is_none() {
                        return false;
                    }
                    eval_height_comparison(seat, other_seat, ctx.participants, *taller, ctx.state)
                });
                i64::from(ok).into()
            }
            PlayerStatExpr::TabletopCanSeePlayer { viewer, target } => {
                let ok = match (
                    resolve_world_player(ctx, *viewer),
                    resolve_world_player(ctx, *target),
                ) {
                    (Some(v), Some(t)) => ctx.state.tabletop.can_see_seat.contains(&(v, t)),
                    _ => false,
                };
                i64::from(ok).into()
            }
            PlayerStatExpr::TabletopPlayerCount { player, metric } => {
                let val = resolve_world_player(ctx, *player)
                    .map_or(0, |seat| eval_tabletop_metric(*metric, seat, ctx.state));
                val.into()
            }
            PlayerStatExpr::FoldsOnNamedPermanent(name) => {
                let total: u32 = ctx
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.current_names
                                .iter()
                                .any(|n| n.as_str().eq_ignore_ascii_case(name))
                    })
                    .map(|o| {
                        ctx.state
                            .permanent_fold_counts
                            .get(&o.object)
                            .copied()
                            .unwrap_or(0)
                    })
                    .sum();
                i64::from(total).into()
            }
            PlayerStatExpr::DeckChoiceSlotCount(slot) => {
                if let Some(chosen_expr) = ctx
                    .state
                    .ext
                    .deck_choice_slot_values
                    .get(&(ctx.controller, *slot))
                    && !matches!(
                        chosen_expr,
                        ValueExpr::PlayerStat(PlayerStatExpr::DeckChoiceSlotCount(_))
                    )
                {
                    eval_world_value_expr(ctx, chosen_expr)
                } else {
                    0.into()
                }
            }
            PlayerStatExpr::DieRollResultNotStoredOnSource => 0.into(),
            PlayerStatExpr::NotedLetterNotAlreadyNoted(_) => 0.into(),
            PlayerStatExpr::SharesManaValueWithUncrossedDigit => {
                let Some(digits) = ctx.state.chosen_digits.get(&ctx.source) else {
                    return 0.into();
                };
                let mv = ctx.trigger_subject.and_then(|tid| {
                    ctx.objects
                        .get(&tid)
                        .and_then(|obj| obj.defined.mana_value.to_usize())
                        .or_else(|| {
                            let cid = ctx.cards.get(tid)?.card_id()?;
                            let prog = ctx.programs.get(&cid)?;
                            let cost = match &prog.kind {
                                crate::program::ProgramKind::Spell(s) => Some(&s.cost),
                                crate::program::ProgramKind::Permanent(p) => {
                                    p.casting_cost.as_ref()
                                }
                            };
                            cost.map_or(Some(0), |c| c.total().to_usize())
                        })
                });
                let matched = mv.is_some_and(|v| {
                    v <= 9
                        && digits
                            .iter()
                            .any(|&(d, crossed)| !crossed && usize::from(d) == v)
                });
                i64::from(matched).into()
            }
            PlayerStatExpr::AllChosenDigitsCrossedOut { count } => {
                let all_crossed = ctx
                    .state
                    .chosen_digits
                    .get(&ctx.source)
                    .is_some_and(|digits| {
                        digits.len() >= *count as usize
                            && !digits.is_empty()
                            && digits.iter().all(|&(_, crossed)| crossed)
                    });
                i64::from(all_crossed).into()
            }
            PlayerStatExpr::TriggerSubjectCreatureTypeOnBuddyList => ctx
                .trigger_subject
                .and_then(|tid| ctx.objects.get(&tid))
                .map_or(0.into(), |obj| {
                    let on_list = obj.current_creature_subtypes.iter().any(|&ct| {
                        ctx.state
                            .ext
                            .buddy_list
                            .get(&ctx.controller)
                            .is_some_and(|set| set.contains(&ct))
                    });
                    i64::from(on_list).into()
                }),
            PlayerStatExpr::ObjectVisibleToOpponents => {
                i64::from(!ctx.state.ext.tabletop_hidden_objects.contains(&ctx.source)).into()
            }
            PlayerStatExpr::PlayerNameStartsWithSameLetterAsBound(_, _) => 0.into(),
            PlayerStatExpr::ObjectPrintingPredicate { subject, predicate } => {
                let obj_id = match subject {
                    ValueObjectRef::AbilitySource | ValueObjectRef::TriggerSource => {
                        Some(ctx.source)
                    }
                    ValueObjectRef::AttachedHost => {
                        ctx.objects
                            .get(&ctx.source)
                            .and_then(|s| match s.attached_to {
                                Some(TargetRef::Object(id)) => Some(id),
                                _ => None,
                            })
                    }
                    ValueObjectRef::TriggerSubject | ValueObjectRef::TriggeringSpell => {
                        ctx.trigger_subject
                    }
                    _ => None,
                };
                let ok = obj_id.is_some_and(|oid| {
                    eval_printing_predicate_on_object(
                        oid,
                        ctx.source,
                        ctx.controller,
                        predicate,
                        ctx.cards,
                        ctx.programs,
                        ctx.state,
                        ctx.objects,
                    )
                });
                i64::from(ok).into()
            }
            PlayerStatExpr::CountWatermarkAmongControlled { watermark } => {
                let target_wm = watermark
                    .as_deref()
                    .or_else(|| ctx.state.entry_chosen_text(ctx.source));
                let count = target_wm.map_or(0usize, |want| {
                    ctx.objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(ctx.controller)
                                && printing_metadata_for(o.object, ctx.cards, ctx.programs)
                                    .and_then(|m| m.watermark.as_deref())
                                    .is_some_and(|have| have.eq_ignore_ascii_case(want))
                        })
                        .count()
                });
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::ControlDistinctCreatureTypesFromList { player, subtypes } => {
                let count = resolve_world_player(ctx, *player).map_or(0usize, |seat| {
                    let mut seen_types: BTreeSet<CreatureTypeId> = BTreeSet::new();
                    let mut matching_creatures: usize = 0;
                    for obj in ctx.objects.values() {
                        if obj.zone == ObjectZone::Battlefield
                            && obj.controller == Some(seat)
                            && obj.current_types.contains(&CardType::Creature)
                        {
                            let mut matched = false;
                            for &st in subtypes {
                                if obj.current_creature_subtypes.contains(&st) {
                                    seen_types.insert(st);
                                    matched = true;
                                }
                            }
                            if matched {
                                matching_creatures += 1;
                            }
                        }
                    }
                    seen_types.len().min(matching_creatures)
                });
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::BoundObjectsOverlap(_, _) => 0.into(),
            PlayerStatExpr::StartingLibraryOverMinimum { player, excess } => {
                let over = resolve_world_player(ctx, *player).is_some_and(|seat| {
                    let lib = ctx
                        .state
                        .starting_library_sizes
                        .get(&seat)
                        .copied()
                        .unwrap_or(0);
                    lib >= ctx
                        .state
                        .minimum_deck_size
                        .saturating_add(usize::from(*excess))
                });
                i64::from(over).into()
            }
            PlayerStatExpr::HasLostGameThisMatch(role) => {
                let lost = resolve_world_player(ctx, *role).is_some_and(|seat| {
                    ctx.state.match_games_lost.get(&seat).copied().unwrap_or(0) > 0
                });
                i64::from(lost).into()
            }
            PlayerStatExpr::IsWayBehind(role) => {
                let behind = resolve_world_player(ctx, *role).is_some_and(|seat| {
                    ctx.state.way_behind_this_turn.contains(&seat)
                        || is_seat_currently_way_behind(
                            seat,
                            ctx.participants,
                            ctx.life,
                            ctx.objects,
                            ctx.cards,
                            &ctx.state.seat_teams,
                        )
                });
                i64::from(behind).into()
            }
            PlayerStatExpr::IsAfraidOf {
                player,
                source_player,
            } => {
                let afraid = resolve_world_player(ctx, *player)
                    .zip(resolve_world_player(ctx, *source_player))
                    .is_some_and(|(victim, scary)| {
                        !crate::variants::are_teammates(&ctx.state.seat_teams, victim, scary)
                            && ctx
                                .state
                                .players_afraid_of_this_turn
                                .contains(&(victim, scary))
                    });
                i64::from(afraid).into()
            }
            PlayerStatExpr::AttackedMatchingThisTurn { players, filter } => {
                let seats = resolve_world_affected_players(ctx, *players);
                let opp_vec: Vec<SeatId> = opponents().collect();
                let mut count = 0usize;
                for seat in seats {
                    if let Some(records) = ctx.state.attacked_records_this_turn.get(&seat) {
                        count += records
                            .iter()
                            .filter(|rec| {
                                matches_zone_move_record(
                                    **filter,
                                    rec,
                                    ctx.controller,
                                    &opp_vec,
                                    &ctx.state.seat_teams,
                                )
                            })
                            .count();
                    }
                }
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::ControlledDistinctCreaturePowers(role) => {
                let Some(seat) = resolve_world_player(ctx, *role) else {
                    return 0.into();
                };
                let powers: BTreeSet<RulesInteger> = ctx
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.controller == Some(seat)
                            && o.has_type(CardType::Creature)
                    })
                    .filter_map(|o| {
                        o.power_toughness
                            .as_ref()
                            .map(|pt| pt.derived.power.clone())
                    })
                    .collect();
                RulesInteger::from_usize(powers.len())
            }
            PlayerStatExpr::ControlledDistinctNames { player, filter } => {
                let Some(seat) = resolve_world_player(ctx, *player) else {
                    return 0.into();
                };
                let mut distinct_groups: Vec<&spellwake_contracts::names::ObjectNames> = Vec::new();
                for o in ctx.objects.values() {
                    if o.zone == ObjectZone::Battlefield
                        && o.controller == Some(seat)
                        && matches_world_object_filter(ctx, **filter, o)
                        && !distinct_groups
                            .iter()
                            .any(|prev| ctx.name_rules.shares_name(prev, &o.current_names))
                    {
                        distinct_groups.push(&o.current_names);
                    }
                }
                RulesInteger::from_usize(distinct_groups.len())
            }
            PlayerStatExpr::FilteredEnteredThisTurn { player, filter } => {
                let Some(seat) = resolve_world_player(ctx, *player) else {
                    return 0.into();
                };
                let count = ctx
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.controller == Some(seat)
                            && ctx.state.entered_objects_this_turn.contains(&o.object)
                            && matches_world_object_filter(ctx, **filter, o)
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::PlayersMatchingAnchorComparison {
                anchor,
                opponents_only,
                kind,
            } => {
                use crate::program::AnchorPlayerComparison;
                let Some(seat) = resolve_world_player(ctx, *anchor) else {
                    return 0.into();
                };
                let candidates: Vec<SeatId> = ctx
                    .participants
                    .iter()
                    .copied()
                    .filter(|&p| {
                        ctx.state
                            .seats_within_roi(ctx.participants, ctx.controller, p)
                            && (!*opponents_only
                                || ctx.state.is_opponent_of(ctx.participants, seat, p))
                    })
                    .collect();
                let count_bf_type = |who: SeatId, ct: CardType| -> usize {
                    ctx.objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(who)
                                && o.has_type(ct)
                        })
                        .count()
                };
                let count_hand = |who: SeatId| -> usize {
                    ctx.objects
                        .values()
                        .filter(|o| o.zone == ObjectZone::Hand(who))
                        .count()
                };
                let count = match kind {
                    AnchorPlayerComparison::MoreLands => {
                        let base = count_bf_type(seat, CardType::Land);
                        candidates
                            .into_iter()
                            .filter(|&p| count_bf_type(p, CardType::Land) > base)
                            .count()
                    }
                    AnchorPlayerComparison::AtLeastTwoMoreLands => {
                        let base = count_bf_type(seat, CardType::Land);
                        candidates
                            .into_iter()
                            .filter(|&p| count_bf_type(p, CardType::Land) >= base + 2)
                            .count()
                    }
                    AnchorPlayerComparison::MoreCreatures => {
                        let base = count_bf_type(seat, CardType::Creature);
                        candidates
                            .into_iter()
                            .filter(|&p| count_bf_type(p, CardType::Creature) > base)
                            .count()
                    }
                    AnchorPlayerComparison::FewerCreatures => {
                        let base = count_bf_type(seat, CardType::Creature);
                        candidates
                            .into_iter()
                            .filter(|&p| count_bf_type(p, CardType::Creature) < base)
                            .count()
                    }
                    AnchorPlayerComparison::MoreCardsInHand => {
                        let base = count_hand(seat);
                        candidates
                            .into_iter()
                            .filter(|&p| count_hand(p) > base)
                            .count()
                    }
                    AnchorPlayerComparison::BelowHalfStartingLife => {
                        let Some(life) = ctx.life else {
                            return 0.into();
                        };
                        candidates
                            .into_iter()
                            .filter(|&p| {
                                let Some(cur) = life.get(p) else {
                                    return false;
                                };
                                let Some(start) = life.starting_total(p) else {
                                    return false;
                                };
                                cur.times(&2.into()) < *start
                            })
                            .count()
                    }
                    AnchorPlayerComparison::AtMostHalfStartingLife => {
                        let Some(life) = ctx.life else {
                            return 0.into();
                        };
                        candidates
                            .into_iter()
                            .filter(|&p| {
                                let Some(cur) = life.get(p) else {
                                    return false;
                                };
                                let Some(start) = life.starting_total(p) else {
                                    return false;
                                };
                                cur.times(&2.into()) <= *start
                            })
                            .count()
                    }
                    AnchorPlayerComparison::DealtCombatDamageThisTurn => candidates
                        .into_iter()
                        .filter(|p| ctx.state.players_dealt_combat_damage_this_turn.contains(p))
                        .count(),
                    AnchorPlayerComparison::DrewAtLeastThisTurn(min_cards) => {
                        let min_v = u16::from(*min_cards);
                        candidates
                            .into_iter()
                            .filter(|p| {
                                ctx.state
                                    .cards_drawn_this_turn_counts
                                    .get(p)
                                    .copied()
                                    .unwrap_or(0)
                                    >= min_v
                            })
                            .count()
                    }
                    AnchorPlayerComparison::LandsEnteredAtLeastThisTurn(min_lands) => {
                        let min_v = u16::from(*min_lands);
                        candidates
                            .into_iter()
                            .filter(|p| {
                                ctx.state
                                    .lands_entered_this_turn
                                    .get(p)
                                    .copied()
                                    .unwrap_or(0)
                                    >= min_v
                            })
                            .count()
                    }
                    AnchorPlayerComparison::AttackedByAnchorThisCombat => {
                        let allowed: BTreeSet<SeatId> = candidates.into_iter().collect();
                        ctx.combat
                            .map(|c| {
                                c.attackers()
                                    .filter(|a| {
                                        a.has_live_attacked_recipient()
                                            && a.defending_planeswalker().is_none()
                                            && allowed.contains(&a.defender())
                                            && ctx
                                                .objects
                                                .get(&a.combatant().object())
                                                .is_some_and(|o| o.controller == Some(seat))
                                    })
                                    .map(crate::combat::AttackingCreature::defender)
                                    .collect::<BTreeSet<_>>()
                                    .len()
                            })
                            .unwrap_or(0)
                    }
                };
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::OpponentsWithMoreLandsThanController => {
                let my_lands = ctx
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.controller == Some(ctx.controller)
                            && o.has_type(CardType::Land)
                    })
                    .count();
                let count = opponents()
                    .filter(|&opp| {
                        let opp_lands = ctx
                            .objects
                            .values()
                            .filter(|o| {
                                o.zone == ObjectZone::Battlefield
                                    && o.controller == Some(opp)
                                    && o.has_type(CardType::Land)
                            })
                            .count();
                        opp_lands > my_lands
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::OpponentsDealtDamageThisTurn(role) => {
                let Some(seat) = resolve_world_player(ctx, *role) else {
                    return 0.into();
                };
                let count = ctx
                    .participants
                    .iter()
                    .copied()
                    .filter(|&p| ctx.state.is_opponent_of(ctx.participants, seat, p))
                    .filter(|opp| ctx.state.players_dealt_damage_this_turn.contains(opp))
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::OpponentsDrewAtLeastThisTurn(min_cards) => {
                let min_v = u16::from(*min_cards);
                let count = opponents()
                    .filter(|opp| {
                        ctx.state
                            .cards_drawn_this_turn_counts
                            .get(opp)
                            .copied()
                            .unwrap_or(0)
                            >= min_v
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::OpponentsLandsEnteredAtLeastThisTurn(min_lands) => {
                let min_v = u16::from(*min_lands);
                let count = opponents()
                    .filter(|opp| {
                        ctx.state
                            .lands_entered_this_turn
                            .get(opp)
                            .copied()
                            .unwrap_or(0)
                            >= min_v
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::FilteredCounterTotal { filter, kind } => {
                let mut total = RulesInteger::from(0);
                for (&id, obj) in ctx.objects {
                    if obj.zone == ObjectZone::Battlefield
                        && matches_world_object_filter(ctx, **filter, obj)
                    {
                        let c = match kind {
                            Some(k) => ctx.state.permanent_counter_count(id, *k),
                            None => ctx.state.total_permanent_counters(id),
                        };
                        total = total.plus(&c);
                    }
                }
                total
            }
            PlayerStatExpr::OpponentsWithFewerCreaturesThanController => {
                let my_creatures = ctx
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.controller == Some(ctx.controller)
                            && o.is_creature()
                    })
                    .count();
                let count = opponents()
                    .filter(|&opp| {
                        let opp_creatures = ctx
                            .objects
                            .values()
                            .filter(|o| {
                                o.zone == ObjectZone::Battlefield
                                    && o.controller == Some(opp)
                                    && o.is_creature()
                            })
                            .count();
                        opp_creatures < my_creatures
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::OpponentsWithMoreCardsInHandThanController => {
                let my_hand = ctx
                    .cards
                    .iter()
                    .filter(|c| c.zone() == ObjectZone::Hand(ctx.controller))
                    .count();
                let count = opponents()
                    .filter(|&opp| {
                        ctx.cards
                            .iter()
                            .filter(|c| c.zone() == ObjectZone::Hand(opp))
                            .count()
                            > my_hand
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::OpponentsDealtCombatDamageThisTurn => {
                let count = opponents()
                    .filter(|opp| {
                        ctx.state
                            .players_dealt_combat_damage_this_turn
                            .contains(opp)
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::PlayersBeingAttacked(players) => {
                let allowed: BTreeSet<SeatId> = resolve_world_affected_players(ctx, *players)
                    .into_iter()
                    .collect();
                let defenders: BTreeSet<SeatId> = ctx
                    .combat
                    .map(|c| {
                        c.attackers()
                            .filter(|a| {
                                a.defending_planeswalker().is_none()
                                    && allowed.contains(&a.defender())
                            })
                            .map(crate::combat::AttackingCreature::defender)
                            .collect()
                    })
                    .unwrap_or_default();
                RulesInteger::from_usize(defenders.len())
            }
            PlayerStatExpr::PlayersWithMoreLandsThanController => {
                let my_lands = ctx
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.controller == Some(ctx.controller)
                            && o.has_type(CardType::Land)
                    })
                    .count();
                let count = ctx
                    .participants
                    .iter()
                    .copied()
                    .filter(|&seat| {
                        ctx.state
                            .seats_within_roi(ctx.participants, ctx.controller, seat)
                    })
                    .filter(|&seat| {
                        let seat_lands = ctx
                            .objects
                            .values()
                            .filter(|o| {
                                o.zone == ObjectZone::Battlefield
                                    && o.controller == Some(seat)
                                    && o.has_type(CardType::Land)
                            })
                            .count();
                        seat_lands > my_lands
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::DistinctManaValuesMatching { zone, filter } => {
                let target_zones: Vec<ObjectZone> = match zone {
                    ValueZone::Battlefield => vec![ObjectZone::Battlefield],
                    ValueZone::Graveyard(rp) => resolve_world_player(ctx, *rp)
                        .map(|s| vec![ObjectZone::Graveyard(s)])
                        .unwrap_or_default(),
                    ValueZone::Hand(rp) => resolve_world_player(ctx, *rp)
                        .map(|s| vec![ObjectZone::Hand(s)])
                        .unwrap_or_default(),
                    ValueZone::Library(rp) => resolve_world_player(ctx, *rp)
                        .map(|s| vec![ObjectZone::Library(s)])
                        .unwrap_or_default(),
                    ValueZone::AllGraveyards => ctx
                        .participants
                        .iter()
                        .copied()
                        .map(ObjectZone::Graveyard)
                        .collect(),
                    ValueZone::AllHands => ctx
                        .participants
                        .iter()
                        .copied()
                        .map(ObjectZone::Hand)
                        .collect(),
                    ValueZone::OpponentsHands => opponents().map(ObjectZone::Hand).collect(),
                    ValueZone::OpponentsGraveyards => {
                        opponents().map(ObjectZone::Graveyard).collect()
                    }
                    ValueZone::Exile(_) | ValueZone::LinkedExile => vec![ObjectZone::Exile],
                    ValueZone::Stack => vec![ObjectZone::Stack],
                    ValueZone::Command(_) => vec![ObjectZone::Command],
                    ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                        Vec::new()
                    }
                };
                let owner_filter = match zone {
                    ValueZone::Exile(Some(rp)) | ValueZone::Command(Some(rp)) => {
                        resolve_world_player(ctx, *rp)
                    }
                    _ => None,
                };
                let linked_only = matches!(zone, ValueZone::LinkedExile);
                let mut distinct: BTreeSet<RulesInteger> = BTreeSet::new();
                for o in ctx.objects.values() {
                    if !target_zones.contains(&o.zone) {
                        continue;
                    }
                    if let Some(req_owner) = owner_filter
                        && o.owner != req_owner
                    {
                        continue;
                    }
                    if linked_only
                        && !ctx
                            .state
                            .linked_exiles
                            .get(&ctx.source)
                            .is_some_and(|ids| ids.contains(&o.object))
                    {
                        continue;
                    }
                    if !matches_world_object_filter(ctx, **filter, o) {
                        continue;
                    }
                    if let Some(mv) = object_mana_value(ctx, o) {
                        distinct.insert(mv);
                    }
                }
                RulesInteger::from_usize(distinct.len())
            }
            PlayerStatExpr::DistinctCardTypesMatching { zone, filter } => {
                let target_zones: Vec<ObjectZone> = match zone {
                    ValueZone::Battlefield => vec![ObjectZone::Battlefield],
                    ValueZone::Graveyard(rp) => resolve_world_player(ctx, *rp)
                        .map(|s| vec![ObjectZone::Graveyard(s)])
                        .unwrap_or_default(),
                    ValueZone::Hand(rp) => resolve_world_player(ctx, *rp)
                        .map(|s| vec![ObjectZone::Hand(s)])
                        .unwrap_or_default(),
                    ValueZone::Library(rp) => resolve_world_player(ctx, *rp)
                        .map(|s| vec![ObjectZone::Library(s)])
                        .unwrap_or_default(),
                    ValueZone::AllGraveyards => ctx
                        .participants
                        .iter()
                        .copied()
                        .map(ObjectZone::Graveyard)
                        .collect(),
                    ValueZone::AllHands => ctx
                        .participants
                        .iter()
                        .copied()
                        .map(ObjectZone::Hand)
                        .collect(),
                    ValueZone::OpponentsHands => opponents().map(ObjectZone::Hand).collect(),
                    ValueZone::OpponentsGraveyards => {
                        opponents().map(ObjectZone::Graveyard).collect()
                    }
                    ValueZone::Exile(_) | ValueZone::LinkedExile => vec![ObjectZone::Exile],
                    ValueZone::Stack => vec![ObjectZone::Stack],
                    ValueZone::Command(_) => vec![ObjectZone::Command],
                    ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                        Vec::new()
                    }
                };
                let owner_filter = match zone {
                    ValueZone::Exile(Some(rp)) | ValueZone::Command(Some(rp)) => {
                        resolve_world_player(ctx, *rp)
                    }
                    _ => None,
                };
                let linked_only = matches!(zone, ValueZone::LinkedExile);
                let mut distinct: BTreeSet<CardType> = BTreeSet::new();
                for o in ctx.objects.values() {
                    if !target_zones.contains(&o.zone) {
                        continue;
                    }
                    if let Some(req_owner) = owner_filter
                        && o.owner != req_owner
                    {
                        continue;
                    }
                    if linked_only
                        && !(ctx
                            .state
                            .linked_exiles
                            .get(&ctx.source)
                            .is_some_and(|ids| ids.contains(&o.object))
                            || ctx
                                .state
                                .imprinted_cards
                                .get(&ctx.source)
                                .is_some_and(|ids| ids.contains(&o.object))
                            || ctx
                                .state
                                .ability_donors_in_exile
                                .get(&ctx.source)
                                .is_some_and(|ids| ids.contains(&o.object)))
                    {
                        continue;
                    }
                    if !matches_world_object_filter(ctx, **filter, o) {
                        continue;
                    }
                    distinct.extend(o.current_types.iter().copied());
                }
                RulesInteger::from_usize(distinct.len())
            }
            PlayerStatExpr::OpponentsAttackedThisCombat => {
                let opp_set: BTreeSet<SeatId> = opponents().collect();
                let defenders: BTreeSet<SeatId> = ctx
                    .combat
                    .map(|c| {
                        c.attackers()
                            .filter(|a| {
                                a.defending_planeswalker().is_none()
                                    && opp_set.contains(&a.defender())
                                    && ctx
                                        .objects
                                        .get(&a.combatant().object())
                                        .is_some_and(|o| o.controller == Some(ctx.controller))
                            })
                            .map(crate::combat::AttackingCreature::defender)
                            .collect()
                    })
                    .unwrap_or_default();
                RulesInteger::from_usize(defenders.len())
            }
            PlayerStatExpr::PlayersAtMostHalfStartingLife => {
                let Some(life) = ctx.life else {
                    return 0.into();
                };
                RulesInteger::from_usize(
                    ctx.participants
                        .iter()
                        .filter(|&&seat| {
                            life.get(seat)
                                .zip(life.starting_total(seat))
                                .is_some_and(|(cur, start)| cur.times(&2.into()) <= *start)
                        })
                        .count(),
                )
            }
            PlayerStatExpr::OpponentsBelowHalfStartingLife => {
                let Some(life) = ctx.life else {
                    return 0.into();
                };
                let count = opponents()
                    .filter(|&opp| {
                        let Some(cur) = life.get(opp) else {
                            return false;
                        };
                        let Some(start) = life.starting_total(opp) else {
                            return false;
                        };
                        cur.times(&2.into()) < *start
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::PlayersWithAtLeastTwoMoreLandsThanController => {
                let my_lands = ctx
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.controller == Some(ctx.controller)
                            && o.has_type(CardType::Land)
                    })
                    .count();
                let count = ctx
                    .participants
                    .iter()
                    .copied()
                    .filter(|&seat| {
                        ctx.state
                            .seats_within_roi(ctx.participants, ctx.controller, seat)
                    })
                    .filter(|&seat| {
                        let seat_lands = ctx
                            .objects
                            .values()
                            .filter(|o| {
                                o.zone == ObjectZone::Battlefield
                                    && o.controller == Some(seat)
                                    && o.has_type(CardType::Land)
                            })
                            .count();
                        seat_lands >= my_lands + 2
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::OpponentsWithMoreCreaturesThanController => {
                let my_creatures = ctx
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.controller == Some(ctx.controller)
                            && o.has_type(CardType::Creature)
                    })
                    .count();
                let count = opponents()
                    .filter(|&opp| {
                        let opp_creatures = ctx
                            .objects
                            .values()
                            .filter(|o| {
                                o.zone == ObjectZone::Battlefield
                                    && o.controller == Some(opp)
                                    && o.has_type(CardType::Creature)
                            })
                            .count();
                        opp_creatures > my_creatures
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            PlayerStatExpr::PlayerCounterTotal { players, kind } => {
                let seat_count = |seat: SeatId| match kind {
                    Some(CounterKind::Experience) => ctx
                        .state
                        .experience
                        .get(&seat)
                        .cloned()
                        .unwrap_or_else(|| 0.into()),
                    Some(k) => ctx
                        .state
                        .player_counters
                        .get(k)
                        .and_then(|m| m.get(&seat))
                        .cloned()
                        .unwrap_or_else(|| 0.into()),
                    None => {
                        let mut sum = ctx
                            .state
                            .experience
                            .get(&seat)
                            .cloned()
                            .unwrap_or_else(|| 0.into());
                        for (ck, m) in &ctx.state.player_counters {
                            if *ck == CounterKind::Experience {
                                continue;
                            }
                            if let Some(v) = m.get(&seat) {
                                sum = sum.plus(v);
                            }
                        }
                        sum
                    }
                };
                let mut total = RulesInteger::from(0);
                for seat in resolve_world_affected_players(ctx, *players) {
                    total = total.plus(&seat_count(seat));
                }
                total
            }
        },
    }
}

// Wired by evaluation.rs during parent integration.
#[allow(dead_code)]
pub(crate) fn selector_matches_enchanted_by_controller_aura(
    id: ObjectId,
    controller: SeatId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    battlefield: &BTreeSet<ObjectId>,
) -> bool {
    battlefield
        .iter()
        .filter_map(|aid| objects.get(aid))
        .any(|aura| {
            aura.attached_to == Some(TargetRef::Object(id))
                && aura.controller == Some(controller)
                && aura.has_type(CardType::Enchantment)
                && matches!(
                    aura.attachment_kind,
                    Some(crate::attachment::AttachmentKind::Aura(_))
                )
        })
}

// Wired by evaluation.rs during parent integration.
#[allow(dead_code)]
pub(crate) fn selector_matches_chosen_card_name(
    source: ObjectId,
    object: &ObjectCharacteristics,
    name_rules: &NameRules,
    state: Option<&CharacteristicState>,
) -> bool {
    state
        .and_then(|st| st.named_cards.get(&source))
        .and_then(|name| spellwake_contracts::names::EnglishCardName::new(name.clone()).ok())
        .is_some_and(|card_name| name_rules.has_name(&object.current_names, &card_name))
}

// Wired by evaluation.rs during parent integration.
#[allow(dead_code)]
pub(crate) fn selector_matches_attacking_chosen_player(
    id: ObjectId,
    source: ObjectId,
    combat: Option<&CombatState>,
    state: Option<&CharacteristicState>,
) -> bool {
    combat.is_some_and(|c| {
        c.attacker(id).is_some_and(|a| {
            a.defending_planeswalker().is_none()
                && state
                    .and_then(|st| st.entry_player_choices.get(&source).copied())
                    .is_some_and(|chosen| a.defender() == chosen)
        })
    })
}

// Wired by evaluation.rs during parent integration.
#[allow(dead_code)]
pub(crate) fn apply_granted_static_to_object(
    object: &mut ObjectCharacteristics,
    ability: &super::StaticContinuousAbility,
) -> super::StaticAbilityId {
    let seq = u64::try_from(object.printed_text.additional_battlefield_abilities.len())
        .unwrap_or(u64::MAX - 1)
        .saturating_add(1);
    let gid = super::StaticAbilityId(super::GRANTED_STATIC_ID_FLAG | seq);
    object
        .printed_text
        .additional_battlefield_abilities
        .push(ability.clone().with_component_id(gid));
    object.abilities.additional_battlefield_abilities.push(gid);
    gid
}

// Wired by evaluation.rs during parent integration.
#[allow(dead_code)]
pub(crate) fn apply_granted_zone_replacement_to_object(
    object: &mut ObjectCharacteristics,
    replacement: &crate::program::ZoneReplacementAbility,
    extra: Option<&crate::program::ZoneReplacementExtra>,
) -> crate::program::ZoneReplacementAbilityId {
    let seq = u64::try_from(object.printed_text.zone_replacements.len())
        .unwrap_or(u64::MAX - 1)
        .saturating_add(1);
    let gid =
        crate::program::ZoneReplacementAbilityId(super::GRANTED_ZONE_REPLACEMENT_ID_FLAG | seq);
    let mut granted = replacement.clone();
    granted.id = gid;
    object.printed_text.zone_replacements.push(granted);
    if let Some(extra) = extra {
        object
            .printed_text
            .zone_replacement_extras
            .insert(gid, extra.clone());
    }
    object.abilities.zone_replacements.push(gid);
    gid
}

pub(crate) fn is_granted_static_id(id: super::StaticAbilityId) -> bool {
    (id.0 & super::GRANTED_STATIC_ID_FLAG) != 0
}

/// Returns true if `candidate` is in a graveyard and has a `GraveyardCountAsNamed` static ability
/// allowing effects from `source_spell` (currently on the stack) to count it as `exact`.
pub(crate) fn graveyard_card_counts_as_named(
    candidate: &ObjectCharacteristics,
    exact: crate::program::ExactNameKey,
    source_spell: Option<&ObjectCharacteristics>,
    name_rules: &NameRules,
) -> bool {
    if !matches!(candidate.zone, ObjectZone::Graveyard(_)) {
        return false;
    }
    let Some(spell) = source_spell.filter(|o| o.zone == ObjectZone::Stack) else {
        return false;
    };
    candidate
        .printed_text
        .continuous
        .as_deref()
        .into_iter()
        .chain(&candidate.printed_text.additional_battlefield_abilities)
        .any(|ab| {
            let super::StaticContinuousAbility::GraveyardCountAsNamed {
                spell_name,
                count_as,
                ..
            } = ab
            else {
                return false;
            };
            exact.as_str().eq_ignore_ascii_case(count_as.as_str())
                && crate::program::ExactNameKey::from_name(spell_name.as_str())
                    .is_some_and(|key| key.matches_with_rules(&spell.current_names, name_rules))
        })
}

// Wired by static_rules.rs during parent integration.
#[allow(dead_code)]
pub(crate) fn validate_granted_static_ability(
    ability: &super::StaticContinuousAbility,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
) -> Result<(), super::CharacteristicDefinitionError> {
    match ability {
        super::StaticContinuousAbility::CharacteristicDefining { .. }
        | super::StaticContinuousAbility::CommandZoneActive { .. }
        | super::StaticContinuousAbility::PregameRule { .. }
        | super::StaticContinuousAbility::SupplementalRule { .. }
        | super::StaticContinuousAbility::Companion { .. }
        | super::StaticContinuousAbility::CommanderDeckRule { .. }
        | super::StaticContinuousAbility::DeckMaxCopies { .. }
        | super::StaticContinuousAbility::AlternativePowerCost { .. }
        | super::StaticContinuousAbility::PayLifeAsManaAbility { .. }
        | super::StaticContinuousAbility::DynamicCardCopy { .. }
        | super::StaticContinuousAbility::GraveyardCountAsNamed { .. } => {
            return Err(super::CharacteristicDefinitionError::UnsupportedTypeOperation);
        }
        super::StaticContinuousAbility::Battlefield { parts, .. } => {
            if parts.0.is_empty()
                || parts.0.iter().any(|part| {
                    if part.bucket() < super::CharacteristicBucket::Abilities {
                        return true;
                    }
                    if let super::StaticPart::GrantStatic(nested) = part {
                        // Allow bounded nested GrantStatic (e.g. Kaldheim Runes enchanting an Equipment),
                        // disallowing 3+ levels of GrantStatic nesting.
                        return match nested.as_ref() {
                            super::StaticContinuousAbility::Battlefield {
                                parts: inner_parts,
                                ..
                            } => {
                                inner_parts.0.is_empty()
                                    || inner_parts.0.iter().any(|ip| {
                                        ip.bucket() < super::CharacteristicBucket::Abilities
                                            || matches!(ip, super::StaticPart::GrantStatic(_))
                                    })
                            }
                            _ => true,
                        };
                    }
                    false
                })
            {
                return Err(super::CharacteristicDefinitionError::UnsupportedTypeOperation);
            }
        }
        super::StaticContinuousAbility::CostModifier { .. }
        | super::StaticContinuousAbility::CastPermission { .. }
        | super::StaticContinuousAbility::DrawRule { .. }
        | super::StaticContinuousAbility::DamageRule { .. }
        | super::StaticContinuousAbility::UntapRule { .. }
        | super::StaticContinuousAbility::Restriction { .. }
        | super::StaticContinuousAbility::Modifier { .. }
        | super::StaticContinuousAbility::EventReplacement { .. }
        | super::StaticContinuousAbility::ManaReplacement { .. }
        | super::StaticContinuousAbility::ZoneEntryProhibition { .. }
        | super::StaticContinuousAbility::PlayerKeywordGrant { .. }
        | super::StaticContinuousAbility::ControlChangeProhibition { .. }
        | super::StaticContinuousAbility::IgnoreOpponentsPlayerHexproof { .. }
        | super::StaticContinuousAbility::ManaSpendConversion { .. }
        | super::StaticContinuousAbility::IgnorableStatic { .. }
        | super::StaticContinuousAbility::AsBecomesAttachedChoice { .. }
        | super::StaticContinuousAbility::AdditionalVotes { .. }
        | super::StaticContinuousAbility::CountersRemainOnZoneChange { .. }
        | super::StaticContinuousAbility::CostSacrificeRestriction { .. }
        | super::StaticContinuousAbility::CastTargetRestriction { .. }
        | super::StaticContinuousAbility::CombatTargetRule { .. }
        | super::StaticContinuousAbility::FlexibleCombatDamage { .. }
        | super::StaticContinuousAbility::MustTargetFilter { .. }
        | super::StaticContinuousAbility::OpponentEffectProhibition { .. }
        | super::StaticContinuousAbility::AsYouCascade { .. } => {}
    }
    ability.validate(vocabulary)
}

pub(crate) fn can_eval_in_characteristics_prune(condition: &ResolutionCondition) -> bool {
    expr_can_eval_in_prune(&condition.left) && expr_can_eval_in_prune(&condition.right)
}

fn expr_can_eval_in_prune(expr: &ValueExpr) -> bool {
    let player_ok = |p: ResolvingPlayer| {
        !matches!(
            p,
            ResolvingPlayer::ActivePlayer | ResolvingPlayer::DefendingPlayer
        )
    };
    match expr {
        ValueExpr::Literal(_)
        | ValueExpr::OpponentsCount
        | ValueExpr::PartyCount(_)
        | ValueExpr::CountOtherSharingSourceSubtype => true,
        ValueExpr::DomainCount(player) => player_ok(*player),
        ValueExpr::Devotion(_)
        | ValueExpr::DevotionToChosenColor
        | ValueExpr::CommanderStat { .. }
        | ValueExpr::CountAttackingController
        | ValueExpr::DistinctManaValuesInGraveyard(_) => false,
        ValueExpr::Scale { expr, .. } | ValueExpr::UnaryMath { expr, .. } => {
            expr_can_eval_in_prune(expr)
        }
        ValueExpr::Add(a, b) | ValueExpr::Sub(a, b) | ValueExpr::Mul(a, b) => {
            expr_can_eval_in_prune(a) && expr_can_eval_in_prune(b)
        }
        ValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            expr_can_eval_in_prune(left)
                && expr_can_eval_in_prune(right)
                && expr_can_eval_in_prune(then_value)
                && expr_can_eval_in_prune(else_value)
        }
        ValueExpr::Count {
            filter,
            controller_scope,
            ..
        } => controller_scope.is_none_or(player_ok) && !filter_uses_unavailable_prune_state(filter),
        ValueExpr::OpponentMaxCount { filter, .. }
        | ValueExpr::OpponentMinCount { filter, .. }
        | ValueExpr::AnyPlayerMaxCount { filter, .. }
        | ValueExpr::DistinctColors { filter }
        | ValueExpr::StickerStatTotal { filter, .. }
        | ValueExpr::ObjectMatches { filter, .. } => !filter_uses_unavailable_prune_state(filter),
        ValueExpr::Aggregate { filter, stat, .. }
        | ValueExpr::ZoneAggregate { filter, stat, .. } => {
            *stat != ObjectStatKind::ManaValue && !filter_uses_unavailable_prune_state(filter)
        }
        ValueExpr::ObjectStat { stat, .. } => *stat != ObjectStatKind::ManaValue,
        ValueExpr::CounterCount { .. } | ValueExpr::AttachedCount(_) => true,
        ValueExpr::SourceState(kind) => !matches!(
            kind,
            SourceStateExpr::AttackedOrBlockedThisCombat | SourceStateExpr::AttackingAlone
        ),
        ValueExpr::PlayerStat(stat) => match stat {
            PlayerStatExpr::PlayerLife(_)
            | PlayerStatExpr::CrimesCommittedThisTurn(_)
            | PlayerStatExpr::LandsCanProduceColor { .. }
            | PlayerStatExpr::PlayerHasMostLife { .. }
            | PlayerStatExpr::PlayersAtMostHalfStartingLife
            | PlayerStatExpr::OpponentsBelowHalfStartingLife
            | PlayerStatExpr::PlayersBeingAttacked(_)
            | PlayerStatExpr::OpponentsAttackedThisCombat
            | PlayerStatExpr::PlayerIsActivePlayer(_)
            | PlayerStatExpr::LastCoinFlipOutcome(_)
            | PlayerStatExpr::DiscardedSharedCardTypeWithController(_)
            | PlayerStatExpr::AttackedBySourceLastCombat(_)
            | PlayerStatExpr::IsInStep { .. }
            | PlayerStatExpr::IsInPhase { .. }
            | PlayerStatExpr::IsStartingPlayer(_)
            | PlayerStatExpr::DraftNotedMaxNumber { .. }
            | PlayerStatExpr::DraftRemovedCardCount { .. }
            | PlayerStatExpr::DraftGuessedCorrectly { .. }
            | PlayerStatExpr::DraftRemovedWithKeyword { .. }
            | PlayerStatExpr::AllPoolCardsInLibraryOrCommand(_)
            | PlayerStatExpr::PhysicalFlipTurnedOver
            | PlayerStatExpr::CardsRevealedThisTurn(_)
            | PlayerStatExpr::TappedPermanentThisTurn { .. }
            | PlayerStatExpr::SinglePlayerWonMostGamesToday
            | PlayerStatExpr::CurrentSeasonIs(_)
            | PlayerStatExpr::CurrentHourTwelveHour
            | PlayerStatExpr::DarkOutdoors
            | PlayerStatExpr::TabletopPlayerFlag { .. }
            | PlayerStatExpr::TabletopPlayerHeightComparison { .. }
            | PlayerStatExpr::TabletopCanSeePlayer { .. }
            | PlayerStatExpr::TabletopPlayerCount { .. }
            | PlayerStatExpr::FoldsOnNamedPermanent(_)
            | PlayerStatExpr::DeckChoiceSlotCount(_)
            | PlayerStatExpr::DieRollResultNotStoredOnSource
            | PlayerStatExpr::NotedLetterNotAlreadyNoted(_)
            | PlayerStatExpr::SharesManaValueWithUncrossedDigit
            | PlayerStatExpr::AllChosenDigitsCrossedOut { .. }
            | PlayerStatExpr::TriggerSubjectCreatureTypeOnBuddyList
            | PlayerStatExpr::ObjectVisibleToOpponents
            | PlayerStatExpr::PlayerNameStartsWithSameLetterAsBound(_, _)
            | PlayerStatExpr::ObjectPrintingPredicate { .. }
            | PlayerStatExpr::CountWatermarkAmongControlled { .. }
            | PlayerStatExpr::ControlDistinctCreatureTypesFromList { .. }
            | PlayerStatExpr::BoundObjectsOverlap(_, _)
            | PlayerStatExpr::StartingLibraryOverMinimum { .. }
            | PlayerStatExpr::HasLostGameThisMatch(_)
            | PlayerStatExpr::IsWayBehind(_)
            | PlayerStatExpr::IsAfraidOf { .. }
            | PlayerStatExpr::DistinctManaValuesMatching { .. } => false,
            PlayerStatExpr::FilteredCounterTotal { filter: f, .. }
            | PlayerStatExpr::DistinctCardTypesMatching { filter: f, .. }
            | PlayerStatExpr::SpellsCastMatchingThisTurn { filter: f, .. }
            | PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn { filter: f, .. }
            | PlayerStatExpr::GraveyardArrivalsMatchingThisTurn { filter: f, .. }
            | PlayerStatExpr::SacrificedMatchingThisTurn { filter: f, .. }
            | PlayerStatExpr::AttackedMatchingThisTurn { filter: f, .. }
            | PlayerStatExpr::ControlledDistinctNames { filter: f, .. }
            | PlayerStatExpr::FilteredEnteredThisTurn { filter: f, .. }
            | PlayerStatExpr::ControlsGreatestStat { filter: f, .. }
            | PlayerStatExpr::PlayerControlsMost { filter: f, .. } => {
                !filter_uses_unavailable_prune_state(f)
            }
            PlayerStatExpr::PlayersMatchingAnchorComparison { anchor, kind, .. } => {
                player_ok(*anchor)
                    && !matches!(
                        kind,
                        crate::program::AnchorPlayerComparison::BelowHalfStartingLife
                            | crate::program::AnchorPlayerComparison::AtMostHalfStartingLife
                            | crate::program::AnchorPlayerComparison::AttackedByAnchorThisCombat
                    )
            }
            PlayerStatExpr::PlayerHandSize(p)
            | PlayerStatExpr::PlayerLibrarySize(p)
            | PlayerStatExpr::PlayerGraveyardSize(p)
            | PlayerStatExpr::LandsEnteredThisTurn(p)
            | PlayerStatExpr::ActivatedGraveyardAbilityThisTurn(p)
            | PlayerStatExpr::PlayerLifeLostLastTurn(p)
            | PlayerStatExpr::CardsDrawnLastTurn(p)
            | PlayerStatExpr::CastSpellSinceControllerLastTurnEnded(p)
            | PlayerStatExpr::PlaneswalkedToSourceThisTurn(p)
            | PlayerStatExpr::ControlledDistinctCreaturePowers(p)
            | PlayerStatExpr::PlayerCardsDrawnThisTurn(p)
            | PlayerStatExpr::CommanderCastCount(p) => player_ok(*p),
            _ => true,
        },
        _ => false,
    }
}

fn filter_uses_unavailable_prune_state(filter: &ObjectFilter) -> bool {
    filter.any_clause(|clause| {
        !matches!(clause.combat, CombatFilter::Any)
            || !matches!(clause.mana_value, ManaValueFilter::Any)
            || matches!(
                clause.power,
                PowerFilter::CompareAnchor {
                    anchor: DynamicStatAnchor::ControllerLife | DynamicStatAnchor::SourceManaValue,
                    ..
                }
            )
            || matches!(
                clause.toughness,
                ToughnessFilter::CompareAnchor {
                    anchor: DynamicStatAnchor::ControllerLife | DynamicStatAnchor::SourceManaValue,
                    ..
                }
            )
            || clause.flags.contains(ObjectFilterFlags::DOUBLE_FACED)
            || clause.flags.contains(ObjectFilterFlags::ATTACKING_ALONE)
            || clause.flags.contains(ObjectFilterFlags::BLOCKING_ALONE)
            || clause
                .flags
                .contains(ObjectFilterFlags::ATTACKED_THIS_COMBAT)
            || clause
                .flags
                .contains(ObjectFilterFlags::BLOCKED_BY_ONLY_SELF)
            || clause
                .flags
                .contains(ObjectFilterFlags::GREATEST_MANA_VALUE)
            || clause.flags.contains(ObjectFilterFlags::LEAST_MANA_VALUE)
            || clause.flags.contains(ObjectFilterFlags::EVEN_MANA_VALUE)
            || clause.flags.contains(ObjectFilterFlags::ODD_MANA_VALUE)
            || clause.flags.contains(ObjectFilterFlags::HAS_X_IN_COST)
            || clause
                .flags
                .contains(ObjectFilterFlags::COLOR_NOT_IN_COMMANDER_IDENTITY)
    })
}

/// Evaluate all orthogonal [`ObjectFilterFlags`] bits for [`super::PermanentSelector::extra_flags`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn matches_selector_extra_flags(
    flags: ObjectFilterFlags,
    id: ObjectId,
    p: &ObjectCharacteristics,
    source: ObjectId,
    controller: SeatId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    battlefield: &BTreeSet<ObjectId>,
    name_rules: &NameRules,
    combat: Option<&CombatState>,
    state: Option<&CharacteristicState>,
    cards: Option<&GameObjects>,
) -> bool {
    if flags.is_empty() {
        return true;
    }
    if !p.matches_non_static_keyword_flags(flags) {
        return false;
    }
    if flags.contains(ObjectFilterFlags::NON_AURA)
        && matches!(
            p.attachment_kind,
            Some(crate::attachment::AttachmentKind::Aura(_))
        )
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::NON_SAGA)
        && p.current_enchantment_subtypes
            .contains(&crate::program::EnchantmentSubtype::Saga)
    {
        return false;
    }
    let is_historic = p.has_type(CardType::Artifact)
        || p.current_supertypes
            .contains(&crate::program::Supertype::Legendary)
        || p.current_enchantment_subtypes
            .contains(&crate::program::EnchantmentSubtype::Saga);
    if flags.contains(ObjectFilterFlags::HISTORIC) && !is_historic {
        return false;
    }
    if flags.contains(ObjectFilterFlags::NON_HISTORIC) && is_historic {
        return false;
    }
    if flags.contains(ObjectFilterFlags::WITHOUT_COUNTERS) && p.has_any_counter {
        return false;
    }
    if flags.contains(ObjectFilterFlags::WITH_ANY_COUNTER) && !p.has_any_counter {
        return false;
    }
    if flags.contains(ObjectFilterFlags::WITH_PLUS_ONE_COUNTER) && !p.has_plus_one_counter {
        return false;
    }
    if flags.contains(ObjectFilterFlags::WITH_MINUS_ONE_COUNTER) && !p.has_minus_one_counter {
        return false;
    }
    if flags.contains(ObjectFilterFlags::HAS_MANA_ABILITY) && !object_has_mana_ability(p) {
        return false;
    }
    let is_equipped = battlefield
        .iter()
        .filter_map(|aid| objects.get(aid))
        .any(|att| {
            att.attached_to == Some(TargetRef::Object(id))
                && att.has_type(CardType::Artifact)
                && att
                    .current_artifact_subtypes
                    .contains(&crate::program::ArtifactSubtype::Equipment)
        });
    let is_enchanted = battlefield
        .iter()
        .filter_map(|aid| objects.get(aid))
        .any(|att| {
            att.attached_to == Some(TargetRef::Object(id)) && att.has_type(CardType::Enchantment)
        });
    if flags.contains(ObjectFilterFlags::EQUIPPED) && !is_equipped {
        return false;
    }
    if flags.contains(ObjectFilterFlags::NOT_EQUIPPED) && is_equipped {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ENCHANTED) && !is_enchanted {
        return false;
    }
    if flags.contains(ObjectFilterFlags::NOT_ENCHANTED) && is_enchanted {
        return false;
    }
    if flags.contains(ObjectFilterFlags::MODIFIED) {
        let modified = p.has_any_counter
            || is_equipped
            || battlefield
                .iter()
                .filter_map(|aid| objects.get(aid))
                .any(|att| {
                    att.attached_to == Some(TargetRef::Object(id))
                        && att.has_type(CardType::Enchantment)
                        && matches!(
                            att.attachment_kind,
                            Some(crate::attachment::AttachmentKind::Aura(_))
                        )
                        && p.controller.is_some()
                        && att.controller == p.controller
                });
        if !modified {
            return false;
        }
    }
    if flags.contains(ObjectFilterFlags::DEALT_DAMAGE_THIS_TURN) && !p.dealt_damage_this_turn {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ATTACKED_THIS_TURN) && !p.attacked_this_turn {
        return false;
    }
    if flags.contains(ObjectFilterFlags::DID_NOT_ATTACK_THIS_TURN) && p.attacked_this_turn {
        return false;
    }
    if flags.contains(ObjectFilterFlags::BLOCKED_THIS_TURN) && !p.blocked_this_turn {
        return false;
    }
    if flags.contains(ObjectFilterFlags::PAIRED_WITH_SELF) && p.paired_with != Some(source) {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ENTERED_THIS_TURN) && !p.entered_this_turn {
        return false;
    }
    if flags.contains(ObjectFilterFlags::NOT_ENTERED_THIS_TURN) && p.entered_this_turn {
        return false;
    }
    if flags.contains(ObjectFilterFlags::COMMANDER_ONLY) && p.commander_owner.is_none() {
        return false;
    }
    if flags.contains(ObjectFilterFlags::NOT_COMMANDER) && p.commander_owner.is_some() {
        return false;
    }
    if flags.contains(ObjectFilterFlags::FACE_DOWN) && !p.is_face_down {
        return false;
    }
    if flags.contains(ObjectFilterFlags::FACE_UP) && p.is_face_down {
        return false;
    }
    if flags.contains(ObjectFilterFlags::KICKED) && !p.kicked {
        return false;
    }
    if flags.contains(ObjectFilterFlags::RENOWNED) && !p.renowned {
        return false;
    }
    if flags.contains(ObjectFilterFlags::SADDLED) && !p.saddled {
        return false;
    }
    if flags.contains(ObjectFilterFlags::MONSTROUS) && !p.monstrous {
        return false;
    }
    if flags.contains(ObjectFilterFlags::SUSPECTED) && !p.suspected {
        return false;
    }
    if flags.contains(ObjectFilterFlags::SOLVED) && !p.solved {
        return false;
    }
    if flags.contains(ObjectFilterFlags::PREPARED)
        && !state.is_some_and(|st| st.prepared.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::EXERTED) && !p.exerted {
        return false;
    }
    if flags.contains(ObjectFilterFlags::HAS_ADVENTURE) && !p.defined.has_adventure {
        return false;
    }
    if flags.contains(ObjectFilterFlags::HAS_X_IN_COST) && !p.defined.has_x_in_cost {
        return false;
    }
    if flags.contains(ObjectFilterFlags::HAS_PHYREXIAN_IN_COST) && !p.defined.has_phyrexian_in_cost
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::HAS_TOXIC)
        && !p
            .toxic_value
            .as_ref()
            .is_some_and(RulesInteger::is_positive)
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::NO_ABILITIES) && !p.has_no_abilities() {
        return false;
    }
    if flags.contains(ObjectFilterFlags::NOT_OWNED_BY_CONTROLLER)
        && p.controller.is_some_and(|ctrl| ctrl == p.owner)
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::EVEN_MANA_VALUE)
        && !p
            .defined
            .mana_value
            .to_usize()
            .is_some_and(|n| n.is_multiple_of(2))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ODD_MANA_VALUE)
        && !p
            .defined
            .mana_value
            .to_usize()
            .is_some_and(|n| !n.is_multiple_of(2))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::HAS_BASIC_LAND_TYPE)
        && !p
            .current_land_subtypes
            .iter()
            .any(|lt| lt.basic().is_some())
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::HAS_NONBASIC_LAND_TYPE)
        && !p
            .current_land_subtypes
            .iter()
            .any(|lt| lt.basic().is_none())
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::TOUGHNESS_GREATER_THAN_POWER)
        && !p
            .power_toughness
            .as_ref()
            .is_some_and(|pt| pt.derived.toughness > pt.derived.power)
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::POWER_GREATER_THAN_TOUGHNESS)
        && !p
            .power_toughness
            .as_ref()
            .is_some_and(|pt| pt.derived.power > pt.derived.toughness)
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::SAME_TOTAL_PT) {
        let my_total = p
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.power.plus(&pt.derived.toughness));
        let src_total = objects
            .get(&source)
            .and_then(|s| s.power_toughness.as_ref())
            .map(|pt| pt.derived.power.plus(&pt.derived.toughness));
        if my_total.is_none() || my_total != src_total {
            return false;
        }
    }
    let has_act = object_has_tap_activated_ability(p) || object_has_nontap_activated_ability(p);
    if flags.contains(ObjectFilterFlags::HAS_ACTIVATED_ABILITY) && !has_act {
        return false;
    }
    if flags.contains(ObjectFilterFlags::NO_ACTIVATED_ABILITIES) && has_act {
        return false;
    }
    if flags.contains(ObjectFilterFlags::WITH_TAP_ACTIVATED_ABILITY)
        && !object_has_tap_activated_ability(p)
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::WITHOUT_TAP_IN_ACTIVATION_COST)
        && !object_has_nontap_activated_ability(p)
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::SHARES_COLOR_WITH_SOURCE)
        && !objects
            .get(&source)
            .is_some_and(|src| !p.current_colors.is_disjoint(&src.current_colors))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_SOURCE)
        && !objects.get(&source).is_some_and(|src| {
            !p.current_creature_subtypes
                .is_disjoint(&src.current_creature_subtypes)
        })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_SOURCE)
        && !objects
            .get(&source)
            .is_some_and(|src| !p.current_types.is_disjoint(&src.current_types))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::SAME_NAME_AS_SOURCE)
        && !objects
            .get(&source)
            .is_some_and(|src| name_rules.shares_name(&p.current_names, &src.current_names))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::DIFFERENT_NAME_FROM_SOURCE)
        && !objects
            .get(&source)
            .is_some_and(|src| name_rules.different_from(&p.current_names, &[&src.current_names]))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_COLOR) {
        let mask = state.map_or(crate::program::ColorMask::EMPTY, |s| {
            s.entry_chosen_color_mask(source)
        });
        let matches = if !mask.is_empty() {
            p.current_colors.iter().any(|c| mask.contains(*c))
        } else {
            objects
                .get(&source)
                .and_then(|src| src.entry_color)
                .is_some_and(|c| p.current_colors.contains(&c))
        };
        if !matches {
            return false;
        }
    }
    if flags.contains(ObjectFilterFlags::MATCHES_SOURCE_ENTRY_TYPE)
        && !(objects
            .get(&source)
            .and_then(|src| src.entry_creature_type)
            .is_some_and(|ct| p.current_creature_subtypes.contains(&ct))
            || state
                .and_then(|s| s.entry_planeswalker_types.get(&source))
                .is_some_and(|pw| p.current_planeswalker_subtypes.contains(pw))
            || state
                .and_then(|s| s.entry_land_types.get(&source))
                .is_some_and(|lt| p.current_land_subtypes.contains(lt)))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::MATCHES_CHOSEN_NAME)
        && !selector_matches_chosen_card_name(source, p, name_rules, state)
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::NOT_MATCHES_CHOSEN_NAME)
        && selector_matches_chosen_card_name(source, p, name_rules, state)
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ATTACHED_TO_SOURCE)
        && p.attached_to != Some(TargetRef::Object(source))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ATTACHED_TO_ANY_PERMANENT)
        && !matches!(p.attached_to, Some(TargetRef::Object(_)))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ATTACHED_TO_CONTROLLED_CREATURE)
        && !matches!(
            p.attached_to,
            Some(TargetRef::Object(host))
                if objects.get(&host).is_some_and(|h| {
                    h.zone == ObjectZone::Battlefield
                        && h.is_creature()
                        && h.controller == Some(controller)
                })
        )
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ENCHANTED_BY_CONTROLLER_AURA)
        && !selector_matches_enchanted_by_controller_aura(id, controller, objects, battlefield)
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::HAS_LEGENDARY_EQUIPMENT_ATTACHED)
        && !battlefield
            .iter()
            .filter_map(|aid| objects.get(aid))
            .any(|att| {
                att.attached_to == Some(TargetRef::Object(id))
                    && att
                        .current_supertypes
                        .contains(&crate::program::Supertype::Legendary)
                    && att.has_type(CardType::Artifact)
                    && att
                        .current_artifact_subtypes
                        .contains(&crate::program::ArtifactSubtype::Equipment)
            })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::CAN_PRODUCE_COLORLESS_MANA)
        && !object_can_produce_colorless_mana(p)
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::SAME_NAME_AS_ANOTHER_CONTROLLED)
        && !battlefield
            .iter()
            .filter_map(|oid| objects.get(oid))
            .any(|other| {
                other.object != id
                    && other.controller == Some(controller)
                    && name_rules.shares_name(&p.current_names, &other.current_names)
            })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::DIFFERENT_NAME_FROM_EACH_CONTROLLED)
        && battlefield
            .iter()
            .filter_map(|oid| objects.get(oid))
            .any(|other| {
                other.object != id
                    && other.controller == Some(controller)
                    && name_rules.shares_name(&p.current_names, &other.current_names)
            })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::UNIQUE_NAME_AMONG_CONTROLLED)
        && battlefield
            .iter()
            .filter_map(|oid| objects.get(oid))
            .any(|other| {
                other.object != id
                    && other.controller == Some(controller)
                    && name_rules.shares_name(&p.current_names, &other.current_names)
            })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::NO_SHARED_CREATURE_TYPE_WITH_CONTROLLED_OR_GY)
        && !p.current_creature_subtypes.is_empty()
        && objects.values().any(|other| {
            other.object != id
                && ((other.zone == ObjectZone::Battlefield
                    && battlefield.contains(&other.object)
                    && other.controller == Some(controller))
                    || other.zone == ObjectZone::Graveyard(controller))
                && !p
                    .current_creature_subtypes
                    .is_disjoint(&other.current_creature_subtypes)
        })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::CAN_BE_ENCHANTED_BY_SOURCE)
        && !objects
            .get(&source)
            .and_then(|src| match &src.attachment_kind {
                Some(crate::attachment::AttachmentKind::Aura(restriction)) => Some(**restriction),
                _ => None,
            })
            .is_some_and(|restriction| {
                restriction.permits(p, controller, state.map(|s| &s.seat_teams))
            })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::CAN_ENCHANT_SOURCE)
        && !objects.get(&source).is_some_and(|src| {
            matches!(
                &p.attachment_kind,
                Some(crate::attachment::AttachmentKind::Aura(restriction))
                    if restriction.permits(
                        src,
                        p.controller.unwrap_or(p.owner),
                        state.map(|s| &s.seat_teams),
                    )
            )
        })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::HAS_ENCHANT_CREATURE)
        && !matches!(
            p.attachment_kind
                .as_ref()
                .and_then(crate::attachment::AttachmentKind::aura_restriction),
            Some(
                crate::attachment::EnchantRestriction::Creature
                    | crate::attachment::EnchantRestriction::CreatureYouControl
                    | crate::attachment::EnchantRestriction::CreatureAnOpponentControls
                    | crate::attachment::EnchantRestriction::NonblackCreature
            )
        )
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::STAT_DIFFERS_FROM_BASE)
        && !p
            .power_toughness
            .as_ref()
            .is_some_and(|pt| pt.derived != pt.base)
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ATTACKING_ALONE)
        && !combat.is_some_and(|c| c.attacker(id).is_some() && c.attackers().count() == 1)
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ATTACKED_THIS_COMBAT)
        && !combat.is_some_and(|c| c.attacker(id).is_some())
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::BLOCKED_BY_ONLY_SELF)
        && !combat.is_some_and(|c| {
            let blockers: Vec<_> = c
                .blockers()
                .filter(|b| b.attackers().contains(&id))
                .map(|b| b.combatant().object())
                .collect();
            blockers == [source]
        })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::TRANSFORMED)
        && !cards.is_some_and(|c| {
            c.get(id)
                .is_some_and(crate::object_identity::GameObject::transformed)
        })
    {
        return false;
    }
    matches_selector_state_flags(flags, id, p, source, controller, objects, state)
}

/// Shared evaluator for `ObjectFilterFlags` turn-history/state bits and parameterized
/// [`crate::program::ObjectTurnHistory`] predicates, called by resolution filtering (`effects.rs`),
/// world-clause matching (`matches_world_clause_with_loop`), and static selectors
/// (`matches_selector_state_flags`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn matches_object_filter_state_flags(
    flags: ObjectFilterFlags,
    turn_history: Option<crate::program::ObjectTurnHistory>,
    graveyard_position: Option<crate::program::GraveyardPositionFilter>,
    id: ObjectId,
    p: &ObjectCharacteristics,
    controller: SeatId,
    state: Option<&CharacteristicState>,
    combat: Option<&crate::combat::CombatState>,
    cards: Option<&GameObjects>,
    objects: Option<&BTreeMap<ObjectId, ObjectCharacteristics>>,
) -> bool {
    if flags.contains(ObjectFilterFlags::NOT_DECLARED_AS_ATTACKER) {
        let declared_attacker = p.attacked_this_turn
            || state.is_some_and(|st| {
                st.declared_as_attacker_this_turn(id)
                    || st.attacked_objects_this_turn.contains(&id)
                    || st.times_attacked_this_turn(id) > 0
            });
        if declared_attacker {
            return false;
        }
    }
    if flags.contains(ObjectFilterFlags::ATTACKED_OR_BLOCKED_SINCE_LAST_UPKEEP) {
        let acted_in_combat = p.attacked_this_turn
            || state.is_some_and(|st| {
                st.attacked_or_blocked_since_last_upkeep(id)
                    || st.attacked_objects_this_turn.contains(&id)
                    || st.blocked_objects_this_turn.contains(&id)
                    || st.attacked_objects_last_turn.contains(&id)
            })
            || combat.is_some_and(|c| c.attacker(id).is_some() || c.blocker(id).is_some());
        if !acted_in_combat {
            return false;
        }
    }
    if flags.contains(ObjectFilterFlags::PROTECTED_BY_OPPONENT)
        && !state.is_some_and(|st| {
            st.battle_protectors.get(&id).is_some_and(|&prot| {
                prot != controller
                    && !crate::variants::are_teammates(&st.seat_teams, controller, prot)
            })
        })
    {
        return false;
    }
    if let Some(crate::program::GraveyardPositionFilter {
        card_types,
        min_count,
        directly_above,
    }) = graveyard_position
    {
        let matched = if p.zone != ObjectZone::Graveyard(p.owner) {
            false
        } else if let (Some(cards), Some(objs)) = (cards, objects) {
            let gy = cards.graveyard(p.owner);
            if let Some(pos) = gy.iter().position(|&cid| cid == id) {
                let matches_card = |cid: ObjectId| {
                    objs.get(&cid).is_some_and(|cand| {
                        card_types.is_empty() || card_types.matches_any(&cand.current_types)
                    })
                };
                if directly_above {
                    pos.checked_sub(1).is_some_and(|i| matches_card(gy[i]))
                } else {
                    gy[..pos]
                        .iter()
                        .copied()
                        .filter(|&cid| matches_card(cid))
                        .count()
                        >= usize::from(min_count)
                }
            } else {
                false
            }
        } else {
            false
        };
        if !matched {
            return false;
        }
    }
    if let Some(history) = turn_history {
        let matched = state.is_some_and(|st| match history {
            crate::program::ObjectTurnHistory::CountersPutThisTurn {
                kind,
                exact_once,
                by_controller,
            } => {
                if by_controller {
                    let by_ctrl_count: u16 = match kind {
                        Some(k) => st
                            .counters_put_by_controller_this_turn
                            .get(&(id, controller, k))
                            .copied()
                            .unwrap_or(0),
                        None => st
                            .counters_put_by_controller_this_turn
                            .iter()
                            .filter(|&(&(oid, seat, _), _)| oid == id && seat == controller)
                            .map(|(_, &c)| c)
                            .fold(0u16, u16::saturating_add),
                    };
                    if exact_once {
                        by_ctrl_count == 1
                    } else {
                        by_ctrl_count >= 1
                    }
                } else {
                    let total = st.times_counters_put_on_object_this_turn(id);
                    let total_ok = if exact_once { total == 1 } else { total >= 1 };
                    let kind_ok = kind.is_none_or(|k| {
                        st.counters_put_by_kind_this_turn
                            .get(&(id, k))
                            .copied()
                            .unwrap_or(0)
                            >= 1
                    });
                    total_ok && kind_ok
                }
            }
            crate::program::ObjectTurnHistory::TappedThisTurn { exact_once } => {
                let count = st.times_tapped_this_turn(id);
                if exact_once { count == 1 } else { count >= 1 }
            }
            crate::program::ObjectTurnHistory::RegeneratedThisTurn => {
                st.regenerated_this_turn(id) >= 1
            }
            crate::program::ObjectTurnHistory::DealtDamageBy {
                card_types,
                subtype,
                controlled_by_you,
                combat_filter,
            } => st.turn_damage_records.iter().any(|rec| {
                rec.target_object == Some(id)
                    && st.turn_damage_record_within_roi(
                        &st.roi_turn_start_seats,
                        controller,
                        rec,
                        objects,
                    )
                    && combat_filter.is_none_or(|want| rec.combat == want)
                    && (!controlled_by_you || rec.source_controller == Some(controller))
                    && (card_types.is_empty() || (rec.source_types.bits() & card_types.bits()) != 0)
                    && subtype.is_none_or(|sub| rec.source_subtypes.contains(&sub))
            }),
            crate::program::ObjectTurnHistory::BlockedOrBlockedByThisTurn {
                required_supertypes,
                subtype,
            } => st.turn_block_records.iter().any(|rec| {
                let other = if rec.blocker == id {
                    Some((rec.attacker_supertypes, &rec.attacker_subtypes))
                } else if rec.attacker == id {
                    Some((rec.blocker_supertypes, &rec.blocker_subtypes))
                } else {
                    None
                };
                other.is_some_and(|(sups, subs)| {
                    (required_supertypes.is_empty() || sups.contains_all(required_supertypes))
                        && subtype.is_none_or(|sub| subs.contains(&sub))
                })
            }),
            crate::program::ObjectTurnHistory::AttackedDuringControllersLastTurn => p
                .controller
                .and_then(|ctrl| st.attacked_during_controllers_last_turn.get(&ctrl))
                .is_some_and(|set| set.contains(&id)),
            crate::program::ObjectTurnHistory::AttackedBattleThisTurn => {
                st.attacked_battle_this_turn.contains(&id)
            }
            crate::program::ObjectTurnHistory::StartedTurnUntapped => {
                st.started_turn_untapped.contains(&id)
            }
            crate::program::ObjectTurnHistory::EnlistedThisTurn => {
                st.enlisted_this_turn.contains(&id)
            }
            crate::program::ObjectTurnHistory::HadToAttackThisTurn => {
                st.forced_attackers_this_turn.contains(&id)
            }
            crate::program::ObjectTurnHistory::DealtDamageToPlayerThisTurn { combat_only } => {
                if combat_only {
                    st.combat_damage_dealt_to_player_this_turn.contains(&id)
                } else {
                    st.damage_dealt_to_players_this_turn
                        .get(&id)
                        .is_some_and(|players| !players.is_empty())
                }
            }
            crate::program::ObjectTurnHistory::NthSpellCastThisTurn { .. } => true,
            crate::program::ObjectTurnHistory::BlockedOrBlockedByTargetThisTurn
            | crate::program::ObjectTurnHistory::CrewedSourceThisTurn
            | crate::program::ObjectTurnHistory::AttackingMostLifePlayer
            | crate::program::ObjectTurnHistory::AttackingOpponentWithMostLife
            | crate::program::ObjectTurnHistory::AttackedLoopPlayer
            | crate::program::ObjectTurnHistory::TappedForSourceAbilitiesThisTurn => true,
        });
        if !matched {
            return false;
        }
    }
    true
}

fn matches_selector_state_flags(
    flags: ObjectFilterFlags,
    id: ObjectId,
    p: &ObjectCharacteristics,
    source: ObjectId,
    controller: SeatId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    state: Option<&CharacteristicState>,
) -> bool {
    if flags.contains(ObjectFilterFlags::EXILED_WITH_SELF)
        && !state.is_some_and(|st| {
            p.zone == ObjectZone::Exile
                && (st
                    .imprinted_cards
                    .get(&source)
                    .is_some_and(|list| list.contains(&id))
                    || st
                        .ability_donors_in_exile
                        .get(&source)
                        .is_some_and(|list| list.contains(&id))
                    || st
                        .linked_exiles
                        .get(&source)
                        .is_some_and(|list| list.contains(&id)))
        })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::GOADED)
        && !state.is_some_and(|st| st.goaded_objects.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_TURN)
        && !state.is_some_and(|st| st.damaged_by_source_this_turn(source, id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::DEALT_DAMAGE_BY_SELF_THIS_GAME)
        && !state.is_some_and(|st| {
            st.dealt_damage_by_source_this_game
                .get(&source)
                .is_some_and(|set| set.contains(&id))
        })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::DEALT_DAMAGE_BY_ATTACHED_HOST_THIS_TURN) {
        let host = objects.get(&source).and_then(|src| match src.attached_to {
            Some(TargetRef::Object(h)) => Some(h),
            _ => None,
        });
        if !host.is_some_and(|h| state.is_some_and(|st| st.damaged_by_source_this_turn(h, id))) {
            return false;
        }
    }
    if flags.contains(ObjectFilterFlags::DEALT_DAMAGE_TO_SOURCE_THIS_TURN)
        && !state.is_some_and(|st| st.damaged_by_source_this_turn(id, source))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::DEALT_DAMAGE_TO_CONTROLLER_THIS_TURN)
        && !state.is_some_and(|st| {
            st.damage_dealt_to_players_this_turn
                .get(&id)
                .is_some_and(|players| players.contains(&controller))
        })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ENTERED_OR_CAST_FROM_GRAVEYARD)
        && !state.is_some_and(|st| st.entered_or_cast_from_graveyard(id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ENTERED_OR_CAST_FROM_EXILE)
        && !state.is_some_and(|st| st.entered_or_cast_from_exile(id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::CYCLED_OR_DISCARDED_THIS_TURN)
        && !state.is_some_and(|st| st.cycled_or_discarded_this_turn(id))
    {
        return false;
    }
    if !matches_object_filter_state_flags(
        flags,
        None,
        None,
        id,
        p,
        controller,
        state,
        None,
        None,
        Some(objects),
    ) {
        return false;
    }
    if flags.contains(ObjectFilterFlags::CONTROLLER_DEALT_COMBAT_DAMAGE_BY_SOURCE)
        && !p.controller.is_some_and(|ctrl| {
            state.is_some_and(|st| {
                st.combat_damage_dealt_to_player_this_turn.contains(&source)
                    && st
                        .damage_dealt_to_players_this_turn
                        .get(&source)
                        .is_some_and(|players| players.contains(&ctrl))
            })
        })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::DIED_THIS_TURN)
        && !state.is_some_and(|st| st.died_this_turn.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::PUT_INTO_GY_THIS_TURN)
        && !state.is_some_and(|st| st.put_into_gy_this_turn.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::PUT_INTO_GY_FROM_LIBRARY_THIS_TURN)
        && !state.is_some_and(|st| st.put_into_gy_from_library_this_turn.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::FORETOLD)
        && !state.is_some_and(|st| st.foretold.contains_key(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::WAS_TURNED_FACE_UP_THIS_TURN)
        && !state.is_some_and(|st| st.turned_face_up_this_turn.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ACTIVATED_THIS_TURN)
        && !state.is_some_and(|st| {
            st.activated_this_turn.contains(&id)
                || st
                    .activated_sources_this_turn
                    .get(&id)
                    .copied()
                    .unwrap_or(0)
                    > 0
        })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::DEALT_COMBAT_DAMAGE_THIS_TURN)
        && !state.is_some_and(|st| st.has_dealt_combat_damage_this_turn(id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::MILLED_THIS_TURN)
        && !state.is_some_and(|st| st.milled_this_turn.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::SURVEILLED_THIS_TURN)
        && !state.is_some_and(|st| st.surveilled_this_turn.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::FOUGHT_THIS_TURN)
        && !state.is_some_and(|st| st.fought_this_turn.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::PUT_COUNTERS_ON_THIS_TURN)
        && !state.is_some_and(|st| st.counters_put_on_objects_this_turn.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::ATTACKED_LAST_TURN)
        && !state.is_some_and(|st| st.attacked_last_turn(id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::TAPPED_LAND_FOR_MANA_THIS_TURN)
        && !state.is_some_and(|st| st.tapped_land_for_mana_this_turn.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::WAS_BLOCKED_THIS_TURN)
        && !state.is_some_and(|st| st.was_blocked_this_turn.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::CAME_UNDER_YOUR_CONTROL_THIS_TURN)
        && !state.is_some_and(|st| st.came_under_control_this_turn.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::CONTROLLED_CONTINUOUSLY_SINCE_TURN_START)
        && !state.is_some_and(|st| st.controlled_continuously_since_turn_start.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::NOT_CONTROLLED_CONTINUOUSLY)
        && state.is_some_and(|st| st.controlled_continuously_since_turn_start.contains(&id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::IS_RING_BEARER)
        && !state.is_some_and(|st| st.ring_bearer.values().any(|&bearer| bearer == id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::IS_HAUNTED)
        && !state.is_some_and(|st| st.haunting_target.values().any(|&haunted| haunted == id))
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::STUCK_TOGETHER_FORMING_SOURCE)
        && !state.is_some_and(|st| st.is_stuck_together_with(id, source))
    {
        return false;
    }
    let was_cast = state.is_some_and(|st| {
        st.cast_summaries.contains_key(&id) || st.cast_by_controller_objects.contains(&id)
    });
    if flags.contains(ObjectFilterFlags::WAS_CAST) && !was_cast {
        return false;
    }
    if flags.contains(ObjectFilterFlags::WAS_NOT_CAST) && was_cast {
        return false;
    }
    if flags.contains(ObjectFilterFlags::CAST_THIS_TURN) && !(p.entered_this_turn && was_cast) {
        return false;
    }
    if flags.contains(ObjectFilterFlags::CREWED_SOURCE_THIS_TURN)
        && !state.is_some_and(|st| {
            st.crewers_this_turn(source)
                .is_some_and(|set| set.contains(&id))
        })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::MANA_VALUE_EQUALS_CHOSEN_NUMBER)
        && !state
            .and_then(|st| st.entry_chosen_number(source))
            .is_some_and(|chosen| p.defined.mana_value == i64::from(chosen).into())
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::DIDNT_ATTACK_EXCEPT_SUMMONING_SICK) {
        let summoning_sick = p.is_creature()
            && !p.has_keyword(super::KeywordAbility::Haste)
            && !p.has_keyword(super::KeywordAbility::SuperHaste)
            && !state.is_some_and(|st| st.controlled_continuously_since_turn_start.contains(&id));
        if p.attacked_this_turn || summoning_sick {
            return false;
        }
    }
    if flags.contains(ObjectFilterFlags::ATTACHED_TO_ENCHANTED_PLAYER)
        && !state.is_some_and(|st| {
            st.attachments.get(&source).is_some_and(|host| {
                matches!(host, TargetRef::Player(_)) && p.attached_to == Some(*host)
            })
        })
    {
        return false;
    }
    if flags.contains(ObjectFilterFlags::COIN_FLIP_TAILS_THIS_WAY)
        && !state.is_some_and(|st| st.last_coin_flip_results.last() == Some(&false))
    {
        return false;
    }
    true
}

fn eval_world_player_selector(
    ctx: &WorldEvalCtx<'_>,
    sel: &crate::toolbox::PlayerSelector,
) -> Vec<SeatId> {
    let mut seats = eval_world_player_selector_inner(ctx, sel);
    if ctx.state.range_of_influence.is_some() {
        seats.retain(|&s| {
            ctx.state
                .seats_within_roi(ctx.participants, ctx.controller, s)
        });
    }
    seats
}

fn eval_world_player_selector_inner(
    ctx: &WorldEvalCtx<'_>,
    sel: &crate::toolbox::PlayerSelector,
) -> Vec<SeatId> {
    use crate::program::{AffectedPlayers, ResolvingPlayer};
    use crate::toolbox::PlayerSelector;
    match sel {
        PlayerSelector::Resolving(ResolvingPlayer::Controller) => vec![ctx.controller],
        PlayerSelector::Resolving(ResolvingPlayer::SourceOwner) => {
            let owner = ctx
                .objects
                .get(&ctx.source)
                .map(|o| o.owner)
                .unwrap_or(ctx.controller);
            vec![owner]
        }
        PlayerSelector::Resolving(role) | PlayerSelector::Group(AffectedPlayers::One(role)) => {
            resolve_world_player(ctx, *role).into_iter().collect()
        }
        PlayerSelector::Group(AffectedPlayers::EachPlayer) => ctx.participants.to_vec(),
        PlayerSelector::Group(AffectedPlayers::EachOtherPlayer) => ctx
            .participants
            .iter()
            .copied()
            .filter(|&s| s != ctx.controller)
            .collect(),
        PlayerSelector::Group(AffectedPlayers::EachOpponent) => ctx
            .participants
            .iter()
            .copied()
            .filter(|&s| !crate::variants::are_teammates(&ctx.state.seat_teams, ctx.controller, s))
            .collect(),
        PlayerSelector::Group(AffectedPlayers::YourTeam) => ctx
            .participants
            .iter()
            .copied()
            .filter(|&s| crate::variants::are_teammates(&ctx.state.seat_teams, ctx.controller, s))
            .collect(),
        PlayerSelector::Group(AffectedPlayers::EachPlayerExcept(role)) => {
            if let Some(base) = resolve_world_player(ctx, *role) {
                ctx.participants
                    .iter()
                    .copied()
                    .filter(|&s| s != base)
                    .collect()
            } else {
                Vec::new()
            }
        }
        PlayerSelector::Group(AffectedPlayers::OpponentsOf(role)) => {
            if let Some(base) = resolve_world_player(ctx, *role) {
                ctx.participants
                    .iter()
                    .copied()
                    .filter(|&s| !crate::variants::are_teammates(&ctx.state.seat_teams, base, s))
                    .collect()
            } else {
                Vec::new()
            }
        }
        PlayerSelector::Union(sels) => {
            let mut out = Vec::new();
            for sel in sels {
                for seat in eval_world_player_selector(ctx, sel) {
                    if !out.contains(&seat) {
                        out.push(seat);
                    }
                }
            }
            out
        }
        PlayerSelector::TeamMembersOf { base, include_self } => {
            let anchors = eval_world_player_selector(ctx, base);
            ctx.participants
                .iter()
                .copied()
                .filter(|&seat| {
                    anchors.iter().any(|&anchor| {
                        (*include_self || seat != anchor)
                            && crate::variants::are_teammates(&ctx.state.seat_teams, anchor, seat)
                    })
                })
                .collect()
        }
        PlayerSelector::TabletopUnGamePlayers => ctx
            .participants
            .iter()
            .copied()
            .filter(|seat| {
                ctx.state.tabletop_un_game_seats.is_empty()
                    || ctx.state.tabletop_un_game_seats.contains(seat)
            })
            .collect(),
        PlayerSelector::AttackedByController
        | PlayerSelector::SubgameWinners
        | PlayerSelector::SubgameNonWinners => {
            let mut out = Vec::new();
            if let Some(combat) = ctx.combat {
                for attacker in combat.attackers() {
                    if attacker.defending_planeswalker().is_none()
                        && ctx
                            .objects
                            .get(&attacker.combatant().object())
                            .is_some_and(|obj| obj.controller == Some(ctx.controller))
                        && !out.contains(&attacker.defender())
                    {
                        out.push(attacker.defender());
                    }
                }
            }
            out
        }
        PlayerSelector::TeamMembers { include_self } => ctx
            .participants
            .iter()
            .copied()
            .filter(|&seat| {
                (*include_self || seat != ctx.controller)
                    && crate::variants::are_teammates(&ctx.state.seat_teams, ctx.controller, seat)
            })
            .collect(),
        PlayerSelector::WithDesignation { base, designation } => {
            let holder = match designation {
                crate::toolbox::PlayerDesignation::Monarch => ctx.state.monarch,
                crate::toolbox::PlayerDesignation::Initiative => ctx.state.initiative,
                crate::toolbox::PlayerDesignation::ChallengeDeck => ctx.state.challenge_deck_seat,
            };
            eval_world_player_selector(ctx, base)
                .into_iter()
                .filter(|seat| holder == Some(*seat))
                .collect()
        }
        PlayerSelector::DealtCombatDamageByNameThisGame { base, source_name } => {
            eval_world_player_selector(ctx, base)
                .into_iter()
                .filter(|seat| {
                    ctx.state
                        .players_dealt_combat_damage_by_name_this_game
                        .contains(&(*seat, source_name.clone()))
                })
                .collect()
        }
        PlayerSelector::StatExtremum {
            base,
            stat,
            highest,
        } => {
            use crate::toolbox::PlayerExtremumStat;
            let candidates = eval_world_player_selector(ctx, base);
            let metric = |seat: SeatId| -> Option<RulesInteger> {
                match stat {
                    PlayerExtremumStat::LifeTotal => ctx.life.and_then(|l| l.get(seat)).cloned(),
                    PlayerExtremumStat::LastDieRoll
                    | PlayerExtremumStat::BoundSnapshotsMaxManaValue(_) => None,
                    PlayerExtremumStat::CardsInHand => Some(RulesInteger::from_usize(
                        ctx.cards
                            .iter()
                            .filter(|o| o.zone() == ObjectZone::Hand(seat))
                            .count(),
                    )),
                    PlayerExtremumStat::ControlledObjects(filter) => {
                        let n = ctx
                            .objects
                            .values()
                            .filter(|o| {
                                o.zone == ObjectZone::Battlefield
                                    && o.controller == Some(seat)
                                    && matches_world_object_filter(ctx, **filter, o)
                            })
                            .count();
                        Some(RulesInteger::from_usize(n))
                    }
                }
            };
            let mut best: Option<RulesInteger> = None;
            for seat in &candidates {
                if let Some(val) = metric(*seat) {
                    best = Some(match best {
                        None => val,
                        Some(cur) if *highest => {
                            if val > cur {
                                val
                            } else {
                                cur
                            }
                        }
                        Some(cur) => {
                            if val < cur {
                                val
                            } else {
                                cur
                            }
                        }
                    });
                }
            }
            if let Some(target_val) = best {
                candidates
                    .into_iter()
                    .filter(|seat| metric(*seat).as_ref() == Some(&target_val))
                    .collect()
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    }
}

fn eval_world_object_query(
    ctx: &WorldEvalCtx<'_>,
    query: &crate::toolbox::ObjectQuery,
) -> Vec<ObjectId> {
    use crate::toolbox::{ObjectQuery, QueryZone};
    match query {
        ObjectQuery::Empty => Vec::new(),
        ObjectQuery::Source | ObjectQuery::GrantingSource => vec![ctx.source],
        ObjectQuery::AttachedHost => ctx
            .objects
            .get(&ctx.source)
            .and_then(|o| match o.attached_to {
                Some(crate::targets::TargetRef::Object(id)) => Some(id),
                _ => None,
            })
            .into_iter()
            .collect(),
        ObjectQuery::ZoneScan { zone, filter, .. } => {
            let mut out = Vec::new();
            for (&id, obj) in ctx.objects {
                let zone_ok = match zone {
                    QueryZone::Battlefield => obj.zone == ObjectZone::Battlefield,
                    QueryZone::BattlefieldControlledBy(ps) => {
                        obj.zone == ObjectZone::Battlefield
                            && obj
                                .controller
                                .is_some_and(|c| eval_world_player_selector(ctx, ps).contains(&c))
                    }
                    QueryZone::Hand(ps) => {
                        matches!(obj.zone, ObjectZone::Hand(s) if eval_world_player_selector(ctx, ps).contains(&s))
                    }
                    QueryZone::Graveyard(ps) => {
                        matches!(obj.zone, ObjectZone::Graveyard(s) if eval_world_player_selector(ctx, ps).contains(&s))
                    }
                    QueryZone::Exile => obj.zone == ObjectZone::Exile,
                    QueryZone::ExileOwnedBy(ps) => {
                        obj.zone == ObjectZone::Exile
                            && eval_world_player_selector(ctx, ps).contains(&obj.owner)
                    }
                    QueryZone::Stack => obj.zone == ObjectZone::Stack,
                    QueryZone::Command => obj.zone == ObjectZone::Command,
                    QueryZone::Ante => obj.zone == ObjectZone::Ante,
                    _ => false,
                };
                if zone_ok && matches_world_object_filter(ctx, **filter, obj) {
                    out.push(id);
                }
            }
            out
        }
        ObjectQuery::Filtered { source, filter } => eval_world_object_query(ctx, source)
            .into_iter()
            .filter(|&id| {
                ctx.objects
                    .get(&id)
                    .is_some_and(|obj| matches_world_object_filter(ctx, **filter, obj))
            })
            .collect(),
        ObjectQuery::Union(qs) => {
            let mut seen = BTreeSet::new();
            let mut out = Vec::new();
            for q in qs {
                for id in eval_world_object_query(ctx, q) {
                    if seen.insert(id) {
                        out.push(id);
                    }
                }
            }
            out
        }
        ObjectQuery::Intersect(a, b) => {
            let right: BTreeSet<ObjectId> = eval_world_object_query(ctx, b).into_iter().collect();
            eval_world_object_query(ctx, a)
                .into_iter()
                .filter(|id| right.contains(id))
                .collect()
        }
        ObjectQuery::Difference(a, b) => {
            let right: BTreeSet<ObjectId> = eval_world_object_query(ctx, b).into_iter().collect();
            eval_world_object_query(ctx, a)
                .into_iter()
                .filter(|id| !right.contains(id))
                .collect()
        }
        ObjectQuery::NameExtremum {
            source,
            among,
            metric,
        } => {
            let src_ids = eval_world_object_query(ctx, source);
            let among_ids = match among {
                Some(q) => eval_world_object_query(ctx, q),
                None => src_ids.clone(),
            };
            crate::toolbox::query::filter_ids_by_name_extremum(src_ids, &among_ids, *metric, |id| {
                ctx.objects
                    .get(&id)
                    .map(|ch| std::borrow::Cow::Borrowed(&ch.current_names))
                    .or_else(|| {
                        ctx.cards
                            .get(id)
                            .and_then(crate::object_identity::GameObject::card_id)
                            .and_then(|cid| ctx.programs.get(&cid))
                            .map(|prog| std::borrow::Cow::Borrowed(&prog.names))
                    })
            })
        }
        ObjectQuery::LinkedExile { .. } => {
            let mut seen = BTreeSet::new();
            let mut out = Vec::new();
            let linked = ctx
                .state
                .linked_exiles
                .get(&ctx.source)
                .into_iter()
                .flatten()
                .copied();
            let imprinted = ctx
                .state
                .imprinted_cards
                .get(&ctx.source)
                .into_iter()
                .flatten()
                .copied();
            for id in linked.chain(imprinted) {
                if seen.insert(id)
                    && ctx
                        .objects
                        .get(&id)
                        .is_some_and(|obj| obj.zone == ObjectZone::Exile)
                {
                    out.push(id);
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

fn eval_world_query_aggregate_op(
    ctx: &WorldEvalCtx<'_>,
    ids: &[ObjectId],
    op: crate::program::QueryAggregateOp,
) -> RulesInteger {
    use crate::characteristics::Color;
    use crate::mana::{HybridAlternative, ManaType};
    use crate::program::{CardType, QueryAggregateOp};
    use std::collections::{BTreeMap, BTreeSet};

    let mana_matches_mask = |mt: ManaType, mask: crate::program::ColorMask| -> bool {
        let color = match mt {
            ManaType::White => Color::White,
            ManaType::Blue => Color::Blue,
            ManaType::Black => Color::Black,
            ManaType::Red => Color::Red,
            ManaType::Green => Color::Green,
            ManaType::Colourless => return false,
        };
        mask.contains(color)
    };

    let prog_for = |id: ObjectId| -> Option<&Program> {
        let cid = ctx.cards.get(id)?.card_id()?;
        ctx.programs.get(&cid)
    };

    match op {
        QueryAggregateOp::Stat { stat, op: agg } => {
            let values = ids.iter().filter_map(|&id| {
                let obj = ctx.objects.get(&id)?;
                eval_world_object_stat(ctx, obj, stat)
            });
            agg.evaluate(values)
        }
        QueryAggregateOp::StickerMetadata(query) => {
            let mut total: usize = 0;
            for &id in ids {
                let Some(names) = ctx.state.name_stickers.get(&id) else {
                    continue;
                };
                for (name, _) in names {
                    match query {
                        crate::program::StickerMetadataQuery::UniqueVowels => {
                            let mut seen = BTreeSet::new();
                            for b in name.bytes() {
                                let u = b.to_ascii_uppercase();
                                if matches!(u, b'A' | b'E' | b'I' | b'O' | b'U' | b'Y') {
                                    seen.insert(u);
                                }
                            }
                            total = total.saturating_add(seen.len());
                        }
                        crate::program::StickerMetadataQuery::LetterCount(target) => {
                            let needle = target.to_ascii_uppercase();
                            let count = name
                                .bytes()
                                .filter(|b| b.to_ascii_uppercase() == needle)
                                .count();
                            total = total.saturating_add(count);
                        }
                        crate::program::StickerMetadataQuery::NameStickerCount {
                            min_letters,
                            max_letters,
                            starts_with_letter_binding,
                        } => {
                            if starts_with_letter_binding.is_some() {
                                continue;
                            }
                            let letters = name.bytes().filter(|b| b.is_ascii_alphabetic()).count();
                            let min_ok = min_letters.is_none_or(|m| letters >= usize::from(m));
                            let max_ok = max_letters.is_none_or(|m| letters <= usize::from(m));
                            if min_ok && max_ok {
                                total = total.saturating_add(1);
                            }
                        }
                    }
                }
            }
            RulesInteger::from_usize(total)
        }
        QueryAggregateOp::GreatestStoredDieResultModeCount => {
            let mut total: usize = 0;
            for &id in ids {
                total = total.saturating_add(ctx.state.greatest_stored_die_result_mode(id));
            }
            RulesInteger::from_usize(total)
        }
        QueryAggregateOp::DistinctExpansionSymbols => {
            let mut sets: BTreeSet<String> = BTreeSet::new();
            for &id in ids {
                let code = ctx.state.effective_expansion_symbol(id).or_else(|| {
                    printing_metadata_for(id, ctx.cards, ctx.programs)
                        .and_then(|m| m.set_code.as_deref())
                });
                if let Some(code) = code
                    && !code.trim().is_empty()
                {
                    sets.insert(code.to_ascii_lowercase());
                }
            }
            RulesInteger::from_usize(sets.len())
        }
        QueryAggregateOp::DistinctArtists => {
            let mut artists: BTreeSet<String> = BTreeSet::new();
            for &id in ids {
                if let Some(artist) = printing_metadata_for(id, ctx.cards, ctx.programs)
                    .and_then(|m| m.artist.as_deref())
                    && !artist.trim().is_empty()
                {
                    artists.insert(artist.to_ascii_lowercase());
                }
            }
            RulesInteger::from_usize(artists.len())
        }
        QueryAggregateOp::DistinctCardTypes => {
            let mut types: BTreeSet<CardType> = BTreeSet::new();
            for &id in ids {
                if let Some(obj) = ctx.objects.get(&id) {
                    types.extend(obj.current_types.iter().copied());
                }
            }
            RulesInteger::from_usize(types.len())
        }
        QueryAggregateOp::DistinctSubtypes(filter_ct) => {
            let mut creatures = BTreeSet::new();
            let mut lands = BTreeSet::new();
            let mut artifacts = BTreeSet::new();
            let mut enchantments = BTreeSet::new();
            let mut planeswalkers = BTreeSet::new();
            let mut spells = BTreeSet::new();
            for &id in ids {
                if let Some(obj) = ctx.objects.get(&id) {
                    if filter_ct.is_none() || filter_ct == Some(CardType::Creature) {
                        creatures.extend(obj.current_creature_subtypes.iter().copied());
                    }
                    if filter_ct.is_none() || filter_ct == Some(CardType::Land) {
                        lands.extend(obj.current_land_subtypes.iter().copied());
                    }
                    if filter_ct.is_none() || filter_ct == Some(CardType::Artifact) {
                        artifacts.extend(obj.current_artifact_subtypes.iter().copied());
                    }
                    if filter_ct.is_none() || filter_ct == Some(CardType::Enchantment) {
                        enchantments.extend(obj.current_enchantment_subtypes.iter().copied());
                    }
                    if filter_ct.is_none() || filter_ct == Some(CardType::Planeswalker) {
                        planeswalkers.extend(obj.current_planeswalker_subtypes.iter().copied());
                    }
                    if filter_ct.is_none()
                        || matches!(filter_ct, Some(CardType::Instant | CardType::Sorcery))
                    {
                        spells.extend(obj.current_spell_subtypes.iter().copied());
                    }
                }
            }
            RulesInteger::from_usize(
                creatures.len()
                    + lands.len()
                    + artifacts.len()
                    + enchantments.len()
                    + planeswalkers.len()
                    + spells.len(),
            )
        }
        QueryAggregateOp::DistinctCounterKinds => {
            let mut kinds = BTreeSet::new();
            for &id in ids {
                kinds.extend(ctx.state.present_permanent_counter_kinds(id));
            }
            RulesInteger::from_usize(kinds.len())
        }
        QueryAggregateOp::DistinctColors => {
            let mut colors = BTreeSet::new();
            for &id in ids {
                if let Some(obj) = ctx.objects.get(&id) {
                    colors.extend(obj.current_colors.iter().copied());
                }
            }
            RulesInteger::from_usize(colors.len())
        }
        QueryAggregateOp::DistinctColorPairs => {
            let mut pairs = BTreeSet::new();
            for &id in ids {
                if let Some(obj) = ctx.objects.get(&id) {
                    let cols: Vec<Color> = obj.current_colors.iter().copied().collect();
                    for i in 0..cols.len() {
                        for j in (i + 1)..cols.len() {
                            let (a, b) = if cols[i] < cols[j] {
                                (cols[i], cols[j])
                            } else {
                                (cols[j], cols[i])
                            };
                            pairs.insert((a, b));
                        }
                    }
                }
            }
            RulesInteger::from_usize(pairs.len())
        }
        QueryAggregateOp::DistinctManaCosts => {
            let mut costs = BTreeSet::new();
            for &id in ids {
                if let Some(mc) = prog_for(id).and_then(|c| c.printed_mana_cost()) {
                    costs.insert(format!("{mc:?}"));
                }
            }
            RulesInteger::from_usize(costs.len())
        }
        QueryAggregateOp::DistinctNames => {
            let mut names = BTreeSet::new();
            for &id in ids {
                if let Some(obj) = ctx.objects.get(&id) {
                    for n in obj.current_names.iter() {
                        names.insert(n.as_str().to_owned());
                    }
                }
            }
            RulesInteger::from_usize(names.len())
        }
        QueryAggregateOp::MaxSharedCreatureType => {
            let mut counts: BTreeMap<spellwake_contracts::creature_types::CreatureTypeId, usize> =
                BTreeMap::new();
            let mut changelings = 0usize;
            for &id in ids {
                if let Some(obj) = ctx.objects.get(&id) {
                    if obj.has_keyword(crate::characteristics::KeywordAbility::Changeling) {
                        changelings += 1;
                    } else {
                        for &st in &obj.current_creature_subtypes {
                            *counts.entry(st).or_default() += 1;
                        }
                    }
                }
            }
            RulesInteger::from_usize(counts.values().copied().max().unwrap_or(0) + changelings)
        }
        QueryAggregateOp::TotalTypesAndSubtypes => {
            let types =
                eval_world_query_aggregate_op(ctx, ids, QueryAggregateOp::DistinctCardTypes);
            let subs =
                eval_world_query_aggregate_op(ctx, ids, QueryAggregateOp::DistinctSubtypes(None));
            types.plus(&subs)
        }
        QueryAggregateOp::GenericManaInCost => {
            let mut total = RulesInteger::from(0);
            for &id in ids {
                if let Some(mc) = prog_for(id).and_then(|c| c.printed_mana_cost()) {
                    total = total.plus(&mc.generic);
                }
            }
            total
        }
        QueryAggregateOp::Chroma(mask) => {
            let mut total = RulesInteger::from(0);
            for &id in ids {
                if let Some(prog) = prog_for(id)
                    && let Some(mc) = prog.printed_mana_cost()
                {
                    for (&mt, qty) in &mc.required {
                        if mana_matches_mask(mt, mask) {
                            total = total.plus(qty);
                        }
                    }
                    for sym in &prog.hybrid_symbols {
                        let second_matches = match sym.alternative {
                            HybridAlternative::Mana(mt) | HybridAlternative::ManaOrTwoLife(mt) => {
                                mana_matches_mask(mt, mask)
                            }
                            HybridAlternative::TwoGeneric | HybridAlternative::TwoLife => false,
                        };
                        if mana_matches_mask(sym.first, mask) || second_matches {
                            total = total.plus(&RulesInteger::from(1));
                        }
                    }
                }
            }
            total
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_tracked_player_stat(
    state: &crate::characteristics::CharacteristicState,
    cards: &GameObjects,
    participants: &[crate::priority::SeatId],
    controller: crate::priority::SeatId,
    seat: crate::priority::SeatId,
    source_names: Option<&spellwake_contracts::names::ObjectNames>,
    stat: crate::program::TrackedPlayerStat,
    live_mana: Option<&BTreeMap<(SeatId, crate::mana::ManaType), RulesInteger>>,
) -> RulesInteger {
    use crate::mana::ManaType;
    use crate::program::TrackedPlayerStat;
    if !matches!(
        stat,
        TrackedPlayerStat::PlayersLostGame | TrackedPlayerStat::CountPlayersMatching { .. }
    ) && !state.seats_within_roi(participants, controller, seat)
    {
        return 0.into();
    }
    match stat {
        TrackedPlayerStat::CreaturesLeftBattlefieldThisTurn => i64::from(
            state
                .creatures_left_bf_this_turn
                .get(&seat)
                .copied()
                .unwrap_or(0),
        )
        .into(),
        TrackedPlayerStat::OpponentsCreaturesExiledThisTurn => i64::from(
            state
                .opponents_creatures_exiled_this_turn
                .get(&seat)
                .copied()
                .unwrap_or(0),
        )
        .into(),
        TrackedPlayerStat::EnergyPaidOrLostThisTurn => state
            .energy_paid_or_lost_this_turn
            .get(&seat)
            .cloned()
            .unwrap_or_else(|| 0.into()),
        TrackedPlayerStat::UnspentMana(color) => {
            if let Some(live_mana) = live_mana {
                return match color {
                    None => live_mana
                        .iter()
                        .filter(|((s, _), _)| *s == seat)
                        .fold(RulesInteger::from(0), |acc, (_, amt)| acc.plus(amt)),
                    Some(c) => {
                        let mt = match c {
                            crate::characteristics::Color::White => ManaType::White,
                            crate::characteristics::Color::Blue => ManaType::Blue,
                            crate::characteristics::Color::Black => ManaType::Black,
                            crate::characteristics::Color::Red => ManaType::Red,
                            crate::characteristics::Color::Green => ManaType::Green,
                        };
                        live_mana
                            .get(&(seat, mt))
                            .cloned()
                            .unwrap_or_else(|| 0.into())
                    }
                };
            }
            let Some(pool) = state.unspent_mana_by_seat.get(&seat) else {
                return 0.into();
            };
            let total: u32 = match color {
                None => pool.values().copied().sum(),
                Some(c) => {
                    let mt = match c {
                        crate::characteristics::Color::White => ManaType::White,
                        crate::characteristics::Color::Blue => ManaType::Blue,
                        crate::characteristics::Color::Black => ManaType::Black,
                        crate::characteristics::Color::Red => ManaType::Red,
                        crate::characteristics::Color::Green => ManaType::Green,
                    };
                    pool.get(&mt).copied().unwrap_or(0)
                }
            };
            i64::from(total).into()
        }
        TrackedPlayerStat::ScriedOrSurveilledThisTurn => {
            i64::from(state.scried_or_surveilled_this_turn.contains(&seat)).into()
        }
        TrackedPlayerStat::EmptyHandAtTurnStart => {
            i64::from(state.empty_hand_at_turn_start.contains(&seat)).into()
        }
        TrackedPlayerStat::WasMonarchAtTurnStart => {
            i64::from(state.monarch_at_turn_start == Some(seat)).into()
        }
        TrackedPlayerStat::SpellsCastThisGame => i64::from(state.spells_cast_this_game).into(),
        TrackedPlayerStat::ExtraTurnsBegunThisGame => i64::from(
            state
                .extra_turns_begun_this_game
                .get(&seat)
                .copied()
                .unwrap_or(0),
        )
        .into(),
        TrackedPlayerStat::CurrentTurnNumber => {
            RulesInteger::from(state.current_turn_number.min(i64::MAX as u64) as i64)
        }
        TrackedPlayerStat::OwnTurnNumberIfActive => {
            if state.active_player_seat == Some(seat) {
                let own_turns = state.turns_started_by_seat.get(&seat).copied().unwrap_or(1);
                RulesInteger::from(i64::from(own_turns))
            } else {
                RulesInteger::from(i64::MAX)
            }
        }
        TrackedPlayerStat::AttackedControllerThisTurn {
            include_planeswalkers,
        } => {
            let direct = state
                .attacked_player_this_turn
                .contains(&(seat, controller));
            let pw = include_planeswalkers
                && state
                    .attacked_planeswalker_controller_this_turn
                    .contains(&(seat, controller));
            i64::from(direct || pw).into()
        }
        TrackedPlayerStat::AttackedControllerLastTurn => i64::from(
            state
                .attacked_player_last_turn
                .contains(&(seat, controller)),
        )
        .into(),
        TrackedPlayerStat::IsOpponentOfController => {
            i64::from(state.is_opponent_of(participants, controller, seat)).into()
        }
        TrackedPlayerStat::OpponentsAttackedThisTurn => {
            let count = state
                .attacked_player_this_turn
                .iter()
                .filter(|&&(atk, def)| atk == seat && state.is_opponent_of(participants, seat, def))
                .count();
            RulesInteger::from_usize(count)
        }
        TrackedPlayerStat::AnyCounterPutOnControlledPermanentThisTurn(kind) => {
            let any = state
                .counters_put_by_controller_this_turn
                .iter()
                .any(|(&(_, s, k), &cnt)| s == seat && k == kind && cnt > 0);
            i64::from(any).into()
        }
        TrackedPlayerStat::CastSpellOrPutPermanentLastTurn => {
            i64::from(state.cast_spell_or_put_permanent_last_turn.contains(&seat)).into()
        }
        TrackedPlayerStat::DestroyedByControllerThisTurn => i64::from(
            state
                .destroyed_by_controller_this_turn
                .get(&seat)
                .copied()
                .unwrap_or(0),
        )
        .into(),
        TrackedPlayerStat::ReturnedToHandFromBattlefieldThisTurn => i64::from(
            state
                .returned_to_hand_from_bf_this_turn
                .get(&seat)
                .copied()
                .unwrap_or(0),
        )
        .into(),
        TrackedPlayerStat::EnteredUnderControlLastTurn => i64::from(
            state
                .entered_under_control_last_turn
                .get(&seat)
                .copied()
                .unwrap_or(0),
        )
        .into(),
        TrackedPlayerStat::CountPlayersMatching {
            opponents_only,
            metric,
            comparison,
            threshold,
        } => {
            let rhs = RulesInteger::from(i64::from(threshold));
            let count = participants
                .iter()
                .filter(|&&p| {
                    if !state.seats_within_roi(participants, controller, p) {
                        return false;
                    }
                    if opponents_only && !state.is_opponent_of(participants, seat, p) {
                        return false;
                    }
                    let lhs = match metric {
                        crate::program::PlayerCountMetric::HandSize => RulesInteger::from_usize(
                            cards
                                .iter()
                                .filter(|o| o.zone() == ObjectZone::Hand(p))
                                .count(),
                        ),
                        crate::program::PlayerCountMetric::GraveyardSize => {
                            RulesInteger::from_usize(cards.graveyard(p).len())
                        }
                        crate::program::PlayerCountMetric::Counter(kind) => state
                            .player_counters
                            .get(&kind)
                            .and_then(|m| m.get(&p))
                            .cloned()
                            .unwrap_or_else(|| 0.into()),
                    };
                    comparison.evaluate(&lhs, &rhs)
                })
                .count();
            RulesInteger::from_usize(count)
        }
        TrackedPlayerStat::PlayersLostGame => {
            RulesInteger::from_usize(state.players_who_lost_game.len())
        }
        TrackedPlayerStat::OpponentMaxTurnStat(stat) => {
            use crate::program::OpponentTurnStat;
            let mut max_val: RulesInteger = 0.into();
            for &opp in participants.iter().filter(|&&p| {
                state.seats_within_roi(participants, controller, p)
                    && state.is_opponent_of(participants, seat, p)
            }) {
                let val: RulesInteger = match stat {
                    OpponentTurnStat::Discarded => i64::from(
                        state
                            .cards_discarded_this_turn
                            .get(&opp)
                            .copied()
                            .unwrap_or(0),
                    )
                    .into(),
                    OpponentTurnStat::Sacrificed => i64::from(
                        state
                            .permanents_sacrificed_this_turn
                            .get(&opp)
                            .copied()
                            .unwrap_or(0),
                    )
                    .into(),
                    OpponentTurnStat::CastSpells => {
                        i64::from(state.spells_cast_this_turn.get(&opp).copied().unwrap_or(0))
                            .into()
                    }
                    OpponentTurnStat::DrewCards => i64::from(
                        state
                            .cards_drawn_this_turn_counts
                            .get(&opp)
                            .copied()
                            .unwrap_or(0),
                    )
                    .into(),
                    OpponentTurnStat::Attacked => {
                        i64::from(state.attacked_this_turn_players.contains(&opp)).into()
                    }
                    OpponentTurnStat::GainedLife => state
                        .life_gained_this_turn
                        .get(&opp)
                        .cloned()
                        .unwrap_or_else(|| 0.into()),
                    OpponentTurnStat::LostLife => state
                        .life_lost_this_turn
                        .get(&opp)
                        .cloned()
                        .unwrap_or_else(|| 0.into()),
                    OpponentTurnStat::PlayedLand => {
                        i64::from(state.lands_played_this_turn.get(&opp).copied().unwrap_or(0))
                            .into()
                    }
                    OpponentTurnStat::CreatureEntered => i64::from(
                        state
                            .creatures_entered_this_turn
                            .get(&opp)
                            .copied()
                            .unwrap_or(0),
                    )
                    .into(),
                    OpponentTurnStat::PermanentLeft => i64::from(
                        state
                            .permanents_left_battlefield_this_turn
                            .get(&opp)
                            .copied()
                            .unwrap_or(0),
                    )
                    .into(),
                    OpponentTurnStat::SearchedLibrary => {
                        i64::from(state.searched_library_this_turn.contains(&opp)).into()
                    }
                    OpponentTurnStat::DealtNoncombatDamageLastTurn => {
                        i64::from(state.dealt_noncombat_damage_last_turn.contains(&opp)).into()
                    }
                    OpponentTurnStat::AttackedControllerLastTurn => {
                        i64::from(state.attacked_player_last_turn.contains(&(opp, seat))).into()
                    }
                };
                if val > max_val {
                    max_val = val;
                }
            }
            max_val
        }
        TrackedPlayerStat::MaxDamageDealtBySingleSourceThisTurn => {
            state.max_damage_dealt_by_single_source_this_turn.clone()
        }
        TrackedPlayerStat::DealtCombatDamageSinceLastTurn => i64::from(
            state
                .players_dealt_combat_damage_since_last_turn
                .contains(&seat),
        )
        .into(),
        TrackedPlayerStat::PermanentEnteredFaceDownThisTurn => {
            i64::from(state.players_entered_face_down_this_turn.contains(&seat)).into()
        }
        TrackedPlayerStat::TurnedPermanentFaceUpThisTurn => {
            i64::from(state.players_turned_face_up_this_turn.contains(&seat)).into()
        }
        TrackedPlayerStat::DealtNoncombatDamageThisTurn => i64::from(
            state
                .players_dealt_noncombat_damage_this_turn
                .contains(&seat),
        )
        .into(),
        TrackedPlayerStat::UnlockedDoors => {
            let mut doors = 0usize;
            for (&obj_id, &rd) in &state.unlocked_doors {
                if cards.get(obj_id).is_some_and(|o| {
                    o.zone() == ObjectZone::Battlefield && o.controller() == Some(seat)
                }) {
                    doors += usize::from(rd.left) + usize::from(rd.right);
                }
            }
            RulesInteger::from_usize(doors)
        }
        TrackedPlayerStat::TurnDamageSourceCount {
            source_types,
            source_controlled_by_player,
            recipient_is_player,
            combat_only,
        } => {
            let mut sources = BTreeSet::new();
            for rec in &state.turn_damage_records {
                if !state.turn_damage_record_within_roi(participants, controller, rec, None) {
                    continue;
                }
                if combat_only && !rec.combat {
                    continue;
                }
                if source_controlled_by_player && rec.source_controller != Some(seat) {
                    continue;
                }
                if recipient_is_player && rec.target_player != Some(seat) {
                    continue;
                }
                if !source_types.is_empty() && (rec.source_types.bits() & source_types.bits()) == 0
                {
                    continue;
                }
                sources.insert(rec.source);
            }
            RulesInteger::from_usize(sources.len())
        }
        TrackedPlayerStat::SpellsCastWithSourceNameThisGame => {
            let count = source_names
                .map(|names| {
                    names
                        .iter()
                        .filter_map(|n| {
                            state
                                .spells_cast_names_this_game
                                .get(&(seat, n.as_str().to_string()))
                                .copied()
                        })
                        .max()
                        .unwrap_or(0)
                })
                .unwrap_or(0);
            i64::from(count).into()
        }
        TrackedPlayerStat::PermanentDealtExcessDamageThisTurn {
            card_types,
            opponents_only,
        } => {
            let matched = if opponents_only {
                state
                    .excess_damage_received_by_controller_this_turn
                    .iter()
                    .any(|(&ctrl, &mask)| {
                        state.seats_within_roi(participants, controller, ctrl)
                            && state.is_opponent_of(participants, seat, ctrl)
                            && (card_types.is_empty() || (mask.bits() & card_types.bits()) != 0)
                    })
            } else {
                state.seats_within_roi(participants, controller, seat)
                    && state
                        .excess_damage_received_by_controller_this_turn
                        .get(&seat)
                        .is_some_and(|&mask| {
                            card_types.is_empty() || (mask.bits() & card_types.bits()) != 0
                        })
            };
            i64::from(matched).into()
        }
        TrackedPlayerStat::AttackedThisStep => {
            i64::from(state.players_attacked_this_step.contains(&seat)).into()
        }
        TrackedPlayerStat::DistinctCompletedDungeons => i64::from(
            state
                .dungeons
                .get(&seat)
                .map_or(0, |d| d.completed_mask.count_ones()),
        )
        .into(),
    }
}

/// Count distinct source objects in `state.turn_damage_records` matching `source_filter`
/// that dealt damage (combat-only when `combat_only`) this turn to the allowed recipient(s).
#[allow(clippy::too_many_arguments)]
pub(crate) fn matching_turn_damage_source_totals(
    state: &CharacteristicState,
    participants: &[SeatId],
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    controller: SeatId,
    source_obj: ObjectId,
    source_filter: &ObjectFilter,
    allowed_players: Option<&BTreeSet<SeatId>>,
    allowed_objects: Option<&BTreeSet<ObjectId>>,
    combat_only: bool,
    active_player: Option<SeatId>,
    defending_player: Option<SeatId>,
) -> BTreeMap<ObjectId, u32> {
    let mut totals_by_source: BTreeMap<ObjectId, u32> = BTreeMap::new();
    for rec in &state.turn_damage_records {
        if !state.turn_damage_record_within_roi(participants, controller, rec, Some(objects)) {
            continue;
        }
        if combat_only && !rec.combat {
            continue;
        }
        if let Some(players) = allowed_players {
            let Some(tp) = rec.target_player else {
                continue;
            };
            if !players.contains(&tp) {
                continue;
            }
        }
        if let Some(objs) = allowed_objects {
            let Some(to) = rec.target_object else {
                continue;
            };
            if !objs.contains(&to) {
                continue;
            }
        }
        if turn_damage_record_matches_filter(
            state,
            participants,
            rec,
            objects,
            controller,
            source_obj,
            source_filter,
            active_player,
            defending_player,
        ) {
            let entry = totals_by_source.entry(rec.source).or_insert(0);
            *entry = entry.saturating_add(rec.amount);
        }
    }
    totals_by_source
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn count_matching_turn_damage_sources(
    state: &CharacteristicState,
    participants: &[SeatId],
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    controller: SeatId,
    source_obj: ObjectId,
    source_filter: &ObjectFilter,
    allowed_players: Option<&BTreeSet<SeatId>>,
    allowed_objects: Option<&BTreeSet<ObjectId>>,
    combat_only: bool,
    min_damage: u16,
    active_player: Option<SeatId>,
    defending_player: Option<SeatId>,
) -> usize {
    let totals_by_source = matching_turn_damage_source_totals(
        state,
        participants,
        objects,
        controller,
        source_obj,
        source_filter,
        allowed_players,
        allowed_objects,
        combat_only,
        active_player,
        defending_player,
    );
    let threshold = u32::from(min_damage.max(1));
    totals_by_source
        .values()
        .filter(|&&total| total >= threshold)
        .count()
}

/// Return the controller of the most recent source in `state.turn_damage_records` matching
/// `source_filter` that dealt damage (combat-only when `combat_only`) to a player in
/// `allowed_players` this turn (e.g. Suffocation).
#[allow(clippy::too_many_arguments)]
pub(crate) fn last_matching_turn_damage_source_controller(
    state: &CharacteristicState,
    participants: &[SeatId],
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    controller: SeatId,
    source_obj: ObjectId,
    source_filter: &ObjectFilter,
    allowed_players: &BTreeSet<SeatId>,
    combat_only: bool,
) -> Option<SeatId> {
    for rec in state.turn_damage_records.iter().rev() {
        if !state.turn_damage_record_within_roi(participants, controller, rec, Some(objects)) {
            continue;
        }
        if combat_only && !rec.combat {
            continue;
        }
        let Some(tp) = rec.target_player else {
            continue;
        };
        if !allowed_players.contains(&tp) {
            continue;
        }
        if turn_damage_record_matches_filter(
            state,
            participants,
            rec,
            objects,
            controller,
            source_obj,
            source_filter,
            None,
            None,
        ) {
            return rec.source_controller;
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn turn_damage_record_matches_filter(
    state: &CharacteristicState,
    participants: &[SeatId],
    rec: &crate::characteristics::TurnDamageRecord,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    controller: SeatId,
    source_obj: ObjectId,
    filter: &ObjectFilter,
    active_player: Option<SeatId>,
    defending_player: Option<SeatId>,
) -> bool {
    filter.iter_clauses().any(|clause| {
        if !clause.any_types.is_empty() && (rec.source_types.bits() & clause.any_types.bits()) == 0
        {
            return false;
        }
        if !clause.required_types.is_empty()
            && (rec.source_types.bits() & clause.required_types.bits())
                != clause.required_types.bits()
        {
            return false;
        }
        if !clause.forbidden_types.is_empty()
            && (rec.source_types.bits() & clause.forbidden_types.bits()) != 0
        {
            return false;
        }
        let owner = rec
            .source_owner
            .or_else(|| objects.get(&rec.source).map(|o| o.owner));
        match clause.controller {
            ControllerFilter::Any => {}
            ControllerFilter::You => {
                if rec.source_controller != Some(controller) {
                    return false;
                }
            }
            ControllerFilter::NotYou => {
                if rec.source_controller.is_none_or(|c| c == controller) {
                    return false;
                }
            }
            ControllerFilter::Opponent => {
                if rec
                    .source_controller
                    .is_none_or(|c| !state.is_opponent_of(participants, controller, c))
                {
                    return false;
                }
            }
            ControllerFilter::OpponentOf(Some(seat)) => {
                if rec
                    .source_controller
                    .is_none_or(|c| !state.is_opponent_of(participants, seat, c))
                {
                    return false;
                }
            }
            ControllerFilter::OwnerYou => {
                if owner != Some(controller) {
                    return false;
                }
            }
            ControllerFilter::OwnerOpponent => {
                if owner.is_none_or(|o| !state.is_opponent_of(participants, controller, o)) {
                    return false;
                }
            }
            ControllerFilter::Player(seat) => {
                if rec.source_controller != Some(seat) {
                    return false;
                }
            }
            ControllerFilter::ActivePlayer => {
                if active_player.is_none_or(|ap| rec.source_controller != Some(ap)) {
                    return false;
                }
            }
            ControllerFilter::DefendingPlayer => {
                if defending_player.is_none_or(|dp| rec.source_controller != Some(dp)) {
                    return false;
                }
            }
            ControllerFilter::YourTeam => {
                if rec.source_controller.is_none_or(|c| {
                    !crate::variants::are_teammates(&state.seat_teams, controller, c)
                }) {
                    return false;
                }
            }
            ControllerFilter::ChallengeDeck => {
                if state
                    .challenge_deck_seat
                    .is_none_or(|cd| rec.source_controller != Some(cd))
                {
                    return false;
                }
            }
            ControllerFilter::ChallengeHeroes => {
                if state
                    .challenge_deck_seat
                    .is_none_or(|cd| rec.source_controller.is_none_or(|c| c == cd))
                {
                    return false;
                }
            }
            ControllerFilter::RelatedPlayer
            | ControllerFilter::TargetPlayer
            | ControllerFilter::TargetOpponent
            | ControllerFilter::FirstTargetController
            | ControllerFilter::EnchantedPlayer
            | ControllerFilter::OpponentOf(None)
            | ControllerFilter::OtherOpponent
            | ControllerFilter::PlayerToLeft
            | ControllerFilter::PlayerToRight
            | ControllerFilter::PlayerToLeftOfLoopPlayer
            | ControllerFilter::PlayerToRightOfLoopPlayer
            | ControllerFilter::NextPlayerInDirection(_)
            | ControllerFilter::TargetPlayersTeam => return false,
        }
        match clause.owner {
            ControllerFilter::Any => {}
            ControllerFilter::You | ControllerFilter::OwnerYou => {
                if owner != Some(controller) {
                    return false;
                }
            }
            ControllerFilter::NotYou => {
                if owner.is_none_or(|o| o == controller) {
                    return false;
                }
            }
            ControllerFilter::Opponent | ControllerFilter::OwnerOpponent => {
                if owner.is_none_or(|o| !state.is_opponent_of(participants, controller, o)) {
                    return false;
                }
            }
            ControllerFilter::OpponentOf(Some(seat)) => {
                if owner.is_none_or(|o| !state.is_opponent_of(participants, seat, o)) {
                    return false;
                }
            }
            ControllerFilter::Player(seat) => {
                if owner != Some(seat) {
                    return false;
                }
            }
            ControllerFilter::ActivePlayer => {
                if active_player.is_none_or(|ap| owner != Some(ap)) {
                    return false;
                }
            }
            ControllerFilter::DefendingPlayer => {
                if defending_player.is_none_or(|dp| owner != Some(dp)) {
                    return false;
                }
            }
            ControllerFilter::YourTeam => {
                if owner.is_none_or(|o| {
                    !crate::variants::are_teammates(&state.seat_teams, controller, o)
                }) {
                    return false;
                }
            }
            ControllerFilter::ChallengeDeck => {
                if state.challenge_deck_seat.is_none_or(|cd| owner != Some(cd)) {
                    return false;
                }
            }
            ControllerFilter::ChallengeHeroes => {
                if state
                    .challenge_deck_seat
                    .is_none_or(|cd| owner.is_none_or(|o| o == cd))
                {
                    return false;
                }
            }
            ControllerFilter::RelatedPlayer
            | ControllerFilter::TargetPlayer
            | ControllerFilter::TargetOpponent
            | ControllerFilter::FirstTargetController
            | ControllerFilter::EnchantedPlayer
            | ControllerFilter::OpponentOf(None)
            | ControllerFilter::OtherOpponent
            | ControllerFilter::PlayerToLeft
            | ControllerFilter::PlayerToRight
            | ControllerFilter::PlayerToLeftOfLoopPlayer
            | ControllerFilter::PlayerToRightOfLoopPlayer
            | ControllerFilter::NextPlayerInDirection(_)
            | ControllerFilter::TargetPlayersTeam => return false,
        }
        match clause.source_relation {
            SourceRelation::Any => {}
            SourceRelation::SelfObject => {
                if rec.source != source_obj {
                    return false;
                }
            }
            SourceRelation::OtherThanAbilitySource | SourceRelation::OtherThanTriggerSource => {
                if rec.source == source_obj {
                    return false;
                }
            }
            SourceRelation::AttachedToSelf => {
                let host = objects
                    .get(&source_obj)
                    .and_then(|o| o.attached_to)
                    .and_then(|t| match t {
                        crate::targets::TargetRef::Object(oid) => Some(oid),
                        _ => None,
                    });
                if Some(rec.source) != host {
                    return false;
                }
            }
            _ => return false,
        }
        if clause.color != crate::program::ObjectColorFilter::Any {
            let mut cset = BTreeSet::new();
            for c in [
                Color::White,
                Color::Blue,
                Color::Black,
                Color::Red,
                Color::Green,
            ] {
                if rec.source_colors.contains(c) {
                    cset.insert(c);
                }
            }
            if !clause.color.matches(&cset) {
                return false;
            }
        }
        if clause.subtypes != crate::program::SubtypeFilter::Any
            && clause.subtypes.matches_sets(
                &rec.source_subtypes,
                &BTreeSet::new(),
                &BTreeSet::new(),
                &BTreeSet::new(),
                &BTreeSet::new(),
                &BTreeSet::new(),
                false,
            ) != Some(true)
        {
            return false;
        }
        true
    })
}

pub(crate) fn is_seat_currently_way_behind(
    seat: SeatId,
    participants: &[SeatId],
    life: Option<&crate::life::LifeState>,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    cards: &GameObjects,
    seat_teams: &BTreeMap<SeatId, crate::variants::TeamId>,
) -> bool {
    let my_life = life.and_then(|l| l.get(seat));
    let my_creatures = objects
        .values()
        .filter(|o| {
            o.zone == ObjectZone::Battlefield && o.controller == Some(seat) && o.is_creature()
        })
        .count();
    let my_hand = cards
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .count();
    for &opp in participants {
        if crate::variants::are_teammates(seat_teams, seat, opp) {
            continue;
        }
        if let (Some(ml), Some(ol)) = (my_life, life.and_then(|l| l.get(opp)))
            && *ol >= ml.plus(&RulesInteger::from(10))
        {
            return true;
        }
        let opp_creatures = objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Battlefield && o.controller == Some(opp) && o.is_creature()
            })
            .count();
        if opp_creatures >= my_creatures.saturating_add(3) {
            return true;
        }
        let opp_hand = cards
            .iter()
            .filter(|o| o.zone() == ObjectZone::Hand(opp))
            .count();
        if opp_hand >= my_hand.saturating_add(3) {
            return true;
        }
    }
    false
}

pub(crate) fn eval_object_stat(
    p: &ObjectCharacteristics,
    stat: FilterStatKind,
    mana_value: impl FnOnce() -> Option<RulesInteger>,
) -> Option<RulesInteger> {
    match stat {
        FilterStatKind::Power => p
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.power.clone()),
        FilterStatKind::Toughness => p
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.toughness.clone()),
        FilterStatKind::ManaValue => mana_value(),
        FilterStatKind::TotalPowerAndToughness => p
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.power.plus(&pt.derived.toughness)),
        FilterStatKind::ObjectControllerGraveyardSize
        | FilterStatKind::ObjectControllerLandCount
        | FilterStatKind::ObjectControllerCombatDamageSourcesOfSubtype(_) => None,
        FilterStatKind::Const(n) => Some(RulesInteger::from(i64::from(n))),
        FilterStatKind::ColorCount => Some(RulesInteger::from_usize(p.current_colors.len())),
        FilterStatKind::IsModal | FilterStatKind::Loyalty => None,
    }
}

pub(crate) fn program_color_mana_symbols(
    program: &Program,
    colors: crate::program::ColorMask,
) -> usize {
    let matches_mana = |mt: crate::mana::ManaType| match mt {
        crate::mana::ManaType::White => colors.contains(Color::White),
        crate::mana::ManaType::Blue => colors.contains(Color::Blue),
        crate::mana::ManaType::Black => colors.contains(Color::Black),
        crate::mana::ManaType::Red => colors.contains(Color::Red),
        crate::mana::ManaType::Green => colors.contains(Color::Green),
        crate::mana::ManaType::Colourless => colors.is_empty(),
    };
    let mut total: usize = 0;
    let cost = program.printed_mana_cost();
    if let Some(cost) = cost {
        for (mt, cnt) in &cost.required {
            if matches_mana(*mt) {
                total = total.saturating_add(cnt.to_usize().unwrap_or(0));
            }
        }
    }
    for hybrid in &program.hybrid_symbols {
        let first_match = matches_mana(hybrid.first);
        let second_match = matches!(
            hybrid.alternative,
            crate::mana::HybridAlternative::Mana(mt)
                | crate::mana::HybridAlternative::ManaOrTwoLife(mt)
                if matches_mana(mt)
        );
        if first_match || second_match {
            total = total.saturating_add(1);
        }
    }
    total
}

pub(crate) fn objects_share_property(
    cand: &ObjectCharacteristics,
    reference: &ObjectCharacteristics,
    property: SharedObjectProperty,
    name_rules: &NameRules,
    controller: SeatId,
    combat: Option<&CombatState>,
    state: Option<&CharacteristicState>,
) -> bool {
    match property {
        SharedObjectProperty::Color => cand
            .current_colors
            .iter()
            .any(|c| reference.current_colors.contains(c)),
        SharedObjectProperty::CardType => cand
            .current_types
            .iter()
            .any(|t| reference.current_types.contains(t)),
        SharedObjectProperty::PermanentType => cand.current_types.iter().any(|t| {
            crate::program::CardTypeMask::PERMANENT.contains(*t)
                && reference.current_types.contains(t)
        }),
        SharedObjectProperty::CreatureType => cand
            .current_creature_subtypes
            .iter()
            .any(|t| reference.current_creature_subtypes.contains(t)),
        SharedObjectProperty::LandType => !cand
            .current_land_subtypes
            .is_disjoint(&reference.current_land_subtypes),
        SharedObjectProperty::Name => {
            !cand.current_names.is_empty()
                && name_rules.shares_name(&cand.current_names, &reference.current_names)
        }
        SharedObjectProperty::ManaValue => cand.defined.mana_value == reference.defined.mana_value,
        SharedObjectProperty::Controller => {
            cand.controller.is_some() && cand.controller == reference.controller
        }
        SharedObjectProperty::CanEnchant => {
            cand.object != reference.object
                && matches!(
                    &cand.attachment_kind,
                    Some(crate::attachment::AttachmentKind::Aura(restriction))
                        if restriction.permits(
                            reference,
                            cand.controller.unwrap_or(controller),
                            state.map(|s| &s.seat_teams),
                        )
                )
        }
        SharedObjectProperty::CanBeEnchantedBy => {
            cand.object != reference.object
                && matches!(
                    &reference.attachment_kind,
                    Some(crate::attachment::AttachmentKind::Aura(restriction))
                        if restriction.permits(
                            cand,
                            reference.controller.unwrap_or(controller),
                            state.map(|s| &s.seat_teams),
                        )
                )
        }
        SharedObjectProperty::AttackedTarget => combat.is_some_and(|c| {
            let Some(cand_atk) = c.attacker(cand.object) else {
                return false;
            };
            let Some(ref_atk) = c.attacker(reference.object) else {
                return false;
            };
            match (
                cand_atk.defending_planeswalker(),
                ref_atk.defending_planeswalker(),
            ) {
                (Some(a), Some(b)) => a == b,
                (None, None) => cand_atk.defender() == ref_atk.defender(),
                _ => false,
            }
        }),
        SharedObjectProperty::AttachedBy => {
            reference.attached_to == Some(TargetRef::Object(cand.object))
        }
        SharedObjectProperty::PutOntoBattlefieldWith => state.is_some_and(|st| {
            st.linked_put_onto_battlefield
                .get(&reference.object)
                .is_some_and(|list| list.contains(&cand.object))
        }),
        SharedObjectProperty::SoleBlockerThisCombat => state.is_some_and(|st| {
            st.turn_block_records
                .iter()
                .any(|r| r.blocker == reference.object && r.attacker == cand.object)
                && !st
                    .turn_block_records
                    .iter()
                    .any(|r| r.blocker != reference.object && r.attacker == cand.object)
        }),
        SharedObjectProperty::ExactColorSet => cand.current_colors == reference.current_colors,
        SharedObjectProperty::PairedWith => cand.paired_with == Some(reference.object),
        SharedObjectProperty::Artist => cand
            .printing_metadata
            .as_deref()
            .and_then(|m| m.artist.as_deref())
            .zip(
                reference
                    .printing_metadata
                    .as_deref()
                    .and_then(|m| m.artist.as_deref()),
            )
            .is_some_and(|(a, b)| !a.trim().is_empty() && a.trim().eq_ignore_ascii_case(b.trim())),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_relation_predicate(
    cand: &ObjectCharacteristics,
    refs: &[&ObjectCharacteristics],
    pred: crate::program::ObjectRelationPredicate,
    name_rules: &NameRules,
    controller: SeatId,
    combat: Option<&CombatState>,
    state: Option<&CharacteristicState>,
) -> bool {
    if refs.is_empty() {
        return pred.negated
            && matches!(
                pred.reference,
                RelationReference::BattlefieldMatching { .. }
                    | RelationReference::GraveyardMatching { .. }
                    | RelationReference::AnyTopLibraryCard
            );
    }
    if pred.match_all {
        refs.iter().all(|r| {
            let shared = objects_share_property(
                cand,
                r,
                pred.property,
                name_rules,
                controller,
                combat,
                state,
            );
            if pred.negated { !shared } else { shared }
        })
    } else if pred.negated {
        // Negated existential: does NOT share `property` with any reference object.
        refs.iter().all(|r| {
            !objects_share_property(
                cand,
                r,
                pred.property,
                name_rules,
                controller,
                combat,
                state,
            )
        })
    } else {
        refs.iter().any(|r| {
            objects_share_property(
                cand,
                r,
                pred.property,
                name_rules,
                controller,
                combat,
                state,
            )
        })
    }
}

/// Evaluate [`super::PermanentSelector::extra_filter`] against a candidate object during
/// characteristic layer evaluation, unifying `ObjectFilter` predicates (`turn_history`,
/// `relation_predicate`, `GREATEST_*`/`LEAST_*` stat flags, etc.) for static selectors.
#[allow(clippy::too_many_arguments)]
pub(crate) fn matches_selector_extra_filter(
    filter: ObjectFilter,
    id: ObjectId,
    p: &ObjectCharacteristics,
    source: ObjectId,
    controller: SeatId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    battlefield: &BTreeSet<ObjectId>,
    name_rules: &NameRules,
    combat: Option<&CombatState>,
    state: Option<&CharacteristicState>,
    cards: Option<&GameObjects>,
) -> bool {
    filter.any_clause(|clause| {
        if !matches_selector_extra_flags(
            clause.flags,
            id,
            p,
            source,
            controller,
            objects,
            battlefield,
            name_rules,
            combat,
            state,
            cards,
        ) {
            return false;
        }
        if !matches_object_filter_state_flags(
            clause.flags,
            clause.turn_history,
            clause.graveyard_position,
            id,
            p,
            controller,
            state,
            combat,
            cards,
            Some(objects),
        ) {
            return false;
        }
        if matches!(
            clause.turn_history,
            Some(
                crate::program::ObjectTurnHistory::CrewedSourceThisTurn
                    | crate::program::ObjectTurnHistory::TappedForSourceAbilitiesThisTurn
            )
        ) && !state.is_some_and(|st| {
            st.crewed_by_this_turn
                .get(&source)
                .is_some_and(|set| set.contains(&id))
        }) {
            return false;
        }
        if let Some(crate::program::ObjectTurnHistory::NthSpellCastThisTurn {
            ordinal,
            card_types,
            subtype,
        }) = clause.turn_history
        {
            let target_ord = usize::from(ordinal);
            let obj_card = cards.and_then(|c| c.get(id)).and_then(|c| c.card_id());
            let ok = target_ord > 0
                && state.is_some_and(|st| {
                    p.controller
                        .and_then(|ctrl| st.cast_spells_this_turn.get(&ctrl))
                        .is_some_and(|records| {
                            let mut matched_idx = 0usize;
                            for rec in records {
                                if !card_types.is_empty()
                                    && (rec.types.bits() & card_types.bits()) != card_types.bits()
                                {
                                    continue;
                                }
                                if let Some(sub) = subtype
                                    && !rec.subtypes.contains(&sub)
                                {
                                    continue;
                                }
                                matched_idx = matched_idx.saturating_add(1);
                                if rec.object == id || (obj_card.is_some() && obj_card == rec.card)
                                {
                                    return matched_idx == target_ord;
                                }
                            }
                            false
                        })
                });
            if !ok {
                return false;
            }
        }
        if matches!(
            clause.turn_history,
            Some(
                crate::program::ObjectTurnHistory::AttackingMostLifePlayer
                    | crate::program::ObjectTurnHistory::AttackingOpponentWithMostLife
                    | crate::program::ObjectTurnHistory::AttackedLoopPlayer
                    | crate::program::ObjectTurnHistory::BlockedOrBlockedByTargetThisTurn
            )
        ) {
            return false;
        }
        if clause
            .flags
            .contains(ObjectFilterFlags::GREATEST_MANA_VALUE)
        {
            let my_mv = &p.defined.mana_value;
            let global = clause
                .flags
                .contains(ObjectFilterFlags::GREATEST_STAT_GLOBAL);
            let per_ctrl = clause
                .flags
                .contains(ObjectFilterFlags::GREATEST_STAT_PER_CONTROLLER);
            let opponents = clause
                .flags
                .contains(ObjectFilterFlags::GREATEST_STAT_OPPONENTS);
            let max_mv = battlefield
                .iter()
                .filter_map(|oid| objects.get(oid))
                .filter(|o| {
                    (clause.any_types.is_empty() || clause.any_types.matches_any(&o.current_types))
                        && clause.required_types.matches_all(&o.current_types)
                        && clause.forbidden_types.matches_none(&o.current_types)
                        && (!per_ctrl || o.controller == p.controller)
                        && (!opponents
                            || o.controller.is_some_and(|c| {
                                c != controller
                                    && !state.is_some_and(|st| {
                                        crate::variants::are_teammates(
                                            &st.seat_teams,
                                            controller,
                                            c,
                                        )
                                    })
                            }))
                        && (global || per_ctrl || opponents || o.controller == Some(controller))
                })
                .map(|o| &o.defined.mana_value)
                .max();
            if max_mv != Some(my_mv) {
                return false;
            }
        }
        if let Some(da) = clause.draft_or_agenda() {
            use crate::program::DraftOrAgendaFilter;
            let matched = state.is_some_and(|st| match da {
                DraftOrAgendaFilter::NotedCardName(key) => p.current_names.iter().any(|n| {
                    st.draft_notes
                        .has_noted_card_name(controller, key.as_str(), n.as_str())
                }),
                DraftOrAgendaFilter::NotedCreatureType(key) => {
                    st.draft_notes.has_noted_creature_type(
                        controller,
                        key.as_str(),
                        &p.current_creature_subtypes,
                    )
                }
                DraftOrAgendaFilter::DraftColors(key) => {
                    let mask = st.draft_notes.noted_colors(controller, key.as_str());
                    p.current_colors.iter().any(|c| mask.contains(*c))
                }
                DraftOrAgendaFilter::ExiledWithCardsNamed(key) => st
                    .draft_notes
                    .is_exiled_with_named(controller, key.as_str(), id),
                DraftOrAgendaFilter::SourceDoubleAgendaAnyName
                | DraftOrAgendaFilter::SourceDoubleAgendaOtherName => {
                    let first = st.named_cards.get(&source);
                    let second = st.second_named_cards.get(&source);
                    first.is_some_and(|n| {
                        p.current_names
                            .iter()
                            .any(|cn| cn.as_str().eq_ignore_ascii_case(n))
                    }) || second.is_some_and(|n| {
                        p.current_names
                            .iter()
                            .any(|cn| cn.as_str().eq_ignore_ascii_case(n))
                    })
                }
                DraftOrAgendaFilter::TouchedBySourceFlip => st
                    .last_physical_flip_touched
                    .get(&source)
                    .is_some_and(|touched| touched.contains(&id)),
                other => st.matches_extended_draft_filter(other, p, Some(source), None, None),
            });
            if !matched {
                return false;
            }
        }
        if let Some(rel_pred) = clause.relation_predicate {
            let mut refs: Vec<&ObjectCharacteristics> = Vec::new();
            match rel_pred.reference {
                RelationReference::Source => {
                    if let Some(o) = objects.get(&source) {
                        refs.push(o);
                    }
                }
                RelationReference::AttachedHost => {
                    if let Some(o) = objects.get(&source).and_then(|s| match s.attached_to {
                        Some(TargetRef::Object(host_id)) => objects.get(&host_id),
                        _ => None,
                    }) {
                        refs.push(o);
                    }
                }
                RelationReference::ControllerTopLibraryCard => {
                    if let Some(top_id) = cards.and_then(|c| c.library(controller).first().copied())
                        && let Some(o) = objects.get(&top_id)
                    {
                        refs.push(o);
                    }
                }
                RelationReference::AnyTopLibraryCard => {
                    if let Some(c) = cards {
                        for top_id in c.top_library_cards() {
                            if let Some(o) = objects.get(&top_id)
                                && state.is_none_or(|st| {
                                    st.object_within_roi(
                                        &st.roi_turn_start_seats,
                                        controller,
                                        o.object,
                                        o.controller,
                                        o.owner,
                                    )
                                })
                            {
                                refs.push(o);
                            }
                        }
                    }
                }
                RelationReference::AnotherBattlefieldPermanent => {
                    for (oid, o) in objects {
                        if *oid != id
                            && o.zone == ObjectZone::Battlefield
                            && state.is_none_or(|st| {
                                st.object_within_roi(
                                    &st.roi_turn_start_seats,
                                    controller,
                                    o.object,
                                    o.controller,
                                    o.owner,
                                )
                            })
                        {
                            refs.push(o);
                        }
                    }
                }
                RelationReference::AnotherSameControllerPermanent => {
                    for (oid, o) in objects {
                        if *oid != id
                            && o.zone == ObjectZone::Battlefield
                            && p.controller.is_some()
                            && o.controller == p.controller
                            && state.is_none_or(|st| {
                                st.object_within_roi(
                                    &st.roi_turn_start_seats,
                                    controller,
                                    o.object,
                                    o.controller,
                                    o.owner,
                                )
                            })
                        {
                            refs.push(o);
                        }
                    }
                }
                RelationReference::BattlefieldMatching {
                    card_type,
                    controller: ref_ctrl,
                    exclude_self,
                } => {
                    for (oid, o) in objects {
                        if o.zone != ObjectZone::Battlefield || (exclude_self && *oid == id) {
                            continue;
                        }
                        if state.is_some_and(|st| {
                            !st.object_within_roi(
                                &st.roi_turn_start_seats,
                                controller,
                                o.object,
                                o.controller,
                                o.owner,
                            )
                        }) {
                            continue;
                        }
                        if let Some(ct) = card_type
                            && !o.current_types.contains(&ct)
                        {
                            continue;
                        }
                        let ctrl_ok = match ref_ctrl {
                            ControllerFilter::Any => true,
                            ControllerFilter::You => o.controller == Some(controller),
                            ControllerFilter::Opponent => o.controller.is_some_and(|c| {
                                c != controller
                                    && !state.is_some_and(|st| {
                                        crate::variants::are_teammates(
                                            &st.seat_teams,
                                            controller,
                                            c,
                                        )
                                    })
                            }),
                            ControllerFilter::Player(seat) => o.controller == Some(seat),
                            _ => false,
                        };
                        if ctrl_ok {
                            refs.push(o);
                        }
                    }
                }
                RelationReference::GraveyardMatching {
                    card_type,
                    owner: ref_owner,
                } => {
                    for o in objects.values() {
                        let ObjectZone::Graveyard(gy_owner) = o.zone else {
                            continue;
                        };
                        if state.is_some_and(|st| {
                            !st.object_within_roi(
                                &st.roi_turn_start_seats,
                                controller,
                                o.object,
                                o.controller,
                                o.owner,
                            )
                        }) {
                            continue;
                        }
                        if let Some(ct) = card_type
                            && !o.current_types.contains(&ct)
                        {
                            continue;
                        }
                        let owner_ok = match ref_owner {
                            ControllerFilter::Any => true,
                            ControllerFilter::You => gy_owner == controller,
                            ControllerFilter::Opponent => {
                                gy_owner != controller
                                    && !state.is_some_and(|st| {
                                        crate::variants::are_teammates(
                                            &st.seat_teams,
                                            controller,
                                            gy_owner,
                                        )
                                    })
                            }
                            ControllerFilter::Player(seat) => gy_owner == seat,
                            _ => false,
                        };
                        if owner_ok {
                            refs.push(o);
                        }
                    }
                }
                RelationReference::TriggerSubject
                | RelationReference::Target
                | RelationReference::LastMoved
                | RelationReference::Bound(_)
                | RelationReference::AnotherInLastMoved
                | RelationReference::AnotherInBound(_)
                | RelationReference::SpellCastThisTurn
                | RelationReference::ExiledWithSource
                | RelationReference::ConvokedSource
                | RelationReference::SplicedOntoTargetSpell => {}
            }
            if !eval_relation_predicate(p, &refs, rel_pred, name_rules, controller, combat, None) {
                return false;
            }
        }
        if let Some(substr) = clause.name_contains
            && !substr.matches_with_rules(&p.current_names, name_rules)
        {
            return false;
        }
        let excluded = BTreeSet::new();
        let mut static_clause = *clause;
        static_clause.clear_exact_name();
        static_clause.name_contains = None;
        static_clause
            .matches_static_characteristics(p, &excluded, || Some(p.defined.mana_value.clone()))
    })
}

/// Aggregate per-player numeric results according to [`crate::program::TurnEventAggregate`].
pub(crate) fn aggregate_turn_event_values(
    values: impl IntoIterator<Item = RulesInteger>,
    aggregate: crate::program::TurnEventAggregate,
) -> RulesInteger {
    use crate::program::TurnEventAggregate;
    match aggregate {
        TurnEventAggregate::Sum => values
            .into_iter()
            .fold(RulesInteger::from(0), |acc, v| acc.plus(&v)),
        TurnEventAggregate::Max => values
            .into_iter()
            .max()
            .unwrap_or_else(|| RulesInteger::from(0)),
        TurnEventAggregate::Min => values
            .into_iter()
            .min()
            .unwrap_or_else(|| RulesInteger::from(0)),
        TurnEventAggregate::CountAtLeast(threshold) => {
            let min_val = RulesInteger::from(i64::from(threshold));
            let count = values.into_iter().filter(|v| v >= &min_val).count();
            RulesInteger::from_usize(count)
        }
    }
}

/// Check whether a [`crate::characteristics::TurnDamageRecord`] matches an optional source [`ObjectFilter`].
pub(crate) fn matches_turn_damage_record(
    rec: &crate::characteristics::TurnDamageRecord,
    filter: Option<&ObjectFilter>,
    controller: SeatId,
    ability_source: Option<ObjectId>,
    opponents: &[SeatId],
    seat_teams: &BTreeMap<SeatId, crate::variants::TeamId>,
    source_names: Option<&spellwake_contracts::names::ObjectNames>,
) -> bool {
    let Some(filter) = filter else {
        return true;
    };
    filter.any_clause(|&clause| {
        if matches!(
            clause.source_relation,
            SourceRelation::OtherThanAbilitySource | SourceRelation::OtherThanTriggerSource
        ) && ability_source == Some(rec.source)
        {
            return false;
        }
        let ctrl_ok = match clause.controller {
            ControllerFilter::Any => true,
            ControllerFilter::You => rec.source_controller == Some(controller),
            ControllerFilter::Opponent => rec
                .source_controller
                .is_some_and(|c| opponents.contains(&c)),
            ControllerFilter::NotYou => rec.source_controller != Some(controller),
            ControllerFilter::YourTeam => rec
                .source_controller
                .is_some_and(|c| crate::variants::are_teammates(seat_teams, controller, c)),
            ControllerFilter::OwnerYou => rec.source_owner == Some(controller),
            ControllerFilter::OwnerOpponent => {
                rec.source_owner.is_some_and(|o| opponents.contains(&o))
            }
            ControllerFilter::Player(seat) => rec.source_controller == Some(seat),
            ControllerFilter::RelatedPlayer
            | ControllerFilter::TargetPlayer
            | ControllerFilter::TargetOpponent
            | ControllerFilter::ActivePlayer
            | ControllerFilter::DefendingPlayer
            | ControllerFilter::FirstTargetController
            | ControllerFilter::EnchantedPlayer
            | ControllerFilter::OpponentOf(_)
            | ControllerFilter::OtherOpponent
            | ControllerFilter::PlayerToLeft
            | ControllerFilter::PlayerToRight
            | ControllerFilter::PlayerToLeftOfLoopPlayer
            | ControllerFilter::PlayerToRightOfLoopPlayer
            | ControllerFilter::NextPlayerInDirection(_)
            | ControllerFilter::ChallengeDeck
            | ControllerFilter::ChallengeHeroes
            | ControllerFilter::TargetPlayersTeam => false,
        };
        let owner_ok = match clause.owner {
            ControllerFilter::Any => true,
            ControllerFilter::You | ControllerFilter::OwnerYou => {
                rec.source_owner == Some(controller)
            }
            ControllerFilter::NotYou => rec.source_owner != Some(controller),
            ControllerFilter::Opponent | ControllerFilter::OwnerOpponent => {
                rec.source_owner.is_some_and(|o| opponents.contains(&o))
            }
            ControllerFilter::YourTeam => rec
                .source_owner
                .is_some_and(|o| crate::variants::are_teammates(seat_teams, controller, o)),
            ControllerFilter::Player(seat) => rec.source_owner == Some(seat),
            ControllerFilter::EnchantedPlayer
            | ControllerFilter::RelatedPlayer
            | ControllerFilter::TargetPlayer
            | ControllerFilter::TargetOpponent
            | ControllerFilter::ActivePlayer
            | ControllerFilter::DefendingPlayer
            | ControllerFilter::FirstTargetController
            | ControllerFilter::OpponentOf(_)
            | ControllerFilter::OtherOpponent
            | ControllerFilter::PlayerToLeft
            | ControllerFilter::PlayerToRight
            | ControllerFilter::PlayerToLeftOfLoopPlayer
            | ControllerFilter::PlayerToRightOfLoopPlayer
            | ControllerFilter::NextPlayerInDirection(_)
            | ControllerFilter::ChallengeDeck
            | ControllerFilter::ChallengeHeroes
            | ControllerFilter::TargetPlayersTeam => false,
        };
        if !ctrl_ok || !owner_ok {
            return false;
        }
        let mut compact_clause = clause;
        if let Some(exact) = compact_clause.take_exact_name()
            && !source_names.is_some_and(|names| exact.matches_exact_names(names))
        {
            return false;
        }
        if let Some(substr) = compact_clause.name_contains.take()
            && !source_names.is_some_and(|names| substr.matches_names(names))
        {
            return false;
        }
        if let Some(expansion) = compact_clause.originally_printed_in_expansion.take()
            && !source_names.is_some_and(|names| expansion.matches_object_names(names))
        {
            return false;
        }
        if let Some(name_rule) = compact_clause.name_rule.take()
            && !source_names.is_some_and(|names| name_rule.matches_static(names).unwrap_or(false))
        {
            return false;
        }
        matches_compact_clause(
            compact_clause,
            rec.source_types,
            rec.source_colors,
            crate::program::SupertypeMask::EMPTY,
            &rec.source_subtypes,
            None,
        )
    })
}

/// Check whether `id` satisfies an [`crate::program::EntryProvenanceKind`] against `state`.
pub(crate) fn object_satisfies_entry_provenance(
    state: &CharacteristicState,
    objects: Option<&BTreeMap<ObjectId, ObjectCharacteristics>>,
    id: ObjectId,
    kind: crate::program::EntryProvenanceKind,
) -> bool {
    use crate::program::{EntryProvenanceKind, SourceZoneFilter, SourceZoneKind};
    let was_cast = state.cast_summaries.contains_key(&id)
        || state.cast_by_controller_objects.contains(&id)
        || state.cast_from_hand_objects.contains(&id);
    match kind {
        EntryProvenanceKind::WasCast => was_cast,
        EntryProvenanceKind::WasCastWithMana => {
            was_cast
                && state
                    .cast_summaries
                    .get(&id)
                    .is_some_and(|s| s.total_mana.is_positive())
        }
        EntryProvenanceKind::EnteredOrCastFrom(zone) => match zone {
            SourceZoneKind::Graveyard => {
                state.entered_from_graveyard_objects.contains(&id)
                    || state.entered_from_graveyard.contains(&id)
                    || state.entered_from_zone.get(&id) == Some(&SourceZoneFilter::Graveyard)
                    || state
                        .cast_summaries
                        .get(&id)
                        .is_some_and(|s| s.cast_from_graveyard)
            }
            SourceZoneKind::Exile => {
                state.entered_from_exile_objects.contains(&id)
                    || state.entered_from_zone.get(&id) == Some(&SourceZoneFilter::Exile)
                    || state
                        .cast_summaries
                        .get(&id)
                        .is_some_and(|s| s.cast_from_exile)
            }
            SourceZoneKind::Hand => {
                state.cast_from_hand_objects.contains(&id)
                    || state.entered_from_zone.get(&id) == Some(&SourceZoneFilter::Hand)
            }
            SourceZoneKind::Library => {
                state.entered_from_zone.get(&id) == Some(&SourceZoneFilter::YourLibrary)
            }
            SourceZoneKind::Battlefield => {
                state.entered_from_zone.get(&id) == Some(&SourceZoneFilter::Battlefield)
            }
            SourceZoneKind::Command | SourceZoneKind::Stack => false,
        },
        EntryProvenanceKind::DevouredCreature => state.devoured_count(id) > 0,
        EntryProvenanceKind::WasCastWithSnowManaOfOwnColor => {
            state.cast_summaries.get(&id).is_some_and(|s| {
                s.mana_by_source_trait
                    .get(&crate::program::ManaSourceTrait::Snow)
                    .is_some_and(RulesInteger::is_positive)
                    && objects
                        .and_then(|map| map.get(&id))
                        .is_some_and(|o| !s.colors_spent.is_disjoint(&o.current_colors))
            })
        }
    }
}

fn eval_world_turn_event_query(
    ctx: &WorldEvalCtx<'_>,
    query: &crate::program::TurnEventQuery,
) -> RulesInteger {
    use crate::program::{SourceZoneFilter, TurnEventMetric};
    let seats = resolve_world_affected_players(ctx, query.players);
    let opponents: Vec<SeatId> = ctx
        .participants
        .iter()
        .copied()
        .filter(|&p| {
            ctx.state
                .is_opponent_of(ctx.participants, ctx.controller, p)
        })
        .collect();
    let per_seat = |seat: SeatId| -> RulesInteger {
        match &query.metric {
            TurnEventMetric::LifeLost => ctx
                .state
                .life_lost_this_turn
                .get(&seat)
                .cloned()
                .unwrap_or_else(|| 0.into()),
            TurnEventMetric::LifeGained => ctx
                .state
                .life_gained_this_turn
                .get(&seat)
                .cloned()
                .unwrap_or_else(|| 0.into()),
            TurnEventMetric::CardsDrawn => ctx
                .state
                .cards_drawn_this_turn_counts
                .get(&seat)
                .copied()
                .map_or_else(|| 0.into(), |n| RulesInteger::from(i64::from(n))),
            TurnEventMetric::CardsDiscarded => ctx
                .state
                .cards_discarded_this_turn
                .get(&seat)
                .copied()
                .map_or_else(|| 0.into(), |n| RulesInteger::from(i64::from(n))),
            TurnEventMetric::CardsCycled => ctx
                .state
                .cards_cycled_this_turn
                .get(&seat)
                .copied()
                .map_or_else(|| 0.into(), |n| RulesInteger::from(i64::from(n))),
            TurnEventMetric::CompletedNamedDungeon(dungeon) => {
                let done = ctx
                    .state
                    .dungeons
                    .get(&seat)
                    .is_some_and(|p| (p.completed_mask & dungeon.completed_bit()) != 0);
                i64::from(done).into()
            }
            TurnEventMetric::DamageDealtToPlayer {
                combat_only,
                noncombat_only,
                source_filter,
                any_recipient,
            } => {
                if !*any_recipient && !*combat_only && !*noncombat_only && source_filter.is_none() {
                    let dmg = ctx
                        .state
                        .damage_dealt_to_player_this_turn
                        .get(&seat)
                        .copied()
                        .unwrap_or(0);
                    RulesInteger::from(i64::from(dmg))
                } else {
                    let sum: u64 = ctx
                        .state
                        .turn_damage_records
                        .iter()
                        .filter(|rec| {
                            ctx.state.turn_damage_record_within_roi(
                                ctx.participants,
                                ctx.controller,
                                rec,
                                Some(ctx.objects),
                            ) && (*any_recipient || rec.target_player == Some(seat))
                                && (!*combat_only || rec.combat)
                                && (!*noncombat_only || !rec.combat)
                                && matches_turn_damage_record(
                                    rec,
                                    source_filter.as_deref(),
                                    ctx.controller,
                                    Some(ctx.source),
                                    &opponents,
                                    &ctx.state.seat_teams,
                                    ctx.objects.get(&rec.source).map(|o| &o.current_names),
                                )
                        })
                        .map(|rec| u64::from(rec.amount))
                        .sum();
                    RulesInteger::from(i64::try_from(sum).unwrap_or(i64::MAX))
                }
            }
            TurnEventMetric::DamageDealtToObject {
                subject,
                combat_only,
                noncombat_only,
                source_filter,
            } => {
                let target_id = match subject {
                    ValueObjectRef::AbilitySource => Some(ctx.source),
                    ValueObjectRef::AttachedHost => {
                        ctx.objects
                            .get(&ctx.source)
                            .and_then(|o| match o.attached_to {
                                Some(TargetRef::Object(id)) => Some(id),
                                _ => None,
                            })
                    }
                    ValueObjectRef::TriggerSubject => ctx.trigger_subject,
                    _ => None,
                };
                let Some(target_id) = target_id else {
                    return 0.into();
                };
                let sum: u64 = ctx
                    .state
                    .turn_damage_records
                    .iter()
                    .filter(|rec| {
                        ctx.state.turn_damage_record_within_roi(
                            ctx.participants,
                            ctx.controller,
                            rec,
                            Some(ctx.objects),
                        ) && rec.target_object == Some(target_id)
                            && (!*combat_only || rec.combat)
                            && (!*noncombat_only || !rec.combat)
                            && matches_turn_damage_record(
                                rec,
                                source_filter.as_deref(),
                                ctx.controller,
                                Some(ctx.source),
                                &opponents,
                                &ctx.state.seat_teams,
                                ctx.objects.get(&rec.source).map(|o| &o.current_names),
                            )
                    })
                    .map(|rec| u64::from(rec.amount))
                    .sum();
                RulesInteger::from(i64::try_from(sum).unwrap_or(i64::MAX))
            }
            TurnEventMetric::DamageDealtBySource {
                source_filter,
                bound_source,
            } => {
                if bound_source.is_some() {
                    return 0.into();
                }
                let sum: u64 = ctx
                    .state
                    .turn_damage_records
                    .iter()
                    .filter(|rec| {
                        ctx.state.turn_damage_record_within_roi(
                            ctx.participants,
                            ctx.controller,
                            rec,
                            Some(ctx.objects),
                        ) && rec.source_controller == Some(seat)
                            && matches_turn_damage_record(
                                rec,
                                source_filter.as_deref(),
                                ctx.controller,
                                Some(ctx.source),
                                &opponents,
                                &ctx.state.seat_teams,
                                ctx.objects.get(&rec.source).map(|o| &o.current_names),
                            )
                    })
                    .map(|rec| u64::from(rec.amount))
                    .sum();
                RulesInteger::from(i64::try_from(sum).unwrap_or(i64::MAX))
            }
            TurnEventMetric::SpellsCast { filter, from_zone } => {
                let Some(records) = ctx.state.cast_spells_this_turn.get(&seat) else {
                    return 0.into();
                };
                let count = records
                    .iter()
                    .filter(|rec| {
                        filter.as_deref().map_or_else(
                            || {
                                from_zone.is_none_or(|z| match z {
                                    SourceZoneFilter::Graveyard => rec.from_graveyard,
                                    SourceZoneFilter::Exile => rec.from_exile,
                                    SourceZoneFilter::Hand => rec.from_hand,
                                    _ => true,
                                })
                            },
                            |flt| {
                                matches_cast_spell_record(*flt, rec, *from_zone, Some(ctx.source))
                            },
                        )
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            TurnEventMetric::GraveyardArrivals { filter, from_zones } => {
                let count = ctx
                    .state
                    .cards_put_into_graveyard_this_turn
                    .iter()
                    .filter(|rec| {
                        rec.owner == seat
                            && (from_zones.is_empty()
                                || rec.from_zone.is_some_and(|fz| from_zones.contains(&fz)))
                            && filter.as_deref().is_none_or(|flt| {
                                matches_zone_move_record(
                                    *flt,
                                    rec,
                                    ctx.controller,
                                    &opponents,
                                    &ctx.state.seat_teams,
                                )
                            })
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            TurnEventMetric::GraveyardDepartures { filter } => {
                let count = ctx
                    .state
                    .cards_left_graveyard_records_this_turn
                    .iter()
                    .filter(|rec| {
                        rec.owner == seat
                            && filter.as_deref().is_none_or(|flt| {
                                matches_zone_move_record(
                                    *flt,
                                    rec,
                                    ctx.controller,
                                    &opponents,
                                    &ctx.state.seat_teams,
                                )
                            })
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            TurnEventMetric::CountersPlaced { kind, filter } => {
                let mut total: u64 = 0;
                for (&(obj_id, placer, ck), &amt) in &ctx.state.counters_put_by_controller_this_turn
                {
                    if placer != seat {
                        continue;
                    }
                    if kind.is_some_and(|want| want != ck) {
                        continue;
                    }
                    if let Some(flt) = filter.as_deref()
                        && let Some(obj) = ctx.objects.get(&obj_id)
                        && !matches_world_object_filter(ctx, *flt, obj)
                    {
                        continue;
                    }
                    total = total.saturating_add(u64::from(amt));
                }
                RulesInteger::from(i64::try_from(total).unwrap_or(i64::MAX))
            }
            TurnEventMetric::CountersRemoved { kind, filter } => {
                let mut total: u64 = 0;
                for (&(obj_id, ctrl, ck), &amt) in
                    &ctx.state.counters_removed_by_controller_this_turn
                {
                    if ctrl != seat {
                        continue;
                    }
                    if kind.is_some_and(|want| want != ck) {
                        continue;
                    }
                    if let Some(flt) = filter.as_deref()
                        && let Some(obj) = ctx.objects.get(&obj_id)
                        && !matches_world_object_filter(ctx, *flt, obj)
                    {
                        continue;
                    }
                    total = total.saturating_add(u64::from(amt));
                }
                RulesInteger::from(i64::try_from(total).unwrap_or(i64::MAX))
            }
            TurnEventMetric::SpellCounteredByOpponent { filter } => {
                let Some(records) = ctx
                    .state
                    .spells_countered_by_opponent_records_this_turn
                    .get(&seat)
                else {
                    return 0.into();
                };
                let count = records
                    .iter()
                    .filter(|rec| {
                        matches_zone_move_record(
                            *filter.as_ref(),
                            rec,
                            ctx.controller,
                            &opponents,
                            &ctx.state.seat_teams,
                        )
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            TurnEventMetric::TokensCreated { filter } => {
                let Some(records) = ctx.state.tokens_created_records_this_turn.get(&seat) else {
                    return 0.into();
                };
                let count = records
                    .iter()
                    .filter(|rec| {
                        filter.as_deref().is_none_or(|flt| {
                            matches_zone_move_record(
                                *flt,
                                rec,
                                ctx.controller,
                                &opponents,
                                &ctx.state.seat_teams,
                            )
                        })
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            TurnEventMetric::PermanentsSacrificed { filter } => {
                let Some(records) = ctx.state.sacrificed_this_turn.get(&seat) else {
                    return 0.into();
                };
                let count = records
                    .iter()
                    .filter(|rec| {
                        filter.as_deref().is_none_or(|flt| {
                            matches_zone_move_record(
                                *flt,
                                rec,
                                ctx.controller,
                                &opponents,
                                &ctx.state.seat_teams,
                            )
                        })
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            TurnEventMetric::AttackedWith { filter } => {
                let Some(records) = ctx.state.attacked_records_this_turn.get(&seat) else {
                    return 0.into();
                };
                let count = records
                    .iter()
                    .filter(|rec| {
                        filter.as_deref().is_none_or(|flt| {
                            matches_zone_move_record(
                                *flt,
                                rec,
                                ctx.controller,
                                &opponents,
                                &ctx.state.seat_teams,
                            )
                        })
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            TurnEventMetric::Surveilled => {
                i64::from(ctx.state.surveilled_players_this_turn.contains(&seat)).into()
            }
            TurnEventMetric::AttractionsVisited => RulesInteger::from(i64::from(
                ctx.state
                    .attractions_visited_this_turn
                    .get(&seat)
                    .copied()
                    .unwrap_or(0),
            )),
            TurnEventMetric::PlayedFromExile => {
                i64::from(ctx.state.played_from_exile_this_turn.contains(&seat)).into()
            }
            TurnEventMetric::ObjectEntryProvenance { subject, kind } => {
                let id = match subject {
                    MatchObjectRef::AbilitySource => Some(ctx.source),
                    MatchObjectRef::AttachedHost => {
                        ctx.objects
                            .get(&ctx.source)
                            .and_then(|o| match o.attached_to {
                                Some(TargetRef::Object(id)) => Some(id),
                                _ => None,
                            })
                    }
                    MatchObjectRef::TriggerSubject => ctx.trigger_subject,
                    _ => None,
                };
                let ok = id.is_some_and(|oid| {
                    object_satisfies_entry_provenance(ctx.state, Some(ctx.objects), oid, *kind)
                });
                i64::from(ok).into()
            }
            TurnEventMetric::IsMonarch => i64::from(ctx.state.monarch == Some(seat)).into(),
            TurnEventMetric::SamePlayer { other } => {
                let target_seat = resolve_world_player(ctx, *other);
                i64::from(target_seat == Some(seat)).into()
            }
            TurnEventMetric::ControlsMatching { filter } => {
                let matched = ctx.objects.values().any(|obj| {
                    obj.zone == ObjectZone::Battlefield
                        && obj.controller == Some(seat)
                        && matches_world_object_filter(ctx, **filter, obj)
                });
                i64::from(matched).into()
            }
            TurnEventMetric::AttackedByFilter { filter } => {
                let Some(attackers) = ctx.state.attacked_by_objects_this_turn.get(&seat) else {
                    return 0.into();
                };
                let count = attackers
                    .iter()
                    .filter(|&&oid| {
                        ctx.objects
                            .get(&oid)
                            .is_some_and(|obj| matches_world_object_filter(ctx, **filter, obj))
                    })
                    .count();
                RulesInteger::from_usize(count)
            }
            TurnEventMetric::ObjectCrewedBy { subject, filter } => {
                let id = match subject {
                    MatchObjectRef::AbilitySource => Some(ctx.source),
                    MatchObjectRef::AttachedHost => {
                        ctx.objects
                            .get(&ctx.source)
                            .and_then(|o| match o.attached_to {
                                Some(TargetRef::Object(id)) => Some(id),
                                _ => None,
                            })
                    }
                    MatchObjectRef::TriggerSubject => ctx.trigger_subject,
                    _ => None,
                };
                let count = id
                    .and_then(|oid| ctx.state.crewed_by_this_turn.get(&oid))
                    .map_or(0, |crewers| {
                        crewers
                            .iter()
                            .filter(|&&cid| {
                                filter.as_deref().is_none_or(|flt| {
                                    ctx.objects.get(&cid).is_some_and(|obj| {
                                        matches_world_object_filter(ctx, *flt, obj)
                                    })
                                })
                            })
                            .count()
                    });
                RulesInteger::from_usize(count)
            }
            TurnEventMetric::ObjectInZone { subject, zone } => {
                use crate::program::SourceZoneKind;
                let id = match subject {
                    MatchObjectRef::AbilitySource => Some(ctx.source),
                    MatchObjectRef::AttachedHost => {
                        ctx.objects
                            .get(&ctx.source)
                            .and_then(|o| match o.attached_to {
                                Some(TargetRef::Object(id)) => Some(id),
                                _ => None,
                            })
                    }
                    MatchObjectRef::TriggerSubject => ctx.trigger_subject,
                    _ => None,
                };
                let ok = id.and_then(|oid| ctx.objects.get(&oid)).is_some_and(|o| {
                    matches!(
                        (o.zone, zone),
                        (ObjectZone::Battlefield, SourceZoneKind::Battlefield)
                            | (ObjectZone::Graveyard(_), SourceZoneKind::Graveyard)
                            | (ObjectZone::Hand(_), SourceZoneKind::Hand)
                            | (ObjectZone::Exile, SourceZoneKind::Exile)
                            | (ObjectZone::Command, SourceZoneKind::Command)
                            | (ObjectZone::Stack, SourceZoneKind::Stack)
                            | (ObjectZone::Library(_), SourceZoneKind::Library)
                    )
                });
                i64::from(ok).into()
            }
            TurnEventMetric::ObjectOnTopOfLibrary { subject } => {
                let id = match subject {
                    MatchObjectRef::AbilitySource => Some(ctx.source),
                    MatchObjectRef::AttachedHost => {
                        ctx.objects
                            .get(&ctx.source)
                            .and_then(|o| match o.attached_to {
                                Some(TargetRef::Object(id)) => Some(id),
                                _ => None,
                            })
                    }
                    MatchObjectRef::TriggerSubject => ctx.trigger_subject,
                    _ => None,
                };
                let ok = id.is_some_and(|oid| {
                    ctx.cards.get(oid).is_some_and(|card| {
                        card.zone() == ObjectZone::Library(seat)
                            && ctx.cards.library(seat).first() == Some(&oid)
                    })
                });
                i64::from(ok).into()
            }
            TurnEventMetric::ObjectTargets { .. } => 0.into(),
            TurnEventMetric::LastCoinFlipsMatch { heads, min_count } => {
                let flips = &ctx.state.last_coin_flip_results;
                let ok = flips.len() >= usize::from(*min_count)
                    && flips.iter().all(|&won| won == *heads);
                i64::from(ok).into()
            }
            TurnEventMetric::DestroyedByControllerThisTurn => i64::from(
                ctx.state
                    .destroyed_by_controller_this_turn
                    .get(&seat)
                    .copied()
                    .unwrap_or(0),
            )
            .into(),
            TurnEventMetric::HasAnotherUnattackedOpponent => {
                let attacked: BTreeSet<SeatId> = ctx
                    .combat
                    .map(|c| {
                        c.attackers()
                            .map(crate::combat::AttackingCreature::defender)
                            .collect()
                    })
                    .unwrap_or_default();
                let has_unattacked = ctx.participants.iter().copied().any(|p| {
                    ctx.state.is_opponent_of(ctx.participants, seat, p) && !attacked.contains(&p)
                });
                i64::from(has_unattacked).into()
            }
            TurnEventMetric::LeastStatTieCount { filter, stat } => {
                let vals: Vec<RulesInteger> = ctx
                    .objects
                    .values()
                    .filter(|obj| {
                        obj.zone == ObjectZone::Battlefield
                            && matches_world_object_filter(ctx, **filter, obj)
                    })
                    .filter_map(|obj| eval_world_object_stat(ctx, obj, *stat))
                    .collect();
                let Some(min_val) = vals.iter().min() else {
                    return 0.into();
                };
                RulesInteger::from_usize(vals.iter().filter(|&v| v == min_val).count())
            }
            TurnEventMetric::TappedLandForMana => {
                let tapped = ctx.state.tapped_land_for_mana_this_turn.iter().any(|oid| {
                    ctx.objects
                        .get(oid)
                        .is_some_and(|o| o.controller.unwrap_or(o.owner) == seat)
                });
                i64::from(tapped).into()
            }
            TurnEventMetric::VotedRelativeToPlayer { .. }
            | TurnEventMetric::LastActionPairShares { .. } => 0.into(),
            TurnEventMetric::StepCountThisTurn(step) => {
                i64::from(ctx.state.step_count_this_turn(*step)).into()
            }
            TurnEventMetric::SpellsOrAbilitiesCausedGuessOrPile => {
                RulesInteger::from_usize(ctx.state.guess_or_pile_entry_count_this_turn())
            }
        }
    };
    aggregate_turn_event_values(seats.into_iter().map(per_seat), query.aggregate)
}

pub(crate) fn eval_dynamic_stat_anchor(
    ctx: &WorldEvalCtx<'_>,
    p: &ObjectCharacteristics,
    anchor: crate::program::DynamicStatAnchor,
) -> Option<RulesInteger> {
    use crate::program::DynamicStatAnchor;
    match anchor {
        DynamicStatAnchor::ChosenX | DynamicStatAnchor::TargetPower => None,
        DynamicStatAnchor::SourcePower => ctx.objects.get(&ctx.source).and_then(|o| {
            o.power_toughness
                .as_ref()
                .map(|pt| pt.derived.power.clone())
        }),
        DynamicStatAnchor::SourceToughness => ctx.objects.get(&ctx.source).and_then(|o| {
            o.power_toughness
                .as_ref()
                .map(|pt| pt.derived.toughness.clone())
        }),
        DynamicStatAnchor::SourceManaValue => ctx
            .objects
            .get(&ctx.source)
            .and_then(|o| object_mana_value(ctx, o)),
        DynamicStatAnchor::SourceCounters(kind) => {
            Some(ctx.state.permanent_counter_count(ctx.source, kind))
        }
        DynamicStatAnchor::ControllerLife => ctx.life.and_then(|l| l.get(ctx.controller)).cloned(),
        DynamicStatAnchor::ControllerHandSize => Some(RulesInteger::from_usize(
            ctx.objects
                .values()
                .filter(|o| o.zone == ObjectZone::Hand(ctx.controller))
                .count(),
        )),
        DynamicStatAnchor::ControllerGraveyardCount => Some(RulesInteger::from_usize(
            ctx.objects
                .values()
                .filter(|o| o.zone == ObjectZone::Graveyard(ctx.controller))
                .count(),
        )),
        DynamicStatAnchor::ControllerControlledCount(ct) => Some(RulesInteger::from_usize(
            ctx.objects
                .values()
                .filter(|o| {
                    o.zone == ObjectZone::Battlefield
                        && o.controller == Some(ctx.controller)
                        && o.has_type(ct)
                })
                .count(),
        )),
        DynamicStatAnchor::ControllerSubtypeCount(sub) => Some(RulesInteger::from_usize(
            ctx.objects
                .values()
                .filter(|o| {
                    o.zone == ObjectZone::Battlefield
                        && o.controller == Some(ctx.controller)
                        && o.current_creature_subtypes.contains(&sub)
                })
                .count(),
        )),
        DynamicStatAnchor::TriggerSubjectPower => ctx
            .trigger_subject
            .and_then(|tid| ctx.objects.get(&tid))
            .and_then(|o| {
                o.power_toughness
                    .as_ref()
                    .map(|pt| pt.derived.power.clone())
            }),
        DynamicStatAnchor::TriggerSubjectManaValue => ctx
            .trigger_subject
            .and_then(|tid| ctx.objects.get(&tid))
            .and_then(|o| object_mana_value(ctx, o)),
        DynamicStatAnchor::TriggerSubjectToughness => ctx
            .trigger_subject
            .and_then(|tid| ctx.objects.get(&tid))
            .and_then(|o| {
                o.power_toughness
                    .as_ref()
                    .map(|pt| pt.derived.toughness.clone())
            }),
        DynamicStatAnchor::ObjectControllerGraveyardCount => {
            let seat = p.controller.unwrap_or(p.owner);
            Some(RulesInteger::from_usize(
                ctx.objects
                    .values()
                    .filter(|o| o.zone == ObjectZone::Graveyard(seat))
                    .count(),
            ))
        }
        DynamicStatAnchor::ControllerGreatestCreaturePower => Some(
            ctx.objects
                .values()
                .filter(|o| {
                    o.zone == ObjectZone::Battlefield
                        && o.controller == Some(ctx.controller)
                        && o.has_type(CardType::Creature)
                })
                .filter_map(|o| {
                    o.power_toughness
                        .as_ref()
                        .map(|pt| pt.derived.power.clone())
                })
                .max()
                .unwrap_or_else(|| 0.into()),
        ),
        DynamicStatAnchor::ControllerGraveyardTypeCount(ct) => Some(RulesInteger::from_usize(
            ctx.objects
                .values()
                .filter(|o| o.zone == ObjectZone::Graveyard(ctx.controller) && o.has_type(ct))
                .count(),
        )),
        DynamicStatAnchor::ControllerGreatestAttackingPower => Some(
            ctx.objects
                .values()
                .filter(|o| {
                    o.zone == ObjectZone::Battlefield
                        && o.controller == Some(ctx.controller)
                        && o.has_type(CardType::Creature)
                        && ctx.combat.is_some_and(|c| c.attacker(o.object).is_some())
                })
                .filter_map(|o| {
                    o.power_toughness
                        .as_ref()
                        .map(|pt| pt.derived.power.clone())
                })
                .max()
                .unwrap_or_else(|| 0.into()),
        ),
        DynamicStatAnchor::AttachedEquipmentGreatestManaValue => Some(
            ctx.objects
                .values()
                .filter(|o| {
                    o.zone == ObjectZone::Battlefield
                        && o.attached_to == Some(TargetRef::Object(ctx.source))
                        && o.current_artifact_subtypes
                            .contains(&crate::program::ArtifactSubtype::Equipment)
                })
                .filter_map(|o| object_mana_value(ctx, o))
                .max()
                .unwrap_or_else(|| 0.into()),
        ),
        DynamicStatAnchor::ControllerTotalCounters => {
            let mut total = RulesInteger::from(0);
            for o in ctx.objects.values() {
                if o.zone == ObjectZone::Battlefield && o.controller == Some(ctx.controller) {
                    total = total.plus(&ctx.state.total_permanent_counters(o.object));
                }
            }
            Some(total)
        }
        DynamicStatAnchor::ControllerLandSubtypeCount(lt) => Some(RulesInteger::from_usize(
            ctx.objects
                .values()
                .filter(|o| {
                    o.zone == ObjectZone::Battlefield
                        && o.controller == Some(ctx.controller)
                        && o.current_land_subtypes.contains(&lt)
                })
                .count(),
        )),
        DynamicStatAnchor::ColorsSpentToCast => ctx
            .state
            .cast_summaries
            .get(&ctx.source)
            .map(|s| RulesInteger::from_usize(s.colors_spent.len())),
        DynamicStatAnchor::ControllerLifeGainedThisTurn => Some(
            ctx.state
                .life_gained_this_turn
                .get(&ctx.controller)
                .cloned()
                .unwrap_or_else(|| 0.into()),
        ),
        DynamicStatAnchor::ControllerLifeLostThisTurn => Some(
            ctx.state
                .life_lost_this_turn
                .get(&ctx.controller)
                .cloned()
                .unwrap_or_else(|| 0.into()),
        ),
        DynamicStatAnchor::ControllerPlayerCounters(kind) => Some(match kind {
            crate::effects::CounterKind::Experience => ctx
                .state
                .experience
                .get(&ctx.controller)
                .cloned()
                .unwrap_or_else(|| 0.into()),
            _ => ctx
                .state
                .player_counters
                .get(&kind)
                .and_then(|m| m.get(&ctx.controller))
                .cloned()
                .unwrap_or_else(|| 0.into()),
        }),
        DynamicStatAnchor::TriggerSubjectTotalCounters => ctx
            .trigger_subject
            .map(|tid| ctx.state.total_permanent_counters(tid)),
        DynamicStatAnchor::ControllerGreatestOtherManaValuePlusOne => {
            let max_mv = ctx
                .objects
                .values()
                .filter(|o| {
                    o.zone == ObjectZone::Battlefield
                        && o.controller == Some(ctx.controller)
                        && o.object != ctx.source
                })
                .filter_map(|o| object_mana_value(ctx, o))
                .max()
                .unwrap_or_else(|| 0.into());
            Some(max_mv.plus(&1.into()))
        }
        DynamicStatAnchor::ObjectControllerControlledCount(ct) => {
            let seat = p.controller.unwrap_or(p.owner);
            Some(RulesInteger::from_usize(
                ctx.objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.controller == Some(seat)
                            && o.has_type(ct)
                    })
                    .count(),
            ))
        }
        DynamicStatAnchor::TargetToughness
        | DynamicStatAnchor::TargetManaValue
        | DynamicStatAnchor::LastSacrificedPower
        | DynamicStatAnchor::LastSacrificedToughness
        | DynamicStatAnchor::LastSacrificedManaValue
        | DynamicStatAnchor::LastSacrificedManaValuePlusOne
        | DynamicStatAnchor::LastMovedCount
        | DynamicStatAnchor::TriggeringDamage
        | DynamicStatAnchor::LastActionCount
        | DynamicStatAnchor::RevealedCostCardManaValue
        | DynamicStatAnchor::LastMovedManaValue
        | DynamicStatAnchor::ChosenXPlusOne => None,
    }
}
