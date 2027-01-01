//! Pack intent has no caller-selected seed, recipe, contents, actor or quantity.
use crate::amount::Amount;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenPack {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub request_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub inventory_asset_id: Uuid,
}
impl OpenPack {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.request_id.is_nil() || self.inventory_asset_id.is_nil() {
            return Err("pack request and inventory identities required");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenedCard {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub printing_id: Uuid,
    pub quantity: Amount,
}

/// Supported foil/finish treatment shader identifiers on revealed printings (18 v3 treatments).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SealedFinishKind {
    #[default]
    Nonfoil,
    Traditional,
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

/// Whether a yielded card should start face-down for flip reveal or face-up immediately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SealedRevealMode {
    #[default]
    Mystery,
    Known,
}

/// One card slot inside a structured sealed container reveal tree.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SealedRevealCard {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub printing_id: Uuid,
    #[serde(default)]
    pub finish_kind: SealedFinishKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chapter: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reveal: Option<SealedRevealMode>,
}

/// One child sealed product granted by unpacking a sealed container (e.g. Booster Boxes from a Master Case or Booster Packs from a Booster Box).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SealedGrant {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sealed_product_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inventory_asset_id: Option<Uuid>,
    pub sku_key: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_code: Option<String>,
    pub product_line: String,
    pub physical_model_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack_count: Option<u32>,
    pub quantity: Amount,
}

/// One booster or sub-pack inside a container reveal tree.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SealedRevealPack {
    pub pack_code: String,
    pub set_code: String,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub cards: Vec<SealedRevealCard>,
}

/// Optional hierarchical container-to-packs-to-cards reveal tree for multi-pack sealed products.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SealedRevealTree {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container_sku_key: Option<String>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub packs: Vec<SealedRevealPack>,
}

impl SealedRevealTree {
    /// Validate bounds for container SKU, pack codes, set codes, and revealed card entries.
    ///
    /// # Errors
    /// Rejects empty or oversized pack lists, invalid codes, or nil printing identities.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.packs.is_empty() || self.packs.len() > 240 {
            return Err("invalid reveal tree pack bounds");
        }
        if let Some(sku) = &self.container_sku_key
            && (!(3..=96).contains(&sku.len())
                || !sku
                    .bytes()
                    .next()
                    .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                || !sku.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
                }))
        {
            return Err("invalid reveal tree container sku");
        }
        for pack in &self.packs {
            if pack.pack_code.is_empty()
                || pack.pack_code.len() > 96
                || !pack.pack_code.bytes().all(|b| (0x20..=0x7E).contains(&b))
                || !(2..=16).contains(&pack.set_code.len())
                || !pack.set_code.bytes().all(|b| b.is_ascii_alphanumeric())
                || pack.cards.is_empty()
                || pack.cards.len() > 400
            {
                return Err("invalid reveal tree pack entry");
            }
            for card in &pack.cards {
                if card.printing_id.is_nil() {
                    return Err("invalid reveal tree card identity");
                }
                if let Some(serial) = &card.serial_number
                    && (serial.is_empty()
                        || serial.len() > 32
                        || !serial.bytes().all(|b| (0x20..=0x7E).contains(&b)))
                {
                    return Err("invalid reveal tree serial number");
                }
                if let Some(chapter) = card.chapter
                    && chapter > 32
                {
                    return Err("invalid reveal tree chapter");
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PackOutcome {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub inventory_asset_id: Uuid,
    /// Opening source UUID. Native sealed draws use the SKU, legacy packs use the booster recipe.
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub recipe_id: Uuid,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub operation_id: Uuid,
    #[serde(default, deserialize_with = "crate::provider_json::objects")]
    pub contents: Vec<OpenedCard>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reveal_tree: Option<SealedRevealTree>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sealed_grants: Vec<SealedGrant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reveal_mode: Option<SealedRevealMode>,
}

/// Original-caller result envelope; opening randomness stays private.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnedPackOutcome {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub account_id: Uuid,
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub outcome: PackOutcome,
}
impl OwnedPackOutcome {
    /// Validate the owner envelope and exact requested immutable receipt.
    ///
    /// # Errors
    /// Rejects nil owners, a foreign receipt or malformed outcome contents.
    pub fn validate(&self, requested: Uuid) -> Result<(), &'static str> {
        if self.account_id.is_nil() || requested.is_nil() || self.outcome.id != requested {
            return Err("invalid owned pack outcome");
        }
        self.outcome.validate()
    }
}
impl PackOutcome {
    pub fn validate(&self) -> Result<(), &'static str> {
        if [
            self.id,
            self.inventory_asset_id,
            self.recipe_id,
            self.operation_id,
        ]
        .iter()
        .any(Uuid::is_nil)
            || (self.contents.is_empty() && self.sealed_grants.is_empty())
            || self.contents.len() > 10000
            || self.sealed_grants.len() > 240
        {
            return Err("invalid pack outcome identities or contents bounds");
        }
        for grant in &self.sealed_grants {
            if grant.title.is_empty()
                || grant.title.len() > 200
                || grant.sku_key.is_empty()
                || grant.sku_key.len() > 128
                || grant.quantity.is_zero()
                || grant.sealed_product_id.as_ref().is_some_and(Uuid::is_nil)
                || grant.inventory_asset_id.as_ref().is_some_and(Uuid::is_nil)
            {
                return Err("invalid sealed grant entry");
            }
        }
        let mut expected = BTreeMap::new();
        let mut total = Amount::from(0);
        for card in &self.contents {
            if card.printing_id.is_nil()
                || card.quantity.is_zero()
                || expected
                    .insert(card.printing_id, card.quantity.clone())
                    .is_some()
            {
                return Err("invalid or duplicate pack output");
            }
            total = total
                .checked_add(&card.quantity)
                .map_err(|_| "pack output quantity exceeds bounds")?;
        }
        if total > Amount::from(64000) {
            return Err("pack contents exceed authored recipe bounds");
        }
        if let Some(tree) = &self.reveal_tree {
            tree.validate()?;
            let mut revealed: BTreeMap<Uuid, u64> = BTreeMap::new();
            let mut revealed_total: u64 = 0;
            for pack in &tree.packs {
                for card in &pack.cards {
                    revealed_total = revealed_total
                        .checked_add(1)
                        .ok_or("reveal tree exceeds authored recipe bounds")?;
                    if revealed_total > 64000 {
                        return Err("reveal tree exceeds authored recipe bounds");
                    }
                    *revealed.entry(card.printing_id).or_insert(0) += 1;
                }
            }
            if Amount::from(revealed_total) != total || revealed.len() != expected.len() {
                return Err("reveal tree does not match committed pack contents");
            }
            for (printing_id, qty) in &expected {
                if revealed
                    .get(printing_id)
                    .is_none_or(|count| Amount::from(*count) != *qty)
                {
                    return Err("reveal tree does not match committed pack contents");
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn pack_intents_cannot_choose_randomness_or_inject_contents_and_outcomes_are_exact() {
        let value = json!({"requestId":Uuid::new_v4(),"inventoryAssetId":Uuid::new_v4()});
        serde_json::from_value::<OpenPack>(value.clone())
            .unwrap()
            .validate()
            .unwrap();
        for field in ["seed", "actorId", "contents", "recipeId", "quantity"] {
            let mut injected = value.clone();
            injected[field] = json!("untrusted");
            assert!(serde_json::from_value::<OpenPack>(injected).is_err());
        }
        let card_id = Uuid::new_v4();
        let mut outcome = PackOutcome {
            id: Uuid::new_v4(),
            inventory_asset_id: Uuid::new_v4(),
            recipe_id: Uuid::new_v4(),
            operation_id: Uuid::new_v4(),
            contents: vec![OpenedCard {
                printing_id: card_id,
                quantity: 2.into(),
            }],
            reveal_tree: None,
            sealed_grants: Vec::new(),
            reveal_mode: None,
        };
        outcome.validate().unwrap();
        outcome.reveal_tree = Some(SealedRevealTree {
            container_sku_key: Some("fdn_play_booster_box_36".into()),
            packs: vec![SealedRevealPack {
                pack_code: "fdn-play-1".into(),
                set_code: "FDN".into(),
                cards: vec![
                    SealedRevealCard {
                        printing_id: card_id,
                        finish_kind: SealedFinishKind::DoubleRainbow,
                        serial_number: Some("042 / 500".into()),
                        chapter: Some(2),
                        reveal: None,
                    },
                    SealedRevealCard {
                        printing_id: card_id,
                        finish_kind: SealedFinishKind::Nonfoil,
                        serial_number: None,
                        chapter: Some(0),
                        reveal: None,
                    },
                ],
            }],
        });
        outcome.validate().unwrap();
        // Mismatched reveal_tree printing or count must fail closed.
        outcome.reveal_tree.as_mut().unwrap().packs[0].cards.pop();
        assert!(outcome.validate().is_err());
        outcome.reveal_tree = None;
        outcome.contents.push(outcome.contents[0].clone());
        assert!(outcome.validate().is_err());
        outcome.contents.pop();
        outcome.contents[0].quantity = 64001.into();
        assert!(outcome.validate().is_err());
        outcome.contents[0].quantity = 0.into();
        assert!(outcome.validate().is_err());
        let mut zero = value;
        zero["requestId"] = json!(Uuid::nil());
        assert!(serde_json::from_value::<OpenPack>(zero).is_err());
    }

    #[test]
    fn all_eighteen_sealed_finish_kinds_round_trip_and_validate() {
        let all = [
            ("nonfoil", SealedFinishKind::Nonfoil),
            ("traditional", SealedFinishKind::Traditional),
            ("etched", SealedFinishKind::Etched),
            ("galaxy", SealedFinishKind::Galaxy),
            ("surge", SealedFinishKind::Surge),
            ("fractured", SealedFinishKind::Fractured),
            ("halo", SealedFinishKind::Halo),
            ("gilded", SealedFinishKind::Gilded),
            ("neon_ink", SealedFinishKind::NeonInk),
            ("pattern_foil", SealedFinishKind::PatternFoil),
            ("double_rainbow", SealedFinishKind::DoubleRainbow),
            ("confetti", SealedFinishKind::Confetti),
            ("oil_slick", SealedFinishKind::OilSlick),
            ("textured", SealedFinishKind::Textured),
            ("raised_foil", SealedFinishKind::RaisedFoil),
            ("ripple", SealedFinishKind::Ripple),
            ("first_place", SealedFinishKind::FirstPlace),
            ("silver_scroll", SealedFinishKind::SilverScroll),
        ];
        assert_eq!(all.len(), 18);
        for (wire, expected) in all {
            let decoded: SealedFinishKind =
                serde_json::from_value(json!(wire)).expect("valid finish kind");
            assert_eq!(decoded, expected);
            assert_eq!(serde_json::to_value(decoded).unwrap(), json!(wire));
        }
    }
}
