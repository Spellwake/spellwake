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
const sections: Record<string, (typeof DECK_TEXT_SECTIONS)[number]> = {
  deck: "main",
  main: "main",
  mainboard: "main",
  "main deck": "main",
  sideboard: "sideboard",
  commander: "commander",
  companion: "companion",
  considering: "considering",
  maybeboard: "considering",
};
const lineSchema = z.strictObject({
  line: z.number().int().positive(),
  name: cardSummarySchema.shape.name,
  quantity: deckEntrySchema.shape.quantity,
  section: z.enum(DECK_TEXT_SECTIONS),
  sourceText: z.string().max(2000),
  printingHint: namedPrintingQuerySchema.omit({ name: true }).nullable(),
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
  for (const [index, rawSourceText] of text.split(/\r?\n/).entries()) {
    const sourceText = index === 0 ? rawSourceText.replace(/^\uFEFF/, "") : rawSourceText;
    const trimmed = sourceText.trim();
    if (!trimmed) {
      skipAboutBlock = false;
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
    // ("// Sideboard", "// Commander", "SIDEBOARD:", "Sideboard (15)", "Mainboard (60)").
    const headerCandidate = trimmed
      .replace(/^\/\/\s*/, "")
      .replace(/^#\s*/, "")
      .replace(/:$/, "")
      .replace(/\s*\(\d+\)\s*$/, "")
      .trim()
      .toLowerCase();
    const next = Object.hasOwn(sections, headerCandidate)
      ? sections[headerCandidate]
      : undefined;
    if (next) {
      section = next;
      continue;
    }
    // Ignore standalone comment lines ("// Ramp", "# Notes").
    if (trimmed.startsWith("//") || trimmed.startsWith("#")) {
      continue;
    }

    // Support MTGO "SB: 2 Flusterstorm" inline sideboard prefix.
    let lineSection = section;
    let body = trimmed;
    const sbPrefix = /^SB:\s*(.+)$/i.exec(body);
    if (sbPrefix) {
      lineSection = "sideboard";
      body = (sbPrefix[1] ?? "").trim();
    }

    const match = /^(\d+)(?:x)?\s+(.+)$/i.exec(body);
    if (!match) {
      errors.push({
        line: index + 1,
        message:
          "Use a quantity and card name, or a supported section heading.",
      });
      continue;
    }
    let suppliedName = (match[2] ?? "").trim();

    // Strip optional leading MTGO/TappedOut bracketed set prefix ("4 [MH2] Ragavan, Nimble Pilferer").
    suppliedName = suppliedName.replace(/^\[[A-Za-z0-9]{2,8}\]\s+/, "").trim();

    // Strip trailing Archidekt color/tag annotations (^Have,#37d67a^), foil/etched/commander
    // markers (*F*, *E*, *Foil*, *Etched*, *CMDR*, *f-etch*), inline TappedOut #tags (#Ramp,
    // #!Commander), and inline category tags ([Commander{top}], [Sideboard], [Maybeboard], [Ramp])
    // in any trailing order.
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
      const nextFoil = suppliedName
        .replace(/\s+\*(?:F|E|Foil|Etched|f-etch)\*$/i, "")
        .trim();
      if (nextFoil !== suppliedName) {
        suppliedName = nextFoil;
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
      const bracketTag = /\s*\[([^\]]+)\]\s*$/.exec(suppliedName);
      if (bracketTag) {
        const tags = (bracketTag[1] ?? "")
          .split(",")
          .map((tag) => tag.replace(/\{[^}]*\}/g, "").trim().toLowerCase());
        if (tags.includes("commander")) lineSection = "commander";
        else if (tags.includes("companion")) lineSection = "companion";
        else if (tags.includes("sideboard")) lineSection = "sideboard";
        else if (tags.includes("maybeboard") || tags.includes("considering"))
          lineSection = "considering";
        suppliedName = suppliedName.slice(0, bracketTag.index).trim();
        stripped = true;
      }
    }

    // Match "(SET) 123" (Moxfield/Archidekt/Arena, including promo/slash collector numbers)
    // OR "(SET)" without collector number.
    const hintWithNumber =
      /^(.*\S)\s+\(([A-Za-z0-9]{1,16})\)\s+(\S{1,128})$/u.exec(suppliedName);
    const hintSetOnly =
      !hintWithNumber
        ? /^(.*\S)\s+\(([A-Za-z0-9]{1,16})\)$/u.exec(suppliedName)
        : null;
    const cardName =
      hintWithNumber?.[1] ?? hintSetOnly?.[1] ?? suppliedName;
    const printingHint = hintWithNumber
      ? { setCode: hintWithNumber[2]!, collectorNumber: hintWithNumber[3]! }
      : null;

    const parsed = lineSchema.safeParse({
      line: index + 1,
      sourceText,
      quantity: match[1],
      section: lineSection,
      name: cardName,
      printingHint,
    });
    if (!parsed.success)
      errors.push({
        line: index + 1,
        message: "Invalid card line, quantity or printing hint.",
      });
    else lines.push(parsed.data);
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
