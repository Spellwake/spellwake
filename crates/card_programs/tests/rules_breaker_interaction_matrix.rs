//! Step 4 — Combinatorial "Rules-Breaker" Interaction Matrix.
//!
//! Live `GameState` pairwise and triple interaction tests across the four hardest MTG rules
//! clusters, with every card compiled from real oracle text through `compile_custom_card`
//! (Stage 1 oracle parser + Stage 2 lowering + `Program::validate`):
//!
//! - **Cluster 1 — Layers, Timestamps, Dependencies & CDAs (CR 613)**:
//!   1. `cluster1_humility_opalescence_both_timestamps`: Humility + Opalescence + Glorious Anthem
//!      in BOTH timestamp orders (4/4 & 3/3 vs 1/1 & 1/1, with abilities removed in Layer 6).
//!   2. `cluster1_dress_down_vs_humility_with_star_cda_and_pt_layers`: `*/*` CDA creature paired
//!      with Dress Down (Layer 6 only -> 0/0 SBA death unless saved by `+1/+1` counter) vs
//!      Humility (Layer 6 + 7b -> 1/1 survives) + Layer 7c buffs/counters + Layer 7d P/T switch.
//!   3. `cluster1_painters_servant_protection_red_elemental_blast_and_land_triple`: Painter's
//!      Servant (Layer 5 color addition) + Protection from Red + Pyroblast/Red Elemental Blast,
//!      plus Blood Moon + Urborg + Dryad triple Layer 4 dependency/timestamp matrix.
//!   4. `cluster1_control_change_layer2_before_layer7_anthems_and_removal`: Control Magic (Layer 2)
//!      + opposing Anthems (Layer 7c) + Humility (Layer 6/7b) + Aura destruction reversal.
//!
//! - **Cluster 2 — Copy / Mutate / Face-Down / Animate Dead / Legend Rule (CR 707, 708, 727, 704.5j)**:
//!   5. `cluster2_clone_of_face_down_morph_and_turn_face_up`: Face-down Morph creature copied by
//!   Clone enters face-up as 2/2 colorless nameless creature with no abilities; turning original
//!   face-up leaves Clone a 2/2; Clone ignores counters and temporary pumps.
//!   6. `cluster2_clone_of_mutated_stack_and_nonlegendary_copy_legend_rule`: Mutate stack copied
//!   by Clone inherits merged copiable values (top stats + bottom abilities); Spark Double
//!   (nonlegendary copy) avoids Legend Rule while ordinary Clone triggers `CheckDecision::LegendRule`.
//!   7. `cluster2_animate_dead_with_rest_in_peace_and_humility_opalescence`: Rest in Peace exiles
//!   dying creatures so Animate Dead has no graveyard target; Humility + Opalescence leaves
//!   Animate Dead (an Aura!) as a non-creature whose LTB trigger still sacrifices the reanimated creature.
//!   8. `cluster2_clone_under_humility_and_token_copy_sba`: Clone copying Serra Angel before
//!   Humility enters keeps its Layer 1 copy values (becomes 4/4 when Humility leaves); Clone
//!   entering while Humility is already out loses its copy replacement per CR 614.12 (enters as a
//!   blank 1/1 and dies as 0/0 when Humility leaves); Cackling Counterpart token copy created under
//!   Humility becomes 4/4 when Humility leaves and ceases to exist on bounce while card Clone
//!   returns to hand.
//!
//! - **Cluster 3 — Multi-Replacement & Prohibition Chains (CR 614, 616, 119.8, 121)**:
//!   9. `cluster3_rest_in_peace_suppresses_undying_and_dies_triggers`: Rest in Peace + Undying +
//!   Blood Artist suppresses BOTH dies triggers and Undying return; removing RIP restores both.
//!  10. `cluster3_platinum_emperion_prohibits_life_cost_damage_and_lifelink`: Platinum Emperion
//!      blocks >0 life payment costs (CR 119.8), stops damage & lifelink from changing life, while
//!      resolution life-loss effects still resolve with 0 net life change.
//!  11. `cluster3_narset_draw_prohibition_vs_multi_draw_and_replacement`: Narset caps opponent
//!      draws at 1/turn (0 on subsequent draws) while controller draws freely; interacts cleanly
//!      with Thought Reflection draw doubling.
//!  12. `cluster3_competing_counter_replacements_cr616_ordering`: Doubling Season + Hardened Scales
//!      CR 616.1 order choice produces exact `4` (`(1+1)*2`) vs `3` (`1*2+1`) counters, plus
//!      Doubling Season + opponent's Vorinclex halving produces exact `1` vs `0`.
//!
//! - **Cluster 4 — Multiplayer / Combat / Team / RoI / Battles / Planeswalkers / CR 800.4a**:
//!  13. `cluster4_2hg_simultaneous_attack_split_across_battle_planeswalker_and_team`: 2HG 2v2
//!      splitting attackers across Battle (Siege), Planeswalker, and Defending Team simultaneously
//!      with cross-team blocking and Siege defeat transform.
//!  14. `cluster4_cr800_4a_mid_combat_elimination_cleanup`: 4p FFA attacker splits across P1 and P2;
//!      P1 concedes during DeclareBlockers -> P1's permanents leave cleanly, attackers at P1 deal no
//!      damage without fault, attacker at P2 still connects for exact damage.
//!  15. `cluster4_battle_defeat_transform_under_roi_and_teferi_restriction`: CR 801 RoI = 1 with
//!      Teferi, Time Raveler out-of-range (P2) vs in-range (P1) when P0 defeats a Siege during combat.
//!  16. `cluster4_goad_plus_propaganda_tax_in_3p_ffa`: CR 701.38 + CR 508.1d in 3p FFA — goaded
//!      creature is NOT forced to pay Propaganda tax to attack P1, MUST attack P2 instead, and
//!      cannot decline to attack altogether; without Propaganda, attacking P2 is illegal.
//!  17. `cluster4_cr801_curse_of_exhaustion_controller_change_detaches_and_unblocks`: CR 801.8 +
//!      CR 801.10 + CR 704.5m — Curse of Exhaustion controlled by in-range P1 blocks P0's 2nd
//!      spell; when out-of-range P2 steals Curse via Flash Aura, Curse detaches via SBA to P1's
//!      graveyard and P0's 2nd spell succeeds immediately.
//!  18. `cluster4_2hg_team_aware_enchant_opponent_creature_and_equipment_roi_sba`: 2HG 2v2
//!      team-aware `Enchant creature an opponent controls` (rejects teammate target, detaches via
//!      CR 704.5m SBA when teammate steals the enchanted creature) + 4p FFA CR 801.8 Equipment
//!      detachment when controller changes to an out-of-range seat.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::{Color, KeywordAbility},
    checks::CheckDecision,
    combat::{AttackDeclaration, BlockDeclaration, CombatDecision, CombatRules},
    effects::{
        CounterKind, DecisionReply, DrawReplacementChoice, DrawReplacementDomain, EffectError,
        OptionalEffectChoice, SeedCard, ZoneReplacementReply,
    },
    face_down::FaceDownKind,
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
    land::{BasicLandType, EntryChoice},
    mana::{CastingPayment, HybridSide, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::SeatId,
    program::Program,
    setup::GameSeed,
    targets::TargetRef,
    turn::{Step, TurnStart},
    variants::{TableVariant, TeamId},
};

const P0: SeatId = SeatId(0);
const P1: SeatId = SeatId(1);
const P2: SeatId = SeatId(2);
const P3: SeatId = SeatId(3);

fn with_large_stack<F: FnOnce() + Send + 'static>(f: F) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn test thread");
    handle.join().expect("test thread panicked");
}

fn matrix_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Angel",
        "Artificer",
        "Bear",
        "Beast",
        "Bird",
        "Cat",
        "Cleric",
        "Demon",
        "Dinosaur",
        "Dragon",
        "Dryad",
        "Elemental",
        "Elf",
        "Golem",
        "Human",
        "Illusion",
        "Knight",
        "Lhurgoyf",
        "Nymph",
        "Phyrexian",
        "Praetor",
        "Scarecrow",
        "Shapeshifter",
        "Soldier",
        "Spirit",
        "Vampire",
        "Wizard",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("rules-breaker-matrix-v1".to_string(), [0u8; 32], members)
            .expect("matrix vocab"),
    )
}

fn compile_face(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    loyalty: Option<&str>,
    oracle_text: &str,
) -> Program {
    let input = CustomCardCompileInput {
        layout: "normal".to_string(),
        rarity: "rare".to_string(),
        faces: vec![CustomCardFaceRules {
            name: name.to_string(),
            mana_cost: mana_cost.map(str::to_string),
            type_line: type_line.to_string(),
            oracle_text: oracle_text.to_string(),
            power: pt.map(|(p, _)| p.to_string()),
            toughness: pt.map(|(_, t)| t.to_string()),
            loyalty: loyalty.map(str::to_string),
            defense: None,
            color_indicator: None,
        }],
        set_plugin: None,
    };
    let compiled = compile_custom_card(&input, vocab);
    assert!(
        compiled.report.stage1_parsed && compiled.report.stage2_playable,
        "card '{name}' failed to compile cleanly: {:?}",
        compiled.report.diagnostics
    );
    *compiled
        .program
        .unwrap_or_else(|| panic!("card '{name}' compiled without Program"))
}

#[allow(clippy::too_many_arguments)]
fn compile_siege(
    vocab: &CreatureTypeVocabulary,
    front_name: &str,
    mana_cost: &str,
    defense: &str,
    front_oracle: &str,
    back_name: &str,
    back_type_line: &str,
    back_pt: Option<(&str, &str)>,
    back_oracle: &str,
    back_color_indicator: Option<Vec<&str>>,
) -> Program {
    let input = CustomCardCompileInput {
        layout: "transform".to_string(),
        rarity: "rare".to_string(),
        faces: vec![
            CustomCardFaceRules {
                name: front_name.to_string(),
                mana_cost: Some(mana_cost.to_string()),
                type_line: "Battle \u{2014} Siege".to_string(),
                oracle_text: front_oracle.to_string(),
                power: None,
                toughness: None,
                loyalty: None,
                defense: Some(defense.to_string()),
                color_indicator: None,
            },
            CustomCardFaceRules {
                name: back_name.to_string(),
                mana_cost: None,
                type_line: back_type_line.to_string(),
                oracle_text: back_oracle.to_string(),
                power: back_pt.map(|(p, _)| p.to_string()),
                toughness: back_pt.map(|(_, t)| t.to_string()),
                loyalty: None,
                defense: None,
                color_indicator: back_color_indicator
                    .map(|v| v.into_iter().map(str::to_string).collect()),
            },
        ],
        set_plugin: None,
    };
    let compiled = compile_custom_card(&input, vocab);
    assert!(
        compiled.report.stage1_parsed && compiled.report.stage2_playable,
        "siege '{front_name} // {back_name}' failed to compile cleanly: {:?}",
        compiled.report.diagnostics
    );
    *compiled
        .program
        .unwrap_or_else(|| panic!("siege '{front_name}' compiled without Program"))
}

fn spend(items: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: items
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn make_game(
    id: u64,
    seats: Vec<SeatId>,
    active: SeatId,
    cards: Vec<SeedCard>,
    bf_order: Vec<CardId>,
    life: i64,
    variant: TableVariant,
    seat_teams: BTreeMap<SeatId, TeamId>,
    range_of_influence: Option<u8>,
    step: Step,
    vocab: &Arc<CreatureTypeVocabulary>,
) -> GameState {
    let names = Arc::new(NameRules::literal_names());
    let mut seed = GameSeed::with_uniform_life(
        seats,
        active,
        cards,
        bf_order,
        vec![],
        life.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(vocab),
        Arc::clone(&names),
    );
    seed.table_variant = variant;
    seed.seat_teams = seat_teams;
    seed.range_of_influence = range_of_influence;
    let context = GameContext::new(
        format!("matrix-{id}"),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "matrix".into(),
        "commander".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(id.into()),
        context,
        seed,
        TurnStart { number: 1, step },
    )
    .expect("initialize_scheduled")
    .into_state()
}

fn find_card(game: &GameState, cid: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(cid)
        .unwrap_or_else(|| panic!("card {cid:?} not found"))
}

fn zone_of(game: &GameState, cid: CardId) -> Option<ObjectZone> {
    let oid = game.execution().window().cards().current_identity(cid)?;
    Some(game.execution().window().cards().get(oid)?.zone())
}

fn pt_of(game: &GameState, cid: CardId) -> (RulesInteger, RulesInteger) {
    let eval = game.execution().evaluated_characteristics().expect("eval");
    let oid = find_card(game, cid);
    let pt = eval
        .get(oid)
        .and_then(|o| o.power_toughness.as_ref())
        .unwrap_or_else(|| panic!("no P/T for {cid:?}"));
    (pt.derived.power.clone(), pt.derived.toughness.clone())
}

fn pass_once(game: GameState) -> GameState {
    let &actor = game
        .execution()
        .window()
        .unpassed_priority_holders()
        .first()
        .expect("priority holder");
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: GameCommand::Pass,
    })
    .expect("pass")
    .into_state()
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..80 {
        if game.outcome().is_some() {
            break;
        }
        if game.pending_decision().is_some() {
            panic!(
                "unexpected pending decision during resolve_stack: {:?}",
                game.pending_decision().unwrap().frame()
            );
        }
        if game.execution().window().entries().is_empty() {
            break;
        }
        game = pass_once(game);
    }
    assert!(
        game.execution().window().entries().is_empty() || game.outcome().is_some(),
        "stack failed to empty"
    );
    game
}

fn pass_until_step(mut game: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..160 {
        if game.outcome().is_some() {
            break;
        }
        let pos = game.turn().unwrap().position();
        if pos.number == target_turn && pos.step == target_step {
            return game;
        }
        if game.pending_decision().is_some() {
            return game;
        }
        game = pass_once(game);
    }
    game
}

fn filler_library(owner: SeatId, start_id: u64, count: u64, prog: &Program) -> Vec<SeedCard> {
    (0..count)
        .map(|i| SeedCard {
            card: CardId(start_id + i),
            owner,
            destination: ObjectDestination::LibraryTop,
            program: prog.clone(),
        })
        .collect()
}

fn plains_prog(v: &CreatureTypeVocabulary) -> Program {
    compile_face(
        v,
        "Plains",
        "Basic Land \u{2014} Plains",
        None,
        None,
        None,
        "",
    )
}

fn bear_prog(v: &CreatureTypeVocabulary) -> Program {
    compile_face(
        v,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        None,
        "",
    )
}

// ===========================================================================
// CLUSTER 1 — Layers, Timestamps, Dependencies & CDAs (CR 613)
// ===========================================================================

#[test]
fn cluster1_humility_opalescence_both_timestamps() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let humility = compile_face(
            &v,
            "Humility",
            "Enchantment",
            Some("{2}{W}{W}"),
            None,
            None,
            "All creatures lose all abilities and have base power and toughness 1/1.",
        );
        let opalescence = compile_face(
            &v,
            "Opalescence",
            "Enchantment",
            Some("{2}{W}{W}"),
            None,
            None,
            "Each other non-Aura enchantment is a creature in addition to its other types and has base power and toughness each equal to its mana value.",
        );
        let anthem = compile_face(
            &v,
            "Glorious Anthem",
            "Enchantment",
            Some("{1}{W}{W}"),
            None,
            None,
            "Creatures you control get +1/+1.",
        );
        let bear = bear_prog(&v);
        let plains = plains_prog(&v);

        for humility_first in [true, false] {
            let hum_c = CardId(1);
            let opa_c = CardId(2);
            let ant_c = CardId(3);
            let bear_c = CardId(4);
            let mut cards = vec![
                SeedCard {
                    card: hum_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: humility.clone(),
                },
                SeedCard {
                    card: opa_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: opalescence.clone(),
                },
                SeedCard {
                    card: ant_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: anthem.clone(),
                },
                SeedCard {
                    card: bear_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: bear.clone(),
                },
            ];
            cards.extend(filler_library(P0, 100, 5, &plains));
            cards.extend(filler_library(P1, 200, 5, &plains));

            let bf_order = if humility_first {
                vec![hum_c, ant_c, bear_c, opa_c]
            } else {
                vec![opa_c, ant_c, bear_c, hum_c]
            };

            let game = make_game(
                98101 + u64::from(humility_first),
                vec![P0, P1],
                P0,
                cards,
                bf_order,
                20,
                TableVariant::StandardFfa,
                BTreeMap::new(),
                None,
                Step::PrecombatMain,
                &v,
            );

            let eval = game.execution().evaluated_characteristics().expect("eval");
            let hum_view = eval.get(find_card(&game, hum_c)).expect("humility");
            let opa_view = eval.get(find_card(&game, opa_c)).expect("opalescence");
            let ant_view = eval.get(find_card(&game, ant_c)).expect("anthem");

            // Layer 4: Opalescence animates every OTHER non-Aura enchantment (Humility & Anthem, NOT Opalescence itself!).
            assert!(
                hum_view.is_creature(),
                "humility_first={humility_first}: Humility must be a creature via Layer 4 Opalescence"
            );
            assert!(
                ant_view.is_creature(),
                "humility_first={humility_first}: Glorious Anthem must be a creature via Layer 4 Opalescence"
            );
            assert!(
                !opa_view.is_creature(),
                "humility_first={humility_first}: Opalescence says 'Each other non-Aura enchantment' so it must NOT animate itself"
            );

            // Layer 6: Humility removes Glorious Anthem's +1/+1 static ability in BOTH timestamp orders!
            // Therefore Grizzly Bears is 1/1 (NOT 2/2) in BOTH orders!
            assert_eq!(
                pt_of(&game, bear_c),
                (1.into(), 1.into()),
                "humility_first={humility_first}: Bear must be 1/1 (Anthem lost its +1/+1 in Layer 6!)"
            );

            // Layer 7b (CR 613.7 timestamp order!):
            // - Humility first, Opalescence second -> Opalescence overwrites Humility's 1/1 with mana value (4/4 & 3/3)!
            // - Opalescence first, Humility second -> Humility overwrites Opalescence's mana value with 1/1!
            if humility_first {
                assert_eq!(
                    pt_of(&game, hum_c),
                    (4.into(), 4.into()),
                    "CR 613.7: Humility (ts 1) + Opalescence (ts 2) -> Humility must be 4/4!"
                );
                assert_eq!(
                    pt_of(&game, ant_c),
                    (3.into(), 3.into()),
                    "CR 613.7: Humility (ts 1) + Opalescence (ts 2) -> Glorious Anthem (MV 3) must be 3/3!"
                );
            } else {
                assert_eq!(
                    pt_of(&game, hum_c),
                    (1.into(), 1.into()),
                    "CR 613.7: Opalescence (ts 1) + Humility (ts 2) -> Humility must be 1/1!"
                );
                assert_eq!(
                    pt_of(&game, ant_c),
                    (1.into(), 1.into()),
                    "CR 613.7: Opalescence (ts 1) + Humility (ts 2) -> Glorious Anthem must be 1/1!"
                );
            }
        }
    });
}

#[test]
fn cluster1_dress_down_vs_humility_with_star_cda_and_pt_layers() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let star_cda = compile_face(
            &v,
            "Swarm Lhurgoyf",
            "Creature \u{2014} Lhurgoyf",
            Some("{1}{G}"),
            Some(("*", "*")),
            None,
            "Swarm Lhurgoyf's power and toughness are each equal to the number of creatures on the battlefield.",
        );
        let dress_down = compile_face(
            &v,
            "Dress Down",
            "Enchantment",
            Some("{0}"),
            None,
            None,
            "Flash\nCreatures lose all abilities.",
        );
        let humility = compile_face(
            &v,
            "Humility",
            "Enchantment",
            Some("{0}"),
            None,
            None,
            "All creatures lose all abilities and have base power and toughness 1/1.",
        );
        let put_counter = compile_face(
            &v,
            "Zero Counter",
            "Sorcery",
            Some("{0}"),
            None,
            None,
            "Put a +1/+1 counter on target creature.",
        );
        let pump_2_0 = compile_face(
            &v,
            "Zero Strength",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Target creature gets +2/+0 until end of turn.",
        );
        let switch_pt = compile_face(
            &v,
            "Zero Invert",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Switch target creature's power and toughness until end of turn.",
        );
        let bear = bear_prog(&v);
        let plains = plains_prog(&v);

        // Part A: Dress Down (Layer 6 only) removes */* CDA -> 0/0 -> dies to SBA (CR 704.5f),
        // while a second */* CDA with a +1/+1 counter survives as 1/1 (Layer 7c)!
        let cda_naked = CardId(1);
        let cda_saved = CardId(2);
        let bear_c = CardId(3);
        let counter_c = CardId(4);
        let dd_c = CardId(5);
        let mut cards = vec![
            SeedCard {
                card: cda_naked,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: star_cda.clone(),
            },
            SeedCard {
                card: cda_saved,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: star_cda.clone(),
            },
            SeedCard {
                card: bear_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: bear.clone(),
            },
            SeedCard {
                card: counter_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: put_counter.clone(),
            },
            SeedCard {
                card: dd_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: dress_down,
            },
        ];
        cards.extend(filler_library(P0, 100, 5, &plains));
        cards.extend(filler_library(P1, 200, 5, &plains));

        let mut g = make_game(
            98103,
            vec![P0, P1],
            P0,
            cards,
            vec![cda_naked, cda_saved, bear_c],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        // Initially 3 creatures -> both CDAs are 3/3!
        assert_eq!(pt_of(&g, cda_naked), (3.into(), 3.into()));
        assert_eq!(pt_of(&g, cda_saved), (3.into(), 3.into()));

        // Put a +1/+1 counter on cda_saved -> 4/4!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, counter_c),
                    target: TargetRef::Object(find_card(&g, cda_saved)),
                    payment: spend(&[]),
                },
            })
            .expect("cast counter")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(pt_of(&g, cda_saved), (4.into(), 4.into()));

        // Cast Dress Down -> cda_naked loses CDA in Layer 6 -> 0/0 -> dies to SBA!
        // cda_saved becomes 0/0 + 1/+1 counter = 1/1 -> survives!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, dd_c),
                    payment: None,
                },
            })
            .expect("cast dress down")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            zone_of(&g, cda_naked),
            Some(ObjectZone::Graveyard(P0)),
            "CR 613.6 + 704.5f: naked */* CDA under Dress Down must become 0/0 and die to SBA!"
        );
        assert_eq!(
            zone_of(&g, cda_saved),
            Some(ObjectZone::Battlefield),
            "CR 613.4c: */* CDA with +1/+1 counter under Dress Down must survive as 1/1!"
        );
        assert_eq!(pt_of(&g, cda_saved), (1.into(), 1.into()));

        // Part B: Humility (Layer 6 + 7b 1/1) + +1/+1 counter (Layer 7c) + +2/+0 (Layer 7c) + P/T switch (Layer 7d)!
        // Base 1/1 + counter (+1/+1) + pump (+2/+0) = 4/2 -> switched in Layer 7d = 2/4!
        let cda_b = CardId(10);
        let hum_b = CardId(11);
        let cnt_b = CardId(12);
        let pmp_b = CardId(13);
        let sw_b = CardId(14);
        let mut cards_b = vec![
            SeedCard {
                card: cda_b,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: star_cda,
            },
            SeedCard {
                card: hum_b,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: humility,
            },
            SeedCard {
                card: cnt_b,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: put_counter,
            },
            SeedCard {
                card: pmp_b,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: pump_2_0,
            },
            SeedCard {
                card: sw_b,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: switch_pt,
            },
        ];
        cards_b.extend(filler_library(P0, 100, 5, &plains));
        cards_b.extend(filler_library(P1, 200, 5, &plains));

        let mut gb = make_game(
            98104,
            vec![P0, P1],
            P0,
            cards_b,
            vec![cda_b, hum_b],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        assert_eq!(pt_of(&gb, cda_b), (1.into(), 1.into()));
        for spell_c in [cnt_b, pmp_b, sw_b] {
            gb = gb
                .advance(GameInput {
                    basis: gb.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastPaid {
                        spell: find_card(&gb, spell_c),
                        target: TargetRef::Object(find_card(&gb, cda_b)),
                        payment: spend(&[]),
                    },
                })
                .expect("cast layer 7c/7d spell")
                .into_state();
            gb = resolve_stack(gb);
        }
        assert_eq!(
            pt_of(&gb, cda_b),
            (2.into(), 4.into()),
            "CR 613.4b->c->d: Humility 1/1 + (+1/+1 counter) + (+2/+0) = 4/2 -> switched = 2/4!"
        );
    });
}

#[test]
fn cluster1_painters_servant_protection_red_elemental_blast_and_land_triple() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let painter = compile_face(
            &v,
            "Painter's Servant",
            "Artifact Creature \u{2014} Scarecrow",
            Some("{0}"),
            Some(("1", "3")),
            None,
            "As Painter's Servant enters, choose a color.\nAll cards that aren't on the battlefield, spells, and permanents are the chosen color in addition to their other colors.",
        );
        let pro_red = compile_face(
            &v,
            "Silver Knight",
            "Creature \u{2014} Human Knight",
            Some("{W}{W}"),
            Some(("2", "2")),
            None,
            "Protection from red",
        );
        let white_kill = compile_face(
            &v,
            "White Exile",
            "Instant",
            Some("{W}"),
            None,
            None,
            "Exile target creature.",
        );
        let pyroblast_destroy = compile_face(
            &v,
            "Blue Bane",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Destroy target blue permanent.",
        );
        let bear = bear_prog(&v);
        let plains = plains_prog(&v);

        // Part A: Painter's Servant chooses Red -> White spell becomes White+Red -> CANNOT target
        // creature with Protection from Red!
        let painter_c = CardId(1);
        let knight_c = CardId(2);
        let white_kill_c = CardId(3);
        let plains_bf = CardId(4);
        let mut cards = vec![
            SeedCard {
                card: painter_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: painter.clone(),
            },
            SeedCard {
                card: knight_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: pro_red,
            },
            SeedCard {
                card: white_kill_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: white_kill,
            },
            SeedCard {
                card: plains_bf,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: plains.clone(),
            },
        ];
        cards.extend(filler_library(P0, 100, 5, &plains));
        cards.extend(filler_library(P1, 200, 5, &plains));

        let mut g = make_game(
            98105,
            vec![P0, P1],
            P0,
            cards,
            vec![knight_c, plains_bf],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        // Cast Painter's Servant and choose Red!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, painter_c),
                    payment: None,
                },
            })
            .expect("cast painter")
            .into_state();
        g = pass_once(g);
        g = pass_once(g);
        let dec = g
            .pending_decision()
            .expect("Painter's Servant color choice");
        let did = dec.id();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::EntryChoice(EntryChoice::Color(ManaType::Red)),
                },
            })
            .expect("choose Red")
            .into_state();
        g = resolve_stack(g);

        // Verify Silver Knight AND Painter's Servant are now Red in Layer 5!
        let eval = g.execution().evaluated_characteristics().expect("eval");
        assert!(
            eval.get(find_card(&g, knight_c))
                .unwrap()
                .current_colors
                .contains(&Color::Red),
            "Painter's Servant must make battlefield permanents Red in Layer 5!"
        );

        // Tap Plains for {W} and attempt to target Silver Knight (protection from red) with White Exile
        // (which Painter's Servant ALSO makes Red!) -> MUST BE REJECTED as IllegalTarget!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::ActivateMana {
                    source: find_card(&g, plains_bf),
                    ability: spellwake_engine::mana::ManaAbilityRef::BasicLand(
                        BasicLandType::Plains,
                    ),
                },
            })
            .expect("tap plains")
            .into_state();
        let err = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, white_kill_c),
                    target: TargetRef::Object(find_card(&g, knight_c)),
                    payment: spend(&[(ManaType::White, 1)]),
                },
            })
            .expect_err(
                "White spell made Red by Painter's Servant must NOT target pro-Red Knight!",
            );
        assert!(
            matches!(err, GameError::Effect(EffectError::IllegalTarget)),
            "expected IllegalTarget due to Layer 5 Red + protection from red, got {err:?}"
        );

        // Part B: Painter's Servant choosing Blue lets "Destroy target blue permanent" destroy a
        // green Grizzly Bears!
        let painter_b = CardId(10);
        let bear_b = CardId(11);
        let bane_b = CardId(12);
        let mut cards_b = vec![
            SeedCard {
                card: painter_b,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: painter,
            },
            SeedCard {
                card: bear_b,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear,
            },
            SeedCard {
                card: bane_b,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: pyroblast_destroy,
            },
        ];
        cards_b.extend(filler_library(P0, 100, 5, &plains));
        cards_b.extend(filler_library(P1, 200, 5, &plains));

        let mut gb = make_game(
            98106,
            vec![P0, P1],
            P0,
            cards_b,
            vec![bear_b],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        // Before Painter's Servant: Blue Bane CANNOT target green Bear!
        let err_before = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&gb, bane_b),
                    target: TargetRef::Object(find_card(&gb, bear_b)),
                    payment: spend(&[]),
                },
            })
            .expect_err("green bear is not blue before Painter's Servant");
        assert!(matches!(
            err_before,
            GameError::Effect(EffectError::IllegalTarget)
        ));

        // Cast Painter's Servant choosing Blue -> now Blue Bane destroys the Bear!
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&gb, painter_b),
                    payment: None,
                },
            })
            .expect("cast painter B")
            .into_state();
        gb = pass_once(gb);
        gb = pass_once(gb);
        let did_b = gb.pending_decision().expect("color choice B").id();
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did_b,
                    choice: DecisionReply::EntryChoice(EntryChoice::Color(ManaType::Blue)),
                },
            })
            .expect("choose Blue")
            .into_state();
        gb = resolve_stack(gb);

        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&gb, bane_b),
                    target: TargetRef::Object(find_card(&gb, bear_b)),
                    payment: spend(&[]),
                },
            })
            .expect("Blue Bane must now legally target Blue+Green Bear!")
            .into_state();
        gb = resolve_stack(gb);
        assert_eq!(zone_of(&gb, bear_b), Some(ObjectZone::Graveyard(P1)));

        // Part C: Triple Layer 4 Blood Moon + Urborg + Dryad across timestamp permutations!
        let blood_moon = compile_face(
            &v,
            "Blood Moon",
            "Enchantment",
            Some("{2}{R}"),
            None,
            None,
            "Nonbasic lands are Mountains.",
        );
        let urborg = compile_face(
            &v,
            "Urborg, Tomb of Yawgmoth",
            "Legendary Land",
            None,
            None,
            None,
            "Each land is a Swamp in addition to its other land types.",
        );
        let dryad = compile_face(
            &v,
            "Dryad of the Ilysian Grove",
            "Enchantment Creature \u{2014} Nymph Dryad",
            Some("{2}{G}"),
            Some(("2", "4")),
            None,
            "Lands you control are every basic land type in addition to their other types.",
        );
        let nonbasic = compile_face(
            &v,
            "Wastes Field",
            "Land",
            None,
            None,
            None,
            "{T}: Add {C}.",
        );
        for (dryad_after_bm, order_idx) in [(true, 0u64), (false, 1u64)] {
            let bm_c = CardId(20);
            let urb_c = CardId(21);
            let dry_c = CardId(22);
            let nb_c = CardId(23);
            let mut tc = vec![
                SeedCard {
                    card: bm_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: blood_moon.clone(),
                },
                SeedCard {
                    card: urb_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: urborg.clone(),
                },
                SeedCard {
                    card: dry_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: dryad.clone(),
                },
                SeedCard {
                    card: nb_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: nonbasic.clone(),
                },
            ];
            tc.extend(filler_library(P0, 100, 5, &plains));
            tc.extend(filler_library(P1, 200, 5, &plains));
            let bf_order = if dryad_after_bm {
                vec![urb_c, bm_c, dry_c, nb_c]
            } else {
                vec![dry_c, urb_c, bm_c, nb_c]
            };
            let gt = make_game(
                98107 + order_idx,
                vec![P0, P1],
                P0,
                tc,
                bf_order,
                20,
                TableVariant::StandardFfa,
                BTreeMap::new(),
                None,
                Step::PrecombatMain,
                &v,
            );
            let ev = gt.execution().evaluated_characteristics().expect("eval");
            let nb_subtypes = &ev.get(find_card(&gt, nb_c)).unwrap().current_land_subtypes;
            if dryad_after_bm {
                assert_eq!(
                    nb_subtypes.len(),
                    5,
                    "Urborg -> Blood Moon -> Dryad: Blood Moon suppresses Urborg, then Dryad adds all 5 basic land types!"
                );
            } else {
                assert_eq!(
                    nb_subtypes.len(),
                    1,
                    "Dryad -> Urborg -> Blood Moon: Blood Moon overwrites Dryad by timestamp & suppresses Urborg by dependency -> ONLY Mountain!"
                );
            }
        }
    });
}

#[test]
fn cluster1_control_change_layer2_before_layer7_anthems_and_removal() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let control_magic = compile_face(
            &v,
            "Control Magic",
            "Enchantment \u{2014} Aura",
            Some("{0}"),
            None,
            None,
            "Enchant creature\nYou control enchanted creature.",
        );
        let anthem_p0 = compile_face(
            &v,
            "P0 Banner",
            "Enchantment",
            Some("{1}{W}"),
            None,
            None,
            "Creatures you control get +2/+2.",
        );
        let anthem_p1 = compile_face(
            &v,
            "P1 Banner",
            "Enchantment",
            Some("{1}{W}"),
            None,
            None,
            "Creatures you control get +1/+0.",
        );
        let disenchant = compile_face(
            &v,
            "Zero Disenchant",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Destroy target enchantment.",
        );
        let bear = bear_prog(&v);
        let plains = plains_prog(&v);

        let bear_c = CardId(1);
        let ant0_c = CardId(2);
        let ant1_c = CardId(3);
        let cm_c = CardId(4);
        let dis_c = CardId(5);
        let mut cards = vec![
            SeedCard {
                card: bear_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear,
            },
            SeedCard {
                card: ant0_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: anthem_p0,
            },
            SeedCard {
                card: ant1_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: anthem_p1,
            },
            SeedCard {
                card: cm_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: control_magic,
            },
            SeedCard {
                card: dis_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: disenchant,
            },
        ];
        cards.extend(filler_library(P0, 100, 5, &plains));
        cards.extend(filler_library(P1, 200, 5, &plains));

        let mut g = make_game(
            98109,
            vec![P0, P1],
            P0,
            cards,
            vec![bear_c, ant0_c, ant1_c],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        // Under P1's control: Bear 2/2 + P1's +1/+0 = 3/2!
        assert_eq!(pt_of(&g, bear_c), (3.into(), 2.into()));

        // P0 steals Bear with Control Magic -> Layer 2 control changes to P0 BEFORE Layer 7c Anthems!
        // Now Bear is 2/2 + P0's +2/+2 = 4/4 (and NO LONGER gets P1's +1/+0)!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, cm_c),
                    target: TargetRef::Object(find_card(&g, bear_c)),
                    payment: spend(&[]),
                },
            })
            .expect("cast control magic")
            .into_state();
        g = resolve_stack(g);
        let eval_stolen = g.execution().evaluated_characteristics().expect("eval");
        assert_eq!(
            eval_stolen.get(find_card(&g, bear_c)).unwrap().controller,
            Some(P0)
        );
        assert_eq!(
            pt_of(&g, bear_c),
            (4.into(), 4.into()),
            "CR 613.1b + 613.4c: Layer 2 control change must swap Anthem buffs from P1 (+1/+0) to P0 (+2/+2)!"
        );

        // Destroy Control Magic -> Bear returns to P1 and reverts to 3/2!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, dis_c),
                    target: TargetRef::Object(find_card(&g, cm_c)),
                    payment: spend(&[]),
                },
            })
            .expect("cast disenchant")
            .into_state();
        g = resolve_stack(g);
        let eval_restored = g.execution().evaluated_characteristics().expect("eval");
        assert_eq!(
            eval_restored.get(find_card(&g, bear_c)).unwrap().controller,
            Some(P1)
        );
        assert_eq!(pt_of(&g, bear_c), (3.into(), 2.into()));
    });
}

// ===========================================================================
// CLUSTER 2 — Copy / Mutate / Face-Down / Animate Dead / Legend Rule
// ===========================================================================

#[test]
fn cluster2_clone_of_face_down_morph_and_turn_face_up() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let morph_creature = compile_face(
            &v,
            "Willbender Variant",
            "Creature \u{2014} Human Wizard",
            Some("{1}{U}"),
            Some(("4", "5")),
            None,
            "Flying\nMorph {0}",
        );
        let clone_card = compile_face(
            &v,
            "Clone",
            "Creature \u{2014} Shapeshifter",
            Some("{0}"),
            Some(("0", "0")),
            None,
            "You may have Clone enter as a copy of any creature on the battlefield.",
        );
        let plains = plains_prog(&v);

        let morph_c = CardId(1);
        let clone_c = CardId(2);
        let mtn_c = CardId(3);
        let mtn_c2 = CardId(4);
        let mtn_c3 = CardId(5);
        let mut cards = vec![
            SeedCard {
                card: morph_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: morph_creature,
            },
            SeedCard {
                card: clone_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: clone_card,
            },
            SeedCard {
                card: mtn_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: plains.clone(),
            },
            SeedCard {
                card: mtn_c2,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: plains.clone(),
            },
            SeedCard {
                card: mtn_c3,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: plains.clone(),
            },
        ];
        cards.extend(filler_library(P0, 100, 5, &plains));
        cards.extend(filler_library(P1, 200, 5, &plains));

        let mut g = make_game(
            98201,
            vec![P0, P1],
            P0,
            cards,
            vec![mtn_c, mtn_c2, mtn_c3],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        // Tap 3 Plains for {3} to cast Morph face-down!
        for lc in [mtn_c, mtn_c2, mtn_c3] {
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P0,
                    command: GameCommand::ActivateMana {
                        source: find_card(&g, lc),
                        ability: spellwake_engine::mana::ManaAbilityRef::BasicLand(
                            BasicLandType::Plains,
                        ),
                    },
                })
                .expect("tap plains")
                .into_state();
        }
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastFaceDown {
                    restricted_mana: Vec::new(),
                    spell: find_card(&g, morph_c),
                    kind: FaceDownKind::Morph,
                    payment: Some(spend(&[(ManaType::White, 3)])),
                },
            })
            .expect("cast morph face-down")
            .into_state();
        g = resolve_stack(g);

        let morph_oid = find_card(&g, morph_c);
        assert_eq!(pt_of(&g, morph_c), (2.into(), 2.into()));

        // Cast Clone copying the face-down Morph permanent!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, clone_c),
                    payment: None,
                },
            })
            .expect("cast clone")
            .into_state();
        g = pass_once(g);
        g = pass_once(g);
        let dec = g.pending_decision().expect("Clone EntryCopy decision");
        let did = dec.id();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                        morph_oid,
                    ))),
                },
            })
            .expect("Clone copies face-down Morph")
            .into_state();
        g = resolve_stack(g);

        // CR 707.2 + 708.2: Clone enters FACE-UP as a 2/2 colorless nameless creature with NO abilities!
        let eval_after_clone = g.execution().evaluated_characteristics().expect("eval");
        let clone_view = eval_after_clone
            .get(find_card(&g, clone_c))
            .expect("clone view");
        assert_eq!(pt_of(&g, clone_c), (2.into(), 2.into()));
        assert!(
            clone_view.current_colors.is_empty(),
            "CR 708.2: Clone of face-down Morph must be colorless"
        );
        assert!(
            !clone_view.keywords.contains(&KeywordAbility::Flying),
            "CR 708.2: Clone of face-down Morph must NOT have Flying"
        );

        // Now turn the ORIGINAL Morph creature face-up via Morph {0}:
        // Original becomes 4/5 Blue Flying; Clone MUST STAY a 2/2 colorless creature without Flying!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::TurnFaceUp {
                    permanent: find_card(&g, morph_c),
                    ability: 0,
                    payment: Some(spend(&[])),
                    selected_objects: vec![],
                },
            })
            .expect("turn morph face up")
            .into_state();
        let eval_after_flip = g.execution().evaluated_characteristics().expect("eval");
        let morph_after = eval_after_flip
            .get(find_card(&g, morph_c))
            .expect("morph after flip");
        let clone_after = eval_after_flip
            .get(find_card(&g, clone_c))
            .expect("clone after flip");
        assert_eq!(pt_of(&g, morph_c), (4.into(), 5.into()));
        assert!(morph_after.keywords.contains(&KeywordAbility::Flying));
        assert_eq!(
            pt_of(&g, clone_c),
            (2.into(), 2.into()),
            "CR 707.2: Turning original Morph face-up must NOT change Clone!"
        );
        assert!(clone_after.current_colors.is_empty());
        assert!(!clone_after.keywords.contains(&KeywordAbility::Flying));
    });
}

#[test]
fn cluster2_clone_of_mutated_stack_and_nonlegendary_copy_legend_rule() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let host_bear = compile_face(
            &v,
            "Vigilant Bear",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            None,
            "Vigilance",
        );
        let mutator = compile_face(
            &v,
            "Sky Beast",
            "Creature \u{2014} Beast",
            Some("{3}{G}"),
            Some(("4", "4")),
            None,
            "Mutate {0}\nFlying",
        );
        let clone_card = compile_face(
            &v,
            "Clone",
            "Creature \u{2014} Shapeshifter",
            Some("{0}"),
            Some(("0", "0")),
            None,
            "You may have Clone enter as a copy of any creature on the battlefield.",
        );
        let spark_double = compile_face(
            &v,
            "Spark Double",
            "Creature \u{2014} Illusion",
            Some("{0}"),
            Some(("0", "0")),
            None,
            "You may have Spark Double enter as a copy of a creature or planeswalker you control, except it enters with an additional +1/+1 counter on it if it's a creature, it enters with an additional loyalty counter on it if it's a planeswalker, and it isn't legendary.",
        );
        let legend_bear = compile_face(
            &v,
            "Ayula, Queen Among Bears",
            "Legendary Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            None,
            "",
        );
        let plains = plains_prog(&v);

        // Part A: Mutate Sky Beast ON TOP of Vigilant Bear -> merged permanent is 4/4 with Flying + Vigilance!
        // Then Clone copies the mutated permanent -> CR 707.2 + 727.2: Clone is ALSO 4/4 with Flying + Vigilance!
        let host_c = CardId(1);
        let mut_c = CardId(2);
        let clone_c = CardId(3);
        let mut cards = vec![
            SeedCard {
                card: host_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: host_bear,
            },
            SeedCard {
                card: mut_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: mutator,
            },
            SeedCard {
                card: clone_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: clone_card.clone(),
            },
        ];
        cards.extend(filler_library(P0, 100, 5, &plains));
        cards.extend(filler_library(P1, 200, 5, &plains));

        let mut g = make_game(
            98202,
            vec![P0, P1],
            P0,
            cards,
            vec![host_c],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastWithResources {
                    spell: find_card(&g, mut_c),
                    target: Some(TargetRef::Object(find_card(&g, host_c))),
                    payment: CastingPayment {
                        use_alternative: true,
                        mana: Some(spend(&[])),
                        ..CastingPayment::default()
                    },
                },
            })
            .expect("cast mutate")
            .into_state();
        g = pass_once(g);
        g = pass_once(g);
        let dec = g.pending_decision().expect("MutateOnTop decision");
        let did = dec.id();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::MutateOnTop(true),
                },
            })
            .expect("mutate on top")
            .into_state();
        g = resolve_stack(g);

        let merged_oid = find_card(&g, host_c);
        let eval_mut = g.execution().evaluated_characteristics().expect("eval");
        let merged_view = eval_mut.get(merged_oid).expect("merged view");
        assert_eq!(pt_of(&g, host_c), (4.into(), 4.into()));
        assert!(merged_view.keywords.contains(&KeywordAbility::Flying));
        assert!(merged_view.keywords.contains(&KeywordAbility::Vigilance));

        // Clone copies the mutated stack!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, clone_c),
                    payment: None,
                },
            })
            .expect("cast clone")
            .into_state();
        g = pass_once(g);
        g = pass_once(g);
        let did_c = g.pending_decision().expect("Clone copy mutated").id();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did_c,
                    choice: DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                        merged_oid,
                    ))),
                },
            })
            .expect("clone copies mutated stack")
            .into_state();
        g = resolve_stack(g);

        let eval_clone = g.execution().evaluated_characteristics().expect("eval");
        let clone_view = eval_clone.get(find_card(&g, clone_c)).expect("clone view");
        assert_eq!(
            pt_of(&g, clone_c),
            (4.into(), 4.into()),
            "CR 707.2 + 727.2: Clone of mutated permanent must inherit top P/T (4/4)!"
        );
        assert!(
            clone_view.keywords.contains(&KeywordAbility::Flying)
                && clone_view.keywords.contains(&KeywordAbility::Vigilance),
            "CR 707.2 + 727.2: Clone of mutated permanent must inherit BOTH top (Flying) AND bottom (Vigilance) abilities!"
        );

        // Part B: Spark Double (nonlegendary copy) of Ayula -> NO Legend Rule SBA;
        // then ordinary Clone of Ayula -> Legend Rule SBA fires immediately!
        // Also verify Spark Double's second conditional copy exception on a Legendary Planeswalker
        // (nonlegendary copy + 1 additional loyalty counter, zero Legend Rule SBA).
        let jace_pw = compile_face(
            &v,
            "Jace, Test Walker",
            "Legendary Planeswalker \u{2014} Jace",
            Some("{0}"),
            None,
            Some("4"),
            "+1: Draw a card.",
        );
        let leg_c = CardId(10);
        let spark_c = CardId(11);
        let clone2_c = CardId(12);
        let jace_c = CardId(13);
        let spark_pw_c = CardId(14);
        let mut cards_b = vec![
            SeedCard {
                card: leg_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: legend_bear,
            },
            SeedCard {
                card: spark_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: spark_double.clone(),
            },
            SeedCard {
                card: clone2_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: clone_card,
            },
            SeedCard {
                card: jace_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: jace_pw,
            },
            SeedCard {
                card: spark_pw_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: spark_double,
            },
        ];
        cards_b.extend(filler_library(P0, 100, 5, &plains));
        cards_b.extend(filler_library(P1, 200, 5, &plains));

        let mut gb = make_game(
            98203,
            vec![P0, P1],
            P0,
            cards_b,
            vec![leg_c],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        let leg_oid = find_card(&gb, leg_c);
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&gb, spark_c),
                    payment: None,
                },
            })
            .expect("cast spark double")
            .into_state();
        gb = pass_once(gb);
        gb = pass_once(gb);
        let did_s = gb.pending_decision().expect("Spark Double copy").id();
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did_s,
                    choice: DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                        leg_oid,
                    ))),
                },
            })
            .expect("spark copies legend")
            .into_state();
        gb = resolve_stack(gb);
        // BOTH Ayula (2/2) AND nonlegendary Spark Double (3/3 with +1/+1 counter) stay on battlefield!
        assert_eq!(zone_of(&gb, leg_c), Some(ObjectZone::Battlefield));
        assert_eq!(zone_of(&gb, spark_c), Some(ObjectZone::Battlefield));
        assert_eq!(pt_of(&gb, spark_c), (3.into(), 3.into()));

        // Now cast ordinary Clone copying Ayula -> Legend Rule SBA MUST fire!
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&gb, clone2_c),
                    payment: None,
                },
            })
            .expect("cast ordinary clone")
            .into_state();
        gb = pass_once(gb);
        gb = pass_once(gb);
        let did_c2 = gb.pending_decision().expect("Clone copy legend").id();
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did_c2,
                    choice: DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                        leg_oid,
                    ))),
                },
            })
            .expect("ordinary clone copies legend")
            .into_state();
        let leg_dec = gb
            .pending_decision()
            .expect("CR 704.5j: ordinary Clone of Legendary creature MUST trigger LegendRule SBA!");
        let leg_did = leg_dec.id();
        let conflict_id = match leg_dec.frame() {
            RuleFrame::Checks(CheckDecision::Legend(lr)) => {
                assert_eq!(
                    lr.conflicts().len(),
                    1,
                    "exactly one Legend conflict (Ayula + Clone; nonlegendary Spark Double excluded!)"
                );
                assert_eq!(lr.conflicts()[0].domain().len(), 2);
                lr.conflicts()[0].id()
            }
            other => panic!("expected CheckDecision::LegendRule, got {other:?}"),
        };
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: leg_did,
                    choice: DecisionReply::KeepLegend {
                        conflict: conflict_id,
                        keep: leg_oid,
                    },
                },
            })
            .expect("keep original Ayula")
            .into_state();
        gb = resolve_stack(gb);
        assert_eq!(zone_of(&gb, leg_c), Some(ObjectZone::Battlefield));
        assert_eq!(zone_of(&gb, spark_c), Some(ObjectZone::Battlefield));
        assert_eq!(zone_of(&gb, clone2_c), Some(ObjectZone::Graveyard(P0)));

        // Part C: Cast Legendary Planeswalker Jace (starting loyalty 4) from hand, then cast a
        // second Spark Double copying Jace -> enters nonlegendary with 4 + 1 = 5 loyalty counters
        // and ZERO Legend Rule SBA!
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&gb, jace_c),
                    payment: None,
                },
            })
            .expect("cast Jace planeswalker")
            .into_state();
        gb = resolve_stack(gb);
        let jace_oid = find_card(&gb, jace_c);
        assert_eq!(zone_of(&gb, jace_c), Some(ObjectZone::Battlefield));
        assert_eq!(
            gb.execution()
                .permanent_counter_count(jace_oid, CounterKind::Loyalty),
            4.into(),
            "Jace must enter with 4 starting loyalty counters"
        );

        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&gb, spark_pw_c),
                    payment: None,
                },
            })
            .expect("cast Spark Double for planeswalker")
            .into_state();
        gb = pass_once(gb);
        gb = pass_once(gb);
        let did_spw = gb
            .pending_decision()
            .expect("Spark Double planeswalker copy")
            .id();
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did_spw,
                    choice: DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                        jace_oid,
                    ))),
                },
            })
            .expect("Spark Double copies Jace")
            .into_state();
        gb = resolve_stack(gb);
        assert_eq!(zone_of(&gb, jace_c), Some(ObjectZone::Battlefield));
        assert_eq!(
            zone_of(&gb, spark_pw_c),
            Some(ObjectZone::Battlefield),
            "Spark Double copying Legendary Planeswalker must NOT trigger Legend Rule SBA!"
        );
        assert_eq!(
            gb.execution()
                .permanent_counter_count(find_card(&gb, spark_pw_c), CounterKind::Loyalty),
            5.into(),
            "Spark Double copying a planeswalker must enter with base 4 + 1 = 5 loyalty counters!"
        );
    });
}

#[test]
fn cluster2_animate_dead_with_rest_in_peace_and_humility_opalescence() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let animate_dead = compile_face(
            &v,
            "Animate Dead",
            "Enchantment \u{2014} Aura",
            Some("{0}"),
            None,
            None,
            "Enchant creature card in a graveyard\nWhen Animate Dead enters, if it's on the battlefield, it loses \"enchant creature card in a graveyard\" and gains \"enchant creature put onto the battlefield with Animate Dead.\" Return enchanted creature card to the battlefield under your control and attach Animate Dead to it. When Animate Dead leaves the battlefield, that creature's controller sacrifices it.\nEnchanted creature gets -1/-0.",
        );
        let rest_in_peace = compile_face(
            &v,
            "Rest in Peace",
            "Enchantment",
            Some("{1}{W}"),
            None,
            None,
            "When Rest in Peace enters, exile all graveyards.\nIf a card or token would be put into a graveyard from anywhere, exile it instead.",
        );
        let humility = compile_face(
            &v,
            "Humility",
            "Enchantment",
            Some("{2}{W}{W}"),
            None,
            None,
            "All creatures lose all abilities and have base power and toughness 1/1.",
        );
        let opalescence = compile_face(
            &v,
            "Opalescence",
            "Enchantment",
            Some("{2}{W}{W}"),
            None,
            None,
            "Each other non-Aura enchantment is a creature in addition to its other types and has base power and toughness each equal to its mana value.",
        );
        let disenchant = compile_face(
            &v,
            "Zero Disenchant",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Destroy target enchantment.",
        );
        let doom_blade = compile_face(
            &v,
            "Zero Destroy",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Destroy target creature.",
        );
        let bear = bear_prog(&v);
        let plains = plains_prog(&v);

        // Part A: With Rest in Peace out, destroying a creature exiles it -> Animate Dead has NO legal target!
        let rip_c = CardId(1);
        let bear_c = CardId(2);
        let kill_c = CardId(3);
        let ad_c = CardId(4);
        let mut cards = vec![
            SeedCard {
                card: rip_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: rest_in_peace,
            },
            SeedCard {
                card: bear_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: bear.clone(),
            },
            SeedCard {
                card: kill_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: doom_blade,
            },
            SeedCard {
                card: ad_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: animate_dead.clone(),
            },
        ];
        cards.extend(filler_library(P0, 100, 5, &plains));
        cards.extend(filler_library(P1, 200, 5, &plains));

        let mut g = make_game(
            98204,
            vec![P0, P1],
            P0,
            cards,
            vec![rip_c, bear_c],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, kill_c),
                    target: TargetRef::Object(find_card(&g, bear_c)),
                    payment: spend(&[]),
                },
            })
            .expect("cast destroy")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(zone_of(&g, bear_c), Some(ObjectZone::Exile));
        let err = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, ad_c),
                    target: TargetRef::Object(find_card(&g, bear_c)),
                    payment: spend(&[]),
                },
            })
            .expect_err("exiled creature must NOT be legal target for Animate Dead!");
        assert!(matches!(err, GameError::Effect(EffectError::IllegalTarget)));

        // Part B: Animate Dead reanimates a Bear under Humility + Opalescence!
        // Opalescence says "Each other NON-AURA enchantment", so Animate Dead is NOT a creature,
        // so Humility does NOT strip Animate Dead's abilities:
        // - Reanimated Bear is 1/1 (Humility) + (-1/-0 from Animate Dead) = 0/1!
        // - Destroying Animate Dead STILL fires Animate Dead's LTB trigger -> sacrifices the Bear!
        let bear_gy = CardId(10);
        let ad_b = CardId(11);
        let hum_b = CardId(12);
        let opa_b = CardId(13);
        let dis_b = CardId(14);
        let mut cards_b = vec![
            SeedCard {
                card: bear_gy,
                owner: P0,
                destination: ObjectDestination::Graveyard,
                program: bear,
            },
            SeedCard {
                card: ad_b,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: animate_dead,
            },
            SeedCard {
                card: hum_b,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: humility,
            },
            SeedCard {
                card: opa_b,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: opalescence,
            },
            SeedCard {
                card: dis_b,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: disenchant,
            },
        ];
        cards_b.extend(filler_library(P0, 100, 5, &plains));
        cards_b.extend(filler_library(P1, 200, 5, &plains));

        let mut gb = make_game(
            98205,
            vec![P0, P1],
            P0,
            cards_b,
            vec![hum_b, opa_b],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&gb, ad_b),
                    target: TargetRef::Object(find_card(&gb, bear_gy)),
                    payment: spend(&[]),
                },
            })
            .expect("cast animate dead")
            .into_state();
        gb = resolve_stack(gb);
        assert_eq!(zone_of(&gb, bear_gy), Some(ObjectZone::Battlefield));
        assert_eq!(zone_of(&gb, ad_b), Some(ObjectZone::Battlefield));
        let eval_b = gb.execution().evaluated_characteristics().expect("eval");
        assert!(
            !eval_b.get(find_card(&gb, ad_b)).unwrap().is_creature(),
            "Opalescence excludes Auras so Animate Dead must NOT be a creature!"
        );
        assert_eq!(
            pt_of(&gb, bear_gy),
            (0.into(), 1.into()),
            "Humility 1/1 + Animate Dead -1/-0 = 0/1!"
        );

        // Destroy Animate Dead -> LTB trigger sacrifices the reanimated Bear!
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&gb, dis_b),
                    target: TargetRef::Object(find_card(&gb, ad_b)),
                    payment: spend(&[]),
                },
            })
            .expect("destroy animate dead")
            .into_state();
        gb = resolve_stack(gb);
        assert_eq!(zone_of(&gb, ad_b), Some(ObjectZone::Graveyard(P0)));
        assert_eq!(
            zone_of(&gb, bear_gy),
            Some(ObjectZone::Graveyard(P0)),
            "Animate Dead LTB trigger must still fire and sacrifice the reanimated Bear!"
        );
    });
}

#[test]
fn cluster2_clone_under_humility_and_token_copy_sba() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let humility = compile_face(
            &v,
            "Humility",
            "Enchantment",
            Some("{0}"),
            None,
            None,
            "All creatures lose all abilities and have base power and toughness 1/1.",
        );
        let clone_card = compile_face(
            &v,
            "Clone",
            "Creature \u{2014} Shapeshifter",
            Some("{0}"),
            Some(("0", "0")),
            None,
            "You may have Clone enter as a copy of any creature on the battlefield.",
        );
        let token_copy_spell = compile_face(
            &v,
            "Cackling Counterpart",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Create a token that's a copy of target creature you control.",
        );
        let disenchant = compile_face(
            &v,
            "Zero Disenchant",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Destroy target enchantment.",
        );
        let unsummon = compile_face(
            &v,
            "Zero Unsummon",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Return target creature to its owner's hand.",
        );
        let angel = compile_face(
            &v,
            "Serra Angel",
            "Creature \u{2014} Angel",
            Some("{3}{W}{W}"),
            Some(("4", "4")),
            None,
            "Flying, vigilance",
        );
        let plains = plains_prog(&v);

        let angel_c = CardId(1);
        let hum_c = CardId(2);
        let clone_c = CardId(3);
        let clone_under_hum_c = CardId(8);
        let tok_spell_c = CardId(4);
        let dis_c = CardId(5);
        let bounce1_c = CardId(6);
        let bounce2_c = CardId(7);
        let mut cards = vec![
            SeedCard {
                card: angel_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: angel,
            },
            SeedCard {
                card: hum_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: humility,
            },
            SeedCard {
                card: clone_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: clone_card.clone(),
            },
            SeedCard {
                card: clone_under_hum_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: clone_card,
            },
            SeedCard {
                card: tok_spell_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: token_copy_spell,
            },
            SeedCard {
                card: dis_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: disenchant,
            },
            SeedCard {
                card: bounce1_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: unsummon.clone(),
            },
            SeedCard {
                card: bounce2_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: unsummon,
            },
        ];
        cards.extend(filler_library(P0, 100, 5, &plains));
        cards.extend(filler_library(P1, 200, 5, &plains));

        let mut g = make_game(
            98206,
            vec![P0, P1],
            P0,
            cards,
            vec![angel_c],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        let angel_oid = find_card(&g, angel_c);
        assert_eq!(pt_of(&g, angel_c), (4.into(), 4.into()));

        // Cast Clone #1 BEFORE Humility enters -> enters as a copy of Serra Angel (Layer 1).
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, clone_c),
                    payment: None,
                },
            })
            .expect("cast clone before humility")
            .into_state();
        g = pass_once(g);
        g = pass_once(g);
        let did = g.pending_decision().expect("Clone copy decision").id();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                        angel_oid,
                    ))),
                },
            })
            .expect("clone copies angel")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(pt_of(&g, clone_c), (4.into(), 4.into()));

        // Now cast Humility -> both Serra Angel and Clone #1 become 1/1 with no abilities.
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, hum_c),
                    payment: None,
                },
            })
            .expect("cast humility")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(pt_of(&g, angel_c), (1.into(), 1.into()));
        assert_eq!(pt_of(&g, clone_c), (1.into(), 1.into()));

        // Cast Clone #2 WHILE Humility is already out -> CR 614.12 lookahead removes Clone's
        // entry-copy replacement ability, so there is NO copy decision and Clone #2 enters as a
        // blank 1/1 Shapeshifter under Humility.
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, clone_under_hum_c),
                    payment: None,
                },
            })
            .expect("cast clone under humility")
            .into_state();
        g = resolve_stack(g);
        assert!(
            g.pending_decision().is_none(),
            "CR 614.12: Humility suppresses entering Clone's copy replacement decision"
        );
        assert_eq!(
            zone_of(&g, clone_under_hum_c),
            Some(ObjectZone::Battlefield)
        );
        assert_eq!(pt_of(&g, clone_under_hum_c), (1.into(), 1.into()));

        // Create a token copy of Serra Angel while Humility is ALSO out!
        // Spell-created copy tokens still inherit Serra Angel's Layer 1 copiable values.
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, tok_spell_c),
                    target: TargetRef::Object(angel_oid),
                    payment: spend(&[]),
                },
            })
            .expect("cast token copy")
            .into_state();
        g = resolve_stack(g);
        let token_oid = g
            .execution()
            .window()
            .cards()
            .iter()
            .find(|o| o.zone() == ObjectZone::Battlefield && o.card_id().is_none())
            .expect("token copy on battlefield")
            .id();

        // Destroy Humility -> Angel, Clone #1, and Token copy all become 4/4 Flying Vigilance,
        // while Clone #2 (which never copied anything under CR 614.12) reverts to 0/0 and dies to SBA!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, dis_c),
                    target: TargetRef::Object(find_card(&g, hum_c)),
                    payment: spend(&[]),
                },
            })
            .expect("destroy humility")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            zone_of(&g, clone_under_hum_c),
            Some(ObjectZone::Graveyard(P0)),
            "CR 614.12 + 704.5f: Clone that entered under Humility without copying must die as 0/0 once Humility leaves"
        );

        let eval = g.execution().evaluated_characteristics().expect("eval");
        for oid in [find_card(&g, angel_c), find_card(&g, clone_c), token_oid] {
            let view = eval.get(oid).expect("angel/clone/token view");
            let pt = view.power_toughness.as_ref().unwrap();
            assert_eq!(
                (pt.derived.power.clone(), pt.derived.toughness.clone()),
                (4.into(), 4.into())
            );
            assert!(view.keywords.contains(&KeywordAbility::Flying));
            assert!(view.keywords.contains(&KeywordAbility::Vigilance));
        }

        // Bounce Token copy -> CR 704.5d ceases to exist; bounce Clone card -> returns to Hand!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, bounce1_c),
                    target: TargetRef::Object(token_oid),
                    payment: spend(&[]),
                },
            })
            .expect("bounce token copy")
            .into_state();
        g = resolve_stack(g);
        assert!(
            g.execution().window().cards().get(token_oid).is_none(),
            "CR 704.5d: bounced token copy must cease to exist on SBA!"
        );

        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, bounce2_c),
                    target: TargetRef::Object(find_card(&g, clone_c)),
                    payment: spend(&[]),
                },
            })
            .expect("bounce clone card")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(zone_of(&g, clone_c), Some(ObjectZone::Hand(P0)));
    });
}

// ===========================================================================
// CLUSTER 3 — Multi-Replacement & Prohibition Chains (CR 614, 616, 119.8, 121)
// ===========================================================================

#[test]
fn cluster3_rest_in_peace_suppresses_undying_and_dies_triggers() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let rip = compile_face(
            &v,
            "Rest in Peace",
            "Enchantment",
            Some("{1}{W}"),
            None,
            None,
            "When Rest in Peace enters, exile all graveyards.\nIf a card or token would be put into a graveyard from anywhere, exile it instead.",
        );
        let undying_wolf = compile_face(
            &v,
            "Young Wolf",
            "Creature \u{2014} Bear",
            Some("{G}"),
            Some(("1", "1")),
            None,
            "Undying",
        );
        let blood_artist = compile_face(
            &v,
            "Blood Watcher",
            "Enchantment",
            Some("{1}{B}"),
            None,
            None,
            "Whenever a creature dies, each opponent loses 1 life and you gain 1 life.",
        );
        let doom_blade = compile_face(
            &v,
            "Zero Kill",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Destroy target creature.",
        );
        let disenchant = compile_face(
            &v,
            "Zero Disenchant",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Destroy target enchantment.",
        );
        let plains = plains_prog(&v);

        let rip_c = CardId(1);
        let ba_c = CardId(2);
        let wolf1_c = CardId(3);
        let wolf2_c = CardId(4);
        let kill1_c = CardId(5);
        let kill2_c = CardId(6);
        let dis_c = CardId(7);
        let mut cards = vec![
            SeedCard {
                card: rip_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: rip,
            },
            SeedCard {
                card: ba_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: blood_artist,
            },
            SeedCard {
                card: wolf1_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: undying_wolf.clone(),
            },
            SeedCard {
                card: wolf2_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: undying_wolf,
            },
            SeedCard {
                card: kill1_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: doom_blade.clone(),
            },
            SeedCard {
                card: kill2_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: doom_blade,
            },
            SeedCard {
                card: dis_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: disenchant,
            },
        ];
        cards.extend(filler_library(P0, 100, 5, &plains));
        cards.extend(filler_library(P1, 200, 5, &plains));

        let mut g = make_game(
            98301,
            vec![P0, P1],
            P0,
            cards,
            vec![rip_c, ba_c, wolf1_c, wolf2_c],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        // Destroy wolf1 while Rest in Peace is out -> exiled, ZERO Blood Artist drain, ZERO Undying return!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, kill1_c),
                    target: TargetRef::Object(find_card(&g, wolf1_c)),
                    payment: spend(&[]),
                },
            })
            .expect("kill wolf1")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(zone_of(&g, wolf1_c), Some(ObjectZone::Exile));
        assert_eq!(g.execution().life_total(P0).cloned(), Some(20.into()));
        assert_eq!(g.execution().life_total(P1).cloned(), Some(20.into()));

        // Destroy Rest in Peace -> RIP itself is exiled (CR 614.6 self-replacement applies to RIP leaving!),
        // and NOW destroying wolf2 triggers BOTH Blood Artist (20->21 / 20->19) AND Undying (returns as 2/2)!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, dis_c),
                    target: TargetRef::Object(find_card(&g, rip_c)),
                    payment: spend(&[]),
                },
            })
            .expect("destroy RIP")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(zone_of(&g, rip_c), Some(ObjectZone::Exile));

        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, kill2_c),
                    target: TargetRef::Object(find_card(&g, wolf2_c)),
                    payment: spend(&[]),
                },
            })
            .expect("kill wolf2 without RIP")
            .into_state();
        // Both Blood Artist and Undying trigger simultaneously for P0 -> order triggers if prompted!
        for _ in 0..20 {
            if let Some(dec) = g.pending_decision() {
                let did = dec.id();
                let actor = dec.chooser();
                let reply = match dec.frame() {
                    RuleFrame::Triggers(ord) => {
                        DecisionReply::OrderTriggers(ord.instances().to_vec())
                    }
                    other => panic!("unexpected decision after wolf2 dies: {other:?}"),
                };
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor,
                        command: GameCommand::Reply {
                            decision: did,
                            choice: reply,
                        },
                    })
                    .expect("order triggers")
                    .into_state();
                continue;
            }
            if g.execution().window().entries().is_empty() {
                break;
            }
            g = pass_once(g);
        }
        assert_eq!(
            zone_of(&g, wolf2_c),
            Some(ObjectZone::Battlefield),
            "Without RIP, Undying MUST return wolf2 to battlefield!"
        );
        assert_eq!(pt_of(&g, wolf2_c), (2.into(), 2.into()));
        assert_eq!(g.execution().life_total(P0).cloned(), Some(21.into()));
        assert_eq!(g.execution().life_total(P1).cloned(), Some(19.into()));
    });
}

#[test]
fn cluster3_platinum_emperion_prohibits_life_cost_damage_and_lifelink() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let emperion = compile_face(
            &v,
            "Platinum Emperion",
            "Artifact Creature \u{2014} Golem",
            Some("{8}"),
            Some(("8", "8")),
            None,
            "Your life total can't change.",
        );
        let phyrexian_spell = compile_face(
            &v,
            "Gitaxian Ping",
            "Sorcery",
            Some("{U/P}"),
            None,
            None,
            "Draw a card.",
        );
        let bolt = compile_face(
            &v,
            "Zero Bolt",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Zero Bolt deals 3 damage to any target.",
        );
        let salve = compile_face(
            &v,
            "Zero Salve",
            "Instant",
            Some("{0}"),
            None,
            None,
            "You gain 4 life.",
        );
        let sign_in_blood = compile_face(
            &v,
            "Zero Blood",
            "Sorcery",
            Some("{0}"),
            None,
            None,
            "You draw two cards and you lose 2 life.",
        );
        let lifelinker = compile_face(
            &v,
            "Hasty Lifelinker",
            "Creature \u{2014} Vampire",
            Some("{0}"),
            Some(("3", "3")),
            None,
            "Haste, lifelink",
        );
        let murder = compile_face(
            &v,
            "Zero Murder",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Destroy target creature.",
        );
        let plains = plains_prog(&v);

        let emp_c = CardId(1);
        let phyr_c = CardId(2);
        let bolt_c = CardId(3);
        let salve_c = CardId(4);
        let blood_c = CardId(5);
        let life_c = CardId(6);
        let murder_c = CardId(7);
        let mut cards = vec![
            SeedCard {
                card: emp_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: emperion,
            },
            SeedCard {
                card: phyr_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: phyrexian_spell,
            },
            SeedCard {
                card: bolt_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: bolt,
            },
            SeedCard {
                card: salve_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: salve,
            },
            SeedCard {
                card: blood_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: sign_in_blood,
            },
            SeedCard {
                card: life_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: lifelinker,
            },
            SeedCard {
                card: murder_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: murder,
            },
        ];
        cards.extend(filler_library(P0, 100, 6, &plains));
        cards.extend(filler_library(P1, 200, 6, &plains));

        let mut g = make_game(
            98302,
            vec![P0, P1],
            P0,
            cards,
            vec![emp_c, life_c],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );

        // 1) CR 119.8: Paying 2 life for Phyrexian mana {U/P} MUST BE REJECTED with exact
        // EffectError::InvalidCastResource while Platinum Emperion is out!
        let err = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastWithResources {
                    spell: find_card(&g, phyr_c),
                    target: None,
                    payment: CastingPayment {
                        hybrid_choices: vec![HybridSide::Second],
                        mana: Some(spend(&[])),
                        ..CastingPayment::default()
                    },
                },
            })
            .expect_err(
                "CR 119.8: Platinum Emperion MUST forbid paying 2 life for Phyrexian mana!",
            );
        assert!(
            matches!(err, GameError::Effect(EffectError::InvalidCastResource)),
            "expected exact EffectError::InvalidCastResource rejecting Phyrexian life payment, got {err:?}"
        );
        assert_eq!(g.execution().life_total(P0).cloned(), Some(20.into()));

        // 2) Direct damage to P0 -> resolves cleanly, P0's life stays strictly 20!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, bolt_c),
                    target: TargetRef::Player(P0),
                    payment: spend(&[]),
                },
            })
            .expect("cast bolt at P0")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(g.execution().life_total(P0).cloned(), Some(20.into()));

        // 3) Life gain spell for P0 -> resolves cleanly, P0's life stays strictly 20!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, salve_c),
                    payment: None,
                },
            })
            .expect("cast salve")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(g.execution().life_total(P0).cloned(), Some(20.into()));

        // 4) Resolution effect "You draw two cards and you lose 2 life" -> STILL resolves,
        // draws 2 cards, and life stays strictly 20!
        let hand_before = g
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Hand(P0))
            .count();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, blood_c),
                    payment: None,
                },
            })
            .expect("cast draw+lose life")
            .into_state();
        g = resolve_stack(g);
        let hand_after = g
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Hand(P0))
            .count();
        assert_eq!(hand_after, hand_before - 1 + 2);
        assert_eq!(g.execution().life_total(P0).cloned(), Some(20.into()));

        // 5) Lifelink combat damage while Platinum Emperion is out: P0's 3/3 Haste Lifelink deals
        // 3 combat damage to P1 -> P1 drops 20 -> 17 while P0's life stays strictly 20 (NOT 23)!
        g = pass_until_step(g, 1, Step::DeclareAttackers);
        let atk_did = g.pending_decision().expect("declare attackers").id();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: atk_did,
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: find_card(&g, life_c),
                        defender: P1,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .expect("attack with lifelinker")
            .into_state();
        g = pass_until_step(g, 1, Step::DeclareBlockers);
        if let Some(blk) = g.pending_decision() {
            let blk_id = blk.id();
            let blk_actor = blk.chooser();
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: blk_actor,
                    command: GameCommand::Reply {
                        decision: blk_id,
                        choice: DecisionReply::DeclareBlockers(vec![]),
                    },
                })
                .expect("declare no blockers")
                .into_state();
        }
        g = pass_until_step(g, 1, Step::PostcombatMain);
        assert_eq!(
            g.execution().life_total(P1).cloned(),
            Some(17.into()),
            "Lifelink attacker must still deal 3 combat damage to P1 (20 -> 17)"
        );
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(20.into()),
            "CR 119.8 + 702.15: Platinum Emperion must prevent lifelink life gain (stays 20, not 23)!"
        );

        // 6) Positive control WITHOUT Platinum Emperion: destroy Emperion, then the IDENTICAL
        // Phyrexian {U/P} life payment command SUCCEEDS (P0 drops 20 -> 18 and draws 1 card)!
        let emp_oid = find_card(&g, emp_c);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, murder_c),
                    target: TargetRef::Object(emp_oid),
                    payment: spend(&[]),
                },
            })
            .expect("destroy Platinum Emperion")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(zone_of(&g, emp_c), Some(ObjectZone::Graveyard(P0)));

        let lib_before_phyr = g.execution().window().cards().library(P0).len();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastWithResources {
                    spell: find_card(&g, phyr_c),
                    target: None,
                    payment: CastingPayment {
                        hybrid_choices: vec![HybridSide::Second],
                        mana: Some(spend(&[])),
                        ..CastingPayment::default()
                    },
                },
            })
            .expect("Positive control: without Platinum Emperion, Phyrexian 2-life payment MUST SUCCEED!")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().life_total(P0).cloned(),
            Some(18.into()),
            "Positive control: paying Phyrexian {{U/P}} with life must reduce P0 life 20 -> 18"
        );
        assert_eq!(
            g.execution().window().cards().library(P0).len(),
            lib_before_phyr - 1,
            "Positive control: Gitaxian Ping must resolve and draw 1 card"
        );
    });
}

#[test]
fn cluster3_narset_draw_prohibition_vs_multi_draw_and_replacement() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let narset = compile_face(
            &v,
            "Narset, Parter of Veils",
            "Legendary Planeswalker \u{2014} Narset",
            Some("{0}"),
            None,
            Some("5"),
            "Each opponent can't draw more than one card each turn.",
        );
        let thought_reflection = compile_face(
            &v,
            "Thought Reflection",
            "Enchantment",
            Some("{4}{U}{U}{U}"),
            None,
            None,
            "If you would draw a card, draw two cards instead.",
        );
        let draw3 = compile_face(
            &v,
            "Zero Recall",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Draw three cards.",
        );
        let draw1 = compile_face(
            &v,
            "Zero Cantrip",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Draw a card.",
        );
        let alms_collector = compile_face(
            &v,
            "Alms Collector",
            "Creature \u{2014} Cat Cleric",
            Some("{3}{W}"),
            Some(("3", "4")),
            None,
            "If an opponent would draw two or more cards, instead you and that player each draw a card.",
        );
        let abundance = compile_face(
            &v,
            "Abundance",
            "Enchantment",
            Some("{2}{G}{G}"),
            None,
            None,
            "If you would draw a card, you may instead choose land or nonland and reveal cards from the top of your library until you reveal a card of the chosen kind. Put that card into your hand and put all other cards revealed this way on the bottom of your library in any order.",
        );
        let spirit_of_the_labyrinth = compile_face(
            &v,
            "Spirit of the Labyrinth",
            "Enchantment Creature \u{2014} Spirit",
            Some("{1}{W}"),
            Some(("3", "1")),
            None,
            "Each player can't draw more than one card each turn.",
        );
        let plains = plains_prog(&v);

        // Part A: Positive uncapped control — WITHOUT Narset, Thought Reflection doubles Draw 3
        // into EXACTLY 6 cards drawn!
        let ctrl_refl = CardId(50);
        let ctrl_draw = CardId(51);
        let mut ctrl_cards = vec![
            SeedCard {
                card: ctrl_refl,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: thought_reflection.clone(),
            },
            SeedCard {
                card: ctrl_draw,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw3.clone(),
            },
        ];
        ctrl_cards.extend(filler_library(P0, 100, 10, &plains));
        ctrl_cards.extend(filler_library(P1, 200, 10, &plains));
        let mut g_ctrl = make_game(
            983030,
            vec![P0, P1],
            P0,
            ctrl_cards,
            vec![ctrl_refl],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        g_ctrl = pass_once(g_ctrl);
        let ctrl_lib_before = g_ctrl.execution().window().cards().library(P1).len();
        g_ctrl = g_ctrl
            .advance(GameInput {
                basis: g_ctrl.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_ctrl, ctrl_draw),
                    payment: None,
                },
            })
            .expect("uncapped P1 casts draw 3")
            .into_state();
        g_ctrl = resolve_stack(g_ctrl);
        assert_eq!(
            g_ctrl.execution().window().cards().library(P1).len(),
            ctrl_lib_before - 6,
            "Control: WITHOUT Narset, Thought Reflection must double Draw 3 into EXACTLY 6 cards drawn!"
        );

        // Part B: Narset + Thought Reflection (P0 draws 3; P1 capped at exact 1 then 0).
        let narset_c = CardId(1);
        let refl_c = CardId(2);
        let p0_draw_c = CardId(3);
        let p1_draw1_c = CardId(4);
        let p1_draw2_c = CardId(5);
        let mut cards = vec![
            SeedCard {
                card: narset_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: narset.clone(),
            },
            SeedCard {
                card: refl_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: thought_reflection.clone(),
            },
            SeedCard {
                card: p0_draw_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: draw3.clone(),
            },
            SeedCard {
                card: p1_draw1_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw3.clone(),
            },
            SeedCard {
                card: p1_draw2_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw3.clone(),
            },
        ];
        cards.extend(filler_library(P0, 100, 10, &plains));
        cards.extend(filler_library(P1, 200, 10, &plains));

        let mut g = make_game(
            98303,
            vec![P0, P1],
            P0,
            cards,
            vec![refl_c],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        // Cast Narset from hand so she enters with 5 loyalty counters via real ETB replacement!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, narset_c),
                    payment: None,
                },
            })
            .expect("cast Narset")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(zone_of(&g, narset_c), Some(ObjectZone::Battlefield));
        assert_eq!(
            g.execution()
                .permanent_counter_count(find_card(&g, narset_c), CounterKind::Loyalty),
            5.into()
        );

        // 1) Narset's controller (P0) casts Draw 3 -> draws ALL 3 cards!
        let p0_lib_before = g.execution().window().cards().library(P0).len();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, p0_draw_c),
                    payment: None,
                },
            })
            .expect("P0 casts draw 3")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().window().cards().library(P0).len(),
            p0_lib_before - 3,
            "Narset must NOT restrict her own controller's draws!"
        );

        // 2) Pass priority to P1 (who has drawn 0 cards so far this turn AND controls Thought Reflection!).
        // P1 casts Draw 3 -> Thought Reflection doubles each attempted draw, but CR 101.2 ("can't" beats
        // "can") + CR 121.2 (each draw is atomic) means Narset caps P1 at EXACTLY 1 card drawn!
        g = pass_once(g);
        let p1_lib_before = g.execution().window().cards().library(P1).len();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, p1_draw1_c),
                    payment: None,
                },
            })
            .expect("P1 casts first draw 3")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().window().cards().library(P1).len(),
            p1_lib_before - 1,
            "CR 101.2 + 121.2: Narset + Thought Reflection must cap opponent P1 at EXACTLY 1 card drawn!"
        );

        // 3) P1 casts a SECOND Draw 3 in the same turn -> draws 0 cards!
        g = pass_once(g);
        let p1_lib_mid = g.execution().window().cards().library(P1).len();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, p1_draw2_c),
                    payment: None,
                },
            })
            .expect("P1 casts second draw 3")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(
            g.execution().window().cards().library(P1).len(),
            p1_lib_mid,
            "CR 101.2: Narset must prohibit all subsequent draws by opponent P1 this turn (0 drawn)!"
        );

        // Part C: CR 121.2a-b / CR 616.1g — Alms Collector + Narset when opponent P1 is ALREADY
        // capped at 1 draw this turn! P1 casts Draw 3 -> Alms Collector still splits the multi-draw
        // so P0 draws EXACTLY 1 card while P1's own 1-card sub-draw is prohibited (0 drawn)!
        let alms_narset = CardId(60);
        let alms_c = CardId(61);
        let alms_d1 = CardId(62);
        let alms_d3 = CardId(63);
        let mut alms_cards = vec![
            SeedCard {
                card: alms_narset,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: narset.clone(),
            },
            SeedCard {
                card: alms_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: alms_collector.clone(),
            },
            SeedCard {
                card: alms_d1,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw1.clone(),
            },
            SeedCard {
                card: alms_d3,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw3.clone(),
            },
        ];
        alms_cards.extend(filler_library(P0, 100, 10, &plains));
        alms_cards.extend(filler_library(P1, 200, 10, &plains));
        let mut g_alms = make_game(
            983031,
            vec![P0, P1],
            P0,
            alms_cards,
            vec![alms_c],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        g_alms = g_alms
            .advance(GameInput {
                basis: g_alms.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_alms, alms_narset),
                    payment: None,
                },
            })
            .expect("cast Narset in Alms case")
            .into_state();
        g_alms = resolve_stack(g_alms);
        g_alms = pass_once(g_alms);
        // P1 draws their 1 allowed card this turn.
        g_alms = g_alms
            .advance(GameInput {
                basis: g_alms.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_alms, alms_d1),
                    payment: None,
                },
            })
            .expect("P1 casts first single draw")
            .into_state();
        g_alms = resolve_stack(g_alms);
        g_alms = pass_once(g_alms);
        let p0_lib_pre_alms = g_alms.execution().window().cards().library(P0).len();
        let p1_lib_pre_alms = g_alms.execution().window().cards().library(P1).len();
        // Now P1 (already capped by Narset!) casts Draw 3 while P0 controls Alms Collector.
        g_alms = g_alms
            .advance(GameInput {
                basis: g_alms.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_alms, alms_d3),
                    payment: None,
                },
            })
            .expect("capped P1 casts draw 3 into Alms Collector")
            .into_state();
        g_alms = resolve_stack(g_alms);
        assert_eq!(
            g_alms.execution().window().cards().library(P1).len(),
            p1_lib_pre_alms,
            "CR 121.2a-b + Narset: capped P1 must draw 0 cards from the Alms Collector split!"
        );
        assert_eq!(
            g_alms.execution().window().cards().library(P0).len(),
            p0_lib_pre_alms - 1,
            "CR 121.2a-b / 616.1g: Alms Collector must STILL let P0 draw 1 card even when P1 is capped by Narset!"
        );

        // Part D: CR 614.17c — Already-capped P1 with Abundance casting Draw 3 MUST NOT prompt
        // Abundance (since the draw is prohibited, no draw replacement may apply) and draws 0!
        let ab_narset = CardId(70);
        let ab_c = CardId(71);
        let ab_d1 = CardId(72);
        let ab_d3 = CardId(73);
        let mut ab_cards = vec![
            SeedCard {
                card: ab_narset,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: narset.clone(),
            },
            SeedCard {
                card: ab_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: abundance.clone(),
            },
            SeedCard {
                card: ab_d1,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw1.clone(),
            },
            SeedCard {
                card: ab_d3,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw3.clone(),
            },
        ];
        ab_cards.extend(filler_library(P0, 100, 10, &plains));
        ab_cards.extend(filler_library(P1, 200, 10, &plains));
        let mut g_ab = make_game(
            983032,
            vec![P0, P1],
            P0,
            ab_cards,
            vec![ab_c],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        g_ab = g_ab
            .advance(GameInput {
                basis: g_ab.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_ab, ab_narset),
                    payment: None,
                },
            })
            .expect("cast Narset in Abundance case")
            .into_state();
        g_ab = resolve_stack(g_ab);
        g_ab = pass_once(g_ab);
        // P1 casts Draw 1 -> Abundance prompts (not yet capped!) -> P1 declines Abundance so P1
        // actually draws 1 card and becomes capped by Narset.
        g_ab = g_ab
            .advance(GameInput {
                basis: g_ab.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_ab, ab_d1),
                    payment: None,
                },
            })
            .expect("P1 casts first draw with Abundance")
            .into_state();
        g_ab = pass_once(g_ab);
        g_ab = pass_once(g_ab);
        let ab_did = g_ab
            .pending_decision()
            .expect("uncapped P1 must get Abundance draw-replacement prompt on first draw")
            .id();
        g_ab = g_ab
            .advance(GameInput {
                basis: g_ab.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: ab_did,
                    choice: DecisionReply::DrawReplacement(DrawReplacementChoice::Draw),
                },
            })
            .expect("P1 declines Abundance on first draw so P1 draws 1 card")
            .into_state();
        g_ab = resolve_stack(g_ab);
        g_ab = pass_once(g_ab);
        let p1_lib_pre_ab3 = g_ab.execution().window().cards().library(P1).len();
        // Now P1 is ALREADY capped at 1 draw this turn -> casts Draw 3 -> resolve_stack asserts
        // ZERO pending decisions (no Abundance prompt!) and library unchanged!
        g_ab = g_ab
            .advance(GameInput {
                basis: g_ab.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_ab, ab_d3),
                    payment: None,
                },
            })
            .expect("capped P1 casts draw 3 with Abundance")
            .into_state();
        g_ab = resolve_stack(g_ab);
        assert_eq!(
            g_ab.execution().window().cards().library(P1).len(),
            p1_lib_pre_ab3,
            "CR 614.17c: already-capped P1 with Abundance must draw 0 cards and get NO Abundance prompt!"
        );

        // Part E: 4p FFA CR 801 RoI = 1 Spirit of the Labyrinth (PlayersAtMostOne):
        // Out-of-range P2's Spirit MUST NOT cap P0 (P0 draws all 3); in-range P1's Spirit MUST cap
        // P0 at exact 1!
        let sp_out = CardId(80);
        let sp_draw_out = CardId(81);
        let mut roi_out_cards = vec![
            SeedCard {
                card: sp_out,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: spirit_of_the_labyrinth.clone(),
            },
            SeedCard {
                card: sp_draw_out,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: draw3.clone(),
            },
        ];
        for (idx, s) in [P0, P1, P2, P3].into_iter().enumerate() {
            roi_out_cards.extend(filler_library(s, 100 + idx as u64 * 20, 10, &plains));
        }
        let mut g_roi_out = make_game(
            983033,
            vec![P0, P1, P2, P3],
            P0,
            roi_out_cards,
            vec![sp_out],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            Some(1),
            Step::PrecombatMain,
            &v,
        );
        let p0_lib_out = g_roi_out.execution().window().cards().library(P0).len();
        g_roi_out = g_roi_out
            .advance(GameInput {
                basis: g_roi_out.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_roi_out, sp_draw_out),
                    payment: None,
                },
            })
            .expect("P0 casts draw 3 with out-of-range Spirit")
            .into_state();
        g_roi_out = resolve_stack(g_roi_out);
        assert_eq!(
            g_roi_out.execution().window().cards().library(P0).len(),
            p0_lib_out - 3,
            "CR 801 RoI=1: out-of-range P2's Spirit of the Labyrinth must NOT restrict P0's Draw 3!"
        );

        let sp_in = CardId(82);
        let sp_draw_in = CardId(83);
        let mut roi_in_cards = vec![
            SeedCard {
                card: sp_in,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: spirit_of_the_labyrinth,
            },
            SeedCard {
                card: sp_draw_in,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: draw3.clone(),
            },
        ];
        for (idx, s) in [P0, P1, P2, P3].into_iter().enumerate() {
            roi_in_cards.extend(filler_library(s, 100 + idx as u64 * 20, 10, &plains));
        }
        let mut g_roi_in = make_game(
            983034,
            vec![P0, P1, P2, P3],
            P0,
            roi_in_cards,
            vec![sp_in],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            Some(1),
            Step::PrecombatMain,
            &v,
        );
        let p0_lib_in = g_roi_in.execution().window().cards().library(P0).len();
        g_roi_in = g_roi_in
            .advance(GameInput {
                basis: g_roi_in.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_roi_in, sp_draw_in),
                    payment: None,
                },
            })
            .expect("P0 casts draw 3 with in-range Spirit")
            .into_state();
        g_roi_in = resolve_stack(g_roi_in);
        assert_eq!(
            g_roi_in.execution().window().cards().library(P0).len(),
            p0_lib_in - 1,
            "CR 801 RoI=1: in-range P1's Spirit of the Labyrinth MUST cap P0 at EXACTLY 1 card drawn!"
        );

        // Part F: CR 121.2a + CR 616.1g — Alms Collector MUST replace the multi-card draw
        // instruction BEFORE individual draw replacements (Thought Reflection) become eligible!
        // P0 controls Alms Collector. P1 controls Thought Reflection and casts Draw 3 ->
        // ZERO OrderSources prompt (`resolve_stack` panics on any prompt!), P0 draws 1, P1 draws 2!
        let f_alms = CardId(90);
        let f_refl = CardId(91);
        let f_draw3 = CardId(92);
        let mut f_cards = vec![
            SeedCard {
                card: f_alms,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: alms_collector.clone(),
            },
            SeedCard {
                card: f_refl,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: thought_reflection.clone(),
            },
            SeedCard {
                card: f_draw3,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw3.clone(),
            },
        ];
        f_cards.extend(filler_library(P0, 100, 10, &plains));
        f_cards.extend(filler_library(P1, 200, 10, &plains));
        let mut g_f = make_game(
            983035,
            vec![P0, P1],
            P0,
            f_cards,
            vec![f_alms, f_refl],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        g_f = pass_once(g_f);
        let f_p0_before = g_f.execution().window().cards().library(P0).len();
        let f_p1_before = g_f.execution().window().cards().library(P1).len();
        g_f = g_f
            .advance(GameInput {
                basis: g_f.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_f, f_draw3),
                    payment: None,
                },
            })
            .expect("P1 casts Draw 3 with Thought Reflection vs P0's Alms Collector")
            .into_state();
        g_f = resolve_stack(g_f);
        assert_eq!(
            g_f.execution().window().cards().library(P0).len(),
            f_p0_before - 1,
            "CR 121.2a + 616.1g: Alms Collector must replace Draw 3 first so P0 draws 1 (no OrderSources prompt)!"
        );
        assert_eq!(
            g_f.execution().window().cards().library(P1).len(),
            f_p1_before - 2,
            "CR 121.2a + 616.1g: P1's Thought Reflection must then double P1's resulting 1-card draw into 2!"
        );

        // Part G: CR 801.13a — 4p FFA, RoI = 1 (`P0 -- P1 -- P2 -- P3 -- P0`).
        // P0 controls Narset + Alms Collector. P2 (OUT OF RANGE of P0, IN RANGE of P1) casts
        // "Target player draws three cards." targeting P1.
        // Because P0 is outside P2's range of influence, CR 801.13a requires P0's resulting draw
        // instruction to do NOTHING (0 cards drawn by P0), both when P1 is capped (0 drawn) and
        // when P1 is uncapped (1 drawn)!
        let target_draw3 = compile_face(
            &v,
            "Zero Ancestral",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Target player draws three cards.",
        );
        // G1: P1 has already drawn 1 card this turn (capped by Narset).
        let g1_narset = CardId(93);
        let g1_alms = CardId(94);
        let g1_p1_d1 = CardId(95);
        let g1_p2_td3 = CardId(96);
        let mut g1_cards = vec![
            SeedCard {
                card: g1_narset,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: narset.clone(),
            },
            SeedCard {
                card: g1_alms,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: alms_collector.clone(),
            },
            SeedCard {
                card: g1_p1_d1,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw1.clone(),
            },
            SeedCard {
                card: g1_p2_td3,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: target_draw3.clone(),
            },
        ];
        for (idx, s) in [P0, P1, P2, P3].into_iter().enumerate() {
            g1_cards.extend(filler_library(s, 100 + idx as u64 * 20, 10, &plains));
        }
        let mut g_g1 = make_game(
            983036,
            vec![P0, P1, P2, P3],
            P0,
            g1_cards,
            vec![g1_alms],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            Some(1),
            Step::PrecombatMain,
            &v,
        );
        g_g1 = g_g1
            .advance(GameInput {
                basis: g_g1.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_g1, g1_narset),
                    payment: None,
                },
            })
            .expect("P0 casts Narset in G1")
            .into_state();
        g_g1 = resolve_stack(g_g1);
        g_g1 = pass_once(g_g1);
        g_g1 = g_g1
            .advance(GameInput {
                basis: g_g1.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_g1, g1_p1_d1),
                    payment: None,
                },
            })
            .expect("P1 draws 1st card in G1")
            .into_state();
        g_g1 = resolve_stack(g_g1);
        // Pass P0 -> P1 -> P2; P2 casts targeted Draw 3 on P1!
        g_g1 = pass_once(g_g1);
        g_g1 = pass_once(g_g1);
        let g1_p0_before = g_g1.execution().window().cards().library(P0).len();
        let g1_p1_before = g_g1.execution().window().cards().library(P1).len();
        g_g1 = g_g1
            .advance(GameInput {
                basis: g_g1.basis().clone(),
                actor: P2,
                command: GameCommand::CastPaid {
                    spell: find_card(&g_g1, g1_p2_td3),
                    target: TargetRef::Player(P1),
                    payment: spend(&[]),
                },
            })
            .expect("P2 casts targeted Draw 3 on P1 in G1")
            .into_state();
        g_g1 = resolve_stack(g_g1);
        assert_eq!(
            g_g1.execution().window().cards().library(P0).len(),
            g1_p0_before,
            "CR 801.13a: P0 is OUTSIDE P2's RoI=1, so P0's Alms Collector split MUST grant P0 0 cards!"
        );
        assert_eq!(
            g_g1.execution().window().cards().library(P1).len(),
            g1_p1_before,
            "CR 801.13a + Narset: capped P1 must also draw 0 cards!"
        );

        // G2: Uncapped variant (no Narset): P2 casts targeted Draw 3 on P1 -> P0's Alms Collector
        // replaces it with "P0 and P1 each draw a card", CR 801.13a drops P0's draw (0 drawn),
        // while in-range P1 draws EXACTLY 1 card!
        let g2_alms = CardId(97);
        let g2_p2_td3 = CardId(98);
        let mut g2_cards = vec![
            SeedCard {
                card: g2_alms,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: alms_collector.clone(),
            },
            SeedCard {
                card: g2_p2_td3,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: target_draw3,
            },
        ];
        for (idx, s) in [P0, P1, P2, P3].into_iter().enumerate() {
            g2_cards.extend(filler_library(s, 100 + idx as u64 * 20, 10, &plains));
        }
        let mut g_g2 = make_game(
            983037,
            vec![P0, P1, P2, P3],
            P0,
            g2_cards,
            vec![g2_alms],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            Some(1),
            Step::PrecombatMain,
            &v,
        );
        g_g2 = pass_once(g_g2);
        g_g2 = pass_once(g_g2);
        let g2_p0_before = g_g2.execution().window().cards().library(P0).len();
        let g2_p1_before = g_g2.execution().window().cards().library(P1).len();
        g_g2 = g_g2
            .advance(GameInput {
                basis: g_g2.basis().clone(),
                actor: P2,
                command: GameCommand::CastPaid {
                    spell: find_card(&g_g2, g2_p2_td3),
                    target: TargetRef::Player(P1),
                    payment: spend(&[]),
                },
            })
            .expect("P2 casts targeted Draw 3 on uncapped P1 in G2")
            .into_state();
        g_g2 = resolve_stack(g_g2);
        assert_eq!(
            g_g2.execution().window().cards().library(P0).len(),
            g2_p0_before,
            "CR 801.13a (uncapped): P0 is outside P2's RoI=1 so P0 must still draw 0 cards!"
        );
        assert_eq!(
            g_g2.execution().window().cards().library(P1).len(),
            g2_p1_before - 1,
            "CR 801.13a (uncapped): P0's Alms Collector still replaced P1's 3-draw with 1, so P1 draws 1!"
        );

        // Part H: CR 614.5 + CR 616.2 — Distinct Alms Collectors are tracked individually!
        // P0 controls Narset, Alms Collector #1, and Thought Reflection.
        // P1 controls Alms Collector #2, has already drawn 1 card, and casts Draw 3.
        // Chain: P0's Collector splits (P1, 3) -> (P0, 1) + (P1, 1); P0's Thought Reflection
        // doubles (P0, 1) -> (P0, 2); P1's DISTINCT Collector splits (P0, 2) -> (P0, 1) + (P1, 1);
        // P0's Thought Reflection does NOT re-apply (CR 614.5), and Narset blocks both P1 draws!
        // Result: P0 draws EXACTLY 1, P1 draws 0!
        let h_narset = CardId(101);
        let h_alms0 = CardId(102);
        let h_refl0 = CardId(103);
        let h_alms1 = CardId(104);
        let h_p1_d1 = CardId(105);
        let h_p1_d3 = CardId(106);
        let mut h_cards = vec![
            SeedCard {
                card: h_narset,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: narset,
            },
            SeedCard {
                card: h_alms0,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: alms_collector.clone(),
            },
            SeedCard {
                card: h_refl0,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: thought_reflection.clone(),
            },
            SeedCard {
                card: h_alms1,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: alms_collector.clone(),
            },
            SeedCard {
                card: h_p1_d1,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw1.clone(),
            },
            SeedCard {
                card: h_p1_d3,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw3.clone(),
            },
        ];
        h_cards.extend(filler_library(P0, 200, 10, &plains));
        h_cards.extend(filler_library(P1, 300, 10, &plains));
        let mut g_h = make_game(
            983038,
            vec![P0, P1],
            P0,
            h_cards,
            vec![h_alms0, h_refl0, h_alms1],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        g_h = g_h
            .advance(GameInput {
                basis: g_h.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_h, h_narset),
                    payment: None,
                },
            })
            .expect("P0 casts Narset in Part H")
            .into_state();
        g_h = resolve_stack(g_h);
        g_h = pass_once(g_h);
        // P1 draws their 1 allowed card.
        g_h = g_h
            .advance(GameInput {
                basis: g_h.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_h, h_p1_d1),
                    payment: None,
                },
            })
            .expect("P1 draws 1st card in Part H")
            .into_state();
        g_h = resolve_stack(g_h);
        g_h = pass_once(g_h);
        let h_p0_before = g_h.execution().window().cards().library(P0).len();
        let h_p1_before = g_h.execution().window().cards().library(P1).len();
        g_h = g_h
            .advance(GameInput {
                basis: g_h.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_h, h_p1_d3),
                    payment: None,
                },
            })
            .expect("capped P1 casts Draw 3 into opposing Alms Collectors + Thought Reflection")
            .into_state();
        g_h = resolve_stack(g_h);
        assert_eq!(
            g_h.execution().window().cards().library(P0).len(),
            h_p0_before - 1,
            "CR 614.5 + 616.2: P1's distinct Alms Collector must split P0's Thought-Reflection-doubled draw back down to 1!"
        );
        assert_eq!(
            g_h.execution().window().cards().library(P1).len(),
            h_p1_before,
            "CR 614.5 + Narset: capped P1 must still draw 0 cards from the second Alms Collector split!"
        );

        // Part I: Miracle + Alms Collector + Thought Reflection — answering Miracle MUST NOT
        // reapply Thought Reflection (draws EXACTLY 2, not 3)!
        let miracle_spell = compile_face(
            &v,
            "Miracle Blessing",
            "Sorcery",
            Some("{4}{W}"),
            None,
            None,
            "You gain 4 life.\nMiracle {W}",
        );
        let i_alms = CardId(110);
        let i_refl = CardId(111);
        let i_draw3 = CardId(112);
        let i_miracle = CardId(113);
        let mut i_cards = vec![
            SeedCard {
                card: i_alms,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: alms_collector.clone(),
            },
            SeedCard {
                card: i_refl,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: thought_reflection.clone(),
            },
            SeedCard {
                card: i_draw3,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw3.clone(),
            },
        ];
        i_cards.extend(filler_library(P0, 200, 10, &plains));
        i_cards.extend(filler_library(P1, 300, 9, &plains));
        // Push Miracle card LAST with LibraryTop so it is the very top card of P1's library!
        i_cards.push(SeedCard {
            card: i_miracle,
            owner: P1,
            destination: ObjectDestination::LibraryTop,
            program: miracle_spell,
        });
        let mut g_i = make_game(
            983039,
            vec![P0, P1],
            P0,
            i_cards,
            vec![i_alms, i_refl],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        g_i = pass_once(g_i);
        let i_p0_before = g_i.execution().window().cards().library(P0).len();
        let i_p1_before = g_i.execution().window().cards().library(P1).len();
        g_i = g_i
            .advance(GameInput {
                basis: g_i.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_i, i_draw3),
                    payment: None,
                },
            })
            .expect("P1 casts Draw 3 with Miracle on top")
            .into_state();
        g_i = pass_once(g_i);
        g_i = pass_once(g_i);
        let mir_dec = g_i
            .pending_decision()
            .expect("P1 must get Miracle prompt on first drawn card");
        let mir_did = mir_dec.id();
        assert!(
            matches!(
                mir_dec.frame(),
                RuleFrame::DrawReplacement(f) if matches!(f.domain, DrawReplacementDomain::Miracle { .. })
            ),
            "expected Miracle draw replacement prompt, got {:?}",
            mir_dec.frame()
        );
        g_i = g_i
            .advance(GameInput {
                basis: g_i.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: mir_did,
                    choice: DecisionReply::DrawReplacement(DrawReplacementChoice::Miracle(false)),
                },
            })
            .expect("P1 declines Miracle reveal")
            .into_state();
        g_i = resolve_stack(g_i);
        assert_eq!(
            g_i.execution().window().cards().library(P0).len(),
            i_p0_before - 1,
            "Miracle + Alms Collector: P0 must draw 1 card"
        );
        assert_eq!(
            g_i.execution().window().cards().library(P1).len(),
            i_p1_before - 2,
            "Miracle + Thought Reflection + Alms Collector: resuming Miracle MUST NOT reapply Thought Reflection (2 drawn, NOT 3)!"
        );

        // Part J: CR 616.2 — One-shot inline draw replacement ("The next time you would draw a
        // card this turn, instead draw two cards.") makes opposing Alms Collector applicable!
        let next_draw2 = compile_face(
            &v,
            "Next Double",
            "Instant",
            Some("{0}"),
            None,
            None,
            "The next time you would draw a card this turn, instead draw two cards.",
        );
        let j_alms = CardId(120);
        let j_next = CardId(121);
        let j_draw1 = CardId(122);
        let mut j_cards = vec![
            SeedCard {
                card: j_alms,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: alms_collector.clone(),
            },
            SeedCard {
                card: j_next,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: next_draw2.clone(),
            },
            SeedCard {
                card: j_draw1,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw1.clone(),
            },
        ];
        j_cards.extend(filler_library(P0, 200, 10, &plains));
        j_cards.extend(filler_library(P1, 300, 10, &plains));
        let mut g_j = make_game(
            983040,
            vec![P0, P1],
            P0,
            j_cards,
            vec![j_alms],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        g_j = pass_once(g_j);
        g_j = g_j
            .advance(GameInput {
                basis: g_j.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_j, j_next),
                    payment: None,
                },
            })
            .expect("P1 casts one-shot next-draw-two replacement")
            .into_state();
        g_j = resolve_stack(g_j);
        g_j = pass_once(g_j);
        let j_p0_before = g_j.execution().window().cards().library(P0).len();
        let j_p1_before = g_j.execution().window().cards().library(P1).len();
        g_j = g_j
            .advance(GameInput {
                basis: g_j.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_j, j_draw1),
                    payment: None,
                },
            })
            .expect("P1 casts Draw 1 under one-shot replacement")
            .into_state();
        g_j = resolve_stack(g_j);
        assert_eq!(
            g_j.execution().window().cards().library(P0).len(),
            j_p0_before - 1,
            "CR 616.2: one-shot draw-2 replacement must make opposing Alms Collector applicable so P0 draws 1!"
        );
        assert_eq!(
            g_j.execution().window().cards().library(P1).len(),
            j_p1_before - 1,
            "CR 616.2: Alms Collector must reduce P1's replaced draw-2 to 1!"
        );

        // Part K: Nonactive Alms Collector recipient during opponent's Draw step MUST NOT inherit
        // the active player's first-draw-of-draw-step exemption!
        // Active P1 controls Thought Reflection (doubles draw-step draw 1 -> 2).
        // Nonactive P0 controls Alms Collector + Teferi's Ageless Insight -> P0 draws 2, P1 draws 1!
        let teferis_insight = compile_face(
            &v,
            "Teferi's Ageless Insight",
            "Legendary Enchantment",
            Some("{2}{U}{U}"),
            None,
            None,
            "You have no maximum hand size.\nIf you would draw a card except the first one you draw in each of your draw steps, draw two cards instead.",
        );
        let k_alms = CardId(130);
        let k_insight = CardId(131);
        let k_refl = CardId(132);
        let mut k_cards = vec![
            SeedCard {
                card: k_alms,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: alms_collector.clone(),
            },
            SeedCard {
                card: k_insight,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: teferis_insight,
            },
            SeedCard {
                card: k_refl,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: thought_reflection.clone(),
            },
        ];
        k_cards.extend(filler_library(P0, 200, 10, &plains));
        k_cards.extend(filler_library(P1, 300, 10, &plains));
        let mut g_k = make_game(
            983041,
            vec![P0, P1],
            P0,
            k_cards,
            vec![k_alms, k_insight, k_refl],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        let k_p0_before = g_k.execution().window().cards().library(P0).len();
        let k_p1_before = g_k.execution().window().cards().library(P1).len();
        // Advance from Turn 1 (P0) into Turn 2's Draw step (active = P1, where P1's turn-based
        // draw fires with DrawOrigin::Turn; Turn 1 skips Draw in 2-player under CR 103.8a).
        g_k = pass_until_step(g_k, 2, Step::Draw);
        assert_eq!(g_k.execution().window().active_player(), P1);
        assert_eq!(
            g_k.execution().window().cards().library(P0).len(),
            k_p0_before - 2,
            "Nonactive P0's Teferi's Ageless Insight MUST double P0's Alms Collector draw during P1's draw step (2 drawn, not 1)!"
        );
        assert_eq!(
            g_k.execution().window().cards().library(P1).len(),
            k_p1_before - 1,
            "Active P1 must draw 1 card after Alms Collector splits P1's Thought-Reflection-doubled draw step draw!"
        );

        // Part L: Declining P1's Abundance MUST NOT suppress P0's independent Abundance after an
        // Alms Collector split!
        // Active P0 controls Alms Collector + Abundance.
        // P1 controls Abundance + Thought Reflection and casts Draw 1:
        // P1 chooses P1's Abundance first -> declines it -> Thought Reflection doubles 1 -> 2 ->
        // P0's Alms Collector splits into (P0, 1) + (P1, 1) -> P0 MUST get P0's own Abundance prompt!
        let l_alms = CardId(140);
        let l_ab0 = CardId(141);
        let l_ab1 = CardId(142);
        let l_refl1 = CardId(143);
        let l_d1 = CardId(144);
        let mut l_cards = vec![
            SeedCard {
                card: l_alms,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: alms_collector.clone(),
            },
            SeedCard {
                card: l_ab0,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: abundance.clone(),
            },
            SeedCard {
                card: l_ab1,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: abundance.clone(),
            },
            SeedCard {
                card: l_refl1,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: thought_reflection,
            },
            SeedCard {
                card: l_d1,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw1.clone(),
            },
        ];
        l_cards.extend(filler_library(P0, 200, 10, &plains));
        l_cards.extend(filler_library(P1, 300, 10, &plains));
        let mut g_l = make_game(
            983042,
            vec![P0, P1],
            P0,
            l_cards,
            vec![l_alms, l_ab0, l_ab1, l_refl1],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        let l_ab1_oid = find_card(&g_l, l_ab1);
        let l_p0_before = g_l.execution().window().cards().library(P0).len();
        let l_p1_before = g_l.execution().window().cards().library(P1).len();
        g_l = pass_once(g_l);
        g_l = g_l
            .advance(GameInput {
                basis: g_l.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_l, l_d1),
                    payment: None,
                },
            })
            .expect("P1 casts Draw 1 with Abundance + Thought Reflection")
            .into_state();
        g_l = pass_once(g_l);
        g_l = pass_once(g_l);
        // 1) P1 gets OrderSources between P1's Abundance and Thought Reflection -> choose P1's Abundance.
        let ord_dec = g_l
            .pending_decision()
            .expect("P1 must get OrderSources between Abundance and Thought Reflection");
        let ord_did = ord_dec.id();
        assert_eq!(ord_dec.chooser(), P1);
        assert!(matches!(
            ord_dec.frame(),
            RuleFrame::DrawReplacement(f) if matches!(f.domain, DrawReplacementDomain::OrderSources(_))
        ));
        g_l = g_l
            .advance(GameInput {
                basis: g_l.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: ord_did,
                    choice: DecisionReply::DrawReplacement(DrawReplacementChoice::Source(
                        l_ab1_oid,
                    )),
                },
            })
            .expect("P1 orders Abundance first")
            .into_state();
        // 2) P1 gets P1's Abundance prompt -> P1 declines it (`Draw`).
        let p1_ab_dec = g_l
            .pending_decision()
            .expect("P1 must get Abundance LandKind prompt");
        let p1_ab_did = p1_ab_dec.id();
        assert_eq!(p1_ab_dec.chooser(), P1);
        assert!(matches!(
            p1_ab_dec.frame(),
            RuleFrame::DrawReplacement(f) if matches!(f.domain, DrawReplacementDomain::LandKind)
        ));
        g_l = g_l
            .advance(GameInput {
                basis: g_l.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: p1_ab_did,
                    choice: DecisionReply::DrawReplacement(DrawReplacementChoice::Draw),
                },
            })
            .expect("P1 declines P1's Abundance")
            .into_state();
        // 3) Thought Reflection doubles (P1, 1) -> (P1, 2), P0's Alms Collector splits into
        //    (P0, 1) + (P1, 1) -> P0 MUST now get P0's OWN independent Abundance LandKind prompt!
        let p0_ab_dec = g_l
            .pending_decision()
            .expect("P0 MUST still receive P0's independent Abundance LandKind prompt after P1 declined P1's Abundance!");
        let p0_ab_did = p0_ab_dec.id();
        assert_eq!(p0_ab_dec.chooser(), P0);
        assert!(matches!(
            p0_ab_dec.frame(),
            RuleFrame::DrawReplacement(f) if matches!(f.domain, DrawReplacementDomain::LandKind)
        ));
        g_l = g_l
            .advance(GameInput {
                basis: g_l.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: p0_ab_did,
                    choice: DecisionReply::DrawReplacement(DrawReplacementChoice::Land),
                },
            })
            .expect("P0 chooses Land with P0's Abundance")
            .into_state();
        g_l = resolve_stack(g_l);
        assert_eq!(
            g_l.execution().window().cards().library(P0).len(),
            l_p0_before - 1,
            "P0 must get 1 Plains via P0's Abundance!"
        );
        assert_eq!(
            g_l.execution().window().cards().library(P1).len(),
            l_p1_before - 1,
            "P1 (having already declined P1's Abundance on this event) must draw 1 card cleanly without re-prompting!"
        );

        // Part M: CR 614.5 — Persistent mandatory `ReplaceWithBody` draw replacement MUST NOT
        // execute twice! ("If you would draw a card, instead draw two cards and you gain 1 life.")
        // Casting Draw 1 must produce EXACTLY 2 draws (not 4!) and +1 life (not +2!).
        let persistent_draw_and_gain = compile_face(
            &v,
            "Bountiful Draw",
            "Enchantment",
            Some("{2}{W}"),
            None,
            None,
            "If you would draw a card, instead draw two cards and you gain 1 life.",
        );
        let m_ench = CardId(150);
        let m_d1 = CardId(151);
        let mut m_cards = vec![
            SeedCard {
                card: m_ench,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: persistent_draw_and_gain.clone(),
            },
            SeedCard {
                card: m_d1,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw1.clone(),
            },
        ];
        m_cards.extend(filler_library(P0, 200, 10, &plains));
        m_cards.extend(filler_library(P1, 300, 10, &plains));
        let mut g_m = make_game(
            983043,
            vec![P0, P1],
            P0,
            m_cards,
            vec![m_ench],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        let m_p1_before = g_m.execution().window().cards().library(P1).len();
        g_m = pass_once(g_m);
        g_m = g_m
            .advance(GameInput {
                basis: g_m.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_m, m_d1),
                    payment: None,
                },
            })
            .expect("P1 casts Draw 1 with persistent mandatory draw+gain replacement")
            .into_state();
        g_m = resolve_stack(g_m);
        assert_eq!(
            g_m.execution().window().cards().library(P1).len(),
            m_p1_before - 2,
            "CR 614.5: persistent mandatory draw replacement must apply ONCE (2 draws, NOT 4!)"
        );
        assert_eq!(
            g_m.execution().life_total(P1).cloned(),
            Some(21.into()),
            "CR 614.5: persistent mandatory draw+gain replacement must gain 1 life ONCE (20 -> 21, NOT 22!)"
        );

        // Part N: CR 614.5 + CR 616.1 — Mixed inline draw replacement body preserves applied
        // Collector history AND allows distinct opponents' Collectors!
        // 3p FFA (`P0`, `P1`, `P2`): P0 controls Alms Collector #0, P2 controls Alms Collector #2,
        // P1 controls persistent "If you would draw a card, instead draw two cards and you gain 1 life."
        // P1 casts Draw 3 -> P1 chooses P0's Collector from `[P0, P2]` -> P0 draws 1 -> P1's
        // resulting 1-card draw triggers P1's mixed replacement -> enqueues (P1, 2) with P0's
        // Collector ALREADY in history -> P0's Collector CANNOT re-apply, while P2's distinct
        // Collector DOES apply (P2 draws 1, P1 draws 1) -> tail gains P1 1 life (`20 -> 21`)!
        let n_ac0 = CardId(160);
        let n_ac2 = CardId(161);
        let n_ench = CardId(162);
        let n_d3 = CardId(163);
        let mut n_cards = vec![
            SeedCard {
                card: n_ac0,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: alms_collector.clone(),
            },
            SeedCard {
                card: n_ac2,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: alms_collector.clone(),
            },
            SeedCard {
                card: n_ench,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: persistent_draw_and_gain,
            },
            SeedCard {
                card: n_d3,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw3,
            },
        ];
        for (idx, s) in [P0, P1, P2].into_iter().enumerate() {
            n_cards.extend(filler_library(s, 200 + idx as u64 * 20, 10, &plains));
        }
        let mut g_n = make_game(
            983044,
            vec![P0, P1, P2],
            P0,
            n_cards,
            vec![n_ac0, n_ac2, n_ench],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        let n_p0_before = g_n.execution().window().cards().library(P0).len();
        let n_p1_before = g_n.execution().window().cards().library(P1).len();
        let n_p2_before = g_n.execution().window().cards().library(P2).len();
        g_n = pass_once(g_n);
        g_n = g_n
            .advance(GameInput {
                basis: g_n.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_n, n_d3),
                    payment: None,
                },
            })
            .expect("P1 casts Draw 3 with two opposing Collectors and persistent mixed replacement")
            .into_state();
        g_n = pass_once(g_n);
        g_n = pass_once(g_n);
        g_n = pass_once(g_n);
        let col_dec = g_n
            .pending_decision()
            .expect("CR 616.1: P1 must choose between opposing Collectors [P0, P2]");
        let col_did = col_dec.id();
        assert_eq!(col_dec.chooser(), P1);
        assert!(matches!(
            col_dec.frame(),
            RuleFrame::DrawReplacement(f)
                if matches!(&f.domain, DrawReplacementDomain::Collector(seats) if seats.contains(&P0) && seats.contains(&P2))
        ));
        g_n = g_n
            .advance(GameInput {
                basis: g_n.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: col_did,
                    choice: DecisionReply::DrawReplacement(DrawReplacementChoice::Collector(P0)),
                },
            })
            .expect("P1 chooses P0's Collector first")
            .into_state();
        // After P0 splits, P1's mixed replacement creates a 2-card draw where P0's Collector is
        // ALREADY applied (CR 614.5), so ONLY P2's distinct Collector applies automatically (no
        // second choice prompt!) and P1's tail gains 1 life!
        g_n = resolve_stack(g_n);
        assert_eq!(
            g_n.execution().window().cards().library(P0).len(),
            n_p0_before - 1,
            "CR 614.5: P0's already-applied Collector must NOT split P1's mixed-body draw a second time (P0 draws 1, not 2)!"
        );
        assert_eq!(
            g_n.execution().window().cards().library(P2).len(),
            n_p2_before - 1,
            "CR 616.2: P2's distinct Collector MUST split P1's mixed-body 2-card draw (P2 draws 1)!"
        );
        assert_eq!(
            g_n.execution().window().cards().library(P1).len(),
            n_p1_before - 1,
            "P1 draws 1 card after both Collectors and without re-triggering the persistent body!"
        );
        assert_eq!(
            g_n.execution().life_total(P1).cloned(),
            Some(21.into()),
            "Mixed replacement tail must still execute and gain P1 1 life (20 -> 21)!"
        );

        // Part O: CR 616.1e / CR 614.5 — Two independent Abundances controlled by the SAME player:
        // declining Abundance #1 MUST leave Abundance #2 eligible and prompt LandKind for #2!
        let o_ab1 = CardId(170);
        let o_ab2 = CardId(171);
        let o_d1 = CardId(172);
        let mut o_cards = vec![
            SeedCard {
                card: o_ab1,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: abundance.clone(),
            },
            SeedCard {
                card: o_ab2,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: abundance.clone(),
            },
            SeedCard {
                card: o_d1,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: draw1.clone(),
            },
        ];
        o_cards.extend(filler_library(P0, 200, 10, &plains));
        o_cards.extend(filler_library(P1, 300, 10, &plains));
        let mut g_o = make_game(
            983045,
            vec![P0, P1],
            P0,
            o_cards,
            vec![o_ab1, o_ab2],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        let o_ab1_oid = find_card(&g_o, o_ab1);
        let o_ab2_oid = find_card(&g_o, o_ab2);
        let o_p0_before = g_o.execution().window().cards().library(P0).len();
        g_o = g_o
            .advance(GameInput {
                basis: g_o.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_o, o_d1),
                    payment: None,
                },
            })
            .expect("P0 casts Draw 1 with two Abundances")
            .into_state();
        g_o = pass_once(g_o);
        g_o = pass_once(g_o);
        // 1) OrderSources between the two distinct Abundances -> pick Abundance #1.
        let o_ord = g_o
            .pending_decision()
            .expect("P0 must get OrderSources between two controlled Abundances");
        let o_ord_id = o_ord.id();
        assert_eq!(o_ord.chooser(), P0);
        assert!(matches!(
            o_ord.frame(),
            RuleFrame::DrawReplacement(f)
                if matches!(&f.domain, DrawReplacementDomain::OrderSources(srcs) if srcs.contains(&o_ab1_oid) && srcs.contains(&o_ab2_oid))
        ));
        g_o = g_o
            .advance(GameInput {
                basis: g_o.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: o_ord_id,
                    choice: DecisionReply::DrawReplacement(DrawReplacementChoice::Source(
                        o_ab1_oid,
                    )),
                },
            })
            .expect("P0 orders Abundance #1 first")
            .into_state();
        // 2) LandKind for Abundance #1 -> P0 declines (`Draw`).
        let o_lk1 = g_o
            .pending_decision()
            .expect("P0 must get LandKind prompt for Abundance #1");
        let o_lk1_id = o_lk1.id();
        assert!(matches!(
            o_lk1.frame(),
            RuleFrame::DrawReplacement(f) if matches!(f.domain, DrawReplacementDomain::LandKind)
        ));
        g_o = g_o
            .advance(GameInput {
                basis: g_o.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: o_lk1_id,
                    choice: DecisionReply::DrawReplacement(DrawReplacementChoice::Draw),
                },
            })
            .expect("P0 declines Abundance #1")
            .into_state();
        // 3) LandKind for Abundance #2 MUST STILL FIRE -> P0 chooses `Land`!
        let o_lk2 = g_o
            .pending_decision()
            .expect("CR 616.1e: declining Abundance #1 MUST leave P0's second Abundance independently eligible!");
        let o_lk2_id = o_lk2.id();
        assert_eq!(o_lk2.chooser(), P0);
        assert!(matches!(
            o_lk2.frame(),
            RuleFrame::DrawReplacement(f) if matches!(f.domain, DrawReplacementDomain::LandKind)
        ));
        g_o = g_o
            .advance(GameInput {
                basis: g_o.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: o_lk2_id,
                    choice: DecisionReply::DrawReplacement(DrawReplacementChoice::Land),
                },
            })
            .expect("P0 chooses Land with Abundance #2")
            .into_state();
        g_o = resolve_stack(g_o);
        assert_eq!(
            g_o.execution().window().cards().library(P0).len(),
            o_p0_before - 1,
            "P0 must get 1 Plains via Abundance #2 after declining Abundance #1!"
        );

        // Part P: False `BranchCondition` inside a resumable draw-replacement `InlineBody` MUST
        // skip the conditional `DrawCards(2)` and jump straight to `GainLife(1)` (0 drawn, +1 life),
        // while a true `BranchCondition` executes both (2 drawn, +1 life)!
        {
            use spellwake_engine::{
                characteristics::{
                    ReplaceableEvent, StaticAbilityId, StaticContinuousAbility,
                    StaticReplacementAction,
                },
                program::{
                    AffectedPlayers, BodyTarget, ExecutableBody, Instruction, ResolvingPlayer,
                    ValueExpr,
                },
                toolbox::{AdjustLifeSpec, ConditionExpr, DrawCardsSpec, LifeOp, PlayerSelector},
            };
            let make_branch_ench = |cond_val: bool| {
                let mut prog = compile_face(
                    &v,
                    "Branch Draw Ench",
                    "Enchantment",
                    Some("{1}{U}"),
                    None,
                    None,
                    "",
                );
                prog.continuous = Some(Box::new(StaticContinuousAbility::EventReplacement {
                    id: StaticAbilityId(1),
                    event: ReplaceableEvent::Draw {
                        player: AffectedPlayers::One(ResolvingPlayer::Controller),
                    },
                    condition: None,
                    action: StaticReplacementAction::ReplaceWithBody {
                        optional: false,
                        body: Box::new(ExecutableBody::new(
                            BodyTarget::None,
                            vec![
                                Instruction::BranchCondition {
                                    condition: Box::new(ConditionExpr::Always(cond_val)),
                                    destination: 2,
                                },
                                Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                                    ValueExpr::Literal(2.into()),
                                ))),
                                Instruction::AdjustLife(Box::new(AdjustLifeSpec::new(
                                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                                    LifeOp::Gain(ValueExpr::Literal(1.into())),
                                ))),
                            ],
                        )),
                    },
                }));
                prog
            };

            // P1 (false branch): 0 cards drawn, +1 life!
            let p_f_ench = CardId(180);
            let p_f_d1 = CardId(181);
            let mut pf_cards = vec![
                SeedCard {
                    card: p_f_ench,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: make_branch_ench(false),
                },
                SeedCard {
                    card: p_f_d1,
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: draw1.clone(),
                },
            ];
            pf_cards.extend(filler_library(P0, 200, 10, &plains));
            pf_cards.extend(filler_library(P1, 300, 10, &plains));
            let mut g_pf = make_game(
                983046,
                vec![P0, P1],
                P0,
                pf_cards,
                vec![p_f_ench],
                20,
                TableVariant::StandardFfa,
                BTreeMap::new(),
                None,
                Step::PrecombatMain,
                &v,
            );
            let pf_lib_before = g_pf.execution().window().cards().library(P1).len();
            g_pf = pass_once(g_pf);
            g_pf = g_pf
                .advance(GameInput {
                    basis: g_pf.basis().clone(),
                    actor: P1,
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&g_pf, p_f_d1),
                        payment: None,
                    },
                })
                .expect("P1 casts Draw 1 with false BranchCondition replacement")
                .into_state();
            g_pf = resolve_stack(g_pf);
            assert_eq!(
                g_pf.execution().window().cards().library(P1).len(),
                pf_lib_before,
                "False BranchCondition inside replacement body MUST skip DrawCards(2) (0 drawn)!"
            );
            assert_eq!(
                g_pf.execution().life_total(P1).cloned(),
                Some(21.into()),
                "False BranchCondition must still jump to GainLife(1) (20 -> 21)!"
            );

            // P2 (true branch): 2 cards drawn, +1 life!
            let p_t_ench = CardId(182);
            let p_t_d1 = CardId(183);
            let mut pt_cards = vec![
                SeedCard {
                    card: p_t_ench,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: make_branch_ench(true),
                },
                SeedCard {
                    card: p_t_d1,
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: draw1.clone(),
                },
            ];
            pt_cards.extend(filler_library(P0, 200, 10, &plains));
            pt_cards.extend(filler_library(P1, 300, 10, &plains));
            let mut g_pt = make_game(
                983047,
                vec![P0, P1],
                P0,
                pt_cards,
                vec![p_t_ench],
                20,
                TableVariant::StandardFfa,
                BTreeMap::new(),
                None,
                Step::PrecombatMain,
                &v,
            );
            let pt_lib_before = g_pt.execution().window().cards().library(P1).len();
            g_pt = pass_once(g_pt);
            g_pt = g_pt
                .advance(GameInput {
                    basis: g_pt.basis().clone(),
                    actor: P1,
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&g_pt, p_t_d1),
                        payment: None,
                    },
                })
                .expect("P1 casts Draw 1 with true BranchCondition replacement")
                .into_state();
            g_pt = resolve_stack(g_pt);
            assert_eq!(
                g_pt.execution().window().cards().library(P1).len(),
                pt_lib_before - 2,
                "True BranchCondition inside replacement body must execute DrawCards(2)!"
            );
            assert_eq!(
                g_pt.execution().life_total(P1).cloned(),
                Some(21.into()),
                "True BranchCondition must continue to GainLife(1) (20 -> 21)!"
            );
        }

        // Part Q: Resumed continuation `InlineBody` propagates drawn card IDs into
        // `env.last_moved` so a dependent `ZoneOp(ObjectQuery::LastMoved -> Exile)` exiles the
        // EXACT 2 cards drawn!
        {
            use spellwake_engine::{
                characteristics::{
                    ReplaceableEvent, StaticAbilityId, StaticContinuousAbility,
                    StaticReplacementAction,
                },
                program::{
                    AffectedPlayers, BodyTarget, ExecutableBody, Instruction, ResolvingPlayer,
                    ValueExpr,
                },
                toolbox::{DrawCardsSpec, ObjectQuery, PlayerSelector, ZoneDest, ZoneOpSpec},
            };
            let mut q_ench_prog = compile_face(
                &v,
                "Draw Then Exile Ench",
                "Enchantment",
                Some("{1}{U}"),
                None,
                None,
                "",
            );
            q_ench_prog.continuous = Some(Box::new(StaticContinuousAbility::EventReplacement {
                id: StaticAbilityId(1),
                event: ReplaceableEvent::Draw {
                    player: AffectedPlayers::One(ResolvingPlayer::Controller),
                },
                condition: None,
                action: StaticReplacementAction::ReplaceWithBody {
                    optional: false,
                    body: Box::new(ExecutableBody::new(
                        BodyTarget::None,
                        vec![
                            Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
                                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                                ValueExpr::Literal(2.into()),
                            ))),
                            Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                                ObjectQuery::LastMoved,
                                ZoneDest::Exile {
                                    face_down: false,
                                    viewer: None,
                                    link_to_source: false,
                                    delayed_return: None,
                                    link_group: None,
                                },
                            ))),
                        ],
                    )),
                },
            }));
            let q_ench = CardId(184);
            let q_d1 = CardId(185);
            let mut q_cards = vec![
                SeedCard {
                    card: q_ench,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: q_ench_prog.clone(),
                },
                SeedCard {
                    card: q_d1,
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: draw1.clone(),
                },
            ];
            q_cards.extend(filler_library(P0, 200, 10, &plains));
            q_cards.extend(filler_library(P1, 300, 10, &plains));
            let mut g_q = make_game(
                983048,
                vec![P0, P1],
                P0,
                q_cards,
                vec![q_ench],
                20,
                TableVariant::StandardFfa,
                BTreeMap::new(),
                None,
                Step::PrecombatMain,
                &v,
            );
            let q_lib_before = g_q.execution().window().cards().library(P1).len();
            g_q = pass_once(g_q);
            g_q = g_q
                .advance(GameInput {
                    basis: g_q.basis().clone(),
                    actor: P1,
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&g_q, q_d1),
                        payment: None,
                    },
                })
                .expect("P1 casts Draw 1 with draw-then-exile-LastMoved replacement")
                .into_state();
            g_q = resolve_stack(g_q);
            assert_eq!(
                g_q.execution().window().cards().library(P1).len(),
                q_lib_before - 2,
                "DrawCards(2) inside InlineBody must draw 2 cards from P1's library"
            );
            let exiled_p1_cards = g_q
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| o.zone() == ObjectZone::Exile && o.owner() == P1)
                .count();
            assert_eq!(
                exiled_p1_cards, 2,
                "Continuation InlineBody MUST propagate drawn card IDs into env.last_moved so ZoneOp(LastMoved -> Exile) exiles both drawn cards!"
            );
            let p1_hand_after = g_q
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| o.zone() == ObjectZone::Hand(P1))
                .count();
            assert_eq!(
                p1_hand_after, 0,
                "Both drawn cards must have moved from P1's hand to Exile!"
            );

            // Q2 (Suspended Abundance missing-IDs regression): Same `[DrawCards(2), ZoneOp(LastMoved -> Exile)]`
            // WITH P1 controlling Abundance! P1 declines BOTH Abundance prompts (each suspension drains
            // `work.journal` via `take_draw_receipts()`) -> BOTH drawn cards MUST still reach `last_moved`
            // and be exiled!
            let q2_ench = CardId(186);
            let q2_ab = CardId(187);
            let q2_d1 = CardId(188);
            let mut q2_cards = vec![
                SeedCard {
                    card: q2_ench,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: q_ench_prog,
                },
                SeedCard {
                    card: q2_ab,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: abundance.clone(),
                },
                SeedCard {
                    card: q2_d1,
                    owner: P1,
                    destination: ObjectDestination::Hand,
                    program: draw1.clone(),
                },
            ];
            q2_cards.extend(filler_library(P0, 200, 10, &plains));
            q2_cards.extend(filler_library(P1, 300, 10, &plains));
            let mut g_q2 = make_game(
                983050,
                vec![P0, P1],
                P0,
                q2_cards,
                vec![q2_ench, q2_ab],
                20,
                TableVariant::StandardFfa,
                BTreeMap::new(),
                None,
                Step::PrecombatMain,
                &v,
            );
            let q2_lib_before = g_q2.execution().window().cards().library(P1).len();
            g_q2 = pass_once(g_q2);
            g_q2 = g_q2
                .advance(GameInput {
                    basis: g_q2.basis().clone(),
                    actor: P1,
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&g_q2, q2_d1),
                        payment: None,
                    },
                })
                .expect("P1 casts Draw 1 with draw-then-exile + Abundance")
                .into_state();
            g_q2 = pass_once(g_q2);
            g_q2 = pass_once(g_q2);
            // Decline Abundance on BOTH draws (each suspension drains `work.journal`!).
            for draw_num in 1..=2 {
                let dec = g_q2
                    .pending_decision()
                    .unwrap_or_else(|| panic!("expected Abundance prompt #{draw_num}"));
                let did = dec.id();
                assert_eq!(dec.chooser(), P1);
                assert!(matches!(
                    dec.frame(),
                    RuleFrame::DrawReplacement(f) if matches!(f.domain, DrawReplacementDomain::LandKind)
                ));
                g_q2 = g_q2
                    .advance(GameInput {
                        basis: g_q2.basis().clone(),
                        actor: P1,
                        command: GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::DrawReplacement(DrawReplacementChoice::Draw),
                        },
                    })
                    .unwrap_or_else(|e| panic!("decline Abundance #{draw_num}: {e:?}"))
                    .into_state();
            }
            g_q2 = resolve_stack(g_q2);
            assert_eq!(
                g_q2.execution().window().cards().library(P1).len(),
                q2_lib_before - 2,
                "Q2: both cards must be drawn after declining both Abundance prompts"
            );
            assert_eq!(
                g_q2.execution()
                    .window()
                    .cards()
                    .iter()
                    .filter(|o| o.zone() == ObjectZone::Exile && o.owner() == P1)
                    .count(),
                2,
                "Q2: BOTH drawn cards must survive Abundance suspension drains and be exiled via LastMoved!"
            );
            assert_eq!(
                g_q2.execution()
                    .window()
                    .cards()
                    .iter()
                    .filter(|o| o.zone() == ObjectZone::Hand(P1))
                    .count(),
                0,
                "Q2: neither drawn card may remain in hand!"
            );

            // Q3 (Former OOB-panic path + explicit `bind_drawn` consumption):
            // `[DrawCards(1, bind_drawn: B1), DrawCards(1, bind_drawn: B2), ZoneOp(Bound(B1) -> Exile)]`
            // AND `[DrawCards(1), DrawCards(1), ZoneOp(LastMoved -> Exile)]` with Abundance:
            // decline #1 (draws card #1), accept #2 (`Land` -> drains journal & emits no Drawn event)
            // -> ZERO panic, card #1 is exiled, Abundance's Plains stays in hand!
            {
                use spellwake_engine::toolbox::BindingId;
                let make_two_draw_ench = |use_binding: bool| {
                    let mut prog = compile_face(
                        &v,
                        "Two Step Draw Ench",
                        "Enchantment",
                        Some("{1}{U}"),
                        None,
                        None,
                        "",
                    );
                    let mut d1_spec = DrawCardsSpec::simple(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        ValueExpr::Literal(1.into()),
                    );
                    let mut d2_spec = DrawCardsSpec::simple(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        ValueExpr::Literal(1.into()),
                    );
                    let query = if use_binding {
                        d1_spec.bind_drawn = Some(BindingId(1));
                        d2_spec.bind_drawn = Some(BindingId(2));
                        ObjectQuery::Bound(BindingId(1))
                    } else {
                        ObjectQuery::LastMoved
                    };
                    prog.continuous = Some(Box::new(StaticContinuousAbility::EventReplacement {
                        id: StaticAbilityId(1),
                        event: ReplaceableEvent::Draw {
                            player: AffectedPlayers::One(ResolvingPlayer::Controller),
                        },
                        condition: None,
                        action: StaticReplacementAction::ReplaceWithBody {
                            optional: false,
                            body: Box::new(ExecutableBody::new(
                                BodyTarget::None,
                                vec![
                                    Instruction::DrawCards(Box::new(d1_spec)),
                                    Instruction::DrawCards(Box::new(d2_spec)),
                                    Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                                        query,
                                        ZoneDest::Exile {
                                            face_down: false,
                                            viewer: None,
                                            link_to_source: false,
                                            delayed_return: None,
                                            link_group: None,
                                        },
                                    ))),
                                ],
                            )),
                        },
                    }));
                    prog
                };

                for (case_idx, use_binding) in [false, true].into_iter().enumerate() {
                    let q3_ench = CardId(210 + case_idx as u64 * 10);
                    let q3_ab = CardId(211 + case_idx as u64 * 10);
                    let q3_d1 = CardId(212 + case_idx as u64 * 10);
                    let mut q3_cards = vec![
                        SeedCard {
                            card: q3_ench,
                            owner: P1,
                            destination: ObjectDestination::Battlefield { controller: P1 },
                            program: make_two_draw_ench(use_binding),
                        },
                        SeedCard {
                            card: q3_ab,
                            owner: P1,
                            destination: ObjectDestination::Battlefield { controller: P1 },
                            program: abundance.clone(),
                        },
                        SeedCard {
                            card: q3_d1,
                            owner: P1,
                            destination: ObjectDestination::Hand,
                            program: draw1.clone(),
                        },
                    ];
                    q3_cards.extend(filler_library(P0, 200, 10, &plains));
                    q3_cards.extend(filler_library(P1, 300, 10, &plains));
                    let mut g_q3 = make_game(
                        983051 + case_idx as u64,
                        vec![P0, P1],
                        P0,
                        q3_cards,
                        vec![q3_ench, q3_ab],
                        20,
                        TableVariant::StandardFfa,
                        BTreeMap::new(),
                        None,
                        Step::PrecombatMain,
                        &v,
                    );
                    let q3_lib_before = g_q3.execution().window().cards().library(P1).len();
                    g_q3 = pass_once(g_q3);
                    g_q3 = g_q3
                        .advance(GameInput {
                            basis: g_q3.basis().clone(),
                            actor: P1,
                            command: GameCommand::CastUntargeted {
                                spell: find_card(&g_q3, q3_d1),
                                payment: None,
                            },
                        })
                        .expect("P1 casts Draw 1 in Q3")
                        .into_state();
                    g_q3 = pass_once(g_q3);
                    g_q3 = pass_once(g_q3);
                    // Draw #1: decline Abundance -> draws card #1.
                    let dec1 = g_q3
                        .pending_decision()
                        .expect("Q3 Abundance prompt #1")
                        .id();
                    g_q3 = g_q3
                        .advance(GameInput {
                            basis: g_q3.basis().clone(),
                            actor: P1,
                            command: GameCommand::Reply {
                                decision: dec1,
                                choice: DecisionReply::DrawReplacement(DrawReplacementChoice::Draw),
                            },
                        })
                        .expect("Q3 decline Abundance #1")
                        .into_state();
                    // Draw #2: accept Abundance (`Land`) -> drains journal & emits no Drawn event!
                    let dec2 = g_q3
                        .pending_decision()
                        .expect("Q3 Abundance prompt #2")
                        .id();
                    g_q3 = g_q3
                        .advance(GameInput {
                            basis: g_q3.basis().clone(),
                            actor: P1,
                            command: GameCommand::Reply {
                                decision: dec2,
                                choice: DecisionReply::DrawReplacement(DrawReplacementChoice::Land),
                            },
                        })
                        .expect("Q3 accept Abundance #2 without OOB panic!")
                        .into_state();
                    g_q3 = resolve_stack(g_q3);
                    assert_eq!(
                        g_q3.execution().window().cards().library(P1).len(),
                        q3_lib_before - 2,
                        "Q3 (use_binding={use_binding}): library must drop by 2 (1 drawn + 1 Abundance land)"
                    );
                    assert_eq!(
                        g_q3.execution()
                            .window()
                            .cards()
                            .iter()
                            .filter(|o| o.zone() == ObjectZone::Exile && o.owner() == P1)
                            .count(),
                        1,
                        "Q3 (use_binding={use_binding}): card #1 must be exiled via captured draw IDs!"
                    );
                    assert_eq!(
                        g_q3.execution()
                            .window()
                            .cards()
                            .iter()
                            .filter(|o| o.zone() == ObjectZone::Hand(P1))
                            .count(),
                        1,
                        "Q3 (use_binding={use_binding}): Abundance's Plains from #2 must remain in hand!"
                    );
                }
            }
        }

        // Part R: CR 616.1 — Choice between TWO opposing Alms Collectors FIRST encountered inside
        // a one-shot draw-replacement body!
        let r_ac0 = CardId(190);
        let r_ac2 = CardId(191);
        let r_next = CardId(192);
        let r_d1 = CardId(193);
        let mut r_cards = vec![
            SeedCard {
                card: r_ac0,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: alms_collector.clone(),
            },
            SeedCard {
                card: r_ac2,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: alms_collector,
            },
            SeedCard {
                card: r_next,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: next_draw2,
            },
            SeedCard {
                card: r_d1,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: draw1,
            },
        ];
        for (idx, s) in [P0, P1, P2].into_iter().enumerate() {
            r_cards.extend(filler_library(s, 200 + idx as u64 * 20, 10, &plains));
        }
        let mut g_r = make_game(
            983049,
            vec![P0, P1, P2],
            P0,
            r_cards,
            vec![r_ac0, r_ac2],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        g_r = pass_once(g_r);
        g_r = g_r
            .advance(GameInput {
                basis: g_r.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_r, r_next),
                    payment: None,
                },
            })
            .expect("P1 casts one-shot next-draw-2 in 3p FFA")
            .into_state();
        g_r = resolve_stack(g_r);
        g_r = pass_once(g_r);
        let r_p0_before = g_r.execution().window().cards().library(P0).len();
        let r_p1_before = g_r.execution().window().cards().library(P1).len();
        let r_p2_before = g_r.execution().window().cards().library(P2).len();
        g_r = g_r
            .advance(GameInput {
                basis: g_r.basis().clone(),
                actor: P1,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g_r, r_d1),
                    payment: None,
                },
            })
            .expect("P1 casts Draw 1 triggering one-shot draw-2 into two Collectors")
            .into_state();
        g_r = pass_once(g_r);
        g_r = pass_once(g_r);
        g_r = pass_once(g_r);
        let r_col = g_r
            .pending_decision()
            .expect("CR 616.1: P1 MUST get interactive Collector choice [P0, P2] first encountered inside replacement body!");
        let r_col_id = r_col.id();
        assert_eq!(r_col.chooser(), P1);
        assert!(matches!(
            r_col.frame(),
            RuleFrame::DrawReplacement(f)
                if matches!(&f.domain, DrawReplacementDomain::Collector(seats) if seats.contains(&P0) && seats.contains(&P2))
        ));
        g_r = g_r
            .advance(GameInput {
                basis: g_r.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: r_col_id,
                    choice: DecisionReply::DrawReplacement(DrawReplacementChoice::Collector(P2)),
                },
            })
            .expect("P1 chooses P2's Collector")
            .into_state();
        g_r = resolve_stack(g_r);
        assert_eq!(
            g_r.execution().window().cards().library(P0).len(),
            r_p0_before,
            "Unchosen P0 must draw 0 cards"
        );
        assert_eq!(
            g_r.execution().window().cards().library(P2).len(),
            r_p2_before - 1,
            "Chosen P2 must draw 1 card"
        );
        assert_eq!(
            g_r.execution().window().cards().library(P1).len(),
            r_p1_before - 1,
            "P1 must draw 1 card"
        );
    });
}

#[test]
fn cluster3_competing_counter_replacements_cr616_ordering() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let doubling_season = compile_face(
            &v,
            "Doubling Season",
            "Enchantment",
            Some("{4}{G}"),
            None,
            None,
            "If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.\nIf an effect would put one or more counters on a permanent you control, it puts twice that many of those counters on that permanent instead.",
        );
        let hardened_scales = compile_face(
            &v,
            "Hardened Scales",
            "Enchantment",
            Some("{G}"),
            None,
            None,
            "If one or more +1/+1 counters would be put on a creature you control, that many plus one +1/+1 counters are put on it instead.",
        );
        let vorinclex = compile_face(
            &v,
            "Vorinclex, Monstrous Raider",
            "Legendary Creature \u{2014} Phyrexian Praetor",
            Some("{4}{G}{G}"),
            Some(("6", "6")),
            None,
            "Trample, haste\nIf you would put one or more counters on a permanent or player, put twice that many of each of those kinds of counters on that permanent or player instead.\nIf an opponent would put one or more counters on a permanent or player, they put half that many of each of those kinds of counters on that permanent or player instead, rounded down.",
        );
        let add_one_counter = compile_face(
            &v,
            "Zero Scale",
            "Sorcery",
            Some("{0}"),
            None,
            None,
            "Put a +1/+1 counter on target creature.",
        );
        let bear = bear_prog(&v);
        let plains = plains_prog(&v);

        // Part A: Doubling Season + Hardened Scales -> CR 616.1 order choice gives EXACT 4 vs 3!
        for (doublers_first, expected_counters) in [(0usize, 4i64), (1usize, 3i64)] {
            let ds_c = CardId(1);
            let hs_c = CardId(2);
            let bear_c = CardId(3);
            let spell_c = CardId(4);
            let mut cards = vec![
                SeedCard {
                    card: ds_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: doubling_season.clone(),
                },
                SeedCard {
                    card: hs_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: hardened_scales.clone(),
                },
                SeedCard {
                    card: bear_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: bear.clone(),
                },
                SeedCard {
                    card: spell_c,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: add_one_counter.clone(),
                },
            ];
            cards.extend(filler_library(P0, 100, 5, &plains));
            cards.extend(filler_library(P1, 200, 5, &plains));

            let mut g = make_game(
                98304 + doublers_first as u64,
                vec![P0, P1],
                P0,
                cards,
                vec![ds_c, hs_c, bear_c],
                20,
                TableVariant::StandardFfa,
                BTreeMap::new(),
                None,
                Step::PrecombatMain,
                &v,
            );
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastPaid {
                        spell: find_card(&g, spell_c),
                        target: TargetRef::Object(find_card(&g, bear_c)),
                        payment: spend(&[]),
                    },
                })
                .expect("cast +1/+1 counter")
                .into_state();
            g = pass_once(g);
            g = pass_once(g);
            let dec = g
                .pending_decision()
                .expect("CR 616.1: Doubling Season + Hardened Scales MUST prompt counter-replacement order!");
            let did = dec.id();
            assert_eq!(dec.chooser(), P0);
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: did,
                        choice: DecisionReply::ApplyCounterDoublersFirst(doublers_first),
                    },
                })
                .expect("reply counter replacement order")
                .into_state();
            g = resolve_stack(g);
            assert_eq!(
                g.execution()
                    .permanent_counter_count(find_card(&g, bear_c), CounterKind::PlusOne),
                expected_counters.into(),
                "CR 616.1 (doublers_first={doublers_first}): expected exact {expected_counters} +1/+1 counters!"
            );
        }

        // Part B: P0's Doubling Season + P1's Vorinclex (opponent halving, rounded down) when putting
        // 1 counter on P0's Bear:
        // - Doubler first: (1 * 2) = 2 -> floor(2 / 2) = 1 counter!
        // - Halver first: floor(1 / 2) = 0 -> 0 counters!
        let mut observed_counts = BTreeSet::new();
        for doublers_first in [0usize, 1usize] {
            let ds_c = CardId(10);
            let vor_c = CardId(11);
            let bear_c = CardId(12);
            let spell_c = CardId(13);
            let mut cards = vec![
                SeedCard {
                    card: ds_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: doubling_season.clone(),
                },
                SeedCard {
                    card: vor_c,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: vorinclex.clone(),
                },
                SeedCard {
                    card: bear_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: bear.clone(),
                },
                SeedCard {
                    card: spell_c,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: add_one_counter.clone(),
                },
            ];
            cards.extend(filler_library(P0, 100, 5, &plains));
            cards.extend(filler_library(P1, 200, 5, &plains));

            let mut g = make_game(
                98306 + doublers_first as u64,
                vec![P0, P1],
                P0,
                cards,
                vec![ds_c, vor_c, bear_c],
                20,
                TableVariant::StandardFfa,
                BTreeMap::new(),
                None,
                Step::PrecombatMain,
                &v,
            );
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastPaid {
                        spell: find_card(&g, spell_c),
                        target: TargetRef::Object(find_card(&g, bear_c)),
                        payment: spend(&[]),
                    },
                })
                .expect("cast +1/+1 counter vs Vorinclex")
                .into_state();
            g = pass_once(g);
            g = pass_once(g);
            if let Some(dec) = g.pending_decision() {
                let did = dec.id();
                let actor = dec.chooser();
                assert_eq!(
                    actor, P0,
                    "affected permanent controller P0 chooses CR 616.1 order"
                );
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor,
                        command: GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::ApplyCounterDoublersFirst(doublers_first),
                        },
                    })
                    .expect("reply counter order vs Vorinclex")
                    .into_state();
            }
            g = resolve_stack(g);
            let cnt = g
                .execution()
                .permanent_counter_count(find_card(&g, bear_c), CounterKind::PlusOne);
            observed_counts.insert(cnt);
        }
        assert_eq!(
            observed_counts,
            BTreeSet::from([RulesInteger::from(0), RulesInteger::from(1)]),
            "CR 616.1: Doubling Season + opponent Vorinclex on 1 counter must offer BOTH floor(1/2)*2=0 and floor(1*2/2)=1!"
        );
    });
}

// ===========================================================================
// CLUSTER 4 — Multiplayer / Combat / Team / RoI / Battles / Planeswalkers / CR 800.4a
// ===========================================================================

#[test]
fn cluster4_2hg_simultaneous_attack_split_across_battle_planeswalker_and_team() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let haste_3_3 = compile_face(
            &v,
            "Team Striker",
            "Creature \u{2014} Human Soldier",
            Some("{2}{R}"),
            Some(("3", "3")),
            None,
            "Haste",
        );
        let blocker_2_2 = bear_prog(&v);
        let planeswalker = compile_face(
            &v,
            "Jace, Test Walker",
            "Legendary Planeswalker \u{2014} Jace",
            Some("{0}"),
            None,
            Some("4"),
            "+1: Draw a card.",
        );
        let siege = compile_siege(
            &v,
            "Invasion of Testing",
            "{0}",
            "3",
            "",
            "Tested Conqueror",
            "Creature \u{2014} Dinosaur",
            Some(("4", "4")),
            "Trample",
            Some(vec!["R"]),
        );
        let plains = plains_prog(&v);

        // 2HG: Team A = {P0, P1}, Team B = {P2, P3}
        // - P0 controls atk_battle (3/3 Haste), atk_team (3/3 Haste), AND the Siege Battle (protected by P3, defense 3)
        // - P1 controls atk_pw (3/3 Haste)
        // - P2 controls Jace (4 loyalty)
        // - P3 controls a 2/2 Bear (will CROSS-TEAM block P1's attacker attacking P2's Jace!)
        let atk_battle_c = CardId(1);
        let atk_team_c = CardId(2);
        let atk_pw_c = CardId(3);
        let siege_c = CardId(4);
        let pw_c = CardId(5);
        let blk_c = CardId(6);
        let mut cards = vec![
            SeedCard {
                card: atk_battle_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: haste_3_3.clone(),
            },
            SeedCard {
                card: atk_team_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: haste_3_3.clone(),
            },
            SeedCard {
                card: atk_pw_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: haste_3_3,
            },
            SeedCard {
                card: siege_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: siege,
            },
            SeedCard {
                card: pw_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: planeswalker,
            },
            SeedCard {
                card: blk_c,
                owner: P3,
                destination: ObjectDestination::Battlefield { controller: P3 },
                program: blocker_2_2,
            },
        ];
        for (idx, s) in [P0, P1, P2, P3].into_iter().enumerate() {
            cards.extend(filler_library(s, 100 + idx as u64 * 20, 6, &plains));
        }
        let teams = BTreeMap::from([
            (P0, TeamId(0)),
            (P1, TeamId(0)),
            (P2, TeamId(1)),
            (P3, TeamId(1)),
        ]);

        // Start Turn 1 on Team B (P2 & P3) so P2 casts Jace onto battlefield with 4 loyalty;
        // then advance to Turn 2 (Team A: P0 & P1) where P0 casts the Siege with 3 defense protected by P3!
        let mut g = make_game(
            98401,
            vec![P0, P1, P2, P3],
            P2,
            cards,
            vec![atk_battle_c, atk_team_c, atk_pw_c, blk_c],
            30,
            TableVariant::TwoHeadedGiant,
            teams,
            None,
            Step::PrecombatMain,
            &v,
        );
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P2,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, pw_c),
                    payment: None,
                },
            })
            .expect("P2 casts Jace")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(zone_of(&g, pw_c), Some(ObjectZone::Battlefield));
        assert_eq!(
            g.execution()
                .permanent_counter_count(find_card(&g, pw_c), CounterKind::Loyalty),
            4.into()
        );

        // Pass Turn 1 (declining Team B attackers) into Turn 2 PrecombatMain (Team A's turn!)
        for _ in 0..80 {
            let pos = g.turn().unwrap().position();
            if pos.number == 2 && pos.step == Step::PrecombatMain {
                break;
            }
            if let Some(dec) = g.pending_decision() {
                let did = dec.id();
                let chooser = dec.chooser();
                let reply = match dec.frame() {
                    RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                        DecisionReply::DeclareAttackers(vec![])
                    }
                    other => panic!("unexpected Team B turn decision: {other:?}"),
                };
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor: chooser,
                        command: GameCommand::Reply {
                            decision: did,
                            choice: reply,
                        },
                    })
                    .expect("Team B skip attack")
                    .into_state();
            } else {
                g = pass_once(g);
            }
        }
        assert_eq!(g.turn().unwrap().position().number, 2);
        assert_eq!(g.turn().unwrap().position().step, Step::PrecombatMain);

        // P0 casts the Siege Battle from hand -> enters with 3 defense counters, choosing P3 as protector!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, siege_c),
                    payment: None,
                },
            })
            .expect("P0 casts Siege")
            .into_state();
        for _ in 0..20 {
            if let Some(dec) = g.pending_decision() {
                let did = dec.id();
                let chooser = dec.chooser();
                let reply = match dec.frame() {
                    RuleFrame::Checks(CheckDecision::BattleProtector(_)) => {
                        DecisionReply::OpponentChoice(P3)
                    }
                    _ => DecisionReply::EntryChoice(EntryChoice::Opponent(P3)),
                };
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor: chooser,
                        command: GameCommand::Reply {
                            decision: did,
                            choice: reply,
                        },
                    })
                    .expect("choose Siege protector P3")
                    .into_state();
                continue;
            }
            if g.execution().window().entries().is_empty() {
                break;
            }
            g = pass_once(g);
        }
        assert_eq!(zone_of(&g, siege_c), Some(ObjectZone::Battlefield));
        assert_eq!(
            g.execution()
                .permanent_counter_count(find_card(&g, siege_c), CounterKind::Defense),
            3.into()
        );

        // Advance to Turn 2 DeclareAttackers
        g = pass_until_step(g, 2, Step::DeclareAttackers);
        // Both P0 and P1 declare attackers sequentially in 2HG shared combat!
        for _ in 0..2 {
            let dec = g.pending_decision().expect("2HG attacker decision");
            let did = dec.id();
            let chooser = dec.chooser();
            let decls = if chooser == P0 {
                vec![
                    AttackDeclaration {
                        attacker: find_card(&g, atk_battle_c),
                        defender: P3,
                        defending_planeswalker: Some(find_card(&g, siege_c)),
                    },
                    AttackDeclaration {
                        attacker: find_card(&g, atk_team_c),
                        defender: P2,
                        defending_planeswalker: None,
                    },
                ]
            } else {
                vec![AttackDeclaration {
                    attacker: find_card(&g, atk_pw_c),
                    defender: P2,
                    defending_planeswalker: Some(find_card(&g, pw_c)),
                }]
            };
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: chooser,
                    command: GameCommand::Reply {
                        decision: did,
                        choice: DecisionReply::DeclareAttackers(decls),
                    },
                })
                .expect("declare 2HG attackers across Battle + PW + Team")
                .into_state();
        }

        // Advance to Turn 2 DeclareBlockers: P3 cross-team blocks P1's attacker attacking P2's Jace!
        g = pass_until_step(g, 2, Step::DeclareBlockers);
        while let Some(dec) = g.pending_decision() {
            if !matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Blockers(_))) {
                break;
            }
            let did = dec.id();
            let chooser = dec.chooser();
            let decls = if chooser == P3 {
                vec![BlockDeclaration {
                    blocker: find_card(&g, blk_c),
                    attacker: find_card(&g, atk_pw_c),
                }]
            } else {
                vec![]
            };
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: chooser,
                    command: GameCommand::Reply {
                        decision: did,
                        choice: DecisionReply::DeclareBlockers(decls),
                    },
                })
                .expect("2HG cross-team block on teammate's planeswalker attacker")
                .into_state();
        }

        // Resolve combat damage + Siege defeat trigger (choose Take to cast transformed back face!)
        for _ in 0..80 {
            if g.turn().unwrap().position().step == Step::PostcombatMain {
                break;
            }
            if let Some(dec) = g.pending_decision() {
                let did = dec.id();
                let actor = dec.chooser();
                let reply = match dec.frame() {
                    RuleFrame::OptionalEffect(_) => {
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                    }
                    other => panic!("unexpected 2HG combat decision: {other:?}"),
                };
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor,
                        command: GameCommand::Reply {
                            decision: did,
                            choice: reply,
                        },
                    })
                    .expect("accept siege transform cast")
                    .into_state();
                continue;
            }
            g = pass_once(g);
        }

        // Verify ALL THREE simultaneous 2HG combat outcomes:
        // 1) Team B shared life dropped 30 -> 27 from atk_team (3 damage)
        assert_eq!(g.execution().life_total(P2).cloned(), Some(27.into()));
        assert_eq!(g.execution().life_total(P3).cloned(), Some(27.into()));
        // 2) P2's Jace was protected by P3's cross-team blocker -> Jace still at 4 loyalty, P3's Bear died!
        assert_eq!(
            g.execution()
                .permanent_counter_count(find_card(&g, pw_c), CounterKind::Loyalty),
            4.into(),
            "CR 810.7e: P3's cross-team blocker must protect P2's Planeswalker (stays at 4 loyalty)!"
        );
        assert_eq!(zone_of(&g, blk_c), Some(ObjectZone::Graveyard(P3)));
        // 3) Siege Battle defeated (3 damage >= 3 defense) -> exiled & cast transformed as 4/4 Dinosaur!
        assert_eq!(zone_of(&g, siege_c), Some(ObjectZone::Battlefield));
        let eval = g.execution().evaluated_characteristics().expect("eval");
        let back_view = eval.get(find_card(&g, siege_c)).expect("transformed siege");
        assert!(
            back_view.is_creature(),
            "Defeated Siege must cast transformed back face onto battlefield as a 4/4 creature!"
        );
        assert_eq!(pt_of(&g, siege_c), (4.into(), 4.into()));
    });
}

#[test]
fn cluster4_cr800_4a_mid_combat_elimination_cleanup() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let haste_3_3 = compile_face(
            &v,
            "Combat Raider",
            "Creature \u{2014} Human Soldier",
            Some("{2}{R}"),
            Some(("3", "3")),
            None,
            "Haste",
        );
        let bear = bear_prog(&v);
        let plains = plains_prog(&v);

        let atk_p1_a = CardId(1);
        let atk_p1_b = CardId(2);
        let atk_p2 = CardId(3);
        let p1_perm = CardId(4);
        let mut cards = vec![
            SeedCard {
                card: atk_p1_a,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: haste_3_3.clone(),
            },
            SeedCard {
                card: atk_p1_b,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: haste_3_3.clone(),
            },
            SeedCard {
                card: atk_p2,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: haste_3_3,
            },
            SeedCard {
                card: p1_perm,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear,
            },
        ];
        for (idx, s) in [P0, P1, P2, P3].into_iter().enumerate() {
            cards.extend(filler_library(s, 100 + idx as u64 * 20, 6, &plains));
        }

        let mut g = make_game(
            98402,
            vec![P0, P1, P2, P3],
            P0,
            cards,
            vec![atk_p1_a, atk_p1_b, atk_p2, p1_perm],
            40,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        g = pass_until_step(g, 1, Step::DeclareAttackers);
        let did = g.pending_decision().expect("attackers").id();
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::DeclareAttackers(vec![
                        AttackDeclaration {
                            attacker: find_card(&g, atk_p1_a),
                            defender: P1,
                            defending_planeswalker: None,
                        },
                        AttackDeclaration {
                            attacker: find_card(&g, atk_p1_b),
                            defender: P1,
                            defending_planeswalker: None,
                        },
                        AttackDeclaration {
                            attacker: find_card(&g, atk_p2),
                            defender: P2,
                            defending_planeswalker: None,
                        },
                    ]),
                },
            })
            .expect("declare split attackers")
            .into_state();

        // Advance to DeclareBlockers priority/prompt, then P1 concedes mid-combat (CR 800.4a)!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::Concede,
            })
            .expect("CR 800.4a: P1 concedes mid-combat after DeclareAttackers!")
            .into_state();

        // P1's permanents must be gone immediately, and P1 removed from participants!
        assert!(
            !g.execution().window().participants().contains(&P1),
            "CR 800.4a: P1 must leave the game immediately"
        );
        assert!(
            g.execution()
                .window()
                .cards()
                .current_identity(p1_perm)
                .is_none(),
            "CR 800.4a: P1's owned permanents must leave the game immediately"
        );

        // Combat continues cleanly through DeclareBlockers, CombatDamage, and into PostcombatMain!
        for _ in 0..80 {
            if g.turn().unwrap().position().step == Step::PostcombatMain {
                break;
            }
            if let Some(dec) = g.pending_decision() {
                let did = dec.id();
                let actor = dec.chooser();
                assert_ne!(
                    actor, P1,
                    "departed P1 must NEVER be prompted for blockers!"
                );
                let reply = match dec.frame() {
                    RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                        DecisionReply::DeclareBlockers(vec![])
                    }
                    other => panic!("unexpected mid-combat decision after P1 conceded: {other:?}"),
                };
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor,
                        command: GameCommand::Reply {
                            decision: did,
                            choice: reply,
                        },
                    })
                    .expect("reply blockers after P1 conceded")
                    .into_state();
                continue;
            }
            g = pass_once(g);
        }

        assert_eq!(g.turn().unwrap().position().step, Step::PostcombatMain);
        assert_eq!(
            g.execution().life_total(P2).cloned(),
            Some(37.into()),
            "P0's 3/3 attacking P2 must still deal exact 3 combat damage after P1 conceded!"
        );
        assert_eq!(g.execution().life_total(P3).cloned(), Some(40.into()));
        assert_eq!(zone_of(&g, atk_p1_a), Some(ObjectZone::Battlefield));
        assert_eq!(zone_of(&g, atk_p1_b), Some(ObjectZone::Battlefield));
    });
}

#[test]
fn cluster4_battle_defeat_transform_under_roi_and_teferi_restriction() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let haste_3_3 = compile_face(
            &v,
            "Siege Breaker",
            "Creature \u{2014} Human Soldier",
            Some("{2}{R}"),
            Some(("3", "3")),
            None,
            "Haste",
        );
        let teferi = compile_face(
            &v,
            "Teferi, Time Raveler",
            "Legendary Planeswalker \u{2014} Teferi",
            Some("{0}"),
            None,
            Some("4"),
            "Each opponent can cast spells only any time they could cast a sorcery.",
        );
        let siege = compile_siege(
            &v,
            "Invasion of Influence",
            "{0}",
            "3",
            "",
            "Influence Colossus",
            "Creature \u{2014} Dinosaur",
            Some(("5", "5")),
            "",
            Some(vec!["R"]),
        );
        let plains = plains_prog(&v);

        // 4p FFA with CR 801 RoI = 1: P0 is adjacent to P1 & P3, and OUT OF RANGE of P2!
        // - Case A: P2 (OUT OF RANGE of P0) controls Teferi -> P0 CAN cast the transformed Siege during Combat!
        // - Case B: P1 (IN RANGE of P0) controls Teferi -> P0 CANNOT cast the transformed Siege during Combat
        //   (stays in Exile)!
        for (teferi_controller, expect_transformed) in [(P2, true), (P1, false)] {
            let atk_c = CardId(1);
            let siege_c = CardId(2);
            let tef_c = CardId(3);
            let mut cards = vec![
                SeedCard {
                    card: atk_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: haste_3_3.clone(),
                },
                SeedCard {
                    card: siege_c,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: siege.clone(),
                },
                SeedCard {
                    card: tef_c,
                    owner: teferi_controller,
                    destination: ObjectDestination::Hand,
                    program: teferi.clone(),
                },
            ];
            for (idx, s) in [P0, P1, P2, P3].into_iter().enumerate() {
                cards.extend(filler_library(s, 100 + idx as u64 * 20, 10, &plains));
            }

            // Start on `teferi_controller`'s Turn 1 so they cast Teferi onto battlefield with 4 loyalty!
            let mut g = make_game(
                98403 + u64::from(expect_transformed),
                vec![P0, P1, P2, P3],
                teferi_controller,
                cards,
                vec![atk_c],
                40,
                TableVariant::StandardFfa,
                BTreeMap::new(),
                Some(1),
                Step::PrecombatMain,
                &v,
            );
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: teferi_controller,
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&g, tef_c),
                        payment: None,
                    },
                })
                .expect("cast Teferi")
                .into_state();
            g = resolve_stack(g);
            assert_eq!(zone_of(&g, tef_c), Some(ObjectZone::Battlefield));
            assert_eq!(
                g.execution()
                    .permanent_counter_count(find_card(&g, tef_c), CounterKind::Loyalty),
                4.into()
            );

            // Advance until P0's PrecombatMain!
            for _ in 0..200 {
                if g.execution().window().active_player() == P0
                    && g.turn().unwrap().position().step == Step::PrecombatMain
                {
                    break;
                }
                if let Some(dec) = g.pending_decision() {
                    let did = dec.id();
                    let chooser = dec.chooser();
                    let reply = match dec.frame() {
                        RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                            DecisionReply::DeclareAttackers(vec![])
                        }
                        other => panic!("unexpected decision advancing to P0's turn: {other:?}"),
                    };
                    g = g
                        .advance(GameInput {
                            basis: g.basis().clone(),
                            actor: chooser,
                            command: GameCommand::Reply {
                                decision: did,
                                choice: reply,
                            },
                        })
                        .expect("skip non-P0 attack")
                        .into_state();
                } else {
                    g = pass_once(g);
                }
            }
            let p0_turn = g.turn().unwrap().position().number;
            assert_eq!(g.execution().window().active_player(), P0);
            assert_eq!(g.turn().unwrap().position().step, Step::PrecombatMain);

            // P0 casts the Siege Battle from hand -> enters with 3 defense counters, choosing P1 as protector!
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&g, siege_c),
                        payment: None,
                    },
                })
                .expect("P0 casts Siege")
                .into_state();
            for _ in 0..20 {
                if let Some(dec) = g.pending_decision() {
                    let did = dec.id();
                    let chooser = dec.chooser();
                    let reply = match dec.frame() {
                        RuleFrame::Checks(CheckDecision::BattleProtector(_)) => {
                            DecisionReply::OpponentChoice(P1)
                        }
                        _ => DecisionReply::EntryChoice(EntryChoice::Opponent(P1)),
                    };
                    g = g
                        .advance(GameInput {
                            basis: g.basis().clone(),
                            actor: chooser,
                            command: GameCommand::Reply {
                                decision: did,
                                choice: reply,
                            },
                        })
                        .expect("choose Siege protector P1")
                        .into_state();
                    continue;
                }
                if g.execution().window().entries().is_empty() {
                    break;
                }
                g = pass_once(g);
            }
            assert_eq!(zone_of(&g, siege_c), Some(ObjectZone::Battlefield));
            assert_eq!(
                g.execution()
                    .permanent_counter_count(find_card(&g, siege_c), CounterKind::Defense),
                3.into()
            );

            g = pass_until_step(g, p0_turn, Step::DeclareAttackers);
            let did = g.pending_decision().expect("attackers").id();
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: P0,
                    command: GameCommand::Reply {
                        decision: did,
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: find_card(&g, atk_c),
                            defender: P1,
                            defending_planeswalker: Some(find_card(&g, siege_c)),
                        }]),
                    },
                })
                .expect("attack siege")
                .into_state();

            for _ in 0..80 {
                if g.turn().unwrap().position().step == Step::PostcombatMain {
                    break;
                }
                if let Some(dec) = g.pending_decision() {
                    let did = dec.id();
                    let actor = dec.chooser();
                    let reply = match dec.frame() {
                        RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                            DecisionReply::DeclareBlockers(vec![])
                        }
                        RuleFrame::OptionalEffect(_) => {
                            DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                        }
                        other => panic!("unexpected decision: {other:?}"),
                    };
                    g = g
                        .advance(GameInput {
                            basis: g.basis().clone(),
                            actor,
                            command: GameCommand::Reply {
                                decision: did,
                                choice: reply,
                            },
                        })
                        .expect("reply combat/siege")
                        .into_state();
                    continue;
                }
                g = pass_once(g);
            }

            if expect_transformed {
                assert_eq!(
                    zone_of(&g, siege_c),
                    Some(ObjectZone::Battlefield),
                    "CR 801.2: Out-of-range P2's Teferi must NOT block P0 from casting defeated Siege back face!"
                );
                assert_eq!(pt_of(&g, siege_c), (5.into(), 5.into()));
            } else {
                assert_eq!(
                    zone_of(&g, siege_c),
                    Some(ObjectZone::Exile),
                    "CR 310.11b + Teferi: In-range P1's Teferi MUST prevent casting defeated Siege during combat -> stays in Exile!"
                );
            }
        }
    });
}

#[test]
fn cluster4_goad_plus_propaganda_tax_in_3p_ffa() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let propaganda = compile_face(
            &v,
            "Propaganda",
            "Enchantment",
            Some("{2}{U}"),
            None,
            None,
            "Creatures can't attack you unless their controller pays {2} for each creature they control that's attacking you.",
        );
        let goad_spell = compile_face(
            &v,
            "Zero Goad",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Goad target creature.",
        );
        let haste_bear = compile_face(
            &v,
            "Hasty Bear",
            "Creature \u{2014} Bear",
            Some("{1}{R}"),
            Some(("2", "2")),
            None,
            "Haste",
        );
        let plains = plains_prog(&v);

        // Case A: P1 controls Propaganda, P2 goads P0's Hasty Bear, P0 has 0 mana.
        // CR 508.1d + CR 701.38b:
        // - P0 does NOT have to pay Propaganda to attack P1.
        // - Attacking nobody (vec![]) is ILLEGAL (goad requires attacking if able!).
        // - Attacking P2 (the goading player!) IS LEGAL because P1 has an attack cost P0 need not pay!
        let bear_c = CardId(1);
        let prop_c = CardId(2);
        let goad_c = CardId(3);
        let mut cards = vec![
            SeedCard {
                card: bear_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: haste_bear.clone(),
            },
            SeedCard {
                card: prop_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: propaganda,
            },
            SeedCard {
                card: goad_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: goad_spell.clone(),
            },
        ];
        for (idx, s) in [P0, P1, P2].into_iter().enumerate() {
            cards.extend(filler_library(s, 100 + idx as u64 * 20, 6, &plains));
        }

        let mut g = make_game(
            98405,
            vec![P0, P1, P2],
            P0,
            cards,
            vec![bear_c, prop_c],
            40,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        // Pass P0 and P1 so P2 can cast Zero Goad targeting P0's Hasty Bear!
        g = pass_once(g);
        g = pass_once(g);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P2,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, goad_c),
                    target: TargetRef::Object(find_card(&g, bear_c)),
                    payment: spend(&[]),
                },
            })
            .expect("P2 goads P0's bear")
            .into_state();
        g = resolve_stack(g);

        g = pass_until_step(g, 1, Step::DeclareAttackers);
        let did = g.pending_decision().expect("goaded attackers").id();

        // 1) Declaring 0 attackers MUST BE REJECTED (goaded creature must attack if able!)
        let err_none = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::DeclareAttackers(vec![]),
                },
            })
            .expect_err(
                "CR 701.38b: goaded creature MUST attack if able (cannot declare 0 attackers)!",
            );
        assert!(matches!(
            err_none,
            GameError::Effect(EffectError::Combat(_))
        ));

        // 2) Attacking P2 (the goading player) MUST BE ACCEPTED because attacking P1 requires paying
        //    Propaganda tax (CR 508.1d)!
        let g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: find_card(&g, bear_c),
                        defender: P2,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .expect("CR 508.1d + 701.38b: attacking goading player P2 MUST be legal when P1 has Propaganda tax!")
            .into_state();
        assert_eq!(g.turn().unwrap().position().step, Step::DeclareAttackers);

        // Case B (Control): WITHOUT Propaganda on P1, attacking P2 MUST BE REJECTED while attacking P1 IS LEGAL!
        let bear_b = CardId(10);
        let goad_b = CardId(11);
        let mut cards_b = vec![
            SeedCard {
                card: bear_b,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: haste_bear,
            },
            SeedCard {
                card: goad_b,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: goad_spell,
            },
        ];
        for (idx, s) in [P0, P1, P2].into_iter().enumerate() {
            cards_b.extend(filler_library(s, 100 + idx as u64 * 20, 6, &plains));
        }

        let mut gb = make_game(
            98406,
            vec![P0, P1, P2],
            P0,
            cards_b,
            vec![bear_b],
            40,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        gb = pass_once(gb);
        gb = pass_once(gb);
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P2,
                command: GameCommand::CastPaid {
                    spell: find_card(&gb, goad_b),
                    target: TargetRef::Object(find_card(&gb, bear_b)),
                    payment: spend(&[]),
                },
            })
            .expect("P2 goads bear without Propaganda")
            .into_state();
        gb = resolve_stack(gb);
        gb = pass_until_step(gb, 1, Step::DeclareAttackers);
        let did_b = gb.pending_decision().expect("goaded attackers B").id();

        let err_p2 = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did_b,
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: find_card(&gb, bear_b),
                        defender: P2,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .expect_err("CR 701.38b: WITHOUT Propaganda, goaded creature MUST NOT attack goading player P2!");
        assert!(matches!(err_p2, GameError::Effect(EffectError::Combat(_))));

        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: did_b,
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: find_card(&gb, bear_b),
                        defender: P1,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .expect("CR 701.38b: attacking P1 MUST be legal!")
            .into_state();
        assert_eq!(gb.turn().unwrap().position().step, Step::DeclareAttackers);
    });
}

#[test]
fn cluster4_cr801_curse_of_exhaustion_controller_change_detaches_and_unblocks() {
    with_large_stack(|| {
        // 4p FFA with CR 801 Range of Influence = 1:
        // Seat ring: P0 -- P1 -- P2 -- P3 -- P0.
        // P1 (in range of P0) enchants P0 with Curse of Exhaustion -> P0 casts 1st spell OK,
        // 2nd spell is REJECTED with SpellCastLimitReached.
        // Then P2 (in range of P1, OUT OF RANGE of P0!) casts a Flash control-changing Aura
        // targeting Curse of Exhaustion -> Curse's controller changes to out-of-range P2 ->
        // under CR 801.8 + 704.5m SBA, Curse immediately moves to P1's graveyard (and under
        // CR 801.10 cannot restrict P0!), so P0 immediately casts their 2nd spell and it SUCCEEDS!
        let v = matrix_vocab();
        let curse_of_exhaustion = compile_face(
            &v,
            "Curse of Exhaustion",
            "Enchantment \u{2014} Aura Curse",
            Some("{0}"),
            None,
            None,
            "Flash\nEnchant player\nEnchanted player can't cast more than one spell each turn.",
        );
        let steal_permanent = compile_face(
            &v,
            "Flash Confiscate",
            "Enchantment \u{2014} Aura",
            Some("{0}"),
            None,
            None,
            "Flash\nEnchant permanent\nYou control enchanted permanent.",
        );
        let zero_ping = compile_face(
            &v,
            "Zero Salve",
            "Instant",
            Some("{0}"),
            None,
            None,
            "You gain 1 life.",
        );
        let plains = plains_prog(&v);

        let curse_c = CardId(1);
        let steal_c = CardId(2);
        let sp1_c = CardId(3);
        let sp2_c = CardId(4);
        let mut cards = vec![
            SeedCard {
                card: curse_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: curse_of_exhaustion,
            },
            SeedCard {
                card: steal_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: steal_permanent,
            },
            SeedCard {
                card: sp1_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: zero_ping.clone(),
            },
            SeedCard {
                card: sp2_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: zero_ping,
            },
        ];
        for (idx, s) in [P0, P1, P2, P3].into_iter().enumerate() {
            cards.extend(filler_library(s, 100 + idx as u64 * 20, 6, &plains));
        }

        let mut g = make_game(
            98407,
            vec![P0, P1, P2, P3],
            P0,
            cards,
            vec![],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            Some(1),
            Step::PrecombatMain,
            &v,
        );

        // Pass priority P0 -> P1; P1 casts Flash Curse of Exhaustion targeting P0 (in range!).
        g = pass_once(g);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, curse_c),
                    target: TargetRef::Player(P0),
                    payment: spend(&[]),
                },
            })
            .expect("in-range P1 casts Curse of Exhaustion on P0")
            .into_state();
        g = resolve_stack(g);
        let curse_oid = find_card(&g, curse_c);
        assert_eq!(zone_of(&g, curse_c), Some(ObjectZone::Battlefield));

        // P0 casts 1st spell -> succeeds (life 20 -> 21).
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, sp1_c),
                    payment: None,
                },
            })
            .expect("P0 casts 1st spell under Curse of Exhaustion")
            .into_state();
        g = resolve_stack(g);
        assert_eq!(g.execution().life_total(P0).cloned(), Some(21.into()));

        // P0 tries to cast 2nd spell -> REJECTED with SpellCastLimitReached!
        let err = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, sp2_c),
                    payment: None,
                },
            })
            .expect_err("Curse of Exhaustion controlled by in-range P1 MUST block P0's 2nd spell!");
        assert!(
            matches!(err, GameError::Effect(EffectError::SpellCastLimitReached)),
            "expected SpellCastLimitReached, got {err:?}"
        );

        // Pass priority P0 -> P1 -> P2; out-of-range P2 casts Flash Confiscate targeting P1's
        // Curse of Exhaustion (P1 IS within P2's RoI = 1!).
        g = pass_once(g);
        g = pass_once(g);
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P2,
                command: GameCommand::CastPaid {
                    spell: find_card(&g, steal_c),
                    target: TargetRef::Object(curse_oid),
                    payment: spend(&[]),
                },
            })
            .expect("P2 casts Flash Confiscate targeting in-range P1's Curse of Exhaustion")
            .into_state();
        g = resolve_stack(g);

        // CR 801.8 + 704.5m: Curse of Exhaustion is now controlled by P2, who is OUT OF RANGE of
        // enchanted player P0 -> SBA puts Curse of Exhaustion into P1's graveyard (and Flash
        // Confiscate then falls off into P2's graveyard)!
        assert_eq!(
            zone_of(&g, curse_c),
            Some(ObjectZone::Graveyard(P1)),
            "CR 801.8 + 704.5m: Curse of Exhaustion controlled by out-of-range P2 MUST detach to P1's graveyard!"
        );
        assert_eq!(
            zone_of(&g, steal_c),
            Some(ObjectZone::Graveyard(P2)),
            "Flash Confiscate must follow Curse of Exhaustion to P2's graveyard via SBA!"
        );

        // P0 can now immediately cast the 2nd spell and gain 1 life (21 -> 22)!
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&g, sp2_c),
                    payment: None,
                },
            })
            .expect(
                "CR 801.8 + 801.10: once Curse detaches/leaves range, P0's 2nd spell MUST SUCCEED!",
            )
            .into_state();
        g = resolve_stack(g);
        assert_eq!(g.execution().life_total(P0).cloned(), Some(22.into()));
    });
}

#[test]
fn cluster4_2hg_team_aware_enchant_opponent_creature_and_equipment_roi_sba() {
    with_large_stack(|| {
        let v = matrix_vocab();
        let opp_aura = compile_face(
            &v,
            "Foe Shackles",
            "Enchantment \u{2014} Aura",
            Some("{0}"),
            None,
            None,
            "Enchant creature an opponent controls\nEnchanted creature gets -1/-1.",
        );
        let steal_creature = compile_face(
            &v,
            "Flash Control Magic",
            "Enchantment \u{2014} Aura",
            Some("{0}"),
            None,
            None,
            "Flash\nEnchant creature\nYou control enchanted creature.",
        );
        let bear = compile_face(
            &v,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            None,
            "",
        );
        let plains = plains_prog(&v);

        // Part A: 2HG 2v2 (`Team 0 = {P0, P1}`, `Team 1 = {P2, P3}`):
        // 1) P0 CANNOT cast "Enchant creature an opponent controls" targeting teammate P1's Bear.
        // 2) P0 CAN cast it targeting opponent P2's Bear -> Bear becomes 1/1.
        // 3) Teammate P1 casts Flash Control Magic on P2's Bear -> Bear becomes controlled by
        //    P0's teammate P1 -> CR 704.5m SBA immediately moves P0's Aura to P0's graveyard and
        //    the Bear returns to 2/2!
        let mut teams = BTreeMap::new();
        teams.insert(P0, TeamId(0));
        teams.insert(P1, TeamId(0));
        teams.insert(P2, TeamId(1));
        teams.insert(P3, TeamId(1));

        let aura_c = CardId(1);
        let steal_c = CardId(2);
        let p1_bear_c = CardId(3);
        let p2_bear_c = CardId(4);
        let mut cards_a = vec![
            SeedCard {
                card: aura_c,
                owner: P0,
                destination: ObjectDestination::Hand,
                program: opp_aura,
            },
            SeedCard {
                card: steal_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: steal_creature,
            },
            SeedCard {
                card: p1_bear_c,
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear.clone(),
            },
            SeedCard {
                card: p2_bear_c,
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: bear.clone(),
            },
        ];
        for (idx, s) in [P0, P1, P2, P3].into_iter().enumerate() {
            cards_a.extend(filler_library(s, 100 + idx as u64 * 20, 6, &plains));
        }

        let mut ga = make_game(
            98408,
            vec![P0, P1, P2, P3],
            P0,
            cards_a,
            vec![p1_bear_c, p2_bear_c],
            30,
            TableVariant::TwoHeadedGiant,
            teams,
            None,
            Step::PrecombatMain,
            &v,
        );
        let p1_bear_oid = find_card(&ga, p1_bear_c);
        let p2_bear_oid = find_card(&ga, p2_bear_c);

        // 1) Targeting teammate P1's creature MUST be rejected!
        let err_teammate = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&ga, aura_c),
                    target: TargetRef::Object(p1_bear_oid),
                    payment: spend(&[]),
                },
            })
            .expect_err(
                "2HG: 'Enchant creature an opponent controls' MUST reject teammate P1's creature!",
            );
        assert!(
            matches!(err_teammate, GameError::Effect(_)),
            "expected EffectError rejecting teammate target, got {err_teammate:?}"
        );

        // 2) Targeting opponent P2's creature succeeds -> becomes 1/1.
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P0,
                command: GameCommand::CastPaid {
                    spell: find_card(&ga, aura_c),
                    target: TargetRef::Object(p2_bear_oid),
                    payment: spend(&[]),
                },
            })
            .expect("2HG: P0 casts Foe Shackles on opponent P2's Bear")
            .into_state();
        ga = resolve_stack(ga);
        assert_eq!(zone_of(&ga, aura_c), Some(ObjectZone::Battlefield));
        assert_eq!(pt_of(&ga, p2_bear_c), (1.into(), 1.into()));

        // 3) Teammate P1 casts Flash Control Magic on P2's Bear -> Bear is now controlled by
        //    teammate P1 -> Foe Shackles MUST detach to P0's graveyard via CR 704.5m SBA!
        ga = pass_once(ga);
        ga = ga
            .advance(GameInput {
                basis: ga.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: find_card(&ga, steal_c),
                    target: TargetRef::Object(p2_bear_oid),
                    payment: spend(&[]),
                },
            })
            .expect("2HG: teammate P1 steals opponent P2's enchanted Bear")
            .into_state();
        ga = resolve_stack(ga);
        assert_eq!(
            zone_of(&ga, aura_c),
            Some(ObjectZone::Graveyard(P0)),
            "2HG + CR 704.5m: once teammate P1 controls the enchanted creature, P0's 'Enchant creature an opponent controls' Aura MUST move to P0's graveyard!"
        );
        assert_eq!(
            pt_of(&ga, p2_bear_c),
            (2.into(), 2.into()),
            "Bear must return to 2/2 after Foe Shackles detaches!"
        );

        // Part B: 4p FFA CR 801.8 Equipment detachment when Equipment's controller changes to an
        // out-of-range seat (P0 -> P1 in range stays attached -> P2 out of range of P0 detaches!).
        let equipment = compile_face(
            &v,
            "Zero Greaves",
            "Artifact \u{2014} Equipment",
            Some("{0}"),
            None,
            None,
            "Equipped creature gets +2/+2.\nEquip {0}",
        );
        let equip_ab_id = equipment.activated.first().expect("Equip ability").id;
        let steal_perm = compile_face(
            &v,
            "Flash Confiscate",
            "Enchantment \u{2014} Aura",
            Some("{0}"),
            None,
            None,
            "Flash\nEnchant permanent\nYou control enchanted permanent.",
        );

        let eq_c = CardId(10);
        let bear_b_c = CardId(11);
        let steal1_c = CardId(12);
        let steal2_c = CardId(13);
        let mut cards_b = vec![
            SeedCard {
                card: eq_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: equipment,
            },
            SeedCard {
                card: bear_b_c,
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: bear,
            },
            SeedCard {
                card: steal1_c,
                owner: P1,
                destination: ObjectDestination::Hand,
                program: steal_perm.clone(),
            },
            SeedCard {
                card: steal2_c,
                owner: P2,
                destination: ObjectDestination::Hand,
                program: steal_perm,
            },
        ];
        for (idx, s) in [P0, P1, P2, P3].into_iter().enumerate() {
            cards_b.extend(filler_library(s, 100 + idx as u64 * 20, 6, &plains));
        }

        let mut gb = make_game(
            98409,
            vec![P0, P1, P2, P3],
            P0,
            cards_b,
            vec![eq_c, bear_b_c],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            Some(1),
            Step::PrecombatMain,
            &v,
        );
        let eq_oid = find_card(&gb, eq_c);
        let bear_b_oid = find_card(&gb, bear_b_c);

        // P0 equips their Bear -> Bear becomes 4/4.
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P0,
                command: GameCommand::ActivateAbility {
                    source: eq_oid,
                    ability: equip_ab_id,
                    target: TargetRef::Object(bear_b_oid),
                    payment: Some(spend(&[])),
                },
            })
            .expect("P0 equips Bear")
            .into_state();
        gb = resolve_stack(gb);
        assert_eq!(pt_of(&gb, bear_b_c), (4.into(), 4.into()));
        assert_eq!(
            gb.execution().attached_to(eq_oid),
            Some(TargetRef::Object(bear_b_oid))
        );

        // P1 (distance 1 from P0 — IN RANGE!) steals Equipment -> Equipment stays attached (4/4)!
        gb = pass_once(gb);
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: find_card(&gb, steal1_c),
                    target: TargetRef::Object(eq_oid),
                    payment: spend(&[]),
                },
            })
            .expect("in-range P1 steals Equipment")
            .into_state();
        gb = resolve_stack(gb);
        assert_eq!(
            gb.execution().attached_to(eq_oid),
            Some(TargetRef::Object(bear_b_oid)),
            "CR 801.9: Equipment controlled by in-range P1 must STAY attached to P0's Bear!"
        );
        assert_eq!(pt_of(&gb, bear_b_c), (4.into(), 4.into()));

        // Now P2 (distance 1 from P1, distance 2 from P0 — OUT OF RANGE of Bear!) steals
        // Equipment from P1 -> CR 801.9 + 704.5n SBA MUST detach Equipment cleanly!
        gb = pass_once(gb);
        gb = pass_once(gb);
        gb = gb
            .advance(GameInput {
                basis: gb.basis().clone(),
                actor: P2,
                command: GameCommand::CastPaid {
                    spell: find_card(&gb, steal2_c),
                    target: TargetRef::Object(eq_oid),
                    payment: spend(&[]),
                },
            })
            .expect("P2 steals Equipment from in-range P1")
            .into_state();
        gb = resolve_stack(gb);
        assert_eq!(
            zone_of(&gb, eq_c),
            Some(ObjectZone::Battlefield),
            "Equipment remains on the battlefield under P2's control after detaching!"
        );
        let eval_eq = gb.execution().evaluated_characteristics().expect("eval eq");
        assert_eq!(
            eval_eq.get(eq_oid).and_then(|v| v.controller),
            Some(P2),
            "P2 must control the Equipment after Flash Confiscate resolves!"
        );
        assert_eq!(
            gb.execution().attached_to(eq_oid),
            None,
            "CR 801.9 + 704.5n: Equipment controlled by out-of-range P2 MUST detach from P0's Bear!"
        );
        assert_eq!(
            pt_of(&gb, bear_b_c),
            (2.into(), 2.into()),
            "Bear must drop back 4/4 -> 2/2 after Equipment detaches!"
        );
    });
}

/// A tentative replacement can have its own decisions. The chosen branch
/// may itself require a decision before the triggering input can commit.
fn game_with_draw_replacement(body: Vec<spellwake_engine::program::Instruction>) -> GameState {
    draw_replacement_game(
        body,
        P0,
        spellwake_engine::program::AffectedPlayers::One(
            spellwake_engine::program::ResolvingPlayer::Controller,
        ),
        false,
        None,
    )
}

fn draw_replacement_game(
    body: Vec<spellwake_engine::program::Instruction>,
    controller: SeatId,
    affected: spellwake_engine::program::AffectedPlayers,
    team: bool,
    spell: Option<Program>,
) -> GameState {
    use spellwake_engine::{
        characteristics::{
            ReplaceableEvent, StaticAbilityId, StaticContinuousAbility, StaticReplacementAction,
        },
        program::{BodyTarget, ExecutableBody},
    };
    let v = matrix_vocab();
    let mut enchantment = compile_face(&v, "Replace", "Enchantment", Some("{1}"), None, None, "");
    enchantment.continuous = Some(Box::new(StaticContinuousAbility::EventReplacement {
        id: StaticAbilityId(1),
        event: ReplaceableEvent::Draw { player: affected },
        condition: None,
        action: StaticReplacementAction::ReplaceWithBody {
            optional: false,
            body: Box::new(ExecutableBody::new(BodyTarget::None, body)),
        },
    }));
    let draw = spell.unwrap_or_else(|| {
        compile_face(
            &v,
            "Cantrip",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Draw a card.",
        )
    });
    let mut seeds = vec![
        SeedCard {
            card: CardId(1),
            owner: controller,
            destination: ObjectDestination::Battlefield { controller },
            program: enchantment,
        },
        SeedCard {
            card: CardId(2),
            owner: P0,
            destination: ObjectDestination::Hand,
            program: draw,
        },
    ];
    let plains = compile_face(
        &v,
        "Plains",
        "Basic Land \u{2014} Plains",
        None,
        None,
        None,
        "",
    );
    seeds.extend(filler_library(P0, 200, 10, &plains));
    seeds.extend(filler_library(P1, 300, 10, &plains));
    if team {
        seeds.extend(filler_library(P2, 400, 10, &plains));
        seeds.extend(filler_library(P3, 500, 10, &plains));
        return make_game(
            984154,
            vec![P0, P1, P2, P3],
            P0,
            seeds,
            vec![CardId(1)],
            30,
            TableVariant::TwoHeadedGiant,
            BTreeMap::from([
                (P0, TeamId(0)),
                (P1, TeamId(0)),
                (P2, TeamId(1)),
                (P3, TeamId(1)),
            ]),
            None,
            Step::PrecombatMain,
            &v,
        );
    }
    make_game(
        984153,
        vec![P0, P1],
        P0,
        seeds,
        vec![CardId(1)],
        20,
        TableVariant::StandardFfa,
        BTreeMap::new(),
        None,
        Step::PrecombatMain,
        &v,
    )
}

#[test]
fn replacement_choices_suspend_replay_and_commit_only_the_selected_branch() {
    with_large_stack(|| {
        use spellwake_engine::{
            program::{BodyTarget, ExecutableBody, Instruction, ResolvingPlayer, ValueExpr},
            toolbox::{
                AdjustLifeSpec, LifeOp, PlayerSelector, PromptChoiceReply, PromptChoiceSpec,
                ResolvedPromptDomain,
            },
        };
        let actor = ResolvingPlayer::Controller;
        let gain = |amount: i64| {
            Instruction::AdjustLife(Box::new(AdjustLifeSpec::new(
                PlayerSelector::Resolving(actor),
                LifeOp::Gain(ValueExpr::Literal(amount.into())),
            )))
        };
        let branch = |options: &[(i64, &str)]| {
            Instruction::PromptChoice(Box::new(PromptChoiceSpec::choose_option(
                actor,
                options
                    .iter()
                    .map(|&(n, label)| {
                        (
                            label.to_owned(),
                            ExecutableBody::new(BodyTarget::None, vec![gain(n)]),
                        )
                    })
                    .collect(),
            )))
        };
        let game = game_with_draw_replacement(vec![
            gain(1),
            branch(&[(2, "Two"), (3, "Three")]),
            branch(&[(5, "Five"), (7, "Seven")]),
        ]);
        let cast = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&game, CardId(2)),
                    payment: None,
                },
            })
            .unwrap()
            .into_state();
        let waiting = pass_once(pass_once(cast));
        let reply = |state: &GameState, actor, index, expected: &str| {
            let pending = state.pending_decision().unwrap();
            let RuleFrame::PromptChoice(frame) = pending.frame() else {
                panic!("missing replacement choice")
            };
            let ResolvedPromptDomain::Options { labels, .. } = &frame.domain else {
                panic!("missing branches")
            };
            assert_eq!(labels[1], expected);
            state.advance(GameInput {
                basis: state.basis().clone(),
                actor,
                command: GameCommand::Reply {
                    decision: pending.id(),
                    choice: DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![index])),
                },
            })
        };
        assert!(matches!(
            reply(&waiting, P1, 1, "Three"),
            Err(GameError::WrongChooser)
        ));
        assert!(reply(&waiting, P0, 2, "Three").is_err());
        assert_eq!(waiting.execution().life_total(P0), Some(&20.into()));
        let second = reply(&waiting, P0, 1, "Three").unwrap().into_state();
        assert_eq!(second.execution().life_total(P0), Some(&20.into()));
        assert_ne!(
            second.pending_decision().unwrap().id(),
            waiting.pending_decision().unwrap().id()
        );
        let end = reply(&second, P0, 1, "Seven").unwrap().into_state();
        assert_eq!(end.execution().life_total(P0), Some(&31.into()));
        assert_eq!(end.execution().window().cards().library(P0).len(), 10);
        let alternate = reply(&second, P0, 0, "Seven").unwrap().into_state();
        assert_eq!(alternate.execution().life_total(P0), Some(&29.into()));
    });
}

#[test]
fn inline_options_bind_original_indices_and_replay_random_draw_once() {
    with_large_stack(|| {
        use spellwake_engine::{
            program::{
                BodyTarget, DynamicModalCount, ExecutableBody, Instruction, ResolvingPlayer,
                ValueExpr,
            },
            shuffle::EntropyTape,
            toolbox::{
                AdjustLifeSpec, LifeOp, PlayerSelector, PromptChoiceReply, PromptChoiceSpec,
                PromptDomain, ResolvedPromptDomain,
            },
        };
        let actor = ResolvingPlayer::Controller;
        let options = |dynamic, secret| {
            let mut spec = PromptChoiceSpec::choose_option(
                actor,
                [1i64, 2, 4, 8]
                    .into_iter()
                    .map(|n| {
                        let gain = Instruction::AdjustLife(Box::new(AdjustLifeSpec::new(
                            PlayerSelector::Resolving(actor),
                            LifeOp::Gain(ValueExpr::Literal(n.into())),
                        )));
                        (
                            n.to_string(),
                            ExecutableBody::new(BodyTarget::None, vec![gain]),
                        )
                    })
                    .collect(),
            );
            let PromptDomain::Options {
                exclude_used_on_source,
                dynamic_count,
                secret: private,
                ..
            } = &mut spec.domain
            else {
                unreachable!()
            };
            *exclude_used_on_source = true;
            *dynamic_count = Some(Box::new(dynamic));
            *private = secret;
            Instruction::PromptChoice(Box::new(spec))
        };
        let game = game_with_draw_replacement(vec![
            options(DynamicModalCount::Random(1), false),
            options(
                DynamicModalCount::ExactExpr(ValueExpr::Literal(2.into())),
                true,
            ),
        ])
        .with_entropy(EntropyTape::new(vec![1]));
        let cast = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(&game, CardId(2)),
                    payment: None,
                },
            })
            .unwrap()
            .into_state();
        let waiting = pass_once(pass_once(cast));
        let pending = waiting.pending_decision().expect("second choice");
        let RuleFrame::PromptChoice(frame) = pending.frame() else {
            panic!("expected player choice")
        };
        let ResolvedPromptDomain::Options {
            labels, min, max, ..
        } = &frame.domain
        else {
            panic!("expected available branches")
        };
        assert_eq!(labels, &["1", "4", "8"]);
        assert_eq!((*min, *max), (2, 2));
        assert_eq!(waiting.entropy().unwrap().position(), 0);
        let reply = |indices| {
            waiting.advance(GameInput {
                basis: waiting.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: pending.id(),
                    choice: DecisionReply::PromptChoice(PromptChoiceReply::Options(indices)),
                },
            })
        };
        assert!(reply(vec![0]).is_err());
        assert!(reply(vec![1, 1]).is_err());
        assert!(reply(vec![1, 3]).is_err());
        let end = reply(vec![2, 1]).unwrap().into_state();
        assert_eq!(end.execution().life_total(P0), Some(&34.into()));
        assert_eq!(end.entropy().unwrap().position(), 1);
    });
}

#[test]
fn inline_search_suspends_before_spending_entropy_or_disclosing_the_selected_card() {
    use spellwake_engine::{
        effects::LibraryTopReply,
        program::{Instruction, LibrarySearch, ResolvingPlayer, ValueExpr},
        shuffle::EntropyTape,
        toolbox::{AdjustLifeSpec, LifeOp, PlayerSelector},
    };
    with_large_stack(|| {
        for reveal in [false, true] {
            let mut filter = LibrarySearch::any_to_hand(std::num::NonZeroU8::MIN);
            filter.reveal = reveal;
            let game = game_with_draw_replacement(vec![
                Instruction::AdjustLife(Box::new(AdjustLifeSpec::new(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    LifeOp::Gain(ValueExpr::Literal(1.into())),
                ))),
                Instruction::SearchLibrary {
                    filter: Box::new(filter),
                },
            ])
            .with_entropy(EntropyTape::new(vec![0; 128]));
            let cast = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&game, CardId(2)),
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            let waiting = pass_once(pass_once(cast));
            let pending = waiting.pending_decision().unwrap();
            let RuleFrame::LibraryTop(frame) = pending.frame() else {
                panic!("expected replacement search")
            };
            let library = game.execution().window().cards().library(P0);
            assert_eq!(frame.chooser(), P0);
            assert_eq!(frame.eligible_results(), library);
            assert!(frame.requires_search_result());
            let selected = *library.last().unwrap();
            let card = game
                .execution()
                .window()
                .cards()
                .get(selected)
                .unwrap()
                .card_id()
                .unwrap();
            let answer = |actor, selected| {
                waiting.advance(GameInput {
                    basis: waiting.basis().clone(),
                    actor,
                    command: GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::LibraryTop(LibraryTopReply::Search { selected }),
                    },
                })
            };
            assert!(matches!(
                answer(P1, Some(selected)),
                Err(GameError::WrongChooser)
            ));
            assert!(answer(P0, None).is_err());
            assert!(answer(P0, Some(find_card(&game, CardId(300)))).is_err());
            assert_eq!(waiting.execution().life_total(P0), Some(&20.into()));
            assert_eq!(waiting.entropy(), game.entropy());
            assert!(waiting.search_reveal().is_none());
            let transition = answer(P0, Some(selected)).unwrap();
            assert_eq!(transition.shuffle_journal().len(), 1);
            let end = transition.state();
            assert_eq!(end.execution().life_total(P0), Some(&21.into()));
            assert_eq!(zone_of(end, card), Some(ObjectZone::Hand(P0)));
            assert_ne!(find_card(end, card), selected);
            assert_eq!(
                end.execution().window().cards().library(P0).len() + 1,
                library.len()
            );
            assert_ne!(end.entropy(), waiting.entropy());
            assert_eq!(
                end.search_reveal().map(|(card, _)| card.id()),
                reveal.then_some(selected)
            );
        }
    });
}

#[test]
fn teammate_draw_replacement_distinguishes_opponents_from_other_players() {
    use spellwake_engine::{
        program::{AffectedPlayers, Instruction, ResolvingPlayer},
        toolbox::{
            PlayerSelector, PromptChoiceReply, PromptChoiceSpec, PromptDomain, ResolvedPromptDomain,
        },
    };
    with_large_stack(|| {
        for (event, group, expected) in [
            (
                AffectedPlayers::EachOpponent,
                AffectedPlayers::EachPlayer,
                vec![],
            ),
            (
                AffectedPlayers::EachOtherPlayer,
                AffectedPlayers::EachOpponent,
                vec![P2, P3],
            ),
            (
                AffectedPlayers::EachOtherPlayer,
                AffectedPlayers::EachOtherPlayer,
                vec![P0, P2, P3],
            ),
            (
                AffectedPlayers::EachOtherPlayer,
                AffectedPlayers::OpponentsOf(ResolvingPlayer::UniqueRelatedPlayer),
                vec![P2, P3],
            ),
            (
                AffectedPlayers::EachOtherPlayer,
                AffectedPlayers::EachPlayerExcept(ResolvingPlayer::UniqueRelatedPlayer),
                vec![P1, P2, P3],
            ),
        ] {
            let prompt = PromptChoiceSpec::choose_value(
                ResolvingPlayer::Controller,
                PromptDomain::Players {
                    selector: PlayerSelector::Group(group),
                    min: 1,
                    max: 1,
                    random: false,
                    append_to: None,
                },
            );
            let game = draw_replacement_game(
                vec![Instruction::PromptChoice(Box::new(prompt))],
                P1,
                event,
                true,
                None,
            );
            let library_len = game.execution().window().cards().library(P0).len();
            let mut waiting = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&game, CardId(2)),
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            while waiting.pending_decision().is_none()
                && !waiting.execution().window().entries().is_empty()
            {
                waiting = pass_once(waiting);
            }
            if expected.is_empty() {
                assert!(waiting.pending_decision().is_none());
                assert_eq!(
                    waiting.execution().window().cards().library(P0).len(),
                    library_len - 1
                );
                continue;
            }
            let pending = waiting
                .pending_decision()
                .expect("teammate should replace the draw");
            let RuleFrame::PromptChoice(frame) = pending.frame() else {
                panic!("missing player decision")
            };
            assert_eq!(frame.chooser(), P1);
            let ResolvedPromptDomain::Players { candidates, .. } = &frame.domain else {
                panic!("missing player candidates")
            };
            assert_eq!(candidates, &expected);
            for seat in [P0, P1, P2, P3] {
                let response = waiting.advance(GameInput {
                    basis: waiting.basis().clone(),
                    actor: P1,
                    command: GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::PromptChoice(PromptChoiceReply::Players(vec![seat])),
                    },
                });
                assert_eq!(response.is_ok(), expected.contains(&seat));
                if let Ok(transition) = response {
                    assert_eq!(
                        transition
                            .state()
                            .execution()
                            .window()
                            .cards()
                            .library(P0)
                            .len(),
                        library_len
                    );
                }
            }
        }
    });
}

#[test]
fn die_results_beyond_byte_pages_and_roll_limits_are_reachable_in_stack_and_replacement_bodies() {
    use spellwake_engine::{
        program::{
            BodyTarget, DieRollBand, DieRollMode, ExecutableBody, Instruction, ResolvingPlayer,
            ValueExpr,
        },
        shuffle::EntropyTape,
        toolbox::{
            AdjustLifeSpec, LifeOp, MutatePlayerSpec, PlayerMutation, PlayerSelector,
            PromptChoiceReply, RandomEventOp, ResolvedPromptDomain,
        },
    };
    with_large_stack(|| {
        let actor = PlayerSelector::Resolving(ResolvingPlayer::Controller);
        for inline in [true, false] {
            for count in [65, 257] {
                let roll = Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    actor.clone(),
                    PlayerMutation::RandomEvent(RandomEventOp::RollDie {
                        sides: std::num::NonZeroU16::new(6).unwrap(),
                        count: ValueExpr::Literal(RulesInteger::from_usize(count)),
                        mode: DieRollMode::ChooseOne,
                        bonus: Some(ValueExpr::literal(1)),
                        bands: vec![DieRollBand {
                            min: 7,
                            max: 7,
                            roll_again: None,
                            roll_again_times: 0,
                            body: ExecutableBody::new(
                                BodyTarget::None,
                                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::new(
                                    actor.clone(),
                                    LifeOp::Gain(ValueExpr::literal(5)),
                                )))],
                            ),
                        }],
                    }),
                )));
                let start = if inline {
                    game_with_draw_replacement(vec![roll])
                } else {
                    let spell = spellwake_engine::effects::Program::instant(
                        spellwake_engine::mana::ManaCost::free(),
                        ExecutableBody::new(BodyTarget::None, vec![roll]),
                    );
                    make_game(
                        984155,
                        vec![P0, P1],
                        P0,
                        vec![SeedCard {
                            card: CardId(2),
                            owner: P0,
                            destination: ObjectDestination::Hand,
                            program: spell,
                        }],
                        vec![],
                        20,
                        TableVariant::StandardFfa,
                        BTreeMap::new(),
                        None,
                        Step::PrecombatMain,
                        &matrix_vocab(),
                    )
                };
                let mut words = vec![0; count];
                words[count - 1] = 5;
                let start = start.with_entropy(EntropyTape::new(words));
                let cast = start
                    .advance(GameInput {
                        basis: start.basis().clone(),
                        actor: P0,
                        command: GameCommand::CastUntargeted {
                            spell: find_card(&start, CardId(2)),
                            payment: None,
                        },
                    })
                    .unwrap()
                    .into_state();
                let mut game = pass_once(pass_once(cast));
                for page in 0..if count > 255 { 2 } else { 1 } {
                    let pending = game.pending_decision().expect("choose one die");
                    let labels = match pending.frame() {
                        RuleFrame::OptionIndex(frame) if !inline => frame.labels(),
                        RuleFrame::PromptChoice(frame) if inline => {
                            let ResolvedPromptDomain::Options { labels, .. } = &frame.domain else {
                                panic!("expected list")
                            };
                            labels.as_slice()
                        }
                        _ => panic!("wrong roll decision"),
                    };
                    if count > 255 && page == 0 {
                        assert_eq!(labels.len(), 129);
                    } else {
                        assert_eq!(labels.last().map(String::as_str), Some("Result: 6"));
                    }
                    let answer = |index| {
                        game.advance(GameInput {
                            basis: game.basis().clone(),
                            actor: P0,
                            command: GameCommand::Reply {
                                decision: pending.id(),
                                choice: if inline {
                                    DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![
                                        index,
                                    ]))
                                } else {
                                    DecisionReply::OptionIndex(index)
                                },
                            },
                        })
                    };
                    assert!(answer(u8::MAX).is_err());
                    game = answer(u8::try_from(labels.len() - 1).unwrap())
                        .unwrap()
                        .into_state();
                }
                assert!(game.pending_decision().is_none());
                assert_eq!(game.entropy().unwrap().position(), count);
                assert_eq!(game.execution().life_total(P0), Some(&25.into()));
            }
        }
    });
}

#[test]
fn extra_die_costs_commit_the_entire_batch_or_spend_nothing() {
    use spellwake_engine::{
        activated::ExtraActivationCost,
        occurrence::{RulesOccurrence, RulesRecord},
        shuffle::EntropyTape,
    };
    with_large_stack(|| {
        let mut spell = compile_face(
            &matrix_vocab(),
            "Cantrip",
            "Instant",
            Some("{0}"),
            None,
            None,
            "Draw a card.",
        );
        spell.extra_cast_costs.push(ExtraActivationCost::RollDie {
            sides: std::num::NonZeroU8::new(6).unwrap(),
            count: std::num::NonZeroU8::new(65).unwrap(),
        });
        let start = make_game(
            984156,
            vec![P0, P1],
            P0,
            vec![SeedCard {
                card: CardId(2),
                owner: P0,
                destination: ObjectDestination::Hand,
                program: spell,
            }],
            vec![],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &matrix_vocab(),
        );
        let attempt = |game: &GameState| {
            game.advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: find_card(game, CardId(2)),
                    payment: None,
                },
            })
        };
        let short = start.clone().with_entropy(EntropyTape::new(vec![0; 64]));
        assert!(attempt(&short).is_err());
        assert_eq!(short.entropy().unwrap().position(), 0);
        assert_eq!(zone_of(&short, CardId(2)), Some(ObjectZone::Hand(P0)));
        let mut words = vec![0; 65];
        words[64] = 5;
        let ready = start.with_entropy(EntropyTape::new(words));
        let cast = attempt(&ready).unwrap();
        let mut results = vec![];
        for record in &cast.rules_journal().records {
            if let RulesRecord::Event(event) = record {
                for occurrence in &event.occurrences {
                    if let RulesOccurrence::DieRolled {
                        player,
                        sides,
                        result,
                    } = occurrence.value
                    {
                        assert_eq!((player, sides), (P0, 6));
                        results.push(result);
                    }
                }
            }
        }
        let mut expected = vec![1; 65];
        expected[64] = 6;
        assert_eq!(results, expected);
        let state = cast.into_state();
        assert_eq!(state.entropy().unwrap().position(), 65);
        assert_eq!(zone_of(&state, CardId(2)), Some(ObjectZone::Stack));
    })
}

#[test]
fn coin_totals_continue_beyond_256_and_mixed_results_wait_for_the_player() {
    use spellwake_engine::{
        occurrence::{RulesOccurrence, RulesRecord},
        program::{
            BodyTarget, CoinFlipMode, ExecutableBody, Instruction, ResolvingPlayer, ValueExpr,
        },
        shuffle::EntropyTape,
        toolbox::{MutatePlayerSpec, PlayerMutation, PlayerSelector, RandomEventOp},
    };
    with_large_stack(|| {
        let vocab = matrix_vocab();
        let play = |mode, words, thumbs: u64| {
            let flips = Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                PlayerMutation::RandomEvent(RandomEventOp::FlipCoins {
                    mode,
                    win_body: None,
                    lose_body: None,
                    lose_destination: None,
                }),
            )));
            let mut cards = vec![SeedCard {
                card: CardId(1),
                owner: P0,
                destination: ObjectDestination::Hand,
                program: Program::instant(
                    spellwake_engine::mana::ManaCost::free(),
                    ExecutableBody::new(BodyTarget::None, vec![flips]),
                ),
            }];
            let mut order = vec![];
            let lens = compile_face(
                &vocab,
                "Coin Lens",
                "Artifact",
                Some("{2}"),
                None,
                None,
                "If you would flip a coin, instead flip two coins and ignore one.",
            );
            for i in 0..thumbs {
                order.push(CardId(2 + i));
                cards.push(SeedCard {
                    card: CardId(2 + i),
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: lens.clone(),
                });
            }
            let base = make_game(
                984157,
                vec![P0, P1],
                P0,
                cards,
                order,
                20,
                TableVariant::StandardFfa,
                BTreeMap::new(),
                None,
                Step::PrecombatMain,
                &vocab,
            )
            .with_entropy(EntropyTape::new(words));
            let cast = base
                .advance(GameInput {
                    basis: base.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&base, CardId(1)),
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            let ready = pass_once(cast);
            ready
                .advance(GameInput {
                    basis: ready.basis().clone(),
                    actor: P1,
                    command: GameCommand::Pass,
                })
                .unwrap()
        };
        let outcomes = |transition: &spellwake_engine::game::NativeCandidate| {
            let mut outcomes = vec![];
            for record in &transition.rules_journal().records {
                if let RulesRecord::Event(event) = record {
                    for row in &event.occurrences {
                        if let RulesOccurrence::CoinFlipped { player, won } = row.value {
                            assert_eq!(player, P0);
                            outcomes.push(won);
                        }
                    }
                }
            }
            outcomes
        };
        for mode in [
            CoinFlipMode::Count(ValueExpr::literal(257)),
            CoinFlipMode::UntilLose,
        ] {
            let mut words = vec![1; 257];
            words[256] = 0;
            let resolved = play(mode, words, 0);
            assert_eq!(resolved.state().entropy().unwrap().position(), 257);
            let mut expected = vec![true; 257];
            expected[256] = false;
            assert_eq!(outcomes(&resolved), expected);
        }
        let mut words = vec![0; 64];
        words[31] = 1;
        let offered = play(CoinFlipMode::UntilLose, words, 5);
        assert!(outcomes(&offered).is_empty());
        let state = offered.state();
        let choice = state.pending_decision().unwrap();
        assert!(matches!(choice.frame(), RuleFrame::OptionIndex(_)));
        let answer = |index| {
            state.advance(GameInput {
                basis: state.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: choice.id(),
                    choice: DecisionReply::OptionIndex(index),
                },
            })
        };
        assert!(answer(2).is_err());
        let keep_loss = answer(1).unwrap();
        assert_eq!(outcomes(&keep_loss), vec![false]);
        assert_eq!(keep_loss.state().entropy().unwrap().position(), 32);
        let keep_win = answer(0).unwrap();
        assert_eq!(outcomes(&keep_win), vec![true, false]);
        assert_eq!(keep_win.state().entropy().unwrap().position(), 64);
        assert_eq!(state.entropy().unwrap().position(), 32);
    })
}

#[test]
fn replacement_randomness_continues_from_the_previous_instruction() {
    use spellwake_engine::{
        program::{
            AffectedPlayers, BodyTarget, CoinFlipMode, DynamicModalCount, ExecutableBody,
            Instruction, ResolvingPlayer, ValueExpr,
        },
        shuffle::EntropyTape,
        toolbox::{
            AdjustLifeSpec, DrawCardsSpec, LifeOp, MutatePlayerSpec, PlayerMutation,
            PlayerSelector, PromptChoiceSpec, PromptDomain, RandomEventOp,
        },
    };
    with_large_stack(|| {
        let actor = ResolvingPlayer::Controller;
        let you = PlayerSelector::Resolving(actor);
        let flip = Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
            you.clone(),
            PlayerMutation::RandomEvent(RandomEventOp::FlipCoins {
                mode: CoinFlipMode::Single,
                win_body: None,
                lose_body: None,
                lose_destination: None,
            }),
        )));
        let draw = Instruction::DrawCards(Box::new(DrawCardsSpec::simple(
            you.clone(),
            ValueExpr::literal(1),
        )));
        let spell = Program::instant(
            spellwake_engine::mana::ManaCost::free(),
            ExecutableBody::new(BodyTarget::None, vec![flip, draw]),
        );
        let mut options = PromptChoiceSpec::choose_option(
            actor,
            [1i64, 7]
                .into_iter()
                .map(|n| {
                    let gain = Instruction::AdjustLife(Box::new(AdjustLifeSpec::new(
                        you.clone(),
                        LifeOp::Gain(ValueExpr::Literal(n.into())),
                    )));
                    (
                        n.to_string(),
                        ExecutableBody::new(BodyTarget::None, vec![gain]),
                    )
                })
                .collect(),
        );
        let PromptDomain::Options { dynamic_count, .. } = &mut options.domain else {
            unreachable!()
        };
        *dynamic_count = Some(Box::new(DynamicModalCount::Random(1)));
        let start = draw_replacement_game(
            vec![Instruction::PromptChoice(Box::new(options))],
            P0,
            AffectedPlayers::One(actor),
            false,
            Some(spell),
        );
        for (words, life) in [(vec![0, 1], 27i64), (vec![1, 0], 21)] {
            let base = start.clone().with_entropy(EntropyTape::new(words));
            let cast = base
                .advance(GameInput {
                    basis: base.basis().clone(),
                    actor: P0,
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&base, CardId(2)),
                        payment: None,
                    },
                })
                .unwrap()
                .into_state();
            let ready = pass_once(cast);
            let end = pass_once(ready);
            assert!(end.pending_decision().is_none());
            assert_eq!(end.entropy().unwrap().position(), 2);
            assert_eq!(
                end.execution().life_total(P0),
                Some(&RulesInteger::from(life))
            );
            assert_eq!(end.execution().window().cards().library(P0).len(), 10);
        }
    });
}

#[test]
fn mana_damage_uses_the_live_tape_and_redeclaration_retains_random_results() {
    use spellwake_engine::{
        game::AttackManaId,
        mana::{
            ManaAbility, ManaAbilityId, ManaAbilityRef, ManaOutput, ManaOutputModifier,
            ManaSideEffect,
        },
        shuffle::EntropyTape,
    };
    with_large_stack(|| {
        let v = matrix_vocab();
        let tax = compile_face(
            &v,
            "Toll",
            "Enchantment",
            Some("{2}{U}"),
            None,
            None,
            "Creatures can't attack you unless their controller pays {2} for each creature they control that's attacking you.",
        );
        let attacker = compile_face(
            &v,
            "Hasty Bear",
            "Creature — Bear",
            Some("{1}{R}"),
            Some(("2", "2")),
            None,
            "Haste",
        );
        let mut roller = compile_face(
            &v,
            "Rolling Wizard",
            "Creature — Wizard",
            Some("{3}{R}"),
            Some(("1", "1")),
            None,
            "If this creature would deal damage to a permanent or player, it deals that much damage plus the result of a six-sided die roll to that permanent or player instead.",
        );
        let output = ManaOutput::Fixed([(ManaType::Colourless, 1.into())].into());
        let ability = |output| ManaAbility {
            id: ManaAbilityId(0),
            output,
        };
        roller.printed_keywords.insert(KeywordAbility::Haste);
        roller.mana.push(ability(output.clone().with_modifier(
            ManaOutputModifier::SideEffect(ManaSideEffect::DamageController(1.into())),
        )));
        let plain = Program::land(Default::default(), vec![ability(output)]);
        let card = |n, owner, program| SeedCard {
            card: CardId(n),
            owner,
            destination: ObjectDestination::Battlefield { controller: owner },
            program,
        };
        let base = make_game(
            984158,
            vec![P0, P1],
            P0,
            vec![
                card(1, P0, attacker),
                card(2, P1, tax),
                card(3, P0, roller),
                card(4, P0, plain),
            ],
            vec![CardId(1), CardId(2), CardId(3), CardId(4)],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        let tap = |state: &GameState, n| {
            state.advance(GameInput {
                basis: state.basis().clone(),
                actor: P0,
                command: GameCommand::ActivateMana {
                    source: find_card(state, CardId(n)),
                    ability: ManaAbilityRef::Printed(ManaAbilityId(0)),
                },
            })
        };
        let reply = |state: &GameState, choice| {
            state.advance(GameInput {
                basis: state.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: state.pending_decision().unwrap().id(),
                    choice,
                },
            })
        };
        let dry = base.clone().with_entropy(EntropyTape::new(vec![]));
        assert!(matches!(
            tap(&dry, 3),
            Err(GameError::Effect(EffectError::Window(
                spellwake_engine::stack_window::StackWindowError::Objects(
                    spellwake_engine::object_identity::ObjectIdentityError::Entropy(
                        spellwake_engine::shuffle::EntropyError::Exhausted
                    )
                )
            )))
        ));
        assert_eq!(dry.entropy().unwrap().position(), 0);
        assert_eq!(dry.execution().mana(P0, ManaType::Colourless), 0.into());
        let base = base.with_entropy(EntropyTape::new(vec![4]));
        let direct = tap(&base, 3).unwrap().into_state();
        assert_eq!(direct.execution().life_total(P0), Some(&14.into()));
        assert_eq!(direct.entropy().unwrap().position(), 1);
        let declare = pass_until_step(base, 1, Step::DeclareAttackers);
        let payment = reply(
            &declare,
            DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                attacker: find_card(&declare, CardId(1)),
                defender: P1,
                defending_planeswalker: None,
            }]),
        )
        .unwrap()
        .into_state();
        let first = tap(&payment, 3).unwrap().into_state();
        let second = tap(&first, 4).unwrap().into_state();
        assert_eq!(
            second
                .attack_mana_choices()
                .map(|a| a.reversible)
                .collect::<Vec<_>>(),
            vec![false, true]
        );
        assert!(
            reply(
                &second,
                DecisionReply::RedeclareReversingMana(vec![AttackManaId(0)])
            )
            .is_err()
        );
        for choice in [
            DecisionReply::RedeclareAttackers,
            DecisionReply::RedeclareReversingMana(vec![AttackManaId(1)]),
        ] {
            let reset = reply(&second, choice).unwrap().into_state();
            assert_eq!(reset.execution().life_total(P0), Some(&14.into()));
            assert_eq!(reset.execution().mana(P0, ManaType::Colourless), 1.into());
            assert_eq!(reset.entropy().unwrap().position(), 1);
            assert!(reset.attack_mana_choices().next().is_none());
            assert!(tap(&reset, 3).is_err());
        }
    });
}

#[test]
fn as_enters_land_roll_replays_once_before_the_actual_move() {
    use spellwake_engine::{
        occurrence::{RulesOccurrence, RulesRecord},
        program::{
            AsEntersSpec, BodyTarget, DieRollBand, DieRollMode, ExecutableBody, Instruction,
            ProgramKind, ResolvingPlayer, ValueExpr,
        },
        shuffle::EntropyTape,
        toolbox::{
            AdjustLifeSpec, LifeOp, MutatePlayerSpec, PlayerMutation, PlayerSelector, RandomEventOp,
        },
    };
    with_large_stack(|| {
        let v = matrix_vocab();
        let mut land = plains_prog(&v);
        let ProgramKind::Permanent(definition) = &mut land.kind else {
            unreachable!()
        };
        let you = PlayerSelector::Resolving(ResolvingPlayer::Controller);
        let gain = Instruction::AdjustLife(Box::new(AdjustLifeSpec::new(
            you.clone(),
            LifeOp::Gain(ValueExpr::literal(2)),
        )));
        let roll = Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
            you,
            PlayerMutation::RandomEvent(RandomEventOp::RollDie {
                sides: std::num::NonZeroU16::new(6).unwrap(),
                count: ValueExpr::literal(1),
                mode: DieRollMode::Sum,
                bonus: None,
                bands: vec![DieRollBand {
                    min: 5,
                    max: 6,
                    body: ExecutableBody::new(BodyTarget::None, vec![gain]),
                    roll_again: None,
                    roll_again_times: 0,
                }],
            }),
        )));
        definition.as_enters_body = Some(Box::new(AsEntersSpec {
            body: Box::new(ExecutableBody::new(BodyTarget::None, vec![roll])),
            require_condition: None,
            fallback_dest: None,
        }));
        let base = make_game(
            984159,
            vec![P0, P1],
            P0,
            vec![SeedCard {
                card: CardId(1),
                owner: P0,
                destination: ObjectDestination::Hand,
                program: land,
            }],
            vec![],
            20,
            TableVariant::StandardFfa,
            BTreeMap::new(),
            None,
            Step::PrecombatMain,
            &v,
        );
        let play = |game: &GameState| {
            game.advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::PlayLand {
                    land: find_card(game, CardId(1)),
                },
            })
        };
        let dry = base.clone().with_entropy(EntropyTape::new(vec![]));
        assert!(play(&dry).is_err());
        assert_eq!(zone_of(&dry, CardId(1)), Some(ObjectZone::Hand(P0)));
        for (word, expected) in [(1u64, 20i64), (4, 22)] {
            let start = base.clone().with_entropy(EntropyTape::new(vec![word]));
            let resolved = play(&start).unwrap();
            let replay = play(&start).unwrap();
            assert_eq!(resolved.rules_journal(), replay.rules_journal());
            assert_eq!(
                zone_of(resolved.state(), CardId(1)),
                Some(ObjectZone::Battlefield)
            );
            assert_eq!(resolved.state().entropy().unwrap().position(), 1);
            assert_eq!(
                resolved.state().execution().life_total(P0),
                Some(&RulesInteger::from(expected))
            );
            let mut order = vec![];
            for record in &resolved.rules_journal().records {
                if let RulesRecord::Event(event) = record {
                    for occurrence in &event.occurrences {
                        match &occurrence.value {
                            RulesOccurrence::DieRolled {
                                player,
                                sides,
                                result,
                            } => {
                                assert_eq!(
                                    (*player, *sides, u64::from(*result)),
                                    (P0, 6, word + 1)
                                );
                                order.push("roll");
                            }
                            RulesOccurrence::ZoneChange(_) => order.push("move"),
                            _ => {}
                        }
                    }
                }
            }
            assert_eq!(order, vec!["roll", "move"]);
        }
    });
}
