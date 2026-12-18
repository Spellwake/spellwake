//! Saved printed descriptions matched to the exact guarded copiable definition.
use super::*;
use crate::player_wire::PlayerCharacteristics;
use spellwake_content::InventoryCard;
use spellwake_engine::program::Program;
use std::collections::BTreeMap;

/// Exact-equality prefilter index over the immutable retained catalogue.
///
/// Maps each bound program face's leading name (`program.names.iter().next()`)
/// to candidate `OracleId`s. Because `Program` equality requires identical
/// `names`, any matching definition is guaranteed to appear in the bucket, while
/// `printed_card` still enforces exact `Program == Program` equality.
pub(super) struct PrintedCardIndex {
    pub(super) tokens: token_display::TokenIndex,
    missing_binding: bool,
    has_unsupported_placement: bool,
    by_name: BTreeMap<Option<String>, Vec<OracleId>>,
}

impl PrintedCardIndex {
    pub(super) fn build(
        catalogue: &BTreeMap<OracleId, InventoryCard>,
        registry: &Registry,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<Self, NativeInitialError> {
        let mut tokens = token_display::TokenIndex::default();
        let mut missing_binding = false;
        let mut has_unsupported_placement = false;
        let mut by_name: BTreeMap<Option<String>, Vec<OracleId>> = BTreeMap::new();
        let mut record = |program: &Program, oracle: &OracleId| -> Result<(), NativeInitialError> {
            tokens.record(program, vocabulary)?;
            let key = program
                .names
                .iter()
                .next()
                .map(|name| name.as_str().to_owned());
            let bucket = by_name.entry(key).or_default();
            if bucket.last() != Some(oracle) {
                bucket.push(oracle.clone());
            }
            Ok(())
        };
        for (oracle, card) in catalogue {
            // The dynamic catalogue can contain a token with the same name
            // and rules program as a deck card (e.g. Mutavault). A token
            // printing cannot supply a physical card's printed face. Token
            // descriptions are resolved from creation templates separately.
            if card.layout == "token" {
                continue;
            }
            let Some(bound) = registry.resolve(oracle) else {
                missing_binding = true;
                continue;
            };
            if bound.scope() == spellwake_card_programs::Scope::SeededVanillaBattlefieldOnly {
                has_unsupported_placement = true;
            }
            let root = bound.program();
            record(root, oracle)?;
            if let Some(proto) = root.prototype.as_deref() {
                record(proto, oracle)?;
            }
            if let Some(split) = root.split.as_ref() {
                record(&split.left, oracle)?;
                record(&split.right, oracle)?;
                for extra in &split.extra_faces {
                    record(extra, oracle)?;
                }
            }
            if let Some(back) = root.back_face() {
                record(back, oracle)?;
            }
            if let Some(adventure) = root.adventure.as_deref() {
                record(adventure, oracle)?;
            }
            if let Some(prepare) = root.prepare_spell.as_deref() {
                record(prepare, oracle)?;
            }
        }
        Ok(Self {
            tokens,
            missing_binding,
            has_unsupported_placement,
            by_name,
        })
    }
}

/// A single immutable rules description, without a selected application printing.
/// This is neither effective characteristics nor permission to expose a card.
pub struct NativePrintedCard<'a> {
    oracle: &'a OracleId,
    characteristics: PlayerCharacteristics,
}
impl NativePrintedCard<'_> {
    /// Guarded rules identity, never an internal definition or printing row ID.
    pub fn oracle_id(&self) -> &OracleId {
        self.oracle
    }
    /// Exact saved single-face text. Numeric strings are printed descriptions only.
    pub fn characteristics(&self) -> &PlayerCharacteristics {
        &self.characteristics
    }
}

pub(super) fn split_characteristics_pub(
    card: &InventoryCard,
) -> Result<PlayerCharacteristics, NativeInitialError> {
    split_characteristics(card)
}

pub(super) fn face_characteristics_pub(
    face: &spellwake_content::CatalogFace,
    loyalty: Option<&spellwake_contracts::RulesInteger>,
    loyalty_is_x: bool,
    allow_missing_loyalty: bool,
    defense: Option<&spellwake_contracts::RulesInteger>,
) -> Result<PlayerCharacteristics, NativeInitialError> {
    face_characteristics_with_flags(face, loyalty, loyalty_is_x, allow_missing_loyalty, defense)
}

fn single_printed_face(
    card: &InventoryCard,
) -> Result<&spellwake_content::CatalogFace, NativeInitialError> {
    let [face] = card.faces.as_slice() else {
        return Err(NativeInitialError::Invalid);
    };
    if card.name != face.name {
        return Err(NativeInitialError::Invalid);
    }
    Ok(face)
}

fn characteristics(card: &InventoryCard) -> Result<PlayerCharacteristics, NativeInitialError> {
    // Library search describes every inspected card, including ineligible ones.
    // These ordinary single-face layouts use the same printed fields as normal
    // cards. Never take this path for an incomplete multi-face definition.
    if !matches!(
        card.layout.as_str(),
        "normal"
            | "saga"
            | "class"
            | "case"
            | "mutate"
            | "prototype"
            | "leveler"
            | "planar"
            | "scheme"
    ) {
        return Err(NativeInitialError::Invalid);
    }
    face_characteristics(single_printed_face(card)?, None, None)
}
fn split_characteristics(
    card: &InventoryCard,
) -> Result<PlayerCharacteristics, NativeInitialError> {
    if card.faces.len() < 2 {
        return Err(NativeInitialError::Invalid);
    }
    let faces = card
        .faces
        .iter()
        .map(|face| face_characteristics(face, None, None))
        .collect::<Result<Vec<_>, _>>()?;
    let mut result = faces[0].clone();
    result.name = card.name.clone();
    result.type_line = faces
        .iter()
        .map(|face| face.type_line.as_str())
        .collect::<Vec<_>>()
        .join(" // ");
    result.rules_text = faces
        .iter()
        .map(|face| face.rules_text.as_str())
        .collect::<Vec<_>>()
        .join("\n//\n");
    result.mana_cost = faces
        .iter()
        .map(|face| face.mana_cost.as_deref())
        .collect::<Option<Vec<_>>>()
        .map(|costs| costs.join(" // "));
    result
        .valid()
        .then_some(result)
        .ok_or(NativeInitialError::Invalid)
}
fn face_characteristics(
    face: &spellwake_content::CatalogFace,
    loyalty: Option<&spellwake_contracts::RulesInteger>,
    defense: Option<&spellwake_contracts::RulesInteger>,
) -> Result<PlayerCharacteristics, NativeInitialError> {
    face_characteristics_with_flags(face, loyalty, false, false, defense)
}

fn face_characteristics_with_flags(
    face: &spellwake_content::CatalogFace,
    loyalty: Option<&spellwake_contracts::RulesInteger>,
    loyalty_is_x: bool,
    allow_missing_loyalty: bool,
    defense: Option<&spellwake_contracts::RulesInteger>,
) -> Result<PlayerCharacteristics, NativeInitialError> {
    let printed_loyalty = if loyalty_is_x {
        Some("X".to_owned())
    } else {
        loyalty.cloned().map(String::from)
    };
    let result = PlayerCharacteristics {
        name: face.name.clone(),
        type_line: face.type_line.clone().ok_or(NativeInitialError::Invalid)?,
        // Missing source text means no printed rules text, as in basic lands.
        rules_text: face.oracle_text.clone().unwrap_or_default(),
        mana_cost: face.mana_cost.clone(),
        printed_power: face.power.clone(),
        printed_toughness: face.toughness.clone(),
        printed_loyalty,
        printed_defense: defense.cloned().map(String::from),
    };
    if !result.valid()
        || (result
            .type_line
            .split_whitespace()
            .any(|word| word == "Planeswalker")
            && result.printed_loyalty.is_none()
            && !allow_missing_loyalty)
    {
        return Err(NativeInitialError::Invalid);
    }
    Ok(result)
}

impl NativeProgramSource {
    /// Join an actual copiable Program to its exact saved guarded source record.
    /// Use the native copiable definition before later text/type/ability changes;
    /// an arbitrary name match, current catalogue or serialized Debug is not used.
    ///
    /// The result supplies no visibility decision, selected printing, application
    /// definition ID, ability label, token description or complete-card qualification.
    /// No matching guarded definition returns None rather than invented metadata.
    ///
    /// # Errors
    /// Rejects ambiguous definitions, an inconsistent retained Oracle, unsupported
    /// face/loyalty metadata or public text bounds. Preserves registry seed errors.
    pub fn printed_card(
        &self,
        program: &Program,
    ) -> Result<Option<NativePrintedCard<'_>>, NativeInitialError> {
        if self.printed_index.missing_binding {
            return Err(RegistryError::MissingBinding.into());
        }
        if self.printed_index.has_unsupported_placement {
            return Err(RegistryError::UnsupportedPlacement.into());
        }
        let key = program
            .names
            .iter()
            .next()
            .map(|name| name.as_str().to_owned());
        let Some(candidates) = self.printed_index.by_name.get(&key) else {
            return Ok(None);
        };
        let mut primary: Option<NativePrintedCard<'_>> = None;
        let mut secondary: Option<NativePrintedCard<'_>> = None;
        for oracle in candidates {
            let Some((oracle, card)) = self.catalogue.get_key_value(oracle) else {
                continue;
            };
            let bound = self
                .registry
                .resolve(oracle)
                .ok_or(RegistryError::MissingBinding)?;
            if bound.scope() == spellwake_card_programs::Scope::SeededVanillaBattlefieldOnly {
                return Err(RegistryError::UnsupportedPlacement.into());
            }
            let _ = self.meld_results.get(oracle);
            let (is_primary, face) = if bound.program() == program
                || bound.program().prototype.as_deref() == Some(program)
            {
                let face = if program.split.is_some() {
                    split_characteristics(card)?
                } else if card.layout == "meld" {
                    // A meld part is a separate physical card. The guarded program
                    // may have no partner binding, but its own printed face is
                    // still needed when inspecting a library (Hanweir Battlements).
                    face_characteristics_with_flags(
                        single_printed_face(card)?,
                        program.printed_loyalty.as_ref(),
                        program.loyalty_is_x,
                        false,
                        program.printed_defense.as_ref(),
                    )?
                } else if program.back_face().is_some()
                    || program.adventure.is_some()
                    || program.prepare_spell.is_some()
                {
                    let [front, _] = card.faces.as_slice() else {
                        return Err(NativeInitialError::Invalid);
                    };
                    face_characteristics_with_flags(
                        front,
                        program.printed_loyalty.as_ref(),
                        program.loyalty_is_x,
                        false,
                        program.printed_defense.as_ref(),
                    )?
                } else if program.has_type(spellwake_engine::program::CardType::Planeswalker)
                    || program.printed_defense.is_some()
                {
                    let [face] = card.faces.as_slice() else {
                        return Err(NativeInitialError::Invalid);
                    };
                    face_characteristics_with_flags(
                        face,
                        program.printed_loyalty.as_ref(),
                        program.loyalty_is_x,
                        false,
                        program.printed_defense.as_ref(),
                    )?
                } else {
                    characteristics(card)?
                };
                (true, face)
            } else if let Some(split) = bound.program().split.as_ref()
                && let Some(face_idx) = if split.left == *program {
                    Some(0)
                } else if split.right == *program {
                    Some(1)
                } else {
                    split
                        .extra_faces
                        .iter()
                        .position(|extra| extra == program)
                        .map(|idx| idx + 2)
                }
            {
                let face = card
                    .faces
                    .get(face_idx)
                    .ok_or(NativeInitialError::Invalid)?;
                (false, face_characteristics(face, None, None)?)
            } else if bound.program().back_face() == Some(program)
                || bound.program().adventure.as_deref() == Some(program)
                || bound.program().prepare_spell.as_deref() == Some(program)
            {
                let [_, back] = card.faces.as_slice() else {
                    return Err(NativeInitialError::Invalid);
                };
                let is_transform_back = bound.program().transform_back.as_deref() == Some(program);
                (
                    false,
                    face_characteristics_with_flags(
                        back,
                        program.printed_loyalty.as_ref(),
                        program.loyalty_is_x,
                        is_transform_back,
                        program.printed_defense.as_ref(),
                    )?,
                )
            } else {
                continue;
            };
            if card.oracle_id.as_deref() != Some(oracle.as_str()) {
                return Err(NativeInitialError::Invalid);
            }
            if is_primary {
                if primary.is_some() {
                    return Err(NativeInitialError::Invalid);
                }
                primary = Some(NativePrintedCard {
                    oracle,
                    characteristics: face,
                });
            } else if let Some(existing) = &secondary {
                // Distinct multi-face cards may share an identical sub-face (such as a
                // prepared spell) only when their printed characteristics match exactly.
                if existing.characteristics != face {
                    return Err(NativeInitialError::Invalid);
                }
            } else {
                secondary = Some(NativePrintedCard {
                    oracle,
                    characteristics: face,
                });
            }
        }
        Ok(primary.or(secondary))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spellwake_content::CatalogFace;
    use std::collections::BTreeMap;

    fn card() -> InventoryCard {
        InventoryCard {
            scryfall_id: Uuid::from_u128(1).to_string(),
            oracle_id: Some(Uuid::from_u128(2).to_string()),
            name: "Explicit text-boundary fixture".into(),
            layout: "normal".into(),
            faces: vec![CatalogFace {
                name: "Explicit text-boundary fixture".into(),
                type_line: Some("Basic Land".into()),
                oracle_text: None,
                mana_cost: None,
                power: None,
                toughness: None,
                color_indicator: None,
            }],
            legalities: BTreeMap::new(),
            eligible_formats: vec![],
            required_by_base_formats: false,
            program_evidence: "synthetic text validation only",
        }
    }
    #[test]
    fn printed_descriptions_preserve_source_text_and_enforce_existing_public_bounds() {
        let mut source = card();
        let plain = characteristics(&source).unwrap();
        assert!(plain.rules_text.is_empty());
        assert!(plain.mana_cost.is_none());
        assert!(plain.printed_loyalty.is_none());
        source.faces[0].oracle_text = Some("Exact\nprinted {U} text".into());
        source.faces[0].power = Some("*".into());
        let described = characteristics(&source).unwrap();
        assert_eq!(described.rules_text, "Exact\nprinted {U} text");
        assert_eq!(described.printed_power.as_deref(), Some("*"));
        source.faces[0].oracle_text = Some("x".repeat(8193));
        assert!(characteristics(&source).is_err());
        source.faces[0].oracle_text = Some("private\0invalid".into());
        assert!(characteristics(&source).is_err());
    }
    #[test]
    fn library_search_can_describe_supported_single_face_layouts() {
        let mut source = card();
        source.name = "Urza's Saga".into();
        source.faces[0].name.clone_from(&source.name);
        source.faces[0].type_line = Some("Enchantment Land — Urza’s Saga".into());
        let expected = characteristics(&source).unwrap();
        for layout in [
            "saga",
            "class",
            "case",
            "mutate",
            "prototype",
            "leveler",
            "planar",
        ] {
            source.layout = layout.into();
            assert!(characteristics(&source).unwrap() == expected, "{layout}");
        }
        source.faces.push(source.faces[0].clone());
        assert!(characteristics(&source).is_err());
    }
    #[test]
    fn a_meld_part_uses_its_own_printed_face_without_a_partner() {
        let mut source = card();
        source.layout = "meld".into();
        source.name = "Hanweir Battlements".into();
        source.faces[0].name.clone_from(&source.name);
        source.faces[0].type_line = Some("Land".into());
        let face = single_printed_face(&source).unwrap();
        assert_eq!(
            face_characteristics(face, None, None).unwrap().name,
            source.name
        );
        source.faces[0].name = "Hanweir, the Writhing Township".into();
        assert!(single_printed_face(&source).is_err());
        source.faces.push(source.faces[0].clone());
        assert!(single_printed_face(&source).is_err());
    }
    #[test]
    #[ignore = "requires explicit dynamic catalogue and vocabulary inputs"]
    fn library_search_resolves_guarded_printed_cards_including_ineligible_lands() {
        let source = super::super::tests::source(NativeProgramPool::DynamicCatalog);
        for name in [
            "Flooded Strand",
            "Island",
            "Urza's Saga",
            "Hanweir Battlements",
            "Mutavault",
            "Llanowar Elves",
        ] {
            let (oracle, card) = source
                .catalogue
                .iter()
                .find(|(_, card)| card.name == name && card.layout != "token")
                .unwrap_or_else(|| panic!("missing guarded card {name}"));
            let bound = source.registry.resolve(oracle).unwrap();
            let printed = source.printed_card(bound.program()).unwrap().unwrap();
            assert_eq!(printed.oracle_id(), oracle);
            assert_eq!(printed.characteristics().name, name);
            assert_eq!(
                Some(printed.characteristics().type_line.as_str()),
                card.faces[0].type_line.as_deref()
            );
        }
    }
    #[test]
    fn incomplete_faces_names_and_layouts_do_not_produce_guessed_descriptions() {
        let mut source = card();
        source.faces[0].type_line = None;
        assert!(characteristics(&source).is_err());
        source = card();
        source.faces[0].name = "Another face".into();
        assert!(characteristics(&source).is_err());
        source = card();
        source.layout = "transform".into();
        assert!(characteristics(&source).is_err());
        source = card();
        source.faces.clear();
        assert!(characteristics(&source).is_err());
    }
    #[test]
    fn three_way_split_characteristics_join_all_faces() {
        let mut source = card();
        source.name = "Who // What // When".into();
        source.layout = "split".into();
        source.faces = vec![
            CatalogFace {
                name: "Who".into(),
                type_line: Some("Instant".into()),
                oracle_text: Some("Target player gains X life.".into()),
                mana_cost: Some("{X}{W}".into()),
                power: None,
                toughness: None,
                color_indicator: None,
            },
            CatalogFace {
                name: "What".into(),
                type_line: Some("Instant".into()),
                oracle_text: Some("Destroy target artifact.".into()),
                mana_cost: Some("{2}{R}".into()),
                power: None,
                toughness: None,
                color_indicator: None,
            },
            CatalogFace {
                name: "When".into(),
                type_line: Some("Instant".into()),
                oracle_text: Some("Counter target creature spell.".into()),
                mana_cost: Some("{2}{U}".into()),
                power: None,
                toughness: None,
                color_indicator: None,
            },
        ];
        let split = split_characteristics(&source).unwrap();
        assert_eq!(split.name, "Who // What // When");
        assert_eq!(split.type_line, "Instant // Instant // Instant");
        assert_eq!(
            split.mana_cost.as_deref(),
            Some("{X}{W} // {2}{R} // {2}{U}")
        );
        assert_eq!(
            split.rules_text,
            "Target player gains X life.\n//\nDestroy target artifact.\n//\nCounter target creature spell."
        );
    }
}
