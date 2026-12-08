//! The land subtype domain (CR 205.3i) and intrinsic mana mapping (CR 305.6).
//! Land subtypes and the Basic supertype are independent characteristics.
use crate::mana::ManaType;
use crate::object_identity::ObjectId;
use spellwake_contracts::names::EnglishCardName;

/// One canonical Oracle name in the source-qualified entry choice domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardNameIndex(pub usize);

/// Sorted names of nonland card faces from the same Oracle inventory as the program.
#[derive(Clone, PartialEq, Eq)]
pub struct NonlandCardNames(Vec<EnglishCardName>);

impl NonlandCardNames {
    pub fn new(names: std::collections::BTreeSet<EnglishCardName>) -> Self {
        Self(names.into_iter().collect())
    }

    pub fn options(&self) -> &[EnglishCardName] {
        &self.0
    }

    pub fn get(&self, index: CardNameIndex) -> Option<&EnglishCardName> {
        self.0.get(index.0)
    }
}

impl std::fmt::Debug for NonlandCardNames {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NonlandCardNames")
            .field("count", &self.0.len())
            .finish()
    }
}

/// Category of freeform text chosen as a permanent enters the battlefield (CR 614.1c).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryTextChoiceKind {
    Word,
    Artist,
    Watermark,
    KeywordOrAbilityWord,
    PrintedCounterKind,
}

/// A decision made by the controller before a permanent enters the battlefield.
/// `Reveal(None)` is an explicit choice to decline the optional reveal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryChoice {
    /// Starting chapter chosen for read ahead.
    Chapter(u8),
    /// Opponent who will control the permanent as it enters.
    Opponent(crate::priority::SeatId),
    /// Two distinct participants linked by the permanent’s ability.
    Players([crate::priority::SeatId; 2]),
    Color(ManaType),
    Reveal(Option<ObjectId>),
    CreatureType(spellwake_contracts::creature_types::CreatureTypeId),
    CardName(CardNameIndex),
    /// Optional life payment as this permanent enters (`true` = pay life to enter untapped).
    PayLife(bool),
    /// Index into a fixed closed option set for an entry choice (e.g. card type, basic land type, odd/even, Khans/Dragons).
    OptionIndex(u8),
    /// Freeform text chosen as this permanent enters (word, artist, watermark, keyword/ability word, counter kind).
    Text(String),
}

/// Ordered pairs of distinct basic land types for "choose two basic land types" entry choices
/// (CR 614.1c, e.g. Illusionary Terrain).
pub const BASIC_LAND_TYPE_PAIR_LABELS: [&str; 20] = [
    "Plains -> Island",
    "Plains -> Swamp",
    "Plains -> Mountain",
    "Plains -> Forest",
    "Island -> Plains",
    "Island -> Swamp",
    "Island -> Mountain",
    "Island -> Forest",
    "Swamp -> Plains",
    "Swamp -> Island",
    "Swamp -> Mountain",
    "Swamp -> Forest",
    "Mountain -> Plains",
    "Mountain -> Island",
    "Mountain -> Swamp",
    "Mountain -> Forest",
    "Forest -> Plains",
    "Forest -> Island",
    "Forest -> Swamp",
    "Forest -> Mountain",
];

/// Decode an option index from [`BASIC_LAND_TYPE_PAIR_LABELS`] into `(first, second)`.
#[must_use]
pub fn decode_basic_land_type_pair(index: u8) -> Option<(LandType, LandType)> {
    const BASICS: [LandType; 5] = [
        LandType::Plains,
        LandType::Island,
        LandType::Swamp,
        LandType::Mountain,
        LandType::Forest,
    ];
    let idx = usize::from(index);
    if idx >= BASIC_LAND_TYPE_PAIR_LABELS.len() {
        return None;
    }
    let first_i = idx / 4;
    let raw_second = idx % 4;
    let second_i = if raw_second >= first_i {
        raw_second + 1
    } else {
        raw_second
    };
    Some((BASICS[first_i], BASICS[second_i]))
}

/// Printed ability replacing the initial untapped status of the entering permanent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryTap {
    /// Choose how many lore counters this Saga enters with.
    ReadAhead {
        final_chapter: u8,
    },
    Always,
    /// Enter tapped after choosing any WUBRG color (e.g. Coldsteel Heart, Baldur's Gate Gates).
    AlwaysChooseColor,
    /// Enter tapped after choosing a color other than the excluded color.
    AlwaysChooseColorExcept(ManaType),
    /// Choose any WUBRG color as this permanent enters, without changing its tapped status.
    ChooseColor,
    /// Choose any WUBRG color other than the excluded color as this permanent enters, without changing its tapped status.
    ChooseColorExcept(ManaType),
    /// Choose a creature type as this permanent enters, without changing its tapped status.
    ChooseCreatureType,
    /// Choose any card name as this permanent enters, without changing its tapped status.
    ChooseCardName,
    /// Choose a name using the source-qualified nonland card catalogue.
    ChooseNonlandCardName,
    /// Choose a creature card name as this permanent enters or becomes attached.
    ChooseCreatureCardName,
    /// Choose an opponent as this permanent enters, without changing its tapped status.
    ChooseOpponent,
    /// Choose any player as this permanent enters, without changing its tapped status.
    ChoosePlayer,
    /// Choose two distinct players before this permanent enters.
    ChooseTwoPlayers,
    /// Choose a card type as this permanent enters.
    ChooseCardType,
    /// Choose a basic land type as this permanent enters.
    ChooseBasicLandType,
    /// Choose odd or even as this permanent enters.
    ChooseOddOrEven,
    /// Choose Khans or Dragons as this permanent enters.
    ChooseKhansOrDragons,
    /// Choose one of a fixed set of named entry options (CR 614.1c), indexed `0..labels.len()`.
    ChooseOptions(&'static [&'static str]),
    /// CR 702.98 Unleash: optionally enter with a +1/+1 counter.
    Unleash,
    /// CR 702.136 Riot: choose a +1/+1 counter or haste on entry.
    Riot,
    /// CR 702.104 Tribute N: an opponent chooses to put N +1/+1 counters on this permanent as it enters.
    Tribute(u8),
    /// CR 712.12: choose front or back face when playing a double-faced land.
    ChooseModalFace,
    /// Choose an opponent to protect an entering Siege (CR 310.12a).
    SiegeProtector,
    /// This permanent enters under a chosen opponent’s control.
    ChosenOpponentControls,
    UnlessTwoOtherLands,
    UnlessTwoOrFewerOtherLands,
    UnlessTwoBasicLands,
    UnlessLandType(BasicLandType, BasicLandType),
    /// The entering controller may reveal a matching land card from their hand.
    UnlessRevealHandLandType(BasicLandType, BasicLandType),
    /// The entering controller may reveal a card of `subtype` from their hand (or already control one when `or_control` is true).
    UnlessRevealHandSubtype {
        subtype: spellwake_contracts::creature_types::CreatureTypeId,
        or_control: bool,
    },
    UnlessTwoOpponents,
    UnlessOpponentLandsEight,
    UnlessPlayerLifeThirteenOrLess,
    /// Enters tapped unless its controller chooses to pay this much life (e.g. Shocklands).
    UnlessPayLife(u8),
    /// Choose `count` options from `Program::entry_choice_labels` as this permanent enters.
    ChooseProgramOptions {
        count: u8,
    },
    /// Choose a permanent matching `Program::entry_choice_filter` as this permanent enters
    /// (optionally attaching to the chosen permanent).
    ChoosePermanent {
        optional: bool,
        attach_to_chosen: bool,
    },
    /// Choose an exiled card linked to this permanent (e.g. a card used to craft it, CR 607.2a / 701.3a;
    /// e.g. Dinosaur Headdress).
    ChooseLinkedExileCard {
        creature_only: bool,
    },
    /// CR 614.1c: controller may choose to have this permanent enter tapped; if they do,
    /// `Program::entry_tap_riders` execute synchronously as it enters.
    MayEnterTapped,
    /// CR 614.1c: choose a freeform text value (word, artist, watermark, keyword/ability word,
    /// or printed counter kind) as this permanent enters.
    ChooseText(EntryTextChoiceKind),
}

/// Synchronous CR 614.1c rider executed when a controller chooses to have a permanent
/// enter tapped via [`EntryTap::MayEnterTapped`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryTapRider {
    /// Controller gains `amount` counters of `kind` (e.g. rad, energy, poison, experience).
    GainPlayerCounters {
        kind: crate::effects::CounterKind,
        amount: u16,
    },
    /// Controller gains `amount` life.
    GainLife(u16),
    /// Controller loses `amount` life.
    LoseLife(u16),
}

impl EntryTap {
    /// Closed option labels for option-indexed entry choices, if applicable.
    #[must_use]
    pub const fn option_labels(self) -> Option<&'static [&'static str]> {
        match self {
            Self::ChooseCardType => Some(&[
                "Artifact",
                "Battle",
                "Creature",
                "Enchantment",
                "Instant",
                "Land",
                "Planeswalker",
                "Sorcery",
            ]),
            Self::ChooseBasicLandType => Some(&["Plains", "Island", "Swamp", "Mountain", "Forest"]),
            Self::ChooseOddOrEven => Some(&["Odd", "Even"]),
            Self::ChooseKhansOrDragons => Some(&["Khans", "Dragons"]),
            Self::ChooseOptions(labels) => Some(labels),
            Self::Unleash => Some(&["No +1/+1 counter", "+1/+1 counter"]),
            Self::Riot => Some(&["+1/+1 counter", "Haste"]),
            Self::Tribute(_) => Some(&["Pay tribute", "Decline tribute"]),
            Self::ChooseModalFace => Some(&["Front face", "Back face"]),
            Self::MayEnterTapped => Some(&["Enter untapped", "Enter tapped"]),
            _ => None,
        }
    }
}

/// All land subtypes in the retained September 25, 2026 Comprehensive Rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LandType {
    Cave,
    Desert,
    Dimension,
    Forest,
    Gate,
    Island,
    Lair,
    Locus,
    Mine,
    Mountain,
    Plains,
    Planet,
    PowerPlant,
    Sphere,
    Swamp,
    Tower,
    Town,
    Urzas,
}
impl LandType {
    /// Exhaustive deterministic domain, independent of any card catalogue.
    pub const ALL: [Self; 18] = [
        Self::Cave,
        Self::Desert,
        Self::Dimension,
        Self::Forest,
        Self::Gate,
        Self::Island,
        Self::Lair,
        Self::Locus,
        Self::Mine,
        Self::Mountain,
        Self::Plains,
        Self::Planet,
        Self::PowerPlant,
        Self::Sphere,
        Self::Swamp,
        Self::Tower,
        Self::Town,
        Self::Urzas,
    ];

    /// Bitmask bit for this land subtype (17 variants fit within `u32`).
    #[must_use]
    pub const fn bit(self) -> u32 {
        1u32 << (self as u8)
    }

    /// Stable strict contract label. `Urzas` explicitly denotes CR's `Urza’s`;
    /// source catalogue spellings are not implicitly normalized by this API.
    pub const fn wire_label(self) -> &'static str {
        match self {
            Self::Cave => "Cave",
            Self::Desert => "Desert",
            Self::Dimension => "Dimension",
            Self::Forest => "Forest",
            Self::Gate => "Gate",
            Self::Island => "Island",
            Self::Lair => "Lair",
            Self::Locus => "Locus",
            Self::Mine => "Mine",
            Self::Mountain => "Mountain",
            Self::Plains => "Plains",
            Self::Planet => "Planet",
            Self::PowerPlant => "PowerPlant",
            Self::Sphere => "Sphere",
            Self::Swamp => "Swamp",
            Self::Tower => "Tower",
            Self::Town => "Town",
            Self::Urzas => "Urzas",
        }
    }

    /// Exact source label for provenance/display; not a contract parser alias.
    pub const fn rules_label(self) -> &'static str {
        match self {
            Self::PowerPlant => "Power-Plant",
            Self::Urzas => "Urza’s",
            other => other.wire_label(),
        }
    }

    /// Accept only the current contract spelling. Unknown labels return `None`.
    pub fn from_wire_label(label: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|value| value.wire_label() == label)
    }

    /// The five basic land types are a subset of land types (CR 305.6).
    pub const fn basic(self) -> Option<BasicLandType> {
        match self {
            Self::Plains => Some(BasicLandType::Plains),
            Self::Island => Some(BasicLandType::Island),
            Self::Swamp => Some(BasicLandType::Swamp),
            Self::Mountain => Some(BasicLandType::Mountain),
            Self::Forest => Some(BasicLandType::Forest),
            Self::Cave
            | Self::Desert
            | Self::Dimension
            | Self::Gate
            | Self::Lair
            | Self::Locus
            | Self::Mine
            | Self::Planet
            | Self::PowerPlant
            | Self::Sphere
            | Self::Tower
            | Self::Town
            | Self::Urzas => None,
        }
    }
}

/// Basic land types, each providing its own intrinsic tap ability (CR 305.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BasicLandType {
    Plains,
    Island,
    Swamp,
    Mountain,
    Forest,
}
impl BasicLandType {
    pub const ALL: [Self; 5] = [
        Self::Plains,
        Self::Island,
        Self::Swamp,
        Self::Mountain,
        Self::Forest,
    ];

    pub const fn land_type(self) -> LandType {
        match self {
            Self::Plains => LandType::Plains,
            Self::Island => LandType::Island,
            Self::Swamp => LandType::Swamp,
            Self::Mountain => LandType::Mountain,
            Self::Forest => LandType::Forest,
        }
    }

    /// One mana from this ability; never colorless or all the land's colors.
    pub const fn mana_type(self) -> ManaType {
        match self {
            Self::Plains => ManaType::White,
            Self::Island => ManaType::Blue,
            Self::Swamp => ManaType::Black,
            Self::Mountain => ManaType::Red,
            Self::Forest => ManaType::Green,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn complete_land_domain_has_strict_distinct_contract_and_source_spellings() {
        assert_eq!(LandType::ALL.into_iter().collect::<BTreeSet<_>>().len(), 17);
        for value in LandType::ALL {
            assert_eq!(LandType::from_wire_label(value.wire_label()), Some(value));
        }
        assert_eq!(LandType::Urzas.rules_label(), "Urza’s");
        assert_eq!(LandType::PowerPlant.rules_label(), "Power-Plant");
        for unknown in [
            "Urza’s",
            "Urza's",
            "Power-Plant",
            "plains",
            "Clue",
            "Dryad",
            "Saga",
            "",
        ] {
            assert_eq!(LandType::from_wire_label(unknown), None);
        }
    }

    #[test]
    fn exactly_five_land_types_map_to_the_five_mana_colors() {
        assert_eq!(
            LandType::ALL
                .into_iter()
                .filter_map(LandType::basic)
                .collect::<BTreeSet<_>>(),
            BasicLandType::ALL.into_iter().collect()
        );
        assert_eq!(
            BasicLandType::ALL.map(BasicLandType::mana_type),
            [
                ManaType::White,
                ManaType::Blue,
                ManaType::Black,
                ManaType::Red,
                ManaType::Green
            ]
        );
        for value in BasicLandType::ALL {
            assert_eq!(value.land_type().basic(), Some(value));
        }
    }
}
