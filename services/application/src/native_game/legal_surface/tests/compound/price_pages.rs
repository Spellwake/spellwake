//! End-to-end cast price pagination regressions: late-only witnesses, empty
//! intermediate pages, modifier/side/multikicker/remove-counter routes,
//! price-scoped targeting, AI consumers, and joined wire exports.
use super::*;
use crate::native_game::legal_surface::prices;
use crate::player_wire::PlayerCastCostOption;

fn collect_price_pages(
    surface: &LegalActionSurface,
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    source: &PlayerHandle,
) -> (Vec<serde_json::Value>, Vec<PlayerCastCostOption>) {
    let mut cursor: Option<prices::Position> = None;
    let mut pages = Vec::new();
    let mut options = Vec::new();
    let mut seen_ids = BTreeSet::new();
    loop {
        let resolved = prices::resolve(surface, scope, snapshot, source, cursor.as_ref())
            .expect("price page resolve")
            .expect("active price query");
        let page = &resolved.page;
        for option in &page.options {
            assert!(
                seen_ids.insert(option.id.clone()),
                "duplicate price id {}",
                option.id
            );
            options.push(option.clone());
        }
        pages.push(serde_json::json!({
            "basis": snapshot.basis,
            "viewerSeatId": snapshot.viewer_seat_id,
            "source": source,
            "from": cursor,
            "options": page.options,
            "cursor": page.cursor,
        }));
        assert!(
            page.cursor.is_none() || page.cursor != cursor,
            "price cursor must strictly advance"
        );
        cursor.clone_from(&page.cursor);
        if cursor.is_none() {
            break;
        }
    }
    (pages, options)
}

#[test]
fn price_pages_cover_adventure_x_beyond_first_page_and_reject_forged_cursors() {
    let spell = compile(vec![
        face(
            "Traveller",
            "Creature — Elf",
            "{4}{G}",
            "",
            Some(("2", "2")),
        ),
        face(
            "Journey",
            "Sorcery — Adventure",
            "{X}{B}",
            "Each opponent loses X life.",
            None,
        ),
    ]);
    let (state, display) = fixture(
        vec![seed_card(1, SEAT_A, ObjectDestination::Hand, spell)],
        &[(ManaType::Black, 75)],
        SEAT_A,
    );
    let mut scope = scope_for(&state, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let snapshot = view.snapshot();
    let surface = view.legal_surface().unwrap();
    let offer = &snapshot.cast_offers.as_ref().unwrap()[0];
    assert!(offer.has_more_prices);
    let initial = offer.cost_options.as_ref().unwrap();
    assert_eq!(initial.len(), 64);

    let (pages, paged) = collect_price_pages(surface, &scope, snapshot, &offer.source);
    assert!(!pages.is_empty());
    let all: Vec<_> = initial.iter().chain(&paged).collect();
    let xs: Vec<u32> = all.iter().filter_map(|p| p.x).collect();
    assert_eq!(xs, (0..=74).collect::<Vec<_>>());

    // Execute the late paged option (X = 74) and verify actual game outcome.
    let last = paged.iter().find(|p| p.x == Some(74)).unwrap();
    let accepted = propose_single(&scope, &cast(&offer.source, last)).unwrap();
    let done = resolve(accepted.candidate().state());
    assert_eq!(done.execution().life_total(SEAT_B), Some(&(-54).into()));

    // Reject a forged backward cursor (X = 0 was on page 0, before deferred start 64).
    let backward: prices::Position =
        serde_json::from_value(serde_json::json!({"family": 0, "values": [0]})).unwrap();
    assert!(
        prices::resolve(surface, &scope, snapshot, &offer.source, Some(&backward))
            .unwrap()
            .is_none()
    );
    // Reject out-of-range family and wrong source handle.
    let bad_family: prices::Position =
        serde_json::from_value(serde_json::json!({"family": 9, "values": [0]})).unwrap();
    assert!(
        prices::resolve(surface, &scope, snapshot, &offer.source, Some(&bad_family))
            .unwrap()
            .is_none()
    );
    let bogus = PlayerHandle::try_from("missing-source".to_owned()).unwrap();
    assert!(
        prices::resolve(surface, &scope, snapshot, &bogus, None)
            .unwrap()
            .is_none()
    );
}

#[test]
fn price_pages_skip_empty_intermediate_pages_and_find_late_only_witness() {
    use spellwake_engine::effects::CounterKind;
    use spellwake_engine::program::{CastReduction, ObjectFilter};

    let pump = compile(vec![face(
        "Charge Batteries",
        "Instant",
        "{0}",
        "Put 200 +1/+1 counters on each creature you control.",
        None,
    )]);
    let mut titan = named(
        Program::creature(
            Some(ManaCost::generic(200.into())),
            10.into(),
            10.into(),
            BTreeSet::new(),
        ),
        "Counter Titan",
    );
    titan.cast_reductions.push(CastReduction::RemoveCounters {
        filter: Box::new(ObjectFilter::any()),
        counter_kind: CounterKind::PlusOne,
        per_counter: 1,
    });
    let battery = named(
        Program::creature(Some(ManaCost::free()), 1.into(), 1.into(), BTreeSet::new()),
        "Battery",
    );
    let board = ObjectDestination::Battlefield { controller: SEAT_A };
    let (initial, base_display) = fixture(
        vec![
            seed_card(1, SEAT_A, ObjectDestination::Hand, pump),
            seed_card(2, SEAT_A, ObjectDestination::Hand, titan),
            seed_card(3, SEAT_A, board, battery.clone()),
            seed_card(4, SEAT_A, board, battery),
        ],
        &[],
        SEAT_A,
    );
    let pump_id = initial
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .unwrap();
    let cast_pump = initial
        .advance(GameInput {
            basis: initial.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::CastUntargeted {
                spell: pump_id,
                payment: None,
            },
        })
        .unwrap()
        .into_state();
    let state = resolve(&cast_pump);
    let display = TestDisplay {
        ctx: base_display.ctx,
        ..TestDisplay::new(&state)
    }
    .with_card("Counter Titan", "{200}", "Remove counters to reduce cost.")
    .with_card("Battery", "{0}", "");

    // Player has 0 floating mana. On Battery A, n=1..=199 all fail (> STEPS=128)
    // and only n=200 succeeds (late-only witness!). Battery B is then deferred
    // starting at n=1, so page 1 tries n=1..=128 (empty page, non-null cursor)
    // and page 2 finds n=200 on Battery B.
    let mut scope = scope_for(&state, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let snapshot = view.snapshot();
    let surface = view.legal_surface().unwrap();
    let offer = &snapshot.cast_offers.as_ref().unwrap()[0];
    assert!(offer.has_more_prices);
    let initial_options = offer.cost_options.as_ref().unwrap();
    assert_eq!(initial_options.len(), 1);
    assert!(initial_options[0].resources.iter().any(|r| matches!(
        r,
        PlayerCastResource::RemoveCounterForReduction { count: 200, .. }
    )));

    let (pages, paged) = collect_price_pages(surface, &scope, snapshot, &offer.source);
    assert!(
        pages.len() >= 2,
        "expected empty intermediate page before late Battery B witness"
    );
    assert_eq!(pages[0]["options"].as_array().unwrap().len(), 0);
    assert!(!pages[0]["cursor"].is_null());
    assert_eq!(paged.len(), 1);
    let late = &paged[0];
    let late_source = match &late.resources[0] {
        PlayerCastResource::RemoveCounterForReduction { source, count } => {
            assert_eq!(*count, 200);
            source.clone()
        }
        _ => panic!("expected counter removal resource"),
    };
    let first_source = match &initial_options[0].resources[0] {
        PlayerCastResource::RemoveCounterForReduction { source, .. } => source.clone(),
        _ => panic!("expected counter removal resource"),
    };
    assert!(late_source != first_source);

    // Execute the late paged option and confirm it removes all 200 counters from Battery B.
    let mut action = cast(&offer.source, late);
    if let PlayerAction::CastWithResources { resources, .. } = &mut action {
        *resources = late.resources.clone();
    }
    let accepted = propose_single(&scope, &action).unwrap();
    let done = resolve(accepted.candidate().state());
    let cards = done.execution().window().cards();
    let late_obj = scope.object(&late_source).unwrap();
    let late_card = cards.get(late_obj).unwrap().card_id().unwrap();
    let late_after = cards.current_identity(late_card).unwrap();
    assert_eq!(
        done.execution()
            .counters_of_kind(late_after, CounterKind::PlusOne),
        0.into()
    );
}

#[test]
fn price_pages_cover_modifiers_multikicker_and_ai_cost_options() {
    use crate::ai_runtime::{
        PriorityAffordances, SeatKnowledgeView, affordances::auto_tap_plan_with_affordances,
        compact::compact_prompt_with_knowledge,
    };
    use spellwake_engine::characteristics::{
        SpellCostModifier, StaticAbilityId, StaticContinuousAbility,
    };
    use spellwake_engine::effects::CounterKind;
    use spellwake_engine::program::{
        AdditionalCastCost, MultiTargetSpec, ObjectFilter, SingleTargetKind, TargetBound,
        TargetSlotSpec, ValueExpr,
    };

    // 1. Modifier routes: 1 life-discount + 2 Chorus sources -> >64 prices.
    let mut life_disc = named(
        Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new()),
        "Life Discounter",
    );
    life_disc.continuous = Some(StaticContinuousAbility::CostModifier {
        id: StaticAbilityId(0),
        modifier: SpellCostModifier::OptionalPayLifeColorDiscount {
            filter: Box::new(ObjectFilter::any()),
            life: 2,
            color: ManaType::Black,
            only_reduce_color: None,
        },
    });
    let chorus = compile(vec![face(
        "Chorus of the Conclave",
        "Creature — Dryad",
        "{4}{G}{G}{W}{W}",
        "As an additional cost to cast creature spells, you may pay any amount of mana. If you do, that creature enters with that many additional +1/+1 counters on it.",
        Some(("3", "8")),
    )]);
    let bear = compile(vec![face(
        "Mod Bear",
        "Creature — Bear",
        "{B}",
        "",
        Some(("2", "2")),
    )]);
    let board = ObjectDestination::Battlefield { controller: SEAT_A };
    let (state, display) = fixture(
        vec![
            seed_card(1, SEAT_A, ObjectDestination::Hand, bear),
            seed_card(2, SEAT_A, board, life_disc),
            seed_card(3, SEAT_A, board, chorus.clone()),
            seed_card(4, SEAT_A, board, chorus),
        ],
        &[(ManaType::Black, 10)],
        SEAT_A,
    );
    let display = display.with_card("Mod Bear", "{B}", "");
    let mut scope = scope_for(&state, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let snapshot = view.snapshot();
    let surface = view.legal_surface().unwrap();
    let offer = &snapshot.cast_offers.as_ref().unwrap()[0];
    assert!(offer.has_more_prices);
    let initial = offer.cost_options.as_ref().unwrap();
    assert_eq!(initial.len(), 64);

    let (_pages, paged) = collect_price_pages(surface, &scope, snapshot, &offer.source);
    assert!(!paged.is_empty());
    // Find a late option that uses BOTH the life discount AND both counter sources.
    let combined = paged
        .iter()
        .find(|opt| {
            opt.intent.as_ref().is_some_and(|i| {
                i.life_source.is_some()
                    && i.counter_source.is_some()
                    && !i.extra_counter_payments.is_empty()
            })
        })
        .expect("late combined life + dual counter modifier price");
    let accepted = propose_single(&scope, &cast(&offer.source, combined)).unwrap();
    let done = resolve(accepted.candidate().state());
    assert_eq!(done.execution().life_total(SEAT_A), Some(&18.into()));
    let bear_obj = done
        .execution()
        .window()
        .cards()
        .current_identity(CardId(1))
        .unwrap();
    let expected_counters = i64::from(combined.intent.as_ref().unwrap().counter_mana.unwrap())
        + i64::from(combined.intent.as_ref().unwrap().extra_counter_payments[0].1);
    assert_eq!(
        done.execution()
            .counters_of_kind(bear_obj, CounterKind::PlusOne),
        expected_counters.into()
    );

    // Verify AI compact prompt & affordance matching expose cost_options and has_more_prices.
    let affordances = PriorityAffordances {
        basic_actions: surface.basic_actions.clone(),
        mana_sources: surface.mana_sources.clone(),
        castable_hand: surface.castable_hand.clone(),
        castable_spells: surface.castable_spells.clone(),
        activatable_abilities: surface.activatable_abilities.clone(),
        special_actions: surface.special_actions.clone(),
        has_any_legal_non_pass: surface.has_any_legal_non_pass,
    };
    let (prompt, _codec) = compact_prompt_with_knowledge(
        snapshot,
        &affordances,
        Some(&SeatKnowledgeView::default()),
        &[],
        None,
    )
    .expect("compact prompt");
    assert!(prompt.contains("has_more_prices"));
    assert!(prompt.contains("cost_options"));
    let second_option = &initial[1];
    let mut ai_action = cast(&offer.source, second_option);
    if let PlayerAction::CastWithResources { payment, .. } = &mut ai_action {
        *payment = None;
    }
    let (plan, _) = auto_tap_plan_with_affordances(
        crate::ai_runtime::compact::AiActionPlan::Single(Box::new(
            crate::player_wire::PlayerCommand {
                request_id: Uuid::new_v4(),
                basis: snapshot.basis.clone(),
                action: ai_action,
            },
        )),
        snapshot,
        &affordances,
        &snapshot.basis,
    );
    let crate::ai_runtime::compact::AiActionPlan::Single(cmd) = plan else {
        panic!("expected single floating-mana cast")
    };
    assert!(propose_single(&scope, &cmd.action).is_ok());

    // 2. Multikicker > 64 prices (grouped/kicker-changes-targets route).
    let one = TargetBound::Dynamic(Box::new(ValueExpr::literal(1)));
    let slot = TargetSlotSpec::new(
        SingleTargetKind::SINGLE_CREATURE,
        one.clone(),
        one,
        spellwake_engine::toolbox::BindingId(1),
    );
    let mut kicker_spell = named(
        Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::MultiTarget(Box::new(MultiTargetSpec::new(vec![slot]))),
                vec![Instruction::MutateObject(Box::new(
                    spellwake_engine::toolbox::MutateObjectSpec::all(
                        spellwake_engine::toolbox::ObjectQuery::Bound(
                            spellwake_engine::toolbox::BindingId(1),
                        ),
                        spellwake_engine::toolbox::ObjectMutation::TapState(
                            spellwake_engine::toolbox::TapStateOp::Set(true),
                        ),
                    ),
                ))],
            ),
        ),
        "Wide Multikicker",
    );
    kicker_spell
        .additional_cast_costs
        .push(AdditionalCastCost::Multikicker(ManaCost::generic(1.into())));
    let unit = named(
        Program::creature(Some(ManaCost::free()), 1.into(), 1.into(), BTreeSet::new()),
        "Unit",
    );
    let (mk_state, mk_display) = fixture(
        vec![
            seed_card(1, SEAT_A, ObjectDestination::Hand, kicker_spell),
            seed_card(
                2,
                SEAT_B,
                ObjectDestination::Battlefield { controller: SEAT_B },
                unit,
            ),
        ],
        &[(ManaType::Red, 75)],
        SEAT_A,
    );
    let mk_display = mk_display
        .with_card("Wide Multikicker", "{0}", "Multikicker {1}.")
        .with_card("Unit", "{0}", "");
    let mut mk_scope = scope_for(&mk_state, viewer_a());
    let mk_view = mk_scope
        .project_with_facts(&live_metadata(&mk_state), &mk_display)
        .unwrap();
    let mk_snap = mk_view.snapshot();
    let mk_surface = mk_view.legal_surface().unwrap();
    let mk_offer = &mk_snap.cast_offers.as_ref().unwrap()[0];
    assert!(mk_offer.has_more_prices);
    let (_mk_pages, mk_paged) =
        collect_price_pages(mk_surface, &mk_scope, mk_snap, &mk_offer.source);
    let max_kicked = mk_paged
        .iter()
        .find(|opt| {
            opt.additional
                .iter()
                .any(|a| String::from(a.times.clone()) == "75")
        })
        .expect("kicked x75 on later price page");
    let mut mk_action = cast(&mk_offer.source, max_kicked);
    let unit_handle = mk_snap
        .visible_objects
        .iter()
        .find(|o| o.handle != mk_offer.source)
        .unwrap()
        .handle
        .clone();
    if let PlayerAction::CastWithResources { slot_targets, .. } = &mut mk_action {
        *slot_targets = vec![vec![PlayerTarget::Object {
            handle: unit_handle,
        }]];
    }
    let accepted = propose_single(&mk_scope, &mk_action).unwrap();
    assert_eq!(
        accepted
            .candidate()
            .state()
            .execution()
            .mana(SEAT_A, ManaType::Red),
        0.into()
    );
}

#[test]
fn price_pages_join_price_scoped_target_queries_and_export() {
    use spellwake_engine::program::{
        AdditionalCastCost, MultiTargetSpec, SingleTargetKind, TargetBound, TargetSlotSpec,
        ValueExpr,
    };
    use spellwake_engine::toolbox::{
        BindingId, MutateObjectSpec, ObjectMutation, ObjectQuery, TapStateOp,
    };

    // Multikicker {1} spell with dynamic ordered pair targeting on 33 creatures.
    // Page 0 holds normal + kicked x1..x63 (64 prices); page 1 holds kicked x64..x70,
    // each carrying a price-scoped `target_query` resolved on that price page.
    let bound = TargetBound::Dynamic(Box::new(ValueExpr::literal(2)));
    let slot = TargetSlotSpec::new(
        SingleTargetKind::SINGLE_CREATURE,
        bound.clone(),
        bound,
        BindingId(1),
    );
    let mut spell = named(
        Program::instant(
            ManaCost::free(),
            ExecutableBody::new(
                BodyTarget::MultiTarget(Box::new(MultiTargetSpec::new(vec![slot]))),
                vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    ObjectQuery::Bound(BindingId(1)),
                    ObjectMutation::TapState(TapStateOp::Set(true)),
                )))],
            ),
        ),
        "Kicked Dynamic Pairs",
    );
    spell
        .additional_cast_costs
        .push(AdditionalCastCost::Multikicker(ManaCost::generic(1.into())));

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
    let (state, base_display) = fixture(cards, &[(ManaType::Red, 70)], SEAT_A);
    let display = base_display
        .with_card(
            "Kicked Dynamic Pairs",
            "{0}",
            "Multikicker {1}. Tap two target creatures.",
        )
        .with_card("Unit", "{0}", "");
    let mut scope = scope_for(&state, viewer_a());
    let view = scope
        .project_with_facts(&live_metadata(&state), &display)
        .unwrap();
    let snapshot = view.snapshot();
    let surface = view.legal_surface().unwrap();
    let offer = &snapshot.cast_offers.as_ref().unwrap()[0];
    assert!(offer.has_more_prices);
    let initial_options = offer.cost_options.as_ref().unwrap();
    // Each dynamic 33-target price carries a compact target snapshot, so the
    // 64 KiB byte cap splits page 0 before 64 rows and paginates the rest.
    assert!(!initial_options.is_empty() && initial_options.len() < 64);

    let mut price_pages_json = Vec::new();
    let mut total_paged = 0usize;
    let mut kicked_70 = None;
    let mut kicked_70_from: Option<prices::Position> = None;
    let mut kicked_70_resolved: Option<prices::Resolved> = None;
    let mut cursor: Option<prices::Position> = None;
    loop {
        let from = cursor.clone();
        let resolved = prices::resolve(surface, &scope, snapshot, &offer.source, from.as_ref())
            .unwrap()
            .expect("price page resolved");
        total_paged += resolved.page.options.len();
        price_pages_json.push(serde_json::json!({
            "basis": snapshot.basis,
            "viewerSeatId": snapshot.viewer_seat_id,
            "source": offer.source,
            "from": from,
            "options": resolved.page.options,
            "cursor": resolved.page.cursor,
        }));
        cursor = resolved.page.cursor.clone();
        if let Some(found) = resolved.page.options.iter().find(|opt| {
            opt.additional
                .iter()
                .any(|a| String::from(a.times.clone()) == "70")
        }) {
            kicked_70 = Some(found.clone());
            kicked_70_from = from;
            kicked_70_resolved = Some(resolved);
        }
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(initial_options.len() + total_paged, 71);
    let kicked_70 = kicked_70.expect("kicked x70 on a later price page");
    let page_resolved = kicked_70_resolved.expect("resolved page for kicked x70");
    let query_id = kicked_70
        .target_query
        .expect("paged price owns its own target_query");

    // Unissued query id on this price page must be rejected.
    assert!(page_resolved.targets(query_id + 10_000).is_none());
    let target_query = page_resolved
        .targets(query_id)
        .expect("price-scoped target query");

    let recipients: Vec<PlayerTarget> = snapshot
        .visible_objects
        .iter()
        .filter(|o| o.handle != offer.source)
        .map(|o| PlayerTarget::Object {
            handle: o.handle.clone(),
        })
        .collect();
    assert_eq!(recipients.len(), 33);

    let last_a = recipients[32].clone();
    let last_b = recipients[31].clone();

    let mut target_pages_root = Vec::new();
    let mut cursor = None;
    loop {
        let page = target_query
            .page(&scope, cursor.as_ref(), Some(&[vec![]]))
            .unwrap()
            .unwrap();
        target_pages_root.push(serde_json::to_value(&page).unwrap());
        cursor = page.cursor;
        if cursor.is_none() {
            break;
        }
    }
    let mut target_pages_last = Vec::new();
    let mut seen_second = BTreeSet::new();
    let mut cursor = None;
    loop {
        let page = target_query
            .page(&scope, cursor.as_ref(), Some(&[vec![last_a.clone()]]))
            .unwrap()
            .unwrap();
        for plan in &page.plans {
            assert!(plan[0][0] == last_a);
            seen_second.insert(plan[0][1].clone());
        }
        target_pages_last.push(serde_json::to_value(&page).unwrap());
        cursor = page.cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen_second.len(), 32);
    assert!(seen_second.contains(&last_b));

    // Execute kicked x70 targeting [last_a, last_b] and verify both tap + 70 mana spent.
    let mut action = cast(&offer.source, &kicked_70);
    if let PlayerAction::CastWithResources { slot_targets, .. } = &mut action {
        *slot_targets = vec![vec![last_a.clone(), last_b.clone()]];
    }
    let accepted = propose_single(&scope, &action).unwrap();
    let stack = accepted.candidate().state();
    assert_eq!(stack.execution().mana(SEAT_A, ManaType::Red), 0.into());
    let done = resolve(stack);
    for target in [&last_a, &last_b] {
        let PlayerTarget::Object { handle } = target else {
            unreachable!()
        };
        let obj = scope.object(handle).unwrap();
        assert!(
            done.execution()
                .window()
                .cards()
                .get(obj)
                .unwrap()
                .tapped()
                .unwrap()
        );
    }

    if let Ok(path) = std::env::var("SPELLWAKE_PRICE_PAGE_OUTPUT") {
        let price_selection = serde_json::json!({
            "source": offer.source,
            "cursor": kicked_70_from,
        });
        let export = serde_json::json!({
            "basis": snapshot.basis,
            "viewerSeatId": snapshot.viewer_seat_id,
            "offer": offer,
            "pricePages": price_pages_json,
            "lateOptionId": kicked_70.id,
            "latePriceSelection": price_selection,
            "lateTargetQuery": query_id,
            "targets": recipients,
            "focused": [
                { "prefix": [[]], "pages": target_pages_root },
                { "prefix": [[last_a]], "pages": target_pages_last },
            ],
        });
        std::fs::write(path, serde_json::to_vec(&export).unwrap()).unwrap();
    }
}
