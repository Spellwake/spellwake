//! Exhaustive native/public value mappings, without Debug or numeric truncation.
use super::*;
pub(super) fn quantity(value: &RulesInteger) -> Result<RulesCount, NativeProjectionError> {
    RulesCount::try_from(String::from(value.clone()))
        .map_err(|_| NativeProjectionError::InvalidSnapshot)
}
pub(super) fn count(value: usize) -> Result<RulesCount, NativeProjectionError> {
    quantity(&RulesInteger::from_usize(value))
}
pub(super) fn mana(value: spellwake_engine::mana::ManaType) -> ManaColor {
    match value {
        spellwake_engine::mana::ManaType::White => ManaColor::White,
        spellwake_engine::mana::ManaType::Blue => ManaColor::Blue,
        spellwake_engine::mana::ManaType::Black => ManaColor::Black,
        spellwake_engine::mana::ManaType::Red => ManaColor::Red,
        spellwake_engine::mana::ManaType::Green => ManaColor::Green,
        spellwake_engine::mana::ManaType::Colourless => ManaColor::Colourless,
    }
}
pub(super) fn color(value: spellwake_engine::characteristics::Color) -> ManaColor {
    match value {
        spellwake_engine::characteristics::Color::White => ManaColor::White,
        spellwake_engine::characteristics::Color::Blue => ManaColor::Blue,
        spellwake_engine::characteristics::Color::Black => ManaColor::Black,
        spellwake_engine::characteristics::Color::Red => ManaColor::Red,
        spellwake_engine::characteristics::Color::Green => ManaColor::Green,
    }
}
pub(in crate::native_game) fn card_type(
    value: spellwake_engine::program::CardType,
) -> PlayerCardType {
    match value {
        spellwake_engine::program::CardType::Battle => PlayerCardType::Battle,
        spellwake_engine::program::CardType::Planeswalker => PlayerCardType::Planeswalker,
        spellwake_engine::program::CardType::Land => PlayerCardType::Land,
        spellwake_engine::program::CardType::Artifact => PlayerCardType::Artifact,
        spellwake_engine::program::CardType::Creature => PlayerCardType::Creature,
        spellwake_engine::program::CardType::Enchantment => PlayerCardType::Enchantment,
        spellwake_engine::program::CardType::Kindred => PlayerCardType::Kindred,
        spellwake_engine::program::CardType::Instant => PlayerCardType::Instant,
        spellwake_engine::program::CardType::Sorcery => PlayerCardType::Sorcery,
        spellwake_engine::program::CardType::Stickers => PlayerCardType::Stickers,
        spellwake_engine::program::CardType::Emblem => PlayerCardType::Emblem,
        spellwake_engine::program::CardType::Plane => PlayerCardType::Plane,
        spellwake_engine::program::CardType::Phenomenon => PlayerCardType::Phenomenon,
        spellwake_engine::program::CardType::Scheme => PlayerCardType::Scheme,
        spellwake_engine::program::CardType::Conspiracy => PlayerCardType::Conspiracy,
        spellwake_engine::program::CardType::Dungeon => PlayerCardType::Dungeon,
        spellwake_engine::program::CardType::HelperCard
        | spellwake_engine::program::CardType::Boss
        | spellwake_engine::program::CardType::Event => PlayerCardType::HelperCard,
    }
}
pub(super) fn supertype(value: spellwake_engine::program::Supertype) -> Option<PlayerSupertype> {
    match value {
        spellwake_engine::program::Supertype::Basic => Some(PlayerSupertype::Basic),
        spellwake_engine::program::Supertype::Legendary => Some(PlayerSupertype::Legendary),
        spellwake_engine::program::Supertype::Ongoing => Some(PlayerSupertype::Ongoing),
        spellwake_engine::program::Supertype::Snow => Some(PlayerSupertype::Snow),
        spellwake_engine::program::Supertype::World => Some(PlayerSupertype::World),
        spellwake_engine::program::Supertype::Elite => Some(PlayerSupertype::Legendary),
        spellwake_engine::program::Supertype::Host | spellwake_engine::program::Supertype::Poly => {
            None
        }
    }
}
pub(super) fn land_type(value: spellwake_engine::land::LandType) -> Option<PlayerLandType> {
    match value {
        spellwake_engine::land::LandType::Cave => Some(PlayerLandType::Cave),
        spellwake_engine::land::LandType::Desert => Some(PlayerLandType::Desert),
        spellwake_engine::land::LandType::Forest => Some(PlayerLandType::Forest),
        spellwake_engine::land::LandType::Gate => Some(PlayerLandType::Gate),
        spellwake_engine::land::LandType::Island => Some(PlayerLandType::Island),
        spellwake_engine::land::LandType::Lair => Some(PlayerLandType::Lair),
        spellwake_engine::land::LandType::Locus => Some(PlayerLandType::Locus),
        spellwake_engine::land::LandType::Mine => Some(PlayerLandType::Mine),
        spellwake_engine::land::LandType::Mountain => Some(PlayerLandType::Mountain),
        spellwake_engine::land::LandType::Plains => Some(PlayerLandType::Plains),
        spellwake_engine::land::LandType::Planet => Some(PlayerLandType::Planet),
        spellwake_engine::land::LandType::PowerPlant => Some(PlayerLandType::PowerPlant),
        spellwake_engine::land::LandType::Sphere => Some(PlayerLandType::Sphere),
        spellwake_engine::land::LandType::Swamp => Some(PlayerLandType::Swamp),
        spellwake_engine::land::LandType::Tower => Some(PlayerLandType::Tower),
        spellwake_engine::land::LandType::Town => Some(PlayerLandType::Town),
        spellwake_engine::land::LandType::Urzas => Some(PlayerLandType::Urzas),
        spellwake_engine::land::LandType::Dimension => None,
    }
}
pub(super) fn keyword(
    value: spellwake_engine::characteristics::KeywordAbility,
) -> Option<PlayerKeyword> {
    use spellwake_engine::characteristics::KeywordAbility;
    Some(match value {
        KeywordAbility::Haste => PlayerKeyword::Haste,
        KeywordAbility::Bargain => PlayerKeyword::Bargain,
        KeywordAbility::Partner => PlayerKeyword::Partner,
        KeywordAbility::ChooseABackground => PlayerKeyword::ChooseABackground,
        KeywordAbility::DoctorsCompanion => PlayerKeyword::DoctorsCompanion,
        KeywordAbility::BandsWithOther(
            spellwake_engine::combat::BandQuality::LegendaryCreatures,
        ) => PlayerKeyword::BandsWithOtherLegendaryCreatures,
        KeywordAbility::BandsWithOther(
            spellwake_engine::combat::BandQuality::CreaturesNamedWolvesOfTheHunt,
        ) => PlayerKeyword::BandsWithOtherCreaturesNamedWolvesOfTheHunt,
        KeywordAbility::Banding => PlayerKeyword::Banding,
        KeywordAbility::Vigilance => PlayerKeyword::Vigilance,
        KeywordAbility::Flying => PlayerKeyword::Flying,
        KeywordAbility::Reach => PlayerKeyword::Reach,
        KeywordAbility::Decayed => PlayerKeyword::Decayed,
        KeywordAbility::Daybound => PlayerKeyword::Daybound,
        KeywordAbility::Nightbound => PlayerKeyword::Nightbound,
        KeywordAbility::Phasing => PlayerKeyword::Phasing,
        KeywordAbility::Defender => PlayerKeyword::Defender,
        KeywordAbility::Menace => PlayerKeyword::Menace,
        KeywordAbility::Shadow => PlayerKeyword::Shadow,
        KeywordAbility::Horsemanship => PlayerKeyword::Horsemanship,
        KeywordAbility::Fear => PlayerKeyword::Fear,
        KeywordAbility::Intimidate => PlayerKeyword::Intimidate,
        KeywordAbility::Skulk => PlayerKeyword::Skulk,
        KeywordAbility::Plainswalk => PlayerKeyword::Plainswalk,
        KeywordAbility::Islandwalk => PlayerKeyword::Islandwalk,
        KeywordAbility::Swampwalk => PlayerKeyword::Swampwalk,
        KeywordAbility::Mountainwalk => PlayerKeyword::Mountainwalk,
        KeywordAbility::Forestwalk => PlayerKeyword::Forestwalk,
        KeywordAbility::Desertwalk => PlayerKeyword::Desertwalk,
        KeywordAbility::NonbasicLandwalk => PlayerKeyword::NonbasicLandwalk,
        KeywordAbility::LegendaryLandwalk => PlayerKeyword::LegendaryLandwalk,
        KeywordAbility::SnowLandwalk => PlayerKeyword::SnowLandwalk,
        KeywordAbility::SnowForestwalk => PlayerKeyword::SnowForestwalk,
        KeywordAbility::SnowSwampwalk => PlayerKeyword::SnowSwampwalk,
        KeywordAbility::ArtifactLandwalk => PlayerKeyword::ArtifactLandwalk,
        KeywordAbility::Trample | KeywordAbility::TrampleOverPlaneswalkers => {
            PlayerKeyword::Trample
        }
        KeywordAbility::Deathtouch => PlayerKeyword::Deathtouch,
        KeywordAbility::Convoke => PlayerKeyword::Convoke,
        KeywordAbility::Delve => PlayerKeyword::Delve,
        KeywordAbility::Improvise => PlayerKeyword::Improvise,
        KeywordAbility::ProtectionFromWhite => PlayerKeyword::ProtectionFromWhite,
        KeywordAbility::ProtectionFromBlue => PlayerKeyword::ProtectionFromBlue,
        KeywordAbility::ProtectionFromBlack => PlayerKeyword::ProtectionFromBlack,
        KeywordAbility::ProtectionFromRed => PlayerKeyword::ProtectionFromRed,
        KeywordAbility::DamageCannotBePrevented => PlayerKeyword::DamageCannotBePrevented,
        KeywordAbility::ProtectionFromSubtype(_) | KeywordAbility::ProtectionFrom(_) => {
            PlayerKeyword::ProtectionFromCreatureSubtype
        }
        KeywordAbility::ProtectionFromMulticolored => PlayerKeyword::ProtectionFromMulticolored,
        KeywordAbility::ProtectionFromGreen => PlayerKeyword::ProtectionFromGreen,
        KeywordAbility::Retrace => PlayerKeyword::Retrace,
        KeywordAbility::Rebound => PlayerKeyword::Rebound,
        KeywordAbility::JumpStart => PlayerKeyword::JumpStart,
        KeywordAbility::Wither => PlayerKeyword::Wither,
        KeywordAbility::Infect => PlayerKeyword::Infect,
        KeywordAbility::Lifelink => PlayerKeyword::Lifelink,
        KeywordAbility::Indestructible => PlayerKeyword::Indestructible,
        KeywordAbility::FirstStrike => PlayerKeyword::FirstStrike,
        KeywordAbility::DoubleStrike => PlayerKeyword::DoubleStrike,
        KeywordAbility::Shroud => PlayerKeyword::Shroud,
        KeywordAbility::Hexproof => PlayerKeyword::Hexproof,
        KeywordAbility::HexproofFrom(_) => PlayerKeyword::HexproofFrom,
        KeywordAbility::UmbraArmor => PlayerKeyword::UmbraArmor,
        KeywordAbility::Flash => PlayerKeyword::Flash,
        KeywordAbility::SplitSecond => PlayerKeyword::SplitSecond,
        KeywordAbility::Changeling => PlayerKeyword::Changeling,
        KeywordAbility::StartYourEngines => PlayerKeyword::StartYourEngines,
        KeywordAbility::Devoid => PlayerKeyword::Devoid,
        KeywordAbility::FlashbackEqualToManaCost => PlayerKeyword::Flashback,
        KeywordAbility::EscapeEqualToManaCost { .. } => PlayerKeyword::Escape,
        KeywordAbility::HarmonizeEqualToManaCost => PlayerKeyword::Flashback,
        KeywordAbility::ForetellReduced { .. } => PlayerKeyword::Foretell,
        KeywordAbility::Flanking => PlayerKeyword::Flanking,
        KeywordAbility::Dethrone => PlayerKeyword::Dethrone,
        KeywordAbility::Myriad => PlayerKeyword::Myriad,
        KeywordAbility::Undaunted => PlayerKeyword::Undaunted,
        KeywordAbility::Sunburst => PlayerKeyword::Sunburst,
        KeywordAbility::Bloodthirst(_) => PlayerKeyword::Bloodthirst,
        KeywordAbility::Modular(_) => PlayerKeyword::Modular,
        KeywordAbility::Rampage(_) => PlayerKeyword::Rampage,
        KeywordAbility::AnyProtection => PlayerKeyword::AnyProtection,
        KeywordAbility::AnyLandwalk => PlayerKeyword::AnyLandwalk,
        KeywordAbility::BeamMeUpEqualToManaCost => PlayerKeyword::Flashback,
        KeywordAbility::Daunt => PlayerKeyword::Menace,
        KeywordAbility::Hope => PlayerKeyword::Indestructible,
        KeywordAbility::Squirrellink | KeywordAbility::Knightlifelink => PlayerKeyword::Lifelink,
        KeywordAbility::LastStrike => PlayerKeyword::FirstStrike,
        _ => return None,
    })
}
pub(super) fn phase(value: spellwake_engine::turn::Phase) -> PlayerPhase {
    match value {
        spellwake_engine::turn::Phase::Beginning => PlayerPhase::Beginning,
        spellwake_engine::turn::Phase::PrecombatMain => PlayerPhase::PrecombatMain,
        spellwake_engine::turn::Phase::Combat => PlayerPhase::Combat,
        spellwake_engine::turn::Phase::PostcombatMain => PlayerPhase::PostcombatMain,
        spellwake_engine::turn::Phase::Ending => PlayerPhase::Ending,
    }
}
pub(super) fn step(value: spellwake_engine::turn::Step) -> PlayerStep {
    match value {
        spellwake_engine::turn::Step::Untap => PlayerStep::Untap,
        spellwake_engine::turn::Step::Upkeep => PlayerStep::Upkeep,
        spellwake_engine::turn::Step::Draw => PlayerStep::Draw,
        spellwake_engine::turn::Step::PrecombatMain => PlayerStep::PrecombatMain,
        spellwake_engine::turn::Step::BeginningCombat => PlayerStep::BeginningCombat,
        spellwake_engine::turn::Step::DeclareAttackers => PlayerStep::DeclareAttackers,
        spellwake_engine::turn::Step::DeclareBlockers => PlayerStep::DeclareBlockers,
        spellwake_engine::turn::Step::CombatDamage => PlayerStep::CombatDamage,
        spellwake_engine::turn::Step::EndCombat => PlayerStep::EndCombat,
        spellwake_engine::turn::Step::PostcombatMain => PlayerStep::PostcombatMain,
        spellwake_engine::turn::Step::End => PlayerStep::End,
        spellwake_engine::turn::Step::Cleanup => PlayerStep::Cleanup,
    }
}

pub(super) fn mana_label(value: ManaType) -> &'static str {
    match value {
        ManaType::White => "White",
        ManaType::Blue => "Blue",
        ManaType::Black => "Black",
        ManaType::Red => "Red",
        ManaType::Green => "Green",
        ManaType::Colourless => "Colorless",
    }
}
