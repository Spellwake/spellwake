use super::*;
use crate::{characteristics::Color, occurrence::SupportedAppearance, stack_window::StackEntry};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(in crate::effects) struct ProtectionSource {
    pub(in crate::effects) colors: BTreeSet<Color>,
    pub creature_subtypes: BTreeSet<CreatureTypeId>,
    pub land_subtypes: BTreeSet<crate::land::LandType>,
    pub artifact_subtypes: BTreeSet<crate::program::ArtifactSubtype>,
    pub enchantment_subtypes: BTreeSet<crate::program::EnchantmentSubtype>,
    pub planeswalker_subtypes: BTreeSet<crate::program::PlaneswalkerSubtype>,
    pub spell_subtypes: BTreeSet<crate::program::SpellSubtype>,
    pub card_types: BTreeSet<CardType>,
    pub supertypes: BTreeSet<crate::program::Supertype>,
    pub mana_value: Option<RulesInteger>,
    pub is_creature: bool,
    pub controller: Option<SeatId>,
    pub is_ability: bool,
    pub is_activated_ability: bool,
    pub is_aura: bool,
    pub object_id: Option<ObjectId>,
    pub tapped: Option<bool>,
    pub is_token: bool,
    pub is_commander: bool,
    pub is_ring_bearer: bool,
    pub is_spell: bool,
    pub is_permanent: bool,
    pub has_any_counter: bool,
    pub names: Option<spellwake_contracts::names::ObjectNames>,
    pub printing_metadata: Option<crate::program::PrintingMetadata>,
    pub extended_printing_metadata: Option<crate::program::ExtendedPrintingMetadata>,
    pub lets_player_roll_die: bool,
}
impl ProtectionSource {
    pub(super) fn with_controller(mut self, controller: SeatId) -> Self {
        self.controller = Some(controller);
        self
    }

    /// Marks the source as an activated ability controlled by `controller`.
    pub(super) fn with_ability_controller(mut self, controller: SeatId) -> Self {
        self.controller = Some(controller);
        self.is_ability = true;
        self.is_activated_ability = true;
        self.is_spell = false;
        self
    }
}
impl From<&ObjectCharacteristics> for ProtectionSource {
    fn from(source: &ObjectCharacteristics) -> Self {
        Self {
            colors: source.current_colors.clone(),
            creature_subtypes: source.current_creature_subtypes.clone(),
            land_subtypes: source.current_land_subtypes.clone(),
            artifact_subtypes: source.current_artifact_subtypes.clone(),
            enchantment_subtypes: source.current_enchantment_subtypes.clone(),
            planeswalker_subtypes: source.current_planeswalker_subtypes.clone(),
            spell_subtypes: source.current_spell_subtypes.clone(),
            card_types: source.current_types.clone(),
            supertypes: source.current_supertypes.clone(),
            mana_value: Some(source.defined.mana_value.clone()),
            is_creature: source.is_creature(),
            controller: source.controller,
            is_ability: false,
            is_activated_ability: false,
            is_aura: matches!(
                source.attachment_kind,
                Some(crate::attachment::AttachmentKind::Aura(_))
            ),
            object_id: Some(source.object),
            tapped: source.tapped,
            is_token: source.is_token,
            is_commander: source.commander_owner.is_some(),
            is_ring_bearer: source.is_ring_bearer,
            is_spell: source.zone == ObjectZone::Stack,
            is_permanent: source.zone == ObjectZone::Battlefield,
            has_any_counter: source.has_any_counter,
            names: Some(source.current_names.clone()),
            printing_metadata: source.printing_metadata.as_deref().cloned(),
            extended_printing_metadata: source.extended_printing_metadata.as_deref().cloned(),
            lets_player_roll_die: false,
        }
    }
}
impl From<&CopiableSpellTraits> for ProtectionSource {
    fn from(source: &CopiableSpellTraits) -> Self {
        Self {
            colors: source.colors.clone(),
            creature_subtypes: source.creature_subtypes.clone(),
            artifact_subtypes: source.artifact_subtypes.clone(),
            enchantment_subtypes: source.enchantment_subtypes.clone(),
            spell_subtypes: source.spell_subtypes.clone(),
            card_types: source.card_types.clone(),
            supertypes: source.supertypes.clone(),
            mana_value: Some(source.mana_value.clone()),
            is_creature: source.card_types.contains(&CardType::Creature),
            is_spell: true,
            names: Some(source.names.clone()),
            ..Default::default()
        }
    }
}
impl From<&Program> for ProtectionSource {
    fn from(source: &Program) -> Self {
        Self {
            colors: if source.printed_keywords.contains(&KeywordAbility::Devoid) {
                BTreeSet::new()
            } else {
                source.defined_colors()
            },
            creature_subtypes: source.creature_subtypes.clone(),
            land_subtypes: source.land_subtypes.clone(),
            artifact_subtypes: source.artifact_subtypes.clone(),
            enchantment_subtypes: source.enchantment_subtypes.clone(),
            planeswalker_subtypes: source.planeswalker_subtypes.clone(),
            spell_subtypes: source.spell_subtypes.clone(),
            card_types: source.card_types.clone(),
            supertypes: source.supertypes.clone(),
            mana_value: Some(source.mana_value()),
            is_creature: source.has_type(CardType::Creature),
            is_aura: matches!(
                source.permanent().and_then(|p| p.attachment.as_ref()),
                Some(crate::attachment::AttachmentKind::Aura(_))
            ),
            is_permanent: source.permanent().is_some(),
            is_spell: !source.has_type(CardType::Land),
            names: Some(source.names.clone()),
            printing_metadata: source.printing_metadata.as_deref().cloned(),
            extended_printing_metadata: source.extended_printing_metadata.as_deref().cloned(),
            lets_player_roll_die: source.contains_die_roll(),
            ..Default::default()
        }
    }
}

impl EffectWindow {
    /// Copiable colors stored with an instruction spell, including noncard copies.
    pub fn stack_copy_colors(&self, entry: StackEntryId) -> Option<&BTreeSet<Color>> {
        match self.payloads.get(&entry)? {
            StackPayload::Instructions(payload) => Some(&payload.copiable_traits.as_ref()?.colors),
            StackPayload::Permanent => None,
        }
    }
    /// Evaluate a generalized [`crate::characteristics::ProtectionClause`] against `source`.
    pub(in crate::effects) fn protection_clause_matches(
        clause: &crate::characteristics::ProtectionClause,
        source: &ProtectionSource,
        defender_controller: Option<SeatId>,
        defender_object: Option<&ObjectCharacteristics>,
        current: &EvaluatedCharacteristics,
        window: Option<&EffectWindow>,
    ) -> bool {
        use crate::characteristics::ProtectionClause as PC;

        if !clause.any_types.matches_any(&source.card_types)
            || !clause.required_types.matches_all(&source.card_types)
            || !clause.forbidden_types.matches_none(&source.card_types)
            || !clause.required_supertypes.matches_all(&source.supertypes)
            || !clause.forbidden_supertypes.matches_none(&source.supertypes)
            || !clause.color.matches(&source.colors)
        {
            return false;
        }
        if let Some(sub) = clause.subtype {
            let has_sub = sub.matches_sets(
                &source.creature_subtypes,
                &source.land_subtypes,
                &source.artifact_subtypes,
                &source.enchantment_subtypes,
                &source.planeswalker_subtypes,
                &source.spell_subtypes,
                source.is_aura,
            );
            let forbid = (clause.flags & PC::FLAG_FORBID_SUBTYPE) != 0;
            if forbid {
                if has_sub {
                    return false;
                }
            } else if !has_sub {
                return false;
            }
        }
        if clause.mana_value_min > 0
            && !source
                .mana_value
                .as_ref()
                .is_some_and(|mv| *mv >= i64::from(clause.mana_value_min).into())
        {
            return false;
        }
        if (clause.flags & PC::FLAG_HAS_MV_MAX) != 0
            && !source
                .mana_value
                .as_ref()
                .is_some_and(|mv| *mv <= i64::from(clause.mana_value_max).into())
        {
            return false;
        }
        if (clause.flags & PC::FLAG_ODD_MV) != 0
            && !source
                .mana_value
                .as_ref()
                .and_then(RulesInteger::to_usize)
                .is_some_and(|n| !n.is_multiple_of(2))
        {
            return false;
        }
        if (clause.flags & PC::FLAG_EVEN_MV) != 0
            && !source
                .mana_value
                .as_ref()
                .and_then(RulesInteger::to_usize)
                .is_some_and(|n| n.is_multiple_of(2))
        {
            return false;
        }
        if (clause.flags & PC::FLAG_TAPPED) != 0 && source.tapped != Some(true) {
            return false;
        }
        if (clause.flags & PC::FLAG_UNTAPPED) != 0 && source.tapped != Some(false) {
            return false;
        }
        if (clause.flags & PC::FLAG_TOKEN) != 0 && !source.is_token {
            return false;
        }
        if (clause.flags & PC::FLAG_NONTOKEN) != 0 && source.is_token {
            return false;
        }
        if (clause.flags & PC::FLAG_COMMANDER) != 0 && !source.is_commander {
            return false;
        }
        if (clause.flags & PC::FLAG_NONCOMMANDER) != 0 && source.is_commander {
            return false;
        }
        if (clause.flags & PC::FLAG_RING_BEARER) != 0 && !source.is_ring_bearer {
            return false;
        }
        if (clause.flags & PC::FLAG_HISTORIC) != 0 {
            let is_historic = source.card_types.contains(&CardType::Artifact)
                || source
                    .supertypes
                    .contains(&crate::program::Supertype::Legendary)
                || source
                    .enchantment_subtypes
                    .contains(&crate::program::EnchantmentSubtype::Saga);
            if !is_historic {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_ENCHANTED) != 0 {
            let enchanted = source.object_id.is_some_and(|sid| {
                current.objects.values().any(|att| {
                    att.zone == ObjectZone::Battlefield
                        && att.attached_to == Some(TargetRef::Object(sid))
                        && matches!(
                            att.attachment_kind,
                            Some(crate::attachment::AttachmentKind::Aura(_))
                        )
                })
            });
            if !enchanted {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_EQUIPPED) != 0 {
            let equipped = source.object_id.is_some_and(|sid| {
                current.objects.values().any(|att| {
                    att.zone == ObjectZone::Battlefield
                        && att.attached_to == Some(TargetRef::Object(sid))
                        && matches!(
                            att.attachment_kind,
                            Some(crate::attachment::AttachmentKind::Equipment)
                        )
                })
            });
            if !equipped {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_MODIFIED) != 0 {
            let modified = source.has_any_counter
                || source.object_id.is_some_and(|sid| {
                    current.objects.values().any(|att| {
                        att.zone == ObjectZone::Battlefield
                            && att.attached_to == Some(TargetRef::Object(sid))
                            && (matches!(
                                att.attachment_kind,
                                Some(crate::attachment::AttachmentKind::Equipment)
                            ) || (matches!(
                                att.attachment_kind,
                                Some(crate::attachment::AttachmentKind::Aura(_))
                            ) && att.controller == source.controller))
                    })
                });
            if !modified {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_CONTROLLER_OPPONENT) != 0
            && !source.controller.is_some_and(|ctrl| {
                defender_controller.is_some_and(|def| {
                    window.map_or(def != ctrl, |w| {
                        w.characteristics
                            .is_opponent_of(w.window.participants(), def, ctrl)
                    })
                })
            })
        {
            return false;
        }
        if (clause.flags & PC::FLAG_CONTROLLER_YOU) != 0
            && !source
                .controller
                .is_some_and(|ctrl| defender_controller == Some(ctrl))
        {
            return false;
        }
        if (clause.flags & PC::FLAG_CONTROLLER_NOT_YOU) != 0
            && !source
                .controller
                .is_some_and(|ctrl| defender_controller.is_some_and(|def| def != ctrl))
        {
            return false;
        }
        if (clause.flags & PC::FLAG_IS_ABILITY) != 0 && !source.is_ability {
            return false;
        }
        if (clause.flags & PC::FLAG_IS_SPELL) != 0 && (source.is_ability || !source.is_spell) {
            return false;
        }
        if (clause.flags & PC::FLAG_IS_PERMANENT) != 0
            && (source.is_ability || !source.is_permanent)
        {
            return false;
        }
        if (clause.flags & PC::FLAG_COMMANDER_COLOR) != 0 {
            let mut cmd_colors = BTreeSet::new();
            if let Some(def) = defender_controller {
                if let Some(id_colors) = window
                    .and_then(|w| w.commander_color_identities.as_ref())
                    .and_then(|m| m.get(&def))
                {
                    cmd_colors.extend(id_colors.iter().copied());
                }
                for obj in current.objects.values() {
                    if obj.commander_owner == Some(def) {
                        cmd_colors.extend(obj.current_colors.iter().copied());
                    }
                }
            }
            if !source.colors.iter().any(|c| cmd_colors.contains(c)) {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_CHOSEN_COLOR) != 0 {
            let chosen = defender_object.and_then(|o| o.entry_color).or_else(|| {
                window
                    .and_then(|w| w.resolution_cursor())
                    .and_then(|c| c.chosen_effect_color)
                    .and_then(Color::from_mana)
            });
            if !chosen.is_some_and(|c| source.colors.contains(&c)) {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_CHOSEN_CARD_TYPE) != 0 {
            let chosen = window.and_then(|w| {
                defender_object
                    .and_then(|o| w.entry_chosen_card_type(o.object))
                    .or_else(|| {
                        w.resolution_cursor()
                            .and_then(|c| c.results.chosen_card_type)
                    })
            });
            if !chosen.is_some_and(|ct| source.card_types.contains(&ct)) {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_CHOSEN_CREATURE_TYPE) != 0 {
            let chosen = defender_object.and_then(|o| o.entry_creature_type);
            if !chosen.is_some_and(|st| source.creature_subtypes.contains(&st)) {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_CHOSEN_NAME) != 0 {
            let matched = window.is_some_and(|w| {
                source.names.as_ref().is_some_and(|names| {
                    w.object_matches_chosen_name(names, defender_object.map(|o| o.object))
                })
            });
            if !matched {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_CHOSEN_PLAYER) != 0 {
            let chosen = window.and_then(|w| {
                defender_object
                    .and_then(|o| {
                        w.characteristics
                            .entry_player_choices
                            .get(&o.object)
                            .copied()
                    })
                    .or_else(|| w.resolution_cursor().and_then(|c| c.chosen_opponent))
            });
            if !chosen.is_some_and(|seat| source.controller == Some(seat)) {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_WITH_ANY_COUNTER) != 0 && !source.has_any_counter {
            return false;
        }

        if (clause.flags & PC::FLAG_CAST_THIS_TURN) != 0 {
            let cast_this_turn = source.is_spell
                || (source.is_permanent
                    && source.object_id.is_some_and(|sid| {
                        let entered_this_turn = current
                            .objects
                            .get(&sid)
                            .is_some_and(|o| o.entered_this_turn);
                        let was_cast = window.is_some_and(|w| {
                            w.characteristics.cast_summaries.contains_key(&sid)
                                || w.characteristics.cast_by_controller_objects.contains(&sid)
                                || w.characteristics.cast_from_hand_objects.contains(&sid)
                        });
                        entered_this_turn && was_cast
                    }));
            if !cast_this_turn {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_EACH_OF_ITS_COLORS) != 0 {
            let shares = defender_object
                .is_some_and(|def| def.current_colors.iter().any(|c| source.colors.contains(c)));
            if !shares {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_COLORS_AMONG_PERMANENTS_YOU_CONTROL) != 0 {
            let shares = defender_controller.is_some_and(|def| {
                current.objects.values().any(|o| {
                    o.zone == ObjectZone::Battlefield
                        && o.controller == Some(def)
                        && o.current_colors.iter().any(|c| source.colors.contains(c))
                })
            });
            if !shares {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_TWO_OR_MORE_CREATURE_TYPES) != 0
            && source.creature_subtypes.len() < 2
        {
            return false;
        }
        if (clause.flags & PC::FLAG_ENEMY_COLORED_MULTICOLORED) != 0 {
            use crate::characteristics::Color;
            let has = |c: Color| source.colors.contains(&c);
            let is_enemy_colored = (has(Color::White) && has(Color::Black))
                || (has(Color::Blue) && has(Color::Red))
                || (has(Color::Black) && has(Color::Green))
                || (has(Color::Red) && has(Color::White))
                || (has(Color::Green) && has(Color::Blue));
            if !is_enemy_colored {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_EXILED_CARD_TYPES) != 0 {
            let shares = window.is_some_and(|w| {
                defender_object.is_some_and(|def| {
                    current.objects.values().any(|ex| {
                        ex.zone == ObjectZone::Exile
                            && w.is_linked_exile_of(def.object, ex.object)
                            && ex
                                .current_types
                                .iter()
                                .any(|ct| source.card_types.contains(ct))
                    })
                })
            });
            if !shares {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_WORD_COUNT_IN_NAME) != 0 {
            let target_words = usize::from(clause.word_count_in_name);
            let matches_words = source.names.as_ref().is_some_and(|names| {
                names
                    .iter()
                    .any(|n| n.as_str().split_whitespace().count() == target_words)
            });
            if !matches_words {
                return false;
            }
        }
        let source_program = source.object_id.and_then(|sid| {
            window.and_then(|w| {
                w.window
                    .cards()
                    .get(sid)
                    .and_then(|obj| obj.base_program(&w.programs))
            })
        });
        let source_meta = source
            .printing_metadata
            .as_ref()
            .or_else(|| source_program.and_then(|p| p.printing_metadata.as_deref()));
        let source_ext = source
            .extended_printing_metadata
            .as_ref()
            .or_else(|| source_program.and_then(|p| p.extended_printing_metadata.as_deref()));
        if (clause.flags & PC::FLAG_WORDY) != 0 {
            let is_wordy = source_ext.is_some_and(|e| e.rules_text_lines >= 4)
                || source_meta.is_some_and(|m| m.lines_of_rules_text() >= 4);
            if !is_wordy {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_OPEN_MOUTH_ART) != 0 {
            let has_open_mouth = source_ext.is_some_and(|e| {
                e.art_tags
                    .iter()
                    .any(|t| t.trim().eq_ignore_ascii_case("open_mouth_loose_lips"))
            }) || source_meta.is_some_and(|m| {
                m.art_tags
                    .iter()
                    .any(|t| t.trim().eq_ignore_ascii_case("open_mouth_loose_lips"))
            });
            if !has_open_mouth {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_BLACK_BORDERS) != 0
            && !source_meta
                .is_some_and(|m| m.border_color == Some(crate::program::BorderColor::Black))
        {
            return false;
        }
        if (clause.flags & PC::FLAG_WATERMARKS) != 0
            && !source_meta
                .and_then(|m| m.watermark.as_deref())
                .is_some_and(|w| !w.trim().is_empty())
        {
            return false;
        }
        if (clause.flags & PC::FLAG_EVEN_COLLECTOR_NUMBER) != 0
            && !source_meta
                .and_then(crate::program::PrintingMetadata::collector_number_value)
                .is_some_and(|n| n % 2 == 0)
        {
            return false;
        }
        if (clause.flags & PC::FLAG_ODD_COLLECTOR_NUMBER) != 0
            && !source_meta
                .and_then(crate::program::PrintingMetadata::collector_number_value)
                .is_some_and(|n| n % 2 == 1)
        {
            return false;
        }
        if (clause.flags & PC::FLAG_DIE_ROLLS) != 0 {
            let rolls_die = source.lets_player_roll_die
                || source_program.is_some_and(crate::program::Program::contains_die_roll);
            if !rolls_die {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_CHOSEN_ARTIST) != 0 {
            let source_artist = source_meta
                .and_then(|m| m.artist.as_deref())
                .map(|a| a.trim().to_ascii_lowercase());
            let matched = source_artist.is_some_and(|art| {
                window.is_some_and(|w| {
                    defender_object.is_some_and(|def| {
                        w.characteristics
                            .eot_chosen_artists
                            .get(&def.object)
                            .is_some_and(|set| set.contains(&art))
                    })
                })
            });
            if !matched {
                return false;
            }
        }
        if (clause.flags & PC::FLAG_NAMES_STARTING_WITH_STICKER_LETTER) != 0 {
            let matched = window.is_some_and(|w| {
                defender_object.is_some_and(|def| {
                    let Some(stickers) = w.characteristics.name_stickers.get(&def.object) else {
                        return false;
                    };
                    let Some(source_names) = source.names.as_ref() else {
                        return false;
                    };
                    stickers.iter().any(|(sticker, _)| {
                        let Some(sticker_first) = sticker
                            .chars()
                            .find(char::is_ascii_alphabetic)
                            .map(|c| c.to_ascii_lowercase())
                        else {
                            return false;
                        };
                        source_names.iter().any(|name| {
                            name.as_str()
                                .chars()
                                .find(char::is_ascii_alphabetic)
                                .map(|c| c.to_ascii_lowercase())
                                == Some(sticker_first)
                        })
                    })
                })
            });
            if !matched {
                return false;
            }
        }
        true
    }
    pub(super) fn dynamic_protection_matches(
        quality: crate::characteristics::DynamicProtectionQuality,
        source: &ProtectionSource,
        defender_controller: Option<SeatId>,
        defender_object: Option<&ObjectCharacteristics>,
        current: &EvaluatedCharacteristics,
        window: Option<&Self>,
    ) -> bool {
        use crate::characteristics::DynamicProtectionQuality as D;
        match quality {
            D::ManaValueNotChosenNumber => {
                let Some(obj) = defender_object else {
                    return false;
                };
                let Some(chosen) =
                    window.and_then(|w| w.characteristics.entry_chosen_number(obj.object))
                else {
                    return false;
                };
                source
                    .mana_value
                    .as_ref()
                    .is_some_and(|mv| *mv != RulesInteger::from(i64::from(chosen)))
            }
            D::ManaValueChosenParity => {
                let Some(obj) = defender_object else {
                    return false;
                };
                let Some(parity) = window.and_then(|w| {
                    w.characteristics
                        .entry_option_choices
                        .get(&obj.object)
                        .copied()
                }) else {
                    return false;
                };
                source
                    .mana_value
                    .as_ref()
                    .and_then(RulesInteger::to_usize)
                    .is_some_and(|n| {
                        (parity == 0 && !n.is_multiple_of(2))
                            || (parity == 1 && n.is_multiple_of(2))
                    })
            }
            D::ColorsNotInCommanderIdentity => {
                if source.colors.is_empty() {
                    return false;
                }
                let mut cmd_colors = BTreeSet::new();
                if let Some(def) = defender_controller {
                    if let Some(id_colors) = window
                        .and_then(|w| w.commander_color_identities.as_ref())
                        .and_then(|m| m.get(&def))
                    {
                        cmd_colors.extend(id_colors.iter().copied());
                    }
                    for obj in current.objects.values() {
                        if obj.commander_owner == Some(def) {
                            cmd_colors.extend(obj.current_colors.iter().copied());
                        }
                    }
                }
                source.colors.iter().any(|c| !cmd_colors.contains(c))
            }
        }
    }

    /// CR 702.16c/d: Whether protection prevents `source` from remaining attached to `host`
    /// (does NOT apply targeting-only restrictions like hexproof, shroud, or `can't be targeted by spells`).
    pub(super) fn protected_from_attachment(
        &self,
        host: TargetRef,
        source: &ProtectionSource,
        current: &EvaluatedCharacteristics,
    ) -> bool {
        match host {
            TargetRef::Object(id) => current.get(id).is_some_and(|object| {
                object.zone == ObjectZone::Battlefield
                    && (object.protected_from_source_with_teams(
                        &source.colors,
                        &source.card_types,
                        &source.creature_subtypes,
                        &source.supertypes,
                        source.mana_value.as_ref(),
                        source.is_creature,
                        source.controller,
                        Some(&self.characteristics.seat_teams),
                    ) || object.keywords.iter().any(|kw| {
                        matches!(
                            kw,
                            KeywordAbility::ProtectionFrom(
                                crate::characteristics::ProtectionFromQuality::Clause(clause)
                            ) if Self::protection_clause_matches(
                                clause,
                                source,
                                object.controller,
                                Some(object),
                                current,
                                Some(self),
                            )
                        ) || matches!(
                            kw,
                            KeywordAbility::ProtectionFrom(
                                crate::characteristics::ProtectionFromQuality::WithCounter(_)
                            ) if source.is_permanent && source.has_any_counter
                        ) || matches!(
                            kw,
                            KeywordAbility::ProtectionFrom(
                                crate::characteristics::ProtectionFromQuality::Dynamic(dq)
                            ) if Self::dynamic_protection_matches(
                                *dq,
                                source,
                                object.controller,
                                Some(object),
                                current,
                                Some(self),
                            )
                        )
                    }))
            }),
            TargetRef::Player(player) => {
                current
                    .player_protection_colors(player)
                    .any(|color| source.colors.contains(&color))
                    || current
                        .player_granted_keywords
                        .get(&player)
                        .into_iter()
                        .flatten()
                        .any(|kw| {
                            Self::player_keyword_protects_source(
                                *kw,
                                player,
                                None,
                                source,
                                current,
                                Some(self),
                                false,
                            )
                        })
                    || current
                        .player_sourced_keywords
                        .get(&player)
                        .into_iter()
                        .flatten()
                        .any(|&(grant_id, kw)| {
                            Self::player_keyword_protects_source(
                                kw,
                                player,
                                current.get(grant_id),
                                source,
                                current,
                                Some(self),
                                false,
                            )
                        })
            }
            TargetRef::Stack(_) => false,
        }
    }
    fn player_keyword_protects_source(
        kw: KeywordAbility,
        player: SeatId,
        grant_source: Option<&ObjectCharacteristics>,
        source: &ProtectionSource,
        current: &EvaluatedCharacteristics,
        window: Option<&Self>,
        include_hexproof_shroud: bool,
    ) -> bool {
        let is_opp = |a: SeatId, b: SeatId| {
            window.map_or(a != b, |w| {
                w.characteristics
                    .is_opponent_of(w.window.participants(), a, b)
            })
        };
        match kw {
            KeywordAbility::Shroud if include_hexproof_shroud => true,
            KeywordAbility::Hexproof if include_hexproof_shroud => {
                source.controller.is_some_and(|ctrl| is_opp(player, ctrl))
            }
            KeywordAbility::HexproofFrom(quality) if include_hexproof_shroud => {
                source.controller.is_some_and(|ctrl| is_opp(player, ctrl))
                    && match quality {
                        crate::characteristics::HexproofQuality::Color(c) => {
                            source.colors.contains(&c)
                        }
                        crate::characteristics::HexproofQuality::Monocolored => {
                            source.colors.len() == 1
                        }
                        crate::characteristics::HexproofQuality::Multicolored => {
                            source.colors.len() >= 2
                        }
                        crate::characteristics::HexproofQuality::CardType(ct) => {
                            source.card_types.contains(&ct)
                        }
                        crate::characteristics::HexproofQuality::Subtype(st) => {
                            source.creature_subtypes.contains(&st)
                        }
                        crate::characteristics::HexproofQuality::ActivatedOrTriggeredAbility => {
                            source.is_ability
                        }
                        crate::characteristics::HexproofQuality::EachOfItsColors
                        | crate::characteristics::HexproofQuality::ChosenColor => false,
                    }
            }
            KeywordAbility::ProtectionFromWhite => source.colors.contains(&Color::White),
            KeywordAbility::ProtectionFromBlue => source.colors.contains(&Color::Blue),
            KeywordAbility::ProtectionFromBlack => source.colors.contains(&Color::Black),
            KeywordAbility::ProtectionFromRed => source.colors.contains(&Color::Red),
            KeywordAbility::ProtectionFromGreen => source.colors.contains(&Color::Green),
            KeywordAbility::ProtectionFromMulticolored => source.colors.len() >= 2,
            KeywordAbility::ProtectionFromSubtype(sub) => {
                sub.matches(&source.creature_subtypes, source.is_creature)
            }
            KeywordAbility::ProtectionFrom(quality) => match quality {
                crate::characteristics::ProtectionFromQuality::Colorless => {
                    source.colors.is_empty()
                }
                crate::characteristics::ProtectionFromQuality::Monocolored => {
                    source.colors.len() == 1
                }
                crate::characteristics::ProtectionFromQuality::CardType(ct) => {
                    source.card_types.contains(&ct)
                }
                crate::characteristics::ProtectionFromQuality::Everything => true,
                crate::characteristics::ProtectionFromQuality::Player(seat) => {
                    source.controller == Some(seat)
                }
                crate::characteristics::ProtectionFromQuality::ManaValueAtMost(max) => source
                    .mana_value
                    .as_ref()
                    .is_some_and(|mv| *mv <= i64::from(max).into()),
                crate::characteristics::ProtectionFromQuality::ManaValueAtLeast(min) => source
                    .mana_value
                    .as_ref()
                    .is_some_and(|mv| *mv >= i64::from(min).into()),
                crate::characteristics::ProtectionFromQuality::Snow => {
                    source.supertypes.contains(&crate::program::Supertype::Snow)
                }
                crate::characteristics::ProtectionFromQuality::LegendaryCreatures => {
                    source.is_creature
                        && source
                            .supertypes
                            .contains(&crate::program::Supertype::Legendary)
                }
                crate::characteristics::ProtectionFromQuality::Opponents => {
                    source.controller.is_some_and(|ctrl| is_opp(player, ctrl))
                }
                crate::characteristics::ProtectionFromQuality::WithCounter(_) => {
                    source.is_permanent && source.has_any_counter
                }
                crate::characteristics::ProtectionFromQuality::Dynamic(dq) => {
                    Self::dynamic_protection_matches(
                        dq,
                        source,
                        Some(player),
                        grant_source,
                        current,
                        window,
                    )
                }
                crate::characteristics::ProtectionFromQuality::Clause(clause) => {
                    Self::protection_clause_matches(
                        &clause,
                        source,
                        Some(player),
                        grant_source,
                        current,
                        window,
                    )
                }
                crate::characteristics::ProtectionFromQuality::OpponentCreatures => {
                    source.is_creature && source.controller.is_some_and(|ctrl| is_opp(player, ctrl))
                }
            },
            _ => false,
        }
    }

    pub(super) fn protected_target_in_window(
        &self,
        target: TargetRef,
        source: &ProtectionSource,
        current: &EvaluatedCharacteristics,
    ) -> bool {
        Self::protected_target_with_window(target, source, current, Some(self))
    }

    /// Enforce `CantBeTargetedByExtended` rules that specify `source_filter` or
    /// `abilities_from_filter` across both battlefield and non-battlefield zones
    /// (e.g. Tomik, Distinguished Advokist).
    fn zoned_target_restricted(
        &self,
        target_id: ObjectId,
        source: &ProtectionSource,
        current: &EvaluatedCharacteristics,
    ) -> bool {
        let Some(src_ctrl) = source.controller else {
            return false;
        };
        for perm in current
            .objects
            .values()
            .filter(|o| o.zone == ObjectZone::Battlefield)
        {
            let Some(perm_ctrl) = perm.controller else {
                continue;
            };
            for rule in perm.active_battlefield_rules() {
                let crate::characteristics::StaticContinuousAbility::Restriction {
                    rule:
                        crate::characteristics::StaticRestriction::CantBeTargetedByExtended {
                            selector,
                            source_filter,
                            abilities_from_filter,
                            ..
                        },
                    ..
                } = rule
                else {
                    continue;
                };
                let filter_opt = if source.is_ability {
                    abilities_from_filter.as_deref()
                } else {
                    source_filter.as_deref()
                };
                let Some(filter) = filter_opt else {
                    continue;
                };
                if !crate::characteristics::selector_matches_permanent(
                    self.window.cards(),
                    current,
                    perm.object,
                    perm_ctrl,
                    selector,
                    target_id,
                    &self.name_rules,
                ) {
                    continue;
                }
                if filter == &crate::program::ObjectFilter::any().opposing() {
                    if self.characteristics.is_opponent_of(
                        self.window.participants(),
                        perm_ctrl,
                        src_ctrl,
                    ) {
                        return true;
                    }
                } else if filter == &crate::program::ObjectFilter::any() {
                    return true;
                }
            }
        }
        false
    }

    fn protected_target_with_window(
        target: TargetRef,
        source: &ProtectionSource,
        current: &EvaluatedCharacteristics,
        window: Option<&Self>,
    ) -> bool {
        let is_opp = |owner: SeatId, ctrl: SeatId| {
            window.map_or(owner != ctrl, |w| {
                w.characteristics
                    .is_opponent_of(w.window.participants(), owner, ctrl)
            })
        };
        let seat_teams = window.map(|w| &w.characteristics.seat_teams);
        match target {
            TargetRef::Object(id) => current.get(id).is_some_and(|object| {
                let hexproof_ignored = source
                    .controller
                    .is_some_and(|ctrl| object.hexproof_ignored_by.contains(&ctrl));
                let restricted_by_static =
                    ((object.cannot_be_targeted_by_auras || object.cannot_be_enchanted)
                        && source.is_aura
                        && !source.is_ability)
                        || (source.is_aura
                            && !source.is_ability
                            && !object.cannot_be_enchanted_by_other_auras.is_empty())
                        || (object.cannot_be_targeted_by_spells && !source.is_ability)
                        || (object.cannot_be_targeted_by_activated_abilities
                            && source.is_activated_ability)
                        || (!object.cannot_be_targeted_by_colors.is_empty()
                            && object
                                .cannot_be_targeted_by_colors
                                .matches_any(&source.colors))
                        || (!source.is_ability
                            && !object.cannot_be_targeted_by_spells_of_colors.is_empty()
                            && object
                                .cannot_be_targeted_by_spells_of_colors
                                .matches_any(&source.colors))
                        || source.controller.is_some_and(|ctrl| {
                            object.cannot_be_targeted_by_players.contains(&ctrl)
                        })
                        || object
                            .cannot_be_targeted_by_non_colors
                            .iter()
                            .any(|mask| !mask.is_empty() && !mask.matches_any(&source.colors))
                        || (source.controller.is_some_and(|ctrl| {
                            object.controller.is_some_and(|o| is_opp(o, ctrl))
                        }) && object
                            .cannot_be_targeted_by_opponent_non_colors
                            .iter()
                            .any(|mask| !mask.is_empty() && !mask.matches_any(&source.colors)))
                        || (!source.is_ability
                            && !object
                                .cannot_be_targeted_by_opponent_spells_of_colors
                                .is_empty()
                            && source.controller.is_some_and(|ctrl| {
                                object.controller.is_some_and(|o| is_opp(o, ctrl))
                            })
                            && object
                                .cannot_be_targeted_by_opponent_spells_of_colors
                                .matches_any(&source.colors));
                window.is_some_and(|w| w.zoned_target_restricted(id, source, current))
                    || (object.zone == ObjectZone::Battlefield
                        && (restricted_by_static
                            || object.protected_from_source_with_teams(
                                &source.colors,
                                &source.card_types,
                                &source.creature_subtypes,
                                &source.supertypes,
                                source.mana_value.as_ref(),
                                source.is_creature,
                                source.controller,
                                seat_teams,
                            )
                            || object.keywords.iter().any(|kw| {
                                matches!(
                                    kw,
                                    KeywordAbility::ProtectionFrom(
                                        crate::characteristics::ProtectionFromQuality::Clause(
                                            clause
                                        )
                                    ) if Self::protection_clause_matches(
                                        clause,
                                        source,
                                        object.controller,
                                        Some(object),
                                        current,
                                        window,
                                    )
                                ) || matches!(
                                    kw,
                                    KeywordAbility::ProtectionFrom(
                                        crate::characteristics::ProtectionFromQuality::Dynamic(dq)
                                    ) if Self::dynamic_protection_matches(
                                        *dq,
                                        source,
                                        object.controller,
                                        Some(object),
                                        current,
                                        window,
                                    )
                                )
                            })
                            || (!hexproof_ignored
                                && source.controller.is_some_and(|ctrl| {
                                    object.controller.is_some_and(|owner| is_opp(owner, ctrl))
                                })
                                && object.hexproof_from_source(
                                    &source.colors,
                                    &source.card_types,
                                    &source.creature_subtypes,
                                    source.is_ability,
                                ))))
            }),
            TargetRef::Player(player) => {
                current
                    .player_protection_colors(player)
                    .any(|color| source.colors.contains(&color))
                    || current
                        .player_granted_keywords
                        .get(&player)
                        .into_iter()
                        .flatten()
                        .any(|kw| {
                            Self::player_keyword_protects_source(
                                *kw, player, None, source, current, window, true,
                            )
                        })
                    || current
                        .player_sourced_keywords
                        .get(&player)
                        .into_iter()
                        .flatten()
                        .any(|&(grant_id, kw)| {
                            Self::player_keyword_protects_source(
                                kw,
                                player,
                                current.get(grant_id),
                                source,
                                current,
                                window,
                                true,
                            )
                        })
                    || current.player_targeting_restrictions.iter().any(
                        |&(ctrl, rel, any_spell, any_activated_ability)| {
                            let player_matches = match rel {
                                crate::program::PlayerRelation::Controller => player == ctrl,
                                crate::program::PlayerRelation::Opponent => {
                                    window.map_or(player != ctrl, |w| {
                                        w.opponents_of(ctrl)
                                            .is_ok_and(|opps| opps.contains(&player))
                                    })
                                }
                                crate::program::PlayerRelation::OtherPlayer => player != ctrl,
                                crate::program::PlayerRelation::AnyParticipant => true,
                            };
                            player_matches
                                && ((any_spell && !source.is_ability)
                                    || (any_activated_ability && source.is_activated_ability))
                        },
                    )
            }
            TargetRef::Stack(_) => false,
        }
    }
    pub(super) fn spell_or_ability_source(
        &self,
        entry: &StackEntry,
        current: &EvaluatedCharacteristics,
    ) -> ProtectionSource {
        let mut out = match entry.kind() {
            StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                let is_activated = matches!(entry.kind(), StackKind::ActivatedAbility { .. });
                let mut s = current
                    .get(source.id())
                    .map(ProtectionSource::from)
                    .or_else(|| {
                        self.departed_damage_sources
                            .get(&source.id())
                            .map(|source| ProtectionSource {
                                colors: source.colors.clone(),
                                creature_subtypes: source.creature_subtypes.clone(),
                                card_types: BTreeSet::new(),
                                is_creature: source.was_creature,
                                controller: None,
                                is_ability: true,
                                is_activated_ability: is_activated,
                                is_aura: false,
                                ..Default::default()
                            })
                    })
                    .or_else(|| {
                        self.execution_bindings(entry.id())
                            .and_then(|binding| binding.trigger.as_ref())
                            .map(|trigger| {
                                self.waiting_protection_source(
                                    Some(&trigger.source),
                                    entry.controller(),
                                    current,
                                )
                            })
                    })
                    .or_else(|| {
                        source
                            .base_program(&self.programs)
                            .map(ProtectionSource::from)
                    })
                    .unwrap_or_default();
                s.is_ability = true;
                s.is_activated_ability = is_activated;
                s.is_spell = false;
                s
            }
            StackKind::CardSpell(_) | StackKind::SpellCopy { .. } => {
                let mut s = self
                    .window
                    .spell_object(entry)
                    .and_then(|id| current.get(id))
                    .map(ProtectionSource::from)
                    .or_else(|| match self.payloads.get(&entry.id()) {
                        Some(StackPayload::Instructions(payload)) => {
                            payload.copiable_traits.as_ref().map(ProtectionSource::from)
                        }
                        _ => None,
                    })
                    .unwrap_or_default();
                s.is_spell = true;
                s.is_permanent = false;
                s.is_ability = false;
                s
            }
            _ => ProtectionSource {
                colors: self.targeting_entry_colors(entry, current),
                ..Default::default()
            },
        };
        out.controller = Some(entry.controller());
        out
    }

    pub(super) fn waiting_protection_source(
        &self,
        source: Option<&SupportedAppearance>,
        controller: SeatId,
        current: &EvaluatedCharacteristics,
    ) -> ProtectionSource {
        let mut out = match source {
            Some(source) => current
                .get(source.object.id())
                .map(ProtectionSource::from)
                .or_else(|| {
                    self.departed_damage_sources
                        .get(&source.object.id())
                        .map(|source| ProtectionSource {
                            colors: source.colors.clone(),
                            creature_subtypes: source.creature_subtypes.clone(),
                            card_types: BTreeSet::new(),
                            is_creature: source.was_creature,
                            controller: None,
                            is_ability: true,
                            is_activated_ability: false,
                            is_aura: false,
                            object_id: Some(source.object.id()),
                            ..Default::default()
                        })
                })
                .unwrap_or_else(|| ProtectionSource {
                    colors: source.colors.clone(),
                    creature_subtypes: source.creature_subtypes.clone(),
                    card_types: source.types.clone(),
                    is_creature: source.types.contains(&CardType::Creature),
                    controller: source.object.controller(),
                    is_ability: true,
                    is_activated_ability: false,
                    is_aura: false,
                    object_id: Some(source.object.id()),
                    ..Default::default()
                }),
            None => ProtectionSource::default(),
        };
        // CR 603.3a / CR 702.11b: Hexproof and controller-sensitive targeting protections check
        // the controller of the triggered ability on the stack, not the current controller of its
        // source permanent (which may have changed before the trigger is put onto the stack).
        out.controller = Some(controller);
        out.is_ability = true;
        out.is_activated_ability = false;
        out.is_spell = false;
        out
    }

    pub(super) fn targeting_entry_colors(
        &self,
        entry: &StackEntry,
        current: &EvaluatedCharacteristics,
    ) -> BTreeSet<Color> {
        match entry.kind() {
            StackKind::DelayedCopy { .. } => match self.payloads.get(&entry.id()) {
                Some(StackPayload::Instructions(p)) => match &p.delayed_copy_action {
                    Some(
                        crate::occurrence::DelayedCopyAction::SpellTwice(_, colors)
                        | crate::occurrence::DelayedCopyAction::AbilityTwice(_, colors),
                    ) => colors.clone(),
                    _ => BTreeSet::new(),
                },
                _ => BTreeSet::new(),
            },
            StackKind::Speed | StackKind::Monarch | StackKind::Emblem { .. } => BTreeSet::new(),
            StackKind::SpellCopy { .. } => self
                .window
                .spell_object(entry)
                .and_then(|id| current.get(id))
                .map(|view| view.current_colors.clone())
                .or_else(|| self.stack_copy_colors(entry.id()).cloned())
                .unwrap_or_default(),
            StackKind::CardSpell(id) => current
                .get(*id)
                .map(|s| s.current_colors.clone())
                .unwrap_or_default(),
            StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                current
                    .get(source.id())
                    .map(|s| s.current_colors.clone())
                    .or_else(|| {
                        self.departed_damage_sources
                            .get(&source.id())
                            .map(|s| s.colors.clone())
                    })
                    .or_else(|| {
                        self.execution_bindings(entry.id())?
                            .trigger
                            .as_ref()
                            .map(|t| t.source.colors.clone())
                    })
                    .unwrap_or_else(|| self.printed_source_colors(source))
            }
        }
    }

    /// CR 303.4a / 702.5a / 702.16c: Whether `aura` (whether currently on the battlefield or a card
    /// in another zone such as hand, graveyard, library, or exile) could legally enchant `host_id`
    /// under `actor`'s control.
    pub(super) fn aura_can_enchant_object(
        &self,
        aura: &ObjectCharacteristics,
        host_id: ObjectId,
        actor: SeatId,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        if host_id == aura.object || aura.has_type(CardType::Battle) || aura.is_creature() {
            return false;
        }
        let Some(host_view) = evaluated.get(host_id) else {
            return false;
        };
        if host_view.zone != ObjectZone::Battlefield {
            return false;
        }
        let is_enchantment = aura.has_type(CardType::Enchantment)
            || self
                .copiable_program(aura.object)
                .is_some_and(|program| program.has_type(CardType::Enchantment));
        if !is_enchantment {
            return false;
        }
        let Some(crate::attachment::AttachmentKind::Aura(enchant)) = aura
            .attachment_kind
            .clone()
            .or_else(|| self.attachment_kind(aura.object))
        else {
            return false;
        };
        let host = TargetRef::Object(host_id);
        if !self.enchant_permits(*enchant, host, actor, evaluated) {
            return false;
        }
        if host_view
            .cannot_be_enchanted_by_other_auras
            .iter()
            .any(|&exempt_src| exempt_src != aura.object)
        {
            return false;
        }
        let exempt_from_protection = host_view
            .protection_exempt_attachments
            .contains(&aura.object);
        if !exempt_from_protection {
            let mut source = ProtectionSource::from(aura);
            source.controller = Some(actor);
            source.is_aura = true;
            source.is_permanent = true;
            source.is_spell = false;
            if self.protected_from_attachment(host, &source, evaluated) {
                return false;
            }
        }
        true
    }
}
