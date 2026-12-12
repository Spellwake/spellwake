/**
 * Deterministic tabletop/construct bot naming for Spellwake AI participants.
 * 64 adjectives x 64 nouns = 4,096 distinct names seeded by participant ID so
 * a bot keeps the exact same identity from Lobby -> Draft -> Hub -> Match.
 */

export const BOT_ADJECTIVES = [
  "Amber",
  "Ashen",
  "Astral",
  "Basalt",
  "Brass",
  "Bronze",
  "Carved",
  "Celestial",
  "Chiseled",
  "Cinder",
  "Clockwork",
  "Cobalt",
  "Copper",
  "Crimson",
  "Crystal",
  "Dusk",
  "Ebon",
  "Ember",
  "Etched",
  "Filigree",
  "Forged",
  "Gilded",
  "Glacial",
  "Granite",
  "Hollow",
  "Iron",
  "Ivory",
  "Jade",
  "Lacquered",
  "Luminous",
  "Marble",
  "Molten",
  "Moonlit",
  "Mossy",
  "Obsidian",
  "Onyx",
  "Opal",
  "Ornate",
  "Pallid",
  "Pewter",
  "Prismatic",
  "Quartz",
  "Relic",
  "Runed",
  "Sable",
  "Sapphire",
  "Shattered",
  "Silver",
  "Slate",
  "Smoked",
  "Solar",
  "Spectral",
  "Steel",
  "Sunken",
  "Tarnished",
  "Tempered",
  "Umbral",
  "Velvet",
  "Verdant",
  "Vigilant",
  "Vitreous",
  "Weathered",
  "Woven",
  "Wrought",
] as const;

export const BOT_NOUNS = [
  "Aegis",
  "Alchemist",
  "Anvil",
  "Arbiter",
  "Archivist",
  "Artificer",
  "Astrolabe",
  "Automaton",
  "Bastion",
  "Beacon",
  "Behemoth",
  "Bulwark",
  "Cairn",
  "Censer",
  "Chalice",
  "Chronicle",
  "Cipher",
  "Citadel",
  "Colossus",
  "Compass",
  "Conduit",
  "Construct",
  "Curator",
  "Effigy",
  "Emissary",
  "Engine",
  "Familiar",
  "Foundry",
  "Gargoyle",
  "Golem",
  "Grimoire",
  "Guardian",
  "Herald",
  "Homunculus",
  "Idol",
  "Keeper",
  "Lantern",
  "Loom",
  "Mariner",
  "Monolith",
  "Myr",
  "Obelisk",
  "Oracle",
  "Orrery",
  "Paladin",
  "Pendulum",
  "Pillar",
  "Prism",
  "Reliquary",
  "Rook",
  "Scribe",
  "Seer",
  "Sentinel",
  "Servitor",
  "Sigil",
  "Simulacrum",
  "Sphinx",
  "Spire",
  "Steward",
  "Talisman",
  "Thopter",
  "Vanguard",
  "Warden",
  "Watcher",
] as const;

export type BotTier = "normal" | "advanced" | "strong" | null | undefined;

function fnv1a32(input: string): number {
  let hash = 0x811c9dc5;
  for (let i = 0; i < input.length; i++) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return hash >>> 0;
}

/** Returns true when an AI tier represents an Advanced Bot. */
export function isAdvancedBotTier(tier?: string | null): boolean {
  return tier === "advanced" || tier === "strong";
}

export function botTierLabel(tier?: string | null): "Basic Bot" | "Advanced Bot" {
  return isAdvancedBotTier(tier) ? "Advanced Bot" : "Basic Bot";
}

/** Deterministic two-word construct name (e.g. "Brass Automaton"). */
export function botBaseName(seed: string): string {
  const safeSeed = seed.trim() || "spellwake-bot";
  const h1 = fnv1a32(safeSeed);
  const h2 = fnv1a32(`${safeSeed}#noun`);
  const adj = BOT_ADJECTIVES[h1 % BOT_ADJECTIVES.length] ?? "Brass";
  const noun = BOT_NOUNS[h2 % BOT_NOUNS.length] ?? "Automaton";
  return `${adj} ${noun}`;
}

/**
 * Canonical bot display name (e.g. "Brass Automaton").
 * Bot tier is conveyed visually via the portrait and advanced-bot star icon
 * rather than parenthetical text.
 */
export function formatBotName(seed: string, _tier?: string | null): string {
  return botBaseName(seed);
}

/** Returns true when a server displayName is absent or a generic placeholder. */
export function isGenericBotName(name: string | null | undefined): boolean {
  if (!name) return true;
  const trimmed = name.trim().toLowerCase();
  return (
    trimmed.length === 0 ||
    trimmed === "bot" ||
    trimmed === "basic bot" ||
    trimmed === "advanced bot" ||
    trimmed === "ai"
  );
}
