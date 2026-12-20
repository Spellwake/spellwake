use super::*;
use crate::{
    ai_runtime::{
        PriorityAffordances, auto_tap_plan, compact::AiActionPlan, probe_priority_affordances,
    },
    player_wire::{
        PlayerBasis, PlayerCharacteristics, PlayerCommand, PlayerHandle, PlayerObjectIdentity,
        PlayerSeatView, PlayerSnapshot, RulesCount,
    },
};
use spellwake_contracts::{
    creature_types::CreatureTypeVocabulary,
    names::{EnglishCardName, NameRules, ObjectNames},
};
use spellwake_engine::{
    activated::{ActivatedAbility, ActivatedAbilityId, SourceCost},
    characteristics::KeywordAbility,
    combat::CombatRules,
    effects::{Program, SeedCard},
    game::{GameContext, GameId, GameState},
    land::LandType,
    mana::{ManaAbility, ManaAbilityId, ManaCost, ManaOutput, ManaType},
    object_identity::{CardId, ObjectDestination},
    occurrence::{ExecutionBindings, WaitingInstance},
    priority::SeatId,
    program::{BodyTarget, CardType, ExecutableBody, ExileAction, Instruction},
    setup::GameSeed,
    stack_window::StackEntry,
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
        20.into(),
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
    let direct = probe_priority_affordances(&scope, projected.snapshot());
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
    assert_eq!((division.total, division.maximum), (2, 2));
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
    let after = propose_single(&scope, &surface.land_plays[0].action)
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
        card.continuous = Some(StaticContinuousAbility::Companion {
            id: StaticAbilityId(1),
            constraint: CompanionConstraint::NonlandDistinctNames,
        });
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
    assert!(offer.target_plans.iter().any(|p| p[0].is_empty()));
    assert_eq!(
        offer
            .target_plans
            .iter()
            .filter(|p| p[0].len() == 1)
            .count(),
        2
    );
    let pairs = offer
        .target_plans
        .iter()
        .filter(|p| p[0].len() == 2)
        .collect::<Vec<_>>();
    assert_eq!(pairs.len(), 2);
    assert!(pairs[0][0][0] != pairs[0][0][1]);
    assert!(pairs[0][0].iter().eq(pairs[1][0].iter().rev()));
    assert_eq!(offer.target_plans.len(), 5);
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
        .map(|i| PlayerTarget::Object {
            handle: handle(&format!("object-{i}")),
        })
        .collect();
    let plans = activation_plans(vec![(0, 10, targets.clone()), (1, 1, targets.clone())]);
    assert!(plans.len() <= 256);
    for n in 0..=10 {
        assert!(plans.iter().any(|p| p[0].len() == n && p[1].len() == 1));
    }
    for t in &targets {
        assert!(plans.iter().any(|p| p[1].contains(t)));
    }
    let exact = spell_plans(vec![(6, 6, targets)]);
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
    use spellwake_content::{CatalogFace, InventoryCard};
    use spellwake_engine::mana::FloatingMana;
    let vocab = test_vocab();
    let actor = SeatId(0);
    let text = "Destroy six target creatures.";
    let name = "Hex";
    let cost = "{4}{B}{B}";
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
        (2..14).map(CardId).collect(),
        vec![FloatingMana {
            player: actor,
            mana_type: ManaType::Black,
            amount: 6.into(),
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
    assert_eq!(targets.len(), 12);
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
    let slots = offer.slots.as_ref().expect("independent domain");
    assert_eq!(slots.len(), 6);
    assert!(slots.iter().all(|s| s.group == Some(0)
        && s.tuples.is_empty()
        && s.targets.len() == 12
        && targets.iter().all(|t| s.targets.contains(t))));
    targets.clone_from(&slots[0].targets);
    let mut accepted = Vec::new();
    for mask in (0u16..4096).filter(|m| m.count_ones() == 6) {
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
        if mask == 0xaaa {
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
    assert_eq!(accepted.len(), 924);
    assert!(accepted.contains(&0xaaa));
    assert!(attempt(targets[..5].to_vec()).is_err());
    let mut duplicate = targets[..6].to_vec();
    duplicate[5] = duplicate[0].clone();
    assert!(attempt(duplicate).is_err());
    assert_eq!(state.execution().mana(actor, ManaType::Black), 6.into());
    if let Some(path) = std::env::var_os("SPELLWAKE_TARGET_COVERAGE_OUTPUT") {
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
