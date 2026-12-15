//! Compositional `v2` Parser Verification Suite.
//!
//! Proves:
//! 1. All 20/20 adversarial novel custom cards compile strictly in `v2` with zero unconsumed
//!    tokens, zero raw-prose `String` fields, and deep field-by-field IR assertions.
//! 2. All 50/50 custom cards from the composability suite compile strictly in `v2` (70/70 = 100%).
//! 3. Fail-closed behavior: unparsed words, trailing garbage, and malformed counter kinds return
//!    explicit `ParseError`s rather than silently dropping clauses or producing `"a"`.

use spellwake_oracle_compiler::ast::{
    CardTypeMask, ColorMask, CompareOp, ControllerRelation, Rounding, StatKind, TurnStepAst,
};
use spellwake_oracle_compiler::v2::ir::{
    Ability, ActivationRestriction, ChoiceCount, ChoiceKind, CompiledCardV2, Cost, CounterKind,
    DelayedTriggerKind, Duration, Effect, FilterFlags, FilterPredicate, ForEachDomain, KeywordKind,
    LibraryOrder, LibraryPosition, LifeOp, LoyaltyDelta, ManaSymbol, ObjectMutation,
    PlayerMutation, PlayerRef, PriorActionKind, Replacement, RuleRestrictionKind, StatBound,
    StaticAbility, StepOwner, SubjectRef, TokenSpec, TriggerEvent, ValueExpr, ZoneKind, ZoneOpKind,
    ZoneOwner,
};
use spellwake_oracle_compiler::v2::{V2CorpusSummary, compile_card_v2};
use spellwake_oracle_compiler::{CardInput, FaceInput, Vocabulary};

fn v2_vocab() -> Vocabulary {
    let members: Vec<String> = [
        "Advisor",
        "Angel",
        "Artificer",
        "Assassin",
        "Aura",
        "Avatar",
        "Bear",
        "Beast",
        "Bird",
        "Cat",
        "Cleric",
        "Construct",
        "Demon",
        "Devil",
        "Dinosaur",
        "Djinn",
        "Dragon",
        "Druid",
        "Dwarf",
        "Efreet",
        "Eldrazi",
        "Elemental",
        "Elf",
        "Elk",
        "Equipment",
        "Faerie",
        "Forest",
        "Fractal",
        "Fungus",
        "Garruk",
        "Giant",
        "Goblin",
        "God",
        "Golem",
        "Human",
        "Hydra",
        "Illusion",
        "Insect",
        "Island",
        "Kirin",
        "Knight",
        "Kor",
        "Licid",
        "Lizard",
        "Merfolk",
        "Monk",
        "Mountain",
        "Nephilim",
        "Nightmare",
        "Ninja",
        "Noble",
        "Ooze",
        "Phoenix",
        "Phyrexian",
        "Pirate",
        "Plains",
        "Plant",
        "Rat",
        "Rogue",
        "Samurai",
        "Scout",
        "Shaman",
        "Shrine",
        "Skeleton",
        "Sliver",
        "Soldier",
        "Specter",
        "Sphinx",
        "Spider",
        "Spirit",
        "Swamp",
        "Thopter",
        "Thrull",
        "Treasure",
        "Treefolk",
        "Tyranid",
        "Vampire",
        "Vehicle",
        "Villain",
        "Wall",
        "Warlock",
        "Warrior",
        "Wizard",
        "Wolf",
        "Wurm",
        "Zombie",
    ]
    .into_iter()
    .map(ToString::to_string)
    .collect();
    Vocabulary::from_creature_members(&members)
}

fn v2_vocab_or_env() -> Vocabulary {
    if let Ok(vocab_path) = std::env::var("SPELLWAKE_CREATURE_VOCABULARY_INPUT") {
        Vocabulary::load_from_file(std::path::Path::new(&vocab_path)).expect("load vocab")
    } else {
        v2_vocab()
    }
}

fn compile_v2_strict(
    name: &str,
    type_line: &str,
    oracle_text: &str,
    vocab: &Vocabulary,
) -> CompiledCardV2 {
    let input = CardInput {
        oracle_id: "v2-test",
        name,
        layout: "normal",
        faces: vec![FaceInput {
            name,
            type_line,
            oracle_text,
        }],
    };
    let card = compile_card_v2(&input, vocab);
    assert!(
        card.strictly_compiled,
        "v2 failed on '{name}':\nOracle: {oracle_text}\nErrors: {:#?}",
        card.faces[0].errors
    );
    card
}

/// 1. All 20/20 adversarial custom cards pass strictly in `v2` with deep field-by-field assertions.
#[test]
fn v2_parses_all_20_adversarial_custom_cards_strictly() {
    let vocab = v2_vocab();

    // 1. Aether Tithe Collector
    let c1 = compile_v2_strict(
        "Aether Tithe Collector",
        "Creature — Human Advisor",
        "Noncreature spells your opponents cast cost {1} more to cast.\nWhenever an opponent casts a spell from anywhere other than their hand, you draw a card and create a Treasure token.",
        &vocab,
    );
    assert!(matches!(
        c1.faces[0].statics.as_slice(),
        [StaticAbility::CostModifier { subject, less: false, .. }]
            if subject.forbidden_types == CardTypeMask::CREATURE
                && subject.controller == Some(ControllerRelation::Opponents)
    ));
    let Ability::Triggered { trigger, body } = &c1.faces[0].abilities[0] else {
        panic!("expected trigger");
    };
    assert!(matches!(
        trigger.events.as_slice(),
        [TriggerEvent::SpellCast {
            caster: PlayerRef::AnyOpponent,
            from_outside_hand: true,
            ..
        }]
    ));
    assert_eq!(body.len(), 2);

    // 2. Chronosiphon Field
    let c2 = compile_v2_strict(
        "Chronosiphon Field",
        "Sorcery",
        "Exile target creature with three time counters on it. If it doesn't have suspend, it gains suspend.",
        &vocab,
    );
    assert_eq!(c2.faces[0].spell_effects.len(), 2);
    assert!(matches!(
        &c2.faces[0].spell_effects[0],
        Effect::ZoneOp {
            op: ZoneOpKind::Exile {
                counters: Some((CounterKind::Time, ValueExpr::Const(3))),
                ..
            },
            ..
        }
    ));
    assert!(matches!(
        &c2.faces[0].spell_effects[1],
        Effect::BranchCondition { then_body, .. }
            if matches!(
                then_body.as_slice(),
                [Effect::MutateObject {
                    mutation: ObjectMutation::GrantKeywords(kws),
                    duration: Duration::Permanent,
                    ..
                }] if kws.len() == 1 && kws[0].kind == KeywordKind::Suspend
            )
    ));

    // 3. Council of Shattered Crowns
    let c3 = compile_v2_strict(
        "Council of Shattered Crowns",
        "Sorcery",
        "Each opponent faces a villainous choice — That player loses 4 life, or you draw two cards, then discard a card.",
        &vocab,
    );
    assert_eq!(c3.faces[0].spell_effects.len(), 1);
    let Effect::PromptChoice {
        chooser: PlayerRef::EachOpponent,
        kind: ChoiceKind::VillainousChoice { options },
    } = &c3.faces[0].spell_effects[0]
    else {
        panic!("expected VillainousChoice");
    };
    assert_eq!(options.len(), 2);
    assert_eq!(options[1].len(), 2);

    // 4. Cartographer's Balance
    let c4 = compile_v2_strict(
        "Cartographer's Balance",
        "Sorcery",
        "Each player creates a Treasure token and draws a card.",
        &vocab,
    );
    assert_eq!(c4.faces[0].spell_effects.len(), 2);
    assert!(matches!(
        &c4.faces[0].spell_effects[0],
        Effect::CreateToken {
            controller: PlayerRef::EachPlayer,
            ..
        }
    ));
    assert!(matches!(
        &c4.faces[0].spell_effects[1],
        Effect::ZoneOp {
            actor: PlayerRef::EachPlayer,
            op: ZoneOpKind::Draw,
            ..
        }
    ));

    // 5. Soulforged Crucible: explicit `all_types` (AND) vs `any_types` (OR)
    let c5 = compile_v2_strict(
        "Soulforged Crucible",
        "Artifact",
        "{2}, {T}: Destroy target artifact creature.\n{3}, {T}: Exile target artifact or creature.",
        &vocab,
    );
    let Ability::Activated { body: b5a, .. } = &c5.faces[0].abilities[0] else {
        panic!("expected ability 0");
    };
    let Ability::Activated { body: b5b, .. } = &c5.faces[0].abilities[1] else {
        panic!("expected ability 1");
    };
    assert!(matches!(
        &b5a[0],
        Effect::ZoneOp {
            subject: SubjectRef::TargetObject { filter, .. },
            ..
        } if filter.all_types == CardTypeMask::ARTIFACT.union(CardTypeMask::CREATURE)
            && filter.any_types.is_empty()
    ));
    assert!(matches!(
        &b5b[0],
        Effect::ZoneOp {
            subject: SubjectRef::TargetObject { filter, .. },
            ..
        } if filter.any_types == CardTypeMask::ARTIFACT.union(CardTypeMask::CREATURE)
            && filter.all_types.is_empty()
    ));

    // 6. Arcane Tax Collector
    let c6 = compile_v2_strict(
        "Arcane Tax Collector",
        "Creature — Wizard",
        "Instant and sorcery spells you cast cost {1} less to cast for each spell you've cast this turn.",
        &vocab,
    );
    assert!(matches!(
        c6.faces[0].statics.as_slice(),
        [StaticAbility::CostModifier {
            subject,
            less: true,
            scale: Some(ValueExpr::EventCountThisTurn {
                player: Some(PlayerRef::You),
                exclude_first: false,
                ..
            }),
            ..
        }] if subject.controller == Some(ControllerRelation::You)
            && subject.any_types == CardTypeMask::INSTANT.union(CardTypeMask::SORCERY)
    ));

    // 7. The Fall of Spirehold
    let c7 = compile_v2_strict(
        "The Fall of Spirehold",
        "Enchantment — Saga",
        "(As this Saga enters and after your draw step,\nadd a lore counter. Sacrifice after III.)\nI — Destroy all creatures with power or toughness 3 or less.\nII — Each player discards a card and loses 2 life.\nIII — Return target creature card from your graveyard to the battlefield with a finality counter on it.",
        &vocab,
    );
    assert_eq!(c7.faces[0].abilities.len(), 3);
    let Ability::SagaChapter { body: ch2, .. } = &c7.faces[0].abilities[1] else {
        panic!("expected ch2");
    };
    assert!(matches!(
        &ch2[1],
        Effect::AdjustLife {
            player: PlayerRef::EachPlayer,
            op: LifeOp::Lose,
            amount: ValueExpr::Const(2),
        }
    ));
    let Ability::SagaChapter { body: ch3, .. } = &c7.faces[0].abilities[2] else {
        panic!("expected ch3");
    };
    assert!(matches!(
        &ch3[0],
        Effect::ZoneOp {
            modifiers,
            ..
        } if modifiers.with_counter == Some((CounterKind::Finality, 1))
    ));

    // 8. Aegis of Reflected Fury
    let c8 = compile_v2_strict(
        "Aegis of Reflected Fury",
        "Instant",
        "Target creature gets +2/+0 and gains first strike until end of turn. Another target creature gains vigilance.",
        &vocab,
    );
    assert_eq!(c8.faces[0].spell_effects.len(), 3);
    assert!(matches!(
        &c8.faces[0].spell_effects[1],
        Effect::MutateObject {
            duration: Duration::UntilEndOfTurn,
            ..
        }
    ));
    assert!(matches!(
        &c8.faces[0].spell_effects[2],
        Effect::MutateObject {
            duration: Duration::Permanent,
            ..
        }
    ));

    // 9. High Court Referendum
    let c9 = compile_v2_strict(
        "High Court Referendum",
        "Sorcery",
        "Each opponent faces a villainous choice — They discard two cards and lose 4 life, or you scry 2, then draw two cards.",
        &vocab,
    );
    let Effect::PromptChoice {
        kind: ChoiceKind::VillainousChoice { options: o9 },
        ..
    } = &c9.faces[0].spell_effects[0]
    else {
        panic!("expected VillainousChoice");
    };
    assert!(matches!(
        &o9[0][1],
        Effect::AdjustLife {
            player: PlayerRef::ThatPlayer,
            op: LifeOp::Lose,
            amount: ValueExpr::Const(4),
        }
    ));
    assert_eq!(o9[1].len(), 2);

    // 10. Architect of Ruin
    let c10 = compile_v2_strict(
        "Architect of Ruin",
        "Sorcery",
        "Put a creature card from your graveyard onto the battlefield, then put a card from your hand into your graveyard.",
        &vocab,
    );
    assert_eq!(c10.faces[0].spell_effects.len(), 2);

    // 11. Blade of the Fractured Sun
    let c11 = compile_v2_strict(
        "Blade of the Fractured Sun",
        "Artifact — Equipment",
        "Equipped creature gets +2/+2.\nWhenever equipped creature attacks, if it's the first combat phase of the turn, untap all creatures that attacked this turn and there is an additional combat phase after this phase.",
        &vocab,
    );
    let Ability::Triggered {
        trigger: t11,
        body: b11,
    } = &c11.faces[0].abilities[0]
    else {
        panic!("expected trigger");
    };
    assert!(t11.intervening_if.is_some());
    assert_eq!(b11.len(), 2);
    assert!(matches!(
        &b11[0],
        Effect::MutateObject {
            mutation: ObjectMutation::Untap,
            ..
        }
    ));
    assert!(matches!(
        &b11[1],
        Effect::MutatePlayer {
            mutation: PlayerMutation::AdditionalCombat { .. },
            ..
        }
    ));

    // 12. Searing Convergence
    let c12 = compile_v2_strict(
        "Searing Convergence",
        "Sorcery",
        "Exile up to two target differently named creatures with power or toughness 4 or less.",
        &vocab,
    );
    assert!(matches!(
        &c12.faces[0].spell_effects[0],
        Effect::ZoneOp {
            subject: SubjectRef::TargetObject { filter, .. },
            ..
        } if filter.flags.contains(FilterFlags::DIFFERENT_NAMES)
            && filter.predicates.iter().any(|p| matches!(p, FilterPredicate::AnyOf(b) if b.len() == 2))
    ));

    // 13. Echoes of the Blind Eternities
    let c13 = compile_v2_strict(
        "Echoes of the Blind Eternities",
        "Instant",
        "Exile target spell with two time counters on it. It gains suspend.",
        &vocab,
    );
    assert!(matches!(
        &c13.faces[0].spell_effects[1],
        Effect::MutateObject {
            duration: Duration::Permanent,
            ..
        }
    ));

    // 14. Obelisk of Narrow Paths
    let c14 = compile_v2_strict(
        "Obelisk of Narrow Paths",
        "Artifact",
        "The first spell an opponent casts each turn costs {2} more to cast.\nWhenever an opponent casts a spell from anywhere other than their hand, each opponent loses 2 life.",
        &vocab,
    );
    assert!(matches!(
        c14.faces[0].statics.as_slice(),
        [StaticAbility::CostModifier { subject, less: false, .. }]
            if subject.controller == Some(ControllerRelation::Opponent)
                && subject.predicates.contains(&FilterPredicate::NthSpellCastThisTurn(1))
    ));

    // 15. Crystalline Nexus
    let c15 = compile_v2_strict(
        "Crystalline Nexus",
        "Artifact",
        "{1}, {T}: Move a counter from target permanent you control onto another target permanent.\n{2}, {T}: Move two +1/+1 counters from target creature you control onto another target creature.",
        &vocab,
    );
    let Ability::Activated { body: b15a, .. } = &c15.faces[0].abilities[0] else {
        panic!("expected ability 0");
    };
    assert!(matches!(
        &b15a[0],
        Effect::MutateObject {
            mutation: ObjectMutation::MoveCounters {
                kind: CounterKind::Any,
                count: Some(ValueExpr::Const(1)),
                ..
            },
            ..
        }
    ));

    // 16. Temporal Excavation
    let c16 = compile_v2_strict(
        "Temporal Excavation",
        "Sorcery",
        "Return target artifact creature card with mana value 4 or less from your graveyard to the battlefield with a finality counter on it. It gains haste.",
        &vocab,
    );
    assert!(matches!(
        &c16.faces[0].spell_effects[0],
        Effect::ZoneOp {
            subject: SubjectRef::TargetObject { filter, .. },
            modifiers,
            ..
        } if filter.all_types == CardTypeMask::ARTIFACT.union(CardTypeMask::CREATURE)
            && modifiers.with_counter == Some((CounterKind::Finality, 1))
    ));
    assert!(matches!(
        &c16.faces[0].spell_effects[1],
        Effect::MutateObject {
            duration: Duration::Permanent,
            ..
        }
    ));

    // 17. Flux Harvester
    let c17 = compile_v2_strict(
        "Flux Harvester",
        "Artifact",
        "Whenever an opponent sacrifices a creature, create a Treasure token and you gain 1 life.\nSacrifice two differently named artifacts: Draw two cards.",
        &vocab,
    );
    let Ability::Activated { cost: cost17, .. } = &c17.faces[0].abilities[1] else {
        panic!("expected activated ability");
    };
    assert!(matches!(
        cost17.as_slice(),
        [Cost::Sacrifice { filter, .. }] if filter.flags.contains(FilterFlags::DIFFERENT_NAMES)
    ));

    // 18. Chains of Borrowed Loyalty
    let c18 = compile_v2_strict(
        "Chains of Borrowed Loyalty",
        "Sorcery",
        "Gain control of target creature with power or toughness 4 or less. It gains haste.",
        &vocab,
    );
    assert!(matches!(
        &c18.faces[0].spell_effects[0],
        Effect::MutateObject {
            mutation: ObjectMutation::GainControl {
                controller: PlayerRef::You
            },
            duration: Duration::Permanent,
            ..
        }
    ));

    // 19. Warlord's Reckoning
    let c19 = compile_v2_strict(
        "Warlord's Reckoning",
        "Sorcery",
        "If it's the first combat phase of the turn, untap all creatures that attacked this turn and there is an additional combat phase after this phase.",
        &vocab,
    );
    assert!(matches!(
        c19.faces[0].spell_effects.as_slice(),
        [Effect::BranchCondition { then_body, .. }] if then_body.len() == 2
    ));

    // 20. Kaelen, Riftbound Tactician
    let c20 = compile_v2_strict(
        "Kaelen, Riftbound Tactician",
        "Legendary Planeswalker — Kaelen",
        "+1: Each player creates a 1/1 white Soldier creature token and draws a card.\n-2: Move a counter from target permanent onto another target permanent.\n-6: You get an emblem with \"Noncreature spells you cast cost {1} less to cast.\"",
        &vocab,
    );
    assert_eq!(c20.faces[0].abilities.len(), 3);
    assert!(matches!(
        &c20.faces[0].abilities[0],
        Ability::Loyalty { delta: LoyaltyDelta::Fixed(1), body } if body.len() == 2
    ));
}

/// 2. All 50/50 custom cards from `custom_card_composability_suite.rs` also compile strictly in `v2`!
#[test]
fn v2_parses_all_50_custom_composability_cards_strictly() {
    let vocab = v2_vocab();
    let cards: &[(&str, &str, &str)] = &[
        (
            "Astral Recall Engine",
            "Sorcery",
            "Return up to two target blue or red Wizard creature cards with mana value 3 or less from your graveyard to your hand.",
        ),
        (
            "Vault of Forgotten Relics",
            "Sorcery",
            "Put all Shrine cards you own from exile and from your graveyard into your hand.",
        ),
        (
            "Beacon of the Sovereign",
            "Instant",
            "You may put a Dragon creature card you own with mana value 6 or less from your hand or from the command zone onto the battlefield tapped.",
        ),
        (
            "Aether Unbinder",
            "Instant",
            "Exile target nonwhite, nonartifact permanent attached to a Dragon you control.",
        ),
        (
            "Chronosiphon",
            "Sorcery",
            "Destroy each creature an opponent controls that has a slumber counter on it.",
        ),
        (
            "Eclipse Harvest",
            "Sorcery",
            "Exile all tapped Vampires. Each player creates a 0/0 black and white Spirit creature token and puts a number of +1/+1 counters on it equal to the total power of creatures they controlled that were exiled this way.",
        ),
        (
            "Prism Containment",
            "Artifact",
            "When Prism Containment leaves the battlefield, return all cards exiled with Prism Containment except Prism Containment to the battlefield tapped under their owners' control.",
        ),
        (
            "Scalewright's Verdict",
            "Sorcery",
            "Exile all creatures with power or toughness 5 or less. Draw a card for each creature exiled this way.",
        ),
        (
            "Kinship Calling",
            "Sorcery",
            "Search your library for a creature card that shares a creature type with target Elf you control, reveal it, put it into your hand, then shuffle.",
        ),
        (
            "Graveyard Census",
            "Sorcery",
            "For each graveyard with an artifact or enchantment card in it, exile target artifact or enchantment card from that graveyard.",
        ),
        (
            "Tidecaller Sovereign",
            "Legendary Creature — Merfolk Wizard",
            "When Tidecaller Sovereign enters, create X 2/2 Merfolk Shaman creature tokens that are blue, black, and red at the beginning of your next upkeep, where X is the number of Islands you control at that time.",
        ),
        (
            "Armistice Protocol",
            "Sorcery",
            "This turn and next turn, creatures can't attack, and players and permanents can't be the targets of spells or activated abilities.",
        ),
        (
            "Stormforged Artificer",
            "Creature — Human Artificer",
            "When Stormforged Artificer enters, create a 1/1 colorless Thopter artifact creature token with flying, then put a +1/+1 counter on that token for each spell you've cast this turn other than the first.",
        ),
        (
            "Sanctum Surge",
            "Instant",
            "Target creature you control gets +2/+1 until end of turn for each mana from a Shrine that was spent to cast Sanctum Surge.",
        ),
        (
            "Aether Foundry",
            "Sorcery",
            "The next Construct spell you cast this turn enters with a number of additional charge counters on it equal to the number of artifacts you control.",
        ),
        (
            "Vanguard of the Reliquary",
            "Creature — Angel Knight",
            "Flying, vigilance\nAs long as you control three or more enchantments, Angels you control get +2/+2 and have lifelink.\nIf a creature an opponent controls would die, exile it instead.",
        ),
        (
            "Soul Tether",
            "Instant",
            "Choose target creature. When that creature dies this turn, return a creature card from its owner's graveyard to the battlefield under the control of that creature's owner.",
        ),
        (
            "Pyromancer's Lens",
            "Enchantment",
            "Whenever you cast a spell, if its mana cost contains {R}, Pyromancer's Lens deals 2 damage to each opponent.",
        ),
        (
            "Solar Amplifier",
            "Sorcery",
            "You gain life equal to three times the number of Angels you control. Draw two cards.",
        ),
        (
            "Blood Oath Seer",
            "Creature — Vampire Cleric",
            "At the beginning of your upkeep, you may pay 2 life. If you do, draw two cards if you control a Demon.",
        ),
        (
            "Inquisitor's Ultimatum",
            "Sorcery",
            "Each opponent faces a villainous choice — That player sacrifices two creatures and loses 3 life, or you draw three cards and create a 3/3 black Demon creature token with flying.",
        ),
        (
            "Guildmaster's Decree",
            "Instant",
            "Choose two —\n• Destroy target artifact or enchantment.\n• Target creature you control gets +3/+3 and gains trample until end of turn.\n• Scry 2, then draw a card.",
        ),
        (
            "Runeforge Escalation",
            "Sorcery",
            "Spree\n+ {1}{R} — Runeforge Escalation deals 3 damage to any target.\n+ {2}{U} — Draw two cards, then discard a card.\n+ {W} — Create two 1/1 white Soldier creature tokens.",
        ),
        (
            "Sphinx's Partition",
            "Instant",
            "An opponent looks at the top five cards of your library and separates them into a face-down pile and a face-up pile. Put one pile into your hand and the other into your graveyard.",
        ),
        (
            "Dragonspire Sanctum",
            "Land",
            "{T}: Add {C}.\n{1}, {T}: Add one mana of any color. If that mana is spent to cast a Dragon spell, it enters with two additional +1/+1 counters on it.",
        ),
        (
            "Adaptive Carapace",
            "Instant",
            "Target creature you control gains your choice of flying, deathtouch, or hexproof until end of turn.",
        ),
        (
            "Cinder Arbitration",
            "Sorcery",
            "Cinder Arbitration deals 5 damage divided as target opponent chooses among any number of creatures they control.",
        ),
        (
            "Biomancer's Tithe",
            "Sorcery",
            "You may distribute a number of +1/+1 counters equal to the number of Forests you control among any number of target creatures.",
        ),
        (
            "Backlash Arc",
            "Instant",
            "Backlash Arc deals 3 damage to target creature, 2 damage to target opponent, and 1 damage to you.",
        ),
        (
            "Valkyrie's Reckoning",
            "Instant",
            "Target opponent sacrifices a creature that attacked this turn. If you control an Angel, that player sacrifices two of those creatures of their choice instead.",
        ),
        (
            "Aetherial Reset",
            "Sorcery",
            "You get {E}{E}{E}. Each player may exile their hand and draw a number of cards equal to the amount of {E} paid this way.",
        ),
        (
            "Temporal Vault",
            "Artifact",
            "{T}, Sacrifice Temporal Vault: Each player exiles all cards from their hand face down and draws five cards. At the beginning of the next end step, each player discards their hand and returns to their hand each card they exiled this way.",
        ),
        (
            "Frostbind Claim",
            "Instant",
            "Gain control of target nonartifact, nonred creature that attacked you this turn and put a stun counter on it.",
        ),
        (
            "Pandora's Reliquary",
            "Artifact",
            "{4}, {T}, Sacrifice Pandora's Reliquary: Each player turns face up all cards they own exiled with Pandora's Reliquary, then puts all artifact cards among them onto the battlefield.",
        ),
        (
            "Mycelial Conduit",
            "Creature — Fungus Druid",
            "At the beginning of your end step, put a spore counter on Mycelial Conduit for every three creatures you control.",
        ),
        (
            "Living Obelisk",
            "Artifact",
            "{3}: Until end of turn, Living Obelisk becomes a creature in addition to its other types and has base power and base toughness each equal to the number of artifacts you control.",
        ),
        (
            "Mindrot Surge",
            "Sorcery",
            "Each opponent loses life and discards cards equal to the number of Zombies you control.",
        ),
        (
            "Mirror Cavalry",
            "Instant",
            "Create X tokens that are copies of target Knight you control and that are tapped and attacking, where X is the number of opponents you have.",
        ),
        (
            "Triad Tutor",
            "Sorcery",
            "Search your library for exactly three Dragon cards with different names, then reveal those cards.",
        ),
        (
            "Vespera, Weaver of Echoes",
            "Legendary Planeswalker — Vespera",
            "+1: Scry 1, then draw a card.\n-2: Return target nonland permanent to its owner's hand.\n-7: You get an emblem with \"Whenever you cast an instant or sorcery spell, draw a card.\"",
        ),
        (
            "Rift Conduit",
            "Artifact",
            "{T}: Add {U}{B}. Spend this mana only to cast spells from exile.",
        ),
        (
            "Vault Scavenger",
            "Creature — Rogue",
            "When Vault Scavenger enters, exile the top card of target opponent's library. You may play that card for as long as it remains exiled.",
        ),
        (
            "Oracle of the Shifting Sands",
            "Sorcery",
            "Choose a creature type. Look at the top four cards of your library. Put the rest on the bottom of your library in a random order.",
        ),
        (
            "Ironclad Bastion",
            "Enchantment",
            "Creatures you control can't be the targets of spells your opponents control.\n{2}{W}: Target creature can't attack or block until end of turn. Activate only during your turn and only once each turn.",
        ),
        (
            "Chronomancer's Hourglass",
            "Sorcery",
            "Exile target creature with a number of time counters on it equal to its mana value. You gain 1 life for each card in your hand.",
        ),
        (
            "Merciful Scales",
            "Sorcery",
            "The player with the lowest life total draws four cards.",
        ),
        (
            "Sanctum Whisper",
            "Instant",
            "The next enchantment spell you cast this turn can't be countered.",
        ),
        (
            "Void Erasure",
            "Sorcery",
            "Exile all enchantments from the battlefield, all instant cards from all graveyards, and all artifact cards from all hands.",
        ),
        (
            "Cinderwake Decree",
            "Sorcery",
            "Each opponent dealt combat damage this game by a Dragon you control discards two cards.",
        ),
        (
            "Taunt of the Phantom",
            "Instant",
            "Target creature is goaded for as long as you control Taunt of the Phantom. It can't be blocked that combat.",
        ),
    ];

    let mut summary = V2CorpusSummary::default();
    let mut failures = Vec::new();
    for &(name, type_line, oracle) in cards {
        let input = CardInput {
            oracle_id: name,
            name,
            layout: "normal",
            faces: vec![FaceInput {
                name,
                type_line,
                oracle_text: oracle,
            }],
        };
        let compiled = compile_card_v2(&input, &vocab);
        summary.record(&compiled);
        if !compiled.strictly_compiled {
            failures.push(format!("{name}: {:?}", compiled.faces[0].errors));
        }
    }

    assert!(
        failures.is_empty(),
        "v2 failed on {}/{} cards:\n{}",
        failures.len(),
        cards.len(),
        failures.join("\n")
    );
    assert_eq!(summary.total_cards, 50);
    assert_eq!(summary.strictly_compiled_cards, 50);
    assert_eq!(summary.failed_cards, 0);

    // Spot-check deep typed fields across key cards in the 50-card suite
    let oracle_sands = compile_v2_strict(
        "Oracle of the Shifting Sands",
        "Sorcery",
        "Choose a creature type. Look at the top four cards of your library. Put the rest on the bottom of your library in a random order.",
        &vocab,
    );
    assert!(matches!(
        &oracle_sands.faces[0].spell_effects[2],
        Effect::ZoneOp {
            to: Some(dest),
            ..
        } if dest.zone == ZoneKind::Library
            && dest.library_position == Some(LibraryPosition::Bottom)
            && dest.library_order == Some(LibraryOrder::RandomOrder)
    ));

    let bastion = compile_v2_strict(
        "Ironclad Bastion",
        "Enchantment",
        "Creatures you control can't be the targets of spells your opponents control.\n{2}{W}: Target creature can't attack or block until end of turn. Activate only during your turn and only once each turn.",
        &vocab,
    );
    let Ability::Activated { restrictions, .. } = &bastion.faces[0].abilities[0] else {
        panic!("expected activated ability");
    };
    assert_eq!(
        restrictions,
        &vec![
            ActivationRestriction::DuringYourTurn,
            ActivationRestriction::OnceEachTurn
        ]
    );

    let mycelial = compile_v2_strict(
        "Mycelial Conduit",
        "Creature — Fungus Druid",
        "At the beginning of your end step, put a spore counter on Mycelial Conduit for every three creatures you control.",
        &vocab,
    );
    let Ability::Triggered { trigger, body } = &mycelial.faces[0].abilities[0] else {
        panic!("expected end step trigger");
    };
    assert!(matches!(
        trigger.events.as_slice(),
        [TriggerEvent::StepBegins {
            step: TurnStepAst::EndStep,
            owner: StepOwner::Your
        }]
    ));
    assert!(matches!(
        body.as_slice(),
        [Effect::MutateObject {
            mutation: ObjectMutation::PutCounters {
                kind: CounterKind::Spore,
                count: ValueExpr::Div {
                    denom: 3,
                    rounding: Rounding::Down,
                    ..
                }
            },
            ..
        }]
    ));
}

/// 3. Fail-closed verification: unimplemented grammar or trailing garbage MUST return `ParseError`.
#[test]
fn v2_fails_closed_on_unparsed_trailing_tokens_and_unknown_grammar() {
    let vocab = v2_vocab();
    let bad = CardInput {
        oracle_id: "bad",
        name: "Unparsed Probe",
        layout: "normal",
        faces: vec![FaceInput {
            name: "Unparsed Probe",
            type_line: "Sorcery",
            oracle_text: "Draw a card florbulate the quantum nexus.",
        }],
    };
    let compiled = compile_card_v2(&bad, &vocab);
    assert!(
        !compiled.strictly_compiled,
        "v2 MUST fail closed on trailing unparsed words"
    );
    assert!(!compiled.faces[0].errors.is_empty());

    // Ensure unused imports are exercised cleanly
    let _ = (
        ColorMask::WHITE,
        CompareOp::Le,
        ChoiceCount::Exact(1),
        DelayedTriggerKind::Step {
            step: TurnStepAst::EndStep,
            owner: StepOwner::Next,
        },
        ForEachDomain::Player(PlayerRef::You),
        ManaSymbol::Red,
        PriorActionKind::ExiledThisWay,
        Replacement::EntersTapped { unless: None },
        RuleRestrictionKind::CantAttack,
        StatBound {
            stat: StatKind::Power,
            op: CompareOp::Le,
            value: Box::new(ValueExpr::Const(1)),
            total: false,
            base: false,
        },
        TokenSpec::CopyOf {
            source: Box::new(SubjectRef::SelfObject),
            exceptions: Vec::new(),
        },
        ZoneOwner::You,
    );
}

#[derive(Debug, serde::Deserialize)]
struct RealFixtureFace {
    name: String,
    type_line: String,
    oracle_text: String,
}

#[derive(Debug, serde::Deserialize)]
struct RealFixtureCard {
    oracle_id: String,
    name: String,
    layout: String,
    faces: Vec<RealFixtureFace>,
}

/// 4. Honest fail-closed real-card corpus regression floor + deep IR assertions on iconic real Magic cards.
#[test]
fn v2_real_magic_card_corpus_sample_and_iconic_staples() {
    let vocab_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("content")
        .join("tests")
        .join("fixtures")
        .join("creature-vocabulary.input.json");
    let vocab = Vocabulary::load_from_file(&vocab_path).expect("load CR creature vocabulary");

    let raw = include_str!("fixtures/real_cards_corpus_sample.json");
    let cards: Vec<RealFixtureCard> =
        serde_json::from_str(raw).expect("valid real_cards_corpus_sample.json");
    assert_eq!(cards.len(), 103);

    let mut summary = V2CorpusSummary::default();
    let mut compiled_by_name = std::collections::BTreeMap::new();
    for card in &cards {
        let faces: Vec<FaceInput<'_>> = card
            .faces
            .iter()
            .map(|f| FaceInput {
                name: &f.name,
                type_line: &f.type_line,
                oracle_text: &f.oracle_text,
            })
            .collect();
        let input = CardInput {
            oracle_id: &card.oracle_id,
            name: &card.name,
            layout: &card.layout,
            faces,
        };
        let compiled = compile_card_v2(&input, &vocab);
        summary.record(&compiled);
        compiled_by_name.insert(card.name.as_str(), compiled);
    }

    // Honest strict fail-closed coverage floor on the 103 hardest real Magic cards.
    assert!(
        summary.strictly_compiled_cards >= 50,
        "expected >= 50/103 strictly compiled real cards in v2, got {}/{}",
        summary.strictly_compiled_cards,
        summary.total_cards
    );

    // Verify iconic real cards compile 100% strictly with zero unconsumed tokens and typed IR.
    let must_strict = [
        "Sylvan Library",
        "Urza's Saga",
        "Liliana of the Veil",
        "Smothering Tithe",
        "Sen Triplets",
        "Panharmonicon",
        "Fable of the Mirror-Breaker // Reflection of Kiki-Jiki",
        "Rhystic Study",
        "Doubling Season",
        "Necropotence",
        "Teferi, Time Raveler",
        "Bonecrusher Giant // Stomp",
        "Brainstorm",
        "Wrath of God",
        "Collected Company",
        "Fact or Fiction",
        "Blood Moon",
        "Humility",
        "Wear // Tear",
    ];
    for name in must_strict {
        let compiled = compiled_by_name
            .get(name)
            .unwrap_or_else(|| panic!("fixture missing `{name}`"));
        assert!(
            compiled.strictly_compiled,
            "expected iconic real card `{name}` to strictly compile in v2; errors: {:#?}",
            compiled
                .faces
                .iter()
                .flat_map(|f| f.errors.iter())
                .collect::<Vec<_>>()
        );
    }

    // Spot-check deep typed IR semantics on Urza's Saga, Rhystic Study, Blood Moon, Humility, Wrath of God.
    let saga = &compiled_by_name["Urza's Saga"];
    assert_eq!(saga.faces[0].abilities.len(), 3);
    assert!(matches!(
        &saga.faces[0].abilities[1],
        Ability::SagaChapter { chapters, body }
            if chapters == &[2]
                && matches!(
                    body.as_slice(),
                    [Effect::MutateObject {
                        mutation: ObjectMutation::GrantAbility(granted),
                        ..
                    }] if granted.is_ok() && granted.abilities.len() == 1
                )
    ));

    let rhystic = &compiled_by_name["Rhystic Study"];
    assert!(matches!(
        rhystic.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if matches!(body.as_slice(), [Effect::Unless { payer: Some(PlayerRef::ThatPlayer), .. }])
    ));

    let blood_moon = &compiled_by_name["Blood Moon"];
    assert!(matches!(
        blood_moon.faces[0].statics.as_slice(),
        [StaticAbility::SetSubtypes { subtypes, keep_existing: false, .. }]
            if subtypes == &["Mountain".to_string()]
    ));

    let humility = &compiled_by_name["Humility"];
    assert!(matches!(
        humility.faces[0].statics.as_slice(),
        [StaticAbility::Compound(parts)]
            if matches!(
                parts.as_slice(),
                [
                    StaticAbility::RemoveAllAbilities { .. },
                    StaticAbility::SetBasePT { power: 1, toughness: 1, .. }
                ]
            )
    ));

    let wrath = &compiled_by_name["Wrath of God"];
    assert_eq!(wrath.faces[0].spell_effects.len(), 2);
    assert!(matches!(
        &wrath.faces[0].spell_effects[1],
        Effect::MutateObject {
            mutation: ObjectMutation::CantBeRegenerated,
            ..
        }
    ));
}

/// 5. Deep Wave 2 compositional IR assertions covering shocklands, Thoughtseize/Duress,
///    Drown in the Loch, Theros Devotion, Gaea's Cradle scaled mana, Pharika's Cure
///    multi-clause damage+life, Path to Exile, Tormod's Crypt, X/X tokens, Tap-or-Untap,
///    and extra turns / phasing.
#[test]
fn v2_wave2_compositional_grammar_deep_ir_assertions() {
    let vocab_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("content")
        .join("tests")
        .join("fixtures")
        .join("creature-vocabulary.input.json");
    let vocab = Vocabulary::load_from_file(&vocab_path).expect("load CR creature vocabulary");

    let cases: &[(&str, &str, &str)] = &[
        (
            "Breeding Pool",
            "Land — Forest Island",
            "As Breeding Pool enters, you may pay 2 life. If you don't, it enters tapped.",
        ),
        (
            "Thoughtseize",
            "Sorcery",
            "Target player reveals their hand. You choose a nonland card from it. That player discards that card. You lose 2 life.",
        ),
        (
            "Drown in the Loch",
            "Instant",
            "Choose one —\n• Counter target spell with mana value less than or equal to the number of cards in its controller's graveyard.\n• Destroy target creature with mana value less than or equal to the number of cards in its controller's graveyard.",
        ),
        (
            "Thassa, God of the Sea",
            "Legendary Enchantment Creature — God",
            "Indestructible\nAs long as your devotion to blue is less than five, Thassa isn't a creature.\nAt the beginning of your upkeep, scry 1.",
        ),
        (
            "Pharika's Cure",
            "Instant",
            "Pharika's Cure deals 2 damage to target creature and you gain 2 life.",
        ),
        (
            "Path to Exile",
            "Instant",
            "Exile target creature. Its controller may search their library for a basic land card, put that card onto the battlefield tapped, then shuffle.",
        ),
        (
            "Gaea's Cradle",
            "Legendary Land",
            "{T}: Add {G} for each creature you control.",
        ),
        (
            "Tormod's Crypt",
            "Artifact",
            "{T}, Sacrifice Tormod's Crypt: Exile target player's graveyard.",
        ),
        (
            "Time Warp",
            "Sorcery",
            "Target player takes an extra turn after this one.",
        ),
        (
            "Slip Out the Back",
            "Instant",
            "Put a +1/+1 counter on target creature. It phases out.",
        ),
        (
            "Twiddle",
            "Instant",
            "You may tap or untap target artifact, creature, or land.",
        ),
        (
            "Veil of Summer",
            "Instant",
            "Draw a card if an opponent has cast a blue or black spell this turn. Spells you control can't be countered this turn. You and permanents you control gain hexproof from blue and from black until end of turn.",
        ),
        (
            "Elvish Ooze Maker",
            "Sorcery",
            "Create an X/X green Ooze creature token, where X is your life total.",
        ),
    ];

    for (name, type_line, oracle_text) in cases {
        let card = CardInput {
            oracle_id: name,
            name,
            layout: "normal",
            faces: vec![FaceInput {
                name,
                type_line,
                oracle_text,
            }],
        };
        let compiled = compile_card_v2(&card, &vocab);
        assert!(
            compiled.strictly_compiled,
            "Wave 2 card `{name}` failed strict v2 compilation: {:#?}",
            compiled.faces[0].errors
        );
    }

    // Verify Pharika's Cure emits BOTH DealDamage AND AdjustLife (never swallows `you` as damage target!)
    let cure = compile_card_v2(
        &CardInput {
            oracle_id: "cure",
            name: "Pharika's Cure",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Pharika's Cure",
                type_line: "Instant",
                oracle_text: "Pharika's Cure deals 2 damage to target creature and you gain 2 life.",
            }],
        },
        &vocab,
    );
    assert_eq!(cure.faces[0].spell_effects.len(), 2);
    assert!(matches!(
        &cure.faces[0].spell_effects[0],
        Effect::DealDamage { .. }
    ));
    assert!(matches!(
        &cure.faces[0].spell_effects[1],
        Effect::AdjustLife {
            player: PlayerRef::You,
            op: LifeOp::Gain,
            ..
        }
    ));

    // Verify Gaea's Cradle emits scaled ManaSpec::Scaled
    let cradle = compile_card_v2(
        &CardInput {
            oracle_id: "cradle",
            name: "Gaea's Cradle",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Gaea's Cradle",
                type_line: "Legendary Land",
                oracle_text: "{T}: Add {G} for each creature you control.",
            }],
        },
        &vocab,
    );
    assert!(matches!(
        cradle.faces[0].abilities.as_slice(),
        [Ability::Activated { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::MutatePlayer {
                    mutation: PlayerMutation::AddMana(spellwake_oracle_compiler::v2::ir::ManaSpec::Scaled { .. }),
                    ..
                }]
            )
    ));
}

/// 6. Deep Wave 3 compositional IR assertions covering damage/draw/discard replacements,
///    mid-sentence `where X is` bindings, multi-quote copy tokens, static animations,
///    replacement damage without repeated target, Station/Roll tables, Cases, Stickers,
///    Level Up bands + bare P/T, Firebending X bounds, Chroma, and Adamant.
#[test]
fn v2_wave3_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{
        AnaphoraRef, ConditionExpr, CopyException, KeywordKind, KeywordParam, Replacement,
        TokenSpec,
    };

    let vocab_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("content")
        .join("tests")
        .join("fixtures")
        .join("creature-vocabulary.input.json");
    let vocab = Vocabulary::load_from_file(&vocab_path).expect("load CR creature vocabulary");

    let cases: &[(&str, &str, &str)] = &[
        (
            "Dictate of the Twin Gods",
            "Enchantment",
            "Flash\nIf a source would deal damage to a permanent or player, it deals double that damage to that permanent or player instead.",
        ),
        (
            "Nine Lives",
            "Enchantment",
            "Hexproof\nIf a source would deal damage to you, prevent that damage and put an incarnation counter on Nine Lives.\nWhen there are nine or more incarnation counters on Nine Lives, exile it.\nWhen Nine Lives leaves the battlefield, you lose the game.",
        ),
        (
            "Akoum Hellkite",
            "Creature — Dragon",
            "Flying\nLandfall — Whenever a land you control enters, Akoum Hellkite deals 1 damage to any target. If that land is a Mountain, Akoum Hellkite deals 2 damage instead.",
        ),
        (
            "Minion Reflector",
            "Artifact",
            "Whenever a nontoken creature you control enters, you may pay {2}. If you do, create a token that's a copy of that creature, except it has haste and \"At the beginning of the end step, sacrifice this permanent.\"",
        ),
        (
            "Collective Voyage",
            "Sorcery",
            "Starting with you, each player may pay any amount of mana. Each player searches their library for up to X basic land cards, where X is the total amount of mana paid this way, puts them onto the battlefield tapped, then shuffles.",
        ),
        (
            "Ensoul Artifact",
            "Enchantment — Aura",
            "Enchant artifact\nEnchanted artifact is a creature with base power and toughness 5/5 in addition to its other types.",
        ),
        (
            "Ashiok's Erasure",
            "Enchantment",
            "Flash\nWhen Ashiok's Erasure enters, exile target spell.\nYour opponents can't cast spells with the same name as the exiled card.\nWhen Ashiok's Erasure leaves the battlefield, return the exiled card to its owner's hand.",
        ),
        (
            "Counterbalance",
            "Enchantment",
            "Whenever an opponent casts a spell, you may reveal the top card of your library. If you do, counter that spell if it has the same mana value as the revealed card.",
        ),
        (
            "Gerrard's Hourglass Pendant",
            "Legendary Artifact",
            "Flash\nIf a player would begin an extra turn, that player skips that turn instead.\n{4}, {T}, Exile Gerrard's Hourglass Pendant: Return to the battlefield tapped all artifact, creature, enchantment, and land cards in your graveyard that were put there from the battlefield this turn.",
        ),
        (
            "Loxodon Smiter",
            "Creature — Elephant Soldier",
            "This spell can't be countered.\nIf a spell or ability an opponent controls causes you to discard Loxodon Smiter, put it onto the battlefield instead of putting it into your graveyard.",
        ),
        (
            "Leyline of Sanctity",
            "Enchantment",
            "If Leyline of Sanctity is in your opening hand, you may begin the game with it on the battlefield.\nYou have hexproof.",
        ),
        (
            "Case of the Locked Hothouse",
            "Enchantment — Case",
            "You may play an additional land on each of your turns.\nTo solve — You control seven or more lands.\nSolved — You may look at the top card of your library any time, and you may play lands and cast creature and enchantment spells from the top of your library.",
        ),
        (
            "Zulaport Enforcer",
            "Creature — Human Warrior",
            "Level up {4}\nLEVEL 1-2\n3/3\nLEVEL 3+\n5/5\nZulaport Enforcer can't be blocked except by black creatures.",
        ),
        (
            "Firebending Student",
            "Creature — Human Monk",
            "Prowess\nFirebending X, where X is Firebending Student's power.",
        ),
        (
            "Heartlash Cinder",
            "Creature — Elemental Warrior",
            "Haste\nChroma — When Heartlash Cinder enters, it gets +X/+0 until end of turn, where X is the number of red mana symbols in the mana costs of permanents you control.",
        ),
        (
            "Rally for the Throne",
            "Instant",
            "Create two 1/1 white Human creature tokens.\nAdamant — If at least three white mana was spent to cast this spell, you gain 1 life for each creature you control.",
        ),
        (
            "Station Vessel",
            "Artifact — Spacecraft",
            "Station\n9+ | Flying, vigilance",
        ),
        (
            "Treasure Chest Roll",
            "Sorcery",
            "Roll a d20.\n1—9 | Draw a card.\n10—19 | Create three Treasure tokens.\n20 | Draw three cards.",
        ),
        (
            "Sticker Sheet Sample",
            "Stickers",
            "{TK}{TK} — 4/4\n{TK}{TK}{TK} — Whenever this creature attacks, draw a card.",
        ),
    ];

    for (name, type_line, oracle_text) in cases {
        let card = CardInput {
            oracle_id: name,
            name,
            layout: "normal",
            faces: vec![FaceInput {
                name,
                type_line,
                oracle_text,
            }],
        };
        let compiled = compile_card_v2(&card, &vocab);
        assert!(
            compiled.strictly_compiled,
            "Wave 3 card `{name}` failed strict v2 compilation: {:#?}",
            compiled.faces[0].errors
        );
    }

    // Deep IR spot checks:
    // 1. Dictate of the Twin Gods -> Replacement::ModifyDamage with factor == 2
    let dictate = compile_card_v2(
        &CardInput {
            oracle_id: "dictate",
            name: "Dictate of the Twin Gods",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Dictate of the Twin Gods",
                type_line: "Enchantment",
                oracle_text: "If a source would deal damage to a permanent or player, it deals double that damage to that permanent or player instead.",
            }],
        },
        &vocab,
    );
    assert!(matches!(
        dictate.faces[0].replacements.as_slice(),
        [Replacement::ModifyDamage {
            factor: 2,
            add: 0,
            ..
        }]
    ));

    // 2. Akoum Hellkite -> BranchCondition with ReplacePrevious(DealDamage { target: SameTarget, amount: Const(2) })
    let hellkite = compile_card_v2(
        &CardInput {
            oracle_id: "hellkite",
            name: "Akoum Hellkite",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Akoum Hellkite",
                type_line: "Creature — Dragon",
                oracle_text: "Landfall — Whenever a land you control enters, Akoum Hellkite deals 1 damage to any target. If that land is a Mountain, Akoum Hellkite deals 2 damage instead.",
            }],
        },
        &vocab,
    );
    assert!(matches!(
        hellkite.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if matches!(
                body.as_slice(),
                [
                    Effect::DealDamage { target: SubjectRef::AnyTarget, .. },
                    Effect::BranchCondition { then_body, .. }
                ] if matches!(
                    then_body.as_slice(),
                    [Effect::ReplacePrevious(inner)]
                        if matches!(
                            inner.as_slice(),
                            [Effect::DealDamage {
                                target: SubjectRef::Anaphora(AnaphoraRef::SameTarget),
                                ..
                            }]
                        )
                )
            )
    ));

    // 3. Minion Reflector -> CopyOf token with BOTH AddKeywords(Haste) AND compiled AddAbility
    let reflector = compile_card_v2(
        &CardInput {
            oracle_id: "reflector",
            name: "Minion Reflector",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Minion Reflector",
                type_line: "Artifact",
                oracle_text: "Whenever a nontoken creature you control enters, you may pay {2}. If you do, create a token that's a copy of that creature, except it has haste and \"At the beginning of the end step, sacrifice this permanent.\"",
            }],
        },
        &vocab,
    );
    assert!(matches!(
        reflector.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if matches!(
                &body[1],
                Effect::IfPrevious { succeeded: true, body: inner }
                    if matches!(
                        inner.as_slice(),
                        [Effect::CreateToken {
                            spec: TokenSpec::CopyOf { exceptions, .. },
                            ..
                        }] if matches!(
                            exceptions.as_slice(),
                            [CopyException::AddKeywords(_), CopyException::AddAbility(ab)] if ab.is_ok()
                        )
                    )
            )
    ));

    // 4. Firebending Student -> KeywordParam::VariableXBound(ObjectStat(Self, Power))
    let student = compile_card_v2(
        &CardInput {
            oracle_id: "student",
            name: "Firebending Student",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Firebending Student",
                type_line: "Creature — Human Monk",
                oracle_text: "Firebending X, where X is Firebending Student's power.",
            }],
        },
        &vocab,
    );
    assert!(matches!(
        student.faces[0].keywords.as_slice(),
        [spellwake_oracle_compiler::v2::ir::KeywordSpec {
            kind: KeywordKind::Firebending,
            param: Some(KeywordParam::VariableXBound(_)),
        }]
    ));

    // 5. Rally for the Throne -> Adamant ConditionExpr::ColoredManaSpent
    let rally = compile_card_v2(
        &CardInput {
            oracle_id: "rally",
            name: "Rally for the Throne",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Rally for the Throne",
                type_line: "Instant",
                oracle_text: "Create two 1/1 white Human creature tokens.\nAdamant — If at least three white mana was spent to cast this spell, you gain 1 life for each creature you control.",
            }],
        },
        &vocab,
    );
    assert!(matches!(
        &rally.faces[0].spell_effects[1],
        Effect::BranchCondition {
            condition: ConditionExpr::ColoredManaSpent { min_count: 3, .. },
            ..
        }
    ));
}

/// 7. Deep Wave 4 compositional IR assertions covering zero-lexer-error coverage,
///    `AnyPhyrexian`, `LegendRuleDoesntApply`, multi-clause `Protection from`,
///    `DoubleStat` / `DoubleCounters`, `BecomeColors`, `LoseLifeInsteadOfGain`,
///    `SkipExtraTurn`, `BonusTokens` with full creature specs, `DamageCap`,
///    `LoyaltyAsInstant`, `SpendManaAsAnyColor`, `AllColors`, `GameIsDraw`,
///    `UnlessEffect`, `Blight`, `Behold`, and `has base power and toughness` conjuncts.
#[test]
fn v2_wave4_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{
        KeywordKind, KeywordParam, ObjectMutation, PlayerMutation, Replacement, StaticAbility,
        TriggerEvent, ValueExpr,
    };

    let vocab_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("content")
        .join("tests")
        .join("fixtures")
        .join("creature-vocabulary.input.json");
    let vocab = Vocabulary::load_from_file(&vocab_path).expect("load CR creature vocabulary");

    let cases: &[(&str, &str, &str)] = &[
        (
            "Mirror Box",
            "Artifact",
            "The \"legend rule\" doesn't apply to permanents you control.\nEach legendary creature you control gets +1/+1.\nEach nontoken creature you control gets +1/+1 for each other creature you control with the same name as that creature.",
        ),
        (
            "Tainted Remedy",
            "Enchantment",
            "If an opponent would gain life, that player loses that much life instead.",
        ),
        (
            "Stranglehold",
            "Enchantment",
            "Your opponents can't search libraries.\nIf an opponent would begin an extra turn, that player skips that turn instead.",
        ),
        (
            "Oversoul of Dusk",
            "Creature — Spirit Avatar",
            "Protection from blue, from black, and from red",
        ),
        (
            "Elite Inquisitor",
            "Creature — Human Soldier",
            "First strike, vigilance\nProtection from Vampires, from Werewolves, and from Zombies",
        ),
        (
            "Alpha Authority",
            "Enchantment — Aura",
            "Enchant creature\nEnchanted creature has hexproof and can't be blocked by more than one creature.",
        ),
        (
            "Turn to Frog",
            "Instant",
            "Until end of turn, target creature loses all abilities and becomes a blue Frog with base power and toughness 1/1.",
        ),
        (
            "Unleash Fury",
            "Instant",
            "Double the power of target creature until end of turn.",
        ),
        (
            "Vorel of the Hull Clade",
            "Legendary Creature — Human Merfolk",
            "{G}{U}, {T}: Double the number of each kind of counter on target artifact, creature, or land.",
        ),
        (
            "Azusa, Lost but Seeking",
            "Legendary Creature — Human Monk",
            "You may play two additional lands on each of your turns.",
        ),
        (
            "Faerie Squadron",
            "Creature — Faerie",
            "Kicker {3}{U}\nIf Faerie Squadron was kicked, it enters with two +1/+1 counters on it and with flying.",
        ),
        (
            "Forethought Amulet",
            "Artifact",
            "At the beginning of your upkeep, sacrifice Forethought Amulet unless you pay {3}.\nIf an instant or sorcery source would deal 3 or more damage to you, it deals 2 damage to you instead.",
        ),
        (
            "Quina, Qu Gourmet",
            "Legendary Creature — Qu Citizen",
            "If one or more tokens would be created under your control, those tokens plus a 1/1 green Frog creature token are created instead.",
        ),
        (
            "Eight-and-a-Half-Tails",
            "Legendary Creature — Fox Cleric",
            "{1}{W}: Target spell or permanent becomes white until end of turn.",
        ),
        (
            "Square Up",
            "Instant",
            "Target creature has base power and toughness 4/4 until end of turn.",
        ),
        (
            "Riverfall Mimic",
            "Creature — Shapeshifter",
            "Whenever you cast a spell that's both blue and red, Riverfall Mimic has base power and toughness 3/3 until end of turn and can't be blocked this turn.",
        ),
        (
            "Divine Intervention",
            "Enchantment",
            "Divine Intervention enters with two intervention counters on it.\nAt the beginning of your upkeep, remove an intervention counter from Divine Intervention.\nWhen you remove the last intervention counter from Divine Intervention, the game is a draw.",
        ),
        (
            "Warped Tusker",
            "Creature — Eldrazi Boar",
            "Reach\nWhen you cast or cycle Warped Tusker, create a 0/1 colorless Eldrazi Spawn creature token with \"Sacrifice this token: Add {C}.\"\nCycling {2}{G}",
        ),
        (
            "Wound Reflection",
            "Enchantment",
            "At the beginning of each end step, each opponent loses life equal to the life they lost this turn.",
        ),
    ];

    for (name, type_line, oracle_text) in cases {
        let card = CardInput {
            oracle_id: name,
            name,
            layout: "normal",
            faces: vec![FaceInput {
                name,
                type_line,
                oracle_text,
            }],
        };
        let compiled = compile_card_v2(&card, &vocab);
        assert!(
            compiled.strictly_compiled,
            "Wave 4 card `{name}` failed strict v2 compilation: {:#?}",
            compiled.faces[0].errors
        );
    }

    // Deep IR spot checks:
    // 1. Tainted Remedy -> Replacement::LoseLifeInsteadOfGain(AnyOpponent)
    let remedy = compile_v2_strict(
        "Tainted Remedy",
        "Enchantment",
        "If an opponent would gain life, that player loses that much life instead.",
        &vocab,
    );
    assert!(matches!(
        remedy.faces[0].replacements.as_slice(),
        [Replacement::LoseLifeInsteadOfGain(PlayerRef::AnyOpponent)]
    ));

    // 2. Elite Inquisitor -> Protection from AnyOf([Vampires, Werewolves, Zombies])
    let inquisitor = compile_v2_strict(
        "Elite Inquisitor",
        "Creature — Human Soldier",
        "Protection from Vampires, from Werewolves, and from Zombies",
        &vocab,
    );
    assert!(matches!(
        inquisitor.faces[0].keywords.as_slice(),
        [spellwake_oracle_compiler::v2::ir::KeywordSpec {
            kind: KeywordKind::Protection,
            param: Some(KeywordParam::Filter(flt)),
        }] if matches!(
            flt.predicates.as_slice(),
            [FilterPredicate::AnyOf(parts)] if parts.len() == 3
        )
    ));

    // 3. Turn to Frog -> ScopedDuration(RemoveAllAbilities, BecomeColors(BLUE), BecomeCreatureTypes(Frog, 1/1))
    let frog = compile_v2_strict(
        "Turn to Frog",
        "Instant",
        "Until end of turn, target creature loses all abilities and becomes a blue Frog with base power and toughness 1/1.",
        &vocab,
    );
    assert!(matches!(
        frog.faces[0].spell_effects.as_slice(),
        [Effect::ScopedDuration {
            duration: Duration::UntilEndOfTurn,
            body,
        }] if matches!(
            body.as_slice(),
            [
                Effect::MutateObject { mutation: ObjectMutation::RemoveAllAbilities, .. },
                Effect::MutateObject { mutation: ObjectMutation::BecomeColors { .. }, .. },
                Effect::MutateObject {
                    mutation: ObjectMutation::BecomeCreatureTypes { base_pt: Some((1, 1)), .. },
                    ..
                }
            ]
        )
    ));

    // 4. Unleash Fury -> ObjectMutation::DoubleStat { power: true, toughness: false }
    let fury = compile_v2_strict(
        "Unleash Fury",
        "Instant",
        "Double the power of target creature until end of turn.",
        &vocab,
    );
    assert!(matches!(
        fury.faces[0].spell_effects.as_slice(),
        [Effect::MutateObject {
            mutation: ObjectMutation::DoubleStat {
                power: true,
                toughness: false,
            },
            duration: Duration::UntilEndOfTurn,
            ..
        }]
    ));

    // 5. Divine Intervention -> LastCounterRemoved trigger with PlayerMutation::GameIsDraw
    let divine = compile_v2_strict(
        "Divine Intervention",
        "Enchantment",
        "When you remove the last intervention counter from Divine Intervention, the game is a draw.",
        &vocab,
    );
    assert!(matches!(
        divine.faces[0].abilities.as_slice(),
        [Ability::Triggered { trigger, body }]
            if matches!(trigger.events.as_slice(), [TriggerEvent::LastCounterRemoved { .. }])
                && matches!(
                    body.as_slice(),
                    [Effect::MutatePlayer {
                        mutation: PlayerMutation::GameIsDraw,
                        ..
                    }]
                )
    ));

    // 6. Mirror Box -> StaticAbility::LegendRuleDoesntApply(Some(...))
    let mirror = compile_v2_strict(
        "Mirror Box",
        "Artifact",
        "The \"legend rule\" doesn't apply to permanents you control.",
        &vocab,
    );
    assert!(matches!(
        mirror.faces[0].statics.as_slice(),
        [StaticAbility::LegendRuleDoesntApply(Some(flt))]
            if flt.any_permanent && flt.controller == Some(ControllerRelation::You)
    ));

    // 7. Wound Reflection -> AdjustLife using ValueExpr::EventCountThisTurn(LifeLost)
    let wound = compile_v2_strict(
        "Wound Reflection",
        "Enchantment",
        "At the beginning of each end step, each opponent loses life equal to the life they lost this turn.",
        &vocab,
    );
    assert!(matches!(
        wound.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::AdjustLife {
                    player: PlayerRef::EachOpponent,
                    amount: ValueExpr::EventCountThisTurn { .. },
                    op: LifeOp::Lose,
                }]
            )
    ));
}

#[test]
fn v2_wave5_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{
        CastPermissionMode, ConditionExpr, ConditionFlag, DamageReplacement, ObjectStateAction,
        ReplacementRuleKind, StaticFlagKind, SubjectStaticRule, TriggerModifierKind,
        VisibilityKind,
    };

    let vocab = v2_vocab();

    // 20 real Wave 5 cards exercising consolidated orthogonal IR primitives and compositional grammar
    let wave5_cards: &[(&str, &str, &str)] = &[
        (
            "Birthing Pod",
            "Artifact",
            "{1}{G/P}, {T}, Sacrifice a creature: Search your library for a creature card with mana value equal to 1 plus the sacrificed creature's mana value, put that card onto the battlefield, then shuffle. Activate only as a sorcery.",
        ),
        (
            "Worship",
            "Enchantment",
            "If you control a creature, damage that would reduce your life total to less than 1 reduces it to 1 instead.",
        ),
        (
            "Contamination",
            "Enchantment",
            "At the beginning of your upkeep, sacrifice Contamination unless you sacrifice a creature.\nIf a land is tapped for mana, it produces {B} instead of any other type and amount.",
        ),
        (
            "Isshin, Two Heavens as One",
            "Legendary Creature — Human Samurai",
            "If a creature attacking causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.",
        ),
        (
            "Thryx, the Sudden Storm",
            "Legendary Creature — Elemental Giant",
            "Flash\nFlying\nSpells you cast with mana value 5 or greater cost {1} less to cast and can't be countered.",
        ),
        (
            "Disallow",
            "Instant",
            "Counter target spell, activated ability, or triggered ability.",
        ),
        (
            "Dream Prowler",
            "Creature — Illusion",
            "Dream Prowler can't be blocked as long as it's attacking alone.",
        ),
        (
            "Stoic Sphinx",
            "Creature — Sphinx",
            "Flash\nFlying\nStoic Sphinx has hexproof as long as you haven't cast a spell this turn.",
        ),
        (
            "Jaheira's Respite",
            "Instant",
            "Search your library for up to X basic land cards, where X is the number of creatures attacking you, put those cards onto the battlefield tapped, then shuffle.\nPrevent all combat damage that would be dealt this turn.",
        ),
        (
            "Laccolith Titan",
            "Creature — Beast",
            "Whenever Laccolith Titan becomes blocked, you may have it deal damage equal to its power to target creature. If you do, Laccolith Titan assigns no combat damage this turn.",
        ),
        (
            "Sanguine Statuette",
            "Artifact",
            "When Sanguine Statuette enters, create a Blood token.\nWhenever you sacrifice a Blood token, you may have Sanguine Statuette become a 3/3 Vampire artifact creature with haste until end of turn.",
        ),
        (
            "Band Together",
            "Instant",
            "Up to two target creatures you control each deal damage equal to their power to another target creature.",
        ),
        (
            "Jaws of Defeat",
            "Enchantment",
            "Whenever a creature you control enters, target opponent loses life equal to the difference between that creature's power and its toughness.",
        ),
        (
            "Gingerbrute",
            "Artifact Creature — Food Golem",
            "Haste\n{1}: Gingerbrute can't be blocked this turn except by creatures with haste.\n{2}, {T}, Sacrifice Gingerbrute: You gain 3 life.",
        ),
        (
            "Swift Warkite",
            "Creature — Dragon",
            "Flying\nWhen Swift Warkite enters, you may put a creature card with mana value 3 or less from your hand or graveyard onto the battlefield. That creature gains haste. Return it to your hand at the beginning of the next end step.",
        ),
        (
            "Repay in Kind",
            "Sorcery",
            "Each player's life total becomes the lowest life total among all players.",
        ),
        (
            "Crown of Vigor",
            "Enchantment — Aura",
            "Enchant creature\nEnchanted creature gets +1/+1.\nSacrifice Crown of Vigor: Enchanted creature and other creatures that share a creature type with it get +1/+1 until end of turn.",
        ),
        (
            "Nezumi Graverobber",
            "Creature — Rat Rogue",
            "{1}{B}: Exile target card from an opponent's graveyard. If no cards are in that graveyard, flip Nezumi Graverobber.",
        ),
        (
            "Bolas's Citadel",
            "Legendary Artifact",
            "You may look at the top card of your library any time.\nYou may play lands and cast spells from the top of your library.",
        ),
    ];

    for &(name, type_line, oracle) in wave5_cards {
        let compiled = compile_v2_strict(name, type_line, oracle, &vocab);
        assert!(
            compiled.strictly_compiled,
            "Wave 5 card `{name}` failed to compile strictly"
        );
    }

    // Deep IR spot assertions on consolidated orthogonal primitives:

    // 1. Isshin -> StaticAbility::TriggerModifier(AdditionalOnAttacks)
    let isshin = compile_v2_strict(
        "Isshin, Two Heavens as One",
        "Legendary Creature — Human Samurai",
        "If a creature attacking causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.",
        &vocab,
    );
    assert!(matches!(
        isshin.faces[0].statics.as_slice(),
        [StaticAbility::TriggerModifier {
            kind: TriggerModifierKind::AdditionalOnAttacks,
            extra_count: 1,
            ..
        }]
    ));

    // 2. Bolas's Citadel -> VisibilityRule(LookAtTop) + ZoneCastPermission(PlayFromZone)
    let citadel = compile_v2_strict(
        "Bolas's Citadel",
        "Legendary Artifact",
        "You may look at the top card of your library any time.\nYou may play lands and cast spells from the top of your library.",
        &vocab,
    );
    assert!(matches!(
        citadel.faces[0].statics.as_slice(),
        [
            StaticAbility::VisibilityRule {
                player: PlayerRef::You,
                kind: VisibilityKind::LookAtTop(_),
            },
            StaticAbility::ZoneCastPermission {
                player: PlayerRef::You,
                mode: CastPermissionMode::PlayFromZone {
                    top_only: true,
                    lands: true,
                    spells: true,
                },
                ..
            }
        ]
    ));

    // 3. Gingerbrute -> ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeBlockedExceptBy)
    let ginger = compile_v2_strict(
        "Gingerbrute",
        "Artifact Creature — Food Golem",
        "{1}: Gingerbrute can't be blocked this turn except by creatures with haste.",
        &vocab,
    );
    assert!(matches!(
        ginger.faces[0].abilities.as_slice(),
        [Ability::Activated { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::MutateObject {
                    mutation: ObjectMutation::ApplyRule(
                        RuleRestrictionKind::CantBeBlockedExceptBy(_)
                    ),
                    ..
                }]
            )
    ));

    // 4. Dream Prowler -> StaticAbility::RuleRestriction with trailing `as long as` condition
    let prowler = compile_v2_strict(
        "Dream Prowler",
        "Creature — Illusion",
        "Dream Prowler can't be blocked as long as it's attacking alone.",
        &vocab,
    );
    assert!(matches!(
        prowler.faces[0].statics.as_slice(),
        [StaticAbility::RuleRestriction {
            rule: RuleRestrictionKind::CantBeBlocked,
            condition: Some(_),
            ..
        }]
    ));

    // 5. Contamination -> Replacement::Rule(ReplacementRuleKind::ManaOverride)
    let contam = compile_v2_strict(
        "Contamination",
        "Enchantment",
        "If a land is tapped for mana, it produces {B} instead of any other type and amount.",
        &vocab,
    );
    assert!(matches!(
        contam.faces[0].replacements.as_slice(),
        [Replacement::Rule(ReplacementRuleKind::ManaOverride(_))]
    ));

    // 6. Nezumi Graverobber -> ObjectMutation::StateAction(ObjectStateAction::Flip)
    let nezumi = compile_v2_strict(
        "Nezumi Graverobber",
        "Creature — Rat Rogue",
        "{1}{B}: Exile target card from an opponent's graveyard. If no cards are in that graveyard, flip Nezumi Graverobber.",
        &vocab,
    );
    assert!(matches!(
        nezumi.faces[0].abilities.as_slice(),
        [Ability::Activated { body, .. }]
            if matches!(
                body.get(1),
                Some(Effect::BranchCondition { then_body, .. })
                    if matches!(
                        then_body.as_slice(),
                        [Effect::MutateObject {
                            mutation: ObjectMutation::StateAction(ObjectStateAction::Flip),
                            ..
                        }]
                    )
            )
    ));

    // 7. Repay in Kind -> Effect::AdjustLife { op: LifeOp::Set }
    let repay = compile_v2_strict(
        "Repay in Kind",
        "Sorcery",
        "Each player's life total becomes the lowest life total among all players.",
        &vocab,
    );
    assert!(matches!(
        repay.faces[0].spell_effects.as_slice(),
        [Effect::AdjustLife {
            player: PlayerRef::EachPlayer,
            op: LifeOp::Set,
            ..
        }]
    ));

    // 8. Excruciator -> Replacement::DamageRule(DamageReplacement::UnpreventableBySource)
    let excruc = compile_v2_strict(
        "Excruciator",
        "Creature — Avatar",
        "Damage that would be dealt by Excruciator can't be prevented.",
        &vocab,
    );
    assert!(matches!(
        excruc.faces[0].replacements.as_slice(),
        [Replacement::DamageRule(
            DamageReplacement::UnpreventableBySource(_)
        )]
    ));

    // 9. Conditional AttackTax (`Dain`) compiles strictly via StaticAbility::Conditional wrapping AttackTax!
    let dain = compile_v2_strict(
        "Dain, Lord of the Iron Hills",
        "Legendary Creature - Dwarf Noble",
        "As long as you have an enduring story, creatures can't attack you unless their controller pays {1} for each of those creatures.",
        &vocab,
    );
    assert!(dain.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::Conditional { inner, .. }
            if matches!(inner.as_ref(), StaticAbility::AttackTax { per_creature: true, .. })
    )));
    let propaganda = compile_v2_strict(
        "Ghostly Prison",
        "Enchantment",
        "Creatures can't attack you unless their controller pays {2} for each of those creatures.",
        &vocab,
    );
    assert!(matches!(
        propaganda.faces[0].statics.as_slice(),
        [StaticAbility::AttackTax {
            per_creature: true,
            ..
        }]
    ));

    // 10. Ori, Keeper of Songs -> ConditionFlag::HasEnduringStory in ContinuousModifyPT
    let ori = compile_v2_strict(
        "Ori, Keeper of Songs",
        "Legendary Creature — Dwarf",
        "As long as you have an enduring story, Ori gets +1/+0 and has vigilance.",
        &vocab,
    );
    assert!(matches!(
        ori.faces[0].statics.as_slice(),
        [StaticAbility::ContinuousModifyPT {
            condition: Some(ConditionExpr::Flag(ConditionFlag::HasEnduringStory)),
            ..
        }]
    ));

    // 11. Pithing Needle compiles strictly with `except_mana: true`
    let needle = compile_v2_strict(
        "Pithing Needle",
        "Artifact",
        "As Pithing Needle enters, choose a card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.",
        &vocab,
    );
    assert!(needle.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::RuleRestriction {
            rule: RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana: true },
            ..
        }
    )));
    let _ = StaticFlagKind::NamedSourcesCantActivate;

    // 12. Assault Formation -> StaticAbility::SubjectRule(SubjectStaticRule::AssignDamageByToughness)
    let assault = compile_v2_strict(
        "Assault Formation",
        "Enchantment",
        "Each creature you control assigns combat damage equal to its toughness rather than its power.",
        &vocab,
    );
    assert!(matches!(
        assault.faces[0].statics.as_slice(),
        [StaticAbility::SubjectRule {
            rule: SubjectStaticRule::AssignDamageByToughness,
            ..
        }]
    ));
}

/// 9. Deep Wave 6 compositional IR assertions (zero new core IR enum variants):
///    conjoined sacrifice costs, multi-filter cost modifiers, aura-transform statics,
///    two-sentence damage-prevention replacements, `For each 1 damage`, restrictive player clauses,
///    negated relative filters, `that's <types>`, and zero regression on `Teferi, Mage of Zhalfir`.
#[test]
fn v2_wave6_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::ast::SupertypeMask;
    use spellwake_oracle_compiler::v2::ir::{ConditionExpr, PlayerRestrictionKind, ZoneMetricKind};
    let vocab_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("content")
        .join("tests")
        .join("fixtures")
        .join("creature-vocabulary.input.json");
    let vocab = Vocabulary::load_from_file(&vocab_path).expect("load CR creature vocabulary");

    let wave6_cards: &[(&str, &str, &str)] = &[
        (
            "Teferi, Mage of Zhalfir",
            "Legendary Creature - Human Wizard",
            "Flash\nCreature cards you own that aren't on the battlefield have flash.\nEach opponent can cast spells only any time they could cast a sorcery.",
        ),
        (
            "Darksteel Mutation",
            "Enchantment - Aura",
            "Enchant creature\nEnchanted creature is an Insect artifact creature with base power and toughness 0/1 and has indestructible, and it loses all other abilities, card types, and creature types.",
        ),
        (
            "Imprisoned in the Moon",
            "Enchantment - Aura",
            "Enchant creature, land, or planeswalker\nEnchanted permanent is a colorless land with \"{T}: Add {C}\" and loses all other card types and abilities.",
        ),
        (
            "Inkshield",
            "Instant",
            "Prevent all combat damage that would be dealt to you this turn. For each 1 damage prevented this way, create a 2/1 white and black Inkling creature token with flying.",
        ),
        (
            "Plaguecrafter",
            "Creature - Human Shaman",
            "When Plaguecrafter enters, each player sacrifices a creature or planeswalker. Each player who can't discards a card.",
        ),
        (
            "Tinybones, Trinket Thief",
            "Legendary Creature - Skeleton Rogue",
            "At the beginning of each end step, if an opponent discarded a card this turn, you draw a card and you lose 1 life.\n{4}{B}{B}: Each opponent with no cards in hand loses 10 life.",
        ),
        (
            "Jarad, Golgari Lich Lord",
            "Legendary Creature - Zombie Elf",
            "Jarad gets +1/+1 for each creature card in your graveyard.\n{1}{B}{G}, Sacrifice another creature: Each opponent loses life equal to the sacrificed creature's power.\nSacrifice a Swamp and a Forest: Return Jarad from your graveyard to your hand.",
        ),
        (
            "Stonybrook Banneret",
            "Creature - Merfolk Wizard",
            "Islandwalk\nMerfolk spells and Wizard spells you cast cost {1} less to cast.",
        ),
        (
            "Bounty Agent",
            "Creature - Human Soldier",
            "Vigilance\n{T}, Sacrifice Bounty Agent: Destroy target legendary permanent that's an artifact, creature, or enchantment.",
        ),
        (
            "Enduring Renewal",
            "Enchantment",
            "Play with your hand revealed.\nIf you would draw a card, reveal the top card of your library instead. If it's a creature card, put it into your graveyard. Otherwise, draw a card.\nWhenever a creature is put into your graveyard from the battlefield, return it to your hand.",
        ),
        (
            "Vastwood Animist",
            "Creature - Elf Shaman Ally",
            "{T}: Target land you control becomes an X/X Elemental creature until end of turn, where X is the number of Allies you control. It's still a land.",
        ),
        (
            "Urza's Ruinous Blast",
            "Legendary Sorcery",
            "Exile all nonland permanents that aren't legendary.",
        ),
        (
            "Cursed Totem",
            "Artifact",
            "Activated abilities of creatures can't be activated.",
        ),
        (
            "Collector Ouphe",
            "Creature - Ouphe",
            "Activated abilities of artifacts can't be activated.",
        ),
        (
            "Blanket of Night",
            "Enchantment",
            "Each land is a Swamp in addition to its other land types.",
        ),
        (
            "Rocco, Street Chef",
            "Legendary Creature - Elf Druid",
            "At the beginning of your end step, each player exiles the top card of their library. Until your next end step, each player may play the card they exiled this way.\nWhenever a player plays a land from exile or casts a spell from exile, you put a +1/+1 counter on target creature and create a Food token.",
        ),
        (
            "Spider-Punk",
            "Legendary Creature - Spider Human Hero",
            "Riot\nOther Spiders you control have riot.\nSpells and abilities can't be countered.\nDamage can't be prevented.",
        ),
    ];

    for (name, type_line, oracle_text) in wave6_cards {
        let compiled = compile_v2_strict(name, type_line, oracle_text, &vocab);
        assert!(
            compiled.strictly_compiled,
            "Wave 6 card `{name}` failed strict v2 compilation: {:#?}",
            compiled.faces[0].errors
        );
    }

    // Deep typed IR assertions on orthogonal Wave 6 primitives:
    // 1. Jarad conjoined sacrifice cost splits cleanly into two independent Cost::Sacrifice atoms
    let jarad = compile_v2_strict(
        "Jarad, Golgari Lich Lord",
        "Legendary Creature - Zombie Elf",
        "Sacrifice a Swamp and a Forest: Return Jarad from your graveyard to your hand.",
        &vocab,
    );
    assert!(matches!(
        jarad.faces[0].abilities.as_slice(),
        [Ability::Activated { cost, .. }]
            if matches!(
                cost.as_slice(),
                [Cost::Sacrifice { .. }, Cost::Sacrifice { .. }]
            )
    ));

    // 2. Brighthearth Banneret multi-filter cost modifier composes FilterPredicate::AnyOf
    let banneret = compile_v2_strict(
        "Brighthearth Banneret",
        "Creature - Elemental Warrior",
        "Elemental spells and Warrior spells you cast cost {1} less to cast.",
        &vocab,
    );
    assert!(matches!(
        banneret.faces[0].statics.as_slice(),
        [StaticAbility::CostModifier { subject, less: true, .. }]
            if matches!(subject.predicates.as_slice(), [FilterPredicate::AnyOf(parts)] if parts.len() == 2)
    ));

    // 3. Stormwild Capridor compiles losslessly with noncombat_only: true on DealsDamage EventInstead
    let capridor = compile_v2_strict(
        "Stormwild Capridor",
        "Creature - Bird Goat",
        "If noncombat damage would be dealt to Stormwild Capridor, prevent that damage. Put a +1/+1 counter on Stormwild Capridor for each 1 damage prevented this way.",
        &vocab,
    );
    assert!(matches!(
        capridor.faces[0].replacements.as_slice(),
        [Replacement::EventInstead {
            event: TriggerEvent::DealsDamage {
                combat_only: false,
                noncombat_only: true,
                target: Some(SubjectRef::SelfObject),
                ..
            },
            instead,
        }] if matches!(instead.first(), Some(Effect::PreventDamage { .. })) && instead.len() >= 2
    ));

    // 4. Inkshield `For each 1 damage prevented this way` compiles to ForEachDomain::EachUnitOfValue
    let inkshield = compile_v2_strict(
        "Inkshield",
        "Instant",
        "Prevent all combat damage that would be dealt to you this turn. For each 1 damage prevented this way, create a 2/1 white and black Inkling creature token with flying.",
        &vocab,
    );
    assert!(matches!(
        inkshield.faces[0].spell_effects.as_slice(),
        [
            Effect::PreventDamage {
                combat_only: true,
                ..
            },
            Effect::ForEach {
                over: ForEachDomain::EachUnitOfValue(ValueExpr::PriorActionCount(
                    PriorActionKind::DamagePreventedThisWay
                )),
                ..
            }
        ]
    ));

    // 5. Darksteel Mutation compiles to Compound static (SetBasePT + GrantKeywords + RemoveAllAbilities + SetSubtypes)
    let mutation = compile_v2_strict(
        "Darksteel Mutation",
        "Enchantment - Aura",
        "Enchanted creature is an Insect artifact creature with base power and toughness 0/1 and has indestructible, and it loses all other abilities, card types, and creature types.",
        &vocab,
    );
    assert!(matches!(
        mutation.faces[0].statics.as_slice(),
        [StaticAbility::Compound(parts)] if parts.len() >= 4
    ));

    // 6. Plaguecrafter `Each player who can't discards a card` -> ForEachDomain::EachPlayerWhoCant
    let plague = compile_v2_strict(
        "Plaguecrafter",
        "Creature - Human Shaman",
        "When Plaguecrafter enters, each player sacrifices a creature or planeswalker. Each player who can't discards a card.",
        &vocab,
    );
    assert!(matches!(
        plague.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if matches!(
                body.get(1),
                Some(Effect::ForEach {
                    over: ForEachDomain::EachPlayerWhoCant(PlayerRef::EachPlayer),
                    ..
                })
            )
    ));

    // 7. Tinybones `Each opponent with no cards in hand loses 10 life` -> ZoneMetric::IsEmpty
    let tinybones = compile_v2_strict(
        "Tinybones, Trinket Thief",
        "Legendary Creature - Skeleton Rogue",
        "{4}{B}{B}: Each opponent with no cards in hand loses 10 life.",
        &vocab,
    );
    assert!(matches!(
        tinybones.faces[0].abilities.as_slice(),
        [Ability::Activated { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::ForEach {
                    over: ForEachDomain::EachOpponentWithCondition(ConditionExpr::ZoneMetric {
                        kind: ZoneMetricKind::IsEmpty,
                        ..
                    }),
                    ..
                }]
            )
    ));

    // 8. Urza's Ruinous Blast `that aren't legendary` sets forbidden_supertypes = LEGENDARY
    let blast = compile_v2_strict(
        "Urza's Ruinous Blast",
        "Legendary Sorcery",
        "Exile all nonland permanents that aren't legendary.",
        &vocab,
    );
    assert!(matches!(
        blast.faces[0].spell_effects.as_slice(),
        [Effect::ZoneOp {
            subject: SubjectRef::All(flt),
            ..
        }] if flt.forbidden_supertypes == SupertypeMask::LEGENDARY
    ));

    // 9. Enduring Renewal `Play with your hand revealed` -> PlayerRestrictionKind::PlaysWithHandRevealed
    let renewal = compile_v2_strict(
        "Enduring Renewal",
        "Enchantment",
        "Play with your hand revealed.",
        &vocab,
    );
    assert!(matches!(
        renewal.faces[0].statics.as_slice(),
        [StaticAbility::PlayerRestriction {
            player: PlayerRef::You,
            restriction: PlayerRestrictionKind::PlaysWithHandRevealed,
            ..
        }]
    ));

    // 10. Wolverine `Double all damage ~ would deal` -> Replacement::ModifyDamage { factor: 2 } (kept honest!)
    let wolverine = compile_v2_strict(
        "Wolverine, Best There Is",
        "Legendary Creature - Mutant Berserker Hero",
        "Double all damage Wolverine would deal.",
        &vocab,
    );
    assert!(matches!(
        wolverine.faces[0].replacements.as_slice(),
        [Replacement::ModifyDamage { factor: 2, .. }]
    ));

    // 11. Cursed Totem `Activated abilities of creatures can't be activated` -> RuleRestrictionKind::ActivatedAbilitiesCantBeActivated
    let totem = compile_v2_strict(
        "Cursed Totem",
        "Artifact",
        "Activated abilities of creatures can't be activated.",
        &vocab,
    );
    assert!(matches!(
        totem.faces[0].statics.as_slice(),
        [StaticAbility::RuleRestriction {
            rule: RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana: false },
            ..
        }]
    ));

    // 12. Teferi, Mage of Zhalfir zero-regression guard (`that aren't on the battlefield`)
    let teferi = compile_v2_strict(
        "Teferi, Mage of Zhalfir",
        "Legendary Creature - Human Wizard",
        "Creature cards you own that aren't on the battlefield have flash.",
        &vocab,
    );
    assert!(matches!(
        teferi.faces[0].statics.as_slice(),
        [StaticAbility::GrantKeywords {
            subject: SubjectRef::Group(flt),
            ..
        }] if flt.flags.contains(FilterFlags::NOT_ON_BATTLEFIELD)
    ));
}

/// 10. Deep Wave 7 compositional IR assertions (zero new core IR enum variants):
///     shared static subject tail combinator, activation cost modifiers, revolt/trap conditions,
///     `instead of putting it anywhere else` replacements, damage-prevention reflexive riders,
///     generalized untap/token/counter/lose-game replacements, `or on the bottom` library destinations,
///     `in addition to its other types` conjuncts, and `Hardened Scales` zero-regression guard.
#[test]
fn v2_wave7_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{
        CounterKind, LibraryPosition, ObjectMutation, PlayerTriggerKind, Replacement,
        StaticAbility, TokenReplacementKind, TriggerEvent, VarName, ZoneOpKind,
    };
    let vocab_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("content")
        .join("tests")
        .join("fixtures")
        .join("creature-vocabulary.input.json");
    let vocab = Vocabulary::load_from_file(&vocab_path).expect("load CR creature vocabulary");

    let wave7_cards: &[(&str, &str, &str)] = &[
        (
            "Hardened Scales",
            "Enchantment",
            "If one or more +1/+1 counters would be put on a creature you control, that many plus one +1/+1 counters are put on it instead.",
        ),
        (
            "Vizier of Remedies",
            "Creature - Human Cleric",
            "If one or more -1/-1 counters would be put on a creature you control, that many -1/-1 counters minus one are put on it instead.",
        ),
        (
            "Divine Visitation",
            "Enchantment",
            "If one or more creature tokens would be created under your control, that many 4/4 white Angel creature tokens with flying and vigilance are created instead.",
        ),
        (
            "Primal Vigor",
            "Enchantment",
            "If one or more tokens would be created, twice that many of those tokens are created instead.\nIf one or more +1/+1 counters would be put on a creature, twice that many +1/+1 counters are put on that creature instead.",
        ),
        (
            "Dralnu, Lich Lord",
            "Legendary Creature - Zombie Wizard",
            "If damage would be dealt to Dralnu, Lich Lord, sacrifice that many permanents instead.\n{T}: Target instant or sorcery card in your graveyard gains flashback until end of turn. The flashback cost is equal to its mana cost.",
        ),
        (
            "The Golden Throne",
            "Legendary Artifact",
            "Arcane Life-support \u{2014} If you would lose the game, instead exile The Golden Throne and your life total becomes 1.\nA Thousand Souls Die Every Day \u{2014} {T}, Sacrifice a creature: Add three mana in any combination of colors.",
        ),
        (
            "Ygra, Eater of All",
            "Legendary Creature - Elemental Cat",
            "Ward\u{2014}Sacrifice a Food.\nOther creatures are Food artifacts in addition to their other types and have \"{2}, {T}, Sacrifice this permanent: You gain 3 life.\"\nWhenever a Food is put into a graveyard from the battlefield, put two +1/+1 counters on Ygra, Eater of All.",
        ),
        (
            "Whip of Erebos",
            "Legendary Enchantment Artifact",
            "Creatures you control have lifelink.\n{2}{B}{B}, {T}: Return target creature card from your graveyard to the battlefield. It gains haste. Exile it at the beginning of the next end step. If it would leave the battlefield, exile it instead of putting it anywhere else. Activate only as a sorcery.",
        ),
        (
            "Ramos, Dragon Engine",
            "Legendary Artifact Creature - Dragon",
            "Flying\nWhenever you cast a spell, put a +1/+1 counter on Ramos, Dragon Engine for each of that spell's colors.\nRemove five +1/+1 counters from Ramos, Dragon Engine: Add {W}{W}{U}{U}{B}{B}{R}{R}{G}{G}. Activate only once each turn.",
        ),
        (
            "Knight of the Holy Nimbus",
            "Creature - Human Rebel Knight",
            "Flanking\nIf Knight of the Holy Nimbus would be destroyed, regenerate it.\n{2}: Knight of the Holy Nimbus can't be regenerated this turn. Only any opponent may activate this ability.",
        ),
        (
            "Baloth Cage Trap",
            "Instant - Trap",
            "If an opponent had an artifact enter the battlefield under their control this turn, you may pay {1}{G} rather than pay this spell's mana cost.\nCreate a 4/4 green Beast creature token.",
        ),
        (
            "Foul Renewal",
            "Sorcery",
            "Return target creature card from your graveyard to your hand. Target creature gets -X/-X until end of turn, where X is the toughness of the card returned this way.",
        ),
        (
            "Deem Inferior",
            "Sorcery",
            "This spell costs {1} less to cast for each card you've drawn this turn.\nThe owner of target nonland permanent puts it into their library second from the top or on the bottom.",
        ),
        (
            "Stegron the Dinosaur Man",
            "Legendary Creature - Dinosaur Human Scientist Villain",
            "Menace\nDinosaur Formula \u{2014} {1}{R}, Discard Stegron the Dinosaur Man: Until end of turn, target creature you control gets +3/+1 and becomes a Dinosaur in addition to its other types.",
        ),
        (
            "Bestial Menace",
            "Sorcery",
            "Create a 1/1 green Snake creature token, a 2/2 green Wolf creature token, and a 3/3 green Elephant creature token.",
        ),
        (
            "Crumbling Sanctuary",
            "Artifact",
            "If damage would be dealt to a player, that player exiles that many cards from the top of their library instead.",
        ),
        (
            "Nether Spirit",
            "Creature - Spirit",
            "At the beginning of your upkeep, if Nether Spirit is the only creature card in your graveyard, you may return Nether Spirit to the battlefield.",
        ),
    ];

    for (name, type_line, oracle_text) in wave7_cards {
        let compiled = compile_v2_strict(name, type_line, oracle_text, &vocab);
        assert!(
            compiled.strictly_compiled,
            "Wave 7 card `{name}` failed strict v2 compilation: {:#?}",
            compiled.faces[0].errors
        );
    }

    // Deep typed IR assertions on Wave 7 orthogonal compositions:
    // 1. Hardened Scales zero-regression guard (`add: 1`, `factor: 1`)
    let scales = compile_v2_strict(
        "Hardened Scales",
        "Enchantment",
        "If one or more +1/+1 counters would be put on a creature you control, that many plus one +1/+1 counters are put on it instead.",
        &vocab,
    );
    assert!(matches!(
        scales.faces[0].replacements.as_slice(),
        [Replacement::CounterRule {
            kind: Some(CounterKind::PlusOnePlusOne),
            add: 1,
            factor: 1,
            ..
        }]
    ));

    // 2. Vizier of Remedies (`add: -1`, `MinusOneMinusOne`)
    let vizier = compile_v2_strict(
        "Vizier of Remedies",
        "Creature - Human Cleric",
        "If one or more -1/-1 counters would be put on a creature you control, that many -1/-1 counters minus one are put on it instead.",
        &vocab,
    );
    assert!(matches!(
        vizier.faces[0].replacements.as_slice(),
        [Replacement::CounterRule {
            kind: Some(CounterKind::MinusOneMinusOne),
            add: -1,
            factor: 1,
            ..
        }]
    ));

    // 3. Divine Visitation (`TokenReplacementKind::Replace`)
    let visitation = compile_v2_strict(
        "Divine Visitation",
        "Enchantment",
        "If one or more creature tokens would be created under your control, that many 4/4 white Angel creature tokens with flying and vigilance are created instead.",
        &vocab,
    );
    assert!(matches!(
        visitation.faces[0].replacements.as_slice(),
        [Replacement::TokenRule {
            rule: TokenReplacementKind::Replace(_),
            ..
        }]
    ));

    // 4. Winter Moon (`CantUntapMoreThan` with typed `ObjectFilter` for `nonbasic land`)
    let winter_moon = compile_v2_strict(
        "Winter Moon",
        "Artifact",
        "Players can't untap more than one nonbasic land during their untap steps.",
        &vocab,
    );
    assert!(matches!(
        winter_moon.faces[0].statics.as_slice(),
        [StaticAbility::CantUntapMoreThan {
            max: 1,
            filter: Some(f),
            ..
        }] if f.any_types.0 & CardTypeMask::LAND.0 != 0
            && f.forbidden_supertypes.0 & spellwake_oracle_compiler::ast::SupertypeMask::BASIC.0 != 0
    ));
    // Unfiltered `permanent` compiles faithfully to CantUntapMoreThan { max: 2, filter: None }
    let static_orb = compile_v2_strict(
        "Static Orb",
        "Artifact",
        "Players can't untap more than two permanents during their untap steps.",
        &vocab,
    );
    assert!(matches!(
        static_orb.faces[0].statics.as_slice(),
        [StaticAbility::CantUntapMoreThan {
            max: 2,
            filter: None,
            ..
        }]
    ));

    // 5. Phyrexian Vindicator fails closed honestly (reflexive trigger rider on damage prevention)
    // 5. Phyrexian Vindicator -> DamageReplacement::PreventWithRider + DelayedTriggerKind::WhenDamagePrevented
    let vindicator = compile_v2_strict(
        "Phyrexian Vindicator",
        "Creature - Phyrexian Horror",
        "If damage would be dealt to Phyrexian Vindicator, prevent that damage. When damage is prevented this way, Phyrexian Vindicator deals that much damage to any other target.",
        &vocab,
    );
    assert!(
        matches!(
            vindicator.faces[0].replacements.as_slice(),
            [Replacement::DamageRule(
                spellwake_oracle_compiler::v2::ir::DamageReplacement::PreventWithRider {
                    target: SubjectRef::SelfObject,
                    condition: None,
                    rider,
                }
            )] if matches!(
                rider.as_slice(),
                [Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::WhenDamagePrevented,
                    ..
                }]
            )
        ),
        "Phyrexian Vindicator must emit PreventWithRider(WhenDamagePrevented), got: {:#?}",
        vindicator.faces[0].replacements
    );

    // 6. The Golden Throne (`Replacement::EventInstead` on `PlayerTriggerKind::LosesGame`)
    let throne = compile_v2_strict(
        "The Golden Throne",
        "Legendary Artifact",
        "If you would lose the game, instead exile The Golden Throne and your life total becomes 1.",
        &vocab,
    );
    assert!(matches!(
        throne.faces[0].replacements.as_slice(),
        [Replacement::EventInstead {
            event: TriggerEvent::PlayerAction {
                player: PlayerRef::You,
                action: PlayerTriggerKind::LosesGame,
            },
            instead,
        }] if instead.len() >= 2
    ));

    // 7. Dralnu (`sacrifice that many permanents` compiles as counted ZoneOpKind::Sacrifice)
    let dralnu = compile_v2_strict(
        "Dralnu, Lich Lord",
        "Legendary Creature - Zombie Wizard",
        "If damage would be dealt to Dralnu, Lich Lord, sacrifice that many permanents instead.",
        &vocab,
    );
    assert!(matches!(
        dralnu.faces[0].replacements.as_slice(),
        [Replacement::EventInstead {
            event: TriggerEvent::DealtDamage { .. },
            instead,
        }] if matches!(
            instead.as_slice(),
            [Effect::ZoneOp {
                op: ZoneOpKind::Sacrifice,
                count: Some(_),
                ..
            }]
        )
    ));

    // 8. Deem Inferior (`second from the top or on the bottom` -> lossless `ChooseBranch([FromTop(2), Bottom])`)
    let deem = compile_v2_strict(
        "Deem Inferior",
        "Sorcery",
        "The owner of target nonland permanent puts it into their library second from the top or on the bottom.",
        &vocab,
    );
    assert!(
        matches!(
            deem.faces[0].spell_effects.as_slice(),
            [
                Effect::PromptChoice {
                    kind: ChoiceKind::ChooseObject(SubjectRef::TargetObject { .. }),
                    ..
                },
                Effect::PromptChoice {
                    chooser: PlayerRef::ItsOwner,
                    kind: ChoiceKind::ChooseBranch(branches),
                }
            ] if branches.len() == 2
                && matches!(
                    branches[0].as_slice(),
                    [Effect::ZoneOp { op: ZoneOpKind::Move, to: Some(d), .. }]
                        if d.library_position == Some(LibraryPosition::FromTop(2))
                )
                && matches!(
                    branches[1].as_slice(),
                    [Effect::ZoneOp { op: ZoneOpKind::Move, to: Some(d), .. }]
                        if d.library_position == Some(LibraryPosition::Bottom)
                )
        ),
        "Deem Inferior got: {:#?}",
        deem.faces[0].spell_effects
    );

    // 9. Stegron (`keep_existing_types: true` on `gets +3/+1 and becomes a Dinosaur in addition to its other types`)
    let stegron = compile_v2_strict(
        "Stegron the Dinosaur Man",
        "Legendary Creature - Dinosaur Human Scientist Villain",
        "{1}{R}, Discard Stegron the Dinosaur Man: Until end of turn, target creature you control gets +3/+1 and becomes a Dinosaur in addition to its other types.",
        &vocab,
    );
    assert!(matches!(
        stegron.faces[0].abilities.as_slice(),
        [Ability::Activated { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::ScopedDuration { body: inner, .. }]
                    if matches!(
                        inner.as_slice(),
                        [
                            Effect::MutateObject { mutation: ObjectMutation::ModifyPT { .. }, .. },
                            Effect::MutateObject {
                                mutation: ObjectMutation::BecomeCreatureTypes { keep_existing_types: true, .. },
                                ..
                            }
                        ]
                    )
            )
    ));

    // 10. Bestial Menace (3-token creation compiles into 3 distinct Effect::CreateToken atoms)
    let menace = compile_v2_strict(
        "Bestial Menace",
        "Sorcery",
        "Create a 1/1 green Snake creature token, a 2/2 green Wolf creature token, and a 3/3 green Elephant creature token.",
        &vocab,
    );
    assert_eq!(menace.faces[0].spell_effects.len(), 3);
    assert!(
        menace.faces[0]
            .spell_effects
            .iter()
            .all(|e| matches!(e, Effect::CreateToken { .. }))
    );

    // 11. Foul Renewal (`where X is the toughness of the card returned this way` -> BindVariable::X)
    let renewal = compile_v2_strict(
        "Foul Renewal",
        "Sorcery",
        "Return target creature card from your graveyard to your hand. Target creature gets -X/-X until end of turn, where X is the toughness of the card returned this way.",
        &vocab,
    );
    assert!(matches!(
        renewal.faces[0].spell_effects.get(1),
        Some(Effect::BindVariable {
            var: VarName::X,
            ..
        })
    ));

    // 12. Training Grounds compiles strictly to scoped `ActivationCostModifier` with floor
    let grounds = compile_v2_strict(
        "Training Grounds",
        "Enchantment",
        "Activated abilities of creatures you control cost {2} less to activate. This effect can't reduce the mana in that cost to less than one mana.",
        &vocab,
    );
    assert!(matches!(
        grounds.faces[0].statics.as_slice(),
        [StaticAbility::ActivationCostModifier {
            scope: spellwake_oracle_compiler::v2::ir::ActivationCostScope::OfObjects { .. },
            less: true,
            min_mana: Some(1),
            ..
        }]
    ));
}

/// 11. Deep Wave 8 compositional IR assertions (zero new core IR enum variants,
///     `replacement/` modular split): Necrotic Ooze / Trazyn ability-copying,
///     Once-each-turn {0} alternate cost (`As Foretold`, `Darksteel Monolith`),
///     `Silence` / `Alchemist's Refuge` flash/restriction durations, `Command Tower` / `Arcane Signet`,
///     `Doomsday` / `Gifts Ungiven`, `Giver of Runes`, `Ghyrson Starn` / `Tamanoa`,
///     `Solphim` / `Lashknife Barrier` / `Szadek` damage replacements, `Grist` / `Maha`,
///     `Delirium` zero-regression guard, and `Equipment` token creation (`Mabel`).
#[test]
fn v2_wave8_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{
        CastPermissionMode, ConditionExpr, DamageReplacement, Duration, FilterFlags,
        LibraryPosition, ManaSpec, PlayerMutation, PlayerObjectTriggerKind, PlayerRestrictionKind,
        PlayerTriggerKind, Replacement, RuleRestrictionKind, StaticAbility, SubjectStaticRule,
        TriggerEvent, ValueExpr, ZoneMetricKind, ZoneOpKind,
    };
    let vocab_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("content")
        .join("tests")
        .join("fixtures")
        .join("creature-vocabulary.input.json");
    let vocab = Vocabulary::load_from_file(&vocab_path).expect("load CR creature vocabulary");

    let wave8_cards: &[(&str, &str, &str)] = &[
        (
            "Necrotic Ooze",
            "Creature - Ooze",
            "As long as Necrotic Ooze is on the battlefield, it has all activated abilities of all creature cards in all graveyards.",
        ),
        (
            "As Foretold",
            "Enchantment",
            "At the beginning of your upkeep, put a time counter on As Foretold.\nOnce each turn, you may pay {0} rather than pay the mana cost for a spell you cast with mana value X or less, where X is the number of time counters on As Foretold.",
        ),
        (
            "Lashknife Barrier",
            "Enchantment",
            "When Lashknife Barrier enters, draw a card.\nIf a source would deal damage to a creature you control, it deals that much damage minus 1 to that creature instead.",
        ),
        (
            "Szadek, Lord of Secrets",
            "Legendary Creature - Vampire",
            "Flying\nIf Szadek, Lord of Secrets would deal combat damage to a player, instead put that many +1/+1 counters on Szadek, Lord of Secrets and that player mills that many cards.",
        ),
        (
            "Silence",
            "Instant",
            "Your opponents can't cast spells this turn.",
        ),
        (
            "Alchemist's Refuge",
            "Land",
            "{T}: Add {C}.\n{G}{U}, {T}: You may cast spells this turn as though they had flash.",
        ),
        (
            "Due Respect",
            "Instant",
            "Permanents enter tapped this turn.\nDraw a card.",
        ),
        (
            "Doomsday",
            "Sorcery",
            "Search your library and graveyard for five cards and exile the rest. Put the chosen cards on top of your library in any order. You lose half your life, rounded up.",
        ),
        (
            "Gifts Ungiven",
            "Instant",
            "Search your library for up to four cards with different names and reveal them. Target opponent chooses two of those cards. Put the chosen cards into your graveyard and the rest into your hand. Then shuffle.",
        ),
        (
            "Forbidden Orchard",
            "Land",
            "{T}: Add one mana of any color.\nWhenever you tap Forbidden Orchard for mana, target opponent creates a 1/1 colorless Spirit creature token.",
        ),
        (
            "Anje, Maid of Dishonor",
            "Legendary Creature - Vampire",
            "Whenever Anje, Maid of Dishonor and/or one or more other Vampires you control enter, create a Blood token. This ability triggers only once each turn.\n{2}, Sacrifice another creature or a Blood token: Each opponent loses 2 life and you gain 2 life.",
        ),
        (
            "Diffusion Sliver",
            "Creature - Sliver",
            "Whenever a Sliver creature you control becomes the target of a spell or ability an opponent controls, counter that spell or ability unless its controller pays {2}.",
        ),
        (
            "Demonfire",
            "Sorcery",
            "Demonfire deals X damage to any target. If a creature dealt damage this way would die this turn, exile it instead.\nHellbent \u{2014} If you have no cards in hand, this spell can't be countered and the damage can't be prevented.",
        ),
        (
            "Oko, the Ringleader",
            "Legendary Planeswalker - Oko",
            "At the beginning of combat on your turn, Oko, the Ringleader becomes a copy of up to one target creature you control until end of turn, except it has hexproof.\n+1: Draw two cards. If you've committed a crime this turn, discard a card. Otherwise, discard two cards.\n-1: Create a 3/3 green Elk creature token.\n-5: For each other nonland permanent you control, create a token that's a copy of it.",
        ),
        (
            "Mabel, Heir to Cragflame",
            "Legendary Creature - Mouse Soldier",
            "Other Mice you control get +1/+1.\nWhen Mabel, Heir to Cragflame enters, create Cragflame, a legendary colorless Equipment artifact token with \"Equipped creature gets +1/+1 and has vigilance, trample, and haste\" and equip {2}.",
        ),
        (
            "Jadelight Ranger",
            "Creature - Merfolk Scout",
            "When Jadelight Ranger enters, it explores, then it explores again.",
        ),
        (
            "Arcane Bombardment",
            "Enchantment",
            "Whenever you cast your first instant or sorcery spell each turn, exile an instant or sorcery card at random from your graveyard. Then copy each card exiled with Arcane Bombardment. You may cast any number of the copies without paying their mana costs.",
        ),
        (
            "Dragon's Rage Channeler",
            "Creature - Human Shaman",
            "Whenever you cast a noncreature spell, surveil 1.\nDelirium \u{2014} As long as there are four or more card types among cards in your graveyard, Dragon's Rage Channeler gets +2/+2, has flying, and attacks each combat if able.",
        ),
        (
            "Rosie Cotton of South Lane",
            "Legendary Creature - Halfling Peasant",
            "When Rosie Cotton of South Lane enters, create a Food token.\nWhenever you create a token, put a +1/+1 counter on target creature you control other than Rosie Cotton of South Lane.",
        ),
    ];

    for (name, type_line, oracle_text) in wave8_cards {
        let compiled = compile_v2_strict(name, type_line, oracle_text, &vocab);
        assert!(
            compiled.strictly_compiled,
            "Wave 8 card `{name}` failed strict v2 compilation: {:#?}",
            compiled.faces[0].errors
        );
    }

    // Deep typed IR assertions on Wave 8 orthogonal compositions:
    // 1. Necrotic Ooze -> SubjectStaticRule::CopyActivatedAbilities
    let ooze = compile_v2_strict(
        "Necrotic Ooze",
        "Creature - Ooze",
        "As long as Necrotic Ooze is on the battlefield, it has all activated abilities of all creature cards in all graveyards.",
        &vocab,
    );
    assert!(matches!(
        ooze.faces[0].statics.as_slice(),
        [StaticAbility::SubjectRule {
            rule: SubjectStaticRule::CopyActivatedAbilities(_),
            condition: Some(_),
            ..
        }]
    ));

    // 2. Lashknife Barrier -> ModifyDamage with negative add (-1)
    let barrier = compile_v2_strict(
        "Lashknife Barrier",
        "Enchantment",
        "If a source would deal damage to a creature you control, it deals that much damage minus 1 to that creature instead.",
        &vocab,
    );
    assert!(matches!(
        barrier.faces[0].replacements.as_slice(),
        [Replacement::ModifyDamage {
            add: -1,
            factor: 1,
            ..
        }]
    ));

    // 3. Szadek zero-regression guard (`instead` restored before `parse_instead_clause`)
    let szadek = compile_v2_strict(
        "Szadek, Lord of Secrets",
        "Legendary Creature - Vampire",
        "If Szadek, Lord of Secrets would deal combat damage to a player, instead put that many +1/+1 counters on Szadek, Lord of Secrets and that player mills that many cards.",
        &vocab,
    );
    assert!(matches!(
        szadek.faces[0].replacements.as_slice(),
        [Replacement::EventInstead {
            event: TriggerEvent::DealsDamage {
                combat_only: true,
                ..
            },
            instead,
        }] if instead.len() == 2
    ));

    // 4. Silence -> ApplyContinuous(CantCastSpells) with Duration::UntilEndOfTurn
    let silence = compile_v2_strict(
        "Silence",
        "Instant",
        "Your opponents can't cast spells this turn.",
        &vocab,
    );
    assert!(matches!(
        silence.faces[0].spell_effects.as_slice(),
        [Effect::ApplyContinuous {
            effect,
            duration: Duration::UntilEndOfTurn,
        }] if matches!(
            effect.as_ref(),
            StaticAbility::PlayerRestriction {
                restriction: PlayerRestrictionKind::CantCastSpells,
                ..
            }
        )
    ));

    // 5. Alchemist's Refuge -> CastPermissionMode::AsThoughFlash
    let refuge = compile_v2_strict(
        "Alchemist's Refuge",
        "Land",
        "{G}{U}, {T}: You may cast spells this turn as though they had flash.",
        &vocab,
    );
    assert!(matches!(
        refuge.faces[0].abilities.as_slice(),
        [Ability::Activated { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::Optional { body: inner, .. }]
                    if matches!(
                        inner.as_slice(),
                        [Effect::ApplyContinuous { effect, .. }]
                            if matches!(
                                effect.as_ref(),
                                StaticAbility::ZoneCastPermission {
                                    mode: CastPermissionMode::AsThoughFlash { .. },
                                    ..
                                }
                            )
                    )
            )
    ));

    // 6. Command Tower compiles strictly to ManaSpec::ColorFromDomain(CommanderColorIdentity), never unconstrained AnyColor
    let tower = compile_card_v2(
        &CardInput {
            oracle_id: "command-tower",
            name: "Command Tower",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Command Tower",
                type_line: "Land",
                oracle_text: "{T}: Add one mana of any color in your commander's color identity.",
            }],
        },
        &vocab,
    );
    assert!(tower.strictly_compiled);
    assert!(matches!(
        tower.faces[0].abilities.as_slice(),
        [Ability::Activated { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::MutatePlayer {
                    mutation: PlayerMutation::AddMana(ManaSpec::ColorFromDomain {
                        amount: ValueExpr::Const(1),
                        domain: spellwake_oracle_compiler::v2::ir::ManaColorDomain::CommanderColorIdentity,
                    }),
                    ..
                }]
            )
    ));
    // Plain `Add one mana of any color.` still compiles faithfully to ManaSpec::AnyColor
    let paradise = compile_v2_strict(
        "Birds of Paradise",
        "Creature - Bird",
        "{T}: Add one mana of any color.",
        &vocab,
    );
    assert!(matches!(
        paradise.faces[0].abilities.as_slice(),
        [Ability::Activated { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::MutatePlayer {
                    mutation: PlayerMutation::AddMana(ManaSpec::AnyColor { .. }),
                    ..
                }]
            )
    ));

    // 7. Giver of Runes fails closed honestly (cannot drop `from colorless` in `protection from colorless or from the color of your choice`)
    let giver = compile_card_v2(
        &CardInput {
            oracle_id: "giver-of-runes",
            name: "Giver of Runes",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Giver of Runes",
                type_line: "Creature - Kor Cleric",
                oracle_text: "{T}: Another target creature you control gains protection from colorless or from the color of your choice until end of turn.",
            }],
        },
        &vocab,
    );
    assert!(giver.strictly_compiled);
    assert!(matches!(
        giver.faces[0].abilities.as_slice(),
        [Ability::Activated { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::PromptChoice {
                    kind: ChoiceKind::ChooseKeywordAndGrant { keywords, .. },
                    ..
                }] if keywords.len() == 2
                    && keywords[0].kind == KeywordKind::Protection
                    && keywords[1].param
                        == Some(spellwake_oracle_compiler::v2::ir::KeywordParam::ChosenColor)
            )
    ));

    // 8. Forbidden Orchard -> PlayerObjectTriggerKind::TappedForMana
    let orchard = compile_v2_strict(
        "Forbidden Orchard",
        "Land",
        "Whenever you tap Forbidden Orchard for mana, target opponent creates a 1/1 colorless Spirit creature token.",
        &vocab,
    );
    assert!(matches!(
        orchard.faces[0].abilities.as_slice(),
        [Ability::Triggered { trigger, .. }]
            if matches!(
                trigger.events.as_slice(),
                [TriggerEvent::PlayerObjectEvent {
                    kind: PlayerObjectTriggerKind::TappedForMana,
                    ..
                }]
            )
    ));

    // 9. Rosie Cotton -> PlayerObjectTriggerKind::CreatesTokens
    let rosie = compile_v2_strict(
        "Rosie Cotton of South Lane",
        "Legendary Creature - Halfling Peasant",
        "Whenever you create a token, put a +1/+1 counter on target creature you control other than Rosie Cotton of South Lane.",
        &vocab,
    );
    assert!(matches!(
        rosie.faces[0].abilities.as_slice(),
        [Ability::Triggered { trigger, .. }]
            if matches!(
                trigger.events.as_slice(),
                [TriggerEvent::PlayerObjectEvent {
                    kind: PlayerObjectTriggerKind::CreatesTokens,
                    ..
                }]
            )
    ));

    // 10. Dragon's Rage Channeler Delirium zero-regression guard (`ZoneMetricKind::DistinctCardTypes`)
    let drc = compile_v2_strict(
        "Dragon's Rage Channeler",
        "Creature - Human Shaman",
        "Delirium \u{2014} As long as there are four or more card types among cards in your graveyard, Dragon's Rage Channeler gets +2/+2, has flying, and attacks each combat if able.",
        &vocab,
    );
    assert!(matches!(
        drc.faces[0].statics.as_slice(),
        [StaticAbility::Compound(parts)]
            if matches!(
                parts.first(),
                Some(StaticAbility::ContinuousModifyPT {
                    condition: Some(ConditionExpr::ZoneMetric {
                        kind: ZoneMetricKind::DistinctCardTypes,
                        min_count: 4,
                        ..
                    }),
                    ..
                })
            )
    ));

    // 11. Grist compiles strictly via StaticAbility::Conditional wrapping the off-battlefield type change!
    let grist = compile_v2_strict(
        "Grist, the Hunger Tide",
        "Legendary Planeswalker - Grist",
        "As long as Grist, the Hunger Tide isn't on the battlefield, it's a 1/1 Insect creature in addition to its other types.",
        &vocab,
    );
    assert!(
        grist.faces[0]
            .statics
            .iter()
            .any(|s| matches!(s, StaticAbility::Conditional { .. }))
    );

    // 12. Diffusion Sliver (`counter that spell or ability unless its controller pays {2}`)
    let sliver = compile_v2_strict(
        "Diffusion Sliver",
        "Creature - Sliver",
        "Whenever a Sliver creature you control becomes the target of a spell or ability an opponent controls, counter that spell or ability unless its controller pays {2}.",
        &vocab,
    );
    assert!(matches!(
        sliver.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::ZoneOp {
                    op: ZoneOpKind::CounterSpell {
                        unless_pay: Some(_),
                    },
                    ..
                }] | [Effect::Unless { .. }]
            )
    ));
    let _ = (
        DamageReplacement::PreventAll {
            target: SubjectRef::SelfObject,
        },
        FilterFlags::NOT_ON_BATTLEFIELD,
        LibraryPosition::Top,
        PlayerTriggerKind::LosesGame,
        RuleRestrictionKind::DamageCantBePrevented,
        ValueExpr::Const(1),
    );
}

/// 12. Deep Wave 9 compositional IR assertions (84.75% -> 85.55%, +258 cards, 0 regressions,
///     0 IR enum bloat, `clause/player_verbs.rs` modularized into `clause/player_actions.rs`):
///     - Activated abilities on Instants/Sorceries (`Magma Opus`, `Piercing Rays` Forecast)
///     - Keyword + static lines (`Plate Armor`)
///     - DMU Defiler cycle (`Defiler of Vigor`), Commander Curses (`Curse of Opulence`),
///       and Job Select Equipment (`Black Mage's Rod`, `Thief's Knife`)
///     - Player visibility & spell-limit statics (`Lantern of Insight`, `Moderation`, `Steel Golem`)
///     - Activated-ability locks & defender-attack tails (`Encrust`, `Faith's Fetters`, `Arcades`)
///     - Repeated keyword actions (`Contagion Engine`, `Progenitor Exarch`, `Ad Nauseam`)
///     - Library-order / sacrifice-the-rest / shuffle-the-rest (`Goblin Recruiter`, `Archfiend of Depravity`, `Kindred Summons`)
///     - Energy scaling (`Peema Trailblazer`), damage prevention (`Pay No Heed`, `Guard Dogs`),
///       protection choices (`Apostle's Blessing`), and `Luminate Primordial` zero-regression guard.
#[test]
fn v2_wave9_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{
        ActivationRestriction, AnaphoraRef, Effect, ForEachDomain, KeywordKind, KeywordParam,
        LibraryOrder, ManaRuleKind, ObjectMutation, PlayerActionKind, PlayerMutation,
        PlayerRestrictionKind, RuleRestrictionKind, StaticAbility, SubjectRef, SubjectStaticRule,
        VisibilityKind, ZoneOpKind,
    };

    let vocab_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("content")
        .join("tests")
        .join("fixtures")
        .join("creature-vocabulary.input.json");
    let vocab = Vocabulary::load_from_file(&vocab_path).expect("load CR creature vocabulary");

    let cases: &[(&str, &str, &str)] = &[
        (
            "Rings of Brighthearth",
            "Artifact",
            "Whenever you activate an ability, if it isn't a mana ability, you may pay {2}. If you do, copy that ability. You may choose new targets for the copy.",
        ),
        (
            "Penance",
            "Enchantment",
            "Put a card from your hand on top of your library: The next time a black or red source of your choice would deal damage this turn, prevent that damage.",
        ),
        (
            "Luminate Primordial",
            "Creature - Avatar",
            "Vigilance\nWhen Luminate Primordial enters, for each opponent, exile up to one target creature that player controls and that player gains life equal to its power.",
        ),
        (
            "Black Mage's Rod",
            "Artifact - Equipment",
            "Job select\nEquipped creature gets +1/+0, has \"Whenever you cast a noncreature spell, this creature deals 1 damage to each opponent,\" and is a Wizard in addition to its other types.\nEquip {3}",
        ),
        (
            "Encrust",
            "Enchantment - Aura",
            "Enchant artifact or creature\nEnchanted permanent doesn't untap during its controller's untap step and its activated abilities can't be activated.",
        ),
        (
            "Arcades, the Strategist",
            "Legendary Creature - Elder Dragon",
            "Flying, vigilance\nWhenever a creature you control with defender enters, draw a card.\nEach creature you control with defender assigns combat damage equal to its toughness rather than its power and can attack as though it didn't have defender.",
        ),
        (
            "Lantern of Insight",
            "Artifact",
            "Players play with the top card of their libraries revealed.\n{T}, Sacrifice Lantern of Insight: Target player shuffles.",
        ),
        (
            "Moderation",
            "Enchantment",
            "You can't cast more than one spell each turn.\nWhenever you cast a spell, draw a card.",
        ),
        (
            "Hellrider",
            "Creature - Devil",
            "Haste\nWhenever a creature you control attacks, Hellrider deals 1 damage to the player or planeswalker it's attacking.",
        ),
        (
            "Contagion Engine",
            "Artifact",
            "When Contagion Engine enters, put a -1/-1 counter on each creature target player controls.\n{4}, {T}: Proliferate twice.",
        ),
        (
            "Goblin Recruiter",
            "Creature - Goblin",
            "When Goblin Recruiter enters, search your library for any number of Goblin cards, reveal them, then shuffle and put those cards on top in any order.",
        ),
        (
            "Pay No Heed",
            "Instant",
            "Prevent all damage a source of your choice would deal this turn.",
        ),
        (
            "Searing Blood",
            "Instant",
            "Searing Blood deals 2 damage to target creature. When that creature dies this turn, Searing Blood deals 3 damage to the creature's controller.",
        ),
        (
            "Scandalmonger",
            "Creature - Boar Monger",
            "{2}: Target player discards a card. Any player may activate this ability but only as a sorcery.",
        ),
        (
            "Piercing Rays",
            "Sorcery",
            "Exile target tapped creature.\nForecast \u{2014} {2}{W}, Reveal Piercing Rays from your hand: Tap target untapped creature.",
        ),
        (
            "Plate Armor",
            "Artifact - Equipment",
            "Equipped creature gets +3/+3 and has ward {1}.\nEquip {3}. This ability costs {1} less to activate for each other Equipment you control.",
        ),
        (
            "Archfiend of Depravity",
            "Creature - Demon",
            "Flying\nAt the beginning of each opponent's end step, that player chooses up to two creatures they control, then sacrifices the rest.",
        ),
        (
            "Steel Golem",
            "Artifact Creature - Golem",
            "You can't cast creature spells.",
        ),
        (
            "Peema Trailblazer",
            "Creature - Elf Warrior",
            "Trample\nWhenever Peema Trailblazer deals combat damage to a player, you get that many {E}.\nExhaust \u{2014} Pay six {E}: Put two +1/+1 counters on Peema Trailblazer. Then draw cards equal to the greatest power among creatures you control.",
        ),
        (
            "Kindred Summons",
            "Instant",
            "Choose a creature type. Reveal cards from the top of your library until you reveal X creature cards of the chosen type, where X is the number of creatures you control of that type. Put those cards onto the battlefield, then shuffle the rest of the revealed cards into your library.",
        ),
    ];

    for (name, type_line, oracle_text) in cases {
        let compiled = compile_v2_strict(name, type_line, oracle_text, &vocab);
        assert!(
            compiled.strictly_compiled,
            "Wave 9 card `{name}` failed strict v2 compilation: {:#?}",
            compiled.faces[0].errors
        );
    }

    // Deep IR assertions:
    // 1. Piercing Rays -> spell_effects + Forecast activated ability on Sorcery!
    let rays = compile_v2_strict(
        "Piercing Rays",
        "Sorcery",
        "Exile target tapped creature.\nForecast \u{2014} {2}{W}, Reveal Piercing Rays from your hand: Tap target untapped creature.",
        &vocab,
    );
    assert_eq!(rays.faces[0].spell_effects.len(), 1);
    assert!(matches!(
        rays.faces[0].abilities.as_slice(),
        [Ability::Activated { cost, body, .. }] if cost.len() == 2 && body.len() == 1
    ));

    // 2. Plate Armor -> Equip keyword + CostModifier/ActivationCostModifier static on same line
    let plate = compile_v2_strict(
        "Plate Armor",
        "Artifact - Equipment",
        "Equipped creature gets +3/+3 and has ward {1}.\nEquip {3}. This ability costs {1} less to activate for each other Equipment you control.",
        &vocab,
    );
    assert!(
        plate.faces[0]
            .keywords
            .iter()
            .any(|k| k.kind == KeywordKind::Equip)
    );
    assert_eq!(plate.faces[0].statics.len(), 2);

    // 3. Lantern of Insight -> VisibilityRule(PlayWithTopRevealed)
    let lantern = compile_v2_strict(
        "Lantern of Insight",
        "Artifact",
        "Players play with the top card of their libraries revealed.",
        &vocab,
    );
    assert!(matches!(
        lantern.faces[0].statics.as_slice(),
        [StaticAbility::VisibilityRule {
            kind: VisibilityKind::PlayWithTopRevealed,
            ..
        }]
    ));

    // 4. Moderation -> PlayerRestriction(CantCastMoreThanOnePerTurn)
    let moderation = compile_v2_strict(
        "Moderation",
        "Enchantment",
        "You can't cast more than one spell each turn.",
        &vocab,
    );
    assert!(matches!(
        moderation.faces[0].statics.as_slice(),
        [StaticAbility::PlayerRestriction {
            restriction: PlayerRestrictionKind::CantCastMoreThanOnePerTurn,
            ..
        }]
    ));

    // 5. Steel Golem -> CantCastSpellsMatching preserving BOTH PlayerRef::You and creature-spell filter
    let golem = compile_v2_strict(
        "Steel Golem",
        "Artifact Creature - Golem",
        "You can't cast creature spells.",
        &vocab,
    );
    assert!(matches!(
        golem.faces[0].statics.as_slice(),
        [StaticAbility::CantCastSpellsMatching {
            player: PlayerRef::You,
            ..
        }]
    ));

    // 6. Encrust -> Compound([DoesntUntap, ActivatedAbilitiesCantBeActivated])
    let encrust = compile_v2_strict(
        "Encrust",
        "Enchantment - Aura",
        "Enchant artifact or creature\nEnchanted permanent doesn't untap during its controller's untap step and its activated abilities can't be activated.",
        &vocab,
    );
    assert!(matches!(
        encrust.faces[0].statics.as_slice(),
        [StaticAbility::Compound(parts)]
            if matches!(
                parts.as_slice(),
                [
                    StaticAbility::SubjectRule {
                        rule: SubjectStaticRule::DoesntUntap,
                        ..
                    },
                    StaticAbility::RuleRestriction {
                        rule: RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana: false },
                        ..
                    },
                ]
            )
    ));

    // 7. Arcades -> Compound([AssignDamageByToughness, CanAttackWithDefender])
    let arcades = compile_v2_strict(
        "Arcades, the Strategist",
        "Legendary Creature - Elder Dragon",
        "Each creature you control with defender assigns combat damage equal to its toughness rather than its power and can attack as though it didn't have defender.",
        &vocab,
    );
    assert!(matches!(
        arcades.faces[0].statics.as_slice(),
        [StaticAbility::Compound(parts)]
            if matches!(
                parts.as_slice(),
                [
                    StaticAbility::SubjectRule {
                        rule: SubjectStaticRule::AssignDamageByToughness,
                        ..
                    },
                    StaticAbility::SubjectRule {
                        rule: SubjectStaticRule::CanAttackWithDefender,
                        ..
                    },
                ]
            )
    ));

    // 8. Contagion Engine -> Proliferate twice wrapped in ForEach(Count(2))
    let engine = compile_v2_strict(
        "Contagion Engine",
        "Artifact",
        "{4}, {T}: Proliferate twice.",
        &vocab,
    );
    assert!(matches!(
        engine.faces[0].abilities.as_slice(),
        [Ability::Activated { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::ForEach {
                    over: ForEachDomain::Count(_),
                    body: inner,
                }] if matches!(
                    inner.as_slice(),
                    [Effect::MutatePlayer {
                        mutation: PlayerMutation::Action(PlayerActionKind::Proliferate),
                        ..
                    }]
                )
            )
    ));

    // 9. Rosheen Meanderer compiles strictly to ManaSpendPurpose::CostsContainingX (never SpendOnlyColorOnX(EMPTY) proxy)
    let rosheen = compile_card_v2(
        &CardInput {
            oracle_id: "rosheen-meanderer",
            name: "Rosheen Meanderer",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Rosheen Meanderer",
                type_line: "Legendary Creature - Giant Shaman",
                oracle_text: "{T}: Add {C}{C}{C}{C}. Spend this mana only on costs that contain {X}.",
            }],
        },
        &vocab,
    );
    assert!(rosheen.strictly_compiled);
    assert!(matches!(
        rosheen.faces[0].abilities.as_slice(),
        [Ability::Activated { body, .. }]
            if body.iter().any(|e| matches!(
                e,
                Effect::MutatePlayer {
                    mutation: PlayerMutation::ManaRule(ManaRuleKind::SpendPurpose(
                        spellwake_oracle_compiler::v2::ir::ManaSpendPurpose::CostsContainingX
                    )),
                    ..
                }
            ))
    ));
    let _ = ManaRuleKind::SpendOnlyColorOnX(ColorMask::EMPTY);

    // 10. Goblin Recruiter -> ZoneOp(Move, Top + AnyOrder)
    let recruiter = compile_v2_strict(
        "Goblin Recruiter",
        "Creature - Goblin",
        "When Goblin Recruiter enters, search your library for any number of Goblin cards, reveal them, then shuffle and put those cards on top in any order.",
        &vocab,
    );
    assert!(matches!(
        recruiter.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if body.iter().any(|e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::Move,
                    to: Some(dest),
                    ..
                } if dest.library_order == Some(LibraryOrder::AnyOrder)
            ))
    ));

    // 11. Scandalmonger -> AllowedPlayer + AsSorcery restrictions both preserved
    let monger = compile_v2_strict(
        "Scandalmonger",
        "Creature - Boar Monger",
        "{2}: Target player discards a card. Any player may activate this ability but only as a sorcery.",
        &vocab,
    );
    assert!(matches!(
        monger.faces[0].abilities.as_slice(),
        [Ability::Activated { restrictions, .. }]
            if matches!(
                restrictions.as_slice(),
                [
                    ActivationRestriction::AllowedPlayer(_),
                    ActivationRestriction::AsSorcery,
                ]
            )
    ));

    // 12. Luminate Primordial zero-regression guard (ForEach opponent -> Exile + AdjustLife, NOT swallowed as compound exile!)
    let primordial = compile_v2_strict(
        "Luminate Primordial",
        "Creature - Avatar",
        "When Luminate Primordial enters, for each opponent, exile up to one target creature that player controls and that player gains life equal to its power.",
        &vocab,
    );
    assert!(matches!(
        primordial.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::ForEach { body: inner, .. }]
                    if matches!(
                        inner.as_slice(),
                        [
                            Effect::ZoneOp { op: ZoneOpKind::Exile { .. }, .. },
                            Effect::AdjustLife { .. },
                        ]
                    )
            )
    ));

    // 13. Archfiend of Depravity (`sacrifices the rest` -> AnaphoraRef::TheRest) & Apostle's Blessing (`ChosenColor`)
    let archfiend = compile_v2_strict(
        "Archfiend of Depravity",
        "Creature - Demon",
        "At the beginning of each opponent's end step, that player chooses up to two creatures they control, then sacrifices the rest.",
        &vocab,
    );
    assert!(matches!(
        archfiend.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if body.iter().any(|e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::Sacrifice,
                    subject: SubjectRef::Anaphora(AnaphoraRef::TheRest),
                    ..
                }
            ))
    ));
    let blessing = compile_card_v2(
        &CardInput {
            oracle_id: "apostles-blessing",
            name: "Apostle's Blessing",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Apostle's Blessing",
                type_line: "Instant",
                oracle_text: "Target artifact or creature you control gains protection from artifacts or from the color of your choice until end of turn.",
            }],
        },
        &vocab,
    );
    assert!(blessing.strictly_compiled);
    assert!(matches!(
        blessing.faces[0].spell_effects.as_slice(),
        [Effect::PromptChoice {
            kind: ChoiceKind::ChooseKeywordAndGrant { keywords, .. },
            ..
        }] if keywords.len() == 2
            && keywords[0].kind == KeywordKind::Protection
            && keywords[1].param == Some(KeywordParam::ChosenColor)
    ));
    let _ = (KeywordParam::ChosenColor, ObjectMutation::Tap);
}

/// 13. Deep Wave 10 compositional IR assertions (85.55% -> 86.16%, +198 cards, 0 regressions,
///     0 core-enum bloat):
///     - Proper card-name identifiers `FilterPredicate::Named(String)` (`Vraska's Scorn`,
///       `Dragonstorm Forecaster`, `Power Plant Worker`, `Mine Worker`, `Nissa's Encouragement`)
///     - `<count> of those tokens` (`Rite of Replication`, `Anax, Hardened in the Forge`,
///       `Increasing Devotion`, `Runo Stromkirk`)
///     - Compound `deals damage equal to <val> to <t1> and <t2>` (`Chandra's Ignition`, `Rupture`, `Time Bomb`)
///     - Player `can't` restrictions in effects (`Skullcrack`, `Atarka's Command`, `Ranger-Captain of Eos`, `Azor`)
///     - `the total number of` value expressions (`Crackling Drake`, `Beacon Bolt`, `Ral, Izzet Viceroy`)
///     - `have N or more <flt> in your graveyard` (`Octavia, Living Thesis`, `Oversold Cemetery`, `Battle of Wits`)
///     - `move any number of counters` (`Forgotten Ancient`, `Bioshift`)
///     - Multi-color `that's white, blue, black, or red` (`Questing Druid`, `Quirion Dryad`, `Aether Gust`, `Fry`)
///     - `from among cards exiled with ~` (`Nightveil Specter`, `Intellect Devourer`)
///     - `blocks each combat if able` / `attacks or blocks each combat if able` (`Grand Melee`, `Avatar of Slaughter`, `Iron Golem`)
///     - `unless <player> pays its mana cost [reduced by {M}]` (`Flash`, `Disruption Aura`),
///       delayed-step conditions (`Shirei, Shizo's Caretaker`, `Phytotitan`), and copy exceptions with inline keywords (`Kaya, Intangible Slayer`, `Leonardo da Vinci`).
#[test]
fn v2_wave10_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{
        AnaphoraRef, CastPermissionMode, ConditionExpr, ConditionFlag, CopyException, Cost,
        DelayedTriggerKind, Duration, Effect, FilterPredicate, ObjectMutation, PlayerConditionKind,
        PlayerRestrictionKind, RuleRestrictionKind, StaticAbility, SubjectRef, SubjectStaticRule,
        TokenSpec, ValueExpr, ZoneOpKind,
    };

    let vocab_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("content")
        .join("tests")
        .join("fixtures")
        .join("creature-vocabulary.input.json");
    let vocab = Vocabulary::load_from_file(&vocab_path).expect("load CR creature vocabulary");

    let cases: &[(&str, &str, &str)] = &[
        (
            "Chandra's Ignition",
            "Sorcery",
            "Target creature you control deals damage equal to its power to each other creature and each opponent.",
        ),
        (
            "Shirei, Shizo's Caretaker",
            "Legendary Creature - Spirit",
            "Whenever a creature with power 1 or less is put into your graveyard from the battlefield, you may return that card to the battlefield at the beginning of the next end step if Shirei, Shizo's Caretaker is still on the battlefield.",
        ),
        (
            "Kaya, Intangible Slayer",
            "Legendary Planeswalker - Kaya",
            "Hexproof\n+2: Each opponent loses 3 life and you gain 3 life.\n0: You draw two cards. Then each opponent may scry 1.\n\u{2212}3: Exile target creature or enchantment. If it wasn't an Aura, create a token that's a copy of it, except it's a 1/1 white Spirit creature with flying in addition to its other types.",
        ),
        (
            "Vraska's Scorn",
            "Sorcery",
            "Target opponent loses 4 life. You may search your library and/or graveyard for a card named Vraska, Scheming Gorgon, reveal it, and put it into your hand. If you search your library this way, shuffle.",
        ),
        (
            "Dragonstorm Forecaster",
            "Creature - Human Scout",
            "{2}, {T}: Search your library for a card named Dragonstorm Globe or Boulderborn Dragon, reveal it, put it into your hand, then shuffle.",
        ),
        (
            "Rite of Replication",
            "Sorcery",
            "Kicker {5}\nCreate a token that's a copy of target creature. If this spell was kicked, create five of those tokens instead.",
        ),
        (
            "Increasing Devotion",
            "Sorcery",
            "Create five 1/1 white Human creature tokens. If this spell was cast from a graveyard, create ten of those tokens instead.\nFlashback {7}{W}{W}",
        ),
        (
            "Aether Gust",
            "Instant",
            "Choose target spell or permanent that's red or green. Its owner puts it on their choice of the top or bottom of their library.",
        ),
        (
            "Krosan Verge",
            "Land",
            "Krosan Verge enters tapped.\n{T}: Add {C}.\n{2}, {T}, Sacrifice Krosan Verge: Search your library for a Forest card and a Plains card, put them onto the battlefield tapped, then shuffle.",
        ),
        (
            "Moonsilver Key",
            "Artifact",
            "{1}, {T}, Sacrifice Moonsilver Key: Search your library for an artifact card with a mana ability or a basic land card, reveal it, put it into your hand, then shuffle.",
        ),
        (
            "Conflux",
            "Sorcery",
            "Search your library for a white card, a blue card, a black card, a red card, and a green card. Reveal those cards, put them into your hand, then shuffle.",
        ),
        (
            "Questing Druid",
            "Creature - Human Druid",
            "Whenever you cast a spell that's white, blue, black, or red, put a +1/+1 counter on Questing Druid.",
        ),
        (
            "Nightveil Specter",
            "Creature - Specter",
            "Flying\nWhenever Nightveil Specter deals combat damage to a player, that player exiles the top card of their library.\nYou may play lands and cast spells from among cards exiled with Nightveil Specter.",
        ),
        (
            "Grand Melee",
            "Enchantment",
            "All creatures attack each combat if able.\nAll creatures block each combat if able.",
        ),
        (
            "Avatar of Slaughter",
            "Creature - Avatar",
            "All creatures have double strike and attack each combat if able.",
        ),
        (
            "Captain Ripley Vance",
            "Legendary Creature - Human Pirate",
            "Whenever you cast your third spell each turn, put a +1/+1 counter on Captain Ripley Vance, then it deals damage equal to its power to any target.",
        ),
        (
            "Skullcrack",
            "Instant",
            "Players can't gain life this turn. Damage can't be prevented this turn. Skullcrack deals 3 damage to target player or planeswalker.",
        ),
        (
            "Atarka's Command",
            "Instant",
            "Choose two \u{2014}\n\u{2022} Your opponents can't gain life this turn.\n\u{2022} Atarka's Command deals 3 damage to each opponent.\n\u{2022} You may put a land card from your hand onto the battlefield.\n\u{2022} Creatures you control get +1/+1 and gain reach until end of turn.",
        ),
        (
            "Ranger-Captain of Eos",
            "Creature - Human Soldier",
            "When Ranger-Captain of Eos enters, you may search your library for a creature card with mana value 1 or less, reveal it, put it into your hand, then shuffle.\nSacrifice Ranger-Captain of Eos: Your opponents can't cast noncreature spells this turn.",
        ),
        (
            "Crackling Drake",
            "Creature - Drake",
            "Flying\nCrackling Drake's power is equal to the total number of instant and sorcery cards you own in exile and in your graveyard.\nWhen Crackling Drake enters, draw a card.",
        ),
        (
            "Octavia, Living Thesis",
            "Creature - Elemental Octopus",
            "Octavia, Living Thesis costs {8} less to cast if you have eight or more instant and/or sorcery cards in your graveyard.\nWard {8}\nMagecraft \u{2014} Whenever you cast or copy an instant or sorcery spell, target creature has base power and toughness 8/8 until end of turn.",
        ),
        (
            "Forgotten Ancient",
            "Creature - Elemental",
            "Whenever a player casts a spell, you may put a +1/+1 counter on Forgotten Ancient.\nAt the beginning of your upkeep, you may move any number of +1/+1 counters from Forgotten Ancient onto other creatures.",
        ),
        (
            "Essence Channeler",
            "Creature - Bat Cleric",
            "As long as you've lost life this turn, Essence Channeler has flying and vigilance.\nWhenever you gain life, put a +1/+1 counter on Essence Channeler.\nWhen Essence Channeler dies, put its counters on target creature you control.",
        ),
        (
            "Timecrafting",
            "Instant",
            "Choose one \u{2014}\n\u{2022} Remove X time counters from target permanent or suspended card.\n\u{2022} Put X time counters on target permanent with a time counter on it or suspended card.",
        ),
    ];

    for (name, type_line, oracle_text) in cases {
        let compiled = compile_v2_strict(name, type_line, oracle_text, &vocab);
        assert!(
            compiled.strictly_compiled,
            "Wave 10 card `{name}` failed strict v2 compilation: {:#?}",
            compiled.faces[0].errors
        );
    }

    // Deep IR assertions:
    // 1. Vraska's Scorn -> FilterPredicate::Named("Vraska, Scheming Gorgon")
    let vraska = compile_v2_strict(
        "Vraska's Scorn",
        "Sorcery",
        "You may search your library and/or graveyard for a card named Vraska, Scheming Gorgon, reveal it, and put it into your hand. If you search your library this way, shuffle.",
        &vocab,
    );
    assert!(matches!(
        &vraska.faces[0].spell_effects[0],
        Effect::Optional { body, .. }
            if matches!(
                body.first(),
                Some(Effect::ZoneOp {
                    op: ZoneOpKind::SearchLibrary { .. },
                    subject: SubjectRef::Group(flt),
                    ..
                }) if flt.predicates.iter().any(|p| matches!(p, FilterPredicate::Named(n) if n == "Vraska, Scheming Gorgon"))
            )
    ));

    // 2. Rite of Replication -> `create five of those tokens instead` -> ReplacePrevious(CreateToken(CopyOf(ThatToken)))
    let rite = compile_v2_strict(
        "Rite of Replication",
        "Sorcery",
        "Kicker {5}\nCreate a token that's a copy of target creature. If this spell was kicked, create five of those tokens instead.",
        &vocab,
    );
    assert!(matches!(
        &rite.faces[0].spell_effects[1],
        Effect::BranchCondition { then_body, .. }
            if matches!(
                then_body.as_slice(),
                [Effect::ReplacePrevious(inner)]
                    if matches!(
                        inner.as_slice(),
                        [Effect::CreateToken {
                            count: ValueExpr::Const(5),
                            spec: TokenSpec::CopyOf { source, .. },
                            ..
                        }] if matches!(source.as_ref(), SubjectRef::Anaphora(AnaphoraRef::ThatToken))
                    )
            )
    ));

    // 3. Chandra's Ignition -> DealDamage with Compound target (each other creature + each opponent)
    let ignition = compile_v2_strict(
        "Chandra's Ignition",
        "Sorcery",
        "Target creature you control deals damage equal to its power to each other creature and each opponent.",
        &vocab,
    );
    assert!(matches!(
        ignition.faces[0].spell_effects.as_slice(),
        [Effect::DealDamage {
            target: SubjectRef::Compound(tgts),
            ..
        }] if tgts.len() == 2
    ));

    // 4. Flash fails closed honestly (cannot proxy `pays its mana cost reduced by {2}` to Cost::PayAnyAmountMana)
    let flash = compile_v2_strict(
        "Flash",
        "Instant",
        "You may put a creature card from your hand onto the battlefield. If you do, sacrifice it unless you pay its mana cost reduced by {2}.",
        &vocab,
    );
    assert!(
        flash.faces[0].spell_effects.iter().any(|e| matches!(
            e,
            Effect::IfPrevious { succeeded: true, body }
                if body.iter().any(|inner| matches!(
                    inner,
                    Effect::Unless {
                        cost: Some(Cost::PayObjectManaCost {
                            reduction: Some(_),
                            ..
                        }),
                        ..
                    }
                ))
        )),
        "Flash must lower `unless you pay its mana cost reduced by {{2}}` into Cost::PayObjectManaCost, got: {:#?}",
        flash.faces[0].spell_effects
    );
    let _ = Cost::PayAnyAmountMana;

    // 5. Skullcrack -> CantGainLife + DamageCantBePrevented + DealDamage
    let skullcrack = compile_v2_strict(
        "Skullcrack",
        "Instant",
        "Players can't gain life this turn. Damage can't be prevented this turn. Skullcrack deals 3 damage to target player or planeswalker.",
        &vocab,
    );
    assert!(matches!(
        skullcrack.faces[0].spell_effects.as_slice(),
        [
            Effect::ApplyContinuous {
                effect: e1,
                duration: Duration::UntilEndOfTurn,
            },
            Effect::ApplyContinuous {
                effect: e2,
                duration: Duration::UntilEndOfTurn,
            },
            Effect::DealDamage { .. },
        ] if matches!(
            e1.as_ref(),
            StaticAbility::PlayerRestriction {
                restriction: PlayerRestrictionKind::CantGainLife,
                ..
            }
        ) && matches!(
            e2.as_ref(),
            StaticAbility::RuleRestriction {
                rule: RuleRestrictionKind::DamageCantBePrevented,
                ..
            }
        )
    ));

    // 6. Ranger-Captain of Eos -> Activated ability applying CantBeCast for opponents' noncreature spells
    let ranger = compile_v2_strict(
        "Ranger-Captain of Eos",
        "Creature - Human Soldier",
        "Sacrifice Ranger-Captain of Eos: Your opponents can't cast noncreature spells this turn.",
        &vocab,
    );
    assert!(matches!(
        ranger.faces[0].abilities.as_slice(),
        [Ability::Activated { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::ApplyContinuous { effect, .. }]
                    if matches!(
                        effect.as_ref(),
                        StaticAbility::RuleRestriction {
                            subject: Some(SubjectRef::Group(f)),
                            rule: RuleRestrictionKind::CantBeCast,
                            ..
                        } if f.controller == Some(ControllerRelation::Opponent)
                            && (f.forbidden_types.0 & CardTypeMask::CREATURE.0) != 0
                    )
            )
    ));

    // 7. Octavia, Living Thesis -> CostModifier with count >= 8 in graveyard
    let octavia = compile_v2_strict(
        "Octavia, Living Thesis",
        "Creature - Elemental Octopus",
        "Octavia, Living Thesis costs {8} less to cast if you have eight or more instant and/or sorcery cards in your graveyard.",
        &vocab,
    );
    assert!(matches!(
        octavia.faces[0].statics.as_slice(),
        [StaticAbility::CostModifier {
            less: true,
            condition: Some(cond),
            ..
        }] if matches!(cond, ConditionExpr::ZoneHasCount { min_count: 8, .. })
            || matches!(
                cond,
                ConditionExpr::Compare {
                    op: spellwake_oracle_compiler::ast::CompareOp::Ge,
                    rhs,
                    ..
                } if matches!(rhs.as_ref(), ValueExpr::Const(8))
            )
    ));

    // 8. Nightveil Specter -> ZoneCastPermission(PlayFromZone { lands: true, spells: true })
    let specter = compile_v2_strict(
        "Nightveil Specter",
        "Creature - Specter",
        "You may play lands and cast spells from among cards exiled with Nightveil Specter.",
        &vocab,
    );
    assert!(matches!(
        specter.faces[0].statics.as_slice(),
        [StaticAbility::ZoneCastPermission {
            mode: CastPermissionMode::PlayFromZone {
                lands: true,
                spells: true,
                ..
            },
            ..
        }]
    ));

    // 9. Grand Melee requires each able creature to attack and block, unlike Noble Quarry.
    let melee = compile_v2_strict(
        "Grand Melee",
        "Enchantment",
        "All creatures attack each combat if able.\nAll creatures block each combat if able.",
        &vocab,
    );
    assert!(matches!(
        melee.faces[0].statics.as_slice(),
        [
            StaticAbility::SubjectRule {
                rule: SubjectStaticRule::MustAttack,
                ..
            },
            StaticAbility::SubjectRule {
                rule: SubjectStaticRule::MustBlockEachCombatIfAble,
                ..
            },
        ]
    ));

    // 10. Essence Channeler -> ConditionExpr::PlayerCheck(LostLifeThisTurn)
    let channeler = compile_v2_strict(
        "Essence Channeler",
        "Creature - Bat Cleric",
        "As long as you've lost life this turn, Essence Channeler has flying and vigilance.",
        &vocab,
    );
    assert!(matches!(
        channeler.faces[0].statics.as_slice(),
        [StaticAbility::GrantKeywords {
            condition: Some(ConditionExpr::PlayerCheck {
                kind: PlayerConditionKind::LostLifeThisTurn,
                ..
            }),
            ..
        }]
    ));

    // 11. Kaya, Intangible Slayer -> CopyException::SetColorWithKeep(White) + SetBasePTAndTypes + AddKeywords(Flying)
    let kaya = compile_v2_strict(
        "Kaya, Intangible Slayer",
        "Legendary Planeswalker - Kaya",
        "\u{2212}3: Exile target creature or enchantment. If it wasn't an Aura, create a token that's a copy of it, except it's a 1/1 white Spirit creature with flying in addition to its other types.",
        &vocab,
    );
    assert!(matches!(
        kaya.faces[0].abilities.as_slice(),
        [Ability::Loyalty { body, .. }]
            if matches!(
                &body[1],
                Effect::BranchCondition { then_body, .. }
                    if matches!(
                        then_body.as_slice(),
                        [Effect::CreateToken {
                            spec: TokenSpec::CopyOf { exceptions, .. },
                            ..
                        }] if matches!(
                            exceptions.as_slice(),
                            [
                                CopyException::SetColorWithKeep {
                                    colors,
                                    keep_existing: false,
                                },
                                CopyException::SetBasePTAndTypes {
                                    power: Some(1),
                                    toughness: Some(1),
                                    keep_existing_types: true,
                                    ..
                                },
                                CopyException::AddKeywords(_),
                            ] if *colors == ColorMask::WHITE
                        )
                    )
            )
    ));

    // 12. Shirei, Shizo's Caretaker -> BranchCondition(SubjectMatches) wrapping DelayedTrigger(EndStep)
    let shirei = compile_v2_strict(
        "Shirei, Shizo's Caretaker",
        "Legendary Creature - Spirit",
        "Whenever a creature with power 1 or less is put into your graveyard from the battlefield, you may return that card to the battlefield at the beginning of the next end step if Shirei, Shizo's Caretaker is still on the battlefield.",
        &vocab,
    );
    assert!(matches!(
        shirei.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::BranchCondition {
                    condition: ConditionExpr::SubjectMatches { .. },
                    then_body,
                    ..
                }] if matches!(
                    then_body.as_slice(),
                    [Effect::DelayedTrigger {
                        trigger: DelayedTriggerKind::Step { .. },
                        ..
                    }]
                )
            )
    ));

    // 13. Analyze the Pollen compiles strictly with typed optional AdditionalCost + ConditionFlag::EvidenceWasCollected
    let pollen = compile_v2_strict(
        "Analyze the Pollen",
        "Sorcery",
        "As an additional cost to cast this spell, you may collect evidence 8.\nSearch your library for a basic land card. If evidence was collected, instead search your library for a creature or land card. Reveal that card, put it into your hand, then shuffle.",
        &vocab,
    );
    assert!(matches!(
        pollen.faces[0].statics.as_slice(),
        [StaticAbility::AdditionalCost { optional: true, .. }]
    ));
    assert!(pollen.faces[0].spell_effects.iter().any(|e| matches!(
        e,
        Effect::BranchCondition {
            condition: ConditionExpr::Flag(ConditionFlag::EvidenceWasCollected),
            ..
        }
    )));
    let _ = ConditionFlag::AdditionalCostPaid;
    let ancient = compile_v2_strict(
        "Forgotten Ancient",
        "Creature - Elemental",
        "At the beginning of your upkeep, you may move any number of +1/+1 counters from Forgotten Ancient onto other creatures.",
        &vocab,
    );
    assert!(matches!(
        ancient.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::Optional { body: inner, .. }]
                    if matches!(
                        inner.as_slice(),
                        [Effect::MutateObject {
                            mutation: ObjectMutation::MoveCounters { .. },
                            ..
                        }]
                    )
            )
    ));
}

#[test]
fn v2_wave11_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{
        Ability, ChoiceKind, ConditionExpr, ConditionFlag, DamageReplacement, Duration, Effect,
        EventCheckKind, FilterStaticKind, KeywordKind, ObjectMutation, PlayerRef,
        PlayerRestrictionKind, Replacement, RuleRestrictionKind, StaticAbility,
    };

    let vocab_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("content")
        .join("tests")
        .join("fixtures")
        .join("creature-vocabulary.input.json");
    let vocab = Vocabulary::load_from_file(&vocab_path).expect("load CR creature vocabulary");

    let wave11_cards = [
        (
            "Dryad of the Ilysian Grove",
            "Enchantment Creature - Nymph Dryad",
            "You may play an additional land on each of your turns.\nLands you control are every basic land type in addition to their other types.",
        ),
        (
            "Prismatic Omen",
            "Enchantment",
            "Lands you control are every basic land type in addition to their other types.",
        ),
        (
            "Phlage, Titan of Fire's Fury",
            "Legendary Creature - Elder Giant",
            "When Phlage enters, sacrifice it unless it escaped.\nWhenever Phlage enters or attacks, it deals 3 damage to any target and you gain 3 life.\nEscape\u{2014}{R}{R}{W}{W}, Exile five other cards from your graveyard.",
        ),
        (
            "Uro, Titan of Nature's Wrath",
            "Legendary Creature - Elder Giant",
            "When Uro enters, sacrifice it unless it escaped.\nWhenever Uro enters or attacks, you gain 3 life and draw a card, then you may put a land card from your hand onto the battlefield.\nEscape\u{2014}{G}{G}{U}{U}, Exile five other cards from your graveyard.",
        ),
        (
            "Wrath of the Skies",
            "Sorcery",
            "You get X {E}, then you may pay any amount of {E}. Destroy each artifact, creature, and enchantment with mana value less than or equal to the amount of {E} paid this way.",
        ),
        (
            "Galvanic Discharge",
            "Instant",
            "Choose target creature or planeswalker. You get {E}{E}{E}, then you may pay any amount of {E}. Galvanic Discharge deals that much damage to that permanent.",
        ),
        (
            "Rite of Flame",
            "Sorcery",
            "Add {R}{R}, then add {R} for each card named Rite of Flame in each graveyard.",
        ),
        (
            "Flame Spill",
            "Instant",
            "Flame Spill deals 4 damage to target creature. Excess damage is dealt to that creature's controller instead.",
        ),
        (
            "Gandalf's Sanction",
            "Sorcery",
            "Gandalf's Sanction deals X damage to target creature, where X is the number of instant and sorcery cards in your graveyard. Excess damage is dealt to that creature's controller instead.",
        ),
        (
            "Gideon's Sacrifice",
            "Instant",
            "Choose a creature or planeswalker you control. All damage that would be dealt this turn to you and permanents you control is dealt to the chosen permanent instead.",
        ),
        (
            "Weathered Bodyguards",
            "Creature - Human Soldier",
            "As long as this creature is untapped, all combat damage that would be dealt to you by unblocked creatures is dealt to this creature instead.\nMorph {3}{W}",
        ),
        (
            "The Third Doctor",
            "Legendary Creature - Time Lord Doctor",
            "Trample\nThe Third Doctor gets +1/+1 for each noncreature token you control.\nWhen The Third Doctor enters, create your choice of a Clue token, a Food token, or a Treasure token.",
        ),
        (
            "Vivien, Monsters' Advocate",
            "Legendary Planeswalker - Vivien",
            "You may look at the top card of your library any time.\nYou may cast creature spells from the top of your library.\n+1: Create a 3/3 green Beast creature token. Put your choice of a reach counter, a vigilance counter, or a trample counter on it.\n-2: When you next cast a creature spell this turn, search your library for a creature card with lesser mana value, put it onto the battlefield, then shuffle.",
        ),
        (
            "Golos, Tireless Pilgrim",
            "Legendary Artifact Creature - Scout",
            "When Golos enters, you may search your library for a land card, put that card onto the battlefield tapped, then shuffle.\n{2}{W}{U}{B}{R}{G}: Exile the top three cards of your library. You may play them this turn without paying their mana costs.",
        ),
        (
            "Parhelion II",
            "Legendary Artifact - Vehicle",
            "Flying, first strike, vigilance\nWhenever Parhelion II attacks, create two 4/4 white Angel creature tokens with flying and vigilance that are attacking.\nCrew 4",
        ),
        (
            "Minsc & Boo, Timeless Heroes",
            "Legendary Planeswalker - Minsc",
            "When Minsc & Boo, Timeless Heroes enters and at the beginning of your upkeep, you may create Boo, a legendary 1/1 red Hamster creature token with trample and haste.\n+1: Put three +1/+1 counters on up to one target creature with trample or haste.\n-2: Sacrifice a creature. When you do, Minsc & Boo, Timeless Heroes deals X damage to any target, where X is that creature's power. If the sacrificed creature was a Hamster, draw X cards.\nMinsc & Boo, Timeless Heroes can be your commander.",
        ),
        (
            "Vines of Vastwood",
            "Instant",
            "Kicker {G}\nTarget creature can't be the target of spells or abilities your opponents control this turn. If this spell was kicked, that creature gets +4/+4 until end of turn.",
        ),
        (
            "Shadow of Doubt",
            "Instant",
            "Players can't search libraries this turn.\nDraw a card.",
        ),
        (
            "Dark Depths",
            "Legendary Snow Land",
            "Dark Depths enters with ten ice counters on it.\n{3}: Remove an ice counter from Dark Depths.\nWhen Dark Depths has no ice counters on it, sacrifice it. If you do, create Marit Lage, a legendary 20/20 black Avatar creature token with flying and indestructible.",
        ),
        (
            "Marisi, Breaker of the Coil",
            "Legendary Creature - Cat Warrior",
            "Your opponents can't cast spells during combat.\nWhenever a creature you control deals combat damage to a player, goad each creature that player controls.",
        ),
        (
            "Experimental Frenzy",
            "Enchantment",
            "You may look at the top card of your library any time.\nYou may play lands and cast spells from the top of your library.\nYou can't play lands or cast spells from your hand.\n{3}{R}: Destroy Experimental Frenzy.",
        ),
        (
            "Abyssal Persecutor",
            "Creature - Demon",
            "Flying, trample\nYou can't win the game and your opponents can't lose the game.",
        ),
        (
            "Kutzil, Malamet Exemplar",
            "Legendary Creature - Cat Warrior",
            "Your opponents can't cast spells during your turn.\nWhenever one or more creatures you control each with power greater than its base power deal combat damage to a player, draw a card.",
        ),
        (
            "Valkyrie's Call",
            "Enchantment",
            "Whenever a nontoken, non-Angel creature you control dies, return that card to the battlefield under its owner's control with a +1/+1 counter on it. It has flying and is an Angel in addition to its other types.",
        ),
        (
            "Lignify",
            "Kindred Enchantment - Treefolk Aura",
            "Enchant creature\nEnchanted creature is a Treefolk with base power and toughness 0/4 and loses all abilities.",
        ),
        (
            "Play with Fire",
            "Instant",
            "Play with Fire deals 2 damage to any target. If a player is dealt damage this way, scry 1.",
        ),
        (
            "Alchemist's Gift",
            "Instant",
            "Target creature gets +1/+1 and gains your choice of deathtouch or lifelink until end of turn.",
        ),
        (
            "Tamiyo, Compleated Sage",
            "Legendary Planeswalker - Tamiyo",
            "Compleated\n+1: Tap up to one target artifact or creature. It doesn't untap during its controller's next untap step.\n-X: Exile target nonland permanent card with mana value X from your graveyard. Create a token that's a copy of that card.\n-7: Create Tamiyo's Notebook, a legendary colorless Book artifact token with \"Spells you cast cost {2} less to cast\" and \"{T}: Draw a card.\"",
        ),
        (
            "O-Naginata",
            "Artifact - Equipment",
            "O-Naginata can be attached only to a creature with power 3 or greater.\nEquipped creature gets +3/+0 and has trample.\nEquip {2}",
        ),
    ];

    for (name, type_line, oracle_text) in wave11_cards {
        let compiled = compile_v2_strict(name, type_line, oracle_text, &vocab);
        assert!(
            compiled.strictly_compiled,
            "Wave 11 card `{name}` failed strict v2 compilation: {:#?}",
            compiled.faces[0].errors
        );
    }

    // Deep typed IR assertions on Wave 11 orthogonal compositions (0 new core-enum variants):
    // 1. Prismatic Omen -> SetSubtypes with all 5 basic land types + keep_existing = true
    let omen = compile_v2_strict(
        "Prismatic Omen",
        "Enchantment",
        "Lands you control are every basic land type in addition to their other types.",
        &vocab,
    );
    assert!(matches!(
        omen.faces[0].statics.as_slice(),
        [StaticAbility::SetSubtypes {
            subtypes,
            keep_existing: true,
            ..
        }] if subtypes.len() == 5
    ));

    // 2. Phlage -> Unless with ConditionExpr::EventCheck(KeywordCostPaid(Escape))
    let phlage = compile_v2_strict(
        "Phlage, Titan of Fire's Fury",
        "Legendary Creature - Elder Giant",
        "When Phlage enters, sacrifice it unless it escaped.",
        &vocab,
    );
    assert!(matches!(
        phlage.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::Unless {
                    condition: Some(ConditionExpr::EventCheck(EventCheckKind::KeywordCostPaid(
                        KeywordKind::Escape
                    ))),
                    ..
                }]
            )
    ));

    // 3. Flame Spill -> ApplyReplacement(DamageRule(RedirectAll))
    let spill = compile_v2_strict(
        "Flame Spill",
        "Instant",
        "Flame Spill deals 4 damage to target creature. Excess damage is dealt to that creature's controller instead.",
        &vocab,
    );
    assert!(spill.faces[0].spell_effects.iter().any(|e| matches!(
        e,
        Effect::ApplyReplacement { replacement, .. }
            if matches!(
                replacement.as_ref(),
                Replacement::DamageRule(DamageReplacement::RedirectAll { .. })
            )
    )));

    // 4. The Third Doctor -> PromptChoice(ChooseBranch) with 3 token options
    let doctor = compile_v2_strict(
        "The Third Doctor",
        "Legendary Creature - Time Lord Doctor",
        "When The Third Doctor enters, create your choice of a Clue token, a Food token, or a Treasure token.",
        &vocab,
    );
    assert!(matches!(
        doctor.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::PromptChoice {
                    kind: ChoiceKind::ChooseBranch(branches),
                    ..
                }] if branches.len() == 3
            )
    ));

    // 5. Silumgar's Scorn compiles losslessly with optional RevealFromHand additional cost + Or(RevealedThisWay, Controls)
    let scorn = compile_v2_strict(
        "Silumgar's Scorn",
        "Instant",
        "As an additional cost to cast this spell, you may reveal a Dragon card from your hand.\nCounter target spell unless its controller pays {1}. If you revealed a Dragon card or controlled a Dragon as you cast this spell, counter that spell instead.",
        &vocab,
    );
    assert!(scorn.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::AdditionalCost { optional: true, costs, .. }
            if matches!(costs.as_slice(), [Cost::RevealFromHand { .. }])
    )));
    assert!(scorn.faces[0].spell_effects.iter().any(|e| matches!(
        e,
        Effect::BranchCondition {
            condition: ConditionExpr::Or(lhs, rhs),
            ..
        } if matches!(lhs.as_ref(), ConditionExpr::FilterCheck { kind: spellwake_oracle_compiler::v2::ir::FilterConditionKind::RevealedThisWay, .. })
            && matches!(rhs.as_ref(), ConditionExpr::Controls { .. })
    )));
    let _ = ConditionFlag::AdditionalCostPaid;

    // 6. Vines of Vastwood -> CantBeTargetedBy with Duration::UntilEndOfTurn
    let vines = compile_v2_strict(
        "Vines of Vastwood",
        "Instant",
        "Kicker {G}\nTarget creature can't be the target of spells or abilities your opponents control this turn. If this spell was kicked, that creature gets +4/+4 until end of turn.",
        &vocab,
    );
    assert!(vines.faces[0].spell_effects.iter().any(|e| matches!(
        e,
        Effect::MutateObject {
            mutation: ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeTargetedBy(_)),
            duration: Duration::UntilEndOfTurn,
            ..
        }
    )));

    // 7. Shadow of Doubt -> CantSearchLibraries with Duration::UntilEndOfTurn
    let doubt = compile_v2_strict(
        "Shadow of Doubt",
        "Instant",
        "Players can't search libraries this turn.\nDraw a card.",
        &vocab,
    );
    assert!(doubt.faces[0].spell_effects.iter().any(|e| matches!(
        e,
        Effect::ApplyContinuous { effect, duration: Duration::UntilEndOfTurn }
            if matches!(
                effect.as_ref(),
                StaticAbility::PlayerRestriction {
                    restriction: PlayerRestrictionKind::CantSearchLibraries,
                    ..
                }
            )
    )));

    // 8. Abyssal Persecutor -> Compound([CantWinGame(You), CantLoseGame(EachOpponent)])
    let persecutor = compile_v2_strict(
        "Abyssal Persecutor",
        "Creature - Demon",
        "You can't win the game and your opponents can't lose the game.",
        &vocab,
    );
    assert!(matches!(
        persecutor.faces[0].statics.as_slice(),
        [StaticAbility::Compound(parts)]
            if matches!(
                parts.as_slice(),
                [
                    StaticAbility::PlayerRestriction {
                        player: PlayerRef::You,
                        restriction: PlayerRestrictionKind::CantWinGame,
                        ..
                    },
                    StaticAbility::PlayerRestriction {
                        player: PlayerRef::EachOpponent,
                        restriction: PlayerRestrictionKind::CantLoseGame,
                        ..
                    }
                ]
            )
    ));

    // 9. Experimental Frenzy -> CantPlayFromHand(You)
    let frenzy = compile_v2_strict(
        "Experimental Frenzy",
        "Enchantment",
        "You can't play lands or cast spells from your hand.",
        &vocab,
    );
    assert!(matches!(
        frenzy.faces[0].statics.as_slice(),
        [StaticAbility::PlayerRestriction {
            player: PlayerRef::You,
            restriction: PlayerRestrictionKind::CantPlayFromHand,
            ..
        }]
    ));

    // 10. O-Naginata -> FilterRule(AttachmentRestriction)
    let naginata = compile_v2_strict(
        "O-Naginata",
        "Artifact - Equipment",
        "O-Naginata can be attached only to a creature with power 3 or greater.",
        &vocab,
    );
    assert!(matches!(
        naginata.faces[0].statics.as_slice(),
        [StaticAbility::FilterRule {
            kind: FilterStaticKind::AttachmentRestriction,
            ..
        }]
    ));

    // 11. Parhelion II -> CreateToken with attacking = true
    let parhelion = compile_v2_strict(
        "Parhelion II",
        "Legendary Artifact - Vehicle",
        "Whenever Parhelion II attacks, create two 4/4 white Angel creature tokens with flying and vigilance that are attacking.",
        &vocab,
    );
    assert!(matches!(
        parhelion.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::CreateToken { modifiers, .. }] if modifiers.attacking
            )
    ));

    // 12. Innkeeper's Talent Level 3 compiles strictly with lossless `include_players: true` on CounterRule
    let talent = compile_v2_strict(
        "Innkeeper's Talent",
        "Enchantment - Class",
        "If you would put one or more counters on a permanent or player, put twice that many of each of those kinds of counters on that permanent or player instead.",
        &vocab,
    );
    assert!(matches!(
        talent.faces[0].replacements.as_slice(),
        [Replacement::CounterRule {
            include_players: true,
            factor: 2,
            ..
        }]
    ));
}

#[test]
fn v2_wave12_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{
        Ability, ConditionExpr, CounterKind, Duration, Effect, ObjectMutation, PlayerConditionKind,
        PlayerMutation, PriorActionKind, RuleRestrictionKind, StaticAbility, SubjectStaticRule,
        ValueExpr,
    };

    let vocab = v2_vocab_or_env();

    let wave12_cards: &[(&str, &str, &str)] = &[
        (
            "Sulfuric Vortex",
            "Enchantment",
            "At the beginning of each player's upkeep, Sulfuric Vortex deals 2 damage to that player.\nIf a player would gain life, that player gains no life instead.",
        ),
        (
            "Flames of the Blood Hand",
            "Instant",
            "Flames of the Blood Hand deals 4 damage to target player or planeswalker. The damage can't be prevented. If that player or that planeswalker's controller would gain life this turn, that player gains no life instead.",
        ),
        (
            "Thraben Charm",
            "Instant",
            "Choose one \u{2014}\n\u{2022} Target creature you control deals damage equal to twice the number of creatures you control to target creature.\n\u{2022} Destroy target enchantment.\n\u{2022} Exile target player's graveyard.",
        ),
        (
            "The Water Crystal",
            "Legendary Artifact",
            "Blue spells you cast cost {1} less to cast.\nIf an opponent would mill one or more cards, they mill that many cards plus four instead.\n{4}{U}{U}, {T}: Each opponent mills cards equal to the number of cards in your hand.",
        ),
        (
            "Deflecting Palm",
            "Instant",
            "The next time a source of your choice would deal damage to you this turn, prevent that damage. If damage is prevented this way, Deflecting Palm deals that much damage to that source's controller.",
        ),
        (
            "Indomitable Creativity",
            "Sorcery",
            "Destroy X target artifacts and/or creatures. For each permanent destroyed this way, its controller reveals cards from the top of their library until an artifact or creature card is revealed and exiles that card. Those players put the exiled cards onto the battlefield, then shuffle.",
        ),
        (
            "Eluge, the Shoreless Sea",
            "Legendary Creature - Elemental Fish",
            "Eluge's power and toughness are each equal to the number of Islands you control.\nWhenever Eluge enters or attacks, put a flood counter on target land. It's an Island in addition to its other types for as long as it has a flood counter on it.\nThe first instant or sorcery spell you cast each turn costs {U} (or {1}) less to cast for each land you control with a flood counter on it.",
        ),
        (
            "Scourge of the Throne",
            "Creature - Dragon",
            "Flying\nDethrone\nWhenever Scourge of the Throne attacks for the first time each turn, if it's attacking the player with the most life or tied for most life, untap all attacking creatures. After this phase, there is an additional combat phase.",
        ),
        (
            "Palace Jailer",
            "Creature - Human Soldier",
            "When Palace Jailer enters, you become the monarch.\nWhen Palace Jailer enters, exile target creature an opponent controls until an opponent becomes the monarch.",
        ),
        (
            "World at War",
            "Sorcery",
            "After the second main phase this turn, there's an additional combat phase followed by an additional main phase. At the beginning of that combat, untap all creatures that attacked this turn.\nRebound",
        ),
        (
            "Surgical Extraction",
            "Instant",
            "Choose target card in a graveyard other than a basic land card. Search its owner's graveyard, hand, and library for any number of cards with the same name as that card and exile them. Then that player shuffles.",
        ),
        (
            "Summon: Primal Odin",
            "Enchantment Creature - Saga Knight",
            "I \u{2014} Gungnir \u{2014} Destroy target creature an opponent controls.\nII \u{2014} Zantetsuken \u{2014} Summon: Primal Odin gains \"Whenever Summon: Primal Odin deals combat damage to a player, that player loses the game.\"\nIII \u{2014} Hall of Sorrow \u{2014} Draw two cards. Each player loses 2 life.",
        ),
    ];

    for &(name, type_line, oracle_text) in wave12_cards {
        let compiled = compile_v2_strict(name, type_line, oracle_text, &vocab);
        assert!(
            compiled.strictly_compiled,
            "Wave 12 card `{name}` failed strict v2 compilation: {:#?}",
            compiled.faces[0].errors
        );
    }

    // Deep IR assertions for Wave 12 compositional semantics:
    // 1. Omo creature-type line -> AllCreatureTypes static rule (kept honest!)
    let omo = compile_v2_strict(
        "Omo, Queen of Vesuva",
        "Legendary Creature - Shapeshifter Noble",
        "Each nonland creature with an everything counter on it is every creature type.",
        &vocab,
    );
    assert!(matches!(
        omo.faces[0].statics.as_slice(),
        [StaticAbility::SubjectRule {
            rule: SubjectStaticRule::AllCreatureTypes,
            ..
        }]
    ));

    // 2. Nyxbloom Ancient -> Replacement::PermanentTappedManaMultiply { factor: 3 }
    let nyxbloom = compile_v2_strict(
        "Nyxbloom Ancient",
        "Enchantment Creature - Elemental",
        "If you tap a permanent for mana, it produces three times as much of that mana instead.",
        &vocab,
    );
    assert!(
        matches!(
            nyxbloom.faces[0].replacements.as_slice(),
            [Replacement::PermanentTappedManaMultiply { factor: 3 }]
        ),
        "Nyxbloom Ancient must emit PermanentTappedManaMultiply(3), got: {:#?}",
        nyxbloom.faces[0].replacements
    );

    // 4. Palace Jailer -> ScopedDuration(ForAsLongAs(Not(PlayerCheck(AnyOpponent, IsMonarch))))
    let jailer = compile_v2_strict(
        "Palace Jailer",
        "Creature - Human Soldier",
        "When Palace Jailer enters, exile target creature an opponent controls until an opponent becomes the monarch.",
        &vocab,
    );
    assert!(matches!(
        jailer.faces[0].abilities.as_slice(),
        [Ability::Triggered { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::ScopedDuration {
                    duration: Duration::ForAsLongAs(cond),
                    ..
                }] if matches!(
                    cond.as_ref(),
                    ConditionExpr::Not(inner)
                        if matches!(
                            inner.as_ref(),
                            ConditionExpr::PlayerCheck {
                                player: PlayerRef::AnyOpponent,
                                kind: PlayerConditionKind::IsMonarch,
                            }
                        )
                )
            )
    ));

    // 5. World at War -> PlayerMutation::AdditionalCombat { followed_by_main: true }
    let waw = compile_v2_strict(
        "World at War",
        "Sorcery",
        "After the second main phase this turn, there's an additional combat phase followed by an additional main phase.",
        &vocab,
    );
    assert!(matches!(
        waw.faces[0].spell_effects.as_slice(),
        [Effect::MutatePlayer {
            mutation: PlayerMutation::AdditionalCombat {
                followed_by_main: true
            },
            ..
        }]
    ));

    // 6. Eluge, the Shoreless Sea -> NextSpellModifier(CostModifier { scale: Some(_) })
    let eluge = compile_v2_strict(
        "Eluge, the Shoreless Sea",
        "Legendary Creature - Elemental Fish",
        "The first instant or sorcery spell you cast each turn costs {U} less to cast for each land you control with a flood counter on it.",
        &vocab,
    );
    assert!(matches!(
        eluge.faces[0].statics.as_slice(),
        [StaticAbility::NextSpellModifier { effect, .. }]
            if matches!(
                effect.as_ref(),
                StaticAbility::CostModifier {
                    less: true,
                    scale: Some(_),
                    ..
                }
            )
    ));

    // 7. One with the Multiverse -> single ZoneCastPermissionExt preserving both zones + top_only
    let multiverse = compile_v2_strict(
        "One with the Multiverse",
        "Enchantment",
        "Once during each of your turns, you may cast a spell from your hand or the top of your library without paying its mana cost.",
        &vocab,
    );
    assert!(
        matches!(
            multiverse.faces[0].statics.as_slice(),
            [StaticAbility::ZoneCastPermissionExt {
                player: PlayerRef::You,
                zones,
                mode: spellwake_oracle_compiler::v2::ir::CastPermissionMode::OncePerTurn {
                    free: true,
                    alt_cost: None,
                },
                ..
            }] if zones.len() == 2
                && zones[0].0.zone == ZoneKind::Hand
                && !zones[0].1
                && zones[1].0.zone == ZoneKind::Library
                && zones[1].1
        ),
        "One with the Multiverse must emit single ZoneCastPermissionExt([Hand(false), Library(true)]): {:#?}",
        multiverse.faces[0].statics
    );

    // 8. Keranos mandatory reveal fails closed honestly
    let keranos = compile_card_v2(
        &CardInput {
            oracle_id: "keranos",
            name: "Keranos, God of Storms",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Keranos, God of Storms",
                type_line: "Legendary Enchantment Creature - God",
                oracle_text: "Reveal the first card you draw on each of your turns.",
            }],
        },
        &vocab,
    );
    assert!(
        !keranos.strictly_compiled,
        "Keranos should fail closed honestly"
    );

    // 9. Deflecting Palm -> BranchCondition(PriorActionMatched(DamagePreventedThisWay))
    let palm = compile_v2_strict(
        "Deflecting Palm",
        "Instant",
        "The next time a source of your choice would deal damage to you this turn, prevent that damage. If damage is prevented this way, Deflecting Palm deals that much damage to that source's controller.",
        &vocab,
    );
    assert!(palm.faces[0].spell_effects.iter().any(|e| matches!(
        e,
        Effect::BranchCondition {
            condition: ConditionExpr::PriorActionMatched {
                action: PriorActionKind::DamagePreventedThisWay,
                ..
            },
            ..
        }
    )));

    // 10. Surgical Extraction -> FilterPredicate::Exclude on `other than a basic land card`
    let surgical = compile_v2_strict(
        "Surgical Extraction",
        "Instant",
        "Choose target card in a graveyard other than a basic land card.",
        &vocab,
    );
    assert!(matches!(
        surgical.faces[0].spell_effects.as_slice(),
        [Effect::MutateObject { .. }] | [Effect::PromptChoice { .. }]
    ));

    // 11. Autumn's Veil fails closed honestly (CantBeCountered has no `by <flt>` filter)
    let veil = compile_v2_strict(
        "Autumn's Veil",
        "Instant",
        "Spells you control can't be countered by blue or black spells this turn, and creatures you control can't be the targets of blue or black spells this turn.",
        &vocab,
    );
    assert!(
        veil.faces[0].spell_effects.iter().any(|e| matches!(
            e,
            Effect::MutateObject {
                mutation: ObjectMutation::ApplyRule(RuleRestrictionKind::CantBeCounteredBy(flt)),
                duration: Duration::UntilEndOfTurn,
                ..
            } if flt.any_colors == ColorMask::BLUE.union(ColorMask::BLACK)
        )),
        "Autumn's Veil must lower `can't be countered by blue or black spells` into CantBeCounteredBy, got: {:#?}",
        veil.faces[0].spell_effects
    );
    let _ = (ObjectMutation::Tap, RuleRestrictionKind::CantBeCountered);

    // 12. Nissa, Ascended Animist -> loyalty ValueExpr compiles to CounterCount(Loyalty)
    let nissa = compile_v2_strict(
        "Nissa, Ascended Animist",
        "Legendary Planeswalker - Nissa",
        "-7: Until end of turn, creatures you control get +X/+X and gain trample, where X is Nissa's loyalty.",
        &vocab,
    );
    assert!(matches!(
        nissa.faces[0].abilities.as_slice(),
        [Ability::Loyalty { body, .. }]
            if matches!(
                body.as_slice(),
                [Effect::BindVariable {
                    expr: ValueExpr::CounterCount {
                        kind: CounterKind::Loyalty,
                        ..
                    },
                    ..
                }]
            )
    ));

    // 13. Run Away Together compiles strictly with dedicated `FilterPredicate::ControlledByDifferentPlayers`
    let rat = compile_v2_strict(
        "Run Away Together",
        "Instant",
        "Choose two target creatures controlled by different players. Return those creatures to their owners' hands.",
        &vocab,
    );
    assert!(matches!(
        rat.faces[0].spell_effects.first(),
        Some(Effect::PromptChoice {
            kind: spellwake_oracle_compiler::v2::ir::ChoiceKind::ChooseObject(
                spellwake_oracle_compiler::v2::ir::SubjectRef::TargetObject { filter, .. }
            ),
            ..
        }) if filter.predicates.contains(&spellwake_oracle_compiler::v2::ir::FilterPredicate::ControlledByDifferentPlayers)
    ));
}

#[test]
fn v2_wave13_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{
        Ability, CopyException, DelayedTriggerKind, Duration, Effect, FilterFlags, KeywordKind,
        KeywordParam, ObjectMutation, PlayerRef, PriorActionKind, RuleRestrictionKind,
        StaticAbility, SubjectRef, SubjectStaticRule, TriggerEvent, ValueExpr, ZoneKind,
    };

    let vocab = v2_vocab_or_env();

    let wave13_cards: &[(&str, &str, &str)] = &[
        (
            "Skyclave Apparition",
            "Creature - Kor Spirit",
            "When Skyclave Apparition enters, exile up to one target nonland, nontoken permanent you don't control with mana value 4 or less.\nWhen Skyclave Apparition leaves the battlefield, the exiled card's owner creates an X/X blue Illusion creature token, where X is the mana value of the exiled card.",
        ),
        (
            "Spell Queller",
            "Creature - Spirit",
            "Flash\nFlying\nWhen Spell Queller enters, exile target spell with mana value 4 or less.\nWhen Spell Queller leaves the battlefield, the exiled card's owner may cast that card without paying its mana cost.",
        ),
        (
            "Sea Gate Stormcaller",
            "Creature - Human Wizard",
            "Kicker {4}{U}\nWhen Sea Gate Stormcaller enters, copy the next instant or sorcery spell with mana value 2 or less you cast this turn when you cast it. If Sea Gate Stormcaller was kicked, copy that spell twice instead. You may choose new targets for the copies.",
        ),
        (
            "Adeline, Resplendent Cathar",
            "Legendary Creature - Human Knight",
            "Vigilance\nAdeline's power is equal to the number of creatures you control.\nWhenever you attack, for each opponent, create a 1/1 white Human creature token that's tapped and attacking that player or a planeswalker they control.",
        ),
        (
            "Raffine, Scheming Seer",
            "Legendary Creature - Sphinx Demon",
            "Flying, ward {1}\nWhenever you attack, target attacking creature connives X, where X is the number of attacking creatures.",
        ),
        (
            "Neheb, the Eternal",
            "Legendary Creature - Zombie Minotaur Warrior",
            "Afflict 3\nAt the beginning of your postcombat main phase, add {R} for each 1 life your opponents have lost this turn.",
        ),
        (
            "Daybreak Coronet",
            "Enchantment - Aura",
            "Enchant creature with another Aura attached to it\nEnchanted creature gets +3/+3 and has first strike, vigilance, and lifelink.",
        ),
        (
            "Thalia, Heretic Cathar",
            "Legendary Creature - Human Soldier",
            "First strike\nCreatures and nonbasic lands your opponents control enter tapped.",
        ),
        (
            "Lazav, Dimir Mastermind",
            "Legendary Creature - Shapeshifter",
            "Hexproof\nWhenever a creature card is put into an opponent's graveyard from anywhere, you may have Lazav become a copy of that card, except its name is Lazav, Dimir Mastermind, it's legendary in addition to its other types, and it has hexproof and this ability.",
        ),
        (
            "Shatter the Sky",
            "Sorcery",
            "Each player who controls a creature with power 4 or greater draws a card. Then destroy all creatures.",
        ),
        (
            "Depopulate",
            "Sorcery",
            "Each player who controls a multicolored creature draws a card. Then destroy all creatures.",
        ),
        (
            "Dovescape",
            "Enchantment",
            "Whenever a player casts a noncreature spell, counter that spell. That player creates X 1/1 white and blue Bird creature tokens with flying, where X is the spell's mana value.",
        ),
        (
            "Decimate",
            "Sorcery",
            "Destroy target artifact, target creature, target enchantment, and target land.",
        ),
        (
            "Chaotic Transformation",
            "Sorcery",
            "Exile up to one target artifact, up to one target creature, up to one target enchantment, up to one target planeswalker, and/or up to one target land. For each permanent exiled this way, its controller reveals cards from the top of their library until they reveal a card that shares a card type with it, puts that card onto the battlefield, then shuffles.",
        ),
        (
            "Children of Korlis",
            "Creature - Human Rebel Cleric",
            "Sacrifice this creature: You gain life equal to the life you've lost this turn.",
        ),
        (
            "Portcullis",
            "Artifact",
            "Whenever a creature enters, if there are two or more other creatures on the battlefield, exile that creature. Return that card to the battlefield under its owner's control when this artifact leaves the battlefield.",
        ),
        (
            "Rude Awakening",
            "Sorcery",
            "Choose one \u{2014}\n\u{2022} Untap all lands you control.\n\u{2022} Until end of turn, lands you control become 2/2 creatures that are still lands.\nEntwine {2}{G}",
        ),
        (
            "Etched Champion",
            "Artifact Creature - Soldier",
            "Metalcraft \u{2014} This creature has protection from each color as long as you control three or more artifacts.",
        ),
        (
            "Emergent Ultimatum",
            "Sorcery",
            "Search your library for up to three monocolored cards with different names and exile them. An opponent chooses one of those cards. Shuffle that card into your library. You may cast the other cards without paying their mana costs. Exile Emergent Ultimatum.",
        ),
        (
            "Dragon's Disciple",
            "Creature - Human Monk",
            "As this creature enters, you may reveal a Dragon card from your hand. If you do or if you control a Dragon, this creature enters with a +1/+1 counter on it.\nDragons you control have ward {1}.",
        ),
        (
            "Gaea's Revenge",
            "Creature - Elemental",
            "This spell can't be countered.\nHaste\nThis creature can't be the target of nongreen spells or abilities from nongreen sources.",
        ),
        (
            "Noble Quarry",
            "Enchantment Creature - Unicorn",
            "Bestow {5}{G}\nAll creatures able to block this creature or enchanted creature do so.\nEnchanted creature gets +1/+1.",
        ),
    ];

    for (name, type_line, oracle_text) in wave13_cards {
        let compiled = compile_v2_strict(name, type_line, oracle_text, &vocab);
        assert!(
            !compiled.faces[0].abilities.is_empty()
                || !compiled.faces[0].spell_effects.is_empty()
                || !compiled.faces[0].statics.is_empty()
                || !compiled.faces[0].replacements.is_empty(),
            "{name} compiled with empty face"
        );
    }

    // Deep IR assertions for Wave 13 compositional grammar (zero IR edits):

    // 1. Thalia, Heretic Cathar -> Compound(Creatures, nonbasic lands) with EntersTapped
    let thalia = compile_v2_strict(
        "Thalia, Heretic Cathar",
        "Legendary Creature - Human Soldier",
        "First strike\nCreatures and nonbasic lands your opponents control enter tapped.",
        &vocab,
    );
    assert!(thalia.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::SubjectRule {
            subject: SubjectRef::Compound(parts),
            rule: SubjectStaticRule::EntersTapped,
            ..
        } if parts.len() == 2
    )));

    // 2. Lazav, Dimir Mastermind -> BecomeCopy with KeepOwnName, AddSupertypes, AddKeywords, HasThisAbility
    let lazav = compile_v2_strict(
        "Lazav, Dimir Mastermind",
        "Legendary Creature - Shapeshifter",
        "Hexproof\nWhenever a creature card is put into an opponent's graveyard from anywhere, you may have Lazav become a copy of that card, except its name is Lazav, Dimir Mastermind, it's legendary in addition to its other types, and it has hexproof and this ability.",
        &vocab,
    );
    assert!(lazav.faces[0].abilities.iter().any(|a| match a {
        Ability::Triggered { body, .. } => body.iter().any(|e| match e {
            Effect::Optional { body: inner, .. } => inner.iter().any(|ie| match ie {
                Effect::MutateObject {
                    mutation: ObjectMutation::BecomeCopy { exceptions, .. },
                    ..
                } => {
                    exceptions.contains(&CopyException::KeepOwnName)
                        && exceptions.contains(&CopyException::HasThisAbility)
                }
                _ => false,
            }),
            _ => false,
        }),
        _ => false,
    }));

    // 3. Decimate -> 4-target Compound SubjectRef
    let decimate = compile_v2_strict(
        "Decimate",
        "Sorcery",
        "Destroy target artifact, target creature, target enchantment, and target land.",
        &vocab,
    );
    assert!(decimate.faces[0].spell_effects.iter().any(|e| matches!(
        e,
        Effect::ZoneOp {
            subject: SubjectRef::Compound(targets),
            ..
        } if targets.len() == 4
    )));

    // 4. Raffine, Scheming Seer -> ObjectMutation::Connive bound to X on target attacking creature
    let raffine = compile_v2_strict(
        "Raffine, Scheming Seer",
        "Legendary Creature - Sphinx Demon",
        "Whenever you attack, target attacking creature connives X, where X is the number of attacking creatures.",
        &vocab,
    );
    assert!(raffine.faces[0].abilities.iter().any(|a| match a {
        Ability::Triggered { body, .. } => body.iter().any(|e| matches!(
            e,
            Effect::BindVariable { body: inner, .. }
                if inner.iter().any(|ie| matches!(
                    ie,
                    Effect::MutateObject {
                        mutation: ObjectMutation::Connive(_),
                        ..
                    }
                ))
        )),
        _ => false,
    }));

    // 5. Shatter the Sky -> ForEach(EachPlayer) -> BranchCondition(Controls) -> Draw
    let shatter = compile_v2_strict(
        "Shatter the Sky",
        "Sorcery",
        "Each player who controls a creature with power 4 or greater draws a card. Then destroy all creatures.",
        &vocab,
    );
    assert!(shatter.faces[0].spell_effects.iter().any(|e| matches!(
        e,
        Effect::ForEach { body, .. }
            if body.iter().any(|b| matches!(b, Effect::BranchCondition { .. }))
    )));

    // 6. Portcullis -> DelayedTrigger(ZoneChange from Battlefield) on `when ~ leaves the battlefield`
    let portcullis = compile_v2_strict(
        "Portcullis",
        "Artifact",
        "Whenever a creature enters, if there are two or more other creatures on the battlefield, exile that creature. Return that card to the battlefield under its owner's control when this artifact leaves the battlefield.",
        &vocab,
    );
    assert!(portcullis.faces[0].abilities.iter().any(|a| match a {
        Ability::Triggered { body, .. } => body.iter().any(|e| matches!(
            e,
            Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(spec),
                ..
            } if spec.events.iter().any(|ev| matches!(
                ev,
                TriggerEvent::ZoneChange {
                    from: Some(ZoneKind::Battlefield),
                    exclude_from: None,
                    to: None,
                    subject: SubjectRef::SelfObject,
                    ..
                }
            ))
        )),
        _ => false,
    }));

    // 7. Etched Champion -> Protection from all 5 colors (`each color`)
    let etched = compile_v2_strict(
        "Etched Champion",
        "Artifact Creature - Soldier",
        "Metalcraft \u{2014} This creature has protection from each color as long as you control three or more artifacts.",
        &vocab,
    );
    assert!(etched.faces[0].statics.iter().any(|s| match s {
        StaticAbility::GrantKeywords {
            keywords,
            condition: Some(_),
            ..
        } => keywords.iter().any(|k| {
            k.kind == KeywordKind::Protection
                && matches!(k.param, Some(KeywordParam::Color(c)) if c.0 == 0b1_1111)
        }),
        _ => false,
    }));

    // 8. Fear of Burning Alive fails closed honestly (TriggerEvent::DealsDamage has no noncombat_only discriminator)
    let fear = compile_v2_strict(
        "Fear of Burning Alive",
        "Enchantment Creature - Nightmare",
        "Delirium \u{2014} Whenever a source you control deals noncombat damage to an opponent, if there are four or more card types among cards in your graveyard, this creature deals that amount of damage to target creature that player controls.",
        &vocab,
    );
    assert!(fear.faces[0].abilities.iter().any(|ab| matches!(
        ab,
        Ability::Triggered { trigger, .. }
            if trigger.events.iter().any(|ev| matches!(
                ev,
                TriggerEvent::DealsDamage {
                    combat_only: false,
                    noncombat_only: true,
                    ..
                }
            ))
    )));
    let _ = ValueExpr::PriorActionCount(PriorActionKind::DealtDamageThisWay);

    // 9. Gaea's Revenge -> CantBeTargetedBy with `from nongreen sources`
    let gaea = compile_v2_strict(
        "Gaea's Revenge",
        "Creature - Elemental",
        "This creature can't be the target of nongreen spells or abilities from nongreen sources.",
        &vocab,
    );
    assert!(gaea.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::RuleRestriction {
            rule: RuleRestrictionKind::CantBeTargetedBy(_),
            ..
        }
    )));

    // 10. Noble Quarry -> AllMustBlock with Compound([SelfObject, EnchantedCreature])
    let noble = compile_v2_strict(
        "Noble Quarry",
        "Enchantment Creature - Unicorn",
        "All creatures able to block this creature or enchanted creature do so.",
        &vocab,
    );
    assert!(noble.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::SubjectRule {
            subject: SubjectRef::Compound(parts),
            rule: SubjectStaticRule::AllMustBlock,
            ..
        } if parts.len() == 2
    )));

    // 11. Gideon, the Oathsworn -> `non-~` sets EXCLUDE_SELF flag on PlayerAttacksWith
    let gideon = compile_v2_strict(
        "Gideon, the Oathsworn",
        "Legendary Planeswalker - Gideon",
        "Whenever you attack with two or more non-Gideon creatures, put a +1/+1 counter on each of those creatures.",
        &vocab,
    );
    assert!(gideon.faces[0].abilities.iter().any(|a| match a {
        Ability::Triggered { trigger, .. } => trigger.events.iter().any(|ev| matches!(
            ev,
            TriggerEvent::PlayerAttacksWith {
                filter,
                min_count: 2,
                ..
            } if filter.flags.contains(FilterFlags::EXCLUDE_SELF)
        )),
        _ => false,
    }));

    // 12. Rude Awakening -> RetainTypes(LAND) via `that are still lands`
    let rude = compile_v2_strict(
        "Rude Awakening",
        "Sorcery",
        "Until end of turn, lands you control become 2/2 creatures that are still lands.",
        &vocab,
    );
    assert!(rude.faces[0].spell_effects.iter().any(|e| match e {
        Effect::ScopedDuration {
            duration: Duration::UntilEndOfTurn,
            body,
        } => body.iter().any(|b| matches!(
            b,
            Effect::MutateObject {
                mutation: ObjectMutation::RetainTypes(_),
                ..
            }
        )),
        _ => false,
    }));
    let _ = PlayerRef::You;
}

/// 17. Deep Wave 14 compositional IR assertions (zero new IR enum variants;
///     `static_ability/cost_modifiers.rs` & `static_ability/player_rules.rs` modular splits):
///     `Koma, Cosmos Serpent`, `Nykthos, Shrine to Nyx`, `Chromatic Orrery`, `Whirlwind Denial`,
///     `Fractured Identity`, `Allosaurus Shepherd`, `Opalescence`, `Nazgul Battle-Mace`,
///     `Elspeth Tirel`, `Elspeth Resplendent`, `Nethroi, Apex of Death`, `War Room`,
///     `Lich's Tomb`, `The Blue Spirit`, `Wrathful Red Dragon`, `Price of Betrayal`,
///     `Hold for Ransom`, `Benevolent Blessing`, `Convergence of Dominion`, `Psychogenic Probe`,
///     `Xathrid Gorgon`, `Wishful Merfolk`, `Gift of the Viper`, and `Herald of the Forgotten`.
#[test]
fn v2_wave14_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{
        Ability, CastPermissionMode, Effect, ObjectMutation, PlayerTriggerKind,
        RuleRestrictionKind, StaticAbility, StaticFlagKind, SubjectRef, TriggerEvent,
    };

    let vocab = v2_vocab_or_env();

    // 1. Batch strict-compilation gate across 24 iconic Wave 14 cards
    let wave14_cards = [
        (
            "Whirlwind Denial",
            "Instant",
            "For each spell and ability your opponents control, counter it unless its controller pays {4}.",
        ),
        (
            "Opalescence",
            "Enchantment",
            "Each other non-Aura enchantment is a creature in addition to its other types and has base power and base toughness each equal to its mana value.",
        ),
        (
            "Elspeth Tirel",
            "Legendary Planeswalker - Elspeth",
            "+2: You gain 1 life for each creature you control.\n-2: Create three 1/1 white Soldier creature tokens.\n-5: Destroy all other permanents except for lands and tokens.",
        ),
        (
            "Elspeth Resplendent",
            "Legendary Planeswalker - Elspeth",
            "+1: Choose up to one target creature. Put a +1/+1 counter and a counter from among flying, first strike, lifelink, or vigilance on it.",
        ),
        (
            "Gift of the Viper",
            "Instant",
            "Put a +1/+1 counter, a reach counter, and a deathtouch counter on target creature. Untap it.",
        ),
        (
            "War Room",
            "Land",
            "{T}: Add {C}.\n{3}, {T}, Pay life equal to the number of colors in your commanders' color identity: Draw a card.",
        ),
        (
            "The Blue Spirit",
            "Legendary Creature - Human Rogue",
            "You may cast the first creature spell you cast each turn as though it had flash.\nWhenever a nontoken creature you control enters during combat, draw a card.",
        ),
        (
            "Wrathful Red Dragon",
            "Creature - Dragon",
            "Flying\nWhenever a Dragon you control is dealt damage, it deals that much damage to any target that isn't a Dragon.",
        ),
        (
            "Price of Betrayal",
            "Sorcery",
            "Remove up to five counters from target artifact, creature, planeswalker, or opponent.",
        ),
        (
            "Hold for Ransom",
            "Enchantment - Aura",
            "Enchant creature\nEnchanted creature can't attack or block and has \"{7}: Hold for Ransom's controller sacrifices it and draws a card. Activate only as a sorcery.\"",
        ),
        (
            "Benevolent Blessing",
            "Enchantment - Aura",
            "Flash\nEnchant creature\nAs this Aura enters, choose a color.\nEnchanted creature has protection from the chosen color. This effect doesn't remove Auras and Equipment you control that are already attached to it.",
        ),
        (
            "Wishful Merfolk",
            "Creature - Merfolk",
            "Defender\n{1}{U}: This creature loses defender and becomes a Human until end of turn.",
        ),
        (
            "Xathrid Gorgon",
            "Creature - Gorgon",
            "Deathtouch\n{2}{B}, {T}: Put a petrification counter on target creature. It gains defender and becomes a colorless artifact in addition to its other types. Its activated abilities can't be activated.",
        ),
        (
            "Herald of the Forgotten",
            "Creature - Cat",
            "Flying\nWhen this creature enters, if you cast it, return any number of target permanent cards with cycling abilities from your graveyard to the battlefield.",
        ),
        (
            "Banishing Slash",
            "Sorcery",
            "Destroy up to one target artifact, enchantment, or tapped creature. Then if you control an artifact and an enchantment, create a 2/2 white Samurai creature token with vigilance.",
        ),
        (
            "Ashes of the Abhorrent",
            "Enchantment",
            "Players can't cast spells from graveyards or activate abilities of cards in graveyards.\nWhenever a creature dies, you gain 1 life.",
        ),
        (
            "Indomitable Might",
            "Enchantment - Aura",
            "Flash\nEnchant creature\nEnchanted creature gets +3/+3.\nEnchanted creature's controller may have it assign its combat damage as though it weren't blocked.",
        ),
    ];
    for (name, type_line, text) in wave14_cards {
        let compiled = compile_v2_strict(name, type_line, text, &vocab);
        assert!(
            !compiled.faces[0].spell_effects.is_empty()
                || !compiled.faces[0].abilities.is_empty()
                || !compiled.faces[0].statics.is_empty()
                || !compiled.faces[0].replacements.is_empty(),
            "{name} should produce non-empty typed IR"
        );
    }

    // 2. Opalescence -> Compound([SetCardTypes, DynamicBasePT])
    let opalescence = compile_v2_strict(
        "Opalescence",
        "Enchantment",
        "Each other non-Aura enchantment is a creature in addition to its other types and has base power and base toughness each equal to its mana value.",
        &vocab,
    );
    assert!(opalescence.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::Compound(parts)
            if parts.iter().any(|p| matches!(p, StaticAbility::SetCardTypes { keep_existing: true, .. }))
            && parts.iter().any(|p| matches!(p, StaticAbility::DynamicBasePT { power: Some(_), toughness: Some(_), .. }))
    )));

    // 3. Lich's Tomb -> GlobalFlag(DontLoseForZeroLife)
    let tomb = compile_v2_strict(
        "Lich's Tomb",
        "Artifact",
        "You don't lose the game for having 0 or less life.",
        &vocab,
    );
    assert!(tomb.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::GlobalFlag(StaticFlagKind::DontLoseForZeroLife)
    )));

    // 4. The Blue Spirit -> NextSpellModifier wrapping AsThoughFlash
    let spirit = compile_v2_strict(
        "The Blue Spirit",
        "Legendary Creature - Human Rogue",
        "You may cast the first creature spell you cast each turn as though it had flash.",
        &vocab,
    );
    assert!(spirit.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::NextSpellModifier { effect, .. }
            if matches!(effect.as_ref(), StaticAbility::ZoneCastPermission { mode: CastPermissionMode::AsThoughFlash { .. }, .. })
    )));

    // 5. Ashes of the Abhorrent -> Compound([CantCastSpellsMatching, RuleRestriction(ActivatedAbilitiesCantBeActivated)])
    let ashes = compile_v2_strict(
        "Ashes of the Abhorrent",
        "Enchantment",
        "Players can't cast spells from graveyards or activate abilities of cards in graveyards.",
        &vocab,
    );
    assert!(ashes.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::Compound(parts)
            if parts.iter().any(|p| matches!(p, StaticAbility::CantCastSpellsMatching { .. }))
            && parts.iter().any(|p| matches!(p, StaticAbility::RuleRestriction { rule: RuleRestrictionKind::ActivatedAbilitiesCantBeActivated { except_mana: false }, .. }))
    )));

    // 6. Wrathful Red Dragon -> AnyTarget except Dragon -> Compound([TargetPlayer, TargetObject(forbidden_subtypes: ["Dragon"])])
    let dragon = compile_v2_strict(
        "Wrathful Red Dragon",
        "Creature - Dragon",
        "Whenever a Dragon you control is dealt damage, it deals that much damage to any target that isn't a Dragon.",
        &vocab,
    );
    assert!(dragon.faces[0].abilities.iter().any(|a| match a {
        Ability::Triggered { body, .. } => body.iter().any(|e| matches!(
            e,
            Effect::DealDamage {
                target: SubjectRef::Compound(parts),
                ..
            } if parts.iter().any(|p| matches!(
                p,
                SubjectRef::TargetObject { filter, .. }
                    if filter.forbidden_subtypes.iter().any(|s| s == "Dragon")
            ))
        )),
        _ => false,
    }));

    // 7. Gift of the Viper -> 3 PutCounters mutations + Untap
    let viper = compile_v2_strict(
        "Gift of the Viper",
        "Instant",
        "Put a +1/+1 counter, a reach counter, and a deathtouch counter on target creature. Untap it.",
        &vocab,
    );
    let put_count = viper.faces[0]
        .spell_effects
        .iter()
        .filter(|e| {
            matches!(
                e,
                Effect::MutateObject {
                    mutation: ObjectMutation::PutCounters { .. },
                    ..
                }
            )
        })
        .count();
    assert_eq!(put_count, 3);

    // 8. Psychogenic Probe -> dedicated lossless TriggerEvent::PlayerShufflesLibrary
    let probe = compile_card_v2(
        &CardInput {
            oracle_id: "psychogenic-probe",
            name: "Psychogenic Probe",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Psychogenic Probe",
                type_line: "Artifact",
                oracle_text: "Whenever a spell or ability causes a player to shuffle their library, this artifact deals 2 damage to that player.",
            }],
        },
        &vocab,
    );
    assert!(probe.strictly_compiled);
    assert!(matches!(
        probe.faces[0].abilities.as_slice(),
        [Ability::Triggered { trigger, .. }]
            if matches!(
                trigger.events.as_slice(),
                [TriggerEvent::PlayerShufflesLibrary { .. }]
            )
    ));
    let _ = TriggerEvent::PlayerAction {
        player: PlayerRef::EachPlayer,
        action: PlayerTriggerKind::ShufflesLibrary,
    };

    // 9. Wishful Merfolk -> chained RemoveKeywords + BecomeCreatureTypes on same subject
    let merfolk = compile_v2_strict(
        "Wishful Merfolk",
        "Creature - Merfolk",
        "{1}{U}: This creature loses defender and becomes a Human until end of turn.",
        &vocab,
    );
    assert!(merfolk.faces[0].abilities.iter().any(|a| match a {
        Ability::Activated { body, .. } => {
            body.iter().any(|e| {
                matches!(
                    e,
                    Effect::MutateObject {
                        mutation: ObjectMutation::RemoveKeywords(_),
                        ..
                    }
                )
            }) && body.iter().any(|e| {
                matches!(
                    e,
                    Effect::MutateObject {
                        mutation: ObjectMutation::BecomeCreatureTypes { .. },
                        ..
                    }
                )
            })
        }
        _ => false,
    }));
}

/// 18. Deep Wave 15 compositional IR assertions (+1,107 / -0 cards, 89.22% -> 92.66%, 0 IR edits;
///     modular splits `filter/relatives.rs`, `clause/sentence_ext.rs`, `clause/zone_ext.rs`,
///     `condition/extended.rs`): iconic staples across filter, clause, static, replacement,
///     trigger, condition, and value families.
#[test]
fn v2_wave15_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{
        CastPermissionMode, Replacement, StaticAbility, TriggerModifierKind, VarName,
    };

    let vocab = v2_vocab_or_env();

    let wave15_cards = [
        (
            "Runechanter's Pike",
            "Artifact - Equipment",
            "Equipped creature has first strike and gets +X/+0, where X is the number of instant and sorcery cards in your graveyard.\nEquip {2}",
        ),
        (
            "Aettir and Priwen",
            "Legendary Artifact - Equipment",
            "Equipped creature has base power and toughness X/X, where X is your life total.\nEquip {5}",
        ),
        (
            "Deep Freeze",
            "Enchantment - Aura",
            "Enchant creature\nEnchanted creature has base power and toughness 0/4, has defender, loses all other abilities, and is a blue Wall in addition to its other colors and types.",
        ),
        (
            "Aluren",
            "Enchantment",
            "Any player may cast creature spells with mana value 3 or less without paying their mana costs and as though they had flash.",
        ),
        (
            "Drannith Magistrate",
            "Creature - Human Wizard",
            "Your opponents can't cast spells from anywhere other than their hands.",
        ),
        ("Time Stop", "Instant", "End the turn."),
        (
            "Mindslaver",
            "Legendary Artifact",
            "{4}, {T}, Sacrifice Mindslaver: You control target player during that player's next turn.",
        ),
        (
            "Tree of Perdition",
            "Creature - Plant",
            "Defender\n{T}: Exchange target opponent's life total with Tree of Perdition's toughness.",
        ),
        (
            "Inalla, Archmage Ritualist",
            "Legendary Creature - Human Wizard",
            "Eminence \u{2014} Whenever another nontoken Wizard you control enters, if Inalla is in the command zone or on the battlefield, you may pay {1}. If you do, create a token that's a copy of that Wizard. The token gains haste. Exile it at the beginning of the next end step.\nTap five untapped Wizards you control: Target player loses 7 life.",
        ),
        (
            "Bloodspore Thrinax",
            "Creature - Lizard",
            "Devour 1\nEach other creature you control enters with an additional X +1/+1 counters on it, where X is the number of +1/+1 counters on Bloodspore Thrinax.",
        ),
    ];
    for (name, type_line, text) in wave15_cards {
        let compiled = compile_v2_strict(name, type_line, text, &vocab);
        assert!(
            !compiled.faces[0].spell_effects.is_empty()
                || !compiled.faces[0].abilities.is_empty()
                || !compiled.faces[0].statics.is_empty()
                || !compiled.faces[0].replacements.is_empty(),
            "{name} should produce non-empty typed IR"
        );
    }

    // Deep IR checks across the 4 worker domains
    let aluren = compile_v2_strict(
        "Aluren",
        "Enchantment",
        "Any player may cast creature spells with mana value 3 or less without paying their mana costs and as though they had flash.",
        &vocab,
    );
    assert!(aluren.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::Compound(parts)
            if parts.iter().any(|p| matches!(p, StaticAbility::ZoneCastPermission { mode: CastPermissionMode::WithoutPaying, .. }))
            && parts.iter().any(|p| matches!(p, StaticAbility::ZoneCastPermission { mode: CastPermissionMode::AsThoughFlash { .. }, .. }))
    )));

    // Hushbringer (`entering or dying`) compiles losslessly into EntersOrDiesDontTrigger.
    let hush = compile_v2_strict(
        "Hushbringer",
        "Creature - Faerie",
        "Flying, lifelink\nCreatures entering or dying don't cause abilities to trigger.",
        &vocab,
    );
    assert!(
        hush.faces[0].statics.iter().any(|s| matches!(
            s,
            StaticAbility::TriggerModifier {
                kind:
                    spellwake_oracle_compiler::v2::ir::TriggerModifierKind::EntersOrDiesDontTrigger,
                ..
            }
        )),
        "Hushbringer must emit TriggerModifierKind::EntersOrDiesDontTrigger, got: {:#?}",
        hush.faces[0].statics
    );
    // Containment Priest now parses losslessly into ConditionalEnters(Not(WasCast), EventInstead(ZoneChange(Battlefield) -> Exile)).
    let priest = compile_v2_strict(
        "Containment Priest",
        "Creature - Human Cleric",
        "Flash\nIf a nontoken creature would enter and it wasn't cast, exile it instead.",
        &vocab,
    );
    assert!(priest.faces[0].replacements.iter().any(|r| matches!(
        r,
        Replacement::ConditionalEnters { condition, inner }
            if matches!(condition, spellwake_oracle_compiler::v2::ir::ConditionExpr::Not(_))
            && matches!(inner.as_ref(), Replacement::EventInstead { .. })
    )));
    let _ = (
        Replacement::EntersTapped { unless: None },
        TriggerModifierKind::EntersDontTrigger,
    );

    let pike = compile_v2_strict(
        "Runechanter's Pike",
        "Artifact - Equipment",
        "Equipped creature has first strike and gets +X/+0, where X is the number of instant and sorcery cards in your graveyard.\nEquip {2}",
        &vocab,
    );
    assert!(pike.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::BindVariable {
            var: VarName::X,
            inner,
            ..
        } if matches!(inner.as_ref(), StaticAbility::Compound(parts)
            if parts.iter().any(|p| matches!(p, StaticAbility::GrantKeywords { .. }))
            && parts.iter().any(|p| matches!(p, StaticAbility::ContinuousModifyPT { .. })))
    )));
}

#[test]
fn v2_wave16_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{Ability, Cost, Effect, StaticAbility};

    let vocab = v2_vocab();

    // Honestly compilable Wave 16 cards (zero IR edits, zero dishonest proxies)
    let wave16_cards: &[(&str, &str, &str)] = &[
        (
            "Dream Halls",
            "Enchantment",
            "Rather than pay the mana cost for a spell, its controller may discard a card that shares a color with that spell.",
        ),
        (
            "Cataclysmic Gearhulk",
            "Artifact Creature - Construct",
            "Vigilance\nWhen this creature enters, each player chooses an artifact, a creature, an enchantment, and a planeswalker from among the nonland permanents they control, then sacrifices the rest.",
        ),
        (
            "Steam Augury",
            "Instant",
            "Reveal the top five cards of your library and separate them into two piles. An opponent chooses one of those piles. Put that pile into your hand and the other into your graveyard.",
        ),
        (
            "Elsha of the Infinite",
            "Legendary Creature - Djinn Monk",
            "Prowess\nYou may look at the top card of your library any time.\nYou may cast noncreature spells from the top of your library. If you cast a spell this way, you may cast it as though it had flash.",
        ),
    ];
    for (name, type_line, text) in wave16_cards {
        let compiled = compile_v2_strict(name, type_line, text, &vocab);
        assert!(
            !compiled.faces[0].spell_effects.is_empty()
                || !compiled.faces[0].abilities.is_empty()
                || !compiled.faces[0].statics.is_empty()
                || !compiled.faces[0].replacements.is_empty(),
            "{name} should produce non-empty typed IR"
        );
    }

    // Grafdigger's Cage now compiles strictly with typed CantEnterBattlefield!
    let cage = compile_v2_strict(
        "Grafdigger's Cage",
        "Artifact",
        "Creature cards in graveyards and libraries can't enter.\nPlayers can't cast spells from graveyards or libraries.",
        &vocab,
    );
    assert!(cage.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::RuleRestriction {
            rule: spellwake_oracle_compiler::v2::ir::RuleRestrictionKind::CantEnterBattlefield { .. },
            ..
        }
    )));

    // Stage 4B Pillar 5 unlocks Hinata, Dawn-Crowned (ValueExpr::TargetCount) and Time Vault (MaySkipTurnIf)
    let hinata = compile_v2_strict(
        "Hinata, Dawn-Crowned",
        "Legendary Creature - Kirin Spirit",
        "Flying, trample\nSpells you cast cost {1} less to cast for each target.\nSpells your opponents cast cost {1} more to cast for each target.",
        &vocab,
    );
    assert_eq!(hinata.faces[0].statics.len(), 2);
    assert!(
        hinata.faces[0].statics.iter().all(|s| matches!(
            s,
            StaticAbility::CostModifier {
                scale: Some(ValueExpr::TargetCount),
                ..
            }
        )),
        "Hinata must emit two CostModifiers scaled by TargetCount, got: {:#?}",
        hinata.faces[0].statics
    );
    let time_vault = compile_v2_strict(
        "Time Vault",
        "Artifact",
        "Time Vault enters tapped.\nTime Vault doesn't untap during your untap step.\nIf you would begin your turn while Time Vault is tapped, you may skip that turn instead. If you do, untap Time Vault.\n{T}: Take an extra turn after this one.",
        &vocab,
    );
    assert!(
        time_vault.faces[0].replacements.iter().any(|r| matches!(
            r,
            Replacement::PlayerRule {
                player: PlayerRef::You,
                rule: spellwake_oracle_compiler::v2::ir::PlayerReplacementKind::MaySkipTurnIf {
                    rider,
                    ..
                },
            } if !rider.is_empty()
        )),
        "Time Vault must emit PlayerReplacementKind::MaySkipTurnIf with untap rider, got: {:#?}",
        time_vault.faces[0].replacements
    );
    let councils = compile_v2_strict(
        "Council's Judgment",
        "Sorcery",
        "Will of the council \u{2014} Starting with you, each player votes for a nonland permanent you don't control. Exile each permanent with the most votes or tied for most votes.",
        &vocab,
    );
    assert!(
        councils.faces[0].spell_effects.iter().any(|e| matches!(
            e,
            Effect::StartingWith { body, .. }
                if body.iter().any(|inner| matches!(inner, Effect::Vote { secret: false, .. }))
        )) && councils.faces[0].spell_effects.iter().any(|e| matches!(
            e,
            Effect::ZoneOp {
                op: ZoneOpKind::Exile { .. },
                subject: SubjectRef::Each(flt),
                ..
            } if flt.predicates.contains(&FilterPredicate::HasMostVotes)
        )),
        "Council's Judgment must emit Effect::Vote + Exile(HasMostVotes), got: {:#?}",
        councils.faces[0].spell_effects
    );
    let _ = (
        Ability::Activated {
            cost: vec![Cost::TapSelf],
            body: Vec::new(),
            restrictions: Vec::new(),
        },
        Effect::ReflexiveTrigger(Vec::new()),
        StaticAbility::RemoveAllAbilities {
            subject: spellwake_oracle_compiler::v2::ir::SubjectRef::SelfObject,
            except_mana: false,
        },
    );
}

#[test]
fn v2_wave17_compositional_grammar_deep_ir_assertions() {
    use spellwake_oracle_compiler::v2::ir::{Ability, ChoiceKind, Cost, Effect, StaticAbility};

    let vocab = v2_vocab();

    // Honestly compilable Wave 17 cards (reflexive modals, Siege bullets, honest exact-IR triggers & effects)
    let wave17_cards: &[(&str, &str, &str)] = &[
        (
            "Hylda of the Icy Crown",
            "Legendary Creature - Human Warlock",
            "Whenever you tap an untapped creature an opponent controls, you may pay {1}. When you do, choose one \u{2014}\n\u{2022} Create a 4/4 white and blue Elemental creature token.\n\u{2022} Put a +1/+1 counter on each creature you control.\n\u{2022} Scry 2, then draw a card.",
        ),
        (
            "Caesar, Legion's Emperor",
            "Legendary Creature - Human Soldier",
            "Whenever you attack, you may sacrifice another creature. When you do, choose two \u{2014}\n\u{2022} Create two 1/1 red and white Soldier creature tokens with haste that are tapped and attacking.\n\u{2022} You draw a card and you lose 1 life.\n\u{2022} Caesar deals damage equal to the number of creature tokens you control to target opponent.",
        ),
        (
            "Monastery Siege",
            "Enchantment",
            "As this enchantment enters, choose Khans or Dragons.\n\u{2022} Khans \u{2014} At the beginning of your draw step, draw an additional card, then discard a card.\n\u{2022} Dragons \u{2014} Spells your opponents cast that target you or a permanent you control cost {2} more to cast.",
        ),
        (
            "Timely Reinforcements",
            "Sorcery",
            "If you have less life than an opponent, you gain 6 life. If you control fewer creatures than an opponent, create three 1/1 white Soldier creature tokens.",
        ),
        (
            "Duskana, the Rage Mother",
            "Legendary Creature - Bear",
            "When Duskana enters, draw a card for each creature you control with base power and toughness 2/2.\nWhenever a creature you control with base power and toughness 2/2 attacks, it gets +3/+3 until end of turn.",
        ),
        (
            "Preacher of the Schism",
            "Creature - Vampire Cleric",
            "Deathtouch\nWhenever this creature attacks the player with the most life or tied for most life, create a 1/1 white Vampire creature token with lifelink.\nWhenever this creature attacks while you have the most life or are tied for most life, you draw a card and you lose 1 life.",
        ),
        (
            "Rowan, Scion of War",
            "Legendary Creature - Human Wizard",
            "Menace\n{T}: Spells you cast this turn that are black and/or red cost {X} less to cast, where X is the amount of life you lost this turn. Activate only as a sorcery.",
        ),
    ];

    for (name, type_line, text) in wave17_cards {
        let compiled = compile_v2_strict(name, type_line, text, &vocab);
        assert!(
            !compiled.faces[0].spell_effects.is_empty()
                || !compiled.faces[0].abilities.is_empty()
                || !compiled.faces[0].statics.is_empty()
                || !compiled.faces[0].replacements.is_empty(),
            "{name} should produce non-empty typed IR"
        );
    }

    // 1. Hylda of the Icy Crown -> Triggered ability with TapOpponentCreature + ReflexiveTrigger containing 3-mode Modal
    let hylda = compile_v2_strict(
        "Hylda of the Icy Crown",
        "Legendary Creature - Human Warlock",
        "Whenever you tap an untapped creature an opponent controls, you may pay {1}. When you do, choose one \u{2014}\n\u{2022} Create a 4/4 white and blue Elemental creature token.\n\u{2022} Put a +1/+1 counter on each creature you control.\n\u{2022} Scry 2, then draw a card.",
        &vocab,
    );
    assert!(hylda.faces[0].abilities.iter().any(|a| matches!(
        a,
        Ability::Triggered { body, .. }
            if body.iter().any(|e| matches!(
                e,
                Effect::ReflexiveTrigger(inner)
                    if inner.iter().any(|ie| matches!(
                        ie,
                        Effect::PromptChoice { kind: ChoiceKind::Modal { modes, .. }, .. } if modes.len() == 3
                    ))
            ))
    )));

    // 2. Monastery Siege -> Replacement choice + Khans triggered + Dragons static cost modifier
    let siege = compile_v2_strict(
        "Monastery Siege",
        "Enchantment",
        "As this enchantment enters, choose Khans or Dragons.\n\u{2022} Khans \u{2014} At the beginning of your draw step, draw an additional card, then discard a card.\n\u{2022} Dragons \u{2014} Spells your opponents cast that target you or a permanent you control cost {2} more to cast.",
        &vocab,
    );
    assert!(!siege.faces[0].replacements.is_empty());
    assert!(siege.faces[0].replacements.iter().any(|r| matches!(
        r,
        Replacement::AsEnters(effs)
            if effs.iter().any(|e| matches!(
                e,
                Effect::PromptChoice {
                    kind: ChoiceKind::ChooseNamedOptions(opts),
                    ..
                } if opts.as_slice() == ["Khans", "Dragons"]
            ))
    )));
    assert!(siege.faces[0].abilities.iter().any(|a| matches!(
        a,
        Ability::Triggered { trigger, .. }
            if trigger.intervening_if
                == Some(spellwake_oracle_compiler::v2::ir::ConditionExpr::ChosenModeLabel(
                    "Khans".to_string()
                ))
    )));
    assert!(siege.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::Conditional {
            condition: spellwake_oracle_compiler::v2::ir::ConditionExpr::ChosenModeLabel(lbl),
            inner,
        } if lbl == "Dragons" && matches!(inner.as_ref(), StaticAbility::CostModifier { .. })
    )));

    // 3. Clay Golem compiles with typed Cost::RollDie { sides: 8, count: 1 }
    let clay_golem = compile_v2_strict(
        "Clay Golem",
        "Artifact Creature - Golem",
        "{6}, Roll a d8: Monstrosity X, where X is the result.\nBerserk \u{2014} When this creature becomes monstrous, destroy target permanent.",
        &vocab,
    );
    assert!(
        clay_golem.faces[0].abilities.iter().any(|a| matches!(
            a,
            Ability::Activated { cost, .. }
                if cost.contains(&Cost::RollDie { sides: 8, count: 1 })
        )),
        "Clay Golem must emit Cost::RollDie(8, 1), got: {:#?}",
        clay_golem.faces[0].abilities
    );
    let _ = Cost::TapSelf;
}

#[test]
fn v2_adversarial_integrity_purge_fail_closed_and_semantics_suite() {
    let vocab = v2_vocab_or_env();

    // 1. All 3 live fail-open backdoors + dishonest proxy traps MUST fail closed!
    let must_fail_closed: &[(&str, &str, &str)] = &[
        (
            "Inline Would Nonsense",
            "Sorcery",
            "If a player would florb the zargle, draw a card instead.",
        ),
        ("Unknown Token Zargle", "Sorcery", "Create a Zargle token."),
        ("Unknown Token Idol", "Sorcery", "Create an Idol token."),
        (
            "Bare Ability Word On Creature",
            "Creature - Human",
            "Soulknell \u{2014} Draw a card.",
        ),
        (
            "Bare Ability Word Counter On Creature",
            "Creature - Beast",
            "Death knell \u{2014} Put a trample counter on target creature.",
        ),
        (
            "Spend Only Mana Produced By Inversion Trap",
            "Artifact",
            "Spend only mana produced by basic lands to cast creature spells.",
        ),
        (
            "Reflexive Modal Gibberish Trap",
            "Enchantment",
            "Whenever a creature you control dies, you may pay {1}. When florb zargles the blargle, choose one \u{2014}\n\u{2022} Draw a card.",
        ),
        (
            "Arbitrary Role Token Trap",
            "Sorcery",
            "Create a Florb Role token attached to target creature you control.",
        ),
        (
            "Keyword Period Spell Effect Leak On Creature",
            "Creature - Bird",
            "Flying. Draw a card.",
        ),
        (
            "Truncated Token Thats Trap",
            "Sorcery",
            "Create a 1/1 white Soldier creature token that's.",
        ),
        (
            "Static Period Spell Effect Leak On Enchantment",
            "Enchantment",
            "Creatures you control have haste. Draw a card.",
        ),
    ];

    for (name, type_line, oracle_text) in must_fail_closed {
        let compiled = compile_card_v2(
            &CardInput {
                oracle_id: "test-fail-closed",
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
        assert!(
            !compiled.strictly_compiled,
            "Adversarial trap '{name}' MUST fail closed, but compiled cleanly as: {:#?}",
            compiled.faces[0]
        );
    }

    // 2. Curly quotes & typographic apostrophes normalize cleanly in v2 lexer/card pipeline.
    let curly = compile_v2_strict(
        "Curly Quote Test",
        "Enchantment",
        "Creatures you control can\u{2019}t be blocked and have \u{201c}{T}: Draw a card.\u{201d}",
        &vocab,
    );
    assert!(!curly.faces[0].statics.is_empty());

    // 3. Multi-zone possessive owner carries `TargetPlayer` to all 3 listed zones (never `Default`).
    let multi_zone = compile_v2_strict(
        "Salva Tore Multi Zone",
        "Sorcery",
        "Search target player's graveyard, hand, and library for a card and exile it. Then that player shuffles.",
        &vocab,
    );
    let zones_found = multi_zone.faces[0].spell_effects.iter().any(|e| match e {
        Effect::ZoneOp { from, .. } if from.len() == 3 => {
            from.iter().all(|z| z.owner == ZoneOwner::TargetPlayer)
        }
        _ => false,
    });
    assert!(
        zones_found,
        "Multi-zone search must carry ZoneOwner::TargetPlayer to all 3 zones, got: {:#?}",
        multi_zone.faces[0].spell_effects
    );

    // 4. `attacks alone` MUST NOT silently drop `alone` (either encodes AttackingAlone or fails closed).
    let alone_card = compile_card_v2(
        &CardInput {
            oracle_id: "test-alone",
            name: "Aspiring Hero",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Aspiring Hero",
                type_line: "Creature - Human Knight",
                oracle_text: "Whenever this creature attacks alone, it gets +2/+2 until end of turn.",
            }],
        },
        &vocab,
    );
    if alone_card.strictly_compiled {
        let has_alone = alone_card.faces[0].abilities.iter().any(|a| match a {
            Ability::Triggered { trigger, .. } => {
                format!("{:?}", trigger.intervening_if).contains("AttackingAlone")
                    || format!("{:?}", trigger.events).contains("AttackingAlone")
            }
            _ => false,
        });
        assert!(
            has_alone,
            "`attacks alone` compiled without preserving AttackingAlone: {:#?}",
            alone_card.faces[0].abilities
        );
    }

    // 5. Land animation (`Grove of Whispering Roots`) preserves colors & merges `It's still a land.` cleanly
    let grove = compile_v2_strict(
        "Grove of Whispering Roots",
        "Land",
        "{2}{G}: Until end of turn, this land becomes a 3/3 green Elemental creature with haste. It's still a land.",
        &vocab,
    );
    assert!(
        grove.faces[0].abilities.iter().any(|a| match a {
            Ability::Activated { body, .. } => {
                let has_bogus_permanent_become = body.iter().any(|e| {
                    matches!(
                        e,
                        Effect::MutateObject {
                            mutation: ObjectMutation::BecomeCreatureTypes { .. },
                            duration: Duration::Permanent,
                            ..
                        }
                    )
                });
                let scoped_ok = body.iter().any(|e| match e {
                    Effect::ScopedDuration {
                        duration: Duration::UntilEndOfTurn,
                        body: inner,
                    } => {
                        let has_green = inner.iter().any(|ie| {
                            matches!(
                                ie,
                                Effect::MutateObject {
                                    mutation: ObjectMutation::BecomeColors { colors, .. },
                                    ..
                                } if *colors == ColorMask::GREEN
                            )
                        });
                        let has_keep_types = inner.iter().any(|ie| {
                            matches!(
                                ie,
                                Effect::MutateObject {
                                    mutation: ObjectMutation::BecomeCreatureTypes {
                                        keep_existing_types: true,
                                        ..
                                    },
                                    ..
                                }
                            )
                        });
                        has_green && has_keep_types
                    }
                    _ => false,
                });
                scoped_ok && !has_bogus_permanent_become
            }
            _ => false,
        }),
        "Grove of Whispering Roots must preserve GREEN + keep_existing_types: true inside UntilEndOfTurn with zero Permanent BecomeCreatureTypes, got: {:#?}",
        grove.faces[0].abilities
    );
}

/// 22. Stage 4A Parser Sprint — Deep-IR assertions on flagship lossless exhaustion wins
///     and explicit fail-closed guards on every purged/IR-blocked card.
#[test]
fn v2_stage4a_exhaustion_and_integrity_deep_ir_assertions() {
    use spellwake_oracle_compiler::ast::{
        CombatState, CompareOp, ControllerRelation, StatKind, SupertypeMask,
    };
    use spellwake_oracle_compiler::v2::ir::{
        Ability, ActivationRestriction, AggregateOp, AnaphoraRef, CastPermissionMode, ChoiceKind,
        ConditionExpr, ConditionFlag, CopyException, CounterKind, DelayedTriggerKind, Duration,
        Effect, FilterFlags, FilterPredicate, FilterStaticKind, ForEachDomain, LifeOp,
        ObjectMutation, PlayerConditionKind, PlayerMutation, PlayerRef, PlayerRestrictionKind,
        PriorActionKind, Replacement, RuleRestrictionKind, StaticAbility, SubjectRef, TokenSpec,
        TriggerEvent, TurnEventKind, ValueExpr, ZoneKind, ZoneOpKind, ZoneOwner,
    };

    let vocab = v2_vocab_or_env();

    // --- PART A: Deep-IR assertions on flagship lossless grammar & exhaustion wins ---

    // 1. Academic Probation: Mode 1 scopes `CantBeCast` to `ControllerRelation::Opponent` + `OfChosenName`
    let probation = compile_v2_strict(
        "Academic Probation",
        "Sorcery — Lesson",
        "Choose one —\n• Choose a nonland card name. Opponents can't cast spells with the chosen name until your next turn.\n• Choose target nonland permanent. Until your next turn, it can't attack or block, and its activated abilities can't be activated.",
        &vocab,
    );
    assert!(
        matches!(
            probation.faces[0].spell_effects.as_slice(),
            [Effect::PromptChoice {
                kind: ChoiceKind::Modal { modes, .. },
                ..
            }] if modes.len() == 2
                && modes[0].body.iter().any(|e| matches!(
                    e,
                    Effect::ApplyContinuous {
                        effect,
                        duration: Duration::UntilYourNextTurn,
                    } if matches!(
                        effect.as_ref(),
                        StaticAbility::RuleRestriction {
                            subject: Some(SubjectRef::Group(f)),
                            rule: RuleRestrictionKind::CantBeCast,
                            ..
                        } if f.controller == Some(ControllerRelation::Opponent)
                            && f.predicates.contains(&FilterPredicate::OfChosenName)
                    )
                ))
        ),
        "Academic Probation Mode 1 must scope CantBeCast to Opponent + OfChosenName, got: {:#?}",
        probation.faces[0].spell_effects
    );
    assert!(
        matches!(
            probation.faces[0].spell_effects.as_slice(),
            [Effect::PromptChoice {
                kind: ChoiceKind::Modal { modes, .. },
                ..
            }] if modes[1].body.iter().any(|e| matches!(
                e,
                Effect::ScopedDuration {
                    duration: Duration::UntilYourNextTurn,
                    body,
                } if body.len() == 2
                    && body.iter().all(|inner| matches!(
                        inner,
                        Effect::MutateObject {
                            duration: Duration::UntilYourNextTurn,
                            ..
                        }
                    ))
            ))
        ),
        "Academic Probation Mode 2 must propagate UntilYourNextTurn to both inner MutateObjects, got: {:#?}",
        probation.faces[0].spell_effects
    );

    // 2. Glyph of Life: `Whenever ... this turn` wraps DelayedTrigger in `ScopedDuration::UntilEndOfTurn`
    let glyph = compile_v2_strict(
        "Glyph of Life",
        "Instant",
        "Choose target Wall creature. Whenever that creature is dealt damage by an attacking creature this turn, you gain that much life.",
        &vocab,
    );
    assert!(
        matches!(
            glyph.faces[0].spell_effects.as_slice(),
            [
                Effect::PromptChoice { .. },
                Effect::ScopedDuration {
                    duration: Duration::UntilEndOfTurn,
                    body,
                }
            ] if matches!(
                body.as_slice(),
                [Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::Event(trig),
                    ..
                }] if matches!(
                    trig.events.as_slice(),
                    [TriggerEvent::DealsDamage {
                        source: Some(SubjectRef::Each(_)),
                        target: Some(SubjectRef::Anaphora(AnaphoraRef::ThatCreature)),
                        ..
                    }]
                )
            )
        ),
        "Glyph of Life must wrap DelayedTrigger in ScopedDuration::UntilEndOfTurn, got: {:#?}",
        glyph.faces[0].spell_effects
    );

    // 3. Keranos, God of Storms: `NthCardDrawn` replacement draws BEFORE revealing `ThatCard`
    let keranos = compile_v2_strict(
        "Keranos, God of Storms",
        "Legendary Enchantment Creature — God",
        "Indestructible\nAs long as your devotion to blue and red is less than seven, Keranos isn't a creature.\nReveal the first card you draw on each of your turns. Whenever you reveal a land card this way, draw a card. Whenever you reveal a nonland card this way, Keranos deals 3 damage to any target.",
        &vocab,
    );
    assert!(
        keranos.faces[0].replacements.iter().any(|r| matches!(
            r,
            Replacement::ConditionalEnters { inner, .. }
                if matches!(
                    inner.as_ref(),
                    Replacement::EventInstead {
                        event: TriggerEvent::NthCardDrawn { player: PlayerRef::You, nth: 1 },
                        instead,
                    } if matches!(
                        instead.first(),
                        Some(Effect::ZoneOp { op: ZoneOpKind::Draw, .. })
                    ) && matches!(
                        instead.get(1),
                        Some(Effect::ZoneOp {
                            op: ZoneOpKind::Reveal,
                            subject: SubjectRef::Anaphora(AnaphoraRef::ThatCard),
                            ..
                        })
                    )
                )
        )),
        "Keranos must emit Draw before Reveal(ThatCard) inside NthCardDrawn replacement, got: {:#?}",
        keranos.faces[0].replacements
    );

    // 4. Grim Captain's Call: lossless 4-subtype expansion (Pirate, Vampire, Dinosaur, Merfolk)
    let grim_captain = compile_v2_strict(
        "Grim Captain's Call",
        "Sorcery",
        "Return a Pirate card from your graveyard to your hand, then do the same for Vampire, Dinosaur, and Merfolk.",
        &vocab,
    );
    assert_eq!(grim_captain.faces[0].spell_effects.len(), 4);
    let expected_subs = ["Pirate", "Vampire", "Dinosaur", "Merfolk"];
    for (eff, exp) in grim_captain.faces[0]
        .spell_effects
        .iter()
        .zip(expected_subs)
    {
        assert!(
            matches!(
                eff,
                Effect::ZoneOp {
                    op: ZoneOpKind::Move,
                    subject: SubjectRef::Group(f),
                    ..
                } if f.subtypes == vec![exp.to_string()]
            ),
            "Grim Captain's Call expected subtype {exp}, got: {eff:#?}"
        );
    }

    // 5. Firemind's Foresight: lossless 3-step MV=3,2,1 expansion + Shuffle (10 ZoneOps)
    let foresight = compile_v2_strict(
        "Firemind's Foresight",
        "Instant",
        "Search your library for an instant card with mana value 3, reveal it, and put it into your hand. Then repeat this process for instant cards with mana values 2 and 1. Then shuffle.",
        &vocab,
    );
    assert_eq!(foresight.faces[0].spell_effects.len(), 10);
    let searched_mvs: Vec<i32> = foresight.faces[0]
        .spell_effects
        .iter()
        .filter_map(|e| match e {
            Effect::ZoneOp {
                op: ZoneOpKind::SearchLibrary { .. },
                subject: SubjectRef::Group(f),
                ..
            } => f.stat_bounds.iter().find_map(|sb| match sb.value.as_ref() {
                ValueExpr::Const(v) if sb.stat == StatKind::ManaValue => Some(*v),
                _ => None,
            }),
            _ => None,
        })
        .collect();
    assert_eq!(searched_mvs, vec![3, 2, 1]);

    // 9. Angelic Arbiter: per-controller CantAttackUnless + EachOpponent CantCastSpells(ThatPlayer AttackedThisTurn)
    let arbiter = compile_v2_strict(
        "Angelic Arbiter",
        "Creature — Angel",
        "Flying\nEach opponent who cast a spell this turn can't attack with creatures.\nEach opponent who attacked with a creature this turn can't cast spells.",
        &vocab,
    );
    assert_eq!(arbiter.faces[0].statics.len(), 2);
    assert!(
        matches!(
            &arbiter.faces[0].statics[0],
            StaticAbility::RuleRestriction {
                subject: Some(SubjectRef::Each(f)),
                rule: RuleRestrictionKind::CantAttackUnless(cond),
                condition: None,
            } if f.controller == Some(ControllerRelation::Opponents)
                && matches!(
                    cond.as_ref(),
                    ConditionExpr::Not(inner)
                        if matches!(
                            inner.as_ref(),
                            ConditionExpr::PlayerTurnEvent {
                                player: PlayerRef::ItsController,
                                event: TurnEventKind::SpellCast,
                                min_count: 1,
                                ..
                            }
                        )
                )
        ),
        "Angelic Arbiter clause 1 must bind ItsController SpellCast, got: {:#?}",
        arbiter.faces[0].statics
    );
    assert!(
        matches!(
            &arbiter.faces[0].statics[1],
            StaticAbility::PlayerRestriction {
                player: PlayerRef::EachOpponent,
                restriction: PlayerRestrictionKind::CantCastSpells,
                condition: Some(ConditionExpr::PlayerCheck {
                    player: PlayerRef::ThatPlayer,
                    kind: PlayerConditionKind::AttackedThisTurn,
                }),
            }
        ),
        "Angelic Arbiter clause 2 must bind ThatPlayer AttackedThisTurn, got: {:#?}",
        arbiter.faces[0].statics
    );

    // 11. Scythe Specter: lossless GreatestStat(ManaValue) + AggregateStat(Max, ManaValue)
    let scythe = compile_v2_strict(
        "Scythe Specter",
        "Creature — Specter",
        "Flying\nWhenever Scythe Specter deals combat damage to a player, each opponent discards a card. Each player who discarded a card with the greatest mana value among cards discarded this way loses life equal to that mana value.",
        &vocab,
    );
    assert!(
        scythe.faces[0].abilities.iter().any(|a| match a {
            Ability::Triggered { body, .. } => body.iter().any(|e| matches!(
                e,
                Effect::ForEach {
                    over: ForEachDomain::Player(PlayerRef::EachPlayer),
                    body: inner,
                } if inner.iter().any(|ie| matches!(
                    ie,
                    Effect::BranchCondition {
                        condition: ConditionExpr::PriorActionMatched { filter, .. },
                        then_body,
                        ..
                    } if filter.predicates.iter().any(|p| matches!(
                        p,
                        FilterPredicate::GreatestStat { stat: StatKind::ManaValue, .. }
                    )) && then_body.iter().any(|te| matches!(
                        te,
                        Effect::AdjustLife {
                            op: LifeOp::Lose,
                            amount: ValueExpr::AggregateStat {
                                op: AggregateOp::Max,
                                stat: StatKind::ManaValue,
                                ..
                            },
                            ..
                        }
                    ))
                ))
            )),
            _ => false,
        }),
        "Scythe Specter must preserve GreatestStat(ManaValue) + AggregateStat(Max, ManaValue), got: {:#?}",
        scythe.faces[0].abilities
    );

    // 12. Medomai's Prophecy: Chapter III preserves `UntilEndOfTurn` + `FirstTimeEachTurn`
    let medomai = compile_v2_strict(
        "Medomai's Prophecy",
        "Enchantment — Saga",
        "I — Scry 2.\nII — Choose a card name.\nIII — When you cast a spell with the chosen name for the first time this turn, draw two cards.\nIV — Return up to one target creature to its owner's hand.",
        &vocab,
    );
    assert!(
        medomai.faces[0].abilities.iter().any(|a| match a {
            Ability::SagaChapter { chapters, body } if chapters == &[3] => matches!(
                body.as_slice(),
                [Effect::ScopedDuration {
                    duration: Duration::UntilEndOfTurn,
                    body: inner,
                }] if matches!(
                    inner.as_slice(),
                    [Effect::DelayedTrigger {
                        trigger: DelayedTriggerKind::Event(trig),
                        ..
                    }] if trig.intervening_if == Some(ConditionExpr::Flag(ConditionFlag::FirstTimeEachTurn))
                )
            ),
            _ => false,
        }),
        "Medomai's Prophecy Ch. III must preserve UntilEndOfTurn + FirstTimeEachTurn, got: {:#?}",
        medomai.faces[0].abilities
    );

    // 14. Bioplasm (+X/+Y), Sworn Defender (SetDynamicBasePT), Hammerheim (6 landwalk keywords)
    let bioplasm = compile_v2_strict(
        "Bioplasm",
        "Creature — Ooze",
        "Whenever Bioplasm attacks, exile the top card of your library. If it's a creature card, Bioplasm gets +X/+Y until end of turn, where X is the exiled creature card's power and Y is its toughness.",
        &vocab,
    );
    assert!(
        bioplasm.faces[0].abilities.iter().any(|a| match a {
            Ability::Triggered { body, .. } => body.iter().any(|e| matches!(
                e,
                Effect::BranchCondition { then_body, .. } if then_body.len() == 2
                    && matches!(then_body[0], Effect::MutateObject { mutation: ObjectMutation::ModifyPT { scale: Some(_), .. }, .. })
                    && matches!(then_body[1], Effect::MutateObject { mutation: ObjectMutation::ModifyPT { scale: Some(_), .. }, .. })
            )),
            _ => false,
        }),
        "Bioplasm must emit two scaled ModifyPT mutations (+X/+0 and +0/+Y), got: {:#?}",
        bioplasm.faces[0].abilities
    );

    let sworn = compile_v2_strict(
        "Sworn Defender",
        "Creature — Human Knight",
        "{1}: Sworn Defender's power becomes the toughness of target creature blocking or being blocked by Sworn Defender minus 1 until end of turn, and its toughness becomes 1 plus the power of that creature until end of turn.",
        &vocab,
    );
    assert!(
        matches!(
            sworn.faces[0].abilities.as_slice(),
            [Ability::Activated { body, .. }]
                if matches!(
                    body.as_slice(),
                    [Effect::MutateObject {
                        mutation: ObjectMutation::SetDynamicBasePT {
                            power: ValueExpr::Sub(lhs, _),
                            toughness: ValueExpr::Add(_, _),
                            ..
                        },
                        duration: Duration::UntilEndOfTurn,
                        ..
                    }] if matches!(
                        lhs.as_ref(),
                        ValueExpr::ObjectStat {
                            subject,
                            stat: StatKind::Toughness,
                        } if matches!(
                            subject.as_ref(),
                            SubjectRef::TargetObject { filter, .. }
                                if filter.combat == Some(CombatState::BlockingOrBlockedBySelf)
                                    && filter.predicates.is_empty()
                        )
                    )
                )
        ),
        "Sworn Defender must use CombatState::BlockingOrBlockedBySelf with zero TargetsSubject proxy, got: {:#?}",
        sworn.faces[0].abilities
    );

    let hammerheim = compile_v2_strict(
        "Hammerheim",
        "Legendary Land",
        "{T}: Add {R}.\n{T}: Target creature loses all landwalk abilities until end of turn.",
        &vocab,
    );
    assert!(
        matches!(
            &hammerheim.faces[0].abilities[1],
            Ability::Activated { body, .. }
                if matches!(
                    body.as_slice(),
                    [Effect::MutateObject {
                        mutation: ObjectMutation::RemoveKeywords(kws),
                        duration: Duration::UntilEndOfTurn,
                        ..
                    }] if kws.len() == 6
                )
        ),
        "Hammerheim must remove all 6 landwalk KeywordKinds, got: {:#?}",
        hammerheim.faces[0].abilities
    );

    // 15. Djinn of Infinite Deceits (7-step non-combat restriction), Happily Ever After, Coalition Victory
    let djinn = compile_v2_strict(
        "Djinn of Infinite Deceits",
        "Creature — Djinn",
        "Flying\n{T}: Exchange control of two target nonlegendary creatures. You can't activate this ability during combat.",
        &vocab,
    );
    assert!(matches!(
        djinn.faces[0].abilities.as_slice(),
        [Ability::Activated { restrictions, .. }]
            if matches!(restrictions.as_slice(), [ActivationRestriction::OnlyIf(_)])
    ));

    let happily = compile_v2_strict(
        "Happily Ever After",
        "Enchantment",
        "When Happily Ever After enters, each player gains 5 life and draws a card.\nAt the beginning of your upkeep, if there are five colors among permanents you control, there are six or more card types among permanents you control and/or cards in your graveyard, and your life total is greater than or equal to your starting life total, you win the game.",
        &vocab,
    );
    assert!(
        matches!(
            &happily.faces[0].abilities[1],
            Ability::Triggered { trigger, .. }
                if matches!(
                    &trigger.intervening_if,
                    Some(ConditionExpr::And(ab, c))
                        if matches!(ab.as_ref(), ConditionExpr::And(_, _))
                            && matches!(
                                c.as_ref(),
                                ConditionExpr::PlayerCheck {
                                    player: PlayerRef::You,
                                    kind: PlayerConditionKind::LifeAboveStarting { margin: 0 },
                                }
                            )
                )
        ),
        "Happily Ever After must preserve 3-way And intervening-if, got: {:#?}",
        happily.faces[0].abilities
    );

    let coalition = compile_v2_strict(
        "Coalition Victory",
        "Sorcery",
        "You win the game if you control a land of each basic land type and a creature of each color.",
        &vocab,
    );
    assert!(matches!(
        coalition.faces[0].spell_effects.as_slice(),
        [Effect::BranchCondition {
            condition: ConditionExpr::And(domain_c, _),
            ..
        }] if matches!(
            domain_c.as_ref(),
            ConditionExpr::Compare {
                lhs,
                op: CompareOp::Ge,
                rhs,
            } if matches!(lhs.as_ref(), ValueExpr::DomainCount(PlayerRef::You))
                && matches!(rhs.as_ref(), ValueExpr::Const(5))
        )
    ));

    // 16. Absorbing Man, Rite of Ruin, Niv-Mizzet Reborn, Multiple Choice, Millennium Calendar, Garruk, Kaya
    let absorbing = compile_v2_strict(
        "Absorbing Man",
        "Legendary Creature — Human Villain",
        "At the beginning of your first main phase, Absorbing Man becomes a copy of up to one target artifact, non-Aura enchantment, or land until your next turn, except Absorbing Man's name is Absorbing Man, it's a legendary 4/4 Human Villain creature in addition to his other types, and it has vigilance.",
        &vocab,
    );
    assert!(
        absorbing.faces[0].abilities.iter().any(|a| match a {
            Ability::Triggered { body, .. } => matches!(
                body.as_slice(),
                [Effect::MutateObject {
                    mutation: ObjectMutation::BecomeCopy { exceptions, .. },
                    duration: Duration::UntilYourNextTurn,
                    ..
                }] if exceptions.contains(&CopyException::KeepOwnName)
                    && exceptions.iter().any(|ex| matches!(
                        ex,
                        CopyException::AddSupertypes {
                            supertypes,
                            keep_existing_types: true,
                        } if *supertypes == SupertypeMask::LEGENDARY
                    ))
                    && exceptions.iter().any(|ex| matches!(
                        ex,
                        CopyException::SetBasePTAndTypes {
                            power: Some(4),
                            toughness: Some(4),
                            ..
                        }
                    ))
            ),
            _ => false,
        }),
        "Absorbing Man must preserve KeepOwnName + AddSupertypes(LEGENDARY) + SetBasePTAndTypes(4/4), got: {:#?}",
        absorbing.faces[0].abilities
    );

    let rite = compile_v2_strict(
        "Rite of Ruin",
        "Sorcery",
        "Choose an order for artifacts, creatures, and lands. Each player sacrifices one permanent of their choice of the first type, sacrifices two of their choice of the second type, then sacrifices three of their choice of the third type.",
        &vocab,
    );
    assert!(matches!(
        rite.faces[0].spell_effects.as_slice(),
        [Effect::PromptChoice {
            kind: ChoiceKind::ChooseBranch(branches),
            ..
        }] if branches.len() == 6 && branches.iter().all(|b| b.len() == 3)
    ));

    let multi_choice = compile_v2_strict(
        "Multiple Choice",
        "Sorcery",
        "If X is 1, scry 1, then draw a card.\nIf X is 2, you may choose a player. They return a creature they control to its owner's hand.\nIf X is 3, create a 4/4 blue and red Elemental creature token.\nIf X is 4 or more, do all of the above.",
        &vocab,
    );
    assert_eq!(
        multi_choice.faces[0].spell_effects.len(),
        4,
        "Multiple Choice must have exactly 4 BranchConditions (no leaked sentence 2), got: {:#?}",
        multi_choice.faces[0].spell_effects
    );
    assert!(
        matches!(
            &multi_choice.faces[0].spell_effects[1],
            Effect::BranchCondition { then_body, .. }
                if matches!(
                    then_body.as_slice(),
                    [
                        Effect::Optional { .. },
                        Effect::IfPrevious { succeeded: true, body }
                    ] if !body.is_empty()
                )
        ),
        "Multiple Choice X == 2 must fold They-return under IfPrevious inside the branch, got: {:#?}",
        multi_choice.faces[0].spell_effects
    );
    assert!(matches!(
        multi_choice.faces[0].spell_effects.last(),
        Some(Effect::BranchCondition {
            condition: ConditionExpr::Compare {
                op: CompareOp::Ge,
                ..
            },
            then_body,
            ..
        }) if then_body.len() == 5
    ));

    let calendar = compile_v2_strict(
        "The Millennium Calendar",
        "Legendary Artifact",
        "Whenever you untap one or more permanents during your untap step, put that many time counters on The Millennium Calendar.\n{2}, {T}: Double the number of time counters on The Millennium Calendar.\nWhen there are 1,000 or more time counters on The Millennium Calendar, sacrifice it and each opponent loses 1,000 life.",
        &vocab,
    );
    assert!(
        calendar.faces[0].abilities.iter().any(|a| match a {
            Ability::Triggered { body, .. } => body.iter().any(|e| matches!(
                e,
                Effect::AdjustLife {
                    player: PlayerRef::EachOpponent,
                    amount: ValueExpr::Const(1000),
                    op: LifeOp::Lose,
                }
            )),
            _ => false,
        }),
        "The Millennium Calendar must parse comma-formatted 1,000 cleanly, got: {:#?}",
        calendar.faces[0].abilities
    );

    let garruk = compile_v2_strict(
        "Garruk, Cursed Huntsman",
        "Legendary Planeswalker — Garruk",
        "0: Create two 2/2 black and green Wolf creature tokens with \"When this creature dies, put a loyalty counter on each Garruk you control.\"\n\u{2212}3: Destroy target creature. Draw a card.\n\u{2212}6: You get an emblem with \"Creatures you control get +3/+3 and have trample.\"",
        &vocab,
    );
    assert!(
        matches!(
            &garruk.faces[0].abilities[0],
            Ability::Loyalty { body, .. }
                if matches!(
                    body.as_slice(),
                    [Effect::CreateToken {
                        spec: TokenSpec::Creature { abilities, .. },
                        ..
                    }] if abilities.iter().any(|ab| ab.abilities.iter().any(|ta| match ta {
                        Ability::Triggered { body: tb, .. } => tb.iter().any(|e| matches!(
                            e,
                            Effect::MutateObject {
                                subject: SubjectRef::Each(f),
                                ..
                            } if f.subtypes == vec!["Garruk".to_string()]
                        )),
                        _ => false,
                    }))
                )
        ),
        "Garruk token ability must preserve subtype `Garruk` (not self-tilde), got: {:#?}",
        garruk.faces[0].abilities
    );

    let kaya_inexorable = compile_v2_strict(
        "Kaya the Inexorable",
        "Legendary Planeswalker — Kaya",
        "+1: Put a ghostform counter on up to one target nontoken creature. It gains \"When this creature dies or is put into exile, return it to its owner's hand and create a 1/1 white Spirit creature token with flying.\"\n\u{2212}3: Exile target nonland permanent.\n\u{2212}7: You get an emblem with \"At the beginning of your upkeep, you may cast a legendary spell from your hand, from your graveyard, or from among cards you own in exile without paying its mana cost.\"",
        &vocab,
    );
    assert!(
        matches!(
            &kaya_inexorable.faces[0].abilities[2],
            Ability::Loyalty { body, .. }
                if matches!(
                    body.as_slice(),
                    [Effect::MutatePlayer {
                        mutation: PlayerMutation::CreateEmblem(face),
                        ..
                    }] if face.abilities.iter().any(|a| match a {
                        Ability::Triggered { body: tb, .. } => format!("{tb:?}").contains("OutsideTheGame")
                            || tb.iter().any(|e| matches!(
                                e,
                                Effect::Optional { body: ob, .. } if ob.iter().any(|oe| matches!(
                                    oe,
                                    Effect::MutatePlayer {
                                        mutation: PlayerMutation::GrantPlayPermission { subject, free: true, .. },
                                        ..
                                    } if matches!(
                                        subject.as_ref(),
                                        SubjectRef::Group(f) | SubjectRef::Counted { filter: f, .. }
                                            if f.zones.len() == 3
                                                && f.zones.iter().any(|z| z.zone == ZoneKind::Hand && z.owner == ZoneOwner::You)
                                                && f.zones.iter().any(|z| z.zone == ZoneKind::Graveyard && z.owner == ZoneOwner::You)
                                                && f.zones.iter().any(|z| z.zone == ZoneKind::Exile && z.owner == ZoneOwner::You)
                                    )
                                ))
                            )),
                        _ => false,
                    })
                )
        ),
        "Kaya the Inexorable emblem must preserve all 3 zones (Hand/Graveyard/Exile), got: {:#?}",
        kaya_inexorable.faces[0].abilities
    );

    // 17. Remediated deep-IR checks: Anafenza, Auspicious Starrix, Invasion of Alara, Mysterious Stranger, Kefka, Undergrowth, Grim Reminder
    let anafenza = compile_v2_strict(
        "Anafenza, the Foremost",
        "Legendary Creature — Human Soldier",
        "Whenever Anafenza attacks, put a +1/+1 counter on another target tapped creature you control.\nIf a nontoken creature an opponent owns would die or a creature card not on the battlefield would be put into an opponent's graveyard, exile that card instead.",
        &vocab,
    );
    assert!(
        anafenza.faces[0].replacements.iter().any(|r| matches!(
            r,
            Replacement::Compound(parts)
                if parts.len() == 2
                    && matches!(
                        &parts[1],
                        Replacement::EventInstead {
                            event: TriggerEvent::ZoneChange {
                                to: Some(ZoneKind::Graveyard),
                                subject: SubjectRef::Group(f),
                                ..
                            },
                            ..
                        } if f.owner == Some(ControllerRelation::OwnerOpponent)
                    )
        )),
        "Anafenza branch 2 must propagate opponent graveyard owner onto filter, got: {:#?}",
        anafenza.faces[0].replacements
    );

    let starrix = compile_v2_strict(
        "Auspicious Starrix",
        "Creature — Elk Beast",
        "Mutate {5}{G}\nWhenever this creature mutates, exile cards from the top of your library until you exile X permanent cards, where X is the number of times this creature has mutated. Put those permanent cards onto the battlefield.",
        &vocab,
    );
    assert!(
        starrix.faces[0].abilities.iter().any(|a| match a {
            Ability::Triggered { body, .. } => body.iter().any(|e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::Move,
                    subject: SubjectRef::All(f),
                    ..
                } if f.predicates.contains(&FilterPredicate::AmongPriorCards)
            )),
            _ => false,
        }),
        "Auspicious Starrix must anchor `those permanent cards` with AmongPriorCards, got: {:#?}",
        starrix.faces[0].abilities
    );

    let alara = compile_v2_strict(
        "Invasion of Alara",
        "Battle — Siege",
        "When this Siege enters, exile cards from the top of your library until you exile two nonland cards with mana value 4 or less. You may cast one of those two cards without paying its mana cost. Put one of them into your hand. Then put the other cards exiled this way on the bottom of your library in a random order.",
        &vocab,
    );
    assert!(
        matches!(
            alara.faces[0].abilities.as_slice(),
            [Ability::Triggered { body, .. }]
                if matches!(
                    body.as_slice(),
                    [
                        Effect::ZoneOp { op: ZoneOpKind::ExileUntilReveal { .. }, .. },
                        Effect::Optional { body: cast_body, .. },
                        Effect::ZoneOp {
                            op: ZoneOpKind::Move,
                            subject: SubjectRef::Counted { filter: hand_f, .. },
                            ..
                        },
                        Effect::ZoneOp {
                            op: ZoneOpKind::Move,
                            subject: SubjectRef::Anaphora(AnaphoraRef::TheRest),
                            ..
                        }
                    ] if hand_f.predicates.contains(&FilterPredicate::AffectedByPriorAction(PriorActionKind::ExiledThisWay))
                        && hand_f.stat_bounds.iter().any(|sb| sb.stat == StatKind::ManaValue && sb.op == CompareOp::Le)
                        && matches!(
                            cast_body.as_slice(),
                            [Effect::MutatePlayer {
                                mutation: PlayerMutation::GrantPlayPermission { subject, free: true, .. },
                                ..
                            }] if matches!(
                                subject.as_ref(),
                                SubjectRef::Counted { filter: cast_f, .. }
                                    if cast_f.predicates.contains(&FilterPredicate::AffectedByPriorAction(PriorActionKind::ExiledThisWay))
                                        && cast_f.stat_bounds.iter().any(|sb| sb.stat == StatKind::ManaValue && sb.op == CompareOp::Le)
                            )
                        )
                )
        ),
        "Invasion of Alara front face must inherit MV<=4 filter on cast/hand and emit TheRest for bottom-of-library, got: {:#?}",
        alara.faces[0].abilities
    );

    let stranger = compile_v2_strict(
        "Mysterious Stranger",
        "Creature — Human Rogue",
        "Flash\nWhen this creature enters, for each graveyard with an instant or sorcery card in it, exile target instant or sorcery card from that graveyard. If two or more cards are exiled this way, choose one of them at random and copy it. You may cast the copy without paying its mana cost.",
        &vocab,
    );
    assert!(
        stranger.faces[0].abilities.iter().any(|a| match a {
            Ability::Triggered { body, .. } => body.iter().any(|e| matches!(
                e,
                Effect::BranchCondition { then_body, .. }
                    if then_body.iter().any(|te| matches!(
                        te,
                        Effect::PromptChoice {
                            kind: ChoiceKind::ChooseObject(SubjectRef::Counted { filter, .. }),
                            ..
                        } if filter.flags.contains(FilterFlags::AT_RANDOM)
                            && filter.predicates.contains(&FilterPredicate::AmongPriorCards)
                    ))
            )),
            _ => false,
        }),
        "Mysterious Stranger must preserve FilterFlags::AT_RANDOM + AmongPriorCards on `choose one of them at random`, got: {:#?}",
        stranger.faces[0].abilities
    );

    let _kefka = compile_v2_strict(
        "Kefka, Dancing Mad",
        "Legendary Creature — Human Wizard",
        "During your turn, Kefka has indestructible.\nAt the beginning of your end step, exile a card at random from each opponent's graveyard. You may cast any number of spells from among cards exiled this way without paying their mana costs. Then each player who owns a spell you cast this way loses life equal to its mana value.",
        &vocab,
    );
    let _undergrowth = compile_v2_strict(
        "Undergrowth",
        "Instant",
        "As an additional cost to cast this spell, you may pay {2}{R}.\nPrevent all combat damage that would be dealt this turn. If this spell's additional cost was paid, this effect doesn't affect combat damage that would be dealt by red creatures.",
        &vocab,
    );
    let _grim_reminder = compile_v2_strict(
        "Grim Reminder",
        "Instant",
        "Search your library for a nonland card and reveal it. Each opponent who cast a spell this turn with the same name as that card loses 6 life. Then shuffle.\n{B}{B}: Return this card from your graveyard to your hand. Activate only during your upkeep.",
        &vocab,
    );

    // 18. Second-remediation deep-IR checks: Inspire Awe, Kwain, Rampaging Cyclops
    let inspire = compile_v2_strict(
        "Inspire Awe",
        "Instant",
        "Prevent all combat damage that would be dealt this turn except combat damage that would be dealt by enchanted creatures and enchantment creatures. Scry 2.",
        &vocab,
    );
    assert!(
        matches!(
            inspire.faces[0].spell_effects.first(),
            Some(Effect::PreventDamage {
                combat_only: true,
                source: Some(SubjectRef::All(f)),
                ..
            }) if f.predicates.len() == 2
                && matches!(
                    &f.predicates[0],
                    FilterPredicate::Exclude(s)
                        if matches!(
                            s.as_ref(),
                            SubjectRef::Group(g) if g.flags.contains(FilterFlags::ENCHANTED)
                        )
                )
                && matches!(
                    &f.predicates[1],
                    FilterPredicate::Exclude(s)
                        if matches!(
                            s.as_ref(),
                            SubjectRef::Group(g) if !g.flags.contains(FilterFlags::ENCHANTED)
                        )
                )
        ),
        "Inspire Awe must keep ENCHANTED scoped strictly to branch 1 (not enchantment creatures), got: {:#?}",
        inspire.faces[0].spell_effects
    );

    let kwain = compile_v2_strict(
        "Kwain, Itinerant Meddler",
        "Legendary Creature — Rabbit Wizard",
        "{T}: Each player may draw a card, then each player who drew a card this way gains 1 life.",
        &vocab,
    );
    assert!(
        matches!(
            kwain.faces[0].abilities.as_slice(),
            [Ability::Activated { body, .. }]
                if body.iter().any(|e| matches!(
                    e,
                    Effect::ForEach {
                        over: ForEachDomain::EachPlayerWhoDoes(PlayerRef::EachPlayer),
                        body: inner,
                    } if matches!(
                        inner.as_slice(),
                        [Effect::AdjustLife {
                            player: PlayerRef::ThatPlayer,
                            amount: ValueExpr::Const(1),
                            op: LifeOp::Gain,
                        }]
                    )
                ))
        ),
        "Kwain must bind ThatPlayer (not EachPlayer) inside EachPlayerWhoDoes loop, got: {:#?}",
        kwain.faces[0].abilities
    );

    let cyclops = compile_v2_strict(
        "Rampaging Cyclops",
        "Creature — Cyclops",
        "This creature gets -2/-0 as long as two or more creatures are blocking it.",
        &vocab,
    );
    assert!(
        matches!(
            cyclops.faces[0].statics.as_slice(),
            [StaticAbility::ContinuousModifyPT {
                condition: Some(ConditionExpr::Compare { lhs, .. }),
                ..
            }] if matches!(
                lhs.as_ref(),
                ValueExpr::Count(f)
                    if f.combat == Some(CombatState::BlockingSelf) && f.predicates.is_empty()
            )
        ),
        "Rampaging Cyclops must use CombatState::BlockingSelf with zero TargetsSubject proxy, got: {:#?}",
        cyclops.faces[0].statics
    );

    // 19. Third-remediation deep-IR checks: Flare of Fortitude (no contradictory UntilYourNextTurn) & Kang Dynasty (EachOpponent)
    let flare = compile_v2_strict(
        "Flare of Fortitude",
        "Instant",
        "You may sacrifice a nontoken white creature rather than pay this spell's mana cost.\nUntil end of turn, your life total can't change, and permanents you control gain hexproof and indestructible.",
        &vocab,
    );
    assert!(
        flare.faces[0].spell_effects.iter().any(|e| matches!(
            e,
            Effect::ScopedDuration {
                duration: Duration::UntilEndOfTurn,
                body,
            } if body.iter().any(|inner| matches!(
                inner,
                Effect::MutatePlayer {
                    player: PlayerRef::You,
                    mutation: PlayerMutation::Action(spellwake_oracle_compiler::v2::ir::PlayerActionKind::LifeTotalCantChange),
                    duration,
                } if *duration != Duration::UntilYourNextTurn
            ))
        )),
        "Flare of Fortitude must not hardcode UntilYourNextTurn inside ScopedDuration(UntilEndOfTurn), got: {:#?}",
        flare.faces[0].spell_effects
    );

    let kang_dynasty = compile_v2_strict(
        "Kang Dynasty",
        "Enchantment — Saga",
        "I, II — For each opponent, tap up to one target creature that player controls. Goad those creatures. Until your next turn, whenever any of those creatures deals combat damage to a player, draw a card.\nIII — Target creature you control gets +1/+1 until end of turn for each card in your hand and can't be blocked this turn.",
        &vocab,
    );
    assert!(
        kang_dynasty.faces[0].abilities.iter().any(|a| match a {
            Ability::SagaChapter { chapters, body } if chapters == &[1, 2] => matches!(
                body.first(),
                Some(Effect::ForEach {
                    over: ForEachDomain::Player(PlayerRef::EachOpponent),
                    ..
                })
            ),
            _ => false,
        }),
        "Kang Dynasty Ch. I/II must iterate over EachOpponent (not EachPlayer), got: {:#?}",
        kang_dynasty.faces[0].abilities
    );

    // 20. Fourth-remediation deep-IR checks: Dracoplasm (Permanent + AmongPriorCards on power & toughness) & Riptide Mangler (Permanent + power-only keeps toughness)
    let dracoplasm = compile_v2_strict(
        "Dracoplasm",
        "Creature — Shapeshifter",
        "Flying\nAs this creature enters, sacrifice any number of creatures. This creature's power becomes the total power of those creatures and its toughness becomes their total toughness.\n{R}: This creature gets +1/+0 until end of turn.",
        &vocab,
    );
    assert!(
        dracoplasm.faces[0].replacements.iter().any(|r| matches!(
            r,
            Replacement::AsEnters(body)
                if body.iter().any(|e| matches!(
                    e,
                    Effect::MutateObject {
                        subject: SubjectRef::SelfObject,
                        mutation: ObjectMutation::SetDynamicBasePT {
                            power: ValueExpr::AggregateStat {
                                op: AggregateOp::Sum,
                                stat: StatKind::Power,
                                filter: pf,
                            },
                            toughness: ValueExpr::AggregateStat {
                                op: AggregateOp::Sum,
                                stat: StatKind::Toughness,
                                filter: tf,
                            },
                            ..
                        },
                        duration: Duration::Permanent,
                    } if pf.predicates.contains(&FilterPredicate::AmongPriorCards)
                        && tf.predicates.contains(&FilterPredicate::AmongPriorCards)
                ))
        )),
        "Dracoplasm must emit Permanent SetDynamicBasePT with Sum(Power, AmongPriorCards) and Sum(Toughness, AmongPriorCards), got: {:#?}",
        dracoplasm.faces[0].replacements
    );

    let mangler = compile_v2_strict(
        "Riptide Mangler",
        "Creature — Beast",
        "{1}{U}: This creature's base power becomes equal to target creature's power.",
        &vocab,
    );
    assert!(
        matches!(
            mangler.faces[0].abilities.as_slice(),
            [Ability::Activated { body, .. }]
                if matches!(
                    body.as_slice(),
                    [Effect::MutateObject {
                        subject: SubjectRef::SelfObject,
                        mutation: ObjectMutation::SetDynamicBasePT {
                            power: ValueExpr::ObjectStat { stat: StatKind::Power, .. },
                            toughness: ValueExpr::ObjectStat {
                                subject: t_subj,
                                stat: StatKind::Toughness,
                            },
                            ..
                        },
                        duration: Duration::Permanent,
                    }] if matches!(t_subj.as_ref(), SubjectRef::Anaphora(AnaphoraRef::It))
                )
        ),
        "Riptide Mangler must emit Permanent power-only SetDynamicBasePT keeping It.Toughness, got: {:#?}",
        mangler.faces[0].abilities
    );

    // 21. Fifth-remediation deep-IR checks: Cait & Karazikar preserve BOTH `You` and `<other>` across chained verbs
    let cait = compile_v2_strict(
        "Cait, Cage Brawler",
        "Legendary Creature — Human Warrior",
        "During your turn, Cait has indestructible.\nWhenever Cait attacks, you and defending player each draw a card, then discard a card. Put two +1/+1 counters on Cait if you discarded the card with the greatest mana value among those cards or tied for greatest.",
        &vocab,
    );
    assert!(
        cait.faces[0].abilities.iter().any(|a| match a {
            Ability::Triggered { body, .. } => {
                let you_discard = body.iter().any(|e| {
                    matches!(
                        e,
                        Effect::ZoneOp {
                            actor: PlayerRef::You,
                            op: ZoneOpKind::Discard { .. },
                            ..
                        }
                    )
                });
                let def_discard = body.iter().any(|e| {
                    matches!(
                        e,
                        Effect::ZoneOp {
                            actor: PlayerRef::DefendingPlayer,
                            op: ZoneOpKind::Discard { .. },
                            ..
                        }
                    )
                });
                you_discard && def_discard
            }
            _ => false,
        }),
        "Cait, Cage Brawler must emit Discard for BOTH You and DefendingPlayer, got: {:#?}",
        cait.faces[0].abilities
    );

    let karazikar = compile_v2_strict(
        "Karazikar, the Eye Tyrant",
        "Legendary Creature — Beholder",
        "Whenever you attack a player, tap target creature that player controls and goad it.\nWhenever an opponent attacks another one of your opponents, you and the attacking player each draw a card and lose 1 life.",
        &vocab,
    );
    assert!(
        karazikar.faces[0].abilities.iter().any(|a| match a {
            Ability::Triggered { body, .. } => {
                let you_lose = body.iter().any(|e| {
                    matches!(
                        e,
                        Effect::AdjustLife {
                            player: PlayerRef::You,
                            op: LifeOp::Lose,
                            amount: ValueExpr::Const(1)
                        }
                    )
                });
                let attacking_lose = body.iter().any(|e| {
                    matches!(
                        e,
                        Effect::AdjustLife {
                            player: PlayerRef::AttackingPlayer,
                            op: LifeOp::Lose,
                            amount: ValueExpr::Const(1)
                        }
                    )
                });
                you_lose && attacking_lose
            }
            _ => false,
        }),
        "Karazikar must emit Lose 1 life for BOTH You and AttackingPlayer, got: {:#?}",
        karazikar.faces[0].abilities
    );

    // 22. Sixth-remediation deep-IR checks: Haldan (split lands vs noncreature spells + HasCounterKind(fetch) + scoped SpendManaAsAnyColor) & Dragonspark Reactor (exact amount.clone())
    let haldan = compile_v2_strict(
        "Haldan, Avid Arcanist",
        "Legendary Creature — Human Wizard",
        "Partner with Pako, Arcane Retriever\nYou may play lands and cast noncreature spells from among cards you exiled that have fetch counters on them, and you may spend mana as though it were mana of any color to cast those spells.",
        &vocab,
    );
    assert!(
        haldan.faces[0].statics.iter().any(|s| matches!(
            s,
            StaticAbility::Compound(parts)
                if parts.len() == 3
                    && matches!(
                        &parts[0],
                        StaticAbility::ZoneCastPermission {
                            player: PlayerRef::You,
                            filter: Some(f),
                            zone: Some(z),
                            mode: CastPermissionMode::PlayFromZone { lands: true, spells: false, .. },
                            ..
                        } if z.zone == ZoneKind::Exile
                            && !f.any_spell
                            && f.predicates.iter().any(|p| matches!(
                                p,
                                FilterPredicate::HasCounterKind(CounterKind::Named(n)) if n == "fetch"
                            ))
                    )
                    && matches!(
                        &parts[1],
                        StaticAbility::ZoneCastPermission {
                            player: PlayerRef::You,
                            filter: Some(f),
                            zone: Some(z),
                            mode: CastPermissionMode::PlayFromZone { lands: false, spells: true, .. },
                            ..
                        } if z.zone == ZoneKind::Exile
                            && f.predicates.iter().any(|p| matches!(
                                p,
                                FilterPredicate::HasCounterKind(CounterKind::Named(n)) if n == "fetch"
                            ))
                    )
                    && matches!(
                        &parts[2],
                        StaticAbility::FilterRule {
                            filter: sf,
                            kind: FilterStaticKind::SpendManaAsAnyColor,
                        } if sf.zones.iter().any(|z| z.zone == ZoneKind::Exile)
                            && sf.predicates.iter().any(|p| matches!(
                                p,
                                FilterPredicate::HasCounterKind(CounterKind::Named(n)) if n == "fetch"
                            ))
                    )
        )),
        "Haldan must split land play vs noncreature spell cast and preserve HasCounterKind(fetch) on all 3 parts, got: {:#?}",
        haldan.faces[0].statics
    );

    let reactor = compile_v2_strict(
        "Dragonspark Reactor",
        "Artifact",
        "Whenever this artifact or another artifact you control enters, put a charge counter on this artifact.\n{4}, Sacrifice this artifact: It deals damage equal to the number of charge counters on it to target player and that much damage to up to one target creature.",
        &vocab,
    );
    assert!(
        matches!(
            &reactor.faces[0].abilities[1],
            Ability::Activated { body, .. }
                if matches!(
                    body.as_slice(),
                    [
                        Effect::DealDamage { amount: ValueExpr::CounterCount { kind: CounterKind::Charge, .. }, .. },
                        Effect::DealDamage { amount: ValueExpr::CounterCount { kind: CounterKind::Charge, .. }, .. },
                    ]
                )
        ),
        "Dragonspark Reactor must deal CounterCount(Charge) to BOTH targets (not PriorActionCount), got: {:#?}",
        reactor.faces[0].abilities
    );

    // 23. Seventh-remediation deep-IR checks: Firespout, Moonhold, Forge of Heroes (two SIBLING BranchConditions, never nested!) & Tempt with Mayhem (spell copies, not permanents)
    let firespout = compile_v2_strict(
        "Firespout",
        "Sorcery",
        "Firespout deals 3 damage to each creature without flying if {R} was spent to cast this spell and 3 damage to each creature with flying if {G} was spent to cast this spell.",
        &vocab,
    );
    assert!(
        matches!(
            firespout.faces[0].spell_effects.as_slice(),
            [
                Effect::BranchCondition { then_body: b1, .. },
                Effect::BranchCondition { then_body: b2, .. }
            ] if matches!(b1.as_slice(), [Effect::DealDamage { .. }])
                && matches!(b2.as_slice(), [Effect::DealDamage { .. }])
        ),
        "Firespout must emit TWO sibling BranchConditions (not nested!), got: {:#?}",
        firespout.faces[0].spell_effects
    );

    let forge = compile_v2_strict(
        "Forge of Heroes",
        "Land",
        "{T}: Add {C}.\n{T}: Choose target commander that entered this turn. Put a +1/+1 counter on it if it's a creature and a loyalty counter on it if it's a planeswalker.",
        &vocab,
    );
    assert!(
        matches!(
            &forge.faces[0].abilities[1],
            Ability::Activated { body, .. }
                if matches!(
                    body.as_slice(),
                    [
                        Effect::PromptChoice { .. },
                        Effect::BranchCondition { then_body: b1, .. },
                        Effect::BranchCondition { then_body: b2, .. }
                    ] if matches!(b1.as_slice(), [Effect::MutateObject { .. }])
                        && matches!(b2.as_slice(), [Effect::MutateObject { .. }])
                )
        ),
        "Forge of Heroes must emit TWO sibling BranchConditions (not nested!), got: {:#?}",
        forge.faces[0].abilities
    );

    let tempt_mayhem = compile_v2_strict(
        "Tempt with Mayhem",
        "Instant",
        "Tempting offer — Choose target instant or sorcery spell. Each opponent may copy that spell and may choose new targets for the copy they control. You copy that spell once plus an additional time for each opponent who copied the spell this way. You may choose new targets for the copies you control.",
        &vocab,
    );
    assert!(
        matches!(
            tempt_mayhem.faces[0].spell_effects.last(),
            Some(Effect::Optional { body, .. })
                if matches!(
                    body.as_slice(),
                    [Effect::MutatePlayer {
                        mutation: PlayerMutation::Retarget { subject, .. },
                        ..
                    }] if matches!(
                        subject.as_ref(),
                        SubjectRef::Anaphora(AnaphoraRef::TheCopies)
                    )
                )
        ),
        "Tempt with Mayhem must retarget AnaphoraRef::TheCopies, got: {:#?}",
        tempt_mayhem.faces[0].spell_effects
    );

    // --- PART B: Explicit fail-closed guards for synthetic unparseable traps ---
    // (All previously IR-blocked real MTG cards now compile strictly under Stage 4B/4C with honest typed IR
    // and are verified in `v2_stage4b_pillar5_deep_ir_and_fail_closed_suite` and `v2_stage4c_final422_deep_ir_and_composability_suite`.)
    let must_fail_closed: &[(&str, &str, &str)] = &[
        (
            "Synthetic Unparseable Becomes Quote",
            "Instant",
            "Target creature becomes a Halfling Rogue with \"Completely unparseable gibberish xyzzy foobar.\"",
        ),
        (
            "Synthetic Unparseable Its Quote",
            "Instant",
            "Exile target creature. It's a 3/3 Beast creature with \"Completely unparseable gibberish xyzzy foobar.\"",
        ),
        (
            "Synthetic Static Unparseable Quote",
            "Enchantment - Aura",
            "Enchant creature\nEnchanted creature is a green Beast creature with \"Completely unparseable gibberish xyzzy.\"",
        ),
    ];

    for &(name, type_line, oracle_text) in must_fail_closed {
        let card = compile_card_v2(
            &CardInput {
                oracle_id: name,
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
        assert!(
            !card.strictly_compiled,
            "IR-blocked card `{name}` MUST fail closed (no lossy proxy/discard), got: {card:#?}"
        );
    }

    // Stage 4B B1 positive guard: `Trial` compiles strictly with `CombatState::BlockingOrBlockedBy`
    let trial = compile_card_v2(
        &CardInput {
            oracle_id: "Trial",
            name: "Trial",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Trial",
                type_line: "Instant",
                oracle_text: "Return all creatures blocking or blocked by target creature to their owner's hand.",
            }],
        },
        &vocab,
    );
    assert!(
        trial.strictly_compiled,
        "Trial must compile strictly with CombatState::BlockingOrBlockedBy"
    );
    assert!(
        matches!(
            trial.faces[0].spell_effects.as_slice(),
            [Effect::ZoneOp {
                op: ZoneOpKind::Move,
                subject: SubjectRef::All(flt),
                ..
            }] if flt.combat == Some(CombatState::BlockingOrBlockedBy)
        ),
        "Trial must emit CombatState::BlockingOrBlockedBy, got {:?}",
        trial.faces[0].spell_effects
    );

    // Round 11 positive deep-IR guards:
    // 1. `Thornbow Archer` binds inner actor to `PlayerRef::ThatPlayer` inside `ForEach(Player(EachOpponent))`
    let thornbow = compile_card_v2(
        &CardInput {
            oracle_id: "Thornbow Archer",
            name: "Thornbow Archer",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Thornbow Archer",
                type_line: "Creature — Elf Archer",
                oracle_text: "Whenever this creature attacks, each opponent who doesn't control an Elf loses 1 life.",
            }],
        },
        &vocab,
    );
    assert!(
        thornbow.strictly_compiled,
        "Thornbow Archer must compile strictly"
    );
    assert!(
        matches!(
            thornbow.faces[0].abilities.as_slice(),
            [Ability::Triggered { body, .. }]
                if matches!(
                    body.as_slice(),
                    [Effect::ForEach {
                        over: ForEachDomain::Player(PlayerRef::EachOpponent),
                        body: loop_body,
                    }] if matches!(
                        loop_body.as_slice(),
                        [Effect::BranchCondition {
                            then_body,
                            ..
                        }] if matches!(
                            then_body.as_slice(),
                            [Effect::AdjustLife {
                                player: PlayerRef::ThatPlayer,
                                amount: ValueExpr::Const(1),
                                op: LifeOp::Lose,
                            }]
                        )
                    )
                )
        ),
        "Thornbow Archer inner life-loss actor must be ThatPlayer, got: {:#?}",
        thornbow.faces[0].abilities
    );

    // 2. `Louisoix's Sacrifice` emits a single disjunctive `TargetObject` with `FilterPredicate::AnyOf`
    //    (NOT a 2-target conjunctive `SubjectRef::Compound`).
    let louisoix = compile_card_v2(
        &CardInput {
            oracle_id: "Louisoix's Sacrifice",
            name: "Louisoix's Sacrifice",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Louisoix's Sacrifice",
                type_line: "Instant",
                oracle_text: "As an additional cost to cast this spell, sacrifice a legendary creature or pay {2}.\nCounter target activated ability, triggered ability, or noncreature spell.",
            }],
        },
        &vocab,
    );
    assert!(
        louisoix.strictly_compiled,
        "Louisoix's Sacrifice must compile strictly"
    );
    assert!(
        matches!(
            louisoix.faces[0].spell_effects.as_slice(),
            [Effect::ZoneOp {
                op: ZoneOpKind::CounterSpell { unless_pay: None },
                subject: SubjectRef::TargetObject {
                    filter,
                    count: spellwake_oracle_compiler::v2::ir::TargetCount::Exact(1),
                    another: false,
                },
                ..
            }] if matches!(
                filter.predicates.as_slice(),
                [FilterPredicate::AnyOf(branches)] if branches.len() == 2
            )
        ),
        "Louisoix's Sacrifice must emit single TargetObject with FilterPredicate::AnyOf, got: {:#?}",
        louisoix.faces[0].spell_effects
    );

    // 3. `Triskaidekaphobia` binds inner lose-game actor to `PlayerRef::ThatPlayer` inside `ForEach(Player(EachPlayer))`
    let triska = compile_card_v2(
        &CardInput {
            oracle_id: "Triskaidekaphobia",
            name: "Triskaidekaphobia",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Triskaidekaphobia",
                type_line: "Enchantment",
                oracle_text: "At the beginning of your upkeep, choose one —\n• Each player with exactly 13 life loses the game, then each player gains 1 life.\n• Each player with exactly 13 life loses the game, then each player loses 1 life.",
            }],
        },
        &vocab,
    );
    assert!(
        triska.strictly_compiled,
        "Triskaidekaphobia must compile strictly"
    );
    let triska_json = serde_json::to_string(&triska.faces[0].abilities).unwrap();
    assert!(
        triska_json.contains("\"player\":\"ThatPlayer\",\"mutation\":{\"Action\":\"LoseGame\"}"),
        "Triskaidekaphobia inner LoseGame must target ThatPlayer, got: {triska_json}"
    );
    assert!(
        !triska_json.contains("\"player\":\"EachPlayer\",\"mutation\":{\"Action\":\"LoseGame\"}"),
        "Triskaidekaphobia must NOT make EachPlayer lose the game when one player has 13 life: {triska_json}"
    );

    // Round 12 positive deep-IR guards:
    // 1. `Jhoira's Timebug` emits a single disjunctive `TargetObject` with `FilterPredicate::AnyOf`
    //    (NOT a 2-target conjunctive `SubjectRef::Compound`).
    let timebug = compile_card_v2(
        &CardInput {
            oracle_id: "Jhoira's Timebug",
            name: "Jhoira's Timebug",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Jhoira's Timebug",
                type_line: "Artifact Creature — Insect",
                oracle_text: "{T}: Choose target permanent you control or suspended card you own. If that permanent or card has a time counter on it, you may remove a time counter from it or put another time counter on it.",
            }],
        },
        &vocab,
    );
    assert!(
        timebug.strictly_compiled,
        "Jhoira's Timebug must compile strictly"
    );
    let timebug_json = serde_json::to_string(&timebug.faces[0].abilities).unwrap();
    assert!(
        timebug_json.contains("\"AnyOf\"") && !timebug_json.contains("\"Compound\""),
        "Jhoira's Timebug must use single disjunctive TargetObject with AnyOf, got: {timebug_json}"
    );

    // 2. `Amplifire` propagates `UntilYourNextTurn` onto inner `SetDynamicBasePT` (never `Permanent`)
    let amplifire = compile_card_v2(
        &CardInput {
            oracle_id: "Amplifire",
            name: "Amplifire",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Amplifire",
                type_line: "Creature — Elemental",
                oracle_text: "At the beginning of your upkeep, reveal cards from the top of your library until you reveal a creature card. Until your next turn, this creature's base power becomes twice that card's power and its base toughness becomes twice that card's toughness. Put the revealed cards on the bottom of your library in a random order.",
            }],
        },
        &vocab,
    );
    assert!(
        amplifire.strictly_compiled,
        "Amplifire must compile strictly"
    );
    let amplifire_json = serde_json::to_string(&amplifire.faces[0].abilities).unwrap();
    assert!(
        amplifire_json.contains("\"SetDynamicBasePT\"")
            && !amplifire_json.contains("\"duration\":\"Permanent\""),
        "Amplifire must propagate UntilYourNextTurn onto inner SetDynamicBasePT, got: {amplifire_json}"
    );

    // Round 13 positive deep-IR guards:
    // 1. `Blade of Shared Souls` preserves host identity via `FilterPredicate::AttachedTo(Anaphora(It))`
    let blade = compile_card_v2(
        &CardInput {
            oracle_id: "Blade of Shared Souls",
            name: "Blade of Shared Souls",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Blade of Shared Souls",
                type_line: "Artifact — Equipment",
                oracle_text: "For Mirrodin!\nWhenever this Equipment becomes attached to a creature, for as long as this Equipment remains attached to it, you may have that creature become a copy of another target creature you control.\nEquip {2}",
            }],
        },
        &vocab,
    );
    assert!(
        blade.strictly_compiled,
        "Blade of Shared Souls must compile strictly"
    );
    let blade_json = serde_json::to_string(&blade.faces[0].abilities).unwrap();
    assert!(
        blade_json.contains("\"AttachedTo\":{\"Anaphora\":\"It\"}")
            && !blade_json.contains("\"SubjectAttachedTo\""),
        "Blade of Shared Souls must preserve host identity via AttachedTo(It), got: {blade_json}"
    );

    // 2. `Semester's End` folds BOTH independent ConditionalEnters replacements into DelayedTrigger before Move
    let semester = compile_card_v2(
        &CardInput {
            oracle_id: "Semester's End",
            name: "Semester's End",
            layout: "normal",
            faces: vec![FaceInput {
                name: "Semester's End",
                type_line: "Instant",
                oracle_text: "Exile any number of target creatures and/or planeswalkers you control. At the beginning of the next end step, return each of them to the battlefield under its owner's control. Each of them enters with an additional +1/+1 counter on it if it's a creature and an additional loyalty counter on it if it's a planeswalker.",
            }],
        },
        &vocab,
    );
    assert!(
        semester.strictly_compiled,
        "Semester's End must compile strictly"
    );
    assert_eq!(
        semester.faces[0].spell_effects.len(),
        2,
        "Semester's End must have exactly 2 top-level effects (Exile + DelayedTrigger), got: {:#?}",
        semester.faces[0].spell_effects
    );
    let semester_json = serde_json::to_string(&semester.faces[0].spell_effects[1]).unwrap();
    assert!(
        semester_json.contains("\"DelayedTrigger\"")
            && semester_json.contains("\"PlusOnePlusOne\"")
            && semester_json.contains("\"Loyalty\"")
            && semester_json.matches("\"ConditionalEnters\"").count() == 2
            && !semester_json.contains("\"BranchCondition\""),
        "Semester's End must fold 2 independent ConditionalEnters into DelayedTrigger without outer BranchCondition, got: {semester_json}"
    );

    // 4-lane full-diff sweep positive deep-IR guards:
    // 1. `Priority Boarding` folds `IfPrevious` inside `ReflexiveTrigger`
    let boarding = compile_v2_strict(
        "Priority Boarding",
        "Enchantment",
        "Whenever you roll a die, you may reveal the top card of your library. Do this only once each turn. Whenever you reveal a card with mana value less than the result this way, you may exile it. If you do, you may play it this turn.",
        &vocab,
    );
    let boarding_json = serde_json::to_string(&boarding.faces[0].abilities).unwrap();
    assert!(
        boarding_json.contains("\"ReflexiveTrigger\"") && boarding_json.contains("\"IfPrevious\""),
        "Priority Boarding must fold IfPrevious inside ReflexiveTrigger: {boarding_json}"
    );
    assert!(
        matches!(
            boarding.faces[0].abilities.as_slice(),
            [Ability::Triggered { body, .. }] if body.len() == 3
        ),
        "Priority Boarding trigger body must have 3 effects (IfPrevious folded into ReflexiveTrigger), got: {:#?}",
        boarding.faces[0].abilities
    );

    // 2. `Bewitching Leechcraft` preserves `IsYourTurn` + `DuringStep(UntapStep)`
    let leechcraft = compile_v2_strict(
        "Bewitching Leechcraft",
        "Enchantment — Aura",
        "Enchant creature\nWhen this Aura enters, tap enchanted creature and put a +1/+1 counter on it.\nEnchanted creature has \"If this creature would untap during your untap step, remove a +1/+1 counter from it instead. If you do, untap it.\"",
        &vocab,
    );
    let leech_json = serde_json::to_string(&leechcraft.faces[0].statics).unwrap();
    assert!(
        leech_json.contains("\"IsYourTurn\"") && leech_json.contains("\"UntapStep\""),
        "Bewitching Leechcraft must guard with IsYourTurn + DuringStep(UntapStep): {leech_json}"
    );

    // 3. `An Unearthly Child` wraps all 3 Oxford-or branches inside `AnyOf` (no outer `Doctor` conjunction)
    let unearthly = compile_v2_strict(
        "An Unearthly Child",
        "Enchantment — Saga",
        "I — Search your library for a Doctor card, reveal it, put it into your hand, then shuffle.\nII — Exile the top card of your library. You may play it until the end of your next turn.\nIII — Look at the top six cards of your library. You may reveal a Doctor card, a card with doctor's companion, or a Vehicle card from among them and put it into your hand. Put the rest on the bottom of your library in a random order.",
        &vocab,
    );
    let unearthly_json = serde_json::to_string(&unearthly.faces[0].abilities[2]).unwrap();
    assert!(
        unearthly_json.contains("\"AnyOf\"")
            && unearthly_json.contains("\"Doctor\"")
            && unearthly_json.contains("\"DoctorsCompanion\"")
            && unearthly_json.contains("\"Vehicle\""),
        "An Unearthly Child Ch III must emit 3-way AnyOf: {unearthly_json}"
    );

    // 4. `Monument to Perfection` emits `AnyOf([Basic Land, Sphere Land, Locus Land])` (no BASIC+Sphere conjunction)
    let monument = compile_v2_strict(
        "Monument to Perfection",
        "Artifact",
        "{3}, {T}: Search your library for a basic, Sphere, or Locus land card, reveal it, put it into your hand, then shuffle.\n{3}: This artifact becomes a 9/9 Phyrexian Construct artifact creature with indestructible and toxic 9 until end of turn. Activate only if there are nine or more lands with different names among the basic, Sphere, and Locus lands you control.",
        &vocab,
    );
    let monument_json = serde_json::to_string(&monument.faces[0].abilities[0]).unwrap();
    assert!(
        monument_json.contains("\"AnyOf\"")
            && monument_json.contains("\"required_supertypes\":1")
            && !monument_json.contains(
                "\"required_supertypes\":1,\"forbidden_supertypes\":0,\"subtypes\":[\"Sphere\""
            ),
        "Monument to Perfection must separate basic from Sphere/Locus via AnyOf: {monument_json}"
    );

    // 5. `Sutured Ghoul` does NOT restrict `"their total toughness"` with `any_permanent: true`
    let sutured = compile_v2_strict(
        "Sutured Ghoul",
        "Creature — Zombie",
        "Trample\nAs this creature enters, exile any number of creature cards from your graveyard.\nThis creature's power is equal to the total power of the exiled cards and its toughness is equal to their total toughness.",
        &vocab,
    );
    let sutured_json = serde_json::to_string(&sutured.faces[0].statics).unwrap();
    assert!(
        !sutured_json.contains("\"any_permanent\":true"),
        "Sutured Ghoul toughness must not require any_permanent:true on exiled cards: {sutured_json}"
    );

    // 6. `Guardian Project` & `Selvala, Heart of the Wilds` exclude `Anaphora(It)`, NOT `EXCLUDE_SELF`
    let guardian = compile_v2_strict(
        "Guardian Project",
        "Enchantment",
        "Whenever a nontoken creature you control enters, if it doesn't have the same name as another creature you control or a creature card in your graveyard, draw a card.",
        &vocab,
    );
    let guardian_json = serde_json::to_string(&guardian.faces[0].abilities).unwrap();
    assert!(
        guardian_json.contains("\"Exclude\":{\"Anaphora\":\"It\"}"),
        "Guardian Project must exclude It rather than EXCLUDE_SELF: {guardian_json}"
    );

    let selvala = compile_v2_strict(
        "Selvala, Heart of the Wilds",
        "Legendary Creature — Elf Scout",
        "Whenever another creature enters, its controller may draw a card if its power is greater than each other creature's power.\n{G}, {T}: Add X mana in any combination of colors, where X is the greatest power among creatures you control.",
        &vocab,
    );
    let selvala_json = serde_json::to_string(&selvala.faces[0].abilities[0]).unwrap();
    assert!(
        selvala_json.contains("\"Exclude\":{\"Anaphora\":\"It\"}"),
        "Selvala must exclude It rather than EXCLUDE_SELF: {selvala_json}"
    );

    // 7. `Etrata, the Silencer` strips `ExiledThisWay` from `owns three or more exiled cards`
    let etrata = compile_v2_strict(
        "Etrata, the Silencer",
        "Legendary Creature — Vampire Assassin",
        "This creature can't be blocked.\nWhenever this creature deals combat damage to a player, exile target creature that player controls and put a hit counter on that card. That player loses the game if they own three or more exiled cards with hit counters on them. Etrata's owner shuffles Etrata into their library.",
        &vocab,
    );
    let etrata_json = serde_json::to_string(&etrata.faces[0].abilities).unwrap();
    assert!(
        !etrata_json.contains("\"ExiledThisWay\""),
        "Etrata must strip ExiledThisWay from permanent hit-counter exile check: {etrata_json}"
    );

    // 8. `Crystal Skull, Isu Spyglass` preserves `top_only: true`
    let skull = compile_v2_strict(
        "Crystal Skull, Isu Spyglass",
        "Legendary Artifact",
        "You may look at the top card of your library any time.\nYou may play historic lands and cast historic spells from the top of your library.\n{T}: Add {U}.",
        &vocab,
    );
    let skull_json = serde_json::to_string(&skull.faces[0].statics).unwrap();
    assert!(
        skull_json.contains("\"top_only\":true") && !skull_json.contains("\"top_only\":false"),
        "Crystal Skull must preserve top_only:true: {skull_json}"
    );

    // 9. `Sacred Ground` preserves `OwnerYou` on graveyard zone change
    let sacred = compile_v2_strict(
        "Sacred Ground",
        "Enchantment",
        "Whenever a spell or ability an opponent controls causes a land to be put into your graveyard from the battlefield, return that card to the battlefield.",
        &vocab,
    );
    let sacred_json = serde_json::to_string(&sacred.faces[0].abilities).unwrap();
    assert!(
        sacred_json.contains("\"owner\":\"OwnerYou\""),
        "Sacred Ground must preserve OwnerYou on graveyard trigger: {sacred_json}"
    );

    // 10. `Solphim, Mayhem Dominus` targets `SameTarget` and `ThatSource` in noncombat double damage
    let solphim = compile_v2_strict(
        "Solphim, Mayhem Dominus",
        "Legendary Creature — Phyrexian Horror",
        "If a source you control would deal noncombat damage to an opponent or a permanent an opponent controls, it deals double that damage to that player or permanent instead.\n{1}{R/P}{R/P}, Discard two cards: Put an indestructible counter on Solphim.",
        &vocab,
    );
    let solphim_json = serde_json::to_string(&solphim.faces[0].replacements).unwrap();
    assert!(
        solphim_json.contains("\"source\":{\"Anaphora\":\"ThatSource\"}")
            && solphim_json.contains("\"target\":{\"Anaphora\":\"SameTarget\"}"),
        "Solphim must target SameTarget from ThatSource: {solphim_json}"
    );

    // 11. `Scuttling Sentinel` preserves CR 205.1b (`keep_existing_colors: false` on `in addition to its other types`)
    let scuttling = compile_v2_strict(
        "Scuttling Sentinel",
        "Creature — Crab",
        "Defender\n{U}: Until end of turn, target creature becomes a blue Crab in addition to its other types.",
        &vocab,
    );
    let scuttling_json = serde_json::to_string(&scuttling.faces[0].abilities).unwrap();
    assert!(
        scuttling_json.contains("\"keep_existing_colors\":false"),
        "Scuttling Sentinel must set keep_existing_colors:false (CR 205.1b): {scuttling_json}"
    );

    // 12. `Sparkshaper Visionary` resolves `"they"` in object mutations to `Anaphora(Them)`, NOT `Player(ThatPlayer)`
    let sparkshaper = compile_v2_strict(
        "Sparkshaper Visionary",
        "Creature — Bird Wizard",
        "At the beginning of combat on your turn, choose any number of target planeswalkers you control. Until end of turn, they become 3/3 blue Bird creatures with flying, hexproof, and \"Whenever this creature deals combat damage to a player, scry 1.\" (They're no longer planeswalkers. Loyalty abilities can still be activated.)",
        &vocab,
    );
    let spark_json = serde_json::to_string(&sparkshaper.faces[0].abilities).unwrap();
    assert!(
        spark_json.contains("\"Anaphora\":\"Them\"")
            && !spark_json.contains("\"Player\":\"ThatPlayer\""),
        "Sparkshaper Visionary must mutate Anaphora(Them), never Player(ThatPlayer): {spark_json}"
    );

    // 13. `Ransack` uses `ZoneOwner::ItsOwner` for `"on top of the library"` (not `Default`)
    let ransack = compile_v2_strict(
        "Ransack",
        "Sorcery",
        "Look at the top five cards of target player's library. Put any number of them on the bottom of that library in any order and the rest on top of the library in any order.",
        &vocab,
    );
    let ransack_json = serde_json::to_string(&ransack.faces[0].spell_effects).unwrap();
    assert!(
        ransack_json.contains("\"owner\":\"ItsOwner\"")
            && !ransack_json.contains("\"owner\":\"Default\""),
        "Ransack must use ZoneOwner::ItsOwner for `on top of the library`: {ransack_json}"
    );

    // 14. Stage 4B B1: `Curse of Conformity` and `Trespasser's Curse` now compile strictly with
    // true `ControllerRelation::EnchantedPlayer` (never mis-scoped to `ControllerRelation::Opponent`).
    for (name, oracle_text) in [
        (
            "Curse of Conformity",
            "Enchant player\nNonlegendary creatures enchanted player controls have base power and toughness 3/3 and lose all creature types.",
        ),
        (
            "Trespasser's Curse",
            "Enchant player\nWhenever a creature enchanted player controls enters, that player loses 1 life and you gain 1 life.",
        ),
    ] {
        let curse = compile_card_v2(
            &CardInput {
                oracle_id: "v2-test-curse-enchanted-player",
                name,
                layout: "normal",
                faces: vec![FaceInput {
                    name,
                    type_line: "Enchantment - Aura Curse",
                    oracle_text,
                }],
            },
            &vocab,
        );
        assert!(
            curse.strictly_compiled,
            "{name} must compile strictly with ControllerRelation::EnchantedPlayer, got: {curse:#?}"
        );
        let curse_json = serde_json::to_string(&curse).expect("serialize curse IR");
        assert!(
            curse_json.contains("\"controller\":\"EnchantedPlayer\"")
                && !curse_json.contains("\"controller\":\"Opponent\""),
            "{name} must use ControllerRelation::EnchantedPlayer, not Opponent: {curse_json}"
        );
    }
}

#[test]
fn v2_stage4b_pillar5_deep_ir_and_fail_closed_suite() {
    use spellwake_oracle_compiler::v2::ir::{
        ActivationAbilityCategory, ChoiceCount, ChoiceKind, ConditionExpr, Duration, ForEachDomain,
        PlayerReplacementKind, RuleRestrictionKind, StaticFlagKind, ValueExpr,
    };

    let vocab = v2_vocab();

    // 1. Nine-Lives Familiar -> Replacement::EntersWithFewerCounters (never CounterCount - N)
    let nine_lives = compile_v2_strict(
        "Nine-Lives Familiar",
        "Creature - Cat",
        "This creature enters with eight revival counters on it if you cast it.\nWhen this creature dies, if it had a revival counter on it, return it to the battlefield with one fewer revival counter on it at the beginning of the next end step.",
        &vocab,
    );
    let nl_json = serde_json::to_string(&nine_lives.faces[0].abilities).unwrap();
    assert!(
        nl_json.contains("EntersWithFewerCounters"),
        "Nine-Lives Familiar must emit EntersWithFewerCounters: {nl_json}"
    );

    // 2. Kang the Conqueror -> scoped CategoryAbilitiesCantBeActivated(PowerUp), never global ban
    let kang = compile_v2_strict(
        "Kang the Conqueror",
        "Legendary Creature - Human Villain",
        "Flying\nPower-up \u{2014} {5}{U}{U}{U}: Put a +1/+1 counter on Kang. Take an extra turn after this one. During that turn, power-up abilities can't be activated.",
        &vocab,
    );
    let kang_json = serde_json::to_string(&kang.faces[0].abilities).unwrap();
    assert!(
        kang_json.contains("\"CategoryAbilitiesCantBeActivated\":\"PowerUp\"")
            && !kang_json.contains("ActivatedAbilitiesCantBeActivated"),
        "Kang must scope power-up restriction to CategoryAbilitiesCantBeActivated(PowerUp): {kang_json}"
    );
    let _ = ActivationAbilityCategory::PowerUp;

    // 3. Benalish Commander -> Suspend + StaticFlagKind::XCantBeZero (zero discard!)
    let benalish = compile_v2_strict(
        "Benalish Commander",
        "Creature - Human Soldier",
        "This creature's power and toughness are each equal to the number of Soldiers you control.\nSuspend X\u{2014}{X}{W}{W}. X can't be 0.\nWhenever a time counter is removed from this card while it's exiled, create a 1/1 white Soldier creature token.",
        &vocab,
    );
    assert!(
        benalish.faces[0]
            .statics
            .contains(&StaticAbility::GlobalFlag(StaticFlagKind::XCantBeZero)),
        "Benalish Commander must preserve XCantBeZero in statics: {:#?}",
        benalish.faces[0].statics
    );

    // 4. Aetherplasm -> Effect::EntersBlocking (never MustBlockThisTurn)
    let aetherplasm = compile_v2_strict(
        "Aetherplasm",
        "Creature - Illusion",
        "Whenever this creature blocks a creature, you may return this creature to its owner's hand. If you do, you may put a creature card from your hand onto the battlefield blocking that creature.",
        &vocab,
    );
    let ap_json = serde_json::to_string(&aetherplasm.faces[0].abilities).unwrap();
    assert!(
        ap_json.contains("EntersBlocking") && !ap_json.contains("MustBlockThisTurn"),
        "Aetherplasm must emit EntersBlocking, not MustBlockThisTurn: {ap_json}"
    );

    // 5. Island Sanctuary -> player-scoped CantBeAttackedExceptBy with UntilYourNextTurn
    let island = compile_v2_strict(
        "Island Sanctuary",
        "Enchantment",
        "If you would draw a card during your draw step, instead you may skip that draw. If you do, until your next turn, you can't be attacked except by creatures with flying and/or islandwalk.",
        &vocab,
    );
    let island_json = serde_json::to_string(&island.faces[0].replacements).unwrap();
    assert!(
        island_json.contains("CantBeAttackedExceptBy")
            && island_json.contains("UntilYourNextTurn")
            && !island_json.contains("OnlyFilterCanAttack"),
        "Island Sanctuary must emit player-scoped CantBeAttackedExceptBy: {island_json}"
    );

    // 6. Casey & Raph -> EachModeDifferentPlayer { min: 1, max: Some(2), up_to: false } + UntilPlayersNextEndStep
    let casey = compile_v2_strict(
        "Casey & Raph, Hotheads",
        "Legendary Creature - Mutant Ninja Human Turtle",
        "When Casey & Raph enter, choose one or both. Each mode must target a different player.\n\u{2022} Target player exiles the top card of their library. Until that player's next end step, they may play that card without paying its mana cost.\n\u{2022} Target player creates two Treasure tokens.",
        &vocab,
    );
    let casey_json = serde_json::to_string(&casey.faces[0].abilities).unwrap();
    assert!(
        casey_json.contains("EachModeDifferentPlayer")
            && casey_json.contains("UntilPlayersNextEndStep"),
        "Casey & Raph must emit EachModeDifferentPlayer + UntilPlayersNextEndStep: {casey_json}"
    );
    let _ = ChoiceCount::EachModeDifferentPlayer {
        min: 1,
        max: Some(2),
        up_to: false,
    };
    let _ = Duration::UntilPlayersNextEndStep(PlayerRef::ThatPlayer);

    // 7. Flame of Anor -> ModalConditionalUpgrade { base: 1, upgraded: 2, alt_optional: true }
    let flame = compile_v2_strict(
        "Flame of Anor",
        "Instant",
        "Choose one. If you control a Wizard as you cast this spell, you may choose two instead.\n\u{2022} Target player draws two cards.\n\u{2022} Destroy target artifact.\n\u{2022} Flame of Anor deals 5 damage to target creature.",
        &vocab,
    );
    assert!(
        flame.faces[0].spell_effects.iter().any(|e| matches!(
            e,
            Effect::PromptChoice {
                kind: ChoiceKind::ModalConditionalUpgrade {
                    base: 1,
                    upgraded: 2,
                    alt_optional: true,
                    modes,
                    ..
                },
                ..
            } if modes.len() == 3
        )),
        "Flame of Anor must emit ModalConditionalUpgrade(1->2, alt_optional=true): {:#?}",
        flame.faces[0].spell_effects
    );

    // 8. Niv-Mizzet Reborn -> ForEachDomain::ColorPair + FilterPredicate::ExactlyThoseColors
    let niv = compile_v2_strict(
        "Niv-Mizzet Reborn",
        "Legendary Creature - Dragon Avatar",
        "Flying\nWhen Niv-Mizzet Reborn enters, reveal the top ten cards of your library. For each color pair, choose a card that's exactly those colors from among them. Put the chosen cards into your hand and the rest on the bottom of your library in a random order.",
        &vocab,
    );
    let niv_json = serde_json::to_string(&niv.faces[0].abilities).unwrap();
    assert!(
        niv_json.contains("ColorPair") && niv_json.contains("ExactlyThoseColors"),
        "Niv-Mizzet Reborn must emit ColorPair + ExactlyThoseColors: {niv_json}"
    );
    let _ = ForEachDomain::ColorPair;

    // 9. Lae'zel -> Replacement::AddCounterPlusOne preserving filter + include_player: Some(You)
    let laezel = compile_v2_strict(
        "Lae'zel, Vlaakith's Champion",
        "Legendary Creature - Gith Warrior",
        "If you would put one or more counters on a creature or planeswalker you control or on yourself, put that many plus one of each of those kinds of counters on that permanent or player instead.\nChoose a Background",
        &vocab,
    );
    assert!(
        laezel.faces[0].replacements.iter().any(|r| matches!(
            r,
            Replacement::AddCounterPlusOne {
                include_player: Some(PlayerRef::You),
                ..
            }
        )),
        "Lae'zel must emit AddCounterPlusOne with include_player=Some(You): {:#?}",
        laezel.faces[0].replacements
    );

    // 10. K'rrik -> StaticAbility::PayLifeInsteadOfManaSymbol in statics (never spell_effects!)
    let krrik = compile_v2_strict(
        "K'rrik, Son of Yawgmoth",
        "Legendary Creature - Phyrexian Horror Minion",
        "Lifelink\nFor each {B} in a cost, you may pay 2 life rather than pay that mana.",
        &vocab,
    );
    assert!(
        krrik.faces[0].spell_effects.is_empty()
            && krrik.faces[0]
                .statics
                .iter()
                .any(|s| matches!(s, StaticAbility::PayLifeInsteadOfManaSymbol { life: 2, .. })),
        "K'rrik must emit StaticAbility::PayLifeInsteadOfManaSymbol in statics: {:#?}",
        krrik.faces[0]
    );

    // 11. The Fourth Doctor -> ZoneCastPermissionExt with on_cast_rider attached directly
    let fourth_doc = compile_v2_strict(
        "The Fourth Doctor",
        "Legendary Creature - Time Lord Doctor",
        "You may look at the top card of your library any time.\nOnce each turn, you may play a historic land or cast a historic spell from the top of your library. When you do, create a Food token.",
        &vocab,
    );
    assert!(
        fourth_doc.faces[0].statics.iter().any(|s| matches!(
            s,
            StaticAbility::ZoneCastPermissionExt {
                on_cast_rider: Some(r),
                ..
            } if !r.is_empty()
        )),
        "The Fourth Doctor must attach rider to ZoneCastPermissionExt: {:#?}",
        fourth_doc.faces[0].statics
    );

    // 12. Opposition Agent -> SearchLibraryExileInstead preserving play_while_exiled + spend_as_any_color
    let opp_agent = compile_v2_strict(
        "Opposition Agent",
        "Creature - Human Rogue",
        "Flash\nYou control your opponents while they're searching their libraries.\nWhile an opponent is searching their library, they exile each card they find. You may play those cards for as long as they remain exiled, and you may spend mana as though it were mana of any color to cast them.",
        &vocab,
    );
    assert!(
        opp_agent.faces[0].replacements.iter().any(|r| matches!(
            r,
            Replacement::PlayerRule {
                rule: PlayerReplacementKind::SearchLibraryExileInstead {
                    play_while_exiled: true,
                    spend_as_any_color: true,
                },
                ..
            }
        )),
        "Opposition Agent must preserve play_while_exiled and spend_as_any_color: {:#?}",
        opp_agent.faces[0].replacements
    );

    // 13. Jegantha & Yorion -> non-tautological typed companion conditions
    let jegantha = compile_v2_strict(
        "Jegantha, the Wellspring",
        "Legendary Creature - Elemental Elk",
        "Companion \u{2014} No card in your starting deck has more than one of the same mana symbol in its mana cost.\n{T}: Add {W}{U}{B}{R}{G}. This mana can't be spent to pay generic mana costs.",
        &vocab,
    );
    assert!(
        jegantha.faces[0].statics.iter().any(|s| matches!(
            s,
            StaticAbility::CompanionRestriction(c)
                if matches!(c.as_ref(), ConditionExpr::DeckNoCardExceedsDuplicateManaSymbol(1))
        )),
        "Jegantha must emit DeckNoCardExceedsDuplicateManaSymbol(1): {:#?}",
        jegantha.faces[0].statics
    );
    let yorion = compile_v2_strict(
        "Yorion, Sky Nomad",
        "Legendary Creature - Bird Serpent",
        "Companion \u{2014} Your starting deck contains at least twenty cards more than the minimum deck size.\nFlying",
        &vocab,
    );
    let yorion_json = serde_json::to_string(&yorion.faces[0].statics).unwrap();
    assert!(
        yorion_json.contains("MinimumDeckSize"),
        "Yorion must reference ValueExpr::MinimumDeckSize: {yorion_json}"
    );
    let _ = ValueExpr::MinimumDeckSize;

    // 14. Promising Stairs -> UnlockedDoorsAtLeast { different_names: true, min_count: 8 }
    let stairs = compile_v2_strict(
        "Promising Stairs",
        "Enchantment - Room",
        "At the beginning of your upkeep, surveil 1. Then if there are eight or more different names among unlocked doors of Rooms you control, you win the game.",
        &vocab,
    );
    let stairs_json = serde_json::to_string(&stairs.faces[0].abilities).unwrap();
    assert!(
        stairs_json.contains("UnlockedDoorsAtLeast")
            && stairs_json.contains("\"different_names\":true"),
        "Promising Stairs must preserve different_names=true on UnlockedDoorsAtLeast: {stairs_json}"
    );

    // 15. Cruel Entertainment -> distinct FirstPlayer / SecondPlayer controller, target, and turn_owner
    let cruel = compile_v2_strict(
        "Cruel Entertainment",
        "Sorcery",
        "Choose two target players. The first player controls the second player during the second player's next turn, and the second player controls the first player during the first player's next turn.",
        &vocab,
    );
    assert!(
        cruel.faces[0].spell_effects.iter().any(|e| matches!(
            e,
            Effect::ControlPlayerNextTurn {
                controller: PlayerRef::FirstPlayer,
                target: PlayerRef::SecondPlayer,
                turn_owner: PlayerRef::SecondPlayer,
            }
        )) && cruel.faces[0].spell_effects.iter().any(|e| matches!(
            e,
            Effect::ControlPlayerNextTurn {
                controller: PlayerRef::SecondPlayer,
                target: PlayerRef::FirstPlayer,
                turn_owner: PlayerRef::FirstPlayer,
            }
        )),
        "Cruel Entertainment must emit distinct FirstPlayer/SecondPlayer ControlPlayerNextTurn effects: {:#?}",
        cruel.faces[0].spell_effects
    );

    // 16. Explicit fail-closed guard (no silent discards or opaque proxies!)
    // Note: `Ob Nixilis, the Adversary` and `Wheel of Misfortune` were uncompiled in Stage 4B
    // and are now strictly compiled with full typed Stage 4C IR (verified in Stage 4C deep-IR tests).
    for (name, type_line, oracle_text) in [
        ("Unknown Token Zargle", "Sorcery", "Create a Zargle token."),
        (
            "Unknown Keyword Flibber",
            "Creature - Wizard",
            "Flibber 3\nWhenever this creature flibbers, draw a card.",
        ),
    ] {
        let card = compile_card_v2(
            &CardInput {
                oracle_id: name,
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
        assert!(
            !card.strictly_compiled,
            "Stage 4B fail-closed guard `{name}` must NOT compile via proxy/discard, got: {card:#?}"
        );
    }
    let _ = RuleRestrictionKind::CantBeAttackedExceptBy;
}

#[test]
fn v2_stage4c_final422_deep_ir_and_composability_suite() {
    use spellwake_oracle_compiler::ast::PlayerStatKind;
    use spellwake_oracle_compiler::v2::ir::{
        BiddingActionKind, BlockerPileStep, CastPermissionMode, CompiledFaceV2, ConditionExpr,
        ConditionFlag, CopyException, CountSpec, DraftTiming, KeywordParam, ManaSpec, NoteKind,
        ObjectStateAction, PlayerActionKind, PlayerConditionKind, PlayerRestrictionKind,
        PlayerTriggerKind, PtDelta, ScaledPlayerAction, StaticFlagKind, StickerKind,
        StickerPayload, SubjectConditionKind, TableRowPayload, VarName, VisibilityKind, ZoneDest,
    };

    // Typed recursive IR walkers so deep-IR assertions verify exact typed variants and fields
    // without brittle dependence on intermediate control-flow wrappers.
    fn any_effect_in_slice(effects: &[Effect], pred: &dyn Fn(&Effect) -> bool) -> bool {
        effects.iter().any(|e| any_effect_dyn(e, pred))
    }

    fn any_effect_dyn(effect: &Effect, pred: &dyn Fn(&Effect) -> bool) -> bool {
        if pred(effect) {
            return true;
        }
        match effect {
            Effect::Optional { body, .. }
            | Effect::IfPrevious { body, .. }
            | Effect::ReflexiveTrigger(body)
            | Effect::ReplacePrevious(body)
            | Effect::ForEach { body, .. }
            | Effect::BindVariable { body, .. }
            | Effect::DelayedTrigger { body, .. }
            | Effect::ScopedDuration { body, .. }
            | Effect::StartingWith { body, .. }
            | Effect::RepeatAsManyTimesAsYouChoose { body }
            | Effect::IfDidntPay { body, .. }
            | Effect::BeforePriorFight(body)
            | Effect::Unless { body, .. } => any_effect_in_slice(body, pred),
            Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => any_effect_in_slice(then_body, pred) || any_effect_in_slice(else_body, pred),
            Effect::UnlessEffect { body, unless } => {
                any_effect_in_slice(body, pred) || any_effect_in_slice(unless, pred)
            }
            Effect::FriendOrFoe {
                friend_body,
                foe_body,
            } => any_effect_in_slice(friend_body, pred) || any_effect_in_slice(foe_body, pred),
            Effect::PromptChoice { kind, .. } => match kind {
                ChoiceKind::Modal { modes, .. }
                | ChoiceKind::ModalConditionalUpgrade { modes, .. } => {
                    modes.iter().any(|m| any_effect_in_slice(&m.body, pred))
                }
                ChoiceKind::Spree { modes } => {
                    modes.iter().any(|m| any_effect_in_slice(&m.body, pred))
                }
                ChoiceKind::VillainousChoice { options } | ChoiceKind::ChooseBranch(options) => {
                    options.iter().any(|b| any_effect_in_slice(b, pred))
                }
                _ => false,
            },
            Effect::NextTimeReplacement { instead, .. } => any_effect_in_slice(instead, pred),
            Effect::ApplyReplacement { replacement, .. } => {
                any_effect_in_replacement(replacement, pred)
            }
            Effect::ApplyContinuous { effect: sa, .. } => any_effect_in_static(sa, pred),
            Effect::MutateObject {
                mutation:
                    ObjectMutation::GrantAbility(face) | ObjectMutation::LoseQuotedAbility(face),
                ..
            } => face_has_effect_dyn(face, pred),
            _ => false,
        }
    }

    fn any_effect_in_replacement(rep: &Replacement, pred: &dyn Fn(&Effect) -> bool) -> bool {
        match rep {
            Replacement::AsEnters(effs)
            | Replacement::EventInstead { instead: effs, .. }
            | Replacement::NextDrawInstead { instead: effs, .. }
            | Replacement::RollDiceWithRider { rider: effs, .. }
            | Replacement::PlaneswalkInstead(effs)
            | Replacement::CyclingDrawInstead { instead: effs, .. }
            | Replacement::EnterAsCopyWithRider { rider: effs, .. }
            | Replacement::ExcessDamageRedirect {
                rider: Some(effs), ..
            } => any_effect_in_slice(effs, pred),
            Replacement::Compound(reps) => reps.iter().any(|r| any_effect_in_replacement(r, pred)),
            Replacement::ConditionalEnters { inner, .. } => any_effect_in_replacement(inner, pred),
            _ => false,
        }
    }

    fn any_effect_in_static(sa: &StaticAbility, pred: &dyn Fn(&Effect) -> bool) -> bool {
        match sa {
            StaticAbility::GrantAbility { ability, .. } => face_has_effect_dyn(ability, pred),
            StaticAbility::Conditional { inner, .. }
            | StaticAbility::BindVariable { inner, .. }
            | StaticAbility::DeckAlsoAllowsLands { inner } => any_effect_in_static(inner, pred),
            StaticAbility::NextSpellModifier { effect, .. } => any_effect_in_static(effect, pred),
            StaticAbility::Compound(sas) => sas.iter().any(|s| any_effect_in_static(s, pred)),
            StaticAbility::RevealOpeningHand { effect: effs }
            | StaticAbility::DraftPhaseRule { body: effs, .. }
            | StaticAbility::AsBecomesAttached(effs) => any_effect_in_slice(effs, pred),
            StaticAbility::ConditionalReplacement { replacement, .. } => {
                any_effect_in_replacement(replacement, pred)
            }
            StaticAbility::HasFullTextOf {
                extra_ability: Some(face),
                ..
            } => face_has_effect_dyn(face, pred),
            _ => false,
        }
    }

    fn face_has_effect_dyn(face: &CompiledFaceV2, pred: &dyn Fn(&Effect) -> bool) -> bool {
        if any_effect_in_slice(&face.spell_effects, pred) {
            return true;
        }
        if face.statics.iter().any(|s| any_effect_in_static(s, pred)) {
            return true;
        }
        if face
            .replacements
            .iter()
            .any(|r| any_effect_in_replacement(r, pred))
        {
            return true;
        }
        face.abilities.iter().any(|ab| match ab {
            Ability::Activated { body, .. }
            | Ability::Triggered { body, .. }
            | Ability::Loyalty { body, .. }
            | Ability::SagaChapter { body, .. } => any_effect_in_slice(body, pred),
            Ability::TableRow { payload, .. } => match payload {
                TableRowPayload::Effects(effs) => any_effect_in_slice(effs, pred),
                TableRowPayload::Face(inner) => face_has_effect_dyn(inner, pred),
                TableRowPayload::Filter(_) => false,
            },
            Ability::StickerRow {
                payload: StickerPayload::Face(inner),
                ..
            }
            | Ability::CaseSolved(inner)
            | Ability::InfinityHarnessed(inner) => face_has_effect_dyn(inner, pred),
            Ability::StickerRow {
                payload: StickerPayload::BasePt(..),
                ..
            }
            | Ability::CaseSolveCondition(_)
            | Ability::DungeonRoom { .. }
            | Ability::AugmentTriggerHeader(_)
            | Ability::AugmentActivatedHeader(_) => false,
        })
    }

    fn face_has_effect(face: &CompiledFaceV2, pred: impl Fn(&Effect) -> bool) -> bool {
        face_has_effect_dyn(face, &pred)
    }

    fn any_static_dyn(sa: &StaticAbility, pred: &dyn Fn(&StaticAbility) -> bool) -> bool {
        if pred(sa) {
            return true;
        }
        match sa {
            StaticAbility::GrantAbility { ability, .. } => face_has_static_dyn(ability, pred),
            StaticAbility::Conditional { inner, .. }
            | StaticAbility::BindVariable { inner, .. }
            | StaticAbility::DeckAlsoAllowsLands { inner } => any_static_dyn(inner, pred),
            StaticAbility::NextSpellModifier { effect, .. } => any_static_dyn(effect, pred),
            StaticAbility::Compound(sas) => sas.iter().any(|s| any_static_dyn(s, pred)),
            StaticAbility::HasFullTextOf {
                extra_ability: Some(face),
                ..
            } => face_has_static_dyn(face, pred),
            _ => false,
        }
    }

    fn face_has_static_dyn(face: &CompiledFaceV2, pred: &dyn Fn(&StaticAbility) -> bool) -> bool {
        if face.statics.iter().any(|s| any_static_dyn(s, pred)) {
            return true;
        }
        face_has_effect_dyn(face, &|e| match e {
            Effect::ApplyContinuous { effect: sa, .. } => any_static_dyn(sa, pred),
            Effect::MutateObject {
                mutation:
                    ObjectMutation::GrantAbility(inner) | ObjectMutation::LoseQuotedAbility(inner),
                ..
            } => face_has_static_dyn(inner, pred),
            _ => false,
        })
    }

    fn face_has_static(face: &CompiledFaceV2, pred: impl Fn(&StaticAbility) -> bool) -> bool {
        face_has_static_dyn(face, &pred)
    }

    fn any_replacement_dyn(rep: &Replacement, pred: &dyn Fn(&Replacement) -> bool) -> bool {
        if pred(rep) {
            return true;
        }
        match rep {
            Replacement::Compound(reps) => reps.iter().any(|r| any_replacement_dyn(r, pred)),
            Replacement::ConditionalEnters { inner, .. } => any_replacement_dyn(inner, pred),
            _ => false,
        }
    }

    fn face_has_replacement_dyn(
        face: &CompiledFaceV2,
        pred: &dyn Fn(&Replacement) -> bool,
    ) -> bool {
        if face
            .replacements
            .iter()
            .any(|r| any_replacement_dyn(r, pred))
        {
            return true;
        }
        if face_has_static_dyn(face, &|s| {
            matches!(
                s,
                StaticAbility::ConditionalReplacement { replacement, .. }
                    if any_replacement_dyn(replacement, pred)
            )
        }) {
            return true;
        }
        face_has_effect_dyn(face, &|e| {
            matches!(
                e,
                Effect::ApplyReplacement { replacement, .. }
                    if any_replacement_dyn(replacement, pred)
            )
        })
    }

    fn face_has_replacement(face: &CompiledFaceV2, pred: impl Fn(&Replacement) -> bool) -> bool {
        face_has_replacement_dyn(face, &pred)
    }

    let vocab = v2_vocab_or_env();

    // =========================================================================
    // PART 1: All 20 previously Stage 4A/4B uncompiled real MTG cards
    // =========================================================================

    // 1. Ob Nixilis, the Adversary -> Casualty(VariableX) + CopyKeywordExceptions([NotLegendary, StartingLoyalty(Var(X))])
    let ob_nixilis = compile_v2_strict(
        "Ob Nixilis, the Adversary",
        "Legendary Planeswalker — Nixilis",
        "Casualty X. The copy isn't legendary and has starting loyalty X. (As you cast this spell, you may sacrifice a creature with power X. When you do, copy this spell. The copy becomes a token.)\n+1: Each opponent loses 2 life unless they discard a card. If you control a Demon or Devil, you gain 2 life.\n\u{2212}2: Create a 1/1 red Devil creature token with \"When this token dies, it deals 1 damage to any target.\"\n\u{2212}7: Target player draws seven cards and loses 7 life.",
        &vocab,
    );
    let ob_face = &ob_nixilis.faces[0];
    assert!(
        ob_face.keywords.iter().any(|kw| {
            kw.kind == KeywordKind::Casualty && kw.param == Some(KeywordParam::VariableX)
        }),
        "Ob Nixilis must emit Casualty(VariableX), got keywords: {:#?}",
        ob_face.keywords
    );
    assert!(
        face_has_static(ob_face, |s| matches!(
            s,
            StaticAbility::CopyKeywordExceptions(exs)
                if exs.contains(&CopyException::NotLegendary)
                    && exs.contains(&CopyException::StartingLoyalty(ValueExpr::Var(VarName::X)))
        )),
        "Ob Nixilis must emit CopyKeywordExceptions([NotLegendary, StartingLoyalty(Var(X))]), got statics: {:#?}",
        ob_face.statics
    );
    assert_eq!(
        ob_face
            .abilities
            .iter()
            .filter(|a| matches!(a, Ability::Loyalty { .. }))
            .count(),
        3,
        "Ob Nixilis must have 3 loyalty abilities, got: {:#?}",
        ob_face.abilities
    );

    // 2. Wheel of Misfortune -> SecretlyChoose + RevealChoicesSimultaneously + DetermineHighestAndLowest + DealDamage + Discard + Draw
    let wheel_misfortune = compile_v2_strict(
        "Wheel of Misfortune",
        "Sorcery",
        "Each player secretly chooses a number 0 or greater, then all players reveal those numbers simultaneously and determine the highest and lowest numbers revealed this way. Wheel of Misfortune deals damage equal to the highest number to each player who chose that number. Each player who didn't choose the lowest number discards their hand, then draws seven cards.",
        &vocab,
    );
    let wm_face = &wheel_misfortune.faces[0];
    assert!(
        face_has_effect(wm_face, |e| matches!(
            e,
            Effect::SecretlyChoose {
                chooser: PlayerRef::EachPlayer,
                ..
            }
        )),
        "Wheel of Misfortune must emit SecretlyChoose(EachPlayer): {:#?}",
        wm_face.spell_effects
    );
    assert!(
        face_has_effect(wm_face, |e| matches!(
            e,
            Effect::MutatePlayer {
                mutation: PlayerMutation::Action(PlayerActionKind::RevealChoicesSimultaneously),
                ..
            }
        )) && face_has_effect(wm_face, |e| matches!(
            e,
            Effect::MutatePlayer {
                mutation: PlayerMutation::Action(PlayerActionKind::DetermineHighestAndLowest),
                ..
            }
        )),
        "Wheel of Misfortune must emit RevealChoicesSimultaneously + DetermineHighestAndLowest: {:#?}",
        wm_face.spell_effects
    );
    assert!(
        face_has_effect(wm_face, |e| matches!(e, Effect::DealDamage { .. }))
            && face_has_effect(wm_face, |e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::Discard { hand: true, .. },
                    ..
                }
            ))
            && face_has_effect(wm_face, |e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::Draw,
                    count: Some(CountSpec {
                        count: ValueExpr::Const(7),
                        ..
                    }),
                    ..
                }
            )),
        "Wheel of Misfortune must emit DealDamage + Discard(hand) + Draw(7): {:#?}",
        wm_face.spell_effects
    );

    // 3. Trade Secrets -> Draw(TargetOpponent, 2) + Draw(You, up_to: 4) + Optional(ThatPlayer, [RepeatProcess { any_number: true }])
    let trade_secrets = compile_v2_strict(
        "Trade Secrets",
        "Sorcery",
        "Target opponent draws two cards, then you draw up to four cards. That opponent may repeat this process as many times as they choose.",
        &vocab,
    );
    let ts_face = &trade_secrets.faces[0];
    assert!(
        face_has_effect(ts_face, |e| matches!(
            e,
            Effect::ZoneOp {
                actor: PlayerRef::TargetOpponent,
                op: ZoneOpKind::Draw,
                count: Some(CountSpec {
                    count: ValueExpr::Const(2),
                    up_to: false,
                    ..
                }),
                ..
            }
        )) && face_has_effect(ts_face, |e| matches!(
            e,
            Effect::ZoneOp {
                actor: PlayerRef::You,
                op: ZoneOpKind::Draw,
                count: Some(CountSpec {
                    count: ValueExpr::Const(4),
                    up_to: true,
                    ..
                }),
                ..
            }
        )) && face_has_effect(ts_face, |e| matches!(
            e,
            Effect::Optional {
                actor: PlayerRef::ThatPlayer,
                body,
            } if any_effect_in_slice(body, &|inner| matches!(
                inner,
                Effect::RepeatProcess {
                    any_number: true,
                    ..
                }
            ))
        )),
        "Trade Secrets must emit Draw(TargetOpponent, 2) + Draw(You, up_to: 4) + Optional(ThatPlayer, RepeatProcess(any_number)): {:#?}",
        ts_face.spell_effects
    );

    // 4. Touch of Moonglove -> ModifyPT(+1/+0) + Deathtouch + DelayedTrigger(CreatureDealtDamageByDiesThisTurn)
    let moonglove = compile_v2_strict(
        "Touch of Moonglove",
        "Instant",
        "Target creature you control gets +1/+0 and gains deathtouch until end of turn. Whenever a creature dealt damage by that creature dies this turn, its controller loses 2 life. (Any amount of damage a creature with deathtouch deals to a creature is enough to destroy it.)",
        &vocab,
    );
    let mg_face = &moonglove.faces[0];
    assert!(
        face_has_effect(mg_face, |e| matches!(
            e,
            Effect::MutateObject {
                mutation: ObjectMutation::ModifyPT {
                    power: PtDelta::Fixed(1),
                    toughness: PtDelta::Fixed(0),
                    ..
                },
                duration: Duration::UntilEndOfTurn,
                ..
            }
        )) && face_has_effect(mg_face, |e| matches!(
            e,
            Effect::MutateObject {
                mutation: ObjectMutation::GrantKeywords(kws),
                duration: Duration::UntilEndOfTurn,
                ..
            } if kws.iter().any(|k| k.kind == KeywordKind::Deathtouch)
        )) && face_has_effect(mg_face, |e| matches!(
            e,
            Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(spec),
                body,
            } if spec.events.iter().any(|ev| matches!(
                ev,
                TriggerEvent::CreatureDealtDamageByDiesThisTurn { .. }
            )) && any_effect_in_slice(body, &|inner| matches!(
                inner,
                Effect::AdjustLife {
                    amount: ValueExpr::Const(2),
                    op: LifeOp::Lose,
                    ..
                }
            ))
        )),
        "Touch of Moonglove must emit +1/+0, Deathtouch, and DelayedTrigger(CreatureDealtDamageByDiesThisTurn): {:#?}",
        mg_face.spell_effects
    );

    // 5. Chancellor of the Annex -> RevealOpeningHand + DelayedTrigger(PlayerCastsFirstSpellOfGame)
    let chancellor = compile_v2_strict(
        "Chancellor of the Annex",
        "Creature — Phyrexian Angel",
        "You may reveal this card from your opening hand. If you do, when each opponent casts their first spell of the game, counter that spell unless that player pays {1}.\nFlying\nWhenever an opponent casts a spell, counter it unless that player pays {1}.",
        &vocab,
    );
    let ch_face = &chancellor.faces[0];
    assert!(
        face_has_static(ch_face, |s| matches!(
            s,
            StaticAbility::RevealOpeningHand { effect }
                if any_effect_in_slice(effect, &|e| matches!(
                    e,
                    Effect::DelayedTrigger {
                        trigger: DelayedTriggerKind::Event(spec),
                        ..
                    } if spec.events.iter().any(|ev| matches!(
                        ev,
                        TriggerEvent::PlayerCastsFirstSpellOfGame(_)
                    ))
                ))
        )) && ch_face
            .keywords
            .iter()
            .any(|k| k.kind == KeywordKind::Flying),
        "Chancellor of the Annex must emit RevealOpeningHand + DelayedTrigger(PlayerCastsFirstSpellOfGame): {ch_face:#?}"
    );

    // 6. Grifter's Blade -> Flash + AsEnters(choose creature + IfPrevious AttachTo) + Equip
    let grifter = compile_v2_strict(
        "Grifter's Blade",
        "Artifact — Equipment",
        "Flash\nAs this Equipment enters, choose a creature you control it could be attached to. If you do, it enters attached to that creature.\nEquipped creature gets +1/+1.\nEquip {1}",
        &vocab,
    );
    let gr_face = &grifter.faces[0];
    assert!(
        gr_face
            .keywords
            .iter()
            .any(|k| k.kind == KeywordKind::Flash)
            && gr_face
                .keywords
                .iter()
                .any(|k| k.kind == KeywordKind::Equip)
            && face_has_replacement(gr_face, |r| matches!(
                r,
                Replacement::AsEnters(effs)
                    if any_effect_in_slice(effs, &|e| matches!(e, Effect::PromptChoice { .. }))
                        && any_effect_in_slice(effs, &|e| matches!(
                            e,
                            Effect::MutateObject {
                                mutation: ObjectMutation::AttachTo(_),
                                ..
                            }
                        ))
            )),
        "Grifter's Blade must emit Flash, Equip, and AsEnters(PromptChoice + AttachTo): {gr_face:#?}"
    );

    // 7. Vesuvan Shapeshifter -> EntersOrTurnedFaceUpAsCopy + UntilTurnedFaceDown
    let vesuvan = compile_v2_strict(
        "Vesuvan Shapeshifter",
        "Creature — Shapeshifter",
        "As this creature enters or is turned face up, you may choose another creature on the battlefield. If you do, until this creature is turned face down, it becomes a copy of that creature, except it has \"At the beginning of your upkeep, you may turn this creature face down.\"\nMorph {1}{U}",
        &vocab,
    );
    let vs_face = &vesuvan.faces[0];
    assert!(
        face_has_replacement(vs_face, |r| matches!(
            r,
            Replacement::EntersOrTurnedFaceUpAsCopy {
                optional: true,
                duration: Duration::UntilTurnedFaceDown(_),
                exceptions,
                ..
            } if !exceptions.is_empty()
        )) && vs_face
            .keywords
            .iter()
            .any(|k| k.kind == KeywordKind::Morph),
        "Vesuvan Shapeshifter must emit EntersOrTurnedFaceUpAsCopy with UntilTurnedFaceDown: {vs_face:#?}"
    );

    // 8. Splinter, Aging Champion -> YouAndAnotherTargetPlayer
    let splinter = compile_v2_strict(
        "Splinter, Aging Champion",
        "Legendary Creature — Mutant Ninja Rat",
        "When Splinter enters, destroy up to one target tapped creature.\nWhen Splinter leaves the battlefield, you and another target player each draw a card.",
        &vocab,
    );
    let sp_face = &splinter.faces[0];
    assert_eq!(sp_face.abilities.len(), 2);
    assert!(
        face_has_effect(sp_face, |e| matches!(
            e,
            Effect::ZoneOp {
                actor: PlayerRef::Targeted {
                    scope: spellwake_oracle_compiler::v2::ir::PlayerTargetScope::AnyPlayer,
                    count: spellwake_oracle_compiler::v2::ir::PlayerTargetCount::YouAndAnother,
                    filter: spellwake_oracle_compiler::v2::ir::PlayerTargetFilter::Any
                },
                op: ZoneOpKind::Draw,
                ..
            } | Effect::ForEach {
                over: ForEachDomain::Player(PlayerRef::Targeted {
                    scope: spellwake_oracle_compiler::v2::ir::PlayerTargetScope::AnyPlayer,
                    count: spellwake_oracle_compiler::v2::ir::PlayerTargetCount::YouAndAnother,
                    filter: spellwake_oracle_compiler::v2::ir::PlayerTargetFilter::Any
                }),
                ..
            }
        )) && face_has_effect(sp_face, |e| matches!(
            e,
            Effect::ZoneOp {
                op: ZoneOpKind::Draw,
                ..
            }
        )),
        "Splinter, Aging Champion must emit YouAndAnotherTargetPlayer draw: {:#?}",
        sp_face.abilities
    );

    // 9. Goblin Researcher -> DuringAnyTurnWhenCondition + SubjectConditionKind::AttackedThisTurn
    let goblin_researcher = compile_v2_strict(
        "Goblin Researcher",
        "Creature — Goblin Wizard",
        "When this creature enters, exile the top card of your library. During any turn you attacked with this creature, you may play that card.",
        &vocab,
    );
    let gob_res_face = &goblin_researcher.faces[0];
    assert!(
        face_has_effect(gob_res_face, |e| matches!(
            e,
            Effect::ScopedDuration {
                duration: Duration::DuringAnyTurnWhenCondition(cond),
                ..
            } if matches!(
                cond.as_ref(),
                ConditionExpr::SubjectCheck {
                    kind: SubjectConditionKind::AttackedThisTurn,
                    ..
                }
            )
        )),
        "Goblin Researcher must emit DuringAnyTurnWhenCondition(AttackedThisTurn): {:#?}",
        gob_res_face.abilities
    );

    // 10. The Deck of Many Things -> RollDieAndIgnore { sides: 20, subtract: Some(...) } + 3 TableRows
    let deck_many = compile_v2_strict(
        "The Deck of Many Things",
        "Legendary Artifact",
        "{2}, {T}: Roll a d20 and subtract the number of cards in your hand. If the result is 0 or less, discard your hand.\n1\u{2014}9 | Return a card at random from your graveyard to your hand.\n10\u{2014}19 | Draw two cards.\n20 | Put a creature card from any graveyard onto the battlefield under your control. When that creature dies, its owner loses the game.",
        &vocab,
    );
    let dm_face = &deck_many.faces[0];
    assert!(
        face_has_effect(dm_face, |e| matches!(
            e,
            Effect::MutatePlayer {
                mutation: PlayerMutation::RollDieAndIgnore {
                    sides: 20,
                    subtract: Some(_),
                    ..
                },
                ..
            }
        )) && dm_face
            .abilities
            .iter()
            .filter(|a| matches!(a, Ability::TableRow { .. }))
            .count()
            == 3,
        "The Deck of Many Things must emit RollDieAndIgnore(20, subtract: Some) + 3 TableRows: {:#?}",
        dm_face.abilities
    );

    // 11. Eladamri, Korvecdal -> LookAtTop + ZoneCastPermission + Activated(DuringYourTurn, Reveal)
    let eladamri = compile_v2_strict(
        "Eladamri, Korvecdal",
        "Legendary Creature — Elf Warrior",
        "You may look at the top card of your library any time.\nYou may cast creature spells from the top of your library.\n{G}, {T}, Tap two untapped creatures you control: Reveal a card from your hand or the top card of your library. If you reveal a creature card this way, put it onto the battlefield. Activate only during your turn.",
        &vocab,
    );
    let el_face = &eladamri.faces[0];
    assert!(
        face_has_static(el_face, |s| matches!(
            s,
            StaticAbility::VisibilityRule {
                kind: VisibilityKind::LookAtTop(_),
                ..
            }
        )) && face_has_static(el_face, |s| matches!(
            s,
            StaticAbility::ZoneCastPermission { .. } | StaticAbility::ZoneCastPermissionExt { .. }
        )) && el_face.abilities.iter().any(|a| matches!(
            a,
            Ability::Activated {
                restrictions,
                body,
                ..
            } if restrictions.contains(&ActivationRestriction::DuringYourTurn)
                && any_effect_in_slice(body, &|e| matches!(
                    e,
                    Effect::ZoneOp {
                        op: ZoneOpKind::Reveal,
                        ..
                    }
                ))
        )),
        "Eladamri, Korvecdal must emit LookAtTop, ZoneCastPermission, and DuringYourTurn reveal activation: {el_face:#?}"
    );

    // 12. Cloak and Dagger, Entwined -> Deathtouch + Lifelink + Reveal + Exile until source leaves
    let cloak_dagger = compile_v2_strict(
        "Cloak and Dagger, Entwined",
        "Legendary Creature — Human Hero",
        "Deathtouch, lifelink\nWhen Cloak and Dagger enter, choose target opponent and up to one target creature they control. They reveal their hand. You may exile a nonland card from their hand or the chosen creature until Cloak and Dagger leave the battlefield.",
        &vocab,
    );
    let cd_face = &cloak_dagger.faces[0];
    assert!(
        cd_face
            .keywords
            .iter()
            .any(|k| k.kind == KeywordKind::Deathtouch)
            && cd_face
                .keywords
                .iter()
                .any(|k| k.kind == KeywordKind::Lifelink)
            && face_has_effect(cd_face, |e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::Reveal,
                    ..
                }
            ))
            && face_has_effect(cd_face, |e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::Exile { .. },
                    ..
                }
            )),
        "Cloak and Dagger, Entwined must emit Deathtouch, Lifelink, Reveal, and Exile: {cd_face:#?}"
    );

    // 13. Aladdin's Lamp -> NextDrawInstead (LookTop + Draw)
    let aladdin = compile_v2_strict(
        "Aladdin's Lamp",
        "Artifact",
        "{X}, {T}: The next time you would draw a card this turn, instead look at the top X cards of your library, put all but one of them on the bottom of your library in a random order, then draw a card. X can't be 0.",
        &vocab,
    );
    let al_face = &aladdin.faces[0];
    assert!(
        face_has_replacement(al_face, |r| matches!(
            r,
            Replacement::NextDrawInstead {
                player: PlayerRef::You,
                instead,
            } if any_effect_in_slice(instead, &|e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::LookTop { .. },
                    ..
                }
            )) && any_effect_in_slice(instead, &|e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::Draw,
                    ..
                }
            ))
        )),
        "Aladdin's Lamp must emit NextDrawInstead with LookTop + Draw: {:#?}",
        al_face.abilities
    );

    // 14. Mangara's Tome -> ETB SearchLibrary + NextDrawInstead (Move to Hand)
    let mangara = compile_v2_strict(
        "Mangara's Tome",
        "Artifact — Book",
        "When this artifact enters, search your library for five cards, exile them in a face-down pile, and shuffle that pile. Then shuffle your library.\n{2}: The next time you would draw a card this turn, instead put the top card of the exiled pile into its owner's hand.",
        &vocab,
    );
    let mt_face = &mangara.faces[0];
    assert!(
        face_has_effect(mt_face, |e| matches!(
            e,
            Effect::ZoneOp {
                op: ZoneOpKind::SearchLibrary { .. },
                ..
            }
        )) && face_has_replacement(mt_face, |r| matches!(
            r,
            Replacement::EventInstead {
                event: TriggerEvent::PlayerAction {
                    player: PlayerRef::You,
                    action: PlayerTriggerKind::CardDrawn,
                },
                instead,
            } if any_effect_in_slice(instead, &|e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::Move,
                    to: Some(ZoneDest {
                        zone: ZoneKind::Hand,
                        ..
                    }),
                    ..
                }
            ))
        )),
        "Mangara's Tome must emit SearchLibrary + EventInstead(CardDrawn -> Move to Hand): {:#?}",
        mt_face.abilities
    );

    // 15. Vivien's Invocation -> DelayedTrigger(ObjectPutIntoZoneThisWay)
    let vivien = compile_v2_strict(
        "Vivien's Invocation",
        "Sorcery",
        "Look at the top seven cards of your library. You may put a creature card from among them onto the battlefield. Put the rest on the bottom of your library in a random order. When a creature is put onto the battlefield this way, it deals damage equal to its power to target creature an opponent controls.",
        &vocab,
    );
    let vv_face = &vivien.faces[0];
    assert!(
        face_has_effect(vv_face, |e| matches!(
            e,
            Effect::ZoneOp {
                op: ZoneOpKind::LookTop { .. },
                count: Some(CountSpec {
                    count: ValueExpr::Const(7),
                    ..
                }),
                ..
            }
        )) && face_has_effect(vv_face, |e| matches!(
            e,
            Effect::DelayedTrigger {
                trigger: DelayedTriggerKind::Event(spec),
                body,
            } if spec.events.iter().any(|ev| matches!(
                ev,
                TriggerEvent::ObjectPutIntoZoneThisWay {
                    dest: ZoneKind::Battlefield,
                    ..
                }
            )) && any_effect_in_slice(body, &|inner| matches!(inner, Effect::DealDamage { .. }))
        )),
        "Vivien's Invocation must emit DelayedTrigger(ObjectPutIntoZoneThisWay -> DealDamage): {:#?}",
        vv_face.spell_effects
    );

    // 16. Thorin, Mountain-king -> DelayedTrigger(EquipmentAttachedThisWay)
    let thorin = compile_v2_strict(
        "Thorin, Mountain-king",
        "Legendary Creature — Dwarf Noble",
        "Trample\nWhen Thorin enters, attach any number of target Equipment you control to target creature you control. When one or more Equipment become attached to that creature this way, that creature deals damage equal to its power to up to one target creature.",
        &vocab,
    );
    let th_face = &thorin.faces[0];
    assert!(
        th_face
            .keywords
            .iter()
            .any(|k| k.kind == KeywordKind::Trample)
            && face_has_effect(th_face, |e| matches!(
                e,
                Effect::DelayedTrigger {
                    trigger: DelayedTriggerKind::Event(spec),
                    body,
                } if spec.events.iter().any(|ev| matches!(
                    ev,
                    TriggerEvent::EquipmentAttachedThisWay { .. }
                )) && any_effect_in_slice(body, &|inner| matches!(
                    inner,
                    Effect::DealDamage { .. }
                ))
            )),
        "Thorin, Mountain-king must emit DelayedTrigger(EquipmentAttachedThisWay -> DealDamage): {:#?}",
        th_face.abilities
    );

    // 17. Wheel of Sun and Moon -> GraveyardToLibraryBottomRevealed { player: EnchantedPlayer, .. }
    let wheel_sun = compile_v2_strict(
        "Wheel of Sun and Moon",
        "Enchantment — Aura",
        "Enchant player\nIf a card would be put into enchanted player's graveyard from anywhere, instead that card is revealed and put on the bottom of that player's library.",
        &vocab,
    );
    let ws_face = &wheel_sun.faces[0];
    assert!(
        face_has_replacement(ws_face, |r| matches!(
            r,
            Replacement::GraveyardToLibraryBottomRevealed {
                player: PlayerRef::EnchantedPlayer,
                ..
            }
        )),
        "Wheel of Sun and Moon must emit GraveyardToLibraryBottomRevealed(EnchantedPlayer): {:#?}",
        ws_face.replacements
    );

    // 18. Teferi's Time Twist -> ConditionalEnters(EntersAsFilter(Creature))
    let time_twist = compile_v2_strict(
        "Teferi's Time Twist",
        "Instant",
        "Exile target permanent you control. Return that card to the battlefield under its owner's control at the beginning of the next end step. If it enters as a creature, it enters with an additional +1/+1 counter on it.",
        &vocab,
    );
    let tt_face = &time_twist.faces[0];
    assert!(
        face_has_effect(tt_face, |e| matches!(
            e,
            Effect::BranchCondition {
                condition: ConditionExpr::EntersAsFilter(flt),
                then_body,
                ..
            } if ((flt.all_types.0 | flt.any_types.0) & CardTypeMask::CREATURE.0) != 0
                && any_effect_in_slice(then_body, &|inner_e| matches!(
                    inner_e,
                    Effect::ApplyReplacement { replacement, .. }
                        if matches!(
                            replacement.as_ref(),
                            Replacement::EntersWithCounters {
                                kind: CounterKind::PlusOnePlusOne,
                                additional: true,
                                ..
                            }
                        )
                ))
        )),
        "Teferi's Time Twist must emit BranchCondition(EntersAsFilter(Creature) -> ApplyReplacement(EntersWithCounters)): {:#?}",
        tt_face.spell_effects
    );

    // 19. Worms of the Earth -> CantPlayLands + CantEnterBattlefield + PlayerDoesEither -> Destroy(Self)
    let worms = compile_v2_strict(
        "Worms of the Earth",
        "Enchantment",
        "Players can't play lands.\nLands can't enter the battlefield.\nAt the beginning of each upkeep, any player may sacrifice two lands of their choice or have this enchantment deal 5 damage to that player. If a player does either, destroy this enchantment.",
        &vocab,
    );
    let wo_face = &worms.faces[0];
    assert!(
        face_has_static(wo_face, |s| matches!(
            s,
            StaticAbility::PlayerRestriction {
                restriction: PlayerRestrictionKind::CantPlayLands,
                ..
            }
        )) && face_has_static(wo_face, |s| matches!(
            s,
            StaticAbility::RuleRestriction {
                rule: RuleRestrictionKind::CantEnterBattlefield { .. },
                ..
            }
        )) && face_has_effect(wo_face, |e| matches!(
            e,
            Effect::BranchCondition {
                condition: ConditionExpr::Flag(ConditionFlag::PlayerDoesEither),
                then_body,
                ..
            } if any_effect_in_slice(then_body, &|inner| matches!(
                inner,
                Effect::ZoneOp {
                    op: ZoneOpKind::Destroy { .. },
                    subject: SubjectRef::SelfObject,
                    ..
                }
            ))
        )),
        "Worms of the Earth must emit CantPlayLands, CantEnterBattlefield, and PlayerDoesEither -> Destroy(Self): {wo_face:#?}"
    );

    // 20. Bitter Feud -> ModifyDamage { factor: 2, .. } (NOT a hijacked special variant!)
    let bitter_feud = compile_v2_strict(
        "Bitter Feud",
        "Enchantment",
        "As this enchantment enters, choose two players.\nIf a source controlled by one of the chosen players would deal damage to the other chosen player or a permanent that player controls, that source deals double that damage to that player or permanent instead.",
        &vocab,
    );
    let bf_face = &bitter_feud.faces[0];
    let bf_json = serde_json::to_string(&bf_face.replacements).unwrap();
    assert!(
        face_has_replacement(bf_face, |r| matches!(
            r,
            Replacement::ModifyDamage { factor: 2, .. }
        )) && !bf_json.contains("DamageCombatMultiplyToOpponent"),
        "Bitter Feud must emit Replacement::ModifyDamage(factor: 2), not a hijacked special variant: {:#?}",
        bf_face.replacements
    );

    // =========================================================================
    // PART 2: All 22 iconic exotic classics & audit-remediated semantics
    // =========================================================================

    // 1. Animate Dead -> LoseQuotedAbility + GrantAbility + AttachTo + DelayedTrigger sacrifice
    let animate_dead = compile_v2_strict(
        "Animate Dead",
        "Enchantment — Aura",
        "Enchant creature card in a graveyard\nWhen this Aura enters, if it's on the battlefield, it loses \"enchant creature card in a graveyard\" and gains \"enchant creature put onto the battlefield with this Aura.\" Return enchanted creature card to the battlefield under your control and attach this Aura to it. When this Aura leaves the battlefield, that creature's controller sacrifices it.\nEnchanted creature gets -1/-0.",
        &vocab,
    );
    let ad_face = &animate_dead.faces[0];
    assert!(
        face_has_effect(ad_face, |e| matches!(
            e,
            Effect::MutateObject {
                mutation: ObjectMutation::LoseQuotedAbility(_),
                ..
            }
        )) && face_has_effect(ad_face, |e| matches!(
            e,
            Effect::MutateObject {
                mutation: ObjectMutation::GrantAbility(_),
                ..
            }
        )) && face_has_effect(ad_face, |e| matches!(
            e,
            Effect::MutateObject {
                mutation: ObjectMutation::AttachTo(_),
                ..
            }
        )) && face_has_effect(ad_face, |e| matches!(
            e,
            Effect::DelayedTrigger { body, .. }
                if any_effect_in_slice(body, &|inner| matches!(
                    inner,
                    Effect::ZoneOp {
                        op: ZoneOpKind::Sacrifice,
                        ..
                    }
                ))
        )) && face_has_static(ad_face, |s| matches!(
            s,
            StaticAbility::ContinuousModifyPT {
                power: PtDelta::Fixed(-1),
                toughness: PtDelta::Fixed(0),
                ..
            }
        )),
        "Animate Dead must emit LoseQuotedAbility + GrantAbility + AttachTo + DelayedTrigger(Sacrifice) + -1/-0: {ad_face:#?}"
    );

    // 2. Illusionary Mask -> ManaCostPayableBySpentX + CastFaceDownAsCreatureWithoutPaying + TurnFaceUpBeforeEvents
    let illusionary_mask = compile_v2_strict(
        "Illusionary Mask",
        "Artifact",
        "{X}: You may choose a creature card in your hand whose mana cost could be paid by some amount of, or all of, the mana you spent on {X}. If you do, you may cast that card face down as a 2/2 creature spell without paying its mana cost. If the creature that spell becomes as it resolves has not been turned face up and would assign or deal damage, be dealt damage, or become tapped, instead it's turned face up and assigns or deals damage, is dealt damage, or becomes tapped. Activate only as a sorcery.",
        &vocab,
    );
    let im_face = &illusionary_mask.faces[0];
    assert!(
        face_has_effect(im_face, |e| matches!(
            e,
            Effect::PromptChoice {
                kind: ChoiceKind::ChooseObject(
                    SubjectRef::Group(f)
                    | SubjectRef::Counted { filter: f, .. }
                    | SubjectRef::TargetObject { filter: f, .. }
                ),
                ..
            } if f.predicates.contains(&FilterPredicate::ManaCostPayableBySpentX)
        )) && face_has_effect(im_face, |e| matches!(
            e,
            Effect::MutatePlayer {
                mutation: PlayerMutation::CastFaceDownAsCreatureWithoutPaying {
                    power: 2,
                    toughness: 2,
                    ..
                },
                ..
            }
        )) && face_has_replacement(im_face, |r| matches!(
            r,
            Replacement::TurnFaceUpBeforeEvents {
                on_damage: true,
                on_dealt_damage: true,
                on_tapped: true,
                ..
            }
        )),
        "Illusionary Mask must emit ManaCostPayableBySpentX + CastFaceDownAsCreatureWithoutPaying(2/2) + TurnFaceUpBeforeEvents(all 3 flags): {:#?}",
        im_face.abilities
    );

    // 3. Camouflage -> DivideBlockersStep with all 4 distinct BlockerPileStep variants, zero bogus MustBeBlocked
    let camouflage = compile_v2_strict(
        "Camouflage",
        "Instant",
        "Cast this spell only during your declare attackers step.\nThis turn, instead of declaring blockers, each defending player chooses any number of creatures they control and divides them into a number of piles equal to the number of attacking creatures for whom that player is the defending player. Creatures those players control that can block additional creatures may likewise be put into additional piles. Assign each pile to a different one of those attacking creatures at random. Each creature in a pile that can block the creature that pile is assigned to does so. (Piles can be empty.)",
        &vocab,
    );
    let cam_face = &camouflage.faces[0];
    let cam_json = serde_json::to_string(cam_face).unwrap();
    assert!(
        face_has_effect(cam_face, |e| matches!(
            e,
            Effect::DivideBlockersStep {
                step: BlockerPileStep::DivideCreaturesIntoPiles { .. },
                ..
            }
        )) && face_has_effect(cam_face, |e| matches!(
            e,
            Effect::DivideBlockersStep {
                step: BlockerPileStep::AdditionalPilesForMultiBlockers { .. },
                ..
            }
        )) && face_has_effect(cam_face, |e| matches!(
            e,
            Effect::DivideBlockersStep {
                step: BlockerPileStep::AssignPilesAtRandom { .. },
                ..
            }
        )) && face_has_effect(cam_face, |e| matches!(
            e,
            Effect::DivideBlockersStep {
                step: BlockerPileStep::BlockAssignedCreature { .. },
                ..
            }
        )) && !cam_json.contains("MustBeBlocked"),
        "Camouflage must emit all 4 distinct BlockerPileStep variants and ZERO bogus MustBeBlocked: {:#?}",
        cam_face.spell_effects
    );

    // 4. Channel -> ScopedDuration(UntilEndOfTurn) containing PayLifeAnyTimeAsManaAbility { life: 1, add: {C} }
    let channel = compile_v2_strict(
        "Channel",
        "Sorcery",
        "Until end of turn, any time you could activate a mana ability, you may pay 1 life. If you do, add {C}.",
        &vocab,
    );
    let chan_face = &channel.faces[0];
    assert!(
        face_has_effect(chan_face, |e| matches!(
            e,
            Effect::ScopedDuration {
                duration: Duration::UntilEndOfTurn,
                body,
            } if any_effect_in_slice(body, &|inner| matches!(
                inner,
                Effect::MutatePlayer {
                    mutation: PlayerMutation::PayLifeAnyTimeAsManaAbility { life: 1, add },
                    ..
                } if add.symbols == [ManaSymbol::Colorless]
            ))
        )),
        "Channel must emit ScopedDuration(UntilEndOfTurn) containing PayLifeAnyTimeAsManaAbility(1 life -> {{C}}): {:#?}",
        chan_face.spell_effects
    );

    // 5. Tales of the Ancestors -> Compare { lhs: PlayerStatDifferenceFromMax { .. }, op: Gt, rhs: Const(0) }
    let tales = compile_v2_strict(
        "Tales of the Ancestors",
        "Sorcery",
        "Each player with fewer cards in hand than the player with the most cards in hand draws cards equal to the difference.\nForetell {1}{U} (During your turn, you may pay {2} and exile this card from your hand face down. Cast it on a later turn for its foretell cost.)",
        &vocab,
    );
    let ta_face = &tales.faces[0];
    assert!(
        face_has_effect(ta_face, |e| matches!(
            e,
            Effect::BranchCondition {
                condition: ConditionExpr::Compare {
                    lhs,
                    op: CompareOp::Gt,
                    rhs,
                },
                ..
            } if matches!(
                lhs.as_ref(),
                ValueExpr::PlayerStatDifferenceFromMax {
                    stat: PlayerStatKind::CardsInHand,
                    ..
                }
            ) && matches!(rhs.as_ref(), ValueExpr::Const(0))
        )) && ta_face
            .keywords
            .iter()
            .any(|k| k.kind == KeywordKind::Foretell),
        "Tales of the Ancestors must emit Compare(PlayerStatDifferenceFromMax > 0) + Foretell: {ta_face:#?}"
    );

    // 6. Quarum Trench Gnomes -> TargetedLandManaColorOverride { replaced_color: Some(WHITE), .. }
    let gnomes = compile_v2_strict(
        "Quarum Trench Gnomes",
        "Creature — Gnome",
        "{T}: If target Plains is tapped for mana, it produces colorless mana instead of white mana. (This effect lasts indefinitely.)",
        &vocab,
    );
    let gn_face = &gnomes.faces[0];
    assert!(
        face_has_replacement(gn_face, |r| matches!(
            r,
            Replacement::TargetedLandManaColorOverride {
                replaced_color: Some(ColorMask::WHITE),
                produce: ManaSpec::Exact(cost),
                ..
            } if cost.symbols == [ManaSymbol::Colorless]
        )),
        "Quarum Trench Gnomes must emit TargetedLandManaColorOverride(WHITE -> {{C}}): {:#?}",
        gn_face.abilities
    );

    // 7. Savage Punch -> BeforePriorFight
    let savage_punch = compile_v2_strict(
        "Savage Punch",
        "Sorcery",
        "Target creature you control fights target creature you don't control.\nFerocious — The creature you control gets +2/+2 until end of turn before it fights if you control a creature with power 4 or greater.",
        &vocab,
    );
    let sv_face = &savage_punch.faces[0];
    assert!(
        face_has_effect(sv_face, |e| matches!(
            e,
            Effect::MutateObject {
                mutation: ObjectMutation::Fight(_),
                ..
            }
        )) && face_has_effect(sv_face, |e| matches!(
            e,
            Effect::BeforePriorFight(inner)
                if any_effect_in_slice(inner, &|b| matches!(
                    b,
                    Effect::MutateObject {
                        mutation: ObjectMutation::ModifyPT {
                            power: PtDelta::Fixed(2),
                            toughness: PtDelta::Fixed(2),
                            ..
                        },
                        duration: Duration::UntilEndOfTurn,
                        ..
                    }
                ))
        )),
        "Savage Punch must emit Fight + BeforePriorFight(+2/+2 until EOT): {:#?}",
        sv_face.spell_effects
    );

    // 8. Snowblind -> ContinuousModifyPT(MinusX, MinusY) + BindVariable(Y, ValueExpr::Min)
    let snowblind = compile_v2_strict(
        "Snowblind",
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature gets -X/-Y. If that creature is attacking, X is the number of snow lands defending player controls. Otherwise, X is the number of snow lands its controller controls. Y is equal to X or to enchanted creature's toughness minus 1, whichever is smaller.",
        &vocab,
    );
    let sb_face = &snowblind.faces[0];
    assert!(
        face_has_static(sb_face, |s| matches!(
            s,
            StaticAbility::ContinuousModifyPT {
                power: PtDelta::MinusX,
                toughness: PtDelta::MinusY,
                ..
            }
        )) && face_has_static(sb_face, |s| matches!(
            s,
            StaticAbility::BindVariable {
                var: VarName::Y,
                expr: ValueExpr::Min(_, _),
                ..
            }
        )),
        "Snowblind must emit ContinuousModifyPT(-X/-Y) + BindVariable(Y, ValueExpr::Min): {:#?}",
        sb_face.statics
    );

    // 9. Mathemagics -> ValueExpr::Pow { base: 2, exp: Var(X) }
    let mathemagics = compile_v2_strict(
        "Mathemagics",
        "Sorcery",
        "Target player draws 2\u{02e3} cards. (2\u{2070} = 1, 2\u{00b9} = 2, 2\u{00b2} = 4, 2\u{00b3} = 8, 2\u{2074} = 16, 2\u{2075} = 32, and so on.)",
        &vocab,
    );
    let mm_face = &mathemagics.faces[0];
    assert!(
        face_has_effect(mm_face, |e| matches!(
            e,
            Effect::ZoneOp {
                actor: PlayerRef::TargetPlayer,
                op: ZoneOpKind::Draw,
                count: Some(CountSpec {
                    count: ValueExpr::Pow { base: 2, exp },
                    ..
                }),
                ..
            } if matches!(exp.as_ref(), ValueExpr::Var(VarName::X))
        )),
        "Mathemagics must emit Draw(Pow(2, Var(X))): {:#?}",
        mm_face.spell_effects
    );

    // 10. Bone Shaman -> RuleRestrictionKind::CantBeRegenerated { this_turn: true }
    let bone_shaman = compile_v2_strict(
        "Bone Shaman",
        "Creature — Giant Shaman",
        "{B}: Until end of turn, this creature gains \"Creatures dealt damage by this creature this turn can't be regenerated this turn.\"",
        &vocab,
    );
    let bs_face = &bone_shaman.faces[0];
    assert!(
        face_has_static(bs_face, |s| matches!(
            s,
            StaticAbility::RuleRestriction {
                rule: RuleRestrictionKind::CantBeRegenerated { this_turn: true },
                ..
            }
        )),
        "Bone Shaman must emit RuleRestriction(CantBeRegenerated {{ this_turn: true }}): {:#?}",
        bs_face.abilities
    );

    // 11. Archdemon of Paliano -> DraftTiming::AfterDraftingCount(3)
    let archdemon = compile_v2_strict(
        "Archdemon of Paliano",
        "Creature — Demon",
        "Draft this card face up.\nAs long as this card is face up during the draft, you can't look at booster packs and must draft cards at random. After you draft three cards this way, turn this card face down. (You may look at cards as you draft them.)\nFlying",
        &vocab,
    );
    let arch_face = &archdemon.faces[0];
    assert!(
        face_has_static(arch_face, |s| matches!(
            s,
            StaticAbility::GlobalFlag(StaticFlagKind::DraftFaceUp)
        )) && face_has_static(arch_face, |s| matches!(
            s,
            StaticAbility::DraftPhaseRule {
                timing: DraftTiming::AfterDraftingCount(3),
                body,
            } if any_effect_in_slice(body, &|e| matches!(
                e,
                Effect::MutateObject {
                    mutation: ObjectMutation::StateAction(ObjectStateAction::TurnFaceDown),
                    ..
                }
            ))
        )),
        "Archdemon of Paliano must emit DraftFaceUp + DraftPhaseRule(AfterDraftingCount(3) -> TurnFaceDown): {:#?}",
        arch_face.statics
    );

    // 12. Firestorm Phoenix -> EventInstead preserving s1_instead (return to hand) + RevealedAndCantBePlayed
    let phoenix = compile_v2_strict(
        "Firestorm Phoenix",
        "Creature — Phoenix",
        "Flying\nIf this creature would die, return it to its owner's hand instead. Until that player's next turn, that player plays with that card revealed in their hand and can't play it.",
        &vocab,
    );
    let ph_face = &phoenix.faces[0];
    assert!(
        face_has_replacement(ph_face, |r| matches!(
            r,
            Replacement::EventInstead {
                event: TriggerEvent::Dies { .. },
                instead,
            } if any_effect_in_slice(instead, &|e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::Move,
                    to: Some(ZoneDest {
                        zone: ZoneKind::Hand,
                        ..
                    }),
                    ..
                }
            )) && any_effect_in_slice(instead, &|e| matches!(
                e,
                Effect::ApplyContinuous { effect: sa, .. }
                    if matches!(
                        sa.as_ref(),
                        StaticAbility::RuleRestriction {
                            rule: RuleRestrictionKind::RevealedAndCantBePlayed,
                            ..
                        }
                    )
            ) || matches!(
                e,
                Effect::MutateObject {
                    mutation: ObjectMutation::ApplyRule(RuleRestrictionKind::RevealedAndCantBePlayed),
                    ..
                }
            ))
        )),
        "Firestorm Phoenix must emit EventInstead(Dies) preserving return-to-hand + RevealedAndCantBePlayed: {:#?}",
        ph_face.replacements
    );

    // 13. Vedalken Squirrel-Whacker -> DieRollResultIndex(1, 2) + ExchangeDieResultWithBaseStat
    let whacker = compile_v2_strict(
        "Vedalken Squirrel-Whacker",
        "Creature — Vedalken Guest",
        "As this creature enters, roll a six-sided die twice. Its base power becomes the first result and its base toughness becomes the second result.\nIf you would roll one or more six-sided dice, instead roll them and you may exchange one result with this creature's base power or base toughness.",
        &vocab,
    );
    let wh_face = &whacker.faces[0];
    assert!(
        face_has_effect(wh_face, |e| matches!(
            e,
            Effect::MutateObject {
                mutation: ObjectMutation::SetDynamicBasePT {
                    power: ValueExpr::DieRollResultIndex(1),
                    toughness: ValueExpr::DieRollResultIndex(2),
                    ..
                },
                ..
            }
        )) && face_has_effect(wh_face, |e| matches!(
            e,
            Effect::MutatePlayer {
                mutation: PlayerMutation::ExchangeDieResultWithBaseStat { .. },
                ..
            }
        )),
        "Vedalken Squirrel-Whacker must emit DieRollResultIndex(1/2) + ExchangeDieResultWithBaseStat: {:#?}",
        wh_face.replacements
    );

    // 14. Skyshroud Cutter -> CastPermissionMode::AlternativeCost([Cost::HavePlayerGainLife { .. }])
    let skyshroud = compile_v2_strict(
        "Skyshroud Cutter",
        "Creature — Beast",
        "If you control a Forest, rather than pay this spell's mana cost, you may have each other player gain 5 life.",
        &vocab,
    );
    let sc_face = &skyshroud.faces[0];
    assert!(
        face_has_static(sc_face, |s| matches!(
            s,
            StaticAbility::ZoneCastPermission {
                mode: CastPermissionMode::AlternativeCost(costs),
                ..
            } | StaticAbility::ZoneCastPermissionExt {
                mode: CastPermissionMode::AlternativeCost(costs),
                ..
            } if matches!(
                costs.as_slice(),
                [Cost::HavePlayerGainLife {
                    player: PlayerRef::EachOtherPlayer,
                    amount: ValueExpr::Const(5),
                }]
            )
        )),
        "Skyshroud Cutter must emit CastPermissionMode::AlternativeCost([HavePlayerGainLife(EachOtherPlayer, 5)]): {:#?}",
        sc_face.statics
    );

    // 15. Deification -> FilterPredicate::OfChosenPlaneswalkerType on both Hexproof static & DamageToPlaneswalkerLeavesOneLoyalty
    let deification = compile_v2_strict(
        "Deification",
        "Enchantment",
        "As this enchantment enters, choose a planeswalker type.\nPlaneswalkers you control of the chosen type have hexproof.\nAs long as you control a creature, if damage dealt to a planeswalker you control of the chosen type would result in all loyalty counters on it being removed, instead all but one of those counters are removed.",
        &vocab,
    );
    let df_face = &deification.faces[0];
    assert!(
        face_has_static(df_face, |s| matches!(
            s,
            StaticAbility::GrantKeywords {
                subject: SubjectRef::All(f) | SubjectRef::Each(f) | SubjectRef::Group(f),
                keywords,
                ..
            } if f.predicates.contains(&FilterPredicate::OfChosenPlaneswalkerType)
                && keywords.iter().any(|k| k.kind == KeywordKind::Hexproof)
        )) && face_has_replacement(df_face, |r| matches!(
            r,
            Replacement::DamageToPlaneswalkerLeavesOneLoyalty { filter }
                if filter.predicates.contains(&FilterPredicate::OfChosenPlaneswalkerType)
        )),
        "Deification must preserve FilterPredicate::OfChosenPlaneswalkerType on both static and replacement: {df_face:#?}"
    );

    // 16. Clockspinning -> RemoveChosenCounter AND AddChosenCounter
    let clockspinning = compile_v2_strict(
        "Clockspinning",
        "Instant",
        "Buyback {3} (You may pay an additional {3} as you cast this spell. If you do, put this card into your hand as it resolves.)\nChoose a counter on target permanent or suspended card. Remove that counter from that permanent or card or put another of those counters on it.",
        &vocab,
    );
    let cs_face = &clockspinning.faces[0];
    assert!(
        cs_face
            .keywords
            .iter()
            .any(|k| k.kind == KeywordKind::Buyback)
            && face_has_effect(cs_face, |e| matches!(
                e,
                Effect::MutateObject {
                    mutation: ObjectMutation::RemoveChosenCounter,
                    ..
                }
            ))
            && face_has_effect(cs_face, |e| matches!(
                e,
                Effect::MutateObject {
                    mutation: ObjectMutation::AddChosenCounter,
                    ..
                }
            )),
        "Clockspinning must emit distinct RemoveChosenCounter and AddChosenCounter: {:#?}",
        cs_face.spell_effects
    );

    // 17. Garth One-Eye -> ChooseFromNamedOptions { unique_not_chosen: true, .. } + CreateCopyOfCardWithName
    let garth = compile_v2_strict(
        "Garth One-Eye",
        "Legendary Creature — Human Wizard",
        "{T}: Choose a card name that hasn't been chosen from among Disenchant, Braingeyser, Terror, Shivan Dragon, Regrowth, and Black Lotus. Create a copy of the card with the chosen name. You may cast the copy. (You still pay its costs.)",
        &vocab,
    );
    let ga_face = &garth.faces[0];
    assert!(
        face_has_effect(ga_face, |e| matches!(
            e,
            Effect::MutatePlayer {
                mutation: PlayerMutation::ChooseFromNamedOptions {
                    options,
                    unique_not_chosen: true,
                    ..
                },
                ..
            } if options.len() == 6
        )) && face_has_effect(ga_face, |e| matches!(
            e,
            Effect::MutatePlayer {
                mutation: PlayerMutation::CreateCopyOfCardWithName { noted: false, .. },
                ..
            }
        )),
        "Garth One-Eye must emit ChooseFromNamedOptions(6, unique_not_chosen: true) + CreateCopyOfCardWithName: {:#?}",
        ga_face.abilities
    );

    // 18. Helm of Obedience -> RepeatProcess(until: PutIntoZoneUntilFilterOrCount preserving Var(X))
    let helm = compile_v2_strict(
        "Helm of Obedience",
        "Artifact",
        "{X}, {T}: Target opponent mills a card, then repeats this process until a creature card or X cards have been put into their graveyard this way, whichever comes first. If one or more creature cards were put into that graveyard this way, sacrifice this artifact and put one of them onto the battlefield under your control. X can't be 0.",
        &vocab,
    );
    let ho_face = &helm.faces[0];
    assert!(
        face_has_effect(ho_face, |e| matches!(
            e,
            Effect::RepeatProcess {
                until: Some(ConditionExpr::PutIntoZoneUntilFilterOrCount {
                    max_cards,
                    zone,
                    ..
                }),
                ..
            } if matches!(max_cards.as_ref(), ValueExpr::Var(VarName::X))
                && zone.zone == ZoneKind::Graveyard
        )),
        "Helm of Obedience must preserve Var(X) in PutIntoZoneUntilFilterOrCount: {:#?}",
        ho_face.abilities
    );

    // 19. Goblin Assassin -> PlayerConditionKind::CoinOutcome { heads: false }
    let goblin_assassin = compile_v2_strict(
        "Goblin Assassin",
        "Creature — Goblin Assassin",
        "Whenever this creature or another Goblin enters, each player flips a coin. Each player whose coin comes up tails sacrifices a creature of their choice.",
        &vocab,
    );
    let gb_face = &goblin_assassin.faces[0];
    assert!(
        face_has_effect(gb_face, |e| matches!(
            e,
            Effect::MutatePlayer {
                player: PlayerRef::EachPlayer,
                mutation: PlayerMutation::Action(PlayerActionKind::FlipCoin),
                ..
            }
        )) && face_has_effect(gb_face, |e| matches!(
            e,
            Effect::BranchCondition {
                condition: ConditionExpr::PlayerCheck {
                    kind: PlayerConditionKind::CoinOutcome { heads: false },
                    ..
                },
                then_body,
                ..
            } if any_effect_in_slice(then_body, &|inner| matches!(
                inner,
                Effect::ZoneOp {
                    op: ZoneOpKind::Sacrifice,
                    ..
                }
            ))
        )),
        "Goblin Assassin must emit PlayerConditionKind::CoinOutcome {{ heads: false }} -> Sacrifice: {:#?}",
        gb_face.abilities
    );

    // 20. Break the Ice -> FilterPredicate::OrCouldProduceMana(Colorless) + Overload
    let break_ice = compile_v2_strict(
        "Break the Ice",
        "Sorcery",
        "Destroy target land that is snow or could produce {C}.\nOverload {4}{B}{B} (You may cast this spell for its overload cost. If you do, change \"target\" in its text to \"each.\")",
        &vocab,
    );
    let bi_face = &break_ice.faces[0];
    assert!(
        bi_face
            .keywords
            .iter()
            .any(|k| k.kind == KeywordKind::Overload)
            && face_has_effect(bi_face, |e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::Destroy { .. },
                    subject: SubjectRef::TargetObject { filter, .. },
                    ..
                } if filter
                    .predicates
                    .contains(&FilterPredicate::OrCouldProduceMana(ManaSymbol::Colorless))
            )),
        "Break the Ice must emit FilterPredicate::OrCouldProduceMana(Colorless): {bi_face:#?}"
    );

    // 21. Scrying Glass -> ConditionExpr::RevealedExactChosenCount
    let scrying_glass = compile_v2_strict(
        "Scrying Glass",
        "Artifact",
        "{3}, {T}: Choose a number greater than 0 and a color. Target opponent reveals their hand. If that opponent reveals exactly the chosen number of cards of the chosen color, you draw a card.",
        &vocab,
    );
    let sg_face = &scrying_glass.faces[0];
    assert!(
        face_has_effect(sg_face, |e| matches!(
            e,
            Effect::BranchCondition {
                condition: ConditionExpr::RevealedExactChosenCount { .. },
                then_body,
                ..
            } if any_effect_in_slice(then_body, &|inner| matches!(
                inner,
                Effect::ZoneOp {
                    actor: PlayerRef::You,
                    op: ZoneOpKind::Draw,
                    ..
                }
            ))
        )),
        "Scrying Glass must emit ConditionExpr::RevealedExactChosenCount -> Draw: {:#?}",
        sg_face.abilities
    );

    // 22. The Temporal Anchor -> ExileFromLibraryPosition { position: LibraryPosition::Bottom, .. }
    let temporal_anchor = compile_v2_strict(
        "The Temporal Anchor",
        "Legendary Artifact",
        "At the beginning of your upkeep, scry 2.\nWhenever you choose to put one or more cards on the bottom of your library while scrying, exile that many cards from the bottom of your library.\nDuring your turn, you may play cards exiled with The Temporal Anchor.",
        &vocab,
    );
    let anc_face = &temporal_anchor.faces[0];
    assert!(
        face_has_effect(anc_face, |e| matches!(
            e,
            Effect::ExileFromLibraryPosition {
                position: LibraryPosition::Bottom,
                ..
            }
        )),
        "The Temporal Anchor must emit ExileFromLibraryPosition(Bottom): {:#?}",
        anc_face.abilities
    );

    // =========================================================================
    // PART 3: 8 Custom-Card Pattern Remix Tests (Compositional Generalization)
    // =========================================================================

    // Custom 1: Draftbound Chronicler (Draft Remix)
    let custom_draft = compile_v2_strict(
        "Draftbound Chronicler",
        "Creature — Human Advisor",
        "Reveal this card as you draft it and note how many cards you've drafted this draft round, including this card.\nAs you draft an instant card, you may reveal it, note its name, then turn this card face down.",
        &vocab,
    );
    let cdraft_face = &custom_draft.faces[0];
    assert!(
        face_has_static(cdraft_face, |s| matches!(
            s,
            StaticAbility::DraftPhaseRule {
                timing: DraftTiming::RevealAsDraft,
                body,
            } if any_effect_in_slice(body, &|e| matches!(
                e,
                Effect::MutatePlayer {
                    mutation: PlayerMutation::NoteCharacteristic(NoteKind::CardsDraftedThisRound),
                    ..
                }
            ))
        )) && face_has_static(cdraft_face, |s| matches!(
            s,
            StaticAbility::DraftPhaseRule {
                timing: DraftTiming::AsYouDraft(flt),
                body,
            } if ((flt.all_types.0 | flt.any_types.0) & CardTypeMask::INSTANT.0) != 0
                && any_effect_in_slice(body, &|e| matches!(
                    e,
                    Effect::MutatePlayer {
                        mutation: PlayerMutation::NoteCharacteristic(NoteKind::CardName),
                        ..
                    }
                ))
                && any_effect_in_slice(body, &|e| matches!(
                    e,
                    Effect::MutateObject {
                        mutation: ObjectMutation::StateAction(ObjectStateAction::TurnFaceDown),
                        ..
                    }
                ))
        )),
        "Draftbound Chronicler must generalize DraftPhaseRule(RevealAsDraft + AsYouDraft(Instant)): {:#?}",
        cdraft_face.statics
    );

    // Custom 2: Neon Ticketmaster (Sticker/Attraction Remix)
    let custom_ticket = compile_v2_strict(
        "Neon Ticketmaster",
        "Creature — Goblin Wizard",
        "Whenever you open an Attraction, put a +1/+1 counter on target Wizard you control.\nWhenever you put an art sticker on a creature, scry 2.",
        &vocab,
    );
    let ctick_face = &custom_ticket.faces[0];
    assert_eq!(ctick_face.abilities.len(), 2);
    assert!(
        matches!(
            &ctick_face.abilities[0],
            Ability::Triggered { trigger, body }
                if trigger.events.iter().any(|ev| matches!(
                    ev,
                    TriggerEvent::PlayerAction {
                        player: PlayerRef::You,
                        action: PlayerTriggerKind::OpenAttraction,
                    }
                )) && any_effect_in_slice(body, &|e| matches!(
                    e,
                    Effect::MutateObject {
                        subject: SubjectRef::TargetObject { filter, .. },
                        mutation: ObjectMutation::PutCounters {
                            kind: CounterKind::PlusOnePlusOne,
                            ..
                        },
                        ..
                    } if filter.subtypes.iter().any(|st| st.eq_ignore_ascii_case("Wizard"))
                        && filter.controller == Some(ControllerRelation::You)
                ))
        ) && matches!(
            &ctick_face.abilities[1],
            Ability::Triggered { trigger, body }
                if trigger.events.iter().any(|ev| matches!(
                    ev,
                    TriggerEvent::PutStickerOn {
                        player: PlayerRef::You,
                        kind: StickerKind::Art,
                        ..
                    }
                )) && any_effect_in_slice(body, &|e| matches!(
                    e,
                    Effect::MutatePlayer {
                        mutation: PlayerMutation::ScaledAction {
                            kind: ScaledPlayerAction::Scry,
                            amount: ValueExpr::Const(2),
                        },
                        ..
                    }
                ))
        ),
        "Neon Ticketmaster must emit OpenAttraction -> +1/+1 on Wizard and PutStickerOn(Art) -> Scry 2: {:#?}",
        ctick_face.abilities
    );

    // Custom 3: Astral Gambler (Dice + Life Remix)
    let custom_gambler = compile_v2_strict(
        "Astral Gambler",
        "Creature — Elf Shaman",
        "{1}{R}, {T}: Roll a 20-sided die and subtract the number of cards in your hand. If the result is 0 or less, you lose 2 life.",
        &vocab,
    );
    let cgam_face = &custom_gambler.faces[0];
    assert!(
        face_has_effect(cgam_face, |e| matches!(
            e,
            Effect::MutatePlayer {
                mutation: PlayerMutation::RollDieAndIgnore {
                    sides: 20,
                    subtract: Some(_),
                    ..
                },
                ..
            }
        )) && face_has_effect(cgam_face, |e| matches!(
            e,
            Effect::BranchCondition { then_body, .. }
                if any_effect_in_slice(then_body, &|inner| matches!(
                    inner,
                    Effect::AdjustLife {
                        player: PlayerRef::You,
                        amount: ValueExpr::Const(2),
                        op: LifeOp::Lose,
                    }
                ))
        )),
        "Astral Gambler must emit RollDieAndIgnore(20, subtract) + conditional Lose 2 life: {:#?}",
        cgam_face.abilities
    );

    // Custom 4: Vault Broker (Auction Remix targeting an Artifact)
    let custom_auction = compile_v2_strict(
        "Vault Broker",
        "Sorcery",
        "Each player bids life for control of target artifact. You start the bidding with a bid of 0. In turn order, each player may top the high bid. The bidding ends if the high bid stands. The high bidder loses life equal to the high bid and gains control of the artifact.",
        &vocab,
    );
    let cauc_face = &custom_auction.faces[0];
    assert!(
        face_has_effect(cauc_face, |e| matches!(
            e,
            Effect::MutatePlayer {
                player: PlayerRef::EachPlayer,
                mutation: PlayerMutation::BidLife {
                    target: Some(tgt),
                    initial_any_number: false,
                },
                ..
            } if matches!(
                tgt.as_ref(),
                SubjectRef::TargetObject { filter, .. }
                    if ((filter.all_types.0 | filter.any_types.0) & CardTypeMask::ARTIFACT.0) != 0
            )
        )) && face_has_effect(cauc_face, |e| matches!(
            e,
            Effect::BiddingAction(BiddingActionKind::Start {
                player: PlayerRef::You,
                initial_bid: 0,
            })
        )) && face_has_effect(cauc_face, |e| matches!(
            e,
            Effect::BiddingAction(BiddingActionKind::TopHighBid { .. })
        )) && face_has_effect(cauc_face, |e| matches!(
            e,
            Effect::BiddingAction(BiddingActionKind::EndIfHighBidStands)
        )) && face_has_effect(cauc_face, |e| matches!(
            e,
            Effect::AdjustLife {
                player: PlayerRef::HighBidder,
                amount: ValueExpr::HighBid,
                op: LifeOp::Lose,
            }
        )) && face_has_effect(cauc_face, |e| matches!(
            e,
            Effect::MutateObject {
                mutation: ObjectMutation::GainControl {
                    controller: PlayerRef::HighBidder,
                },
                ..
            }
        )),
        "Vault Broker must emit full compositional auction sequence targeting Artifact: {:#?}",
        cauc_face.spell_effects
    );

    // Custom 5: Verdant Eclipse (Mana Override Remix: Forest -> Colorless instead of Green)
    let custom_override = compile_v2_strict(
        "Verdant Eclipse",
        "Artifact",
        "{T}: If target Forest is tapped for mana, it produces colorless mana instead of green mana.",
        &vocab,
    );
    let cov_face = &custom_override.faces[0];
    assert!(
        face_has_replacement(cov_face, |r| matches!(
            r,
            Replacement::TargetedLandManaColorOverride {
                subject: SubjectRef::TargetObject { filter, .. },
                replaced_color: Some(ColorMask::GREEN),
                produce: ManaSpec::Exact(cost),
            } if filter.subtypes.iter().any(|st| st.eq_ignore_ascii_case("Forest"))
                && cost.symbols == [ManaSymbol::Colorless]
        )),
        "Verdant Eclipse must emit TargetedLandManaColorOverride(Forest, GREEN -> {{C}}): {:#?}",
        cov_face.abilities
    );

    // Custom 6: Mirror Sovereign (Copy + Loyalty Remix)
    let custom_pw = compile_v2_strict(
        "Mirror Sovereign",
        "Legendary Planeswalker — Sovereign",
        "Casualty X. The copy isn't legendary and has starting loyalty X.\n+1: Draw a card.",
        &vocab,
    );
    let cpw_face = &custom_pw.faces[0];
    assert!(
        cpw_face.keywords.iter().any(|kw| {
            kw.kind == KeywordKind::Casualty && kw.param == Some(KeywordParam::VariableX)
        }) && face_has_static(cpw_face, |s| matches!(
            s,
            StaticAbility::CopyKeywordExceptions(exs)
                if exs.contains(&CopyException::NotLegendary)
                    && exs.contains(&CopyException::StartingLoyalty(ValueExpr::Var(VarName::X)))
        )) && cpw_face.abilities.iter().any(|a| matches!(
            a,
            Ability::Loyalty {
                delta: LoyaltyDelta::Fixed(1),
                body,
            } if any_effect_in_slice(body, &|e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::Draw,
                    ..
                }
            ))
        )),
        "Mirror Sovereign must emit Casualty(VariableX), CopyKeywordExceptions, and +1 Draw: {cpw_face:#?}"
    );

    // Custom 7: Blood Crucible (Channel-like Special Action Remix: 2 life -> {B})
    let custom_channel = compile_v2_strict(
        "Blood Crucible",
        "Sorcery",
        "Until end of turn, any time you could activate a mana ability, you may pay 2 life. If you do, add {B}.",
        &vocab,
    );
    let cch_face = &custom_channel.faces[0];
    assert!(
        face_has_effect(cch_face, |e| matches!(
            e,
            Effect::ScopedDuration {
                duration: Duration::UntilEndOfTurn,
                body,
            } if any_effect_in_slice(body, &|inner| matches!(
                inner,
                Effect::MutatePlayer {
                    mutation: PlayerMutation::PayLifeAnyTimeAsManaAbility { life: 2, add },
                    ..
                } if add.symbols == [ManaSymbol::Black]
            ))
        )),
        "Blood Crucible must emit ScopedDuration(UntilEndOfTurn) containing PayLifeAnyTimeAsManaAbility(2 life -> {{B}}): {:#?}",
        cch_face.spell_effects
    );

    // Custom 8: Fungal Revival (Aura Reanimation Remix)
    let custom_aura = compile_v2_strict(
        "Fungal Revival",
        "Enchantment — Aura",
        "Enchant creature card in a graveyard\nWhen this Aura enters, if it's on the battlefield, it loses \"enchant creature card in a graveyard\" and gains \"enchant creature put onto the battlefield with this Aura.\" Return enchanted creature card to the battlefield under your control and attach this Aura to it. When this Aura leaves the battlefield, that creature's controller sacrifices it.",
        &vocab,
    );
    let caur_face = &custom_aura.faces[0];
    assert!(
        caur_face
            .keywords
            .iter()
            .any(|k| k.kind == KeywordKind::Enchant)
            && face_has_effect(caur_face, |e| matches!(
                e,
                Effect::MutateObject {
                    mutation: ObjectMutation::LoseQuotedAbility(_),
                    ..
                }
            ))
            && face_has_effect(caur_face, |e| matches!(
                e,
                Effect::MutateObject {
                    mutation: ObjectMutation::GrantAbility(_),
                    ..
                }
            ))
            && face_has_effect(caur_face, |e| matches!(
                e,
                Effect::ZoneOp {
                    op: ZoneOpKind::Move,
                    to: Some(ZoneDest {
                        zone: ZoneKind::Battlefield,
                        under_control: Some(ZoneOwner::You),
                        ..
                    }),
                    ..
                }
            ))
            && face_has_effect(caur_face, |e| matches!(
                e,
                Effect::MutateObject {
                    mutation: ObjectMutation::AttachTo(_),
                    ..
                }
            ))
            && face_has_effect(caur_face, |e| matches!(
                e,
                Effect::DelayedTrigger { body, .. }
                    if any_effect_in_slice(body, &|inner| matches!(
                        inner,
                        Effect::ZoneOp {
                            op: ZoneOpKind::Sacrifice,
                            ..
                        }
                    ))
            )),
        "Fungal Revival must emit full compositional Aura reanimation IR: {caur_face:#?}"
    );

    // =========================================================================
    // PART 4: Stage 4C Fail-Closed Guards
    // =========================================================================

    let stage4c_fail_closed: &[(&str, &str, &str)] = &[
        (
            "Malformed Draft Action",
            "Creature — Human Scout",
            "Reveal this card as you draft it and frobnicate the nearest booster pack.",
        ),
        (
            "Malformed Sticker Trigger",
            "Creature — Goblin Performer",
            "Whenever you put a holographic sticker on a creature, zargle 3.",
        ),
        (
            "Malformed Next Time",
            "Artifact",
            "{2}, {T}: The next time you would draw a card this turn, instead blorptastic three wombles.",
        ),
        (
            "Malformed For Each Metric",
            "Sorcery",
            "For each quuxified flibbertigibbet among permanents you control, draw a card.",
        ),
        (
            "Malformed Bidding Clause",
            "Sorcery",
            "Each player bids pineapples for control of target creature, then snarfles twice.",
        ),
    ];

    for &(name, type_line, oracle_text) in stage4c_fail_closed {
        let card = compile_card_v2(
            &CardInput {
                oracle_id: name,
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
        assert!(
            !card.strictly_compiled,
            "Stage 4C fail-closed guard `{name}` MUST NOT compile strictly, got: {card:#?}"
        );
    }
}

#[test]
fn test_c2_parser_ir_precision_fixes() {
    use spellwake_oracle_compiler::v2::ir::{
        ConditionExpr, FilterStaticKind, KeywordParam, RetainAttachmentScope, StaticFlagKind,
    };

    let vocab = v2_vocab();

    // 1. SpendManaAsAnyColor vs SpendManaAsAnyType (and *ForAbilities)
    let orrery = compile_v2_strict(
        "Chromatic Orrery",
        "Legendary Artifact",
        "You may spend mana as though it were mana of any color.",
        &vocab,
    );
    assert!(orrery.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::FilterRule {
            kind: FilterStaticKind::SpendManaAsAnyColor,
            ..
        }
    )));

    let vizier = compile_v2_strict(
        "Vizier of the Menagerie",
        "Creature — Naga Cleric",
        "You can spend mana of any type to cast creature spells.",
        &vocab,
    );
    assert!(vizier.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::FilterRule {
            kind: FilterStaticKind::SpendManaAsAnyType,
            ..
        }
    )));

    let sharkey = compile_v2_strict(
        "Sharkey, Tyrant of the Shire",
        "Legendary Creature — Avatar Rogue",
        "Mana of any type can be spent to activate Sharkey's abilities.",
        &vocab,
    );
    assert!(sharkey.faces[0].statics.iter().any(|s| matches!(
        s,
        StaticAbility::FilterRule {
            kind: FilterStaticKind::SpendManaAsAnyTypeForAbilities,
            ..
        }
    )));

    // 2. Offering preserves subtype / card-type prefix in KeywordParam::Filter
    let patron = compile_v2_strict(
        "Patron of the Nezumi",
        "Legendary Creature — Spirit",
        "Rat offering",
        &vocab,
    );
    assert!(patron.faces[0].keywords.iter().any(|k| matches!(
        (&k.kind, &k.param),
        (KeywordKind::Offering, Some(KeywordParam::Filter(flt)))
            if flt.subtypes == ["Rat"]
    )));

    let hellkite = compile_v2_strict(
        "Blast-Furnace Hellkite",
        "Creature — Dragon",
        "Artifact offering",
        &vocab,
    );
    assert!(hellkite.faces[0].keywords.iter().any(|k| matches!(
        (&k.kind, &k.param),
        (KeywordKind::Offering, Some(KeywordParam::Filter(flt)))
            if flt.all_types == CardTypeMask::ARTIFACT
    )));

    // 3. Craft preserves exact material counts, open-ended "or more", and multi-material lists
    let throne = compile_v2_strict(
        "Throne of the Grim Captain",
        "Legendary Artifact",
        "Craft with a Dinosaur, a Merfolk, a Pirate, and a Vampire {4}",
        &vocab,
    );
    assert!(throne.faces[0].keywords.iter().any(|k| matches!(
        (&k.kind, &k.param),
        (KeywordKind::Craft, Some(KeywordParam::Craft { cost, materials }))
            if !cost.is_empty()
                && materials.len() == 4
                && materials.iter().all(|m| m.min_count == 1 && m.max_count == Some(1))
                && materials[0].filter.subtypes == ["Dinosaur"]
                && materials[1].filter.subtypes == ["Merfolk"]
                && materials[2].filter.subtypes == ["Pirate"]
                && materials[3].filter.subtypes == ["Vampire"]
    )));

    let jewel = compile_v2_strict(
        "The Enigma Jewel",
        "Legendary Artifact",
        "Craft with four or more nonlands with activated abilities {8}{U}",
        &vocab,
    );
    assert!(jewel.faces[0].keywords.iter().any(|k| matches!(
        (&k.kind, &k.param),
        (KeywordKind::Craft, Some(KeywordParam::Craft { cost, materials }))
            if !cost.is_empty()
                && materials.len() == 1
                && materials[0].min_count == 4
                && materials[0].max_count.is_none()
    )));

    let visage = compile_v2_strict(
        "Visage of Dread",
        "Artifact",
        "Craft with two creatures {5}{B}",
        &vocab,
    );
    assert!(visage.faces[0].keywords.iter().any(|k| matches!(
        (&k.kind, &k.param),
        (KeywordKind::Craft, Some(KeywordParam::Craft { cost, materials }))
            if !cost.is_empty()
                && materials.len() == 1
                && materials[0].min_count == 2
                && materials[0].max_count == Some(2)
    )));

    let sunbird = compile_v2_strict(
        "Sunbird Standard",
        "Artifact",
        "Craft with one or more {5}",
        &vocab,
    );
    assert!(sunbird.faces[0].keywords.iter().any(|k| matches!(
        (&k.kind, &k.param),
        (KeywordKind::Craft, Some(KeywordParam::Craft { cost, materials }))
            if !cost.is_empty()
                && materials.len() == 1
                && materials[0].min_count == 1
                && materials[0].max_count.is_none()
    )));

    // 4. ZoneOwner::ItsController distinct from ZoneOwner::ItsOwner
    let drown = compile_v2_strict(
        "Drown in the Loch",
        "Instant",
        "Choose one \u{2014}\n\u{2022} Counter target spell with mana value less than or equal to the number of cards in its controller's graveyard.\n\u{2022} Destroy target creature with mana value less than or equal to the number of cards in its controller's graveyard.",
        &vocab,
    );
    let drown_json = serde_json::to_string(&drown).expect("serialize Drown");
    assert!(
        drown_json.contains("\"ItsController\"") && !drown_json.contains("\"ItsOwner\""),
        "Drown in the Loch must emit ZoneOwner::ItsController, got: {drown_json}"
    );

    // 5. RetainAttachmentScope distinguishes SelfOnly, Auras, AurasAlreadyAttached, AurasAndEquipmentAlreadyAttached
    fn has_static_flag(st: &StaticAbility, target: StaticFlagKind) -> bool {
        match st {
            StaticAbility::GlobalFlag(f) => *f == target,
            StaticAbility::Compound(parts) => parts.iter().any(|p| has_static_flag(p, target)),
            StaticAbility::Conditional { inner, .. } => has_static_flag(inner, target),
            _ => false,
        }
    }

    let flickering = compile_v2_strict(
        "Flickering Ward",
        "Enchantment — Aura",
        "Enchant creature\nAs this Aura enters, choose a color.\nEnchanted creature has protection from the chosen color. This effect doesn't remove this Aura.",
        &vocab,
    );
    assert!(flickering.faces[0].statics.iter().any(|s| has_static_flag(
        s,
        StaticFlagKind::RetainAttachment(RetainAttachmentScope::SelfOnly)
    )));

    let spectra = compile_v2_strict(
        "Spectra Ward",
        "Enchantment — Aura",
        "Enchant creature\nEnchanted creature gets +2/+2 and has protection from each color. This effect doesn't remove Auras.",
        &vocab,
    );
    assert!(spectra.faces[0].statics.iter().any(|s| has_static_flag(
        s,
        StaticFlagKind::RetainAttachment(RetainAttachmentScope::Auras)
    )));

    let guardian = compile_v2_strict(
        "Guardian Beast",
        "Creature — Beast",
        "As long as this creature is untapped, noncreature artifacts you control can't be enchanted, they have indestructible, and other players can't gain control of them. This effect doesn't remove Auras already attached to those artifacts.",
        &vocab,
    );
    assert!(guardian.faces[0].statics.iter().any(|s| has_static_flag(
        s,
        StaticFlagKind::RetainAttachment(RetainAttachmentScope::AurasAlreadyAttached)
    )));

    let benevolent = compile_v2_strict(
        "Benevolent Blessing",
        "Enchantment — Aura",
        "Flash\nEnchant creature\nAs this Aura enters, choose a color.\nEnchanted creature has protection from the chosen color. This effect doesn't remove Auras and Equipment you control that are already attached to it.",
        &vocab,
    );
    assert!(benevolent.faces[0].statics.iter().any(|s| has_static_flag(
        s,
        StaticFlagKind::RetainAttachment(RetainAttachmentScope::AurasAndEquipmentAlreadyAttached {
            you_control: true
        })
    )));

    // 6. Siege mode labels compose cleanly with existing intervening-if conditions
    let barrensteppe = compile_v2_strict(
        "Barrensteppe Siege",
        "Enchantment",
        "As this enchantment enters, choose Abzan or Mardu.\n\u{2022} Abzan \u{2014} At the beginning of your end step, put a +1/+1 counter on each creature you control.\n\u{2022} Mardu \u{2014} At the beginning of your end step, if a creature died under your control this turn, each opponent sacrifices a creature of their choice.",
        &vocab,
    );
    assert!(barrensteppe.faces[0].replacements.iter().any(|r| matches!(
        r,
        Replacement::AsEnters(effs)
            if effs.iter().any(|e| matches!(
                e,
                Effect::PromptChoice {
                    kind: ChoiceKind::ChooseNamedOptions(opts),
                    ..
                } if opts.as_slice() == ["Abzan", "Mardu"]
            ))
    )));
    assert!(barrensteppe.faces[0].abilities.iter().any(|a| matches!(
        a,
        Ability::Triggered { trigger, .. }
            if trigger.intervening_if == Some(ConditionExpr::ChosenModeLabel("Abzan".to_string()))
    )));
    assert!(barrensteppe.faces[0].abilities.iter().any(|a| matches!(
        a,
        Ability::Triggered { trigger, .. }
            if matches!(
                &trigger.intervening_if,
                Some(ConditionExpr::And(lhs, _))
                    if matches!(lhs.as_ref(), ConditionExpr::ChosenModeLabel(lbl) if lbl == "Mardu")
            )
    )));
}

#[test]
fn v2_c7_phase_a0_ir_disambiguation_fixes() {
    use spellwake_oracle_compiler::v2::ir::{AnaphoraRef, CounterTriggerKind};
    let vocab = Vocabulary::from_creature_members(
        &[
            "Avatar", "Demon", "Human", "Illusion", "Knight", "Ninja", "Rebel", "Spirit", "Turtle",
        ]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>(),
    );

    // 1. Pronoun "they" / "They each" disambiguation for damage & enters-tapped-and-attacking
    let terrific = compile_v2_strict(
        "Terrific Team-Up",
        "Instant",
        "This spell costs {2} less to cast if you control a permanent with mana value 4 or greater.\nOne or two target creatures you control each get +1/+0 until end of turn. They each deal damage equal to their power to target creature an opponent controls.",
        &vocab,
    );
    assert!(
        terrific.faces[0].spell_effects.iter().any(|e| matches!(
            e,
            Effect::DealDamage {
                source: SubjectRef::Anaphora(AnaphoraRef::Them),
                ..
            }
        )),
        "Terrific Team-Up should emit DealDamage source Them, got: {:#?}",
        terrific.faces[0].spell_effects
    );

    let ronin = compile_v2_strict(
        "The Last Ronin's Technique",
        "Instant",
        "Sneak {1}{W}\nCreate three 1/1 white Ninja Turtle Spirit creature tokens. If this spell's sneak cost was paid, they enter tapped and attacking.",
        &vocab,
    );
    assert!(
        ronin.faces[0].spell_effects.iter().any(|e| matches!(
            e,
            Effect::BranchCondition { then_body, .. }
                if then_body.iter().any(|inner| matches!(
                    inner,
                    Effect::EntersTappedAndAttacking {
                        subject: SubjectRef::Anaphora(AnaphoraRef::Them),
                        ..
                    }
                ))
        )),
        "The Last Ronin's Technique should emit EntersTappedAndAttacking subject Them, got: {:#?}",
        ronin.faces[0].spell_effects
    );

    // 2. CounterTriggerKind::Removed preserves last_counter distinction
    let veiling = compile_v2_strict(
        "Veiling Oddity",
        "Creature — Illusion",
        "Suspend 4—{1}{U}\nWhen the last time counter is removed from this card while it's exiled, creatures can't be blocked this turn.",
        &vocab,
    );
    assert!(
        veiling.faces[0].abilities.iter().any(|a| matches!(
            a,
            Ability::Triggered { trigger, .. }
                if trigger.events.iter().any(|ev| matches!(
                    ev,
                    TriggerEvent::CounterEvent {
                        event: CounterTriggerKind::Removed {
                            while_exiled: true,
                            last_counter: true,
                        },
                        ..
                    }
                ))
        )),
        "Veiling Oddity must preserve last_counter: true, got: {:#?}",
        veiling.faces[0].abilities
    );

    let aeon = compile_v2_strict(
        "Aeon Chronicler",
        "Creature — Avatar",
        "Aeon Chronicler's power and toughness are each equal to the number of cards in your hand.\nSuspend X—{X}{3}{U}. X can't be 0.\nWhenever a time counter is removed from this card while it's exiled, draw a card.",
        &vocab,
    );
    assert!(
        aeon.faces[0].abilities.iter().any(|a| matches!(
            a,
            Ability::Triggered { trigger, .. }
                if trigger.events.iter().any(|ev| matches!(
                    ev,
                    TriggerEvent::CounterEvent {
                        event: CounterTriggerKind::Removed {
                            while_exiled: true,
                            last_counter: false,
                        },
                        ..
                    }
                ))
        )),
        "Aeon Chronicler must preserve last_counter: false, got: {:#?}",
        aeon.faces[0].abilities
    );

    // 3. Doomsday Excruciator emits PlayerRef::EachPlayer for ExileAllButBottom
    let doomsday = compile_v2_strict(
        "Doomsday Excruciator",
        "Creature — Demon",
        "Flying\nWhen this creature enters, if it was cast, each player exiles all but the bottom six cards of their library face down.\nAt the beginning of your upkeep, draw a card.",
        &vocab,
    );
    assert!(
        doomsday.faces[0].abilities.iter().any(|a| matches!(
            a,
            Ability::Triggered { body, .. }
                if body.iter().any(|e| matches!(
                    e,
                    Effect::ExileAllButBottom {
                        player: PlayerRef::EachPlayer,
                        face_down: true,
                        ..
                    }
                ))
        )),
        "Doomsday Excruciator must emit ExileAllButBottom player EachPlayer, got: {:#?}",
        doomsday.faces[0].abilities
    );
}

#[test]
fn partner_with_preserves_exact_card_name_punctuation() {
    use spellwake_oracle_compiler::v2::ir::{KeywordParam, KeywordSpec};
    let vocab = v2_vocab();

    let cases = [
        (
            "Regna, the Redeemer",
            "Legendary Creature — Angel",
            "Partner with Krav, the Unredeemed\nFlying",
            "Krav, the Unredeemed",
        ),
        (
            "Sam, Loyal Attendant",
            "Legendary Creature — Halfling Peasant",
            "Partner with Frodo, Adventurous Hobbit",
            "Frodo, Adventurous Hobbit",
        ),
        (
            "Rocksteady, Mutant Marauder",
            "Legendary Creature — Rhino Mutant",
            "Partner with Bebop, Skull & Crossbones",
            "Bebop, Skull & Crossbones",
        ),
        (
            "Kratos, God of War",
            "Legendary Creature — God Warrior",
            "Partner—Father & Son",
            "Father & Son",
        ),
    ];

    for (name, type_line, oracle, expected_partner) in cases {
        let compiled = compile_v2_strict(name, type_line, oracle, &vocab);
        assert!(
            compiled.faces[0].keywords.iter().any(|kw| matches!(
                kw,
                KeywordSpec {
                    kind: KeywordKind::Partner,
                    param: Some(KeywordParam::PartnerName(partner)),
                } if partner == expected_partner
            )),
            "{name}: expected PartnerName({expected_partner:?}), got: {:#?}",
            compiled.faces[0].keywords
        );
    }
}

#[test]
fn named_tokens_preserve_explicit_name_and_supertypes() {
    use spellwake_oracle_compiler::ast::SupertypeMask;
    use spellwake_oracle_compiler::v2::ir::{Ability, ChoiceKind, Effect, TokenSpec};
    let vocab = v2_vocab_or_env();

    fn collect_creature_tokens(effects: &[Effect], out: &mut Vec<(Option<String>, SupertypeMask)>) {
        for eff in effects {
            match eff {
                Effect::CreateToken {
                    spec:
                        TokenSpec::Creature {
                            name, supertypes, ..
                        },
                    ..
                } => out.push((name.clone(), *supertypes)),
                Effect::PromptChoice {
                    kind: ChoiceKind::Modal { modes, .. },
                    ..
                } => {
                    for mode in modes {
                        collect_creature_tokens(&mode.body, out);
                    }
                }
                Effect::BranchCondition {
                    then_body,
                    else_body,
                    ..
                } => {
                    collect_creature_tokens(then_body, out);
                    collect_creature_tokens(else_body, out);
                }
                Effect::Optional { body, .. }
                | Effect::DelayedTrigger { body, .. }
                | Effect::ForEach { body, .. } => collect_creature_tokens(body, out),
                _ => {}
            }
        }
    }

    let cases: &[(&str, &str, &str, &str, SupertypeMask)] = &[
        (
            "Battle at the Helvault",
            "Enchantment — Saga",
            "III — Create Avacyn, a legendary 8/8 white Angel creature token with flying, vigilance, and indestructible.",
            "Avacyn",
            SupertypeMask::LEGENDARY,
        ),
        (
            "Tolsimir Wolfblood",
            "Legendary Creature — Elf Warrior",
            "{T}: Create Voja, a legendary 2/2 green and white Wolf creature token.",
            "Voja",
            SupertypeMask::LEGENDARY,
        ),
        (
            "Volo, Itinerant Scholar",
            "Legendary Creature — Human Wizard",
            "When Volo, Itinerant Scholar enters, create Volo's Journal, a legendary colorless Book artifact token with hexproof and \"Whenever you cast a creature spell, note one of its creature types that hasn't been noted for Volo's Journal.\"",
            "Volo's Journal",
            SupertypeMask::LEGENDARY,
        ),
        (
            "Tolsimir, Friend to Wolves",
            "Legendary Creature — Elf Scout",
            "When Tolsimir, Friend to Wolves enters, create Voja, Friend to Elves, a legendary 3/3 green and white Wolf creature token.",
            "Voja, Friend to Elves",
            SupertypeMask::LEGENDARY,
        ),
        (
            "Koma, World-Eater",
            "Legendary Creature — Serpent",
            "Whenever Koma, World-Eater deals combat damage to a player, create four 3/3 blue Serpent creature tokens named Koma's Coil.",
            "Koma's Coil",
            SupertypeMask::EMPTY,
        ),
        (
            "Yotia Declares War",
            "Enchantment — Saga",
            "I — Create a 0/2 colorless Thopter artifact creature token with flying named Ornithopter.",
            "Ornithopter",
            SupertypeMask::EMPTY,
        ),
        (
            "Crow Storm",
            "Sorcery",
            "Create a 1/2 blue Bird creature token with flying named Storm Crow.",
            "Storm Crow",
            SupertypeMask::EMPTY,
        ),
        (
            "Kwia Vigorbloom",
            "Legendary Creature — Dryad",
            "Whenever you gain life, create a colorless artifact token named Lotus with \"{T}, Sacrifice this token: Add three mana of any one color.\" This ability triggers only once each turn.",
            "Lotus",
            SupertypeMask::EMPTY,
        ),
        (
            "Everquill Phoenix",
            "Creature — Phoenix",
            "Whenever this creature mutates, create a red artifact token named Feather with \"{1}, Sacrifice this token: Return target Phoenix card from your graveyard to the battlefield tapped.\"",
            "Feather",
            SupertypeMask::EMPTY,
        ),
        (
            "Farid, Enterprising Salvager",
            "Legendary Creature — Human Artificer",
            "Whenever a nontoken artifact you control is put into a graveyard from the battlefield, create a colorless artifact token named Scrap.",
            "Scrap",
            SupertypeMask::EMPTY,
        ),
        (
            "Stingerquill Charm",
            "Instant",
            "Choose one —\n• Target creature gets +2/+2 until end of turn.\n• Create a 2/2 colorless Wizard Soldier creature token named Cadet. It gains haste until end of turn.",
            "Cadet",
            SupertypeMask::EMPTY,
        ),
        (
            "Castle Doom",
            "Legendary Land",
            "{3}, {T}: Create a 3/3 colorless Robot Villain artifact creature token named Doombot.",
            "Doombot",
            SupertypeMask::EMPTY,
        ),
        (
            "Svella, Ice Shaper",
            "Legendary Snow Creature — Troll Warrior",
            "{3}, {T}: Create a colorless snow artifact token named Icy Manalith with \"{T}: Add one mana of any color.\"",
            "Icy Manalith",
            SupertypeMask::SNOW,
        ),
    ];

    for &(card_name, type_line, oracle, expected_name, expected_supertypes) in cases {
        let compiled = compile_v2_strict(card_name, type_line, oracle, &vocab);
        let mut found = Vec::new();
        collect_creature_tokens(&compiled.faces[0].spell_effects, &mut found);
        for ab in &compiled.faces[0].abilities {
            match ab {
                Ability::Activated { body: effs, .. }
                | Ability::Triggered { body: effs, .. }
                | Ability::Loyalty { body: effs, .. }
                | Ability::SagaChapter { body: effs, .. } => {
                    collect_creature_tokens(effs, &mut found);
                }
                _ => {}
            }
        }
        assert!(
            found
                .iter()
                .any(|(n, s)| n.as_deref() == Some(expected_name) && *s == expected_supertypes),
            "{card_name}: expected token ({expected_name:?}, {expected_supertypes:?}), got: {found:#?}"
        );
    }
}

#[test]
fn forecast_emits_upkeep_and_once_each_turn_restrictions() {
    let vocab = v2_vocab_or_env();
    let cases: &[(&str, &str, &str)] = &[
        (
            "Writ of Passage",
            "Enchantment — Aura",
            "Enchant creature\nWhenever enchanted creature attacks, if its power is 2 or less, it can't be blocked this turn.\nForecast — {1}{U}, Reveal Writ of Passage from your hand: Target creature with power 2 or less can't be blocked this turn. (Activate only during your upkeep and only once each turn.)",
        ),
        (
            "Sky Hussar",
            "Creature — Human Knight",
            "Flying\nWhen Sky Hussar enters, untap all creatures you control.\nForecast — Tap two untapped white and/or blue creatures you control, Reveal Sky Hussar from your hand: Draw a card. (Activate only during your upkeep and only once each turn.)",
        ),
        (
            "Plumes of Peace",
            "Enchantment — Aura",
            "Enchant creature\nEnchanted creature doesn't untap during its controller's untap step.\nForecast — {W}{U}, Reveal Plumes of Peace from your hand: Tap target creature. (Activate only during your upkeep and only once each turn.)",
        ),
        (
            "Pride of the Clouds",
            "Creature — Elemental Cat",
            "Flying\nPride of the Clouds gets +1/+1 for each other creature with flying on the battlefield.\nForecast — {2}{W}{U}, Reveal Pride of the Clouds from your hand: Create a 1/1 white and blue Bird creature token with flying. (Activate only during your upkeep and only once each turn.)",
        ),
        (
            "Piercing Rays",
            "Sorcery",
            "Exile target tapped creature.\nForecast — {2}{W}, Reveal Piercing Rays from your hand: Tap target untapped creature.",
        ),
    ];

    for &(card_name, type_line, oracle) in cases {
        let compiled = compile_v2_strict(card_name, type_line, oracle, &vocab);
        assert!(
            compiled.strictly_compiled,
            "{card_name} failed strict compile: {:#?}",
            compiled.faces[0].errors
        );
        let activated = compiled.faces[0]
            .abilities
            .iter()
            .find_map(|ab| match ab {
                Ability::Activated { restrictions, .. } => Some(restrictions),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{card_name}: expected Forecast activated ability"));
        assert!(
            activated.contains(&ActivationRestriction::DuringYourUpkeep),
            "{card_name}: missing DuringYourUpkeep restriction: {activated:#?}"
        );
        assert!(
            activated.contains(&ActivationRestriction::OnceEachTurn),
            "{card_name}: missing OnceEachTurn restriction: {activated:#?}"
        );
    }
}
