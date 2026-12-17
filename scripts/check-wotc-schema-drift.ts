#!/usr/bin/env bun
/**
 * Daily WotC Schema Drift Detector (CI-only guardrail; never touches production DB).
 *
 * Compares live Scryfall `/catalog/*` + `/symbology` and MTGJSON v5 `EnumValues.json`
 * against Spellwake's checked-in repo vocabularies:
 * - Creature types still missing after the rules refresh trigger a drift alert.
 * - Engineering-required drift (new keyword abilities, unseen foil promoTypes,
 *   or unseen card layouts): opens a deduplicated `wotc-drift` GitHub Issue AND sends
 *   a single Resend email via `scripts/automation-alerts.ts`.
 */

import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { z } from "zod";
import {
  closeAlertsForPrefix,
  dispatchDeduplicatedAlert,
  type OperatorAlertPayload,
} from "./automation-alerts.ts";

export interface RepoVocabularySnapshot {
  readonly creatureTypes: ReadonlySet<string>;
  readonly keywords: ReadonlySet<string>;
  readonly manaSymbols: ReadonlySet<string>;
  readonly knownFoilPromoTypes: ReadonlySet<string>;
  readonly knownLayouts: ReadonlySet<string>;
}

export interface UpstreamWotcSnapshot {
  readonly creatureTypes: readonly string[];
  readonly keywordAbilities: readonly string[];
  readonly keywordActions: readonly string[];
  readonly manaSymbols: readonly string[];
  readonly foilPromoTypes: readonly string[];
  readonly layouts: readonly string[];
}

export interface WotcDriftReport {
  readonly newCreatureTypes: readonly string[];
  readonly ignoredNonConstructedCreatureTypes?: readonly string[];
  readonly unreleasedCreatureTypes?: readonly string[];
  readonly newManaSymbols: readonly string[];
  readonly newKeywords: readonly string[];
  readonly newFoilPromoTypes: readonly string[];
  readonly newLayouts: readonly string[];
  readonly requiresEngineeringAction: boolean;
  readonly requiresTrivialPr: boolean;
}

export interface CreatureTypeFilterResult {
  readonly actionable: readonly string[];
  readonly ignoredNonConstructed: readonly string[];
  readonly unreleased: readonly string[];
}

export const KNOWN_CARD_LAYOUTS = new Set([
  "normal",
  "split",
  "aftermath",
  "flip",
  "transform",
  "modal_dfc",
  "meld",
  "leveler",
  "class",
  "case",
  "saga",
  "adventure",
  "mutate",
  "prototype",
  "battle",
  "planar",
  "scheme",
  "vanguard",
  "token",
  "double_faced_token",
  "emblem",
  "augment",
  "host",
  "art_series",
  "reversible_card",
  "front_card",
  "prepare",
]);

/** Exact allowlist of MTGJSON v5.3.0 specialty foil promoTypes supported by our 11 shaders. */
export const KNOWN_FOIL_PROMO_TYPES = new Set([
  "boosterfun",
  "chocobotrackfoil",
  "confettifoil",
  "cosmicfoil",
  "dazzlefoil",
  "doublerainbow",
  "dragonscalefoil",
  "etched",
  "facetfoil",
  "firstplacefoil",
  "fracturefoil",
  "galaxyfoil",
  "gilded",
  "gleaminggoldfoil",
  "glossy",
  "halofoil",
  "headliner",
  "invisibleink",
  "manafoil",
  "neonink",
  "neoninkblue",
  "neoninkgreen",
  "neoninkmulticolor",
  "neoninkpink",
  "neoninkpurple",
  "neoninkrainbow",
  "neoninkred",
  "neoninkthreecolor",
  "neoninkyellow",
  "oilslick",
  "rainbowfoil",
  "raisedfoil",
  "ripplefoil",
  "serialized",
  "silverfoil",
  "silverscrollfoil",
  "singularityfoil",
  "stepandcompleat",
  "surgefoil",
  "textured",
  "vaultfoil",
]);

const FOIL_PROMO_CANDIDATE_RE =
  /(foil|ink|etched|holo|prismatic|shimmer|sparkle|chrome|gilded|neon|rainbow|oilslick|compleat|serialized|textured|glossy)/i;

function fingerprintHash(prefix: string, items: readonly string[]): string {
  const canonical = [...items].map((s) => s.toLowerCase()).sort().join(",");
  const hex = createHash("sha256").update(canonical, "utf8").digest("hex").slice(0, 24);
  return `${prefix}:${hex}`;
}

const CARD_TYPES = new Set([
  "artifact",
  "battle",
  "creature",
  "enchantment",
  "instant",
  "kindred",
  "land",
  "planeswalker",
  "sorcery",
  "tribal",
]);

const SUPERTYPES = new Set(["basic", "legendary", "snow", "world"]);

const BASIC_LAND_TYPES = new Set(["plains", "island", "swamp", "mountain", "forest"]);

/** Parameterized keyword prefixes whose base keyword already handles `<base> <param>` in `keywords.rs`. */
const PARAMETERIZED_KEYWORD_BASES: ReadonlyArray<readonly [string, string]> = [
  ["hexproof from", "hexproof"],
  ["partner with", "partner"],
  ["protection from", "protection"],
  ["affinity for", "affinity"],
  ["craft with", "craft"],
  ["splice onto", "splice"],
];

/**
 * Returns true if `rawKeyword` is covered either verbatim in `repoKeywords` or by one of
 * Spellwake's general parameterized keyword families (`*cycling`, `*walk`, `* offering`,
 * `Hexproof from`, `Partner with`, etc.).
 */
export function isKeywordSupported(
  rawKeyword: string,
  repoKeywords: ReadonlySet<string>,
  repoCreatures: ReadonlySet<string>,
): boolean {
  const norm = rawKeyword.trim().toLowerCase();
  if (!norm) return true;
  if (repoKeywords.has(norm)) return true;

  for (const [alias, base] of PARAMETERIZED_KEYWORD_BASES) {
    if ((norm === alias || norm.startsWith(`${alias} `)) && repoKeywords.has(base)) {
      return true;
    }
  }

  // General `*cycling` family (`Typecycling`, `<type|supertype|subtype|keyword>cycling`,
  // and multi-word `<type|supertype> <type>cycling` like `Basic landcycling` / `Artifact landcycling`).
  if (repoKeywords.has("cycling")) {
    if (norm === "typecycling") return true;
    if (norm.endsWith("cycling") && norm.length > "cycling".length) {
      const stem = norm.slice(0, -"cycling".length).trim();
      const parts = stem.split(/\s+/);
      const last = parts[parts.length - 1] ?? "";
      const modsOk = parts
        .slice(0, -1)
        .every((m) => CARD_TYPES.has(m) || SUPERTYPES.has(m));
      const targetOk =
        CARD_TYPES.has(last) ||
        SUPERTYPES.has(last) ||
        BASIC_LAND_TYPES.has(last) ||
        repoCreatures.has(last) ||
        repoKeywords.has(last);
      if (modsOk && targetOk) return true;
    }
  }

  // General `*walk` family (`Desertwalk`, `Nonbasic landwalk`, `Legendary landwalk`, etc.).
  if (repoKeywords.has("landwalk") && norm.endsWith("walk") && norm.length > "walk".length) {
    const stem = norm.slice(0, -"walk".length).trim();
    const parts = stem.split(/\s+/);
    const last = parts[parts.length - 1] ?? "";
    if (
      CARD_TYPES.has(last) ||
      BASIC_LAND_TYPES.has(last) ||
      repoCreatures.has(last) ||
      repoKeywords.has(last)
    ) {
      return true;
    }
  }

  // General `<type|subtype> offering` family (`Fox offering`, `Rat offering`, etc.).
  if (repoKeywords.has("offering") && norm.endsWith(" offering")) {
    const stem = norm.slice(0, -" offering".length).trim();
    if (CARD_TYPES.has(stem) || repoCreatures.has(stem)) {
      return true;
    }
  }

  return false;
}

export function diffWotcSnapshots(
  repo: RepoVocabularySnapshot,
  upstream: UpstreamWotcSnapshot,
): WotcDriftReport {
  const norm = (s: string) => s.trim().replaceAll("’", "'").toLowerCase();
  const repoCreatures = new Set(Array.from(repo.creatureTypes, norm));
  const repoKeywords = new Set(Array.from(repo.keywords, norm));
  const repoSymbols = new Set(Array.from(repo.manaSymbols, (s) => s.trim().toUpperCase()));
  const repoFoils = new Set(Array.from(repo.knownFoilPromoTypes, norm));
  const repoLayouts = new Set(Array.from(repo.knownLayouts, norm));

  const newCreatureTypes = Array.from(
    new Set(upstream.creatureTypes.filter((c) => c.trim() && !repoCreatures.has(norm(c)))),
  ).sort();

  const newManaSymbols = Array.from(
    new Set(
      upstream.manaSymbols.filter((s) => s.trim() && !repoSymbols.has(s.trim().toUpperCase())),
    ),
  ).sort();

  // Compare keyword abilities (keyword actions live across effect lowering and are audited separately).
  const newKeywords = Array.from(
    new Set(
      upstream.keywordAbilities.filter(
        (k) => k.trim() && !isKeywordSupported(k, repoKeywords, repoCreatures),
      ),
    ),
  ).sort();

  const newFoilPromoTypes = Array.from(
    new Set(
      upstream.foilPromoTypes.filter(
        (p) => p.trim() && !repoFoils.has(norm(p)) && FOIL_PROMO_CANDIDATE_RE.test(p),
      ),
    ),
  ).sort();

  const newLayouts = Array.from(
    new Set(upstream.layouts.filter((l) => l.trim() && !repoLayouts.has(norm(l)))),
  ).sort();

  return {
    newCreatureTypes,
    newManaSymbols,
    newKeywords,
    newFoilPromoTypes,
    newLayouts,
    requiresEngineeringAction:
      newCreatureTypes.length > 0 || newKeywords.length > 0 || newFoilPromoTypes.length > 0 || newLayouts.length > 0,
    requiresTrivialPr: newManaSymbols.length > 0,
  };
}

export function buildWotcDriftAlerts(report: WotcDriftReport): OperatorAlertPayload[] {
  const alerts: OperatorAlertPayload[] = [];

  if (report.newCreatureTypes.length > 0) {
    alerts.push({
      fingerprint: fingerprintHash("wotc-drift:creatures", report.newCreatureTypes),
      supersedesPrefix: "wotc-drift:creatures:",
      kind: "wotc_drift",
      severity: "warning",
      title: "Scryfall creature types absent from the effective rules",
      summary: "Check the next Wizards rules publication and the live creature type refresh.",
      bodyMarkdown: report.newCreatureTypes.map((name) => "- " + name).join("\n"),
    });
  }

  if (report.newKeywords.length > 0) {
    alerts.push({
      fingerprint: fingerprintHash("wotc-drift:keywords", report.newKeywords),
      supersedesPrefix: "wotc-drift:keywords:",
      kind: "wotc_drift",
      severity: "warning",
      title: `[WotC Drift] ${report.newKeywords.length} new keyword mechanic(s) spoiled: ${report.newKeywords.slice(0, 4).join(", ")}`,
      summary: `Scryfall / MTGJSON reported ${report.newKeywords.length} keyword(s) not yet in Spellwake's Rust oracle compiler.`,
      bodyMarkdown: [
        "## New MTG Keywords Detected",
        "",
        "These keywords were spotted in live Scryfall/MTGJSON vocabularies ahead of set release:",
        ...report.newKeywords.map((k) => `- \`${k}\``),
        "",
        "### Action Needed",
        "1. Add parser/keyword coverage in `crates/oracle_compiler/src/v2/keywords.rs` and `crates/card_programs/`.",
        "2. Existing cards continue compiling normally; cards using the new mechanic remain safely gated until supported.",
      ].join("\n"),
    });
  }

  if (report.newFoilPromoTypes.length > 0) {
    alerts.push({
      fingerprint: fingerprintHash("wotc-drift:foils", report.newFoilPromoTypes),
      supersedesPrefix: "wotc-drift:foils:",
      kind: "wotc_drift",
      severity: "info",
      title: `[WotC Drift] New specialty foil promoType(s): ${report.newFoilPromoTypes.slice(0, 4).join(", ")}`,
      summary: `MTGJSON EnumValues reported ${report.newFoilPromoTypes.length} unseen foil promo tag(s). Safe fallback to traditional foil is active.`,
      bodyMarkdown: [
        "## Unseen Foil Promo Treatments Detected",
        "",
        ...report.newFoilPromoTypes.map((p) => `- \`${p}\``),
        "",
        "### Action Needed",
        "Map each tag to an existing shader (or add a bespoke GLSL shader) in `packages/sealed-products/src/mtgjson-compiler.ts`.",
      ].join("\n"),
    });
  }

  if (report.newLayouts.length > 0) {
    alerts.push({
      fingerprint: fingerprintHash("wotc-drift:layouts", report.newLayouts),
      supersedesPrefix: "wotc-drift:layouts:",
      kind: "wotc_drift",
      severity: "warning",
      title: `[WotC Drift] New card layout(s) detected: ${report.newLayouts.join(", ")}`,
      summary: `MTGJSON EnumValues reported ${report.newLayouts.length} unseen card layout(s).`,
      bodyMarkdown: [
        "## Unseen Card Layouts Detected",
        "",
        ...report.newLayouts.map((l) => `- \`${l}\``),
        "",
        "### Action Needed",
        "Verify orientation/flipping in `apps/play/src/cosmetics/card-foils.ts` and `crates/content/src/lib.rs`.",
      ].join("\n"),
    });
  }

  return alerts;
}

/** Extract single-word, `!`-suffixed, and tokenized multi-word keywords (`&["cumulative", "upkeep"]`) from Rust source. */
export function extractRustKeywords(sourceText: string): Set<string> {
  const keywords = new Set<string>();
  // Tokenized multi-word arrays like `&["cumulative", "upkeep"]`
  for (const arrayMatch of sourceText.matchAll(/&\[((?:\s*"[^"]+"\s*,?)+)\]/g)) {
    const parts = Array.from(arrayMatch[1]!.matchAll(/"([^"]+)"/g), (m) => m[1]!.toLowerCase());
    if (parts.length >= 2) {
      keywords.add(parts.join(" "));
    }
  }
  // Single or quoted string literals (including `!`-suffixed keywords like `"for mirrodin!"`)
  for (const match of sourceText.matchAll(/"([a-z][a-z0-9 '!_-]{1,48})"/gi)) {
    keywords.add(match[1]!.toLowerCase());
  }
  return keywords;
}

async function loadRepoSnapshot(repoRoot: string): Promise<RepoVocabularySnapshot> {
  const vocabulary = process.env["SPELLWAKE_CREATURE_VOCABULARY_INPUT"] ??
    resolve(repoRoot, "tests/domains/rules-engine/benchmarks/reported-cards/creature-vocabulary-20261106.json");
  const creatureRaw = z.object({ members: z.array(z.string().min(1)).nonempty() })
    .parse(JSON.parse(await readFile(vocabulary, "utf8")));
  const creatureTypes = new Set(creatureRaw.members);

  const [keywordsRs, vocabRs, cardRs, preprocessRs] = await Promise.all([
    readFile(resolve(repoRoot, "crates/oracle_compiler/src/v2/keywords.rs"), "utf8"),
    readFile(resolve(repoRoot, "crates/oracle_compiler/src/vocab.rs"), "utf8"),
    readFile(resolve(repoRoot, "crates/oracle_compiler/src/v2/card.rs"), "utf8"),
    readFile(resolve(repoRoot, "crates/oracle_compiler/src/preprocess.rs"), "utf8"),
  ]);
  const keywords = new Set<string>([
    ...extractRustKeywords(keywordsRs),
    ...extractRustKeywords(vocabRs),
    ...extractRustKeywords(cardRs),
    ...extractRustKeywords(preprocessRs),
  ]);

  const manaTs = await readFile(resolve(repoRoot, "packages/card-renderer/src/mana-symbols.ts"), "utf8");
  const manaSymbols = new Set<string>();
  for (const match of manaTs.matchAll(/\{[^}\s]{1,12}\}/g)) {
    manaSymbols.add(match[0]!.toUpperCase());
  }

  return {
    creatureTypes,
    keywords,
    manaSymbols,
    knownFoilPromoTypes: KNOWN_FOIL_PROMO_TYPES,
    knownLayouts: KNOWN_CARD_LAYOUTS,
  };
}

async function fetchJson<T>(url: string): Promise<T> {
  const resp = await fetch(url, {
    headers: {
      "User-Agent": "SpellwakeDriftDetector/1.0 (+https://spellwake.com)",
      Accept: "application/json",
    },
  });
  if (!resp.ok) throw new Error(`GET ${url} failed with HTTP ${resp.status}`);
  return (await resp.json()) as T;
}

/**
 * Filter Scryfall `/catalog/creature-types` candidates that are absent from the effective
 * Wizards Comprehensive Rules (`205.3m`) down to genuinely actionable drift.
 *
 * Scryfall's catalog includes silver-bordered / Un-set subtypes, challenge-deck memorabilia,
 * promo/legacy tokens carrying retired types (e.g. `Naga`, `Rukh`), and unreleased future
 * spoilers whose Comprehensive Rules update is not yet effective. Only subtypes appearing on
 * at least one already-released, constructed-legal card represent actionable CR drift.
 */
export async function filterActionableCreatureTypes(
  candidates: readonly string[],
  fetchFn: typeof fetch = fetch,
  todayIso: string = new Date().toISOString().slice(0, 10),
): Promise<CreatureTypeFilterResult> {
  const actionable: string[] = [];
  const ignoredNonConstructed: string[] = [];
  const unreleased: string[] = [];

  for (const creatureType of candidates) {
    const query = `t:"${creatureType.replaceAll('"', '\\"')}" (f:vintage OR f:commander OR f:legacy OR f:modern OR f:pioneer OR f:standard OR f:pauper)`;
    const url = `https://api.scryfall.com/cards/search?order=released&dir=asc&q=${encodeURIComponent(query)}`;
    const resp = await fetchFn(url, {
      headers: {
        "User-Agent": "SpellwakeDriftDetector/1.0 (+https://spellwake.com)",
        Accept: "application/json",
      },
    });
    if (resp.status === 404) {
      const errBody = (await resp.json().catch(() => null)) as { code?: string } | null;
      if (errBody?.code === "not_found") {
        ignoredNonConstructed.push(creatureType);
        continue;
      }
      throw new Error(`GET ${url} returned unexpected 404 payload`);
    }
    if (!resp.ok) {
      throw new Error(`GET ${url} failed with HTTP ${resp.status}`);
    }
    const payload = (await resp.json()) as {
      data?: Array<{ released_at?: string }>;
    };
    const cards = payload.data ?? [];
    if (cards.length === 0) {
      ignoredNonConstructed.push(creatureType);
      continue;
    }
    const hasReleasedCard = cards.some(
      (c) => typeof c.released_at === "string" && c.released_at.length >= 10 && c.released_at.slice(0, 10) <= todayIso,
    );
    if (hasReleasedCard) {
      actionable.push(creatureType);
    } else {
      unreleased.push(creatureType);
    }
  }

  return {
    actionable: actionable.sort(),
    ignoredNonConstructed: ignoredNonConstructed.sort(),
    unreleased: unreleased.sort(),
  };
}

if (import.meta.main) {
  const dispatchAlerts = process.argv.includes("--dispatch-alerts");
  const repoRoot = resolve(import.meta.dir, "..");
  const [repo, creatureCat, kwAbilities, kwActions, symbology, enums] = await Promise.all([
    loadRepoSnapshot(repoRoot),
    fetchJson<{ data: string[] }>("https://api.scryfall.com/catalog/creature-types"),
    fetchJson<{ data: string[] }>("https://api.scryfall.com/catalog/keyword-abilities"),
    fetchJson<{ data: string[] }>("https://api.scryfall.com/catalog/keyword-actions"),
    fetchJson<{ data: Array<{ symbol: string }> }>("https://api.scryfall.com/symbology"),
    fetchJson<{ data: { card?: { promoTypes?: string[]; layout?: string[] } } }>(
      "https://mtgjson.com/api/v5/EnumValues.json",
    ),
  ]);

  const rawReport = diffWotcSnapshots(repo, {
    creatureTypes: creatureCat.data,
    keywordAbilities: kwAbilities.data,
    keywordActions: kwActions.data,
    manaSymbols: symbology.data.map((s) => s.symbol),
    foilPromoTypes: enums.data.card?.promoTypes ?? [],
    layouts: enums.data.card?.layout ?? [],
  });

  const filteredCreatures =
    rawReport.newCreatureTypes.length > 0
      ? await filterActionableCreatureTypes(rawReport.newCreatureTypes)
      : { actionable: [], ignoredNonConstructed: [], unreleased: [] };

  const report: WotcDriftReport = {
    ...rawReport,
    newCreatureTypes: filteredCreatures.actionable,
    ignoredNonConstructedCreatureTypes: filteredCreatures.ignoredNonConstructed,
    unreleasedCreatureTypes: filteredCreatures.unreleased,
    requiresEngineeringAction:
      filteredCreatures.actionable.length > 0 ||
      rawReport.newKeywords.length > 0 ||
      rawReport.newFoilPromoTypes.length > 0 ||
      rawReport.newLayouts.length > 0,
  };

  console.log(JSON.stringify(report, null, 2));

  if (dispatchAlerts) {
    const alerts = buildWotcDriftAlerts(report);
    for (const alert of alerts) {
      const result = await dispatchDeduplicatedAlert(alert);
      console.log(
        `Dispatched ${alert.fingerprint}: issue=#${result.githubIssueNumber ?? "none"} created=${result.githubIssueCreated} closedSuperseded=[${(result.closedSupersededIssueNumbers ?? []).join(",")}] email=${result.resendEmailId ?? "skipped"}`,
      );
    }
    const resolvedCategories: Array<readonly [string, number]> = [
      ["wotc-drift:creatures:", report.newCreatureTypes.length],
      ["wotc-drift:keywords:", report.newKeywords.length],
      ["wotc-drift:foils:", report.newFoilPromoTypes.length],
      ["wotc-drift:layouts:", report.newLayouts.length],
    ];
    for (const [prefix, remainingCount] of resolvedCategories) {
      if (remainingCount === 0) {
        const closed = await closeAlertsForPrefix(
          "wotc_drift",
          prefix,
          `Resolved: WotC schema drift detector now reports 0 remaining drift items for \`${prefix}\`.`,
        );
        if (closed.length > 0) {
          console.log(`Closed resolved ${prefix} issues: [${closed.join(",")}]`);
        }
      }
    }
  }
}
