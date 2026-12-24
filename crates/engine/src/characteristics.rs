//! Exact-world evaluation for admitted copy, control, text, type, color, ability
//! and PT buckets, including finite defining abilities in all physical zones.
//!
//! Canonical state owns physical counters, resolved records and one timestamp
//! clock. Evaluation, generated-operation probes and ordering use only scratch
//! values borrowed from the caller's actual physical/definition/state cut.
mod colors;
mod effective_ability;
mod evaluation;
mod inheritance;
pub use effective_ability::{
    ActivatedAbilityKey, DerivedTriggeredKeyword, EffectiveAbility, EffectiveAbilityDetails,
    EffectiveAbilityDisplay, EffectiveAbilityId, EffectiveAbilityInput, EffectiveAbilityKind,
    EffectiveAbilityOrigin, EffectiveAbilityZone, EffectiveLoyaltyPrefix, TriggeredAbilityKey,
};
pub use inheritance::{ActivationOriginPath, ActivationTerms, InheritedAbilities};
#[cfg(test)]
#[path = "characteristics/tests.rs"]
pub(crate) mod frozen_tests;
mod ordering;
#[cfg(test)]
pub(crate) mod private_qualification;
mod static_rules;
pub(crate) mod text;
pub(crate) use text::rewrite_program as rewrite_program_creature_types;
pub(crate) use text::rewrite_selector_creature_type;
mod types;
mod world;
pub(crate) mod world_eval;

pub use colors::{Color, ColorFilter, ColorOperation, ExtraColor, StaticColorOperand};
pub(crate) use evaluation::{
    colors_among_permanents, count_permanents, devotion_bonus_for, evaluate,
    selector_matches_activation_source_with_state, selector_matches_permanent,
    selector_matches_permanent_lki, selector_matches_permanent_with_state,
    selector_matches_prospective_permanent_with_state,
};
pub use static_rules::*;
pub use types::*;
pub(crate) use world_eval::{
    TriggerEvalOverlay, WorldEvalCtx, eval_dynamic_stat_anchor, eval_world_condition,
    eval_world_condition_expr, eval_world_condition_expr_with_overlay, eval_world_value_expr,
    graveyard_card_counts_as_named, matches_world_object_filter, object_has_keyword_tag,
};

use crate::priority::SeatId;
pub use crate::program::CardType;
use crate::{
    object_identity::{CardId, GameObjects, ObjectId, ObjectZone},
    stack_window::StackEntryId,
};
use spellwake_contracts::RulesInteger;
use std::collections::{BTreeMap, BTreeSet};

/// Calendar season for opt-in Tabletop Honor System checks (e.g. Spirit of the Season).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CalendarSeason {
    Spring,
    Summer,
    Autumn,
    Winter,
}

/// Real-world room item counted via line-of-sight from a player's seat (Tabletop Honor System).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum VisibleRoomItem {
    ElectricalSocketInWallOrFloor,
    FireExtinguisher,
    MirrorOnWall,
    TrashCan,
    Door,
}

/// Opt-in Tabletop Honor System physical and environmental state, strictly isolated to
/// non-base-format Un-set/casual cards (`!card.required_by_base_formats`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TabletopState {
    /// Current calendar season (`Spirit of the Season`).
    pub current_season: Option<CalendarSeason>,
    /// Current wall-clock hour in 12-hour format (`1..=12`, `Elvish House Party`).
    pub current_hour_twelve: Option<u8>,
    /// Whether it is dark outdoors (`Old-Fashioned Vampire`).
    pub dark_outdoors: bool,
    /// Seats currently wearing a hat (`"Brims" Barone`, `Hat Trick`).
    pub wearing_hat_seats: BTreeSet<SeatId>,
    /// Seats currently standing (`Standing Army`).
    pub standing_seats: BTreeSet<SeatId>,
    /// Seats currently eating (`Fat Ass`).
    pub eating_seats: BTreeSet<SeatId>,
    /// Seats currently touching their physical hand of cards (`Deadhead`).
    pub touching_own_hand_seats: BTreeSet<SeatId>,
    /// Seats with more people in the room of a different gender (`Sex Appeal`).
    pub more_different_gender_in_room_seats: BTreeSet<SeatId>,
    /// Player heights in millimeters (for `Man of Measure` comparisons and `Avatar of Me`).
    pub player_height_mm: BTreeMap<SeatId, u32>,
    /// Player real-world age in years (`Granny's Payback`, `Avatar of Me`).
    pub player_age_years: BTreeMap<SeatId, u16>,
    /// Player height in half-feet (`Avatar of Me`, e.g. 11 = 5½ feet).
    pub player_height_half_feet: BTreeMap<SeatId, u16>,
    /// Player American shoe size in halves (`Avatar of Me`, e.g. 21 = 10½).
    pub player_shoe_size_halves: BTreeMap<SeatId, u16>,
    /// Number of dice currently stacked on an object (`Boomstacker`).
    pub dice_in_stack: BTreeMap<ObjectId, u32>,
    /// Magic games won today per seat (`Ghazbán Ogress`).
    pub games_won_today: BTreeMap<SeatId, u32>,
    /// Magic games lost to an opponent since last win against them (`Gus`).
    pub games_lost_since_last_win: BTreeMap<SeatId, u32>,
    /// Objects currently held above the battlefield (`Hoisted Hireling`).
    pub held_above_battlefield: BTreeSet<ObjectId>,
    /// Number of physical hands touching an object (`A Real Handful`).
    pub hands_touching_object: BTreeMap<ObjectId, u32>,
    /// Objects whose art cracks are completely covered (`Astroquarium`).
    pub art_cracks_covered: BTreeSet<ObjectId>,
    /// Count of physical room items visible from each seat (`VisibleRoomItem`).
    pub visible_from_seat: BTreeMap<(SeatId, VisibleRoomItem), u32>,
    /// Number of people who have signed an object (`Autograph Book`).
    pub signatures_on_object: BTreeMap<ObjectId, u32>,
    /// Number of untouched items in an object's art (`Juggletron`).
    pub untouched_items_in_art: BTreeMap<ObjectId, u32>,
    /// Number of people who high-fived a player (`Gimme Five`).
    pub people_who_high_fived: BTreeMap<SeatId, u32>,
    /// Number of Magic-branded items worn by a player (`Souvenir T-Shirt`).
    pub magic_branded_items_worn: BTreeMap<SeatId, u32>,
    /// Objects with a hat via physical/art sticker (`Hat Trick`, `"Brims" Barone`).
    pub objects_with_hat: BTreeSet<ObjectId>,
    /// Pairs `(viewer, target)` where `viewer` can see `target` from their seat (`Gobsmacked`).
    pub can_see_seat: BTreeSet<(SeatId, SeatId)>,
}

/// Unlocked door state for a Duskmourn Room enchantment on the battlefield (CR 709.5).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RoomDoors {
    pub left: bool,
    pub right: bool,
}

impl RoomDoors {
    #[must_use]
    pub const fn is_unlocked(self, half: crate::program::SplitHalf) -> bool {
        match half {
            crate::program::SplitHalf::Left => self.left,
            crate::program::SplitHalf::Right => self.right,
            crate::program::SplitHalf::Extra(_) => false,
        }
    }

    #[must_use]
    pub const fn fully_unlocked(self) -> bool {
        self.left && self.right
    }
}

/// Canonical constructed dungeons (CR 309).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DungeonId {
    LostMineOfPhandelver,
    DungeonOfTheMadMage,
    TombOfAnnihilation,
    Undercity,
}

impl DungeonId {
    /// Bitmask bit representing completion of this specific dungeon.
    #[must_use]
    pub const fn completed_bit(self) -> u8 {
        match self {
            Self::LostMineOfPhandelver => 1 << 0,
            Self::DungeonOfTheMadMage => 1 << 1,
            Self::TombOfAnnihilation => 1 << 2,
            Self::Undercity => 1 << 3,
        }
    }
}

/// Per-player dungeon venture progress (CR 309, 701.46).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DungeonProgress {
    pub active: Option<(DungeonId, u8)>,
    pub completed: u16,
    /// Bitmask of specific [`DungeonId`]s completed by this player (using [`DungeonId::completed_bit`]).
    pub completed_mask: u8,
}

/// Nested canonical state under EffectWindow, never a final-stat cache.
/// Compact per-spell turn history record for filtered `CastSpellThisTurn` queries (e.g. Veil of Summer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CastSpellTurnRecord {
    pub(crate) object: ObjectId,
    /// Turn-local monotonic sequence number so `SpellsCastBeforeTriggerMatchingThisTurn`
    /// accurately orders spells across all seats (not just the triggering spell's caster).
    pub(crate) cast_seq: u32,
    pub(crate) card: Option<CardId>,
    pub(crate) name: Option<crate::program::ExactNameKey>,
    pub(crate) types: crate::program::CardTypeMask,
    pub(crate) colors: crate::program::ColorMask,
    pub(crate) supertypes: crate::program::SupertypeMask,
    pub(crate) subtypes: BTreeSet<spellwake_contracts::creature_types::CreatureTypeId>,
    pub(crate) from_hand: bool,
    pub(crate) from_graveyard: bool,
    pub(crate) from_exile: bool,
}

/// Compact per-event turn history record for filtered graveyard-arrival and sacrifice queries.
/// Snapshot of one declared blocker/attacker pair this turn, preserving both creatures'
/// evaluated supertypes and creature subtypes at block declaration (CR 608.2h).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TurnBlockRecord {
    pub blocker: ObjectId,
    pub attacker: ObjectId,
    pub attacker_controller: Option<SeatId>,
    pub blocker_supertypes: crate::program::SupertypeMask,
    pub blocker_subtypes: BTreeSet<spellwake_contracts::creature_types::CreatureTypeId>,
    pub attacker_supertypes: crate::program::SupertypeMask,
    pub attacker_subtypes: BTreeSet<spellwake_contracts::creature_types::CreatureTypeId>,
}

/// Snapshot of one positive damage event dealt this turn, preserving the source's
/// evaluated characteristics at the moment damage was dealt (CR 608.2h / 700.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TurnDamageRecord {
    pub source: ObjectId,
    pub source_controller: Option<SeatId>,
    pub source_owner: Option<SeatId>,
    pub source_protector: Option<SeatId>,
    pub source_types: crate::program::CardTypeMask,
    pub source_colors: crate::program::ColorMask,
    pub source_subtypes: BTreeSet<spellwake_contracts::creature_types::CreatureTypeId>,
    pub target_player: Option<SeatId>,
    pub target_object: Option<ObjectId>,
    pub target_object_controller: Option<SeatId>,
    pub target_object_owner: Option<SeatId>,
    pub target_object_protector: Option<SeatId>,
    pub combat: bool,
    pub amount: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ZoneMoveTurnRecord {
    pub(crate) owner: SeatId,
    pub(crate) previous_controller: Option<SeatId>,
    pub(crate) from_battlefield: bool,
    pub(crate) is_token: bool,
    pub(crate) from_zone: Option<crate::program::SourceZoneKind>,
    pub(crate) types: crate::program::CardTypeMask,
    pub(crate) colors: crate::program::ColorMask,
    pub(crate) supertypes: crate::program::SupertypeMask,
    pub(crate) subtypes: BTreeSet<spellwake_contracts::creature_types::CreatureTypeId>,
    pub(crate) artifact_subtypes: BTreeSet<crate::program::ArtifactSubtype>,
}

/// Off-battlefield card replacement transform (`Bombardment`: until EOT, cards you own not on the
/// battlefield become a specified spell/card program).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OffBattlefieldCardTransform {
    pub(crate) owner: SeatId,
    pub(crate) replacement: std::sync::Arc<crate::program::Program>,
    pub(crate) until_end_of_turn: bool,
}

/// Active step-swap between two seats (`Chronobot`: switch upkeep steps with target opponent
/// for as long as source remains on the battlefield).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StepSwapEntry {
    pub(crate) source: ObjectId,
    pub(crate) step: crate::turn::Step,
    pub(crate) player_a: SeatId,
    pub(crate) player_b: SeatId,
    pub(crate) while_source_on_battlefield: bool,
}

/// Heap-boxed extended choice/tracking state attached to [`CharacteristicState`] to keep
/// `CharacteristicState` and `GameState` stack frames compact.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ExtendedCharacteristicState {
    pub(crate) physical_printings:
        Option<std::sync::Arc<BTreeMap<CardId, crate::program::PhysicalPrinting>>>,
    /// Text/word/character/set/keyword chosen for a source object (`Nocturno`, `Meddling Kids`, `Vorthos`, `Inspirational Antelope`).
    pub(crate) entry_chosen_text: BTreeMap<ObjectId, String>,
    /// Tabletop Honor System: permanents physically touched by a rolled die (`Ol' Buzzbark`).
    pub(crate) tabletop_physical_die_touched: BTreeSet<ObjectId>,
    /// Tabletop Honor System: permanents physically touching a source permanent (`Cramped Bunker`).
    pub(crate) tabletop_source_touched: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    /// Tabletop Honor System: permanents physically touched by a source permanent as it entered (`Slaying Mantis`).
    pub(crate) tabletop_source_touched_as_entered: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    /// Creatures hosted at a Realm permanent (`Immersturm Battlefield`).
    pub(crate) hosted_by_realm: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    /// Ordered left-to-right creature positioning per seat (`Defender of the Queue`).
    pub(crate) creature_position_order: BTreeMap<SeatId, Vec<ObjectId>>,
    /// Unmarked card types currently showing on a checklist permanent (`Bucket List`).
    pub(crate) checklist_unmarked_types: BTreeMap<ObjectId, crate::program::CardTypeMask>,
    /// Selected deck-construction choice filter per `(source_id, slot_letter)` (`Convention Maro`).
    pub(crate) deck_choice_slot_filters: BTreeMap<(ObjectId, u8), crate::program::ObjectFilter>,
    /// Selected deck-construction choice count expression per `(seat, slot_letter)` (`Convention Maro`).
    pub(crate) deck_choice_slot_values: BTreeMap<(SeatId, u8), crate::program::ValueExpr>,
    /// Noted first letters of artist names per source object (`Abstract Iguanart`).
    pub(crate) noted_letters: BTreeMap<ObjectId, BTreeSet<u8>>,
    /// Buddy list of creature types per seat (`Champion of the Hareish`).
    pub(crate) buddy_list:
        BTreeMap<SeatId, BTreeSet<spellwake_contracts::creature_types::CreatureTypeId>>,
    /// Custom or modified display names for players (`Stet, Draconic Proofreader`).
    pub(crate) player_names: BTreeMap<SeatId, String>,
    /// Tabletop Honor System: objects currently hidden from opponents (`Entirely Normal Armchair`).
    pub(crate) tabletop_hidden_objects: BTreeSet<ObjectId>,
    /// Dynamic back-face programs grafted onto transforming permanents (`Werewhat`).
    pub(crate) dynamic_back_faces: BTreeMap<ObjectId, std::sync::Arc<crate::program::Program>>,
    /// CR 613.2b / 708.2: Custom Layer 1b face-down characteristic overrides (e.g. Cyber Conversion's
    /// 2/2 colorless nameless Cyberman artifact creature) that are part of copiable values while face down.
    pub(crate) face_down_overrides: BTreeMap<ObjectId, Box<crate::program::Program>>,
    /// CR 722.3c: Prepared permanent -> exile spell-copy object exempt from CR 704.5e while prepared.
    pub(crate) prepared_exile_copies: BTreeMap<ObjectId, ObjectId>,
    /// Active off-battlefield owned-card characteristic transforms (`Bombardment`).
    pub(crate) off_battlefield_transforms: Vec<OffBattlefieldCardTransform>,
    /// Seats whose hands have been converted into ordered revealed programs (`The Grand Calcutron`).
    pub(crate) program_hands: BTreeSet<SeatId>,
    /// Active turn-step swaps between two seats (`Chronobot`).
    pub(crate) step_swaps: Vec<StepSwapEntry>,
    /// Per-seat 5-card basic-land whammy decks (`Whammy Burn`).
    pub(crate) whammy_decks: BTreeMap<SeatId, Vec<ObjectId>>,
    /// Per-seat reveal cursor into `whammy_decks` during a reveal-until-stop sequence (`Whammy Burn`).
    pub(crate) whammy_reveal_cursor: BTreeMap<SeatId, usize>,
    /// Turn-start card zone snapshot for `TurnFlowOp::RestartTurn` (`Do-Over`).
    pub(crate) turn_start_card_zones: BTreeMap<CardId, ObjectZone>,
    /// Turn-start player life snapshot for `TurnFlowOp::RestartTurn` (`Do-Over`).
    pub(crate) turn_start_life: BTreeMap<SeatId, RulesInteger>,
    /// Turn number for which `turn_start_card_zones` / `turn_start_life` were captured.
    pub(crate) turn_start_snapshot_turn: Option<u64>,
    /// Secretly noted word and guessed letters per source object (`Hangman`).
    pub(crate) noted_words: BTreeMap<ObjectId, (String, BTreeSet<char>)>,
    /// Distinct completed checklist objective indices per source permanent (`Map to Lorthos's Temple`).
    pub(crate) completed_checklist_objectives: BTreeMap<ObjectId, BTreeSet<u8>>,
    /// Cards permanently removed from the match (`Jester's Sombrero`).
    pub(crate) removed_from_match: BTreeSet<CardId>,
    /// Most recent die roll result in the game, adjusted by die-roll modifiers (`Scooch`).
    pub(crate) last_die_roll_result: Option<u16>,
    /// Number of leading letters deleted from an object's name until end of turn (`Stet, Draconic Proofreader`).
    pub(crate) deleted_first_letter_counts: BTreeMap<ObjectId, u8>,
    /// Number of leading letters deleted from a player's name until end of turn (`Stet, Draconic Proofreader`).
    pub(crate) player_deleted_first_letter_counts: BTreeMap<SeatId, u8>,
    /// Additional zones an object simultaneously occupies until end of turn (`Masterful Ninja`).
    pub(crate) simultaneous_zones: BTreeMap<ObjectId, Vec<crate::program::ZoneKind>>,
    /// Active text-number adjustments `(label, signed_delta, min_value)` until end of turn (`Truss, Chief Engineer`).
    pub(crate) text_number_adjustments: BTreeMap<ObjectId, Vec<(String, i64, u32)>>,
    /// Split sub-libraries per seat (`Split Screen`).
    pub(crate) split_libraries: BTreeMap<SeatId, Vec<Vec<ObjectId>>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CharacteristicState {
    /// Physical commander designations used by rules that inspect the evaluated battlefield.
    pub(crate) commander_cards: BTreeSet<CardId>,
    pub(crate) entry_copies: BTreeMap<ObjectId, std::sync::Arc<crate::program::Program>>,
    /// Entry copies that expire at cleanup of the turn they entered (e.g. Cursed Mirror).
    pub(crate) until_eot_entry_copies: BTreeSet<ObjectId>,
    /// Entry/turn-face-up copies that end when the permanent is turned face down (CR 708.8, e.g. Vesuvan Shapeshifter).
    pub(crate) until_turned_face_down_entry_copies: BTreeSet<ObjectId>,
    /// Component additions that postdate an individual copy effect, for this permanent only.
    mutated_copies: BTreeMap<
        (ObjectId, ContinuousEffectId),
        (crate::program::Program, crate::program::Program),
    >,
    mutated_entry_faces: BTreeMap<ObjectId, crate::program::Program>,
    pub(crate) commander_chosen_colors: BTreeMap<CardId, Color>,
    /// Team assignments copied from game setup so world-evaluable player selectors
    /// (`PlayerSelector::TeamMembers`) reflect CR 102.3 / CR 805.2 team membership.
    pub(crate) seat_teams: BTreeMap<SeatId, crate::variants::TeamId>,
    /// Optional range-of-influence limit copied from game setup (CR 801) so world-evaluable
    /// opponent checks match `Effects::opponents_of`.
    pub(crate) range_of_influence: Option<u8>,
    /// CR 801.2c: Active seating order captured at the beginning of the current turn.
    /// Mid-turn player departures do not alter which remaining players are within range of
    /// influence until the next turn begins.
    pub(crate) roi_turn_start_seats: Vec<SeatId>,
    /// Whether this game uses CR 805 / 810 shared team turns (2HG / 3HG) so world-evaluable
    /// "your turn" / active-player checks include active teammates.
    pub(crate) uses_shared_team_turns: bool,
    pub(crate) exhausted: BTreeSet<(
        ObjectId,
        Option<CharacteristicTimestamp>,
        crate::activated::ActivatedAbilityId,
        ActivationOriginPath,
    )>,
    /// Total times each power-up ability incarnation has been activated (for `ExtraPowerUpActivation`).
    pub(crate) power_up_activations: BTreeMap<
        (
            ObjectId,
            Option<CharacteristicTimestamp>,
            crate::activated::ActivatedAbilityId,
            ActivationOriginPath,
        ),
        u32,
    >,
    pub(crate) attachments: BTreeMap<ObjectId, crate::targets::TargetRef>,
    pub(crate) paired_creatures: BTreeMap<ObjectId, ObjectId>,
    pub(crate) suspend_haste:
        BTreeMap<ObjectId, (crate::priority::SeatId, Option<ContinuousEffectId>)>,
    pub(crate) foretold: BTreeMap<ObjectId, u64>,
    /// Generic mana discount locked when a card was foretold via a granted foretell ability
    /// (CR 702.143a, e.g. Dream Devourer).
    pub(crate) foretold_granted_discount: BTreeMap<ObjectId, u8>,
    pub(crate) saddled: BTreeSet<ObjectId>,
    pub(crate) upkeep_cuts:
        Option<BTreeMap<crate::priority::SeatId, crate::object_identity::ControlEpoch>>,
    pub(crate) speed: BTreeMap<crate::priority::SeatId, u8>,
    pub(crate) city_blessing: BTreeSet<crate::priority::SeatId>,
    pub(crate) player_color_protection: BTreeMap<crate::priority::SeatId, BTreeSet<Color>>,
    pub(crate) experience: BTreeMap<crate::priority::SeatId, RulesInteger>,
    /// Generic non-poison player counters (such as Energy) keyed by counter kind and seat.
    pub(crate) player_counters:
        BTreeMap<crate::effects::CounterKind, BTreeMap<crate::priority::SeatId, RulesInteger>>,
    /// Game-wide monarch designation, independent of the permanent that created it.
    pub(crate) monarch: Option<crate::priority::SeatId>,
    /// Designated PvE Challenge Deck opponent seat (Face the Hydra, Battle the Horde, Defeat a God).
    pub(crate) challenge_deck_seat: Option<crate::priority::SeatId>,
    /// Most recent named option chosen by each player for a given source object (e.g. Two Streams
    /// Facility's `"green anchor"` / `"red waterfall"`). Stored lowercase-normalized.
    pub(crate) player_named_choices: BTreeMap<(ObjectId, crate::priority::SeatId), String>,
    pub(crate) lore: BTreeMap<ObjectId, spellwake_contracts::RulesInteger>,
    pub(crate) life_lost_this_turn: BTreeMap<SeatId, RulesInteger>,
    pub(crate) life_gained_this_turn: BTreeMap<SeatId, RulesInteger>,
    pub(crate) spells_cast_this_turn: BTreeMap<SeatId, u16>,
    /// Count of spells cast by each seat during the current turn that spent mana with a given source trait.
    pub(crate) spells_cast_with_mana_trait_this_turn:
        BTreeMap<(SeatId, crate::program::ManaSourceTrait), u32>,
    /// Count of cards foretold by each seat during the current turn (CR 702.143).
    pub(crate) foretold_this_turn: BTreeMap<SeatId, u32>,
    pub(crate) attacked_this_turn_players: BTreeSet<SeatId>,
    pub(crate) creatures_entered_this_turn: BTreeMap<SeatId, u16>,
    pub(crate) permanents_left_battlefield_this_turn: BTreeMap<SeatId, u16>,
    pub(crate) cards_discarded_this_turn: BTreeMap<SeatId, u16>,
    pub(crate) cards_cycled_this_turn: BTreeMap<SeatId, u16>,
    pub(crate) permanents_sacrificed_this_turn: BTreeMap<SeatId, u16>,
    pub(crate) cards_drawn_this_turn_counts: BTreeMap<SeatId, u16>,
    /// Per-seat count of cards drawn during the current draw step (cleared on step/turn change).
    pub(crate) cards_drawn_in_draw_step_counts: BTreeMap<SeatId, u16>,
    /// Physical `ObjectId`s currently in hand that were drawn this turn (e.g. Sylvan Library).
    pub(crate) objects_drawn_this_turn: BTreeSet<ObjectId>,
    pub(crate) descended_this_turn: BTreeSet<SeatId>,
    pub(crate) committed_crime_this_turn: BTreeSet<SeatId>,
    pub(crate) crimes_committed_this_turn: BTreeMap<SeatId, u32>,
    /// Per-seat bitmask of distinct elemental bending actions performed this turn
    /// (bit 0 = waterbend, bit 1 = earthbend, bit 2 = firebend, bit 3 = airbend).
    pub(crate) elemental_bends_this_turn: BTreeMap<SeatId, u8>,
    pub(crate) entered_types_this_turn: BTreeMap<SeatId, BTreeMap<CardType, u16>>,
    pub(crate) permanents_entered_this_turn: BTreeMap<SeatId, u16>,
    pub(crate) nontoken_permanents_entered_this_turn: BTreeSet<SeatId>,
    pub(crate) cast_spell_types_this_turn: BTreeMap<SeatId, BTreeMap<CardType, u16>>,
    pub(crate) noncreature_spells_cast_this_turn: BTreeMap<SeatId, u16>,
    pub(crate) spells_cast_from_hand_this_turn: BTreeMap<SeatId, u16>,
    pub(crate) lands_played_this_turn: BTreeMap<SeatId, u16>,
    pub(crate) cards_left_graveyard_this_turn: BTreeMap<SeatId, u16>,
    pub(crate) nonland_permanents_left_battlefield_this_turn: BTreeMap<SeatId, u16>,
    pub(crate) any_spell_warped_this_turn: bool,
    pub(crate) creatures_died_this_turn_count: u16,
    pub(crate) controlled_creatures_died_this_turn: BTreeMap<SeatId, u16>,
    pub(crate) tokens_created_this_turn: BTreeMap<SeatId, u16>,
    pub(crate) attacking_creatures_this_turn: BTreeMap<SeatId, BTreeSet<ObjectId>>,
    pub(crate) attacked_objects_this_turn: BTreeSet<ObjectId>,
    pub(crate) attacked_battle_this_turn: BTreeSet<ObjectId>,
    pub(crate) attacked_records_this_turn: BTreeMap<SeatId, Vec<ZoneMoveTurnRecord>>,
    pub(crate) blocked_objects_this_turn: BTreeSet<ObjectId>,
    pub(crate) entered_objects_this_turn: BTreeSet<ObjectId>,
    /// Number of combat phases that have begun this turn (1 during the first combat phase).
    pub(crate) combat_phases_this_turn: u8,
    /// Number of cards put into each player's graveyard from anywhere this turn.
    pub(crate) cards_entered_graveyard_this_turn: BTreeMap<SeatId, u16>,
    /// Number of counters placed on creatures by each player this turn.
    pub(crate) counters_placed_on_creatures_this_turn: BTreeMap<SeatId, u16>,
    /// Number of lands that entered the battlefield under each player's control this turn.
    pub(crate) lands_entered_this_turn: BTreeMap<SeatId, u16>,
    /// Number of dice rolled by each player this turn.
    pub(crate) dice_rolled_this_turn: BTreeMap<SeatId, u16>,
    /// Number of coin-flip events performed by each player this turn.
    pub(crate) coin_flips_this_turn: BTreeMap<SeatId, u16>,
    /// Player who exiled a specific linked-exile object (for per-player linked exile permissions such as Uba Mask and Shared Fate).
    pub(crate) linked_exile_actors: BTreeMap<ObjectId, SeatId>,
    /// Total mana value of spells cast by each player this turn.
    pub(crate) other_spells_mv_this_turn: BTreeMap<SeatId, u32>,
    /// Battlefield permanents that entered directly from a graveyard.
    pub(crate) entered_from_graveyard: BTreeSet<ObjectId>,
    /// Battlefield permanents cast via an alternative or conditional keyword cost.
    pub(crate) paid_alternative_objects: BTreeSet<ObjectId>,
    /// Battlefield permanents whose Impending alternative cost was paid (including spell copies
    /// that inherited the Impending choice per CR 702.176a + CR 707.10).
    pub(crate) impending_paid: BTreeSet<ObjectId>,
    /// Power/toughness of the creature sacrificed to pay a spell's Emerge cost, keyed by spell/permanent ObjectId.
    pub(crate) emerge_sacrificed_pt: BTreeMap<ObjectId, (RulesInteger, RulesInteger)>,
    /// Keywords present on creature cards exiled to pay a spell's Escape cost, keyed by spell/permanent ObjectId.
    pub(crate) escape_exiled_creature_keywords: BTreeMap<ObjectId, BTreeSet<KeywordAbility>>,
    /// Graveyard object incarnations that died (moved battlefield -> graveyard) this turn.
    pub(crate) died_this_turn: BTreeSet<ObjectId>,
    /// Graveyard object incarnations put into a graveyard from anywhere this turn.
    pub(crate) put_into_gy_this_turn: BTreeSet<ObjectId>,
    /// Graveyard object incarnations put into a graveyard from a library this turn.
    pub(crate) put_into_gy_from_library_this_turn: BTreeSet<ObjectId>,
    /// Card names chosen via `PromptDomain::CardName` linked to a source permanent.
    pub(crate) named_cards: BTreeMap<ObjectId, String>,
    /// Artist names chosen until end of turn (e.g. Fascist Art Director), keyed by permanent ObjectId.
    pub(crate) eot_chosen_artists: BTreeMap<ObjectId, BTreeSet<String>>,
    /// Artist credit overrides applied until end of turn (e.g. Brushstroke Paintermage).
    pub(crate) eot_artist_overrides: BTreeMap<ObjectId, String>,
    /// Permanent artist credit overrides.
    pub(crate) permanent_artist_overrides: BTreeMap<ObjectId, String>,
    /// Named-card copy overrides applied to spells/permanents (e.g. Transcantation).
    pub(crate) named_card_copy_overrides: BTreeMap<ObjectId, String>,
    /// Until-end-of-turn named-card copy overrides (e.g. Standard Procedure).
    pub(crate) eot_named_card_copy_overrides: BTreeMap<ObjectId, String>,
    /// Until-end-of-turn expansion symbol overrides (e.g. Greater Morphling).
    pub(crate) eot_expansion_symbol_overrides: BTreeMap<ObjectId, String>,
    /// Permanent expansion symbol overrides.
    pub(crate) permanent_expansion_symbol_overrides: BTreeMap<ObjectId, String>,
    /// Creatures currently riding in a log together until end of turn (Unfinity: Log Flume).
    pub(crate) eot_log_groups: Vec<BTreeSet<ObjectId>>,
    /// Floating `{T}` tap symbols added by Sole Performer (spendable to pay `{T}` costs).
    pub(crate) floating_tap_symbols: BTreeMap<SeatId, u32>,
    /// Phases stolen from a player for their next turn (Unstable: Clocknapper): `(victim, thief, phase_label)`.
    pub(crate) stolen_phases: Vec<(SeatId, SeatId, String)>,
    /// Creatures hosted at a Realm enchantment (Playtest: Immersturm Battlefield): `creature -> realm`.
    pub(crate) hosted_at_realm: BTreeMap<ObjectId, ObjectId>,
    /// Current stage (1..=4) for Four-faced permanents (Playtest: Loopy Lobster).
    pub(crate) four_faced_stage: BTreeMap<ObjectId, u8>,
    /// Players currently wearing glasses (Unstable: `Blurry`).
    pub wearing_glasses_seats: BTreeSet<SeatId>,
    /// Players currently wearing denim (Unglued: `Denimwalk`).
    pub wearing_denim_seats: BTreeSet<SeatId>,
    /// Current Commander Bounty (`Wanted!`) reward level (`1..=4`).
    pub bounty_reward_level: u8,
    /// Whether the active Commander Bounty was claimed during the current turn.
    pub bounty_claimed_this_turn: bool,
    /// Creatures that attacked alone this turn, mapped to their controller when declared.
    pub(crate) attacked_alone_this_turn: BTreeMap<ObjectId, SeatId>,
    /// Snapshot of player(s) with the most life (or tied) as the current turn began.
    pub turn_start_most_life_seats: BTreeSet<SeatId>,
    /// Snapshot of player(s) with the most cards in hand (or tied) as the current turn began.
    pub turn_start_most_hand_seats: BTreeSet<SeatId>,
    /// Snapshot of each player's nearest opponent to their left as the current turn began.
    pub turn_start_left_opponent: BTreeMap<SeatId, SeatId>,
    /// Snapshot of each player's nearest opponent to their right as the current turn began.
    pub turn_start_right_opponent: BTreeMap<SeatId, SeatId>,
    /// Snapshot of players wearing glasses when a spell with `Blurry` was cast, keyed by ObjectId.
    pub(crate) blurry_cast_glasses_seats: BTreeMap<ObjectId, BTreeSet<SeatId>>,
    /// Set when the next additional combat phase is created by `KeywordAbility::Aggressive`.
    pub(crate) aggressive_only_next_combat: bool,
    /// True during an additional combat phase created by `KeywordAbility::Aggressive` (only
    /// creatures with `Aggressive` may attack).
    pub(crate) current_combat_aggressive_only: bool,
    /// Secondary card name for Double Agenda conspiracies (CR 702.105b).
    pub(crate) second_named_cards: BTreeMap<ObjectId, String>,
    /// CR 702.106a: Secretly chosen card names for face-down Conspiracies with Hidden Agenda.
    /// Promoted into `named_cards` when the conspiracy is turned face up (CR 702.106b).
    pub(crate) hidden_agenda_names: BTreeMap<ObjectId, String>,
    /// CR 702.105b: Second secretly chosen card name for face-down Conspiracies with Double Agenda.
    /// Promoted into `second_named_cards` when the conspiracy is turned face up.
    pub(crate) hidden_agenda_second_names: BTreeMap<ObjectId, String>,
    /// Pre-game and draft-phase notes (Conspiracy / draft-matters cards).
    pub(crate) draft_notes: Box<crate::draft_notes::DraftNoteStore>,
    /// Physical dexterity flip outcomes keyed by source object (honor-system tabletop hook).
    pub(crate) last_physical_flip_turned_over: BTreeMap<ObjectId, bool>,
    pub(crate) last_physical_flip_touched: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    /// Union of names of all nonlegendary creature cards registered in the game (CR 201.3 / Spy Kit).
    pub(crate) nonlegendary_creature_card_names: spellwake_contracts::names::ObjectNames,
    pub(crate) activated_sources_this_turn: BTreeMap<ObjectId, u16>,
    pub(crate) ability_resolutions_by_source_this_turn: BTreeMap<ObjectId, u16>,
    pub(crate) activated_resolutions_this_turn: BTreeMap<(ObjectId, ActivationOriginPath), u16>,
    pub(crate) ability_resolutions_by_trigger_this_turn:
        BTreeMap<(ObjectId, crate::program::TriggeredAbilityId), u16>,
    pub(crate) players_dealt_damage_this_turn: BTreeSet<SeatId>,
    pub(crate) players_dealt_combat_damage_this_turn: BTreeSet<SeatId>,
    /// Players dealt combat damage since their last turn ended (cleared for a player when their turn ends).
    pub(crate) players_dealt_combat_damage_since_last_turn: BTreeSet<SeatId>,
    /// `(damaged_player, source_name)` pairs for combat damage dealt by objects this game (e.g. Gollum, Obsessed Stalker).
    pub(crate) players_dealt_combat_damage_by_name_this_game: BTreeSet<(SeatId, String)>,
    /// Greatest amount of damage dealt by a single source in a single damage event this turn.
    pub(crate) max_damage_dealt_by_single_source_this_turn: RulesInteger,
    /// Players under whose control a permanent entered the battlefield face down this turn.
    pub(crate) players_entered_face_down_this_turn: BTreeSet<SeatId>,
    /// Players who turned a permanent face up this turn.
    pub(crate) players_turned_face_up_this_turn: BTreeSet<SeatId>,
    /// Total number of times each player has cast a commander from the command zone this game.
    pub(crate) commander_casts_by_seat: BTreeMap<SeatId, RulesInteger>,
    pub(crate) players_dealt_noncombat_damage_this_turn: BTreeSet<SeatId>,
    pub(crate) object_damage_taken_this_turn: BTreeMap<ObjectId, RulesInteger>,
    /// Filtered spell-cast history per seat this turn (cleared at turn start).
    pub(crate) cast_spells_this_turn: BTreeMap<SeatId, Vec<CastSpellTurnRecord>>,
    /// Turn-local monotonic spell-cast sequence counter (reset at turn start).
    pub(crate) next_cast_seq_this_turn: u32,
    /// Players who activated an ability of a card in a graveyard this turn.
    pub(crate) activated_graveyard_ability_this_turn: BTreeSet<SeatId>,
    /// Life lost by each seat during the previous turn (rotated on turn start).
    pub(crate) life_lost_last_turn: BTreeMap<SeatId, RulesInteger>,
    /// Number of spells cast by each seat during the previous turn (rotated on turn start).
    pub(crate) spells_cast_last_turn: BTreeMap<SeatId, RulesInteger>,
    /// Number of cards drawn by each seat during the previous turn (rotated on turn start).
    pub(crate) cards_drawn_last_turn: BTreeMap<SeatId, u16>,
    /// For each perspective seat, the set of seats that have cast a spell since that seat's
    /// last turn ended (cleared for a seat when its turn ends).
    pub(crate) spells_cast_since_last_turn_ended: BTreeMap<SeatId, BTreeSet<SeatId>>,
    /// `(actor, plane)` pairs planeswalked to during the current turn (cleared at turn start).
    pub(crate) planeswalked_to_this_turn: BTreeSet<(SeatId, ObjectId)>,
    /// Total cards put into exile this turn.
    pub(crate) cards_exiled_this_turn: u32,
    /// Filtered graveyard-arrival records this turn.
    pub(crate) cards_put_into_graveyard_this_turn: Vec<ZoneMoveTurnRecord>,
    pub(crate) cards_left_graveyard_records_this_turn: Vec<ZoneMoveTurnRecord>,
    /// Filtered sacrifice records per player this turn.
    pub(crate) sacrificed_this_turn: BTreeMap<SeatId, Vec<ZoneMoveTurnRecord>>,
    /// Whether any definition in this game queries per-source damage-dealt turn provenance.
    pub(crate) track_damage_dealt_by: bool,
    /// Total damage dealt by each source object this turn.
    pub(crate) damage_dealt_this_turn_by: BTreeMap<ObjectId, RulesInteger>,
    /// Opponents dealt damage by each source object this turn.
    pub(crate) damage_dealt_to_opponents_this_turn: BTreeMap<ObjectId, BTreeSet<SeatId>>,
    /// Source objects that dealt any positive damage this turn.
    pub(crate) objects_that_dealt_damage_this_turn: BTreeSet<ObjectId>,
    /// Detailed per-event turn damage records preserving source characteristics at the moment damage was dealt.
    pub(crate) turn_damage_records: Vec<TurnDamageRecord>,
    /// Die-roll totals previously rolled this turn by `(source_object, activated_ability_path)`.
    pub(crate) turn_ability_die_totals:
        BTreeMap<(ObjectId, Option<ActivationOriginPath>), Vec<RulesInteger>>,
    /// Starting library size recorded for each seat at game start (e.g. Witty Demon).
    pub(crate) starting_library_sizes: BTreeMap<SeatId, usize>,
    /// Minimum deck size for this game's format (default 60; configurable for Limited/Commander).
    pub(crate) minimum_deck_size: usize,
    /// Number of games each seat has lost in the current match (e.g. Ruff, Underdog Champ).
    pub(crate) match_games_lost: BTreeMap<SeatId, u32>,
    /// Seats that were "way behind" at any point during the current turn (e.g. Knight of Lost Causes).
    pub(crate) way_behind_this_turn: BTreeSet<SeatId>,
    /// `(victim, scary_controller)` pairs where `victim` became afraid of `scary_controller` this turn
    /// because a Horror, Nightmare, enchantment, or face-down creature entered or attacked them (e.g. Creepy Crawler).
    pub(crate) players_afraid_of_this_turn: BTreeSet<(SeatId, SeatId)>,
    /// Players dealt any positive damage by each source object this turn.
    pub(crate) damage_dealt_to_players_this_turn: BTreeMap<ObjectId, BTreeSet<SeatId>>,
    /// Players dealt any positive damage by each source object while on the battlefield (CR 400.7).
    pub(crate) players_damaged_by_source: BTreeMap<ObjectId, BTreeSet<SeatId>>,
    /// Players dealt positive combat damage by each source object while on the battlefield (CR 400.7).
    pub(crate) combat_players_damaged_by_source: BTreeMap<ObjectId, BTreeSet<SeatId>>,
    /// Source objects that dealt combat damage to a player this turn.
    pub(crate) combat_damage_dealt_to_player_this_turn: BTreeSet<ObjectId>,
    /// Total excess damage received by each permanent object this turn (CR 120.4a).
    pub(crate) excess_damage_received_this_turn: BTreeMap<ObjectId, RulesInteger>,
    /// Card types of permanents controlled by each seat that received excess damage this turn (CR 120.4a).
    pub(crate) excess_damage_received_by_controller_this_turn:
        BTreeMap<SeatId, crate::program::CardTypeMask>,
    /// Seats that were directly attacked during the current step (CR 508.1).
    pub(crate) players_attacked_this_step: BTreeSet<SeatId>,
    /// Active player who owns the currently open combat phase (for `finish_current_combat`).
    pub(crate) current_combat_owner: Option<SeatId>,
    /// For each creature declared attacking a player (not a planeswalker) during the current combat,
    /// the defending player it attacked (CR 508.1 / 508.4).
    pub(crate) current_combat_attacked_player_by_object: BTreeMap<ObjectId, SeatId>,
    /// For each controller, the map of `attacker -> defending_player` from that controller's most
    /// recently completed combat phase (e.g., Territorial Hellkite).
    pub(crate) last_combat_attacked_player_by_controller:
        BTreeMap<SeatId, BTreeMap<ObjectId, SeatId>>,
    /// Objects that attacked during the previous turn (rotated on turn start).
    pub(crate) attacked_objects_last_turn: BTreeSet<ObjectId>,
    /// Objects that attacked during each player's most recent completed turn (updated at cleanup).
    pub(crate) attacked_during_controllers_last_turn: BTreeMap<SeatId, BTreeSet<ObjectId>>,
    /// Permanents currently goaded by at least one player (synced from effect state).
    pub(crate) goaded_objects: BTreeSet<ObjectId>,
    /// Attacking creatures that became blocked this turn.
    pub(crate) was_blocked_this_turn: BTreeSet<ObjectId>,
    /// Permanents turned face up this turn.
    pub(crate) turned_face_up_this_turn: BTreeSet<ObjectId>,
    /// Battlefield permanents that were untapped at the beginning of the current turn.
    pub(crate) started_turn_untapped: BTreeSet<ObjectId>,
    /// Creatures that enlisted another creature during the current combat/turn.
    pub(crate) enlisted_this_turn: BTreeSet<ObjectId>,
    /// Creatures that were forced to attack (goaded or must-attack) during the current turn.
    pub(crate) forced_attackers_this_turn: BTreeSet<ObjectId>,
    /// Creatures that were eligible to declare as attackers during a declare attackers step this turn.
    pub(crate) could_attack_this_turn: BTreeSet<ObjectId>,
    /// Creatures that fought another creature this turn.
    pub(crate) fought_this_turn: BTreeSet<ObjectId>,
    /// Cards milled into a graveyard this turn.
    pub(crate) milled_this_turn: BTreeSet<ObjectId>,
    /// Cards surveilled this turn.
    pub(crate) surveilled_this_turn: BTreeSet<ObjectId>,
    /// Permanents that had one or more counters put on them this turn.
    pub(crate) counters_put_on_objects_this_turn: BTreeSet<ObjectId>,
    /// Map from Vehicle object to creatures that crewed it this turn.
    pub(crate) crewed_by_this_turn: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    /// Map from Mount object to creatures that saddled it this turn.
    pub(crate) saddled_by_this_turn: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    /// Lands tapped for mana this turn.
    pub(crate) tapped_land_for_mana_this_turn: BTreeSet<ObjectId>,
    /// Most recent mana types produced by each mana source this turn (for `EffectManaYield::TriggerSourceProduced`).
    pub(crate) last_mana_produced_by_source: BTreeMap<ObjectId, BTreeSet<crate::mana::ManaType>>,
    /// Permanents controlled continuously by their current controller since turn start.
    pub(crate) controlled_continuously_since_turn_start: BTreeSet<ObjectId>,
    /// Permanents that came under their current controller's control this turn.
    pub(crate) came_under_control_this_turn: BTreeSet<ObjectId>,
    /// Permanents whose activated abilities were activated this turn.
    pub(crate) activated_this_turn: BTreeSet<ObjectId>,
    /// Objects that dealt combat damage this turn.
    pub(crate) dealt_combat_damage_this_turn: BTreeSet<ObjectId>,
    /// Objects dealt damage by each source object at any point this game.
    pub(crate) dealt_damage_by_source_this_game: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    /// Number of creatures controlled by each seat that left the battlefield this turn.
    pub(crate) creatures_left_bf_this_turn: BTreeMap<SeatId, u16>,
    /// Number of opponents' creatures exiled by each seat this turn.
    pub(crate) opponents_creatures_exiled_this_turn: BTreeMap<SeatId, u16>,
    /// Total mana spent by each seat to cast spells this turn (CR 700.13 Expend).
    pub(crate) spell_mana_spent_this_turn: BTreeMap<SeatId, u64>,
    /// Amount of energy counters paid or lost by each seat this turn.
    pub(crate) energy_paid_or_lost_this_turn: BTreeMap<SeatId, RulesInteger>,
    /// Total damage dealt to each player this turn.
    pub(crate) damage_dealt_to_player_this_turn: BTreeMap<SeatId, u32>,
    /// Total noncombat damage dealt to opponents of each seat this turn.
    pub(crate) noncombat_damage_dealt_to_opponents_this_turn: BTreeMap<SeatId, u32>,
    /// Number of permanents destroyed by each seat this turn.
    pub(crate) destroyed_by_controller_this_turn: BTreeMap<SeatId, u16>,
    /// Number of permanents returned to hand from the battlefield per seat this turn.
    pub(crate) returned_to_hand_from_bf_this_turn: BTreeMap<SeatId, u16>,
    /// Number of permanents that entered under each seat's control during the previous turn.
    pub(crate) entered_under_control_last_turn: BTreeMap<SeatId, u16>,
    /// Seats that cast a spell or put a permanent onto the battlefield during the previous turn.
    pub(crate) cast_spell_or_put_permanent_last_turn: BTreeSet<SeatId>,
    /// Players who cast a spell or put a nontoken permanent onto the battlefield during their own last turn (Arboria).
    pub(crate) cast_spell_or_nontoken_permanent_own_last_turn: BTreeSet<SeatId>,
    /// Players who cast a spell or put any permanent onto the battlefield during their own last turn.
    pub(crate) cast_spell_or_permanent_own_last_turn: BTreeSet<SeatId>,
    /// Colors of the most recently cast spell in the game.
    pub(crate) most_recent_spell_colors: BTreeSet<Color>,
    /// Color mask of the most recently cast spell during the current turn (for Mana Maze).
    pub(crate) last_cast_spell_colors: crate::program::ColorMask,
    /// `(attacker_seat, defender_seat)` pairs where `attacker_seat` directly attacked `defender_seat` this turn.
    pub(crate) attacked_player_this_turn: BTreeSet<(SeatId, SeatId)>,
    /// `(attacker_seat, defender_seat)` pairs where `attacker_seat` attacked a planeswalker controlled by `defender_seat` this turn.
    pub(crate) attacked_planeswalker_controller_this_turn: BTreeSet<(SeatId, SeatId)>,
    /// `(attacker_seat, defender_seat)` pairs rotated from `attacked_player_this_turn` at turn start.
    pub(crate) attacked_player_last_turn: BTreeSet<(SeatId, SeatId)>,
    /// For each player `attacker_seat`, the set of players they attacked during `attacker_seat`'s
    /// most recently completed turn (persists across intervening opponents' turns in multiplayer).
    pub(crate) attacked_player_during_own_last_turn: BTreeMap<SeatId, BTreeSet<SeatId>>,
    /// Seats dealt noncombat damage during the previous turn (rotated from `players_dealt_noncombat_damage_this_turn`).
    pub(crate) dealt_noncombat_damage_last_turn: BTreeSet<SeatId>,
    /// Seats that had zero cards in hand as the current turn began.
    pub(crate) empty_hand_at_turn_start: BTreeSet<SeatId>,
    /// Monotone total number of spells cast across the entire game (for `IsFirstSpellCastThisGame`).
    pub(crate) spells_cast_this_game: u32,
    pub(crate) spells_cast_by_player_this_game: BTreeMap<SeatId, u32>,
    /// Number of extra turns each seat has actually begun during the current game.
    pub(crate) extra_turns_begun_this_game: BTreeMap<SeatId, u32>,
    /// Number of modal choices (dilemmas) each seat has made during the current turn.
    pub(crate) modal_choices_this_turn: BTreeMap<SeatId, u32>,
    /// Seats that searched a library during the current turn.
    pub(crate) searched_library_this_turn: BTreeSet<SeatId>,
    /// Seats that scried or surveilled during the current turn.
    pub(crate) scried_or_surveilled_this_turn: BTreeSet<SeatId>,
    /// Seats that surveilled during the current turn.
    pub(crate) surveilled_players_this_turn: BTreeSet<SeatId>,
    /// Number of Attractions each seat has visited during the current turn (CR 701.49a).
    pub(crate) attractions_visited_this_turn: BTreeMap<SeatId, u32>,
    /// Seats that played a land or cast a spell from exile during the current turn.
    pub(crate) played_from_exile_this_turn: BTreeSet<SeatId>,
    /// Detailed token-creation records per creator during the current turn.
    pub(crate) tokens_created_records_this_turn: BTreeMap<SeatId, Vec<ZoneMoveTurnRecord>>,
    pub(crate) spells_countered_by_opponent_records_this_turn:
        BTreeMap<SeatId, Vec<ZoneMoveTurnRecord>>,
    /// Player who held the monarch designation as the current turn began.
    pub(crate) monarch_at_turn_start: Option<SeatId>,
    /// Permanent game-long player designation for `ThresholdDesignation::EnduringStory` (mirrors `city_blessing`).
    pub(crate) enduring_story_players: BTreeSet<SeatId>,
    /// Active Haunt links (CR 702.55): exiled haunting card `ObjectId` -> haunted permanent `ObjectId`.
    pub(crate) haunting_target: BTreeMap<ObjectId, ObjectId>,
    /// Stuck-together card groups (e.g. S.N.O.T.): permanent `ObjectId` -> member `ObjectId`s forming it.
    pub(crate) stuck_together_groups: BTreeMap<ObjectId, Vec<ObjectId>>,
    /// Additional hosts for multi-target Auras (`EnchantRestriction::Multiple`, e.g. Soulmates).
    pub(crate) secondary_attachments: BTreeMap<ObjectId, Vec<crate::targets::TargetRef>>,
    /// Players currently turned to stone (synced from active `TemporaryRuleKind::TurnedToStone` rules).
    pub(crate) stoned_players: BTreeSet<SeatId>,
    /// Number of times each object became tapped during the current turn.
    pub(crate) times_tapped_this_turn: BTreeMap<ObjectId, u16>,
    /// Number of counter-placement events on each object during the current turn.
    pub(crate) times_counters_put_on_object_this_turn: BTreeMap<ObjectId, u16>,
    /// Total counters of each kind placed on each object during the current turn.
    pub(crate) counters_put_by_kind_this_turn:
        BTreeMap<(ObjectId, crate::effects::CounterKind), u16>,
    /// Total counters of each kind placed on each object by a specific seat during the current turn.
    pub(crate) counters_put_by_controller_this_turn:
        BTreeMap<(ObjectId, SeatId, crate::effects::CounterKind), u16>,
    pub(crate) counters_removed_by_controller_this_turn:
        BTreeMap<(ObjectId, SeatId, crate::effects::CounterKind), u16>,
    /// Number of times each object regenerated during the current turn.
    pub(crate) regenerated_this_turn: BTreeMap<ObjectId, u16>,
    /// Number of times each object was declared as an attacker during the current turn.
    pub(crate) times_attacked_this_turn: BTreeMap<ObjectId, u16>,
    /// Objects dealt damage by each source object during the current turn.
    pub(crate) dealt_damage_by_source_this_turn: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    /// Current 1-based game turn number synchronized at turn start.
    pub(crate) current_turn_number: u64,
    /// Number of turns each seat has started this game (incremented at each turn start).
    pub(crate) turns_started_by_seat: BTreeMap<SeatId, u32>,
    /// Borrowable unspent mana snapshot per seat and mana type for world-eval queries.
    pub(crate) unspent_mana_by_seat: BTreeMap<SeatId, BTreeMap<crate::mana::ManaType, u32>>,
    /// Optional additional-cost payment count from the most recent cast/resolution event.
    pub(crate) last_additional_cost_paid_count: u16,
    /// Per-player vote counts from the most recent `PlayerMutation::Vote` event.
    pub(crate) last_vote_counts_by_player: BTreeMap<SeatId, u16>,
    /// Coin-flip outcomes (`true` = heads, `false` = tails) from the most recent coin-flip event.
    pub(crate) last_coin_flip_results: Vec<bool>,
    /// Origin zone each battlefield permanent entered from.
    pub(crate) entered_from_zone: BTreeMap<ObjectId, crate::program::SourceZoneFilter>,
    /// Origin zone each battlefield permanent was played/cast from (CR 601.1 / 305.4).
    pub(crate) played_from_zone: BTreeMap<ObjectId, crate::program::SourceZoneFilter>,
    /// Battlefield permanents cast by their current controller.
    pub(crate) cast_by_controller_objects: BTreeSet<ObjectId>,
    /// Battlefield permanents cast from hand.
    pub(crate) cast_from_hand_objects: BTreeSet<ObjectId>,
    /// Battlefield permanents that entered or were cast from a graveyard.
    pub(crate) entered_from_graveyard_objects: BTreeSet<ObjectId>,
    /// Battlefield permanents that entered or were cast from exile.
    pub(crate) entered_from_exile_objects: BTreeSet<ObjectId>,
    /// Card incarnations cycled or discarded during the current turn.
    pub(crate) cycled_or_discarded_objects_this_turn: BTreeSet<ObjectId>,
    /// Creatures explicitly declared as attackers during the current turn (excludes put-onto-bf attacking).
    pub(crate) declared_attackers_this_turn: BTreeSet<ObjectId>,
    /// Battlefield permanents that attacked or blocked since their controller's last upkeep.
    pub(crate) attacked_or_blocked_since_last_upkeep: BTreeSet<ObjectId>,
    /// Greatest single damage amount dealt to a creature during the current turn.
    pub(crate) greatest_damage_dealt_to_creature_this_turn: u32,
    /// Seats under whose control a permanent entered face down during the current turn.
    pub(crate) permanent_entered_face_down_this_turn: BTreeSet<SeatId>,
    /// Seats that activated an exhaust ability during the current turn.
    pub(crate) exhaust_activated_this_turn: BTreeSet<SeatId>,
    /// Number of times each seat has ventured into the dungeon during the current turn.
    pub(crate) ventures_this_turn: BTreeMap<SeatId, u16>,
    /// Objects whose ability added mana during the current turn.
    pub(crate) ability_added_mana_this_turn: BTreeSet<ObjectId>,
    /// Count of spells cast per `(seat, card_name)` across the entire game (Approach of the Second Sun).
    pub(crate) spell_names_cast_this_game: BTreeMap<(SeatId, String), u32>,
    /// Spells owned/controlled by each seat countered by an opponent's spell or ability this turn (Summoning Trap).
    pub(crate) spells_countered_by_opponent_this_turn: BTreeMap<SeatId, Vec<ObjectId>>,
    /// Permanents controlled by each seat destroyed by an opponent's spell or ability this turn (Cobra Trap).
    pub(crate) permanents_destroyed_by_opponent_this_turn: BTreeMap<SeatId, Vec<ObjectId>>,
    /// Seats from whose graveyard a creature card left during the current turn (Syrix).
    pub(crate) creatures_left_graveyard_this_turn: BTreeSet<SeatId>,
    /// Number of token-creation events per seat during the current turn (`FirstTokenCreationThisTurn`).
    pub(crate) token_creations_this_turn: BTreeMap<SeatId, u16>,
    /// Number of activated ability activations per seat during the current turn (`FirstActivatedAbilityThisTurn`).
    pub(crate) activated_abilities_this_turn: BTreeMap<SeatId, u16>,
    /// Number of times each step has begun during the current turn (`StepCountThisTurn`).
    pub(crate) steps_begun_this_turn: BTreeMap<crate::turn::Step, u8>,
    /// Number chosen as a permanent entered the battlefield (Shapeshifter).
    pub(crate) entry_chosen_numbers: BTreeMap<ObjectId, u32>,
    /// Number of permanents sacrificed as a permanent entered the battlefield (Wood Elemental).
    pub(crate) entry_sacrificed_counts: BTreeMap<ObjectId, u32>,
    /// Permanent chosen as a source permanent entered the battlefield (Scheming Fence).
    pub(crate) entry_chosen_permanents: BTreeMap<ObjectId, ObjectId>,
    /// Objects phased out by a source permanent's ability (Ferris Wheel: `NotPhasedOutWithSelf`).
    pub(crate) phased_out_by_source: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    /// Copiable program snapshot of each `entry_chosen_permanents` donor at the time it was chosen
    /// (CR 707.2 last-known copiable values if the chosen permanent later leaves the battlefield).
    pub(crate) entry_chosen_permanent_snapshots: BTreeMap<ObjectId, Box<crate::program::Program>>,
    /// Planeswalker subtype chosen as a source permanent entered the battlefield (Deification).
    pub(crate) entry_planeswalker_types: BTreeMap<ObjectId, crate::program::PlaneswalkerSubtype>,
    /// Land subtype chosen as a source entered or resolved (March from Velis Vel, basic/nonbasic land type choices).
    pub(crate) entry_land_types: BTreeMap<ObjectId, crate::land::LandType>,
    /// Objects that dealt combat damage during the current turn (`NotDealtCombatDamageYet`).
    pub(crate) dealt_combat_damage_objects_this_turn: BTreeSet<ObjectId>,
    /// Number of creatures devoured by each permanent as it entered (CR 702.82).
    pub(crate) devoured_counts: BTreeMap<ObjectId, u32>,
    /// Seats that have lost/departed the game so far (`PlayersWhoLostGame`).
    pub(crate) players_who_lost_game: BTreeSet<SeatId>,
    /// CR 800.4a LKI snapshots of battlefield permanents controlled by each player immediately
    /// before that player lost the game.
    pub(crate) permanents_controlled_at_loss: BTreeMap<SeatId, Vec<LostPermanentSnapshot>>,
    /// Attacking creature objects mapped by the player they attacked this turn (`PlayerAttackedByFilterThisTurn`).
    pub(crate) attacked_by_objects_this_turn: BTreeMap<SeatId, BTreeSet<ObjectId>>,
    /// Blocker -> set of attacking creatures blocked by that blocker during the current turn
    /// (`BLOCKED_BY_TARGET_THIS_TURN`, Glyph of Doom, Triton Tactics, Glyph of Reincarnation).
    pub(crate) blocked_by_this_turn: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    /// Blocker-to-attackers assignments captured when blockers are removed from combat during
    /// the current combat phase (cleared at combat end; used by Sorrow's Path).
    pub(crate) last_removed_blocker_assignments: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    /// Per-(source object, counter kind) set of objects that had a counter of that kind placed
    /// by that source and have not yet had a counter of that kind removed by that same source
    /// (e.g. Cyclopean Tomb).
    pub(crate) counter_put_not_removed_by_source:
        BTreeMap<(ObjectId, crate::effects::CounterKind), BTreeSet<ObjectId>>,
    /// Distinct stack entries (spells or abilities) that caused one or more players to guess or
    /// to group cards or permanents into piles during the current turn (e.g. The Celestial Toymaker).
    pub(crate) guess_or_pile_entries_this_turn: BTreeSet<crate::stack_window::StackEntryId>,
    /// Per-exiled-card noted counter snapshots (kind -> count), keyed by the exiled card's
    /// `ObjectId` so copied activations never collide (e.g. Tawnos's Coffin).
    pub(crate) noted_counters_by_exiled_card:
        BTreeMap<ObjectId, BTreeMap<crate::effects::CounterKind, RulesInteger>>,
    /// Pre-departure counter snapshots for permanents that left the battlefield, used by effects
    /// that exile a permanent and then note the counters that were on it (CR 400.7, Tawnos's Coffin).
    pub(crate) last_departed_counters:
        BTreeMap<ObjectId, BTreeMap<crate::effects::CounterKind, RulesInteger>>,
    /// Detailed per-pair turn block snapshots preserving supertypes and subtypes at block declaration.
    pub(crate) turn_block_records: Vec<TurnBlockRecord>,
    /// Game-scoped `(seat, card_name) -> count` of spells cast by each player this game (Approach of the Second Sun).
    pub(crate) spells_cast_names_this_game: BTreeMap<(SeatId, String), u16>,
    /// Graveyard object incarnations put into a graveyard during the current combat phase
    /// (`NOT_PUT_INTO_GY_THIS_COMBAT`, Storrev).
    pub(crate) put_into_gy_this_combat: BTreeSet<ObjectId>,
    /// Objects that dealt combat damage to each player during the current combat phase.
    pub(crate) combat_damage_dealt_to_players_this_combat: BTreeMap<ObjectId, BTreeSet<SeatId>>,
    /// Objects that dealt any damage (combat or noncombat) to each player during the current combat phase.
    pub(crate) damage_dealt_to_players_this_combat: BTreeMap<ObjectId, BTreeSet<SeatId>>,
    /// Game-scoped `(seat, card_name)` pairs for resolved spells with `Program.paradigm`.
    pub(crate) paradigm_resolved_names: BTreeSet<(SeatId, String)>,
    /// Current turn's active player seat, updated at turn start (`CONTROLLED_BY_ACTIVE_PLAYER`).
    pub(crate) active_player_seat: Option<SeatId>,
    /// Starting player seat for the game (CR 103.2, e.g. Forsaken Crossroads, Patient Turtle).
    pub(crate) starting_player_seat: Option<SeatId>,
    /// Actual damage pairs retained until cleanup when a definition uses that history.
    pub(crate) creature_damage_pairs: Option<BTreeSet<(ObjectId, ObjectId)>>,
    pub(crate) vow_counters: BTreeMap<ObjectId, RulesInteger>,
    pub(crate) vow_protected_players: BTreeMap<ObjectId, BTreeSet<SeatId>>,
    pub(crate) corpse_counters: BTreeMap<ObjectId, RulesInteger>,
    pub(crate) blessing_counters: BTreeMap<ObjectId, RulesInteger>,
    pub(crate) despair_counters: BTreeMap<ObjectId, RulesInteger>,
    pub(crate) hatchling_counters: BTreeMap<ObjectId, RulesInteger>,
    pub(crate) named_counters:
        BTreeMap<crate::effects::CounterKind, BTreeMap<ObjectId, RulesInteger>>,
    pub(crate) imprinted_cards: BTreeMap<ObjectId, Vec<ObjectId>>,
    pub(crate) ability_donors_in_exile: BTreeMap<ObjectId, Vec<ObjectId>>,
    pub(crate) linked_exiles: BTreeMap<ObjectId, Vec<ObjectId>>,
    /// Card names of the source object that exiled each exiled card incarnation (CR 400.7,
    /// e.g. "cards exiled with Tibalt, Cosmic Impostor").
    pub(crate) exiled_by_source_names: BTreeMap<ObjectId, Vec<String>>,
    /// CR 610.3: exiled cards linked via `UntilSourceLeaves` that came from a hand return to hand.
    pub(crate) linked_exile_return_to_hand: BTreeSet<ObjectId>,
    /// Linked-exile objects tied to a source without an automatic Banishing-Light LTB return
    /// (e.g. cards with explicit LTB triggers or static/activated linked-exile queries, CR 607.2a).
    pub(crate) linked_exile_no_auto_return: BTreeSet<ObjectId>,
    pub(crate) linked_put_onto_battlefield: BTreeMap<ObjectId, Vec<ObjectId>>,
    pub(crate) granted_suspend: BTreeSet<ObjectId>,
    pub(crate) chosen_entry_players: BTreeMap<ObjectId, [crate::priority::SeatId; 2]>,
    pub(crate) entry_color_choices: BTreeMap<ObjectId, Color>,
    pub(crate) entry_color_masks: BTreeMap<ObjectId, crate::program::ColorMask>,
    /// Stack spell objects cast using a `FlashSacrificeAtCleanup` permission at instant speed
    /// (e.g. Necromancy); when they enter the battlefield, register a one-shot cleanup sacrifice trigger.
    pub(crate) flash_sac_cleanup_spells: BTreeSet<ObjectId>,
    /// Last-known evaluated P/T of permanents immediately before leaving the battlefield
    /// (CR 608.2h LKI for resolving ETB/death triggers whose subject already left play).
    pub(crate) last_known_battlefield_pt: BTreeMap<ObjectId, PowerToughness>,
    pub(crate) entry_option_choices: BTreeMap<ObjectId, u8>,
    pub(crate) entry_chosen_card_types: BTreeMap<ObjectId, CardType>,
    pub(crate) entry_player_option_choices: BTreeMap<(ObjectId, SeatId), u8>,
    pub(crate) entry_player_choices: BTreeMap<ObjectId, SeatId>,
    /// When `ArchenemyState` is present, tracks which ongoing scheme objects are currently
    /// face-up and active in the command zone (CR 904.9). `None` when no `ArchenemyState` is configured.
    pub(crate) active_ongoing_schemes: Option<BTreeMap<ObjectId, CharacteristicTimestamp>>,
    /// CR 123.6b: Name stickers placed on objects as `(word, optional_word_index)`.
    pub(crate) name_stickers: BTreeMap<ObjectId, Vec<(String, Option<usize>)>>,
    /// CR 123.5b: Typed ability stickers placed on objects with CR 613.7 placement timestamps.
    pub(crate) ability_stickers:
        BTreeMap<ObjectId, Vec<(CharacteristicTimestamp, crate::program::StickerAbilityRow)>>,
    /// CR 123.5c: Typed power/toughness stickers placed on objects with CR 613.7 placement timestamps.
    pub(crate) pt_stickers:
        BTreeMap<ObjectId, Vec<(CharacteristicTimestamp, crate::program::StickerPtRow)>>,
    /// CR 123.3a: Ability sticker row indices already removed from `(owner, sheet_card)`.
    pub(crate) used_ability_sticker_rows: BTreeMap<(SeatId, CardId), BTreeSet<usize>>,
    /// CR 123.3a: Power/toughness sticker row indices already removed from `(owner, sheet_card)`.
    pub(crate) used_pt_sticker_rows: BTreeMap<(SeatId, CardId), BTreeSet<usize>>,
    /// Stored die roll results `(sides, value)` attached to permanents (e.g. Centaur of Attention).
    pub(crate) stored_die_results: BTreeMap<ObjectId, Vec<(u16, u16)>>,
    /// Free-text entry choices (word, artist, watermark, keyword/ability word, counter kind) keyed by ObjectId.
    pub(crate) entry_chosen_texts: BTreeMap<ObjectId, String>,
    /// Number of cards revealed by each seat during the current turn (cleared at turn start).
    pub(crate) cards_revealed_this_turn: BTreeMap<SeatId, u32>,
    /// Seats that tapped any permanent during the current turn (cleared at turn start).
    pub(crate) tapped_permanent_this_turn: BTreeSet<SeatId>,
    /// Seats that tapped any nonland permanent during the current turn (cleared at turn start).
    pub(crate) tapped_nonland_this_turn: BTreeSet<SeatId>,
    /// Number of folds recorded on a folded permanent (e.g. Contortionist / Octo Opus).
    pub(crate) permanent_fold_counts: BTreeMap<ObjectId, u32>,
    /// Bitmask of mana values `1..=9` (bits `0..9`) with chip counters on a B-I-N-G-O grid permanent.
    pub(crate) bingo_marked_mana_values: BTreeMap<ObjectId, u16>,
    /// Randomly chosen digits `(digit 0..=9, crossed_out)` tracked per permanent (Playtest: Duelists' Convocation International).
    pub(crate) chosen_digits: BTreeMap<ObjectId, Vec<(u8, bool)>>,
    /// Continuous `UntilEndOfTurn` effects suspended from expiring while a keeper permanent remains tapped (Unfinity: Grand Marshal Macie).
    pub(crate) suspended_turn_effects: Vec<(ContinuousEffectId, ObjectId)>,
    /// Words already spelled this game via permanent-initial spelling effects (Unfinity: Goblin Cruciverbalist).
    pub(crate) spelled_words_this_game: BTreeSet<String>,
    /// Most recent hand<->battlefield/stack exchange `(exchanged_object_id, new_self_id)` for retargeting (Playtest: Red Herring).
    pub(crate) last_exchanged_object_pair: Option<(ObjectId, ObjectId)>,
    /// Opt-in Tabletop Honor System physical/environmental state (strictly isolated to non-base-format cards).
    pub tabletop: TabletopState,
    pub(crate) indestructible_counters: BTreeMap<ObjectId, RulesInteger>,
    indestructible_grants: BTreeMap<ObjectId, ContinuousEffectId>,
    keyword_counter_grants: BTreeMap<(ObjectId, crate::effects::CounterKind), ContinuousEffectId>,
    pub(crate) page_counters: BTreeMap<ObjectId, RulesInteger>,
    pub(crate) quest_counters: BTreeMap<ObjectId, RulesInteger>,
    pub(crate) verse_counters: BTreeMap<ObjectId, RulesInteger>,
    pub(crate) suspect_counters: BTreeMap<ObjectId, spellwake_contracts::RulesInteger>,
    pub(crate) charge: BTreeMap<ObjectId, spellwake_contracts::RulesInteger>,
    pub(crate) storage: BTreeMap<ObjectId, spellwake_contracts::RulesInteger>,
    pub(crate) defense: BTreeMap<ObjectId, spellwake_contracts::RulesInteger>,
    pub(crate) battle_protectors: BTreeMap<ObjectId, SeatId>,
    pub(crate) loyalty: BTreeMap<ObjectId, spellwake_contracts::RulesInteger>,
    pub(crate) loyalty_used: BTreeMap<ObjectId, RulesInteger>,
    pub(crate) loyalty_activators: BTreeSet<SeatId>,
    pub(crate) extra_loyalty_activations: BTreeMap<SeatId, RulesInteger>,
    pub(crate) extra_loyalty_activations_for_object: BTreeMap<ObjectId, RulesInteger>,
    pub(crate) extra_loyalty_used: BTreeMap<(ObjectId, SeatId), RulesInteger>,
    pub(crate) emblems: BTreeMap<crate::emblem::EmblemId, crate::emblem::Emblem>,
    /// Seats that permanently have no maximum hand size (e.g. Praetor's Counsel), with creation
    /// timestamp for CR 402.2 / CR 613.11 ordering against later finite max-hand-size effects.
    pub(crate) no_max_hand_size_players: BTreeMap<SeatId, CharacteristicTimestamp>,
    /// Active temporary-rule seats with no maximum hand size and their creation timestamp
    /// (projected into `CharacteristicWorld`).
    pub(crate) temp_no_max_hand_size_players: BTreeMap<SeatId, CharacteristicTimestamp>,
    /// Active temporary-rule maximum hand size deltas per seat (projected into `CharacteristicWorld`).
    pub(crate) temp_max_hand_size_deltas: BTreeMap<SeatId, i32>,
    next_emblem: u64,
    pub(crate) time_counters: BTreeMap<ObjectId, spellwake_contracts::RulesInteger>,
    pub(crate) fade: BTreeMap<ObjectId, spellwake_contracts::RulesInteger>,
    pub(crate) age: BTreeMap<ObjectId, spellwake_contracts::RulesInteger>,
    pub(crate) renowned: BTreeSet<ObjectId>,
    /// Current Class level for Class enchantments on the battlefield (absent defaults to level 1, CR 716).
    pub(crate) class_levels: BTreeMap<ObjectId, u8>,
    /// Cases on the battlefield that have been solved (CR 719).
    pub(crate) solved_cases: BTreeSet<ObjectId>,
    /// Battlefield permanents currently in the prepared state.
    pub(crate) prepared: BTreeSet<ObjectId>,
    /// Battlefield permanents currently in the harnessed state (CR 701.64).
    pub(crate) harnessed: BTreeSet<ObjectId>,
    /// Battlefield permanents whose Motivate cost has been paid (`Lazier Goblin`).
    pub(crate) motivated: BTreeSet<ObjectId>,
    /// Physical cards that have perpetually lost Alchemy `Double team`.
    pub(crate) double_team_lost: BTreeSet<CardId>,
    /// Object-scoped persistent Alchemy intensity for physical cards (persists across zone changes).
    pub(crate) card_intensity: BTreeMap<CardId, u32>,
    /// Alchemy intensity for token objects while on the battlefield.
    pub(crate) token_intensity: BTreeMap<ObjectId, u32>,
    /// Permanent sources whose ransom has been paid (`UntilSourceLeavesOrRansomPaid`).
    pub(crate) ransom_paid_sources: BTreeSet<ObjectId>,
    pub(crate) end_step_casts: BTreeMap<ObjectId, crate::program::EndStepCast>,
    /// Cast provenance and mana-spent summary carried from spell resolution onto the battlefield permanent (CR 400.7a).
    pub(crate) cast_summaries: BTreeMap<ObjectId, crate::mana::CastManaSummary>,
    /// Turn-face-up-before-events replacements attached to face-down spells currently on the stack
    /// (transferred onto the permanent when the spell resolves onto the battlefield).
    pub(crate) pending_turn_face_up_before_events:
        BTreeMap<crate::stack_window::StackEntryId, crate::face_down::TurnFaceUpBeforeEvents>,
    /// Turn-face-up-before-events replacements active on face-down permanents on the battlefield.
    pub(crate) turn_face_up_before_events:
        BTreeMap<ObjectId, crate::face_down::TurnFaceUpBeforeEvents>,
    /// Number of times modes were chosen when casting each modal stack spell (CR 700.2).
    pub(crate) spell_chosen_mode_counts: BTreeMap<ObjectId, usize>,
    /// Ring temptation level (0..=4) per player (CR 701.52).
    pub(crate) ring_level: BTreeMap<SeatId, u8>,
    /// Current Ring-bearer creature per player (CR 701.52).
    pub(crate) ring_bearer: BTreeMap<SeatId, ObjectId>,
    /// Game-wide initiative designation (CR 725).
    pub(crate) initiative: Option<SeatId>,
    /// Per-player dungeon venture progress (CR 309).
    pub(crate) dungeons: BTreeMap<SeatId, DungeonProgress>,
    /// Unlocked doors for Room enchantments on the battlefield (CR 709.5).
    pub(crate) unlocked_doors: BTreeMap<ObjectId, RoomDoors>,
    /// Battlefield permanents exerted this turn (CR 701.39).
    pub(crate) exerted_objects_this_turn: BTreeSet<ObjectId>,
    /// Battlefield permanents that are currently monstrous (CR 701.31).
    pub(crate) monstrous: BTreeSet<ObjectId>,
    /// The chosen X value when each permanent became monstrous (for "When ~ becomes monstrous, ... X ...").
    pub(crate) monstrous_x: BTreeMap<ObjectId, RulesInteger>,
    /// Battlefield permanents whose tribute was paid on entry (CR 702.104).
    pub(crate) tribute_paid: BTreeSet<ObjectId>,
    pub(crate) evoked: BTreeSet<ObjectId>,
    pub(crate) kicked: BTreeSet<ObjectId>,
    /// Per-index kicker payment counts carried from stack spells onto entering permanents.
    pub(crate) kicker_counts: BTreeMap<ObjectId, BTreeMap<usize, RulesInteger>>,
    pub(crate) bestowed_spells: BTreeSet<ObjectId>,
    pub(crate) bestowed_auras: BTreeMap<ObjectId, ContinuousEffectId>,
    /// Tracks the battlefield permanent most recently put onto the battlefield by an Aura's ability
    /// (for CR 303.4 "enchant creature put onto the battlefield with this Aura").
    pub(crate) source_returned_permanent: BTreeMap<ObjectId, ObjectId>,
    reconfigure_effects: BTreeMap<ObjectId, ContinuousEffectId>,
    next_effect: u64,
    next_timestamp: u64,
    object_timestamps: BTreeMap<ObjectId, CharacteristicTimestamp>,
    resolved: BTreeMap<ContinuousEffectId, ResolvedContinuousEffect>,
    pub(crate) temporary_statics: BTreeMap<u64, TemporaryBattlefieldStatic>,
    next_temp_static: u64,
    counters: BTreeMap<ObjectId, PowerToughnessCounters>,
    next_world_tenure: u64,
    world_tenures: BTreeMap<ObjectId, WorldTenure>,
    /// Mirror of object-scoped integer `StateTrack` entries for pure world evaluation
    /// (e.g. as-enters sacrificed count or convoked count read by static CDAs).
    pub(crate) object_state_track_ints: BTreeMap<(ObjectId, String), RulesInteger>,
    /// Objects put onto the battlefield by a source object's ability during the current turn
    /// (`Ordinary Pony`: `NOT_PUT_ONTO_BATTLEFIELD_WITH_SOURCE_THIS_TURN`).
    pub(crate) put_onto_battlefield_by_source_this_turn: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
    /// Combined/augmented permanents (`Grusilda, Monster Masher`: `IS_COMBINED`).
    pub(crate) combined_permanents: BTreeSet<ObjectId>,
    /// Side assignment (false = left, true = right) per `(source_id, creature_id)` (`Problematic Volcano`).
    pub(crate) volcano_side_by_source: BTreeMap<(ObjectId, ObjectId), bool>,
    /// Artist chosen for a source object (`Graphic Violence`, `Mana Flair`, etc.).
    pub(crate) entry_chosen_artists: BTreeMap<ObjectId, String>,
    /// Art tag/object chosen for a source object (`Ignacio of Myra's Marvels`).
    pub(crate) entry_chosen_art_tags: BTreeMap<ObjectId, String>,
    /// Watermark chosen for a source object.
    pub(crate) entry_chosen_watermarks: BTreeMap<ObjectId, String>,
    /// Border chosen for a source object.
    pub(crate) entry_chosen_borders: BTreeMap<ObjectId, crate::program::CardBorderFilter>,
    /// Rarity chosen for a source object.
    pub(crate) entry_chosen_rarities: BTreeMap<ObjectId, crate::program::CardRarity>,
    /// Tabletop Honor System: colors of clothing worn by each seat (`Prismatic Wardrobe`).
    pub(crate) tabletop_player_clothing_colors: BTreeMap<SeatId, crate::program::ColorMask>,
    /// Tabletop Honor System: count of worn clothing items per `(seat, category_lowercase)` (`Ladies' Knight`).
    pub(crate) tabletop_player_attire_counts: BTreeMap<(SeatId, String), u8>,
    /// Tabletop Honor System: permanents physically touched by a thrown card (`Knife and Death`).
    pub(crate) tabletop_thrown_card_touched: BTreeSet<ObjectId>,
    /// Tabletop Honor System: permanents completely covered by dropped cards (`Landfill`).
    pub(crate) tabletop_dropped_card_covered: BTreeSet<ObjectId>,
    /// Tabletop Honor System: optional seat acting as a person outside the game (`PersonOutsideTheGame`).
    pub(crate) tabletop_external_chooser_seat: Option<SeatId>,
    /// Tabletop Honor System: seats participating in visible/audible Un-games (`UnGamePlayer`).
    pub(crate) tabletop_un_game_seats: BTreeSet<SeatId>,
    /// Boxed extended choice/positioning/buddy-list/tabletop state.
    pub(crate) ext: Box<ExtendedCharacteristicState>,
}
impl CharacteristicState {
    /// CR 801.2c: Returns whether `target_seat` is within `source_seat`'s range of influence,
    /// measuring circular distance against the turn-start seating order while requiring both
    /// seats to still be live participants.
    #[must_use]
    pub(crate) fn seats_within_roi(
        &self,
        live_participants: &[SeatId],
        source_seat: SeatId,
        target_seat: SeatId,
    ) -> bool {
        if !live_participants.contains(&source_seat) || !live_participants.contains(&target_seat) {
            return false;
        }
        let seats = if self.roi_turn_start_seats.is_empty() {
            live_participants
        } else {
            &self.roi_turn_start_seats
        };
        crate::variants::seats_within_range_of_influence(
            seats,
            self.range_of_influence,
            source_seat,
            target_seat,
        )
    }
    /// CR 801.2d: An object is within `controller`'s range of influence if its controller
    /// (or owner if it has no controller) is within range of influence, OR if it is a Battle
    /// whose protector is within range of influence.
    #[must_use]
    pub(crate) fn object_within_roi(
        &self,
        live_participants: &[SeatId],
        controller: SeatId,
        object_id: ObjectId,
        object_controller: Option<SeatId>,
        object_owner: SeatId,
    ) -> bool {
        if self.range_of_influence.is_none() {
            return true;
        }
        let primary_seat = object_controller.unwrap_or(object_owner);
        if self.seats_within_roi(live_participants, controller, primary_seat) {
            return true;
        }
        self.battle_protectors
            .get(&object_id)
            .is_some_and(|&protector| {
                self.seats_within_roi(live_participants, controller, protector)
            })
    }
    /// CR 801.11 / CR 801.2d: Whether a turn-damage record is visible within `viewer`'s range
    /// of influence, checking both the damage source and the damaged player/permanent using
    /// event-time recipient attribution so departed permanents never fail open.
    #[must_use]
    pub(crate) fn turn_damage_record_within_roi(
        &self,
        live_participants: &[SeatId],
        viewer: SeatId,
        rec: &TurnDamageRecord,
        objects: Option<&BTreeMap<ObjectId, ObjectCharacteristics>>,
    ) -> bool {
        if self.range_of_influence.is_none() {
            return true;
        }
        let src_ctrl = rec.source_controller.or_else(|| {
            objects
                .and_then(|m| m.get(&rec.source))
                .and_then(|o| o.controller)
        });
        let src_owner = rec
            .source_owner
            .or(src_ctrl)
            .or_else(|| objects.and_then(|m| m.get(&rec.source)).map(|o| o.owner));
        let src_primary_ok = src_ctrl
            .or(src_owner)
            .is_some_and(|seat| self.seats_within_roi(live_participants, viewer, seat));
        let src_protector_ok = rec
            .source_protector
            .is_some_and(|prot| self.seats_within_roi(live_participants, viewer, prot));
        if !src_primary_ok && !src_protector_ok {
            return false;
        }
        if let Some(tp) = rec.target_player {
            if !self.seats_within_roi(live_participants, viewer, tp) {
                return false;
            }
        } else if let Some(to) = rec.target_object {
            let live = objects.and_then(|m| m.get(&to));
            let obj_ctrl = rec
                .target_object_controller
                .or_else(|| live.and_then(|o| o.controller));
            let obj_owner = rec
                .target_object_owner
                .or(obj_ctrl)
                .or_else(|| live.map(|o| o.owner));
            let primary_ok = obj_ctrl
                .or(obj_owner)
                .is_some_and(|seat| self.seats_within_roi(live_participants, viewer, seat));
            let protector_ok = rec
                .target_object_protector
                .is_some_and(|prot| self.seats_within_roi(live_participants, viewer, prot));
            if !primary_ok && !protector_ok {
                return false;
            }
        }
        true
    }
    /// Returns whether `other` is an opponent of `seat` under the active game's team
    /// assignments and range-of-influence rules (CR 102.2, CR 102.3, CR 801, CR 805.2).
    #[must_use]
    pub(crate) fn is_opponent_of(
        &self,
        participants: &[SeatId],
        seat: SeatId,
        other: SeatId,
    ) -> bool {
        other != seat
            && !crate::variants::are_teammates(&self.seat_teams, seat, other)
            && self.seats_within_roi(participants, seat, other)
    }
    /// Returns whether `seat` is an active player on the current turn (CR 805.4: in shared-team
    /// variants, every teammate on the active team is an active player during their shared turn).
    #[must_use]
    pub(crate) fn is_active_seat(&self, active_player: SeatId, seat: SeatId) -> bool {
        seat == active_player
            || (self.uses_shared_team_turns
                && !self.seat_teams.is_empty()
                && crate::variants::are_teammates(&self.seat_teams, active_player, seat))
    }
}

impl Default for CharacteristicState {
    fn default() -> Self {
        Self {
            commander_cards: BTreeSet::new(),
            entry_copies: BTreeMap::new(),
            until_eot_entry_copies: BTreeSet::new(),
            until_turned_face_down_entry_copies: BTreeSet::new(),
            mutated_copies: BTreeMap::new(),
            mutated_entry_faces: BTreeMap::new(),
            commander_chosen_colors: BTreeMap::new(),
            seat_teams: BTreeMap::new(),
            range_of_influence: None,
            roi_turn_start_seats: Vec::new(),
            uses_shared_team_turns: false,
            exhausted: BTreeSet::new(),
            power_up_activations: BTreeMap::new(),
            attachments: BTreeMap::new(),
            paired_creatures: BTreeMap::new(),
            saddled: BTreeSet::new(),
            foretold: BTreeMap::new(),
            foretold_granted_discount: BTreeMap::new(),
            suspend_haste: BTreeMap::new(),
            upkeep_cuts: None,
            speed: BTreeMap::new(),
            city_blessing: BTreeSet::new(),
            no_max_hand_size_players: BTreeMap::new(),
            temp_no_max_hand_size_players: BTreeMap::new(),
            temp_max_hand_size_deltas: BTreeMap::new(),
            player_color_protection: BTreeMap::new(),
            experience: BTreeMap::new(),
            player_counters: BTreeMap::new(),
            monarch: None,
            challenge_deck_seat: None,
            player_named_choices: BTreeMap::new(),
            lore: BTreeMap::new(),
            life_lost_this_turn: BTreeMap::new(),
            life_gained_this_turn: BTreeMap::new(),
            spells_cast_this_turn: BTreeMap::new(),
            spells_cast_with_mana_trait_this_turn: BTreeMap::new(),
            foretold_this_turn: BTreeMap::new(),
            attacked_this_turn_players: BTreeSet::new(),
            creatures_entered_this_turn: BTreeMap::new(),
            permanents_left_battlefield_this_turn: BTreeMap::new(),
            cards_discarded_this_turn: BTreeMap::new(),
            cards_cycled_this_turn: BTreeMap::new(),
            permanents_sacrificed_this_turn: BTreeMap::new(),
            cards_drawn_this_turn_counts: BTreeMap::new(),
            cards_drawn_in_draw_step_counts: BTreeMap::new(),
            objects_drawn_this_turn: BTreeSet::new(),
            descended_this_turn: BTreeSet::new(),
            committed_crime_this_turn: BTreeSet::new(),
            crimes_committed_this_turn: BTreeMap::new(),
            elemental_bends_this_turn: BTreeMap::new(),
            entered_types_this_turn: BTreeMap::new(),
            permanents_entered_this_turn: BTreeMap::new(),
            nontoken_permanents_entered_this_turn: BTreeSet::new(),
            cast_spell_types_this_turn: BTreeMap::new(),
            noncreature_spells_cast_this_turn: BTreeMap::new(),
            spells_cast_from_hand_this_turn: BTreeMap::new(),
            lands_played_this_turn: BTreeMap::new(),
            cards_left_graveyard_this_turn: BTreeMap::new(),
            nonland_permanents_left_battlefield_this_turn: BTreeMap::new(),
            any_spell_warped_this_turn: false,
            creatures_died_this_turn_count: 0,
            controlled_creatures_died_this_turn: BTreeMap::new(),
            tokens_created_this_turn: BTreeMap::new(),
            attacking_creatures_this_turn: BTreeMap::new(),
            attacked_objects_this_turn: BTreeSet::new(),
            attacked_battle_this_turn: BTreeSet::new(),
            attacked_records_this_turn: BTreeMap::new(),
            blocked_objects_this_turn: BTreeSet::new(),
            entered_objects_this_turn: BTreeSet::new(),
            combat_phases_this_turn: 0,
            cards_entered_graveyard_this_turn: BTreeMap::new(),
            counters_placed_on_creatures_this_turn: BTreeMap::new(),
            lands_entered_this_turn: BTreeMap::new(),
            dice_rolled_this_turn: BTreeMap::new(),
            coin_flips_this_turn: BTreeMap::new(),
            linked_exile_actors: BTreeMap::new(),
            other_spells_mv_this_turn: BTreeMap::new(),
            entered_from_graveyard: BTreeSet::new(),
            paid_alternative_objects: BTreeSet::new(),
            impending_paid: BTreeSet::new(),
            emerge_sacrificed_pt: BTreeMap::new(),
            escape_exiled_creature_keywords: BTreeMap::new(),
            died_this_turn: BTreeSet::new(),
            put_into_gy_this_turn: BTreeSet::new(),
            put_into_gy_from_library_this_turn: BTreeSet::new(),
            named_cards: BTreeMap::new(),
            eot_chosen_artists: BTreeMap::new(),
            eot_artist_overrides: BTreeMap::new(),
            permanent_artist_overrides: BTreeMap::new(),
            named_card_copy_overrides: BTreeMap::new(),
            eot_named_card_copy_overrides: BTreeMap::new(),
            eot_expansion_symbol_overrides: BTreeMap::new(),
            permanent_expansion_symbol_overrides: BTreeMap::new(),
            eot_log_groups: Vec::new(),
            floating_tap_symbols: BTreeMap::new(),
            stolen_phases: Vec::new(),
            hosted_at_realm: BTreeMap::new(),
            four_faced_stage: BTreeMap::new(),
            wearing_glasses_seats: BTreeSet::new(),
            wearing_denim_seats: BTreeSet::new(),
            bounty_reward_level: 1,
            bounty_claimed_this_turn: false,
            attacked_alone_this_turn: BTreeMap::new(),
            turn_start_most_life_seats: BTreeSet::new(),
            turn_start_most_hand_seats: BTreeSet::new(),
            turn_start_left_opponent: BTreeMap::new(),
            turn_start_right_opponent: BTreeMap::new(),
            blurry_cast_glasses_seats: BTreeMap::new(),
            aggressive_only_next_combat: false,
            current_combat_aggressive_only: false,
            second_named_cards: BTreeMap::new(),
            hidden_agenda_names: BTreeMap::new(),
            hidden_agenda_second_names: BTreeMap::new(),
            draft_notes: Box::default(),
            last_physical_flip_turned_over: BTreeMap::new(),
            last_physical_flip_touched: BTreeMap::new(),
            nonlegendary_creature_card_names: spellwake_contracts::names::ObjectNames::nameless(),
            activated_sources_this_turn: BTreeMap::new(),
            ability_resolutions_by_source_this_turn: BTreeMap::new(),
            activated_resolutions_this_turn: BTreeMap::new(),
            ability_resolutions_by_trigger_this_turn: BTreeMap::new(),
            players_dealt_damage_this_turn: BTreeSet::new(),
            players_dealt_combat_damage_this_turn: BTreeSet::new(),
            players_dealt_combat_damage_since_last_turn: BTreeSet::new(),
            players_dealt_combat_damage_by_name_this_game: BTreeSet::new(),
            max_damage_dealt_by_single_source_this_turn: 0.into(),
            players_entered_face_down_this_turn: BTreeSet::new(),
            players_turned_face_up_this_turn: BTreeSet::new(),
            commander_casts_by_seat: BTreeMap::new(),
            cast_spells_this_turn: BTreeMap::new(),
            next_cast_seq_this_turn: 0,
            activated_graveyard_ability_this_turn: BTreeSet::new(),
            life_lost_last_turn: BTreeMap::new(),
            spells_cast_last_turn: BTreeMap::new(),
            cards_drawn_last_turn: BTreeMap::new(),
            spells_cast_since_last_turn_ended: BTreeMap::new(),
            planeswalked_to_this_turn: BTreeSet::new(),
            cards_exiled_this_turn: 0,
            cards_put_into_graveyard_this_turn: Vec::new(),
            cards_left_graveyard_records_this_turn: Vec::new(),
            sacrificed_this_turn: BTreeMap::new(),
            track_damage_dealt_by: false,
            damage_dealt_this_turn_by: BTreeMap::new(),
            damage_dealt_to_opponents_this_turn: BTreeMap::new(),
            objects_that_dealt_damage_this_turn: BTreeSet::new(),
            turn_damage_records: Vec::new(),
            turn_ability_die_totals: BTreeMap::new(),
            starting_library_sizes: BTreeMap::new(),
            minimum_deck_size: 60,
            match_games_lost: BTreeMap::new(),
            way_behind_this_turn: BTreeSet::new(),
            players_afraid_of_this_turn: BTreeSet::new(),
            damage_dealt_to_players_this_turn: BTreeMap::new(),
            players_damaged_by_source: BTreeMap::new(),
            combat_players_damaged_by_source: BTreeMap::new(),
            combat_damage_dealt_to_player_this_turn: BTreeSet::new(),
            excess_damage_received_this_turn: BTreeMap::new(),
            excess_damage_received_by_controller_this_turn: BTreeMap::new(),
            players_attacked_this_step: BTreeSet::new(),
            current_combat_owner: None,
            current_combat_attacked_player_by_object: BTreeMap::new(),
            last_combat_attacked_player_by_controller: BTreeMap::new(),
            attacked_objects_last_turn: BTreeSet::new(),
            attacked_during_controllers_last_turn: BTreeMap::new(),
            goaded_objects: BTreeSet::new(),
            was_blocked_this_turn: BTreeSet::new(),
            turned_face_up_this_turn: BTreeSet::new(),
            started_turn_untapped: BTreeSet::new(),
            enlisted_this_turn: BTreeSet::new(),
            forced_attackers_this_turn: BTreeSet::new(),
            could_attack_this_turn: BTreeSet::new(),
            fought_this_turn: BTreeSet::new(),
            milled_this_turn: BTreeSet::new(),
            surveilled_this_turn: BTreeSet::new(),
            counters_put_on_objects_this_turn: BTreeSet::new(),
            crewed_by_this_turn: BTreeMap::new(),
            saddled_by_this_turn: BTreeMap::new(),
            tapped_land_for_mana_this_turn: BTreeSet::new(),
            last_mana_produced_by_source: BTreeMap::new(),
            controlled_continuously_since_turn_start: BTreeSet::new(),
            came_under_control_this_turn: BTreeSet::new(),
            activated_this_turn: BTreeSet::new(),
            dealt_combat_damage_this_turn: BTreeSet::new(),
            dealt_damage_by_source_this_game: BTreeMap::new(),
            creatures_left_bf_this_turn: BTreeMap::new(),
            opponents_creatures_exiled_this_turn: BTreeMap::new(),
            spell_mana_spent_this_turn: BTreeMap::new(),
            energy_paid_or_lost_this_turn: BTreeMap::new(),
            damage_dealt_to_player_this_turn: BTreeMap::new(),
            noncombat_damage_dealt_to_opponents_this_turn: BTreeMap::new(),
            destroyed_by_controller_this_turn: BTreeMap::new(),
            returned_to_hand_from_bf_this_turn: BTreeMap::new(),
            entered_under_control_last_turn: BTreeMap::new(),
            cast_spell_or_put_permanent_last_turn: BTreeSet::new(),
            cast_spell_or_nontoken_permanent_own_last_turn: BTreeSet::new(),
            cast_spell_or_permanent_own_last_turn: BTreeSet::new(),
            most_recent_spell_colors: BTreeSet::new(),
            last_cast_spell_colors: crate::program::ColorMask::EMPTY,
            attacked_player_this_turn: BTreeSet::new(),
            attacked_planeswalker_controller_this_turn: BTreeSet::new(),
            attacked_player_last_turn: BTreeSet::new(),
            attacked_player_during_own_last_turn: BTreeMap::new(),
            dealt_noncombat_damage_last_turn: BTreeSet::new(),
            empty_hand_at_turn_start: BTreeSet::new(),
            spells_cast_this_game: 0,
            spells_cast_by_player_this_game: BTreeMap::new(),
            extra_turns_begun_this_game: BTreeMap::new(),
            modal_choices_this_turn: BTreeMap::new(),
            searched_library_this_turn: BTreeSet::new(),
            scried_or_surveilled_this_turn: BTreeSet::new(),
            surveilled_players_this_turn: BTreeSet::new(),
            attractions_visited_this_turn: BTreeMap::new(),
            played_from_exile_this_turn: BTreeSet::new(),
            tokens_created_records_this_turn: BTreeMap::new(),
            spells_countered_by_opponent_records_this_turn: BTreeMap::new(),
            monarch_at_turn_start: None,
            enduring_story_players: BTreeSet::new(),
            haunting_target: BTreeMap::new(),
            stuck_together_groups: BTreeMap::new(),
            secondary_attachments: BTreeMap::new(),
            stoned_players: BTreeSet::new(),
            times_tapped_this_turn: BTreeMap::new(),
            times_counters_put_on_object_this_turn: BTreeMap::new(),
            counters_put_by_kind_this_turn: BTreeMap::new(),
            counters_put_by_controller_this_turn: BTreeMap::new(),
            counters_removed_by_controller_this_turn: BTreeMap::new(),
            regenerated_this_turn: BTreeMap::new(),
            times_attacked_this_turn: BTreeMap::new(),
            dealt_damage_by_source_this_turn: BTreeMap::new(),
            current_turn_number: 1,
            turns_started_by_seat: BTreeMap::new(),
            unspent_mana_by_seat: BTreeMap::new(),
            last_additional_cost_paid_count: 0,
            last_vote_counts_by_player: BTreeMap::new(),
            last_coin_flip_results: Vec::new(),
            entered_from_zone: BTreeMap::new(),
            played_from_zone: BTreeMap::new(),
            cast_by_controller_objects: BTreeSet::new(),
            cast_from_hand_objects: BTreeSet::new(),
            entered_from_graveyard_objects: BTreeSet::new(),
            entered_from_exile_objects: BTreeSet::new(),
            cycled_or_discarded_objects_this_turn: BTreeSet::new(),
            declared_attackers_this_turn: BTreeSet::new(),
            attacked_or_blocked_since_last_upkeep: BTreeSet::new(),
            greatest_damage_dealt_to_creature_this_turn: 0,
            permanent_entered_face_down_this_turn: BTreeSet::new(),
            exhaust_activated_this_turn: BTreeSet::new(),
            ventures_this_turn: BTreeMap::new(),
            ability_added_mana_this_turn: BTreeSet::new(),
            spell_names_cast_this_game: BTreeMap::new(),
            spells_countered_by_opponent_this_turn: BTreeMap::new(),
            permanents_destroyed_by_opponent_this_turn: BTreeMap::new(),
            creatures_left_graveyard_this_turn: BTreeSet::new(),
            token_creations_this_turn: BTreeMap::new(),
            activated_abilities_this_turn: BTreeMap::new(),
            steps_begun_this_turn: BTreeMap::new(),
            entry_chosen_numbers: BTreeMap::new(),
            entry_sacrificed_counts: BTreeMap::new(),
            entry_chosen_permanents: BTreeMap::new(),
            phased_out_by_source: BTreeMap::new(),
            entry_chosen_permanent_snapshots: BTreeMap::new(),
            entry_planeswalker_types: BTreeMap::new(),
            entry_land_types: BTreeMap::new(),
            dealt_combat_damage_objects_this_turn: BTreeSet::new(),
            devoured_counts: BTreeMap::new(),
            players_who_lost_game: BTreeSet::new(),
            permanents_controlled_at_loss: BTreeMap::new(),
            attacked_by_objects_this_turn: BTreeMap::new(),
            blocked_by_this_turn: BTreeMap::new(),
            last_removed_blocker_assignments: BTreeMap::new(),
            counter_put_not_removed_by_source: BTreeMap::new(),
            pending_turn_face_up_before_events: BTreeMap::new(),
            turn_face_up_before_events: BTreeMap::new(),
            guess_or_pile_entries_this_turn: BTreeSet::new(),
            noted_counters_by_exiled_card: BTreeMap::new(),
            last_departed_counters: BTreeMap::new(),
            turn_block_records: Vec::new(),
            spells_cast_names_this_game: BTreeMap::new(),
            put_into_gy_this_combat: BTreeSet::new(),
            combat_damage_dealt_to_players_this_combat: BTreeMap::new(),
            damage_dealt_to_players_this_combat: BTreeMap::new(),
            paradigm_resolved_names: BTreeSet::new(),
            active_player_seat: None,
            starting_player_seat: None,
            players_dealt_noncombat_damage_this_turn: BTreeSet::new(),
            object_damage_taken_this_turn: BTreeMap::new(),
            creature_damage_pairs: None,
            vow_counters: BTreeMap::new(),
            vow_protected_players: BTreeMap::new(),
            corpse_counters: BTreeMap::new(),
            blessing_counters: BTreeMap::new(),
            despair_counters: BTreeMap::new(),
            hatchling_counters: BTreeMap::new(),
            named_counters: BTreeMap::new(),
            imprinted_cards: BTreeMap::new(),
            ability_donors_in_exile: BTreeMap::new(),
            linked_exiles: BTreeMap::new(),
            exiled_by_source_names: BTreeMap::new(),
            linked_exile_return_to_hand: BTreeSet::new(),
            linked_exile_no_auto_return: BTreeSet::new(),
            linked_put_onto_battlefield: BTreeMap::new(),
            granted_suspend: BTreeSet::new(),
            chosen_entry_players: BTreeMap::new(),
            entry_color_choices: BTreeMap::new(),
            entry_color_masks: BTreeMap::new(),
            flash_sac_cleanup_spells: BTreeSet::new(),
            last_known_battlefield_pt: BTreeMap::new(),
            entry_option_choices: BTreeMap::new(),
            entry_chosen_card_types: BTreeMap::new(),
            entry_player_option_choices: BTreeMap::new(),
            entry_player_choices: BTreeMap::new(),
            active_ongoing_schemes: None,
            name_stickers: BTreeMap::new(),
            ability_stickers: BTreeMap::new(),
            pt_stickers: BTreeMap::new(),
            used_ability_sticker_rows: BTreeMap::new(),
            used_pt_sticker_rows: BTreeMap::new(),
            stored_die_results: BTreeMap::new(),
            entry_chosen_texts: BTreeMap::new(),
            cards_revealed_this_turn: BTreeMap::new(),
            tapped_permanent_this_turn: BTreeSet::new(),
            tapped_nonland_this_turn: BTreeSet::new(),
            permanent_fold_counts: BTreeMap::new(),
            bingo_marked_mana_values: BTreeMap::new(),
            chosen_digits: BTreeMap::new(),
            suspended_turn_effects: Vec::new(),
            spelled_words_this_game: BTreeSet::new(),
            last_exchanged_object_pair: None,
            tabletop: TabletopState::default(),
            ransom_paid_sources: BTreeSet::new(),
            indestructible_counters: BTreeMap::new(),
            indestructible_grants: BTreeMap::new(),
            keyword_counter_grants: BTreeMap::new(),
            page_counters: BTreeMap::new(),
            quest_counters: BTreeMap::new(),
            verse_counters: BTreeMap::new(),
            suspect_counters: BTreeMap::new(),
            charge: BTreeMap::new(),
            storage: BTreeMap::new(),
            defense: BTreeMap::new(),
            battle_protectors: BTreeMap::new(),
            loyalty: BTreeMap::new(),
            loyalty_used: BTreeMap::new(),
            loyalty_activators: BTreeSet::new(),
            extra_loyalty_activations: BTreeMap::new(),
            extra_loyalty_activations_for_object: BTreeMap::new(),
            extra_loyalty_used: BTreeMap::new(),
            emblems: BTreeMap::new(),
            next_emblem: 1,
            age: BTreeMap::new(),
            time_counters: BTreeMap::new(),
            fade: BTreeMap::new(),
            renowned: BTreeSet::new(),
            class_levels: BTreeMap::new(),
            solved_cases: BTreeSet::new(),
            prepared: BTreeSet::new(),
            harnessed: BTreeSet::new(),
            motivated: BTreeSet::new(),
            double_team_lost: BTreeSet::new(),
            card_intensity: BTreeMap::new(),
            token_intensity: BTreeMap::new(),
            end_step_casts: BTreeMap::new(),
            cast_summaries: BTreeMap::new(),
            spell_chosen_mode_counts: BTreeMap::new(),
            ring_level: BTreeMap::new(),
            ring_bearer: BTreeMap::new(),
            initiative: None,
            dungeons: BTreeMap::new(),
            unlocked_doors: BTreeMap::new(),
            exerted_objects_this_turn: BTreeSet::new(),
            monstrous: BTreeSet::new(),
            monstrous_x: BTreeMap::new(),
            tribute_paid: BTreeSet::new(),
            evoked: BTreeSet::new(),
            kicked: BTreeSet::new(),
            kicker_counts: BTreeMap::new(),
            bestowed_spells: BTreeSet::new(),
            bestowed_auras: BTreeMap::new(),
            source_returned_permanent: BTreeMap::new(),
            reconfigure_effects: BTreeMap::new(),
            next_effect: 1,
            next_timestamp: 1,
            object_timestamps: BTreeMap::new(),
            resolved: BTreeMap::new(),
            temporary_statics: BTreeMap::new(),
            next_temp_static: 1,
            counters: BTreeMap::new(),
            next_world_tenure: 1,
            world_tenures: BTreeMap::new(),
            object_state_track_ints: BTreeMap::new(),
            put_onto_battlefield_by_source_this_turn: BTreeMap::new(),
            combined_permanents: BTreeSet::new(),
            volcano_side_by_source: BTreeMap::new(),
            entry_chosen_artists: BTreeMap::new(),
            entry_chosen_art_tags: BTreeMap::new(),
            entry_chosen_watermarks: BTreeMap::new(),
            entry_chosen_borders: BTreeMap::new(),
            entry_chosen_rarities: BTreeMap::new(),
            tabletop_player_clothing_colors: BTreeMap::new(),
            tabletop_player_attire_counts: BTreeMap::new(),
            tabletop_thrown_card_touched: BTreeSet::new(),
            tabletop_dropped_card_covered: BTreeSet::new(),
            tabletop_external_chooser_seat: None,
            tabletop_un_game_seats: BTreeSet::new(),
            ext: Box::new(ExtendedCharacteristicState::default()),
        }
    }
}
#[allow(dead_code)]
impl CharacteristicState {
    pub(crate) fn resolved_effect(
        &self,
        id: ContinuousEffectId,
    ) -> Option<&ResolvedContinuousEffect> {
        self.resolved.get(&id)
    }

    pub(crate) fn object_state_track_int(&self, object: ObjectId, name: &str) -> RulesInteger {
        self.object_state_track_ints
            .get(&(object, name.to_owned()))
            .cloned()
            .unwrap_or_else(|| 0.into())
    }

    /// Record that `a` and `b` are stuck together forming a single creature (e.g. `S.N.O.T.`).
    pub(crate) fn stick_objects_together(&mut self, a: ObjectId, b: ObjectId) {
        let mut group: Vec<ObjectId> = Vec::new();
        if let Some(existing) = self.stuck_together_groups.get(&a) {
            group.extend(existing.iter().copied());
        } else {
            group.push(a);
        }
        if let Some(existing) = self.stuck_together_groups.get(&b) {
            for &id in existing {
                if !group.contains(&id) {
                    group.push(id);
                }
            }
        } else if !group.contains(&b) {
            group.push(b);
        }
        for &id in &group {
            self.stuck_together_groups.insert(id, group.clone());
        }
    }

    /// Whether `id` is part of the stuck-together group forming `source` (always true for `id == source`).
    #[must_use]
    pub(crate) fn is_stuck_together_with(&self, id: ObjectId, source: ObjectId) -> bool {
        id == source
            || self
                .stuck_together_groups
                .get(&source)
                .is_some_and(|members| members.contains(&id))
    }

    /// All hosts attached to `attachment` (primary + any `EnchantRestriction::Multiple` secondary hosts).
    #[must_use]
    pub(crate) fn all_attached_hosts(
        &self,
        attachment: ObjectId,
    ) -> Vec<crate::targets::TargetRef> {
        let mut hosts = Vec::new();
        if let Some(&primary) = self.attachments.get(&attachment) {
            hosts.push(primary);
        }
        if let Some(extra) = self.secondary_attachments.get(&attachment) {
            for &h in extra {
                if !hosts.contains(&h) {
                    hosts.push(h);
                }
            }
        }
        hosts
    }

    /// Evaluate a [`crate::program::PrintingFilter`] against optional printed & extended metadata,
    /// taking into account source choices and hat stickers.
    #[must_use]
    pub(crate) fn matches_printing_metadata_with_source(
        &self,
        filter: crate::program::PrintingFilter,
        pm: Option<&crate::program::PrintingMetadata>,
        ext: Option<&crate::program::ExtendedPrintingMetadata>,
        candidate_id: Option<ObjectId>,
        source: Option<ObjectId>,
    ) -> Option<bool> {
        use crate::program::{BorderColor, CardBorderFilter, PrintingFilter};
        if let PrintingFilter::HasHat { negated } = filter {
            let art_hat = ext.is_some_and(|e| {
                e.art_tags
                    .iter()
                    .any(|t| t.trim().eq_ignore_ascii_case("hat"))
            });
            let sticker_hat = candidate_id.is_some_and(|id| {
                self.name_stickers.get(&id).is_some_and(|v| {
                    v.iter()
                        .any(|(s, _)| s.to_ascii_lowercase().contains("hat"))
                }) || self
                    .object_state_track_ints
                    .get(&(id, "hat_sticker".to_owned()))
                    .is_some_and(RulesInteger::is_positive)
            });
            let has_hat = art_hat || sticker_hat;
            return Some(if negated { !has_hat } else { has_hat });
        }
        if let Some(static_ok) = crate::program::matches_static_printing_metadata(filter, pm, ext) {
            return Some(static_ok);
        }
        match filter {
            PrintingFilter::ChosenBorder => {
                let chosen = source.and_then(|s| self.entry_chosen_borders.get(&s).copied())?;
                let ok = match chosen {
                    CardBorderFilter::Black => {
                        pm.and_then(|m| m.border_color) == Some(BorderColor::Black)
                    }
                    CardBorderFilter::White => {
                        pm.and_then(|m| m.border_color) == Some(BorderColor::White)
                    }
                    CardBorderFilter::Silver => {
                        pm.and_then(|m| m.border_color) == Some(BorderColor::Silver)
                    }
                    CardBorderFilter::SilverOrAcorn => {
                        pm.and_then(|m| m.border_color) == Some(BorderColor::Silver)
                            || ext.is_some_and(|e| e.is_acorn)
                    }
                };
                Some(ok)
            }
            PrintingFilter::HasChosenWatermark => {
                let chosen = source.and_then(|s| self.entry_chosen_watermarks.get(&s))?;
                Some(
                    pm.and_then(|m| m.watermark.as_deref())
                        .is_some_and(|w| w.trim().eq_ignore_ascii_case(chosen.trim())),
                )
            }
            PrintingFilter::ChosenRarity => {
                let chosen = source.and_then(|s| self.entry_chosen_rarities.get(&s).copied())?;
                Some(ext.and_then(|e| e.rarity) == Some(chosen))
            }
            PrintingFilter::FlavorTextLinesChosenNumber(None) => {
                let chosen = source.and_then(|s| self.entry_chosen_number(s))?;
                Some(ext.is_some_and(|e| u32::from(e.flavor_text_lines) == chosen))
            }
            PrintingFilter::ChosenArtTag => {
                let chosen = source.and_then(|s| self.entry_chosen_art_tags.get(&s))?;
                Some(ext.is_some_and(|e| {
                    e.art_tags
                        .iter()
                        .any(|t| t.trim().eq_ignore_ascii_case(chosen.trim()))
                }))
            }
            PrintingFilter::ArtistChosen(None) => {
                let chosen = source.and_then(|s| self.entry_chosen_artists.get(&s))?;
                Some(
                    pm.and_then(|m| m.artist.as_deref())
                        .is_some_and(|a| a.trim().eq_ignore_ascii_case(chosen.trim())),
                )
            }
            PrintingFilter::CollectorNumberMatchesChosenValue => {
                let cn = pm.and_then(crate::program::PrintingMetadata::collector_number_value)?;
                if let Some(opt) = source.and_then(|s| self.entry_option_choices.get(&s).copied()) {
                    return Some(if opt == 0 {
                        !cn.is_multiple_of(2)
                    } else {
                        cn.is_multiple_of(2)
                    });
                }
                let chosen = source.and_then(|s| self.entry_chosen_number(s))?;
                Some(cn == chosen)
            }
            PrintingFilter::FlavorTextLinesChosenNumber(Some(_))
            | PrintingFilter::ArtistChosen(Some(_))
            | PrintingFilter::HasChosenWordInText { slot: Some(_), .. }
            | PrintingFilter::HasChosenSetExpansionSymbol(Some(_))
            | PrintingFilter::SharesArtistInGroup
            | PrintingFilter::DoesNotShareArtWithControlledPermanent
            | PrintingFilter::MostLinesInTextBox
            | PrintingFilter::LowestCollectorNumber => None,
            PrintingFilter::HasChosenWordInText { slot: None, scope } => {
                let word = source.and_then(|s| self.ext.entry_chosen_text.get(&s))?;
                Some(Self::text_matches_chosen_word(
                    word, scope, None, None, pm, ext,
                ))
            }
            PrintingFilter::HasChosenSetExpansionSymbol(None) => {
                let chosen = source.and_then(|s| self.ext.entry_chosen_text.get(&s))?;
                let cand_set = pm
                    .and_then(|m| m.set_code.as_deref())
                    .or_else(|| ext.and_then(|e| e.set_code.as_deref()));
                Some(cand_set.is_some_and(|s| s.trim().eq_ignore_ascii_case(chosen.trim())))
            }
            PrintingFilter::ChosenCharacterInNameFlavorOrArt => {
                let chosen = source.and_then(|s| self.ext.entry_chosen_text.get(&s))?;
                Some(Self::matches_chosen_character(chosen, None, None, pm, ext))
            }
            PrintingFilter::WithChosenKeywordOrAbilityWord => {
                let chosen = source.and_then(|s| self.ext.entry_chosen_text.get(&s))?;
                Some(Self::matches_chosen_keyword_or_ability_word(
                    chosen, None, None, pm, ext,
                ))
            }
            _ => Some(false),
        }
    }

    /// Case-insensitive word/substring check across selected card text regions.
    #[must_use]
    pub(crate) fn text_matches_chosen_word(
        word: &str,
        scope: crate::program::WordMatchScope,
        candidate: Option<&ObjectCharacteristics>,
        program: Option<&crate::program::Program>,
        pm: Option<&crate::program::PrintingMetadata>,
        ext: Option<&crate::program::ExtendedPrintingMetadata>,
    ) -> bool {
        let needle = word.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return false;
        }
        let contains_word = |haystack: &str| {
            haystack
                .to_ascii_lowercase()
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '\'' && c != '-')
                .any(|tok| tok == needle)
        };
        if scope.contains(crate::program::WordMatchScope::NAME)
            && (candidate
                .is_some_and(|c| c.current_names.iter().any(|n| contains_word(n.as_str())))
                || program.is_some_and(|p| p.names.iter().any(|n| contains_word(n.as_str()))))
        {
            return true;
        }
        if scope.contains(crate::program::WordMatchScope::TYPE_LINE) {
            if let Some(c) = candidate
                && (c
                    .current_types
                    .iter()
                    .any(|ct| format!("{ct:?}").to_ascii_lowercase() == needle)
                    || c.current_supertypes
                        .iter()
                        .any(|st| format!("{st:?}").to_ascii_lowercase() == needle))
            {
                return true;
            }
            if let Some(p) = program
                && (p
                    .card_types
                    .iter()
                    .any(|ct| format!("{ct:?}").to_ascii_lowercase() == needle)
                    || p.supertypes
                        .iter()
                        .any(|st| format!("{st:?}").to_ascii_lowercase() == needle))
            {
                return true;
            }
        }
        if scope.contains(crate::program::WordMatchScope::RULES_TEXT) {
            let rt = pm
                .and_then(|m| m.rules_text.as_deref())
                .or_else(|| ext.and_then(|e| e.rules_text.as_deref()));
            if rt.is_some_and(contains_word) {
                return true;
            }
        }
        if scope.contains(crate::program::WordMatchScope::FLAVOR_TEXT)
            && pm
                .and_then(|m| m.flavor_text.as_deref())
                .is_some_and(contains_word)
        {
            return true;
        }
        false
    }

    /// Check if `character` appears in the candidate's name, flavor text, or art tags.
    #[must_use]
    pub(crate) fn matches_chosen_character(
        character: &str,
        candidate: Option<&ObjectCharacteristics>,
        program: Option<&crate::program::Program>,
        pm: Option<&crate::program::PrintingMetadata>,
        ext: Option<&crate::program::ExtendedPrintingMetadata>,
    ) -> bool {
        let needle = character.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return false;
        }
        if candidate.is_some_and(|c| {
            c.current_names
                .iter()
                .any(|n| n.as_str().to_ascii_lowercase().contains(&needle))
        }) || program.is_some_and(|p| {
            p.names
                .iter()
                .any(|n| n.as_str().to_ascii_lowercase().contains(&needle))
        }) {
            return true;
        }
        if pm
            .and_then(|m| m.flavor_text.as_deref())
            .is_some_and(|ft| ft.to_ascii_lowercase().contains(&needle))
        {
            return true;
        }
        if pm.is_some_and(|m| {
            m.art_tags
                .iter()
                .any(|t| t.to_ascii_lowercase().contains(&needle))
        }) || ext.is_some_and(|e| {
            e.art_tags
                .iter()
                .any(|t| t.to_ascii_lowercase().contains(&needle))
        }) {
            return true;
        }
        false
    }

    /// Check if `keyword_or_word` appears in the candidate's printed keywords or rules text.
    #[must_use]
    pub(crate) fn matches_chosen_keyword_or_ability_word(
        keyword_or_word: &str,
        candidate: Option<&ObjectCharacteristics>,
        program: Option<&crate::program::Program>,
        pm: Option<&crate::program::PrintingMetadata>,
        ext: Option<&crate::program::ExtendedPrintingMetadata>,
    ) -> bool {
        let needle = keyword_or_word.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return false;
        }
        if candidate.is_some_and(|c| {
            c.keywords
                .iter()
                .any(|kw| format!("{kw:?}").to_ascii_lowercase() == needle)
        }) || program.is_some_and(|p| {
            p.printed_keywords
                .iter()
                .any(|kw| format!("{kw:?}").to_ascii_lowercase() == needle)
        }) {
            return true;
        }
        let rt = pm
            .and_then(|m| m.rules_text.as_deref())
            .or_else(|| ext.and_then(|e| e.rules_text.as_deref()));
        rt.is_some_and(|text| text.to_ascii_lowercase().contains(&needle))
    }

    /// Evaluate a [`crate::program::PrintingFilter`] against a candidate object's [`crate::program::Program`],
    /// taking into account source choices, hat stickers, and static printing metadata.
    #[must_use]
    pub(crate) fn matches_printing_filter_with_source(
        &self,
        filter: crate::program::PrintingFilter,
        program: &crate::program::Program,
        candidate_id: Option<ObjectId>,
        source: Option<ObjectId>,
    ) -> Option<bool> {
        use crate::program::PrintingFilter;
        match filter {
            PrintingFilter::HasChosenWordInText { slot: None, scope } => {
                let word = source.and_then(|s| self.ext.entry_chosen_text.get(&s))?;
                return Some(Self::text_matches_chosen_word(
                    word,
                    scope,
                    None,
                    Some(program),
                    program.printing_metadata.as_deref(),
                    program.extended_printing_metadata.as_deref(),
                ));
            }
            PrintingFilter::ChosenCharacterInNameFlavorOrArt => {
                let chosen = source.and_then(|s| self.ext.entry_chosen_text.get(&s))?;
                return Some(Self::matches_chosen_character(
                    chosen,
                    None,
                    Some(program),
                    program.printing_metadata.as_deref(),
                    program.extended_printing_metadata.as_deref(),
                ));
            }
            PrintingFilter::WithChosenKeywordOrAbilityWord => {
                let chosen = source.and_then(|s| self.ext.entry_chosen_text.get(&s))?;
                return Some(Self::matches_chosen_keyword_or_ability_word(
                    chosen,
                    None,
                    Some(program),
                    program.printing_metadata.as_deref(),
                    program.extended_printing_metadata.as_deref(),
                ));
            }
            _ => {}
        }
        self.matches_printing_metadata_with_source(
            filter,
            program.printing_metadata.as_deref(),
            program.extended_printing_metadata.as_deref(),
            candidate_id,
            source,
        )
    }

    /// Evaluate a [`crate::program::PrintingFilter`] against an evaluated [`ObjectCharacteristics`].
    #[must_use]
    pub(crate) fn matches_printing_object_with_source(
        &self,
        filter: crate::program::PrintingFilter,
        candidate: &ObjectCharacteristics,
        source: Option<ObjectId>,
    ) -> Option<bool> {
        use crate::program::PrintingFilter;
        match filter {
            PrintingFilter::HasChosenWordInText { slot: None, scope } => {
                let word = source.and_then(|s| self.ext.entry_chosen_text.get(&s))?;
                return Some(Self::text_matches_chosen_word(
                    word,
                    scope,
                    Some(candidate),
                    None,
                    candidate.printing_metadata.as_deref(),
                    candidate.extended_printing_metadata.as_deref(),
                ));
            }
            PrintingFilter::ChosenCharacterInNameFlavorOrArt => {
                let chosen = source.and_then(|s| self.ext.entry_chosen_text.get(&s))?;
                return Some(Self::matches_chosen_character(
                    chosen,
                    Some(candidate),
                    None,
                    candidate.printing_metadata.as_deref(),
                    candidate.extended_printing_metadata.as_deref(),
                ));
            }
            PrintingFilter::WithChosenKeywordOrAbilityWord => {
                let chosen = source.and_then(|s| self.ext.entry_chosen_text.get(&s))?;
                return Some(Self::matches_chosen_keyword_or_ability_word(
                    chosen,
                    Some(candidate),
                    None,
                    candidate.printing_metadata.as_deref(),
                    candidate.extended_printing_metadata.as_deref(),
                ));
            }
            _ => {}
        }
        self.matches_printing_metadata_with_source(
            filter,
            candidate.printing_metadata.as_deref(),
            candidate.extended_printing_metadata.as_deref(),
            Some(candidate.object),
            source,
        )
    }

    /// Evaluate a [`crate::program::TabletopObjectFilter`] against a candidate object.
    #[must_use]
    pub(crate) fn matches_tabletop_filter(
        &self,
        filter: crate::program::TabletopObjectFilter,
        candidate_id: Option<ObjectId>,
        controller_or_caster: Option<SeatId>,
        colors: &BTreeSet<Color>,
    ) -> bool {
        self.matches_tabletop_filter_with_source(
            filter,
            candidate_id,
            controller_or_caster,
            colors,
            None,
        )
    }

    /// Evaluate a [`crate::program::TabletopObjectFilter`] against a candidate object with optional source.
    #[must_use]
    pub(crate) fn matches_tabletop_filter_with_source(
        &self,
        filter: crate::program::TabletopObjectFilter,
        candidate_id: Option<ObjectId>,
        controller_or_caster: Option<SeatId>,
        colors: &BTreeSet<Color>,
        source: Option<ObjectId>,
    ) -> bool {
        use crate::program::TabletopObjectFilter;
        match filter {
            TabletopObjectFilter::CastByPlayerWearing {
                clothing_tag,
                min_items,
            } => controller_or_caster.is_some_and(|seat| {
                self.tabletop_player_attire_counts
                    .iter()
                    .any(|((s, tag), &count)| {
                        *s == seat && clothing_tag.matches(tag) && count >= min_items
                    })
            }),
            TabletopObjectFilter::DoesNotShareColorWithControllerClothing => {
                let worn = controller_or_caster
                    .and_then(|seat| self.tabletop_player_clothing_colors.get(&seat).copied())
                    .unwrap_or(crate::program::ColorMask::EMPTY);
                worn.matches_none(colors)
            }
            TabletopObjectFilter::TouchedByThrownCard => {
                candidate_id.is_some_and(|id| self.tabletop_thrown_card_touched.contains(&id))
            }
            TabletopObjectFilter::CompletelyCoveredByDroppedCards => {
                candidate_id.is_some_and(|id| self.tabletop_dropped_card_covered.contains(&id))
            }
            TabletopObjectFilter::InAnyGameVisibleFromSeat => {
                if self.tabletop_un_game_seats.is_empty() {
                    true
                } else {
                    controller_or_caster
                        .is_some_and(|seat| self.tabletop_un_game_seats.contains(&seat))
                }
            }
            TabletopObjectFilter::TouchedByPhysicalDie => {
                candidate_id.is_some_and(|id| self.ext.tabletop_physical_die_touched.contains(&id))
            }
            TabletopObjectFilter::TouchedBySource {
                negated,
                as_entered,
            } => {
                let map = if as_entered {
                    &self.ext.tabletop_source_touched_as_entered
                } else {
                    &self.ext.tabletop_source_touched
                };
                let touched = candidate_id.is_some_and(|id| {
                    source.is_some_and(|src| map.get(&src).is_some_and(|set| set.contains(&id)))
                });
                if negated { !touched } else { touched }
            }
        }
    }

    pub(crate) fn set_object_state_track_int(
        &mut self,
        object: ObjectId,
        name: String,
        value: RulesInteger,
    ) {
        self.object_state_track_ints.insert((object, name), value);
    }

    /// True if `candidate` is immediately to the left or right of `source` in its controller's
    /// locked left-to-right creature positioning order (`Positioning` / `Defender of the Queue`).
    #[must_use]
    pub(crate) fn is_adjacent_in_positioning(&self, source: ObjectId, candidate: ObjectId) -> bool {
        if source == candidate {
            return false;
        }
        self.ext.creature_position_order.values().any(|order| {
            let Some(src_idx) = order.iter().position(|&id| id == source) else {
                return false;
            };
            let left =
                src_idx.checked_sub(1).and_then(|i| order.get(i).copied()) == Some(candidate);
            let right = order.get(src_idx + 1).copied() == Some(candidate);
            left || right
        })
    }

    /// True if `candidate` is hosted at `realm` (`Immersturm Battlefield`).
    #[must_use]
    pub(crate) fn is_hosted_at(&self, realm: ObjectId, candidate: ObjectId) -> bool {
        self.ext
            .hosted_by_realm
            .get(&realm)
            .is_some_and(|hosted| hosted.contains(&candidate))
    }

    /// Check if `numeral` (e.g. 1..=5) appears in a candidate object's mana cost, rules text,
    /// power, or toughness (`Baron Von Count`).
    #[must_use]
    pub(crate) fn characteristics_contain_numeral(
        numeral: i64,
        candidate: &ObjectCharacteristics,
    ) -> bool {
        let needle = numeral.to_string();
        if let Some(ref pt) = candidate.power_toughness
            && (pt
                .derived
                .power
                .to_usize()
                .is_some_and(|v| v.to_string().contains(&needle))
                || pt
                    .derived
                    .toughness
                    .to_usize()
                    .is_some_and(|v| v.to_string().contains(&needle)))
        {
            return true;
        }
        let colored_total: usize = candidate
            .defined
            .colored_mana_symbols
            .values()
            .filter_map(RulesInteger::to_usize)
            .sum();
        let generic_mana = candidate
            .defined
            .mana_value
            .to_usize()
            .unwrap_or(0)
            .saturating_sub(colored_total);
        if generic_mana > 0 && generic_mana.to_string().contains(&needle) {
            return true;
        }
        if let Some(rt) = candidate
            .printing_metadata
            .as_deref()
            .and_then(|m| m.rules_text.as_deref())
            .or_else(|| {
                candidate
                    .extended_printing_metadata
                    .as_deref()
                    .and_then(|e| e.rules_text.as_deref())
            })
            && rt.contains(&needle)
        {
            return true;
        }
        false
    }

    /// Stable partition ID for Space Sculptor sectors (`Space Beleren`).
    pub const SPACE_SECTOR_PARTITION_ID: u16 = 0x5350;

    /// Evaluate the extended [`crate::program::DraftOrAgendaFilter`] variants that depend on
    /// `CharacteristicState` and optional `ObjectTags` / chosen sector index.
    #[must_use]
    pub(crate) fn matches_extended_draft_filter(
        &self,
        filter: crate::program::DraftOrAgendaFilter,
        candidate: &ObjectCharacteristics,
        source: Option<ObjectId>,
        chosen_sector: Option<i64>,
        object_tags: Option<&crate::toolbox::ObjectTagStore>,
    ) -> bool {
        use crate::program::DraftOrAgendaFilter;
        match filter {
            DraftOrAgendaFilter::OfTypeShowingOnSource => source.is_some_and(|src| {
                let unmarked = self
                    .ext
                    .checklist_unmarked_types
                    .get(&src)
                    .copied()
                    .unwrap_or(
                        crate::program::CardTypeMask::ARTIFACT
                            .union(crate::program::CardTypeMask::CREATURE)
                            .union(crate::program::CardTypeMask::ENCHANTMENT)
                            .union(crate::program::CardTypeMask::INSTANT)
                            .union(crate::program::CardTypeMask::SORCERY),
                    );
                candidate
                    .current_types
                    .iter()
                    .any(|&ct| unmarked.contains(ct))
            }),
            DraftOrAgendaFilter::IndicatedNumeralInCharacteristics => source.is_some_and(|src| {
                let track_val = self
                    .object_state_track_int(src, "track:doom")
                    .to_usize()
                    .and_then(|n| i64::try_from(n).ok())
                    .unwrap_or(5);
                let numeral = if (1..=5).contains(&track_val) {
                    track_val
                } else {
                    5
                };
                Self::characteristics_contain_numeral(numeral, candidate)
            }),
            DraftOrAgendaFilter::MatchesDeckChoiceSlot(_) => {
                // Evaluated directly against the candidate by `EffectWindow` / world evaluators
                // using `ext.deck_choice_slot_filters`; fail closed when evaluated without a
                // filter evaluator context.
                false
            }
            DraftOrAgendaFilter::InEachSector => {
                let key = crate::toolbox::TagKey::Partition(Self::SPACE_SECTOR_PARTITION_ID);
                object_tags.is_some_and(|tags| tags.get(candidate.object, &key).is_some())
            }
            DraftOrAgendaFilter::InChosenSector(_) => {
                let key = crate::toolbox::TagKey::Partition(Self::SPACE_SECTOR_PARTITION_ID);
                let Some(sector) = chosen_sector.or_else(|| {
                    source.and_then(|src| {
                        self.object_state_track_int(src, "chosen_sector")
                            .to_usize()
                            .and_then(|n| i64::try_from(n).ok())
                    })
                }) else {
                    return false;
                };
                object_tags.is_some_and(|tags| {
                    matches!(
                        tags.get(candidate.object, &key),
                        Some(crate::toolbox::TagValue::Int(v))
                            if v.to_usize().and_then(|n| i64::try_from(n).ok()) == Some(sector)
                    )
                })
            }
            DraftOrAgendaFilter::IsHostedBySource => {
                source.is_some_and(|src| self.is_hosted_at(src, candidate.object))
            }
            DraftOrAgendaFilter::AdjacentToSource => {
                source.is_some_and(|src| self.is_adjacent_in_positioning(src, candidate.object))
            }
            _ => false,
        }
    }

    pub(crate) fn clear_object_state_track_key(&mut self, name: &str) {
        self.object_state_track_ints
            .retain(|(_, key_name), _| key_name != name);
    }

    pub(crate) fn add_object_state_track_int(
        &mut self,
        object: ObjectId,
        name: String,
        delta: &RulesInteger,
    ) {
        let key = (object, name);
        let next = self
            .object_state_track_ints
            .get(&key)
            .cloned()
            .unwrap_or_else(|| 0.into())
            .plus(delta);
        self.object_state_track_ints.insert(key, next);
    }

    pub(crate) fn clear_object_state_track_int(&mut self, object: ObjectId, name: &str) {
        self.object_state_track_ints
            .remove(&(object, name.to_owned()));
    }

    pub(crate) fn transfer_object_state_track_ints(&mut self, from: ObjectId, to: ObjectId) {
        let keys: Vec<(ObjectId, String)> = self
            .object_state_track_ints
            .keys()
            .filter(|(id, _)| *id == from)
            .cloned()
            .collect();
        for key in keys {
            if let Some(val) = self.object_state_track_ints.remove(&key) {
                self.object_state_track_ints.insert((to, key.1), val);
            }
        }
    }

    pub(crate) fn attack_allocation_mark(&self) -> [u64; 4] {
        [
            self.next_effect,
            self.next_timestamp,
            self.next_world_tenure,
            self.next_emblem,
        ]
    }
    pub(crate) fn retain_attack_mark(&mut self, mark: [u64; 4]) {
        self.next_effect = self.next_effect.max(mark[0]);
        self.next_timestamp = self.next_timestamp.max(mark[1]);
        self.next_world_tenure = self.next_world_tenure.max(mark[2]);
        self.next_emblem = self.next_emblem.max(mark[3]);
    }

    pub(crate) fn copiable_definition<'a>(
        &'a self,
        physical: &'a crate::object_identity::GameObject,
        programs: &'a BTreeMap<CardId, crate::program::Program>,
    ) -> Option<(&'a crate::program::Program, Option<CharacteristicTimestamp>)> {
        if physical.zone() == ObjectZone::Battlefield
            && physical.transformed()
            && physical.face_down().is_none()
            && let Some(back) = self.ext.dynamic_back_faces.get(&physical.id())
        {
            return Some((back.as_ref(), None));
        }
        let original = physical.base_program(programs)?;
        if physical.zone() == ObjectZone::Exile && self.foretold.contains_key(&physical.id()) {
            static CONCEALED: std::sync::LazyLock<crate::program::Program> =
                std::sync::LazyLock::new(|| {
                    let mut hidden = crate::program::Program::artifact(None, vec![]);
                    hidden.card_types.clear();
                    hidden
                });
            return Some((&CONCEALED, None));
        }

        if let Some(kind) = physical.face_down() {
            if let Some(override_prog) = self.ext.face_down_overrides.get(&physical.id()) {
                return Some((override_prog.as_ref(), None));
            }
            return Some((kind.definition(), None));
        }

        if matches!(
            physical.zone(),
            ObjectZone::Battlefield | ObjectZone::Hand(_) | ObjectZone::Stack
        ) && let Some((program, timestamp)) = self.copied_definition(physical.id())
        {
            return Some((program, Some(timestamp)));
        }
        if physical.zone() == ObjectZone::Battlefield
            && let Some(program) = self.entry_copies.get(&physical.id())
        {
            return Some((
                program.as_ref(),
                self.object_timestamps.get(&physical.id()).copied(),
            ));
        }
        if physical.zone() == ObjectZone::Battlefield
            && physical.transformed()
            && let Some(back) = self.ext.dynamic_back_faces.get(&physical.id())
        {
            return Some((back.as_ref(), None));
        }
        if physical.zone() != ObjectZone::Battlefield
            && let Some(transform) = self
                .ext
                .off_battlefield_transforms
                .iter()
                .rev()
                .find(|t| t.owner == physical.owner())
        {
            return Some((transform.replacement.as_ref(), None));
        }
        Some((original, None))
    }

    /// Resolve the seat that actually takes `step` on `active`'s turn, honoring active
    /// `StepSwapEntry` registrations (`Chronobot`).
    #[must_use]
    pub(crate) fn effective_step_player(
        &self,
        step: crate::turn::Step,
        active: SeatId,
        cards: &GameObjects,
    ) -> SeatId {
        let mut seat = active;
        for entry in &self.ext.step_swaps {
            if entry.step != step {
                continue;
            }
            if entry.while_source_on_battlefield
                && cards
                    .get(entry.source)
                    .is_none_or(|o| o.zone() != ObjectZone::Battlefield)
            {
                continue;
            }
            if seat == entry.player_a {
                seat = entry.player_b;
            } else if seat == entry.player_b {
                seat = entry.player_a;
            }
        }
        seat
    }
    /// World-aware copiable definition check that also enforces live `ResolvedDuration`
    /// predicates (such as `WhileTargetTapped` on Zygon Infiltrator) on Layer 1 copy effects.
    pub(crate) fn copiable_definition_in_world<'a>(
        &'a self,
        physical: &'a crate::object_identity::GameObject,
        cards: &GameObjects,
        programs: &'a BTreeMap<CardId, crate::program::Program>,
    ) -> Option<(&'a crate::program::Program, Option<CharacteristicTimestamp>)> {
        if physical.zone() == ObjectZone::Battlefield
            && physical.transformed()
            && physical.face_down().is_none()
            && let Some(back) = self.ext.dynamic_back_faces.get(&physical.id())
        {
            return Some((back.as_ref(), None));
        }
        let original = physical.base_program(programs)?;
        if physical.zone() == ObjectZone::Exile && self.foretold.contains_key(&physical.id()) {
            return self.copiable_definition(physical, programs);
        }

        if let Some(kind) = physical.face_down() {
            if let Some(override_prog) = self.ext.face_down_overrides.get(&physical.id()) {
                return Some((override_prog.as_ref(), None));
            }
            return Some((kind.definition(), None));
        }

        if matches!(
            physical.zone(),
            ObjectZone::Battlefield | ObjectZone::Hand(_) | ObjectZone::Stack
        ) && let Some((program, timestamp)) =
            self.copied_definition_in_world(physical.id(), cards, programs)
        {
            return Some((program, Some(timestamp)));
        }
        if physical.zone() == ObjectZone::Battlefield
            && let Some(program) = self.entry_copies.get(&physical.id())
        {
            return Some((
                program.as_ref(),
                self.object_timestamps.get(&physical.id()).copied(),
            ));
        }
        if physical.zone() == ObjectZone::Battlefield
            && physical.transformed()
            && let Some(back) = self.ext.dynamic_back_faces.get(&physical.id())
        {
            return Some((back.as_ref(), None));
        }
        if physical.zone() != ObjectZone::Battlefield
            && let Some(transform) = self
                .ext
                .off_battlefield_transforms
                .iter()
                .rev()
                .find(|t| t.owner == physical.owner())
        {
            return Some((transform.replacement.as_ref(), None));
        }
        Some((original, None))
    }

    pub(crate) fn is_copy_effect_live_in_world(
        &self,
        effect: &ResolvedContinuousEffect,
        object: ObjectId,
        cards: &GameObjects,
        programs: &BTreeMap<CardId, crate::program::Program>,
    ) -> bool {
        let watch = effect.condition_object.unwrap_or(object);
        match effect.duration {
            ResolvedDuration::WhileSourceOnBattlefield { source } => {
                cards.get(source).is_some_and(|card| {
                    card.zone() == ObjectZone::Battlefield
                        && cards.phased_out_under(source).is_none()
                })
            }
            ResolvedDuration::WhileSourceTapped { source } => {
                cards.get(source).is_some_and(|card| {
                    card.zone() == ObjectZone::Battlefield
                        && cards.phased_out_under(source).is_none()
                        && card.tapped() == Some(true)
                })
            }
            ResolvedDuration::WhileSourceControlled {
                source,
                controller,
                epoch,
            } => cards.get(source).is_some_and(|card| {
                card.zone() == ObjectZone::Battlefield
                    && cards.phased_out_under(source).is_none()
                    && card.control_epoch() == Some(epoch)
                    && card.controller() == Some(controller)
            }),
            ResolvedDuration::WhileSourceControlledAndTapped {
                source,
                controller,
                epoch,
            } => cards.get(source).is_some_and(|card| {
                card.zone() == ObjectZone::Battlefield
                    && cards.phased_out_under(source).is_none()
                    && card.control_epoch() == Some(epoch)
                    && card.controller() == Some(controller)
                    && card.tapped() == Some(true)
            }),
            ResolvedDuration::WhileTargetHasCounter(kind) => {
                cards.get(watch).is_some_and(|card| {
                    card.zone() == ObjectZone::Battlefield
                        && cards.phased_out_under(watch).is_none()
                }) && self.permanent_counter_count(watch, kind).is_positive()
            }
            ResolvedDuration::WhilePlayerHasCounter { player, counter } => {
                player.is_some_and(|seat| self.player_counter_count(seat, &counter).is_positive())
            }
            ResolvedDuration::WhileTargetTapped => cards.get(watch).is_some_and(|card| {
                card.zone() == ObjectZone::Battlefield
                    && cards.phased_out_under(watch).is_none()
                    && card.tapped() == Some(true)
            }),
            ResolvedDuration::WhileTargetHaunted => {
                cards.get(watch).is_some_and(|card| {
                    card.zone() == ObjectZone::Battlefield
                        && cards.phased_out_under(watch).is_none()
                }) && self
                    .haunting_target
                    .values()
                    .any(|&haunted| haunted == watch)
            }
            ResolvedDuration::WhileTargetEnchanted => {
                cards.get(watch).is_some_and(|card| {
                    card.zone() == ObjectZone::Battlefield
                        && cards.phased_out_under(watch).is_none()
                }) && self.attachments.iter().any(|(&att, host)| {
                    *host == crate::targets::TargetRef::Object(watch)
                        && cards.get(att).is_some_and(|card| {
                            card.zone() == ObjectZone::Battlefield
                                && cards.phased_out_under(att).is_none()
                                && (self.bestowed_auras.contains_key(&att)
                                    || card
                                        .base_program(programs)
                                        .and_then(crate::program::Program::permanent)
                                        .and_then(|perm| perm.attachment.as_ref())
                                        .is_some_and(|kind| {
                                            matches!(
                                                kind,
                                                crate::attachment::AttachmentKind::Aura(_)
                                            )
                                        }))
                        })
                })
            }
            _ => true,
        }
    }

    /// World-aware last active Layer 1 copy snapshot and its creating timestamp.
    pub(crate) fn copied_definition_in_world(
        &self,
        object: ObjectId,
        cards: &GameObjects,
        programs: &BTreeMap<CardId, crate::program::Program>,
    ) -> Option<(&crate::program::Program, CharacteristicTimestamp)> {
        self.resolved
            .values()
            .filter(|effect| {
                effect.affected.contains(&object)
                    && self.is_copy_effect_live_in_world(effect, object, cards, programs)
            })
            .filter_map(|effect| match effect.parts.0.as_slice() {
                [ResolvedPart::Copy(program)] => Some((
                    self.mutated_copies
                        .get(&(object, effect.id))
                        .map_or(program.as_ref(), |(merged, _)| merged),
                    effect.timestamp,
                )),
                _ => None,
            })
            .max_by_key(|(_, timestamp)| *timestamp)
    }

    /// Copy effects that change a card's characteristics in hand follow it
    /// onto the stack when cast, but no further zone change.
    pub(crate) fn transfer_hand_copy_to_stack(&mut self, from: ObjectId, to: ObjectId) {
        for effect in self.resolved.values_mut() {
            if matches!(effect.parts.0.as_slice(), [ResolvedPart::Copy(_)])
                && effect.affected.remove(&from)
            {
                effect.affected.insert(to);
            }
        }
        for names in [
            &mut self.named_card_copy_overrides,
            &mut self.eot_named_card_copy_overrides,
        ] {
            if let Some(name) = names.remove(&from) {
                names.insert(to, name);
            }
        }
    }

    /// Last independent layer-1 snapshot and its creating timestamp. The caller
    /// supplies a live incarnation; no donor reference is retained.
    pub(crate) fn copied_definition(
        &self,
        object: ObjectId,
    ) -> Option<(&crate::program::Program, CharacteristicTimestamp)> {
        self.resolved
            .values()
            .filter(|effect| effect.affected.contains(&object))
            .filter_map(|effect| match effect.parts.0.as_slice() {
                [ResolvedPart::Copy(program)] => Some((
                    self.mutated_copies
                        .get(&(object, effect.id))
                        .map_or(program.as_ref(), |(merged, _)| merged),
                    effect.timestamp,
                )),
                _ => None,
            })
            .max_by_key(|(_, timestamp)| *timestamp)
    }
    /// A newly merged component applies after all active copy effects in layer 1a.
    /// Preserve each underlying copy so expiry can reveal its own merged result.
    pub(crate) fn update_copy_components<E>(
        &mut self,
        object: ObjectId,
        new_top: Option<&crate::program::Program>,
        merge: impl Fn(&crate::program::Program) -> Result<crate::program::Program, E>,
    ) -> Result<(), E> {
        if let Some(program) = self.entry_copies.get_mut(&object) {
            let face = new_top
                .or_else(|| self.mutated_entry_faces.get(&object))
                .unwrap_or(program)
                .clone();
            *program = std::sync::Arc::new(merge(program)?);
            self.mutated_entry_faces.insert(object, face);
        }
        for effect in self
            .resolved
            .values()
            .filter(|effect| effect.affected.contains(&object))
        {
            if let [ResolvedPart::Copy(program)] = effect.parts.0.as_slice() {
                let key = (object, effect.id);
                let previous = self.mutated_copies.get(&key);
                let merged = merge(previous.map_or(program.as_ref(), |(merged, _)| merged))?;
                let face = new_top
                    .or_else(|| previous.map(|(_, face)| face))
                    .unwrap_or(program)
                    .clone();
                self.mutated_copies.insert(key, (merged, face));
            }
        }
        Ok(())
    }
    pub(crate) fn displayed_copy_face(&self, object: ObjectId) -> Option<&crate::program::Program> {
        if let Some((effective, time)) = self.copied_definition(object) {
            let effect = self
                .resolved
                .values()
                .find(|effect| effect.timestamp == time)?;
            return Some(
                self.mutated_copies
                    .get(&(object, effect.id))
                    .map_or(effective, |(_, face)| face),
            );
        }
        self.mutated_entry_faces.get(&object)
    }
    /// Admit exactly the trusted initial BF order without deriving history from
    /// registry or definition IDs. Validate the complete batch before allocation.
    pub(crate) fn register_initial_battlefield(
        &mut self,
        cards: &GameObjects,
        order: &[CardId],
    ) -> Result<(), CharacteristicsError> {
        if !self.object_timestamps.is_empty() || !self.resolved.is_empty() {
            return Err(CharacteristicsError::InitialBattlefieldAlreadyRegistered);
        }
        let battlefield: BTreeMap<_, _> = cards
            .iter()
            .filter(|object| object.zone() == ObjectZone::Battlefield)
            .filter_map(|object| object.card_id().map(|card| (card, object.id())))
            .collect();
        let supplied: BTreeSet<_> = order.iter().copied().collect();
        if supplied.len() != order.len() || supplied != battlefield.keys().copied().collect() {
            return Err(CharacteristicsError::InvalidInitialBattlefieldOrder);
        }
        let order = order
            .iter()
            .map(|card| battlefield[card])
            .collect::<Vec<_>>();
        self.register_battlefield_entries(&order)
    }

    /// CR 613.7e gives an attachment a fresh timestamp when it attaches to a
    /// different object. Reattaching to its current host has no effect.
    pub(crate) fn attach(
        &mut self,
        source: ObjectId,
        host: crate::targets::TargetRef,
        entering: bool,
    ) -> Result<(), CharacteristicsError> {
        if self.attachments.get(&source) != Some(&host) {
            if !entering {
                let next = self
                    .next_timestamp
                    .checked_add(1)
                    .ok_or(CharacteristicsError::TimestampExhausted)?;
                self.object_timestamps
                    .insert(source, CharacteristicTimestamp(self.next_timestamp));
                self.next_timestamp = next;
            }
            self.attachments.insert(source, host);
        }
        Ok(())
    }
    /// End the continuous type change created when this exact Equipment attached.
    pub(crate) fn detach(&mut self, source: ObjectId) -> Option<crate::targets::TargetRef> {
        if let Some(effect) = self.bestowed_auras.remove(&source) {
            self.resolved.remove(&effect);
        }
        if let Some(effect) = self.reconfigure_effects.remove(&source) {
            self.resolved.remove(&effect);
        }
        self.attachments.remove(&source)
    }
    /// Start the bestowed permanent’s layer-4 type change as it enters (CR 702.103b).
    pub(crate) fn enter_bestowed(
        &mut self,
        entry: StackEntryId,
        source: ObjectId,
    ) -> Result<(), CharacteristicsError> {
        let effect = self.add_effect(
            entry,
            source,
            ResolvedParts(vec![ResolvedPart::Type(TypeChange {
                supertypes: TypeOperation::Keep,
                types: TypeOperation::Set([CardType::Enchantment].into()),
                subtypes: SubtypeOperation::Keep,
                land_subtypes: SubtypeOperation::Keep,
            })]),
            ResolvedDuration::NoStatedDuration,
        )?;
        self.bestowed_auras.insert(source, effect.id);
        Ok(())
    }
    /// CR 702.151b creates a timestamped effect that lasts for this attachment.
    pub(crate) fn stop_being_creature_while_attached(
        &mut self,
        entry: StackEntryId,
        source: ObjectId,
    ) -> Result<(), CharacteristicsError> {
        let effect = self.add_effect(
            entry,
            source,
            ResolvedParts(vec![ResolvedPart::Type(TypeChange {
                supertypes: TypeOperation::Keep,
                types: TypeOperation::Remove(BTreeSet::from([CardType::Creature])),
                subtypes: SubtypeOperation::Keep,
                land_subtypes: SubtypeOperation::Keep,
            })]),
            ResolvedDuration::NoStatedDuration,
        )?;
        self.reconfigure_effects.insert(source, effect.id);
        Ok(())
    }
    /// Trusted single entry through the same complete-order allocator.
    pub(crate) fn restamp_transformations(
        &mut self,
        order: &[ObjectId],
    ) -> Result<(), CharacteristicsError> {
        for id in order {
            self.object_timestamps.remove(id);
        }
        self.register_battlefield_entries(order)
    }
    pub(crate) fn register_battlefield_entry(
        &mut self,
        object: ObjectId,
    ) -> Result<CharacteristicTimestamp, CharacteristicsError> {
        let timestamp = CharacteristicTimestamp(self.next_timestamp);
        self.register_battlefield_entries(&[object])?;
        Ok(timestamp)
    }

    /// Allocate distinct relative timestamps in the complete selected order.
    /// Duplicate members, prior registrations and overflow reject before mutation.
    /// World tenure is reconciled separately at the one actual publication cut.
    pub(crate) fn register_battlefield_entries(
        &mut self,
        order: &[ObjectId],
    ) -> Result<(), CharacteristicsError> {
        let mut seen = BTreeSet::new();
        if order
            .iter()
            .any(|id| !seen.insert(*id) || self.object_timestamps.contains_key(id))
        {
            return Err(CharacteristicsError::DuplicateBattlefieldTimestamp);
        }
        let count =
            u64::try_from(order.len()).map_err(|_| CharacteristicsError::TimestampExhausted)?;
        let next = self
            .next_timestamp
            .checked_add(count)
            .ok_or(CharacteristicsError::TimestampExhausted)?;
        for (id, value) in order.iter().zip(self.next_timestamp..next) {
            self.object_timestamps
                .insert(*id, CharacteristicTimestamp(value));
        }
        self.next_timestamp = next;
        Ok(())
    }

    pub(crate) fn create_emblem(
        &mut self,
        controller: crate::priority::SeatId,
        definition: crate::emblem::EmblemDefinition,
    ) -> Result<crate::emblem::Emblem, CharacteristicsError> {
        let next_id = self
            .next_emblem
            .checked_add(1)
            .ok_or(CharacteristicsError::EffectIdentityExhausted)?;
        let next_timestamp = self
            .next_timestamp
            .checked_add(1)
            .ok_or(CharacteristicsError::TimestampExhausted)?;
        let emblem = crate::emblem::Emblem {
            id: crate::emblem::EmblemId(self.next_emblem),
            controller,
            definition,
            timestamp: CharacteristicTimestamp(self.next_timestamp),
        };
        self.next_emblem = next_id;
        self.next_timestamp = next_timestamp;
        self.emblems.insert(emblem.id, emblem.clone());
        Ok(emblem)
    }

    pub(crate) fn clear_indestructible_counter_grant(&mut self, object: ObjectId) {
        if let Some(id) = self.indestructible_grants.remove(&object) {
            self.resolved.remove(&id);
        }
    }

    /// A fresh counter of the same kind gives the whole group a new timestamp (CR 613.7d).
    pub(crate) fn refresh_indestructible_counter_grant(
        &mut self,
        entry: StackEntryId,
        object: ObjectId,
    ) -> Result<(), CharacteristicsError> {
        let effect = self.add_effect(
            entry,
            object,
            ResolvedParts(vec![ResolvedPart::Abilities(
                AbilityChange::grant_keywords([KeywordAbility::Indestructible]),
            )]),
            ResolvedDuration::NoStatedDuration,
        )?;
        self.clear_indestructible_counter_grant(object);
        self.indestructible_grants.insert(object, effect.id);
        Ok(())
    }

    pub(crate) fn clear_keyword_counter_grant(
        &mut self,
        object: ObjectId,
        kind: crate::effects::CounterKind,
    ) {
        if kind == crate::effects::CounterKind::Indestructible {
            self.clear_indestructible_counter_grant(object);
            return;
        }
        if let Some(id) = self.keyword_counter_grants.remove(&(object, kind)) {
            self.resolved.remove(&id);
        }
    }

    /// CR 122.1b & CR 613.7d: keyword counters grant their keyword in Layer 6 with a fresh timestamp.
    pub(crate) fn refresh_keyword_counter_grant(
        &mut self,
        entry: StackEntryId,
        object: ObjectId,
        kind: crate::effects::CounterKind,
    ) -> Result<(), CharacteristicsError> {
        if kind == crate::effects::CounterKind::Indestructible {
            return self.refresh_indestructible_counter_grant(entry, object);
        }
        let Some(keyword) = kind.keyword_counter_ability() else {
            return Ok(());
        };
        let mut change = AbilityChange::grant_keywords([keyword]);
        if kind == crate::effects::CounterKind::Decayed {
            change
                .granted_combat_keywords
                .push(crate::program::CombatTriggerKeyword::Decayed);
        }
        let effect = self.add_effect(
            entry,
            object,
            ResolvedParts(vec![ResolvedPart::Abilities(change)]),
            ResolvedDuration::NoStatedDuration,
        )?;
        self.clear_keyword_counter_grant(object, kind);
        self.keyword_counter_grants
            .insert((object, kind), effect.id);
        Ok(())
    }

    pub(crate) fn add_effect(
        &mut self,
        creator: StackEntryId,
        target: ObjectId,
        parts: ResolvedParts,
        duration: ResolvedDuration,
    ) -> Result<ResolvedContinuousEffect, CharacteristicsError> {
        self.add_effect_for_objects(creator, BTreeSet::from([target]), parts, duration)
    }

    // Wired by toolbox_exec.rs BecomeCopy during integration.
    #[allow(dead_code)]
    pub(crate) fn add_effect_with_condition(
        &mut self,
        creator: StackEntryId,
        target: ObjectId,
        condition_object: Option<ObjectId>,
        parts: ResolvedParts,
        duration: ResolvedDuration,
    ) -> Result<ResolvedContinuousEffect, CharacteristicsError> {
        self.add_effect_for_objects_with_condition(
            creator,
            BTreeSet::from([target]),
            condition_object,
            parts,
            duration,
        )
    }

    pub(crate) fn add_effect_for_objects(
        &mut self,
        creator: StackEntryId,
        affected: BTreeSet<ObjectId>,
        parts: ResolvedParts,
        duration: ResolvedDuration,
    ) -> Result<ResolvedContinuousEffect, CharacteristicsError> {
        self.add_effect_for_objects_with_condition(creator, affected, None, parts, duration)
    }

    pub(crate) fn add_effect_for_objects_with_condition(
        &mut self,
        creator: StackEntryId,
        affected: BTreeSet<ObjectId>,
        condition_object: Option<ObjectId>,
        mut parts: ResolvedParts,
        duration: ResolvedDuration,
    ) -> Result<ResolvedContinuousEffect, CharacteristicsError> {
        parts
            .validate()
            .map_err(CharacteristicsError::InvalidParts)?;
        parts.0.sort_by_key(ResolvedPart::bucket);
        let next_effect = self
            .next_effect
            .checked_add(1)
            .ok_or(CharacteristicsError::EffectIdentityExhausted)?;
        let next_timestamp = self
            .next_timestamp
            .checked_add(1)
            .ok_or(CharacteristicsError::TimestampExhausted)?;
        let id = ContinuousEffectId(self.next_effect);
        let effect = ResolvedContinuousEffect {
            id,
            timestamp: CharacteristicTimestamp(self.next_timestamp),
            creator,
            affected,
            perpetual_cards: BTreeSet::new(),
            parts,
            duration,
            condition_object,
            related_player: None,
            trigger_subject: None,
            creator_controller: None,
        };
        self.resolved.insert(id, effect.clone());
        self.next_effect = next_effect;
        self.next_timestamp = next_timestamp;
        Ok(effect)
    }
    pub(crate) fn set_effect_trigger_context(
        &mut self,
        id: ContinuousEffectId,
        related_player: Option<SeatId>,
        trigger_subject: Option<ObjectId>,
    ) {
        if let Some(effect) = self.resolved.get_mut(&id) {
            effect.related_player = related_player;
            effect.trigger_subject = trigger_subject;
        }
    }

    pub(crate) fn set_effect_creator_controller(
        &mut self,
        id: ContinuousEffectId,
        controller: SeatId,
    ) {
        if let Some(effect) = self.resolved.get_mut(&id) {
            effect.creator_controller = Some(controller);
        }
    }

    /// Bind physical `CardId`s to a perpetual continuous effect so it persists across zone changes.
    pub(crate) fn set_effect_perpetual_cards(
        &mut self,
        id: ContinuousEffectId,
        cards: BTreeSet<CardId>,
    ) {
        if let Some(effect) = self.resolved.get_mut(&id) {
            effect.perpetual_cards = cards;
        }
    }

    /// Record that `source`'s ransom was paid, ending any `UntilSourceLeavesOrRansomPaid` effect.
    pub fn mark_ransom_paid(&mut self, source: ObjectId) {
        self.ransom_paid_sources.insert(source);
    }

    /// Expire `UntilNextCast` continuous effects whose affected object or card identity matches the cast spell.
    pub(crate) fn expire_until_next_cast(
        &mut self,
        spell: ObjectId,
        card_id: Option<CardId>,
        cards: &GameObjects,
    ) {
        self.resolved.retain(|_, effect| {
            if !matches!(
                effect.duration,
                ResolvedDuration::WhileBound(ResolvedBoundDuration::UntilNextCast)
            ) {
                return true;
            }
            let matches_obj = effect.affected.contains(&spell);
            let matches_card = card_id.is_some_and(|cid| {
                effect.perpetual_cards.contains(&cid)
                    || effect
                        .affected
                        .iter()
                        .any(|&o| cards.get(o).and_then(|c| c.card_id()) == Some(cid))
            });
            !(matches_obj || matches_card)
        });
    }

    pub(crate) fn effect_creator_controller(&self, id: ContinuousEffectId) -> Option<SeatId> {
        self.resolved
            .get(&id)
            .and_then(|effect| effect.creator_controller)
    }
    pub(crate) fn take_plus_one_counter(
        &mut self,
        target: ObjectId,
    ) -> Result<(), CharacteristicsError> {
        self.take_power_toughness_counters(
            target,
            &PowerToughnessCounters {
                plus_one: 1.into(),
                minus_one: 0.into(),
            },
        )?;
        Ok(())
    }
    pub(crate) fn take_power_toughness_counters(
        &mut self,
        target: ObjectId,
        removed: &PowerToughnessCounters,
    ) -> Result<PowerToughnessCounters, CharacteristicsError> {
        let current = self
            .counters
            .get_mut(&target)
            .ok_or(CharacteristicsError::InvalidCounterPlacement)?;
        if !removed.valid_placement()
            || removed.plus_one > current.plus_one
            || removed.minus_one > current.minus_one
        {
            return Err(CharacteristicsError::InvalidCounterPlacement);
        }
        current.plus_one = current.plus_one.minus(&removed.plus_one);
        current.minus_one = current.minus_one.minus(&removed.minus_one);
        let after = current.clone();
        if after == PowerToughnessCounters::default() {
            self.counters.remove(&target);
        }
        Ok(after)
    }
    pub(crate) fn place_counters(
        &mut self,
        target: ObjectId,
        placement: &PowerToughnessCounters,
    ) -> Result<(), CharacteristicsError> {
        if !placement.valid_placement() {
            return Err(CharacteristicsError::InvalidCounterPlacement);
        }
        let current = self.counters.entry(target).or_default();
        current.plus_one = current.plus_one.plus(&placement.plus_one);
        current.minus_one = current.minus_one.plus(&placement.minus_one);
        Ok(())
    }
    pub(crate) fn counters(&self, object: ObjectId) -> PowerToughnessCounters {
        self.counters.get(&object).cloned().unwrap_or_default()
    }
    pub(crate) fn clear_pt_counters(&mut self, object: ObjectId, plus_one: bool) {
        if let Some(entry) = self.counters.get_mut(&object) {
            if plus_one {
                entry.plus_one = 0.into();
            } else {
                entry.minus_one = 0.into();
            }
        }
    }
    pub(crate) fn add_pt_counters(
        &mut self,
        object: ObjectId,
        plus_one: bool,
        count: &RulesInteger,
    ) {
        let entry = self.counters.entry(object).or_default();
        if plus_one {
            entry.plus_one = entry.plus_one.plus(count);
        } else {
            entry.minus_one = entry.minus_one.plus(count);
        }
    }
    pub(crate) fn next_effect_sequence(&self) -> u64 {
        self.next_effect
    }
    pub(crate) fn next_timestamp_sequence(&self) -> u64 {
        self.next_timestamp
    }

    /// Command-zone schemes survive a game restart. Rebuild this index
    /// before evaluating either the initial or restarted game.
    pub(crate) fn initialize_schemes(&mut self, state: &crate::variants::ArchenemyState) {
        self.active_ongoing_schemes = Some(BTreeMap::new());
        for scheme in state.ongoing_schemes() {
            self.activate_scheme(scheme.object_id);
        }
    }

    /// Each ongoing scheme receives a new timestamp as it is turned face up.
    pub(crate) fn activate_scheme(&mut self, object: ObjectId) {
        let timestamp = self.allocate_timestamp();
        if let Some(active) = &mut self.active_ongoing_schemes {
            active.insert(object, timestamp);
        }
    }

    pub(crate) fn allocate_timestamp(&mut self) -> CharacteristicTimestamp {
        let ts = CharacteristicTimestamp(self.next_timestamp);
        self.next_timestamp = self.next_timestamp.saturating_add(1);
        ts
    }

    pub(crate) fn record_ability_sticker(
        &mut self,
        object: ObjectId,
        row: crate::program::StickerAbilityRow,
    ) -> Result<(), CharacteristicsError> {
        let next = self
            .next_timestamp
            .checked_add(1)
            .ok_or(CharacteristicsError::TimestampExhausted)?;
        let ts = CharacteristicTimestamp(self.next_timestamp);
        self.next_timestamp = next;
        self.ability_stickers
            .entry(object)
            .or_default()
            .push((ts, row));
        Ok(())
    }

    pub(crate) fn record_pt_sticker(
        &mut self,
        object: ObjectId,
        pt: crate::program::StickerPtRow,
    ) -> Result<(), CharacteristicsError> {
        let next = self
            .next_timestamp
            .checked_add(1)
            .ok_or(CharacteristicsError::TimestampExhausted)?;
        let ts = CharacteristicTimestamp(self.next_timestamp);
        self.next_timestamp = next;
        self.pt_stickers.entry(object).or_default().push((ts, pt));
        Ok(())
    }
    /// Stored die roll results `(sides, value)` attached to `object`.
    #[must_use]
    pub fn stored_die_results(&self, object: ObjectId) -> &[(u16, u16)] {
        self.stored_die_results
            .get(&object)
            .map_or(&[], Vec::as_slice)
    }
    /// Append rolled `(sides, value)` results onto `object`.
    pub(crate) fn store_die_results(&mut self, object: ObjectId, sides: u16, results: &[u16]) {
        let entry = self.stored_die_results.entry(object).or_default();
        for &val in results {
            entry.push((sides, val));
        }
    }
    /// Clear all stored die roll results on `object`.
    pub(crate) fn clear_stored_die_results(&mut self, object: ObjectId) {
        self.stored_die_results.remove(&object);
    }
    /// Transfer any stored die roll results placed during `as_enters_body` from the pre-entry
    /// stack/source object ID to the newly entered battlefield permanent ID.
    pub(crate) fn transfer_stored_die_results(&mut self, from: ObjectId, to: ObjectId) {
        if let Some(results) = self.stored_die_results.remove(&from) {
            self.stored_die_results
                .entry(to)
                .or_default()
                .extend(results);
        }
    }
    /// Remove (uninstall) one stored die roll result from `object` (matching `value` when `Some(v)`,
    /// or the first stored result when `None`), returning the removed `(sides, value)` pair.
    pub(crate) fn remove_stored_die_result(
        &mut self,
        object: ObjectId,
        value: Option<u16>,
    ) -> Option<(u16, u16)> {
        let vec = self.stored_die_results.get_mut(&object)?;
        let pos = match value {
            Some(target) => vec.iter().position(|&(_, v)| v == target)?,
            None => {
                if vec.is_empty() {
                    return None;
                }
                0
            }
        };
        let removed = vec.remove(pos);
        if vec.is_empty() {
            self.stored_die_results.remove(&object);
        }
        Some(removed)
    }
    /// Effective expansion symbol override for `object` (checking EOT override before permanent).
    #[must_use]
    pub fn effective_expansion_symbol(&self, object: ObjectId) -> Option<&str> {
        self.eot_expansion_symbol_overrides
            .get(&object)
            .or_else(|| self.permanent_expansion_symbol_overrides.get(&object))
            .map(String::as_str)
    }
    /// Effective named-card copy override for `object` (checking EOT override before permanent).
    #[must_use]
    pub fn effective_named_card_copy(&self, object: ObjectId) -> Option<&str> {
        self.eot_named_card_copy_overrides
            .get(&object)
            .or_else(|| self.named_card_copy_overrides.get(&object))
            .map(String::as_str)
    }
    /// Replace the stored die roll value at `index` on `object` in place, preserving its die size.
    pub(crate) fn replace_stored_die_result(&mut self, object: ObjectId, index: usize, value: u16) {
        if let Some(slot) = self
            .stored_die_results
            .get_mut(&object)
            .and_then(|v| v.get_mut(index))
        {
            slot.1 = value;
        }
    }
    /// Greatest number of stored die results on `object` sharing the same numeric value (0 if none).
    #[must_use]
    pub fn greatest_stored_die_result_mode(&self, object: ObjectId) -> usize {
        let Some(results) = self.stored_die_results.get(&object) else {
            return 0;
        };
        let mut counts: BTreeMap<u16, usize> = BTreeMap::new();
        let mut best: usize = 0;
        for &(_, val) in results {
            let entry = counts.entry(val).or_insert(0);
            *entry = entry.saturating_add(1);
            if *entry > best {
                best = *entry;
            }
        }
        best
    }
    /// Number of completed 3-in-a-row lines (rows, columns, diagonals) on a 3x3 B-I-N-G-O grid
    /// where bits `0..9` correspond to mana values `1..=9`.
    #[must_use]
    pub fn bingo_rows_completed(&self, object: ObjectId) -> u32 {
        let mask = self
            .bingo_marked_mana_values
            .get(&object)
            .copied()
            .unwrap_or(0);
        const LINES: [u16; 8] = [
            0b000_000_111, // 1-2-3
            0b000_111_000, // 4-5-6
            0b111_000_000, // 7-8-9
            0b001_001_001, // 1-4-7
            0b010_010_010, // 2-5-8
            0b100_100_100, // 3-6-9
            0b100_010_001, // 1-5-9
            0b001_010_100, // 3-5-7
        ];
        LINES.iter().filter(|&&line| (mask & line) == line).count() as u32
    }
    /// Entry-chosen freeform text (word, artist, watermark, etc.) stored for `object`.
    #[must_use]
    pub fn entry_chosen_text(&self, object: ObjectId) -> Option<&str> {
        self.entry_chosen_texts.get(&object).map(String::as_str)
    }
    /// Record an entry-chosen freeform text value for `object`.
    pub(crate) fn record_entry_chosen_text(&mut self, object: ObjectId, text: String) {
        self.entry_chosen_texts.insert(object, text);
    }
    pub(crate) fn object_timestamp(&self, object: ObjectId) -> Option<CharacteristicTimestamp> {
        self.object_timestamps.get(&object).copied()
    }
    /// Assign a strictly newer prospective timestamp to `object` if it does not yet have one
    /// (used for read-only CR 614.12 prospective battlefield layer evaluation).
    pub(crate) fn ensure_prospective_battlefield_timestamp(&mut self, object: ObjectId) {
        if let std::collections::btree_map::Entry::Vacant(slot) =
            self.object_timestamps.entry(object)
        {
            let ts = CharacteristicTimestamp(self.next_timestamp);
            self.next_timestamp = self.next_timestamp.saturating_add(1);
            slot.insert(ts);
        }
    }
    pub(crate) fn object_timestamps(
        &self,
    ) -> impl Iterator<Item = (ObjectId, CharacteristicTimestamp)> + '_ {
        self.object_timestamps
            .iter()
            .map(|(object, stamp)| (*object, *stamp))
    }
    pub(crate) fn effects(&self) -> impl Iterator<Item = &ResolvedContinuousEffect> {
        self.resolved.values()
    }
    pub(crate) fn effect(&self, id: ContinuousEffectId) -> Option<&ResolvedContinuousEffect> {
        self.resolved.get(&id)
    }
    /// CR 702.26d / 702.26f / 514.2: Compute the current Layer 2 controller of a phased-out
    /// permanent from active resolved control-changing effects (falling back to its default
    /// controller when temporary control effects like Threaten expire during cleanup).
    pub(crate) fn resolved_controller_for_phased_out(
        &self,
        object: ObjectId,
        default_controller: SeatId,
    ) -> SeatId {
        let mut latest: Option<(CharacteristicTimestamp, SeatId)> = None;
        for effect in self.resolved.values() {
            if !effect.affected.contains(&object) {
                continue;
            }
            for part in &effect.parts.0 {
                if let ResolvedPart::Control(seat) = part
                    && latest.is_none_or(|(ts, _)| effect.timestamp >= ts)
                {
                    latest = Some((effect.timestamp, *seat));
                }
            }
        }
        latest.map_or(default_controller, |(_, seat)| seat)
    }

    pub(crate) fn expire_departed_player_control(&mut self, players: &BTreeSet<SeatId>) {
        self.players_who_lost_game.extend(players.iter().copied());
        self.resolved.retain(|_, effect| {
            effect.parts.0.retain(|part| {
                !matches!(part, ResolvedPart::Control(controller) if players.contains(controller))
            });
            !effect.parts.0.is_empty()
        });
    }
    pub(crate) fn expire_at_cleanup(
        &mut self,
        active: crate::priority::SeatId,
        turn: u64,
    ) -> Vec<ContinuousEffectId> {
        self.expire_at_cleanup_excluding(&[active], turn, &BTreeSet::new())
    }

    pub(crate) fn expire_at_cleanup_excluding(
        &mut self,
        active_team: &[crate::priority::SeatId],
        turn: u64,
        suspended: &BTreeSet<ContinuousEffectId>,
    ) -> Vec<ContinuousEffectId> {
        self.player_color_protection.clear();
        for id in std::mem::take(&mut self.until_eot_entry_copies) {
            self.entry_copies.remove(&id);
        }
        self.ext
            .off_battlefield_transforms
            .retain(|t| !t.until_end_of_turn);
        for &seat in active_team {
            let active_attackers = self
                .attacking_creatures_this_turn
                .get(&seat)
                .cloned()
                .unwrap_or_default();
            self.attacked_during_controllers_last_turn
                .insert(seat, active_attackers);
        }
        let mut expired = Vec::new();
        self.resolved.retain(|&id, effect| {
            if !suspended.contains(&id)
                && effect
                    .duration
                    .expires_at_cleanup_for_team(active_team, turn)
            {
                expired.push(id);
                false
            } else {
                true
            }
        });
        self.temporary_statics
            .retain(|_, temp| !temp.duration.expires_at_cleanup_for_team(active_team, turn));
        expired
    }

    pub(crate) fn expire_at_end_of_combat(&mut self) -> Vec<ContinuousEffectId> {
        self.put_into_gy_this_combat.clear();
        self.combat_damage_dealt_to_players_this_combat.clear();
        self.damage_dealt_to_players_this_combat.clear();
        self.expire_effects_matching(ResolvedDuration::expires_at_end_of_combat)
    }

    /// Expire event-ended continuous effects that end when a player casts a matching spell (CR 611.2b).
    pub(crate) fn expire_on_spell_cast(
        &mut self,
        cast_types: crate::program::CardTypeMask,
    ) -> Vec<ContinuousEffectId> {
        self.expire_effects_matching(|duration| {
            matches!(
                duration,
                ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::UntilSpellCast { card_types }
                ) if card_types.is_empty() || cast_types.intersects(*card_types)
            )
        })
    }

    /// Expire event-ended continuous effects that end when any player rolls a specific die result (CR 611.2b).
    pub(crate) fn expire_on_die_roll(&mut self, result: u16) -> Vec<ContinuousEffectId> {
        self.expire_effects_matching(|duration| {
            matches!(
                duration,
                ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::UntilEndOfTurnOrDieRoll { value }
                ) if u16::from(*value) == result
            )
        })
    }

    /// Expire event-ended continuous effects that end when a player planeswalks (CR 901.14 / CR 611.2b).
    pub(crate) fn expire_on_planeswalk(&mut self) -> Vec<ContinuousEffectId> {
        self.expire_effects_matching(|duration| {
            matches!(
                duration,
                ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::UntilAPlayerPlaneswalks
                )
            )
        })
    }

    fn rotate_last_turn_history(&mut self) {
        self.attacked_objects_last_turn = self.attacked_objects_this_turn.clone();
        self.attacked_player_last_turn = self.attacked_player_this_turn.clone();
        self.dealt_noncombat_damage_last_turn =
            self.players_dealt_noncombat_damage_this_turn.clone();
        self.monarch_at_turn_start = self.monarch;
        self.empty_hand_at_turn_start.clear();
        self.entered_under_control_last_turn = self.permanents_entered_this_turn.clone();
        let mut active_last_turn = BTreeSet::new();
        for (&seat, &count) in &self.spells_cast_this_turn {
            if count > 0 {
                active_last_turn.insert(seat);
            }
        }
        for (&seat, records) in &self.cast_spells_this_turn {
            if !records.is_empty() {
                active_last_turn.insert(seat);
            }
        }
        for (&seat, &count) in &self.permanents_entered_this_turn {
            if count > 0 {
                active_last_turn.insert(seat);
            }
        }
        self.cast_spell_or_put_permanent_last_turn = active_last_turn;
    }

    pub(crate) fn clear_extra_turn_history(&mut self) {
        self.combat_phases_this_turn = 0;
        self.cards_entered_graveyard_this_turn.clear();
        self.counters_placed_on_creatures_this_turn.clear();
        self.lands_entered_this_turn.clear();
        self.nontoken_permanents_entered_this_turn.clear();
        self.dice_rolled_this_turn.clear();
        self.cards_revealed_this_turn.clear();
        self.tapped_permanent_this_turn.clear();
        self.tapped_nonland_this_turn.clear();
        self.coin_flips_this_turn.clear();
        self.other_spells_mv_this_turn.clear();
        self.attacked_battle_this_turn.clear();
        self.attacked_records_this_turn.clear();
        self.put_into_gy_this_turn.clear();
        self.put_into_gy_from_library_this_turn.clear();
        self.was_blocked_this_turn.clear();
        self.turned_face_up_this_turn.clear();
        self.started_turn_untapped.clear();
        self.enlisted_this_turn.clear();
        self.forced_attackers_this_turn.clear();
        self.could_attack_this_turn.clear();
        self.max_damage_dealt_by_single_source_this_turn = 0.into();
        self.players_entered_face_down_this_turn.clear();
        self.players_turned_face_up_this_turn.clear();
        self.fought_this_turn.clear();
        self.milled_this_turn.clear();
        self.surveilled_this_turn.clear();
        self.counters_put_on_objects_this_turn.clear();
        self.crewed_by_this_turn.clear();
        self.saddled_by_this_turn.clear();
        self.tapped_land_for_mana_this_turn.clear();
        self.last_mana_produced_by_source.clear();
        self.controlled_continuously_since_turn_start =
            self.object_timestamps.keys().copied().collect();
        self.came_under_control_this_turn.clear();
        self.activated_this_turn.clear();
        self.dealt_combat_damage_this_turn.clear();
        self.creatures_left_bf_this_turn.clear();
        self.opponents_creatures_exiled_this_turn.clear();
        self.spell_mana_spent_this_turn.clear();
        self.energy_paid_or_lost_this_turn.clear();
        self.damage_dealt_to_player_this_turn.clear();
        self.noncombat_damage_dealt_to_opponents_this_turn.clear();
        self.destroyed_by_controller_this_turn.clear();
        self.returned_to_hand_from_bf_this_turn.clear();
        self.attacked_player_this_turn.clear();
        self.attacked_planeswalker_controller_this_turn.clear();
        self.players_attacked_this_step.clear();
        self.finish_current_combat();
        self.excess_damage_received_by_controller_this_turn.clear();
        self.searched_library_this_turn.clear();
        self.modal_choices_this_turn.clear();
        self.scried_or_surveilled_this_turn.clear();
        self.surveilled_players_this_turn.clear();
        self.attractions_visited_this_turn.clear();
        self.played_from_exile_this_turn.clear();
        self.tokens_created_records_this_turn.clear();
        self.spells_countered_by_opponent_records_this_turn.clear();
        self.times_tapped_this_turn.clear();
        self.times_counters_put_on_object_this_turn.clear();
        self.counters_put_by_kind_this_turn.clear();
        self.counters_put_by_controller_this_turn.clear();
        self.counters_removed_by_controller_this_turn.clear();
        self.regenerated_this_turn.clear();
        self.elemental_bends_this_turn.clear();
        self.times_attacked_this_turn.clear();
        self.dealt_damage_by_source_this_turn.clear();
        self.cycled_or_discarded_objects_this_turn.clear();
        self.declared_attackers_this_turn.clear();
        self.attacked_alone_this_turn.clear();
        self.greatest_damage_dealt_to_creature_this_turn = 0;
        self.permanent_entered_face_down_this_turn.clear();
        self.exhaust_activated_this_turn.clear();
        self.ventures_this_turn.clear();
        self.ability_added_mana_this_turn.clear();
        self.spells_countered_by_opponent_this_turn.clear();
        self.permanents_destroyed_by_opponent_this_turn.clear();
        self.ext.deleted_first_letter_counts.clear();
        self.ext.player_deleted_first_letter_counts.clear();
        self.ext.simultaneous_zones.clear();
        self.ext.text_number_adjustments.clear();
        self.creatures_left_graveyard_this_turn.clear();
        self.token_creations_this_turn.clear();
        self.activated_abilities_this_turn.clear();
        self.steps_begun_this_turn.clear();
        self.guess_or_pile_entries_this_turn.clear();
        self.dealt_combat_damage_objects_this_turn.clear();
        self.attacked_by_objects_this_turn.clear();
        self.blocked_by_this_turn.clear();
        self.turn_block_records.clear();
        self.put_into_gy_this_combat.clear();
        self.combat_damage_dealt_to_players_this_combat.clear();
        self.damage_dealt_to_players_this_combat.clear();
        self.last_cast_spell_colors = crate::program::ColorMask::EMPTY;
        // Keep game-scoped `dealt_damage_by_source_this_game`, `most_recent_spell_colors`,
        // `spells_cast_this_game`, `paradigm_resolved_names`, and `enduring_story_players`, as
        // well as the rotated `*_last_turn` / `*_at_turn_start` snapshots across turns.
    }

    /// Finalize the currently open combat phase and archive each attacker's directly attacked
    /// defending player under the combat owner's last-combat record.
    pub(crate) fn finish_current_combat(&mut self) {
        self.last_removed_blocker_assignments.clear();
        if let Some(owner) = self.current_combat_owner.take() {
            let attacked = std::mem::take(&mut self.current_combat_attacked_player_by_object);
            self.last_combat_attacked_player_by_controller
                .insert(owner, attacked);
        }
    }

    pub(crate) fn expire_at_turn_start(
        &mut self,
        active: crate::priority::SeatId,
        turn: u64,
    ) -> Vec<ContinuousEffectId> {
        if let Some(prev_active) = self.active_player_seat {
            self.players_dealt_combat_damage_since_last_turn
                .remove(&prev_active);
            self.spells_cast_since_last_turn_ended.remove(&prev_active);
            let players_attacked_by_prev: BTreeSet<SeatId> = self
                .attacked_player_this_turn
                .iter()
                .filter_map(|&(atk, def)| (atk == prev_active).then_some(def))
                .collect();
            self.attacked_player_during_own_last_turn
                .insert(prev_active, players_attacked_by_prev);
            let prev_cast_spell = self
                .spells_cast_this_turn
                .get(&prev_active)
                .copied()
                .unwrap_or(0)
                > 0
                || self
                    .cast_spells_this_turn
                    .get(&prev_active)
                    .is_some_and(|v| !v.is_empty());
            let prev_put_nontoken = self
                .nontoken_permanents_entered_this_turn
                .contains(&prev_active);
            let prev_put_any = self
                .permanents_entered_this_turn
                .get(&prev_active)
                .copied()
                .unwrap_or(0)
                > 0;
            if prev_cast_spell || prev_put_nontoken {
                self.cast_spell_or_nontoken_permanent_own_last_turn
                    .insert(prev_active);
            } else {
                self.cast_spell_or_nontoken_permanent_own_last_turn
                    .remove(&prev_active);
            }
            if prev_cast_spell || prev_put_any {
                self.cast_spell_or_permanent_own_last_turn
                    .insert(prev_active);
            } else {
                self.cast_spell_or_permanent_own_last_turn
                    .remove(&prev_active);
            }
        }
        self.current_turn_number = turn.max(1);
        self.active_player_seat = Some(active);
        if self.starting_player_seat.is_none() {
            self.starting_player_seat = Some(active);
        }
        self.spells_cast_with_mana_trait_this_turn.clear();
        self.next_cast_seq_this_turn = 0;
        self.foretold_this_turn.clear();
        self.rotate_last_turn_history();
        self.clear_extra_turn_history();
        self.expire_effects_matching(|duration| duration.expires_at_turn_start(active, turn))
    }

    pub(crate) fn expire_at_end_step_start(
        &mut self,
        active: crate::priority::SeatId,
    ) -> Vec<ContinuousEffectId> {
        self.expire_effects_matching(|duration| duration.expires_at_end_step_start(active))
    }

    // Wired by lifecycle_flow.rs step-entry expiry during integration.
    #[allow(dead_code)]
    pub(crate) fn expire_at_upkeep_start(
        &mut self,
        active: crate::priority::SeatId,
    ) -> Vec<ContinuousEffectId> {
        self.expire_effects_matching(|duration| duration.expires_at_upkeep_start(active))
    }

    pub(crate) fn expire_at_upkeep_end(
        &mut self,
        active: crate::priority::SeatId,
        current_turn: u64,
    ) -> Vec<ContinuousEffectId> {
        self.expire_effects_matching(|duration| {
            duration.expires_at_upkeep_end(active, current_turn)
        })
    }

    pub(crate) fn expire_at_skipped_turns(
        &mut self,
        skipped: &BTreeSet<SeatId>,
    ) -> Vec<ContinuousEffectId> {
        self.expire_effects_matching(|duration| {
            matches!(
                duration,
                ResolvedDuration::ThroughNextTurn { player, .. }
                    | ResolvedDuration::UntilPlayerNextTurn { player, .. }
                if skipped.contains(player)
            )
        })
    }

    /// Register a duration-scoped battlefield static ability (CR 611.2a).
    pub(crate) fn add_temporary_static(
        &mut self,
        controller: SeatId,
        source_object: Option<ObjectId>,
        duration: ResolvedDuration,
        ability: StaticContinuousAbility,
    ) -> Result<u64, CharacteristicsError> {
        self.add_temporary_static_locked(controller, source_object, duration, ability, None)
    }

    pub(crate) fn add_temporary_static_locked(
        &mut self,
        controller: SeatId,
        source_object: Option<ObjectId>,
        duration: ResolvedDuration,
        ability: StaticContinuousAbility,
        locked_objects: Option<BTreeSet<ObjectId>>,
    ) -> Result<u64, CharacteristicsError> {
        let timestamp = CharacteristicTimestamp(self.next_timestamp);
        let next_ts = self
            .next_timestamp
            .checked_add(1)
            .ok_or(CharacteristicsError::TimestampExhausted)?;
        self.next_timestamp = next_ts;
        self.add_temporary_static_with_timestamp(
            controller,
            source_object,
            timestamp,
            duration,
            ability,
            locked_objects,
        )
    }

    /// Install a temporary battlefield static ability, preserving `preferred_timestamp` when
    /// no active temporary static already owns it (CR 613.7 timestamp continuity when a
    /// permanent's continuous effect lingers after it leaves the battlefield).
    pub(crate) fn add_temporary_static_with_timestamp(
        &mut self,
        controller: SeatId,
        source_object: Option<ObjectId>,
        preferred_timestamp: CharacteristicTimestamp,
        duration: ResolvedDuration,
        ability: StaticContinuousAbility,
        locked_objects: Option<BTreeSet<ObjectId>>,
    ) -> Result<u64, CharacteristicsError> {
        let id = self.next_temp_static;
        let next_id = id
            .checked_add(1)
            .ok_or(CharacteristicsError::EffectIdentityExhausted)?;
        let timestamp = if self
            .temporary_statics
            .values()
            .any(|temp| temp.timestamp == preferred_timestamp)
        {
            let fresh = CharacteristicTimestamp(self.next_timestamp);
            self.next_timestamp = self
                .next_timestamp
                .checked_add(1)
                .ok_or(CharacteristicsError::TimestampExhausted)?;
            fresh
        } else {
            preferred_timestamp
        };
        self.next_temp_static = next_id;
        self.temporary_statics.insert(
            id,
            TemporaryBattlefieldStatic {
                id,
                controller,
                source_object,
                timestamp,
                duration,
                ability,
                locked_objects,
            },
        );
        Ok(id)
    }

    fn expire_effects_matching(
        &mut self,
        mut ends: impl FnMut(&ResolvedDuration) -> bool,
    ) -> Vec<ContinuousEffectId> {
        let mut expired = Vec::new();
        self.resolved.retain(|&id, effect| {
            let ended = ends(&effect.duration);
            if ended {
                expired.push(id);
            }
            !ended
        });
        self.temporary_statics
            .retain(|_, temp| !ends(&temp.duration));
        expired
    }

    /// Remove effects whose exact source left, phased out, untapped, changed controller,
    /// left its watched zone, or whose world-evaluable condition no longer holds.
    pub(crate) fn expire_source_control(
        &mut self,
        cards: &GameObjects,
        evaluated: &EvaluatedCharacteristics,
    ) -> Vec<ContinuousEffectId> {
        let mut expired = Vec::new();
        let has_while_condition = self
            .resolved
            .values()
            .any(|effect| matches!(effect.duration, ResolvedDuration::WhileCondition(_)))
            || self
                .temporary_statics
                .values()
                .any(|temp| matches!(temp.duration, ResolvedDuration::WhileCondition(_)));
        let mut resolved_cond_ok = BTreeMap::new();
        let mut temp_cond_ok = BTreeMap::new();
        if has_while_condition {
            let participants: Vec<SeatId> = cards
                .iter()
                .map(crate::object_identity::GameObject::owner)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let empty_programs = BTreeMap::new();
            let name_rules = spellwake_contracts::names::NameRules::literal_names();
            let eval_cond = |cond: &crate::program::ResolutionCondition,
                             source: ObjectId,
                             controller: SeatId,
                             related_player: Option<SeatId>,
                             trigger_subject: Option<ObjectId>|
             -> bool {
                let evaluable = if related_player.is_some() || trigger_subject.is_some() {
                    cond.left.is_trigger_world_evaluable()
                        && cond.right.is_trigger_world_evaluable()
                } else {
                    cond.is_world_evaluable()
                };
                if !evaluable || !world_eval::can_eval_in_characteristics_prune(cond) {
                    return true;
                }
                let ctx = world_eval::WorldEvalCtx {
                    active_player: controller,
                    step: None,
                    participants: &participants,
                    life: None,
                    combat: None,
                    cards,
                    programs: &empty_programs,
                    state: self,
                    objects: &evaluated.objects,
                    source,
                    controller,
                    name_rules: &name_rules,
                    trigger_subject,
                    related_player,
                    defending_player: None,
                    mana: None,
                };
                world_eval::eval_world_condition(&ctx, cond)
            };
            for (&id, effect) in &self.resolved {
                if let ResolvedDuration::WhileCondition(cond) = &effect.duration {
                    let source = effect
                        .condition_object
                        .or_else(|| effect.affected.iter().next().copied())
                        .unwrap_or(ObjectId::SENTINEL);
                    let controller = evaluated
                        .get(source)
                        .and_then(|o| o.controller)
                        .or_else(|| {
                            cards
                                .get(source)
                                .map(crate::object_identity::GameObject::owner)
                        })
                        .unwrap_or(SeatId(0));
                    resolved_cond_ok.insert(
                        id,
                        eval_cond(
                            cond,
                            source,
                            controller,
                            effect.related_player,
                            effect.trigger_subject,
                        ),
                    );
                }
            }
            for (&id, temp) in &self.temporary_statics {
                if let ResolvedDuration::WhileCondition(cond) = &temp.duration {
                    let source = temp.source_object.unwrap_or(ObjectId::SENTINEL);
                    temp_cond_ok.insert(id, eval_cond(cond, source, temp.controller, None, None));
                }
            }
        }
        let in_source_zone = |watch: ObjectId, zone: crate::program::SourceZoneFilter| -> bool {
            use crate::object_identity::ObjectZone;
            use crate::program::SourceZoneFilter;
            match zone {
                SourceZoneFilter::Battlefield | SourceZoneFilter::AnyBattlefield => {
                    cards.get(watch).is_some_and(|card| {
                        card.zone() == ObjectZone::Battlefield
                            && cards.phased_out_under(watch).is_none()
                    })
                }
                SourceZoneFilter::Exile
                | SourceZoneFilter::OpponentExile
                | SourceZoneFilter::LinkedExile => cards
                    .get(watch)
                    .is_some_and(|card| card.zone() == ObjectZone::Exile),
                SourceZoneFilter::Graveyard
                | SourceZoneFilter::OpponentGraveyard
                | SourceZoneFilter::AnyGraveyard
                | SourceZoneFilter::TargetPlayerGraveyard => cards
                    .get(watch)
                    .is_some_and(|card| matches!(card.zone(), ObjectZone::Graveyard(_))),
                SourceZoneFilter::Hand
                | SourceZoneFilter::OpponentHand
                | SourceZoneFilter::TargetPlayerHand => cards
                    .get(watch)
                    .is_some_and(|card| matches!(card.zone(), ObjectZone::Hand(_))),
                SourceZoneFilter::HandOrGraveyard => cards.get(watch).is_some_and(|card| {
                    matches!(card.zone(), ObjectZone::Hand(_) | ObjectZone::Graveyard(_))
                }),
                SourceZoneFilter::YourLibrary => cards
                    .get(watch)
                    .is_some_and(|card| matches!(card.zone(), ObjectZone::Library(_))),
                SourceZoneFilter::CommandZone => cards
                    .get(watch)
                    .is_some_and(|card| card.zone() == ObjectZone::Command),
                SourceZoneFilter::OutsideTheGame => cards
                    .get(watch)
                    .is_some_and(|card| matches!(card.zone(), ObjectZone::OutsideTheGame(_))),
                SourceZoneFilter::LastMoved => true,
            }
        };
        let still_ok = |duration: &ResolvedDuration,
                        fallback_watch: Option<ObjectId>,
                        cond_result: Option<bool>|
         -> bool {
            match duration {
                ResolvedDuration::WhileSourceControlled {
                    source,
                    controller,
                    epoch,
                } => {
                    cards.get(*source).is_some_and(|card| {
                        card.zone() == crate::object_identity::ObjectZone::Battlefield
                            && cards.phased_out_under(*source).is_none()
                            && card.control_epoch() == Some(*epoch)
                    }) && evaluated.get(*source).is_some_and(|object| {
                        object.controller == Some(*controller)
                            && object.zone == crate::object_identity::ObjectZone::Battlefield
                    })
                }
                ResolvedDuration::WhileSourceOnBattlefield { source } => {
                    cards.get(*source).is_some_and(|card| {
                        card.zone() == crate::object_identity::ObjectZone::Battlefield
                            && cards.phased_out_under(*source).is_none()
                    })
                }
                ResolvedDuration::WhileSourceTapped { source } => {
                    cards.get(*source).is_some_and(|card| {
                        card.zone() == crate::object_identity::ObjectZone::Battlefield
                            && cards.phased_out_under(*source).is_none()
                            && card.tapped() == Some(true)
                    })
                }
                ResolvedDuration::WhileSourceControlledAndTapped {
                    source,
                    controller,
                    epoch,
                } => {
                    cards.get(*source).is_some_and(|card| {
                        card.zone() == crate::object_identity::ObjectZone::Battlefield
                            && cards.phased_out_under(*source).is_none()
                            && card.control_epoch() == Some(*epoch)
                            && card.tapped() == Some(true)
                    }) && evaluated.get(*source).is_some_and(|object| {
                        object.controller == Some(*controller)
                            && object.zone == crate::object_identity::ObjectZone::Battlefield
                    })
                }
                ResolvedDuration::WhileObjectInZone { zone, watched } => watched
                    .or(fallback_watch)
                    .is_none_or(|watch| in_source_zone(watch, *zone)),
                ResolvedDuration::WhileCondition(_) => cond_result.unwrap_or(true),
                ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::WhilePlayerIsMonarch {
                        player: Some(seat),
                    },
                ) => self.monarch == Some(*seat),
                ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::WhileAttached {
                        attachment: Some(att),
                    }
                    | crate::characteristics::ResolvedBoundDuration::WhileSourceAttached {
                        source: Some(att),
                    },
                ) => cards.get(*att).is_some_and(|card| {
                    card.zone() == crate::object_identity::ObjectZone::Battlefield
                        && cards.phased_out_under(*att).is_none()
                }),
                ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::UntilSourceLeavesOrRansomPaid {
                        source: Some(att),
                    },
                ) => {
                    !self.ransom_paid_sources.contains(att)
                        && cards.get(*att).is_some_and(|card| {
                            card.zone() == crate::object_identity::ObjectZone::Battlefield
                                && cards.phased_out_under(*att).is_none()
                        })
                }
                _ => true,
            }
        };
        let target_still_ok = |duration: &ResolvedDuration, watch: ObjectId| -> bool {
            let on_bf = cards.get(watch).is_some_and(|card| {
                card.zone() == crate::object_identity::ObjectZone::Battlefield
                    && cards.phased_out_under(watch).is_none()
            });
            match duration {
                ResolvedDuration::WhileTargetHasCounter(kind) => {
                    on_bf
                        && evaluated
                            .get(watch)
                            .is_some_and(|obj| obj.present_counter_kinds.contains(kind))
                }
                ResolvedDuration::WhilePlayerHasCounter { player, counter } => {
                    player.is_some_and(|seat| match counter {
                        crate::effects::CounterKind::Experience => self
                            .experience
                            .get(&seat)
                            .is_some_and(RulesInteger::is_positive),
                        _ => self
                            .player_counters
                            .get(counter)
                            .and_then(|m| m.get(&seat))
                            .is_some_and(RulesInteger::is_positive),
                    })
                }
                ResolvedDuration::WhileTargetEnchanted => {
                    on_bf
                        && evaluated.objects.values().any(|att| {
                            att.zone == crate::object_identity::ObjectZone::Battlefield
                                && att.attached_to == Some(crate::targets::TargetRef::Object(watch))
                                && att.has_type(CardType::Enchantment)
                                && matches!(
                                    att.attachment_kind,
                                    Some(crate::attachment::AttachmentKind::Aura(_))
                                )
                        })
                }
                ResolvedDuration::WhileTargetHaunted => {
                    on_bf
                        && self
                            .haunting_target
                            .values()
                            .any(|&haunted| haunted == watch)
                }
                ResolvedDuration::WhileTargetTapped => {
                    on_bf
                        && cards
                            .get(watch)
                            .is_some_and(|card| card.tapped() == Some(true))
                }
                ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::WhileAttached {
                        attachment: Some(att),
                    }
                    | crate::characteristics::ResolvedBoundDuration::WhileSourceAttached {
                        source: Some(att),
                    },
                ) => {
                    on_bf
                        && evaluated.get(*att).is_some_and(|a| {
                            a.zone == crate::object_identity::ObjectZone::Battlefield
                                && a.attached_to == Some(crate::targets::TargetRef::Object(watch))
                        })
                }
                _ => true,
            }
        };
        self.resolved.retain(|id, effect| {
            let mut keep = still_ok(
                &effect.duration,
                effect.condition_object,
                resolved_cond_ok.get(id).copied(),
            );
            if keep && effect.duration.is_target_bound() {
                let cond_obj = effect.condition_object;
                effect
                    .affected
                    .retain(|&obj| target_still_ok(&effect.duration, cond_obj.unwrap_or(obj)));
                keep = !effect.affected.is_empty();
            }
            if !keep {
                expired.push(*id);
            }
            keep
        });
        self.temporary_statics.retain(|id, temp| {
            if !still_ok(
                &temp.duration,
                temp.source_object,
                temp_cond_ok.get(id).copied(),
            ) {
                return false;
            }
            if temp.duration.is_target_bound()
                && let Some(locked) = &mut temp.locked_objects
            {
                locked.retain(|&obj| target_still_ok(&temp.duration, obj));
                return !locked.is_empty();
            }
            true
        });
        expired
    }

    /// Compute from pre-check state and apply in the same SBA batch as death.
    pub(crate) fn counter_cancellations(&self) -> Vec<(ObjectId, PowerToughnessCounters)> {
        self.counters
            .iter()
            .filter(|(_, counts)| counts.plus_one.is_positive() && counts.minus_one.is_positive())
            .map(|(object, counts)| {
                let cancel = std::cmp::min(&counts.plus_one, &counts.minus_one);
                (
                    *object,
                    PowerToughnessCounters {
                        plus_one: counts.plus_one.minus(cancel),
                        minus_one: counts.minus_one.minus(cancel),
                    },
                )
            })
            .collect()
    }
    pub(crate) fn apply_counter_cancellations(
        &mut self,
        updates: Vec<(ObjectId, PowerToughnessCounters)>,
    ) {
        for (object, counts) in updates {
            if counts.plus_one.is_positive() || counts.minus_one.is_positive() {
                self.counters.insert(object, counts);
            } else {
                self.counters.remove(&object);
            }
        }
    }
    pub(crate) fn expire_suspend_haste(&mut self, cards: &GameObjects) -> bool {
        let mut removed = false;
        self.suspend_haste.retain(|object, (controller, effect)| {
            let keep = cards
                .get(*object)
                .is_some_and(|c| c.controller() == Some(*controller));
            if !keep && let Some(id) = effect {
                removed |= self.resolved.remove(id).is_some();
            }
            keep
        });
        removed
    }
    /// Return the combined color mask chosen as `object` entered (supports single-color and multi-color entry choices).
    #[must_use]
    pub(crate) fn entry_chosen_color_mask(&self, object: ObjectId) -> crate::program::ColorMask {
        if let Some(&mask) = self.entry_color_masks.get(&object) {
            return mask;
        }
        if let Some(&color) = self.entry_color_choices.get(&object) {
            return crate::program::ColorMask::from_color(color);
        }
        crate::program::ColorMask::EMPTY
    }

    pub(crate) fn migrate_counters(&mut self, old: ObjectId, new: ObjectId) {
        if let Some(pt) = self.counters.remove(&old) {
            self.counters.insert(new, pt);
        }
        for map in self.named_counters.values_mut() {
            if let Some(count) = map.remove(&old) {
                map.insert(new, count);
            }
        }
    }

    pub(crate) fn retain_battlefield(
        &mut self,
        live: &BTreeSet<ObjectId>,
        linked_counter_sources: &BTreeSet<ObjectId>,
        cards: &GameObjects,
    ) {
        let mut departing_with_counters: BTreeSet<ObjectId> = BTreeSet::new();
        for id in self
            .counters
            .keys()
            .chain(self.lore.keys())
            .chain(self.vow_counters.keys())
            .chain(self.corpse_counters.keys())
            .chain(self.blessing_counters.keys())
            .chain(self.hatchling_counters.keys())
            .chain(self.despair_counters.keys())
            .chain(self.indestructible_counters.keys())
            .chain(self.page_counters.keys())
            .chain(self.quest_counters.keys())
            .chain(self.verse_counters.keys())
            .chain(self.suspect_counters.keys())
            .chain(self.charge.keys())
            .chain(self.defense.keys())
            .chain(self.loyalty.keys())
            .chain(self.storage.keys())
            .chain(self.time_counters.keys())
            .chain(self.fade.keys())
            .chain(self.age.keys())
            .chain(self.named_counters.values().flat_map(|m| m.keys()))
        {
            if !live.contains(id) {
                departing_with_counters.insert(*id);
            }
        }
        for id in departing_with_counters {
            let snap = self.all_permanent_counters(id);
            if !snap.is_empty() {
                self.last_departed_counters.insert(id, snap);
            }
        }
        self.source_returned_permanent
            .retain(|src, _| live.contains(src));
        self.players_damaged_by_source
            .retain(|src, _| live.contains(src));
        self.combat_players_damaged_by_source
            .retain(|src, _| live.contains(src));
        self.entry_copies.retain(|id, _| live.contains(id));
        self.until_turned_face_down_entry_copies
            .retain(|id| live.contains(id));
        self.mutated_entry_faces
            .retain(|object, _| live.contains(object));
        self.mutated_copies
            .retain(|(object, id), _| live.contains(object) && self.resolved.contains_key(id));
        self.lore.retain(|id, _| live.contains(id));
        self.vow_counters.retain(|id, _| live.contains(id));
        self.vow_protected_players.retain(|id, _| live.contains(id));
        self.corpse_counters
            .retain(|object, _| live.contains(object));
        self.blessing_counters
            .retain(|object, _| live.contains(object));
        self.hatchling_counters
            .retain(|object, _| live.contains(object));
        self.despair_counters
            .retain(|object, _| live.contains(object));
        self.named_counters.retain(|_, counters| {
            counters.retain(|object, _| {
                live.contains(object) || linked_counter_sources.contains(object)
            });
            !counters.is_empty()
        });
        self.imprinted_cards
            .retain(|source, _| live.contains(source));
        self.ability_donors_in_exile
            .retain(|source, _| live.contains(source));
        self.linked_put_onto_battlefield
            .retain(|source, _| live.contains(source));
        self.chosen_entry_players
            .retain(|source, _| live.contains(source));
        self.entry_color_choices
            .retain(|source, _| live.contains(source));
        self.entry_color_masks
            .retain(|source, _| live.contains(source));
        self.entry_option_choices
            .retain(|source, _| live.contains(source));
        self.entry_chosen_card_types
            .retain(|source, _| live.contains(source));
        self.entry_player_option_choices
            .retain(|(source, _), _| live.contains(source));
        let active_schemes = self.active_ongoing_schemes.as_ref();
        self.entry_player_choices.retain(|source, _| {
            live.contains(source)
                || active_schemes.is_some_and(|schemes| schemes.contains_key(source))
        });
        self.indestructible_counters
            .retain(|object, _| live.contains(object));
        self.indestructible_grants
            .retain(|object, _| live.contains(object));
        self.keyword_counter_grants
            .retain(|(object, _), _| live.contains(object));
        self.page_counters.retain(|id, _| live.contains(id));
        self.quest_counters.retain(|id, _| live.contains(id));
        self.verse_counters.retain(|id, _| live.contains(id));
        self.suspect_counters.retain(|id, _| live.contains(id));
        self.charge.retain(|id, _| {
            live.contains(id)
                || cards
                    .get(*id)
                    .is_some_and(|obj| obj.zone() == ObjectZone::Stack)
        });
        self.storage.retain(|id, _| live.contains(id));
        self.defense.retain(|id, _| live.contains(id));
        self.battle_protectors.retain(|id, _| live.contains(id));
        self.loyalty.retain(|id, _| live.contains(id));
        self.loyalty_used.retain(|id, _| live.contains(id));
        self.extra_loyalty_used
            .retain(|(id, _), _| live.contains(id));
        self.fade.retain(|id, _| live.contains(id));
        self.age.retain(|id, _| live.contains(id));
        self.renowned.retain(|id| live.contains(id));
        self.named_card_copy_overrides
            .retain(|id, _| cards.get(*id).is_some());
        self.eot_named_card_copy_overrides
            .retain(|id, _| cards.get(*id).is_some());
        self.resolved.retain(|_, effect| {
            let is_copy = matches!(effect.parts.0.as_slice(), [ResolvedPart::Copy(_)]);
            let allows_graveyard = effect.parts.0.iter().any(|part| {
                matches!(
                    part,
                    ResolvedPart::GrantActivated(ab)
                        | ResolvedPart::GrantActivatedRestricted { ability: ab, .. }
                        if matches!(
                            ab.source_cost,
                            crate::activated::SourceCost::Exile {
                                from_graveyard: true,
                                ..
                            }
                        )
                )
            });
            let allows_exile = effect.parts.0.iter().any(|part| {
                matches!(
                    part,
                    ResolvedPart::GrantActivatedRestricted {
                        restriction: Some(r),
                        ..
                    } if r.is_only_from_exile()
                )
            });
            let allows_stack = effect.parts.allows_stack();
            if effect.duration == ResolvedDuration::Perpetually
                && !effect.perpetual_cards.is_empty()
            {
                return true;
            }
            if matches!(
                effect.duration,
                ResolvedDuration::WhileBound(
                    crate::characteristics::ResolvedBoundDuration::UntilNextCast
                )
            ) {
                return true;
            }
            if !allows_graveyard {
                effect.affected.retain(|object| {
                    live.contains(object)
                        || (is_copy
                            && cards.get(*object).is_some_and(|c| {
                                matches!(c.zone(), ObjectZone::Hand(_) | ObjectZone::Stack)
                            }))
                        || (allows_stack
                            && cards
                                .get(*object)
                                .is_some_and(|c| c.zone() == ObjectZone::Stack))
                        || (allows_exile
                            && cards
                                .get(*object)
                                .is_some_and(|c| c.zone() == ObjectZone::Exile))
                });
            }
            !effect.affected.is_empty()
        });
        self.attachments.retain(|source, host| {
            live.contains(source)
                && match host {
                    crate::targets::TargetRef::Object(object) => {
                        live.contains(object)
                            || cards
                                .get(*object)
                                .is_some_and(|card| matches!(card.zone(), ObjectZone::Graveyard(_)))
                    }
                    crate::targets::TargetRef::Player(_) => true,
                    crate::targets::TargetRef::Stack(_) => false,
                }
        });
        self.bestowed_auras.retain(|source, id| {
            if self.attachments.contains_key(source) {
                true
            } else {
                self.resolved.remove(id);
                false
            }
        });
        self.reconfigure_effects.retain(|source, id| {
            if self.attachments.contains_key(source) {
                true
            } else {
                self.resolved.remove(id);
                false
            }
        });
        self.end_step_casts
            .retain(|object, _| live.contains(object));
        self.turn_face_up_before_events
            .retain(|object, _| live.contains(object));
        self.cast_summaries.retain(|object, _| {
            live.contains(object) || self.entered_objects_this_turn.contains(object)
        });
        self.kicked.retain(|object| live.contains(object));
        self.evoked.retain(|object| live.contains(object));
        self.entered_from_graveyard
            .retain(|object| live.contains(object));
        self.entered_from_graveyard_objects
            .retain(|object| live.contains(object));
        self.entered_from_exile_objects
            .retain(|object| live.contains(object));
        self.attacked_or_blocked_since_last_upkeep
            .retain(|object| live.contains(object));
        let keep_entry_state =
            |object: &ObjectId| live.contains(object) || cards.get(*object).is_some();
        self.entry_chosen_numbers
            .retain(|object, _| keep_entry_state(object));
        self.entry_sacrificed_counts
            .retain(|object, _| keep_entry_state(object));
        self.entry_chosen_permanents.retain(|source, chosen| {
            keep_entry_state(source)
                && (live.contains(chosen)
                    || cards
                        .get(*chosen)
                        .is_some_and(|c| c.zone() == ObjectZone::Exile))
        });
        self.phased_out_by_source
            .retain(|source, _| live.contains(source));
        self.entry_chosen_permanent_snapshots
            .retain(|source, _| keep_entry_state(source));
        self.entry_planeswalker_types
            .retain(|source, _| keep_entry_state(source));
        self.entry_land_types
            .retain(|source, _| keep_entry_state(source));
        self.devoured_counts
            .retain(|object, _| live.contains(object));
        self.paid_alternative_objects
            .retain(|object| live.contains(object));
        self.impending_paid.retain(|object| live.contains(object));
        // Payment belongs to the spell until resolution transfers it to the entering permanent.
        self.emerge_sacrificed_pt.retain(|object, _| {
            live.contains(object)
                || cards
                    .get(*object)
                    .is_some_and(|card| card.zone() == ObjectZone::Stack)
        });
        self.saddled.retain(|object| live.contains(object));
        self.ring_bearer.retain(|_, object| live.contains(object));
        self.unlocked_doors
            .retain(|object, _| live.contains(object));
        self.monstrous.retain(|object| live.contains(object));
        self.harnessed.retain(|object| live.contains(object));
        self.motivated.retain(|object| live.contains(object));
        self.monstrous_x.retain(|object, _| live.contains(object));
        self.exerted_objects_this_turn
            .retain(|object| live.contains(object));
        self.exhausted
            .retain(|(object, _, _, _)| live.contains(object));
        self.power_up_activations
            .retain(|(object, _, _, _), _| live.contains(object));
        self.counters
            .retain(|object, _| live.contains(object) || linked_counter_sources.contains(object));
        self.controlled_continuously_since_turn_start
            .retain(|object| live.contains(object));
        self.object_timestamps
            .retain(|object, _| live.contains(object));
        // World departures remain until the actual publisher reconciles history
        // and records Lost; ordinary battlefield pruning cannot erase that fact.
    }

    // Turn-history, game-history, and event-snapshot helpers wired by integration hooks.
    #[allow(dead_code)]
    pub(crate) fn record_card_discarded(&mut self, seat: SeatId, count: u16) {
        let entry = self.cards_discarded_this_turn.entry(seat).or_insert(0);
        *entry = entry.saturating_add(count);
    }

    #[must_use]
    pub(crate) fn cards_discarded_by(&self, seat: SeatId) -> u16 {
        self.cards_discarded_this_turn
            .get(&seat)
            .copied()
            .unwrap_or(0)
    }

    #[allow(dead_code)]
    pub(crate) fn record_attacked_player(&mut self, attacker: SeatId, defender: SeatId) {
        self.attacked_player_this_turn.insert((attacker, defender));
        self.attacked_this_turn_players.insert(attacker);
    }

    #[allow(dead_code)]
    pub(crate) fn record_attacked_planeswalker_controller(
        &mut self,
        attacker: SeatId,
        defender: SeatId,
    ) {
        self.attacked_planeswalker_controller_this_turn
            .insert((attacker, defender));
        self.attacked_this_turn_players.insert(attacker);
    }

    #[must_use]
    pub(crate) fn player_attacked_controller_this_turn(
        &self,
        attacker: SeatId,
        defender: SeatId,
        include_planeswalkers: bool,
    ) -> bool {
        self.attacked_player_this_turn
            .contains(&(attacker, defender))
            || (include_planeswalkers
                && self
                    .attacked_planeswalker_controller_this_turn
                    .contains(&(attacker, defender)))
    }

    #[must_use]
    pub(crate) fn player_attacked_controller_last_turn(
        &self,
        attacker: SeatId,
        defender: SeatId,
    ) -> bool {
        self.attacked_player_last_turn
            .contains(&(attacker, defender))
    }

    #[allow(dead_code)]
    #[must_use]
    pub(crate) fn players_attacked_this_turn_count(&self, attacker: SeatId) -> usize {
        self.attacked_player_this_turn
            .iter()
            .filter(|&&(a, _)| a == attacker)
            .count()
    }

    #[must_use]
    pub(crate) fn player_dealt_noncombat_damage_last_turn(&self, seat: SeatId) -> bool {
        self.dealt_noncombat_damage_last_turn.contains(&seat)
    }

    #[allow(dead_code)]
    pub(crate) fn set_empty_hand_at_turn_start(&mut self, seats: BTreeSet<SeatId>) {
        self.empty_hand_at_turn_start = seats;
    }

    #[allow(dead_code)]
    pub(crate) fn record_empty_hand_at_turn_start(&mut self, seat: SeatId) {
        self.empty_hand_at_turn_start.insert(seat);
    }

    #[must_use]
    pub(crate) fn had_empty_hand_at_turn_start(&self, seat: SeatId) -> bool {
        self.empty_hand_at_turn_start.contains(&seat)
    }

    #[allow(dead_code)]
    pub(crate) fn record_spell_cast_this_game(&mut self, colors: crate::program::ColorMask) {
        self.spells_cast_this_game = self.spells_cast_this_game.saturating_add(1);
        self.last_cast_spell_colors = colors;
    }

    #[allow(dead_code)]
    pub(crate) fn record_last_cast_spell_colors(&mut self, colors: crate::program::ColorMask) {
        self.last_cast_spell_colors = colors;
    }

    #[must_use]
    pub(crate) fn last_cast_spell_colors(&self) -> crate::program::ColorMask {
        self.last_cast_spell_colors
    }

    #[allow(dead_code)]
    #[must_use]
    pub(crate) fn spells_cast_this_game(&self) -> u32 {
        self.spells_cast_this_game
    }

    #[allow(dead_code)]
    pub(crate) fn record_searched_library(&mut self, seat: SeatId) {
        self.searched_library_this_turn.insert(seat);
    }

    #[must_use]
    pub(crate) fn opponent_searched_library_this_turn(&self, controller: SeatId) -> bool {
        self.searched_library_this_turn
            .iter()
            .any(|&seat| !crate::variants::are_teammates(&self.seat_teams, controller, seat))
    }

    #[allow(dead_code)]
    pub(crate) fn record_scried_or_surveilled(&mut self, seat: SeatId) {
        self.scried_or_surveilled_this_turn.insert(seat);
    }

    #[must_use]
    pub(crate) fn scried_or_surveilled_this_turn(&self, seat: SeatId) -> bool {
        self.scried_or_surveilled_this_turn.contains(&seat)
    }

    #[must_use]
    pub(crate) fn was_monarch_at_turn_start(&self, seat: SeatId) -> bool {
        self.monarch_at_turn_start == Some(seat)
    }

    /// Extract any resolved continuous effects affecting `from` so they can be re-attached
    /// to the newly created battlefield permanent after `complete_at_cut` (e.g. Dracoplasm as-enters).
    pub(crate) fn take_resolved_effects_for_object(
        &mut self,
        from: ObjectId,
    ) -> Vec<(ResolvedParts, ResolvedDuration)> {
        let mut out = Vec::new();
        self.resolved.retain(|_, effect| {
            if effect.affected.remove(&from) {
                out.push((effect.parts.clone(), effect.duration.clone()));
            }
            !effect.affected.is_empty()
        });
        out
    }

    /// Remap resolved continuous effects targeting `from` onto `to` in-place (preserving
    /// timestamps and ordering) when an as-enters permanent moves from stack to battlefield
    /// so Layer 3/4/6/7 as-enters effects are already active before ETB triggers fire (CR 614.1c).
    pub(crate) fn remap_resolved_effects_object(&mut self, from: ObjectId, to: ObjectId) {
        for effect in self.resolved.values_mut() {
            if effect.affected.remove(&from) {
                effect.affected.insert(to);
            }
        }
    }

    #[must_use]
    pub(crate) fn has_enduring_story(&self, seat: SeatId) -> bool {
        self.enduring_story_players.contains(&seat)
    }

    pub(crate) fn grant_enduring_story(&mut self, seat: SeatId) -> bool {
        self.enduring_story_players.insert(seat)
    }

    #[allow(dead_code)]
    pub(crate) fn record_crewed_this_turn(&mut self, vehicle: ObjectId, crewer: ObjectId) {
        self.crewed_by_this_turn
            .entry(vehicle)
            .or_default()
            .insert(crewer);
    }

    #[allow(dead_code)]
    #[must_use]
    pub(crate) fn crewers_this_turn(&self, vehicle: ObjectId) -> Option<&BTreeSet<ObjectId>> {
        self.crewed_by_this_turn.get(&vehicle)
    }

    #[allow(dead_code)]
    pub(crate) fn record_tapped_this_turn(&mut self, object: ObjectId) {
        let entry = self.times_tapped_this_turn.entry(object).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    #[must_use]
    pub(crate) fn times_tapped_this_turn(&self, object: ObjectId) -> u16 {
        self.times_tapped_this_turn
            .get(&object)
            .copied()
            .unwrap_or(0)
    }

    pub(crate) fn record_counters_put_on_object(
        &mut self,
        object: ObjectId,
        kind: crate::effects::CounterKind,
        amount: u16,
        actor: Option<SeatId>,
    ) {
        if amount == 0 {
            return;
        }
        self.counters_put_on_objects_this_turn.insert(object);
        let events = self
            .times_counters_put_on_object_this_turn
            .entry(object)
            .or_insert(0);
        *events = events.saturating_add(1);
        let by_kind = self
            .counters_put_by_kind_this_turn
            .entry((object, kind))
            .or_insert(0);
        *by_kind = by_kind.saturating_add(amount);
        if let Some(seat) = actor {
            let by_ctrl = self
                .counters_put_by_controller_this_turn
                .entry((object, seat, kind))
                .or_insert(0);
            *by_ctrl = by_ctrl.saturating_add(amount);
        }
    }

    #[must_use]
    pub(crate) fn times_counters_put_on_object_this_turn(&self, object: ObjectId) -> u16 {
        self.times_counters_put_on_object_this_turn
            .get(&object)
            .copied()
            .unwrap_or(0)
    }

    #[allow(dead_code)]
    #[must_use]
    pub(crate) fn counters_put_by_kind_this_turn(
        &self,
        object: ObjectId,
        kind: crate::effects::CounterKind,
    ) -> u16 {
        self.counters_put_by_kind_this_turn
            .get(&(object, kind))
            .copied()
            .unwrap_or(0)
    }

    #[must_use]
    pub(crate) fn counter_kind_added_this_turn(
        &self,
        object: ObjectId,
        kind: crate::effects::CounterKind,
    ) -> bool {
        self.counters_put_by_kind_this_turn
            .get(&(object, kind))
            .copied()
            .unwrap_or(0)
            > 0
    }

    #[allow(dead_code)]
    pub(crate) fn record_regenerated_this_turn(&mut self, object: ObjectId) {
        let entry = self.regenerated_this_turn.entry(object).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    #[must_use]
    pub(crate) fn regenerated_this_turn(&self, object: ObjectId) -> u16 {
        self.regenerated_this_turn
            .get(&object)
            .copied()
            .unwrap_or(0)
    }

    #[allow(dead_code)]
    pub(crate) fn record_object_attacked_this_turn(&mut self, object: ObjectId) {
        self.attacked_objects_this_turn.insert(object);
        let entry = self.times_attacked_this_turn.entry(object).or_insert(0);
        *entry = entry.saturating_add(1);
    }

    #[must_use]
    pub(crate) fn intensity_for(
        &self,
        origin: &crate::object_identity::ObjectOrigin,
        object_id: ObjectId,
        starting_intensity: u32,
    ) -> u32 {
        match origin {
            crate::object_identity::ObjectOrigin::Card(card_id) => self
                .card_intensity
                .get(card_id)
                .copied()
                .unwrap_or(starting_intensity),
            crate::object_identity::ObjectOrigin::Token { .. }
            | crate::object_identity::ObjectOrigin::PermanentSpellCopy { .. }
            | crate::object_identity::ObjectOrigin::SpellCopy { .. } => self
                .token_intensity
                .get(&object_id)
                .copied()
                .unwrap_or(starting_intensity),
        }
    }

    #[must_use]
    pub(crate) fn times_attacked_this_turn(&self, object: ObjectId) -> u16 {
        self.times_attacked_this_turn
            .get(&object)
            .copied()
            .unwrap_or(0)
    }

    #[must_use]
    pub(crate) fn attacked_last_turn(&self, object: ObjectId) -> bool {
        self.attacked_objects_last_turn.contains(&object)
    }

    #[allow(dead_code)]
    pub(crate) fn record_damage_dealt_by_source_this_turn(
        &mut self,
        source: ObjectId,
        target: ObjectId,
    ) {
        self.dealt_damage_by_source_this_turn
            .entry(source)
            .or_default()
            .insert(target);
    }

    #[must_use]
    pub(crate) fn damaged_by_source_this_turn(&self, source: ObjectId, target: ObjectId) -> bool {
        self.dealt_damage_by_source_this_turn
            .get(&source)
            .is_some_and(|targets| targets.contains(&target))
            || self
                .creature_damage_pairs
                .as_ref()
                .is_some_and(|pairs| pairs.contains(&(source, target)))
    }

    /// Record that `source` dealt positive damage to `player` while on the battlefield.
    pub(crate) fn record_player_damaged_by_source(
        &mut self,
        source: ObjectId,
        player: SeatId,
        combat: bool,
    ) {
        self.players_damaged_by_source
            .entry(source)
            .or_default()
            .insert(player);
        if combat {
            self.combat_players_damaged_by_source
                .entry(source)
                .or_default()
                .insert(player);
        }
    }

    /// Return whether `source` previously dealt positive damage to `player` (CR 400.7).
    #[must_use]
    pub(crate) fn player_damaged_by_source_previously(
        &self,
        source: ObjectId,
        player: SeatId,
        combat_only: bool,
    ) -> bool {
        let map = if combat_only {
            &self.combat_players_damaged_by_source
        } else {
            &self.players_damaged_by_source
        };
        map.get(&source)
            .is_some_and(|players| players.contains(&player))
    }

    #[allow(dead_code)]
    pub(crate) fn set_unspent_mana_snapshot(
        &mut self,
        seat: SeatId,
        pool: BTreeMap<crate::mana::ManaType, u32>,
    ) {
        self.unspent_mana_by_seat.insert(seat, pool);
    }

    #[must_use]
    pub(crate) fn unspent_mana_amount(
        &self,
        seat: SeatId,
        color: Option<crate::mana::ManaType>,
    ) -> u32 {
        let Some(pool) = self.unspent_mana_by_seat.get(&seat) else {
            return 0;
        };
        match color {
            Some(mt) => pool.get(&mt).copied().unwrap_or(0),
            None => pool.values().fold(0u32, |acc, &n| acc.saturating_add(n)),
        }
    }

    #[allow(dead_code)]
    pub(crate) fn record_additional_cost_paid_count(&mut self, count: u16) {
        self.last_additional_cost_paid_count = count;
    }

    #[allow(dead_code)]
    pub(crate) fn record_vote_counts(&mut self, counts: BTreeMap<SeatId, u16>) {
        self.last_vote_counts_by_player = counts;
    }

    pub(crate) fn record_coin_flip_results(&mut self, results: Vec<bool>) {
        self.last_coin_flip_results = results;
    }

    #[allow(dead_code)]
    pub(crate) fn record_entered_from_graveyard(&mut self, object: ObjectId) {
        self.entered_from_graveyard.insert(object);
        self.entered_from_graveyard_objects.insert(object);
    }

    #[must_use]
    pub(crate) fn entered_or_cast_from_graveyard(&self, object: ObjectId) -> bool {
        self.entered_from_graveyard.contains(&object)
            || self.entered_from_graveyard_objects.contains(&object)
            || self.entered_from_zone.get(&object)
                == Some(&crate::program::SourceZoneFilter::Graveyard)
            || self
                .cast_summaries
                .get(&object)
                .is_some_and(|summary| summary.cast_from_graveyard)
    }

    #[allow(dead_code)]
    pub(crate) fn record_entered_from_exile(&mut self, object: ObjectId) {
        self.entered_from_exile_objects.insert(object);
    }

    #[must_use]
    pub(crate) fn entered_or_cast_from_exile(&self, object: ObjectId) -> bool {
        self.entered_from_exile_objects.contains(&object)
            || self.entered_from_zone.get(&object) == Some(&crate::program::SourceZoneFilter::Exile)
            || self
                .cast_summaries
                .get(&object)
                .is_some_and(|summary| summary.cast_from_exile)
    }

    #[allow(dead_code)]
    pub(crate) fn record_cycled_or_discarded_this_turn(&mut self, object: ObjectId) {
        self.cycled_or_discarded_objects_this_turn.insert(object);
    }

    #[must_use]
    pub(crate) fn cycled_or_discarded_this_turn(&self, object: ObjectId) -> bool {
        self.cycled_or_discarded_objects_this_turn.contains(&object)
    }

    #[allow(dead_code)]
    pub(crate) fn record_declared_attacker_this_turn(&mut self, object: ObjectId) {
        self.declared_attackers_this_turn.insert(object);
    }

    #[must_use]
    pub(crate) fn declared_as_attacker_this_turn(&self, object: ObjectId) -> bool {
        self.declared_attackers_this_turn.contains(&object)
    }

    #[allow(dead_code)]
    pub(crate) fn record_attacked_or_blocked_since_last_upkeep(&mut self, object: ObjectId) {
        self.attacked_or_blocked_since_last_upkeep.insert(object);
    }

    #[must_use]
    pub(crate) fn attacked_or_blocked_since_last_upkeep(&self, object: ObjectId) -> bool {
        self.attacked_or_blocked_since_last_upkeep.contains(&object)
    }

    #[allow(dead_code)]
    pub(crate) fn clear_attacked_or_blocked_since_last_upkeep_for_seat(
        &mut self,
        seat: SeatId,
        cards: &GameObjects,
    ) {
        self.attacked_or_blocked_since_last_upkeep.retain(|object| {
            cards
                .get(*object)
                .and_then(|card| card.controller())
                .is_none_or(|controller| controller != seat)
        });
    }

    #[allow(dead_code)]
    pub(crate) fn record_damage_dealt_to_creature_this_turn(&mut self, amount: u32) {
        self.greatest_damage_dealt_to_creature_this_turn =
            self.greatest_damage_dealt_to_creature_this_turn.max(amount);
    }

    #[must_use]
    pub(crate) fn greatest_damage_dealt_to_creature_this_turn(&self) -> u32 {
        self.greatest_damage_dealt_to_creature_this_turn
    }

    #[allow(dead_code)]
    pub(crate) fn record_permanent_entered_face_down_this_turn(&mut self, seat: SeatId) {
        self.permanent_entered_face_down_this_turn.insert(seat);
    }

    #[must_use]
    pub(crate) fn permanent_entered_face_down_this_turn(&self, seat: SeatId) -> bool {
        self.permanent_entered_face_down_this_turn.contains(&seat)
    }

    #[allow(dead_code)]
    pub(crate) fn record_exhaust_activated_this_turn(&mut self, seat: SeatId) {
        self.exhaust_activated_this_turn.insert(seat);
    }

    #[must_use]
    pub(crate) fn exhaust_activated_this_turn(&self, seat: SeatId) -> bool {
        self.exhaust_activated_this_turn.contains(&seat)
    }

    pub(crate) fn record_venture_this_turn(&mut self, seat: SeatId) {
        let count = self.ventures_this_turn.entry(seat).or_insert(0);
        *count = count.saturating_add(1);
    }

    pub(crate) fn ventures_this_turn(&self, seat: SeatId) -> u16 {
        self.ventures_this_turn.get(&seat).copied().unwrap_or(0)
    }

    #[allow(dead_code)]
    pub(crate) fn record_ability_added_mana_this_turn(&mut self, source: ObjectId) {
        self.ability_added_mana_this_turn.insert(source);
    }

    #[must_use]
    pub(crate) fn ability_added_mana_this_turn(&self) -> bool {
        !self.ability_added_mana_this_turn.is_empty()
    }

    #[allow(dead_code)]
    #[must_use]
    pub(crate) fn source_ability_added_mana_this_turn(&self, source: ObjectId) -> bool {
        self.ability_added_mana_this_turn.contains(&source)
    }

    #[allow(dead_code)]
    pub(crate) fn record_spell_name_cast_this_game(
        &mut self,
        seat: SeatId,
        name: impl Into<String>,
    ) {
        let slot = self
            .spell_names_cast_this_game
            .entry((seat, name.into()))
            .or_insert(0);
        *slot = slot.saturating_add(1);
    }

    #[must_use]
    pub(crate) fn spell_name_cast_count_this_game(&self, seat: SeatId, name: &str) -> u32 {
        self.spell_names_cast_this_game
            .iter()
            .filter(|((owner, recorded), _)| *owner == seat && recorded == name)
            .map(|(_, count)| *count)
            .fold(0u32, u32::saturating_add)
    }

    #[allow(dead_code)]
    pub(crate) fn record_spell_countered_by_opponent_this_turn(
        &mut self,
        seat: SeatId,
        spell: ObjectId,
    ) {
        self.spells_countered_by_opponent_this_turn
            .entry(seat)
            .or_default()
            .push(spell);
    }

    #[allow(dead_code)]
    pub(crate) fn record_permanent_destroyed_by_opponent_this_turn(
        &mut self,
        seat: SeatId,
        permanent: ObjectId,
    ) {
        self.permanents_destroyed_by_opponent_this_turn
            .entry(seat)
            .or_default()
            .push(permanent);
    }

    #[allow(dead_code)]
    pub(crate) fn record_creature_left_graveyard_this_turn(&mut self, seat: SeatId) {
        self.creatures_left_graveyard_this_turn.insert(seat);
    }

    #[must_use]
    pub(crate) fn creature_left_graveyard_this_turn(&self, seat: SeatId) -> bool {
        self.creatures_left_graveyard_this_turn.contains(&seat)
    }

    #[allow(dead_code)]
    pub(crate) fn record_token_creation_this_turn(&mut self, seat: SeatId) {
        let slot = self.token_creations_this_turn.entry(seat).or_insert(0);
        *slot = slot.saturating_add(1);
    }

    #[must_use]
    pub(crate) fn token_creations_this_turn(&self, seat: SeatId) -> u16 {
        self.token_creations_this_turn
            .get(&seat)
            .copied()
            .unwrap_or(0)
    }

    #[allow(dead_code)]
    pub(crate) fn record_activated_ability_this_turn(&mut self, seat: SeatId) {
        let slot = self.activated_abilities_this_turn.entry(seat).or_insert(0);
        *slot = slot.saturating_add(1);
    }

    #[must_use]
    pub(crate) fn activated_abilities_this_turn(&self, seat: SeatId) -> u16 {
        self.activated_abilities_this_turn
            .get(&seat)
            .copied()
            .unwrap_or(0)
    }

    pub(crate) fn record_step_begun_this_turn(&mut self, step: crate::turn::Step) {
        let count = self.steps_begun_this_turn.entry(step).or_insert(0);
        *count = count.saturating_add(1);
    }

    #[must_use]
    pub(crate) fn step_count_this_turn(&self, step: crate::turn::Step) -> u8 {
        self.steps_begun_this_turn.get(&step).copied().unwrap_or(0)
    }

    #[allow(dead_code)]
    pub(crate) fn record_entry_chosen_number(&mut self, object: ObjectId, number: u32) {
        self.entry_chosen_numbers.insert(object, number);
    }

    #[must_use]
    pub(crate) fn entry_chosen_number(&self, object: ObjectId) -> Option<u32> {
        self.entry_chosen_numbers.get(&object).copied()
    }

    #[allow(dead_code)]
    pub(crate) fn record_entry_sacrificed_count(&mut self, object: ObjectId, count: u32) {
        self.entry_sacrificed_counts.insert(object, count);
    }

    #[must_use]
    pub(crate) fn entry_sacrificed_count(&self, object: ObjectId) -> u32 {
        self.entry_sacrificed_counts
            .get(&object)
            .copied()
            .unwrap_or(0)
    }

    #[allow(dead_code)]
    pub(crate) fn record_entry_chosen_permanent(&mut self, source: ObjectId, chosen: ObjectId) {
        self.entry_chosen_permanents.insert(source, chosen);
    }

    /// CR 123.3d: Transfer stickers placed on `from` to `to` when an object moves between public
    /// zones (such as a spell resolving from the stack onto the battlefield).
    pub(crate) fn transfer_stickers(&mut self, from: ObjectId, to: ObjectId) {
        if from == to {
            return;
        }
        if let Some(names) = self.name_stickers.remove(&from) {
            self.name_stickers.entry(to).or_default().extend(names);
        }
        if let Some(abilities) = self.ability_stickers.remove(&from) {
            self.ability_stickers
                .entry(to)
                .or_default()
                .extend(abilities);
        }
        if let Some(pts) = self.pt_stickers.remove(&from) {
            self.pt_stickers.entry(to).or_default().extend(pts);
        }
    }

    /// CR 123.3d: Remove all stickers from an object when it moves to a hidden zone.
    pub(crate) fn clear_stickers(&mut self, object: ObjectId) {
        self.name_stickers.remove(&object);
        self.ability_stickers.remove(&object);
        self.pt_stickers.remove(&object);
    }

    #[must_use]
    pub(crate) fn entry_chosen_permanent(&self, source: ObjectId) -> Option<ObjectId> {
        self.entry_chosen_permanents.get(&source).copied()
    }

    /// Returns true if `object` has previously been phased out by `source`'s ability.
    #[must_use]
    pub(crate) fn was_phased_out_by_source(&self, source: ObjectId, object: ObjectId) -> bool {
        self.phased_out_by_source
            .get(&source)
            .is_some_and(|set| set.contains(&object))
    }

    pub(crate) fn record_entry_chosen_permanent_snapshot(
        &mut self,
        source: ObjectId,
        program: crate::program::Program,
    ) {
        self.entry_chosen_permanent_snapshots
            .insert(source, Box::new(program));
    }

    pub(crate) fn entry_chosen_permanent_snapshot(
        &self,
        source: ObjectId,
    ) -> Option<&crate::program::Program> {
        self.entry_chosen_permanent_snapshots
            .get(&source)
            .map(Box::as_ref)
    }

    #[allow(dead_code)]
    pub(crate) fn record_dealt_combat_damage_object_this_turn(&mut self, object: ObjectId) {
        self.dealt_combat_damage_objects_this_turn.insert(object);
        self.dealt_combat_damage_this_turn.insert(object);
    }

    #[must_use]
    pub(crate) fn has_dealt_combat_damage_this_turn(&self, object: ObjectId) -> bool {
        self.dealt_combat_damage_objects_this_turn.contains(&object)
            || self.dealt_combat_damage_this_turn.contains(&object)
    }

    pub(crate) fn has_dealt_combat_damage_to_player_this_turn(
        &self,
        object: ObjectId,
        player: SeatId,
    ) -> bool {
        self.turn_damage_records.iter().any(|rec| {
            rec.source == object
                && rec.combat
                && rec.amount > 0
                && rec.target_player == Some(player)
        })
    }

    pub(crate) fn record_devoured_count(&mut self, object: ObjectId, count: u32) {
        self.devoured_counts.insert(object, count);
    }

    #[must_use]
    pub(crate) fn devoured_count(&self, object: ObjectId) -> u32 {
        self.devoured_counts.get(&object).copied().unwrap_or(0)
    }

    #[allow(dead_code)]
    pub(crate) fn record_player_lost_game(&mut self, seat: SeatId) {
        self.players_who_lost_game.insert(seat);
    }

    #[must_use]
    pub(crate) fn players_who_lost_game_count(&self) -> usize {
        self.players_who_lost_game.len()
    }
    /// Number of counters of `kind` currently on `seat`.
    #[must_use]
    pub(crate) fn player_counter_count(
        &self,
        seat: SeatId,
        kind: &crate::effects::CounterKind,
    ) -> RulesInteger {
        match kind {
            crate::effects::CounterKind::Experience => self
                .experience
                .get(&seat)
                .cloned()
                .unwrap_or_else(|| 0.into()),
            _ => self
                .player_counters
                .get(kind)
                .and_then(|m| m.get(&seat))
                .cloned()
                .unwrap_or_else(|| 0.into()),
        }
    }

    pub(crate) fn record_attacked_by_object_this_turn(
        &mut self,
        victim: SeatId,
        attacker: ObjectId,
    ) {
        self.attacked_by_objects_this_turn
            .entry(victim)
            .or_default()
            .insert(attacker);
    }

    pub(crate) fn record_blocked_by_this_turn(&mut self, blocker: ObjectId, attacker: ObjectId) {
        self.was_blocked_this_turn.insert(attacker);
        self.blocked_by_this_turn
            .entry(blocker)
            .or_default()
            .insert(attacker);
    }

    #[must_use]
    pub(crate) fn was_blocked_by_this_turn(&self, attacker: ObjectId, blocker: ObjectId) -> bool {
        self.blocked_by_this_turn
            .get(&blocker)
            .is_some_and(|attackers| attackers.contains(&attacker))
    }

    /// Record that the resolving spell or ability `entry` caused a guess or pile grouping this turn.
    pub(crate) fn record_guess_or_pile_entry(&mut self, entry: crate::stack_window::StackEntryId) {
        self.guess_or_pile_entries_this_turn.insert(entry);
    }

    /// Number of distinct spells or abilities that caused a guess or pile grouping this turn.
    #[must_use]
    pub(crate) fn guess_or_pile_entry_count_this_turn(&self) -> usize {
        self.guess_or_pile_entries_this_turn.len()
    }

    pub(crate) fn record_put_into_gy_this_combat(&mut self, object: ObjectId) {
        self.put_into_gy_this_combat.insert(object);
    }

    /// Record that `source` placed at least one `kind` counter onto `target`.
    pub(crate) fn record_counter_put_by_source(
        &mut self,
        source: ObjectId,
        kind: crate::effects::CounterKind,
        target: ObjectId,
    ) {
        self.counter_put_not_removed_by_source
            .entry((source, kind))
            .or_default()
            .insert(target);
    }

    /// Record that `source` removed at least one `kind` counter from `target`.
    pub(crate) fn record_counter_removed_by_source(
        &mut self,
        source: ObjectId,
        kind: crate::effects::CounterKind,
        target: ObjectId,
    ) {
        if let Some(set) = self
            .counter_put_not_removed_by_source
            .get_mut(&(source, kind))
        {
            set.remove(&target);
        }
    }

    /// True iff `source` placed a `kind` counter onto `target` and has not yet removed one from it.
    #[must_use]
    pub(crate) fn has_counter_put_not_removed_by_source(
        &self,
        source: ObjectId,
        kind: crate::effects::CounterKind,
        target: ObjectId,
    ) -> bool {
        self.counter_put_not_removed_by_source
            .get(&(source, kind))
            .is_some_and(|set| set.contains(&target))
    }

    #[must_use]
    pub(crate) fn was_put_into_gy_this_combat(&self, object: ObjectId) -> bool {
        self.put_into_gy_this_combat.contains(&object)
    }

    pub(crate) fn record_damage_to_player_this_combat(
        &mut self,
        dealer: ObjectId,
        player: SeatId,
        is_combat: bool,
    ) {
        self.damage_dealt_to_players_this_combat
            .entry(dealer)
            .or_default()
            .insert(player);
        if is_combat {
            self.combat_damage_dealt_to_players_this_combat
                .entry(dealer)
                .or_default()
                .insert(player);
        }
    }

    #[must_use]
    pub(crate) fn players_damaged_by_this_combat(
        &self,
        dealer: ObjectId,
        combat_only: bool,
    ) -> Option<&BTreeSet<SeatId>> {
        if combat_only {
            self.combat_damage_dealt_to_players_this_combat.get(&dealer)
        } else {
            self.damage_dealt_to_players_this_combat.get(&dealer)
        }
    }

    #[must_use]
    pub(crate) fn dealt_damage_to_any_player_this_combat(
        &self,
        dealer: ObjectId,
        combat_only: bool,
    ) -> bool {
        self.players_damaged_by_this_combat(dealer, combat_only)
            .is_some_and(|players| !players.is_empty())
    }

    pub(crate) fn record_milled_this_turn(&mut self, object: ObjectId) {
        self.milled_this_turn.insert(object);
    }

    pub(crate) fn record_from_library_to_gy_this_turn(&mut self, object: ObjectId) {
        self.put_into_gy_from_library_this_turn.insert(object);
    }

    pub(crate) fn record_paradigm_resolved(&mut self, seat: SeatId, card_name: impl Into<String>) {
        self.paradigm_resolved_names
            .insert((seat, card_name.into()));
    }

    #[must_use]
    pub(crate) fn has_paradigm_resolved(&self, seat: SeatId, card_name: &str) -> bool {
        self.paradigm_resolved_names
            .iter()
            .any(|(s, name)| *s == seat && name == card_name)
    }

    pub(crate) fn set_active_player_seat(&mut self, active: SeatId) {
        self.active_player_seat = Some(active);
        if self.starting_player_seat.is_none() {
            self.starting_player_seat = Some(active);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allocation_exhaustion_and_invalid_counter_counts_never_change_owned_state() {
        use crate::{
            object_identity::{CardId, GameObjects, ObjectDestination},
            priority::SeatId,
            stack_window::StackWindow,
        };
        let objects = GameObjects::new(0)
            .seed_card(0, CardId(1), SeatId(0), ObjectDestination::Hand)
            .unwrap()
            .next;
        let card = objects.current_identity(CardId(1)).unwrap();
        let window = StackWindow::new(vec![SeatId(0), SeatId(1)], SeatId(0), objects).unwrap();
        let window = window.finish_checks(window.revision()).unwrap();
        let window = window
            .record_card_spell(window.revision(), SeatId(0), card)
            .unwrap();
        let source = window.entries()[0].id();
        let mut state = CharacteristicState {
            next_effect: u64::MAX,
            ..Default::default()
        };
        let saved = state.clone();
        assert_eq!(
            state.add_effect(
                source,
                card,
                ResolvedParts(vec![ResolvedPart::SwitchPT]),
                ResolvedDuration::NoStatedDuration
            ),
            Err(CharacteristicsError::EffectIdentityExhausted)
        );
        for (plus, minus) in [(-1, 2), (2, -1), (0, 0)] {
            assert_eq!(
                state.place_counters(
                    card,
                    &PowerToughnessCounters {
                        plus_one: plus.into(),
                        minus_one: minus.into()
                    }
                ),
                Err(CharacteristicsError::InvalidCounterPlacement)
            );
        }
        assert_eq!(state, saved);
    }
}
