//! Shared dynamic pack pricing and exact rough-value restrictions.

use crate::amount::{Amount, AmountError};
use num_bigint::BigUint;
use num_traits::{One, Zero};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::{cmp::Ordering, fmt};

/// Work bound on sequential pack-price evaluation, not a currency precision bound.
pub const MAX_PACKS_PER_PURCHASE: u32 = 1000;

/// Default quarterly supply coefficient (pack-equivalents per active Collection Play MAU)
/// calibrated for `scarcity-depletion-v2-smooth` with 3% Marketplace burn and Limited/Swiss sinks.
pub const DEFAULT_SUPPLY_COEFFICIENT_C: u32 = 76;

/// Target quarterly sell-through band for the bounded `+/- 10%` auto-PID controller.
pub const TARGET_SELL_THROUGH_MIN_BPS: u32 = 7200;
pub const TARGET_SELL_THROUGH_MAX_BPS: u32 = 7800;

/// Supported supply pricing curve formulas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PricingCurveKind {
    /// Legacy linear `1.0x -> 2.0x` depletion curve (`scarcity-depletion-v1`).
    ScarcityDepletionV1,
    /// C1-smooth convex `1.0x -> 1.7x -> 3.5x` depletion curve (`scarcity-depletion-v2-smooth`).
    ScarcityDepletionV2Smooth,
}

impl PricingCurveKind {
    /// Canonical formula reference stored in `app.supply_pricing_policy.formula_ref`.
    #[must_use]
    pub const fn as_ref_str(self) -> &'static str {
        match self {
            Self::ScarcityDepletionV1 => "scarcity-depletion-v1",
            Self::ScarcityDepletionV2Smooth => "scarcity-depletion-v2-smooth",
        }
    }
}

/// Compute seller-deducted 3% Marketplace burn fee in coins.
/// Exempts orders where `unit_price < 25` or `order_total < 34` (eliminating the 4% cliff at
/// 25 coins and removing any incentive to split a 4x common playset into four 1-copy fills).
#[must_use]
pub const fn marketplace_fee_coins(unit_price: u64, order_total: u64) -> u64 {
    if unit_price < 25 || order_total < 34 {
        0
    } else {
        (order_total.saturating_mul(3)) / 100
    }
}

/// Bounded Smooth V2 overstock/clearance floor (`3/5 = 0.60x`, i.e. 600 coins on a 1,000-coin pack).
pub const OVERSTOCK_FLOOR_NUMERATOR: u32 = 3;
pub const OVERSTOCK_FLOOR_DENOMINATOR: u32 = 5;

/// Community quarterly ballot slot bucket (`2 Premier + 2 Supplemental + 1 Deep-Cut` = 5 voted slots,
/// plus automatic `Crucible` rotation unit drops of 1–3 incoming sets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuarterlyBallotSlotKind {
    Premier,
    Supplemental,
    DeepCut,
    Crucible,
}

/// Community-voted quarterly ballot slot quotas (`2 + 2 + 1 = 5` voted slots).
pub const BALLOT_PREMIER_SLOTS: usize = 2;
pub const BALLOT_SUPPLEMENTAL_SLOTS: usize = 2;
pub const BALLOT_DEEP_CUT_SLOTS: usize = 1;
pub const BALLOT_TOTAL_VOTED_SLOTS: usize =
    BALLOT_PREMIER_SLOTS + BALLOT_SUPPLEMENTAL_SLOTS + BALLOT_DEEP_CUT_SLOTS;

/// Automatic Crucible rotation drop share: `12%` (`1,200` bps) per newly entering set,
/// capped at `30%` (`3,000` bps) of the quarterly coin budget.
pub const CRUCIBLE_SHARE_PER_SET_BPS: u32 = 1_200;
pub const CRUCIBLE_MAX_TOTAL_SHARE_BPS: u32 = 3_000;

/// Real-world relative print-run supply tier (in basis points, `10_000 = 1.00x` Standard).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrintRunSupplyTier {
    StandardPremier,
    InnovationSupplemental,
    LimitedCollector,
}

impl PrintRunSupplyTier {
    /// Relative supply ratio in basis points (`10_000` = Standard, `6_500` = Innovation, `2_500` = Limited).
    #[must_use]
    pub const fn relative_supply_ratio_bps(self) -> u32 {
        match self {
            Self::StandardPremier => 10_000,
            Self::InnovationSupplemental => 6_500,
            Self::LimitedCollector => 2_500,
        }
    }
}

/// Deep-Cut archive eligibility: at least 5 years old and not dropped in the trailing 6 quarters.
#[must_use]
pub const fn is_deep_cut_eligible(
    release_year: u16,
    current_year: u16,
    quarters_since_last_drop: Option<u32>,
) -> bool {
    let age_ok = current_year.saturating_sub(release_year) >= 5;
    let cooldown_ok = match quarters_since_last_drop {
        None => true,
        Some(q) => q >= 6,
    };
    age_ok && cooldown_ok
}

/// Candidate winning set in the quarterly `2 + 2 + 1` supply ballot + Automatic Crucible drop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuarterlyBallotWinner {
    pub set_code: String,
    pub slot_kind: QuarterlyBallotSlotKind,
    /// Approval vote count received by this winning set (`0` for automatic Crucible drops).
    pub approval_votes: u64,
    /// Product price modifier numerator (e.g. `1` for standard, `2` for Masters).
    pub modifier_numerator: u64,
    /// Product price modifier denominator (e.g. `1` for standard, `2` for `0.5x` small sets).
    pub modifier_denominator: u64,
}

/// Planned quarterly pack allocation for one winning set (coin-budgeted by `1/m`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuarterlySetAllocation {
    pub set_code: String,
    pub slot_kind: QuarterlyBallotSlotKind,
    pub share_bps: u32,
    pub coin_budget: u64,
    pub pack_quantity: u64,
    pub wave_unlocks: [u64; 3],
}

/// Compute coin-budgeted (`1/m`) allocations across the `2 + 2 + 1` voted ballot winners
/// (`2 Premier + 2 Supplemental + 1 Deep-Cut`) and any automatic `Crucible` rotation sets.
///
/// - Automatic Crucible sets receive `min(30%, 12% × count)` of the quarterly coin budget,
///   split evenly across incoming Crucible sets, with front-loaded `50% / 25% / 25%` waves.
/// - Community-voted sets share the remaining `70%–88%` (or `100%` when no Crucible unit rotates)
///   using `clamp(0.40/N + 0.60 * vote_share, 0.08, 0.32)` normalized to the remaining budget,
///   with `33% / 33% / 33%` monthly waves.
///
/// # Errors
/// Returns [`PolicyError::InvalidWindow`] if `winners` is empty, `active_mau == 0`,
/// `supply_c == 0`, or any modifier is non-positive.
pub fn compute_quarterly_allocations(
    winners: &[QuarterlyBallotWinner],
    active_mau: u64,
    supply_c: u32,
) -> Result<Vec<QuarterlySetAllocation>, PolicyError> {
    if winners.is_empty() || active_mau == 0 || supply_c == 0 {
        return Err(PolicyError::InvalidWindow);
    }
    for winner in winners {
        if winner.modifier_numerator == 0 || winner.modifier_denominator == 0 {
            return Err(PolicyError::InvalidModifier);
        }
    }

    let crucible_indices: Vec<usize> = winners
        .iter()
        .enumerate()
        .filter_map(|(i, w)| (w.slot_kind == QuarterlyBallotSlotKind::Crucible).then_some(i))
        .collect();
    let voted_indices: Vec<usize> = winners
        .iter()
        .enumerate()
        .filter_map(|(i, w)| (w.slot_kind != QuarterlyBallotSlotKind::Crucible).then_some(i))
        .collect();

    let mut shares_bps = vec![0u32; winners.len()];

    let crucible_total_bps: u32 = if crucible_indices.is_empty() {
        0
    } else if voted_indices.is_empty() {
        10_000
    } else {
        let count_u32 = u32::try_from(crucible_indices.len()).unwrap_or(u32::MAX);
        count_u32
            .saturating_mul(CRUCIBLE_SHARE_PER_SET_BPS)
            .min(CRUCIBLE_MAX_TOTAL_SHARE_BPS)
    };

    if !crucible_indices.is_empty() {
        let count_u32 = u32::try_from(crucible_indices.len()).unwrap_or(1);
        let each = crucible_total_bps / count_u32;
        let rem = crucible_total_bps % count_u32;
        for (pos, &idx) in crucible_indices.iter().enumerate() {
            let bonus = u32::from(u32::try_from(pos).unwrap_or(u32::MAX) < rem);
            shares_bps[idx] = each + bonus;
        }
    }

    let voted_target_bps: u32 = 10_000u32.saturating_sub(crucible_total_bps);
    if !voted_indices.is_empty() {
        let total_votes: u64 = voted_indices
            .iter()
            .map(|&i| winners[i].approval_votes)
            .sum();
        let count = voted_indices.len() as u64;
        let base_bps = 4000u64 / count;

        let raw_bps: Vec<u64> = voted_indices
            .iter()
            .map(|&i| {
                let vote_component = 6000u64
                    .saturating_mul(winners[i].approval_votes)
                    .checked_div(total_votes)
                    .unwrap_or(6000u64 / count);
                (base_bps + vote_component).clamp(800, 3200)
            })
            .collect();

        let sum_bps: u64 = raw_bps.iter().sum();
        if sum_bps == 0 {
            return Err(PolicyError::InvalidWindow);
        }
        let mut assigned_voted = 0u32;
        for (&idx, &raw) in voted_indices.iter().zip(&raw_bps) {
            let scaled = u32::try_from((raw * u64::from(voted_target_bps)) / sum_bps).unwrap_or(0);
            shares_bps[idx] = scaled;
            assigned_voted += scaled;
        }
        let remainder = voted_target_bps.saturating_sub(assigned_voted);
        if let Some(&first_idx) = voted_indices.first() {
            shares_bps[first_idx] += remainder;
        }
    }

    let total_coin_budget = active_mau
        .saturating_mul(u64::from(supply_c))
        .saturating_mul(1000);

    let mut out = Vec::with_capacity(winners.len());
    for (winner, share_bps) in winners.iter().zip(shares_bps) {
        let coin_budget =
            u64::try_from((u128::from(total_coin_budget) * u128::from(share_bps)) / 10_000)
                .unwrap_or(u64::MAX);
        // floor(coin_budget / (1000 * m)) = floor((coin_budget * m_den) / (1000 * m_num))
        let pack_quantity = u64::try_from(
            ((u128::from(coin_budget) * u128::from(winner.modifier_denominator))
                / (1000u128 * u128::from(winner.modifier_numerator)))
            .max(1),
        )
        .unwrap_or(u64::MAX);
        let wave_unlocks = [
            compute_slot_wave_unlocked_quantity(pack_quantity, winner.slot_kind, 1),
            compute_slot_wave_unlocked_quantity(pack_quantity, winner.slot_kind, 2),
            compute_slot_wave_unlocked_quantity(pack_quantity, winner.slot_kind, 3),
        ];
        out.push(QuarterlySetAllocation {
            set_code: winner.set_code.clone(),
            slot_kind: winner.slot_kind,
            share_bps,
            coin_budget,
            pack_quantity,
            wave_unlocks,
        });
    }
    Ok(out)
}

/// Compute cumulative unlocked packs for a quarter-wide monotonic wave release gate
/// (`wave_index` in `1..=3`), supporting front-loaded `50% / 75% / 100%` waves for
/// automatic Crucible rotation drops and `33% / 67% / 100%` for normal ballot drops.
#[must_use]
pub const fn compute_slot_wave_unlocked_quantity(
    quarter_quantity: u64,
    slot_kind: QuarterlyBallotSlotKind,
    wave_index: u8,
) -> u64 {
    match slot_kind {
        QuarterlyBallotSlotKind::Crucible => match wave_index {
            0 => 0,
            1 => quarter_quantity.div_ceil(2),
            2 => quarter_quantity.saturating_mul(3).div_ceil(4),
            _ => quarter_quantity,
        },
        _ => compute_wave_unlocked_quantity(quarter_quantity, wave_index),
    }
}

/// Compute cumulative unlocked packs for a quarter-wide monotonic wave release gate
/// (`wave_index` in `1..=3`). Unsold packs from earlier waves remain available.
#[must_use]
pub const fn compute_wave_unlocked_quantity(quarter_quantity: u64, wave_index: u8) -> u64 {
    match wave_index {
        0 => 0,
        1 => quarter_quantity.div_ceil(3),
        2 => quarter_quantity.saturating_mul(2).div_ceil(3),
        _ => quarter_quantity,
    }
}

/// Compute the new `window_starting_quantity` `W'` for an `origin = 'surge'` drip of `drip`
/// packs that preserves `R/W` without price-crash buyer's strikes, floored at `r_eff = 0.15`
/// so `R = 0` never divides by zero (`W' = ceil((R + drip) / r_eff)`).
#[must_use]
pub fn compute_surge_window_starting(remaining: u64, window_starting: u64, drip: u64) -> u64 {
    let next_remaining = remaining.saturating_add(drip);
    if window_starting == 0 || next_remaining == 0 {
        return next_remaining.max(1);
    }
    // Check if R / W >= 0.15  <=>  20 * R >= 3 * W.
    if u128::from(remaining) * 20 >= u128::from(window_starting) * 3 {
        // W' = ceil(W * (R + d) / R)
        let num = u128::from(window_starting) * u128::from(next_remaining);
        let den = u128::from(remaining);
        let w_prime = num.div_ceil(den);
        u64::try_from(w_prime)
            .unwrap_or(u64::MAX)
            .max(next_remaining)
    } else {
        // Floor ratio r_eff = 3/20 (0.15) => W' = ceil(20 * (R + d) / 3).
        let num = u128::from(next_remaining) * 20;
        let w_prime = num.div_ceil(3);
        u64::try_from(w_prime)
            .unwrap_or(u64::MAX)
            .max(next_remaining)
    }
}

/// Bounded `+/- 10%` quarterly auto-PID step adjusting supply coefficient `C` toward the
/// `72%..78%` sell-through target band.
#[must_use]
pub fn compute_pid_next_c(current_c: u32, observed_sell_through_bps: u32) -> u32 {
    if current_c == 0 {
        return DEFAULT_SUPPLY_COEFFICIENT_C;
    }
    if (TARGET_SELL_THROUGH_MIN_BPS..=TARGET_SELL_THROUGH_MAX_BPS)
        .contains(&observed_sell_through_bps)
    {
        return current_c;
    }
    let target_mid = 7500u64;
    let raw = ((u64::from(current_c) * u64::from(observed_sell_through_bps)) + (target_mid / 2))
        / target_mid;
    let min_step = ((u64::from(current_c) * 90) + 50) / 100;
    let max_step = ((u64::from(current_c) * 110) + 50) / 100;
    u32::try_from(raw.clamp(min_step.max(1), max_step.max(1))).unwrap_or(current_c)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyError {
    ZeroDenominator,
    InvalidWindow,
    InvalidModifier,
    InvalidRecipe,
    UnavailableQuantity,
    Amount(AmountError),
}

impl fmt::Display for PolicyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::ZeroDenominator => "rational denominator must be positive",
            Self::InvalidWindow => "invalid product pricing window",
            Self::InvalidModifier => "product modifier must be positive",
            Self::InvalidRecipe => "recipe candidate count and expected copies must be positive",
            Self::UnavailableQuantity => {
                "requested pack quantity is unavailable or exceeds request bounds"
            }
            Self::Amount(_) => "policy result exceeds supported application quantity precision",
        })
    }
}

impl std::error::Error for PolicyError {}

impl From<AmountError> for PolicyError {
    fn from(error: AmountError) -> Self {
        Self::Amount(error)
    }
}

/// Normalized nonnegative rational; intermediate arithmetic does not round card values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rational {
    numerator: BigUint,
    denominator: BigUint,
}

/// Exact valuation fractions have a larger intermediate bound than asset amounts.
/// Both components use canonical reduced decimal strings, matching Postgres.
pub const MAX_RATIONAL_DIGITS: usize = 8192;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RationalWire {
    numerator: String,
    denominator: String,
}

impl Serialize for Rational {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let wire = RationalWire {
            numerator: self.numerator.to_str_radix(10),
            denominator: self.denominator.to_str_radix(10),
        };
        if wire.numerator.len() > MAX_RATIONAL_DIGITS
            || wire.denominator.len() > MAX_RATIONAL_DIGITS
        {
            return Err(serde::ser::Error::custom(
                "exact valuation exceeds wire precision",
            ));
        }
        wire.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Rational {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire: RationalWire = crate::provider_json::object(deserializer)?;
        let parse = |text: &str| -> Result<BigUint, D::Error> {
            if text.is_empty()
                || text.len() > MAX_RATIONAL_DIGITS
                || (text.len() > 1 && text.starts_with('0'))
                || !text.bytes().all(|byte| byte.is_ascii_digit())
            {
                return Err(de::Error::custom(
                    "expected exact canonical valuation component",
                ));
            }
            BigUint::parse_bytes(text.as_bytes(), 10)
                .ok_or_else(|| de::Error::custom("invalid valuation component"))
        };
        let numerator = parse(&wire.numerator)?;
        let denominator = parse(&wire.denominator)?;
        let value =
            Self::normalized(numerator.clone(), denominator.clone()).map_err(de::Error::custom)?;
        if value.numerator != numerator || value.denominator != denominator {
            return Err(de::Error::custom("valuation fraction must be reduced"));
        }
        Ok(value)
    }
}

impl Rational {
    pub fn new(numerator: Amount, denominator: Amount) -> Result<Self, PolicyError> {
        Self::normalized(numerator.integer().clone(), denominator.integer().clone())
    }

    fn normalized(numerator: BigUint, denominator: BigUint) -> Result<Self, PolicyError> {
        if denominator.is_zero() {
            return Err(PolicyError::ZeroDenominator);
        }
        let (mut left, mut right) = (numerator.clone(), denominator.clone());
        while !right.is_zero() {
            (left, right) = (right.clone(), left % right);
        }
        Ok(Self {
            numerator: numerator / &left,
            denominator: denominator / left,
        })
    }

    pub fn whole(value: Amount) -> Self {
        Self {
            numerator: value.integer().clone(),
            denominator: BigUint::one(),
        }
    }

    pub fn add(&self, other: &Self) -> Self {
        // Both denominators are positive by construction.
        let numerator = &self.numerator * &other.denominator + &other.numerator * &self.denominator;
        let denominator = &self.denominator * &other.denominator;
        Self::normalize_positive(numerator, denominator)
    }

    pub fn multiply(&self, other: &Self) -> Self {
        Self::normalize_positive(
            &self.numerator * &other.numerator,
            &self.denominator * &other.denominator,
        )
    }

    fn normalize_positive(numerator: BigUint, denominator: BigUint) -> Self {
        let (mut left, mut right) = (numerator.clone(), denominator.clone());
        while !right.is_zero() {
            (left, right) = (right.clone(), left % right);
        }
        Self {
            numerator: numerator / &left,
            denominator: denominator / left,
        }
    }

    pub fn divide(&self, other: &Self) -> Result<Self, PolicyError> {
        Self::normalized(
            &self.numerator * &other.denominator,
            &self.denominator * &other.numerator,
        )
    }

    pub fn ceil(&self) -> Result<Amount, PolicyError> {
        Ok(Amount::from_biguint(
            (&self.numerator + &self.denominator - BigUint::one()) / &self.denominator,
        )?)
    }

    pub fn compare(&self, other: &Self) -> Ordering {
        (&self.numerator * &other.denominator).cmp(&(&other.numerator * &self.denominator))
    }
}

/// Inputs are pinned to an immutable policy and current aggregate stock revision by persistence.
#[derive(Debug, Clone)]
pub struct PricingWindow {
    starting: Amount,
    remaining: Amount,
    normal: Amount,
    modifier: Rational,
    curve: PricingCurveKind,
}

impl PricingWindow {
    pub fn new(
        starting: Amount,
        remaining: Amount,
        normal: Amount,
        modifier: Rational,
    ) -> Result<Self, PolicyError> {
        Self::new_with_curve(
            starting,
            remaining,
            normal,
            modifier,
            PricingCurveKind::ScarcityDepletionV1,
        )
    }

    /// Construct a pricing window with an explicit curve (`v1` linear or `v2-smooth` 3.5x convex).
    pub fn new_with_curve(
        starting: Amount,
        remaining: Amount,
        normal: Amount,
        modifier: Rational,
        curve: PricingCurveKind,
    ) -> Result<Self, PolicyError> {
        if starting.is_zero() || normal.is_zero() || remaining > starting {
            return Err(PolicyError::InvalidWindow);
        }
        if modifier.numerator.is_zero() {
            return Err(PolicyError::InvalidModifier);
        }
        Ok(Self {
            starting,
            remaining,
            normal,
            modifier,
            curve,
        })
    }

    /// Baseline valuation price decoupled from the `3.5x` depletion tail (capped at
    /// `1.0x * base * modifier * scarcity`), used by `assess_asset`.
    pub fn baseline_assessment_quote(&self) -> Result<Amount, PolicyError> {
        let scarcity = self.scarcity_factor()?;
        Rational::whole(1000.into())
            .multiply(&self.modifier)
            .multiply(&scarcity)
            .ceil()
    }

    /// At sold-out stock this is an explicit valuation-only price, never a purchase permission.
    pub fn valuation_quote(&self) -> Result<Amount, PolicyError> {
        self.quote_at(&self.remaining)
    }

    fn scarcity_factor(&self) -> Result<Rational, PolicyError> {
        let scarcity = Rational::new(self.normal.clone(), self.starting.clone())?;
        let floor = match self.curve {
            PricingCurveKind::ScarcityDepletionV1 => Rational::whole(1.into()),
            PricingCurveKind::ScarcityDepletionV2Smooth => Rational::new(
                u64::from(OVERSTOCK_FLOOR_NUMERATOR).into(),
                u64::from(OVERSTOCK_FLOOR_DENOMINATOR).into(),
            )?,
        };
        if scarcity.compare(&floor) == Ordering::Less {
            Ok(floor)
        } else {
            Ok(scarcity)
        }
    }

    fn quote_at(&self, remaining: &Amount) -> Result<Amount, PolicyError> {
        let scarcity = self.scarcity_factor()?;
        let multiplier = match self.curve {
            PricingCurveKind::ScarcityDepletionV1 => {
                let depletion =
                    Rational::new(self.starting.checked_sub(remaining)?, self.starting.clone())?;
                Rational::whole(1.into()).add(&depletion)
            }
            PricingCurveKind::ScarcityDepletionV2Smooth => {
                let w = self.starting.integer();
                let r = remaining.integer();
                // Linear segment for r = R/W >= 0.30 <=> 10*R >= 3*W: mult = (2W - R) / W.
                if r * BigUint::from(10u32) >= w * BigUint::from(3u32) {
                    Rational::normalized(w * BigUint::from(2u32) - r, w.clone())?
                } else {
                    // C1-smooth quadratic tail for 10*R < 3*W:
                    // (2 - r) + 1.5*(1 - 10r/3)^2 = (21*W^2 - 66*W*R + 100*R^2) / (6*W^2).
                    let w2 = w * w;
                    let r2 = r * r;
                    let wr = w * r;
                    let num = &w2 * BigUint::from(21u32) + &r2 * BigUint::from(100u32)
                        - &wr * BigUint::from(66u32);
                    let den = &w2 * BigUint::from(6u32);
                    Rational::normalized(num, den)?
                }
            }
        };
        Rational::whole(1000.into())
            .multiply(&self.modifier)
            .multiply(&scarcity)
            .multiply(&multiplier)
            .ceil()
    }

    /// Each unit uses the next stock level; bulk purchase cannot bypass depletion pricing.
    pub fn purchase_total(&self, quantity: u32) -> Result<Amount, PolicyError> {
        if quantity == 0
            || quantity > MAX_PACKS_PER_PURCHASE
            || Amount::from(u64::from(quantity)) > self.remaining
        {
            return Err(PolicyError::UnavailableQuantity);
        }
        let mut total = Amount::from(0);
        for index in 0..quantity {
            total = total.checked_add(
                &self.quote_at(&self.remaining.checked_sub(&u64::from(index).into())?)?,
            )?;
        }
        Ok(total)
    }
}

/// Allocate P/(N*expected copies), keeping exact fractions for whole-bundle restrictions.
pub fn card_value(
    pack_price: Amount,
    candidates: Amount,
    expected_copies: Rational,
) -> Result<Rational, PolicyError> {
    if pack_price.is_zero() || candidates.is_zero() || expected_copies.numerator.is_zero() {
        return Err(PolicyError::InvalidRecipe);
    }
    Rational::whole(pack_price).divide(&Rational::whole(candidates).multiply(&expected_copies))
}

/// Current direct trades require outgoing value between 60% and 140% of incoming value.
pub fn outgoing_allowed(outgoing: &Rational, incoming: &Rational) -> bool {
    let scaled = outgoing.multiply(&Rational::whole(5.into()));
    scaled.compare(&incoming.multiply(&Rational::whole(3.into()))) != Ordering::Less
        && scaled.compare(&incoming.multiply(&Rational::whole(7.into()))) != Ordering::Greater
}

/// Earlier settlement receipts recorded a one-sided 130% limit.
pub(crate) fn legacy_outgoing_allowed(outgoing: &Rational, incoming: &Rational) -> bool {
    outgoing
        .multiply(&Rational::whole(10.into()))
        .compare(&incoming.multiply(&Rational::whole(13.into())))
        != Ordering::Greater
}

/// Resting order on the Marketplace book (bid or ask) eligible for server auto-crossing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestingBookOrder {
    pub order_id: String,
    pub account_id: String,
    pub remaining_quantity: u64,
    pub unit_price_coins: u64,
}

/// One executed fill produced by server auto-crossing at the resting maker's price.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoCrossFill {
    pub resting_order_id: String,
    pub counterparty_account_id: String,
    pub quantity: u64,
    pub execution_unit_price_coins: u64,
    pub gross_coins: u64,
    pub fee_coins: u64,
    pub seller_net_coins: u64,
}

/// Aggregate result of auto-crossing an incoming sell listing or buy order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoCrossOutcome {
    pub fills: Vec<AutoCrossFill>,
    pub filled_quantity: u64,
    pub remaining_quantity: u64,
    pub total_gross_coins: u64,
    pub total_fee_coins: u64,
}

/// Match an incoming sell listing against resting open buy orders (`resting_bids` sorted
/// highest bid first, FIFO). Fills execute at each resting buyer's bid price (price
/// improvement for the incoming seller, zero leftover escrow rebate, `buyer_id != seller_id`).
#[must_use]
pub fn cross_sell_against_bids(
    seller_account_id: &str,
    sell_quantity: u64,
    ask_unit_price_coins: u64,
    resting_bids: &mut [RestingBookOrder],
) -> AutoCrossOutcome {
    let mut remaining = sell_quantity;
    let mut fills = Vec::new();
    let mut filled_quantity = 0u64;
    let mut total_gross_coins = 0u64;
    let mut total_fee_coins = 0u64;

    for bid in resting_bids.iter_mut() {
        if remaining == 0 {
            break;
        }
        if bid.remaining_quantity == 0
            || bid.account_id == seller_account_id
            || bid.unit_price_coins < ask_unit_price_coins
        {
            continue;
        }
        let qty = remaining.min(bid.remaining_quantity);
        let gross = qty.saturating_mul(bid.unit_price_coins);
        let fee = marketplace_fee_coins(bid.unit_price_coins, gross);
        let seller_net = gross.saturating_sub(fee);
        bid.remaining_quantity -= qty;
        remaining -= qty;
        filled_quantity = filled_quantity.saturating_add(qty);
        total_gross_coins = total_gross_coins.saturating_add(gross);
        total_fee_coins = total_fee_coins.saturating_add(fee);
        fills.push(AutoCrossFill {
            resting_order_id: bid.order_id.clone(),
            counterparty_account_id: bid.account_id.clone(),
            quantity: qty,
            execution_unit_price_coins: bid.unit_price_coins,
            gross_coins: gross,
            fee_coins: fee,
            seller_net_coins: seller_net,
        });
    }

    AutoCrossOutcome {
        fills,
        filled_quantity,
        remaining_quantity: remaining,
        total_gross_coins,
        total_fee_coins,
    }
}

/// Match an incoming buy order against resting unit-priced sell listings (`resting_asks` sorted
/// lowest ask first, FIFO). Fills execute at each resting seller's ask price (price improvement
/// for the incoming buyer; buyer keeps the saved difference un-escrowed, `seller_id != buyer_id`).
#[must_use]
pub fn cross_buy_against_asks(
    buyer_account_id: &str,
    buy_quantity: u64,
    bid_unit_price_coins: u64,
    resting_asks: &mut [RestingBookOrder],
) -> AutoCrossOutcome {
    let mut remaining = buy_quantity;
    let mut fills = Vec::new();
    let mut filled_quantity = 0u64;
    let mut total_gross_coins = 0u64;
    let mut total_fee_coins = 0u64;

    for ask in resting_asks.iter_mut() {
        if remaining == 0 {
            break;
        }
        if ask.remaining_quantity == 0
            || ask.account_id == buyer_account_id
            || ask.unit_price_coins > bid_unit_price_coins
        {
            continue;
        }
        let qty = remaining.min(ask.remaining_quantity);
        let gross = qty.saturating_mul(ask.unit_price_coins);
        let fee = marketplace_fee_coins(ask.unit_price_coins, gross);
        let seller_net = gross.saturating_sub(fee);
        ask.remaining_quantity -= qty;
        remaining -= qty;
        filled_quantity = filled_quantity.saturating_add(qty);
        total_gross_coins = total_gross_coins.saturating_add(gross);
        total_fee_coins = total_fee_coins.saturating_add(fee);
        fills.push(AutoCrossFill {
            resting_order_id: ask.order_id.clone(),
            counterparty_account_id: ask.account_id.clone(),
            quantity: qty,
            execution_unit_price_coins: ask.unit_price_coins,
            gross_coins: gross,
            fee_coins: fee,
            seller_net_coins: seller_net,
        });
    }

    AutoCrossOutcome {
        fills,
        filled_quantity,
        remaining_quantity: remaining,
        total_gross_coins,
        total_fee_coins,
    }
}

#[cfg(test)]
mod wire_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn valuation_wire_never_rounds_or_accepts_noncanonical_fractions() {
        let value: Rational =
            serde_json::from_value(json!({"numerator":"2000","denominator":"3"})).unwrap();
        assert_eq!(
            serde_json::to_value(value).unwrap(),
            json!({"numerator":"2000","denominator":"3"})
        );
        for invalid in [
            json!({"numerator":1,"denominator":"3"}),
            json!({"numerator":"1","denominator":"0"}),
            json!({"numerator":"01","denominator":"3"}),
            json!({"numerator":"2","denominator":"6"}),
            json!({"numerator":"0","denominator":"2"}),
            json!({"numerator":"1.5","denominator":"1"}),
        ] {
            assert!(serde_json::from_value::<Rational>(invalid).is_err());
        }
        let huge = "9".repeat(100);
        assert!(
            serde_json::from_value::<Rational>(json!({"numerator":huge,"denominator":"1"})).is_ok()
        );
        assert!(
            serde_json::from_value::<Rational>(
                json!({"numerator":"9".repeat(MAX_RATIONAL_DIGITS+1),"denominator":"1"})
            )
            .is_err()
        );
    }

    #[test]
    fn smooth_v2_curve_matches_exact_integral_continuity_and_surge_floor() {
        let w = 1000u64;
        let win = |r: u64| {
            PricingWindow::new_with_curve(
                w.into(),
                r.into(),
                w.into(),
                Rational::whole(1.into()),
                PricingCurveKind::ScarcityDepletionV2Smooth,
            )
            .unwrap()
        };
        assert_eq!(win(1000).valuation_quote().unwrap(), 1000.into());
        assert_eq!(win(300).valuation_quote().unwrap(), 1700.into());
        assert_eq!(win(0).valuation_quote().unwrap(), 3500.into());
        // Decoupled assessment never inherits the 3.5x depletion tail.
        assert_eq!(win(0).baseline_assessment_quote().unwrap(), 1000.into());

        // Full-window discrete purchase total across 1,000 packs averages ~1,650 coins/pack.
        let total = win(1000).purchase_total(1000).unwrap();
        let total_u64: u64 = total.to_string().parse().unwrap();
        assert!(
            (1_648_000..=1_652_000).contains(&total_u64),
            "total={total_u64}"
        );

        // Surge drip with R = 0 uses floor r_eff = 0.15 without division by zero.
        let w_prime = compute_surge_window_starting(0, 1000, 150);
        assert_eq!(w_prime, 1000);
        let after_surge = PricingWindow::new_with_curve(
            w_prime.into(),
            150u64.into(),
            w_prime.into(),
            Rational::whole(1.into()),
            PricingCurveKind::ScarcityDepletionV2Smooth,
        )
        .unwrap();
        assert_eq!(after_surge.valuation_quote().unwrap(), 2225.into());

        // Seller-deducted 3% Marketplace fee exempts unit_price < 25 or order_total < 34.
        assert_eq!(marketplace_fee_coins(10, 40), 0); // 4x 10-coin common playset exempt
        assert_eq!(marketplace_fee_coins(25, 25), 0); // no 4% cliff at 25
        assert_eq!(marketplace_fee_coins(34, 34), 1); // 3% starts cleanly at 34
        assert_eq!(marketplace_fee_coins(1000, 1000), 30);

        // Bounded 0.60x overstock/clearance floor on Smooth V2 (W > N discounts down to 600 coins).
        let overstock_mild = PricingWindow::new_with_curve(
            1250u64.into(),
            1250u64.into(),
            1000u64.into(),
            Rational::whole(1.into()),
            PricingCurveKind::ScarcityDepletionV2Smooth,
        )
        .unwrap();
        assert_eq!(overstock_mild.valuation_quote().unwrap(), 800.into());
        let overstock_floor = PricingWindow::new_with_curve(
            2000u64.into(),
            2000u64.into(),
            1000u64.into(),
            Rational::whole(1.into()),
            PricingCurveKind::ScarcityDepletionV2Smooth,
        )
        .unwrap();
        assert_eq!(overstock_floor.valuation_quote().unwrap(), 600.into());

        // Deep-Cut eligibility: >= 5 years old AND >= 6 quarters since last drop.
        assert!(is_deep_cut_eligible(2016, 2026, None));
        assert!(is_deep_cut_eligible(2016, 2026, Some(6)));
        assert!(!is_deep_cut_eligible(2016, 2026, Some(5)));
        assert!(!is_deep_cut_eligible(2023, 2026, None));

        // 2+2+1 (5-slot) quarterly ballot + 2-set Automatic Crucible block (24% Crucible / 76% voted).
        let winners = vec![
            QuarterlyBallotWinner {
                set_code: "fdn".into(),
                slot_kind: QuarterlyBallotSlotKind::Premier,
                approval_votes: 500,
                modifier_numerator: 1,
                modifier_denominator: 1,
            },
            QuarterlyBallotWinner {
                set_code: "dsk".into(),
                slot_kind: QuarterlyBallotSlotKind::Premier,
                approval_votes: 300,
                modifier_numerator: 1,
                modifier_denominator: 1,
            },
            QuarterlyBallotWinner {
                set_code: "mh3".into(),
                slot_kind: QuarterlyBallotSlotKind::Supplemental,
                approval_votes: 600,
                modifier_numerator: 2,
                modifier_denominator: 1,
            },
            QuarterlyBallotWinner {
                set_code: "ltr".into(),
                slot_kind: QuarterlyBallotSlotKind::Supplemental,
                approval_votes: 400,
                modifier_numerator: 1,
                modifier_denominator: 1,
            },
            QuarterlyBallotWinner {
                set_code: "isd".into(),
                slot_kind: QuarterlyBallotSlotKind::DeepCut,
                approval_votes: 350,
                modifier_numerator: 1,
                modifier_denominator: 1,
            },
            QuarterlyBallotWinner {
                set_code: "akh".into(),
                slot_kind: QuarterlyBallotSlotKind::Crucible,
                approval_votes: 0,
                modifier_numerator: 1,
                modifier_denominator: 1,
            },
            QuarterlyBallotWinner {
                set_code: "hou".into(),
                slot_kind: QuarterlyBallotSlotKind::Crucible,
                approval_votes: 0,
                modifier_numerator: 1,
                modifier_denominator: 1,
            },
        ];
        let allocs =
            compute_quarterly_allocations(&winners, 1000, DEFAULT_SUPPLY_COEFFICIENT_C).unwrap();
        assert_eq!(allocs.len(), 7);
        assert_eq!(allocs.iter().map(|a| a.share_bps).sum::<u32>(), 10_000);
        // 2-set Crucible block gets exactly 2 * 1,200 = 2,400 bps (1,200 each), 50/75/100 waves.
        assert_eq!(allocs[5].share_bps, 1_200);
        assert_eq!(allocs[6].share_bps, 1_200);
        assert_eq!(
            allocs[5].wave_unlocks[0],
            allocs[5].pack_quantity.div_ceil(2)
        );
        assert_eq!(
            allocs[5].wave_unlocks[1],
            (allocs[5].pack_quantity * 3).div_ceil(4)
        );
        assert_eq!(allocs[5].wave_unlocks[2], allocs[5].pack_quantity);
        // Voted sets receive the remaining 7,600 bps and standard ceil(33/67/100) waves.
        let voted_bps: u32 = allocs[0..5].iter().map(|a| a.share_bps).sum();
        assert_eq!(voted_bps, 7_600);
        assert_eq!(
            allocs[0].wave_unlocks[0],
            allocs[0].pack_quantity.div_ceil(3)
        );
        // MH3 (m = 2) gets half as many raw packs per coin budget as a 1x set.
        assert!(allocs[2].pack_quantity * 2 <= allocs[2].coin_budget / 1000 + 2);

        // 3-set Crucible block caps at 30% (3,000 bps = 1,000 bps each), leaving 70% for voted slots.
        let three_set_crucible = vec![
            QuarterlyBallotWinner {
                set_code: "fdn".into(),
                slot_kind: QuarterlyBallotSlotKind::Premier,
                approval_votes: 100,
                modifier_numerator: 1,
                modifier_denominator: 1,
            },
            QuarterlyBallotWinner {
                set_code: "ths".into(),
                slot_kind: QuarterlyBallotSlotKind::Crucible,
                approval_votes: 0,
                modifier_numerator: 1,
                modifier_denominator: 1,
            },
            QuarterlyBallotWinner {
                set_code: "bng".into(),
                slot_kind: QuarterlyBallotSlotKind::Crucible,
                approval_votes: 0,
                modifier_numerator: 1,
                modifier_denominator: 1,
            },
            QuarterlyBallotWinner {
                set_code: "jou".into(),
                slot_kind: QuarterlyBallotSlotKind::Crucible,
                approval_votes: 0,
                modifier_numerator: 1,
                modifier_denominator: 1,
            },
        ];
        let capped =
            compute_quarterly_allocations(&three_set_crucible, 1000, DEFAULT_SUPPLY_COEFFICIENT_C)
                .unwrap();
        assert_eq!(capped[0].share_bps, 7_000);
        assert_eq!(capped[1].share_bps, 1_000);
        assert_eq!(capped[2].share_bps, 1_000);
        assert_eq!(capped[3].share_bps, 1_000);

        // Bounded +/-10% PID targets 72%..78%.
        assert_eq!(compute_pid_next_c(76, 7500), 76);
        assert_eq!(compute_pid_next_c(76, 9500), 84); // +10% cap
        assert_eq!(compute_pid_next_c(76, 5000), 68); // -10% cap
    }

    #[test]
    fn autocross_sell_and_buy_give_maker_price_improvement_and_block_self_trades() {
        // Incoming sell of 3 copies at 150 crosses a resting bid of 2 @ 165 (skips own bid @ 200),
        // executes at 165 (price improvement for seller), burns 3% fee, and rests 1 copy.
        let mut bids = vec![
            RestingBookOrder {
                order_id: "self-bid".into(),
                account_id: "seller-a".into(),
                remaining_quantity: 5,
                unit_price_coins: 200,
            },
            RestingBookOrder {
                order_id: "top-bid".into(),
                account_id: "buyer-b".into(),
                remaining_quantity: 2,
                unit_price_coins: 165,
            },
            RestingBookOrder {
                order_id: "low-bid".into(),
                account_id: "buyer-c".into(),
                remaining_quantity: 4,
                unit_price_coins: 120,
            },
        ];
        let sell_out = cross_sell_against_bids("seller-a", 3, 150, &mut bids);
        assert_eq!(sell_out.filled_quantity, 2);
        assert_eq!(sell_out.remaining_quantity, 1);
        assert_eq!(sell_out.fills.len(), 1);
        assert_eq!(sell_out.fills[0].execution_unit_price_coins, 165);
        assert_eq!(sell_out.total_gross_coins, 330);
        assert_eq!(sell_out.total_fee_coins, 9); // floor(330 * 3 / 100)
        assert_eq!(sell_out.fills[0].seller_net_coins, 321);
        assert_eq!(bids[0].remaining_quantity, 5); // self-bid untouched
        assert_eq!(bids[1].remaining_quantity, 0);

        // Incoming buy of 3 copies at 140 crosses a resting ask of 2 @ 125 (skips own ask @ 100),
        // executes at 125 (buyer saves 30 coins un-escrowed), and leaves 1 copy to escrow at 140.
        let mut asks = vec![
            RestingBookOrder {
                order_id: "self-ask".into(),
                account_id: "buyer-x".into(),
                remaining_quantity: 2,
                unit_price_coins: 100,
            },
            RestingBookOrder {
                order_id: "best-ask".into(),
                account_id: "seller-y".into(),
                remaining_quantity: 2,
                unit_price_coins: 125,
            },
            RestingBookOrder {
                order_id: "high-ask".into(),
                account_id: "seller-z".into(),
                remaining_quantity: 2,
                unit_price_coins: 175,
            },
        ];
        let buy_out = cross_buy_against_asks("buyer-x", 3, 140, &mut asks);
        assert_eq!(buy_out.filled_quantity, 2);
        assert_eq!(buy_out.remaining_quantity, 1);
        assert_eq!(buy_out.fills[0].execution_unit_price_coins, 125);
        assert_eq!(buy_out.total_gross_coins, 250);
        assert_eq!(buy_out.total_fee_coins, 7); // floor(250 * 3 / 100)
        assert_eq!(asks[0].remaining_quantity, 2); // self-ask untouched
        assert_eq!(asks[1].remaining_quantity, 0);
    }
}
