import { describe, expect, it } from "bun:test";
import {
  manaSymbolUrl,
  normalizeManaSymbolToken,
} from "@spellwake/card-renderer";
import {
  markupToTipTapDoc,
  normalizeShorthandManaCost,
  tiptapDocToMarkup,
} from "../../custom-cards/rich-text-markup";

describe("normalizeManaSymbolToken & manaSymbolUrl", () => {
  it("resolves Phyrexian, dual/hybrid, 2-hybrid, colorless-hybrid, hybrid Phyrexian, and special symbols", () => {
    const tokens = [
      "{W/P}",
      "{U/P}",
      "{B/P}",
      "{R/P}",
      "{G/P}",
      "{C/P}",
      "{W/U}",
      "{U/B}",
      "{B/R}",
      "{R/G}",
      "{G/W}",
      "{W/B}",
      "{U/R}",
      "{B/G}",
      "{R/W}",
      "{G/U}",
      "{2/W}",
      "{2/U}",
      "{2/B}",
      "{2/R}",
      "{2/G}",
      "{C/W}",
      "{C/U}",
      "{C/B}",
      "{C/R}",
      "{C/G}",
      "{W/U/P}",
      "{G/U/P}",
      "{S}",
      "{E}",
      "{T}",
      "{Q}",
      "{X}",
      "{Y}",
      "{Z}",
      "{0}",
      "{20}",
      "{100}",
      "{1000000}",
      "{CHAOS}",
      "{PW}",
      "{TK}",
      "{A}",
    ];
    for (const token of tokens) {
      expect(normalizeManaSymbolToken(token)).toBe(token);
      expect(manaSymbolUrl(token)).toStartWith("https://svgs.scryfall.io/card-symbols/");
      expect(manaSymbolUrl(token)).toEndWith(".svg");
    }
  });

  it("normalizes lowercase and reversed hybrid / Phyrexian part orders", () => {
    expect(normalizeManaSymbolToken("{u/w}")).toBe("{W/U}");
    expect(normalizeManaSymbolToken("{g/r}")).toBe("{R/G}");
    expect(normalizeManaSymbolToken("{p/w}")).toBe("{W/P}");
    expect(normalizeManaSymbolToken("{w/2}")).toBe("{2/W}");
    expect(normalizeManaSymbolToken("{w/c}")).toBe("{C/W}");
    expect(normalizeManaSymbolToken("{u/w/p}")).toBe("{W/U/P}");
    expect(normalizeManaSymbolToken("{p/w/u}")).toBe("{W/U/P}");
    expect(normalizeManaSymbolToken("{g/r/p}")).toBe("{R/G/P}");
    expect(normalizeManaSymbolToken("{unknown}")).toBeNull();
  });
});

describe("TipTap symbol parsing & shorthand mana cost normalization", () => {
  it("converts Phyrexian, dual, and special symbols into manaSymbol nodes and round-trips", () => {
    const doc = markupToTipTapDoc(
      "Pay {2}{u/w}{p/b}{g/u/p}{s}: Add {C}{E}. {T}: Untap.",
    );
    const para = doc.content?.[0];
    const symbolTokens = (para?.content ?? [])
      .filter((n) => n.type === "manaSymbol")
      .map((n) => n.attrs?.token);
    expect(symbolTokens).toEqual([
      "{2}",
      "{W/U}",
      "{B/P}",
      "{G/U/P}",
      "{S}",
      "{C}",
      "{E}",
      "{T}",
    ]);
    expect(tiptapDocToMarkup(doc)).toBe(
      "Pay {2}{W/U}{B/P}{G/U/P}{S}: Add {C}{E}. {T}: Untap.",
    );
  });

  it("normalizes bare shorthand mana costs while preserving braced tokens", () => {
    expect(normalizeShorthandManaCost("2WU")).toBe("{2}{W}{U}");
    expect(normalizeShorthandManaCost("10gg")).toBe("{10}{G}{G}");
    expect(normalizeShorthandManaCost("{2}{u/w}{p/b}")).toBe("{2}{W/U}{B/P}");
    expect(normalizeShorthandManaCost("2{w/p}u")).toBe("{2}{W/P}{U}");
  });
});
