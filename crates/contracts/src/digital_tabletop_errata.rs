//! Upstream Digital Tabletop Errata for physical/verbal Un-set and Playtest gag cards.
//!
//! Kept strictly outside `spellwake-oracle-compiler` so the Oracle parser remains
//! 100% general and card-name-free. Each entry translates an unparseable physical,
//! verbal, Pig-Latin, or split-sentence gag card into standard MTG Oracle text that
//! compiles cleanly through Stage 1 (`spellwake-oracle-compiler`) and Stage 2
//! (`spellwake-card-programs`) using honor-system activated abilities or standard counters.

/// Upstream digital-tabletop Oracle substitution for one Scryfall `oracle_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DigitalTabletopErrata {
    pub oracle_id: &'static str,
    pub card_name: &'static str,
    pub set_code: &'static str,
    pub type_line: &'static str,
    pub oracle_text: &'static str,
}

const ERRATA_TABLE: &[DigitalTabletopErrata] = &[
    // Unhinged: Pig Latin ("Double strike. When you speak a non-Pig-Latin word, sacrifice this creature.")
    DigitalTabletopErrata {
        oracle_id: "17520d37-111a-4708-9934-feb20f3d7199",
        card_name: "Atinlay Igpay",
        set_code: "unh",
        type_line: "Creature — Pig",
        oracle_text: "Double strike\n{0}: Sacrifice this creature. Any player may activate this ability.",
    },
    // Unhinged: Rhetorical-question phrasing + verbal call-out
    DigitalTabletopErrata {
        oracle_id: "b474623d-a929-4d07-990f-e75756e8c204",
        card_name: "Question Elemental?",
        set_code: "unh",
        type_line: "Creature — Elemental",
        oracle_text: "Flying\n{0}: Gain control of this creature. Any player may activate this ability.",
    },
    // Unglued: Physical/verbal Simon Says "ACTION QUEUE"
    DigitalTabletopErrata {
        oracle_id: "22826477-c096-4b28-aa58-8368525209eb",
        card_name: "Bureaucracy",
        set_code: "ugl",
        type_line: "Enchantment",
        oracle_text: "{0}: Target player discards their hand. Sacrifice this enchantment. Any player may activate this ability.",
    },
    // Unglued: Two-card split-sentence creature (left half)
    DigitalTabletopErrata {
        oracle_id: "8fd7503b-e722-49a7-a8ac-786e7354bc95",
        card_name: "B.F.M. (Big Furry Monster)",
        set_code: "ugl",
        type_line: "Creature",
        oracle_text: "This creature can't be blocked except by three or more creatures.",
    },
    // Unglued: Two-card split-sentence creature (right half)
    DigitalTabletopErrata {
        oracle_id: "d0bd00f2-91bb-4c9c-a8e7-f8aeadc0bbb9",
        card_name: "B.F.M. (Big Furry Monster)",
        set_code: "ugl",
        type_line: "Creature",
        oracle_text: "This creature can't be blocked except by three or more creatures.",
    },
    // Unfinity: Balance 6 cards on your head (7th from top = you); draws remove counters, 0 = win,
    // honor-system {0} button exiles the remaining cards on your head and sacrifices the enchantment.
    DigitalTabletopErrata {
        oracle_id: "6e3a97ee-472f-49a8-908a-8e71f815edab",
        card_name: "Form of the Approach of the Second Sun",
        set_code: "unf",
        type_line: "Enchantment",
        oracle_text: "When this enchantment enters, you gain 7 life and put seven balance counters on this enchantment.\nWhenever you draw a card, remove a balance counter from this enchantment. If there are no balance counters on this enchantment, you win the game.\n{0}: Exile the top X cards of your library, where X is the number of balance counters on this enchantment, then sacrifice this enchantment.",
    },
    // Unfinity: Social media selfie #GuessThatMagicCard -> wish from outside the game
    DigitalTabletopErrata {
        oracle_id: "e8b63aa2-5944-4710-b868-843493623e2f",
        card_name: "Photo Op",
        set_code: "unf",
        type_line: "Sorcery",
        oracle_text: "You may reveal a card you own from outside the game and put it into your hand. Exile Photo Op.",
    },
    // Mystery Booster 2 Playtest: Pure Euro-boardgame parody (mechanically vanilla creature)
    DigitalTabletopErrata {
        oracle_id: "9f318608-da70-438c-823a-a03b89d8c4ac",
        card_name: "Abbot of the Sacred Meeple",
        set_code: "mb2",
        type_line: "Creature — Human Monk",
        oracle_text: "",
    },
];

/// Look up upstream digital-tabletop errata for a Scryfall `oracle_id`.
#[must_use]
pub fn lookup_by_oracle_id(oracle_id: &str) -> Option<&'static DigitalTabletopErrata> {
    let key = oracle_id.trim();
    if key.is_empty() {
        return None;
    }
    ERRATA_TABLE
        .iter()
        .find(|entry| entry.oracle_id.eq_ignore_ascii_case(key))
}

/// All registered digital-tabletop errata entries.
#[must_use]
pub fn all_entries() -> &'static [DigitalTabletopErrata] {
    ERRATA_TABLE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_eight_entries_have_unique_oracle_ids_and_resolve() {
        let mut seen = std::collections::BTreeSet::new();
        assert_eq!(all_entries().len(), 8);
        for entry in all_entries() {
            assert!(
                seen.insert(entry.oracle_id),
                "duplicate oracle_id {}",
                entry.oracle_id
            );
            assert_eq!(lookup_by_oracle_id(entry.oracle_id), Some(entry));
        }
        assert_eq!(lookup_by_oracle_id(""), None);
        assert_eq!(
            lookup_by_oracle_id("00000000-0000-0000-0000-000000000000"),
            None
        );
    }
}
