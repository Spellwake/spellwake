use super::*;
use spellwake_engine::{
    activated::SourceCost, characteristics::PrintedAbilityKind as Id, program::Instruction,
};

#[test]
#[ignore = "requires source-qualified creature vocabulary"]
fn ability_wording_survives_sacrifice_and_opaque_handles() {
    let mut p = Program::artifact(None, vec![]);
    let expected = "Sacrifice this artifact: Draw two cards.";
    for (id, count, line) in [
        (17, 1, "Sacrifice this artifact: Draw a card."),
        (3, 2, expected),
    ] {
        let id = ActivatedAbilityId(id);
        p.activated.push(ActivatedAbility {
            id,
            source_cost: SourceCost::Sacrifice,
            mana_cost: ManaCost::free(),
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::DrawCards(Box::new(
                    spellwake_engine::toolbox::DrawCardsSpec::simple(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(
                            spellwake_engine::program::ResolvingPlayer::Controller,
                        ),
                        spellwake_engine::program::ValueExpr::literal(count),
                    ),
                ))],
            ),
        });
        std::sync::Arc::make_mut(&mut p.activation_tables.oracle_text)
            .insert(Id::Activated(id), line.into());
    }
    let game = main_state(vec![card(
        1,
        A,
        ObjectDestination::Battlefield { controller: A },
        p,
    )]);
    let mut view = scope(&game, viewer_a());
    let snapshot = view.project(&metadata(), &Display::default()).unwrap();
    let abilities = &snapshot.visible_objects[0].abilities;
    assert_eq!(abilities.len(), 2);
    let chosen = abilities
        .iter()
        .find(|a| a.oracle_text.as_deref() == Some(expected))
        .unwrap();
    assert!(matches!(
        view.reference(&chosen.handle),
        Ok(NativeReference::ActivatedAbility {
            ability: spellwake_engine::characteristics::ActivatedAbilityKey::Printed(
                ActivatedAbilityId(3),
            ),
            ..
        })
    ));
    assert!(!chosen.input.as_ref().unwrap().selected_cost);
    let source = object(&game, 1);
    let after = bridged(&game, viewer_a(), |view| {
        PlayerAction::ActivateUntargetedAbility {
            source: view.issue(NativeReference::Object(source)).unwrap(),
            ability: view
                .issue(NativeReference::ActivatedAbility {
                    source,
                    ability: spellwake_engine::characteristics::ActivatedAbilityKey::Printed(
                        ActivatedAbilityId(3),
                    ),
                })
                .unwrap(),
            payment: None,
        }
    });
    let snapshot = scope(&after, viewer_b())
        .project(&metadata(), &Display::default())
        .unwrap();
    assert_eq!(snapshot.stack[0].oracle_text.as_deref(), Some(expected));
}
