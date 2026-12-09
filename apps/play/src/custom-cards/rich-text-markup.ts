import type { JSONContent } from "@tiptap/core";
import { normalizeManaSymbolToken } from "@spellwake/card-renderer";

export function splitSymbolsToJson(
  text: string,
  marks: Array<{ type: string }>,
): JSONContent[] {
  const out: JSONContent[] = [];
  const regex = /(\{[^}]+\})/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(text)) !== null) {
    if (match.index > lastIndex) {
      out.push({
        type: "text",
        text: text.slice(lastIndex, match.index),
        ...(marks.length > 0 ? { marks } : {}),
      });
    }
    const canonical = normalizeManaSymbolToken(match[1] ?? "");
    if (canonical) {
      out.push({ type: "manaSymbol", attrs: { token: canonical } });
    } else {
      out.push({
        type: "text",
        text: match[1] ?? "",
        ...(marks.length > 0 ? { marks } : {}),
      });
    }
    lastIndex = match.index + match[0].length;
  }
  if (lastIndex < text.length) {
    out.push({
      type: "text",
      text: text.slice(lastIndex),
      ...(marks.length > 0 ? { marks } : {}),
    });
  }
  return out;
}

function lineToInlineJson(line: string): JSONContent[] {
  const out: JSONContent[] = [];
  const regex =
    /\*\*\*([^*\n]+?)\*\*\*|\*\*([^*\n]+?)\*\*|\*(?!\/)([^*\n]+?)(?<!\/)\*/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(line)) !== null) {
    if (match.index > lastIndex) {
      out.push(...splitSymbolsToJson(line.slice(lastIndex, match.index), []));
    }
    if (match[1] !== undefined) {
      out.push(
        ...splitSymbolsToJson(match[1], [{ type: "bold" }, { type: "italic" }]),
      );
    } else if (match[2] !== undefined) {
      out.push(...splitSymbolsToJson(match[2], [{ type: "bold" }]));
    } else if (match[3] !== undefined) {
      out.push(...splitSymbolsToJson(match[3], [{ type: "italic" }]));
    }
    lastIndex = match.index + match[0].length;
  }
  if (lastIndex < line.length) {
    out.push(...splitSymbolsToJson(line.slice(lastIndex), []));
  }
  return out;
}

export function markupToTipTapDoc(markup: string): JSONContent {
  if (!markup) {
    return { type: "doc", content: [{ type: "paragraph" }] };
  }
  const lines = markup.split(/\r?\n/);
  const content: JSONContent[] = [];
  let pendingBullets: JSONContent[] = [];

  const flushBullets = () => {
    if (pendingBullets.length > 0) {
      content.push({ type: "bulletList", content: pendingBullets });
      pendingBullets = [];
    }
  };

  for (const line of lines) {
    if (line.trim() === "---") {
      flushBullets();
      content.push({ type: "horizontalRule" });
    } else if (line.startsWith("• ")) {
      const inner = lineToInlineJson(line.slice(2));
      pendingBullets.push({
        type: "listItem",
        content: [
          inner.length > 0
            ? { type: "paragraph", content: inner }
            : { type: "paragraph" },
        ],
      });
    } else {
      flushBullets();
      const inner = lineToInlineJson(line);
      content.push(
        inner.length > 0
          ? { type: "paragraph", content: inner }
          : { type: "paragraph" },
      );
    }
  }
  flushBullets();

  return {
    type: "doc",
    content: content.length > 0 ? content : [{ type: "paragraph" }],
  };
}

function inlineNodesToMarkup(nodes: JSONContent[] | undefined): string {
  if (!nodes || nodes.length === 0) return "";
  let out = "";
  for (const node of nodes) {
    if (node.type === "manaSymbol") {
      out += String(node.attrs?.token ?? "");
    } else if (node.type === "hardBreak") {
      out += "\n";
    } else if (node.type === "text" && typeof node.text === "string") {
      const hasBold = Boolean(node.marks?.some((m) => m.type === "bold"));
      const hasItalic = Boolean(node.marks?.some((m) => m.type === "italic"));
      if (hasBold && hasItalic) out += `***${node.text}***`;
      else if (hasBold) out += `**${node.text}**`;
      else if (hasItalic) out += `*${node.text}*`;
      else out += node.text;
    }
  }
  return out;
}

export function tiptapDocToMarkup(doc: JSONContent): string {
  const blocks = doc.content ?? [];
  const lines: string[] = [];
  for (const block of blocks) {
    if (block.type === "horizontalRule") {
      lines.push("---");
    } else if (block.type === "paragraph") {
      lines.push(inlineNodesToMarkup(block.content));
    } else if (block.type === "bulletList") {
      for (const item of block.content ?? []) {
        const para = item.content?.[0];
        lines.push(`• ${inlineNodesToMarkup(para?.content)}`);
      }
    }
  }
  return lines.join("\n");
}

/**
 * Strips rich inline styling markers (*italic*, **bold**, ***both***) and
 * visual divider lines (---) before sending oracle text to the Rust rules engine.
 */
export function stripCardRichMarkup(text: string): string {
  return text
    .split(/\r?\n/)
    .filter((line) => line.trim() !== "---")
    .join("\n")
    .replace(
      /\*\*\*([^*\n]+?)\*\*\*|\*\*([^*\n]+?)\*\*|\*(?!\/)([^*\n]+?)(?<!\/)\*/g,
      (_, a?: string, b?: string, c?: string) => a ?? b ?? c ?? "",
    );
}

/**
 * Converts bare mana shorthand outside `{...}` (e.g. `2WU` -> `{2}{W}{U}`,
 * `10GG` -> `{10}{G}{G}`) while normalizing any `{...}` tokens to canonical
 * Scryfall form. Returns the original string if any bare segment is invalid.
 */
export function normalizeShorthandManaCost(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "";

  const out: string[] = [];
  const segmentRe = /(\{[^}]+\})|([^{}]+)/g;
  let match: RegExpExecArray | null;
  while ((match = segmentRe.exec(trimmed)) !== null) {
    if (match[1]) {
      const canonical = normalizeManaSymbolToken(match[1]);
      out.push(canonical ?? match[1].toUpperCase());
    } else if (match[2]) {
      const bare = match[2].replace(/\s+/g, "");
      if (!bare) continue;
      const tokenRe = /(\d+|[WUBRGCXSXYZwubrgcxsxyz])/g;
      let consumed = 0;
      let sub: RegExpExecArray | null;
      while ((sub = tokenRe.exec(bare)) !== null) {
        if (sub.index !== consumed) return trimmed;
        const canonical = normalizeManaSymbolToken(sub[1] ?? "");
        if (!canonical) return trimmed;
        out.push(canonical);
        consumed = sub.index + sub[0].length;
      }
      if (consumed !== bare.length) return trimmed;
    }
  }
  return out.join("");
}

export function manaCostToTipTapDoc(value: string): JSONContent {
  const singleLine = value.replace(/\r?\n/g, "");
  if (!singleLine) {
    return { type: "doc", content: [{ type: "paragraph" }] };
  }
  const inner = splitSymbolsToJson(singleLine, []);
  return {
    type: "doc",
    content: [
      inner.length > 0
        ? { type: "paragraph", content: inner }
        : { type: "paragraph" },
    ],
  };
}

/**
 * Normalizes spaced separator dashes (` - `, ` -- `, ` – `, etc. or line-ending ` -`)
 * into Magic's canonical em-dash (`—`), while preserving `-1/-1`, `-2:`, `LEVEL 3-7`,
 * and hyphenated words like `non-Elf`.
 */
export function normalizeOracleDashes(text: string): string {
  return text
    .replace(/([ \t]+)(?:--|[\u2012\u2013\u2015\u2212-])([ \t]+)/g, " \u2014 ")
    .replace(/([ \t]+)(?:--|[\u2012\u2013\u2015\u2212-])$/gm, " \u2014");
}
