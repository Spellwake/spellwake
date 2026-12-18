//! Display only exact materialized creation templates from an admitted source.
//! Keywords and abilities are projected separately by the live rules engine.
use super::*;
use crate::player_wire::PlayerCharacteristics;
use spellwake_engine::{
    characteristics::PrintedStat,
    program::{CardType, Instruction, Program, ProgramKind},
};
use std::collections::BTreeMap;

/// Index each admitted face once. Seeding the entire catalogue on every frame
/// containing a token can otherwise dominate view delivery.
#[derive(Default)]
pub(super) struct TokenIndex(BTreeMap<String, Vec<Program>>);

impl TokenIndex {
    pub(super) fn record(
        &mut self,
        program: &Program,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), NativeInitialError> {
        let spell = match &program.kind {
            ProgramKind::Spell(spell) => Some(&spell.body),
            ProgramKind::Permanent(_) => None,
        };
        let bodies = spell
            .into_iter()
            .chain(program.activated.iter().map(|a| &a.body))
            .chain(program.triggered.iter().map(|a| &a.body));
        for instruction in bodies.flat_map(|body| &body.instructions) {
            if let Instruction::CreateTokens { creations } = instruction {
                for creation in creations {
                    let token = creation
                        .definition
                        .materialize(vocabulary)
                        .map_err(RegistryError::TokenDefinition)?;
                    let name = token
                        .names
                        .iter()
                        .next()
                        .ok_or(NativeInitialError::Invalid)?
                        .as_str()
                        .to_owned();
                    let bucket = self.0.entry(name).or_default();
                    if !bucket.contains(&token) {
                        bucket.push(token);
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn contains(&self, definition: &Program) -> bool {
        definition
            .names
            .iter()
            .next()
            .and_then(|name| self.0.get(name.as_str()))
            .is_some_and(|candidates| candidates.contains(definition))
    }
}

impl NativeProgramSource {
    pub(super) fn token_description(
        &self,
        definition: &Program,
    ) -> Result<Option<PlayerCharacteristics>, NativeInitialError> {
        self.printed_index
            .tokens
            .contains(definition)
            .then(|| describe(definition, &self.vocabulary))
            .transpose()
    }
}

pub(super) fn describe(
    program: &Program,
    vocabulary: &CreatureTypeVocabulary,
) -> Result<PlayerCharacteristics, NativeInitialError> {
    describe_program(program, vocabulary, true)
}

/// Synthesize display characteristics for a verified physical card whose
/// displayed `Program` was dynamically transformed by a copy-exception effect
/// (e.g. `Superior Spider-Man`, `Sakashima`, `Spark Double`, `Lazav`).
pub(super) fn describe_copy_program(
    program: &Program,
    vocabulary: &CreatureTypeVocabulary,
) -> Result<PlayerCharacteristics, NativeInitialError> {
    describe_program(program, vocabulary, false)
}

fn describe_program(
    program: &Program,
    vocabulary: &CreatureTypeVocabulary,
    is_token: bool,
) -> Result<PlayerCharacteristics, NativeInitialError> {
    let name = program
        .names
        .iter()
        .next()
        .map(|n| n.as_str().to_owned())
        .or_else(|| is_token.then(|| "Token".to_owned()))
        .ok_or(NativeInitialError::Invalid)?;

    let mut type_words = Vec::new();
    if is_token {
        type_words.push("Token".to_owned());
    }
    for st in &program.supertypes {
        type_words.push(match st {
            spellwake_engine::program::Supertype::Basic => "Basic".to_owned(),
            spellwake_engine::program::Supertype::Legendary => "Legendary".to_owned(),
            spellwake_engine::program::Supertype::Ongoing => "Ongoing".to_owned(),
            spellwake_engine::program::Supertype::Snow => "Snow".to_owned(),
            spellwake_engine::program::Supertype::World => "World".to_owned(),
            spellwake_engine::program::Supertype::Elite => "Elite".to_owned(),
            spellwake_engine::program::Supertype::Host => "Host".to_owned(),
            spellwake_engine::program::Supertype::Poly => "Poly".to_owned(),
        });
    }
    for ct in &program.card_types {
        type_words.push(match ct {
            CardType::Artifact => "Artifact".to_owned(),
            CardType::Battle => "Battle".to_owned(),
            CardType::Creature => "Creature".to_owned(),
            CardType::Enchantment => "Enchantment".to_owned(),
            CardType::Instant => "Instant".to_owned(),
            CardType::Kindred => "Kindred".to_owned(),
            CardType::Land => "Land".to_owned(),
            CardType::Planeswalker => "Planeswalker".to_owned(),
            CardType::Sorcery => "Sorcery".to_owned(),
            CardType::Stickers => "Stickers".to_owned(),
            CardType::Emblem => "Emblem".to_owned(),
            CardType::Plane => "Plane".to_owned(),
            CardType::Phenomenon => "Phenomenon".to_owned(),
            CardType::Scheme => "Scheme".to_owned(),
            CardType::Conspiracy => "Conspiracy".to_owned(),
            CardType::Dungeon => "Dungeon".to_owned(),
            CardType::HelperCard => "Card".to_owned(),
            CardType::Boss => "Boss".to_owned(),
            CardType::Event => "Event".to_owned(),
        });
    }

    let mut subtypes = Vec::new();
    for id in &program.creature_subtypes {
        subtypes.push(
            vocabulary
                .label(*id)
                .ok_or(NativeInitialError::Invalid)?
                .to_owned(),
        );
    }
    for art_sub in &program.artifact_subtypes {
        subtypes.push(art_sub.wire_label().to_owned());
    }
    for ench_sub in &program.enchantment_subtypes {
        subtypes.push(ench_sub.wire_label().to_owned());
    }
    let type_line = if subtypes.is_empty() {
        type_words.join(" ")
    } else {
        format!("{} \u{2014} {}", type_words.join(" "), subtypes.join(" "))
    };

    let (printed_power, printed_toughness) = match &program.kind {
        ProgramKind::Permanent(permanent) => match permanent.printed_pt.as_ref() {
            Some(stats) => {
                let p = match &stats.power {
                    PrintedStat::Number(n) => Some(String::from(n.clone())),
                    _ => Some("*".to_owned()),
                };
                let t = match &stats.toughness {
                    PrintedStat::Number(n) => Some(String::from(n.clone())),
                    _ => Some("*".to_owned()),
                };
                (p, t)
            }
            None => (None, None),
        },
        _ if is_token => return Err(NativeInitialError::Invalid),
        _ => (None, None),
    };

    // Effective keywords/abilities are projected separately via `publicProperties` and `abilities`.
    let rules_text = String::new();

    let result = PlayerCharacteristics {
        name,
        type_line,
        rules_text,
        mana_cost: None,
        printed_power,
        printed_toughness,
        printed_loyalty: if program.loyalty_is_x {
            Some("X".to_owned())
        } else {
            program.printed_loyalty.clone().map(String::from)
        },
        printed_defense: program.printed_defense.clone().map(String::from),
    };
    if !result.valid() {
        return Err(NativeInitialError::Invalid);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spellwake_engine::{
        mana::{
            ManaAbility, ManaAbilityId, ManaCost, ManaOutput, ManaOutputModifier, ManaSacrificeCost,
        },
        program::{ArtifactSubtype, BodyTarget, ExecutableBody},
        token::{TokenCreation, TokenDefinition, TokenName, TokenSubtype},
    };

    #[test]
    fn treasure_with_a_mana_ability_is_an_exact_displayable_template() {
        let vocabulary =
            CreatureTypeVocabulary::new("test".into(), [7; 32], vec!["Elf".into()]).unwrap();
        let mut artifact = Program::artifact(None, vec![]);
        artifact.artifact_subtypes.insert(ArtifactSubtype::Treasure);
        artifact.mana.push(ManaAbility {
            id: ManaAbilityId(1),
            output: ManaOutput::ChooseColor {
                amount: 1.into(),
                colors: ManaOutput::all_colors(),
            }
            .with_modifier(ManaOutputModifier::Sacrifice(ManaSacrificeCost::Source {
                tap: true,
            })),
        });
        let definition = TokenDefinition::new(
            artifact,
            TokenName::Default {
                ordered_subtypes: vec![TokenSubtype::Artifact(ArtifactSubtype::Treasure)],
            },
            &vocabulary,
        )
        .unwrap();
        let mut token = definition.materialize(&vocabulary).unwrap();
        let spell = Program::sorcery(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::CreateTokens {
                    creations: vec![TokenCreation::one(definition)],
                }],
            ),
        );
        let mut index = TokenIndex::default();
        index.record(&spell, &vocabulary).unwrap();
        assert!(index.contains(&token));
        let display = describe(&token, &vocabulary).unwrap();
        assert_eq!(display.type_line, "Token Artifact — Treasure");
        assert!(display.printed_power.is_none() && display.printed_toughness.is_none());
        token.mana.clear();
        assert!(!index.contains(&token));
    }
}
