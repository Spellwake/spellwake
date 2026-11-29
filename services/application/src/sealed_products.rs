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

/// All 11 canonical reusable 3D procedural product-line forms (`packages/sealed-products/`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SealedProductModelKind {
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
            | Self::ThemeBooster
            | Self::MicroBooster
            | Self::PromoPack => SealedProductModelKind::BoosterPack,
            Self::TournamentPack | Self::PreconDeck => SealedProductModelKind::VintageDeckBox,
            Self::PrereleasePack => SealedProductModelKind::PrereleasePack,
            Self::BoosterBox => SealedProductModelKind::BoosterBox,
            Self::Bundle => SealedProductModelKind::BundleBox,
            Self::GiftBundle | Self::BoxSet | Self::AnthologyBox => {
                SealedProductModelKind::CollectorVaultBox
            }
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

/// Individual card finish aligned with all 11 WebGL2 card foil treatments.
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

/// Quote the exact coin price of `quantity` sealed product SKUs against the set's shared
/// Smooth V2 Supply Shop pool (`starting_units = W`, `remaining_units = R`).
///
/// Sums per-unit ceiling prices (`sum(ceil(unit_base * m_i))`) across all deducted
/// `quantity * pack_equivalent_units`, matching `policy::PricingWindow::purchase_total`
/// to the exact coin so multi-pack boxes or prerelease packs never undercut single packs.
pub fn quote_sealed_product_coins(
    recipe: &SealedProductRecipe,
    quantity: u32,
    starting_pack_units: u64,
    remaining_pack_units: u64,
) -> Result<u64, SealedProductError> {
    if recipe.pack_equivalent_units == 0
        || recipe.base_price_coins == 0
        || quantity == 0
        || starting_pack_units == 0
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

    let unit_base_num = u128::from(recipe.base_price_coins);
    let unit_base_den = u128::from(recipe.pack_equivalent_units);
    let mut total_coins: u128 = 0;

    for i in 0..units_needed {
        let r = remaining_pack_units - i;
        let (m_num, m_den) = smooth_v2_multiplier_rational(starting_pack_units, r)?;
        let step_num = unit_base_num
            .checked_mul(m_num)
            .ok_or(SealedProductError::MathOverflow)?;
        let step_den = unit_base_den
            .checked_mul(m_den)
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
                                finish: if *guaranteed_foil {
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
    fn multi_unit_sealed_product_quote_integrates_smooth_v2_scarcity_without_arbitrage() {
        let prerelease = build_prerelease_pack_recipe(
            "FDN",
            "Foundations",
            "fdn-play-booster",
            "fdn-rare",
            3_000, // $30.00 MSRP -> 6,000 coins = 1,000/pack-unit
        );
        // Full stock (W=1000, R=1000): starts at 1.0x and rises smoothly over the 6 units.
        let fresh_quote = quote_sealed_product_coins(&prerelease, 1, 1_000, 1_000).expect("fresh");
        assert_eq!(fresh_quote, 6_015);

        // Mid-stock (W=1000, R=500): Smooth V2 linear segment (~1.5x -> 9,015 coins).
        let mid_quote = quote_sealed_product_coins(&prerelease, 1, 1_000, 500).expect("mid");
        assert_eq!(mid_quote, 9_015);

        // Deep in scarcity tail (W=1000, R=100): exact coin-for-coin match with policy::PricingWindow (15,519).
        let scarce_quote = quote_sealed_product_coins(&prerelease, 1, 1_000, 100).expect("scarce");
        assert_eq!(scarce_quote, 15_519);

        // 36-pack box (W=777, R=200): exact coin-for-coin match with policy::PricingWindow (66,211).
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
        let box_quote = quote_sealed_product_coins(&box_36, 1, 777, 200).expect("box");
        assert_eq!(box_quote, 66_211);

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
}
