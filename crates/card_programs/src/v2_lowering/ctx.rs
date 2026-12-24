//! Shared lowering context and executable-body accumulator for `v2_lowering`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock};

use spellwake_contracts::creature_types::{CreatureTypeId, CreatureTypeVocabulary};
use spellwake_engine::{
    activated::ActivatedAbilityId,
    characteristics::StaticAbilityId,
    land::LandType,
    mana::ManaAbilityId,
    program::{
        AffectedPlayers, ArtifactSubtype, BodyTarget, ControllerFilter, DamageAmountSpec,
        EnchantmentSubtype, EventValueKind, ExecutableBody, Instruction, MultiTargetSpec,
        ObjectFilter, PlaneswalkerSubtype, PlayerStatExpr, PlayerTargetFilter, ResolvingPlayer,
        SingleTargetKind, SpellSubtype, TargetBound, TargetChooser, TargetRelationConstraint,
        TargetSlotRelation, TargetSlotSpec, TargetZone, TriggeredAbilityId,
        ValueExpr as EngineValueExpr, ValueZone, ZoneReplacementAbilityId,
    },
    token::{TokenRecipients, TokenSize},
    toolbox::{
        BindingId, DamageTargetQuery, ExecValue, ObjectQuery, PlayerSelector, QueryZone,
        StackTargetSelector, TagKey, TagValue,
    },
};
use spellwake_oracle_compiler::{Vocabulary as OracleVocabulary, v2::ir::TargetCount};

use crate::v2_lowering::error::{LowerResult, LoweringError};

/// Cached [`OracleVocabulary`] keyed by [`CreatureTypeVocabulary`] identifier.
#[must_use]
pub(crate) fn cached_oracle_vocab(vocab: &CreatureTypeVocabulary) -> Arc<OracleVocabulary> {
    static CACHE: OnceLock<Mutex<BTreeMap<String, Arc<OracleVocabulary>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(BTreeMap::new()));
    let key = vocab.id().to_string();
    if let Ok(guard) = cache.lock()
        && let Some(hit) = guard.get(&key)
    {
        return Arc::clone(hit);
    }
    let built = Arc::new(OracleVocabulary::from_creature_members(vocab.members()));
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, Arc::clone(&built));
    }
    built
}

/// Per-mode flow snapshot for isolating sibling modes during modal lowering.
#[derive(Clone)]
pub(crate) struct ModeFlowSnapshot {
    has_object_target: bool,
    last_player_target: Option<ResolvingPlayer>,
    last_moved_binding: Option<BindingId>,
    last_reveal_binding: Option<BindingId>,
    last_look_or_reveal_binding: Option<BindingId>,
    last_put_into_hand_binding: Option<BindingId>,
    last_unchosen_binding: Option<BindingId>,
    last_exiled_pool_binding: Option<BindingId>,
    all_exiled_bindings: Vec<BindingId>,
    last_scanned_binding: Option<BindingId>,
    last_scanned_in_exile: bool,
    one_of_them_pool: Option<(BindingId, BindingId)>,
    last_succeeded_binding: Option<BindingId>,
    that_many_override: Option<spellwake_engine::program::ValueExpr>,
    self_antecedent: bool,
    last_antecedent_is_source: bool,
    attached_host_antecedent: bool,
}

/// Mutable per-face lowering context allocating deterministic ability IDs and `ExecEnv` slots.
pub(crate) struct LowerCtx<'a> {
    pub vocab: &'a CreatureTypeVocabulary,
    pub face_name: &'a str,
    /// True only for non-base-format tabletop/Un-set/Acorn/casual cards (`!card.required_by_base_formats`).
    /// Black-border base-format cards must NEVER emit Tabletop Honor System primitives.
    pub allow_tabletop_honor_system: bool,
    /// Creature subtypes listed in a preceding static ability on the same face (e.g. Auspicious Aquarium).
    pub card_preceding_subtype_list:
        Option<Vec<spellwake_contracts::creature_types::CreatureTypeId>>,
    /// Set when a die-roll table dispatch marker (`ResolveIndicatedTableEffect`,
    /// `ApplyIndicatedDieTableResult`) was lowered and must be consumed by `lower_die_roll_table_rows`.
    pub pending_die_table_dispatch: bool,
    /// Set when `SearchLibraryForIndicatedTableCard` was lowered and must be consumed by
    /// `lower_die_roll_table_rows` using `TableRowPayload::Filter` rows.
    pub pending_die_table_search: Option<DieTableSearchSpec>,
    /// Set when `SkipFutureUpkeepDiceRollsForSource` was lowered on this permanent so upkeep
    /// die-roll triggers check the `"skip_upkeep_dice_rolls"` track before rolling.
    pub has_skip_upkeep_dice_rolls: bool,
    pub next_mana_id: u64,
    pub next_activated_id: u64,
    pub next_triggered_id: u64,
    pub next_static_id: u64,
    pub next_replacement_id: u64,
    pub next_binding_slot: u16,
    pub in_trigger: bool,
    /// True while lowering a Ward keyword cost (`Ward—<cost>`, CR 702.21a) where second-person
    /// pronouns (`you`/`your`) and relative opponent comparisons refer to the Ward payer
    /// (`ResolvingPlayer::UniqueRelatedPlayer`) rather than the Ward permanent's controller.
    pub ward_payer_as_you: bool,
    pub trigger_has_participant: bool,
    pub trigger_has_object_subject: bool,
    pub intervening_died_card_filter: Option<spellwake_engine::program::ObjectFilter>,
    pub trigger_is_spell_cast: bool,
    pub trigger_is_self_spell_countered_or_fizzled: bool,
    pub trigger_is_saga_final_chapter: bool,
    pub trigger_is_scheme_set_in_motion: bool,
    /// True while lowering an ability granted to another permanent by a spell or ability.
    pub in_granted_ability: bool,
    pub trigger_is_stack_entry: bool,
    pub trigger_life_paid_to_activate: bool,
    pub trigger_damage_event: Option<EventValueKind>,
    pub trigger_spell_color_mana_symbols: Option<spellwake_engine::characteristics::Color>,
    pub has_object_target: bool,
    pub last_player_target: Option<ResolvingPlayer>,
    pub in_loop_player: bool,
    pub in_loop_object: Option<BindingId>,
    pub bound_x_slot: Option<BindingId>,
    pub last_moved_binding: Option<BindingId>,
    /// Binding slot of the most recent `RevealOnly` zone op; matches `last_moved_binding` iff the
    /// latest zone op was a reveal (not a non-reveal move).
    pub last_reveal_binding: Option<BindingId>,
    /// Binding slot of the most recent `RevealOnly` or `LookOnly` zone op (survives intervening
    /// battlefield sacrifice/destroy ops before `"from among those cards"`).
    pub last_look_or_reveal_binding: Option<BindingId>,
    pub per_player_life_paid_track: Option<String>,
    /// Most recent binding of cards moved into a player's hand (survives subsequent "put the rest into your graveyard" moves).
    pub last_put_into_hand_binding: Option<BindingId>,
    pub last_unchosen_binding: Option<BindingId>,
    pub source_is_aura: bool,
    pub source_is_multi_host_aura: bool,
    pub source_is_equipment: bool,
    /// Most recent exiled-pool binding (survives partial moves from the exiled pool, e.g. Aminatou's Augury).
    pub last_exiled_pool_binding: Option<BindingId>,
    /// All exile result bindings accumulated in the current resolution body, so
    /// "for each card exiled this way" covers sequential exile ops (e.g. Vulcan Mind-Meld).
    pub all_exiled_bindings: Vec<BindingId>,
    /// Full scanned-card binding from `ExileUntilReveal` (including non-matching revealed cards).
    pub last_scanned_binding: Option<BindingId>,
    /// Whether `last_scanned_binding` moved scanned cards into Exile (`true`) or left them in library via `RevealOnly` (`false`).
    pub last_scanned_in_exile: bool,
    /// Per-player prior-action count state track bound during a two-pass `ForEachPlayer` fusion
    /// (e.g. Mind Bomb: "3 minus the number of cards they discarded this way").
    pub player_prior_action_track: Option<(
        spellwake_oracle_compiler::v2::ir::PriorActionKind,
        spellwake_engine::toolbox::StateTrackKeySpec,
    )>,
    /// Source object filter from a preceding `BindVariable(ColorCount(filter))` ("those colors").
    pub last_color_source_filter: Option<spellwake_oracle_compiler::v2::ir::ObjectFilter>,
    /// Multi-chooser target bindings `(chooser, binding_id)` (e.g. Mogg Assassin).
    pub chosen_target_slots: Vec<(spellwake_oracle_compiler::v2::ir::PlayerRef, BindingId)>,
    pub last_guess_binding: Option<BindingId>,
    /// Binding holding the integer guessed by an opponent (`NumberGuessed`).
    pub last_guessed_number_binding: Option<BindingId>,
    /// Binding holding a chosen turn-damage source object for `ValueExpr::DamageDealtBySourceThisTurn { single_source: true }`.
    pub last_damage_source_binding: Option<BindingId>,
    /// Binding holding a `Bool` (`true` = land, `false` = nonland) for `choose land or nonland` + `FilterPredicate::OfChosenKind`.
    pub last_chosen_land_nonland_binding: Option<BindingId>,
    /// Per-alternative `Bool` bindings from the most recent `Cost::Or` optional payment (for `ConditionExpr::PlayerPaidOnlyCost`).
    pub last_paid_cost_option_bindings: Vec<(spellwake_oracle_compiler::v2::ir::Cost, BindingId)>,
    /// Binding holding a chosen attacked player or planeswalker (`ExecValue::Players` or `ExecValue::Objects`).
    pub last_chosen_defender_binding: Option<BindingId>,
    /// True while lowering an `AsYouCascade` static body where `AmongPriorCards` refers to `ObjectQuery::LastMoved`.
    pub inside_as_you_cascade: bool,
    pub one_of_them_pool: Option<(BindingId, BindingId)>,
    pub last_succeeded_binding: Option<BindingId>,
    /// Override expression for `ChoiceCount::UpToThatMany` inside a reflexive modal body (e.g. Tranquil Frillback).
    pub that_many_override: Option<spellwake_engine::program::ValueExpr>,
    pub exact_remove_counters: bool,
    pub self_antecedent: bool,
    pub last_antecedent_is_source: bool,
    pub attached_host_antecedent: bool,
    /// True when the enclosing trigger event involves the attached host (even when a distinct
    /// second creature is the `TriggerSubject`, e.g. "Whenever equipped creature blocks or
    /// becomes blocked by a creature, ..."). Allows explicit paired references (`BothPairedCreatures`,
    /// `FirstCreature`) to resolve the host while keeping ambiguous `that creature` on `TriggerSubject`.
    pub trigger_host_is_attached: bool,
    /// Reference for a paired-partner anaphora inside `BranchCondition(SubjectState(Paired))`.
    pub paired_partner_antecedent: Option<spellwake_engine::program::RelationReference>,
    /// Recipient filter introduced by `BranchCondition(PriorActionMatched(ExcessDamageThisWay, filter))`.
    pub excess_damage_filter: Option<spellwake_engine::program::ObjectFilter>,
    /// True after an immediate-cast instruction has been lowered earlier in the current body.
    pub cast_spell_in_body: bool,
    pub delayed_tag_key: Option<(TagKey, Option<spellwake_engine::toolbox::QueryZone>)>,
    pub delayed_other_tag_key: Option<(TagKey, Option<spellwake_engine::toolbox::QueryZone>)>,
    /// Disjunction of controlled-permanent filters from an enclosing `intervening_if` (e.g.
    /// `Done for the Day`: "if you control an Employee, a Performer, or a Robot ... If you control all three").
    pub listed_control_filters: Option<Vec<spellwake_engine::program::ObjectFilter>>,
    /// Player stat compared by an enclosing strict-unique-extremum intervening-if (e.g. Wild Mammoth, Sokenzan Renegade).
    pub extremum_player_stat: Option<spellwake_engine::toolbox::PlayerExtremumStat>,
    /// Battlefield object filter introduced by an enclosing trigger's intervening-if (e.g. Haphazard Bombardment, Quicksilver Fountain).
    pub intervening_if_object_filter: Option<spellwake_engine::program::ObjectFilter>,
    /// True when an enclosing trigger's intervening-if counts cards exiled with this source (e.g. Colfenor's Urn).
    pub intervening_if_linked_exile: bool,
    /// Count expression introduced by an enclosing trigger's intervening-if (e.g. Sawblade Skinripper:
    /// "if you sacrificed one or more permanents this turn, ... deals that much damage").
    pub intervening_if_count_expr: Option<spellwake_engine::program::ValueExpr>,
    /// Subtypes from a non-self trigger event filter while lowering an enclosing trigger's
    /// CR 603.4 intervening-if (e.g. `"Whenever a Mountain enters, if you control at least five
    /// other Mountains"`), so `"other <subtype>"` excludes the triggering object rather than self.
    pub intervening_if_non_self_subject_subtypes: Option<Vec<String>>,
    pub is_spell_body: bool,
    pub last_damage_was_self: bool,
    pub has_chosen_number: bool,
    /// Card-scoped flag: true when this permanent has an `As ~ enters, choose a number` choice
    /// persisted on the permanent's `entry_chosen_number` field.
    pub has_entry_chosen_number: bool,
    /// Value expression holding the amount of mana paid in a `PayAnyAmountMana` prompt
    /// (either `BoundInt(slot)` for a single payer or `StateTrackInt(key)` for multi-player Join forces).
    pub last_paid_mana_expr: Option<spellwake_engine::program::ValueExpr>,
    /// Active multi-player mana-payment accumulator track key when lowering a loop containing `PayAnyAmountMana`.
    pub paid_mana_accumulator_key: Option<spellwake_engine::toolbox::StateTrackKeySpec>,
    /// Enclosing `StartingWith` player for multi-player loop ordering (e.g. Join forces: "Starting with you, each player...").
    pub starting_with_player: Option<spellwake_oracle_compiler::v2::ir::PlayerRef>,
    pub use_unchosen_die_roll: bool,
    /// True while lowering the `then_body` of a `RolledDoubles` branch so `"that result"`
    /// reads the matching single-die face value rather than the sum of both dice.
    pub in_rolled_doubles_branch: bool,
    /// True inside a branch conditioned on mana spent to cast the spell (e.g.
    /// `"If eight or more mana was spent to cast that spell, ... deals that much damage"`),
    /// so `"that much"` resolves to `TriggeringSpellManaSpent` / `ManaSpentToCast` even after
    /// an intervening sacrifice/zone-move sets `last_moved_binding`.
    pub in_mana_spent_branch: bool,
    pub has_prior_damage: bool,
    /// True only when the current face has strictly one top-level ability and zero printed
    /// keywords, static abilities, or replacements, so `CopyException::HasThisAbility` is
    /// exact with `CopyExceptions::keep_abilities`.
    pub has_only_single_ability: bool,
    /// Binding holding the boolean result (`true` if a card was put into `zone`, `false` otherwise)
    /// for downstream `"If you didn't put a card into <zone> this way"` checks.
    pub last_zone_put: Option<(spellwake_oracle_compiler::v2::ir::ZoneKind, ZonePutTracker)>,
    /// Per-destination-zone binding of the most recent objects moved into that zone during this
    /// body, preserved across subsequent `"put the rest on the bottom of your library"` moves so
    /// `"If you put fewer than N <filter> onto <zone> this way"` reads the right batch.
    pub last_moved_to_zone: Vec<(spellwake_oracle_compiler::v2::ir::ZoneKind, BindingId)>,
    /// Monotonic counter incremented for each sequential effect statement in `lower_effects_into`,
    /// used to distinguish genuine CR 115.3 repeated `"target <filter>"` clauses across separate
    /// statements (e.g. Seeds of Strength) from multiple references within the same statement.
    pub effect_statement_seq: u32,
    /// Nesting depth inside structured control flow (`BranchCondition`, etc.) where
    /// `lower_step_with_target_dispatch` must NOT promote `acc` into `FixedTargetClause`.
    pub inside_control_flow_depth: usize,
    /// True when another ability or static on this face reads cards exiled with this source
    /// (CR 607 linked abilities, e.g. Imprint / Chrome Mox / Pit of Offerings), so exile ops
    /// emit `link_to_source: true`.
    pub link_exiles_to_source: bool,
    pub has_entry_chosen_permanent: bool,
    pub chooses_entry_card_type: bool,
    /// Ordered printed kicker costs on this face, used to map `KickedWith(cost)` conditions
    /// to deterministic `SourceStateExpr::KickedIndex(idx)`.
    pub kicker_costs: Vec<spellwake_oracle_compiler::v2::ir::Cost>,
    /// Printed mana-only alternative casting cost on this face (e.g. Strixhaven Mastery cycle),
    /// used to map `"If the {M} cost was paid"` (`EventCheckKind::ManaCostSpent(mc)`) to
    /// `SourceStateExpr::PaidAlternative` rather than checking mana spent to cast.
    pub card_alternative_mana_cost: Option<spellwake_oracle_compiler::v2::ir::ManaCost>,
    /// True after `PlayerMutation::Amass` runs in the current body so downstream value
    /// expressions can bind `ValueObjectRef::LastAmassedArmy`.
    pub last_amassed_army: bool,
    /// True when the current body targets a spell or stack entry (`BodyTarget::Spell` / `StackEntry`).
    pub has_spell_target: bool,
    /// True when the resolving spell has an additional cost that exiles a card/object (e.g. Draconic Intervention).
    pub has_exiled_cost_card: bool,
    /// True when the resolving spell has an additional cost that reveals/chooses a card/permanent (e.g. Dragon's Fire, Monstrous Emergence).
    pub has_revealed_cost_card: bool,
    /// True when the resolving ability or spell has a cost that discards a card (e.g. Pyromancy).
    pub has_discard_cost_card: bool,
    /// True when an activation or additional cost removed counters from a permanent.
    #[allow(dead_code)] // Populated and consumed by Step B2.2 cost/value lowering.
    pub last_counter_removed_cost: bool,
    /// True after an inline RemoveCounters instruction ran in the current body.
    pub last_counter_removed_in_body: bool,
    /// Binding slot holding a `CounterKind` chosen by `PromptDomain::CounterKindOn`
    /// in the current body (e.g. Aven Courier).
    pub last_chosen_counter_kind_binding: Option<BindingId>,
    /// True when an activation or additional cost tapped permanent(s).
    #[allow(dead_code)] // Populated and consumed by Step B2.2 cost/value lowering.
    pub last_tapped_cost: bool,
    /// True when an activation cost exiled object(s) (e.g. Primordial Mist).
    pub last_exiled_cost: bool,
    /// True when an activation cost sacrificed object(s) (e.g. The Guardian of Forever).
    pub last_sacrificed_cost: bool,
    pub last_sacrificed_selected_cost: bool,
    /// True after an inline energy payment ran in the current body.
    #[allow(dead_code)] // Consumed by Step B2.2 value lowering.
    pub last_energy_paid: bool,
    /// True after lowering a `HadCountersOnIt` check on a target object, so `ThatMany` resolves to that target's counter count.
    pub had_counters_target: bool,
    /// True after a damage-prevention instruction ran in the current body.
    #[allow(dead_code)] // Consumed by Step B2.2 value lowering.
    pub last_prevented_damage: bool,
    /// True after a creature-type choice instruction ran in the current body (including inside loops).
    pub has_chosen_creature_type_in_body: bool,
    /// True after a card-type or permanent-type choice instruction ran in the current body.
    pub has_chosen_card_type_in_body: bool,
    /// High-level event family of the enclosing trigger, if any.
    #[allow(dead_code)] // Populated and consumed by Step B2.2 trigger/value lowering.
    pub trigger_event_kind: Option<TriggerEventKind>,
    /// Ordered as-enters choice labels (`ChooseNamedOptions`) on this face, for `ChosenModeLabel`.
    #[allow(dead_code)] // Populated in card.rs and consumed in condition.rs/replacement.rs.
    pub entry_choice_labels: Vec<String>,
    /// Combinations of keywords offered by an as-enters `ChooseAbilitiesFromList` replacement.
    pub entry_chosen_ability_combos: Vec<Vec<spellwake_engine::characteristics::KeywordAbility>>,
    /// Ordered vote option labels from the most recent `Vote` effect in the current body.
    #[allow(dead_code)] // Populated in effect.rs and consumed in condition.rs/value.rs.
    pub vote_option_labels: Vec<String>,
    pub vote_most_binding: Option<BindingId>,
    pub vote_any_binding: Option<BindingId>,
    pub vote_loop_object_binding: Option<BindingId>,
    /// Captured `(lhs, rhs)` from an enclosing comparison for `ValueExpr::PriorDifference`.
    #[allow(dead_code)] // Populated in effect.rs and consumed in value.rs.
    pub prior_compare_diff: Option<(EngineValueExpr, EngineValueExpr)>,
    /// Active per-player chosen-objects `StateTrack` key for two-phase per-player choice
    /// followups (e.g. Caught in a Parallel Universe: "each player chooses a creature ...
    /// Each player creates a token that's a copy of the creature they chose").
    pub player_chosen_objects_track: Option<spellwake_engine::toolbox::StateTrackKeySpec>,
    /// Active per-player created-tokens `StateTrack` key for three-phase per-player choice
    /// followups (e.g. Human—Time Lord Meta-Crisis: Pass 2 stores `CreatedTokens`, Pass 3
    /// references `AnaphoraRef::ThatToken`).
    pub player_created_tokens_track: Option<spellwake_engine::toolbox::StateTrackKeySpec>,
    /// Captured object query from an enclosing `BranchCondition` count/existence check for
    /// `SubjectRef::OneOfThem` in the `then` branch (e.g. "If there are five or more Heads on
    /// the battlefield, tap two of them").
    pub condition_subject_query: Option<ObjectQuery>,
    /// Active binding for an enclosing `RepeatLoopSpec::color_loop` iteration.
    #[allow(dead_code)] // Populated and consumed by effect.rs / mutation.rs loop lowering.
    pub color_loop_binding: Option<BindingId>,
    /// Active binding for an enclosing `RepeatLoopSpec::counter_kind_loop` iteration.
    #[allow(dead_code)] // Populated and consumed by effect.rs / mutation.rs loop lowering.
    pub counter_kind_binding: Option<BindingId>,
    /// True when a subsequent effect in the enclosing sequence reads `CountPlayersWithCondition`
    /// over a prior player action (e.g. Wernog, Tempt with Mayhem).
    pub track_player_action_count: bool,
    /// True when `as_enters_body` on this face includes a sacrifice whose count was recorded into
    /// the source permanent's `"v2:as_enters_sacrificed"` object state track.
    pub has_as_enters_sacrifice: bool,
    /// True when this face has an entry or triggered ability that chooses a player/opponent into
    /// `entry_player_choices` (enabling `ControllerSelector::ChosenPlayer` on static abilities).
    pub source_has_player_choice: bool,
    /// Printed name of this card's meld partner when lowering a `layout == "meld"` part (CR 701.37).
    pub meld_partner_name: Option<String>,
    /// Explicit scope-carried binding environment for anaphora, player references, and pairs.
    pub bindings: BindingEnv,
}

/// Explicit scope-carried anaphora and binding environment propagated across sequential
/// effects, branches, loops, and replacement bodies.
#[derive(Debug, Clone, Default)]
pub(crate) struct BindingEnv {
    /// Enclosing `ZoneMetric { kind: DistinctCardTypes }` zone ref for `ValueExpr::ThoseCardTypesCount`.
    pub prior_zone_card_types: Option<spellwake_oracle_compiler::v2::ir::ZoneRef>,
    /// Most recent `SeparateIntoPiles` partition: `(tag_key, pile_count)`.
    pub last_partition: Option<(TagKey, u8)>,
    /// True inside the `then` branch of `ConditionFlag::PlayersTiedForFewest` so anaphoric
    /// `ThosePlayers` ("each ...") selects every player tied for the minimum secret number.
    pub those_players_secret_min_tied: bool,
    /// True after a `SecretChoiceDomain::Number` instruction was lowered in the current body
    /// so `ConditionFlag::PlayersTiedForFewest` and `PlayerRef::EachPlayerWithFewest` only
    /// lower when secret-number tracks are actually populated (fail-closed otherwise).
    pub has_secret_number_choice: bool,
    /// Most recent chosen/other pile pair `(chosen_pile, other_pile)` from `ChoosePile` or `OnePile`.
    pub last_chosen_pile: Option<(BindingId, BindingId)>,
    pub last_explicit_piles: Option<(BindingId, BindingId)>,
    /// Most recent `DivideCreaturesIntoLabeledPiles` partition tag id and pile labels (e.g. Raging River).
    pub last_labeled_pile_tag: Option<(u16, Vec<String>)>,
    /// Count expression of the most recent multi-coin flip (`CoinFlipMode::Count`), used by
    /// `ForEachDomain::CoinFlipOutcome { won: false }` to compute `total - CoinFlipsWon`.
    pub last_coin_flip_count: Option<EngineValueExpr>,
    /// Most recent `PromptChoice(ChooseCharacteristic(Color))` binding in the current body.
    pub last_chosen_color: Option<BindingId>,
    /// Most recent `PromptChoice(ChooseCharacteristic(Direction))` binding in the current body.
    pub last_chosen_direction: Option<BindingId>,
    /// Most recent `PromptChoice(ChooseCharacteristic(Letter))` binding in the current body.
    pub last_chosen_letter: Option<BindingId>,
    /// Most recent `PromptChoice(PromptDomain::Text { .. })` binding in the current body.
    pub last_chosen_text: Option<BindingId>,
    /// Most recent `PromptChoice(PromptDomain::Artist | ArtistExcluding(_))` binding in the current body.
    pub last_chosen_artist: Option<BindingId>,
    /// Most recent Space Sculptor sector choice binding (`0=Alpha, 1=Beta, 2=Gamma`) in the current body.
    pub last_chosen_sector: Option<BindingId>,
    pub last_chosen_keyword_text_binding: Option<BindingId>,
    pub last_secret_guess_pair: Option<(BindingId, BindingId)>,
    /// Binding holding `ExecValue::Bool(correct)` from `EvaluateNotedWordGuess` (`Hangman`).
    pub last_guess_correct_binding: Option<BindingId>,
    /// Binding holding `ExecValue::CardName` from `ChooseRandomCardName` (`Discord, Lord of Disharmony`).
    pub last_random_card_name_binding: Option<BindingId>,
    /// Binding holding a `Bool` (`true` iff the card played via `PlaysChosenCardIfAble` was cast as a spell).
    pub last_played_as_spell_binding: Option<BindingId>,
    /// True while lowering a delayed event trigger (`Effect::DelayedTrigger`).
    pub in_delayed_trigger: bool,
    /// Most recent `PromptChoice(PromptDomain::Players { .. })` binding in the current body.
    pub last_player_choice_binding: Option<BindingId>,
    /// Player group whose hands were revealed by a preceding `Reveal(HandOf(_))` zone op
    /// (e.g. Every Hope Shall Vanish: "each opponent reveals their hand. Choose a nonland card from each of those hands.").
    pub last_revealed_player_group: Option<AffectedPlayers>,
    /// Enclosing `Optional` actor selector while lowering an optional body (e.g., `Bow to My Command`
    /// where opponents choose which of their creatures to tap inside "they may tap ...").
    pub optional_actor_selector: Option<spellwake_engine::toolbox::PlayerSelector>,
    /// True while lowering a delayed trigger inside a player-scoped duration (e.g. "until the end
    /// of defending player's next turn, whenever that player casts a spell..."), so `ThatPlayer`
    /// in the delayed trigger's event lowers to `TriggerPlayerScope::Specific(None)`.
    pub in_bound_player_delayed_trigger: bool,
    /// True while lowering the body of a delayed `PlayerLosesGame` trigger so past-tense
    /// permanents-controlled queries resolve against CR 800.4a loss snapshots.
    pub in_player_loses_game_trigger: bool,
    /// Most recent `PromptChoice(ChooseCharacteristic(Number*))` binding in the current body.
    pub last_chosen_number: Option<BindingId>,
    /// Explicit `PlayerSelector` override for `v2::PlayerRef::ThatPlayer` when a prior effect
    /// referenced a seating-order player (e.g. Barroom Brawl).
    pub that_player_selector: Option<PlayerSelector>,
    /// True after a `CreateTokens` instruction ran in the current body (for nested `OneOfThem`).
    pub has_created_tokens: bool,
    /// Controller-scoped `StateTrackKeySpec` counting how many players accepted/succeeded in
    /// the most recent multi-player optional loop.
    pub last_player_action_count_key: Option<spellwake_engine::toolbox::StateTrackKeySpec>,
    /// Source-scoped `StateTrackKeySpec` counting cumulative counters placed across a repeated
    /// counter-placement sequence (e.g. Kathril, Aspect Warper).
    pub last_counters_placed_key: Option<spellwake_engine::toolbox::StateTrackKeySpec>,
    /// Multi-target player slot bindings for `PlayerRef::FirstPlayer` and `PlayerRef::SecondPlayer`
    /// (e.g. "Choose target player and another target player. The first player ... the second player ...").
    pub first_player_binding: Option<BindingId>,
    pub second_player_binding: Option<BindingId>,
    /// Binding holding the chosen option index from the most recent `ChooseFromNamedOptions`.
    pub last_option_choice_binding: Option<BindingId>,
    /// Player ref that made the most recent `ChooseFromNamedOptions` choice.
    pub last_option_chooser: Option<spellwake_oracle_compiler::v2::ir::PlayerRef>,
    /// Option labels from the most recent in-body `ChooseFromNamedOptions`.
    pub last_option_labels: Vec<String>,
    /// Binding holding the boolean result of the most recent Tabletop Honor System Yes/No prompt.
    pub last_tabletop_yes_no_binding: Option<BindingId>,
    /// Binding holding the result of the most recent `AskPersonOutsideTheGame` prompt.
    pub last_bystander_binding: Option<BindingId>,
    /// Binding holding the integer result of the most recent Tabletop Honor System numeric prompt.
    pub last_tabletop_number_binding: Option<BindingId>,
    /// Binding holding the freeform word chosen via `CharacteristicKind::Word` in the current body.
    pub last_chosen_word: Option<BindingId>,
    /// Binding holding the object(s) most recently chosen by a player via `ChoiceKind::ChooseObject`.
    pub last_player_chosen_object_binding: Option<BindingId>,
    /// Binding holding the destination permanent of a two-permanent `MoveCounters` ("onto another").
    pub second_permanent_binding: Option<BindingId>,
    /// Bindings for `Applejack` (`ExternalObjectHasTrait`): wings & horn answers so `Neither` is
    /// deterministically `!wings && !horn` without a redundant third prompt.
    pub external_object_wings_binding: Option<BindingId>,
    pub external_object_horn_binding: Option<BindingId>,
    /// Binding holding the starting subgame cards chosen for `Tug of War`.
    pub last_subgame_starting_cards_binding: Option<BindingId>,
    /// Values enumerated by preceding `RolledAnyOf` branches in the same body (`Spark Fiend`),
    /// so `RolledAnyOtherTotal` is deterministically `!(last_die_roll in enumerated)`.
    pub last_rolled_any_of_values: Vec<u32>,
    /// Binding holding the letter count of a word spelled from controlled permanent initials (`Goblin Cruciverbalist`).
    pub last_spelled_word_len_binding: Option<BindingId>,
    /// Binding holding the combined modal double-faced card created by `PutBackToBackInSameSleeve` (`Blurry Visionary`).
    pub combined_mdfc_slot: Option<BindingId>,
    /// Binding holding objects shuffled face down by `ShuffleObjectsFaceDown` (`Jalum Grifter`).
    pub last_shuffled_face_down_binding: Option<BindingId>,
    /// Binding holding the object chosen by `ChooseOneOfFaceDownCards` (`Jalum Grifter`).
    pub last_chosen_face_down_binding: Option<BindingId>,
    /// Binding holding the card name chosen by `ChooseFilteredCardName` (`Killer Cosplay`).
    pub last_chosen_card_name_binding: Option<BindingId>,
    /// Most recent mill result binding (survives subsequent moves from milled cards).
    pub last_milled_binding: Option<BindingId>,
    /// Most recent draw result binding (survives subsequent moves and isolates drawn cards from prior object choices).
    pub last_drawn_binding: Option<BindingId>,
    /// A draw whose requested count came from the damage that triggered this body.
    pub damage_draw_binding: Option<BindingId>,
    /// Most recent discard result binding (survives subsequent draws/moves, e.g. Chains of Mephistopheles).
    pub last_discarded_binding: Option<BindingId>,
}

/// Parameters captured by `SearchLibraryForIndicatedTableCard` (`Goblin Tutor`) so
/// `lower_die_roll_table_rows` can synthesize each die-roll band's `SearchLibrary` body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DieTableSearchSpec {
    pub player: spellwake_oracle_compiler::v2::ir::PlayerRef,
    pub reveal: bool,
    pub destination: spellwake_oracle_compiler::v2::ir::ZoneKind,
    pub shuffle: bool,
}

/// High-level classification of an enclosing trigger event for downstream value lowering.
#[allow(dead_code)] // Shared trigger-event classification for Step B2.2 trigger/value lowering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TriggerEventKind {
    Damage,
    Dies,
    ZoneChange,
    SpellCast,
    LifeChange,
    AttackOrBlock,
    Counter,
    StatusChange,
    Other,
}

/// How `"If you didn't put a card into <zone> this way"` observes whether a prior zone move succeeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ZonePutTracker {
    /// Read a dedicated `ExecEnv` bool binding pre-initialized to `false` before optional/branched moves.
    BoundBool(BindingId),
    /// Read `EventValueKind::LastActionSucceeded` set by `Instruction::SearchLibrary`.
    LastActionSucceeded,
}

impl<'a> LowerCtx<'a> {
    #[must_use]
    pub fn new(vocab: &'a CreatureTypeVocabulary, _card_name: &'a str, face_name: &'a str) -> Self {
        Self {
            vocab,
            face_name,
            allow_tabletop_honor_system: false,
            card_preceding_subtype_list: None,
            pending_die_table_dispatch: false,
            pending_die_table_search: None,
            has_skip_upkeep_dice_rolls: false,
            next_mana_id: 1_000,
            next_activated_id: 1_000,
            next_triggered_id: 1_000,
            next_static_id: 1_000,
            next_replacement_id: 1_000,
            next_binding_slot: 1,
            in_trigger: false,
            ward_payer_as_you: false,
            trigger_has_participant: true,
            trigger_has_object_subject: true,
            intervening_died_card_filter: None,
            trigger_is_spell_cast: false,
            trigger_is_self_spell_countered_or_fizzled: false,
            trigger_is_saga_final_chapter: false,
            trigger_is_scheme_set_in_motion: false,
            in_granted_ability: false,
            trigger_is_stack_entry: false,
            trigger_life_paid_to_activate: false,
            trigger_damage_event: None,
            trigger_spell_color_mana_symbols: None,
            has_object_target: false,
            last_player_target: None,
            in_loop_player: false,
            in_loop_object: None,
            bound_x_slot: None,
            last_moved_binding: None,
            last_reveal_binding: None,
            last_look_or_reveal_binding: None,
            per_player_life_paid_track: None,
            last_put_into_hand_binding: None,
            last_unchosen_binding: None,
            source_is_aura: false,
            source_is_multi_host_aura: false,
            source_is_equipment: false,
            last_exiled_pool_binding: None,
            all_exiled_bindings: Vec::new(),
            last_scanned_binding: None,
            last_scanned_in_exile: false,
            player_prior_action_track: None,
            last_color_source_filter: None,
            chosen_target_slots: Vec::new(),
            last_guess_binding: None,
            last_guessed_number_binding: None,
            last_damage_source_binding: None,
            last_chosen_land_nonland_binding: None,
            last_paid_cost_option_bindings: Vec::new(),
            last_chosen_defender_binding: None,
            inside_as_you_cascade: false,
            one_of_them_pool: None,
            last_succeeded_binding: None,
            that_many_override: None,
            exact_remove_counters: false,
            self_antecedent: false,
            last_antecedent_is_source: false,
            attached_host_antecedent: false,
            trigger_host_is_attached: false,
            paired_partner_antecedent: None,
            excess_damage_filter: None,
            cast_spell_in_body: false,
            delayed_tag_key: None,
            delayed_other_tag_key: None,
            listed_control_filters: None,
            extremum_player_stat: None,
            intervening_if_object_filter: None,
            intervening_if_linked_exile: false,
            intervening_if_count_expr: None,
            intervening_if_non_self_subject_subtypes: None,
            is_spell_body: false,
            last_damage_was_self: false,
            has_chosen_number: false,
            has_entry_chosen_number: false,
            last_paid_mana_expr: None,
            paid_mana_accumulator_key: None,
            starting_with_player: None,
            use_unchosen_die_roll: false,
            in_rolled_doubles_branch: false,
            in_mana_spent_branch: false,
            has_prior_damage: false,
            has_only_single_ability: false,
            last_zone_put: None,
            last_moved_to_zone: Vec::new(),
            effect_statement_seq: 0,
            inside_control_flow_depth: 0,
            link_exiles_to_source: false,
            has_entry_chosen_permanent: false,
            chooses_entry_card_type: false,
            kicker_costs: Vec::new(),
            last_amassed_army: false,
            has_spell_target: false,
            has_exiled_cost_card: false,
            has_revealed_cost_card: false,
            has_discard_cost_card: false,
            last_counter_removed_cost: false,
            last_counter_removed_in_body: false,
            last_chosen_counter_kind_binding: None,
            last_tapped_cost: false,
            last_exiled_cost: false,
            last_sacrificed_cost: false,
            last_sacrificed_selected_cost: false,
            last_energy_paid: false,
            had_counters_target: false,
            last_prevented_damage: false,
            has_chosen_creature_type_in_body: false,
            has_chosen_card_type_in_body: false,
            trigger_event_kind: None,
            entry_choice_labels: Vec::new(),
            entry_chosen_ability_combos: Vec::new(),
            vote_option_labels: Vec::new(),
            vote_most_binding: None,
            vote_any_binding: None,
            vote_loop_object_binding: None,
            prior_compare_diff: None,
            player_chosen_objects_track: None,
            player_created_tokens_track: None,
            condition_subject_query: None,
            color_loop_binding: None,
            counter_kind_binding: None,
            track_player_action_count: false,
            has_as_enters_sacrifice: false,
            source_has_player_choice: false,
            meld_partner_name: None,
            card_alternative_mana_cost: None,
            bindings: BindingEnv::default(),
        }
    }

    /// Look up an as-enters named option label (case-insensitive) and return its 0-based index.
    #[allow(dead_code)]
    #[must_use]
    pub fn lookup_entry_choice_label(&self, label: &str) -> Option<u8> {
        self.entry_choice_labels
            .iter()
            .position(|l| l.eq_ignore_ascii_case(label))
            .and_then(|idx| u8::try_from(idx).ok())
    }

    /// Look up a vote option label (case-insensitive) from the latest vote and return its 0-based index.
    #[allow(dead_code)]
    #[must_use]
    pub fn lookup_vote_option_label(&self, label: &str) -> Option<u8> {
        self.vote_option_labels
            .iter()
            .position(|l| l.eq_ignore_ascii_case(label))
            .and_then(|idx| u8::try_from(idx).ok())
    }

    /// Look up an option label (case-insensitive) from the latest in-body `ChooseFromNamedOptions`.
    #[must_use]
    pub fn lookup_last_option_label(&self, label: &str) -> Option<u8> {
        self.bindings
            .last_option_labels
            .iter()
            .position(|l| l.eq_ignore_ascii_case(label))
            .and_then(|idx| u8::try_from(idx).ok())
    }

    fn reset_body_target_state(&mut self) {
        self.has_object_target = false;
        self.has_spell_target = false;
        self.last_player_target = None;
        self.trigger_damage_event = None;
        self.trigger_spell_color_mana_symbols = None;
        self.self_antecedent = false;
        self.last_antecedent_is_source = false;
        self.attached_host_antecedent = false;
        self.trigger_host_is_attached = false;
        self.one_of_them_pool = None;
        self.delayed_tag_key = None;
        self.delayed_other_tag_key = None;
        self.listed_control_filters = None;
        self.last_damage_was_self = false;
        self.has_chosen_number = false;
        self.last_paid_mana_expr = None;
        self.paid_mana_accumulator_key = None;
        self.starting_with_player = None;
        self.use_unchosen_die_roll = false;
        self.in_rolled_doubles_branch = false;
        self.in_mana_spent_branch = false;
        self.has_prior_damage = false;
        self.last_zone_put = None;
        self.last_moved_to_zone.clear();
        self.inside_control_flow_depth = 0;
        self.last_amassed_army = false;
        self.last_counter_removed_cost = false;
        self.last_counter_removed_in_body = false;
        self.last_chosen_counter_kind_binding = None;
        self.bindings = BindingEnv::default();
        self.last_tapped_cost = false;
        self.last_exiled_cost = false;
        self.last_sacrificed_cost = false;
        self.last_sacrificed_selected_cost = false;
        self.last_energy_paid = false;
        self.had_counters_target = false;
        self.last_prevented_damage = false;
        self.has_chosen_creature_type_in_body = false;
        self.has_chosen_card_type_in_body = false;
        self.trigger_event_kind = None;
        self.color_loop_binding = None;
        self.counter_kind_binding = None;
        self.last_exiled_pool_binding = None;
        self.all_exiled_bindings.clear();
        self.last_put_into_hand_binding = None;
        self.last_scanned_binding = None;
        self.last_scanned_in_exile = false;
        self.player_prior_action_track = None;
        self.last_color_source_filter = None;
        self.chosen_target_slots.clear();
    }

    pub fn record_zone_move(
        &mut self,
        zone: spellwake_oracle_compiler::v2::ir::ZoneKind,
        binding: BindingId,
    ) {
        if let Some((_, slot)) = self.last_moved_to_zone.iter_mut().find(|(z, _)| *z == zone) {
            *slot = binding;
        } else {
            self.last_moved_to_zone.push((zone, binding));
        }
    }

    #[must_use]
    pub fn last_moved_to_zone(
        &self,
        zone: spellwake_oracle_compiler::v2::ir::ZoneKind,
    ) -> Option<BindingId> {
        self.last_moved_to_zone
            .iter()
            .find_map(|(z, slot)| (*z == zone).then_some(*slot))
    }

    /// Resolve the active `OneOfThem` pool binding: when the prior instruction was itself a
    /// `OneOfThem` split whose `moved_id` is still `self.last_moved_binding`, return the
    /// remaining unchosen pool; otherwise return `self.last_moved_binding`.
    #[must_use]
    pub fn resolve_one_of_them_binding(&self) -> Option<BindingId> {
        if let Some((expected_moved, remaining_pool)) = self.one_of_them_pool
            && self.last_moved_binding == Some(expected_moved)
        {
            return Some(remaining_pool);
        }
        self.last_moved_binding
    }

    /// Run `f` with a clean inner lowering context for granted permanent/emblem abilities,
    /// clearing outer spell-body, target, trigger, loop, and binding state while keeping
    /// ability-ID and binding-slot allocation monotonic and restoring the outer context afterward.
    pub fn with_granted_ability_ctx<T>(
        &mut self,
        self_antecedent: bool,
        f: impl FnOnce(&mut LowerCtx<'_>) -> T,
    ) -> T {
        let mut inner = LowerCtx::new(self.vocab, "", self.face_name);
        inner.next_mana_id = self.next_mana_id;
        inner.next_activated_id = self.next_activated_id;
        inner.next_triggered_id = self.next_triggered_id;
        inner.next_static_id = self.next_static_id;
        inner.next_replacement_id = self.next_replacement_id;
        inner.next_binding_slot = self.next_binding_slot;
        inner.has_only_single_ability = self.has_only_single_ability;
        inner.self_antecedent = self_antecedent;
        inner.in_granted_ability = true;
        inner.allow_tabletop_honor_system = self.allow_tabletop_honor_system;
        let res = f(&mut inner);
        self.next_mana_id = inner.next_mana_id;
        self.next_activated_id = inner.next_activated_id;
        self.next_triggered_id = inner.next_triggered_id;
        self.next_static_id = inner.next_static_id;
        self.next_replacement_id = inner.next_replacement_id;
        self.next_binding_slot = inner.next_binding_slot;
        res
    }

    /// Enforce strict isolation of Tabletop Honor System primitives from deterministic black-border
    /// base-format cards.
    pub fn require_tabletop_honor_system(&self) -> LowerResult<()> {
        if self.allow_tabletop_honor_system {
            Ok(())
        } else {
            Err(LoweringError::Unsupported(
                "v2:honor-system:black-border-forbidden",
            ))
        }
    }

    /// Snapshot of per-body flow bindings so sibling modal branches cannot leak prior-action
    /// bindings (e.g. Mode 0's `last_moved_binding` into Mode 1's `"It"` resolution) while keeping
    /// `next_binding_slot` monotonic across modes.
    pub fn snapshot_mode_flow_state(&self) -> ModeFlowSnapshot {
        ModeFlowSnapshot {
            has_object_target: self.has_object_target,
            last_player_target: self.last_player_target,
            last_moved_binding: self.last_moved_binding,
            last_reveal_binding: self.last_reveal_binding,
            last_look_or_reveal_binding: self.last_look_or_reveal_binding,
            last_put_into_hand_binding: self.last_put_into_hand_binding,
            last_unchosen_binding: self.last_unchosen_binding,
            last_exiled_pool_binding: self.last_exiled_pool_binding,
            all_exiled_bindings: self.all_exiled_bindings.clone(),
            last_scanned_binding: self.last_scanned_binding,
            last_scanned_in_exile: self.last_scanned_in_exile,
            one_of_them_pool: self.one_of_them_pool,
            last_succeeded_binding: self.last_succeeded_binding,
            that_many_override: self.that_many_override.clone(),
            self_antecedent: self.self_antecedent,
            last_antecedent_is_source: self.last_antecedent_is_source,
            attached_host_antecedent: self.attached_host_antecedent,
        }
    }

    pub fn restore_mode_flow_state(&mut self, snap: &ModeFlowSnapshot) {
        self.reset_body_target_state();
        self.has_object_target = snap.has_object_target;
        self.last_player_target = snap.last_player_target;
        self.last_moved_binding = snap.last_moved_binding;
        self.last_reveal_binding = snap.last_reveal_binding;
        self.last_look_or_reveal_binding = snap.last_look_or_reveal_binding;
        self.last_put_into_hand_binding = snap.last_put_into_hand_binding;
        self.last_unchosen_binding = snap.last_unchosen_binding;
        self.last_exiled_pool_binding = snap.last_exiled_pool_binding;
        self.all_exiled_bindings = snap.all_exiled_bindings.clone();
        self.last_scanned_binding = snap.last_scanned_binding;
        self.last_scanned_in_exile = snap.last_scanned_in_exile;
        self.one_of_them_pool = snap.one_of_them_pool;
        self.last_succeeded_binding = snap.last_succeeded_binding;
        self.that_many_override = snap.that_many_override.clone();
        self.self_antecedent = snap.self_antecedent;
        self.last_antecedent_is_source = snap.last_antecedent_is_source;
        self.attached_host_antecedent = snap.attached_host_antecedent;
    }

    pub fn alloc_mana_id(&mut self) -> ManaAbilityId {
        self.reset_body_target_state();
        let id = ManaAbilityId(self.next_mana_id);
        self.next_mana_id += 1;
        id
    }

    pub fn alloc_activated_id(&mut self) -> ActivatedAbilityId {
        self.reset_body_target_state();
        self.last_moved_binding = None;
        self.last_reveal_binding = None;
        self.last_look_or_reveal_binding = None;
        self.last_unchosen_binding = None;
        self.last_succeeded_binding = None;
        self.that_many_override = None;
        let id = ActivatedAbilityId(self.next_activated_id);
        self.next_activated_id += 1;
        id
    }

    pub fn alloc_triggered_id(&mut self) -> TriggeredAbilityId {
        self.reset_body_target_state();
        self.last_moved_binding = None;
        self.last_reveal_binding = None;
        self.last_look_or_reveal_binding = None;
        self.last_unchosen_binding = None;
        self.last_succeeded_binding = None;
        self.that_many_override = None;
        let id = TriggeredAbilityId(self.next_triggered_id);
        self.next_triggered_id += 1;
        id
    }

    pub fn alloc_static_id(&mut self) -> StaticAbilityId {
        self.reset_body_target_state();
        let id = StaticAbilityId(self.next_static_id);
        self.next_static_id += 1;
        id
    }

    pub fn alloc_replacement_id(&mut self) -> ZoneReplacementAbilityId {
        self.reset_body_target_state();
        let id = ZoneReplacementAbilityId(self.next_replacement_id);
        self.next_replacement_id += 1;
        id
    }

    pub fn alloc_binding(&mut self) -> LowerResult<BindingId> {
        if self.next_binding_slot >= u16::MAX - 16 {
            return Err(LoweringError::Unsupported("v2:binding-slot-overflow"));
        }
        let id = BindingId(self.next_binding_slot);
        self.next_binding_slot += 1;
        Ok(id)
    }

    pub fn lookup_creature_type(&self, raw: &str) -> Option<CreatureTypeId> {
        if let Some(id) = self.vocab.resolve_label_normalized_apostrophe(raw) {
            return Some(id);
        }
        let mut chars = raw.chars();
        let first = chars.next()?;
        let mut titled = String::with_capacity(raw.len());
        titled.extend(first.to_uppercase());
        titled.push_str(&chars.as_str().to_ascii_lowercase());
        if let Some(id) = self.vocab.resolve_label_normalized_apostrophe(&titled) {
            return Some(id);
        }
        self.vocab
            .members()
            .iter()
            .find(|m| m.eq_ignore_ascii_case(raw))
            .and_then(|m| self.vocab.resolve_label_normalized_apostrophe(m))
    }

    #[must_use]
    pub fn lookup_land_type(raw: &str) -> Option<LandType> {
        let lower = raw.to_ascii_lowercase();
        match lower.as_str() {
            "plains" => Some(LandType::Plains),
            "island" => Some(LandType::Island),
            "swamp" => Some(LandType::Swamp),
            "mountain" => Some(LandType::Mountain),
            "forest" => Some(LandType::Forest),
            "desert" => Some(LandType::Desert),
            "dimension" => Some(LandType::Dimension),
            "gate" => Some(LandType::Gate),
            "lair" => Some(LandType::Lair),
            "locus" => Some(LandType::Locus),
            "mine" => Some(LandType::Mine),
            "power-plant" => Some(LandType::PowerPlant),
            "sphere" => Some(LandType::Sphere),
            "tower" => Some(LandType::Tower),
            "urza's" | "urzas" => Some(LandType::Urzas),
            "cave" => Some(LandType::Cave),
            "town" => Some(LandType::Town),
            "planet" => Some(LandType::Planet),
            _ => None,
        }
    }

    #[must_use]
    pub fn lookup_artifact_subtype(raw: &str) -> Option<ArtifactSubtype> {
        match raw.to_ascii_lowercase().as_str() {
            "attraction" => Some(ArtifactSubtype::Attraction),
            "blood" => Some(ArtifactSubtype::Blood),
            "bobblehead" => Some(ArtifactSubtype::Bobblehead),
            "book" => Some(ArtifactSubtype::Book),
            "clue" => Some(ArtifactSubtype::Clue),
            "communicator" => Some(ArtifactSubtype::Communicator),
            "contraption" => Some(ArtifactSubtype::Contraption),
            "equipment" => Some(ArtifactSubtype::Equipment),
            "food" => Some(ArtifactSubtype::Food),
            "fortification" => Some(ArtifactSubtype::Fortification),
            "gold" => Some(ArtifactSubtype::Gold),
            "incubator" => Some(ArtifactSubtype::Incubator),
            "junk" => Some(ArtifactSubtype::Junk),
            "lander" => Some(ArtifactSubtype::Lander),
            "map" => Some(ArtifactSubtype::Map),
            "mutagen" => Some(ArtifactSubtype::Mutagen),
            "powerstone" => Some(ArtifactSubtype::Powerstone),
            "shard" => Some(ArtifactSubtype::Shard),
            "spacecraft" => Some(ArtifactSubtype::Spacecraft),
            "treasure" => Some(ArtifactSubtype::Treasure),
            "vehicle" => Some(ArtifactSubtype::Vehicle),
            _ => None,
        }
    }

    #[must_use]
    pub fn lookup_enchantment_subtype(raw: &str) -> Option<EnchantmentSubtype> {
        match raw.to_ascii_lowercase().as_str() {
            "aura" => Some(EnchantmentSubtype::Aura),
            "background" => Some(EnchantmentSubtype::Background),
            "plan" => Some(EnchantmentSubtype::Plan),
            "cartouche" => Some(EnchantmentSubtype::Cartouche),
            "case" => Some(EnchantmentSubtype::Case),
            "class" => Some(EnchantmentSubtype::Class),
            "curse" => Some(EnchantmentSubtype::Curse),
            "role" => Some(EnchantmentSubtype::Role),
            "room" => Some(EnchantmentSubtype::Room),
            "rune" => Some(EnchantmentSubtype::Rune),
            "saga" => Some(EnchantmentSubtype::Saga),
            "shard" => Some(EnchantmentSubtype::Shard),
            "shrine" => Some(EnchantmentSubtype::Shrine),
            _ => None,
        }
    }

    #[must_use]
    pub fn lookup_spell_subtype(raw: &str) -> Option<SpellSubtype> {
        match raw.to_ascii_lowercase().as_str() {
            "adventure" => Some(SpellSubtype::Adventure),
            "arcane" => Some(SpellSubtype::Arcane),
            "lesson" => Some(SpellSubtype::Lesson),
            "trap" => Some(SpellSubtype::Trap),
            "omen" => Some(SpellSubtype::Omen),
            _ => None,
        }
    }

    #[must_use]
    pub fn lookup_planeswalker_subtype(raw: &str) -> Option<PlaneswalkerSubtype> {
        PlaneswalkerSubtype::ALL
            .iter()
            .copied()
            .find(|pw| pw.label().eq_ignore_ascii_case(raw))
    }
}

/// Accumulator for building a single [`ExecutableBody`] with target-capability tracking.
#[derive(Debug, Clone)]
pub(crate) struct BodyAcc {
    pub target: BodyTarget,
    pub target_set: bool,
    pub first_target_effect_seq: Option<u32>,
    pub target_bounds: Option<(u16, u16)>,
    pub unpaid_target_bounds: Option<(spellwake_engine::program::TargetPayment, u16, u16)>,
    pub up_to_one: bool,
    pub x_target_count: bool,
    pub up_to_x_target_count: bool,
    pub resolves_if_target_illegal: bool,
    pub instructions: Vec<Instruction>,
}

impl Default for BodyAcc {
    fn default() -> Self {
        Self::new()
    }
}

impl BodyAcc {
    #[must_use]
    pub fn new() -> Self {
        Self {
            target: BodyTarget::None,
            target_set: false,
            first_target_effect_seq: None,
            target_bounds: None,
            unpaid_target_bounds: None,
            up_to_one: false,
            x_target_count: false,
            up_to_x_target_count: false,
            resolves_if_target_illegal: false,
            instructions: Vec::new(),
        }
    }

    /// Push one instruction into the body.
    pub fn push(&mut self, ins: Instruction) {
        // Fuse adjacent `[ApplyContinuous(sel, BecomeCopy, dur), ApplyContinuous(same sel, pure keyword grant, dur)]`
        // into `BecomeCopy.exceptions.extra_keywords` so objects that stop matching their pre-copy filter after copying
        // still receive the simultaneous keyword grant (CR 707.2 / 608.2c, e.g. March from Velis Vel).
        if let Instruction::ApplyContinuous(ref last_spec) = ins
            && let Some(Instruction::ApplyContinuous(prev_spec)) = self.instructions.last_mut()
            && prev_spec.selector.is_some()
            && prev_spec.selector == last_spec.selector
            && prev_spec.duration == last_spec.duration
            && prev_spec.condition == last_spec.condition
            && !prev_spec.one_shot
            && !last_spec.one_shot
            && prev_spec.as_emblem.is_none()
            && last_spec.as_emblem.is_none()
            && let spellwake_engine::toolbox::ContinuousPayload::BecomeCopy { exceptions, .. } =
                &mut prev_spec.payload
            && let spellwake_engine::toolbox::ContinuousPayload::ResolvedParts(parts) =
                &last_spec.payload
            && let [spellwake_engine::characteristics::ResolvedPartSpec::Abilities(ab)] =
                parts.0.as_slice()
            && !ab.granted_keywords.is_empty()
        {
            let pure = spellwake_engine::characteristics::AbilityChange {
                granted_keywords: ab.granted_keywords.clone(),
                ..Default::default()
            };
            if *ab == pure {
                exceptions
                    .extra_keywords
                    .extend(ab.granted_keywords.iter().copied());
                return;
            }
        }
        self.instructions.push(ins);
    }

    /// Register a required/optional target on this body.
    pub fn register_target(&mut self, target: BodyTarget, count: TargetCount) -> LowerResult<()> {
        if matches!(target, BodyTarget::None) {
            return Ok(());
        }
        if self.target_set {
            if self.target == target {
                return Ok(());
            }
            if let Some(new_kind) = body_target_to_single_kind(&target)
                && let Ok((min_b, max_b)) = Self::target_count_to_bounds(count)
            {
                let new_is_player = is_player_single_kind(&new_kind);
                if !matches!(self.target, BodyTarget::MultiTarget(_)) {
                    let existing_is_player = matches!(self.target, BodyTarget::Player { .. });
                    if existing_is_player != new_is_player {
                        self.promote_legacy_target_to_multi(PROMOTED_SLOT_BINDING)?;
                        let slot =
                            TargetSlotSpec::new(new_kind, min_b, max_b, PROMOTED_SLOT_BINDING_2);
                        self.register_multi_slot(slot)?;
                        return Ok(());
                    }
                } else if let BodyTarget::MultiTarget(spec) = &mut self.target {
                    if spec
                        .slots
                        .iter()
                        .any(|s| s.kind == new_kind && s.min == min_b && s.max == max_b)
                    {
                        return Ok(());
                    }
                    let has_same_family = spec
                        .slots
                        .iter()
                        .any(|s| is_player_single_kind(&s.kind) == new_is_player);
                    if !has_same_family {
                        let bind_id = next_reserved_slot_binding(&spec.slots)?;
                        spec.slots
                            .push(TargetSlotSpec::new(new_kind, min_b, max_b, bind_id));
                        return Ok(());
                    }
                }
            }
            return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
        }
        self.target = target;
        self.target_set = true;
        match count {
            TargetCount::Exact(1) => {}
            TargetCount::Exact(n) if n > 1 => {
                self.target_bounds = Some((n, n));
            }
            TargetCount::UpTo(1) => {
                self.up_to_one = true;
            }
            TargetCount::UpTo(n) if n > 1 => {
                self.target_bounds = Some((0, n));
            }
            TargetCount::Range(min, max) if max >= min && max > 0 => {
                self.target_bounds = Some((min, max));
            }
            TargetCount::OneOrMore => {
                self.target_bounds = Some((1, u16::MAX));
            }
            TargetCount::VariableX => {
                self.x_target_count = true;
            }
            TargetCount::UpToX => {
                self.up_to_x_target_count = true;
            }
            TargetCount::AnyNumber => {
                self.target_bounds = Some((0, u16::MAX));
            }
            TargetCount::NamedVariable('Y' | 'y' | 'Z' | 'z') => {
                self.target_bounds = Some((0, u16::MAX));
            }
            _ => return Err(LoweringError::Unsupported("v2:invalid-target-count")),
        }
        Ok(())
    }

    /// Convert a `v2::TargetCount` into a `(min, max)` [`TargetBound`] pair for a [`TargetSlotSpec`].
    #[allow(dead_code)]
    pub fn target_count_to_bounds(count: TargetCount) -> LowerResult<(TargetBound, TargetBound)> {
        match count {
            TargetCount::Exact(n) if n > 0 => Ok((TargetBound::Fixed(n), TargetBound::Fixed(n))),
            TargetCount::UpTo(n) if n > 0 => Ok((TargetBound::Fixed(0), TargetBound::Fixed(n))),
            TargetCount::VariableX => Ok((TargetBound::ChosenX, TargetBound::ChosenX)),
            TargetCount::UpToX => Ok((TargetBound::Fixed(0), TargetBound::ChosenX)),
            TargetCount::Range(min, max) if max >= min && max > 0 => {
                Ok((TargetBound::Fixed(min), TargetBound::Fixed(max)))
            }
            TargetCount::OneOrMore => Ok((TargetBound::Fixed(1), TargetBound::AnyNumber)),
            TargetCount::AnyNumber => Ok((TargetBound::Fixed(0), TargetBound::AnyNumber)),
            TargetCount::NamedVariable('Y' | 'y') => {
                Ok((TargetBound::ChosenY, TargetBound::ChosenY))
            }
            TargetCount::NamedVariable('Z' | 'z') => {
                Ok((TargetBound::ChosenZ, TargetBound::ChosenZ))
            }
            _ => Err(LoweringError::Unsupported("v2:invalid-target-count")),
        }
    }

    /// Promote an already-registered single legacy [`BodyTarget`] into slot 0 of a
    /// [`BodyTarget::MultiTarget`], rewriting existing instructions to reference `bind_to`.
    /// Returns `Ok(Some(0))` if promoted, `Ok(None)` if no target was set yet or already multi.
    #[allow(dead_code)]
    pub fn promote_legacy_target_to_multi(
        &mut self,
        bind_to: BindingId,
    ) -> LowerResult<Option<u8>> {
        if !self.target_set || matches!(self.target, BodyTarget::MultiTarget(_)) {
            return Ok(None);
        }
        let Some(kind) = body_target_to_single_kind(&self.target) else {
            return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
        };
        let (min_b, max_b) = self.legacy_bounds_to_target_bounds();
        let slot = TargetSlotSpec::new(kind, min_b, max_b, bind_to);
        let rewrote = if is_player_single_kind(&slot.kind) {
            rewrite_instructions_legacy_player_target(&mut self.instructions, bind_to)
        } else {
            rewrite_instructions_legacy_object_target(&mut self.instructions, bind_to)
        };
        if !rewrote && !self.instructions.is_empty() {
            self.instructions.push(make_slot_touch_instruction(&slot));
        }
        self.target = BodyTarget::multi(MultiTargetSpec::new(vec![slot]));
        self.target_bounds = None;
        self.up_to_one = false;
        self.x_target_count = false;
        self.up_to_x_target_count = false;
        Ok(Some(0))
    }

    /// Register a typed slot on `BodyTarget::MultiTarget(Box<MultiTargetSpec>)`, returning its slot index.
    /// Preserves any existing `division_slot` and `constraints` when appending additional slots.
    #[allow(dead_code)]
    pub fn register_multi_slot(&mut self, slot: TargetSlotSpec) -> LowerResult<u8> {
        if !self.target_set {
            self.target = BodyTarget::multi(MultiTargetSpec::new(vec![slot]));
            self.target_set = true;
            return Ok(0);
        }
        if !matches!(self.target, BodyTarget::MultiTarget(_)) {
            let legacy_bind = if slot.bind_to == PROMOTED_SLOT_BINDING {
                PROMOTED_SLOT_BINDING_2
            } else {
                PROMOTED_SLOT_BINDING
            };
            self.promote_legacy_target_to_multi(legacy_bind)?;
        }
        if let BodyTarget::MultiTarget(spec) = &mut self.target {
            if let Some(existing_idx) = spec.slots.iter().position(|existing| existing == &slot) {
                return u8::try_from(existing_idx)
                    .map_err(|_| LoweringError::Unsupported("v2:multiple-distinct-targets"));
            }
            if spec
                .slots
                .iter()
                .any(|existing| existing.bind_to == slot.bind_to)
            {
                return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
            }
            let idx = u8::try_from(spec.slots.len())
                .map_err(|_| LoweringError::Unsupported("v2:multiple-distinct-targets"))?;
            spec.slots.push(slot);
            return Ok(idx);
        }
        Err(LoweringError::Unsupported("v2:multiple-distinct-targets"))
    }

    /// Register a multi-target slot while preserving any existing `division_slot` or attaching
    /// `division` to the newly registered slot.
    #[allow(dead_code)]
    pub fn register_multi_slot_with_division(
        &mut self,
        slot: TargetSlotSpec,
        division: Option<EngineValueExpr>,
    ) -> LowerResult<u8> {
        let idx = self.register_multi_slot(slot)?;
        if let Some(total) = division {
            self.set_division_slot(idx, total)?;
        }
        Ok(idx)
    }

    /// Attach a divided-effect total expression to `slot_index` on an active `MultiTargetSpec`.
    #[allow(dead_code)]
    pub fn set_division_slot(&mut self, slot_index: u8, total: EngineValueExpr) -> LowerResult<()> {
        if let BodyTarget::MultiTarget(spec) = &mut self.target {
            if spec.division_slot.is_some() {
                return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
            }
            spec.division_slot = Some((slot_index, total));
            return Ok(());
        }
        Err(LoweringError::Unsupported("v2:multiple-distinct-targets"))
    }

    /// Append a cross-slot or aggregate [`TargetRelationConstraint`] to an active `MultiTargetSpec`.
    #[allow(dead_code)]
    pub fn add_target_constraint(
        &mut self,
        constraint: TargetRelationConstraint,
    ) -> LowerResult<()> {
        if let BodyTarget::MultiTarget(spec) = &mut self.target {
            spec.constraints.push(constraint);
            return Ok(());
        }
        Err(LoweringError::Unsupported("v2:multiple-distinct-targets"))
    }

    /// Register a `SingleTargetKind::PermanentOrPlayer` slot on `MultiTarget`.
    #[allow(dead_code)]
    pub fn register_permanent_or_player_slot(
        &mut self,
        permanent: ObjectFilter,
        opponents_only: bool,
        count: TargetCount,
        bind_to: BindingId,
    ) -> LowerResult<u8> {
        let (min_b, max_b) = Self::target_count_to_bounds(count)?;
        self.register_multi_slot(TargetSlotSpec::new(
            SingleTargetKind::PermanentOrPlayer {
                permanent,
                opponents_only,
            },
            min_b,
            max_b,
            bind_to,
        ))
    }

    /// Register a `SingleTargetKind::PlayerFiltered` slot on `MultiTarget`.
    #[allow(dead_code)]
    pub fn register_player_filtered_slot(
        &mut self,
        filter: PlayerTargetFilter,
        count: TargetCount,
        bind_to: BindingId,
    ) -> LowerResult<u8> {
        let (min_b, max_b) = Self::target_count_to_bounds(count)?;
        self.register_multi_slot(TargetSlotSpec::new(
            SingleTargetKind::PlayerFiltered(filter),
            min_b,
            max_b,
            bind_to,
        ))
    }

    /// Register an `AnyNumber` target-players slot (`min = 0, max = AnyNumber`) for use with
    /// `AffectedPlayers::BoundSlot(bind_to)`.
    #[allow(dead_code)]
    pub fn register_any_number_of_target_players_slot(
        &mut self,
        opponents_only: bool,
        bind_to: BindingId,
    ) -> LowerResult<u8> {
        self.register_multi_slot(TargetSlotSpec::new(
            SingleTargetKind::Player { opponents_only },
            TargetBound::Fixed(0),
            TargetBound::AnyNumber,
            bind_to,
        ))
    }

    pub fn register_filtered_player_slot(
        &mut self,
        filter: spellwake_engine::program::PlayerTargetFilter,
        min: TargetBound,
        max: TargetBound,
        bind_to: BindingId,
    ) -> LowerResult<u8> {
        self.register_multi_slot(TargetSlotSpec::new(
            SingleTargetKind::PlayerFiltered(filter),
            min,
            max,
            bind_to,
        ))
    }

    /// Register a target slot whose kind widens to `widened_kind` when kicked.
    #[allow(dead_code)]
    pub fn register_kicker_widened_slot(
        &mut self,
        base_kind: SingleTargetKind,
        widened_kind: SingleTargetKind,
        count: TargetCount,
        bind_to: BindingId,
    ) -> LowerResult<u8> {
        let (min_b, max_b) = Self::target_count_to_bounds(count)?;
        self.register_multi_slot(
            TargetSlotSpec::new(base_kind, min_b, max_b, bind_to)
                .with_kicker_widened_kind(widened_kind),
        )
    }

    /// Register a target slot whose maximum bound widens to `widened_max` when kicked.
    #[allow(dead_code)]
    pub fn register_kicker_widened_max_slot(
        &mut self,
        kind: SingleTargetKind,
        count: TargetCount,
        widened_max: TargetBound,
        bind_to: BindingId,
    ) -> LowerResult<u8> {
        let (min_b, max_b) = Self::target_count_to_bounds(count)?;
        self.register_multi_slot(
            TargetSlotSpec::new(kind, min_b, max_b, bind_to).with_kicker_widened_max(widened_max),
        )
    }

    /// Register a target slot whose target is chosen by `chooser` instead of the spell/ability controller.
    #[allow(dead_code)]
    pub fn register_chosen_by_slot(
        &mut self,
        kind: SingleTargetKind,
        count: TargetCount,
        chooser: TargetChooser,
        bind_to: BindingId,
    ) -> LowerResult<u8> {
        let (min_b, max_b) = Self::target_count_to_bounds(count)?;
        self.register_multi_slot(
            TargetSlotSpec::new(kind, min_b, max_b, bind_to).with_chooser(chooser),
        )
    }

    /// Register a target slot whose exact count scales with multikicker (`base + kicker_count`).
    #[allow(dead_code)]
    pub fn register_kicker_count_slot(
        &mut self,
        kind: SingleTargetKind,
        base: u16,
        bind_to: BindingId,
    ) -> LowerResult<u8> {
        self.register_multi_slot(TargetSlotSpec::new(
            kind,
            TargetBound::KickerCount { base },
            TargetBound::KickerCount { base },
            bind_to,
        ))
    }

    /// Register a target slot with explicit cross-slot [`TargetSlotRelation`] constraints
    /// (e.g. `OwnedByPlayerSlot(0)` or `DistinctFromSlot(0)`).
    #[allow(dead_code)]
    pub fn register_related_slot(
        &mut self,
        kind: SingleTargetKind,
        count: TargetCount,
        bind_to: BindingId,
        relations: Vec<TargetSlotRelation>,
    ) -> LowerResult<u8> {
        let (min_b, max_b) = Self::target_count_to_bounds(count)?;
        let mut slot = TargetSlotSpec::new(kind, min_b, max_b, bind_to);
        slot.relations = relations;
        self.register_multi_slot(slot)
    }

    fn legacy_bounds_to_target_bounds(&self) -> (TargetBound, TargetBound) {
        if self.x_target_count {
            (TargetBound::ChosenX, TargetBound::ChosenX)
        } else if self.up_to_x_target_count {
            (TargetBound::Fixed(0), TargetBound::ChosenX)
        } else if self.up_to_one {
            (TargetBound::Fixed(0), TargetBound::Fixed(1))
        } else if let Some((min, max)) = self.target_bounds {
            let max_b = if max == u16::MAX {
                TargetBound::AnyNumber
            } else {
                TargetBound::Fixed(max)
            };
            (TargetBound::Fixed(min), max_b)
        } else {
            (TargetBound::Fixed(1), TargetBound::Fixed(1))
        }
    }

    /// Finalize this accumulator into a validated [`ExecutableBody`].
    pub fn into_body(mut self) -> LowerResult<ExecutableBody> {
        if self.instructions.is_empty() {
            if self.target_set && !matches!(self.target, BodyTarget::None) {
                self.instructions
                    .extend(make_target_touch_instructions(&self.target));
            } else {
                return Err(LoweringError::Unsupported("v2:empty-body"));
            }
        }

        let is_gy_or_exile_obj = matches!(
            self.target,
            BodyTarget::Object {
                zone: TargetZone::OwnGraveyard
                    | TargetZone::AnyGraveyard { .. }
                    | TargetZone::Exile {
                        owned_flashback_only: false
                    },
                ..
            }
        );
        let is_battlefield_obj = matches!(
            self.target,
            BodyTarget::Object {
                zone: TargetZone::Battlefield,
                ..
            }
        );
        let is_up_to_one_spell = matches!(
            self.target,
            BodyTarget::Spell { .. } | BodyTarget::SpellOrPermanent { .. }
        ) && self.target_bounds.is_none()
            && !self.x_target_count
            && !self.up_to_x_target_count;

        let has_non_single_cardinality = self.target_bounds.is_some()
            || self.up_to_one
            || self.x_target_count
            || self.up_to_x_target_count;

        if let BodyTarget::MultiTarget(spec) = &mut self.target {
            bind_second_target_controller(spec);
            let referenced = collect_referenced_slot_bindings(&self.instructions);
            let unref_player_slots: Vec<usize> = spec
                .slots
                .iter()
                .enumerate()
                .filter(|(_, s)| is_player_single_kind(&s.kind) && !referenced.contains(&s.bind_to))
                .map(|(i, _)| i)
                .collect();
            if unref_player_slots.len() == 1 {
                let idx = unref_player_slots[0];
                let bind_to = spec.slots[idx].bind_to;
                let rewrote =
                    rewrite_instructions_legacy_player_target(&mut self.instructions, bind_to);
                if !rewrote && matches!(spec.slots[idx].kind, SingleTargetKind::PlayerFiltered(_)) {
                    spec.slots[idx].condition_only = true;
                }
            }
            let referenced = collect_referenced_slot_bindings(&self.instructions);
            let unref_obj_slots: Vec<usize> = spec
                .slots
                .iter()
                .enumerate()
                .filter(|(_, s)| {
                    !is_player_single_kind(&s.kind) && !referenced.contains(&s.bind_to)
                })
                .map(|(i, _)| i)
                .collect();
            if unref_obj_slots.len() == 1 {
                let bind_to = spec.slots[unref_obj_slots[0]].bind_to;
                rewrite_instructions_legacy_object_target(&mut self.instructions, bind_to);
            } else if unref_obj_slots.len() >= 2 {
                let bindings: Vec<BindingId> = unref_obj_slots
                    .iter()
                    .map(|&i| spec.slots[i].bind_to)
                    .collect();
                rewrite_instructions_legacy_targets_to_union(&mut self.instructions, &bindings);
            } else {
                let all_obj_slots: Vec<usize> = spec
                    .slots
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| !is_player_single_kind(&s.kind))
                    .map(|(i, _)| i)
                    .collect();
                if all_obj_slots.len() == 1 {
                    let bind_to = spec.slots[all_obj_slots[0]].bind_to;
                    rewrite_instructions_legacy_object_target(&mut self.instructions, bind_to);
                }
            }
            let referenced = collect_referenced_slot_bindings(&self.instructions);
            for slot in &mut spec.slots {
                if matches!(slot.kind, SingleTargetKind::PlayerFiltered(_))
                    && !referenced.contains(&slot.bind_to)
                {
                    slot.condition_only = true;
                }
            }
        }

        if has_non_single_cardinality
            && !is_gy_or_exile_obj
            && !is_battlefield_obj
            && !is_up_to_one_spell
            && !matches!(self.target, BodyTarget::None | BodyTarget::MultiTarget(_))
            && let Some(kind) = body_target_to_single_kind(&self.target)
        {
            let (min_b, max_b) = self.legacy_bounds_to_target_bounds();
            let slot = TargetSlotSpec::new(kind, min_b, max_b, PROMOTED_SLOT_BINDING);
            let rewrote = if is_player_single_kind(&slot.kind) {
                rewrite_instructions_legacy_player_target(
                    &mut self.instructions,
                    PROMOTED_SLOT_BINDING,
                )
            } else {
                rewrite_instructions_legacy_object_target(
                    &mut self.instructions,
                    PROMOTED_SLOT_BINDING,
                )
            };
            if !rewrote {
                self.instructions.push(make_slot_touch_instruction(&slot));
            }
            return Ok(ExecutableBody::new(
                BodyTarget::multi(MultiTargetSpec::new(vec![slot])),
                self.instructions,
            ));
        }

        // `with_x_target_count` / `with_up_to_x_target_count` require `0..=u16::MAX` bounds on
        // Battlefield/Graveyard/Exile object targets.
        if (self.x_target_count || self.up_to_x_target_count)
            && (is_battlefield_obj || is_gy_or_exile_obj)
            && self.target_bounds.is_none()
        {
            self.target_bounds = Some((0, u16::MAX));
        }

        let mut body = ExecutableBody::new(self.target, self.instructions);
        body.unpaid_target_bounds = self.unpaid_target_bounds;
        if let Some((min, max)) = self.target_bounds {
            if is_gy_or_exile_obj {
                body = body.with_graveyard_target_bounds(usize::from(min), usize::from(max));
            } else {
                body = body.with_permanent_target_bounds(min, max);
            }
        }
        if self.up_to_one {
            body = body.with_up_to_one_target();
        }
        if self.x_target_count {
            body = body.with_x_target_count();
        }
        if self.up_to_x_target_count {
            body = body.with_up_to_x_target_count();
        }
        if self.resolves_if_target_illegal {
            body = body.with_resolves_if_target_illegal();
        }
        Ok(body)
    }
}

const TARGET_TOUCH_BINDING: BindingId = BindingId(u16::MAX - 2);
const PROMOTED_SLOT_BINDING: BindingId = BindingId(u16::MAX - 4);
const PROMOTED_SLOT_BINDING_2: BindingId = BindingId(u16::MAX - 5);

const fn is_player_single_kind(kind: &SingleTargetKind) -> bool {
    matches!(
        kind,
        SingleTargetKind::Player { .. } | SingleTargetKind::PlayerFiltered(_)
    )
}

fn next_reserved_slot_binding(slots: &[TargetSlotSpec]) -> LowerResult<BindingId> {
    for offset in 4u16..32u16 {
        let candidate = BindingId(u16::MAX - offset);
        if slots.iter().all(|s| s.bind_to != candidate) {
            return Ok(candidate);
        }
    }
    Err(LoweringError::Unsupported("v2:multiple-distinct-targets"))
}

fn body_target_to_single_kind(target: &BodyTarget) -> Option<SingleTargetKind> {
    match target {
        BodyTarget::Object { zone, filter } => Some(SingleTargetKind::Object {
            zone: *zone,
            filter: *filter,
        }),
        BodyTarget::Player { opponents_only } => Some(SingleTargetKind::Player {
            opponents_only: *opponents_only,
        }),
        BodyTarget::AnyTarget(kind) => Some(SingleTargetKind::AnyTarget(*kind)),
        BodyTarget::Spell {
            filter,
            include_abilities,
        } => Some(SingleTargetKind::Spell {
            filter: *filter,
            include_abilities: *include_abilities,
        }),
        BodyTarget::StackEntry(kind) => Some(SingleTargetKind::StackEntry(*kind)),
        BodyTarget::SpellOrPermanent { spell, permanent } => {
            Some(SingleTargetKind::SpellOrPermanent {
                spell: *spell,
                permanent: *permanent,
            })
        }
        BodyTarget::None | BodyTarget::MultiTarget(_) => None,
    }
}

fn make_slot_touch_instruction(slot: &TargetSlotSpec) -> Instruction {
    match slot.kind {
        SingleTargetKind::Player { .. } | SingleTargetKind::PlayerFiltered(_) => {
            Instruction::ForEachPlayerQuery {
                selector: Box::new(PlayerSelector::Group(AffectedPlayers::BoundSlot(
                    slot.bind_to,
                ))),
                bind_player: TARGET_TOUCH_BINDING,
                body: Box::new(ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::BindEnv {
                        binding: TARGET_TOUCH_BINDING,
                        value: Box::new(ExecValue::Bool(true)),
                    }],
                )),
            }
        }
        _ => Instruction::SetObjectTag {
            query: Box::new(ObjectQuery::Bound(slot.bind_to)),
            key: TagKey::Label(String::from("__chosen_target")),
            value: Some(TagValue::Unit),
        },
    }
}

fn make_target_touch_instructions(target: &BodyTarget) -> Vec<Instruction> {
    match target {
        BodyTarget::None => Vec::new(),
        BodyTarget::Player { .. } => vec![Instruction::ForEachPlayerQuery {
            selector: Box::new(PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer)),
            bind_player: TARGET_TOUCH_BINDING,
            body: Box::new(ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::BindEnv {
                    binding: TARGET_TOUCH_BINDING,
                    value: Box::new(ExecValue::Bool(true)),
                }],
            )),
        }],
        BodyTarget::MultiTarget(spec) => {
            spec.slots.iter().map(make_slot_touch_instruction).collect()
        }
        _ => vec![Instruction::SetObjectTag {
            query: Box::new(ObjectQuery::Targets),
            key: TagKey::Label(String::from("__chosen_target")),
            value: Some(TagValue::Unit),
        }],
    }
}

fn rewrite_zone_selection_legacy_target(
    selection: &mut spellwake_engine::toolbox::ZoneSelection,
    bind_to: BindingId,
) -> bool {
    match selection {
        spellwake_engine::toolbox::ZoneSelection::Random { chooser, .. }
        | spellwake_engine::toolbox::ZoneSelection::Prompt { chooser, .. } => {
            rewrite_player_selector_legacy_target(chooser, bind_to)
        }
        _ => false,
    }
}

fn rewrite_query_zone_legacy_target(zone: &mut QueryZone, bind_to: BindingId) -> bool {
    match zone {
        QueryZone::BattlefieldControlledBy(p)
        | QueryZone::Hand(p)
        | QueryZone::Library(p)
        | QueryZone::Graveyard(p)
        | QueryZone::ExileOwnedBy(p)
        | QueryZone::OutsideTheGame(p) => rewrite_player_selector_legacy_target(p, bind_to),
        _ => false,
    }
}

fn rewrite_player_selector_legacy_target(sel: &mut PlayerSelector, bind_to: BindingId) -> bool {
    match sel {
        PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer)
        | PlayerSelector::Group(AffectedPlayers::One(ResolvingPlayer::TargetPlayer)) => {
            *sel = PlayerSelector::Group(AffectedPlayers::BoundSlot(bind_to));
            true
        }
        PlayerSelector::OwnersOf(_) | PlayerSelector::ControllersOf(_) => false,
        PlayerSelector::Filtered { base, .. } => {
            rewrite_player_selector_legacy_target(base, bind_to)
        }
        _ => false,
    }
}

pub(crate) fn rewrite_instructions_legacy_player_target(
    instructions: &mut [Instruction],
    bind_to: BindingId,
) -> bool {
    let mut changed = false;
    for ins in instructions.iter_mut() {
        if rewrite_instruction_legacy_player_direct(ins, bind_to) {
            changed = true;
        }
        if rewrite_instruction_target_player_to_loop_player(ins) {
            let inner = std::mem::replace(
                ins,
                Instruction::BindEnv {
                    binding: TARGET_TOUCH_BINDING,
                    value: Box::new(ExecValue::Bool(true)),
                },
            );
            *ins = Instruction::ForEachPlayerQuery {
                selector: Box::new(PlayerSelector::Group(AffectedPlayers::BoundSlot(bind_to))),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(ExecutableBody::new(BodyTarget::None, vec![inner])),
            };
            changed = true;
        }
    }
    changed
}

fn rewrite_object_query_legacy_player_target(q: &mut ObjectQuery, bind_to: BindingId) -> bool {
    match q {
        ObjectQuery::ZoneScan { zone, filter, .. } => {
            let mut c = rewrite_query_zone_legacy_target(zone, bind_to);
            if *zone == QueryZone::Battlefield && filter_uses_target_player_controller(filter) {
                clear_target_player_controller(filter);
                *zone = QueryZone::BattlefieldControlledBy(Box::new(PlayerSelector::Group(
                    AffectedPlayers::BoundSlot(bind_to),
                )));
                c = true;
            } else if matches!(zone, QueryZone::BattlefieldControlledBy(_))
                && filter_uses_target_player_controller(filter)
            {
                clear_target_player_controller(filter);
                c = true;
            }
            c
        }
        ObjectQuery::Filtered { source, .. } | ObjectQuery::Take { source, .. } => {
            rewrite_object_query_legacy_player_target(source, bind_to)
        }
        ObjectQuery::Union(qs) => qs.iter_mut().fold(false, |acc, item| {
            acc | rewrite_object_query_legacy_player_target(item, bind_to)
        }),
        ObjectQuery::Difference(a, b) | ObjectQuery::Intersect(a, b) => {
            let x = rewrite_object_query_legacy_player_target(a, bind_to);
            let y = rewrite_object_query_legacy_player_target(b, bind_to);
            x || y
        }
        _ => false,
    }
}

fn rewrite_instruction_legacy_player_direct(ins: &mut Instruction, bind_to: BindingId) -> bool {
    match ins {
        Instruction::ZoneOp(spec) => {
            let mut c = rewrite_object_query_legacy_player_target(&mut spec.source, bind_to);
            c |= rewrite_zone_selection_legacy_target(&mut spec.selection, bind_to);
            match &mut spec.destination {
                spellwake_engine::toolbox::ZoneDest::Battlefield {
                    controller: spellwake_engine::toolbox::ZoneController::Player(p),
                    ..
                } => {
                    c |= rewrite_player_selector_legacy_target(p, bind_to);
                }
                spellwake_engine::toolbox::ZoneDest::Exile {
                    viewer: Some(p), ..
                } => {
                    c |= rewrite_player_selector_legacy_target(p, bind_to);
                }
                _ => {}
            }
            if let Some(p) = &mut spec.shuffle_library {
                c |= rewrite_player_selector_legacy_target(p, bind_to);
            }
            c
        }
        Instruction::MutateObject(spec) => {
            let mut c = rewrite_object_query_legacy_player_target(&mut spec.source, bind_to);
            c |= rewrite_zone_selection_legacy_target(&mut spec.selection, bind_to);
            match &mut spec.op {
                spellwake_engine::toolbox::ObjectMutation::Attach(
                    spellwake_engine::toolbox::AttachOp::ToPlayer { player },
                )
                | spellwake_engine::toolbox::ObjectMutation::Control(
                    spellwake_engine::toolbox::ControlOp::Gain {
                        controller: player, ..
                    },
                )
                | spellwake_engine::toolbox::ObjectMutation::Combat(
                    spellwake_engine::toolbox::ObjectCombatOp::ChangeAttackDefender(player),
                ) => {
                    c |= rewrite_player_selector_legacy_target(player, bind_to);
                }
                _ => {}
            }
            c
        }
        Instruction::DrawCards(spec) => {
            rewrite_player_selector_legacy_target(&mut spec.players, bind_to)
        }
        Instruction::AdjustLife(spec) => {
            let mut c = rewrite_player_selector_legacy_target(&mut spec.players, bind_to);
            match &mut spec.op {
                spellwake_engine::toolbox::LifeOp::Drain { gain_to, .. } => {
                    c |= rewrite_player_selector_legacy_target(gain_to, bind_to);
                }
                spellwake_engine::toolbox::LifeOp::ExchangeTotals { other } => {
                    c |= rewrite_player_selector_legacy_target(other, bind_to);
                }
                _ => {}
            }
            c
        }
        Instruction::DealDamage(spec) => match &mut spec.recipients {
            DamageTargetQuery::Players(p) => rewrite_player_selector_legacy_target(p, bind_to),
            DamageTargetQuery::Objects(q) => rewrite_object_query_legacy_player_target(q, bind_to),
            DamageTargetQuery::DividedEvenly { objects, .. } => {
                rewrite_object_query_legacy_player_target(objects, bind_to)
            }
            DamageTargetQuery::Both { objects, players } => {
                let a = rewrite_object_query_legacy_player_target(objects, bind_to);
                let b = rewrite_player_selector_legacy_target(players, bind_to);
                a || b
            }
            _ => false,
        },
        Instruction::MutatePlayer(spec) => {
            rewrite_player_selector_legacy_target(&mut spec.players, bind_to)
        }
        Instruction::ApplyContinuous(spec) => {
            let mut c = false;
            if let Some(sel) = &mut spec.selector {
                c |= rewrite_object_query_legacy_player_target(sel, bind_to);
            }
            if let Some(emblem) = &mut spec.as_emblem {
                c |= rewrite_player_selector_legacy_target(emblem, bind_to);
            }
            match &mut spec.payload {
                spellwake_engine::toolbox::ContinuousPayload::SkipTurns { player, .. }
                | spellwake_engine::toolbox::ContinuousPayload::SkipStep { player, .. }
                | spellwake_engine::toolbox::ContinuousPayload::PlayPermission { player, .. } => {
                    c |= rewrite_player_selector_legacy_target(player, bind_to);
                }
                _ => {}
            }
            c
        }
        Instruction::PromptChoice(spec) => {
            let mut c = rewrite_player_selector_legacy_target(&mut spec.chooser, bind_to);
            match &mut spec.domain {
                spellwake_engine::toolbox::PromptDomain::Players { selector, .. } => {
                    c |= rewrite_player_selector_legacy_target(selector, bind_to);
                }
                spellwake_engine::toolbox::PromptDomain::YesNo {
                    against: Some(selector),
                    ..
                } => {
                    c |= rewrite_player_selector_legacy_target(selector, bind_to);
                }
                spellwake_engine::toolbox::PromptDomain::Objects { query, .. } => {
                    c |= rewrite_object_query_legacy_player_target(query, bind_to);
                }
                _ => {}
            }
            for branch in &mut spec.option_branches {
                c |= rewrite_instructions_legacy_player_target(&mut branch.instructions, bind_to);
            }
            c
        }
        Instruction::ForEach { query, body, .. } => {
            let mut c = rewrite_object_query_legacy_player_target(query, bind_to);
            c |= rewrite_instructions_legacy_player_target(&mut body.instructions, bind_to);
            c
        }
        Instruction::ForEachPlayerQuery { selector, body, .. } => {
            let mut c = rewrite_player_selector_legacy_target(selector, bind_to);
            c |= rewrite_instructions_legacy_player_target(&mut body.instructions, bind_to);
            c
        }
        Instruction::RepeatLoop(spec) => {
            rewrite_instructions_legacy_player_target(&mut spec.body.instructions, bind_to)
        }
        Instruction::ScheduleDelayedEventTrigger { body, .. }
        | Instruction::ScheduleDelayedStepTrigger { body, .. }
        | Instruction::EmitReflexiveTrigger { body }
        | Instruction::FixedTargetClause(body) => {
            rewrite_instructions_legacy_player_target(&mut body.instructions, bind_to)
        }
        _ => false,
    }
}

fn rewrite_resolving_target_player_to_loop(p: &mut ResolvingPlayer) -> bool {
    if *p == ResolvingPlayer::TargetPlayer {
        *p = ResolvingPlayer::LoopPlayer;
        true
    } else {
        false
    }
}

fn filter_uses_target_player_controller(filter: &ObjectFilter) -> bool {
    let clause_uses = |c: &spellwake_engine::program::ObjectClause| {
        matches!(
            c.controller,
            ControllerFilter::TargetPlayer | ControllerFilter::TargetOpponent
        )
    };
    match filter {
        ObjectFilter::Clause(c) => clause_uses(c),
        ObjectFilter::Either(a, b) => clause_uses(a) && clause_uses(b),
        ObjectFilter::AnyOf { clauses, len } => {
            let n = usize::from((*len).min(4));
            n > 0 && clauses[..n].iter().all(clause_uses)
        }
    }
}

fn clear_target_player_controller(filter: &mut ObjectFilter) {
    let clear = |c: &mut spellwake_engine::program::ObjectClause| {
        if matches!(
            c.controller,
            ControllerFilter::TargetPlayer | ControllerFilter::TargetOpponent
        ) {
            c.controller = ControllerFilter::Any;
        }
    };
    match filter {
        ObjectFilter::Clause(c) => clear(c),
        ObjectFilter::Either(a, b) => {
            clear(a);
            clear(b);
        }
        ObjectFilter::AnyOf { clauses, len } => {
            let n = usize::from((*len).min(4));
            for c in &mut clauses[..n] {
                clear(c);
            }
        }
    }
}

fn rewrite_value_expr_target_player_to_loop(expr: &mut EngineValueExpr) -> bool {
    match expr {
        EngineValueExpr::Count {
            zone,
            filter,
            controller_scope,
        } => {
            let mut c = false;
            if let Some(p) = controller_scope {
                c |= rewrite_resolving_target_player_to_loop(p);
            }
            if *zone == ValueZone::Battlefield
                && controller_scope.is_none()
                && filter_uses_target_player_controller(filter)
            {
                clear_target_player_controller(filter);
                *controller_scope = Some(ResolvingPlayer::LoopPlayer);
                c = true;
            }
            match zone {
                ValueZone::Graveyard(p)
                | ValueZone::Hand(p)
                | ValueZone::Library(p)
                | ValueZone::Exile(Some(p))
                | ValueZone::Command(Some(p)) => {
                    c |= rewrite_resolving_target_player_to_loop(p);
                }
                _ => {}
            }
            c
        }
        EngineValueExpr::DistinctManaValuesInGraveyard(p) => {
            rewrite_resolving_target_player_to_loop(p)
        }
        EngineValueExpr::ZoneAggregate {
            zone:
                ValueZone::Graveyard(p)
                | ValueZone::Hand(p)
                | ValueZone::Library(p)
                | ValueZone::Exile(Some(p))
                | ValueZone::Command(Some(p)),
            ..
        } => rewrite_resolving_target_player_to_loop(p),
        EngineValueExpr::Add(a, b) | EngineValueExpr::Sub(a, b) | EngineValueExpr::Mul(a, b) => {
            let x = rewrite_value_expr_target_player_to_loop(a);
            let y = rewrite_value_expr_target_player_to_loop(b);
            x || y
        }
        EngineValueExpr::Scale { expr, .. } | EngineValueExpr::UnaryMath { expr, .. } => {
            rewrite_value_expr_target_player_to_loop(expr)
        }
        EngineValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            let a = rewrite_value_expr_target_player_to_loop(left);
            let b = rewrite_value_expr_target_player_to_loop(right);
            let c = rewrite_value_expr_target_player_to_loop(then_value);
            let d = rewrite_value_expr_target_player_to_loop(else_value);
            a || b || c || d
        }
        EngineValueExpr::PlayerStat(stat) => match stat {
            PlayerStatExpr::PlayerIsActivePlayer(p)
            | PlayerStatExpr::PlayerLife(p)
            | PlayerStatExpr::StartingLife(p)
            | PlayerStatExpr::TrackedStat(p, _)
            | PlayerStatExpr::PlayerHandSize(p)
            | PlayerStatExpr::PlayerLibrarySize(p)
            | PlayerStatExpr::PlayerGraveyardSize(p)
            | PlayerStatExpr::LandsEnteredThisTurn(p)
            | PlayerStatExpr::ActivatedGraveyardAbilityThisTurn(p)
            | PlayerStatExpr::PlayerLifeLostLastTurn(p)
            | PlayerStatExpr::ControlledDistinctCreaturePowers(p)
            | PlayerStatExpr::PlayerCardsDrawnThisTurn(p)
            | PlayerStatExpr::CommanderCastCount(p)
            | PlayerStatExpr::ControlsGreatestStat { player: p, .. }
            | PlayerStatExpr::ControlledDistinctNames { player: p, .. }
            | PlayerStatExpr::FilteredEnteredThisTurn { player: p, .. } => {
                rewrite_resolving_target_player_to_loop(p)
            }
            PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                controller: Some(p),
                ..
            } => rewrite_resolving_target_player_to_loop(p),
            _ => false,
        },
        _ => false,
    }
}

fn rewrite_instruction_target_player_to_loop_player(ins: &mut Instruction) -> bool {
    match ins {
        Instruction::CreateTokens { creations } => {
            let mut c = false;
            for creation in creations {
                if let TokenRecipients::Player(p) = &mut creation.recipients {
                    c |= rewrite_resolving_target_player_to_loop(p);
                }
                c |= rewrite_value_expr_target_player_to_loop(&mut creation.amount);
                if let Some(size) = &mut creation.base_size {
                    match size {
                        TokenSize::AtCreation(v) => {
                            c |= rewrite_value_expr_target_player_to_loop(v);
                        }
                        TokenSize::AtCreationPair { power, toughness } => {
                            c |= rewrite_value_expr_target_player_to_loop(power);
                            c |= rewrite_value_expr_target_player_to_loop(toughness);
                        }
                        TokenSize::AbilitySourceCounters(_) => {}
                    }
                }
            }
            c
        }
        Instruction::SearchLibrary { filter } => {
            let mut c = rewrite_resolving_target_player_to_loop(&mut filter.searcher);
            if matches!(
                filter.source,
                spellwake_engine::program::SearchSource::TargetPlayerLibrary
                    | spellwake_engine::program::SearchSource::TargetOpponentLibrary
            ) && filter.searcher == ResolvingPlayer::LoopPlayer
            {
                filter.source = spellwake_engine::program::SearchSource::OwnLibrary;
                c = true;
            }
            if let spellwake_engine::program::SearchSource::MultiZone { owner, .. } =
                &mut filter.source
            {
                c |= rewrite_resolving_target_player_to_loop(owner);
            }
            if let spellwake_engine::program::SearchCount::UpToExpr(v) = &mut filter.count {
                c |= rewrite_value_expr_target_player_to_loop(v);
            }
            c
        }
        Instruction::MutateObject(spec) => match &mut spec.op {
            spellwake_engine::toolbox::ObjectMutation::TokenAttach(
                spellwake_engine::toolbox::TokenAttachOp::CreateCopy(copy),
            ) => {
                let mut c = false;
                if let TokenRecipients::Player(p) = &mut copy.recipients {
                    c |= rewrite_resolving_target_player_to_loop(p);
                }
                c |= rewrite_value_expr_target_player_to_loop(&mut copy.count);
                c
            }
            spellwake_engine::toolbox::ObjectMutation::Counters(
                spellwake_engine::toolbox::CounterOp::Add { amount, .. }
                | spellwake_engine::toolbox::CounterOp::Remove { amount, .. },
            ) => rewrite_value_expr_target_player_to_loop(amount),
            _ => false,
        },
        Instruction::DealDamage(spec) => {
            if let DamageAmountSpec::Expr(v)
            | DamageAmountSpec::HalfUnits(v)
            | DamageAmountSpec::PiUnits(v) = &mut spec.amount
            {
                rewrite_value_expr_target_player_to_loop(v)
            } else {
                false
            }
        }
        Instruction::DrawCards(spec) => rewrite_value_expr_target_player_to_loop(&mut spec.amount),
        Instruction::AdjustLife(spec) => match &mut spec.op {
            spellwake_engine::toolbox::LifeOp::Gain(v)
            | spellwake_engine::toolbox::LifeOp::Lose(v)
            | spellwake_engine::toolbox::LifeOp::GainHalfUnits(v)
            | spellwake_engine::toolbox::LifeOp::LoseHalfUnits(v)
            | spellwake_engine::toolbox::LifeOp::Set(v)
            | spellwake_engine::toolbox::LifeOp::Pay(v)
            | spellwake_engine::toolbox::LifeOp::Drain { amount: v, .. } => {
                rewrite_value_expr_target_player_to_loop(v)
            }
            _ => false,
        },
        Instruction::MutatePlayer(spec) => match &mut spec.op {
            spellwake_engine::toolbox::PlayerMutation::BindResolutionX(v)
            | spellwake_engine::toolbox::PlayerMutation::Counter { amount: v, .. } => {
                rewrite_value_expr_target_player_to_loop(v)
            }
            _ => false,
        },
        Instruction::ApplyContinuous(spec) => match &mut spec.payload {
            spellwake_engine::toolbox::ContinuousPayload::DynamicBoost {
                power, toughness, ..
            } => {
                let a = rewrite_value_expr_target_player_to_loop(power);
                let b = rewrite_value_expr_target_player_to_loop(toughness);
                a || b
            }
            _ => false,
        },
        _ => false,
    }
}

fn rewrite_instructions_legacy_object_target(
    instructions: &mut [Instruction],
    bind_to: BindingId,
) -> bool {
    let mut changed = false;
    for ins in instructions {
        changed |= rewrite_instruction_legacy_object_target(ins, bind_to);
    }
    changed
}

fn rewrite_instruction_legacy_object_target(ins: &mut Instruction, bind_to: BindingId) -> bool {
    match ins {
        Instruction::ZoneOp(spec) => {
            let mut c = rewrite_object_query_legacy_object_target(&mut spec.source, bind_to);
            if let spellwake_engine::toolbox::ZoneDest::Battlefield {
                attach_to: Some(q), ..
            } = &mut spec.destination
            {
                c |= rewrite_object_query_legacy_object_target(q, bind_to);
            }
            c
        }
        Instruction::MutateObject(spec) => {
            let mut c = rewrite_object_query_legacy_object_target(&mut spec.source, bind_to);
            match &mut spec.op {
                spellwake_engine::toolbox::ObjectMutation::Attach(
                    spellwake_engine::toolbox::AttachOp::ToObject { host, .. },
                ) => {
                    c |= rewrite_object_query_legacy_object_target(host, bind_to);
                }
                spellwake_engine::toolbox::ObjectMutation::Control(
                    spellwake_engine::toolbox::ControlOp::Exchange { other },
                ) => {
                    c |= rewrite_object_query_legacy_object_target(other, bind_to);
                }
                spellwake_engine::toolbox::ObjectMutation::Counters(
                    spellwake_engine::toolbox::CounterOp::Move { to, .. },
                ) => {
                    c |= rewrite_object_query_legacy_object_target(to, bind_to);
                }
                _ => {}
            }
            c
        }
        Instruction::AdjustLife(spec) => {
            if let spellwake_engine::toolbox::LifeOp::ExchangeWithStat { object, .. } = &mut spec.op
            {
                rewrite_object_query_legacy_object_target(object, bind_to)
            } else {
                false
            }
        }
        Instruction::DealDamage(spec) => {
            let mut c = rewrite_damage_target_legacy_object_target(&mut spec.recipients, bind_to);
            if let spellwake_engine::toolbox::DamageSourceQuery::Objects(q) = &mut spec.source {
                c |= rewrite_object_query_legacy_object_target(q, bind_to);
            }
            c
        }
        Instruction::ApplyContinuous(spec) => {
            let mut c = false;
            if let Some(sel) = &mut spec.selector {
                c |= rewrite_object_query_legacy_object_target(sel, bind_to);
            }
            match &mut spec.payload {
                spellwake_engine::toolbox::ContinuousPayload::BecomeCopy { donor, .. } => {
                    c |= rewrite_object_query_legacy_object_target(donor.as_mut(), bind_to);
                }
                spellwake_engine::toolbox::ContinuousPayload::TemporaryRule(rule) => {
                    match rule.as_mut() {
                        spellwake_engine::program::TemporaryRuleKind::PreventDamageShield {
                            recipient,
                            ..
                        }
                        | spellwake_engine::program::TemporaryRuleKind::RedirectNextDamage {
                            from: recipient,
                            ..
                        } => {
                            if matches!(
                                recipient,
                                spellwake_engine::characteristics::StaticDamageRecipient::TargetObject
                                    | spellwake_engine::characteristics::StaticDamageRecipient::TargetAny
                            ) {
                                *recipient =
                                    spellwake_engine::characteristics::StaticDamageRecipient::BoundTarget(
                                        bind_to,
                                    );
                                c = true;
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            c
        }
        Instruction::PromptChoice(spec) => {
            let mut c = match &mut spec.domain {
                spellwake_engine::toolbox::PromptDomain::Objects { query, .. }
                | spellwake_engine::toolbox::PromptDomain::Partition { query, .. } => {
                    rewrite_object_query_legacy_object_target(query, bind_to)
                }
                spellwake_engine::toolbox::PromptDomain::ManaPayment {
                    from_object: Some(q),
                    ..
                } => rewrite_object_query_legacy_object_target(q, bind_to),
                _ => false,
            };
            for branch in &mut spec.option_branches {
                c |= rewrite_instructions_legacy_object_target(&mut branch.instructions, bind_to);
            }
            c
        }
        Instruction::ForEach { query, body, .. } => {
            let mut c = rewrite_object_query_legacy_object_target(query, bind_to);
            c |= rewrite_instructions_legacy_object_target(&mut body.instructions, bind_to);
            c
        }
        Instruction::ForEachPlayerQuery { body, .. } => {
            rewrite_instructions_legacy_object_target(&mut body.instructions, bind_to)
        }
        Instruction::SetObjectTag { query, .. } => {
            rewrite_object_query_legacy_object_target(query, bind_to)
        }
        Instruction::StackOp(spec) => {
            if matches!(spec.target, StackTargetSelector::Targeted) {
                spec.target = StackTargetSelector::Bound(bind_to);
                true
            } else {
                false
            }
        }
        Instruction::RepeatLoop(spec) => {
            rewrite_instructions_legacy_object_target(&mut spec.body.instructions, bind_to)
        }
        Instruction::ScheduleDelayedEventTrigger { body, .. }
        | Instruction::ScheduleDelayedStepTrigger { body, .. }
        | Instruction::EmitReflexiveTrigger { body }
        | Instruction::FixedTargetClause(body) => {
            rewrite_instructions_legacy_object_target(&mut body.instructions, bind_to)
        }
        _ => false,
    }
}

fn rewrite_object_query_legacy_object_target(query: &mut ObjectQuery, bind_to: BindingId) -> bool {
    match query {
        ObjectQuery::Targets => {
            *query = ObjectQuery::Bound(bind_to);
            true
        }
        ObjectQuery::Filtered { source, .. } | ObjectQuery::Take { source, .. } => {
            rewrite_object_query_legacy_object_target(source, bind_to)
        }
        ObjectQuery::Union(qs) => {
            let mut c = false;
            for q in qs {
                c |= rewrite_object_query_legacy_object_target(q, bind_to);
            }
            c
        }
        ObjectQuery::Difference(a, b) | ObjectQuery::Intersect(a, b) => {
            let x = rewrite_object_query_legacy_object_target(a, bind_to);
            let y = rewrite_object_query_legacy_object_target(b, bind_to);
            x || y
        }
        _ => false,
    }
}

fn rewrite_damage_target_legacy_object_target(
    recipients: &mut DamageTargetQuery,
    bind_to: BindingId,
) -> bool {
    match recipients {
        // An unfiltered "each of them" can lower to an object query before
        // promotion. The slot owns the target kind and may also hold players.
        DamageTargetQuery::Targets
        | DamageTargetQuery::AnnouncedTargets { .. }
        | DamageTargetQuery::Objects(ObjectQuery::Targets) => {
            *recipients = DamageTargetQuery::BoundTargets(bind_to);
            true
        }
        DamageTargetQuery::Objects(q) | DamageTargetQuery::Both { objects: q, .. } => {
            rewrite_object_query_legacy_object_target(q, bind_to)
        }
        DamageTargetQuery::Fight { first, second }
        | DamageTargetQuery::FightPairwise { first, second } => {
            let a = rewrite_object_query_legacy_object_target(first, bind_to);
            let b = rewrite_object_query_legacy_object_target(second, bind_to);
            a || b
        }
        DamageTargetQuery::DividedEvenly { objects, .. } => {
            rewrite_object_query_legacy_object_target(objects, bind_to)
        }
        _ => false,
    }
}

fn rewrite_instructions_legacy_targets_to_union(
    instructions: &mut [Instruction],
    bindings: &[BindingId],
) -> bool {
    let mut changed = false;
    for ins in instructions {
        match ins {
            Instruction::ZoneOp(spec) => {
                changed |= rewrite_object_query_targets_to_union(&mut spec.source, bindings);
            }
            Instruction::MutateObject(spec) => {
                changed |= rewrite_object_query_targets_to_union(&mut spec.source, bindings);
            }
            Instruction::ForEach { query, body, .. } => {
                changed |= rewrite_object_query_targets_to_union(query, bindings);
                changed |=
                    rewrite_instructions_legacy_targets_to_union(&mut body.instructions, bindings);
            }
            Instruction::PromptChoice(spec) => {
                if let spellwake_engine::toolbox::PromptDomain::Objects { query, .. }
                | spellwake_engine::toolbox::PromptDomain::Partition { query, .. } =
                    &mut spec.domain
                {
                    changed |= rewrite_object_query_targets_to_union(query, bindings);
                }
                for branch in &mut spec.option_branches {
                    changed |= rewrite_instructions_legacy_targets_to_union(
                        &mut branch.instructions,
                        bindings,
                    );
                }
            }
            _ => {}
        }
    }
    changed
}

fn rewrite_object_query_targets_to_union(query: &mut ObjectQuery, bindings: &[BindingId]) -> bool {
    match query {
        ObjectQuery::Targets => {
            *query = ObjectQuery::Union(bindings.iter().copied().map(ObjectQuery::Bound).collect());
            true
        }
        ObjectQuery::Filtered { source, .. } | ObjectQuery::Take { source, .. } => {
            rewrite_object_query_targets_to_union(source, bindings)
        }
        ObjectQuery::Union(qs) => {
            let mut c = false;
            for q in qs {
                c |= rewrite_object_query_targets_to_union(q, bindings);
            }
            c
        }
        ObjectQuery::Difference(a, b) | ObjectQuery::Intersect(a, b) => {
            let x = rewrite_object_query_targets_to_union(a, bindings);
            let y = rewrite_object_query_targets_to_union(b, bindings);
            x || y
        }
        _ => false,
    }
}

fn collect_referenced_slot_bindings(instructions: &[Instruction]) -> BTreeSet<BindingId> {
    let mut out = BTreeSet::new();
    for ins in instructions {
        collect_ins_bindings(ins, &mut out);
    }
    out
}

fn collect_obj_query_bindings(query: &ObjectQuery, out: &mut BTreeSet<BindingId>) {
    match query {
        ObjectQuery::Bound(id) | ObjectQuery::BoundFiltered { binding: id, .. } => {
            out.insert(*id);
        }
        ObjectQuery::ZoneScan {
            zone:
                QueryZone::BattlefieldControlledBy(p)
                | QueryZone::Hand(p)
                | QueryZone::Library(p)
                | QueryZone::Graveyard(p)
                | QueryZone::ExileOwnedBy(p)
                | QueryZone::OutsideTheGame(p),
            ..
        } => collect_player_sel_bindings(p, out),
        ObjectQuery::Filtered { source, .. } | ObjectQuery::Take { source, .. } => {
            collect_obj_query_bindings(source, out);
        }
        ObjectQuery::Union(qs) => {
            for q in qs {
                collect_obj_query_bindings(q, out);
            }
        }
        ObjectQuery::Difference(a, b) | ObjectQuery::Intersect(a, b) => {
            collect_obj_query_bindings(a, out);
            collect_obj_query_bindings(b, out);
        }
        _ => {}
    }
}

fn collect_player_sel_bindings(sel: &PlayerSelector, out: &mut BTreeSet<BindingId>) {
    match sel {
        PlayerSelector::Bound(id) | PlayerSelector::Group(AffectedPlayers::BoundSlot(id)) => {
            out.insert(*id);
        }
        PlayerSelector::OwnersOf(q) | PlayerSelector::ControllersOf(q) => {
            collect_obj_query_bindings(q, out);
        }
        PlayerSelector::Filtered { base, .. }
        | PlayerSelector::StatExtremum { base, .. }
        | PlayerSelector::DealtCombatDamageByNameThisGame { base, .. } => {
            collect_player_sel_bindings(base, out);
        }
        PlayerSelector::Union(sels) => {
            for sel in sels {
                collect_player_sel_bindings(sel, out);
            }
        }
        _ => {}
    }
}

fn collect_ins_bindings(ins: &Instruction, out: &mut BTreeSet<BindingId>) {
    match ins {
        Instruction::ZoneOp(spec) => {
            collect_obj_query_bindings(&spec.source, out);
            if let spellwake_engine::toolbox::ZoneSelection::Random { chooser, .. }
            | spellwake_engine::toolbox::ZoneSelection::Prompt { chooser, .. } = &spec.selection
            {
                collect_player_sel_bindings(chooser, out);
            }
            match &spec.destination {
                spellwake_engine::toolbox::ZoneDest::Battlefield {
                    controller,
                    attach_to,
                    ..
                } => {
                    if let spellwake_engine::toolbox::ZoneController::Player(p) = controller {
                        collect_player_sel_bindings(p, out);
                    }
                    if let Some(q) = attach_to {
                        collect_obj_query_bindings(q, out);
                    }
                }
                spellwake_engine::toolbox::ZoneDest::Exile {
                    viewer: Some(p), ..
                } => collect_player_sel_bindings(p, out),
                _ => {}
            }
            if let Some(p) = &spec.shuffle_library {
                collect_player_sel_bindings(p, out);
            }
        }
        Instruction::MutateObject(spec) => {
            collect_obj_query_bindings(&spec.source, out);
            if let spellwake_engine::toolbox::ZoneSelection::Random { chooser, .. }
            | spellwake_engine::toolbox::ZoneSelection::Prompt { chooser, .. } = &spec.selection
            {
                collect_player_sel_bindings(chooser, out);
            }
            match &spec.op {
                spellwake_engine::toolbox::ObjectMutation::Attach(
                    spellwake_engine::toolbox::AttachOp::ToObject { host, .. },
                ) => collect_obj_query_bindings(host, out),
                spellwake_engine::toolbox::ObjectMutation::Attach(
                    spellwake_engine::toolbox::AttachOp::ToPlayer { player },
                )
                | spellwake_engine::toolbox::ObjectMutation::Control(
                    spellwake_engine::toolbox::ControlOp::Gain {
                        controller: player, ..
                    },
                )
                | spellwake_engine::toolbox::ObjectMutation::Combat(
                    spellwake_engine::toolbox::ObjectCombatOp::ChangeAttackDefender(player),
                ) => collect_player_sel_bindings(player, out),
                spellwake_engine::toolbox::ObjectMutation::Control(
                    spellwake_engine::toolbox::ControlOp::Exchange { other },
                ) => collect_obj_query_bindings(other, out),
                spellwake_engine::toolbox::ObjectMutation::Counters(
                    spellwake_engine::toolbox::CounterOp::Move { to, .. },
                ) => collect_obj_query_bindings(to, out),
                _ => {}
            }
        }
        Instruction::DrawCards(spec) => collect_player_sel_bindings(&spec.players, out),
        Instruction::AdjustLife(spec) => {
            collect_player_sel_bindings(&spec.players, out);
            match &spec.op {
                spellwake_engine::toolbox::LifeOp::Drain { gain_to, .. } => {
                    collect_player_sel_bindings(gain_to, out);
                }
                spellwake_engine::toolbox::LifeOp::ExchangeTotals { other } => {
                    collect_player_sel_bindings(other, out);
                }
                spellwake_engine::toolbox::LifeOp::ExchangeWithStat { object, .. } => {
                    collect_obj_query_bindings(object, out);
                }
                _ => {}
            }
        }
        Instruction::DealDamage(spec) => {
            if let spellwake_engine::toolbox::DamageSourceQuery::Objects(q) = &spec.source {
                collect_obj_query_bindings(q, out);
            }
            match &spec.recipients {
                DamageTargetQuery::BoundTargets(id) => {
                    out.insert(*id);
                }
                DamageTargetQuery::Objects(q) => collect_obj_query_bindings(q, out),
                DamageTargetQuery::Players(p) => collect_player_sel_bindings(p, out),
                DamageTargetQuery::Both { objects, players } => {
                    collect_obj_query_bindings(objects, out);
                    collect_player_sel_bindings(players, out);
                }
                DamageTargetQuery::Fight { first, second }
                | DamageTargetQuery::FightPairwise { first, second } => {
                    collect_obj_query_bindings(first, out);
                    collect_obj_query_bindings(second, out);
                }
                DamageTargetQuery::DividedEvenly { objects, .. } => {
                    collect_obj_query_bindings(objects, out);
                }
                _ => {}
            }
        }
        Instruction::MutatePlayer(spec) => collect_player_sel_bindings(&spec.players, out),
        Instruction::ApplyContinuous(spec) => {
            if let Some(q) = &spec.selector {
                collect_obj_query_bindings(q, out);
            }
            if let Some(p) = &spec.as_emblem {
                collect_player_sel_bindings(p, out);
            }
            match &spec.payload {
                spellwake_engine::toolbox::ContinuousPayload::BecomeCopy { donor, .. } => {
                    collect_obj_query_bindings(donor.as_ref(), out);
                }
                spellwake_engine::toolbox::ContinuousPayload::SkipTurns { player, .. }
                | spellwake_engine::toolbox::ContinuousPayload::SkipStep { player, .. }
                | spellwake_engine::toolbox::ContinuousPayload::PlayPermission { player, .. } => {
                    collect_player_sel_bindings(player, out);
                }
                _ => {}
            }
        }
        Instruction::PromptChoice(spec) => {
            collect_player_sel_bindings(&spec.chooser, out);
            match &spec.domain {
                spellwake_engine::toolbox::PromptDomain::Objects { query, .. }
                | spellwake_engine::toolbox::PromptDomain::Partition { query, .. } => {
                    collect_obj_query_bindings(query, out);
                }
                spellwake_engine::toolbox::PromptDomain::Players { selector, .. } => {
                    collect_player_sel_bindings(selector, out);
                }
                spellwake_engine::toolbox::PromptDomain::YesNo {
                    against: Some(selector),
                    ..
                } => {
                    collect_player_sel_bindings(selector, out);
                }
                spellwake_engine::toolbox::PromptDomain::ManaPayment {
                    from_object: Some(q),
                    ..
                } => collect_obj_query_bindings(q, out),
                _ => {}
            }
            for branch in &spec.option_branches {
                for b_ins in &branch.instructions {
                    collect_ins_bindings(b_ins, out);
                }
            }
        }
        Instruction::ForEach { query, body, .. } => {
            collect_obj_query_bindings(query, out);
            for b_ins in &body.instructions {
                collect_ins_bindings(b_ins, out);
            }
        }
        Instruction::ForEachPlayerQuery { selector, body, .. } => {
            collect_player_sel_bindings(selector, out);
            for b_ins in &body.instructions {
                collect_ins_bindings(b_ins, out);
            }
        }
        Instruction::SetObjectTag { query, .. } => collect_obj_query_bindings(query, out),
        Instruction::StackOp(spec) => {
            if let StackTargetSelector::Bound(id) = spec.target {
                out.insert(id);
            }
        }
        Instruction::RepeatLoop(spec) => {
            for b_ins in &spec.body.instructions {
                collect_ins_bindings(b_ins, out);
            }
        }
        Instruction::ScheduleDelayedEventTrigger { body, .. }
        | Instruction::ScheduleDelayedStepTrigger { body, .. }
        | Instruction::EmitReflexiveTrigger { body }
        | Instruction::FixedTargetClause(body) => {
            for b_ins in &body.instructions {
                collect_ins_bindings(b_ins, out);
            }
        }
        _ => {}
    }
}

fn body_bounds_to_target_bounds(body: &ExecutableBody) -> (TargetBound, TargetBound) {
    if body.has_x_target_count() {
        (TargetBound::ChosenX, TargetBound::ChosenX)
    } else if body.has_up_to_x_target_count() {
        (TargetBound::Fixed(0), TargetBound::ChosenX)
    } else if body.is_up_to_one_target() {
        (TargetBound::Fixed(0), TargetBound::Fixed(1))
    } else if let Some((min, max)) = body.permanent_target_bounds {
        let max_b = if max == u16::MAX {
            TargetBound::AnyNumber
        } else {
            TargetBound::Fixed(max)
        };
        (TargetBound::Fixed(min), max_b)
    } else {
        (TargetBound::Fixed(1), TargetBound::Fixed(1))
    }
}

fn rebind_instructions_slot_id(instructions: &mut [Instruction], from: BindingId, to: BindingId) {
    for ins in instructions {
        match ins {
            Instruction::ZoneOp(spec) => {
                rebind_obj_query(&mut spec.source, from, to);
                if let spellwake_engine::toolbox::ZoneSelection::Random { chooser, .. }
                | spellwake_engine::toolbox::ZoneSelection::Prompt { chooser, .. } =
                    &mut spec.selection
                {
                    rebind_player_sel(chooser, from, to);
                }
            }
            Instruction::MutateObject(spec) => {
                rebind_obj_query(&mut spec.source, from, to);
            }
            Instruction::DealDamage(spec) => {
                if let spellwake_engine::toolbox::DamageSourceQuery::Objects(q) = &mut spec.source {
                    rebind_obj_query(q, from, to);
                }
                match &mut spec.recipients {
                    DamageTargetQuery::BoundTargets(id) if *id == from => *id = to,
                    DamageTargetQuery::Objects(q) => rebind_obj_query(q, from, to),
                    DamageTargetQuery::Players(p) => rebind_player_sel(p, from, to),
                    DamageTargetQuery::Both { objects, players } => {
                        rebind_obj_query(objects, from, to);
                        rebind_player_sel(players, from, to);
                    }
                    DamageTargetQuery::Fight { first, second }
                    | DamageTargetQuery::FightPairwise { first, second } => {
                        rebind_obj_query(first, from, to);
                        rebind_obj_query(second, from, to);
                    }
                    DamageTargetQuery::DividedEvenly { objects, .. } => {
                        rebind_obj_query(objects, from, to);
                    }
                    _ => {}
                }
            }
            Instruction::DrawCards(spec) => rebind_player_sel(&mut spec.players, from, to),
            Instruction::AdjustLife(spec) => rebind_player_sel(&mut spec.players, from, to),
            Instruction::MutatePlayer(spec) => rebind_player_sel(&mut spec.players, from, to),
            Instruction::ApplyContinuous(spec) => {
                if let Some(q) = &mut spec.selector {
                    rebind_obj_query(q, from, to);
                }
            }
            Instruction::ForEach { query, body, .. } => {
                rebind_obj_query(query, from, to);
                rebind_instructions_slot_id(&mut body.instructions, from, to);
            }
            Instruction::ForEachPlayerQuery { selector, body, .. } => {
                rebind_player_sel(selector, from, to);
                rebind_instructions_slot_id(&mut body.instructions, from, to);
            }
            Instruction::StackOp(spec) if spec.target == StackTargetSelector::Bound(from) => {
                spec.target = StackTargetSelector::Bound(to);
            }
            _ => {}
        }
    }
}

pub(crate) fn build_kicker_widened_body(
    base: ExecutableBody,
    widened: ExecutableBody,
    extra_cond: Option<spellwake_engine::toolbox::ConditionExpr>,
) -> Option<ExecutableBody> {
    let extra_suffix: &[Instruction] = if base.instructions == widened.instructions {
        &[]
    } else if widened.instructions.len() > base.instructions.len()
        && widened.instructions[..base.instructions.len()] == base.instructions
        && extra_cond.is_some()
        && !widened.instructions[base.instructions.len()..]
            .iter()
            .any(Instruction::uses_mode_target)
    {
        &widened.instructions[base.instructions.len()..]
    } else {
        return None;
    };
    let base_kind = body_target_to_single_kind(&base.target)?;
    let widened_kind = body_target_to_single_kind(&widened.target)?;
    let (min_b, max_b) = body_bounds_to_target_bounds(&base);
    let (_, w_max_b) = body_bounds_to_target_bounds(&widened);
    if base_kind == widened_kind && max_b == w_max_b {
        return None;
    }
    let mut slot = TargetSlotSpec::new(base_kind, min_b, max_b.clone(), PROMOTED_SLOT_BINDING);
    if base_kind != widened_kind {
        slot = slot.with_kicker_widened_kind(widened_kind);
    }
    if max_b != w_max_b {
        slot = slot.with_kicker_widened_max(w_max_b);
    }
    let mut instructions = base.instructions;
    let rewrote = if is_player_single_kind(&slot.kind) {
        rewrite_instructions_legacy_player_target(&mut instructions, PROMOTED_SLOT_BINDING)
    } else {
        rewrite_instructions_legacy_object_target(&mut instructions, PROMOTED_SLOT_BINDING)
    };
    if !rewrote {
        return None;
    }
    if !extra_suffix.is_empty()
        && let Some(cond_expr) = extra_cond
    {
        let end_idx = instructions.len() + 1 + extra_suffix.len();
        instructions.push(Instruction::BranchCondition {
            condition: Box::new(cond_expr),
            destination: end_idx,
        });
        for mut op in extra_suffix.iter().cloned() {
            op.shift_jumps(1, 0);
            instructions.push(op);
        }
    }
    Some(ExecutableBody::new(
        BodyTarget::multi(MultiTargetSpec::new(vec![slot])),
        instructions,
    ))
}

/// Promote a single-target body into a multikicker-scaled `MultiTarget` slot (`base_count + kicker_count`)
/// (e.g. `Strength of the Tajuru`, `Comet Storm`).
pub(crate) fn build_kicker_count_body(
    base: ExecutableBody,
    base_count: u16,
) -> Option<ExecutableBody> {
    let kind = body_target_to_single_kind(&base.target)?;
    let bound = TargetBound::KickerCount { base: base_count };
    let slot = TargetSlotSpec::new(kind, bound.clone(), bound, PROMOTED_SLOT_BINDING);
    let mut instructions = base.instructions;
    let rewrote = if is_player_single_kind(&slot.kind) {
        rewrite_instructions_legacy_player_target(&mut instructions, PROMOTED_SLOT_BINDING)
    } else {
        rewrite_instructions_legacy_object_target(&mut instructions, PROMOTED_SLOT_BINDING)
    };
    if !rewrote {
        return None;
    }
    Some(ExecutableBody::new(
        BodyTarget::multi(MultiTargetSpec::new(vec![slot])),
        instructions,
    ))
}

/// Build a Fight-with-Fire-style body where an unkicked single-target damage spell widens to a
/// kicked divided-damage `MultiTarget` slot.
pub(crate) fn build_kicker_widened_divided_damage_body(
    base: ExecutableBody,
    kicked: ExecutableBody,
) -> Option<ExecutableBody> {
    let base_kind = body_target_to_single_kind(&base.target)?;
    let [Instruction::DealDamage(base_dmg)] = base.instructions.as_slice() else {
        return None;
    };
    let DamageAmountSpec::Expr(base_amt) = &base_dmg.amount else {
        return None;
    };
    let (min_b, max_b) = body_bounds_to_target_bounds(&base);
    if let BodyTarget::MultiTarget(kicked_spec) = &*kicked.target {
        if kicked_spec.slots.len() != 1 {
            return None;
        }
        let (0, kicked_total) = kicked_spec.division_slot.as_ref()? else {
            return None;
        };
        let kicked_slot = &kicked_spec.slots[0];
        let slot = TargetSlotSpec::new(base_kind, min_b, max_b, kicked_slot.bind_to)
            .with_kicker_widened_kind(kicked_slot.kind)
            .with_kicker_widened_max(kicked_slot.max.clone());
        let total_expr = EngineValueExpr::Conditional {
            left: Box::new(EngineValueExpr::EventValue(EventValueKind::KickerCount(0))),
            comparison: spellwake_engine::program::Comparison::GreaterOrEqual,
            right: Box::new(EngineValueExpr::literal(1)),
            then_value: Box::new(kicked_total.clone()),
            else_value: Box::new(base_amt.clone()),
        };
        let spec = MultiTargetSpec::new(vec![slot]).with_division_slot(0, total_expr);
        return Some(ExecutableBody::new(
            BodyTarget::multi(spec),
            kicked.instructions,
        ));
    }
    let kicked_kind = body_target_to_single_kind(&kicked.target)?;
    let [Instruction::DealDamage(kicked_dmg)] = kicked.instructions.as_slice() else {
        return None;
    };
    let DamageTargetQuery::Divided {
        total: kicked_total,
        max_targets,
    } = &kicked_dmg.recipients
    else {
        return None;
    };
    let kicked_max = max_targets
        .map(TargetBound::Fixed)
        .unwrap_or(TargetBound::AnyNumber);
    let slot = TargetSlotSpec::new(base_kind, min_b, max_b.clone(), PROMOTED_SLOT_BINDING)
        .with_kicker_widened_kind(kicked_kind)
        .with_kicker_widened_max(kicked_max);
    let total_expr = EngineValueExpr::Conditional {
        left: Box::new(EngineValueExpr::EventValue(EventValueKind::KickerCount(0))),
        comparison: spellwake_engine::program::Comparison::GreaterOrEqual,
        right: Box::new(EngineValueExpr::literal(1)),
        then_value: Box::new(kicked_total.as_ref().clone()),
        else_value: Box::new(base_amt.clone()),
    };
    let mut updated_dmg = kicked_dmg.clone();
    updated_dmg.recipients = DamageTargetQuery::Divided {
        total: Box::new(total_expr.clone()),
        max_targets: *max_targets,
    };
    let spec = MultiTargetSpec::new(vec![slot]).with_division_slot(0, total_expr);
    Some(ExecutableBody::new(
        BodyTarget::multi(spec),
        vec![Instruction::DealDamage(updated_dmg)],
    ))
}

/// Merge independent single- or multi-target clause bodies into a single `MultiTarget` body
/// (e.g. `Magma Opus`), assigning disjoint slot bindings and shifting jump offsets cleanly.
pub(crate) fn merge_independent_bodies_into_multi(
    bodies: Vec<ExecutableBody>,
) -> Option<ExecutableBody> {
    let mut all_slots: Vec<TargetSlotSpec> = Vec::new();
    let mut all_instructions: Vec<Instruction> = Vec::new();
    let mut division_slot: Option<(u8, EngineValueExpr)> = None;
    let mut next_bind_raw: u16 = 220;

    for body in bodies {
        let offset = isize::try_from(all_instructions.len()).ok()?;
        let legacy_bounds = body_bounds_to_target_bounds(&body);
        let mut ins = body.instructions;
        match *body.target {
            BodyTarget::None => {}
            BodyTarget::MultiTarget(spec) => {
                if !spec.constraints.is_empty() {
                    return None;
                }
                let base_slot_idx = u8::try_from(all_slots.len()).ok()?;
                if let Some((div_idx, expr)) = spec.division_slot {
                    if division_slot.is_some() {
                        return None;
                    }
                    division_slot = Some((base_slot_idx.checked_add(div_idx)?, expr));
                }
                let mut rebind_map: Vec<(BindingId, BindingId)> = Vec::new();
                for mut slot in spec.slots {
                    if !slot.relations.is_empty() {
                        return None;
                    }
                    let new_id = BindingId(next_bind_raw);
                    next_bind_raw = next_bind_raw.checked_add(1)?;
                    if slot.bind_to != new_id {
                        rebind_map.push((slot.bind_to, new_id));
                        slot.bind_to = new_id;
                    }
                    all_slots.push(slot);
                }
                for (old_id, new_id) in rebind_map {
                    rebind_instructions_slot_id(&mut ins, old_id, new_id);
                }
            }
            other => {
                let kind = body_target_to_single_kind(&other)?;
                let (min_b, max_b) = legacy_bounds;
                let new_id = BindingId(next_bind_raw);
                next_bind_raw = next_bind_raw.checked_add(1)?;
                let divided_info = ins.iter().find_map(|op| match op {
                    Instruction::DealDamage(spec) => match &spec.recipients {
                        DamageTargetQuery::Divided { total, max_targets } => {
                            Some((total.as_ref().clone(), *max_targets))
                        }
                        _ => None,
                    },
                    _ => None,
                });
                if let Some((total_expr, max_targets)) = divided_info {
                    if division_slot.is_some() {
                        return None;
                    }
                    let slot_idx = u8::try_from(all_slots.len()).ok()?;
                    let div_min = min_b;
                    let div_max = max_targets
                        .map(TargetBound::Fixed)
                        .unwrap_or(TargetBound::AnyNumber);
                    let slot = TargetSlotSpec::new(kind, div_min, div_max, new_id);
                    division_slot = Some((slot_idx, total_expr));
                    all_slots.push(slot);
                } else {
                    let slot = TargetSlotSpec::new(kind, min_b, max_b, new_id);
                    let rewrote = if is_player_single_kind(&slot.kind) {
                        rewrite_instructions_legacy_player_target(&mut ins, new_id)
                    } else {
                        rewrite_instructions_legacy_object_target(&mut ins, new_id)
                    };
                    if !rewrote {
                        return None;
                    }
                    all_slots.push(slot);
                }
            }
        }
        for op in &mut ins {
            op.shift_jumps(offset, 0);
        }
        all_instructions.extend(ins);
    }

    if all_slots.len() < 2 || all_instructions.is_empty() {
        return None;
    }
    let mut spec = MultiTargetSpec::new(all_slots);
    bind_second_target_controller(&mut spec);
    if let Some((idx, expr)) = division_slot {
        spec = spec.with_division_slot(idx, expr);
    }
    Some(ExecutableBody::new(
        BodyTarget::multi(spec),
        all_instructions,
    ))
}

/// A reference to an earlier target cannot be evaluated during the independent
/// candidate scan. Keep the condition on the pair for announcement and resolution.
fn bind_second_target_controller(spec: &mut MultiTargetSpec) {
    let [first, second] = spec.slots.as_mut_slice() else {
        return;
    };
    if first.min != TargetBound::Fixed(1)
        || first.max != TargetBound::Fixed(1)
        || first.per_player.is_some()
        || second.kicker_widened_kind.is_some()
    {
        return;
    }
    let SingleTargetKind::Object {
        zone: TargetZone::Battlefield,
        filter: ObjectFilter::Clause(clause),
    } = &mut second.kind
    else {
        return;
    };
    match (clause.controller, &first.kind) {
        (
            ControllerFilter::FirstTargetController,
            SingleTargetKind::Object {
                zone: TargetZone::Battlefield,
                ..
            },
        )
        | (ControllerFilter::TargetPlayer, SingleTargetKind::Player { .. }) => {}
        _ => return,
    }
    let relation = TargetSlotRelation::SameControllerAsSlot(0);
    if !second.relations.contains(&relation) {
        second.relations.push(relation);
    }
    clause.controller = ControllerFilter::Any;
}

fn rebind_obj_query(query: &mut ObjectQuery, from: BindingId, to: BindingId) {
    match query {
        ObjectQuery::Bound(id) | ObjectQuery::BoundFiltered { binding: id, .. } if *id == from => {
            *id = to;
        }
        ObjectQuery::ZoneScan {
            zone:
                QueryZone::BattlefieldControlledBy(p)
                | QueryZone::Hand(p)
                | QueryZone::Library(p)
                | QueryZone::Graveyard(p)
                | QueryZone::ExileOwnedBy(p)
                | QueryZone::OutsideTheGame(p),
            ..
        } => rebind_player_sel(p, from, to),
        ObjectQuery::Filtered { source, .. } | ObjectQuery::Take { source, .. } => {
            rebind_obj_query(source, from, to);
        }
        ObjectQuery::Union(qs) => {
            for q in qs {
                rebind_obj_query(q, from, to);
            }
        }
        ObjectQuery::Difference(a, b) | ObjectQuery::Intersect(a, b) => {
            rebind_obj_query(a, from, to);
            rebind_obj_query(b, from, to);
        }
        _ => {}
    }
}

fn rebind_player_sel(sel: &mut PlayerSelector, from: BindingId, to: BindingId) {
    match sel {
        PlayerSelector::Bound(id) | PlayerSelector::Group(AffectedPlayers::BoundSlot(id))
            if *id == from =>
        {
            *id = to;
        }
        PlayerSelector::OwnersOf(q) | PlayerSelector::ControllersOf(q) => {
            rebind_obj_query(q, from, to);
        }
        PlayerSelector::Filtered { base, .. } => rebind_player_sel(base, from, to),
        _ => {}
    }
}

/// Append instructions lowered inside an isolated `BodyAcc::new()` onto `acc`,
/// relocating all internal jump/branch destinations by `acc.instructions.len()`.
pub(crate) fn extend_shifted_instructions(
    acc: &mut BodyAcc,
    mut added: Vec<spellwake_engine::program::Instruction>,
) {
    if let Ok(delta) = isize::try_from(acc.instructions.len())
        && delta > 0
    {
        for ins in &mut added {
            ins.shift_jumps(delta, 0);
        }
    }
    acc.instructions.extend(added);
}
