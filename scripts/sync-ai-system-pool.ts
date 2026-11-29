#!/usr/bin/env bun
/**
 * 3-Source Hidden AI `system_pool` Deck Sync:
 * 1. MTGJSON v5 `DeckList.json` / `decks/<file>.json` (filtered to real playable WotC decks:
 *    Commander Precons [B2], Challenger Decks, Arena Starter Decks, Welcome Decks, Duel Decks,
 *    Event Decks, Theme Decks, Starter Decks) -> Starter / Onboarding / Bracket 2 pool.
 * 2. EDHREC Public JSON (`commanders/year.json` + `average-decks/<slug>/{core,upgraded,optimized,cedh}.json`)
 *    -> Commander Brackets 2, 3, 4, and 5 pool.
 * 3. MTGGoldfish metagame decks (with MTGTop8 automatic backup) -> Competitive 60-card pool
 *    (Standard, Pioneer, Modern, Legacy, Vintage, Pauper, Premodern).
 *
 * Fail-closed admission gate: every deck MUST have 100% Stage 2 engine compiled cards AND
 * 100% format-legal cards under the active legality revision before entering `system_pool`.
 */

export type AiDeckSourceProvider =
  | "mtgjson_precon"
  | "edhrec_bracket"
  | "mtggoldfish"
  | "mtgtop8";

export type AiDeckTier = "starter" | "competitive";

export interface SyncedDeckCardLine {
  readonly name: string;
  readonly quantity: number;
  readonly section: "mainboard" | "sideboard" | "commander";
}

export interface SyncedAiDeckCandidate {
  readonly sourceProvider: AiDeckSourceProvider;
  readonly sourceDeckRef: string;
  readonly name: string;
  readonly formatKey: string;
  readonly tier: AiDeckTier;
  readonly commanderBracket: number | null;
  readonly commanderName: string | null;
  readonly cards: readonly SyncedDeckCardLine[];
}

export interface AdmissionGateContext {
  readonly isStage2Compiled: (cardName: string) => boolean;
  readonly isFormatLegal: (formatKey: string, cardName: string) => boolean;
}

export type AdmissionGateOutcome =
  | { readonly admitted: true }
  | {
      readonly admitted: false;
      readonly reason: "empty" | "illegal_cards" | "unsupported_cards";
      readonly offendingCards: readonly string[];
    };

/** MTGJSON deck `type` allowlist (explicitly skips Secret Lairs, Bundle Land Packs, Redemptions). */
export const PLAYABLE_MTGJSON_DECK_TYPES = new Set([
  "Commander Deck",
  "Challenger Deck",
  "Pioneer Challenger Deck",
  "Arena Starter Deck",
  "Welcome Deck",
  "Duel Deck",
  "Event Deck",
  "Theme Deck",
  "Starter Deck",
  "Intro Pack",
  "Planeswalker Deck",
]);

export const EDHREC_BRACKET_SLUGS = [
  { slug: "core", bracket: 2, tier: "starter" as const },
  { slug: "upgraded", bracket: 3, tier: "competitive" as const },
  { slug: "optimized", bracket: 4, tier: "competitive" as const },
  { slug: "cedh", bracket: 5, tier: "competitive" as const },
] as const;

export function classifyMtgjsonDeck(deck: {
  readonly type?: string;
  readonly name: string;
}): { readonly formatKey: string; readonly tier: AiDeckTier; readonly commanderBracket: number | null } | null {
  const kind = (deck.type ?? "").trim();
  if (!PLAYABLE_MTGJSON_DECK_TYPES.has(kind)) return null;
  if (kind === "Commander Deck") {
    return { formatKey: "commander", tier: "starter", commanderBracket: 2 };
  }
  if (kind === "Pioneer Challenger Deck") {
    return { formatKey: "pioneer", tier: "starter", commanderBracket: null };
  }
  return { formatKey: "standard", tier: "starter", commanderBracket: null };
}

/**
 * Parse an EDHREC `average-decks/<commander>/<bracket>.json` payload into a 100-card decklist.
 */
export function parseEdhrecAverageDeck(
  commanderName: string,
  bracket: number,
  tier: AiDeckTier,
  sourceRef: string,
  payload: Record<string, unknown>,
): SyncedAiDeckCandidate | null {
  const cards: SyncedDeckCardLine[] = [
    { name: commanderName, quantity: 1, section: "commander" },
  ];
  const sections = [
    "creature",
    "instant",
    "sorcery",
    "artifact",
    "enchantment",
    "battle",
    "planeswalker",
    "land",
  ];
  const pushBucket = (bucket: unknown) => {
    if (!Array.isArray(bucket)) return;
    for (const entry of bucket) {
      if (!entry || typeof entry !== "object") continue;
      const rec = entry as Record<string, unknown>;
      const name = typeof rec.name === "string" ? rec.name.trim() : "";
      if (!name) continue;
      const qty =
        typeof rec.quantity === "number" && rec.quantity > 0
          ? Math.floor(rec.quantity)
          : 1;
      cards.push({ name, quantity: qty, section: "mainboard" });
    }
  };

  for (const sec of sections) {
    pushBucket(payload[sec]);
  }
  // Live EDHREC average-decks JSON also nests cardviews under `container.json_dict.cardlists` or `deck`.
  const container = payload.container as
    | { json_dict?: { cardlists?: Array<{ cardviews?: unknown[] }> } }
    | undefined;
  for (const list of container?.json_dict?.cardlists ?? []) {
    pushBucket(list.cardviews);
  }
  if (Array.isArray(payload.deck)) {
    for (const line of payload.deck) {
      if (typeof line !== "string") continue;
      const match = line.trim().match(/^(\d+)x?\s+(.+)$/);
      if (match) {
        cards.push({
          name: match[2]!.trim(),
          quantity: Number(match[1]),
          section: "mainboard",
        });
      }
    }
  }
  if (cards.length < 50) return null;
  return {
    sourceProvider: "edhrec_bracket",
    sourceDeckRef: sourceRef,
    name: `${commanderName} (Bracket ${bracket})`,
    formatKey: "commander",
    tier,
    commanderBracket: bracket,
    commanderName,
    cards,
  };
}

/**
 * Parse standard MTGGoldfish / MTGTop8 plaintext deck exports (`4 Lightning Bolt`, `Sideboard`).
 */
export function parsePlaintextCompetitiveDeck(
  sourceProvider: "mtggoldfish" | "mtgtop8",
  sourceDeckRef: string,
  name: string,
  formatKey: string,
  rawText: string,
): SyncedAiDeckCandidate | null {
  const cards: SyncedDeckCardLine[] = [];
  let section: "mainboard" | "sideboard" = "mainboard";
  let mainRunningCount = 0;
  for (const rawLine of rawText.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) {
      // Only treat a blank line as sideboard separator once a full 60-card mainboard is read.
      if (mainRunningCount >= 60) section = "sideboard";
      continue;
    }
    if (/^sideboard\b/i.test(line)) {
      section = "sideboard";
      continue;
    }
    const match = line.match(/^(\d+)x?\s+(.+)$/);
    if (!match) continue;
    const qty = Number(match[1]);
    const cardName = match[2]!.trim();
    if (qty > 0 && cardName.length > 0) {
      cards.push({ name: cardName, quantity: qty, section });
      if (section === "mainboard") mainRunningCount += qty;
    }
  }
  const mainCount = cards
    .filter((c) => c.section === "mainboard")
    .reduce((sum, c) => sum + c.quantity, 0);
  if (mainCount < 60) return null;
  return {
    sourceProvider,
    sourceDeckRef,
    name,
    formatKey,
    tier: "competitive",
    commanderBracket: null,
    commanderName: null,
    cards,
  };
}

/**
 * Strict fail-closed gate: every single card in the candidate deck must be both
 * 100% legal in the active format revision AND 100% Stage 2 engine compiled.
 */
export function gateAiDeckCandidate(
  candidate: SyncedAiDeckCandidate,
  ctx: AdmissionGateContext,
): AdmissionGateOutcome {
  if (candidate.cards.length === 0) {
    return { admitted: false, reason: "empty", offendingCards: [] };
  }
  const illegal: string[] = [];
  const unsupported: string[] = [];
  for (const card of candidate.cards) {
    if (!ctx.isFormatLegal(candidate.formatKey, card.name)) {
      illegal.push(card.name);
    } else if (!ctx.isStage2Compiled(card.name)) {
      unsupported.push(card.name);
    }
  }
  if (illegal.length > 0) {
    return {
      admitted: false,
      reason: "illegal_cards",
      offendingCards: Array.from(new Set(illegal)),
    };
  }
  if (unsupported.length > 0) {
    return {
      admitted: false,
      reason: "unsupported_cards",
      offendingCards: Array.from(new Set(unsupported)),
    };
  }
  return { admitted: true };
}
