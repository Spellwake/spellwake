#!/usr/bin/env bun
/**
 * Syncs the live Commander Brackets Rule Manifest from:
 * 1. Scryfall Tagger `oracle_tags` (`otag:mass-land-denial`, `otag:extra-turn`, `otag:tutor`)
 * 2. Scryfall `game_changer: true` count
 * 3. Commander Spellbook Open JSON (`https://json.commanderspellbook.com/variants.json`)
 *    for all 2-card infinite/instant-win combos with early/late bracket tags.
 *
 * Emits a canonical `sha256` manifest (and optional SQL insert for `app.commander_bracket_manifest`).
 */

import { createHash } from "node:crypto";
import { writeFile } from "node:fs/promises";

export const SCRYFALL_SEARCH_URL = "https://api.scryfall.com/cards/search";
export const COMMANDER_SPELLBOOK_VARIANTS_URL =
  "https://json.commanderspellbook.com/variants.json";

export interface SyncedTwoCardCombo {
  readonly cardA: string;
  readonly cardB: string;
  readonly earlyGame: boolean;
}

export interface CommanderBracketSyncManifest {
  readonly sourceDigest: string;
  readonly mldCardNames: readonly string[];
  readonly extraTurnCardNames: readonly string[];
  readonly nonlandTutorCardNames: readonly string[];
  readonly twoCardCombos: readonly SyncedTwoCardCombo[];
  readonly gameChangerCount: number;
  readonly syncedAt: string;
}

export function normalizeCardName(raw: string): string {
  return raw
    .trim()
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/\s+/g, " ")
    .toLowerCase();
}

/**
 * Parse Commander Spellbook `variants.json` (array or `{ variants: [...] }` envelope)
 * into deduplicated 2-card combos with early-game vs late-game classification.
 */
export function parseSpellbookTwoCardCombos(raw: unknown): SyncedTwoCardCombo[] {
  const variants: unknown[] = Array.isArray(raw)
    ? raw
    : raw && typeof raw === "object" && Array.isArray((raw as Record<string, unknown>).variants)
      ? ((raw as Record<string, unknown>).variants as unknown[])
      : [];

  const dedup = new Map<string, SyncedTwoCardCombo>();

  for (const item of variants) {
    if (!item || typeof item !== "object") continue;
    const rec = item as Record<string, unknown>;
    const uses = Array.isArray(rec.uses) ? rec.uses : [];
    // Only strict 2-card combos count toward Commander Bracket 2-card combo floors.
    if (uses.length !== 2) continue;

    // Skip combos explicitly marked illegal in Commander when legality metadata is present.
    const legalities = rec.legalities as Record<string, unknown> | undefined;
    if (legalities && legalities.commander === false) continue;

    const names: string[] = [];
    for (const u of uses) {
      if (!u || typeof u !== "object") continue;
      const cardObj = (u as Record<string, unknown>).card;
      const name =
        typeof cardObj === "string"
          ? cardObj
          : cardObj && typeof cardObj === "object" && typeof (cardObj as Record<string, unknown>).name === "string"
            ? String((cardObj as Record<string, unknown>).name)
            : null;
      if (name) names.push(normalizeCardName(name));
    }
    if (names.length !== 2 || names[0] === names[1]) continue;

    const [cardA, cardB] = names[0]! < names[1]! ? [names[0]!, names[1]!] : [names[1]!, names[0]!];
    const bracketTag = String(rec.bracketTag ?? rec.bracket_tag ?? "").toUpperCase();
    const manaNeeded =
      typeof rec.manaNeeded === "string" ? rec.manaNeeded.trim() : "";
    // Commander Spellbook marks early-game 2-card combos with `R` (Ruthless/Early) or `S` (Spicy/B4+).
    // Only apply manaNeeded length heuristic when manaNeeded is non-empty.
    const earlyGame =
      bracketTag === "R" ||
      bracketTag === "S" ||
      rec.easyPrerequisites === true ||
      (manaNeeded.length > 0 && manaNeeded.length <= 6);

    const key = `${cardA}::${cardB}`;
    const prev = dedup.get(key);
    if (!prev || (!prev.earlyGame && earlyGame)) {
      dedup.set(key, { cardA, cardB, earlyGame });
    }
  }

  return Array.from(dedup.values()).sort((a, b) =>
    a.cardA === b.cardA ? a.cardB.localeCompare(b.cardB) : a.cardA.localeCompare(b.cardA),
  );
}

/**
 * Build a validated, canonically digested Commander Bracket manifest.
 * Enforces fail-closed minimum sanity bounds so a broken upstream never wipes rules.
 */
export function buildCommanderBracketManifest(input: {
  readonly mldCardNames: readonly string[];
  readonly extraTurnCardNames: readonly string[];
  readonly nonlandTutorCardNames: readonly string[];
  readonly twoCardCombos: readonly SyncedTwoCardCombo[];
  readonly gameChangerCount: number;
  readonly syncedAt?: string;
}): CommanderBracketSyncManifest {
  const dedupSort = (items: readonly string[]) =>
    Array.from(new Set(items.map(normalizeCardName).filter((n) => n.length > 0))).sort();

  const mldCardNames = dedupSort(input.mldCardNames);
  const extraTurnCardNames = dedupSort(input.extraTurnCardNames);
  const nonlandTutorCardNames = dedupSort(input.nonlandTutorCardNames);

  if (mldCardNames.length < 15) {
    throw new Error(`Fail-closed: MLD count ${mldCardNames.length} below sanity floor 15.`);
  }
  if (extraTurnCardNames.length < 15) {
    throw new Error(
      `Fail-closed: Extra-turn count ${extraTurnCardNames.length} below sanity floor 15.`,
    );
  }
  if (nonlandTutorCardNames.length < 20) {
    throw new Error(
      `Fail-closed: Tutor count ${nonlandTutorCardNames.length} below sanity floor 20.`,
    );
  }
  if (input.twoCardCombos.length < 10) {
    throw new Error(
      `Fail-closed: 2-card combo count ${input.twoCardCombos.length} below sanity floor 10.`,
    );
  }

  const canonical = JSON.stringify({
    mldCardNames,
    extraTurnCardNames,
    nonlandTutorCardNames,
    twoCardCombos: input.twoCardCombos,
    gameChangerCount: input.gameChangerCount,
  });
  const sourceDigest = `sha256:${createHash("sha256").update(canonical, "utf8").digest("hex")}`;

  return {
    sourceDigest,
    mldCardNames,
    extraTurnCardNames,
    nonlandTutorCardNames,
    twoCardCombos: input.twoCardCombos,
    gameChangerCount: input.gameChangerCount,
    syncedAt: input.syncedAt ?? new Date().toISOString(),
  };
}

async function fetchScryfallQueryNames(query: string): Promise<string[]> {
  const names: string[] = [];
  let nextUrl: string | null = `${SCRYFALL_SEARCH_URL}?q=${encodeURIComponent(query)}&unique=cards`;
  let pages = 0;
  const MAX_PAGES = 20;
  while (nextUrl) {
    if (pages >= MAX_PAGES) {
      throw new Error(`Fail-closed: Scryfall query '${query}' exceeded ${MAX_PAGES} pages.`);
    }
    if (pages > 0) {
      await new Promise((resolve) => setTimeout(resolve, 75));
    }
    pages += 1;
    const resp = await fetch(nextUrl, {
      headers: {
        "User-Agent": "SpellwakeAutomation/1.0 (+https://spellwake.com)",
        Accept: "application/json",
      },
    });
    if (!resp.ok) {
      throw new Error(`Scryfall query '${query}' failed with HTTP ${resp.status}`);
    }
    const page = (await resp.json()) as {
      data?: Array<{ name?: string }>;
      has_more?: boolean;
      next_page?: string;
    };
    for (const card of page.data ?? []) {
      if (card.name) names.push(card.name);
    }
    nextUrl = page.has_more && page.next_page ? page.next_page : null;
  }
  return names;
}

export async function syncLiveCommanderBracketManifest(): Promise<CommanderBracketSyncManifest> {
  // Pace Scryfall requests sequentially to respect Scryfall's 50-100ms rate-limit policy.
  const mld = await fetchScryfallQueryNames("otag:mass-land-denial f:commander");
  await new Promise((resolve) => setTimeout(resolve, 75));
  const extraTurns = await fetchScryfallQueryNames("otag:extra-turn f:commander");
  await new Promise((resolve) => setTimeout(resolve, 75));
  const tutors = await fetchScryfallQueryNames("otag:tutor -t:land f:commander");
  await new Promise((resolve) => setTimeout(resolve, 75));
  const gameChangers = await fetchScryfallQueryNames("is:gamechanger");
  const spellbookResp = await fetch(COMMANDER_SPELLBOOK_VARIANTS_URL, {
    headers: {
      "User-Agent": "SpellwakeAutomation/1.0 (+https://spellwake.com)",
      Accept: "application/json",
    },
  });
  if (!spellbookResp.ok) {
    throw new Error(`Commander Spellbook fetch failed with HTTP ${spellbookResp.status}`);
  }
  const spellbookJson: unknown = await spellbookResp.json();
  const twoCardCombos = parseSpellbookTwoCardCombos(spellbookJson);
  return buildCommanderBracketManifest({
    mldCardNames: mld,
    extraTurnCardNames: extraTurns,
    nonlandTutorCardNames: tutors,
    twoCardCombos,
    gameChangerCount: gameChangers.length,
  });
}

if (import.meta.main) {
  const outIndex = process.argv.indexOf("--out");
  const outPath = outIndex >= 0 ? process.argv[outIndex + 1] : undefined;
  const manifest = await syncLiveCommanderBracketManifest();
  if (outPath) {
    await writeFile(outPath, `${JSON.stringify(manifest, null, 2)}\n`, "utf8");
  }
  console.log(
    `Synced Commander Brackets manifest: MLD=${manifest.mldCardNames.length}, ExtraTurns=${manifest.extraTurnCardNames.length}, Tutors=${manifest.nonlandTutorCardNames.length}, 2CardCombos=${manifest.twoCardCombos.length}, GameChangers=${manifest.gameChangerCount}`,
  );
  console.log(`REVISION=${manifest.sourceDigest}`);
}
