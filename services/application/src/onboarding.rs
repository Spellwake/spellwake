//! Collection Play onboarding, maturity gating (`7d + 25 real matchmade PvP games`),
//! Pick-2-of-5 Standard-legal *Foundations* (`FDN`) Welcome Half-Decks, Day-1 Buy-Only
//! Marketplace price-band validation, and Zero-Coin Card Salvage Forge.

use serde::{Deserialize, Serialize};

/// Day-0 signup coin grant (`4,500` upfront; remaining `10,000` unlocked over first 15 PvP games).
pub const SIGNUP_DAY0_COINS: u64 = 4_500;

/// Progressive Welcome Milestone payouts across the first 15 real matchmade PvP games (`10,000` total).
pub const WELCOME_MILESTONES: &[(u32, u64)] =
    &[(1, 1_000), (3, 1_500), (6, 2_000), (10, 2_500), (15, 3_000)];

/// Simple full account maturity gate (`7 days + 25 real matchmade all-human Collection Play games
/// against >= 10 distinct opponents, own_turns >= 3`).
pub const MATURITY_MIN_AGE_SECONDS: i64 = 7 * 24 * 60 * 60;
pub const MATURITY_MIN_REAL_PVP_GAMES: u32 = 25;
pub const MATURITY_MIN_DISTINCT_OPPONENTS: u32 = 10;

/// Thin-market daily buy cap for `trade_restricted` accounts (includes open Buy Order escrow).
pub const RESTRICTED_THIN_MARKET_DAILY_CAP_COINS: u64 = 1_000;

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

/// Cumulative Welcome Milestone coins unlocked after `real_pvp_games` completed.
#[must_use]
pub fn unlocked_welcome_milestone_coins(real_pvp_games: u32) -> u64 {
    WELCOME_MILESTONES
        .iter()
        .filter(|(threshold, _)| real_pvp_games >= *threshold)
        .map(|(_, coins)| *coins)
        .sum()
}

/// Validate a Day-1 **Buy-Only** Marketplace purchase by a `trade_restricted` account.
///
/// Enforces lowest-active-ask priority (`unit_price <= min_active_ask`), plus either the
/// `0.80x..1.20x` rolling 30d median band (when `>= 10` sales across `>= 5` mature pairs)
/// or deterministic rarity ceiling + `1,000`/day thin-market spend cap (incl. open Buy Order escrow).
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

/// Validate whether a restricted account may execute a Day-1 Marketplace purchase.
///
/// # Errors
/// Returns [`RestrictedBuyError`] when lowest-ask priority, median band, rarity ceiling,
/// or daily thin-market spend cap would be violated.
pub fn validate_restricted_marketplace_buy(
    check: &RestrictedBuyCheck<'_>,
) -> Result<(), RestrictedBuyError> {
    if check.unit_price > check.min_active_ask {
        return Err(RestrictedBuyError::NotLowestActiveAsk);
    }
    let is_liquid = check.sales_30d >= LIQUID_MARKET_MIN_SALES
        && check.mature_pairs_30d >= LIQUID_MARKET_MIN_MATURE_PAIRS
        && check.median_30d.is_some();
    if is_liquid {
        let median = check.median_30d.unwrap_or(0);
        let low = (median.saturating_mul(80)) / 100;
        let high = (median.saturating_mul(120)).div_ceil(100);
        if check.unit_price < low || check.unit_price > high {
            return Err(RestrictedBuyError::OutsideLiquidMedianBand);
        }
        return Ok(());
    }
    let ceiling = if check.is_pack {
        let base = check.current_supply_pack_price.unwrap_or(1_000);
        (base.saturating_mul(120)).div_ceil(100)
    } else {
        restricted_rarity_ceiling_coins(check.rarity)
    };
    if check.unit_price > ceiling {
        return Err(RestrictedBuyError::ExceedsThinMarketCeiling);
    }
    if check
        .thin_spend_and_escrow_today
        .saturating_add(check.order_total)
        > RESTRICTED_THIN_MARKET_DAILY_CAP_COINS
    {
        return Err(RestrictedBuyError::ExceedsThinMarketDailyCap);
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
                    card_name: "Cloudkin Seer",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Exclusion Mage",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Air Elemental",
                    set_code: "fdn",
                    quantity: 2,
                },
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
                    card_name: "Cancel",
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
                    card_name: "Typhoid Rats",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Vampire Nighthawk",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Marauding Blight-Priest",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Phyrexian Rager",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Sengir Vampire",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Murder",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Eaten Alive",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Pilfer",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Vampire Gourmand",
                    set_code: "fdn",
                    quantity: 1,
                },
            ],
        ),
        FoundationsHalfDeckColor::Red => (
            "Mountain",
            &[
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
                    card_name: "Guttersnipe",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Shivan Dragon",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Burst Lightning",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Shock",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Abrade",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Lathliss, Dragon Queen",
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
                    card_name: "Thornweald Archer",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Dwelling Druid",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Gnarlid Colony",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Gigantosaurus",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Giant Growth",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Bite Down",
                    set_code: "fdn",
                    quantity: 2,
                },
                WelcomeDeckLine {
                    card_name: "Broken Wings",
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

/// Zero-Coin Card Salvage Forge: burn excess `>4x` pack-opened bulk cards (never `starter_welcome`)
/// into rarity-upgrade forge progress or Set Master cosmetic prestige points (zero coins minted!).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SalvageRarity {
    Common,
    Uncommon,
    Rare,
    Mythic,
}

impl SalvageRarity {
    /// Non-monetary forge prestige points granted per burned excess copy (zero coin buybacks).
    #[must_use]
    pub const fn forge_points(self) -> u32 {
        match self {
            Self::Common => 1,
            Self::Uncommon => 4,
            Self::Rare => 15,
            Self::Mythic => 40,
        }
    }
}

/// Validate a Card Salvage Forge burn request: requires `owned_pack_copies > 4`, rejects
/// `starter_welcome` copies, and returns pure non-coin forge prestige points.
///
/// # Errors
/// Returns a static message if starter copies or non-excess (`<= 4x`) copies are submitted.
pub const fn evaluate_salvage_forge_burn(
    rarity: SalvageRarity,
    owned_pack_copies: u32,
    burn_quantity: u32,
    includes_starter_welcome: bool,
) -> Result<u64, &'static str> {
    if includes_starter_welcome {
        return Err("starter welcome deck cards cannot be burned in the salvage forge");
    }
    if burn_quantity == 0 || owned_pack_copies <= 4 || owned_pack_copies - 4 < burn_quantity {
        return Err("salvage forge only accepts excess copies above a 4-card playset");
    }
    Ok((burn_quantity as u64).saturating_mul(rarity.forge_points() as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signup_milestones_and_7d_25pvp_maturity_gate_match_spec() {
        assert_eq!(
            SIGNUP_DAY0_COINS + unlocked_welcome_milestone_coins(15),
            14_500
        );
        assert_eq!(unlocked_welcome_milestone_coins(0), 0);
        assert_eq!(unlocked_welcome_milestone_coins(1), 1_000);
        assert_eq!(unlocked_welcome_milestone_coins(10), 7_000);

        assert!(!is_account_mature(MATURITY_MIN_AGE_SECONDS - 1, 25, 10));
        assert!(!is_account_mature(MATURITY_MIN_AGE_SECONDS, 24, 10));
        assert!(!is_account_mature(MATURITY_MIN_AGE_SECONDS, 25, 9));
        assert!(is_account_mature(MATURITY_MIN_AGE_SECONDS, 25, 10));
    }

    #[test]
    fn foundations_welcome_half_decks_each_have_17_nonlands_and_salvage_rejects_starters() {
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
        assert!(evaluate_salvage_forge_burn(SalvageRarity::Common, 10, 2, true).is_err());
        assert!(evaluate_salvage_forge_burn(SalvageRarity::Common, 4, 1, false).is_err());
        assert_eq!(
            evaluate_salvage_forge_burn(SalvageRarity::Rare, 6, 2, false).unwrap(),
            30
        );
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
            Err(RestrictedBuyError::OutsideLiquidMedianBand)
        );

        // Thin market uses rarity ceilings and 1,000/day cap incl. Buy Order escrow.
        let thin = RestrictedBuyCheck {
            unit_price: 150,
            order_total: 600,
            min_active_ask: 150,
            rarity: "common",
            is_pack: false,
            current_supply_pack_price: None,
            sales_30d: 3,
            mature_pairs_30d: 2,
            median_30d: Some(4_500),
            thin_spend_and_escrow_today: 500,
        };
        assert_eq!(
            validate_restricted_marketplace_buy(&thin),
            Err(RestrictedBuyError::ExceedsThinMarketDailyCap)
        );
        assert_eq!(
            validate_restricted_marketplace_buy(&RestrictedBuyCheck {
                unit_price: 151,
                min_active_ask: 151,
                thin_spend_and_escrow_today: 0,
                ..thin
            }),
            Err(RestrictedBuyError::ExceedsThinMarketCeiling)
        );
    }
}
