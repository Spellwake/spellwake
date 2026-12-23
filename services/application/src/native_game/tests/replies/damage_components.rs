use super::*;
use crate::player_wire::PlayerDomain;
use spellwake_engine::{
    combat::{AttackDeclaration, CombatDecision},
    damage::{DamageScope, DamageSource},
    effects::DamageDecision,
    turn::Step,
};

fn printed(name: &str, kind: &str, cost: &str, text: &str) -> Program {
    use spellwake_content::{CatalogFace, InventoryCard};
    let creature = kind.contains("Creature");
    let card = InventoryCard {
        scryfall_id: Uuid::from_u128(1).to_string(),
        oracle_id: Some(Uuid::from_u128(2).to_string()),
        name: name.into(),
        layout: "normal".into(),
        faces: vec![CatalogFace {
            name: name.into(),
            type_line: Some(kind.into()),
            oracle_text: Some(text.into()),
            mana_cost: Some(cost.into()),
            power: creature.then(|| "1".to_string()),
            toughness: creature.then(|| "1".to_string()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: vec![],
        required_by_base_formats: true,
        program_evidence: "damage-test",
    };
    spellwake_card_programs::v2_lowering::compile_v2_with_reason(&card, &vocabulary()).unwrap()
}

fn damage_frame(reverse: bool, concealed: bool) -> GameState {
    let programs = [
        printed("Goblin", "Creature — Goblin", "{R}", "Infect, lifelink"),
        printed("Goblin", "Creature — Goblin", "{R}", "Deathtouch"),
        if concealed {
            printed(
                "Damage doubler",
                "Enchantment",
                "{3}{R}",
                "If a source you control would deal damage to a permanent or player, it deals double that damage instead.",
            )
        } else {
            printed(
                "Torbran, Thane of Red Fell",
                "Legendary Creature — Dwarf Noble",
                "{1}{R}{R}{R}",
                "If a red source you control would deal damage to an opponent or a permanent an opponent controls, it deals that much damage plus 2 instead.",
            )
        },
        printed(
            "Fiery Emancipation",
            "Enchantment",
            "{3}{R}{R}{R}",
            "If a source you control would deal damage to a permanent or player, it deals triple that damage instead.",
        ),
    ];
    let mut cards: Vec<_> = programs
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            card(
                i as u64 + 1,
                A,
                if concealed && i == 0 {
                    ObjectDestination::Hand
                } else {
                    ObjectDestination::Battlefield { controller: A }
                },
                p,
            )
        })
        .collect();
    for (id, owner) in [(100, A), (200, B)] {
        cards.push(card(
            id,
            owner,
            ObjectDestination::LibraryBottom,
            Program::artifact(None, vec![]),
        ));
    }
    let mut g = scheduled(cards, if concealed { Step::End } else { Step::Untap });
    if concealed {
        g.seed_card_face_down_on_battlefield(
            spellwake_engine::object_identity::CardId(1),
            A,
            spellwake_engine::face_down::FaceDownKind::Morph,
        )
        .unwrap();
    }
    let mut ids = [object(&g, 1), object(&g, 2)];
    if reverse {
        ids.reverse();
    }
    for _ in 0..80 {
        if let Some(pending) = g.pending_decision() {
            let choice = match pending.frame() {
                RuleFrame::Combat(CombatDecision::Attackers(_)) if pending.chooser() == B => {
                    DecisionReply::DeclareAttackers(vec![])
                }
                RuleFrame::Combat(CombatDecision::Attackers(_)) => DecisionReply::DeclareAttackers(
                    ids.iter()
                        .map(|&attacker| AttackDeclaration {
                            attacker,
                            defender: B,
                            defending_planeswalker: None,
                        })
                        .collect(),
                ),
                RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                    DecisionReply::DeclareBlockers(vec![])
                }
                RuleFrame::Damage(DamageDecision::Order(_)) => return g,
                other => panic!("unexpected decision {other:?}"),
            };
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: pending.chooser(),
                    command: GameCommand::Reply {
                        decision: pending.id(),
                        choice,
                    },
                })
                .unwrap()
                .into_state();
        } else {
            g = pass_current(&g);
        }
    }
    panic!("expected a damage order");
}

#[test]
fn damage_components_keep_public_keywords() {
    for reverse in [false, true] {
        let start = damage_frame(reverse, false);
        for triple_first in [false, true] {
            let mut g = start.clone();
            let mut count = 0;
            while let Some(pending) = g.pending_decision() {
                assert_eq!(pending.chooser(), B);
                let RuleFrame::Damage(DamageDecision::Order(frame)) = pending.frame() else {
                    panic!("damage order expected")
                };
                let mut view = scope(&g, viewer_b());
                let snapshot = super::super::projection::project_test(&mut view).unwrap();
                let PlayerDomain::Options { options, .. } = &snapshot.decisions[0].domain else {
                    panic!("options")
                };
                assert_eq!(options.len(), frame.applications().len());
                if count == 0 {
                    assert_eq!(options.len(), 4);
                }
                let mut chosen = None;
                for option in options {
                    let reference = view
                        .references
                        .iter()
                        .find(|(h, _)| h == &option.handle)
                        .unwrap()
                        .1;
                    let NativeReference::DamageApplication(application) = reference else {
                        panic!("damage application")
                    };
                    let DamageScope::Component(id) = application.scope else {
                        panic!("component")
                    };
                    let component = g
                        .execution()
                        .pending_damage()
                        .unwrap()
                        .component(id)
                        .unwrap();
                    let DamageSource::Object { object: src, .. } = &component.attempt().source
                    else {
                        panic!("object")
                    };
                    let infect = src.id() == object(&g, 1);
                    if count == 0 {
                        assert_eq!(
                            option.label.contains("(infect)"),
                            infect,
                            "{}",
                            option.label
                        );
                        assert_eq!(
                            option.label.contains("(lifelink)"),
                            infect,
                            "{}",
                            option.label
                        );
                        assert_eq!(
                            option.label.contains("(deathtouch)"),
                            !infect,
                            "{}",
                            option.label
                        );
                        assert!(option.label.contains("(1)"), "{}", option.label);
                    }
                    let triple = option.label.contains("Multiply damage by 3");
                    assert!(
                        triple || option.label.contains("Add 2 damage"),
                        "{}",
                        option.label
                    );
                    if triple == (infect == triple_first) && chosen.is_none() {
                        chosen = Some(option.handle.clone());
                    }
                }
                let action = command(
                    &view,
                    PlayerAction::Choose {
                        decision: snapshot.decisions[0].decision.clone(),
                        response: PlayerChoice::Option {
                            // Once each hit has had its first modifier applied,
                            // finish the remaining independent operations.
                            option: chosen.unwrap_or_else(|| {
                                assert!(count >= 2);
                                options[0].handle.clone()
                            }),
                        },
                    },
                );
                let prepared = view.propose(&action).unwrap();
                super::super::input_codec::verify(&view, &prepared);
                g = prepared.into_parts().3.into_state();
                count += 1;
                assert!(count <= 4);
            }
            let poison = if triple_first { 5 } else { 9 };
            assert_eq!(g.execution().poison_counters(B), poison.into());
            assert_eq!(
                g.execution().life_total(B),
                Some(&(20 - (14 - poison)).into())
            );
            assert_eq!(g.execution().life_total(A), Some(&(20 + poison).into()));
        }
    }
}

#[test]
fn damage_components_keep_public_keywords_private_on_concealed_faces() {
    let g = damage_frame(false, true);
    let mut view = scope(&g, viewer_b());
    let snapshot = super::super::projection::project_test(&mut view).unwrap();
    let PlayerDomain::Options { options, .. } = &snapshot.decisions[0].domain else {
        panic!("damage choices")
    };
    assert_eq!(options.len(), 4);
    let hidden: Vec<_> = options
        .iter()
        .filter(|o| o.label.starts_with("a face-down source"))
        .collect();
    assert_eq!(hidden.len(), 2);
    assert!(hidden.iter().all(|o| !o.label.contains("(lifelink)")
        && !o.label.contains("(infect)")
        && o.label.contains("(2)")));
    assert_eq!(
        options
            .iter()
            .filter(|o| o.label.contains("(deathtouch)"))
            .count(),
        2
    );
}
