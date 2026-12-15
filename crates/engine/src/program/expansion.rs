//! Canonical historical expansion card-name tables for CR 206.3 / expansion-scoped
//! rules ("with a name originally printed in the <Expansion> expansion").
//!
//! Each table lists the exact English card names whose earliest printing was in that
//! expansion (excluding reprints of earlier sets, such as `Mountain` in Arabian Nights).

use std::cmp::Ordering;

/// Classic Magic expansions referenced by Oracle text for original-printing name checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OriginalExpansion {
    /// *Arabian Nights* (`arn`, December 1993; 77 originally printed cards, excluding `Mountain`).
    ArabianNights,
    /// *Antiquities* (`atq`, March 1994; 85 originally printed cards).
    Antiquities,
    /// *Homelands* (`hml`, October 1995; 115 originally printed cards).
    Homelands,
}

impl OriginalExpansion {
    /// Parses a canonical expansion name as written in Oracle text.
    #[must_use]
    pub fn from_expansion_name(name: &str) -> Option<Self> {
        let trimmed = name.trim();
        if trimmed.eq_ignore_ascii_case("Arabian Nights") {
            Some(Self::ArabianNights)
        } else if trimmed.eq_ignore_ascii_case("Antiquities") {
            Some(Self::Antiquities)
        } else if trimmed.eq_ignore_ascii_case("Homelands") {
            Some(Self::Homelands)
        } else {
            None
        }
    }

    /// Canonical English expansion name.
    #[must_use]
    pub const fn canonical_name(self) -> &'static str {
        match self {
            Self::ArabianNights => "Arabian Nights",
            Self::Antiquities => "Antiquities",
            Self::Homelands => "Homelands",
        }
    }

    /// Sorted table of English card names originally printed in this expansion.
    #[must_use]
    pub const fn card_names(self) -> &'static [&'static str] {
        match self {
            Self::ArabianNights => ARABIAN_NIGHTS_NAMES,
            Self::Antiquities => ANTIQUITIES_NAMES,
            Self::Homelands => HOMELANDS_NAMES,
        }
    }

    /// Returns `true` if `name` is an English card name originally printed in this expansion
    /// (ASCII case-insensitive binary search, zero allocation).
    #[must_use]
    pub fn matches_card_name(self, name: &str) -> bool {
        self.card_names()
            .binary_search_by(|entry| cmp_ascii_case_insensitive(entry, name))
            .is_ok()
    }

    /// Returns `true` if any of `names` is an English card name originally printed in this
    /// expansion.
    #[must_use]
    pub fn matches_object_names(self, names: &spellwake_contracts::names::ObjectNames) -> bool {
        names.iter().any(|n| self.matches_card_name(n.as_str()))
    }
}

fn cmp_ascii_case_insensitive(a: &str, b: &str) -> Ordering {
    let mut ai = a.bytes().map(|c| c.to_ascii_lowercase());
    let mut bi = b.bytes().map(|c| c.to_ascii_lowercase());
    loop {
        match (ai.next(), bi.next()) {
            (Some(ac), Some(bc)) => match ac.cmp(&bc) {
                Ordering::Equal => continue,
                ord => return ord,
            },
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
        }
    }
}

const ARABIAN_NIGHTS_NAMES: &[&str] = &[
    "Abu Ja'far",
    "Aladdin",
    "Aladdin's Lamp",
    "Aladdin's Ring",
    "Ali Baba",
    "Ali from Cairo",
    "Army of Allah",
    "Bazaar of Baghdad",
    "Bird Maiden",
    "Bottle of Suleiman",
    "Brass Man",
    "Camel",
    "City in a Bottle",
    "City of Brass",
    "Cuombajj Witches",
    "Cyclone",
    "Dancing Scimitar",
    "Dandân",
    "Desert",
    "Desert Nomads",
    "Desert Twister",
    "Diamond Valley",
    "Drop of Honey",
    "Ebony Horse",
    "El-Hajjâj",
    "Elephant Graveyard",
    "Erg Raiders",
    "Erhnam Djinn",
    "Eye for an Eye",
    "Fishliver Oil",
    "Flying Carpet",
    "Flying Men",
    "Ghazbán Ogre",
    "Giant Tortoise",
    "Guardian Beast",
    "Hasran Ogress",
    "Hurr Jackal",
    "Ifh-Bíff Efreet",
    "Island Fish Jasconius",
    "Island of Wak-Wak",
    "Jandor's Ring",
    "Jandor's Saddlebags",
    "Jeweled Bird",
    "Jihad",
    "Junún Efreet",
    "Juzám Djinn",
    "Khabál Ghoul",
    "King Suleiman",
    "Kird Ape",
    "Library of Alexandria",
    "Magnetic Mountain",
    "Merchant Ship",
    "Metamorphosis",
    "Mijae Djinn",
    "Moorish Cavalry",
    "Nafs Asp",
    "Oasis",
    "Old Man of the Sea",
    "Oubliette",
    "Piety",
    "Pyramids",
    "Repentant Blacksmith",
    "Ring of Ma'rûf",
    "Rukh Egg",
    "Sandals of Abdallah",
    "Sandstorm",
    "Serendib Djinn",
    "Serendib Efreet",
    "Shahrazad",
    "Sindbad",
    "Singing Tree",
    "Sorceress Queen",
    "Stone-Throwing Devils",
    "Unstable Mutation",
    "War Elephant",
    "Wyluli Wolf",
    "Ydwen Efreet",
];

const ANTIQUITIES_NAMES: &[&str] = &[
    "Amulet of Kroog",
    "Argivian Archaeologist",
    "Argivian Blacksmith",
    "Argothian Pixies",
    "Argothian Treefolk",
    "Armageddon Clock",
    "Artifact Blast",
    "Artifact Possession",
    "Artifact Ward",
    "Ashnod's Altar",
    "Ashnod's Battle Gear",
    "Ashnod's Transmogrant",
    "Atog",
    "Battering Ram",
    "Bronze Tablet",
    "Candelabra of Tawnos",
    "Circle of Protection: Artifacts",
    "Citanul Druid",
    "Clay Statue",
    "Clockwork Avian",
    "Colossus of Sardia",
    "Coral Helm",
    "Crumble",
    "Cursed Rack",
    "Damping Field",
    "Detonate",
    "Drafna's Restoration",
    "Dragon Engine",
    "Dwarven Weaponsmith",
    "Energy Flux",
    "Feldon's Cane",
    "Gaea's Avenger",
    "Gate to Phyrexia",
    "Goblin Artisans",
    "Golgothian Sylex",
    "Grapeshot Catapult",
    "Haunting Wind",
    "Hurkyl's Recall",
    "Ivory Tower",
    "Jalum Tome",
    "Martyrs of Korlis",
    "Mightstone",
    "Millstone",
    "Mishra's Factory",
    "Mishra's War Machine",
    "Mishra's Workshop",
    "Obelisk of Undoing",
    "Onulet",
    "Orcish Mechanics",
    "Ornithopter",
    "Phyrexian Gremlins",
    "Power Artifact",
    "Powerleech",
    "Priest of Yawgmoth",
    "Primal Clay",
    "Rakalite",
    "Reconstruction",
    "Reverse Polarity",
    "Rocket Launcher",
    "Sage of Lat-Nam",
    "Shapeshifter",
    "Shatterstorm",
    "Staff of Zegon",
    "Strip Mine",
    "Su-Chi",
    "Tablet of Epityr",
    "Tawnos's Coffin",
    "Tawnos's Wand",
    "Tawnos's Weaponry",
    "Tetravus",
    "The Rack",
    "Titania's Song",
    "Transmute Artifact",
    "Triskelion",
    "Urza's Avenger",
    "Urza's Chalice",
    "Urza's Mine",
    "Urza's Miter",
    "Urza's Power Plant",
    "Urza's Tower",
    "Wall of Spears",
    "Weakstone",
    "Xenic Poltergeist",
    "Yawgmoth Demon",
    "Yotian Soldier",
];

const HOMELANDS_NAMES: &[&str] = &[
    "Abbey Gargoyles",
    "Abbey Matron",
    "Aether Storm",
    "Aliban's Tower",
    "Ambush",
    "Ambush Party",
    "An-Havva Constable",
    "An-Havva Inn",
    "An-Havva Township",
    "An-Zerrin Ruins",
    "Anaba Ancestor",
    "Anaba Bodyguard",
    "Anaba Shaman",
    "Anaba Spirit Crafter",
    "Apocalypse Chime",
    "Autumn Willow",
    "Aysen Abbey",
    "Aysen Bureaucrats",
    "Aysen Crusader",
    "Aysen Highway",
    "Baki's Curse",
    "Baron Sengir",
    "Beast Walkers",
    "Black Carriage",
    "Broken Visage",
    "Carapace",
    "Castle Sengir",
    "Cemetery Gate",
    "Chain Stasis",
    "Chandler",
    "Clockwork Gnomes",
    "Clockwork Steed",
    "Clockwork Swarm",
    "Coral Reef",
    "Dark Maze",
    "Daughter of Autumn",
    "Death Speakers",
    "Didgeridoo",
    "Drudge Spell",
    "Dry Spell",
    "Dwarven Pony",
    "Dwarven Sea Clan",
    "Dwarven Trader",
    "Ebony Rhino",
    "Eron the Relentless",
    "Evaporate",
    "Faerie Noble",
    "Feast of the Unicorn",
    "Feroz's Ban",
    "Folk of An-Havva",
    "Forget",
    "Funeral March",
    "Ghost Hounds",
    "Giant Albatross",
    "Giant Oyster",
    "Grandmother Sengir",
    "Greater Werewolf",
    "Hazduhr the Abbot",
    "Headstone",
    "Heart Wolf",
    "Hungry Mist",
    "Ihsan's Shade",
    "Irini Sengir",
    "Ironclaw Curse",
    "Jinx",
    "Joven",
    "Joven's Ferrets",
    "Joven's Tools",
    "Koskun Falls",
    "Koskun Keep",
    "Labyrinth Minotaur",
    "Leaping Lizard",
    "Leeches",
    "Mammoth Harness",
    "Marjhan",
    "Memory Lapse",
    "Merchant Scroll",
    "Mesa Falcon",
    "Mystic Decree",
    "Narwhal",
    "Orcish Mine",
    "Primal Order",
    "Prophecy",
    "Rashka the Slayer",
    "Reef Pirates",
    "Renewal",
    "Retribution",
    "Reveka, Wizard Savant",
    "Root Spider",
    "Roots",
    "Roterothopter",
    "Rysorian Badger",
    "Samite Alchemist",
    "Sea Sprite",
    "Sea Troll",
    "Sengir Autocrat",
    "Sengir Bats",
    "Serra Aviary",
    "Serra Bestiary",
    "Serra Inquisitors",
    "Serra Paladin",
    "Serrated Arrows",
    "Shrink",
    "Soraya the Falconer",
    "Spectral Bears",
    "Timmerian Fiends",
    "Torture",
    "Trade Caravan",
    "Truce",
    "Veldrane of Sengir",
    "Wall of Kelp",
    "Willow Faerie",
    "Willow Priestess",
    "Winter Sky",
    "Wizards' School",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_strictly_sorted_and_have_exact_counts() {
        assert_eq!(OriginalExpansion::ArabianNights.card_names().len(), 77);
        assert_eq!(OriginalExpansion::Antiquities.card_names().len(), 85);
        assert_eq!(OriginalExpansion::Homelands.card_names().len(), 115);

        for exp in [
            OriginalExpansion::ArabianNights,
            OriginalExpansion::Antiquities,
            OriginalExpansion::Homelands,
        ] {
            let names = exp.card_names();
            for pair in names.windows(2) {
                assert_eq!(
                    cmp_ascii_case_insensitive(pair[0], pair[1]),
                    Ordering::Less,
                    "{exp:?} table out of order: {:?} >= {:?}",
                    pair[0],
                    pair[1]
                );
            }
            for &name in names {
                assert!(exp.matches_card_name(name), "failed to match {name}");
                assert!(
                    exp.matches_card_name(&name.to_ascii_uppercase()),
                    "failed case-insensitive match for {name}"
                );
            }
        }
    }

    #[test]
    fn reprints_and_cross_expansion_names_are_distinguished() {
        // Mountain was originally printed in Alpha, not Arabian Nights.
        assert!(!OriginalExpansion::ArabianNights.matches_card_name("Mountain"));
        assert!(OriginalExpansion::ArabianNights.matches_card_name("City in a Bottle"));
        assert!(OriginalExpansion::ArabianNights.matches_card_name("Bazaar of Baghdad"));
        assert!(OriginalExpansion::ArabianNights.matches_card_name("Serendib Efreet"));

        assert!(OriginalExpansion::Antiquities.matches_card_name("Golgothian Sylex"));
        assert!(OriginalExpansion::Antiquities.matches_card_name("Mishra's Workshop"));
        assert!(OriginalExpansion::Antiquities.matches_card_name("Urza's Tower"));
        assert!(!OriginalExpansion::Antiquities.matches_card_name("City in a Bottle"));

        assert!(OriginalExpansion::Homelands.matches_card_name("Apocalypse Chime"));
        assert!(OriginalExpansion::Homelands.matches_card_name("Merchant Scroll"));
        assert!(OriginalExpansion::Homelands.matches_card_name("Sengir Autocrat"));
        assert!(!OriginalExpansion::Homelands.matches_card_name("Golgothian Sylex"));
    }
}
