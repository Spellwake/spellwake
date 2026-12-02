//! Automated 32,155-card runtime execution fuzzer.
//!
//! Seeds every compiled card in the Scryfall corpus into a live `GameState`
//! (in hand, on the battlefield, and in the graveyard), exercises characteristic
//! evaluation, mana activation, land play / spell cast, activated abilities,
//! and priority/trigger progression, and catches every engine panic or
//! `EffectError::InconsistentProgram`.

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    characteristics::CardType,
    combat::CombatRules,
    effects::{EffectError, SeedCard},
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState},
    land::BasicLandType,
    mana::{
        CastingPayment, FloatingMana, ManaAbilityRef, ManaCost, ManaOutput, ManaOutputModifier,
        ManaPayment, ManaSideEffect, ManaSpend, ManaType,
    },
    object_identity::{CardId, ObjectDestination, ObjectZone},
    priority::SeatId,
    program::{Program, ProgramKind},
    setup::GameSeed,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

use super::compile_v2_with_inventory;

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn pay_for_cost(cost: &ManaCost) -> ManaPayment {
    let mut spends: Vec<ManaSpend> = cost
        .required
        .iter()
        .filter(|(_, amt)| amt.is_positive())
        .map(|(&mana_type, amt)| ManaSpend {
            mana_type,
            amount: amt.clone(),
        })
        .collect();
    if cost.generic.is_positive() {
        if let Some(existing) = spends
            .iter_mut()
            .find(|s| s.mana_type == ManaType::Colourless)
        {
            existing.amount = existing.amount.plus(&cost.generic);
        } else {
            spends.push(ManaSpend {
                mana_type: ManaType::Colourless,
                amount: cost.generic.clone(),
            });
        }
    }
    ManaPayment {
        spend: spends,
        ..Default::default()
    }
}

fn try_cmd(game: &GameState, actor: SeatId, command: GameCommand) -> Result<GameState, GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .map(|cand| cand.into_state())
}

fn is_inconsistent(err: &GameError) -> bool {
    matches!(err, GameError::Effect(EffectError::InconsistentProgram))
}

fn total_mana(game: &GameState, seat: SeatId) -> spellwake_contracts::RulesInteger {
    [
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
        ManaType::Colourless,
    ]
    .into_iter()
    .fold(spellwake_contracts::RulesInteger::from(0), |acc, mt| {
        acc.plus(&game.execution().mana(seat, mt))
    })
}

fn check_mana_semantic_effects(
    before: &GameState,
    after: &GameState,
    output: &ManaOutput,
    issues: &mut Vec<(&'static str, String)>,
) {
    let mut cursor = output;
    let mut expected_damage = false;
    let mut expected_life_gain = false;
    let mut expected_pay_life = false;
    let mut pays_mana = false;
    while let ManaOutput::Modified { modifier, output } = cursor {
        match modifier {
            ManaOutputModifier::SideEffect(ManaSideEffect::DamageController(_)) => {
                expected_damage = true;
            }
            ManaOutputModifier::SideEffect(ManaSideEffect::GainLife(_)) => {
                expected_life_gain = true;
            }
            ManaOutputModifier::PayLife(_) => {
                expected_pay_life = true;
            }
            ManaOutputModifier::PayMana(_) => {
                pays_mana = true;
            }
            _ => {}
        }
        cursor = output;
    }
    let before_life = before
        .execution()
        .life_total(ALICE)
        .cloned()
        .unwrap_or_else(|| 20.into());
    let after_life = after
        .execution()
        .life_total(ALICE)
        .cloned()
        .unwrap_or_else(|| 20.into());

    // PayLife is a cost paid immediately even when a ManaColor prompt is pending.
    if expected_pay_life && !expected_life_gain && after_life >= before_life {
        issues.push((
            "semantic:mana-pay-life-not-deducted",
            format!("before={before_life:?} after={after_life:?}"),
        ));
    }
    if after.pending_decision().is_none() {
        if expected_damage && !expected_life_gain && after_life >= before_life {
            issues.push((
                "semantic:mana-damage-not-applied",
                format!("before={before_life:?} after={after_life:?}"),
            ));
        }
        if expected_life_gain && !expected_damage && !expected_pay_life && after_life <= before_life
        {
            issues.push((
                "semantic:mana-life-gain-not-applied",
                format!("before={before_life:?} after={after_life:?}"),
            ));
        }
        if let ManaOutput::Fixed(bundle) = cursor
            && !bundle.is_empty()
        {
            let mana_added = if pays_mana {
                bundle.keys().any(|&mt| {
                    after.execution().mana(ALICE, mt) > before.execution().mana(ALICE, mt)
                })
            } else {
                total_mana(after, ALICE) > total_mana(before, ALICE)
            };
            if !mana_added {
                issues.push((
                    "semantic:fixed-mana-not-added",
                    format!(
                        "before={:?} after={:?}",
                        total_mana(before, ALICE),
                        total_mana(after, ALICE)
                    ),
                ));
            }
        }
    }
}

struct FuzzFixtures {
    vocab: Arc<spellwake_contracts::creature_types::CreatureTypeVocabulary>,
    names: Arc<NameRules>,
    context: GameContext,
    bear_prog: Program,
    forest_prog: Program,
    swamp_prog: Program,
    filler_prog: Program,
}

fn fuzz_single_card(program: &Program, fx: &FuzzFixtures) -> Vec<(&'static str, String)> {
    let vocab = &fx.vocab;
    let names = &fx.names;
    let context = &fx.context;
    let bear_prog = &fx.bear_prog;
    let forest_prog = &fx.forest_prog;
    let swamp_prog = &fx.swamp_prog;
    let filler_prog = &fx.filler_prog;
    let mut issues = Vec::new();
    let is_permanent = program.permanent().is_some();

    let mut cards = vec![
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: program.clone(),
        },
        SeedCard {
            card: CardId(3),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: program.clone(),
        },
        SeedCard {
            card: CardId(4),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: bear_prog.clone(),
        },
        SeedCard {
            card: CardId(5),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: bear_prog.clone(),
        },
        SeedCard {
            card: CardId(6),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: forest_prog.clone(),
        },
        SeedCard {
            card: CardId(7),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: swamp_prog.clone(),
        },
        SeedCard {
            card: CardId(8),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: filler_prog.clone(),
        },
    ];
    let mut battlefield_order = vec![CardId(4), CardId(5), CardId(6), CardId(7)];
    if is_permanent {
        cards.insert(
            1,
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: program.clone(),
            },
        );
        battlefield_order.insert(0, CardId(2));
    }
    for i in 0..4u64 {
        cards.push(SeedCard {
            card: CardId(100 + i),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: filler_prog.clone(),
        });
        cards.push(SeedCard {
            card: CardId(200 + i),
            owner: BOB,
            destination: ObjectDestination::LibraryBottom,
            program: filler_prog.clone(),
        });
    }

    let mana = [
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
        ManaType::Colourless,
    ]
    .into_iter()
    .map(|mana_type| FloatingMana {
        player: ALICE,
        mana_type,
        amount: 20.into(),
    })
    .collect();

    let init = GameState::initialize_scheduled(
        GameId(1),
        context.clone(),
        GameSeed::with_uniform_life(
            vec![ALICE, BOB],
            ALICE,
            cards,
            battlefield_order,
            mana,
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocab.clone(),
            names.clone(),
        ),
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    );
    let game = match init {
        Ok(cand) => cand.into_state(),
        Err(err) => {
            if is_inconsistent(&err) {
                issues.push(("init:inconsistent", format!("{err:?}")));
            }
            return issues;
        }
    };

    // 1. Evaluate characteristics across Hand, Battlefield, and Graveyard.
    if let Err(err) = game.execution().current_characteristics(
        game.execution()
            .window()
            .cards()
            .current_identity(CardId(1))
            .expect("card 1"),
    ) {
        issues.push(("eval-hand:error", format!("{err:?}")));
    }

    // 2. Exercise mana abilities and activated abilities on the battlefield copy.
    if is_permanent
        && let Some(bf_id) = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(2))
    {
        if let Ok(Some(view)) = game.execution().current_characteristics(bf_id) {
            for mana_ref in view.mana_abilities().into_iter().take(2) {
                match try_cmd(
                    &game,
                    ALICE,
                    GameCommand::ActivateMana {
                        source: bf_id,
                        ability: mana_ref,
                    },
                ) {
                    Ok(after) => {
                        if let ManaAbilityRef::Printed(mid) = mana_ref
                            && let Some(ma) = program.mana.iter().find(|m| m.id == mid)
                        {
                            check_mana_semantic_effects(&game, &after, &ma.output, &mut issues);
                        }
                    }
                    Err(err) if is_inconsistent(&err) => {
                        issues.push(("activate-mana:inconsistent", format!("{err:?}")));
                    }
                    Err(_) => {}
                }
            }
        }
        for act in program.activated.iter().take(2) {
            if let Err(err) = try_cmd(
                &game,
                ALICE,
                GameCommand::ActivateAbility {
                    source: bf_id,
                    ability: act.id,
                    target: TargetRef::Player(BOB),
                    payment: None,
                },
            ) && is_inconsistent(&err)
            {
                issues.push(("activate-ability:inconsistent", format!("{err:?}")));
            }
        }
    }

    // 3. Play land or cast from hand (Card 1) paying its printed mana cost, then pass priority
    //    for both players so the spell actually resolves on the stack.
    if let Some(hand_id) = game
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
    {
        let printed_cost = match &program.kind {
            ProgramKind::Permanent(perm) => perm.casting_cost.as_ref(),
            ProgramKind::Spell(spell) => Some(&spell.cost),
        };
        let payment = CastingPayment {
            mana: printed_cost.map(pay_for_cost),
            ..Default::default()
        };
        let bob_bear = game
            .execution()
            .window()
            .cards()
            .current_identity(CardId(5));
        let step_res = if program.has_type(CardType::Land) {
            try_cmd(&game, ALICE, GameCommand::PlayLand { land: hand_id })
        } else {
            let candidates = [
                None,
                bob_bear.map(TargetRef::Object),
                Some(TargetRef::Player(BOB)),
            ];
            let mut last_res = Err(GameError::Effect(EffectError::IllegalTarget));
            for target in candidates {
                let res = try_cmd(
                    &game,
                    ALICE,
                    GameCommand::CastWithResources {
                        spell: hand_id,
                        target,
                        payment: payment.clone(),
                    },
                );
                if res.is_ok() || res.as_ref().is_err_and(is_inconsistent) {
                    last_res = res;
                    break;
                }
                last_res = res;
            }
            last_res
        };
        match step_res {
            Ok(mut next) => {
                if program.has_type(CardType::Land)
                    && next.pending_decision().is_none()
                    && next
                        .execution()
                        .window()
                        .cards()
                        .current_identity(CardId(1))
                        .and_then(|id| next.execution().window().cards().get(id))
                        .is_some_and(|obj| obj.zone() == ObjectZone::Hand(ALICE))
                {
                    issues.push((
                        "semantic:play-land-stayed-in-hand",
                        "land remained in hand after PlayLand".to_string(),
                    ));
                }
                // Pass priority for Alice and Bob so the cast spell resolves.
                for actor in [ALICE, BOB] {
                    if next.pending_decision().is_some() {
                        break;
                    }
                    match try_cmd(&next, actor, GameCommand::Pass) {
                        Ok(advanced) => next = advanced,
                        Err(err) => {
                            if is_inconsistent(&err) {
                                issues.push(("post-cast-pass:inconsistent", format!("{err:?}")));
                            }
                            break;
                        }
                    }
                }
            }
            Err(err) => {
                if is_inconsistent(&err) {
                    issues.push(("play-or-cast:inconsistent", format!("{err:?}")));
                }
            }
        }
    }

    issues
}

#[test]
#[ignore = "uses saved dated Scryfall bulk corpus and creature vocabulary"]
fn v2_lowering_corpus_runtime_fuzz() {
    let (inventory, vocabulary, _registry) = crate::keyword_creatures::tests::current_catalogue();
    let vocab = vocabulary.clone();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "corpus-runtime-fuzz".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "corpus-runtime-fuzz-v1".into(),
        "corpus-runtime-fuzz".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");

    let fx = FuzzFixtures {
        vocab,
        names,
        context,
        bear_prog: Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
        forest_prog: Program::land(BTreeSet::from([BasicLandType::Forest.land_type()]), vec![]),
        swamp_prog: Program::land(BTreeSet::from([BasicLandType::Swamp.land_type()]), vec![]),
        filler_prog: Program::artifact(None, vec![]),
    };

    let limit: usize = std::env::var("FUZZ_LIMIT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(usize::MAX);
    let filter_names: Vec<String> = std::env::var("FUZZ_FILTER")
        .map(|v| {
            v.split('|')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let mut tested = 0usize;
    let mut panic_buckets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut issue_buckets: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();
    let mut total_panics = 0usize;
    let mut total_inconsistent = 0usize;

    for card in inventory
        .cards
        .iter()
        .filter(|c| c.required_by_base_formats)
    {
        if !filter_names.is_empty() && !filter_names.iter().any(|n| n == &card.name) {
            continue;
        }
        if tested >= limit {
            break;
        }
        let Ok(program) = compile_v2_with_inventory(card, Some(inventory), &vocabulary, true)
        else {
            continue;
        };
        tested += 1;

        let res = catch_unwind(AssertUnwindSafe(|| fuzz_single_card(&program, &fx)));
        match res {
            Ok(issues) => {
                for (kind, _detail) in issues {
                    total_inconsistent += 1;
                    let entry = issue_buckets.entry(kind).or_default();
                    if entry.len() < 10 {
                        entry.push(card.name.clone());
                    }
                }
            }
            Err(payload) => {
                total_panics += 1;
                let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = payload.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "unknown panic".to_string()
                };
                let key: String = msg.chars().take(120).collect();
                let entry = panic_buckets.entry(key).or_default();
                if entry.len() < 8 {
                    entry.push(card.name.clone());
                }
            }
        }
    }

    eprintln!("=== V2 LOWERING CORPUS RUNTIME FUZZER ===");
    eprintln!("Compiled cards fuzzed: {tested}");
    eprintln!("Total panics:          {total_panics}");
    eprintln!("Total Inconsistent:    {total_inconsistent}");
    if !panic_buckets.is_empty() {
        eprintln!("--- Panic Buckets ---");
        for (msg, samples) in &panic_buckets {
            eprintln!("  [{:>3}+] {msg}", samples.len());
            eprintln!("        samples: {}", samples.join(", "));
        }
    }
    if !issue_buckets.is_empty() {
        eprintln!("--- InconsistentProgram Buckets ---");
        for (kind, samples) in &issue_buckets {
            eprintln!("  [{:>3}+] {kind}", samples.len());
            eprintln!("        samples: {}", samples.join(", "));
        }
    }
    assert_eq!(total_panics, 0, "corpus runtime fuzzer encountered panics");
}
