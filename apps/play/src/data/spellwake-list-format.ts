import { z } from "zod";
import type {
  AppearanceSelection,
  CubeRules,
} from "@spellwake/application-contracts";
import type { CosmeticItem, DefaultSelection } from "../cosmetics/cosmetic-sources";
import { resolveDefaultSelection } from "../cosmetics/connected-cosmetics";
import { parseCsvRows } from "./deck-files";
import type { DeckTextLine } from "./deck-text";

export const SPELLWAKE_DECK_HEADER_PREFIX = "// spellwake:deck:v1 ";
export const SPELLWAKE_CUBE_HEADER_PREFIX = "// spellwake:cube:v1 ";
export const CUBE_CONSIDERING_TAG = "__considering";

const optionalCosmeticIdSchema = z.string().trim().min(1).max(160).nullable().optional();

export const exportAppearanceMetadataSchema = z.object({
  backId: optionalCosmeticIdSchema,
  sleeveId: optionalCosmeticIdSchema,
  diceId: optionalCosmeticIdSchema,
  playmatId: optionalCosmeticIdSchema,
  petId: optionalCosmeticIdSchema,
});
export type ExportAppearanceMetadata = z.infer<typeof exportAppearanceMetadataSchema>;

export const exportFaceCardSchema = z.object({
  name: z.string().trim().min(1).max(200),
  setCode: z.string().trim().min(1).max(12).optional(),
  collectorNumber: z.string().trim().min(1).max(24).optional(),
});
export type ExportFaceCardMetadata = z.infer<typeof exportFaceCardSchema>;

export const deckExportMetadataSchema = z.object({
  name: z.string().trim().min(1).max(120).optional(),
  format: z.string().trim().min(1).max(80).optional(),
  cardPoolId: z.string().uuid().optional(),
  formatId: z.string().trim().min(1).max(128).optional(),
  faceCard: exportFaceCardSchema.optional(),
  appearance: exportAppearanceMetadataSchema.optional(),
});
export type SpellwakeDeckMetadata = z.infer<typeof deckExportMetadataSchema>;

const cubeRulesMetadataSchema = z.object({
  isCommanderCube: z.boolean().optional(),
  draftMethod: z.enum(["booster_draft", "sealed"]).optional(),
  packCount: z.number().int().min(1).max(12).optional(),
  packSize: z.number().int().min(5).max(30).optional(),
  picksPerPass: z.number().int().min(1).max(4).optional(),
  burnsPerPass: z.number().int().min(0).max(4).optional(),
  collationMode: z.enum(["random", "tagged_slots"]).optional(),
  minDeckSize: z.number().int().min(30).max(100).optional(),
  startingLife: z.number().int().min(10).max(60).optional(),
  unlimitedBasicLands: z.boolean().optional(),
});

export const cubeExportMetadataSchema = z.object({
  name: z.string().trim().min(1).max(128).optional(),
  description: z.string().max(2000).optional(),
  faceCard: exportFaceCardSchema.optional(),
  rules: cubeRulesMetadataSchema.optional(),
  appearance: exportAppearanceMetadataSchema.optional(),
});
export type SpellwakeCubeMetadata = z.infer<typeof cubeExportMetadataSchema>;

/** Convert a DefaultSelection (builder state) to wire appearance metadata. */
export function appearanceMetadataFromSelection(
  selection: DefaultSelection | null | undefined,
): ExportAppearanceMetadata | undefined {
  if (!selection) return undefined;
  return {
    backId: selection.back ?? null,
    sleeveId: selection.sleeve ?? null,
    diceId: selection.dice ?? null,
    playmatId: selection.playmat ?? null,
    petId: selection.pet ?? null,
  };
}

/**
 * Resolve imported cosmetic IDs against the importing player's owned items and
 * account defaults:
 * - Owned imported items are kept.
 * - Explicit `null` on optional slots (`sleeveId`, `playmatId`, `petId`) is respected.
 * - Unowned imported items fall back to the player's own account default.
 */
export function resolveImportedAppearance(
  imported: ExportAppearanceMetadata | undefined,
  ownedItems: readonly CosmeticItem[],
  accountDefaults: DefaultSelection | null | undefined,
): AppearanceSelection | null {
  if (!imported) return null;
  const ownedIds = new Set(ownedItems.map((item) => item.id));
  const firstBack = ownedItems.find((item) => item.kind === "back")?.id ?? null;
  const firstDice = ownedItems.find((item) => item.kind === "dice")?.id ?? null;
  const pickRequired = (
    preferred: string | null | undefined,
    fallback: string | null | undefined,
    firstOwned: string | null,
  ): string | null => {
    if (preferred && ownedIds.has(preferred)) return preferred;
    if (fallback && ownedIds.has(fallback)) return fallback;
    return firstOwned ?? fallback ?? preferred ?? null;
  };
  const pickOptional = (
    preferred: string | null | undefined,
    fallback: string | null | undefined,
  ): string | null => {
    if (preferred === null) return null;
    if (preferred !== undefined) {
      return ownedIds.has(preferred) ? preferred : (fallback ?? null);
    }
    return fallback ?? null;
  };
  const backId = pickRequired(imported.backId, accountDefaults?.back, firstBack);
  const diceId = pickRequired(imported.diceId, accountDefaults?.dice, firstDice);
  if (!backId || !diceId) return null;
  const merged: AppearanceSelection = {
    backId,
    sleeveId: pickOptional(imported.sleeveId, accountDefaults?.sleeve),
    diceId,
    playmatId: pickOptional(imported.playmatId, accountDefaults?.playmat),
    petId: pickOptional(imported.petId, accountDefaults?.pet),
  };
  const resolved = resolveDefaultSelection(merged, ownedItems);
  if (!resolved.back || !resolved.dice) return null;
  return {
    backId: resolved.back,
    sleeveId: resolved.sleeve,
    diceId: resolved.dice,
    playmatId: resolved.playmat,
    petId: resolved.pet,
  };
}

/** Merge partial imported CubeRules onto safe defaults, keeping pass counts valid. */
export function mergeImportedCubeRules(
  imported: SpellwakeCubeMetadata["rules"] | undefined,
  fallbackCommander = false,
): CubeRules {
  const isCommanderCube = imported?.isCommanderCube ?? fallbackCommander;
  const packSize = imported?.packSize ?? (isCommanderCube ? 20 : 15);
  const picksPerPass = Math.min(
    packSize,
    imported?.picksPerPass ?? (isCommanderCube ? 2 : 1),
  );
  const burnsPerPass = Math.min(
    Math.max(0, packSize - picksPerPass),
    imported?.burnsPerPass ?? 0,
  );
  return {
    isCommanderCube,
    draftMethod: imported?.draftMethod ?? "booster_draft",
    packCount: imported?.packCount ?? 3,
    packSize,
    picksPerPass,
    burnsPerPass,
    collationMode: imported?.collationMode ?? "random",
    collationSlots: null,
    minDeckSize: imported?.minDeckSize ?? (isCommanderCube ? 60 : 40),
    startingLife: imported?.startingLife ?? (isCommanderCube ? 40 : 20),
    unlimitedBasicLands: imported?.unlimitedBasicLands ?? true,
  };
}

function compactObject<T extends Record<string, unknown>>(obj: T): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(obj)) {
    if (value !== undefined) out[key] = value;
  }
  return out;
}

/** Format a single-line `// spellwake:deck:v1 {...}` comment header. */
export function formatDeckMetadataHeader(meta: SpellwakeDeckMetadata): string {
  const payload = compactObject({
    name: meta.name?.trim() || undefined,
    format: meta.format?.trim() || undefined,
    cardPoolId: meta.cardPoolId,
    formatId: meta.formatId?.trim() || undefined,
    faceCard: meta.faceCard,
    appearance: meta.appearance,
  });
  return `${SPELLWAKE_DECK_HEADER_PREFIX}${JSON.stringify(payload)}`;
}

/** Format a single-line `// spellwake:cube:v1 {...}` comment header. */
export function formatCubeMetadataHeader(meta: SpellwakeCubeMetadata): string {
  const payload = compactObject({
    name: meta.name?.trim() || undefined,
    description: meta.description || undefined,
    faceCard: meta.faceCard,
    rules: meta.rules,
    appearance: meta.appearance,
  });
  return `${SPELLWAKE_CUBE_HEADER_PREFIX}${JSON.stringify(payload)}`;
}

function extractLeadingCommentJson(text: string, prefix: string): unknown | null {
  const lines = text.split(/\r?\n/);
  for (let i = 0; i < Math.min(lines.length, 10); i += 1) {
    const raw = i === 0 ? (lines[i] ?? "").replace(/^\uFEFF/, "") : (lines[i] ?? "");
    const trimmed = raw.trim();
    if (!trimmed) continue;
    if (trimmed.startsWith(prefix)) {
      const jsonText = trimmed.slice(prefix.length).trim();
      if (!jsonText) return null;
      try {
        return JSON.parse(jsonText);
      } catch {
        return null;
      }
    }
    if (!trimmed.startsWith("//") && !trimmed.startsWith("#")) {
      return null;
    }
  }
  return null;
}

/** Parse a `// spellwake:deck:v1 {...}` header if present; returns null otherwise. */
export function parseDeckMetadataHeader(text: string): SpellwakeDeckMetadata | null {
  const raw = extractLeadingCommentJson(text, SPELLWAKE_DECK_HEADER_PREFIX);
  if (!raw || typeof raw !== "object") return null;
  const parsed = deckExportMetadataSchema.safeParse(raw);
  return parsed.success ? parsed.data : null;
}

/** Parse a `// spellwake:cube:v1 {...}` header if present; returns null otherwise. */
export function parseCubeMetadataHeader(text: string): SpellwakeCubeMetadata | null {
  const raw = extractLeadingCommentJson(text, SPELLWAKE_CUBE_HEADER_PREFIX);
  if (!raw || typeof raw !== "object") return null;
  const parsed = cubeExportMetadataSchema.safeParse(raw);
  return parsed.success ? parsed.data : null;
}

export interface CubeExportEntryInput {
  name: string;
  quantity: number;
  tags: readonly string[];
  setCode?: string | null;
  collectorNumber?: string | null;
}

/**
 * Format a cube as a standard `.txt` list with a leading `// spellwake:cube:v1`
 * metadata comment. External tools (CubeCobra, Moxfield, Archidekt, MTGO) skip
 * the `//` header line and read the standard `qty Name (SET) 123 [tags]` body.
 */
export function formatCubeExportText(input: {
  name: string;
  description?: string;
  faceCard?: ExportFaceCardMetadata | null;
  rules: CubeRules;
  appearance?: DefaultSelection | null;
  entries: readonly CubeExportEntryInput[];
}): string {
  const header = formatCubeMetadataHeader({
    name: input.name,
    ...(input.description ? { description: input.description } : {}),
    ...(input.faceCard ? { faceCard: input.faceCard } : {}),
    rules: input.rules,
    appearance: appearanceMetadataFromSelection(input.appearance),
  });

  const formatEntry = (entry: CubeExportEntryInput): string => {
    const qty = Math.max(1, Math.min(99, Math.trunc(entry.quantity)));
    const printing =
      entry.setCode && entry.collectorNumber
        ? ` (${entry.setCode.toUpperCase()}) ${entry.collectorNumber}`
        : "";
    const visibleTags = entry.tags.filter((t) => t !== CUBE_CONSIDERING_TAG);
    const suffix = visibleTags.length > 0 ? ` [${visibleTags.join(", ")}]` : "";
    return `${qty} ${entry.name}${printing}${suffix}`;
  };

  const mainLines = input.entries
    .filter((e) => !e.tags.includes(CUBE_CONSIDERING_TAG))
    .map(formatEntry);
  const consideringLines = input.entries
    .filter((e) => e.tags.includes(CUBE_CONSIDERING_TAG))
    .map(formatEntry);

  const bodyParts: string[] = [];
  if (mainLines.length > 0) {
    bodyParts.push(
      consideringLines.length > 0 ? ["Main", ...mainLines].join("\n") : mainLines.join("\n"),
    );
  }
  if (consideringLines.length > 0) {
    bodyParts.push(["Considering", ...consideringLines].join("\n"));
  }
  if (bodyParts.length === 0) return header;
  return `${header}\n${bodyParts.join("\n\n")}`;
}

export interface ParsedCubeTextEntry {
  line: number;
  name: string;
  quantity: number;
  section: "main" | "considering";
  tags: string[];
  printingHint: DeckTextLine["printingHint"];
}

/** Extract a Forge `.dck` `[metadata]` `name=...` value if present. */
export function parseForgeMetadataName(text: string): string | null {
  let inMetadata = false;
  for (const [index, rawLine] of text.split(/\r?\n/).entries()) {
    const line = (index === 0 ? rawLine.replace(/^\uFEFF/, "") : rawLine).trim();
    if (!line) continue;
    const section = /^\[([^\]]+)\]$/.exec(line);
    if (section) {
      inMetadata = (section[1] ?? "").trim().toLowerCase() === "metadata";
      continue;
    }
    if (!inMetadata) continue;
    const nameMatch = /^name\s*=\s*(.+)$/i.exec(line);
    if (nameMatch) {
      const cleaned = (nameMatch[1] ?? "")
        .replace(/(?![\u0080-\u009f])\p{Cc}/gu, "")
        .trim()
        .slice(0, 128);
      return cleaned || null;
    }
  }
  return null;
}

const CUBE_CSV_METADATA_COLS = new Set([
  "cmc",
  "type",
  "color",
  "set",
  "setcode",
  "edition",
  "collectornumber",
  "cardnumber",
  "rarity",
  "finish",
  "board",
  "maybeboard",
  "tags",
  "quantity",
  "count",
  "qty",
  "status",
]);

/** Detect CubeCobra or standard card-list CSV exports by inspecting the header columns. */
export function isCubeCobraCsvText(text: string): boolean {
  const rows = parseCsvRows(text);
  const headerRow = rows[0];
  if (!headerRow || headerRow.length < 2) return false;
  const normalized = headerRow.map((col) =>
    col.toLowerCase().replace(/[^a-z0-9]+/g, ""),
  );
  const hasName = normalized.some(
    (col) => col === "name" || col === "cardname" || col === "card",
  );
  if (!hasName) return false;
  return normalized.some((col) => CUBE_CSV_METADATA_COLS.has(col));
}

/**
 * Parse a CubeCobra / standard MTG CSV export into cube entries, preserving
 * exact `(SET) collectorNumber` printing hints, `maybeboard`/`board` Considering
 * placement, and custom `;`/`,`-separated tags.
 */
export function parseCubeCsv(text: string): ParsedCubeTextEntry[] {
  const rows = parseCsvRows(text);
  if (rows.length < 2) return [];
  const header = rows[0]!.map((col) =>
    col.toLowerCase().replace(/[^a-z0-9]+/g, ""),
  );
  const findCol = (names: readonly string[]): number =>
    header.findIndex((col) => names.includes(col));

  const nameIdx = findCol(["name", "cardname", "card"]);
  if (nameIdx < 0) return [];
  const flavorIdx = findCol(["flavorname", "printedname"]);
  const qtyIdx = findCol(["count", "quantity", "qty", "amount"]);
  const setIdx = findCol(["set", "setcode", "edition"]);
  const numIdx = findCol(["collectornumber", "cardnumber", "number"]);
  const maybeIdx = findCol(["maybeboard"]);
  const boardIdx = findCol(["board", "section", "zone"]);
  const tagsIdx = findCol(["tags"]);

  const entries: ParsedCubeTextEntry[] = [];
  for (let i = 1; i < rows.length; i += 1) {
    const cells = rows[i]!;
    const rawPrimary = (cells[nameIdx] ?? "").trim();
    const rawFlavor = flavorIdx >= 0 ? (cells[flavorIdx] ?? "").trim() : "";
    const setRaw = setIdx >= 0 ? (cells[setIdx] ?? "").trim() : "";
    const numRaw = numIdx >= 0 ? (cells[numIdx] ?? "").trim() : "";
    const rawName =
      (!setRaw || !numRaw) && rawFlavor ? rawFlavor : rawPrimary || rawFlavor;
    if (!rawName) continue;
    const name = rawName
      .replaceAll("\u2019", "'")
      .replaceAll("\u2018", "'");

    const rawQty = qtyIdx >= 0 ? (cells[qtyIdx] ?? "").trim() : "1";
    const parsedQty = /^[1-9]\d*$/.test(rawQty)
      ? Number.parseInt(rawQty, 10)
      : 1;
    const quantity = Math.max(1, Math.min(99, parsedQty));

    const setCode = /^[A-Za-z0-9]{1,16}$/.test(setRaw)
      ? setRaw.toLowerCase()
      : null;
    const collectorNumber =
      numRaw && !/\s/.test(numRaw) && numRaw.length <= 128 ? numRaw : null;
    const printingHint: DeckTextLine["printingHint"] =
      setCode && collectorNumber
        ? { setCode, collectorNumber }
        : setCode
          ? { setCode }
          : null;

    const rawMaybe =
      maybeIdx >= 0 ? (cells[maybeIdx] ?? "").trim().toLowerCase() : "";
    const rawBoard =
      boardIdx >= 0 ? (cells[boardIdx] ?? "").trim().toLowerCase() : "";
    const section: "main" | "considering" =
      rawMaybe === "true" ||
      rawBoard === "maybeboard" ||
      rawBoard === "considering"
        ? "considering"
        : "main";

    const tags: string[] = [];
    if (tagsIdx >= 0) {
      const rawTags = cells[tagsIdx] ?? "";
      for (const piece of rawTags.split(/[;,]/)) {
        const clean = piece.trim();
        if (clean && clean.length <= 32 && !tags.includes(clean)) {
          tags.push(clean);
        }
      }
    }

    entries.push({
      line: i + 1,
      name,
      quantity,
      section,
      tags,
      printingHint,
    });
  }
  return entries;
}

/**
 * Parse a plain-text cube list (Spellwake export, CubeCobra Card Names / Card
 * Versions, Forge `.dck`, XMage `[SET:123]`, Moxfield/Arena, Archidekt/MTGO)
 * preserving `Main` vs `Considering`, printing hints, and `[tag]` / `#tag` annotations.
 */
export function parseCubePlainText(text: string): ParsedCubeTextEntry[] {
  const entries: ParsedCubeTextEntry[] = [];
  let section: "main" | "considering" = "main";
  let skipAbout = false;
  let inMetadata = false;

  const lines = text.split(/\r?\n/);
  for (let i = 0; i < lines.length; i += 1) {
    const raw = i === 0 ? (lines[i] ?? "").replace(/^\uFEFF/, "") : (lines[i] ?? "");
    const trimmed = raw.trim();
    if (!trimmed) {
      skipAbout = false;
      continue;
    }

    // Handle Forge `.dck` bracket section headers (`[metadata]`, `[Main]`, `[Maybeboard]`).
    const forgeSection = /^\[([^\]]+)\]$/.exec(trimmed);
    if (forgeSection) {
      const inner = (forgeSection[1] ?? "").trim().toLowerCase();
      if (inner === "metadata") {
        inMetadata = true;
        continue;
      }
      if (inner === "considering" || inner === "maybeboard" || inner === "maybe") {
        inMetadata = false;
        section = "considering";
        continue;
      }
      if (
        inner === "main" ||
        inner === "cube" ||
        inner === "mainboard" ||
        inner === "main deck" ||
        inner === "deck" ||
        inner === "commander" ||
        inner === "sideboard"
      ) {
        inMetadata = false;
        section = "main";
        continue;
      }
    }
    if (inMetadata) {
      continue;
    }

    if (/^about$/i.test(trimmed)) {
      skipAbout = true;
      continue;
    }
    if (skipAbout && /^(?:name|author)(?:\s+|$)/i.test(trimmed)) {
      continue;
    }
    skipAbout = false;

    const headerNorm = trimmed
      .replace(/^\/\/\s*/, "")
      .replace(/^#\s*/, "")
      .replace(/:\s*$/, "")
      .replace(/\s*\(\d+\)\s*$/, "")
      .trim()
      .toLowerCase();
    if (headerNorm === "considering" || headerNorm === "maybeboard" || headerNorm === "maybe") {
      section = "considering";
      continue;
    }
    if (
      headerNorm === "main" ||
      headerNorm === "cube" ||
      headerNorm === "mainboard" ||
      headerNorm === "main deck" ||
      headerNorm === "deck" ||
      headerNorm === "commander" ||
      headerNorm === "sideboard"
    ) {
      section = "main";
      continue;
    }

    if (trimmed.startsWith("//") || trimmed.startsWith("#")) {
      continue;
    }

    let body = trimmed.replace(/^SB:\s*/i, "");

    // Skip explicit zero-quantity lines (`0 Card Name` / `0x Card Name`).
    if (/^0x?\s+/i.test(body)) continue;

    let quantity = 1;
    const qtyMatch = /^(\d+)x?\s+(.+)$/i.exec(body);
    if (qtyMatch) {
      quantity = Math.max(1, Math.min(99, Number.parseInt(qtyMatch[1]!, 10) || 1));
      body = qtyMatch[2]!.trim();
    }

    let printingHint: DeckTextLine["printingHint"] = null;

    // Extract leading MTGO `[VMA] Black Lotus` or XMage `[FDN:142] Healer's Hawk` set prefix.
    const leadingBracket =
      /^\[([A-Za-z0-9]{2,8})(?::([A-Za-z0-9★☆-]+))?\]\s+(.+)$/.exec(body);
    if (leadingBracket) {
      const setCode = leadingBracket[1]!.toLowerCase();
      const collectorNumber = leadingBracket[2]?.trim();
      printingHint = collectorNumber
        ? { setCode, collectorNumber }
        : { setCode };
      body = leadingBracket[3]!.trim();
    }

    const tags: string[] = [];
    let lineSection: "main" | "considering" = section;
    let skipLine = false;

    // Strip trailing annotations in any order: `^...^`, `*F*`, `[tag1, tag2]`, `#tag`,
    // Forge `|SET`/`|SET|...`, and `(SET) 123`.
    for (let guard = 0; guard < 12; guard += 1) {
      const before = body;

      // Trailing Archidekt caret tag `^...^`
      const caret = /\s*\^[^^]+\^\s*$/.exec(body);
      if (caret) {
        body = body.slice(0, caret.index).trim();
        continue;
      }

      // Trailing foil / etched / commander markers `*F*`, `*E*`, `*Foil*`, `*Etched*`, `*CMDR*`
      const star = /\s*\*(?:f|e|foil|etched|cmdr)\*\s*$/i.exec(body);
      if (star) {
        body = body.slice(0, star.index).trim();
        continue;
      }

      // Trailing Forge pipe printing hint (`Card Name|FDN`, `Card Name|FDN|1`, `Card Name|FDN|[142]`)
      // Checked before generic `[tag]` stripping so `|FDN|[730]` is parsed as collector number, not a tag.
      const forgePipe =
        /^([^|]+)\|([A-Za-z0-9]{2,8})(?:\|(?:\[([A-Za-z0-9★☆-]+)\]|[^|]+))?(?:\|.*)?$/.exec(
          body,
        );
      if (forgePipe && forgePipe[1]?.trim()) {
        const setCode = forgePipe[2]!.toLowerCase();
        const collectorNumber = forgePipe[3]?.trim();
        if (!printingHint) {
          printingHint = collectorNumber
            ? { setCode, collectorNumber }
            : { setCode };
        }
        body = forgePipe[1].trim();
        continue;
      }

      // Trailing bracketed tags `[tag1, tag2]` or Archidekt `[Category]`
      const bracket = /\s*\[([^\]]+)\]\s*$/.exec(body);
      if (bracket) {
        const inner = bracket[1]!.trim();
        for (const piece of inner.split(",")) {
          const clean = piece
            .replace(/\{[^}]*\}/g, "")
            .replace(/\^[^^]*\^/g, "")
            .trim();
          if (!clean) continue;
          if (/^maybeboard$/i.test(clean) || /^considering$/i.test(clean)) {
            lineSection = "considering";
            continue;
          }
          if (/^tokens?$/i.test(clean)) {
            skipLine = true;
            continue;
          }
          if (!tags.includes(clean)) tags.push(clean);
        }
        body = body.slice(0, bracket.index).trim();
        continue;
      }

      // Trailing `#tag`
      const hashTag = /\s+#([A-Za-z0-9_-]+)\s*$/.exec(body);
      if (hashTag) {
        const tag = hashTag[1]!.trim();
        if (tag && !tags.includes(tag)) tags.push(tag);
        body = body.slice(0, hashTag.index).trim();
        continue;
      }

      // Trailing `(SET) 123` or `(SET)` printing hint
      const printing = /\s*\(([A-Za-z0-9]{2,6})\)(?:\s+([A-Za-z0-9★†-]+))?\s*$/.exec(body);
      if (printing) {
        const setCode = printing[1]!.toLowerCase();
        const collectorNumber = printing[2]?.trim();
        if (!printingHint) {
          printingHint = collectorNumber
            ? { setCode, collectorNumber }
            : { setCode };
        }
        body = body.slice(0, printing.index).trim();
        continue;
      }

      if (body === before) break;
    }

    if (skipLine || !body) continue;

    const cleanName = body
      .replaceAll("\u2019", "'")
      .replaceAll("\u2018", "'");

    entries.push({
      line: i + 1,
      name: cleanName,
      quantity,
      section: lineSection,
      tags,
      printingHint,
    });
  }

  return entries;
}
