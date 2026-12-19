/**
 * Deck lists that arrive as files or links, turned into the plain text the
 * paste box takes. Every source then goes through the same reading, so a
 * file is read exactly as the same list pasted would be.
 */

/** The largest deck file read. Larger is refused before it is opened. */
export const MAX_DECK_FILE_BYTES = 1_000_000;
export const DECK_FILE_TYPES = [
  ".txt",
  ".dek",
  ".cod",
  ".dec",
  ".dck",
  ".mwdeck",
  ".csv",
] as const;

const ENTITY: Readonly<Record<string, string>> = {
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
};
/** XML text with its character references decoded. Unknown references are kept as written. */
function decodeXml(value: string): string {
  return value.replace(
    /&(#x[0-9a-f]+|#[0-9]+|[a-z]+);/gi,
    (whole, reference: string) => {
      if (reference.startsWith("#x") || reference.startsWith("#X")) {
        const code = Number.parseInt(reference.slice(2), 16);
        return Number.isFinite(code) && code <= 0x10ffff
          ? String.fromCodePoint(code)
          : whole;
      }
      if (reference.startsWith("#")) {
        const code = Number.parseInt(reference.slice(1), 10);
        return Number.isFinite(code) && code <= 0x10ffff
          ? String.fromCodePoint(code)
          : whole;
      }
      return ENTITY[reference.toLowerCase()] ?? whole;
    },
  );
}
/** The attributes of one XML start tag, by lower-case name. */
function attributes(tag: string): Map<string, string> {
  const found = new Map<string, string>();
  for (const match of tag.matchAll(
    /([A-Za-z_][\w.-]*)\s*=\s*("([^"]*)"|'([^']*)')/g,
  ))
    found.set(
      (match[1] ?? "").toLowerCase(),
      decodeXml(match[3] ?? match[4] ?? ""),
    );
  return found;
}
const tags = (text: string, name: string): string[] =>
  Array.from(text.matchAll(new RegExp(`<${name}\\b[^>]*>`, "gi")), (m) => m[0]);

/** A Magic Online deck: one `Cards` element per card, with its quantity and sideboard flag. */
export function textFromMtgoDeck(xml: string): string | null {
  const cleanXml = xml.replace(/^\uFEFF/, "");
  if (!/<Deck\b/i.test(cleanXml)) return null;
  const main: string[] = [];
  const side: string[] = [];
  for (const tag of tags(cleanXml, "Cards")) {
    const values = attributes(tag);
    const name = values.get("name")?.trim();
    const quantity = values.get("quantity")?.trim();
    if (!name || !quantity || !/^[1-9]\d*$/.test(quantity)) continue;
    (values.get("sideboard")?.toLowerCase() === "true" ? side : main).push(
      `${quantity} ${name}`,
    );
  }
  return [...main, ...(side.length ? ["", "Sideboard", ...side] : [])].join(
    "\n",
  );
}

/** A Cockatrice deck: `card` elements inside a main, side, or commander `zone`. */
export function textFromCockatriceDeck(xml: string): string | null {
  const cleanXml = xml.replace(/^\uFEFF/, "");
  if (!/<cockatrice_deck\b/i.test(cleanXml)) return null;
  const lines: string[] = [];
  for (const zone of cleanXml.matchAll(/<zone\b([^>]*)>([\s\S]*?)<\/zone>/gi)) {
    const zoneName = attributes(`<zone ${zone[1] ?? ""}>`)
      .get("name")
      ?.trim()
      .toLowerCase();
    const cards = tags(zone[2] ?? "", "card").flatMap((tag) => {
      const values = attributes(tag);
      const name = values.get("name")?.trim();
      const quantity = values.get("number")?.trim();
      return name && quantity && /^[1-9]\d*$/.test(quantity)
        ? [`${quantity} ${name}`]
        : [];
    });
    if (!cards.length) continue;
    // Tokens are not part of a deck.
    if (zoneName === "tokens") continue;
    if (zoneName === "side" || zoneName === "sideboard")
      lines.push("", "Sideboard");
    else if (zoneName === "commander") lines.push("", "Commander");
    else if (zoneName === "companion") lines.push("", "Companion");
    else if (
      zoneName === "maybe" ||
      zoneName === "maybeboard" ||
      zoneName === "considering"
    )
      lines.push("", "Considering");
    else if (lines.length) lines.push("", "Deck");
    lines.push(...cards);
  }
  return lines.join("\n").trim();
}

/** RFC-4180 CSV parser supporting quoted fields, `""` escapes, and embedded newlines. */
export function parseCsvRows(csv: string): string[][] {
  const rows: string[][] = [];
  let row: string[] = [];
  let field = "";
  let inQuotes = false;
  const src = csv.replace(/^\uFEFF/, "");
  for (let i = 0; i < src.length; i += 1) {
    const ch = src[i]!;
    if (inQuotes) {
      if (ch === '"') {
        if (src[i + 1] === '"') {
          field += '"';
          i += 1;
        } else {
          inQuotes = false;
        }
      } else {
        field += ch;
      }
      continue;
    }
    if (ch === '"') {
      inQuotes = true;
    } else if (ch === ",") {
      row.push(field.trim());
      field = "";
    } else if (ch === "\n") {
      row.push(field.trim());
      if (row.some((cell) => cell.length > 0)) rows.push(row);
      row = [];
      field = "";
    } else if (ch !== "\r") {
      field += ch;
    }
  }
  if (field.length > 0 || row.length > 0) {
    row.push(field.trim());
    if (row.some((cell) => cell.length > 0)) rows.push(row);
  }
  return rows;
}

/**
 * Standard MTG CSV deck exports (Moxfield, Archidekt, ManaBox, Deckbox, CubeCobra).
 * Detects header columns by name and emits standard Spellwake deck text.
 */
export function textFromDeckCsv(csv: string): string | null {
  const rows = parseCsvRows(csv);
  if (rows.length < 2) return null;
  const header = rows[0]!.map((col) =>
    col.toLowerCase().replace(/[^a-z0-9]+/g, ""),
  );
  const findCol = (names: readonly string[]): number =>
    header.findIndex((col) => names.includes(col));

  const nameIdx = findCol(["name", "cardname", "card"]);
  if (nameIdx < 0) return null;
  const flavorIdx = findCol(["flavorname", "printedname"]);
  const qtyIdx = findCol(["count", "quantity", "qty", "amount"]);
  const setIdx = findCol(["edition", "setcode", "set"]);
  const numIdx = findCol(["collectornumber", "cardnumber", "number"]);
  const foilIdx = findCol(["foil", "finish", "printing"]);
  const sectionIdx = findCol(["section", "board", "zone", "category", "categories"]);
  const maybeboardIdx = findCol(["maybeboard"]);

  const buckets: Record<string, string[]> = {
    Commander: [],
    Companion: [],
    Deck: [],
    Sideboard: [],
    Considering: [],
  };

  for (const cells of rows.slice(1)) {
    const rawName = cells[nameIdx]?.trim() ?? "";
    const flavorName = flavorIdx >= 0 ? (cells[flavorIdx]?.trim() ?? "") : "";
    const setCode = setIdx >= 0 ? (cells[setIdx]?.trim() ?? "") : "";
    const collector = numIdx >= 0 ? (cells[numIdx]?.trim() ?? "") : "";
    // Prefer flavorName when no printing hint is present (or when Name is blank)
    // so alternate-name printings resolve to the exact alternate printing.
    const name =
      (!setCode || !collector) && flavorName ? flavorName : rawName || flavorName;
    if (!name) continue;
    const rawQty = qtyIdx >= 0 ? (cells[qtyIdx]?.trim() ?? "1") : "1";
    const qty = /^[1-9]\d*$/.test(rawQty) ? rawQty : "1";
    const rawFoil = foilIdx >= 0 ? (cells[foilIdx]?.trim().toLowerCase() ?? "") : "";
    const foilFlag = rawFoil.includes("etch")
      ? " *E*"
      : rawFoil === "foil" || rawFoil === "true" || rawFoil === "yes" || rawFoil === "1"
        ? " *F*"
        : "";
    const hint =
      setCode && collector
        ? ` (${setCode.toUpperCase()}) ${collector}`
        : setCode
          ? ` (${setCode.toUpperCase()})`
          : "";
    const line = `${qty} ${name}${hint}${foilFlag}`;

    const rawSec =
      sectionIdx >= 0 ? (cells[sectionIdx]?.trim().toLowerCase() ?? "") : "";
    const isMaybeboard =
      maybeboardIdx >= 0 &&
      (cells[maybeboardIdx]?.trim().toLowerCase() ?? "") === "true";
    if (rawSec.includes("commander")) buckets.Commander!.push(line);
    else if (rawSec.includes("companion")) buckets.Companion!.push(line);
    else if (isMaybeboard || rawSec.includes("maybe") || rawSec.includes("consider"))
      buckets.Considering!.push(line);
    else if (rawSec.includes("side")) buckets.Sideboard!.push(line);
    else buckets.Deck!.push(line);
  }

  const out: string[] = [];
  for (const [heading, items] of Object.entries(buckets)) {
    if (!items.length) continue;
    if (out.length) out.push("");
    out.push(heading, ...items);
  }
  return out.length ? out.join("\n") : null;
}

export type DeckFileReading =
  | { status: "read"; text: string }
  /** Not a supported deck file, or one that is not what its name says. */
  | { status: "unsupported" };

/** The list a deck file holds, as the paste box would take it. */
export function deckTextFromFile(
  fileName: string,
  contents: string,
): DeckFileReading {
  const extension = /\.[^.]+$/.exec(fileName.toLowerCase())?.[0];
  const text =
    extension === ".txt" ||
    extension === ".dec" ||
    extension === ".dck" ||
    extension === ".mwdeck"
      ? contents
      : extension === ".dek"
        ? textFromMtgoDeck(contents)
        : extension === ".cod"
          ? textFromCockatriceDeck(contents)
          : extension === ".csv"
            ? textFromDeckCsv(contents)
            : null;
  return text === null ? { status: "unsupported" } : { status: "read", text };
}

/** Prepends `https://` when a bare Moxfield/Archidekt URL omits the scheme. */
export function normalizeDeckLink(value: string): string {
  const trimmed = value.trim();
  if (!trimmed) return "";
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(trimmed)) return trimmed;
  return `https://${trimmed}`;
}

/**
 * Whether an address is a public Moxfield or Archidekt deck. Anything else is
 * refused before anything is fetched.
 */
export function isDeckLink(value: string): boolean {
  try {
    const url = new URL(normalizeDeckLink(value));
    if (
      url.protocol !== "https:" ||
      url.username ||
      url.password ||
      url.port !== ""
    )
      return false;
    const host = url.hostname.toLowerCase().replace(/^www\./, "");
    const path = url.pathname.split("/").filter(Boolean);
    if (host === "moxfield.com") {
      return (
        path.length === 2 &&
        path[0] === "decks" &&
        /^[A-Za-z0-9_-]{1,64}$/.test(path[1] ?? "")
      );
    }
    if (host === "archidekt.com") {
      return (
        (path.length === 2 || path.length === 3) &&
        path[0] === "decks" &&
        /^\d{1,18}$/.test(path[1] ?? "")
      );
    }
    return false;
  } catch {
    return false;
  }
}

const CUBECOBRA_SECTIONS = new Set([
  "list",
  "overview",
  "playtest",
  "analysis",
  "blog",
  "records",
]);

/** Prepends `https://` when a bare Cube Cobra URL omits the scheme. */
export const normalizeCubeLink = normalizeDeckLink;

/**
 * Whether an address is a public Cube Cobra cube link. Anything else is refused
 * before anything is fetched.
 */
export function isCubeLink(value: string): boolean {
  try {
    const url = new URL(normalizeCubeLink(value));
    if (
      url.protocol !== "https:" ||
      url.username ||
      url.password ||
      url.port !== ""
    ) {
      return false;
    }
    const host = url.hostname.toLowerCase().replace(/^www\./, "");
    if (host !== "cubecobra.com") return false;
    const path = url.pathname.split("/").filter(Boolean);
    const cubeId =
      path.length === 2 && path[0] === "c"
        ? path[1]
        : path.length === 3 &&
            path[0] === "cube" &&
            CUBECOBRA_SECTIONS.has((path[1] ?? "").toLowerCase())
          ? path[2]
          : null;
    return cubeId !== null && /^[A-Za-z0-9_-]{1,64}$/.test(cubeId ?? "");
  } catch {
    return false;
  }
}
