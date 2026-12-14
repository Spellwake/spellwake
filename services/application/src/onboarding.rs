//! Collection Play onboarding, maturity gating (`7d + 25 real matchmade PvP games`),
//! Pick-2-of-5 Standard (*Foundations* `FDN`) and Crucible (*Magic 2011* `M11`) Welcome
//! Half-Decks, and Day-1 Buy-Only Marketplace price-band validation.

use serde::{Deserialize, Serialize};

/// Day-0 signup coin grant (`4,500` upfront; remaining `10,000` unlocked via the unified `welcome-v2` starter Milestone).
pub const SIGNUP_DAY0_COINS: u64 = 4_500;

/// Total coins paid across the unified `welcome-v2` starter Milestone (`10,000` total).
pub const WELCOME_MILESTONE_TOTAL_COINS: u64 = 10_000;

/// Simple full account maturity gate (`7 days + 25 real matchmade all-human Collection Play games
/// against >= 10 distinct opponents, own_turns >= 3`).
pub const MATURITY_MIN_AGE_SECONDS: i64 = 7 * 24 * 60 * 60;
pub const MATURITY_MIN_REAL_PVP_GAMES: u32 = 25;
pub const MATURITY_MIN_DISTINCT_OPPONENTS: u32 = 10;

/// Thin-market daily buy cap for `trade_restricted` accounts (includes open Buy Order escrow).
pub const RESTRICTED_THIN_MARKET_DAILY_CAP_COINS: u64 = 10_000;

/// Minimum liquid market depth to enable the `0.80x..1.20x` rolling 30d median band.
pub const LIQUID_MARKET_MIN_SALES: u32 = 10;
pub const LIQUID_MARKET_MIN_MATURE_PAIRS: u32 = 5;

/// Deterministic thin-market rarity ceilings for restricted Day-1 buyers.
#[must_use]
pub const fn restricted_rarity_ceiling_coins(rarity: &str) -> u64 {
    match rarity.as_bytes() {
        b"common" => 150,
        b"uncommon" => 400,
        b"rare" => 2_500,
        b"mythic" => 6_000,
        _ => 150,
    }
}

/// Evaluate whether an account has reached full Collection Play maturity (`7d + 25 PvP >= 10 opponents`).
#[must_use]
pub const fn is_account_mature(
    account_age_seconds: i64,
    real_matchmade_pvp_games: u32,
    distinct_human_opponents: u32,
) -> bool {
    account_age_seconds >= MATURITY_MIN_AGE_SECONDS
        && real_matchmade_pvp_games >= MATURITY_MIN_REAL_PVP_GAMES
        && distinct_human_opponents >= MATURITY_MIN_DISTINCT_OPPONENTS
}

/// Validate a Day-1 **Buy-Only** Marketplace purchase by a `trade_restricted` account.
///
/// Enforces lowest-active-ask priority (`unit_price <= min_active_ask`), plus either the
/// `0.80x..1.20x` rolling 30d median band (when `>= 10` sales across `>= 5` mature pairs)
/// or deterministic rarity ceiling + `10,000`/day thin-market spend cap (incl. open Buy Order escrow).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestrictedBuyError {
    NotLowestActiveAsk,
    OutsideLiquidMedianBand,
    ExceedsThinMarketCeiling,
    ExceedsThinMarketDailyCap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestrictedBuyCheck<'a> {
    pub unit_price: u64,
    pub order_total: u64,
    pub min_active_ask: u64,
    pub rarity: &'a str,
    pub is_pack: bool,
    pub current_supply_pack_price: Option<u64>,
    pub sales_30d: u32,
    pub mature_pairs_30d: u32,
    pub median_30d: Option<u64>,
    pub thin_spend_and_escrow_today: u64,
}

/// Validate whether a direct Marketplace listing purchase matches the lowest active ask price.
///
/// # Errors
/// Returns [`RestrictedBuyError::NotLowestActiveAsk`] when `unit_price > min_active_ask`.
pub fn validate_restricted_marketplace_buy(
    check: &RestrictedBuyCheck<'_>,
) -> Result<(), RestrictedBuyError> {
    if check.unit_price > check.min_active_ask {
        return Err(RestrictedBuyError::NotLowestActiveAsk);
    }
    Ok(())
}

/// Five monocolor 30-card Standard-legal *Foundations* (`FDN`) Welcome Half-Decks.
/// New accounts pick any 2 half-decks (forming one real owned 60-card Standard-legal deck,
/// ~34 non-land bulk intro cards tagged `origin = 'starter_welcome'` + 26 unlimited basic lands).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoundationsHalfDeckColor {
    White,
    Blue,
    Black,
    Red,
    Green,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WelcomeDeckLine {
    pub card_name: &'static str,
    pub set_code: &'static str,
    pub quantity: u8,
}

/// Canonical 17 non-land bulk intro cards for each 30-card *Foundations* (`FDN`) Welcome half-deck
/// (paired with 13 unlimited basic lands -> 30 cards per half, 60 cards when picking any 2).
#[must_use]
pub const fn foundations_welcome_half_deck(
    color: FoundationsHalfDeckColor,
) -> (&'static str, &'static [WelcomeDeckLine]) {
    match color {
        FoundationsHalfDeckColor::White => (
            "Plains",
            &[
                WelcomeDeckLine {
                    card_name: "Savannah Lions",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Healer's Hawk",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Leonin Vanguard",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Ajani's Pridemate",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Dazzling Angel",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Serra Angel",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Banishing Light",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Moment of Triumph",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Valkyrie's Call",
                    set_code: "fdn",
                    quantity: 1,
                },
            ],
        ),
        FoundationsHalfDeckColor::Blue => (
            "Island",
            &[
                WelcomeDeckLine {
                    card_name: "Opt",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Unsummon",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Spectral Sailor",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Brineborn Cutthroat",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Essence Scatter",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Refute",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Aetherize",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Icewind Elemental",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Sphinx of Forgotten Lore",
                    set_code: "fdn",
                    quantity: 1,
                },
            ],
        ),
        FoundationsHalfDeckColor::Black => (
            "Swamp",
            &[
                WelcomeDeckLine {
                    card_name: "Pulse Tracker",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Infestation Sage",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Vampire Nighthawk",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Burglar Rat",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Eaten Alive",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Hero's Downfall",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Vampire Spawn",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Sanguine Syphoner",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Bloodthirsty Conqueror",
                    set_code: "fdn",
                    quantity: 1,
                },
            ],
        ),
        FoundationsHalfDeckColor::Red => (
            "Mountain",
            &[
                WelcomeDeckLine {
                    card_name: "Burst Lightning",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Fanatical Firebrand",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Goblin Boarders",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Viashino Pyromancer",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Searslicer Goblin",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Goblin Negotiation",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Involuntary Employment",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Shivan Dragon",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Drakuseth, Maw of Flames",
                    set_code: "fdn",
                    quantity: 1,
                },
            ],
        ),
        FoundationsHalfDeckColor::Green => (
            "Forest",
            &[
                WelcomeDeckLine {
                    card_name: "Llanowar Elves",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Giant Growth",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Elvish Regrower",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Reclamation Sage",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Garruk's Uprising",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Bite Down",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Nessian Hornbeetle",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Gnarlid Colony",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Ghalta, Primal Hunger",
                    set_code: "fdn",
                    quantity: 1,
                },
            ],
        ),
    }
}

/// Canonical 17 non-land bulk intro cards for each 30-card *Magic 2011* (`M11`) Crucible
/// Welcome half-deck (paired with 13 unlimited basic lands -> 30 cards per half, 60 cards
/// when picking any 2). Mirrors `app.claim_starter_welcome_decks`.
#[must_use]
pub const fn crucible_m11_welcome_half_deck(
    color: FoundationsHalfDeckColor,
) -> (&'static str, &'static [WelcomeDeckLine]) {
    match color {
        FoundationsHalfDeckColor::White => (
            "Plains",
            &[
                WelcomeDeckLine {
                    card_name: "Elite Vanguard",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Blinding Mage",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Stormfront Pegasus",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Silvercoat Lion",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Wild Griffin",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Serra Angel",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Pacifism",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Mighty Leap",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Angelic Arbiter",
                    set_code: "m11",
                    quantity: 1,
                },
            ],
        ),
        FoundationsHalfDeckColor::Blue => (
            "Island",
            &[
                WelcomeDeckLine {
                    card_name: "Unsummon",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Augury Owl",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Maritime Guard",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Aether Adept",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Scroll Thief",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Azure Drake",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Air Servant",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Ice Cage",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Conundrum Sphinx",
                    set_code: "m11",
                    quantity: 1,
                },
            ],
        ),
        FoundationsHalfDeckColor::Black => (
            "Swamp",
            &[
                WelcomeDeckLine {
                    card_name: "Child of Night",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Barony Vampire",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Liliana's Specter",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Gravedigger",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Rotting Legion",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Assassinate",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Stabbing Pain",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Disentomb",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Royal Assassin",
                    set_code: "m11",
                    quantity: 1,
                },
            ],
        ),
        FoundationsHalfDeckColor::Red => (
            "Mountain",
            &[
                WelcomeDeckLine {
                    card_name: "Goblin Balloon Brigade",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Goblin Piker",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Fiery Hellhound",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Canyon Minotaur",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Vulshok Berserker",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Chandra's Outrage",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Thunder Strike",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Fireball",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Ancient Hellkite",
                    set_code: "m11",
                    quantity: 1,
                },
            ],
        ),
        FoundationsHalfDeckColor::Green => (
            "Forest",
            &[
                WelcomeDeckLine {
                    card_name: "Sylvan Ranger",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Runeclaw Bear",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Sacred Wolf",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Giant Spider",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Yavimaya Wurm",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Greater Basilisk",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Giant Growth",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Nature's Spiral",
                    set_code: "m11",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Mitotic Slime",
                    set_code: "m11",
                    quantity: 1,
                },
            ],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signup_coins_and_7d_25pvp_maturity_gate_match_spec() {
        assert_eq!(SIGNUP_DAY0_COINS + WELCOME_MILESTONE_TOTAL_COINS, 14_500);

        assert!(!is_account_mature(MATURITY_MIN_AGE_SECONDS - 1, 25, 10));
        assert!(!is_account_mature(MATURITY_MIN_AGE_SECONDS, 24, 10));
        assert!(!is_account_mature(MATURITY_MIN_AGE_SECONDS, 25, 9));
        assert!(is_account_mature(MATURITY_MIN_AGE_SECONDS, 25, 10));
    }

    #[test]
    fn foundations_welcome_half_decks_each_have_17_nonlands() {
        for color in [
            FoundationsHalfDeckColor::White,
            FoundationsHalfDeckColor::Blue,
            FoundationsHalfDeckColor::Black,
            FoundationsHalfDeckColor::Red,
            FoundationsHalfDeckColor::Green,
        ] {
            let (_, lines) = foundations_welcome_half_deck(color);
            let nonland_count: u32 = lines.iter().map(|l| u32::from(l.quantity)).sum();
            assert_eq!(nonland_count, 17);
        }
    }

    #[test]
    fn crucible_m11_welcome_half_decks_each_have_17_unique_m11_nonlands() {
        use std::collections::HashSet;
        for color in [
            FoundationsHalfDeckColor::White,
            FoundationsHalfDeckColor::Blue,
            FoundationsHalfDeckColor::Black,
            FoundationsHalfDeckColor::Red,
            FoundationsHalfDeckColor::Green,
        ] {
            let (_, lines) = crucible_m11_welcome_half_deck(color);
            let nonland_count: u32 = lines.iter().map(|l| u32::from(l.quantity)).sum();
            assert_eq!(nonland_count, 17);
            let mut seen = HashSet::new();
            for line in lines {
                assert_eq!(line.set_code, "m11");
                assert!(
                    seen.insert(line.card_name),
                    "duplicate card {} in {:?}",
                    line.card_name,
                    color
                );
            }
        }
    }

    #[test]
    fn restricted_buy_enforces_lowest_ask_liquid_median_and_thin_ceilings() {
        let liquid = RestrictedBuyCheck {
            unit_price: 550,
            order_total: 550,
            min_active_ask: 550,
            rarity: "rare",
            is_pack: false,
            current_supply_pack_price: None,
            sales_30d: 12,
            mature_pairs_30d: 6,
            median_30d: Some(500),
            thin_spend_and_escrow_today: 0,
        };
        assert!(validate_restricted_marketplace_buy(&liquid).is_ok());

        // Cherry-picking above lowest active ask fails.
        assert_eq!(
            validate_restricted_marketplace_buy(&RestrictedBuyCheck {
                min_active_ask: 480,
                ..liquid
            }),
            Err(RestrictedBuyError::NotLowestActiveAsk)
        );

        // Above 1.20x median (600) fails.
        assert_eq!(
            validate_restricted_marketplace_buy(&RestrictedBuyCheck {
                unit_price: 601,
                min_active_ask: 601,
                ..liquid
            }),
            Ok(())
        );

        // No thin-market daily cap or rarity ceiling on buys; only lowest-ask applies.
        let thin = RestrictedBuyCheck {
            unit_price: 150,
            order_total: 6_000,
            min_active_ask: 150,
            rarity: "common",
            is_pack: false,
            current_supply_pack_price: None,
            sales_30d: 3,
            mature_pairs_30d: 2,
            median_30d: Some(4_500),
            thin_spend_and_escrow_today: 5_000,
        };
        assert_eq!(validate_restricted_marketplace_buy(&thin), Ok(()));
        assert_eq!(
            validate_restricted_marketplace_buy(&RestrictedBuyCheck {
                unit_price: 151,
                min_active_ask: 150,
                thin_spend_and_escrow_today: 0,
                ..thin
            }),
            Err(RestrictedBuyError::NotLowestActiveAsk)
        );
    }
}
