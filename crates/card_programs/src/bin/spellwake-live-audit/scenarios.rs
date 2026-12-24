//! Alternate legal windows for spells the neutral main phase cannot exercise.
use super::*;

pub(super) const FREE_CAST: CardId = CardId(100);
const RESPONSE: CardId = CardId(101);
// A suspended permanent card exercises both the card-type and time-counter predicates.
const SUSPEND_FIXTURE: &str = "durkwood baloth";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Scene {
    #[default]
    Ordinary,
    Diverse,
    Free,
    Respond(SeatId, &'static str),
    Activate,
    Upkeep,
    Ante,
    Outnumbered,
    HitPlayer,
    Flashback,
    SecondSpell,
    Skirmish,
    BlockWithWall,
    AfterDamage,
    Postcombat,
    Suspend,
    Printings,
    Loyalty,
    Resolve(&'static str),
    Block(SeatId),
    Combat(SeatId),
    Late(Step),
}

impl Scene {
    pub(super) fn before_state_checks(
        self,
        game: &mut GameState,
        fixtures: &SandboxPrograms,
    ) -> Result<(), GameError> {
        // A directly seeded planeswalker never entered. Give it the printed
        // loyalty before the first state-based action can put it in a graveyard.
        if self == Self::Loyalty {
            let loyalty = fixtures
                .planeswalker
                .printed_loyalty
                .as_ref()
                .ok_or(GameError::Effect(EffectError::InvalidSetup))?;
            for card in [CardId(7), CardId(18)] {
                let id = find_card_object(game, card)
                    .ok_or(GameError::Effect(EffectError::InvalidSetup))?;
                game.seed_permanent_counter(
                    id,
                    spellwake_engine::effects::CounterKind::Loyalty,
                    loyalty.clone(),
                )?;
            }
        }
        Ok(())
    }

    pub(super) fn active(self) -> SeatId {
        match self {
            Self::Upkeep
            | Self::Flashback
            | Self::SecondSpell
            | Self::Skirmish
            | Self::BlockWithWall
            | Self::AfterDamage
            | Self::Postcombat => BOB,
            Self::Respond(seat, _) | Self::Combat(seat) | Self::Block(seat) => seat,
            _ => ALICE,
        }
    }
    pub(super) fn step(self) -> Step {
        match self {
            Self::Upkeep => Step::Upkeep,
            Self::Combat(_)
            | Self::Block(_)
            | Self::Skirmish
            | Self::BlockWithWall
            | Self::AfterDamage
            | Self::Postcombat => Step::DeclareAttackers,
            Self::Late(s) => s,
            _ => Step::PrecombatMain,
        }
    }
    pub(super) fn add(self, cards: &mut Vec<SeedCard>, fixtures: &SandboxPrograms) {
        let mut add = |id: CardId, owner: SeatId, destination: ObjectDestination, name: &str| {
            if let Some(program) = fixtures.conjures.get(name) {
                cards.push(SeedCard {
                    card: id,
                    owner,
                    destination,
                    program: (**program).clone(),
                });
            }
        };
        match self {
            Self::Ordinary | Self::Upkeep | Self::Late(_) | Self::Loyalty => return,
            Self::Suspend => {
                add(RESPONSE, ALICE, ObjectDestination::Hand, SUSPEND_FIXTURE);
                return;
            }
            Self::Printings => {
                // Model specific printed versions. The ordinary inventory projects
                // Oracle text and does not retain these physical printing facts.
                use spellwake_engine::program::BorderColor;
                for (card, name) in [
                    (RESPONSE, "knight of the hokey pokey"),
                    (CardId(102), "willbender"),
                ] {
                    let Some(mut program) = fixtures.conjures.get(name).map(|p| (**p).clone())
                    else {
                        continue;
                    };
                    if card == RESPONSE {
                        program
                            .printing_metadata
                            .get_or_insert_default()
                            .border_color = Some(BorderColor::Silver);
                    } else {
                        program
                            .extended_printing_metadata
                            .get_or_insert_default()
                            .has_reminder_text = true;
                    }
                    cards.push(SeedCard {
                        card,
                        owner: BOB,
                        destination: ObjectDestination::Battlefield { controller: BOB },
                        program,
                    });
                }
                return;
            }
            Self::Ante => {
                add(RESPONSE, BOB, ObjectDestination::Ante, "forest");
                return;
            }
            Self::Outnumbered => {
                add(
                    RESPONSE,
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    "grizzly bears",
                );
                add(
                    CardId(102),
                    BOB,
                    ObjectDestination::Battlefield { controller: BOB },
                    "wind drake",
                );
                return;
            }
            Self::Flashback => {
                add(RESPONSE, BOB, ObjectDestination::Graveyard, "think twice");
                return;
            }
            Self::SecondSpell => {
                add(RESPONSE, BOB, ObjectDestination::Hand, "grizzly bears");
                return;
            }
            Self::Skirmish | Self::BlockWithWall | Self::AfterDamage | Self::Postcombat => {
                for (card, owner, name) in [
                    (RESPONSE, ALICE, "wall of air"),
                    (CardId(102), ALICE, "walking corpse"),
                    (CardId(103), BOB, "skyknight legionnaire"),
                    (CardId(104), BOB, "raging goblin"),
                    (CardId(105), BOB, "ragavan, nimble pilferer"),
                    (CardId(106), ALICE, "isamaru, hound of konda"),
                    (CardId(107), BOB, "raging goblin"),
                ] {
                    add(
                        card,
                        owner,
                        ObjectDestination::Battlefield { controller: owner },
                        name,
                    );
                }
                return;
            }
            Self::HitPlayer => {
                add(RESPONSE, ALICE, ObjectDestination::Hand, "shock");
                return;
            }
            Self::Free => add(
                FREE_CAST,
                ALICE,
                ObjectDestination::Battlefield { controller: ALICE },
                "omniscience",
            ),
            Self::Respond(owner, name) => {
                add(RESPONSE, owner, ObjectDestination::Hand, name);
                return;
            }
            Self::Resolve(name) => {
                add(RESPONSE, ALICE, ObjectDestination::Hand, name);
                return;
            }
            Self::Activate => {
                add(
                    RESPONSE,
                    ALICE,
                    ObjectDestination::Battlefield { controller: ALICE },
                    "rod of ruin",
                );
                return;
            }
            Self::Block(_) | Self::Combat(_) | Self::Diverse => {}
        }
        // Use the current inventory, including distinct characteristic, cost and zone fixtures.
        let mut next = 102;
        let mut seed = |owner, dest, names: &[&str]| {
            for name in names {
                add(CardId(next), owner, dest, name);
                next += 1;
            }
        };
        let creatures = [
            "isamaru, hound of konda",
            "savannah lions",
            "white knight",
            "goblin piker",
            "raging goblin",
            "vampire noble",
            "walking corpse",
            "shivan dragon",
            "craw wurm",
            "watchwolf",
            "ornithopter",
            "vampire interloper",
            "giant spider",
            "wall of wood",
            "merfolk of the pearl trident",
            "bonesplitter",
            "darksteel citadel",
            "mountain",
            "swamp",
            "hill giant",
            "eager cadet",
            "savannah lions",
            "island",
            "plains",
            "swamp",
            "mountain",
            "forest",
            "kami of the hunt",
            "the first doctor",
            "the second doctor",
            "hydra head",
            "nyxborn rollicker",
            "wall of air",
            "willbender",
            "wei scout",
            "knight of the hokey pokey",
            "snow-covered island",
            "storm crow",
            "youthful knight",
        ];
        for owner in [ALICE, BOB] {
            seed(
                owner,
                ObjectDestination::Battlefield { controller: owner },
                &creatures,
            );
            seed(
                owner,
                ObjectDestination::Graveyard,
                &[
                    "goblin piker",
                    "shivan dragon",
                    "ornithopter",
                    "forest",
                    "pacifism",
                    "savannah lions",
                    "bonesplitter",
                    "jace beleren",
                    "isamaru, hound of konda",
                    "serra angel",
                    "watchwolf",
                    "vampire noble",
                    "lightning bolt",
                ],
            );
        }
        seed(
            ALICE,
            ObjectDestination::Exile,
            &["think twice", "deep analysis", "rift bolt"],
        );
        seed(BOB, ObjectDestination::Exile, &["forest"]);
        seed(
            ALICE,
            ObjectDestination::Graveyard,
            &[
                "captain america, first avenger",
                "doctor octopus, master planner",
            ],
        );
        seed(
            ALICE,
            ObjectDestination::Hand,
            &[
                "forest",
                "swamp",
                "mountain",
                "memnite",
                "ulamog's crusher",
                "shivan dragon",
            ],
        );
    }
}

fn priority(
    mut game: GameState,
    scene: Scene,
    fixtures: &SandboxPrograms,
    vocab: &CreatureTypeVocabulary,
) -> Option<GameState> {
    if scene == Scene::Ante {
        game.set_playing_for_ante(true);
    }
    if scene == Scene::Suspend {
        let price = fixtures
            .conjures
            .get(SUSPEND_FIXTURE)?
            .exile_action
            .as_ref()?
            .suspend_mana_cost()?;
        let payment = build_mana_payment_for_cost(&game, ALICE, price, 0)?;
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::Suspend {
                    source: find_card_object(&game, RESPONSE)?,
                    payment: Some(payment),
                },
            })
            .ok()?
            .into_state();
    }
    if scene == Scene::HitPlayer {
        let spell = find_card_object(&game, RESPONSE)?;
        let mana = build_mana_payment_for_cost(
            &game,
            ALICE,
            fixtures.conjures.get("shock")?.printed_mana_cost()?,
            0,
        );
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell,
                    target: Some(TargetRef::Player(ALICE)),
                    payment: CastingPayment {
                        mana,
                        ..Default::default()
                    },
                },
            })
            .ok()?
            .into_state();
        game = settle_stack_and_prompts(game, vocab, None, "scenario_setup").ok()?;
    }
    if scene == Scene::Diverse {
        game.seed_permanent_tapped(find_card_object(&game, CardId(14))?, true)
            .ok()?;
        game.seed_permanent_counter(
            find_card_object(&game, CardId(2))?,
            spellwake_engine::effects::CounterKind::PlusOne,
            1.into(),
        )
        .ok()?;
        game.seed_permanent_face_down(
            find_card_object(&game, CardId(15))?,
            Some(spellwake_engine::face_down::FaceDownKind::Manifest),
        )
        .ok()?;
        game.seed_permanent_counter(
            find_card_object(&game, CardId(4))?,
            spellwake_engine::effects::CounterKind::Time,
            1.into(),
        )
        .ok()?;
        game.seed_player_life(ALICE, 2.into());
    }
    if scene == Scene::Activate {
        let ability = fixtures.conjures.get("rod of ruin")?.activated.first()?;
        let payment = build_mana_payment_for_cost(&game, ALICE, &ability.mana_cost, 0);
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateAbility {
                    source: find_card_object(&game, RESPONSE)?,
                    ability: ability.id,
                    target: TargetRef::Player(BOB),
                    payment,
                },
            })
            .ok()?
            .into_state();
    }
    if scene == Scene::SecondSpell {
        let spell = find_card_object(&game, CardId(25))?;
        let mana = build_mana_payment_for_cost(&game, BOB, fixtures.bear.printed_mana_cost()?, 0);
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: BOB,
                command: GameCommand::CastWithResources {
                    spell,
                    target: None,
                    payment: CastingPayment {
                        mana,
                        ..Default::default()
                    },
                },
            })
            .ok()?
            .into_state();
        game = settle_stack_and_prompts(game, vocab, None, "scenario_setup").ok()?;
    }
    let response = match scene {
        Scene::Flashback => Some("think twice"),
        Scene::SecondSpell => Some("grizzly bears"),
        Scene::Respond(_, name) | Scene::Resolve(name) => Some(name),
        _ => None,
    };
    if let Some(name) = response {
        let caster = scene.active();
        let spell = find_card_object(&game, RESPONSE)?;
        let program = fixtures.conjures.get(name)?;
        let cost = if scene == Scene::Flashback {
            program.flashback.as_ref()?
        } else {
            program.printed_mana_cost()?
        };
        let mana = build_mana_payment_for_cost(&game, caster, cost, 0)?;
        let targets = [
            None,
            find_card_object(&game, CardId(2)).map(TargetRef::Object),
            Some(TargetRef::Player(ALICE)),
            find_card_object(&game, CardId(8)).map(TargetRef::Object),
        ];
        game = targets
            .into_iter()
            .find_map(|target| {
                game.advance(GameInput {
                    basis: game.basis().clone(),
                    actor: caster,
                    command: GameCommand::CastWithResources {
                        spell,
                        target,
                        payment: CastingPayment {
                            mana: Some(mana.clone()),
                            ..Default::default()
                        },
                    },
                })
                .ok()
            })?
            .into_state();
    }
    if let Scene::Resolve(_) = scene {
        game = settle_stack_and_prompts(game, vocab, None, "scenario_setup").ok()?;
    }
    if let Some(pending) = game.pending_decision()
        && let RuleFrame::Combat(CombatDecision::Attackers(frame)) = pending.frame()
    {
        let defender = *frame.defenders().first()?;
        let declarations = frame
            .eligible_attackers()
            .iter()
            .map(|&attacker| AttackDeclaration {
                attacker,
                defender,
                defending_planeswalker: None,
            })
            .collect();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: pending.chooser(),
                command: GameCommand::Reply {
                    decision: pending.id(),
                    choice: DecisionReply::DeclareAttackers(declarations),
                },
            })
            .ok()?
            .into_state();
    }
    if matches!(
        scene,
        Scene::Block(_) | Scene::BlockWithWall | Scene::AfterDamage | Scene::Postcombat
    ) {
        let active = scene.active();
        for actor in [active, if active == ALICE { BOB } else { ALICE }] {
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor,
                    command: GameCommand::Pass,
                })
                .ok()?
                .into_state();
        }
        let pending = game.pending_decision()?;
        let RuleFrame::Combat(CombatDecision::Blockers(frame)) = pending.frame() else {
            return None;
        };
        let pair = frame
            .eligible_blockers()
            .iter()
            .zip(frame.attackers().iter())
            .take(2)
            .map(|(&blocker, &attacker)| BlockDeclaration { blocker, attacker })
            .collect::<Vec<_>>();
        let blockers = frame.eligible_blockers().iter().flat_map(|&blocker| {
            frame
                .attackers()
                .iter()
                .map(move |&attacker| BlockDeclaration { blocker, attacker })
        });
        let mut formations = Vec::new();
        if matches!(scene, Scene::BlockWithWall | Scene::Postcombat) {
            let assignments = [
                (RESPONSE, CardId(103)),
                (CardId(102), CardId(104)),
                (CardId(106), CardId(107)),
            ];
            let defenders = assignments
                .into_iter()
                .filter_map(|(b, a)| {
                    Some(BlockDeclaration {
                        blocker: find_card_object(&game, b)?,
                        attacker: find_card_object(&game, a)?,
                    })
                })
                .collect::<Vec<_>>();
            if !defenders.is_empty() {
                formations.push(defenders);
            }
        }
        if scene == Scene::AfterDamage {
            formations.push(vec![]);
        }
        formations.push(pair);
        game = formations
            .into_iter()
            .chain(blockers.map(|b| vec![b]))
            .find_map(|b| {
                game.advance(GameInput {
                    basis: game.basis().clone(),
                    actor: pending.chooser(),
                    command: GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::DeclareBlockers(b),
                    },
                })
                .ok()
            })?
            .into_state();
        if scene == Scene::AfterDamage {
            for actor in [BOB, ALICE] {
                game = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor,
                        command: GameCommand::Pass,
                    })
                    .ok()?
                    .into_state();
            }
            if let Some(d) = game.pending_decision() {
                let choices = build_exhaustive_replies(&game, d.frame(), vocab, None, 0);
                game = choices
                    .into_iter()
                    .find_map(|choice| {
                        game.advance(GameInput {
                            basis: game.basis().clone(),
                            actor: d.chooser(),
                            command: GameCommand::Reply {
                                decision: d.id(),
                                choice,
                            },
                        })
                        .ok()
                    })?
                    .into_state();
            }
        }
        if scene == Scene::Postcombat {
            // Preserve the attack and block history on the opponent's turn.
            const COMBAT_TRANSITION_LIMIT: usize = 32;
            for _ in 0..COMBAT_TRANSITION_LIMIT {
                if game.turn()?.position().step == Step::PostcombatMain {
                    break;
                }
                let (actor, command) = if let Some(d) = game.pending_decision() {
                    let choice = build_exhaustive_replies(&game, d.frame(), vocab, None, 0)
                        .into_iter()
                        .next()?;
                    (
                        d.chooser(),
                        GameCommand::Reply {
                            decision: d.id(),
                            choice,
                        },
                    )
                } else {
                    (priority_holder(&game)?, GameCommand::Pass)
                };
                game = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor,
                        command,
                    })
                    .ok()?
                    .into_state();
            }
            if game.turn()?.position().step != Step::PostcombatMain {
                return None;
            }
        }
        // The original pool emptied at the step boundary.
        for color in ManaType::ALL {
            game.seed_floating_mana(ALICE, color, 12.into()).ok()?;
        }
    }
    if priority_holder(&game) == Some(BOB) {
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: BOB,
                command: GameCommand::Pass,
            })
            .ok()?
            .into_state();
    }
    (priority_holder(&game) == Some(ALICE)).then_some(game)
}

pub(super) fn exercise(
    card: &InventoryCard,
    ctx: &AuditCardContext<'_>,
    prog: &Program,
    rejected: &mut BTreeMap<String, usize>,
) -> Result<bool, (String, String)> {
    let ProgramKind::Spell(spell) = &prog.kind else {
        return Ok(false);
    };
    let mut scenes = Vec::new();
    if spell.uncastable_mana_cost {
        scenes.push(Scene::Free);
    } else {
        if matches!(
            *spell.body.target,
            BodyTarget::Spell { .. }
                | BodyTarget::StackEntry(_)
                | BodyTarget::SpellOrPermanent { .. }
                | BodyTarget::MultiTarget(_)
                | BodyTarget::None
        ) || spell.modes.is_some()
        {
            scenes.extend([Scene::Activate, Scene::Flashback, Scene::SecondSpell]);
            scenes.extend(
                ["grizzly bears", "lightning bolt", "divination"]
                    .into_iter()
                    .map(|name| Scene::Respond(ALICE, name)),
            );
            scenes.extend(
                [
                    "grizzly bears",
                    "shivan dragon",
                    "ornithopter",
                    "divination",
                    "lightning bolt",
                    "shock",
                    "glorious anthem",
                    "sol ring",
                    "watchwolf",
                    "wind drake",
                    "suntail hawk",
                    "walking corpse",
                    "darksteel ingot",
                    "lava spike",
                    "glacial ray",
                    "isamaru, hound of konda",
                    "stone rain",
                    "unsummon",
                    "opt",
                ]
                .into_iter()
                .map(|name| Scene::Respond(BOB, name)),
            );
        }
        scenes.extend([
            Scene::Diverse,
            Scene::Upkeep,
            Scene::HitPlayer,
            Scene::Outnumbered,
            Scene::Ante,
            Scene::Combat(BOB),
            Scene::Combat(ALICE),
            Scene::Late(Step::PostcombatMain),
            Scene::Late(Step::End),
            Scene::Block(BOB),
            Scene::Block(ALICE),
            Scene::Skirmish,
            Scene::BlockWithWall,
            Scene::AfterDamage,
            Scene::Postcombat,
            Scene::Suspend,
            Scene::Printings,
            Scene::Loyalty,
        ]);
        scenes.extend(
            [
                "shock",
                "pacifism",
                "raise the alarm",
                "savannah lions",
                "lightning bolt",
            ]
            .into_iter()
            .map(Scene::Resolve),
        );
    }
    for scene in scenes {
        let initial = build_sandbox_game(
            Arc::clone(ctx.vocab),
            Arc::clone(ctx.names),
            ctx.fixtures,
            prog.clone(),
            ObjectDestination::Hand,
            StressBoardPreset::Neutral,
            scene,
        );
        let mut game = match initial {
            Ok(g) => g,
            Err(e) => {
                *rejected.entry(format!("{scene:?} setup: {e}")).or_default() += 1;
                continue;
            }
        };
        let Some(prepared) = priority(game, scene, ctx.fixtures, ctx.vocab) else {
            *rejected
                .entry(format!("{scene:?} unavailable"))
                .or_default() += 1;
            continue;
        };
        game = prepared;
        if scene == Scene::Diverse && prog.draft_metadata.is_some() {
            use spellwake_engine::program::ColorMask;
            game.draft_notes_mut().note_colors(
                ALICE,
                &card.name,
                ColorMask::WHITE
                    .union(ColorMask::GREEN)
                    .union(ColorMask::BLUE),
            );
        }
        let Some(id) = find_card_object(&game, CardId(1)) else {
            continue;
        };
        if let Some(after) = announcement::retry(&game, id, prog, ctx.vocab, rejected)? {
            if ctx.modes.semantic_probes || ctx.modes.noop_detector {
                // Use identical pre- and post-cast boards for the optional probes.
                let before = capture_probe_snapshot(&game);
                if ctx.modes.semantic_probes {
                    check_semantic_probes(card, prog, &before, &after)?;
                }
                if ctx.modes.noop_detector {
                    check_noop_spell(card, prog, &before, &after)?;
                }
            }
            return Ok(true);
        }
    }
    Ok(false)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixtures() -> (Arc<CreatureTypeVocabulary>, SandboxPrograms) {
        let labels = [
            "Bear", "Drake", "Fungus", "Knight", "Mutant", "Myr", "Ooze", "Slug",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let vocab = CreatureTypeVocabulary::new("fixture".into(), [0; 32], labels).unwrap();
        let vocab = Arc::new(vocabulary_with_extra_subtypes(&vocab));
        let fixtures = build_sandbox_programs(&vocab).unwrap();
        (vocab, fixtures)
    }

    fn cast(
        vocab: &Arc<CreatureTypeVocabulary>,
        fixtures: &SandboxPrograms,
        program: Program,
        scene: Scene,
    ) -> GameState {
        let game = build_sandbox_game(
            Arc::clone(vocab),
            Arc::new(NameRules::literal_names()),
            fixtures,
            program.clone(),
            ObjectDestination::Hand,
            StressBoardPreset::Neutral,
            scene,
        )
        .unwrap();
        let game = priority(game, scene, fixtures, vocab).unwrap();
        let source = find_card_object(&game, CardId(1)).unwrap();
        let mut rejected = BTreeMap::new();
        announcement::retry(&game, source, &program, vocab, &mut rejected)
            .unwrap()
            .unwrap_or_else(|| panic!("{rejected:?}"))
    }

    fn check_payment_outcome(
        g: &GameState,
        stack: GameState,
        vocab: &CreatureTypeVocabulary,
        name: &'static str,
        cards: [u64; 3],
        selected: &[u64],
        gifted: bool,
    ) {
        let zone = |game: &GameState, n| {
            let id = find_card_object(game, CardId(n)).unwrap();
            game.execution().window().cards().get(id).unwrap().zone()
        };
        let bob_top = g.execution().window().cards().library(BOB)[0];
        let gift_card = g
            .execution()
            .window()
            .cards()
            .get(bob_top)
            .unwrap()
            .card_id()
            .unwrap();
        let after = settle_stack_and_prompts(stack, vocab, None, name).unwrap();
        assert!(after.execution().window().entries().is_empty());
        assert!(after.pending_decision().is_none());
        assert!(after.outcome().is_none());
        assert_eq!(zone(&after, 1), ObjectZone::Graveyard(ALICE));
        assert_eq!(
            after.execution().window().cards().library(BOB).len(),
            6 - usize::from(gifted)
        );
        assert_eq!(zone(&after, gift_card.0) == ObjectZone::Hand(BOB), gifted);
        for card in cards {
            let hit = selected.contains(&card);
            let destination = match name {
                "Divine Resilience" => {
                    use spellwake_engine::characteristics::KeywordAbility;
                    let ch = after
                        .execution()
                        .current_characteristics(find_card_object(g, CardId(card)).unwrap())
                        .unwrap()
                        .unwrap();
                    assert_eq!(ch.has_keyword(KeywordAbility::Indestructible), hit);
                    ObjectZone::Battlefield
                }
                _ if !hit => zone(g, card),
                "Wear Down" => ObjectZone::Graveyard(if card == 6 { ALICE } else { BOB }),
                "Dewdrop Cure" => ObjectZone::Battlefield,
                _ => ObjectZone::Hand(ALICE),
            };
            assert_eq!(
                zone(&after, card),
                destination,
                "{name} selected={selected:?} card={card}"
            );
        }
    }

    #[test]
    fn optional_payments_change_object_target_counts() {
        let (vocab, mut fx) = fixtures();
        let ordinary = build_sandbox_programs(&vocab).unwrap();
        fx.divination = fx.myr.clone();
        fx.bolt = fx.bear.clone();
        for (name, kind, cost, text) in [
            (
                "Dewdrop Cure",
                "Sorcery",
                "{2}{W}",
                "Gift a card (You may promise an opponent a gift as you cast this spell. If you do, they draw a card before its other effects.)\nReturn up to two target creature cards each with mana value 2 or less from your graveyard to the battlefield. If the gift was promised, instead return up to three target creature cards each with mana value 2 or less from your graveyard to the battlefield.",
            ),
            (
                "Wear Down",
                "Sorcery",
                "{1}{G}",
                "Gift a card (You may promise an opponent a gift as you cast this spell. If you do, they draw a card before its other effects.)\nDestroy target artifact or enchantment. If the gift was promised, instead destroy two target artifacts and/or enchantments.",
            ),
            (
                "Divine Resilience",
                "Instant",
                "{W}",
                "Kicker {2}{W} (You may pay an additional {2}{W} as you cast this spell.)\nTarget creature you control gains indestructible until end of turn. If this spell was kicked, instead any number of target creatures you control gain indestructible until end of turn. (Damage and effects that say \"destroy\" don't destroy them.)",
            ),
            (
                "Blood Beckoning",
                "Sorcery",
                "{B}",
                "Kicker {3} (You may pay an additional {3} as you cast this spell.)\nReturn target creature card from your graveyard to your hand. If this spell was kicked, instead return two target creature cards from your graveyard to your hand.",
            ),
            (
                "Peerless Recycling",
                "Instant",
                "{1}{G}",
                "Gift a card (You may promise an opponent a gift as you cast this spell. If you do, they draw a card before its other effects.)\nReturn target permanent card from your graveyard to your hand. If the gift was promised, instead return two target permanent cards from your graveyard to your hand.",
            ),
        ] {
            let program =
                compile_fixture(&vocab, name, kind, Some(cost), None, None, text).unwrap();
            // Exercise the audit generator on its usual board, where Alice has
            // just one creature card in her graveyard, before testing both prices.
            let after = cast(&vocab, &ordinary, program.clone(), Scene::Ordinary);
            let source = find_card_object(&after, CardId(1)).unwrap();
            let resolved = after.execution().window().cards().get(source).unwrap();
            assert_eq!(resolved.zone(), ObjectZone::Graveyard(ALICE), "{name}");
            // Card 29 is an over-cost creature for the mana-value ceiling test.
            fx.artifact = if name == "Dewdrop Cure" {
                fx.flier.clone()
            } else {
                ordinary.artifact.clone()
            };
            let g = build_sandbox_game(
                Arc::clone(&vocab),
                Arc::new(NameRules::literal_names()),
                &fx,
                program.clone(),
                ObjectDestination::Hand,
                StressBoardPreset::Neutral,
                Scene::Ordinary,
            )
            .unwrap();
            let (cards, illegal) = match name {
                "Dewdrop Cure" => ([26, 27, 28], 29),
                "Wear Down" => ([6, 16, 17], 2),
                "Divine Resilience" => ([2, 3, 4], 14),
                "Peerless Recycling" => ([26, 31, 28], 32),
                _ => ([26, 27, 28], 32),
            };
            let object = |n| find_card_object(&g, CardId(n)).unwrap();
            for paid in [false, true] {
                for mask in 0..8 {
                    let selected: Vec<_> = cards
                        .iter()
                        .enumerate()
                        .filter_map(|(i, &card)| (mask & (1 << i) != 0).then_some(card))
                        .collect();
                    let n = selected.len();
                    let mut accepted = false;
                    for single in [false, true] {
                        if single && n != 1 {
                            continue;
                        }
                        let mut p = CastingPayment::default();
                        let mut cost = program.printed_mana_cost().unwrap().clone();
                        if paid {
                            if program.gift.is_some() {
                                p.gift_recipient = Some(BOB);
                            } else {
                                p.additional.insert(0, 1.into());
                                if name == "Divine Resilience" {
                                    cost.generic = 2.into();
                                    cost.required.insert(ManaType::White, 2.into());
                                } else {
                                    cost.generic = 3.into();
                                }
                            }
                        }
                        p.mana = build_mana_payment_for_cost(&g, ALICE, &cost, 0);
                        let target = if single {
                            Some(TargetRef::Object(object(selected[0])))
                        } else {
                            p.permanent_targets = selected
                                .iter()
                                .map(|&n| TargetRef::Object(object(n)))
                                .collect();
                            None
                        };
                        let submit = |target, payment| {
                            g.advance(GameInput {
                                basis: g.basis().clone(),
                                actor: ALICE,
                                command: GameCommand::CastWithResources {
                                    spell: object(1),
                                    target,
                                    payment,
                                },
                            })
                        };
                        if let Ok(v) = submit(target, p.clone()) {
                            let stack = v.into_state();
                            let [entry] = stack.execution().window().entries() else {
                                panic!("{name}: expected one spell on the stack")
                            };
                            let chosen: Vec<_> = entry
                                .targets()
                                .targets()
                                .iter()
                                .map(|t| t.choice().target)
                                .collect();
                            let expected: Vec<_> = selected
                                .iter()
                                .map(|&card| TargetRef::Object(object(card)))
                                .collect();
                            assert_eq!(chosen, expected, "{name} paid={paid}");
                            for spend in &p.mana.as_ref().unwrap().spend {
                                assert_eq!(
                                    stack.execution().mana(ALICE, spend.mana_type),
                                    g.execution()
                                        .mana(ALICE, spend.mana_type)
                                        .minus(&spend.amount),
                                    "{name} paid={paid}"
                                );
                            }
                            assert_eq!(stack.execution().window().cards().library(BOB).len(), 6);
                            if paid {
                                let mut bad = p.clone();
                                if program.gift.is_some() {
                                    bad.gift_recipient = Some(ALICE);
                                } else {
                                    bad.mana = build_mana_payment_for_cost(
                                        &g,
                                        ALICE,
                                        program.printed_mana_cost().unwrap(),
                                        0,
                                    );
                                }
                                assert!(
                                    submit(target, bad).is_err(),
                                    "{name} accepted invalid payment"
                                );
                            }
                            if n > 0 {
                                let mut bad = p.clone();
                                let mut invalid = Some(TargetRef::Object(object(illegal)));
                                if !single {
                                    bad.permanent_targets[0] = invalid.take().unwrap();
                                }
                                assert!(
                                    submit(invalid, bad).is_err(),
                                    "{name} accepted illegal target"
                                );
                            }
                            if n > 1 {
                                let mut bad = p.clone();
                                bad.permanent_targets[1] = bad.permanent_targets[0];
                                assert!(submit(None, bad).is_err(), "{name} accepted duplicate");
                            }
                            check_payment_outcome(
                                &g,
                                stack,
                                &vocab,
                                name,
                                cards,
                                &selected,
                                paid && program.gift.is_some(),
                            );
                            accepted = true;
                        }
                    }
                    let expected = match name {
                        "Divine Resilience" => paid || n == 1,
                        "Dewdrop Cure" => paid || n <= 2,
                        _ => n == 1 + usize::from(paid),
                    };
                    assert_eq!(accepted, expected, "{name} paid={paid} targets={n}");
                }
            }
        }
    }
    #[test]
    fn detached_equipment_sets_damage_and_checks_shares() {
        use spellwake_engine::activated::ActivationOrigin;
        let (vocab, mut fx) = fixtures();
        let program=compile_fixture(&vocab,"Thrower","Creature — Knight",Some("{R}{W}{U}"),Some(("4","4")),None,"Throw ... — {3}, Unattach an Equipment from Thrower: He deals damage equal to that Equipment's mana value divided as you choose among one, two, or three targets.").unwrap();
        fx.artifact = compile_fixture(
            &vocab,
            "Test Equipment",
            "Artifact — Equipment",
            Some("{2}"),
            None,
            None,
            "Equip {1}",
        )
        .unwrap();
        let g = build_sandbox_game(
            Arc::clone(&vocab),
            Arc::new(NameRules::literal_names()),
            &fx,
            program.clone(),
            ObjectDestination::Battlefield { controller: ALICE },
            StressBoardPreset::Neutral,
            Scene::Ordinary,
        )
        .unwrap();

        let hero = find_card_object(&g, CardId(1)).unwrap();
        let equipment = find_card_object(&g, CardId(6)).unwrap();
        let equip = &fx.artifact.activated[0];
        let pay = build_mana_payment_for_cost(&g, ALICE, &equip.mana_cost, 0);
        let next = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateAbility {
                    source: equipment,
                    ability: equip.id,
                    target: TargetRef::Object(hero),
                    payment: pay,
                },
            })
            .unwrap()
            .into_state();
        let game = settle_stack_and_prompts(next, &vocab, None, "equip").unwrap();
        let a = &program.activated[0];
        let pay = build_mana_payment_for_cost(&game, ALICE, &a.mana_cost, 0);

        let activate = |targets: Vec<TargetRef>, target_division: Vec<i64>, item| {
            game.advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateWithRestrictedMana {
                    source: hero,
                    ability: a.id,
                    granting_effect: None,
                    chosen_x: None,
                    origin: ActivationOrigin::SelectedCostWithTargets {
                        targets,
                        objects: vec![],
                        extra_objects: vec![item],
                        target_division: target_division.into_iter().map(Into::into).collect(),
                    },
                    payment: pay.clone(),
                    restricted_mana: vec![],
                },
            })
        };
        let players = vec![TargetRef::Player(ALICE), TargetRef::Player(BOB)];
        assert!(activate(vec![], vec![], equipment).is_err());
        assert!(activate(players.clone(), vec![2, 0], equipment).is_err());
        assert!(activate(players.clone(), vec![1, 2], equipment).is_err());
        assert!(activate(players.clone(), vec![1, 1], hero).is_err());
        let thrown = activate(players, vec![1, 1], equipment)
            .unwrap()
            .into_state();
        let after = settle_stack_and_prompts(thrown, &vocab, None, "throw").unwrap();
        for player in [ALICE, BOB] {
            assert_eq!(after.execution().life_total(player), Some(&19.into()));
        }
    }
    #[test]
    fn fight_compares_both_creatures_and_deals_damage() {
        let (vocab, fx) = fixtures();
        let program=compile_fixture(&vocab,"Type Duel","Sorcery",Some("{3}{R}"),None,None,"Choose two target creatures that share no creature types. Those creatures fight each other.").unwrap();
        let g = build_sandbox_game(
            Arc::clone(&vocab),
            Arc::new(NameRules::literal_names()),
            &fx,
            program.clone(),
            ObjectDestination::Hand,
            StressBoardPreset::Neutral,
            Scene::Ordinary,
        )
        .unwrap();
        let id = |n| find_card_object(&g, CardId(n)).unwrap();
        let fight = |opponent| {
            g.advance(GameInput {
                basis: g.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: id(1),
                    target: None,
                    payment: CastingPayment {
                        mana: build_mana_payment_for_cost(
                            &g,
                            ALICE,
                            program.printed_mana_cost().unwrap(),
                            0,
                        ),
                        permanent_targets: vec![
                            TargetRef::Object(id(2)),
                            TargetRef::Object(id(opponent)),
                        ],
                        ..Default::default()
                    },
                },
            })
        };
        assert!(fight(14).is_err());
        let game = fight(3).unwrap().into_state();
        let after = settle_stack_and_prompts(game, &vocab, None, "fight").unwrap();
        assert_eq!(
            after
                .execution()
                .window()
                .cards()
                .get(find_card_object(&after, CardId(3)).unwrap())
                .unwrap()
                .zone(),
            ObjectZone::Graveyard(ALICE)
        );
    }
    #[test]
    fn dependent_targets_and_costs_are_checked_before_commit() {
        use spellwake_engine::mana::CastResource;
        let (vocab, fx) = fixtures();
        for (name, kind, price, rules) in [
            (
                "Last Night Together",
                "Sorcery",
                "{3}{R}{G}",
                "Choose two target creatures. Untap them. Put two +1/+1 counters on each of them. They gain vigilance, indestructible, and haste until end of turn. After this main phase, there is an additional combat phase. Only the chosen creatures can attack during that combat phase.",
            ),
            (
                "Legerdemain",
                "Sorcery",
                "{2}{U}{U}",
                "Exchange control of target artifact or creature and another target permanent that shares one of those types with it. (This effect lasts indefinitely.)",
            ),
            (
                "Cut Short",
                "Instant",
                "{2}{W}",
                "Convoke (Your creatures can help cast this spell. Each creature you tap while casting this spell pays for {1} or one mana of that creature's color.)\nDestroy target planeswalker that was activated this turn or tapped creature.",
            ),
            (
                "Nahiri's Sacrifice",
                "Sorcery",
                "{1}{R}",
                "As an additional cost to cast this spell, sacrifice an artifact or creature with mana value X.\nNahiri's Sacrifice deals X damage divided as you choose among any number of target creatures.",
            ),
            (
                "Game Over",
                "Sorcery",
                "{3}{B}{B}",
                "This spell costs {2} less to cast if a player's life total is less than or equal to half their starting life total.\nDestroy all creatures.",
            ),
        ] {
            let program =
                compile_fixture(&vocab, name, kind, Some(price), None, None, rules).unwrap();
            let mut game = build_sandbox_game(
                Arc::clone(&vocab),
                Arc::new(NameRules::literal_names()),
                &fx,
                program.clone(),
                ObjectDestination::Hand,
                StressBoardPreset::Neutral,
                Scene::Ordinary,
            )
            .unwrap();
            let source = find_card_object(&game, CardId(1)).unwrap();
            let id = |n| find_card_object(&game, CardId(n)).unwrap();
            let target = |n| TargetRef::Object(id(n));
            let mut cost = program.printed_mana_cost().unwrap().clone();
            let mut bad = CastingPayment::default();
            let mut good = CastingPayment::default();
            let mut single = None;
            let mut invalid_single = None;
            match name {
                "Cut Short" => {
                    single = Some(target(14));
                    invalid_single = Some(target(2));
                    game.seed_permanent_tapped(id(14), true).unwrap();
                }
                "Legerdemain" => {
                    good.fixed_targets = vec![target(2), target(14)];
                    bad.fixed_targets = vec![target(2), target(6)];
                }
                "Last Night Together" => {
                    good.fixed_targets = vec![target(2), target(3)];
                    bad.fixed_targets = vec![target(2), target(2)];
                }
                "Nahiri's Sacrifice" => {
                    good.objects = vec![CastResource::SacrificeForSpell(id(3))];
                    good.permanent_targets = vec![target(14)];
                    good.target_division = vec![2.into()];
                    bad = good.clone();
                    bad.target_division = vec![1.into()];
                }
                "Game Over" => {
                    game.seed_player_life(BOB, 10.into());
                    cost.generic = 1.into();
                }
                _ => unreachable!(),
            }
            good.mana = build_mana_payment_for_cost(&game, ALICE, &cost, 0);
            bad.mana = good.mana.clone();
            let cast = |g: &GameState, target, payment| {
                g.advance(GameInput {
                    basis: g.basis().clone(),
                    actor: ALICE,
                    command: GameCommand::CastWithResources {
                        spell: source,
                        target,
                        payment,
                    },
                })
            };
            let mut invalid = game.clone();
            if name == "Game Over" {
                invalid.seed_player_life(BOB, 11.into());
            }
            assert!(
                cast(&invalid, invalid_single, bad).is_err(),
                "{name} accepted an illegal announcement"
            );
            let announced = cast(&game, single, good)
                .unwrap_or_else(|e| panic!("{name} rejected a legal announcement: {e:?}"))
                .into_state();
            let after = settle_stack_and_prompts(announced, &vocab, None, name).unwrap();
            let object = |n| find_card_object(&after, CardId(n)).unwrap();
            let card = |n| after.execution().window().cards().get(object(n)).unwrap();
            match name {
                "Cut Short" => assert_eq!(card(14).zone(), ObjectZone::Graveyard(BOB)),
                "Legerdemain" => assert_eq!(
                    (card(2).controller(), card(14).controller()),
                    (Some(BOB), Some(ALICE))
                ),
                "Last Night Together" => {
                    for n in [2, 3] {
                        assert_eq!(
                            after.execution().permanent_total_counters(object(n)),
                            2.into()
                        );
                    }
                }
                "Nahiri's Sacrifice" => assert_eq!(card(3).zone(), ObjectZone::Graveyard(ALICE)),
                "Game Over" => assert_eq!(card(2).zone(), ObjectZone::Graveyard(ALICE)),
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn gunk_has_no_printed_cost_and_cycles_from_hand() {
        let (vocab, fixtures) = fixtures();
        for (name, ty, cost, pt, oracle) in [
            (
                "Gunk Slug",
                "Creature — Slug",
                "{2}{B}",
                ("2", "3"),
                "When Gunk Slug enters, create three Gunk token cards and shuffle them into target opponent's library. (Gunk is a colorless sorcery card with no mana cost that has cycling {4}.)",
            ),
            (
                "Fludge, Gunk Guardian",
                "Legendary Creature — Slug Ooze",
                "{3}{B}{G}",
                ("5", "5"),
                "Whenever Fludge, Gunk Guardian or another Slug, Ooze, Fungus, or Mutant enters the battlefield under your control, each opponent shuffles three Gunk cards into their library. (Gunk is a colorless sorcery card with no mana cost that has cycling {4}.)",
            ),
        ] {
            let program =
                compile_fixture(&vocab, name, ty, Some(cost), Some(pt), None, oracle).unwrap();
            let game = build_sandbox_game(
                Arc::clone(&vocab),
                Arc::new(NameRules::literal_names()),
                &fixtures,
                program.clone(),
                ObjectDestination::Hand,
                StressBoardPreset::Neutral,
                Scene::Ordinary,
            )
            .unwrap();
            let (after, cast_ok) =
                try_cast_or_play_from_hand(game, &program, &vocab, &mut BTreeMap::new()).unwrap();
            assert!(cast_ok);
            let tokens: Vec<_> = after
                .execution()
                .programs()
                .filter(|(_, p)| p.names.iter().any(|n| n.as_str() == "Gunk"))
                .collect();
            assert_eq!(tokens.len(), 3);
            for (card, token) in tokens {
                assert!(
                    matches!(&token.kind,ProgramKind::Spell(spell) if spell.uncastable_mana_cost)
                );
                assert!(token.has_type(CardType::Sorcery));
                assert_eq!(token.activated[0].mana_cost, ManaCost::generic(4.into()));
                assert!(matches!(
                    token.activated[0].source_cost,
                    SourceCost::HandDiscardSelf(
                        spellwake_engine::activated::HandDiscardKeyword::Cycling
                    )
                ));
                let id = find_card_object(&after, card).unwrap();
                assert_eq!(
                    after.execution().window().cards().get(id).unwrap().zone(),
                    ObjectZone::Library(BOB)
                );
            }
        }
    }

    #[test]
    fn copied_spell_keeps_its_delayed_trigger_source() {
        let (vocab, mut fixtures) = fixtures();
        let mut catalog = BTreeMap::new();
        for (name, ty, price, text) in [
            (
                "Ignorant Bliss",
                "Instant",
                "{1}{R}",
                "Exile all cards from your hand face down. At the beginning of the next end step, return those cards to your hand, then draw a card.",
            ),
            (
                "Crack the Earth",
                "Sorcery — Arcane",
                "{R}",
                "Each player sacrifices a permanent of their choice.",
            ),
            (
                "Blazing Volley",
                "Sorcery",
                "{R}",
                "Blazing Volley deals 1 damage to each creature your opponents control.",
            ),
        ] {
            catalog.insert(
                name.to_ascii_lowercase(),
                Arc::new(compile_fixture(&vocab, name, ty, Some(price), None, None, text).unwrap()),
            );
        }
        fixtures.conjures = Arc::new(catalog);
        let tibalt=compile_fixture(&vocab,"Tibalt the Chaotic","Legendary Planeswalker — Tibalt",Some("{1}{R}{R}"),None,Some("4"),
            "+1: Cast a copy of one of the following cards chosen at random—Ignorant Bliss, Crack the Earth, Blazing Volley.").unwrap();
        let game = build_sandbox_game(
            Arc::clone(&vocab),
            Arc::new(NameRules::literal_names()),
            &fixtures,
            tibalt.clone(),
            ObjectDestination::Hand,
            StressBoardPreset::Neutral,
            Scene::Ordinary,
        )
        .unwrap();
        let (game, cast_ok) =
            try_cast_or_play_from_hand(game, &tibalt, &vocab, &mut BTreeMap::new()).unwrap();
        assert!(cast_ok);
        let hand_size = |g: &GameState| {
            g.execution()
                .window()
                .cards()
                .iter()
                .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
                .count()
        };
        let before = hand_size(&game);
        assert!(before > 0);
        let ability = &tibalt.activated[0];
        let activated = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::ActivateUntargetedAbility {
                    source: find_card_object(&game, CardId(1)).unwrap(),
                    ability: ability.id,
                    payment: build_mana_payment_for_cost(&game, ALICE, &ability.mana_cost, 0),
                },
            })
            .unwrap()
            .into_state();
        let mut after =
            settle_stack_and_prompts(activated, &vocab, None, "activate_ability").unwrap();
        assert_eq!(hand_size(&after), 0);
        for _ in 0..MAX_RESOLUTION_STEPS {
            if after.turn().unwrap().position().step == Step::End {
                break;
            }
            let actor = priority_holder(&after).unwrap();
            after = after
                .advance(GameInput {
                    basis: after.basis().clone(),
                    actor,
                    command: GameCommand::Pass,
                })
                .unwrap()
                .into_state();
            after = settle_stack_and_prompts(after, &vocab, None, "delayed_trigger").unwrap();
        }
        assert_eq!(after.turn().unwrap().position().step, Step::End);
        assert_eq!(hand_size(&after), before + 1);
    }

    #[test]
    fn opposing_planeswalker_keeps_loyalty_until_the_spell_resolves() {
        let (vocab, fixtures) = fixtures();
        let spell=compile_fixture(&vocab,"Confront the Past","Sorcery \u{2014} Lesson",Some("{X}{B}"),None,None,
            "Choose one \u{2014}\n\u{2022} Return target planeswalker card with mana value X or less from your graveyard to the battlefield.\n\u{2022} Remove twice X loyalty counters from target planeswalker an opponent controls.").unwrap();
        let after = cast(&vocab, &fixtures, spell, Scene::Loyalty);
        let opponent = find_card_object(&after, CardId(18)).unwrap();
        assert_eq!(
            after
                .execution()
                .permanent_counter_count(opponent, spellwake_engine::effects::CounterKind::Loyalty),
            1.into()
        );
    }

    #[test]
    fn chosen_x_restricts_spell_target_domains() {
        let (vocab, mut fixtures) = fixtures();
        fixtures.conjures = Arc::new(BTreeMap::from([(
            "grizzly bears".to_owned(),
            Arc::new(fixtures.bear.clone()),
        )]));
        let spell = compile_fixture(
            &vocab,
            "Spell Blast",
            "Instant",
            Some("{X}{U}"),
            None,
            None,
            "Counter target spell with mana value X.",
        )
        .unwrap();
        let scene = Scene::Respond(BOB, "grizzly bears");
        let game = build_sandbox_game(
            Arc::clone(&vocab),
            Arc::new(NameRules::literal_names()),
            &fixtures,
            spell.clone(),
            ObjectDestination::Hand,
            StressBoardPreset::Neutral,
            scene,
        )
        .unwrap();
        let game = priority(game, scene, &fixtures, &vocab).unwrap();
        let id = find_card_object(&game, CardId(1)).unwrap();
        let ProgramKind::Spell(s) = &spell.kind else {
            panic!()
        };
        let legal = |x: i64| {
            game.execution()
                .spell_target_domains(ALICE, id, &s.body, Some(&x.into()))
                .unwrap()
                .is_some()
        };
        assert!(!legal(1));
        assert!(legal(2));
        assert!(!legal(3));
        let after = announcement::retry(&game, id, &spell, &vocab, &mut BTreeMap::new())
            .unwrap()
            .unwrap();
        let bear = find_card_object(&after, RESPONSE).unwrap();
        assert_eq!(
            after.execution().window().cards().get(bear).unwrap().zone(),
            ObjectZone::Graveyard(BOB)
        );
    }

    #[test]
    fn optional_placements_stop_after_an_empty_round() {
        let (vocab, fixtures) = fixtures();
        let spell=compile_fixture(&vocab,"Test Placement","Sorcery",Some("{1}{G}"),None,None,
            "Starting with you, each player may put an artifact, creature, enchantment, or land card from their hand onto the battlefield. Repeat this process until no one puts a card onto the battlefield.").unwrap();
        let after = cast(&vocab, &fixtures, spell, Scene::Ordinary);
        assert!(after.pending_decision().is_none());
    }

    #[test]
    fn processor_moves_opponents_card_from_exile() {
        let (vocab, fixtures) = fixtures();
        let spell=compile_fixture(&vocab,"Processor Assault","Sorcery",Some("{1}{R}"),None,None,
            "Devoid (This card has no color.)\nAs an additional cost to cast this spell, put a card an opponent owns from exile into that player's graveyard.\nProcessor Assault deals 5 damage to target creature.").unwrap();
        let after = cast(&vocab, &fixtures, spell, Scene::Ordinary);
        for (card, zone) in [
            (CardId(35), ObjectZone::Exile),
            (CardId(36), ObjectZone::Graveyard(BOB)),
        ] {
            let id = find_card_object(&after, card).unwrap();
            assert_eq!(
                after.execution().window().cards().get(id).unwrap().zone(),
                zone
            );
        }
    }

    #[test]
    fn counter_uses_departed_creature_power() {
        let (vocab, mut fixtures) = fixtures();
        fixtures.conjures = Arc::new(BTreeMap::from([(
            "grizzly bears".to_owned(),
            Arc::new(fixtures.bear.clone()),
        )]));
        let spell=compile_fixture(&vocab,"Essence Backlash","Instant",Some("{2}{U}{R}"),None,None,"Counter target creature spell. Essence Backlash deals damage equal to that spell's power to its controller.").unwrap();
        let after = cast(
            &vocab,
            &fixtures,
            spell,
            Scene::Respond(BOB, "grizzly bears"),
        );
        assert_eq!(after.execution().life_total(BOB), Some(&18.into()));
    }

    #[test]
    fn two_slot_conditions_and_payment_resolve() {
        let (vocab, fixtures) = fixtures();
        for (name, cost, text) in [
            (
                "Joust",
                "{1}{R}",
                "Choose target creature you control and target creature you don't control. The creature you control gets +2/+1 until end of turn if it's a Knight. Then those creatures fight each other.",
            ),
            (
                "Hog-Monkey Rampage",
                "{1}{R/G}",
                "Choose target creature you control and target creature an opponent controls. Put a +1/+1 counter on the creature you control if it has power 4 or greater. Then those creatures fight each other.",
            ),
            (
                "Withdraw",
                "{U}{U}",
                "Return target creature to its owner's hand. Then return another target creature to its owner's hand unless its controller pays {1}.",
            ),
            (
                "Bioshift",
                "{G/U}",
                "Move any number of +1/+1 counters from target creature onto another target creature with the same controller.",
            ),
            (
                "The Fall of Kroog",
                "{4}{R}{R}",
                "Choose target opponent. Destroy target land that player controls. The Fall of Kroog deals 3 damage to that player and 1 damage to each creature they control.",
            ),
            (
                "Arc Lightning",
                "{2}{R}",
                "Arc Lightning deals 3 damage divided as you choose among one, two, or three targets.",
            ),
        ] {
            let spell = compile_fixture(
                &vocab,
                name,
                if matches!(name, "Withdraw" | "Hog-Monkey Rampage" | "Bioshift") {
                    "Instant"
                } else {
                    "Sorcery"
                },
                Some(cost),
                None,
                None,
                text,
            )
            .unwrap();
            if matches!(name, "Bioshift" | "The Fall of Kroog") {
                let game = build_sandbox_game(
                    Arc::clone(&vocab),
                    Arc::new(NameRules::literal_names()),
                    &fixtures,
                    spell.clone(),
                    ObjectDestination::Hand,
                    StressBoardPreset::Neutral,
                    Scene::Ordinary,
                )
                .unwrap();
                let object = |n| TargetRef::Object(find_card_object(&game, CardId(n)).unwrap());
                let (first, legal, illegal) = if name == "Bioshift" {
                    (object(2), object(3), object(14))
                } else {
                    (TargetRef::Player(BOB), object(19), object(8))
                };
                let announce = |second| {
                    game.advance(GameInput {
                        basis: game.basis().clone(),
                        actor: ALICE,
                        command: GameCommand::CastWithResources {
                            spell: find_card_object(&game, CardId(1)).unwrap(),
                            target: None,
                            payment: CastingPayment {
                                slot_targets: vec![vec![first], vec![second]],
                                open_mana_window: true,
                                ..Default::default()
                            },
                        },
                    })
                };
                assert!(announce(legal).is_ok(), "{name}");
                assert!(announce(illegal).is_err(), "{name}");
                if name == "Bioshift" {
                    assert!(announce(first).is_err());
                }
            }
            let after = cast(&vocab, &fixtures, spell, Scene::Ordinary);
            let id = find_card_object(&after, CardId(1)).unwrap();
            assert_eq!(
                after.execution().window().cards().get(id).unwrap().zone(),
                ObjectZone::Graveyard(ALICE),
                "{name}"
            );
        }
    }
    #[test]
    fn sorceresss_schemes_targets_own_graveyard_or_owned_flashback_exile() {
        use spellwake_engine::program::{BodyTarget, ProgramKind, TargetZone};
        let (vocab, mut fixtures) = fixtures();
        let spell = compile_fixture(
            &vocab,
            "Sorceress's Schemes",
            "Sorcery",
            Some("{3}{R}"),
            None,
            None,
            "Return target instant or sorcery card from your graveyard or exiled card with flashback you own to your hand. Add {R}.\nFlashback {4}{R}",
        )
        .unwrap();
        let target = match &spell.kind {
            ProgramKind::Spell(sp) => &sp.body.target,
            other => panic!("expected spell program, got {other:?}"),
        };
        assert!(
            matches!(
                &**target,
                BodyTarget::Object {
                    zone: TargetZone::OwnGraveyardOrExile,
                    ..
                }
            ),
            "expected Sorceress's Schemes to lower to OwnGraveyardOrExile, got {target:?}"
        );

        // Live-audit announcement must succeed targeting an instant/sorcery in own graveyard.
        let after = cast(&vocab, &fixtures, spell.clone(), Scene::Ordinary);
        assert!(after.pending_decision().is_none());

        // Also verify targeting an owned exiled card with flashback works while a non-flashback
        // exiled card is rejected.
        let flashback_exile = compile_fixture(
            &vocab,
            "Think Twice",
            "Instant",
            Some("{1}{U}"),
            None,
            None,
            "Draw a card.\nFlashback {2}{U}",
        )
        .unwrap();
        fixtures.conjures = Arc::new(BTreeMap::from([(
            "think twice".to_owned(),
            Arc::new(flashback_exile),
        )]));
        let game = build_sandbox_game(
            Arc::clone(&vocab),
            Arc::new(NameRules::literal_names()),
            &fixtures,
            spell.clone(),
            ObjectDestination::Hand,
            StressBoardPreset::Neutral,
            Scene::Diverse,
        )
        .unwrap();
        let exiled_plain = find_card_object(&game, CardId(35)).unwrap();
        let (flashback_obj, flashback_card_id) = game
            .execution()
            .window()
            .cards()
            .iter()
            .find_map(|card| {
                (card.id() != exiled_plain
                    && card.zone() == ObjectZone::Exile
                    && card.owner() == ALICE)
                    .then(|| card.card_id().map(|cid| (card.id(), cid)))
                    .flatten()
            })
            .expect("Scene::Diverse seeds Think Twice into Alice's exile");
        let cost = spell.printed_mana_cost().unwrap().clone();
        let cast_at = |target_id| {
            let payment = CastingPayment {
                mana: build_mana_payment_for_cost(&game, ALICE, &cost, 0),
                ..Default::default()
            };
            game.advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: find_card_object(&game, CardId(1)).unwrap(),
                    target: Some(TargetRef::Object(target_id)),
                    payment,
                },
            })
        };
        assert!(
            cast_at(exiled_plain).is_err(),
            "exiled card without flashback must not be a legal target"
        );
        let resolved = settle_stack_and_prompts(
            cast_at(flashback_obj)
                .expect("owned exiled card with flashback must be a legal target")
                .into_state(),
            &vocab,
            None,
            "Sorceress's Schemes",
        )
        .unwrap();
        let moved = find_card_object(&resolved, flashback_card_id).unwrap();
        assert_eq!(
            resolved
                .execution()
                .window()
                .cards()
                .get(moved)
                .unwrap()
                .zone(),
            ObjectZone::Hand(ALICE)
        );
    }
}
