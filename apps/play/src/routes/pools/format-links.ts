/**
 * Pure URL and revision-diff helpers for Open Play custom formats.
 * Zero UI/CSS imports so unit tests can import directly under bun test.
 */

export type FormatRulesLike = {
  sets: readonly string[];
  from: string;
  until: string;
  noUB: boolean;
  noCommander: boolean;
  basicLands?: boolean | undefined;
  baseFormatId?: string | undefined;
  baseName?: string | undefined;
  allow: readonly string[];
  bans: readonly string[];
  rarities: readonly string[];
};

export type FormatRevisionEntry = {
  version: number;
  name: string;
  count?: number | undefined;
  rules?: FormatRulesLike | undefined;
  createdAt: string;
};

const SCRYFALL_BASE_FORMAT_KEY: Readonly<Record<string, string>> = {
  standard: "standard",
  "future standard": "future",
  future: "future",
  pioneer: "pioneer",
  modern: "modern",
  legacy: "legacy",
  vintage: "vintage",
  commander: "commander",
  pauper: "pauper",
  premodern: "premodern",
  "old school 93/94": "oldschool",
  oldschool: "oldschool",
  predh: "predh",
  oathbreaker: "oathbreaker",
  "pauper commander": "paupercommander",
  paupercommander: "paupercommander",
  "duel commander": "duel",
  duel: "duel",
  "penny dreadful": "penny",
  penny: "penny",
};

function quoteExactName(name: string): string {
  return `!${JSON.stringify(name.trim().replaceAll("’", "'"))}`;
}

/**
 * Translates a custom Open Play format's rules into a Scryfall Card List search URL,
 * matching the Crucible page's external Card List pattern.
 */
export function formatCardListUrl(rules: FormatRulesLike): string {
  const baseKey = rules.baseName
    ? SCRYFALL_BASE_FORMAT_KEY[rules.baseName.trim().toLowerCase()]
    : undefined;

  const poolParts: string[] = [];
  if (rules.sets.length > 0) {
    const setClauses = rules.sets.map((c) => `e:${c.trim().toLowerCase()}`);
    poolParts.push(
      setClauses.length === 1 ? setClauses[0]! : `(${setClauses.join(" or ")})`,
    );
  }
  if (rules.from.trim()) {
    poolParts.push(`date>=${rules.from.trim()}`);
  }
  if (rules.until.trim()) {
    poolParts.push(`date<=${rules.until.trim()}`);
  }
  if (rules.rarities.length > 0) {
    const rarityClauses = rules.rarities.map((r) => `r:${r.trim().toLowerCase()}`);
    poolParts.push(
      rarityClauses.length === 1
        ? rarityClauses[0]!
        : `(${rarityClauses.join(" or ")})`,
    );
  }
  if (rules.noUB) {
    poolParts.push("-is:ub");
  }
  if (rules.noCommander) {
    poolParts.push("-st:commander");
  }

  let poolExpr = poolParts.join(" ");
  if (poolExpr && rules.basicLands) {
    poolExpr = `((${poolExpr}) or t:basic)`;
  }

  const allowClauses = rules.allow
    .map((n) => n.trim())
    .filter(Boolean)
    .map(quoteExactName);
  if (allowClauses.length > 0 && poolExpr) {
    poolExpr = `(${poolExpr} or ${allowClauses.join(" or ")})`;
  }

  const queryParts: string[] = ["game:paper"];
  if (baseKey) queryParts.push(`f:${baseKey}`);
  if (poolExpr) queryParts.push(poolExpr);

  for (const ban of rules.bans) {
    const trimmed = ban.trim();
    if (trimmed) queryParts.push(`-${quoteExactName(trimmed)}`);
  }

  const params = new URLSearchParams({
    q: queryParts.join(" "),
    unique: "cards",
  });
  return `https://scryfall.com/search?${params}`;
}

/** Public unauthenticated API endpoint for a custom format code. */
export function publicFormatApiUrl(
  code: string,
  apiOrigin?: string | null,
): string {
  const normalized = code.trim().toUpperCase();
  const base = apiOrigin?.trim().replace(/\/$/, "");
  if (base) return `${base}/v1/formats/custom/${encodeURIComponent(normalized)}`;
  return `https://api.spellwake.com/v1/formats/custom/${encodeURIComponent(normalized)}`;
}

/** Public shareable webpage URL for a custom format code. */
export function publicFormatPageUrl(
  code: string,
  appOrigin?: string | null,
): string {
  const normalized = code.trim().toUpperCase();
  const base = appOrigin?.trim().replace(/\/$/, "");
  if (base && !base.startsWith("tauri://")) {
    return `${base}/formats/${encodeURIComponent(normalized)}`;
  }
  return `https://spellwake.com/formats/${encodeURIComponent(normalized)}`;
}

export type RevisionChange = {
  kind: "added" | "removed" | "changed";
  text: string;
};

function summarizeList(items: readonly string[], max = 4): string {
  if (items.length <= max) return items.join(", ");
  return `${items.slice(0, max).join(", ")} +${items.length - max} more`;
}

/**
 * Computes concise, human-readable changes between two consecutive revisions
 * of a custom format (from `prev` to `next`).
 */
export function diffFormatRevisions(
  prev: FormatRevisionEntry,
  next: FormatRevisionEntry,
): RevisionChange[] {
  const changes: RevisionChange[] = [];
  if (prev.name !== next.name) {
    changes.push({ kind: "changed", text: `Renamed to ${next.name}` });
  }
  const a = prev.rules;
  const b = next.rules;
  if (!a || !b) {
    return changes.length > 0
      ? changes
      : [{ kind: "changed", text: "Updated format rules" }];
  }

  if ((a.baseName ?? "") !== (b.baseName ?? "") && b.baseName) {
    changes.push({
      kind: "changed",
      text: a.baseName
        ? `Base format: ${a.baseName} \u2192 ${b.baseName}`
        : `Base format: ${b.baseName}`,
    });
  }

  const prevSets = new Set(a.sets.map((s) => s.toUpperCase()));
  const nextSets = new Set(b.sets.map((s) => s.toUpperCase()));
  if (prevSets.size === 0 && nextSets.size > 0) {
    changes.push({
      kind: "changed",
      text: `Restricted to ${summarizeList([...nextSets])}`,
    });
  } else if (prevSets.size > 0 && nextSets.size === 0) {
    changes.push({ kind: "changed", text: "Expanded to all sets" });
  } else {
    const addedSets = [...nextSets].filter((s) => !prevSets.has(s));
    const removedSets = [...prevSets].filter((s) => !nextSets.has(s));
    if (addedSets.length > 0) {
      changes.push({
        kind: "added",
        text: `Added ${addedSets.length === 1 ? "set" : "sets"}: ${summarizeList(addedSets)}`,
      });
    }
    if (removedSets.length > 0) {
      changes.push({
        kind: "removed",
        text: `Removed ${removedSets.length === 1 ? "set" : "sets"}: ${summarizeList(removedSets)}`,
      });
    }
  }

  if (a.from !== b.from || a.until !== b.until) {
    const label =
      b.from || b.until
        ? `${b.from || "Any"} \u2013 ${b.until || "Today"}`
        : "Any date";
    changes.push({ kind: "changed", text: `Release window: ${label}` });
  }

  const prevRarities = [...a.rarities].sort().join(",");
  const nextRarities = [...b.rarities].sort().join(",");
  if (prevRarities !== nextRarities) {
    changes.push({
      kind: "changed",
      text: b.rarities.length
        ? `Rarity: ${b.rarities.join(", ")}`
        : "Rarity: All rarities",
    });
  }

  if (Boolean(a.basicLands) !== Boolean(b.basicLands)) {
    changes.push({
      kind: "changed",
      text: b.basicLands
        ? "Always include basic lands"
        : "Basic lands follow set rules",
    });
  }

  if (a.noUB !== b.noUB) {
    changes.push({
      kind: b.noUB ? "removed" : "added",
      text: b.noUB
        ? "Excluded Universes Beyond"
        : "Included Universes Beyond",
    });
  }

  if (a.noCommander !== b.noCommander) {
    changes.push({
      kind: b.noCommander ? "removed" : "added",
      text: b.noCommander
        ? "Excluded Commander sets"
        : "Included Commander sets",
    });
  }

  const prevAllow = new Map(a.allow.map((c) => [c.toLowerCase(), c]));
  const nextAllow = new Map(b.allow.map((c) => [c.toLowerCase(), c]));
  const addedAllow = [...nextAllow.entries()]
    .filter(([k]) => !prevAllow.has(k))
    .map(([, v]) => v);
  const removedAllow = [...prevAllow.entries()]
    .filter(([k]) => !nextAllow.has(k))
    .map(([, v]) => v);
  if (addedAllow.length > 0) {
    changes.push({
      kind: "added",
      text: `Included: ${summarizeList(addedAllow)}`,
    });
  }
  if (removedAllow.length > 0) {
    changes.push({
      kind: "removed",
      text: `Removed inclusion: ${summarizeList(removedAllow)}`,
    });
  }

  const prevBans = new Map(a.bans.map((c) => [c.toLowerCase(), c]));
  const nextBans = new Map(b.bans.map((c) => [c.toLowerCase(), c]));
  const addedBans = [...nextBans.entries()]
    .filter(([k]) => !prevBans.has(k))
    .map(([, v]) => v);
  const removedBans = [...prevBans.entries()]
    .filter(([k]) => !nextBans.has(k))
    .map(([, v]) => v);
  if (addedBans.length > 0) {
    changes.push({
      kind: "removed",
      text: `Banned: ${summarizeList(addedBans)}`,
    });
  }
  if (removedBans.length > 0) {
    changes.push({
      kind: "added",
      text: `Unbanned: ${summarizeList(removedBans)}`,
    });
  }

  if (changes.length === 0) {
    changes.push({ kind: "changed", text: "Updated format rules" });
  }
  return changes;
}
