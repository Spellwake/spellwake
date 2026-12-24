//! One simultaneous creation cut, with relative order chosen before actual birth.
use super::*;
use crate::characteristics::{AbilityChange, ResolvedDuration, ResolvedPart, ResolvedParts};
use crate::token::{TokenCreation, TokenEntryPreview, TokenRecipients};

#[derive(Debug, Clone, PartialEq, Eq)]
struct TimestampGroup {
    chooser: SeatId,
    members: Vec<TokenBatchMember>,
}
/// The existing cursor moves here; previews are not another current-object store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TokenEntryWork {
    devour: Option<zone_replacement::ZoneReplacementBatch>,
    pub(super) cursor: ResolutionCursor,
    members: Vec<TokenEntryPreview>,
    groups: Vec<TimestampGroup>,
    next_group: usize,
    attach_after_creation: Option<ObjectId>,
    timestamp_order: Vec<TokenBatchMember>,
    mobilize: bool,
    from_embalm: bool,
    encore_defenders: Vec<SeatId>,
    defenders: BTreeMap<TargetRef, SeatId>,
    chosen_defenders: Vec<TargetRef>,
    entry_choices: BTreeMap<TokenBatchMember, crate::land::EntryChoice>,
    entry_controllers: BTreeMap<TokenBatchMember, SeatId>,
    aura_hosts: BTreeMap<TokenBatchMember, TargetRef>,
    copy_pool: entry_copy::EntryCopyPool,
    used_intrinsic_copies: BTreeMap<TokenBatchMember, Vec<crate::program::EntryCopyRule>>,
    used_battlefield_copies: BTreeMap<TokenBatchMember, BTreeSet<ObjectId>>,
    copied: BTreeMap<TokenBatchMember, entry_copy::EntryCopyResult>,
    original_definitions: BTreeMap<TokenBatchMember, Program>,
    body_replacements: Vec<super::event_replacement::EventBodyReplacement>,
}

impl EffectWindow {
    fn token_player_relation_matches(
        &self,
        rel: crate::program::PlayerRelation,
        rule_ctrl: SeatId,
        candidate: SeatId,
    ) -> Result<bool, EffectError> {
        Ok(match rel {
            crate::program::PlayerRelation::Controller => candidate == rule_ctrl,
            crate::program::PlayerRelation::Opponent => {
                self.opponents_of(rule_ctrl)?.contains(&candidate)
            }
            crate::program::PlayerRelation::OtherPlayer => candidate != rule_ctrl,
            crate::program::PlayerRelation::AnyParticipant => true,
        })
    }

    pub(super) fn token_program_matches_filter(
        program: &Program,
        filter: crate::program::ObjectFilter,
    ) -> bool {
        fn clause_ok(c: crate::program::ObjectClause, program: &Program) -> bool {
            if let Some(expected_token) = c.token
                && !expected_token
            {
                return false;
            }
            if !c.any_types.matches_any(&program.card_types)
                || !c.required_types.matches_all(&program.card_types)
                || !c.forbidden_types.matches_none(&program.card_types)
            {
                return false;
            }
            if !c.required_supertypes.matches_all(&program.supertypes)
                || !c.forbidden_supertypes.matches_none(&program.supertypes)
            {
                return false;
            }
            if let Some(exact) = c.exact_name()
                && !exact.matches_exact_names(&program.names)
            {
                return false;
            }
            if let Some(substr) = c.name_contains
                && !substr.matches_names(&program.names)
            {
                return false;
            }
            if let Some(expansion) = c.originally_printed_in_expansion
                && !expansion.matches_object_names(&program.names)
            {
                return false;
            }
            if let Some(name_rule) = c.name_rule
                && !name_rule.matches_static(&program.names).unwrap_or(false)
            {
                return false;
            }
            if c.creature_size.is_some() {
                return false;
            }
            if c.required_counter_kind.is_some() || c.forbidden_counter_kind.is_some() {
                return false;
            }
            let attachment = program.permanent().and_then(|p| p.attachment.as_ref());
            let is_aura = matches!(attachment, Some(crate::attachment::AttachmentKind::Aura(_)));
            let subtype_ok = c
                .subtypes
                .matches_sets(
                    &program.creature_subtypes,
                    &program.land_subtypes,
                    &program.artifact_subtypes,
                    &program.enchantment_subtypes,
                    &program.planeswalker_subtypes,
                    &program.spell_subtypes,
                    is_aura,
                )
                .unwrap_or(false);
            if !subtype_ok {
                return false;
            }
            let colors = program.effective_base_colors();
            if !c.color.matches(&colors) {
                return false;
            }
            if let Some(keyword) = c.keyword
                && !program.printed_keywords.contains(&keyword)
            {
                return false;
            }
            if c.forbidden_keywords()
                .into_iter()
                .flatten()
                .any(|keyword| program.printed_keywords.contains(&keyword))
            {
                return false;
            }
            if !c.matches_enchantment_exclusions(attachment, &program.enchantment_subtypes) {
                return false;
            }
            if c.flags
                .contains(crate::program::ObjectFilterFlags::HISTORIC)
                && !program.card_types.contains(&CardType::Artifact)
                && !program
                    .supertypes
                    .contains(&crate::program::Supertype::Legendary)
                && !program
                    .enchantment_subtypes
                    .contains(&crate::program::EnchantmentSubtype::Saga)
            {
                return false;
            }
            let pt = program
                .permanent()
                .and_then(|p| p.printed_pt.as_ref())
                .map(crate::characteristics::PrintedPowerToughness::baseline);
            let power_ok = match c.power {
                crate::program::PowerFilter::Any => true,
                crate::program::PowerFilter::AtLeast(min)
                | crate::program::PowerFilter::BaseAtLeast(min) => pt
                    .as_ref()
                    .is_some_and(|stats| stats.power >= i64::from(min).into()),
                crate::program::PowerFilter::AtMost(max)
                | crate::program::PowerFilter::BaseAtMost(max) => pt
                    .as_ref()
                    .is_some_and(|stats| stats.power <= i64::from(max).into()),
                crate::program::PowerFilter::Equal(exact)
                | crate::program::PowerFilter::BaseEqual(exact) => pt
                    .as_ref()
                    .is_some_and(|stats| stats.power == i64::from(exact).into()),
                crate::program::PowerFilter::PowerOrToughnessAtMost(max) => {
                    pt.as_ref().is_some_and(|stats| {
                        stats.power <= i64::from(max).into()
                            || stats.toughness <= i64::from(max).into()
                    })
                }
                crate::program::PowerFilter::TotalPtAtMost(max) => {
                    pt.as_ref().is_some_and(|stats| {
                        stats.power.plus(&stats.toughness) <= i64::from(max).into()
                    })
                }
                crate::program::PowerFilter::AtMostX
                | crate::program::PowerFilter::EqualX
                | crate::program::PowerFilter::AtLeastX
                | crate::program::PowerFilter::CompareAnchor { .. }
                | crate::program::PowerFilter::AtMostControlledCreatureCount => false,
            };
            if !power_ok {
                return false;
            }
            let toughness_ok = match c.toughness {
                crate::program::ToughnessFilter::Any => true,
                crate::program::ToughnessFilter::AtLeast(min)
                | crate::program::ToughnessFilter::BaseAtLeast(min) => pt
                    .as_ref()
                    .is_some_and(|stats| stats.toughness >= i64::from(min).into()),
                crate::program::ToughnessFilter::AtMost(max) => pt
                    .as_ref()
                    .is_some_and(|stats| stats.toughness <= i64::from(max).into()),
                crate::program::ToughnessFilter::BaseAtMost(max) => pt
                    .as_ref()
                    .is_some_and(|stats| stats.toughness <= i64::from(max).into()),
                crate::program::ToughnessFilter::Equal(exact)
                | crate::program::ToughnessFilter::BaseEqual(exact) => pt
                    .as_ref()
                    .is_some_and(|stats| stats.toughness == i64::from(exact).into()),
                crate::program::ToughnessFilter::AtMostX
                | crate::program::ToughnessFilter::EqualX
                | crate::program::ToughnessFilter::AtLeastX
                | crate::program::ToughnessFilter::CompareAnchor { .. } => false,
            };
            if !toughness_ok {
                return false;
            }
            let mv = program.mana_value();
            match c.mana_value {
                crate::program::ManaValueFilter::Any => true,
                crate::program::ManaValueFilter::AtMost(max) => mv <= i64::from(max).into(),
                crate::program::ManaValueFilter::AtLeast(min) => mv >= i64::from(min).into(),
                crate::program::ManaValueFilter::Equal(exact) => mv == i64::from(exact).into(),
                crate::program::ManaValueFilter::Even => {
                    mv.nonnegative_half_rounded_up() == mv.nonnegative_half_rounded_down()
                }
                crate::program::ManaValueFilter::Odd => {
                    mv.nonnegative_half_rounded_up() != mv.nonnegative_half_rounded_down()
                }
                crate::program::ManaValueFilter::ExactGenericOnly { min, max } => {
                    program.has_exact_generic_mana_cost_in(min, max)
                }
                crate::program::ManaValueFilter::AtMostX
                | crate::program::ManaValueFilter::EqualX
                | crate::program::ManaValueFilter::AtLeastX
                | crate::program::ManaValueFilter::CompareAnchor { .. } => false,
            }
        }
        filter.any_clause(|&clause| clause_ok(clause, program))
    }

    /// Apply active `StaticModifierRule::StealCreatedTokens` replacements (CR 614.1, e.g. Crafty Cutpurse)
    /// from both `temporary_rules` and battlefield permanents. Each rule applies at most once (CR 614.5).
    fn resolve_token_creator(
        &self,
        current: &EvaluatedCharacteristics,
        mut creator: SeatId,
        token_program: Option<&Program>,
    ) -> Result<SeatId, EffectError> {
        let mut applied_temp = BTreeSet::new();
        let mut applied_perm = BTreeSet::new();
        loop {
            let mut changed = false;
            for (idx, active) in self.temporary_rules.iter().enumerate() {
                if applied_temp.contains(&idx) {
                    continue;
                }
                if let Some(ab) = self.active_temporary_static(active, current)
                    && let crate::characteristics::StaticContinuousAbility::Modifier {
                        rule:
                            crate::characteristics::StaticModifierRule::StealCreatedTokens {
                                affected,
                                token_filter,
                            },
                        ..
                    } = ab
                    && self.token_player_relation_matches(*affected, active.controller, creator)?
                    && token_filter.as_deref().is_none_or(|filter| {
                        token_program
                            .is_some_and(|prog| Self::token_program_matches_filter(prog, *filter))
                    })
                {
                    applied_temp.insert(idx);
                    if active.controller != creator
                        && self.window.participants().contains(&active.controller)
                    {
                        creator = active.controller;
                        changed = true;
                        break;
                    }
                }
            }
            if changed {
                continue;
            }
            for source in current
                .objects
                .values()
                .filter(|perm| perm.zone == ObjectZone::Battlefield)
            {
                let Some(source_ctrl) = source.controller else {
                    continue;
                };
                for ab in source.active_battlefield_rules() {
                    let key = (source.object, ab.id());
                    if applied_perm.contains(&key) {
                        continue;
                    }
                    if let crate::characteristics::StaticContinuousAbility::Modifier {
                        rule:
                            crate::characteristics::StaticModifierRule::StealCreatedTokens {
                                affected,
                                token_filter,
                            },
                        ..
                    } = ab
                        && self.token_player_relation_matches(*affected, source_ctrl, creator)?
                        && token_filter.as_deref().is_none_or(|filter| {
                            token_program.is_some_and(|prog| {
                                Self::token_program_matches_filter(prog, *filter)
                            })
                        })
                    {
                        applied_perm.insert(key);
                        if source_ctrl != creator
                            && self.window.participants().contains(&source_ctrl)
                        {
                            creator = source_ctrl;
                            changed = true;
                            break;
                        }
                    }
                }
                if changed {
                    break;
                }
            }
            if !changed {
                break;
            }
        }
        Ok(creator)
    }

    pub(super) fn adjusted_token_count(
        &self,
        current: &EvaluatedCharacteristics,
        creator: SeatId,
        base: usize,
        token_program: Option<&Program>,
    ) -> Result<usize, EffectError> {
        if base == 0 {
            return Ok(0);
        }
        let mut doublers = current.controlled_rules(creator, |ability| {
            matches!(
                ability,
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::DoubleCreatedTokens,
                    ..
                }
            )
        });
        let mut total_add = 0usize;
        let mut factors: Vec<usize> = Vec::new();
        let mut halvers: Vec<bool> = Vec::new();
        let mut apply_rule = |ability: &crate::characteristics::StaticContinuousAbility,
                              rule_ctrl: SeatId,
                              count_doubler: bool|
         -> Result<(), EffectError> {
            match ability {
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::DoubleCreatedTokens,
                    ..
                } if count_doubler && rule_ctrl == creator => {
                    doublers = doublers.saturating_add(1);
                }
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::ModifyTokens {
                            controller,
                            add,
                            multiply,
                        },
                    ..
                } => {
                    if self.token_player_relation_matches(*controller, rule_ctrl, creator)? {
                        total_add = total_add
                            .checked_add(usize::from(*add))
                            .ok_or(EffectError::TokenCapacity)?;
                        if *multiply > 1 {
                            factors.push(usize::from(*multiply));
                        }
                    }
                }
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::ModifyTokenSubtype {
                            subtype,
                            controller,
                            add,
                            multiply,
                        },
                    ..
                } => {
                    let subtype_ok =
                        token_program.is_some_and(|p| p.artifact_subtypes.contains(subtype));
                    if subtype_ok
                        && self.token_player_relation_matches(*controller, rule_ctrl, creator)?
                    {
                        total_add = total_add
                            .checked_add(usize::from(*add))
                            .ok_or(EffectError::TokenCapacity)?;
                        if *multiply > 1 {
                            factors.push(usize::from(*multiply));
                        }
                    }
                }
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::ModifyTokensFiltered {
                            filter,
                            controller,
                            add,
                            multiply,
                        },
                    ..
                } => {
                    let filter_ok = token_program
                        .is_some_and(|p| Self::token_program_matches_filter(p, **filter));
                    if filter_ok
                        && self.token_player_relation_matches(*controller, rule_ctrl, creator)?
                    {
                        total_add = total_add
                            .checked_add(usize::from(*add))
                            .ok_or(EffectError::TokenCapacity)?;
                        if *multiply > 1 {
                            factors.push(usize::from(*multiply));
                        }
                    }
                }
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::HalveTokens {
                            controller,
                            filter,
                            round_up,
                        },
                    ..
                } => {
                    let filter_ok = match filter {
                        None => true,
                        Some(f) => token_program
                            .is_some_and(|p| Self::token_program_matches_filter(p, **f)),
                    };
                    if filter_ok
                        && self.token_player_relation_matches(*controller, rule_ctrl, creator)?
                    {
                        halvers.push(*round_up);
                    }
                }
                _ => {}
            }
            Ok(())
        };
        for active in &self.temporary_rules {
            let Some(ability) = self.active_temporary_static(active, current) else {
                continue;
            };
            apply_rule(ability, active.controller, true)?;
        }
        for source in current
            .objects
            .values()
            .filter(|perm| perm.zone == ObjectZone::Battlefield)
        {
            let Some(source_ctrl) = source.controller else {
                continue;
            };
            for ability in source.active_battlefield_rules() {
                apply_rule(ability, source_ctrl, false)?;
            }
        }
        let double_doublers = self.count_double_doubling_effects(current);
        let mut count = base
            .checked_add(total_add)
            .ok_or(EffectError::TokenCapacity)?;
        let effective_doublers = doublers
            .checked_mul(double_doublers.saturating_add(1))
            .ok_or(EffectError::TokenCapacity)?;
        let multiplier = 1usize
            .checked_shl(u32::try_from(effective_doublers).map_err(|_| EffectError::TokenCapacity)?)
            .ok_or(EffectError::TokenCapacity)?;
        count = count
            .checked_mul(multiplier)
            .ok_or(EffectError::TokenCapacity)?;
        for factor in factors {
            let eff_factor = Self::adjust_doubling_factor(factor, double_doublers);
            count = count
                .checked_mul(eff_factor)
                .ok_or(EffectError::TokenCapacity)?;
        }
        for round_up in halvers {
            count = if round_up {
                count.div_ceil(2)
            } else {
                count / 2
            };
        }
        Ok(count)
    }

    /// Collect bonus token batches generated by active `StaticModifierRule::BonusTokenOnCreate`
    /// and `StaticModifierRule::BonusTokenFiltered` rules (CR 614.1, e.g. Peregrin Took, Chatterfang)
    /// when `creator` creates `created_count > 0` tokens.
    pub(super) fn bonus_tokens_for_creation(
        &self,
        current: &EvaluatedCharacteristics,
        creator: SeatId,
        created_count: usize,
    ) -> Result<Vec<(Program, usize)>, EffectError> {
        self.bonus_tokens_for_creation_with_program(current, creator, created_count, None)
    }

    fn bonus_tokens_for_creation_with_program(
        &self,
        current: &EvaluatedCharacteristics,
        creator: SeatId,
        created_count: usize,
        token_program: Option<&Program>,
    ) -> Result<Vec<(Program, usize)>, EffectError> {
        if created_count == 0 {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        let mut collect_bonus = |ab: &crate::characteristics::StaticContinuousAbility,
                                 rule_ctrl: SeatId|
         -> Result<(), EffectError> {
            match ab {
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::BonusTokenOnCreate {
                            controller,
                            token,
                            count,
                            per_created,
                        },
                    ..
                } if self.token_player_relation_matches(*controller, rule_ctrl, creator)? => {
                    let bonus = if *per_created {
                        created_count
                            .checked_mul(usize::from(*count))
                            .ok_or(EffectError::TokenCapacity)?
                    } else {
                        usize::from(*count)
                    };
                    if bonus > 0 {
                        let materialized = token
                            .materialize(&self.creature_vocabulary)
                            .unwrap_or_else(|_| token.program().clone());
                        out.push((materialized, bonus));
                    }
                }
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule:
                        crate::characteristics::StaticModifierRule::BonusTokenFiltered {
                            filter,
                            controller,
                            token,
                            count,
                            per_created,
                        },
                    ..
                } if token_program
                    .is_some_and(|p| Self::token_program_matches_filter(p, **filter))
                    && self.token_player_relation_matches(*controller, rule_ctrl, creator)? =>
                {
                    let bonus = if *per_created {
                        created_count
                            .checked_mul(usize::from(*count))
                            .ok_or(EffectError::TokenCapacity)?
                    } else {
                        usize::from(*count)
                    };
                    if bonus > 0 {
                        let materialized = token
                            .materialize(&self.creature_vocabulary)
                            .unwrap_or_else(|_| token.program().clone());
                        out.push((materialized, bonus));
                    }
                }
                _ => {}
            }
            Ok(())
        };
        for active in &self.temporary_rules {
            if let Some(ab) = self.active_temporary_static(active, current) {
                collect_bonus(ab, active.controller)?;
            }
        }
        for source in current
            .objects
            .values()
            .filter(|perm| perm.zone == ObjectZone::Battlefield)
        {
            let Some(source_ctrl) = source.controller else {
                continue;
            };
            for ab in source.active_battlefield_rules() {
                collect_bonus(ab, source_ctrl)?;
            }
        }
        Ok(out)
    }

    pub(super) fn begin_token_entries(
        &mut self,
        creations: &[TokenCreation],
        attach_after_creation: Option<ObjectId>,
        mobilize: bool,
    ) -> Result<(), EffectError> {
        let entry = self.window.resolving().ok_or(EffectError::WrongPhase)?;
        let controller = entry.controller();
        let mut groups = Vec::new();

        // All counts read the same actual pre-batch state and resolution locals.
        for creation in creations {
            let amount = self.resolve_value_expr(controller, &creation.amount)?;
            let count = String::from(amount)
                .parse::<usize>()
                .map_err(|_| EffectError::TokenCapacity)?;
            let source_id = match entry.kind() {
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                    Some(source.id())
                }
                _ => None,
            };
            let chosen_color = source_id.and_then(|src| {
                self.characteristics
                    .entry_color_choices
                    .get(&src)
                    .copied()
                    .or_else(|| self.entry_color_choices.get(&src).and_then(|m| m.color()))
            });
            let chosen_creature_type =
                source_id.and_then(|src| self.entry_creature_type_choices.get(&src).copied());
            let mut definition = creation
                .definition
                .materialize_with_source_choices(
                    &self.creature_vocabulary,
                    chosen_color,
                    chosen_creature_type,
                )
                .map_err(|_| EffectError::InconsistentProgram)?;
            match &creation.base_size {
                None => {}
                Some(crate::token::TokenSize::AtCreation(expression)) => {
                    let size = self.resolve_value_expr(controller, expression)?;
                    let crate::program::ProgramKind::Permanent(permanent) = &mut definition.kind
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    permanent.printed_pt = Some(
                        crate::characteristics::PowerToughness {
                            power: size.clone(),
                            toughness: size,
                        }
                        .into(),
                    );
                }
                Some(crate::token::TokenSize::AtCreationPair { power, toughness }) => {
                    let power_val = self.resolve_value_expr(controller, power)?;
                    let toughness_val = self.resolve_value_expr(controller, toughness)?;
                    let crate::program::ProgramKind::Permanent(permanent) = &mut definition.kind
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    permanent.printed_pt = Some(
                        crate::characteristics::PowerToughness {
                            power: power_val,
                            toughness: toughness_val,
                        }
                        .into(),
                    );
                }
                Some(crate::token::TokenSize::AbilitySourceCounters(kind)) => {
                    use crate::characteristics::{
                        DefiningPart, DefiningParts, NumericExpression, StaticAbilityId,
                        StaticContinuousAbility,
                    };
                    let StackKind::TriggeredAbility { source } = entry.kind() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let count = NumericExpression::Counters {
                        source: Some(source.id()),
                        kind: *kind,
                    };
                    definition.continuous =
                        Some(Box::new(StaticContinuousAbility::CharacteristicDefining {
                            id: StaticAbilityId(0),
                            parts: DefiningParts(vec![DefiningPart::PowerToughness {
                                power: Some(Box::new(count.clone())),
                                toughness: Some(Box::new(count)),
                            }]),
                        }));
                }
            }
            if creation.recipients == TokenRecipients::DestroyedPermanentControllers {
                let mut counts: BTreeMap<SeatId, usize> = BTreeMap::new();
                if let Some(cursor) = self.resolution_cursor() {
                    for &seat in &cursor.results.last_moved_controllers {
                        *counts.entry(seat).or_insert(0) += 1;
                    }
                }
                for (creator, mult) in counts {
                    let total = count.saturating_mul(mult);
                    if total > 0 {
                        groups.push((creator, total, definition.clone(), creation.enters_tapped));
                    }
                }
                continue;
            }
            let prior_controller =
                if creation.recipients == TokenRecipients::CombatDamageSourceController {
                    self.combat_damage_source_controller()?
                } else if creation.recipients == TokenRecipients::RememberedTargetController {
                    Some(
                        self.resolution_cursor()
                            .and_then(|cursor| cursor.remembered_permanent.as_ref())
                            .ok_or(EffectError::InconsistentProgram)?
                            .0,
                    )
                } else if creation.recipients == TokenRecipients::ExiledTargetController {
                    Some(
                        self.resolution_cursor()
                            .and_then(|cursor| cursor.exiled_target.as_ref())
                            .ok_or(EffectError::InconsistentProgram)?
                            .controller,
                    )
                } else if let TokenRecipients::Player(role) = creation.recipients {
                    Some(self.resolving_player(role)?)
                } else {
                    None
                };
            for creator in
                self.window.participants().iter().copied().filter(|seat| {
                    match creation.recipients {
                        TokenRecipients::CombatDamageSourceController
                        | TokenRecipients::RememberedTargetController
                        | TokenRecipients::ExiledTargetController
                        | TokenRecipients::Player(_) => Some(*seat) == prior_controller,
                        TokenRecipients::Controller => *seat == controller,
                        TokenRecipients::EachPlayer => true,
                        TokenRecipients::EachOpponent => self.characteristics.is_opponent_of(
                            self.window.participants(),
                            controller,
                            *seat,
                        ),
                        TokenRecipients::DestroyedPermanentControllers => false,
                    }
                })
            {
                groups.push((creator, count, definition.clone(), creation.enters_tapped));
            }
        }
        self.begin_materialized_token_entries(groups, attach_after_creation, mobilize)
    }

    /// Materialized copiable programs receive the same creation, ordering and entry rules as literal templates.
    pub(super) fn begin_materialized_token_entries(
        &mut self,
        groups: Vec<(SeatId, usize, Program, bool)>,
        attach_after_creation: Option<ObjectId>,
        mobilize: bool,
    ) -> Result<(), EffectError> {
        let groups = groups
            .into_iter()
            .map(|(creator, count, definition, enters_tapped)| {
                (creator, count, definition, enters_tapped, None)
            })
            .collect();
        self.begin_materialized_token_entries_with_aura_hosts(
            groups,
            attach_after_creation,
            mobilize,
        )
    }

    /// Materialized token entry carrying an optional per-input-group preset Aura attachment host
    /// (`CR 303.4f`), preserved across token multipliers and group coalescing while leaving
    /// non-Aura replacement or bonus tokens untouched.
    pub(super) fn begin_materialized_token_entries_with_aura_hosts(
        &mut self,
        groups: Vec<(SeatId, usize, Program, bool, Option<TargetRef>)>,
        attach_after_creation: Option<ObjectId>,
        mobilize: bool,
    ) -> Result<(), EffectError> {
        let controller = self
            .window
            .resolving()
            .ok_or(EffectError::WrongPhase)?
            .controller();
        let current = self.evaluated_characteristics()?;
        let current_inst = self.current_instruction()?;
        let token_attacking_scope = match current_inst {
            Instruction::CreateTokens { creations } => creations
                .iter()
                .find_map(|creation| creation.attacking_defender),
            _ => None,
        };
        let from_embalm = matches!(
            current_inst,
            Instruction::MutateObject(spec)
                if matches!(
                    &spec.op,
                    crate::toolbox::ObjectMutation::TokenAttach(
                        crate::toolbox::TokenAttachOp::CreateCopy(copy)
                    ) if copy.mod_ext.from_embalm
                )
        );
        let is_blocking_scope = matches!(
            token_attacking_scope,
            Some(
                crate::token::AttackingDefenderScope::BlockingTarget
                    | crate::token::AttackingDefenderScope::BlockingTriggerSubject
            )
        );
        let enters_attacking = mobilize
            || (token_attacking_scope.is_some() && !is_blocking_scope)
            || matches!(
                current_inst,
                Instruction::MutateObject(spec)
                    if matches!(
                        &spec.op,
                        crate::toolbox::ObjectMutation::TokenAttach(
                            crate::toolbox::TokenAttachOp::CreateCopy(copy)
                        ) if copy.enters_attacking
                    )
            );
        let defender_scope = match current_inst {
            Instruction::CreateTokens { .. } => {
                token_attacking_scope.unwrap_or(crate::token::AttackingDefenderScope::AnyLegal)
            }
            Instruction::MutateObject(spec) => match &spec.op {
                crate::toolbox::ObjectMutation::TokenAttach(
                    crate::toolbox::TokenAttachOp::CreateCopy(copy),
                ) if copy.enters_attacking => copy.defender_scope,
                _ => crate::token::AttackingDefenderScope::AnyLegal,
            },
            _ => crate::token::AttackingDefenderScope::AnyLegal,
        };
        let defenders = if enters_attacking
            && self.is_active_seat(controller)
            && self.combat.is_some()
        {
            let mut all = self.attack_destinations(controller, &current)?;
            match defender_scope {
                crate::token::AttackingDefenderScope::AnyLegal
                | crate::token::AttackingDefenderScope::BlockingTarget
                | crate::token::AttackingDefenderScope::BlockingTriggerSubject => {}
                crate::token::AttackingDefenderScope::Player(role) => {
                    if let Ok(seat) = self.resolving_player(role) {
                        all.retain(|target, _| *target == TargetRef::Player(seat));
                    } else {
                        all.clear();
                    }
                }
                crate::token::AttackingDefenderScope::PlayerOrTheirPlaneswalker(role) => {
                    if let Ok(seat) = self.resolving_player(role) {
                        all.retain(|target, &mut def_seat| {
                            def_seat == seat
                                && match target {
                                    TargetRef::Player(_) => true,
                                    TargetRef::Object(obj) => current
                                        .get(*obj)
                                        .is_some_and(|perm| perm.has_type(CardType::Planeswalker)),
                                    TargetRef::Stack(_) => false,
                                }
                        });
                    } else {
                        all.clear();
                    }
                }
            }
            all
        } else {
            BTreeMap::new()
        };
        let mut resolved_groups: Vec<super::event_replacement::TokenGroupEntry> =
            Vec::with_capacity(groups.len());
        for (owner_creator, count, definition, enters_tapped, preset_host) in groups {
            if count == 0 || !self.window.participants().contains(&owner_creator) {
                continue;
            }
            let entering_ctrl =
                self.resolve_token_creator(&current, owner_creator, Some(&definition))?;
            if self.window.participants().contains(&entering_ctrl)
                && (definition.entry_copy.is_some()
                    || definition.permanent().is_some_and(|p| {
                        p.entry_tap == Some(crate::land::EntryTap::ChosenOpponentControls)
                    })
                    || self
                        .token_aura_domain(&definition, entering_ctrl, &current)
                        .is_none_or(|hosts| !hosts.is_empty()))
            {
                resolved_groups.push((
                    owner_creator,
                    entering_ctrl,
                    count,
                    definition,
                    enters_tapped,
                    preset_host,
                ));
            }
        }
        let mut body_replacements: Vec<super::event_replacement::EventBodyReplacement> = Vec::new();
        let mut replaced_groups: Vec<super::event_replacement::TokenGroupEntry> = Vec::new();
        let mut remaining = resolved_groups.into_iter();
        while let Some((
            owner_creator,
            entering_ctrl,
            count,
            definition,
            enters_tapped,
            preset_host,
        )) = remaining.next()
        {
            if count == 0 {
                continue;
            }
            match self.apply_token_creation_replacements_with_excluded(
                &current,
                entering_ctrl,
                vec![(definition, count)],
                &BTreeSet::new(),
                true,
            )? {
                super::event_replacement::TokenCreationReplacementOutcome::Tokens(items) => {
                    for (prog, rep_count) in items {
                        if rep_count > 0 {
                            replaced_groups.push((
                                owner_creator,
                                entering_ctrl,
                                rep_count,
                                prog,
                                enters_tapped,
                                preset_host,
                            ));
                        }
                    }
                }
                super::event_replacement::TokenCreationReplacementOutcome::ReplacedByBody(
                    Some(body_rep),
                ) => {
                    body_replacements.push(*body_rep);
                }
                super::event_replacement::TokenCreationReplacementOutcome::ReplacedByBody(None) => {
                }
                super::event_replacement::TokenCreationReplacementOutcome::OptionalReplace(opt) => {
                    let super::event_replacement::OptionalTokenReplacement {
                        source,
                        ability,
                        filter,
                        chooser,
                        definitions,
                        copy_donor_program,
                        current_tokens,
                        applied_keys,
                    } = *opt;
                    self.pending_token_replacement = Some(Box::new(
                        super::event_replacement::PendingTokenReplacement {
                            attach_after_creation,
                            mobilize,
                            replaced_groups,
                            body_replacements,
                            current_owner_creator: owner_creator,
                            current_entering_controller: entering_ctrl,
                            current_tokens,
                            current_enters_tapped: enters_tapped,
                            current_preset_host: preset_host,
                            remaining_groups: remaining.collect(),
                            candidate_source: source,
                            candidate_ability: ability,
                            candidate_filter: filter,
                            chooser,
                            definitions,
                            copy_donor_program,
                            order_candidates: Vec::new(),
                            applied_or_declined: applied_keys,
                        },
                    ));
                    return Ok(());
                }
                super::event_replacement::TokenCreationReplacementOutcome::ChooseOrder(ord) => {
                    let super::event_replacement::TokenReplacementOrder {
                        chooser,
                        candidates,
                        current_tokens,
                        applied_keys,
                    } = *ord;
                    self.pending_token_replacement = Some(Box::new(
                        super::event_replacement::PendingTokenReplacement {
                            attach_after_creation,
                            mobilize,
                            replaced_groups,
                            body_replacements,
                            current_owner_creator: owner_creator,
                            current_entering_controller: entering_ctrl,
                            current_tokens,
                            current_enters_tapped: enters_tapped,
                            current_preset_host: preset_host,
                            remaining_groups: remaining.collect(),
                            candidate_source: None,
                            candidate_ability: crate::characteristics::StaticAbilityId(0),
                            candidate_filter: None,
                            chooser,
                            definitions: Vec::new(),
                            copy_donor_program: None,
                            order_candidates: candidates,
                            applied_or_declined: applied_keys,
                        },
                    ));
                    return Ok(());
                }
            }
        }
        self.finalize_materialized_token_entries(
            &current,
            controller,
            from_embalm,
            mobilize,
            defenders,
            attach_after_creation,
            replaced_groups,
            body_replacements,
        )
    }

    /// Resume materialized token entry after an optional `ReplaceTokensWith` player choice.
    pub(super) fn continue_token_entries_after_optional_replacement(
        &mut self,
        work: super::event_replacement::PendingTokenReplacement,
    ) -> Result<(), EffectError> {
        let controller = self
            .window
            .resolving()
            .ok_or(EffectError::WrongPhase)?
            .controller();
        let current = self.evaluated_characteristics()?;
        let current_inst = self.current_instruction()?;
        let token_attacking_scope = match current_inst {
            Instruction::CreateTokens { creations } => creations
                .iter()
                .find_map(|creation| creation.attacking_defender),
            _ => None,
        };
        let from_embalm = matches!(
            current_inst,
            Instruction::MutateObject(spec)
                if matches!(
                    &spec.op,
                    crate::toolbox::ObjectMutation::TokenAttach(
                        crate::toolbox::TokenAttachOp::CreateCopy(copy)
                    ) if copy.mod_ext.from_embalm
                )
        );
        let is_blocking_scope = matches!(
            token_attacking_scope,
            Some(
                crate::token::AttackingDefenderScope::BlockingTarget
                    | crate::token::AttackingDefenderScope::BlockingTriggerSubject
            )
        );
        let enters_attacking = work.mobilize
            || (token_attacking_scope.is_some() && !is_blocking_scope)
            || matches!(
                current_inst,
                Instruction::MutateObject(spec)
                    if matches!(
                        &spec.op,
                        crate::toolbox::ObjectMutation::TokenAttach(
                            crate::toolbox::TokenAttachOp::CreateCopy(copy)
                        ) if copy.enters_attacking
                    )
            );
        let defender_scope = match current_inst {
            Instruction::CreateTokens { .. } => {
                token_attacking_scope.unwrap_or(crate::token::AttackingDefenderScope::AnyLegal)
            }
            Instruction::MutateObject(spec) => match &spec.op {
                crate::toolbox::ObjectMutation::TokenAttach(
                    crate::toolbox::TokenAttachOp::CreateCopy(copy),
                ) if copy.enters_attacking => copy.defender_scope,
                _ => crate::token::AttackingDefenderScope::AnyLegal,
            },
            _ => crate::token::AttackingDefenderScope::AnyLegal,
        };
        let defenders = if enters_attacking
            && self.is_active_seat(controller)
            && self.combat.is_some()
        {
            let mut all = self.attack_destinations(controller, &current)?;
            match defender_scope {
                crate::token::AttackingDefenderScope::AnyLegal
                | crate::token::AttackingDefenderScope::BlockingTarget
                | crate::token::AttackingDefenderScope::BlockingTriggerSubject => {}
                crate::token::AttackingDefenderScope::Player(role) => {
                    if let Ok(seat) = self.resolving_player(role) {
                        all.retain(|target, _| *target == TargetRef::Player(seat));
                    } else {
                        all.clear();
                    }
                }
                crate::token::AttackingDefenderScope::PlayerOrTheirPlaneswalker(role) => {
                    if let Ok(seat) = self.resolving_player(role) {
                        all.retain(|target, &mut def_seat| {
                            def_seat == seat
                                && match target {
                                    TargetRef::Player(_) => true,
                                    TargetRef::Object(obj) => current
                                        .get(*obj)
                                        .is_some_and(|perm| perm.has_type(CardType::Planeswalker)),
                                    TargetRef::Stack(_) => false,
                                }
                        });
                    } else {
                        all.clear();
                    }
                }
            }
            all
        } else {
            BTreeMap::new()
        };

        let mut replaced_groups = work.replaced_groups;
        let mut body_replacements = work.body_replacements;
        match self.apply_token_creation_replacements_with_excluded(
            &current,
            work.current_entering_controller,
            work.current_tokens,
            &work.applied_or_declined,
            true,
        )? {
            super::event_replacement::TokenCreationReplacementOutcome::Tokens(items) => {
                for (prog, rep_count) in items {
                    if rep_count > 0 {
                        replaced_groups.push((
                            work.current_owner_creator,
                            work.current_entering_controller,
                            rep_count,
                            prog,
                            work.current_enters_tapped,
                            work.current_preset_host,
                        ));
                    }
                }
            }
            super::event_replacement::TokenCreationReplacementOutcome::ReplacedByBody(Some(
                body_rep,
            )) => {
                body_replacements.push(*body_rep);
            }
            super::event_replacement::TokenCreationReplacementOutcome::ReplacedByBody(None) => {}
            super::event_replacement::TokenCreationReplacementOutcome::OptionalReplace(opt) => {
                let super::event_replacement::OptionalTokenReplacement {
                    source,
                    ability,
                    filter,
                    chooser,
                    definitions,
                    copy_donor_program,
                    current_tokens,
                    applied_keys,
                } = *opt;
                self.pending_token_replacement = Some(Box::new(
                    super::event_replacement::PendingTokenReplacement {
                        attach_after_creation: work.attach_after_creation,
                        mobilize: work.mobilize,
                        replaced_groups,
                        body_replacements,
                        current_owner_creator: work.current_owner_creator,
                        current_entering_controller: work.current_entering_controller,
                        current_tokens,
                        current_enters_tapped: work.current_enters_tapped,
                        current_preset_host: work.current_preset_host,
                        remaining_groups: work.remaining_groups,
                        candidate_source: source,
                        candidate_ability: ability,
                        candidate_filter: filter,
                        chooser,
                        definitions,
                        copy_donor_program,
                        order_candidates: Vec::new(),
                        applied_or_declined: applied_keys,
                    },
                ));
                return Ok(());
            }
            super::event_replacement::TokenCreationReplacementOutcome::ChooseOrder(ord) => {
                let super::event_replacement::TokenReplacementOrder {
                    chooser,
                    candidates,
                    current_tokens,
                    applied_keys,
                } = *ord;
                self.pending_token_replacement = Some(Box::new(
                    super::event_replacement::PendingTokenReplacement {
                        attach_after_creation: work.attach_after_creation,
                        mobilize: work.mobilize,
                        replaced_groups,
                        body_replacements,
                        current_owner_creator: work.current_owner_creator,
                        current_entering_controller: work.current_entering_controller,
                        current_tokens,
                        current_enters_tapped: work.current_enters_tapped,
                        current_preset_host: work.current_preset_host,
                        remaining_groups: work.remaining_groups,
                        candidate_source: None,
                        candidate_ability: crate::characteristics::StaticAbilityId(0),
                        candidate_filter: None,
                        chooser,
                        definitions: Vec::new(),
                        copy_donor_program: None,
                        order_candidates: candidates,
                        applied_or_declined: applied_keys,
                    },
                ));
                return Ok(());
            }
        }

        let mut remaining = work.remaining_groups.into_iter();
        while let Some((
            owner_creator,
            entering_ctrl,
            count,
            definition,
            enters_tapped,
            preset_host,
        )) = remaining.next()
        {
            if count == 0 {
                continue;
            }
            match self.apply_token_creation_replacements_with_excluded(
                &current,
                entering_ctrl,
                vec![(definition, count)],
                &BTreeSet::new(),
                true,
            )? {
                super::event_replacement::TokenCreationReplacementOutcome::Tokens(items) => {
                    for (prog, rep_count) in items {
                        if rep_count > 0 {
                            replaced_groups.push((
                                owner_creator,
                                entering_ctrl,
                                rep_count,
                                prog,
                                enters_tapped,
                                preset_host,
                            ));
                        }
                    }
                }
                super::event_replacement::TokenCreationReplacementOutcome::ReplacedByBody(
                    Some(body_rep),
                ) => {
                    body_replacements.push(*body_rep);
                }
                super::event_replacement::TokenCreationReplacementOutcome::ReplacedByBody(None) => {
                }
                super::event_replacement::TokenCreationReplacementOutcome::OptionalReplace(opt) => {
                    let super::event_replacement::OptionalTokenReplacement {
                        source,
                        ability,
                        filter,
                        chooser,
                        definitions,
                        copy_donor_program,
                        current_tokens,
                        applied_keys,
                    } = *opt;
                    self.pending_token_replacement = Some(Box::new(
                        super::event_replacement::PendingTokenReplacement {
                            attach_after_creation: work.attach_after_creation,
                            mobilize: work.mobilize,
                            replaced_groups,
                            body_replacements,
                            current_owner_creator: owner_creator,
                            current_entering_controller: entering_ctrl,
                            current_tokens,
                            current_enters_tapped: enters_tapped,
                            current_preset_host: preset_host,
                            remaining_groups: remaining.collect(),
                            candidate_source: source,
                            candidate_ability: ability,
                            candidate_filter: filter,
                            chooser,
                            definitions,
                            copy_donor_program,
                            order_candidates: Vec::new(),
                            applied_or_declined: applied_keys,
                        },
                    ));
                    return Ok(());
                }
                super::event_replacement::TokenCreationReplacementOutcome::ChooseOrder(ord) => {
                    let super::event_replacement::TokenReplacementOrder {
                        chooser,
                        candidates,
                        current_tokens,
                        applied_keys,
                    } = *ord;
                    self.pending_token_replacement = Some(Box::new(
                        super::event_replacement::PendingTokenReplacement {
                            attach_after_creation: work.attach_after_creation,
                            mobilize: work.mobilize,
                            replaced_groups,
                            body_replacements,
                            current_owner_creator: owner_creator,
                            current_entering_controller: entering_ctrl,
                            current_tokens,
                            current_enters_tapped: enters_tapped,
                            current_preset_host: preset_host,
                            remaining_groups: remaining.collect(),
                            candidate_source: None,
                            candidate_ability: crate::characteristics::StaticAbilityId(0),
                            candidate_filter: None,
                            chooser,
                            definitions: Vec::new(),
                            copy_donor_program: None,
                            order_candidates: candidates,
                            applied_or_declined: applied_keys,
                        },
                    ));
                    return Ok(());
                }
            }
        }

        self.finalize_materialized_token_entries(
            &current,
            controller,
            from_embalm,
            work.mobilize,
            defenders,
            work.attach_after_creation,
            replaced_groups,
            body_replacements,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn finalize_materialized_token_entries(
        &mut self,
        current: &EvaluatedCharacteristics,
        controller: SeatId,
        from_embalm: bool,
        mobilize: bool,
        defenders: BTreeMap<TargetRef, SeatId>,
        attach_after_creation: Option<ObjectId>,
        mut groups: Vec<super::event_replacement::TokenGroupEntry>,
        body_replacements: Vec<super::event_replacement::EventBodyReplacement>,
    ) -> Result<(), EffectError> {
        let mut bonus_groups: Vec<super::event_replacement::TokenGroupEntry> = Vec::new();
        for (owner_creator, entering_ctrl, count, definition, enters_tapped, _) in &mut groups {
            if *count == 0 {
                continue;
            }
            *count =
                self.adjusted_token_count(current, *entering_ctrl, *count, Some(definition))?;
            if *count > 0 {
                // CR 616.1b: Bonus-token replacements ("would be created under your control",
                // e.g. Chatterfang / Peregrin Took) check the post-control-replacement entering
                // controller, while the token's owner stays `owner_creator` per CR 111.2.
                for (bonus_prog, bonus_count) in self.bonus_tokens_for_creation_with_program(
                    current,
                    *entering_ctrl,
                    *count,
                    Some(definition),
                )? {
                    if bonus_count > 0 {
                        // CR 616.1f / 614.6: Bonus tokens added to a modified token-creation
                        // event (e.g. Peregrin Took adding a Food) can become newly applicable
                        // to other token-creation replacement effects (e.g. Academy Manufactor
                        // replacing that Food with Clue + Food + Treasure) in the same event,
                        // and every resulting token inherits the event's entry modifiers.
                        let replaced_bonus = match self.apply_token_creation_replacements(
                            current,
                            *entering_ctrl,
                            bonus_count,
                            &bonus_prog,
                        )? {
                            super::event_replacement::TokenCreationReplacementOutcome::Tokens(
                                pairs,
                            ) => pairs,
                            _ => vec![(bonus_prog, bonus_count)],
                        };
                        for (rep_prog, rep_count) in replaced_bonus {
                            if rep_count > 0 {
                                bonus_groups.push((
                                    *owner_creator,
                                    *entering_ctrl,
                                    rep_count,
                                    rep_prog,
                                    *enters_tapped,
                                    None,
                                ));
                            }
                        }
                    }
                }
            }
        }
        groups.extend(bonus_groups);
        let total = groups
            .iter()
            .try_fold(0usize, |sum, (_, _, count, _, _, _)| {
                sum.checked_add(*count).ok_or(EffectError::TokenCapacity)
            })?;
        let count = u64::try_from(total).map_err(|_| EffectError::TokenCapacity)?;
        self.window
            .cards()
            .revision()
            .checked_add(count)
            .ok_or(StackWindowError::Objects(
                crate::object_identity::ObjectIdentityError::RevisionExhausted,
            ))?;
        self.window
            .cards()
            .next_identity_sequence()
            .checked_add(count)
            .ok_or(StackWindowError::Objects(
                crate::object_identity::ObjectIdentityError::IdentityExhausted,
            ))?;
        let mut members = Vec::new();
        members
            .try_reserve_exact(total)
            .map_err(|_| EffectError::TokenCapacity)?;
        let mut encore_defenders = Vec::new();
        if !groups.is_empty()
            && matches!(
                self.current_instruction()?,
                Instruction::StackOp(spec)
                    if matches!(spec.op, crate::toolbox::StackOpKind::Encore)
            )
        {
            let opponents = self.opponents_of(controller)?;
            if opponents.len() != groups.len() {
                return Err(EffectError::InconsistentProgram);
            }
            encore_defenders
                .try_reserve_exact(total)
                .map_err(|_| EffectError::TokenCapacity)?;
            for (opponent, (_, _, count, _, _, _)) in opponents.into_iter().zip(&groups) {
                encore_defenders.extend(std::iter::repeat_n(opponent, *count));
            }
        }
        let mut aura_hosts = BTreeMap::new();
        let mut entry_controllers = BTreeMap::new();
        for (owner_creator, entering_ctrl, count, definition, enters_tapped, preset_host) in groups
        {
            let is_aura = definition
                .permanent()
                .and_then(|perm| perm.attachment.as_ref())
                .is_some_and(|att| matches!(att, crate::attachment::AttachmentKind::Aura(_)));
            for _ in 0..count {
                let member = TokenBatchMember::new(members.len());
                if is_aura && let Some(host) = preset_host {
                    aura_hosts.insert(member, host);
                }
                if entering_ctrl != owner_creator {
                    entry_controllers.insert(member, entering_ctrl);
                }
                members.push(TokenEntryPreview {
                    enters_tapped,
                    member,
                    creator: owner_creator,
                    definition: definition.clone(),
                });
            }
        }
        if members.is_empty() {
            let cursor = self
                .resolution_cursor_mut()
                .ok_or(EffectError::WrongResolutionFrame)?;
            let (entry, instruction) = (cursor.entry, cursor.instruction);
            cursor.last_created_tokens.clear();
            cursor.results.last_singular_token_reflexive_count = Some((instruction, 0));
            self.advance_instruction()?;
            #[cfg(test)]
            characteristic_observations::instruction(self, "Completed", entry, instruction, None);
            #[cfg(not(test))]
            let _ = (entry, instruction);
            return Ok(());
        }
        let mut groups = Vec::new();
        for chooser in self.window.apnap_players()? {
            let offered = members
                .iter()
                .filter(|m| {
                    entry_controllers
                        .get(&m.member)
                        .copied()
                        .unwrap_or(m.creator)
                        == chooser
                })
                .map(|m| m.member)
                .collect::<Vec<_>>();
            if !offered.is_empty() {
                groups.push(TimestampGroup {
                    chooser,
                    members: offered,
                });
            }
        }
        let copy_pool = if members
            .iter()
            .any(|member| member.definition.entry_copy.is_some())
            || (members
                .iter()
                .any(|member| member.definition.has_type(CardType::Creature))
                && entry_copy::EntryCopyPool::has_battlefield_copy_rules(current, true))
        {
            entry_copy::EntryCopyPool::capture(self, current)?
        } else {
            entry_copy::EntryCopyPool::default()
        };
        let Some(PendingWork::Resolution(cursor)) = self.pending_work.take() else {
            return Err(EffectError::WrongResolutionFrame);
        };
        self.pending_work = Some(PendingWork::TokenEntry(Box::new(TokenEntryWork {
            devour: None,
            cursor,
            members,
            groups,
            next_group: 0,
            attach_after_creation,
            timestamp_order: Vec::new(),
            mobilize,
            from_embalm,
            encore_defenders,
            defenders,
            chosen_defenders: Vec::new(),
            entry_choices: BTreeMap::new(),
            entry_controllers,
            aura_hosts,
            copy_pool,
            used_intrinsic_copies: BTreeMap::new(),
            used_battlefield_copies: BTreeMap::new(),
            copied: BTreeMap::new(),
            original_definitions: BTreeMap::new(),
            body_replacements,
        })));
        Ok(())
    }

    fn token_timestamp_frame(&self) -> Result<TokenTimestampOrder, EffectError> {
        let Some(PendingWork::TokenEntry(work)) = &self.pending_work else {
            return Err(EffectError::WrongTimestampOrderFrame);
        };
        let group = work
            .groups
            .get(work.next_group)
            .ok_or(EffectError::WrongTimestampOrderFrame)?;
        if group.members.len() < 2
            || self.window.resolving().map(|e| e.id()) != Some(work.cursor.entry)
        {
            return Err(EffectError::WrongTimestampOrderFrame);
        }
        let members = group
            .members
            .iter()
            .map(|member| {
                work.members
                    .get(member.ordinal())
                    .cloned()
                    .ok_or(EffectError::InconsistentProgram)
            })
            .collect::<Result<_, _>>()?;
        Ok(TokenTimestampOrder {
            revision: self.revision,
            entry: work.cursor.entry,
            instruction: work.cursor.instruction,
            chooser: group.chooser,
            members,
        })
    }

    pub(super) fn accept_token_timestamp_order(
        &self,
        expected: u64,
        frame: &TokenTimestampOrder,
        actor: SeatId,
        order: Vec<TokenBatchMember>,
    ) -> Result<Self, EffectError> {
        let revision = self.next_revision(expected)?;
        if &self.token_timestamp_frame()? != frame {
            return Err(EffectError::WrongTimestampOrderFrame);
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        let supplied = order.iter().copied().collect::<BTreeSet<_>>();
        let offered = frame
            .members()
            .iter()
            .map(|m| m.member)
            .collect::<BTreeSet<_>>();
        if order.len() != offered.len() || supplied.len() != order.len() || supplied != offered {
            return Err(EffectError::IllegalTimestampOrder);
        }
        let mut next = self.clone();
        let Some(PendingWork::TokenEntry(work)) = &mut next.pending_work else {
            return Err(EffectError::WrongTimestampOrderFrame);
        };
        work.timestamp_order.extend(order);
        work.next_group = work
            .next_group
            .checked_add(1)
            .ok_or(EffectError::TokenCapacity)?;
        next.revision = revision;
        Ok(next)
    }

    fn token_defender_frame(&self) -> Result<crate::token::TokenDefenderFrame, EffectError> {
        let Some(PendingWork::TokenEntry(work)) = &self.pending_work else {
            return Err(EffectError::WrongResolutionFrame);
        };
        let member = work
            .members
            .get(work.chosen_defenders.len())
            .ok_or(EffectError::WrongResolutionFrame)?;
        if work.defenders.len() < 2 || work.next_group != work.groups.len() {
            return Err(EffectError::WrongResolutionFrame);
        }
        Ok(crate::token::TokenDefenderFrame {
            revision: self.revision,
            entry: work.cursor.entry,
            instruction: work.cursor.instruction,
            member: member.member,
            chooser: member.creator,
            defenders: work.defenders.clone(),
        })
    }
    pub(super) fn accept_token_defender(
        &self,
        expected: u64,
        frame: &crate::token::TokenDefenderFrame,
        actor: SeatId,
        defender: TargetRef,
    ) -> Result<Self, EffectError> {
        let revision = self.next_revision(expected)?;
        if &self.token_defender_frame()? != frame {
            return Err(EffectError::WrongResolutionFrame);
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        if !frame.defenders.contains_key(&defender) {
            return Err(CombatError::IllegalDefender.into());
        }
        let mut next = self.clone();
        let Some(PendingWork::TokenEntry(work)) = &mut next.pending_work else {
            return Err(EffectError::WrongResolutionFrame);
        };
        work.chosen_defenders.push(defender);
        next.revision = revision;
        Ok(next)
    }

    fn token_copy_frame(&self) -> Result<Option<ZoneReplacementFrame>, EffectError> {
        let Some(PendingWork::TokenEntry(work)) = &self.pending_work else {
            return Err(EffectError::WrongResolutionFrame);
        };
        for member in work
            .groups
            .iter()
            .flat_map(|group| group.members.iter())
            .map(|member| &work.members[member.ordinal()])
        {
            let chooser = work
                .entry_controllers
                .get(&member.member)
                .copied()
                .unwrap_or(member.creator);
            let donors = member
                .definition
                .entry_copy
                .as_ref()
                .filter(|rule| {
                    work.used_intrinsic_copies
                        .get(&member.member)
                        .is_none_or(|used| !used.contains(rule))
                })
                .map(|rule| work.copy_pool.domain(rule, chooser))
                .unwrap_or_default();
            let battlefield_donors = if member.definition.has_type(CardType::Creature) {
                work.copy_pool
                    .token_donors(chooser)
                    .iter()
                    .copied()
                    .filter(|(source, _)| {
                        work.used_battlefield_copies
                            .get(&member.member)
                            .is_none_or(|used| !used.contains(source))
                    })
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            if !donors.is_empty() || !battlefield_donors.is_empty() {
                return Ok(Some(ZoneReplacementFrame::token_copy(
                    self.revision,
                    work.cursor.entry,
                    work.cursor.instruction,
                    chooser,
                    member.member,
                    donors,
                    battlefield_donors,
                )));
            }
        }
        Ok(None)
    }

    fn apply_token_entry_copy(
        &mut self,
        frame: &ZoneReplacementFrame,
        reply: ZoneReplacementReply,
    ) -> Result<(), EffectError> {
        let ZoneReplacementRequest::EntryCopy {
            object: zone_replacement::EntryCopySubject::Token(key),
            donors,
            battlefield_donors,
        } = frame.request()
        else {
            return Err(EffectError::WrongResolutionFrame);
        };
        let Some(PendingWork::TokenEntry(work)) = &mut self.pending_work else {
            return Err(EffectError::WrongResolutionFrame);
        };
        let member = &mut work.members[key.ordinal()];
        let previous = work.copied.get(key);
        let copy = match reply {
            ZoneReplacementReply::EntryCopy(donor) if !donors.is_empty() => {
                let rule = member
                    .definition
                    .entry_copy
                    .as_ref()
                    .ok_or(EffectError::WrongResolutionFrame)?;
                work.used_intrinsic_copies
                    .entry(*key)
                    .or_default()
                    .push(rule.clone());
                let own_prog = work
                    .original_definitions
                    .get(key)
                    .unwrap_or(&member.definition);
                donor
                    .map(|id| {
                        work.copy_pool.select_for_token(
                            rule,
                            frame.chooser(),
                            id,
                            previous,
                            own_prog,
                            work.from_embalm,
                        )
                    })
                    .transpose()?
            }
            ZoneReplacementReply::EntryCopyFromPermanent(source) => {
                let donor = battlefield_donors
                    .iter()
                    .find_map(|&(candidate, donor)| (candidate == source).then_some(donor))
                    .ok_or(EffectError::IllegalTarget)?;
                work.used_battlefield_copies
                    .entry(*key)
                    .or_default()
                    .insert(source);
                Some(work.copy_pool.battlefield_copy(donor, previous)?)
            }
            _ => return Err(EffectError::WrongDecisionKind),
        };
        if let Some(copy) = copy {
            work.original_definitions
                .entry(*key)
                .or_insert_with(|| member.definition.clone());
            member.definition = (*copy.definition).clone();
            work.copied.insert(*key, copy);
        }
        Ok(())
    }

    pub(super) fn resume_token_copy(
        &self,
        expected: u64,
        frame: &ZoneReplacementFrame,
        actor: SeatId,
        reply: DecisionReply,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if matches!(
            &self.pending_work,
            Some(PendingWork::TokenEntry(work)) if work.devour.is_some()
        ) {
            let DecisionReply::ZoneReplacement(reply) = reply else {
                return Err(EffectError::WrongDecisionKind);
            };
            let mut next = self.clone();
            let Some(PendingWork::TokenEntry(work)) = &mut next.pending_work else {
                return Err(EffectError::WrongPhase);
            };
            work.devour
                .as_mut()
                .ok_or(EffectError::WrongPhase)?
                .accept(self.revision, frame, actor, reply)?;
            next.revision = revision;
            return next.progress_rules(
                DamageJournal::default(),
                vec![],
                vec![],
                DrawJournal::default(),
                RulesJournal::default(),
            );
        }
        if self.token_controller_frame()?.is_some()
            || self.token_copy_frame()?.as_ref() != Some(frame)
        {
            return Err(EffectError::WrongResolutionFrame);
        }
        if frame.chooser() != actor {
            return Err(EffectError::WrongChooser);
        }
        let DecisionReply::ZoneReplacement(reply) = reply else {
            return Err(EffectError::WrongDecisionKind);
        };
        let mut next = self.clone();
        next.apply_token_entry_copy(frame, reply)?;
        next.revision = revision;
        next.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            RulesJournal::default(),
        )
    }

    fn token_controller_frame(
        &self,
    ) -> Result<Option<crate::token::TokenEntryChoiceFrame>, EffectError> {
        let Some(PendingWork::TokenEntry(work)) = &self.pending_work else {
            return Err(EffectError::WrongResolutionFrame);
        };
        for member in work
            .groups
            .iter()
            .flat_map(|group| &group.members)
            .map(|key| &work.members[key.ordinal()])
        {
            let rule = crate::land::EntryTap::ChosenOpponentControls;
            if member
                .definition
                .permanent()
                .is_some_and(|p| p.entry_tap == Some(rule))
                && !work.entry_controllers.contains_key(&member.member)
                && !self.opponents_of(member.creator)?.is_empty()
            {
                return Ok(Some(crate::token::TokenEntryChoiceFrame {
                    revision: self.revision,
                    chooser: member.creator,
                    member: member.member,
                    preview: Box::new(member.clone()),
                    card_names: None,
                    rule,
                    eligible_reveals: Vec::new(),
                }));
            }
        }
        Ok(None)
    }

    fn token_entry_choice_frame(
        &self,
    ) -> Result<Option<crate::token::TokenEntryChoiceFrame>, EffectError> {
        let Some(PendingWork::TokenEntry(work)) = &self.pending_work else {
            return Err(EffectError::WrongResolutionFrame);
        };
        for member in work
            .groups
            .iter()
            .flat_map(|group| group.members.iter())
            .filter_map(|key| work.members.get(key.ordinal()))
        {
            if work.entry_choices.contains_key(&member.member) {
                continue;
            }
            let chooser = work
                .entry_controllers
                .get(&member.member)
                .copied()
                .unwrap_or(member.creator);
            let Some(rule) = member.definition.permanent().and_then(|p| p.entry_tap) else {
                continue;
            };
            let eligible_reveals = match rule {
                crate::land::EntryTap::ReadAhead { .. }
                | crate::land::EntryTap::AlwaysChooseColor
                | crate::land::EntryTap::AlwaysChooseColorExcept(_)
                | crate::land::EntryTap::ChooseColor
                | crate::land::EntryTap::ChooseColorExcept(_)
                | crate::land::EntryTap::ChooseCreatureType
                | crate::land::EntryTap::ChooseCardName
                | crate::land::EntryTap::ChooseNonlandCardName
                | crate::land::EntryTap::ChooseCreatureCardName
                | crate::land::EntryTap::ChooseOpponent
                | crate::land::EntryTap::ChoosePlayer
                | crate::land::EntryTap::ChooseTwoPlayers
                | crate::land::EntryTap::ChooseCardType
                | crate::land::EntryTap::ChooseBasicLandType
                | crate::land::EntryTap::ChooseOddOrEven
                | crate::land::EntryTap::ChooseKhansOrDragons
                | crate::land::EntryTap::ChooseOptions(_)
                | crate::land::EntryTap::Unleash
                | crate::land::EntryTap::Riot
                | crate::land::EntryTap::Tribute(_)
                | crate::land::EntryTap::SiegeProtector
                | crate::land::EntryTap::UnlessPayLife(_)
                | crate::land::EntryTap::MayEnterTapped
                | crate::land::EntryTap::ChooseProgramOptions { .. }
                | crate::land::EntryTap::ChooseLinkedExileCard { .. }
                | crate::land::EntryTap::ChooseText(_) => Vec::new(),
                crate::land::EntryTap::ChoosePermanent { .. } => {
                    let evaluated = self.evaluated_characteristics()?;
                    let filter = member.definition.entry_choice_filter.as_deref().copied();
                    let excluded = BTreeSet::new();
                    evaluated
                        .objects
                        .values()
                        .filter(|p| {
                            p.zone == ObjectZone::Battlefield
                                && filter.is_none_or(|f| {
                                    self.matches_object_filter(
                                        f, p, chooser, None, &excluded, &evaluated,
                                    )
                                })
                        })
                        .map(|p| p.object)
                        .collect()
                }
                crate::land::EntryTap::UnlessRevealHandLandType(a, b) => {
                    let evaluated = self.evaluated_characteristics()?;
                    self.window
                        .cards()
                        .iter()
                        .filter(|card| {
                            card.card_id().is_some() && card.zone() == ObjectZone::Hand(chooser)
                        })
                        .filter(|card| {
                            evaluated.get(card.id()).is_some_and(|c| {
                                c.has_type(CardType::Land)
                                    && (c.current_land_subtypes.contains(&a.land_type())
                                        || c.current_land_subtypes.contains(&b.land_type()))
                            })
                        })
                        .map(GameObject::id)
                        .collect()
                }
                crate::land::EntryTap::UnlessRevealHandSubtype {
                    subtype,
                    or_control,
                } => {
                    let evaluated = self.evaluated_characteristics()?;
                    if or_control
                        && evaluated.objects.values().any(|p| {
                            p.zone == ObjectZone::Battlefield
                                && p.controller == Some(chooser)
                                && p.current_creature_subtypes.contains(&subtype)
                        })
                    {
                        continue;
                    }
                    self.window
                        .cards()
                        .iter()
                        .filter(|card| {
                            card.card_id().is_some() && card.zone() == ObjectZone::Hand(chooser)
                        })
                        .filter(|card| {
                            evaluated
                                .get(card.id())
                                .is_some_and(|c| c.current_creature_subtypes.contains(&subtype))
                        })
                        .map(GameObject::id)
                        .collect()
                }
                _ => continue,
            };
            let chooser = if matches!(rule, crate::land::EntryTap::Tribute(_)) {
                self.opponents_of(chooser)
                    .ok()
                    .and_then(|ops| ops.first().copied())
                    .unwrap_or(chooser)
            } else {
                chooser
            };
            return Ok(Some(crate::token::TokenEntryChoiceFrame {
                revision: self.revision,
                chooser,
                member: member.member,
                preview: Box::new(member.clone()),
                card_names: self.entry_card_names_for(rule, &member.definition),
                rule,
                eligible_reveals,
            }));
        }
        Ok(None)
    }
    pub(super) fn accept_token_entry_choice(
        &self,
        expected: u64,
        frame: &crate::token::TokenEntryChoiceFrame,
        actor: SeatId,
        choice: crate::land::EntryChoice,
    ) -> Result<Self, EffectError> {
        let revision = self.next_revision(expected)?;
        let issued = if let Some(controller) = self.token_controller_frame()? {
            Some(controller)
        } else if self.token_copy_frame()?.is_none() {
            self.token_entry_choice_frame()?
        } else {
            None
        };
        if issued.as_ref() != Some(frame) {
            return Err(EffectError::WrongResolutionFrame);
        }
        if actor != frame.chooser {
            return Err(EffectError::WrongChooser);
        }
        match (frame.rule, choice.clone()) {
            (
                crate::land::EntryTap::ChosenOpponentControls,
                crate::land::EntryChoice::Opponent(seat),
            ) if self.opponents_of(actor)?.contains(&seat) => {}
            (
                crate::land::EntryTap::AlwaysChooseColorExcept(excluded)
                | crate::land::EntryTap::ChooseColorExcept(excluded),
                crate::land::EntryChoice::Color(color),
            ) if color != excluded && color != ManaType::Colourless => {}
            (
                crate::land::EntryTap::ChooseColor | crate::land::EntryTap::AlwaysChooseColor,
                crate::land::EntryChoice::Color(color),
            ) if color != ManaType::Colourless => {}
            (
                crate::land::EntryTap::ReadAhead { final_chapter },
                crate::land::EntryChoice::Chapter(n),
            ) if (1..=final_chapter).contains(&n) => {}
            (
                crate::land::EntryTap::ChooseCreatureType,
                crate::land::EntryChoice::CreatureType(kind),
            ) if self.creature_vocabulary.label(kind).is_some() => {}
            (
                crate::land::EntryTap::ChooseCardName
                | crate::land::EntryTap::ChooseNonlandCardName
                | crate::land::EntryTap::ChooseCreatureCardName,
                crate::land::EntryChoice::CardName(index),
            ) if frame.card_names().get(index.0).is_some() => {}
            (
                crate::land::EntryTap::SiegeProtector | crate::land::EntryTap::ChooseOpponent,
                crate::land::EntryChoice::Opponent(player),
            ) if self.opponents_of(actor)?.contains(&player) => {}
            (crate::land::EntryTap::ChoosePlayer, crate::land::EntryChoice::Opponent(player))
                if self.window.participants().contains(&player) => {}
            (rule, crate::land::EntryChoice::OptionIndex(idx))
                if rule
                    .option_labels()
                    .is_some_and(|labels| usize::from(idx) < labels.len()) => {}
            (
                crate::land::EntryTap::ChooseProgramOptions { .. },
                crate::land::EntryChoice::OptionIndex(idx),
            ) if usize::from(idx) < frame.preview.definition.entry_choice_labels.len() => {}
            (crate::land::EntryTap::ChooseText(_), crate::land::EntryChoice::Text(ref text))
                if !text.trim().is_empty() => {}
            (
                crate::land::EntryTap::ChoosePermanent { optional: true, .. },
                crate::land::EntryChoice::Reveal(None),
            ) => {}
            (
                crate::land::EntryTap::ChoosePermanent { .. },
                crate::land::EntryChoice::Reveal(Some(id)),
            ) if frame.eligible_reveals.contains(&id) => {}
            (
                crate::land::EntryTap::ChooseTwoPlayers,
                crate::land::EntryChoice::Players(players),
            ) if self.valid_distinct_players(players) => {}
            (
                crate::land::EntryTap::UnlessRevealHandLandType(_, _)
                | crate::land::EntryTap::UnlessRevealHandSubtype { .. },
                crate::land::EntryChoice::Reveal(None),
            ) => {}
            (
                crate::land::EntryTap::UnlessRevealHandLandType(_, _)
                | crate::land::EntryTap::UnlessRevealHandSubtype { .. },
                crate::land::EntryChoice::Reveal(Some(id)),
            ) if frame.eligible_reveals.contains(&id) => {}
            (crate::land::EntryTap::UnlessPayLife(_), crate::land::EntryChoice::PayLife(false)) => {
            }
            (
                crate::land::EntryTap::UnlessPayLife(amount),
                crate::land::EntryChoice::PayLife(true),
            ) if amount > 0
                && self.evaluated_characteristics().ok().is_some_and(|ev| {
                    self.can_pay_life_at(&ev, actor, &i64::from(amount).into())
                }) => {}
            _ => return Err(EffectError::IllegalTarget),
        }
        let mut next = self.clone();
        let Some(PendingWork::TokenEntry(work)) = &mut next.pending_work else {
            return Err(EffectError::WrongResolutionFrame);
        };
        if let crate::land::EntryChoice::Opponent(seat) = choice {
            work.entry_controllers.insert(frame.member, seat);
        } else {
            work.entry_choices.insert(frame.member, choice);
        }
        next.revision = revision;
        Ok(next)
    }

    pub(super) fn resolve_create_aura_host(
        &self,
        resolving: &crate::stack_window::StackEntry,
        source: &crate::toolbox::ObjectQuery,
    ) -> Option<TargetRef> {
        if matches!(source, crate::toolbox::ObjectQuery::Bound(_)) {
            return self
                .eval_object_query_at(
                    resolving.controller(),
                    Some(resolving),
                    source,
                    self.resolution_cursor(),
                )
                .ok()
                .and_then(|objs| objs.into_iter().next())
                .map(TargetRef::Object);
        }
        match source.to_move_subject()? {
            crate::program::MoveSubjectRef::TargetObject => self
                .instruction_target(resolving)
                .ok()
                .map(|t| t.choice().target),
            crate::program::MoveSubjectRef::AbilitySource => match resolving.kind() {
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                    Some(TargetRef::Object(source.id()))
                }
                _ => None,
            },
            crate::program::MoveSubjectRef::TriggeringObject => self
                .execution_bindings(resolving.id())
                .and_then(|b| b.trigger.as_ref())
                .and_then(|t| t.causes.members().first())
                .and_then(|m| m.subject_object_id())
                .map(TargetRef::Object),
            crate::program::MoveSubjectRef::AttachedHost => match resolving.kind() {
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                    self.attachment_host_for_ability(source.id())
                }
                _ => None,
            },
            crate::program::MoveSubjectRef::RevealedCard => None,
            crate::program::MoveSubjectRef::CreatedTokens => self
                .resolution_cursor()
                .and_then(|c| c.last_created_tokens.first().copied())
                .map(TargetRef::Object),
            crate::program::MoveSubjectRef::LastMoved => self
                .resolution_cursor()
                .and_then(|c| {
                    c.results
                        .last_moved_objects
                        .first()
                        .copied()
                        .or(c.results.returned_target_permanent)
                })
                .map(TargetRef::Object),
            crate::program::MoveSubjectRef::RememberedFirst => self
                .legal_linked_targets()
                .ok()
                .flatten()
                .map(|(a, _)| TargetRef::Object(a)),
            crate::program::MoveSubjectRef::RememberedSecond => self
                .legal_linked_targets()
                .ok()
                .flatten()
                .map(|(_, b)| TargetRef::Object(b)),
            crate::program::MoveSubjectRef::Bound(slot) => self
                .resolution_cursor()
                .and_then(|c| c.env.target_objects(slot).into_iter().next())
                .map(TargetRef::Object),
        }
    }

    pub(super) fn token_aura_domain(
        &self,
        definition: &Program,
        creator: SeatId,
        current: &EvaluatedCharacteristics,
    ) -> Option<Vec<TargetRef>> {
        let crate::attachment::AttachmentKind::Aura(enchant) =
            definition.permanent()?.attachment.as_ref()?
        else {
            return None;
        };
        // CR 303.4h / 702.103b / 707.2: A bestowed creature's printed permanent definition carries
        // `AttachmentKind::Aura` for its cast-as-Aura mode, but a token copy of a bestowed creature
        // is an enchantment creature (not an Aura) and enters unattached rather than failing to enter.
        if definition.has_type(CardType::Creature)
            && !definition
                .enchantment_subtypes
                .contains(&crate::program::EnchantmentSubtype::Aura)
        {
            return None;
        }
        Some(if definition.has_type(CardType::Creature) {
            Vec::new()
        } else {
            self.aura_entry_domain(
                **enchant,
                creator,
                &super::protection::ProtectionSource::from(definition),
                current,
            )
        })
    }

    fn token_aura_frame(&self) -> Result<Option<crate::token::TokenAuraChoiceFrame>, EffectError> {
        let Some(PendingWork::TokenEntry(work)) = &self.pending_work else {
            return Err(EffectError::WrongResolutionFrame);
        };
        let current = self.evaluated_characteristics()?;
        for member in work.groups.iter().flat_map(|group| group.members.iter()) {
            if work.aura_hosts.contains_key(member) {
                continue;
            }
            let preview = &work.members[member.ordinal()];
            let chooser = work
                .entry_controllers
                .get(member)
                .copied()
                .unwrap_or(preview.creator);
            if let Some(domain) = self.token_aura_domain(&preview.definition, chooser, &current)
                && !domain.is_empty()
            {
                return Ok(Some(crate::token::TokenAuraChoiceFrame {
                    revision: self.revision,
                    chooser,
                    preview: Box::new(preview.clone()),
                    domain,
                }));
            }
        }
        Ok(None)
    }

    pub(super) fn accept_token_aura(
        &self,
        expected: u64,
        frame: &crate::token::TokenAuraChoiceFrame,
        actor: SeatId,
        target: TargetRef,
    ) -> Result<Self, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.token_aura_frame()?.as_ref() != Some(frame) {
            return Err(EffectError::WrongResolutionFrame);
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        if !frame.domain().contains(&target) {
            return Err(EffectError::IllegalTarget);
        }
        let mut next = self.clone();
        let Some(PendingWork::TokenEntry(work)) = &mut next.pending_work else {
            return Err(EffectError::WrongResolutionFrame);
        };
        work.aura_hosts.insert(frame.preview.member, target);
        next.revision = revision;
        Ok(next)
    }

    /// Advance forced groups or publish one complete batch; no partial entrant is
    /// observable during ordering. The shared driver handles the returned frame.
    pub(super) fn progress_token_entries(
        &mut self,
        append: &mut RulesJournal,
    ) -> Result<Option<EffectDecision>, EffectError> {
        let (pending_body_reps, body_cause) = {
            let Some(PendingWork::TokenEntry(work)) = &mut self.pending_work else {
                return Err(EffectError::WrongPhase);
            };
            (
                std::mem::take(&mut work.body_replacements),
                crate::occurrence::EventCause::Instruction {
                    entry: work.cursor.entry,
                    instruction: work.cursor.instruction,
                },
            )
        };
        for rep in pending_body_reps {
            self.execute_inline_replacement_body(&rep, body_cause.clone(), append)?;
        }
        let Some(PendingWork::TokenEntry(work)) = &mut self.pending_work else {
            return Err(EffectError::WrongPhase);
        };
        while let Some(group) = work.groups.get(work.next_group) {
            if group.members.len() > 1 {
                return self
                    .token_timestamp_frame()
                    .map(EffectDecision::TimestampOrder)
                    .map(Some);
            }
            work.timestamp_order.extend(group.members.iter().copied());
            work.next_group = work
                .next_group
                .checked_add(1)
                .ok_or(EffectError::TokenCapacity)?;
        }
        if work.chosen_defenders.len() < work.members.len() {
            match work.defenders.len() {
                0 => {}
                1 => {
                    let (&only, _) = work
                        .defenders
                        .first_key_value()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    work.chosen_defenders.resize(work.members.len(), only);
                }
                _ => {
                    return self
                        .token_defender_frame()
                        .map(EffectDecision::TokenDefender)
                        .map(Some);
                }
            }
        }
        loop {
            if let Some(frame) = self.token_controller_frame()? {
                return Ok(Some(EffectDecision::TokenEntryChoice(frame)));
            }
            let Some(frame) = self.token_copy_frame()? else {
                break;
            };
            if let ZoneReplacementRequest::EntryCopy {
                donors,
                battlefield_donors,
                ..
            } = frame.request()
                && donors.is_empty()
                && let [(source, _)] = battlefield_donors.as_slice()
            {
                self.apply_token_entry_copy(
                    &frame,
                    ZoneReplacementReply::EntryCopyFromPermanent(*source),
                )?;
                continue;
            }
            return Ok(Some(EffectDecision::ZoneReplacement(frame)));
        }
        if let Some(frame) = self.token_entry_choice_frame()? {
            return Ok(Some(EffectDecision::TokenEntryChoice(frame)));
        }
        if let Some(frame) = self.token_aura_frame()? {
            return Ok(Some(EffectDecision::TokenAuraChoice(frame)));
        }
        let Some(PendingWork::TokenEntry(work)) = &self.pending_work else {
            return Err(EffectError::WrongPhase);
        };
        let rules = work
            .members
            .iter()
            .filter_map(|member| {
                let chooser = match work.entry_choices.get(&member.member) {
                    Some(crate::land::EntryChoice::Opponent(seat)) => *seat,
                    _ => member.creator,
                };
                let specs = zone_replacement::devour::multipliers(&member.definition);
                if specs.is_empty() {
                    return None;
                }
                Some((
                    zone_replacement::EntryCopySubject::Token(member.member),
                    (chooser, specs),
                ))
            })
            .collect::<BTreeMap<_, _>>();
        let amplify_rules = work
            .members
            .iter()
            .filter_map(|member| {
                let chooser = match work.entry_choices.get(&member.member) {
                    Some(crate::land::EntryChoice::Opponent(seat)) => *seat,
                    _ => member.creator,
                };
                let specs = zone_replacement::devour::amplify_specs(&member.definition, None);
                if specs.is_empty() {
                    return None;
                }
                Some((
                    zone_replacement::EntryCopySubject::Token(member.member),
                    (chooser, specs),
                ))
            })
            .collect::<BTreeMap<_, _>>();
        if !rules.is_empty() || !amplify_rules.is_empty() {
            let mut fresh = self.begin_zone_replacements_with_entry(
                zone_replacement::AuthorizedZoneBatch {
                    cause: crate::occurrence::EventCause::Instruction {
                        entry: work.cursor.entry,
                        instruction: work.cursor.instruction,
                    },
                    action: crate::program::ZoneActionKind::EffectEnterBattlefield,
                    intents: Vec::new(),
                },
                Some(&BTreeMap::new()),
            )?;
            if !rules.is_empty() {
                fresh.enable_devour(self, rules);
            }
            if !amplify_rules.is_empty() {
                fresh.enable_amplify(self, amplify_rules);
            }
            let Some(PendingWork::TokenEntry(work)) = &mut self.pending_work else {
                return Err(EffectError::WrongPhase);
            };
            let batch = work.devour.get_or_insert_with(|| fresh.clone());
            if let Some(frame) = batch.progress(self.revision)? {
                return Ok(Some(frame));
            }
            batch.verify_initial(fresh)?;
        }
        let Some(PendingWork::TokenEntry(work)) = self.pending_work.take() else {
            return Err(EffectError::WrongPhase);
        };
        let TokenEntryWork {
            devour,
            mut cursor,
            members,
            timestamp_order,
            attach_after_creation,
            mobilize,
            encore_defenders,
            defenders,
            chosen_defenders,
            entry_choices,
            entry_controllers,
            aura_hosts,
            copied,
            original_definitions,
            ..
        } = *work;
        if timestamp_order.len() != members.len()
            || timestamp_order
                .iter()
                .copied()
                .collect::<BTreeSet<_>>()
                .len()
                != members.len()
        {
            return Err(EffectError::InconsistentProgram);
        }
        if let Some(batch) = &devour {
            batch.commit_devour(self, append)?;
        }
        let before = self.rules_snapshot(None)?;
        // An entry-copy replacement can turn only some members of a single batch into unattachable Auras.
        let current = before.view().evaluated;
        let admitted = members
            .iter()
            .filter(|member| {
                self.token_aura_domain(
                    &member.definition,
                    entry_controllers
                        .get(&member.member)
                        .copied()
                        .unwrap_or(member.creator),
                    &current,
                )
                .is_none_or(|hosts| !hosts.is_empty())
            })
            .collect::<Vec<_>>();
        if admitted.is_empty() {
            self.take_myriad_destinations(cursor.entry);
            self.pending_work = Some(PendingWork::Resolution(cursor));
            self.resolution_cursor_mut()
                .ok_or(EffectError::WrongResolutionFrame)?
                .last_created_tokens
                .clear();
            self.advance_instruction()?;
            return Ok(None);
        }
        let inputs = admitted
            .iter()
            .map(|m| {
                (
                    m.creator,
                    original_definitions
                        .get(&m.member)
                        .unwrap_or(&m.definition)
                        .clone(),
                )
            })
            .collect();
        let (window, objects) = self.window.record_token_creations(
            self.window.revision(),
            inputs,
            &self.creature_vocabulary,
        )?;
        let by_member = admitted
            .iter()
            .zip(&objects)
            .map(|(member, object)| (member.member, object.id()))
            .collect::<BTreeMap<_, _>>();
        let order = timestamp_order
            .iter()
            .filter_map(|member| by_member.get(member).copied())
            .collect::<Vec<_>>();
        self.window = window;
        if let Some(batch) = devour {
            for (&member, &id) in &by_member {
                let subject = zone_replacement::EntryCopySubject::Token(member);
                batch.record_devour(self, subject, id)?;
                let amp_amount = batch.amplify_counters(subject);
                if amp_amount > 0 {
                    self.prospective_amplify_counters.insert(id, amp_amount);
                }
            }
        }
        for (member, copy) in copied {
            let Some(&id) = by_member.get(&member) else {
                continue;
            };
            self.characteristics
                .entry_copies
                .insert(id, copy.definition);
            if copy.extra_counters > 0 {
                self.copy_entry_counters.insert(id, copy.extra_counters);
            }
            if !copy.extra_typed_counters.is_empty() {
                self.copy_entry_typed_counters
                    .insert(id, copy.extra_typed_counters);
            }
            if let Some(rider) = copy.on_copy_rider {
                self.pending_copy_riders.insert(id, rider);
            }
            if copy.until_end_of_turn {
                self.characteristics.until_eot_entry_copies.insert(id);
            }
            if copy.until_turned_face_down {
                self.characteristics
                    .until_turned_face_down_entry_copies
                    .insert(id);
            }
        }
        for member in admitted.iter().filter(|member| member.enters_tapped) {
            let id = by_member[&member.member];
            self.window.enter_tapped(id)?;
        }
        if std::mem::take(&mut cursor.results.next_token_copy_enters_transformed) {
            for member in &admitted {
                if member.definition.transform_back.is_some()
                    || member.definition.nightbound_back.is_some()
                {
                    let id = by_member[&member.member];
                    self.window.seed_transformed(id)?;
                }
            }
        }
        for (member, controller) in entry_controllers {
            let Some(&id) = by_member.get(&member) else {
                continue;
            };
            if members[member.ordinal()]
                .definition
                .permanent()
                .is_some_and(|p| p.entry_tap == Some(crate::land::EntryTap::ChosenOpponentControls))
            {
                self.entry_choices
                    .insert(id, crate::land::EntryChoice::Opponent(controller));
                self.characteristics
                    .entry_player_choices
                    .insert(id, controller);
            } else {
                self.window.set_entering_controller(id, controller)?;
            }
        }
        for (member, choice) in entry_choices {
            let Some(&id) = by_member.get(&member) else {
                continue;
            };
            match choice {
                crate::land::EntryChoice::Color(color) => {
                    self.entry_color_choices.insert(id, color);
                    if let Some(c) = color.color() {
                        self.characteristics.entry_color_choices.insert(id, c);
                    }
                }
                reveal @ (crate::land::EntryChoice::Players(_)
                | crate::land::EntryChoice::Opponent(_)
                | crate::land::EntryChoice::Reveal(_)
                | crate::land::EntryChoice::Chapter(_)
                | crate::land::EntryChoice::CardName(_)
                | crate::land::EntryChoice::PayLife(_)
                | crate::land::EntryChoice::OptionIndex(_)) => {
                    if let crate::land::EntryChoice::OptionIndex(idx) = reveal {
                        self.characteristics.entry_option_choices.insert(id, idx);
                        if let Some(crate::land::EntryTap::ChooseOptions(opts)) = self
                            .window
                            .cards()
                            .get(id)
                            .and_then(|c| c.card_id())
                            .and_then(|cid| self.programs.get(&cid))
                            .and_then(|p| p.permanent())
                            .and_then(|perm| perm.entry_tap)
                        {
                            if opts == crate::land::BASIC_LAND_TYPE_PAIR_LABELS.as_slice()
                                && let Some((first, _second)) =
                                    crate::land::decode_basic_land_type_pair(idx)
                            {
                                self.characteristics.entry_land_types.insert(id, first);
                            } else if let Some(n) = opts
                                .get(usize::from(idx))
                                .and_then(|label| label.parse::<u32>().ok())
                            {
                                self.characteristics.entry_chosen_numbers.insert(id, n);
                            }
                        }
                    } else if let crate::land::EntryChoice::CardName(index) = reveal {
                        let definition = &members[member.ordinal()].definition;
                        let rule = definition
                            .permanent()
                            .and_then(|p| p.entry_tap)
                            .ok_or(EffectError::InconsistentProgram)?;
                        let names = self
                            .entry_card_names_for(rule, definition)
                            .ok_or(EffectError::InconsistentProgram)?;
                        let name = names.get(index).ok_or(EffectError::IllegalTarget)?;
                        self.characteristics
                            .named_cards
                            .insert(id, name.as_str().to_owned());
                    } else if let crate::land::EntryChoice::Opponent(seat) = reveal {
                        self.characteristics.entry_player_choices.insert(id, seat);
                    }
                    self.entry_choices.insert(id, reveal);
                }
                crate::land::EntryChoice::CreatureType(kind) => {
                    self.entry_creature_type_choices.insert(id, kind);
                }
                crate::land::EntryChoice::Text(text) => {
                    self.characteristics
                        .record_entry_chosen_text(id, text.clone());
                    self.entry_choices
                        .insert(id, crate::land::EntryChoice::Text(text));
                }
            }
        }
        self.characteristics.register_battlefield_entries(&order)?;
        if let Some(StackPayload::Instructions(payload)) = self.payloads.get(&cursor.entry)
            && !payload.exiled_cost_objects.is_empty()
        {
            let exiled_cost_ids = payload.exiled_cost_objects.clone();
            for &id in &order {
                let linked = self.characteristics.linked_exiles.entry(id).or_default();
                for &exiled_id in &exiled_cost_ids {
                    if !linked.contains(&exiled_id) {
                        linked.push(exiled_id);
                    }
                    self.characteristics
                        .linked_exile_no_auto_return
                        .insert(exiled_id);
                }
            }
        }
        for &id in &order {
            if let Some(override_ctrl) = self.entry_controller_override(id)? {
                self.window.set_entering_controller(id, override_ctrl)?;
            }
        }
        self.apply_entry_copy_overrides_for_batch(&order)?;
        for (member, host) in aura_hosts {
            let Some(&aura) = by_member.get(&member) else {
                continue;
            };
            self.characteristics.attach(aura, host, true)?;
            self.queue_as_becomes_attached_choices_now(aura);
        }
        let mut interactive_token_as_enters: Vec<(ObjectId, SeatId, crate::program::AsEntersSpec)> =
            Vec::new();
        for member in &order {
            self.apply_entry_counters(&before, *member, PowerToughnessCounters::default(), 0)?;
            if let Some(spec) = self
                .copiable_program(*member)
                .and_then(|p| p.permanent())
                .and_then(|perm| perm.as_enters_body.as_deref())
                .cloned()
                && let Some(ctrl) = self
                    .window
                    .cards()
                    .get(*member)
                    .and_then(GameObject::controller)
            {
                if as_enters_flow::as_enters_instructions_need_prompt(&spec.body.instructions) {
                    interactive_token_as_enters.push((*member, ctrl, spec));
                } else {
                    let _ = self.apply_as_enters_spec_for(
                        *member,
                        ctrl,
                        None,
                        &spec,
                        crate::occurrence::EventCause::Instruction {
                            entry: cursor.entry,
                            instruction: cursor.instruction,
                        },
                        append,
                    )?;
                }
            }
        }
        if let Some(defenders) = self.take_myriad_destinations(cursor.entry) {
            if defenders.len() != members.len() {
                return Err(EffectError::InconsistentProgram);
            }
            for (member, object) in admitted.iter().zip(&objects) {
                let (seat, target) = defenders[member.member.ordinal()];
                self.put_attacking_at(object.id(), seat, target)?;
            }
        }
        for (member, object) in admitted.iter().zip(&objects) {
            if let Some(&target) = chosen_defenders.get(member.member.ordinal())
                && self
                    .window
                    .cards()
                    .get(object.id())
                    .and_then(GameObject::controller)
                    .is_some_and(|ctrl| self.is_active_seat(ctrl))
            {
                self.put_attacking_at(object.id(), defenders[&target], target)?;
            }
        }
        if mobilize {
            let binding = self
                .execution_bindings(cursor.entry)
                .and_then(|b| b.trigger.as_ref())
                .ok_or(EffectError::InconsistentProgram)?;
            let controller = self
                .window
                .resolving()
                .ok_or(EffectError::WrongPhase)?
                .controller();
            self.triggers.delay_sacrifice(
                binding.source.clone(),
                controller,
                crate::turn::Step::End,
                objects.iter().map(GameObject::id).collect(),
            );
        }
        let entry = cursor.entry;
        let instruction = cursor.instruction;
        self.pending_work = Some(PendingWork::Resolution(cursor));
        // CR 509.4b: Put tokens created "blocking target/that attacking creature" directly into
        // combat blocking that attacker (bypassing declare-blockers restrictions).
        let blocking_scope = self.current_instruction().ok().and_then(|inst| match inst {
            Instruction::CreateTokens { creations } => creations.iter().find_map(|c| {
                c.attacking_defender.filter(|s| {
                    matches!(
                        s,
                        crate::token::AttackingDefenderScope::BlockingTarget
                            | crate::token::AttackingDefenderScope::BlockingTriggerSubject
                    )
                })
            }),
            _ => None,
        });
        if let Some(bscope) = blocking_scope {
            let attacker_opt = match bscope {
                crate::token::AttackingDefenderScope::BlockingTarget => {
                    self.window.resolving().and_then(|e| {
                        e.targets()
                            .targets()
                            .iter()
                            .find_map(|t| match t.choice().target {
                                TargetRef::Object(id) => Some(id),
                                _ => None,
                            })
                    })
                }
                crate::token::AttackingDefenderScope::BlockingTriggerSubject => self
                    .execution_bindings(entry)
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| t.causes.members().first())
                    .and_then(|m| m.subject_object_id()),
                _ => None,
            };
            if let Some(attacker_id) = attacker_opt {
                for object in &objects {
                    self.put_blocking(object.id(), attacker_id)?;
                }
            }
        }
        self.emit_from(
            crate::occurrence::EventCause::Instruction { entry, instruction },
            &before,
            None,
            append,
            |_, current, _| {
                objects
                    .iter()
                    .map(|object| {
                        Ok(crate::occurrence::RulesOccurrence::TokenCreated {
                            creator: object.owner(),
                            after: Box::new(
                                current
                                    .appearance(object.id())
                                    .ok_or(EffectError::InconsistentProgram)?,
                            ),
                        })
                    })
                    .collect()
            },
        )?;
        if !encore_defenders.is_empty() {
            let entry = self
                .window
                .resolving()
                .ok_or(EffectError::WrongPhase)?
                .clone();
            let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry.id()) else {
                return Err(EffectError::InconsistentProgram);
            };
            let source = payload
                .encore_source
                .as_deref()
                .ok_or(EffectError::InconsistentProgram)?
                .clone();
            let ids = objects.iter().map(GameObject::id).collect::<Vec<_>>();
            self.encore_attack_targets.extend(
                admitted
                    .iter()
                    .zip(&ids)
                    .map(|(member, id)| (*id, encore_defenders[member.member.ordinal()])),
            );
            self.triggers.delay_sacrifice(
                source,
                entry.controller(),
                crate::turn::Step::End,
                ids.clone(),
            );
            self.modify_objects_for_duration(
                &entry,
                instruction,
                ids.into_iter().collect(),
                ResolvedParts(vec![ResolvedPart::Abilities(
                    AbilityChange::grant_keywords([KeywordAbility::Haste]),
                )]),
                ResolvedDuration::NoStatedDuration,
                append,
            )?;
        }
        if let Some(source) = attach_after_creation {
            match objects.as_slice() {
                [] => {}
                [token] => {
                    let target = TargetRef::Object(token.id());
                    let cut = self.rules_snapshot(None)?;
                    if let Some(change) = self.attach_if_legal(entry, source, target)? {
                        self.emit_from(
                            crate::occurrence::EventCause::Instruction { entry, instruction },
                            &cut,
                            None,
                            append,
                            |_, _, _| Ok(vec![change]),
                        )?;
                    }
                }
                tokens => {
                    let cursor = self
                        .resolution_cursor_mut()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    cursor.chosen_token_equipment = Some(source);
                    cursor.last_created_tokens = tokens.iter().map(GameObject::id).collect();
                    return Ok(None);
                }
            }
        }
        if let Some(Instruction::MutateObject(spec)) = self
            .stack_body(entry)
            .and_then(|body| body.instructions.get(instruction))
            .cloned()
            && matches!(
                spec.op,
                crate::toolbox::ObjectMutation::TokenAttach(
                    crate::toolbox::TokenAttachOp::CreateAuraAttached { .. }
                )
            )
        {
            let entry_obj = self.window.resolving().filter(|e| e.id() == entry).cloned();
            let host_target = entry_obj
                .as_ref()
                .and_then(|resolving| self.resolve_create_aura_host(resolving, &spec.source));
            if let Some(target) = host_target {
                for token in &objects {
                    let cut = self.rules_snapshot(None)?;
                    if let Some(change) = self.attach_if_legal(entry, token.id(), target)? {
                        self.emit_from(
                            crate::occurrence::EventCause::Instruction { entry, instruction },
                            &cut,
                            None,
                            append,
                            |_, _, _| Ok(vec![change]),
                        )?;
                    }
                }
            }
        }
        if let Some(Instruction::MutateObject(spec)) = self
            .stack_body(entry)
            .and_then(|body| body.instructions.get(instruction))
            && let crate::toolbox::ObjectMutation::TokenAttach(
                crate::toolbox::TokenAttachOp::CreateCopy(copy),
            ) = &spec.op
            && (copy.sacrifice_at_end_step || copy.exile_at_end_step)
            && !objects.is_empty()
        {
            let sacrifice_at_end_step = copy.sacrifice_at_end_step;
            let exile_at_end_step = copy.exile_at_end_step;
            let ids: Vec<ObjectId> = objects.iter().map(GameObject::id).collect();
            let resolving = self.window.resolving().cloned();
            if let Some(resolving) = resolving {
                let snapshot = self.rules_snapshot(None)?;
                let source_id = match resolving.kind() {
                    StackKind::CardSpell(id) => Some(*id),
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => Some(source.id()),
                    _ => None,
                };
                let appearance = source_id
                    .and_then(|sid| {
                        snapshot
                            .view()
                            .appearance(sid)
                            .or_else(|| self.departed_reflexive_sources.get(&sid).cloned())
                    })
                    .or_else(|| {
                        self.execution_bindings(entry)
                            .and_then(|b| b.trigger.as_ref())
                            .map(|t| t.source.clone())
                    });
                if let Some(app) = appearance {
                    if sacrifice_at_end_step {
                        self.triggers.delay_sacrifice(
                            app.clone(),
                            resolving.controller(),
                            crate::turn::Step::End,
                            ids.clone(),
                        );
                    }
                    if exile_at_end_step {
                        self.triggers.delay_exile(
                            app,
                            resolving.controller(),
                            crate::turn::Step::End,
                            ids,
                        );
                    }
                }
            }
        }
        if let Some(Instruction::MutatePlayer(spec)) = self
            .stack_body(entry)
            .and_then(|body| body.instructions.get(instruction))
            .cloned()
            && let crate::toolbox::PlayerMutation::KeywordAction(
                crate::toolbox::PlayerKeywordAction::Amass { amount, .. },
            ) = &spec.op
            && let Some(first_army) = objects.first().map(GameObject::id)
        {
            let controller = self
                .window
                .resolving()
                .ok_or(EffectError::WrongResolutionFrame)?
                .controller();
            let resolved_amt = self
                .resolve_value_expr(controller, amount)?
                .to_usize()
                .map_or(0u16, |n| u16::try_from(n).unwrap_or(u16::MAX));
            if resolved_amt > 0 {
                self.place_plus_one_counter_amount(
                    vec![first_army],
                    i64::from(resolved_amt).into(),
                    crate::occurrence::EventCause::Instruction { entry, instruction },
                    append,
                )?;
            }
            if let Some(cursor) = self.resolution_cursor_mut() {
                cursor.results.last_amassed_army = Some(first_army);
            }
        }
        let append_created_tokens = self
            .stack_body(entry)
            .and_then(|body| body.instructions.get(instruction))
            .is_some_and(|op| {
                matches!(
                    op,
                    Instruction::MutateObject(spec)
                        if matches!(
                            &spec.op,
                            crate::toolbox::ObjectMutation::TokenAttach(
                                crate::toolbox::TokenAttachOp::CreateCopy(copy)
                            ) if copy.mod_ext.append_created_tokens
                        )
                )
            });
        let created_ids: Vec<ObjectId> = objects.iter().map(GameObject::id).collect();
        let all_created_ids: Vec<ObjectId> = if append_created_tokens {
            let mut ids = self
                .resolution_cursor()
                .map(|c| c.last_created_tokens.clone())
                .unwrap_or_default();
            ids.extend(created_ids.iter().copied());
            ids
        } else {
            created_ids
        };
        let created_lki: Vec<crate::characteristics::ObjectCharacteristics> = {
            let evaluated = self.evaluated_characteristics()?;
            all_created_ids
                .iter()
                .filter_map(|id| evaluated.get(*id).cloned())
                .collect()
        };
        let singular_matching_count = match self
            .stack_body(entry)
            .and_then(|body| body.instructions.get(instruction))
        {
            Some(Instruction::CreateTokens { creations })
                if creations.len() == 1
                    && creations[0].amount == crate::program::ValueExpr::Literal(1.into()) =>
            {
                let req = creations[0].definition.program();
                // CR 701.7a / CR 613.1d / CR 603.12a: Check the token's own materialized
                // definition types/subtypes rather than Layer 4 static type additions (e.g.
                // Ragost making all artifacts Foods does not make a Clue/Treasure count as a
                // created Food for a singular reflexive trigger).
                let count = created_lki
                    .iter()
                    .filter(|lki| {
                        req.card_types.is_subset(&lki.defined.types)
                            && req
                                .creature_subtypes
                                .is_subset(&lki.defined.creature_subtypes)
                            && req
                                .artifact_subtypes
                                .is_subset(&lki.defined.artifact_subtypes)
                            && req
                                .enchantment_subtypes
                                .is_subset(&lki.defined.enchantment_subtypes)
                    })
                    .count();
                Some((instruction, count))
            }
            _ => None,
        };
        let cursor = self
            .resolution_cursor_mut()
            .ok_or(EffectError::WrongResolutionFrame)?;
        cursor.last_created_tokens = all_created_ids;
        cursor.results.last_action_lki = created_lki;
        cursor.results.last_action_count =
            Some(RulesInteger::from_usize(cursor.last_created_tokens.len()));
        cursor.results.last_singular_token_reflexive_count = singular_matching_count;
        self.advance_instruction()?;
        if !interactive_token_as_enters.is_empty()
            && let Some(PendingWork::Resolution(resume_cursor)) = self.pending_work.take()
        {
            let (first_obj, first_ctrl, first_spec) = interactive_token_as_enters.remove(0);
            let work = Self::build_token_as_enters_body_work(
                entry,
                instruction,
                first_obj,
                first_ctrl,
                first_spec,
                Box::new(resume_cursor),
                interactive_token_as_enters,
            );
            self.pending_work = Some(PendingWork::AsEntersBody(Box::new(work)));
        }
        #[cfg(test)]
        characteristic_observations::instruction(self, "Completed", entry, instruction, None);
        Ok(None)
    }
}
