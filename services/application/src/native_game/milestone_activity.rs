//! Authoritative native milestone & win-cause activity fact emitter.
//!
//! Derives exact `native:*` facts directly from `spellwake_engine::game::GameState`,
//! `RulesJournal`, and `WinCause` across transitions in a game. Concessions never
//! masquerade as skill finishes (`zero_life`, `deck_out`, `poison`, `alt_win_effect`,
//! or `commander_damage`).

use spellwake_contracts::RulesInteger;
use spellwake_engine::{
    characteristics::{CardType, Color},
    damage::{DamageKind, DamageRecipient, DamageSource},
    game::{GameState, WinCause},
    life::LifeChangeKind,
    object_identity::{ObjectId, ObjectZone},
    occurrence::{EventCause, RulesJournal, RulesOccurrence, RulesRecord, ZoneReason},
    priority::SeatId,
    turn::Step,
};
use std::collections::{BTreeMap, BTreeSet};

/// One derived milestone activity fact for a native seat on a single transition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MilestoneFact {
    /// Native seat credited with this fact.
    pub seat: SeatId,
    /// Canonical `native:*` fact kind (matching `app.milestone_step_definition.fact_kind`).
    pub kind: String,
    /// Positive delta credited on this transition.
    pub value: u64,
}

/// Convert an official English Magic card name into its canonical `native:*` slug.
///
/// Apostrophes are removed (`"Thassa's Oracle"` -> `"thassas-oracle"`), and runs of
/// non-alphanumeric characters collapse into single hyphens
/// (`"Central Elevator // Promising Stairs"` -> `"central-elevator-promising-stairs"`).
pub fn card_name_to_slug(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    let mut prev_hyphen = false;
    for ch in name.chars() {
        if matches!(ch, '\'' | '\u{2019}') {
            continue;
        }
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_hyphen = false;
        } else if !prev_hyphen && !slug.is_empty() {
            slug.push('-');
            prev_hyphen = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    slug
}

/// Per-game and per-turn cumulative state tracked across native transitions.
#[derive(Debug, Clone, Default)]
pub struct MilestoneGameTracker {
    starting_life: BTreeMap<SeatId, i64>,
    min_life_seen: BTreeMap<SeatId, i64>,
    casts_on_own_turn: BTreeMap<SeatId, u64>,
    casts_on_opponent_turn: BTreeMap<SeatId, u64>,
    colors_cast_this_game: BTreeMap<SeatId, BTreeSet<Color>>,
    total_spells_cast_this_game: BTreeMap<SeatId, u64>,
    cast_mv_6_plus_this_game: BTreeSet<SeatId>,
    combat_damage_dealt_this_game: BTreeMap<SeatId, u64>,
    emblems_created_this_game: BTreeMap<SeatId, u64>,
    last_damage_source_name: BTreeMap<SeatId, String>,
    emitted_once_per_game: BTreeSet<(SeatId, &'static str)>,

    current_turn: u64,
    spells_cast_this_turn: BTreeMap<SeatId, u64>,
    artifacts_cast_this_turn: BTreeMap<SeatId, u64>,
    lands_entered_this_turn: BTreeMap<SeatId, u64>,
    damage_dealt_this_turn: BTreeMap<SeatId, u64>,
    artifact_damage_this_turn: BTreeMap<SeatId, u64>,
    commander_damage_this_turn: BTreeMap<SeatId, u64>,
    life_paid_this_turn: BTreeMap<SeatId, u64>,
    poison_given_this_turn: BTreeMap<SeatId, u64>,
    mill_opponent_this_turn: BTreeMap<SeatId, u64>,
    artifact_mana_this_turn: BTreeMap<SeatId, u64>,
    loyalty_activations_this_turn: BTreeMap<SeatId, u64>,
    emitted_once_this_turn: BTreeSet<(SeatId, &'static str)>,
}

/// Snapshot of a winner's end-of-game board and hand needed for win-cause evaluation.
#[derive(Debug, Clone, Default)]
pub struct WinnerTerminalContext {
    /// Current life total of the winner.
    pub winner_life: i64,
    /// Number of cards currently in the winner's hand.
    pub winner_hand_count: u64,
    /// Number of lands controlled by the winner.
    pub winner_land_count: u64,
    /// Number of planeswalkers controlled by the winner.
    pub winner_planeswalker_count: u64,
    /// Whether the winner controls a permanent named `Blood Moon`.
    pub winner_controls_blood_moon: bool,
    /// Current turn number at conclusion.
    pub turn_number: u64,
}

impl MilestoneGameTracker {
    /// Create a fresh tracker seeded with each participant's starting life total.
    pub fn new(starting_life: BTreeMap<SeatId, i64>) -> Self {
        Self {
            min_life_seen: starting_life.clone(),
            starting_life,
            ..Self::default()
        }
    }

    fn reset_turn_if_needed(&mut self, turn_number: u64) {
        if turn_number != self.current_turn {
            self.current_turn = turn_number;
            self.spells_cast_this_turn.clear();
            self.artifacts_cast_this_turn.clear();
            self.lands_entered_this_turn.clear();
            self.damage_dealt_this_turn.clear();
            self.artifact_damage_this_turn.clear();
            self.commander_damage_this_turn.clear();
            self.life_paid_this_turn.clear();
            self.poison_given_this_turn.clear();
            self.mill_opponent_this_turn.clear();
            self.artifact_mana_this_turn.clear();
            self.loyalty_activations_this_turn.clear();
            self.emitted_once_this_turn.clear();
        }
    }

    fn credit(
        out: &mut BTreeMap<(SeatId, String), u64>,
        seat: SeatId,
        kind: impl Into<String>,
        delta: u64,
    ) {
        if delta == 0 {
            return;
        }
        let entry = out.entry((seat, kind.into())).or_insert(0);
        *entry = entry.saturating_add(delta);
    }

    fn credit_once_this_turn(
        &mut self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        seat: SeatId,
        kind: &'static str,
    ) {
        if self.emitted_once_this_turn.insert((seat, kind)) {
            Self::credit(out, seat, kind, 1);
        }
    }

    fn credit_once_per_game(
        &mut self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        seat: SeatId,
        kind: &'static str,
    ) {
        if self.emitted_once_per_game.insert((seat, kind)) {
            Self::credit(out, seat, kind, 1);
        }
    }

    /// Observe one accepted native transition and emit all derived `MilestoneFact` deltas.
    pub fn evaluate_transition(
        &mut self,
        state: &GameState,
        journal: &RulesJournal,
    ) -> Vec<MilestoneFact> {
        let mut out: BTreeMap<(SeatId, String), u64> = BTreeMap::new();
        let turn_number = state.turn().map_or(0, |t| t.position().number);
        let active_seat = state.execution().window().active_player();
        let is_combat_step = state.turn().is_some_and(|t| {
            matches!(
                t.position().step,
                Step::BeginningCombat
                    | Step::DeclareAttackers
                    | Step::DeclareBlockers
                    | Step::CombatDamage
                    | Step::EndCombat
            )
        });
        self.reset_turn_if_needed(turn_number);

        // Seed starting life and track minimum life total ever observed per seat.
        for &seat in state.execution().window().original_participants() {
            if let Some(life) = state
                .execution()
                .life_total(seat)
                .and_then(rules_int_to_i64)
            {
                self.starting_life.entry(seat).or_insert(life);
                let min_entry = self.min_life_seen.entry(seat).or_insert(life);
                if life < *min_entry {
                    *min_entry = life;
                }
            }
        }

        let evaluated = state.execution().evaluated_characteristics().ok();

        for record in &journal.records {
            let RulesRecord::Event(event) = record else {
                continue;
            };
            let mut creatures_removed_in_event: BTreeMap<SeatId, u64> = BTreeMap::new();
            let mut single_creature_combat_damage: BTreeMap<(SeatId, ObjectId), u64> =
                BTreeMap::new();
            let mut total_combat_damage_in_event: BTreeMap<SeatId, u64> = BTreeMap::new();
            let mut commander_combat_damage_in_event: BTreeMap<SeatId, u64> = BTreeMap::new();
            let event_actor = event_actor_seat(&event.cause, state);

            for occurrence in &event.occurrences {
                match &occurrence.value {
                    RulesOccurrence::CastCompleted(cast) => {
                        let seat = cast.controller();
                        let spell = cast.spell();
                        let mv = rules_int_to_u64(cast.mana_value()).unwrap_or(0);

                        Self::credit(&mut out, seat, "native:cast-any", 1);
                        *self.total_spells_cast_this_game.entry(seat).or_insert(0) += 1;

                        // Own-turn vs opponent-turn tracking (Draw-Go + Welcome).
                        if seat == active_seat {
                            *self.casts_on_own_turn.entry(seat).or_insert(0) += 1;
                        } else {
                            *self.casts_on_opponent_turn.entry(seat).or_insert(0) += 1;
                            Self::credit(&mut out, seat, "native:cast-opponent-turn", 1);
                        }
                        if is_combat_step {
                            Self::credit(&mut out, seat, "native:cast-in-combat", 1);
                        }

                        // Color facts & per-game color sets.
                        for &color in &spell.colors {
                            self.colors_cast_this_game
                                .entry(seat)
                                .or_default()
                                .insert(color);
                            let kind = match color {
                                Color::White => "native:cast-color:w",
                                Color::Blue => "native:cast-color:u",
                                Color::Black => "native:cast-color:b",
                                Color::Red => "native:cast-color:r",
                                Color::Green => "native:cast-color:g",
                            };
                            Self::credit(&mut out, seat, kind, 1);
                        }

                        // Card-type facts.
                        let is_instant = spell.types.contains(&CardType::Instant);
                        let is_sorcery = spell.types.contains(&CardType::Sorcery);
                        if is_instant {
                            Self::credit(&mut out, seat, "native:cast-type:instant", 1);
                        }
                        if is_instant || is_sorcery {
                            Self::credit(&mut out, seat, "native:cast-instant-sorcery", 1);
                        }
                        if spell.types.contains(&CardType::Creature) {
                            Self::credit(&mut out, seat, "native:cast-type:creature", 1);
                            if spell
                                .current_power_toughness
                                .as_ref()
                                .and_then(|pt| rules_int_to_i64(&pt.power))
                                .is_some_and(|p| p >= 6)
                            {
                                Self::credit(&mut out, seat, "native:cast-power-6-plus", 1);
                            }
                        }
                        if spell.types.contains(&CardType::Planeswalker) {
                            Self::credit(&mut out, seat, "native:cast-type:planeswalker", 1);
                        }
                        if spell.types.contains(&CardType::Artifact) {
                            Self::credit(&mut out, seat, "native:cast-type:artifact", 1);
                            if mv == 0 {
                                Self::credit(&mut out, seat, "native:cast-artifact-mv-0", 1);
                            }
                            if mv >= 6 {
                                Self::credit(&mut out, seat, "native:cast-artifact-6-plus", 1);
                            }
                            let turn_artifacts =
                                self.artifacts_cast_this_turn.entry(seat).or_insert(0);
                            *turn_artifacts += 1;
                            if *turn_artifacts >= 10 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:cast-10-artifacts-single-turn",
                                );
                            }
                        }
                        if mv >= 6 {
                            self.cast_mv_6_plus_this_game.insert(seat);
                        }
                        if spell.commander_owner.is_some() {
                            Self::credit(&mut out, seat, "native:cast-commander", 1);
                        }

                        // Card-specific slugs & staple groups.
                        for name in spell.current_names.iter() {
                            let raw = name.as_str();
                            let slug = card_name_to_slug(raw);
                            if !slug.is_empty() {
                                Self::credit(&mut out, seat, format!("native:cast-card:{slug}"), 1);
                            }
                            emit_staple_cast_facts(&mut out, seat, raw);
                        }

                        // Per-turn storm thresholds.
                        let turn_spells = {
                            let entry = self.spells_cast_this_turn.entry(seat).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if turn_spells >= 5 {
                            self.credit_once_this_turn(&mut out, seat, "native:storm-5-turn");
                        }
                        if turn_spells >= 12 {
                            self.credit_once_this_turn(&mut out, seat, "native:storm-12-turn");
                        }
                        if turn_spells >= 25 {
                            self.credit_once_this_turn(&mut out, seat, "native:storm-25-turn");
                        }
                    }

                    RulesOccurrence::ZoneChange(zone) => {
                        match &zone.reason {
                            ZoneReason::LandPlay => {
                                if let Some(seat) = zone.after.object.controller() {
                                    Self::credit(&mut out, seat, "native:land-play", 1);
                                }
                            }
                            ZoneReason::Draw { player } => {
                                Self::credit(&mut out, *player, "native:card-drawn", 1);
                            }
                            ZoneReason::Mill { player } => {
                                // Credit the opposing actor when an opponent is milled.
                                if let Some(actor) = event_actor
                                    && actor != *player
                                {
                                    Self::credit(&mut out, actor, "native:mill-opponent", 1);
                                    let milled = {
                                        let entry =
                                            self.mill_opponent_this_turn.entry(actor).or_insert(0);
                                        *entry += 1;
                                        *entry
                                    };
                                    if milled >= 20 {
                                        self.credit_once_this_turn(
                                            &mut out,
                                            actor,
                                            "native:mill-20-single-turn",
                                        );
                                    }
                                    if milled >= 50 {
                                        self.credit_once_this_turn(
                                            &mut out,
                                            actor,
                                            "native:mill-50-single-turn",
                                        );
                                    }
                                }
                            }
                            ZoneReason::Discard { player } => {
                                if let Some(actor) = event_actor
                                    && actor != *player
                                {
                                    Self::credit(&mut out, actor, "native:discard-opponent", 1);
                                }
                            }
                            ZoneReason::Sacrifice { player } => {
                                Self::credit(&mut out, *player, "native:sacrifice", 1);
                            }
                            ZoneReason::SacrificeCost => {
                                if let Some(seat) = zone.before.object.controller() {
                                    Self::credit(&mut out, seat, "native:sacrifice", 1);
                                }
                            }
                            ZoneReason::ReturnFromGraveyardToBattlefield
                            | ZoneReason::UnearthReturn
                            | ZoneReason::PersistReturn
                            | ZoneReason::UndyingReturn => {
                                if zone.after.types.contains(&CardType::Creature)
                                    && let Some(seat) = zone.after.object.controller()
                                {
                                    Self::credit(&mut out, seat, "native:reanimate-creature", 1);
                                }
                            }
                            ZoneReason::Countered => {
                                if let Some(actor) = event_actor
                                    && zone.before.object.controller() != Some(actor)
                                {
                                    Self::credit(&mut out, actor, "native:spell-countered", 1);
                                }
                            }
                            ZoneReason::Destroyed => {
                                if zone.before.object.zone() == ObjectZone::Battlefield
                                    && let Some(actor) = event_actor
                                {
                                    if zone.before.object.controller() != Some(actor) {
                                        Self::credit(
                                            &mut out,
                                            actor,
                                            "native:remove-opponent-permanent",
                                            1,
                                        );
                                        if zone.before.types.contains(&CardType::Creature) {
                                            Self::credit(
                                                &mut out,
                                                actor,
                                                "native:remove-opponent-creature",
                                                1,
                                            );
                                        }
                                    }
                                    if zone.before.types.contains(&CardType::Creature) {
                                        *creatures_removed_in_event.entry(actor).or_insert(0) += 1;
                                    }
                                }
                            }
                            ZoneReason::ExiledByEffect => {
                                if zone.before.object.zone() == ObjectZone::Battlefield
                                    && let Some(actor) = event_actor
                                {
                                    if zone.before.object.controller() != Some(actor) {
                                        Self::credit(&mut out, actor, "native:permanent-exiled", 1);
                                        Self::credit(
                                            &mut out,
                                            actor,
                                            "native:remove-opponent-permanent",
                                            1,
                                        );
                                        if zone.before.types.contains(&CardType::Creature) {
                                            Self::credit(
                                                &mut out,
                                                actor,
                                                "native:remove-opponent-creature",
                                                1,
                                            );
                                        }
                                    }
                                    if zone.before.types.contains(&CardType::Creature) {
                                        *creatures_removed_in_event.entry(actor).or_insert(0) += 1;
                                    }
                                }
                            }
                            _ => {}
                        }

                        // Multi-land-per-turn ramp tracking (Force of Nature).
                        if zone.after.object.zone() == ObjectZone::Battlefield
                            && zone.before.object.zone() != ObjectZone::Battlefield
                            && zone.after.types.contains(&CardType::Land)
                            && let Some(seat) = zone.after.object.controller()
                        {
                            let lands = self.lands_entered_this_turn.entry(seat).or_insert(0);
                            *lands += 1;
                            if *lands >= 2 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:multi-land-turn",
                                );
                            }
                        }
                    }

                    RulesOccurrence::TokenCreated { creator, after } => {
                        if after.types.contains(&CardType::Creature) {
                            Self::credit(&mut out, *creator, "native:token-created", 1);
                        }
                    }

                    RulesOccurrence::DamageDealt { damage, kind, .. } => {
                        let amount = rules_int_to_u64(&damage.amount).unwrap_or(0);
                        if amount == 0 {
                            continue;
                        }
                        let seat = damage.source.controller();
                        let targets_opponent = matches!(
                            damage.target,
                            DamageRecipient::Player(target_seat) if target_seat != seat
                        );

                        if targets_opponent {
                            let turn_dmg = {
                                let entry = self.damage_dealt_this_turn.entry(seat).or_insert(0);
                                *entry = entry.saturating_add(amount);
                                *entry
                            };
                            if turn_dmg >= 15 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:damage-15-single-turn",
                                );
                            }
                            if turn_number <= 2 && turn_dmg >= 40 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:damage-40-on-turn-2",
                                );
                            }

                            if let DamageSource::Object { object, .. } = &damage.source
                                && let Some(chars) =
                                    evaluated.as_ref().and_then(|e| e.objects.get(&object.id()))
                            {
                                if let Some(first_name) = chars.current_names.iter().next() {
                                    self.last_damage_source_name
                                        .insert(seat, first_name.as_str().to_owned());
                                }
                                if chars.current_types.contains(&CardType::Artifact) {
                                    let art_dmg =
                                        self.artifact_damage_this_turn.entry(seat).or_insert(0);
                                    *art_dmg = art_dmg.saturating_add(amount);
                                    if *art_dmg >= 50 {
                                        self.credit_once_this_turn(
                                            &mut out,
                                            seat,
                                            "native:artifact-source-damage-50-single-turn",
                                        );
                                    }
                                }
                            }
                        }

                        match kind {
                            DamageKind::Combat => {
                                if targets_opponent {
                                    Self::credit(&mut out, seat, "native:combat-damage", amount);
                                    let game_combat =
                                        self.combat_damage_dealt_this_game.entry(seat).or_insert(0);
                                    *game_combat = game_combat.saturating_add(amount);
                                    let ev_combat =
                                        total_combat_damage_in_event.entry(seat).or_insert(0);
                                    *ev_combat = ev_combat.saturating_add(amount);

                                    if let DamageSource::Object { object, .. } = &damage.source {
                                        let per_creature = single_creature_combat_damage
                                            .entry((seat, object.id()))
                                            .or_insert(0);
                                        *per_creature = per_creature.saturating_add(amount);

                                        if evaluated
                                            .as_ref()
                                            .and_then(|e| e.objects.get(&object.id()))
                                            .is_some_and(|c| c.commander_owner.is_some())
                                        {
                                            Self::credit(
                                                &mut out,
                                                seat,
                                                "native:commander-combat-damage",
                                                amount,
                                            );
                                            let ev_cmd = commander_combat_damage_in_event
                                                .entry(seat)
                                                .or_insert(0);
                                            *ev_cmd = ev_cmd.saturating_add(amount);
                                            let turn_cmd = self
                                                .commander_damage_this_turn
                                                .entry(seat)
                                                .or_insert(0);
                                            *turn_cmd = turn_cmd.saturating_add(amount);
                                            if *turn_cmd >= 40 {
                                                self.credit_once_this_turn(
                                                    &mut out,
                                                    seat,
                                                    "native:commander-damage-40-single-turn",
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                            DamageKind::Noncombat => {
                                if targets_opponent {
                                    Self::credit(&mut out, seat, "native:noncombat-damage", amount);
                                }
                            }
                        }
                    }

                    RulesOccurrence::LifeChanged(change) => {
                        let amount = rules_int_to_u64(&change.amount).unwrap_or(0);
                        if amount == 0 {
                            continue;
                        }
                        if let Some(after) = rules_int_to_i64(&change.after) {
                            let min_entry =
                                self.min_life_seen.entry(change.player).or_insert(after);
                            if after < *min_entry {
                                *min_entry = after;
                            }
                        }
                        if change.kind == LifeChangeKind::Loss
                            && is_life_payment_cause(&event.cause, change.player)
                        {
                            Self::credit(&mut out, change.player, "native:life-paid", amount);
                            let paid = self.life_paid_this_turn.entry(change.player).or_insert(0);
                            *paid = paid.saturating_add(amount);
                        }
                    }

                    RulesOccurrence::PlayerPoisoned {
                        player,
                        before,
                        after,
                        contributions,
                    } => {
                        let b = rules_int_to_i64(before).unwrap_or(0);
                        let a = rules_int_to_i64(after).unwrap_or(0);
                        if a > b {
                            let delta = (a - b) as u64;
                            let actor = contributions.first().map(|c| c.controller).or(event_actor);
                            if let Some(seat) = actor
                                && seat != *player
                            {
                                Self::credit(&mut out, seat, "native:poison-given", delta);
                                let turn_poison = {
                                    let entry =
                                        self.poison_given_this_turn.entry(seat).or_insert(0);
                                    *entry = entry.saturating_add(delta);
                                    *entry
                                };
                                if turn_poison >= 10 {
                                    self.credit_once_this_turn(
                                        &mut out,
                                        seat,
                                        "native:poison-10-single-turn",
                                    );
                                }
                                if turn_poison >= 20 {
                                    self.credit_once_this_turn(
                                        &mut out,
                                        seat,
                                        "native:poison-20-single-turn",
                                    );
                                }
                            }
                        }
                    }

                    RulesOccurrence::ExtraTurnCreated { player, .. } => {
                        Self::credit(&mut out, *player, "native:extra-turn-taken", 1);
                    }

                    RulesOccurrence::EmblemCreated { emblem } => {
                        let owner = emblem.controller;
                        let count = self.emblems_created_this_game.entry(owner).or_insert(0);
                        *count += 1;
                        if *count >= 2 {
                            self.credit_once_per_game(
                                &mut out,
                                owner,
                                "native:emblems-2-single-game",
                            );
                        }
                    }

                    RulesOccurrence::LoyaltyCountersChanged {
                        object,
                        before,
                        after,
                    } => {
                        if let Some(seat) = evaluated
                            .as_ref()
                            .and_then(|e| e.objects.get(object))
                            .and_then(|c| c.controller)
                        {
                            let b = rules_int_to_i64(before).unwrap_or(0);
                            let a = rules_int_to_i64(after).unwrap_or(0);
                            if matches!(
                                event.cause,
                                EventCause::ActivatedAbilityCost { .. }
                                    | EventCause::ActivatedAbilityCompleted { .. }
                            ) {
                                Self::credit(&mut out, seat, "native:loyalty-activated", 1);
                                let turn_loyalty =
                                    self.loyalty_activations_this_turn.entry(seat).or_insert(0);
                                *turn_loyalty += 1;
                                if *turn_loyalty >= 5 {
                                    self.credit_once_this_turn(
                                        &mut out,
                                        seat,
                                        "native:loyalty-5-single-turn",
                                    );
                                }
                                if b - a >= 6 {
                                    Self::credit(
                                        &mut out,
                                        seat,
                                        "native:loyalty-ultimate-6-plus",
                                        1,
                                    );
                                }
                            }
                        }
                    }

                    RulesOccurrence::AttackersDeclared { membership, .. } => {
                        if membership.len() >= 10 {
                            self.credit_once_this_turn(
                                &mut out,
                                active_seat,
                                "native:attack-10-plus-creatures",
                            );
                        }
                    }

                    RulesOccurrence::PermanentTappedForMana {
                        actor,
                        appearance,
                        produced_types,
                        ..
                    } => {
                        let amount = produced_types.len().max(1) as u64;
                        if appearance.types.contains(&CardType::Creature) {
                            Self::credit(&mut out, *actor, "native:mana-from-creature", amount);
                        }
                        if appearance.types.contains(&CardType::Artifact) {
                            Self::credit(&mut out, *actor, "native:mana-from-artifact", amount);
                            let t_mana = self.artifact_mana_this_turn.entry(*actor).or_insert(0);
                            *t_mana = t_mana.saturating_add(amount);
                            if turn_number <= 1 && *t_mana >= 6 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    *actor,
                                    "native:artifact-mana-6-on-turn-1",
                                );
                            }
                        }
                    }

                    _ => {}
                }
            }

            // Event-level aggregates (board wipes, single-combat thresholds).
            for (seat, count) in creatures_removed_in_event {
                if count >= 4 {
                    Self::credit(&mut out, seat, "native:board-wipe-4-plus", 1);
                }
            }
            for ((seat, _), dmg) in single_creature_combat_damage {
                if dmg >= 20 {
                    self.credit_once_this_turn(&mut out, seat, "native:single-creature-combat-20");
                }
            }
            for (seat, dmg) in total_combat_damage_in_event {
                if dmg >= 50 {
                    self.credit_once_this_turn(
                        &mut out,
                        seat,
                        "native:combat-damage-50-single-combat",
                    );
                }
            }
            for (seat, dmg) in commander_combat_damage_in_event {
                if dmg >= 21 {
                    self.credit_once_this_turn(
                        &mut out,
                        seat,
                        "native:commander-damage-21-single-combat",
                    );
                }
            }
        }

        // Board-state threshold checks (25+ artifacts, 3+ planeswalkers).
        if let Some(eval) = &evaluated {
            let mut artifact_counts: BTreeMap<SeatId, u64> = BTreeMap::new();
            let mut walker_counts: BTreeMap<SeatId, u64> = BTreeMap::new();
            for chars in eval.objects.values() {
                if chars.zone != ObjectZone::Battlefield {
                    continue;
                }
                let Some(ctrl) = chars.controller else {
                    continue;
                };
                if chars.current_types.contains(&CardType::Artifact) {
                    *artifact_counts.entry(ctrl).or_insert(0) += 1;
                }
                if chars.current_types.contains(&CardType::Planeswalker) {
                    *walker_counts.entry(ctrl).or_insert(0) += 1;
                }
            }
            for (seat, count) in artifact_counts {
                if count >= 25 {
                    self.credit_once_per_game(&mut out, seat, "native:control-25-artifacts");
                }
            }
            for (seat, count) in walker_counts {
                if count >= 3 {
                    self.credit_once_per_game(&mut out, seat, "native:control-3-planeswalkers");
                }
            }
        }

        // Exact Win-Cause facts on game conclusion.
        if let Some((winner, cause)) = state.classify_win_cause(journal) {
            let ctx = build_winner_context(state, evaluated.as_ref(), winner, turn_number);
            self.emit_win_cause_facts(&mut out, winner, &cause, &ctx);
        }

        out.into_iter()
            .map(|((seat, kind), value)| MilestoneFact { seat, kind, value })
            .collect()
    }

    /// Emit all win-cause and terminal skill facts for a concluded game.
    ///
    /// Concessions (`WinCause::Concession`) never emit any skill or non-concession win facts.
    pub fn emit_win_cause_facts(
        &self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        winner: SeatId,
        cause: &WinCause,
        ctx: &WinnerTerminalContext,
    ) {
        if !cause.is_non_concession() {
            return;
        }

        // Universal non-concession win facts.
        Self::credit(out, winner, "native:win-nonconcede", 1);

        if ctx.winner_hand_count >= 7 {
            Self::credit(out, winner, "native:win-nonconcede-full-grip", 1);
        }
        let own_casts = self.casts_on_own_turn.get(&winner).copied().unwrap_or(0);
        let opp_casts = self
            .casts_on_opponent_turn
            .get(&winner)
            .copied()
            .unwrap_or(0);
        if own_casts == 0 && opp_casts >= 1 {
            Self::credit(out, winner, "native:win-nonconcede-draw-go", 1);
        }
        if ctx.winner_planeswalker_count >= 5 {
            Self::credit(out, winner, "native:win-nonconcede-5-planeswalkers", 1);
        }
        if ctx.winner_life <= 5 {
            Self::credit(out, winner, "native:win-nonconcede-at-5-or-less", 1);
        }
        if self.cast_mv_6_plus_this_game.contains(&winner) {
            Self::credit(out, winner, "native:win-nonconcede-cast-mv-6-plus", 1);
        }
        if self
            .colors_cast_this_game
            .get(&winner)
            .is_some_and(|c| c.len() >= 3)
        {
            Self::credit(out, winner, "native:win-nonconcede-3-colors", 1);
        }
        let turn_spells = self
            .spells_cast_this_turn
            .get(&winner)
            .copied()
            .unwrap_or(0);
        if turn_spells >= 15 {
            Self::credit(out, winner, "native:win-nonconcede-storm-15-same-turn", 1);
        }
        if ctx.turn_number <= 2 && turn_spells >= 10 {
            Self::credit(out, winner, "native:win-nonconcede-storm-10-turn-2", 1);
        }

        // Exact win-cause specific facts.
        let zero_combat = self
            .combat_damage_dealt_this_game
            .get(&winner)
            .copied()
            .unwrap_or(0)
            == 0;
        let starting_life = self.starting_life.get(&winner).copied().unwrap_or(20);
        let min_life = self
            .min_life_seen
            .get(&winner)
            .copied()
            .unwrap_or(ctx.winner_life);

        match cause {
            WinCause::ZeroLife => {
                Self::credit(out, winner, "native:win-zero-life", 1);
                if ctx.winner_hand_count == 0 {
                    Self::credit(out, winner, "native:win-zero-life-hellbent", 1);
                }
                if ctx.turn_number <= 3 {
                    Self::credit(out, winner, "native:win-zero-life-turn-3", 1);
                }
                if ctx.winner_controls_blood_moon
                    || self
                        .last_damage_source_name
                        .get(&winner)
                        .is_some_and(|n| n.eq_ignore_ascii_case("Price of Progress"))
                {
                    Self::credit(out, winner, "native:win-blood-moon-or-price-of-progress", 1);
                }
                if ctx.winner_life <= 5 {
                    Self::credit(out, winner, "native:win-zero-life-at-5-or-less", 1);
                }
                if self.life_paid_this_turn.get(&winner).copied().unwrap_or(0) >= 15 {
                    Self::credit(out, winner, "native:win-zero-life-paid-15-same-turn", 1);
                }
                if starting_life > 0 && ctx.winner_life >= starting_life.saturating_mul(2) {
                    Self::credit(out, winner, "native:win-zero-life-double-starting-life", 1);
                }
                if min_life >= starting_life && ctx.winner_life >= starting_life {
                    Self::credit(out, winner, "native:win-zero-life-untouched", 1);
                }
                if ctx.winner_land_count >= 10 {
                    Self::credit(out, winner, "native:win-zero-life-10-lands", 1);
                }
                let colors_cast = self
                    .colors_cast_this_game
                    .get(&winner)
                    .map_or(0, BTreeSet::len);
                let total_cast = self
                    .total_spells_cast_this_game
                    .get(&winner)
                    .copied()
                    .unwrap_or(0);
                if colors_cast == 0 && total_cast >= 8 {
                    Self::credit(out, winner, "native:win-zero-life-colorless-only", 1);
                }
            }
            WinCause::Poison => {
                Self::credit(out, winner, "native:win-poison", 1);
                if zero_combat {
                    Self::credit(out, winner, "native:win-poison-zero-combat", 1);
                }
                if ctx.turn_number <= 2 {
                    Self::credit(out, winner, "native:win-poison-turn-2", 1);
                }
            }
            WinCause::DeckOut => {
                Self::credit(out, winner, "native:win-deck-out", 1);
                if zero_combat {
                    Self::credit(out, winner, "native:win-deck-out-zero-combat", 1);
                }
                if ctx.turn_number <= 3 {
                    Self::credit(out, winner, "native:win-deck-out-turn-3", 1);
                }
            }
            WinCause::CommanderDamage => {
                Self::credit(out, winner, "native:win-commander-damage", 1);
                if ctx.turn_number <= 4 {
                    Self::credit(out, winner, "native:win-commander-damage-turn-4", 1);
                }
            }
            WinCause::AltWinEffect { source_card_name } => {
                Self::credit(out, winner, "native:win-by-effect", 1);
                if let Some(name) = source_card_name {
                    let slug = card_name_to_slug(name);
                    if !slug.is_empty() {
                        Self::credit(out, winner, format!("native:win-by-card:{slug}"), 1);
                    }
                }
            }
            WinCause::Concession => {}
        }
    }
}

fn emit_staple_cast_facts(
    out: &mut BTreeMap<(SeatId, String), u64>,
    seat: SeatId,
    card_name: &str,
) {
    if matches!(card_name, "Dark Ritual" | "Thoughtseize") {
        MilestoneGameTracker::credit(out, seat, "native:cast-dark-ritual-or-thoughtseize", 1);
    }
    if matches!(card_name, "Counterspell" | "Brainstorm" | "Force of Will") {
        MilestoneGameTracker::credit(out, seat, "native:cast-blue-staple", 1);
    }
    if matches!(
        card_name,
        "Swords to Plowshares" | "Path to Exile" | "Wrath of God"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-white-staple", 1);
    }
    if matches!(
        card_name,
        "Llanowar Elves" | "Birds of Paradise" | "Craterhoof Behemoth"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-green-staple", 1);
    }
    if matches!(card_name, "Sol Ring" | "Mox Opal" | "Sensei's Divining Top") {
        MilestoneGameTracker::credit(out, seat, "native:cast-artifact-staple", 1);
    }
    if matches!(
        card_name,
        "Jace, the Mind Sculptor" | "Liliana of the Veil" | "Teferi, Hero of Dominaria"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-walker-staple", 1);
    }
    if matches!(
        card_name,
        "Grapeshot" | "Tendrils of Agony" | "Brain Freeze"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-storm-staple", 1);
    }
    if matches!(
        card_name,
        "Glistener Elf" | "Blighted Agent" | "Prologue to Phyresis"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-poison-staple", 1);
    }
    if matches!(
        card_name,
        "Glimpse the Unthinkable" | "Archive Trap" | "Maddening Cacophony"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-mill-staple", 1);
    }
    if matches!(
        card_name,
        "Sol Ring" | "Arcane Signet" | "Lightning Greaves"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-commander-staple", 1);
    }
}

fn build_winner_context(
    state: &GameState,
    evaluated: Option<&spellwake_engine::characteristics::EvaluatedCharacteristics>,
    winner: SeatId,
    turn_number: u64,
) -> WinnerTerminalContext {
    let winner_life = state
        .execution()
        .life_total(winner)
        .and_then(rules_int_to_i64)
        .unwrap_or(0);
    let mut winner_hand_count = 0u64;
    let mut winner_land_count = 0u64;
    let mut winner_planeswalker_count = 0u64;
    let mut winner_controls_blood_moon = false;

    if let Some(eval) = evaluated {
        for chars in eval.objects.values() {
            if chars.zone == ObjectZone::Hand(winner) {
                winner_hand_count += 1;
            }
            if chars.zone == ObjectZone::Battlefield && chars.controller == Some(winner) {
                if chars.current_types.contains(&CardType::Land) {
                    winner_land_count += 1;
                }
                if chars.current_types.contains(&CardType::Planeswalker) {
                    winner_planeswalker_count += 1;
                }
                if chars
                    .current_names
                    .iter()
                    .any(|n| n.as_str().eq_ignore_ascii_case("Blood Moon"))
                {
                    winner_controls_blood_moon = true;
                }
            }
        }
    }

    WinnerTerminalContext {
        winner_life,
        winner_hand_count,
        winner_land_count,
        winner_planeswalker_count,
        winner_controls_blood_moon,
        turn_number,
    }
}

fn event_actor_seat(cause: &EventCause, state: &GameState) -> Option<SeatId> {
    match cause {
        EventCause::TurnFaceUp { actor, .. }
        | EventCause::Foretell { actor, .. }
        | EventCause::Suspend { actor, .. } => Some(*actor),
        _ => Some(state.execution().window().active_player()),
    }
}

fn is_life_payment_cause(cause: &EventCause, _player: SeatId) -> bool {
    matches!(
        cause,
        EventCause::CastLifePayment { .. }
            | EventCause::ActivatedAbilityCost { .. }
            | EventCause::ManaAbilityCost { .. }
            | EventCause::Instruction { .. }
    )
}

fn rules_int_to_i64(value: &RulesInteger) -> Option<i64> {
    String::from(value.clone()).parse::<i64>().ok()
}

fn rules_int_to_u64(value: &RulesInteger) -> Option<u64> {
    value.to_usize().map(|n| n as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(index: u32) -> SeatId {
        SeatId(index)
    }

    #[test]
    fn card_name_to_slug_matches_all_33_alt_win_cons_and_staples() {
        let cases = [
            ("Lightning Bolt", "lightning-bolt"),
            ("Thassa's Oracle", "thassas-oracle"),
            ("Laboratory Maniac", "laboratory-maniac"),
            ("Jace, Wielder of Mysteries", "jace-wielder-of-mysteries"),
            ("Approach of the Second Sun", "approach-of-the-second-sun"),
            ("Felidar Sovereign", "felidar-sovereign"),
            ("Test of Endurance", "test-of-endurance"),
            ("Simic Ascendancy", "simic-ascendancy"),
            ("Revel in Riches", "revel-in-riches"),
            ("Mechanized Production", "mechanized-production"),
            ("Maze's End", "mazes-end"),
            ("Hellkite Tyrant", "hellkite-tyrant"),
            ("Halo Fountain", "halo-fountain"),
            ("Biovisionary", "biovisionary"),
            ("Triskaidekaphile", "triskaidekaphile"),
            ("Twenty-Toed Toad", "twenty-toed-toad"),
            ("Epic Struggle", "epic-struggle"),
            ("Mortal Combat", "mortal-combat"),
            ("Liliana's Contract", "lilianas-contract"),
            ("Mayael's Aria", "mayaels-aria"),
            ("Helix Pinnacle", "helix-pinnacle"),
            ("Darksteel Reactor", "darksteel-reactor"),
            ("Fblthp, Impossibly Lost", "fblthp-impossibly-lost"),
            ("Call the Spirit Dragons", "call-the-spirit-dragons"),
            ("Coalition Victory", "coalition-victory"),
            (
                "Central Elevator // Promising Stairs",
                "central-elevator-promising-stairs",
            ),
            ("Chance Encounter", "chance-encounter"),
            ("Azor's Elocutors", "azors-elocutors"),
            ("Happily Ever After", "happily-ever-after"),
            ("Battle of Wits", "battle-of-wits"),
            ("Celestial Convergence", "celestial-convergence"),
            ("Near-Death Experience", "near-death-experience"),
            ("Barren Glory", "barren-glory"),
            ("Hedron Alignment", "hedron-alignment"),
        ];
        for (name, expected) in cases {
            assert_eq!(card_name_to_slug(name), expected, "mismatch for {name}");
        }
    }

    #[test]
    fn concession_never_emits_skill_or_nonconcede_facts() {
        let winner = seat(0);
        let mut tracker = MilestoneGameTracker::new(BTreeMap::from([(winner, 20)]));
        tracker.life_paid_this_turn.insert(winner, 18);
        tracker.spells_cast_this_turn.insert(winner, 16);
        tracker.casts_on_opponent_turn.insert(winner, 4);

        let ctx = WinnerTerminalContext {
            winner_life: 2,
            winner_hand_count: 0,
            winner_land_count: 10,
            winner_planeswalker_count: 5,
            winner_controls_blood_moon: true,
            turn_number: 2,
        };
        let mut out = BTreeMap::new();
        tracker.emit_win_cause_facts(&mut out, winner, &WinCause::Concession, &ctx);
        assert!(out.is_empty(), "concession must never emit skill facts");
    }

    #[test]
    fn zero_life_emits_exact_rdw_black_white_green_and_metalcraft_facts() {
        let winner = seat(0);
        let mut tracker = MilestoneGameTracker::new(BTreeMap::from([(winner, 20)]));
        tracker.life_paid_this_turn.insert(winner, 15);
        tracker.total_spells_cast_this_game.insert(winner, 9);

        let ctx = WinnerTerminalContext {
            winner_life: 4,
            winner_hand_count: 0,
            winner_land_count: 10,
            winner_planeswalker_count: 0,
            winner_controls_blood_moon: true,
            turn_number: 3,
        };
        let mut out = BTreeMap::new();
        tracker.emit_win_cause_facts(&mut out, winner, &WinCause::ZeroLife, &ctx);

        for expected in [
            "native:win-nonconcede",
            "native:win-zero-life",
            "native:win-zero-life-hellbent",
            "native:win-zero-life-turn-3",
            "native:win-blood-moon-or-price-of-progress",
            "native:win-zero-life-at-5-or-less",
            "native:win-zero-life-paid-15-same-turn",
            "native:win-zero-life-10-lands",
            "native:win-zero-life-colorless-only",
        ] {
            assert_eq!(
                out.get(&(winner, expected.to_owned())),
                Some(&1),
                "missing expected fact {expected}"
            );
        }
    }

    #[test]
    fn alt_win_effect_emits_card_specific_slug() {
        let winner = seat(0);
        let tracker = MilestoneGameTracker::new(BTreeMap::from([(winner, 20)]));
        let ctx = WinnerTerminalContext {
            winner_life: 20,
            turn_number: 5,
            ..WinnerTerminalContext::default()
        };
        let mut out = BTreeMap::new();
        tracker.emit_win_cause_facts(
            &mut out,
            winner,
            &WinCause::AltWinEffect {
                source_card_name: Some("Thassa's Oracle".to_owned()),
            },
            &ctx,
        );
        assert_eq!(
            out.get(&(winner, "native:win-by-effect".to_owned())),
            Some(&1)
        );
        assert_eq!(
            out.get(&(winner, "native:win-by-card:thassas-oracle".to_owned())),
            Some(&1)
        );
    }

    #[test]
    fn poison_deckout_and_commander_damage_emit_isolated_facts() {
        let winner = seat(0);
        let tracker = MilestoneGameTracker::new(BTreeMap::from([(winner, 40)]));
        let ctx = WinnerTerminalContext {
            winner_life: 40,
            turn_number: 2,
            ..WinnerTerminalContext::default()
        };

        let mut poison_out = BTreeMap::new();
        tracker.emit_win_cause_facts(&mut poison_out, winner, &WinCause::Poison, &ctx);
        assert_eq!(
            poison_out.get(&(winner, "native:win-poison".to_owned())),
            Some(&1)
        );
        assert_eq!(
            poison_out.get(&(winner, "native:win-poison-zero-combat".to_owned())),
            Some(&1)
        );
        assert_eq!(
            poison_out.get(&(winner, "native:win-poison-turn-2".to_owned())),
            Some(&1)
        );
        assert!(!poison_out.contains_key(&(winner, "native:win-zero-life".to_owned())));

        let mut deckout_out = BTreeMap::new();
        tracker.emit_win_cause_facts(&mut deckout_out, winner, &WinCause::DeckOut, &ctx);
        assert_eq!(
            deckout_out.get(&(winner, "native:win-deck-out".to_owned())),
            Some(&1)
        );
        assert_eq!(
            deckout_out.get(&(winner, "native:win-deck-out-turn-3".to_owned())),
            Some(&1)
        );

        let mut cmd_out = BTreeMap::new();
        tracker.emit_win_cause_facts(&mut cmd_out, winner, &WinCause::CommanderDamage, &ctx);
        assert_eq!(
            cmd_out.get(&(winner, "native:win-commander-damage".to_owned())),
            Some(&1)
        );
        assert_eq!(
            cmd_out.get(&(winner, "native:win-commander-damage-turn-4".to_owned())),
            Some(&1)
        );
    }
}
