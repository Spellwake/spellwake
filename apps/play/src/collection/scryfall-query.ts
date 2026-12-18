import type { CardColor, OwnedCard, OwnedPrinting, Rarity } from "./card-sources";
import { isFoilFinish } from "../cosmetics/card-foils";

type CmpOp = "=" | "!=" | "<" | "<=" | ">" | ">=" | ":";

type Expr =
  | { kind: "and"; items: Expr[] }
  | { kind: "or"; items: Expr[] }
  | { kind: "not"; inner: Expr }
  | { kind: "term"; field: string | null; op: CmpOp; value: string };

type Token =
  | { kind: "lparen" }
  | { kind: "rparen" }
  | { kind: "or" }
  | { kind: "not" }
  | { kind: "atom"; field: string | null; op: CmpOp; value: string };

const RARITY_RANK: Record<Rarity, number> = {
  common: 0,
  uncommon: 1,
  rare: 2,
  mythic: 3,
  special: 4,
  bonus: 5,
};

const COLOR_MAP: Record<string, CardColor> = {
  w: "W",
  u: "U",
  b: "B",
  r: "R",
  g: "G",
};

function parseRarity(raw: string): Rarity | null {
  switch (raw.trim().toLowerCase()) {
    case "c":
    case "common":
      return "common";
    case "u":
    case "uncommon":
      return "uncommon";
    case "r":
    case "rare":
      return "rare";
    case "m":
    case "mythic":
      return "mythic";
    case "s":
    case "special":
      return "special";
    case "b":
    case "bonus":
      return "bonus";
    default:
      return null;
  }
}

function tokenize(input: string): Token[] {
  const tokens: Token[] = [];
  let i = 0;
  const n = input.length;

  const readDoubleQuoted = (): string => {
    i += 1; // skip opening "
    let out = "";
    while (i < n && input[i] !== '"') {
      if (input[i] === "\\" && i + 1 < n) {
        out += input[i + 1]!;
        i += 2;
      } else {
        out += input[i]!;
        i += 1;
      }
    }
    if (i < n && input[i] === '"') i += 1;
    return out;
  };

  while (i < n) {
    while (i < n && /\s/.test(input[i]!)) i += 1;
    if (i >= n) break;

    const ch = input[i]!;
    if (ch === "(") {
      tokens.push({ kind: "lparen" });
      i += 1;
      continue;
    }
    if (ch === ")") {
      tokens.push({ kind: "rparen" });
      i += 1;
      continue;
    }
    if (ch === "-" && i + 1 < n && !/\s/.test(input[i + 1]!)) {
      tokens.push({ kind: "not" });
      i += 1;
      continue;
    }
    if (ch === '"') {
      const value = readDoubleQuoted();
      tokens.push({ kind: "atom", field: null, op: ":", value });
      continue;
    }

    // Bare words preserve apostrophes (e.g. Gaea's, Thassa's, Urza's).
    const start = i;
    while (i < n && !/[\s()"=:<>!]/.test(input[i]!)) i += 1;
    const head = input.slice(start, i);

    if (head.toUpperCase() === "OR" && (i >= n || /[\s()]/.test(input[i]!))) {
      tokens.push({ kind: "or" });
      continue;
    }

    // Check for operator immediately following field name.
    let op: CmpOp | null = null;
    if (i < n) {
      const two = input.slice(i, i + 2);
      if (two === "<=" || two === ">=" || two === "!=") {
        op = two;
        i += 2;
      } else if (
        input[i] === ":" ||
        input[i] === "=" ||
        input[i] === "<" ||
        input[i] === ">"
      ) {
        op = input[i] as CmpOp;
        i += 1;
      }
    }

    if (op !== null && head.length > 0) {
      let value = "";
      if (i < n && input[i] === '"') {
        value = readDoubleQuoted();
      } else {
        const valStart = i;
        while (i < n && !/[\s()]/.test(input[i]!)) i += 1;
        value = input.slice(valStart, i);
      }
      tokens.push({
        kind: "atom",
        field: head.toLowerCase(),
        op,
        value,
      });
    } else if (head.length > 0) {
      tokens.push({ kind: "atom", field: null, op: ":", value: head });
    } else {
      i += 1;
    }
  }
  return tokens;
}

/** Parse a Scryfall-style search string into an AST. Returns null for empty queries. */
export function parseScryfallQuery(input: string): Expr | null {
  const tokens = tokenize(input.trim());
  if (tokens.length === 0) return null;
  let pos = 0;

  const parseOr = (stopAtRparen: boolean): Expr | null => {
    const items: Expr[] = [];
    while (pos < tokens.length) {
      if (stopAtRparen && tokens[pos]?.kind === "rparen") break;
      if (tokens[pos]?.kind === "or") {
        pos += 1;
        continue;
      }
      if (!stopAtRparen && tokens[pos]?.kind === "rparen") {
        pos += 1; // skip stray unmatched ')' without dropping remaining terms
        continue;
      }
      const next = parseAnd(stopAtRparen);
      if (next) items.push(next);
      if (tokens[pos]?.kind === "or") {
        pos += 1;
        continue;
      }
      if (stopAtRparen && tokens[pos]?.kind === "rparen") break;
      if (!next && pos < tokens.length) pos += 1;
    }
    if (items.length === 0) return null;
    return items.length === 1 ? items[0]! : { kind: "or", items };
  };

  const parseAnd = (stopAtRparen: boolean): Expr | null => {
    const items: Expr[] = [];
    while (pos < tokens.length) {
      const tok = tokens[pos]!;
      if (tok.kind === "or") break;
      if (tok.kind === "rparen") {
        if (stopAtRparen) break;
        pos += 1; // ignore stray unmatched ')'
        continue;
      }
      const next = parseUnary();
      if (next) items.push(next);
    }
    if (items.length === 0) return null;
    return items.length === 1 ? items[0]! : { kind: "and", items };
  };

  const parseUnary = (): Expr | null => {
    if (pos >= tokens.length) return null;
    if (tokens[pos]?.kind === "not") {
      pos += 1;
      const inner = parseUnary();
      return inner ? { kind: "not", inner } : null;
    }
    if (tokens[pos]?.kind === "lparen") {
      pos += 1;
      const inner = parseOr(true);
      if (pos < tokens.length && tokens[pos]?.kind === "rparen") pos += 1;
      return inner;
    }
    const tok = tokens[pos]!;
    if (tok.kind === "atom") {
      pos += 1;
      return { kind: "term", field: tok.field, op: tok.op, value: tok.value };
    }
    return null;
  };

  return parseOr(false);
}

function compareNumber(actual: number, op: CmpOp, target: number): boolean {
  switch (op) {
    case "=":
    case ":":
      return actual === target;
    case "!=":
      return actual !== target;
    case "<":
      return actual < target;
    case "<=":
      return actual <= target;
    case ">":
      return actual > target;
    case ">=":
      return actual >= target;
  }
}

function parseFiniteNumber(raw: string | null | undefined): number | null {
  if (raw == null) return null;
  const trimmed = raw.trim();
  if (trimmed === "") return null;
  const parsed = Number(trimmed);
  return Number.isFinite(parsed) ? parsed : null;
}

function matchColorSet(
  actual: readonly CardColor[] | null,
  op: CmpOp,
  raw: string,
): boolean {
  if (actual === null) return false;
  const v = raw.trim().toLowerCase();
  if (v === "") return false;
  if (v === "c" || v === "colorless") {
    if (op === ":" || op === "=" || op === "<=") return actual.length === 0;
    if (op === "!=") return actual.length > 0;
    return false;
  }
  if (v === "m" || v === "multicolor") {
    if (op === ":" || op === "=" || op === ">=") return actual.length >= 2;
    if (op === "!=") return actual.length < 2;
    return false;
  }
  const wanted: CardColor[] = [];
  for (const ch of v) {
    const color = COLOR_MAP[ch];
    if (!color) return false;
    if (!wanted.includes(color)) wanted.push(color);
  }
  const hasAllWanted = wanted.every((c) => actual.includes(c));
  const subsetOfWanted = actual.every((c) => wanted.includes(c));
  switch (op) {
    case "=":
      return hasAllWanted && subsetOfWanted;
    case "!=":
      return !(hasAllWanted && subsetOfWanted);
    case "<=":
      return subsetOfWanted;
    case "<":
      return subsetOfWanted && actual.length < wanted.length;
    case ">=":
    case ":":
      return hasAllWanted;
    case ">":
      return hasAllWanted && actual.length > wanted.length;
  }
}

function applyEqualityOp(matched: boolean, op: CmpOp): boolean {
  if (op === "!=") return !matched;
  if (op === ":" || op === "=") return matched;
  return false;
}

function searchableTreatmentText(finish: string): string {
  const parts = finish
    .split("·")
    .map((part) => part.trim().toLowerCase())
    .filter((part) => part.length > 0 && part !== "nonfoil" && part !== "non-foil");
  if (parts.some((p) => p.includes("borderless"))) {
    parts.push("full art", "fullart");
  }
  return parts.join(" ");
}

function evaluateTerm(
  card: OwnedCard,
  printing: OwnedPrinting,
  field: string | null,
  op: CmpOp,
  value: string,
): boolean {
  const needle = value.trim().toLowerCase();
  if (field === null) {
    if (!needle) return true;
    return [
      card.name,
      printing.flavorName ?? "",
      card.type ?? "",
      card.rules ?? "",
      printing.setName,
      printing.setCode ?? "",
      searchableTreatmentText(printing.finish),
    ].some((text) => text.toLowerCase().includes(needle));
  }

  switch (field) {
    case "c":
    case "color":
      return matchColorSet(card.colors, op, needle);
    case "id":
    case "identity":
      return matchColorSet(
        card.identity,
        op === ":" && needle !== "m" && needle !== "multicolor" ? "<=" : op,
        needle,
      );
    case "t":
    case "type": {
      if (!needle) return false;
      const matched = card.type !== null && card.type.toLowerCase().includes(needle);
      return applyEqualityOp(matched, op);
    }
    case "o":
    case "oracle": {
      if (!needle) return false;
      const matched = card.rules !== null && card.rules.toLowerCase().includes(needle);
      return applyEqualityOp(matched, op);
    }
    case "mv":
    case "cmc": {
      const target = parseFiniteNumber(needle);
      if (target === null || card.manaValue === null) return false;
      return compareNumber(card.manaValue, op, target);
    }
    case "pow":
    case "power": {
      const target = parseFiniteNumber(needle);
      const actual = parseFiniteNumber(card.power);
      if (target === null || actual === null) return false;
      return compareNumber(actual, op, target);
    }
    case "tou":
    case "toughness": {
      const target = parseFiniteNumber(needle);
      const actual = parseFiniteNumber(card.toughness);
      if (target === null || actual === null) return false;
      return compareNumber(actual, op, target);
    }
    case "r":
    case "rarity": {
      const target = parseRarity(needle);
      if (!target || printing.rarity === null) return false;
      return compareNumber(RARITY_RANK[printing.rarity], op, RARITY_RANK[target]);
    }
    case "s":
    case "e":
    case "set": {
      if (!needle) return false;
      const matched =
        (printing.setCode !== null &&
          printing.setCode.toLowerCase() === needle) ||
        printing.setName.toLowerCase() === needle;
      return applyEqualityOp(matched, op);
    }
    case "f":
    case "format": {
      if (!needle) return false;
      const status = card.legality?.[needle];
      const matched = status === "legal" || status === "restricted";
      return applyEqualityOp(matched, op);
    }
    case "is": {
      if (needle === "gamechanger" || needle === "gc") {
        return applyEqualityOp(card.isGameChanger === true, op);
      }
      if (needle === "ub" || needle === "universesbeyond") {
        const isUb =
          (printing.isUniversesBeyond ?? card.isUniversesBeyond) === true;
        return applyEqualityOp(isUb, op);
      }
      if (needle === "foil") {
        return applyEqualityOp(isFoilFinish(printing.finish), op);
      }
      if (needle === "nonfoil" || needle === "non-foil") {
        return applyEqualityOp(!isFoilFinish(printing.finish), op);
      }
      if (
        needle === "borderless" ||
        needle === "fullart" ||
        needle === "full" ||
        needle === "etched" ||
        needle === "extended" ||
        needle === "extendedart" ||
        needle === "showcase" ||
        needle === "retro"
      ) {
        const treatment = searchableTreatmentText(printing.finish);
        const token =
          needle === "full" || needle === "fullart"
            ? "borderless"
            : needle === "extendedart"
              ? "extended"
              : needle;
        return applyEqualityOp(treatment.includes(token), op);
      }
      return false;
    }
    default:
      return [
        card.name,
        printing.flavorName ?? "",
        card.type ?? "",
        card.rules ?? "",
      ].some((text) =>
        text.toLowerCase().includes(`${field}${op}${needle}`),
      );
  }
}

function evaluateExpr(
  expr: Expr,
  card: OwnedCard,
  printing: OwnedPrinting,
): boolean {
  switch (expr.kind) {
    case "and":
      return expr.items.every((item) => evaluateExpr(item, card, printing));
    case "or":
      return expr.items.some((item) => evaluateExpr(item, card, printing));
    case "not":
      return !evaluateExpr(expr.inner, card, printing);
    case "term":
      return evaluateTerm(card, printing, expr.field, expr.op, expr.value);
  }
}

/** Evaluate a parsed Scryfall AST against a card and candidate printing. */
export function matchesScryfallQuery(
  expr: Expr | null,
  card: OwnedCard,
  printing: OwnedPrinting,
): boolean {
  if (!expr) return true;
  return evaluateExpr(expr, card, printing);
}
