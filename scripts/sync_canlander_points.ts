#!/usr/bin/env bun
/**
 * Scheduled Canadian Highlander points-list sync CLI.
 *
 * Fetches the official Canadian Highlander points list (JSON or markdown/text),
 * validates fail-closed invariants (>= 20 pointed cards, points 1..=10, zero duplicates,
 * Power Nine sanity anchors), computes a canonical sha256 digest matching Rust's
 * `services/application/src/canlander_sync.rs`, diffs against the previous manifest,
 * and writes a revision payload only when points actually changed.
 *
 * Usage:
 *   bun run scripts/sync_canlander_points.ts [--source <url-or-path>] [--current <manifest.json>] [--out <manifest.json>]
 */

import { readFile, writeFile } from "node:fs/promises";
import { createHash } from "node:crypto";

export const DEFAULT_CANLANDER_SOURCE_URL =
  "https://www.canadianhighlander.ca/points-list/";
export const MIN_CANLANDER_POINTED_CARDS = 20;
export const CANLANDER_SANITY_ANCHORS = [
  "black lotus",
  "ancestral recall",
  "time walk",
] as const;

export interface CanlanderPointEntry {
  readonly cardName: string;
  readonly normalizedName: string;
  readonly points: number;
}

export interface CanlanderPointsManifest {
  readonly sourceUrl: string;
  readonly fetchedAtRfc3339: string;
  readonly contentDigest: string;
  readonly entries: readonly CanlanderPointEntry[];
}

export function normalizeCanlanderCardName(raw: string): string {
  return raw
    .trim()
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/\s+/g, " ")
    .toLowerCase();
}

export function parseCanlanderPayload(raw: string): Array<[string, number]> {
  const trimmed = raw.trim();
  if (trimmed.startsWith("{") || trimmed.startsWith("[")) {
    const parsed: unknown = JSON.parse(trimmed);
    const out: Array<[string, number]> = [];
    const readArray = (items: unknown[]) => {
      for (const item of items) {
        if (!item || typeof item !== "object") {
          throw new Error("Invalid JSON entry in Canadian Highlander list");
        }
        const rec = item as Record<string, unknown>;
        const name = rec.name ?? rec.cardName ?? rec.card_name;
        const points = rec.points;
        if (typeof name !== "string" || typeof points !== "number") {
          throw new Error("JSON entry missing string name or numeric points");
        }
        out.push([name, points]);
      }
    };
    if (Array.isArray(parsed)) {
      readArray(parsed);
      return out;
    }
    if (parsed && typeof parsed === "object") {
      const obj = parsed as Record<string, unknown>;
      if (Array.isArray(obj.entries)) {
        readArray(obj.entries);
        return out;
      }
      if (Array.isArray(obj.points)) {
        readArray(obj.points);
        return out;
      }
      if (obj.cards && typeof obj.cards === "object" && !Array.isArray(obj.cards)) {
        for (const [name, pts] of Object.entries(obj.cards as Record<string, unknown>)) {
          if (typeof pts !== "number") {
            throw new Error(`Card '${name}' has non-numeric points`);
          }
          out.push([name, pts]);
        }
        return out;
      }
    }
    throw new Error("Unsupported JSON shape for Canadian Highlander points");
  }

  // Strip simple HTML tags if fetching an HTML page, preserving line breaks.
  const text = trimmed
    .replace(/<(?:br|\/p|\/li|\/h[1-6]|\/tr)[^>]*>/gi, "\n")
    .replace(/<[^>]+>/g, " ");

  const out: Array<[string, number]> = [];
  let sectionPoints: number | null = null;

  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("//")) continue;
    const heading = line.replace(/^#+\s*/, "").replace(/:$/, "").trim();
    const headerMatch = heading.match(/^(\d+)\s+(?:points?|pts?)$/i);
    if (headerMatch) {
      sectionPoints = Number(headerMatch[1]);
      continue;
    }
    if (line.startsWith("#")) continue;

    const cleaned = line.replace(/^[-*\u2022]\s*/, "").trim();
    if (!cleaned) continue;

    const parenMatch = cleaned.match(/^(.+?)\s*\((\d+)(?:\s*(?:points?|pts?))?\)$/i);
    if (parenMatch) {
      out.push([parenMatch[1]!.trim(), Number(parenMatch[2])]);
      continue;
    }
    const sepMatch = cleaned.match(/^(.+?)(?:\s+-\s+|:\s*|,\s*)(\d+)(?:\s*(?:points?|pts?))?$/i);
    if (sepMatch) {
      out.push([sepMatch[1]!.trim(), Number(sepMatch[2])]);
      continue;
    }
    if (sectionPoints !== null) {
      out.push([cleaned, sectionPoints]);
    }
  }
  return out;
}

export function buildValidatedCanlanderManifest(
  rawEntries: readonly [string, number][],
  sourceUrl: string,
  fetchedAtRfc3339: string,
): CanlanderPointsManifest {
  if (!sourceUrl.trim() || !fetchedAtRfc3339.trim()) {
    throw new Error("sourceUrl and fetchedAtRfc3339 must be non-empty");
  }
  const seen = new Set<string>();
  const entries: CanlanderPointEntry[] = [];

  for (const [rawName, rawPts] of rawEntries) {
    const cardName = rawName
      .trim()
      .replace(/[\u2018\u2019]/g, "'")
      .replace(/\s+/g, " ");
    if (!cardName) {
      throw new Error("Empty card name in Canadian Highlander points payload");
    }
    if (!Number.isInteger(rawPts) || rawPts < 1 || rawPts > 10) {
      throw new Error(`Invalid points value ${rawPts} for '${cardName}'`);
    }
    const normalizedName = normalizeCanlanderCardName(cardName);
    if (seen.has(normalizedName)) {
      throw new Error(`Duplicate card '${normalizedName}' in Canadian Highlander points`);
    }
    seen.add(normalizedName);
    entries.push({ cardName, normalizedName, points: rawPts });
  }

  if (entries.length < MIN_CANLANDER_POINTED_CARDS) {
    throw new Error(
      `Canadian Highlander payload has only ${entries.length} cards (minimum ${MIN_CANLANDER_POINTED_CARDS})`,
    );
  }
  for (const anchor of CANLANDER_SANITY_ANCHORS) {
    if (!seen.has(anchor)) {
      throw new Error(`Canadian Highlander sanity anchor '${anchor}' missing`);
    }
  }

  entries.sort((a, b) =>
    Buffer.compare(
      Buffer.from(a.normalizedName, "utf8"),
      Buffer.from(b.normalizedName, "utf8"),
    ),
  );
  const hash = createHash("sha256");
  hash.update("spellwake-canlander-points-v1\n");
  for (const entry of entries) {
    hash.update(`${entry.normalizedName}\t${entry.points}\n`);
  }

  return {
    sourceUrl: sourceUrl.trim(),
    fetchedAtRfc3339: fetchedAtRfc3339.trim(),
    contentDigest: `sha256:${hash.digest("hex")}`,
    entries,
  };
}

async function main() {
  const args = process.argv.slice(2);
  const flag = (name: string): string | undefined => {
    const idx = args.indexOf(name);
    return idx >= 0 ? args[idx + 1] : undefined;
  };

  const source = flag("--source") ?? DEFAULT_CANLANDER_SOURCE_URL;
  const currentPath = flag("--current");
  const outPath = flag("--out");

  let rawText: string;
  if (/^https?:\/\//i.test(source)) {
    const res = await fetch(source, {
      headers: { "user-agent": "SpellwakeCanLanderSync/1.0" },
    });
    if (!res.ok) {
      throw new Error(`HTTP ${res.status} fetching ${source}`);
    }
    rawText = await res.text();
  } else {
    rawText = await readFile(source, "utf8");
  }

  const parsed = parseCanlanderPayload(rawText);
  const manifest = buildValidatedCanlanderManifest(
    parsed,
    source,
    new Date().toISOString(),
  );

  let changed = true;
  if (currentPath) {
    const prev = JSON.parse(
      await readFile(currentPath, "utf8"),
    ) as Partial<CanlanderPointsManifest>;
    if (prev.contentDigest === manifest.contentDigest) {
      changed = false;
    }
  }

  if (changed && outPath) {
    await writeFile(outPath, `${JSON.stringify(manifest, null, 2)}\n`, "utf8");
  }

  console.log(
    JSON.stringify({
      status: changed ? "updated" : "unchanged",
      entries: manifest.entries.length,
      contentDigest: manifest.contentDigest,
      sourceUrl: manifest.sourceUrl,
    }),
  );
}

if (import.meta.main) {
  main().catch((err) => {
    console.error(err instanceof Error ? err.message : String(err));
    process.exit(1);
  });
}
