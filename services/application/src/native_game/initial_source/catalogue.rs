//! Preserve the exact decoded source records, without widening Registry membership.
use super::*;
use spellwake_content::InventoryCard;
use std::collections::BTreeMap;

pub(super) fn retain(
    cards: &[InventoryCard],
    registry: &Registry,
) -> Result<BTreeMap<OracleId, InventoryCard>, NativeInitialError> {
    // Coverage supplies candidates, not readiness. Only an actual Registry key
    // can be retained. Invalid/unbound catalogue IDs cannot resolve and remain
    // outside this selected scope; guarded constructors own selected-source truth.
    let expected: BTreeSet<_> = registry
        .coverage()
        .cards
        .iter()
        .filter_map(|row| row.oracle_id.as_ref())
        .filter_map(|raw| OracleId::try_from(raw.clone()).ok())
        .filter(|id| registry.resolve(id).is_some())
        .collect();
    if expected.is_empty() {
        return Err(NativeInitialError::Invalid);
    }
    let keys: BTreeMap<_, _> = expected.iter().map(|id| (id.as_str(), id)).collect();
    let mut retained = BTreeMap::new();
    for card in cards {
        let Some(id) = card.oracle_id.as_deref().and_then(|raw| keys.get(raw)) else {
            continue;
        };
        if retained.insert((*id).clone(), card.clone()).is_some() {
            return Err(NativeInitialError::Invalid);
        }
    }
    if !retained.keys().eq(expected.iter()) {
        return Err(NativeInitialError::Invalid);
    }
    Ok(retained)
}

pub(super) use spellwake_card_programs::card_name_vocabulary as card_names;

#[cfg(test)]
mod tests {
    use super::*;
    use spellwake_content::CatalogFace;
    use spellwake_engine::{
        effects::EffectError,
        toolbox::{PromptChoiceReply, ResolvedPromptDomain, validate_prompt_domain_reply},
    };
    use std::sync::Arc;

    #[test]
    fn prompt_checks_exact_public_face_names_before_either_resolution_path() {
        let face = |name: &str, ty: &str| CatalogFace {
            name: name.to_owned(),
            type_line: Some(ty.to_owned()),
            oracle_text: None,
            mana_cost: None,
            power: None,
            toughness: None,
            color_indicator: None,
        };
        let card = InventoryCard {
            name: "Study // Shore".into(),
            faces: vec![face("Study", "Sorcery"), face("Shore", "Land — Island")],
            oracle_id: None,
            scryfall_id: String::new(),
            layout: "modal_dfc".into(),
            legalities: BTreeMap::new(),
            eligible_formats: vec![],
            required_by_base_formats: false,
            program_evidence: "missing",
        };
        let token = InventoryCard {
            layout: "token".into(),
            faces: vec![face("Nameless Token", "Token Creature")],
            ..card.clone()
        };
        let creature = InventoryCard {
            layout: "normal".into(),
            faces: vec![face("Changeling", "Land Creature — Forest")],
            ..card.clone()
        };
        let vocabulary = Arc::new(card_names(&[card.clone(), token, card, creature]));
        use spellwake_engine::land::EntryTap;
        for (rule, expected) in [
            (EntryTap::ChooseCreatureCardName, vec!["Changeling"]),
            (
                EntryTap::ChooseCardName,
                vec!["Changeling", "Shore", "Study"],
            ),
            (EntryTap::ChooseNonlandCardName, vec!["Study"]),
        ] {
            let names = vocabulary.names_for_entry(rule).unwrap();
            assert_eq!(
                names
                    .options()
                    .iter()
                    .map(|name| name.as_str())
                    .collect::<Vec<_>>(),
                expected
            );
        }
        for nonland_only in [true, false] {
            let domain = ResolvedPromptDomain::CardName {
                nonland_only,
                vocabulary: Some(Arc::clone(&vocabulary)),
            };
            for (name, legal) in [
                ("Study", true),
                ("Shore", !nonland_only),
                ("Study // Shore", false),
                ("Studyy", false),
                ("Nameless Token", false),
                ("", false),
            ] {
                let reply = PromptChoiceReply::CardName(name.to_owned());
                let result = validate_prompt_domain_reply(&domain, &reply);
                if legal {
                    result.unwrap();
                } else {
                    assert!(
                        matches!(result, Err(EffectError::SelectionOutsideDomain)),
                        "{name}"
                    );
                }
            }
        }
    }
}
