//! Behavioral and fail-closed verification tests for Clean-Slate Parser Waves.
//!
//! Every orthogonal grammar primitive added to `crates/oracle_compiler` must have
//! deep IR assertions AND fail-closed negative tests here.

use spellwake_oracle_compiler::ast::{CompareOp, StatKind, SupertypeMask, TurnStepAst};
use spellwake_oracle_compiler::v2::compile_card_v2;
use spellwake_oracle_compiler::v2::ir::{
    Ability, ChallengeDeckPlayer, ConditionExpr, ConditionFlag, DelayedTriggerKind, Duration,
    Effect, FilterFlags, FilterPredicate, ForEachDomain, LifeOp, ObjectMutation, ObjectStateAction,
    ObjectStateKind, PlayerActionPermission, PlayerConditionKind, PlayerMutation, PlayerRef,
    PlayerRestrictionKind, PlayerTriggerKind, PriorActionKind, RuleRestrictionKind, StaticAbility,
    StepOwner, SubjectRef, SubjectStaticRule, TriggerEvent, ValueExpr, ZoneKind, ZoneOpKind,
    ZoneOwner,
};
use spellwake_oracle_compiler::{CardInput, FaceInput, Vocabulary};

fn test_vocab() -> Vocabulary {
    let members: Vec<String> = [
        "Balloon",
        "Bear",
        "Beeble",
        "Clown",
        "Construct",
        "Dalek",
        "Demon",
        "Elemental",
        "Elk",
        "Giant",
        "Head",
        "Homunculus",
        "Horse",
        "Horror",
        "Knight",
        "Merfolk",
        "Minotaur",
        "Octopus",
        "Performer",
        "Plant",
        "Reveler",
        "Robot",
        "Scarecrow",
        "Snake",
        "Squirrel",
        "Teddy",
        "Wall",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    Vocabulary::from_creature_members(&members)
}

fn compile_single(
    name: &str,
    type_line: &str,
    oracle_text: &str,
) -> spellwake_oracle_compiler::v2::ir::CompiledCardV2 {
    let card = CardInput {
        oracle_id: "test",
        name,
        layout: "normal",
        faces: vec![FaceInput {
            name,
            type_line,
            oracle_text,
        }],
    };
    compile_card_v2(&card, &test_vocab())
}

#[test]
fn wave1_emblem_exiled_with_proper_card_name_preserves_full_name() {
    let compiled = compile_single(
        "Tibalt, Cosmic Impostor Emblem",
        "Emblem",
        "You may play cards exiled with Tibalt, Cosmic Impostor, and you may spend mana as though it were mana of any color to cast those spells.",
    );
    assert!(
        compiled.strictly_compiled,
        "errors: {:?}",
        compiled.faces[0].errors
    );
    let statics = &compiled.faces[0].statics;
    assert_eq!(statics.len(), 1);
    let StaticAbility::Compound(parts) = &statics[0] else {
        panic!("expected Compound static, got {:?}", statics[0]);
    };
    assert!(parts.iter().any(|p| matches!(
        p,
        StaticAbility::ZoneCastPermission { filter: Some(f), .. }
            if f.predicates.contains(&FilterPredicate::ExiledWithCardsNamed(
                "Tibalt, Cosmic Impostor".to_owned(),
            ))
    )));
    assert!(parts.iter().any(|p| matches!(
        p,
        StaticAbility::FilterRule { filter, .. }
            if filter.predicates.contains(&FilterPredicate::ExiledWithCardsNamed(
                "Tibalt, Cosmic Impostor".to_owned(),
            ))
    )));
}

#[test]
fn wave1_abandon_scheme_variants_and_delayed_or_unless() {
    let c1 = compile_single(
        "Fear My Authority",
        "Ongoing Scheme",
        "At the beginning of your upkeep, abandon this scheme unless you discard a card or pay 3 life.",
    );
    assert!(c1.strictly_compiled, "errors: {:?}", c1.faces[0].errors);
    let Ability::Triggered { body, .. } = &c1.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(matches!(
        &body[0],
        Effect::Unless { body: inner, .. }
            if matches!(
                &inner[0],
                Effect::MutateObject {
                    subject: SubjectRef::SelfObject,
                    mutation: ObjectMutation::StateAction(ObjectStateAction::Abandon),
                    ..
                }
            )
    ));

    let c2 = compile_single(
        "Nature Shields Its Own",
        "Ongoing Scheme",
        "When four or more creatures attack you, abandon this scheme at end of combat.",
    );
    assert!(c2.strictly_compiled, "errors: {:?}", c2.faces[0].errors);
    let Ability::Triggered { body, .. } = &c2.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(
        matches!(
            &body[0],
            Effect::ScopedDuration {
                duration: Duration::UntilEndOfCombat,
                body: inner,
            } if matches!(
                &inner[0],
                Effect::MutateObject {
                    subject: SubjectRef::SelfObject,
                    mutation: ObjectMutation::StateAction(ObjectStateAction::Abandon),
                    ..
                }
            )
        ),
        "got {:?}",
        body[0]
    );
}

#[test]
fn wave1_scheme_in_motion_trigger_effect_and_restriction() {
    let c1 = compile_single(
        "My Laughter Echoes",
        "Ongoing Scheme",
        "Whenever you set a non-ongoing scheme in motion, you may abandon this scheme. If you do, set that scheme in motion again.",
    );
    assert!(c1.strictly_compiled, "errors: {:?}", c1.faces[0].errors);
    let Ability::Triggered { trigger, body, .. } = &c1.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(matches!(
        trigger.events[0],
        TriggerEvent::PlayerAction {
            player: PlayerRef::You,
            action: PlayerTriggerKind::SetSchemeInMotion {
                non_ongoing_only: true,
            },
        }
    ));
    let json = serde_json::to_string(body).unwrap();
    assert!(
        json.contains("\"again\":true"),
        "expected SetSchemesInMotion with again:true in {json}"
    );

    let c2 = compile_single(
        "All in Good Time",
        "Scheme",
        "When you set this scheme in motion, take an extra turn after this one. Schemes can't be set in motion that turn.",
    );
    assert!(c2.strictly_compiled, "errors: {:?}", c2.faces[0].errors);
    let Ability::Triggered { body, .. } = &c2.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(body.iter().any(|e| matches!(
        e,
        Effect::MutateObject {
            mutation: ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeSetInMotion),
            ..
        }
    )));
}

#[test]
fn wave1_named_choice_planeswalk_and_spell_history_conditions() {
    let c1 = compile_single(
        "The Fate of the Flammable",
        "Scheme",
        "When you set this scheme in motion, target opponent chooses self or others. If that player chooses self, this scheme deals 6 damage to that player. If the player chooses others, this scheme deals 3 damage to each of your other opponents.",
    );
    assert!(c1.strictly_compiled, "errors: {:?}", c1.faces[0].errors);
    let json = serde_json::to_string(&c1.faces[0].abilities[0]).unwrap();
    assert!(
        json.contains("\"option_name\":\"self\""),
        "missing self branch: {json}"
    );
    assert!(
        json.contains("\"option_name\":\"others\""),
        "missing others branch: {json}"
    );

    let c2 = compile_single(
        "Unyaro",
        "Plane — Zhalfir",
        "At the beginning of your end step, if you planeswalked to Unyaro this turn, untap all creatures.",
    );
    assert!(c2.strictly_compiled, "errors: {:?}", c2.faces[0].errors);
    let Ability::Triggered { trigger, .. } = &c2.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert_eq!(
        trigger.intervening_if,
        Some(ConditionExpr::PlayerCheck {
            player: PlayerRef::You,
            kind: PlayerConditionKind::PlaneswalkedToSelfThisTurn,
        })
    );

    let c3 = compile_single(
        "I Bask in Your Silent Awe",
        "Ongoing Scheme",
        "At the beginning of your upkeep, if no opponent cast a spell since your last turn ended, abandon this scheme.",
    );
    assert!(c3.strictly_compiled, "errors: {:?}", c3.faces[0].errors);
    let Ability::Triggered { trigger, .. } = &c3.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(matches!(
        &trigger.intervening_if,
        Some(ConditionExpr::Not(inner))
            if matches!(
                inner.as_ref(),
                ConditionExpr::PlayerCheck {
                    player: PlayerRef::AnyOpponent,
                    kind: PlayerConditionKind::CastSpellSinceYourLastTurnEnded,
                }
            )
    ));
}

#[test]
fn wave1_token_combat_obligation_and_delayed_combat_trigger() {
    let c1 = compile_single(
        "Rotted Ones, Lay Siege",
        "Scheme",
        "When you set this scheme in motion, for each opponent, create a 2/2 black Zombie creature token that attacks that player each combat if able.",
    );
    assert!(c1.strictly_compiled, "errors: {:?}", c1.faces[0].errors);
    let json = serde_json::to_string(&c1.faces[0].abilities[0]).unwrap();
    assert!(
        json.contains("MustAttackTarget"),
        "missing MustAttackTarget: {json}"
    );

    let c2 = compile_single(
        "Intervention of Keranos",
        "Sorcery",
        "At the beginning of combat this turn, Intervention of Keranos deals 3 damage to each creature.",
    );
    assert!(c2.strictly_compiled, "errors: {:?}", c2.faces[0].errors);
    assert!(matches!(
        &c2.faces[0].spell_effects[0],
        Effect::DelayedTrigger {
            trigger: DelayedTriggerKind::Step {
                step: TurnStepAst::BeginningOfCombat,
                owner: StepOwner::Next,
            },
            ..
        }
    ));
}

#[test]
fn wave1_cant_attack_with_creatures_static() {
    let c = compile_single(
        "Prahv",
        "Plane — Ravnica",
        "If you cast a spell this turn, you can't attack with creatures.",
    );
    assert!(c.strictly_compiled, "errors: {:?}", c.faces[0].errors);
    assert!(matches!(
        &c.faces[0].statics[0],
        StaticAbility::RuleRestriction {
            rule: RuleRestrictionKind::CantAttack,
            condition: Some(_),
            ..
        }
    ));
}

#[test]
fn wave1_fail_closed_negative_cases() {
    // Trailing garbage after abandon must fail closed.
    let bad_abandon = compile_single(
        "Bad Scheme",
        "Ongoing Scheme",
        "At the beginning of your upkeep, abandon this scheme foo bar baz.",
    );
    assert!(!bad_abandon.strictly_compiled);

    // Non-boundary word after `chooses` must not be silently swallowed as a named option.
    let bad_choice = compile_single(
        "Bad Choice",
        "Sorcery",
        "If that player chooses purple elephant banana, draw a card.",
    );
    assert!(!bad_choice.strictly_compiled);

    // Malformed scheme-in-motion count must fail closed.
    let bad_scheme = compile_single(
        "Bad Motion",
        "Scheme",
        "When you set this scheme in motion, set xyzzy schemes in motion.",
    );
    assert!(!bad_scheme.strictly_compiled);

    // Ensure PlayerMutation::SetSchemesInMotion stores exact count (not proxied).
    let good_multi = compile_single("Three Schemes", "Sorcery", "Set three schemes in motion.");
    assert!(
        good_multi.strictly_compiled,
        "errors: {:?}",
        good_multi.faces[0].errors
    );
    assert!(matches!(
        &good_multi.faces[0].spell_effects[0],
        Effect::MutatePlayer {
            mutation: PlayerMutation::SetSchemesInMotion {
                count: ValueExpr::Const(3),
                repeat_subject: None,
                again: false,
            },
            duration: Duration::Instant,
            ..
        }
    ));
}

#[test]
fn wave2_archenemy_life_discard_and_controls_fewer_than() {
    let mortal = compile_single(
        "Mortal Flesh Is Weak",
        "Scheme",
        "When you set this scheme in motion, each opponent's life total becomes the lowest life total among your opponents.",
    );
    assert!(
        mortal.strictly_compiled,
        "errors: {:?}",
        mortal.faces[0].errors
    );
    let Ability::Triggered { body, .. } = &mortal.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(matches!(
        &body[0],
        Effect::AdjustLife {
            player: PlayerRef::EachOpponent,
            amount: ValueExpr::LowestOpponentLife,
            op: LifeOp::Set,
        }
    ));

    let wealth = compile_single(
        "My Wealth Will Bury You",
        "Scheme",
        "When you set this scheme in motion, create a number of Treasure tokens equal to the number of artifacts and enchantments your opponents control. If they control fewer than four artifacts and enchantments, create four Treasure tokens instead.",
    );
    assert!(
        wealth.strictly_compiled,
        "errors: {:?}",
        wealth.faces[0].errors
    );
    let wealth_json = serde_json::to_string(&wealth.faces[0].abilities[0]).unwrap();
    assert!(
        wealth_json.contains("\"min_count\":4"),
        "expected Controls min_count:4 under Not in {wealth_json}"
    );

    let blood = compile_single(
        "Only Blood Ends Your Nightmares",
        "Scheme",
        "When you set this scheme in motion, each opponent sacrifices a creature of their choice. Then each opponent who didn't sacrifice a creature discards two cards.",
    );
    assert!(
        blood.strictly_compiled,
        "errors: {:?}",
        blood.faces[0].errors
    );
    let Ability::Triggered { body, .. } = &blood.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(body.iter().any(|e| matches!(
        e,
        Effect::ForEach {
            over: ForEachDomain::EachPlayerWhoDidnt {
                player: PlayerRef::EachOpponent,
                prior_action,
            },
            ..
        } if !prior_action.is_empty()
    )));

    let nightmares = compile_single(
        "Your Nightmares Are Delicious",
        "Scheme",
        "When you set this scheme in motion, each opponent who has more than five cards in hand discards cards equal to the difference. Then if fewer than three cards were discarded this way, you draw three cards.",
    );
    assert!(
        nightmares.strictly_compiled,
        "errors: {:?}",
        nightmares.faces[0].errors
    );
    let nightmares_json = serde_json::to_string(&nightmares.faces[0].abilities[0]).unwrap();
    assert!(
        nightmares_json.contains("\"PriorDifference\""),
        "expected PriorDifference in {nightmares_json}"
    );
}

#[test]
fn wave2_archenemy_exclusivity_targeting_and_compound_exile() {
    let champ = compile_single(
        "Choose Your Champion",
        "Scheme",
        "When you set this scheme in motion, target opponent chooses a player. Until your next turn, only you and the chosen player can cast spells and attack with creatures.",
    );
    assert!(
        champ.strictly_compiled,
        "errors: {:?}",
        champ.faces[0].errors
    );
    let champ_json = serde_json::to_string(&champ.faces[0].abilities[0]).unwrap();
    assert!(
        champ_json.contains("\"OnlyPlayersCan\"")
            && champ_json.contains("\"CastSpells\"")
            && champ_json.contains("\"AttackWithCreatures\""),
        "expected OnlyPlayersCan with CastSpells + AttackWithCreatures in {champ_json}"
    );
    let Ability::Triggered { body, .. } = &champ.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(body.iter().any(|e| matches!(
        e,
        Effect::ScopedDuration {
            duration: Duration::UntilYourNextTurn,
            body: inner,
        } if inner.iter().any(|ie| matches!(
            ie,
            Effect::ApplyContinuous { effect, .. }
                if matches!(
                    effect.as_ref(),
                    StaticAbility::OnlyPlayersCan { players, permissions }
                        if *players == vec![PlayerRef::You, PlayerRef::ChosenPlayer]
                            && *permissions == vec![
                                PlayerActionPermission::CastSpells,
                                PlayerActionPermission::AttackWithCreatures,
                            ]
                )
        ))
    )));

    let know_evil = compile_single(
        "Know Evil",
        "Scheme",
        "When you set this scheme in motion, until your next turn, up to one target opponent can't attack with creatures, up to one target opponent can't cast creature spells, and up to one target opponent can't cast noncreature spells. You can't choose any player as a target more than once.",
    );
    assert!(
        know_evil.strictly_compiled,
        "errors: {:?}",
        know_evil.faces[0].errors
    );
    let know_evil_json = serde_json::to_string(&know_evil.faces[0].abilities[0]).unwrap();
    assert!(
        know_evil_json.contains("\"UpToOne\""),
        "expected UpToOne target cardinality preserved on Know Evil: {know_evil_json}"
    );
    let Ability::Triggered { body, .. } = &know_evil.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(body.iter().any(|e| matches!(
        e,
        Effect::ApplyContinuous { effect, .. }
            if matches!(
                effect.as_ref(),
                StaticAbility::PlayerRestriction {
                    player: PlayerRef::You,
                    restriction: PlayerRestrictionKind::CantTargetSamePlayerMoreThanOnce,
                    ..
                }
            )
    )));

    let maw = compile_single(
        "Into the Earthen Maw",
        "Scheme",
        "When you set this scheme in motion, exile up to one target creature with flying, up to one target creature without flying, and all cards from up to one target opponent's graveyard.",
    );
    assert!(maw.strictly_compiled, "errors: {:?}", maw.faces[0].errors);
    let maw_json = serde_json::to_string(&maw.faces[0].abilities[0]).unwrap();
    assert!(
        maw_json.contains("\"UpToOneTargetOpponent\""),
        "expected UpToOneTargetOpponent in {maw_json}"
    );

    for (name, oracle) in [
        (
            "Choose Your Demise",
            "When you set this scheme in motion, look at the top four cards of your library and separate them into a face-down pile and a face-up pile. An opponent chooses one of those piles. Put the cards in that pile into your hand and the rest on the bottom of your library in any order.",
        ),
        (
            "Dance, Pathetic Marionette",
            "When you set this scheme in motion, each opponent reveals cards from the top of their library until they reveal a creature card. Choose one of the revealed creature cards and put it onto the battlefield under your control. Put all other cards revealed this way into their owners' graveyards.",
        ),
        (
            "Every Hope Shall Vanish",
            "When you set this scheme in motion, each opponent reveals their hand. Choose a nonland card from each of those hands. Those players discard those cards.",
        ),
        (
            "Your Own Face Mocks You",
            "When you set this scheme in motion, choose up to two target creatures your opponents control. For each one, create a token that's a copy of it. If you created fewer than two tokens this way, create a number of 4/4 colorless Scarecrow artifact creature tokens with vigilance equal to the difference.",
        ),
        (
            "Your Plans Mean Nothing",
            "When you set this scheme in motion, any number of target players each discard their hands. Each opponent draws cards equal to the number of cards that player discarded minus one. Then if you discarded a card this way, draw seven cards.",
        ),
    ] {
        let c = compile_single(name, "Scheme", oracle);
        assert!(
            c.strictly_compiled,
            "{name} failed: {:?}",
            c.faces[0].errors
        );
        if name == "Your Plans Mean Nothing" {
            let json = serde_json::to_string(&c.faces[0].abilities[0]).unwrap();
            assert!(
                json.contains("\"PlayerPriorActionCount\"")
                    && json.contains("\"player\":\"ThatPlayer\"")
                    && json.contains("\"action\":\"DiscardedThisWay\""),
                "expected player-scoped PlayerPriorActionCount in {json}"
            );
        }
    }
}

#[test]
fn wave2_pve_challenge_deck_players_steps_zones_and_elite() {
    let head = compile_single(
        "Savage Vigor Head",
        "Elite Creature — Head",
        "At the beginning of the Hydra's end step, reveal the top card of the Hydra's library and the Hydra casts that card.",
    );
    assert!(head.strictly_compiled, "errors: {:?}", head.faces[0].errors);
    let Ability::Triggered { trigger, body, .. } = &head.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(matches!(
        trigger.events[0],
        TriggerEvent::StepBegins {
            step: TurnStepAst::EndStep,
            owner: StepOwner::ChallengeDeck(ChallengeDeckPlayer::Hydra),
        }
    ));
    let head_json = serde_json::to_string(body).unwrap();
    assert!(
        head_json.contains("\"ChallengeDeck\":\"Hydra\""),
        "expected ChallengeDeck::Hydra in {head_json}"
    );

    let altar = compile_single(
        "Altar of Mogis",
        "Artifact",
        "At the beginning of the Horde's first main phase, reveal an additional card from the top of the Horde's library. The Horde casts that card.",
    );
    assert!(
        altar.strictly_compiled,
        "errors: {:?}",
        altar.faces[0].errors
    );
    let Ability::Triggered { trigger, body, .. } = &altar.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(matches!(
        trigger.events[0],
        TriggerEvent::StepBegins {
            step: TurnStepAst::PrecombatMain,
            owner: StepOwner::ChallengeDeck(ChallengeDeckPlayer::Horde),
        }
    ));
    assert!(matches!(
        &body[0],
        Effect::ZoneOp {
            op: ZoneOpKind::LookTop { reveal: true },
            from,
            ..
        } if from.iter().any(|z| z.zone == ZoneKind::Library
            && z.owner == ZoneOwner::ChallengeDeck(ChallengeDeckPlayer::Horde))
    ));

    let strike = compile_single(
        "Strike the Weak Spot",
        "Sorcery",
        "Destroy target Head. If that Head was elite, the Hydra takes an extra turn after this one.",
    );
    assert!(
        strike.strictly_compiled,
        "errors: {:?}",
        strike.faces[0].errors
    );
    let strike_json = serde_json::to_string(&strike.faces[0].spell_effects).unwrap();
    assert!(
        strike_json.contains(&format!("{}", SupertypeMask::ELITE.0)),
        "expected SupertypeMask::ELITE in {strike_json}"
    );

    let swallow = compile_single(
        "Swallow the Hero Whole",
        "Sorcery",
        "Each player exiles a creature they control. Until the Hydra's next turn, when a Head leaves the battlefield, return the exiled cards to the battlefield under their owners' control.",
    );
    assert!(
        swallow.strictly_compiled,
        "errors: {:?}",
        swallow.faces[0].errors
    );
    assert!(swallow.faces[0].spell_effects.iter().any(|e| matches!(
        e,
        Effect::ScopedDuration {
            duration: Duration::UntilNextTurnOf(PlayerRef::ChallengeDeck(
                ChallengeDeckPlayer::Hydra
            )),
            ..
        }
    )));
}

#[test]
fn wave2_planechase_orthogonal_primitives() {
    let horizon = compile_single(
        "Horizon Boughs",
        "Plane — Pyrulea",
        "All permanents untap during each player's untap step.",
    );
    assert!(
        horizon.strictly_compiled,
        "errors: {:?}",
        horizon.faces[0].errors
    );
    assert!(matches!(
        &horizon.faces[0].statics[0],
        StaticAbility::SubjectRule {
            rule: SubjectStaticRule::UntapDuringEachPlayerUntap,
            ..
        }
    ));

    let skybreen = compile_single(
        "Skybreen",
        "Plane — Kaldheim",
        "Spells that share a card type with the top card of a library can't be cast.",
    );
    assert!(
        skybreen.strictly_compiled,
        "errors: {:?}",
        skybreen.faces[0].errors
    );
    let sky_json = serde_json::to_string(&skybreen.faces[0].statics[0]).unwrap();
    assert!(
        sky_json.contains("SharesAnyCardTypeWith") && sky_json.contains("\"Library\""),
        "expected SharesAnyCardTypeWith + Library in {sky_json}"
    );

    let tardis = compile_single(
        "TARDIS Bay",
        "Plane — Gallifrey",
        "The first spell you cast during each of your turns with mana value 2 or greater has cascade.",
    );
    assert!(
        tardis.strictly_compiled,
        "errors: {:?}",
        tardis.faces[0].errors
    );
    assert!(matches!(
        &tardis.faces[0].statics[0],
        StaticAbility::NextSpellModifier { filter, .. }
            if filter.stat_bounds.iter().any(|b| b.stat == StatKind::ManaValue
                && b.op == CompareOp::Ge
                && *b.value == ValueExpr::Const(2))
    ));

    let dining = compile_single(
        "The Dining Car",
        "Plane — Spacecraft",
        "Whenever chaos ensues, activated abilities of artifact tokens you control cost {2} less to activate this turn.",
    );
    assert!(
        dining.strictly_compiled,
        "errors: {:?}",
        dining.faces[0].errors
    );
    let Ability::Triggered { body, .. } = &dining.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(matches!(
        &body[0],
        Effect::ApplyContinuous {
            effect,
            duration: Duration::UntilEndOfTurn,
        } if matches!(effect.as_ref(), StaticAbility::ActivationCostModifier { .. })
    ));

    let ood = compile_single(
        "Ood Sphere",
        "Plane — Horsehead Nebula",
        "Whenever chaos ensues, for each opponent, goad up to one target creature that opponent controls. Until your next turn, those creatures can't become tapped unless they're being declared as attackers.",
    );
    assert!(ood.strictly_compiled, "errors: {:?}", ood.faces[0].errors);
    let ood_json = serde_json::to_string(&ood.faces[0].abilities[0]).unwrap();
    assert!(
        ood_json.contains("CantBecomeTappedExceptAttacking"),
        "expected CantBecomeTappedExceptAttacking in {ood_json}"
    );

    let barn = compile_single(
        "The Doctor's Childhood Barn",
        "Plane — Gallifrey",
        "Whenever chaos ensues, for each opponent, choose up to one target nonland permanent that opponent controls. Untap those permanents. They phase out. They can't phase in for as long as The Doctor's Childhood Barn remains face up. When a player planeswalks, those permanents phase in.",
    );
    assert!(barn.strictly_compiled, "errors: {:?}", barn.faces[0].errors);
    let Ability::Triggered { body, .. } = &barn.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(body.iter().any(|e| matches!(
        e,
        Effect::ApplyContinuous {
            duration: Duration::ForAsLongAs(cond),
            ..
        } | Effect::MutateObject {
            duration: Duration::ForAsLongAs(cond),
            ..
        } if matches!(
            cond.as_ref(),
            ConditionExpr::Not(inner)
                if matches!(
                    inner.as_ref(),
                    ConditionExpr::SubjectState {
                        subject,
                        state: ObjectStateKind::FaceDown,
                    } if **subject == SubjectRef::SelfObject
                )
        )
    )));

    let matrix = compile_single(
        "The Matrix of Time",
        "Plane — Gallifrey",
        "Whenever you play a land or cast a spell from among cards exiled with The Matrix of Time, that card's owner loses 3 life and exiles the top card of their library.",
    );
    assert!(
        matrix.strictly_compiled,
        "errors: {:?}",
        matrix.faces[0].errors
    );
    let Ability::Triggered { trigger, .. } = &matrix.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(trigger.events.iter().any(|ev| matches!(
        ev,
        TriggerEvent::SpellCast {
            spell: Some(flt),
            from_outside_hand: true,
            ..
        } if flt.flags.contains(FilterFlags::EXILED_WITH_SELF)
    )));

    let keralia = compile_single(
        "Mount Keralia",
        "Plane — Regatha",
        "Whenever chaos ensues, prevent all damage that planes named Mount Keralia would deal this game to permanents you control.",
    );
    assert!(
        keralia.strictly_compiled,
        "errors: {:?}",
        keralia.faces[0].errors
    );
    let keralia_json = serde_json::to_string(&keralia.faces[0].abilities[0]).unwrap();
    assert!(
        keralia_json.contains("\"ForTheRestOfTheGame\""),
        "expected ForTheRestOfTheGame in {keralia_json}"
    );

    let maelstrom = compile_single(
        "The Maelstrom",
        "Plane — Alara",
        "When you planeswalk to The Maelstrom and at the beginning of your upkeep, you may reveal the top card of your library. If a permanent card is revealed this way, you may put it onto the battlefield. If you revealed a card but didn't put it onto the battlefield, put it on the bottom of your library.",
    );
    assert!(
        maelstrom.strictly_compiled,
        "errors: {:?}",
        maelstrom.faces[0].errors
    );
    let Ability::Triggered { body, .. } = &maelstrom.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(body.iter().any(|e| matches!(
        e,
        Effect::BranchCondition {
            condition: ConditionExpr::And(lhs, rhs),
            ..
        } if matches!(
            lhs.as_ref(),
            ConditionExpr::PriorActionMatched {
                action: PriorActionKind::RevealedThisWay,
                ..
            }
        ) && matches!(
            rhs.as_ref(),
            ConditionExpr::Flag(ConditionFlag::NotPutOntoBattlefieldWithThisAbility)
        )
    )));

    let foothills = compile_single(
        "Kharasha Foothills",
        "Plane — Mongseng",
        "Whenever a creature you control attacks a player, for each other opponent, you may create a token that's a copy of that creature, tapped and attacking that opponent. Exile those tokens at the beginning of the next end step.",
    );
    assert!(
        foothills.strictly_compiled,
        "errors: {:?}",
        foothills.faces[0].errors
    );

    let furnace = compile_single(
        "Furnace Layer",
        "Plane — New Phyrexia",
        "When you planeswalk to Furnace Layer and at the beginning of your upkeep, select target player at random. That player discards a card.",
    );
    assert!(
        furnace.strictly_compiled,
        "errors: {:?}",
        furnace.faces[0].errors
    );
}

#[test]
fn wave2_fail_closed_negative_cases() {
    // Unknown permission under `only <players> can ...` must fail closed.
    let bad_only = compile_single(
        "Bad Exclusivity",
        "Sorcery",
        "Until your next turn, only you and the chosen player can fly and dance.",
    );
    assert!(!bad_only.strictly_compiled);

    // Trailing `and <unrecognized permission>` under `only <players> can` must fail closed.
    let bad_only_and = compile_single(
        "Bad Exclusivity And",
        "Sorcery",
        "Until your next turn, only you can cast spells and activate abilities.",
    );
    assert!(!bad_only_and.strictly_compiled);

    // Non-numeric garbage after `fewer than` in controls condition must fail closed.
    let bad_fewer = compile_single(
        "Bad Fewer",
        "Sorcery",
        "If they control fewer than xyzzy artifacts, draw a card.",
    );
    assert!(!bad_fewer.strictly_compiled);

    // Unknown action in `who has more than N cards in hand` must fail closed.
    let bad_hand_rel = compile_single(
        "Bad Hand Rel",
        "Sorcery",
        "Each opponent who has more than five cards in hand dances.",
    );
    assert!(!bad_hand_rel.strictly_compiled);

    // Trailing garbage after `untap during each player's untap step` must fail closed.
    let bad_untap = compile_single(
        "Bad Untap",
        "Plane — Test",
        "All permanents untap during each player's untap step foo.",
    );
    assert!(!bad_untap.strictly_compiled);

    // Unknown exception after `can't become tapped unless` must fail closed.
    let bad_tap = compile_single(
        "Bad Tap",
        "Sorcery",
        "Until your next turn, those creatures can't become tapped unless they're dancing.",
    );
    assert!(!bad_tap.strictly_compiled);

    // `Xenagos Ascended` must not be misparsed as `PlayerRef::ChallengeDeck(Xenagos)`.
    let bad_xenagos = compile_single("Bad Xenagos", "Sorcery", "Xenagos Ascended dances.");
    assert!(!bad_xenagos.strictly_compiled);
}

#[test]
fn wave3_pve_challenge_100_percent_and_planechase_100_percent() {
    // PvE Challenge closure (45/45 = 100%): `Xenagos Ascended` + `Place exactly N ...`
    let scorn = compile_single(
        "Xenagos's Scorn",
        "Sorcery",
        "Xenagos Ascended gains trample until end of turn and attacks this turn if able.",
    );
    assert!(
        scorn.strictly_compiled,
        "errors: {:?}",
        scorn.faces[0].errors
    );
    let scorn_json = serde_json::to_string(&scorn.faces[0].spell_effects).unwrap();
    assert!(
        scorn_json.contains("\"Named\":\"Xenagos Ascended\""),
        "expected Named(Xenagos Ascended) in {scorn_json}"
    );

    let grown = compile_single(
        "Grown from the Stump",
        "Sorcery",
        "Place exactly two cards named Hydra Head onto the battlefield from the Hydra's graveyard. If you can't, reveal cards from the top of the Hydra's library until you reveal a Head card. Put that card onto the battlefield and the rest into the Hydra's graveyard.",
    );
    assert!(
        grown.strictly_compiled,
        "errors: {:?}",
        grown.faces[0].errors
    );
    assert!(matches!(
        &grown.faces[0].spell_effects[0],
        Effect::ZoneOp {
            op: ZoneOpKind::MoveExact,
            count: Some(c),
            ..
        } if c.count == ValueExpr::Const(2) && !c.up_to && !c.any_number
    ));

    // Planechase closure (154/154 = 100%)
    let valor = compile_single(
        "Valor's Reach",
        "Plane — Kylem",
        "Whenever your team attacks with exactly two creatures, those creatures gain double strike until end of turn.",
    );
    assert!(
        valor.strictly_compiled,
        "errors: {:?}",
        valor.faces[0].errors
    );
    let Ability::Triggered { trigger, .. } = &valor.faces[0].abilities[0] else {
        panic!("expected triggered ability");
    };
    assert!(matches!(
        trigger.events[0],
        TriggerEvent::PlayerAttacksWith {
            player: PlayerRef::YourTeam,
            min_count: 2,
            ..
        }
    ));
    assert!(matches!(
        &trigger.intervening_if,
        Some(ConditionExpr::Compare {
            lhs,
            op: CompareOp::Eq,
            rhs,
        }) if **rhs == ValueExpr::Const(2)
            && matches!(
                lhs.as_ref(),
                ValueExpr::Count(flt)
                    if flt.controller == Some(spellwake_oracle_compiler::ast::ControllerRelation::YourTeam)
            )
    ));

    let glen = compile_single(
        "Glen Elendra",
        "Plane — Lorwyn",
        "At end of combat, you may exchange control of target creature you control that dealt combat damage to a player this combat and target creature that player controls.",
    );
    assert!(glen.strictly_compiled, "errors: {:?}", glen.faces[0].errors);
    let glen_json = serde_json::to_string(&glen.faces[0].abilities[0]).unwrap();
    assert!(
        glen_json.contains("DealtDamageToPlayerThisCombat"),
        "expected DealtDamageToPlayerThisCombat in {glen_json}"
    );

    let seedcore = compile_single(
        "Norn's Seedcore",
        "Plane — New Phyrexia",
        "Whenever chaos ensues, reveal cards from the top of your planar deck until you reveal a plane card. Planeswalk to it, except don't planeswalk away from any plane. Put the rest of the revealed cards on the bottom of your planar deck in any order.",
    );
    assert!(
        seedcore.strictly_compiled,
        "errors: {:?}",
        seedcore.faces[0].errors
    );
    let seedcore_json = serde_json::to_string(&seedcore.faces[0].abilities[0]).unwrap();
    assert!(
        seedcore_json.contains("\"PlaneswalkTo\"")
            && seedcore_json.contains("\"keep_current_planes\":true"),
        "expected PlaneswalkTo with keep_current_planes:true in {seedcore_json}"
    );

    let merging = compile_single(
        "Spatial Merging",
        "Phenomenon",
        "When you encounter Spatial Merging, reveal cards from the top of your planar deck until you reveal two plane cards. Simultaneously planeswalk to both of them. Put all other cards revealed this way on the bottom of your planar deck in any order.",
    );
    assert!(
        merging.strictly_compiled,
        "errors: {:?}",
        merging.faces[0].errors
    );
    let merging_json = serde_json::to_string(&merging.faces[0].abilities[0]).unwrap();
    assert!(
        merging_json.contains("\"PlaneswalkTo\"") && merging_json.contains("\"simultaneous\":true"),
        "expected PlaneswalkTo with simultaneous:true in {merging_json}"
    );

    let saulvinia = compile_single(
        "The Fertile Lands of Saulvinia",
        "Plane — Antausia",
        "Whenever chaos ensues, reveal cards from the top of your planar deck until you reveal a plane card. Chaos ensues on that plane. Then put all cards revealed this way on the bottom of your planar deck in any order.",
    );
    assert!(
        saulvinia.strictly_compiled,
        "errors: {:?}",
        saulvinia.faces[0].errors
    );
    let saulvinia_json = serde_json::to_string(&saulvinia.faces[0].abilities[0]).unwrap();
    assert!(
        saulvinia_json.contains("\"TriggerChaosOn\""),
        "expected TriggerChaosOn in {saulvinia_json}"
    );

    let pools = compile_single(
        "Pools of Becoming",
        "Plane — Bolas's Meditation Realm",
        "Whenever chaos ensues, reveal the top three cards of your planar deck. Each of the revealed cards' chaos abilities triggers. Then put the revealed cards on the bottom of your planar deck in any order.",
    );
    assert!(
        pools.strictly_compiled,
        "errors: {:?}",
        pools.faces[0].errors
    );
    let pools_json = serde_json::to_string(&pools.faces[0].abilities[0]).unwrap();
    assert!(
        pools_json.contains("\"TriggerChaosOn\""),
        "expected TriggerChaosOn in {pools_json}"
    );

    let fixed = compile_single(
        "Fixed Point in Time",
        "Phenomenon",
        "When you encounter Fixed Point in Time, until your next turn, if a player would planeswalk as a result of rolling the planar die, chaos ensues instead.",
    );
    assert!(
        fixed.strictly_compiled,
        "errors: {:?}",
        fixed.faces[0].errors
    );
    let fixed_json = serde_json::to_string(&fixed.faces[0].abilities[0]).unwrap();
    assert!(
        fixed_json.contains("PlaneswalkFromPlanarDieInstead"),
        "expected PlaneswalkFromPlanarDieInstead in {fixed_json}"
    );

    let chaotic = compile_single(
        "Chaotic Aether",
        "Phenomenon",
        "When you encounter Chaotic Aether, each blank roll of the planar die is a {CHAOS} roll until a player planeswalks away from a plane.",
    );
    assert!(
        chaotic.strictly_compiled,
        "errors: {:?}",
        chaotic.faces[0].errors
    );
    let chaotic_json = serde_json::to_string(&chaotic.faces[0].abilities[0]).unwrap();
    assert!(
        chaotic_json.contains("\"PlanarDieBlankIsChaos\"")
            && chaotic_json.contains("\"UntilAPlayerPlaneswalks\""),
        "expected PlanarDieBlankIsChaos + UntilAPlayerPlaneswalks in {chaotic_json}"
    );

    let talon = compile_single(
        "Talon Gates",
        "Plane — Dominaria",
        "Any time you could cast a sorcery, you may exile a nonland card from your hand with X time counters on it, where X is its mana value. If the exiled card doesn't have suspend, it gains suspend.",
    );
    assert!(
        talon.strictly_compiled,
        "errors: {:?}",
        talon.faces[0].errors
    );
    assert!(matches!(
        &talon.faces[0].statics[0],
        StaticAbility::SorcerySpeedSpecialAction {
            player: PlayerRef::You,
            body,
        } if body.len() >= 2
    ));

    let glimmervoid = compile_single(
        "Glimmervoid Basin",
        "Plane — Mirrodin",
        "Whenever a player casts an instant or sorcery spell with a single target, that player copies that spell for each other spell, permanent, card not on the battlefield, and/or player the spell could target. Each copy targets a different one of them.\nWhenever chaos ensues, choose target creature. Each player except that creature's controller creates a token that's a copy of that creature.",
    );
    assert!(
        glimmervoid.strictly_compiled,
        "errors: {:?}",
        glimmervoid.faces[0].errors
    );
    let glimmer_json = serde_json::to_string(&glimmervoid.faces[0].abilities).unwrap();
    assert!(
        glimmer_json.contains("\"AnyOfFilters\"")
            && glimmer_json.contains("\"NotInZone\"")
            && glimmer_json.contains("\"EachPlayerExcept\""),
        "expected AnyOfFilters + NotInZone + EachPlayerExcept in {glimmer_json}"
    );

    let metacrisis = compile_single(
        "Human—Time Lord Meta-Crisis",
        "Phenomenon",
        "When you encounter Human—Time Lord Meta-Crisis, each player chooses one or two creatures they control. Each player creates a token that's a copy of the first creature they chose, except it isn't legendary. Then each player who chose a second creature puts a number of +1/+1 counters on the token they created equal to the power of the second creature they chose.",
    );
    assert!(
        metacrisis.strictly_compiled,
        "errors: {:?}",
        metacrisis.faces[0].errors
    );
    let meta_json = serde_json::to_string(&metacrisis.faces[0].abilities[0]).unwrap();
    assert!(
        meta_json.contains("\"ChooseObjectsRange\"")
            && meta_json.contains("\"PlayerChoseOrdinalObject\""),
        "expected ChooseObjectsRange + PlayerChoseOrdinalObject in {meta_json}"
    );

    let two_streams = compile_single(
        "Two Streams Facility",
        "Plane — Apalapucia",
        "Whenever you planeswalk to Two Streams Facility and at the beginning of the first upkeep of the game, each player chooses green anchor or red waterfall.\nEach player who last chose green anchor may play an additional land during each of their turns.\nCreatures controlled by players who last chose red waterfall get +2/+0 and have haste.\nWhenever chaos ensues, each player who last chose green anchor chooses red waterfall, and vice versa.",
    );
    assert!(
        two_streams.strictly_compiled,
        "errors: {:?}",
        two_streams.faces[0].errors
    );
    let ts_json = serde_json::to_string(&two_streams.faces[0]).unwrap();
    assert!(
        ts_json.contains("\"FirstOfTheGame\"")
            && ts_json.contains("\"PlayerLastChoseNamedOption\"")
            && ts_json.contains("\"ControlledByPlayerWhoLastChose\"")
            && ts_json.contains("\"SwapNamedChoice\""),
        "expected full Two Streams Facility IR in {ts_json}"
    );
}

#[test]
fn wave3_dungeons_speed_and_coop_boss_event_primitives() {
    let undercity = compile_single(
        "Undercity",
        "Dungeon — Undercity",
        "You can't enter this dungeon unless you \"venture into Undercity.\"\nSecret Entrance — Search your library for a basic land card, reveal it, put it into your hand, then shuffle. (Leads to: Forge, Lost Well)\nForge — Put two +1/+1 counters on target creature. (Leads to: Trap!, Arena)",
    );
    assert!(
        undercity.strictly_compiled,
        "errors: {:?}",
        undercity.faces[0].errors
    );
    assert!(matches!(
        &undercity.faces[0].statics[0],
        StaticAbility::EnterDungeonOnlyVia(_)
    ));
    assert!(matches!(
        &undercity.faces[0].abilities[0],
        Ability::DungeonRoom { name, leads_to, body }
            if name == "Secret Entrance"
                && leads_to == &vec!["Forge".to_owned(), "Lost Well".to_owned()]
                && !body.is_empty()
    ));

    let speed = compile_single(
        "Start Your Engines!",
        "Card",
        "Whenever an opponent loses life during your turn, if your speed is 1 or greater, increase your speed by 1. Max speed is 4. This ability triggers only once each turn.",
    );
    assert!(
        speed.strictly_compiled,
        "errors: {:?}",
        speed.faces[0].errors
    );
    let speed_json = serde_json::to_string(&speed.faces[0].abilities[0]).unwrap();
    assert!(
        speed_json.contains("\"IncreaseSpeed\"") && speed_json.contains("\"MaxSpeed\":4"),
        "expected IncreaseSpeed + MaxSpeed(4) in {speed_json}"
    );

    let event = compile_single(
        "Event: Villain Infiltration",
        "Event",
        "As a team, the heroes choose a creature with the greatest power among creatures they control. Destroy it.",
    );
    assert!(
        event.strictly_compiled,
        "errors: {:?}",
        event.faces[0].errors
    );
    assert!(matches!(
        &event.faces[0].spell_effects[0],
        Effect::AsATeam(_)
    ));
}

#[test]
fn wave3_fail_closed_negative_cases() {
    // Unknown action inside `Any time you could cast a sorcery,` must fail closed.
    let bad_special = compile_single(
        "Bad Special Action",
        "Plane — Test",
        "Any time you could cast a sorcery, dance wildly.",
    );
    assert!(!bad_special.strictly_compiled);

    // Unknown dungeon entry phrase must fail closed.
    let bad_dungeon = compile_single(
        "Bad Dungeon",
        "Dungeon",
        "You can't enter this dungeon unless you \"dance into space.\"",
    );
    assert!(!bad_dungeon.strictly_compiled);

    // Non-numeric max speed must fail closed.
    let bad_speed = compile_single("Bad Speed", "Sorcery", "Max speed is banana.");
    assert!(!bad_speed.strictly_compiled);

    // Malformed `who last chose ...` without valid predicate must fail closed.
    let bad_last_chose = compile_single(
        "Bad Last Chose",
        "Plane — Test",
        "Each player who last chose green anchor dances.",
    );
    assert!(!bad_last_chose.strictly_compiled);

    // Unrecognized verb inside `As a team,` must fail closed.
    let bad_team = compile_single(
        "Event: Bad Team",
        "Event",
        "As a team, the heroes dance wildly.",
    );
    assert!(!bad_team.strictly_compiled);

    // Gibberish option labels in Wave 3 `who last chose` / `and vice versa` must fail closed.
    let bad_last_chose_static = compile_single(
        "Bad Last Chose Static",
        "Plane — Test",
        "Each player who last chose purple elephant may play an additional land during each of their turns.",
    );
    assert!(!bad_last_chose_static.strictly_compiled);

    let bad_last_chose_filter = compile_single(
        "Bad Last Chose Filter",
        "Plane — Test",
        "Creatures controlled by players who last chose flying banana get +2/+0.",
    );
    assert!(!bad_last_chose_filter.strictly_compiled);

    let bad_last_chose_swap = compile_single(
        "Bad Last Chose Swap",
        "Plane — Test",
        "Each player who last chose purple elephant chooses flying banana, and vice versa.",
    );
    assert!(!bad_last_chose_swap.strictly_compiled);

    // Non-canonical multi-word choice must not be matched by Wave 3 `ChooseNamedOptions`.
    let non_canonical_choice = compile_single(
        "Non-Canonical Choice",
        "Sorcery",
        "Target opponent chooses first strike or double strike.",
    );
    let nc_json = serde_json::to_string(&non_canonical_choice.faces[0]).unwrap();
    assert!(
        !nc_json.contains("ChooseNamedOptions"),
        "keyword pair must not be misparsed as ChooseNamedOptions: {nc_json}"
    );

    // `Each opponent except target opponent` must preserve `base: EachOpponent` (never widen to `EachPlayer`).
    let opp_except = compile_single(
        "Scoped Except",
        "Sorcery",
        "Each opponent except target opponent draws a card.",
    );
    assert!(
        opp_except.strictly_compiled,
        "errors: {:?}",
        opp_except.faces[0].errors
    );
    assert!(matches!(
        &opp_except.faces[0].spell_effects[0],
        Effect::ForEach {
            over: ForEachDomain::EachPlayerExcept {
                base: PlayerRef::EachOpponent,
                excluded: PlayerRef::TargetOpponent,
            },
            ..
        }
    ));

    // Player-headed `simultaneously planeswalk` must preserve `simultaneous: true`.
    let you_simul = compile_single(
        "You Simultaneous",
        "Sorcery",
        "You simultaneously planeswalk to both of them.",
    );
    assert!(
        you_simul.strictly_compiled,
        "errors: {:?}",
        you_simul.faces[0].errors
    );
    let you_simul_json = serde_json::to_string(&you_simul.faces[0].spell_effects).unwrap();
    assert!(
        you_simul_json.contains("\"PlaneswalkTo\"")
            && you_simul_json.contains("\"simultaneous\":true"),
        "expected simultaneous:true in {you_simul_json}"
    );

    // Malformed/empty dungeon rooms must fail closed.
    let empty_room_body = compile_single("Bad Dungeon 1", "Dungeon", "Trap! \u{2014} ");
    assert!(!empty_room_body.strictly_compiled);

    let empty_room_name = compile_single("Bad Dungeon 2", "Dungeon", " \u{2014} Draw a card.");
    assert!(!empty_room_name.strictly_compiled);
}

#[test]
fn wave4_boss_event_day_night_ante_conjure_contraptions_and_conspiracies() {
    // 1. PvE Boss/Event completion: DiscardTotal, CopyNextEvent, AdditionalCardPlayStatic, StartOfTurn
    let stratagem = compile_single(
        "Event: Krang's Stratagem",
        "Event",
        "As a team, the heroes discard a total of two cards.",
    );
    assert!(
        stratagem.strictly_compiled,
        "errors: {:?}",
        stratagem.faces[0].errors
    );
    let strat_json = serde_json::to_string(&stratagem.faces[0].spell_effects).unwrap();
    assert!(
        strat_json.contains("\"AsATeam\"") && strat_json.contains("\"DiscardTotal\""),
        "expected AsATeam + DiscardTotal in {strat_json}"
    );

    let baxter = compile_single(
        "Event: Baxter's Experiments",
        "Event",
        "Copy the next event the bosses play.",
    );
    assert!(
        baxter.strictly_compiled,
        "errors: {:?}",
        baxter.faces[0].errors
    );
    let baxter_json = serde_json::to_string(&baxter.faces[0].spell_effects).unwrap();
    assert!(
        baxter_json.contains("\"DelayedTrigger\"") && baxter_json.contains("\"Bosses\""),
        "expected DelayedTrigger for Bosses in {baxter_json}"
    );

    let krang = compile_single(
        "Krang, Dimension X Overlord",
        "Boss",
        "The bosses play an additional card each turn.\nAt the start of the Boss turn, the bosses lose 2 life.",
    );
    assert!(
        krang.strictly_compiled,
        "errors: {:?}",
        krang.faces[0].errors
    );
    assert!(matches!(
        &krang.faces[0].statics[0],
        StaticAbility::AdditionalCardPlayStatic { extra: 1, .. }
    ));
    let krang_trig_json = serde_json::to_string(&krang.faces[0].abilities[0]).unwrap();
    assert!(
        krang_trig_json.contains("\"StartOfTurn\"") && krang_trig_json.contains("\"Bosses\""),
        "expected StartOfTurn + Bosses in {krang_trig_json}"
    );

    // 2. CR 730 Day // Night
    let day = compile_single(
        "Day",
        "Card",
        "As it becomes day, transform all nightbound permanents.\nIf a player casts no spells during their own turn, it becomes night next turn.",
    );
    assert!(day.strictly_compiled, "errors: {:?}", day.faces[0].errors);
    assert!(matches!(
        &day.faces[0].statics[0],
        StaticAbility::OnDayNightTransition {
            becomes_night: false,
            body
        } if !body.is_empty()
    ));
    assert!(matches!(
        &day.faces[0].statics[1],
        StaticAbility::DayNightShiftRule {
            min_spells: None,
            max_spells: Some(0),
            becomes_night: true,
        }
    ));

    let night = compile_single(
        "Night",
        "Card",
        "As it becomes night, transform all daybound permanents.\nPermanents enter the battlefield nightbound.\nIf a player casts at least two spells during their own turn, it becomes day next turn.",
    );
    assert!(
        night.strictly_compiled,
        "errors: {:?}",
        night.faces[0].errors
    );
    assert!(matches!(
        &night.faces[0].statics[0],
        StaticAbility::OnDayNightTransition {
            becomes_night: true,
            ..
        }
    ));
    assert!(matches!(
        &night.faces[0].statics[1],
        StaticAbility::PermanentsEnterNightbound
    ));
    assert!(matches!(
        &night.faces[0].statics[2],
        StaticAbility::DayNightShiftRule {
            min_spells: Some(2),
            max_spells: None,
            becomes_night: false,
        }
    ));

    // 3. CR 407 Ante (`Demonic Attorney`, `Tempest Efreet`, `Darkpact`)
    let attorney = compile_single(
        "Demonic Attorney",
        "Sorcery",
        "Remove Demonic Attorney from your deck before playing if you're not playing for ante.\nEach player antes the top card of their library.",
    );
    assert!(
        attorney.strictly_compiled,
        "errors: {:?}",
        attorney.faces[0].errors
    );
    let att_json = serde_json::to_string(&attorney.faces[0].spell_effects).unwrap();
    assert!(
        att_json.contains("\"RemoveFromDeckUnlessPlayingForAnte\"")
            && att_json.contains("\"Ante\""),
        "expected ante deck rule + Ante zone op in {att_json}"
    );

    let efreet = compile_single(
        "Tempest Efreet",
        "Creature — Efreet",
        "Remove Tempest Efreet from your deck before playing if you're not playing for ante.\n{T}, Sacrifice Tempest Efreet: Target opponent may pay 10 life. If that player doesn't, they reveal a card at random from their hand. Exchange ownership of the revealed card and Tempest Efreet. Put the revealed card into your hand and Tempest Efreet from anywhere into that player's graveyard. This change in ownership is permanent.",
    );
    assert!(
        efreet.strictly_compiled,
        "errors: {:?}",
        efreet.faces[0].errors
    );
    let efreet_json = serde_json::to_string(&efreet.faces[0]).unwrap();
    assert!(
        efreet_json.contains("\"ExchangeOwnership\"")
            && efreet_json.contains("\"OwnershipChangePermanent\""),
        "expected ExchangeOwnership + OwnershipChangePermanent in {efreet_json}"
    );

    let darkpact = compile_single(
        "Darkpact",
        "Sorcery",
        "Remove Darkpact from your deck before playing if you're not playing for ante.\nYou own target card in the ante. Exchange that card with the top card of your library.",
    );
    assert!(
        darkpact.strictly_compiled,
        "errors: {:?}",
        darkpact.faces[0].errors
    );
    let dp_json = serde_json::to_string(&darkpact.faces[0].spell_effects).unwrap();
    assert!(
        dp_json.contains("\"ChangeOwnership\"") && dp_json.contains("\"ExchangeZones\""),
        "expected ChangeOwnership + ExchangeZones in {dp_json}"
    );

    // 4. Conjure + Perpetually (`Jet Collector`, `Perforator Crocodile`, `Pinchy McStingbutt`, `Pearl Collector`)
    let jet = compile_single(
        "Jet Collector",
        "Creature — Merfolk Scout",
        "At the beginning of your second main phase, if four or more cards are in your graveyard, conjure a card named Mox Jet into your hand. This ability triggers only once.",
    );
    assert!(jet.strictly_compiled, "errors: {:?}", jet.faces[0].errors);
    let jet_json = serde_json::to_string(&jet.faces[0].abilities[0]).unwrap();
    assert!(
        jet_json.contains("\"Conjure\"") && jet_json.contains("\"Mox Jet\""),
        "expected Conjure(Mox Jet) in {jet_json}"
    );

    let croc = compile_single(
        "Perforator Crocodile",
        "Creature — Crocodile",
        "When this creature enters, for each creature your opponents control, conjure a card named Stab Wound onto the battlefield attached to that creature.",
    );
    assert!(croc.strictly_compiled, "errors: {:?}", croc.faces[0].errors);
    let croc_json = serde_json::to_string(&croc.faces[0].abilities[0]).unwrap();
    assert!(
        croc_json.contains("\"Conjure\"")
            && croc_json.contains("\"Stab Wound\"")
            && croc_json.contains("\"attached_to\":{\"Anaphora\""),
        "expected Conjure attached_to in {croc_json}"
    );

    let pinchy = compile_single(
        "Pinchy McStingbutt",
        "Creature — Scorpion",
        "When Pinchy McStingbutt enters, conjure a card named Death of a Thousand Stings, Lethal Sting, or Stinging Shot at random into your hand and reveal it.",
    );
    assert!(
        pinchy.strictly_compiled,
        "errors: {:?}",
        pinchy.faces[0].errors
    );
    let pinchy_json = serde_json::to_string(&pinchy.faces[0].abilities[0]).unwrap();
    assert!(
        pinchy_json.contains("\"random\":true")
            && pinchy_json.contains("\"reveal\":true")
            && pinchy_json.contains("\"Lethal Sting\""),
        "expected random+reveal multi-name Conjure in {pinchy_json}"
    );

    let pearl = compile_single(
        "Pearl Collector",
        "Creature — Human Warlock",
        "{2}{W}: Another target creature perpetually gains lifelink.",
    );
    assert!(
        pearl.strictly_compiled,
        "errors: {:?}",
        pearl.faces[0].errors
    );
    let pearl_json = serde_json::to_string(&pearl.faces[0].abilities[0]).unwrap();
    assert!(
        pearl_json.contains("\"Perpetually\""),
        "expected Duration::Perpetually in {pearl_json}"
    );

    // 5. Contraptions (`Incite Insight`, `Steamflogger of the Month`, `Cogmentor`)
    let incite = compile_single("Incite Insight", "Sorcery", "Assemble X Contraptions.");
    assert!(
        incite.strictly_compiled,
        "errors: {:?}",
        incite.faces[0].errors
    );
    let incite_json = serde_json::to_string(&incite.faces[0].spell_effects).unwrap();
    assert!(
        incite_json.contains("\"AssembleContraptions\""),
        "expected AssembleContraptions in {incite_json}"
    );

    let steam = compile_single(
        "Steamflogger of the Month",
        "Creature — Goblin Rigger",
        "When this creature enters, it assembles a Contraption for each Contraption you control.",
    );
    assert!(
        steam.strictly_compiled,
        "errors: {:?}",
        steam.faces[0].errors
    );
    let steam_json = serde_json::to_string(&steam.faces[0].abilities[0]).unwrap();
    assert!(
        steam_json.contains("\"AssembleContraptions\""),
        "expected ObjectMutation::AssembleContraptions in {steam_json}"
    );

    let cog = compile_single(
        "Cogmentor",
        "Creature — Goblin Rigger",
        "{T}: Reassemble target Contraption you control.",
    );
    assert!(cog.strictly_compiled, "errors: {:?}", cog.faces[0].errors);
    let cog_json = serde_json::to_string(&cog.faces[0].abilities[0]).unwrap();
    assert!(
        cog_json.contains("\"ReassembleContraption\""),
        "expected ReassembleContraption in {cog_json}"
    );

    // 6. Conspiracies, Rules Lawyer, Triple Strike, Old Fogey
    let bond = compile_single(
        "Summoner's Bond",
        "Conspiracy",
        "Double agenda\nWhenever you cast a creature spell with one of the chosen names, you may search your library for a creature card with the other chosen name, reveal it, put it into your hand, then shuffle.",
    );
    assert!(bond.strictly_compiled, "errors: {:?}", bond.faces[0].errors);
    let bond_json = serde_json::to_string(&bond.faces[0].abilities[0]).unwrap();
    assert!(
        bond_json.contains("\"HasOneOfChosenNames\"")
            && bond_json.contains("\"HasOtherChosenName\""),
        "expected HasOneOfChosenNames + HasOtherChosenName in {bond_json}"
    );

    let power_play = compile_single(
        "Power Play",
        "Conspiracy",
        "You are the starting player. If multiple players would be the starting player, one of those players is chosen at random.",
    );
    assert!(
        power_play.strictly_compiled,
        "errors: {:?}",
        power_play.faces[0].errors
    );
    let lawyer = compile_single(
        "Rules Lawyer",
        "Artifact Creature — Cyborg Advisor",
        "State-based actions don't apply to you or other permanents you control.",
    );
    assert!(
        lawyer.strictly_compiled,
        "errors: {:?}",
        lawyer.faces[0].errors
    );
    assert!(matches!(
        &lawyer.faces[0].statics[0],
        StaticAbility::StateBasedActionsDontApply {
            player: PlayerRef::You,
            filter: Some(_),
        }
    ));

    let three_headed = compile_single(
        "Three-Headed Goblin",
        "Creature — Goblin Mutant",
        "Triple strike",
    );
    assert!(
        three_headed.strictly_compiled,
        "errors: {:?}",
        three_headed.faces[0].errors
    );
}

#[test]
fn wave4_fail_closed_negative_cases() {
    // Conjure missing destination zone must fail closed.
    let bad_conjure = compile_single(
        "Bad Conjure",
        "Sorcery",
        "Conjure a card named Lightning Bolt.",
    );
    assert!(!bad_conjure.strictly_compiled);

    // Invalid day/night state must fail closed.
    let bad_day_night = compile_single(
        "Bad Day Night",
        "Card",
        "As it becomes twilight, transform all nightbound permanents.",
    );
    assert!(!bad_day_night.strictly_compiled);

    // Trailing garbage after Power Play starting-player rule must fail closed.
    let bad_power_play = compile_single(
        "Bad Power Play",
        "Conspiracy",
        "You are the starting player. Dance wildly.",
    );
    assert!(!bad_power_play.strictly_compiled);

    // Single-number opening hand choice must fail closed (needs at least 2 choices).
    let bad_ploy = compile_single(
        "Bad Ploy",
        "Conspiracy",
        "Before drawing your opening hand, choose 1.",
    );
    assert!(!bad_ploy.strictly_compiled);

    // Assemble non-Contraption noun must fail closed.
    let bad_assemble = compile_single("Bad Assemble", "Sorcery", "Assemble two Bananas.");
    assert!(!bad_assemble.strictly_compiled);

    // Conjure with malformed `attached to` target must fail closed (not silently drop `attached to`).
    let bad_conjure_attach = compile_single(
        "Bad Conjure Attach",
        "Sorcery",
        "Conjure a card named Stab Wound onto the battlefield attached to banana.",
    );
    assert!(!bad_conjure_attach.strictly_compiled);

    // Permanent-initiated reassemble must preserve the assembler subject on the IR.
    let nanny = compile_single(
        "Suspicious Nanny",
        "Creature — Human Rigger",
        "Whenever Suspicious Nanny deals combat damage to a player, it reassembles target Contraption that player controls.",
    );
    assert!(
        nanny.strictly_compiled,
        "errors: {:?}",
        nanny.faces[0].errors
    );
    let nanny_json = serde_json::to_string(&nanny.faces[0].abilities[0]).unwrap();
    assert!(
        nanny_json.contains("\"ReassembleContraption\"")
            && nanny_json.contains("\"assembler\":{\"Anaphora\":\"It\"}"),
        "expected ReassembleContraption preserving assembler subject in {nanny_json}"
    );
}

#[test]
fn wave5_attractions_sea_monsters_and_ring_bearer() {
    let centrifuge = compile_single(
        "Centrifuge",
        "Artifact — Attraction",
        "Visit — Each player draws a card from the library of the player to their right. You create three Treasure tokens.",
    );
    assert!(
        centrifuge.strictly_compiled,
        "errors: {:?}",
        centrifuge.faces[0].errors
    );
    let cent_json = serde_json::to_string(&centrifuge.faces[0].abilities[0]).unwrap();
    assert!(
        cent_json.contains("\"PlayerToRight\""),
        "expected ZoneOwner::PlayerToRight in {cent_json}"
    );

    let blastronauts = compile_single(
        "Goblin Blastronauts",
        "Creature — Goblin Employee",
        "When this creature enters, open an Attraction.\nWhenever you roll a 6, you may copy the spell, ability, or Attraction visit that caused you to roll that die. You may choose new targets for the copy.",
    );
    assert!(
        blastronauts.strictly_compiled,
        "errors: {:?}",
        blastronauts.faces[0].errors
    );
    let blast_json = serde_json::to_string(&blastronauts.faces[0].abilities[1]).unwrap();
    assert!(
        blast_json.contains("\"OrAttractionVisit\"") && blast_json.contains("\"CausedDieRoll\""),
        "expected OrAttractionVisit + CausedDieRoll in {blast_json}"
    );

    let gallery = compile_single(
        "Gallery of Legends",
        "Artifact — Attraction",
        "Visit — Exile cards from the top of your library until you exile a nonland card, then choose a legendary creature card name with the same mana value as that card. Create a token that's a copy of the card with the chosen name. That token gains haste. Exile it at the beginning of the next end step.",
    );
    assert!(
        gallery.strictly_compiled,
        "errors: {:?}",
        gallery.faces[0].errors
    );
    let gal_json = serde_json::to_string(&gallery.faces[0].abilities[0]).unwrap();
    assert!(
        gal_json.contains("\"ChooseFilteredCardName\""),
        "expected ChooseFilteredCardName in {gal_json}"
    );

    let noble = compile_single(
        "The Noble Serpent",
        "Legendary Creature — Serpent Noble",
        "At the beginning of your first upkeep, if \"The Ignoble Serpent\" is in your command zone, mill four cards.\nAt the beginning of your end step, return target sea monster creature card from your graveyard to the battlefield.",
    );
    assert!(
        noble.strictly_compiled,
        "errors: {:?}",
        noble.faces[0].errors
    );
    let noble_json = serde_json::to_string(&noble.faces[0].abilities).unwrap();
    assert!(
        noble_json.contains("\"The Ignoble Serpent\"")
            && noble_json.contains("\"CommandZone\"")
            && noble_json.contains("\"Kraken\"")
            && noble_json.contains("\"Whale\"")
            && noble_json.contains("\"subtypes_match_any\":true"),
        "expected command zone + OR sea monster batch in {noble_json}"
    );

    let ring = compile_single(
        "The Ring",
        "Emblem",
        "Your Ring-bearer is legendary and can't be blocked by creatures with greater power.\nWhenever your Ring-bearer attacks, draw a card, then discard a card.\nWhenever your Ring-bearer becomes blocked by a creature, that creature's controller sacrifices it at end of combat.\nWhenever your Ring-bearer deals combat damage to a player, each opponent loses 3 life.",
    );
    assert!(ring.strictly_compiled, "errors: {:?}", ring.faces[0].errors);
    assert_eq!(ring.faces[0].statics.len(), 1);
    assert_eq!(ring.faces[0].abilities.len(), 3);
}

#[test]
fn wave5_black_border_imprison_conspiracy_and_subgames() {
    let imprison = compile_single(
        "Imprison",
        "Enchantment — Aura",
        "Enchant creature\nWhenever a player activates an ability of enchanted creature with {T} in its activation cost that isn't a mana ability, you may pay {1}. If you do, counter that ability. If you don't, destroy this Aura.\nWhenever enchanted creature attacks or blocks, you may pay {1}. If you do, tap the creature, remove it from combat, and creatures it was blocking that had become blocked by only that creature this combat become unblocked. If you don't, destroy this Aura.",
    );
    assert!(
        imprison.strictly_compiled,
        "errors: {:?}",
        imprison.faces[0].errors
    );
    let imp_json = serde_json::to_string(&imprison.faces[0].abilities[0]).unwrap();
    assert!(
        imp_json.contains("\"ActivateAbilityWithTap\"")
            && imp_json.contains("\"non_mana_only\":true"),
        "expected ActivateAbilityWithTap in {imp_json}"
    );

    let worldknit = compile_single(
        "Worldknit",
        "Conspiracy",
        "As long as every card in your card pool started the game in your library or in the command zone, lands you control have \"{T}: Add one mana of any color.\"",
    );
    assert!(
        worldknit.strictly_compiled,
        "errors: {:?}",
        worldknit.faces[0].errors
    );
    let wk_json = serde_json::to_string(&worldknit.faces[0].statics[0]).unwrap();
    assert!(
        wk_json.contains("\"EveryCardInPoolStartedInLibraryOrCommandZone\""),
        "expected EveryCardInPoolStartedInLibraryOrCommandZone in {wk_json}"
    );

    let backup = compile_single(
        "Backup Plan",
        "Conspiracy",
        "Draw an additional hand of seven cards as the game begins. Before taking mulligans, shuffle all but one of your hands into your library.",
    );
    assert!(
        backup.strictly_compiled,
        "errors: {:?}",
        backup.faces[0].errors
    );
    assert!(matches!(
        &backup.faces[0].statics[0],
        StaticAbility::AdditionalOpeningHand {
            cards: 7,
            shuffle_unkept_before_mulligans: true,
        }
    ));

    let shahrazad = compile_single(
        "Shahrazad",
        "Sorcery",
        "Players play a Magic subgame, using their libraries as their decks. Each player who doesn't win the subgame loses half their life, rounded up.",
    );
    assert!(
        shahrazad.strictly_compiled,
        "errors: {:?}",
        shahrazad.faces[0].errors
    );
    let shah_json = serde_json::to_string(&shahrazad.faces[0].spell_effects).unwrap();
    assert!(
        shah_json.contains("\"PlaySubgame\"") && shah_json.contains("\"EachSubgameNonWinner\""),
        "expected PlaySubgame + EachSubgameNonWinner in {shah_json}"
    );

    let countdown = compile_single(
        "The Countdown Is at One",
        "Sorcery",
        "Players play a Magic subgame, starting at 1 life and using their libraries as their decks. For the rest of the main game, if a source would deal damage to a player who didn't win the subgame, it deals double that damage to that player instead.",
    );
    assert!(
        countdown.strictly_compiled,
        "errors: {:?}",
        countdown.faces[0].errors
    );
    let cd_json = serde_json::to_string(&countdown.faces[0].spell_effects).unwrap();
    assert!(
        cd_json.contains("\"ForTheRestOfTheMainGame\"") && cd_json.contains("\"SubgameNonWinner\""),
        "expected ForTheRestOfTheMainGame + SubgameNonWinner in {cd_json}"
    );
}

#[test]
fn wave5_reroll_dice_and_contraption_primitives() {
    let pippa = compile_single(
        "Pippa, Duchess of Dice",
        "Legendary Creature — Human Noble",
        "{2}{G}, {T}: Roll a six-sided die. It becomes a green Die creature token with power and toughness each equal to its result.\n{2}{U}, {T}: Reroll any die.",
    );
    assert!(
        pippa.strictly_compiled,
        "errors: {:?}",
        pippa.faces[0].errors
    );
    let pippa_json = serde_json::to_string(&pippa.faces[0].abilities).unwrap();
    assert!(
        pippa_json.contains("\"DieBecomesCreatureToken\"") && pippa_json.contains("\"RerollDie\""),
        "expected DieBecomesCreatureToken + RerollDie in {pippa_json}"
    );

    let boomflinger = compile_single(
        "Boomflinger",
        "Artifact — Contraption",
        "Whenever you crank this Contraption, roll two six-sided dice. This Contraption deals damage to target player or planeswalker equal to the difference between those results.",
    );
    assert!(
        boomflinger.strictly_compiled,
        "errors: {:?}",
        boomflinger.faces[0].errors
    );
    let boom_json = serde_json::to_string(&boomflinger.faces[0].abilities[0]).unwrap();
    assert!(
        boom_json.contains("\"DifferenceBetween\"")
            && boom_json.contains("\"DieRollResultIndex\":1")
            && boom_json.contains("\"DieRollResultIndex\":2"),
        "expected DifferenceBetween(DieRollResultIndex(1), DieRollResultIndex(2)) in {boom_json}"
    );

    let clock = compile_single(
        "Clock of DOOOOOOOOOOOOM!",
        "Artifact",
        "{4}, {T}: Move the CRANK! counter to your Contraption deck's next sprocket and crank any number of that sprocket's Contraptions.",
    );
    assert!(
        clock.strictly_compiled,
        "errors: {:?}",
        clock.faces[0].errors
    );
    let clock_json = serde_json::to_string(&clock.faces[0].abilities[0]).unwrap();
    assert!(
        clock_json.contains("\"AdvanceCrankAndCrank\""),
        "expected AdvanceCrankAndCrank in {clock_json}"
    );

    let bowling = compile_single(
        "Goblin Bowling Team",
        "Creature — Goblin",
        "If this creature would deal damage to a permanent or player, it deals that much damage plus the result of a six-sided die roll to that permanent or player instead.",
    );
    assert!(
        bowling.strictly_compiled,
        "errors: {:?}",
        bowling.faces[0].errors
    );
    let bowl_json = serde_json::to_string(&bowling.faces[0].replacements[0]).unwrap();
    assert!(
        bowl_json.contains("\"FreshDieRoll\"")
            && bowl_json.contains("\"sides\":6")
            && bowl_json.contains("\"any_permanent\":true")
            && bowl_json.contains("\"AnyPlayer\""),
        "expected FreshDieRoll preserving target permanent-or-player in {bowl_json}"
    );

    let clam = compile_single(
        "Clam-I-Am",
        "Creature — Clamfolk",
        "If an opponent rolls a 3 on a six-sided die, you may reroll that die.",
    );
    assert!(clam.strictly_compiled, "errors: {:?}", clam.faces[0].errors);
    let clam_json = serde_json::to_string(&clam.faces[0].replacements[0]).unwrap();
    assert!(
        clam_json.contains("\"RerollDieResult\"")
            && clam_json.contains("\"player\":\"AnyOpponent\"")
            && clam_json.contains("\"reroller\":\"You\""),
        "expected RerollDieResult preserving distinct player and reroller in {clam_json}"
    );

    let jail = compile_single(
        "GO TO JAIL",
        "Enchantment",
        "When this enchantment enters, exile target creature an opponent controls until this enchantment leaves the battlefield.\nAt the beginning of the upkeep of the exiled card's owner, that player rolls two six-sided dice. If they roll doubles, sacrifice this enchantment.",
    );
    assert!(jail.strictly_compiled, "errors: {:?}", jail.faces[0].errors);
    let jail_json = serde_json::to_string(&jail.faces[0].abilities[1]).unwrap();
    assert!(
        jail_json.contains("\"ExiledCardOwner\"")
            && jail_json.contains("\"PlayerCheck\"")
            && jail_json.contains("\"RolledDoubles\""),
        "expected ExiledCardOwner + PlayerCheck(RolledDoubles) in {jail_json}"
    );
}

#[test]
fn wave5_augment_host_combine_and_silver_border_keywords() {
    let humming = compile_single(
        "Humming-",
        "Creature — Bird",
        "Flying\nWhenever you attack with two or more creatures,\nAugment {3}{W} ({3}{W}, Reveal this card from your hand: Combine it with target host. Augment only as a sorcery.)",
    );
    assert!(
        humming.strictly_compiled,
        "errors: {:?}",
        humming.faces[0].errors
    );
    assert!(matches!(
        &humming.faces[0].abilities[0],
        Ability::AugmentTriggerHeader(_)
    ));

    let steam = compile_single(
        "Steam-Powered",
        "Artifact Creature — Construct",
        "{5}:\nAugment {4}",
    );
    assert!(
        steam.strictly_compiled,
        "errors: {:?}",
        steam.faces[0].errors
    );
    assert!(matches!(
        &steam.faces[0].abilities[0],
        Ability::AugmentActivatedHeader(_)
    ));

    let turkey = compile_single(
        "Strutting Turkey",
        "Host Creature — Bird",
        "When this creature enters,\nexile target creature card with mana value 2 or less from your graveyard. If it has augment, combine it with a host you control. Otherwise, put it onto the battlefield.",
    );
    assert!(
        turkey.strictly_compiled,
        "errors: {:?}",
        turkey.faces[0].errors
    );
    let turkey_json = serde_json::to_string(&turkey.faces[0].abilities[0]).unwrap();
    assert!(
        turkey_json.contains("\"CombineWithHost\""),
        "expected CombineWithHost in {turkey_json}"
    );

    let earl = compile_single(
        "Earl of Squirrel",
        "Creature — Squirrel Noble Advisor",
        "Squirrellink\nCreature tokens you control are Squirrels in addition to their other creature types.\nOther Squirrels you control get +1/+1.",
    );
    assert!(earl.strictly_compiled, "errors: {:?}", earl.faces[0].errors);
    let earl_json = serde_json::to_string(&earl.faces[0].keywords).unwrap();
    assert!(
        earl_json.contains("\"Squirrellink\""),
        "expected Squirrellink in {earl_json}"
    );
}

#[test]
fn wave5_fail_closed_negative_cases() {
    // Non-Augment card with empty trigger body MUST still fail closed.
    let bad_empty_trigger = compile_single(
        "Bad Trigger",
        "Creature — Human",
        "When this creature enters,",
    );
    assert!(!bad_empty_trigger.strictly_compiled);

    // Non-Augment card with empty activated cost header MUST still fail closed.
    let bad_empty_activated = compile_single("Bad Activated", "Artifact", "{5}:");
    assert!(!bad_empty_activated.strictly_compiled);

    // Malformed subgame without libraries or starting life MUST fail closed.
    let bad_subgame = compile_single(
        "Bad Subgame",
        "Sorcery",
        "Players play a Magic subgame in outer space.",
    );
    assert!(!bad_subgame.strictly_compiled);

    // Malformed reroll target MUST fail closed.
    let bad_reroll = compile_single("Bad Reroll", "Instant", "Reroll target banana.");
    assert!(!bad_reroll.strictly_compiled);

    // Trailing garbage after Backup Plan MUST fail closed.
    let bad_backup = compile_single(
        "Bad Backup",
        "Conspiracy",
        "Draw an additional hand of seven cards as the game begins. Dance wildly.",
    );
    assert!(!bad_backup.strictly_compiled);

    // Malformed `Before taking mulligans` clause on Backup Plan MUST fail closed.
    let bad_backup_mull = compile_single(
        "Bad Backup Mull",
        "Conspiracy",
        "Draw an additional hand of seven cards as the game begins. Before taking mulligans, .",
    );
    assert!(!bad_backup_mull.strictly_compiled);

    // Extra qualifier on Do-It-Yourself Seraph exiled-card filter MUST fail closed.
    let bad_seraph = compile_single(
        "Bad Seraph",
        "Artifact Creature — Angel",
        "This creature has the text box of each red card exiled with this creature in addition to its own.",
    );
    assert!(!bad_seraph.strictly_compiled);
}

#[test]
fn wave6_augment_host_combine_and_black_border_primitives() {
    let grusilda = compile_single(
        "Grusilda, Monster Masher",
        "Legendary Creature — Zombie Villain",
        "Combined, enchanted, and equipped creatures you control have menace.\n{3}{B}{R}, {T}: Put two target creature cards from graveyards onto the battlefield combined into one creature under your control.",
    );
    assert!(
        grusilda.strictly_compiled,
        "errors: {:?}",
        grusilda.faces[0].errors
    );
    let grusilda_json = serde_json::to_string(&grusilda.faces[0]).unwrap();
    assert!(
        grusilda_json.contains("\"combined_into_one\":true"),
        "expected combined_into_one in {grusilda_json}"
    );

    let julius = compile_single(
        "Dr. Julius Jumblemorph",
        "Legendary Creature",
        "Dr. Julius Jumblemorph is every creature type (even if this card isn't on the battlefield).\nWhenever a host you control enters, you may search your library and/or graveyard for a card with augment and combine it with that host. If you search your library this way, shuffle.",
    );
    assert!(
        julius.strictly_compiled,
        "errors: {:?}",
        julius.faces[0].errors
    );
    let julius_json = serde_json::to_string(&julius.faces[0]).unwrap();
    assert!(
        julius_json.contains("\"CombineWithHost\""),
        "expected CombineWithHost in {julius_json}"
    );

    let success = compile_single(
        "Success!",
        "Instant",
        "Target creature gets +2/+2 until end of turn. If it's a host or has augment, it gains lifelink until end of turn.",
    );
    assert!(
        success.strictly_compiled,
        "errors: {:?}",
        success.faces[0].errors
    );
    let success_json = serde_json::to_string(&success.faces[0]).unwrap();
    assert!(
        success_json.contains("\"Augment\"") && success_json.contains("\"Or\""),
        "expected compositional Or(host, Augment) in {success_json}"
    );

    let pony = compile_single(
        "Ordinary Pony",
        "Host Creature — Horse",
        "When this creature enters, you may exile target non-Horse creature you control that wasn't put onto the battlefield with this ability this turn, then return it to the battlefield under its owner's control.",
    );
    assert!(pony.strictly_compiled, "errors: {:?}", pony.faces[0].errors);
    let pony_json = serde_json::to_string(&pony.faces[0]).unwrap();
    assert!(
        pony_json.contains("\"NotPutOntoBattlefieldWithThisAbilityThisTurn\""),
        "expected NotPutOntoBattlefieldWithThisAbilityThisTurn in {pony_json}"
    );

    let second_city = compile_single(
        "Second City",
        "Land — Town",
        "{T}: Add {C}.\n{T}: Add one mana of any color. Spend this mana only to cast your second spell in a turn. When that mana is spent, create a Deep Dish Pizza token.",
    );
    assert!(
        second_city.strictly_compiled,
        "errors: {:?}",
        second_city.faces[0].errors
    );
    let sc_json = serde_json::to_string(&second_city.faces[0]).unwrap();
    assert!(
        sc_json.contains("\"CastNthSpellInTurn\":2")
            && sc_json.contains("\"ThatManaIsSpent\"")
            && sc_json.contains("\"DeepDishPizza\""),
        "expected CastNthSpellInTurn(2) + ThatManaIsSpent + DeepDishPizza in {sc_json}"
    );

    let khonshu = compile_single(
        "Temple of Khonshu",
        "Land",
        "This land enters tapped unless you control a Dimension.\n{T}: Add {W} or {B}.",
    );
    assert!(
        khonshu.strictly_compiled,
        "errors: {:?}",
        khonshu.faces[0].errors
    );
    let khonshu_json = serde_json::to_string(&khonshu.faces[0]).unwrap();
    assert!(
        khonshu_json.contains("\"Dimension\""),
        "expected Dimension subtype in {khonshu_json}"
    );

    let ninja = compile_single(
        "Masterful Ninja",
        "Creature — Troll Ninja",
        "Haste\nReveal this card from your hand: Masterful Ninja is on the battlefield and in your hand until end of turn.\n{1}{B}: This creature gets +1/+1 until end of turn.",
    );
    assert!(
        ninja.strictly_compiled,
        "errors: {:?}",
        ninja.faces[0].errors
    );
    let ninja_json = serde_json::to_string(&ninja.faces[0]).unwrap();
    assert!(
        ninja_json.contains("\"SimultaneousZones\""),
        "expected SimultaneousZones in {ninja_json}"
    );

    let bodies = compile_single(
        "Over My Dead Bodies",
        "Enchantment",
        "Creature cards in graveyards can attack and block as though they were on the battlefield, can block or be blocked only by creature cards in graveyards, are Zombies in addition to their other types, and have undeathtouch.\nCreature cards in your graveyard have haste.",
    );
    assert!(
        bodies.strictly_compiled,
        "errors: {:?}",
        bodies.faces[0].errors
    );
    let bodies_json = serde_json::to_string(&bodies.faces[0]).unwrap();
    assert!(
        bodies_json.contains("\"CanAttackAndBlockAsThoughOnBattlefield\"")
            && bodies_json.contains("\"CanBlockOrBeBlockedOnlyBy\"")
            && bodies_json.contains("\"Undeathtouch\""),
        "expected Over My Dead Bodies IR in {bodies_json}"
    );

    let vortex = compile_single(
        "Yet Another Aether Vortex",
        "Enchantment",
        "All creatures have haste.\nPlayers play with the top card of their libraries revealed.\nNoninstant, nonsorcery cards on top of a library are on the battlefield under their owner's control in addition to being in that library.",
    );
    assert!(
        vortex.strictly_compiled,
        "errors: {:?}",
        vortex.faces[0].errors
    );
    let vortex_json = serde_json::to_string(&vortex.faces[0]).unwrap();
    assert!(
        vortex_json.contains("\"OnTopOfLibrary\"")
            && vortex_json.contains("\"AlsoOnBattlefieldUnderOwnersControl\""),
        "expected OnTopOfLibrary + AlsoOnBattlefieldUnderOwnersControl in {vortex_json}"
    );

    let busybody = compile_single(
        "Graveyard Busybody",
        "Creature — Human Spy",
        "All graveyards are also your graveyards.\nGraveyard Busybody's power and toughness are each equal to the number of cards with flavor text in your graveyards.",
    );
    assert!(
        busybody.strictly_compiled,
        "errors: {:?}",
        busybody.faces[0].errors
    );
    let busybody_json = serde_json::to_string(&busybody.faces[0]).unwrap();
    assert!(
        busybody_json.contains("\"AllGraveyardsAreAlsoYours\"")
            && busybody_json.contains("\"HasFlavorText\":true"),
        "expected AllGraveyardsAreAlsoYours + HasFlavorText(true) in {busybody_json}"
    );

    let bicycle = compile_single(
        "Bicycle Elemental",
        "Artifact Creature — Elemental",
        "As this creature enters, choose a word.\nEach card in your hand with the chosen word in its name, type line, and/or rules text has cycling {2}.\nWhenever you cycle a card, put a +1/+1 counter on this creature.",
    );
    assert!(
        bicycle.strictly_compiled,
        "errors: {:?}",
        bicycle.faces[0].errors
    );
    let bicycle_json = serde_json::to_string(&bicycle.faces[0]).unwrap();
    assert!(
        bicycle_json.contains("\"Word\"") && bicycle_json.contains("\"HasChosenWordInText\""),
        "expected Word + HasChosenWordInText in {bicycle_json}"
    );

    let discord = compile_single(
        "Discord, Lord of Disharmony",
        "Legendary Creature — Chimera",
        "Flying\nAt the beginning of your end step, choose a random nonland Magic card name. Until your next end step, you may cast a copy of a spell with that name, and mana of any type can be spent to cast it. If you cast a spell this way, copy this ability if Discord is on the battlefield.",
    );
    assert!(
        discord.strictly_compiled,
        "errors: {:?}",
        discord.faces[0].errors
    );
    let discord_json = serde_json::to_string(&discord.faces[0]).unwrap();
    assert!(
        discord_json.contains("\"ChooseRandomCardName\"")
            && discord_json.contains("\"CastCopyOfNamedSpell\"")
            && discord_json.contains("\"ThisAbility\""),
        "expected ChooseRandomCardName + CastCopyOfNamedSpell + ThisAbility in {discord_json}"
    );
}

#[test]
fn wave6_half_values_playtest_next_game_and_bounty_primitives() {
    let saute = compile_single("Sauté", "Instant", "Sauté deals 3½ damage to any target.");
    assert!(
        saute.strictly_compiled,
        "errors: {:?}",
        saute.faces[0].errors
    );
    let saute_json = serde_json::to_string(&saute.faces[0]).unwrap();
    assert!(
        saute_json.contains("\"HalfUnits\":7"),
        "expected HalfUnits(7) in {saute_json}"
    );

    let supersize = compile_single(
        "Supersize",
        "Instant",
        "Target creature gets +3½/+3½ until end of turn.",
    );
    assert!(
        supersize.strictly_compiled,
        "errors: {:?}",
        supersize.faces[0].errors
    );
    let supersize_json = serde_json::to_string(&supersize.faces[0]).unwrap();
    assert!(
        supersize_json.contains("\"HalfUnits\":7"),
        "expected PtDelta::HalfUnits(7) in {supersize_json}"
    );

    let cheap_ass = compile_single(
        "Cheap Ass",
        "Creature — Donkey Townsfolk",
        "Spells you cast cost {½} less to cast.",
    );
    assert!(
        cheap_ass.strictly_compiled,
        "errors: {:?}",
        cheap_ass.faces[0].errors
    );
    let ca_json = serde_json::to_string(&cheap_ass.faces[0]).unwrap();
    assert!(
        ca_json.contains("\"HalfGeneric\""),
        "expected ManaSymbol::HalfGeneric in {ca_json}"
    );

    let bosom = compile_single(
        "Bosom Buddy",
        "Creature — Elephant Townsfolk",
        "Whenever you cast a spell, you may gain ½ life for each word in that spell's name.",
    );
    assert!(
        bosom.strictly_compiled,
        "errors: {:?}",
        bosom.faces[0].errors
    );
    let bosom_json = serde_json::to_string(&bosom.faces[0]).unwrap();
    assert!(
        bosom_json.contains("\"HalfUnits\":1") && bosom_json.contains("\"WordsInName\""),
        "expected HalfUnits(1) + WordsInName in {bosom_json}"
    );

    let double_take = compile_single(
        "Double Take",
        "Sorcery",
        "Target opponent reveals their hand. At the beginning of the first upkeep in your next game with that player, you draw two cards.",
    );
    assert!(
        double_take.strictly_compiled,
        "errors: {:?}",
        double_take.faces[0].errors
    );
    let dt_json = serde_json::to_string(&double_take.faces[0]).unwrap();
    assert!(
        dt_json.contains("\"FirstInNextGameWith\":\"ThatPlayer\""),
        "expected FirstInNextGameWith(ThatPlayer) in {dt_json}"
    );

    let turtle = compile_single(
        "Patient Turtle",
        "Creature — Turtle",
        "Patient Turtle enters with two +1/+1 counters on it if you didn't go first this game.",
    );
    assert!(
        turtle.strictly_compiled,
        "errors: {:?}",
        turtle.faces[0].errors
    );
    let turtle_json = serde_json::to_string(&turtle.faces[0]).unwrap();
    assert!(
        turtle_json.contains("\"WasStartingPlayer\""),
        "expected WasStartingPlayer in {turtle_json}"
    );

    let lich = compile_single(
        "Everlasting Lich",
        "Creature — Zombie",
        "Everlasting Lich can't block.\nEverlasting Lich can't die.",
    );
    assert!(lich.strictly_compiled, "errors: {:?}", lich.faces[0].errors);
    let lich_json = serde_json::to_string(&lich.faces[0]).unwrap();
    assert!(
        lich_json.contains("\"CantDie\""),
        "expected CantDie in {lich_json}"
    );

    let compleat = compile_single(
        "You Compleat Me",
        "Sorcery",
        "If your life total is greater than 10, it becomes 10. For the rest of the game, your maximum life total is 10. You get an emblem with \"Pay 2 life: Add one mana of any color\" and \"At the beginning of your upkeep, you draw a card and you lose 1 life.\"",
    );
    assert!(
        compleat.strictly_compiled,
        "errors: {:?}",
        compleat.faces[0].errors
    );
    let compleat_json = serde_json::to_string(&compleat.faces[0]).unwrap();
    assert!(
        compleat_json.contains("\"MaximumLifeTotal\""),
        "expected MaximumLifeTotal in {compleat_json}"
    );

    let duel_mastery = compile_single(
        "Lich's Duel Mastery",
        "Legendary Enchantment",
        "Hexproof\nWhen Lich's Duel Mastery enters the battlefield, exile the top five cards of your library face down as shields.\nIf you would lose life, instead put one of your shields into your hand. If you can't, sacrifice Lich's Duel Mastery.\nWhen Lich's Duel Mastery leaves the battlefield, you lose the game.",
    );
    assert!(
        duel_mastery.strictly_compiled,
        "errors: {:?}",
        duel_mastery.faces[0].errors
    );
    let dm_json = serde_json::to_string(&duel_mastery.faces[0]).unwrap();
    assert!(
        dm_json.contains("\"as_shields\":true")
            && dm_json.contains("\"LoseLifePutShieldInHandOr\""),
        "expected as_shields + LoseLifePutShieldInHandOr in {dm_json}"
    );

    let bolas = compile_single(
        "Seek Bolas's Counsel",
        "Sorcery",
        "Choose one at random —\n• You get an emblem with \"At the beginning of your upkeep, pay {U}{B}{R}. If you don't, you lose the game.\"\n• Each player discards their hand.\n• Planeswalk to Pools of Becoming.\n• For each opponent, exile cards from the top of their library until you exile a nonland card. You may cast those cards without paying their mana costs.\n• Destroy all creatures and non-Bolas planeswalkers.\n• You get an emblem with \"You can cast nonland cards from your sideboard.\"",
    );
    assert!(
        bolas.strictly_compiled,
        "errors: {:?}",
        bolas.faces[0].errors
    );
    let bolas_json = serde_json::to_string(&bolas.faces[0]).unwrap();
    assert!(
        bolas_json.contains("\"PlaneswalkTo\":\"Pools of Becoming\"")
            && bolas_json.contains("\"Sideboard\""),
        "expected PlaneswalkTo + Sideboard in {bolas_json}"
    );

    let tax_taker = compile_single(
        "Tax Taker",
        "Creature — Rat Advisor",
        "Whenever an opponent pays a tax from a spell or permanent you control, create a number of Treasure tokens equal to the amount of mana they paid.",
    );
    assert!(
        tax_taker.strictly_compiled,
        "errors: {:?}",
        tax_taker.faces[0].errors
    );
    let tt_json = serde_json::to_string(&tax_taker.faces[0]).unwrap();
    assert!(
        tt_json.contains("\"PlayerPaysTax\"") && tt_json.contains("\"ManaPaidForTax\""),
        "expected PlayerPaysTax + ManaPaidForTax in {tt_json}"
    );

    let bounty_front = compile_single(
        "Bounty: Squeakers the Sly",
        "Card",
        "At the beginning of your end step, if a legendary creature you controlled attacked alone this turn, collect your reward.",
    );
    assert!(
        bounty_front.strictly_compiled,
        "errors: {:?}",
        bounty_front.faces[0].errors
    );
    let bf_json = serde_json::to_string(&bounty_front.faces[0]).unwrap();
    assert!(
        bf_json.contains("\"ControlledCreatureAttackedAloneThisTurn\"")
            && bf_json.contains("\"CollectBountyReward\""),
        "expected ControlledCreatureAttackedAloneThisTurn + CollectBountyReward in {bf_json}"
    );

    let wanted = compile_single(
        "Wanted!",
        "Card",
        "Before the game, shuffle at least 6 unique bounty cards into a face-down pile.\nAs the starting player's third turn begins, reveal the top bounty card.\nClaim the revealed bounty during your turn and collect your reward!\nAs each turn begins, if no bounty is being offered, reveal the next one. If the pile is empty, shuffle all claimed bounties and restock\nIf the bounty went unclaimed last turn, increase its reward to the next level.\nRewards\n1 — Create a Treasure token\n2 — Create two Treasure tokens\n3 — Create two Treasure tokens *or* draw a card\n4 — (Max) Create two Treasure tokens *and* draw a card.",
    );
    assert!(
        wanted.strictly_compiled,
        "errors: {:?}",
        wanted.faces[0].errors
    );
    let wanted_json = serde_json::to_string(&wanted.faces[0]).unwrap();
    assert!(
        wanted_json.contains("\"PregameDeckSetup\":{\"min_unique\":6}")
            && wanted_json.contains("\"BountyRewardLevels\""),
        "expected BountyVariantRule + BountyRewardLevels in {wanted_json}"
    );
}

#[test]
fn wave6_fail_closed_negative_cases() {
    // Malformed `Rewards` header with no level rows MUST fail closed.
    let bad_rewards = compile_single("Bad Bounty", "Card", "Rewards");
    assert!(!bad_rewards.strictly_compiled);

    // Malformed `Planeswalk to` with non-proper-noun garbage MUST fail closed.
    let bad_planeswalk = compile_single("Bad Planeswalk", "Sorcery", "Planeswalk to the moon.");
    assert!(!bad_planeswalk.strictly_compiled);

    // Malformed `can't` restriction MUST still fail closed.
    let bad_cant = compile_single(
        "Bad Cant",
        "Creature — Zombie",
        "This creature can't dance.",
    );
    assert!(!bad_cant.strictly_compiled);

    // Malformed `combine` without `with <host>` MUST fail closed.
    let bad_combine = compile_single("Bad Combine", "Sorcery", "Combine target creature.");
    assert!(!bad_combine.strictly_compiled);

    // Malformed `Spend this mana only to` MUST still fail closed.
    let bad_spend = compile_single(
        "Bad Spend",
        "Land",
        "{T}: Add {C}. Spend this mana only to juggle flaming torches.",
    );
    assert!(!bad_spend.strictly_compiled);

    // Bare `It becomes 5.` without a preceding life-total condition MUST fail closed.
    let bad_bare_becomes = compile_single("Bad Bare Becomes", "Sorcery", "It becomes 5.");
    assert!(!bad_bare_becomes.strictly_compiled);

    // Non-life-total `If <creature>'s power is greater than 5, it becomes 5.` MUST NOT miscompile as AdjustLife.
    let bad_power_becomes = compile_single(
        "Bad Power Becomes",
        "Sorcery",
        "If target creature's power is greater than 5, it becomes 5.",
    );
    assert!(!bad_power_becomes.strictly_compiled);

    // `{1/2}` mana symbol MUST lex as `HalfGeneric`, not `Hybrid(Generic(1), Generic(2))`.
    let half_slash = compile_single(
        "Half Slash Mana",
        "Creature — Donkey",
        "Spells you cast cost {1/2} less to cast.",
    );
    assert!(
        half_slash.strictly_compiled,
        "errors: {:?}",
        half_slash.faces[0].errors
    );
    let half_slash_json = serde_json::to_string(&half_slash.faces[0]).unwrap();
    assert!(
        half_slash_json.contains("\"HalfGeneric\"") && !half_slash_json.contains("\"Hybrid\""),
        "expected HalfGeneric (not Hybrid) in {half_slash_json}"
    );

    // `a creature attacked alone this turn` without `you controlled` MUST NOT silently narrow to PlayerRef::You.
    let bad_attacked_alone = compile_single(
        "Bad Bounty Condition",
        "Card",
        "At the beginning of your end step, if a creature attacked alone this turn, collect your reward.",
    );
    assert!(!bad_attacked_alone.strictly_compiled);
}

#[test]
fn wave7_artist_watermark_border_and_playtest_primitives() {
    // 1. Artist primitives (`Circle of Protection: Art`, `Persecute Artist`, `Brushstroke Paintermage`,
    //    `Bursting Beebles`, `Artful Looter`, `Fascist Art Director`, `Aesthetic Consultation`)
    let cop_art = compile_single(
        "Circle of Protection: Art",
        "Enchantment",
        "As Circle of Protection: Art enters, choose an artist.\n{1}{W}: The next time a source of your choice with art by the chosen artist would deal damage to you this turn, prevent that damage.\n{1}{W}: Return Circle of Protection: Art to its owner's hand.",
    );
    assert!(
        cop_art.strictly_compiled,
        "errors: {:?}",
        cop_art.faces[0].errors
    );
    let cop_json = serde_json::to_string(&cop_art.faces[0]).unwrap();
    assert!(
        cop_json.contains("\"ChooseCharacteristic\":\"Artist\"")
            && cop_json.contains("\"HasArtBy\":\"Chosen\""),
        "expected ChooseCharacteristic(Artist) + HasArtBy(Chosen) in {cop_json}"
    );

    let persecute = compile_single(
        "Persecute Artist",
        "Sorcery",
        "Choose an artist other than Rebecca Guay. Target player reveals their hand and discards all nonland cards with art by the chosen artist.",
    );
    assert!(
        persecute.strictly_compiled,
        "errors: {:?}",
        persecute.faces[0].errors
    );
    let persecute_json = serde_json::to_string(&persecute.faces[0].spell_effects).unwrap();
    assert!(
        persecute_json.contains("\"ChooseArtistExcluding\":\"Rebecca Guay\"")
            && persecute_json.contains("\"HasArtBy\":\"Chosen\""),
        "expected ChooseArtistExcluding(Rebecca Guay) + HasArtBy(Chosen) in {persecute_json}"
    );

    let brushstroke = compile_single(
        "Brushstroke Paintermage",
        "Creature — Human Wizard",
        "{T}: Target permanent's artist becomes the artist of your choice until end of turn.",
    );
    assert!(
        brushstroke.strictly_compiled,
        "errors: {:?}",
        brushstroke.faces[0].errors
    );
    let bs_json = serde_json::to_string(&brushstroke.faces[0]).unwrap();
    assert!(
        bs_json.contains("\"SetArtist\"") && bs_json.contains("\"OfYourChoice\""),
        "expected SetArtist(OfYourChoice) in {bs_json}"
    );

    let beebles = compile_single(
        "Bursting Beebles",
        "Creature — Beeble",
        "Bursting Beebles can't be blocked as long as defending player controls two or more nonland permanents that share an artist.",
    );
    assert!(
        beebles.strictly_compiled,
        "errors: {:?}",
        beebles.faces[0].errors
    );
    let beebles_json = serde_json::to_string(&beebles.faces[0]).unwrap();
    assert!(
        beebles_json.contains("\"ShareAnArtist\""),
        "expected ShareAnArtist in {beebles_json}"
    );

    let artful = compile_single(
        "Artful Looter",
        "Creature — Human Wizard",
        "{T}: Draw a card, then discard a card.\nWhenever a permanent that shares an artist with another permanent you control enters, untap Artful Looter.",
    );
    assert!(
        artful.strictly_compiled,
        "errors: {:?}",
        artful.faces[0].errors
    );
    let artful_json = serde_json::to_string(&artful.faces[0]).unwrap();
    assert!(
        artful_json.contains("\"property\":\"Artist\""),
        "expected SharedProperty::Artist in {artful_json}"
    );

    let aesthetic = compile_single(
        "Aesthetic Consultation",
        "Instant",
        "Choose an artist. Exile the top six cards of your library, then reveal cards from the top of your library until you reveal a card with art by the chosen artist. Put that card in your hand and exile all other cards revealed this way.",
    );
    assert!(
        aesthetic.strictly_compiled,
        "errors: {:?}",
        aesthetic.faces[0].errors
    );

    // 2. Watermark, Border, Acorn, and Print-Attribute primitives
    let sneak = compile_single(
        "S.N.E.A.K. Dispatcher",
        "Creature — Human Spy",
        "{2}{U}, {T}: Look at the top card of target player's library. If it has an Agents of S.N.E.A.K. watermark, you may reveal it and put it into your hand. Otherwise, put it on your choice of the top or bottom of its owner's library.",
    );
    assert!(
        sneak.strictly_compiled,
        "errors: {:?}",
        sneak.faces[0].errors
    );
    let sneak_json = serde_json::to_string(&sneak.faces[0]).unwrap();
    assert!(
        sneak_json.contains("\"ObjectHasWatermark\"")
            && sneak_json.contains("\"Agents of S.N.E.A.K.\""),
        "expected ObjectHasWatermark(Agents of S.N.E.A.K.) in {sneak_json}"
    );

    let druid = compile_single(
        "Druid of the Sacred Beaker",
        "Creature — Deer Bird Ape Druid",
        "{T}: Add {G} for each Crossbreed Labs watermark among permanents you control.",
    );
    assert!(
        druid.strictly_compiled,
        "errors: {:?}",
        druid.faces[0].errors
    );
    let druid_json = serde_json::to_string(&druid.faces[0]).unwrap();
    assert!(
        druid_json.contains("\"CountWatermarks\"") && druid_json.contains("\"Crossbreed Labs\""),
        "expected CountWatermarks(Crossbreed Labs) in {druid_json}"
    );

    let ineffable_border = compile_single(
        "Ineffable Blessing",
        "Enchantment",
        "As Ineffable Blessing enters, choose white-bordered or silver-bordered.\nWhenever a creature you control with the chosen border enters, draw a card.",
    );
    assert!(
        ineffable_border.strictly_compiled,
        "errors: {:?}",
        ineffable_border.faces[0].errors
    );
    let ib_json = serde_json::to_string(&ineffable_border.faces[0]).unwrap();
    assert!(
        ib_json.contains("\"ChooseBorderFrom\":[\"White\",\"Silver\"]")
            && ib_json.contains("\"HasChosenBorder\""),
        "expected ChooseBorderFrom + HasChosenBorder in {ib_json}"
    );

    let acornelia = compile_single(
        "Acornelia, Fashionable Filcher",
        "Legendary Creature — Squirrel",
        "Whenever you cast a spell with a squirrel in its art, you get {A}.\nWhenever a Squirrel you control enters or dies, you get {A}.\n{2}{B}, Pay X {A}: Target creature gets -X/-X until end of turn.\n{G}, Pay X {A}: Target creature gets +X/+X until end of turn.",
    );
    assert!(
        acornelia.strictly_compiled,
        "errors: {:?}",
        acornelia.faces[0].errors
    );
    let acorn_json = serde_json::to_string(&acornelia.faces[0]).unwrap();
    assert!(
        acorn_json.contains("\"HasInArt\":\"squirrel\"")
            && acorn_json.contains("\"kind\":\"Acorn\"")
            && acorn_json.contains("\"PayAcorn\""),
        "expected HasInArt(squirrel) + Acorn + PayAcorn in {acorn_json}"
    );

    // 3. Clean `black_border_other_or_banned` primitives
    let clamilton = compile_single(
        "Alexander Clamilton",
        "Legendary Creature — Clamfolk Advisor Rebel",
        "Whenever you cast a wordy spell, scry 2.\n{1}{R}, {T}: Choose target creature you don't control. Reveal the top card of your library. Alexander Clamilton gets +X/+0 until end of turn, where X is the number of lines of rules text of the revealed card. Alexander Clamilton fights that creature.",
    );
    assert!(
        clamilton.strictly_compiled,
        "errors: {:?}",
        clamilton.faces[0].errors
    );
    let clam_json = serde_json::to_string(&clamilton.faces[0]).unwrap();
    assert!(
        clam_json.contains("\"IsWordy\"") && clam_json.contains("\"LinesOfRulesText\""),
        "expected IsWordy + LinesOfRulesText in {clam_json}"
    );

    let gnome_means = compile_single(
        "By Gnome Means",
        "Enchantment",
        "{1}{W}: Choose any kind of counter a printed card refers to, then put one of that counter on target permanent.",
    );
    assert!(
        gnome_means.strictly_compiled,
        "errors: {:?}",
        gnome_means.faces[0].errors
    );
    let gm_json = serde_json::to_string(&gnome_means.faces[0]).unwrap();
    assert!(
        gm_json.contains("\"PrintedCounterKind\"") && gm_json.contains("\"kind\":\"Chosen\""),
        "expected PrintedCounterKind + CounterKind::Chosen in {gm_json}"
    );

    let syr_cadian = compile_single(
        "Syr Cadian, Knight Owl",
        "Legendary Creature — Bird Knight",
        "Knightlifelink\n{W}: Syr Cadian, Knight Owl gains vigilance until end of turn. Activate only from sunrise to sunset.\n{B}: Syr Cadian, Knight Owl gains flying until end of turn. Activate only from sunset to sunrise.",
    );
    assert!(
        syr_cadian.strictly_compiled,
        "errors: {:?}",
        syr_cadian.faces[0].errors
    );
    let sc_json = serde_json::to_string(&syr_cadian.faces[0]).unwrap();
    assert!(
        sc_json.contains("\"Knightlifelink\"")
            && sc_json.contains("\"from_sunrise_to_sunset\":true")
            && sc_json.contains("\"from_sunrise_to_sunset\":false"),
        "expected Knightlifelink + TimeOfDay in {sc_json}"
    );

    let aquarium = compile_single(
        "Auspicious Aquarium",
        "Artifact",
        "Each creature you control that's a Clamfolk, Knight, or Shrimp gets +2/+2.\nAt the beginning of your upkeep, if you control twelve different creatures from the above list and don't control a Squirrel, you win the game.",
    );
    assert!(
        aquarium.strictly_compiled,
        "errors: {:?}",
        aquarium.faces[0].errors
    );
    let aq_json = serde_json::to_string(&aquarium.faces[0]).unwrap();
    assert!(
        aq_json.contains("\"Shrimp\"") && aq_json.contains("\"ControlDistinctCreaturesFromList\""),
        "expected Shrimp + ControlDistinctCreaturesFromList in {aq_json}"
    );

    let pinkie = compile_single(
        "Pinkie Pie",
        "Legendary Creature — Pony",
        "Whenever you cast a spell with a smile in its art, create a tapped Treasure token.\nYour party consists of each creature you control, and your party is always full.",
    );
    assert!(
        pinkie.strictly_compiled,
        "errors: {:?}",
        pinkie.faces[0].errors
    );
    let pinkie_json = serde_json::to_string(&pinkie.faces[0]).unwrap();
    assert!(
        pinkie_json.contains("\"HasInArt\":\"smile\"")
            && pinkie_json.contains("\"PartyIsAlwaysFull\""),
        "expected HasInArt(smile) + PartyIsAlwaysFull in {pinkie_json}"
    );

    // 4. Playtest & Sideboard primitives
    let bone_rattler = compile_single(
        "Bone Rattler",
        "Creature — Skeleton",
        "When Bone Rattler is put into your graveyard from anywhere, exile it. When you do, create four Reassembling Skeleton token cards and put them into your graveyard.",
    );
    assert!(
        bone_rattler.strictly_compiled,
        "errors: {:?}",
        bone_rattler.faces[0].errors
    );
    let br_json = serde_json::to_string(&bone_rattler.faces[0]).unwrap();
    assert!(
        br_json.contains("\"CreateTokenCards\"")
            && br_json.contains("\"Reassembling Skeleton\"")
            && br_json.contains("\"shuffle_into\":false"),
        "expected CreateTokenCards(Reassembling Skeleton) in {br_json}"
    );

    let trial = compile_single(
        "Trial and Error",
        "Elemental Instant — Fire",
        "Whenever Trial and Error is countered or fizzles, you may copy it and choose new targets for the copy.\nTrial and Error deals 3 damage to any target.",
    );
    assert!(
        trial.strictly_compiled,
        "errors: {:?}",
        trial.faces[0].errors
    );
    let trial_json = serde_json::to_string(&trial.faces[0]).unwrap();
    assert!(
        trial_json.contains("\"IsCounteredOrFizzles\""),
        "expected IsCounteredOrFizzles in {trial_json}"
    );

    let wormhole = compile_single(
        "Wormhole Warp",
        "Instant",
        "Exile target creature an opponent controls. That player reveals cards from their sideboard at random until they reveal a nonland card. They may cast that card without paying its mana cost.",
    );
    assert!(
        wormhole.strictly_compiled,
        "errors: {:?}",
        wormhole.faces[0].errors
    );
    let wh_json = serde_json::to_string(&wormhole.faces[0]).unwrap();
    assert!(
        wh_json.contains("\"RevealFromZoneUntil\"") && wh_json.contains("\"at_random\":true"),
        "expected RevealFromZoneUntil(at_random=true) in {wh_json}"
    );

    let kaya = compile_single(
        "Kaya, Ghost Haunter",
        "Legendary Planeswalker — Kaya",
        "0: Exile Kaya, Ghost Haunter haunting target creature for as long as that creature remains on the battlefield.\n−1: You get an emblem with, \"At the beginning of your upkeep, this emblem deals 3 damage to the owner of target haunted creature.\"\n−2: You get an emblem with, \"At the beginning of your upkeep, gain control of target haunted creature for as long as it remains haunted.\"",
    );
    assert!(kaya.strictly_compiled, "errors: {:?}", kaya.faces[0].errors);
    let kaya_json = serde_json::to_string(&kaya.faces[0]).unwrap();
    assert!(
        kaya_json.contains("\"ExileHaunting\"")
            && kaya_json.contains("\"IsHaunted\"")
            && kaya_json.contains("\"Haunted\""),
        "expected ExileHaunting + IsHaunted + Haunted in {kaya_json}"
    );

    let immersturm = compile_single(
        "Immersturm Battlefield",
        "Enchantment — Realm",
        "Hosted creatures get +2/+0 and have haste.\nHost {1}{R}",
    );
    assert!(
        immersturm.strictly_compiled,
        "errors: {:?}",
        immersturm.faces[0].errors
    );
    let imm_json = serde_json::to_string(&immersturm.faces[0]).unwrap();
    assert!(
        imm_json.contains("\"IsHosted\"") && imm_json.contains("\"kind\":\"Host\""),
        "expected IsHosted + KeywordKind::Host in {imm_json}"
    );

    // 5. Fail-closed negative tests
    let bad_time = compile_single(
        "Bad Time Of Day",
        "Creature — Bird",
        "{W}: Bad Time Of Day gains flying until end of turn. Activate only from noon to midnight.",
    );
    assert!(!bad_time.strictly_compiled);

    let bad_token_cards = compile_single(
        "Bad Token Cards",
        "Sorcery",
        "Create four Time Walk token cards and toss them into the air.",
    );
    assert!(!bad_token_cards.strictly_compiled);

    let bad_in_art = compile_single(
        "Bad In Art",
        "Enchantment",
        "Whenever you cast a spell with a dragon breathing fire across a mountain peak in its art, draw a card.",
    );
    assert!(!bad_in_art.strictly_compiled);

    let bad_in_art_compound = compile_single(
        "Bad In Art Compound",
        "Enchantment",
        "Whenever you cast a spell with a sword or shield in its art, draw a card.",
    );
    assert!(!bad_in_art_compound.strictly_compiled);

    let bad_knightlifelink_cost = compile_single(
        "Bad Knightlifelink Cost",
        "Creature — Knight",
        "Knightlifelink {2}",
    );
    assert!(!bad_knightlifelink_cost.strictly_compiled);
}

#[test]
fn wave8_black_border_playtest_and_unset_primitives() {
    // 1. Clean black_border_other_or_banned primitives
    let phoebe = compile_single(
        "Phoebe, Head of S.N.E.A.K.",
        "Legendary Creature — Human Spy",
        "Phoebe can't be blocked by creatures with flavor text.\n{2}{U}{B}: Phoebe permanently steals target creature's text box.",
    );
    assert!(
        phoebe.strictly_compiled,
        "errors: {:?}",
        phoebe.faces[0].errors
    );
    let phoebe_json = serde_json::to_string(&phoebe.faces[0]).unwrap();
    assert!(
        phoebe_json.contains("\"StealTextBox\"") && phoebe_json.contains("\"Permanent\""),
        "expected StealTextBox(Permanent) in {phoebe_json}"
    );

    let everything = compile_single(
        "Everythingamajig",
        "Artifact",
        "{2}, {T}: Move a counter from one permanent onto another. If the second permanent refers to any kind of counter, the moved counter becomes one of those counters. Otherwise, it becomes a +1/+1 counter.\n{3}, {T}: Put a +1/+1 counter on target creature.\n{4}, {T}: Proliferate.",
    );
    assert!(
        everything.strictly_compiled,
        "errors: {:?}",
        everything.faces[0].errors
    );
    let ev_json = serde_json::to_string(&everything.faces[0]).unwrap();
    assert!(
        ev_json.contains("\"ObjectRefersToAnyCounter\"")
            && ev_json.contains("\"ChangeCounterKind\"")
            && ev_json.contains("\"ReferencedByObject\""),
        "expected ObjectRefersToAnyCounter + ChangeCounterKind + ReferencedByObject in {ev_json}"
    );

    let animate_lib = compile_single(
        "Animate Library",
        "Enchantment — Aura",
        "Enchant your library\nEnchanted library is an artifact creature on the battlefield with power and toughness each equal to the number of cards in it. It's still a library.\nIf enchanted library would leave the battlefield, exile this Aura instead.",
    );
    assert!(
        animate_lib.strictly_compiled,
        "errors: {:?}",
        animate_lib.faces[0].errors
    );
    let al_json = serde_json::to_string(&animate_lib.faces[0]).unwrap();
    assert!(
        al_json.contains("\"EnchantZone\"")
            && al_json.contains("\"AnimateLibrary\"")
            && al_json.contains("\"EnchantedLibrary\""),
        "expected EnchantZone + AnimateLibrary + EnchantedLibrary in {al_json}"
    );

    let x_card = compile_single(
        "X",
        "Legendary Creature — Human Spy",
        "As long as X is in X's owner's opponent's hand, X's owner may cast X and activate X's abilities. That opponent can't cast X and plays with their hand revealed.\n{U}{B}, {T}: Put X into target opponent's hand.\n{3}{U}{B}: You may play a land or cast a spell from the hand X is in. If you cast a spell this way, you cast it without paying its mana cost.",
    );
    assert!(
        x_card.strictly_compiled,
        "errors: {:?}",
        x_card.faces[0].errors
    );
    let x_json = serde_json::to_string(&x_card.faces[0]).unwrap();
    assert!(
        x_json.contains("\"SelfOwnersOpponent\"")
            && x_json.contains("\"HandContainingSelf\"")
            && x_json.contains("\"MayActivateAbilitiesFromZone\"")
            && x_json.contains("\"CantCastSelf\""),
        "expected SelfOwnersOpponent + HandContainingSelf + MayActivateAbilitiesFromZone + CantCastSelf in {x_json}"
    );

    let calcutron = compile_single(
        "The Grand Calcutron",
        "Legendary Artifact",
        "When The Grand Calcutron enters, each player's hand becomes a program.\nPlayers can play only the first card of their program.\nIf a card would be put into a player's hand from anywhere, that player reveals it and places it anywhere within their program instead.\nAt the beginning of each player's end step, if that player's program has fewer than five cards, they draw cards equal to the difference.\nThe Grand Calcutron can be your commander.",
    );
    assert!(
        calcutron.strictly_compiled,
        "errors: {:?}",
        calcutron.faces[0].errors
    );
    let calc_json = serde_json::to_string(&calcutron.faces[0]).unwrap();
    assert!(
        calc_json.contains("\"HandBecomesProgram\"")
            && calc_json.contains("\"CanPlayOnlyFirstCardOfProgram\"")
            && calc_json.contains("\"PlaceInProgram\"")
            && calc_json.contains("\"ZoneCardCount\""),
        "expected Program primitives in {calc_json}"
    );

    // 2. Replacement, static & game-rule primitives
    let testament = compile_single(
        "Yawgmoth's Testament",
        "Sorcery",
        "Until end of turn, you may play face-up cards you own from exile.\nIf a card would be put into your graveyard or exile from anywhere this turn, put it on the bottom of your library instead.",
    );
    assert!(
        testament.strictly_compiled,
        "errors: {:?}",
        testament.faces[0].errors
    );
    let test_json = serde_json::to_string(&testament.faces[0]).unwrap();
    assert!(
        test_json.contains("\"Graveyard\"") && test_json.contains("\"Exile\""),
        "expected both Graveyard and Exile in {test_json}"
    );

    let halving = compile_single(
        "Halving Season",
        "Enchantment",
        "If an opponent would create one or more tokens, they create half that many of each of those kinds of tokens instead, rounded down.\nIf an opponent would put one or more counters on a permanent or player, they put half that many of each of those kinds of counters on that permanent or player instead, rounded down.",
    );
    assert!(
        halving.strictly_compiled,
        "errors: {:?}",
        halving.faces[0].errors
    );
    let halv_json = serde_json::to_string(&halving.faces[0]).unwrap();
    assert!(
        halv_json.contains("\"Halve\"") && halv_json.contains("\"HalveCounters\""),
        "expected Halve + HalveCounters in {halv_json}"
    );

    let mana_ab = compile_single(
        "Mana Abundance",
        "World Enchantment",
        "If a player would add mana, instead all players add that mana.",
    );
    assert!(
        mana_ab.strictly_compiled,
        "errors: {:?}",
        mana_ab.faces[0].errors
    );
    assert!(
        serde_json::to_string(&mana_ab.faces[0])
            .unwrap()
            .contains("\"AllPlayersAddMana\"")
    );

    let stack_paper = compile_single(
        "Stack of Paperwork",
        "Enchantment",
        "When Stack of Paperwork enters, draw a card.\nCombat damage uses the stack.",
    );
    assert!(stack_paper.strictly_compiled);
    assert!(
        serde_json::to_string(&stack_paper.faces[0])
            .unwrap()
            .contains("\"CombatDamageUsesTheStack\"")
    );

    let queue_beetles = compile_single(
        "Queue of Beetles",
        "Creature — Insect",
        "Haste\nThe stack is now first in, first out instead of last in, first out.",
    );
    assert!(queue_beetles.strictly_compiled);
    assert!(
        serde_json::to_string(&queue_beetles.faces[0])
            .unwrap()
            .contains("\"StackIsFifo\"")
    );

    let high_troller = compile_single(
        "High Troller",
        "Creature — Troll Shaman",
        "All targeted spells and abilities cost {2} less and have their targets chosen randomly.",
    );
    assert!(high_troller.strictly_compiled);
    let ht_json = serde_json::to_string(&high_troller.faces[0]).unwrap();
    assert!(ht_json.contains("\"IsTargeted\"") && ht_json.contains("\"TargetsChosenRandomly\""));

    let dreadmaw = compile_single(
        "The Colossal Dreadmaw",
        "Legendary Creature — Dinosaur",
        "Trample\nYou may cast creature cards from your hand as though they were the card Colossal Dreadmaw.",
    );
    assert!(dreadmaw.strictly_compiled);
    assert!(
        serde_json::to_string(&dreadmaw.faces[0])
            .unwrap()
            .contains("\"AsThoughNamedCard\":\"Colossal Dreadmaw\"")
    );

    // 3. Conditions, filters, values, triggers, keywords, tokens & die-roll cluster
    let good_thing = compile_single(
        "A Good Thing",
        "Enchantment",
        "Spells and abilities you control can't destroy, exile, target, or cause you to sacrifice A Good Thing.\nAt the beginning of your upkeep, double your life total. Then, if you have 1,000 or more life, you lose the game.",
    );
    assert!(good_thing.strictly_compiled);
    assert!(
        serde_json::to_string(&good_thing.faces[0])
            .unwrap()
            .contains("\"CantAffectWithActions\"")
    );

    let wowzer = compile_single(
        "Wowzer, the Aspirational",
        "Legendary Snow Creature — Wurm",
        "Whenever Wowzer, the Aspirational attacks, if you have an {E}, control a Blood, a Clue, a Food, a Map, a Powerstone, and a Treasure, are the monarch, and have the city's blessing and the initiative, you win the game.",
    );
    assert!(
        wowzer.strictly_compiled,
        "errors: {:?}",
        wowzer.faces[0].errors
    );
    let wow_json = serde_json::to_string(&wowzer.faces[0]).unwrap();
    assert!(
        wow_json.contains("\"Energy\"")
            && wow_json.contains("\"IsMonarch\"")
            && wow_json.contains("\"HasCitysBlessing\"")
            && wow_json.contains("\"HasInitiative\"")
    );

    let ricochet = compile_single(
        "Ricochet",
        "Enchantment",
        "Whenever a player casts a spell that targets a single player, each player rolls a six-sided die. Change the target of that spell to the player with the lowest result. Reroll to break ties, if necessary.",
    );
    assert!(
        ricochet.strictly_compiled,
        "errors: {:?}",
        ricochet.faces[0].errors
    );
    let rico_json = serde_json::to_string(&ricochet.faces[0]).unwrap();
    assert!(
        rico_json.contains("\"PlayerWithLowestDieResult\"")
            && rico_json.contains("\"ToBreakTies\"")
    );

    let scooch = compile_single(
        "Scooch",
        "Instant",
        "Add or subtract 1 from target creature's power, target player's life total, or target die roll's result.\nDraw a card.",
    );
    assert!(scooch.strictly_compiled);
    assert!(
        serde_json::to_string(&scooch.faces[0])
            .unwrap()
            .contains("\"AdjustValueChoice\"")
    );

    let spike = compile_single(
        "Spike, Tournament Grinder",
        "Legendary Creature — Human Gamer",
        "{B/P}{B/P}{B/P}{B/P}: Reveal a card you own from outside the game that has been banned or restricted in a Constructed format and put it into your hand.",
    );
    assert!(
        spike.strictly_compiled,
        "errors: {:?}",
        spike.faces[0].errors
    );
    assert!(
        serde_json::to_string(&spike.faces[0])
            .unwrap()
            .contains("\"BannedOrRestrictedInConstructed\"")
    );

    let chatzuk = compile_single(
        "Chatzuk, Mighty Guitarist",
        "Legendary Creature — Human Bard",
        "Banding\nCreature spells you cast with banding cost {2} less to cast.\nWhenever two or more creatures you control attack in a band, each creature in that band gets +1/+1 until end of turn for each creature in that band.",
    );
    assert!(
        chatzuk.strictly_compiled,
        "errors: {:?}",
        chatzuk.faces[0].errors
    );
    let chat_json = serde_json::to_string(&chatzuk.faces[0]).unwrap();
    assert!(
        chat_json.contains("\"AttackInBand\"")
            && chat_json.contains("\"EachCreatureInThatBand\"")
            && chat_json.contains("\"CountInThatBand\"")
    );

    let subgoyf = compile_single(
        "Subgoyf",
        "Artifact Creature — Lhurgoyf",
        "Subgoyf's power and toughness are each equal to the number of different subtypes other than creature types among cards in all graveyards and its toughness is equal to that number plus 1.",
    );
    assert!(subgoyf.strictly_compiled);
    assert!(
        serde_json::to_string(&subgoyf.faces[0])
            .unwrap()
            .contains("\"DistinctNonCreatureSubtypesInZone\"")
    );

    // 4. Fail-closed negative tests
    let bad_can_block = compile_single(
        "Bad Can Block",
        "Creature — Bird",
        "Bad Can Block can block nonsense widgets.",
    );
    assert!(!bad_can_block.strictly_compiled);

    let bad_rarity = compile_single(
        "Bad Rarity",
        "Sorcery",
        "Bad Rarity deals 5 damage to target creature. If that creature is super-duper rare, draw a card.",
    );
    assert!(!bad_rarity.strictly_compiled);

    let bad_program = compile_single(
        "Bad Program",
        "Artifact",
        "Players can play only the third card of their program.",
    );
    assert!(!bad_program.strictly_compiled);

    let bad_steal = compile_single(
        "Bad Steal",
        "Creature — Spy",
        "{U}{B}: Bad Steal permanently steals target creature's lunchbox.",
    );
    assert!(!bad_steal.strictly_compiled);
}

#[test]
fn parser_wave9_playtest_and_unset_primitives() {
    // 1. Playtest & un-set keywords, protection params, and mana symbols
    let collar = compile_single(
        "Avacyn's Collar, the Symbol of Her Church",
        "Artifact — Equipment",
        "Equipped creature can't attack, block, or transform, and its activated abilities can't be activated.\nShackle {3}",
    );
    assert!(
        collar.strictly_compiled,
        "errors: {:?}",
        collar.faces[0].errors
    );
    assert!(
        serde_json::to_string(&collar.faces[0])
            .unwrap()
            .contains("\"Shackle\"")
    );

    let mox_lotus = compile_single(
        "Mox Lotus",
        "Artifact",
        "{T}: Add {∞}.\n{100}: Add one mana of any color.",
    );
    assert!(
        mox_lotus.strictly_compiled,
        "errors: {:?}",
        mox_lotus.faces[0].errors
    );
    assert!(
        serde_json::to_string(&mox_lotus.faces[0])
            .unwrap()
            .contains("\"Infinity\"")
    );

    let boulder = compile_single(
        "Boulder Jockey",
        "Creature — Goblin",
        "Whenever Boulder Jockey attacks, you may pay {D}. If you do, create a 3/3 colorless Construct artifact creature token named Boulder that's tapped and attacking. Sacrifice that token at the beginning of the next end step.",
    );
    assert!(
        boulder.strictly_compiled,
        "errors: {:?}",
        boulder.faces[0].errors
    );
    assert!(
        serde_json::to_string(&boulder.faces[0])
            .unwrap()
            .contains("\"LandDrop\"")
    );

    let frenemy = compile_single(
        "Frenemy of the Guildpact",
        "Creature — Spirit",
        "Protection from enemy-colored multicolored",
    );
    assert!(
        frenemy.strictly_compiled,
        "errors: {:?}",
        frenemy.faces[0].errors
    );
    assert!(
        serde_json::to_string(&frenemy.faces[0])
            .unwrap()
            .contains("\"EnemyColoredMulticolored\"")
    );

    // 2. Token colors (`UnColor::Pink`), leading token colors, and `BasePower`/`BaseToughness` counters
    let gift_shop = compile_single(
        "Gift Shop",
        "Sorcery",
        "Create a 2/2 pink Teddy Bear creature token.",
    );
    assert!(
        gift_shop.strictly_compiled,
        "errors: {:?}",
        gift_shop.faces[0].errors
    );
    assert!(
        serde_json::to_string(&gift_shop.faces[0])
            .unwrap()
            .contains("\"Pink\"")
    );

    let two_by_four = compile_single(
        "Two by Four",
        "Sorcery",
        "Choose one —\n• Put a base power 4 counter on target creature.\n• Put a base toughness 4 counter on target creature.",
    );
    assert!(
        two_by_four.strictly_compiled,
        "errors: {:?}",
        two_by_four.faces[0].errors
    );
    let tbf_json = serde_json::to_string(&two_by_four.faces[0]).unwrap();
    assert!(tbf_json.contains("\"BasePower\":4") && tbf_json.contains("\"BaseToughness\":4"));

    // 3. Filter predicates & value expressions
    let just_desserts = compile_single(
        "Just Desserts",
        "Instant",
        "Just Desserts deals π damage to target creature.",
    );
    assert!(
        just_desserts.strictly_compiled,
        "errors: {:?}",
        just_desserts.faces[0].errors
    );
    assert!(
        serde_json::to_string(&just_desserts.faces[0])
            .unwrap()
            .contains("\"Pi\"")
    );

    let naturalize2 = compile_single(
        "Naturalize 2",
        "Instant",
        "Destroy target artifact, enchantment, emblem, or gameplay tracker.",
    );
    assert!(
        naturalize2.strictly_compiled,
        "errors: {:?}",
        naturalize2.faces[0].errors
    );
    assert!(
        serde_json::to_string(&naturalize2.faces[0])
            .unwrap()
            .contains("\"OrEmblemOrGameplayTracker\"")
    );

    let symbol_status = compile_single(
        "Symbol Status",
        "Sorcery",
        "Create a 1/1 colorless Expansion-Symbol creature token for each different expansion symbol among permanents you control.",
    );
    assert!(
        symbol_status.strictly_compiled,
        "errors: {:?}",
        symbol_status.faces[0].errors
    );
    assert!(
        serde_json::to_string(&symbol_status.faces[0])
            .unwrap()
            .contains("\"DistinctExpansionSymbols\"")
    );

    let par_three = compile_single(
        "How Is This a Par Three?!",
        "Instant",
        "Counter target spell unless its controller pays {X}, where X is the number of words in that spell's name.",
    );
    assert!(
        par_three.strictly_compiled,
        "errors: {:?}",
        par_three.faces[0].errors
    );
    assert!(
        serde_json::to_string(&par_three.faces[0])
            .unwrap()
            .contains("\"WordsInName\"")
    );

    // 4. Playtest & un-set statics, replacements, conditions, triggers & effects
    let abian = compile_single(
        "Abian, Luvion Usurper",
        "Legendary Planeswalker — Abian",
        "As Abian, Luvion Usurper enters, you become Abian, Luvion Usurper.",
    );
    assert!(
        abian.strictly_compiled,
        "errors: {:?}",
        abian.faces[0].errors
    );
    assert!(
        serde_json::to_string(&abian.faces[0])
            .unwrap()
            .contains("\"EntersYouBecomeSelf\"")
    );

    let staying_power = compile_single(
        "Staying Power",
        "Enchantment",
        "\"Until end of turn\" and \"this turn\" effects don't end.",
    );
    assert!(
        staying_power.strictly_compiled,
        "errors: {:?}",
        staying_power.faces[0].errors
    );
    assert!(
        serde_json::to_string(&staying_power.faces[0])
            .unwrap()
            .contains("\"UntilEndOfTurnEffectsDontEnd\"")
    );

    let boon_wolf = compile_single(
        "Boon Wolf",
        "Creature — Wolf",
        "When this creature enters, you gain 1 life. You get a one-time boon with \"When you cast a creature spell, draw a card.\"",
    );
    assert!(
        boon_wolf.strictly_compiled,
        "errors: {:?}",
        boon_wolf.faces[0].errors
    );
    assert!(
        serde_json::to_string(&boon_wolf.faces[0])
            .unwrap()
            .contains("\"GainBoon\"")
    );

    let oracle_alpha = compile_single(
        "Oracle of the Alpha",
        "Creature — Bird Wizard",
        "Flying\nWhen this creature enters, conjure the Power Nine into your library, then shuffle.\nWhenever this creature attacks, scry 1.",
    );
    assert!(
        oracle_alpha.strictly_compiled,
        "errors: {:?}",
        oracle_alpha.faces[0].errors
    );
    assert!(
        serde_json::to_string(&oracle_alpha.faces[0])
            .unwrap()
            .contains("\"ConjureNamedSet\"")
    );

    let transcantation = compile_single(
        "Transcantation",
        "Instant",
        "Target instant or sorcery spell becomes a copy of Lightning Bolt. Its controller may choose new targets for it.",
    );
    assert!(
        transcantation.strictly_compiled,
        "errors: {:?}",
        transcantation.faces[0].errors
    );
    assert!(
        serde_json::to_string(&transcantation.faces[0])
            .unwrap()
            .contains("\"BecomeCopyOfNamedCard\"")
    );

    let indicate = compile_single("Indicate", "Sorcery", "Target permanent.");
    assert!(
        indicate.strictly_compiled,
        "errors: {:?}",
        indicate.faces[0].errors
    );
    assert!(
        serde_json::to_string(&indicate.faces[0])
            .unwrap()
            .contains("\"TargetOnly\"")
    );

    let cheese = compile_single(
        "The Cheese Stands Alone",
        "Enchantment",
        "When you control no permanents other than The Cheese Stands Alone and have no cards in hand, you win the game.",
    );
    assert!(
        cheese.strictly_compiled,
        "errors: {:?}",
        cheese.faces[0].errors
    );
    assert!(
        serde_json::to_string(&cheese.faces[0])
            .unwrap()
            .contains("\"StateTrigger\"")
    );

    let toofer = compile_single(
        "Toofer, Keeper of the Full Grip",
        "Legendary Creature — Human Gamer",
        "Whenever a spell you control causes you to gain card advantage, each opponent loses 2 life.",
    );
    assert!(
        toofer.strictly_compiled,
        "errors: {:?}",
        toofer.faces[0].errors
    );
    assert!(
        serde_json::to_string(&toofer.faces[0])
            .unwrap()
            .contains("\"SpellCausesCardAdvantage\"")
    );

    // 5. Fail-closed negative tests
    let bad_kw = compile_single("Bad Keyword", "Creature — Human", "Superultramegahaste");
    assert!(!bad_kw.strictly_compiled);

    let bad_mana = compile_single("Bad Mana", "Artifact", "{T}: Add {QWER}.");
    assert!(!bad_mana.strictly_compiled);

    let bad_boon = compile_single(
        "Bad Boon",
        "Creature — Wolf",
        "When this creature enters, you get a one-time boon with \"Do something completely unparseable.\"",
    );
    assert!(!bad_boon.strictly_compiled);

    let bad_text_swap = compile_single(
        "Bad Text Swap",
        "Instant",
        "Change the text of target permanent by replacing all instances of * with /, and vice versa.",
    );
    assert!(!bad_text_swap.strictly_compiled);

    // Additional deep IR checks for Wave 9 audit-hardened fields
    let far_out = compile_single(
        "Far Out",
        "Enchantment",
        "Rather than choose the indicated number of modes for spells and abilities you control, you may choose one or more modes. You can't choose any mode more than once.",
    );
    assert!(
        far_out.strictly_compiled,
        "errors: {:?}",
        far_out.faces[0].errors
    );
    assert!(
        serde_json::to_string(&far_out.faces[0])
            .unwrap()
            .contains("\"no_repeat_modes\":true")
    );

    let mary = compile_single(
        "Mary O'Kill",
        "Legendary Creature — Human Assassin",
        "{0}: Switch a Killbot or Mary O'Kill in your hand with one on the battlefield.",
    );
    assert!(mary.strictly_compiled, "errors: {:?}", mary.faces[0].errors);
    assert!(
        serde_json::to_string(&mary.faces[0])
            .unwrap()
            .contains("\"include_self\":true")
    );

    let bad_adjust = compile_single(
        "Bad Adjust",
        "Instant",
        "Add or subtract 1 or 2 from a number or number word on target permanent until end of turn.",
    );
    assert!(!bad_adjust.strictly_compiled);

    let bad_zero_copies = compile_single(
        "Bad Zero Copies",
        "Sorcery",
        "A deck can have only 0 cards named Bad Zero Copies.",
    );
    assert!(!bad_zero_copies.strictly_compiled);
}

#[test]
fn wave10_playtest_and_un_set_primitives() {
    // 1. Playtest primitives
    let phyrexian_seedling = compile_single(
        "Phyrexian Seedling",
        "Creature — Phyrexian Plant",
        "Phyrexian Seedling enters the battlefield with a +1/+1 counter on it.\nProliferatelink (Damage dealt by this creature also causes you to proliferate that many times.)",
    );
    assert!(
        phyrexian_seedling.strictly_compiled,
        "errors: {:?}",
        phyrexian_seedling.faces[0].errors
    );
    assert!(
        serde_json::to_string(&phyrexian_seedling.faces[0])
            .unwrap()
            .contains("\"EntersWithCounters\"")
    );

    let common_removal = compile_single(
        "Common Black Removal",
        "Instant",
        "Choose one. Destroy target creature, then —\n• Create a Food token.\n• Create a Treasure token.\n• Put a menace counter on a creature you control.\n• That creature's controller mills cards equal to its power.",
    );
    assert!(
        common_removal.strictly_compiled,
        "errors: {:?}",
        common_removal.faces[0].errors
    );
    let cr_json = serde_json::to_string(&common_removal.faces[0]).unwrap();
    assert!(cr_json.contains("\"Destroy\""));
    assert!(cr_json.contains("\"Modal\""));

    let zone_of_flame = compile_single(
        "Zone of Flame",
        "Enchantment — Aura",
        "Enchant zone\nWhenever one or more cards enter or leave enchanted zone, Zone of Flame deals 1 damage to each opponent.",
    );
    assert!(
        zone_of_flame.strictly_compiled,
        "errors: {:?}",
        zone_of_flame.faces[0].errors
    );
    assert!(
        serde_json::to_string(&zone_of_flame.faces[0])
            .unwrap()
            .contains("\"EnchantedZone\"")
    );

    let soulmates = compile_single(
        "Soulmates",
        "Enchantment — Aura",
        "Enchant two creatures\nEnchanted creatures each get +1/+1 and have hexproof.\nWhen one of the enchanted creatures dies, destroy the other.",
    );
    assert!(
        soulmates.strictly_compiled,
        "errors: {:?}",
        soulmates.faces[0].errors
    );
    let sm_json = serde_json::to_string(&soulmates.faces[0]).unwrap();
    assert!(sm_json.contains("\"OneOfEnchantedObjects\""));
    assert!(sm_json.contains("\"OtherEnchantedObject\""));

    let geometric_weird = compile_single(
        "Geometric Weird",
        "Creature — Weird",
        "At the beginning of each end step, you may have Geometric Weird's base power and toughness each become equal to the greatest number of spells and abilities from different sources that were on the stack simultaneously that turn.",
    );
    assert!(
        geometric_weird.strictly_compiled,
        "errors: {:?}",
        geometric_weird.faces[0].errors
    );
    assert!(
        serde_json::to_string(&geometric_weird.faces[0])
            .unwrap()
            .contains("\"MaxSimultaneousDistinctStackSourcesThisTurn\"")
    );

    let kozilek = compile_single(
        "Kozilek, Compleated",
        "Legendary Creature — Phyrexian Eldrazi",
        "When you cast this spell, each opponent gets two poison counters, then each opponent with more than two cards in hand discards cards equal to the difference.\nAnnihinfect",
    );
    assert!(
        kozilek.strictly_compiled,
        "errors: {:?}",
        kozilek.faces[0].errors
    );
    assert!(
        serde_json::to_string(&kozilek.faces[0])
            .unwrap()
            .contains("\"DiscardExcessHand\"")
    );

    let oddric = compile_single(
        "Oddric, Lunar Marquis",
        "Legendary Creature — Human Soldier",
        "At the beginning of each combat, creatures you control gain banding until end of turn if a creature you control has banding. The same is true for changeling, devoid, fear, flanking, horsemanship, ingest, intimidate, landwalk, shroud, tantrum, wither, and the activated ability \"Sacrifice this creature: Add {C}.\"",
    );
    assert!(
        oddric.strictly_compiled,
        "errors: {:?}",
        oddric.faces[0].errors
    );
    assert!(
        serde_json::to_string(&oddric.faces[0])
            .unwrap()
            .contains("\"SameIsTrueForAbility\"")
    );

    let bombardment = compile_single(
        "Bombardment",
        "Sorcery",
        "Until end of turn, cards you own that aren't on the battlefield lose all card types, costs, names, and abilities and become red sorceries named Missile that cost {R} with \"Missile deals 2 damage to any target.\"",
    );
    assert!(
        bombardment.strictly_compiled,
        "errors: {:?}",
        bombardment.faces[0].errors
    );
    assert!(
        serde_json::to_string(&bombardment.faces[0])
            .unwrap()
            .contains("\"TransformOwnedCards\"")
    );

    let pokey = compile_single(
        "Pokey, the Scallywagg",
        "Legendary Creature — Brushwagg Pirate",
        "Menace\nIf you would flip a coin, you may instead roll a d20. 1\u{2212}10 is tails and 11\u{2212}20 is heads.\nIf you would roll a d20, you may instead flip a coin. Tails is 1 and heads is 20.",
    );
    assert!(
        pokey.strictly_compiled,
        "errors: {:?}",
        pokey.faces[0].errors
    );
    let pokey_json = serde_json::to_string(&pokey.faces[0]).unwrap();
    assert!(pokey_json.contains("\"SwapCoinFlipWithD20\""));
    assert!(pokey_json.contains("\"SwapD20WithCoinFlip\""));

    let starting_town = compile_single(
        "Starting Town NPC",
        "Creature — Human Peasant",
        "Each creature card in your hand has a {1}{G} Adventure sorcery named Fetch Herbs with \"You gain 2 life.\"\nEach creature card you cast from exile enters the battlefield with an additional +1/+1 counter on it.",
    );
    assert!(
        starting_town.strictly_compiled,
        "errors: {:?}",
        starting_town.faces[0].errors
    );
    assert!(
        serde_json::to_string(&starting_town.faces[0])
            .unwrap()
            .contains("\"GrantAdventureToCards\"")
    );

    // 2. Un-set primitives
    let sole_performer = compile_single(
        "Sole Performer",
        "Creature — Elf Performer",
        "{T}: Add {T}{T}. Activate only once each turn.",
    );
    assert!(
        sole_performer.strictly_compiled,
        "errors: {:?}",
        sole_performer.faces[0].errors
    );
    assert!(
        serde_json::to_string(&sole_performer.faces[0])
            .unwrap()
            .contains("\"AddTapSymbols\":2")
    );

    let shellephant = compile_single(
        "Shellephant",
        "Creature — Turtle and/or Elephant",
        "{0}: Choose one. You may activate this ability while Shellephant is in any zone.\n• Shellephant has base power and toughness 1/4.\n• Shellephant has base power and toughness 3/3.",
    );
    assert!(
        shellephant.strictly_compiled,
        "errors: {:?}",
        shellephant.faces[0].errors
    );
    assert!(
        serde_json::to_string(&shellephant.faces[0])
            .unwrap()
            .contains("\"AnyZone\"")
    );

    let capital_offense = compile_single(
        "capital offense",
        "instant",
        "target creature gets -x/-x until end of turn, where x is the number of times a capital letter appears in its rules text.",
    );
    assert!(
        capital_offense.strictly_compiled,
        "errors: {:?}",
        capital_offense.faces[0].errors
    );
    assert!(
        serde_json::to_string(&capital_offense.faces[0])
            .unwrap()
            .contains("\"CapitalLettersInRulesText\"")
    );

    let clocknapper = compile_single(
        "Clocknapper",
        "Creature — Human Spy",
        "When Clocknapper enters, choose beginning phase, first main phase, combat phase, postcombat main phase, or ending phase. Steal that phase from target player during their next turn.",
    );
    assert!(
        clocknapper.strictly_compiled,
        "errors: {:?}",
        clocknapper.faces[0].errors
    );
    let cn_json = serde_json::to_string(&clocknapper.faces[0]).unwrap();
    assert!(cn_json.contains("\"TurnPhase\""));
    assert!(cn_json.contains("\"StealPhaseNextTurn\""));

    let five_finger = compile_single(
        "Five-Finger Discount",
        "Sorcery",
        "Put target nonland permanent into your hand. You may spend mana as though it were mana of any color the next time you cast that card.",
    );
    assert!(
        five_finger.strictly_compiled,
        "errors: {:?}",
        five_finger.faces[0].errors
    );
    assert!(
        serde_json::to_string(&five_finger.faces[0])
            .unwrap()
            .contains("\"NextTimeCast\"")
    );

    let bob = compile_single(
        "B.O.B. (Bevy of Beebles)",
        "Legendary Planeswalker — B.O.B.",
        "As B.O.B. enters, create four 1/1 blue Beeble creature tokens.\nThe number of loyalty counters on B.O.B. is equal to the number of Beebles you control.",
    );
    assert!(bob.strictly_compiled, "errors: {:?}", bob.faces[0].errors);
    assert!(
        serde_json::to_string(&bob.faces[0])
            .unwrap()
            .contains("\"LoyaltyEqualsCount\"")
    );

    let get_a_life = compile_single(
        "Get a Life",
        "Instant",
        "Target player and each of that player's teammates exchange life totals.",
    );
    assert!(
        get_a_life.strictly_compiled,
        "errors: {:?}",
        get_a_life.faces[0].errors
    );
    let gal_json = serde_json::to_string(&get_a_life.faces[0]).unwrap();
    assert!(gal_json.contains("\"ExchangeLifeTotals\""));
    assert!(gal_json.contains("\"ThatPlayersTeammates\""));

    let six_y = compile_single(
        "Six-y Beast",
        "Creature — Beast",
        "As this creature enters, you secretly put six or fewer +1/+1 counters on it, then an opponent guesses the number of counters. If that player guesses right, sacrifice this creature after it enters.",
    );
    assert!(
        six_y.strictly_compiled,
        "errors: {:?}",
        six_y.faces[0].errors
    );
    let six_json = serde_json::to_string(&six_y.faces[0]).unwrap();
    assert!(six_json.contains("\"SecretlyPutCountersOpponentGuesses\""));
    assert!(six_json.contains("\"guesser\":\"AnyOpponent\""));

    // 3. Regression guards
    let eldrazi_mimic = compile_single(
        "Eldrazi Mimic",
        "Creature — Eldrazi",
        "Whenever another colorless creature you control enters, you may have Eldrazi Mimic's base power and toughness become equal to that creature's power and toughness until end of turn.",
    );
    assert!(
        eldrazi_mimic.strictly_compiled,
        "errors: {:?}",
        eldrazi_mimic.faces[0].errors
    );

    let venom = compile_single(
        "Venom",
        "Enchantment — Aura",
        "Enchant creature\nWhenever enchanted creature blocks or becomes blocked by a non-Wall creature, destroy the other creature at end of combat.",
    );
    assert!(
        venom.strictly_compiled,
        "errors: {:?}",
        venom.faces[0].errors
    );

    // 4. Fail-closed negative tests
    let bad_adventure = compile_single(
        "Bad Adventure",
        "Creature — Human",
        "Each creature card in your hand has a {1}{G} Adventure sorcery named Broken with \"Do completely unparseable stuff.\"",
    );
    assert!(!bad_adventure.strictly_compiled);

    let bad_pokey = compile_single(
        "Bad Pokey",
        "Creature — Pirate",
        "If you would flip a coin, you may instead roll a d20. 1\u{2212}5 is tails and 6\u{2212}20 is heads.",
    );
    assert!(!bad_pokey.strictly_compiled);

    let bad_oddric = compile_single(
        "Bad Oddric",
        "Creature — Human",
        "At the beginning of each combat, creatures you control gain banding until end of turn if a creature you control has banding. The same is true for flying, and the activated ability \"Unparseable nonsense.\"",
    );
    assert!(!bad_oddric.strictly_compiled);
}

#[test]
fn clean_slate_parser_wave_11_primitives() {
    // 1. Clean Playtest Primitives
    let omnipresent = compile_single(
        "Omnipresent Impostor",
        "Basic Creature — Shapeshifter",
        "Changeling\nOmnipresent Impostor has all card names.\nAs you search your library for one or more cards, you may choose Omnipresent Impostor as one of those cards.",
    );
    assert!(
        omnipresent.strictly_compiled,
        "errors: {:?}",
        omnipresent.faces[0].errors
    );
    let omni_json = serde_json::to_string(&omnipresent.faces[0]).unwrap();
    assert!(omni_json.contains("\"HasAllCardNames\""));
    assert!(omni_json.contains("\"MayChooseSelfWhileSearchingLibrary\""));

    let belzenlok = compile_single(
        "The Many Deeds of Belzenlok",
        "Enchantment — Saga",
        "I — Exile up to one target Saga card from a graveyard. Copy its chapter I ability.\nII — Exile up to one target Saga card from a graveyard. Copy its chapter II ability.\nIII — Exile up to one target Saga card from a graveyard. Copy its chapter III ability.",
    );
    assert!(
        belzenlok.strictly_compiled,
        "errors: {:?}",
        belzenlok.faces[0].errors
    );
    let belz_json = serde_json::to_string(&belzenlok.faces[0]).unwrap();
    assert!(belz_json.contains("\"CopyChapterAbility\""));
    assert!(belz_json.contains("\"chapter\":3"));

    let scaled = compile_single(
        "Scaled Destruction",
        "Sorcery",
        "Choose one or more —\n• Destroy all small creatures.\n• Destroy all medium creatures.\n• Destroy all large creatures.",
    );
    assert!(
        scaled.strictly_compiled,
        "errors: {:?}",
        scaled.faces[0].errors
    );
    let scaled_json = serde_json::to_string(&scaled.faces[0]).unwrap();
    assert!(scaled_json.contains("\"CreatureSize\":\"Small\""));
    assert!(scaled_json.contains("\"CreatureSize\":\"Medium\""));
    assert!(scaled_json.contains("\"CreatureSize\":\"Large\""));

    let pick_poison = compile_single(
        "Pick Your Poison",
        "Sorcery",
        "Choose any number of modes that total exactly 4. You may choose the same mode more than once.\n[1] Put a +1/+1 counter on target creature.\n[2] Create a 1/1 black Snake creature token with deathtouch.\n[4] All creatures get -2/-2 until end of turn.",
    );
    assert!(
        pick_poison.strictly_compiled,
        "errors: {:?}",
        pick_poison.faces[0].errors
    );
    let pyp_json = serde_json::to_string(&pick_poison.faces[0]).unwrap();
    assert!(pyp_json.contains("\"WeightedBudgetModal\""));
    assert!(pyp_json.contains("\"exact_total\":4"));
    assert!(pyp_json.contains("\"allow_repeat\":true"));

    let tibalt = compile_single(
        "Tibalt the Chaotic",
        "Legendary Planeswalker — Tibalt",
        "+1: Cast a copy of one of the following cards chosen at random—Ignorant Bliss, Crack the Earth, Blazing Volley.\n−3: Cast a copy of one of the following cards chosen at random—Seething Song, Dance with Devils, Flamebreak.\n−6: Cast a copy of one of the following cards chosen at random—Hellion Eruption, Insurrection, Warp World.",
    );
    assert!(
        tibalt.strictly_compiled,
        "errors: {:?}",
        tibalt.faces[0].errors
    );
    assert!(
        serde_json::to_string(&tibalt.faces[0])
            .unwrap()
            .contains("\"ChooseRandomCardFromList\"")
    );

    let jund = compile_single(
        "Jund 'Em Out",
        "Sorcery",
        "Retrace\nChoose one at random. Create a copy of the chosen card. You may cast the copy without paying its mana cost.\n• Abrupt Decay\n• Blightning\n• Bloodbraid Elf\n• Lightning Bolt\n• Liliana of the Veil\n• Tarmogoyf",
    );
    assert!(jund.strictly_compiled, "errors: {:?}", jund.faces[0].errors);
    let jund_json = serde_json::to_string(&jund.faces[0]).unwrap();
    assert!(jund_json.contains("\"ChooseRandomCardFromList\""));
    assert!(jund_json.contains("\"without_paying_mana_cost\":true"));

    let praetor = compile_single(
        "Who's That Praetor?",
        "Sorcery",
        "Choose one at random. Create a token that's a copy of the chosen card.\n• Elesh Norn, Mother of Machines\n• Jin-Gitaxias, Progress Tyrant\n• Sheoldred, the Apocalypse\n• Urabrask, Heretic Praetor\n• Vorinclex, Monstrous Raider\n• Ebon Praetor",
    );
    assert!(
        praetor.strictly_compiled,
        "errors: {:?}",
        praetor.faces[0].errors
    );
    assert!(
        serde_json::to_string(&praetor.faces[0])
            .unwrap()
            .contains("\"CreateTokenCopy\"")
    );

    let pw = compile_single(
        "Planeswalkerificate",
        "Enchantment — Aura",
        "Enchant creature you control\nEnchanted creature is a planeswalker in addition to its other types. Its toughness becomes its loyalty. It can't block and gains the following abilities —\n+1: Add {R}{R}.\n−1: Exile the top card of your library. You may play it this turn.\n−X: This planeswalker deals X damage to any target.",
    );
    assert!(pw.strictly_compiled, "errors: {:?}", pw.faces[0].errors);
    let pw_json = serde_json::to_string(&pw.faces[0]).unwrap();
    assert!(pw_json.contains("\"ToughnessBecomesLoyalty\""));
    assert!(pw_json.contains("\"GrantLoyaltyAbilities\""));
    assert!(
        pw_json.contains(
            "\"RuleRestriction\":{\"subject\":{\"Anaphora\":\"EnchantedCreature\"},\"rule\":\"CantBlock\""
        ),
        "Planeswalkerificate must resolve `It can't block` to EnchantedCreature, got: {pw_json}"
    );

    let marchesa = compile_single(
        "Marchesa's Surprise Party",
        "Conspiracy — Secret Mission",
        "• You've cast three or more spells this turn.\n• An opponent lost 6 or more life this turn.\n• There are nine or more cards in your graveyard.\nReward — Draw a card.",
    );
    assert!(
        marchesa.strictly_compiled,
        "errors: {:?}",
        marchesa.faces[0].errors
    );
    assert!(
        serde_json::to_string(&marchesa.faces[0])
            .unwrap()
            .contains("\"SecretMission\"")
    );

    let call_grave = compile_single(
        "Call from the Grave",
        "Sorcery",
        "Put a random creature from a random graveyard into play under your control. Call from the Grave deals to you an amount of damage equal to that creature's casting cost.",
    );
    assert!(
        call_grave.strictly_compiled,
        "errors: {:?}",
        call_grave.faces[0].errors
    );
    let cg_json = serde_json::to_string(&call_grave.faces[0]).unwrap();
    assert!(cg_json.contains("\"PutRandomFromRandomGraveyard\""));
    assert!(cg_json.contains("\"ManaValue\""));

    let red_herring = compile_single(
        "Red Herring",
        "Creature — Fish",
        "{1}{U}: Exchange Red Herring from your hand with a permanent you control on the battlefield or a spell you control on the stack. If that permanent or spell was the target of a spell or ability, change that target to Red Herring.",
    );
    assert!(
        red_herring.strictly_compiled,
        "errors: {:?}",
        red_herring.faces[0].errors
    );
    let rh_json = serde_json::to_string(&red_herring.faces[0]).unwrap();
    assert!(rh_json.contains("\"ExchangeFromHandWithPermanentOrSpell\""));
    assert!(rh_json.contains("\"RetargetPriorExchangeTargetToSelf\""));

    let flanking_licid = compile_single(
        "Flanking Licid",
        "Summon Licid",
        "{R}, {T}: Flanking Licid loses this ability and becomes a creature enchantment that reads \"Enchanted creature gains flanking\" instead of a creature. Move Flanking Licid onto target creature. You may pay {R} to end this effect.",
    );
    assert!(
        flanking_licid.strictly_compiled,
        "errors: {:?}",
        flanking_licid.faces[0].errors
    );
    assert!(
        serde_json::to_string(&flanking_licid.faces[0])
            .unwrap()
            .contains("\"LicidAttachWithStatic\"")
    );

    let throat_wolf = compile_single(
        "Throat Wolf",
        "Summon Wolf",
        "You may cast Throat Wolf during an opponent's combat phase.\nFirstest strike\nAfter each opponent's first combat phase of each turn, there is an additional combat phase. Only Throat Wolf can attack during that combat phase.",
    );
    assert!(
        throat_wolf.strictly_compiled,
        "errors: {:?}",
        throat_wolf.faces[0].errors
    );
    let tw_json = serde_json::to_string(&throat_wolf.faces[0]).unwrap();
    assert!(tw_json.contains("\"FirstestStrike\""));
    assert!(tw_json.contains("\"MayCastDuringOpponentsCombat\""));
    assert!(tw_json.contains("\"AdditionalCombatAfterOpponentsFirstCombat\""));

    let zyym = compile_single(
        "Zyym, Mesmeric Lord",
        "Legendary Creature — Vampire Wizard",
        "Flying, deathtouch\nWhen Zyym, Mesmeric Lord enters the battlefield, target opponent chooses an order for the cards in their hand, then reveals them one by one until you say stop. That player then discards the most recently revealed card.",
    );
    assert!(zyym.strictly_compiled, "errors: {:?}", zyym.faces[0].errors);
    assert!(
        serde_json::to_string(&zyym.faces[0])
            .unwrap()
            .contains("\"OrderAndRevealHandUntilStopThenDiscardLast\"")
    );

    let xyru = compile_single(
        "Xyru Specter",
        "Summon — Specter",
        "Flying\nWhenever Xyru Specter deals damage to an opponent, that player discards a card unless they challenge you. If challenged, and you show them two black cards in your hand, they must discard two cards.",
    );
    assert!(xyru.strictly_compiled, "errors: {:?}", xyru.faces[0].errors);
    assert!(
        serde_json::to_string(&xyru.faces[0])
            .unwrap()
            .contains("\"DiscardUnlessChallenged\"")
    );

    let squidnapper = compile_single(
        "Squidnapper",
        "Creature — Squid Pirate",
        "When Squidnapper enters, gain control of target creature an opponent controls until Squidnapper leaves the battlefield or that player pays the ransom.\nRansom — {6} and 2 life",
    );
    assert!(
        squidnapper.strictly_compiled,
        "errors: {:?}",
        squidnapper.faces[0].errors
    );
    let sq_json = serde_json::to_string(&squidnapper.faces[0]).unwrap();
    assert!(sq_json.contains("\"UntilSourceLeavesOrRansomPaid\""));
    assert!(sq_json.contains("\"Ransom\""));

    let meandered = compile_single(
        "Meandered Towershell",
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature has islandwalk and \"Whenever this creature attacks, exile it and Meandered Towershell. Return it to the battlefield under your control tapped and attacking at the beginning of the declare attackers step on your next turn, then return Meandered Towershell to the battlefield under its owner's control attached to that creature.\"",
    );
    assert!(
        meandered.strictly_compiled,
        "errors: {:?}",
        meandered.faces[0].errors
    );

    let defender_queue = compile_single(
        "Defender of the Queue",
        "Creature — Centaur Soldier",
        "Positioning\nAdjacent creatures to the left and right of Defender of the Queue get +1/+1 and have vigilance.",
    );
    assert!(
        defender_queue.strictly_compiled,
        "errors: {:?}",
        defender_queue.faces[0].errors
    );
    assert!(
        serde_json::to_string(&defender_queue.faces[0])
            .unwrap()
            .contains("\"AdjacentTo\"")
    );

    // 2. Clean Un-Set Primitives
    let awol = compile_single(
        "AWOL",
        "Instant",
        "Exile target attacking creature. Then remove it from the game. Then put it into the absolutely-removed-from-the-freaking-game-forever zone.",
    );
    assert!(awol.strictly_compiled, "errors: {:?}", awol.faces[0].errors);
    let awol_json = serde_json::to_string(&awol.faces[0]).unwrap();
    assert!(awol_json.contains("\"RemoveFromGame\""));
    assert!(awol_json.contains("\"AbsolutelyRemovedFromTheFreakingGameForever\""));

    let smart_ass = compile_single(
        "Smart Ass",
        "Creature — Donkey Wizard",
        "Whenever this creature attacks, choose a card name. If defending player has no cards with the chosen name in their hand, they may reveal their hand. If they don't reveal their hand, this creature can't be blocked this turn.",
    );
    assert!(
        smart_ass.strictly_compiled,
        "errors: {:?}",
        smart_ass.faces[0].errors
    );
    let sa_json = serde_json::to_string(&smart_ass.faces[0]).unwrap();
    assert!(sa_json.contains("\"PlayerHasNoCardsWithChosenNameInHand\""));
    assert!(sa_json.contains("\"PlayerDidNotRevealHand\""));

    let push_luck = compile_single(
        "Push Your Luck",
        "Artifact — Attraction",
        "Visit — Reveal cards from the top of your library until you decide to stop. If the total mana value of the cards revealed this way is 7 or less, create a 2/2 pink Teddy Bear creature token. If the total is exactly 7, claim the prize Shuffle the revealed cards into your library.\nPrize — Put five +1/+1 counters on a Teddy Bear you control. It gains haste. Sacrifice this Attraction and open an Attraction.",
    );
    assert!(
        push_luck.strictly_compiled,
        "errors: {:?}",
        push_luck.faces[0].errors
    );
    let pl_json = serde_json::to_string(&push_luck.faces[0]).unwrap();
    assert!(pl_json.contains("\"RevealTopUntilDecideToStop\""));
    assert!(pl_json.contains("\"RevealedTotalManaValue\""));

    let burning_cinder = compile_single(
        "Burning Cinder Fury of Crimson Chaos Fire",
        "Enchantment",
        "Whenever any player taps a permanent, that player chooses one of their opponents. The chosen player gains control of that permanent at the beginning of the next end step.\nAt the beginning of each player's end step, if that player didn't tap any nonland permanents that turn, this enchantment deals 3 damage to that player.",
    );
    assert!(
        burning_cinder.strictly_compiled,
        "errors: {:?}",
        burning_cinder.faces[0].errors
    );
    let bc_json = serde_json::to_string(&burning_cinder.faces[0]).unwrap();
    assert!(bc_json.contains("\"PlayerTapsPermanent\""));
    assert!(bc_json.contains("\"PlayerDidNotTapPermanentThisTurn\""));

    let ultimate_nightmare = compile_single(
        "The Ultimate Nightmare of Wizards of the Coast® Customer Service",
        "Sorcery",
        "The Ultimate Nightmare of Wizards of the Coast® Customer Service deals X damage to each of Y target creatures and Z target players or planeswalkers.",
    );
    assert!(
        ultimate_nightmare.strictly_compiled,
        "errors: {:?}",
        ultimate_nightmare.faces[0].errors
    );
    let un_json = serde_json::to_string(&ultimate_nightmare.faces[0]).unwrap();
    assert!(un_json.contains("\"NamedVariable\":\"Y\""));
    assert!(un_json.contains("\"NamedVariable\":\"Z\""));

    let bingo = compile_single(
        "B-I-N-G-O",
        "Creature — Dog",
        "Trample\nWhenever a player casts a spell, put a chip counter on its mana value.\nThis creature gets +9/+9 for each set of three numbers in a row with chip counters on them.",
    );
    assert!(
        bingo.strictly_compiled,
        "errors: {:?}",
        bingo.faces[0].errors
    );
    let bingo_json = serde_json::to_string(&bingo.faces[0]).unwrap();
    assert!(bingo_json.contains("\"PutCounterOnManaValue\""));
    assert!(bingo_json.contains("\"BingoRowsWithCounter\""));

    let time_machine = compile_single(
        "Time Machine",
        "Artifact",
        "{T}: Exile this artifact and target nontoken creature you own. Return them to the battlefield at the beginning of your upkeep on your turn X in the next game you play with one of your opponents in this game, where X is the mana value of the exiled creature.",
    );
    assert!(
        time_machine.strictly_compiled,
        "errors: {:?}",
        time_machine.faces[0].errors
    );
    assert!(
        serde_json::to_string(&time_machine.faces[0])
            .unwrap()
            .contains("\"NextGameUpkeepOnTurn\"")
    );

    let ambiguity = compile_single(
        "Ambiguity",
        "Enchantment",
        "Whenever a player plays a spell that counters a spell that has been played or a player plays a spell that comes into play with counters, that player may counter the next spell played or put an additional counter on a permanent that has already been played, but not countered.",
    );
    assert!(
        ambiguity.strictly_compiled,
        "errors: {:?}",
        ambiguity.faces[0].errors
    );
    let amb_json = serde_json::to_string(&ambiguity.faces[0]).unwrap();
    assert!(amb_json.contains("\"AmbiguitySpellPlayed\""));
    assert!(amb_json.contains("\"AmbiguityCounterOrAddCounter\""));

    let sly_spy_left = compile_single(
        "Sly Spy",
        "Creature — Human Spy",
        "Whenever this creature deals combat damage to a player, you may destroy target creature facing left in its art.",
    );
    assert!(
        sly_spy_left.strictly_compiled,
        "errors: {:?}",
        sly_spy_left.faces[0].errors
    );
    assert!(
        serde_json::to_string(&sly_spy_left.faces[0])
            .unwrap()
            .contains("\"FacingInArt\":\"Left\"")
    );

    let log_flume = compile_single(
        "Log Flume",
        "Artifact — Attraction",
        "Visit — Choose up to four creatures you control. Those creatures jump in a log until end of turn.",
    );
    assert!(
        log_flume.strictly_compiled,
        "errors: {:?}",
        log_flume.faces[0].errors
    );
    assert!(
        serde_json::to_string(&log_flume.faces[0])
            .unwrap()
            .contains("\"JumpInALog\"")
    );

    let gerrymandering = compile_single(
        "Gerrymandering",
        "Sorcery",
        "Exile all lands. Give each player a number of those cards chosen at random equal to the number of those cards the player controlled. Each player returns those cards to the battlefield under their control.",
    );
    assert!(
        gerrymandering.strictly_compiled,
        "errors: {:?}",
        gerrymandering.faces[0].errors
    );
    assert!(
        serde_json::to_string(&gerrymandering.faces[0])
            .unwrap()
            .contains("\"RedistributeExiledCardsRandomlyByPriorController\"")
    );

    let richard = compile_single(
        "Richard Garfield, Ph.D.",
        "Legendary Creature — Human Designer",
        "You may play cards as though they were other cards of your choice with the same mana cost. You can't choose the same card twice.",
    );
    assert!(
        richard.strictly_compiled,
        "errors: {:?}",
        richard.faces[0].errors
    );
    assert!(
        serde_json::to_string(&richard.faces[0])
            .unwrap()
            .contains("\"MayPlayCardsAsOtherCardsWithSameManaCost\"")
    );

    // 3. Stage-2 Upstream Regression Guards
    // (a) `Target <X> or <Y> <verb>...` must NOT split into `Effect::TargetOnly` (`Oko, Thief of Crowns`), while `Indicate` still parses.
    let oko = compile_single(
        "Oko, Thief of Crowns",
        "Legendary Planeswalker — Oko",
        "+1: Target artifact or creature loses all abilities and becomes a green Elk creature with base power and toughness 3/3.",
    );
    assert!(oko.strictly_compiled, "errors: {:?}", oko.faces[0].errors);
    assert!(
        !serde_json::to_string(&oko.faces[0])
            .unwrap()
            .contains("\"TargetOnly\""),
        "Oko must not parse via TargetOnly"
    );
    let indicate = compile_single("Indicate", "Sorcery", "Target permanent.");
    assert!(
        indicate.strictly_compiled,
        "errors: {:?}",
        indicate.faces[0].errors
    );
    assert!(
        serde_json::to_string(&indicate.faces[0])
            .unwrap()
            .contains("\"TargetOnly\"")
    );

    // (b) `Wayta, Trainer Prodigy` must emit `AdditionalOnDealtDamage`, not `AdditionalTriggers`.
    let wayta = compile_single(
        "Wayta, Trainer Prodigy",
        "Legendary Creature — Human Warrior",
        "If a creature you control being dealt damage causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.",
    );
    assert!(
        wayta.strictly_compiled,
        "errors: {:?}",
        wayta.faces[0].errors
    );
    assert!(
        serde_json::to_string(&wayta.faces[0])
            .unwrap()
            .contains("\"AdditionalOnDealtDamage\"")
    );

    // (c) `Dawn of a New Age` must emit `CounterKind::Named("hope")`, not `StunOrKeyword(Hope)`.
    let dawn = compile_single(
        "Dawn of a New Age",
        "Enchantment",
        "This enchantment enters with a hope counter on it for each creature you control.",
    );
    assert!(dawn.strictly_compiled, "errors: {:?}", dawn.faces[0].errors);
    let dawn_json = serde_json::to_string(&dawn.faces[0]).unwrap();
    assert!(dawn_json.contains("\"Named\":\"hope\""));
    assert!(!dawn_json.contains("\"StunOrKeyword\":\"Hope\""));

    // (d) `Dictate of Karametra` must NOT be shadowed by `PlayerTapsPermanent`.
    let dictate = compile_single(
        "Dictate of Karametra",
        "Enchantment",
        "Flash\nWhenever a player taps a land for mana, that player adds one mana of any type that land produced.",
    );
    assert!(
        dictate.strictly_compiled,
        "errors: {:?}",
        dictate.faces[0].errors
    );
    assert!(
        !serde_json::to_string(&dictate.faces[0])
            .unwrap()
            .contains("\"PlayerTapsPermanent\"")
    );

    // (e) `Displaced Dinosaurs`: `a 7/7 Dinosaur creature` must put `Creature` in `add_types`, not `subtypes`.
    let displaced_vocab =
        Vocabulary::from_creature_members(&["Dinosaur".to_string(), "Creature".to_string()]);
    let displaced = compile_card_v2(
        &CardInput {
            oracle_id: "test-displaced",
            name: "Displaced Dinosaurs",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Displaced Dinosaurs",
                type_line: "Creature — Dinosaur",
                oracle_text: "As a historic permanent you control enters, it becomes a 7/7 Dinosaur creature in addition to its other types.",
            }],
        },
        &displaced_vocab,
    );
    assert!(
        displaced.strictly_compiled,
        "errors: {:?}",
        displaced.faces[0].errors
    );
    let disp_json = serde_json::to_string(&displaced.faces[0]).unwrap();
    assert!(disp_json.contains("\"subtypes\":[\"Dinosaur\"]"));
    assert!(!disp_json.contains("\"add_types\":0"));

    // (f) `Hylda of the Icy Crown`: tapping an opponent's creature must emit `TapOpponentCreature`, not `PlayerTapsPermanent`.
    let hylda = compile_single(
        "Hylda of the Icy Crown",
        "Legendary Creature — Human Warlock",
        "Whenever you tap an untapped creature an opponent controls, draw a card.",
    );
    assert!(
        hylda.strictly_compiled,
        "errors: {:?}",
        hylda.faces[0].errors
    );
    let hylda_json = serde_json::to_string(&hylda.faces[0]).unwrap();
    assert!(hylda_json.contains("\"TapOpponentCreature\""));
    assert!(!hylda_json.contains("\"PlayerTapsPermanent\""));

    // 4. Fail-Closed Negative Tests
    let bad_ransom = compile_single(
        "Bad Ransom",
        "Creature — Pirate",
        "Ransom — unparseable nonsense",
    );
    assert!(!bad_ransom.strictly_compiled);

    let bad_licid = compile_single(
        "Bad Licid",
        "Creature — Licid",
        "{R}, {T}: Bad Licid loses this ability and becomes a creature enchantment that reads \"Do unparseable nonsense\" instead of a creature. Move Bad Licid onto target creature. You may pay {R} to end this effect.",
    );
    assert!(!bad_licid.strictly_compiled);

    let bad_secret_mission = compile_single(
        "Bad Mission",
        "Conspiracy — Secret Mission",
        "• Unparseable condition text.\nReward — Draw a card.",
    );
    assert!(!bad_secret_mission.strictly_compiled);
}

#[test]
fn clean_slate_parser_wave_12_primitives() {
    // 1. Playtest Cluster (9 cards)
    let creepy = compile_single(
        "Creepy Crawler",
        "Creature — Insect Horror",
        "Menace, reach\nWhenever Creepy Crawler deals combat damage to a player who is afraid of you, that player discards a card and you draw a card.",
    );
    assert!(
        creepy.strictly_compiled,
        "errors: {:?}",
        creepy.faces[0].errors
    );
    assert!(
        serde_json::to_string(&creepy.faces[0])
            .unwrap()
            .contains("\"PlayerAfraidOf\"")
    );

    let kicker = compile_single(
        "All-Star Kicker",
        "Creature — Human",
        "Assist kicker {3}\nWhen All-Star Kicker enters the battlefield, your team may pass the ball. Then if All-Star Kicker was kicked, creatures your team controls get +1/+1 and gain haste until end of turn.",
    );
    assert!(
        kicker.strictly_compiled,
        "errors: {:?}",
        kicker.faces[0].errors
    );
    assert!(
        serde_json::to_string(&kicker.faces[0])
            .unwrap()
            .contains("\"PassTheBall\"")
    );

    let dig = compile_single(
        "Graveyard Dig",
        "Sorcery",
        "Return up to two target [black or green] creature cards from your graveyard to your hand.\nYou may cast this spell for {2}{B/G}{B/G}. If you do, ignore the bracketed text.",
    );
    assert!(dig.strictly_compiled, "errors: {:?}", dig.faces[0].errors);
    assert!(
        serde_json::to_string(&dig.faces[0])
            .unwrap()
            .contains("\"AlternativeCastIgnoreBracketedText\"")
    );

    let blurry = compile_single(
        "Blurry Visionary",
        "Creature — Human Wizard",
        "When Blurry Visionary enters the battlefield, look at the top two cards of your library and put them back-to-back in the same sleeve with either card in front. They become a modal double-faced card for the rest of the game. Then put that card into your hand.",
    );
    assert!(
        blurry.strictly_compiled,
        "errors: {:?}",
        blurry.faces[0].errors
    );
    let blurry_json = serde_json::to_string(&blurry.faces[0]).unwrap();
    assert!(blurry_json.contains("\"PutBackToBackInSameSleeve\""));
    assert!(blurry_json.contains("\"BecomeModalDoubleFacedCard\""));

    let dci = compile_single(
        "Duelists' Convocation International",
        "Artifact",
        "When Duelists' Convocation International enters the battlefield, choose a 10-digit number at random and write it down.\nWhenever you play a land or cast a spell, if it shares a mana value with one or more uncrossed digits in the chosen number, cross out one of those digits and draw a card. Then if all ten digits are crossed out, you win the game.",
    );
    assert!(dci.strictly_compiled, "errors: {:?}", dci.faces[0].errors);
    let dci_json = serde_json::to_string(&dci.faces[0]).unwrap();
    assert!(dci_json.contains("\"ChooseRandomDigits\":{\"count\":10}"));
    assert!(dci_json.contains("\"SharesManaValueWithUncrossedDigit\""));
    assert!(dci_json.contains("\"CrossOutMatchingDigit\""));
    assert!(dci_json.contains("\"AllChosenDigitsCrossedOut\":{\"count\":10}"));

    let alberix = compile_single(
        "Alberix, the Trade Planet",
        "Legendary Artifact — Planet",
        "Planet\nTrade Routes — At the beginning of your precombat main phase, choose one —\n• Discard a card. If you do, put two of Alberix's resources into its owner's hand.\n• Exile the top card of your library as a resource.",
    );
    assert!(
        alberix.strictly_compiled,
        "errors: {:?}",
        alberix.faces[0].errors
    );
    let alberix_json = serde_json::to_string(&alberix.faces[0]).unwrap();
    assert!(alberix_json.contains("\"Planet\""));
    assert!(alberix_json.contains("\"PutSourceResourcesIntoOwnersHand\""));
    assert!(alberix_json.contains("\"ExileTopAsResource\""));

    let hareish = compile_single(
        "Champion of the Hareish",
        "Creature — Rabbit Warrior",
        "Buddy list\nWhenever another creature enters the battlefield under your control, put a +1/+1 counter on Champion of the Hareish if one of that creature's creature types is on your buddy list. Otherwise, write one of its creature types on your buddy list.",
    );
    assert!(
        hareish.strictly_compiled,
        "errors: {:?}",
        hareish.faces[0].errors
    );
    let hareish_json = serde_json::to_string(&hareish.faces[0]).unwrap();
    assert!(hareish_json.contains("\"BuddyList\""));
    assert!(hareish_json.contains("\"ObjectCreatureTypeOnBuddyList\""));
    assert!(hareish_json.contains("\"WriteObjectCreatureTypeOnBuddyList\""));

    let whammy = compile_single(
        "Whammy Burn",
        "Sorcery",
        "Shuffle your whammy deck, then reveal cards from the top of your whammy deck until you reveal an Island or choose to stop. Then, if no Islands were revealed this way, Whammy Burn deals X damage to any target, where X is the number of cards revealed.",
    );
    assert!(
        whammy.strictly_compiled,
        "errors: {:?}",
        whammy.faces[0].errors
    );
    let whammy_json = serde_json::to_string(&whammy.faces[0]).unwrap();
    assert!(whammy_json.contains("\"WhammyDeck\""));
    assert!(whammy_json.contains("\"ShuffleZone\""));
    assert!(whammy_json.contains("\"RevealTopOfZoneUntilOrStop\""));
    assert!(whammy_json.contains("\"RevealedThisWay\""));

    let volcano = compile_single(
        "Problematic Volcano",
        "Enchantment",
        "When Problematic Volcano enters, it deals 4 damage to any target. Then, starting with you, each player assigns their creatures to the left or right of the volcano. Creatures enter to the left or right of the volcano.\nCreatures can't block creatures on the other side of the volcano.",
    );
    assert!(
        volcano.strictly_compiled,
        "errors: {:?}",
        volcano.faces[0].errors
    );
    let volcano_json = serde_json::to_string(&volcano.faces[0]).unwrap();
    assert!(volcano_json.contains("\"AssignCreaturesToBattlefieldSide\""));
    assert!(volcano_json.contains("\"CreaturesEnterOnBattlefieldSide\""));
    assert!(volcano_json.contains("\"OnOtherSideOfSource\""));

    // 2. Un-Sets Game-State & Card-Metadata Cluster (18 cards)
    let mine = compile_single(
        "Mine, Mine, Mine!",
        "Enchantment",
        "When this enchantment enters, each player puts their library into their hand.\nPlayers have no maximum hand size and don't lose the game for drawing from an empty library.\nEach player can't cast more than one spell each turn.\nWhen this enchantment leaves the battlefield, each player shuffles their hand and graveyard into their library.",
    );
    assert!(mine.strictly_compiled, "errors: {:?}", mine.faces[0].errors);
    let mine_json = serde_json::to_string(&mine.faces[0]).unwrap();
    assert!(mine_json.contains("\"PutLibraryIntoHand\""));
    assert!(mine_json.contains("\"CantLoseForEmptyLibrary\""));

    let topsy = compile_single(
        "Topsy Turvy",
        "Enchantment",
        "The phases of each player's turn are reversed.\nAs long as there are more than two players in the game, the turn order is reversed.",
    );
    assert!(
        topsy.strictly_compiled,
        "errors: {:?}",
        topsy.faces[0].errors
    );
    let topsy_json = serde_json::to_string(&topsy.faces[0]).unwrap();
    assert!(topsy_json.contains("\"ReverseTurnPhases\""));
    assert!(topsy_json.contains("\"ReverseTurnOrder\""));
    assert!(topsy_json.contains("\"PlayerCount\""));

    let blank_card = compile_single(
        "_____",
        "Creature — Shapeshifter",
        "{1}: This card's name becomes the card name of your choice. Activate anywhere, anytime.",
    );
    assert!(
        blank_card.strictly_compiled,
        "errors: {:?}",
        blank_card.faces[0].errors
    );
    let blank_json = serde_json::to_string(&blank_card.faces[0]).unwrap();
    assert!(blank_json.contains("\"BecomeChosenCardName\""));
    assert!(blank_json.contains("\"AnywhereAnytime\""));

    let inhumaniac = compile_single(
        "Inhumaniac",
        "Creature — Brainiac",
        "At the beginning of your upkeep, roll a six-sided die. On a 3 or 4, put a +1/+1 counter on this creature. On a 5 or higher, put two +1/+1 counters on it. On a 1, remove all +1/+1 counters from this creature.",
    );
    assert!(
        inhumaniac.strictly_compiled,
        "errors: {:?}",
        inhumaniac.faces[0].errors
    );
    let inh_json = serde_json::to_string(&inhumaniac.faces[0]).unwrap();
    assert!(inh_json.contains("\"DieRollResultBranch\""));
    assert!(inh_json.contains("\"min\":3,\"max\":4"));
    assert!(inh_json.contains("\"min\":1,\"max\":1"));
    assert!(inh_json.contains("\"PutCounters\""));
    assert!(inh_json.contains("\"RemoveCounters\""));

    let oddly = compile_single(
        "Oddly Uneven",
        "Sorcery",
        "Choose one —\n• Destroy each creature with an odd number of words in its name.\n• Destroy each creature with an even number of words in its name.",
    );
    assert!(
        oddly.strictly_compiled,
        "errors: {:?}",
        oddly.faces[0].errors
    );
    let oddly_json = serde_json::to_string(&oddly.faces[0]).unwrap();
    assert!(oddly_json.contains("\"NameWordCountParity\":{\"odd\":true}"));
    assert!(oddly_json.contains("\"NameWordCountParity\":{\"odd\":false}"));

    let horizon = compile_single(
        "Main Event Horizon",
        "Sorcery",
        "As an additional cost to cast this spell, choose A through M or N through Z.\nDestroy each creature whose name begins with a letter in the chosen range.",
    );
    assert!(
        horizon.strictly_compiled,
        "errors: {:?}",
        horizon.faces[0].errors
    );
    let horizon_json = serde_json::to_string(&horizon.faces[0]).unwrap();
    assert!(horizon_json.contains("\"ChooseLetterRange\""));
    assert!(horizon_json.contains("\"NameBeginsWithLetterInChosenRange\""));

    let trapezist = compile_single(
        "Treacherous Trapezist",
        "Creature — Human Performer",
        "Flying\nWhenever you cast an alliterative spell, scry 2.\nOther alliterative creatures you control have flying.",
    );
    assert!(
        trapezist.strictly_compiled,
        "errors: {:?}",
        trapezist.faces[0].errors
    );
    assert!(
        serde_json::to_string(&trapezist.faces[0])
            .unwrap()
            .contains("\"Alliterative\"")
    );

    let sst = compile_single(
        "Super Secret Tech",
        "Artifact",
        "Premium spells cost {1} less to cast.\nPremium creatures get +1/+1.",
    );
    assert!(sst.strictly_compiled, "errors: {:?}", sst.faces[0].errors);
    assert!(
        serde_json::to_string(&sst.faces[0])
            .unwrap()
            .contains("\"Premium\"")
    );

    let staff = compile_single(
        "Staff of the Letter Magus",
        "Artifact",
        "As this artifact enters, choose a consonant other than N, R, S, or T.\nWhenever a player casts a spell, you gain 1 life for each time the chosen letter appears in that spell's name.",
    );
    assert!(
        staff.strictly_compiled,
        "errors: {:?}",
        staff.faces[0].errors
    );
    let staff_json = serde_json::to_string(&staff.faces[0]).unwrap();
    assert!(staff_json.contains("\"AsEntersChooseConsonantExcluding\""));
    assert!(staff_json.contains("\"ChosenLetterOccurrencesInSpellName\""));

    let stet = compile_single(
        "Stet, Draconic Proofreader",
        "Legendary Creature — Dragon",
        "Flying\nWhenever Stet attacks, you may exile a card from your graveyard. When you do, Stet deals 4 damage to any target whose name begins with the same letter as the exiled card.\n{W}: Delete the first letter of target permanent or player's name until end of turn.",
    );
    assert!(stet.strictly_compiled, "errors: {:?}", stet.faces[0].errors);
    let stet_json = serde_json::to_string(&stet.faces[0]).unwrap();
    assert!(stet_json.contains("\"NameBeginsWithSameLetterAsExiled\""));
    assert!(stet_json.contains("\"DeleteFirstLetterOfName\""));

    let bottling = compile_single(
        "World-Bottling Kit",
        "Artifact",
        "{5}, Sacrifice this artifact: Choose a Magic set. Exile all permanents with that set's expansion symbol except for basic lands.",
    );
    assert!(
        bottling.strictly_compiled,
        "errors: {:?}",
        bottling.faces[0].errors
    );
    let bot_json = serde_json::to_string(&bottling.faces[0]).unwrap();
    assert!(bot_json.contains("\"ChooseMagicSet\""));
    assert!(bot_json.contains("\"HasChosenSetExpansionSymbol\""));

    let selfie = compile_single(
        "Selfie Preservation",
        "Sorcery",
        "Search your library for a basic land card and reveal it. If there's a tree in its art, put it onto the battlefield tapped. Otherwise, put it into your hand. Then shuffle.",
    );
    assert!(
        selfie.strictly_compiled,
        "errors: {:?}",
        selfie.faces[0].errors
    );
    assert!(
        serde_json::to_string(&selfie.faces[0])
            .unwrap()
            .contains("\"ItemInArt\":{\"item\":\"tree\"}")
    );

    let ignacio = compile_single(
        "Ignacio of Myra's Marvels",
        "Legendary Creature — Human",
        "As Ignacio of Myra's Marvels enters, choose armor, blood, book, bottle, fang, fire, scroll, spear, sword, or water.\nWhenever you cast a spell with the chosen object in its art, create two Treasure tokens.\nPartner",
    );
    assert!(
        ignacio.strictly_compiled,
        "errors: {:?}",
        ignacio.faces[0].errors
    );
    assert!(
        serde_json::to_string(&ignacio.faces[0])
            .unwrap()
            .contains("\"ChosenObjectInArt\"")
    );

    let park_map = compile_single(
        "Park Map",
        "Artifact",
        "{1}, Sacrifice this artifact: Search your library for a land card that doesn't have the same art as a permanent you control, reveal it, put it into your hand, then shuffle.",
    );
    assert!(
        park_map.strictly_compiled,
        "errors: {:?}",
        park_map.faces[0].errors
    );
    assert!(
        serde_json::to_string(&park_map.faces[0])
            .unwrap()
            .contains("\"DoesNotShareArtWithControlledPermanent\"")
    );

    let hot = compile_single(
        "Don't Try This at Home",
        "Enchantment",
        "If a hot source you control would deal damage to a permanent or player, it deals that much damage plus 1 instead.\n{1}{R}, Sacrifice this enchantment: It deals damage equal to twice the number of hot cards in your graveyard to target creature or planeswalker.",
    );
    assert!(hot.strictly_compiled, "errors: {:?}", hot.faces[0].errors);
    assert!(
        serde_json::to_string(&hot.faces[0])
            .unwrap()
            .contains("\"HotArt\"")
    );

    let vorthos = compile_single(
        "Vorthos, Steward of Myth",
        "Legendary Creature — Human",
        "As Vorthos, Steward of Myth enters, choose a named Magic character.\nEach spell you cast with the chosen character in its name, flavor text, or art costs {W}{U}{B}{R}{G} less to cast. This effect reduces only the amount of colored mana you pay.",
    );
    assert!(
        vorthos.strictly_compiled,
        "errors: {:?}",
        vorthos.faces[0].errors
    );
    let vor_json = serde_json::to_string(&vorthos.faces[0]).unwrap();
    assert!(vor_json.contains("\"AsEntersChooseNamedMagicCharacter\""));
    assert!(vor_json.contains("\"ChosenCharacterInNameFlavorOrArt\""));

    let rnd = compile_single(
        "Look at Me, I'm R&D",
        "Enchantment",
        "As this enchantment enters, choose a number and a second number one higher or one lower than the first number.\nAll instances of the first chosen number in the full text of each permanent, spell, and card in any zone are changed to the second chosen number.",
    );
    assert!(rnd.strictly_compiled, "errors: {:?}", rnd.faces[0].errors);
    let rnd_json = serde_json::to_string(&rnd.faces[0]).unwrap();
    assert!(rnd_json.contains("\"AsEntersChooseNumberAndAdjacent\""));
    assert!(rnd_json.contains("\"ChangeAllChosenNumberInstancesInText\""));

    let iguanart = compile_single(
        "Abstract Iguanart",
        "Creature — Lizard",
        "Whenever you cast a spell, note the first letter of its artist's name. If that letter wasn't already noted, put a +1/+1 counter on this creature.",
    );
    assert!(
        iguanart.strictly_compiled,
        "errors: {:?}",
        iguanart.faces[0].errors
    );
    let ig_json = serde_json::to_string(&iguanart.faces[0]).unwrap();
    assert!(ig_json.contains("\"NoteFirstLetterOfArtistName\""));
    assert!(ig_json.contains("\"NotedLetterNotAlreadyNoted\""));

    // 3. Fail-Closed Negative Tests
    let bad_alt_cast = compile_single(
        "Bad Bracket Cast",
        "Sorcery",
        "You may cast this spell for banana. If you do, ignore the bracketed text.",
    );
    assert!(!bad_alt_cast.strictly_compiled);

    let bad_die_branch = compile_single(
        "Bad Die Branch",
        "Creature — Brainiac",
        "At the beginning of your upkeep, roll a six-sided die. On a 3 or 4, do unparseable nonsense.",
    );
    assert!(!bad_die_branch.strictly_compiled);

    let bad_letter_range = compile_single(
        "Bad Letter Range",
        "Sorcery",
        "As an additional cost to cast this spell, choose 1 through 9.\nDraw a card.",
    );
    assert!(!bad_letter_range.strictly_compiled);

    let bad_consonant = compile_single(
        "Bad Consonant",
        "Artifact",
        "As this artifact enters, choose a consonant other than 123.",
    );
    assert!(!bad_consonant.strictly_compiled);

    // Audit regression checks: no silent predicate drop on Park Map / Whammy Burn,
    // trailing comma preserved after `name, flavor text, or art`, and `planet counter` stays Named.
    let bad_park = compile_single(
        "Bad Park Map",
        "Artifact",
        "{1}, Sacrifice this artifact: Search your library for a land card that doesn't have the same art as a tapped permanent you control, reveal it, put it into your hand, then shuffle.",
    );
    assert!(!bad_park.strictly_compiled);

    let bad_whammy = compile_single(
        "Bad Whammy",
        "Sorcery",
        "Shuffle your whammy deck, then reveal red cards from the top of your whammy deck until you reveal an Island or choose to stop.",
    );
    assert!(!bad_whammy.strictly_compiled);

    let vorthos_trig = compile_single(
        "Vorthos Trigger",
        "Enchantment",
        "Whenever you cast a spell with the chosen character in its name, flavor text, or art, draw a card.",
    );
    assert!(
        vorthos_trig.strictly_compiled,
        "errors: {:?}",
        vorthos_trig.faces[0].errors
    );

    let planet_ctr = compile_single(
        "Planet Counter Check",
        "Artifact",
        "When this artifact enters, put a planet counter on it.",
    );
    assert!(
        planet_ctr.strictly_compiled,
        "errors: {:?}",
        planet_ctr.faces[0].errors
    );
    assert!(
        serde_json::to_string(&planet_ctr.faces[0])
            .unwrap()
            .contains("\"Named\":\"planet\"")
    );
}

#[test]
fn wave13_un_sets_and_playtest_orthogonal_primitives() {
    // 1. Art-Attribute & Sticker Predicates Cluster (6 cards)
    let haberdasher = compile_single(
        "Goblin Haberdasher",
        "Creature — Goblin Hatificer",
        "Menace\nOther creatures you control wearing hats in their art have menace.",
    );
    assert!(
        haberdasher.strictly_compiled,
        "errors: {:?}",
        haberdasher.faces[0].errors
    );
    assert!(
        serde_json::to_string(&haberdasher.faces[0])
            .unwrap()
            .contains("\"HasHat\":{\"negated\":false}")
    );

    let tapper = compile_single(
        "T.A.P.P.E.R.",
        "Artifact Creature — Clown Robot",
        "{T}, Tap an untapped creature you control that has a hat: Tap target creature.",
    );
    assert!(
        tapper.strictly_compiled,
        "errors: {:?}",
        tapper.faces[0].errors
    );
    assert!(
        serde_json::to_string(&tapper.faces[0])
            .unwrap()
            .contains("\"HasHat\":{\"negated\":false}")
    );

    let rat = compile_single(
        "Rat in the Hat",
        "Creature — Rat Rogue",
        "{T}, Sacrifice this creature: Until end of turn, you may cast target creature card that has a hat from your graveyard.",
    );
    assert!(rat.strictly_compiled, "errors: {:?}", rat.faces[0].errors);
    assert!(
        serde_json::to_string(&rat.faces[0])
            .unwrap()
            .contains("\"HasHat\":{\"negated\":false}")
    );

    let park_reentry = compile_single(
        "Park Re-Entry",
        "Sorcery",
        "Return up to two target creature cards that each have a hat and/or mana value 3 or less from your graveyard to the battlefield.",
    );
    assert!(
        park_reentry.strictly_compiled,
        "errors: {:?}",
        park_reentry.faces[0].errors
    );
    let park_json = serde_json::to_string(&park_reentry.faces[0]).unwrap();
    assert!(park_json.contains("\"AnyOfFilters\""));
    assert!(park_json.contains("\"HasHat\":{\"negated\":false}"));
    assert!(park_json.contains("\"ManaValue\""));

    let haber = compile_single(
        "Haberthrasher",
        "Creature — Human Hatificer Assassin",
        "Deathtouch\nWhenever another creature you control that has a hat enters or a hat sticker is put on a creature you control, each opponent loses 1 life.",
    );
    assert!(
        haber.strictly_compiled,
        "errors: {:?}",
        haber.faces[0].errors
    );
    let haber_json = serde_json::to_string(&haber.faces[0]).unwrap();
    assert!(haber_json.contains("\"HasHat\":{\"negated\":false}"));
    assert!(haber_json.contains("\"PutHatStickerOn\""));

    let jermane = compile_single(
        "Jermane, Pride of the Circus",
        "Legendary Creature — Cat Performer",
        "{G}, {T}: Put two +1/+1 counters on target creature with four or more legs.\n{1}{G}{G}, {T}: Until end of turn, all creatures able to block target creature with four or more legs do so.",
    );
    assert!(
        jermane.strictly_compiled,
        "errors: {:?}",
        jermane.faces[0].errors
    );
    assert!(
        serde_json::to_string(&jermane.faces[0])
            .unwrap()
            .contains("\"HasLegsAtLeast\":4")
    );

    // 2. Die-Roll Tables & Stored/Installed Die Results Cluster (4 cards)
    let strat = compile_single(
        "Strategy, Schmategy",
        "Sorcery",
        "Roll a six-sided die. Strategy, Schmategy has the indicated effect.\n1 — Do nothing.\n2 — Destroy all artifacts.\n3 — Destroy all lands.\n4 — Strategy, Schmategy deals 3 damage to each creature and each player.\n5 — Each player discards their hand and draws seven cards.\n6 — Repeat this process two more times.",
    );
    assert!(
        strat.strictly_compiled,
        "errors: {:?}",
        strat.faces[0].errors
    );
    let strat_json = serde_json::to_string(&strat.faces[0]).unwrap();
    assert!(strat_json.contains("\"ResolveIndicatedTableEffect\""));
    assert!(strat_json.contains("\"NoOp\""));

    let tutor = compile_single(
        "Goblin Tutor",
        "Instant",
        "Roll a six-sided die. If you roll a 1, Goblin Tutor has no effect. Otherwise, search your library for the indicated card, reveal it, put it into your hand, then shuffle.\n2 — A card named Goblin Tutor\n3 — An enchantment\n4 — An artifact\n5 — A creature\n6 — An instant or sorcery",
    );
    assert!(
        tutor.strictly_compiled,
        "errors: {:?}",
        tutor.faces[0].errors
    );
    let tutor_json = serde_json::to_string(&tutor.faces[0]).unwrap();
    assert!(tutor_json.contains("\"SearchLibraryForIndicatedTableCard\""));
    assert!(tutor_json.contains("\"Filter\":"));

    let girder = compile_single(
        "Goblin Girder Gang",
        "Creature — Goblin Employee",
        "Reach\nWhenever you roll a die, if the result isn't stored on this creature, you may store that result on it. When you do, this creature deals 1 damage to any target without a hat.\nThis creature gets +1/+0 for each result stored on it.",
    );
    assert!(
        girder.strictly_compiled,
        "errors: {:?}",
        girder.faces[0].errors
    );
    let girder_json = serde_json::to_string(&girder.faces[0]).unwrap();
    assert!(girder_json.contains("\"DieRollResultNotStoredOnSource\""));
    assert!(girder_json.contains("\"StoreDieRollResultOnSource\""));
    assert!(girder_json.contains("\"HasHat\":{\"negated\":true}"));
    assert!(girder_json.contains("\"StoredDieResultsOnSource\""));

    let sprocketer = compile_single(
        "Socketed Sprocketer",
        "Artifact Creature — Cyborg Knight",
        "{T}: Uninstall all results from this creature, then roll a six-sided die. Install the result on this creature.\nYou may uninstall a result from this creature to use it for a die you rolled.\nUninstall a 6 from this creature: Draw a card.",
    );
    assert!(
        sprocketer.strictly_compiled,
        "errors: {:?}",
        sprocketer.faces[0].errors
    );
    let sprock_json = serde_json::to_string(&sprocketer.faces[0]).unwrap();
    assert!(sprock_json.contains("\"UninstallAllDieResultsFromSource\""));
    assert!(sprock_json.contains("\"InstallDieRollResultOnSource\""));
    assert!(sprock_json.contains("\"UninstallDieResultToReplaceRoll\""));
    assert!(sprock_json.contains("\"UninstallDieResult\":{\"value\":6}"));

    // 3. Game-State, Zone, Copy, Letter, Switch & Trigger Cluster (9 cards)
    let leading = compile_single(
        "Leading Performance",
        "Sorcery",
        "Choose two letters. Put a +1/+1 counter on each creature you control whose name begins with either of the chosen letters.",
    );
    assert!(
        leading.strictly_compiled,
        "errors: {:?}",
        leading.faces[0].errors
    );
    let lead_json = serde_json::to_string(&leading.faces[0]).unwrap();
    assert!(lead_json.contains("\"ChooseLetters\":{\"count\":2}"));
    assert!(lead_json.contains("\"NameBeginsWithEitherChosenLetter\""));

    let cosplay = compile_single(
        "Killer Cosplay",
        "Artifact — Equipment",
        "Whenever this Equipment becomes attached to a creature, choose a creature card name with an identical mana cost. That creature becomes a copy of the card with the chosen name until this Equipment becomes unattached from it.\nEquip {3}",
    );
    assert!(
        cosplay.strictly_compiled,
        "errors: {:?}",
        cosplay.faces[0].errors
    );
    let cosp_json = serde_json::to_string(&cosplay.faces[0]).unwrap();
    assert!(cosp_json.contains("\"IdenticalManaCostToAttached\""));
    assert!(cosp_json.contains("\"UntilSourceUnattached\""));

    let std_proc = compile_single(
        "Standard Procedure",
        "Instant",
        "{1}, Reveal Standard Procedure from your hand: Choose an instant or sorcery card with mana value 3 or less currently legal in the Standard format. Standard Procedure becomes that card until end of turn.",
    );
    assert!(
        std_proc.strictly_compiled,
        "errors: {:?}",
        std_proc.faces[0].errors
    );
    let std_json = serde_json::to_string(&std_proc.faces[0]).unwrap();
    assert!(std_json.contains("\"CurrentlyLegalInFormat\":\"Standard\""));
    assert!(std_json.contains("\"BecomeChosenCard\""));

    let trig_happy = compile_single(
        "Trigger Happy",
        "Instant",
        "Choose a triggered ability of target permanent. It triggers. You control that ability.",
    );
    assert!(
        trig_happy.strictly_compiled,
        "errors: {:?}",
        trig_happy.faces[0].errors
    );
    assert!(
        serde_json::to_string(&trig_happy.faces[0])
            .unwrap()
            .contains("\"TriggerChosenAbilityOfTarget\"")
    );

    let togglodyte = compile_single(
        "Togglodyte",
        "Artifact Creature — Golem",
        "This creature enters turned on.\nWhenever a player casts a spell, toggle this creature's ON/OFF switch.\nAs long as this creature is turned off, it can't attack or block, and prevent all damage it would deal.",
    );
    assert!(
        togglodyte.strictly_compiled,
        "errors: {:?}",
        togglodyte.faces[0].errors
    );
    let tog_json = serde_json::to_string(&togglodyte.faces[0]).unwrap();
    assert!(tog_json.contains("\"EntersWithSwitchState\":{\"on\":true}"));
    assert!(tog_json.contains("\"ToggleSwitch\""));
    assert!(tog_json.contains("\"ObjectSwitchState\""));

    let split = compile_single(
        "Split Screen",
        "Artifact",
        "When this artifact enters, shuffle your library and deal it into four libraries. If anything refers to your library, choose one of your libraries for it.\nPlay with your libraries' top cards revealed.\nWhen this artifact leaves the battlefield, shuffle your libraries together.",
    );
    assert!(
        split.strictly_compiled,
        "errors: {:?}",
        split.faces[0].errors
    );
    let split_json = serde_json::to_string(&split.faces[0]).unwrap();
    assert!(split_json.contains("\"DealLibraryIntoLibraries\""));
    assert!(split_json.contains("\"PlayWithLibrariesTopRevealed\""));
    assert!(split_json.contains("\"ShuffleLibrariesTogether\""));

    let solaflora = compile_single(
        "Solaflora, Intergalactic Icon",
        "Legendary Creature — Human Guest",
        "Auras and Equipment you control attached to Solaflora, Intergalactic Icon affect other creatures you control as though those Auras and Equipment were attached to them.\nCounters and stickers on Solaflora affect other creatures you control as though those counters and stickers were on them.",
    );
    assert!(
        solaflora.strictly_compiled,
        "errors: {:?}",
        solaflora.faces[0].errors
    );
    let sola_json = serde_json::to_string(&solaflora.faces[0]).unwrap();
    assert!(sola_json.contains("\"ShareAttachmentsWith\""));
    assert!(sola_json.contains("\"ShareCountersAndStickersWith\""));

    let truss = compile_single(
        "Truss, Chief Engineer",
        "Legendary Creature — Vedalken Rogue Employee",
        "Whenever Truss, Chief Engineer enters or another creature dies, put a hack counter on Truss.\n{2}, {T}, Remove X hack counters from Truss: Add or subtract X from a number or number word on target spell or permanent until end of turn. This effect can't reduce a number below 1 or a number word below one.",
    );
    assert!(
        truss.strictly_compiled,
        "errors: {:?}",
        truss.faces[0].errors
    );
    let truss_json = serde_json::to_string(&truss.faces[0]).unwrap();
    assert!(truss_json.contains("\"ModifyNumberOrWordOnObject\""));
    assert!(truss_json.contains("\"min_value\":1"));

    let jalum = compile_single(
        "Jalum Grifter",
        "Legendary Creature — Devil",
        "{1}{R}, {T}: Shuffle Jalum Grifter and two lands you control face down. Target opponent chooses one of those cards. Turn the cards face up. If they chose Jalum Grifter, sacrifice it. Otherwise, destroy target permanent.",
    );
    assert!(
        jalum.strictly_compiled,
        "errors: {:?}",
        jalum.faces[0].errors
    );
    let jalum_json = serde_json::to_string(&jalum.faces[0]).unwrap();
    assert!(jalum_json.contains("\"ShuffleObjectsFaceDown\""));
    assert!(jalum_json.contains("\"ChooseOneOfFaceDownCards\""));
    assert!(jalum_json.contains("\"TurnFaceDownCardsUp\""));
    assert!(jalum_json.contains("\"ChosenFaceDownCardIsSelf\""));

    // 4. Named Counter Tracks, Animate Graveyard & Playtest Cluster (5 cards)
    let anim_gy = compile_single(
        "Animate Graveyard",
        "Enchantment — Aura",
        "Enchant your graveyard\nEnchanted graveyard is a creature on the battlefield with base power and toughness each equal to the number of cards in it. It has the text boxes of all creature cards in it. It's still a graveyard.\nIf enchanted graveyard would leave the battlefield, instead exile this Aura.",
    );
    assert!(
        anim_gy.strictly_compiled,
        "errors: {:?}",
        anim_gy.faces[0].errors
    );
    let anim_json = serde_json::to_string(&anim_gy.faces[0]).unwrap();
    assert!(anim_json.contains("\"EnchantedGraveyardIsCreature\""));
    assert!(anim_json.contains("\"EnchantedGraveyardLeavesInstead\""));

    let baron = compile_single(
        "Baron Von Count",
        "Legendary Creature — Human Villain",
        "Baron Von Count enters with a doom counter on \"5.\"\nWhenever you cast a spell with the indicated numeral in its mana cost, text box, power, or toughness, move the doom counter one numeral to the left.\nWhen the doom counter moves from \"1,\" destroy target player and put that doom counter on \"5.\"",
    );
    assert!(
        baron.strictly_compiled,
        "errors: {:?}",
        baron.faces[0].errors
    );
    let baron_json = serde_json::to_string(&baron.faces[0]).unwrap();
    assert!(baron_json.contains("\"EntersWithCounterOnTrack\""));
    assert!(baron_json.contains("\"IndicatedNumeralInCharacteristics\""));
    assert!(baron_json.contains("\"MoveCounterOnTrack\""));
    assert!(baron_json.contains("\"CounterMovesFromPosition\""));
    assert!(baron_json.contains("\"DestroyPlayer\""));
    assert!(baron_json.contains("\"PutCounterOnTrackPosition\""));

    let balloon = compile_single(
        "Water Gun Balloon Game",
        "Artifact",
        "As this artifact enters, each player puts a pop! counter on \"0.\"\nWhenever a player casts a spell, move that player's pop! counter up one.\nWhenever a player's pop! counter hits \"5,\" that player creates a 5/5 pink Giant Teddy Bear creature token and resets all pop! counters to \"0.\"",
    );
    assert!(
        balloon.strictly_compiled,
        "errors: {:?}",
        balloon.faces[0].errors
    );
    let bal_json = serde_json::to_string(&balloon.faces[0]).unwrap();
    assert!(bal_json.contains("\"counter_type\":\"pop!\""));
    assert!(bal_json.contains("\"PlayerCounterHitsPosition\""));
    assert!(bal_json.contains("\"reset_all\":true"));

    let metagamer = compile_single(
        "Metagamer",
        "Creature — Human Advisor",
        "Cards in the winning deck(s) of the latest Mythic Championship cost {1} more to cast.",
    );
    assert!(
        metagamer.strictly_compiled,
        "errors: {:?}",
        metagamer.faces[0].errors
    );
    assert!(
        serde_json::to_string(&metagamer.faces[0])
            .unwrap()
            .contains("\"InWinningDeckOfEvent\":\"Mythic Championship\"")
    );

    let planequake = compile_single(
        "Planequake",
        "Sorcery",
        "Planequake deals X damage to each creature without flying and each planeswalker. If X is 10 or more, open the \"Uncovered Cavern\" plot booster.",
    );
    assert!(
        planequake.strictly_compiled,
        "errors: {:?}",
        planequake.faces[0].errors
    );
    assert!(
        serde_json::to_string(&planequake.faces[0])
            .unwrap()
            .contains("\"OpenPlotBooster\":{\"name\":\"Uncovered Cavern\"}")
    );

    // 5. Fail-Closed Negative Tests
    let bad_hat_or = compile_single(
        "Bad Hat Or",
        "Sorcery",
        "Return target creature card that has a hat and/or banana from your graveyard to the battlefield.",
    );
    assert!(!bad_hat_or.strictly_compiled);

    let bad_legs = compile_single(
        "Bad Legs",
        "Sorcery",
        "Destroy target creature with 0 or more legs.",
    );
    assert!(!bad_legs.strictly_compiled);

    let bad_uninstall = compile_single(
        "Bad Uninstall",
        "Artifact",
        "Uninstall a 0 from this artifact: Draw a card.",
    );
    assert!(!bad_uninstall.strictly_compiled);

    let bad_truss = compile_single(
        "Bad Truss",
        "Sorcery",
        "Add or subtract 2 from a number or number word on target permanent until end of turn. This effect can't reduce a number below 1 or a number word below two.",
    );
    assert!(!bad_truss.strictly_compiled);

    let bad_split = compile_single(
        "Bad Split",
        "Artifact",
        "When this artifact enters, shuffle your library and deal it into 1 libraries. If anything refers to your library, choose one of your libraries for it.",
    );
    assert!(!bad_split.strictly_compiled);

    let bad_track = compile_single(
        "Bad Track",
        "Artifact",
        "This artifact enters with a doom counter on \"\".",
    );
    assert!(!bad_track.strictly_compiled);

    let bad_booster = compile_single("Bad Booster", "Sorcery", "Open the \"\" plot booster.");
    assert!(!bad_booster.strictly_compiled);

    let bad_trig_happy = compile_single(
        "Bad Trigger Happy",
        "Instant",
        "Choose a triggered ability of target permanent. It triggers. You control that ability. Banana.",
    );
    assert!(!bad_trig_happy.strictly_compiled);

    let bad_solaflora = compile_single(
        "Bad Solaflora",
        "Creature — Human",
        "Auras you control attached to this creature affect other creatures you control as though banana.",
    );
    assert!(!bad_solaflora.strictly_compiled);

    let bad_solaflora_echo = compile_single(
        "Bad Solaflora Echo",
        "Creature — Human",
        "Auras and Equipment you control attached to this creature affect other creatures you control as though those red Auras and Equipment were attached to them.",
    );
    assert!(!bad_solaflora_echo.strictly_compiled);
}

#[test]
fn wave14_playtest_checklists_progression_and_un_game_state_primitives() {
    // 1. Playtest Checklists & Node-Marking (`☐`)
    let gold_mine = compile_single(
        "Gold Mine",
        "Land",
        "{T}: Add {C}.\nLegacy — {T}, Mark one of Gold Mine's unmarked nodes: Add one mana of any color.\n☐, ☐, ☐, ☐, ☐",
    );
    assert!(
        gold_mine.strictly_compiled,
        "Gold Mine errors: {:?}",
        gold_mine.faces[0].errors
    );
    let gm_json = serde_json::to_string(&gold_mine.faces[0]).unwrap();
    assert!(gm_json.contains("\"MarkUnmarkedNodeOfSelf\""));
    assert!(gm_json.contains("\"ChecklistNodes\":{\"count\":5}"));

    let bucket_list = compile_single(
        "Bucket List",
        "Artifact",
        "Whenever you cast a spell of a type showing on Bucket List, put a counter over that type and draw a card. If all five types on Bucket List have counters over them, sacrifice it and draw one more card.\n☐ artifact ☐ creature ☐ enchantment ☐ instant ☐ sorcery",
    );
    assert!(
        bucket_list.strictly_compiled,
        "Bucket List errors: {:?}",
        bucket_list.faces[0].errors
    );
    let bl_json = serde_json::to_string(&bucket_list.faces[0]).unwrap();
    assert!(bl_json.contains("\"OfTypeShowingOnSource\""));
    assert!(bl_json.contains("\"PutCounterOverSpellTypeOnSource\""));
    assert!(bl_json.contains("\"AllChecklistItemsMarked\":{\"expected_count\":5}"));
    assert!(bl_json.contains("\"ChecklistCardTypes\""));

    let map_lorthos = compile_single(
        "Map to Lorthos's Temple",
        "Artifact",
        "Whenever you complete one of the following objectives, check it off. If all three are checked off, sacrifice Map to Lorthos's Temple. If you do, create a Lorthos, the Tidemaker token.\n☐ Diving Gear — An artifact enters the battlefield under your control.\n☐ Merfolk — A Merfolk enters the battlefield under your control.\n☐ Ritual — You cast an instant or sorcery spell.",
    );
    assert!(
        map_lorthos.strictly_compiled,
        "Map to Lorthos's Temple errors: {:?}",
        map_lorthos.faces[0].errors
    );
    let ml_json = serde_json::to_string(&map_lorthos.faces[0]).unwrap();
    assert!(ml_json.contains("\"CompleteChecklistObjective\""));
    assert!(ml_json.contains("\"CheckOffCompletedObjective\""));
    assert!(ml_json.contains("\"LorthosTheTidemaker\""));
    assert!(ml_json.contains("\"ChecklistObjective\":{\"name\":\"Diving Gear\""));

    // 2. Playtest Progression Arrows (`→`) & Multi-Stage
    let vuzzle = compile_single(
        "Vuzzle Spaceship",
        "Artifact Creature — Spacecraft",
        "Spaceship 6 (This creature enters with six +1/+1 counters. If it would be dealt damage, remove that many +1/+1 counters instead. Its abilities are active as long as it has at least that many +1/+1 counters.)\nThrusters [6] → Flying\nLasers [3] → Whenever Vuzzle Spaceship attacks, it deals 1 damage to any target.",
    );
    assert!(
        vuzzle.strictly_compiled,
        "Vuzzle Spaceship errors: {:?}",
        vuzzle.faces[0].errors
    );
    let vz_json = serde_json::to_string(&vuzzle.faces[0]).unwrap();
    assert!(vz_json.contains("\"Spaceship\""));
    assert!(
        vz_json.contains("\"CounterThresholdAbility\":{\"label\":\"Thrusters\",\"threshold\":6")
    );
    assert!(vz_json.contains("\"CounterThresholdAbility\":{\"label\":\"Lasers\",\"threshold\":3"));

    let catch_day = compile_single(
        "Catch of the Day",
        "Creature — Fish",
        "As Catch of the Day enters the battlefield, choose one for each of the following.\nKeyword → Vigilance; ward {3}; or islandwalk.\nWhenever this creature attacks → Scry 2; goad target creature an opponent controls; or tap target creature an opponent controls.\nSize → 6/2; 4/4; or 2/6.",
    );
    assert!(
        catch_day.strictly_compiled,
        "Catch of the Day errors: {:?}",
        catch_day.faces[0].errors
    );
    let cd_json = serde_json::to_string(&catch_day.faces[0]).unwrap();
    assert!(cd_json.contains("\"EntersChooseFromCategories\""));
    assert!(cd_json.contains("\"category\":\"Keyword\""));
    assert!(cd_json.contains("\"category\":\"OnAttack\""));
    assert!(cd_json.contains("\"category\":\"Size\""));

    let built_bear = compile_single(
        "Built Bear",
        "Creature — Bear",
        "Legacy (During deckbuilding, circle any number of the following. You can spend 1 point for free. For every 2 points spent beyond that, increase this card's mana cost by {1}.)\n1 point each → Flash; deathtouch; reach; vigilance; or ward {2}\n2 points → {T}: Add one mana of any color.\n3 points each → +1/+1; or +0/+2\n4 points → When this creature enters the battlefield, draw a card.",
    );
    assert!(
        built_bear.strictly_compiled,
        "Built Bear errors: {:?}",
        built_bear.faces[0].errors
    );
    let bb_json = serde_json::to_string(&built_bear.faces[0]).unwrap();
    assert!(bb_json.contains("\"Legacy\""));
    assert!(bb_json.contains("\"LegacyPointOptionRow\":{\"point_cost\":1,\"per_option\":true"));
    assert!(bb_json.contains("\"LegacyPointOptionRow\":{\"point_cost\":4,\"per_option\":false"));

    let loopy = compile_single(
        "Loopy Lobster",
        "Creature — Lobster",
        "Four-faced (Whenever this becomes tapped, move it to the next stage, or to stage 1 if it's at stage 4.)\nStage 1 — (1/4)\nStage 2 — (4/1) Evolve\nStage 3 — (2/4) {U}: Loopy Lobster gets +1/-1 until end of turn.\nStage 4 — (4/4) Vigilance. {T}: Draw 2 cards.",
    );
    assert!(
        loopy.strictly_compiled,
        "Loopy Lobster errors: {:?}",
        loopy.faces[0].errors
    );
    let ll_json = serde_json::to_string(&loopy.faces[0]).unwrap();
    assert!(ll_json.contains("\"FourFaced\""));
    assert!(ll_json.contains("\"StageFace\":{\"stage\":1,\"power\":1,\"toughness\":4"));
    assert!(ll_json.contains("\"StageFace\":{\"stage\":4,\"power\":4,\"toughness\":4"));

    // 3. Secret Word / Face-Down Naming & Choice Matching
    let hangman = compile_single(
        "Hangman",
        "Creature — Assembly-Worker",
        "As this creature enters, secretly note a word with six to eight letters.\n{1}: Target player who doesn't control this creature guesses the noted word or an unguessed letter in that word. If they guess wrong, put a +1/+1 counter on this creature. Any player may activate this ability.\nWhen a player guesses the noted word or all of its letters, sacrifice this creature.",
    );
    assert!(
        hangman.strictly_compiled,
        "Hangman errors: {:?}",
        hangman.faces[0].errors
    );
    let hm_json = serde_json::to_string(&hangman.faces[0]).unwrap();
    assert!(hm_json.contains("\"EntersSecretlyNoteWord\":{\"min_letters\":6,\"max_letters\":8}"));
    assert!(hm_json.contains(
        "\"GuessNotedWordOrLetter\":{\"player\":\"TargetPlayer\",\"exclude_controller\":true}"
    ));
    assert!(hm_json.contains("\"GuessedCorrectly\""));
    assert!(hm_json.contains("\"PlayerGuessesNotedWordOrAllLetters\""));

    let memory_test = compile_single(
        "Memory Test",
        "Artifact — Attraction",
        "When this Attraction enters, target opponent exiles cards from the bottom of their library until they exile five nonland cards, then turns those nonland cards face down.\nVisit — Name the exiled face-down cards, then look at them. If you named them correctly, turn them face up, then claim the prize!\nPrize — Create three 1/1 red Balloon creature tokens with flying, then sacrifice this Attraction and open an Attraction.",
    );
    assert!(
        memory_test.strictly_compiled,
        "Memory Test errors: {:?}",
        memory_test.faces[0].errors
    );
    let mt_json = serde_json::to_string(&memory_test.faces[0]).unwrap();
    assert!(mt_json.contains("\"ExileBottomUntilCondition\":{\"player\":\"TargetOpponent\""));
    assert!(mt_json.contains("\"NameObjects\""));
    assert!(mt_json.contains("\"NamedCardsCorrectly\""));

    let whack_a_doodle = compile_single(
        "Buzzing Whack-a-Doodle",
        "Artifact",
        "As this artifact enters, you and an opponent each secretly choose Whack or Doodle. Then those choices are revealed. If the choices match, this artifact has that ability. Otherwise, it has Buzz.\n• Whack — {T}: Target player loses 2 life.\n• Doodle — {T}: You gain 3 life.\n• Buzz — {2}, {T}: Draw a card.",
    );
    assert!(
        whack_a_doodle.strictly_compiled,
        "Buzzing Whack-a-Doodle errors: {:?}",
        whack_a_doodle.faces[0].errors
    );
    let wd_json = serde_json::to_string(&whack_a_doodle.faces[0]).unwrap();
    assert!(wd_json.contains("\"EntersSecretChoiceMatch\":{\"options\":[\"Whack\",\"Doodle\"],\"fallback_mode\":\"Buzz\"}"));
    assert!(wd_json.contains("\"ChosenModeLabel\":\"Whack\""));
    assert!(wd_json.contains("\"ChosenModeLabel\":\"Buzz\""));

    // 4. Calendar & Clock Primitives
    let spirit_season = compile_single(
        "Spirit of the Season",
        "Creature — Spirit",
        "When this creature enters, it gains haste if it's summer. Put a +1/+1 counter on it if it's autumn. You gain 5 life if it's winter. If it's spring, search your library for a basic land card, reveal it, put it into your hand, then shuffle.",
    );
    assert!(
        spirit_season.strictly_compiled,
        "Spirit of the Season errors: {:?}",
        spirit_season.faces[0].errors
    );
    let ss_json = serde_json::to_string(&spirit_season.faces[0]).unwrap();
    assert!(ss_json.contains("\"CurrentSeason\":\"Summer\""));
    assert!(ss_json.contains("\"CurrentSeason\":\"Autumn\""));
    assert!(ss_json.contains("\"CurrentSeason\":\"Winter\""));
    assert!(ss_json.contains("\"CurrentSeason\":\"Spring\""));

    let house_party = compile_single(
        "Elvish House Party",
        "Creature — Elf Rogue",
        "Elvish House Party's power and toughness are each equal to the current hour, using the twelve-hour system.",
    );
    assert!(
        house_party.strictly_compiled,
        "Elvish House Party errors: {:?}",
        house_party.faces[0].errors
    );
    assert!(
        serde_json::to_string(&house_party.faces[0])
            .unwrap()
            .contains("\"CurrentHourTwelveHour\"")
    );

    // 5. Subgame Modifiers, Duration Suspension, Merging & DFC
    let tug_of_war = compile_single(
        "Tug of War",
        "Sorcery",
        "Players play a subgame starting at 5 life and with up to three permanent cards with different names from their main-game library on the battlefield. As the subgame ends, the winner chooses one of the cards they put onto the battlefield as the subgame began and puts it onto the battlefield rather than shuffling it into their library.",
    );
    assert!(
        tug_of_war.strictly_compiled,
        "Tug of War errors: {:?}",
        tug_of_war.faces[0].errors
    );
    let tw_json = serde_json::to_string(&tug_of_war.faces[0]).unwrap();
    assert!(tw_json.contains("\"starting_battlefield_unique_permanents_up_to\":3"));
    assert!(tw_json.contains("\"SubgameWinnerKeepsStartingCard\""));

    let macie = compile_single(
        "Grand Marshal Macie",
        "Legendary Creature — Human Advisor",
        "You may choose not to untap Grand Marshal Macie during your untap step. If you do, put a pause counter on it, then you lose 1 life for each pause counter on it.\nWhenever Macie becomes untapped, remove all pause counters from it.\n{2}, {T}: Choose an \"until end of turn\" or \"this turn\" effect. As long as Macie remains tapped, that effect doesn't end.",
    );
    assert!(
        macie.strictly_compiled,
        "Grand Marshal Macie errors: {:?}",
        macie.faces[0].errors
    );
    let mc_json = serde_json::to_string(&macie.faces[0]).unwrap();
    assert!(mc_json.contains("\"MayChooseNotToUntapWithEffect\""));
    assert!(mc_json.contains("\"SuspendTurnDurationEffectWhileTapped\""));

    let snot = compile_single(
        "S.N.O.T.",
        "Creature — Ooze",
        "You may have S.N.O.T. enter stuck to another creature named S.N.O.T. If you do, all those creatures form a single creature.\nS.N.O.T.'s power and toughness are each equal to the square of the number of cards named S.N.O.T. stuck together to form it.",
    );
    assert!(
        snot.strictly_compiled,
        "S.N.O.T. errors: {:?}",
        snot.faces[0].errors
    );
    let sn_json = serde_json::to_string(&snot.faces[0]).unwrap();
    assert!(sn_json.contains("\"MayEnterStuckTo\""));
    assert!(sn_json.contains("\"Squared\""));
    assert!(sn_json.contains("\"StuckTogetherFormingSelf\""));

    let curse_front = compile_single(
        "Curse of the Fire Penguin",
        "Enchantment — Aura",
        "Enchant creature\nThis enchantment consumes and confuses enchanted creature.",
    );
    assert!(
        curse_front.strictly_compiled,
        "Curse of the Fire Penguin front errors: {:?}",
        curse_front.faces[0].errors
    );
    assert!(
        serde_json::to_string(&curse_front.faces[0])
            .unwrap()
            .contains("\"ConsumesAndConfusesEnchantedCreature\"")
    );

    let curse_back = compile_single(
        "Curse of the Fire Penguin Creature",
        "Creature — Penguin",
        "Trample\nWhen this creature dies, return Curse of the Fire Penguin to the battlefield.",
    );
    assert!(
        curse_back.strictly_compiled,
        "Curse of the Fire Penguin back errors: {:?}",
        curse_back.faces[0].errors
    );

    // 6. Characteristic Choice, Word Spelling & Match History
    let greater_morphling = compile_single(
        "Greater Morphling",
        "Creature — Shapeshifter",
        "{2}: This creature gains your choice of banding, bushido 1, double strike, fear, flying, first strike, haste, landwalk of your choice, protection from a color of your choice, provoke, rampage 1, shadow, or trample until end of turn.\n{2}: This creature becomes the colors of your choice until end of turn.\n{2}: This creature becomes the creature type of your choice until end of turn.\n{2}: This creature's expansion symbol becomes the symbol of your choice until end of turn.\n{2}: This creature's art becomes by the artist of your choice until end of turn.\n{2}: This creature gets +2/-2 or -2/+2 until end of turn.\n{2}: Untap this creature.",
    );
    assert!(
        greater_morphling.strictly_compiled,
        "Greater Morphling errors: {:?}",
        greater_morphling.faces[0].errors
    );
    let gmp_json = serde_json::to_string(&greater_morphling.faces[0]).unwrap();
    assert!(gmp_json.contains("\"LandwalkOfChoice\""));
    assert!(gmp_json.contains("\"ProtectionFromColorOfChoice\""));
    assert!(gmp_json.contains("\"BecomeColorsOfChoice\""));
    assert!(gmp_json.contains("\"BecomeExpansionSymbolOfChoice\""));
    assert!(gmp_json.contains("\"OfYourChoice\""));

    let cruciverbalist = compile_single(
        "Goblin Cruciverbalist",
        "Creature — Goblin",
        "Haste\nWhen this creature enters, create a colorless artifact token named your choice of A, E, I, O, or U.\nWhenever this creature attacks, using the first letters of the names of permanents you control, spell a word you haven't spelled this game. It gets +1/+0 until end of turn for each letter in that word.",
    );
    assert!(
        cruciverbalist.strictly_compiled,
        "Goblin Cruciverbalist errors: {:?}",
        cruciverbalist.faces[0].errors
    );
    let gc_json = serde_json::to_string(&cruciverbalist.faces[0]).unwrap();
    assert!(gc_json.contains("\"name_choices\":[\"A\",\"E\",\"I\",\"O\",\"U\"]"));
    assert!(gc_json.contains("\"SpellWordFromPermanentInitials\""));
    assert!(gc_json.contains("\"LettersInSpelledWord\""));

    let gus = compile_single(
        "Gus",
        "Creature — Mutant",
        "This creature enters with a +1/+1 counter on it for each Magic game you have lost to one of your opponents since you last won a game against them.",
    );
    assert!(
        gus.strictly_compiled,
        "Gus errors: {:?}",
        gus.faces[0].errors
    );
    assert!(
        serde_json::to_string(&gus.faces[0])
            .unwrap()
            .contains("\"GamesLostToOpponentSinceLastWin\"")
    );

    // 7. Spark Fiend
    let spark_fiend = compile_single(
        "Spark Fiend",
        "Creature — Beast",
        "When this creature enters, roll two six-sided dice. If you rolled 2, 3, or 12, sacrifice this creature. If you rolled 7 or 11, don't roll dice for this creature during any of your following upkeeps. If you rolled any other total, note that total.\nAt the beginning of your upkeep, roll two six-sided dice. If you rolled 7, sacrifice this creature. If you roll the noted total, don't roll dice for this creature during any of your following upkeeps. Otherwise, do nothing.",
    );
    assert!(
        spark_fiend.strictly_compiled,
        "Spark Fiend errors: {:?}",
        spark_fiend.faces[0].errors
    );
    let sf_json = serde_json::to_string(&spark_fiend.faces[0]).unwrap();
    assert!(sf_json.contains("\"RolledAnyOf\":[2,3,12]"));
    assert!(sf_json.contains("\"RolledAnyOf\":[7,11]"));
    assert!(sf_json.contains("\"RolledAnyOtherTotal\""));
    assert!(sf_json.contains("\"RolledNotedTotal\""));
    assert!(sf_json.contains("\"SkipFutureUpkeepDiceRollsForSource\""));
    assert!(sf_json.contains("\"NoteDieRollTotal\""));

    // 8. Fail-Closed Negative Tests
    let bad_checklist_nodes = compile_single("Bad Nodes", "Land", "☐, banana, ☐");
    assert!(!bad_checklist_nodes.strictly_compiled);

    let bad_checklist_types = compile_single("Bad Types", "Artifact", "☐ artifact ☐ banana");
    assert!(!bad_checklist_types.strictly_compiled);

    let bad_threshold = compile_single("Bad Threshold", "Artifact", "Thrusters [0] → Flying");
    assert!(!bad_threshold.strictly_compiled);

    let bad_stage = compile_single("Bad Stage", "Creature", "Stage 0 — (1/1)");
    assert!(!bad_stage.strictly_compiled);

    let bad_word_range = compile_single(
        "Bad Word Range",
        "Creature",
        "As this creature enters, secretly note a word with eight to six letters.",
    );
    assert!(!bad_word_range.strictly_compiled);

    let bad_season = compile_single(
        "Bad Season",
        "Creature",
        "When this creature enters, you gain 5 life if it's monsoon.",
    );
    assert!(!bad_season.strictly_compiled);

    let bad_rolled_list = compile_single(
        "Bad Rolled List",
        "Creature",
        "When this creature enters, roll two six-sided dice. If you rolled 2, 3, sacrifice this creature.",
    );
    assert!(!bad_rolled_list.strictly_compiled);

    let bad_empty_checkbox =
        compile_single("Bad Empty Checkbox", "Artifact", "☐ ☐ artifact ☐ creature");
    assert!(!bad_empty_checkbox.strictly_compiled);

    let bad_stage_punct = compile_single("Bad Stage Punct", "Creature", "Stage 1 — (1/1) .");
    assert!(!bad_stage_punct.strictly_compiled);

    let bad_spell_word_filter = compile_single(
        "Bad Spell Word Filter",
        "Creature",
        "Whenever this creature attacks, using the first letters of the names of green permanents you control, spell a word you haven't spelled this game.",
    );
    assert!(!bad_spell_word_filter.strictly_compiled);

    let bad_subgame_non_unique = compile_single(
        "Bad Subgame Non Unique",
        "Sorcery",
        "Players play a subgame starting at 5 life and with up to three green permanent cards from their main-game library on the battlefield.",
    );
    assert!(!bad_subgame_non_unique.strictly_compiled);

    let bad_token_choice_no_or = compile_single(
        "Bad Token Choice",
        "Sorcery",
        "Create a colorless artifact token named your choice of A, E, I.",
    );
    assert!(!bad_token_choice_no_or.strictly_compiled);
}

#[test]
fn wave15_clean_slate_parser_primitives() {
    use spellwake_oracle_compiler::v2::ir::GotchaEvent;
    // 1. Gotcha family (both Instant/Sorcery and Permanent)
    let deal_damage = compile_single(
        "Deal Damage",
        "Instant",
        "Deal Damage deals 4 damage to any target.\nGotcha — If an opponent says \"deal\" or \"damage,\" you may say \"Gotcha!\" When you do, return Deal Damage from your graveyard to your hand.",
    );
    assert!(
        deal_damage.strictly_compiled,
        "Deal Damage errors: {:?}",
        deal_damage.faces[0].errors
    );
    assert_eq!(deal_damage.faces[0].spell_effects.len(), 1);
    assert!(matches!(
        &deal_damage.faces[0].statics[0],
        StaticAbility::Gotcha {
            actor: PlayerRef::AnyOpponent,
            event: GotchaEvent::SaysAnyOfWords(words),
            phrase,
            then_effects,
        } if words == &["deal", "damage"] && phrase == "Gotcha!" && then_effects.len() == 1
    ));

    let name_dropping = compile_single(
        "Name Dropping",
        "Enchantment",
        "Gotcha — If an opponent says a word that's in the name of a card in your graveyard, you may say \"Gotcha!\" When you do, return that card to your hand.",
    );
    assert!(
        name_dropping.strictly_compiled,
        "Name Dropping errors: {:?}",
        name_dropping.faces[0].errors
    );
    assert!(matches!(
        &name_dropping.faces[0].statics[0],
        StaticAbility::Gotcha {
            event: GotchaEvent::SaysWordInCardName(flt),
            ..
        } if flt.zones.len() == 1
            && flt.zones[0].zone == ZoneKind::Graveyard
            && flt.zones[0].owner == ZoneOwner::You
    ));

    let cardpecker = compile_single(
        "Cardpecker",
        "Creature — Bird",
        "Flying\nGotcha — If an opponent touches the table with their hand, you may say \"Gotcha!\" When you do, return this card from your graveyard to your hand.",
    );
    assert!(
        cardpecker.strictly_compiled,
        "Cardpecker errors: {:?}",
        cardpecker.faces[0].errors
    );
    assert!(matches!(
        &cardpecker.faces[0].statics[0],
        StaticAbility::Gotcha {
            event: GotchaEvent::TouchesTableWithHand,
            ..
        }
    ));

    // 2. Spoken triggers, voice restrictions, vocal costs & spoken effects/unless
    let goblin_mime = compile_single(
        "Goblin Mime",
        "Creature — Goblin Mime",
        "When you speak, sacrifice this creature.",
    );
    assert!(
        goblin_mime.strictly_compiled,
        "Goblin Mime errors: {:?}",
        goblin_mime.faces[0].errors
    );
    let gm_json = serde_json::to_string(&goblin_mime.faces[0]).unwrap();
    assert!(gm_json.contains("\"PlayerSpeaks\""));
    assert!(gm_json.contains("\"Any\""));

    let censorship = compile_single(
        "Censorship",
        "Enchantment",
        "As this enchantment enters, choose a word.\nWhenever a player says the chosen word, this enchantment deals 2 damage to that player.",
    );
    assert!(
        censorship.strictly_compiled,
        "Censorship errors: {:?}",
        censorship.faces[0].errors
    );
    let cen_json = serde_json::to_string(&censorship.faces[0]).unwrap();
    assert!(cen_json.contains("\"ChosenWord\""));

    let bronze_calendar = compile_single(
        "Bronze Calendar",
        "Artifact",
        "Spells you cast cost {1} less to cast.\nYou must speak in a voice other than your normal voice.\nWhen you speak in your normal voice, sacrifice this artifact.",
    );
    assert!(
        bronze_calendar.strictly_compiled,
        "Bronze Calendar errors: {:?}",
        bronze_calendar.faces[0].errors
    );
    let bc_json = serde_json::to_string(&bronze_calendar.faces[0]).unwrap();
    assert!(bc_json.contains("\"MustSpeakInVoice\""));
    assert!(bc_json.contains("\"OtherThanNormal\""));
    assert!(bc_json.contains("\"InNormalVoice\""));

    let magic_word = compile_single(
        "Magic Word",
        "Enchantment — Aura",
        "Enchant creature\nAs this Aura enters, choose a word.\nWhisper the chosen word: Tap enchanted creature.",
    );
    assert!(
        magic_word.strictly_compiled,
        "Magic Word errors: {:?}",
        magic_word.faces[0].errors
    );
    let mw_json = serde_json::to_string(&magic_word.faces[0]).unwrap();
    assert!(mw_json.contains("\"SayChosenWord\":{\"whispered\":true}"));

    let infernius = compile_single(
        "Infernius Spawnington III, Esq.",
        "Creature — Demon Beast Grandchild",
        "Flying, first strike, trample, haste\nThis spell costs {3} less to cast for each card you've revealed this turn.\nWhen this creature enters, you may say \"I'm here.\" If you do, it deals 3 damage to target player.",
    );
    assert!(
        infernius.strictly_compiled,
        "Infernius errors: {:?}",
        infernius.faces[0].errors
    );
    let inf_json = serde_json::to_string(&infernius.faces[0]).unwrap();
    assert!(inf_json.contains("\"CardsRevealedThisTurn\""));
    assert!(inf_json.contains("\"PerformVocalAction\""));
    assert!(inf_json.contains("I'm here."));

    let loose_lips = compile_single(
        "Loose Lips",
        "Enchantment — Aura",
        "Enchant creature\nAs this Aura enters, choose a sentence with eight or fewer words.\nEnchanted creature has flying.\nWhenever enchanted creature deals damage to an opponent, that player may say the chosen sentence. If they don't, you draw two cards.",
    );
    assert!(
        loose_lips.strictly_compiled,
        "Loose Lips errors: {:?}",
        loose_lips.faces[0].errors
    );
    let ll_json = serde_json::to_string(&loose_lips.faces[0]).unwrap();
    assert!(ll_json.contains("\"EntersChooseSentence\":{\"max_words\":8}"));
    assert!(ll_json.contains("\"SayChosenSentence\""));

    let rod_of_spanking = compile_single(
        "Rod of Spanking",
        "Artifact",
        "{2}, {T}: This artifact deals 1 damage to target player. Then untap this artifact unless that player says \"Thank you, sir. May I have another?\"",
    );
    assert!(
        rod_of_spanking.strictly_compiled,
        "Rod of Spanking errors: {:?}",
        rod_of_spanking.faces[0].errors
    );
    let ros_json = serde_json::to_string(&rod_of_spanking.faces[0]).unwrap();
    assert!(ros_json.contains("\"Unless\""));
    assert!(ros_json.contains("\"VocalAction\""));
    assert!(ros_json.contains("Thank you, sir. May I have another?"));

    let toy_boat = compile_single(
        "Toy Boat",
        "Artifact Creature — Ship",
        "Cumulative upkeep—Say \"Toy Boat\" quickly.",
    );
    assert!(
        toy_boat.strictly_compiled,
        "Toy Boat errors: {:?}",
        toy_boat.faces[0].errors
    );
    let tb_json = serde_json::to_string(&toy_boat.faces[0]).unwrap();
    assert!(tb_json.contains("\"CumulativeUpkeep\""));
    assert!(tb_json.contains("\"VocalAction\""));
    assert!(tb_json.contains("\"Quickly\""));

    // 3. Playtest & Token wins: Inspirational Antelope, Contortionist, Octo Opus
    let antelope = compile_single(
        "Inspirational Antelope",
        "Creature — Antelope",
        "Legacy — Before the game starts, choose a keyword or ability word and write it below.\nSpells with __________ you cast cost {1} less to cast.",
    );
    assert!(
        antelope.strictly_compiled,
        "Inspirational Antelope errors: {:?}",
        antelope.faces[0].errors
    );
    let ant_json = serde_json::to_string(&antelope.faces[0]).unwrap();
    assert!(ant_json.contains("\"BeforeGameChooseKeywordOrAbilityWord\""));
    assert!(ant_json.contains("\"WithChosenKeywordOrAbilityWord\""));

    let octo_opus = compile_single(
        "Octo Opus",
        "Enchantment",
        "When this enchantment enters, create a 4/4 blue Octopus Performer creature token named Contortionist with \"At the beginning of your upkeep, you may fold this token in half.\"\nSacrifice this enchantment: Draw a card and an additional card for each of Contortionist's folds.",
    );
    assert!(
        octo_opus.strictly_compiled,
        "Octo Opus errors: {:?}",
        octo_opus.faces[0].errors
    );
    let oo_json = serde_json::to_string(&octo_opus.faces[0]).unwrap();
    assert!(oo_json.contains("\"FoldInHalf\""));
    assert!(oo_json.contains("\"FoldsOnNamedPermanent\":{\"name\":\"Contortionist\"}"));

    // 4. Black-Border Other/Banned + Sightline & Player-State Primitives
    let grannys = compile_single(
        "Granny's Payback",
        "Sorcery",
        "You gain life equal to your age.",
    );
    assert!(
        grannys.strictly_compiled,
        "Granny's Payback errors: {:?}",
        grannys.faces[0].errors
    );
    let gp_json = serde_json::to_string(&grannys.faces[0]).unwrap();
    assert!(gp_json.contains("\"PlayerAge\":{\"player\":\"You\"}"));

    let rainbow_dash = compile_single(
        "Rainbow Dash",
        "Legendary Creature — Pegasus",
        "Flying, haste\nWhenever a creature you control with flying and/or haste attacks, you get 20% cooler.\nSonic Rainboom — {T}: If you're at least 100% cool, add {W}{U}{B}{R}{G}, draw a card, and reset your coolness.",
    );
    assert!(
        rainbow_dash.strictly_compiled,
        "Rainbow Dash errors: {:?}",
        rainbow_dash.faces[0].errors
    );
    let rd_json = serde_json::to_string(&rainbow_dash.faces[0]).unwrap();
    assert!(rd_json.contains("\"GainCoolness\":{\"player\":\"You\",\"percent\":20}"));
    assert!(rd_json.contains("\"CoolnessAtLeast\":{\"player\":\"You\",\"percent\":100}"));
    assert!(rd_json.contains("\"ResetCoolness\":{\"player\":\"You\"}"));

    let ass_whuppin = compile_single(
        "Ass Whuppin'",
        "Sorcery",
        "Destroy target silver-bordered or acorn permanent in any game you can see from your seat.",
    );
    assert!(
        ass_whuppin.strictly_compiled,
        "Ass Whuppin' errors: {:?}",
        ass_whuppin.faces[0].errors
    );
    let aw_json = serde_json::to_string(&ass_whuppin.faces[0]).unwrap();
    assert!(aw_json.contains("\"InAnyGameVisibleFromSeat\""));

    let amped_up = compile_single(
        "Amped Up",
        "Sorcery",
        "This spell costs {1} less to cast for each electrical socket in a wall or floor you can see from your seat.\nGain control of target creature until end of turn. Untap that creature. Until end of turn, it gets +3/+0 and gains haste.",
    );
    assert!(
        amped_up.strictly_compiled,
        "Amped Up errors: {:?}",
        amped_up.faces[0].errors
    );
    let au_json = serde_json::to_string(&amped_up.faces[0]).unwrap();
    assert!(au_json.contains("\"ElectricalSocketInWallOrFloor\""));

    let hat_trick = compile_single(
        "Hat Trick",
        "Instant",
        "Target blocking or blocked creature you control gets +1/+1 and gains first strike until end of turn. If it has a hat, it gains double strike until end of turn. If you and that creature each have a hat, the creature gains triple strike until end of turn.",
    );
    assert!(
        hat_trick.strictly_compiled,
        "Hat Trick errors: {:?}",
        hat_trick.faces[0].errors
    );
    let ht_json = serde_json::to_string(&hat_trick.faces[0]).unwrap();
    assert!(ht_json.contains("\"ObjectHasHat\""));
    assert!(ht_json.contains("\"PlayerWearingHat\""));
    assert!(ht_json.contains("\"TripleStrike\""));

    let man_of_measure = compile_single(
        "Man of Measure",
        "Creature — Human Knight",
        "As long as you're shorter than an opponent, Man of Measure gets +0/+1 and has first strike.\nAs long as you're taller than an opponent, Man of Measure gets +1/+0.",
    );
    assert!(
        man_of_measure.strictly_compiled,
        "Man of Measure errors: {:?}",
        man_of_measure.faces[0].errors
    );
    let mom_json = serde_json::to_string(&man_of_measure.faces[0]).unwrap();
    assert!(mom_json.contains("\"taller\":false"));
    assert!(mom_json.contains("\"taller\":true"));

    // 5. Fail-Closed Negative Tests
    let bad_single_underscore = compile_single(
        "Bad Underscore",
        "Creature",
        "Spells with _ you cast cost {1} less to cast.",
    );
    assert!(!bad_single_underscore.strictly_compiled);

    let bad_gotcha_missing_when = compile_single(
        "Bad Gotcha",
        "Instant",
        "Gotcha — If an opponent laughs, you may say \"Gotcha!\" Return this card from your graveyard to your hand.",
    );
    assert!(!bad_gotcha_missing_when.strictly_compiled);

    let bad_room_item = compile_single(
        "Bad Room Item",
        "Sorcery",
        "Create a 1/1 green Squirrel creature token for each banana you can see from your seat.",
    );
    assert!(!bad_room_item.strictly_compiled);

    let bad_coolness_no_percent = compile_single(
        "Bad Coolness",
        "Creature",
        "Whenever this creature attacks, you get 20 cooler.",
    );
    assert!(!bad_coolness_no_percent.strictly_compiled);

    let bad_vocal_manner = compile_single(
        "Bad Vocal",
        "Creature",
        "When this creature enters, you may say \"Hi\" in a banana voice. If you do, draw a card.",
    );
    assert!(!bad_vocal_manner.strictly_compiled);

    let bad_non_possessive_age = compile_single(
        "Bad Age",
        "Sorcery",
        "You gain life equal to target player age.",
    );
    assert!(!bad_non_possessive_age.strictly_compiled);
}

#[test]
fn wave16_bystander_and_two_player_contests() {
    let flavor_judge = compile_single(
        "Flavor Judge",
        "Creature — Bird Advisor",
        "{T}: Choose target spell or ability that targets a permanent you control. Then ask a person outside the game if the story of what will happen makes sense. If they say no, sacrifice this creature and counter that spell or ability.",
    );
    assert!(
        flavor_judge.strictly_compiled,
        "errors: {:?}",
        flavor_judge.faces[0].errors
    );
    let fj_json = serde_json::to_string(&flavor_judge.faces[0]).unwrap();
    assert!(
        fj_json.contains("\"AskPersonOutsideTheGame\"")
            && fj_json.contains("\"StoryMakesSense\"")
            && fj_json.contains("\"BystanderAnswered\":{\"expected\":false}"),
        "expected Flavor Judge bystander prompt in {fj_json}"
    );

    let superlatorium = compile_single(
        "The Superlatorium",
        "Artifact — Attraction",
        "Visit — An opponent chooses \"the quietest,\" \"the slowest,\" or \"the ugliest.\" You choose a creature, then ask a person outside the game to choose the creature that best fits the chosen criteria. If they chose the same creature you chose, claim the prize!\nPrize — Create two 1/1 red Balloon creature tokens with flying, then sacrifice this Attraction and open an Attraction.",
    );
    assert!(
        superlatorium.strictly_compiled,
        "errors: {:?}",
        superlatorium.faces[0].errors
    );
    let sup_json = serde_json::to_string(&superlatorium.faces[0]).unwrap();
    assert!(
        sup_json.contains("\"ChooseQuotedOption\"")
            && sup_json.contains("\"BestFitsChosenCriteria\"")
            && sup_json.contains("\"BystanderChoseSameObject\""),
        "expected Superlatorium IR in {sup_json}"
    );

    let subcontract = compile_single(
        "Subcontract",
        "Sorcery",
        "A person outside the game looks at target opponent's hand and chooses a nonland card from it. That player discards that card.",
    );
    assert!(
        subcontract.strictly_compiled,
        "errors: {:?}",
        subcontract.faces[0].errors
    );
    let sub_json = serde_json::to_string(&subcontract.faces[0]).unwrap();
    assert!(
        sub_json.contains("\"PersonOutsideTheGame\""),
        "expected PersonOutsideTheGame in {sub_json}"
    );

    let gobsmacked = compile_single(
        "Gobsmacked",
        "Enchantment — Aura",
        "Enchant nonland permanent\nAs this Aura enters, choose a person outside the game.\nAs long as you can see the chosen person from your seat, enchanted permanent can't attack or block, and its activated abilities can't be activated.",
    );
    assert!(
        gobsmacked.strictly_compiled,
        "errors: {:?}",
        gobsmacked.faces[0].errors
    );
    let gob_json = serde_json::to_string(&gobsmacked.faces[0]).unwrap();
    assert!(
        gob_json.contains("\"ChoosePersonOutsideTheGame\"")
            && gob_json.contains("\"CanSeePlayerFromSeat\"")
            && gob_json.contains("\"ChosenPersonOutsideTheGame\""),
        "expected Gobsmacked IR in {gob_json}"
    );

    let art_appreciation = compile_single(
        "Art Appreciation",
        "Sorcery",
        "Put an art sticker on a nonland permanent you own. Then ask a person outside the game to rate its new art on a scale from 1 to 5, where 5 is the best. When they rate the art, up to that many target creatures can't block this turn.",
    );
    assert!(
        art_appreciation.strictly_compiled,
        "errors: {:?}",
        art_appreciation.faces[0].errors
    );
    let aa_json = serde_json::to_string(&art_appreciation.faces[0]).unwrap();
    assert!(
        aa_json.contains("\"RateArtOnScale\"")
            && aa_json.contains("\"min\":1")
            && aa_json.contains("\"max\":5"),
        "expected RateArtOnScale in {aa_json}"
    );

    let face_to_face = compile_single(
        "Face to Face",
        "Sorcery",
        "You and target opponent play a best two-out-of-three Rock, Paper, Scissors match. If you win, Face to Face deals 5 damage to that player.",
    );
    assert!(
        face_to_face.strictly_compiled,
        "errors: {:?}",
        face_to_face.faces[0].errors
    );
    let ftf_json = serde_json::to_string(&face_to_face.faces[0]).unwrap();
    assert!(
        ftf_json.contains("\"TabletopContest\"")
            && ftf_json.contains("\"RockPaperScissorsBestOfThree\""),
        "expected TabletopContest in {ftf_json}"
    );

    let head_to_head = compile_single(
        "Head to Head",
        "Instant",
        "You and target opponent play Seven Questions with the top card of that player's library. If you win, prevent all damage that would be dealt this turn by a source of your choice.",
    );
    assert!(
        head_to_head.strictly_compiled,
        "errors: {:?}",
        head_to_head.faces[0].errors
    );
    let hth_json = serde_json::to_string(&head_to_head.faces[0]).unwrap();
    assert!(
        hth_json.contains("\"SevenQuestions\""),
        "expected SevenQuestions in {hth_json}"
    );
}

#[test]
fn wave16_physical_dexterity_touch_balance_and_timed_actions() {
    let chaos_orb = compile_single(
        "Chaos Orb",
        "Artifact",
        "{1}, {T}: If this artifact is on the battlefield, flip it onto the battlefield from a height of at least one foot. If this artifact turns over completely at least once during the flip, destroy all nontoken permanents it touches. Then destroy this artifact.",
    );
    assert!(
        chaos_orb.strictly_compiled,
        "errors: {:?}",
        chaos_orb.faces[0].errors
    );
    let co_json = serde_json::to_string(&chaos_orb.faces[0]).unwrap();
    assert!(
        co_json.contains("\"PhysicalFlip\"")
            && co_json.contains("\"FlipTurnedOver\"")
            && co_json.contains("\"TouchedBy\""),
        "expected Chaos Orb dexterity IR in {co_json}"
    );

    let falling_star = compile_single(
        "Falling Star",
        "Sorcery",
        "Flip Falling Star onto the playing area from a height of at least one foot. Falling Star deals 3 damage to each creature it lands on. Tap all creatures dealt damage by Falling Star. If Falling Star doesn't turn completely over at least once during the flip, it has no effect.",
    );
    assert!(
        falling_star.strictly_compiled,
        "errors: {:?}",
        falling_star.faces[0].errors
    );
    let fs_json = serde_json::to_string(&falling_star.faces[0]).unwrap();
    assert!(
        fs_json.contains("\"PlayingArea\"")
            && fs_json.contains("\"HasNoEffect\"")
            && fs_json.contains("\"negated\":true"),
        "expected Falling Star IR in {fs_json}"
    );

    let cramped_bunker = compile_single(
        "Cramped Bunker",
        "Enchantment",
        "At the beginning of each opponent's upkeep, that player moves a permanent they control to touch this enchantment and no other permanents. If the player can't, destroy each permanent they control that isn't touching this enchantment, then sacrifice it.",
    );
    assert!(
        cramped_bunker.strictly_compiled,
        "errors: {:?}",
        cramped_bunker.faces[0].errors
    );
    let cb_json = serde_json::to_string(&cramped_bunker.faces[0]).unwrap();
    assert!(
        cb_json.contains("\"MovePermanentToTouch\"") && cb_json.contains("\"exclusive\":true"),
        "expected MovePermanentToTouch in {cb_json}"
    );

    let boomstacker = compile_single(
        "Boomstacker",
        "Creature — Goblin Artificer",
        "As this creature enters and whenever it attacks, stack two dice on top of it.\nThis creature gets +1/+1 for each die in its stack.\nThis creature attacks each combat if able.\nWhen the stack falls, sacrifice this creature.",
    );
    assert!(
        boomstacker.strictly_compiled,
        "errors: {:?}",
        boomstacker.faces[0].errors
    );
    let bs_json = serde_json::to_string(&boomstacker.faces[0]).unwrap();
    assert!(
        bs_json.contains("\"StackDiceOn\"")
            && bs_json.contains("\"DiceInStack\"")
            && bs_json.contains("\"DiceStack\""),
        "expected Boomstacker IR in {bs_json}"
    );

    let scavenger_hunt = compile_single(
        "Scavenger Hunt",
        "Artifact — Attraction",
        "Visit — Choose \"a humanoid animal or alien,\" \"food,\" or \"horns and tusks\" at random. You have ten seconds to search your library and reveal a card with the chosen item in its art. If you do, claim the prize! Then shuffle.\nPrize — You get {TK}{TK}, then you may put a sticker on a nonland permanent you own. Sacrifice Scavenger Hunt and open an Attraction.",
    );
    assert!(
        scavenger_hunt.strictly_compiled,
        "errors: {:?}",
        scavenger_hunt.faces[0].errors
    );
    let sh_json = serde_json::to_string(&scavenger_hunt.faces[0]).unwrap();
    assert!(
        sh_json.contains("\"ChooseQuotedOption\"")
            && sh_json.contains("\"at_random\":true")
            && sh_json.contains("\"TimedAction\"")
            && sh_json.contains("\"seconds\":10")
            && sh_json.contains("\"WithChosenItemInArt\""),
        "expected Scavenger Hunt IR in {sh_json}"
    );

    let trivia_contest = compile_single(
        "Trivia Contest",
        "Artifact — Attraction",
        "Visit — An opponent chooses black card, artifact card, or expansion, then mills a card. You have ten seconds to name something from the chosen category that starts with the same letter as the milled card. If you do, claim the prize!\nPrize — You get {TK}{TK}{TK}, then you may put a sticker on a nonland permanent you own. Sacrifice Trivia Contest and open an Attraction.",
    );
    assert!(
        trivia_contest.strictly_compiled,
        "errors: {:?}",
        trivia_contest.faces[0].errors
    );
    let tc_json = serde_json::to_string(&trivia_contest.faces[0]).unwrap();
    assert!(
        tc_json.contains("\"ChooseTriviaCategory\"")
            && tc_json.contains("\"NameFromChosenCategory\""),
        "expected Trivia Contest IR in {tc_json}"
    );

    let hot_fix = compile_single(
        "Hot Fix",
        "Sorcery",
        "You have ten seconds to look at and rearrange the cards in your library. At the end of those ten seconds, if you're touching one or more of those cards, shuffle.",
    );
    assert!(
        hot_fix.strictly_compiled,
        "errors: {:?}",
        hot_fix.faces[0].errors
    );
    let hf_json = serde_json::to_string(&hot_fix.faces[0]).unwrap();
    assert!(
        hf_json.contains("\"LookAndRearrangeLibrary\"")
            && hf_json.contains("\"AfterTimedAction\"")
            && hf_json.contains("\"PlayerTouchingCards\""),
        "expected Hot Fix IR in {hf_json}"
    );

    let modular_monstrosity = compile_single(
        "Modular Monstrosity",
        "Artifact Creature — Construct",
        "Whenever an opponent casts a spell, you have five seconds to choose a keyword you haven't chosen for a card named Modular Monstrosity today that's been printed on a creature card. If you do, this creature gains that ability. Otherwise, this creature loses all keyword abilities.",
    );
    assert!(
        modular_monstrosity.strictly_compiled,
        "errors: {:?}",
        modular_monstrosity.faces[0].errors
    );
    let mm_json = serde_json::to_string(&modular_monstrosity.faces[0]).unwrap();
    assert!(
        mm_json.contains("\"ChooseUnchosenCreatureKeywordToday\"")
            && mm_json.contains("\"RemoveAllKeywordAbilities\""),
        "expected Modular Monstrosity IR in {mm_json}"
    );

    let swat_team = compile_single(
        "Goblin S.W.A.T. Team",
        "Creature — Goblin Warrior",
        "Say \"Goblin S.W.A.T. Team\": Put a +1/+1 counter on this creature unless an opponent swats the table within five seconds. Activate only once each turn.",
    );
    assert!(
        swat_team.strictly_compiled,
        "errors: {:?}",
        swat_team.faces[0].errors
    );
    let sw_json = serde_json::to_string(&swat_team.faces[0]).unwrap();
    assert!(
        sw_json.contains("\"PlayerSwatsTableWithinSeconds\"") && sw_json.contains("\"seconds\":5"),
        "expected Goblin S.W.A.T. Team IR in {sw_json}"
    );
}

#[test]
fn wave16_fail_closed_negative_tests() {
    let bad_bystander = compile_single(
        "Bad Bystander",
        "Sorcery",
        "Ask a person outside the game to juggle three bananas.",
    );
    assert!(!bad_bystander.strictly_compiled);

    let bad_contest = compile_single(
        "Bad Contest",
        "Instant",
        "You and target opponent have a banana contest. If you win, draw a card.",
    );
    assert!(!bad_contest.strictly_compiled);

    let bad_single_quote_choice = compile_single(
        "Bad Single Choice",
        "Sorcery",
        "Choose \"only one option\" at random.",
    );
    assert!(!bad_single_quote_choice.strictly_compiled);

    let bad_flip_unit = compile_single(
        "Bad Flip",
        "Sorcery",
        "Flip Bad Flip onto the battlefield from a height of at least one banana.",
    );
    assert!(!bad_flip_unit.strictly_compiled);

    let bad_timed_action = compile_single(
        "Bad Timer",
        "Sorcery",
        "You have ten seconds to juggle three bananas.",
    );
    assert!(!bad_timed_action.strictly_compiled);

    let bad_body_part = compile_single(
        "Bad Body Part",
        "Creature",
        "As this creature enters, an opponent chooses one of your elbows.",
    );
    assert!(!bad_body_part.strictly_compiled);

    let bad_inverted_scale = compile_single(
        "Bad Scale",
        "Sorcery",
        "Ask a person outside the game to rate its new art on a scale from 1 to 5, where 1 is the best.",
    );
    assert!(!bad_inverted_scale.strictly_compiled);
}

#[test]
fn wave17_black_border_other_and_playtest_primitives() {
    let applejack = compile_single(
        "Applejack",
        "Legendary Creature — Pony",
        "Family Gathering — At the beginning of your end step, put a toy you own onto the battlefield as a 2/2 creature token with that toy's name, colors, and creature types. If the toy has wings, the token has flying. If the toy has a horn, scry 2. If it has neither, create a Food token.",
    );
    assert!(
        applejack.strictly_compiled,
        "errors: {:?}",
        applejack.faces[0].errors
    );
    let aj_json = serde_json::to_string(&applejack.faces[0].abilities[0]).unwrap();
    assert!(
        aj_json.contains("\"PutExternalObjectAsToken\"")
            && aj_json.contains("\"ExternalObjectHasTrait\":\"Wings\"")
            && aj_json.contains("\"ExternalObjectHasTrait\":\"Horn\"")
            && aj_json.contains("\"ExternalObjectHasTrait\":\"Neither\""),
        "expected Applejack IR in {aj_json}"
    );

    let fluttershy = compile_single(
        "Fluttershy",
        "Legendary Creature — Pegasus",
        "Defender, flying\n{1}, {T}: Put a +1/+1 counter on each creature with a tail target player controls. Stare down up to one target creature until end of turn. (It can't attack or block as long as you're looking directly at it.)",
    );
    assert!(
        fluttershy.strictly_compiled,
        "errors: {:?}",
        fluttershy.faces[0].errors
    );
    let fl_json = serde_json::to_string(&fluttershy.faces[0].abilities).unwrap();
    assert!(
        fl_json.contains("\"HasArtFeature\":\"Tail\"") && fl_json.contains("\"StareDown\""),
        "expected Fluttershy IR in {fl_json}"
    );

    let coupon = compile_single(
        "Ashnod's Coupon",
        "Artifact",
        "{T}, Sacrifice this artifact: Target player gets you target drink. You pay any costs for the drink.",
    );
    assert!(
        coupon.strictly_compiled,
        "errors: {:?}",
        coupon.faces[0].errors
    );
    let cp_json = serde_json::to_string(&coupon.faces[0].abilities).unwrap();
    assert!(
        cp_json.contains("\"FetchRealWorldItem\"") && cp_json.contains("\"PayRealWorldCosts\""),
        "expected Ashnod's Coupon IR in {cp_json}"
    );

    let clone_machine = compile_single(
        "Handy Dandy Clone Machine",
        "Artifact",
        "{2}, {T}: Create a 2/2 colorless Homunculus creature token. It must be represented by a unique hand and two fingers at all times, or it ceases to exist.",
    );
    assert!(
        clone_machine.strictly_compiled,
        "errors: {:?}",
        clone_machine.faces[0].errors
    );
    let cm_json = serde_json::to_string(&clone_machine.faces[0].abilities).unwrap();
    assert!(
        cm_json.contains("\"RequirePhysicalRepresentation\"")
            && cm_json.contains("\"UniqueHandAndTwoFingers\""),
        "expected Handy Dandy Clone Machine IR in {cm_json}"
    );

    let in_res = compile_single(
        "In Residence",
        "Enchantment",
        "When this enchantment enters, search your library for a legendary creature card with mana value X or less, exile it, then shuffle.\nAt the beginning of your first main phase, you may introduce the exiled card using an introduction you haven't used this game. If you do, put that card onto the battlefield. It gains haste. Exile that creature at the beginning of the next end step.",
    );
    assert!(
        in_res.strictly_compiled,
        "errors: {:?}",
        in_res.faces[0].errors
    );
    let ir_json = serde_json::to_string(&in_res.faces[0].abilities).unwrap();
    assert!(
        ir_json.contains("\"IntroduceCard\""),
        "expected IntroduceCard in {ir_json}"
    );

    let bolshack = compile_single(
        "Bolshack Dragon",
        "Creature — Armored Dragon",
        "Double b\u{0336}r\u{0336}e\u{0336}a\u{0336}k\u{0336}e\u{0336}r\u{0336} strike\nWhile attacking, this creature gets +10\u{0336}0\u{0336}0\u{0336} power for each f\u{0336}i\u{0336}r\u{0336}e\u{0336} red card in your graveyard.",
    );
    assert!(
        bolshack.strictly_compiled,
        "errors: {:?}",
        bolshack.faces[0].errors
    );
    let bd_json = serde_json::to_string(&bolshack.faces[0]).unwrap();
    assert!(
        bd_json.contains("\"DoubleStrike\"")
            && bd_json.contains("\"Attacking\"")
            && bd_json.contains("\"ContinuousModifyPT\""),
        "expected Bolshack Dragon IR in {bd_json}"
    );

    let growth_charm = compile_single(
        "Growth Charm",
        "Instant",
        "Choose one —\n• Rampant Growth\n• Giant Growth\n• Regrowth",
    );
    assert!(
        growth_charm.strictly_compiled,
        "errors: {:?}",
        growth_charm.faces[0].errors
    );
    let gc_json = serde_json::to_string(&growth_charm.faces[0].spell_effects).unwrap();
    assert!(
        gc_json.contains("\"NamedCardSpellEffect\"")
            && gc_json.contains("\"Rampant Growth\"")
            && gc_json.contains("\"Giant Growth\"")
            && gc_json.contains("\"Regrowth\""),
        "expected Growth Charm IR in {gc_json}"
    );
}

#[test]
fn wave17_bystander_trivia_costs_and_attire_primitives() {
    let sq_dealer = compile_single(
        "Squirrel Dealer",
        "Creature — Raccoon Lizard Bird",
        "When this creature enters, ask a person outside the game \"Do you like Squirrels?\" If they do, create a 1/1 green Squirrel creature token.",
    );
    assert!(
        sq_dealer.strictly_compiled,
        "errors: {:?}",
        sq_dealer.faces[0].errors
    );
    let sd_json = serde_json::to_string(&sq_dealer.faces[0].abilities[0]).unwrap();
    assert!(
        sd_json.contains("\"AskPersonOutsideTheGame\"")
            && sd_json.contains("\"BystanderAnswered\""),
        "expected Squirrel Dealer IR in {sd_json}"
    );

    let hans = compile_single(
        "\"Ach! Hans, Run!\"",
        "Enchantment",
        "At the beginning of your upkeep, you may say \"Ach! Hans, run! It's the . . .\" and the name of a creature card. If you do, search your library for a card with that name, put it onto the battlefield, then shuffle. That creature gains haste. Exile it at the beginning of the next end step.",
    );
    assert!(hans.strictly_compiled, "errors: {:?}", hans.faces[0].errors);
    let hans_json = serde_json::to_string(&hans.faces[0].abilities[0]).unwrap();
    assert!(
        hans_json.contains("\"SayPhraseWithName\"")
            && hans_json.contains("\"AnyCreatureCardName\""),
        "expected Ach! Hans, Run! IR in {hans_json}"
    );

    let trivia = compile_single(
        "Trivia Contest",
        "Artifact — Attraction",
        "Visit — An opponent chooses blue card, enchantment card, or creature type, then mills a card. You have ten seconds to name something from the chosen category that starts with the same letter as the milled card. If you do, claim the prize!\nPrize — You get {TK}{TK}{TK}, then you may put a sticker on a nonland permanent you own. Sacrifice Trivia Contest and open an Attraction.",
    );
    assert!(
        trivia.strictly_compiled,
        "errors: {:?}",
        trivia.faces[0].errors
    );
    let tr_json = serde_json::to_string(&trivia.faces[0].abilities).unwrap();
    assert!(
        tr_json.contains("\"BlueCard\"")
            && tr_json.contains("\"EnchantmentCard\"")
            && tr_json.contains("\"CreatureType\""),
        "expected Trivia Contest IR in {tr_json}"
    );

    let pie = compile_single(
        "Pie-Eating Contest",
        "Sorcery",
        "As an additional cost to cast this spell, gobble X. (Each time you gobble, take a bite of food or sacrifice a Food token.)\nX target creatures you control each get +2/+2 and gain trample until end of turn.",
    );
    assert!(pie.strictly_compiled, "errors: {:?}", pie.faces[0].errors);
    let pie_json = serde_json::to_string(&pie.faces[0]).unwrap();
    assert!(
        pie_json.contains("\"Gobble\""),
        "expected Gobble cost in {pie_json}"
    );

    let mesa = compile_single(
        "Mesa Chicken",
        "Creature — Bird",
        "Stand up, Flap your arms, Cluck like a chicken: This creature gains flying until end of turn.",
    );
    assert!(mesa.strictly_compiled, "errors: {:?}", mesa.faces[0].errors);
    let mc_json = serde_json::to_string(&mesa.faces[0].abilities[0]).unwrap();
    assert!(
        mc_json.contains("\"StandUp\"")
            && mc_json.contains("\"FlapYourArms\"")
            && mc_json.contains("\"CluckLikeAChicken\""),
        "expected Mesa Chicken costs in {mc_json}"
    );

    let big_top = compile_single(
        "The Big Top",
        "Land",
        "{T}: Add one mana of any color that appears on your top. (A top is an outerwear garment worn on the upper body.)",
    );
    assert!(
        big_top.strictly_compiled,
        "errors: {:?}",
        big_top.faces[0].errors
    );
    let bt_json = serde_json::to_string(&big_top.faces[0].abilities[0]).unwrap();
    assert!(
        bt_json.contains("\"OnPlayerClothing\"") && bt_json.contains("\"Top\""),
        "expected The Big Top IR in {bt_json}"
    );

    let avatar = compile_single(
        "Avatar of Me",
        "Creature — Avatar",
        "This spell costs {1} more to cast for each ten years you've been alive.\nAvatar of Me's power is equal to your height in feet and its toughness is equal to your American shoe size. Round to the nearest ½.\nAvatar of Me is the color of your eyes.",
    );
    assert!(
        avatar.strictly_compiled,
        "errors: {:?}",
        avatar.faces[0].errors
    );
    let av_json = serde_json::to_string(&avatar.faces[0].statics).unwrap();
    assert!(
        av_json.contains("\"PlayerAgeInDecades\"")
            && av_json.contains("\"PlayerHeightInFeet\"")
            && av_json.contains("\"PlayerAmericanShoeSize\"")
            && av_json.contains("\"round_to_nearest_half\":true")
            && av_json.contains("\"ColorOfPlayerEyes\""),
        "expected Avatar of Me IR in {av_json}"
    );

    let shoe_tree = compile_single(
        "Shoe Tree",
        "Creature — Treefolk",
        "This creature enters with up to two shoe counters on it. Use your shoes as counters.\nThis creature gets +1/+1 for each shoe counter on it.",
    );
    assert!(
        shoe_tree.strictly_compiled,
        "errors: {:?}",
        shoe_tree.faces[0].errors
    );
    let st_json = serde_json::to_string(&shoe_tree.faces[0].statics).unwrap();
    assert!(
        st_json.contains("\"EntersWithUpToPhysicalCounters\"")
            && st_json.contains("\"max_count\":2")
            && st_json.contains("\"YourShoes\""),
        "expected Shoe Tree IR in {st_json}"
    );

    let tshirt = compile_single(
        "Souvenir T-Shirt",
        "Artifact — Equipment",
        "Gear Up, sponsored by Wizards of the Coast — As this Equipment enters, roll two six-sided dice. For each Magic-branded item you're wearing, roll an additional six-sided die. Choose two of those results.\nEquipped creature gets +X/+Y, where X is the first chosen result and Y is the second.\nEquip {4}",
    );
    assert!(
        tshirt.strictly_compiled,
        "errors: {:?}",
        tshirt.faces[0].errors
    );
    let ts_json = serde_json::to_string(&tshirt.faces[0]).unwrap();
    assert!(
        ts_json.contains("\"RollAdditionalDicePer\"")
            && ts_json.contains("\"ChooseDieResults\"")
            && ts_json.contains("\"ChosenDieResult\""),
        "expected Souvenir T-Shirt IR in {ts_json}"
    );
}

#[test]
fn wave17_physical_dexterity_and_verbal_guessing_primitives() {
    let buzzbark = compile_single(
        "Ol' Buzzbark",
        "Legendary Creature — Goblin Warrior",
        "When Ol' Buzzbark enters, roll X six-sided dice onto the battlefield from a height of at least X inches. For each die, put a number of +1/+1 counters equal to the result on each creature you control that die is touching. For each die, Ol' Buzzbark deals damage equal to the result to each creature an opponent controls that die is touching.",
    );
    assert!(
        buzzbark.strictly_compiled,
        "errors: {:?}",
        buzzbark.faces[0].errors
    );
    let bz_json = serde_json::to_string(&buzzbark.faces[0].abilities[0]).unwrap();
    assert!(
        bz_json.contains("\"RollDiceOntoSurface\"")
            && bz_json.contains("\"ForEachPhysicalDie\"")
            && bz_json.contains("\"DieRollResult\"")
            && bz_json.contains("\"TouchedByPhysicalDie\""),
        "expected Ol' Buzzbark IR in {bz_json}"
    );

    let mobile = compile_single(
        "Mobile Clone",
        "Sorcery",
        "Using a mobile device, take a picture of target creature. That device enters as a token that's a photocopy of the pictured creature.",
    );
    assert!(
        mobile.strictly_compiled,
        "errors: {:?}",
        mobile.faces[0].errors
    );
    let mb_json = serde_json::to_string(&mobile.faces[0].spell_effects).unwrap();
    assert!(
        mb_json.contains("\"TakePictureOf\"")
            && mb_json.contains("\"MobileDeviceEntersAsPhotocopy\""),
        "expected Mobile Clone IR in {mb_json}"
    );

    let urza = compile_single(
        "Urza, Academy Headmaster",
        "Legendary Planeswalker — Urza",
        "+1: Head to AskUrza.com and click +1.\n−1: Head to AskUrza.com and click -1.\n−6: Head to AskUrza.com and click -6.",
    );
    assert!(urza.strictly_compiled, "errors: {:?}", urza.faces[0].errors);
    let uz_json = serde_json::to_string(&urza.faces[0].abilities).unwrap();
    assert!(
        uz_json.contains("\"ConsultExternalWebsite\"") && uz_json.contains("\"AskUrza.com\""),
        "expected Urza, Academy Headmaster IR in {uz_json}"
    );

    let spelling = compile_single(
        "Spelling Bee",
        "Creature — Alien Insect",
        "Flying, deathtouch\nWhenever this creature deals combat damage to a player, that player looks at the top card of your library and chooses a word on that card. You spell that word. If you spell it correctly, draw a card. Otherwise, scry 1.",
    );
    assert!(
        spelling.strictly_compiled,
        "errors: {:?}",
        spelling.faces[0].errors
    );
    let sp_json = serde_json::to_string(&spelling.faces[0].abilities).unwrap();
    assert!(
        sp_json.contains("\"ChooseWordOnTopLibraryCard\"")
            && sp_json.contains("\"SpellChosenWord\"")
            && sp_json.contains("\"SpelledWordCorrectly\""),
        "expected Spelling Bee IR in {sp_json}"
    );

    let sink = compile_single(
        "Knight of the Kitchen Sink",
        "Artifact Creature — Cyborg Knight",
        "First strike, protection from loose lips (Nothing with an open mouth in its artwork can block, target, deal damage to, or attach to this creature.)",
    );
    assert!(sink.strictly_compiled, "errors: {:?}", sink.faces[0].errors);
    let sk_json = serde_json::to_string(&sink.faces[0].keywords).unwrap();
    assert!(
        sk_json.contains("\"OpenMouthLooseLips\""),
        "expected Knight of the Kitchen Sink IR in {sk_json}"
    );

    let tchotchke = compile_single(
        "Tchotchke Elemental",
        "Creature — Elemental",
        "Whenever you create a token or put a counter or a sticker on another permanent, put a knickknack counter on this creature. Use a unique item that completely fits on this creature for each knickknack counter.\nThis creature gets +1/+1 for each knickknack counter on it.",
    );
    assert!(
        tchotchke.strictly_compiled,
        "errors: {:?}",
        tchotchke.faces[0].errors
    );
    let tc_json = serde_json::to_string(&tchotchke.faces[0].abilities[0]).unwrap();
    assert!(
        tc_json.contains("\"CreatesTokens\"")
            && tc_json.contains("\"CounterPlaced\"")
            && tc_json.contains("\"PutStickerOn\"")
            && tc_json.contains("\"UniqueItemFittingOnSelf\""),
        "expected Tchotchke Elemental IR in {tc_json}"
    );
}

#[test]
fn wave17_fail_closed_negative_tests() {
    // Regression guard: black-border die roll `"the result"` must still compile to `PriorActionKind::DieRollResult`.
    let bb_die = compile_single(
        "Deterministic Die Spell",
        "Sorcery",
        "Roll a d20. You gain life equal to the result.",
    );
    assert!(
        bb_die.strictly_compiled,
        "errors: {:?}",
        bb_die.faces[0].errors
    );
    let bb_die_json = serde_json::to_string(&bb_die.faces[0].spell_effects).unwrap();
    assert!(
        bb_die_json.contains("\"DieRollResult\""),
        "expected DieRollResult in {bb_die_json}"
    );

    // Regression guard: `PreventDamage` `to <subj>` must NOT greedily consume a chained clause subject.
    let bb_prevent = compile_single(
        "Prevent And Gain",
        "Instant",
        "Prevent all combat damage that would be dealt to target creature this turn and you gain 2 life.",
    );
    assert!(
        bb_prevent.strictly_compiled,
        "errors: {:?}",
        bb_prevent.faces[0].errors
    );

    // Regression guard: `the result of a six-sided die roll` must compile cleanly.
    let bowling = compile_single(
        "Goblin Bowling Team",
        "Creature — Goblin",
        "If Goblin Bowling Team would deal damage to a permanent or player, it deals that much damage plus the result of a six-sided die roll to that permanent or player instead.",
    );
    assert!(
        bowling.strictly_compiled,
        "errors: {:?}",
        bowling.faces[0].errors
    );

    // Lowercase prose modal bullets must NEVER fall into `NamedCardSpellEffect`.
    let bad_modal = compile_single(
        "Bad Modal",
        "Instant",
        "Choose one —\n• juggle three bananas\n• dance wildly",
    );
    assert!(!bad_modal.strictly_compiled);

    // Unknown physical cost atom must fail closed.
    let bad_phys_cost = compile_single(
        "Bad Physical Cost",
        "Artifact",
        "Juggle three bananas: Draw a card.",
    );
    assert!(!bad_phys_cost.strictly_compiled);

    // Unknown trivia category must fail closed.
    let bad_trivia = compile_single(
        "Bad Trivia",
        "Sorcery",
        "An opponent chooses banana card, artifact card, or expansion, then mills a card.",
    );
    assert!(!bad_trivia.strictly_compiled);

    // Invalid physical drop height unit must fail closed.
    let bad_drop = compile_single(
        "Bad Drop",
        "Sorcery",
        "Drop three cards you own from outside the game onto the playing area from a height of at least one banana.",
    );
    assert!(!bad_drop.strictly_compiled);

    // Unknown art feature must fail closed.
    let bad_feature = compile_single(
        "Bad Feature",
        "Instant",
        "Destroy target creature with a banana.",
    );
    assert!(!bad_feature.strictly_compiled);
}

#[test]
fn wave18_clean_slate_un_set_and_modular_choice_primitives() {
    // 1. Comma-and-conjunction control list (`Urza's Fun House`)
    let fun_house = compile_single(
        "Urza's Fun House",
        "Land — Urza's",
        "{T}: Add {C}.\n{T}: Add {∞}. Activate only once and only if you control an Urza's Mine, an Urza's Power-Plant, and an Urza's Tower.\n{7}, {T}: Head to AskUrza.com and click Urza's Fun House.",
    );
    assert!(
        fun_house.strictly_compiled,
        "errors: {:?}",
        fun_house.faces[0].errors
    );
    let fh_json = serde_json::to_string(&fun_house.faces[0]).unwrap();
    assert!(
        fh_json.contains("\"Mine\"")
            && fh_json.contains("\"Power-Plant\"")
            && fh_json.contains("\"Tower\"")
    );

    // 2. Cross-game Un-game player refs + life bidding (`Side Quest`, `Gimme Five`, `Exit Through the Grift Shop`)
    let side_quest = compile_single(
        "Side Quest",
        "Sorcery",
        "Target player in an Un-game you can see from your seat gains control of target creature you control until your next turn. At the beginning of your next upkeep, put two +1/+1 counters on that creature.",
    );
    assert!(
        side_quest.strictly_compiled,
        "errors: {:?}",
        side_quest.faces[0].errors
    );
    let sq_json = serde_json::to_string(&side_quest.faces[0]).unwrap();
    assert!(sq_json.contains("\"UnGamePlayer\"") && sq_json.contains("\"VisibleFromSeat\""));

    let gimme_five = compile_single(
        "Gimme Five",
        "Instant",
        "You gain 1 life for each person who high-fives you in the next thirty seconds. Each player in an Un-game who high-fives you gains 1 life.",
    );
    assert!(
        gimme_five.strictly_compiled,
        "errors: {:?}",
        gimme_five.faces[0].errors
    );
    let gf_json = serde_json::to_string(&gimme_five.faces[0]).unwrap();
    assert!(
        gf_json.contains("\"PeopleWhoHighFived\"")
            && gf_json.contains("\"seconds\":30")
            && gf_json.contains("\"HighFivedYou\"")
    );

    let grift_shop = compile_single(
        "Exit Through the Grift Shop",
        "Sorcery",
        "Yell \"Who wants a souvenir?\" and announce the name of a nonland card in your graveyard. Each player in an Un-game who can hear you may bid life. You start the bidding at 0. The high bidder loses life equal to the high bid. They copy the card and may cast the copy without paying its mana cost. If you didn't win the bid, you gain life equal to the high bid and create that many Treasure tokens.",
    );
    assert!(
        grift_shop.strictly_compiled,
        "errors: {:?}",
        grift_shop.faces[0].errors
    );
    let gs_json = serde_json::to_string(&grift_shop.faces[0]).unwrap();
    assert!(
        gs_json.contains("\"SayPhrase\"")
            && gs_json.contains("\"AnnounceCardName\"")
            && gs_json.contains("\"CanHearYou\"")
            && gs_json.contains("\"WonBidding\"")
    );

    // 3. Name letter comparison + reads-source trigger + turned to stone (`Stone-Cold Basilisk`)
    let basilisk = compile_single(
        "Stone-Cold Basilisk",
        "Creature — Basilisk",
        "Whenever Stone-Cold Basilisk blocks or becomes blocked by a creature with fewer letters in its name, destroy that creature at end of combat.\nWhenever an opponent reads Stone-Cold Basilisk, that player is turned to stone until end of turn. Stoned players can't attack, block, cast spells, or activate abilities.",
    );
    assert!(
        basilisk.strictly_compiled,
        "errors: {:?}",
        basilisk.faces[0].errors
    );
    let bas_json = serde_json::to_string(&basilisk.faces[0]).unwrap();
    assert!(
        bas_json.contains("\"NameLetterCountCompare\"")
            && bas_json.contains("\"ReadsSource\"")
            && bas_json.contains("\"TurnedToStone\"")
            && bas_json.contains("\"StonedPlayers\"")
            && bas_json.contains("\"CantAttack\"")
            && bas_json.contains("\"CantBlock\"")
    );

    // 4. External inanimate object + multi-sticker list + timed sketch + hidden tokens (`Animate Object`, `D00-DL, Caricaturist`, `Surprise Party`)
    let animate_obj = compile_single(
        "Animate Object",
        "Sorcery",
        "You get seven {TK}. Choose an inanimate object you own from outside the game. Put a power and toughness sticker on it. You may also put a name sticker, an art sticker, and/or an ability sticker on it. Put it onto the battlefield as a creature token.",
    );
    assert!(
        animate_obj.strictly_compiled,
        "errors: {:?}",
        animate_obj.faces[0].errors
    );
    let ao_json = serde_json::to_string(&animate_obj.faces[0]).unwrap();
    assert!(
        ao_json.contains("\"ChooseExternalObject\"")
            && ao_json.contains("\"InanimateObject\"")
            && ao_json.contains("\"PutExternalObjectAsToken\"")
    );

    let doodl = compile_single(
        "D00-DL, Caricaturist",
        "Legendary Artifact Creature — Robot",
        "When D00-DL, Caricaturist enters, create a 4/4 colorless Sketch creature token, which you have fifteen seconds to draw. The token has flying if it has wings in its art. The same is true for first strike and a sword, vigilance and a shield, menace and mean eyes, trample and horns, deathtouch and claws, lifelink and fangs, and haste and footwear.",
    );
    assert!(
        doodl.strictly_compiled,
        "errors: {:?}",
        doodl.faces[0].errors
    );
    let doodl_json = serde_json::to_string(&doodl.faces[0]).unwrap();
    assert!(
        doodl_json.contains("\"Sketch\"")
            && doodl_json.contains("\"TimedArtDrawing\"")
            && doodl_json.contains("\"GrantKeywordIfArtFeature\"")
            && doodl_json.contains("\"Footwear\"")
    );

    let surprise = compile_single(
        "Surprise Party",
        "Enchantment",
        "When Surprise Party enters, yell \"Surprise!\" and put onto the battlefield any number of printed Clown Robot tokens that aren't touching each other, that you hid on the battlefield before you cast Surprise Party, and that weren't spotted by an opponent before you cast Surprise Party.\nRobots you control get +1/+0 and have vigilance.",
    );
    assert!(
        surprise.strictly_compiled,
        "errors: {:?}",
        surprise.faces[0].errors
    );
    let sp_json = serde_json::to_string(&surprise.faces[0]).unwrap();
    assert!(
        sp_json.contains("\"SayPhrase\"")
            && sp_json.contains("\"PutHiddenPhysicalTokensOntoBattlefield\"")
            && sp_json.contains("\"Clown\"")
            && sp_json.contains("\"Robot\"")
    );

    // 5. Hide/sneak from hand + forehead top-card visibility (`Cheatyface`, `Entirely Normal Armchair`, `Psychic Network`)
    let cheaty = compile_single(
        "Cheatyface",
        "Creature — Efreet",
        "If Cheatyface is in your hand, you may sneak Cheatyface onto the battlefield. If an opponent catches you right away, that player may exile Cheatyface.\nFlying",
    );
    assert!(
        cheaty.strictly_compiled,
        "errors: {:?}",
        cheaty.faces[0].errors
    );
    let ch_json = serde_json::to_string(&cheaty.faces[0]).unwrap();
    assert!(
        ch_json.contains("\"HideOrSneakFromHand\"")
            && ch_json.contains("\"catch_exile_immediately\":true")
    );

    let armchair = compile_single(
        "Entirely Normal Armchair",
        "Artifact",
        "During your turn, if Entirely Normal Armchair is in your hand, you may hide it on the battlefield.\n{0}: Return Entirely Normal Armchair to its owner's hand. Only your opponents may activate this ability and only if they see Entirely Normal Armchair.\n{2}, Sacrifice Entirely Normal Armchair: Destroy target attacking creature.",
    );
    assert!(
        armchair.strictly_compiled,
        "errors: {:?}",
        armchair.faces[0].errors
    );
    let arm_json = serde_json::to_string(&armchair.faces[0]).unwrap();
    assert!(arm_json.contains("\"HideOrSneakFromHand\"") && arm_json.contains("\"PlayerSees\""));

    let psychic = compile_single(
        "Psychic Network",
        "Enchantment",
        "Each player plays with the top card of their library held against their forehead, revealed to each other player.",
    );
    assert!(
        psychic.strictly_compiled,
        "errors: {:?}",
        psychic.faces[0].errors
    );
    assert!(
        serde_json::to_string(&psychic.faces[0])
            .unwrap()
            .contains("\"PlayWithTopOnForeheadRevealedToOthers\"")
    );

    // 6. Physical body-part / limb mechanics (`Sly Spy`, `The Fallen Apart`, `Farewell to Arms`)
    let sly_spy = compile_single(
        "Sly Spy",
        "Creature — Human Spy",
        "Whenever Sly Spy deals combat damage to a player, that player loses a finger until Sly Spy leaves the battlefield.",
    );
    assert!(
        sly_spy.strictly_compiled,
        "errors: {:?}",
        sly_spy.faces[0].errors
    );
    assert!(
        serde_json::to_string(&sly_spy.faces[0])
            .unwrap()
            .contains("\"LoseFinger\"")
    );

    let fallen = compile_single(
        "The Fallen Apart",
        "Creature — Zombie",
        "The Fallen Apart enters with two arms and two legs.\nWhenever damage is dealt to The Fallen Apart, remove an arm or a leg from it.\nThe Fallen Apart can't attack if it has no legs and can't block if it has no arms.",
    );
    assert!(
        fallen.strictly_compiled,
        "errors: {:?}",
        fallen.faces[0].errors
    );
    let fall_json = serde_json::to_string(&fallen.faces[0]).unwrap();
    assert!(
        fall_json.contains("\"EntersWithBodyParts\"")
            && fall_json.contains("\"RemoveBodyPart\"")
            && fall_json.contains("\"SubjectHasNoBodyPart\"")
    );

    let farewell = compile_single(
        "Farewell to Arms",
        "Enchantment",
        "As Farewell to Arms enters, choose a hand attached to an opponent's arm.\nWhen the chosen hand isn't behind its owner's back, sacrifice Farewell to Arms. If you do, that player discards their hand . . . of cards.",
    );
    assert!(
        farewell.strictly_compiled,
        "errors: {:?}",
        farewell.faces[0].errors
    );
    let fw_json = serde_json::to_string(&farewell.faces[0]).unwrap();
    assert!(
        fw_json.contains("\"AsEntersChooseBodyPart\"")
            && fw_json.contains("\"ChosenBodyPartPositionLost\"")
            && fw_json.contains("\"BehindOwnersBack\"")
    );

    // 7. Verbal/permission, library-search, letter-bomb, and modular choice (`Rings a Bell`, `Common Courtesy`, `Sorry`, `Infernal Spawn of Infernal Spawn of Evil`, `Letter Bomb`, `Convention Maro`)
    let rings = compile_single(
        "Rings a Bell",
        "Enchantment",
        "As Rings a Bell enters, choose a word with four or more letters.\nAfter you say the chosen word for the first time each turn, an opponent may ring or imitate a bell within five seconds. When no opponent does, draw a card.",
    );
    assert!(
        rings.strictly_compiled,
        "errors: {:?}",
        rings.faces[0].errors
    );
    assert!(
        serde_json::to_string(&rings.faces[0])
            .unwrap()
            .contains("\"FirstTimeSayChosenWordChallenge\"")
    );

    let courtesy = compile_single(
        "Common Courtesy",
        "Enchantment",
        "Whenever a player casts a spell without asking your permission while casting it, counter that spell.\nWhen a player asks you permission to cast a spell and you refuse, counter that spell and sacrifice Common Courtesy.",
    );
    assert!(
        courtesy.strictly_compiled,
        "errors: {:?}",
        courtesy.faces[0].errors
    );
    let cc_json = serde_json::to_string(&courtesy.faces[0]).unwrap();
    assert!(
        cc_json.contains("\"CastSpellWithoutPermission\"")
            && cc_json.contains("\"PermissionRefusedForSpell\"")
    );

    let sorry = compile_single(
        "Sorry",
        "Enchantment",
        "Before any player casts a spell with the same name as a card in any graveyard, that player may say \"sorry.\" If they don't, any other player may say \"sorry\" as the spell is being cast. When another player says \"sorry\" this way, counter the spell.\nWhenever a player says \"sorry\" at any other time, Sorry deals 2 damage to that player.",
    );
    assert!(
        sorry.strictly_compiled,
        "errors: {:?}",
        sorry.faces[0].errors
    );
    let sorry_json = serde_json::to_string(&sorry.faces[0]).unwrap();
    assert!(
        sorry_json.contains("\"BeforeCastSpellSayWordOrCounter\"")
            && sorry_json.contains("\"WordSorryAtOtherTime\"")
    );

    let infernal_spawn = compile_single(
        "Infernal Spawn of Infernal Spawn of Evil",
        "Creature — Demon Child",
        "Flying, first strike, trample\nOnce each turn, while you're searching your library, you may pay {1}{B}, reveal Infernal Spawn of Infernal Spawn of Evil from your library and say \"I'm coming, too\" If you do, Infernal Spawn of Infernal Spawn of Evil deals 2 damage to a player of your choice.",
    );
    assert!(
        infernal_spawn.strictly_compiled,
        "errors: {:?}",
        infernal_spawn.faces[0].errors
    );
    let is_json = serde_json::to_string(&infernal_spawn.faces[0]).unwrap();
    assert!(
        is_json.contains("\"WhileSearchingLibraryAction\"")
            && is_json.contains("\"AnyPlayer\"")
            && !is_json.contains("\"ChosenPlayer\"")
    );

    let letter_bomb = compile_single(
        "Letter Bomb",
        "Artifact",
        "When Letter Bomb enters, sign it and shuffle it into target player's library. That player reveals each card they draw until they draw Letter Bomb. When that player draws Letter Bomb, it deals 19½ damage to them.",
    );
    assert!(
        letter_bomb.strictly_compiled,
        "errors: {:?}",
        letter_bomb.faces[0].errors
    );
    let lb_json = serde_json::to_string(&letter_bomb.faces[0]).unwrap();
    assert!(
        lb_json.contains("\"SignCard\"")
            && lb_json.contains("\"RevealDrawsUntilCard\"")
            && lb_json.contains("\"DrawsSpecificCard\"")
    );

    let conv_maro = compile_single(
        "Convention Maro",
        "Legendary Creature — Elemental Gamer",
        "Whenever you cast a spell that [CHOICE A], create a green Elemental creature token named Maro with \"This creature's power and toughness are each equal to the number of [CHOICE B].\"\n— As you create your deck, choose an [A] and a [B] —\n• [A1] \"is an Elemental\" | [A2] \"has a watermark or landscape orientation\" | [A3] \"targets a creature you control\"\n• [B1] \"cards in your hand\" | [B2] \"card types among cards in your graveyard\" | [B3] \"artists among nonland, nontoken permanents you control\"",
    );
    assert!(
        conv_maro.strictly_compiled,
        "errors: {:?}",
        conv_maro.faces[0].errors
    );
    let cm_json = serde_json::to_string(&conv_maro.faces[0]).unwrap();
    assert!(
        cm_json.contains("\"MatchesDeckChoiceSlot\":\"A\"")
            && cm_json.contains("\"DeckChoiceSlotCount\":\"B\"")
            && cm_json.contains("\"DeckConstructionChoiceHeader\"")
            && cm_json.contains("\"DeckConstructionChoiceRow\"")
            && cm_json.contains("\"SpellHasWatermarkOrLandscapeOrientation\"")
            && cm_json.contains("\"DistinctArtists\"")
    );

    // 8. Regression guards (`Sower of Discord`, `Illusionary Informant`)
    let sower = compile_single(
        "Sower of Discord",
        "Creature — Demon",
        "Flying\nAs Sower of Discord enters, choose two players.\nWhenever damage is dealt to one of the chosen players, the other chosen player also loses that much life.",
    );
    assert!(
        sower.strictly_compiled,
        "errors: {:?}",
        sower.faces[0].errors
    );

    let informant = compile_single(
        "Illusionary Informant",
        "Creature — Bird Illusion",
        "Draft this card face up.\nDuring the draft, you may turn this card face down. If you do, look at the next card drafted by a player of your choice.\nFlying",
    );
    assert!(
        informant.strictly_compiled,
        "errors: {:?}",
        informant.faces[0].errors
    );

    // 9. Fail-closed negative tests
    let bad_deck_choice = compile_single(
        "Bad Deck Choice",
        "Creature — Elemental",
        "• [A1] \"juggles three bananas\" | [A2] \"is an Elemental\"",
    );
    assert!(!bad_deck_choice.strictly_compiled);

    let bad_sketch_feature = compile_single(
        "Bad Sketch",
        "Creature — Robot",
        "When Bad Sketch enters, create a 4/4 colorless Sketch creature token, which you have fifteen seconds to draw. The token has flying if it has bananas in its art.",
    );
    assert!(!bad_sketch_feature.strictly_compiled);

    let bad_body_part = compile_single(
        "Bad Body Part",
        "Creature — Zombie",
        "Bad Body Part can't attack if it has no bananas.",
    );
    assert!(!bad_body_part.strictly_compiled);

    let bad_ungame = compile_single(
        "Bad Un-Game",
        "Sorcery",
        "Target player in an Un-game who juggles bananas draws a card.",
    );
    assert!(!bad_ungame.strictly_compiled);

    // Audit regression guards:
    // 1. Sentence-wide trailing `as long as` must apply to BOTH `can't attack` and `can't be blocked`.
    let shared_cond_cant = compile_single(
        "Island Stalker",
        "Creature — Merfolk",
        "Island Stalker can't attack and can't be blocked as long as you control an Island.",
    );
    assert!(
        shared_cond_cant.strictly_compiled,
        "errors: {:?}",
        shared_cond_cant.faces[0].errors
    );
    let sc_json = serde_json::to_string(&shared_cond_cant.faces[0]).unwrap();
    assert!(
        sc_json.matches("\"Island\"").count() >= 2
            && sc_json.contains("\"CantAttack\"")
            && sc_json.contains("\"CantBeBlocked\""),
        "expected Island condition on both restrictions: {sc_json}"
    );

    // 2. Standard delayed trigger `When you draw a card, ...` must NOT be hijacked into `DrawsSpecificCard`.
    let std_draw_delayed = compile_single(
        "Standard Draw Delayed",
        "Instant",
        "When you draw a card, you gain 1 life.",
    );
    assert!(
        std_draw_delayed.strictly_compiled,
        "errors: {:?}",
        std_draw_delayed.faces[0].errors
    );
    let sd_json = serde_json::to_string(&std_draw_delayed.faces[0]).unwrap();
    assert!(
        !sd_json.contains("\"DrawsSpecificCard\""),
        "standard draw trigger must not emit DrawsSpecificCard: {sd_json}"
    );

    // 3. Disjunctive `or` sticker list must fail closed rather than emitting both unconditionally.
    let bad_or_sticker = compile_single(
        "Bad Or Sticker",
        "Sorcery",
        "Put a name sticker or an art sticker on target creature.",
    );
    assert!(!bad_or_sticker.strictly_compiled);
}
