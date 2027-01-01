//! Unified Magic Sealed Product Catalog supporting every authentic Magic product line
//! (Draft/Play/Set/Collector/Jumpstart/Promo Boosters, Prerelease Packs, Booster Boxes,
//! Bundles, Gift Bundles, Commander Precon Decks, Starter Kits, Secret Lair Drops, and
//! Box Sets/Vaults).
//!
//! Design invariants:
//! - Every product uses real Magic pull-rate sheets (integer weights, zero floats) and/or
//!   fixed card lists, matching MTGJSON `sealedProduct` + `booster` recipes.
//! - Base coin prices scale proportionally from real retail/MSRP relative to a `1,000`-coin
//!   standard Play/Draft Booster (`$5.00` reference).
//! - Multi-pack and fixed-content products draw `pack_equivalent_units` from the set's shared
//!   Smooth V2 Supply Shop scarcity budget so buying boxes, bundles, or precons can never
//!   bypass Smooth V2 depletion or create infinite arbitrage loops.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Standard Play/Draft Booster reference price in coins (`1,000` coins = `$5.00` baseline).
pub const STANDARD_BOOSTER_BASE_COINS: u64 = 1_000;
pub const STANDARD_BOOSTER_REFERENCE_USD_CENTS: u64 = 500;

/// All 22 canonical real Magic sealed product lines supported by the Supply Shop and Events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SealedProductLine {
    DraftBooster,
    PlayBooster,
    SetBooster,
    CollectorBooster,
    JumpstartBooster,
    ThemeBooster,
    MicroBooster,
    PromoPack,
    TournamentPack,
    PrereleasePack,
    BoosterBox,
    Bundle,
    GiftBundle,
    CommanderDeck,
    PreconDeck,
    StarterKit,
    DuelDeck,
    SecretLair,
    BoxSet,
    AnthologyBox,
    MultiplayerBox,
    SealedCase,
}

/// All 23 canonical reusable 3D procedural product-line forms (`packages/sealed-products/`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SealedProductModelKind {
    ThemeBooster,
    CollectorDisplayBox,
    PlaneswalkerWindowBox,
    SceneBox,
    SpellbookVault,
    BoosterPack,
    PrereleasePack,
    BoosterBox,
    BundleBox,
    CommanderPreconBox,
    StarterKitBox,
    SecretLairSleeve,
    CollectorVaultBox,
    VintageDeckBox,
    MultiplayerBoardBox,
    MasterCarton,
    ModernDeckBox,
    DraftMultipack,
    CollectorTin,
    ToolkitBox,
    MultiDeckDisplay,
    SecretLairBundleBox,
    ModernTournamentPack,
}

/// Explicit legality scope so memorabilia & Un-sets stay clear of competitive formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SealedLegalityScope {
    #[default]
    TournamentLegal,
    CasualUnSet,
    MemorabiliaGoldBorder,
}

impl SealedProductLine {
    /// Map any of the 22 Magic product lines to its canonical reusable 3D physical model form.
    #[must_use]
    pub const fn physical_model_kind(self) -> SealedProductModelKind {
        match self {
            Self::DraftBooster
            | Self::PlayBooster
            | Self::SetBooster
            | Self::CollectorBooster
            | Self::JumpstartBooster
            | Self::MicroBooster
            | Self::PromoPack => SealedProductModelKind::BoosterPack,
            Self::ThemeBooster => SealedProductModelKind::ThemeBooster,
            Self::TournamentPack => SealedProductModelKind::VintageDeckBox,
            Self::PreconDeck => SealedProductModelKind::ModernDeckBox,
            Self::PrereleasePack => SealedProductModelKind::PrereleasePack,
            Self::BoosterBox => SealedProductModelKind::BoosterBox,
            Self::Bundle | Self::GiftBundle => SealedProductModelKind::BundleBox,
            Self::BoxSet | Self::AnthologyBox => SealedProductModelKind::CollectorVaultBox,
            Self::CommanderDeck => SealedProductModelKind::CommanderPreconBox,
            Self::StarterKit | Self::DuelDeck => SealedProductModelKind::StarterKitBox,
            Self::SecretLair => SealedProductModelKind::SecretLairSleeve,
            Self::MultiplayerBox => SealedProductModelKind::MultiplayerBoardBox,
            Self::SealedCase => SealedProductModelKind::MasterCarton,
        }
    }

    /// Default equivalent Smooth V2 Supply Shop pack units consumed when purchasing one SKU.
    #[must_use]
    pub const fn default_pack_equivalent_units(self) -> u32 {
        match self {
            Self::DraftBooster
            | Self::PlayBooster
            | Self::SetBooster
            | Self::JumpstartBooster
            | Self::MicroBooster
            | Self::PromoPack => 1,
            Self::ThemeBooster => 2,
            Self::PreconDeck => 3,
            Self::TournamentPack | Self::StarterKit | Self::DuelDeck => 4,
            Self::CollectorBooster | Self::MultiplayerBox => 5,
            Self::PrereleasePack | Self::AnthologyBox => 6,
            Self::SecretLair => 8,
            Self::Bundle | Self::CommanderDeck | Self::BoxSet => 9,
            Self::GiftBundle => 14,
            Self::BoosterBox => 36,
            Self::SealedCase => 216,
        }
    }

    /// Canonical MSRP-proportional base coin price derived from `msrp_usd_cents`
    /// relative to the `$5.00 = 1,000 coins` Play/Draft Booster baseline.
    #[must_use]
    pub fn coins_from_msrp_usd_cents(msrp_usd_cents: u32) -> u64 {
        let scaled = u128::from(msrp_usd_cents) * u128::from(STANDARD_BOOSTER_BASE_COINS);
        // Round to nearest whole coin, minimum 1 coin.
        let rounded = (scaled + u128::from(STANDARD_BOOSTER_REFERENCE_USD_CENTS) / 2)
            / u128::from(STANDARD_BOOSTER_REFERENCE_USD_CENTS);
        u64::try_from(rounded.max(1)).unwrap_or(u64::MAX)
    }
}

/// Individual card finish aligned with all 18 WebGL2 card foil treatments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardFinish {
    Nonfoil,
    #[serde(alias = "traditional")]
    Foil,
    Etched,
    Galaxy,
    Surge,
    Fractured,
    Halo,
    Gilded,
    NeonInk,
    PatternFoil,
    DoubleRainbow,
    Confetti,
    OilSlick,
    Textured,
    RaisedFoil,
    Ripple,
    FirstPlace,
    SilverScroll,
}

/// One component inside a sealed product recipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SealedContentComponent {
    /// Expands `quantity` nested sub-boosters by recipe key (e.g., 6 Play Boosters in a Prerelease Pack).
    NestedBooster {
        booster_recipe_key: String,
        quantity: u16,
    },
    /// Draws `count` cards from a weighted pull-rate sheet (e.g., date-stamped foil R/M promo).
    WeightedSheetSlot {
        sheet_key: String,
        count: u16,
        guaranteed_foil: bool,
        date_stamped: bool,
    },
    /// Grants an exact fixed card (e.g., Commander Precon decklist, Secret Lair drop, Starter Kit).
    FixedCard {
        printing_ref: String,
        card_name: String,
        quantity: u16,
        finish: CardFinish,
    },
    /// Non-card physical/display insert metadata (spindown d20, deck divider, storage box).
    AccessoryInsert { insert_kind: String, label: String },
}

/// Weighted card entry inside an MTGJSON-style pull-rate sheet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetWeightEntry {
    pub printing_ref: String,
    pub card_name: String,
    pub finish: CardFinish,
    pub weight: u32,
}

/// Complete recipe for any Magic sealed product SKU.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SealedProductRecipe {
    pub sku_key: String,
    pub set_code: String,
    pub title: String,
    pub product_line: SealedProductLine,
    pub msrp_usd_cents: u32,
    pub base_price_coins: u64,
    pub pack_equivalent_units: u32,
    pub contents: Vec<SealedContentComponent>,
}

/// Opened card grant produced deterministically from a sealed product opening.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedCardGrant {
    pub printing_ref: String,
    pub card_name: String,
    pub finish: CardFinish,
    pub date_stamped: bool,
}

/// Typed errors for sealed product catalog validation, quoting, and opening.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SealedProductError {
    EmptyContents,
    InvalidUnits,
    InsufficientSupply { requested: u64, remaining: u64 },
    MissingSheet { sheet_key: String },
    EmptySheet { sheet_key: String },
    MissingNestedRecipe { recipe_key: String },
    NestingTooDeep,
    MathOverflow,
}

impl std::fmt::Display for SealedProductError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyContents => {
                write!(f, "sealed product recipe has no card-producing contents")
            }
            Self::InvalidUnits => {
                write!(f, "sealed product pack_equivalent_units must be positive")
            }
            Self::InsufficientSupply {
                requested,
                remaining,
            } => write!(
                f,
                "insufficient supply: requested {requested} pack-equivalent units, {remaining} remaining"
            ),
            Self::MissingSheet { sheet_key } => {
                write!(f, "missing weighted pull-rate sheet '{sheet_key}'")
            }
            Self::EmptySheet { sheet_key } => {
                write!(
                    f,
                    "weighted pull-rate sheet '{sheet_key}' has zero total weight"
                )
            }
            Self::MissingNestedRecipe { recipe_key } => {
                write!(f, "missing nested booster recipe '{recipe_key}'")
            }
            Self::NestingTooDeep => write!(f, "sealed product nesting depth exceeded limit"),
            Self::MathOverflow => write!(f, "sealed product pricing arithmetic overflow"),
        }
    }
}

impl std::error::Error for SealedProductError {}

/// Exact Smooth V2 multiplier `(num, den)` matching `policy::PricingCurveKind::ScarcityDepletionV2Smooth`:
/// - For `r = R/W >= 0.30` (`10*R >= 3*W`): `(2W - R) / W`
/// - For `10*R < 3*W`: `(21*W^2 - 66*W*R + 100*R^2) / (6*W^2)`
fn smooth_v2_multiplier_rational(w: u64, r: u64) -> Result<(u128, u128), SealedProductError> {
    if w == 0 || r > w {
        return Err(SealedProductError::InvalidUnits);
    }
    let w128 = u128::from(w);
    let r128 = u128::from(r);
    if r128.saturating_mul(10) >= w128.saturating_mul(3) {
        let num = w128
            .checked_mul(2)
            .and_then(|v| v.checked_sub(r128))
            .ok_or(SealedProductError::MathOverflow)?;
        Ok((num, w128))
    } else {
        let w2 = w128
            .checked_mul(w128)
            .ok_or(SealedProductError::MathOverflow)?;
        let r2 = r128
            .checked_mul(r128)
            .ok_or(SealedProductError::MathOverflow)?;
        let wr = w128
            .checked_mul(r128)
            .ok_or(SealedProductError::MathOverflow)?;
        let num = w2
            .checked_mul(21)
            .and_then(|v| v.checked_add(r2.checked_mul(100)?))
            .and_then(|v| v.checked_sub(wr.checked_mul(66)?))
            .ok_or(SealedProductError::MathOverflow)?;
        let den = w2.checked_mul(6).ok_or(SealedProductError::MathOverflow)?;
        Ok((num, den))
    }
}

/// Standard flagship quarterly print-run reference (pack-units at 1x baseline MAU) used as a
/// fallback when a caller does not pass `relative_supply_ratio_bps` explicitly.
pub const FLAGSHIP_REFERENCE_PACK_UNITS: u64 = 3_500;

/// Relative print-run supply ratio for a Standard Flagship set (`10_000 = 1.00x`).
pub const STANDARD_FLAGSHIP_RATIO_BPS: u32 = 10_000;

const PRINT_SCARCITY_BPS_DEN: u128 = 10_000;
const PRINT_SCARCITY_BPS_MIN: u128 = 10_000;
const PRINT_SCARCITY_BPS_MAX: u128 = 100_000;
const PRINT_SCARCITY_EXPONENT: f64 = 0.65;

/// Compute the deterministic MAU-invariant print-run scarcity multiplier in basis points
/// (`10_000 = 1.00x`, `100_000 = 10.00x`) from a set's historical `relative_supply_ratio_bps`
/// (`10_000 = 1.00x` Flagship Standard, `300 = 0.03x` Alpha):
/// `clamp(floor((10_000 / ratio_bps)^0.65 * 10_000), 10_000, 100_000)`.
///
/// Matches `app.quote_set_pool_sku_coins` in Postgres.
#[must_use]
pub fn print_run_scarcity_bps_from_ratio(relative_supply_ratio_bps: u32) -> u128 {
    if relative_supply_ratio_bps == 0 {
        return PRINT_SCARCITY_BPS_MAX;
    }
    if relative_supply_ratio_bps >= STANDARD_FLAGSHIP_RATIO_BPS {
        return PRINT_SCARCITY_BPS_MIN;
    }
    let ratio = f64::from(STANDARD_FLAGSHIP_RATIO_BPS) / f64::from(relative_supply_ratio_bps);
    // ratio is bounded in (1.0, 10_000.0], so ratio^0.65 * 10_000 is finite, positive, and <= 4_000_000.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let bps = (ratio.powf(PRINT_SCARCITY_EXPONENT) * 10_000.0).floor() as u128;
    bps.clamp(PRINT_SCARCITY_BPS_MIN, PRINT_SCARCITY_BPS_MAX)
}

/// Fallback print-run scarcity multiplier derived from `normal_pack_units` against the
/// `1x` baseline flagship reference (`3_500` pack-units) when `relative_supply_ratio_bps`
/// is not provided explicitly.
#[must_use]
pub fn print_run_scarcity_bps(normal_pack_units: u64) -> u128 {
    if normal_pack_units == 0 || normal_pack_units >= FLAGSHIP_REFERENCE_PACK_UNITS {
        return PRINT_SCARCITY_BPS_MIN;
    }
    let derived_ratio_bps = u32::try_from(
        (u128::from(normal_pack_units) * u128::from(STANDARD_FLAGSHIP_RATIO_BPS))
            / u128::from(FLAGSHIP_REFERENCE_PACK_UNITS),
    )
    .unwrap_or(STANDARD_FLAGSHIP_RATIO_BPS)
    .clamp(1, STANDARD_FLAGSHIP_RATIO_BPS);
    print_run_scarcity_bps_from_ratio(derived_ratio_bps)
}

/// Quote the exact coin price of `quantity` sealed product SKUs against the set's shared
/// Smooth V2 Supply Shop pool (`starting_units = W`, `remaining_units = R`), assuming
/// a fresh drop with no carryover (`N = W`).
///
/// Sums per-unit ceiling prices across all deducted `quantity * pack_equivalent_units`,
/// preserving any base bulk discount on `base_price_coins` while applying automatic
/// softened print-run scarcity (`clamp((1 / R_set)^0.65, 1.00x, 10.00x)`) and Smooth V2 depletion scaling.
pub fn quote_sealed_product_coins(
    recipe: &SealedProductRecipe,
    quantity: u32,
    starting_pack_units: u64,
    remaining_pack_units: u64,
) -> Result<u64, SealedProductError> {
    quote_sealed_product_coins_with_scarcity(
        recipe,
        quantity,
        starting_pack_units,
        remaining_pack_units,
        starting_pack_units,
    )
}

/// Quote the exact coin price of `quantity` sealed product SKUs against the set's shared
/// Smooth V2 Supply Shop pool with fallback `normal_pack_units` scarcity and bounded carryover
/// clearance scaling `max(3/5, N / W)`.
pub fn quote_sealed_product_coins_with_scarcity(
    recipe: &SealedProductRecipe,
    quantity: u32,
    starting_pack_units: u64,
    remaining_pack_units: u64,
    normal_pack_units: u64,
) -> Result<u64, SealedProductError> {
    quote_sealed_product_coins_with_ratio(
        recipe,
        quantity,
        starting_pack_units,
        remaining_pack_units,
        normal_pack_units,
        None,
    )
}

/// Quote the exact coin price of `quantity` sealed product SKUs against the set's shared
/// Smooth V2 Supply Shop pool with MAU-invariant `relative_supply_ratio_bps` scarcity
/// `clamp((10_000 / ratio_bps)^0.65, 1.00x, 10.00x)` and bounded carryover clearance scaling
/// `max(3/5, N / W)`.
pub fn quote_sealed_product_coins_with_ratio(
    recipe: &SealedProductRecipe,
    quantity: u32,
    starting_pack_units: u64,
    remaining_pack_units: u64,
    normal_pack_units: u64,
    relative_supply_ratio_bps: Option<u32>,
) -> Result<u64, SealedProductError> {
    if recipe.pack_equivalent_units == 0
        || recipe.base_price_coins == 0
        || quantity == 0
        || starting_pack_units == 0
        || normal_pack_units == 0
        || remaining_pack_units > starting_pack_units
    {
        return Err(SealedProductError::InvalidUnits);
    }
    let units_needed = u64::from(recipe.pack_equivalent_units)
        .checked_mul(u64::from(quantity))
        .ok_or(SealedProductError::MathOverflow)?;
    if units_needed > u64::from(crate::policy::MAX_PACKS_PER_PURCHASE) {
        return Err(SealedProductError::InvalidUnits);
    }
    if units_needed > remaining_pack_units {
        return Err(SealedProductError::InsufficientSupply {
            requested: units_needed,
            remaining: remaining_pack_units,
        });
    }

    // Automatic softened print-run scarcity multiplier in basis points:
    // clamp((10_000 / ratio_bps)^0.65, 1.00x, 10.00x).
    let print_scarcity_num = match relative_supply_ratio_bps {
        Some(ratio_bps) => print_run_scarcity_bps_from_ratio(ratio_bps),
        None => print_run_scarcity_bps(normal_pack_units),
    };

    // Bounded carryover / clearance multiplier: max(3/5, N / W)
    let w128 = u128::from(starting_pack_units);
    let n128 = u128::from(normal_pack_units);
    let (carryover_num, carryover_den) = if n128.saturating_mul(5) < w128.saturating_mul(3) {
        (3u128, 5u128)
    } else {
        (n128, w128)
    };

    let unit_base_num = u128::from(recipe.base_price_coins);
    let unit_base_den = u128::from(recipe.pack_equivalent_units);
    let mut total_coins: u128 = 0;

    for i in 0..units_needed {
        let r = remaining_pack_units - i;
        let (m_num, m_den) = smooth_v2_multiplier_rational(starting_pack_units, r)?;
        let step_num = unit_base_num
            .checked_mul(m_num)
            .and_then(|v| v.checked_mul(carryover_num))
            .and_then(|v| v.checked_mul(print_scarcity_num))
            .ok_or(SealedProductError::MathOverflow)?;
        let step_den = unit_base_den
            .checked_mul(m_den)
            .and_then(|v| v.checked_mul(carryover_den))
            .and_then(|v| v.checked_mul(PRINT_SCARCITY_BPS_DEN))
            .ok_or(SealedProductError::MathOverflow)?;
        let step_ceil = step_num
            .checked_add(step_den - 1)
            .ok_or(SealedProductError::MathOverflow)?
            / step_den;
        total_coins = total_coins
            .checked_add(step_ceil)
            .ok_or(SealedProductError::MathOverflow)?;
    }

    u64::try_from(total_coins).map_err(|_| SealedProductError::MathOverflow)
}

/// Deterministic counter-mode SHA-256 CSPRNG step for weighted sheet draws.
fn next_u64_from_seed(seed: &[u8; 32], counter: &mut u64) -> u64 {
    let mut hasher = Sha256::new();
    hasher.update(b"spellwake-sealed-open-v1:");
    hasher.update(seed);
    hasher.update(counter.to_be_bytes());
    *counter = counter.wrapping_add(1);
    let digest = hasher.finalize();
    u64::from_be_bytes([
        digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
    ])
}

/// Unbiased rejection-sampled draw in `0..bound`.
fn draw_uniform_u64(seed: &[u8; 32], counter: &mut u64, bound: u64) -> u64 {
    if bound <= 1 {
        return 0;
    }
    let threshold = u64::MAX - (u64::MAX % bound);
    loop {
        let sample = next_u64_from_seed(seed, counter);
        if sample < threshold {
            return sample % bound;
        }
    }
}

/// Deterministically expand any `SealedProductRecipe` (nested boosters, weighted pull-rate
/// sheets, and fixed decklists) into exact `OpenedCardGrant` rows using integer weights.
pub fn open_sealed_product_deterministic(
    recipe: &SealedProductRecipe,
    nested_recipes: &BTreeMap<String, SealedProductRecipe>,
    sheets: &BTreeMap<String, Vec<SheetWeightEntry>>,
    seed: &[u8; 32],
) -> Result<Vec<OpenedCardGrant>, SealedProductError> {
    let mut counter = 0u64;
    let mut grants = Vec::new();
    expand_recipe_recursive(
        recipe,
        nested_recipes,
        sheets,
        seed,
        &mut counter,
        0,
        &mut grants,
    )?;
    if grants.is_empty() {
        return Err(SealedProductError::EmptyContents);
    }
    Ok(grants)
}

fn expand_recipe_recursive(
    recipe: &SealedProductRecipe,
    nested_recipes: &BTreeMap<String, SealedProductRecipe>,
    sheets: &BTreeMap<String, Vec<SheetWeightEntry>>,
    seed: &[u8; 32],
    counter: &mut u64,
    depth: u8,
    out: &mut Vec<OpenedCardGrant>,
) -> Result<(), SealedProductError> {
    if depth > 4 {
        return Err(SealedProductError::NestingTooDeep);
    }
    for component in &recipe.contents {
        match component {
            SealedContentComponent::NestedBooster {
                booster_recipe_key,
                quantity,
            } => {
                let child = nested_recipes.get(booster_recipe_key).ok_or_else(|| {
                    SealedProductError::MissingNestedRecipe {
                        recipe_key: booster_recipe_key.clone(),
                    }
                })?;
                for _ in 0..*quantity {
                    expand_recipe_recursive(
                        child,
                        nested_recipes,
                        sheets,
                        seed,
                        counter,
                        depth + 1,
                        out,
                    )?;
                }
            }
            SealedContentComponent::WeightedSheetSlot {
                sheet_key,
                count,
                guaranteed_foil,
                date_stamped,
            } => {
                let sheet =
                    sheets
                        .get(sheet_key)
                        .ok_or_else(|| SealedProductError::MissingSheet {
                            sheet_key: sheet_key.clone(),
                        })?;
                let total_weight: u64 = sheet.iter().map(|e| u64::from(e.weight)).sum();
                if total_weight == 0 {
                    return Err(SealedProductError::EmptySheet {
                        sheet_key: sheet_key.clone(),
                    });
                }
                for _ in 0..*count {
                    let mut roll = draw_uniform_u64(seed, counter, total_weight);
                    for entry in sheet {
                        let w = u64::from(entry.weight);
                        if w == 0 {
                            continue;
                        }
                        if roll < w {
                            out.push(OpenedCardGrant {
                                printing_ref: entry.printing_ref.clone(),
                                card_name: entry.card_name.clone(),
                                finish: if *guaranteed_foil && entry.finish == CardFinish::Nonfoil {
                                    CardFinish::Foil
                                } else {
                                    entry.finish
                                },
                                date_stamped: *date_stamped,
                            });
                            break;
                        }
                        roll -= w;
                    }
                }
            }
            SealedContentComponent::FixedCard {
                printing_ref,
                card_name,
                quantity,
                finish,
            } => {
                for _ in 0..*quantity {
                    out.push(OpenedCardGrant {
                        printing_ref: printing_ref.clone(),
                        card_name: card_name.clone(),
                        finish: *finish,
                        date_stamped: false,
                    });
                }
            }
            SealedContentComponent::AccessoryInsert { .. } => {}
        }
    }
    Ok(())
}

/// Build an authentic Prerelease Pack recipe (6 set boosters + 1 foil date-stamped R/M promo + spindown).
#[must_use]
pub fn build_prerelease_pack_recipe(
    set_code: &str,
    set_name: &str,
    booster_recipe_key: &str,
    promo_sheet_key: &str,
    msrp_usd_cents: u32,
) -> SealedProductRecipe {
    SealedProductRecipe {
        sku_key: format!("{}-prerelease-pack", set_code.to_ascii_lowercase()),
        set_code: set_code.to_ascii_uppercase(),
        title: format!("{set_name} Prerelease Pack"),
        product_line: SealedProductLine::PrereleasePack,
        msrp_usd_cents,
        base_price_coins: SealedProductLine::coins_from_msrp_usd_cents(msrp_usd_cents),
        pack_equivalent_units: SealedProductLine::PrereleasePack.default_pack_equivalent_units(),
        contents: vec![
            SealedContentComponent::NestedBooster {
                booster_recipe_key: booster_recipe_key.to_owned(),
                quantity: 6,
            },
            SealedContentComponent::WeightedSheetSlot {
                sheet_key: promo_sheet_key.to_owned(),
                count: 1,
                guaranteed_foil: true,
                date_stamped: true,
            },
            SealedContentComponent::AccessoryInsert {
                insert_kind: "spindown_d20".to_owned(),
                label: format!("{set_name} Spindown Life Counter"),
            },
        ],
    }
}

/// One SKU's live availability and Smooth V2 quote against a set's shared `SetSupplyPool`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetSkuOffer {
    pub sku_key: String,
    pub product_line: SealedProductLine,
    pub pack_equivalent_units: u32,
    pub max_purchasable_quantity: u64,
    pub unit_quote_coins: Option<u64>,
}

/// Shared set-level Smooth V2 Supply Pool drawn down in `pack_equivalent_units` across
/// every authentic sealed product line published for that set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetSupplyPool {
    pub set_code: String,
    pub starting_pack_units: u64,
    pub remaining_pack_units: u64,
    pub unlocked_pack_units: u64,
    pub relative_supply_ratio_bps: u32,
    pub slot_kind: crate::policy::QuarterlyBallotSlotKind,
}

impl SetSupplyPool {
    /// Construct a shared set supply pool from a quarterly MAU allocation and the set's
    /// real-world print-run scarcity tier (`StandardPremier = 1.00x`, `Innovation = 0.65x`,
    /// `LimitedCollector = 0.25x`), with Wave 1 initially unlocked (`50%` for Crucible
    /// rotation drops, `33%` ceiling for community ballot drops).
    ///
    /// # Errors
    /// Returns [`SealedProductError::InvalidUnits`] if the resulting pool has zero units.
    pub fn from_quarterly_allocation(
        allocation: &crate::policy::QuarterlySetAllocation,
        tier: crate::policy::PrintRunSupplyTier,
    ) -> Result<Self, SealedProductError> {
        let ratio_bps = tier.relative_supply_ratio_bps();
        let scaled = u128::from(allocation.pack_quantity)
            .checked_mul(u128::from(ratio_bps))
            .ok_or(SealedProductError::MathOverflow)?
            / 10_000u128;
        let starting = u64::try_from(scaled)
            .map_err(|_| SealedProductError::MathOverflow)?
            .max(1);
        let wave1 =
            crate::policy::compute_slot_wave_unlocked_quantity(starting, allocation.slot_kind, 1)
                .max(1);
        Ok(Self {
            set_code: allocation.set_code.to_ascii_uppercase(),
            starting_pack_units: starting,
            remaining_pack_units: starting,
            unlocked_pack_units: wave1.min(starting),
            relative_supply_ratio_bps: ratio_bps,
            slot_kind: allocation.slot_kind,
        })
    }

    /// Advance the monthly wave availability gate (`1..=3`) without resetting Smooth V2 pricing.
    pub fn unlock_wave(&mut self, wave_index: u8) {
        let next = crate::policy::compute_slot_wave_unlocked_quantity(
            self.starting_pack_units,
            self.slot_kind,
            wave_index,
        );
        self.unlocked_pack_units = self
            .unlocked_pack_units
            .max(next)
            .min(self.starting_pack_units);
    }

    /// Pack-equivalent units currently available to buy (bounded by both remaining and wave unlock).
    #[must_use]
    pub fn available_now_units(&self) -> u64 {
        let sold = self
            .starting_pack_units
            .saturating_sub(self.remaining_pack_units);
        self.unlocked_pack_units
            .saturating_sub(sold)
            .min(self.remaining_pack_units)
    }

    /// Compute live offers for all active SKUs belonging to this set.
    /// SKUs for other sets are ignored so sparse vintage sets (e.g. Alpha) naturally expose
    /// only their real product lines while modern sets expose all of theirs.
    #[must_use]
    pub fn offers_for_catalog(&self, catalog: &[SealedProductRecipe]) -> Vec<SetSkuOffer> {
        let avail_now = self.available_now_units();
        catalog
            .iter()
            .filter(|recipe| recipe.set_code.eq_ignore_ascii_case(&self.set_code))
            .map(|recipe| {
                let units = u64::from(recipe.pack_equivalent_units.max(1));
                let max_qty = avail_now / units;
                let unit_quote = if max_qty > 0 {
                    quote_sealed_product_coins_with_ratio(
                        recipe,
                        1,
                        self.starting_pack_units,
                        self.remaining_pack_units,
                        self.starting_pack_units,
                        Some(self.relative_supply_ratio_bps),
                    )
                    .ok()
                } else {
                    None
                };
                SetSkuOffer {
                    sku_key: recipe.sku_key.clone(),
                    product_line: recipe.product_line,
                    pack_equivalent_units: recipe.pack_equivalent_units,
                    max_purchasable_quantity: max_qty,
                    unit_quote_coins: unit_quote,
                }
            })
            .collect()
    }

    /// Purchase `quantity` of `recipe` from this shared set pool, quoting exact Smooth V2 coins
    /// and atomically deducting `quantity * recipe.pack_equivalent_units`.
    ///
    /// # Errors
    /// Fails closed on mismatched set, wave-gated shortage, insufficient remaining units, or overflow.
    pub fn purchase_sku(
        &mut self,
        recipe: &SealedProductRecipe,
        quantity: u32,
    ) -> Result<u64, SealedProductError> {
        if !recipe.set_code.eq_ignore_ascii_case(&self.set_code) {
            return Err(SealedProductError::InvalidUnits);
        }
        let units_needed = u64::from(recipe.pack_equivalent_units)
            .checked_mul(u64::from(quantity))
            .ok_or(SealedProductError::MathOverflow)?;
        let avail_now = self.available_now_units();
        if units_needed > avail_now {
            return Err(SealedProductError::InsufficientSupply {
                requested: units_needed,
                remaining: avail_now,
            });
        }
        let coins = quote_sealed_product_coins_with_ratio(
            recipe,
            quantity,
            self.starting_pack_units,
            self.remaining_pack_units,
            self.starting_pack_units,
            Some(self.relative_supply_ratio_bps),
        )?;
        self.remaining_pack_units = self
            .remaining_pack_units
            .checked_sub(units_needed)
            .ok_or(SealedProductError::MathOverflow)?;
        Ok(coins)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prerelease_pack_expands_6_boosters_plus_date_stamped_foil_promo_deterministically() {
        let booster = SealedProductRecipe {
            sku_key: "fdn-play-booster".to_owned(),
            set_code: "FDN".to_owned(),
            title: "Foundations Play Booster".to_owned(),
            product_line: SealedProductLine::PlayBooster,
            msrp_usd_cents: 500,
            base_price_coins: 1_000,
            pack_equivalent_units: 1,
            contents: vec![
                SealedContentComponent::WeightedSheetSlot {
                    sheet_key: "fdn-common".to_owned(),
                    count: 10,
                    guaranteed_foil: false,
                    date_stamped: false,
                },
                SealedContentComponent::WeightedSheetSlot {
                    sheet_key: "fdn-rare".to_owned(),
                    count: 1,
                    guaranteed_foil: false,
                    date_stamped: false,
                },
            ],
        };
        let prerelease = build_prerelease_pack_recipe(
            "FDN",
            "Foundations",
            "fdn-play-booster",
            "fdn-rare",
            3_250, // $32.50 MSRP -> 6,500 coins
        );
        assert_eq!(prerelease.base_price_coins, 6_500);
        assert_eq!(prerelease.pack_equivalent_units, 6);
        assert_eq!(
            prerelease.product_line.physical_model_kind(),
            SealedProductModelKind::PrereleasePack
        );

        let mut nested = BTreeMap::new();
        nested.insert(booster.sku_key.clone(), booster);

        let mut sheets = BTreeMap::new();
        sheets.insert(
            "fdn-common".to_owned(),
            vec![
                SheetWeightEntry {
                    printing_ref: "c1".to_owned(),
                    card_name: "Llanowar Elves".to_owned(),
                    finish: CardFinish::Nonfoil,
                    weight: 2,
                },
                SheetWeightEntry {
                    printing_ref: "c2".to_owned(),
                    card_name: "Burst Lightning".to_owned(),
                    finish: CardFinish::Nonfoil,
                    weight: 2,
                },
            ],
        );
        sheets.insert(
            "fdn-rare".to_owned(),
            vec![
                SheetWeightEntry {
                    printing_ref: "r1".to_owned(),
                    card_name: "Day of Judgment".to_owned(),
                    finish: CardFinish::Nonfoil,
                    weight: 2,
                },
                SheetWeightEntry {
                    printing_ref: "m1".to_owned(),
                    card_name: "Niv-Mizzet, Visionary".to_owned(),
                    finish: CardFinish::Nonfoil,
                    weight: 1,
                },
            ],
        );

        let seed = [42u8; 32];
        let run1 = open_sealed_product_deterministic(&prerelease, &nested, &sheets, &seed)
            .expect("open 1");
        let run2 = open_sealed_product_deterministic(&prerelease, &nested, &sheets, &seed)
            .expect("open 2");
        assert_eq!(run1, run2);
        // 6 boosters * 11 cards + 1 foil date-stamped promo = 67 cards.
        assert_eq!(run1.len(), 67);
        let promo = run1.last().expect("promo card");
        assert!(promo.date_stamped);
        assert_eq!(promo.finish, CardFinish::Foil);
    }

    #[test]
    fn guaranteed_foil_slot_preserves_special_foil_treatments_without_clobbering() {
        let mut sheets = BTreeMap::new();
        sheets.insert(
            "collector-chase".to_owned(),
            vec![
                SheetWeightEntry {
                    printing_ref: "galaxy-sol-ring".to_owned(),
                    card_name: "Sol Ring".to_owned(),
                    finish: CardFinish::Galaxy,
                    weight: 1,
                },
                SheetWeightEntry {
                    printing_ref: "surge-sheoldred".to_owned(),
                    card_name: "Sheoldred, the Apocalypse".to_owned(),
                    finish: CardFinish::Surge,
                    weight: 1,
                },
                SheetWeightEntry {
                    printing_ref: "fractured-lathril".to_owned(),
                    card_name: "Lathril, Blade of the Elves".to_owned(),
                    finish: CardFinish::Fractured,
                    weight: 1,
                },
            ],
        );
        sheets.insert(
            "plain-common".to_owned(),
            vec![SheetWeightEntry {
                printing_ref: "plain-bolt".to_owned(),
                card_name: "Lightning Bolt".to_owned(),
                finish: CardFinish::Nonfoil,
                weight: 1,
            }],
        );
        let collector_booster = SealedProductRecipe {
            sku_key: "test-collector-booster".to_owned(),
            set_code: "TST".to_owned(),
            title: "Test Collector Booster".to_owned(),
            product_line: SealedProductLine::CollectorBooster,
            msrp_usd_cents: 2_500,
            base_price_coins: 5_000,
            pack_equivalent_units: 5,
            contents: vec![
                SealedContentComponent::WeightedSheetSlot {
                    sheet_key: "collector-chase".to_owned(),
                    count: 3,
                    guaranteed_foil: true,
                    date_stamped: false,
                },
                SealedContentComponent::WeightedSheetSlot {
                    sheet_key: "plain-common".to_owned(),
                    count: 1,
                    guaranteed_foil: true,
                    date_stamped: false,
                },
            ],
        };
        let nested = BTreeMap::new();
        let opened =
            open_sealed_product_deterministic(&collector_booster, &nested, &sheets, &[9u8; 32])
                .expect("collector booster opens");
        assert_eq!(opened.len(), 4);
        // Special foil treatments must NOT be clobbered to plain CardFinish::Foil.
        for chase in &opened[0..3] {
            assert!(
                matches!(
                    chase.finish,
                    CardFinish::Galaxy | CardFinish::Surge | CardFinish::Fractured
                ),
                "unexpected clobbered finish: {:?}",
                chase.finish
            );
        }
        // Plain Nonfoil entry in a guaranteed_foil slot still upgrades to CardFinish::Foil.
        assert_eq!(opened[3].finish, CardFinish::Foil);
    }

    #[test]
    fn multi_unit_sealed_product_quote_integrates_smooth_v2_scarcity_without_arbitrage() {
        let prerelease = build_prerelease_pack_recipe(
            "FDN",
            "Foundations",
            "fdn-play-booster",
            "fdn-rare",
            3_000, // $30.00 MSRP -> 6,000 coins = 1,000/pack-unit
        );
        let booster = SealedProductRecipe {
            sku_key: "test-booster".to_owned(),
            set_code: "FDN".to_owned(),
            title: "Test Booster Pack".to_owned(),
            product_line: SealedProductLine::PlayBooster,
            msrp_usd_cents: 500,
            base_price_coins: 1_000,
            pack_equivalent_units: 1,
            contents: vec![],
        };

        // Flagship Standard print run (1.00x ratio): starts at 1.00x (1,000/pack).
        assert_eq!(
            quote_sealed_product_coins_with_ratio(
                &booster,
                1,
                FLAGSHIP_REFERENCE_PACK_UNITS,
                FLAGSHIP_REFERENCE_PACK_UNITS,
                FLAGSHIP_REFERENCE_PACK_UNITS,
                Some(10_000),
            )
            .expect("flagship fresh"),
            1_000
        );

        // MAU-invariance: 5x larger pool with same 1.00x ratio keeps identical Day-1 price.
        assert_eq!(
            quote_sealed_product_coins_with_ratio(
                &booster,
                1,
                FLAGSHIP_REFERENCE_PACK_UNITS * 5,
                FLAGSHIP_REFERENCE_PACK_UNITS * 5,
                FLAGSHIP_REFERENCE_PACK_UNITS * 5,
                Some(10_000),
            )
            .expect("flagship 5x mau"),
            1_000
        );

        // Carryover oversupply (N = 3,500, W = 5,834): clearance floor at 0.60x (600/pack).
        assert_eq!(
            quote_sealed_product_coins_with_ratio(
                &booster,
                1,
                5_834,
                5_834,
                FLAGSHIP_REFERENCE_PACK_UNITS,
                Some(10_000),
            )
            .expect("flagship clearance"),
            600
        );

        // 2009-2019 tier (0.50x ratio): (1/0.50)^0.65 = 1.5691x -> 1,570 coins/pack.
        assert_eq!(
            quote_sealed_product_coins_with_ratio(&booster, 1, 1_750, 1_750, 1_750, Some(5_000))
                .expect("modern archive fresh"),
            1_570
        );

        // Masters tier (0.35x ratio): (1/0.35)^0.65 = 1.9782x -> 1,979 coins/pack.
        assert_eq!(
            quote_sealed_product_coins_with_ratio(&booster, 1, 1_225, 1_225, 1_225, Some(3_500))
                .expect("masters fresh"),
            1_979
        );

        // Vintage / Alpha tier (0.03x ratio): (1/0.03)^0.65 = 9.7698x -> 9,770 coins/pack on Day 1,
        // scaling up via Smooth V2 as packs sell (and unchanged at 5x MAU).
        let alpha_fresh =
            quote_sealed_product_coins_with_ratio(&booster, 1, 105, 105, 105, Some(300))
                .expect("alpha fresh");
        let alpha_5x_mau =
            quote_sealed_product_coins_with_ratio(&booster, 1, 525, 525, 525, Some(300))
                .expect("alpha 5x mau");
        let alpha_scarce =
            quote_sealed_product_coins_with_ratio(&booster, 1, 105, 10, 105, Some(300))
                .expect("alpha scarce");
        assert_eq!(alpha_fresh, 9_770);
        assert_eq!(alpha_5x_mau, alpha_fresh);
        assert!(alpha_scarce > alpha_fresh * 2);

        // Multi-unit prerelease rises monotonically as remaining units drop.
        let fresh_quote = quote_sealed_product_coins(
            &prerelease,
            1,
            FLAGSHIP_REFERENCE_PACK_UNITS,
            FLAGSHIP_REFERENCE_PACK_UNITS,
        )
        .expect("fresh");
        let mid_quote = quote_sealed_product_coins(
            &prerelease,
            1,
            FLAGSHIP_REFERENCE_PACK_UNITS,
            FLAGSHIP_REFERENCE_PACK_UNITS / 2,
        )
        .expect("mid");
        let scarce_quote = quote_sealed_product_coins(
            &prerelease,
            1,
            FLAGSHIP_REFERENCE_PACK_UNITS,
            FLAGSHIP_REFERENCE_PACK_UNITS / 10,
        )
        .expect("scarce");
        assert!(fresh_quote >= 6_000 && mid_quote > fresh_quote && scarce_quote > mid_quote);

        let box_36 = SealedProductRecipe {
            sku_key: "fdn-play-box".to_owned(),
            set_code: "FDN".to_owned(),
            title: "Foundations Play Booster Box".to_owned(),
            product_line: SealedProductLine::BoosterBox,
            msrp_usd_cents: 18_000,
            base_price_coins: 36_000,
            pack_equivalent_units: 36,
            contents: vec![],
        };

        // Fail-closed: remaining > starting or exceeding MAX_PACKS_PER_PURCHASE rejected.
        assert!(matches!(
            quote_sealed_product_coins(&prerelease, 1, 100, 101),
            Err(SealedProductError::InvalidUnits)
        ));
        assert!(matches!(
            quote_sealed_product_coins(&box_36, 100, 10_000, 10_000),
            Err(SealedProductError::InvalidUnits)
        ));

        // Exceeding remaining supply fails closed.
        assert!(matches!(
            quote_sealed_product_coins(&prerelease, 2, 1_000, 10),
            Err(SealedProductError::InsufficientSupply {
                requested: 12,
                remaining: 10
            })
        ));
    }

    #[test]
    fn shared_set_pool_scales_proportionally_for_sparse_alpha_vs_full_modern_set() {
        use crate::policy::{
            DEFAULT_SUPPLY_COEFFICIENT_C, PrintRunSupplyTier, QuarterlyBallotSlotKind,
            QuarterlyBallotWinner, compute_quarterly_allocations,
        };

        // Arrange: 1,000 MAU quarterly drop with Foundations (1.00x) and Alpha (0.25x, Deep-Cut).
        let winners = vec![
            QuarterlyBallotWinner {
                set_code: "FDN".into(),
                slot_kind: QuarterlyBallotSlotKind::Premier,
                approval_votes: 500,
                modifier_numerator: 1,
                modifier_denominator: 1,
            },
            QuarterlyBallotWinner {
                set_code: "LEA".into(),
                slot_kind: QuarterlyBallotSlotKind::DeepCut,
                approval_votes: 500,
                modifier_numerator: 1,
                modifier_denominator: 1,
            },
        ];
        let allocs =
            compute_quarterly_allocations(&winners, 1_000, DEFAULT_SUPPLY_COEFFICIENT_C).unwrap();
        let mut fdn_pool = SetSupplyPool::from_quarterly_allocation(
            &allocs[0],
            PrintRunSupplyTier::StandardPremier,
        )
        .unwrap();
        let mut lea_pool = SetSupplyPool::from_quarterly_allocation(
            &allocs[1],
            PrintRunSupplyTier::LimitedCollector,
        )
        .unwrap();

        // Alpha receives exactly 0.25x of Foundations' pack-equivalent pool despite equal votes.
        assert_eq!(
            lea_pool.starting_pack_units * 4,
            fdn_pool.starting_pack_units
        );

        let catalog = vec![
            // Alpha only had Boosters (1 unit) and Starter Decks (4 units).
            SealedProductRecipe {
                sku_key: "lea-draft-booster".into(),
                set_code: "LEA".into(),
                title: "Alpha Booster Pack".into(),
                product_line: SealedProductLine::DraftBooster,
                msrp_usd_cents: 500,
                base_price_coins: 1_000,
                pack_equivalent_units: 1,
                contents: vec![],
            },
            SealedProductRecipe {
                sku_key: "lea-starter-deck".into(),
                set_code: "LEA".into(),
                title: "Alpha Starter Deck".into(),
                product_line: SealedProductLine::TournamentPack,
                msrp_usd_cents: 2_000,
                base_price_coins: 4_000,
                pack_equivalent_units: 4,
                contents: vec![],
            },
            // Foundations has 5 distinct modern product lines sharing one pool.
            SealedProductRecipe {
                sku_key: "fdn-play-booster".into(),
                set_code: "FDN".into(),
                title: "Foundations Play Booster".into(),
                product_line: SealedProductLine::PlayBooster,
                msrp_usd_cents: 500,
                base_price_coins: 1_000,
                pack_equivalent_units: 1,
                contents: vec![],
            },
            build_prerelease_pack_recipe(
                "FDN",
                "Foundations",
                "fdn-play-booster",
                "fdn-rare",
                3_000,
            ),
            SealedProductRecipe {
                sku_key: "fdn-bundle".into(),
                set_code: "FDN".into(),
                title: "Foundations Bundle".into(),
                product_line: SealedProductLine::Bundle,
                msrp_usd_cents: 4_500,
                base_price_coins: 9_000,
                pack_equivalent_units: 9,
                contents: vec![],
            },
            SealedProductRecipe {
                sku_key: "fdn-play-box".into(),
                set_code: "FDN".into(),
                title: "Foundations Play Booster Box".into(),
                product_line: SealedProductLine::BoosterBox,
                msrp_usd_cents: 18_000,
                base_price_coins: 36_000,
                pack_equivalent_units: 36,
                contents: vec![],
            },
            SealedProductRecipe {
                sku_key: "fdn-commander-deck".into(),
                set_code: "FDN".into(),
                title: "Foundations Commander Deck".into(),
                product_line: SealedProductLine::CommanderDeck,
                msrp_usd_cents: 4_500,
                base_price_coins: 9_000,
                pack_equivalent_units: 9,
                contents: vec![],
            },
        ];

        // Act & Assert: Alpha exposes only its 2 authentic SKUs; Foundations exposes all 5.
        let lea_offers = lea_pool.offers_for_catalog(&catalog);
        let fdn_offers = fdn_pool.offers_for_catalog(&catalog);
        assert_eq!(lea_offers.len(), 2);
        assert_eq!(fdn_offers.len(), 5);

        // Buying 1 Alpha Starter Deck deducts 4 pack-equivalent units from Alpha's shared pool.
        let lea_before = lea_pool.remaining_pack_units;
        let starter_coins = lea_pool.purchase_sku(&catalog[1], 1).unwrap();
        assert_eq!(lea_pool.remaining_pack_units, lea_before - 4);
        assert!(starter_coins >= 4_000);

        // Zero-arbitrage check on Foundations: buying 1x 36-pack box costs the exact same
        // coins as buying 36 single boosters sequentially from the same pool state.
        let mut fdn_pool_singles = fdn_pool.clone();
        let box_coins = fdn_pool.purchase_sku(&catalog[5], 1).unwrap();
        let mut singles_sum = 0u64;
        for _ in 0..36 {
            singles_sum += fdn_pool_singles.purchase_sku(&catalog[2], 1).unwrap();
        }
        assert_eq!(box_coins, singles_sum);
        assert_eq!(
            fdn_pool.remaining_pack_units,
            fdn_pool_singles.remaining_pack_units
        );

        // Mismatched set SKU is rejected fail-closed.
        assert!(matches!(
            lea_pool.purchase_sku(&catalog[2], 1),
            Err(SealedProductError::InvalidUnits)
        ));
    }
}
