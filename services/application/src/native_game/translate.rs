//! Exact player shape to typed kernel input. No alternate rules execution.
use super::*;
use crate::player_wire::{ManaColor, PlayerAction, PlayerChoice, PlayerPayment, PlayerTarget};
use spellwake_engine::{
    checks::CheckDecision,
    combat::{AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision},
    damage::{DamageAllocation, DamageRecipient},
    effects::{DamageDecision, ResolutionPaymentReply},
    game::{DecisionReply, GameCommand, RuleFrame},
    mana::{ManaPayment, ManaSpend, ManaType},
    object_identity::ObjectId,
    opening::OpeningDecision,
    targets::TargetRef,
};

fn native_card_type(
    value: crate::player_wire::PlayerCardType,
) -> spellwake_engine::program::CardType {
    use crate::player_wire::PlayerCardType as Wire;
    use spellwake_engine::program::CardType;
    match value {
        Wire::Battle => CardType::Battle,
        Wire::Land => CardType::Land,
        Wire::Creature => CardType::Creature,
        Wire::Instant => CardType::Instant,
        Wire::Sorcery => CardType::Sorcery,
        Wire::Planeswalker => CardType::Planeswalker,
        Wire::Artifact => CardType::Artifact,
        Wire::Enchantment => CardType::Enchantment,
        Wire::Kindred => CardType::Kindred,
        Wire::Stickers => CardType::Stickers,
        Wire::Emblem => CardType::Emblem,
        Wire::Plane => CardType::Plane,
        Wire::Phenomenon => CardType::Phenomenon,
        Wire::Scheme => CardType::Scheme,
        Wire::Conspiracy => CardType::Conspiracy,
        Wire::Dungeon => CardType::Dungeon,
        Wire::HelperCard => CardType::HelperCard,
    }
}
pub(crate) fn native_mana_color(color: ManaColor) -> ManaType {
    match color {
        ManaColor::White => ManaType::White,
        ManaColor::Blue => ManaType::Blue,
        ManaColor::Black => ManaType::Black,
        ManaColor::Red => ManaType::Red,
        ManaColor::Green => ManaType::Green,
        ManaColor::Colourless => ManaType::Colourless,
    }
}

pub(crate) fn wire_mana_color(color: ManaType) -> ManaColor {
    match color {
        ManaType::White => ManaColor::White,
        ManaType::Blue => ManaColor::Blue,
        ManaType::Black => ManaColor::Black,
        ManaType::Red => ManaColor::Red,
        ManaType::Green => ManaColor::Green,
        ManaType::Colourless => ManaColor::Colourless,
    }
}

pub(crate) fn empty_payment() -> PlayerPayment {
    PlayerPayment {
        spend: Vec::new(),
        from_lots: std::collections::BTreeMap::new(),
        restricted_mana: Vec::new(),
        exile_cast_type: None,
        graveyard_permission: None,
        alternative_cost_source: None,
        use_granted_flashback: false,
    }
}

pub(super) fn translate_wire_payment(
    scope: &NativeScope<'_>,
    value: &PlayerPayment,
) -> Result<spellwake_engine::decision_session::NativePayment, NativeBridgeError> {
    Ok(spellwake_engine::decision_session::NativePayment {
        payment: payment(value),
        restricted_mana: translate_restricted_mana(scope, value)?,
        exile_cast_type: value.exile_cast_type.map(native_card_type),
        graveyard_permission: value
            .graveyard_permission
            .as_ref()
            .map(|h| scope.object(h))
            .transpose()?,
        alternative_cost_source: value
            .alternative_cost_source
            .as_ref()
            .map(|h| scope.object(h))
            .transpose()?,
        use_granted_flashback: value.use_granted_flashback,
    })
}
fn apply_cast_face(
    payment: &mut spellwake_engine::mana::CastingPayment,
    face: Option<crate::player_wire::PlayerCastFace>,
) {
    use crate::player_wire::PlayerCastFace;
    use spellwake_engine::program::SplitHalf;
    payment.split_half = match face {
        Some(PlayerCastFace::SplitLeft) => Some(SplitHalf::Left),
        Some(PlayerCastFace::SplitRight) => Some(SplitHalf::Right),
        Some(PlayerCastFace::SplitExtra { index }) => Some(SplitHalf::Extra(index)),
        _ => None,
    };
    payment.fused = face == Some(PlayerCastFace::SplitBoth);
    payment.disturb = face == Some(PlayerCastFace::Disturb);
    payment.modal_back = face == Some(PlayerCastFace::ModalBack);
    payment.prototype = face == Some(PlayerCastFace::Prototype);
    payment.prepare = face == Some(PlayerCastFace::Prepare);
}
fn hybrid_side(value: &crate::player_wire::PlayerHybridSide) -> spellwake_engine::mana::HybridSide {
    match value {
        crate::player_wire::PlayerHybridSide::First => spellwake_engine::mana::HybridSide::First,
        crate::player_wire::PlayerHybridSide::Second => spellwake_engine::mana::HybridSide::Second,
        crate::player_wire::PlayerHybridSide::Third => spellwake_engine::mana::HybridSide::Third,
    }
}

pub(super) fn payment(value: &PlayerPayment) -> ManaPayment {
    ManaPayment {
        from_lots: value
            .from_lots
            .iter()
            .map(|(&id, n)| (id, n.as_rules_integer().clone()))
            .collect(),
        spend: value
            .spend
            .iter()
            .map(|entry| ManaSpend {
                mana_type: native_mana_color(entry.color),
                amount: entry.amount.as_rules_integer().clone(),
            })
            .collect(),
    }
}
fn plain_payment(value: &PlayerPayment) -> Result<ManaPayment, NativeBridgeError> {
    if !value.restricted_mana.is_empty()
        || value.exile_cast_type.is_some()
        || value.graveyard_permission.is_some()
        || value.alternative_cost_source.is_some()
        || value.use_granted_flashback
    {
        return Err(NativeBridgeError::InvalidIntent);
    }
    Ok(payment(value))
}
fn translate_restricted_payment(
    value: &PlayerPayment,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    resolve_seat: impl Fn(Uuid) -> Result<SeatId, NativeBridgeError>,
) -> Result<Vec<spellwake_engine::mana::RestrictedManaSpend>, NativeBridgeError> {
    let translate = |entry: &crate::player_wire::PlayerManaLimit| -> Result<_, NativeBridgeError> {
        Ok(match entry.restriction {
            crate::player_wire::PlayerManaRestriction::PlaneswalkerSpell => {
                spellwake_engine::mana::ManaRestriction::PlaneswalkerSpell
            }
            crate::player_wire::PlayerManaRestriction::ColorlessSpell => {
                spellwake_engine::mana::ManaRestriction::ColorlessSpell
            }
            crate::player_wire::PlayerManaRestriction::CommanderSpell => {
                spellwake_engine::mana::ManaRestriction::CommanderSpell
            }
            crate::player_wire::PlayerManaRestriction::ColorlessEldraziSpellOrAbility => {
                spellwake_engine::mana::ManaRestriction::ColorlessEldraziSpellOrAbility
            }
            crate::player_wire::PlayerManaRestriction::SpellWithFlashbackFromGraveyard => {
                spellwake_engine::mana::ManaRestriction::SpellWithFlashbackFromGraveyard
            }
            crate::player_wire::PlayerManaRestriction::NoncreatureSpell => {
                spellwake_engine::mana::ManaRestriction::NoncreatureSpell
            }
            crate::player_wire::PlayerManaRestriction::ArtifactSpellOrAbility => {
                spellwake_engine::mana::ManaRestriction::ArtifactSpellOrAbility
            }
            crate::player_wire::PlayerManaRestriction::NotNonartifactSpell => {
                spellwake_engine::mana::ManaRestriction::NotNonartifactSpell
            }
            crate::player_wire::PlayerManaRestriction::CreatureSpell => {
                spellwake_engine::mana::ManaRestriction::CreatureSpell
            }
            crate::player_wire::PlayerManaRestriction::CreatureSpellOfType => {
                spellwake_engine::mana::ManaRestriction::CreatureSpellOfType(
                    entry
                        .creature_type
                        .as_ref()
                        .map(|label| {
                            vocabulary
                                .resolve_label(label.as_str())
                                .ok_or(NativeBridgeError::InvalidIntent)
                        })
                        .transpose()?,
                )
            }
            crate::player_wire::PlayerManaRestriction::CreatureSpellOfTypeUncounterable => {
                spellwake_engine::mana::ManaRestriction::CreatureSpellOfTypeUncounterable(
                    entry
                        .creature_type
                        .as_ref()
                        .map(|label| {
                            vocabulary
                                .resolve_label(label.as_str())
                                .ok_or(NativeBridgeError::InvalidIntent)
                        })
                        .transpose()?,
                )
            }
            crate::player_wire::PlayerManaRestriction::CreatureSpellOrAbilityOfType => {
                spellwake_engine::mana::ManaRestriction::CreatureSpellOrAbilityOfType(
                    entry
                        .creature_type
                        .as_ref()
                        .map(|label| {
                            vocabulary
                                .resolve_label(label.as_str())
                                .ok_or(NativeBridgeError::InvalidIntent)
                        })
                        .transpose()?,
                )
            }
            crate::player_wire::PlayerManaRestriction::InstantOrSorcerySpell => {
                spellwake_engine::mana::ManaRestriction::InstantOrSorcerySpell
            }
            crate::player_wire::PlayerManaRestriction::ArtifactSpell => {
                spellwake_engine::mana::ManaRestriction::ArtifactSpell
            }
            crate::player_wire::PlayerManaRestriction::ArtifactAbility => {
                spellwake_engine::mana::ManaRestriction::ArtifactAbility
            }
            crate::player_wire::PlayerManaRestriction::ArtifactSpellOrAnyAbility => {
                spellwake_engine::mana::ManaRestriction::ArtifactSpellOrAnyAbility
            }
            crate::player_wire::PlayerManaRestriction::ActivatedAbility => {
                spellwake_engine::mana::ManaRestriction::ActivatedAbility
            }
            crate::player_wire::PlayerManaRestriction::CastSpell => {
                spellwake_engine::mana::ManaRestriction::CastSpell
            }
            crate::player_wire::PlayerManaRestriction::NotSpellFromHand => {
                spellwake_engine::mana::ManaRestriction::NotSpellFromHand
            }
            crate::player_wire::PlayerManaRestriction::CostContainingX => {
                spellwake_engine::mana::ManaRestriction::CostContainingX
            }
            crate::player_wire::PlayerManaRestriction::LegendarySpell => {
                spellwake_engine::mana::ManaRestriction::LegendarySpell
            }
            crate::player_wire::PlayerManaRestriction::MulticoloredSpell => {
                spellwake_engine::mana::ManaRestriction::MulticoloredSpell
            }
            crate::player_wire::PlayerManaRestriction::EnchantmentSpell => {
                spellwake_engine::mana::ManaRestriction::EnchantmentSpell
            }
            crate::player_wire::PlayerManaRestriction::CreatureSpellOrAbility => {
                spellwake_engine::mana::ManaRestriction::CreatureSpellOrAbility
            }
            crate::player_wire::PlayerManaRestriction::ColoredSpellWithoutX => {
                spellwake_engine::mana::ManaRestriction::ColoredSpellWithoutX
            }
            crate::player_wire::PlayerManaRestriction::InstantOrSorceryOrForetell => {
                spellwake_engine::mana::ManaRestriction::InstantOrSorceryOrForetell
            }
            crate::player_wire::PlayerManaRestriction::SpellWithMinManaValue => {
                spellwake_engine::mana::ManaRestriction::SpellWithMinManaValue(
                    entry
                        .min_mana_value
                        .ok_or(NativeBridgeError::InvalidIntent)?,
                )
            }
            crate::player_wire::PlayerManaRestriction::CreatureSpellWithMinManaValue => {
                spellwake_engine::mana::ManaRestriction::CreatureSpellWithMinManaValue(
                    entry
                        .min_mana_value
                        .ok_or(NativeBridgeError::InvalidIntent)?,
                )
            }
            crate::player_wire::PlayerManaRestriction::HistoricSpell => {
                spellwake_engine::mana::ManaRestriction::HistoricSpell
            }
            crate::player_wire::PlayerManaRestriction::CreatureOrPlaneswalkerSpell => {
                spellwake_engine::mana::ManaRestriction::CreatureOrPlaneswalkerSpell
            }
            crate::player_wire::PlayerManaRestriction::CreatureAbility => {
                spellwake_engine::mana::ManaRestriction::CreatureAbility
            }
            crate::player_wire::PlayerManaRestriction::PermanentSpell => {
                spellwake_engine::mana::ManaRestriction::PermanentSpell
            }
            crate::player_wire::PlayerManaRestriction::SpellFromGraveyardOrExile => {
                spellwake_engine::mana::ManaRestriction::SpellFromGraveyardOrExile
            }
            crate::player_wire::PlayerManaRestriction::EquipmentOrEquipAbility => {
                spellwake_engine::mana::ManaRestriction::EquipmentOrEquipAbility
            }
            crate::player_wire::PlayerManaRestriction::SpellWithMinManaValueOrX => {
                spellwake_engine::mana::ManaRestriction::SpellWithMinManaValueOrX(
                    entry
                        .min_mana_value
                        .ok_or(NativeBridgeError::InvalidIntent)?,
                )
            }
            crate::player_wire::PlayerManaRestriction::CreatureSpellWithMinManaValueOrX => {
                spellwake_engine::mana::ManaRestriction::CreatureSpellWithMinManaValueOrX(
                    entry
                        .min_mana_value
                        .ok_or(NativeBridgeError::InvalidIntent)?,
                )
            }
            crate::player_wire::PlayerManaRestriction::CreatureOrEnchantmentSpell => {
                spellwake_engine::mana::ManaRestriction::CreatureOrEnchantmentSpell
            }
            crate::player_wire::PlayerManaRestriction::NthSpellInTurn => {
                spellwake_engine::mana::ManaRestriction::NthSpellInTurn(
                    entry.spell_number.ok_or(NativeBridgeError::InvalidIntent)?,
                )
            }
            crate::player_wire::PlayerManaRestriction::UnCosts => {
                spellwake_engine::mana::ManaRestriction::UnCosts
            }
            crate::player_wire::PlayerManaRestriction::SpellWithWatermark => {
                spellwake_engine::mana::ManaRestriction::SpellWithWatermark
            }
            crate::player_wire::PlayerManaRestriction::SpellSharingWatermarkWithSource => {
                entry.source_watermark.clone().map_or(
                    spellwake_engine::mana::ManaRestriction::SpellSharingWatermarkWithSource,
                    spellwake_engine::mana::ManaRestriction::SpellWithMatchingWatermark,
                )
            }
            crate::player_wire::PlayerManaRestriction::Predicate => {
                let pred = entry
                    .predicate
                    .as_ref()
                    .ok_or(NativeBridgeError::InvalidIntent)?;
                spellwake_engine::mana::ManaRestriction::Predicate(translate_mana_predicate(
                    pred,
                    vocabulary,
                    &resolve_seat,
                )?)
            }
        })
    };
    value
        .restricted_mana
        .iter()
        .map(|entry| {
            let primary = translate(&entry.primary_limit())?;
            let restriction = match entry.additional_restriction.as_deref() {
                None => primary,
                Some(grant) => spellwake_engine::mana::ManaRestriction::Intersection(
                    Box::new(primary),
                    Box::new(translate(grant)?),
                ),
            };
            Ok(spellwake_engine::mana::RestrictedManaSpend {
                mana_type: native_mana_color(entry.color),
                restriction,
                amount: entry.amount.as_rules_integer().clone(),
            })
        })
        .collect()
}

fn translate_mana_color_from_wire(
    color: crate::player_wire::ManaColor,
) -> Result<spellwake_engine::characteristics::Color, NativeBridgeError> {
    match color {
        crate::player_wire::ManaColor::White => Ok(spellwake_engine::characteristics::Color::White),
        crate::player_wire::ManaColor::Blue => Ok(spellwake_engine::characteristics::Color::Blue),
        crate::player_wire::ManaColor::Black => Ok(spellwake_engine::characteristics::Color::Black),
        crate::player_wire::ManaColor::Red => Ok(spellwake_engine::characteristics::Color::Red),
        crate::player_wire::ManaColor::Green => Ok(spellwake_engine::characteristics::Color::Green),
        crate::player_wire::ManaColor::Colourless => Err(NativeBridgeError::InvalidIntent),
    }
}

fn translate_card_type_from_wire(
    kind: crate::player_wire::PlayerCardType,
) -> spellwake_engine::program::CardType {
    match kind {
        crate::player_wire::PlayerCardType::Battle => spellwake_engine::program::CardType::Battle,
        crate::player_wire::PlayerCardType::Planeswalker => {
            spellwake_engine::program::CardType::Planeswalker
        }
        crate::player_wire::PlayerCardType::Land => spellwake_engine::program::CardType::Land,
        crate::player_wire::PlayerCardType::Artifact => {
            spellwake_engine::program::CardType::Artifact
        }
        crate::player_wire::PlayerCardType::Creature => {
            spellwake_engine::program::CardType::Creature
        }
        crate::player_wire::PlayerCardType::Enchantment => {
            spellwake_engine::program::CardType::Enchantment
        }
        crate::player_wire::PlayerCardType::Kindred => spellwake_engine::program::CardType::Kindred,
        crate::player_wire::PlayerCardType::Instant => spellwake_engine::program::CardType::Instant,
        crate::player_wire::PlayerCardType::Sorcery => spellwake_engine::program::CardType::Sorcery,
        crate::player_wire::PlayerCardType::Stickers => {
            spellwake_engine::program::CardType::Stickers
        }
        crate::player_wire::PlayerCardType::Emblem => spellwake_engine::program::CardType::Emblem,
        crate::player_wire::PlayerCardType::Plane => spellwake_engine::program::CardType::Plane,
        crate::player_wire::PlayerCardType::Phenomenon => {
            spellwake_engine::program::CardType::Phenomenon
        }
        crate::player_wire::PlayerCardType::Scheme => spellwake_engine::program::CardType::Scheme,
        crate::player_wire::PlayerCardType::Conspiracy => {
            spellwake_engine::program::CardType::Conspiracy
        }
        crate::player_wire::PlayerCardType::Dungeon => spellwake_engine::program::CardType::Dungeon,
        crate::player_wire::PlayerCardType::HelperCard => {
            spellwake_engine::program::CardType::HelperCard
        }
    }
}

fn translate_spell_mana_clause(
    c: &crate::player_wire::PlayerSpellManaClause,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
) -> Result<spellwake_engine::mana::SpellManaClause, NativeBridgeError> {
    use crate::player_wire::{PlayerManaSpellKeyword, PlayerSpellCastMode, PlayerSpellColorRule};
    use spellwake_engine::mana::{
        ManaSpellKeyword, SpellCastMode, SpellColorRule, SpellManaClause,
    };
    Ok(SpellManaClause {
        card_type: c.card_type.map(translate_card_type_from_wire),
        exclude_card_type: c.exclude_card_type.map(translate_card_type_from_wire),
        supertype: c
            .supertype
            .as_deref()
            .map(|s| {
                spellwake_engine::program::Supertype::from_wire_label(s)
                    .ok_or(NativeBridgeError::InvalidIntent)
            })
            .transpose()?,
        creature_type: c
            .creature_type
            .as_ref()
            .map(|l| {
                vocabulary
                    .resolve_label(l.as_str())
                    .ok_or(NativeBridgeError::InvalidIntent)
            })
            .transpose()?,
        exclude_creature_type: None,
        artifact_subtype: c
            .artifact_subtype
            .as_deref()
            .map(|s| {
                spellwake_engine::program::ArtifactSubtype::from_wire_label(s)
                    .ok_or(NativeBridgeError::InvalidIntent)
            })
            .transpose()?,
        enchantment_subtype: c
            .enchantment_subtype
            .as_deref()
            .map(|s| {
                spellwake_engine::program::EnchantmentSubtype::from_wire_label(s)
                    .ok_or(NativeBridgeError::InvalidIntent)
            })
            .transpose()?,
        is_aura: c.is_aura,
        spell_subtype: c
            .spell_subtype
            .as_deref()
            .map(|s| {
                spellwake_engine::program::SpellSubtype::from_wire_label(s)
                    .ok_or(NativeBridgeError::InvalidIntent)
            })
            .transpose()?,
        planeswalker_subtype: c
            .planeswalker_subtype
            .as_deref()
            .map(|s| {
                spellwake_engine::program::PlaneswalkerSubtype::from_label(s)
                    .ok_or(NativeBridgeError::InvalidIntent)
            })
            .transpose()?,
        color_rule: c
            .color_rule
            .map(|r| match r {
                PlayerSpellColorRule::Colorless => Ok(SpellColorRule::Colorless),
                PlayerSpellColorRule::Colored => Ok(SpellColorRule::Colored),
                PlayerSpellColorRule::ExactColor { color } => Ok(SpellColorRule::ExactColor(
                    translate_mana_color_from_wire(color)?,
                )),
                PlayerSpellColorRule::MonocoloredOf { color } => Ok(SpellColorRule::MonocoloredOf(
                    translate_mana_color_from_wire(color)?,
                )),
                PlayerSpellColorRule::Multicolored => Ok(SpellColorRule::Multicolored),
                PlayerSpellColorRule::ExactColorCount { count } => {
                    Ok(SpellColorRule::ExactColorCount(count))
                }
            })
            .transpose()?,
        keyword: c.keyword.map(|k| match k {
            PlayerManaSpellKeyword::Devoid => ManaSpellKeyword::Devoid,
            PlayerManaSpellKeyword::Freerunning => ManaSpellKeyword::Freerunning,
            PlayerManaSpellKeyword::Foretell => ManaSpellKeyword::Foretell,
            PlayerManaSpellKeyword::Flashback => ManaSpellKeyword::Flashback,
            PlayerManaSpellKeyword::Disturb => ManaSpellKeyword::Disturb,
        }),
        cast_mode: c.cast_mode.map(|m| match m {
            PlayerSpellCastMode::FaceDown => SpellCastMode::FaceDown,
            PlayerSpellCastMode::Kicked => SpellCastMode::Kicked,
            PlayerSpellCastMode::Disturb => SpellCastMode::Disturb,
            PlayerSpellCastMode::FromGraveyard => SpellCastMode::FromGraveyard,
            PlayerSpellCastMode::FromExile => SpellCastMode::FromExile,
            PlayerSpellCastMode::NotFromHand => SpellCastMode::NotFromHand,
            PlayerSpellCastMode::NotOwned => SpellCastMode::NotOwned,
            PlayerSpellCastMode::SecondSpellThisTurn => SpellCastMode::SecondSpellThisTurn,
        }),
        no_abilities: c.no_abilities,
        min_mana_value: c.min_mana_value,
        max_mana_value: c.max_mana_value,
    })
}

fn translate_mana_keyword(
    kw: &crate::player_wire::PlayerManaKeyword,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    resolve_seat: &impl Fn(Uuid) -> Result<SeatId, NativeBridgeError>,
) -> Result<spellwake_engine::characteristics::KeywordAbility, NativeBridgeError> {
    use crate::player_wire::{
        PlayerHexproofQuality, PlayerKeyword, PlayerManaKeyword, PlayerProtectionQuality,
    };
    use spellwake_engine::{
        characteristics::{
            HexproofQuality, KeywordAbility, ProtectionFromQuality, SubtypeProtection,
        },
        combat::BandQuality,
    };
    match kw {
        PlayerManaKeyword::Simple { keyword } => match keyword {
            PlayerKeyword::Haste => Ok(KeywordAbility::Haste),
            PlayerKeyword::Partner => Ok(KeywordAbility::Partner),
            PlayerKeyword::ChooseABackground => Ok(KeywordAbility::ChooseABackground),
            PlayerKeyword::DoctorsCompanion => Ok(KeywordAbility::DoctorsCompanion),
            PlayerKeyword::Bargain => Ok(KeywordAbility::Bargain),
            PlayerKeyword::Banding => Ok(KeywordAbility::Banding),
            PlayerKeyword::BandsWithOtherLegendaryCreatures => Ok(KeywordAbility::BandsWithOther(
                BandQuality::LegendaryCreatures,
            )),
            PlayerKeyword::BandsWithOtherCreaturesNamedWolvesOfTheHunt => Ok(
                KeywordAbility::BandsWithOther(BandQuality::CreaturesNamedWolvesOfTheHunt),
            ),
            PlayerKeyword::Vigilance => Ok(KeywordAbility::Vigilance),
            PlayerKeyword::Flying => Ok(KeywordAbility::Flying),
            PlayerKeyword::Reach => Ok(KeywordAbility::Reach),
            PlayerKeyword::Decayed => Ok(KeywordAbility::Decayed),
            PlayerKeyword::Daybound => Ok(KeywordAbility::Daybound),
            PlayerKeyword::Nightbound => Ok(KeywordAbility::Nightbound),
            PlayerKeyword::Phasing => Ok(KeywordAbility::Phasing),
            PlayerKeyword::Defender => Ok(KeywordAbility::Defender),
            PlayerKeyword::Menace => Ok(KeywordAbility::Menace),
            PlayerKeyword::Shadow => Ok(KeywordAbility::Shadow),
            PlayerKeyword::Horsemanship => Ok(KeywordAbility::Horsemanship),
            PlayerKeyword::Fear => Ok(KeywordAbility::Fear),
            PlayerKeyword::Intimidate => Ok(KeywordAbility::Intimidate),
            PlayerKeyword::Skulk => Ok(KeywordAbility::Skulk),
            PlayerKeyword::Plainswalk => Ok(KeywordAbility::Plainswalk),
            PlayerKeyword::Islandwalk => Ok(KeywordAbility::Islandwalk),
            PlayerKeyword::Swampwalk => Ok(KeywordAbility::Swampwalk),
            PlayerKeyword::Mountainwalk => Ok(KeywordAbility::Mountainwalk),
            PlayerKeyword::Forestwalk => Ok(KeywordAbility::Forestwalk),
            PlayerKeyword::Desertwalk => Ok(KeywordAbility::Desertwalk),
            PlayerKeyword::NonbasicLandwalk => Ok(KeywordAbility::NonbasicLandwalk),
            PlayerKeyword::LegendaryLandwalk => Ok(KeywordAbility::LegendaryLandwalk),
            PlayerKeyword::SnowLandwalk => Ok(KeywordAbility::SnowLandwalk),
            PlayerKeyword::SnowForestwalk => Ok(KeywordAbility::SnowForestwalk),
            PlayerKeyword::SnowSwampwalk => Ok(KeywordAbility::SnowSwampwalk),
            PlayerKeyword::ArtifactLandwalk => Ok(KeywordAbility::ArtifactLandwalk),
            PlayerKeyword::Trample => Ok(KeywordAbility::Trample),
            PlayerKeyword::Deathtouch => Ok(KeywordAbility::Deathtouch),
            PlayerKeyword::Convoke => Ok(KeywordAbility::Convoke),
            PlayerKeyword::Improvise => Ok(KeywordAbility::Improvise),
            PlayerKeyword::ProtectionFromWhite => Ok(KeywordAbility::ProtectionFromWhite),
            PlayerKeyword::ProtectionFromBlue => Ok(KeywordAbility::ProtectionFromBlue),
            PlayerKeyword::ProtectionFromBlack => Ok(KeywordAbility::ProtectionFromBlack),
            PlayerKeyword::ProtectionFromRed => Ok(KeywordAbility::ProtectionFromRed),
            PlayerKeyword::ProtectionFromGreen => Ok(KeywordAbility::ProtectionFromGreen),
            PlayerKeyword::ProtectionFromMulticolored => {
                Ok(KeywordAbility::ProtectionFromMulticolored)
            }
            PlayerKeyword::DamageCannotBePrevented => Ok(KeywordAbility::DamageCannotBePrevented),
            PlayerKeyword::Retrace => Ok(KeywordAbility::Retrace),
            PlayerKeyword::JumpStart => Ok(KeywordAbility::JumpStart),
            PlayerKeyword::Flashback => Ok(KeywordAbility::FlashbackEqualToManaCost),
            PlayerKeyword::Rebound => Ok(KeywordAbility::Rebound),
            PlayerKeyword::Delve => Ok(KeywordAbility::Delve),
            PlayerKeyword::Lifelink => Ok(KeywordAbility::Lifelink),
            PlayerKeyword::Indestructible => Ok(KeywordAbility::Indestructible),
            PlayerKeyword::FirstStrike => Ok(KeywordAbility::FirstStrike),
            PlayerKeyword::DoubleStrike => Ok(KeywordAbility::DoubleStrike),
            PlayerKeyword::Shroud => Ok(KeywordAbility::Shroud),
            PlayerKeyword::Hexproof => Ok(KeywordAbility::Hexproof),
            PlayerKeyword::UmbraArmor => Ok(KeywordAbility::UmbraArmor),
            PlayerKeyword::Flash => Ok(KeywordAbility::Flash),
            PlayerKeyword::SplitSecond => Ok(KeywordAbility::SplitSecond),
            PlayerKeyword::Changeling => Ok(KeywordAbility::Changeling),
            PlayerKeyword::Devoid => Ok(KeywordAbility::Devoid),
            PlayerKeyword::StartYourEngines => Ok(KeywordAbility::StartYourEngines),
            PlayerKeyword::Wither => Ok(KeywordAbility::Wither),
            PlayerKeyword::Infect => Ok(KeywordAbility::Infect),
            PlayerKeyword::ProtectionFromCreatureSubtype
            | PlayerKeyword::Escape
            | PlayerKeyword::Foretell
            | PlayerKeyword::HexproofFrom
            | PlayerKeyword::Exalted
            | PlayerKeyword::Poisonous
            | PlayerKeyword::Toxic
            | PlayerKeyword::Echo
            | PlayerKeyword::CumulativeUpkeep
            | PlayerKeyword::Fading
            | PlayerKeyword::Vanishing
            | PlayerKeyword::Mentor
            | PlayerKeyword::Evolve
            | PlayerKeyword::Backup
            | PlayerKeyword::Extort
            | PlayerKeyword::Increment
            | PlayerKeyword::Mobilize
            | PlayerKeyword::PowerUp
            | PlayerKeyword::Ingest
            | PlayerKeyword::Annihilator
            | PlayerKeyword::Myriad
            | PlayerKeyword::Modular
            | PlayerKeyword::Soulshift
            | PlayerKeyword::Graft
            | PlayerKeyword::Persist
            | PlayerKeyword::Undying
            | PlayerKeyword::Afterlife
            | PlayerKeyword::Fabricate
            | PlayerKeyword::Afflict
            | PlayerKeyword::Dethrone
            | PlayerKeyword::Melee
            | PlayerKeyword::DoubleTeam
            | PlayerKeyword::Renown
            | PlayerKeyword::Training
            | PlayerKeyword::Prowess
            | PlayerKeyword::BattleCry
            | PlayerKeyword::Bushido
            | PlayerKeyword::Flanking
            | PlayerKeyword::Frenzy
            | PlayerKeyword::Rampage
            | PlayerKeyword::Undaunted
            | PlayerKeyword::Sunburst
            | PlayerKeyword::Bloodthirst
            | PlayerKeyword::AnyProtection
            | PlayerKeyword::AnyLandwalk => Err(NativeBridgeError::InvalidIntent),
        },
        PlayerManaKeyword::ProtectionFromSubtype {
            subtype,
            creatures_only,
            exclude_subtype,
        } => Ok(KeywordAbility::ProtectionFromSubtype(SubtypeProtection {
            subtype: vocabulary
                .resolve_label(subtype.as_str())
                .ok_or(NativeBridgeError::InvalidIntent)?,
            creatures_only: *creatures_only,
            exclude_subtype: *exclude_subtype,
        })),
        PlayerManaKeyword::ProtectionFrom { quality } => {
            Ok(KeywordAbility::ProtectionFrom(match quality {
                PlayerProtectionQuality::Colorless => ProtectionFromQuality::Colorless,
                PlayerProtectionQuality::Monocolored => ProtectionFromQuality::Monocolored,
                PlayerProtectionQuality::CardType { card_type } => {
                    ProtectionFromQuality::CardType(translate_card_type_from_wire(*card_type))
                }
                PlayerProtectionQuality::Everything => ProtectionFromQuality::Everything,
                PlayerProtectionQuality::Player { seat_id } => {
                    ProtectionFromQuality::Player(resolve_seat(*seat_id)?)
                }
                PlayerProtectionQuality::ManaValueAtMost { mana_value } => {
                    ProtectionFromQuality::ManaValueAtMost(*mana_value)
                }
                PlayerProtectionQuality::ManaValueAtLeast { mana_value } => {
                    ProtectionFromQuality::ManaValueAtLeast(*mana_value)
                }
                PlayerProtectionQuality::Snow => ProtectionFromQuality::Snow,
                PlayerProtectionQuality::LegendaryCreatures => {
                    ProtectionFromQuality::LegendaryCreatures
                }
                PlayerProtectionQuality::Opponents => ProtectionFromQuality::Opponents,
                PlayerProtectionQuality::OpponentCreatures => {
                    ProtectionFromQuality::OpponentCreatures
                }
                PlayerProtectionQuality::Clause { clause } => {
                    ProtectionFromQuality::Clause(translate_protection_clause(clause, vocabulary)?)
                }
            }))
        }
        PlayerManaKeyword::HexproofFrom { quality } => {
            Ok(KeywordAbility::HexproofFrom(match quality {
                PlayerHexproofQuality::Color { color } => {
                    HexproofQuality::Color(translate_mana_color_from_wire(*color)?)
                }
                PlayerHexproofQuality::Monocolored => HexproofQuality::Monocolored,
                PlayerHexproofQuality::Multicolored => HexproofQuality::Multicolored,
                PlayerHexproofQuality::CardType { card_type } => {
                    HexproofQuality::CardType(translate_card_type_from_wire(*card_type))
                }
                PlayerHexproofQuality::Subtype { subtype } => HexproofQuality::Subtype(
                    vocabulary
                        .resolve_label(subtype.as_str())
                        .ok_or(NativeBridgeError::InvalidIntent)?,
                ),
                PlayerHexproofQuality::ActivatedOrTriggeredAbility => {
                    HexproofQuality::ActivatedOrTriggeredAbility
                }
                PlayerHexproofQuality::EachOfItsColors => HexproofQuality::EachOfItsColors,
                PlayerHexproofQuality::ChosenColor => HexproofQuality::ChosenColor,
            }))
        }
        PlayerManaKeyword::EscapeEqualToManaCost { exile } => {
            Ok(KeywordAbility::EscapeEqualToManaCost { exile: *exile })
        }
        PlayerManaKeyword::ForetellReduced { generic_discount } => {
            Ok(KeywordAbility::ForetellReduced {
                generic_discount: *generic_discount,
            })
        }
    }
}

fn translate_mana_spend_rider(
    rider: &crate::player_wire::PlayerManaSpendRider,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    resolve_seat: &impl Fn(Uuid) -> Result<SeatId, NativeBridgeError>,
) -> Result<spellwake_engine::mana::ManaSpendRider, NativeBridgeError> {
    use crate::player_wire::PlayerManaSpendRiderKind;
    use spellwake_engine::mana::{ManaSpendRider, ManaSpendRiderKind};
    let spell_clauses = rider
        .spell_clauses
        .iter()
        .map(|c| translate_spell_mana_clause(c, vocabulary))
        .collect::<Result<Vec<_>, NativeBridgeError>>()?;
    let kind = match &rider.kind {
        PlayerManaSpendRiderKind::CommanderEntryCounters => {
            if !spell_clauses.is_empty() {
                return Err(NativeBridgeError::InvalidIntent);
            }
            ManaSpendRiderKind::CommanderEntryCounters
        }
        PlayerManaSpendRiderKind::SharedCommanderTypeScry => {
            if !spell_clauses.is_empty() {
                return Err(NativeBridgeError::InvalidIntent);
            }
            ManaSpendRiderKind::SharedCommanderTypeScry
        }
        PlayerManaSpendRiderKind::CommanderCastCountScry => {
            if !spell_clauses.is_empty() {
                return Err(NativeBridgeError::InvalidIntent);
            }
            ManaSpendRiderKind::CommanderCastCountScry
        }
        PlayerManaSpendRiderKind::CantBeCountered => ManaSpendRiderKind::CantBeCountered,
        PlayerManaSpendRiderKind::GrantKeyword {
            keyword,
            until_end_of_turn,
        } => ManaSpendRiderKind::GrantKeyword {
            keyword: translate_mana_keyword(keyword, vocabulary, resolve_seat)?,
            until_end_of_turn: *until_end_of_turn,
        },
        PlayerManaSpendRiderKind::GrantRiot => ManaSpendRiderKind::GrantRiot,
        PlayerManaSpendRiderKind::EntryPlusOneCounters { amount } => {
            if *amount == 0 {
                return Err(NativeBridgeError::InvalidIntent);
            }
            ManaSpendRiderKind::EntryPlusOneCounters { amount: *amount }
        }
        PlayerManaSpendRiderKind::EntryPlusOneAndHexproofUntilNextTurn => {
            ManaSpendRiderKind::EntryPlusOneAndHexproofUntilNextTurn
        }
        PlayerManaSpendRiderKind::CastDraw { amount } => {
            if *amount == 0 {
                return Err(NativeBridgeError::InvalidIntent);
            }
            ManaSpendRiderKind::CastDraw { amount: *amount }
        }
        PlayerManaSpendRiderKind::CastGainLife { amount } => {
            if *amount == 0 {
                return Err(NativeBridgeError::InvalidIntent);
            }
            ManaSpendRiderKind::CastGainLife { amount: *amount }
        }
        PlayerManaSpendRiderKind::CastScry { amount } => {
            if *amount == 0 {
                return Err(NativeBridgeError::InvalidIntent);
            }
            ManaSpendRiderKind::CastScry { amount: *amount }
        }
        PlayerManaSpendRiderKind::CastCopySpell => ManaSpendRiderKind::CastCopySpell,
        PlayerManaSpendRiderKind::ExileOnResolveLinked => {
            ManaSpendRiderKind::ExileOnResolveLinked { optional: false }
        }
    };
    let mut out = ManaSpendRider {
        spell_clauses,
        kind,
    };
    out.canonicalize();
    Ok(out)
}

pub(super) fn translate_mana_predicate(
    pred: &crate::player_wire::PlayerManaPredicate,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    resolve_seat: impl Fn(Uuid) -> Result<SeatId, NativeBridgeError>,
) -> Result<spellwake_engine::mana::ManaSpendPredicate, NativeBridgeError> {
    use crate::player_wire::{PlayerAbilitySpendKind, PlayerManaSpecialAction};
    use spellwake_engine::mana::{
        AbilityManaClause, AbilitySpendKind, ManaSpecialAction, ManaSpendPredicate,
    };
    let spell_clauses = pred
        .spell_clauses
        .iter()
        .map(|c| translate_spell_mana_clause(c, vocabulary))
        .collect::<Result<Vec<_>, NativeBridgeError>>()?;
    let ability_clauses = pred
        .ability_clauses
        .iter()
        .map(|c| {
            Ok(AbilityManaClause {
                source_card_type: c.source_card_type.map(translate_card_type_from_wire),
                source_creature_type: c
                    .source_creature_type
                    .as_ref()
                    .map(|l| {
                        vocabulary
                            .resolve_label(l.as_str())
                            .ok_or(NativeBridgeError::InvalidIntent)
                    })
                    .transpose()?,
                source_colorless: c.source_colorless,
                kind: c.kind.map(|k| match k {
                    PlayerAbilitySpendKind::Equip => AbilitySpendKind::Equip,
                    PlayerAbilitySpendKind::PowerUp => AbilitySpendKind::PowerUp,
                    PlayerAbilitySpendKind::GainClassLevel => AbilitySpendKind::GainClassLevel,
                }),
            })
        })
        .collect::<Result<Vec<_>, NativeBridgeError>>()?;
    let special_actions = pred
        .special_actions
        .iter()
        .map(|a| match a {
            PlayerManaSpecialAction::Foretell => ManaSpecialAction::Foretell,
            PlayerManaSpecialAction::TurnFaceUp => ManaSpecialAction::TurnFaceUp,
            PlayerManaSpecialAction::TurnCreatureFaceUp => ManaSpecialAction::TurnCreatureFaceUp,
            PlayerManaSpecialAction::PayMorphCost => ManaSpecialAction::PayMorphCost,
            PlayerManaSpecialAction::TurnManifestedFaceUp => {
                ManaSpecialAction::TurnManifestedFaceUp
            }
            PlayerManaSpecialAction::UnlockDoor => ManaSpecialAction::UnlockDoor,
            PlayerManaSpecialAction::CumulativeUpkeep => ManaSpecialAction::CumulativeUpkeep,
            PlayerManaSpecialAction::TemporaryInstantAction => {
                ManaSpecialAction::TemporaryInstantAction
            }
        })
        .collect();
    let spend_rider = pred
        .spend_rider
        .as_ref()
        .map(|rider| translate_mana_spend_rider(rider, vocabulary, &resolve_seat))
        .transpose()?;
    let mut out = ManaSpendPredicate {
        allow_any_spell: pred.allow_any_spell,
        spell_clauses,
        allow_any_ability: pred.allow_any_ability,
        ability_clauses,
        special_actions,
        makes_spell_uncounterable: pred.makes_spell_uncounterable,
        disallow_generic: pred.disallow_generic,
        allow_cost_containing_colorless: pred.allow_cost_containing_colorless,
        allow_cost_containing_x: pred.allow_cost_containing_x,
        only_last_exiled_with_source: false,
        only_specific_card: None,
        spend_rider,
    };
    out.canonicalize();
    Ok(out)
}
fn bundle(
    value: &PlayerPayment,
) -> Result<
    std::collections::BTreeMap<ManaType, spellwake_contracts::RulesInteger>,
    NativeBridgeError,
> {
    if !value.from_lots.is_empty() {
        return Err(NativeBridgeError::InvalidIntent);
    }
    let spend = plain_payment(value)?.spend;
    let count = spend.len();
    let values = spend
        .into_iter()
        .map(|entry| (entry.mana_type, entry.amount))
        .collect::<std::collections::BTreeMap<_, _>>();
    if values.len() != count {
        return Err(NativeBridgeError::InvalidIntent);
    }
    Ok(values)
}
impl NativeScope<'_> {
    pub(super) fn restricted_payment(
        &self,
        value: &PlayerPayment,
    ) -> Result<Vec<spellwake_engine::mana::RestrictedManaSpend>, NativeBridgeError> {
        translate_restricted_payment(
            value,
            self.source.execution().creature_vocabulary(),
            |seat_id| self.seat(seat_id),
        )
    }
    fn restricted_ability_command(
        &self,
        source: ObjectId,
        key: spellwake_engine::characteristics::ActivatedAbilityKey,
        origin: spellwake_engine::activated::ActivationOrigin,
        chosen_x: Option<spellwake_contracts::RulesInteger>,
        allocation: Option<&PlayerPayment>,
    ) -> Result<GameCommand, NativeBridgeError> {
        if allocation.is_some_and(|p| {
            p.exile_cast_type.is_some()
                || p.graveyard_permission.is_some()
                || p.alternative_cost_source.is_some()
        }) {
            return Err(NativeBridgeError::InvalidIntent);
        }
        Ok(GameCommand::ActivateWithRestrictedMana {
            source,
            ability: key.ability_id(),
            granting_effect: key.granting_effect(),
            origin,
            chosen_x,
            payment: allocation.map(payment),
            restricted_mana: allocation
                .map(|p| self.restricted_payment(p))
                .transpose()?
                .unwrap_or_default(),
        })
    }
    fn restricted_ability(
        &self,
        source: &PlayerHandle,
        ability: &PlayerHandle,
        target: Option<&PlayerTarget>,
        objects: Option<&[PlayerHandle]>,
        chosen_x: Option<spellwake_contracts::RulesInteger>,
        allocation: &PlayerPayment,
    ) -> Result<GameCommand, NativeBridgeError> {
        let (source_id, key) = self.activated_source(source, ability)?;
        let target = target.map(|value| self.target(value)).transpose()?;
        let origin = match objects {
            Some(values) => spellwake_engine::activated::ActivationOrigin::SelectedCost {
                target,
                objects: self.objects(values)?,
            },
            None => target.map_or(
                spellwake_engine::activated::ActivationOrigin::Untargeted,
                spellwake_engine::activated::ActivationOrigin::Targeted,
            ),
        };
        self.restricted_ability_command(source_id, key, origin, chosen_x, Some(allocation))
    }
    fn mana_ability(
        &self,
        source: &PlayerHandle,
        ability: &PlayerHandle,
    ) -> Result<(ObjectId, spellwake_engine::mana::ManaAbilityRef), NativeBridgeError> {
        let source = self.object(source)?;
        let NativeReference::ManaAbility {
            source: bound_source,
            ability,
        } = self.reference(ability)?
        else {
            return Err(NativeBridgeError::WrongReferenceKind);
        };
        if source != bound_source {
            return Err(NativeBridgeError::InvalidReference);
        }
        Ok((source, ability))
    }
    pub(crate) fn translate_action(
        &self,
        action: &PlayerAction,
    ) -> Result<GameCommand, NativeBridgeError> {
        Ok(match action {
            PlayerAction::CastFaceDown {
                source,
                appearance,
                payment: price,
            } => GameCommand::CastFaceDown {
                spell: self.object(source)?,
                kind: match appearance {
                    crate::player_wire::PlayerFaceDownKind::Morph => {
                        spellwake_engine::face_down::FaceDownKind::Morph
                    }
                    crate::player_wire::PlayerFaceDownKind::Forest
                    | crate::player_wire::PlayerFaceDownKind::Manifest
                    | crate::player_wire::PlayerFaceDownKind::Cloak => {
                        return Err(NativeBridgeError::InvalidIntent);
                    }
                    crate::player_wire::PlayerFaceDownKind::Disguise => {
                        spellwake_engine::face_down::FaceDownKind::Disguise
                    }
                },
                payment: price
                    .as_ref()
                    .map(|value| {
                        if value.exile_cast_type.is_some()
                            || value.graveyard_permission.is_some()
                            || value.alternative_cost_source.is_some()
                            || value.use_granted_flashback
                        {
                            return Err(NativeBridgeError::InvalidIntent);
                        }
                        Ok(payment(value))
                    })
                    .transpose()?,
                restricted_mana: price
                    .as_ref()
                    .map(|value| self.restricted_payment(value))
                    .transpose()?
                    .unwrap_or_default(),
            },
            PlayerAction::TurnFaceUp {
                source,
                ability,
                payment: price,
                selected_objects,
            } => GameCommand::TurnFaceUp {
                permanent: self.object(source)?,
                ability: usize::from(*ability),
                payment: price.as_ref().map(plain_payment).transpose()?,
                selected_objects: selected_objects
                    .iter()
                    .map(|handle| self.object(handle))
                    .collect::<Result<Vec<_>, _>>()?,
            },
            PlayerAction::CastWithResources {
                face,
                adventure,
                hybrid_choices,
                fixed_targets,
                permanent_targets,
                slot_targets,
                target_division,
                chosen_x,
                modes,
                gift_recipient_seat_id,
                intent,
                sticker_kicker,
                source,
                target,
                payment: allocation,
                resources,
                additional,
                use_alternative,
            } => GameCommand::CastWithResources {
                spell: self.object(source)?,
                target: target.as_ref().map(|t| self.target(t)).transpose()?,
                payment: {
                    let mut payment = self.cast_payment(
                        *use_alternative,
                        allocation.as_ref(),
                        resources,
                        additional,
                    )?;
                    payment.adventure = *adventure;
                    apply_cast_face(&mut payment, *face);
                    payment.hybrid_choices = hybrid_choices.iter().map(hybrid_side).collect();
                    payment.fixed_targets = fixed_targets
                        .iter()
                        .map(|t| self.target(t))
                        .collect::<Result<_, _>>()?;
                    payment.permanent_targets = permanent_targets
                        .iter()
                        .map(|t| self.target(t))
                        .collect::<Result<_, _>>()?;
                    payment.slot_targets = slot_targets
                        .iter()
                        .map(|slot| {
                            slot.iter()
                                .map(|t| self.target(t))
                                .collect::<Result<Vec<_>, _>>()
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    payment.target_division = target_division.clone();
                    payment.chosen_x = chosen_x.as_ref().map(|x| x.as_rules_integer().clone());
                    payment.gift_recipient =
                        gift_recipient_seat_id.map(|id| self.seat(id)).transpose()?;
                    if let Some(intent) = intent {
                        if !intent.valid() || (intent.open_mana_window && allocation.is_some()) {
                            return Err(NativeBridgeError::InvalidIntent);
                        }
                        payment.chosen_creature_type = intent
                            .creature_type
                            .as_deref()
                            .map(|s| {
                                self.source
                                    .execution()
                                    .creature_vocabulary()
                                    .resolve_label(s)
                                    .ok_or(NativeBridgeError::InvalidIntent)
                            })
                            .transpose()?;
                        for handle in intent.life_source.iter().chain(&intent.extra_life_sources) {
                            payment.static_optional_life.insert(self.object(handle)?);
                        }
                        if let (Some(handle), Some(amount)) =
                            (&intent.counter_source, intent.counter_mana)
                        {
                            payment
                                .static_optional_mana
                                .insert(self.object(handle)?, i64::from(amount).into());
                        }
                        for (handle, amount) in &intent.extra_counter_payments {
                            payment
                                .static_optional_mana
                                .insert(self.object(handle)?, i64::from(*amount).into());
                        }
                        payment.open_mana_window = intent.open_mana_window;
                        payment.assist_player = intent
                            .assistant_seat_id
                            .map(|id| self.seat(id))
                            .transpose()?;
                    }
                    payment.sticker_kicker = *sticker_kicker;
                    payment.modes = modes
                        .iter()
                        .map(|m| {
                            Ok(spellwake_engine::mana::CastMode {
                                mode: m.mode,
                                targets: m
                                    .targets
                                    .iter()
                                    .map(|t| self.target(t))
                                    .collect::<Result<_, _>>()?,
                                target: m.target.as_ref().map(|t| self.target(t)).transpose()?,
                            })
                        })
                        .collect::<Result<_, NativeBridgeError>>()?;
                    payment
                },
            },
            PlayerAction::Foretell {
                source,
                payment: allocation,
            } => GameCommand::Foretell {
                source: self.object(source)?,
                payment: allocation.as_ref().map(plain_payment).transpose()?,
            },
            PlayerAction::Suspend {
                source,
                payment: allocation,
            } => GameCommand::Suspend {
                source: self.object(source)?,
                payment: allocation.as_ref().map(plain_payment).transpose()?,
            },
            PlayerAction::Plot {
                source,
                payment: allocation,
            } => GameCommand::Plot {
                source: self.object(source)?,
                payment: allocation.as_ref().map(plain_payment).transpose()?,
            },
            PlayerAction::PayToIgnoreStatic {
                source,
                ability,
                payment: allocation,
            } => GameCommand::PayToIgnoreStatic {
                source: self.object(source)?,
                ability: spellwake_engine::characteristics::StaticAbilityId(*ability),
                payment: allocation.as_ref().map(plain_payment).transpose()?,
            },
            PlayerAction::RevealCompanion { card } => GameCommand::RevealCompanion {
                card: self.object(card)?,
            },
            PlayerAction::CompanionPutIntoHand {
                card,
                payment: allocation,
            } => GameCommand::CompanionPutIntoHand {
                card: self.object(card)?,
                payment: allocation.as_ref().map(plain_payment).transpose()?,
            },
            PlayerAction::Augment {
                source,
                host,
                payment: allocation,
            } => GameCommand::Augment {
                source: self.object(source)?,
                host: self.object(host)?,
                payment: allocation.as_ref().map(plain_payment).transpose()?,
            },
            PlayerAction::CastUntargeted {
                source,
                payment: allocation,
            } => {
                if allocation.as_ref().is_some_and(|value| {
                    !value.restricted_mana.is_empty()
                        || value.exile_cast_type.is_some()
                        || value.graveyard_permission.is_some()
                        || value.alternative_cost_source.is_some()
                        || value.use_granted_flashback
                }) {
                    GameCommand::CastWithResources {
                        spell: self.object(source)?,
                        target: None,
                        payment: self.cast_payment(false, allocation.as_ref(), &[], &[])?,
                    }
                } else {
                    GameCommand::CastUntargeted {
                        spell: self.object(source)?,
                        payment: allocation.as_ref().map(plain_payment).transpose()?,
                    }
                }
            }
            PlayerAction::CastTargeted {
                source,
                target,
                payment: allocation,
            } => match allocation {
                None => GameCommand::Cast {
                    spell: self.object(source)?,
                    target: self.target(target)?,
                },
                Some(allocation)
                    if !allocation.restricted_mana.is_empty()
                        || allocation.exile_cast_type.is_some()
                        || allocation.graveyard_permission.is_some()
                        || allocation.alternative_cost_source.is_some()
                        || allocation.use_granted_flashback =>
                {
                    GameCommand::CastWithResources {
                        spell: self.object(source)?,
                        target: Some(self.target(target)?),
                        payment: self.cast_payment(false, Some(allocation), &[], &[])?,
                    }
                }
                Some(allocation) => GameCommand::CastPaid {
                    spell: self.object(source)?,
                    target: self.target(target)?,
                    payment: plain_payment(allocation)?,
                },
            },
            PlayerAction::ActivateWithCreatures {
                source,
                ability,
                creatures,
                use_counter,
            } => {
                use spellwake_engine::activated::ActivationOrigin;
                let (source_id, key) = self.activated_source(source, ability)?;
                let origin = if *use_counter {
                    let [member] = creatures.as_slice() else {
                        return Err(NativeBridgeError::InvalidIntent);
                    };
                    ActivationOrigin::PowerCounter(self.object(member)?)
                } else {
                    ActivationOrigin::Contributors(self.objects(creatures)?)
                };
                if key.is_granted() || *use_counter {
                    return self.restricted_ability_command(source_id, key, origin, None, None);
                }
                GameCommand::ActivateWithCreatures {
                    source: source_id,
                    ability: key.ability_id(),
                    creatures: creatures
                        .iter()
                        .map(|handle| self.object(handle))
                        .collect::<Result<Vec<_>, _>>()?,
                }
            }
            PlayerAction::ActivateWithCostObjects {
                source,
                ability,
                target,
                objects,
                payment: allocation,
            } => {
                if let Some(allocation) = allocation
                    .as_ref()
                    .filter(|value| !value.restricted_mana.is_empty())
                {
                    return self.restricted_ability(
                        source,
                        ability,
                        target.as_ref(),
                        Some(objects),
                        None,
                        allocation,
                    );
                }
                let (source_id, key) = self.activated_source(source, ability)?;
                GameCommand::ActivateWithCostObjects {
                    source: source_id,
                    ability: key.ability_id(),
                    granting_effect: key.granting_effect(),
                    target: target
                        .as_ref()
                        .map(|value| self.target(value))
                        .transpose()?,
                    objects: self.objects(objects)?,
                    payment: allocation.as_ref().map(plain_payment).transpose()?,
                }
            }
            PlayerAction::ActivateUntargetedAbility {
                source,
                ability,
                payment: allocation,
            } => {
                if let Some(allocation) = allocation
                    .as_ref()
                    .filter(|value| !value.restricted_mana.is_empty())
                {
                    return self.restricted_ability(source, ability, None, None, None, allocation);
                }
                let (source_id, key) = self.activated_source(source, ability)?;
                if let Some(effect) = key.granting_effect() {
                    return Ok(GameCommand::ActivateGranted {
                        source: source_id,
                        effect,
                        target: None,
                        payment: allocation.as_ref().map(plain_payment).transpose()?,
                    });
                }
                GameCommand::ActivateUntargetedAbility {
                    source: source_id,
                    ability: key.ability_id(),
                    payment: allocation.as_ref().map(plain_payment).transpose()?,
                }
            }
            PlayerAction::Cycle {
                source,
                ability,
                chosen_x,
                payment: allocation,
            } => {
                let (source_id, key) = self.activated_source(source, ability)?;
                if key.is_granted()
                    || allocation
                        .as_ref()
                        .is_some_and(|value| !value.restricted_mana.is_empty())
                {
                    return self.restricted_ability_command(
                        source_id,
                        key,
                        spellwake_engine::activated::ActivationOrigin::Cycling,
                        chosen_x.as_ref().map(|x| x.as_rules_integer().clone()),
                        allocation.as_ref(),
                    );
                }
                let payment = allocation.as_ref().map(plain_payment).transpose()?;
                if let Some(chosen_x) = chosen_x {
                    GameCommand::CycleWithX {
                        source: source_id,
                        ability: key.ability_id(),
                        chosen_x: chosen_x.as_rules_integer().clone(),
                        payment,
                    }
                } else {
                    GameCommand::Cycle {
                        source: source_id,
                        ability: key.ability_id(),
                        payment,
                    }
                }
            }
            PlayerAction::ActivateEmblem {
                emblem_index,
                creature,
                payment,
            } => {
                let actor = self.seat(self.viewer_seat_id())?;
                let emblem = self
                    .source
                    .execution()
                    .emblems()
                    .filter(|value| value.controller == actor)
                    .nth(*emblem_index as usize)
                    .ok_or(NativeBridgeError::InvalidIntent)?;
                GameCommand::ActivateEmblem {
                    emblem: emblem.id,
                    creature: self.object(creature)?,
                    payment: payment.as_ref().map(plain_payment).transpose()?,
                }
            }
            PlayerAction::ActivatePermanentTargets {
                source,
                ability,
                targets,
                slot_targets,
                payment: allocation,
            } => {
                let (source_id, key) = self.activated_source(source, ability)?;
                if !slot_targets.is_empty() {
                    let announced_slots = slot_targets
                        .iter()
                        .map(|slot| {
                            slot.iter()
                                .map(|target| self.target(target))
                                .collect::<Result<Vec<_>, _>>()
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    if key.is_granted()
                        || allocation
                            .as_ref()
                            .is_some_and(|value| !value.restricted_mana.is_empty())
                    {
                        return self.restricted_ability_command(
                            source_id,
                            key,
                            spellwake_engine::activated::ActivationOrigin::slot_targets(
                                announced_slots,
                            ),
                            None,
                            allocation.as_ref(),
                        );
                    }
                    GameCommand::ActivateSlotTargets {
                        source: source_id,
                        ability: key.ability_id(),
                        slot_targets: announced_slots,
                        payment: allocation.as_ref().map(plain_payment).transpose()?,
                    }
                } else {
                    let announced = targets
                        .iter()
                        .map(|target| self.target(target))
                        .collect::<Result<Vec<_>, _>>()?;
                    if key.is_granted()
                        || allocation
                            .as_ref()
                            .is_some_and(|value| !value.restricted_mana.is_empty())
                    {
                        return self.restricted_ability_command(
                            source_id,
                            key,
                            spellwake_engine::activated::ActivationOrigin::PermanentTargets(
                                announced,
                            ),
                            None,
                            allocation.as_ref(),
                        );
                    }
                    GameCommand::ActivatePermanentTargets {
                        source: source_id,
                        ability: key.ability_id(),
                        targets: announced,
                        payment: allocation.as_ref().map(plain_payment).transpose()?,
                    }
                }
            }
            PlayerAction::Ninjutsu {
                source,
                ability,
                attacker,
                payment: allocation,
            } => {
                let (source_id, key) = self.activated_source(source, ability)?;
                let attacker_id = self.object(attacker)?;
                if key.is_granted()
                    || allocation
                        .as_ref()
                        .is_some_and(|value| !value.restricted_mana.is_empty())
                {
                    return self.restricted_ability_command(
                        source_id,
                        key,
                        spellwake_engine::activated::ActivationOrigin::Ninjutsu(attacker_id),
                        None,
                        allocation.as_ref(),
                    );
                }
                GameCommand::Ninjutsu {
                    source: source_id,
                    ability: key.ability_id(),
                    attacker: attacker_id,
                    payment: allocation.as_ref().map(plain_payment).transpose()?,
                }
            }
            PlayerAction::Transmute {
                source,
                ability,
                payment: allocation,
            } => {
                let (source_id, key) = self.activated_source(source, ability)?;
                if key.is_granted()
                    || allocation
                        .as_ref()
                        .is_some_and(|value| !value.restricted_mana.is_empty())
                {
                    return self.restricted_ability_command(
                        source_id,
                        key,
                        spellwake_engine::activated::ActivationOrigin::Transmute,
                        None,
                        allocation.as_ref(),
                    );
                }
                GameCommand::Transmute {
                    source: source_id,
                    ability: key.ability_id(),
                    payment: allocation.as_ref().map(plain_payment).transpose()?,
                }
            }
            PlayerAction::ActivateUntargetedX {
                source,
                ability,
                chosen_x,
                payment: allocation,
            } => {
                let (source_id, key) = self.activated_source(source, ability)?;
                return self.restricted_ability_command(
                    source_id,
                    key,
                    spellwake_engine::activated::ActivationOrigin::Untargeted,
                    Some(chosen_x.as_rules_integer().clone()),
                    allocation.as_ref(),
                );
            }
            PlayerAction::ActivateLoyaltyX {
                source,
                ability,
                target,
                chosen_x,
                payment: allocation,
            } => {
                let (source_id, key) = self.activated_source(source, ability)?;
                let target_ref = self.target(target)?;
                if key.is_granted()
                    || allocation
                        .as_ref()
                        .is_some_and(|value| !value.restricted_mana.is_empty())
                {
                    return self.restricted_ability_command(
                        source_id,
                        key,
                        spellwake_engine::activated::ActivationOrigin::Targeted(target_ref),
                        Some(chosen_x.as_rules_integer().clone()),
                        allocation.as_ref(),
                    );
                }
                GameCommand::ActivateLoyaltyX {
                    source: source_id,
                    ability: key.ability_id(),
                    target: target_ref,
                    chosen_x: chosen_x.as_rules_integer().clone(),
                    payment: allocation.as_ref().map(plain_payment).transpose()?,
                }
            }
            PlayerAction::ActivateAbility {
                source,
                ability,
                target,
                payment: allocation,
            } => {
                if let Some(allocation) = allocation
                    .as_ref()
                    .filter(|value| !value.restricted_mana.is_empty())
                {
                    return self.restricted_ability(
                        source,
                        ability,
                        Some(target),
                        None,
                        None,
                        allocation,
                    );
                }
                let (source_id, key) = self.activated_source(source, ability)?;
                if let Some(effect) = key.granting_effect() {
                    return Ok(GameCommand::ActivateGranted {
                        source: source_id,
                        effect,
                        target: Some(self.target(target)?),
                        payment: allocation.as_ref().map(plain_payment).transpose()?,
                    });
                }
                GameCommand::ActivateAbility {
                    source: source_id,
                    ability: key.ability_id(),
                    target: self.target(target)?,
                    payment: allocation.as_ref().map(plain_payment).transpose()?,
                }
            }
            PlayerAction::ActivateModalAbility {
                source,
                ability,
                modes,
                payment: allocation,
            } => {
                let (source_id, key) = self.activated_source(source, ability)?;
                let mut cast_modes = Vec::with_capacity(modes.len());
                for m in modes {
                    cast_modes.push(spellwake_engine::mana::CastMode {
                        mode: m.mode,
                        target: m.target.as_ref().map(|t| self.target(t)).transpose()?,
                        targets: m
                            .targets
                            .iter()
                            .map(|t| self.target(t))
                            .collect::<Result<_, _>>()?,
                    });
                }
                use spellwake_engine::activated::ActivationOrigin::Modal;
                if key.is_granted()
                    || allocation
                        .as_ref()
                        .is_some_and(|p| !p.restricted_mana.is_empty())
                {
                    return self.restricted_ability_command(
                        source_id,
                        key,
                        Modal(cast_modes),
                        None,
                        allocation.as_ref(),
                    );
                }
                GameCommand::ActivateModalAbility {
                    source: source_id,
                    ability: key.ability_id(),
                    modes: cast_modes,
                    payment: allocation.as_ref().map(plain_payment).transpose()?,
                }
            }
            PlayerAction::ActivateMana { source, ability } => {
                // ResolutionPayment expressly permits this action, including a
                // nested color decision. Do not add a blanket decision gate.
                let source = self.object(source)?;
                let NativeReference::ManaAbility {
                    source: bound_source,
                    ability,
                } = self.reference(ability)?
                else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                if source != bound_source {
                    return Err(NativeBridgeError::InvalidReference);
                }
                GameCommand::ActivateMana { source, ability }
            }
            PlayerAction::ActivateManaForPlayer {
                source,
                ability,
                recipient_seat_id,
            } => {
                let (source, ability) = self.mana_ability(source, ability)?;
                GameCommand::ActivateManaForPlayer {
                    source,
                    ability,
                    recipient: self.seat(*recipient_seat_id)?,
                }
            }
            PlayerAction::ActivateManaWithCostObjects {
                source,
                ability,
                objects,
                payment: price,
                bundle: output,
            } => {
                let (source, ability) = self.mana_ability(source, ability)?;
                if price.is_some() || output.is_some() {
                    if let Some(price) = price
                        && (price.exile_cast_type.is_some()
                            || price.graveyard_permission.is_some()
                            || price.alternative_cost_source.is_some())
                    {
                        return Err(NativeBridgeError::InvalidIntent);
                    }
                    return Ok(GameCommand::ActivateManaWithRestrictedPayment {
                        source,
                        ability,
                        cost_objects: self.objects(objects)?,
                        payment: price.as_ref().map(payment).unwrap_or_default(),
                        restricted_mana: price
                            .as_ref()
                            .map(|p| self.restricted_payment(p))
                            .transpose()?
                            .unwrap_or_default(),
                        bundle: output.as_ref().map(bundle).transpose()?,
                    });
                }
                GameCommand::ActivateManaWithCostObjects {
                    source,
                    ability,
                    objects: self.objects(objects)?,
                }
            }
            PlayerAction::ActivateManaWithPayment {
                source,
                ability,
                payment: price,
            } => {
                let (source, ability) = self.mana_ability(source, ability)?;
                if price.exile_cast_type.is_some()
                    || price.graveyard_permission.is_some()
                    || price.alternative_cost_source.is_some()
                {
                    return Err(NativeBridgeError::InvalidIntent);
                }
                if !price.restricted_mana.is_empty() {
                    return Ok(GameCommand::ActivateManaWithRestrictedPayment {
                        cost_objects: vec![],
                        source,
                        ability,
                        payment: payment(price),
                        restricted_mana: self.restricted_payment(price)?,
                        bundle: None,
                    });
                }
                GameCommand::ActivateManaWithPayment {
                    source,
                    ability,
                    payment: plain_payment(price)?,
                }
            }
            PlayerAction::ActivateHybridMana {
                source,
                ability,
                payment: price,
                bundle: output,
            } => {
                let (source, ability) = self.mana_ability(source, ability)?;
                if price.exile_cast_type.is_some()
                    || price.graveyard_permission.is_some()
                    || price.alternative_cost_source.is_some()
                {
                    return Err(NativeBridgeError::InvalidIntent);
                }
                if !price.restricted_mana.is_empty() {
                    return Ok(GameCommand::ActivateManaWithRestrictedPayment {
                        cost_objects: vec![],
                        source,
                        ability,
                        payment: payment(price),
                        restricted_mana: self.restricted_payment(price)?,
                        bundle: Some(bundle(output)?),
                    });
                }
                GameCommand::ActivateHybridMana {
                    source,
                    ability,
                    payment: plain_payment(price)?,
                    bundle: bundle(output)?,
                }
            }
            PlayerAction::ActivateManaWithBundle {
                source,
                ability,
                bundle: output,
            } => {
                let (source, ability) = self.mana_ability(source, ability)?;
                GameCommand::ActivateManaWithBundle {
                    source,
                    ability,
                    bundle: bundle(output)?,
                }
            }
            PlayerAction::PlayLand { source } => GameCommand::PlayLand {
                land: self.object(source)?,
            },
            PlayerAction::RollPlanarDie {} => GameCommand::RollPlanarDie,
            PlayerAction::DiscardSpecialAction { source } => GameCommand::DiscardSpecialAction {
                source: self.object(source)?,
            },
            PlayerAction::PlayLandWithEntryColor { source, color } => {
                GameCommand::PlayLandWithEntryColor {
                    land: self.object(source)?,
                    color: native_mana_color(*color),
                }
            }
            PlayerAction::PlayLandWithEntryReveal { source, reveal } => {
                GameCommand::PlayLandWithEntryReveal {
                    land: self.object(source)?,
                    reveal: reveal
                        .as_ref()
                        .map(|value| self.object(value))
                        .transpose()?,
                }
            }
            PlayerAction::Pass {} => GameCommand::Pass,
            PlayerAction::Choose { decision, response } => {
                let NativeReference::Decision(id) = self.reference(decision)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                let actual = self
                    .source
                    .pending_decision()
                    .ok_or(NativeBridgeError::WrongDecision)?;
                if actual.id() != id {
                    return Err(NativeBridgeError::WrongDecision);
                }
                let choice = self.translate_reply(self.frame()?, response)?;
                GameCommand::Reply {
                    decision: id,
                    choice,
                }
            }
            #[cfg(debug_assertions)]
            PlayerAction::Developer { change } => GameCommand::Developer(change.into()),
            PlayerAction::Concede {} => GameCommand::Concede,
        })
    }
    pub(super) fn cast_payment(
        &self,
        use_alternative: bool,
        allocation: Option<&PlayerPayment>,
        resources: &[crate::player_wire::PlayerCastResource],
        additional: &[crate::player_wire::PlayerAdditionalCost],
    ) -> Result<spellwake_engine::mana::CastingPayment, NativeBridgeError> {
        use crate::player_wire::PlayerCastResource;
        use spellwake_engine::{
            characteristics::Color,
            mana::{CastResource, CastingPayment},
        };
        let mut splice = Vec::new();
        let mut objects = Vec::new();
        for resource in resources {
            let id = self.object(resource.source())?;
            objects.push(match resource {
                PlayerCastResource::Splice { target, .. } => {
                    splice.push(spellwake_engine::mana::SpliceChoice {
                        card: id,
                        target: target.as_ref().map(|t| self.target(t)).transpose()?,
                        extra_targets: Vec::new(),
                    });
                    continue;
                }
                PlayerCastResource::WebSlinging { .. } => CastResource::WebSlinging(id),
                PlayerCastResource::Emerge { .. } => CastResource::Emerge(id),
                PlayerCastResource::Sneak { .. } => CastResource::Sneak(id),
                PlayerCastResource::Bargain { .. } => CastResource::Bargain(id),
                PlayerCastResource::Retrace { .. } => CastResource::Retrace(id),
                PlayerCastResource::TapCreatureForSpell { .. } => {
                    CastResource::TapCreatureForSpell(id)
                }
                PlayerCastResource::TapForFlashback { .. } => CastResource::TapForFlashback(id),
                PlayerCastResource::ExileHandForAlternative { .. } => {
                    CastResource::ExileHandForAlternative(id)
                }
                PlayerCastResource::TapForAlternative { .. } => CastResource::TapForAlternative(id),
                PlayerCastResource::RevealColorlessCreature { .. } => {
                    CastResource::RevealColorlessCreature(id)
                }
                PlayerCastResource::SacrificeForSpell { .. } => CastResource::SacrificeForSpell(id),
                PlayerCastResource::ExileGraveyardCardForSpell { .. } => {
                    CastResource::ExileGraveyardCardForSpell(id)
                }
                PlayerCastResource::ExileGraveyardCreatureForSpell { .. } => {
                    CastResource::ExileGraveyardCreatureForSpell(id)
                }
                PlayerCastResource::DiscardForSpell { .. } => CastResource::DiscardForSpell(id),
                PlayerCastResource::JumpStart { .. } => CastResource::JumpStart(id),
                PlayerCastResource::Escape { .. } => CastResource::Escape(id),
                PlayerCastResource::FlashbackSacrifice { .. } => {
                    CastResource::FlashbackSacrifice(id)
                }
                PlayerCastResource::ExileCreatureForReduction { .. } => {
                    CastResource::ExileCreatureForReduction(id)
                }
                PlayerCastResource::Offering { .. } => CastResource::Offering(id),
                PlayerCastResource::Casualty { .. } => CastResource::Casualty(id),
                PlayerCastResource::RemoveCounterForReduction { count, .. } => {
                    CastResource::RemoveCounterForReduction {
                        permanent: id,
                        count: *count,
                    }
                }
                PlayerCastResource::Delve { .. } => CastResource::Delve(id),
                PlayerCastResource::ExtraCost { .. } => CastResource::ExtraCost(id),
                PlayerCastResource::Improvise { .. } => CastResource::Improvise(id),
                PlayerCastResource::Convoke { color, .. } => CastResource::Convoke {
                    creature: id,
                    color: match color {
                        None => None,
                        Some(ManaColor::White) => Some(Color::White),
                        Some(ManaColor::Blue) => Some(Color::Blue),
                        Some(ManaColor::Black) => Some(Color::Black),
                        Some(ManaColor::Red) => Some(Color::Red),
                        Some(ManaColor::Green) => Some(Color::Green),
                        Some(ManaColor::Colourless) => {
                            return Err(NativeBridgeError::InvalidReference);
                        }
                    },
                },
            });
        }
        Ok(CastingPayment {
            splice,
            exile_cast_type: allocation
                .and_then(|value| value.exile_cast_type)
                .map(native_card_type),
            alternative_cost_source: allocation
                .and_then(|value| value.alternative_cost_source.as_ref())
                .map(|value| self.object(value))
                .transpose()?,
            graveyard_permission: allocation
                .and_then(|value| value.graveyard_permission.as_ref())
                .map(|value| self.object(value))
                .transpose()?,
            hybrid_choices: Vec::new(),
            fixed_targets: Vec::new(),
            permanent_targets: Vec::new(),
            slot_targets: Vec::new(),
            target_division: Vec::new(),
            chosen_x: None,
            modes: Vec::new(),
            adventure: false,
            split_half: None,
            fused: false,
            disturb: false,
            modal_back: false,
            static_optional_mana: std::collections::BTreeMap::new(),
            static_optional_life: std::collections::BTreeSet::new(),
            open_mana_window: false,
            prototype: false,
            prepare: false,
            sticker_kicker: false,
            assist_player: None,
            assist_mana: None,
            use_alternative,
            use_granted_flashback: allocation.is_some_and(|value| value.use_granted_flashback),
            mana: allocation.map(payment),
            restricted_mana: allocation
                .map(|value| self.restricted_payment(value))
                .transpose()?
                .unwrap_or_default(),
            objects,
            additional: additional
                .iter()
                .map(|s| (usize::from(s.index), s.times.as_rules_integer().clone()))
                .collect(),
            chosen_creature_type: None,
            gift_recipient: None,
        })
    }
    pub(super) fn objects(
        &self,
        handles: &[PlayerHandle],
    ) -> Result<Vec<ObjectId>, NativeBridgeError> {
        handles.iter().map(|handle| self.object(handle)).collect()
    }
    fn activated_source(
        &self,
        source: &PlayerHandle,
        ability: &PlayerHandle,
    ) -> Result<
        (
            ObjectId,
            spellwake_engine::characteristics::ActivatedAbilityKey,
        ),
        NativeBridgeError,
    > {
        let source = self.object(source)?;
        let NativeReference::ActivatedAbility {
            source: bound_source,
            ability,
        } = self.reference(ability)?
        else {
            return Err(NativeBridgeError::WrongReferenceKind);
        };
        if source != bound_source {
            return Err(NativeBridgeError::InvalidReference);
        }
        Ok((source, ability))
    }
    fn entry_player_pair(
        &self,
        targets: &[PlayerTarget],
    ) -> Result<[SeatId; 2], NativeBridgeError> {
        let [first, second] = targets else {
            return Err(NativeBridgeError::InvalidIntent);
        };
        let (TargetRef::Player(first), TargetRef::Player(second)) =
            (self.target(first)?, self.target(second)?)
        else {
            return Err(NativeBridgeError::WrongReferenceKind);
        };
        Ok([first, second])
    }

    fn native_slot_targets(
        &self,
        slots: &[Vec<PlayerTarget>],
    ) -> Result<Vec<Vec<TargetRef>>, NativeBridgeError> {
        slots
            .iter()
            .map(|slot| slot.iter().map(|target| self.target(target)).collect())
            .collect()
    }

    pub(crate) fn target(&self, target: &PlayerTarget) -> Result<TargetRef, NativeBridgeError> {
        match target {
            PlayerTarget::Object { handle } => Ok(TargetRef::Object(self.object(handle)?)),
            PlayerTarget::Stack { handle } => Ok(TargetRef::Stack(self.stack(handle)?)),
            PlayerTarget::Seat { seat_id } => Ok(TargetRef::Player(self.seat(*seat_id)?)),
        }
    }
    fn combat_recipient(
        &self,
        target: &PlayerTarget,
        offered: &[DamageRecipient],
    ) -> Result<DamageRecipient, NativeBridgeError> {
        match target {
            PlayerTarget::Seat { seat_id } => Ok(DamageRecipient::Player(self.seat(*seat_id)?)),
            PlayerTarget::Object { handle } => {
                let id = self.object(handle)?;
                // A permanent can have more than one card type. Preserve its
                // combat role from the source's pending damage assignment.
                offered
                    .iter()
                    .copied()
                    .find(|recipient| match recipient {
                        DamageRecipient::Creature(other)
                        | DamageRecipient::Planeswalker(other)
                        | DamageRecipient::Battle(other) => *other == id,
                        DamageRecipient::Player(_) => false,
                    })
                    .ok_or(NativeBridgeError::Unsupported)
            }
            PlayerTarget::Stack { .. } => Err(NativeBridgeError::Unsupported),
        }
    }
    fn translate_reply(
        &self,
        frame: &RuleFrame,
        choice: &PlayerChoice,
    ) -> Result<DecisionReply, NativeBridgeError> {
        Ok(match (frame, choice) {
            (RuleFrame::Mutation(_), PlayerChoice::Number { value }) => {
                DecisionReply::MutateOnTop(match value.to_usize() {
                    Some(1) => true,
                    Some(2) => false,
                    _ => return Err(NativeBridgeError::WrongReferenceKind),
                })
            }
            (RuleFrame::LibraryTop(frame), PlayerChoice::Number { value })
                if frame.chooses_land_kind() =>
            {
                DecisionReply::ChooseLandKind(match value.to_usize() {
                    Some(1) => true,
                    Some(2) => false,
                    _ => return Err(NativeBridgeError::WrongReferenceKind),
                })
            }
            (RuleFrame::LibraryTop(frame), PlayerChoice::Scry { top, bottom })
                if frame.kind() == spellwake_engine::effects::LibraryChoiceKind::Scry =>
            {
                DecisionReply::LibraryTop(spellwake_engine::effects::LibraryTopReply::Scry {
                    top_first: self.objects(top)?,
                    bottom_top_first: self.objects(bottom)?,
                })
            }
            (RuleFrame::LibraryTop(frame), PlayerChoice::Surveil { top, graveyard })
                if frame.kind() == spellwake_engine::effects::LibraryChoiceKind::Surveil =>
            {
                DecisionReply::LibraryTop(spellwake_engine::effects::LibraryTopReply::Surveil {
                    top_first: self.objects(top)?,
                    to_graveyard: self.objects(graveyard)?,
                })
            }
            (RuleFrame::LibraryTop(frame), PlayerChoice::Objects { objects })
                if frame.kind() == spellwake_engine::effects::LibraryChoiceKind::Search =>
            {
                let selected = self.objects(objects)?;
                if frame.is_bounded_batch_search() && selected.len() <= frame.search_batch_limit() {
                    DecisionReply::LibraryTop(
                        spellwake_engine::effects::LibraryTopReply::SearchWithEntryChoices {
                            selected,
                            choices: vec![],
                        },
                    )
                } else if frame.is_split_search() && selected.len() <= 2 {
                    DecisionReply::LibraryTop(
                        spellwake_engine::effects::LibraryTopReply::SearchSplit {
                            battlefield: selected.first().copied(),
                            hand: selected.get(1).copied(),
                        },
                    )
                } else if frame.is_battlefield_batch_search()
                    && selected.len() <= frame.search_batch_limit()
                {
                    DecisionReply::LibraryTop(
                        spellwake_engine::effects::LibraryTopReply::SearchBattlefield {
                            selected_in_timestamp_order: selected,
                        },
                    )
                } else if !frame.is_split_search()
                    && !frame.is_battlefield_batch_search()
                    && selected.len() <= 1
                {
                    DecisionReply::LibraryTop(spellwake_engine::effects::LibraryTopReply::Search {
                        selected: selected.first().copied(),
                    })
                } else {
                    return Err(NativeBridgeError::Unsupported);
                }
            }
            (
                RuleFrame::LibraryTop(frame),
                PlayerChoice::SearchHandGraveyard { hand, graveyard },
            ) if frame.is_hand_graveyard_search() => DecisionReply::LibraryTop(
                spellwake_engine::effects::LibraryTopReply::SearchHandGraveyard {
                    hand: hand.as_ref().map(|value| self.object(value)).transpose()?,
                    graveyard: graveyard
                        .as_ref()
                        .map(|value| self.object(value))
                        .transpose()?,
                },
            ),
            (
                RuleFrame::LibraryTop(frame),
                PlayerChoice::SearchToDestination {
                    object,
                    battlefield,
                },
            ) if frame.offers_search_destination() => {
                let selected = object
                    .as_ref()
                    .map(|value| self.object(value))
                    .transpose()?;
                let (battlefield, hand) = if *battlefield {
                    (selected, None)
                } else {
                    (None, selected)
                };
                DecisionReply::LibraryTop(spellwake_engine::effects::LibraryTopReply::SearchSplit {
                    battlefield,
                    hand,
                })
            }
            (
                RuleFrame::LibraryTop(frame),
                PlayerChoice::SearchWithEntryColors { objects, colors },
            ) if frame.kind() == spellwake_engine::effects::LibraryChoiceKind::Search => {
                DecisionReply::LibraryTop(
                    spellwake_engine::effects::LibraryTopReply::SearchWithEntryColors {
                        selected: self.objects(objects)?,
                        colors: colors
                            .iter()
                            .map(|entry| {
                                Ok((self.object(&entry.object)?, native_mana_color(entry.color)))
                            })
                            .collect::<Result<_, NativeBridgeError>>()?,
                    },
                )
            }
            (
                RuleFrame::LibraryTop(frame),
                PlayerChoice::SearchWithEntryChoices {
                    objects,
                    colors,
                    reveals,
                },
            ) if frame.kind() == spellwake_engine::effects::LibraryChoiceKind::Search => {
                let mut choices = colors
                    .iter()
                    .map(|entry| {
                        Ok((
                            self.object(&entry.object)?,
                            spellwake_engine::land::EntryChoice::Color(native_mana_color(
                                entry.color,
                            )),
                        ))
                    })
                    .collect::<Result<Vec<_>, NativeBridgeError>>()?;
                for entry in reveals {
                    choices.push((
                        self.object(&entry.object)?,
                        spellwake_engine::land::EntryChoice::Reveal(
                            entry
                                .card
                                .as_ref()
                                .map(|card| self.object(card))
                                .transpose()?,
                        ),
                    ));
                }
                DecisionReply::LibraryTop(
                    spellwake_engine::effects::LibraryTopReply::SearchWithEntryChoices {
                        selected: self.objects(objects)?,
                        choices,
                    },
                )
            }
            (RuleFrame::LibraryTop(_), _) => return Err(NativeBridgeError::Unsupported),
            (RuleFrame::ResolutionSelect(_), PlayerChoice::Objects { objects }) => {
                DecisionReply::SelectResolution(self.objects(objects)?)
            }
            (RuleFrame::CounterReplacement(frame), PlayerChoice::Number { value }) => {
                let count = String::from(value.clone())
                    .parse::<usize>()
                    .ok()
                    .filter(|count| *count <= frame.doublers())
                    .ok_or(NativeBridgeError::InvalidIntent)?;
                DecisionReply::ApplyCounterDoublersFirst(count)
            }
            (RuleFrame::TransformOrder(_), PlayerChoice::Ordering { ordered }) => {
                DecisionReply::TransformOrder(self.objects(ordered)?)
            }
            (RuleFrame::UntapKeepTapped(_), PlayerChoice::Objects { objects }) => {
                DecisionReply::UntapKeepTapped(self.objects(objects)?)
            }
            (RuleFrame::LinkedReturnOrder(_), PlayerChoice::Ordering { ordered }) => {
                DecisionReply::LinkedReturnOrder(self.objects(ordered)?)
            }
            (RuleFrame::ResolutionGraveyardOrder(_), PlayerChoice::Ordering { ordered }) => {
                DecisionReply::OrderResolutionGraveyard(self.objects(ordered)?)
            }
            (
                RuleFrame::OptionalEffect(frame),
                PlayerChoice::ImpulseCast {
                    face,
                    adventure,
                    target,
                    payment,
                    resources,
                    additional,
                    mana_abilities,
                    hybrid_choices,
                    chosen_x,
                    modes,
                    use_alternative,
                    permanent_targets,
                    slot_targets,
                    target_division,
                    fixed_targets,
                },
            ) if frame.exile_cast().is_some_and(|offer| {
                matches!(
                    offer.ability,
                    spellwake_engine::effects::ExileCastAbility::Miracle
                        | spellwake_engine::effects::ExileCastAbility::RevealedLibrary
                        | spellwake_engine::effects::ExileCastAbility::TargetedGraveyard
                        | spellwake_engine::effects::ExileCastAbility::Commander
                        | spellwake_engine::effects::ExileCastAbility::Siege
                        | spellwake_engine::effects::ExileCastAbility::FoundSpell
                        | spellwake_engine::effects::ExileCastAbility::MatchingHand
                        | spellwake_engine::effects::ExileCastAbility::Impulse
                        | spellwake_engine::effects::ExileCastAbility::ImmediateCast
                        | spellwake_engine::effects::ExileCastAbility::WhileSearchingLibrary
                )
            }) =>
            {
                DecisionReply::ImpulseCast {
                    mana_abilities: mana_abilities
                        .iter()
                        .map(|a| {
                            let source = self.object(&a.source)?;
                            let NativeReference::ManaAbility {
                                source: bound,
                                ability,
                            } = self.reference(&a.ability)?
                            else {
                                return Err(NativeBridgeError::WrongReferenceKind);
                            };
                            if bound != source {
                                return Err(NativeBridgeError::InvalidReference);
                            }
                            Ok(spellwake_engine::mana::CastManaActivation {
                                source,
                                ability,
                                payment: a
                                    .payment
                                    .as_ref()
                                    .map(|value| {
                                        if value.exile_cast_type.is_some()
                                            || value.graveyard_permission.is_some()
                                            || value.alternative_cost_source.is_some()
                                        {
                                            Err(NativeBridgeError::InvalidIntent)
                                        } else {
                                            Ok(self::payment(value))
                                        }
                                    })
                                    .transpose()?,
                                restricted_mana: a
                                    .payment
                                    .as_ref()
                                    .map(|value| self.restricted_payment(value))
                                    .transpose()?
                                    .unwrap_or_default(),
                                bundle: a.bundle.as_ref().map(bundle).transpose()?,
                                color: a.color.map(native_mana_color),
                                cost_objects: self.objects(&a.cost_objects)?,
                                recipient: a
                                    .recipient_seat_id
                                    .map(|seat| self.seat(seat))
                                    .transpose()?,
                            })
                        })
                        .collect::<Result<_, _>>()?,
                    target: target.as_ref().map(|t| self.target(t)).transpose()?,
                    payment: {
                        let mut result = self.cast_payment(
                            *use_alternative,
                            payment.as_ref(),
                            resources,
                            additional,
                        )?;
                        result.adventure = *adventure;
                        apply_cast_face(&mut result, *face);
                        result.hybrid_choices = hybrid_choices.iter().map(hybrid_side).collect();
                        result.fixed_targets = fixed_targets
                            .iter()
                            .map(|target| self.target(target))
                            .collect::<Result<_, _>>()?;
                        result.permanent_targets = permanent_targets
                            .iter()
                            .map(|target| self.target(target))
                            .collect::<Result<_, _>>()?;
                        result.slot_targets = self.native_slot_targets(slot_targets)?;
                        result.target_division = target_division.clone();
                        result.chosen_x = chosen_x.as_ref().map(|x| x.as_rules_integer().clone());
                        result.modes = modes
                            .iter()
                            .map(|m| {
                                Ok(spellwake_engine::mana::CastMode {
                                    mode: m.mode,
                                    targets: m
                                        .targets
                                        .iter()
                                        .map(|t| self.target(t))
                                        .collect::<Result<_, _>>()?,
                                    target: m
                                        .target
                                        .as_ref()
                                        .map(|t| self.target(t))
                                        .transpose()?,
                                })
                            })
                            .collect::<Result<_, NativeBridgeError>>()?;
                        result
                    },
                }
            }
            (
                RuleFrame::OptionalEffect(frame),
                PlayerChoice::MadnessCast {
                    face,
                    slot_targets,
                    target_division,
                    adventure,
                    chosen_x,
                    target,
                    payment,
                    resources,
                    additional,
                    mana_abilities,
                },
            ) if frame.exile_cast().is_some_and(|offer| {
                offer.ability == spellwake_engine::effects::ExileCastAbility::Madness
            }) =>
            {
                DecisionReply::MadnessCast {
                    mana_abilities: mana_abilities
                        .iter()
                        .map(|a| {
                            let source = self.object(&a.source)?;
                            let NativeReference::ManaAbility {
                                source: bound,
                                ability,
                            } = self.reference(&a.ability)?
                            else {
                                return Err(NativeBridgeError::WrongReferenceKind);
                            };
                            if bound != source {
                                return Err(NativeBridgeError::InvalidReference);
                            }
                            Ok(spellwake_engine::mana::CastManaActivation {
                                source,
                                ability,
                                payment: a
                                    .payment
                                    .as_ref()
                                    .map(|value| {
                                        if value.exile_cast_type.is_some()
                                            || value.graveyard_permission.is_some()
                                            || value.alternative_cost_source.is_some()
                                        {
                                            Err(NativeBridgeError::InvalidIntent)
                                        } else {
                                            Ok(self::payment(value))
                                        }
                                    })
                                    .transpose()?,
                                restricted_mana: a
                                    .payment
                                    .as_ref()
                                    .map(|value| self.restricted_payment(value))
                                    .transpose()?
                                    .unwrap_or_default(),
                                bundle: a.bundle.as_ref().map(bundle).transpose()?,
                                color: a.color.map(native_mana_color),
                                cost_objects: self.objects(&a.cost_objects)?,
                                recipient: a
                                    .recipient_seat_id
                                    .map(|seat| self.seat(seat))
                                    .transpose()?,
                            })
                        })
                        .collect::<Result<_, _>>()?,
                    target: target.as_ref().map(|t| self.target(t)).transpose()?,
                    payment: {
                        let mut price =
                            self.cast_payment(false, payment.as_ref(), resources, additional)?;
                        price.slot_targets = self.native_slot_targets(slot_targets)?;
                        price.target_division = target_division.clone();
                        price.adventure = *adventure;
                        apply_cast_face(&mut price, *face);
                        price.chosen_x = chosen_x.as_ref().map(|x| x.as_rules_integer().clone());
                        price
                    },
                }
            }
            (
                RuleFrame::OptionalEffect(frame),
                PlayerChoice::CascadeCast {
                    face,
                    slot_targets,
                    target_division,
                    adventure,
                    chosen_x,
                    target,
                    payment,
                    resources,
                    additional,
                },
            ) if frame.exile_cast().is_some_and(|offer| {
                offer.ability == spellwake_engine::effects::ExileCastAbility::Cascade
            }) =>
            {
                DecisionReply::CascadeCast {
                    target: target.as_ref().map(|t| self.target(t)).transpose()?,
                    payment: {
                        let mut price =
                            self.cast_payment(false, payment.as_ref(), resources, additional)?;
                        price.slot_targets = self.native_slot_targets(slot_targets)?;
                        price.target_division = target_division.clone();
                        price.adventure = *adventure;
                        apply_cast_face(&mut price, *face);
                        price.chosen_x = chosen_x.as_ref().map(|x| x.as_rules_integer().clone());
                        price
                    },
                }
            }
            (
                RuleFrame::OptionalEffect(frame),
                PlayerChoice::ReboundCast {
                    face,
                    slot_targets,
                    target_division,
                    adventure,
                    chosen_x,
                    target,
                    payment,
                    resources,
                    additional,
                },
            ) if frame.exile_cast().is_some_and(|offer| {
                offer.ability == spellwake_engine::effects::ExileCastAbility::Rebound
            }) =>
            {
                DecisionReply::ReboundCast {
                    target: target.as_ref().map(|t| self.target(t)).transpose()?,
                    payment: {
                        let mut price =
                            self.cast_payment(false, payment.as_ref(), resources, additional)?;
                        price.slot_targets = self.native_slot_targets(slot_targets)?;
                        price.target_division = target_division.clone();
                        price.adventure = *adventure;
                        apply_cast_face(&mut price, *face);
                        price.chosen_x = chosen_x.as_ref().map(|x| x.as_rules_integer().clone());
                        price
                    },
                }
            }
            (
                RuleFrame::OptionalEffect(frame),
                PlayerChoice::SuspendCast {
                    face,
                    slot_targets,
                    target_division,
                    adventure,
                    chosen_x,
                    target,
                    payment,
                    resources,
                    additional,
                },
            ) if frame.suspended_cast().is_some() => DecisionReply::SuspendCast {
                target: target.as_ref().map(|t| self.target(t)).transpose()?,
                payment: {
                    let mut price =
                        self.cast_payment(false, payment.as_ref(), resources, additional)?;
                    price.slot_targets = self.native_slot_targets(slot_targets)?;
                    price.target_division = target_division.clone();
                    price.adventure = *adventure;
                    apply_cast_face(&mut price, *face);
                    price.chosen_x = chosen_x.as_ref().map(|x| x.as_rules_integer().clone());
                    price
                },
            },
            (RuleFrame::OptionalEffect(frame), PlayerChoice::Decline {})
                if frame.exile_cast().is_some() =>
            {
                DecisionReply::OptionalEffect(
                    spellwake_engine::effects::OptionalEffectChoice::Decline,
                )
            }
            (RuleFrame::ZoneReplacement(frame), PlayerChoice::Option { option }) => {
                let NativeReference::ZoneReplacement(index) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::ZoneReplacement(
                    frame
                        .reply_at(index)
                        .ok_or(NativeBridgeError::InvalidReference)?,
                )
            }
            (RuleFrame::OptionalEffect(_), PlayerChoice::Option { option }) => {
                let NativeReference::OptionalEffect(value) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::OptionalEffect(value)
            }
            (
                RuleFrame::ResolutionPayment(_),
                PlayerChoice::Pay {
                    payment: allocation,
                },
            ) => DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(plain_payment(
                allocation,
            )?)),
            (RuleFrame::ResolutionPayment(_), PlayerChoice::Decline {}) => {
                DecisionReply::ResolutionPayment(ResolutionPaymentReply::Decline)
            }
            (RuleFrame::TimestampOrder(_), PlayerChoice::Ordering { ordered }) => {
                DecisionReply::TimestampOrder(
                    ordered
                        .iter()
                        .map(|handle| match self.reference(handle)? {
                            NativeReference::TokenMember(value) => Ok(value),
                            _ => Err(NativeBridgeError::WrongReferenceKind),
                        })
                        .collect::<Result<_, _>>()?,
                )
            }
            (
                RuleFrame::Checks(
                    CheckDecision::CleanupDiscard(_) | CheckDecision::CleanupSelect(_),
                ),
                PlayerChoice::Objects { objects },
            ) => DecisionReply::Discard(self.objects(objects)?),
            (
                RuleFrame::Checks(CheckDecision::ReturnCommanders(_)),
                PlayerChoice::Objects { objects },
            ) => DecisionReply::ReturnCommanders(self.objects(objects)?),
            (
                RuleFrame::Checks(CheckDecision::GraveyardOrder(_)),
                PlayerChoice::Ordering { ordered },
            ) => DecisionReply::OrderGraveyard(self.objects(ordered)?),
            (
                RuleFrame::Checks(CheckDecision::Legend(_)),
                PlayerChoice::Legend { conflict, keep },
            ) => {
                let NativeReference::Legend(conflict) = self.reference(conflict)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::KeepLegend {
                    conflict,
                    keep: self.object(keep)?,
                }
            }
            (RuleFrame::Triggers(_), PlayerChoice::Ordering { ordered }) => {
                DecisionReply::OrderTriggers(
                    ordered
                        .iter()
                        .map(|handle| match self.reference(handle)? {
                            NativeReference::Trigger(value) => Ok(value),
                            _ => Err(NativeBridgeError::WrongReferenceKind),
                        })
                        .collect::<Result<_, _>>()?,
                )
            }
            (RuleFrame::RevealedPiles(frame), PlayerChoice::Objects { objects })
                if matches!(
                    frame.choice(),
                    spellwake_engine::effects::PileChoice::Divide(_)
                ) =>
            {
                DecisionReply::SelectResolution(self.objects(objects)?)
            }
            (RuleFrame::RevealedPiles(frame), PlayerChoice::Number { value })
                if matches!(
                    frame.choice(),
                    spellwake_engine::effects::PileChoice::Take { .. }
                ) =>
            {
                DecisionReply::ChoosePile(
                    value
                        .to_usize()
                        .and_then(|n| u8::try_from(n).ok())
                        .ok_or(NativeBridgeError::WrongReferenceKind)?,
                )
            }
            (RuleFrame::RevealedPiles(frame), PlayerChoice::Ordering { ordered })
                if matches!(
                    frame.choice(),
                    spellwake_engine::effects::PileChoice::BottomOrder(_)
                        | spellwake_engine::effects::PileChoice::GraveyardOrder(_)
                ) =>
            {
                DecisionReply::OrderResolutionGraveyard(self.objects(ordered)?)
            }
            (RuleFrame::DrawReplacement(frame), PlayerChoice::Option { option }) => {
                use spellwake_engine::effects::{DrawReplacementChoice, DrawReplacementDomain};
                DecisionReply::DrawReplacement(match self.reference(option)? {
                    NativeReference::MiracleReveal(flag) => match frame.domain {
                        DrawReplacementDomain::RevealOpponentPayLife { .. } => {
                            DrawReplacementChoice::PayLifeToMill(flag)
                        }
                        _ => DrawReplacementChoice::Miracle(flag),
                    },
                    NativeReference::DrawLandKind(None) => match frame.domain {
                        DrawReplacementDomain::Dredge(_) => DrawReplacementChoice::Dredge(None),
                        _ => DrawReplacementChoice::Draw,
                    },
                    NativeReference::DrawLandKind(Some(true)) => DrawReplacementChoice::Land,
                    NativeReference::DrawLandKind(Some(false)) => DrawReplacementChoice::Nonland,
                    NativeReference::Object(id)
                        if matches!(frame.domain, DrawReplacementDomain::Dredge(_)) =>
                    {
                        DrawReplacementChoice::Dredge(Some(id))
                    }
                    _ => return Err(NativeBridgeError::WrongReferenceKind),
                })
            }
            (RuleFrame::DrawReplacement(frame), PlayerChoice::Target { target }) => {
                use spellwake_engine::effects::{DrawReplacementChoice, DrawReplacementDomain};
                DecisionReply::DrawReplacement(match (&frame.domain, self.target(target)?) {
                    (DrawReplacementDomain::OrderSources(sources), TargetRef::Object(id))
                        if sources.contains(&id) =>
                    {
                        DrawReplacementChoice::Source(id)
                    }
                    (DrawReplacementDomain::OpponentLibrary(_), TargetRef::Player(seat)) => {
                        DrawReplacementChoice::OpponentLibrary(seat)
                    }
                    (DrawReplacementDomain::Collector(_), TargetRef::Player(seat)) => {
                        DrawReplacementChoice::Collector(seat)
                    }
                    _ => return Err(NativeBridgeError::WrongReferenceKind),
                })
            }
            (RuleFrame::DrawReplacement(_), PlayerChoice::Ordering { ordered }) => {
                DecisionReply::DrawReplacement(
                    spellwake_engine::effects::DrawReplacementChoice::Bottom(
                        self.objects(ordered)?,
                    ),
                )
            }
            (RuleFrame::DamageSourceChoice(_), PlayerChoice::Option { option }) => {
                let NativeReference::DamageSource(value) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::ChooseDamageSource(value)
            }
            (RuleFrame::OpponentChoice(_), PlayerChoice::Target { target }) => {
                let TargetRef::Player(seat) = self.target(target)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::OpponentChoice(seat)
            }
            (RuleFrame::ReplacementChooser(_), PlayerChoice::Target { target }) => {
                let TargetRef::Player(seat) = self.target(target)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::ReplacementChooser(seat)
            }
            (RuleFrame::MyriadDefender(_), PlayerChoice::TargetList { targets, .. })
                if targets.len() <= 1 =>
            {
                DecisionReply::MyriadDefender(
                    targets
                        .first()
                        .map(|target| self.target(target))
                        .transpose()?,
                )
            }
            (RuleFrame::ReselectAttackDefender(_), PlayerChoice::TargetList { targets, .. })
                if targets.len() <= 1 =>
            {
                DecisionReply::ReselectAttackDefender(
                    targets
                        .first()
                        .map(|target| self.target(target))
                        .transpose()?,
                )
            }
            (RuleFrame::TokenDefender(_), PlayerChoice::Target { target }) => {
                DecisionReply::TokenDefender(self.target(target)?)
            }
            (RuleFrame::TriggerTarget(frame), PlayerChoice::TriggerModes { modes })
                if frame.modal().is_some() =>
            {
                DecisionReply::TriggerModes(
                    modes
                        .iter()
                        .map(|mode| {
                            Ok(spellwake_engine::mana::CastMode {
                                mode: mode.mode,
                                targets: mode
                                    .targets
                                    .iter()
                                    .map(|target| self.target(target))
                                    .collect::<Result<_, _>>()?,
                                target: mode
                                    .target
                                    .as_ref()
                                    .map(|target| self.target(target))
                                    .transpose()?,
                            })
                        })
                        .collect::<Result<_, NativeBridgeError>>()?,
                )
            }
            (
                RuleFrame::TriggerTarget(frame),
                PlayerChoice::TargetList {
                    slot_targets,
                    target_division,
                    ..
                },
            ) if frame.target_slots().is_some() => DecisionReply::TriggerSlotTargets {
                slot_targets: slot_targets
                    .iter()
                    .map(|slot| {
                        slot.iter()
                            .map(|target| self.target(target))
                            .collect::<Result<Vec<_>, _>>()
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                target_division: target_division.clone(),
            },
            (RuleFrame::TriggerTarget(frame), PlayerChoice::TargetList { targets, .. })
                if frame.ordered_any_target_bounds().is_some() =>
            {
                DecisionReply::TriggerPermanentTargets(
                    targets
                        .iter()
                        .map(|target| self.target(target))
                        .collect::<Result<_, _>>()?,
                )
            }
            (RuleFrame::TriggerTarget(frame), PlayerChoice::Objects { objects })
                if frame.permanent_target_bounds().is_some() =>
            {
                DecisionReply::TriggerPermanentTargets(
                    self.objects(objects)?
                        .into_iter()
                        .map(TargetRef::Object)
                        .collect(),
                )
            }
            (RuleFrame::TriggerTarget(frame), PlayerChoice::Target { target })
                if frame.modal().is_none() =>
            {
                DecisionReply::TriggerTarget(self.target(target)?)
            }
            (RuleFrame::TokenAuraChoice(_), PlayerChoice::Target { target }) => {
                DecisionReply::TokenAuraChoice(self.target(target)?)
            }
            (RuleFrame::LinkedAuraChoice(_), PlayerChoice::Target { target }) => {
                DecisionReply::LinkedAuraChoice(self.target(target)?)
            }
            (
                RuleFrame::Combat(CombatDecision::Attackers(_) | CombatDecision::Blockers(_)),
                PlayerChoice::PayAttackCost {
                    selected_objects,
                    life_symbols,
                    payment,
                },
            ) if matches!(
                frame,
                RuleFrame::Combat(CombatDecision::Attackers(f)) if f.payment().is_some()
            ) || matches!(
                frame,
                RuleFrame::Combat(CombatDecision::Blockers(f)) if f.payment().is_some()
            ) =>
            {
                DecisionReply::PayAttackCost {
                    selected_objects: selected_objects
                        .iter()
                        .map(|id| self.object(id))
                        .collect::<Result<_, _>>()?,
                    life_symbols: life_symbols.as_rules_integer().clone(),
                    mana: plain_payment(payment)?,
                }
            }
            (
                RuleFrame::Combat(CombatDecision::Attackers(_) | CombatDecision::Blockers(_)),
                PlayerChoice::RedeclareReversingMana { activations },
            ) if matches!(frame, RuleFrame::Combat(CombatDecision::Attackers(f)) if f.payment().is_some())
                || matches!(frame, RuleFrame::Combat(CombatDecision::Blockers(f)) if f.payment().is_some()) =>
            {
                DecisionReply::RedeclareReversingMana(
                    activations
                        .iter()
                        .map(|id| spellwake_engine::game::AttackManaId(*id))
                        .collect(),
                )
            }
            (
                RuleFrame::Combat(CombatDecision::Attackers(_) | CombatDecision::Blockers(_)),
                PlayerChoice::RedeclareKeepingMana {},
            ) if matches!(
                frame,
                RuleFrame::Combat(CombatDecision::Attackers(f)) if f.payment().is_some()
            ) || matches!(
                frame,
                RuleFrame::Combat(CombatDecision::Blockers(f)) if f.payment().is_some()
            ) =>
            {
                DecisionReply::RedeclareKeepingMana
            }
            (
                RuleFrame::Combat(CombatDecision::Attackers(_) | CombatDecision::Blockers(_)),
                PlayerChoice::Decline {},
            ) if matches!(
                frame,
                RuleFrame::Combat(CombatDecision::Attackers(f)) if f.payment().is_some()
            ) || matches!(
                frame,
                RuleFrame::Combat(CombatDecision::Blockers(f)) if f.payment().is_some()
            ) || self
                .source
                .execution()
                .has_staged_team_combat_declarations() =>
            {
                DecisionReply::RedeclareAttackers
            }
            (RuleFrame::CastRecovery(_), PlayerChoice::Pay { payment: value }) => {
                DecisionReply::CastRecovery(
                    spellwake_engine::effects::CastRecoveryChoice::RetryRestricted {
                        payment: Some(payment(value)),
                        restricted_mana: self.restricted_payment(value)?,
                    },
                )
            }
            (RuleFrame::CastRecovery(_), PlayerChoice::Decline {}) => {
                DecisionReply::CastRecovery(spellwake_engine::effects::CastRecoveryChoice::Abandon)
            }
            (
                RuleFrame::Combat(CombatDecision::Attackers(_)),
                PlayerChoice::Attackers { assignments },
            ) => {
                let mut bands = std::collections::BTreeMap::<u32, Vec<ObjectId>>::new();
                let attackers = assignments
                    .iter()
                    .map(|entry| {
                        let (defender, defending_planeswalker) = match &entry.defender {
                            PlayerTarget::Seat { seat_id } => (self.seat(*seat_id)?, None),
                            PlayerTarget::Object { handle } => {
                                let id = self.object(handle)?;
                                let view = self
                                    .source
                                    .execution()
                                    .current_characteristics(id)
                                    .map_err(|cause| {
                                        NativeBridgeError::Observation(Box::new(cause))
                                    })?
                                    .ok_or(NativeBridgeError::Unsupported)?;
                                (
                                    self.source
                                        .execution()
                                        .permanent_defender(&view)
                                        .ok_or(NativeBridgeError::Unsupported)?,
                                    Some(id),
                                )
                            }
                            PlayerTarget::Stack { .. } => {
                                return Err(NativeBridgeError::Unsupported);
                            }
                        };
                        let attacker = self.object(&entry.attacker)?;
                        if let Some(band) = entry.band {
                            bands.entry(band).or_default().push(attacker);
                        }
                        Ok(AttackDeclaration {
                            attacker,
                            defender,
                            defending_planeswalker,
                        })
                    })
                    .collect::<Result<_, _>>()?;
                if bands.is_empty() {
                    DecisionReply::DeclareAttackers(attackers)
                } else {
                    DecisionReply::DeclareBandedAttackers {
                        attackers,
                        bands: bands.into_values().collect(),
                    }
                }
            }
            (
                RuleFrame::Combat(CombatDecision::Blockers(_)),
                PlayerChoice::Blockers { assignments },
            ) => {
                let mut declarations = Vec::new();
                for entry in assignments {
                    let blocker = self.object(&entry.blocker)?;
                    for attacker in &entry.attackers {
                        declarations.push(BlockDeclaration {
                            blocker,
                            attacker: self.object(attacker)?,
                        });
                    }
                }
                DecisionReply::DeclareBlockers(declarations)
            }
            (
                RuleFrame::Combat(CombatDecision::DamageAssignments(frame)),
                PlayerChoice::CombatDamage { assignments },
            ) => DecisionReply::AssignCombatDamage(
                assignments
                    .iter()
                    .map(|entry| {
                        let source = self.object(&entry.source)?;
                        let domain = frame
                            .domains()
                            .iter()
                            .find(|domain| domain.source() == source)
                            .ok_or(NativeBridgeError::Unsupported)?;
                        Ok(CombatDamageAssignment {
                            source,
                            target: self.combat_recipient(&entry.target, domain.recipients())?,
                            amount: entry.amount.as_rules_integer().clone(),
                        })
                    })
                    .collect::<Result<_, _>>()?,
            ),
            (
                RuleFrame::Opening(OpeningDecision::Declare { .. }),
                PlayerChoice::Option { option },
            ) => {
                let NativeReference::Mulligan(value) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::Mulligan(value)
            }
            (
                RuleFrame::Opening(OpeningDecision::Bottom { .. }),
                PlayerChoice::Objects { objects },
            ) => DecisionReply::Bottom(self.objects(objects)?),
            (
                RuleFrame::Opening(
                    OpeningDecision::Companion { .. }
                    | OpeningDecision::PregameBattlefield { .. }
                    | OpeningDecision::PregameExile { .. },
                ),
                PlayerChoice::Objects { objects },
            ) => DecisionReply::OpeningBattlefield(self.objects(objects)?),
            (RuleFrame::CopyTargets(_), PlayerChoice::Option { option }) => {
                let NativeReference::CopyTargets(value) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::CopyTargets(value)
            }
            (RuleFrame::Damage(DamageDecision::Order(_)), PlayerChoice::Option { option }) => {
                let NativeReference::DamageApplication(value) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::DamageOrder(value)
            }
            (
                RuleFrame::Damage(DamageDecision::Allocation(_)),
                PlayerChoice::Prevention { allocations },
            ) => DecisionReply::AllocatePrevention(
                allocations
                    .iter()
                    .map(|entry| {
                        let NativeReference::DamageAttempt(attempt) =
                            self.reference(&entry.attempt)?
                        else {
                            return Err(NativeBridgeError::WrongReferenceKind);
                        };
                        Ok(DamageAllocation {
                            attempt,
                            amount: entry.amount.as_rules_integer().clone(),
                        })
                    })
                    .collect::<Result<_, _>>()?,
            ),
            (RuleFrame::ManaColor(_), PlayerChoice::Option { option }) => {
                let NativeReference::ManaColor(value) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::ManaColor(value)
            }
            (RuleFrame::EntryChoice(frame), PlayerChoice::Option { option })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::AlwaysChooseColor
                        | spellwake_engine::land::EntryTap::AlwaysChooseColorExcept(_)
                        | spellwake_engine::land::EntryTap::ChooseColor
                        | spellwake_engine::land::EntryTap::ChooseColorExcept(_)
                ) =>
            {
                let NativeReference::ManaColor(value) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::Color(value))
            }
            (RuleFrame::EntryChoice(frame), PlayerChoice::Option { option })
                if frame.rule().option_labels().is_some()
                    || matches!(
                        frame.rule(),
                        spellwake_engine::land::EntryTap::ChooseProgramOptions { .. }
                    ) =>
            {
                let NativeReference::OptionIndex(index) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::OptionIndex(index))
            }
            (RuleFrame::EntryChoice(frame), PlayerChoice::Option { option })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::UnlessPayLife(_)
                ) =>
            {
                let NativeReference::EntryPayLife(pay) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::PayLife(pay))
            }
            (RuleFrame::EntryChoice(frame), PlayerChoice::Decline {})
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::UnlessPayLife(_)
                ) =>
            {
                DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::PayLife(false))
            }
            (RuleFrame::TokenEntryChoice(frame), PlayerChoice::Option { option })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::UnlessPayLife(_)
                ) =>
            {
                let NativeReference::EntryPayLife(pay) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::TokenEntryChoice(spellwake_engine::land::EntryChoice::PayLife(pay))
            }
            (RuleFrame::TokenEntryChoice(frame), PlayerChoice::Decline {})
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::UnlessPayLife(_)
                ) =>
            {
                DecisionReply::TokenEntryChoice(spellwake_engine::land::EntryChoice::PayLife(false))
            }
            (RuleFrame::EntryChoice(frame), PlayerChoice::Objects { objects })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::UnlessRevealHandLandType(_, _)
                        | spellwake_engine::land::EntryTap::UnlessRevealHandSubtype { .. }
                        | spellwake_engine::land::EntryTap::ChoosePermanent { .. }
                        | spellwake_engine::land::EntryTap::ChooseLinkedExileCard { .. }
                ) =>
            {
                let values = self.objects(objects)?;
                if values.len() > 1 {
                    return Err(NativeBridgeError::Unsupported);
                }
                DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::Reveal(
                    values.first().copied(),
                ))
            }
            (
                RuleFrame::EntryChoice(frame),
                PlayerChoice::PromptChoice {
                    reply: crate::player_wire::PlayerPromptReply::Text { value },
                },
            ) if matches!(
                frame.rule(),
                spellwake_engine::land::EntryTap::ChooseText(_)
            ) =>
            {
                DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::Text(value.clone()))
            }
            (
                RuleFrame::Checks(CheckDecision::BattleProtector(_)),
                PlayerChoice::Target { target },
            ) => {
                let TargetRef::Player(seat) = self.target(target)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::OpponentChoice(seat)
            }
            (RuleFrame::EntryChoice(frame), PlayerChoice::Target { target })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::SiegeProtector
                        | spellwake_engine::land::EntryTap::ChosenOpponentControls
                        | spellwake_engine::land::EntryTap::ChooseOpponent
                        | spellwake_engine::land::EntryTap::ChoosePlayer
                ) =>
            {
                let TargetRef::Player(seat) = self.target(target)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::Opponent(seat))
            }
            (RuleFrame::TokenEntryChoice(frame), PlayerChoice::Target { target })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::SiegeProtector
                        | spellwake_engine::land::EntryTap::ChosenOpponentControls
                        | spellwake_engine::land::EntryTap::ChooseOpponent
                        | spellwake_engine::land::EntryTap::ChoosePlayer
                ) =>
            {
                let TargetRef::Player(seat) = self.target(target)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::TokenEntryChoice(spellwake_engine::land::EntryChoice::Opponent(seat))
            }
            (RuleFrame::TokenEntryChoice(frame), PlayerChoice::Option { option })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::AlwaysChooseColor
                        | spellwake_engine::land::EntryTap::AlwaysChooseColorExcept(_)
                        | spellwake_engine::land::EntryTap::ChooseColor
                        | spellwake_engine::land::EntryTap::ChooseColorExcept(_)
                ) =>
            {
                let NativeReference::ManaColor(value) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::TokenEntryChoice(spellwake_engine::land::EntryChoice::Color(value))
            }
            (RuleFrame::TokenEntryChoice(frame), PlayerChoice::Option { option })
                if frame.rule().option_labels().is_some()
                    || matches!(
                        frame.rule(),
                        spellwake_engine::land::EntryTap::ChooseProgramOptions { .. }
                    ) =>
            {
                let NativeReference::OptionIndex(index) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::TokenEntryChoice(spellwake_engine::land::EntryChoice::OptionIndex(
                    index,
                ))
            }
            (RuleFrame::TokenEntryChoice(frame), PlayerChoice::Objects { objects })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::UnlessRevealHandLandType(_, _)
                        | spellwake_engine::land::EntryTap::UnlessRevealHandSubtype { .. }
                        | spellwake_engine::land::EntryTap::ChoosePermanent { .. }
                        | spellwake_engine::land::EntryTap::ChooseLinkedExileCard { .. }
                ) =>
            {
                let values = self.objects(objects)?;
                if values.len() > 1 {
                    return Err(NativeBridgeError::Unsupported);
                }
                DecisionReply::TokenEntryChoice(spellwake_engine::land::EntryChoice::Reveal(
                    values.first().copied(),
                ))
            }
            (
                RuleFrame::TokenEntryChoice(frame),
                PlayerChoice::PromptChoice {
                    reply: crate::player_wire::PlayerPromptReply::Text { value },
                },
            ) if matches!(
                frame.rule(),
                spellwake_engine::land::EntryTap::ChooseText(_)
            ) =>
            {
                DecisionReply::TokenEntryChoice(spellwake_engine::land::EntryChoice::Text(
                    value.clone(),
                ))
            }
            (RuleFrame::EntryChoice(frame), PlayerChoice::TargetList { targets, .. })
                if frame.rule() == spellwake_engine::land::EntryTap::ChooseTwoPlayers =>
            {
                DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::Players(
                    self.entry_player_pair(targets)?,
                ))
            }
            (RuleFrame::TokenEntryChoice(frame), PlayerChoice::TargetList { targets, .. })
                if frame.rule() == spellwake_engine::land::EntryTap::ChooseTwoPlayers =>
            {
                DecisionReply::TokenEntryChoice(spellwake_engine::land::EntryChoice::Players(
                    self.entry_player_pair(targets)?,
                ))
            }
            (
                RuleFrame::EntryChoice(frame),
                PlayerChoice::PromptChoice {
                    reply: crate::player_wire::PlayerPromptReply::CardName { name },
                },
            ) if matches!(
                frame.rule(),
                spellwake_engine::land::EntryTap::ChooseCardName
                    | spellwake_engine::land::EntryTap::ChooseNonlandCardName
                    | spellwake_engine::land::EntryTap::ChooseCreatureCardName
            ) =>
            {
                let index = frame
                    .card_names()
                    .binary_search_by(|candidate| candidate.as_str().cmp(name.as_str()))
                    .map_err(|_| NativeBridgeError::InvalidIntent)?;
                DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::CardName(
                    spellwake_engine::land::CardNameIndex(index),
                ))
            }
            (RuleFrame::EntryChoice(frame), PlayerChoice::Option { option })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::ChooseCardName
                        | spellwake_engine::land::EntryTap::ChooseNonlandCardName
                        | spellwake_engine::land::EntryTap::ChooseCreatureCardName
                ) =>
            {
                let NativeReference::CardName(index) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                let execution = self.source.execution();
                let index = execution
                    .legacy_entry_card_name_index(
                        frame.rule(),
                        execution
                            .copiable_program(frame.object())
                            .or_else(|| execution.base_program(frame.object()))
                            .ok_or(NativeBridgeError::InvalidIntent)?,
                        index,
                    )
                    .ok_or(NativeBridgeError::InvalidIntent)?;
                DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::CardName(index))
            }
            (
                RuleFrame::TokenEntryChoice(frame),
                PlayerChoice::PromptChoice {
                    reply: crate::player_wire::PlayerPromptReply::CardName { name },
                },
            ) if matches!(
                frame.rule(),
                spellwake_engine::land::EntryTap::ChooseCardName
                    | spellwake_engine::land::EntryTap::ChooseNonlandCardName
                    | spellwake_engine::land::EntryTap::ChooseCreatureCardName
            ) =>
            {
                let index = frame
                    .card_names()
                    .binary_search_by(|candidate| candidate.as_str().cmp(name.as_str()))
                    .map_err(|_| NativeBridgeError::InvalidIntent)?;
                DecisionReply::TokenEntryChoice(spellwake_engine::land::EntryChoice::CardName(
                    spellwake_engine::land::CardNameIndex(index),
                ))
            }
            (RuleFrame::TokenEntryChoice(frame), PlayerChoice::Option { option })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::ChooseCardName
                        | spellwake_engine::land::EntryTap::ChooseNonlandCardName
                        | spellwake_engine::land::EntryTap::ChooseCreatureCardName
                ) =>
            {
                let NativeReference::CardName(index) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                let index = frame
                    .legacy_card_name_index(index)
                    .ok_or(NativeBridgeError::InvalidIntent)?;
                DecisionReply::TokenEntryChoice(spellwake_engine::land::EntryChoice::CardName(
                    index,
                ))
            }
            (RuleFrame::EntryChoice(frame), PlayerChoice::Option { option })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::ChooseCreatureType
                ) =>
            {
                let NativeReference::CreatureType(value) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::CreatureType(value))
            }
            (RuleFrame::TokenEntryChoice(frame), PlayerChoice::Option { option })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::ChooseCreatureType
                ) =>
            {
                let NativeReference::CreatureType(value) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::TokenEntryChoice(spellwake_engine::land::EntryChoice::CreatureType(
                    value,
                ))
            }
            (RuleFrame::EntryChoice(frame), PlayerChoice::Number { value })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::ReadAhead { .. }
                ) =>
            {
                DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::Chapter(
                    value
                        .to_usize()
                        .and_then(|n| u8::try_from(n).ok())
                        .ok_or(NativeBridgeError::WrongReferenceKind)?,
                ))
            }
            (RuleFrame::TokenEntryChoice(frame), PlayerChoice::Number { value })
                if matches!(
                    frame.rule(),
                    spellwake_engine::land::EntryTap::ReadAhead { .. }
                ) =>
            {
                DecisionReply::TokenEntryChoice(spellwake_engine::land::EntryChoice::Chapter(
                    value
                        .to_usize()
                        .and_then(|n| u8::try_from(n).ok())
                        .ok_or(NativeBridgeError::WrongReferenceKind)?,
                ))
            }
            (RuleFrame::Proliferate(_), PlayerChoice::TargetList { targets, .. }) => {
                DecisionReply::Proliferate(
                    targets
                        .iter()
                        .map(|who| self.target(who))
                        .collect::<Result<_, _>>()?,
                )
            }
            (RuleFrame::ResolutionManaColor(frame), PlayerChoice::Number { value })
                if frame.split().is_some() =>
            {
                DecisionReply::SplitMana(value.clone())
            }
            (RuleFrame::ResolutionManaColor(_), PlayerChoice::Option { option }) => {
                let NativeReference::ManaColor(value) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::ManaColor(value)
            }
            (RuleFrame::PromptChoice(frame), PlayerChoice::PromptChoice { reply }) => {
                use crate::player_wire::PlayerPromptReply;
                use spellwake_engine::toolbox::{PromptChoiceReply, ResolvedPromptDomain};
                let translated = match (&frame.domain, reply) {
                    (
                        ResolvedPromptDomain::Objects { .. },
                        PlayerPromptReply::Objects { objects },
                    ) => {
                        let ids = objects
                            .iter()
                            .map(|h| self.object(h))
                            .collect::<Result<Vec<_>, _>>()?;
                        PromptChoiceReply::Objects(ids)
                    }
                    (
                        ResolvedPromptDomain::Players { .. },
                        PlayerPromptReply::Players { seats },
                    ) => {
                        let native_seats = seats
                            .iter()
                            .map(|s| self.seat(*s))
                            .collect::<Result<Vec<_>, _>>()?;
                        PromptChoiceReply::Players(native_seats)
                    }
                    (
                        ResolvedPromptDomain::Options { .. },
                        PlayerPromptReply::Options { options },
                    ) => {
                        let mut indices = Vec::with_capacity(options.len());
                        for opt in options {
                            let NativeReference::OptionIndex(idx) = self.reference(opt)? else {
                                return Err(NativeBridgeError::WrongReferenceKind);
                            };
                            indices.push(idx);
                        }
                        PromptChoiceReply::Options(indices)
                    }
                    (ResolvedPromptDomain::Number { .. }, PlayerPromptReply::Number { value }) => {
                        PromptChoiceReply::Number(value.clone())
                    }
                    (
                        ResolvedPromptDomain::Color { .. },
                        PlayerPromptReply::Options { options },
                    ) => {
                        let [opt] = options.as_slice() else {
                            return Err(NativeBridgeError::Unsupported);
                        };
                        let NativeReference::ManaColor(color) = self.reference(opt)? else {
                            return Err(NativeBridgeError::WrongReferenceKind);
                        };
                        PromptChoiceReply::Color(color)
                    }
                    (
                        ResolvedPromptDomain::CardType { allowed },
                        PlayerPromptReply::Options { options },
                    ) => {
                        let [opt] = options.as_slice() else {
                            return Err(NativeBridgeError::Unsupported);
                        };
                        let NativeReference::OptionIndex(idx) = self.reference(opt)? else {
                            return Err(NativeBridgeError::WrongReferenceKind);
                        };
                        let ty = *allowed
                            .get(usize::from(idx))
                            .ok_or(NativeBridgeError::InvalidReference)?;
                        PromptChoiceReply::CardType(ty)
                    }
                    (
                        ResolvedPromptDomain::CreatureType { .. },
                        PlayerPromptReply::Options { options },
                    ) => {
                        let [opt] = options.as_slice() else {
                            return Err(NativeBridgeError::Unsupported);
                        };
                        let NativeReference::CreatureType(ct) = self.reference(opt)? else {
                            return Err(NativeBridgeError::WrongReferenceKind);
                        };
                        PromptChoiceReply::CreatureType(ct)
                    }
                    (
                        ResolvedPromptDomain::BasicLandType { allowed },
                        PlayerPromptReply::Options { options },
                    ) => {
                        let [opt] = options.as_slice() else {
                            return Err(NativeBridgeError::Unsupported);
                        };
                        let NativeReference::OptionIndex(idx) = self.reference(opt)? else {
                            return Err(NativeBridgeError::WrongReferenceKind);
                        };
                        let lt = *allowed
                            .get(usize::from(idx))
                            .ok_or(NativeBridgeError::InvalidReference)?;
                        PromptChoiceReply::BasicLandType(lt)
                    }
                    (
                        ResolvedPromptDomain::PlaneswalkerType { .. },
                        PlayerPromptReply::Options { options },
                    ) => {
                        let [opt] = options.as_slice() else {
                            return Err(NativeBridgeError::Unsupported);
                        };
                        let NativeReference::PlaneswalkerType(pw) = self.reference(opt)? else {
                            return Err(NativeBridgeError::WrongReferenceKind);
                        };
                        PromptChoiceReply::PlaneswalkerType(pw)
                    }
                    (
                        ResolvedPromptDomain::CardName { .. },
                        PlayerPromptReply::CardName { name },
                    ) => PromptChoiceReply::CardName(name.clone()),
                    (
                        ResolvedPromptDomain::Partition { .. },
                        PlayerPromptReply::Partition { piles },
                    ) => {
                        let mut native_piles = Vec::with_capacity(piles.len());
                        for pile in piles {
                            let ids = pile
                                .iter()
                                .map(|h| self.object(h))
                                .collect::<Result<Vec<_>, _>>()?;
                            native_piles.push(ids);
                        }
                        PromptChoiceReply::Partition(native_piles)
                    }
                    (
                        ResolvedPromptDomain::Distribute { .. },
                        PlayerPromptReply::Distribution { allocations },
                    ) => {
                        let mut dist = std::collections::BTreeMap::new();
                        for (handle, share) in allocations {
                            let id = self.object(handle)?;
                            dist.insert(id, *share);
                        }
                        PromptChoiceReply::Distribution(dist)
                    }
                    (ResolvedPromptDomain::Text { .. }, PlayerPromptReply::Text { value }) => {
                        PromptChoiceReply::Text(value.clone())
                    }
                    (
                        ResolvedPromptDomain::Artist | ResolvedPromptDomain::ArtistExcluding(_),
                        PlayerPromptReply::Text { value },
                    ) => PromptChoiceReply::Artist(value.clone()),
                    (
                        ResolvedPromptDomain::Targets { .. },
                        PlayerPromptReply::Targets { targets },
                    ) => {
                        let mut out = Vec::with_capacity(targets.len());
                        for target in targets {
                            out.push(self.target(target)?);
                        }
                        PromptChoiceReply::Targets(out)
                    }
                    _ => return Err(NativeBridgeError::Unsupported),
                };
                DecisionReply::PromptChoice(translated)
            }
            (
                RuleFrame::OptionIndex(_) | RuleFrame::Checks(CheckDecision::AssignSector(_)),
                PlayerChoice::Option { option },
            ) => {
                let NativeReference::OptionIndex(index) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::OptionIndex(index)
            }
            (RuleFrame::CreatureType(_), PlayerChoice::Option { option }) => {
                let NativeReference::CreatureType(value) = self.reference(option)? else {
                    return Err(NativeBridgeError::WrongReferenceKind);
                };
                DecisionReply::CreatureType(value)
            }
            _ => return Err(NativeBridgeError::Unsupported),
        })
    }
}

fn translate_protection_clause(
    clause: &crate::player_wire::PlayerProtectionClause,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
) -> Result<spellwake_engine::characteristics::ProtectionClause, NativeBridgeError> {
    use crate::player_wire::{
        PlayerProtectionColorFilter, PlayerProtectionFlag, PlayerProtectionSubtype,
    };
    use spellwake_engine::{
        characteristics::ProtectionClause,
        land::LandType,
        program::{
            ArtifactSubtype, EnchantmentSubtype, ObjectColorFilter, PlaneswalkerSubtype,
            SingleSubtype, SpellSubtype,
        },
    };
    if clause.mana_value_min == Some(0) {
        return Err(NativeBridgeError::InvalidIntent);
    }
    let mut flags = 0u64;
    if clause.mana_value_max.is_some() {
        flags |= ProtectionClause::FLAG_HAS_MV_MAX;
    }
    for flag in &clause.flags {
        let bit = match flag {
            PlayerProtectionFlag::OddManaValue => ProtectionClause::FLAG_ODD_MV,
            PlayerProtectionFlag::EvenManaValue => ProtectionClause::FLAG_EVEN_MV,
            PlayerProtectionFlag::Tapped => ProtectionClause::FLAG_TAPPED,
            PlayerProtectionFlag::Untapped => ProtectionClause::FLAG_UNTAPPED,
            PlayerProtectionFlag::Token => ProtectionClause::FLAG_TOKEN,
            PlayerProtectionFlag::Nontoken => ProtectionClause::FLAG_NONTOKEN,
            PlayerProtectionFlag::Commander => ProtectionClause::FLAG_COMMANDER,
            PlayerProtectionFlag::Noncommander => ProtectionClause::FLAG_NONCOMMANDER,
            PlayerProtectionFlag::Historic => ProtectionClause::FLAG_HISTORIC,
            PlayerProtectionFlag::Modified => ProtectionClause::FLAG_MODIFIED,
            PlayerProtectionFlag::Enchanted => ProtectionClause::FLAG_ENCHANTED,
            PlayerProtectionFlag::Equipped => ProtectionClause::FLAG_EQUIPPED,
            PlayerProtectionFlag::ControllerOpponent => ProtectionClause::FLAG_CONTROLLER_OPPONENT,
            PlayerProtectionFlag::ControllerYou => ProtectionClause::FLAG_CONTROLLER_YOU,
            PlayerProtectionFlag::ControllerNotYou => ProtectionClause::FLAG_CONTROLLER_NOT_YOU,
            PlayerProtectionFlag::IsAbility => ProtectionClause::FLAG_IS_ABILITY,
            PlayerProtectionFlag::IsSpell => ProtectionClause::FLAG_IS_SPELL,
            PlayerProtectionFlag::IsPermanent => ProtectionClause::FLAG_IS_PERMANENT,
            PlayerProtectionFlag::CommanderColor => ProtectionClause::FLAG_COMMANDER_COLOR,
            PlayerProtectionFlag::ChosenColor => ProtectionClause::FLAG_CHOSEN_COLOR,
            PlayerProtectionFlag::ChosenCardType => ProtectionClause::FLAG_CHOSEN_CARD_TYPE,
            PlayerProtectionFlag::ChosenCreatureType => ProtectionClause::FLAG_CHOSEN_CREATURE_TYPE,
            PlayerProtectionFlag::ChosenName => ProtectionClause::FLAG_CHOSEN_NAME,
            PlayerProtectionFlag::ChosenPlayer => ProtectionClause::FLAG_CHOSEN_PLAYER,
            PlayerProtectionFlag::ForbidSubtype => ProtectionClause::FLAG_FORBID_SUBTYPE,
        };
        if (flags & bit) != 0 {
            return Err(NativeBridgeError::InvalidIntent);
        }
        flags |= bit;
    }
    let color = match &clause.color {
        PlayerProtectionColorFilter::Any => ObjectColorFilter::Any,
        PlayerProtectionColorFilter::Colorless => ObjectColorFilter::Colorless,
        PlayerProtectionColorFilter::Colored => ObjectColorFilter::Colored,
        PlayerProtectionColorFilter::Multicolored => ObjectColorFilter::Multicolored,
        PlayerProtectionColorFilter::Monocolored => ObjectColorFilter::Monocolored,
        PlayerProtectionColorFilter::Mask { any_of, none_of } => ObjectColorFilter::Mask {
            any_of: translate_color_mask(any_of)?,
            none_of: translate_color_mask(none_of)?,
        },
    };
    let subtype = clause
        .subtype
        .as_ref()
        .map(|sub| match sub {
            PlayerProtectionSubtype::Creature { subtype } => Ok(SingleSubtype::Creature(
                vocabulary
                    .resolve_label(subtype.as_str())
                    .ok_or(NativeBridgeError::InvalidIntent)?,
            )),
            PlayerProtectionSubtype::Land { subtype } => Ok(SingleSubtype::Land(
                LandType::from_wire_label(subtype).ok_or(NativeBridgeError::InvalidIntent)?,
            )),
            PlayerProtectionSubtype::Artifact { subtype } => Ok(SingleSubtype::Artifact(
                ArtifactSubtype::from_wire_label(subtype)
                    .ok_or(NativeBridgeError::InvalidIntent)?,
            )),
            PlayerProtectionSubtype::Enchantment { subtype } => Ok(SingleSubtype::Enchantment(
                EnchantmentSubtype::from_wire_label(subtype)
                    .ok_or(NativeBridgeError::InvalidIntent)?,
            )),
            PlayerProtectionSubtype::Planeswalker { subtype } => Ok(SingleSubtype::Planeswalker(
                PlaneswalkerSubtype::from_label(subtype).ok_or(NativeBridgeError::InvalidIntent)?,
            )),
            PlayerProtectionSubtype::Spell { subtype } => Ok(SingleSubtype::Spell(
                SpellSubtype::from_wire_label(subtype).ok_or(NativeBridgeError::InvalidIntent)?,
            )),
            PlayerProtectionSubtype::Aura => Ok(SingleSubtype::Aura),
        })
        .transpose()?;
    Ok(ProtectionClause {
        any_types: translate_card_type_mask(&clause.any_types)?,
        required_types: translate_card_type_mask(&clause.required_types)?,
        forbidden_types: translate_card_type_mask(&clause.forbidden_types)?,
        required_supertypes: translate_supertype_mask(&clause.required_supertypes)?,
        forbidden_supertypes: translate_supertype_mask(&clause.forbidden_supertypes)?,
        color,
        subtype,
        mana_value_min: clause.mana_value_min.unwrap_or(0),
        mana_value_max: clause.mana_value_max.unwrap_or(0),
        word_count_in_name: 0,
        flags,
    })
}

fn translate_color_mask(
    colors: &[crate::player_wire::ManaColor],
) -> Result<spellwake_engine::program::ColorMask, NativeBridgeError> {
    let mut mask = spellwake_engine::program::ColorMask::EMPTY;
    for color in colors {
        let native = translate_mana_color_from_wire(*color)?;
        if mask.contains(native) {
            return Err(NativeBridgeError::InvalidIntent);
        }
        mask = mask.with(native);
    }
    Ok(mask)
}

fn translate_card_type_mask(
    types: &[crate::player_wire::PlayerCardType],
) -> Result<spellwake_engine::program::CardTypeMask, NativeBridgeError> {
    let mut mask = spellwake_engine::program::CardTypeMask::EMPTY;
    for kind in types {
        let native = translate_card_type_from_wire(*kind);
        if mask.contains(native) {
            return Err(NativeBridgeError::InvalidIntent);
        }
        mask = mask.with(native);
    }
    Ok(mask)
}

fn translate_supertype_mask(
    supertypes: &[String],
) -> Result<spellwake_engine::program::SupertypeMask, NativeBridgeError> {
    use spellwake_engine::program::{Supertype, SupertypeMask};
    let mut mask = SupertypeMask::EMPTY;
    for label in supertypes {
        let native = Supertype::from_wire_label(label).ok_or(NativeBridgeError::InvalidIntent)?;
        let bit = SupertypeMask::from_supertype(native);
        if mask.union(bit) == mask {
            return Err(NativeBridgeError::InvalidIntent);
        }
        mask = mask.union(bit);
    }
    Ok(mask)
}

fn opt_map<T, U>(val: Option<T>, f: impl FnOnce(T) -> Option<U>) -> Option<Option<U>> {
    match val {
        Some(v) => Some(Some(f(v)?)),
        None => Some(None),
    }
}

#[cfg(test)]
pub(super) fn translate_restricted_for_test(
    value: &PlayerPayment,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
) -> Result<Vec<spellwake_engine::mana::RestrictedManaSpend>, NativeBridgeError> {
    translate_restricted_payment(value, vocabulary, |_| Ok(SeatId(1)))
}

pub(crate) fn translate_restricted_mana(
    scope: &NativeScope<'_>,
    value: &PlayerPayment,
) -> Result<Vec<spellwake_engine::mana::RestrictedManaSpend>, NativeBridgeError> {
    translate_restricted_payment(
        value,
        scope.source.execution().creature_vocabulary(),
        |seat| scope.seat(seat),
    )
}

pub(super) fn project_hybrid_side(
    side: spellwake_engine::mana::HybridSide,
) -> crate::player_wire::PlayerHybridSide {
    use crate::player_wire::PlayerHybridSide;
    use spellwake_engine::mana::HybridSide;
    match side {
        HybridSide::First => PlayerHybridSide::First,
        HybridSide::Second => PlayerHybridSide::Second,
        HybridSide::Third => PlayerHybridSide::Third,
    }
}

pub(super) fn project_cast_face(
    face: spellwake_engine::decision_session::CastFace,
) -> crate::player_wire::PlayerCastFace {
    use crate::player_wire::PlayerCastFace;
    use spellwake_engine::decision_session::CastFace;
    match face {
        CastFace::SplitLeft => PlayerCastFace::SplitLeft,
        CastFace::SplitRight => PlayerCastFace::SplitRight,
        CastFace::SplitBoth => PlayerCastFace::SplitBoth,
        CastFace::SplitExtra { index } => PlayerCastFace::SplitExtra { index },
        CastFace::Disturb => PlayerCastFace::Disturb,
        CastFace::ModalBack => PlayerCastFace::ModalBack,
        CastFace::Prototype => PlayerCastFace::Prototype,
        CastFace::Prepare => PlayerCastFace::Prepare,
    }
}

pub(super) fn project_cast_intent(
    scope: &NativeScope<'_>,
    intent: &spellwake_engine::decision_session::CastIntent,
) -> Option<crate::player_wire::PlayerCastIntent> {
    Some(crate::player_wire::PlayerCastIntent {
        creature_type: intent.creature_type.clone(),
        life_source: opt_map(intent.life_source, |id| scope.handle_of_object(id))?,
        extra_life_sources: intent
            .extra_life_sources
            .iter()
            .map(|&id| scope.handle_of_object(id))
            .collect::<Option<Vec<_>>>()?,
        extra_counter_payments: intent
            .extra_counter_payments
            .iter()
            .map(|&(id, n)| Some((scope.handle_of_object(id)?, n)))
            .collect::<Option<Vec<_>>>()?,
        counter_source: opt_map(intent.counter_source, |id| scope.handle_of_object(id))?,
        counter_mana: intent.counter_mana,
        assistant_seat_id: opt_map(intent.assistant_seat, |s| scope.app_seat(s))?,
        open_mana_window: intent.open_mana_window,
    })
}

pub(super) fn project_plain_payment(p: &ManaPayment) -> PlayerPayment {
    let mut out = legal_surface::empty_payment();
    out.from_lots = p
        .from_lots
        .iter()
        .filter_map(|(&id, n)| {
            Some((
                id,
                crate::player_wire::RulesCount::try_from(String::from(n.clone())).ok()?,
            ))
        })
        .collect();
    out.spend = p
        .spend
        .iter()
        .filter_map(|s| {
            Some(crate::player_wire::ManaSpend {
                color: legal_surface::wire_mana_color(s.mana_type),
                amount: crate::player_wire::RulesCount::try_from(String::from(s.amount.clone()))
                    .ok()?,
            })
        })
        .collect();
    out
}

pub(crate) fn project_restricted_list(
    scope: &NativeScope<'_>,
    list: &[spellwake_engine::mana::RestrictedManaSpend],
) -> Option<Vec<crate::player_wire::PlayerRestrictedManaSpend>> {
    let vocab = scope.source.execution().creature_vocabulary();
    list.iter()
        .map(|entry| {
            projection::project_restricted_mana_spend(
                entry.mana_type,
                &entry.restriction,
                &entry.amount,
                vocab,
                |seat| {
                    scope
                        .app_seat(seat)
                        .ok_or(NativeProjectionError::MissingNativeValue)
                },
            )
            .ok()
        })
        .collect()
}

pub(super) fn project_native_payment(
    scope: &NativeScope<'_>,
    p: &spellwake_engine::decision_session::NativePayment,
) -> Option<PlayerPayment> {
    let mut out = project_plain_payment(&p.payment);
    out.restricted_mana = project_restricted_list(scope, &p.restricted_mana)?;
    out.exile_cast_type = p.exile_cast_type.map(projection::values::card_type);
    out.graveyard_permission = opt_map(p.graveyard_permission, |id| scope.handle_of_object(id))?;
    out.alternative_cost_source =
        opt_map(p.alternative_cost_source, |id| scope.handle_of_object(id))?;
    out.use_granted_flashback = p.use_granted_flashback;
    Some(out)
}

fn wire_char_color(c: spellwake_engine::characteristics::Color) -> ManaColor {
    use spellwake_engine::characteristics::Color;
    match c {
        Color::White => ManaColor::White,
        Color::Blue => ManaColor::Blue,
        Color::Black => ManaColor::Black,
        Color::Red => ManaColor::Red,
        Color::Green => ManaColor::Green,
    }
}

pub(super) fn project_cast_resource(
    scope: &NativeScope<'_>,
    res: &spellwake_engine::decision_session::NativeCastResource,
) -> Option<crate::player_wire::PlayerCastResource> {
    use crate::player_wire::PlayerCastResource;
    use spellwake_engine::decision_session::NativeCastResource;
    use spellwake_engine::mana::CastResource;
    let obj = |id: ObjectId| scope.handle_of_object(id);
    Some(match res {
        NativeCastResource::Splice { card, target } => PlayerCastResource::Splice {
            source: obj(*card)?,
            target: opt_map(*target, |t| scope.target_handle(t))?,
        },
        NativeCastResource::Resource(r) => match *r {
            CastResource::Offering(id) => PlayerCastResource::Offering { source: obj(id)? },
            CastResource::Casualty(id) => PlayerCastResource::Casualty { source: obj(id)? },
            CastResource::RemoveCounterForReduction { permanent, count } => {
                PlayerCastResource::RemoveCounterForReduction {
                    source: obj(permanent)?,
                    count,
                }
            }
            CastResource::WebSlinging(id) => PlayerCastResource::WebSlinging { source: obj(id)? },
            CastResource::Emerge(id) => PlayerCastResource::Emerge { source: obj(id)? },
            CastResource::Sneak(id) => PlayerCastResource::Sneak { source: obj(id)? },
            CastResource::Bargain(id) => PlayerCastResource::Bargain { source: obj(id)? },
            CastResource::Convoke { creature, color } => PlayerCastResource::Convoke {
                source: obj(creature)?,
                color: color.map(wire_char_color),
            },
            CastResource::Improvise(id) => PlayerCastResource::Improvise { source: obj(id)? },
            CastResource::Retrace(id) => PlayerCastResource::Retrace { source: obj(id)? },
            CastResource::JumpStart(id) => PlayerCastResource::JumpStart { source: obj(id)? },
            CastResource::Escape(id) => PlayerCastResource::Escape { source: obj(id)? },
            CastResource::DiscardForSpell(id) => {
                PlayerCastResource::DiscardForSpell { source: obj(id)? }
            }
            CastResource::SacrificeForSpell(id) => {
                PlayerCastResource::SacrificeForSpell { source: obj(id)? }
            }
            CastResource::ExileGraveyardCreatureForSpell(id) => {
                PlayerCastResource::ExileGraveyardCreatureForSpell { source: obj(id)? }
            }
            CastResource::ExileGraveyardCardForSpell(id) => {
                PlayerCastResource::ExileGraveyardCardForSpell { source: obj(id)? }
            }
            CastResource::RevealColorlessCreature(id) => {
                PlayerCastResource::RevealColorlessCreature { source: obj(id)? }
            }
            CastResource::ExileHandForAlternative(id) => {
                PlayerCastResource::ExileHandForAlternative { source: obj(id)? }
            }
            CastResource::TapForAlternative(id) => {
                PlayerCastResource::TapForAlternative { source: obj(id)? }
            }
            CastResource::TapForFlashback(id) => {
                PlayerCastResource::TapForFlashback { source: obj(id)? }
            }
            CastResource::TapCreatureForSpell(id) => {
                PlayerCastResource::TapCreatureForSpell { source: obj(id)? }
            }
            CastResource::FlashbackSacrifice(id) => {
                PlayerCastResource::FlashbackSacrifice { source: obj(id)? }
            }
            CastResource::ExileCreatureForReduction(id) => {
                PlayerCastResource::ExileCreatureForReduction { source: obj(id)? }
            }
            CastResource::Delve(id) => PlayerCastResource::Delve { source: obj(id)? },
            CastResource::ExtraCost(id) => PlayerCastResource::ExtraCost { source: obj(id)? },
        },
    })
}

fn project_bundle(
    bundle: &std::collections::BTreeMap<ManaType, spellwake_contracts::RulesInteger>,
) -> Option<PlayerPayment> {
    let mut out = legal_surface::empty_payment();
    for (&k, v) in bundle {
        out.spend.push(crate::player_wire::ManaSpend {
            color: legal_surface::wire_mana_color(k),
            amount: crate::player_wire::RulesCount::try_from(String::from(v.clone())).ok()?,
        });
    }
    Some(out)
}

fn project_cast_modes(
    scope: &NativeScope<'_>,
    modes: &[spellwake_engine::mana::CastMode],
) -> Option<Vec<crate::player_wire::PlayerCastMode>> {
    modes
        .iter()
        .map(|m| {
            Some(crate::player_wire::PlayerCastMode {
                mode: m.mode,
                target: opt_map(m.target, |t| scope.target_handle(t))?,
                targets: m
                    .targets
                    .iter()
                    .map(|&t| scope.target_handle(t))
                    .collect::<Option<Vec<_>>>()?,
            })
        })
        .collect()
}

fn project_casting_face(
    p: &spellwake_engine::mana::CastingPayment,
) -> Option<crate::player_wire::PlayerCastFace> {
    use crate::player_wire::PlayerCastFace;
    use spellwake_engine::program::SplitHalf;
    if p.fused {
        Some(PlayerCastFace::SplitBoth)
    } else if p.disturb {
        Some(PlayerCastFace::Disturb)
    } else if p.modal_back {
        Some(PlayerCastFace::ModalBack)
    } else if p.prototype {
        Some(PlayerCastFace::Prototype)
    } else if p.prepare {
        Some(PlayerCastFace::Prepare)
    } else {
        match p.split_half {
            Some(SplitHalf::Left) => Some(PlayerCastFace::SplitLeft),
            Some(SplitHalf::Right) => Some(PlayerCastFace::SplitRight),
            Some(SplitHalf::Extra(index)) => Some(PlayerCastFace::SplitExtra { index }),
            None => None,
        }
    }
}

/// Bind a native engine `GameCommand` to its viewer-scoped `PlayerAction` wire representation.
/// Returns `None` if any referenced object, stack entry, ability, or seat is hidden from the viewer.
pub(crate) fn command_to_action(
    scope: &NativeScope<'_>,
    cmd: &GameCommand,
) -> Option<PlayerAction> {
    use crate::player_wire::{
        PlayerAdditionalCost, PlayerCastIntent, PlayerFaceDownKind, RulesCount,
    };
    use spellwake_engine::{
        activated::{ActivatedAbilityId, ActivationOrigin},
        characteristics::{ActivatedAbilityKey, EffectInstanceKey},
        decision_session::NativeCastResource,
        face_down::FaceDownKind,
    };
    let obj = |id: ObjectId| scope.handle_of_object(id);
    let act_ab =
        |source: ObjectId, ability: ActivatedAbilityId, grant: Option<EffectInstanceKey>| {
            let key = match grant {
                Some(effect) => ActivatedAbilityKey::Granted { effect, ability },
                None => ActivatedAbilityKey::Printed(ability),
            };
            scope.handle_of(NativeReference::ActivatedAbility {
                source,
                ability: key,
            })
        };
    let mana_ab = |source: ObjectId, ability| {
        scope.handle_of(NativeReference::ManaAbility { source, ability })
    };
    let opt_pay = |p: &Option<ManaPayment>| p.as_ref().map(project_plain_payment);
    let rc =
        |v: &spellwake_contracts::RulesInteger| RulesCount::try_from(String::from(v.clone())).ok();

    Some(match cmd {
        GameCommand::PlayLand { land } => PlayerAction::PlayLand {
            source: obj(*land)?,
        },
        GameCommand::PlayLandWithEntryColor { land, color } => {
            PlayerAction::PlayLandWithEntryColor {
                source: obj(*land)?,
                color: legal_surface::wire_mana_color(*color),
            }
        }
        GameCommand::PlayLandWithEntryReveal { land, reveal } => {
            PlayerAction::PlayLandWithEntryReveal {
                source: obj(*land)?,
                reveal: opt_map(*reveal, obj)?,
            }
        }
        GameCommand::RollPlanarDie => PlayerAction::RollPlanarDie {},
        GameCommand::DiscardSpecialAction { source } => PlayerAction::DiscardSpecialAction {
            source: obj(*source)?,
        },
        GameCommand::RevealCompanion { card } => {
            PlayerAction::RevealCompanion { card: obj(*card)? }
        }
        GameCommand::CompanionPutIntoHand { card, payment } => PlayerAction::CompanionPutIntoHand {
            card: obj(*card)?,
            payment: opt_pay(payment),
        },
        GameCommand::PayToIgnoreStatic {
            source,
            ability,
            payment,
        } => PlayerAction::PayToIgnoreStatic {
            source: obj(*source)?,
            ability: ability.0,
            payment: opt_pay(payment),
        },
        GameCommand::Augment {
            source,
            host,
            payment,
        } => PlayerAction::Augment {
            source: obj(*source)?,
            host: obj(*host)?,
            payment: opt_pay(payment),
        },
        GameCommand::Plot { source, payment } => PlayerAction::Plot {
            source: obj(*source)?,
            payment: opt_pay(payment),
        },
        GameCommand::Foretell { source, payment } => PlayerAction::Foretell {
            source: obj(*source)?,
            payment: opt_pay(payment),
        },
        GameCommand::Suspend { source, payment } => PlayerAction::Suspend {
            source: obj(*source)?,
            payment: opt_pay(payment),
        },
        GameCommand::CastFaceDown {
            spell,
            kind,
            payment,
            restricted_mana,
        } => {
            let mut pay = payment.as_ref().map(project_plain_payment);
            if !restricted_mana.is_empty() {
                let p = pay.get_or_insert_with(legal_surface::empty_payment);
                p.restricted_mana = project_restricted_list(scope, restricted_mana)?;
            }
            PlayerAction::CastFaceDown {
                source: obj(*spell)?,
                appearance: match kind {
                    FaceDownKind::Manifest => PlayerFaceDownKind::Manifest,
                    FaceDownKind::Cloak => PlayerFaceDownKind::Cloak,
                    FaceDownKind::Forest => PlayerFaceDownKind::Forest,
                    FaceDownKind::Morph => PlayerFaceDownKind::Morph,
                    FaceDownKind::Disguise => PlayerFaceDownKind::Disguise,
                    FaceDownKind::HiddenAgenda | FaceDownKind::FaceDownCreature => return None,
                },
                payment: pay,
            }
        }
        GameCommand::TurnFaceUp {
            permanent,
            ability,
            payment,
            selected_objects,
        } => PlayerAction::TurnFaceUp {
            source: obj(*permanent)?,
            ability: u16::try_from(*ability).ok()?,
            payment: opt_pay(payment),
            selected_objects: selected_objects
                .iter()
                .copied()
                .map(obj)
                .collect::<Option<_>>()?,
        },
        GameCommand::CastUntargeted { spell, payment } => PlayerAction::CastUntargeted {
            source: obj(*spell)?,
            payment: opt_pay(payment),
        },
        GameCommand::Cast { spell, target } => PlayerAction::CastTargeted {
            source: obj(*spell)?,
            target: scope.target_handle(*target)?,
            payment: None,
        },
        GameCommand::CastPaid {
            spell,
            target,
            payment,
        } => PlayerAction::CastTargeted {
            source: obj(*spell)?,
            target: scope.target_handle(*target)?,
            payment: Some(project_plain_payment(payment)),
        },
        GameCommand::CastWithResources {
            spell,
            target,
            payment,
        } => {
            let mut wire_pay = payment
                .mana
                .as_ref()
                .map(project_plain_payment)
                .unwrap_or_else(legal_surface::empty_payment);
            wire_pay.restricted_mana = project_restricted_list(scope, &payment.restricted_mana)?;
            wire_pay.exile_cast_type = payment.exile_cast_type.map(projection::values::card_type);
            wire_pay.graveyard_permission = opt_map(payment.graveyard_permission, obj)?;
            wire_pay.alternative_cost_source = opt_map(payment.alternative_cost_source, obj)?;
            wire_pay.use_granted_flashback = payment.use_granted_flashback;
            let has_pay = payment.mana.is_some()
                || !wire_pay.restricted_mana.is_empty()
                || wire_pay.exile_cast_type.is_some()
                || wire_pay.graveyard_permission.is_some()
                || wire_pay.alternative_cost_source.is_some()
                || wire_pay.use_granted_flashback;
            let mut resources = Vec::new();
            for r in &payment.objects {
                resources.push(project_cast_resource(
                    scope,
                    &NativeCastResource::Resource(*r),
                )?);
            }
            for s in &payment.splice {
                resources.push(project_cast_resource(
                    scope,
                    &NativeCastResource::Splice {
                        card: s.card,
                        target: s.target,
                    },
                )?);
            }
            let has_intent = payment.chosen_creature_type.is_some()
                || !payment.static_optional_life.is_empty()
                || !payment.static_optional_mana.is_empty()
                || payment.assist_player.is_some()
                || payment.open_mana_window;
            let intent = if has_intent {
                let mut life_iter = payment.static_optional_life.iter().copied();
                let life_source = opt_map(life_iter.next(), obj)?;
                let extra_life_sources = life_iter.map(obj).collect::<Option<Vec<_>>>()?;
                let mut counter_iter = payment
                    .static_optional_mana
                    .iter()
                    .map(|(&id, n)| (id, legal_surface::rules_int_to_u32(n)));
                let (counter_source, counter_mana) = match counter_iter.next() {
                    Some((id, n)) => (Some(obj(id)?), Some(n)),
                    None => (None, None),
                };
                let extra_counter_payments = counter_iter
                    .map(|(id, n)| Some((obj(id)?, n)))
                    .collect::<Option<Vec<_>>>()?;
                Some(PlayerCastIntent {
                    creature_type: payment
                        .chosen_creature_type
                        .and_then(|ct| scope.source.execution().creature_vocabulary().label(ct))
                        .map(str::to_owned),
                    life_source,
                    extra_life_sources,
                    extra_counter_payments,
                    counter_source,
                    counter_mana,
                    assistant_seat_id: opt_map(payment.assist_player, |s| scope.app_seat(s))?,
                    open_mana_window: payment.open_mana_window,
                })
            } else {
                None
            };
            PlayerAction::CastWithResources {
                adventure: payment.adventure,
                face: project_casting_face(payment),
                hybrid_choices: payment
                    .hybrid_choices
                    .iter()
                    .copied()
                    .map(project_hybrid_side)
                    .collect(),
                fixed_targets: payment
                    .fixed_targets
                    .iter()
                    .map(|&t| scope.target_handle(t))
                    .collect::<Option<_>>()?,
                permanent_targets: payment
                    .permanent_targets
                    .iter()
                    .map(|&t| scope.target_handle(t))
                    .collect::<Option<_>>()?,
                slot_targets: payment
                    .slot_targets
                    .iter()
                    .map(|g| g.iter().map(|&t| scope.target_handle(t)).collect())
                    .collect::<Option<_>>()?,
                target_division: payment.target_division.clone(),
                chosen_x: opt_map(payment.chosen_x.as_ref(), rc)?,
                modes: project_cast_modes(scope, &payment.modes)?,
                use_alternative: payment.use_alternative,
                additional: payment
                    .additional
                    .iter()
                    .map(|(&i, n)| {
                        Some(PlayerAdditionalCost {
                            index: u16::try_from(i).ok()?,
                            times: rc(n)?,
                        })
                    })
                    .collect::<Option<_>>()?,
                gift_recipient_seat_id: opt_map(payment.gift_recipient, |s| scope.app_seat(s))?,
                intent,
                sticker_kicker: payment.sticker_kicker,
                source: obj(*spell)?,
                target: opt_map(*target, |t| scope.target_handle(t))?,
                payment: has_pay.then_some(wire_pay),
                resources,
            }
        }
        GameCommand::ActivateMana { source, ability } => PlayerAction::ActivateMana {
            source: obj(*source)?,
            ability: mana_ab(*source, *ability)?,
        },
        GameCommand::ActivateManaWithPayment {
            source,
            ability,
            payment,
        } => PlayerAction::ActivateManaWithPayment {
            source: obj(*source)?,
            ability: mana_ab(*source, *ability)?,
            payment: project_plain_payment(payment),
        },
        GameCommand::ActivateManaWithBundle {
            source,
            ability,
            bundle,
        } => PlayerAction::ActivateManaWithBundle {
            source: obj(*source)?,
            ability: mana_ab(*source, *ability)?,
            bundle: project_bundle(bundle)?,
        },
        GameCommand::ActivateHybridMana {
            source,
            ability,
            payment,
            bundle,
        } => PlayerAction::ActivateHybridMana {
            source: obj(*source)?,
            ability: mana_ab(*source, *ability)?,
            payment: project_plain_payment(payment),
            bundle: project_bundle(bundle)?,
        },
        GameCommand::ActivateManaWithCostObjects {
            source,
            ability,
            objects,
        } => PlayerAction::ActivateManaWithCostObjects {
            source: obj(*source)?,
            ability: mana_ab(*source, *ability)?,
            objects: objects.iter().copied().map(obj).collect::<Option<_>>()?,
            payment: None,
            bundle: None,
        },
        GameCommand::ActivateManaWithRestrictedPayment {
            source,
            ability,
            cost_objects,
            payment,
            restricted_mana,
            bundle,
        } => {
            let mut pay = project_plain_payment(payment);
            pay.restricted_mana = project_restricted_list(scope, restricted_mana)?;
            let wire_bundle = opt_map(bundle.as_ref(), project_bundle)?;
            if !cost_objects.is_empty() {
                PlayerAction::ActivateManaWithCostObjects {
                    source: obj(*source)?,
                    ability: mana_ab(*source, *ability)?,
                    objects: cost_objects
                        .iter()
                        .copied()
                        .map(obj)
                        .collect::<Option<_>>()?,
                    payment: Some(pay),
                    bundle: wire_bundle,
                }
            } else if let Some(b) = wire_bundle {
                PlayerAction::ActivateHybridMana {
                    source: obj(*source)?,
                    ability: mana_ab(*source, *ability)?,
                    payment: pay,
                    bundle: b,
                }
            } else {
                PlayerAction::ActivateManaWithPayment {
                    source: obj(*source)?,
                    ability: mana_ab(*source, *ability)?,
                    payment: pay,
                }
            }
        }
        GameCommand::ActivateManaForPlayer {
            source,
            ability,
            recipient,
        } => PlayerAction::ActivateManaForPlayer {
            source: obj(*source)?,
            ability: mana_ab(*source, *ability)?,
            recipient_seat_id: scope.app_seat(*recipient)?,
        },
        GameCommand::ActivateUntargetedAbility {
            source,
            ability,
            payment,
        } => PlayerAction::ActivateUntargetedAbility {
            source: obj(*source)?,
            ability: act_ab(*source, *ability, None)?,
            payment: opt_pay(payment),
        },
        GameCommand::ActivateAbility {
            source,
            ability,
            target,
            payment,
        } => PlayerAction::ActivateAbility {
            source: obj(*source)?,
            ability: act_ab(*source, *ability, None)?,
            target: scope.target_handle(*target)?,
            payment: opt_pay(payment),
        },
        GameCommand::ActivateGranted {
            source,
            effect,
            target,
            payment,
        } => {
            let sh = obj(*source)?;
            let ah = scope.handle_of_granted_ability(*source, *effect)?;
            match target {
                Some(target) => PlayerAction::ActivateAbility {
                    source: sh,
                    ability: ah,
                    target: scope.target_handle(*target)?,
                    payment: opt_pay(payment),
                },
                None => PlayerAction::ActivateUntargetedAbility {
                    source: sh,
                    ability: ah,
                    payment: opt_pay(payment),
                },
            }
        }
        GameCommand::ActivatePermanentTargets {
            source,
            ability,
            targets,
            payment,
        } => PlayerAction::ActivatePermanentTargets {
            source: obj(*source)?,
            ability: act_ab(*source, *ability, None)?,
            targets: targets
                .iter()
                .map(|&t| scope.target_handle(t))
                .collect::<Option<_>>()?,
            slot_targets: Vec::new(),
            payment: opt_pay(payment),
        },
        GameCommand::ActivateSlotTargets {
            source,
            ability,
            slot_targets,
            payment,
        } => PlayerAction::ActivatePermanentTargets {
            source: obj(*source)?,
            ability: act_ab(*source, *ability, None)?,
            targets: Vec::new(),
            slot_targets: slot_targets
                .iter()
                .map(|g| g.iter().map(|&t| scope.target_handle(t)).collect())
                .collect::<Option<_>>()?,
            payment: opt_pay(payment),
        },
        GameCommand::ActivateModalAbility {
            source,
            ability,
            modes,
            payment,
        } => PlayerAction::ActivateModalAbility {
            source: obj(*source)?,
            ability: act_ab(*source, *ability, None)?,
            modes: project_cast_modes(scope, modes)?,
            payment: opt_pay(payment),
        },
        GameCommand::ActivateLoyaltyX {
            source,
            ability,
            target,
            chosen_x,
            payment,
        } => PlayerAction::ActivateLoyaltyX {
            source: obj(*source)?,
            ability: act_ab(*source, *ability, None)?,
            target: scope.target_handle(*target)?,
            chosen_x: rc(chosen_x)?,
            payment: opt_pay(payment),
        },
        GameCommand::ActivateWithCreatures {
            source,
            ability,
            creatures,
        } => PlayerAction::ActivateWithCreatures {
            source: obj(*source)?,
            ability: act_ab(*source, *ability, None)?,
            creatures: creatures.iter().copied().map(obj).collect::<Option<_>>()?,
            use_counter: false,
        },
        GameCommand::ActivateWithCostObjects {
            source,
            ability,
            granting_effect,
            target,
            objects,
            payment,
        } => PlayerAction::ActivateWithCostObjects {
            source: obj(*source)?,
            ability: act_ab(*source, *ability, *granting_effect)?,
            target: opt_map(*target, |t| scope.target_handle(t))?,
            objects: objects.iter().copied().map(obj).collect::<Option<_>>()?,
            payment: opt_pay(payment),
        },
        GameCommand::ActivateEmblem {
            emblem,
            creature,
            payment,
        } => {
            let actor = scope.seat(scope.viewer_seat_id()).ok()?;
            let index = scope
                .source
                .execution()
                .emblems()
                .filter(|value| value.controller == actor)
                .position(|value| value.id == *emblem)?;
            PlayerAction::ActivateEmblem {
                emblem_index: u32::try_from(index).ok()?,
                creature: obj(*creature)?,
                payment: opt_pay(payment),
            }
        }
        GameCommand::Cycle {
            source,
            ability,
            payment,
        } => PlayerAction::Cycle {
            source: obj(*source)?,
            ability: act_ab(*source, *ability, None)?,
            chosen_x: None,
            payment: opt_pay(payment),
        },
        GameCommand::CycleWithX {
            source,
            ability,
            chosen_x,
            payment,
        } => PlayerAction::Cycle {
            source: obj(*source)?,
            ability: act_ab(*source, *ability, None)?,
            chosen_x: Some(rc(chosen_x)?),
            payment: opt_pay(payment),
        },
        GameCommand::Ninjutsu {
            source,
            ability,
            attacker,
            payment,
        } => PlayerAction::Ninjutsu {
            source: obj(*source)?,
            ability: act_ab(*source, *ability, None)?,
            attacker: obj(*attacker)?,
            payment: opt_pay(payment),
        },
        GameCommand::Transmute {
            source,
            ability,
            payment,
        } => PlayerAction::Transmute {
            source: obj(*source)?,
            ability: act_ab(*source, *ability, None)?,
            payment: opt_pay(payment),
        },
        GameCommand::ActivateWithRestrictedMana {
            source,
            ability,
            granting_effect,
            origin,
            chosen_x,
            payment,
            restricted_mana,
        } => {
            let mut pay = payment.as_ref().map(project_plain_payment);
            if !restricted_mana.is_empty() {
                let p = pay.get_or_insert_with(legal_surface::empty_payment);
                p.restricted_mana = project_restricted_list(scope, restricted_mana)?;
            }
            let sh = obj(*source)?;
            let ah = act_ab(*source, *ability, *granting_effect)?;
            match origin {
                ActivationOrigin::Untargeted => match chosen_x {
                    Some(x) => PlayerAction::ActivateUntargetedX {
                        source: sh,
                        ability: ah,
                        chosen_x: rc(x)?,
                        payment: pay,
                    },
                    None => PlayerAction::ActivateUntargetedAbility {
                        source: sh,
                        ability: ah,
                        payment: pay,
                    },
                },
                ActivationOrigin::Targeted(t) => match chosen_x {
                    Some(x) => PlayerAction::ActivateLoyaltyX {
                        source: sh,
                        ability: ah,
                        target: scope.target_handle(*t)?,
                        chosen_x: rc(x)?,
                        payment: pay,
                    },
                    None => PlayerAction::ActivateAbility {
                        source: sh,
                        ability: ah,
                        target: scope.target_handle(*t)?,
                        payment: pay,
                    },
                },
                ActivationOrigin::PermanentTargets(ts) => PlayerAction::ActivatePermanentTargets {
                    source: sh,
                    ability: ah,
                    targets: ts
                        .iter()
                        .map(|&t| scope.target_handle(t))
                        .collect::<Option<_>>()?,
                    slot_targets: Vec::new(),
                    payment: pay,
                },
                ActivationOrigin::SlotTargets { slot_targets, .. } => {
                    PlayerAction::ActivatePermanentTargets {
                        source: sh,
                        ability: ah,
                        targets: Vec::new(),
                        slot_targets: slot_targets
                            .iter()
                            .map(|g| g.iter().map(|&t| scope.target_handle(t)).collect())
                            .collect::<Option<_>>()?,
                        payment: pay,
                    }
                }
                ActivationOrigin::Contributors(cs) => PlayerAction::ActivateWithCreatures {
                    source: sh,
                    ability: ah,
                    creatures: cs.iter().copied().map(obj).collect::<Option<_>>()?,
                    use_counter: false,
                },
                ActivationOrigin::PowerCounter(c) => PlayerAction::ActivateWithCreatures {
                    source: sh,
                    ability: ah,
                    creatures: vec![obj(*c)?],
                    use_counter: true,
                },
                ActivationOrigin::SelectedCost { target, objects } => {
                    PlayerAction::ActivateWithCostObjects {
                        source: sh,
                        ability: ah,
                        target: opt_map(*target, |t| scope.target_handle(t))?,
                        objects: objects.iter().copied().map(obj).collect::<Option<_>>()?,
                        payment: pay,
                    }
                }
                ActivationOrigin::Modal(ms) => PlayerAction::ActivateModalAbility {
                    source: sh,
                    ability: ah,
                    modes: project_cast_modes(scope, ms)?,
                    payment: pay,
                },
                ActivationOrigin::Cycling => PlayerAction::Cycle {
                    source: sh,
                    ability: ah,
                    chosen_x: opt_map(chosen_x.as_ref(), rc)?,
                    payment: pay,
                },
                ActivationOrigin::Ninjutsu(a) => PlayerAction::Ninjutsu {
                    source: sh,
                    ability: ah,
                    attacker: obj(*a)?,
                    payment: pay,
                },
                ActivationOrigin::Transmute => PlayerAction::Transmute {
                    source: sh,
                    ability: ah,
                    payment: pay,
                },
                _ => return None,
            }
        }
        _ => return None,
    })
}

pub(super) fn project_zone_kind(
    zone: spellwake_engine::object_identity::ObjectZone,
) -> crate::player_wire::PlayerZoneKind {
    use crate::player_wire::PlayerZoneKind;
    use spellwake_engine::object_identity::ObjectZone;
    match zone {
        ObjectZone::Library(_) => PlayerZoneKind::Library,
        ObjectZone::Hand(_) => PlayerZoneKind::Hand,
        ObjectZone::Battlefield => PlayerZoneKind::Battlefield,
        ObjectZone::Graveyard(_) => PlayerZoneKind::Graveyard,
        ObjectZone::Stack => PlayerZoneKind::Stack,
        ObjectZone::Exile => PlayerZoneKind::Exile,
        ObjectZone::Command => PlayerZoneKind::Command,
        ObjectZone::OutsideTheGame(_)
        | ObjectZone::Ante
        | ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => PlayerZoneKind::OutsideTheGame,
    }
}

pub(super) fn project_objs(
    s: &NativeScope<'_>,
    ids: Vec<ObjectId>,
) -> Option<Vec<crate::player_wire::PlayerHandle>> {
    ids.into_iter().map(|id| s.handle_of_object(id)).collect()
}

pub(super) fn project_targets(
    s: &NativeScope<'_>,
    ts: Vec<TargetRef>,
) -> Option<Vec<PlayerTarget>> {
    ts.into_iter().map(|t| s.target_handle(t)).collect()
}

pub(super) fn project_taps(
    s: &NativeScope<'_>,
    taps: &[spellwake_engine::decision_session::PlannedTap],
) -> Option<Vec<crate::player_wire::PlayerManaTap>> {
    taps.iter()
        .map(|t| {
            Some(crate::player_wire::PlayerManaTap {
                source: s.handle_of_object(t.source)?,
                ability: s.handle_of(NativeReference::ManaAbility {
                    source: t.source,
                    ability: t.ability,
                })?,
                chosen_color: t.chosen_color.map(wire_mana_color),
            })
        })
        .collect()
}

pub(super) fn project_target_plans(
    s: &NativeScope<'_>,
    plans: &[Vec<Vec<TargetRef>>],
) -> Option<Vec<Vec<Vec<PlayerTarget>>>> {
    plans
        .iter()
        .map(|p| {
            p.iter()
                .map(|g| g.iter().map(|&t| s.target_handle(t)).collect())
                .collect()
        })
        .collect()
}

pub(super) fn project_slots(
    s: &NativeScope<'_>,
    slots: Vec<spellwake_engine::decision_session::CastSlotOffer>,
) -> Option<Vec<crate::player_wire::PlayerCastSlotOffer>> {
    slots
        .into_iter()
        .map(|slot| {
            Some(crate::player_wire::PlayerCastSlotOffer {
                require_each_of: slot
                    .require_each_of
                    .into_iter()
                    .map(|v| project_targets(s, v))
                    .collect::<Option<_>>()?,
                minimum: slot.minimum,
                maximum: slot.maximum,
                group: slot.group,
                tuples: slot
                    .tuples
                    .into_iter()
                    .map(|v| project_targets(s, v))
                    .collect::<Option<_>>()?,
                second_target_masks: slot.second_target_masks,
                third_target_masks: slot.third_target_masks,
                distinct_slots: slot.distinct_slots,
                division: opt_map(slot.division, |d| {
                    Some(crate::player_wire::PlayerCastDivision {
                        total: d.total,
                        maximum: d.maximum,
                        require_one_of: project_targets(s, d.require_one_of)?,
                    })
                })?,
                ask: slot.ask,
                targets: project_targets(s, slot.targets)?,
            })
        })
        .collect()
}

pub(super) fn project_cost_option(
    s: &NativeScope<'_>,
    o: spellwake_engine::decision_session::CastCostOption,
) -> Option<crate::player_wire::PlayerCastCostOption> {
    Some(crate::player_wire::PlayerCastCostOption {
        mode_slots: o.mode_slots,
        target_query: o.target_query,
        target_plans: project_target_plans(s, &o.target_plans)?,
        intent: opt_map(o.intent.as_ref(), |i| project_cast_intent(s, i))?,
        x: o.x,
        additional: o
            .additional
            .into_iter()
            .map(|c| {
                Some(crate::player_wire::PlayerAdditionalCost {
                    index: c.index,
                    times: crate::player_wire::RulesCount::try_from(c.times.to_string()).ok()?,
                })
            })
            .collect::<Option<_>>()?,
        gift_recipient_seat_id: opt_map(o.gift_recipient, |seat| s.app_seat(seat))?,
        face: o.face.map(project_cast_face),
        adventure: o.adventure,
        use_alternative: o.use_alternative,
        hybrid_choices: o
            .hybrid_choices
            .into_iter()
            .map(project_hybrid_side)
            .collect(),
        candidates: project_objs(s, o.candidates)?,
        id: o.id,
        label: o.label,
        cost: o.cost,
        taps: project_taps(s, &o.taps)?,
        pay_sources: project_objs(s, o.pay_sources)?,
        payment: opt_map(o.payment.as_ref(), |p| project_native_payment(s, p))?,
        resources: o
            .resources
            .iter()
            .map(|r| project_cast_resource(s, r))
            .collect::<Option<_>>()?,
        targets: opt_map(o.targets, |ts| project_targets(s, ts))?,
        slots: opt_map(o.slots, |ss| project_slots(s, ss))?,
        use_slot_targets: o.use_slot_targets,
    })
}

pub(super) fn project_x_offer(
    s: &NativeScope<'_>,
    x: spellwake_engine::decision_session::CastXOffer,
) -> Option<crate::player_wire::PlayerCastXOffer> {
    Some(crate::player_wire::PlayerCastXOffer {
        slots: opt_map(x.slots, |ss| project_slots(s, ss))?,
        target_query: x.target_query,
        target_plans: project_target_plans(s, &x.target_plans)?,
        use_slot_targets: x.use_slot_targets,
        hybrid_choices: x
            .hybrid_choices
            .into_iter()
            .map(project_hybrid_side)
            .collect(),
        x: x.x,
        cost: x.cost,
        taps: project_taps(s, &x.taps)?,
        pay_sources: project_objs(s, x.pay_sources)?,
        payment: opt_map(x.payment.as_ref(), |p| project_native_payment(s, p))?,
        targets: opt_map(x.targets, |ts| project_targets(s, ts))?,
    })
}

pub(super) fn project_kicker_offer(
    s: &NativeScope<'_>,
    k: spellwake_engine::decision_session::CastKickerOffer,
) -> Option<crate::player_wire::PlayerCastKickerOffer> {
    Some(crate::player_wire::PlayerCastKickerOffer {
        hybrid_choices: k
            .hybrid_choices
            .into_iter()
            .map(project_hybrid_side)
            .collect(),
        index: k.index,
        second_index: k.second_index,
        times: k.times,
        label: k.label,
        cost: k.cost,
        taps: project_taps(s, &k.taps)?,
        pay_sources: project_objs(s, k.pay_sources)?,
        payment: opt_map(k.payment.as_ref(), |p| project_native_payment(s, p))?,
        targets: opt_map(k.targets, |ts| project_targets(s, ts))?,
    })
}

pub(super) fn project_mode_offer(
    s: &NativeScope<'_>,
    m: spellwake_engine::decision_session::CastModeOffer,
) -> Option<crate::player_wire::PlayerCastModeOffer> {
    Some(crate::player_wire::PlayerCastModeOffer {
        mode: m.mode,
        allow_repeat: m.allow_repeat,
        label: m.label,
        targets: opt_map(m.targets, |ts| project_targets(s, ts))?,
        ask: None,
        unavailable_reason: m.unavailable_reason,
    })
}

pub(super) fn project_object_step(
    s: &NativeScope<'_>,
    step: spellwake_engine::decision_session::ObjectCostStep,
) -> Option<crate::player_wire::PlayerObjectCostStep> {
    use crate::player_wire::PlayerObjectCostKind;
    use spellwake_engine::decision_session::ObjectCostKind;
    Some(crate::player_wire::PlayerObjectCostStep {
        kind: match step.kind {
            ObjectCostKind::Tap => PlayerObjectCostKind::Tap,
            ObjectCostKind::Untap => PlayerObjectCostKind::Untap,
            ObjectCostKind::Reveal => PlayerObjectCostKind::Reveal,
            ObjectCostKind::Sacrifice => PlayerObjectCostKind::Sacrifice,
            ObjectCostKind::Discard => PlayerObjectCostKind::Discard,
            ObjectCostKind::Return => PlayerObjectCostKind::Return,
            ObjectCostKind::Exile => PlayerObjectCostKind::Exile,
        },
        count: step.count,
        candidates: project_objs(s, step.candidates)?,
    })
}

pub(super) fn project_power_cost(
    s: &NativeScope<'_>,
    p: spellwake_engine::decision_session::PowerCostOffer,
) -> Option<crate::player_wire::PlayerPowerCost> {
    use crate::player_wire::{PlayerCounter, PlayerPowerContributor, PlayerPowerCost, RulesCount};
    Some(PlayerPowerCost {
        minimum: RulesCount::try_from(p.minimum_power.to_string()).ok()?,
        contributors: p
            .contributors
            .into_iter()
            .filter_map(|c| {
                Some(PlayerPowerContributor {
                    source: s.handle_of_object(c.source)?,
                    power: c.power,
                    alternative: c.alternative.and_then(|(k, n)| {
                        Some(PlayerCounter {
                            name: k.oracle_label().into_owned(),
                            count: RulesCount::try_from(n.to_string()).ok()?,
                        })
                    }),
                })
            })
            .collect(),
    })
}

pub(super) fn project_action_offer(
    s: &NativeScope<'_>,
    o: spellwake_engine::decision_session::ActionOffer,
) -> Option<crate::player_wire::PlayerActionOffer> {
    use crate::player_wire::{PlayerActionOffer, PlayerManaBundle, PlayerManaInput, RulesCount};
    Some(PlayerActionOffer {
        quote_mana_output: o.quote_mana_output,
        mana_inputs: o
            .mana_inputs
            .into_iter()
            .map(|m| {
                Some(PlayerManaInput {
                    color: wire_mana_color(m.color),
                    minimum: RulesCount::try_from(String::from(m.minimum)).ok()?,
                    maximum: RulesCount::try_from(String::from(m.maximum)).ok()?,
                    unrestricted: RulesCount::try_from(String::from(m.unrestricted)).ok()?,
                    restricted: project_restricted_list(s, &m.restricted)?,
                })
            })
            .collect::<Option<_>>()?,
        mana_bundle: opt_map(o.mana_bundle, |b| {
            Some(PlayerManaBundle {
                colors: b.colors.into_iter().map(wire_mana_color).collect(),
                minimum: RulesCount::try_from(String::from(b.minimum)).ok()?,
                maximum: RulesCount::try_from(String::from(b.maximum)).ok()?,
            })
        })?,
        action: command_to_action(s, &o.command)?,
        object_candidates: project_objs(s, o.object_candidates)?,
        object_cost_steps: o
            .object_cost_steps
            .into_iter()
            .map(|st| project_object_step(s, st))
            .collect::<Option<_>>()?,
        sacrifice_to_turn_up: o.sacrifice_to_turn_up,
        taps: project_taps(s, &o.taps)?,
    })
}

#[cfg(test)]
mod face_announcement_tests {
    use super::*;
    use crate::player_wire::PlayerAction;
    use spellwake_engine::{mana::CastingPayment, program::SplitHalf};

    #[test]
    fn player_face_choice_reaches_the_native_cast_announcement() {
        for (label, split, fused, disturb) in [
            (None, None, false, false),
            (
                Some(serde_json::json!("split-left")),
                Some(SplitHalf::Left),
                false,
                false,
            ),
            (
                Some(serde_json::json!("split-right")),
                Some(SplitHalf::Right),
                false,
                false,
            ),
            (
                Some(serde_json::json!({"split-extra": {"index": 0}})),
                Some(SplitHalf::Extra(0)),
                false,
                false,
            ),
            (
                Some(serde_json::json!({"split-extra": {"index": 2}})),
                Some(SplitHalf::Extra(2)),
                false,
                false,
            ),
            (Some(serde_json::json!("split-both")), None, true, false),
            (Some(serde_json::json!("disturb")), None, false, true),
        ] {
            let mut json = serde_json::json!({"kind":"cast-with-resources","source":"physical","target":null,"payment":null,"resources":[]});
            if let Some(label) = label {
                json["face"] = label;
            }
            let action: PlayerAction = serde_json::from_value(json).unwrap();
            let PlayerAction::CastWithResources { face, .. } = action else {
                panic!("expected a cast announcement")
            };
            let mut payment = CastingPayment::default();
            apply_cast_face(&mut payment, face);
            assert_eq!(
                (payment.split_half, payment.fused, payment.disturb),
                (split, fused, disturb)
            );
        }
        let invalid = serde_json::json!({
            "kind": "cast-with-resources",
            "source": "physical",
            "target": null,
            "payment": null,
            "resources": [],
            "face": {"split-extra": {"index": 0, "extra": 1}}
        });
        assert!(serde_json::from_value::<PlayerAction>(invalid).is_err());
    }
}
