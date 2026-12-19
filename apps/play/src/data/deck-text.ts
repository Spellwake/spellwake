import { z } from "zod";
import {
  cardSummarySchema,
  deckEntrySchema,
  namedPrintingQuerySchema,
} from "@spellwake/application-contracts";

export const DECK_TEXT_SECTIONS = [
  "main",
  "sideboard",
  "commander",
  "companion",
  "considering",
] as const;

export const DECK_FINISH_HINTS = ["foil", "etched"] as const;
export type DeckFinishHint = (typeof DECK_FINISH_HINTS)[number];

const sections: Record<string, (typeof DECK_TEXT_SECTIONS)[number]> = {
  deck: "main",
  main: "main",
  mainboard: "main",
  "main deck": "main",
  sideboard: "sideboard",
  side: "sideboard",
  commander: "commander",
  commanders: "commander",
  companion: "companion",
  considering: "considering",
  maybeboard: "considering",
  maybe: "considering",
};

/** Common card-type category sub-headers exported by Moxfield, Archidekt, Deckstats, EDHREC. */
const MAIN_CATEGORY_HEADINGS = new Set([
  "creature",
  "creatures",
  "instant",
  "instants",
  "sorcery",
  "sorceries",
  "artifact",
  "artifacts",
  "mana artifacts",
  "enchantment",
  "enchantments",
  "planeswalker",
  "planeswalkers",
  "battle",
  "battles",
  "land",
  "lands",
  "basic",
  "basics",
  "basic lands",
  "utility lands",
  "spell",
  "spells",
  "noncreature",
  "noncreature spells",
  "tribal",
  "kindred",
  "other",
]);

const IGNORED_SECTIONS = new Set(["token", "tokens", "emblem", "emblems"]);

const printingHintSchema = z.strictObject({
  setCode: namedPrintingQuerySchema.shape.setCode.unwrap(),
  collectorNumber: namedPrintingQuerySchema.shape.collectorNumber.optional(),
});

const lineSchema = z.strictObject({
  line: z.number().int().positive(),
  name: cardSummarySchema.shape.name,
  quantity: deckEntrySchema.shape.quantity,
  section: z.enum(DECK_TEXT_SECTIONS),
  sourceText: z.string().max(2000),
  printingHint: printingHintSchema.nullable(),
  finishHint: z.enum(DECK_FINISH_HINTS).nullable().optional(),
});
export type DeckTextLine = z.infer<typeof lineSchema>;
export type DeckTextError = { line: number; message: string };

/** Parse source-preserving intake without creating local or canonical card identities. */
export function readDeckIntake(text: string) {
  if (text.length > 1_000_000)
    throw new RangeError("The deck list is too large.");
  const lines: DeckTextLine[] = [];
  const errors: DeckTextError[] = [];
  let section: (typeof DECK_TEXT_SECTIONS)[number] = "main";
  let skipAboutBlock = false;
  let skipMetadataBlock = false;
  let skipIgnoredSection = false;
  let seenMainCard = false;
  let seenExplicitSection = false;
  let pendingBlankLine = false;

  for (const [index, rawSourceText] of text.split(/\r?\n/).entries()) {
    const sourceText =
      index === 0 ? rawSourceText.replace(/^\uFEFF/, "") : rawSourceText;
    const trimmed = sourceText.trim();
    if (!trimmed) {
      skipAboutBlock = false;
      if (section === "main" && seenMainCard && !seenExplicitSection) {
        pendingBlankLine = true;
      }
      continue;
    }
    // Ignore Forge `.dck` bracket section headers (`[metadata]`, `[Main]`, `[Sideboard]`, `[Commander]`).
    const forgeSection = /^\[([^\]]+)\]$/.exec(trimmed);
    if (forgeSection) {
      const inner = (forgeSection[1] ?? "").trim().toLowerCase();
      if (inner === "metadata") {
        skipMetadataBlock = true;
        seenExplicitSection = true;
        pendingBlankLine = false;
        continue;
      }
      const mapped = Object.hasOwn(sections, inner) ? sections[inner] : undefined;
      if (mapped) {
        section = mapped;
        skipMetadataBlock = false;
        skipIgnoredSection = false;
        seenExplicitSection = true;
        pendingBlankLine = false;
        continue;
      }
      if (
        IGNORED_SECTIONS.has(inner) ||
        inner === "avatar" ||
        inner === "planes" ||
        inner === "schemes" ||
        inner === "conspiracy"
      ) {
        skipMetadataBlock = false;
        skipIgnoredSection = true;
        seenExplicitSection = true;
        pendingBlankLine = false;
        continue;
      }
    }
    if (skipMetadataBlock) {
      continue;
    }
    // Ignore MTG Arena metadata headers ("About", "Name ...", "Author ...") cleanly.
    if (/^about$/i.test(trimmed)) {
      skipAboutBlock = true;
      continue;
    }
    if (skipAboutBlock && /^(?:name|author)(?:\s+|$)/i.test(trimmed)) {
      continue;
    }
    skipAboutBlock = false;

    // Normalize comment-style and counted section headings
    // ("// Sideboard", "// Commander", "SIDEBOARD:", "Sideboard (15)", "15 Sideboard", "Creatures (14)").
    const headerCandidate = trimmed
      .replace(/^\/\/\s*/, "")
      .replace(/^#\s*/, "")
      .replace(/:$/, "")
      .replace(/\s*\(\d+\)\s*$/, "")
      .replace(/^\d+\s+(?=[A-Za-z])/, "")
      .trim()
      .toLowerCase();
    const next = Object.hasOwn(sections, headerCandidate)
      ? sections[headerCandidate]
      : undefined;
    if (next) {
      section = next;
      skipIgnoredSection = false;
      seenExplicitSection = true;
      pendingBlankLine = false;
      continue;
    }
    if (IGNORED_SECTIONS.has(headerCandidate)) {
      skipIgnoredSection = true;
      seenExplicitSection = true;
      pendingBlankLine = false;
      continue;
    }
    if (MAIN_CATEGORY_HEADINGS.has(headerCandidate)) {
      skipIgnoredSection = false;
      section = "main";
      seenExplicitSection = true;
      pendingBlankLine = false;
      continue;
    }
    // Ignore standalone comment lines ("// Ramp", "# Notes").
    if (trimmed.startsWith("//") || trimmed.startsWith("#")) {
      continue;
    }
    if (skipIgnoredSection) {
      continue;
    }

    // Standard MTGO / MTGGoldfish convention: a blank line after main-deck cards
    // with no explicit section heading starts the sideboard.
    if (pendingBlankLine && section === "main") {
      section = "sideboard";
      pendingBlankLine = false;
    }

    // Support inline section prefixes: MTGO "SB: 2 Flusterstorm", "CMDR:", "CMD:", "COMP:".
    let lineSection = section;
    let body = trimmed;
    const inlinePrefix = /^(SB|CMDR|CMD|COMP):\s*(.+)$/i.exec(body);
    if (inlinePrefix) {
      const prefix = (inlinePrefix[1] ?? "").toUpperCase();
      if (prefix === "SB") lineSection = "sideboard";
      else if (prefix === "COMP") lineSection = "companion";
      else lineSection = "commander";
      body = (inlinePrefix[2] ?? "").trim();
    }

    // Support "4 Lightning Bolt", "4x Lightning Bolt", "4 x Lightning Bolt" without eating
    // leading "X" from card names like "1 Xantcha, Sleeper Agent".
    const match = /^(\d+)(?:[xX]\s+|\s+[xX]\s+|\s+)(.+)$/.exec(body);
    if (!match) {
      errors.push({
        line: index + 1,
        message:
          "Use a quantity and card name, or a supported section heading.",
      });
      continue;
    }
    let suppliedName = (match[2] ?? "").trim();
    let finishHint: DeckFinishHint | null = null;
    let trailingSetCode: string | null = null;
    let trailingCollector: string | null = null;

    // Strip optional leading MTGO/TappedOut/XMage bracketed set prefix ("4 [MH2] Ragavan", "1 [FDN:142] Healer's Hawk").
    const leadingBracketSet =
      /^\[([A-Za-z0-9]{2,8})(?::([A-Za-z0-9★☆-]+))?\]\s+(.+)$/.exec(
        suppliedName,
      );
    if (leadingBracketSet) {
      trailingSetCode = leadingBracketSet[1] ?? null;
      trailingCollector = leadingBracketSet[2] ?? null;
      suppliedName = (leadingBracketSet[3] ?? "").trim();
    }

    // Strip optional Forge pipe printing suffix ("1 Healer's Hawk|FDN", "1 Healer's Hawk|FDN|1",
    // "1 Healer's Hawk|FDN|[142]", "1 Sol Ring|CMM|1|+").
    const forgePipe =
      /^([^|]+)\|([A-Za-z0-9]{2,8})(?:\|(?:\[([A-Za-z0-9★☆-]+)\]|([^|]+)))?(\|.*)?$/.exec(
        suppliedName,
      );
    if (forgePipe && forgePipe[1]?.trim()) {
      trailingSetCode = trailingSetCode ?? (forgePipe[2] ?? null);
      trailingCollector = trailingCollector ?? (forgePipe[3] ?? null);
      const extraSegments = [forgePipe[4], forgePipe[5]].filter(Boolean).join("|");
      if (extraSegments.split("|").some((seg) => seg.trim() === "+")) {
        finishHint = finishHint ?? "foil";
      }
      suppliedName = forgePipe[1].trim();
    }

    // Strip trailing Archidekt color/tag annotations (^Have,#37d67a^), foil/etched/commander
    // markers (*F*, *E*, *Foil*, *Etched*, *CMDR*, *f-etch*, (F), (E), (Foil), (Etched),
    // (Foil Etched), (Commander), (Sideboard)), inline #tags (#Ramp, #!Commander),
    // bracket tags ([Commander{top}], [MH3], [2ED]), and MTGGoldfish angle tags (<borderless>,
    // <foil etched>, <UUID>) in any trailing order.
    let stripped = true;
    while (stripped) {
      stripped = false;
      const nextColor = suppliedName.replace(/\s*\^[^^]*\^\s*$/, "").trim();
      if (nextColor !== suppliedName) {
        suppliedName = nextColor;
        stripped = true;
        continue;
      }
      const cmdrMarker = /\s+\*CMDR\*$/i.exec(suppliedName);
      if (cmdrMarker) {
        lineSection = "commander";
        suppliedName = suppliedName.slice(0, cmdrMarker.index).trim();
        stripped = true;
        continue;
      }
      const parenSection =
        /\s+\((commander|companion|sideboard|considering|maybeboard)\)$/i.exec(
          suppliedName,
        );
      if (parenSection) {
        const tag = (parenSection[1] ?? "").toLowerCase();
        if (tag === "commander") lineSection = "commander";
        else if (tag === "companion") lineSection = "companion";
        else if (tag === "sideboard") lineSection = "sideboard";
        else lineSection = "considering";
        suppliedName = suppliedName.slice(0, parenSection.index).trim();
        stripped = true;
        continue;
      }
      const foilMarker =
        /\s+(?:\*(F|E|Foil|Etched|f-etch)\*|\((F|E|Foil|Etched|Foil Etched)\))$/i.exec(
          suppliedName,
        );
      if (foilMarker) {
        const token = (foilMarker[1] ?? foilMarker[2] ?? "").toLowerCase();
        finishHint =
          token === "e" || token.includes("etch") ? "etched" : "foil";
        suppliedName = suppliedName.slice(0, foilMarker.index).trim();
        stripped = true;
        continue;
      }
      const hashTag = /\s+#(!?[A-Za-z0-9_-]+)$/.exec(suppliedName);
      if (hashTag) {
        const tag = (hashTag[1] ?? "").replace(/^!/, "").toLowerCase();
        if (tag === "commander") lineSection = "commander";
        else if (tag === "companion") lineSection = "companion";
        else if (tag === "sideboard") lineSection = "sideboard";
        else if (tag === "maybeboard" || tag === "considering")
          lineSection = "considering";
        suppliedName = suppliedName.slice(0, hashTag.index).trim();
        stripped = true;
        continue;
      }
      // Match trailing "[SET] 123" (bracket set + collector number).
      const bracketSetNum =
        /\s*\[([A-Za-z0-9]{2,8})\]\s+([A-Za-z0-9★☆-]{1,16})$/.exec(
          suppliedName,
        );
      if (bracketSetNum) {
        trailingSetCode = trailingSetCode ?? (bracketSetNum[1] ?? null);
        trailingCollector = trailingCollector ?? (bracketSetNum[2] ?? null);
        suppliedName = suppliedName.slice(0, bracketSetNum.index).trim();
        stripped = true;
        continue;
      }
      const bracketTag = /\s*\[([^\]]+)\]\s*$/.exec(suppliedName);
      if (bracketTag) {
        const rawTag = (bracketTag[1] ?? "").trim();
        const tags = rawTag
          .split(",")
          .map((tag) => tag.replace(/\{[^}]*\}/g, "").trim().toLowerCase());
        if (tags.includes("commander")) lineSection = "commander";
        else if (tags.includes("companion")) lineSection = "companion";
        else if (tags.includes("sideboard")) lineSection = "sideboard";
        else if (tags.includes("maybeboard") || tags.includes("considering"))
          lineSection = "considering";
        else if (/^[A-Za-z0-9]{2,6}$/.test(rawTag) && !trailingSetCode) {
          trailingSetCode = rawTag;
        }
        suppliedName = suppliedName.slice(0, bracketTag.index).trim();
        stripped = true;
        continue;
      }
      // Strip MTGGoldfish angle-bracket variant/UUID tags ("<borderless>", "<showcase>",
      // "<foil etched>", "<Encyclopedia>", "<019de536-00a1-...>").
      const angleTag = /\s*<([^>]+)>\s*$/.exec(suppliedName);
      if (angleTag) {
        const rawAngle = (angleTag[1] ?? "").toLowerCase();
        if (rawAngle.includes("etched")) {
          finishHint = "etched";
        } else if (rawAngle.includes("foil")) {
          finishHint = finishHint ?? "foil";
        }
        suppliedName = suppliedName.slice(0, angleTag.index).trim();
        stripped = true;
      }
    }

    // Match "(SET) 123" (Moxfield/Archidekt/Arena, including promo/slash collector numbers)
    // OR "(SET)" without collector number (real Scryfall set codes are 2–6 alphanumeric chars,
    // avoiding false matches on parenthetical card names like "Stay with Me (Rhystic Study)"
    // or "Some Reskin (Counterspell)").
    const hintWithNumber =
      /^(.*\S)\s+\(([A-Za-z0-9]{1,16})\)\s+(\S{1,128})$/u.exec(suppliedName);
    const hintSetOnly =
      !hintWithNumber
        ? /^(.*\S)\s+\(([A-Za-z0-9]{2,6})\)$/u.exec(suppliedName)
        : null;
    const rawCardName =
      hintWithNumber?.[1] ?? hintSetOnly?.[1] ?? suppliedName;
    // Normalize typographic apostrophes and single-slash split cards ("Fire / Ice" -> "Fire // Ice").
    const cardName = rawCardName
      .replaceAll("\u2019", "'")
      .replaceAll("\u2018", "'")
      .replace(/\s+\/\s+/g, " // ")
      .trim();

    const setCode =
      hintWithNumber?.[2] ?? hintSetOnly?.[2] ?? trailingSetCode ?? null;
    const collectorNumber = hintWithNumber?.[3] ?? trailingCollector ?? null;
    const printingHint =
      setCode && collectorNumber
        ? { setCode, collectorNumber }
        : setCode
          ? { setCode }
          : null;

    const parsed = lineSchema.safeParse({
      line: index + 1,
      sourceText,
      quantity: match[1],
      section: lineSection,
      name: cardName,
      printingHint,
      ...(finishHint ? { finishHint } : {}),
    });
    if (!parsed.success)
      errors.push({
        line: index + 1,
        message: "Invalid card line, quantity or printing hint.",
      });
    else {
      lines.push(parsed.data);
      if (parsed.data.section === "main") seenMainCard = true;
    }
  }
  if (lines.length > 1000)
    throw new RangeError("Use at most 1,000 card lines.");
  return { lines, errors };
}

export function parseDeckIntake(
  text: string,
):
  | { status: "success"; lines: DeckTextLine[] }
  | { status: "fail"; errors: DeckTextError[] } {
  let result;
  try {
    result = readDeckIntake(text);
  } catch (error) {
    if (!(error instanceof RangeError)) throw error;
    return { status: "fail", errors: [{ line: 1, message: error.message }] };
  }
  const { lines, errors } = result;
  if (!lines.length && !errors.length)
    errors.push({ line: 1, message: "Paste at least one card line." });
  return errors.length
    ? { status: "fail", errors }
    : { status: "success", lines };
}
