//! Regression tests for custom card rules-audit fixes across Stage 1, Stage 2, and Engine.

use serde::Deserialize;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_engine::{
    characteristics::{
        CastKeywordCostKind, ReplaceableEvent, SpellCostModifier, StaticContinuousAbility,
        StaticLandSubtypeOperand, StaticPart, StaticTypeChange, SubtypeOperation,
    },
    land::LandType,
    program::{DieRollMode, Instruction, ProgramKind, TriggerGrouping},
    toolbox::{ObjectQuery, PlayerMutation, PromptDomain, RandomEventOp, ZoneSelection},
};

#[derive(Deserialize)]
struct FixtureVocabularySource {
    sha256: String,
    rules_revision: String,
}

#[derive(Deserialize)]
struct FixtureVocabularyEntry {
    canonical_label: String,
}

#[derive(Deserialize)]
struct FixtureVocabularyInput {
    source: FixtureVocabularySource,
    entries: Vec<FixtureVocabularyEntry>,
}

fn load_vocab() -> CreatureTypeVocabulary {
    let bytes = include_bytes!("../../content/tests/fixtures/creature-vocabulary.input.json");
    let fixture: FixtureVocabularyInput =
        serde_json::from_slice(bytes).expect("parse creature vocabulary fixture");
    let members: Vec<String> = fixture
        .entries
        .into_iter()
        .map(|e| e.canonical_label)
        .collect();
    let mut sha = [0u8; 32];
    for (i, slot) in sha.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&fixture.source.sha256[i * 2..i * 2 + 2], 16).expect("hex byte");
    }
    CreatureTypeVocabulary::new(fixture.source.rules_revision, sha, members)
        .expect("construct CreatureTypeVocabulary")
}

fn compile_single(
    layout: &str,
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
    loyalty: Option<&str>,
) -> spellwake_card_programs::custom_card::CustomCardCompiled {
    let input = CustomCardCompileInput {
        layout: layout.to_owned(),
        rarity: "rare".to_owned(),
        faces: vec![CustomCardFaceRules {
            name: name.to_owned(),
            mana_cost: mana_cost.map(str::to_owned),
            type_line: type_line.to_owned(),
            oracle_text: oracle_text.to_owned(),
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            loyalty: loyalty.map(str::to_owned),
            defense: None,
            color_indicator: None,
        }],
        set_plugin: None,
    };
    let vocab = load_vocab();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || compile_custom_card(&input, &vocab))
        .expect("spawn compiler thread")
        .join()
        .expect("join compiler thread")
}

#[test]
fn xylaxigix_rolls_x_dice_simultaneously_with_sum() {
    let res = compile_single(
        "normal",
        "Xylaxigix",
        Some("{X}{X}{X}{R}{R}{R}{R}"),
        "Legendary Creature — Elder Dragon Hydra",
        "As Xylaxigix enters, roll X 20-sided dice. This creature enters with a number of +1/+1 counters on it equal to the total of those results.\nFlying, haste",
        Some(("4", "4")),
        None,
    );
    assert!(res.report.stage2_playable, "{:?}", res.report.diagnostics);
    let prog = res.program.expect("program");
    let body = &prog
        .permanent()
        .expect("permanent")
        .as_enters_body
        .as_ref()
        .expect("as_enters_body")
        .body;
    assert!(
        !body
            .instructions
            .iter()
            .any(|ins| matches!(ins, Instruction::RepeatLoop(_))),
        "Xylaxigix must not use RepeatLoop (which overwrites last_die_roll)"
    );
    assert!(
        body.instructions.iter().any(|ins| matches!(
            ins,
            Instruction::MutatePlayer(spec)
                if matches!(
                    &spec.op,
                    PlayerMutation::RandomEvent(RandomEventOp::RollDie {
                        mode: DieRollMode::Sum,
                        ..
                    })
                )
        )),
        "expected single simultaneous RollDie(Sum)"
    );
}

#[test]
fn deviljho_chooses_random_opponent_and_targets_that_player() {
    let res = compile_single(
        "normal",
        "Deviljho, The Voracious Devil",
        Some("{1}{B/G}{R}"),
        "Legendary Creature — Dinosaur Mutant",
        "Menace\nBloodthirst X\nWhenever Deviljho, The Voracious Devil is dealt damage, choose an opponent at random. That player may sacrifice a nontoken creature. If they don't, Deviljho, The Voracious Devil deals damage equal to its power to that player.",
        Some(("3", "1")),
        None,
    );
    assert!(res.report.stage2_playable, "{:?}", res.report.diagnostics);
    let prog = res.program.expect("program");
    let trig = prog.triggered.first().expect("enrage trigger");
    assert!(
        matches!(
            trig.body.instructions.first(),
            Some(Instruction::PromptChoice(spec))
                if matches!(spec.domain, PromptDomain::Players { random: true, .. })
        ),
        "Deviljho must choose an opponent with random: true"
    );
    let debug = format!("{:#?}", trig.body.instructions);
    assert!(
        !debug.contains("TriggerSubjectController"),
        "Deviljho must target the chosen opponent, not TriggerSubjectController:\n{debug}"
    );
}

#[test]
fn lightning_blade_sacrifices_attached_host_not_any_equipped_creature() {
    let res = compile_single(
        "normal",
        "Lightning Blade",
        Some("{6}"),
        "Artifact — Equipment",
        "Equipped creature gets +6/+1 and has trample and haste.\nAt the beginning of the end step, sacrifice equipped creature.\nEquip {2/R}{2/R}{2/R}",
        None,
        None,
    );
    assert!(res.report.stage2_playable, "{:?}", res.report.diagnostics);
    let prog = res.program.expect("program");
    let trig = prog.triggered.first().expect("end step trigger");
    assert!(
        matches!(
            trig.body.instructions.first(),
            Some(Instruction::ZoneOp(zop)) if matches!(zop.source, ObjectQuery::AttachedHost)
        ),
        "Lightning Blade must sacrifice ObjectQuery::AttachedHost"
    );
}

#[test]
fn grand_melee_requires_each_blocker_without_attracting_every_blocker_to_each_attacker() {
    use spellwake_engine::characteristics::BlockingRestriction;

    let result = compile_single(
        "normal",
        "Grand Melee",
        Some("{3}{R}"),
        "Enchantment",
        "All creatures attack each combat if able.\nAll creatures block each combat if able.",
        None,
        None,
    );
    assert!(
        result.report.stage2_playable,
        "{:?}",
        result.report.diagnostics
    );
    let program = result.program.expect("Grand Melee program");
    let restrictions: Vec<_> = program
        .continuous
        .as_deref()
        .into_iter()
        .chain(&program.additional_battlefield_abilities)
        .filter_map(|ability| match ability {
            StaticContinuousAbility::Battlefield { parts, .. } => Some(&parts.0),
            _ => None,
        })
        .flatten()
        .filter_map(|part| match part {
            StaticPart::BlockingRestriction(rule) => Some(rule),
            _ => None,
        })
        .collect();

    assert!(restrictions.contains(&&BlockingRestriction::MustBlockEachCombatIfAble));
    assert!(!restrictions.contains(&&BlockingRestriction::AllDefendingCreaturesMustBlock));
}

#[test]
fn scale_mail_splits_fixed_toughness_from_scaled_power() {
    let res = compile_single(
        "normal",
        "Scale Mail",
        Some("{1}{U}"),
        "Artifact — Equipment",
        "Equipped creature gets +X/+2 and has islandwalk and ward {1}, where X is the number of Equipment attached to it.\nEquip {2}",
        None,
        None,
    );
    assert!(res.report.stage2_playable, "{:?}", res.report.diagnostics);
    let prog = res.program.expect("program");
    let all_statics: Vec<&StaticContinuousAbility> = prog
        .continuous
        .as_deref()
        .into_iter()
        .chain(&prog.additional_battlefield_abilities)
        .collect();
    let has_fixed_toughness = all_statics.iter().any(|ab| {
        matches!(
            ab,
            StaticContinuousAbility::Battlefield { parts, .. }
                if parts.0.iter().any(|p| matches!(p, StaticPart::ModifyPT(_)))
        )
    });
    let has_scaled_power_only = all_statics.iter().any(|ab| {
        matches!(
            ab,
            StaticContinuousAbility::Battlefield { parts, .. }
                if parts.0.iter().any(|p| matches!(
                    p,
                    StaticPart::ModifyPTPerOwnColor {
                        power,
                        toughness,
                        per_attached_equipment: true
                    } if *power == 1.into() && *toughness == 0.into()
                ))
        )
    });
    assert!(has_fixed_toughness, "expected separate fixed +0/+2 static");
    assert!(
        has_scaled_power_only,
        "expected +X/+0 per attached equipment, not +X/+2X"
    );
}

#[test]
fn seek_advice_exiles_one_creature_not_all() {
    let res = compile_single(
        "normal",
        "Seek Advice",
        Some("{W}{W}"),
        "Instant",
        "Target opponent chooses one —\n• You exile a creature that player controls.\n• You draw two cards.\n• You create three 1/1 white Bird creature tokens with flying and lifelink.",
        None,
        None,
    );
    assert!(res.report.stage2_playable, "{:?}", res.report.diagnostics);
    let prog = res.program.expect("program");
    let ProgramKind::Spell(spell) = &prog.kind else {
        panic!("expected Spell program");
    };
    let spell_body = &spell.body;
    let Some(Instruction::PromptChoice(choice)) = spell_body.instructions.first() else {
        panic!("expected PromptChoice");
    };
    let branch0 = &choice.option_branches[0];
    assert!(
        matches!(
            branch0.instructions.first(),
            Some(Instruction::ZoneOp(zop)) if matches!(zop.selection, ZoneSelection::Prompt { .. })
        ),
        "Seek Advice option 1 must prompt for 1 creature, not exile All"
    );
}

#[test]
fn vnwxt_discard_trigger_uses_one_or_more_grouping() {
    let res = compile_single(
        "normal",
        "Vnwxt, Quick Commentator",
        Some("{1}{U}{R}"),
        "Creature",
        "Start your engines!\nWhenever you discard one or more cards, you may put those cards on the bottom of your library.\n{U}{R}, {T}: Draw X cards, then discard X cards, where X is your speed.",
        Some(("1", "4")),
        None,
    );
    assert!(res.report.stage2_playable, "{:?}", res.report.diagnostics);
    let prog = res.program.expect("program");
    let trig = prog.triggered.first().expect("discard trigger");
    assert_eq!(trig.grouping, TriggerGrouping::OneOrMoreTogether);
}

#[test]
fn aldric_uses_dynamic_keyword_cast_cost_for_dash() {
    let res = compile_single(
        "normal",
        "Aldric, Leader of the Charge",
        Some("{2}{R}{G}"),
        "Legendary Creature — Human Knight",
        "Each red or green creature spell you cast has dash. The dash cost is equal to its mana cost.\nDash costs you pay cost {1} less for each nontoken creature you control that entered this turn.\nDash {R}{G}",
        Some(("3", "3")),
        None,
    );
    assert!(res.report.stage2_playable, "{:?}", res.report.diagnostics);
    let prog = res.program.expect("program");
    let has_dynamic_dash_discount = prog
        .continuous
        .as_deref()
        .into_iter()
        .chain(&prog.additional_battlefield_abilities)
        .any(|ab| {
            matches!(
                ab,
                StaticContinuousAbility::CostModifier {
                    modifier: SpellCostModifier::KeywordCastCostDynamic {
                        keyword: CastKeywordCostKind::Dash,
                        per_unit: 1,
                        less: true,
                        ..
                    },
                    ..
                }
            )
        });
    assert!(
        has_dynamic_dash_discount,
        "Aldric must lower dash cost reduction to KeywordCastCostDynamic(Dash)"
    );
}

#[test]
fn plainswalker_preserves_plains_subtype_on_land_static() {
    let res = compile_single(
        "planeswalker",
        "Plainswalker",
        Some("{W}{W}{W}"),
        "Planeswalker — Plains",
        "This permanent is a land in addition to its other types.\n+1: Add {W}.\n−1: Search your library for a basic Plains card. Reveal it, put it into your hand, then shuffle.",
        None,
        Some("2"),
    );
    assert!(res.report.stage2_playable, "{:?}", res.report.diagnostics);
    let prog = res.program.expect("program");
    let adds_plains = prog
        .continuous
        .as_deref()
        .into_iter()
        .chain(&prog.additional_battlefield_abilities)
        .any(|ab| {
            matches!(
                ab,
                StaticContinuousAbility::Battlefield { parts, .. }
                    if parts.0.iter().any(|p| matches!(
                        p,
                        StaticPart::Type(StaticTypeChange {
                            land_subtypes: SubtypeOperation::Add(
                                StaticLandSubtypeOperand::Literal(lands)
                            ),
                            ..
                        }) if lands.contains(&LandType::Plains)
                    ))
            )
        });
    assert!(
        adds_plains,
        "Plainswalker must grant LandType::Plains when becoming a land"
    );
}

#[test]
fn newly_supported_stage2_and_stage1_custom_cards_compile_cleanly() {
    // Omnificence (Stage 2 gap)
    let omni = compile_single(
        "normal",
        "Omnificence",
        Some("{6}{R}{R}{R}"),
        "Enchantment",
        "You may cast spells from your hand without paying their mana costs. If you cast a permanent spell this way, it gains haste and “At the beginning of the end step, sacrifice this permanent.”",
        None,
        None,
    );
    assert!(omni.report.stage2_playable, "{:?}", omni.report.diagnostics);
    assert!(
        omni.program
            .expect("omni")
            .continuous
            .as_deref()
            .into_iter()
            .any(|ab| matches!(
                ab,
                StaticContinuousAbility::CostModifier {
                    modifier: SpellCostModifier::AlternativeForMatchingWithRider {
                        grant_haste_and_sac_eot: true,
                        ..
                    },
                    ..
                }
            ))
    );

    // SCP-682 (Stage 2 gap)
    let scp = compile_single(
        "normal",
        "SCP-682, Hard to Destroy",
        Some("{B}{B}{G}{G}"),
        "Legendary Creature — Lizard Horror",
        "This spell can't be countered.\nIf SCP-682, Hard to Destroy would leave the battlefield, tap it and put a +1/+1 counter on it instead.",
        Some(("4", "4")),
        None,
    );
    assert!(scp.report.stage2_playable, "{:?}", scp.report.diagnostics);
    assert!(
        scp.program
            .expect("scp")
            .continuous
            .as_deref()
            .into_iter()
            .any(|ab| matches!(
                ab,
                StaticContinuousAbility::EventReplacement {
                    event: ReplaceableEvent::LeavesBattlefield { .. },
                    ..
                }
            ))
    );

    // Krampus's Punishment (Stage 1 + Engine crime count)
    let krampus = compile_single(
        "normal",
        "Krampus’s Punishment",
        Some("{1}{B}"),
        "Instant",
        "Target player loses 1 life for each crime that player committed this turn.",
        None,
        None,
    );
    assert!(
        krampus.report.stage2_playable,
        "{:?}",
        krampus.report.diagnostics
    );
    let krampus_prog = krampus.program.expect("krampus");
    let ProgramKind::Spell(k_spell) = &krampus_prog.kind else {
        panic!("expected Spell program");
    };
    let k_body = &k_spell.body;
    let k_debug = format!("{k_body:#?}");
    assert!(
        k_debug.contains("CrimesCommittedThisTurn") && k_debug.contains("TargetPlayer"),
        "expected CrimesCommittedThisTurn(TargetPlayer) in Krampus's Punishment:\n{k_debug}"
    );

    // It That Is Still At Work (Stage 1 first combat phase)
    let work = compile_single(
        "normal",
        "It That Is Still At Work",
        Some("{5}"),
        "Creature — Eldrazi Employee",
        "Annihilator 2\nIt That Is Still At Work can't attack during the first combat phase of a turn.",
        Some(("7", "5")),
        None,
    );
    assert!(work.report.stage2_playable, "{:?}", work.report.diagnostics);

    // Resentful Monarch (Stage 1 "you're attacked")
    let monarch = compile_single(
        "normal",
        "Resentful Monarch",
        Some("{1}{W/B}{W/B}{W/B}"),
        "Creature — Zombie Noble",
        "Whenever you're attacked, put a finality counter and a decayed counter on each creature attacking you.",
        Some(("4", "1")),
        None,
    );
    assert!(
        monarch.report.stage2_playable,
        "{:?}",
        monarch.report.diagnostics
    );
}

#[test]
fn goblin_scrapdelver_returns_only_discarded_cards() {
    let res = compile_single(
        "normal",
        "Goblin Scrapdelver",
        Some("{R}"),
        "Creature — Goblin",
        "Whenever you discard one or more cards, you may sacrifice this creature. When you do, return one of those cards from your graveyard to your hand.",
        Some(("1", "1")),
        None,
    );
    assert!(res.report.stage2_playable, "{:?}", res.report.diagnostics);
    let prog = res.program.expect("goblin scrapdelver");
    let trig = prog.triggered.first().expect("discard trigger");
    assert_eq!(trig.grouping, TriggerGrouping::OneOrMoreTogether);
    let debug = format!("{:#?}", trig.body.instructions);
    assert!(
        debug.contains("TriggerSubject") && !debug.contains("ZoneScan"),
        "Goblin Scrapdelver reflexive trigger must select from TriggerSubject (the discarded cards), not unfiltered ZoneScan(Graveyard):\n{debug}"
    );
}

#[test]
fn newly_supported_stage1_gap_cards_compile_cleanly() {
    // It That Is 5'10" (curly quotes in name + "can only attack or block alone")
    let five_ten = compile_single(
        "normal",
        "It That Is 5’10”",
        Some("{C}{C}{C}"),
        "Creature — Eldrazi Clown",
        "Reach\nIt That Is 5’10” can only attack or block alone.",
        Some(("5", "10")),
        None,
    );
    assert!(
        five_ten.report.stage2_playable,
        "It That Is 5'10\": {:?}",
        five_ten.report.diagnostics
    );
    let five_ten_debug = format!("{:#?}", five_ten.program.expect("five_ten").continuous);
    assert!(
        five_ten_debug.contains("CanOnlyAttackAlone")
            && five_ten_debug.contains("CanOnlyBlockAlone"),
        "expected CanOnlyAttackAlone and CanOnlyBlockAlone:\n{five_ten_debug}"
    );

    // The Soul of Racing (for each opponent who has no speed, that player's speed becomes 1)
    let racing = compile_single(
        "normal",
        "The Soul of Racing",
        Some("{R}{R}"),
        "Legendary Creature — Spirit Pilot",
        "First strike, haste\nStart your engines! (If you have no speed, it starts at 1. It increases once on each of your turns when an opponent loses life. Max speed is 4.)\nWhen The Soul of Racing enters, for each opponent who has no speed, that player’s speed becomes 1.\nAt the beginning of each player’s end step, that player may discard their hand. If they do, they draw X cards, where X is their speed.",
        Some(("2", "2")),
        None,
    );
    assert!(
        racing.report.stage2_playable,
        "The Soul of Racing: {:?}",
        racing.report.diagnostics
    );
    let racing_debug = format!("{:#?}", racing.program.expect("racing").triggered);
    assert!(
        racing_debug.contains("StartSpeedIfNone"),
        "expected StartSpeedIfNone:\n{racing_debug}"
    );

    // Zimone, Both As One (multiply power by -2)
    let zimone = compile_single(
        "normal",
        "Zimone, Both As One",
        Some("{B}{G}{U}"),
        "Legendary Creature — Human Wizard",
        "Menace\nAt the beginning of combat on your turn, multiply Zimone’s power by -2. (Two negatives make a positive.)",
        Some(("-1", "4")),
        None,
    );
    assert!(
        zimone.report.stage2_playable,
        "Zimone, Both As One: {:?}",
        zimone.report.diagnostics
    );
    let zimone_debug = format!("{:#?}", zimone.program.expect("zimone").triggered);
    assert!(
        zimone_debug.contains("ScalePt") && zimone_debug.contains("-2"),
        "expected ScalePt with factor -2:\n{zimone_debug}"
    );

    // Riku of Endless Possibilities (mana spent > mana value, add difference in {C})
    let riku = compile_single(
        "normal",
        "Riku of Endless Possibilities",
        Some("{3}{G}{U}{R}"),
        "Legendary Creature — Human Wizard",
        "This spell can’t be countered.\nWard {3} (Whenever this creature becomes the target of a spell or ability an opponent controls, counter it unless that player pays {3}.)\nWhenever you cast a spell, if the amount of mana spent to cast it was greater than its mana value, add an amount of {C} equal to the difference.",
        Some(("3", "3")),
        None,
    );
    assert!(
        riku.report.stage2_playable,
        "Riku of Endless Possibilities: {:?}",
        riku.report.diagnostics
    );
    let riku_debug = format!("{:#?}", riku.program.expect("riku").triggered);
    assert!(
        riku_debug.contains("TriggeringSpellManaSpent"),
        "expected TriggeringSpellManaSpent:\n{riku_debug}"
    );
}

#[test]
fn king_slime_compiles_cleanly() {
    let king_slime = compile_single(
        "normal",
        "King Slime",
        Some("{G}{U}"),
        "Legendary Creature — Elder Ooze",
        "King Slime enters with X +1/+1 counters on it, where X is the number of Oozes you control.\nAt the beginning of your upkeep, you may pay {G/U}{G/U}. If you do, create X 1/1 blue and green Ooze creature tokens named Blue Slime with \"Whenever a creature dealt damage by this creature this turn dies, create a Treasure token.\", where X is your devotion to green. Otherwise, draw X cards, where X is King Slime's power.",
        Some(("0", "0")),
        None,
    );
    assert!(
        king_slime.report.stage2_playable,
        "King Slime: {:?}",
        king_slime.report.diagnostics
    );
}

#[test]
fn renewed_landscape_compiles_cleanly() {
    let renewed = compile_single(
        "normal",
        "Renewed Landscape",
        None,
        "Land",
        "{T}: Add {C}.\nLevel up {1} ({1}: Put a level counter on this. Level up only as a sorcery.)\nLEVEL 2–3\n{T}: Add one mana of any color.\nLEVEL 4+\n{T}: Add two mana in any combination of colors.",
        None,
        None,
    );
    assert!(
        renewed.report.stage2_playable,
        "Renewed Landscape: {:?}",
        renewed.report.diagnostics
    );
}

#[test]
fn emrakul_eternal_embrace_compiles_cleanly() {
    let emrakul = compile_single(
        "normal",
        "Emrakul, the Eternal Embrace",
        Some("{9}{C}{C}{C}"),
        "Legendary Creature — Eldrazi",
        "Emerge {7}{W}{U}{B}{R}{G} (You may cast this spell by sacrificing a creature and paying the emerge cost reduced by that creature’s mana value.)\nWhen you cast this spell, each player exiles the top five cards of their library. You may play them for as long as they remain exiled.\nWard — Skip your next turn.\nFlying, trample\nIf you did not pay Emrakul’s emerge cost, you may spend mana as though it were mana of any color.",
        Some(("12", "12")),
        None,
    );
    assert!(
        emrakul.report.stage2_playable,
        "Emrakul: {:?}",
        emrakul.report.diagnostics
    );
}

#[test]
fn zagreus_god_of_rebirth_compiles_cleanly() {
    let zagreus = compile_single(
        "normal",
        "Zagreus, God of Rebirth",
        Some("{B}{R}"),
        "Legendary Enchantment Creature — Demigod",
        "Escape—{2}{B}{R}, Exile four other cards from your graveyard.\nZagreus escapes with a flying counter on him if an exiled creature card had flying. The same is true for first strike, double strike, deathtouch, haste, hexproof, indestructible, lifelink, menace, reach, trample, and vigilance.",
        Some(("4", "1")),
        None,
    );
    assert!(
        zagreus.report.stage2_playable,
        "Zagreus: {:?}",
        zagreus.report.diagnostics
    );
    let prog = zagreus.program.expect("zagreus");
    assert_eq!(
        prog.entry_counter_abilities.len(),
        12,
        "Zagreus should emit 12 conditional keyword-counter entry abilities"
    );
}

#[test]
fn ego_fracture_and_drowned_in_spectrum_compile_cleanly() {
    let ego = compile_single(
        "normal",
        "Ego Fracture",
        Some("{4}{U}{U}"),
        "Instant",
        "Destroy target creature. It can't be regenerated. For each of that creature’s colors, its controller creates a tapped token that’s a copy of that creature, except its color is that color and it isn’t legendary.",
        None,
        None,
    );
    assert!(
        ego.report.stage2_playable,
        "Ego Fracture: {:?}",
        ego.report.diagnostics
    );

    let drowned = compile_single(
        "normal",
        "Drowned in Spectrum",
        Some("{2}{R}{G}{W}"),
        "Sorcery",
        "For each color among mana your lands could produce, you may choose that color. Exile each creature that is one or more of the chosen colors. For each creature exiled this way, you gain 1 life and add one mana of any color. Until end of turn, you don’t lose this mana as steps and phases end.",
        None,
        None,
    );
    assert!(
        drowned.report.stage2_playable,
        "Drowned in Spectrum: {:?}",
        drowned.report.diagnostics
    );
}

#[test]
fn sole_ring_prolmph_and_lutri_tier1_custom_cards_compile_cleanly() {
    use spellwake_engine::{
        characteristics::CompanionConstraint,
        program::{
            DynamicBoundValue, EventValueKind, NameSubstringKey, ObjectClause, ObjectFilter,
            ObjectFilterFlags, TriggerEvent, ValueExpr,
        },
    };

    // 1. Sole Ring — case-insensitive name substring filter on ETB and permanent-enters trigger
    let sole_ring = compile_single(
        "normal",
        "Sole Ring",
        Some("{1}"),
        "Artifact",
        "When Sole Ring enters, exile all other permanents with \"Ring\" in their names.\nWhenever another permanent with \"Ring\" in its name enters, exile it.",
        None,
        None,
    );
    assert!(
        sole_ring.report.stage2_playable,
        "Sole Ring: {:?}",
        sole_ring.report.diagnostics
    );
    let sr_prog = sole_ring.program.expect("Sole Ring program");
    assert_eq!(sr_prog.triggered.len(), 2);
    let ring_key = NameSubstringKey::from_substring("Ring").expect("Ring key");
    let has_ring_clause = |filter: &ObjectFilter| {
        matches!(
            filter,
            ObjectFilter::Clause(ObjectClause { name_contains, .. }) if *name_contains == Some(ring_key)
        )
    };
    assert!(
        matches!(
            &*sr_prog.triggered[1].condition.event,
            TriggerEvent::Enters { subject, .. } if has_ring_clause(subject)
        ),
        "Sole Ring second trigger should filter entering permanents with \"Ring\" in their name: {:?}",
        sr_prog.triggered[1].condition.event
    );

    // 2. Prolmph, Tychopomp — colon modal header + unbulleted modes + flips lost/won
    let prolmph = compile_single(
        "normal",
        "Prolmph, Tychopomp",
        Some("{1}{B}{R}"),
        "Legendary Creature — Goblin Shaman",
        "Menace\nWhenever this creature deals combat damage to a player, flip that many coins. Choose one:\nDiscard your hand, then draw a card for each flip you lost.\n\nReturn up to one target creature card with mana value less than or equal to the number of flips you won from your graveyard to the battlefield.",
        Some(("2", "2")),
        None,
    );
    assert!(
        prolmph.report.stage2_playable,
        "Prolmph, Tychopomp: {:?}",
        prolmph.report.diagnostics
    );
    let pr_prog = prolmph.program.expect("Prolmph program");
    assert_eq!(pr_prog.triggered.len(), 1);
    let pr_body = &pr_prog.triggered[0].body;
    assert!(
        pr_body.instructions.iter().any(|ins| matches!(
            ins,
            Instruction::MutatePlayer(spec)
                if matches!(
                    &spec.op,
                    PlayerMutation::RandomEvent(RandomEventOp::FlipCoins { .. })
                )
        )),
        "Prolmph trigger should flip coins before modal prompt: {:?}",
        pr_body.instructions
    );
    let modal = pr_body
        .instructions
        .iter()
        .find_map(|ins| match ins {
            Instruction::PromptChoice(spec)
                if matches!(spec.domain, PromptDomain::Options { .. }) =>
            {
                Some(spec)
            }
            _ => None,
        })
        .expect("Prolmph should emit a 2-option modal PromptChoice");
    assert_eq!(modal.option_branches.len(), 2);
    assert!(
        modal.option_branches[0]
            .instructions
            .iter()
            .any(|ins| matches!(
                ins,
                Instruction::DrawCards(spec)
                    if spec.amount == ValueExpr::EventValue(EventValueKind::CoinFlipsLost)
            )),
        "Prolmph mode 1 should draw CoinFlipsLost cards: {:?}",
        modal.option_branches[0].instructions
    );
    assert!(
        modal.option_branches[1]
            .instructions
            .iter()
            .any(|ins| matches!(
                ins,
                Instruction::ZoneOp(spec)
                    if matches!(spec.selection, ZoneSelection::Prompt { .. })
                        && matches!(
                            &spec.source,
                            ObjectQuery::ZoneScan { filter, .. }
                                if matches!(
                                    filter.as_ref(),
                                    ObjectFilter::Clause(ObjectClause {
                                        dynamic_stat_bound: Some(b),
                                        ..
                                    }) if b.value == DynamicBoundValue::CoinFlipsWon
                                )
                        )
            )),
        "Prolmph mode 2 should prompt for graveyard creature with MV <= CoinFlipsWon: {:?}",
        modal.option_branches[1].instructions
    );

    // 3. Lutri, Second Time’s the Charm — Companion exact 2 copies + graveyard same-name spell trigger
    let lutri = compile_single(
        "normal",
        "Lutri, Second Time’s the Charm",
        Some("{1}{U/R}{U/R}"),
        "Legendary Creature — Elemental Otter",
        "Companion — Your starting deck contains exactly two copies of each nonland card. (If this card is your chosen companion, you may put it into your hand from outside the game for {3} as a sorcery.)\nWhenever you cast an instant or sorcery spell, that has the same name as a card in your graveyard, you may copy that spell. You may choose new targets for the copy.",
        Some(("3", "2")),
        None,
    );
    assert!(
        lutri.report.stage2_playable,
        "Lutri, Second Time's the Charm: {:?}",
        lutri.report.diagnostics
    );
    let lu_prog = lutri.program.expect("Lutri program");
    assert!(
        lu_prog.continuous.as_deref().into_iter().any(|st| matches!(
            st,
            StaticContinuousAbility::Companion {
                constraint: CompanionConstraint::NonlandExactCopyCount(2),
                ..
            }
        )),
        "Lutri should emit CompanionConstraint::NonlandExactCopyCount(2): {:?}",
        lu_prog.continuous
    );
    assert_eq!(lu_prog.triggered.len(), 1);
    assert!(
        matches!(
            &*lu_prog.triggered[0].condition.event,
            TriggerEvent::SpellCast { filter, .. }
                if matches!(
                    filter.object,
                    ObjectFilter::Clause(ObjectClause { flags, .. })
                        if flags.contains(ObjectFilterFlags::SAME_NAME_AS_OWN_GRAVEYARD_CARD)
                )
        ),
        "Lutri trigger should match spells sharing name with a card in controller's graveyard: {:?}",
        lu_prog.triggered[0].condition.event
    );
}
