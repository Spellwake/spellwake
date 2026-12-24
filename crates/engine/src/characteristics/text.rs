//! Semantic creature-type substitutions in printed definitions, never raw text.
use super::{Color, ColorFilter, StaticContinuousAbility, StaticRestriction, types::*};
use crate::mana::ManaOutput;
use crate::program::{ExecutableBody, Instruction};
use spellwake_contracts::creature_types::CreatureTypeId;
use std::collections::BTreeSet;

fn word(change: CreatureTypeTextChange, value: &mut CreatureTypeId) {
    if *value == change.from {
        *value = change.to;
    }
}
fn words(change: CreatureTypeTextChange, values: &mut BTreeSet<CreatureTypeId>) {
    if values.remove(&change.from) {
        values.insert(change.to);
    }
}
fn operand(change: CreatureTypeTextChange, value: &mut CreatureTypeWord) {
    match value {
        CreatureTypeWord::Literal(value) => word(change, value),
        // A slot denotes a runtime value, not a printed type word.
        CreatureTypeWord::Chosen(_) => {}
    }
}
fn subtypes<T>(
    change: CreatureTypeTextChange,
    value: &mut SubtypeOperation<T>,
    rewrite: impl Fn(CreatureTypeTextChange, &mut T),
) {
    match value {
        SubtypeOperation::Keep => {}
        SubtypeOperation::Remove(values) => words(change, values),
        SubtypeOperation::Add(value) | SubtypeOperation::Set(value) => rewrite(change, value),
    }
}
fn instruction_subtype(change: CreatureTypeTextChange, value: &mut InstructionSubtypeOperand) {
    match value {
        InstructionSubtypeOperand::Literal(values) => words(change, values),
        InstructionSubtypeOperand::Chosen(_) => {}
    }
}
fn static_subtype(change: CreatureTypeTextChange, value: &mut StaticSubtypeOperand) {
    match value {
        StaticSubtypeOperand::Literal(values)
        | StaticSubtypeOperand::ImprintedCreatureTypes { keep: values } => words(change, values),
        StaticSubtypeOperand::SourceCurrentSubtypes
        | StaticSubtypeOperand::SourceEntryCreatureType
        | StaticSubtypeOperand::AllCreatureTypes => {}
    }
}
pub(crate) fn static_source_condition(
    change: CreatureTypeTextChange,
    cond: &mut crate::toolbox::ConditionExpr,
) {
    cond.rewrite_creature_type(change.from, change.to);
}
pub(crate) fn rewrite_selector_creature_type(
    change: CreatureTypeTextChange,
    value: &mut PermanentSelector,
) {
    if let Some(kind) = &mut value.controlled_creatures_and_typed_tokens {
        word(change, kind);
    }
    for subtype in [
        &mut value.creature_subtype,
        &mut value.forbidden_creature_subtype,
    ]
    .into_iter()
    .flatten()
    {
        word(change, subtype);
    }
    words(change, &mut value.any_creature_subtypes);
    for set in [
        &mut value.required_subtypes,
        &mut value.any_subtypes,
        &mut value.forbidden_subtypes,
    ] {
        if set.remove(&SelectorSubtype::Creature(change.from)) {
            set.insert(SelectorSubtype::Creature(change.to));
        }
    }
    if let Some(cond) = &mut value.source_condition {
        static_source_condition(change, cond);
    }
    for branch in &mut value.any_of {
        rewrite_selector_creature_type(change, branch);
    }
}
fn numeric(change: CreatureTypeTextChange, value: &mut NumericExpression) {
    match value {
        NumericExpression::Literal(_)
        | NumericExpression::ZoneCount { .. }
        | NumericExpression::Counters { .. }
        | NumericExpression::ImprintedStat { .. }
        | NumericExpression::PlayerStat(_)
        | NumericExpression::AttachedAurasAndEquipment { .. }
        | NumericExpression::ConditionalBonus { .. } => {}
        NumericExpression::Count {
            selector: value, ..
        } => rewrite_selector_creature_type(change, value),
        NumericExpression::Eval(expr) => expr.rewrite_creature_type(change.from, change.to),
        NumericExpression::Add(lhs, rhs) => {
            numeric(change, lhs);
            numeric(change, rhs);
        }
        NumericExpression::Scale { expr, .. } | NumericExpression::Cap { expr, .. } => {
            numeric(change, expr);
        }
        NumericExpression::PerRecipient(
            crate::characteristics::RecipientMetric::AttachedMatching(filter),
        ) => {
            filter.rewrite_creature_type(change.from, change.to);
        }
        NumericExpression::PerRecipient(
            crate::characteristics::RecipientMetric::BushidoTotal
            | crate::characteristics::RecipientMetric::CreatureTypeCount
            | crate::characteristics::RecipientMetric::CounterCount(_),
        ) => {}
    }
}
fn rewrite_static_restriction(change: CreatureTypeTextChange, rule: &mut StaticRestriction) {
    match rule {
        StaticRestriction::ProhibitCasting {
            filter,
            player_condition,
            ..
        } => {
            filter.rewrite_creature_type(change.from, change.to);
            if let Some(cond) = player_condition {
                cond.rewrite_creature_type(change.from, change.to);
            }
        }
        StaticRestriction::CantPlayLands {
            player_condition,
            filter,
            ..
        } => {
            if let Some(cond) = player_condition {
                cond.rewrite_creature_type(change.from, change.to);
            }
            if let Some(f) = filter {
                f.rewrite_creature_type(change.from, change.to);
            }
        }
        StaticRestriction::OthersEnterTappedAndAttacking {
            selector,
            condition,
        } => {
            rewrite_selector_creature_type(change, selector);
            if let Some(cond) = condition {
                cond.rewrite_creature_type(change.from, change.to);
            }
        }
        StaticRestriction::PreventMatchingActivations {
            selector: sel,
            player_condition,
            ..
        }
        | StaticRestriction::PreventMatchingNonManaActivations {
            selector: sel,
            player_condition,
            ..
        } => {
            rewrite_selector_creature_type(change, sel);
            if let Some(cond) = player_condition {
                cond.rewrite_creature_type(change.from, change.to);
            }
        }
        StaticRestriction::OthersEnterTapped(sel)
        | StaticRestriction::PreventMatchingManaActivations { selector: sel }
        | StaticRestriction::PreventControlledTransform { selector: sel, .. }
        | StaticRestriction::IgnoreOpponentsHexproof { selector: sel, .. }
        | StaticRestriction::ActivateAbilitiesAsThoughHaste(sel)
        | StaticRestriction::CannotBeSacrificed(sel)
        | StaticRestriction::CantBeBeamedUp(sel)
        | StaticRestriction::CantBeBeamedUpForGranted(sel)
        | StaticRestriction::TriggeredAbilitiesCantCauseSacrificeOrExile {
            selector: sel, ..
        }
        | StaticRestriction::CannotBeUntapped(sel)
        | StaticRestriction::CantBeTargetedBy { selector: sel, .. }
        | StaticRestriction::CantBeTargetedByExtended { selector: sel, .. }
        | StaticRestriction::EnterUntapped(sel)
        | StaticRestriction::ProhibitEntering(sel)
        | StaticRestriction::PreventCounters {
            selector: Some(sel),
            ..
        } => rewrite_selector_creature_type(change, sel),
        _ => {}
    }
}
fn rewrite_battlefield_static_parts(change: CreatureTypeTextChange, parts: &mut StaticParts) {
    for part in &mut parts.0 {
        match part {
            StaticPart::Text(value) => {
                word(change, &mut value.from);
                word(change, &mut value.to);
            }
            StaticPart::AllColorWordsToSourceChosen => {}
            StaticPart::Type(value) | StaticPart::TypeWithSubtypes { base: value, .. } => {
                subtypes(change, &mut value.subtypes, static_subtype)
            }
            StaticPart::SetPT(value) | StaticPart::ModifyPT(value) => {
                numeric(change, &mut value.power);
                numeric(change, &mut value.toughness);
            }
            StaticPart::ModifyPTHalfUnits { .. } => {}
            StaticPart::SetPower(value) | StaticPart::SetToughness(value) => {
                numeric(change, value);
            }
            StaticPart::BlockingRestriction(
                BlockingRestriction::OnlyBlockedBySubtype(value)
                | BlockingRestriction::CannotBlockSubtype(value)
                | BlockingRestriction::CannotBeBlockedBySubtype(value),
            ) => word(change, value),
            StaticPart::BlockingRestriction(
                BlockingRestriction::CannotBlockMatching(filter, _)
                | BlockingRestriction::CannotBeBlockedByMatching(filter)
                | BlockingRestriction::OnlyBlockedByMatching(filter)
                | BlockingRestriction::CanBlockOnlyMatching(filter)
                | BlockingRestriction::CannotAttackUnlessDefenderControls(filter)
                | BlockingRestriction::MustBeBlockedByMatching { filter, .. },
            ) => filter.rewrite_creature_type(change.from, change.to),
            StaticPart::BlockingRestriction(_) => {}
            StaticPart::CombatDeclarationTax(tax) => {
                if let Some(filter) = tax.opposing_filter.as_deref_mut() {
                    filter.rewrite_creature_type(change.from, change.to);
                }
                if let Some(expr) = tax.generic_mana.as_mut() {
                    expr.rewrite_creature_type(change.from, change.to);
                }
                if let Some(expr) = tax.life.as_mut() {
                    expr.rewrite_creature_type(change.from, change.to);
                }
            }
            StaticPart::GrantRestriction(restriction) => {
                rewrite_static_restriction(change, restriction);
            }
            StaticPart::GrantStatic(ability) => {
                rewrite_static_ability(change, ability);
            }
            StaticPart::GrantZoneReplacement {
                ability: replacement,
                ..
            } => {
                if let crate::program::ZoneReplacementSubject::Matching { filter, .. } =
                    &mut replacement.subject
                {
                    filter.rewrite_creature_type(change.from, change.to);
                }
            }
            StaticPart::GrantActivated(ability)
            | StaticPart::GrantActivatedRestricted { ability, .. }
            | StaticPart::GrantLoyalty { ability, .. } => body(change, &mut ability.body),
            StaticPart::GrantSubtypeProtection { types, .. } => static_subtype(change, types),
            StaticPart::LandwalkOfBasicTypesAmong(filter) => {
                filter.rewrite_creature_type(change.from, change.to);
            }
            StaticPart::GrantTrigger(ability) => trigger(change, ability),
            StaticPart::Abilities(ability_change) => {
                for ability in &mut ability_change.granted_triggers {
                    trigger(change, ability);
                }
            }
            StaticPart::GrantStickerAbilities(super::StickerAbilitySource::MatchingObjects(
                clauses,
            )) => {
                for (filter, _) in clauses {
                    filter.rewrite_creature_type(change.from, change.to);
                }
            }
            StaticPart::GrantStickerAbilities(super::StickerAbilitySource::SourceObject)
            | StaticPart::Names(_)
            | StaticPart::ControlSourceController
            | StaticPart::ControlMonarch
            | StaticPart::Color(_)
            | StaticPart::InheritCounteredCreatureAbilities
            | StaticPart::InheritZoneAbilities { .. }
            | StaticPart::InheritExiledCreatureAbilities
            | StaticPart::GrantFixedColorMana(_)
            | StaticPart::GrantAnyColorMana
            | StaticPart::GrantMana(_)
            | StaticPart::GrantProtectionChosenColor
            | StaticPart::GrantProtectionChosenPlayer
            | StaticPart::RetainSourceAttachmentOnProtection
            | StaticPart::RetainAttachments { .. }
            | StaticPart::GrantProtectionControlledColors
            | StaticPart::SetPTToOwnManaValue
            | StaticPart::ModifyPTPerOwnColor { .. }
            | StaticPart::ExtraPowerUpActivation
            | StaticPart::SwitchPT => {}
        }
    }
}
fn rewrite_static_ability(change: CreatureTypeTextChange, ability: &mut StaticContinuousAbility) {
    ability.rewrite_creature_type_in_rule(change);
    if let StaticContinuousAbility::Battlefield {
        selector: target,
        parts,
        ..
    } = ability
    {
        rewrite_selector_creature_type(change, target);
        rewrite_battlefield_static_parts(change, parts);
    }
}
fn parts(change: CreatureTypeTextChange, value: &mut ResolvedPartsSpec) {
    for part in &mut value.0 {
        match part {
            ResolvedPartSpec::Abilities(ability_change) => {
                for ability in &mut ability_change.granted_triggers {
                    trigger(change, ability);
                }
            }
            ResolvedPartSpec::Text(value) => {
                operand(change, &mut value.from);
                operand(change, &mut value.to);
            }
            ResolvedPartSpec::Type(value)
            | ResolvedPartSpec::TypeWithSubtypes { base: value, .. } => {
                subtypes(change, &mut value.subtypes, instruction_subtype);
            }
            ResolvedPartSpec::GrantTrigger(ability) => trigger(change, ability),
            ResolvedPartSpec::GrantActivated(ability)
            | ResolvedPartSpec::GrantActivatedRestricted { ability, .. }
            | ResolvedPartSpec::GrantLoyalty { ability, .. } => {
                body(change, &mut ability.body);
            }
            ResolvedPartSpec::GrantAnyColorMana
            | ResolvedPartSpec::GrantFixedColorMana(_)
            | ResolvedPartSpec::GrantMana(_) => {}
            ResolvedPartSpec::InheritAbilitiesFrom { donor, .. } => {
                rewrite_object_query(change, donor);
            }
            ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::OnlyBlockedBySubtype(value)
                | BlockingRestriction::CannotBlockSubtype(value)
                | BlockingRestriction::CannotBeBlockedBySubtype(value),
            ) => word(change, value),
            ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::CannotBlockMatching(filter, _)
                | BlockingRestriction::CannotBeBlockedByMatching(filter)
                | BlockingRestriction::OnlyBlockedByMatching(filter)
                | BlockingRestriction::CanBlockOnlyMatching(filter)
                | BlockingRestriction::CannotAttackUnlessDefenderControls(filter)
                | BlockingRestriction::MustBeBlockedByMatching { filter, .. },
            ) => filter.rewrite_creature_type(change.from, change.to),
            ResolvedPartSpec::BlockingRestriction(_) => {}
            ResolvedPartSpec::CombatDeclarationTax(tax) => {
                if let Some(filter) = tax.opposing_filter.as_deref_mut() {
                    filter.rewrite_creature_type(change.from, change.to);
                }
                if let Some(expr) = tax.generic_mana.as_mut() {
                    expr.rewrite_creature_type(change.from, change.to);
                }
                if let Some(expr) = tax.life.as_mut() {
                    expr.rewrite_creature_type(change.from, change.to);
                }
            }
            ResolvedPartSpec::GrantStatic(ability) => {
                rewrite_static_ability(change, ability);
            }
            ResolvedPartSpec::GrantZoneReplacement {
                ability: replacement,
                ..
            } => {
                if let crate::program::ZoneReplacementSubject::Matching { filter, .. } =
                    &mut replacement.subject
                {
                    filter.rewrite_creature_type(change.from, change.to);
                }
            }
            ResolvedPartSpec::ModifyPTExpr { power, toughness }
            | ResolvedPartSpec::SetPTExpr { power, toughness } => {
                power.rewrite_creature_type(change.from, change.to);
                toughness.rewrite_creature_type(change.from, change.to);
            }
            ResolvedPartSpec::SetPower(value) | ResolvedPartSpec::SetToughness(value) => {
                value.rewrite_creature_type(change.from, change.to);
            }
            ResolvedPartSpec::Names(_)
            | ResolvedPartSpec::BoundCardName(_)
            | ResolvedPartSpec::Control(_)
            | ResolvedPartSpec::Color(_)
            | ResolvedPartSpec::ModifyPTHalf { .. }
            | ResolvedPartSpec::ChosenColor { .. }
            | ResolvedPartSpec::BoundColors { .. }
            | ResolvedPartSpec::CannotAttackResolvingPlayer(_)
            | ResolvedPartSpec::OnlyBlockedByFlyingOrBoundPile { .. }
            | ResolvedPartSpec::ChosenBasicLandType { .. }
            | ResolvedPartSpec::WordTextChange(_)
            | ResolvedPartSpec::DynamicProtection(_)
            | ResolvedPartSpec::CannotBeTargetedByColors(_)
            | ResolvedPartSpec::CannotBeTargetedBySpellsOfColors(_)
            | ResolvedPartSpec::CannotBeTargetedByOpponents
            | ResolvedPartSpec::MustBlockSubject(_)
            | ResolvedPartSpec::SetPT(_)
            | ResolvedPartSpec::ModifyPT(_)
            | ResolvedPartSpec::ExtraPowerUpActivation
            | ResolvedPartSpec::SwitchPT => {}
        }
    }
}
pub(super) fn rewrite_executable_body(value: &mut ExecutableBody, change: CreatureTypeTextChange) {
    body(change, value);
}

pub(crate) fn rewrite_object_query(
    change: CreatureTypeTextChange,
    query: &mut crate::toolbox::ObjectQuery,
) {
    match query {
        crate::toolbox::ObjectQuery::ZoneScan { filter, slice, .. } => {
            filter.rewrite_creature_type(change.from, change.to);
            match slice {
                crate::toolbox::QuerySlice::Top(expr)
                | crate::toolbox::QuerySlice::Bottom(expr)
                | crate::toolbox::QuerySlice::AllButBottom(expr)
                | crate::toolbox::QuerySlice::UntilTotalManaValue(expr) => {
                    expr.rewrite_creature_type(change.from, change.to);
                }
                crate::toolbox::QuerySlice::UntilMatch {
                    filter,
                    count,
                    max_cards,
                    ..
                } => {
                    filter.rewrite_creature_type(change.from, change.to);
                    count.rewrite_creature_type(change.from, change.to);
                    if let Some(max_expr) = max_cards {
                        max_expr.rewrite_creature_type(change.from, change.to);
                    }
                }
                crate::toolbox::QuerySlice::All => {}
            }
        }
        crate::toolbox::ObjectQuery::BoundFiltered { filter, .. } => {
            filter.rewrite_creature_type(change.from, change.to);
        }
        crate::toolbox::ObjectQuery::Filtered { source, filter } => {
            rewrite_object_query(change, source);
            filter.rewrite_creature_type(change.from, change.to);
        }
        crate::toolbox::ObjectQuery::Take { source, count } => {
            rewrite_object_query(change, source);
            count.rewrite_creature_type(change.from, change.to);
        }
        crate::toolbox::ObjectQuery::EffectSubject(subject) => {
            subject.rewrite_creature_type(change.from, change.to);
        }
        crate::toolbox::ObjectQuery::Tagged {
            filter: Some(filter),
            ..
        } => {
            filter.rewrite_creature_type(change.from, change.to);
        }
        crate::toolbox::ObjectQuery::Union(parts) => {
            for part in parts {
                rewrite_object_query(change, part);
            }
        }
        crate::toolbox::ObjectQuery::Difference(left, right)
        | crate::toolbox::ObjectQuery::Intersect(left, right) => {
            rewrite_object_query(change, left);
            rewrite_object_query(change, right);
        }
        crate::toolbox::ObjectQuery::NameExtremum { source, among, .. } => {
            rewrite_object_query(change, source);
            if let Some(a) = among {
                rewrite_object_query(change, a);
            }
        }
        _ => {}
    }
}

fn rewrite_condition_expr(
    change: CreatureTypeTextChange,
    cond: &mut crate::toolbox::ConditionExpr,
) {
    match cond {
        crate::toolbox::ConditionExpr::Always(_)
        | crate::toolbox::ConditionExpr::BoundBool(_)
        | crate::toolbox::ConditionExpr::TargetIsPlayer
        | crate::toolbox::ConditionExpr::RoomDoorUnlocked(_)
        | crate::toolbox::ConditionExpr::ClassLevel { .. }
        | crate::toolbox::ConditionExpr::PreviousTurnCasts(_)
        | crate::toolbox::ConditionExpr::TriggeringAbilityNotMana
        | crate::toolbox::ConditionExpr::ControlsMeldPair
        | crate::toolbox::ConditionExpr::PlayerCount { .. }
        | crate::toolbox::ConditionExpr::AnyOpponentLostLifeAtLeast(_)
        | crate::toolbox::ConditionExpr::TurnDamageSources { .. }
        | crate::toolbox::ConditionExpr::EachCouldExchangeBlockers { .. }
        | crate::toolbox::ConditionExpr::SpellWouldDestroy { .. }
        | crate::toolbox::ConditionExpr::AllShareCardType { .. } => {}
        crate::toolbox::ConditionExpr::SelectorCount { selector, .. }
        | crate::toolbox::ConditionExpr::AttachedHostMatches(selector) => {
            rewrite_selector_creature_type(change, selector);
        }
        crate::toolbox::ConditionExpr::ControlsSameNameCount { filter, .. } => {
            filter.rewrite_creature_type(change.from, change.to);
        }
        crate::toolbox::ConditionExpr::Compare { left, right, .. } => {
            left.rewrite_creature_type(change.from, change.to);
            right.rewrite_creature_type(change.from, change.to);
        }
        crate::toolbox::ConditionExpr::Resolution(rc) => {
            rc.rewrite_creature_type(change.from, change.to);
        }
        crate::toolbox::ConditionExpr::NonEmpty(q)
        | crate::toolbox::ConditionExpr::HasTag { query: q, .. }
        | crate::toolbox::ConditionExpr::ObjectHasBoundCounterKind { query: q, .. }
        | crate::toolbox::ConditionExpr::AnyObjectHasActivatedAbility { query: q, .. } => {
            rewrite_object_query(change, q);
        }
        crate::toolbox::ConditionExpr::AllMatch { query, filter, .. }
        | crate::toolbox::ConditionExpr::AnyMatch { query, filter } => {
            rewrite_object_query(change, query);
            filter.rewrite_creature_type(change.from, change.to);
        }
        crate::toolbox::ConditionExpr::And(cs) | crate::toolbox::ConditionExpr::Or(cs) => {
            for c in cs {
                rewrite_condition_expr(change, c);
            }
        }
        crate::toolbox::ConditionExpr::Not(c) => rewrite_condition_expr(change, c),
    }
}

fn body(change: CreatureTypeTextChange, value: &mut ExecutableBody) {
    if let Some(modes) = &mut value.triggered_modes {
        for option in &mut modes.options {
            body(change, option);
        }
    }
    match &mut *value.target {
        crate::program::BodyTarget::Object { filter, .. } => {
            filter.rewrite_creature_type(change.from, change.to);
        }
        crate::program::BodyTarget::Spell { filter, .. } => {
            filter.rewrite_creature_type(change.from, change.to);
        }
        crate::program::BodyTarget::SpellOrPermanent { spell, permanent } => {
            spell.rewrite_creature_type(change.from, change.to);
            permanent.rewrite_creature_type(change.from, change.to);
        }
        crate::program::BodyTarget::MultiTarget(spec) => {
            spec.rewrite_creature_type(change.from, change.to);
        }
        _ => {}
    }
    for instruction in &mut value.instructions {
        let rewrite_amount = |amount: &mut crate::program::ValueExpr| {
            amount.rewrite_creature_type(change.from, change.to);
        };
        match instruction {
            Instruction::RepeatLoop(spec) => {
                if let Some(amount) = &mut spec.count {
                    rewrite_amount(amount);
                }
            }
            Instruction::CreateTokens { creations } => {
                for spec in creations {
                    rewrite_amount(&mut spec.amount);
                }
            }
            _ => {}
        }
        match instruction {
            Instruction::RepeatLoop(spec) => {
                body(change, &mut spec.body);
            }
            Instruction::DrawCards(spec) => {
                rewrite_amount(&mut spec.amount);
            }
            Instruction::AdjustLife(spec) => match &mut spec.op {
                crate::toolbox::LifeOp::Gain(v)
                | crate::toolbox::LifeOp::Lose(v)
                | crate::toolbox::LifeOp::GainHalfUnits(v)
                | crate::toolbox::LifeOp::LoseHalfUnits(v)
                | crate::toolbox::LifeOp::Set(v)
                | crate::toolbox::LifeOp::Pay(v)
                | crate::toolbox::LifeOp::Drain { amount: v, .. } => rewrite_amount(v),
                crate::toolbox::LifeOp::ExchangeWithStat { object, .. } => {
                    rewrite_object_query(change, object);
                }
                crate::toolbox::LifeOp::LoseHalf { .. }
                | crate::toolbox::LifeOp::ExchangeTotals { .. }
                | crate::toolbox::LifeOp::RedistributeTotals { .. } => {}
            },
            Instruction::DealDamage(spec) => {
                if let crate::toolbox::DamageSourceQuery::Objects(q) = &mut spec.source {
                    rewrite_object_query(change, q);
                }
                match &mut spec.recipients {
                    crate::toolbox::DamageTargetQuery::Objects(q)
                    | crate::toolbox::DamageTargetQuery::Both { objects: q, .. } => {
                        rewrite_object_query(change, q);
                    }
                    crate::toolbox::DamageTargetQuery::Fight { first, second }
                    | crate::toolbox::DamageTargetQuery::FightPairwise { first, second } => {
                        rewrite_object_query(change, first);
                        rewrite_object_query(change, second);
                    }
                    crate::toolbox::DamageTargetQuery::DividedEvenly { objects, total } => {
                        rewrite_object_query(change, objects);
                        rewrite_amount(total);
                    }
                    crate::toolbox::DamageTargetQuery::DividedAmong { objects, total, .. } => {
                        rewrite_object_query(change, objects);
                        rewrite_amount(total);
                    }
                    crate::toolbox::DamageTargetQuery::Relative(rel) => {
                        if let crate::program::DamageRecipientsRef::Group(group) = rel.as_mut() {
                            match group {
                                crate::program::DamageGroup::Filtered(f)
                                | crate::program::DamageGroup::FilteredAndPlayers {
                                    filter: f,
                                    ..
                                } => f.rewrite_creature_type(change.from, change.to),
                                crate::program::DamageGroup::CreaturesExcept(kind)
                                | crate::program::DamageGroup::CreaturesOfSubtype(kind) => {
                                    word(change, kind);
                                }
                                _ => {}
                            }
                        }
                    }
                    crate::toolbox::DamageTargetQuery::Divided { total, .. } => {
                        rewrite_amount(total);
                    }
                    crate::toolbox::DamageTargetQuery::Targets
                    | crate::toolbox::DamageTargetQuery::BoundTargets(_)
                    | crate::toolbox::DamageTargetQuery::Players(_)
                    | crate::toolbox::DamageTargetQuery::AnnouncedTargets { .. }
                    | crate::toolbox::DamageTargetQuery::FromPower(_)
                    | crate::toolbox::DamageTargetQuery::CreaturePowerToOther { .. }
                    | crate::toolbox::DamageTargetQuery::TargetControllersCreatures { .. }
                    | crate::toolbox::DamageTargetQuery::OrderedTargets { .. }
                    | crate::toolbox::DamageTargetQuery::DivideThree
                    | crate::toolbox::DamageTargetQuery::FromGrantingPermanent => {}
                    crate::toolbox::DamageTargetQuery::ExcessToController { inner, .. } => {
                        if let crate::toolbox::DamageTargetQuery::Divided { total, .. } =
                            inner.as_mut()
                        {
                            rewrite_amount(total);
                        }
                    }
                }
                if let crate::program::DamageAmountSpec::Expr(e)
                | crate::program::DamageAmountSpec::HalfUnits(e)
                | crate::program::DamageAmountSpec::PiUnits(e) = &mut spec.amount
                {
                    rewrite_amount(e);
                }
            }
            Instruction::MutatePlayer(spec) => match &mut spec.op {
                crate::toolbox::PlayerMutation::Counter { amount, .. }
                | crate::toolbox::PlayerMutation::LibraryTop(
                    crate::toolbox::LibraryTopAction::Scry(amount)
                    | crate::toolbox::LibraryTopAction::Surveil(amount)
                    | crate::toolbox::LibraryTopAction::Mill(amount)
                    | crate::toolbox::LibraryTopAction::ManifestTop(amount),
                )
                | crate::toolbox::PlayerMutation::KeywordAction(
                    crate::toolbox::PlayerKeywordAction::CollectEvidence { minimum: amount }
                    | crate::toolbox::PlayerKeywordAction::Blight { amount }
                    | crate::toolbox::PlayerKeywordAction::Incubate { count: amount },
                ) => {
                    rewrite_amount(amount);
                }
                crate::toolbox::PlayerMutation::Behold { filter, .. } => {
                    filter.rewrite_creature_type(change.from, change.to);
                }
                crate::toolbox::PlayerMutation::KeywordAction(
                    crate::toolbox::PlayerKeywordAction::Amass { subtype: kind, .. },
                ) => {
                    word(change, kind);
                }
                crate::toolbox::PlayerMutation::AddMana(yield_kind) => {
                    let inner = match yield_kind {
                        crate::program::EffectManaYield::RetainedUntilCleanup(inner) => {
                            inner.as_mut()
                        }
                        other => other,
                    };
                    if let crate::program::EffectManaYield::Counted { amount, .. }
                    | crate::program::EffectManaYield::RestrictedCounted { amount, .. }
                    | crate::program::EffectManaYield::RestrictedChoice { amount, .. }
                    | crate::program::EffectManaYield::RetainedUntilEndOfCombat {
                        amount,
                        ..
                    }
                    | crate::program::EffectManaYield::Split { amount, .. }
                    | crate::program::EffectManaYield::Choice { amount, .. }
                    | crate::program::EffectManaYield::LandProducible { amount, .. }
                    | crate::program::EffectManaYield::CommanderIdentity { amount }
                    | crate::program::EffectManaYield::DraftColorsForCardsNamed { amount, .. }
                    | crate::program::EffectManaYield::SourceCircledColors { amount }
                    | crate::program::EffectManaYield::SourceChosenColor { amount, .. }
                    | crate::program::EffectManaYield::DistinctColors { amount }
                    | crate::program::EffectManaYield::FilterProducible { amount, .. }
                    | crate::program::EffectManaYield::ColorAmong { amount, .. }
                    | crate::program::EffectManaYield::TriggerProducedMana { amount } = inner
                    {
                        rewrite_amount(amount);
                    } else if let crate::program::EffectManaYield::DistinctColorsEach {
                        count_per_color: amount,
                        ..
                    }
                    | crate::program::EffectManaYield::AnyCombinationOfLastMovedColors {
                        amount,
                        ..
                    } = inner
                    {
                        rewrite_amount(amount);
                    }
                }
                crate::toolbox::PlayerMutation::BindResolutionX(expr) => {
                    expr.rewrite_creature_type(change.from, change.to);
                }
                crate::toolbox::PlayerMutation::RevealTopTwoPiles { count, .. } => {
                    rewrite_amount(count);
                }
                crate::toolbox::PlayerMutation::RandomEvent(
                    crate::toolbox::RandomEventOp::RollDie { bands, .. },
                ) => {
                    for band in bands {
                        body(change, &mut band.body);
                    }
                }
                crate::toolbox::PlayerMutation::RandomEvent(
                    crate::toolbox::RandomEventOp::FlipCoins {
                        win_body,
                        lose_body,
                        ..
                    },
                ) => {
                    if let Some(inner) = win_body {
                        body(change, inner);
                    }
                    if let Some(inner) = lose_body {
                        body(change, inner);
                    }
                }
                crate::toolbox::PlayerMutation::OfferAnyPlayer {
                    cost_body,
                    paid_body,
                    declined_body,
                } => {
                    body(change, cost_body);
                    body(change, paid_body);
                    if let Some(declined) = declined_body {
                        body(change, declined);
                    }
                }
                _ => {}
            },
            Instruction::MutateObject(spec) => {
                rewrite_object_query(change, &mut spec.source);
                match &mut spec.op {
                    crate::toolbox::ObjectMutation::Counters(
                        crate::toolbox::CounterOp::Add { amount, .. }
                        | crate::toolbox::CounterOp::Remove { amount, .. }
                        | crate::toolbox::CounterOp::Move {
                            amount: Some(amount),
                            ..
                        },
                    )
                    | crate::toolbox::ObjectMutation::StateMarker(
                        crate::toolbox::ObjectStateMarkerOp::BecomeMonstrous { amount },
                    )
                    | crate::toolbox::ObjectMutation::Earthbend { amount } => {
                        rewrite_amount(amount)
                    }
                    crate::toolbox::ObjectMutation::TokenAttach(
                        crate::toolbox::TokenAttachOp::CreateAuraAttached { definition, .. }
                        | crate::toolbox::TokenAttachOp::CreateAuraAttachedToPlayer {
                            definition,
                            ..
                        }
                        | crate::toolbox::TokenAttachOp::CreateAndAttach { definition },
                    ) => {
                        definition.rewrite_creature_types(change);
                    }
                    crate::toolbox::ObjectMutation::TokenAttach(
                        crate::toolbox::TokenAttachOp::CreateCopy(copy),
                    ) => {
                        rewrite_amount(&mut copy.count);
                        words(change, &mut copy.extra_subtypes);
                        for ability in &mut copy.extra_activated {
                            body(change, &mut ability.body);
                        }
                        for ability in &mut copy.extra_triggered {
                            trigger(change, ability);
                        }
                        for ability in &mut copy.extra_static {
                            rewrite_static_ability(change, ability);
                        }
                        for mana in &mut copy.extra_mana {
                            rewrite_mana_output(change, &mut mana.output);
                        }
                    }
                    crate::toolbox::ObjectMutation::Attach(
                        crate::toolbox::AttachOp::ToObject { host, .. },
                    ) => {
                        rewrite_object_query(change, host);
                    }
                    crate::toolbox::ObjectMutation::Control(
                        crate::toolbox::ControlOp::Exchange { other }
                        | crate::toolbox::ControlOp::ExchangeOwnership { other },
                    ) => {
                        rewrite_object_query(change, other);
                    }
                    _ => {}
                }
            }
            Instruction::ApplyContinuous(spec) => {
                if let Some(query) = &mut spec.selector {
                    rewrite_object_query(change, query);
                }
                if let Some(cond) = &mut spec.condition {
                    rewrite_condition_expr(change, cond);
                }
                match &mut spec.payload {
                    crate::toolbox::ContinuousPayload::ResolvedParts(value)
                    | crate::toolbox::ContinuousPayload::ModifyAnyNumber { parts: value } => {
                        parts(change, value)
                    }
                    crate::toolbox::ContinuousPayload::ChosenColorProtection {
                        recipients: crate::program::ProtectionRecipients::Matching(filter),
                    } => {
                        filter.rewrite_creature_type(change.from, change.to);
                    }
                    crate::toolbox::ContinuousPayload::DynamicBoost {
                        power, toughness, ..
                    } => {
                        rewrite_amount(power);
                        rewrite_amount(toughness);
                    }
                    crate::toolbox::ContinuousPayload::PreventDamage(prev) => {
                        if let crate::damage::PreventionSourceSpec::Filter(filter) =
                            &mut prev.source
                        {
                            for subtype in filter.forbidden_subtypes.iter_mut().flatten() {
                                word(change, subtype);
                            }
                        }
                    }
                    crate::toolbox::ContinuousPayload::BecomeCopy { donor, exceptions } => {
                        rewrite_object_query(change, donor);
                        if exceptions.extra_creature_subtypes.remove(&change.from) {
                            exceptions.extra_creature_subtypes.insert(change.to);
                        }
                        for tr in &mut exceptions.extra_triggered {
                            trigger(change, tr);
                        }
                        for act in &mut exceptions.extra_activated {
                            body(change, &mut act.body);
                        }
                    }
                    crate::toolbox::ContinuousPayload::ExchangeStat { other, .. } => {
                        rewrite_object_query(change, other);
                    }
                    crate::toolbox::ContinuousPayload::ExchangeTextBox { other: Some(other) } => {
                        rewrite_object_query(change, other);
                    }
                    _ => {}
                }
            }
            Instruction::ScheduleDelayedEventTrigger { body: inner, .. } => {
                body(change, inner);
            }
            Instruction::BranchCondition { condition, .. } => {
                rewrite_condition_expr(change, condition);
            }
            Instruction::ZoneOp(spec) => {
                rewrite_object_query(change, &mut spec.source);
                match &mut spec.selection {
                    crate::toolbox::ZoneSelection::All => {}
                    crate::toolbox::ZoneSelection::Random { count, .. } => {
                        rewrite_amount(count);
                    }
                    crate::toolbox::ZoneSelection::Prompt { min, max, .. } => {
                        rewrite_amount(min);
                        rewrite_amount(max);
                    }
                }
            }
            Instruction::PromptChoice(spec) => {
                match &mut spec.domain {
                    crate::toolbox::PromptDomain::Subtype { excluding, .. } => {
                        words(change, excluding);
                    }
                    crate::toolbox::PromptDomain::Objects {
                        query,
                        min,
                        max,
                        max_total_power,
                        min_total_power,
                        ..
                    } => {
                        rewrite_object_query(change, query);
                        rewrite_amount(min);
                        rewrite_amount(max);
                        if let Some(limit) = max_total_power {
                            rewrite_amount(limit);
                        }
                        if let Some(limit) = min_total_power {
                            rewrite_amount(limit);
                        }
                    }
                    crate::toolbox::PromptDomain::CardName { filter, .. } => {
                        if let Some(value) = filter.as_mut().and_then(|f| f.mana_value.as_mut()) {
                            rewrite_amount(value);
                        }
                    }
                    crate::toolbox::PromptDomain::Number { min, max } => {
                        rewrite_amount(min);
                        rewrite_amount(max);
                    }
                    crate::toolbox::PromptDomain::Partition { query, .. }
                    | crate::toolbox::PromptDomain::CounterKindOn { query } => {
                        rewrite_object_query(change, query);
                    }
                    crate::toolbox::PromptDomain::AttackedDefenders { .. } => {}
                    crate::toolbox::PromptDomain::ManaPayment { extra_generic, .. } => {
                        rewrite_amount(extra_generic);
                    }
                    crate::toolbox::PromptDomain::SnowManaPayment { amount, .. } => {
                        rewrite_amount(amount);
                    }
                    crate::toolbox::PromptDomain::Players { .. }
                    | crate::toolbox::PromptDomain::Options { .. }
                    | crate::toolbox::PromptDomain::Color { .. }
                    | crate::toolbox::PromptDomain::CardType { .. }
                    | crate::toolbox::PromptDomain::Artist
                    | crate::toolbox::PromptDomain::ArtistExcluding(_)
                    | crate::toolbox::PromptDomain::Letter { .. }
                    | crate::toolbox::PromptDomain::PrintedCounterKind
                    | crate::toolbox::PromptDomain::YesNo { .. }
                    | crate::toolbox::PromptDomain::Text { .. }
                    | crate::toolbox::PromptDomain::RandomOption { .. }
                    | crate::toolbox::PromptDomain::RandomNumber { .. } => {}
                }
                for branch in &mut spec.option_branches {
                    body(change, branch);
                }
            }
            Instruction::ForEach {
                query, body: inner, ..
            } => {
                rewrite_object_query(change, query);
                body(change, inner);
            }
            Instruction::ForEachPlayerQuery { body: inner, .. } => {
                body(change, inner);
            }
            Instruction::BindEnv { .. }
            | Instruction::SetObjectTag { .. }
            | Instruction::UpdateStateTrack { .. }
            | Instruction::SideDeckOp(_)
            | Instruction::StackOp(_) => {}
            Instruction::FixedTargetClause(clause) => body(change, clause),
            Instruction::CreateTokens { creations } => {
                for creation in creations {
                    match &mut creation.base_size {
                        Some(crate::token::TokenSize::AtCreation(size)) => {
                            rewrite_amount(size);
                        }
                        Some(crate::token::TokenSize::AtCreationPair { power, toughness }) => {
                            rewrite_amount(power);
                            rewrite_amount(toughness);
                        }
                        Some(crate::token::TokenSize::AbilitySourceCounters(_)) | None => {}
                    }
                    creation.definition.rewrite_creature_types(change);
                }
            }
            Instruction::SearchLibrary { filter } => {
                if let crate::program::SearchCount::UpToExpr(expr)
                | crate::program::SearchCount::ExactExpr(expr) = &mut filter.count
                {
                    rewrite_amount(expr);
                }
                let rewrite_matcher =
                    |matcher: &mut crate::program::SearchCardMatcher| match matcher {
                        crate::program::SearchCardMatcher::CreatureSubtype(kind) => {
                            word(change, kind);
                        }
                        crate::program::SearchCardMatcher::Filtered(obj_filter) => {
                            obj_filter.rewrite_creature_type(change.from, change.to);
                        }
                        crate::program::SearchCardMatcher::SameNameAs {
                            extra: Some(obj_filter),
                            ..
                        } => {
                            obj_filter.rewrite_creature_type(change.from, change.to);
                        }
                        _ => {}
                    };
                rewrite_matcher(&mut filter.matcher);
                for slot in &mut filter.conjunctive_slots {
                    rewrite_matcher(slot);
                }
            }
            // These admitted instructions contain no literal creature-type words.
            // Draw's chosen-type reference remains a runtime local value.
            Instruction::OptionalSequence { .. }
            | Instruction::Jump { .. }
            | Instruction::ScheduleDelayedStepTrigger { .. }
            | Instruction::EmitReflexiveTrigger { .. } => {}
        }
    }
}

pub(super) fn apply(change: CreatureTypeTextChange, object: &mut ObjectCharacteristics) {
    words(change, &mut object.current_creature_subtypes);
    printed(change, &mut object.printed_text);
}

fn color_protection_keyword(color: Color) -> KeywordAbility {
    match color {
        Color::White => KeywordAbility::ProtectionFromWhite,
        Color::Blue => KeywordAbility::ProtectionFromBlue,
        Color::Black => KeywordAbility::ProtectionFromBlack,
        Color::Red => KeywordAbility::ProtectionFromRed,
        Color::Green => KeywordAbility::ProtectionFromGreen,
    }
}

fn basic_landwalk_keyword(lt: crate::land::BasicLandType) -> KeywordAbility {
    match lt {
        crate::land::BasicLandType::Plains => KeywordAbility::Plainswalk,
        crate::land::BasicLandType::Island => KeywordAbility::Islandwalk,
        crate::land::BasicLandType::Swamp => KeywordAbility::Swampwalk,
        crate::land::BasicLandType::Mountain => KeywordAbility::Mountainwalk,
        crate::land::BasicLandType::Forest => KeywordAbility::Forestwalk,
    }
}

fn rewrite_selector_word_change(change: &WordTextChange, sel: &mut PermanentSelector) {
    match change {
        WordTextChange::Color { from, to } => {
            let swap_mask = |mask: &mut u8| {
                if *mask & from.bit() != 0 {
                    *mask = (*mask & !from.bit()) | to.bit();
                }
            };
            match &mut sel.color {
                ColorFilter::Has(c) | ColorFilter::Lacks(c) if *c == *from => *c = *to,
                ColorFilter::AnyOf(m) | ColorFilter::LacksAll(m) => swap_mask(m),
                _ => {}
            }
        }
        WordTextChange::AllColorsTo(to) => match &mut sel.color {
            ColorFilter::Has(c) | ColorFilter::Lacks(c) => *c = *to,
            ColorFilter::AnyOf(m) | ColorFilter::LacksAll(m) if *m != 0 => *m = to.bit(),
            _ => {}
        },
        WordTextChange::BasicLandType { from, to } => {
            let from_lt = from.land_type();
            let to_lt = to.land_type();
            if sel.land_subtype == Some(from_lt) {
                sel.land_subtype = Some(to_lt);
            }
            for set in [
                &mut sel.required_subtypes,
                &mut sel.any_subtypes,
                &mut sel.forbidden_subtypes,
            ] {
                if set.remove(&SelectorSubtype::Land(from_lt)) {
                    set.insert(SelectorSubtype::Land(to_lt));
                }
            }
        }
        WordTextChange::ReplaceTextBox(_)
        | WordTextChange::AddTextBox(_)
        | WordTextChange::SwapPlusMinus
        | WordTextChange::AdjustNumber { .. } => return,
    }
    for branch in &mut sel.any_of {
        rewrite_selector_word_change(change, branch);
    }
}

fn rewrite_color_set_with(from: Option<Color>, to: Color, colors: &mut BTreeSet<Color>) {
    match from {
        Some(f) => {
            if colors.remove(&f) {
                colors.insert(to);
            }
        }
        None => {
            if !colors.is_empty() {
                colors.clear();
                colors.insert(to);
            }
        }
    }
}

fn rewrite_object_query_color_words(
    from: Option<Color>,
    to: Color,
    query: &mut crate::toolbox::ObjectQuery,
) {
    match query {
        crate::toolbox::ObjectQuery::ZoneScan { filter, .. }
        | crate::toolbox::ObjectQuery::BoundFiltered { filter, .. } => {
            filter.rewrite_color_word(from, to);
        }
        crate::toolbox::ObjectQuery::Filtered { source, filter } => {
            rewrite_object_query_color_words(from, to, source);
            filter.rewrite_color_word(from, to);
        }
        crate::toolbox::ObjectQuery::Take { source, .. } => {
            rewrite_object_query_color_words(from, to, source);
        }
        crate::toolbox::ObjectQuery::TriggeringSpellTargets {
            filter: Some(filter),
        }
        | crate::toolbox::ObjectQuery::Tagged {
            filter: Some(filter),
            ..
        } => {
            filter.rewrite_color_word(from, to);
        }
        crate::toolbox::ObjectQuery::TurnDamageSources { source_filter, .. } => {
            source_filter.rewrite_color_word(from, to);
        }
        crate::toolbox::ObjectQuery::Union(parts) => {
            for part in parts {
                rewrite_object_query_color_words(from, to, part);
            }
        }
        crate::toolbox::ObjectQuery::Intersect(a, b)
        | crate::toolbox::ObjectQuery::Difference(a, b) => {
            rewrite_object_query_color_words(from, to, a);
            rewrite_object_query_color_words(from, to, b);
        }
        _ => {}
    }
}

fn rewrite_value_expr_color_words(
    from: Option<Color>,
    to: Color,
    expr: &mut crate::program::ValueExpr,
) {
    use crate::program::ValueExpr as V;
    match expr {
        V::Count { filter, .. }
        | V::OpponentMaxCount { filter, .. }
        | V::OpponentMinCount { filter, .. }
        | V::AnyPlayerMaxCount { filter, .. }
        | V::DistinctColors { filter }
        | V::LastActionMatchingCount(filter)
        | V::Aggregate { filter, .. }
        | V::StickerStatTotal { filter, .. }
        | V::ZoneAggregate { filter, .. }
        | V::ObjectMatches { filter, .. } => {
            filter.rewrite_color_word(from, to);
        }
        V::QueryCount(q) | V::QueryAggregate { query: q, .. } => {
            rewrite_object_query_color_words(from, to, q);
        }
        V::LastCountersPlaced {
            filter: Some(f), ..
        } => {
            f.rewrite_color_word(from, to);
        }
        V::TurnEvent(q) => q.for_each_filter_mut(&mut |flt| {
            flt.rewrite_color_word(from, to);
        }),
        V::Add(a, b) | V::Sub(a, b) | V::Mul(a, b) => {
            rewrite_value_expr_color_words(from, to, a);
            rewrite_value_expr_color_words(from, to, b);
        }
        V::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            rewrite_value_expr_color_words(from, to, left);
            rewrite_value_expr_color_words(from, to, right);
            rewrite_value_expr_color_words(from, to, then_value);
            rewrite_value_expr_color_words(from, to, else_value);
        }
        _ => {}
    }
}

fn rewrite_condition_color_words(
    from: Option<Color>,
    to: Color,
    cond: &mut crate::toolbox::ConditionExpr,
) {
    match cond {
        crate::toolbox::ConditionExpr::Resolution(rc) => {
            rewrite_value_expr_color_words(from, to, &mut rc.left);
            rewrite_value_expr_color_words(from, to, &mut rc.right);
        }
        crate::toolbox::ConditionExpr::Compare { left, right, .. } => {
            rewrite_value_expr_color_words(from, to, left);
            rewrite_value_expr_color_words(from, to, right);
        }
        crate::toolbox::ConditionExpr::NonEmpty(q) => {
            rewrite_object_query_color_words(from, to, q);
        }
        crate::toolbox::ConditionExpr::AllMatch { query, filter, .. }
        | crate::toolbox::ConditionExpr::AnyMatch { query, filter } => {
            rewrite_object_query_color_words(from, to, query);
            filter.rewrite_color_word(from, to);
        }
        crate::toolbox::ConditionExpr::HasTag { query, .. }
        | crate::toolbox::ConditionExpr::ObjectHasBoundCounterKind { query, .. } => {
            rewrite_object_query_color_words(from, to, query);
        }
        crate::toolbox::ConditionExpr::And(parts) | crate::toolbox::ConditionExpr::Or(parts) => {
            for part in parts {
                rewrite_condition_color_words(from, to, part);
            }
        }
        crate::toolbox::ConditionExpr::Not(inner) => {
            rewrite_condition_color_words(from, to, inner);
        }
        crate::toolbox::ConditionExpr::SelectorCount { selector, .. } => {
            let wtc = match from {
                Some(f) => WordTextChange::Color { from: f, to },
                None => WordTextChange::AllColorsTo(to),
            };
            rewrite_selector_word_change(&wtc, selector);
        }
        _ => {}
    }
}

pub(crate) fn rewrite_body_color_words(
    from: Option<Color>,
    to: Color,
    body: &mut crate::program::ExecutableBody,
) {
    if let Some(modes) = &mut body.triggered_modes {
        for option in &mut modes.options {
            rewrite_body_color_words(from, to, option);
        }
    }
    match &mut *body.target {
        crate::program::BodyTarget::Object { filter, .. } => {
            filter.rewrite_color_word(from, to);
        }
        crate::program::BodyTarget::Spell { filter, .. } => {
            filter.object.rewrite_color_word(from, to);
        }
        crate::program::BodyTarget::SpellOrPermanent { spell, permanent } => {
            spell.object.rewrite_color_word(from, to);
            permanent.rewrite_color_word(from, to);
        }
        crate::program::BodyTarget::MultiTarget(spec) => {
            for slot in &mut spec.slots {
                match &mut slot.kind {
                    crate::program::SingleTargetKind::Object { filter, .. } => {
                        filter.rewrite_color_word(from, to);
                    }
                    crate::program::SingleTargetKind::Spell { filter, .. } => {
                        filter.object.rewrite_color_word(from, to);
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    for instr in &mut body.instructions {
        match instr {
            crate::program::Instruction::CreateTokens { creations } => {
                for creation in creations {
                    creation.definition.rewrite_color_word(from, to);
                }
            }
            crate::program::Instruction::ApplyContinuous(spec) => {
                if let Some(selector) = &mut spec.selector {
                    rewrite_object_query_color_words(from, to, selector);
                }
                if let Some(condition) = &mut spec.condition {
                    rewrite_condition_color_words(from, to, condition);
                }
                if let crate::toolbox::ContinuousPayload::ResolvedParts(parts) = &mut spec.payload {
                    for part in &mut parts.0 {
                        if let ResolvedPartSpec::Color(op) = part {
                            match op {
                                super::ColorOperation::Set(colors)
                                | super::ColorOperation::Add(colors)
                                | super::ColorOperation::Remove(colors) => {
                                    rewrite_color_set_with(from, to, colors);
                                }
                            }
                        }
                    }
                }
            }
            crate::program::Instruction::BranchCondition { condition, .. } => {
                rewrite_condition_color_words(from, to, condition);
            }
            crate::program::Instruction::ForEachPlayerQuery { body: sub, .. } => {
                rewrite_body_color_words(from, to, sub);
            }
            crate::program::Instruction::ForEach {
                query, body: sub, ..
            } => {
                rewrite_object_query_color_words(from, to, query);
                rewrite_body_color_words(from, to, sub);
            }
            crate::program::Instruction::ZoneOp(spec) => {
                rewrite_object_query_color_words(from, to, &mut spec.source);
            }
            crate::program::Instruction::MutateObject(spec) => {
                rewrite_object_query_color_words(from, to, &mut spec.source);
            }
            crate::program::Instruction::StackOp(spec) => {
                if let crate::toolbox::StackTargetSelector::Matching {
                    filter: Some(f), ..
                } = &mut spec.target
                {
                    f.object.rewrite_color_word(from, to);
                }
            }
            _ => {}
        }
    }
}

fn adjust_value_expr_literal(
    expr: &mut crate::program::ValueExpr,
    delta: &spellwake_contracts::RulesInteger,
) -> bool {
    if let crate::program::ValueExpr::Literal(val) = expr {
        *val = val.plus(delta);
        return true;
    }
    false
}

pub(crate) fn adjust_first_number_in_body(
    body: &mut crate::program::ExecutableBody,
    delta: &spellwake_contracts::RulesInteger,
) -> bool {
    for instr in &mut body.instructions {
        match instr {
            crate::program::Instruction::DealDamage(spec) => {
                if let crate::program::DamageAmountSpec::Expr(expr) = &mut spec.amount
                    && adjust_value_expr_literal(expr, delta)
                {
                    return true;
                }
            }
            crate::program::Instruction::AdjustLife(spec) => match &mut spec.op {
                crate::toolbox::LifeOp::Gain(expr)
                | crate::toolbox::LifeOp::Lose(expr)
                | crate::toolbox::LifeOp::Set(expr)
                | crate::toolbox::LifeOp::Pay(expr) => {
                    if adjust_value_expr_literal(expr, delta) {
                        return true;
                    }
                }
                crate::toolbox::LifeOp::Drain { amount, .. } => {
                    if adjust_value_expr_literal(amount, delta) {
                        return true;
                    }
                }
                _ => {}
            },
            crate::program::Instruction::DrawCards(spec) => {
                if adjust_value_expr_literal(&mut spec.amount, delta) {
                    return true;
                }
            }
            crate::program::Instruction::CreateTokens { creations } => {
                for c in creations {
                    if adjust_value_expr_literal(&mut c.amount, delta) {
                        return true;
                    }
                }
            }
            crate::program::Instruction::MutatePlayer(spec) => {
                if let crate::toolbox::PlayerMutation::LibraryTop(
                    crate::toolbox::LibraryTopAction::Scry(expr)
                    | crate::toolbox::LibraryTopAction::Surveil(expr)
                    | crate::toolbox::LibraryTopAction::Mill(expr)
                    | crate::toolbox::LibraryTopAction::ManifestTop(expr),
                ) = &mut spec.op
                    && adjust_value_expr_literal(expr, delta)
                {
                    return true;
                }
            }
            crate::program::Instruction::MutateObject(spec) => {
                if let crate::toolbox::ObjectMutation::Counters(
                    crate::toolbox::CounterOp::Add { amount, .. }
                    | crate::toolbox::CounterOp::Remove { amount, .. },
                ) = &mut spec.op
                    && adjust_value_expr_literal(amount, delta)
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

pub(super) fn apply_word_change(change: &WordTextChange, object: &mut ObjectCharacteristics) {
    match change {
        WordTextChange::Color { from, to } => {
            if from == to {
                return;
            }
            let from_kw = color_protection_keyword(*from);
            let to_kw = color_protection_keyword(*to);
            if object.keywords.remove(&from_kw) {
                object.keywords.insert(to_kw);
            }
            for ability in &mut object.printed_text.activated {
                rewrite_body_color_words(Some(*from), *to, &mut ability.body);
            }
            for ability in &mut object.printed_text.triggered {
                ability.condition.rewrite_color_word(Some(*from), *to);
                rewrite_body_color_words(Some(*from), *to, &mut ability.body);
            }
            for ability in object
                .printed_text
                .continuous
                .as_deref_mut()
                .into_iter()
                .chain(&mut object.printed_text.additional_battlefield_abilities)
            {
                ability.rewrite_color_word_in_rule(Some(*from), *to);
            }
        }
        WordTextChange::AllColorsTo(to) => {
            let mut had_color_prot = false;
            for c in [
                Color::White,
                Color::Blue,
                Color::Black,
                Color::Red,
                Color::Green,
            ] {
                if c != *to && object.keywords.remove(&color_protection_keyword(c)) {
                    had_color_prot = true;
                }
            }
            if had_color_prot {
                object.keywords.insert(color_protection_keyword(*to));
            }
            for ability in &mut object.printed_text.activated {
                rewrite_body_color_words(None, *to, &mut ability.body);
            }
            for ability in &mut object.printed_text.triggered {
                ability.condition.rewrite_color_word(None, *to);
                rewrite_body_color_words(None, *to, &mut ability.body);
            }
            for ability in object
                .printed_text
                .continuous
                .as_deref_mut()
                .into_iter()
                .chain(&mut object.printed_text.additional_battlefield_abilities)
            {
                ability.rewrite_color_word_in_rule(None, *to);
            }
        }
        WordTextChange::BasicLandType { from, to } => {
            if from == to {
                return;
            }
            let from_kw = basic_landwalk_keyword(*from);
            let to_kw = basic_landwalk_keyword(*to);
            if object.keywords.remove(&from_kw) {
                object.keywords.insert(to_kw);
            }
            // CR 612.1, 612.2, 305.6: Text-changing effects change basic land type words
            // in the type line (preserving the card's name) and update intrinsic basic-land mana.
            if object.current_land_subtypes.remove(&from.land_type()) {
                object.current_land_subtypes.insert(to.land_type());
                if object.intrinsic_mana.remove(from) {
                    object.intrinsic_mana.insert(*to);
                }
            }
            let from_lt = from.land_type();
            let to_lt = to.land_type();
            let rewrite_land_op =
                |op: &mut SubtypeOperation<StaticLandSubtypeOperand, crate::land::LandType>| {
                    match op {
                        SubtypeOperation::Add(StaticLandSubtypeOperand::Literal(set))
                        | SubtypeOperation::Set(StaticLandSubtypeOperand::Literal(set))
                        | SubtypeOperation::Remove(set) => {
                            if set.remove(&from_lt) {
                                set.insert(to_lt);
                            }
                        }
                        _ => {}
                    }
                };
            for ability in object
                .printed_text
                .continuous
                .as_deref_mut()
                .into_iter()
                .chain(&mut object.printed_text.additional_battlefield_abilities)
            {
                if let StaticContinuousAbility::Battlefield {
                    selector, parts, ..
                } = ability
                {
                    rewrite_selector_word_change(change, selector);
                    for part in &mut parts.0 {
                        match part {
                            StaticPart::Type(tc)
                            | StaticPart::TypeWithSubtypes { base: tc, .. } => {
                                rewrite_land_op(&mut tc.land_subtypes);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        WordTextChange::ReplaceTextBox(snapshot) => {
            let source = object.abilities.source;
            let card = object.abilities.card;
            *object.printed_text = snapshot.printed_text.clone();
            object.keywords = snapshot.keywords.clone();
            object.toxic_value = snapshot.toxic_value.clone();
            object.abilities = snapshot.abilities.clone();
            object.abilities.source = source;
            object.abilities.card = card;
            object.abilities.cast_abilities_removed = false;
            return;
        }
        WordTextChange::AddTextBox(snapshot) => {
            object.keywords.extend(snapshot.keywords.iter().copied());
            if object.toxic_value.is_none() {
                object.toxic_value = snapshot.toxic_value.clone();
            }
            object
                .printed_text
                .mana
                .extend(snapshot.printed_text.mana.iter().cloned());
            object
                .printed_text
                .activated
                .extend(snapshot.printed_text.activated.iter().cloned());
            object
                .printed_text
                .triggered
                .extend(snapshot.printed_text.triggered.iter().cloned());
            if let Some(c) = &snapshot.printed_text.continuous {
                object
                    .printed_text
                    .additional_battlefield_abilities
                    .push(c.as_ref().clone());
            }
            object.printed_text.additional_battlefield_abilities.extend(
                snapshot
                    .printed_text
                    .additional_battlefield_abilities
                    .iter()
                    .cloned(),
            );
            object
                .abilities
                .mana
                .extend(snapshot.abilities.mana.iter().cloned());
            object
                .abilities
                .activated
                .extend(snapshot.abilities.activated.iter().cloned());
            object
                .abilities
                .triggered
                .extend(snapshot.abilities.triggered.iter().cloned());
            if let Some(cid) = snapshot.abilities.continuous
                && !object
                    .abilities
                    .additional_battlefield_abilities
                    .contains(&cid)
            {
                object.abilities.additional_battlefield_abilities.push(cid);
            }
            for &aid in &snapshot.abilities.additional_battlefield_abilities {
                if !object
                    .abilities
                    .additional_battlefield_abilities
                    .contains(&aid)
                {
                    object.abilities.additional_battlefield_abilities.push(aid);
                }
            }
            object.abilities.cast_abilities_removed = false;
            return;
        }
        WordTextChange::SwapPlusMinus => {
            for ability in &mut object.printed_text.activated {
                swap_plus_minus_in_body(&mut ability.body);
            }
            for ability in &mut object.printed_text.triggered {
                swap_plus_minus_in_body(&mut ability.body);
            }
            if let Some(continuous) = &mut object.printed_text.continuous {
                swap_plus_minus_in_static(continuous);
            }
            for continuous in &mut object.printed_text.additional_battlefield_abilities {
                swap_plus_minus_in_static(continuous);
            }
            return;
        }
        WordTextChange::AdjustNumber { delta } => {
            let d = i64::from(*delta);
            if d != 0 {
                let mut had_abilities = false;
                for ability in &mut object.printed_text.activated {
                    adjust_number_in_body(&mut ability.body, d);
                    had_abilities = true;
                }
                for ability in &mut object.printed_text.triggered {
                    adjust_number_in_body(&mut ability.body, d);
                    had_abilities = true;
                }
                if let Some(continuous) = &mut object.printed_text.continuous {
                    adjust_number_in_static(continuous, d);
                    had_abilities = true;
                }
                for continuous in &mut object.printed_text.additional_battlefield_abilities {
                    adjust_number_in_static(continuous, d);
                    had_abilities = true;
                }
                if !had_abilities && let Some(pt) = &mut object.power_toughness {
                    pt.derived.power = pt
                        .derived
                        .power
                        .plus(&spellwake_contracts::RulesInteger::from(d));
                }
            }
            return;
        }
    }
    if let Some(StaticContinuousAbility::Battlefield { selector, .. }) =
        object.printed_text.continuous.as_deref_mut()
    {
        rewrite_selector_word_change(change, selector);
    }
    for ability in &mut object.printed_text.additional_battlefield_abilities {
        if let StaticContinuousAbility::Battlefield { selector, .. } = ability {
            rewrite_selector_word_change(change, selector);
        }
    }
}
/// Apply the same semantic text transformation to a literal creation template.
pub(crate) fn rewrite_program(
    change: CreatureTypeTextChange,
    program: &mut crate::program::Program,
) {
    words(change, &mut program.creature_subtypes);
    let mut text = PrintedText::from_program(program);
    printed(change, &mut text);
    program.entry_counter_abilities = text.entry_counter_abilities;
    program.conditional_cost = text.conditional_cost;
    program.additional_cast_costs = text.additional_cast_costs;
    program.graveyard_self_cast = text.graveyard_self_cast;
    program.cast_reductions = text.cast_reductions;
    program.activation_tables.extra_costs = text.activation_tables.extra_costs;
    program.activation_tables.cost_reductions = text.activation_tables.cost_reductions;
    program.activation_tables.mana_cost_reductions = text.activation_tables.mana_cost_reductions;
    program.activation_tables.cost_increases = text.activation_tables.cost_increases;
    program.activation_tables.put_zone_costs = text.activation_tables.put_zone_costs;
    program.activation_tables.target_cost_reductions =
        text.activation_tables.target_cost_reductions;
    program.extra_cast_costs = text.extra_cast_costs;
    program.zone_replacements = text.zone_replacements;
    program.zone_replacement_extras = text.zone_replacement_extras;
    program.mana = text.mana;
    program.activated = text.activated;
    program.triggered = text.triggered;
    program.continuous = text.continuous;
    program.additional_battlefield_abilities = text.additional_battlefield_abilities;
    if let Some(crate::program::EntryCopyRule::MatchingExt(spec)) = &mut program.entry_copy {
        spec.filter.rewrite_creature_type(change.from, change.to);
        words(change, &mut spec.extra_creature_subtypes);
        for (cond, _, _) in &mut spec.conditional_counters {
            cond.rewrite_creature_type(change.from, change.to);
        }
        for grant in &mut spec.conditional_grants {
            grant
                .condition
                .rewrite_creature_type(change.from, change.to);
            for ability in &mut grant.activated {
                body(change, &mut ability.body);
            }
            for ability in &mut grant.triggered {
                trigger(change, ability);
            }
        }
        for ability in &mut spec.extra_activated {
            body(change, &mut ability.body);
        }
        for ability in &mut spec.extra_triggered {
            trigger(change, ability);
        }
        for ability in &mut spec.extra_static {
            rewrite_static_ability(change, ability);
        }
        for mana in &mut spec.extra_mana {
            rewrite_mana_output(change, &mut mana.output);
        }
    }
    if let crate::program::ProgramKind::Spell(value) = &mut program.kind {
        body(change, &mut value.body);
    }
}
fn trigger(change: CreatureTypeTextChange, ability: &mut crate::program::TriggeredAbility) {
    ability
        .condition
        .rewrite_creature_type(change.from, change.to);
    body(change, &mut ability.body);
}
fn rewrite_mana_output(change: CreatureTypeTextChange, output: &mut ManaOutput) {
    match output {
        ManaOutput::Counted { permanents, .. } => {
            rewrite_selector_creature_type(change, permanents)
        }
        ManaOutput::Modified { modifier, output } => {
            match modifier {
                crate::mana::ManaOutputModifier::Sacrifice(
                    crate::mana::ManaSacrificeCost::ControlledSubtype { subtype, .. },
                ) => word(change, subtype),
                crate::mana::ManaOutputModifier::RequirePermanents {
                    selector: quality, ..
                } => {
                    rewrite_selector_creature_type(change, quality);
                }
                _ => {}
            }
            rewrite_mana_output(change, output);
        }
        ManaOutput::SpecialColor(crate::mana::SpecialColorYield::ColorsAmong(quality)) => {
            rewrite_selector_creature_type(change, quality);
        }
        ManaOutput::Fixed(_)
        | ManaOutput::ChooseColor { .. }
        | ManaOutput::ChooseColorHalf { .. }
        | ManaOutput::Triggered(_)
        | ManaOutput::TwoColors { .. }
        | ManaOutput::CounterBased(_)
        | ManaOutput::SpecialColor(_)
        | ManaOutput::Dynamic(_) => {}
    }
}
fn printed(change: CreatureTypeTextChange, text: &mut PrintedText) {
    if let Some(
        crate::program::ConditionalCastCost::Overload {
            each: unbracketed, ..
        }
        | crate::program::ConditionalCastCost::Cleave { unbracketed, .. }
        | crate::program::ConditionalCastCost::CleaveHybrid { unbracketed, .. },
    ) = &mut text.conditional_cost
    {
        body(change, unbracketed);
    }
    if let Some(crate::program::ConditionalCastCost::Condition { condition, .. }) =
        &mut text.conditional_cost
    {
        condition.left.rewrite_creature_type(change.from, change.to);
        condition
            .right
            .rewrite_creature_type(change.from, change.to);
    }
    if let Some(crate::program::ConditionalCastCost::Alternative {
        condition, extra, ..
    }) = &mut text.conditional_cost
    {
        if let Some(cond) = condition {
            cond.rewrite_creature_type(change.from, change.to);
        }
        for cost in extra {
            cost.rewrite_creature_type(change.from, change.to);
        }
    }
    if let Some(
        crate::program::ConditionalCastCost::EvokeExtra { extra_costs, .. }
        | crate::program::ConditionalCastCost::EndStepExtra { extra_costs, .. },
    ) = &mut text.conditional_cost
    {
        for cost in extra_costs {
            cost.rewrite_creature_type(change.from, change.to);
        }
    }
    for ability in &mut text.face_up_abilities {
        match ability {
            crate::face_down::FaceUpAbility::MorphWithExtra { extra_costs, .. } => {
                for cost in extra_costs {
                    cost.rewrite_creature_type(change.from, change.to);
                }
            }
            crate::face_down::FaceUpAbility::Reduced { reduction, .. } => {
                reduction.rewrite_creature_type(change.from, change.to);
            }
            _ => {}
        }
    }
    for cost in &mut text.additional_cast_costs {
        if let crate::program::AdditionalCastCost::KickerExtra { extra, .. }
        | crate::program::AdditionalCastCost::BuybackExtra { extra, .. } = cost
        {
            for item in extra {
                item.rewrite_creature_type(change.from, change.to);
            }
        }
    }
    match &mut text.graveyard_self_cast {
        Some(crate::program::GraveyardSelfCast::WhileControllingSubtype(kind)) => {
            word(change, kind);
        }
        Some(
            crate::program::GraveyardSelfCast::WithExtraCost(costs)
            | crate::program::GraveyardSelfCast::WithAlternativeCost { extra: costs, .. },
        ) => {
            for cost in costs {
                cost.rewrite_creature_type(change.from, change.to);
            }
        }
        Some(crate::program::GraveyardSelfCast::ConditionalAlternative {
            extra: costs,
            condition,
            ..
        }) => {
            for cost in costs {
                cost.rewrite_creature_type(change.from, change.to);
            }
            condition.left.rewrite_creature_type(change.from, change.to);
            condition
                .right
                .rewrite_creature_type(change.from, change.to);
        }
        _ => {}
    }
    for reduction in &mut text.cast_reductions {
        match reduction {
            crate::program::CastReduction::Affinity(quality) => {
                rewrite_selector_creature_type(change, quality);
            }
            crate::program::CastReduction::CountZone { filter, .. }
            | crate::program::CastReduction::IfTargets { filter, .. } => {
                filter.rewrite_creature_type(change.from, change.to);
            }
            crate::program::CastReduction::Conditional { condition, .. } => {
                condition.left.rewrite_creature_type(change.from, change.to);
                condition
                    .right
                    .rewrite_creature_type(change.from, change.to);
            }
            crate::program::CastReduction::Dynamic(expr) => {
                expr.rewrite_creature_type(change.from, change.to);
            }
            crate::program::CastReduction::ManaDiscount {
                condition,
                if_targets,
                scale,
                ..
            } => {
                if let Some(filter) = if_targets {
                    filter.rewrite_creature_type(change.from, change.to);
                }
                if let Some(cond) = condition {
                    cond.left.rewrite_creature_type(change.from, change.to);
                    cond.right.rewrite_creature_type(change.from, change.to);
                }
                if let Some(expr) = scale {
                    expr.rewrite_creature_type(change.from, change.to);
                }
            }
            crate::program::CastReduction::Increase {
                amount,
                condition,
                if_targets,
            } => {
                amount.rewrite_creature_type(change.from, change.to);
                if let Some(filter) = if_targets {
                    filter.rewrite_creature_type(change.from, change.to);
                }
                if let Some(cond) = condition {
                    cond.left.rewrite_creature_type(change.from, change.to);
                    cond.right.rewrite_creature_type(change.from, change.to);
                }
            }
            _ => {}
        }
    }
    for ability in text
        .continuous
        .as_deref_mut()
        .into_iter()
        .chain(&mut text.additional_battlefield_abilities)
    {
        ability.rewrite_creature_type_in_rule(change);
    }
    for ability in &mut text.mana {
        rewrite_mana_output(change, &mut ability.output);
    }
    for ability in &mut text.activated {
        match &mut ability.source_cost {
            crate::activated::SourceCost::TapPermanents {
                filter: crate::activated::TapCostFilter::Subtype(kind),
                ..
            }
            | crate::activated::SourceCost::SacrificeSelected {
                filter: crate::activated::SelectedSacrificeFilter::Subtype(kind),
                ..
            }
            | crate::activated::SourceCost::PayLife {
                sacrifice: Some(crate::activated::SelectedSacrificeFilter::Subtype(kind)),
                ..
            } => {
                word(change, kind);
            }
            crate::activated::SourceCost::TapPermanents {
                filter: crate::activated::TapCostFilter::Matching(filter),
                ..
            }
            | crate::activated::SourceCost::SacrificeSelected {
                filter: crate::activated::SelectedSacrificeFilter::Matching(filter),
                ..
            }
            | crate::activated::SourceCost::PayLife {
                sacrifice: Some(crate::activated::SelectedSacrificeFilter::Matching(filter)),
                ..
            }
            | crate::activated::SourceCost::Discard {
                mode: crate::activated::DiscardCostMode::Filtered { filter, .. },
                ..
            }
            | crate::activated::SourceCost::GraveyardDiscard {
                mode: crate::activated::DiscardCostMode::Filtered { filter, .. },
            }
            | crate::activated::SourceCost::ExileGraveyard {
                filter:
                    crate::activated::GraveyardExileCost::Filtered { filter, .. }
                    | crate::activated::GraveyardExileCost::FilteredWithMinColorSymbols { filter, .. },
                ..
            }
            | crate::activated::SourceCost::GraveyardExileOther {
                filter:
                    crate::activated::GraveyardExileCost::Filtered { filter, .. }
                    | crate::activated::GraveyardExileCost::FilteredWithMinColorSymbols { filter, .. },
            } => {
                filter.rewrite_creature_type(change.from, change.to);
            }
            _ => {}
        }
        body(change, &mut ability.body);
    }
    for costs in text.activation_tables.extra_costs.values_mut() {
        for cost in costs {
            cost.rewrite_creature_type(change.from, change.to);
        }
    }
    for expr in text.activation_tables.cost_reductions.values_mut() {
        expr.rewrite_creature_type(change.from, change.to);
    }
    for (_, cond) in text.activation_tables.mana_cost_reductions.values_mut() {
        if let Some(c) = cond {
            c.rewrite_creature_type(change.from, change.to);
        }
    }
    for reduction in text.activation_tables.target_cost_reductions.values_mut() {
        reduction
            .filter
            .rewrite_creature_type(change.from, change.to);
    }
    for cost in &mut text.extra_cast_costs {
        cost.rewrite_creature_type(change.from, change.to);
    }
    for ability in &mut text.triggered {
        trigger(change, ability);
    }
    for replacement in &mut text.zone_replacements {
        if let crate::program::ZoneReplacementSubject::Matching { filter, .. }
        | crate::program::ZoneReplacementSubject::MatchingNotCast { filter, .. } =
            &mut replacement.subject
        {
            filter.rewrite_creature_type(change.from, change.to);
        }
    }
    for extra in text.zone_replacement_extras.values_mut() {
        if let Some(followup) = &mut extra.followup_body {
            body(change, followup);
        }
    }
    for ability in text
        .continuous
        .as_deref_mut()
        .into_iter()
        .chain(&mut text.additional_battlefield_abilities)
    {
        let StaticContinuousAbility::Battlefield {
            selector: target,
            parts,
            ..
        } = ability
        else {
            continue;
        };
        rewrite_selector_creature_type(change, target);
        rewrite_battlefield_static_parts(change, parts);
    }
    for cond in text.static_conditions.values_mut() {
        static_source_condition(change, cond);
    }
    if let Some(StaticContinuousAbility::CharacteristicDefining { parts, .. }) =
        text.continuous.as_deref_mut()
    {
        for part in &mut parts.0 {
            match part {
                DefiningPart::CreatureTypes(DefiningCreatureTypes::Literal(values)) => {
                    words(change, values)
                }
                DefiningPart::PowerToughness { power, toughness } => {
                    for expression in power.iter_mut().chain(toughness) {
                        numeric(change, expression);
                    }
                }
                DefiningPart::CreatureTypes(DefiningCreatureTypes::All)
                | DefiningPart::LandSubtypes { .. }
                | DefiningPart::CommanderChosenColor(_)
                | DefiningPart::Colors(_) => {}
            }
        }
    }
}

fn swap_counter_kind(kind: &mut crate::effects::CounterKind) {
    *kind = match *kind {
        crate::effects::CounterKind::PlusOne => crate::effects::CounterKind::MinusOne,
        crate::effects::CounterKind::MinusOne => crate::effects::CounterKind::PlusOne,
        other => other,
    };
}

fn negate_rules_int(n: &spellwake_contracts::RulesInteger) -> spellwake_contracts::RulesInteger {
    spellwake_contracts::RulesInteger::from(0).minus(n)
}

fn adjust_rules_int(
    n: &spellwake_contracts::RulesInteger,
    delta: i64,
    allow_negative: bool,
) -> spellwake_contracts::RulesInteger {
    let next = n.plus(&spellwake_contracts::RulesInteger::from(delta));
    let zero = spellwake_contracts::RulesInteger::from(0);
    if !allow_negative && next < zero {
        zero
    } else {
        next
    }
}

fn negate_value_expr(expr: &mut crate::program::ValueExpr) {
    if let crate::program::ValueExpr::Literal(n) = expr {
        *n = negate_rules_int(n);
    }
}

fn adjust_value_expr(expr: &mut crate::program::ValueExpr, delta: i64, allow_negative: bool) {
    if let crate::program::ValueExpr::Literal(n) = expr {
        *n = adjust_rules_int(n, delta, allow_negative);
    }
}

fn swap_plus_minus_in_static(ability: &mut StaticContinuousAbility) {
    if let StaticContinuousAbility::Battlefield { parts, .. } = ability {
        for part in &mut parts.0 {
            if let super::types::StaticPart::ModifyPT(pt) = part {
                if let super::types::NumericExpression::Literal(p) = &mut pt.power {
                    *p = negate_rules_int(p);
                }
                if let super::types::NumericExpression::Literal(t) = &mut pt.toughness {
                    *t = negate_rules_int(t);
                }
            }
        }
    }
}

fn adjust_number_in_static(ability: &mut StaticContinuousAbility, delta: i64) {
    if let StaticContinuousAbility::Battlefield { parts, .. } = ability {
        for part in &mut parts.0 {
            if let super::types::StaticPart::ModifyPT(pt) = part {
                if let super::types::NumericExpression::Literal(p) = &mut pt.power {
                    *p = adjust_rules_int(p, delta, true);
                }
                if let super::types::NumericExpression::Literal(t) = &mut pt.toughness {
                    *t = adjust_rules_int(t, delta, true);
                }
            }
        }
    }
}

fn swap_plus_minus_in_body(body: &mut crate::program::ExecutableBody) {
    for instr in &mut body.instructions {
        match instr {
            crate::program::Instruction::ApplyContinuous(spec) => match &mut spec.payload {
                crate::toolbox::ContinuousPayload::ResolvedParts(parts) => {
                    for part in &mut parts.0 {
                        if let super::types::ResolvedPartSpec::ModifyPT(pt) = part {
                            pt.power = negate_rules_int(&pt.power);
                            pt.toughness = negate_rules_int(&pt.toughness);
                        }
                    }
                }
                crate::toolbox::ContinuousPayload::DynamicBoost {
                    power, toughness, ..
                } => {
                    negate_value_expr(power);
                    negate_value_expr(toughness);
                }
                _ => {}
            },
            crate::program::Instruction::MutateObject(spec) => {
                if let crate::toolbox::ObjectMutation::Counters(op) = &mut spec.op {
                    match op {
                        crate::toolbox::CounterOp::Add { kind, .. }
                        | crate::toolbox::CounterOp::Distribute { kind, .. } => {
                            swap_counter_kind(kind);
                        }
                        crate::toolbox::CounterOp::Remove { kind: Some(k), .. }
                        | crate::toolbox::CounterOp::RemoveExact { kind: Some(k), .. }
                        | crate::toolbox::CounterOp::Clear { kind: Some(k) }
                        | crate::toolbox::CounterOp::Double { kind: Some(k) }
                        | crate::toolbox::CounterOp::Move { kind: Some(k), .. } => {
                            swap_counter_kind(k);
                        }
                        _ => {}
                    }
                }
            }
            crate::program::Instruction::PromptChoice(spec) => {
                for branch in &mut spec.option_branches {
                    swap_plus_minus_in_body(branch);
                }
            }
            _ => {}
        }
    }
}

fn adjust_number_in_body(body: &mut crate::program::ExecutableBody, delta: i64) {
    for instr in &mut body.instructions {
        match instr {
            crate::program::Instruction::ApplyContinuous(spec) => match &mut spec.payload {
                crate::toolbox::ContinuousPayload::ResolvedParts(parts) => {
                    for part in &mut parts.0 {
                        if let super::types::ResolvedPartSpec::ModifyPT(pt) = part {
                            pt.power = adjust_rules_int(&pt.power, delta, true);
                            pt.toughness = adjust_rules_int(&pt.toughness, delta, true);
                        }
                    }
                }
                crate::toolbox::ContinuousPayload::DynamicBoost {
                    power, toughness, ..
                } => {
                    adjust_value_expr(power, delta, true);
                    adjust_value_expr(toughness, delta, true);
                }
                _ => {}
            },
            crate::program::Instruction::MutateObject(spec) => {
                if let crate::toolbox::ObjectMutation::Counters(
                    crate::toolbox::CounterOp::Add { amount, .. }
                    | crate::toolbox::CounterOp::AddBoundKind { amount, .. }
                    | crate::toolbox::CounterOp::Remove { amount, .. }
                    | crate::toolbox::CounterOp::RemoveExact { amount, .. }
                    | crate::toolbox::CounterOp::Distribute { total: amount, .. },
                ) = &mut spec.op
                {
                    adjust_value_expr(amount, delta, false);
                }
            }
            crate::program::Instruction::DealDamage(spec) => {
                if let crate::program::DamageAmountSpec::Expr(expr) = &mut spec.amount {
                    adjust_value_expr(expr, delta, false);
                }
            }
            crate::program::Instruction::DrawCards(spec) => {
                adjust_value_expr(&mut spec.amount, delta, false);
            }
            crate::program::Instruction::AdjustLife(spec) => match &mut spec.op {
                crate::toolbox::LifeOp::Gain(expr)
                | crate::toolbox::LifeOp::Lose(expr)
                | crate::toolbox::LifeOp::Set(expr) => {
                    adjust_value_expr(expr, delta, false);
                }
                _ => {}
            },
            crate::program::Instruction::PromptChoice(spec) => {
                for branch in &mut spec.option_branches {
                    adjust_number_in_body(branch, delta);
                }
            }
            _ => {}
        }
    }
}
