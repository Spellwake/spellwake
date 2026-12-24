use super::{
    Color, ColorOperation, StaticColorOperand, StaticContinuousAbility, ordering, types::*,
};
use crate::{
    object_identity::{GameObjects, ObjectId, ObjectZone},
    priority::SeatId,
    program::{CardType, Program},
};
use spellwake_contracts::{RulesInteger, names::NameRules};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
enum InstanceOrigin<'a> {
    Emblem(&'a crate::emblem::Emblem),
    EmblemStatic {
        emblem: &'a crate::emblem::Emblem,
        ability: &'a StaticContinuousAbility,
    },
    TemporaryStatic(&'a TemporaryBattlefieldStatic),
    Resolved(&'a ResolvedContinuousEffect),
    Static {
        source: ObjectId,
        ability: &'a StaticContinuousAbility,
    },
    /// Granted static ability stored in `granted_static_storage` (indexed so Layer 6 can
    /// discover and schedule newly granted statics in-loop with exact CR 613.7/613.8 order).
    GrantedStatic {
        source: ObjectId,
        storage_index: usize,
    },
    /// CR 123.5b: Timestamped Layer 6 ability sticker placed on `object`.
    AbilitySticker {
        object: ObjectId,
        ordinal: usize,
        row: &'a crate::program::StickerAbilityRow,
    },
    /// CR 123.5c: Timestamped Layer 7b power/toughness sticker placed on `object`.
    PtSticker {
        object: ObjectId,
        row: &'a crate::program::StickerPtRow,
    },
}
#[derive(Clone, Copy)]
struct Instance<'a> {
    key: EffectInstanceKey,
    timestamp: CharacteristicTimestamp,
    origin: InstanceOrigin<'a>,
}
impl Instance<'_> {
    fn contains_bucket(&self, bucket: CharacteristicBucket) -> bool {
        match self.origin {
            InstanceOrigin::Emblem(emblem) => {
                matches!(
                    emblem.definition,
                    crate::emblem::EmblemDefinition::ControlledCreatureBonus { .. }
                ) && matches!(
                    bucket,
                    CharacteristicBucket::Abilities | CharacteristicBucket::ModifyPT
                )
            }
            InstanceOrigin::EmblemStatic { ability, .. } => match ability {
                StaticContinuousAbility::Battlefield { parts, .. } => {
                    parts.0.iter().any(|part| part.bucket() == bucket)
                }
                _ => false,
            },
            InstanceOrigin::TemporaryStatic(temp) => match &temp.ability {
                StaticContinuousAbility::Battlefield { parts, .. } => {
                    parts.0.iter().any(|part| part.bucket() == bucket)
                }
                _ => false,
            },
            InstanceOrigin::Resolved(effect) => {
                effect.parts.0.iter().any(|part| part.bucket() == bucket)
            }
            InstanceOrigin::Static { ability, .. } => match ability {
                StaticContinuousAbility::Battlefield { parts, .. } => {
                    parts.0.iter().any(|part| part.bucket() == bucket)
                }
                StaticContinuousAbility::DynamicCardCopy {
                    mode: crate::characteristics::DynamicCardCopyMode::StatsAndCreatureTypes { .. },
                    ..
                } => matches!(
                    bucket,
                    CharacteristicBucket::Type | CharacteristicBucket::SetPT
                ),
                _ => false,
            },
            InstanceOrigin::GrantedStatic { .. } => false,
            InstanceOrigin::AbilitySticker { .. } => bucket == CharacteristicBucket::Abilities,
            InstanceOrigin::PtSticker { .. } => bucket == CharacteristicBucket::SetPT,
        }
    }
}
fn defined(program: &Program) -> DefinedCharacteristics {
    DefinedCharacteristics {
        mana_value: program.mana_value(),
        colored_mana_symbols: program.colored_mana_symbols(),
        total_colored_mana_symbols: program.total_colored_mana_symbols(),
        printed_loyalty: program.printed_loyalty.clone(),
        loyalty_is_x: program.loyalty_is_x,
        loyalty_is_star: program.loyalty_is_star,
        printed_defense: program.printed_defense.clone(),
        names: program.names.clone(),
        supertypes: program.supertypes.clone(),
        types: program.card_types.clone(),
        creature_subtypes: program.creature_subtypes.clone(),
        land_subtypes: program.land_subtypes.clone(),
        spell_subtypes: program.spell_subtypes.clone(),
        artifact_subtypes: program.artifact_subtypes.clone(),
        enchantment_subtypes: program.enchantment_subtypes.clone(),
        planeswalker_subtypes: program.planeswalker_subtypes.clone(),
        planar_subtypes: program.planar_subtypes.clone(),
        colors: program.defined_colors(),
        extra_colors: program.extra_colors.clone(),
        printed_pt: program
            .permanent()
            .and_then(|value| value.printed_pt.clone()),
        has_adventure: program.adventure.is_some(),
        has_x_in_cost: program.x_mana_symbols > 0,
        has_phyrexian_in_cost: program.hybrid_symbols.iter().any(|h| {
            matches!(
                h.alternative,
                crate::mana::HybridAlternative::TwoLife
                    | crate::mana::HybridAlternative::ManaOrTwoLife(_)
            )
        }),
    }
}
fn initial_pt(object: ObjectId, defined: &DefinedCharacteristics) -> PowerToughnessEvaluation {
    let baseline = defined
        .printed_pt
        .as_ref()
        .map(PrintedPowerToughness::baseline)
        .unwrap_or_else(PowerToughness::zero);
    PowerToughnessEvaluation {
        object,
        copiable: defined.printed_pt.clone(),
        base: baseline.clone(),
        derived: baseline,
        half_power: false,
        half_toughness: false,
        applied_effects: vec![],
    }
}

/// Evaluate one exact supplied world. No physical owner, resource, timestamp,
/// counter, mark, history, occurrence or persistent cache is mutated.
pub(crate) fn evaluate(
    world: CharacteristicWorld<'_>,
) -> Result<EvaluatedCharacteristics, CharacteristicInvariantError> {
    let mut objects = BTreeMap::new();
    let mut battlefield = BTreeSet::new();
    let mut used_timestamps = BTreeSet::new();
    let mut instances = BTreeMap::new();
    // Layer 1 (CR 613.2a / 707.2): resolve battlefield Aura/Equipment full-text copy effects
    // (e.g. Metamorphic Alteration) in timestamp order before per-object evaluation.
    let mut layer1_copy_overrides: BTreeMap<ObjectId, (&Program, CharacteristicTimestamp)> =
        BTreeMap::new();
    {
        let mut copy_sources: Vec<(
            CharacteristicTimestamp,
            ObjectId,
            crate::characteristics::DynamicCardCopySource,
        )> = Vec::new();
        for physical in world.cards.iter() {
            if physical.zone() != ObjectZone::Battlefield || physical.face_down().is_some() {
                continue;
            }
            let Some((prog, _)) =
                world
                    .state
                    .copiable_definition_in_world(physical, world.cards, world.programs)
            else {
                continue;
            };
            for ability in prog
                .continuous
                .as_deref()
                .into_iter()
                .chain(&prog.additional_battlefield_abilities)
            {
                if let StaticContinuousAbility::DynamicCardCopy {
                    source,
                    mode: crate::characteristics::DynamicCardCopyMode::FullTextAttached,
                    ..
                } = ability
                    && let Some(ts) = world.state.object_timestamp(physical.id())
                {
                    copy_sources.push((ts, physical.id(), *source));
                }
            }
        }
        copy_sources.sort_by_key(|(ts, id, _)| (*ts, *id));
        for (ts, source_id, copy_src) in copy_sources {
            let Some(crate::targets::TargetRef::Object(host_id)) =
                world.state.attachments.get(&source_id).copied()
            else {
                continue;
            };
            let donor_program: Option<&Program> = match copy_src {
                crate::characteristics::DynamicCardCopySource::EntryChosenPermanent => {
                    if let Some(donor_id) = world.state.entry_chosen_permanent(source_id)
                        && let Some(&(overridden, _)) = layer1_copy_overrides.get(&donor_id)
                    {
                        Some(overridden)
                    } else if let Some(donor_id) = world.state.entry_chosen_permanent(source_id)
                        && let Some(donor_phys) = world.cards.get(donor_id)
                        && donor_phys.zone() == ObjectZone::Battlefield
                    {
                        world
                            .state
                            .copiable_definition_in_world(donor_phys, world.cards, world.programs)
                            .map(|(p, _)| p)
                    } else {
                        world.state.entry_chosen_permanent_snapshot(source_id)
                    }
                }
                _ => None,
            };
            if let Some(donor) = donor_program {
                layer1_copy_overrides.insert(host_id, (donor, ts));
            }
        }
    }
    for physical in world.cards.iter() {
        let (mut program, mut copy_timestamp) = world
            .state
            .copiable_definition_in_world(physical, world.cards, world.programs)
            .ok_or(CharacteristicInvariantError::MissingDefinition(
                physical.id(),
            ))?;
        if physical.zone() == ObjectZone::Battlefield
            && physical.face_down().is_none()
            && let Some((copied_program, ts)) = layer1_copy_overrides.remove(&physical.id())
            && copy_timestamp.is_none_or(|existing| ts >= existing)
        {
            program = copied_program;
            copy_timestamp = Some(ts);
        }
        // CR 710.1a / 710.2 / 710.4: When a flipped permanent is copying a flip card, its
        // evaluated characteristics are the alternative (flipped) characteristics of the copied
        // flip card, while keeping the unflipped half's mana value.
        let mut flipped_copy_mana_value: Option<spellwake_contracts::RulesInteger> = None;
        if physical.transformed()
            && physical.face_down().is_none()
            && copy_timestamp.is_some()
            && let Some(flip_back) = program.flip_back.as_deref()
        {
            flipped_copy_mana_value = Some(program.mana_value());
            program = flip_back;
        }
        let mut defined = defined(program);
        if let Some(mv) = flipped_copy_mana_value {
            defined.mana_value = mv;
        }
        if physical.transformed()
            && physical.face_down().is_none()
            && copy_timestamp.is_none()
            && let Some(front) = physical.front_program(world.programs)
            && front.modal_back.is_none()
        {
            defined.mana_value = front.mana_value();
        }
        if copy_timestamp.is_none()
            && physical.face_down().is_none()
            && let Some(mana_value) = physical.melded_mana_value(world.programs)
        {
            defined.mana_value = mana_value;
        }
        let is_battlefield = physical.zone() == ObjectZone::Battlefield;
        let is_phased_out = is_battlefield && world.cards.phased_out_under(physical.id()).is_some();
        if is_battlefield
            && physical.face_down().is_none()
            && let Some(split) = program.split.as_deref()
            && split.is_room()
        {
            let doors = world
                .state
                .unlocked_doors
                .get(&physical.id())
                .copied()
                .unwrap_or_default();
            match (doors.left, doors.right) {
                (true, true) => {}
                (true, false) => {
                    defined.names = split.left.names.clone();
                    defined.mana_value = split.left.mana_value();
                    defined.colored_mana_symbols = split.left.colored_mana_symbols();
                    defined.total_colored_mana_symbols = split.left.total_colored_mana_symbols();
                    defined.colors = split.left.defined_colors();
                }
                (false, true) => {
                    defined.names = split.right.names.clone();
                    defined.mana_value = split.right.mana_value();
                    defined.colored_mana_symbols = split.right.colored_mana_symbols();
                    defined.total_colored_mana_symbols = split.right.total_colored_mana_symbols();
                    defined.colors = split.right.defined_colors();
                }
                (false, false) => {
                    defined.names = spellwake_contracts::names::ObjectNames::nameless();
                    defined.mana_value = 0.into();
                    defined.colored_mana_symbols.clear();
                    defined.total_colored_mana_symbols = 0.into();
                    defined.colors.clear();
                }
            }
        }
        let power_toughness = (defined.types.contains(&CardType::Creature)
            || !is_battlefield && defined.printed_pt.is_some())
        .then(|| initial_pt(physical.id(), &defined));
        let paid = world.state.end_step_casts.get(&physical.id()).copied().filter(|mode| {
            copy_timestamp.is_none() && matches!(program.conditional_cost,Some(crate::program::ConditionalCastCost::EndStep{kind,..} | crate::program::ConditionalCastCost::EndStepExtra{kind,..}) if *mode==kind)
        });
        let physical_id = physical.id();
        let pt_counters = world.state.counters(physical_id);
        let present_counter_kinds = world.state.present_permanent_counter_kinds(physical_id);
        let has_any_counter = !present_counter_kinds.is_empty();
        let pt_half_remainder = (
            defined.printed_pt.as_ref().map_or(0, |p| match &p.power {
                PrintedStat::HalfInteger { halves } => {
                    let abs = if *halves < RulesInteger::from(0) {
                        RulesInteger::from(0).minus(halves)
                    } else {
                        halves.clone()
                    };
                    let rem = abs.minus(&abs.nonnegative_half_rounded_down().times(&2.into()));
                    if rem.is_positive() { 1 } else { 0 }
                }
                _ => 0,
            }),
            defined
                .printed_pt
                .as_ref()
                .map_or(0, |p| match &p.toughness {
                    PrintedStat::HalfInteger { halves } => {
                        let abs = if *halves < RulesInteger::from(0) {
                            RulesInteger::from(0).minus(halves)
                        } else {
                            halves.clone()
                        };
                        let rem = abs.minus(&abs.nonnegative_half_rounded_down().times(&2.into()));
                        if rem.is_positive() { 1 } else { 0 }
                    }
                    _ => 0,
                }),
        );
        let mut object = ObjectCharacteristics {
            paired_with: world.state.paired_creatures.get(&physical_id).copied(),
            tapped: physical.tapped(),
            owner: physical.owner(),
            imprinted_cards: world
                .state
                .imprinted_cards
                .get(&physical_id)
                .cloned()
                .unwrap_or_default(),
            suppressed_keywords: BTreeSet::new(),
            entry_creature_type: world.entry_creature_types.get(&physical.id()).copied(),
            commander_owner: physical
                .component_origins()
                .any(|origin| match origin {
                    crate::object_identity::ObjectOrigin::Card(id) => {
                        world.state.commander_cards.contains(id)
                    }
                    _ => false,
                })
                .then_some(physical.owner()),
            attachment_kind: if world.state.bestowed_auras.contains_key(&physical_id)
                || world.state.bestowed_spells.contains(&physical_id)
            {
                Some(crate::attachment::AttachmentKind::aura(
                    crate::attachment::EnchantRestriction::Creature,
                ))
            } else {
                program
                    .permanent()
                    .and_then(|permanent| permanent.attachment.clone())
            },
            is_token: physical.is_token(),
            has_all_card_names: false,
            text_box_timestamp: None,
            attacking: world
                .combat
                .is_some_and(|c| c.attacker(physical.id()).is_some()),
            blocking: world
                .combat
                .is_some_and(|c| c.blocker(physical.id()).is_some()),
            has_plus_one_counter: pt_counters.plus_one.is_positive(),
            has_minus_one_counter: pt_counters.minus_one.is_positive(),
            plus_one_counters: pt_counters.plus_one.clone(),
            has_any_counter,
            present_counter_kinds,
            blessing_counters: world
                .state
                .blessing_counters
                .get(&physical_id)
                .cloned()
                .unwrap_or_else(|| 0.into()),
            charge_counters: world
                .state
                .charge
                .get(&physical.id())
                .cloned()
                .unwrap_or_else(|| 0.into()),
            controller_speed: physical
                .default_controller()
                .or(physical.controller())
                .and_then(|seat| world.state.speed.get(&seat).copied())
                .unwrap_or(0),
            saddled: world.state.saddled.contains(&physical.id()),
            is_face_down: physical.face_down().is_some(),
            phased_out: is_phased_out,
            entered_this_turn: world.state.entered_objects_this_turn.contains(&physical_id),
            entry_color: world.state.entry_color_choices.get(&physical_id).copied(),
            attacked_this_turn: world
                .state
                .attacked_objects_this_turn
                .contains(&physical_id),
            blocked_this_turn: world.state.blocked_objects_this_turn.contains(&physical_id),
            dealt_damage_this_turn: world
                .state
                .object_damage_taken_this_turn
                .get(&physical_id)
                .is_some_and(RulesInteger::is_positive),
            kicked: world.state.kicked.contains(&physical_id)
                || world
                    .state
                    .kicker_counts
                    .get(&physical_id)
                    .is_some_and(|counts| !counts.is_empty()),
            renowned: world.state.renowned.contains(&physical_id),
            monstrous: world.state.monstrous.contains(&physical_id),
            suspected: world
                .state
                .suspect_counters
                .get(&physical_id)
                .is_some_and(RulesInteger::is_positive),
            solved: world.state.solved_cases.contains(&physical_id),
            exerted: world.state.exerted_objects_this_turn.contains(&physical_id),
            is_combined: world.state.combined_permanents.contains(&physical_id),
            is_outlaw: ["Assassin", "Mercenary", "Pirate", "Rogue", "Warlock"]
                .iter()
                .filter_map(|label| world.vocabulary.resolve_label(label))
                .any(|ct| defined.creature_subtypes.contains(&ct)),
            intensity: world.state.intensity_for(
                physical.origin(),
                physical_id,
                program.starting_intensity,
            ),
            printing_metadata: program.printing_metadata.clone(),
            extended_printing_metadata: program.extended_printing_metadata.clone(),
            attached_to: world.state.attachments.get(&physical.id()).copied(),
            object: physical.id(),
            zone: physical.zone(),
            current_types: defined.types.clone(),
            current_names: {
                let base_names = defined.names.clone();
                let with_deletions = if let Some(&del_count) = world
                    .state
                    .ext
                    .deleted_first_letter_counts
                    .get(&physical_id)
                    && del_count > 0
                {
                    let skip = usize::from(del_count);
                    let shortened: Vec<_> = base_names
                        .iter()
                        .filter_map(|n| {
                            let trimmed: String = n.as_str().chars().skip(skip).collect();
                            if trimmed.trim().is_empty() {
                                None
                            } else {
                                spellwake_contracts::names::EnglishCardName::new(trimmed)
                                    .ok()
                                    .or_else(|| Some(n.clone()))
                            }
                        })
                        .collect();
                    if shortened.is_empty() {
                        spellwake_contracts::names::ObjectNames::nameless()
                    } else {
                        spellwake_contracts::names::ObjectNames::new(shortened)
                            .unwrap_or(base_names)
                    }
                } else {
                    base_names
                };
                if let Some(stickers) = world.state.name_stickers.get(&physical_id)
                    && !stickers.is_empty()
                {
                    let apply_all = |base: &str| -> String {
                        let mut words: Vec<String> = if base.is_empty() {
                            Vec::new()
                        } else {
                            base.split_whitespace().map(str::to_owned).collect()
                        };
                        for (word, idx) in stickers {
                            match *idx {
                                Some(pos) => {
                                    let clamped = pos.min(words.len());
                                    words.insert(clamped, word.clone());
                                }
                                None => words.push(word.clone()),
                            }
                        }
                        words.join(" ")
                    };
                    let updated: Vec<_> = if with_deletions.iter().next().is_none() {
                        spellwake_contracts::names::EnglishCardName::new(apply_all(""))
                            .into_iter()
                            .collect()
                    } else {
                        with_deletions
                            .iter()
                            .filter_map(|n| {
                                let combined = apply_all(n.as_str());
                                spellwake_contracts::names::EnglishCardName::new(combined)
                                    .ok()
                                    .or_else(|| Some(n.clone()))
                            })
                            .collect()
                    };
                    if updated.is_empty() {
                        with_deletions
                    } else {
                        spellwake_contracts::names::ObjectNames::new(updated)
                            .unwrap_or(with_deletions)
                    }
                } else {
                    with_deletions
                }
            },
            current_supertypes: defined.supertypes.clone(),
            current_creature_subtypes: defined.creature_subtypes.clone(),
            current_land_subtypes: defined.land_subtypes.clone(),
            current_planeswalker_subtypes: defined.planeswalker_subtypes.clone(),
            current_planar_subtypes: defined.planar_subtypes.clone(),
            current_spell_subtypes: defined.spell_subtypes.clone(),
            current_artifact_subtypes: defined.artifact_subtypes.clone(),
            current_enchantment_subtypes: defined.enchantment_subtypes.clone(),
            intrinsic_mana: BTreeSet::new(),
            current_colors: defined.colors.clone(),
            current_extra_colors: defined.extra_colors.clone(),
            defined,
            controller: if is_battlefield {
                Some(physical.default_controller().ok_or(
                    CharacteristicInvariantError::MissingBattlefieldController(physical.id()),
                )?)
            } else {
                physical.controller()
            },
            abilities: PrintedAbilityRoster {
                entry_tap: program
                    .permanent()
                    .and_then(|permanent| permanent.entry_tap),
                attack_requirement: program.attack_requirement,
                additional_attack_requirements: program.additional_attack_requirements.clone(),
                combat_limits: program.combat_limits,
                entry_counter_abilities: !program.entry_counter_abilities.is_empty(),
                face_up: (0..program.face_up_abilities.len()).collect(),
                zone_replacements: program
                    .zone_replacements
                    .iter()
                    .map(|ability| ability.id)
                    .collect(),
                cast_abilities_removed: false,
                layer6_all_removed: false,
                source: physical.id(),
                card: physical.card_id(),
                mana: program.mana.iter().map(|ability| ability.id).collect(),
                activated: program.activated.iter().map(|ability| ability.id).collect(),
                triggered: program
                    .triggered
                    .iter()
                    .filter(|a| {
                        !matches!(
                            &*a.condition.event,
                            crate::program::TriggerEvent::Dies {
                                mode: crate::program::DiesTriggerMode::Blitz,
                                ..
                            }
                        ) || paid == Some(crate::program::EndStepCast::Blitz)
                    })
                    .map(|ability| ability.id)
                    .chain(program.synthetic_gift_trigger().map(|ability| ability.id))
                    .collect(),
                continuous: program
                    .continuous
                    .as_deref()
                    .map(StaticContinuousAbility::id),
                additional_battlefield_abilities: program
                    .additional_battlefield_abilities
                    .iter()
                    .map(StaticContinuousAbility::id)
                    .collect(),
            },
            printed_text: {
                let mut text = PrintedText::from_program(program);
                if text.graveyard_self_cast.is_none()
                    && let Some(rows) = world.state.ability_stickers.get(&physical.id())
                {
                    for (_, row) in rows.iter().rev() {
                        if let Some(perm) = &row.graveyard_self_cast {
                            text.graveyard_self_cast = Some(perm.clone());
                            break;
                        }
                    }
                }
                Box::new(text)
            },
            keywords: program.printed_keywords.clone(),
            toxic_value: program.printed_toxic.clone(),
            granted_exalted: BTreeMap::new(),
            granted_any_color_mana: BTreeSet::new(),
            granted_fixed_mana: BTreeMap::new(),
            granted_triggers: BTreeMap::new(),
            granted_static_origins: BTreeMap::new(),
            granted_activated: BTreeMap::new(),
            inherited_activation_terms: BTreeMap::new(),
            inherited_mana: BTreeMap::new(),
            granted_combat_keywords: BTreeMap::new(),
            blocking_restrictions: Vec::new(),
            extra_power_up_activations: 0,
            combat_declaration_taxes: Vec::new(),
            granted_restrictions: Vec::new(),
            granted_unblockable: false,
            is_ring_bearer: false,
            cast_from_hand: world.state.cast_from_hand_objects.contains(&physical.id()),
            static_goad_sources: BTreeSet::new(),
            cannot_be_sacrificed: false,
            cant_be_beamed_up: false,
            cant_be_beamed_up_for_granted: false,
            triggered_abilities_cant_cause_sacrifice_or_exile: BTreeMap::new(),
            cannot_be_untapped: false,
            doesnt_untap_during_untap_step: false,
            cant_phase_out: false,
            cant_become_tapped_except_attacking: false,
            cant_leave_battlefield: false,
            cant_die: false,
            cant_be_chosen: false,
            controller_effects_cant_affect: BTreeMap::new(),
            pt_half_remainder,
            suppressed_activations: None,
            activate_as_though_haste: false,
            cannot_be_targeted_by_auras: false,
            cannot_be_targeted_by_colors: crate::program::ColorMask::EMPTY,
            cannot_be_targeted_by_spells_of_colors: crate::program::ColorMask::EMPTY,
            cannot_be_targeted_by_players: BTreeSet::new(),
            cannot_be_targeted_by_spells: false,
            cannot_be_targeted_by_activated_abilities: false,
            cannot_be_targeted_by_non_colors: Vec::new(),
            cannot_be_targeted_by_opponent_non_colors: Vec::new(),
            cannot_be_targeted_by_opponent_spells_of_colors: crate::program::ColorMask::EMPTY,
            cannot_be_enchanted_by_other_auras: BTreeSet::new(),
            cannot_be_enchanted: false,
            cannot_be_equipped: false,
            protection_exempt_attachments: BTreeSet::new(),
            retained_attachment_rules: Vec::new(),
            hexproof_ignored_by: BTreeSet::new(),
            shroud_ignored_by: BTreeSet::new(),
            power_toughness,
        };
        // A printing follows its physical card, including when it copies another
        // permanent. Tokens and spell copies have no physical card identity.
        if physical.face_down().is_none()
            && !(physical.zone() == ObjectZone::Exile
                && world.state.foretold.contains_key(&physical_id))
            && let Some(printings) = world.state.ext.physical_printings.as_deref()
            && let Some(print) = physical.card_id().and_then(|id| printings.get(&id))
        {
            let base = object.printing_metadata.get_or_insert_default();
            base.border_color = print.border_color;
            base.watermark = print
                .watermarks
                .get(physical.printing_face())
                .cloned()
                .flatten();
            if print.is_acorn || print.is_foil || object.extended_printing_metadata.is_some() {
                let extra = object.extended_printing_metadata.get_or_insert_default();
                extra.is_acorn = print.is_acorn;
                extra.is_foil = print.is_foil;
            }
        }
        if matches!(
            paid,
            Some(crate::program::EndStepCast::Dash | crate::program::EndStepCast::Blitz)
        ) {
            object.keywords.insert(KeywordAbility::Haste);
        }
        if physical.zone() == ObjectZone::Stack
            && world
                .state
                .suspend_haste
                .get(&physical.id())
                .is_some_and(|(seat, _)| Some(*seat) == physical.controller())
        {
            object.keywords.insert(KeywordAbility::Haste);
        }
        // CR 113.6b / 702.61a: Stack-active conditional self-keyword grants (e.g. "If this spell
        // was kicked, it has split second." on Molten Disaster).
        if physical.zone() == ObjectZone::Stack
            && (world.state.kicked.contains(&physical.id())
                || world
                    .state
                    .kicker_counts
                    .get(&physical.id())
                    .is_some_and(|counts| counts.values().any(RulesInteger::is_positive)))
        {
            let cond_is_kicked = |cond: &crate::toolbox::ConditionExpr| -> bool {
                matches!(
                    cond,
                    crate::toolbox::ConditionExpr::Compare { left, .. }
                        if matches!(
                            left.as_ref(),
                            crate::program::ValueExpr::EventValue(
                                crate::program::EventValueKind::KickerCount(_)
                            )
                        )
                )
            };
            for ab in program
                .continuous
                .as_deref()
                .into_iter()
                .chain(&program.additional_battlefield_abilities)
            {
                if let StaticContinuousAbility::Battlefield {
                    id,
                    selector,
                    parts,
                    ..
                } = ab
                    && matches!(selector.controller, ControllerSelector::SourceItself)
                    && (selector
                        .source_condition
                        .as_ref()
                        .is_some_and(cond_is_kicked)
                        || program
                            .static_conditions
                            .get(id)
                            .is_some_and(cond_is_kicked))
                {
                    for part in &parts.0 {
                        if let StaticPart::Abilities(change) = part {
                            object
                                .keywords
                                .extend(change.granted_keywords.iter().copied());
                        }
                    }
                }
            }
        }
        if world.state.bestowed_spells.contains(&physical.id()) {
            object.current_types = BTreeSet::from([CardType::Enchantment]);
            object.current_creature_subtypes.clear();
            object.current_land_subtypes.clear();
            object.current_spell_subtypes.clear();
            object
                .current_enchantment_subtypes
                .insert(crate::program::EnchantmentSubtype::Aura);
        } else if world.state.bestowed_auras.contains_key(&physical.id()) {
            object
                .current_enchantment_subtypes
                .insert(crate::program::EnchantmentSubtype::Aura);
        }
        object.derive_intrinsic_mana();
        objects.insert(physical.id(), object);
        if is_battlefield {
            let timestamp = world.state.object_timestamp(physical.id()).ok_or(
                CharacteristicInvariantError::MissingBattlefieldTimestamp(physical.id()),
            )?;
            if !used_timestamps.insert(timestamp) {
                return Err(CharacteristicInvariantError::DuplicateTimestamp(timestamp));
            }
            if physical.controller().is_none() {
                return Err(CharacteristicInvariantError::MissingBattlefieldController(
                    physical.id(),
                ));
            }
            if is_phased_out {
                continue;
            }
            battlefield.insert(physical.id());
            for ability in program
                .continuous
                .as_deref()
                .into_iter()
                .chain(&program.additional_battlefield_abilities)
            {
                match ability {
                    StaticContinuousAbility::Battlefield { parts, .. } => {
                        if validate_buckets(parts.0.iter().map(StaticPart::bucket)).is_err() {
                            return Err(CharacteristicInvariantError::InvalidStaticParts(
                                physical.id(),
                            ));
                        }
                    }
                    StaticContinuousAbility::DynamicCardCopy {
                        mode:
                            crate::characteristics::DynamicCardCopyMode::StatsAndCreatureTypes {
                                ..
                            },
                        ..
                    } => {}
                    _ => continue,
                }
                let key = EffectInstanceKey::Static {
                    source: physical.id(),
                    ability: ability.id(),
                };
                instances.insert(
                    key,
                    Instance {
                        key,
                        timestamp: copy_timestamp.unwrap_or(timestamp),
                        origin: InstanceOrigin::Static {
                            source: physical.id(),
                            ability,
                        },
                    },
                );
            }
        } else if let Some(obj) = objects.get_mut(&physical.id()) {
            // CR 113.6b / 109.5: static continuous abilities of cards in a graveyard whose
            // condition explicitly references being in the graveyard (e.g. Brawn, Wonder, Anger)
            // function from the graveyard with the card's owner as controller.
            if matches!(physical.zone(), ObjectZone::Graveyard(_)) {
                for ability in program
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&program.additional_battlefield_abilities)
                {
                    let StaticContinuousAbility::Battlefield {
                        id,
                        selector,
                        parts,
                    } = ability
                    else {
                        continue;
                    };
                    let active_from_graveyard = program
                        .static_conditions
                        .get(id)
                        .is_some_and(condition_mentions_source_in_graveyard)
                        || selector
                            .source_condition
                            .as_ref()
                            .is_some_and(condition_mentions_source_in_graveyard);
                    if !active_from_graveyard {
                        continue;
                    }
                    if validate_buckets(parts.0.iter().map(StaticPart::bucket)).is_err() {
                        return Err(CharacteristicInvariantError::InvalidStaticParts(
                            physical.id(),
                        ));
                    }
                    let key = EffectInstanceKey::Static {
                        source: physical.id(),
                        ability: ability.id(),
                    };
                    let timestamp = world
                        .state
                        .object_timestamp(physical.id())
                        .unwrap_or(CharacteristicTimestamp(0));
                    instances.insert(
                        key,
                        Instance {
                            key,
                            timestamp: copy_timestamp.unwrap_or(timestamp),
                            origin: InstanceOrigin::Static {
                                source: physical.id(),
                                ability,
                            },
                        },
                    );
                }
            }
            // CR 315.4 / 702.106 / 312.2 / 904.9 / 901.6: A face-up Conspiracy, active Ongoing
            // Scheme, or active face-up Plane in the command zone applies its static continuous
            // abilities (with its owner as controller, or the active player for a Plane).
            // Face-down cards in the command zone have no abilities (CR 708.2).
            let command_static_active = physical.zone() == ObjectZone::Command
                && physical.face_down().is_none()
                && (program.card_types.contains(&CardType::Conspiracy)
                    || (program.card_types.contains(&CardType::Scheme)
                        && world
                            .state
                            .active_ongoing_schemes
                            .as_ref()
                            .is_none_or(|active| active.contains_key(&physical.id())))
                    || world.active_planes.contains(&physical.id()));
            if command_static_active {
                for ability in program
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&program.additional_battlefield_abilities)
                {
                    let StaticContinuousAbility::Battlefield { parts, .. } = ability else {
                        continue;
                    };
                    if validate_buckets(parts.0.iter().map(StaticPart::bucket)).is_err() {
                        return Err(CharacteristicInvariantError::InvalidStaticParts(
                            physical.id(),
                        ));
                    }
                    let key = EffectInstanceKey::Static {
                        source: physical.id(),
                        ability: ability.id(),
                    };
                    let timestamp = world
                        .state
                        .active_ongoing_schemes
                        .as_ref()
                        .and_then(|schemes| schemes.get(&physical.id()).copied())
                        .or_else(|| world.state.object_timestamp(physical.id()))
                        .unwrap_or(CharacteristicTimestamp(0));
                    instances.insert(
                        key,
                        Instance {
                            key,
                            timestamp: copy_timestamp.unwrap_or(timestamp),
                            origin: InstanceOrigin::Static {
                                source: physical.id(),
                                ability,
                            },
                        },
                    );
                }
            }
            // CR 604.3 / Grist: self-only static abilities conditioned explicitly on not being
            // on the battlefield (`InZone(Battlefield) == 0`) apply in every non-battlefield zone.
            for ability in program
                .continuous
                .as_deref()
                .into_iter()
                .chain(&program.additional_battlefield_abilities)
            {
                let StaticContinuousAbility::Battlefield {
                    id,
                    selector,
                    parts,
                } = ability
                else {
                    continue;
                };
                if selector.controller != ControllerSelector::SourceItself {
                    continue;
                }
                let is_not_on_battlefield_cond =
                    program.static_conditions.get(id).is_some_and(|cond| {
                        matches!(
                            cond,
                            crate::toolbox::ConditionExpr::Compare {
                                left,
                                op: crate::program::Comparison::Equal,
                                right,
                            } if matches!(
                                left.as_ref(),
                                crate::program::ValueExpr::SourceState(
                                    crate::program::SourceStateExpr::InZone(
                                        crate::program::SourceZoneKind::Battlefield
                                    )
                                )
                            ) && matches!(
                                right.as_ref(),
                                crate::program::ValueExpr::Literal(n) if *n == 0.into()
                            )
                        )
                    });
                if !is_not_on_battlefield_cond {
                    continue;
                }
                for part in &parts.0 {
                    match part {
                        StaticPart::Type(change) => {
                            match &change.types {
                                TypeOperation::Keep => {}
                                TypeOperation::Add(types) => {
                                    obj.current_types.extend(types.iter().copied());
                                }
                                TypeOperation::Set(types) => {
                                    obj.current_types = types.clone();
                                }
                                TypeOperation::Remove(types) => {
                                    for t in types {
                                        obj.current_types.remove(t);
                                    }
                                }
                            }
                            match &change.supertypes {
                                TypeOperation::Keep => {}
                                TypeOperation::Add(supers) => {
                                    obj.current_supertypes.extend(supers.iter().copied());
                                }
                                TypeOperation::Set(supers) => {
                                    obj.current_supertypes = supers.clone();
                                }
                                TypeOperation::Remove(supers) => {
                                    for st in supers {
                                        obj.current_supertypes.remove(st);
                                    }
                                }
                            }
                            match &change.subtypes {
                                SubtypeOperation::Add(StaticSubtypeOperand::Literal(subs)) => {
                                    obj.current_creature_subtypes.extend(subs.iter().copied());
                                }
                                SubtypeOperation::Set(StaticSubtypeOperand::Literal(subs)) => {
                                    obj.current_creature_subtypes = subs.clone();
                                }
                                SubtypeOperation::Remove(subs) => {
                                    for sub in subs {
                                        obj.current_creature_subtypes.remove(sub);
                                    }
                                }
                                _ => {}
                            }
                        }
                        StaticPart::SetPT(pair) => {
                            if let (
                                NumericExpression::Literal(power),
                                NumericExpression::Literal(toughness),
                            ) = (&pair.power, &pair.toughness)
                            {
                                let pt = PowerToughness {
                                    power: power.clone(),
                                    toughness: toughness.clone(),
                                };
                                obj.power_toughness = Some(PowerToughnessEvaluation {
                                    object: physical.id(),
                                    copiable: None,
                                    base: pt.clone(),
                                    applied_effects: Vec::new(),
                                    derived: pt,
                                    half_power: false,
                                    half_toughness: false,
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    for effect in world.state.effects() {
        if effect.parts.validate().is_err() || effect.affected.is_empty() {
            return Err(CharacteristicInvariantError::InvalidResolvedParts(
                effect.id,
            ));
        }
        if !used_timestamps.insert(effect.timestamp) {
            return Err(CharacteristicInvariantError::DuplicateTimestamp(
                effect.timestamp,
            ));
        }
        // Fixed copy snapshots were selected before constructing any baseline
        // or static instance. They cannot depend on later layers or one another.
        if matches!(effect.parts.0.as_slice(), [ResolvedPart::Copy(_)]) {
            continue;
        }
        let duration_live = match effect.duration {
            ResolvedDuration::WhileSourceOnBattlefield { source } => {
                world.cards.get(source).is_some_and(|card| {
                    card.zone() == ObjectZone::Battlefield
                        && world.cards.phased_out_under(source).is_none()
                })
            }
            ResolvedDuration::WhileSourceTapped { source } => {
                world.cards.get(source).is_some_and(|card| {
                    card.zone() == ObjectZone::Battlefield
                        && world.cards.phased_out_under(source).is_none()
                        && card.tapped() == Some(true)
                })
            }
            ResolvedDuration::WhileSourceControlledAndTapped {
                source,
                controller,
                epoch,
            } => world.cards.get(source).is_some_and(|card| {
                card.zone() == ObjectZone::Battlefield
                    && world.cards.phased_out_under(source).is_none()
                    && card.control_epoch() == Some(epoch)
                    && card.controller() == Some(controller)
                    && card.tapped() == Some(true)
            }),
            ResolvedDuration::WhileBound(
                crate::characteristics::ResolvedBoundDuration::UntilSourceLeavesOrRansomPaid {
                    source: Some(att),
                },
            ) => {
                !world.state.ransom_paid_sources.contains(&att)
                    && world.cards.get(att).is_some_and(|card| {
                        card.zone() == ObjectZone::Battlefield
                            && world.cards.phased_out_under(att).is_none()
                    })
            }
            _ => true,
        };
        if !duration_live {
            continue;
        }
        let key = EffectInstanceKey::Resolved(effect.id);
        instances.insert(
            key,
            Instance {
                key,
                timestamp: effect.timestamp,
                origin: InstanceOrigin::Resolved(effect),
            },
        );
    }
    let mut emblem_rules: Vec<(SeatId, StaticContinuousAbility)> = Vec::new();
    // CR 123.5b/c, CR 123.8, CR 613.7: Register placed ability and P/T stickers as timestamped
    // Layer 6 / Layer 7b continuous effects across all public zones (stickers remain on objects
    // moving between public zones and modify P/T and abilities in the graveyard, exile, stack,
    // command zone, and battlefield).
    let is_public_zone = |zone: ObjectZone| {
        matches!(
            zone,
            ObjectZone::Battlefield
                | ObjectZone::Graveyard(_)
                | ObjectZone::Exile
                | ObjectZone::Stack
                | ObjectZone::Command
        )
    };
    for (&id, rows) in &world.state.ability_stickers {
        if !objects.get(&id).is_some_and(|o| is_public_zone(o.zone)) {
            continue;
        }
        for (ordinal, (ts, row)) in rows.iter().enumerate() {
            let key = EffectInstanceKey::AbilitySticker {
                object: id,
                ordinal,
            };
            instances.insert(
                key,
                Instance {
                    key,
                    timestamp: *ts,
                    origin: InstanceOrigin::AbilitySticker {
                        object: id,
                        ordinal,
                        row,
                    },
                },
            );
        }
    }
    for (&id, rows) in &world.state.pt_stickers {
        if !objects.get(&id).is_some_and(|o| is_public_zone(o.zone)) {
            continue;
        }
        for (ordinal, (ts, row)) in rows.iter().enumerate() {
            let key = EffectInstanceKey::PtSticker {
                object: id,
                ordinal,
            };
            instances.insert(
                key,
                Instance {
                    key,
                    timestamp: *ts,
                    origin: InstanceOrigin::PtSticker { object: id, row },
                },
            );
        }
    }
    for emblem in world.state.emblems.values() {
        if !used_timestamps.insert(emblem.timestamp) {
            return Err(CharacteristicInvariantError::DuplicateTimestamp(
                emblem.timestamp,
            ));
        }
        match &emblem.definition {
            crate::emblem::EmblemDefinition::Authored {
                continuous,
                static_conditions,
                ..
            } => {
                for ability in continuous {
                    if let Some(cond) = static_conditions.get(&ability.id())
                        && !static_source_condition_met(
                            cond,
                            world,
                            ObjectId::SENTINEL,
                            emblem.controller,
                            &objects,
                            &battlefield,
                        )
                    {
                        continue;
                    }
                    if matches!(ability, StaticContinuousAbility::Battlefield { .. }) {
                        let key = EffectInstanceKey::EmblemStatic {
                            emblem: emblem.id,
                            ability: ability.id(),
                        };
                        instances.insert(
                            key,
                            Instance {
                                key,
                                timestamp: emblem.timestamp,
                                origin: InstanceOrigin::EmblemStatic { emblem, ability },
                            },
                        );
                    } else {
                        emblem_rules.push((emblem.controller, ability.clone()));
                    }
                }
            }
            _ => {
                let key = EffectInstanceKey::Emblem(emblem.id);
                instances.insert(
                    key,
                    Instance {
                        key,
                        timestamp: emblem.timestamp,
                        origin: InstanceOrigin::Emblem(emblem),
                    },
                );
            }
        }
    }
    for temp in world.state.temporary_statics.values() {
        if !used_timestamps.insert(temp.timestamp) {
            return Err(CharacteristicInvariantError::DuplicateTimestamp(
                temp.timestamp,
            ));
        }
        if matches!(temp.ability, StaticContinuousAbility::Battlefield { .. }) {
            let key = EffectInstanceKey::TemporaryStatic(temp.id);
            instances.insert(
                key,
                Instance {
                    key,
                    timestamp: temp.timestamp,
                    origin: InstanceOrigin::TemporaryStatic(temp),
                },
            );
        }
    }
    let mut trace = EvaluationTrace::default();
    let mut copies: Vec<_> = world
        .state
        .effects()
        .filter(|effect| matches!(effect.parts.0.as_slice(), [ResolvedPart::Copy(_)]))
        .collect();
    copies.sort_by_key(|effect| effect.timestamp);
    for effect in copies {
        let affected: BTreeSet<_> = effect
            .affected
            .iter()
            .copied()
            .filter(|&id| {
                (battlefield.contains(&id)
                    || world.cards.get(id).is_some_and(|obj| {
                        matches!(obj.zone(), ObjectZone::Hand(_) | ObjectZone::Stack)
                    }))
                    && world.state.is_copy_effect_live_in_world(
                        effect,
                        id,
                        world.cards,
                        world.programs,
                    )
            })
            .collect();
        if !affected.is_empty() {
            trace.applied.push(AppliedComponent {
                key: EffectInstanceKey::Resolved(effect.id),
                bucket: CharacteristicBucket::Copy,
                generated: affected
                    .iter()
                    .map(|object| (*object, effect.parts.0[0].clone()))
                    .collect(),
                affected,
            });
        }
    }
    for instance in instances.values() {
        if matches!(
            instance.origin,
            InstanceOrigin::Static { .. }
                | InstanceOrigin::Emblem(_)
                | InstanceOrigin::EmblemStatic { .. }
                | InstanceOrigin::TemporaryStatic(_)
        ) {
            trace
                .bindings
                .insert(instance.key, PassBinding::NotProcessed);
        }
    }
    for current in objects.values() {
        for ability in current
            .printed_text
            .continuous
            .as_deref()
            .into_iter()
            .chain(current.printed_text.additional_battlefield_abilities.iter())
        {
            if let StaticContinuousAbility::CharacteristicDefining { id, .. } = ability {
                trace.bindings.insert(
                    EffectInstanceKey::Static {
                        source: current.object,
                        ability: *id,
                    },
                    PassBinding::NotProcessed,
                );
            }
        }
    }
    let mut granted_static_storage: Vec<(
        ObjectId,
        CharacteristicTimestamp,
        StaticContinuousAbility,
    )> = Vec::new();
    let mut granted_static_timestamps: BTreeMap<
        (ObjectId, StaticAbilityId),
        CharacteristicTimestamp,
    > = BTreeMap::new();
    for bucket in CharacteristicBucket::ALL {
        if matches!(
            bucket,
            CharacteristicBucket::Type
                | CharacteristicBucket::Color
                | CharacteristicBucket::DefinePT
        ) {
            apply_definitions(world, bucket, &battlefield, &mut objects, &mut trace)?;
        }
        // Layer 4: StaticModifierRule::NotLegendaryIfToken (e.g. Aeve, Progenitor Ooze).
        // Runs inside Layer 4 (before Layer 6 ability removal and before Layers 5-7 / Ring-bearer).
        if bucket == CharacteristicBucket::Type {
            for obj in objects.values_mut() {
                if obj.has_keyword(KeywordAbility::Rangeling) {
                    obj.current_land_subtypes
                        .extend(crate::land::LandType::ALL.iter().copied());
                }
                if obj.zone == ObjectZone::Battlefield
                    && world
                        .cards
                        .get(obj.object)
                        .is_some_and(|card| card.card_id().is_none())
                    && obj.has_battlefield_rule(|rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule:
                                    crate::characteristics::StaticModifierRule::NotLegendaryIfToken,
                                ..
                            }
                        )
                    })
                {
                    obj.current_supertypes
                        .remove(&crate::program::Supertype::Legendary);
                }
            }
        }
        if bucket == CharacteristicBucket::Color {
            // Apply StaticModifierRule::ObjectsAreTokens after Layer 4 type changes so
            // animated creatures (e.g. lands turned into creatures) are also covered.
            let mut tokenify_targets = BTreeSet::new();
            for (&src_id, source) in &objects {
                if source.zone != ObjectZone::Battlefield || source.phased_out {
                    continue;
                }
                let Some(src_ctrl) = source.controller else {
                    continue;
                };
                for ab in source.active_battlefield_rules() {
                    if let crate::characteristics::StaticContinuousAbility::Modifier {
                        rule: crate::characteristics::StaticModifierRule::ObjectsAreTokens(selector),
                        ..
                    } = ab
                    {
                        for id in select_affected(
                            selector,
                            src_id,
                            src_ctrl,
                            &objects,
                            &battlefield,
                            world.name_rules,
                            None,
                            Some(world.state),
                            Some(world.cards),
                        ) {
                            if objects
                                .get(&id)
                                .is_some_and(|o| object_within_roi(&world, src_ctrl, o))
                            {
                                tokenify_targets.insert(id);
                            }
                        }
                    }
                }
            }
            for temp in world.state.temporary_statics.values() {
                if let crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::ObjectsAreTokens(selector),
                    ..
                } = &temp.ability
                    && let Some(src_id) = temp
                        .source_object
                        .or_else(|| objects.keys().next().copied())
                {
                    for id in select_affected(
                        selector,
                        src_id,
                        temp.controller,
                        &objects,
                        &battlefield,
                        world.name_rules,
                        None,
                        Some(world.state),
                        Some(world.cards),
                    ) {
                        if objects
                            .get(&id)
                            .is_some_and(|o| object_within_roi(&world, temp.controller, o))
                        {
                            tokenify_targets.insert(id);
                        }
                    }
                }
            }
            for id in tokenify_targets {
                if let Some(obj) = objects.get_mut(&id) {
                    obj.is_token = true;
                }
            }
            // StaticModifierRule::HasAllCardNames (e.g. Omnipresent Impostor):
            // Applies in all zones for self-selectors and on battlefield for general selectors.
            let mut all_names_targets = BTreeSet::new();
            for (&src_id, source) in &objects {
                let Some(src_ctrl) = source.controller.or(Some(source.owner)) else {
                    continue;
                };
                for ab in source
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&source.printed_text.additional_battlefield_abilities)
                {
                    if let crate::characteristics::StaticContinuousAbility::Modifier {
                        rule: crate::characteristics::StaticModifierRule::HasAllCardNames(selector),
                        ..
                    } = ab
                    {
                        if selector.controller == ControllerSelector::SourceItself {
                            all_names_targets.insert(src_id);
                        } else if source.zone == ObjectZone::Battlefield
                            && (source.abilities.continuous == Some(ab.id())
                                || source
                                    .abilities
                                    .additional_battlefield_abilities
                                    .contains(&ab.id()))
                        {
                            for id in select_affected(
                                selector,
                                src_id,
                                src_ctrl,
                                &objects,
                                &battlefield,
                                world.name_rules,
                                None,
                                Some(world.state),
                                Some(world.cards),
                            ) {
                                if objects
                                    .get(&id)
                                    .is_some_and(|o| object_within_roi(&world, src_ctrl, o))
                                {
                                    all_names_targets.insert(id);
                                }
                            }
                        }
                    }
                }
            }
            for id in all_names_targets {
                if let Some(obj) = objects.get_mut(&id) {
                    obj.has_all_card_names = true;
                }
            }
        }
        // CR 702.151b / CR 613.7d: Schedule attached Reconfigure Equipment not tracked in
        // `reconfigure_effects` (e.g. attached via Ardenn or initial board state) inside the
        // Layer 4 timestamp/dependency loop at the Equipment's timestamp so earlier Layer 4
        // animation effects (like Ensoul Artifact) still order properly.
        if bucket == CharacteristicBucket::Type {
            for (&id, obj) in &objects {
                if obj.zone == ObjectZone::Battlefield
                    && obj.attached_to.is_some()
                    && !world.state.reconfigure_effects.contains_key(&id)
                    && obj.printed_text.activated.iter().any(|ab| {
                        obj.abilities.activated.contains(&ab.id)
                            && matches!(
                                ab.body.instructions.as_slice(),
                                [crate::program::Instruction::MutateObject(spec)]
                                    if matches!(
                                        spec.op,
                                        crate::toolbox::ObjectMutation::Attach(
                                            crate::toolbox::AttachOp::ToObject {
                                                ability: Some(
                                                    crate::attachment::AttachAbility::Reconfigure
                                                ),
                                                ..
                                            }
                                        )
                                    )
                            )
                    })
                {
                    let ts = world
                        .state
                        .object_timestamp(id)
                        .unwrap_or(CharacteristicTimestamp(0));
                    let ability = StaticContinuousAbility::Battlefield {
                        id: StaticAbilityId(u64::MAX - 1),
                        selector: PermanentSelector {
                            controller: ControllerSelector::SourceItself,
                            ..PermanentSelector::default()
                        },
                        parts: StaticParts(vec![StaticPart::Type(StaticTypeChange {
                            supertypes: TypeOperation::Keep,
                            types: TypeOperation::Remove(BTreeSet::from([CardType::Creature])),
                            subtypes: SubtypeOperation::Keep,
                            land_subtypes: SubtypeOperation::Keep,
                        })]),
                    };
                    let key = EffectInstanceKey::Static {
                        source: id,
                        ability: ability.id(),
                    };
                    trace
                        .bindings
                        .entry(key)
                        .or_insert(PassBinding::NotProcessed);
                    granted_static_storage.push((id, ts, ability));
                }
            }
        }
        let mut remaining: BTreeMap<_, _> = instances
            .iter()
            .filter(|(_, instance)| instance.contains_bucket(bucket))
            .map(|(key, instance)| (*key, *instance))
            .collect();
        let mut scheduled_granted_keys: BTreeSet<(ObjectId, StaticAbilityId)> = BTreeSet::new();
        for (storage_index, (source, timestamp, ability)) in
            granted_static_storage.iter().enumerate()
        {
            let has_bucket = match ability {
                StaticContinuousAbility::Battlefield { parts, .. } => {
                    parts.0.iter().any(|part| part.bucket() == bucket)
                }
                _ => false,
            };
            scheduled_granted_keys.insert((*source, ability.id()));
            if has_bucket {
                let key = EffectInstanceKey::Static {
                    source: *source,
                    ability: ability.id(),
                };
                remaining.insert(
                    key,
                    Instance {
                        key,
                        timestamp: *timestamp,
                        origin: InstanceOrigin::GrantedStatic {
                            source: *source,
                            storage_index,
                        },
                    },
                );
            }
        }
        fn resolve_inst<'a>(
            inst: Instance<'a>,
            storage: &'a [(ObjectId, CharacteristicTimestamp, StaticContinuousAbility)],
        ) -> Instance<'a> {
            match inst.origin {
                InstanceOrigin::GrantedStatic {
                    source,
                    storage_index,
                } => Instance {
                    key: inst.key,
                    timestamp: inst.timestamp,
                    origin: InstanceOrigin::Static {
                        source,
                        ability: &storage[storage_index].2,
                    },
                },
                _ => inst,
            }
        }
        while !remaining.is_empty() {
            let generated: BTreeMap<_, _> = remaining
                .iter()
                .map(|(key, instance)| {
                    generate(
                        world,
                        resolve_inst(*instance, &granted_static_storage),
                        bucket,
                        &objects,
                        &battlefield,
                        &trace.bindings,
                        world.name_rules,
                    )
                    .map(|component| (*key, component))
                })
                .collect::<Result<_, _>>()?;
            let mut original_waits = BTreeSet::new();
            if remaining.len() > 1 {
                for b_key in remaining.keys() {
                    let b_comp = &generated[b_key];
                    if b_comp.generated.is_empty() {
                        continue;
                    }
                    let saved: Vec<(ObjectId, ObjectCharacteristics)> = b_comp
                        .generated
                        .keys()
                        .filter_map(|id| objects.get(id).cloned().map(|prev| (*id, prev)))
                        .collect();
                    apply(
                        b_comp,
                        &mut objects,
                        &world.state.speed,
                        CharacteristicTimestamp(0),
                        None,
                    );
                    let mut err = None;
                    for (a_key, a) in &remaining {
                        if a_key == b_key {
                            continue;
                        }
                        match generate(
                            world,
                            resolve_inst(*a, &granted_static_storage),
                            bucket,
                            &objects,
                            &battlefield,
                            &trace.bindings,
                            world.name_rules,
                        ) {
                            Ok(after) => {
                                let subtype_retention_dep = bucket == CharacteristicBucket::Type
                                    && layer4_subtype_retention_depends(
                                        &generated[a_key],
                                        &saved,
                                        &objects,
                                    );
                                if !generated[a_key].same_semantics(&after) || subtype_retention_dep
                                {
                                    original_waits.insert(ComponentWait {
                                        waiting: *a_key,
                                        prerequisite: *b_key,
                                    });
                                }
                            }
                            Err(e) => {
                                err = Some(e);
                                break;
                            }
                        }
                    }
                    for (id, prev) in saved {
                        objects.insert(id, prev);
                    }
                    if let Some(e) = err {
                        return Err(e);
                    }
                }
            }
            let timestamps: BTreeMap<_, _> = remaining
                .iter()
                .map(|(key, instance)| (*key, instance.timestamp))
                .collect();
            let selection = ordering::select(&timestamps, &original_waits)?;
            let component = &generated[&selection.chosen];
            let mut generation_order: Vec<_> = generated.values().cloned().collect();
            generation_order.sort_by_key(|component| timestamps[&component.key]);
            trace.selections.push(ComponentSelection {
                bucket,
                generated: generation_order,
                original_waits,
                strongly_connected: selection.strongly_connected,
                derived_timestamp_waits: selection.derived_timestamp_waits,
                retained_outside_waits: selection.retained_outside_waits,
                eligible: selection.eligible,
                chosen: selection.chosen,
            });
            if component.present {
                if let Some(binding) = trace.bindings.get_mut(&component.key)
                    && matches!(binding, PassBinding::NotProcessed)
                {
                    *binding = PassBinding::Processed(component.affected.clone());
                }
                apply(
                    component,
                    &mut objects,
                    &world.state.speed,
                    timestamps[&selection.chosen],
                    Some(&mut granted_static_timestamps),
                );
                trace.applied.push(AppliedComponent {
                    key: component.key,
                    bucket,
                    affected: component.affected.clone(),
                    generated: component.generated.clone(),
                });
                // CR 613.7b / 613.8: Discover static abilities newly granted in Layer 6 and
                // schedule them directly into `remaining` so they compete with ability-removing
                // effects (e.g. Dress Down, Humility) in exact timestamp and dependency order.
                if bucket == CharacteristicBucket::Abilities {
                    for &id in component.generated.keys() {
                        let Some(obj) = objects.get(&id) else {
                            continue;
                        };
                        let host_ts = world
                            .state
                            .object_timestamp(id)
                            .unwrap_or(CharacteristicTimestamp(0));
                        for ability in &obj.printed_text.additional_battlefield_abilities {
                            if super::world_eval::is_granted_static_id(ability.id())
                                && obj
                                    .abilities
                                    .additional_battlefield_abilities
                                    .contains(&ability.id())
                                && matches!(ability, StaticContinuousAbility::Battlefield { .. })
                                && scheduled_granted_keys.insert((id, ability.id()))
                            {
                                let granter_ts = granted_static_timestamps
                                    .get(&(id, ability.id()))
                                    .copied()
                                    .unwrap_or(CharacteristicTimestamp(0));
                                let effective_ts = host_ts.max(granter_ts);
                                let key = EffectInstanceKey::Static {
                                    source: id,
                                    ability: ability.id(),
                                };
                                trace
                                    .bindings
                                    .entry(key)
                                    .or_insert(PassBinding::NotProcessed);
                                let storage_index = granted_static_storage.len();
                                granted_static_storage.push((id, effective_ts, ability.clone()));
                                if let StaticContinuousAbility::Battlefield { parts, .. } = ability
                                    && parts.0.iter().any(|part| {
                                        part.bucket() == CharacteristicBucket::Abilities
                                    })
                                {
                                    remaining.insert(
                                        key,
                                        Instance {
                                            key,
                                            timestamp: effective_ts,
                                            origin: InstanceOrigin::GrantedStatic {
                                                source: id,
                                                storage_index,
                                            },
                                        },
                                    );
                                }
                            }
                        }
                    }
                }
            }
            remaining.remove(&selection.chosen);
        }
        if bucket == CharacteristicBucket::Type {
            let outlaw_types: Vec<spellwake_contracts::creature_types::CreatureTypeId> =
                ["Assassin", "Mercenary", "Pirate", "Rogue", "Warlock"]
                    .iter()
                    .filter_map(|label| world.vocabulary.resolve_label(label))
                    .collect();
            for obj in objects.values_mut() {
                obj.is_outlaw = outlaw_types
                    .iter()
                    .any(|ct| obj.current_creature_subtypes.contains(ct));
            }
        }
        if bucket == CharacteristicBucket::Abilities {
            // Thoughtweft: each creature you control with thoughtweft has all printed keyword
            // abilities of other creatures you control with thoughtweft.
            let mut by_controller: BTreeMap<SeatId, Vec<(ObjectId, BTreeSet<KeywordAbility>)>> =
                BTreeMap::new();
            for obj in objects.values() {
                if obj.zone == ObjectZone::Battlefield
                    && obj.is_creature()
                    && obj.has_keyword(KeywordAbility::Thoughtweft)
                    && let Some(ctrl) = obj.controller
                {
                    let printed: BTreeSet<KeywordAbility> = obj
                        .printed_text
                        .printed_keywords
                        .iter()
                        .copied()
                        .filter(|kw| *kw != KeywordAbility::Thoughtweft)
                        .collect();
                    by_controller
                        .entry(ctrl)
                        .or_default()
                        .push((obj.object, printed));
                }
            }
            for members in by_controller.values() {
                if members.len() < 2 {
                    continue;
                }
                for (target_id, _) in members {
                    if let Some(target_obj) = objects.get_mut(target_id) {
                        for (other_id, other_kws) in members {
                            if other_id != target_id {
                                target_obj.keywords.extend(other_kws.iter().copied());
                            }
                        }
                    }
                }
            }
        }
        if bucket == CharacteristicBucket::Text {
            let mut text_box_replaced: BTreeMap<ObjectId, (CharacteristicTimestamp, bool)> =
                BTreeMap::new();
            for applied in &trace.applied {
                if applied.bucket != CharacteristicBucket::Text {
                    continue;
                }
                let eff_ts = instances
                    .get(&applied.key)
                    .map(|i| i.timestamp)
                    .unwrap_or(CharacteristicTimestamp(0));
                for (obj_id, part) in &applied.generated {
                    let is_box_swap = matches!(
                        part,
                        ResolvedPart::WordTextChange(
                            super::types::WordTextChange::ReplaceTextBox(_)
                                | super::types::WordTextChange::AddTextBox(_)
                        )
                    );
                    let is_word_rewrite = matches!(
                        part,
                        ResolvedPart::WordTextChange(
                            super::types::WordTextChange::Color { .. }
                                | super::types::WordTextChange::AllColorsTo(_)
                                | super::types::WordTextChange::BasicLandType { .. }
                                | super::types::WordTextChange::SwapPlusMinus
                                | super::types::WordTextChange::AdjustNumber { .. }
                        )
                    );
                    if is_box_swap || is_word_rewrite {
                        text_box_replaced
                            .entry(*obj_id)
                            .and_modify(|(ts, swapped)| {
                                if is_box_swap {
                                    *ts = (*ts).max(eff_ts);
                                    *swapped = true;
                                }
                            })
                            .or_insert((eff_ts, is_box_swap));
                    }
                }
            }
            if !text_box_replaced.is_empty() {
                instances.retain(|key, _| {
                    !matches!(
                        key,
                        EffectInstanceKey::Static { source, .. }
                            if text_box_replaced.contains_key(source)
                    )
                });
                for (&id, &(effect_ts, is_box_swap)) in &text_box_replaced {
                    if is_box_swap && let Some(obj) = objects.get_mut(&id) {
                        obj.text_box_timestamp = Some(
                            obj.text_box_timestamp
                                .map_or(effect_ts, |prev| prev.max(effect_ts)),
                        );
                    }
                    if !battlefield.contains(&id) {
                        continue;
                    }
                    let Some(obj) = objects.get(&id) else {
                        continue;
                    };
                    let host_ts = world
                        .state
                        .object_timestamp(id)
                        .unwrap_or(CharacteristicTimestamp(0));
                    // CR 613.7a: Word-only text changes (color/land/number words) modify an
                    // existing static ability without changing the permanent's timestamp.
                    // Only CR 612.5 text-box replacement/addition updates timestamp to effect_ts.
                    let effective_ts = if is_box_swap {
                        host_ts.max(effect_ts)
                    } else {
                        host_ts
                    };
                    for ability in obj
                        .printed_text
                        .continuous
                        .as_deref()
                        .into_iter()
                        .chain(&obj.printed_text.additional_battlefield_abilities)
                    {
                        let active = obj.abilities.continuous == Some(ability.id())
                            || obj
                                .abilities
                                .additional_battlefield_abilities
                                .contains(&ability.id());
                        if active && matches!(ability, StaticContinuousAbility::Battlefield { .. })
                        {
                            let key = EffectInstanceKey::Static {
                                source: id,
                                ability: ability.id(),
                            };
                            trace
                                .bindings
                                .entry(key)
                                .or_insert(PassBinding::NotProcessed);
                            granted_static_storage.push((id, effective_ts, ability.clone()));
                        }
                    }
                }
            }
            // CR 612.6 / 613.1c / 613.8a-b: Full-text text-changing static abilities
            // (e.g. Volrath's Shapeshifter) apply in Layer 3 strictly after Layer 2
            // control-changing effects and after Layer 3 CR 612.5 text-box replacement
            // effects (`ReplaceTextBox`, e.g. Deadpool exchanging text boxes), because
            // replacing a permanent's text box can remove or grant the CR 612.6 ability.
            let mut full_text_updates: Vec<(
                ObjectId,
                &Program,
                Vec<crate::activated::ActivatedAbility>,
            )> = Vec::new();
            for &id in &battlefield {
                let Some(physical) = world.cards.get(id) else {
                    continue;
                };
                if physical.face_down().is_some() {
                    continue;
                }
                let Some(obj) = objects.get(&id) else {
                    continue;
                };
                let Some(ctrl) = obj.controller else {
                    continue;
                };
                for ability in obj
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&obj.printed_text.additional_battlefield_abilities)
                {
                    let active = obj.abilities.continuous == Some(ability.id())
                        || obj
                            .abilities
                            .additional_battlefield_abilities
                            .contains(&ability.id());
                    if active
                        && let StaticContinuousAbility::DynamicCardCopy {
                            source:
                                crate::characteristics::DynamicCardCopySource::TopOfControllerGraveyardCreature,
                            mode:
                                crate::characteristics::DynamicCardCopyMode::FullText {
                                    extra_activated,
                                },
                            ..
                        } = ability
                    {
                        if let Some(top_id) = world.cards.graveyard(ctrl).first().copied()
                            && let Some(top_card) = world.cards.get(top_id)
                            && let Some(donor_program) = top_card.base_program(world.programs)
                            && donor_program.card_types.contains(&CardType::Creature)
                        {
                            full_text_updates.push((id, donor_program, extra_activated.clone()));
                        }
                        break;
                    }
                }
            }
            if !full_text_updates.is_empty() {
                let updated_ids: BTreeSet<ObjectId> =
                    full_text_updates.iter().map(|(id, _, _)| *id).collect();
                instances.retain(|key, _| {
                    !matches!(
                        key,
                        EffectInstanceKey::Static { source, .. }
                            if updated_ids.contains(source)
                    )
                });
                for (id, donor_program, extra_activated) in full_text_updates {
                    let host_ts = world
                        .state
                        .object_timestamp(id)
                        .unwrap_or(CharacteristicTimestamp(0));
                    let effective_ts =
                        text_box_replaced
                            .get(&id)
                            .copied()
                            .map_or(
                                host_ts,
                                |(ts, swapped)| {
                                    if swapped { host_ts.max(ts) } else { host_ts }
                                },
                            );
                    let donor_defined = defined(donor_program);
                    let donor_pt = donor_defined
                        .types
                        .contains(&CardType::Creature)
                        .then(|| initial_pt(id, &donor_defined));
                    if let Some(obj) = objects.get_mut(&id) {
                        let source = obj.abilities.source;
                        let card = obj.abilities.card;
                        obj.current_names = donor_defined.names.clone();
                        obj.current_types = donor_defined.types.clone();
                        obj.current_supertypes = donor_defined.supertypes.clone();
                        obj.current_creature_subtypes = donor_defined.creature_subtypes.clone();
                        obj.current_land_subtypes = donor_defined.land_subtypes.clone();
                        obj.current_planeswalker_subtypes =
                            donor_defined.planeswalker_subtypes.clone();
                        obj.current_planar_subtypes = donor_defined.planar_subtypes.clone();
                        obj.current_spell_subtypes = donor_defined.spell_subtypes.clone();
                        obj.current_artifact_subtypes = donor_defined.artifact_subtypes.clone();
                        obj.current_enchantment_subtypes =
                            donor_defined.enchantment_subtypes.clone();
                        if world.state.bestowed_auras.contains_key(&id) {
                            obj.current_enchantment_subtypes
                                .insert(crate::program::EnchantmentSubtype::Aura);
                        }
                        obj.current_colors = donor_defined.colors.clone();
                        obj.current_extra_colors = donor_defined.extra_colors.clone();
                        obj.defined = donor_defined;
                        obj.power_toughness = donor_pt;
                        if !world.state.bestowed_auras.contains_key(&id) {
                            obj.attachment_kind = donor_program
                                .permanent()
                                .and_then(|permanent| permanent.attachment.clone());
                        }
                        obj.keywords = donor_program.printed_keywords.clone();
                        obj.toxic_value = donor_program.printed_toxic.clone();
                        *obj.printed_text = PrintedText::from_program(donor_program);
                        obj.abilities = PrintedAbilityRoster {
                            entry_tap: donor_program
                                .permanent()
                                .and_then(|permanent| permanent.entry_tap),
                            attack_requirement: donor_program.attack_requirement,
                            additional_attack_requirements: donor_program
                                .additional_attack_requirements
                                .clone(),
                            combat_limits: donor_program.combat_limits,
                            entry_counter_abilities: !donor_program
                                .entry_counter_abilities
                                .is_empty(),
                            face_up: (0..donor_program.face_up_abilities.len()).collect(),
                            zone_replacements: donor_program
                                .zone_replacements
                                .iter()
                                .map(|ability| ability.id)
                                .collect(),
                            cast_abilities_removed: false,
                            layer6_all_removed: false,
                            source,
                            card,
                            mana: donor_program
                                .mana
                                .iter()
                                .map(|ability| ability.id)
                                .collect(),
                            activated: donor_program
                                .activated
                                .iter()
                                .map(|ability| ability.id)
                                .collect(),
                            triggered: donor_program
                                .triggered
                                .iter()
                                .map(|ability| ability.id)
                                .collect(),
                            continuous: donor_program
                                .continuous
                                .as_deref()
                                .map(StaticContinuousAbility::id),
                            additional_battlefield_abilities: donor_program
                                .additional_battlefield_abilities
                                .iter()
                                .map(StaticContinuousAbility::id)
                                .collect(),
                        };
                        for mut act in extra_activated {
                            while obj.abilities.activated.contains(&act.id) {
                                act.id =
                                    crate::activated::ActivatedAbilityId(act.id.0.wrapping_add(1));
                            }
                            obj.abilities.activated.push(act.id);
                            obj.printed_text.activated.push(act);
                        }
                        obj.derive_intrinsic_mana();
                        for ability in obj
                            .printed_text
                            .continuous
                            .as_deref()
                            .into_iter()
                            .chain(&obj.printed_text.additional_battlefield_abilities)
                        {
                            if matches!(ability, StaticContinuousAbility::Battlefield { .. }) {
                                let key = EffectInstanceKey::Static {
                                    source: id,
                                    ability: ability.id(),
                                };
                                trace
                                    .bindings
                                    .entry(key)
                                    .or_insert(PassBinding::NotProcessed);
                                granted_static_storage.push((id, effective_ts, ability.clone()));
                            }
                        }
                    }
                }
            }
        }
        if bucket == CharacteristicBucket::Type {
            let outlaw_types: Vec<spellwake_contracts::creature_types::CreatureTypeId> =
                ["Assassin", "Mercenary", "Pirate", "Rogue", "Warlock"]
                    .iter()
                    .filter_map(|label| world.vocabulary.resolve_label(label))
                    .collect();
            for obj in objects.values_mut() {
                obj.is_outlaw = outlaw_types
                    .iter()
                    .any(|ct| obj.current_creature_subtypes.contains(ct));
            }
        }
        if bucket == CharacteristicBucket::SetPT {
            for object in &battlefield {
                if let Some(pt) = objects
                    .get_mut(object)
                    .and_then(|object| object.power_toughness.as_mut())
                {
                    for (kind, counts) in &world.state.named_counters {
                        if let Some(cnt) = counts.get(object)
                            && cnt.is_positive()
                        {
                            match *kind {
                                crate::effects::CounterKind::BasePower(power) => {
                                    pt.derived.power = i64::from(power).into();
                                    pt.half_power = false;
                                }
                                crate::effects::CounterKind::BaseToughness(toughness) => {
                                    pt.derived.toughness = i64::from(toughness).into();
                                    pt.half_toughness = false;
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        if bucket == CharacteristicBucket::ModifyPT {
            for object in &battlefield {
                if let Some(pt) = objects
                    .get_mut(object)
                    .and_then(|object| object.power_toughness.as_mut())
                {
                    let counters = world.state.counters(*object);
                    let before = pt.derived.clone();
                    let difference = counters.plus_one.minus(&counters.minus_one);
                    pt.derived.power = pt.derived.power.plus(&difference);
                    pt.derived.toughness = pt.derived.toughness.plus(&difference);
                    for (kind, counts) in &world.state.named_counters {
                        if let crate::effects::CounterKind::PtDelta { power, toughness } = *kind
                            && let Some(cnt) = counts.get(object)
                            && cnt.is_positive()
                        {
                            let dp = cnt.times(&i64::from(power).into());
                            let dt = cnt.times(&i64::from(toughness).into());
                            pt.derived.power = pt.derived.power.plus(&dp);
                            pt.derived.toughness = pt.derived.toughness.plus(&dt);
                        }
                    }
                    if counters.plus_one.is_positive() || counters.minus_one.is_positive() {
                        trace.counter_applications.push(CounterApplication {
                            object: *object,
                            after_components: trace.applied.len(),
                            counters,
                            before,
                            after: pt.derived.clone(),
                        });
                    }
                }
            }
        }
    }
    // Disable any conditional static battlefield (or active plane) rule whose ConditionExpr is not met.
    let mut disabled_statics: Vec<(ObjectId, StaticAbilityId)> = Vec::new();
    for o in objects.values() {
        let is_active_plane =
            o.zone == ObjectZone::Command && world.active_planes.contains(&o.object);
        if (o.zone != ObjectZone::Battlefield && !is_active_plane)
            || o.printed_text.static_conditions.is_empty()
        {
            continue;
        }
        let ctrl_opt = if is_active_plane {
            Some(o.controller.unwrap_or(world.active_player))
        } else {
            o.controller
        };
        for (id, cond) in &o.printed_text.static_conditions {
            let met = ctrl_opt.is_some_and(|ctrl| {
                static_source_condition_met(cond, world, o.object, ctrl, &objects, &battlefield)
            });
            if !met {
                disabled_statics.push((o.object, *id));
            }
        }
    }
    for (obj_id, static_id) in disabled_statics {
        if let Some(o) = objects.get_mut(&obj_id) {
            if o.abilities.continuous == Some(static_id) {
                o.abilities.continuous = None;
            }
            o.abilities
                .additional_battlefield_abilities
                .retain(|id| *id != static_id);
        }
    }
    // Stamp selector-driven static restriction flags after conditional statics are resolved.
    let mut player_targeting_restrictions: Vec<(
        SeatId,
        crate::program::PlayerRelation,
        bool,
        bool,
    )> = Vec::new();
    {
        use crate::characteristics::StaticRestriction;
        enum RestrictionFlag {
            IgnoreHexproof {
                seat: Option<SeatId>,
                include_shroud: bool,
            },
            ActivateAsHaste,
            CannotBeSacrificed,
            CantBeBeamedUp,
            CantBeBeamedUpForGranted,
            TriggeredAbilitiesCantCauseSacrificeOrExile {
                controller: SeatId,
                include_exile: bool,
            },
            ControllerEffectsCantAffect {
                controller: SeatId,
                cant_destroy: bool,
                cant_exile: bool,
                cant_target: bool,
                cant_sacrifice: bool,
            },
            CannotBeUntapped,
            CantBeTargetedBy {
                auras_only: bool,
                colors: crate::program::ColorMask,
                spells_only: bool,
            },
            CantBeTargetedByExtended {
                source_id: ObjectId,
                any_spell: bool,
                any_activated_ability: bool,
                non_colors: crate::program::ColorMask,
                opponent_non_colors: crate::program::ColorMask,
                opponent_spells_of_colors: crate::program::ColorMask,
                other_auras: bool,
                cant_be_enchanted: bool,
                cant_be_equipped: bool,
            },
        }
        let mut stamped: Vec<(ObjectId, RestrictionFlag)> = Vec::new();
        let collect_restriction = |source_id: ObjectId,
                                   ctrl: SeatId,
                                   rule: &StaticRestriction,
                                   stamped: &mut Vec<(ObjectId, RestrictionFlag)>,
                                   player_targeting_restrictions: &mut Vec<(
            SeatId,
            crate::program::PlayerRelation,
            bool,
            bool,
        )>| {
            let (selector, kind) = match rule {
                StaticRestriction::IgnoreOpponentsHexproof {
                    selector: sel,
                    include_shroud,
                    all_players,
                } => (
                    sel.as_ref(),
                    RestrictionFlag::IgnoreHexproof {
                        seat: (!*all_players).then_some(ctrl),
                        include_shroud: *include_shroud,
                    },
                ),
                StaticRestriction::ActivateAbilitiesAsThoughHaste(sel) => {
                    (sel.as_ref(), RestrictionFlag::ActivateAsHaste)
                }
                StaticRestriction::CannotBeSacrificed(sel) => {
                    (sel.as_ref(), RestrictionFlag::CannotBeSacrificed)
                }
                StaticRestriction::CantBeBeamedUp(sel) => {
                    (sel.as_ref(), RestrictionFlag::CantBeBeamedUp)
                }
                StaticRestriction::CantBeBeamedUpForGranted(sel) => {
                    (sel.as_ref(), RestrictionFlag::CantBeBeamedUpForGranted)
                }
                StaticRestriction::TriggeredAbilitiesCantCauseSacrificeOrExile {
                    selector: sel,
                    include_exile,
                } => (
                    sel.as_ref(),
                    RestrictionFlag::TriggeredAbilitiesCantCauseSacrificeOrExile {
                        controller: ctrl,
                        include_exile: *include_exile,
                    },
                ),
                StaticRestriction::ControllerEffectsCantAffect {
                    selector: sel,
                    cant_destroy,
                    cant_exile,
                    cant_target,
                    cant_sacrifice,
                } => (
                    sel.as_ref(),
                    RestrictionFlag::ControllerEffectsCantAffect {
                        controller: ctrl,
                        cant_destroy: *cant_destroy,
                        cant_exile: *cant_exile,
                        cant_target: *cant_target,
                        cant_sacrifice: *cant_sacrifice,
                    },
                ),
                StaticRestriction::CannotBeUntapped(sel) => {
                    (sel.as_ref(), RestrictionFlag::CannotBeUntapped)
                }
                StaticRestriction::CantBeTargetedBy {
                    selector: sel,
                    auras_only,
                    colors,
                    spells_only,
                } => (
                    sel.as_ref(),
                    RestrictionFlag::CantBeTargetedBy {
                        auras_only: *auras_only,
                        colors: *colors,
                        spells_only: *spells_only,
                    },
                ),
                StaticRestriction::CantBeTargetedByExtended {
                    selector: sel,
                    any_spell,
                    any_activated_ability,
                    players,
                    non_colors,
                    opponent_non_colors,
                    opponent_spells_of_colors,
                    other_auras,
                    cant_be_enchanted,
                    cant_be_equipped,
                    ..
                } => {
                    if let Some(rel) = *players {
                        player_targeting_restrictions.push((
                            ctrl,
                            rel,
                            *any_spell,
                            *any_activated_ability,
                        ));
                    }
                    (
                        sel.as_ref(),
                        RestrictionFlag::CantBeTargetedByExtended {
                            source_id,
                            any_spell: *any_spell,
                            any_activated_ability: *any_activated_ability,
                            non_colors: *non_colors,
                            opponent_non_colors: *opponent_non_colors,
                            opponent_spells_of_colors: *opponent_spells_of_colors,
                            other_auras: *other_auras,
                            cant_be_enchanted: *cant_be_enchanted,
                            cant_be_equipped: *cant_be_equipped,
                        },
                    )
                }
                _ => return,
            };
            let mut affected = select_affected(
                selector,
                source_id,
                ctrl,
                &objects,
                &battlefield,
                world.name_rules,
                world.combat,
                Some(world.state),
                Some(world.cards),
            );
            if world.state.range_of_influence.is_some() {
                affected.retain(|id| {
                    objects
                        .get(id)
                        .is_some_and(|o| object_within_roi(&world, ctrl, o))
                });
            }
            for target_id in affected {
                let flag = match kind {
                    RestrictionFlag::IgnoreHexproof {
                        seat,
                        include_shroud,
                    } => RestrictionFlag::IgnoreHexproof {
                        seat,
                        include_shroud,
                    },
                    RestrictionFlag::ActivateAsHaste => RestrictionFlag::ActivateAsHaste,
                    RestrictionFlag::CannotBeSacrificed => RestrictionFlag::CannotBeSacrificed,
                    RestrictionFlag::CantBeBeamedUp => RestrictionFlag::CantBeBeamedUp,
                    RestrictionFlag::CantBeBeamedUpForGranted => {
                        RestrictionFlag::CantBeBeamedUpForGranted
                    }
                    RestrictionFlag::TriggeredAbilitiesCantCauseSacrificeOrExile {
                        controller,
                        include_exile,
                    } => RestrictionFlag::TriggeredAbilitiesCantCauseSacrificeOrExile {
                        controller,
                        include_exile,
                    },
                    RestrictionFlag::ControllerEffectsCantAffect {
                        controller,
                        cant_destroy,
                        cant_exile,
                        cant_target,
                        cant_sacrifice,
                    } => RestrictionFlag::ControllerEffectsCantAffect {
                        controller,
                        cant_destroy,
                        cant_exile,
                        cant_target,
                        cant_sacrifice,
                    },
                    RestrictionFlag::CannotBeUntapped => RestrictionFlag::CannotBeUntapped,
                    RestrictionFlag::CantBeTargetedBy {
                        auras_only,
                        colors,
                        spells_only,
                    } => RestrictionFlag::CantBeTargetedBy {
                        auras_only,
                        colors,
                        spells_only,
                    },
                    RestrictionFlag::CantBeTargetedByExtended {
                        source_id,
                        any_spell,
                        any_activated_ability,
                        non_colors,
                        opponent_non_colors,
                        opponent_spells_of_colors,
                        other_auras,
                        cant_be_enchanted,
                        cant_be_equipped,
                    } => RestrictionFlag::CantBeTargetedByExtended {
                        source_id,
                        any_spell,
                        any_activated_ability,
                        non_colors,
                        opponent_non_colors,
                        opponent_spells_of_colors,
                        other_auras,
                        cant_be_enchanted,
                        cant_be_equipped,
                    },
                };
                stamped.push((target_id, flag));
            }
        };
        for source in objects.values() {
            if source.zone != ObjectZone::Battlefield || source.phased_out {
                continue;
            }
            let Some(ctrl) = source.controller else {
                continue;
            };
            for ability in source
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&source.printed_text.additional_battlefield_abilities)
            {
                let active = source.abilities.continuous == Some(ability.id())
                    || source
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ability.id());
                if !active {
                    continue;
                }
                if let StaticContinuousAbility::Restriction { rule, .. } = ability {
                    collect_restriction(
                        source.object,
                        ctrl,
                        rule,
                        &mut stamped,
                        &mut player_targeting_restrictions,
                    );
                }
            }
            for rule in &source.granted_restrictions {
                collect_restriction(
                    source.object,
                    ctrl,
                    rule,
                    &mut stamped,
                    &mut player_targeting_restrictions,
                );
            }
        }
        for temp in world.state.temporary_statics.values() {
            if let StaticContinuousAbility::Restriction { rule, .. } = &temp.ability {
                let src_id = temp.source_object.unwrap_or(ObjectId::SENTINEL);
                collect_restriction(
                    src_id,
                    temp.controller,
                    rule,
                    &mut stamped,
                    &mut player_targeting_restrictions,
                );
            }
        }
        for (target_id, flag) in stamped {
            if let Some(target) = objects.get_mut(&target_id) {
                match flag {
                    RestrictionFlag::IgnoreHexproof {
                        seat,
                        include_shroud,
                    } => match seat {
                        Some(seat) => {
                            target.hexproof_ignored_by.insert(seat);
                            if include_shroud {
                                target.shroud_ignored_by.insert(seat);
                            }
                        }
                        None => {
                            for &participant in world.participants {
                                target.hexproof_ignored_by.insert(participant);
                                if include_shroud {
                                    target.shroud_ignored_by.insert(participant);
                                }
                            }
                        }
                    },
                    RestrictionFlag::ActivateAsHaste => {
                        target.activate_as_though_haste = true;
                    }
                    RestrictionFlag::CannotBeSacrificed => {
                        target.cannot_be_sacrificed = true;
                    }
                    RestrictionFlag::CantBeBeamedUp => {
                        target.cant_be_beamed_up = true;
                    }
                    RestrictionFlag::CantBeBeamedUpForGranted => {
                        target.cant_be_beamed_up_for_granted = true;
                    }
                    RestrictionFlag::TriggeredAbilitiesCantCauseSacrificeOrExile {
                        controller,
                        include_exile,
                    } => {
                        let entry = target
                            .triggered_abilities_cant_cause_sacrifice_or_exile
                            .entry(controller)
                            .or_insert(false);
                        *entry |= include_exile;
                    }
                    RestrictionFlag::ControllerEffectsCantAffect {
                        controller,
                        cant_destroy,
                        cant_exile,
                        cant_target,
                        cant_sacrifice,
                    } => {
                        let entry = target
                            .controller_effects_cant_affect
                            .entry(controller)
                            .or_insert((false, false, false, false));
                        entry.0 |= cant_destroy;
                        entry.1 |= cant_exile;
                        entry.2 |= cant_target;
                        entry.3 |= cant_sacrifice;
                        if cant_target {
                            target.cannot_be_targeted_by_players.insert(controller);
                        }
                    }
                    RestrictionFlag::CannotBeUntapped => {
                        target.cannot_be_untapped = true;
                    }
                    RestrictionFlag::CantBeTargetedBy {
                        auras_only,
                        colors,
                        spells_only,
                    } => {
                        if auras_only {
                            target.cannot_be_targeted_by_auras = true;
                        }
                        if spells_only {
                            target.cannot_be_targeted_by_spells_of_colors =
                                target.cannot_be_targeted_by_spells_of_colors.union(colors);
                        } else {
                            target.cannot_be_targeted_by_colors =
                                target.cannot_be_targeted_by_colors.union(colors);
                        }
                    }
                    RestrictionFlag::CantBeTargetedByExtended {
                        source_id,
                        any_spell,
                        any_activated_ability,
                        non_colors,
                        opponent_non_colors,
                        opponent_spells_of_colors,
                        other_auras,
                        cant_be_enchanted,
                        cant_be_equipped,
                    } => {
                        if any_spell {
                            target.cannot_be_targeted_by_spells = true;
                        }
                        if any_activated_ability {
                            target.cannot_be_targeted_by_activated_abilities = true;
                        }
                        if !non_colors.is_empty() {
                            target.cannot_be_targeted_by_non_colors.push(non_colors);
                        }
                        if !opponent_non_colors.is_empty() {
                            target
                                .cannot_be_targeted_by_opponent_non_colors
                                .push(opponent_non_colors);
                        }
                        target.cannot_be_targeted_by_opponent_spells_of_colors = target
                            .cannot_be_targeted_by_opponent_spells_of_colors
                            .union(opponent_spells_of_colors);
                        if other_auras {
                            target.cannot_be_enchanted_by_other_auras.insert(source_id);
                        }
                        if cant_be_enchanted {
                            target.cannot_be_enchanted = true;
                        }
                        if cant_be_equipped {
                            target.cannot_be_equipped = true;
                        }
                    }
                }
            }
        }
    }
    // CR 701.60c + CR 613.1f: A suspected permanent has menace and "This creature can't block"
    // unless Layer 6 ability-removal (e.g. Dress Down / Humility) removed all abilities.
    for (&suspect_id, count) in &world.state.suspect_counters {
        if count.is_positive()
            && let Some(creature) = objects.get_mut(&suspect_id)
            && creature.zone == ObjectZone::Battlefield
            && creature.is_creature()
            && !creature.abilities.layer6_all_removed
        {
            if !creature
                .suppressed_keywords
                .contains(&KeywordAbility::Menace)
            {
                creature.keywords.insert(KeywordAbility::Menace);
            }
            creature
                .blocking_restrictions
                .push(BlockingRestriction::CannotBlock);
        }
    }
    // CR 701.52a/c Ring-bearer designation and level 1: legendary and cannot be blocked by greater power.
    for (&seat, &bearer_id) in &world.state.ring_bearer {
        if let Some(bearer) = objects.get_mut(&bearer_id)
            && bearer.zone == ObjectZone::Battlefield
            && bearer.controller == Some(seat)
        {
            bearer.is_ring_bearer = true;
            if world.state.ring_level.get(&seat).copied().unwrap_or(0) >= 1 {
                bearer
                    .current_supertypes
                    .insert(crate::program::Supertype::Legendary);
                bearer
                    .blocking_restrictions
                    .push(BlockingRestriction::CannotBeBlockedByGreaterPower);
            }
        }
    }
    // Graveyard grants use each source's final controller and active ability roster.
    let encore_grants = objects
        .values()
        .filter(|o| o.zone == ObjectZone::Battlefield)
        .flat_map(|source| {
            source
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&source.printed_text.additional_battlefield_abilities)
                    .filter_map(move |rule| {
                        let crate::characteristics::StaticContinuousAbility::CastPermission {
                            id,
                            permission:
                                crate::characteristics::CastPermissionRule::GraveyardSubtypeEncore(
                                    subtype,
                                ),
                        } = rule
                        else {
                            return None;
                        };
                        (source.abilities.continuous == Some(*id)
                            || source
                                .abilities
                                .additional_battlefield_abilities
                                .contains(id))
                        .then(|| {
                            Some((
                                source.controller?,
                                *subtype,
                                EffectInstanceKey::Static {
                                    source: source.object,
                                    ability: *id,
                                },
                            ))
                        })
                        .flatten()
                    })
        })
        .collect::<Vec<_>>();
    for (controller, subtype, grant) in encore_grants {
        for recipient in objects.values_mut().filter(|o| {
            o.zone == ObjectZone::Graveyard(controller)
                && o.is_creature()
                && o.current_creature_subtypes.contains(&subtype)
        }) {
            let physical = world.cards.get(recipient.object).ok_or(
                CharacteristicInvariantError::MissingDefinition(recipient.object),
            )?;
            let mana_value = physical
                .base_program(world.programs)
                .ok_or(CharacteristicInvariantError::MissingDefinition(
                    recipient.object,
                ))?
                .mana_value();
            let mut price = crate::mana::ManaCost::free();
            price.generic = mana_value;
            recipient.granted_activated.insert(
                grant,
                crate::activated::ActivatedAbility {
                    id: crate::activated::ActivatedAbilityId(0),
                    mana_cost: price,
                    source_cost: crate::activated::SourceCost::Exile {
                        tap_source: false,
                        from_graveyard: true,
                    },
                    body: crate::program::ExecutableBody::new(
                        crate::program::BodyTarget::None,
                        vec![crate::program::Instruction::StackOp(Box::new(
                            crate::toolbox::StackOpSpec::encore(),
                        ))],
                    ),
                },
            );
        }
    }
    let mut graveyard_keyword_grants = Vec::new();
    for source in objects.values() {
        let is_active_plane =
            source.zone == ObjectZone::Command && world.active_planes.contains(&source.object);
        if (source.zone != ObjectZone::Battlefield || source.phased_out) && !is_active_plane {
            continue;
        }
        let Some(source_ctrl) = (if is_active_plane {
            Some(world.active_player)
        } else {
            source.controller
        }) else {
            continue;
        };
        for rule in source
            .printed_text
            .continuous
            .as_deref()
            .into_iter()
            .chain(&source.printed_text.additional_battlefield_abilities)
        {
            let crate::characteristics::StaticContinuousAbility::CastPermission {
                id,
                permission:
                    crate::characteristics::CastPermissionRule::GrantSpellAbility {
                        any_player,
                        matching,
                        grant,
                    },
            } = rule
            else {
                continue;
            };
            if matching.cast_zone != crate::program::SpellCastZoneFilter::Graveyard {
                continue;
            }
            let (is_unearth, cost_opt) = match grant.as_ref() {
                crate::characteristics::GrantedSpellKeyword::Embalm(cost) => (false, cost),
                crate::characteristics::GrantedSpellKeyword::Unearth(cost) => (true, cost),
                _ => continue,
            };
            let active = is_active_plane
                || source.abilities.continuous == Some(*id)
                || source
                    .abilities
                    .additional_battlefield_abilities
                    .contains(id);
            if !active {
                continue;
            }
            if let Some(cond) = source.printed_text.static_conditions.get(id)
                && !static_source_condition_met(
                    cond,
                    world,
                    source.object,
                    source_ctrl,
                    &objects,
                    &BTreeSet::new(),
                )
            {
                continue;
            }
            graveyard_keyword_grants.push((
                source.object,
                source_ctrl,
                *any_player,
                matching.object,
                is_unearth,
                cost_opt.clone(),
                EffectInstanceKey::Static {
                    source: source.object,
                    ability: *id,
                },
            ));
        }
    }
    let zombie_type_id = world.vocabulary.resolve_label("Zombie");
    for (source_id, controller, any_player, object_filter, is_unearth, cost_opt, grant) in
        graveyard_keyword_grants
    {
        let matching_ids: Vec<ObjectId> = {
            let world_ctx = super::WorldEvalCtx {
                active_player: world.active_player,
                step: world.step,
                participants: world.participants,
                life: world.life,
                combat: world.combat,
                cards: world.cards,
                programs: world.programs,
                state: world.state,
                objects: &objects,
                source: source_id,
                controller,
                name_rules: world.name_rules,
                trigger_subject: None,
                related_player: None,
                defending_player: None,
                mana: Some(world.mana),
            };
            objects
                .values()
                .filter(|o| {
                    let ObjectZone::Graveyard(owner) = o.zone else {
                        return false;
                    };
                    (any_player || owner == controller)
                        && super::world_eval::matches_world_object_filter(
                            &world_ctx,
                            object_filter,
                            o,
                        )
                })
                .map(|o| o.object)
                .collect()
        };
        for recipient_id in matching_ids {
            let physical = world.cards.get(recipient_id).ok_or(
                CharacteristicInvariantError::MissingDefinition(recipient_id),
            )?;
            let base = physical.base_program(world.programs).ok_or(
                CharacteristicInvariantError::MissingDefinition(recipient_id),
            )?;
            // CR 118.6: cards with no printed mana cost have an unpayable embalm/unearth cost
            // when the granted cost equals the card's mana cost.
            let Some(mana_cost) = cost_opt
                .clone()
                .or_else(|| base.printed_mana_cost().cloned())
            else {
                continue;
            };
            let hybrid_symbols = if cost_opt.is_none() {
                base.hybrid_symbols.clone()
            } else {
                Vec::new()
            };
            let ability = if is_unearth {
                crate::activated::ActivatedAbility::unearth(
                    crate::activated::ActivatedAbilityId(0),
                    mana_cost,
                )
            } else {
                let mut extra_subtypes = BTreeSet::new();
                if let Some(zt) = zombie_type_id {
                    extra_subtypes.insert(zt);
                }
                crate::activated::ActivatedAbility {
                    id: crate::activated::ActivatedAbilityId(0),
                    mana_cost,
                    source_cost: crate::activated::SourceCost::Exile {
                        tap_source: false,
                        from_graveyard: true,
                    },
                    body: crate::program::ExecutableBody::new(
                        crate::program::BodyTarget::None,
                        vec![crate::program::Instruction::MutateObject(Box::new(
                            crate::toolbox::MutateObjectSpec::create_token_copy(
                                crate::toolbox::ObjectQuery::Source,
                                Box::new(crate::toolbox::TokenCopySpec {
                                    count: crate::program::ValueExpr::literal(1),
                                    recipients: crate::token::TokenRecipients::Controller,
                                    enters_tapped: false,
                                    enters_attacking: false,
                                    haste: false,
                                    sacrifice_at_end_step: false,
                                    exile_at_end_step: false,
                                    nonlegendary: false,
                                    extra_types: BTreeSet::new(),
                                    extra_subtypes,
                                    extra_keywords: BTreeSet::new(),
                                    override_pt: None,
                                    extra_colors: BTreeSet::new(),
                                    override_colors: Some(BTreeSet::from([Color::White])),
                                    strip_mana_cost: true,
                                    defender_scope: crate::token::AttackingDefenderScope::AnyLegal,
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
                                    attach_to: None,
                                    mod_ext: crate::toolbox::TokenCopyModification {
                                        from_embalm: true,
                                        ..crate::toolbox::TokenCopyModification::default()
                                    },
                                }),
                            ),
                        ))],
                    ),
                }
            };
            if let Some(recipient) = objects.get_mut(&recipient_id) {
                recipient.granted_activated.insert(grant, ability);
                recipient.inherited_activation_terms.insert(
                    grant,
                    super::ActivationTerms {
                        oracle_text: None,
                        restriction: Some(crate::activated::ActivationRestriction::Sorcery),
                        loyalty: None,
                        variable_loyalty: false,
                        extra_costs: Vec::new(),
                        hybrid_symbols,
                        cost_reduction: None,
                        x_mana_symbols: 0,
                        details: Default::default(),
                        origin: super::ActivationOriginPath::direct(
                            crate::activated::ActivatedAbilityId(0),
                            Some(grant),
                        ),
                    },
                );
            }
        }
    }
    let mut player_sourced_keywords: BTreeMap<SeatId, Vec<(ObjectId, KeywordAbility)>> =
        BTreeMap::new();
    for perm in objects.values() {
        if perm.zone != ObjectZone::Battlefield || perm.phased_out {
            continue;
        }
        let Some(controller) = perm.controller else {
            continue;
        };
        for ability in perm
            .printed_text
            .continuous
            .as_deref()
            .into_iter()
            .chain(&perm.printed_text.additional_battlefield_abilities)
        {
            if let StaticContinuousAbility::PlayerKeywordGrant { keywords, .. } = ability
                && (perm.abilities.continuous == Some(ability.id())
                    || perm
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ability.id()))
            {
                let entry = player_sourced_keywords.entry(controller).or_default();
                for &kw in keywords {
                    entry.push((perm.object, kw));
                }
            }
        }
    }
    let mut evaluated = EvaluatedCharacteristics {
        objects,
        trace,
        player_color_protection: world.state.player_color_protection.clone(),
        player_granted_keywords: BTreeMap::new(),
        player_sourced_keywords,
        player_targeting_restrictions,
        emblem_rules,
        temporary_object_trigger_multipliers: Vec::new(),
    };
    let improvised: Vec<_> = evaluated
        .objects
        .values()
        .filter(|spell| {
            spell.zone == ObjectZone::Stack
                && !spell.has_type(CardType::Artifact)
                && spell
                    .controller
                    .is_some_and(|player| evaluated.grants_improvise(player))
        })
        .map(|spell| spell.object)
        .collect();
    for spell in improvised {
        if let Some(spell) = evaluated.objects.get_mut(&spell) {
            spell.keywords.insert(KeywordAbility::Improvise);
        }
    }
    // Bind presentation only after layer evaluation. A grant is keyed by the
    // static ability on its source, not the activated ID on the recipient.
    let mut labels = Vec::new();
    for recipient in evaluated.objects.values() {
        for (&key, terms) in &recipient.inherited_activation_terms {
            let EffectInstanceKey::Static { source, ability } = key else {
                continue;
            };
            if terms.oracle_text.is_some() {
                continue;
            }
            let Some(wording) = evaluated
                .objects
                .get(&source)
                .filter(|s| s.zone == ObjectZone::Battlefield && !s.is_face_down)
                .and_then(|s| {
                    s.printed_text
                        .activation_tables
                        .oracle_text
                        .get(&super::PrintedAbilityKind::Continuous(ability))
                })
            else {
                continue;
            };
            if let Some(label) = grant_label(wording, terms.loyalty, terms.variable_loyalty) {
                labels.push((recipient.object, key, label));
            }
        }
    }
    for (id, key, label) in labels {
        if let Some(terms) = evaluated
            .objects
            .get_mut(&id)
            .and_then(|o| o.inherited_activation_terms.get_mut(&key))
        {
            terms.oracle_text = Some(label);
        }
    }
    Ok(evaluated)
}

// The same printed grant can contain several loyalty lines. Never substitute
// an unrelated ability or use display wording to decide what can be activated.
fn grant_label(text: &str, loyalty: Option<i32>, variable: bool) -> Option<std::sync::Arc<str>> {
    let quoted = text
        .split_once('"')
        .and_then(|(_, s)| s.rsplit_once('"'))
        .or_else(|| text.split_once('“').and_then(|(_, s)| s.rsplit_once('”')))
        .map(|(s, _)| s.trim());
    if loyalty.is_none() && !variable {
        return quoted
            .filter(|s| s.contains(':') && !s.contains(['"', '“', '”']))
            .map(Into::into);
    }
    let cost = if variable {
        "−X".to_owned()
    } else {
        match loyalty? {
            0 => "0".to_owned(),
            n if n > 0 => format!("+{n}"),
            n => format!("−{}", n.unsigned_abs()),
        }
    };
    let mut matches = quoted.unwrap_or(text).lines().filter_map(|line| {
        let (prefix, body) = line.split_once(':')?;
        let prefix = prefix.trim().trim_matches(['[', ']']);
        (prefix.replace('-', "−") == cost
            && !body.trim().is_empty()
            && !body.contains(['"', '“', '”']))
        .then(|| body.trim())
    });
    let body = matches.next()?;
    matches
        .next()
        .is_none()
        .then(|| format!("{cost}: {body}").into())
}

#[test]
fn granted_text_must_identify_one_unambiguous_ability() {
    assert_eq!(
        grant_label(
            "Enchanted planeswalker has \"[+1]: Create three tokens.\"",
            Some(1),
            false
        )
        .as_deref(),
        Some("+1: Create three tokens.")
    );
    assert_eq!(
        grant_label(
            "Enchanted planeswalker has “[-X]: Draw X cards.”",
            Some(0),
            true
        )
        .as_deref(),
        Some("−X: Draw X cards.")
    );
    assert_eq!(grant_label("+1: Draw.\n+1: Discard.", Some(1), false), None);
    assert_eq!(grant_label("−1: Draw.", Some(1), false), None);
    assert_eq!(
        grant_label("It gains \"{T}: Draw.\" and \"{T}: Discard.\"", None, false),
        None
    );
}

/// CR 613.3/613.4a/613.8a: the admitted self-only definitions precede
/// ordinary effects. Their numeric reads use earlier-layer traits, never another
/// 7a result; no same-sublayer dependency or invented timestamp is needed.
fn apply_definitions(
    world: CharacteristicWorld<'_>,
    bucket: CharacteristicBucket,
    battlefield: &BTreeSet<ObjectId>,
    objects: &mut BTreeMap<ObjectId, ObjectCharacteristics>,
    trace: &mut EvaluationTrace,
) -> Result<(), CharacteristicInvariantError> {
    let mut components = Vec::new();
    for (source, current) in objects.iter() {
        let keyword = match bucket {
            CharacteristicBucket::Type => Some((
                KeywordAbility::Changeling,
                DefiningPart::CreatureTypes(DefiningCreatureTypes::All),
            )),
            CharacteristicBucket::Color => Some((
                KeywordAbility::Devoid,
                DefiningPart::Colors(BTreeSet::new()),
            )),
            _ => None,
        };
        let keyword_part = keyword.as_ref().and_then(|(keyword, part)| {
            current.has_keyword(*keyword).then_some((
                EffectInstanceKey::PrintedKeyword {
                    source: *source,
                    keyword: *keyword,
                },
                part,
            ))
        });
        let authored_parts = current
            .printed_text
            .continuous
            .as_deref()
            .into_iter()
            .chain(current.printed_text.additional_battlefield_abilities.iter())
            .filter_map(|ability| {
                let StaticContinuousAbility::CharacteristicDefining { id, parts } = ability else {
                    return None;
                };
                let key = EffectInstanceKey::Static {
                    source: *source,
                    ability: *id,
                };
                let started = matches!(trace.bindings.get(&key), Some(PassBinding::Processed(_)));
                let active = current.abilities.continuous == Some(*id)
                    || current
                        .abilities
                        .additional_battlefield_abilities
                        .contains(id);
                if !started && !active {
                    return None;
                }
                if let Some(cond) = current.printed_text.static_conditions.get(id)
                    && !current.controller.is_some_and(|ctrl| {
                        static_source_condition_met(
                            cond,
                            world,
                            *source,
                            ctrl,
                            objects,
                            battlefield,
                        )
                    })
                {
                    return None;
                }
                parts
                    .0
                    .iter()
                    .find(|part| part.bucket() == bucket)
                    .map(|part| (key, part))
            });
        type CdaHalfVal = (RulesInteger, bool);
        let mut cda_pt_acc: Option<(Option<CdaHalfVal>, Option<CdaHalfVal>, EffectInstanceKey)> =
            None;
        for (key, part) in keyword_part.into_iter().chain(authored_parts) {
            let operation = match part {
                DefiningPart::CommanderChosenColor(_) => {
                    let Some(card) = world.cards.get(*source).and_then(|object| object.card_id())
                    else {
                        continue;
                    };
                    let Some(&chosen) = world.state.commander_chosen_colors.get(&card) else {
                        continue;
                    };
                    if !world.state.commander_cards.contains(&card) {
                        continue;
                    }
                    ResolvedPart::Color(ColorOperation::Set([chosen].into()))
                }
                DefiningPart::Colors(colors) => {
                    ResolvedPart::Color(ColorOperation::Set(colors.clone()))
                }
                DefiningPart::CreatureTypes(types) => {
                    let values = match types {
                        DefiningCreatureTypes::Literal(values) => values.clone(),
                        DefiningCreatureTypes::All => world
                            .vocabulary
                            .members()
                            .iter()
                            .map(|name| {
                                world.vocabulary.resolve_label(name).ok_or(
                                    CharacteristicInvariantError::InvalidStaticParts(*source),
                                )
                            })
                            .collect::<Result<BTreeSet<_>, _>>()?,
                    };
                    ResolvedPart::Type(TypeChange {
                        land_subtypes: SubtypeOperation::Keep,
                        supertypes: TypeOperation::Keep,
                        types: TypeOperation::Keep,
                        subtypes: SubtypeOperation::Set(values),
                    })
                }
                DefiningPart::LandSubtypes {
                    subtypes,
                    keep_existing,
                } => ResolvedPart::Type(TypeChange {
                    land_subtypes: if *keep_existing {
                        SubtypeOperation::Add(subtypes.clone())
                    } else {
                        SubtypeOperation::Set(subtypes.clone())
                    },
                    supertypes: TypeOperation::Keep,
                    types: TypeOperation::Keep,
                    subtypes: SubtypeOperation::Keep,
                }),
                DefiningPart::PowerToughness { power, toughness } => {
                    let physical = world
                        .cards
                        .get(*source)
                        .ok_or(CharacteristicInvariantError::InvalidStaticParts(*source))?;
                    let controller = current.controller.unwrap_or(physical.owner());
                    let is_half_metric = |expression: &NumericExpression| match expression {
                        NumericExpression::Eval(expr) => matches!(
                            expr.as_ref(),
                            crate::program::ValueExpr::PlayerStat(
                                crate::program::PlayerStatExpr::TabletopPlayerCount {
                                    metric: crate::program::TabletopPlayerMetric::HeightHalfFeet
                                        | crate::program::TabletopPlayerMetric::ShoeSizeHalves,
                                    ..
                                }
                            )
                        ),
                        _ => false,
                    };
                    let eval_p = power.as_ref().map(|expression| {
                        let raw = numeric(
                            world,
                            expression,
                            *source,
                            controller,
                            objects,
                            battlefield,
                            world.name_rules,
                        );
                        if is_half_metric(expression) {
                            raw.div_rem_euclid_two()
                        } else {
                            (raw, false)
                        }
                    });
                    let eval_t = toughness.as_ref().map(|expression| {
                        let raw = numeric(
                            world,
                            expression,
                            *source,
                            controller,
                            objects,
                            battlefield,
                            world.name_rules,
                        );
                        if is_half_metric(expression) {
                            raw.div_rem_euclid_two()
                        } else {
                            (raw, false)
                        }
                    });
                    let entry = cda_pt_acc.get_or_insert((None, None, key));
                    if eval_p.is_some() {
                        entry.0 = eval_p;
                    }
                    if eval_t.is_some() {
                        entry.1 = eval_t;
                    }
                    entry.2 = key;
                    continue;
                }
            };
            components.push(GeneratedComponent {
                key,
                bucket,
                present: true,
                affected: BTreeSet::from([*source]),
                generated: BTreeMap::from([(*source, operation)]),
            });
        }
        if let Some((acc_p, acc_t, pt_key)) = cda_pt_acc {
            let baseline = current
                .power_toughness
                .as_ref()
                .map(|pt| (pt.derived.clone(), pt.half_power, pt.half_toughness))
                .unwrap_or_else(|| (initial_pt(*source, &current.defined).derived, false, false));
            let (power, half_power) = acc_p.unwrap_or((baseline.0.power, baseline.1));
            let (toughness, half_toughness) = acc_t.unwrap_or((baseline.0.toughness, baseline.2));
            let part = if half_power || half_toughness {
                ResolvedPart::SetPTHalf {
                    power,
                    half_power,
                    toughness,
                    half_toughness,
                }
            } else {
                ResolvedPart::SetPT(PowerToughness { power, toughness })
            };
            components.push(GeneratedComponent {
                key: pt_key,
                bucket,
                present: true,
                affected: BTreeSet::from([*source]),
                generated: BTreeMap::from([(*source, part)]),
            });
        }
    }
    for component in components {
        trace.bindings.insert(
            component.key,
            PassBinding::Processed(component.affected.clone()),
        );
        apply(
            &component,
            objects,
            &world.state.speed,
            CharacteristicTimestamp(0),
            None,
        );
        trace.applied.push(AppliedComponent {
            key: component.key,
            bucket,
            affected: component.affected,
            generated: component.generated,
        });
    }
    Ok(())
}
fn selector_subtype_matches(sub: SelectorSubtype, object: &ObjectCharacteristics) -> bool {
    match sub {
        SelectorSubtype::Creature(kind) => object.current_creature_subtypes.contains(&kind),
        SelectorSubtype::Land(kind) => object.current_land_subtypes.contains(&kind),
        SelectorSubtype::Artifact(kind) => object.current_artifact_subtypes.contains(&kind),
        SelectorSubtype::Enchantment(kind) => object.current_enchantment_subtypes.contains(&kind),
        SelectorSubtype::Planeswalker(kind) => object.current_planeswalker_subtypes.contains(&kind),
        SelectorSubtype::Spell(kind) => object.current_spell_subtypes.contains(&kind),
        SelectorSubtype::Aura => {
            matches!(
                object.attachment_kind,
                Some(crate::attachment::AttachmentKind::Aura(_))
            ) || object
                .current_enchantment_subtypes
                .contains(&crate::program::EnchantmentSubtype::Aura)
        }
    }
}

// Private selector helper passes borrowed evaluation context slices directly to avoid allocating a wrapper struct on hot layer sweeps.
#[allow(clippy::too_many_arguments)]
fn object_within_roi(
    world: &CharacteristicWorld<'_>,
    controller: SeatId,
    obj: &ObjectCharacteristics,
) -> bool {
    world.state.object_within_roi(
        world.participants,
        controller,
        obj.object,
        obj.controller,
        obj.owner,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn select_affected(
    selector: &PermanentSelector,
    source: ObjectId,
    controller: SeatId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    battlefield: &BTreeSet<ObjectId>,
    name_rules: &NameRules,
    combat: Option<&crate::combat::CombatState>,
    state: Option<&super::CharacteristicState>,
    cards: Option<&GameObjects>,
) -> BTreeSet<ObjectId> {
    if let Some(subtype) = selector.controlled_creatures_and_typed_tokens {
        return objects
            .values()
            .filter(|object| match object.zone {
                ObjectZone::Battlefield => {
                    object.controller == Some(controller)
                        && ((!object.is_token && object.is_creature())
                            || object.current_creature_subtypes.contains(&subtype))
                }
                ObjectZone::Stack => {
                    object.is_creature()
                        && (object.controller == Some(controller)
                            || !object.is_token && object.owner == controller)
                }
                _ => object.is_creature() && !object.is_token && object.owner == controller,
            })
            .map(|object| object.object)
            .collect();
    }
    if selector.source_has_imprinted_creature && last_imprinted_creature(source, objects).is_none()
    {
        return BTreeSet::new();
    }
    if selector.devotion_below.is_some_and(|(color, minimum)| {
        devotion(color, controller, objects, battlefield) >= i64::from(minimum).into()
    }) {
        return BTreeSet::new();
    }
    if selector.while_controlling_own_commander
        && !battlefield.iter().any(|id| {
            objects.get(id).is_some_and(|view| {
                view.commander_owner == Some(controller) && view.controller == Some(controller)
            })
        })
    {
        return BTreeSet::new();
    }
    if let Some((kind, minimum)) = selector.controller_type_threshold
        && battlefield
            .iter()
            .filter_map(|id| objects.get(id))
            .filter(|p| p.controller == Some(controller) && p.has_type(kind))
            .count()
            < usize::from(minimum.get())
    {
        return BTreeSet::new();
    }
    let creature_counts = selector.sole_controlled_creature.then(|| {
        let mut counts = BTreeMap::new();
        for id in battlefield {
            let Some(creature) = objects.get(id) else {
                continue;
            };
            if creature.is_creature()
                && let Some(controller) = creature.controller
            {
                *counts.entry(controller).or_insert(0usize) += 1;
            }
        }
        counts
    });
    let zone_seat_matches =
        |sel: ControllerSelector, seat: SeatId, object: &ObjectCharacteristics| -> bool {
            match sel {
                ControllerSelector::Any => true,
                ControllerSelector::SourceController
                | ControllerSelector::OwnerIsSourceController => seat == controller,
                ControllerSelector::Opponents | ControllerSelector::OwnerIsOpponent => {
                    seat != controller
                        && !state.is_some_and(|s| {
                            crate::variants::are_teammates(&s.seat_teams, controller, seat)
                        })
                }
                ControllerSelector::NotSourceController => seat != controller,
                ControllerSelector::EnchantedPlayer => objects.get(&source).is_some_and(|aura| {
                    aura.attached_to == Some(crate::targets::TargetRef::Player(seat))
                }),
                ControllerSelector::SourceItself => object.object == source,
                ControllerSelector::SelfAtMaxSpeed => {
                    object.object == source && object.controller_speed == 4
                }
                ControllerSelector::SourcePair | ControllerSelector::EntryChosenPermanent => false,
                ControllerSelector::ChosenPlayer => {
                    state.and_then(|s| s.entry_player_choices.get(&source).copied()) == Some(seat)
                }
                ControllerSelector::ChallengeDeck => {
                    state.and_then(|s| s.challenge_deck_seat) == Some(seat)
                }
                ControllerSelector::ChallengeHeroes => state
                    .and_then(|s| s.challenge_deck_seat)
                    .is_some_and(|cd| cd != seat),
            }
        };
    let candidates: Vec<ObjectId> = match selector.zone_scope {
        SelectorZoneScope::Battlefield => battlefield.iter().copied().collect(),
        SelectorZoneScope::Hand(owner_sel) => objects
            .values()
            .filter(|o| {
                matches!(o.zone, ObjectZone::Hand(seat) if zone_seat_matches(owner_sel, seat, o))
            })
            .map(|o| o.object)
            .collect(),
        SelectorZoneScope::Graveyard(owner_sel) => objects
            .values()
            .filter(|o| {
                matches!(
                    o.zone,
                    ObjectZone::Graveyard(seat) if zone_seat_matches(owner_sel, seat, o)
                )
            })
            .map(|o| o.object)
            .collect(),
        SelectorZoneScope::Library(owner_sel) => objects
            .values()
            .filter(|o| {
                matches!(o.zone, ObjectZone::Library(seat) if zone_seat_matches(owner_sel, seat, o))
            })
            .map(|o| o.object)
            .collect(),
        SelectorZoneScope::Exile(owner_sel) => objects
            .values()
            .filter(|o| o.zone == ObjectZone::Exile && zone_seat_matches(owner_sel, o.owner, o))
            .map(|o| o.object)
            .collect(),
        SelectorZoneScope::Stack(owner_sel) => objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Stack
                    && zone_seat_matches(owner_sel, o.controller.unwrap_or(o.owner), o)
            })
            .map(|o| o.object)
            .collect(),
        SelectorZoneScope::NonBattlefield(owner_sel) => objects
            .values()
            .filter(|o| {
                o.zone != ObjectZone::Battlefield
                    && !matches!(o.zone, ObjectZone::OutsideTheGame(_))
                    && {
                        let seat = if o.zone == ObjectZone::Stack {
                            o.controller.unwrap_or(o.owner)
                        } else {
                            o.owner
                        };
                        match owner_sel {
                            OwnerSelector::SourceController => seat == controller,
                            OwnerSelector::Opponents => {
                                seat != controller
                                    && !state.is_some_and(|s| {
                                        crate::variants::are_teammates(
                                            &s.seat_teams,
                                            controller,
                                            seat,
                                        )
                                    })
                            }
                        }
                    }
            })
            .map(|o| o.object)
            .collect(),
        SelectorZoneScope::MultiZone { zones, owner } => objects
            .values()
            .filter(|o| {
                let zone_bit = match o.zone {
                    ObjectZone::Battlefield => SelectorZoneScope::ZONE_BATTLEFIELD,
                    ObjectZone::Hand(_) => SelectorZoneScope::ZONE_HAND,
                    ObjectZone::Graveyard(_) => SelectorZoneScope::ZONE_GRAVEYARD,
                    ObjectZone::Library(_) => SelectorZoneScope::ZONE_LIBRARY,
                    ObjectZone::Exile => SelectorZoneScope::ZONE_EXILE,
                    ObjectZone::Stack => SelectorZoneScope::ZONE_STACK,
                    ObjectZone::Command => SelectorZoneScope::ZONE_COMMAND,
                    ObjectZone::Ante
                        | ObjectZone::OutsideTheGame(_)
                        | ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => 0,
                };
                let seat = match o.zone {
                    ObjectZone::Battlefield | ObjectZone::Stack => o.controller.unwrap_or(o.owner),
                    _ => o.owner,
                };
                (zones & zone_bit) != 0 && zone_seat_matches(owner, seat, o)
            })
            .map(|o| o.object)
            .collect(),
    };
    let any_of_union: Option<BTreeSet<ObjectId>> = (!selector.any_of.is_empty()).then(|| {
        selector
            .any_of
            .iter()
            .flat_map(|branch| {
                select_affected(
                    branch,
                    source,
                    controller,
                    objects,
                    battlefield,
                    name_rules,
                    combat,
                    state,
                    cards,
                )
            })
            .collect()
    });
    let matched: BTreeSet<ObjectId> = candidates
        .into_iter()
        .filter(|id| {
            let Some(object) = objects.get(id) else {
                return false;
            };
            any_of_union.as_ref().is_none_or(|set| set.contains(id))
                && (!selector.matches_source_entry_type
                    || objects
                        .get(&source)
                        .and_then(|src| src.entry_creature_type)
                        .is_some_and(|kind| object.current_creature_subtypes.contains(&kind))
                    || state
                        .and_then(|s| s.entry_planeswalker_types.get(&source))
                        .is_some_and(|pw| object.current_planeswalker_subtypes.contains(pw))
                    || state
                        .and_then(|s| s.entry_land_types.get(&source))
                        .is_some_and(|lt| object.current_land_subtypes.contains(lt)))
                && (!selector.exclude_auras
                    || !matches!(
                        object.attachment_kind,
                        Some(crate::attachment::AttachmentKind::Aura(_))
                    ))
                && selector
                    .artifact_subtype
                    .is_none_or(|kind| object.current_artifact_subtypes.contains(&kind))
                && selector
                    .planeswalker_subtype
                    .is_none_or(|kind| object.current_planeswalker_subtypes.contains(&kind))
                && selector.combat_role.is_none_or(|role| match role {
                    CombatSelector::Attacking => object.attacking,
                    CombatSelector::Blocking => object.blocking,
                    CombatSelector::AttackingOrBlocking => object.attacking || object.blocking,
                    CombatSelector::OutsideCombat => !object.attacking && !object.blocking,
                    CombatSelector::Blocked => combat.is_some_and(|c| {
                        c.attacker(*id).is_some_and(|a| {
                            a.block_status() == crate::combat::BlockStatus::Blocked
                        })
                    }),
                    CombatSelector::Unblocked => combat.is_some_and(|c| {
                        c.attacker(*id).is_some_and(|a| {
                            a.block_status() == crate::combat::BlockStatus::Unblocked
                        })
                    }),
                    CombatSelector::BlockingSource => combat.is_some_and(|c| {
                        c.blocker(*id)
                            .is_some_and(|b| b.attackers().contains(&source))
                    }),
                    CombatSelector::BlockedBySource => combat.is_some_and(|c| {
                        c.blocker(source)
                            .is_some_and(|b| b.attackers().contains(id))
                    }),
                    CombatSelector::BlockingOrBlockedBySource => combat.is_some_and(|c| {
                        c.blocker(*id)
                            .is_some_and(|b| b.attackers().contains(&source))
                            || c.blocker(source)
                                .is_some_and(|b| b.attackers().contains(id))
                    }),
                    CombatSelector::NotAttacking => !object.attacking,
                    CombatSelector::AttackingController => combat.is_some_and(|c| {
                        c.attacker(*id).is_some_and(|a| {
                            a.defender() == controller && a.defending_planeswalker().is_none()
                        })
                    }),
                    CombatSelector::AttackingEnchantedPlayer => combat.is_some_and(|c| {
                        c.attacker(*id).is_some_and(|a| {
                            a.defending_planeswalker().is_none()
                                && objects.get(&source).is_some_and(|aura| {
                                    aura.attached_to
                                        == Some(crate::targets::TargetRef::Player(a.defender()))
                                })
                        })
                    }),
                    CombatSelector::AttackingChosenPlayer => {
                        super::world_eval::selector_matches_attacking_chosen_player(
                            *id, source, combat, state,
                        )
                    }
                    CombatSelector::AttackingOpponents => combat.is_some_and(|c| {
                        c.attacker(*id).is_some_and(|a| {
                            a.defender() != controller
                                && !state.is_some_and(|s| {
                                    crate::variants::are_teammates(
                                        &s.seat_teams,
                                        controller,
                                        a.defender(),
                                    )
                                })
                                && a.defending_planeswalker().is_none()
                        })
                    }),
                })
                && (!selector.requires_untapped || object.tapped == Some(false))
                && (!selector.requires_tapped || object.tapped == Some(true))
                && creature_counts.as_ref().is_none_or(|counts| {
                    object.is_creature()
                        && object
                            .controller
                            .and_then(|controller| counts.get(&controller))
                            == Some(&1)
                })
                && (!selector.plus_one_counter || object.has_plus_one_counter)
                && (!selector.minus_one_counter || object.has_minus_one_counter)
                && (selector.minimum_plus_one_counters == 0
                    || object.plus_one_counters
                        >= i64::from(selector.minimum_plus_one_counters).into())
                && (!selector.requires_flying || object.has_keyword(KeywordAbility::Flying))
                && selector
                    .required_keyword
                    .is_none_or(|kw| object.has_keyword(kw))
                && selector
                    .extra_required_keyword
                    .is_none_or(|kw| object.has_keyword(kw))
                && (!selector.requires_toxic
                    || object
                        .toxic_value
                        .as_ref()
                        .is_some_and(RulesInteger::is_positive))
                && selector.required_counter_kind.is_none_or(|kind| {
                    if let Some(st) = state {
                        st.permanent_counter_count(*id, kind).is_positive()
                    } else {
                        object.present_counter_kinds.contains(&kind)
                    }
                })
                && selector
                    .forbidden_keyword
                    .is_none_or(|kw| !object.has_keyword(kw))
                && selector
                    .forbidden_keywords
                    .iter()
                    .all(|kw| !object.has_keyword(*kw))
                && (!selector.any_counter || object.has_any_counter)
                && (selector.min_power.is_none_or(|min| {
                    object
                        .power_toughness
                        .as_ref()
                        .is_some_and(|pt| pt.derived.power >= min.into())
                }))
                && (selector.max_power.is_none_or(|max| {
                    object
                        .power_toughness
                        .as_ref()
                        .is_some_and(|pt| pt.derived.power <= max.into())
                }))
                && selector.power_anchor.is_none_or(|(op, anchor)| {
                    let bound: Option<RulesInteger> = match anchor {
                        crate::program::DynamicStatAnchor::SourcePower => objects
                            .get(&source)
                            .and_then(|s| s.power_toughness.as_ref())
                            .map(|pt| pt.derived.power.clone()),
                        crate::program::DynamicStatAnchor::SourceToughness => objects
                            .get(&source)
                            .and_then(|s| s.power_toughness.as_ref())
                            .map(|pt| pt.derived.toughness.clone()),
                        crate::program::DynamicStatAnchor::ControllerHandSize => {
                            Some(RulesInteger::from_usize(
                                objects
                                    .values()
                                    .filter(|o| o.zone == ObjectZone::Hand(controller))
                                    .count(),
                            ))
                        }
                        crate::program::DynamicStatAnchor::ControllerGraveyardCount => {
                            Some(RulesInteger::from_usize(
                                objects
                                    .values()
                                    .filter(|o| o.zone == ObjectZone::Graveyard(controller))
                                    .count(),
                            ))
                        }
                        crate::program::DynamicStatAnchor::ControllerControlledCount(ct) => {
                            Some(RulesInteger::from_usize(
                                battlefield
                                    .iter()
                                    .filter_map(|bid| objects.get(bid))
                                    .filter(|o| o.controller == Some(controller) && o.has_type(ct))
                                    .count(),
                            ))
                        }
                        crate::program::DynamicStatAnchor::ControllerLandSubtypeCount(lt) => {
                            Some(RulesInteger::from_usize(
                                battlefield
                                    .iter()
                                    .filter_map(|bid| objects.get(bid))
                                    .filter(|o| {
                                        o.controller == Some(controller)
                                            && o.current_land_subtypes.contains(&lt)
                                    })
                                    .count(),
                            ))
                        }
                        crate::program::DynamicStatAnchor::ControllerSubtypeCount(sub) => {
                            Some(RulesInteger::from_usize(
                                battlefield
                                    .iter()
                                    .filter_map(|bid| objects.get(bid))
                                    .filter(|o| {
                                        o.controller == Some(controller)
                                            && o.current_creature_subtypes.contains(&sub)
                                    })
                                    .count(),
                            ))
                        }
                        _ => None,
                    };
                    object
                        .power_toughness
                        .as_ref()
                        .zip(bound)
                        .is_some_and(|(pt, b)| op.evaluate(&pt.derived.power, &b))
                })
                && (selector.min_toughness.is_none_or(|min| {
                    object
                        .power_toughness
                        .as_ref()
                        .is_some_and(|pt| pt.derived.toughness >= min.into())
                }))
                && (selector.max_toughness.is_none_or(|max| {
                    object
                        .power_toughness
                        .as_ref()
                        .is_some_and(|pt| pt.derived.toughness <= max.into())
                }))
                && (!selector.toughness_greater_than_power
                    || object
                        .power_toughness
                        .as_ref()
                        .is_some_and(|pt| pt.derived.toughness > pt.derived.power))
                && selector
                    .min_mana_value
                    .is_none_or(|min| object.defined.mana_value >= i64::from(min).into())
                && selector
                    .max_mana_value
                    .is_none_or(|max| object.defined.mana_value <= i64::from(max).into())
                && (!selector.no_abilities || object.has_no_abilities())
                && selector.forbidden_counter_kind.is_none_or(|kind| {
                    if let Some(st) = state {
                        !st.permanent_counter_count(*id, kind).is_positive()
                    } else {
                        !object.present_counter_kinds.contains(&kind)
                    }
                })
                && (!selector.requires_enchanted
                    || battlefield
                        .iter()
                        .filter_map(|aid| objects.get(aid))
                        .any(|aura| {
                            (aura.attached_to == Some(crate::targets::TargetRef::Object(*id))
                                || state.is_some_and(|st| {
                                    st.secondary_attachments.get(&aura.object).is_some_and(
                                        |extra| {
                                            extra.contains(&crate::targets::TargetRef::Object(*id))
                                        },
                                    )
                                }))
                                && aura.has_type(CardType::Enchantment)
                        }))
                && (!selector.enchanted_by_controller_aura
                    || super::world_eval::selector_matches_enchanted_by_controller_aura(
                        *id,
                        controller,
                        objects,
                        battlefield,
                    ))
                && selector
                    .controller_chose_entry_option
                    .is_none_or(|expected| {
                        state.is_some_and(|st| {
                            object.controller.is_some_and(|seat| {
                                st.entry_player_option_choices.get(&(source, seat)).copied()
                                    == Some(expected)
                            })
                        })
                    })
                && selector
                    .controlled_by_player_who_last_chose
                    .as_deref()
                    .is_none_or(|expected| {
                        state.is_some_and(|st| {
                            object.controller.is_some_and(|seat| {
                                st.player_named_choices
                                    .get(&(source, seat))
                                    .is_some_and(|chosen| chosen.eq_ignore_ascii_case(expected))
                            })
                        })
                    })
                && (!selector.forbids_enchanted
                    || !battlefield
                        .iter()
                        .filter_map(|aid| objects.get(aid))
                        .any(|aura| {
                            (aura.attached_to == Some(crate::targets::TargetRef::Object(*id))
                                || state.is_some_and(|st| {
                                    st.secondary_attachments.get(&aura.object).is_some_and(
                                        |extra| {
                                            extra.contains(&crate::targets::TargetRef::Object(*id))
                                        },
                                    )
                                }))
                                && aura.has_type(CardType::Enchantment)
                        }))
                && (!selector.forbids_equipped
                    || !battlefield
                        .iter()
                        .filter_map(|eid| objects.get(eid))
                        .any(|equipment| {
                            equipment.attached_to == Some(crate::targets::TargetRef::Object(*id))
                                && equipment.has_type(CardType::Artifact)
                                && equipment
                                    .current_artifact_subtypes
                                    .contains(&crate::program::ArtifactSubtype::Equipment)
                        }))
                && (selector.equipped_by_at_least == 0
                    || battlefield
                        .iter()
                        .filter_map(|id| objects.get(id))
                        .filter(|equipment| {
                            equipment.attached_to == Some(crate::targets::TargetRef::Object(*id))
                                && equipment.has_type(CardType::Artifact)
                                && equipment
                                    .current_artifact_subtypes
                                    .contains(&crate::program::ArtifactSubtype::Equipment)
                        })
                        .count()
                        >= usize::from(selector.equipped_by_at_least))
                && selector.station_at.is_none_or(|minimum| {
                    *id == source && object.charge_counters >= i64::from(minimum.get()).into()
                })
                && (!selector.attached_to_source
                    || objects.get(&source).is_some_and(|source| {
                        source.attached_to == Some(crate::targets::TargetRef::Object(*id))
                    })
                    || state.is_some_and(|st| {
                        st.secondary_attachments.get(&source).is_some_and(|extra| {
                            extra.contains(&crate::targets::TargetRef::Object(*id))
                        })
                    }))
                && selector.token.is_none_or(|token| token == object.is_token)
                && (!selector.exclude_source || *id != source)
                && selector
                    .required_supertypes
                    .is_subset(&object.current_supertypes)
                && selector
                    .forbidden_supertypes
                    .is_disjoint(&object.current_supertypes)
                && selector
                    .required_types
                    .iter()
                    .all(|kind| object.has_type(*kind))
                && (selector.any_types.is_empty()
                    || selector.any_types.iter().any(|kind| object.has_type(*kind)))
                && selector
                    .forbidden_types
                    .iter()
                    .all(|kind| !object.has_type(*kind))
                && selector
                    .creature_subtype
                    .is_none_or(|kind| object.current_creature_subtypes.contains(&kind))
                && (selector.any_creature_subtypes.is_empty()
                    || !selector
                        .any_creature_subtypes
                        .is_disjoint(&object.current_creature_subtypes))
                && selector
                    .forbidden_creature_subtype
                    .is_none_or(|kind| !object.current_creature_subtypes.contains(&kind))
                && selector
                    .land_subtype
                    .is_none_or(|kind| object.current_land_subtypes.contains(&kind))
                && (selector.any_land_subtypes.is_empty()
                    || !selector
                        .any_land_subtypes
                        .is_disjoint(&object.current_land_subtypes))
                && selector
                    .required_subtypes
                    .iter()
                    .all(|sub| selector_subtype_matches(*sub, object))
                && (selector.any_subtypes.is_empty()
                    || selector
                        .any_subtypes
                        .iter()
                        .any(|sub| selector_subtype_matches(*sub, object)))
                && selector
                    .forbidden_subtypes
                    .iter()
                    .all(|sub| !selector_subtype_matches(*sub, object))
                && selector
                    .commander
                    .is_none_or(|want| object.commander_owner.is_some() == want)
                && (!selector.requires_modified
                    || object.has_any_counter
                    || battlefield
                        .iter()
                        .filter_map(|aid| objects.get(aid))
                        .any(|att| {
                            att.attached_to == Some(crate::targets::TargetRef::Object(*id))
                                && ((att.has_type(CardType::Artifact)
                                    && att
                                        .current_artifact_subtypes
                                        .contains(&crate::program::ArtifactSubtype::Equipment))
                                    || (att.has_type(CardType::Enchantment)
                                        && matches!(
                                            att.attachment_kind,
                                            Some(crate::attachment::AttachmentKind::Aura(_))
                                        )
                                        && object.controller.is_some()
                                        && att.controller == object.controller))
                        }))
                && selector
                    .face_down
                    .is_none_or(|want| object.is_face_down == want)
                && (!selector.entered_this_turn || object.entered_this_turn)
                && (!selector.matches_source_entry_color
                    || objects
                        .get(&source)
                        .and_then(|src| src.entry_color)
                        .is_some_and(|c| object.current_colors.contains(&c)))
                && selector.draft_filter.as_deref().is_none_or(|df| {
                    df.noted_creature_type_for
                        .as_deref()
                        .is_none_or(|card_name| {
                            state.is_some_and(|st| {
                                st.draft_notes.has_noted_creature_type(
                                    controller,
                                    card_name,
                                    &object.current_creature_subtypes,
                                )
                            })
                        })
                        && df.noted_name_for.as_deref().is_none_or(|card_name| {
                            state.is_some_and(|st| {
                                object.current_names.iter().any(|n| {
                                    st.draft_notes.has_noted_card_name(
                                        controller,
                                        card_name,
                                        n.as_str(),
                                    )
                                })
                            })
                        })
                        && df.colors_for.as_deref().is_none_or(|card_name| {
                            state.is_some_and(|st| {
                                let mask = st.draft_notes.noted_colors(controller, card_name);
                                object.current_colors.iter().any(|c| mask.contains(*c))
                            })
                        })
                })
                && (!selector.without_counters || !object.has_any_counter)
                && (!selector.attached_to_source_permanent
                    || object.attached_to == Some(crate::targets::TargetRef::Object(source)))
                && (!selector.attached_to_source_host
                    || objects
                        .get(&source)
                        .and_then(|src| src.attached_to)
                        .is_some_and(|host| object.attached_to == Some(host)))
                && (selector.any_required_keywords.is_empty()
                    || selector
                        .any_required_keywords
                        .iter()
                        .any(|kw| object.has_keyword(*kw)))
                && selector.historic.is_none_or(|want| {
                    let is_historic = object.has_type(CardType::Artifact)
                        || object
                            .current_supertypes
                            .contains(&crate::program::Supertype::Legendary)
                        || object
                            .current_enchantment_subtypes
                            .contains(&crate::program::EnchantmentSubtype::Saga);
                    is_historic == want
                })
                && selector
                    .attacked_this_turn
                    .is_none_or(|want| object.attacked_this_turn == want)
                && selector
                    .blocked_this_turn
                    .is_none_or(|want| object.blocked_this_turn == want)
                && (!selector.paired_with_source || object.paired_with == Some(source))
                && (!selector.dealt_damage_this_turn || object.dealt_damage_this_turn)
                && (!selector.kicked || object.kicked)
                && (!selector.renowned || object.renowned)
                && (!selector.saddled || object.saddled)
                && (!selector.monstrous || object.monstrous)
                && (!selector.suspected || object.suspected)
                && (!selector.solved || object.solved)
                && (!selector.exerted || object.exerted)
                && selector.color.matches(&object.current_colors)
                && match &selector.name {
                    NameFilter::Any => true,
                    NameFilter::Named(name) => name_rules.has_name(&object.current_names, name),
                    NameFilter::SharesWithSource => objects.get(&source).is_some_and(|source| {
                        name_rules.shares_name(&object.current_names, &source.current_names)
                    }),
                    NameFilter::DifferentFromSource => objects.get(&source).is_some_and(|source| {
                        name_rules.different_from(&object.current_names, &[&source.current_names])
                    }),
                    NameFilter::MatchesSourceChosenName => {
                        super::world_eval::selector_matches_chosen_card_name(
                            source, object, name_rules, state,
                        )
                    }
                    NameFilter::Alliterative => {
                        crate::program::names_are_alliterative(&object.current_names)
                    }
                    NameFilter::WordCount { count, exact } => {
                        let words = crate::program::count_words_in_names(&object.current_names);
                        let target = usize::from(*count);
                        if *exact {
                            words == target
                        } else {
                            words >= target
                        }
                    }
                }
                && if selector.zone_scope != SelectorZoneScope::Battlefield {
                    let seat = if object.zone == ObjectZone::Stack {
                        object.controller.unwrap_or(object.owner)
                    } else {
                        object.owner
                    };
                    zone_seat_matches(selector.controller, seat, object)
                } else {
                    match selector.controller {
                        ControllerSelector::Any => true,
                        ControllerSelector::SourceController => {
                            object.controller == Some(controller)
                        }
                        ControllerSelector::Opponents => object.controller.is_some_and(|owner| {
                            owner != controller
                                && !state.is_some_and(|s| {
                                    crate::variants::are_teammates(&s.seat_teams, controller, owner)
                                })
                        }),
                        ControllerSelector::NotSourceController => {
                            object.controller.is_some_and(|owner| owner != controller)
                        }
                        ControllerSelector::EnchantedPlayer => {
                            object.controller.is_some_and(|owner| {
                                objects.get(&source).is_some_and(|aura| {
                                    aura.attached_to
                                        == Some(crate::targets::TargetRef::Player(owner))
                                })
                            })
                        }

                        ControllerSelector::SourceItself => *id == source,
                        ControllerSelector::SourcePair => {
                            objects[&source].paired_with.is_some_and(|partner| {
                                (*id == source || *id == partner)
                                    && objects[&source].is_creature()
                                    && battlefield.contains(&partner)
                                    && objects.get(&partner).is_some_and(|other| {
                                        other.is_creature() && other.controller == Some(controller)
                                    })
                            })
                        }
                        ControllerSelector::SelfAtMaxSpeed => {
                            *id == source && object.controller_speed == 4
                        }
                        ControllerSelector::OwnerIsSourceController => object.owner == controller,
                        ControllerSelector::OwnerIsOpponent => {
                            object.owner != controller
                                && !state.is_some_and(|s| {
                                    crate::variants::are_teammates(
                                        &s.seat_teams,
                                        controller,
                                        object.owner,
                                    )
                                })
                        }
                        ControllerSelector::EntryChosenPermanent => {
                            state.and_then(|s| s.entry_chosen_permanent(source)) == Some(*id)
                        }
                        ControllerSelector::ChosenPlayer => object.controller.is_some_and(|ctrl| {
                            state.and_then(|s| s.entry_player_choices.get(&source).copied())
                                == Some(ctrl)
                        }),
                        ControllerSelector::ChallengeDeck => {
                            object.controller.is_some_and(|ctrl| {
                                state.and_then(|s| s.challenge_deck_seat) == Some(ctrl)
                            })
                        }
                        ControllerSelector::ChallengeHeroes => {
                            object.controller.is_some_and(|ctrl| {
                                state
                                    .and_then(|s| s.challenge_deck_seat)
                                    .is_some_and(|cd| cd != ctrl)
                            })
                        }
                    }
                }
                && selector.owner.is_none_or(|owner| match owner {
                    OwnerSelector::SourceController => object.owner == controller,
                    OwnerSelector::Opponents => {
                        object.owner != controller
                            && !state.is_some_and(|s| {
                                crate::variants::are_teammates(
                                    &s.seat_teams,
                                    controller,
                                    object.owner,
                                )
                            })
                    }
                })
                && selector.forbidden_name.as_deref().is_none_or(|forbidden| {
                    spellwake_contracts::names::EnglishCardName::new(forbidden.to_owned())
                        .ok()
                        .is_none_or(|card_name| {
                            !name_rules.has_name(&object.current_names, &card_name)
                        })
                })
                && (!selector.not_cast_from_hand || !object.cast_from_hand)
                && (!selector.is_combined || object.is_combined)
                && (!selector.is_hosted_by_source
                    || state.is_some_and(|st| st.is_hosted_at(source, *id)))
                && (!selector.adjacent_to_source
                    || state.is_some_and(|st| st.is_adjacent_in_positioning(source, *id)))
                && (!selector.on_top_of_library
                    || cards.is_some_and(|g| g.library(object.owner).first() == Some(id)))
                && selector.printing.is_none_or(|pf| {
                    if let Some(st) = state {
                        st.matches_printing_object_with_source(pf, object, Some(source))
                            .unwrap_or(false)
                    } else {
                        crate::program::matches_static_printing_metadata(
                            pf,
                            object.printing_metadata.as_deref(),
                            object.extended_printing_metadata.as_deref(),
                        )
                        .unwrap_or(false)
                    }
                })
                && selector.tabletop.is_none_or(|tf| {
                    state.is_some_and(|st| {
                        st.matches_tabletop_filter_with_source(
                            tf,
                            Some(*id),
                            object.controller.or(Some(object.owner)),
                            &object.current_colors,
                            Some(source),
                        )
                    })
                })
                && (selector.extra_flags.is_empty()
                    || super::world_eval::matches_selector_extra_flags(
                        selector.extra_flags,
                        *id,
                        object,
                        source,
                        controller,
                        objects,
                        battlefield,
                        name_rules,
                        combat,
                        state,
                        cards,
                    ))
                && selector
                    .extra_filter
                    .as_deref()
                    .is_none_or(|&extra_filter| {
                        super::world_eval::matches_selector_extra_filter(
                            extra_filter,
                            *id,
                            object,
                            source,
                            controller,
                            objects,
                            battlefield,
                            name_rules,
                            combat,
                            state,
                            cards,
                        )
                    })
        })
        .collect();
    if selector.lowest_collector_number_among_matching {
        let min_cn = matched
            .iter()
            .filter_map(|id| {
                objects
                    .get(id)
                    .and_then(|o| o.printing_metadata.as_deref())
                    .and_then(crate::program::PrintingMetadata::collector_number_value)
            })
            .min();
        return match min_cn {
            Some(min_val) => matched
                .into_iter()
                .filter(|id| {
                    objects
                        .get(id)
                        .and_then(|o| o.printing_metadata.as_deref())
                        .and_then(crate::program::PrintingMetadata::collector_number_value)
                        == Some(min_val)
                })
                .collect(),
            None => BTreeSet::new(),
        };
    }
    if selector.longest_name_among_matching {
        let ids: Vec<ObjectId> = matched.into_iter().collect();
        return crate::toolbox::query::filter_ids_by_name_extremum(
            ids.clone(),
            &ids,
            crate::toolbox::NameExtremumKind::LongestName,
            |id| {
                objects
                    .get(&id)
                    .map(|ch| std::borrow::Cow::Borrowed(&ch.current_names))
            },
        )
        .into_iter()
        .collect();
    }
    matched
}
fn static_source_condition_met(
    condition: &crate::toolbox::ConditionExpr,
    world: CharacteristicWorld<'_>,
    source: ObjectId,
    controller: SeatId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    _battlefield: &BTreeSet<ObjectId>,
) -> bool {
    let ctx = super::WorldEvalCtx {
        active_player: world.active_player,
        step: world.step,
        participants: world.participants,
        life: world.life,
        combat: world.combat,
        cards: world.cards,
        programs: world.programs,
        state: world.state,
        objects,
        source,
        controller,
        name_rules: world.name_rules,
        trigger_subject: None,
        related_player: None,
        defending_player: defending_player_for_source(world.combat, objects, source),
        mana: Some(world.mana),
    };
    super::eval_world_condition_expr(&ctx, condition)
}

/// Sum active `StaticModifierRule::DevotionBonus` values controlled by `controller` (e.g. Altar of the Pantheon).
pub(crate) fn devotion_bonus_for(
    controller: SeatId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
) -> usize {
    objects
        .values()
        .filter(|view| {
            view.zone == ObjectZone::Battlefield
                && !view.phased_out
                && view.controller == Some(controller)
        })
        .flat_map(|view| view.active_battlefield_rules())
        .filter_map(|rule| match rule {
            crate::characteristics::StaticContinuousAbility::Modifier {
                rule: crate::characteristics::StaticModifierRule::DevotionBonus(bonus),
                ..
            } => Some(usize::from(*bonus)),
            _ => None,
        })
        .sum()
}

fn devotion(
    color: Color,
    controller: SeatId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    battlefield: &BTreeSet<ObjectId>,
) -> RulesInteger {
    let base = battlefield
        .iter()
        .filter_map(|id| objects.get(id))
        .filter(|view| view.controller == Some(controller))
        .filter_map(|view| view.defined.colored_mana_symbols.get(&color))
        .fold(RulesInteger::from(0), |total, n| total.plus(n));
    let bonus = devotion_bonus_for(controller, objects);
    if bonus > 0 {
        base.plus(&RulesInteger::from_usize(bonus))
    } else {
        base
    }
}
fn numeric(
    world: CharacteristicWorld<'_>,
    expression: &NumericExpression,
    source: ObjectId,
    controller: SeatId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    battlefield: &BTreeSet<ObjectId>,
    name_rules: &NameRules,
) -> RulesInteger {
    match expression {
        NumericExpression::Literal(value) => value.clone(),
        NumericExpression::Count {
            selector,
            multiplier,
            offset,
        } => count_matching(
            selector,
            source,
            controller,
            objects,
            battlefield,
            name_rules,
            world.combat,
            Some(world.state),
            Some(world.participants),
        )
        .times(multiplier)
        .plus(offset),
        NumericExpression::ZoneCount { zone, types } => match zone {
            StaticZone::ControlledBattlefield => RulesInteger::from_usize(
                battlefield
                    .iter()
                    .filter(|id| {
                        let object = &objects[id];
                        object.controller == Some(controller)
                            && types.matches_any(&object.current_types)
                    })
                    .count(),
            ),
            StaticZone::OwnGraveyard => RulesInteger::from_usize(
                objects
                    .values()
                    .filter(|card| {
                        card.zone == ObjectZone::Graveyard(controller)
                            && types.matches_any(&card.current_types)
                    })
                    .count(),
            ),
            StaticZone::OwnHand => RulesInteger::from_usize(
                objects
                    .values()
                    .filter(|card| {
                        card.zone == ObjectZone::Hand(controller)
                            && types.matches_any(&card.current_types)
                    })
                    .count(),
            ),
            StaticZone::AllGraveyards => RulesInteger::from_usize(
                objects
                    .values()
                    .filter(|card| {
                        matches!(card.zone, ObjectZone::Graveyard(_))
                            && types.matches_any(&card.current_types)
                            && object_within_roi(&world, controller, card)
                    })
                    .count(),
            ),
            StaticZone::AnyBattlefield => RulesInteger::from_usize(
                battlefield
                    .iter()
                    .filter(|id| {
                        let card = &objects[id];
                        types.matches_any(&card.current_types)
                            && object_within_roi(&world, controller, card)
                    })
                    .count(),
            ),
            StaticZone::OwnExile => RulesInteger::from_usize(
                objects
                    .values()
                    .filter(|card| {
                        card.zone == ObjectZone::Exile
                            && card.owner == controller
                            && types.matches_any(&card.current_types)
                    })
                    .count(),
            ),
            StaticZone::AllExile => RulesInteger::from_usize(
                objects
                    .values()
                    .filter(|card| {
                        card.zone == ObjectZone::Exile
                            && types.matches_any(&card.current_types)
                            && object_within_roi(&world, controller, card)
                    })
                    .count(),
            ),
            StaticZone::LinkedExile => RulesInteger::from_usize(
                world.state.imprinted_cards.get(&source).map_or(0, |ids| {
                    ids.iter()
                        .filter(|id| {
                            objects.get(id).is_some_and(|card| {
                                card.zone == ObjectZone::Exile
                                    && types.matches_any(&card.current_types)
                            })
                        })
                        .count()
                }),
            ),
            StaticZone::SourceObject => RulesInteger::from_usize(usize::from(
                objects
                    .get(&source)
                    .is_some_and(|card| types.matches_any(&card.current_types)),
            )),
            StaticZone::ChosenObject => RulesInteger::from_usize(usize::from(
                world
                    .state
                    .entry_chosen_permanent(source)
                    .and_then(|chosen| objects.get(&chosen))
                    .is_some_and(|card| types.matches_any(&card.current_types)),
            )),
        },
        NumericExpression::Counters {
            source: linked,
            kind,
        } => match linked {
            Some(target) => world.state.permanent_counter_count(*target, *kind),
            None => match kind {
                crate::effects::CounterKind::Blessing => objects
                    .get(&source)
                    .map_or_else(|| 0.into(), |object| object.blessing_counters.clone()),
                crate::effects::CounterKind::Charge => objects
                    .get(&source)
                    .map_or_else(|| 0.into(), |object| object.charge_counters.clone()),
                other => world.state.permanent_counter_count(source, *other),
            },
        },
        NumericExpression::ImprintedStat { stat, total } => {
            if *total {
                imprinted_creatures(source, objects)
                    .filter_map(|card| card.power_toughness.as_ref())
                    .fold(0.into(), |acc, pt| {
                        let val = match stat {
                            crate::program::ObjectStatKind::Power => &pt.derived.power,
                            crate::program::ObjectStatKind::Toughness => &pt.derived.toughness,
                            crate::program::ObjectStatKind::BasePower => &pt.base.power,
                            crate::program::ObjectStatKind::BaseToughness => &pt.base.toughness,
                            crate::program::ObjectStatKind::ManaValue
                            | crate::program::ObjectStatKind::Loyalty
                            | crate::program::ObjectStatKind::ColorCount
                            | crate::program::ObjectStatKind::MutatedCount
                            | crate::program::ObjectStatKind::Intensity
                            | crate::program::ObjectStatKind::TimesAttackedThisTurn
                            | crate::program::ObjectStatKind::EntryChosenNumber
                            | crate::program::ObjectStatKind::ColoredManaSymbols
                            | crate::program::ObjectStatKind::ManaSymbolsOfColor(_)
                            | crate::program::ObjectStatKind::TimesRegeneratedThisTurn
                            | crate::program::ObjectStatKind::TotalToxic
                            | crate::program::ObjectStatKind::ModesChosen
                            | crate::program::ObjectStatKind::HasNonKeywordAbilities
                            | crate::program::ObjectStatKind::WordsInName
                            | crate::program::ObjectStatKind::UniqueVowelsInName
                            | crate::program::ObjectStatKind::ChosenLetterCountInName(_)
                            | crate::program::ObjectStatKind::LinesOfRulesText
                            | crate::program::ObjectStatKind::LinesOfFlavorText
                            | crate::program::ObjectStatKind::CapitalLettersInRulesText
                            | crate::program::ObjectStatKind::PunctuationMarksInTextBox
                            | crate::program::ObjectStatKind::MaxNumberInTextBox
                            | crate::program::ObjectStatKind::RefersToAnyCounter
                            | crate::program::ObjectStatKind::ChecklistAllMarked
                            | crate::program::ObjectStatKind::TriggeredAbilityCount
                            | crate::program::ObjectStatKind::HasHat
                            | crate::program::ObjectStatKind::HeldAboveBattlefield
                            | crate::program::ObjectStatKind::HandsTouchingCount
                            | crate::program::ObjectStatKind::DiceInStack
                            | crate::program::ObjectStatKind::ArtCracksCovered
                            | crate::program::ObjectStatKind::SignaturesCount
                            | crate::program::ObjectStatKind::UntouchedItemsInArtCount
                            | crate::program::ObjectStatKind::StoredDieResultsCount
                            | crate::program::ObjectStatKind::StoredDieResultAt(_)
                            | crate::program::ObjectStatKind::BingoRowsCompleted
                            | crate::program::ObjectStatKind::HasRarityMask(_)
                            | crate::program::ObjectStatKind::SharedCardTypesWithSourceExiled
                            | crate::program::ObjectStatKind::SharedColorsWithSourceChosen
                            | crate::program::ObjectStatKind::ExcessDamageDealtThisResolution
                            | crate::program::ObjectStatKind::MarkedDamage => {
                                return acc;
                            }
                        };
                        acc.plus(val)
                    })
            } else {
                last_imprinted_creature(source, objects)
                    .and_then(|donor| donor.power_toughness.as_ref())
                    .map_or_else(
                        || 0.into(),
                        |pt| match stat {
                            crate::program::ObjectStatKind::Power => pt.derived.power.clone(),
                            crate::program::ObjectStatKind::Toughness => {
                                pt.derived.toughness.clone()
                            }
                            crate::program::ObjectStatKind::BasePower => pt.base.power.clone(),
                            crate::program::ObjectStatKind::BaseToughness => {
                                pt.base.toughness.clone()
                            }
                            crate::program::ObjectStatKind::ManaValue
                            | crate::program::ObjectStatKind::Loyalty
                            | crate::program::ObjectStatKind::ColorCount
                            | crate::program::ObjectStatKind::MutatedCount
                            | crate::program::ObjectStatKind::Intensity
                            | crate::program::ObjectStatKind::TimesAttackedThisTurn
                            | crate::program::ObjectStatKind::EntryChosenNumber
                            | crate::program::ObjectStatKind::ColoredManaSymbols
                            | crate::program::ObjectStatKind::ManaSymbolsOfColor(_)
                            | crate::program::ObjectStatKind::TimesRegeneratedThisTurn
                            | crate::program::ObjectStatKind::TotalToxic
                            | crate::program::ObjectStatKind::ModesChosen
                            | crate::program::ObjectStatKind::HasNonKeywordAbilities
                            | crate::program::ObjectStatKind::WordsInName
                            | crate::program::ObjectStatKind::UniqueVowelsInName
                            | crate::program::ObjectStatKind::ChosenLetterCountInName(_)
                            | crate::program::ObjectStatKind::LinesOfRulesText
                            | crate::program::ObjectStatKind::LinesOfFlavorText
                            | crate::program::ObjectStatKind::CapitalLettersInRulesText
                            | crate::program::ObjectStatKind::PunctuationMarksInTextBox
                            | crate::program::ObjectStatKind::MaxNumberInTextBox
                            | crate::program::ObjectStatKind::RefersToAnyCounter
                            | crate::program::ObjectStatKind::ChecklistAllMarked
                            | crate::program::ObjectStatKind::TriggeredAbilityCount
                            | crate::program::ObjectStatKind::HasHat
                            | crate::program::ObjectStatKind::HeldAboveBattlefield
                            | crate::program::ObjectStatKind::HandsTouchingCount
                            | crate::program::ObjectStatKind::DiceInStack
                            | crate::program::ObjectStatKind::ArtCracksCovered
                            | crate::program::ObjectStatKind::SignaturesCount
                            | crate::program::ObjectStatKind::UntouchedItemsInArtCount
                            | crate::program::ObjectStatKind::StoredDieResultsCount
                            | crate::program::ObjectStatKind::StoredDieResultAt(_)
                            | crate::program::ObjectStatKind::BingoRowsCompleted
                            | crate::program::ObjectStatKind::HasRarityMask(_)
                            | crate::program::ObjectStatKind::SharedCardTypesWithSourceExiled
                            | crate::program::ObjectStatKind::SharedColorsWithSourceChosen
                            | crate::program::ObjectStatKind::ExcessDamageDealtThisResolution
                            | crate::program::ObjectStatKind::MarkedDamage => 0.into(),
                        },
                    )
            }
        }
        NumericExpression::PlayerStat(stat) => match stat {
            StaticPlayerStat::Devotion(color) => devotion(*color, controller, objects, battlefield),
            StaticPlayerStat::ManaInPool(kind) => world
                .mana
                .get(&(controller, *kind))
                .cloned()
                .unwrap_or_else(|| 0.into()),
            StaticPlayerStat::TotalUnspentMana => world
                .mana
                .iter()
                .filter(|((seat, _), _)| *seat == controller)
                .fold(RulesInteger::from(0), |acc, (_, amt)| acc.plus(amt)),
            StaticPlayerStat::HalfHighestOpponentLife => world
                .life
                .and_then(|life| {
                    world
                        .participants
                        .iter()
                        .copied()
                        .filter(|player| {
                            world
                                .state
                                .is_opponent_of(world.participants, controller, *player)
                        })
                        .filter_map(|player| life.get(player))
                        .max()
                })
                .map(RulesInteger::nonnegative_half_rounded_up)
                .unwrap_or_else(|| 0.into()),
            StaticPlayerStat::OwnGraveyardGreatestCreaturePower => objects
                .values()
                .filter(|card| card.zone == ObjectZone::Graveyard(controller) && card.is_creature())
                .filter_map(|card| {
                    card.power_toughness
                        .as_ref()
                        .map(|pt| pt.derived.power.clone())
                })
                .max()
                .unwrap_or_else(|| 0.into()),
            StaticPlayerStat::OtherControlledCreatureCounters(kind) => battlefield
                .iter()
                .filter(|id| **id != source)
                .filter(|id| {
                    let obj = &objects[id];
                    obj.controller == Some(controller) && obj.is_creature()
                })
                .fold(RulesInteger::from(0), |acc, id| {
                    acc.plus(&world.state.permanent_counter_count(*id, *kind))
                }),
            StaticPlayerStat::OwnGraveyardWithCycling => RulesInteger::from_usize(
                objects
                    .values()
                    .filter(|card| {
                        card.zone == ObjectZone::Graveyard(controller)
                            && (card.printed_text.activated.iter().any(|ab| {
                                card.abilities.activated.contains(&ab.id)
                                    && matches!(
                                        ab.source_cost,
                                        crate::activated::SourceCost::HandDiscardSelf(
                                            crate::activated::HandDiscardKeyword::Cycling
                                        )
                                    )
                            }) || card.granted_activated.values().any(|ab| {
                                matches!(
                                    ab.source_cost,
                                    crate::activated::SourceCost::HandDiscardSelf(
                                        crate::activated::HandDiscardKeyword::Cycling
                                    )
                                )
                            }))
                    })
                    .count(),
            ),
        },
        NumericExpression::AttachedAurasAndEquipment { multiplier } => RulesInteger::from_usize(
            battlefield
                .iter()
                .filter(|id| {
                    let object = &objects[id];
                    object.attached_to == Some(crate::targets::TargetRef::Object(source))
                        && match object.attachment_kind {
                            Some(crate::attachment::AttachmentKind::Equipment) => {
                                object.has_type(CardType::Artifact)
                            }
                            Some(crate::attachment::AttachmentKind::Aura(_)) => {
                                object.has_type(CardType::Enchantment)
                            }
                            _ => false,
                        }
                })
                .count(),
        )
        .times(multiplier),
        NumericExpression::ConditionalBonus { condition, bonus } => {
            let active = match condition {
                StaticBonusCondition::DuringControllersTurn => {
                    world.state.is_active_seat(world.active_player, controller)
                }
                StaticBonusCondition::ControlledLandsAtLeast(minimum) => {
                    let lands = battlefield
                        .iter()
                        .filter(|id| {
                            objects[id].controller == Some(controller)
                                && objects[id].has_type(CardType::Land)
                        })
                        .count();
                    lands >= usize::from(*minimum)
                }
            };
            if active { bonus.clone() } else { 0.into() }
        }
        NumericExpression::Eval(expr) => {
            let ctx = super::WorldEvalCtx {
                active_player: world.active_player,
                step: world.step,
                participants: world.participants,
                life: world.life,
                combat: world.combat,
                cards: world.cards,
                programs: world.programs,
                state: world.state,
                objects,
                source,
                controller,
                name_rules: world.name_rules,
                trigger_subject: None,
                related_player: None,
                defending_player: defending_player_for_source(world.combat, objects, source),
                mana: Some(world.mana),
            };
            super::eval_world_value_expr(&ctx, expr)
        }
        NumericExpression::Add(lhs, rhs) => {
            let a = numeric(
                world,
                lhs,
                source,
                controller,
                objects,
                battlefield,
                name_rules,
            );
            let b = numeric(
                world,
                rhs,
                source,
                controller,
                objects,
                battlefield,
                name_rules,
            );
            a.plus(&b)
        }
        NumericExpression::Scale {
            expr,
            multiplier,
            offset,
        } => numeric(
            world,
            expr,
            source,
            controller,
            objects,
            battlefield,
            name_rules,
        )
        .times(multiplier)
        .plus(offset),
        NumericExpression::Cap { expr, max } => numeric(
            world,
            expr,
            source,
            controller,
            objects,
            battlefield,
            name_rules,
        )
        .min(max.clone()),
        NumericExpression::PerRecipient(metric) => eval_recipient_metric(
            world,
            metric,
            source,
            source,
            controller,
            objects,
            battlefield,
            name_rules,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_recipient_metric(
    world: CharacteristicWorld<'_>,
    metric: &RecipientMetric,
    recipient: ObjectId,
    source: ObjectId,
    controller: SeatId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    battlefield: &BTreeSet<ObjectId>,
    name_rules: &NameRules,
) -> RulesInteger {
    match metric {
        RecipientMetric::AttachedMatching(filter) => {
            let ctx = super::world_eval::WorldEvalCtx {
                active_player: world.active_player,
                step: world.step,
                participants: world.participants,
                life: world.life,
                combat: world.combat,
                cards: world.cards,
                programs: world.programs,
                state: world.state,
                objects,
                source,
                controller,
                name_rules,
                trigger_subject: Some(recipient),
                related_player: None,
                defending_player: defending_player_for_source(world.combat, objects, source),
                mana: Some(world.mana),
            };
            RulesInteger::from_usize(
                battlefield
                    .iter()
                    .filter(|id| {
                        let obj = &objects[id];
                        obj.attached_to == Some(crate::targets::TargetRef::Object(recipient))
                            && super::world_eval::matches_world_object_filter(&ctx, **filter, obj)
                    })
                    .count(),
            )
        }
        RecipientMetric::BushidoTotal => objects.get(&recipient).map_or_else(
            || 0.into(),
            |obj| {
                obj.printed_text
                    .triggered
                    .iter()
                    .filter_map(crate::program::TriggeredAbility::as_combat_keyword)
                    .chain(obj.granted_combat_keywords.values().flatten())
                    .fold(RulesInteger::from(0), |acc, kw| match kw {
                        crate::program::CombatTriggerKeyword::Bushido(n) => acc.plus(n),
                        _ => acc,
                    })
            },
        ),
        RecipientMetric::CreatureTypeCount => objects.get(&recipient).map_or_else(
            || RulesInteger::from(0),
            |object| RulesInteger::from_usize(object.current_creature_subtypes.len()),
        ),
        RecipientMetric::CounterCount(kind) => match kind {
            Some(k) => world.state.permanent_counter_count(recipient, *k),
            None => world.state.total_permanent_counters(recipient),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn numeric_for_recipient(
    world: CharacteristicWorld<'_>,
    value: &NumericExpression,
    recipient: ObjectId,
    source: ObjectId,
    controller: SeatId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    battlefield: &BTreeSet<ObjectId>,
    name_rules: &NameRules,
) -> RulesInteger {
    match value {
        NumericExpression::PerRecipient(metric) => eval_recipient_metric(
            world,
            metric,
            recipient,
            source,
            controller,
            objects,
            battlefield,
            name_rules,
        ),
        NumericExpression::Eval(_) if value.is_per_recipient() => numeric(
            world,
            value,
            recipient,
            controller,
            objects,
            battlefield,
            name_rules,
        ),
        NumericExpression::Add(lhs, rhs) => numeric_for_recipient(
            world,
            lhs,
            recipient,
            source,
            controller,
            objects,
            battlefield,
            name_rules,
        )
        .plus(&numeric_for_recipient(
            world,
            rhs,
            recipient,
            source,
            controller,
            objects,
            battlefield,
            name_rules,
        )),
        NumericExpression::Scale {
            expr,
            multiplier,
            offset,
        } => numeric_for_recipient(
            world,
            expr,
            recipient,
            source,
            controller,
            objects,
            battlefield,
            name_rules,
        )
        .times(multiplier)
        .plus(offset),
        NumericExpression::Cap { expr, max } => numeric_for_recipient(
            world,
            expr,
            recipient,
            source,
            controller,
            objects,
            battlefield,
            name_rules,
        )
        .min(max.clone()),
        other => numeric(
            world,
            other,
            source,
            controller,
            objects,
            battlefield,
            name_rules,
        ),
    }
}

fn defending_player_for_source(
    combat: Option<&crate::combat::CombatState>,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    source: ObjectId,
) -> Option<SeatId> {
    combat.and_then(|c| {
        c.attacker(source)
            .or_else(|| {
                objects.get(&source).and_then(|o| match o.attached_to {
                    Some(crate::targets::TargetRef::Object(host)) => c.attacker(host),
                    _ => None,
                })
            })
            .map(crate::combat::AttackingCreature::defender)
    })
}
// Private wrapper forwarding the same borrowed layer-evaluation context to select_affected.
#[allow(clippy::too_many_arguments)]
pub(super) fn count_matching(
    selector: &PermanentSelector,
    source: ObjectId,
    controller: SeatId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    battlefield: &BTreeSet<ObjectId>,
    name_rules: &NameRules,
    combat: Option<&crate::combat::CombatState>,
    state: Option<&super::CharacteristicState>,
    participants: Option<&[SeatId]>,
) -> RulesInteger {
    let mut selected = select_affected(
        selector,
        source,
        controller,
        objects,
        battlefield,
        name_rules,
        combat,
        state,
        None,
    );
    if let (Some(st), Some(seats)) = (state, participants)
        && st.range_of_influence.is_some()
    {
        selected.retain(|id| {
            objects.get(id).is_some_and(|o| {
                st.object_within_roi(seats, controller, o.object, o.controller, o.owner)
            })
        });
    }
    selected
        .iter()
        .fold(0.into(), |count: RulesInteger, _| count.plus(&1.into()))
}
/// Query one already evaluated exact world using the same count semantics as
/// static numeric expressions. Callers supply its matching physical registry.
#[allow(clippy::too_many_arguments)]
pub(crate) fn count_permanents(
    cards: &GameObjects,
    evaluated: &EvaluatedCharacteristics,
    source: ObjectId,
    controller: SeatId,
    selector: &PermanentSelector,
    name_rules: &NameRules,
    state: Option<&super::CharacteristicState>,
    participants: Option<&[SeatId]>,
) -> RulesInteger {
    let battlefield = cards
        .iter()
        .filter(|card| {
            card.zone() == ObjectZone::Battlefield && evaluated.objects.contains_key(&card.id())
        })
        .map(|card| card.id())
        .collect();
    count_matching(
        selector,
        source,
        controller,
        &evaluated.objects,
        &battlefield,
        name_rules,
        None,
        state,
        participants,
    )
}
/// Whether a battlefield `selector` hosted by `source` (`controller`) matches `candidate`.
pub(crate) fn selector_matches_permanent(
    cards: &GameObjects,
    evaluated: &EvaluatedCharacteristics,
    source: ObjectId,
    controller: SeatId,
    selector: &PermanentSelector,
    candidate: ObjectId,
    name_rules: &NameRules,
) -> bool {
    selector_matches_permanent_with_state(
        cards, evaluated, source, controller, selector, candidate, name_rules, None,
    )
}

/// Whether a battlefield `selector` hosted by `source` (`controller`) matches a permanent
/// that has already left the battlefield (e.g. sacrificed as part of a mana ability's cost,
/// CR 106.12 / 608.2h), using its last-known battlefield `ObjectCharacteristics`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn selector_matches_permanent_lki(
    cards: &GameObjects,
    evaluated: &EvaluatedCharacteristics,
    source: ObjectId,
    controller: SeatId,
    selector: &PermanentSelector,
    lki: &ObjectCharacteristics,
    name_rules: &NameRules,
) -> bool {
    let mut objects = evaluated.objects.clone();
    let mut lki_entry = lki.clone();
    lki_entry.zone = ObjectZone::Battlefield;
    let candidate = lki_entry.object;
    objects.insert(candidate, lki_entry);
    let mut battlefield: BTreeSet<ObjectId> = cards
        .iter()
        .filter(|card| card.zone() == ObjectZone::Battlefield && objects.contains_key(&card.id()))
        .map(|card| card.id())
        .collect();
    battlefield.insert(candidate);
    select_affected(
        selector,
        source,
        controller,
        &objects,
        &battlefield,
        name_rules,
        None,
        None,
        Some(cards),
    )
    .contains(&candidate)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn selector_matches_permanent_with_state(
    cards: &GameObjects,
    evaluated: &EvaluatedCharacteristics,
    source: ObjectId,
    controller: SeatId,
    selector: &PermanentSelector,
    candidate: ObjectId,
    name_rules: &NameRules,
    state: Option<&super::CharacteristicState>,
) -> bool {
    let battlefield = cards
        .iter()
        .filter(|card| {
            card.zone() == ObjectZone::Battlefield && evaluated.objects.contains_key(&card.id())
        })
        .map(|card| card.id())
        .collect();
    select_affected(
        selector,
        source,
        controller,
        &evaluated.objects,
        &battlefield,
        name_rules,
        None,
        state,
        Some(cards),
    )
    .contains(&candidate)
}

/// CR 614.12 variant of `selector_matches_permanent_with_state` that derives the battlefield
/// candidate set from `evaluated.objects` rather than `cards`, allowing prospective entering
/// permanents to be tested against active battlefield/temporary continuous effects.
#[allow(clippy::too_many_arguments)]
pub(crate) fn selector_matches_prospective_permanent_with_state(
    cards: &GameObjects,
    evaluated: &EvaluatedCharacteristics,
    source: ObjectId,
    controller: SeatId,
    selector: &PermanentSelector,
    candidate: ObjectId,
    name_rules: &NameRules,
    state: Option<&super::CharacteristicState>,
) -> bool {
    let battlefield = evaluated
        .objects
        .iter()
        .filter(|(_, obj)| obj.zone == ObjectZone::Battlefield)
        .map(|(&id, _)| id)
        .collect();
    select_affected(
        selector,
        source,
        controller,
        &evaluated.objects,
        &battlefield,
        name_rules,
        None,
        state,
        Some(cards),
    )
    .contains(&candidate)
}

/// Match an activated-ability source against a static activation-prevention selector.
///
/// Under CR 602.2 / Pithing Needle / Phyrexian Revoker / Sorcerous Spyglass / Disruptor Flute,
/// restrictions referencing "sources with the chosen name" apply in ANY zone (including hand,
/// graveyard, exile, and command zone), whereas permanent-type locks (e.g. Cursed Totem
/// "creatures", Collector Ouphe "artifacts") only apply on the battlefield (CR 109.2).
#[allow(clippy::too_many_arguments)]
pub(crate) fn selector_matches_activation_source_with_state(
    cards: &GameObjects,
    evaluated: &EvaluatedCharacteristics,
    source: ObjectId,
    controller: SeatId,
    selector: &PermanentSelector,
    candidate: ObjectId,
    name_rules: &NameRules,
    state: Option<&super::CharacteristicState>,
) -> bool {
    let mut scope_ids: BTreeSet<ObjectId> = cards
        .iter()
        .filter(|card| {
            card.zone() == ObjectZone::Battlefield && evaluated.objects.contains_key(&card.id())
        })
        .map(|card| card.id())
        .collect();
    let matches_any_zone_by_name = selector.name == NameFilter::MatchesSourceChosenName
        || selector.extra_filter.as_deref().is_some_and(|ef| {
            ef.any_clause(|c| {
                c.flags
                    .contains(crate::program::ObjectFilterFlags::MATCHES_CHOSEN_NAME)
            })
        });
    if matches_any_zone_by_name && evaluated.objects.contains_key(&candidate) {
        scope_ids.insert(candidate);
    }
    select_affected(
        selector,
        source,
        controller,
        &evaluated.objects,
        &scope_ids,
        name_rules,
        None,
        state,
        Some(cards),
    )
    .contains(&candidate)
}
/// Collect all colored mana types present among battlefield permanents matching `selector`.
pub(crate) fn colors_among_permanents(
    cards: &GameObjects,
    evaluated: &EvaluatedCharacteristics,
    source: ObjectId,
    controller: SeatId,
    selector: &PermanentSelector,
    name_rules: &NameRules,
) -> BTreeSet<crate::mana::ManaType> {
    let battlefield = cards
        .iter()
        .filter(|card| {
            card.zone() == ObjectZone::Battlefield && evaluated.objects.contains_key(&card.id())
        })
        .map(|card| card.id())
        .collect();
    select_affected(
        selector,
        source,
        controller,
        &evaluated.objects,
        &battlefield,
        name_rules,
        None,
        None,
        Some(cards),
    )
    .into_iter()
    .filter_map(|id| evaluated.objects.get(&id))
    .flat_map(|obj| obj.current_colors.iter().copied())
    .map(|color| match color {
        Color::White => crate::mana::ManaType::White,
        Color::Blue => crate::mana::ManaType::Blue,
        Color::Black => crate::mana::ManaType::Black,
        Color::Red => crate::mana::ManaType::Red,
        Color::Green => crate::mana::ManaType::Green,
    })
    .collect()
}
fn last_imprinted_creature(
    source: ObjectId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
) -> Option<&ObjectCharacteristics> {
    imprinted_creatures(source, objects).next_back()
}

fn imprinted_creatures(
    source: ObjectId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
) -> impl DoubleEndedIterator<Item = &ObjectCharacteristics> {
    objects
        .get(&source)
        .into_iter()
        .flat_map(|source| &source.imprinted_cards)
        .filter_map(|id| objects.get(id))
        .filter(|card| card.zone == ObjectZone::Exile && card.is_creature())
}

fn static_subtype(
    operand: &StaticSubtypeOperand,
    source: ObjectId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
) -> BTreeSet<spellwake_contracts::creature_types::CreatureTypeId> {
    match operand {
        StaticSubtypeOperand::ImprintedCreatureTypes { keep } => {
            let mut subtypes = keep.clone();
            if let Some(donor) = last_imprinted_creature(source, objects) {
                subtypes.extend(&donor.current_creature_subtypes);
            }
            subtypes
        }
        StaticSubtypeOperand::Literal(value) => value.clone(),
        StaticSubtypeOperand::SourceEntryCreatureType => objects
            .get(&source)
            .and_then(|object| object.entry_creature_type)
            .into_iter()
            .collect(),
        StaticSubtypeOperand::SourceCurrentSubtypes => {
            objects[&source].current_creature_subtypes.clone()
        }
        StaticSubtypeOperand::AllCreatureTypes => vocabulary
            .members()
            .iter()
            .filter_map(|name| vocabulary.resolve_label(name))
            .collect(),
    }
}
fn resolve_all_nonlegendary_creature_names(
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    state: &super::CharacteristicState,
) -> spellwake_contracts::names::ObjectNames {
    let mut names = state.nonlegendary_creature_card_names.clone();
    for obj in objects.values() {
        if !obj.is_token
            && obj.defined.types.contains(&CardType::Creature)
            && !obj
                .defined
                .supertypes
                .contains(&crate::program::Supertype::Legendary)
        {
            names.add(&obj.defined.names);
        }
    }
    names
}

fn static_land_subtype(
    operand: &StaticLandSubtypeOperand,
    source: ObjectId,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    state: &super::CharacteristicState,
) -> BTreeSet<crate::land::LandType> {
    match operand {
        StaticLandSubtypeOperand::Literal(value) => value.clone(),
        StaticLandSubtypeOperand::SourceCurrentLandSubtypes => {
            objects[&source].current_land_subtypes.clone()
        }
        StaticLandSubtypeOperand::SourceEntryBasicLandType => {
            let chosen = match state.entry_option_choices.get(&source).copied() {
                Some(0) => Some(crate::land::LandType::Plains),
                Some(1) => Some(crate::land::LandType::Island),
                Some(2) => Some(crate::land::LandType::Swamp),
                Some(3) => Some(crate::land::LandType::Mountain),
                Some(4) => Some(crate::land::LandType::Forest),
                _ => None,
            };
            chosen.into_iter().collect()
        }
        StaticLandSubtypeOperand::SourceEntrySecondBasicLandType => state
            .entry_option_choices
            .get(&source)
            .copied()
            .and_then(crate::land::decode_basic_land_type_pair)
            .map(|(_, second)| second)
            .into_iter()
            .collect(),
    }
}
/// Evaluate live per-object `WhileTarget*` duration predicates against the current
/// world snapshot (CR 611.2b). `watch` is `effect.condition_object.unwrap_or(obj_id)`.
fn is_target_duration_active(
    duration: ResolvedDuration,
    watch: ObjectId,
    world: CharacteristicWorld<'_>,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    battlefield: &BTreeSet<ObjectId>,
) -> bool {
    let on_battlefield = || {
        world.cards.get(watch).is_some_and(|card| {
            card.zone() == ObjectZone::Battlefield && world.cards.phased_out_under(watch).is_none()
        })
    };
    match duration {
        ResolvedDuration::WhileTargetHasCounter(kind) => {
            on_battlefield()
                && world
                    .state
                    .permanent_counter_count(watch, kind)
                    .is_positive()
        }
        ResolvedDuration::WhilePlayerHasCounter { player, counter } => player.is_some_and(|seat| {
            world
                .state
                .player_counter_count(seat, &counter)
                .is_positive()
        }),
        ResolvedDuration::WhileTargetEnchanted => {
            on_battlefield()
                && battlefield.iter().any(|aid| {
                    objects.get(aid).is_some_and(|att| {
                        att.attached_to == Some(crate::targets::TargetRef::Object(watch))
                            && att.has_type(CardType::Enchantment)
                            && matches!(
                                att.attachment_kind,
                                Some(crate::attachment::AttachmentKind::Aura(_))
                            )
                    })
                })
        }
        ResolvedDuration::WhileTargetHaunted => {
            on_battlefield()
                && world
                    .state
                    .haunting_target
                    .values()
                    .any(|&haunted| haunted == watch)
        }
        ResolvedDuration::WhileTargetTapped => world.cards.get(watch).is_some_and(|card| {
            card.zone() == ObjectZone::Battlefield
                && world.cards.phased_out_under(watch).is_none()
                && card.tapped() == Some(true)
        }),
        _ => true,
    }
}

fn generate(
    world: CharacteristicWorld<'_>,
    instance: Instance<'_>,
    bucket: CharacteristicBucket,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    battlefield: &BTreeSet<ObjectId>,
    bindings: &BTreeMap<EffectInstanceKey, PassBinding>,
    name_rules: &NameRules,
) -> Result<GeneratedComponent, CharacteristicInvariantError> {
    let (affected, operation) = match instance.origin {
        InstanceOrigin::Emblem(emblem) => {
            let affected = match bindings.get(&instance.key) {
                Some(PassBinding::Processed(affected)) => affected.clone(),
                _ => battlefield
                    .iter()
                    .copied()
                    .filter(|id| {
                        objects.get(id).is_some_and(|object| {
                            object.is_creature() && object.controller == Some(emblem.controller)
                        })
                    })
                    .collect(),
            };
            let crate::emblem::EmblemDefinition::ControlledCreatureBonus {
                power_toughness,
                keywords,
            } = &emblem.definition
            else {
                return Err(CharacteristicInvariantError::NoEligibleComponent);
            };
            let operation = match bucket {
                CharacteristicBucket::Abilities => Some(ResolvedPart::Abilities(
                    AbilityChange::grant_keywords(keywords.iter().copied()),
                )),
                CharacteristicBucket::ModifyPT => {
                    Some(ResolvedPart::ModifyPT(power_toughness.clone()))
                }
                _ => None,
            };
            (affected, operation)
        }
        InstanceOrigin::GrantedStatic { .. } => {
            return Err(CharacteristicInvariantError::NoEligibleComponent);
        }
        InstanceOrigin::AbilitySticker {
            object,
            ordinal,
            row,
        } => {
            let affected = if objects.get(&object).is_some_and(|o| {
                matches!(
                    o.zone,
                    ObjectZone::Battlefield
                        | ObjectZone::Graveyard(_)
                        | ObjectZone::Exile
                        | ObjectZone::Stack
                        | ObjectZone::Command
                )
            }) {
                BTreeSet::from([object])
            } else {
                BTreeSet::new()
            };
            let operation = if bucket == CharacteristicBucket::Abilities {
                let mut inherited = super::InheritedAbilities::default();
                inherited.keywords.extend(row.keywords.iter().copied());
                inherited.triggered.extend(row.triggered.iter().cloned());
                for (act_idx, act) in row.activated.iter().enumerate() {
                    let mut granted = act.clone();
                    granted.id = crate::activated::ActivatedAbilityId(0);
                    let key = EffectInstanceKey::Inherited {
                        source: object,
                        ability: StaticAbilityId(0),
                        donor: object,
                        ordinal: ordinal.saturating_mul(16).saturating_add(act_idx),
                    };
                    let terms = super::inheritance::ActivationTerms {
                        oracle_text: None,
                        restriction: None,
                        loyalty: None,
                        variable_loyalty: false,
                        extra_costs: Vec::new(),
                        hybrid_symbols: Vec::new(),
                        cost_reduction: None,
                        x_mana_symbols: 0,
                        details: Default::default(),
                        origin: super::inheritance::ActivationOriginPath::direct(act.id, None),
                    };
                    inherited.activated.insert(key, (granted, terms));
                }
                Some(ResolvedPart::InheritedAbilities(Box::new(inherited)))
            } else {
                None
            };
            (affected, operation)
        }
        InstanceOrigin::PtSticker { object, row } => {
            let affected = if objects.get(&object).is_some_and(|o| {
                matches!(
                    o.zone,
                    ObjectZone::Battlefield
                        | ObjectZone::Graveyard(_)
                        | ObjectZone::Exile
                        | ObjectZone::Stack
                        | ObjectZone::Command
                ) && o.is_creature()
            }) {
                BTreeSet::from([object])
            } else {
                BTreeSet::new()
            };
            let operation = if bucket == CharacteristicBucket::SetPT {
                Some(ResolvedPart::SetPT(PowerToughness {
                    power: RulesInteger::from(i64::from(row.power)),
                    toughness: RulesInteger::from(i64::from(row.toughness)),
                }))
            } else {
                None
            };
            (affected, operation)
        }
        InstanceOrigin::EmblemStatic { emblem: _, ability }
        | InstanceOrigin::TemporaryStatic(TemporaryBattlefieldStatic { ability, .. }) => {
            let StaticContinuousAbility::Battlefield {
                selector, parts, ..
            } = ability
            else {
                return Err(CharacteristicInvariantError::NoEligibleComponent);
            };
            let (controller, sentinel, locked_objects, temp_duration) = match instance.origin {
                InstanceOrigin::EmblemStatic { emblem, .. } => (
                    emblem.controller,
                    ObjectId::SENTINEL,
                    None,
                    ResolvedDuration::NoStatedDuration,
                ),
                InstanceOrigin::TemporaryStatic(temp) => (
                    temp.controller,
                    temp.source_object.unwrap_or(ObjectId::SENTINEL),
                    temp.locked_objects.as_ref(),
                    temp.duration.clone(),
                ),
                _ => unreachable!(),
            };
            let affected = match bindings.get(&instance.key) {
                Some(PassBinding::Processed(affected)) => affected.clone(),
                _ if selector.source_condition.as_ref().is_some_and(|condition| {
                    !static_source_condition_met(
                        condition,
                        world,
                        sentinel,
                        controller,
                        objects,
                        battlefield,
                    )
                }) =>
                {
                    BTreeSet::new()
                }
                _ => {
                    let mut selected = select_affected(
                        selector,
                        sentinel,
                        controller,
                        objects,
                        battlefield,
                        name_rules,
                        world.combat,
                        Some(world.state),
                        Some(world.cards),
                    );
                    if world.state.range_of_influence.is_some() {
                        selected.retain(|id| {
                            objects
                                .get(id)
                                .is_some_and(|o| object_within_roi(&world, controller, o))
                        });
                    }
                    if let Some(locked) = locked_objects {
                        selected.retain(|id| locked.contains(id));
                    }
                    if temp_duration.is_target_bound() {
                        selected.retain(|&id| {
                            is_target_duration_active(
                                temp_duration.clone(),
                                id,
                                world,
                                objects,
                                battlefield,
                            )
                        });
                    }
                    selected
                }
            };
            let operation = if affected.is_empty() {
                None
            } else {
                let mut resolved_parts = Vec::new();
                for part in parts.0.iter().filter(|part| part.bucket() == bucket) {
                    resolved_parts.push(match part {
                        StaticPart::SetPTToOwnManaValue => {
                            let generated = affected
                                .iter()
                                .map(|id| {
                                    let value = &objects[id].defined.mana_value;
                                    (
                                        *id,
                                        ResolvedPart::SetPT(PowerToughness {
                                            power: value.clone(),
                                            toughness: value.clone(),
                                        }),
                                    )
                                })
                                .collect();
                            return Ok(GeneratedComponent {
                                key: instance.key,
                                bucket,
                                present: true,
                                affected,
                                generated,
                            });
                        }
                        StaticPart::ModifyPTPerOwnColor {
                            power,
                            toughness,
                            per_attached_equipment,
                        } => {
                            let generated = affected
                                .iter()
                                .map(|id| {
                                    let count = if *per_attached_equipment {
                                        battlefield
                                            .iter()
                                            .filter(|att_id| {
                                                let att = &objects[att_id];
                                                att.attached_to
                                                    == Some(crate::targets::TargetRef::Object(*id))
                                                    && att.attachment_kind
                                                        == Some(
                                                            crate::attachment::AttachmentKind::Equipment,
                                                        )
                                                    && att.has_type(CardType::Artifact)
                                            })
                                            .count()
                                    } else {
                                        objects[id].current_colors.len()
                                    };
                                    let n = RulesInteger::from_usize(count);
                                    (
                                        *id,
                                        ResolvedPart::ModifyPT(PowerToughness {
                                            power: power.times(&n),
                                            toughness: toughness.times(&n),
                                        }),
                                    )
                                })
                                .collect();
                            return Ok(GeneratedComponent {
                                key: instance.key,
                                bucket,
                                present: true,
                                affected,
                                generated,
                            });
                        }
                        StaticPart::ControlSourceController => ResolvedPart::Control(controller),
                        StaticPart::ControlMonarch => {
                            let Some(monarch) = world.state.monarch else {
                                continue;
                            };
                            ResolvedPart::Control(monarch)
                        }
                        StaticPart::Color(change) => {
                            ResolvedPart::Color(change.map(|operand| match operand {
                                StaticColorOperand::Literal(colors) => colors.clone(),
                                StaticColorOperand::SourceCurrentColors
                                | StaticColorOperand::SourceEntryColor => BTreeSet::new(),
                            }))
                        }
                        StaticPart::Text(change) => ResolvedPart::Text(*change),
                        StaticPart::AllColorWordsToSourceChosen => {
                            let Some(color) = objects.get(&sentinel).and_then(|o| o.entry_color)
                            else {
                                continue;
                            };
                            ResolvedPart::WordTextChange(WordTextChange::AllColorsTo(color))
                        }
                        StaticPart::Names(change) => {
                            let resolve = |operand: &StaticNameOperand| match operand {
                                StaticNameOperand::Literal(names) => names.clone(),
                                StaticNameOperand::SourceCurrentNames
                                | StaticNameOperand::SourceChosenCardName => {
                                    spellwake_contracts::names::ObjectNames::nameless()
                                }
                                StaticNameOperand::AllNonlegendaryCreatureNames => {
                                    resolve_all_nonlegendary_creature_names(objects, world.state)
                                }
                            };
                            ResolvedPart::Names(match change {
                                NameOperation::Set(names) => NameOperation::Set(resolve(names)),
                                NameOperation::Add(names) => NameOperation::Add(resolve(names)),
                            })
                        }
                        StaticPart::Type(change) => ResolvedPart::Type(TypeChange {
                            land_subtypes: match &change.land_subtypes {
                                SubtypeOperation::Keep => SubtypeOperation::Keep,
                                SubtypeOperation::Remove(values) => {
                                    SubtypeOperation::Remove(values.clone())
                                }
                                SubtypeOperation::Add(operand) => SubtypeOperation::Add(
                                    static_land_subtype(operand, sentinel, objects, world.state),
                                ),
                                SubtypeOperation::Set(operand) => SubtypeOperation::Set(
                                    static_land_subtype(operand, sentinel, objects, world.state),
                                ),
                            },
                            supertypes: change.supertypes.clone(),
                            types: change.types.clone(),
                            subtypes: match &change.subtypes {
                                SubtypeOperation::Keep => SubtypeOperation::Keep,
                                SubtypeOperation::Remove(values) => {
                                    SubtypeOperation::Remove(values.clone())
                                }
                                SubtypeOperation::Add(operand) => SubtypeOperation::Add(
                                    static_subtype(operand, sentinel, objects, world.vocabulary),
                                ),
                                SubtypeOperation::Set(operand) => SubtypeOperation::Set(
                                    static_subtype(operand, sentinel, objects, world.vocabulary),
                                ),
                            },
                        }),
                        StaticPart::TypeWithSubtypes {
                            base: change,
                            artifact_subtypes,
                            enchantment_subtypes,
                        } => ResolvedPart::TypeWithSubtypes {
                            base: TypeChange {
                                land_subtypes: match &change.land_subtypes {
                                    SubtypeOperation::Keep => SubtypeOperation::Keep,
                                    SubtypeOperation::Remove(values) => {
                                        SubtypeOperation::Remove(values.clone())
                                    }
                                    SubtypeOperation::Add(operand) => {
                                        SubtypeOperation::Add(static_land_subtype(
                                            operand,
                                            sentinel,
                                            objects,
                                            world.state,
                                        ))
                                    }
                                    SubtypeOperation::Set(operand) => {
                                        SubtypeOperation::Set(static_land_subtype(
                                            operand,
                                            sentinel,
                                            objects,
                                            world.state,
                                        ))
                                    }
                                },
                                supertypes: change.supertypes.clone(),
                                types: change.types.clone(),
                                subtypes: match &change.subtypes {
                                    SubtypeOperation::Keep => SubtypeOperation::Keep,
                                    SubtypeOperation::Remove(values) => {
                                        SubtypeOperation::Remove(values.clone())
                                    }
                                    SubtypeOperation::Add(operand) => {
                                        SubtypeOperation::Add(static_subtype(
                                            operand,
                                            sentinel,
                                            objects,
                                            world.vocabulary,
                                        ))
                                    }
                                    SubtypeOperation::Set(operand) => {
                                        SubtypeOperation::Set(static_subtype(
                                            operand,
                                            sentinel,
                                            objects,
                                            world.vocabulary,
                                        ))
                                    }
                                },
                            },
                            artifact_subtypes: artifact_subtypes.clone(),
                            enchantment_subtypes: enchantment_subtypes.clone(),
                        },
                        StaticPart::SetPT(pair) => ResolvedPart::SetPT(PowerToughness {
                            power: numeric(
                                world,
                                &pair.power,
                                sentinel,
                                controller,
                                objects,
                                battlefield,
                                name_rules,
                            ),
                            toughness: numeric(
                                world,
                                &pair.toughness,
                                sentinel,
                                controller,
                                objects,
                                battlefield,
                                name_rules,
                            ),
                        }),
                        StaticPart::SetPower(expr) => ResolvedPart::SetPower(numeric(
                            world,
                            expr,
                            sentinel,
                            controller,
                            objects,
                            battlefield,
                            name_rules,
                        )),
                        StaticPart::SetToughness(expr) => ResolvedPart::SetToughness(numeric(
                            world,
                            expr,
                            sentinel,
                            controller,
                            objects,
                            battlefield,
                            name_rules,
                        )),
                        StaticPart::ModifyPT(pair)
                            if pair.power.is_per_recipient()
                                || pair.toughness.is_per_recipient() =>
                        {
                            let generated = affected
                                .iter()
                                .map(|id| {
                                    (
                                        *id,
                                        ResolvedPart::ModifyPT(PowerToughness {
                                            power: numeric_for_recipient(
                                                world,
                                                &pair.power,
                                                *id,
                                                sentinel,
                                                controller,
                                                objects,
                                                battlefield,
                                                name_rules,
                                            ),
                                            toughness: numeric_for_recipient(
                                                world,
                                                &pair.toughness,
                                                *id,
                                                sentinel,
                                                controller,
                                                objects,
                                                battlefield,
                                                name_rules,
                                            ),
                                        }),
                                    )
                                })
                                .collect();
                            return Ok(GeneratedComponent {
                                key: instance.key,
                                bucket,
                                present: true,
                                affected,
                                generated,
                            });
                        }
                        StaticPart::ModifyPT(pair) => ResolvedPart::ModifyPT(PowerToughness {
                            power: numeric(
                                world,
                                &pair.power,
                                sentinel,
                                controller,
                                objects,
                                battlefield,
                                name_rules,
                            ),
                            toughness: numeric(
                                world,
                                &pair.toughness,
                                sentinel,
                                controller,
                                objects,
                                battlefield,
                                name_rules,
                            ),
                        }),
                        StaticPart::SwitchPT => ResolvedPart::SwitchPT,
                        StaticPart::Abilities(change) => {
                            let mut resolved = change.clone();
                            if resolved.grant_chosen_landwalk
                                == Some(
                                    super::types::ChosenLandwalkSource::SourceEntryBasicLandType,
                                )
                            {
                                let chosen = match world
                                    .state
                                    .entry_option_choices
                                    .get(&sentinel)
                                    .copied()
                                {
                                    Some(0) => Some(KeywordAbility::Plainswalk),
                                    Some(1) => Some(KeywordAbility::Islandwalk),
                                    Some(2) => Some(KeywordAbility::Swampwalk),
                                    Some(3) => Some(KeywordAbility::Mountainwalk),
                                    Some(4) => Some(KeywordAbility::Forestwalk),
                                    Some(6) => Some(KeywordAbility::Desertwalk),
                                    _ => None,
                                };
                                if let Some(kw) = chosen {
                                    resolved.granted_keywords.insert(kw);
                                }
                                resolved.grant_chosen_landwalk = None;
                            }
                            ResolvedPart::Abilities(resolved)
                        }
                        StaticPart::GrantActivated(ability) => {
                            ResolvedPart::GrantActivated(ability.clone())
                        }
                        StaticPart::GrantActivatedRestricted {
                            ability,
                            restriction,
                            extra_costs,
                            hybrid_symbols,
                            cost_reduction,
                        } => ResolvedPart::GrantActivatedRestricted {
                            ability: ability.clone(),
                            restriction: restriction.clone(),
                            extra_costs: extra_costs.clone(),
                            hybrid_symbols: hybrid_symbols.clone(),
                            cost_reduction: cost_reduction.clone(),
                        },
                        StaticPart::GrantLoyalty {
                            ability,
                            loyalty,
                            variable_loyalty,
                        } => ResolvedPart::GrantLoyalty {
                            ability: ability.clone(),
                            loyalty: *loyalty,
                            variable_loyalty: *variable_loyalty,
                        },
                        StaticPart::GrantTrigger(ability) => {
                            ResolvedPart::GrantTrigger(ability.clone())
                        }
                        StaticPart::GrantAnyColorMana => ResolvedPart::GrantAnyColorMana,
                        StaticPart::ExtraPowerUpActivation => ResolvedPart::ExtraPowerUpActivation,
                        StaticPart::GrantSubtypeProtection {
                            types,
                            creatures_only,
                        } => {
                            let qualities =
                                static_subtype(types, sentinel, objects, world.vocabulary)
                                    .into_iter()
                                    .map(|subtype| {
                                        KeywordAbility::ProtectionFromSubtype(SubtypeProtection {
                                            subtype,
                                            exclude_subtype: false,
                                            creatures_only: *creatures_only,
                                        })
                                    });
                            ResolvedPart::Abilities(AbilityChange::grant_keywords(qualities))
                        }
                        StaticPart::GrantProtectionChosenColor => {
                            let kw =
                                world
                                    .state
                                    .entry_color_choices
                                    .get(&sentinel)
                                    .map(|c| match c {
                                        Color::White => KeywordAbility::ProtectionFromWhite,
                                        Color::Blue => KeywordAbility::ProtectionFromBlue,
                                        Color::Black => KeywordAbility::ProtectionFromBlack,
                                        Color::Red => KeywordAbility::ProtectionFromRed,
                                        Color::Green => KeywordAbility::ProtectionFromGreen,
                                    });
                            ResolvedPart::Abilities(AbilityChange::grant_keywords(kw))
                        }
                        StaticPart::GrantProtectionChosenPlayer => {
                            let kw = world
                                .state
                                .entry_player_choices
                                .get(&sentinel)
                                .copied()
                                .or_else(|| {
                                    world
                                        .state
                                        .chosen_entry_players
                                        .get(&sentinel)
                                        .map(|pair| pair[0])
                                })
                                .map(|seat| {
                                    KeywordAbility::ProtectionFrom(ProtectionFromQuality::Player(
                                        seat,
                                    ))
                                });
                            ResolvedPart::Abilities(AbilityChange::grant_keywords(kw))
                        }
                        StaticPart::RetainSourceAttachmentOnProtection => {
                            ResolvedPart::RetainSourceAttachmentOnProtection(sentinel)
                        }
                        StaticPart::RetainAttachments {
                            include_equipment,
                            controller_only,
                            exempt_protection,
                            exempt_cant_be_enchanted,
                        } => ResolvedPart::RetainAttachments {
                            source: sentinel,
                            rule: super::types::RetainedAttachmentRule {
                                include_equipment: *include_equipment,
                                controller: controller_only.then_some(controller),
                                exempt_protection: *exempt_protection,
                                exempt_cant_be_enchanted: *exempt_cant_be_enchanted,
                            },
                        },
                        StaticPart::GrantProtectionControlledColors => {
                            let ctrl = Some(controller);
                            let mut kws = Vec::new();
                            if let Some(seat) = ctrl {
                                let mut colors = BTreeSet::new();
                                for perm in objects.values() {
                                    if perm.zone == ObjectZone::Battlefield
                                        && perm.controller == Some(seat)
                                    {
                                        colors.extend(perm.current_colors.iter().copied());
                                    }
                                }
                                for c in colors {
                                    kws.push(match c {
                                        Color::White => KeywordAbility::ProtectionFromWhite,
                                        Color::Blue => KeywordAbility::ProtectionFromBlue,
                                        Color::Black => KeywordAbility::ProtectionFromBlack,
                                        Color::Red => KeywordAbility::ProtectionFromRed,
                                        Color::Green => KeywordAbility::ProtectionFromGreen,
                                    });
                                }
                            }
                            ResolvedPart::Abilities(AbilityChange::grant_keywords(kws))
                        }
                        StaticPart::LandwalkOfBasicTypesAmong(filter) => {
                            let ctx = super::WorldEvalCtx {
                                active_player: world.active_player,
                                step: world.step,
                                participants: world.participants,
                                life: world.life,
                                combat: world.combat,
                                cards: world.cards,
                                programs: world.programs,
                                state: world.state,
                                objects,
                                source: sentinel,
                                controller,
                                name_rules: world.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: defending_player_for_source(
                                    world.combat,
                                    objects,
                                    sentinel,
                                ),
                                mana: Some(world.mana),
                            };
                            let mut kws = BTreeSet::new();
                            for perm in objects.values() {
                                if perm.zone == ObjectZone::Battlefield
                                    && super::world_eval::matches_world_object_filter(
                                        &ctx, **filter, perm,
                                    )
                                {
                                    for &lt in &perm.current_land_subtypes {
                                        if let Some(kw) =
                                            super::types::ChosenLandwalkSource::keyword_for_land(lt)
                                        {
                                            kws.insert(kw);
                                        }
                                    }
                                }
                            }
                            ResolvedPart::Abilities(AbilityChange::grant_keywords(kws))
                        }
                        StaticPart::GrantFixedColorMana(color) => {
                            ResolvedPart::GrantFixedColorMana(*color)
                        }
                        StaticPart::GrantMana(output) => ResolvedPart::GrantMana(output.clone()),
                        StaticPart::BlockingRestriction(
                            BlockingRestriction::CannotAttackSourceController,
                        ) => ResolvedPart::BlockingRestriction(
                            BlockingRestriction::CannotAttackPlayer(controller),
                        ),
                        StaticPart::BlockingRestriction(
                            BlockingRestriction::CannotBlockMatching(filter, None),
                        ) => ResolvedPart::BlockingRestriction(
                            BlockingRestriction::CannotBlockMatching(*filter, Some(controller)),
                        ),
                        StaticPart::BlockingRestriction(value) => {
                            ResolvedPart::BlockingRestriction(value.clone())
                        }
                        StaticPart::CombatDeclarationTax(tax) => {
                            let mut resolved = (**tax).clone();
                            resolved.tax_controller = Some(controller);
                            resolved.tax_source = None;
                            ResolvedPart::CombatDeclarationTax(Box::new(resolved))
                        }
                        StaticPart::GrantRestriction(restriction) => {
                            ResolvedPart::GrantRestriction(restriction.clone())
                        }
                        StaticPart::GrantStatic(ability) => {
                            ResolvedPart::GrantStatic(ability.clone())
                        }
                        StaticPart::GrantZoneReplacement { ability, extra } => {
                            ResolvedPart::GrantZoneReplacement {
                                ability: ability.clone(),
                                extra: extra.clone(),
                            }
                        }
                        StaticPart::ModifyPTHalfUnits {
                            power_halves,
                            toughness_halves,
                        } => ResolvedPart::ModifyPTHalfUnits {
                            power_halves: *power_halves,
                            toughness_halves: *toughness_halves,
                        },
                        StaticPart::InheritZoneAbilities {
                            zone,
                            filter,
                            scope,
                        } => {
                            let ctx = super::WorldEvalCtx {
                                active_player: world.active_player,
                                step: world.step,
                                participants: world.participants,
                                life: world.life,
                                combat: world.combat,
                                cards: world.cards,
                                programs: world.programs,
                                state: world.state,
                                objects,
                                source: sentinel,
                                controller,
                                name_rules: world.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: None,
                                mana: Some(world.mana),
                            };
                            let donors: Vec<&ObjectCharacteristics> = objects
                                .values()
                                .filter(|card| {
                                    let zone_matches = match zone {
                                        StaticZone::SourceObject => card.object == sentinel,
                                        StaticZone::ControlledBattlefield => {
                                            card.zone == ObjectZone::Battlefield
                                                && card.controller == Some(controller)
                                        }
                                        StaticZone::AnyBattlefield => {
                                            card.zone == ObjectZone::Battlefield
                                        }
                                        StaticZone::OwnGraveyard => {
                                            card.zone == ObjectZone::Graveyard(controller)
                                        }
                                        StaticZone::AllGraveyards => {
                                            matches!(card.zone, ObjectZone::Graveyard(_))
                                        }
                                        StaticZone::OwnHand => {
                                            card.zone == ObjectZone::Hand(controller)
                                        }
                                        StaticZone::OwnExile => {
                                            card.zone == ObjectZone::Exile
                                                && card.owner == controller
                                        }
                                        StaticZone::AllExile => card.zone == ObjectZone::Exile,
                                        StaticZone::LinkedExile | StaticZone::ChosenObject => false,
                                    };
                                    zone_matches
                                        && super::world_eval::matches_world_object_filter(
                                            &ctx, **filter, card,
                                        )
                                })
                                .collect();
                            let inherited = match scope {
                                InheritAbilityScope::ProtectionKeywords => {
                                    let mut res = super::InheritedAbilities::default();
                                    for donor in &donors {
                                        res.keywords.extend(
                                            donor
                                                .keywords
                                                .iter()
                                                .copied()
                                                .filter(|k| k.is_protection()),
                                        );
                                    }
                                    res
                                }
                                InheritAbilityScope::LandwalkKeywords => {
                                    let mut res = super::InheritedAbilities::default();
                                    for donor in &donors {
                                        res.keywords.extend(
                                            donor
                                                .keywords
                                                .iter()
                                                .copied()
                                                .filter(|k| k.is_landwalk()),
                                        );
                                    }
                                    res
                                }
                                InheritAbilityScope::TriggeredOnly => {
                                    let mut res = super::InheritedAbilities::default();
                                    for donor in &donors {
                                        for trig in &donor.printed_text.triggered {
                                            if donor.abilities.triggered.contains(&trig.id) {
                                                res.triggered.push(trig.clone());
                                            }
                                        }
                                        for list in donor.granted_triggers.values() {
                                            res.triggered.extend(list.iter().cloned());
                                        }
                                    }
                                    res
                                }
                                _ => super::inheritance::inherit_activated_abilities(
                                    sentinel,
                                    StaticAbilityId(0),
                                    donors.iter().copied(),
                                ),
                            };
                            ResolvedPart::InheritedAbilities(Box::new(inherited))
                        }
                        StaticPart::InheritExiledCreatureAbilities
                        | StaticPart::InheritCounteredCreatureAbilities
                        | StaticPart::GrantStickerAbilities(_) => {
                            return Err(CharacteristicInvariantError::NoEligibleComponent);
                        }
                    });
                }
                match resolved_parts.len() {
                    0 => None,
                    1 => resolved_parts.pop(),
                    _ => Some(ResolvedPart::CompoundAbilities(resolved_parts)),
                }
            };
            (affected, operation)
        }
        InstanceOrigin::Resolved(effect) => {
            let allows_graveyard = effect.parts.0.iter().any(|part| {
                matches!(
                    part,
                    ResolvedPart::GrantActivated(ab)
                        | ResolvedPart::GrantActivatedRestricted { ability: ab, .. }
                        if matches!(
                            ab.source_cost,
                            crate::activated::SourceCost::Exile {
                                from_graveyard: true,
                                ..
                            }
                        )
                )
            });
            let allows_exile = effect.parts.0.iter().any(|part| {
                matches!(
                    part,
                    ResolvedPart::GrantActivatedRestricted {
                        restriction: Some(r),
                        ..
                    } if r.is_only_from_exile()
                )
            });
            let allows_stack = effect.parts.allows_stack();
            let affected: BTreeSet<_> = if effect.duration == ResolvedDuration::Perpetually
                && !effect.perpetual_cards.is_empty()
            {
                objects
                    .keys()
                    .copied()
                    .filter(|id| {
                        effect.affected.contains(id)
                            || world
                                .cards
                                .get(*id)
                                .and_then(|c| c.card_id())
                                .is_some_and(|cid| effect.perpetual_cards.contains(&cid))
                    })
                    .collect()
            } else {
                effect
                    .affected
                    .iter()
                    .copied()
                    .filter(|id| {
                        battlefield.contains(id)
                            || (allows_stack
                                && objects.get(id).is_some_and(|o| o.zone == ObjectZone::Stack))
                            || (allows_graveyard
                                && objects
                                    .get(id)
                                    .is_some_and(|o| matches!(o.zone, ObjectZone::Graveyard(_))))
                            || (allows_exile
                                && objects.get(id).is_some_and(|o| o.zone == ObjectZone::Exile))
                    })
                    .filter(|&id| {
                        let watch = effect.condition_object.unwrap_or(id);
                        is_target_duration_active(
                            effect.duration.clone(),
                            watch,
                            world,
                            objects,
                            battlefield,
                        )
                    })
                    .collect()
            };
            let mut matching: Vec<ResolvedPart> = effect
                .parts
                .0
                .iter()
                .filter(|part| part.bucket() == bucket)
                .cloned()
                .collect();
            let operation = match matching.len() {
                0 => None,
                1 => matching.pop(),
                _ => Some(ResolvedPart::CompoundAbilities(matching)),
            };
            (affected, operation)
        }
        InstanceOrigin::Static { source, ability } => {
            // CR 613.6: once this effect starts in an earlier layer it keeps
            // applying to that set even if its generating ability is removed.
            // Otherwise a removed ability cannot generate a later-layer effect.
            const RECONFIGURE_FALLBACK_STATIC_ID: StaticAbilityId = StaticAbilityId(u64::MAX - 1);
            let is_reconfigure_fallback = ability.id() == RECONFIGURE_FALLBACK_STATIC_ID;
            let started = matches!(bindings.get(&instance.key), Some(PassBinding::Processed(_)));
            let roster = &objects[&source].abilities;
            if !started
                && !is_reconfigure_fallback
                && roster.continuous != Some(ability.id())
                && !roster
                    .additional_battlefield_abilities
                    .contains(&ability.id())
            {
                return Ok(GeneratedComponent {
                    key: instance.key,
                    bucket,
                    present: false,
                    affected: BTreeSet::new(),
                    generated: BTreeMap::new(),
                });
            }
            // Text substitution changes operands, never the identity or bucket
            // structure of this printed ability. Re-read its actual layer-3 text
            // in dependency probes and later layers, not the frozen definition.
            let text = &objects[&source].printed_text;
            let ability = if is_reconfigure_fallback {
                ability
            } else {
                text.continuous
                    .as_deref()
                    .into_iter()
                    .chain(&text.additional_battlefield_abilities)
                    .find(|current| current.id() == ability.id())
                    .ok_or(CharacteristicInvariantError::InvalidStaticParts(source))?
            };
            if let StaticContinuousAbility::DynamicCardCopy {
                source: crate::characteristics::DynamicCardCopySource::LastExiledWithSourceCreature,
                mode:
                    crate::characteristics::DynamicCardCopyMode::StatsAndCreatureTypes { keep_subtypes },
                ..
            } = ability
            {
                let donor = world
                    .state
                    .imprinted_cards
                    .get(&source)
                    .into_iter()
                    .flatten()
                    .chain(world.state.linked_exiles.get(&source).into_iter().flatten())
                    .filter_map(|id| objects.get(id))
                    .rfind(|card| card.zone == ObjectZone::Exile && card.is_creature());
                let Some(donor) = donor else {
                    return Ok(GeneratedComponent {
                        key: instance.key,
                        bucket,
                        present: false,
                        affected: BTreeSet::new(),
                        generated: BTreeMap::new(),
                    });
                };
                let part = match bucket {
                    CharacteristicBucket::Type => {
                        let mut subtypes = donor.current_creature_subtypes.clone();
                        for &kept in keep_subtypes {
                            subtypes.insert(kept);
                        }
                        ResolvedPart::Type(TypeChange {
                            land_subtypes: SubtypeOperation::Keep,
                            supertypes: TypeOperation::Keep,
                            types: TypeOperation::Keep,
                            subtypes: SubtypeOperation::Set(subtypes),
                        })
                    }
                    CharacteristicBucket::SetPT => {
                        let pt = donor
                            .defined
                            .printed_pt
                            .as_ref()
                            .map(PrintedPowerToughness::baseline)
                            .unwrap_or_else(PowerToughness::zero);
                        ResolvedPart::SetPT(pt)
                    }
                    _ => {
                        return Ok(GeneratedComponent {
                            key: instance.key,
                            bucket,
                            present: false,
                            affected: BTreeSet::new(),
                            generated: BTreeMap::new(),
                        });
                    }
                };
                let affected = BTreeSet::from([source]);
                let mut generated = BTreeMap::new();
                generated.insert(source, part);
                return Ok(GeneratedComponent {
                    key: instance.key,
                    bucket,
                    present: true,
                    affected,
                    generated,
                });
            }
            let StaticContinuousAbility::Battlefield {
                selector, parts, ..
            } = ability
            else {
                return Err(CharacteristicInvariantError::InvalidStaticParts(source));
            };
            let controller = match objects[&source].controller {
                Some(controller) => controller,
                None if matches!(
                    objects[&source].zone,
                    ObjectZone::Graveyard(_) | ObjectZone::Command
                ) =>
                {
                    if objects[&source].zone == ObjectZone::Command
                        && world.active_planes.contains(&source)
                    {
                        world.active_player
                    } else {
                        objects[&source].owner
                    }
                }
                None => {
                    return Err(CharacteristicInvariantError::MissingBattlefieldController(
                        source,
                    ));
                }
            };
            let affected = match bindings.get(&instance.key) {
                Some(PassBinding::Processed(affected)) => affected.clone(),
                _ if text
                    .static_conditions
                    .get(&ability.id())
                    .is_some_and(|condition| {
                        !static_source_condition_met(
                            condition,
                            world,
                            source,
                            controller,
                            objects,
                            battlefield,
                        )
                    })
                    || selector.source_condition.as_ref().is_some_and(|condition| {
                        !static_source_condition_met(
                            condition,
                            world,
                            source,
                            controller,
                            objects,
                            battlefield,
                        )
                    }) =>
                {
                    BTreeSet::new()
                }
                _ => {
                    let mut selected = select_affected(
                        selector,
                        source,
                        controller,
                        objects,
                        battlefield,
                        name_rules,
                        world.combat,
                        Some(world.state),
                        Some(world.cards),
                    );
                    if world.state.range_of_influence.is_some() {
                        selected.retain(|id| {
                            objects
                                .get(id)
                                .is_some_and(|o| object_within_roi(&world, controller, o))
                        });
                    }
                    selected
                }
            };
            // Empty generated data is independent of unused numeric/source values.
            let operation = if affected.is_empty() {
                None
            } else {
                let mut resolved_parts = Vec::new();
                for part in parts.0.iter().filter(|part| part.bucket() == bucket) {
                    resolved_parts.push(match part {
                        StaticPart::SetPTToOwnManaValue => {
                            let generated = affected
                                .iter()
                                .map(|id| {
                                    let value = &objects[id].defined.mana_value;
                                    (
                                        *id,
                                        ResolvedPart::SetPT(PowerToughness {
                                            power: value.clone(),
                                            toughness: value.clone(),
                                        }),
                                    )
                                })
                                .collect();
                            return Ok(GeneratedComponent {
                                key: instance.key,
                                bucket,
                                present: true,
                                affected,
                                generated,
                            });
                        }
                        StaticPart::ModifyPTPerOwnColor {
                            power,
                            toughness,
                            per_attached_equipment,
                        } => {
                            let generated = affected
                                .iter()
                                .map(|id| {
                                    let count = if *per_attached_equipment {
                                        battlefield
                                            .iter()
                                            .filter(|att_id| {
                                                let att = &objects[att_id];
                                                att.attached_to
                                                    == Some(crate::targets::TargetRef::Object(*id))
                                                    && att.attachment_kind
                                                        == Some(
                                                            crate::attachment::AttachmentKind::Equipment,
                                                        )
                                                    && att.has_type(CardType::Artifact)
                                            })
                                            .count()
                                    } else {
                                        objects[id].current_colors.len()
                                    };
                                    let n = RulesInteger::from_usize(count);
                                    (
                                        *id,
                                        ResolvedPart::ModifyPT(PowerToughness {
                                            power: power.times(&n),
                                            toughness: toughness.times(&n),
                                        }),
                                    )
                                })
                                .collect();
                            return Ok(GeneratedComponent {
                                key: instance.key,
                                bucket,
                                present: true,
                                affected,
                                generated,
                            });
                        }
                        StaticPart::ControlSourceController => ResolvedPart::Control(controller),
                        StaticPart::ControlMonarch => {
                            let Some(monarch) = world.state.monarch else {
                                continue;
                            };
                            ResolvedPart::Control(monarch)
                        }
                        StaticPart::Color(change) => ResolvedPart::Color(change.map(|operand| {
                            match operand {
                                StaticColorOperand::Literal(colors) => colors.clone(),
                                StaticColorOperand::SourceCurrentColors => {
                                    objects[&source].current_colors.clone()
                                }
                                StaticColorOperand::SourceEntryColor => objects
                                    .get(&source)
                                    .and_then(|object| object.entry_color)
                                    .into_iter()
                                    .collect(),
                            }
                        })),
                        StaticPart::Text(change) => ResolvedPart::Text(*change),
                        StaticPart::AllColorWordsToSourceChosen => {
                            let Some(color) = objects.get(&source).and_then(|o| o.entry_color)
                            else {
                                continue;
                            };
                            ResolvedPart::WordTextChange(WordTextChange::AllColorsTo(color))
                        }
                        StaticPart::Names(change) => {
                            let resolve = |operand: &StaticNameOperand| -> Option<spellwake_contracts::names::ObjectNames> {
                                match operand {
                                    StaticNameOperand::Literal(names) => Some(names.clone()),
                                    StaticNameOperand::SourceCurrentNames => {
                                        Some(objects[&source].current_names.clone())
                                    }
                                    StaticNameOperand::SourceChosenCardName => {
                                        let raw = world.state.named_cards.get(&source)?;
                                        let name = spellwake_contracts::names::EnglishCardName::new(
                                            raw.clone(),
                                        )
                                        .ok()?;
                                        Some(spellwake_contracts::names::ObjectNames::single(name))
                                    }
                                    StaticNameOperand::AllNonlegendaryCreatureNames => Some(
                                        resolve_all_nonlegendary_creature_names(
                                            objects,
                                            world.state,
                                        ),
                                    ),
                                }
                            };
                            let resolved = match change {
                                NameOperation::Set(names) => {
                                    let Some(names) = resolve(names) else {
                                        continue;
                                    };
                                    NameOperation::Set(names)
                                }
                                NameOperation::Add(names) => {
                                    let Some(names) = resolve(names) else {
                                        continue;
                                    };
                                    NameOperation::Add(names)
                                }
                            };
                            ResolvedPart::Names(resolved)
                        }
                        StaticPart::Type(change) => ResolvedPart::Type(TypeChange {
                            land_subtypes: match &change.land_subtypes {
                                SubtypeOperation::Keep => SubtypeOperation::Keep,
                                SubtypeOperation::Remove(values) => {
                                    SubtypeOperation::Remove(values.clone())
                                }
                                SubtypeOperation::Add(operand) => SubtypeOperation::Add(
                                    static_land_subtype(operand, source, objects, world.state),
                                ),
                                SubtypeOperation::Set(operand) => SubtypeOperation::Set(
                                    static_land_subtype(operand, source, objects, world.state),
                                ),
                            },
                            supertypes: change.supertypes.clone(),
                            types: change.types.clone(),
                            subtypes: match &change.subtypes {
                                SubtypeOperation::Keep => SubtypeOperation::Keep,
                                SubtypeOperation::Remove(values) => {
                                    SubtypeOperation::Remove(values.clone())
                                }
                                SubtypeOperation::Add(operand) => SubtypeOperation::Add(
                                    static_subtype(operand, source, objects, world.vocabulary),
                                ),
                                SubtypeOperation::Set(operand) => {
                                    if matches!(
                                        operand,
                                        StaticSubtypeOperand::SourceEntryCreatureType
                                    ) && objects
                                        .get(&source)
                                        .and_then(|o| o.entry_creature_type)
                                        .is_none()
                                    {
                                        SubtypeOperation::Keep
                                    } else {
                                        SubtypeOperation::Set(static_subtype(
                                            operand,
                                            source,
                                            objects,
                                            world.vocabulary,
                                        ))
                                    }
                                }
                            },
                        }),
                        StaticPart::TypeWithSubtypes {
                            base: change,
                            artifact_subtypes,
                            enchantment_subtypes,
                        } => ResolvedPart::TypeWithSubtypes {
                            base: TypeChange {
                                land_subtypes: match &change.land_subtypes {
                                    SubtypeOperation::Keep => SubtypeOperation::Keep,
                                    SubtypeOperation::Remove(values) => {
                                        SubtypeOperation::Remove(values.clone())
                                    }
                                    SubtypeOperation::Add(operand) => SubtypeOperation::Add(
                                        static_land_subtype(operand, source, objects, world.state),
                                    ),
                                    SubtypeOperation::Set(operand) => SubtypeOperation::Set(
                                        static_land_subtype(operand, source, objects, world.state),
                                    ),
                                },
                                supertypes: change.supertypes.clone(),
                                types: change.types.clone(),
                                subtypes: match &change.subtypes {
                                    SubtypeOperation::Keep => SubtypeOperation::Keep,
                                    SubtypeOperation::Remove(values) => {
                                        SubtypeOperation::Remove(values.clone())
                                    }
                                    SubtypeOperation::Add(operand) => SubtypeOperation::Add(
                                        static_subtype(operand, source, objects, world.vocabulary),
                                    ),
                                    SubtypeOperation::Set(operand) => SubtypeOperation::Set(
                                        static_subtype(operand, source, objects, world.vocabulary),
                                    ),
                                },
                            },
                            artifact_subtypes: artifact_subtypes.clone(),
                            enchantment_subtypes: enchantment_subtypes.clone(),
                        },
                        StaticPart::SetPT(pair) => ResolvedPart::SetPT(PowerToughness {
                            power: numeric(
                                world,
                                &pair.power,
                                source,
                                controller,
                                objects,
                                battlefield,
                                name_rules,
                            ),
                            toughness: numeric(
                                world,
                                &pair.toughness,
                                source,
                                controller,
                                objects,
                                battlefield,
                                name_rules,
                            ),
                        }),
                        StaticPart::SetPower(expr) => ResolvedPart::SetPower(numeric(
                            world,
                            expr,
                            source,
                            controller,
                            objects,
                            battlefield,
                            name_rules,
                        )),
                        StaticPart::SetToughness(expr) => ResolvedPart::SetToughness(numeric(
                            world,
                            expr,
                            source,
                            controller,
                            objects,
                            battlefield,
                            name_rules,
                        )),
                        StaticPart::ModifyPT(pair)
                            if pair.power.is_per_recipient()
                                || pair.toughness.is_per_recipient() =>
                        {
                            let generated = affected
                                .iter()
                                .map(|id| {
                                    (
                                        *id,
                                        ResolvedPart::ModifyPT(PowerToughness {
                                            power: numeric_for_recipient(
                                                world,
                                                &pair.power,
                                                *id,
                                                source,
                                                controller,
                                                objects,
                                                battlefield,
                                                name_rules,
                                            ),
                                            toughness: numeric_for_recipient(
                                                world,
                                                &pair.toughness,
                                                *id,
                                                source,
                                                controller,
                                                objects,
                                                battlefield,
                                                name_rules,
                                            ),
                                        }),
                                    )
                                })
                                .collect();
                            return Ok(GeneratedComponent {
                                key: instance.key,
                                bucket,
                                present: true,
                                affected,
                                generated,
                            });
                        }
                        StaticPart::ModifyPT(pair) => ResolvedPart::ModifyPT(PowerToughness {
                            power: numeric(
                                world,
                                &pair.power,
                                source,
                                controller,
                                objects,
                                battlefield,
                                name_rules,
                            ),
                            toughness: numeric(
                                world,
                                &pair.toughness,
                                source,
                                controller,
                                objects,
                                battlefield,
                                name_rules,
                            ),
                        }),
                        StaticPart::SwitchPT => ResolvedPart::SwitchPT,
                        StaticPart::Abilities(change) => {
                            let mut resolved = change.clone();
                            if resolved.grant_chosen_landwalk
                                == Some(
                                    super::types::ChosenLandwalkSource::SourceEntryBasicLandType,
                                )
                            {
                                let chosen =
                                    match world.state.entry_option_choices.get(&source).copied() {
                                        Some(0) => Some(KeywordAbility::Plainswalk),
                                        Some(1) => Some(KeywordAbility::Islandwalk),
                                        Some(2) => Some(KeywordAbility::Swampwalk),
                                        Some(3) => Some(KeywordAbility::Mountainwalk),
                                        Some(4) => Some(KeywordAbility::Forestwalk),
                                        Some(6) => Some(KeywordAbility::Desertwalk),
                                        _ => None,
                                    };
                                if let Some(kw) = chosen {
                                    resolved.granted_keywords.insert(kw);
                                }
                                resolved.grant_chosen_landwalk = None;
                            }
                            ResolvedPart::Abilities(resolved)
                        }
                        StaticPart::ModifyPTHalfUnits {
                            power_halves,
                            toughness_halves,
                        } => ResolvedPart::ModifyPTHalfUnits {
                            power_halves: *power_halves,
                            toughness_halves: *toughness_halves,
                        },
                        StaticPart::InheritExiledCreatureAbilities => {
                            let donors = world
                                .state
                                .ability_donors_in_exile
                                .get(&source)
                                .into_iter()
                                .flatten()
                                .filter_map(|id| objects.get(id))
                                .filter(|card| {
                                    card.zone == ObjectZone::Exile && card.is_creature()
                                });
                            ResolvedPart::InheritedAbilities(Box::new(
                                super::inheritance::inherit_activated_abilities(
                                    source,
                                    ability.id(),
                                    donors,
                                ),
                            ))
                        }
                        StaticPart::InheritCounteredCreatureAbilities => {
                            ResolvedPart::InheritedAbilities(Box::new(
                                super::inheritance::countered_creature_abilities(
                                    source,
                                    ability.id(),
                                    objects,
                                    battlefield,
                                ),
                            ))
                        }
                        StaticPart::InheritZoneAbilities {
                            zone,
                            filter,
                            scope,
                        } => {
                            let ctx = super::WorldEvalCtx {
                                active_player: world.active_player,
                                step: world.step,
                                participants: world.participants,
                                life: world.life,
                                combat: world.combat,
                                cards: world.cards,
                                programs: world.programs,
                                state: world.state,
                                objects,
                                source,
                                controller,
                                name_rules: world.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: defending_player_for_source(
                                    world.combat,
                                    objects,
                                    source,
                                ),
                                mana: Some(world.mana),
                            };
                            let linked_ids: BTreeSet<ObjectId> = if *zone == StaticZone::LinkedExile
                            {
                                world
                                    .state
                                    .imprinted_cards
                                    .get(&source)
                                    .into_iter()
                                    .flatten()
                                    .chain(
                                        world
                                            .state
                                            .ability_donors_in_exile
                                            .get(&source)
                                            .into_iter()
                                            .flatten(),
                                    )
                                    .chain(
                                        world
                                            .state
                                            .linked_exiles
                                            .get(&source)
                                            .into_iter()
                                            .flatten(),
                                    )
                                    .copied()
                                    .collect()
                            } else {
                                BTreeSet::new()
                            };
                            let donors: Vec<&ObjectCharacteristics> = objects
                                .values()
                                .filter(|card| {
                                    let zone_matches = match zone {
                                        StaticZone::SourceObject => card.object == source,
                                        StaticZone::ControlledBattlefield => {
                                            card.object != source
                                                && card.zone == ObjectZone::Battlefield
                                                && card.controller == Some(controller)
                                        }
                                        StaticZone::AnyBattlefield => {
                                            card.object != source
                                                && card.zone == ObjectZone::Battlefield
                                        }
                                        StaticZone::OwnGraveyard => {
                                            card.object != source
                                                && card.zone == ObjectZone::Graveyard(controller)
                                        }
                                        StaticZone::AllGraveyards => {
                                            card.object != source
                                                && matches!(card.zone, ObjectZone::Graveyard(_))
                                        }
                                        StaticZone::OwnHand => {
                                            card.object != source
                                                && card.zone == ObjectZone::Hand(controller)
                                        }
                                        StaticZone::OwnExile => {
                                            card.object != source
                                                && card.zone == ObjectZone::Exile
                                                && card.owner == controller
                                        }
                                        StaticZone::AllExile => {
                                            card.object != source && card.zone == ObjectZone::Exile
                                        }
                                        StaticZone::LinkedExile => {
                                            card.object != source
                                                && card.zone == ObjectZone::Exile
                                                && linked_ids.contains(&card.object)
                                        }
                                        StaticZone::ChosenObject => {
                                            world.state.entry_chosen_permanent(source)
                                                == Some(card.object)
                                        }
                                    };
                                    zone_matches
                                        && super::world_eval::matches_world_object_filter(
                                            &ctx, **filter, card,
                                        )
                                })
                                .collect();
                            let mut inherited = match scope {
                                InheritAbilityScope::ProtectionKeywords => {
                                    let mut res = super::InheritedAbilities::default();
                                    for donor in &donors {
                                        res.keywords.extend(
                                            donor
                                                .keywords
                                                .iter()
                                                .copied()
                                                .filter(|k| k.is_protection()),
                                        );
                                    }
                                    res
                                }
                                InheritAbilityScope::LandwalkKeywords => {
                                    let mut res = super::InheritedAbilities::default();
                                    for donor in &donors {
                                        res.keywords.extend(
                                            donor
                                                .keywords
                                                .iter()
                                                .copied()
                                                .filter(|k| k.is_landwalk()),
                                        );
                                    }
                                    res
                                }
                                InheritAbilityScope::TriggeredOnly => {
                                    let mut res = super::InheritedAbilities::default();
                                    for donor in &donors {
                                        for trig in &donor.printed_text.triggered {
                                            if donor.abilities.triggered.contains(&trig.id) {
                                                res.triggered.push(trig.clone());
                                            }
                                        }
                                        for list in donor.granted_triggers.values() {
                                            res.triggered.extend(list.iter().cloned());
                                        }
                                    }
                                    res
                                }
                                _ => super::inheritance::inherit_activated_abilities(
                                    source,
                                    ability.id(),
                                    donors.iter().copied(),
                                ),
                            };
                            match scope {
                                InheritAbilityScope::Activated
                                | InheritAbilityScope::TriggeredOnly
                                | InheritAbilityScope::ProtectionKeywords
                                | InheritAbilityScope::LandwalkKeywords => {}
                                InheritAbilityScope::ActivatedOnceEachTurn => {
                                    for (_, terms) in inherited.activated.values_mut() {
                                        let once =
                                            crate::activated::ActivationRestriction::once_each_turn(
                                            );
                                        terms.restriction = Some(match terms.restriction.take() {
                                            None => once,
                                            Some(existing) => {
                                                crate::activated::ActivationRestriction::All(vec![
                                                    existing, once,
                                                ])
                                            }
                                        });
                                    }
                                }
                                InheritAbilityScope::LoyaltyOnly => {
                                    inherited.activated.retain(|_, (_, terms)| {
                                        terms.loyalty.is_some() || terms.variable_loyalty
                                    });
                                    inherited.mana.clear();
                                }
                                InheritAbilityScope::ActivatedExceptLoyalty => {
                                    inherited.activated.retain(|_, (_, terms)| {
                                        terms.loyalty.is_none() && !terms.variable_loyalty
                                    });
                                }
                                InheritAbilityScope::ActivatedAndTriggered => {
                                    for donor in &donors {
                                        for trig in &donor.printed_text.triggered {
                                            if donor.abilities.triggered.contains(&trig.id) {
                                                inherited.triggered.push(trig.clone());
                                            }
                                        }
                                        for list in donor.granted_triggers.values() {
                                            inherited.triggered.extend(list.iter().cloned());
                                        }
                                    }
                                }
                            }
                            ResolvedPart::InheritedAbilities(Box::new(inherited))
                        }
                        StaticPart::GrantStickerAbilities(sticker_src) => {
                            let mut inherited = super::InheritedAbilities::default();
                            let donor_ids: Vec<ObjectId> = match sticker_src {
                                super::StickerAbilitySource::SourceObject => vec![source],
                                super::StickerAbilitySource::MatchingObjects(clauses) => {
                                    let ctx = super::WorldEvalCtx {
                                        active_player: world.active_player,
                                        step: world.step,
                                        participants: world.participants,
                                        life: world.life,
                                        combat: world.combat,
                                        cards: world.cards,
                                        programs: world.programs,
                                        state: world.state,
                                        objects,
                                        source,
                                        controller,
                                        name_rules: world.name_rules,
                                        trigger_subject: None,
                                        related_player: None,
                                        defending_player: defending_player_for_source(
                                            world.combat,
                                            objects,
                                            source,
                                        ),
                                        mana: Some(world.mana),
                                    };
                                    objects
                                        .values()
                                        .filter(|card| {
                                            let zone_bit = match card.zone {
                                                ObjectZone::Battlefield => {
                                                    SelectorZoneScope::ZONE_BATTLEFIELD
                                                }
                                                ObjectZone::Hand(_) => {
                                                    SelectorZoneScope::ZONE_HAND
                                                }
                                                ObjectZone::Graveyard(_) => {
                                                    SelectorZoneScope::ZONE_GRAVEYARD
                                                }
                                                ObjectZone::Library(_) => {
                                                    SelectorZoneScope::ZONE_LIBRARY
                                                }
                                                ObjectZone::Exile => SelectorZoneScope::ZONE_EXILE,
                                                ObjectZone::Stack => SelectorZoneScope::ZONE_STACK,
                                                ObjectZone::Command => {
                                                    SelectorZoneScope::ZONE_COMMAND
                                                }
                                                ObjectZone::Ante
                        | ObjectZone::OutsideTheGame(_)
                        | ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => 0,
                                            };
                                            clauses.iter().any(|(filter, mask)| {
                                                (*mask & zone_bit) != 0
                                                    && super::world_eval::matches_world_object_filter(
                                                        &ctx, *filter, card,
                                                    )
                                            })
                                        })
                                        .map(|card| card.object)
                                        .collect()
                                }
                            };
                            for donor in donor_ids {
                                let Some(rows) = world.state.ability_stickers.get(&donor) else {
                                    continue;
                                };
                                let mut ordinal = 0usize;
                                for (_, row) in rows {
                                    inherited.keywords.extend(row.keywords.iter().copied());
                                    inherited.triggered.extend(row.triggered.iter().cloned());
                                    for act in &row.activated {
                                        let mut granted = act.clone();
                                        granted.id = crate::activated::ActivatedAbilityId(0);
                                        let key = EffectInstanceKey::Inherited {
                                            source,
                                            ability: ability.id(),
                                            donor,
                                            ordinal,
                                        };
                                        let terms = super::inheritance::ActivationTerms {
                                            oracle_text: None,
                                            restriction: None,
                                            loyalty: None,
                                            variable_loyalty: false,
                                            extra_costs: Vec::new(),
                                            hybrid_symbols: Vec::new(),
                                            cost_reduction: None,
                                            x_mana_symbols: 0,
                                            details: Default::default(),
                                            origin: super::inheritance::ActivationOriginPath::direct(
                                                act.id,
                                                Some(EffectInstanceKey::Static {
                                                    source,
                                                    ability: ability.id(),
                                                }),
                                            ),
                                        };
                                        inherited.activated.insert(key, (granted, terms));
                                        ordinal += 1;
                                    }
                                }
                            }
                            ResolvedPart::InheritedAbilities(Box::new(inherited))
                        }
                        StaticPart::GrantActivated(ability) => {
                            ResolvedPart::GrantActivated(ability.clone())
                        }
                        StaticPart::GrantActivatedRestricted {
                            ability,
                            restriction,
                            extra_costs,
                            hybrid_symbols,
                            cost_reduction,
                        } => ResolvedPart::GrantActivatedRestricted {
                            ability: ability.clone(),
                            restriction: restriction.clone(),
                            extra_costs: extra_costs.clone(),
                            hybrid_symbols: hybrid_symbols.clone(),
                            cost_reduction: cost_reduction.clone(),
                        },
                        StaticPart::GrantLoyalty {
                            ability,
                            loyalty,
                            variable_loyalty,
                        } => ResolvedPart::GrantLoyalty {
                            ability: ability.clone(),
                            loyalty: *loyalty,
                            variable_loyalty: *variable_loyalty,
                        },
                        StaticPart::GrantTrigger(ability) => {
                            ResolvedPart::GrantTrigger(ability.clone())
                        }
                        StaticPart::GrantAnyColorMana => ResolvedPart::GrantAnyColorMana,
                        StaticPart::ExtraPowerUpActivation => ResolvedPart::ExtraPowerUpActivation,
                        StaticPart::GrantSubtypeProtection {
                            types,
                            creatures_only,
                        } => {
                            let qualities =
                                static_subtype(types, source, objects, world.vocabulary)
                                    .into_iter()
                                    .map(|subtype| {
                                        KeywordAbility::ProtectionFromSubtype(SubtypeProtection {
                                            subtype,
                                            exclude_subtype: false,
                                            creatures_only: *creatures_only,
                                        })
                                    });
                            ResolvedPart::Abilities(AbilityChange::grant_keywords(qualities))
                        }
                        StaticPart::GrantProtectionChosenColor => {
                            let kw =
                                world
                                    .state
                                    .entry_color_choices
                                    .get(&source)
                                    .map(|c| match c {
                                        Color::White => KeywordAbility::ProtectionFromWhite,
                                        Color::Blue => KeywordAbility::ProtectionFromBlue,
                                        Color::Black => KeywordAbility::ProtectionFromBlack,
                                        Color::Red => KeywordAbility::ProtectionFromRed,
                                        Color::Green => KeywordAbility::ProtectionFromGreen,
                                    });
                            ResolvedPart::Abilities(AbilityChange::grant_keywords(kw))
                        }
                        StaticPart::GrantProtectionChosenPlayer => {
                            let kw = world
                                .state
                                .entry_player_choices
                                .get(&source)
                                .copied()
                                .or_else(|| {
                                    world
                                        .state
                                        .chosen_entry_players
                                        .get(&source)
                                        .map(|pair| pair[0])
                                })
                                .map(|seat| {
                                    KeywordAbility::ProtectionFrom(ProtectionFromQuality::Player(
                                        seat,
                                    ))
                                });
                            ResolvedPart::Abilities(AbilityChange::grant_keywords(kw))
                        }
                        StaticPart::RetainSourceAttachmentOnProtection => {
                            ResolvedPart::RetainSourceAttachmentOnProtection(source)
                        }
                        StaticPart::RetainAttachments {
                            include_equipment,
                            controller_only,
                            exempt_protection,
                            exempt_cant_be_enchanted,
                        } => ResolvedPart::RetainAttachments {
                            source,
                            rule: super::types::RetainedAttachmentRule {
                                include_equipment: *include_equipment,
                                controller: controller_only.then_some(controller),
                                exempt_protection: *exempt_protection,
                                exempt_cant_be_enchanted: *exempt_cant_be_enchanted,
                            },
                        },
                        StaticPart::GrantProtectionControlledColors => {
                            let ctrl = objects.get(&source).and_then(|o| o.controller);
                            let mut kws = Vec::new();
                            if let Some(seat) = ctrl {
                                let mut colors = BTreeSet::new();
                                for perm in objects.values() {
                                    if perm.zone == ObjectZone::Battlefield
                                        && perm.controller == Some(seat)
                                    {
                                        colors.extend(perm.current_colors.iter().copied());
                                    }
                                }
                                for c in colors {
                                    kws.push(match c {
                                        Color::White => KeywordAbility::ProtectionFromWhite,
                                        Color::Blue => KeywordAbility::ProtectionFromBlue,
                                        Color::Black => KeywordAbility::ProtectionFromBlack,
                                        Color::Red => KeywordAbility::ProtectionFromRed,
                                        Color::Green => KeywordAbility::ProtectionFromGreen,
                                    });
                                }
                            }
                            ResolvedPart::Abilities(AbilityChange::grant_keywords(kws))
                        }
                        StaticPart::LandwalkOfBasicTypesAmong(filter) => {
                            let ctx = super::WorldEvalCtx {
                                active_player: world.active_player,
                                step: world.step,
                                participants: world.participants,
                                life: world.life,
                                combat: world.combat,
                                cards: world.cards,
                                programs: world.programs,
                                state: world.state,
                                objects,
                                source,
                                controller,
                                name_rules: world.name_rules,
                                trigger_subject: None,
                                related_player: None,
                                defending_player: defending_player_for_source(
                                    world.combat,
                                    objects,
                                    source,
                                ),
                                mana: Some(world.mana),
                            };
                            let mut kws = BTreeSet::new();
                            for perm in objects.values() {
                                if perm.zone == ObjectZone::Battlefield
                                    && super::world_eval::matches_world_object_filter(
                                        &ctx, **filter, perm,
                                    )
                                {
                                    for &lt in &perm.current_land_subtypes {
                                        if let Some(kw) =
                                            super::types::ChosenLandwalkSource::keyword_for_land(lt)
                                        {
                                            kws.insert(kw);
                                        }
                                    }
                                }
                            }
                            ResolvedPart::Abilities(AbilityChange::grant_keywords(kws))
                        }
                        StaticPart::GrantFixedColorMana(color) => {
                            ResolvedPart::GrantFixedColorMana(*color)
                        }
                        StaticPart::GrantMana(output) => ResolvedPart::GrantMana(output.clone()),
                        StaticPart::BlockingRestriction(
                            BlockingRestriction::BlockerPowerAtLeastSource,
                        ) => ResolvedPart::BlockingRestriction(
                            BlockingRestriction::BlockerPowerAtLeastPowerOf(source),
                        ),
                        StaticPart::BlockingRestriction(BlockingRestriction::CannotBlockSource) => {
                            ResolvedPart::BlockingRestriction(
                                BlockingRestriction::CannotBlockObject(source),
                            )
                        }
                        StaticPart::BlockingRestriction(BlockingRestriction::MustBlockSource) => {
                            ResolvedPart::BlockingRestriction(BlockingRestriction::MustBlockObject(
                                source,
                            ))
                        }
                        StaticPart::BlockingRestriction(
                            BlockingRestriction::CannotBeBlockedBySource,
                        ) => ResolvedPart::BlockingRestriction(
                            BlockingRestriction::CannotBeBlockedByObject(source),
                        ),
                        StaticPart::BlockingRestriction(
                            BlockingRestriction::CannotAttackSourceController,
                        ) => ResolvedPart::BlockingRestriction(
                            BlockingRestriction::CannotAttackPlayer(controller),
                        ),
                        StaticPart::BlockingRestriction(
                            BlockingRestriction::CannotBlockMatching(filter, None),
                        ) => ResolvedPart::BlockingRestriction(
                            BlockingRestriction::CannotBlockMatching(*filter, Some(controller)),
                        ),
                        StaticPart::BlockingRestriction(value) => {
                            ResolvedPart::BlockingRestriction(value.clone())
                        }
                        StaticPart::CombatDeclarationTax(tax) => {
                            let mut resolved = (**tax).clone();
                            resolved.tax_controller = Some(controller);
                            resolved.tax_source = Some(source);
                            ResolvedPart::CombatDeclarationTax(Box::new(resolved))
                        }
                        StaticPart::GrantRestriction(restriction) => {
                            ResolvedPart::GrantRestriction(restriction.clone())
                        }
                        StaticPart::GrantStatic(ability) => {
                            ResolvedPart::GrantStatic(ability.clone())
                        }
                        StaticPart::GrantZoneReplacement { ability, extra } => {
                            ResolvedPart::GrantZoneReplacement {
                                ability: ability.clone(),
                                extra: extra.clone(),
                            }
                        }
                    });
                }
                match resolved_parts.len() {
                    0 => None,
                    1 => resolved_parts.pop(),
                    _ => Some(ResolvedPart::CompoundAbilities(resolved_parts)),
                }
            };
            (affected, operation)
        }
    };
    let generated = match operation {
        // CR 800.4b: the control layer cannot grant control to a departed seat.
        Some(ResolvedPart::Control(controller))
            if !world.participants.is_empty() && !world.participants.contains(&controller) =>
        {
            BTreeMap::new()
        }
        // CR 613.1b / 101.2: Enforce `StaticContinuousAbility::ControlChangeProhibition`
        // (e.g. Guardian Beast: "other players can't gain control of them").
        Some(ResolvedPart::Control(new_controller)) => {
            let mut map = BTreeMap::new();
            for &obj_id in &affected {
                let blocked =
                    objects
                        .get(&obj_id)
                        .and_then(|o| o.controller)
                        .is_some_and(|cur_ctrl| {
                            cur_ctrl != new_controller
                                && battlefield.iter().any(|&src_id| {
                                    let Some(src) = objects.get(&src_id) else {
                                        return false;
                                    };
                                    if src.controller != Some(cur_ctrl) {
                                        return false;
                                    }
                                    src.printed_text
                                    .continuous
                                    .as_deref()
                                    .into_iter()
                                    .chain(&src.printed_text.additional_battlefield_abilities)
                                    .any(|ab| {
                                        matches!(
                                            ab,
                                            StaticContinuousAbility::ControlChangeProhibition {
                                                selector,
                                                ..
                                            } if !src
                                                .printed_text
                                                .static_conditions
                                                .get(&ab.id())
                                                .is_some_and(|cond| {
                                                    !static_source_condition_met(
                                                        cond,
                                                        world,
                                                        src_id,
                                                        cur_ctrl,
                                                        objects,
                                                        battlefield,
                                                    )
                                                })
                                                && !selector.source_condition.as_ref().is_some_and(
                                                    |cond| {
                                                        !static_source_condition_met(
                                                            cond,
                                                            world,
                                                            src_id,
                                                            cur_ctrl,
                                                            objects,
                                                            battlefield,
                                                        )
                                                    },
                                                )
                                                && select_affected(
                                                    selector,
                                                    src_id,
                                                    cur_ctrl,
                                                    objects,
                                                    battlefield,
                                                    name_rules,
                                                    world.combat,
                                                    Some(world.state),
                                                    Some(world.cards),
                                                )
                                                .contains(&obj_id)
                                        )
                                    })
                                })
                        });
                if !blocked {
                    map.insert(obj_id, ResolvedPart::Control(new_controller));
                }
            }
            map
        }
        Some(operation) => affected
            .iter()
            .map(|object| (*object, operation.clone()))
            .collect(),
        None => BTreeMap::new(),
    };
    Ok(GeneratedComponent {
        key: instance.key,
        bucket,
        present: true,
        affected,
        generated,
    })
}
fn apply_subtype_operation<T: Ord + Copy>(
    operation: &SubtypeOperation<BTreeSet<T>, T>,
    members: &mut BTreeSet<T>,
) {
    match operation {
        SubtypeOperation::Keep => {}
        SubtypeOperation::Add(values) => members.extend(values),
        SubtypeOperation::Remove(values) => members.retain(|value| !values.contains(value)),
        SubtypeOperation::Set(values) => *members = values.clone(),
    }
}
fn apply_type_operation<T: Copy + Ord>(operation: &TypeOperation<T>, values: &mut BTreeSet<T>) {
    match operation {
        TypeOperation::Keep => {}
        TypeOperation::Add(kinds) => values.extend(kinds.iter().copied()),
        TypeOperation::Remove(kinds) => {
            for kind in kinds {
                values.remove(kind);
            }
        }
        TypeOperation::Set(kinds) => *values = kinds.clone(),
    }
}

fn apply(
    component: &GeneratedComponent,
    objects: &mut BTreeMap<ObjectId, ObjectCharacteristics>,
    speeds: &BTreeMap<SeatId, u8>,
    granter_ts: CharacteristicTimestamp,
    mut granted_ts: Option<&mut BTreeMap<(ObjectId, StaticAbilityId), CharacteristicTimestamp>>,
) {
    for (object, operation) in &component.generated {
        let Some(object) = objects.get_mut(object) else {
            continue;
        };
        apply_part(
            component.key,
            operation,
            object,
            speeds,
            granter_ts,
            granted_ts.as_deref_mut(),
        );
    }
}

fn apply_part(
    key: EffectInstanceKey,
    operation: &ResolvedPart,
    object: &mut ObjectCharacteristics,
    speeds: &BTreeMap<SeatId, u8>,
    granter_ts: CharacteristicTimestamp,
    mut granted_ts: Option<&mut BTreeMap<(ObjectId, StaticAbilityId), CharacteristicTimestamp>>,
) {
    match operation {
        // Fixed copy snapshots initialize the entire definition before
        // static instances are collected. No later-layer generator emits one.
        ResolvedPart::Copy(_) => unreachable!("copy part reached a later characteristic layer"),
        ResolvedPart::CompoundAbilities(parts) => {
            // CR 613.1f: Within a single static ability that both removes abilities and
            // grants abilities (e.g. "All lands have '{T}: Add one mana of any color' and
            // lose all other abilities"), apply ability removals before grants so the
            // effect never strips the very abilities it is granting.
            for part in parts {
                if matches!(part, ResolvedPart::Abilities(change) if change.removal.is_some()) {
                    apply_part(
                        key,
                        part,
                        object,
                        speeds,
                        granter_ts,
                        granted_ts.as_deref_mut(),
                    );
                }
            }
            for part in parts {
                if !matches!(part, ResolvedPart::Abilities(change) if change.removal.is_some()) {
                    apply_part(
                        key,
                        part,
                        object,
                        speeds,
                        granter_ts,
                        granted_ts.as_deref_mut(),
                    );
                }
            }
        }
        ResolvedPart::Control(controller) => {
            object.controller = Some(*controller);
            object.controller_speed = speeds.get(controller).copied().unwrap_or(0);
        }
        ResolvedPart::Color(change) => match change {
            ColorOperation::Set(colors) => object.current_colors = colors.clone(),
            ColorOperation::Add(colors) => object.current_colors.extend(colors),
            ColorOperation::Remove(colors) => object
                .current_colors
                .retain(|color| !colors.contains(color)),
        },
        ResolvedPart::Text(change) => super::text::apply(*change, object),
        ResolvedPart::WordTextChange(change) => super::text::apply_word_change(change, object),
        ResolvedPart::Names(change) => match change {
            NameOperation::Set(names) => object.current_names = names.clone(),
            NameOperation::Add(names) => object.current_names.add(names),
        },
        ResolvedPart::InheritedAbilities(abilities) => {
            for (k, (definition, terms)) in &abilities.activated {
                object.granted_activated.insert(*k, definition.clone());
                object.inherited_activation_terms.insert(*k, terms.clone());
            }
            object.inherited_mana.extend(abilities.mana.clone());
            if !abilities.triggered.is_empty() {
                object
                    .granted_triggers
                    .entry(key)
                    .or_default()
                    .extend(abilities.triggered.iter().cloned());
            }
            if !abilities.keywords.is_empty() {
                object.keywords.extend(abilities.keywords.iter().copied());
            }
        }
        ResolvedPart::GrantActivated(ability) => {
            object.granted_activated.insert(key, (**ability).clone());
        }
        ResolvedPart::GrantActivatedRestricted {
            ability,
            restriction,
            extra_costs,
            hybrid_symbols,
            cost_reduction,
        } => {
            object.granted_activated.insert(key, (**ability).clone());
            object.inherited_activation_terms.insert(
                key,
                super::ActivationTerms {
                    oracle_text: None,
                    restriction: restriction.as_deref().cloned(),
                    loyalty: None,
                    variable_loyalty: false,
                    extra_costs: extra_costs.clone(),
                    hybrid_symbols: hybrid_symbols.clone(),
                    cost_reduction: cost_reduction.as_deref().cloned(),
                    x_mana_symbols: 0,
                    details: Default::default(),
                    origin: super::ActivationOriginPath::direct(ability.id, Some(key)),
                },
            );
        }
        ResolvedPart::GrantLoyalty {
            ability,
            loyalty,
            variable_loyalty,
        } => {
            object.granted_activated.insert(key, (**ability).clone());
            object.inherited_activation_terms.insert(
                key,
                super::ActivationTerms {
                    oracle_text: None,
                    restriction: None,
                    loyalty: *loyalty,
                    variable_loyalty: *variable_loyalty,
                    extra_costs: Vec::new(),
                    hybrid_symbols: Vec::new(),
                    cost_reduction: None,
                    x_mana_symbols: 0,
                    details: Default::default(),
                    origin: super::ActivationOriginPath::direct(ability.id, Some(key)),
                },
            );
        }
        ResolvedPart::GrantTrigger(ability) => {
            object
                .granted_triggers
                .entry(key)
                .or_default()
                .push((**ability).clone());
        }
        ResolvedPart::GrantAnyColorMana => {
            object.granted_any_color_mana.insert(key);
        }
        ResolvedPart::GrantFixedColorMana(color) => {
            object.granted_fixed_mana.insert(key, *color);
        }
        ResolvedPart::GrantMana(output) => {
            object.inherited_mana.insert(key, (**output).clone());
        }
        ResolvedPart::ExtraPowerUpActivation => {
            object.extra_power_up_activations = object.extra_power_up_activations.saturating_add(1);
        }
        ResolvedPart::BlockingRestriction(value) => {
            object.blocking_restrictions.push(value.clone())
        }
        ResolvedPart::CombatDeclarationTax(tax) => {
            object.combat_declaration_taxes.push((**tax).clone())
        }
        ResolvedPart::CannotBeTargetedByColors(colors) => {
            object.cannot_be_targeted_by_colors =
                object.cannot_be_targeted_by_colors.union(*colors);
        }
        ResolvedPart::CannotBeTargetedBySpellsOfColors(colors) => {
            object.cannot_be_targeted_by_spells_of_colors =
                object.cannot_be_targeted_by_spells_of_colors.union(*colors);
        }
        ResolvedPart::CannotBeTargetedByPlayers(players) => {
            object
                .cannot_be_targeted_by_players
                .extend(players.iter().copied());
        }
        ResolvedPart::GrantRestriction(restriction) => {
            object.granted_restrictions.push((**restriction).clone());
        }
        ResolvedPart::GrantStatic(ability) => {
            let gid = super::world_eval::apply_granted_static_to_object(object, ability);
            object.granted_static_origins.insert(gid, key);
            if let Some(map) = granted_ts {
                map.insert((object.object, gid), granter_ts);
            }
        }
        ResolvedPart::GrantZoneReplacement { ability, extra } => {
            super::world_eval::apply_granted_zone_replacement_to_object(
                object,
                ability,
                extra.as_deref(),
            );
        }
        ResolvedPart::RetainSourceAttachmentOnProtection(source_id) => {
            object.protection_exempt_attachments.insert(*source_id);
        }
        ResolvedPart::RetainAttachments { source, rule } => {
            if rule.exempt_protection && *source != ObjectId::SENTINEL {
                object.protection_exempt_attachments.insert(*source);
            }
            object.retained_attachment_rules.push(*rule);
        }
        ResolvedPart::Abilities(change) => {
            if change.removal == Some(AbilityRemoval::Flying) {
                object.keywords.remove(&KeywordAbility::Flying);
            } else if change.removal == Some(AbilityRemoval::DamagePrevention) {
                let is_prevention = |ab: &crate::characteristics::StaticContinuousAbility| {
                    matches!(
                        ab,
                        crate::characteristics::StaticContinuousAbility::DamageRule {
                            rule: crate::characteristics::StaticDamageRule::PreventIncomingCombatToSource
                                | crate::characteristics::StaticDamageRule::PreventIncomingCombatAndExile
                                | crate::characteristics::StaticDamageRule::PreventIncomingRemovePlusOne
                                | crate::characteristics::StaticDamageRule::PreventIncomingRemovePlusOneIfCounter
                                | crate::characteristics::StaticDamageRule::PreventIncomingRemoveNPlusOne
                                | crate::characteristics::StaticDamageRule::PreventEnchantedCreature { .. }
                                | crate::characteristics::StaticDamageRule::PreventSourceCombat
                                | crate::characteristics::StaticDamageRule::PreventNoncombat
                                | crate::characteristics::StaticDamageRule::PreventCombatToAttackingArtifacts
                                | crate::characteristics::StaticDamageRule::ModifyDamage {
                                    op: crate::characteristics::StaticDamageOp::PreventAll,
                                    ..
                                }
                                | crate::characteristics::StaticDamageRule::ConditionalModifyDamage {
                                    op: crate::characteristics::StaticDamageOp::PreventAll,
                                    ..
                                },
                            ..
                        }
                    )
                };
                if let Some(ab) = &object.printed_text.continuous
                    && object.abilities.continuous == Some(ab.id())
                    && is_prevention(ab)
                {
                    object.abilities.continuous = None;
                }
                let removed_ids: BTreeSet<_> = object
                    .printed_text
                    .additional_battlefield_abilities
                    .iter()
                    .filter(|ab| is_prevention(ab))
                    .map(crate::characteristics::StaticContinuousAbility::id)
                    .collect();
                if !removed_ids.is_empty() {
                    object
                        .abilities
                        .additional_battlefield_abilities
                        .retain(|id| !removed_ids.contains(id));
                }
            } else if change.removal == Some(AbilityRemoval::AllKeywords) {
                object.keywords.clear();
                object.toxic_value = None;
                object.granted_exalted.clear();
                object.granted_combat_keywords.clear();
            } else if let Some(
                removal @ (AbilityRemoval::Banding | AbilityRemoval::BandsWithOther),
            ) = change.removal
            {
                object.keywords.retain(|keyword| {
                    !matches!(keyword, KeywordAbility::BandsWithOther(_))
                        && !(removal == AbilityRemoval::Banding
                            && *keyword == KeywordAbility::Banding)
                });
            } else if let Some(removal) = change.removal {
                object.abilities.remove(removal);
                if removal == AbilityRemoval::All {
                    object.abilities.layer6_all_removed = true;
                    object.intrinsic_mana.clear();
                    object.granted_any_color_mana.clear();
                    object.granted_fixed_mana.clear();
                    object.inherited_mana.clear();
                }
                object.keywords.clear();
                object.toxic_value = None;
                object.granted_exalted.clear();
                object.granted_unblockable = false;
                object.granted_combat_keywords.clear();
                object.granted_triggers.clear();
                object.granted_static_origins.clear();
                object.granted_activated.clear();
                object.inherited_activation_terms.clear();
                object.granted_restrictions.clear();
            }
            object.granted_unblockable |= change.grants_unblockable;
            if change.grants_goaded {
                match key {
                    EffectInstanceKey::Static { source, .. }
                    | EffectInstanceKey::Inherited { source, .. } => {
                        object.static_goad_sources.insert(source);
                    }
                    _ => {}
                }
            }
            object.doesnt_untap_during_untap_step |= change.doesnt_untap;
            object.cant_phase_out |= change.cant_phase_out;
            object.cannot_be_sacrificed |= change.cannot_be_sacrificed;
            object.cant_become_tapped_except_attacking |=
                change.cant_become_tapped_except_attacking;
            object.cant_leave_battlefield |= change.cant_leave_battlefield;
            if change.cant_die {
                object.cant_die = true;
                object.keywords.insert(KeywordAbility::Indestructible);
                object.cannot_be_sacrificed = true;
            }
            object.cant_be_chosen |= change.cant_be_chosen;
            if let Some(cap) = change.grant_max_attackers_at_self {
                object.abilities.combat_limits.max_attackers_at_self =
                    crate::program::CombatDeclarationLimits::merge_min(
                        object.abilities.combat_limits.max_attackers_at_self,
                        Some(cap),
                    );
            }
            if let Some(cap) = change.grant_max_attackers_at_controller {
                object.abilities.combat_limits.max_attackers_at_controller =
                    crate::program::CombatDeclarationLimits::merge_min(
                        object.abilities.combat_limits.max_attackers_at_controller,
                        Some(cap),
                    );
            }
            if let Some(cap) = change.grant_max_attackers_at_self {
                object.abilities.combat_limits.max_attackers_at_self =
                    crate::program::CombatDeclarationLimits::merge_min(
                        object.abilities.combat_limits.max_attackers_at_self,
                        Some(cap),
                    );
            }
            if let Some(cap) = change.grant_max_attackers_at_controller {
                object.abilities.combat_limits.max_attackers_at_controller =
                    crate::program::CombatDeclarationLimits::merge_min(
                        object.abilities.combat_limits.max_attackers_at_controller,
                        Some(cap),
                    );
            }
            if let Some(suppression) = change.suppressed_activations {
                object.suppressed_activations = match (object.suppressed_activations, suppression) {
                    (Some(crate::characteristics::ActivationSuppression::All), _)
                    | (_, crate::characteristics::ActivationSuppression::All) => {
                        Some(crate::characteristics::ActivationSuppression::All)
                    }
                    _ => Some(crate::characteristics::ActivationSuppression::NonMana),
                };
            }
            if !change.granted_triggers.is_empty() {
                object
                    .granted_triggers
                    .entry(key)
                    .or_default()
                    .extend(change.granted_triggers.iter().cloned());
            }
            object
                .suppressed_keywords
                .extend(&change.suppressed_keywords);
            if !change.removed_keywords.is_empty() {
                object.keywords.retain(|keyword| {
                    if change.removed_keywords.contains(keyword) {
                        return false;
                    }
                    if (change.remove_all_protection
                        || change
                            .remove_families
                            .contains(&super::KeywordFamily::Protection))
                        && matches!(
                            keyword,
                            KeywordAbility::ProtectionFromWhite
                                | KeywordAbility::ProtectionFromBlue
                                | KeywordAbility::ProtectionFromBlack
                                | KeywordAbility::ProtectionFromRed
                                | KeywordAbility::ProtectionFromGreen
                                | KeywordAbility::ProtectionFromMulticolored
                                | KeywordAbility::ProtectionFromSubtype(_)
                                | KeywordAbility::ProtectionFrom(_)
                                | KeywordAbility::AnyProtection
                        )
                    {
                        return false;
                    }
                    if (change.remove_all_landwalk
                        || change
                            .remove_families
                            .contains(&super::KeywordFamily::Landwalk))
                        && (keyword.is_landwalk() || matches!(keyword, KeywordAbility::AnyLandwalk))
                    {
                        return false;
                    }
                    true
                });
            }
            object.keywords.extend(&change.granted_keywords);
            object
                .keywords
                .retain(|keyword| !object.suppressed_keywords.contains(keyword));
            if let Some(amount) = &change.granted_toxic {
                object.toxic_value = Some(
                    object
                        .toxic_value
                        .as_ref()
                        .map_or_else(|| amount.clone(), |total| total.plus(amount)),
                );
            }
            if !change.granted_combat_keywords.is_empty() {
                object
                    .granted_combat_keywords
                    .insert(key, change.granted_combat_keywords.clone());
            }
            if let Some(attachment) = &change.granted_attachment {
                object.attachment_kind = Some(attachment.clone());
            }
            if change.granted_exalted != 0 {
                object.granted_exalted.insert(key, change.granted_exalted);
            }
        }
        ResolvedPart::Type(change) | ResolvedPart::TypeWithSubtypes { base: change, .. } => {
            let extra_subtypes = match operation {
                ResolvedPart::TypeWithSubtypes {
                    artifact_subtypes,
                    enchantment_subtypes,
                    ..
                } => Some((artifact_subtypes, enchantment_subtypes)),
                _ => None,
            };
            apply_type_operation(&change.supertypes, &mut object.current_supertypes);
            apply_type_operation(&change.types, &mut object.current_types);
            if !object.has_type(CardType::Instant) && !object.has_type(CardType::Sorcery) {
                object.current_spell_subtypes.clear();
            }
            if !object.has_type(CardType::Artifact) {
                object.current_artifact_subtypes.clear();
                if matches!(
                    object.attachment_kind,
                    Some(
                        crate::attachment::AttachmentKind::Equipment
                            | crate::attachment::AttachmentKind::Fortification
                    )
                ) {
                    object.attachment_kind = None;
                }
            }
            if !object.has_type(CardType::Enchantment) {
                object.current_enchantment_subtypes.clear();
                if matches!(
                    object.attachment_kind,
                    Some(crate::attachment::AttachmentKind::Aura(_))
                ) {
                    object.attachment_kind = None;
                }
            }
            if !object.carries_creature_subtypes() {
                object.current_creature_subtypes.clear();
            }
            if !object.has_type(CardType::Land) {
                object.current_land_subtypes.clear();
            }
            if !object.has_type(CardType::Planeswalker) {
                object.current_planeswalker_subtypes.clear();
            }
            if !object.has_type(CardType::Plane) {
                object.current_planar_subtypes.clear();
            }
            apply_subtype_operation(&change.subtypes, &mut object.current_creature_subtypes);
            if let Some((art_sub, ench_sub)) = extra_subtypes {
                if object.has_type(CardType::Artifact) {
                    apply_subtype_operation(art_sub, &mut object.current_artifact_subtypes);
                    if object
                        .current_artifact_subtypes
                        .contains(&crate::program::ArtifactSubtype::Equipment)
                        && object.attachment_kind.is_none()
                    {
                        object.attachment_kind = Some(crate::attachment::AttachmentKind::Equipment);
                    } else if !object
                        .current_artifact_subtypes
                        .contains(&crate::program::ArtifactSubtype::Equipment)
                        && object.attachment_kind
                            == Some(crate::attachment::AttachmentKind::Equipment)
                    {
                        object.attachment_kind = None;
                    }
                }
                if object.has_type(CardType::Enchantment) {
                    apply_subtype_operation(ench_sub, &mut object.current_enchantment_subtypes);
                    if !object
                        .current_enchantment_subtypes
                        .contains(&crate::program::EnchantmentSubtype::Aura)
                        && matches!(
                            object.attachment_kind,
                            Some(crate::attachment::AttachmentKind::Aura(_))
                        )
                    {
                        object.attachment_kind = None;
                    }
                }
            }
            // CR 305.7 removes availability, not the retained semantic text
            // used by an already-started static effect (CR 613.6).
            if object.has_type(CardType::Land)
                && matches!(&change.land_subtypes, SubtypeOperation::Set(kinds) if kinds.iter().any(|kind|kind.basic().is_some()))
            {
                object.abilities.remove(AbilityRemoval::All);
                object.granted_any_color_mana.clear();
                object.granted_fixed_mana.clear();
                object.inherited_mana.clear();
                object.keywords.clear();
                object.toxic_value = None;
                object.granted_exalted.clear();
                object.granted_unblockable = false;
                object.granted_combat_keywords.clear();
                object.granted_triggers.clear();
                object.granted_static_origins.clear();
                object.granted_activated.clear();
                object.inherited_activation_terms.clear();
                object.granted_restrictions.clear();
            }
            apply_subtype_operation(&change.land_subtypes, &mut object.current_land_subtypes);
            if !object.has_type(CardType::Land) {
                object.current_land_subtypes.clear();
            }
            object.derive_intrinsic_mana();
            // CR 205.3d is independent of whether a nonbattlefield object
            // retains its printed PT box under CR 208.3.
            if !object.carries_creature_subtypes() {
                object.current_creature_subtypes.clear();
            }
            if object.is_creature()
                || object.zone != ObjectZone::Battlefield && object.defined.printed_pt.is_some()
            {
                if object.power_toughness.is_none() {
                    object.power_toughness = Some(initial_pt(object.object, &object.defined));
                }
            } else {
                object.power_toughness = None;
            }
        }
        ResolvedPart::SetPT(pair) => {
            if let Some(pt) = object.power_toughness.as_mut() {
                pt.base = pair.clone();
                pt.derived = pair.clone();
                pt.half_power = false;
                pt.half_toughness = false;
                pt.applied_effects.push(key);
            }
        }
        ResolvedPart::SetPTHalf {
            power,
            half_power,
            toughness,
            half_toughness,
        } => {
            if let Some(pt) = object.power_toughness.as_mut() {
                let pair = PowerToughness {
                    power: power.clone(),
                    toughness: toughness.clone(),
                };
                pt.base = pair.clone();
                pt.derived = pair;
                pt.half_power = *half_power;
                pt.half_toughness = *half_toughness;
                pt.applied_effects.push(key);
            }
        }
        ResolvedPart::SetPower(power) => {
            if let Some(pt) = object.power_toughness.as_mut() {
                pt.base.power = power.clone();
                pt.derived.power = power.clone();
                pt.half_power = false;
                pt.applied_effects.push(key);
            }
        }
        ResolvedPart::SetToughness(toughness) => {
            if let Some(pt) = object.power_toughness.as_mut() {
                pt.base.toughness = toughness.clone();
                pt.derived.toughness = toughness.clone();
                pt.half_toughness = false;
                pt.applied_effects.push(key);
            }
        }
        ResolvedPart::ModifyPT(pair) => {
            if let Some(pt) = object.power_toughness.as_mut() {
                pt.derived.power = pt.derived.power.plus(&pair.power);
                pt.derived.toughness = pt.derived.toughness.plus(&pair.toughness);
                pt.applied_effects.push(key);
            }
        }
        ResolvedPart::ModifyPTHalfUnits {
            power_halves,
            toughness_halves,
        } => {
            if let Some(pt) = object.power_toughness.as_mut() {
                let total_p = i32::from(object.pt_half_remainder.0) + i32::from(*power_halves);
                let total_t = i32::from(object.pt_half_remainder.1) + i32::from(*toughness_halves);
                pt.derived.power = pt
                    .derived
                    .power
                    .plus(&RulesInteger::from(i64::from(total_p.div_euclid(2))));
                pt.derived.toughness = pt
                    .derived
                    .toughness
                    .plus(&RulesInteger::from(i64::from(total_t.div_euclid(2))));
                object.pt_half_remainder =
                    (total_p.rem_euclid(2) as i8, total_t.rem_euclid(2) as i8);
                pt.half_power = object.pt_half_remainder.0 != 0;
                pt.half_toughness = object.pt_half_remainder.1 != 0;
                pt.applied_effects.push(key);
            }
        }
        ResolvedPart::ModifyPTHalf {
            power_halves,
            toughness_halves,
        } => {
            if let Some(pt) = object.power_toughness.as_mut() {
                let cur_p = pt
                    .derived
                    .power
                    .times(&2.into())
                    .plus(&i64::from(pt.half_power).into());
                let (new_p, new_hp) = cur_p.plus(power_halves).div_rem_euclid_two();
                let cur_t = pt
                    .derived
                    .toughness
                    .times(&2.into())
                    .plus(&i64::from(pt.half_toughness).into());
                let (new_t, new_ht) = cur_t.plus(toughness_halves).div_rem_euclid_two();
                pt.derived.power = new_p;
                pt.half_power = new_hp;
                pt.derived.toughness = new_t;
                pt.half_toughness = new_ht;
                object.pt_half_remainder = (i8::from(new_hp), i8::from(new_ht));
                pt.applied_effects.push(key);
            }
        }
        ResolvedPart::SwitchPT => {
            if let Some(pt) = object.power_toughness.as_mut() {
                std::mem::swap(&mut pt.derived.power, &mut pt.derived.toughness);
                std::mem::swap(&mut pt.half_power, &mut pt.half_toughness);
                pt.applied_effects.push(key);
            }
        }
    }
}

/// Frozen private later-bucket probe: the caller supplies an explicitly prepared
/// scratch map and binding, without asserting whole-pass reachability.
#[cfg(test)]
pub(crate) fn qualification_static_probe(
    world: CharacteristicWorld<'_>,
    source: ObjectId,
    bucket: CharacteristicBucket,
    objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
    binding: PassBinding,
) -> Result<GeneratedComponent, CharacteristicInvariantError> {
    let physical = world
        .cards
        .get(source)
        .filter(|object| object.zone() == ObjectZone::Battlefield)
        .ok_or(CharacteristicInvariantError::InvalidStaticParts(source))?;
    let (program, copy_timestamp) = world
        .state
        .copiable_definition(physical, world.programs)
        .ok_or(CharacteristicInvariantError::MissingDefinition(
            physical.id(),
        ))?;
    let ability = program
        .continuous
        .as_deref()
        .ok_or(CharacteristicInvariantError::InvalidStaticParts(source))?;
    let timestamp = world.state.object_timestamp(source).ok_or(
        CharacteristicInvariantError::MissingBattlefieldTimestamp(source),
    )?;
    let key = EffectInstanceKey::Static {
        source,
        ability: ability.id(),
    };
    let instance = Instance {
        key,
        timestamp: copy_timestamp.unwrap_or(timestamp),
        origin: InstanceOrigin::Static { source, ability },
    };
    let battlefield = world
        .cards
        .iter()
        .filter(|object| object.zone() == ObjectZone::Battlefield)
        .map(|object| object.id())
        .collect();
    generate(
        world,
        instance,
        bucket,
        objects,
        &battlefield,
        &BTreeMap::from([(key, binding)]),
        world.name_rules,
    )
}

fn value_expr_mentions_source_in_graveyard(expr: &crate::program::ValueExpr) -> bool {
    matches!(
        expr,
        crate::program::ValueExpr::SourceState(crate::program::SourceStateExpr::InZone(
            crate::program::SourceZoneKind::Graveyard
        ))
    )
}

fn condition_mentions_source_in_graveyard(cond: &crate::toolbox::ConditionExpr) -> bool {
    match cond {
        crate::toolbox::ConditionExpr::Compare { left, right, .. } => {
            value_expr_mentions_source_in_graveyard(left)
                || value_expr_mentions_source_in_graveyard(right)
        }
        crate::toolbox::ConditionExpr::And(items) | crate::toolbox::ConditionExpr::Or(items) => {
            items.iter().any(condition_mentions_source_in_graveyard)
        }
        crate::toolbox::ConditionExpr::Not(inner) => condition_mentions_source_in_graveyard(inner),
        _ => false,
    }
}

/// CR 613.8a: Check whether Layer 4 component `a` adds subtypes to an object whose eligibility
/// to retain those subtypes (CR 205.3d) changed when prerequisite component `b` was applied
/// (e.g. Valkyrie's Call granting Angel to a Vehicle depends on Crew making it a Creature).
fn layer4_subtype_retention_depends(
    a_comp: &GeneratedComponent,
    saved: &[(ObjectId, ObjectCharacteristics)],
    after_objects: &BTreeMap<ObjectId, ObjectCharacteristics>,
) -> bool {
    for (obj_id, part) in &a_comp.generated {
        let Some((_, prev)) = saved.iter().find(|(id, _)| id == obj_id) else {
            continue;
        };
        let Some(curr) = after_objects.get(obj_id) else {
            continue;
        };
        let (change, art_sub, ench_sub) = match part {
            ResolvedPart::Type(change) => (change, None, None),
            ResolvedPart::TypeWithSubtypes {
                base: change,
                artifact_subtypes,
                enchantment_subtypes,
            } => (change, Some(artifact_subtypes), Some(enchantment_subtypes)),
            _ => continue,
        };
        let grants_type = |ty: CardType| match &change.types {
            TypeOperation::Add(set) | TypeOperation::Set(set) => set.contains(&ty),
            TypeOperation::Keep | TypeOperation::Remove(_) => false,
        };
        if !matches!(change.subtypes, SubtypeOperation::Keep)
            && !grants_type(CardType::Creature)
            && !grants_type(CardType::Kindred)
            && prev.carries_creature_subtypes() != curr.carries_creature_subtypes()
        {
            return true;
        }
        if !matches!(change.land_subtypes, SubtypeOperation::Keep)
            && !grants_type(CardType::Land)
            && prev.has_type(CardType::Land) != curr.has_type(CardType::Land)
        {
            return true;
        }
        if art_sub.is_some_and(|op| !matches!(op, SubtypeOperation::Keep))
            && !grants_type(CardType::Artifact)
            && prev.has_type(CardType::Artifact) != curr.has_type(CardType::Artifact)
        {
            return true;
        }
        if ench_sub.is_some_and(|op| !matches!(op, SubtypeOperation::Keep))
            && !grants_type(CardType::Enchantment)
            && prev.has_type(CardType::Enchantment) != curr.has_type(CardType::Enchantment)
        {
            return true;
        }
    }
    false
}
