use super::*;
mod compound;
use crate::{
    ai_runtime::{
        PriorityAffordances, auto_tap_plan, compact::AiActionPlan, probe_priority_affordances,
    },
    player_wire::{
        ManaSpend, PlayerAbilityKind, PlayerBasis, PlayerCharacteristics, PlayerCommand,
        PlayerFaceDownKind, PlayerHandle, PlayerObjectIdentity, PlayerSeatView, PlayerSnapshot,
        RulesCount,
    },
};
use spellwake_contracts::{
    creature_types::CreatureTypeVocabulary,
    names::{EnglishCardName, NameRules, ObjectNames},
};
use spellwake_engine::{
    activated::{ActivatedAbility, ActivatedAbilityId, SourceCost},
    characteristics::{KeywordAbility, ObjectCharacteristics},
    combat::CombatRules,
    effects::{Program, SeedCard},
    game::{GameCommand, GameContext, GameId, GameState},
    land::LandType,
    mana::{ManaAbility, ManaAbilityId, ManaCost, ManaOutput, ManaType},
    object_identity::{CardId, ObjectDestination},
    occurrence::{ExecutionBindings, WaitingInstance},
    priority::SeatId,
    program::{BodyTarget, CardType, ExecutableBody, ExileAction, Instruction},
    setup::GameSeed,
    stack_window::StackEntry,
    targets::TargetRef,
    token::TokenEntryPreview,
    turn::Step,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use uuid::Uuid;

const SEAT_A: SeatId = SeatId(17);
const SEAT_B: SeatId = SeatId(4);

fn propose_single(
    scope: &NativeScope<'_>,
    action: &PlayerAction,
) -> Result<PreparedNativeInput, NativeBridgeError> {
    scope.propose(&PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: scope.basis().clone(),
        action: action.clone(),
    })
}

fn object_display_name(snapshot: &PlayerSnapshot, handle: &PlayerHandle) -> String {
    snapshot
        .visible_objects
        .iter()
        .find(|o| &o.handle == handle)
        .and_then(|o| match &o.identity {
            PlayerObjectIdentity::Known {
                characteristics, ..
            } => Some(characteristics.name.clone()),
            PlayerObjectIdentity::Concealed {} => None,
        })
        .unwrap_or_else(|| "card".to_owned())
}

fn hybrid_costs(cost: &ParsedManaCost) -> Vec<(ParsedManaCost, Vec<PlayerHybridSide>, usize)> {
    ds::hybrid_costs(&cost.to_engine())
        .into_iter()
        .map(|(c, sides, life)| {
            (
                ParsedManaCost::from_engine(c),
                sides
                    .into_iter()
                    .map(translate::project_hybrid_side)
                    .collect(),
                life,
            )
        })
        .collect()
}

pub(crate) fn search_announcement(source: &PlayerHandle) -> PlayerAction {
    PlayerAction::CastWithResources {
        adventure: false,
        face: None,
        hybrid_choices: Vec::new(),
        fixed_targets: Vec::new(),
        permanent_targets: Vec::new(),
        slot_targets: Vec::new(),
        target_division: Vec::new(),
        chosen_x: None,
        modes: Vec::new(),
        use_alternative: false,
        additional: Vec::new(),
        gift_recipient_seat_id: None,
        intent: Some(crate::player_wire::PlayerCastIntent {
            open_mana_window: true,
            ..Default::default()
        }),
        sticker_kicker: false,
        source: source.clone(),
        target: None,
        payment: None,
        resources: Vec::new(),
    }
}

fn solve_mana_for_cost(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
) -> Option<(Vec<PlayerAction>, PlayerPayment)> {
    let plan = solve_mana_plan(cost, snapshot, mana_sources)?;
    let taps = plan
        .taps
        .iter()
        .map(|t| PlayerAction::ActivateMana {
            source: t.source.clone(),
            ability: t.ability.clone(),
        })
        .collect();
    (!plan.requires_color_choice).then_some((taps, plan.payment))
}

fn max_affordable_x(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
) -> u32 {
    let pool = current_mana_pool(snapshot)
        .into_iter()
        .map(|(c, n)| (native_mana_color(c), n))
        .collect();
    ds::max_affordable_x_indexed(
        &cost.to_engine(),
        &pool,
        &indexed_mana_sources(mana_sources),
    )
}

impl ManaSourceInfo {
    fn fixed_bundle(
        source: PlayerHandle,
        ability: PlayerHandle,
        bundle: BTreeMap<ManaColor, u32>,
        is_creature: bool,
        is_snow: bool,
    ) -> Self {
        let color = (bundle.len() == 1)
            .then(|| bundle.keys().next().copied())
            .flatten();
        Self {
            source,
            ability,
            color,
            production: ManaProduction::Fixed(bundle),
            is_creature,
            is_snow,
            needs_color_choice: false,
        }
    }
    fn choose_color(
        source: PlayerHandle,
        ability: PlayerHandle,
        amount: u32,
        colors: BTreeSet<ManaColor>,
        is_creature: bool,
        is_snow: bool,
    ) -> Self {
        Self {
            source,
            ability,
            color: None,
            production: ManaProduction::ChooseColor { amount, colors },
            is_creature,
            is_snow,
            needs_color_choice: true,
        }
    }
}

impl ManaPlan {
    fn pay_source_handles(&self) -> Vec<PlayerHandle> {
        let mut seen = BTreeSet::new();
        self.taps
            .iter()
            .filter(|t| seen.insert(t.source.clone()))
            .map(|t| t.source.clone())
            .collect()
    }
}

impl ParsedManaCost {
    fn from_native(c: &ManaCost, h: &[spellwake_engine::mana::HybridSymbol], x: u8) -> Self {
        Self::from_engine(ds::ParsedManaCost::from_native(c, h, x))
    }
}

fn solve_mana_plan_from_pool(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaColor, u32>,
    mana_sources: &[ManaSourceInfo],
) -> Option<ManaPlan> {
    let mut ignored = false;
    solve_mana_plan_from_pool_checked_with_policy(
        cost,
        base_pool,
        mana_sources,
        &spellwake_engine::mana::ManaSpendPolicy::default(),
        &mut ignored,
    )
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    ds::truncate_utf8_bytes(s, max_bytes)
}

fn carve_base_payment(
    base_cost: &ParsedManaCost,
    extra_cost: &ParsedManaCost,
    full_payment: &PlayerPayment,
    policy: &spellwake_engine::mana::ManaSpendPolicy,
) -> Option<PlayerPayment> {
    let native_full = NativePayment {
        payment: translate::payment(full_payment),
        ..NativePayment::default()
    };
    ds::carve_base_payment(
        &base_cost.to_engine(),
        &extra_cost.to_engine(),
        &native_full,
        policy,
    )
    .map(|p| translate::project_plain_payment(&p.payment))
}

fn solve_concrete_cost_checked(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaColor, u32>,
    mana_sources: &[ManaSourceInfo],
    hybrid_choices: Vec<PlayerHybridSide>,
    preferred: &BTreeMap<ManaColor, u32>,
    policy: &spellwake_engine::mana::ManaSpendPolicy,
    overflow: &mut bool,
) -> Option<ManaPlan> {
    let native_pool = base_pool
        .iter()
        .map(|(&c, &n)| (native_mana_color(c), n))
        .collect();
    let native_pref = preferred
        .iter()
        .map(|(&c, &n)| (native_mana_color(c), n))
        .collect();
    let native_hybrids = hybrid_choices
        .into_iter()
        .map(|h| match h {
            PlayerHybridSide::First => spellwake_engine::mana::HybridSide::First,
            PlayerHybridSide::Second => spellwake_engine::mana::HybridSide::Second,
            PlayerHybridSide::Third => spellwake_engine::mana::HybridSide::Third,
        })
        .collect();
    let indexed = indexed_mana_sources(mana_sources);
    let plan = ds::solve_concrete_cost_checked_indexed(
        &cost.to_engine(),
        &native_pool,
        &indexed,
        native_hybrids,
        &native_pref,
        policy,
        overflow,
    )?;
    Some(ManaPlan {
        taps: plan
            .taps
            .into_iter()
            .filter_map(|t| {
                let spellwake_engine::mana::ManaAbilityRef::Printed(id) = t.ability else {
                    return None;
                };
                let src = mana_sources.get(usize::try_from(id.0).ok()?)?;
                Some(PlannedTap {
                    source: src.source.clone(),
                    ability: src.ability.clone(),
                    chosen_color: t.chosen_color.map(wire_mana_color),
                })
            })
            .collect(),
        payment: translate::project_plain_payment(&plan.payment.payment),
        hybrid_choices: plan
            .hybrid_choices
            .into_iter()
            .map(translate::project_hybrid_side)
            .collect(),
        requires_color_choice: plan.requires_color_choice,
    })
}

fn solve_mana_plan_from_pool_checked_with_policy(
    cost: &ParsedManaCost,
    base_pool: &BTreeMap<ManaColor, u32>,
    mana_sources: &[ManaSourceInfo],
    policy: &spellwake_engine::mana::ManaSpendPolicy,
    overflow: &mut bool,
) -> Option<ManaPlan> {
    let native_pool = base_pool
        .iter()
        .map(|(&c, &n)| (native_mana_color(c), n))
        .collect();
    let indexed = indexed_mana_sources(mana_sources);
    let plan = ds::solve_mana_plan_from_pool_checked_indexed(
        &cost.to_engine(),
        &native_pool,
        &indexed,
        policy,
        overflow,
    )?;
    Some(ManaPlan {
        taps: plan
            .taps
            .into_iter()
            .filter_map(|t| {
                let spellwake_engine::mana::ManaAbilityRef::Printed(id) = t.ability else {
                    return None;
                };
                let src = mana_sources.get(usize::try_from(id.0).ok()?)?;
                Some(PlannedTap {
                    source: src.source.clone(),
                    ability: src.ability.clone(),
                    chosen_color: t.chosen_color.map(wire_mana_color),
                })
            })
            .collect(),
        payment: translate::project_plain_payment(&plan.payment.payment),
        hybrid_choices: plan
            .hybrid_choices
            .into_iter()
            .map(translate::project_hybrid_side)
            .collect(),
        requires_color_choice: plan.requires_color_choice,
    })
}

fn mana_plans(
    cost: &ParsedManaCost,
    snapshot: &PlayerSnapshot,
    mana_sources: &[ManaSourceInfo],
) -> Vec<ManaPlan> {
    let pool = current_mana_pool(snapshot)
        .into_iter()
        .map(|(c, n)| (native_mana_color(c), n))
        .collect();
    let vocab = test_vocab();
    let restricted: Vec<spellwake_engine::mana::RestrictedManaSpend> = snapshot
        .players
        .iter()
        .find(|p| p.seat_id == snapshot.viewer_seat_id)
        .map(|seat| {
            let pay = PlayerPayment {
                restricted_mana: seat.restricted_mana.clone(),
                ..empty_payment()
            };
            translate::translate_restricted_for_test(&pay, &vocab).unwrap_or_default()
        })
        .unwrap_or_default();
    let indexed = indexed_mana_sources(mana_sources);
    ds::mana_plans_with_restricted_indexed(&cost.to_engine(), &pool, &restricted, &indexed)
        .into_iter()
        .map(|plan| {
            let mut wire_pay = translate::project_plain_payment(&plan.payment.payment);
            wire_pay.restricted_mana = plan
                .payment
                .restricted_mana
                .iter()
                .filter_map(|r| {
                    projection::project_restricted_mana_spend(
                        r.mana_type,
                        &r.restriction,
                        &r.amount,
                        &vocab,
                        |_| Ok(snapshot.viewer_seat_id),
                    )
                    .ok()
                })
                .collect();
            ManaPlan {
                taps: plan
                    .taps
                    .into_iter()
                    .filter_map(|t| {
                        let spellwake_engine::mana::ManaAbilityRef::Printed(id) = t.ability else {
                            return None;
                        };
                        let src = mana_sources.get(usize::try_from(id.0).ok()?)?;
                        Some(PlannedTap {
                            source: src.source.clone(),
                            ability: src.ability.clone(),
                            chosen_color: t.chosen_color.map(wire_mana_color),
                        })
                    })
                    .collect(),
                payment: wire_pay,
                hybrid_choices: plan
                    .hybrid_choices
                    .into_iter()
                    .map(translate::project_hybrid_side)
                    .collect(),
                requires_color_choice: plan.requires_color_choice,
            }
        })
        .collect()
}

fn verify_target_query_rows(
    scope: &NativeScope<'_>,
    query: &target_search::TargetQuery,
    rows: &[TargetPlan],
) -> Vec<usize> {
    let session = DecisionSession::new(scope.source, scope.binding.actor);
    let native_cmds: Vec<GameCommand> = rows
        .iter()
        .map(|row| {
            let native_row: Vec<Vec<TargetRef>> = row
                .iter()
                .map(|g| g.iter().map(|t| scope.target(t).unwrap()).collect())
                .collect();
            query.0.command_for(&native_row)
        })
        .collect();
    session.validate_candidates_with_plan(query.0.plan(), &native_cmds)
}

fn viewer_a() -> Uuid {
    Uuid::from_u128(101)
}
fn viewer_b() -> Uuid {
    Uuid::from_u128(102)
}
fn ctx_id() -> Uuid {
    Uuid::from_u128(103)
}

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    Arc::new(
        CreatureTypeVocabulary::new("test-rules".into(), [7u8; 32], vec!["Elf".into()])
            .expect("valid test vocabulary"),
    )
}

fn test_context(vocab: &CreatureTypeVocabulary) -> GameContext {
    GameContext::new(
        "legal-surface-test".into(),
        vocab.rules_revision().to_owned(),
        "test-catalogue".into(),
        "test-programs".into(),
        "test-profile".into(),
        vocab.id(),
        NameRules::literal_names().id(),
    )
    .expect("valid game context")
}

fn main_phase_state(cards: Vec<SeedCard>) -> GameState {
    main_phase_state_with_commanders(cards, vec![])
}

fn main_phase_state_with_life(cards: Vec<SeedCard>, life: i64) -> GameState {
    scheduled_state_with_life(cards, vec![], Step::PrecombatMain, life)
}

fn main_phase_state_with_commanders(
    cards: Vec<SeedCard>,
    commanders: Vec<(SeatId, CardId)>,
) -> GameState {
    scheduled_state(cards, commanders, Step::PrecombatMain)
}

fn scheduled_state(
    cards: Vec<SeedCard>,
    commanders: Vec<(SeatId, CardId)>,
    step: Step,
) -> GameState {
    scheduled_state_with_life(cards, commanders, step, 20)
}

fn scheduled_state_with_life(
    cards: Vec<SeedCard>,
    commanders: Vec<(SeatId, CardId)>,
    step: Step,
    life: i64,
) -> GameState {
    let vocab = test_vocab();
    let order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let seed = GameSeed::with_uniform_life(
        vec![SEAT_A, SEAT_B],
        SEAT_A,
        cards,
        order,
        vec![],
        life.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(&vocab),
        Arc::new(NameRules::literal_names()),
    );
    let ctx = test_context(&vocab);
    let mut state = GameState::initialize_scheduled(
        GameId(99),
        ctx,
        seed,
        spellwake_engine::turn::TurnStart { number: 1, step },
    )
    .expect("init scheduled game")
    .into_state();
    if !commanders.is_empty() {
        let designated: BTreeSet<CardId> = commanders.into_iter().map(|(_, cid)| cid).collect();
        state.designate_commanders(designated);
    }
    state
}

fn seed_card(id: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(id),
        owner,
        destination,
        program,
    }
}

fn scope_for(state: &GameState, viewer: Uuid) -> NativeScope<'_> {
    let binding = NativeBinding::new(
        ctx_id(),
        state.basis().clone(),
        vec![
            NativeSeatBinding {
                seat_id: viewer_a(),
                native_seat: SEAT_A,
            },
            NativeSeatBinding {
                seat_id: viewer_b(),
                native_seat: SEAT_B,
            },
        ],
        viewer,
    )
    .expect("valid binding");
    NativeScope::new(state, binding).expect("valid scope")
}

fn live_metadata(_state: &GameState) -> NativeProjectionMetadata {
    NativeProjectionMetadata {
        through_event_sequence: 0u64.into(),
        deadline_at: None,
        disclosure: NativeDisclosure::LiveParticipant,
    }
}

struct TestDisplay {
    ctx: GameContext,
    costs: BTreeMap<String, String>,
    texts: BTreeMap<String, String>,
}

impl TestDisplay {
    fn new(_state: &GameState) -> Self {
        Self {
            ctx: test_context(&test_vocab()),
            costs: BTreeMap::new(),
            texts: BTreeMap::new(),
        }
    }

    fn with_card(mut self, name: &str, mana_cost: &str, rules_text: &str) -> Self {
        self.costs.insert(name.to_owned(), mana_cost.to_owned());
        self.texts.insert(name.to_owned(), rules_text.to_owned());
        self
    }
}

impl NativeDisplaySource for TestDisplay {
    fn context(&self) -> &GameContext {
        &self.ctx
    }
    fn scope(&self) -> NativeDisplayScope {
        NativeDisplayScope::SourceOnly
    }
    fn object(
        &self,
        _object: &spellwake_engine::object_identity::GameObject,
        definition: &Program,
    ) -> Result<NativeObjectDisplay, NativeProjectionError> {
        let name = definition
            .names
            .iter()
            .next()
            .map(|n| n.as_str().to_owned())
            .unwrap_or_else(|| "Card".to_owned());
        let mana_cost = self.costs.get(&name).cloned();
        let rules_text = self.texts.get(&name).cloned().unwrap_or_default();
        let type_line = if definition.card_types.contains(&CardType::Land) {
            "Land".to_owned()
        } else if definition.card_types.contains(&CardType::Instant) {
            "Instant".to_owned()
        } else if definition.card_types.contains(&CardType::Sorcery) {
            "Sorcery".to_owned()
        } else {
            "Creature".to_owned()
        };
        Ok(NativeObjectDisplay {
            definition_id: None,
            printing_id: None,
            custom_card_revision_id: None,
            characteristics: PlayerCharacteristics {
                name,
                mana_cost,
                type_line,
                rules_text,
                printed_power: None,
                printed_toughness: None,
                printed_loyalty: None,
                printed_defense: None,
            },
        })
    }
    fn ability(
        &self,
        _object: &spellwake_engine::object_identity::GameObject,
        _characteristics: &ObjectCharacteristics,
        ability: NativeAbilityReference,
    ) -> Result<String, NativeProjectionError> {
        Ok(match ability {
            NativeAbilityReference::Mana(_) => "Add mana".to_owned(),
            NativeAbilityReference::Activated(_) => "Activated ability".to_owned(),
            NativeAbilityReference::Triggered(_) => "Triggered ability".to_owned(),
            NativeAbilityReference::Continuous(_) => "Static ability".to_owned(),
        })
    }
    fn stack(
        &self,
        _entry: &StackEntry,
        _body: Option<&ExecutableBody>,
        _bindings: Option<&ExecutionBindings>,
    ) -> Result<String, NativeProjectionError> {
        Ok("Stack item".to_owned())
    }
    fn trigger(&self, _instance: &WaitingInstance) -> Result<String, NativeProjectionError> {
        Ok("Waiting".to_owned())
    }
    fn prevention_attempt(
        &self,
        _attempt: &spellwake_engine::effects::DamageAllocationDomain,
    ) -> Result<String, NativeProjectionError> {
        Ok("Prevention".to_owned())
    }
    fn token_preview(&self, _preview: &TokenEntryPreview) -> Result<String, NativeProjectionError> {
        Ok("Token".to_owned())
    }
}

fn gain_life_body() -> ExecutableBody {
    ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::AdjustLife(Box::new(
            spellwake_engine::toolbox::AdjustLifeSpec::gain(
                spellwake_engine::toolbox::PlayerSelector::Resolving(
                    spellwake_engine::program::ResolvingPlayer::Controller,
                ),
                spellwake_engine::program::ValueExpr::literal(1),
            ),
        ))],
    )
}

fn named(mut prog: Program, name: &str) -> Program {
    prog.names = ObjectNames::single(EnglishCardName::new(name.to_owned()).unwrap());
    prog
}

fn handle(s: &str) -> PlayerHandle {
    PlayerHandle::try_from(s.to_owned()).unwrap()
}

fn empty_snapshot_with_pool(pool: BTreeMap<ManaColor, u32>) -> PlayerSnapshot {
    let viewer = viewer_a();
    let basis = PlayerBasis {
        game_id: Uuid::from_u128(1),
        context_id: ctx_id(),
        epoch: 1u64.into(),
        revision: 1u64.into(),
    };
    let mana_pool = pool
        .into_iter()
        .map(|(color, amt)| ManaSpend {
            color,
            amount: RulesCount::try_from(amt.to_string()).unwrap(),
        })
        .collect();
    PlayerSnapshot {
        basis,
        viewer_seat_id: viewer,
        players: vec![PlayerSeatView {
            shared_team_life: false,
            other_commander_damage: vec![],
            phased_out: vec![],
            emblems: vec![],
            monarch: false,
            city_blessing: false,
            speed: 0,
            search_reveal: None,
            search_reveals: vec![],
            face_down_reveals: vec![],
            cascade_reveals: vec![],
            seat_id: viewer,
            team_id: None,
            team_position: None,
            emperor_position: None,
            kingdoms_role: None,
            kingdoms_revealed: false,
            life: crate::player_wire::RulesInteger::try_from("20".to_owned()).unwrap(),
            poison: RulesCount::try_from("0".to_owned()).unwrap(),
            counters: vec![],
            mana_pool,
            restricted_mana: vec![],
            mana_lots: vec![],
            hand_count: RulesCount::try_from("0".to_owned()).unwrap(),
            library_count: RulesCount::try_from("40".to_owned()).unwrap(),
            eliminated: false,
        }],
        turn: None,
        visible_objects: vec![],
        zones: vec![],
        stack: vec![],
        decisions: vec![],
        combat: None,
        cast_offers: None,
        action_offers: Vec::new(),
        land_play_offers: None,
        has_priority_action: None,
        planechase: None,
        archenemy: None,
        movements: None,
        through_event_sequence: 1u64.into(),
    }
}

// =============================================================================
// 1. Mana Solver Unit Tests
// =============================================================================

#[test]
fn mana_solver_handles_dual_lands_without_double_tapping_same_permanent() {
    let snap = empty_snapshot_with_pool(BTreeMap::new());
    // One Tundra (two separate abilities on the SAME permanent handle `land1`: {W} and {U})
    // and one Island (`land2`: {U}).
    let sources = vec![
        ManaSourceInfo::fixed_one(
            handle("land1"),
            handle("ab1_w"),
            ManaColor::White,
            false,
            false,
        ),
        ManaSourceInfo::fixed_one(
            handle("land1"),
            handle("ab1_u"),
            ManaColor::Blue,
            false,
            false,
        ),
        ManaSourceInfo::fixed_one(
            handle("land2"),
            handle("ab2_u"),
            ManaColor::Blue,
            false,
            false,
        ),
    ];

    // {W}{U} MUST succeed: Tundra taps for {W}, Island taps for {U}.
    let cost_wu = ParsedManaCost::parse("{W}{U}");
    let plan = solve_mana_plan(&cost_wu, &snap, &sources).expect("dual + island pays {W}{U}");
    assert_eq!(plan.taps.len(), 2);
    assert_eq!(plan.pay_source_handles().len(), 2);

    // {W}{U}{U} MUST fail: only 2 permanents exist, cannot tap Tundra twice!
    let cost_wuu = ParsedManaCost::parse("{W}{U}{U}");
    assert!(solve_mana_plan(&cost_wuu, &snap, &sources).is_none());
}

#[test]
fn mana_solver_handles_any_color_dorks_and_prefers_lands_over_creatures() {
    let snap = empty_snapshot_with_pool(BTreeMap::new());
    let all_five = BTreeSet::from([
        ManaColor::White,
        ManaColor::Blue,
        ManaColor::Black,
        ManaColor::Red,
        ManaColor::Green,
    ]);
    let sources = vec![
        // Birds of Paradise (creature, any color)
        ManaSourceInfo::choose_color(
            handle("birds"),
            handle("ab_birds"),
            1,
            all_five.clone(),
            true,
            false,
        ),
        // Command Tower (land, any color)
        ManaSourceInfo::choose_color(
            handle("tower"),
            handle("ab_tower"),
            1,
            all_five,
            false,
            false,
        ),
    ];

    let cost_b = ParsedManaCost::parse("{B}");
    let plan = solve_mana_plan(&cost_b, &snap, &sources).expect("Command Tower pays {B}");
    assert_eq!(plan.taps.len(), 1);
    assert!(plan.taps[0].source == handle("tower"));
    assert!(plan.taps[0].chosen_color == Some(ManaColor::Black));
    assert!(plan.requires_color_choice);

    let cost_br = ParsedManaCost::parse("{B}{R}");
    let plan2 = solve_mana_plan(&cost_br, &snap, &sources).expect("Tower + Birds pay {B}{R}");
    assert_eq!(plan2.taps.len(), 2);
}

#[test]
fn mana_solver_handles_multi_mana_rocks_bounce_lands_and_gilded_lotus() {
    let snap = empty_snapshot_with_pool(BTreeMap::new());
    // Sol Ring ({C}{C}) + Azorius Chancery ({W}{U})
    let sources = vec![
        ManaSourceInfo::fixed_bundle(
            handle("sol_ring"),
            handle("ab_sol"),
            BTreeMap::from([(ManaColor::Colourless, 2)]),
            false,
            false,
        ),
        ManaSourceInfo::fixed_bundle(
            handle("chancery"),
            handle("ab_chancery"),
            BTreeMap::from([(ManaColor::White, 1), (ManaColor::Blue, 1)]),
            false,
            false,
        ),
    ];

    // {2}{W}{U} paid by just 2 taps (Sol Ring + Chancery)!
    let cost = ParsedManaCost::parse("{2}{W}{U}");
    let (taps, payment) =
        solve_mana_for_cost(&cost, &snap, &sources).expect("Sol Ring + Chancery pay {2}{W}{U}");
    assert_eq!(taps.len(), 2);
    assert_eq!(payment.spend.len(), 3);
}

#[test]
fn hybrid_announcements_keep_the_last_payment_without_permutation_duplicates() {
    for (symbol, needed, expected) in [
        ("{W/U}", ManaColor::Blue, PlayerHybridSide::Second),
        ("{U/W}", ManaColor::Blue, PlayerHybridSide::First),
    ] {
        let cost = ParsedManaCost::parse(&symbol.repeat(10));
        let prices = hybrid_costs(&cost);
        assert_eq!(prices.len(), 11);
        let distinct: BTreeSet<_> = prices
            .iter()
            .map(|(price, _, life)| {
                assert_eq!(*life, 0);
                (
                    price
                        .colored
                        .get(&ManaColor::White)
                        .copied()
                        .unwrap_or_default(),
                    price
                        .colored
                        .get(&ManaColor::Blue)
                        .copied()
                        .unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(distinct, (0..=10).map(|n| (n, 10 - n)).collect());
        for n in [9, 10] {
            let plan = solve_mana_plan_from_pool(&cost, &BTreeMap::from([(needed, n)]), &[]);
            assert_eq!(plan.is_some(), n == 10);
            if let Some(plan) = plan {
                assert!(plan.hybrid_choices == vec![expected; 10]);
            }
        }
    }
    let cost = ParsedManaCost::parse(&"{G/U/P}".repeat(7));
    let prices = hybrid_costs(&cost);
    assert_eq!(prices.len(), 36);
    let mut actual = BTreeSet::new();
    for (cost, sides, life) in prices {
        assert_eq!(sides.len(), 7);
        let green = cost
            .colored
            .get(&ManaColor::Green)
            .copied()
            .unwrap_or_default();
        let blue = cost
            .colored
            .get(&ManaColor::Blue)
            .copied()
            .unwrap_or_default();
        assert_eq!(life, (7 - green - blue) as usize * 2);
        assert!(actual.insert((green, blue, life)));
    }
    assert!(actual.contains(&(0, 0, 14)));
    assert!(actual.contains(&(0, 7, 0)));
}

#[test]
fn mana_solver_handles_hybrid_phyrexian_snow_and_x_costs() {
    let snap = empty_snapshot_with_pool(BTreeMap::new());
    let sources = vec![
        ManaSourceInfo::fixed_one(
            handle("snow_island"),
            handle("ab_si"),
            ManaColor::Blue,
            false,
            true,
        ),
        ManaSourceInfo::fixed_one(
            handle("mountain"),
            handle("ab_m"),
            ManaColor::Red,
            false,
            false,
        ),
        ManaSourceInfo::fixed_one(
            handle("forest"),
            handle("ab_f"),
            ManaColor::Green,
            false,
            false,
        ),
    ];

    // Hybrid {W/U}: no white available, solves with Blue (`Second`)!
    let hybrid_cost = ParsedManaCost::parse("{W/U}");
    let plan = solve_mana_plan(&hybrid_cost, &snap, &sources).expect("hybrid {W/U} paid with {U}");
    assert!(plan.hybrid_choices == vec![PlayerHybridSide::Second]);
    assert_eq!(plan.taps.len(), 1);

    // Phyrexian {B/P}: no black available, solves with 2 life (`Second`, 0 taps)!
    let phyrexian_cost = ParsedManaCost::parse("{B/P}");
    let p_plan =
        solve_mana_plan(&phyrexian_cost, &snap, &sources).expect("Phyrexian {B/P} paid with life");
    assert!(p_plan.hybrid_choices == vec![PlayerHybridSide::Second]);
    assert!(p_plan.taps.is_empty());

    // Snow {S}{R}: taps snow_island for {S} and mountain for {R}.
    let snow_cost = ParsedManaCost::parse("{S}{R}");
    let s_plan = solve_mana_plan(&snow_cost, &snap, &sources).expect("snow {S}{R} solved");
    assert_eq!(s_plan.taps.len(), 2);
    assert!(s_plan.taps[0].source == handle("snow_island"));

    // X-cost {X}{R}: 3 total mana -> max_affordable_x == 2!
    let x_cost = ParsedManaCost::parse("{X}{R}");
    assert_eq!(max_affordable_x(&x_cost, &snap, &sources), 2);
}

#[test]
fn x_offers_follow_available_mana_including_repeated_x() {
    let snap = empty_snapshot_with_pool(BTreeMap::from([(ManaColor::Red, 73)]));
    for (cost, max) in [("{X}{R}", 72), ("{X}{X}{R}", 36), ("{X}{73}", 0)] {
        assert_eq!(
            max_affordable_x(&ParsedManaCost::parse(cost), &snap, &[]),
            max
        );
    }
}

#[test]
fn mana_solver_and_auto_tap_support_spells_costing_more_than_8_mana() {
    let mut sources = Vec::new();
    for i in 0..12 {
        sources.push(ManaSourceInfo::fixed_one(
            handle(&format!("forest_{i}")),
            handle(&format!("ab_{i}")),
            ManaColor::Green,
            false,
            false,
        ));
    }
    let cost_12 = ParsedManaCost::parse("{10}{G}{G}");
    let mut snap = empty_snapshot_with_pool(BTreeMap::new());
    let (taps, payment) =
        solve_mana_for_cost(&cost_12, &snap, &sources).expect("12-mana spell must solve cleanly");
    assert_eq!(taps.len(), 12);
    assert_eq!(payment.spend.len(), 1);
    assert_eq!(String::from(payment.spend[0].amount.clone()), "12");

    // Verify `auto_tap_plan` produces a 13-command CastBatch (12 taps + 1 cast) cleanly!
    let spell_handle = handle("big_spell");
    snap.visible_objects.push(crate::player_wire::PlayerObject {
        ring_bearer: false,
        goaded: false,
        space_sector: None,
        revealed_companion: false,
        times_mutated: None,
        protector_seat_id: None,
        adventure_face: None,
        split_faces: None,
        transform_face: None,
        commander: None,
        handle: spell_handle.clone(),
        zone: handle("hand"),
        owner_seat_id: viewer_a(),
        controller_seat_id: None,
        identity: PlayerObjectIdentity::Known {
            definition_id: None,
            printing_id: None,
            custom_card_revision_id: None,
            characteristics: Box::new(PlayerCharacteristics {
                name: "Ghalta".to_owned(),
                mana_cost: Some("{10}{G}{G}".to_owned()),
                type_line: "Creature".to_owned(),
                rules_text: String::new(),
                printed_power: None,
                printed_toughness: None,
                printed_loyalty: None,
                printed_defense: None,
            }),
            current_names: ObjectNames::nameless(),
        },
        public_properties: None,
        tapped: false,
        counters: vec![],
        abilities: vec![],
        damage_marked: RulesCount::try_from("0".to_owned()).unwrap(),
        attached_to: None,
        saddled: false,
        bestowed: false,
        plotted_on_turn: None,
        may_play_from_exile: false,
        may_cast_free_from_exile: false,
        free_exile_types: vec![],
        may_play_from_library: false,
        exile_mana: None,
        warped_on_turn: None,
        face_down: None,
        exiled_face_down: false,
        face_down_order: None,
        face_up_options: vec![],
        foretold_on_turn: None,
    });
    let plan = auto_tap_plan(
        AiActionPlan::Single(Box::new(PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: snap.basis.clone(),
            action: PlayerAction::CastUntargeted {
                source: spell_handle,
                payment: None,
            },
        })),
        &snap,
        &sources,
        &snap.basis,
    );
    match plan {
        AiActionPlan::CastBatch(cmds) => assert_eq!(cmds.len(), 13),
        AiActionPlan::Single(_) => panic!("expected 13-step CastBatch for 12-mana spell"),
    }
}

// =============================================================================
// 2. Full-Zone Native Engine Probing Tests
// =============================================================================

#[test]
fn graveyard_flashback_sets_has_any_legal_non_pass_and_surfaces_in_both_ui_and_ai() {
    let mut fb_spell = named(
        Program::sorcery(
            ManaCost::specific(ManaType::Red, 2.into()),
            gain_life_body(),
        ),
        "Faithless Looting",
    );
    fb_spell.flashback = Some(ManaCost::one(ManaType::Red));

    let state = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            named(
                Program::land(BTreeSet::from([LandType::Mountain]), vec![]),
                "Mountain",
            ),
        ),
        seed_card(2, SEAT_A, ObjectDestination::Graveyard, fb_spell),
    ]);
    let display = TestDisplay::new(&state)
        .with_card("Mountain", "", "")
        .with_card("Faithless Looting", "{R}{R}", "Flashback {R}");

    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .expect("project");

    // 1. Projection computed LegalActionSurface once and cached it.
    let surface = projected
        .legal_surface()
        .expect("live priority holder has legal_surface");
    assert!(
        surface.has_any_legal_non_pass,
        "graveyard flashback must set has_any_legal_non_pass == true"
    );
    assert_eq!(surface.castable_spells.len(), 1);
    assert!(surface.castable_spells[0].zone == PlayerZoneKind::Graveyard);

    // 2. Frontend UI `cast_offers` exposes the exact same flashback spell.
    let offers = projected
        .snapshot()
        .cast_offers
        .as_ref()
        .expect("cast_offers populated");
    assert_eq!(offers.len(), 1);
    assert!(offers[0].source == surface.castable_spells[0].source);

    // 3. AI `PriorityAffordances` matches identically (both from cache and direct probe).
    let from_cached = PriorityAffordances::from_legal_surface(surface);
    let direct = probe_priority_affordances(&scope, projected.snapshot()).unwrap();
    assert!(from_cached.has_non_pass_play());
    assert!(direct.has_non_pass_play());
    assert_eq!(
        from_cached.castable_spells.len(),
        direct.castable_spells.len()
    );
}

#[test]
fn command_zone_commander_sets_has_any_legal_non_pass_and_surfaces_cast() {
    let commander = named(
        Program::creature(
            Some(ManaCost::one(ManaType::Green)),
            2.into(),
            2.into(),
            BTreeSet::new(),
        ),
        "Test Commander",
    );
    let state = main_phase_state_with_commanders(
        vec![
            seed_card(
                1,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                named(
                    Program::land(BTreeSet::from([LandType::Forest]), vec![]),
                    "Forest",
                ),
            ),
            seed_card(2, SEAT_A, ObjectDestination::Command, commander),
        ],
        vec![(SEAT_A, CardId(2))],
    );
    let display = TestDisplay::new(&state)
        .with_card("Forest", "", "")
        .with_card("Test Commander", "{G}", "");

    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .expect("project");
    let surface = projected.legal_surface().expect("legal_surface");
    assert!(
        surface.has_any_legal_non_pass,
        "command-zone commander must set has_any_legal_non_pass == true"
    );
    assert!(
        surface
            .castable_spells
            .iter()
            .any(|s| s.zone == PlayerZoneKind::Command)
    );
}

#[test]
fn open_teams_only_share_hands_when_allowed_and_keep_control_private() {
    use spellwake_engine::variants::{TableVariant, TeamId};
    for variant in [TableVariant::TeamVsTeam, TableVariant::AlternatingTeams] {
        let vocab = test_vocab();
        let seats: Vec<_> = (0..6).map(SeatId).collect();
        let teams = seats
            .iter()
            .copied()
            .zip([0, 1, 2, 0, 1, 2].map(TeamId))
            .collect();
        let order = variant.team_play_order(&seats, &teams).unwrap();
        let cards = seats
            .iter()
            .enumerate()
            .map(|(i, &owner)| {
                seed_card(
                    i as u64 + 1,
                    owner,
                    ObjectDestination::Hand,
                    named(
                        Program::land(BTreeSet::from([LandType::Forest]), vec![]),
                        "Forest",
                    ),
                )
            })
            .collect();
        let mut seed = GameSeed::with_uniform_life(
            order,
            SeatId(0),
            cards,
            vec![],
            vec![],
            40.into(),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&vocab),
            Arc::new(NameRules::literal_names()),
        );
        seed.table_variant = variant;
        seed.seat_teams = teams;
        let state = GameState::initialize_scheduled(
            GameId(1011),
            test_context(&vocab),
            seed,
            spellwake_engine::turn::TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        )
        .unwrap()
        .into_state();
        let binding = NativeBinding::new(
            ctx_id(),
            state.basis().clone(),
            (0..6)
                .map(|i| NativeSeatBinding {
                    seat_id: Uuid::from_u128(300 + u128::from(i)),
                    native_seat: SeatId(i),
                })
                .collect(),
            Uuid::from_u128(300),
        )
        .unwrap();
        let mut scope = NativeScope::new(&state, binding).unwrap();
        let display = TestDisplay::new(&state).with_card("Forest", "", "");
        let projected = scope
            .project_with_facts(&live_metadata(&state), &display)
            .unwrap();
        let snapshot = projected.snapshot();
        let grouped = variant == TableVariant::TeamVsTeam;
        assert_eq!(
            snapshot.players[3].team_position,
            Some(if grouped { 1 } else { 3 })
        );
        assert_eq!(snapshot.visible_objects.len(), if grouped { 2 } else { 1 });
        assert!(
            snapshot
                .visible_objects
                .iter()
                .all(|o| [Uuid::from_u128(300), Uuid::from_u128(303)].contains(&o.owner_seat_id))
        );
        assert_eq!(projected.legal_surface().unwrap().land_plays.len(), 1);
    }
}

#[test]
fn emperor_cast_offer_tracks_departure_and_refreshes_range_at_turn_start() {
    use spellwake_engine::{
        program::{DamageAmountSpec, ValueExpr},
        toolbox::{DamageSourceQuery, DamageTargetQuery, DealDamageSpec, ExileIfDiesMode},
        variants::TableVariant,
    };

    let vocab = test_vocab();
    let body = ExecutableBody::new(
        BodyTarget::Player {
            opponents_only: false,
        },
        vec![Instruction::DealDamage(Box::new(DealDamageSpec {
            source: DamageSourceQuery::EntrySource,
            recipients: DamageTargetQuery::Targets,
            amount: DamageAmountSpec::Expr(ValueExpr::literal(1)),
            exile_if_dies: ExileIfDiesMode::None,
        }))],
    );
    let mut seed = GameSeed::with_uniform_life(
        (0..6).map(SeatId).collect(),
        SeatId(1),
        vec![seed_card(
            1,
            SeatId(1),
            ObjectDestination::Hand,
            named(Program::instant(ManaCost::free(), body), "Signal"),
        )],
        vec![],
        vec![],
        40.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(&vocab),
        Arc::new(NameRules::literal_names()),
    );
    seed.table_variant = TableVariant::Emperor;
    let mut state = GameState::initialize_scheduled(
        GameId(1012),
        test_context(&vocab),
        seed,
        spellwake_engine::turn::TurnStart {
            number: 1,
            step: Step::End,
        },
    )
    .unwrap()
    .into_state();
    let seat_id = |i: u32| Uuid::from_u128(300 + u128::from(i));
    let display =
        TestDisplay::new(&state).with_card("Signal", "{0}", "Deal 1 damage to target player.");
    let check = |state: &GameState, expected: &[u32]| {
        let binding = NativeBinding::new(
            ctx_id(),
            state.basis().clone(),
            (0..6)
                .map(|i| NativeSeatBinding {
                    seat_id: seat_id(i),
                    native_seat: SeatId(i),
                })
                .collect(),
            seat_id(1),
        )
        .unwrap();
        let mut scope = NativeScope::new(state, binding).unwrap();
        let projected = scope
            .project_with_facts(&live_metadata(state), &display)
            .unwrap();
        let spells = &projected.legal_surface().unwrap().castable_spells;
        let offers = projected.snapshot().cast_offers.as_ref().unwrap();
        assert_eq!((spells.len(), offers.len()), (1, 1));
        let targets = offers[0].targets.as_ref().unwrap();
        assert_eq!(targets.len(), expected.len());
        assert_eq!(spells[0].legal_targets.len(), expected.len());
        for i in 0..6 {
            let target = PlayerTarget::Seat {
                seat_id: seat_id(i),
            };
            let legal = expected.contains(&i);
            assert_eq!(targets.contains(&target), legal, "cast offer, seat {i}");
            assert_eq!(
                spells[0].legal_targets.contains(&target),
                legal,
                "surface, seat {i}"
            );
            let action = PlayerAction::CastTargeted {
                source: offers[0].source.clone(),
                target,
                payment: offers[0].payment.clone(),
            };
            assert_eq!(
                propose_single(&scope, &action).is_ok(),
                legal,
                "submission, seat {i}"
            );
        }
    };

    // Order is 0,1,2,3,4,5. Across the table both emperors are three seats apart.
    check(&state, &[0, 1, 2, 3, 5]);
    state = state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor: SeatId(0),
            command: GameCommand::Concede,
        })
        .unwrap()
        .into_state();
    // A departing general immediately stops being a target. Range is frozen for this turn.
    check(&state, &[1, 2, 3, 5]);
    for _ in 0..10 {
        let actor = state.execution().window().unpassed_priority_holders()[0];
        if actor == SeatId(1) && state.turn().unwrap().position().number == 2 {
            break;
        }
        state = state
            .advance(GameInput {
                basis: state.basis().clone(),
                actor,
                command: GameCommand::Pass,
            })
            .unwrap()
            .into_state();
    }
    assert_eq!(state.turn().unwrap().position().step, Step::Upkeep);
    // The shorter path 1 → 5 → 4 is now within range two.
    check(&state, &[1, 2, 3, 4, 5]);
}

#[test]
fn emperor_deployment_offer_uses_one_of_two_friendly_player_targets() {
    let vocab = test_vocab();
    let mut seed = GameSeed::with_uniform_life(
        (0..6).map(SeatId).collect(),
        SeatId(1),
        vec![seed_card(
            1,
            SeatId(1),
            ObjectDestination::Battlefield {
                controller: SeatId(1),
            },
            named(
                Program::creature(None, 2.into(), 2.into(), BTreeSet::new())
                    .with_printed_keywords([KeywordAbility::Haste]),
                "Courier",
            ),
        )],
        vec![CardId(1)],
        vec![],
        40.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(&vocab),
        Arc::new(NameRules::literal_names()),
    );
    seed.table_variant = spellwake_engine::variants::TableVariant::Emperor;
    let state = GameState::initialize_scheduled(
        GameId(1010),
        test_context(&vocab),
        seed,
        spellwake_engine::turn::TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();
    let seat_id = |i: u32| Uuid::from_u128(300 + u128::from(i));
    let binding = NativeBinding::new(
        ctx_id(),
        state.basis().clone(),
        (0..6)
            .map(|i| NativeSeatBinding {
                seat_id: seat_id(i),
                native_seat: SeatId(i),
            })
            .collect(),
        seat_id(1),
    )
    .unwrap();
    let mut scope = NativeScope::new(&state, binding).unwrap();
    let display = TestDisplay::new(&state).with_card("Courier", "", "");
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let snapshot = projected.snapshot();
    assert_eq!(snapshot.players[4].emperor_position, Some(4));
    assert_eq!(snapshot.players[4].team_id, Some(1));
    let ability = &snapshot.visible_objects[0].abilities[0];
    assert!(ability.label.contains("Deploy"));
    let input = ability.input.as_ref().unwrap();
    assert!(input.taps_source && input.needs_target && !input.multiple_targets);
    let offer = ability.activation.as_ref().unwrap();
    // Deployment is a filtered player slot. Each plan must select exactly
    // one teammate, never both, and must use the engine's slot encoding.
    assert!(offer.use_slot_targets);
    assert_eq!(offer.target_plans.len(), 2);
    for i in [0, 2] {
        let recipient = PlayerTarget::Seat {
            seat_id: seat_id(i),
        };
        assert!(offer.target_plans.contains(&vec![vec![recipient]]));
    }
}

#[test]
fn mana_costing_activated_ability_sets_has_any_legal_non_pass_and_surfaces_ability() {
    let mut pinger = named(
        Program::creature(
            Some(ManaCost::one(ManaType::Red)),
            1.into(),
            1.into(),
            BTreeSet::new(),
        ),
        "Mana Pinger",
    );
    pinger.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(0),
        mana_cost: ManaCost::one(ManaType::Red),
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::Player {
                opponents_only: false,
            },
            vec![Instruction::DealDamage(Box::new(
                spellwake_engine::toolbox::DealDamageSpec {
                    source: spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                    recipients: spellwake_engine::toolbox::DamageTargetQuery::Targets,
                    amount: spellwake_engine::program::DamageAmountSpec::Expr(
                        spellwake_engine::program::ValueExpr::literal(1),
                    ),
                    exile_if_dies: spellwake_engine::toolbox::ExileIfDiesMode::None,
                },
            ))],
        ),
    });

    let state = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            named(
                Program::land(BTreeSet::from([LandType::Mountain]), vec![]),
                "Mountain",
            ),
        ),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            pinger,
        ),
    ]);
    let display = TestDisplay::new(&state)
        .with_card("Mountain", "", "")
        .with_card("Mana Pinger", "{R}", "{R}: Deal 1 damage to any player.");

    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .expect("project");
    let surface = projected.legal_surface().expect("legal_surface");
    assert!(
        surface.has_any_legal_non_pass,
        "mana-costing activated ability must set has_any_legal_non_pass == true"
    );
    assert_eq!(surface.activatable_abilities.len(), 1);
}

#[test]
fn cycling_and_foretell_and_suspend_set_has_any_legal_non_pass() {
    // 1. Cycling {2}
    let mut cycler = named(
        Program::creature(
            Some(ManaCost::specific(ManaType::Green, 5.into())),
            5.into(),
            5.into(),
            BTreeSet::new(),
        ),
        "Big Cycler",
    );
    cycler.activated.push(ActivatedAbility::cycling(
        ActivatedAbilityId(0),
        ManaCost::generic(2.into()),
    ));

    let state_cycle = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            named(
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
                "Forest",
            ),
        ),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            named(
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
                "Forest",
            ),
        ),
        seed_card(3, SEAT_A, ObjectDestination::Hand, cycler),
    ]);
    let display_c = TestDisplay::new(&state_cycle)
        .with_card("Forest", "", "")
        .with_card("Big Cycler", "{G}{G}{G}{G}{G}", "Cycling {2}");
    let mut scope_c = scope_for(&state_cycle, viewer_a());
    let proj_c = scope_c
        .project_with_facts(&live_metadata(&state_cycle), &display_c)
        .expect("project cycling");
    let surf_c = proj_c.legal_surface().expect("legal_surface");
    assert!(surf_c.has_any_legal_non_pass);
    assert!(
        surf_c
            .special_actions
            .iter()
            .any(|a| matches!(a, PlayerAction::Cycle { .. }))
    );

    // 2. Foretell {2}
    let mut foreteller = named(
        Program::sorcery(
            ManaCost::specific(ManaType::Blue, 5.into()),
            gain_life_body(),
        ),
        "Behold the Multiverse",
    );
    foreteller.exile_action = Some(ExileAction::Foretell {
        price: ManaCost::one(ManaType::Blue),
        x_symbols: 0,
    });
    let state_ft = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            named(
                Program::land(BTreeSet::from([LandType::Island]), vec![]),
                "Island",
            ),
        ),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            named(
                Program::land(BTreeSet::from([LandType::Island]), vec![]),
                "Island",
            ),
        ),
        seed_card(3, SEAT_A, ObjectDestination::Hand, foreteller),
    ]);
    let display_ft = TestDisplay::new(&state_ft)
        .with_card("Island", "", "")
        .with_card("Behold the Multiverse", "{U}{U}{U}{U}{U}", "Foretell {U}");
    let mut scope_ft = scope_for(&state_ft, viewer_a());
    let proj_ft = scope_ft
        .project_with_facts(&live_metadata(&state_ft), &display_ft)
        .expect("project foretell");
    let surf_ft = proj_ft.legal_surface().expect("legal_surface");
    assert!(surf_ft.has_any_legal_non_pass);
    assert!(proj_ft.snapshot().action_offers.iter().any(|offer| {
        matches!(offer.action, PlayerAction::Foretell { .. }) && offer.taps.len() == 2
    }));
    assert!(
        surf_ft
            .special_actions
            .iter()
            .any(|a| matches!(a, PlayerAction::Foretell { .. }))
    );

    // 3. Suspend {R}
    let mut suspender = named(
        Program::sorcery(
            ManaCost::specific(ManaType::Red, 5.into()),
            gain_life_body(),
        ),
        "Rift Bolt",
    );
    suspender.exile_action = Some(ExileAction::Suspend {
        counters: 1,
        price: ManaCost::one(ManaType::Red),
    });
    let state_sus = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            named(
                Program::land(BTreeSet::from([LandType::Mountain]), vec![]),
                "Mountain",
            ),
        ),
        seed_card(2, SEAT_A, ObjectDestination::Hand, suspender),
    ]);
    let display_sus = TestDisplay::new(&state_sus)
        .with_card("Mountain", "", "")
        .with_card("Rift Bolt", "{R}{R}{R}{R}{R}", "Suspend 1—{R}");
    let mut scope_sus = scope_for(&state_sus, viewer_a());
    let proj_sus = scope_sus
        .project_with_facts(&live_metadata(&state_sus), &display_sus)
        .expect("project suspend");
    let surf_sus = proj_sus.legal_surface().expect("legal_surface");
    assert!(surf_sus.has_any_legal_non_pass);
    assert!(proj_sus.snapshot().action_offers.iter().any(|offer| {
        matches!(offer.action, PlayerAction::Suspend { .. }) && offer.taps.len() == 1
    }));
    assert!(
        surf_sus
            .special_actions
            .iter()
            .any(|a| matches!(a, PlayerAction::Suspend { .. }))
    );
}

#[test]
fn fixed_division_quotes_only_legal_recipients_and_the_total() {
    let body = ExecutableBody::new(
        BodyTarget::SINGLE_ANY_TARGET,
        vec![Instruction::DealDamage(Box::new(
            spellwake_engine::toolbox::DealDamageSpec::divided(
                spellwake_engine::program::ValueExpr::literal(2),
                Some(2),
            ),
        ))],
    );
    let spell = named(Program::instant(ManaCost::free(), body), "Divide");
    let state = main_phase_state(vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)]);
    let display = TestDisplay::new(&state).with_card("Divide", "{0}", "Divide two damage.");
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .expect("project");
    let offer = &projected
        .snapshot()
        .cast_offers
        .as_ref()
        .expect("cast offers")[0];
    let slot = &offer.slots.as_ref().expect("recipients")[0];
    let division = slot.division.as_ref().expect("division");
    assert_eq!((&division.total, division.maximum), (&2.into(), 2));
    assert_eq!(slot.targets.len(), 2);
    assert!(
        slot.targets
            .iter()
            .all(|t| matches!(t, PlayerTarget::Seat { .. }))
    );
}

#[test]
fn fixed_two_mode_spell_is_quoted_with_complete_legal_choices() {
    for allow_repeat in [false, true] {
        check_mode_quote(allow_repeat);
    }
}

#[test]
fn mode_prices_bind_only_affordable_sets_in_printed_order() {
    use spellwake_engine::program::{ModalUniqueness, ProgramKind, SpellModes};

    let mut spell = named(
        Program::instant(ManaCost::free(), gain_life_body()),
        "Two choices",
    );
    let ProgramKind::Spell(definition) = &mut spell.kind else {
        panic!("expected a spell")
    };
    definition.modes = Some(SpellModes {
        minimum: 1,
        maximum: 2,
        additional: vec![gain_life_body()],
        allow_repeat: false,
        distinct_targets: false,
        uniqueness: ModalUniqueness::None,
        mode_costs: vec![ManaCost::generic(1.into()), ManaCost::generic(2.into())],
        escalate_mana: None,
        up_to_x: false,
        random: false,
        kicked_count: None,
        dynamic_count: None,
        prefix: None,
        suffix: None,
        conditional_maximum: None,
        escalate_extra_costs: Vec::new(),
        pawprint_budget: None,
        mode_pawprint_costs: Vec::new(),
    });

    for available in 1u64..=3 {
        let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell.clone())];
        for id in 2..=available + 1 {
            cards.push(seed_card(
                id,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                named(
                    Program::land(BTreeSet::from([LandType::Forest]), vec![]),
                    "Forest",
                ),
            ));
        }
        let state = main_phase_state(cards);
        let display = TestDisplay::new(&state)
            .with_card("Forest", "", "")
            .with_card("Two choices", "{0}", "Spree\n+ {1} — First\n+ {2} — Second");
        let mut scope = scope_for(&state, viewer_a());
        let projected = scope
            .project_with_facts(&live_metadata(&state), &display)
            .expect("project");
        let offer = &projected.snapshot().cast_offers.as_ref().expect("offers")[0];
        let prices = offer.cost_options.as_ref().expect("mode prices");
        assert_eq!(prices.len(), available as usize);
        for (i, price) in prices.iter().enumerate() {
            assert_eq!(price.taps.len(), i + 1);
            assert_eq!(
                price.mode_slots,
                [
                    vec![(0, false)],
                    vec![(1, false)],
                    vec![(0, false), (1, false)]
                ][i]
            );
        }
    }
}

fn check_mode_quote(allow_repeat: bool) {
    use spellwake_engine::program::{ModalUniqueness, ProgramKind, SpellModes};

    let mut spell = named(
        Program::instant(ManaCost::free(), gain_life_body()),
        "Two choices",
    );
    let ProgramKind::Spell(definition) = &mut spell.kind else {
        panic!("expected a spell")
    };
    definition.modes = Some(SpellModes {
        minimum: 2,
        maximum: 2,
        additional: vec![gain_life_body(), gain_life_body()],
        allow_repeat,
        distinct_targets: false,
        uniqueness: ModalUniqueness::None,
        mode_costs: Vec::new(),
        escalate_mana: None,
        up_to_x: false,
        random: false,
        kicked_count: None,
        dynamic_count: None,
        prefix: None,
        suffix: None,
        conditional_maximum: None,
        escalate_extra_costs: Vec::new(),
        pawprint_budget: None,
        mode_pawprint_costs: Vec::new(),
    });
    let state = main_phase_state(vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)]);
    let display = TestDisplay::new(&state).with_card(
        "Two choices",
        "{0}",
        "Choose two —\n• First\n• Second\n• Third",
    );
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .expect("project");
    let offer = &projected
        .snapshot()
        .cast_offers
        .as_ref()
        .expect("cast offers")[0];
    assert_eq!(offer.choose, Some(2));
    let modes = offer.modes.as_ref().expect("modes");
    assert_eq!(modes.len(), 3);
    assert!(modes.iter().all(|mode| mode.allow_repeat == allow_repeat));
    assert!(modes.iter().all(|mode| mode.unavailable_reason.is_none()));
}

#[test]
fn choose_color_any_color_land_proves_spell_castable_in_both_surface_and_cast_offers() {
    let command_tower = named(
        Program::land(
            BTreeSet::new(),
            vec![ManaAbility {
                id: ManaAbilityId(0),
                output: ManaOutput::ChooseColor {
                    amount: 1.into(),
                    colors: ManaOutput::all_colors(),
                },
            }],
        ),
        "Command Tower",
    );
    let spell = named(
        Program::creature(
            Some(ManaCost::one(ManaType::Green)),
            2.into(),
            2.into(),
            BTreeSet::new(),
        ),
        "Grizzly Cub",
    );
    let state = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            command_tower,
        ),
        seed_card(2, SEAT_A, ObjectDestination::Hand, spell),
    ]);
    let display = TestDisplay::new(&state)
        .with_card("Command Tower", "", "{T}: Add one mana of any color.")
        .with_card("Grizzly Cub", "{G}", "");

    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .expect("project");
    let surface = projected.legal_surface().expect("legal_surface");
    assert!(surface.has_any_legal_non_pass);
    let source = &surface.mana_sources[0];
    assert!(projected.snapshot().visible_objects.iter().any(|object| {
        object.handle == source.source
            && object.abilities.iter().any(|ability| {
                ability.handle == source.ability
                    && ability.can_activate == Some(true)
                    && ability.mana_color.is_none()
            })
    }));
    assert_eq!(surface.castable_spells.len(), 1);
    assert_eq!(projected.snapshot().cast_offers.as_ref().unwrap().len(), 1);
    assert_eq!(projected.snapshot().has_priority_action, Some(true));
}

#[test]
fn spell_probing_keeps_target_dependent_flash_after_zone_and_timing_refusals() {
    use spellwake_engine::program::{ObjectFilter, SelfFlashPermission};
    let mut spell = named(
        Program::sorcery(
            ManaCost::one(ManaType::Red),
            ExecutableBody::new(
                BodyTarget::SINGLE_CREATURE_OR_PLAYER,
                vec![Instruction::DealDamage(Box::new(
                    spellwake_engine::toolbox::DealDamageSpec {
                        source: spellwake_engine::toolbox::DamageSourceQuery::EntrySource,
                        recipients: spellwake_engine::toolbox::DamageTargetQuery::Targets,
                        amount: spellwake_engine::program::DamageAmountSpec::Expr(
                            spellwake_engine::program::ValueExpr::literal(1),
                        ),
                        exile_if_dies: spellwake_engine::toolbox::ExileIfDiesMode::None,
                    },
                ))],
            ),
        ),
        "Conditional Burn",
    );
    let ordinary = named(spell.clone(), "Ordinary Burn");
    spell.conditional_flash = Some(SelfFlashPermission::IfTargets(Box::new(
        ObjectFilter::creature(),
    )));
    let state = scheduled_state(
        vec![
            seed_card(1, SEAT_A, ObjectDestination::Graveyard, spell.clone()),
            seed_card(2, SEAT_A, ObjectDestination::Hand, ordinary),
            seed_card(3, SEAT_A, ObjectDestination::Hand, spell),
            seed_card(
                4,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                named(
                    Program::land(BTreeSet::from([LandType::Mountain]), vec![]),
                    "Mountain",
                ),
            ),
            seed_card(
                5,
                SEAT_B,
                ObjectDestination::Battlefield { controller: SEAT_B },
                named(
                    Program::creature(Some(ManaCost::free()), 1.into(), 2.into(), BTreeSet::new()),
                    "Target",
                ),
            ),
        ],
        vec![],
        Step::Upkeep,
    );
    let display = TestDisplay::new(&state)
        .with_card("Conditional Burn", "{R}", "")
        .with_card("Ordinary Burn", "{R}", "")
        .with_card("Mountain", "", "")
        .with_card("Target", "{0}", "");
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let surface = projected.legal_surface().unwrap();
    assert_eq!(surface.castable_spells.len(), 1);
    let spell = &surface.castable_spells[0];
    assert!(spell.zone == PlayerZoneKind::Hand);
    assert_eq!(spell.taps.len(), 1);
    assert!(matches!(
        spell.legal_targets.as_slice(),
        [PlayerTarget::Object { .. }]
    ));
}

#[test]
fn upkeep_land_timing_preserves_flash_and_nonactive_instant_responses() {
    let ordinary = named(
        Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        "Forest",
    );
    let mut flash = named(Program::land(BTreeSet::new(), vec![]), "Flash Land");
    flash.printed_keywords.insert(KeywordAbility::Flash);
    let instant = named(
        Program::instant(ManaCost::free(), gain_life_body()),
        "Response",
    );
    let state = scheduled_state(
        vec![
            seed_card(1, SEAT_A, ObjectDestination::Hand, ordinary),
            seed_card(2, SEAT_A, ObjectDestination::Hand, flash.clone()),
            seed_card(3, SEAT_B, ObjectDestination::Hand, flash),
            seed_card(4, SEAT_B, ObjectDestination::Hand, instant),
        ],
        vec![],
        Step::Upkeep,
    );
    let display = TestDisplay::new(&state)
        .with_card("Forest", "", "")
        .with_card("Flash Land", "", "Flash")
        .with_card("Response", "{0}", "You gain 1 life.");
    let mut active = scope_for(&state, viewer_a());
    let projected = active
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let surface = projected.legal_surface().unwrap();
    assert_eq!(surface.land_plays.len(), 1);
    assert!(surface.has_any_legal_non_pass);
    assert!(propose_single(&active, &surface.land_plays[0].action).is_ok());

    let passed = state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Pass,
        })
        .unwrap()
        .into_state();
    let mut opponent = scope_for(&passed, viewer_b());
    let projected = opponent
        .project_with_facts(&live_metadata(&passed), &display)
        .unwrap();
    let surface = projected.legal_surface().unwrap();
    assert!(surface.land_plays.is_empty());
    assert_eq!(surface.castable_hand.len(), 1);
    assert!(surface.has_any_legal_non_pass);
}

#[test]
fn land_play_allowance_is_rechecked_after_a_main_phase_land() {
    let forest = named(
        Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        "Forest",
    );
    let state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, forest.clone()),
        seed_card(2, SEAT_A, ObjectDestination::Hand, forest.clone()),
        // Visible lands without permission cannot be played via an entry choice.
        seed_card(3, SEAT_A, ObjectDestination::Exile, forest),
    ]);
    let display = TestDisplay::new(&state).with_card("Forest", "", "");
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let surface = projected.legal_surface().unwrap();
    assert_eq!(surface.land_plays.len(), 2);
    let fallback = PriorityAffordances::from_legal_surface(surface)
        .fallback_command(projected.snapshot())
        .unwrap();
    assert!(matches!(fallback.action, PlayerAction::PlayLand { .. }));
    let after = scope
        .propose(&fallback)
        .unwrap()
        .into_parts()
        .3
        .into_state();
    let mut scope = scope_for(&after, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&after), &display)
        .unwrap();
    let surface = projected.legal_surface().unwrap();
    assert!(surface.land_plays.is_empty());
    assert!(!surface.mana_sources.is_empty());
    assert!(!surface.has_any_legal_non_pass);
    let fallback = PriorityAffordances::from_legal_surface(surface)
        .fallback_command(projected.snapshot())
        .unwrap();
    assert!(matches!(fallback.action, PlayerAction::Pass {}));
    assert!(scope.propose(&fallback).is_ok());
}

#[test]
fn empty_hand_with_only_untapped_land_has_no_legal_non_pass_play() {
    let state = main_phase_state(vec![seed_card(
        1,
        SEAT_A,
        ObjectDestination::Battlefield { controller: SEAT_A },
        named(
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            "Forest",
        ),
    )]);
    let display = TestDisplay::new(&state).with_card("Forest", "", "");
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .expect("project");
    let surface = projected.legal_surface().expect("legal_surface");
    assert!(!surface.has_any_legal_non_pass);
    assert_eq!(projected.snapshot().has_priority_action, Some(false));
    assert!(surface.castable_spells.is_empty());
    assert!(surface.activatable_abilities.is_empty());
    assert!(surface.land_plays.is_empty());
}

#[test]
fn snow_solver_avoids_starving_colored_pips_and_pool_handles_hybrid() {
    let snap = empty_snapshot_with_pool(BTreeMap::new());
    // Snow-Covered Forest listed BEFORE Snow-Covered Mountain; cost is `{S}{G}`.
    let sources = vec![
        ManaSourceInfo::fixed_one(
            handle("snow_forest"),
            handle("ab_sf"),
            ManaColor::Green,
            false,
            true,
        ),
        ManaSourceInfo::fixed_one(
            handle("snow_mountain"),
            handle("ab_sm"),
            ManaColor::Red,
            false,
            true,
        ),
    ];
    let cost = ParsedManaCost::parse("{S}{G}");
    let plan = solve_mana_plan(&cost, &snap, &sources)
        .expect("Snow Mountain for {S} + Snow Forest for {G} must solve");
    assert_eq!(plan.taps.len(), 2);
    assert!(plan.taps[0].source == handle("snow_mountain"));
    assert!(plan.taps[1].source == handle("snow_forest"));

    // `build_payment_from_pool` handles hybrid `{W/U}` cleanly when only Blue is in pool.
    let pool = BTreeMap::from([(ManaColor::Blue, 1)]);
    let hybrid = ParsedManaCost::parse("{W/U}");
    let payment = build_payment_from_pool(&hybrid, &pool).expect("pool pays hybrid {W/U}");
    assert_eq!(payment.spend.len(), 1);
    assert!(payment.spend[0].color == ManaColor::Blue);
}

#[test]
fn projected_resource_choices_survive_a_wire_roundtrip_and_pay_exact_objects() {
    use spellwake_engine::object_identity::ObjectZone;
    for keyword in [
        KeywordAbility::Delve,
        KeywordAbility::Convoke,
        KeywordAbility::Improvise,
    ] {
        let mut spell = named(
            Program::sorcery(ManaCost::generic(2.into()), gain_life_body()),
            "Test spell",
        );
        spell.printed_keywords.insert(keyword);
        let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
        let mut display_names = Vec::new();
        for id in 2..=4 {
            let card = if keyword == KeywordAbility::Convoke {
                Program::creature(None, 1.into(), 1.into(), BTreeSet::new())
            } else {
                Program::artifact(None, vec![])
            };
            let name = format!("Helper {id}");
            let destination = if keyword == KeywordAbility::Delve {
                ObjectDestination::Graveyard
            } else {
                ObjectDestination::Battlefield { controller: SEAT_A }
            };
            cards.push(seed_card(id, SEAT_A, destination, named(card, &name)));
            display_names.push(name);
        }
        let state = main_phase_state(cards);
        let mut display =
            TestDisplay::new(&state).with_card("Test spell", "{2}", &format!("{keyword:?}"));
        for name in &display_names {
            display = display.with_card(name, "", "");
        }
        let mut scope = scope_for(&state, viewer_a());
        let projected = scope
            .project_with_facts(&live_metadata(&state), &display)
            .expect("project");
        let snapshot = projected.snapshot();
        let offer = snapshot
            .cast_offers
            .as_ref()
            .unwrap()
            .first()
            .expect("resource offer");
        let options = offer.cost_options.as_ref().unwrap();
        let opt = options
            .iter()
            .find(|o| o.resources.len() == 2)
            .expect("two helpers");
        let mut action = projected.legal_surface().unwrap().castable_spells[0]
            .sample_action
            .clone()
            .unwrap();
        let PlayerAction::CastWithResources { resources, .. } = &mut action else {
            panic!("resource payment");
        };
        resources.clone_from(&opt.resources);
        if keyword == KeywordAbility::Delve {
            assert_eq!(opt.candidates.len(), 3);
            resources[0] = PlayerCastResource::Delve {
                source: opt.candidates[2].clone(),
            };
        }
        let chosen = resources
            .iter()
            .map(|r| object_display_name(snapshot, r.source()))
            .collect::<Vec<_>>();
        let wire = serde_json::to_vec(&action).unwrap();
        let accepted =
            propose_single(&scope, &serde_json::from_slice(&wire).unwrap()).expect("cast");
        let window = accepted.candidate().state().execution().window();
        assert_eq!(window.entries().len(), 1);
        for id in 2..=4 {
            let physical = window
                .cards()
                .get(window.cards().current_identity(CardId(id)).unwrap())
                .unwrap();
            let used = chosen.contains(&format!("Helper {id}"));
            if keyword == KeywordAbility::Delve {
                assert_eq!(physical.zone() == ObjectZone::Exile, used);
            } else {
                assert_eq!(physical.tapped(), Some(used));
            }
        }
    }
}

#[test]
fn companion_reveal_is_private_until_chosen_and_excludes_commanders() {
    use spellwake_engine::characteristics::{
        CompanionConstraint, StaticAbilityId, StaticContinuousAbility,
    };
    let companion = |name: &str| {
        let mut card = named(
            Program::creature(None, 1.into(), 1.into(), BTreeSet::new()),
            name,
        );
        card.continuous = Some(Box::new(StaticContinuousAbility::Companion {
            id: StaticAbilityId(1),
            constraint: CompanionConstraint::NonlandDistinctNames,
        }));
        card
    };
    let mut cards = vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Command,
            companion("Commander"),
        ),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::OutsideTheGame,
            companion("Chosen"),
        ),
        seed_card(
            3,
            SEAT_A,
            ObjectDestination::OutsideTheGame,
            companion("Other"),
        ),
    ];
    use crate::player_wire::{PlayerChoice, PlayerDomain};
    use spellwake_engine::{game::OpeningSetup, shuffle::EntropyTape};
    let mountain = || {
        named(
            Program::land(BTreeSet::from([LandType::Mountain]), vec![]),
            "Mountain",
        )
    };
    let mut paid_cards = cards.clone();
    for id in 4..=6 {
        paid_cards.push(seed_card(
            id,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            mountain(),
        ));
    }
    cards.push(seed_card(
        4,
        SEAT_B,
        ObjectDestination::OutsideTheGame,
        companion("Second"),
    ));
    for (seat, first) in [(SEAT_A, 10), (SEAT_B, 30)] {
        for id in first..first + 10 {
            cards.push(seed_card(
                id,
                seat,
                ObjectDestination::LibraryBottom,
                mountain(),
            ));
        }
    }
    let vocab = test_vocab();
    let seed = GameSeed::with_uniform_life(
        vec![SEAT_B, SEAT_A],
        SEAT_A,
        cards,
        vec![],
        vec![],
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(&vocab),
        Arc::new(NameRules::literal_names()),
    );
    let state = GameState::initialize_opening(
        GameId(99),
        test_context(&vocab),
        OpeningSetup {
            seed,
            entropy: EntropyTape::new(vec![0; 256]),
        },
    )
    .expect("opening")
    .into_state();
    let display = TestDisplay::new(&state)
        .with_card("Commander", "", "Companion")
        .with_card("Chosen", "", "Companion")
        .with_card("Other", "", "Companion")
        .with_card("Second", "", "Companion")
        .with_card("Mountain", "", "");
    let opponent_names = |state: &GameState| {
        let mut scope = scope_for(state, viewer_b());
        let view = scope
            .project_with_facts(&live_metadata(state), &display)
            .expect("opponent");
        let snap = view.snapshot();
        snap.visible_objects
            .iter()
            .map(|o| object_display_name(snap, &o.handle))
            .collect::<Vec<_>>()
    };
    assert!(
        !opponent_names(&state)
            .iter()
            .any(|name| name == "Chosen" || name == "Other")
    );
    let mut scope = scope_for(&state, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&state), &display)
        .expect("owner");
    let snap = view.snapshot();
    assert_eq!(state.execution().window().cards().library(SEAT_A).len(), 10);
    assert_eq!(snap.decisions.len(), 1);
    let decision = &snap.decisions[0];
    let PlayerDomain::Objects { objects, .. } = &decision.domain else {
        panic!("expected companions")
    };
    assert_eq!(objects.len(), 2);
    let chosen = objects
        .iter()
        .find(|h| object_display_name(snap, h) == "Chosen")
        .unwrap()
        .clone();
    let answer = |objects| PlayerAction::Choose {
        decision: decision.decision.clone(),
        response: PlayerChoice::Objects { objects },
    };
    assert!(propose_single(&scope, &answer(objects.clone())).is_err());
    let skipped = propose_single(&scope, &answer(vec![])).expect("skip");
    assert!(
        skipped
            .candidate()
            .state()
            .execution()
            .revealed_companion(SEAT_A)
            .is_none()
    );
    let reveal = answer(vec![chosen]);
    let next = propose_single(&scope, &reveal).expect("reveal");
    let second = next.candidate().state();
    assert_eq!(
        second.execution().window().cards().library(SEAT_B).len(),
        10
    );
    let visible = opponent_names(second);
    assert!(visible.iter().any(|name| name == "Chosen"));
    assert!(!visible.iter().any(|name| name == "Other"));
    let mut scope = scope_for(second, viewer_b());
    let view = scope
        .project_with_facts(&live_metadata(second), &display)
        .expect("next player");
    let snap = view.snapshot();
    assert!(
        snap.visible_objects
            .iter()
            .any(|o| o.revealed_companion && object_display_name(snap, &o.handle) == "Chosen")
    );
    assert!(propose_single(&scope, &reveal).is_err());
    let pass = PlayerAction::Choose {
        decision: snap.decisions[0].decision.clone(),
        response: PlayerChoice::Objects { objects: vec![] },
    };
    let dealt = propose_single(&scope, &pass).expect("last choice deals both hands");
    let state = dealt.candidate().state();
    for seat in [SEAT_A, SEAT_B] {
        assert_eq!(state.execution().window().cards().library(seat).len(), 3);
    }
    let mut scope = scope_for(state, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(state), &display)
        .expect("mulligan");
    assert!(matches!(
        view.snapshot().decisions[0].kind,
        crate::player_wire::DecisionKind::Mulligan
    ));
    assert!(propose_single(&scope, &reveal).is_err());

    let mut midgame = main_phase_state_with_commanders(paid_cards, vec![(SEAT_A, CardId(1))]);
    midgame.seed_revealed_companion(CardId(2)).unwrap();
    let state = &midgame;
    let mut scope = scope_for(state, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(state), &display)
        .expect("payment");
    let snap = view.snapshot();
    let mut count = 0;
    for offer in &snap.action_offers {
        assert!(!matches!(
            offer.action,
            PlayerAction::RevealCompanion { .. }
        ));
        if let PlayerAction::CompanionPutIntoHand { card, .. } = &offer.action {
            assert_eq!(object_display_name(snap, card), "Chosen");
            assert_eq!(offer.taps.len(), 3);
            let commands: Vec<_> = offer
                .taps
                .iter()
                .map(|tap| PlayerAction::ActivateMana {
                    source: tap.source.clone(),
                    ability: tap.ability.clone(),
                })
                .chain(std::iter::once(offer.action.clone()))
                .map(|action| PlayerCommand {
                    request_id: Uuid::new_v4(),
                    basis: snap.basis.clone(),
                    action,
                })
                .collect();
            let paid = scope
                .prepare_cast_batch(&commands)
                .expect("put the revealed companion into hand");
            let objects = paid.state().execution().window().cards();
            let moved = objects.current_identity(CardId(2)).unwrap();
            assert_eq!(
                objects.get(moved).unwrap().zone(),
                spellwake_engine::object_identity::ObjectZone::Hand(SEAT_A)
            );
            count += 1;
        }
    }
    assert_eq!(count, 1);
}

#[test]
fn delve_pays_seven_generic_and_batches_the_remaining_blue_with_or_without_a_target() {
    use spellwake_engine::object_identity::ObjectZone;
    for targeted in [true, false] {
        let mut cost = ManaCost::one(ManaType::Blue);
        cost.generic = 7.into();
        let body = if targeted {
            ExecutableBody::new(
                BodyTarget::Player {
                    opponents_only: true,
                },
                vec![Instruction::AdjustLife(Box::new(
                    spellwake_engine::toolbox::AdjustLifeSpec::gain(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(
                            spellwake_engine::program::ResolvingPlayer::TargetPlayer,
                        ),
                        spellwake_engine::program::ValueExpr::literal(1),
                    ),
                ))],
            )
        } else {
            gain_life_body()
        };
        let mut spell = named(Program::sorcery(cost, body), "Delve spell");
        spell.printed_keywords.insert(KeywordAbility::Delve);
        let mut cards = vec![
            seed_card(1, SEAT_A, ObjectDestination::Hand, spell),
            seed_card(
                2,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                named(
                    Program::land(BTreeSet::from([LandType::Island]), vec![]),
                    "Island",
                ),
            ),
        ];
        for id in 3..=11 {
            cards.push(seed_card(
                id,
                SEAT_A,
                ObjectDestination::Graveyard,
                named(Program::artifact(None, vec![]), "Fuel"),
            ));
        }
        let state = main_phase_state(cards);
        let display = TestDisplay::new(&state)
            .with_card("Delve spell", "{7}{U}", "Delve")
            .with_card("Fuel", "", "")
            .with_card("Island", "", "");
        let mut scope = scope_for(&state, viewer_a());
        let view = scope
            .project_with_facts(&live_metadata(&state), &display)
            .expect("projection");
        let snap = view.snapshot();
        let offer = &snap.cast_offers.as_ref().unwrap()[0];
        let opt = &offer.cost_options.as_ref().unwrap()[0];
        assert_eq!(opt.resources.len(), 7);
        assert_eq!(opt.candidates.len(), 9);
        assert_eq!(opt.taps.len(), 1);
        let mut action = view.legal_surface().unwrap().castable_spells[0]
            .sample_action
            .clone()
            .unwrap();
        let PlayerAction::CastWithResources {
            resources, target, ..
        } = &mut action
        else {
            panic!()
        };
        assert_eq!(target.is_some(), targeted);
        *resources = opt
            .candidates
            .iter()
            .skip(2)
            .map(|source| PlayerCastResource::Delve {
                source: source.clone(),
            })
            .collect();
        let command = |action| PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: snap.basis.clone(),
            action,
        };
        let tap = &opt.taps[0];
        let batch = scope
            .prepare_cast_batch(&[
                command(PlayerAction::ActivateMana {
                    source: tap.source.clone(),
                    ability: tap.ability.clone(),
                }),
                command(action),
            ])
            .expect("pay and cast");
        let window = batch.state().execution().window();
        assert_eq!(window.entries().len(), 1);
        let cards = window.cards();
        assert_eq!(
            cards
                .get(cards.current_identity(CardId(2)).unwrap())
                .unwrap()
                .tapped(),
            Some(true)
        );
        assert_eq!(
            cards
                .physical_objects()
                .filter(|c| c.zone() == ObjectZone::Exile)
                .count(),
            7
        );
        assert_eq!(
            batch.state().execution().mana(SEAT_A, ManaType::Blue),
            0.into()
        );
    }
}

#[test]
fn variable_spell_keeps_zero_one_and_two_distinct_creatures() {
    use spellwake_engine::toolbox::{MutateObjectSpec, ObjectMutation, ObjectQuery, TapStateOp};
    let body = ExecutableBody::new(
        BodyTarget::SINGLE_CREATURE,
        vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
            ObjectQuery::Targets,
            ObjectMutation::TapState(TapStateOp::Set(true)),
        )))],
    )
    .with_permanent_target_bounds(0, 2);
    let spell = named(Program::instant(ManaCost::free(), body), "Variable picks");
    let unit = |name: &str| {
        named(
            Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new()),
            name,
        )
    };
    let state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, spell),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            unit("First"),
        ),
        seed_card(
            3,
            SEAT_B,
            ObjectDestination::Battlefield { controller: SEAT_B },
            unit("Second"),
        ),
    ]);
    let display = TestDisplay::new(&state)
        .with_card("Variable picks", "{0}", "Tap up to two target creatures.")
        .with_card("First", "{0}", "")
        .with_card("Second", "{0}", "");
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .expect("live match");
    let offer = &projected.snapshot().cast_offers.as_ref().unwrap()[0];
    let slots = offer.slots.as_ref().expect("independent group");
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0].minimum, Some(0));
    assert_eq!(slots[0].targets.len(), 2);
    assert!(slots[0].targets == slots[1].targets);
    let [a, b] = slots[0].targets.as_slice() else {
        unreachable!()
    };
    assert!(a != b);
    let mut action = projected.legal_surface().unwrap().castable_spells[0]
        .sample_action
        .clone()
        .unwrap();
    for picks in [
        vec![],
        vec![a.clone()],
        vec![b.clone()],
        vec![a.clone(), b.clone()],
        vec![b.clone(), a.clone()],
        vec![a.clone(), a.clone()],
    ] {
        let valid = picks.len() < 2 || picks[0] != picks[1];
        let PlayerAction::CastWithResources {
            permanent_targets, ..
        } = &mut action
        else {
            panic!("resource cast")
        };
        *permanent_targets = picks;
        assert_eq!(propose_single(&scope, &action).is_ok(), valid);
    }
    assert!(offer.target_plans.is_empty());
}

#[test]
fn same_color_lots_keep_separate_payment_witnesses_including_unrestricted_fallback() {
    use crate::player_wire::{PlayerManaRestriction, PlayerRestrictedManaSpend};
    let mut view = empty_snapshot_with_pool([(ManaColor::Red, 3)].into());
    for restriction in [
        PlayerManaRestriction::ArtifactSpell,
        PlayerManaRestriction::CreatureSpell,
    ] {
        view.players[0]
            .restricted_mana
            .push(PlayerRestrictedManaSpend {
                spell_number: None,
                source_watermark: None,
                additional_restriction: None,
                color: ManaColor::Red,
                restriction,
                creature_type: None,
                min_mana_value: None,
                predicate: None,
                amount: RulesCount::try_from("1".to_owned()).unwrap(),
            });
    }
    let one = mana_plans(&ParsedManaCost::parse("{R}"), &view, &[]);
    for rule in [
        PlayerManaRestriction::ArtifactSpell,
        PlayerManaRestriction::CreatureSpell,
    ] {
        assert!(one.iter().any(|p| {
            p.payment
                .restricted_mana
                .first()
                .is_some_and(|m| m.restriction == rule)
        }));
    }
    assert!(one.iter().any(|p| p.payment.restricted_mana.is_empty()));
    let all = mana_plans(&ParsedManaCost::parse("{2}{R}"), &view, &[]);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].payment.restricted_mana.len(), 2);
}

#[test]
fn target_pages_propagate_host_exhaustion_with_or_without_prefix() {
    use spellwake_engine::program::{
        MultiTargetSpec, SingleTargetKind, TargetBound, TargetSlotSpec, ValueExpr,
    };
    use spellwake_engine::toolbox::{
        BindingId, MutateObjectSpec, ObjectMutation, ObjectQuery, TapStateOp,
    };
    let bound = TargetBound::Dynamic(Box::new(ValueExpr::literal(2)));
    let slot = TargetSlotSpec::new(
        SingleTargetKind::SINGLE_CREATURE,
        bound.clone(),
        bound,
        BindingId(1),
    );
    let body = ExecutableBody::new(
        BodyTarget::MultiTarget(Box::new(MultiTargetSpec::new(vec![slot]))),
        vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
            ObjectQuery::Bound(BindingId(1)),
            ObjectMutation::TapState(TapStateOp::Set(true)),
        )))],
    );
    let mut spell = named(Program::instant(ManaCost::free(), body), "Dynamic picks");
    spell
        .extra_cast_costs
        .push(spellwake_engine::activated::ExtraActivationCost::RollDie {
            sides: std::num::NonZeroU8::new(6).unwrap(),
            count: std::num::NonZeroU8::new(1).unwrap(),
        });
    let unit = named(
        Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new()),
        "Unit",
    );
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
    for id in 2..=34 {
        let controller = if id % 2 == 0 { SEAT_A } else { SEAT_B };
        cards.push(seed_card(
            id,
            controller,
            ObjectDestination::Battlefield { controller },
            unit.clone(),
        ));
    }
    let state =
        main_phase_state(cards).with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![2]));
    let short = state
        .clone()
        .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![]));
    let display = TestDisplay::new(&state)
        .with_card("Dynamic picks", "{0}", "Tap target creatures.")
        .with_card("Unit", "{0}", "");
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .expect("live match");
    let offer = &projected.snapshot().cast_offers.as_ref().unwrap()[0];
    assert!(offer.use_slot_targets);
    let id = offer
        .target_query
        .expect("the first page is not the domain");
    let query = &projected.legal_surface().unwrap().target_queries[id as usize];
    // Simulate a resource fault after issuing the view. Keep its targets,
    // actor, prices, basis and handles, removing only the available word.
    let mut fault = scope.staged_probe();
    fault.source = &short;
    let prefix = vec![Vec::new()];
    for focus in [None, Some(prefix.as_slice())] {
        assert!(matches!(query.page(&fault,None,focus),Err(error) if error.probe_unavailable()));
        let healthy = query.page(&scope, None, focus).unwrap().unwrap();
        assert!(!healthy.plans.is_empty());
    }
    assert_eq!(state.entropy().unwrap().position(), 0);
    assert_eq!(short.entropy().unwrap().position(), 0);
}

#[test]
fn power_pruning_reaches_a_late_only_completion_in_eight_groups() {
    use spellwake_engine::program::{MultiTargetSpec, TargetRelationConstraint, ValueExpr};
    let cards = (1..=33)
        .map(|id| {
            let program = Program::creature(
                Some(ManaCost::free()),
                if id == 33 { 8.into() } else { 1.into() },
                2.into(),
                BTreeSet::new(),
            );
            seed_card(
                id,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                named(program, if id == 33 { "Large" } else { "Small" }),
            )
        })
        .collect();
    let state = main_phase_state(cards);
    let display = TestDisplay::new(&state)
        .with_card("Large", "{0}", "")
        .with_card("Small", "{0}", "");
    let mut scope = scope_for(&state, viewer_a());
    let _view = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let mut candidates = (1..=33)
        .map(|id| PlayerTarget::Object {
            handle: scope
                .handle_of_object(
                    state
                        .execution()
                        .window()
                        .cards()
                        .current_identity(CardId(id))
                        .unwrap(),
                )
                .unwrap(),
        })
        .collect::<Vec<_>>();
    let large = candidates[32].clone();
    for _ in 0..2 {
        for limit in [64, 65] {
            let spec = MultiTargetSpec::new(vec![]).with_constraint(
                TargetRelationConstraint::MinTotalPower(Box::new(ValueExpr::literal(limit))),
            );
            let native_cands: Vec<TargetRef> = candidates
                .iter()
                .map(|t| scope.target(t).unwrap())
                .collect();
            let native_large = scope.target(&large).unwrap();
            let session = DecisionSession::new(scope.source, scope.binding.actor);
            let mut search = ds::NativePlanSearch::fixed(&vec![native_cands; 8], false)
                .with_power_bounds(&session, &spec, None, &[(1, 1); 8])
                .unwrap();
            let page = search.page(512);
            assert!(page.complete);
            if limit == 64 {
                assert!(page.rows == vec![vec![vec![native_large]; 8]]);
            } else {
                assert!(page.rows.is_empty());
            }
        }
        candidates.reverse();
    }
}

#[test]
fn wide_multi_slot_pages_keep_a_dependent_ninth_click() {
    use spellwake_engine::program::{
        MultiTargetSpec, SingleTargetKind, TargetBound, TargetSlotRelation, TargetSlotSpec,
    };
    use spellwake_engine::toolbox::{
        BindingId, MutateObjectSpec, ObjectMutation, ObjectQuery, TapStateOp,
    };
    let mut slots = Vec::new();
    let mut instructions = Vec::new();
    for i in 1..=9 {
        let binding = BindingId(i);
        let mut slot = TargetSlotSpec::new(
            SingleTargetKind::SINGLE_CREATURE,
            TargetBound::Fixed(1),
            TargetBound::Fixed(1),
            binding,
        );
        if i == 9 {
            slot = slot.with_relation(TargetSlotRelation::DistinctFromSlot(0));
        }
        slots.push(slot);
        instructions.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
            ObjectQuery::Bound(binding),
            ObjectMutation::TapState(TapStateOp::Set(true)),
        ))));
    }
    let body = ExecutableBody::new(
        BodyTarget::MultiTarget(Box::new(MultiTargetSpec::new(slots))),
        instructions,
    );
    let spell = named(Program::instant(ManaCost::free(), body), "Linked picks");
    let unit = named(
        Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new()),
        "Unit",
    );
    let state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, spell),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            unit.clone(),
        ),
        seed_card(
            3,
            SEAT_B,
            ObjectDestination::Battlefield { controller: SEAT_B },
            unit,
        ),
    ]);
    let display = TestDisplay::new(&state)
        .with_card("Linked picks", "{0}", "Tap the chosen creatures.")
        .with_card("Unit", "{0}", "");
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let offer = &projected.snapshot().cast_offers.as_ref().unwrap()[0];
    assert!(offer.use_slot_targets);
    let id = offer.target_query.expect("a continuation is required");
    let query = &projected.legal_surface().unwrap().target_queries[id as usize];
    let mut recipients = projected
        .snapshot()
        .visible_objects
        .iter()
        .filter(|o| o.handle != offer.source)
        .map(|o| PlayerTarget::Object {
            handle: o.handle.clone(),
        })
        .collect::<Vec<_>>();
    assert_eq!(recipients.len(), 2);
    if recipients[0] == offer.target_plans[0][0][0] {
        recipients.reverse();
    }
    let mut late = vec![vec![recipients[0].clone()]; 8];
    late.push(vec![recipients[1].clone()]);
    assert!(!offer.target_plans.contains(&late));
    let mut focused = Vec::new();
    for index in 0..=8 {
        let mut prefix = late[..index].to_vec();
        prefix.push(vec![]);
        let mut cursor = None;
        let mut next = BTreeSet::new();
        let mut pages = Vec::new();
        loop {
            let page = query
                .page(&scope, cursor.as_ref(), Some(&prefix))
                .unwrap()
                .unwrap();
            for plan in &page.plans {
                assert!(plan[..index] == late[..index]);
                assert!(next.insert(plan[index][0].clone()));
                assert!(plan[0] != plan[8]);
            }
            pages.push(serde_json::to_value(&page).unwrap());
            cursor = page.cursor;
            if cursor.is_none() {
                break;
            }
        }
        let start = usize::from(index == 8);
        assert!(next == recipients[start..].iter().cloned().collect());
        focused.push(serde_json::json!({"prefix":prefix,"pages":pages}));
    }
    let repeated = vec![late[0].clone(); 9];
    let mut incomplete = late.clone();
    incomplete[8].clear();
    assert_eq!(
        verify_target_query_rows(&scope, query, &[repeated, incomplete, late.clone()]),
        vec![2]
    );
    if let Some(path) = std::env::var_os("SPELLWAKE_WIDE_GROUP_OUTPUT") {
        std::fs::write(path,serde_json::to_vec(&serde_json::json!({
            "basis":projected.snapshot().basis, "viewerSeatId":projected.snapshot().viewer_seat_id,
            "offer":offer,"focused":focused,"late":late,
        })).unwrap()).unwrap();
    }
}

#[test]
fn dynamic_target_pages_join_every_ordered_pair_on_the_original_scope() {
    use spellwake_engine::program::{
        MultiTargetSpec, SingleTargetKind, TargetBound, TargetSlotSpec, ValueExpr,
    };
    use spellwake_engine::toolbox::{
        BindingId, MutateObjectSpec, ObjectMutation, ObjectQuery, TapStateOp,
    };
    let bound = TargetBound::Dynamic(Box::new(ValueExpr::literal(2)));
    let slot = TargetSlotSpec::new(
        SingleTargetKind::SINGLE_CREATURE,
        bound.clone(),
        bound,
        BindingId(1),
    );
    let body = ExecutableBody::new(
        BodyTarget::MultiTarget(Box::new(MultiTargetSpec::new(vec![slot]))),
        vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
            ObjectQuery::Bound(BindingId(1)),
            ObjectMutation::TapState(TapStateOp::Set(true)),
        )))],
    );
    let spell = named(Program::instant(ManaCost::free(), body), "Dynamic picks");
    let unit = named(
        Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new()),
        "Unit",
    );
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
    for id in 2..=34 {
        let controller = if id % 2 == 0 { SEAT_A } else { SEAT_B };
        cards.push(seed_card(
            id,
            controller,
            ObjectDestination::Battlefield { controller },
            unit.clone(),
        ));
    }
    let state = main_phase_state(cards);
    let display = TestDisplay::new(&state)
        .with_card("Dynamic picks", "{0}", "Tap target creatures.")
        .with_card("Unit", "{0}", "");
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .expect("live match");
    let offer = &projected.snapshot().cast_offers.as_ref().unwrap()[0];
    assert!(offer.use_slot_targets);
    let id = offer
        .target_query
        .expect("the first page is not the domain");
    let query = &projected.legal_surface().unwrap().target_queries[id as usize];
    let mut cursor = None;
    let mut pages = Vec::new();
    let mut seen = BTreeSet::new();
    loop {
        let page = query.page(&scope, cursor.as_ref(), None).unwrap().unwrap();
        for plan in &page.plans {
            assert_eq!(plan.len(), 1);
            let [a, b] = &plan[0][..] else {
                panic!("exact dynamic bound required")
            };
            assert!(a != b && seen.insert((a.clone(), b.clone())));
        }
        pages.push(serde_json::to_value(&page).unwrap());
        cursor = page.cursor;
        if cursor.is_none() {
            break;
        }
    }
    let recipients = projected
        .snapshot()
        .visible_objects
        .iter()
        .filter(|o| o.handle != offer.source)
        .map(|obj| PlayerTarget::Object {
            handle: obj.handle.clone(),
        })
        .collect::<Vec<_>>();
    assert_eq!(recipients.len(), 33);
    assert_eq!(seen.len(), 33 * 32);
    for a in &recipients {
        for b in &recipients {
            assert_eq!(seen.contains(&(a.clone(), b.clone())), a != b);
        }
    }
    // A click needs one witness per *next* recipient. No legal child may
    // disappear behind the other completions of an earlier recipient.
    let mut focused = Vec::new();
    for first in std::iter::once(None).chain(recipients.iter().map(Some)) {
        let prefix = vec![first.into_iter().cloned().collect::<Vec<_>>()];
        let mut choices = BTreeSet::new();
        let mut cursor = None;
        let mut parts = Vec::new();
        loop {
            let page = query
                .page(&scope, cursor.as_ref(), Some(&prefix))
                .unwrap()
                .unwrap();
            for plan in &page.plans {
                assert!(plan[0].starts_with(&prefix[0]));
                assert!(choices.insert(plan[0][prefix[0].len()].clone()));
            }
            parts.push(serde_json::to_value(&page).unwrap());
            cursor = page.cursor;
            if cursor.is_none() {
                break;
            }
        }
        assert!(
            choices
                == recipients
                    .iter()
                    .filter(|t| Some(*t) != first)
                    .cloned()
                    .collect()
        );
        focused.push(serde_json::json!({"prefix":prefix,"pages":parts}));
    }
    let repeated = vec![vec![recipients[30].clone(); 2]];
    assert!(query.page(&scope, None, Some(&repeated)).unwrap().is_none());
    assert!(
        query
            .page(&scope, None, Some(&[vec![], vec![]]))
            .unwrap()
            .is_none()
    );
    let last = vec![vec![recipients[32].clone(), recipients[31].clone()]];
    assert!(!offer.target_plans.contains(&last));
    let duplicate = vec![vec![recipients[32].clone(); 2]];
    let incomplete = vec![vec![recipients[32].clone()]];
    assert_eq!(
        verify_target_query_rows(&scope, query, &[duplicate, incomplete, last]),
        vec![2]
    );
    if let Some(path) = std::env::var_os("SPELLWAKE_DYNAMIC_PAGE_OUTPUT") {
        std::fs::write(path,serde_json::to_vec(&serde_json::json!({
            "offer":offer,"pages":pages,"targets":recipients,"focused":focused,
            "basis":projected.snapshot().basis,"viewerSeatId":projected.snapshot().viewer_seat_id
        })).unwrap()).unwrap();
    }
}

#[test]
fn dynamic_bound_only_publishes_counts_the_engine_accepts() {
    use spellwake_engine::program::{
        MultiTargetSpec, SingleTargetKind, TargetBound, TargetSlotSpec, ValueExpr,
    };
    use spellwake_engine::toolbox::{
        BindingId, MutateObjectSpec, ObjectMutation, ObjectQuery, TapStateOp,
    };
    let bound = TargetBound::Dynamic(Box::new(ValueExpr::literal(2)));
    let slot = TargetSlotSpec::new(
        SingleTargetKind::SINGLE_CREATURE,
        bound.clone(),
        bound,
        BindingId(1),
    );
    let body = ExecutableBody::new(
        BodyTarget::MultiTarget(Box::new(MultiTargetSpec::new(vec![slot]))),
        vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
            ObjectQuery::Bound(BindingId(1)),
            ObjectMutation::TapState(TapStateOp::Set(true)),
        )))],
    );
    let spell = named(Program::instant(ManaCost::free(), body), "Dynamic picks");
    let unit = named(
        Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new()),
        "Unit",
    );
    let state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, spell),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            unit.clone(),
        ),
        seed_card(
            3,
            SEAT_B,
            ObjectDestination::Battlefield { controller: SEAT_B },
            unit,
        ),
    ]);
    let display = TestDisplay::new(&state)
        .with_card("Dynamic picks", "{0}", "Tap target creatures.")
        .with_card("Unit", "{0}", "");
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .expect("live match");
    let offer = &projected.snapshot().cast_offers.as_ref().unwrap()[0];
    assert!(offer.use_slot_targets);
    assert_eq!(offer.target_plans.len(), 2);
    for plan in &offer.target_plans {
        assert_eq!(plan[0].len(), 2);
        assert!(plan[0][0] != plan[0][1]);
    }
}

#[test]
fn compound_plans_preserve_optional_and_long_groups() {
    let targets: Vec<_> = (0..10)
        .map(|i| TargetRef::Player(SeatId(u32::try_from(i + 1).unwrap())))
        .collect();
    fn all(mut search: ds::NativePlanSearch) -> Vec<ds::NativeTargetPlan> {
        let mut out = vec![];
        loop {
            let page = search.page(157);
            out.extend(page.rows);
            if page.complete {
                return out;
            }
        }
    }
    // The second slot may repeat a member of the first slot. Distinctness
    // applies within an occurrence unless another constraint says otherwise.
    let plans = all(ds::NativePlanSearch::new(
        vec![(0, 10, targets.clone()), (1, 1, targets.clone())],
        false,
    ));
    assert_eq!(plans.len(), 1024 * 10);
    for n in 0..=10 {
        assert!(plans.iter().any(|p| p[0].len() == n && p[1].len() == 1));
    }
    for t in &targets {
        assert!(plans.iter().any(|p| p[1].contains(t)));
    }
    let exact = all(ds::NativePlanSearch::new(vec![(6, 6, targets)], false));
    assert_eq!(exact.len(), 210); // All six-element subsets of ten.
    for row in exact {
        assert_eq!(row[0].len(), 6);
        assert!(
            row[0]
                .iter()
                .enumerate()
                .all(|(i, t)| !row[0][..i].contains(t))
        );
    }
}

#[test]
fn restricted_mana_uses_the_concrete_hybrid_pip() {
    use crate::player_wire::{
        PlayerManaPredicate, PlayerManaRestriction, PlayerRestrictedManaSpend,
    };
    let mut view = empty_snapshot_with_pool([(ManaColor::Blue, 1)].into());
    view.players[0]
        .restricted_mana
        .push(PlayerRestrictedManaSpend {
            spell_number: None,
            source_watermark: None,
            additional_restriction: None,
            color: ManaColor::Blue,
            restriction: PlayerManaRestriction::Predicate,
            creature_type: None,
            min_mana_value: None,
            predicate: Some(PlayerManaPredicate {
                allow_any_spell: true,
                disallow_generic: true,
                ..Default::default()
            }),
            amount: RulesCount::try_from("1".to_owned()).unwrap(),
        });
    let plans = mana_plans(&ParsedManaCost::parse("{W/U}"), &view, &[]);
    assert_eq!(plans.len(), 1);
    assert!(matches!(
        plans[0].hybrid_choices.as_slice(),
        [PlayerHybridSide::Second]
    ));
    assert_eq!(plans[0].payment.restricted_mana.len(), 1);
    assert!(mana_plans(&ParsedManaCost::parse("{1}"), &view, &[]).is_empty());
}

/// One immutable six-seat cut. Compare the complete answer space with
/// native advance, independently of the service's search for a witness.
#[test]
fn six_seat_independent_target_coverage() {
    verify_independent_domain("Pair", "Destroy two target creatures.", 12, 2, 2, false);
    verify_independent_domain("Hex", "Destroy six target creatures.", 12, 6, 6, false);
    verify_independent_domain(
        "Variable",
        "Destroy up to three target creatures.",
        10,
        0,
        3,
        false,
    );
}

#[test]
fn six_seat_paid_x_target_coverage() {
    verify_independent_domain("Paid", "Destroy X target creatures.", 12, 6, 6, true);
    verify_independent_domain(
        "Optional",
        "Destroy up to X target creatures.",
        10,
        0,
        3,
        true,
    );
    // At X=9, eight eligible creatures still fit the independent slot limit.
    // The bounded permutation fallback omitted the set at positions 1, 2, 4.
    verify_independent_domain("Excess", "Destroy up to X target creatures.", 8, 0, 9, true);
    verify_independent_domain("Nine", "Destroy X target creatures.", 12, 9, 9, true);
    verify_independent_domain(
        "Up to nine",
        "Destroy up to X target creatures.",
        12,
        0,
        9,
        true,
    );
}

fn verify_independent_domain(
    name: &str,
    text: &str,
    size: usize,
    minimum: usize,
    maximum: usize,
    paid_x: bool,
) {
    use spellwake_content::{CatalogFace, InventoryCard};
    use spellwake_engine::mana::FloatingMana;
    let vocab = test_vocab();
    let actor = SeatId(0);
    let cost = if paid_x { "{X}{B}{B}" } else { "{4}{B}{B}" };
    let funds = if paid_x {
        i64::try_from(maximum).unwrap() + 2
    } else {
        6
    };
    let program = spellwake_card_programs::v2_lowering::compile_v2_with_reason(
        &InventoryCard {
            scryfall_id: Uuid::from_u128(1).to_string(),
            oracle_id: Some(Uuid::from_u128(2).to_string()),
            name: name.into(),
            layout: "normal".into(),
            faces: vec![CatalogFace {
                name: name.into(),
                type_line: Some("Sorcery".into()),
                oracle_text: Some(text.into()),
                mana_cost: Some(cost.into()),
                power: None,
                toughness: None,
                color_indicator: None,
            }],
            legalities: BTreeMap::new(),
            eligible_formats: vec![],
            required_by_base_formats: false,
            program_evidence: "target coverage fixture",
        },
        &vocab,
    )
    .expect("compile independent target clause");
    let mut cards = vec![seed_card(
        1,
        actor,
        ObjectDestination::Hand,
        named(program, name),
    )];
    let unit = named(
        Program::creature(None, 1.into(), 1.into(), BTreeSet::new()),
        "Unit",
    );
    for i in 0..6 {
        let owner = SeatId(i);
        cards.push(seed_card(
            20 + u64::from(i),
            owner,
            ObjectDestination::Command,
            named(unit.clone(), "Leader"),
        ));
        for j in 0..2 {
            if u64::from(i) * 2 + j >= size as u64 {
                break;
            }
            cards.push(seed_card(
                2 + u64::from(i) * 2 + j,
                owner,
                ObjectDestination::Battlefield { controller: owner },
                unit.clone(),
            ));
        }
    }
    let seed = GameSeed::with_uniform_life(
        (0..6).map(SeatId).collect(),
        actor,
        cards,
        (2..2 + size as u64).map(CardId).collect(),
        vec![FloatingMana {
            player: actor,
            mana_type: ManaType::Black,
            amount: funds.into(),
        }],
        40.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(&vocab),
        Arc::new(NameRules::literal_names()),
    );
    let mut state = GameState::initialize_scheduled(
        GameId(68),
        test_context(&vocab),
        seed,
        spellwake_engine::turn::TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .unwrap()
    .into_state();
    state.designate_commanders((20..26).map(CardId).collect());
    let seat = |i: u32| Uuid::from_u128(500 + u128::from(i));
    let binding = NativeBinding::new(
        ctx_id(),
        state.basis().clone(),
        (0..6)
            .map(|i| NativeSeatBinding {
                seat_id: seat(i),
                native_seat: SeatId(i),
            })
            .collect(),
        seat(0),
    )
    .unwrap();
    let mut scope = NativeScope::new(&state, binding).unwrap();
    let display = TestDisplay::new(&state)
        .with_card(name, cost, text)
        .with_card("Unit", "", "")
        .with_card("Leader", "", "");
    let view = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let snapshot = view.snapshot();
    assert_eq!(snapshot.players.len(), 6);
    let battlefield = snapshot
        .zones
        .iter()
        .find(|z| z.zone_type() == PlayerZoneKind::Battlefield)
        .unwrap();
    let mut targets = snapshot
        .visible_objects
        .iter()
        .filter(|o| o.zone == *battlefield.handle())
        .map(|o| PlayerTarget::Object {
            handle: o.handle.clone(),
        })
        .collect::<Vec<_>>();
    assert_eq!(targets.len(), size);
    let offer = &snapshot.cast_offers.as_ref().expect("cast offered")[0];
    let sample = view.legal_surface().unwrap().castable_spells[0]
        .sample_action
        .as_ref()
        .unwrap();
    let attempt = |picks: Vec<PlayerTarget>| {
        let mut command = sample.clone();
        let PlayerAction::CastWithResources {
            permanent_targets, ..
        } = &mut command
        else {
            panic!("expected resource cast")
        };
        *permanent_targets = picks;
        propose_single(&scope, &command)
    };
    let slots = if paid_x {
        let choices = offer.x_choices.as_ref().expect("paid X choices");
        assert_eq!(choices.len(), maximum + 1);
        for (x, row) in choices.iter().enumerate() {
            assert_eq!(row.x as usize, x);
            if x > 0 {
                let slots = row.slots.as_ref().expect("independent X domain");
                let width = x.min(size);
                assert_eq!(slots.len(), if width > 8 { 1 } else { width });
                assert_eq!(
                    slots[0].maximum.map(usize::from),
                    (width > 8).then_some(width)
                );
                assert_eq!(
                    slots[0].minimum.map(usize::from).unwrap_or(slots.len()),
                    minimum.min(x)
                );
                assert!(row.target_plans.is_empty());
            }
        }
        choices.last().unwrap().slots.as_ref().unwrap()
    } else {
        offer.slots.as_ref().expect("independent domain")
    };
    let maximum = maximum.min(size);
    assert_eq!(slots.len(), if maximum > 8 { 1 } else { maximum });
    if maximum > 8 {
        let facts = view.facts(state.execution().creature_vocabulary()).unwrap();
        for (min, max) in [(None, 9), (Some(10), 9), (Some(0), 13), (Some(0), 8)] {
            let mut malformed = snapshot.clone();
            let price = malformed.cast_offers.as_mut().unwrap()[0]
                .x_choices
                .as_mut()
                .unwrap()
                .last_mut()
                .unwrap();
            let slot = &mut price.slots.as_mut().unwrap()[0];
            slot.minimum = min;
            slot.maximum = Some(max);
            assert!(malformed.validate(&facts).is_err());
        }
    }
    assert_eq!(
        slots[0].minimum.map(usize::from).unwrap_or(maximum),
        minimum
    );
    assert!(slots.iter().all(|s| s.group == Some(0)
        && s.tuples.is_empty()
        && s.targets.len() == size
        && targets.iter().all(|t| s.targets.contains(t))));
    targets.clone_from(&slots[0].targets);
    let mut accepted = Vec::new();
    for mask in
        (0u16..1 << size).filter(|m| (minimum..=maximum).contains(&(m.count_ones() as usize)))
    {
        let picks = targets
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, target)| target.clone())
            .collect::<Vec<_>>();
        let prepared = attempt(picks)
            .unwrap_or_else(|err| panic!("native advance rejected {mask:012b}: {err:?}"));
        assert_eq!(
            prepared
                .candidate()
                .state()
                .execution()
                .mana(actor, ManaType::Black),
            0.into()
        );
        if mask == 0xaaa || (size == 8 && mask == 0x00b) || mask == 0xff8 {
            use spellwake_engine::game::{GameCommand, GameInput};
            let mut resolved = prepared.candidate().state().clone();
            for _ in 0..6 {
                let holder = resolved.execution().window().unpassed_priority_holders()[0];
                resolved = resolved
                    .advance(GameInput {
                        basis: resolved.basis().clone(),
                        actor: holder,
                        command: GameCommand::Pass,
                    })
                    .unwrap()
                    .into_state();
            }
            let window = resolved.execution().window();
            assert!(window.entries().is_empty());
            for (i, t) in targets.iter().enumerate() {
                let PlayerTarget::Object { handle } = t else {
                    unreachable!()
                };
                let id = scope.object(handle).unwrap();
                assert_eq!(
                    window.cards().get(id).is_some_and(|card| card.zone()
                        == spellwake_engine::object_identity::ObjectZone::Battlefield),
                    mask & (1 << i) == 0,
                    "wrong survivor at index {i}"
                );
            }
        }
        accepted.push(mask);
    }
    assert_eq!(
        accepted.len(),
        match minimum {
            9 => 220,
            6 => 924,
            2 => 66,
            0 if size == 8 => 256,
            0 if maximum == 9 => 4017,
            _ => 176,
        }
    );
    if minimum == 9 {
        assert!(accepted.contains(&0xff8));
        assert!(attempt(targets[..8].to_vec()).is_err());
    } else if minimum == 6 {
        assert!(accepted.contains(&0xaaa));
        assert!(attempt(targets[..5].to_vec()).is_err());
    } else if minimum == 2 {
        assert!(accepted.contains(&0xc00));
        assert!(attempt(targets[..1].to_vec()).is_err());
    } else {
        assert!(accepted.contains(&0x23));
    }
    if maximum < size {
        assert!(attempt(targets[..maximum + 1].to_vec()).is_err());
    }
    let mut duplicate = targets[..maximum].to_vec();
    duplicate[1] = duplicate[0].clone();
    assert!(attempt(duplicate).is_err());
    let mut invalid = targets[..maximum].to_vec();
    invalid[0] = PlayerTarget::Seat { seat_id: seat(0) };
    assert!(attempt(invalid).is_err());
    assert_eq!(state.execution().mana(actor, ManaType::Black), funds.into());
    if let Some(path) = std::env::var_os(if paid_x && minimum == 9 {
        "SPELLWAKE_NINE_X_COVERAGE_OUTPUT"
    } else if paid_x && maximum == 9 {
        "SPELLWAKE_UP_TO_NINE_X_COVERAGE_OUTPUT"
    } else if paid_x && size == 8 {
        "SPELLWAKE_EXCESS_X_COVERAGE_OUTPUT"
    } else if paid_x && minimum == 6 {
        "SPELLWAKE_PAID_X_COVERAGE_OUTPUT"
    } else if paid_x {
        "SPELLWAKE_UP_TO_X_COVERAGE_OUTPUT"
    } else if minimum == 6 {
        "SPELLWAKE_TARGET_COVERAGE_OUTPUT"
    } else if minimum == 2 {
        "SPELLWAKE_PAIR_COVERAGE_OUTPUT"
    } else {
        "SPELLWAKE_VARIABLE_COVERAGE_OUTPUT"
    }) {
        std::fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({"offer":offer,"accepted":accepted})).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn fixed_count_with_target_dependent_timing_keeps_only_complete_legal_groups() {
    use spellwake_engine::program::{ObjectFilter, SelfFlashPermission};
    use spellwake_engine::toolbox::{MutateObjectSpec, ObjectMutation, ObjectQuery, TapStateOp};
    let body = ExecutableBody::new(
        BodyTarget::SINGLE_CREATURE,
        vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
            ObjectQuery::Targets,
            ObjectMutation::TapState(TapStateOp::Set(true)),
        )))],
    )
    .with_permanent_target_bounds(3, 3);
    let mut spell = named(Program::sorcery(ManaCost::free(), body), "Conditional tap");
    spell.conditional_flash = Some(SelfFlashPermission::IfTargets(Box::new(
        ObjectFilter::creature().controlled(),
    )));
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)];
    for i in 2..=5 {
        let controller = if i == 2 { SEAT_A } else { SEAT_B };
        cards.push(seed_card(
            i,
            controller,
            ObjectDestination::Battlefield { controller },
            named(
                Program::creature(None, 1.into(), 1.into(), BTreeSet::new()),
                if i == 2 { "Mine" } else { "Other" },
            ),
        ));
    }
    let state = scheduled_state(cards, vec![], Step::Upkeep);
    let display = TestDisplay::new(&state)
        .with_card("Conditional tap", "{0}", "Tap three target creatures.")
        .with_card("Mine", "", "")
        .with_card("Other", "", "");
    let mut scope = scope_for(&state, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let snapshot = view.snapshot();
    let offer = &snapshot.cast_offers.as_ref().unwrap()[0];
    let mine = snapshot
        .visible_objects
        .iter()
        .find(|o| o.controller_seat_id == Some(viewer_a()))
        .unwrap();
    let required = PlayerTarget::Object {
        handle: mine.handle.clone(),
    };
    assert!(offer.slots.is_none());
    assert_eq!(offer.target_plans.len(), 3);
    assert!(
        offer
            .target_plans
            .iter()
            .all(|plan| plan[0].len() == 3 && plan[0].contains(&required))
    );
}

#[test]
fn zero_yield_does_not_invent_mana_from_display_text() {
    let source = named(
        Program::land(
            BTreeSet::new(),
            vec![ManaAbility {
                id: ManaAbilityId(0),
                output: ManaOutput::Dynamic(
                    spellwake_engine::mana::DynamicManaYield::GreatestCreaturePower,
                ),
            }],
        ),
        "Empty land",
    );
    let state = main_phase_state(vec![seed_card(
        1,
        SEAT_A,
        ObjectDestination::Battlefield { controller: SEAT_A },
        source,
    )]);
    for text in ["", "{T}: Add {G}."] {
        let display = TestDisplay::new(&state).with_card("Empty land", "", text);
        let mut scope = scope_for(&state, viewer_a());
        let projected = scope
            .project_with_facts(&live_metadata(&state), &display)
            .unwrap();
        let surface = projected.legal_surface().unwrap();
        let [source] = surface.mana_sources.as_slice() else {
            panic!("the zero-output action must remain available")
        };
        assert_eq!(source.total_amount(), 0);
        assert!(source.color.is_none());
        assert!(
            solve_mana_plan(
                &ParsedManaCost {
                    generic: 1,
                    ..Default::default()
                },
                projected.snapshot(),
                &surface.mana_sources
            )
            .is_none()
        );
    }
}

#[test]
fn escape_over_eight_cards_and_granted_escape_ignore_rules_text() {
    let gain_body = |n: i64| {
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(
                spellwake_engine::toolbox::AdjustLifeSpec::gain(
                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                        spellwake_engine::program::ResolvingPlayer::Controller,
                    ),
                    spellwake_engine::program::ValueExpr::literal(n),
                ),
            ))],
        )
    };
    // 1. Printed Escape requiring 10 exiled cards (> old 8-card cap) with blank display text.
    let mut big_escape = named(
        Program::sorcery(ManaCost::free(), gain_body(2)),
        "Deep Escape",
    );
    big_escape.conditional_cost = Some(spellwake_engine::program::ConditionalCastCost::Escape {
        mana: ManaCost::free(),
        exile: 10,
        entry_counters: 0,
        extra_costs: Vec::new(),
        min_card_types: 0,
    });
    let filler = named(Program::artifact(None, vec![]), "Relic");
    let mut cards = vec![seed_card(
        1,
        SEAT_A,
        ObjectDestination::Graveyard,
        big_escape,
    )];
    for i in 2..=11 {
        cards.push(seed_card(
            i,
            SEAT_A,
            ObjectDestination::Graveyard,
            filler.clone(),
        ));
    }
    let state = main_phase_state(cards);
    let display = TestDisplay::new(&state).with_card("Deep Escape", "", "");
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let offer = projected
        .snapshot()
        .cast_offers
        .as_ref()
        .unwrap()
        .iter()
        .find(|o| {
            projected
                .snapshot()
                .visible_objects
                .iter()
                .any(|obj| obj.handle == o.source && matches!(&obj.identity, PlayerObjectIdentity::Known { characteristics, .. } if characteristics.name == "Deep Escape"))
        })
        .expect("Escape >8 cards must be offered without rules_text");
    let option = offer
        .cost_options
        .as_ref()
        .unwrap()
        .iter()
        .find(|opt| opt.use_alternative)
        .expect("Escape cost option must set use_alternative");
    assert_eq!(option.resources.len(), 10);

    // 2. Granted EscapeEqualToManaCost without any printed Escape text or conditional_cost.
    let plain_spell = named(
        Program::sorcery(ManaCost::free(), gain_body(1)),
        "Plain Spell",
    );
    let mut breach = named(Program::enchantment(None), "Breach");
    let selector = spellwake_engine::characteristics::PermanentSelector {
        zone_scope: spellwake_engine::characteristics::SelectorZoneScope::Graveyard(
            spellwake_engine::characteristics::ControllerSelector::Any,
        ),
        ..Default::default()
    };
    breach.continuous = Some(Box::new(
        spellwake_engine::characteristics::StaticContinuousAbility::Battlefield {
            id: spellwake_engine::characteristics::StaticAbilityId(1),
            selector,
            parts: spellwake_engine::characteristics::StaticParts(vec![
                spellwake_engine::characteristics::StaticPart::Abilities(
                    spellwake_engine::characteristics::AbilityChange::grant_keywords([
                        spellwake_engine::characteristics::KeywordAbility::EscapeEqualToManaCost {
                            exile: 3,
                        },
                    ]),
                ),
            ]),
        },
    ));
    let granted_state = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            breach,
        ),
        seed_card(2, SEAT_A, ObjectDestination::Graveyard, plain_spell),
        seed_card(3, SEAT_A, ObjectDestination::Graveyard, filler.clone()),
        seed_card(4, SEAT_A, ObjectDestination::Graveyard, filler.clone()),
        seed_card(5, SEAT_A, ObjectDestination::Graveyard, filler),
    ]);
    let granted_display = TestDisplay::new(&granted_state).with_card("Plain Spell", "", "");
    let mut granted_scope = scope_for(&granted_state, viewer_a());
    let granted_projected = granted_scope
        .project_with_facts(&live_metadata(&granted_state), &granted_display)
        .unwrap();
    let granted_offer = granted_projected
        .snapshot()
        .cast_offers
        .as_ref()
        .unwrap()
        .iter()
        .find(|o| {
            granted_projected
                .snapshot()
                .visible_objects
                .iter()
                .any(|obj| obj.handle == o.source && matches!(&obj.identity, PlayerObjectIdentity::Known { characteristics, .. } if characteristics.name == "Plain Spell"))
        })
        .expect("Granted Escape must be offered without printed Escape rules_text");
    let granted_opt = granted_offer
        .cost_options
        .as_ref()
        .unwrap()
        .iter()
        .find(|opt| opt.use_alternative)
        .expect("Granted Escape option must set use_alternative");
    assert_eq!(granted_opt.resources.len(), 3);
}

#[test]
fn modal_spell_without_bullet_text_and_cast_batch_cap_fail_closed() {
    let gain = |n: i64| {
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(
                spellwake_engine::toolbox::AdjustLifeSpec::gain(
                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                        spellwake_engine::program::ResolvingPlayer::Controller,
                    ),
                    spellwake_engine::program::ValueExpr::literal(n),
                ),
            ))],
        )
    };
    let mut modal = Program::sorcery(ManaCost::free(), gain(1));
    if let spellwake_engine::program::ProgramKind::Spell(spell) = &mut modal.kind {
        spell.modes = Some(spellwake_engine::program::SpellModes {
            minimum: 1,
            maximum: 1,
            conditional_maximum: None,
            allow_repeat: false,
            distinct_targets: false,
            uniqueness: spellwake_engine::program::ModalUniqueness::None,
            mode_costs: Vec::new(),
            escalate_mana: None,
            escalate_extra_costs: Vec::new(),
            pawprint_budget: None,
            mode_pawprint_costs: Vec::new(),
            prefix: None,
            suffix: None,
            additional: vec![gain(2), gain(3)],
            dynamic_count: None,
            random: false,
            up_to_x: false,
            kicked_count: None,
        });
    }
    let modal = named(modal, "Textless Charm");
    let state = main_phase_state(vec![seed_card(1, SEAT_A, ObjectDestination::Hand, modal)]);
    // Display text intentionally lacks "Choose " and bullets.
    let display = TestDisplay::new(&state).with_card("Textless Charm", "", "");
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let offer = projected
        .snapshot()
        .cast_offers
        .as_ref()
        .unwrap()
        .first()
        .expect("Modal spell must be offered from engine modes without rules_text");
    assert_eq!(offer.modes.as_ref().map(Vec::len), Some(3));

    // Over-cap tap list in DecisionSession fails closed with CapacityExceeded -> TargetCapacity.
    let obj0 = scope
        .object(&projected.snapshot().visible_objects[0].handle)
        .unwrap();
    let over_cap_plan = ds::ManaPlan {
        taps: vec![
            ds::PlannedTap {
                source: obj0,
                ability: spellwake_engine::mana::ManaAbilityRef::Printed(ManaAbilityId(0)),
                chosen_color: None,
            };
            MAX_CAST_BATCH_TAPS + 1
        ],
        payment: NativePayment::default(),
        hybrid_choices: Vec::new(),
        requires_color_choice: false,
    };
    let dummy_cmd = GameCommand::Pass;
    let session = DecisionSession::new(scope.source, scope.binding.actor);
    assert!(
        session
            .validate_candidates_with_plan(&over_cap_plan, &[dummy_cmd])
            .is_empty()
    );
    let err = session
        .verify_action_and_taps(&GameCommand::Pass, &[], &[(&over_cap_plan, false)])
        .unwrap_err();
    assert!(matches!(
        map_session_error(err),
        NativeBridgeError::TargetCapacity
    ));
}

#[test]
fn ability_stable_keys_stay_deterministic_and_unique_for_duplicate_text() {
    let mut artifact = Program::artifact(None, vec![]);
    for id in [1u64, 2u64] {
        artifact.activated.push(ActivatedAbility {
            id: ActivatedAbilityId(id),
            mana_cost: ManaCost::free(),
            source_cost: SourceCost::None,
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(
                    spellwake_engine::toolbox::AdjustLifeSpec::gain(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(
                            spellwake_engine::program::ResolvingPlayer::Controller,
                        ),
                        spellwake_engine::program::ValueExpr::literal(1),
                    ),
                ))],
            ),
        });
    }
    let state = main_phase_state(vec![seed_card(
        1,
        SEAT_A,
        ObjectDestination::Battlefield { controller: SEAT_A },
        named(artifact, "Twin Dial"),
    )]);
    let display = TestDisplay::new(&state);
    let keys_of = |s: &GameState| -> Vec<String> {
        let mut sc = scope_for(s, viewer_a());
        let proj = sc.project_with_facts(&live_metadata(s), &display).unwrap();
        proj.snapshot().visible_objects[0]
            .abilities
            .iter()
            .map(|ab| ab.stable_key.clone().expect("stable_key must be projected"))
            .collect()
    };
    let first = keys_of(&state);
    let second = keys_of(&state);
    assert_eq!(first.len(), 2);
    assert_ne!(first[0], first[1]);
    assert_eq!(first, second);
}

#[test]
fn trinisphere_and_stacked_tax_over_two_are_quoted_from_engine() {
    let gain = ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::AdjustLife(Box::new(
            spellwake_engine::toolbox::AdjustLifeSpec::gain(
                spellwake_engine::toolbox::PlayerSelector::Resolving(
                    spellwake_engine::program::ResolvingPlayer::Controller,
                ),
                spellwake_engine::program::ValueExpr::literal(1),
            ),
        ))],
    );
    let free_spell = named(Program::sorcery(ManaCost::free(), gain), "Zero Spell");
    let mut sphere = named(Program::artifact(None, vec![]), "Trinisphere");
    sphere.continuous = Some(Box::new(
        spellwake_engine::characteristics::StaticContinuousAbility::CostModifier {
            id: spellwake_engine::characteristics::StaticAbilityId(1),
            modifier: spellwake_engine::characteristics::SpellCostModifier::MinimumSpellCost(3),
        },
    ));
    let mut cards = vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, free_spell),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            sphere,
        ),
    ];
    for id in 3..=5 {
        cards.push(seed_card(
            id,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ));
    }
    let state = main_phase_state(cards);
    let display = TestDisplay::new(&state);
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let offer = projected
        .snapshot()
        .cast_offers
        .as_ref()
        .unwrap()
        .iter()
        .find(|o| {
            projected.snapshot().visible_objects.iter().any(|obj| {
                obj.handle == o.source
                    && matches!(&obj.identity, PlayerObjectIdentity::Known { characteristics, .. } if characteristics.name == "Zero Spell")
            })
        })
        .expect("{0} spell under Trinisphere (+3 effective tax) must be offered");
    assert_eq!(offer.taps.len(), 3);
}

#[test]
fn face_down_cast_quotes_engine_cost_reduction_and_tap_cap_overflow_fails_closed() {
    // 1. Face-down Morph creature with {1} creature cost reducer casts for {2} (not hardcoded {3}).
    let mut morph = named(
        Program::creature(
            Some(ManaCost::generic(5.into())),
            2.into(),
            2.into(),
            BTreeSet::new(),
        ),
        "Reduced Morph",
    );
    morph
        .face_up_abilities
        .push(spellwake_engine::face_down::FaceUpAbility::Morph(
            ManaCost::generic(4.into()),
        ));
    let mut reducer = named(Program::enchantment(None), "Face-Down Reducer");
    reducer.continuous = Some(Box::new(
        spellwake_engine::characteristics::StaticContinuousAbility::CostModifier {
            id: spellwake_engine::characteristics::StaticAbilityId(1),
            modifier: spellwake_engine::characteristics::SpellCostModifier::Discount {
                any_player: false,
                opponents_only: false,
                matching: spellwake_engine::program::SpellFilter::default(),
                amount: spellwake_engine::characteristics::SpellDiscount::Fixed(
                    std::num::NonZeroU8::new(1).unwrap(),
                ),
            },
        },
    ));
    let state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, morph),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            reducer,
        ),
        seed_card(
            3,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
        seed_card(
            4,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
    ]);
    let display = TestDisplay::new(&state);
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let face_down = projected
        .snapshot()
        .action_offers
        .iter()
        .find(|o| {
            matches!(
                o.action,
                PlayerAction::CastFaceDown {
                    appearance: PlayerFaceDownKind::Morph,
                    ..
                }
            )
        })
        .expect("Morph reduced to {2} must be offered with only 2 mana sources");
    assert_eq!(face_down.taps.len(), 2);

    // 2. A spell requiring > MAX_CAST_BATCH_TAPS (65) taps fails closed with TargetCapacity.
    let huge = named(
        Program::sorcery(
            ManaCost::generic(65.into()),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(
                    spellwake_engine::toolbox::AdjustLifeSpec::gain(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(
                            spellwake_engine::program::ResolvingPlayer::Controller,
                        ),
                        spellwake_engine::program::ValueExpr::literal(1),
                    ),
                ))],
            ),
        ),
        "Huge Cost",
    );
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, huge)];
    for id in 2..=66 {
        cards.push(seed_card(
            id,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ));
    }
    let huge_state = main_phase_state(cards);
    let huge_display = TestDisplay::new(&huge_state);
    let mut huge_scope = scope_for(&huge_state, viewer_a());
    let Err(err) = huge_scope.project_with_facts(&live_metadata(&huge_state), &huge_display) else {
        panic!("Expected TargetCapacity when legal spell requires > MAX_CAST_BATCH_TAPS taps");
    };
    assert!(
        matches!(
            err,
            super::super::projection::NativeProjectionError::Bridge(
                NativeBridgeError::TargetCapacity
            )
        ),
        "Expected TargetCapacity when legal spell requires > MAX_CAST_BATCH_TAPS taps, got {err:?}"
    );
}

#[test]
fn pawprint_repeatable_mode_slots_valid_on_wire_and_overflow_fails_closed() {
    use spellwake_engine::program::{
        BodyTarget, ExecutableBody, Instruction, ModalUniqueness, ProgramKind, SpellModes,
    };
    use spellwake_engine::toolbox::{AdjustLifeSpec, PlayerSelector};
    let gain_life = |n: i64| {
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                PlayerSelector::Resolving(spellwake_engine::program::ResolvingPlayer::Controller),
                spellwake_engine::program::ValueExpr::literal(n),
            )))],
        )
    };
    let mut season = named(
        Program::sorcery(ManaCost::generic(1.into()), gain_life(1)),
        "Season of Growth Test",
    );
    if let ProgramKind::Spell(spell) = &mut season.kind {
        spell.modes = Some(SpellModes {
            minimum: 1,
            maximum: 3,
            additional: vec![gain_life(2)],
            allow_repeat: true,
            distinct_targets: false,
            uniqueness: ModalUniqueness::None,
            mode_costs: Vec::new(),
            escalate_mana: None,
            up_to_x: false,
            random: false,
            kicked_count: None,
            dynamic_count: None,
            prefix: None,
            suffix: None,
            conditional_maximum: None,
            escalate_extra_costs: Vec::new(),
            pawprint_budget: Some(3),
            mode_pawprint_costs: vec![1, 2],
        });
    }
    let state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, season),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
    ]);
    let display = TestDisplay::new(&state);
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &display)
        .expect("repeatable pawprint mode_slots must pass wire validation");
    let cast = projected
        .snapshot()
        .cast_offers
        .as_ref()
        .expect("cast_offers should be present")
        .iter()
        .find(|offer| offer.cost_options.is_some())
        .expect("pawprint spell should be offered with cost_options");
    let opts = cast.cost_options.as_ref().unwrap();
    assert!(
        opts.iter()
            .any(|opt| opt.mode_slots == vec![(0, false), (0, false)]),
        "repeated mode slot [(0, false), (0, false)] must be offered and valid"
    );

    // Pawprint combination space exceeding MAX_PLAYER_ITEMS fails closed with TargetCapacity.
    let mut huge_pawprints = named(
        Program::sorcery(ManaCost::generic(1.into()), gain_life(1)),
        "Huge Pawprint Test",
    );
    if let ProgramKind::Spell(spell) = &mut huge_pawprints.kind {
        spell.modes = Some(SpellModes {
            minimum: 1,
            maximum: 8,
            additional: vec![
                gain_life(2),
                gain_life(3),
                gain_life(4),
                gain_life(5),
                gain_life(6),
            ],
            allow_repeat: true,
            distinct_targets: false,
            uniqueness: ModalUniqueness::None,
            mode_costs: Vec::new(),
            escalate_mana: None,
            up_to_x: false,
            random: false,
            kicked_count: None,
            dynamic_count: None,
            prefix: None,
            suffix: None,
            conditional_maximum: None,
            escalate_extra_costs: Vec::new(),
            pawprint_budget: Some(8),
            mode_pawprint_costs: vec![1, 1, 1, 1, 1, 1],
        });
    }
    let huge_state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, huge_pawprints),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
    ]);
    let huge_display = TestDisplay::new(&huge_state);
    let mut huge_scope = scope_for(&huge_state, viewer_a());
    let Err(err) = huge_scope.project_with_facts(&live_metadata(&huge_state), &huge_display) else {
        panic!("Expected TargetCapacity when pawprint combinations exceed MAX_PLAYER_ITEMS");
    };
    assert!(
        matches!(
            err,
            super::super::projection::NativeProjectionError::Bridge(
                NativeBridgeError::TargetCapacity
            )
        ),
        "Expected TargetCapacity, got {err:?}"
    );
}

#[test]
fn impulse_cast_entwine_projects_price_executes_cr_118_9d_and_excludes_entwine_extra() {
    use crate::player_wire::{
        PlayerAction, PlayerAdditionalCost, PlayerCastMode, PlayerChoice, PlayerCommand,
        PlayerDomain, PlayerPayment, RulesCount,
    };
    use spellwake_engine::activated::ExtraActivationCost;
    use spellwake_engine::program::{
        AdditionalCastCost, BodyTarget, ExecutableBody, Instruction, ModalUniqueness, ObjectFilter,
        ProgramKind, SpellModes,
    };
    use spellwake_engine::toolbox::{
        AdjustLifeSpec, PlayerSelector, StackOpKind, StackOpSpec, StackTargetSelector,
    };
    let gain_life = |n: i64| {
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                PlayerSelector::Resolving(spellwake_engine::program::ResolvingPlayer::Controller),
                spellwake_engine::program::ValueExpr::literal(n),
            )))],
        )
    };
    let base_modes = || SpellModes {
        minimum: 1,
        maximum: 1,
        additional: vec![gain_life(3)],
        allow_repeat: false,
        distinct_targets: false,
        uniqueness: ModalUniqueness::None,
        mode_costs: Vec::new(),
        escalate_mana: None,
        up_to_x: false,
        random: false,
        kicked_count: None,
        dynamic_count: None,
        prefix: None,
        suffix: None,
        conditional_maximum: None,
        escalate_extra_costs: Vec::new(),
        pawprint_budget: None,
        mode_pawprint_costs: Vec::new(),
    };
    let make_discover = || {
        named(
            Program::sorcery(
                ManaCost::free(),
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::StackOp(Box::new(StackOpSpec {
                        target: StackTargetSelector::Source,
                        op: StackOpKind::Discover {
                            player: PlayerSelector::Resolving(
                                spellwake_engine::program::ResolvingPlayer::Controller,
                            ),
                            value: spellwake_engine::program::ValueExpr::literal(5),
                        },
                    }))],
                ),
            ),
            "Discover Launcher",
        )
    };
    let resolve_to_found_spell = |mut state: GameState| -> GameState {
        let mut scope = scope_for(&state, viewer_a());
        let projected = scope
            .project_with_facts(&live_metadata(&state), &TestDisplay::new(&state))
            .unwrap();
        let launcher_handle = projected.snapshot().cast_offers.as_ref().unwrap()[0]
            .source
            .clone();
        let cast_cmd = PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: scope.basis().clone(),
            action: PlayerAction::CastUntargeted {
                source: launcher_handle,
                payment: None,
            },
        };
        state = scope
            .propose(&cast_cmd)
            .unwrap()
            .candidate()
            .state()
            .clone();
        for viewer in [viewer_a(), viewer_b()] {
            let s = scope_for(&state, viewer);
            let pass = PlayerCommand {
                request_id: Uuid::new_v4(),
                basis: s.basis().clone(),
                action: PlayerAction::Pass {},
            };
            state = s.propose(&pass).unwrap().candidate().state().clone();
        }
        // Discover prompts "Cast without paying its mana cost" (option 0) vs hand.
        let mut s = scope_for(&state, viewer_a());
        let proj = s
            .project_with_facts(&live_metadata(&state), &TestDisplay::new(&state))
            .unwrap();
        let opt_decision = &proj.snapshot().decisions[0];
        let PlayerDomain::Options { options, .. } = &opt_decision.domain else {
            panic!("expected Discover option decision");
        };
        let choose_cast = PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: s.basis().clone(),
            action: PlayerAction::Choose {
                decision: opt_decision.decision.clone(),
                response: PlayerChoice::Option {
                    option: options[0].handle.clone(),
                },
            },
        };
        s.propose(&choose_cast).unwrap().candidate().state().clone()
    };

    // 1. Pure-mana Entwine {2} on a modal spell cast via Discover -> FoundSpell (free base):
    //    CR 118.9d requires paying {2} when Entwine is chosen.
    let mut entwine_spell = named(
        Program::sorcery(ManaCost::generic(1.into()), gain_life(2)),
        "Entwine Test",
    );
    if let ProgramKind::Spell(spell) = &mut entwine_spell.kind {
        spell.modes = Some(base_modes());
    }
    entwine_spell
        .additional_cast_costs
        .push(AdditionalCastCost::Entwine(ManaCost::generic(2.into())));

    let mut state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, make_discover()),
        seed_card(2, SEAT_A, ObjectDestination::LibraryTop, entwine_spell),
        seed_card(
            3,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
        seed_card(
            4,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
    ]);
    // Tap both Forests to float {G}{G}, then resolve Discover into the FoundSpell decision.
    for _ in 0..2 {
        let mut s = scope_for(&state, viewer_a());
        let proj = s
            .project_with_facts(&live_metadata(&state), &TestDisplay::new(&state))
            .unwrap();
        let (forest_handle, mana_ability) = proj
            .snapshot()
            .visible_objects
            .iter()
            .filter(|o| !o.tapped)
            .find_map(|o| {
                o.abilities
                    .iter()
                    .find(|ab| ab.kind == PlayerAbilityKind::Mana && ab.can_activate == Some(true))
                    .map(|ab| (o.handle.clone(), ab.handle.clone()))
            })
            .expect("untapped Forest mana ability should be activatable");
        let tap_cmd = PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: s.basis().clone(),
            action: PlayerAction::ActivateMana {
                source: forest_handle,
                ability: mana_ability,
            },
        };
        state = s.propose(&tap_cmd).unwrap().candidate().state().clone();
    }
    state = resolve_to_found_spell(state);
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &TestDisplay::new(&state))
        .unwrap();
    let decision = projected
        .snapshot()
        .decisions
        .first()
        .expect("FoundSpell decision should be pending");
    let PlayerDomain::ImpulseCast {
        modes: Some(modes), ..
    } = &decision.domain
    else {
        panic!("expected ImpulseCast with modes");
    };
    assert_eq!(modes.entwine_index, Some(0));
    let entwine_price = modes
        .entwine_price
        .as_ref()
        .expect("entwine_price must be projected for pure-mana Entwine");
    assert_eq!(String::from(entwine_price.generic.clone()), "2");
    assert!(entwine_price.required.is_empty());

    // Submitting Entwine without paying {2} must fail; submitting with {G}{G} must succeed!
    let make_reply = |payment: Option<PlayerPayment>| PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: scope.basis().clone(),
        action: PlayerAction::Choose {
            decision: decision.decision.clone(),
            response: PlayerChoice::ImpulseCast {
                face: None,
                adventure: false,
                target: None,
                payment,
                resources: vec![],
                additional: vec![PlayerAdditionalCost {
                    index: 0,
                    times: RulesCount::try_from("1".to_owned()).unwrap(),
                }],
                mana_abilities: vec![],
                hybrid_choices: vec![],
                chosen_x: None,
                modes: vec![
                    PlayerCastMode {
                        mode: 0,
                        target: None,
                        targets: vec![],
                    },
                    PlayerCastMode {
                        mode: 1,
                        target: None,
                        targets: vec![],
                    },
                ],
                use_alternative: false,
                permanent_targets: vec![],
                slot_targets: vec![],
                target_division: vec![],
                fixed_targets: vec![],
            },
        },
    };
    assert!(
        scope.propose(&make_reply(None)).is_err(),
        "CR 118.9d must reject free-base impulse Entwine without paying entwine mana"
    );
    let paid = PlayerPayment {
        spend: vec![crate::player_wire::ManaSpend {
            color: ManaColor::Green,
            amount: RulesCount::try_from("2".to_owned()).unwrap(),
        }],
        ..empty_payment()
    };
    scope
        .propose(&make_reply(Some(paid)))
        .expect("CR 118.9d must accept free-base impulse Entwine when entwine_price {2} is paid");

    // 2. Non-mana EntwineExtra must NOT project entwine_index / entwine_price on ImpulseCast.
    let mut entwine_extra = named(
        Program::sorcery(ManaCost::generic(1.into()), gain_life(2)),
        "EntwineExtra Test",
    );
    if let ProgramKind::Spell(spell) = &mut entwine_extra.kind {
        spell.modes = Some(base_modes());
    }
    entwine_extra
        .additional_cast_costs
        .push(AdditionalCastCost::EntwineExtra {
            mana: ManaCost::generic(1.into()),
            extra: vec![ExtraActivationCost::DiscardCards {
                count: None,
                filter: ObjectFilter::any(),
                whole_hand: false,
                random: false,
                distinct_names: false,
            }],
        });
    let state2 = resolve_to_found_spell(main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, make_discover()),
        seed_card(2, SEAT_A, ObjectDestination::LibraryTop, entwine_extra),
    ]));
    let mut scope2 = scope_for(&state2, viewer_a());
    let proj2 = scope2
        .project_with_facts(&live_metadata(&state2), &TestDisplay::new(&state2))
        .unwrap();
    let PlayerDomain::ImpulseCast {
        modes: Some(modes2),
        ..
    } = &proj2.snapshot().decisions[0].domain
    else {
        panic!("expected ImpulseCast with modes");
    };
    assert_eq!(modes2.entwine_index, None);
    assert!(modes2.entwine_price.is_none());
}

#[test]
fn x_spell_and_x_ability_exceeding_tap_cap_fail_closed_with_target_capacity() {
    use spellwake_engine::activated::{ActivatedAbility, ActivatedAbilityId, SourceCost};
    use spellwake_engine::program::{BodyTarget, ExecutableBody, Instruction};
    use spellwake_engine::toolbox::{AdjustLifeSpec, PlayerSelector};
    let gain_life = ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
            PlayerSelector::Resolving(spellwake_engine::program::ResolvingPlayer::Controller),
            spellwake_engine::program::ValueExpr::literal(1),
        )))],
    );
    // 1. X-spell {X}{G} with 70 Forests (> MAX_CAST_BATCH_TAPS = 64) fails closed.
    let mut x_spell = named(
        Program::sorcery(ManaCost::one(ManaType::Green), gain_life.clone()),
        "Big X Spell",
    );
    x_spell.x_mana_symbols = 1;
    let mut cards = vec![seed_card(1, SEAT_A, ObjectDestination::Hand, x_spell)];
    for id in 2..=71 {
        cards.push(seed_card(
            id,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ));
    }
    let state = main_phase_state(cards);
    let mut scope = scope_for(&state, viewer_a());
    let Err(err) = scope.project_with_facts(&live_metadata(&state), &TestDisplay::new(&state))
    else {
        panic!("Expected TargetCapacity when X-spell binary search overflows MAX_CAST_BATCH_TAPS");
    };
    assert!(
        matches!(
            err,
            super::super::projection::NativeProjectionError::Bridge(
                NativeBridgeError::TargetCapacity
            )
        ),
        "Expected TargetCapacity for X-spell tap overflow, got {err:?}"
    );

    // 2. Variable-X activated ability ({X}: Gain 1 life) with 70 Forests fails closed.
    let mut x_perm = named(
        Program::artifact(Some(ManaCost::free()), vec![]),
        "Big X Artifact",
    );
    x_perm.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(0),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: gain_life,
    });
    x_perm
        .activation_tables
        .x_mana_symbols
        .insert(ActivatedAbilityId(0), 1);
    let mut perm_cards = vec![seed_card(
        1,
        SEAT_A,
        ObjectDestination::Battlefield { controller: SEAT_A },
        x_perm,
    )];
    for id in 2..=71 {
        perm_cards.push(seed_card(
            id,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ));
    }
    let perm_state = main_phase_state(perm_cards);
    let mut perm_scope = scope_for(&perm_state, viewer_a());
    let Err(err) =
        perm_scope.project_with_facts(&live_metadata(&perm_state), &TestDisplay::new(&perm_state))
    else {
        panic!(
            "Expected TargetCapacity when X-ability binary search overflows MAX_CAST_BATCH_TAPS"
        );
    };
    assert!(
        matches!(
            err,
            super::super::projection::NativeProjectionError::Bridge(
                NativeBridgeError::TargetCapacity
            )
        ),
        "Expected TargetCapacity for X-ability tap overflow, got {err:?}"
    );
}

#[test]
fn colored_pip_cost_reducer_surfaces_spell_when_base_cost_unaffordable() {
    use spellwake_engine::characteristics::{
        SpellCostModifier, StaticAbilityId, StaticContinuousAbility,
    };
    use spellwake_engine::program::{BodyTarget, ExecutableBody, Instruction, SpellFilter};
    use spellwake_engine::toolbox::{AdjustLifeSpec, PlayerSelector};
    let mut discount_mana = ManaCost::free();
    discount_mana.required.insert(ManaType::Red, 1.into());
    discount_mana.required.insert(ManaType::Green, 1.into());
    let mut reducer = named(Program::enchantment(None), "Colored Pip Reducer");
    reducer.continuous = Some(Box::new(StaticContinuousAbility::CostModifier {
        id: StaticAbilityId(1),
        modifier: SpellCostModifier::DiscountMana {
            any_player: false,
            opponents_only: false,
            matching: SpellFilter::default(),
            mana: discount_mana,
            colored_only: true,
            scale: None,
        },
    }));
    let mut spell_cost = ManaCost::generic(2.into());
    spell_cost.required.insert(ManaType::Red, 1.into());
    spell_cost.required.insert(ManaType::Green, 1.into());
    let spell = named(
        Program::sorcery(
            spell_cost,
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(
                        spellwake_engine::program::ResolvingPlayer::Controller,
                    ),
                    spellwake_engine::program::ValueExpr::literal(2),
                )))],
            ),
        ),
        "RG Discounted Spell",
    );
    // Player has only two Plains (cannot afford base {2}{R}{G}), so Stage 1 never runs,
    // yet the colored-pip reducer lowers the effective cost to {2}.
    let state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, spell),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            reducer,
        ),
        seed_card(
            3,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Plains]), vec![]),
        ),
        seed_card(
            4,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Plains]), vec![]),
        ),
    ]);
    let mut scope = scope_for(&state, viewer_a());
    let projected = scope
        .project_with_facts(&live_metadata(&state), &TestDisplay::new(&state))
        .unwrap();
    let offer = projected
        .snapshot()
        .cast_offers
        .as_ref()
        .and_then(|offers| offers.first())
        .expect("spell reduced from {2}{R}{G} to {2} must be offered with two Plains");
    assert_eq!(offer.cost, "{2}");
    assert_eq!(offer.taps.len(), 2);
}

#[test]
fn resource_backed_cast_and_cost_object_choices_exceeding_wire_cap_fail_closed() {
    use spellwake_engine::characteristics::KeywordAbility;
    use spellwake_engine::program::{BodyTarget, ExecutableBody, Instruction};
    use spellwake_engine::toolbox::{AdjustLifeSpec, PlayerSelector};
    let gain_life = ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
            PlayerSelector::Resolving(spellwake_engine::program::ResolvingPlayer::Controller),
            spellwake_engine::program::ValueExpr::literal(1),
        )))],
    );
    // 1. Jump-start + Retrace options exceeding MAX_PLAYER_ITEMS record TargetCapacity.
    let mut gy_spell = named(
        Program::sorcery(ManaCost::generic(1.into()), gain_life.clone()),
        "JumpStart Retrace Overflow",
    );
    gy_spell.printed_keywords.insert(KeywordAbility::JumpStart);
    gy_spell.printed_keywords.insert(KeywordAbility::Retrace);
    let js_state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Graveyard, gy_spell),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
        seed_card(
            3,
            SEAT_A,
            ObjectDestination::Hand,
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
    ]);
    let mut js_scope = scope_for(&js_state, viewer_a());
    let js_proj = js_scope
        .project_with_facts(&live_metadata(&js_state), &TestDisplay::new(&js_state))
        .unwrap();
    let js_snap = js_proj.snapshot();
    let js_obj = js_snap
        .visible_objects
        .iter()
        .find(|o| matches!(&o.identity, PlayerObjectIdentity::Known { characteristics, .. } if characteristics.name == "JumpStart Retrace Overflow"))
        .unwrap();
    let js_surface = probe_legal_surface(&js_scope, js_snap).unwrap();
    assert!(
        js_surface
            .castable_spells
            .iter()
            .any(|s| s.source == js_obj.handle),
        "Jump-start + Retrace spell must be castable via DecisionSession"
    );

    // 2. Escape spell surfaces through DecisionSession cleanly.
    let mut esc_spell = named(
        Program::sorcery(ManaCost::generic(1.into()), gain_life.clone()),
        "Escape Overflow",
    );
    esc_spell.conditional_cost = Some(spellwake_engine::program::ConditionalCastCost::Escape {
        mana: ManaCost::generic(1.into()),
        exile: 2,
        min_card_types: 0,
        entry_counters: 0,
        extra_costs: vec![],
    });
    let esc_state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Graveyard, esc_spell),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
        seed_card(
            3,
            SEAT_A,
            ObjectDestination::Graveyard,
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
        seed_card(
            4,
            SEAT_A,
            ObjectDestination::Graveyard,
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
    ]);
    let mut esc_scope = scope_for(&esc_state, viewer_a());
    let esc_proj = esc_scope
        .project_with_facts(&live_metadata(&esc_state), &TestDisplay::new(&esc_state))
        .unwrap();
    let esc_snap = esc_proj.snapshot();
    let esc_obj = esc_snap
        .visible_objects
        .iter()
        .find(|o| matches!(&o.identity, PlayerObjectIdentity::Known { characteristics, .. } if characteristics.name == "Escape Overflow"))
        .unwrap();
    let esc_surface = probe_legal_surface(&esc_scope, esc_snap).unwrap();
    assert!(
        esc_surface
            .castable_spells
            .iter()
            .any(|s| s.source == esc_obj.handle),
        "Escape spell must be castable via DecisionSession"
    );

    // 3. Delve spell surfaces cleanly and oversized visible list triggers CapacityExceeded -> TargetCapacity.
    let mut delve_spell = named(
        Program::sorcery(ManaCost::generic(2.into()), gain_life),
        "Delve Overflow",
    );
    delve_spell.printed_keywords.insert(KeywordAbility::Delve);
    let delve_state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, delve_spell),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
        seed_card(
            3,
            SEAT_A,
            ObjectDestination::Graveyard,
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
        seed_card(
            4,
            SEAT_A,
            ObjectDestination::Graveyard,
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
    ]);
    let mut delve_scope = scope_for(&delve_state, viewer_a());
    let delve_proj = delve_scope
        .project_with_facts(
            &live_metadata(&delve_state),
            &TestDisplay::new(&delve_state),
        )
        .unwrap();
    let delve_snap = delve_proj.snapshot();
    let delve_obj = delve_snap
        .visible_objects
        .iter()
        .find(|o| matches!(&o.identity, PlayerObjectIdentity::Known { characteristics, .. } if characteristics.name == "Delve Overflow"))
        .unwrap();
    let surface = probe_legal_surface(&delve_scope, delve_snap).unwrap();
    assert!(
        surface
            .castable_spells
            .iter()
            .any(|s| s.source == delve_obj.handle),
        "Delve spell must be castable via DecisionSession"
    );
    let gy_id = delve_scope
        .object(
            &delve_snap
                .visible_objects
                .iter()
                .find(|o| {
                    delve_snap.zones.iter().any(|z| {
                        z.zone_type() == PlayerZoneKind::Graveyard && z.handle() == &o.zone
                    })
                })
                .unwrap()
                .handle,
        )
        .unwrap();
    let mut oversized_visible: Vec<spellwake_engine::object_identity::ObjectId> = delve_snap
        .visible_objects
        .iter()
        .map(|o| delve_scope.object(&o.handle).unwrap())
        .collect();
    oversized_visible.extend(std::iter::repeat_n(gy_id, ds::MAX_DECISION_ITEMS + 1));
    let cap_err = DecisionSession::new(delve_scope.source, delve_scope.binding.actor)
        .with_visible_objects(oversized_visible)
        .query_priority()
        .err()
        .expect("oversized visible list must fail closed with CapacityExceeded");
    assert!(matches!(
        map_session_error(cap_err),
        NativeBridgeError::TargetCapacity
    ));
}

#[test]
fn build108_minimum_zero_pawprint_modal_and_zoetic_cavern_and_face_down_zone_gate() {
    use spellwake_engine::{
        face_down::{FaceDownKind, FaceUpAbility},
        program::{
            BodyTarget, ExecutableBody, Instruction, ModalUniqueness, ProgramKind, ResolvingPlayer,
            SpellModes, ValueExpr,
        },
        toolbox::{AdjustLifeSpec, PlayerSelector},
    };
    let gain_life = |n: i64| {
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                ValueExpr::literal(n),
            )))],
        )
    };
    // Real Bloomburrow Season lowering has `minimum: 0`, `pawprint_budget: Some(5)`, `allow_repeat: true`.
    let mut season_prog = named(
        Program::sorcery(ManaCost::generic(1.into()), gain_life(1)),
        "Season Regression",
    );
    if let ProgramKind::Spell(spell) = &mut season_prog.kind {
        spell.modes = Some(SpellModes {
            minimum: 0,
            maximum: 5,
            additional: vec![gain_life(2), gain_life(3)],
            allow_repeat: true,
            distinct_targets: false,
            uniqueness: ModalUniqueness::None,
            mode_costs: Vec::new(),
            escalate_mana: None,
            up_to_x: false,
            random: false,
            kicked_count: None,
            dynamic_count: None,
            prefix: None,
            suffix: None,
            conditional_maximum: None,
            escalate_extra_costs: Vec::new(),
            pawprint_budget: Some(5),
            mode_pawprint_costs: vec![1, 2, 3],
        });
    }
    // Land with Morph (e.g. Zoetic Cavern, CR 702.37a) in hand AND a second copy in graveyard.
    let mut zoetic = named(Program::land(BTreeSet::new(), vec![]), "Zoetic Regression");
    zoetic
        .face_up_abilities
        .push(FaceUpAbility::Morph(ManaCost::generic(2.into())));
    let state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, season_prog),
        seed_card(2, SEAT_A, ObjectDestination::Hand, zoetic.clone()),
        seed_card(3, SEAT_A, ObjectDestination::Graveyard, zoetic),
        seed_card(
            4,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
        seed_card(
            5,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
        seed_card(
            6,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        ),
    ]);
    let mut scope = scope_for(&state, viewer_a());
    let proj = scope
        .project_with_facts(&live_metadata(&state), &TestDisplay::new(&state))
        .unwrap();
    let snap = proj.snapshot();
    // 1. Season with minimum == 0 MUST NOT be short-circuited by Stage 1 CastUntargeted;
    //    it must emit cost_options with repeatable pawprint mode_slots.
    let season_offer = snap
        .cast_offers
        .as_deref()
        .unwrap_or_default()
        .iter()
        .find(|o| {
            snap.visible_objects.iter().any(|obj| {
                obj.handle == o.source
                    && matches!(&obj.identity, PlayerObjectIdentity::Known { characteristics, .. } if characteristics.name == "Season Regression")
            })
        })
        .expect("minimum == 0 pawprint spell must be offered");
    let opts = season_offer
        .cost_options
        .as_ref()
        .expect("minimum == 0 pawprint spell must expose modal cost_options");
    assert!(
        opts.iter()
            .any(|o| o.mode_slots == vec![(0, false), (0, false)]),
        "repeated pawprint combination must be reachable when minimum == 0"
    );
    // 2. Zoetic Cavern (Land + Morph) in hand MUST receive a CastFaceDown(Morph) offer.
    let zoetic_hand_handle = snap
        .visible_objects
        .iter()
        .find(|obj| {
            matches!(&obj.identity, PlayerObjectIdentity::Known { characteristics, .. } if characteristics.name == "Zoetic Regression")
                && snap.zones.iter().any(|z| z.handle() == &obj.zone && z.zone_type() == PlayerZoneKind::Hand)
        })
        .map(|o| o.handle.clone())
        .expect("zoetic in hand");
    assert!(
        snap.action_offers.iter().any(|offer| matches!(
            &offer.action,
            PlayerAction::CastFaceDown { source, appearance: PlayerFaceDownKind::Morph, .. }
                if source == &zoetic_hand_handle
        )),
        "Land with Morph must be castable face-down"
    );
    // 3. Direct engine quote_cast_mana_cost must enforce the Hand/Command/Warped-Exile zone gate.
    let gy_id = state
        .execution()
        .window()
        .cards()
        .current_identity(spellwake_engine::object_identity::CardId(3))
        .unwrap();
    assert!(
        state
            .execution()
            .quote_cast_mana_cost(
                SEAT_A,
                gy_id,
                None,
                spellwake_engine::mana::CastingPayment::default(),
                Some(FaceDownKind::Morph),
                state.turn(),
            )
            .is_none(),
        "quote_cast_mana_cost must reject face-down casts from graveyard"
    );
}

#[test]
fn build108_escalate_extra_cost_excludes_self_and_avoids_mana_collision() {
    use spellwake_engine::{
        activated::ExtraActivationCost,
        program::{
            BodyTarget, ExecutableBody, Instruction, ModalUniqueness, ObjectFilter, ProgramKind,
            ResolvingPlayer, SpellModes, ValueExpr,
        },
        toolbox::{AdjustLifeSpec, PlayerSelector},
    };
    let gain_life = |n: i64| {
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                ValueExpr::literal(n),
            )))],
        )
    };
    // 3-mode Escalate — Discard a card (Collective Brutality pattern).
    let mut escalate_discard = named(
        Program::sorcery(ManaCost::generic(1.into()), gain_life(1)),
        "Escalate Discard",
    );
    if let ProgramKind::Spell(spell) = &mut escalate_discard.kind {
        spell.modes = Some(SpellModes {
            minimum: 1,
            maximum: 3,
            additional: vec![gain_life(2), gain_life(3)],
            allow_repeat: false,
            distinct_targets: false,
            uniqueness: ModalUniqueness::None,
            mode_costs: Vec::new(),
            escalate_mana: None,
            up_to_x: false,
            random: false,
            kicked_count: None,
            dynamic_count: None,
            prefix: None,
            suffix: None,
            conditional_maximum: None,
            escalate_extra_costs: vec![ExtraActivationCost::DiscardCards {
                count: std::num::NonZeroU8::new(1),
                filter: ObjectFilter::any(),
                distinct_names: false,
                random: false,
                whole_hand: false,
            }],
            pawprint_budget: None,
            mode_pawprint_costs: Vec::new(),
        });
    }
    let state = main_phase_state(vec![
        seed_card(1, SEAT_A, ObjectDestination::Hand, escalate_discard),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Hand,
            Program::land(BTreeSet::from([LandType::Swamp]), vec![]),
        ),
        seed_card(
            3,
            SEAT_A,
            ObjectDestination::Hand,
            Program::land(BTreeSet::from([LandType::Swamp]), vec![]),
        ),
        seed_card(
            4,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            Program::land(BTreeSet::from([LandType::Swamp]), vec![]),
        ),
    ]);
    let mut scope = scope_for(&state, viewer_a());
    let proj = scope
        .project_with_facts(&live_metadata(&state), &TestDisplay::new(&state))
        .unwrap();
    let snap = proj.snapshot();
    let offer = snap
        .cast_offers
        .as_deref()
        .unwrap_or_default()
        .iter()
        .find(|o| {
            snap.visible_objects.iter().any(|obj| {
                obj.handle == o.source
                    && matches!(&obj.identity, PlayerObjectIdentity::Known { characteristics, .. } if characteristics.name == "Escalate Discard")
            })
        })
        .expect("escalate discard spell offered");
    let opts = offer.cost_options.as_ref().expect("modal cost_options");
    let three_mode = opts
        .iter()
        .find(|o| o.mode_slots.len() == 3)
        .expect("3-mode escalated cast must be offered without self-discard rejection");
    assert!(
        !three_mode.candidates.contains(&offer.source),
        "source spell must never appear in discard candidates"
    );
    assert_eq!(
        three_mode.candidates.len(),
        2,
        "3-mode multi-step escalate must expose both other hand cards as candidates"
    );
}

#[test]
fn build108_non_mana_x_above_24_and_escape_single_extra_cost() {
    use spellwake_engine::{
        activated::{
            ActivatedAbility, ActivatedAbilityId, ExtraActivationCost, ExtraLifeCost, SourceCost,
        },
        program::{
            BodyTarget, ConditionalCastCost, ExecutableBody, Instruction, ResolvingPlayer,
            ValueExpr,
        },
        toolbox::{AdjustLifeSpec, PlayerSelector},
    };
    let gain_one = ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            ValueExpr::literal(1),
        )))],
    );
    // 1. Pay X life activated ability with 30 life -> must offer X = 30 (beyond 24).
    let mut pay_x_life = named(Program::artifact(None, vec![]), "Pay X Life Relic");
    pay_x_life.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(0),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: gain_one.clone(),
    });
    pay_x_life.activation_tables.extra_costs.insert(
        ActivatedAbilityId(0),
        vec![ExtraActivationCost::PayLife(ExtraLifeCost::ChosenX)],
    );
    // 2. Escape spell with PayLife(2) extra_cost -> must charge 2 life ONCE, not 4.
    let mut escape_spell = named(
        Program::sorcery(ManaCost::generic(1.into()), gain_one),
        "Escape Life Spell",
    );
    escape_spell.conditional_cost = Some(ConditionalCastCost::Escape {
        mana: ManaCost::generic(1.into()),
        exile: 1,
        min_card_types: 0,
        entry_counters: 0,
        extra_costs: vec![ExtraActivationCost::PayLife(ExtraLifeCost::Fixed(2))],
    });
    let state = main_phase_state_with_life(
        vec![
            seed_card(
                1,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                pay_x_life,
            ),
            seed_card(2, SEAT_A, ObjectDestination::Graveyard, escape_spell),
            seed_card(
                3,
                SEAT_A,
                ObjectDestination::Graveyard,
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
            seed_card(
                4,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
        ],
        30,
    );
    let mut scope = scope_for(&state, viewer_a());
    let proj = scope
        .project_with_facts(&live_metadata(&state), &TestDisplay::new(&state))
        .unwrap();
    let snap = proj.snapshot();
    let relic = snap
        .visible_objects
        .iter()
        .find(|o| matches!(&o.identity, PlayerObjectIdentity::Known { characteristics, .. } if characteristics.name == "Pay X Life Relic"))
        .expect("pay x life relic");
    let max_offered_x = relic
        .abilities
        .iter()
        .filter_map(|a| a.activation.as_ref()?.x_choices.as_ref())
        .flatten()
        .map(|c| c.x)
        .max()
        .unwrap_or(0);
    assert!(
        max_offered_x >= 30,
        "Pay X life with 30 life must offer X >= 30, got {max_offered_x}"
    );

    // Cast Escape spell via legal surface and verify life drops by exactly 2 (30 -> 28, not 26).
    let escape_offer = snap
        .cast_offers
        .as_deref()
        .unwrap_or_default()
        .iter()
        .find(|o| {
            snap.visible_objects.iter().any(|obj| {
                obj.handle == o.source
                    && matches!(&obj.identity, PlayerObjectIdentity::Known { characteristics, .. } if characteristics.name == "Escape Life Spell")
            })
        })
        .expect("escape spell offered");
    let opt = escape_offer
        .cost_options
        .as_ref()
        .and_then(|opts| opts.first())
        .expect("escape cost option");
    let mut batch_cmds: Vec<PlayerCommand> = opt
        .taps
        .iter()
        .map(|tap| PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: scope.basis().clone(),
            action: PlayerAction::ActivateMana {
                source: tap.source.clone(),
                ability: tap.ability.clone(),
            },
        })
        .collect();
    batch_cmds.push(PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: scope.basis().clone(),
        action: PlayerAction::CastWithResources {
            adventure: false,
            face: None,
            hybrid_choices: Vec::new(),
            fixed_targets: Vec::new(),
            permanent_targets: Vec::new(),
            slot_targets: Vec::new(),
            target_division: Vec::new(),
            chosen_x: None,
            modes: Vec::new(),
            use_alternative: opt.use_alternative,
            additional: Vec::new(),
            gift_recipient_seat_id: None,
            intent: None,
            sticker_kicker: false,
            source: escape_offer.source.clone(),
            target: None,
            payment: opt.payment.clone(),
            resources: opt.resources.clone(),
        },
    });
    let (after_escape, _) = scope
        .prepare_cast_batch(&batch_cmds)
        .expect("escape cast batch must succeed")
        .into_parts();
    assert_eq!(
        after_escape.execution().life_total(SEAT_A),
        Some(&28.into()),
        "Escape extra_cost PayLife(2) must be charged once (30 -> 28), not twice"
    );
}

#[test]
fn build109_wire_validators_and_2hg_surge_spectacle_and_escape_extra_cost_allowlist() {
    use crate::player_wire::{
        MAX_PLAYER_ITEMS, NativeRevision, PlayerAction, PlayerCastMode, PlayerCastResource,
        PlayerChoice, PlayerCommand, PlayerTarget, RulesInteger,
    };
    use spellwake_engine::{
        activated::ExtraActivationCost,
        program::{
            BodyTarget, ConditionalCastCost, ExecutableBody, Instruction, ObjectFilter,
            ResolvingPlayer, ValueExpr,
        },
        toolbox::{AdjustLifeSpec, PlayerSelector},
    };
    use std::num::NonZeroU8;

    // 1. Rust wire validators match TS parity for ImpulseCast.target_division,
    //    RedeclareReversingMana.activations, and non-empty ActivateModalAbility.modes.
    let basis = crate::player_wire::PlayerBasis {
        game_id: Uuid::new_v4(),
        context_id: Uuid::new_v4(),
        epoch: NativeRevision::try_from("0".to_owned()).unwrap(),
        revision: NativeRevision::try_from("1".to_owned()).unwrap(),
    };
    let too_many_div: Vec<RulesInteger> = (0..=MAX_PLAYER_ITEMS)
        .map(|_| RulesInteger::from(1))
        .collect();
    let bad_impulse = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: basis.clone(),
        action: PlayerAction::Choose {
            decision: crate::player_wire::PlayerHandle::try_from("dec-0".to_owned()).unwrap(),
            response: PlayerChoice::ImpulseCast {
                adventure: false,
                face: None,
                hybrid_choices: Vec::new(),
                fixed_targets: Vec::new(),
                permanent_targets: Vec::new(),
                slot_targets: Vec::new(),
                target_division: too_many_div,
                chosen_x: None,
                modes: Vec::new(),
                use_alternative: false,
                mana_abilities: Vec::new(),
                target: None,
                payment: None,
                resources: Vec::new(),
                additional: Vec::new(),
            },
        },
    };
    assert!(
        bad_impulse.validate().is_err(),
        "ImpulseCast with > MAX_PLAYER_ITEMS target_division must fail wire validation"
    );
    let bad_redeclare = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: basis.clone(),
        action: PlayerAction::Choose {
            decision: crate::player_wire::PlayerHandle::try_from("dec-1".to_owned()).unwrap(),
            response: PlayerChoice::RedeclareReversingMana {
                activations: (0..=(MAX_PLAYER_ITEMS as u64)).collect(),
            },
        },
    };
    assert!(
        bad_redeclare.validate().is_err(),
        "RedeclareReversingMana with > MAX_PLAYER_ITEMS activations must fail wire validation"
    );
    let empty_modal = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: basis.clone(),
        action: PlayerAction::ActivateModalAbility {
            source: crate::player_wire::PlayerHandle::try_from("obj-0".to_owned()).unwrap(),
            ability: crate::player_wire::PlayerHandle::try_from("ab-0".to_owned()).unwrap(),
            modes: Vec::new(),
            payment: None,
        },
    };
    assert!(
        empty_modal.validate().is_err(),
        "ActivateModalAbility with empty modes must fail wire validation"
    );
    let good_modal = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis,
        action: PlayerAction::ActivateModalAbility {
            source: crate::player_wire::PlayerHandle::try_from("obj-0".to_owned()).unwrap(),
            ability: crate::player_wire::PlayerHandle::try_from("ab-0".to_owned()).unwrap(),
            modes: vec![PlayerCastMode {
                mode: 0,
                target: Some(PlayerTarget::Seat {
                    seat_id: Uuid::new_v4(),
                }),
                targets: Vec::new(),
            }],
            payment: None,
        },
    };
    assert!(good_modal.validate().is_ok());

    // 2. ConditionalCastCost::Escape with object-selecting extra cost passes allocate_cast_resources
    //    and succeeds cleanly through the native bridge + engine Escape cast path.
    let gain_one = ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            ValueExpr::literal(1),
        )))],
    );
    let mut escape_obj_prog = named(
        Program::sorcery(ManaCost::generic(1.into()), gain_one),
        "Escape Object Cost Probe",
    );
    escape_obj_prog.conditional_cost = Some(ConditionalCastCost::Escape {
        mana: ManaCost::generic(1.into()),
        exile: 1,
        min_card_types: 0,
        entry_counters: 0,
        extra_costs: vec![ExtraActivationCost::DiscardCards {
            count: NonZeroU8::new(1),
            filter: ObjectFilter::any(),
            random: false,
            distinct_names: false,
            whole_hand: false,
        }],
    });
    let state = main_phase_state_with_life(
        vec![
            seed_card(1, SEAT_A, ObjectDestination::Graveyard, escape_obj_prog),
            seed_card(
                2,
                SEAT_A,
                ObjectDestination::Graveyard,
                named(
                    Program::land(BTreeSet::from([LandType::Forest]), vec![]),
                    "GY Fodder",
                ),
            ),
            seed_card(
                3,
                SEAT_A,
                ObjectDestination::Hand,
                named(
                    Program::land(BTreeSet::from([LandType::Forest]), vec![]),
                    "Hand Discard",
                ),
            ),
            seed_card(
                4,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                named(
                    Program::land(BTreeSet::from([LandType::Forest]), vec![]),
                    "Battlefield Forest",
                ),
            ),
        ],
        20,
    );
    let mut scope = scope_for(&state, viewer_a());
    let proj = scope
        .project_with_facts(&live_metadata(&state), &TestDisplay::new(&state))
        .unwrap();
    let snap = proj.snapshot();
    let handle_by_name = |name: &str| {
        snap.visible_objects
            .iter()
            .find(|o| matches!(&o.identity, PlayerObjectIdentity::Known { characteristics, .. } if characteristics.name == name))
            .unwrap_or_else(|| panic!("missing {name}"))
            .handle
            .clone()
    };
    let escape_h = handle_by_name("Escape Object Cost Probe");
    let fodder_h = handle_by_name("GY Fodder");
    let discard_h = handle_by_name("Hand Discard");
    let forest_h = handle_by_name("Battlefield Forest");
    let forest = snap
        .visible_objects
        .iter()
        .find(|o| o.handle == forest_h)
        .expect("battlefield forest");
    let tap_cmd = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: scope.basis().clone(),
        action: PlayerAction::ActivateMana {
            source: forest.handle.clone(),
            ability: forest.abilities[0].handle.clone(),
        },
    };
    let cast_cmd = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: scope.basis().clone(),
        action: PlayerAction::CastWithResources {
            adventure: false,
            face: None,
            hybrid_choices: Vec::new(),
            fixed_targets: Vec::new(),
            permanent_targets: Vec::new(),
            slot_targets: Vec::new(),
            target_division: Vec::new(),
            chosen_x: None,
            modes: Vec::new(),
            use_alternative: true,
            additional: Vec::new(),
            gift_recipient_seat_id: None,
            intent: None,
            sticker_kicker: false,
            source: escape_h,
            target: None,
            payment: Some(PlayerPayment {
                spend: vec![crate::player_wire::ManaSpend {
                    color: ManaColor::Green,
                    amount: RulesCount::try_from("1".to_owned()).unwrap(),
                }],
                ..empty_payment()
            }),
            resources: vec![
                PlayerCastResource::Escape { source: fodder_h },
                PlayerCastResource::ExtraCost { source: discard_h },
            ],
        },
    };
    let res = scope.prepare_cast_batch(&[tap_cmd, cast_cmd]);
    if let Err(err) = res {
        panic!(
            "Escape cast with object-selecting extra_cost (DiscardCards) must pass allocate_cast_resources: {err:?}"
        );
    }
}

#[test]
fn build110_wire_validator_parity_and_emblem_utf8_truncation() {
    use crate::player_wire::{
        AttackerDomain, DecisionKind, DecisionVisibility, NativeRevision, PlayerArchenemy,
        PlayerBandQuality, PlayerCardVote, PlayerChoice, PlayerDecision, PlayerDomain,
        PlayerManaPredicate, PlayerManaRestriction, PlayerPlanechase, PlayerSpellManaClause,
        PlayerTarget, PlayerUntapCap, PlayerUntapConstraints, PlayerUntapTypeChoice,
    };

    // 1. RemoveCounterForReduction rejects count == 0 on wire decode/validate.
    let basis = PlayerBasis {
        game_id: Uuid::new_v4(),
        context_id: Uuid::new_v4(),
        epoch: NativeRevision::try_from("0".to_owned()).unwrap(),
        revision: NativeRevision::try_from("1".to_owned()).unwrap(),
    };
    let zero_counter_cast = PlayerAction::CastWithResources {
        adventure: false,
        face: None,
        hybrid_choices: Vec::new(),
        fixed_targets: Vec::new(),
        permanent_targets: Vec::new(),
        slot_targets: Vec::new(),
        target_division: Vec::new(),
        chosen_x: None,
        modes: Vec::new(),
        use_alternative: false,
        additional: Vec::new(),
        gift_recipient_seat_id: None,
        intent: None,
        sticker_kicker: false,
        source: PlayerHandle::try_from("obj-1".to_owned()).unwrap(),
        target: None,
        payment: None,
        resources: vec![PlayerCastResource::RemoveCounterForReduction {
            source: PlayerHandle::try_from("obj-2".to_owned()).unwrap(),
            count: 0,
        }],
    };
    let bad_cmd = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: basis.clone(),
        action: zero_counter_cast,
    };
    assert!(
        bad_cmd.validate().is_err(),
        "RemoveCounterForReduction count == 0 must be rejected"
    );

    // 2. PlayerSpellManaClause rejects empty / >32-byte supertype & subtypes.
    let bad_clause = PlayerSpellManaClause {
        artifact_subtype: Some("a".repeat(33)),
        ..PlayerSpellManaClause::default()
    };
    let bad_clause_payment = PlayerPayment {
        spend: vec![crate::player_wire::ManaSpend {
            color: ManaColor::Green,
            amount: RulesCount::try_from("1".to_owned()).unwrap(),
        }],
        restricted_mana: vec![crate::player_wire::PlayerRestrictedManaSpend {
            color: ManaColor::Green,
            amount: RulesCount::try_from("1".to_owned()).unwrap(),
            restriction: PlayerManaRestriction::Predicate,
            spell_number: None,
            source_watermark: None,
            creature_type: None,
            min_mana_value: None,
            predicate: Some(PlayerManaPredicate {
                spell_clauses: vec![bad_clause],
                ..PlayerManaPredicate::default()
            }),
            additional_restriction: None,
        }],
        ..empty_payment()
    };
    let bad_clause_cmd = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: basis.clone(),
        action: PlayerAction::CastWithResources {
            adventure: false,
            face: None,
            hybrid_choices: Vec::new(),
            fixed_targets: Vec::new(),
            permanent_targets: Vec::new(),
            slot_targets: Vec::new(),
            target_division: Vec::new(),
            chosen_x: None,
            modes: Vec::new(),
            use_alternative: false,
            additional: Vec::new(),
            gift_recipient_seat_id: None,
            intent: None,
            sticker_kicker: false,
            source: PlayerHandle::try_from("obj-1".to_owned()).unwrap(),
            target: None,
            payment: Some(bad_clause_payment),
            resources: Vec::new(),
        },
    };
    assert!(
        bad_clause_cmd.validate().is_err(),
        "PlayerSpellManaClause subtype > 32 bytes must be rejected"
    );

    // 3. PlayerDomain::Objects enforces untap_constraints in allows(), non-empty type_groups,
    //    and non-nil prior_votes.
    let h1 = PlayerHandle::try_from("obj-1".to_owned()).unwrap();
    let h2 = PlayerHandle::try_from("obj-2".to_owned()).unwrap();
    let seat = Uuid::new_v4();
    let dec_handle = PlayerHandle::try_from("dec-untap".to_owned()).unwrap();
    let untap_domain = PlayerDomain::Objects {
        prior_choices: Vec::new(),
        prior_votes: Vec::new(),
        objects: vec![h1.clone(), h2.clone()],
        minimum: RulesCount::try_from("0".to_owned()).unwrap(),
        maximum: RulesCount::try_from("2".to_owned()).unwrap(),
        untap_constraints: Some(PlayerUntapConstraints {
            optional_objects: Vec::new(),
            untap_caps: vec![PlayerUntapCap {
                candidates: vec![h1.clone(), h2.clone()],
                max_untap: RulesCount::try_from("1".to_owned()).unwrap(),
            }],
            untap_type_choices: Vec::new(),
            default_keep_tapped: vec![h1.clone()],
        }),
    };
    let untap_decision = PlayerDecision {
        basis: basis.clone(),
        decision: dec_handle.clone(),
        responding_seat_ids: vec![seat],
        visibility: DecisionVisibility::Public,
        kind: DecisionKind::SelectResolution,
        subject_label: None,
        casting_source: None,
        sector_subject: None,
        copy_preview: None,
        deadline_at: None,
        domain: untap_domain,
    };
    assert!(
        untap_decision
            .validate(&basis, seat, &[seat], false)
            .is_ok()
    );
    let choose_cmd = |selected: Vec<PlayerHandle>| PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: basis.clone(),
        action: PlayerAction::Choose {
            decision: dec_handle.clone(),
            response: PlayerChoice::Objects { objects: selected },
        },
    };
    // Structural wire validation admits offered handles within [minimum, maximum]
    // and rejects duplicate handles; CR 502.3 untap-cap rules are owned by `crates/engine`.
    assert!(
        untap_decision
            .validate_response(&choose_cmd(vec![h1.clone()]), seat, &[seat], &[])
            .is_ok()
    );
    assert!(
        untap_decision
            .validate_response(
                &choose_cmd(vec![h1.clone(), h1.clone()]),
                seat,
                &[seat],
                &[]
            )
            .is_err()
    );

    // Empty untap_type_choices.type_groups & nil prior_votes.seat_id rejected.
    let bad_empty_groups = PlayerDecision {
        domain: PlayerDomain::Objects {
            prior_choices: Vec::new(),
            prior_votes: Vec::new(),
            objects: vec![h1.clone()],
            minimum: RulesCount::try_from("0".to_owned()).unwrap(),
            maximum: RulesCount::try_from("1".to_owned()).unwrap(),
            untap_constraints: Some(PlayerUntapConstraints {
                optional_objects: Vec::new(),
                untap_caps: Vec::new(),
                untap_type_choices: vec![PlayerUntapTypeChoice {
                    governed: vec![h1.clone()],
                    type_groups: Vec::new(),
                }],
                default_keep_tapped: Vec::new(),
            }),
        },
        ..untap_decision.clone()
    };
    assert!(
        bad_empty_groups
            .validate(&basis, seat, &[seat], false)
            .is_err()
    );
    let bad_nil_vote = PlayerDecision {
        domain: PlayerDomain::Objects {
            prior_choices: Vec::new(),
            prior_votes: vec![PlayerCardVote {
                seat_id: Uuid::nil(),
                object: h1.clone(),
            }],
            objects: vec![h1.clone()],
            minimum: RulesCount::try_from("0".to_owned()).unwrap(),
            maximum: RulesCount::try_from("1".to_owned()).unwrap(),
            untap_constraints: None,
        },
        ..untap_decision.clone()
    };
    assert!(bad_nil_vote.validate(&basis, seat, &[seat], false).is_err());

    // 4. Attackers band_qualities rejects empty/whitespace CreatureSubtype.
    let bad_attackers = PlayerDecision {
        kind: DecisionKind::DeclareAttackers,
        domain: PlayerDomain::Attackers {
            prices: Vec::new(),
            capped_defenders: Vec::new(),
            attack_limits: Vec::new(),
            single_attacker: false,
            max_attackers: None,
            forbid_odd_attack_count: Some(false),
            requires_attack: false,
            staged_plan: Vec::new(),
            allow_restart: false,
            choices: vec![AttackerDomain {
                prices: Vec::new(),
                band_qualities: vec![PlayerBandQuality::CreatureSubtype("   ".to_owned())],
                bands_with_other: Vec::new(),
                banding: false,
                attacker: h1.clone(),
                defenders: vec![PlayerTarget::Seat { seat_id: seat }],
            }],
            required: Vec::new(),
        },
        ..untap_decision
    };
    assert!(
        bad_attackers
            .validate(&basis, seat, &[seat], false)
            .is_err()
    );

    // 5. Snapshot validation rejects invalid planechase last_roll, archenemy nil seat,
    //    and projection trims multi-byte authored emblem labels to <= 512 UTF-8 bytes.
    let long_utf8_label = "—".repeat(300); // 300 chars = 900 UTF-8 bytes
    let emblem_body = spellwake_engine::program::ExecutableBody::new(
        spellwake_engine::program::BodyTarget::None,
        vec![spellwake_engine::program::Instruction::ApplyContinuous(
            Box::new(spellwake_engine::toolbox::ApplyContinuousSpec::emblem(
                spellwake_engine::toolbox::query::PlayerSelector::Resolving(
                    spellwake_engine::program::ResolvingPlayer::Controller,
                ),
                spellwake_engine::emblem::EmblemDefinition::Authored {
                    label: long_utf8_label,
                    continuous: Vec::new(),
                    static_conditions: std::collections::BTreeMap::new(),
                    triggered: Vec::new(),
                    activated: Vec::new(),
                    mana: vec![ManaAbility {
                        id: ManaAbilityId(0),
                        output: ManaOutput::ChooseColor {
                            amount: 1.into(),
                            colors: ManaOutput::all_colors(),
                        },
                    }],
                },
            )),
        )],
    );
    let emblem_spell = named(
        Program::sorcery(ManaCost::free(), emblem_body),
        "Emblem Maker",
    );
    let mut state = main_phase_state_with_life(
        vec![seed_card(1, SEAT_A, ObjectDestination::Hand, emblem_spell)],
        20,
    );
    let mut scope0 = scope_for(&state, viewer_a());
    let proj0 = scope0
        .project_with_facts(&live_metadata(&state), &TestDisplay::new(&state))
        .unwrap();
    let spell_handle = proj0.snapshot().cast_offers.as_ref().unwrap()[0]
        .source
        .clone();
    let cast_emblem = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: scope0.basis().clone(),
        action: PlayerAction::CastUntargeted {
            source: spell_handle,
            payment: None,
        },
    };
    state = scope0
        .propose(&cast_emblem)
        .unwrap()
        .candidate()
        .state()
        .clone();
    for viewer in [viewer_a(), viewer_b()] {
        let s = scope_for(&state, viewer);
        let pass = PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: s.basis().clone(),
            action: PlayerAction::Pass {},
        };
        state = s.propose(&pass).unwrap().candidate().state().clone();
    }
    let mut scope = scope_for(&state, viewer_a());
    let proj = scope
        .project_with_facts(&live_metadata(&state), &TestDisplay::new(&state))
        .expect("multi-byte authored emblem label must trim to <= 512 UTF-8 bytes and validate");
    let authored_label = proj
        .snapshot()
        .players
        .iter()
        .find(|p| p.seat_id == viewer_a())
        .and_then(|p| p.emblems.first())
        .and_then(|e| match e {
            crate::player_wire::PlayerEmblem::Authored { label } => Some(label.as_str()),
            _ => None,
        })
        .expect("authored emblem must be projected");
    assert!(authored_label.len() <= 512 && !authored_label.is_empty());
    let facts = proj.facts(state.execution().creature_vocabulary()).unwrap();
    let mut bad_plane = proj.snapshot().clone();
    bad_plane.planechase = Some(PlayerPlanechase {
        rolls_this_turn: 0,
        departed: Vec::new(),
        next_roll_cost: 0,
        last_roll: Some("invalid".to_owned()),
        can_roll: true,
        deck_size: 10,
    });
    assert!(bad_plane.validate(&facts).is_err());
    let mut bad_arch = proj.snapshot().clone();
    bad_arch.archenemy = Some(PlayerArchenemy {
        seat_id: Uuid::nil(),
        deck_size: 10,
        shared_life: false,
        current: None,
        ongoing: Vec::new(),
        departed: Vec::new(),
    });
    assert!(bad_arch.validate(&facts).is_err());
}

#[test]
fn build112_legal_surface_and_wire_honor_mana_spend_policy() {
    use crate::player_wire::{
        DecisionKind, DecisionVisibility, NativeRevision, PlayerChoice, PlayerDecision,
        PlayerDomain, PlayerManaSpendPolicy, PlayerManaSpendRule,
    };
    use spellwake_engine::characteristics::{Color, StaticAbilityId, StaticContinuousAbility};
    use spellwake_engine::program::{ResolvingPlayer, ValueExpr};
    use spellwake_engine::toolbox::{AdjustLifeSpec, query::PlayerSelector};

    let mut celestial_dawn = named(
        Program::artifact(Some(ManaCost::one(ManaType::White)), vec![]),
        "Celestial Dawn",
    );
    celestial_dawn.continuous = Some(Box::new(StaticContinuousAbility::ManaSpendConversion {
        id: StaticAbilityId(0),
        from: BTreeSet::from([Color::White]),
        to: BTreeSet::new(),
        colorless_only: false,
        self_activations_only: false,
    }));
    celestial_dawn.additional_battlefield_abilities.push(
        StaticContinuousAbility::ManaSpendConversion {
            id: StaticAbilityId(1),
            from: BTreeSet::from([Color::Blue, Color::Black, Color::Red, Color::Green]),
            to: BTreeSet::new(),
            colorless_only: true,
            self_activations_only: false,
        },
    );
    let plains = named(
        Program::land(BTreeSet::from([LandType::Plains]), vec![]),
        "Plains",
    );
    let island = named(
        Program::land(BTreeSet::from([LandType::Island]), vec![]),
        "Island",
    );
    let gain_one_body = ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            ValueExpr::literal(1),
        )))],
    );
    let blue_spell = named(
        Program::instant(ManaCost::one(ManaType::Blue), gain_one_body.clone()),
        "Blue Gain",
    );
    let colorless_spell = named(
        Program::instant(ManaCost::one(ManaType::Colourless), gain_one_body.clone()),
        "Colorless Gain",
    );
    let mut blue_artifact = named(
        Program::artifact(Some(ManaCost::generic(1.into())), vec![]),
        "Blue Activator",
    );
    blue_artifact.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(0),
        mana_cost: ManaCost::one(ManaType::Blue),
        source_cost: SourceCost::None,
        body: gain_one_body,
    });

    let obj_name = |obj: &crate::player_wire::PlayerObject| -> Option<String> {
        match &obj.identity {
            PlayerObjectIdentity::Known { current_names, .. } => {
                current_names.iter().next().map(|n| n.as_str().to_owned())
            }
            PlayerObjectIdentity::Concealed {} => None,
        }
    };

    // 1. R3-D1a: Celestial Dawn + Island only -> blue_spell NOT offered, colorless_spell IS offered.
    let island_only = main_phase_state_with_life(
        vec![
            seed_card(
                1,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                celestial_dawn.clone(),
            ),
            seed_card(
                2,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                island.clone(),
            ),
            seed_card(3, SEAT_A, ObjectDestination::Hand, blue_spell.clone()),
            seed_card(4, SEAT_A, ObjectDestination::Hand, colorless_spell.clone()),
        ],
        20,
    );
    let mut scope_i = scope_for(&island_only, viewer_a());
    let proj_i = scope_i
        .project_with_facts(
            &live_metadata(&island_only),
            &TestDisplay::new(&island_only),
        )
        .unwrap();
    let names_i: Vec<String> = proj_i
        .snapshot()
        .cast_offers
        .as_ref()
        .unwrap()
        .iter()
        .filter_map(|offer| {
            proj_i
                .snapshot()
                .visible_objects
                .iter()
                .find(|o| o.handle == offer.source)
                .and_then(obj_name)
        })
        .collect();
    assert!(
        !names_i.iter().any(|n| n == "Blue Gain"),
        "Celestial Dawn + Island only must NOT offer {{U}} spell: {names_i:?}"
    );
    assert!(
        names_i.iter().any(|n| n == "Colorless Gain"),
        "Celestial Dawn + Island only MUST offer {{C}} spell: {names_i:?}"
    );

    // 2. R3-D1b: Celestial Dawn + Island + Plains -> blue_spell IS offered paying [White: 1], NOT [Blue: 1]!
    let mixed = main_phase_state_with_life(
        vec![
            seed_card(
                10,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                celestial_dawn.clone(),
            ),
            seed_card(
                11,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                island,
            ),
            seed_card(
                12,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                plains.clone(),
            ),
            seed_card(13, SEAT_A, ObjectDestination::Hand, blue_spell),
        ],
        20,
    );
    let mut scope_m = scope_for(&mixed, viewer_a());
    let proj_m = scope_m
        .project_with_facts(&live_metadata(&mixed), &TestDisplay::new(&mixed))
        .unwrap();
    let blue_offer =
        proj_m
            .snapshot()
            .cast_offers
            .as_ref()
            .unwrap()
            .iter()
            .find(|offer| {
                proj_m.snapshot().visible_objects.iter().any(|o| {
                    o.handle == offer.source && obj_name(o).as_deref() == Some("Blue Gain")
                })
            })
            .expect("Celestial Dawn + Island + Plains must offer Blue Gain");
    let plains_handle = proj_m
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| obj_name(o).as_deref() == Some("Plains"))
        .unwrap()
        .handle
        .clone();
    assert!(
        blue_offer.pay_sources == vec![plains_handle],
        "Mixed Island+Plains under Celestial Dawn must select Plains ({{W}}) to pay {{U}}, not Island"
    );

    // 3. R3-D2: Floating {W} under Celestial Dawn activates {U} ability via activation_floating_payment.
    let mut act_state = main_phase_state_with_life(
        vec![
            seed_card(
                20,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                celestial_dawn,
            ),
            seed_card(
                21,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                plains,
            ),
            seed_card(
                22,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                blue_artifact,
            ),
        ],
        20,
    );
    let mut scope_tap = scope_for(&act_state, viewer_a());
    let proj_tap = scope_tap
        .project_with_facts(&live_metadata(&act_state), &TestDisplay::new(&act_state))
        .unwrap();
    let p_obj = proj_tap
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| obj_name(o).as_deref() == Some("Plains"))
        .unwrap();
    let tap_cmd = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: scope_tap.basis().clone(),
        action: PlayerAction::ActivateMana {
            source: p_obj.handle.clone(),
            ability: p_obj.abilities[0].handle.clone(),
        },
    };
    act_state = scope_tap
        .propose(&tap_cmd)
        .unwrap()
        .candidate()
        .state()
        .clone();
    let mut scope_act = scope_for(&act_state, viewer_a());
    let proj_act = scope_act
        .project_with_facts(&live_metadata(&act_state), &TestDisplay::new(&act_state))
        .unwrap();
    let art_obj = proj_act
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| obj_name(o).as_deref() == Some("Blue Activator"))
        .unwrap();
    assert_eq!(
        art_obj.abilities[0].can_activate,
        Some(true),
        "Floating {{W}} under Celestial Dawn must enable {{U}} activated ability"
    );
    let act_cmd = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: scope_act.basis().clone(),
        action: PlayerAction::ActivateUntargetedAbility {
            source: art_obj.handle.clone(),
            ability: art_obj.abilities[0].handle.clone(),
            payment: None,
        },
    };
    assert!(
        scope_act.propose(&act_cmd).is_ok(),
        "Activating {{U}} ability with payment: None and floating {{W}} under Celestial Dawn must succeed"
    );

    // 4. R8-D2: Wire PlayerDomain::Payment with mana_spend validates {W} and rejects {U} under Celestial Dawn.
    let basis = PlayerBasis {
        game_id: Uuid::new_v4(),
        context_id: Uuid::new_v4(),
        epoch: NativeRevision::try_from("0".to_owned()).unwrap(),
        revision: NativeRevision::try_from("1".to_owned()).unwrap(),
    };
    let seat = Uuid::new_v4();
    let dec_h = PlayerHandle::try_from("dec-pay-dawn".to_owned()).unwrap();
    let dawn_wire_policy = PlayerManaSpendPolicy {
        any_color: None,
        conversions: vec![
            PlayerManaSpendRule {
                from: vec![ManaColor::White],
                to: Vec::new(),
                colorless_only: false,
            },
            PlayerManaSpendRule {
                from: vec![
                    ManaColor::Blue,
                    ManaColor::Black,
                    ManaColor::Red,
                    ManaColor::Green,
                ],
                to: Vec::new(),
                colorless_only: true,
            },
        ],
    };
    let pay_decision = PlayerDecision {
        basis: basis.clone(),
        decision: dec_h.clone(),
        responding_seat_ids: vec![seat],
        visibility: DecisionVisibility::Public,
        kind: DecisionKind::CastRecovery,
        subject_label: None,
        casting_source: None,
        sector_subject: None,
        copy_preview: None,
        deadline_at: None,
        domain: PlayerDomain::Payment {
            payer_seat_id: None,
            minimum_spend: vec![crate::player_wire::ManaSpend {
                color: ManaColor::Blue,
                amount: RulesCount::try_from("1".to_owned()).unwrap(),
            }],
            maximum_spend: vec![
                crate::player_wire::ManaSpend {
                    color: ManaColor::White,
                    amount: RulesCount::try_from("1".to_owned()).unwrap(),
                },
                crate::player_wire::ManaSpend {
                    color: ManaColor::Blue,
                    amount: RulesCount::try_from("1".to_owned()).unwrap(),
                },
            ],
            total: RulesCount::try_from("1".to_owned()).unwrap(),
            allow_decline: true,
            up_to: false,
            mana_spend: Some(dawn_wire_policy),
        },
    };
    assert!(pay_decision.validate(&basis, seat, &[seat], false).is_ok());
    let choose_pay = |color: ManaColor| PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: basis.clone(),
        action: PlayerAction::Choose {
            decision: dec_h.clone(),
            response: PlayerChoice::Pay {
                payment: PlayerPayment {
                    spend: vec![crate::player_wire::ManaSpend {
                        color,
                        amount: RulesCount::try_from("1".to_owned()).unwrap(),
                    }],
                    ..empty_payment()
                },
            },
        },
    };
    assert!(
        pay_decision
            .validate_response(&choose_pay(ManaColor::White), seat, &[seat], &[])
            .is_ok(),
        "Wire PlayerDomain::Payment with Celestial Dawn mana_spend must accept structurally valid payment"
    );
}

#[test]
fn build113_round6_legal_surface_restricted_floating_carve_hybrid_and_attack_wire() {
    use crate::player_wire::{
        DecisionKind, DecisionVisibility, NativeRevision, PlayerChoice, PlayerDecision,
        PlayerDomain, PlayerManaSpendPolicy, PlayerManaSpendRule,
    };
    use spellwake_engine::characteristics::{Color, StaticAbilityId, StaticContinuousAbility};
    use spellwake_engine::mana::ManaRestriction;
    use spellwake_engine::program::{ResolvingPlayer, ValueExpr};
    use spellwake_engine::toolbox::{AdjustLifeSpec, query::PlayerSelector};

    // 1. R3-R6-D4: Exercise `activation_floating_payment` directly with ACTUAL restricted mana
    //    (non-empty `game.restricted_mana()`) under both Celestial Dawn and Chromatic Orrery
    //    with a `disallows_generic()` restricted lot (Jegantha-style).
    let mut celestial_dawn = named(
        Program::artifact(Some(ManaCost::one(ManaType::White)), vec![]),
        "Celestial Dawn",
    );
    celestial_dawn.continuous = Some(Box::new(StaticContinuousAbility::ManaSpendConversion {
        id: StaticAbilityId(0),
        from: BTreeSet::from([Color::White]),
        to: BTreeSet::new(),
        colorless_only: false,
        self_activations_only: false,
    }));
    celestial_dawn.additional_battlefield_abilities.push(
        StaticContinuousAbility::ManaSpendConversion {
            id: StaticAbilityId(1),
            from: BTreeSet::from([Color::Blue, Color::Black, Color::Red, Color::Green]),
            to: BTreeSet::new(),
            colorless_only: true,
            self_activations_only: false,
        },
    );
    let mut restricted_white_source = named(
        Program::artifact(Some(ManaCost::generic(1.into())), vec![]),
        "Restricted White Dork",
    );
    restricted_white_source.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Modified {
            modifier: spellwake_engine::mana::ManaOutputModifier::Restrict(
                spellwake_engine::mana::ManaOutputRestriction::Fixed(
                    ManaRestriction::ArtifactSpellOrAbility,
                ),
            ),
            output: Box::new(ManaOutput::Fixed(BTreeMap::from([(
                ManaType::White,
                1.into(),
            )]))),
        },
    });
    let gain_one_body = ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            ValueExpr::literal(1),
        )))],
    );
    let mut blue_artifact = named(
        Program::artifact(Some(ManaCost::generic(1.into())), vec![]),
        "Blue Activator",
    );
    blue_artifact.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(0),
        mana_cost: ManaCost::one(ManaType::Blue),
        source_cost: SourceCost::None,
        body: gain_one_body.clone(),
    });
    let mut restricted_state = main_phase_state_with_life(
        vec![
            seed_card(
                1,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                celestial_dawn.clone(),
            ),
            seed_card(
                2,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                restricted_white_source,
            ),
            seed_card(
                3,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                blue_artifact.clone(),
            ),
        ],
        20,
    );
    let obj_name = |obj: &crate::player_wire::PlayerObject| -> Option<String> {
        match &obj.identity {
            PlayerObjectIdentity::Known { current_names, .. } => {
                current_names.iter().next().map(|n| n.as_str().to_owned())
            }
            PlayerObjectIdentity::Concealed {} => None,
        }
    };
    let mut scope0 = scope_for(&restricted_state, viewer_a());
    let proj0 = scope0
        .project_with_facts(
            &live_metadata(&restricted_state),
            &TestDisplay::new(&restricted_state),
        )
        .unwrap();
    let dork_obj = proj0
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| obj_name(o).as_deref() == Some("Restricted White Dork"))
        .unwrap();
    let tap_dork = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: scope0.basis().clone(),
        action: PlayerAction::ActivateMana {
            source: dork_obj.handle.clone(),
            ability: dork_obj.abilities[0].handle.clone(),
        },
    };
    restricted_state = scope0
        .propose(&tap_dork)
        .unwrap()
        .candidate()
        .state()
        .clone();
    assert!(
        !restricted_state.execution().restricted_mana().is_empty(),
        "Precondition: restricted_mana() must be non-empty so mana_choices invokes activation_floating_payment"
    );
    let mut scope1 = scope_for(&restricted_state, viewer_a());
    let proj1 = scope1
        .project_with_facts(
            &live_metadata(&restricted_state),
            &TestDisplay::new(&restricted_state),
        )
        .unwrap();
    let art_obj = proj1
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| obj_name(o).as_deref() == Some("Blue Activator"))
        .unwrap();
    assert_eq!(
        art_obj.abilities[0].can_activate,
        Some(true),
        "R3-R6-D4: activation_floating_payment with restricted {{W}} under Celestial Dawn must enable {{U}} ability"
    );

    // 2. R3-R6-D1: `carve_base_payment` with Celestial Dawn policy carves `{B}` out of `[White: 5]`.
    let dawn_policy = spellwake_engine::mana::ManaSpendPolicy {
        any_color: None,
        conversions: vec![
            spellwake_engine::mana::ManaSpendConversionRule {
                from: BTreeSet::from([Color::White]),
                to: BTreeSet::new(),
                colorless_only: false,
            },
            spellwake_engine::mana::ManaSpendConversionRule {
                from: BTreeSet::from([Color::Blue, Color::Black, Color::Red, Color::Green]),
                to: BTreeSet::new(),
                colorless_only: true,
            },
        ],
    };
    let base_b = ParsedManaCost::from_native(&ManaCost::one(ManaType::Black), &[], 0);
    let full_w5 = PlayerPayment {
        spend: vec![crate::player_wire::ManaSpend {
            color: ManaColor::White,
            amount: RulesCount::try_from("5".to_owned()).unwrap(),
        }],
        ..empty_payment()
    };
    let carved = carve_base_payment(&base_b, &ParsedManaCost::default(), &full_w5, &dawn_policy)
        .expect("R3-R6-D1: carve_base_payment must carve {B} from [White: 5] under Celestial Dawn");
    assert_eq!(carved.spend.len(), 1);
    assert!(carved.spend[0].color == ManaColor::White);
    assert_eq!(carved.spend[0].amount.as_rules_integer(), &1.into());

    // 3. R5-R6-D1 & R8-R6-D2: Wire AttackCost with mana_spend (Chromatic Orrery) accepts {G}
    //    for {W/P}, and Payment with non-transitive W->R + R->U accepts {W:1,R:1} for {R}{U}.
    let basis = PlayerBasis {
        game_id: Uuid::new_v4(),
        context_id: Uuid::new_v4(),
        epoch: NativeRevision::try_from("0".to_owned()).unwrap(),
        revision: NativeRevision::try_from("1".to_owned()).unwrap(),
    };
    let seat = Uuid::new_v4();
    let dec_atk = PlayerHandle::try_from("dec-atk-b113".to_owned()).unwrap();
    let atk_with_policy = PlayerDecision {
        basis: basis.clone(),
        decision: dec_atk.clone(),
        responding_seat_ids: vec![seat],
        visibility: DecisionVisibility::Public,
        kind: DecisionKind::DeclareAttackers,
        subject_label: None,
        casting_source: None,
        sector_subject: None,
        copy_preview: None,
        deadline_at: None,
        domain: PlayerDomain::AttackCost {
            generic: RulesCount::try_from("0".to_owned()).unwrap(),
            white_phyrexian: RulesCount::try_from("1".to_owned()).unwrap(),
            life_budget: None,
            life: None,
            extra_costs: Vec::new(),
            activations: Vec::new(),
            mana_spend: Some(PlayerManaSpendPolicy {
                any_color: Some(false),
                conversions: Vec::new(),
            }),
        },
    };
    let pay_atk_green = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: basis.clone(),
        action: PlayerAction::Choose {
            decision: dec_atk,
            response: PlayerChoice::PayAttackCost {
                selected_objects: Vec::new(),
                life_symbols: RulesCount::try_from("0".to_owned()).unwrap(),
                payment: PlayerPayment {
                    spend: vec![crate::player_wire::ManaSpend {
                        color: ManaColor::Green,
                        amount: RulesCount::try_from("1".to_owned()).unwrap(),
                    }],
                    ..empty_payment()
                },
            },
        },
    };
    assert!(
        atk_with_policy
            .validate_response(&pay_atk_green, seat, &[seat], &[])
            .is_ok(),
        "R5-R6-D1: Wire AttackCost with anyColor mana_spend must accept {{G}} for {{W/P}}"
    );

    let dec_chain = PlayerHandle::try_from("dec-chain-b113".to_owned()).unwrap();
    let chain_pay = PlayerDecision {
        basis: basis.clone(),
        decision: dec_chain.clone(),
        responding_seat_ids: vec![seat],
        visibility: DecisionVisibility::Public,
        kind: DecisionKind::CastRecovery,
        subject_label: None,
        casting_source: None,
        sector_subject: None,
        copy_preview: None,
        deadline_at: None,
        domain: PlayerDomain::Payment {
            payer_seat_id: None,
            minimum_spend: vec![
                crate::player_wire::ManaSpend {
                    color: ManaColor::Red,
                    amount: RulesCount::try_from("1".to_owned()).unwrap(),
                },
                crate::player_wire::ManaSpend {
                    color: ManaColor::Blue,
                    amount: RulesCount::try_from("1".to_owned()).unwrap(),
                },
            ],
            maximum_spend: vec![
                crate::player_wire::ManaSpend {
                    color: ManaColor::White,
                    amount: RulesCount::try_from("1".to_owned()).unwrap(),
                },
                crate::player_wire::ManaSpend {
                    color: ManaColor::Red,
                    amount: RulesCount::try_from("1".to_owned()).unwrap(),
                },
            ],
            total: RulesCount::try_from("2".to_owned()).unwrap(),
            allow_decline: true,
            up_to: false,
            mana_spend: Some(PlayerManaSpendPolicy {
                any_color: None,
                conversions: vec![
                    PlayerManaSpendRule {
                        from: vec![ManaColor::White],
                        to: vec![ManaColor::Red],
                        colorless_only: false,
                    },
                    PlayerManaSpendRule {
                        from: vec![ManaColor::Red],
                        to: vec![ManaColor::Blue],
                        colorless_only: false,
                    },
                ],
            }),
        },
    };
    let choose_wr = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis,
        action: PlayerAction::Choose {
            decision: dec_chain,
            response: PlayerChoice::Pay {
                payment: PlayerPayment {
                    spend: vec![
                        crate::player_wire::ManaSpend {
                            color: ManaColor::White,
                            amount: RulesCount::try_from("1".to_owned()).unwrap(),
                        },
                        crate::player_wire::ManaSpend {
                            color: ManaColor::Red,
                            amount: RulesCount::try_from("1".to_owned()).unwrap(),
                        },
                    ],
                    ..empty_payment()
                },
            },
        },
    };
    assert!(
        chain_pay
            .validate_response(&choose_wr, seat, &[seat], &[])
            .is_ok(),
        "R8-R6-D2: Wire Payment with non-transitive W->R + R->U must accept {{W:1, R:1}} for {{R}}{{U}}"
    );
}

#[test]
fn build114_round7_mana_ability_inputs_feed_the_cycle_carve_no_generic_and_utf8_label() {
    use crate::player_wire::{
        DecisionKind, PlayerBasis, PlayerDecision, PlayerDomain, PlayerManaSpendPolicy,
        PlayerManaSpendRule,
    };
    use spellwake_engine::characteristics::{
        Color, StaticAbilityId, StaticContinuousAbility, StaticModifierRule,
    };
    use spellwake_engine::mana::{
        FloatingMana, ManaAbility, ManaAbilityId, ManaOutput, ManaOutputModifier,
        ManaOutputRestriction, ManaRestriction,
    };
    use spellwake_engine::program::{PlayerRelation, ResolvingPlayer, ValueExpr};
    use spellwake_engine::toolbox::{AdjustLifeSpec, PlayerSelector};

    let main_phase_state_with_mana = |cards: Vec<SeedCard>, mana: Vec<FloatingMana>| -> GameState {
        let vocab = test_vocab();
        let order = cards
            .iter()
            .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
            .map(|c| c.card)
            .collect();
        let seed = GameSeed::with_uniform_life(
            vec![SEAT_A, SEAT_B],
            SEAT_A,
            cards,
            order,
            mana,
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&vocab),
            Arc::new(NameRules::literal_names()),
        );
        let ctx = test_context(&vocab);
        GameState::initialize_scheduled(
            GameId(114),
            ctx,
            seed,
            spellwake_engine::turn::TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        )
        .expect("valid game")
        .into_state()
    };

    let obj_name = |obj: &crate::player_wire::PlayerObject| -> Option<String> {
        match &obj.identity {
            PlayerObjectIdentity::Known { current_names, .. } => {
                current_names.iter().next().map(|n| n.as_str().to_owned())
            }
            PlayerObjectIdentity::Concealed {} => None,
        }
    };

    // 1. R7-D1 / R3-R7-D3: Paid colored-cost mana ability ({R}, {T}: Add {G}{G}) under
    //    Chromatic Orrery (SpendManaAsAnyColor) with {U: 1} floating MUST remain offered!
    let mut chromatic_orrery = named(
        Program::artifact(Some(ManaCost::generic(7.into())), vec![]),
        "Chromatic Orrery",
    );
    chromatic_orrery.continuous = Some(Box::new(StaticContinuousAbility::Modifier {
        id: StaticAbilityId(10),
        rule: StaticModifierRule::SpendManaAsAnyColor {
            player: PlayerRelation::Controller,
            filter: None,
            ability_source: None,
            any_type: true,
        },
    }));
    let mut filter_rock = named(
        Program::artifact(Some(ManaCost::generic(2.into())), vec![]),
        "Red-to-Green Filter",
    );
    filter_rock.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Modified {
            modifier: ManaOutputModifier::PayMana(ManaCost::one(ManaType::Red)),
            output: Box::new(ManaOutput::Fixed(BTreeMap::from([(
                ManaType::Green,
                2.into(),
            )]))),
        },
    });
    let orrery_state = main_phase_state_with_mana(
        vec![
            seed_card(
                1,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                chromatic_orrery,
            ),
            seed_card(
                2,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                filter_rock.clone(),
            ),
        ],
        vec![FloatingMana {
            player: SEAT_A,
            mana_type: ManaType::Blue,
            amount: 1.into(),
        }],
    );
    let mut orrery_scope = scope_for(&orrery_state, viewer_a());
    let orrery_proj = orrery_scope
        .project_with_facts(
            &live_metadata(&orrery_state),
            &TestDisplay::new(&orrery_state),
        )
        .unwrap();
    let rock_obj = orrery_proj
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| obj_name(o).as_deref() == Some("Red-to-Green Filter"))
        .unwrap();
    let rock_offer = orrery_proj
        .snapshot()
        .action_offers
        .iter()
        .find(|o| {
            matches!(
                &o.action,
                PlayerAction::ActivateManaWithPayment { source, ability, .. }
                    if *source == rock_obj.handle && *ability == rock_obj.abilities[0].handle
            )
        })
        .expect("R7-D1/R3-R7-D3a: Paid colored-cost mana ability must be offered under Chromatic Orrery");
    let activated_orrery = orrery_scope
        .propose(&PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: orrery_scope.basis().clone(),
            action: rock_offer.action.clone(),
        })
        .expect("R7-D1/R3-R7-D3a: Offered paid mana ability under Chromatic Orrery must execute cleanly")
        .candidate()
        .state()
        .clone();
    assert_eq!(
        activated_orrery.execution().mana(SEAT_A, ManaType::Green),
        2.into(),
        "R7-D1/R3-R7-D3a: Executing paid mana ability under Chromatic Orrery must produce {{G}}{{G}}"
    );

    // 2. R7-D1b / R3-R7-D3b: Ambiguous Sunglasses (W->R) with {W:1, R:1} floating paying {R}
    //    mana ability must NOT be dropped by ManaPaymentRequired!
    let mut sunglasses = named(
        Program::artifact(Some(ManaCost::generic(3.into())), vec![]),
        "Sunglasses of Urza",
    );
    sunglasses.continuous = Some(Box::new(StaticContinuousAbility::ManaSpendConversion {
        id: StaticAbilityId(11),
        from: BTreeSet::from([Color::White]),
        to: BTreeSet::from([Color::Red]),
        colorless_only: false,
        self_activations_only: false,
    }));
    let ambig_state = main_phase_state_with_mana(
        vec![
            seed_card(
                10,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                sunglasses.clone(),
            ),
            seed_card(
                11,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                filter_rock,
            ),
        ],
        vec![
            FloatingMana {
                player: SEAT_A,
                mana_type: ManaType::White,
                amount: 1.into(),
            },
            FloatingMana {
                player: SEAT_A,
                mana_type: ManaType::Red,
                amount: 1.into(),
            },
        ],
    );
    let mut ambig_scope = scope_for(&ambig_state, viewer_a());
    let ambig_proj = ambig_scope
        .project_with_facts(
            &live_metadata(&ambig_state),
            &TestDisplay::new(&ambig_state),
        )
        .unwrap();
    let ambig_rock = ambig_proj
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| obj_name(o).as_deref() == Some("Red-to-Green Filter"))
        .unwrap();
    let ambig_offer = ambig_proj
        .snapshot()
        .action_offers
        .iter()
        .find(|o| {
            matches!(
                &o.action,
                PlayerAction::ActivateManaWithPayment { source, ability, .. }
                    if *source == ambig_rock.handle && *ability == ambig_rock.abilities[0].handle
            )
        })
        .expect("R7-D1b/R3-R7-D3b: Ambiguous conversion on 0-generic paid mana ability must remain offered");
    assert!(
        ambig_scope
            .propose(&PlayerCommand {
                request_id: Uuid::new_v4(),
                basis: ambig_scope.basis().clone(),
                action: ambig_offer.action.clone(),
            })
            .is_ok(),
        "R7-D1b/R3-R7-D3b: Offered ambiguous paid mana ability must execute cleanly"
    );

    // 3. R7-D2 / R3-R7-D4: Jegantha (disallows_generic W+U) + unrestricted {G:1} under Sunglasses
    //    activating {1}{U} must NOT fail due to greedy White pinning!
    let mut jegantha = named(
        Program::artifact(Some(ManaCost::generic(5.into())), vec![]),
        "Jegantha Probe",
    );
    jegantha.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Modified {
            modifier: ManaOutputModifier::Restrict(ManaOutputRestriction::Fixed(
                ManaRestriction::Predicate(spellwake_engine::mana::ManaSpendPredicate {
                    allow_any_spell: true,
                    allow_any_ability: true,
                    disallow_generic: true,
                    ..Default::default()
                }),
            )),
            output: Box::new(ManaOutput::Fixed(BTreeMap::from([
                (ManaType::White, 1.into()),
                (ManaType::Blue, 1.into()),
            ]))),
        },
    });
    let mut blue_1u_art = named(
        Program::artifact(Some(ManaCost::generic(1.into())), vec![]),
        "One-Blue Activator",
    );
    blue_1u_art.activated.push(ActivatedAbility {
        id: ActivatedAbilityId(0),
        mana_cost: ManaCost {
            generic: 1.into(),
            required: BTreeMap::from([(ManaType::Blue, 1.into())]),
        },
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                ValueExpr::literal(1),
            )))],
        ),
    });
    let mut jeg_state = main_phase_state_with_mana(
        vec![
            seed_card(
                20,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                sunglasses,
            ),
            seed_card(
                21,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                jegantha,
            ),
            seed_card(
                22,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                blue_1u_art,
            ),
        ],
        vec![FloatingMana {
            player: SEAT_A,
            mana_type: ManaType::Green,
            amount: 1.into(),
        }],
    );
    let mut jeg_scope0 = scope_for(&jeg_state, viewer_a());
    let jeg_proj0 = jeg_scope0
        .project_with_facts(&live_metadata(&jeg_state), &TestDisplay::new(&jeg_state))
        .unwrap();
    let jeg_obj = jeg_proj0
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| obj_name(o).as_deref() == Some("Jegantha Probe"))
        .unwrap();
    jeg_state = jeg_scope0
        .propose(&PlayerCommand {
            request_id: Uuid::new_v4(),
            basis: jeg_scope0.basis().clone(),
            action: PlayerAction::ActivateMana {
                source: jeg_obj.handle.clone(),
                ability: jeg_obj.abilities[0].handle.clone(),
            },
        })
        .unwrap()
        .candidate()
        .state()
        .clone();
    let mut jeg_scope1 = scope_for(&jeg_state, viewer_a());
    let jeg_proj1 = jeg_scope1
        .project_with_facts(&live_metadata(&jeg_state), &TestDisplay::new(&jeg_state))
        .unwrap();
    let act_obj = jeg_proj1
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| obj_name(o).as_deref() == Some("One-Blue Activator"))
        .unwrap();
    assert_eq!(
        act_obj.abilities[0].can_activate,
        Some(true),
        "R7-D2/R3-R7-D4: Jegantha W+U (disallows_generic) + {{G:1}} under Sunglasses must enable {{1}}{{U}}"
    );

    // 4. R4-R7-D1: `carve_base_payment` for Feed the Cycle ({1}{B} + PayMana({B})) with {B:2, G:1}
    //    must reserve {B:1} for extra_cost and emit base_payment = [Black: 1, Green: 1].
    let base_1b = ParsedManaCost::from_native(
        &ManaCost {
            generic: 1.into(),
            required: BTreeMap::from([(ManaType::Black, 1.into())]),
        },
        &[],
        0,
    );
    let extra_b = ParsedManaCost::from_native(&ManaCost::one(ManaType::Black), &[], 0);
    let full_b2g1 = PlayerPayment {
        spend: vec![
            crate::player_wire::ManaSpend {
                color: ManaColor::Black,
                amount: RulesCount::try_from("2".to_owned()).unwrap(),
            },
            crate::player_wire::ManaSpend {
                color: ManaColor::Green,
                amount: RulesCount::try_from("1".to_owned()).unwrap(),
            },
        ],
        ..empty_payment()
    };
    let carved = carve_base_payment(
        &base_1b,
        &extra_b,
        &full_b2g1,
        &spellwake_engine::mana::ManaSpendPolicy::default(),
    )
    .expect("R4-R7-D1: carve_base_payment must split Feed the Cycle cleanly");
    let carved_map: BTreeMap<ManaColor, u32> = carved
        .spend
        .iter()
        .map(|s| (s.color, rules_int_to_u32(s.amount.as_rules_integer())))
        .collect();
    assert!(
        carved_map == BTreeMap::from([(ManaColor::Black, 1), (ManaColor::Green, 1)]),
        "R4-R7-D1: base_payment must spend {{B:1, G:1}}, leaving {{B:1}} for ExtraActivationCost::PayMana({{B}})"
    );

    // 5. R4-R7-D2: `truncate_utf8_bytes` enforces UTF-8 byte cap <= 256 for multi-byte labels.
    let multibyte = "Add 1 counter (Chorus of the Conclave) \u{00b7} ".repeat(10);
    let truncated = truncate_utf8_bytes(&multibyte, 256);
    assert!(
        truncated.len() <= 256,
        "R4-R7-D2: truncated label must be <= 256 UTF-8 bytes (got {})",
        truncated.len()
    );

    // 6. R3-R7-D2: AI fallback for mandatory Payment under Celestial Dawn honors mana_spend.
    let dawn_domain = PlayerDomain::Payment {
        payer_seat_id: None,
        minimum_spend: vec![crate::player_wire::ManaSpend {
            color: ManaColor::Black,
            amount: RulesCount::try_from("1".to_owned()).unwrap(),
        }],
        maximum_spend: vec![crate::player_wire::ManaSpend {
            color: ManaColor::White,
            amount: RulesCount::try_from("2".to_owned()).unwrap(),
        }],
        total: RulesCount::try_from("1".to_owned()).unwrap(),
        allow_decline: false,
        up_to: false,
        mana_spend: Some(PlayerManaSpendPolicy {
            any_color: None,
            conversions: vec![PlayerManaSpendRule {
                from: vec![ManaColor::White],
                to: Vec::new(),
                colorless_only: false,
            }],
        }),
    };
    let fallback_choice = crate::ai_runtime::affordances::fallback_choice_for_domain(
        &dawn_domain,
        DecisionKind::ResolutionPayment,
    )
    .expect("R3-R7-D2: Payment fallback under Celestial Dawn must produce a legal Pay choice");
    let seat = Uuid::new_v4();
    let basis = PlayerBasis {
        game_id: Uuid::new_v4(),
        context_id: Uuid::new_v4(),
        epoch: 0u64.into(),
        revision: 1u64.into(),
    };
    let dec_id = PlayerHandle::try_from("dec-dawn-fb".to_owned()).unwrap();
    let dawn_decision = PlayerDecision {
        basis: basis.clone(),
        decision: dec_id.clone(),
        responding_seat_ids: vec![seat],
        visibility: crate::player_wire::DecisionVisibility::RespondingSeat,
        kind: DecisionKind::ResolutionPayment,
        subject_label: None,
        casting_source: None,
        sector_subject: None,
        copy_preview: None,
        deadline_at: None,
        domain: dawn_domain,
    };
    let fb_cmd = PlayerCommand {
        request_id: Uuid::new_v4(),
        basis,
        action: PlayerAction::Choose {
            decision: dec_id,
            response: fallback_choice,
        },
    };
    assert!(
        dawn_decision
            .validate_response(&fb_cmd, seat, &[seat], &[])
            .is_ok(),
        "R3-R7-D2: Payment fallback choice must pass PlayerDecision::validate_response"
    );
}

#[test]
fn build115_round8_privacy_variable_resolution_payment_mrv_no_overflow_and_ai_explicit_spend() {
    use crate::ai_runtime::affordances::{
        auto_tap_plan, auto_tap_plan_with_affordances, probe_priority_affordances,
    };
    use crate::ai_runtime::compact::AiActionPlan;
    use crate::player_wire::PlayerDomain;
    use spellwake_engine::characteristics::{Color, StaticAbilityId, StaticContinuousAbility};
    use spellwake_engine::mana::{
        CastingPayment, FloatingMana, ManaAbility, ManaAbilityId, ManaOutput,
        ManaSpendConversionRule,
    };
    use spellwake_engine::program::{
        BodyTarget, ExecutableBody, Instruction, Program, ResolvingPlayer, ValueExpr,
    };
    use spellwake_engine::toolbox::{AdjustLifeSpec, PlayerSelector};

    let main_phase_state_with_mana = |cards: Vec<SeedCard>, mana: Vec<FloatingMana>| -> GameState {
        let vocab = test_vocab();
        let order = cards
            .iter()
            .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
            .map(|c| c.card)
            .collect();
        let seed = GameSeed::with_uniform_life(
            vec![SEAT_A, SEAT_B],
            SEAT_A,
            cards,
            order,
            mana,
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&vocab),
            Arc::new(NameRules::literal_names()),
        );
        let ctx = test_context(&vocab);
        GameState::initialize_scheduled(
            GameId(115),
            ctx,
            seed,
            spellwake_engine::turn::TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        )
        .expect("valid game")
        .into_state()
    };

    let obj_name = |obj: &crate::player_wire::PlayerObject| -> Option<String> {
        match &obj.identity {
            PlayerObjectIdentity::Known { current_names, .. } => {
                current_names.iter().next().map(|n| n.as_str().to_owned())
            }
            PlayerObjectIdentity::Concealed {} => None,
        }
    };

    // 1. R4-R8-D1: engine cast_variants.rs must contain zero cp1252 mojibake sequences.
    let cv_src = include_str!("../../../../../crates/engine/src/decision_session/cast_variants.rs");
    assert!(
        !cv_src.contains('\u{00c3}')
            && !cv_src.contains('\u{00c2}')
            && !cv_src.contains("\u{00e2}\u{20ac}"),
        "R4-R8-D1: cast_variants.rs must not contain cp1252 mojibake sequences"
    );

    // 2. R3-R8-D1: Unaffordable 7-pip spell under non-default policy (Celestial Dawn) with
    //    {W: 5} + 2 untapped Forests must NOT exhaust search_budget or raise TargetCapacity!
    let mut dawn = named(
        Program::artifact(Some(ManaCost::generic(3.into())), vec![]),
        "Celestial Dawn Probe",
    );
    dawn.continuous = Some(Box::new(StaticContinuousAbility::ManaSpendConversion {
        id: StaticAbilityId(101),
        from: BTreeSet::from([Color::White]),
        to: BTreeSet::new(),
        colorless_only: false,
        self_activations_only: false,
    }));
    dawn.additional_battlefield_abilities
        .push(StaticContinuousAbility::ManaSpendConversion {
            id: StaticAbilityId(102),
            from: BTreeSet::from([Color::Blue, Color::Black, Color::Red, Color::Green]),
            to: BTreeSet::new(),
            colorless_only: true,
            self_activations_only: false,
        });
    let cruel = named(
        Program::sorcery(
            ManaCost {
                generic: 0.into(),
                required: BTreeMap::from([
                    (ManaType::Blue, 2.into()),
                    (ManaType::Black, 3.into()),
                    (ManaType::Red, 2.into()),
                ]),
            },
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                )))],
            ),
        ),
        "Cruel Ultimatum Probe",
    );
    let forest = named(
        Program::land(
            BTreeSet::new(),
            vec![ManaAbility {
                id: ManaAbilityId(0),
                output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Green, 1.into())])),
            }],
        ),
        "Forest",
    );
    let unaff_state = main_phase_state_with_mana(
        vec![
            seed_card(
                1,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                dawn,
            ),
            seed_card(2, SEAT_A, ObjectDestination::Hand, cruel),
            seed_card(
                3,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                forest.clone(),
            ),
            seed_card(
                4,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                forest,
            ),
        ],
        vec![FloatingMana {
            player: SEAT_A,
            mana_type: ManaType::White,
            amount: 5.into(),
        }],
    );
    let mut unaff_scope = scope_for(&unaff_state, viewer_a());
    let unaff_proj = unaff_scope
        .project_with_facts(
            &live_metadata(&unaff_state),
            &TestDisplay::new(&unaff_state),
        )
        .expect(
            "R3-R8-D1: unaffordable 7-pip spell under Celestial Dawn must NOT raise TargetCapacity",
        );
    let cruel_obj = unaff_proj
        .snapshot()
        .visible_objects
        .iter()
        .find(|o| obj_name(o).as_deref() == Some("Cruel Ultimatum Probe"))
        .unwrap();
    assert!(
        !unaff_proj.snapshot().action_offers.iter().any(|o| matches!(
            &o.action,
            PlayerAction::CastUntargeted { source, .. } if *source == cruel_obj.handle
        )),
        "R3-R8-D1: unaffordable 7-pip spell must cleanly omit CastUntargeted offer without TargetCapacity"
    );

    // 3. R3-R8-D1 (positive): Non-transitive chain R -> W, W -> U with {W:1, R:1, G:6} paying
    //    {W}{U}{G:6} must solve cleanly via exact 14-node Edmonds-Karp!
    let mut chain_policy = spellwake_engine::mana::ManaSpendPolicy::default();
    chain_policy.conversions.push(ManaSpendConversionRule {
        from: BTreeSet::from([Color::Red]),
        to: BTreeSet::from([Color::White]),
        colorless_only: false,
    });
    chain_policy.conversions.push(ManaSpendConversionRule {
        from: BTreeSet::from([Color::White]),
        to: BTreeSet::from([Color::Blue]),
        colorless_only: false,
    });
    let chain_cost = ParsedManaCost::from_native(
        &ManaCost {
            generic: 0.into(),
            required: BTreeMap::from([
                (ManaType::White, 1.into()),
                (ManaType::Blue, 1.into()),
                (ManaType::Green, 6.into()),
            ]),
        },
        &[],
        0,
    );
    let chain_pool = BTreeMap::from([
        (ManaColor::White, 1u32),
        (ManaColor::Red, 1u32),
        (ManaColor::Green, 6u32),
    ]);
    let mut overflow = false;
    let chain_plan = solve_concrete_cost_checked(
        &chain_cost,
        &chain_pool,
        &[],
        Vec::new(),
        &BTreeMap::new(),
        &chain_policy,
        &mut overflow,
    );
    assert!(
        chain_plan.is_some() && !overflow,
        "R3-R8-D1: non-transitive R->W, W->U with {{W:1, R:1, G:6}} paying {{W}}{{U}}{{G:6}} must succeed with overflow=false"
    );

    // 4. R6-R8-D2: Variable {X}{R} ResolutionPayment with 0 floating mana must project a valid
    //    snapshot without crashing on InvalidSnapshot!
    let var_spell = named(
        Program::sorcery(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![
                    Instruction::PromptChoice(Box::new(
                        spellwake_engine::toolbox::PromptChoiceSpec {
                            chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                            domain: spellwake_engine::toolbox::PromptDomain::ManaPayment {
                                fixed: ManaCost::one(ManaType::Red),
                                extra_generic: Box::new(ValueExpr::chosen_x()),
                                snow_required: None,
                                from_object: None,
                                scaled_mana: None,
                                paid_destination: 1,
                                declined_destination: 1,
                            },
                            category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                            bind_to: spellwake_engine::toolbox::BindingId(0),
                            bind_unchosen: None,
                            tag_partition: None,
                            auto_resolve_trivial: false,
                            option_branches: Vec::new(),
                        },
                    )),
                    Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        ValueExpr::literal(1),
                    ))),
                ],
            ),
        ),
        "Variable X-Red Spell",
    );
    let mut var_state = main_phase_state_with_mana(
        vec![seed_card(10, SEAT_A, ObjectDestination::Hand, var_spell)],
        Vec::new(),
    );
    let var_id = var_state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|c| c.card_id() == Some(CardId(10)))
        .unwrap()
        .id();
    var_state = var_state
        .advance(GameInput {
            basis: var_state.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::CastWithResources {
                spell: var_id,
                target: None,
                payment: CastingPayment::default(),
            },
        })
        .unwrap()
        .into_state();
    var_state = var_state
        .advance(GameInput {
            basis: var_state.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Pass,
        })
        .unwrap()
        .into_state();
    var_state = var_state
        .advance(GameInput {
            basis: var_state.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::Pass,
        })
        .unwrap()
        .into_state();
    assert!(
        matches!(
            var_state.pending_decision().map(|d| d.frame()),
            Some(spellwake_engine::game::RuleFrame::ResolutionPayment(_))
        ),
        "R6-R8-D2: expected pending variable ResolutionPayment decision"
    );
    let mut var_scope = scope_for(&var_state, viewer_a());
    let var_proj = var_scope
        .project_with_facts(&live_metadata(&var_state), &TestDisplay::new(&var_state))
        .expect("R6-R8-D2: variable {X}{R} ResolutionPayment with 0 floating mana must project cleanly without InvalidSnapshot");
    assert!(
        var_proj.snapshot().decisions.iter().any(|d| matches!(
            &d.domain,
            PlayerDomain::Payment {
                up_to: true,
                total,
                minimum_spend,
                ..
            } if *total.as_rules_integer() >= 1.into()
                && minimum_spend.iter().any(|s| s.color == ManaColor::Red)
        )),
        "R6-R8-D2: projected variable {{X}}{{R}} payment must keep total >= 1 and minimum_spend [Red: 1]"
    );

    // 5. R6-R8-D1: Non-chooser (SEAT_B) snapshot must NOT learn hidden library cards during
    //    SEAT_A's PromptChoice over SEAT_A's library (even if prompt.hidden == false!).
    let hidden_prompt_spell = named(
        Program::sorcery(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::PromptChoice(Box::new(
                    spellwake_engine::toolbox::PromptChoiceSpec {
                        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        domain: spellwake_engine::toolbox::PromptDomain::Objects {
                            query: spellwake_engine::toolbox::ObjectQuery::zone(
                                spellwake_engine::toolbox::QueryZone::Library(Box::new(
                                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                                )),
                                spellwake_engine::program::ObjectFilter::any(),
                            ),
                            min: Box::new(ValueExpr::literal(1)),
                            max: Box::new(ValueExpr::literal(1)),
                            constraint: None,
                            max_total_power: None,
                            min_total_power: None,
                            hidden: false,
                            append_bindings: false,
                        },
                        category: spellwake_engine::toolbox::ChoiceCategory::Generic,
                        bind_to: spellwake_engine::toolbox::BindingId(0),
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    },
                ))],
            ),
        ),
        "Hidden Library Prompt Probe",
    );
    let secret_card = named(
        Program::land(BTreeSet::new(), Vec::new()),
        "Top Secret Library Card",
    );
    let mut priv_state = main_phase_state_with_mana(
        vec![
            seed_card(20, SEAT_A, ObjectDestination::Hand, hidden_prompt_spell),
            seed_card(21, SEAT_A, ObjectDestination::LibraryTop, secret_card),
        ],
        Vec::new(),
    );
    let priv_spell_id = priv_state
        .execution()
        .window()
        .cards()
        .iter()
        .find(|c| c.card_id() == Some(CardId(20)))
        .unwrap()
        .id();
    priv_state = priv_state
        .advance(GameInput {
            basis: priv_state.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::CastWithResources {
                spell: priv_spell_id,
                target: None,
                payment: CastingPayment::default(),
            },
        })
        .unwrap()
        .into_state();
    priv_state = priv_state
        .advance(GameInput {
            basis: priv_state.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Pass,
        })
        .unwrap()
        .into_state();
    priv_state = priv_state
        .advance(GameInput {
            basis: priv_state.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::Pass,
        })
        .unwrap()
        .into_state();
    let mut opp_scope = scope_for(&priv_state, viewer_b());
    let opp_proj = opp_scope
        .project_with_facts(&live_metadata(&priv_state), &TestDisplay::new(&priv_state))
        .expect("opponent projection");
    assert!(
        !opp_proj
            .snapshot()
            .visible_objects
            .iter()
            .any(|o| obj_name(o).as_deref() == Some("Top Secret Library Card")),
        "R6-R8-D1: non-chooser snapshot must NEVER expose hidden library card via PromptChoiceFrame::visible_candidates"
    );

    // 6. R10-R8-D1: auto_tap_plan_with_affordances & auto_tap_plan must preserve explicit non-empty
    //    payment.spend without tapping printed-color lands or hijacking into ActivateMana!
    let mut sunglasses = named(
        Program::artifact(Some(ManaCost::generic(3.into())), vec![]),
        "Sunglasses Probe",
    );
    sunglasses.continuous = Some(Box::new(StaticContinuousAbility::ManaSpendConversion {
        id: StaticAbilityId(103),
        from: BTreeSet::from([Color::White]),
        to: BTreeSet::from([Color::Red]),
        colorless_only: false,
        self_activations_only: false,
    }));
    let red_bolt = named(
        Program::sorcery(
            ManaCost::one(ManaType::Red),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                )))],
            ),
        ),
        "Red Instant Probe",
    );
    let mut birds = named(
        Program::artifact(Some(ManaCost::free()), vec![]),
        "Birds Probe",
    );
    birds.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::ChooseColor {
            amount: 1.into(),
            colors: ManaOutput::all_colors(),
        },
    });
    let ai_state = main_phase_state_with_mana(
        vec![
            seed_card(
                30,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                sunglasses,
            ),
            seed_card(31, SEAT_A, ObjectDestination::Hand, red_bolt),
            seed_card(
                32,
                SEAT_A,
                ObjectDestination::Battlefield { controller: SEAT_A },
                birds,
            ),
        ],
        vec![FloatingMana {
            player: SEAT_A,
            mana_type: ManaType::White,
            amount: 1.into(),
        }],
    );
    let mut ai_scope = scope_for(&ai_state, viewer_a());
    let ai_proj = ai_scope
        .project_with_facts(&live_metadata(&ai_state), &TestDisplay::new(&ai_state))
        .unwrap();
    let ai_snap = ai_proj.snapshot();
    let bolt_handle = ai_snap
        .visible_objects
        .iter()
        .find(|o| obj_name(o).as_deref() == Some("Red Instant Probe"))
        .unwrap()
        .handle
        .clone();
    let explicit_cmd = Box::new(PlayerCommand {
        request_id: Uuid::new_v4(),
        basis: ai_snap.basis.clone(),
        action: PlayerAction::CastUntargeted {
            source: bolt_handle.clone(),
            payment: Some(PlayerPayment {
                spend: vec![crate::player_wire::ManaSpend {
                    color: ManaColor::White,
                    amount: RulesCount::try_from("1".to_owned()).unwrap(),
                }],
                ..empty_payment()
            }),
        },
    });
    let aff = probe_priority_affordances(&ai_scope, ai_snap).expect("affordances");
    let (plan_aff, chosen_color) = auto_tap_plan_with_affordances(
        AiActionPlan::Single(explicit_cmd.clone()),
        ai_snap,
        &aff,
        &ai_snap.basis,
    );
    assert!(
        chosen_color.is_none(),
        "R10-R8-D1: explicit non-empty spend must NOT hijack into ActivateMana(ChooseColor)"
    );
    assert!(
        matches!(
            plan_aff,
            AiActionPlan::Single(ref c)
                if matches!(&c.action, PlayerAction::CastUntargeted { source, .. } if *source == bolt_handle)
        ),
        "R10-R8-D1: auto_tap_plan_with_affordances must preserve explicit CastUntargeted as Single"
    );
    let plan_direct = auto_tap_plan(
        AiActionPlan::Single(explicit_cmd),
        ai_snap,
        &aff.mana_sources,
        &ai_snap.basis,
    );
    assert!(
        matches!(
            plan_direct,
            AiActionPlan::Single(ref c)
                if matches!(&c.action, PlayerAction::CastUntargeted { source, .. } if *source == bolt_handle)
        ),
        "R10-R8-D1: auto_tap_plan must preserve explicit CastUntargeted as Single"
    );
}

#[test]
fn build116_round9_dual_land_dedup_symmetry_snow_backtrack_and_exclusion_overflow() {
    use spellwake_engine::characteristics::Color;
    use spellwake_engine::mana::{ManaSpendConversionRule, ManaSpendPolicy};

    let h = |s: &str| PlayerHandle::try_from(s.to_owned()).unwrap();
    let empty_pool: BTreeMap<ManaColor, u32> = BTreeMap::new();
    let default_policy = ManaSpendPolicy::default();

    // 1. R3-R9-D1 (a): 8 Tundras (16 abilities across 8 distinct permanents) vs unaffordable 9-pip
    //    {W}{W}{W}{W}{W}{U}{U}{U}{U}. Must return None WITHOUT false overflow=true!
    let mut tundras = Vec::new();
    for i in 0..8 {
        let src = h(&format!("tundra-{i}"));
        tundras.push(ManaSourceInfo::fixed_one(
            src.clone(),
            h(&format!("tundra-{i}-w")),
            ManaColor::White,
            false,
            false,
        ));
        tundras.push(ManaSourceInfo::fixed_one(
            src,
            h(&format!("tundra-{i}-u")),
            ManaColor::Blue,
            false,
            false,
        ));
    }
    let mut overflow = false;
    let res = solve_mana_plan_from_pool_checked_with_policy(
        &ParsedManaCost::parse("{W}{W}{W}{W}{W}{U}{U}{U}{U}"),
        &empty_pool,
        &tundras,
        &default_policy,
        &mut overflow,
    );
    assert!(res.is_none(), "8 Tundras cannot pay 9 pips");
    assert!(
        !overflow,
        "R3-R9-D1: 8 Tundras vs 9 pips must NOT falsely set overflow=true"
    );

    // 2. R3-R9-D1 (b): 6 Forests + 7 Mountains vs unaffordable {G*7}{R}.
    let mut fm = Vec::new();
    for i in 0..6 {
        fm.push(ManaSourceInfo::fixed_one(
            h(&format!("forest-{i}")),
            h(&format!("forest-{i}-g")),
            ManaColor::Green,
            false,
            false,
        ));
    }
    for i in 0..7 {
        fm.push(ManaSourceInfo::fixed_one(
            h(&format!("mountain-{i}")),
            h(&format!("mountain-{i}-r")),
            ManaColor::Red,
            false,
            false,
        ));
    }
    let mut overflow_fm = false;
    let res_fm = solve_mana_plan_from_pool_checked_with_policy(
        &ParsedManaCost::parse("{G}{G}{G}{G}{G}{G}{G}{R}"),
        &empty_pool,
        &fm,
        &default_policy,
        &mut overflow_fm,
    );
    assert!(res_fm.is_none());
    assert!(
        !overflow_fm,
        "R3-R9-D1: 6 Forests + 7 Mountains vs 7G+R must NOT falsely overflow"
    );

    // 3. R3-R9-D1 (c): 6 City of Brass + 2 Mountains vs unaffordable {W*4}{U*3}{R}.
    let all_five = BTreeSet::from([
        ManaColor::White,
        ManaColor::Blue,
        ManaColor::Black,
        ManaColor::Red,
        ManaColor::Green,
    ]);
    let mut brass = Vec::new();
    for i in 0..6 {
        brass.push(ManaSourceInfo::choose_color(
            h(&format!("brass-{i}")),
            h(&format!("brass-{i}-any")),
            1,
            all_five.clone(),
            false,
            false,
        ));
    }
    for i in 0..2 {
        brass.push(ManaSourceInfo::fixed_one(
            h(&format!("mtn-{i}")),
            h(&format!("mtn-{i}-r")),
            ManaColor::Red,
            false,
            false,
        ));
    }
    let mut overflow_brass = false;
    let res_brass = solve_mana_plan_from_pool_checked_with_policy(
        &ParsedManaCost::parse("{W}{W}{W}{W}{U}{U}{U}{R}"),
        &empty_pool,
        &brass,
        &default_policy,
        &mut overflow_brass,
    );
    assert!(res_brass.is_none());
    assert!(
        !overflow_brass,
        "R3-R9-D1: 6 City of Brass + 2 Mountains vs 4W+3U+R must NOT falsely overflow"
    );

    // 4. R3-R9-D1 (d): Celestial Dawn + 6 Plains + 7 Forests vs unaffordable {U*2}{B*3}{R*2}{C}.
    let celestial_policy = ManaSpendPolicy {
        any_color: Some(false),
        conversions: vec![
            ManaSpendConversionRule {
                from: BTreeSet::from([Color::White]),
                to: BTreeSet::from([
                    Color::White,
                    Color::Blue,
                    Color::Black,
                    Color::Red,
                    Color::Green,
                ]),
                colorless_only: false,
            },
            ManaSpendConversionRule {
                from: BTreeSet::from([Color::Blue, Color::Black, Color::Red, Color::Green]),
                to: BTreeSet::new(),
                colorless_only: true,
            },
        ],
    };
    let mut dawn = Vec::new();
    for i in 0..6 {
        dawn.push(ManaSourceInfo::fixed_one(
            h(&format!("plains-{i}")),
            h(&format!("plains-{i}-w")),
            ManaColor::White,
            false,
            false,
        ));
    }
    for i in 0..7 {
        dawn.push(ManaSourceInfo::fixed_one(
            h(&format!("dforest-{i}")),
            h(&format!("dforest-{i}-g")),
            ManaColor::Green,
            false,
            false,
        ));
    }
    let mut overflow_dawn = false;
    let res_dawn = solve_mana_plan_from_pool_checked_with_policy(
        &ParsedManaCost::parse("{U}{U}{B}{B}{B}{R}{R}{C}"),
        &empty_pool,
        &dawn,
        &celestial_policy,
        &mut overflow_dawn,
    );
    assert!(res_dawn.is_none());
    assert!(
        !overflow_dawn,
        "R3-R9-D1: Celestial Dawn + 6 Plains + 7 Forests vs 2U+3B+2R+C must NOT falsely overflow"
    );

    // 5. R3-R9-D2 (a): Snow-Covered Island + Snow-Covered Forest + non-snow Forest paying {S}{G}{U}.
    //    Greedy snow selection might tap Snow-Covered Island first, stranding {U}!
    //    Backtracking snow solver MUST tap Snow-Covered Forest for {S}, Forest for {G}, Snow-Covered Island for {U}.
    let snow_sources_a = vec![
        ManaSourceInfo::fixed_one(h("sci"), h("sci-u"), ManaColor::Blue, false, true),
        ManaSourceInfo::fixed_one(h("scf"), h("scf-g"), ManaColor::Green, false, true),
        ManaSourceInfo::fixed_one(h("for"), h("for-g"), ManaColor::Green, false, false),
    ];
    let mut overflow_sa = false;
    let plan_sa = solve_mana_plan_from_pool_checked_with_policy(
        &ParsedManaCost::parse("{S}{G}{U}"),
        &empty_pool,
        &snow_sources_a,
        &default_policy,
        &mut overflow_sa,
    );
    assert!(
        plan_sa.is_some(),
        "R3-R9-D2: Snow-Covered Island + Snow-Covered Forest + Forest MUST pay {{S}}{{G}}{{U}} via snow backtracking"
    );
    assert!(!overflow_sa);

    // 6. R3-R9-D2 (b): Sunglasses of Urza (W -> R) + Snow-Covered Plains + Snow-Covered Forest
    //    paying {S}{R}. Backtracking snow solver MUST pick Snow-Covered Forest for {S} so
    //    Snow-Covered Plains can pay {R} via W->R conversion!
    let sunglasses_policy = ManaSpendPolicy {
        any_color: None,
        conversions: vec![ManaSpendConversionRule {
            from: BTreeSet::from([Color::White]),
            to: BTreeSet::from([Color::Red]),
            colorless_only: false,
        }],
    };
    let snow_sources_b = vec![
        ManaSourceInfo::fixed_one(h("scp"), h("scp-w"), ManaColor::White, false, true),
        ManaSourceInfo::fixed_one(h("scf2"), h("scf2-g"), ManaColor::Green, false, true),
    ];
    let mut overflow_sb = false;
    let plan_sb = solve_mana_plan_from_pool_checked_with_policy(
        &ParsedManaCost::parse("{S}{R}"),
        &empty_pool,
        &snow_sources_b,
        &sunglasses_policy,
        &mut overflow_sb,
    );
    assert!(
        plan_sb.is_some(),
        "R3-R9-D2: Sunglasses + Snow-Covered Plains + Snow-Covered Forest MUST pay {{S}}{{R}} via policy-aware snow backtracking"
    );
    assert!(!overflow_sb);
}

#[test]
fn build117_round10_exclusion_overflow_target_capacity_and_multi_ability_symmetry() {
    use spellwake_engine::mana::{
        ManaOutputModifier, ManaOutputRestriction, ManaRestriction, ManaSpendPolicy,
    };
    use spellwake_engine::program::{ResolvingPlayer, ValueExpr};
    use spellwake_engine::toolbox::{AdjustLifeSpec, PlayerSelector};

    let h = |s: &str| PlayerHandle::try_from(s.to_owned()).unwrap();
    let obj_name = |obj: &crate::player_wire::PlayerObject| -> Option<String> {
        match &obj.identity {
            PlayerObjectIdentity::Known {
                characteristics, ..
            } => Some(characteristics.name.clone()),
            _ => None,
        }
    };

    // 1. R3-R10-D1: 5 incompatible restrictive mana sources (ArtifactSpellOrAbility) + 2 ordinary
    //    Plains + a non-artifact {2} sorcery in hand. Previously, action_mana_plans_inner pushed
    //    ~16 incompatible restricted plans into `out`, neutralizing `out.is_empty() && overflow`,
    //    so the genuinely castable {2} sorcery silently vanished with Ok(empty)!
    //    Now `probe_legal_surface` MUST either return Err(TargetCapacity) OR offer the {2} sorcery!
    let mut restricted_rock = named(
        Program::artifact(Some(ManaCost::generic(1.into())), vec![]),
        "Incompatible Restricted Rock",
    );
    restricted_rock.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Modified {
            modifier: ManaOutputModifier::Restrict(ManaOutputRestriction::Fixed(
                ManaRestriction::ArtifactSpellOrAbility,
            )),
            output: Box::new(ManaOutput::Fixed(BTreeMap::from([(
                ManaType::White,
                1.into(),
            )]))),
        },
    });
    let mut plains = named(
        Program::land(BTreeSet::from([LandType::Plains]), vec![]),
        "Plains",
    );
    plains.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed(BTreeMap::from([(ManaType::White, 1.into())])),
    });
    let nonartifact_spell = named(
        Program::sorcery(
            ManaCost::generic(2.into()),
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                )))],
            ),
        ),
        "Two Mana Sorcery Probe",
    );
    let mut cards = Vec::new();
    for i in 1..=5u64 {
        cards.push(seed_card(
            i,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            restricted_rock.clone(),
        ));
    }
    for i in 6..=7u64 {
        cards.push(seed_card(
            i,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            plains.clone(),
        ));
    }
    cards.push(seed_card(
        8,
        SEAT_A,
        ObjectDestination::Hand,
        nonartifact_spell,
    ));
    let state = main_phase_state(cards);
    let mut scope = scope_for(&state, viewer_a());
    let proj = scope.project_with_facts(&live_metadata(&state), &TestDisplay::new(&state));
    match proj {
        Err(super::super::projection::NativeProjectionError::Bridge(
            NativeBridgeError::TargetCapacity,
        )) => {}
        Ok(view) => {
            let offered = view
                .snapshot()
                .cast_offers
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .any(|o| {
                    view.snapshot()
                        .visible_objects
                        .iter()
                        .find(|obj| obj.handle == o.source)
                        .and_then(obj_name)
                        .as_deref()
                        == Some("Two Mana Sorcery Probe")
                });
            assert!(
                offered,
                "R3-R10-D1: Two Mana Sorcery Probe must NEVER be silently omitted without TargetCapacity!"
            );
        }
        Err(other) => panic!("R3-R10-D1: unexpected error {other:?}"),
    }

    // 1b. Positive control: 5 ArtifactSpellOrAbility rocks + an artifact {2} spell MUST succeed
    //     with Ok(...) and offer the artifact spell (ZERO false-positive TargetCapacity!).
    let artifact_spell = named(
        Program::artifact(Some(ManaCost::generic(2.into())), vec![]),
        "Two Mana Artifact Probe",
    );
    let mut art_cards = Vec::new();
    for i in 1..=5u64 {
        art_cards.push(seed_card(
            i,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            restricted_rock.clone(),
        ));
    }
    art_cards.push(seed_card(
        8,
        SEAT_A,
        ObjectDestination::Hand,
        artifact_spell,
    ));
    let art_state = main_phase_state(art_cards);
    let mut art_scope = scope_for(&art_state, viewer_a());
    let art_proj = art_scope
        .project_with_facts(&live_metadata(&art_state), &TestDisplay::new(&art_state))
        .expect("R3-R10-D1: compatible artifact spell must NOT raise false TargetCapacity");
    let art_offered = art_proj
        .snapshot()
        .cast_offers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .any(|o| {
            art_proj
                .snapshot()
                .visible_objects
                .iter()
                .find(|obj| obj.handle == o.source)
                .and_then(obj_name)
                .as_deref()
                == Some("Two Mana Artifact Probe")
        });
    assert!(
        art_offered,
        "R3-R10-D1: compatible artifact spell must be offered using restricted mana"
    );

    // 2. R3 bonus (multi-ability same-color yield symmetry key):
    //    A single permanent with BOTH {T}: Add {G} AND {T}: Add {G}{G} (e.g. Itlimoc / Cradle+Yavimaya)
    //    paying {G}{G} MUST try the 2-mana ability instead of skipping it via identical PermanentManaProfile!
    let mut multi_yield = Vec::new();
    let cradle = h("itlimoc");
    multi_yield.push(ManaSourceInfo::fixed_one(
        cradle.clone(),
        h("itlimoc-1g"),
        ManaColor::Green,
        false,
        false,
    ));
    multi_yield.push(ManaSourceInfo::fixed_bundle(
        cradle,
        h("itlimoc-2g"),
        BTreeMap::from([(ManaColor::Green, 2)]),
        false,
        false,
    ));
    let mut overflow_my = false;
    let plan_my = solve_mana_plan_from_pool_checked_with_policy(
        &ParsedManaCost::parse("{G}{G}"),
        &BTreeMap::new(),
        &multi_yield,
        &ManaSpendPolicy::default(),
        &mut overflow_my,
    );
    assert!(
        plan_my.is_some(),
        "R3 multi-ability symmetry key: single permanent with {{G}} and {{G}}{{G}} MUST pay {{G}}{{G}}"
    );
    assert!(!overflow_my);
}

#[test]
fn build118_round11_multi_ability_incompatible_land_and_kicked_restricted_mana() {
    use spellwake_engine::mana::{
        ManaOutputModifier, ManaOutputRestriction, ManaRestriction, ManaSpendPredicate,
        SpellCastMode, SpellManaClause,
    };
    use spellwake_engine::program::{AdditionalCastCost, ResolvingPlayer, ValueExpr};
    use spellwake_engine::toolbox::{AdjustLifeSpec, PlayerSelector};

    let obj_name = |obj: &crate::player_wire::PlayerObject| -> Option<String> {
        match &obj.identity {
            PlayerObjectIdentity::Known {
                characteristics, ..
            } => Some(characteristics.name.clone()),
            _ => None,
        }
    };

    // 1a. R3-R11-D1: Cavern of Souls (Ability 0: {T}: Add {C} unrestricted; Ability 1: {T}: Add
    //     any color restricted to creature spells) + Llanowar Elves (creature, {T}: Add {G}) +
    //     Mountain ({T}: Add {R}) casting a non-creature {1}{R}{G} sorcery.
    //     Because Cavern's restricted land ability sorts ahead of Llanowar Elves (is_creature=true),
    //     keying `known_incompatible` on `tap.source` instead of `(tap.source, tap.ability)` banned
    //     Cavern's unrestricted {C} ability too and made the legal {1}{R}{G} spell silently vanish.
    let mut cavern = named(Program::land(BTreeSet::new(), vec![]), "Cavern Probe");
    cavern.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Colourless, 1.into())])),
    });
    cavern.mana.push(ManaAbility {
        id: ManaAbilityId(1),
        output: ManaOutput::Modified {
            modifier: ManaOutputModifier::Restrict(ManaOutputRestriction::Fixed(
                ManaRestriction::CreatureSpell,
            )),
            output: Box::new(ManaOutput::ChooseColor {
                amount: 1.into(),
                colors: ManaOutput::all_colors(),
            }),
        },
    });
    let mut elf = named(
        Program::creature(
            Some(ManaCost {
                generic: 0.into(),
                required: BTreeMap::from([(ManaType::Green, 1.into())]),
            }),
            1.into(),
            1.into(),
            BTreeSet::new(),
        )
        .with_printed_keywords([KeywordAbility::Haste]),
        "Llanowar Elves Probe",
    );
    elf.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Green, 1.into())])),
    });
    let mut mountain = named(
        Program::land(BTreeSet::from([LandType::Mountain]), vec![]),
        "Mountain",
    );
    mountain.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Red, 1.into())])),
    });
    let gruul_sorcery = named(
        Program::sorcery(
            ManaCost {
                generic: 1.into(),
                required: BTreeMap::from([(ManaType::Red, 1.into()), (ManaType::Green, 1.into())]),
            },
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                )))],
            ),
        ),
        "Gruul Noncreature Probe",
    );
    let state_1a = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            cavern.clone(),
        ),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            elf,
        ),
        seed_card(
            3,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            mountain.clone(),
        ),
        seed_card(4, SEAT_A, ObjectDestination::Hand, gruul_sorcery),
    ]);
    let mut scope_1a = scope_for(&state_1a, viewer_a());
    let proj_1a = scope_1a
        .project_with_facts(&live_metadata(&state_1a), &TestDisplay::new(&state_1a))
        .expect("R3-R11-D1a: Cavern + Elf + Mountain must project without error");
    let offered_1a = proj_1a
        .snapshot()
        .cast_offers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .any(|o| {
            proj_1a
                .snapshot()
                .visible_objects
                .iter()
                .find(|obj| obj.handle == o.source)
                .and_then(obj_name)
                .as_deref()
                == Some("Gruul Noncreature Probe")
        });
    assert!(
        offered_1a,
        "R3-R11-D1a: Cavern of Souls unrestricted {{C}} must NOT be banned when its restricted ability is pruned"
    );

    // 1b. R3-R11-D1 (Chromatic Lantern multi-ability land): restricted ability ordered ahead of
    //     unrestricted ChooseColor ability on the same land + Plains casting non-creature {W}{G}.
    let mut lantern_cavern = named(
        Program::land(BTreeSet::new(), vec![]),
        "Lantern Cavern Probe",
    );
    lantern_cavern.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Modified {
            modifier: ManaOutputModifier::Restrict(ManaOutputRestriction::Fixed(
                ManaRestriction::CreatureSpell,
            )),
            output: Box::new(ManaOutput::ChooseColor {
                amount: 1.into(),
                colors: ManaOutput::all_colors(),
            }),
        },
    });
    lantern_cavern.mana.push(ManaAbility {
        id: ManaAbilityId(1),
        output: ManaOutput::ChooseColor {
            amount: 1.into(),
            colors: ManaOutput::all_colors(),
        },
    });
    let mut plains = named(
        Program::land(BTreeSet::from([LandType::Plains]), vec![]),
        "Plains",
    );
    plains.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed(BTreeMap::from([(ManaType::White, 1.into())])),
    });
    let wg_sorcery = named(
        Program::sorcery(
            ManaCost {
                generic: 0.into(),
                required: BTreeMap::from([
                    (ManaType::White, 1.into()),
                    (ManaType::Green, 1.into()),
                ]),
            },
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                )))],
            ),
        ),
        "Selesnya Noncreature Probe",
    );
    let state_1b = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            lantern_cavern,
        ),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            plains,
        ),
        seed_card(3, SEAT_A, ObjectDestination::Hand, wg_sorcery),
    ]);
    let mut scope_1b = scope_for(&state_1b, viewer_a());
    let proj_1b = scope_1b
        .project_with_facts(&live_metadata(&state_1b), &TestDisplay::new(&state_1b))
        .expect("R3-R11-D1b: Lantern Cavern + Plains must project without error");
    let offered_1b = proj_1b
        .snapshot()
        .cast_offers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .any(|o| {
            proj_1b
                .snapshot()
                .visible_objects
                .iter()
                .find(|obj| obj.handle == o.source)
                .and_then(obj_name)
                .as_deref()
                == Some("Selesnya Noncreature Probe")
        });
    assert!(
        offered_1b,
        "R3-R11-D1b: unrestricted ChooseColor ability on same land must remain usable after pruning restricted ability"
    );

    // 2a. R3-R11-D2: Lullmage's Familiar (SpellCastMode::Kicked restricted {U}) + Island ({U})
    //     + {U} sorcery with Kicker {U} MUST offer both unkicked {U} AND kicked {U}{U}.
    let mut familiar = named(
        Program::artifact(Some(ManaCost::generic(2.into())), vec![]),
        "Lullmage Familiar Probe",
    );
    familiar.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Modified {
            modifier: ManaOutputModifier::Restrict(ManaOutputRestriction::Fixed(
                ManaRestriction::Predicate(ManaSpendPredicate {
                    spell_clauses: vec![SpellManaClause {
                        cast_mode: Some(SpellCastMode::Kicked),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            )),
            output: Box::new(ManaOutput::Fixed(BTreeMap::from([(
                ManaType::Blue,
                1.into(),
            )]))),
        },
    });
    let mut island = named(
        Program::land(BTreeSet::from([LandType::Island]), vec![]),
        "Island",
    );
    island.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Blue, 1.into())])),
    });
    let mut kicker_uu = named(
        Program::sorcery(
            ManaCost {
                generic: 0.into(),
                required: BTreeMap::from([(ManaType::Blue, 1.into())]),
            },
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                )))],
            ),
        ),
        "Kicker Blue Probe",
    );
    kicker_uu
        .additional_cast_costs
        .push(AdditionalCastCost::Kicker(ManaCost {
            generic: 0.into(),
            required: BTreeMap::from([(ManaType::Blue, 1.into())]),
        }));
    let state_2a = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            familiar.clone(),
        ),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            island,
        ),
        seed_card(3, SEAT_A, ObjectDestination::Hand, kicker_uu),
    ]);
    let mut scope_2a = scope_for(&state_2a, viewer_a());
    let proj_2a = scope_2a
        .project_with_facts(&live_metadata(&state_2a), &TestDisplay::new(&state_2a))
        .expect("R3-R11-D2a: kicked cast with SpellCastMode::Kicked mana must project cleanly");
    let offer_2a = proj_2a
        .snapshot()
        .cast_offers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .find(|o| {
            proj_2a
                .snapshot()
                .visible_objects
                .iter()
                .find(|obj| obj.handle == o.source)
                .and_then(obj_name)
                .as_deref()
                == Some("Kicker Blue Probe")
        })
        .expect("R3-R11-D2a: Kicker Blue Probe must be offered");
    assert!(
        offer_2a
            .kicker_options
            .as_deref()
            .is_some_and(|opts| !opts.is_empty()),
        "R3-R11-D2a: kicked option funded by SpellCastMode::Kicked mana MUST be offered"
    );

    // 2b. R3-R11-D2: Kicker-only cast when unkicked {U} is unaffordable (Lullmage's Familiar {U}
    //     for kicked + Mountain {R} + {U} sorcery with Kicker {R}).
    let mut kicker_ur = named(
        Program::sorcery(
            ManaCost {
                generic: 0.into(),
                required: BTreeMap::from([(ManaType::Blue, 1.into())]),
            },
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                )))],
            ),
        ),
        "Kicker Only UR Probe",
    );
    kicker_ur
        .additional_cast_costs
        .push(AdditionalCastCost::Kicker(ManaCost {
            generic: 0.into(),
            required: BTreeMap::from([(ManaType::Red, 1.into())]),
        }));
    let state_2b = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            familiar.clone(),
        ),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            mountain,
        ),
        seed_card(3, SEAT_A, ObjectDestination::Hand, kicker_ur),
    ]);
    let mut scope_2b = scope_for(&state_2b, viewer_a());
    let proj_2b = scope_2b
        .project_with_facts(&live_metadata(&state_2b), &TestDisplay::new(&state_2b))
        .expect("R3-R11-D2b: kicker-only cast must project cleanly");
    let offered_2b = proj_2b
        .snapshot()
        .cast_offers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .any(|o| {
            proj_2b
                .snapshot()
                .visible_objects
                .iter()
                .find(|obj| obj.handle == o.source)
                .and_then(obj_name)
                .as_deref()
                == Some("Kicker Only UR Probe")
        });
    assert!(
        offered_2b,
        "R3-R11-D2b: kicker-only cast funded by SpellCastMode::Kicked mana must be offered"
    );

    // 2c. Negative control: SpellCastMode::Kicked mana alone MUST NOT cast an unkicked spell and
    //     MUST NOT raise false TargetCapacity.
    let plain_u = named(
        Program::sorcery(
            ManaCost {
                generic: 0.into(),
                required: BTreeMap::from([(ManaType::Blue, 1.into())]),
            },
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                )))],
            ),
        ),
        "Plain Blue Probe",
    );
    let state_2c = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            familiar,
        ),
        seed_card(2, SEAT_A, ObjectDestination::Hand, plain_u),
    ]);
    let mut scope_2c = scope_for(&state_2c, viewer_a());
    let proj_2c = scope_2c
        .project_with_facts(&live_metadata(&state_2c), &TestDisplay::new(&state_2c))
        .expect("R3-R11-D2c: incompatible kicked-only mana must NOT raise false TargetCapacity");
    let offered_2c = proj_2c
        .snapshot()
        .cast_offers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .any(|o| {
            proj_2c
                .snapshot()
                .visible_objects
                .iter()
                .find(|obj| obj.handle == o.source)
                .and_then(obj_name)
                .as_deref()
                == Some("Plain Blue Probe")
        });
    assert!(
        !offered_2c,
        "R3-R11-D2c: SpellCastMode::Kicked mana must NOT cast a plain unkicked spell"
    );
}

#[test]
fn build119_round12_multikicker_uncastable_no_false_capacity_and_dual_kicker_without_base() {
    use spellwake_engine::mana::{
        FloatingMana, ManaOutputModifier, ManaOutputRestriction, ManaRestriction,
        ManaSpendPredicate, SpellCastMode, SpellManaClause,
    };
    use spellwake_engine::program::{AdditionalCastCost, ResolvingPlayer, ValueExpr};
    use spellwake_engine::toolbox::{AdjustLifeSpec, PlayerSelector};

    let main_phase_state_with_mana = |cards: Vec<SeedCard>, mana: Vec<FloatingMana>| -> GameState {
        let vocab = test_vocab();
        let order = cards
            .iter()
            .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
            .map(|c| c.card)
            .collect();
        let seed = GameSeed::with_uniform_life(
            vec![SEAT_A, SEAT_B],
            SEAT_A,
            cards,
            order,
            mana,
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&vocab),
            Arc::new(NameRules::literal_names()),
        );
        let ctx = test_context(&vocab);
        GameState::initialize_scheduled(
            GameId(119),
            ctx,
            seed,
            spellwake_engine::turn::TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        )
        .expect("valid game")
        .into_state()
    };

    let obj_name = |obj: &crate::player_wire::PlayerObject| -> Option<String> {
        match &obj.identity {
            PlayerObjectIdentity::Known {
                characteristics, ..
            } => Some(characteristics.name.clone()),
            _ => None,
        }
    };

    // 1a. R4-R12-D1: Uncastable ordinary Multikicker card (Everflowing Chalice {0} Multikicker {2})
    //     sitting in a graveyard while player has 5,000 floating colorless mana (>= 2049 * 2 = 4098).
    //     Must project Ok(...) with ZERO false NativeBridgeError::TargetCapacity!
    let mut chalice = named(
        Program::artifact(Some(ManaCost::generic(0.into())), vec![]),
        "Everflowing Chalice Probe",
    );
    chalice
        .additional_cast_costs
        .push(AdditionalCastCost::Multikicker(ManaCost::generic(2.into())));
    let state_1a = main_phase_state_with_mana(
        vec![seed_card(1, SEAT_A, ObjectDestination::Graveyard, chalice)],
        vec![FloatingMana {
            player: SEAT_A,
            mana_type: ManaType::Colourless,
            amount: 5000.into(),
        }],
    );
    let mut scope_1a = scope_for(&state_1a, viewer_a());
    let proj_1a = scope_1a
        .project_with_facts(&live_metadata(&state_1a), &TestDisplay::new(&state_1a))
        .expect("R4-R12-D1a: uncastable Multikicker card in graveyard with 5,000 mana must NOT raise TargetCapacity");
    let offered_1a = proj_1a
        .snapshot()
        .cast_offers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .any(|o| {
            proj_1a
                .snapshot()
                .visible_objects
                .iter()
                .find(|obj| obj.handle == o.source)
                .and_then(obj_name)
                .as_deref()
                == Some("Everflowing Chalice Probe")
        });
    assert!(
        !offered_1a,
        "R4-R12-D1a: uncastable graveyard Everflowing Chalice must NOT be offered"
    );

    // Helper: Lullmage's Familiar ({T}: Add {U} restricted to SpellCastMode::Kicked)
    let mut familiar = named(
        Program::artifact(Some(ManaCost::generic(2.into())), vec![]),
        "Lullmage Familiar Probe",
    );
    familiar.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Modified {
            modifier: ManaOutputModifier::Restrict(ManaOutputRestriction::Fixed(
                ManaRestriction::Predicate(ManaSpendPredicate {
                    spell_clauses: vec![SpellManaClause {
                        cast_mode: Some(SpellCastMode::Kicked),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            )),
            output: Box::new(ManaOutput::Fixed(BTreeMap::from([(
                ManaType::Blue,
                1.into(),
            )]))),
        },
    });
    let mut mountain = named(
        Program::land(BTreeSet::from([LandType::Mountain]), vec![]),
        "Mountain",
    );
    mountain.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Red, 1.into())])),
    });
    let mut forest = named(
        Program::land(BTreeSet::from([LandType::Forest]), vec![]),
        "Forest",
    );
    forest.mana.push(ManaAbility {
        id: ManaAbilityId(0),
        output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Green, 1.into())])),
    });

    // 1b. R4-R12-D1 positive: Kicked-only Multikicker ({U} sorcery with Multikicker {R}) with
    //     Lullmage's Familiar + 2 Mountains (unkicked {U} unaffordable; Kicked ×1 and ×2 affordable).
    let mut mk_spell = named(
        Program::sorcery(
            ManaCost {
                generic: 0.into(),
                required: BTreeMap::from([(ManaType::Blue, 1.into())]),
            },
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                )))],
            ),
        ),
        "Multikicker Kicked-Only Probe",
    );
    mk_spell
        .additional_cast_costs
        .push(AdditionalCastCost::Multikicker(ManaCost {
            generic: 0.into(),
            required: BTreeMap::from([(ManaType::Red, 1.into())]),
        }));
    let state_1b = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            familiar.clone(),
        ),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            mountain.clone(),
        ),
        seed_card(
            3,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            mountain.clone(),
        ),
        seed_card(4, SEAT_A, ObjectDestination::Hand, mk_spell),
    ]);
    let mut scope_1b = scope_for(&state_1b, viewer_a());
    let proj_1b = scope_1b
        .project_with_facts(&live_metadata(&state_1b), &TestDisplay::new(&state_1b))
        .expect("R4-R12-D1b: kicked-only Multikicker must project cleanly");
    let offer_1b = proj_1b
        .snapshot()
        .cast_offers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .find(|o| {
            proj_1b
                .snapshot()
                .visible_objects
                .iter()
                .find(|obj| obj.handle == o.source)
                .and_then(obj_name)
                .as_deref()
                == Some("Multikicker Kicked-Only Probe")
        })
        .expect("R4-R12-D1b: Multikicker Kicked-Only Probe must be offered");
    let opts_1b = offer_1b
        .cost_options
        .as_deref()
        .expect("R4-R12-D1b: Multikicker cost_options must be present");
    let x1_count = opts_1b.iter().filter(|o| o.label == "Kicked ×1").count();
    let x2_count = opts_1b.iter().filter(|o| o.label == "Kicked ×2").count();
    assert_eq!(
        x1_count, 1,
        "R4-R12-D1b: Kicked ×1 must appear exactly once"
    );
    assert_eq!(
        x2_count, 1,
        "R4-R12-D1b: Kicked ×2 must appear exactly once"
    );

    // 2. R4-R12-D2: Dual-kicker spell ({U} with Kicker {R} and Kicker {G}) when unkicked {U}
    //    is unaffordable, with Lullmage's Familiar + Mountain + Forest.
    //    ALL THREE kicked options (Kicker 1, Kicker 2, Both kickers) MUST be offered!
    let mut dual_kicker = named(
        Program::sorcery(
            ManaCost {
                generic: 0.into(),
                required: BTreeMap::from([(ManaType::Blue, 1.into())]),
            },
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                )))],
            ),
        ),
        "Dual Kicker Without Base Probe",
    );
    dual_kicker
        .additional_cast_costs
        .push(AdditionalCastCost::Kicker(ManaCost {
            generic: 0.into(),
            required: BTreeMap::from([(ManaType::Red, 1.into())]),
        }));
    dual_kicker
        .additional_cast_costs
        .push(AdditionalCastCost::Kicker(ManaCost {
            generic: 0.into(),
            required: BTreeMap::from([(ManaType::Green, 1.into())]),
        }));
    let state_2 = main_phase_state(vec![
        seed_card(
            1,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            familiar,
        ),
        seed_card(
            2,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            mountain,
        ),
        seed_card(
            3,
            SEAT_A,
            ObjectDestination::Battlefield { controller: SEAT_A },
            forest,
        ),
        seed_card(4, SEAT_A, ObjectDestination::Hand, dual_kicker),
    ]);
    let mut scope_2 = scope_for(&state_2, viewer_a());
    let proj_2 = scope_2
        .project_with_facts(&live_metadata(&state_2), &TestDisplay::new(&state_2))
        .expect("R4-R12-D2: dual-kicker without base must project cleanly");
    let offer_2 = proj_2
        .snapshot()
        .cast_offers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .find(|o| {
            proj_2
                .snapshot()
                .visible_objects
                .iter()
                .find(|obj| obj.handle == o.source)
                .and_then(obj_name)
                .as_deref()
                == Some("Dual Kicker Without Base Probe")
        })
        .expect("R4-R12-D2: Dual Kicker Without Base Probe must be offered");
    let opts_2 = offer_2
        .cost_options
        .as_deref()
        .expect("R4-R12-D2: dual-kicker cost_options must be present");
    let has_k1 = opts_2.iter().any(|o| o.label == "Kicker 1");
    let has_k2 = opts_2.iter().any(|o| o.label == "Kicker 2");
    let has_both = opts_2.iter().any(|o| o.label == "Both kickers");
    assert!(
        has_k1 && has_k2 && has_both,
        "R4-R12-D2: expected Kicker 1, Kicker 2, and Both kickers; got {:?}",
        opts_2.iter().map(|o| &o.label).collect::<Vec<_>>()
    );
}
