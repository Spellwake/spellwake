//! Pre-game and draft-phase note registry for Conspiracy / draft-matters cards
//! (CR 100.2b, CR 313, Conspiracy draft rules).
//!
//! All card-name keys are normalized to lowercase ASCII/Unicode so lookups are
//! case-insensitive. In constructed games where no draft notes were recorded,
//! every query returns the exact MTG Comprehensive Rules default (0, empty set,
//! or false).

use std::collections::{BTreeMap, BTreeSet};

use spellwake_contracts::creature_types::CreatureTypeId;

use crate::{
    characteristics::KeywordAbility,
    object_identity::{CardId, ObjectId},
    priority::SeatId,
    program::ColorMask,
};

/// Characteristics of a card removed from the draft with a draft-matters card
/// (e.g., `Cogwork Grinder` face-down count, `Animus of Predation` face-up
/// creature keywords).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemovedDraftCard {
    pub is_creature: bool,
    pub keywords: BTreeSet<KeywordAbility>,
}

/// Per-game store of draft-phase and pre-game notes recorded before the game begins.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DraftNoteStore {
    noted_numbers: BTreeMap<(SeatId, String), Vec<u32>>,
    noted_names: BTreeMap<(SeatId, String), BTreeSet<String>>,
    noted_creature_types: BTreeMap<(SeatId, String), BTreeSet<CreatureTypeId>>,
    noted_colors: BTreeMap<(SeatId, String), ColorMask>,
    circled_colors: BTreeMap<CardId, ColorMask>,
    noted_players: BTreeMap<(SeatId, String), BTreeSet<SeatId>>,
    guessed_correctly: BTreeMap<(SeatId, String), bool>,
    removed_from_draft: BTreeMap<(SeatId, String), Vec<RemovedDraftCard>>,
    exiled_with_named: BTreeMap<(SeatId, String), Vec<ObjectId>>,
    pool_has_excluded_cards: BTreeSet<SeatId>,
}

fn norm(name: &str) -> String {
    name.trim().to_lowercase()
}

impl DraftNoteStore {
    /// Record a noted number (e.g., cards drafted this round) for cards named `card_name`.
    pub fn note_number(&mut self, player: SeatId, card_name: &str, value: u32) {
        self.noted_numbers
            .entry((player, norm(card_name)))
            .or_default()
            .push(value);
    }

    /// Highest number noted by `player` for cards named `card_name`, or `0` if none.
    #[must_use]
    pub fn highest_noted_number(&self, player: SeatId, card_name: &str) -> u32 {
        self.noted_numbers
            .get(&(player, norm(card_name)))
            .and_then(|vals| vals.iter().copied().max())
            .unwrap_or(0)
    }

    /// Record a noted card name for cards named `card_name`.
    pub fn note_card_name(&mut self, player: SeatId, card_name: &str, noted_name: &str) {
        self.noted_names
            .entry((player, norm(card_name)))
            .or_default()
            .insert(norm(noted_name));
    }

    /// Returns true if `candidate_name` matches any card name noted by `player` for cards named `card_name`.
    #[must_use]
    pub fn has_noted_card_name(
        &self,
        player: SeatId,
        card_name: &str,
        candidate_name: &str,
    ) -> bool {
        self.noted_names
            .get(&(player, norm(card_name)))
            .is_some_and(|set| set.contains(&norm(candidate_name)))
    }

    /// Record a noted creature type for cards named `card_name`.
    pub fn note_creature_type(
        &mut self,
        player: SeatId,
        card_name: &str,
        creature_type: CreatureTypeId,
    ) {
        self.noted_creature_types
            .entry((player, norm(card_name)))
            .or_default()
            .insert(creature_type);
    }

    /// Returns true if any creature type in `candidate_types` was noted by `player` for cards named `card_name`.
    #[must_use]
    pub fn has_noted_creature_type(
        &self,
        player: SeatId,
        card_name: &str,
        candidate_types: &BTreeSet<CreatureTypeId>,
    ) -> bool {
        self.noted_creature_types
            .get(&(player, norm(card_name)))
            .is_some_and(|noted| candidate_types.iter().any(|ct| noted.contains(ct)))
    }

    /// Add one or more draft-chosen colors for cards named `card_name` (e.g., Paliano, Regicide).
    pub fn note_colors(&mut self, player: SeatId, card_name: &str, colors: ColorMask) {
        let entry = self
            .noted_colors
            .entry((player, norm(card_name)))
            .or_insert(ColorMask::EMPTY);
        *entry = entry.union(colors);
    }

    /// Colors chosen during the draft by `player` for cards named `card_name`.
    #[must_use]
    pub fn noted_colors(&self, player: SeatId, card_name: &str) -> ColorMask {
        self.noted_colors
            .get(&(player, norm(card_name)))
            .copied()
            .unwrap_or(ColorMask::EMPTY)
    }

    /// Set the circled colors for a specific card instance (e.g., `Cryptic Spires`).
    pub fn set_circled_colors(&mut self, card: CardId, colors: ColorMask) {
        self.circled_colors.insert(card, colors);
    }

    /// Circled colors recorded for `card`, or empty if none were circled.
    #[must_use]
    pub fn circled_colors(&self, card: CardId) -> ColorMask {
        self.circled_colors
            .get(&card)
            .copied()
            .unwrap_or(ColorMask::EMPTY)
    }

    /// Record a noted player for cards named `card_name` (e.g., `Cogwork Tracker`).
    pub fn note_player(&mut self, player: SeatId, card_name: &str, noted_player: SeatId) {
        self.noted_players
            .entry((player, norm(card_name)))
            .or_default()
            .insert(noted_player);
    }

    /// Players noted by `player` for cards named `card_name`.
    #[must_use]
    pub fn noted_players(&self, player: SeatId, card_name: &str) -> Option<&BTreeSet<SeatId>> {
        self.noted_players.get(&(player, norm(card_name)))
    }

    /// Record whether `player` guessed correctly during the draft for cards named `card_name`.
    pub fn set_guessed_correctly(&mut self, player: SeatId, card_name: &str, correct: bool) {
        self.guessed_correctly
            .insert((player, norm(card_name)), correct);
    }

    /// Returns whether `player` guessed correctly for cards named `card_name`.
    #[must_use]
    pub fn guessed_correctly(&self, player: SeatId, card_name: &str) -> bool {
        self.guessed_correctly
            .get(&(player, norm(card_name)))
            .copied()
            .unwrap_or(false)
    }

    /// Record a card removed from the draft with cards named `card_name`.
    pub fn record_removed_from_draft(
        &mut self,
        player: SeatId,
        card_name: &str,
        removed: RemovedDraftCard,
    ) {
        self.removed_from_draft
            .entry((player, norm(card_name)))
            .or_default()
            .push(removed);
    }

    /// Count of cards removed from the draft by `player` with cards named `card_name`.
    #[must_use]
    pub fn removed_from_draft_count(&self, player: SeatId, card_name: &str) -> usize {
        self.removed_from_draft
            .get(&(player, norm(card_name)))
            .map_or(0, Vec::len)
    }

    /// Whether `player` removed a card (optionally creature-only) with `keyword` from the draft
    /// using cards named `card_name`.
    #[must_use]
    pub fn removed_from_draft_with_keyword(
        &self,
        player: SeatId,
        card_name: &str,
        keyword: KeywordAbility,
        creature_only: bool,
    ) -> bool {
        self.removed_from_draft
            .get(&(player, norm(card_name)))
            .is_some_and(|cards| {
                cards
                    .iter()
                    .any(|c| (!creature_only || c.is_creature) && c.keywords.contains(&keyword))
            })
    }

    /// Link an exiled card object as having been exiled before the game with cards named `card_name`.
    pub fn record_exiled_with_named(
        &mut self,
        player: SeatId,
        card_name: &str,
        exiled_object: ObjectId,
    ) {
        let list = self
            .exiled_with_named
            .entry((player, norm(card_name)))
            .or_default();
        if !list.contains(&exiled_object) {
            list.push(exiled_object);
        }
    }

    /// Returns true if `object` is registered as exiled with cards named `card_name` for `player`.
    #[must_use]
    pub fn is_exiled_with_named(&self, player: SeatId, card_name: &str, object: ObjectId) -> bool {
        self.exiled_with_named
            .get(&(player, norm(card_name)))
            .is_some_and(|objs| objs.contains(&object))
    }

    /// Mark whether `player`'s draft/card pool has cards that did not start in their library or command zone.
    pub fn set_pool_has_excluded_cards(&mut self, player: SeatId, has_excluded: bool) {
        if has_excluded {
            self.pool_has_excluded_cards.insert(player);
        } else {
            self.pool_has_excluded_cards.remove(&player);
        }
    }

    /// Returns true if `player` was marked as having card-pool cards outside library/command zone.
    #[must_use]
    pub fn pool_has_excluded_cards(&self, player: SeatId) -> bool {
        self.pool_has_excluded_cards.contains(&player)
    }
}
