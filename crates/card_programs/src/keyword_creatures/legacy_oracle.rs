//! Source binding for the original card compilers. Each compiler that can
//! reorder or split a paragraph records its definitions directly at emission.
use super::{CatalogFace, CreatureTypeVocabulary, Program, oracle_paragraphs};
use spellwake_engine::characteristics::PrintedAbilityKind as Id;
use spellwake_oracle_compiler::{
    FaceInput,
    v2::{compile_face_v2, ir::Ability},
};
use std::sync::Arc;

/// Legacy land templates validate a fixed sequence of mana paragraphs,
/// sometimes separated by an ordinary activation or an entry instruction.
pub(super) fn mana_lines(
    mut program: Program,
    lines: impl Iterator<Item = impl AsRef<str>>,
) -> Program {
    let texts = Arc::make_mut(&mut program.activation_tables.oracle_text);
    for (a, line) in program.mana.iter().zip(lines) {
        texts.insert(Id::Mana(a.id), line.as_ref().into());
    }
    program
}

pub(super) fn bind(program: &mut Program, face: &CatalogFace, vocab: &CreatureTypeVocabulary) {
    let Some(raw) = face.oracle_text.as_deref() else {
        return;
    };
    let ids = program
        .mana
        .iter()
        .map(|a| Id::Mana(a.id))
        .chain(program.activated.iter().map(|a| Id::Activated(a.id)))
        .chain(program.triggered.iter().map(|a| Id::Triggered(a.id)))
        .chain(
            program
                .continuous
                .as_deref()
                .into_iter()
                .chain(&program.additional_battlefield_abilities)
                .map(|a| Id::Continuous(a.id())),
        );
    let missing: Vec<_> = ids
        .filter(|id| !program.activation_tables.oracle_text.contains_key(id))
        .collect();
    if missing.is_empty() || raw.trim().is_empty() {
        return;
    }
    let paragraphs = oracle_paragraphs(raw);
    let texts = Arc::make_mut(&mut program.activation_tables.oracle_text);
    if let [paragraph] = paragraphs.as_slice() {
        for id in missing {
            texts.insert(id, (*paragraph).into());
        }
        return;
    }

    // Use the actual parser and its original ranges for legacy singleton
    // productions. A modal ability is one production even with many bullets.
    let parsed = compile_face_v2(
        FaceInput {
            name: &face.name,
            type_line: face.type_line.as_deref().unwrap_or_default(),
            oracle_text: raw,
        },
        &crate::v2_lowering::ctx::cached_oracle_vocab(vocab),
    );
    if !parsed.is_ok() {
        return;
    }
    let mut activated = Vec::new();
    let mut triggered = Vec::new();
    for (a, text) in parsed.abilities.iter().zip(&parsed.ability_text) {
        match a {
            Ability::Activated { .. } | Ability::Loyalty { .. } => activated.push(text),
            Ability::Triggered { .. } | Ability::SagaChapter { .. } => triggered.push(text),
            _ => {}
        }
    }
    // A reduced subcompiler may already have bound one of these paragraphs.
    activated.retain(|line| !texts.values().any(|t| t.as_ref() == line.as_str()));
    triggered.retain(|line| !texts.values().any(|t| t.as_ref() == line.as_str()));
    let actions = missing
        .iter()
        .filter(|id| matches!(id, Id::Mana(_) | Id::Activated(_)))
        .count();
    let triggers = missing
        .iter()
        .filter(|id| matches!(id, Id::Triggered(_)))
        .count();
    let statics = missing
        .iter()
        .filter(|id| matches!(id, Id::Continuous(_)))
        .count();
    for id in missing {
        let line = match id {
            Id::Mana(_) | Id::Activated(_) if actions == 1 && activated.len() == 1 => {
                Some(activated[0])
            }
            Id::Activated(_)
                if actions == 1 && activated.is_empty() && parsed.keyword_text.len() == 1 =>
            {
                parsed.keyword_text.first()
            }
            Id::Triggered(_) if triggers == 1 && triggered.len() == 1 => Some(triggered[0]),
            Id::Continuous(_) if statics == 1 && parsed.static_text.len() == 1 => {
                parsed.static_text.first()
            }
            _ => None,
        };
        if let Some(text) = line {
            texts.insert(id, text.as_str().into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{InventoryCard, Profile, paid_color_mana::compile};
    use super::*;
    use crate::v2_lowering::compile_v2_with_reason;
    use spellwake_engine::mana::ManaAbilityId;
    use std::collections::BTreeMap;

    fn test_vocab() -> CreatureTypeVocabulary {
        CreatureTypeVocabulary::new("wording".into(), [0; 32], vec!["Elf".into()]).unwrap()
    }
    fn artifact(name: &str, text: &str) -> InventoryCard {
        InventoryCard {
            scryfall_id: String::new(),
            oracle_id: None,
            name: name.into(),
            layout: "normal".into(),
            legalities: BTreeMap::new(),
            eligible_formats: Vec::new(),
            required_by_base_formats: true,
            program_evidence: "test",
            faces: vec![CatalogFace {
                name: name.into(),
                type_line: Some("Artifact".into()),
                oracle_text: Some(text.into()),
                mana_cost: Some("{2}".into()),
                power: None,
                toughness: None,
                color_indicator: None,
            }],
        }
    }

    #[test]
    fn ability_wording_follows_ids_across_kinds_and_identical_costs() {
        let lines = [
            "{T}: Add {G}.",
            "{1}: Draw a card.",
            "{1}: You gain 1 life.",
            "When this artifact enters, draw a card.",
        ];
        let card = artifact("Archive", &lines.join("\n"));
        let p = compile_v2_with_reason(&card, &test_vocab()).expect("archive");
        let texts = &p.activation_tables.oracle_text;
        assert_eq!(&*texts[&Id::Mana(p.mana[0].id)], lines[0]);
        assert_eq!(&*texts[&Id::Activated(p.activated[0].id)], lines[1]);
        assert_eq!(&*texts[&Id::Activated(p.activated[1].id)], lines[2]);
        assert_eq!(&*texts[&Id::Triggered(p.triggered[0].id)], lines[3]);
    }

    #[test]
    fn ability_wording_preserves_multiline_choices_and_reminder_text() {
        let text = "{1}, {T}: Choose one —\n• Draw a card.\n• You gain 1 life.";
        let card = artifact(
            "Lens",
            &format!("(A reminder\nacross lines.)\n{text}\n{{T}}: Add {{U}}. (Blue.)"),
        );
        let p = compile_v2_with_reason(&card, &test_vocab()).expect("modal ability");
        let texts = &p.activation_tables.oracle_text;
        assert_eq!(&*texts[&Id::Activated(p.activated[0].id)], text);
        assert_eq!(&*texts[&Id::Mana(p.mana[0].id)], "{T}: Add {U}. (Blue.)");
    }

    #[test]
    fn ability_wording_tracks_prismatic_lens_even_if_printed_order_changes() {
        let fixed = "{T}: Add {C}.";
        let paid = "{1}, {T}: Add one mana of any color.";
        let mut card = artifact("Prismatic Lens", "");
        let vocab = test_vocab();
        for lines in [[fixed, paid], [paid, fixed]] {
            card.faces[0].oracle_text = Some(lines.join("\n"));
            let p = compile(&card, &vocab, Profile::Current).unwrap();
            assert_eq!(
                &*p.activation_tables.oracle_text[&Id::Mana(ManaAbilityId(0))],
                fixed
            );
            assert_eq!(
                &*p.activation_tables.oracle_text[&Id::Mana(ManaAbilityId(1))],
                paid
            );
        }
    }

    #[test]
    fn ability_wording_uses_live_compiler_for_elves() {
        let mut card = artifact("Llanowar Elves", "{T}: Add {G}.");
        card.faces[0].type_line = Some("Creature — Elf".into());
        card.faces[0].mana_cost = Some("{G}".into());
        card.faces[0].power = Some("1".into());
        card.faces[0].toughness = Some("1".into());
        let p = super::super::compile(&card, &test_vocab(), Profile::Current).unwrap();
        assert_eq!(
            &*p.activation_tables.oracle_text[&Id::Mana(p.mana[0].id)],
            "{T}: Add {G}."
        );
    }
}
