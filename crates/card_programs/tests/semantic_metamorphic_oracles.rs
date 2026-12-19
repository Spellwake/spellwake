//! Step 3 — Semantic Oracles Inside Fuzzing / Soak Testing.
//!
//! Goes beyond crash/panic fuzzing by enforcing algebraic & semantic invariants on live
//! `GameState` execution over real oracle text compiled through `compile_v2_with_reason`:
//!
//! 1. **Metamorphic Seat-Swap Symmetry Oracles**:
//!    - `oracle_1a_4p_ffa_cyclic_seat_rotation_symmetry`: 4-player FFA rotated across all 4 cyclic
//!      seat shifts (`shift = 0, 1, 2, 3`) must yield 100% isomorphic canonical legal-action sets
//!      (including tokens), canonical decision choosers & domains, and full `CanonicalSnapshot`s
//!      at every ply, while explicitly exercising land plays, creatures, tokens, burn, drain,
//!      draw, scry, combat attacks, and combat damage/blocks.
//!    - `oracle_1b_2hg_teammate_and_team_swap_symmetry`: 2HG (`TableVariant::TwoHeadedGiant`)
//!      under baseline `[P0,P1,P2,P3]`, full team swap `[P2,P3,P0,P1]`, both-team swap
//!      `[P1,P0,P3,P2]`, and asymmetric single-team swap `[P1,P0,P2,P3]` must yield 100%
//!      isomorphic states AND independently satisfy ground-truth shared life, P/T, combat deaths,
//!      10/14/15 poison totals, and terminal winning/losing teams.
//!    - `oracle_1c_cr801_roi_cyclic_rotation_symmetry`: 4-player FFA with CR 801 Range of Influence
//!      `= 1` rotated across all 4 cyclic shifts must preserve exact isomorphism AND independently
//!      verify CDA counts, adjacent vs `IllegalTarget` opposite targeting, dies-watcher life loss,
//!      exact creature destinations, mid-turn concession isolation, and Turn 2 RoI refresh.
//!
//! 2. **Exact Per-Effect Semantic Delta & Strict Card Conservation Oracle**:
//!    - `oracle_2_noop_constant_zero_anomaly_and_card_conservation`: Runs 4 topologies (`2p`,
//!      `3p_ffa`, `4p_ffa`, `2hg`) where EVERY topology independently exercises ALL 12 compiled
//!      effect categories, verifies exact target identities/zones/counters/per-player life deltas
//!      (never masked by aggregate sums or Hand->Graveyard transitions), enforces full card
//!      conservation (CardId bijection, owner match, reverse `current_identity`, and exact
//!      ordered-zone membership for every Library and Graveyard) on EVERY ply INCLUDING
//!      intermediate stack-resolution plies, and requires full 4-turn completion (or valid
//!      terminal outcome) per topology.
//!
//! 3. **Mid-Resolution Clone Determinism & Error-Rollback Purity Oracle**:
//!    - `oracle_3_mid_resolution_clone_determinism_and_error_rollback_purity`: Clones `GameState`
//!      before every step (priority AND 6 mid-resolution prompts: `scry`, `damage_order`,
//!      `attackers`, `blockers`, `combat_damage_assign`, `cleanup_discard`), asserts bit-identical
//!      post-states, probes deliberately illegal commands/replies asserting exact expected error
//!      variants (forbidding `UnexpectedKernelPhase`) and pre/post state equality, and verifies
//!      100% full-transcript replay equivalence (`replayed == final_state`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    checks::CheckDecision,
    combat::{
        AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision, CombatRules,
    },
    damage::{
        DamageAllocation, DamageEffectId, DamageEffectTarget, DamageRecipient, DamageScope,
        DamageSource, DamageSourceFilter, DamageSourceId,
    },
    draw::GameOutcome,
    effects::{
        CounterKind, DamageDecision, DecisionReply, EffectError, LibraryChoiceKind,
        LibraryTopReply, OptionalEffectChoice, SeedCard,
    },
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
    mana::{ManaAbilityRef, ManaCost, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    occurrence::TriggerError,
    priority::{PriorityError, SeatId},
    program::{Program, ProgramKind},
    setup::GameSeed,
    stack_window::StackWindowError,
    targets::TargetRef,
    turn::{Step, TurnError, TurnStart},
    variants::{TableVariant, TeamId, are_teammates},
};

const P0: SeatId = SeatId(0);
const P1: SeatId = SeatId(1);
const P2: SeatId = SeatId(2);
const P3: SeatId = SeatId(3);

fn with_large_stack<F: FnOnce() + Send + 'static>(f: F) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn 64 MiB stack thread");
    handle.join().expect("thread join");
}

#[derive(Clone)]
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        usize::try_from(self.next_u64() % u64::try_from(bound).unwrap_or(1)).unwrap_or(0)
    }
}

fn oracle_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Angel",
        "Bear",
        "Beast",
        "Bird",
        "Cat",
        "Cleric",
        "Demon",
        "Dragon",
        "Elf",
        "Giant",
        "Goblin",
        "Human",
        "Knight",
        "Merfolk",
        "Ogre",
        "Rogue",
        "Saproling",
        "Shaman",
        "Soldier",
        "Spirit",
        "Treefolk",
        "Vampire",
        "Warrior",
        "Wizard",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("semantic-metamorphic-oracles".into(), [97u8; 32], members)
            .expect("vocab"),
    )
}

#[derive(Clone, Copy)]
struct CardSpec {
    name: &'static str,
    type_line: &'static str,
    mana_cost: Option<&'static str>,
    pt: Option<(&'static str, &'static str)>,
    oracle_text: &'static str,
}

fn compile_spec(vocab: &CreatureTypeVocabulary, spec: &CardSpec) -> Program {
    let card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-000000000097".to_string()),
        name: spec.name.to_string(),
        layout: "normal".to_string(),
        faces: vec![CatalogFace {
            name: spec.name.to_string(),
            type_line: Some(spec.type_line.to_string()),
            oracle_text: Some(spec.oracle_text.to_string()),
            mana_cost: spec.mana_cost.map(str::to_string),
            power: spec.pt.map(|(p, _)| p.to_string()),
            toughness: spec.pt.map(|(_, t)| t.to_string()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "semantic-metamorphic-oracles",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {}: {e:?}", spec.name));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {}: {e:?}", spec.name));
    program
}

fn assert_no_engine_fault(err: &GameError, context: &str) {
    match err {
        GameError::UnexpectedKernelPhase => {
            panic!("ENGINE FAULT (UnexpectedKernelPhase) at {context}: {err:?}");
        }
        GameError::Effect(EffectError::InconsistentProgram) => {
            panic!("ENGINE FAULT (InconsistentProgram) at {context}: {err:?}");
        }
        GameError::Effect(EffectError::Trigger(TriggerError::InvalidWorld)) => {
            panic!("ENGINE FAULT (TriggerError::InvalidWorld) at {context}: {err:?}");
        }
        _ => {}
    }
}

fn spend(pairs: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: pairs
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

fn find_card(game: &GameState, card: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(card)
        .unwrap_or_else(|| panic!("missing object for {card:?}"))
}

fn zone_of(game: &GameState, card: CardId) -> Option<ObjectZone> {
    let oid = game.execution().window().cards().current_identity(card)?;
    game.execution().window().cards().get(oid).map(|o| o.zone())
}

fn program_of(game: &GameState, card: CardId) -> Option<&Program> {
    game.execution()
        .programs()
        .find(|(cid, _)| *cid == card)
        .map(|(_, p)| p)
}

fn build_mana_payment_for_cost(
    game: &GameState,
    actor: SeatId,
    cost: &ManaCost,
) -> Option<ManaPayment> {
    let mut avail: BTreeMap<ManaType, i64> = BTreeMap::new();
    for mt in [
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
        ManaType::Colourless,
    ] {
        let amt = game.execution().mana(actor, mt).to_usize().unwrap_or(0) as i64;
        if amt > 0 {
            avail.insert(mt, amt);
        }
    }
    let mut paid: BTreeMap<ManaType, i64> = BTreeMap::new();
    for (&mt, req) in &cost.required {
        let need = req.to_usize().unwrap_or(0) as i64;
        if need == 0 {
            continue;
        }
        let have = avail.get(&mt).copied().unwrap_or(0);
        if have < need {
            return None;
        }
        avail.insert(mt, have - need);
        *paid.entry(mt).or_default() += need;
    }
    let mut generic_left = cost.generic.to_usize().unwrap_or(0) as i64;
    for mt in [
        ManaType::Colourless,
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
    ] {
        if generic_left <= 0 {
            break;
        }
        let have = avail.get(&mt).copied().unwrap_or(0);
        if have > 0 {
            let take = have.min(generic_left);
            avail.insert(mt, have - take);
            *paid.entry(mt).or_default() += take;
            generic_left -= take;
        }
    }
    if generic_left > 0 {
        return None;
    }
    Some(ManaPayment {
        spend: paid
            .into_iter()
            .filter(|(_, amt)| *amt > 0)
            .map(|(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    })
}

fn resolve_stack(mut g: GameState) -> GameState {
    for _ in 0..200 {
        if g.outcome().is_some() {
            return g;
        }
        if let Some(dec) = g.pending_decision() {
            let did = dec.id();
            let actor = dec.chooser();
            let reply = deterministic_frame_reply(&g, dec.frame());
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor,
                    command: GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                })
                .expect("resolve_stack reply")
                .into_state();
            continue;
        }
        if g.execution().window().entries().is_empty() {
            return g;
        }
        let Some(&actor) = g.execution().window().unpassed_priority_holders().first() else {
            return g;
        };
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor,
                command: GameCommand::Pass,
            })
            .expect("resolve_stack pass")
            .into_state();
    }
    panic!("resolve_stack exceeded 200 steps");
}

fn deterministic_frame_reply(game: &GameState, frame: &RuleFrame) -> DecisionReply {
    match frame {
        RuleFrame::Combat(CombatDecision::Attackers(_)) => DecisionReply::DeclareAttackers(vec![]),
        RuleFrame::Combat(CombatDecision::Blockers(_)) => DecisionReply::DeclareBlockers(vec![]),
        RuleFrame::Combat(CombatDecision::DamageAssignments(dmg)) => {
            let mut assigns = Vec::new();
            for domain in dmg.domains() {
                let mut rem = domain.power().to_usize().unwrap_or(0) as i64;
                let blockers: Vec<DamageRecipient> = domain
                    .recipients()
                    .iter()
                    .copied()
                    .filter(|r| matches!(r, DamageRecipient::Creature(_)))
                    .collect();
                let others: Vec<DamageRecipient> = domain
                    .recipients()
                    .iter()
                    .copied()
                    .filter(|r| !matches!(r, DamageRecipient::Creature(_)))
                    .collect();
                for (i, &rec) in blockers.iter().enumerate() {
                    let is_last = i + 1 == blockers.len();
                    let need = if is_last && others.is_empty() {
                        rem
                    } else if let DamageRecipient::Creature(bid) = rec {
                        domain
                            .trample_lethal()
                            .get(&bid)
                            .map_or(rem, |l| (l.to_usize().unwrap_or(0) as i64).min(rem))
                    } else {
                        rem
                    };
                    if need > 0 {
                        assigns.push(CombatDamageAssignment {
                            source: domain.source(),
                            target: rec,
                            amount: need.into(),
                        });
                        rem -= need;
                    }
                }
                if rem > 0
                    && let Some(&rec) = others.first()
                {
                    assigns.push(CombatDamageAssignment {
                        source: domain.source(),
                        target: rec,
                        amount: rem.into(),
                    });
                }
            }
            DecisionReply::AssignCombatDamage(assigns)
        }
        RuleFrame::Damage(DamageDecision::Order(ord)) => {
            DecisionReply::DamageOrder(ord.applications()[0])
        }
        RuleFrame::Damage(DamageDecision::Allocation(alloc)) => {
            let mut out = Vec::new();
            let mut rem = alloc.required().to_usize().unwrap_or(0) as i64;
            for dom in alloc.eligible() {
                if rem <= 0 {
                    break;
                }
                let take = rem.min(dom.amount().to_usize().unwrap_or(0) as i64);
                if take > 0 {
                    out.push(DamageAllocation {
                        attempt: dom.attempt(),
                        amount: take.into(),
                    });
                    rem -= take;
                }
            }
            DecisionReply::AllocatePrevention(out)
        }
        RuleFrame::Triggers(ord) => DecisionReply::OrderTriggers(ord.instances().to_vec()),
        RuleFrame::TriggerTarget(tgt) => {
            if let Some((min, _)) = tgt.permanent_target_bounds() {
                DecisionReply::TriggerPermanentTargets(
                    tgt.domain().iter().copied().take(min).collect(),
                )
            } else {
                DecisionReply::TriggerTarget(tgt.domain()[0])
            }
        }
        RuleFrame::Checks(CheckDecision::CleanupDiscard(cd))
        | RuleFrame::Checks(CheckDecision::CleanupSelect(cd)) => {
            let mut hand = cd.domain().to_vec();
            hand.truncate(cd.required().min(hand.len()));
            DecisionReply::Discard(hand)
        }
        RuleFrame::Checks(CheckDecision::Legend(lr)) => {
            let conflict = &lr.conflicts()[0];
            DecisionReply::KeepLegend {
                conflict: conflict.id(),
                keep: conflict.domain()[0],
            }
        }
        RuleFrame::Checks(CheckDecision::GraveyardOrder(oo)) => {
            DecisionReply::OrderGraveyard(oo.domain().to_vec())
        }
        RuleFrame::LibraryTop(lt) => match lt.kind() {
            LibraryChoiceKind::Scry => DecisionReply::LibraryTop(LibraryTopReply::Scry {
                top_first: lt.domain_top_first().to_vec(),
                bottom_top_first: vec![],
            }),
            LibraryChoiceKind::Surveil => DecisionReply::LibraryTop(LibraryTopReply::Surveil {
                top_first: lt.domain_top_first().to_vec(),
                to_graveyard: vec![],
            }),
            LibraryChoiceKind::Search => DecisionReply::LibraryTop(LibraryTopReply::Search {
                selected: lt.eligible_results().first().copied(),
            }),
        },
        RuleFrame::OptionalEffect(_) => DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        RuleFrame::ResolutionSelect(rs) => {
            let mut cands = rs.domain().to_vec();
            cands.truncate(rs.required().min(cands.len()));
            DecisionReply::SelectResolution(cands)
        }
        RuleFrame::ResolutionGraveyardOrder(rgo) => {
            DecisionReply::OrderResolutionGraveyard(rgo.domain().to_vec())
        }
        RuleFrame::TimestampOrder(ts) => {
            DecisionReply::TimestampOrder(ts.members().iter().map(|m| m.member).collect())
        }
        other => {
            let _ = game;
            panic!("unexpected RuleFrame in deterministic_frame_reply: {other:?}");
        }
    }
}

fn pass_to_step(mut g: GameState, target_turn: u64, target_step: Step) -> GameState {
    for _ in 0..400 {
        if g.outcome().is_some() {
            return g;
        }
        let pos = g.turn().expect("scheduled turn").position();
        if pos.number == target_turn && pos.step == target_step && g.pending_decision().is_none() {
            return g;
        }
        if let Some(dec) = g.pending_decision() {
            let did = dec.id();
            let actor = dec.chooser();
            let reply = deterministic_frame_reply(&g, dec.frame());
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor,
                    command: GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                })
                .expect("pass_to_step reply")
                .into_state();
            continue;
        }
        let &actor = g
            .execution()
            .window()
            .unpassed_priority_holders()
            .first()
            .expect("priority holder");
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor,
                command: GameCommand::Pass,
            })
            .expect("pass_to_step pass")
            .into_state();
    }
    panic!("pass_to_step failed to reach turn {target_turn} {target_step:?}");
}

// ===========================================================================
// Canonical permutation-invariant state, object, and decision projections
// ===========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CanonicalZone {
    Library(usize),
    Hand(usize),
    Battlefield,
    Graveyard(usize),
    Exile,
    Stack,
    Command,
    Other,
}

/// Permutation-invariant object identity covering BOTH seeded cards AND dynamically created tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CanonicalObj {
    Card(usize, usize),
    Token(usize, usize),
}

fn build_canonical_object_map(
    game: &GameState,
    inv_perm: &BTreeMap<SeatId, usize>,
    card_to_slot: &BTreeMap<CardId, (usize, usize)>,
) -> BTreeMap<ObjectId, CanonicalObj> {
    let mut map = BTreeMap::new();
    let mut tokens_by_ctrl: BTreeMap<usize, Vec<ObjectId>> = BTreeMap::new();
    for obj in game.execution().window().cards().iter() {
        if let Some(cid) = obj.card_id() {
            if let Some(&slot) = card_to_slot.get(&cid) {
                map.insert(obj.id(), CanonicalObj::Card(slot.0, slot.1));
            }
        } else {
            let logical_seat = obj
                .controller()
                .or(Some(obj.owner()))
                .and_then(|s| inv_perm.get(&s).copied())
                .unwrap_or(usize::MAX);
            tokens_by_ctrl
                .entry(logical_seat)
                .or_default()
                .push(obj.id());
        }
    }
    for (logical_seat, mut ids) in tokens_by_ctrl {
        ids.sort();
        for (ord, oid) in ids.into_iter().enumerate() {
            map.insert(oid, CanonicalObj::Token(logical_seat, ord));
        }
    }
    map
}

type CanonicalBattlefieldCards =
    BTreeMap<(usize, usize), (Option<usize>, Option<(RulesInteger, RulesInteger)>, bool)>;

#[derive(Debug, Clone, PartialEq, Eq)]
struct CanonicalSnapshot {
    turn_number: u64,
    step: Step,
    active_logical: usize,
    priority_logical: Vec<usize>,
    participants_logical: Vec<usize>,
    life_by_logical: BTreeMap<usize, RulesInteger>,
    poison_by_logical: BTreeMap<usize, RulesInteger>,
    card_zones: BTreeMap<(usize, usize), CanonicalZone>,
    battlefield_cards: CanonicalBattlefieldCards,
    battlefield_tokens: BTreeMap<(usize, Option<(RulesInteger, RulesInteger)>), usize>,
    outcome: Option<(Option<usize>, BTreeSet<usize>)>,
}

fn canonical_snapshot(
    game: &GameState,
    inv_perm: &BTreeMap<SeatId, usize>,
    card_to_slot: &BTreeMap<CardId, (usize, usize)>,
) -> CanonicalSnapshot {
    let pos = game.turn().expect("scheduled turn").position();
    let window = game.execution().window();
    let active_logical = inv_perm[&window.active_player()];
    let priority_logical: Vec<usize> = window
        .priority_holders()
        .iter()
        .map(|s| inv_perm[s])
        .collect();
    let participants_logical: Vec<usize> =
        window.participants().iter().map(|s| inv_perm[s]).collect();

    let mut life_by_logical = BTreeMap::new();
    let mut poison_by_logical = BTreeMap::new();
    for (&phys, &logical) in inv_perm {
        if let Some(life) = game.execution().life_total(phys) {
            life_by_logical.insert(logical, life.clone());
        }
        poison_by_logical.insert(logical, game.execution().poison_counters(phys));
    }

    let mut card_zones = BTreeMap::new();
    for (&cid, &slot) in card_to_slot {
        if let Some(oid) = window.cards().current_identity(cid)
            && let Some(obj) = window.cards().get(oid)
        {
            let cz = match obj.zone() {
                ObjectZone::Library(s) => CanonicalZone::Library(inv_perm[&s]),
                ObjectZone::Hand(s) => CanonicalZone::Hand(inv_perm[&s]),
                ObjectZone::Battlefield => CanonicalZone::Battlefield,
                ObjectZone::Graveyard(s) => CanonicalZone::Graveyard(inv_perm[&s]),
                ObjectZone::Exile => CanonicalZone::Exile,
                ObjectZone::Stack => CanonicalZone::Stack,
                ObjectZone::Command => CanonicalZone::Command,
                ObjectZone::Ante
                | ObjectZone::OutsideTheGame(_)
                | ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => CanonicalZone::Other,
            };
            card_zones.insert(slot, cz);
        }
    }

    let eval = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let mut battlefield_cards = BTreeMap::new();
    let mut battlefield_tokens: BTreeMap<(usize, Option<(RulesInteger, RulesInteger)>), usize> =
        BTreeMap::new();
    for obj in eval.objects.values() {
        if obj.zone != ObjectZone::Battlefield {
            continue;
        }
        let pt = obj
            .power_toughness
            .as_ref()
            .map(|p| (p.derived.power.clone(), p.derived.toughness.clone()));
        let ctrl_logical = obj.controller.map(|c| inv_perm[&c]);
        if let Some(phys) = window.cards().get(obj.object) {
            if let Some(cid) = phys.card_id()
                && let Some(&slot) = card_to_slot.get(&cid)
            {
                battlefield_cards.insert(slot, (ctrl_logical, pt, phys.tapped() == Some(true)));
            } else if let Some(cl) = ctrl_logical {
                *battlefield_tokens.entry((cl, pt)).or_default() += 1;
            }
        }
    }

    let outcome = game.conclusion().map(|c| {
        let winner = match c.outcome() {
            GameOutcome::Winner(s) => Some(inv_perm[&s]),
            GameOutcome::Draw => None,
        };
        let losers: BTreeSet<usize> = c.losing_players().map(|s| inv_perm[&s]).collect();
        (winner, losers)
    });

    CanonicalSnapshot {
        turn_number: pos.number,
        step: pos.step,
        active_logical,
        priority_logical,
        participants_logical,
        life_by_logical,
        poison_by_logical,
        card_zones,
        battlefield_cards,
        battlefield_tokens,
        outcome,
    }
}

/// Explicit canonical projection of a `RuleFrame` decision (chooser + legal domain),
/// preventing asymmetric choosers or asymmetric legal decision domains from being masked!
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CanonicalRecipient {
    Player(usize),
    Creature(CanonicalObj),
    Planeswalker(CanonicalObj),
    Battle(CanonicalObj),
}

fn canonical_recipient(
    recipient: DamageRecipient,
    inv_perm: &BTreeMap<SeatId, usize>,
    obj_map: &BTreeMap<ObjectId, CanonicalObj>,
) -> CanonicalRecipient {
    match recipient {
        DamageRecipient::Player(s) => CanonicalRecipient::Player(inv_perm[&s]),
        DamageRecipient::Creature(oid) => CanonicalRecipient::Creature(
            *obj_map
                .get(&oid)
                .expect("damage creature recipient canonicalized"),
        ),
        DamageRecipient::Planeswalker(oid) => CanonicalRecipient::Planeswalker(
            *obj_map
                .get(&oid)
                .expect("damage planeswalker recipient canonicalized"),
        ),
        DamageRecipient::Battle(oid) => CanonicalRecipient::Battle(
            *obj_map
                .get(&oid)
                .expect("damage battle recipient canonicalized"),
        ),
    }
}

fn canonical_damage_source_id(
    game: &GameState,
    source: DamageSourceId,
    inv_perm: &BTreeMap<SeatId, usize>,
    obj_map: &BTreeMap<ObjectId, CanonicalObj>,
) -> String {
    match source {
        DamageSourceId::Object(oid) => format!("Object({:?})", obj_map.get(&oid)),
        DamageSourceId::SpellCopy(entry) => {
            let pos = game
                .execution()
                .window()
                .entries()
                .iter()
                .enumerate()
                .find(|(_, e)| e.id() == entry)
                .map(|(idx, e)| (idx, inv_perm[&e.controller()]));
            format!("SpellCopy({pos:?})")
        }
        DamageSourceId::Emblem(_) => "Emblem".to_string(),
    }
}

fn canonical_damage_source(
    game: &GameState,
    source: &DamageSource,
    inv_perm: &BTreeMap<SeatId, usize>,
    obj_map: &BTreeMap<ObjectId, CanonicalObj>,
) -> String {
    match source {
        DamageSource::Object { object, controller } => format!(
            "Object({:?},ctrl={})",
            obj_map.get(&object.id()),
            inv_perm[controller]
        ),
        DamageSource::SpellCopy { entry, controller } => {
            let pos = game
                .execution()
                .window()
                .entries()
                .iter()
                .position(|e| e.id() == *entry);
            format!("SpellCopy({pos:?},ctrl={})", inv_perm[controller])
        }
        DamageSource::Emblem { controller, .. } => format!("Emblem(ctrl={})", inv_perm[controller]),
    }
}

fn canonical_damage_effect_target(
    target: DamageEffectTarget,
    inv_perm: &BTreeMap<SeatId, usize>,
    obj_map: &BTreeMap<ObjectId, CanonicalObj>,
) -> String {
    match target {
        DamageEffectTarget::Permanent(oid) => format!("Permanent({:?})", obj_map.get(&oid)),
        DamageEffectTarget::Player(s) => format!("Player({})", inv_perm[&s]),
        DamageEffectTarget::PlayerAndPermanents(s) => {
            format!("PlayerAndPermanents({})", inv_perm[&s])
        }
        DamageEffectTarget::Any => "Any".to_string(),
    }
}

fn canonical_damage_effect_id(
    game: &GameState,
    effect: DamageEffectId,
    inv_perm: &BTreeMap<SeatId, usize>,
    obj_map: &BTreeMap<ObjectId, CanonicalObj>,
) -> String {
    match effect {
        DamageEffectId::StaticPrevention(oid) => {
            format!("StaticPrevention({:?})", obj_map.get(&oid))
        }
        DamageEffectId::StaticPreventionWithExile(oid, sid) => {
            format!("StaticPreventionWithExile({:?},{sid:?})", obj_map.get(&oid))
        }
        DamageEffectId::CombatDamageToMill(oid, sid) => {
            format!("CombatDamageToMill({:?},{sid:?})", obj_map.get(&oid))
        }
        DamageEffectId::RemovePlusOneToPreventDamage(oid, sid) => {
            format!(
                "RemovePlusOneToPreventDamage({:?},{sid:?})",
                obj_map.get(&oid)
            )
        }
        DamageEffectId::ShieldCounter(oid) => format!("ShieldCounter({:?})", obj_map.get(&oid)),
        DamageEffectId::StaticDouble(oid) => format!("StaticDouble({:?})", obj_map.get(&oid)),
        DamageEffectId::StaticModify(oid, sid) => {
            format!("StaticModify({:?},{sid:?})", obj_map.get(&oid))
        }
        DamageEffectId::DoubleDamageFromEquippedCreature(oid) => {
            format!("DoubleDamageFromEquipped({:?})", obj_map.get(&oid))
        }
        DamageEffectId::DoubleDamageToEquippedCreature(oid) => {
            format!("DoubleDamageToEquipped({:?})", obj_map.get(&oid))
        }
        DamageEffectId::StaticHalfPrevention { permanent, source } => format!(
            "StaticHalfPrevention({:?},{})",
            obj_map.get(&permanent),
            canonical_damage_source_id(game, source, inv_perm, obj_map)
        ),
        DamageEffectId::EmblemCap { source, .. } => format!(
            "EmblemCap({})",
            canonical_damage_source_id(game, source, inv_perm, obj_map)
        ),
        DamageEffectId::UntilEndOfTurn {
            creator,
            instruction,
        } => {
            let pos = game
                .execution()
                .window()
                .entries()
                .iter()
                .enumerate()
                .find(|(_, e)| e.id() == creator)
                .map(|(idx, e)| (idx, inv_perm[&e.controller()]));
            format!("UntilEndOfTurn({pos:?},{instruction})")
        }
        DamageEffectId::Multiplier(mid) => {
            if let Some(m) = game.execution().damage_multiplier(mid) {
                let filter = match m.filter {
                    DamageSourceFilter::Any => "Any".to_string(),
                    DamageSourceFilter::Exact(src) => format!(
                        "Exact({})",
                        canonical_damage_source_id(game, src, inv_perm, obj_map)
                    ),
                };
                format!(
                    "Multiplier({},{:?},{filter})",
                    canonical_damage_effect_target(m.target, inv_perm, obj_map),
                    m.factor,
                )
            } else {
                "Multiplier(missing)".to_string()
            }
        }
        DamageEffectId::Protection(c) => format!("Protection({c:?})"),
        DamageEffectId::ProtectionMulticolored => "ProtectionMulticolored".to_string(),
        DamageEffectId::ProtectionSubtype(s) => format!("ProtectionSubtype({s:?})"),
        DamageEffectId::ProtectionFrom(q) => format!("ProtectionFrom({q:?})"),
        DamageEffectId::TemporaryStaticModify(_) => "TemporaryStaticModify".to_string(),
        DamageEffectId::TemporaryPrevention(_) => "TemporaryPrevention".to_string(),
        DamageEffectId::Prevention(_) => "Prevention".to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct CanonicalDamageAssignmentDomain {
    source: CanonicalObj,
    power: RulesInteger,
    single_recipient_only: bool,
    recipients: Vec<CanonicalRecipient>,
    trample_lethal: Vec<(CanonicalObj, RulesInteger)>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum CanonicalDamageScope {
    ControlledRecipients(usize),
    Recipient(CanonicalRecipient),
    Component {
        source: String,
        target: CanonicalRecipient,
        remaining: RulesInteger,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum CanonicalDecisionRecord {
    Attackers {
        chooser: usize,
        eligible: Vec<CanonicalObj>,
        defenders: Vec<usize>,
    },
    Blockers {
        chooser: usize,
        eligible: Vec<(CanonicalObj, Vec<CanonicalObj>)>,
    },
    DamageAssignments {
        chooser: usize,
        domains: Vec<CanonicalDamageAssignmentDomain>,
    },
    LibraryTop {
        chooser: usize,
        kind: &'static str,
        cards: Vec<CanonicalObj>,
    },
    CleanupDiscard {
        chooser: usize,
        required: usize,
        hand: Vec<CanonicalObj>,
    },
    TriggerOrder {
        chooser: usize,
        // Each waiting trigger in the ordering domain: (controller_logical, source_canonical, def_id)
        triggers: Vec<(usize, Option<CanonicalObj>, u64)>,
    },
    DamageOrder {
        chooser: usize,
        // Each eligible damage replacement/prevention application: (canonical_effect, canonical_scope)
        applications: Vec<(String, CanonicalDamageScope)>,
    },
    TimestampOrder {
        chooser: usize,
        // Each token entry preview in the timestamp domain: (ordinal, creator_logical, enters_tapped, names)
        members: Vec<(usize, usize, bool, String)>,
    },
    Other {
        chooser: usize,
        label: &'static str,
    },
}

fn canonical_decision_record(
    game: &GameState,
    chooser: SeatId,
    frame: &RuleFrame,
    inv_perm: &BTreeMap<SeatId, usize>,
    obj_map: &BTreeMap<ObjectId, CanonicalObj>,
) -> CanonicalDecisionRecord {
    let ch = inv_perm[&chooser];
    match frame {
        RuleFrame::Combat(CombatDecision::Attackers(atk)) => {
            let mut eligible: Vec<CanonicalObj> = atk
                .eligible_attackers()
                .iter()
                .map(|oid| {
                    *obj_map
                        .get(oid)
                        .expect("every eligible attacker must be canonicalized")
                })
                .collect();
            eligible.sort();
            let mut defenders: Vec<usize> = atk.defenders().iter().map(|s| inv_perm[s]).collect();
            defenders.sort();
            CanonicalDecisionRecord::Attackers {
                chooser: ch,
                eligible,
                defenders,
            }
        }
        RuleFrame::Combat(CombatDecision::Blockers(blk)) => {
            let mut eligible: Vec<(CanonicalObj, Vec<CanonicalObj>)> = blk
                .eligible_blockers()
                .iter()
                .map(|&bid| {
                    let bkey = *obj_map
                        .get(&bid)
                        .expect("every eligible blocker must be canonicalized");
                    let mut legal: Vec<CanonicalObj> = blk
                        .legal_attackers(bid)
                        .iter()
                        .map(|aid| {
                            *obj_map
                                .get(aid)
                                .expect("every legal attacker must be canonicalized")
                        })
                        .collect();
                    legal.sort();
                    (bkey, legal)
                })
                .collect();
            eligible.sort();
            CanonicalDecisionRecord::Blockers {
                chooser: ch,
                eligible,
            }
        }
        RuleFrame::Combat(CombatDecision::DamageAssignments(dmg)) => {
            let mut domains: Vec<CanonicalDamageAssignmentDomain> = dmg
                .domains()
                .iter()
                .map(|d| {
                    let source = *obj_map
                        .get(&d.source())
                        .expect("every damage source must be canonicalized");
                    let mut recipients: Vec<CanonicalRecipient> = d
                        .recipients()
                        .iter()
                        .map(|&r| canonical_recipient(r, inv_perm, obj_map))
                        .collect();
                    recipients.sort();
                    let mut trample_lethal: Vec<(CanonicalObj, RulesInteger)> = d
                        .trample_lethal()
                        .iter()
                        .map(|(oid, req)| {
                            (
                                *obj_map
                                    .get(oid)
                                    .expect("trample blocker must be canonicalized"),
                                req.clone(),
                            )
                        })
                        .collect();
                    trample_lethal.sort();
                    CanonicalDamageAssignmentDomain {
                        source,
                        power: d.power().clone(),
                        single_recipient_only: d.single_recipient_only(),
                        recipients,
                        trample_lethal,
                    }
                })
                .collect();
            domains.sort();
            CanonicalDecisionRecord::DamageAssignments {
                chooser: ch,
                domains,
            }
        }
        RuleFrame::LibraryTop(lt) => {
            let kind = match lt.kind() {
                LibraryChoiceKind::Scry => "scry",
                LibraryChoiceKind::Surveil => "surveil",
                LibraryChoiceKind::Search => "search",
            };
            let cards: Vec<CanonicalObj> = lt
                .domain_top_first()
                .iter()
                .map(|oid| *obj_map.get(oid).expect("library card canonicalized"))
                .collect();
            CanonicalDecisionRecord::LibraryTop {
                chooser: ch,
                kind,
                cards,
            }
        }
        RuleFrame::Checks(CheckDecision::CleanupDiscard(cd))
        | RuleFrame::Checks(CheckDecision::CleanupSelect(cd)) => {
            let mut hand: Vec<CanonicalObj> = cd
                .domain()
                .iter()
                .map(|oid| *obj_map.get(oid).expect("hand card canonicalized"))
                .collect();
            hand.sort();
            CanonicalDecisionRecord::CleanupDiscard {
                chooser: ch,
                required: cd.required(),
                hand,
            }
        }
        RuleFrame::Triggers(ord) => {
            let mut triggers: Vec<(usize, Option<CanonicalObj>, u64)> = ord
                .instances()
                .iter()
                .map(|tid| {
                    let w = game
                        .execution()
                        .waiting_triggers()
                        .find(|w| w.id == *tid)
                        .expect("waiting trigger in domain must exist");
                    let src = obj_map.get(&w.source.object.id()).copied();
                    (inv_perm[&w.controller], src, w.definition.0)
                })
                .collect();
            triggers.sort();
            CanonicalDecisionRecord::TriggerOrder {
                chooser: ch,
                triggers,
            }
        }
        RuleFrame::Damage(DamageDecision::Order(ord)) => {
            let mut applications: Vec<(String, CanonicalDamageScope)> = ord
                .applications()
                .iter()
                .map(|app| {
                    let eff = canonical_damage_effect_id(game, app.effect, inv_perm, obj_map);
                    let scope = match app.scope {
                        DamageScope::ControlledRecipients(s) => {
                            CanonicalDamageScope::ControlledRecipients(inv_perm[&s])
                        }
                        DamageScope::Recipient(r) => CanonicalDamageScope::Recipient(
                            canonical_recipient(r, inv_perm, obj_map),
                        ),
                        DamageScope::Component(a) => {
                            let comp = game
                                .execution()
                                .pending_damage()
                                .and_then(|b| b.component(a))
                                .expect("damage component for DamageOrder must exist");
                            CanonicalDamageScope::Component {
                                source: canonical_damage_source(
                                    game,
                                    &comp.attempt().source,
                                    inv_perm,
                                    obj_map,
                                ),
                                target: canonical_recipient(
                                    comp.attempt().target,
                                    inv_perm,
                                    obj_map,
                                ),
                                remaining: comp.remaining().clone(),
                            }
                        }
                    };
                    (eff, scope)
                })
                .collect();
            applications.sort();
            CanonicalDecisionRecord::DamageOrder {
                chooser: ch,
                applications,
            }
        }
        RuleFrame::TimestampOrder(ts) => {
            let mut members: Vec<(usize, usize, bool, String)> = ts
                .members()
                .iter()
                .map(|m| {
                    (
                        m.member.ordinal(),
                        inv_perm[&m.creator],
                        m.enters_tapped,
                        format!("{:?}", m.definition.names),
                    )
                })
                .collect();
            members.sort();
            CanonicalDecisionRecord::TimestampOrder {
                chooser: ch,
                members,
            }
        }
        _ => CanonicalDecisionRecord::Other {
            chooser: ch,
            label: "other",
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum CanonicalActionKey {
    Decision(CanonicalDecisionRecord),
    PlayLand(usize, usize),
    TapMana(usize, usize),
    CastUntargeted(usize, usize),
    CastTargetPlayer(usize, usize, usize),
    CastTargetObject(usize, usize, CanonicalObj),
    PassPriority(usize),
}

fn enumerate_canonical_actions(
    game: &GameState,
    actor: SeatId,
    inv_perm: &BTreeMap<SeatId, usize>,
    card_to_slot: &BTreeMap<CardId, (usize, usize)>,
    seat_teams: &BTreeMap<SeatId, TeamId>,
) -> Vec<(CanonicalActionKey, GameCommand)> {
    let mut candidates: Vec<(CanonicalActionKey, GameCommand)> = Vec::new();
    let actor_logical = inv_perm[&actor];
    let window = game.execution().window();
    let obj_map = build_canonical_object_map(game, inv_perm, card_to_slot);
    let eval = game
        .execution()
        .evaluated_characteristics()
        .expect("eval for actions");

    // 1) Land plays from hand
    for obj in window.cards().iter() {
        if obj.zone() != ObjectZone::Hand(actor) {
            continue;
        }
        let Some(&CanonicalObj::Card(l_seat, slot)) = obj_map.get(&obj.id()) else {
            continue;
        };
        let Some(prog) = obj.card_id().and_then(|cid| program_of(game, cid)) else {
            continue;
        };
        if prog.has_type(spellwake_engine::characteristics::CardType::Land) {
            let cmd = GameCommand::PlayLand { land: obj.id() };
            let probe = game.clone().advance(GameInput {
                basis: game.basis().clone(),
                actor,
                command: cmd.clone(),
            });
            match probe {
                Ok(_) => candidates.push((CanonicalActionKey::PlayLand(l_seat, slot), cmd)),
                Err(e) => assert_no_engine_fault(&e, "probe PlayLand"),
            }
        }
    }

    // 2) Tap basic lands for mana
    for obj in window.cards().iter() {
        if obj.zone() != ObjectZone::Battlefield
            || obj.controller() != Some(actor)
            || obj.tapped() == Some(true)
        {
            continue;
        }
        let Some(&CanonicalObj::Card(l_seat, slot)) = obj_map.get(&obj.id()) else {
            continue;
        };
        let Some(chars) = eval.get(obj.id()) else {
            continue;
        };
        let ability = chars
            .current_land_subtypes
            .iter()
            .find_map(|lt| lt.basic().map(ManaAbilityRef::BasicLand))
            .or_else(|| {
                chars
                    .printed_text
                    .mana
                    .first()
                    .map(|ma| ManaAbilityRef::Printed(ma.id))
            });
        if let Some(ability) = ability {
            let cmd = GameCommand::ActivateMana {
                source: obj.id(),
                ability,
            };
            let probe = game.clone().advance(GameInput {
                basis: game.basis().clone(),
                actor,
                command: cmd.clone(),
            });
            match probe {
                Ok(_) => candidates.push((CanonicalActionKey::TapMana(l_seat, slot), cmd)),
                Err(e) => assert_no_engine_fault(&e, "probe ActivateMana"),
            }
        }
    }

    // 3) Cast spells from hand (including BOTH card AND token battlefield targets!)
    for obj in window.cards().iter() {
        if obj.zone() != ObjectZone::Hand(actor) {
            continue;
        }
        let Some(&CanonicalObj::Card(l_seat, slot)) = obj_map.get(&obj.id()) else {
            continue;
        };
        let Some(prog) = obj.card_id().and_then(|cid| program_of(game, cid)) else {
            continue;
        };
        if prog.has_type(spellwake_engine::characteristics::CardType::Land) {
            continue;
        }
        let Some(cost) = prog.printed_mana_cost() else {
            continue;
        };
        let Some(payment) = build_mana_payment_for_cost(game, actor, cost) else {
            continue;
        };
        let is_targeted =
            matches!(&prog.kind, ProgramKind::Spell(spell) if spell.body.requires_target());
        if !is_targeted {
            let cmd = GameCommand::CastUntargeted {
                spell: obj.id(),
                payment: Some(payment),
            };
            let probe = game.clone().advance(GameInput {
                basis: game.basis().clone(),
                actor,
                command: cmd.clone(),
            });
            match probe {
                Ok(_) => candidates.push((CanonicalActionKey::CastUntargeted(l_seat, slot), cmd)),
                Err(e) => assert_no_engine_fault(&e, "probe CastUntargeted"),
            }
        } else {
            for &seat in window.participants() {
                if seat == actor || are_teammates(seat_teams, actor, seat) {
                    continue;
                }
                let cmd = GameCommand::CastPaid {
                    spell: obj.id(),
                    target: TargetRef::Player(seat),
                    payment: payment.clone(),
                };
                let probe = game.clone().advance(GameInput {
                    basis: game.basis().clone(),
                    actor,
                    command: cmd.clone(),
                });
                match probe {
                    Ok(_) => candidates.push((
                        CanonicalActionKey::CastTargetPlayer(l_seat, slot, inv_perm[&seat]),
                        cmd,
                    )),
                    Err(e) => assert_no_engine_fault(&e, "probe CastPaid player"),
                }
            }
            for perm in eval.objects.values() {
                if perm.zone != ObjectZone::Battlefield {
                    continue;
                }
                let Some(&t_key) = obj_map.get(&perm.object) else {
                    continue;
                };
                let cmd = GameCommand::CastPaid {
                    spell: obj.id(),
                    target: TargetRef::Object(perm.object),
                    payment: payment.clone(),
                };
                let probe = game.clone().advance(GameInput {
                    basis: game.basis().clone(),
                    actor,
                    command: cmd.clone(),
                });
                match probe {
                    Ok(_) => candidates.push((
                        CanonicalActionKey::CastTargetObject(l_seat, slot, t_key),
                        cmd,
                    )),
                    Err(e) => assert_no_engine_fault(&e, "probe CastPaid object"),
                }
            }
        }
    }

    candidates.push((
        CanonicalActionKey::PassPriority(actor_logical),
        GameCommand::Pass,
    ));

    candidates.sort_by(|a, b| a.0.cmp(&b.0));
    candidates
}

fn canonical_frame_reply(
    game: &GameState,
    frame: &RuleFrame,
    inv_perm: &BTreeMap<SeatId, usize>,
    card_to_slot: &BTreeMap<CardId, (usize, usize)>,
    rng: &mut SplitMix64,
) -> DecisionReply {
    let obj_map = build_canonical_object_map(game, inv_perm, card_to_slot);
    match frame {
        RuleFrame::Combat(CombatDecision::Attackers(atk)) => {
            let mut eligible: Vec<(CanonicalObj, ObjectId)> = atk
                .eligible_attackers()
                .iter()
                .map(|&oid| {
                    (
                        *obj_map
                            .get(&oid)
                            .expect("attacker object must be canonicalized"),
                        oid,
                    )
                })
                .collect();
            eligible.sort_by_key(|(k, _)| *k);
            let mut defenders: Vec<(usize, SeatId)> =
                atk.defenders().iter().map(|&s| (inv_perm[&s], s)).collect();
            defenders.sort_by_key(|(k, _)| *k);
            let mut decls = Vec::new();
            if !defenders.is_empty() {
                for &(_, oid) in &eligible {
                    if rng.next_usize(100) < 85 {
                        let (_, def) = defenders[rng.next_usize(defenders.len())];
                        decls.push(AttackDeclaration {
                            attacker: oid,
                            defender: def,
                            defending_planeswalker: None,
                        });
                    }
                }
            }
            DecisionReply::DeclareAttackers(decls)
        }
        RuleFrame::Combat(CombatDecision::Blockers(blk)) => {
            let mut eligible: Vec<(CanonicalObj, ObjectId)> = blk
                .eligible_blockers()
                .iter()
                .map(|&oid| {
                    (
                        *obj_map
                            .get(&oid)
                            .expect("blocker object must be canonicalized"),
                        oid,
                    )
                })
                .collect();
            eligible.sort_by_key(|(k, _)| *k);
            let mut decls = Vec::new();
            for &(_, blocker) in &eligible {
                let mut legal: Vec<(CanonicalObj, ObjectId)> = blk
                    .legal_attackers(blocker)
                    .iter()
                    .map(|&oid| {
                        (
                            *obj_map
                                .get(&oid)
                                .expect("attacker object must be canonicalized"),
                            oid,
                        )
                    })
                    .collect();
                legal.sort_by_key(|(k, _)| *k);
                if !legal.is_empty() && rng.next_usize(100) < 60 {
                    let (_, attacker) = legal[rng.next_usize(legal.len())];
                    decls.push(BlockDeclaration { blocker, attacker });
                }
            }
            DecisionReply::DeclareBlockers(decls)
        }
        RuleFrame::LibraryTop(lt) => {
            let mut cards: Vec<(CanonicalObj, ObjectId)> = lt
                .domain_top_first()
                .iter()
                .map(|&oid| (*obj_map.get(&oid).expect("library card canonicalized"), oid))
                .collect();
            cards.sort_by_key(|(k, _)| *k);
            let ordered: Vec<ObjectId> = cards.into_iter().map(|(_, oid)| oid).collect();
            match lt.kind() {
                LibraryChoiceKind::Scry => DecisionReply::LibraryTop(LibraryTopReply::Scry {
                    top_first: ordered,
                    bottom_top_first: vec![],
                }),
                LibraryChoiceKind::Surveil => DecisionReply::LibraryTop(LibraryTopReply::Surveil {
                    top_first: ordered,
                    to_graveyard: vec![],
                }),
                LibraryChoiceKind::Search => DecisionReply::LibraryTop(LibraryTopReply::Search {
                    selected: lt.eligible_results().first().copied(),
                }),
            }
        }
        RuleFrame::Checks(CheckDecision::CleanupDiscard(cd))
        | RuleFrame::Checks(CheckDecision::CleanupSelect(cd)) => {
            let mut hand: Vec<(CanonicalObj, ObjectId)> = cd
                .domain()
                .iter()
                .map(|&oid| (*obj_map.get(&oid).expect("hand card canonicalized"), oid))
                .collect();
            hand.sort_by_key(|(k, _)| *k);
            hand.truncate(cd.required().min(hand.len()));
            DecisionReply::Discard(hand.into_iter().map(|(_, oid)| oid).collect())
        }
        other => deterministic_frame_reply(game, other),
    }
}

// ===========================================================================
// ORACLE 1A: 4-Player FFA Cyclic Seat Rotation Symmetry (shifts 0, 1, 2, 3)
// ===========================================================================

#[test]
fn oracle_1a_4p_ffa_cyclic_seat_rotation_symmetry() {
    with_large_stack(|| {
        let v = oracle_vocab();
        let names = Arc::new(NameRules::literal_names());

        let plains = compile_spec(
            &v,
            &CardSpec {
                name: "Plains",
                type_line: "Basic Land \u{2014} Plains",
                mana_cost: None,
                pt: None,
                oracle_text: "{T}: Add {W}.",
            },
        );
        let swamp = compile_spec(
            &v,
            &CardSpec {
                name: "Swamp",
                type_line: "Basic Land \u{2014} Swamp",
                mana_cost: None,
                pt: None,
                oracle_text: "{T}: Add {B}.",
            },
        );
        let mountain = compile_spec(
            &v,
            &CardSpec {
                name: "Mountain",
                type_line: "Basic Land \u{2014} Mountain",
                mana_cost: None,
                pt: None,
                oracle_text: "{T}: Add {R}.",
            },
        );
        let island = compile_spec(
            &v,
            &CardSpec {
                name: "Island",
                type_line: "Basic Land \u{2014} Island",
                mana_cost: None,
                pt: None,
                oracle_text: "{T}: Add {U}.",
            },
        );

        let vanguard = compile_spec(
            &v,
            &CardSpec {
                name: "Symmetry Vanguard",
                type_line: "Creature \u{2014} Human Soldier",
                mana_cost: Some("{1}{W}"),
                pt: Some(("2", "2")),
                oracle_text: "Whenever Symmetry Vanguard enters, create a 1/1 white Soldier creature token.",
            },
        );
        let siphon = compile_spec(
            &v,
            &CardSpec {
                name: "Symmetry Siphon",
                type_line: "Sorcery",
                mana_cost: Some("{1}{B}"),
                pt: None,
                oracle_text: "Each opponent loses 2 life. You gain 2 life.",
            },
        );
        let bolt = compile_spec(
            &v,
            &CardSpec {
                name: "Symmetry Bolt",
                type_line: "Instant",
                mana_cost: Some("{R}"),
                pt: None,
                oracle_text: "Symmetry Bolt deals 3 damage to any target.",
            },
        );
        let drake = compile_spec(
            &v,
            &CardSpec {
                name: "Symmetry Drake",
                type_line: "Creature \u{2014} Merfolk Wizard",
                mana_cost: Some("{1}{U}"),
                pt: Some(("2", "2")),
                oracle_text: "Flying\nWhen Symmetry Drake enters, scry 2.",
            },
        );
        let banner = compile_spec(
            &v,
            &CardSpec {
                name: "Symmetry Banner",
                type_line: "Enchantment",
                mana_cost: Some("{1}{W}"),
                pt: None,
                oracle_text: "Creatures you control get +1/+1.",
            },
        );
        let stalker = compile_spec(
            &v,
            &CardSpec {
                name: "Symmetry Stalker",
                type_line: "Creature \u{2014} Vampire Rogue",
                mana_cost: Some("{1}{B}"),
                pt: Some(("2", "1")),
                oracle_text: "Lifelink",
            },
        );
        let raider = compile_spec(
            &v,
            &CardSpec {
                name: "Symmetry Raider",
                type_line: "Creature \u{2014} Goblin Warrior",
                mana_cost: Some("{1}{R}"),
                pt: Some(("2", "1")),
                oracle_text: "Haste\nWhenever Symmetry Raider attacks, it deals 1 damage to each opponent.",
            },
        );
        let study = compile_spec(
            &v,
            &CardSpec {
                name: "Symmetry Study",
                type_line: "Sorcery",
                mana_cost: Some("{1}{U}"),
                pt: None,
                oracle_text: "Draw two cards.",
            },
        );

        let seat_decks: [Vec<(Program, bool)>; 4] = [
            vec![
                (plains.clone(), true),
                (plains.clone(), true),
                (plains.clone(), true),
                (plains.clone(), false),
                (vanguard.clone(), false),
                (banner.clone(), false),
                (vanguard, false),
                (plains.clone(), false),
                (plains.clone(), false),
                (plains, false),
            ],
            vec![
                (swamp.clone(), true),
                (swamp.clone(), true),
                (swamp.clone(), true),
                (swamp.clone(), false),
                (siphon.clone(), false),
                (stalker.clone(), false),
                (siphon, false),
                (swamp.clone(), false),
                (swamp.clone(), false),
                (swamp, false),
            ],
            vec![
                (mountain.clone(), true),
                (mountain.clone(), true),
                (mountain.clone(), true),
                (mountain.clone(), false),
                (raider.clone(), false),
                (bolt.clone(), false),
                (bolt, false),
                (mountain.clone(), false),
                (mountain.clone(), false),
                (mountain, false),
            ],
            vec![
                (island.clone(), true),
                (island.clone(), true),
                (island.clone(), true),
                (island.clone(), false),
                (drake.clone(), false),
                (study.clone(), false),
                (drake, false),
                (island.clone(), false),
                (island.clone(), false),
                (island, false),
            ],
        ];

        let mut baseline_trace: Option<Vec<(Vec<CanonicalActionKey>, CanonicalSnapshot)>> = None;

        for shift in 0..4usize {
            let perm = |logical: usize| SeatId(((logical + shift) % 4) as u32);
            let mut inv_perm = BTreeMap::new();
            for logical in 0..4usize {
                inv_perm.insert(perm(logical), logical);
            }
            let order: Vec<SeatId> = (0..4).map(perm).collect();
            let mut cards = Vec::new();
            let mut bf_order = Vec::new();
            let mut card_to_slot = BTreeMap::new();
            let mut next_cid = 1u64;

            for (logical, deck) in seat_decks.iter().enumerate() {
                let owner = perm(logical);
                for (slot, (prog, on_bf)) in deck.iter().enumerate() {
                    let cid = CardId(next_cid);
                    next_cid += 1;
                    card_to_slot.insert(cid, (logical, slot));
                    let destination = if *on_bf {
                        bf_order.push(cid);
                        ObjectDestination::Battlefield { controller: owner }
                    } else if slot < 6 {
                        ObjectDestination::Hand
                    } else {
                        ObjectDestination::LibraryTop
                    };
                    cards.push(SeedCard {
                        card: cid,
                        owner,
                        destination,
                        program: prog.clone(),
                    });
                }
            }

            let seed = GameSeed::with_uniform_life(
                order,
                perm(0),
                cards,
                bf_order,
                vec![],
                40.into(),
                CombatRules::UnrestrictedFreeForAll,
                Arc::clone(&v),
                Arc::clone(&names),
            );
            let context = GameContext::new(
                "oracle-1a-4p-ffa".into(),
                v.rules_revision().into(),
                "0000000000000000000000000000000000000000000000000000000000000000".into(),
                "oracle".into(),
                "commander".into(),
                v.id(),
                names.id(),
            )
            .expect("context");

            let mut game = GameState::initialize_scheduled(
                GameId(97100u64.into()),
                context,
                seed,
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            )
            .expect("init 4p ffa")
            .into_state();

            let mut rng = SplitMix64::new(0x5EED_4FFA_0001);
            let mut trace = Vec::new();
            let seat_teams = BTreeMap::new();

            // Explicit coverage counters (never satisfied by lands + mana taps alone!)
            let mut lands_played = 0usize;
            let mut spells_cast = 0usize;
            let mut targeted_spells_cast = 0usize;
            let mut scry_prompts = 0usize;
            let mut combat_attacks = 0usize;
            let mut max_tokens_seen = 0usize;
            let mut token_target_or_combat_seen = false;

            for ply in 0..800usize {
                if game.outcome().is_some() {
                    break;
                }
                let pos = game.turn().unwrap().position();
                if pos.number > 8 {
                    break;
                }
                if let Some(dec) = game.pending_decision() {
                    let did = dec.id();
                    let actor = dec.chooser();
                    let obj_map = build_canonical_object_map(&game, &inv_perm, &card_to_slot);
                    let rec =
                        canonical_decision_record(&game, actor, dec.frame(), &inv_perm, &obj_map);
                    if matches!(
                        rec,
                        CanonicalDecisionRecord::LibraryTop { kind: "scry", .. }
                    ) {
                        scry_prompts += 1;
                    }
                    if let CanonicalDecisionRecord::Attackers { ref eligible, .. } = rec
                        && eligible
                            .iter()
                            .any(|o| matches!(o, CanonicalObj::Token(_, _)))
                    {
                        token_target_or_combat_seen = true;
                    }
                    let reply = canonical_frame_reply(
                        &game,
                        dec.frame(),
                        &inv_perm,
                        &card_to_slot,
                        &mut rng,
                    );
                    if let DecisionReply::DeclareAttackers(ref decls) = reply
                        && !decls.is_empty()
                    {
                        combat_attacks += decls.len();
                    }
                    game = game
                        .advance(GameInput {
                            basis: game.basis().clone(),
                            actor,
                            command: GameCommand::Reply {
                                decision: did,
                                choice: reply,
                            },
                        })
                        .unwrap_or_else(|e| {
                            panic!("shift={shift} ply={ply} frame reply err: {e:?}")
                        })
                        .into_state();
                    let snap = canonical_snapshot(&game, &inv_perm, &card_to_slot);
                    let tok_count: usize = snap.battlefield_tokens.values().sum();
                    max_tokens_seen = max_tokens_seen.max(tok_count);
                    trace.push((vec![CanonicalActionKey::Decision(rec)], snap));
                    continue;
                }
                let &actor = game
                    .execution()
                    .window()
                    .unpassed_priority_holders()
                    .first()
                    .expect("priority holder");
                let actions = enumerate_canonical_actions(
                    &game,
                    actor,
                    &inv_perm,
                    &card_to_slot,
                    &seat_teams,
                );
                let keys: Vec<CanonicalActionKey> =
                    actions.iter().map(|(k, _)| k.clone()).collect();
                if keys.iter().any(|k| {
                    matches!(
                        k,
                        CanonicalActionKey::CastTargetObject(_, _, CanonicalObj::Token(_, _))
                    )
                }) {
                    token_target_or_combat_seen = true;
                }
                // Deterministic priority: cast spells first (when affordable), else play land,
                // else tap mana only during your own main phase so lands aren't wasted during
                // opponents' steps where mana empties before you can cast sorceries/creatures!
                let is_own_main = game.execution().window().active_player() == actor
                    && matches!(pos.step, Step::PrecombatMain | Step::PostcombatMain);
                let cast_indices: Vec<usize> = actions
                    .iter()
                    .enumerate()
                    .filter(|(_, (k, _))| {
                        matches!(
                            k,
                            CanonicalActionKey::CastUntargeted(_, _)
                                | CanonicalActionKey::CastTargetPlayer(_, _, _)
                                | CanonicalActionKey::CastTargetObject(_, _, _)
                        )
                    })
                    .map(|(i, _)| i)
                    .collect();
                let land_indices: Vec<usize> = actions
                    .iter()
                    .enumerate()
                    .filter(|(_, (k, _))| matches!(k, CanonicalActionKey::PlayLand(_, _)))
                    .map(|(i, _)| i)
                    .collect();
                let mana_indices: Vec<usize> = if is_own_main {
                    actions
                        .iter()
                        .enumerate()
                        .filter(|(_, (k, _))| matches!(k, CanonicalActionKey::TapMana(_, _)))
                        .map(|(i, _)| i)
                        .collect()
                } else {
                    Vec::new()
                };
                let pick = if !land_indices.is_empty() {
                    land_indices[rng.next_usize(land_indices.len())]
                } else if !mana_indices.is_empty() {
                    mana_indices[rng.next_usize(mana_indices.len())]
                } else if !cast_indices.is_empty() {
                    cast_indices[rng.next_usize(cast_indices.len())]
                } else {
                    actions.len() - 1
                };
                match &actions[pick].0 {
                    CanonicalActionKey::PlayLand(_, _) => lands_played += 1,
                    CanonicalActionKey::CastUntargeted(_, _) => spells_cast += 1,
                    CanonicalActionKey::CastTargetPlayer(_, _, _)
                    | CanonicalActionKey::CastTargetObject(_, _, _) => {
                        spells_cast += 1;
                        targeted_spells_cast += 1;
                    }
                    _ => {}
                }
                let cmd = actions[pick].1.clone();
                game = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor,
                        command: cmd,
                    })
                    .unwrap_or_else(|e| panic!("shift={shift} ply={ply} action err: {e:?}"))
                    .into_state();
                let snap = canonical_snapshot(&game, &inv_perm, &card_to_slot);
                let tok_count: usize = snap.battlefield_tokens.values().sum();
                max_tokens_seen = max_tokens_seen.max(tok_count);
                trace.push((keys, snap));
            }

            // Explicit gameplay coverage assertions (never satisfied by lands + mana taps alone!)
            assert!(
                lands_played >= 3,
                "shift={shift}: lands_played={lands_played}"
            );
            assert!(spells_cast >= 5, "shift={shift}: spells_cast={spells_cast}");
            assert!(
                targeted_spells_cast >= 1,
                "shift={shift}: targeted_spells_cast={targeted_spells_cast}"
            );
            assert!(
                scry_prompts >= 1,
                "shift={shift}: scry_prompts={scry_prompts}"
            );
            assert!(
                combat_attacks >= 2,
                "shift={shift}: combat_attacks={combat_attacks}"
            );
            assert!(
                max_tokens_seen >= 1,
                "shift={shift}: max_tokens_seen={max_tokens_seen}"
            );
            assert!(
                token_target_or_combat_seen,
                "shift={shift}: created token must participate in canonical combat/targeting domain"
            );

            if let Some(ref base) = baseline_trace {
                assert_eq!(
                    trace.len(),
                    base.len(),
                    "4p FFA cyclic seat rotation symmetry (shift={shift}): trace length mismatch!"
                );
                for (ply, (got, want)) in trace.iter().zip(base.iter()).enumerate() {
                    assert_eq!(
                        got.0, want.0,
                        "4p FFA cyclic seat rotation symmetry (shift={shift}) legal-action/decision mismatch at ply {ply}!"
                    );
                    assert_eq!(
                        got.1, want.1,
                        "4p FFA cyclic seat rotation symmetry (shift={shift}) state mismatch at ply {ply}!"
                    );
                }
            } else {
                baseline_trace = Some(trace);
            }
        }
    });
}

// ===========================================================================
// ORACLE 1B: 2HG Teammate Swap & Full Team Swap Symmetry + Ground Truth
// ===========================================================================

#[test]
fn oracle_1b_2hg_teammate_and_team_swap_symmetry() {
    with_large_stack(|| {
        let v = oracle_vocab();
        let names = Arc::new(NameRules::literal_names());

        let plains = compile_spec(
            &v,
            &CardSpec {
                name: "Plains",
                type_line: "Basic Land \u{2014} Plains",
                mana_cost: None,
                pt: None,
                oracle_text: "{T}: Add {W}.",
            },
        );
        let bear = compile_spec(
            &v,
            &CardSpec {
                name: "Team Bear",
                type_line: "Creature \u{2014} Bear",
                mana_cost: Some("{0}"),
                pt: Some(("2", "2")),
                oracle_text: "",
            },
        );
        let lifelinker = compile_spec(
            &v,
            &CardSpec {
                name: "Team Lifelinker",
                type_line: "Creature \u{2014} Knight",
                mana_cost: Some("{0}"),
                pt: Some(("2", "2")),
                oracle_text: "Lifelink",
            },
        );
        let anthem = compile_spec(
            &v,
            &CardSpec {
                name: "Team Anthem",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Creatures you control get +1/+1.",
            },
        );
        let drain_two = compile_spec(
            &v,
            &CardSpec {
                name: "Team Syphon",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Each opponent loses 2 life.",
            },
        );
        let poison_ten = compile_spec(
            &v,
            &CardSpec {
                name: "Infect Ten",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Target opponent gets ten poison counters.",
            },
        );
        let poison_four = compile_spec(
            &v,
            &CardSpec {
                name: "Infect Four",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Target opponent gets four poison counters.",
            },
        );
        let poison_one = compile_spec(
            &v,
            &CardSpec {
                name: "Infect One",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Target opponent gets a poison counter.",
            },
        );

        let perms: [(&str, [SeatId; 4]); 4] = [
            ("baseline", [P0, P1, P2, P3]),
            ("full_team_swap", [P2, P3, P0, P1]),
            ("within_team_swap", [P1, P0, P3, P2]),
            ("single_team_swap", [P1, P0, P2, P3]),
        ];

        let mut baseline_snaps: Option<Vec<CanonicalSnapshot>> = None;

        for (label, map) in perms {
            let mut inv_perm = BTreeMap::new();
            for (logical, &phys) in map.iter().enumerate() {
                inv_perm.insert(phys, logical);
            }
            let order = map.to_vec();
            let mut seat_teams = BTreeMap::new();
            seat_teams.insert(map[0], TeamId(0));
            seat_teams.insert(map[1], TeamId(0));
            seat_teams.insert(map[2], TeamId(1));
            seat_teams.insert(map[3], TeamId(1));

            let mut cards = Vec::new();
            let mut bf_order = Vec::new();
            let mut card_to_slot = BTreeMap::new();
            let mut next_cid = 1u64;
            let mut push_card =
                |logical: usize, slot: usize, dest: ObjectDestination, prog: Program| {
                    let cid = CardId(next_cid);
                    next_cid += 1;
                    card_to_slot.insert(cid, (logical, slot));
                    if matches!(dest, ObjectDestination::Battlefield { .. }) {
                        bf_order.push(cid);
                    }
                    cards.push(SeedCard {
                        card: cid,
                        owner: map[logical],
                        destination: dest,
                        program: prog,
                    });
                    cid
                };

            for logical in 0..4usize {
                for slot in 0..4usize {
                    push_card(logical, slot, ObjectDestination::LibraryTop, plains.clone());
                }
            }
            let c0_bear = push_card(
                0,
                10,
                ObjectDestination::Battlefield { controller: map[0] },
                bear.clone(),
            );
            let c1_ll = push_card(
                1,
                10,
                ObjectDestination::Battlefield { controller: map[1] },
                lifelinker.clone(),
            );
            let c2_blk = push_card(
                2,
                10,
                ObjectDestination::Battlefield { controller: map[2] },
                bear.clone(),
            );
            let c1_land = push_card(1, 20, ObjectDestination::Hand, plains.clone());
            let c1_anthem = push_card(1, 21, ObjectDestination::Hand, anthem.clone());
            let c1_drain = push_card(1, 22, ObjectDestination::Hand, drain_two.clone());
            let c0_p10 = push_card(0, 20, ObjectDestination::Hand, poison_ten.clone());
            let c0_p4 = push_card(0, 21, ObjectDestination::Hand, poison_four.clone());
            let c0_p1 = push_card(0, 22, ObjectDestination::Hand, poison_one.clone());

            let mut seed = GameSeed::with_uniform_life(
                order,
                map[0],
                cards,
                bf_order,
                vec![],
                30.into(),
                CombatRules::UnrestrictedFreeForAll,
                Arc::clone(&v),
                Arc::clone(&names),
            );
            seed.table_variant = TableVariant::TwoHeadedGiant;
            seed.seat_teams = seat_teams;

            let context = GameContext::new(
                "oracle-1b-2hg".into(),
                v.rules_revision().into(),
                "0000000000000000000000000000000000000000000000000000000000000000".into(),
                "oracle".into(),
                "two_headed_giant".into(),
                v.id(),
                names.id(),
            )
            .expect("context");

            let mut g = GameState::initialize_scheduled(
                GameId(97101u64.into()),
                context,
                seed,
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            )
            .expect("init 2hg")
            .into_state();
            g = pass_to_step(g, 1, Step::PrecombatMain);

            let mut snaps = Vec::new();
            snaps.push(canonical_snapshot(&g, &inv_perm, &card_to_slot));

            // 1) Non-lead teammate (logical 1) plays land + casts anthem & drain!
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: map[1],
                    command: GameCommand::PlayLand {
                        land: find_card(&g, c1_land),
                    },
                })
                .expect("non-lead PlayLand")
                .into_state();
            assert_eq!(zone_of(&g, c1_land), Some(ObjectZone::Battlefield));
            snaps.push(canonical_snapshot(&g, &inv_perm, &card_to_slot));

            for spell_c in [c1_anthem, c1_drain] {
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor: map[1],
                        command: GameCommand::CastUntargeted {
                            spell: find_card(&g, spell_c),
                            payment: None,
                        },
                    })
                    .expect("non-lead cast")
                    .into_state();
                g = resolve_stack(g);
                snaps.push(canonical_snapshot(&g, &inv_perm, &card_to_slot));
            }
            // Independent ground-truth assertions (never masked by symmetric errors!):
            let eval_pre_combat = g.execution().evaluated_characteristics().unwrap();
            assert_eq!(
                eval_pre_combat
                    .get(find_card(&g, c0_bear))
                    .and_then(|o| o.power_toughness.as_ref())
                    .map(|p| (p.derived.power.clone(), p.derived.toughness.clone())),
                Some((2.into(), 2.into())),
                "{label}: logical 1's anthem must NOT buff teammate logical 0's Bear"
            );
            assert_eq!(
                eval_pre_combat
                    .get(find_card(&g, c1_ll))
                    .and_then(|o| o.power_toughness.as_ref())
                    .map(|p| (p.derived.power.clone(), p.derived.toughness.clone())),
                Some((3.into(), 3.into())),
                "{label}: logical 1's anthem MUST buff logical 1's own Lifelinker to 3/3"
            );
            assert_eq!(g.execution().life_total(map[2]).cloned(), Some(26.into()));
            assert_eq!(g.execution().life_total(map[3]).cloned(), Some(26.into()));

            // 2) Simultaneous team combat:
            g = pass_to_step(g, 1, Step::BeginningCombat);
            for _ in 0..20 {
                if matches!(
                    g.pending_decision().map(|d| d.frame()),
                    Some(RuleFrame::Combat(CombatDecision::Attackers(_)))
                ) {
                    break;
                }
                let &actor = g
                    .execution()
                    .window()
                    .unpassed_priority_holders()
                    .first()
                    .unwrap();
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor,
                        command: GameCommand::Pass,
                    })
                    .unwrap()
                    .into_state();
            }
            let atk0_dec = g.pending_decision().expect("lead Attackers frame");
            let atk0_did = atk0_dec.id();
            let atk0_actor = atk0_dec.chooser();
            assert_eq!(atk0_actor, map[0]);
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: atk0_actor,
                    command: GameCommand::Reply {
                        decision: atk0_did,
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: find_card(&g, c0_bear),
                            defender: map[2],
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .expect("lead teammate attack")
                .into_state();
            let atk1_dec = g.pending_decision().expect("non-lead Attackers frame");
            let atk1_did = atk1_dec.id();
            let atk1_actor = atk1_dec.chooser();
            assert_eq!(atk1_actor, map[1]);
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: atk1_actor,
                    command: GameCommand::Reply {
                        decision: atk1_did,
                        choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: find_card(&g, c1_ll),
                            defender: map[2],
                            defending_planeswalker: None,
                        }]),
                    },
                })
                .expect("non-lead teammate attack")
                .into_state();
            snaps.push(canonical_snapshot(&g, &inv_perm, &card_to_slot));

            for _ in 0..20 {
                if matches!(
                    g.pending_decision().map(|d| d.frame()),
                    Some(RuleFrame::Combat(CombatDecision::Blockers(_)))
                ) {
                    break;
                }
                let &actor = g
                    .execution()
                    .window()
                    .unpassed_priority_holders()
                    .first()
                    .unwrap();
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor,
                        command: GameCommand::Pass,
                    })
                    .unwrap()
                    .into_state();
            }
            while let Some(blk_dec) = g.pending_decision() {
                if !matches!(
                    blk_dec.frame(),
                    RuleFrame::Combat(CombatDecision::Blockers(_))
                ) {
                    break;
                }
                let blk_did = blk_dec.id();
                let blk_actor = blk_dec.chooser();
                let decls = if blk_actor == map[2] {
                    vec![BlockDeclaration {
                        blocker: find_card(&g, c2_blk),
                        attacker: find_card(&g, c0_bear),
                    }]
                } else {
                    vec![]
                };
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor: blk_actor,
                        command: GameCommand::Reply {
                            decision: blk_did,
                            choice: DecisionReply::DeclareBlockers(decls),
                        },
                    })
                    .expect("team blocker")
                    .into_state();
            }
            g = pass_to_step(g, 1, Step::PostcombatMain);
            snaps.push(canonical_snapshot(&g, &inv_perm, &card_to_slot));

            // Independent combat ground truth: Bears traded into owners' graveyards; 3/3 lifelink connected!
            assert_eq!(zone_of(&g, c0_bear), Some(ObjectZone::Graveyard(map[0])));
            assert_eq!(zone_of(&g, c2_blk), Some(ObjectZone::Graveyard(map[2])));
            assert_eq!(zone_of(&g, c1_ll), Some(ObjectZone::Battlefield));
            assert_eq!(g.execution().life_total(map[0]).cloned(), Some(33.into()));
            assert_eq!(g.execution().life_total(map[1]).cloned(), Some(33.into()));
            assert_eq!(g.execution().life_total(map[2]).cloned(), Some(23.into()));
            assert_eq!(g.execution().life_total(map[3]).cloned(), Some(23.into()));

            // 3) Independent ground-truth CR 810.9 shared team poison progression:
            //    10 -> 14 (alive under CR 810.8d 15-poison threshold) -> 15 (Team B loses, Team A wins!)
            for (spell_c, target_logical, want_p2, want_p3, expect_done) in [
                (c0_p10, 2usize, 10i64, 10i64, false),
                (c0_p4, 3usize, 14i64, 14i64, false),
                (c0_p1, 3usize, 15i64, 15i64, true),
            ] {
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor: map[0],
                        command: GameCommand::CastPaid {
                            spell: find_card(&g, spell_c),
                            target: TargetRef::Player(map[target_logical]),
                            payment: spend(&[]),
                        },
                    })
                    .expect("cast poison spell")
                    .into_state();
                g = resolve_stack(g);
                assert_eq!(
                    g.execution().poison_counters(map[2]),
                    want_p2.into(),
                    "{label}: exact poison on logical 2"
                );
                assert_eq!(
                    g.execution().poison_counters(map[3]),
                    want_p3.into(),
                    "{label}: exact poison on logical 3"
                );
                assert_eq!(g.outcome().is_some(), expect_done);
                if expect_done {
                    let conclusion = g.conclusion().expect("terminal 2HG conclusion");
                    let losers: BTreeSet<SeatId> = conclusion.losing_players().collect();
                    assert_eq!(
                        losers,
                        BTreeSet::from([map[2], map[3]]),
                        "{label}: exact losing team members"
                    );
                    assert_eq!(
                        conclusion.outcome(),
                        GameOutcome::Winner(map[0]),
                        "{label}: exact winning team lead"
                    );
                }
                snaps.push(canonical_snapshot(&g, &inv_perm, &card_to_slot));
            }

            if let Some(ref base) = baseline_snaps {
                assert_eq!(
                    snaps, *base,
                    "2HG symmetry violation under permutation '{label}'!"
                );
            } else {
                baseline_snaps = Some(snaps);
            }
        }
    });
}

// ===========================================================================
// ORACLE 1C: CR 801 Range of Influence = 1 Cyclic Rotation Symmetry + Ground Truth
// ===========================================================================

#[test]
fn oracle_1c_cr801_roi_cyclic_rotation_symmetry() {
    with_large_stack(|| {
        let v = oracle_vocab();
        let names = Arc::new(NameRules::literal_names());

        let plains = compile_spec(
            &v,
            &CardSpec {
                name: "Plains",
                type_line: "Basic Land \u{2014} Plains",
                mana_cost: None,
                pt: None,
                oracle_text: "{T}: Add {W}.",
            },
        );
        let bear = compile_spec(
            &v,
            &CardSpec {
                name: "RoI Bear",
                type_line: "Creature \u{2014} Bear",
                mana_cost: Some("{0}"),
                pt: Some(("2", "2")),
                oracle_text: "",
            },
        );
        let cda = compile_spec(
            &v,
            &CardSpec {
                name: "RoI Counter",
                type_line: "Creature \u{2014} Human",
                mana_cost: Some("{0}"),
                pt: Some(("*", "*")),
                oracle_text: "RoI Counter's power and toughness are each equal to the number of creatures on the battlefield.",
            },
        );
        let dies_watcher = compile_spec(
            &v,
            &CardSpec {
                name: "RoI Dies Watcher",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Whenever a creature dies, you lose 1 life.",
            },
        );
        let vindicate_opp = compile_spec(
            &v,
            &CardSpec {
                name: "RoI Opp Destroy",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Destroy target permanent an opponent controls.",
            },
        );
        let wrath = compile_spec(
            &v,
            &CardSpec {
                name: "RoI Wrath",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Destroy all creatures.",
            },
        );
        let ep_drain = compile_spec(
            &v,
            &CardSpec {
                name: "RoI Drain",
                type_line: "Instant",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Each player loses 2 life.",
            },
        );

        let mut baseline_snaps: Option<Vec<CanonicalSnapshot>> = None;

        for shift in 0..4usize {
            let perm = |logical: usize| SeatId(((logical + shift) % 4) as u32);
            let mut inv_perm = BTreeMap::new();
            for logical in 0..4usize {
                inv_perm.insert(perm(logical), logical);
            }
            let order: Vec<SeatId> = (0..4).map(perm).collect();

            let mut cards = Vec::new();
            let mut bf_order = Vec::new();
            let mut card_to_slot = BTreeMap::new();
            let mut next_cid = 1u64;
            let mut push_card =
                |logical: usize, slot: usize, dest: ObjectDestination, prog: Program| {
                    let cid = CardId(next_cid);
                    next_cid += 1;
                    card_to_slot.insert(cid, (logical, slot));
                    if matches!(dest, ObjectDestination::Battlefield { .. }) {
                        bf_order.push(cid);
                    }
                    cards.push(SeedCard {
                        card: cid,
                        owner: perm(logical),
                        destination: dest,
                        program: prog,
                    });
                    cid
                };

            for logical in 0..4usize {
                for slot in 0..4usize {
                    push_card(logical, slot, ObjectDestination::LibraryTop, plains.clone());
                }
            }
            let mut bears = [CardId(0); 4];
            for (logical, bear_slot) in bears.iter_mut().enumerate() {
                *bear_slot = push_card(
                    logical,
                    10,
                    ObjectDestination::Battlefield {
                        controller: perm(logical),
                    },
                    bear.clone(),
                );
            }
            let cda_c = push_card(
                0,
                11,
                ObjectDestination::Battlefield {
                    controller: perm(0),
                },
                cda.clone(),
            );
            let _watcher_c = push_card(
                0,
                12,
                ObjectDestination::Battlefield {
                    controller: perm(0),
                },
                dies_watcher.clone(),
            );
            let vind_c = push_card(0, 20, ObjectDestination::Hand, vindicate_opp.clone());
            let wrath_c = push_card(0, 21, ObjectDestination::Hand, wrath.clone());
            let d1_c = push_card(0, 22, ObjectDestination::Hand, ep_drain.clone());
            let d2_c = push_card(0, 23, ObjectDestination::Hand, ep_drain.clone());

            let mut seed = GameSeed::with_uniform_life(
                order,
                perm(0),
                cards,
                bf_order,
                vec![],
                40.into(),
                CombatRules::UnrestrictedFreeForAll,
                Arc::clone(&v),
                Arc::clone(&names),
            );
            seed.range_of_influence = Some(1);
            let context = GameContext::new(
                "oracle-1c-roi".into(),
                v.rules_revision().into(),
                "0000000000000000000000000000000000000000000000000000000000000000".into(),
                "oracle".into(),
                "commander".into(),
                v.id(),
                names.id(),
            )
            .expect("context");

            let mut g = GameState::initialize_scheduled(
                GameId(97102u64.into()),
                context,
                seed,
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            )
            .expect("init roi")
            .into_state();

            let mut snaps = Vec::new();
            snaps.push(canonical_snapshot(&g, &inv_perm, &card_to_slot));

            assert_eq!(
                snaps[0].battlefield_cards[&(0, 11)].1,
                Some((4.into(), 4.into()))
            );

            let err_far = g
                .clone()
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: perm(0),
                    command: GameCommand::CastPaid {
                        spell: find_card(&g, vind_c),
                        target: TargetRef::Object(find_card(&g, bears[2])),
                        payment: spend(&[]),
                    },
                })
                .expect_err("opposite bear must be IllegalTarget");
            assert!(matches!(
                err_far,
                GameError::Effect(EffectError::IllegalTarget)
            ));

            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: perm(0),
                    command: GameCommand::CastPaid {
                        spell: find_card(&g, vind_c),
                        target: TargetRef::Object(find_card(&g, bears[1])),
                        payment: spend(&[]),
                    },
                })
                .expect("adjacent bear is legal target")
                .into_state();
            g = resolve_stack(g);
            // Independent ground truth: bears[1] destroyed to owner's graveyard, dies_watcher triggers (-1 life),
            // AND CDA recalculates from 4/4 down to 3/3!
            assert_eq!(zone_of(&g, bears[1]), Some(ObjectZone::Graveyard(perm(1))));
            assert_eq!(
                g.execution().life_total(perm(0)).cloned(),
                Some(39.into()),
                "shift={shift}: dies_watcher MUST trigger for in-range bears[1] dying (40 -> 39)"
            );
            let snap_after_vind = canonical_snapshot(&g, &inv_perm, &card_to_slot);
            assert_eq!(
                snap_after_vind.battlefield_cards[&(0, 11)].1,
                Some((3.into(), 3.into())),
                "shift={shift}: CDA must recalculate from 4/4 to 3/3 after adjacent bears[1] dies!"
            );
            snaps.push(snap_after_vind);

            // Wrath kills 3 in-range creatures (bears[0], bears[3], cda_c), leaving distant bears[2]!
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: perm(0),
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&g, wrath_c),
                        payment: None,
                    },
                })
                .expect("cast wrath")
                .into_state();
            g = resolve_stack(g);
            assert_eq!(zone_of(&g, bears[0]), Some(ObjectZone::Graveyard(perm(0))));
            assert_eq!(zone_of(&g, bears[3]), Some(ObjectZone::Graveyard(perm(3))));
            assert_eq!(zone_of(&g, cda_c), Some(ObjectZone::Graveyard(perm(0))));
            assert_eq!(zone_of(&g, bears[2]), Some(ObjectZone::Battlefield));
            assert_eq!(
                g.execution().life_total(perm(0)).cloned(),
                Some(36.into()),
                "shift={shift}: dies_watcher MUST fire 3 times for 3 in-range Wrath deaths (39 -> 36)"
            );
            snaps.push(canonical_snapshot(&g, &inv_perm, &card_to_slot));

            // Logical 1 concedes mid-Turn 1 -> logical 2 stays out of range on Turn 1!
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: perm(1),
                    command: GameCommand::Concede,
                })
                .expect("concede")
                .into_state();
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: perm(0),
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&g, d1_c),
                        payment: None,
                    },
                })
                .expect("drain Turn 1")
                .into_state();
            g = resolve_stack(g);
            assert_eq!(g.execution().life_total(perm(0)).cloned(), Some(34.into()));
            assert_eq!(g.execution().life_total(perm(2)).cloned(), Some(40.into()));
            assert_eq!(g.execution().life_total(perm(3)).cloned(), Some(38.into()));
            snaps.push(canonical_snapshot(&g, &inv_perm, &card_to_slot));

            // Turn 2: RoI refreshes -> logical 0 can now drain logical 2!
            g = pass_to_step(g, 2, Step::PrecombatMain);
            while g.execution().window().unpassed_priority_holders().first() != Some(&perm(0)) {
                let &actor = g
                    .execution()
                    .window()
                    .unpassed_priority_holders()
                    .first()
                    .unwrap();
                g = g
                    .advance(GameInput {
                        basis: g.basis().clone(),
                        actor,
                        command: GameCommand::Pass,
                    })
                    .unwrap()
                    .into_state();
            }
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor: perm(0),
                    command: GameCommand::CastUntargeted {
                        spell: find_card(&g, d2_c),
                        payment: None,
                    },
                })
                .expect("drain Turn 2")
                .into_state();
            g = resolve_stack(g);
            assert_eq!(g.execution().life_total(perm(0)).cloned(), Some(32.into()));
            assert_eq!(g.execution().life_total(perm(2)).cloned(), Some(38.into()));
            assert_eq!(g.execution().life_total(perm(3)).cloned(), Some(36.into()));
            snaps.push(canonical_snapshot(&g, &inv_perm, &card_to_slot));

            if let Some(ref base) = baseline_snaps {
                assert_eq!(
                    snaps, *base,
                    "CR 801 RoI=1 cyclic rotation symmetry violation at shift={shift}!"
                );
            } else {
                baseline_snaps = Some(snaps);
            }
        }
    });
}

// ===========================================================================
// ORACLE 2: Exact Per-Effect Semantic Delta & Strict Card Conservation Oracle
// ===========================================================================

fn assert_card_conservation(
    game: &GameState,
    seeded_by_owner: &BTreeMap<SeatId, BTreeSet<CardId>>,
) {
    let window = game.execution().window();
    let live: BTreeSet<SeatId> = window.participants().iter().copied().collect();
    let mut expected_owner: BTreeMap<CardId, SeatId> = BTreeMap::new();
    for (&owner, cids) in seeded_by_owner {
        if live.contains(&owner) {
            for &cid in cids {
                expected_owner.insert(cid, owner);
            }
        }
    }

    let mut seen: BTreeSet<CardId> = BTreeSet::new();
    let mut libs_from_iter: BTreeMap<SeatId, BTreeSet<ObjectId>> = BTreeMap::new();
    let mut gys_from_iter: BTreeMap<SeatId, BTreeSet<ObjectId>> = BTreeMap::new();

    for obj in window.cards().iter() {
        match obj.zone() {
            ObjectZone::Library(s) => {
                libs_from_iter.entry(s).or_default().insert(obj.id());
            }
            ObjectZone::Graveyard(s) => {
                gys_from_iter.entry(s).or_default().insert(obj.id());
            }
            _ => {}
        }
        if let Some(cid) = obj.card_id() {
            assert!(
                seen.insert(cid),
                "Card conservation violation: duplicate CardId {cid:?} in GameObjects!"
            );
            let want_owner = expected_owner
                .get(&cid)
                .copied()
                .unwrap_or_else(|| panic!("Unexpected CardId {cid:?} not owned by live seats!"));
            assert_eq!(
                obj.owner(),
                want_owner,
                "Card conservation violation: owner mismatch for {cid:?}!"
            );
            assert_eq!(
                window.cards().current_identity(cid),
                Some(obj.id()),
                "Card conservation violation: reverse current_identity mismatch for {cid:?}!"
            );
        }
    }
    let expected_ids: BTreeSet<CardId> = expected_owner.keys().copied().collect();
    assert_eq!(
        seen, expected_ids,
        "Card conservation violation: live-owner CardId set mismatch!"
    );

    // Ordered-zone membership consistency for every live player's Library and Graveyard:
    for &seat in &live {
        let lib_slice = window.cards().library(seat);
        let lib_set: BTreeSet<ObjectId> = lib_slice.iter().copied().collect();
        assert_eq!(
            lib_slice.len(),
            lib_set.len(),
            "Ordered Library({seat:?}) contains duplicate ObjectIds!"
        );
        assert_eq!(
            lib_set,
            libs_from_iter.remove(&seat).unwrap_or_default(),
            "Ordered Library({seat:?}) membership diverges from GameObjects!"
        );

        let gy_slice = window.cards().graveyard(seat);
        let gy_set: BTreeSet<ObjectId> = gy_slice.iter().copied().collect();
        assert_eq!(
            gy_slice.len(),
            gy_set.len(),
            "Ordered Graveyard({seat:?}) contains duplicate ObjectIds!"
        );
        assert_eq!(
            gy_set,
            gys_from_iter.remove(&seat).unwrap_or_default(),
            "Ordered Graveyard({seat:?}) membership diverges from GameObjects!"
        );
    }
}

fn resolve_stack_with_conservation(
    mut g: GameState,
    seeded_by_owner: &BTreeMap<SeatId, BTreeSet<CardId>>,
) -> GameState {
    for _ in 0..200 {
        assert_card_conservation(&g, seeded_by_owner);
        if g.outcome().is_some() {
            return g;
        }
        if let Some(dec) = g.pending_decision() {
            let did = dec.id();
            let actor = dec.chooser();
            let reply = deterministic_frame_reply(&g, dec.frame());
            g = g
                .advance(GameInput {
                    basis: g.basis().clone(),
                    actor,
                    command: GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                })
                .expect("resolve_stack_with_conservation reply")
                .into_state();
            continue;
        }
        if g.execution().window().entries().is_empty() {
            return g;
        }
        let Some(&actor) = g.execution().window().unpassed_priority_holders().first() else {
            return g;
        };
        g = g
            .advance(GameInput {
                basis: g.basis().clone(),
                actor,
                command: GameCommand::Pass,
            })
            .expect("resolve_stack_with_conservation pass")
            .into_state();
    }
    panic!("resolve_stack_with_conservation exceeded 200 steps");
}

#[test]
fn oracle_2_noop_constant_zero_anomaly_and_card_conservation() {
    with_large_stack(|| {
        let v = oracle_vocab();
        let names = Arc::new(NameRules::literal_names());

        let plains = compile_spec(
            &v,
            &CardSpec {
                name: "Plains",
                type_line: "Basic Land \u{2014} Plains",
                mana_cost: None,
                pt: None,
                oracle_text: "{T}: Add {W}.",
            },
        );
        let bear = compile_spec(
            &v,
            &CardSpec {
                name: "Oracle Bear",
                type_line: "Creature \u{2014} Bear",
                mana_cost: Some("{0}"),
                pt: Some(("2", "2")),
                oracle_text: "",
            },
        );
        let named_effects: Vec<(&'static str, Program)> = vec![
            (
                "dies_watcher",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Blood Artist",
                        type_line: "Enchantment",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "Whenever a creature dies, each opponent loses 1 life.",
                    },
                ),
            ),
            (
                "direct_damage_player",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Bolt",
                        type_line: "Instant",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "Zero Bolt deals 3 damage to any target.",
                    },
                ),
            ),
            (
                "direct_damage_lethal",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Creature Bolt",
                        type_line: "Instant",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "Zero Creature Bolt deals 3 damage to target creature.",
                    },
                ),
            ),
            (
                "direct_damage_nonlethal",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Ping",
                        type_line: "Instant",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "Zero Ping deals 1 damage to target creature.",
                    },
                ),
            ),
            (
                "life_drain",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Siphon",
                        type_line: "Sorcery",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "Each opponent loses 2 life. You gain 2 life.",
                    },
                ),
            ),
            (
                "life_gain",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Salve",
                        type_line: "Instant",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "You gain 4 life.",
                    },
                ),
            ),
            (
                "card_draw",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Divination",
                        type_line: "Sorcery",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "Draw two cards.",
                    },
                ),
            ),
            (
                "token_create",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Raise the Alarm",
                        type_line: "Instant",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "Create two 1/1 white Soldier creature tokens.",
                    },
                ),
            ),
            (
                "plus_counters",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Reinforce",
                        type_line: "Sorcery",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "Put two +1/+1 counters on target creature.",
                    },
                ),
            ),
            (
                "destroy_creature",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Murder",
                        type_line: "Instant",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "Destroy target creature.",
                    },
                ),
            ),
            (
                "exile_creature",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Swords",
                        type_line: "Instant",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "Exile target creature. Its controller gains life equal to its power.",
                    },
                ),
            ),
            (
                "bounce_creature",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Unsummon",
                        type_line: "Instant",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "Return target creature to its owner's hand.",
                    },
                ),
            ),
            (
                "wrath",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Wrath",
                        type_line: "Sorcery",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "Destroy all creatures.",
                    },
                ),
            ),
            (
                "anthem",
                compile_spec(
                    &v,
                    &CardSpec {
                        name: "Zero Anthem",
                        type_line: "Enchantment",
                        mana_cost: Some("{0}"),
                        pt: None,
                        oracle_text: "Creatures you control get +1/+1.",
                    },
                ),
            ),
        ];

        let expected_cats: BTreeSet<&'static str> =
            named_effects.iter().map(|(cat, _)| *cat).collect();

        type TableConfig<'a> = (
            &'a str,
            Vec<SeatId>,
            TableVariant,
            BTreeMap<SeatId, TeamId>,
            u64,
        );
        let configs: [TableConfig<'_>; 4] = [
            (
                "2p",
                vec![P0, P1],
                TableVariant::StandardFfa,
                BTreeMap::new(),
                0xA001,
            ),
            (
                "3p_ffa",
                vec![P0, P1, P2],
                TableVariant::StandardFfa,
                BTreeMap::new(),
                0xA002,
            ),
            (
                "4p_ffa",
                vec![P0, P1, P2, P3],
                TableVariant::StandardFfa,
                BTreeMap::new(),
                0xA003,
            ),
            (
                "2hg",
                vec![P0, P1, P2, P3],
                TableVariant::TwoHeadedGiant,
                BTreeMap::from([
                    (P0, TeamId(0)),
                    (P1, TeamId(0)),
                    (P2, TeamId(1)),
                    (P3, TeamId(1)),
                ]),
                0xA004,
            ),
        ];

        for (label, seats, variant, seat_teams, rng_seed) in configs {
            let mut rng = SplitMix64::new(rng_seed);
            let mut cards = Vec::new();
            let mut bf_order = Vec::new();
            let mut seeded_by_owner: BTreeMap<SeatId, BTreeSet<CardId>> = BTreeMap::new();
            let mut cid_to_cat: BTreeMap<CardId, &'static str> = BTreeMap::new();
            let mut cid_to_slot: BTreeMap<CardId, (usize, usize)> = BTreeMap::new();
            let mut inv_perm: BTreeMap<SeatId, usize> = BTreeMap::new();
            let mut next_cid = 1u64;

            for (idx, &seat) in seats.iter().enumerate() {
                inv_perm.insert(seat, idx);
                for slot in 0..10usize {
                    let cid = CardId(next_cid);
                    next_cid += 1;
                    seeded_by_owner.entry(seat).or_default().insert(cid);
                    cid_to_slot.insert(cid, (idx, slot));
                    cards.push(SeedCard {
                        card: cid,
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: if slot % 2 == 0 {
                            plains.clone()
                        } else {
                            bear.clone()
                        },
                    });
                }
                // 3 bears per seat on battlefield so EVERY category has legal subjects!
                for b_slot in 0..3usize {
                    let cid = CardId(next_cid);
                    next_cid += 1;
                    seeded_by_owner.entry(seat).or_default().insert(cid);
                    cid_to_slot.insert(cid, (idx, 20 + b_slot));
                    bf_order.push(cid);
                    cards.push(SeedCard {
                        card: cid,
                        owner: seat,
                        destination: ObjectDestination::Battlefield { controller: seat },
                        program: bear.clone(),
                    });
                }
            }
            // Deal EVERY effect category across seats so EVERY topology tests ALL 12:
            // dies_watcher -> seats[0] (Turn 1), anthem -> seats[1], wrath -> last seat in turn order.
            for (cat_idx, (cat, prog)) in named_effects.iter().enumerate() {
                let owner = if *cat == "wrath" {
                    *seats.last().unwrap()
                } else {
                    seats[cat_idx % seats.len()]
                };
                let cid = CardId(next_cid);
                next_cid += 1;
                seeded_by_owner.entry(owner).or_default().insert(cid);
                cid_to_slot.insert(cid, (inv_perm[&owner], 50 + cat_idx));
                cid_to_cat.insert(cid, *cat);
                cards.push(SeedCard {
                    card: cid,
                    owner,
                    destination: ObjectDestination::Hand,
                    program: prog.clone(),
                });
            }

            let mut seed = GameSeed::with_uniform_life(
                seats.clone(),
                seats[0],
                cards,
                bf_order,
                vec![],
                40.into(),
                CombatRules::UnrestrictedFreeForAll,
                Arc::clone(&v),
                Arc::clone(&names),
            );
            seed.table_variant = variant;
            seed.seat_teams = seat_teams.clone();

            let context = GameContext::new(
                format!("oracle-2-{label}"),
                v.rules_revision().into(),
                "0000000000000000000000000000000000000000000000000000000000000000".into(),
                "oracle".into(),
                "commander".into(),
                v.id(),
                names.id(),
            )
            .expect("context");

            let mut game = GameState::initialize_scheduled(
                GameId((97200 + rng_seed).into()),
                context,
                seed,
                TurnStart {
                    number: 1,
                    step: Step::PrecombatMain,
                },
            )
            .expect("init oracle 2")
            .into_state();

            let mut topology_verified: BTreeSet<&'static str> = BTreeSet::new();
            let mut active_dies_watchers: Vec<(CardId, SeatId)> = Vec::new();
            let mut completed_target_turns = false;

            for ply in 0..350usize {
                assert_card_conservation(&game, &seeded_by_owner);
                if game.outcome().is_some() {
                    completed_target_turns = true;
                    break;
                }
                let pos = game.turn().unwrap().position();
                if pos.number > 4 {
                    completed_target_turns = true;
                    break;
                }
                if let Some(dec) = game.pending_decision() {
                    let did = dec.id();
                    let actor = dec.chooser();
                    let reply = canonical_frame_reply(
                        &game,
                        dec.frame(),
                        &inv_perm,
                        &cid_to_slot,
                        &mut rng,
                    );
                    game = game
                        .advance(GameInput {
                            basis: game.basis().clone(),
                            actor,
                            command: GameCommand::Reply {
                                decision: did,
                                choice: reply,
                            },
                        })
                        .unwrap_or_else(|e| panic!("{label} ply={ply} reply err: {e:?}"))
                        .into_state();
                    continue;
                }
                let &actor = game
                    .execution()
                    .window()
                    .unpassed_priority_holders()
                    .first()
                    .expect("priority holder");

                let stack_empty = game.execution().window().entries().is_empty();
                if stack_empty {
                    let actions = enumerate_canonical_actions(
                        &game,
                        actor,
                        &inv_perm,
                        &cid_to_slot,
                        &seat_teams,
                    );
                    let eval_cur = game.execution().evaluated_characteristics().unwrap();
                    // Priority: dies_watcher (0), anthem (1), targeted/other (2), wrath (3)
                    let cat_cast = actions
                        .iter()
                        .enumerate()
                        .filter_map(|(i, (_, cmd))| {
                            let (spell, target) = match cmd {
                                GameCommand::CastUntargeted { spell, .. } => (*spell, None),
                                GameCommand::CastPaid { spell, target, .. } => {
                                    (*spell, Some(*target))
                                }
                                _ => return None,
                            };
                            let cid = game.execution().window().cards().get(spell)?.card_id()?;
                            let cat = *cid_to_cat.get(&cid)?;
                            // Ensure wrath doesn't run before anthem, dies_watcher, and creature-target
                            // damage categories are verified
                            if cat == "wrath"
                                && (!topology_verified.contains("anthem")
                                    || active_dies_watchers.is_empty()
                                    || !topology_verified.contains("direct_damage_lethal")
                                    || !topology_verified.contains("direct_damage_nonlethal"))
                            {
                                return None;
                            }
                            match cat {
                                "direct_damage_player" => {
                                    if !matches!(target, Some(TargetRef::Player(_))) {
                                        return None;
                                    }
                                }
                                "direct_damage_lethal" => {
                                    let Some(TargetRef::Object(tid)) = target else {
                                        return None;
                                    };
                                    let t = eval_cur
                                        .get(tid)?
                                        .power_toughness
                                        .as_ref()?
                                        .derived
                                        .toughness
                                        .clone();
                                    let dmg = game
                                        .execution()
                                        .battlefield_marked_damage(tid)
                                        .unwrap_or_else(|| 0.into());
                                    if dmg.plus(&3.into()) < t {
                                        return None;
                                    }
                                }
                                "direct_damage_nonlethal" => {
                                    let Some(TargetRef::Object(tid)) = target else {
                                        return None;
                                    };
                                    let t = eval_cur
                                        .get(tid)?
                                        .power_toughness
                                        .as_ref()?
                                        .derived
                                        .toughness
                                        .clone();
                                    let dmg = game
                                        .execution()
                                        .battlefield_marked_damage(tid)
                                        .unwrap_or_else(|| 0.into());
                                    if dmg.plus(&1.into()) >= t {
                                        return None;
                                    }
                                }
                                _ => {}
                            }
                            let prio = match cat {
                                "dies_watcher" => 0u8,
                                "anthem" => 1u8,
                                "wrath" => 3u8,
                                _ => 2u8,
                            };
                            Some((prio, i))
                        })
                        .min_by_key(|&(p, i)| (p, i))
                        .map(|(_, i)| i);

                    if let Some(idx) = cat_cast {
                        let cmd = actions[idx].1.clone();
                        let (spell_oid, chosen_target) = match &cmd {
                            GameCommand::CastUntargeted { spell, .. } => (*spell, None),
                            GameCommand::CastPaid { spell, target, .. } => (*spell, Some(*target)),
                            _ => unreachable!(),
                        };
                        let spell_cid = game
                            .execution()
                            .window()
                            .cards()
                            .get(spell_oid)
                            .and_then(|o| o.card_id())
                            .expect("spell card_id");
                        let cat = *cid_to_cat.get(&spell_cid).expect("category");

                        // Advance cast so spell is ON THE STACK before snapshotting pre-resolution state!
                        game = game
                            .advance(GameInput {
                                basis: game.basis().clone(),
                                actor,
                                command: cmd,
                            })
                            .unwrap_or_else(|e| panic!("{label} ply={ply} cast {cat} err: {e:?}"))
                            .into_state();
                        assert_card_conservation(&game, &seeded_by_owner);

                        // Capture exact per-seat, per-object pre-resolution state:
                        let lives_before: BTreeMap<SeatId, RulesInteger> = game
                            .execution()
                            .window()
                            .participants()
                            .iter()
                            .filter_map(|&s| Some((s, game.execution().life_total(s)?.clone())))
                            .collect();
                        let eval_before = game.execution().evaluated_characteristics().unwrap();
                        let hands_before: BTreeMap<SeatId, usize> = game
                            .execution()
                            .window()
                            .participants()
                            .iter()
                            .map(|&s| {
                                (
                                    s,
                                    game.execution()
                                        .window()
                                        .cards()
                                        .iter()
                                        .filter(|o| o.zone() == ObjectZone::Hand(s))
                                        .count(),
                                )
                            })
                            .collect();
                        let libs_before: BTreeMap<SeatId, usize> = game
                            .execution()
                            .window()
                            .participants()
                            .iter()
                            .map(|&s| (s, game.execution().window().cards().library(s).len()))
                            .collect();
                        let tokens_before: BTreeSet<ObjectId> = game
                            .execution()
                            .window()
                            .cards()
                            .iter()
                            .filter(|o| {
                                o.zone() == ObjectZone::Battlefield && o.card_id().is_none()
                            })
                            .map(|o| o.id())
                            .collect();
                        let bf_creatures_before: Vec<(
                            ObjectId,
                            Option<CardId>,
                            SeatId,
                            Option<SeatId>,
                        )> = eval_before
                            .objects
                            .values()
                            .filter(|o| o.zone == ObjectZone::Battlefield && o.is_creature())
                            .map(|o| {
                                let phys = game
                                    .execution()
                                    .window()
                                    .cards()
                                    .get(o.object)
                                    .expect("battlefield creature card");
                                (o.object, phys.card_id(), phys.owner(), o.controller)
                            })
                            .collect();
                        let actor_creatures_before: BTreeMap<
                            ObjectId,
                            (RulesInteger, RulesInteger),
                        > = eval_before
                            .objects
                            .values()
                            .filter(|o| {
                                o.zone == ObjectZone::Battlefield
                                    && o.is_creature()
                                    && o.controller == Some(actor)
                            })
                            .filter_map(|o| {
                                let pt = o.power_toughness.as_ref()?;
                                Some((
                                    o.object,
                                    (pt.derived.power.clone(), pt.derived.toughness.clone()),
                                ))
                            })
                            .collect();
                        let non_actor_creatures_before: BTreeMap<
                            ObjectId,
                            (RulesInteger, RulesInteger),
                        > = eval_before
                            .objects
                            .values()
                            .filter(|o| {
                                o.zone == ObjectZone::Battlefield
                                    && o.is_creature()
                                    && o.controller != Some(actor)
                            })
                            .filter_map(|o| {
                                let pt = o.power_toughness.as_ref()?;
                                Some((
                                    o.object,
                                    (pt.derived.power.clone(), pt.derived.toughness.clone()),
                                ))
                            })
                            .collect();

                        // Capture exact target info BEFORE resolution:
                        let target_info = chosen_target.map(|t| match t {
                            TargetRef::Object(tid) => {
                                let view = eval_before.get(tid).expect("target view before");
                                let phys = game
                                    .execution()
                                    .window()
                                    .cards()
                                    .get(tid)
                                    .expect("target card before");
                                let cid = phys.card_id();
                                let owner = phys.owner();
                                let pt = view.power_toughness.as_ref().map(|p| {
                                    (p.derived.power.clone(), p.derived.toughness.clone())
                                });
                                let plus_cnt = game
                                    .execution()
                                    .permanent_counter_count(tid, CounterKind::PlusOne);
                                let dmg_before = game
                                    .execution()
                                    .battlefield_marked_damage(tid)
                                    .unwrap_or_else(|| 0.into());
                                (
                                    Some((
                                        tid,
                                        cid,
                                        owner,
                                        view.controller,
                                        pt,
                                        plus_cnt,
                                        dmg_before,
                                    )),
                                    None,
                                )
                            }
                            TargetRef::Player(tp) => (None, Some(tp)),
                            TargetRef::Stack(_) => (None, None),
                        });

                        let live_watchers: Vec<SeatId> = active_dies_watchers
                            .iter()
                            .filter(|(w_cid, _)| {
                                zone_of(&game, *w_cid) == Some(ObjectZone::Battlefield)
                            })
                            .map(|&(_, w_ctrl)| w_ctrl)
                            .collect();

                        // Resolve spell WITH card-conservation check on EVERY intermediate ply!
                        game = resolve_stack_with_conservation(game, &seeded_by_owner);

                        let eval_after = game.execution().evaluated_characteristics().unwrap();
                        let life_after = |s: SeatId| {
                            game.execution()
                                .life_total(s)
                                .cloned()
                                .unwrap_or_else(|| 0.into())
                        };
                        let life_before =
                            |s: SeatId| lives_before.get(&s).cloned().unwrap_or_else(|| 0.into());
                        // Expected dies-watcher drain on `seat` when `deaths` creatures die:
                        let watcher_loss_for = |seat: SeatId, deaths: i64| -> i64 {
                            if variant == TableVariant::TwoHeadedGiant {
                                // In 2HG, shared team loses 1 per opponent on that team per watcher per death!
                                let my_team = seat_teams.get(&seat).copied();
                                let team_size = seats
                                    .iter()
                                    .filter(|s| seat_teams.get(s).copied() == my_team)
                                    .count() as i64;
                                let enemy_watchers = live_watchers
                                    .iter()
                                    .filter(|&&w| !are_teammates(&seat_teams, w, seat))
                                    .count()
                                    as i64;
                                enemy_watchers * team_size * deaths
                            } else {
                                let enemy_watchers =
                                    live_watchers.iter().filter(|&&w| w != seat).count() as i64;
                                enemy_watchers * deaths
                            }
                        };

                        let hand_after = |s: SeatId| -> usize {
                            game.execution()
                                .window()
                                .cards()
                                .iter()
                                .filter(|o| o.zone() == ObjectZone::Hand(s))
                                .count()
                        };
                        let lib_after = |s: SeatId| -> usize {
                            game.execution().window().cards().library(s).len()
                        };

                        match cat {
                            "direct_damage_player" => {
                                let Some((None, Some(tp))) = target_info else {
                                    panic!("{label}: direct_damage_player missing player target");
                                };
                                for &s in game.execution().window().participants() {
                                    let expected = if s == tp
                                        || (variant == TableVariant::TwoHeadedGiant
                                            && are_teammates(&seat_teams, tp, s))
                                    {
                                        life_before(s).minus(&3.into())
                                    } else {
                                        life_before(s)
                                    };
                                    assert_eq!(
                                        life_after(s),
                                        expected,
                                        "{label}: direct_damage_player exact life delta for seat {s:?}!"
                                    );
                                }
                                topology_verified.insert(cat);
                            }
                            "direct_damage_lethal" => {
                                let Some((
                                    Some((tid, cid, owner, _, pt_before, _, dmg_before)),
                                    None,
                                )) = target_info
                                else {
                                    panic!("{label}: direct_damage_lethal missing creature target");
                                };
                                let (_, t) = pt_before.expect("lethal target pt");
                                assert!(
                                    dmg_before.plus(&3.into()) >= t,
                                    "{label}: direct_damage_lethal target must take lethal damage!"
                                );
                                if let Some(c) = cid {
                                    assert_eq!(
                                        zone_of(&game, c),
                                        Some(ObjectZone::Graveyard(owner)),
                                        "{label}: direct_damage_lethal must send exact target {c:?} to owner's graveyard!"
                                    );
                                } else {
                                    assert!(
                                        game.execution().window().cards().get(tid).is_none(),
                                        "{label}: direct_damage_lethal must destroy exact token target!"
                                    );
                                }
                                for &s in game.execution().window().participants() {
                                    let wloss = watcher_loss_for(s, 1);
                                    assert_eq!(
                                        life_after(s),
                                        life_before(s).minus(&wloss.into()),
                                        "{label}: direct_damage_lethal + dies_watcher exact life delta for {s:?}!"
                                    );
                                }
                                if !live_watchers.is_empty() {
                                    topology_verified.insert("dies_watcher");
                                }
                                topology_verified.insert(cat);
                            }
                            "direct_damage_nonlethal" => {
                                let Some((Some((tid, cid, _, _, pt_before, _, dmg_before)), None)) =
                                    target_info
                                else {
                                    panic!(
                                        "{label}: direct_damage_nonlethal missing creature target"
                                    );
                                };
                                let (_, t) = pt_before.expect("non-lethal target pt");
                                assert!(
                                    dmg_before.plus(&1.into()) < t,
                                    "{label}: direct_damage_nonlethal target must survive 1 damage!"
                                );
                                if let Some(c) = cid {
                                    assert_eq!(
                                        zone_of(&game, c),
                                        Some(ObjectZone::Battlefield),
                                        "{label}: direct_damage_nonlethal target {c:?} must remain on battlefield!"
                                    );
                                }
                                assert_eq!(
                                    game.execution()
                                        .battlefield_marked_damage(tid)
                                        .unwrap_or_else(|| 0.into()),
                                    dmg_before.plus(&1.into()),
                                    "{label}: direct_damage_nonlethal must mark exact +1 damage on target {tid:?}!"
                                );
                                for &s in game.execution().window().participants() {
                                    assert_eq!(
                                        life_after(s),
                                        life_before(s),
                                        "{label}: direct_damage_nonlethal must not change life for {s:?}!"
                                    );
                                }
                                topology_verified.insert(cat);
                            }
                            "life_drain" => {
                                for &s in game.execution().window().participants() {
                                    if s == actor
                                        || (variant == TableVariant::TwoHeadedGiant
                                            && are_teammates(&seat_teams, actor, s))
                                    {
                                        assert_eq!(
                                            life_after(s),
                                            life_before(s).plus(&2.into()),
                                            "{label}: life_drain must heal actor/teammate {s:?} by exact +2!"
                                        );
                                    } else if !are_teammates(&seat_teams, actor, s) {
                                        let expected_loss: i64 =
                                            if variant == TableVariant::TwoHeadedGiant {
                                                4
                                            } else {
                                                2
                                            };
                                        assert_eq!(
                                            life_after(s),
                                            life_before(s).minus(&expected_loss.into()),
                                            "{label}: life_drain must drain opponent {s:?} by exact {expected_loss}!"
                                        );
                                    } else {
                                        assert_eq!(
                                            life_after(s),
                                            life_before(s),
                                            "{label}: life_drain must not change unaffected seat {s:?}!"
                                        );
                                    }
                                }
                                topology_verified.insert(cat);
                            }
                            "life_gain" => {
                                for &s in game.execution().window().participants() {
                                    let expected = if s == actor
                                        || (variant == TableVariant::TwoHeadedGiant
                                            && are_teammates(&seat_teams, actor, s))
                                    {
                                        life_before(s).plus(&4.into())
                                    } else {
                                        life_before(s)
                                    };
                                    assert_eq!(
                                        life_after(s),
                                        expected,
                                        "{label}: life_gain exact per-seat life delta for {s:?}!"
                                    );
                                }
                                topology_verified.insert(cat);
                            }
                            "card_draw" => {
                                for &s in game.execution().window().participants() {
                                    let hb = hands_before[&s];
                                    let lb = libs_before[&s];
                                    if s == actor {
                                        assert_eq!(
                                            hand_after(s),
                                            hb + 2,
                                            "{label}: card_draw must add exact 2 cards to actor {s:?}'s hand!"
                                        );
                                        assert_eq!(
                                            lib_after(s) + 2,
                                            lb,
                                            "{label}: card_draw must remove exact 2 cards from actor {s:?}'s library!"
                                        );
                                    } else {
                                        assert_eq!(
                                            hand_after(s),
                                            hb,
                                            "{label}: card_draw must NOT change non-actor {s:?}'s hand!"
                                        );
                                        assert_eq!(
                                            lib_after(s),
                                            lb,
                                            "{label}: card_draw must NOT change non-actor {s:?}'s library!"
                                        );
                                    }
                                }
                                topology_verified.insert(cat);
                            }
                            "token_create" => {
                                let new_tokens: Vec<ObjectId> = game
                                    .execution()
                                    .window()
                                    .cards()
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Battlefield
                                            && o.card_id().is_none()
                                            && !tokens_before.contains(&o.id())
                                    })
                                    .map(|o| o.id())
                                    .collect();
                                assert_eq!(
                                    new_tokens.len(),
                                    2,
                                    "{label}: token_create must create exact 2 new tokens!"
                                );
                                for tid in new_tokens {
                                    let view = eval_after.get(tid).expect("new token view");
                                    assert_eq!(view.controller, Some(actor));
                                    assert!(view.is_creature());
                                }
                                topology_verified.insert(cat);
                            }
                            "plus_counters" => {
                                let Some((Some((tid, _, _, _, pt_before, plus_before, _)), None)) =
                                    target_info
                                else {
                                    panic!("{label}: plus_counters missing target");
                                };
                                let plus_after = game
                                    .execution()
                                    .permanent_counter_count(tid, CounterKind::PlusOne);
                                assert_eq!(
                                    plus_after,
                                    plus_before.plus(&2.into()),
                                    "{label}: plus_counters must place exact +2 +1/+1 counters on exact target {tid:?}!"
                                );
                                let (p0, t0) = pt_before.expect("target pt before");
                                let pt_after = eval_after
                                    .get(tid)
                                    .and_then(|o| o.power_toughness.as_ref())
                                    .expect("target pt after");
                                assert_eq!(pt_after.derived.power, p0.plus(&2.into()));
                                assert_eq!(pt_after.derived.toughness, t0.plus(&2.into()));
                                topology_verified.insert(cat);
                            }
                            "destroy_creature" => {
                                let Some((Some((tid, cid, owner, _, _, _, _)), None)) = target_info
                                else {
                                    panic!("{label}: destroy_creature missing target");
                                };
                                if let Some(c) = cid {
                                    assert_eq!(
                                        zone_of(&game, c),
                                        Some(ObjectZone::Graveyard(owner)),
                                        "{label}: destroy_creature must move exact target {c:?} to owner's Graveyard (NOT Exile/Hand)!"
                                    );
                                } else {
                                    assert!(game.execution().window().cards().get(tid).is_none());
                                }
                                for &s in game.execution().window().participants() {
                                    let wloss = watcher_loss_for(s, 1);
                                    assert_eq!(
                                        life_after(s),
                                        life_before(s).minus(&wloss.into()),
                                        "{label}: destroy_creature + dies_watcher exact life delta for {s:?}!"
                                    );
                                }
                                if !live_watchers.is_empty() {
                                    topology_verified.insert("dies_watcher");
                                }
                                topology_verified.insert(cat);
                            }
                            "exile_creature" => {
                                let Some((Some((tid, cid, _, ctrl, pt_before, _, _)), None)) =
                                    target_info
                                else {
                                    panic!("{label}: exile_creature missing target");
                                };
                                if let Some(c) = cid {
                                    assert_eq!(
                                        zone_of(&game, c),
                                        Some(ObjectZone::Exile),
                                        "{label}: exile_creature must move exact target {c:?} to Exile!"
                                    );
                                } else {
                                    assert!(game.execution().window().cards().get(tid).is_none());
                                }
                                let (pwr, _) = pt_before.expect("exiled creature pt");
                                let target_ctrl = ctrl.expect("exiled creature controller");
                                for &s in game.execution().window().participants() {
                                    let expected = if s == target_ctrl
                                        || (variant == TableVariant::TwoHeadedGiant
                                            && are_teammates(&seat_teams, target_ctrl, s))
                                    {
                                        life_before(s).plus(&pwr)
                                    } else {
                                        life_before(s)
                                    };
                                    assert_eq!(
                                        life_after(s),
                                        expected,
                                        "{label}: exile_creature exact per-seat life delta for {s:?}!"
                                    );
                                }
                                topology_verified.insert(cat);
                            }
                            "bounce_creature" => {
                                let Some((Some((tid, cid, owner, _, _, _, _)), None)) = target_info
                                else {
                                    panic!("{label}: bounce_creature missing target");
                                };
                                if let Some(c) = cid {
                                    assert_eq!(
                                        zone_of(&game, c),
                                        Some(ObjectZone::Hand(owner)),
                                        "{label}: bounce_creature must return exact target {c:?} to owner {owner:?}'s Hand!"
                                    );
                                } else {
                                    assert!(game.execution().window().cards().get(tid).is_none());
                                }
                                for &s in game.execution().window().participants() {
                                    let expected_hand =
                                        hands_before[&s] + usize::from(cid.is_some() && s == owner);
                                    assert_eq!(
                                        hand_after(s),
                                        expected_hand,
                                        "{label}: bounce_creature exact hand delta for {s:?}!"
                                    );
                                    assert_eq!(
                                        life_after(s),
                                        life_before(s),
                                        "{label}: bounce_creature must not change life for {s:?}!"
                                    );
                                }
                                topology_verified.insert(cat);
                            }
                            "wrath" => {
                                assert!(
                                    !bf_creatures_before.is_empty(),
                                    "{label}: wrath must run while creatures exist on battlefield"
                                );
                                let bf_creatures_after = eval_after
                                    .objects
                                    .values()
                                    .filter(|o| {
                                        o.zone == ObjectZone::Battlefield && o.is_creature()
                                    })
                                    .count();
                                assert_eq!(bf_creatures_after, 0);
                                for &(oid, cid, owner, _) in &bf_creatures_before {
                                    if let Some(c) = cid {
                                        assert_eq!(
                                            zone_of(&game, c),
                                            Some(ObjectZone::Graveyard(owner)),
                                            "{label}: wrath must move {c:?} to owner's Graveyard!"
                                        );
                                    } else {
                                        assert!(
                                            game.execution().window().cards().get(oid).is_none()
                                        );
                                    }
                                }
                                let deaths = bf_creatures_before.len() as i64;
                                for &s in game.execution().window().participants() {
                                    let wloss = watcher_loss_for(s, deaths);
                                    assert_eq!(
                                        life_after(s),
                                        life_before(s).minus(&wloss.into()),
                                        "{label}: wrath + dies_watcher exact life delta for {s:?}!"
                                    );
                                }
                                if !live_watchers.is_empty() {
                                    topology_verified.insert("dies_watcher");
                                }
                                topology_verified.insert(cat);
                            }
                            "anthem" => {
                                assert_eq!(
                                    zone_of(&game, spell_cid),
                                    Some(ObjectZone::Battlefield)
                                );
                                assert!(
                                    !actor_creatures_before.is_empty(),
                                    "{label}: anthem must be cast while actor controls creatures"
                                );
                                for (&cid_oid, (p0, t0)) in &actor_creatures_before {
                                    let pt_after = eval_after
                                        .get(cid_oid)
                                        .and_then(|o| o.power_toughness.as_ref())
                                        .expect("actor creature pt after anthem");
                                    assert_eq!(
                                        (
                                            pt_after.derived.power.clone(),
                                            pt_after.derived.toughness.clone()
                                        ),
                                        (p0.plus(&1.into()), t0.plus(&1.into())),
                                        "{label}: anthem must buff actor's creature {cid_oid:?} by exact +1/+1!"
                                    );
                                }
                                for (&cid_oid, (p0, t0)) in &non_actor_creatures_before {
                                    let pt_after = eval_after
                                        .get(cid_oid)
                                        .and_then(|o| o.power_toughness.as_ref())
                                        .expect("non-actor creature pt after anthem");
                                    assert_eq!(
                                        (
                                            pt_after.derived.power.clone(),
                                            pt_after.derived.toughness.clone()
                                        ),
                                        (p0.clone(), t0.clone()),
                                        "{label}: anthem must NOT buff non-actor creature {cid_oid:?}!"
                                    );
                                }
                                topology_verified.insert(cat);
                            }
                            "dies_watcher" => {
                                assert_eq!(
                                    zone_of(&game, spell_cid),
                                    Some(ObjectZone::Battlefield)
                                );
                                active_dies_watchers.push((spell_cid, actor));
                            }
                            other => panic!("unexpected category {other}"),
                        }
                        continue;
                    }

                    // Non-category actions: play lands / cast bears / pass
                    let non_pass = actions
                        .iter()
                        .filter(|(k, _)| !matches!(k, CanonicalActionKey::PassPriority(_)))
                        .count();
                    let pick = if non_pass > 0 && rng.next_usize(100) < 70 {
                        rng.next_usize(non_pass)
                    } else {
                        actions.len() - 1
                    };
                    let cmd = actions[pick].1.clone();
                    game = game
                        .advance(GameInput {
                            basis: game.basis().clone(),
                            actor,
                            command: cmd,
                        })
                        .unwrap_or_else(|e| panic!("{label} ply={ply} cmd err: {e:?}"))
                        .into_state();
                } else {
                    game = game
                        .advance(GameInput {
                            basis: game.basis().clone(),
                            actor,
                            command: GameCommand::Pass,
                        })
                        .expect("pass")
                        .into_state();
                }
            }

            // Strict per-topology progress check (must complete 4 full turns OR reach terminal outcome!)
            assert!(
                completed_target_turns,
                "{label}: game livelocked before completing 4 full turns (stuck at {:?})!",
                game.turn().map(|t| t.position())
            );
            // Strict per-topology category coverage (NEVER masked across topologies!)
            assert_eq!(
                topology_verified,
                expected_cats,
                "{label}: topology missing verified exact-delta categories: {:?}",
                expected_cats
                    .difference(&topology_verified)
                    .collect::<Vec<_>>()
            );
        }
    });
}

// ===========================================================================
// ORACLE 3: Mid-Resolution Clone Determinism & Error-Rollback Purity Oracle
// ===========================================================================

#[test]
fn oracle_3_mid_resolution_clone_determinism_and_error_rollback_purity() {
    with_large_stack(|| {
        let v = oracle_vocab();
        let names = Arc::new(NameRules::literal_names());

        let plains = compile_spec(
            &v,
            &CardSpec {
                name: "Plains",
                type_line: "Basic Land \u{2014} Plains",
                mana_cost: None,
                pt: None,
                oracle_text: "{T}: Add {W}.",
            },
        );
        let bear = compile_spec(
            &v,
            &CardSpec {
                name: "Clone Bear",
                type_line: "Creature \u{2014} Bear",
                mana_cost: Some("{0}"),
                pt: Some(("2", "2")),
                oracle_text: "",
            },
        );
        let trample_behemoth = compile_spec(
            &v,
            &CardSpec {
                name: "Clone Behemoth",
                type_line: "Creature \u{2014} Beast",
                mana_cost: Some("{0}"),
                pt: Some(("5", "5")),
                oracle_text: "Trample",
            },
        );
        let scry_drake = compile_spec(
            &v,
            &CardSpec {
                name: "Clone Scry Drake",
                type_line: "Creature \u{2014} Merfolk Wizard",
                mana_cost: Some("{0}"),
                pt: Some(("2", "2")),
                oracle_text: "When Clone Scry Drake enters, scry 2.",
            },
        );
        let furnace = compile_spec(
            &v,
            &CardSpec {
                name: "Clone Furnace",
                type_line: "Enchantment",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "If a source would deal damage to a permanent or player, it deals double that damage to that permanent or player instead.",
            },
        );
        let torbran = compile_spec(
            &v,
            &CardSpec {
                name: "Clone Torbran",
                type_line: "Creature \u{2014} Giant",
                mana_cost: Some("{0}"),
                pt: Some(("2", "4")),
                oracle_text: "If a red source you control would deal damage to an opponent or a permanent an opponent controls, it deals that much damage plus 2 instead.",
            },
        );
        let shock = compile_spec(
            &v,
            &CardSpec {
                name: "Clone Shock",
                type_line: "Instant",
                mana_cost: Some("{R}"),
                pt: None,
                oracle_text: "Clone Shock deals 2 damage to any target.",
            },
        );
        let mountain = compile_spec(
            &v,
            &CardSpec {
                name: "Mountain",
                type_line: "Basic Land \u{2014} Mountain",
                mana_cost: None,
                pt: None,
                oracle_text: "{T}: Add {R}.",
            },
        );
        let costly_wrath = compile_spec(
            &v,
            &CardSpec {
                name: "Costly Wrath",
                type_line: "Sorcery",
                mana_cost: Some("{2}{W}{W}"),
                pt: None,
                oracle_text: "Destroy all creatures.",
            },
        );
        let draw_three = compile_spec(
            &v,
            &CardSpec {
                name: "Clone Draw",
                type_line: "Sorcery",
                mana_cost: Some("{0}"),
                pt: None,
                oracle_text: "Draw three cards.",
            },
        );

        let build_seed = || {
            let mut cards = Vec::new();
            let mut cid = 1u64;
            for seat in [P0, P1] {
                for _ in 0..14 {
                    cards.push(SeedCard {
                        card: CardId(cid),
                        owner: seat,
                        destination: ObjectDestination::LibraryTop,
                        program: plains.clone(),
                    });
                    cid += 1;
                }
            }
            let mtn0 = CardId(cid);
            cid += 1;
            let land0_a = CardId(cid);
            cid += 1;
            let land0_b = CardId(cid);
            cid += 1;
            let furnace_c = CardId(cid);
            cid += 1;
            let torbran_c = CardId(cid);
            cid += 1;
            let behemoth_c = CardId(cid);
            cid += 1;
            let p1_bear_c = CardId(cid);
            cid += 1;
            let drake_c = CardId(cid);
            cid += 1;
            let shock_c = CardId(cid);
            cid += 1;
            let costly_c = CardId(cid);
            cid += 1;
            let draw1_c = CardId(cid);
            cid += 1;
            let draw2_c = CardId(cid);
            cid += 1;
            let draw3_c = CardId(cid);

            cards.extend([
                SeedCard {
                    card: mtn0,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: mountain.clone(),
                },
                SeedCard {
                    card: furnace_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: furnace.clone(),
                },
                SeedCard {
                    card: torbran_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: torbran.clone(),
                },
                SeedCard {
                    card: behemoth_c,
                    owner: P0,
                    destination: ObjectDestination::Battlefield { controller: P0 },
                    program: trample_behemoth.clone(),
                },
                SeedCard {
                    card: p1_bear_c,
                    owner: P1,
                    destination: ObjectDestination::Battlefield { controller: P1 },
                    program: bear.clone(),
                },
                SeedCard {
                    card: land0_a,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: plains.clone(),
                },
                SeedCard {
                    card: land0_b,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: plains.clone(),
                },
                SeedCard {
                    card: drake_c,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: scry_drake.clone(),
                },
                SeedCard {
                    card: shock_c,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: shock.clone(),
                },
                SeedCard {
                    card: costly_c,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: costly_wrath.clone(),
                },
                SeedCard {
                    card: draw1_c,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: draw_three.clone(),
                },
                SeedCard {
                    card: draw2_c,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: draw_three.clone(),
                },
                SeedCard {
                    card: draw3_c,
                    owner: P0,
                    destination: ObjectDestination::Hand,
                    program: draw_three.clone(),
                },
            ]);

            let seed = GameSeed::with_uniform_life(
                vec![P0, P1],
                P0,
                cards,
                vec![mtn0, furnace_c, torbran_c, behemoth_c, p1_bear_c],
                vec![],
                40.into(),
                CombatRules::UnrestrictedFreeForAll,
                Arc::clone(&v),
                Arc::clone(&names),
            );
            let context = GameContext::new(
                "oracle-3-clone-det".into(),
                v.rules_revision().into(),
                "0000000000000000000000000000000000000000000000000000000000000000".into(),
                "oracle".into(),
                "standard".into(),
                v.id(),
                names.id(),
            )
            .expect("context");
            let state = GameState::initialize_scheduled(
                GameId(97300u64.into()),
                context,
                seed,
                TurnStart {
                    number: 1,
                    step: Step::Untap,
                },
            )
            .expect("init oracle 3")
            .into_state();
            let state = pass_to_step(state, 1, Step::PrecombatMain);
            (
                state, mtn0, land0_a, land0_b, behemoth_c, p1_bear_c, drake_c, shock_c, costly_c,
                draw1_c, draw2_c, draw3_c,
            )
        };

        let (
            mut g,
            mtn0,
            land0_a,
            land0_b,
            behemoth_c,
            p1_bear_c,
            drake_c,
            shock_c,
            costly_c,
            draw1_c,
            draw2_c,
            draw3_c,
        ) = build_seed();
        let mut transcript: Vec<GameInput> = Vec::new();
        let mut prompts_seen: BTreeSet<&'static str> = BTreeSet::new();

        // Helper that probes an illegal command, asserts exact rejection predicate, AND verifies
        // the live state `g` is bit-identical before & after probing!
        fn assert_illegal_probe<F: FnOnce(&GameError) -> bool>(
            state: &GameState,
            actor: SeatId,
            command: GameCommand,
            label: &str,
            expected_err: F,
        ) {
            let before = state.clone();
            let err = state
                .advance(GameInput {
                    basis: state.basis().clone(),
                    actor,
                    command,
                })
                .expect_err(label);
            assert_no_engine_fault(&err, label);
            assert!(
                expected_err(&err),
                "{label}: unexpected rejection variant: {err:?}"
            );
            assert_eq!(*state, before, "{label}: probed state mutated!");
        }

        let mut step_checked =
            |state: GameState, actor: SeatId, command: GameCommand| -> GameState {
                let input = GameInput {
                    basis: state.basis().clone(),
                    actor,
                    command,
                };
                let clone_a = state.clone();
                let clone_b = state.clone();
                let next_a = clone_a
                    .advance(input.clone())
                    .unwrap_or_else(|e| panic!("step_checked failed on {:?}: {e:?}", input.command))
                    .into_state();
                let next_b = clone_b
                    .advance(input.clone())
                    .expect("clone_b identical advance")
                    .into_state();
                assert_eq!(
                    next_a, next_b,
                    "NON-DETERMINISM: cloned GameStates diverged on identical GameInput!"
                );
                transcript.push(input);
                next_a
            };

        // Illegal probe #1: wrong actor passes priority -> exact PriorityError::WrongPlayer!
        assert_illegal_probe(&g, P1, GameCommand::Pass, "wrong-actor pass", |e| {
            matches!(
                e,
                GameError::Effect(EffectError::Window(StackWindowError::Priority(
                    PriorityError::WrongPlayer
                )))
            )
        });

        // Illegal probe #2: cast {2}{W}{W} spell with 0 mana -> exact InvalidManaPayment / InsufficientMana!
        assert_illegal_probe(
            &g,
            P0,
            GameCommand::CastUntargeted {
                spell: find_card(&g, costly_c),
                payment: Some(spend(&[])),
            },
            "underpaid cast",
            |e| {
                matches!(
                    e,
                    GameError::Effect(
                        EffectError::InvalidManaPayment(_) | EffectError::InsufficientMana
                    )
                )
            },
        );

        // Play first land, then probe illegal second land play -> exact TurnError::LandLimitReached!
        let land0_a_id = find_card(&g, land0_a);
        g = step_checked(g, P0, GameCommand::PlayLand { land: land0_a_id });
        assert_illegal_probe(
            &g,
            P0,
            GameCommand::PlayLand {
                land: find_card(&g, land0_b),
            },
            "second land play",
            |e| matches!(e, GameError::Turn(TurnError::LandLimitReached)),
        );

        // Cast Scry Drake -> triggers Scry 2 mid-resolution prompt!
        let drake_id = find_card(&g, drake_c);
        g = step_checked(
            g,
            P0,
            GameCommand::CastUntargeted {
                spell: drake_id,
                payment: None,
            },
        );
        for _ in 0..20 {
            if let Some(dec) = g.pending_decision() {
                let did = dec.id();
                let actor = dec.chooser();
                let frame = dec.frame();
                if matches!(frame, RuleFrame::LibraryTop(_)) {
                    prompts_seen.insert("scry");
                    assert_illegal_probe(&g, P1, GameCommand::Pass, "pass during scry", |e| {
                        matches!(e, GameError::DecisionRequired)
                    });
                }
                let reply = deterministic_frame_reply(&g, frame);
                g = step_checked(
                    g,
                    actor,
                    GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                );
                continue;
            }
            if g.execution().window().entries().is_empty() {
                break;
            }
            let &actor = g
                .execution()
                .window()
                .unpassed_priority_holders()
                .first()
                .unwrap();
            g = step_checked(g, actor, GameCommand::Pass);
        }

        // Tap Mountain & cast Clone Shock at P1 -> triggers CR 616.1 DamageOrder prompt!
        let mtn_id = find_card(&g, mtn0);
        g = step_checked(
            g,
            P0,
            GameCommand::ActivateMana {
                source: mtn_id,
                ability: ManaAbilityRef::BasicLand(spellwake_engine::land::BasicLandType::Mountain),
            },
        );
        let shock_id = find_card(&g, shock_c);
        g = step_checked(
            g,
            P0,
            GameCommand::CastPaid {
                spell: shock_id,
                target: TargetRef::Player(P1),
                payment: spend(&[(ManaType::Red, 1)]),
            },
        );
        for _ in 0..20 {
            if let Some(dec) = g.pending_decision() {
                let did = dec.id();
                let actor = dec.chooser();
                let frame = dec.frame();
                if matches!(frame, RuleFrame::Damage(DamageDecision::Order(_))) {
                    prompts_seen.insert("damage_order");
                    // Wrong chooser replying to DamageOrder -> exact GameError::WrongChooser!
                    assert_illegal_probe(
                        &g,
                        P0,
                        GameCommand::Reply {
                            decision: did,
                            choice: deterministic_frame_reply(&g, frame),
                        },
                        "wrong chooser on DamageOrder",
                        |e| matches!(e, GameError::WrongChooser),
                    );
                }
                let reply = deterministic_frame_reply(&g, frame);
                g = step_checked(
                    g,
                    actor,
                    GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                );
                continue;
            }
            if g.execution().window().entries().is_empty() {
                break;
            }
            let &actor = g
                .execution()
                .window()
                .unpassed_priority_holders()
                .first()
                .unwrap();
            g = step_checked(g, actor, GameCommand::Pass);
        }

        // Draw cards so hand exceeds 7 -> will trigger CleanupDiscard at Turn 1 Cleanup!
        for d_c in [draw1_c, draw2_c, draw3_c] {
            let draw_id = find_card(&g, d_c);
            g = step_checked(
                g,
                P0,
                GameCommand::CastUntargeted {
                    spell: draw_id,
                    payment: None,
                },
            );
            while !g.execution().window().entries().is_empty() || g.pending_decision().is_some() {
                if let Some(dec) = g.pending_decision() {
                    let did = dec.id();
                    let actor = dec.chooser();
                    let reply = deterministic_frame_reply(&g, dec.frame());
                    g = step_checked(
                        g,
                        actor,
                        GameCommand::Reply {
                            decision: did,
                            choice: reply,
                        },
                    );
                } else {
                    let &actor = g
                        .execution()
                        .window()
                        .unpassed_priority_holders()
                        .first()
                        .unwrap();
                    g = step_checked(g, actor, GameCommand::Pass);
                }
            }
        }

        // Advance through Combat & CleanupDiscard into Turn 2!
        let mut attacked = false;
        let mut blocked = false;
        for _ in 0..80 {
            if g.turn().unwrap().position().number >= 2 {
                break;
            }
            if let Some(dec) = g.pending_decision() {
                let did = dec.id();
                let actor = dec.chooser();
                let frame = dec.frame();
                let reply = match frame {
                    RuleFrame::Combat(CombatDecision::Attackers(_)) if !attacked => {
                        prompts_seen.insert("attackers");
                        assert_illegal_probe(
                            &g,
                            actor,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                                    attacker: find_card(&g, p1_bear_c),
                                    defender: P1,
                                    defending_planeswalker: None,
                                }]),
                            },
                            "illegal opponent attacker",
                            |e| matches!(e, GameError::Effect(EffectError::Combat(_))),
                        );
                        attacked = true;
                        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: find_card(&g, behemoth_c),
                            defender: P1,
                            defending_planeswalker: None,
                        }])
                    }
                    RuleFrame::Combat(CombatDecision::Blockers(_)) if !blocked => {
                        prompts_seen.insert("blockers");
                        assert_illegal_probe(
                            &g,
                            actor,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::Discard(vec![]),
                            },
                            "wrong reply variant during Blockers",
                            |e| matches!(e, GameError::Effect(EffectError::WrongDecisionKind)),
                        );
                        blocked = true;
                        DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                            blocker: find_card(&g, p1_bear_c),
                            attacker: find_card(&g, behemoth_c),
                        }])
                    }
                    RuleFrame::Combat(CombatDecision::DamageAssignments(_)) => {
                        prompts_seen.insert("combat_damage_assign");
                        assert_illegal_probe(
                            &g,
                            actor,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::AssignCombatDamage(vec![]),
                            },
                            "empty damage assignment",
                            |e| matches!(e, GameError::Effect(EffectError::Combat(_))),
                        );
                        deterministic_frame_reply(&g, frame)
                    }
                    RuleFrame::Checks(CheckDecision::CleanupDiscard(_))
                    | RuleFrame::Checks(CheckDecision::CleanupSelect(_)) => {
                        prompts_seen.insert("cleanup_discard");
                        assert_illegal_probe(
                            &g,
                            actor,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::Discard(vec![]),
                            },
                            "empty cleanup discard",
                            |e| matches!(e, GameError::Effect(EffectError::Check(_))),
                        );
                        deterministic_frame_reply(&g, frame)
                    }
                    other => deterministic_frame_reply(&g, other),
                };
                g = step_checked(
                    g,
                    actor,
                    GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                );
                continue;
            }
            let &actor = g
                .execution()
                .window()
                .unpassed_priority_holders()
                .first()
                .unwrap_or_else(|| {
                    panic!(
                        "empty priority holders in oracle_3: pos={:?} outcome={:?} phase={:?}",
                        g.turn().map(|t| t.position()),
                        g.outcome(),
                        g.execution().window().phase()
                    )
                });
            g = step_checked(g, actor, GameCommand::Pass);
        }

        for required in [
            "scry",
            "damage_order",
            "attackers",
            "blockers",
            "combat_damage_assign",
            "cleanup_discard",
        ] {
            assert!(
                prompts_seen.contains(required),
                "Oracle 3 expected mid-resolution prompt '{required}', saw only {prompts_seen:?}"
            );
        }

        // Full transcript replay determinism:
        let (mut replayed, ..) = build_seed();
        for (i, input) in transcript.into_iter().enumerate() {
            replayed = replayed
                .advance(input)
                .unwrap_or_else(|e| panic!("replay failed at ply {i}: {e:?}"))
                .into_state();
        }
        assert_eq!(
            replayed, g,
            "FULL TRANSCRIPT REPLAY DETERMINISM VIOLATION: replayed GameState != live GameState!"
        );
    });
}
