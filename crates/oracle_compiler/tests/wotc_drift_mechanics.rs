//! Tests for general `*cycling`, `Double team`, `Intensity`, and `Specialize` compiler primitives.

use spellwake_oracle_compiler::ast::{CardTypeMask, SupertypeMask};
use spellwake_oracle_compiler::v2::compile_card_v2;
use spellwake_oracle_compiler::v2::ir::{
    Ability, CompiledFaceV2, Effect, IntensityOp, KeywordKind, KeywordParam, SubjectRef, ValueExpr,
};
use spellwake_oracle_compiler::{CardInput, FaceInput, Vocabulary};

fn test_vocab() -> Vocabulary {
    Vocabulary::from_creature_members(&[
        "Halfling".to_string(),
        "Sliver".to_string(),
        "Wizard".to_string(),
        "Goblin".to_string(),
    ])
}

fn compile_oracle(name: &str, type_line: &str, oracle_text: &str) -> CompiledFaceV2 {
    let vocab = test_vocab();
    let card = compile_card_v2(
        &CardInput {
            oracle_id: "00000000-0000-0000-0000-000000000001",
            name,
            layout: "normal",
            faces: vec![FaceInput {
                name,
                type_line,
                oracle_text,
            }],
        },
        &vocab,
    );
    let face = card.faces.into_iter().next().expect("primary face");
    assert!(
        face.errors.is_empty(),
        "unexpected parse errors for `{name}`: {:?}",
        face.errors
    );
    face
}

#[test]
fn parses_general_typecycling_variants_losslessly() {
    // Subtype cycling: Halflingcycling {2}
    let halfling = compile_oracle("Shire Scout", "Creature — Halfling", "Halflingcycling {2}");
    assert!(halfling.keywords.iter().any(|spec| {
        spec.kind == KeywordKind::Typecycling
            && matches!(
                spec.param.as_ref(),
                Some(KeywordParam::FilterAndCost(flt, _))
                    if flt.subtypes == vec!["Halfling".to_string()]
            )
    }));

    // Keyword-filter cycling: Affinitycycling {2}
    let affinity = compile_oracle(
        "Affinity Seeker",
        "Artifact Creature — Construct",
        "Affinitycycling {2}",
    );
    assert!(affinity.keywords.iter().any(|spec| {
        spec.kind == KeywordKind::Typecycling
            && matches!(
                spec.param.as_ref(),
                Some(KeywordParam::FilterAndCost(flt, _))
                    if flt.required_keywords == vec![KeywordKind::Affinity]
            )
    }));

    // Supertype cycling: Legendarycycling {2}
    let legendary = compile_oracle("Legend Seeker", "Creature — Human", "Legendarycycling {2}");
    assert!(legendary.keywords.iter().any(|spec| {
        spec.kind == KeywordKind::Typecycling
            && matches!(
                spec.param.as_ref(),
                Some(KeywordParam::FilterAndCost(flt, _))
                    if flt.required_supertypes == SupertypeMask::LEGENDARY
            )
    }));

    // Multi-word compound typecycling: Artifact landcycling {2}
    let art_land = compile_oracle(
        "Mirrodin Guide",
        "Artifact Creature — Golem",
        "Artifact landcycling {2}",
    );
    assert!(art_land.keywords.iter().any(|spec| {
        spec.kind == KeywordKind::Typecycling
            && matches!(
                spec.param.as_ref(),
                Some(KeywordParam::FilterAndCost(flt, _))
                    if flt.all_types == (CardTypeMask::ARTIFACT.union(CardTypeMask::LAND))
            )
    }));

    // Em-dash non-mana cycling cost is not stripped as an ability word
    let dash_cycling = compile_oracle(
        "Dash Cycler",
        "Creature — Halfling",
        "Halflingcycling — Pay 2 life.",
    );
    assert!(
        dash_cycling
            .keywords
            .iter()
            .any(|spec| spec.kind == KeywordKind::Typecycling)
    );
}

#[test]
fn parses_double_team_and_specialize_keywords() {
    let dt = compile_oracle(
        "Baldur's Gate Scout",
        "Creature — Human Ranger",
        "Double team",
    );
    assert!(
        dt.keywords
            .iter()
            .any(|spec| spec.kind == KeywordKind::DoubleTeam)
    );

    let spec_card = compile_oracle(
        "Specialized Hero",
        "Legendary Creature — Elf",
        "Specialize {2}",
    );
    assert!(
        spec_card
            .keywords
            .iter()
            .any(|spec| spec.kind == KeywordKind::Specialize)
    );
}

#[test]
fn parses_intensity_starting_adjustments_and_value_expr() {
    let card = compile_oracle(
        "Intensifying Flame",
        "Creature — Elemental",
        "Starting intensity 2\nWhen Intensifying Flame enters, perpetually increase Intensifying Flame's intensity by 1.\nWhenever Intensifying Flame attacks, it deals damage equal to its intensity to each opponent.",
    );

    assert!(card.keywords.iter().any(|spec| {
        spec.kind == KeywordKind::Intensity && spec.param == Some(KeywordParam::Number(2))
    }));

    let has_increase = card.abilities.iter().any(|ab| match ab {
        Ability::Triggered { body, .. } => body.iter().any(|eff| {
            matches!(
                eff,
                Effect::AdjustIntensity {
                    subject,
                    op: IntensityOp::Increase,
                    amount: ValueExpr::Const(1),
                } if matches!(subject.as_ref(), SubjectRef::SelfObject)
            )
        }),
        _ => false,
    });
    assert!(
        has_increase,
        "expected AdjustIntensity(Increase, 1) in {:?}",
        card.abilities
    );

    let has_intensity_value = card.abilities.iter().any(|ab| match ab {
        Ability::Triggered { body, .. } => format!("{body:?}").contains("ObjectIntensity"),
        _ => false,
    });
    assert!(
        has_intensity_value,
        "expected ObjectIntensity value expr in {:?}",
        card.abilities
    );
}
