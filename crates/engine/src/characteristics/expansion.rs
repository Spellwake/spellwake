//! Canonical original-expansion card name tables (CR 206.3c).
//!
//! Used by expansion-scoped filters and restrictions such as City in a Bottle
//! (Arabian Nights), Golgothian Sylex (Antiquities), and Apocalypse Chime (Homelands).

use spellwake_contracts::names::ObjectNames;

/// Classic Magic expansion referenced by CR 206.3c original-printing rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OriginalExpansion {
    /// Arabian Nights (77 unique card names; excludes basic Mountain, originally printed in Alpha).
    ArabianNights,
    /// Antiquities (85 unique card names).
    Antiquities,
    /// Homelands (115 unique card names).
    Homelands,
}

impl OriginalExpansion {
    /// Parse an English expansion name (case-insensitive) into an [`OriginalExpansion`].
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

    /// Whether `card_name` is a name originally printed in this expansion (CR 206.3c).
    #[must_use]
    pub fn contains_name(self, card_name: &str) -> bool {
        let table = match self {
            Self::ArabianNights => ARABIAN_NIGHTS_NAMES,
            Self::Antiquities => ANTIQUITIES_NAMES,
            Self::Homelands => HOMELANDS_NAMES,
        };
        table.binary_search(&card_name).is_ok()
    }

    /// Whether any of `names` was originally printed in this expansion (CR 206.3c).
    #[must_use]
    pub fn matches_object_names(self, names: &ObjectNames) -> bool {
        names.iter().any(|n| self.contains_name(n.as_str()))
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
    fn tables_are_sorted_and_exclude_alpha_mountain() {
        for table in [ARABIAN_NIGHTS_NAMES, ANTIQUITIES_NAMES, HOMELANDS_NAMES] {
            assert!(table.windows(2).all(|w| w[0] < w[1]));
        }
        assert!(!OriginalExpansion::ArabianNights.contains_name("Mountain"));
        assert!(OriginalExpansion::ArabianNights.contains_name("City in a Bottle"));
        assert!(OriginalExpansion::ArabianNights.contains_name("Library of Alexandria"));
        assert!(OriginalExpansion::Antiquities.contains_name("Golgothian Sylex"));
        assert!(OriginalExpansion::Antiquities.contains_name("Mishra's Workshop"));
        assert!(OriginalExpansion::Homelands.contains_name("Apocalypse Chime"));
        assert!(OriginalExpansion::Homelands.contains_name("Sengir Autocrat"));
        assert!(!OriginalExpansion::Homelands.contains_name("Lightning Bolt"));
    }
}
