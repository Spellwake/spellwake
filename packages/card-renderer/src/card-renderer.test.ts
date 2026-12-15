import { describe, expect, test } from "bun:test";
import {
  CARD_HEIGHT,
  CARD_WIDTH,
  MEASURED_FRAME_GEOMETRY,
  SCRYFALL_SYMBOL_URLS,
  clearManaSymbolSvgCache,
  extractManaSymbolTokens,
  lookupManaSymbolSvg,
  manaSymbolUrl,
  registerManaSymbolSvg,
  renderCardFrameSvg,
  resolveCardFrameSpec,
  type CardFaceFrameInput,
} from "./index";

describe("@spellwake/card-renderer standalone contract", () => {
  test("maps plain JSON CardFaceFrameInput to declarative spec and 1062x1482 SVG with zero UI dependencies", () => {
    const input: CardFaceFrameInput = {
      kind: "card_face",
      layout: "normal",
      rarity: "mythic",
      face: {
        name: "Serra Ascendant",
        manaCost: "{W}",
        typeLine: "Creature \u2014 Human Monk",
        oracleText: "Lifelink\nAs long as you have 30 or more life, this creature gets +5/+5 and has flying.",
        power: "1",
        toughness: "1",
        artist: "Eric Deschamps",
      },
    };
    const spec = resolveCardFrameSpec(input);
    expect(spec.layout).toBe("normal");
    expect(spec.layers[0]).toEqual({ kind: "image", asset: "modern/base/W.webp" });

    const svg = renderCardFrameSvg({
      ...input,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: spec.geometry,
    });
    expect(svg).toContain(`viewBox="0 0 ${CARD_WIDTH} ${CARD_HEIGHT}"`);
    expect(svg).toContain("Serra Ascendant");
    expect(svg).toContain(">1/1<");
  });

  test("exposes pixel-measured geometry and full Scryfall mana symbol URL table including {½} and {∞}", () => {
    expect(MEASURED_FRAME_GEOMETRY.leveler.bands).toHaveLength(2);
    expect(MEASURED_FRAME_GEOMETRY.prototype.ptCenter).toHaveLength(2);
    expect(Object.keys(SCRYFALL_SYMBOL_URLS)).toHaveLength(84);
    expect(manaSymbolUrl("{½}")).toBe("https://svgs.scryfall.io/card-symbols/HALF.svg");
    expect(manaSymbolUrl("{∞}")).toBe("https://svgs.scryfall.io/card-symbols/INFINITY.svg");
  });

  test("renders 5-pointed star SVG polygons for variable * P/T values across layouts", () => {
    const input: CardFaceFrameInput = {
      kind: "card_face",
      layout: "normal",
      frameStyle: "future_sight",
      rarity: "rare",
      face: {
        name: "Lhurgoyf Specimen",
        manaCost: "{1}{G}",
        typeLine: "Creature \u2014 Lhurgoyf",
        oracleText: "Power equals card types in graveyards.",
        power: "*",
        toughness: "1+*",
      },
    };
    const spec = resolveCardFrameSpec(input);
    const svg = renderCardFrameSvg({
      ...input,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: spec.geometry,
    });
    expect(svg.match(/<polygon points="/g)?.length ?? 0).toBeGreaterThanOrEqual(2);
    expect(svg).toContain(">/1+<");
  });

  test("normalizes spaced hyphens, double hyphens, and en dashes to printed em dashes while preserving negatives and hyphenated words", () => {
    const input: CardFaceFrameInput = {
      kind: "card_face",
      layout: "case",
      rarity: "rare",
      frameAccent: "auto",
      face: {
        name: "Case of the Spaced Dash",
        manaCost: "{1}{W}",
        typeLine: "Enchantment — Case",
        oracleText:
          "Target non-Elf creature gets -1/-1 until end of turn.\nTo solve - You control three creatures.\nSolved -- Draw a card.",
        power: null,
        toughness: null,
        loyalty: null,
      },
    };
    const spec = resolveCardFrameSpec(input);
    const svg = renderCardFrameSvg({
      ...input,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: spec.geometry,
    });
    expect(svg).toContain("To solve \u2014");
    expect(svg).toContain("Solved \u2014");
    expect(svg).toContain("non-Elf");
    expect(svg).toContain("-1/-1");
  });

  test("renders Planeswalker starting loyalty even if stale P/T fields remain on the face", () => {
    const input: CardFaceFrameInput = {
      kind: "card_face",
      layout: "planeswalker",
      rarity: "mythic",
      frameAccent: "auto",
      face: {
        name: "Dave, Master Speculator",
        manaCost: "{3}{U}{B}",
        typeLine: "Legendary Planeswalker — Dave",
        oracleText: "+1: Draw a card.\n-2: Surveil 2.\n-9: Win the game.",
        power: "2",
        toughness: "1",
        loyalty: "9",
      },
    };
    const spec = resolveCardFrameSpec(input);
    expect(spec.hasPtBox).toBe(false);
    const svg = renderCardFrameSvg({
      ...input,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: spec.geometry,
    });
    expect(svg).toContain(">9<");
    expect(svg).not.toContain(">2/1<");
  });

  test("extracts canonical tokens and embeds runtime-cached Scryfall SVGs on render", () => {
    clearManaSymbolSvgCache();
    expect(extractManaSymbolTokens("Pay {2}{u/w}{half}: Add {C}.")).toEqual([
      "{2}",
      "{W/U}",
      "{½}",
      "{C}",
    ]);
    expect(lookupManaSymbolSvg("{W}")).toBeNull();
    registerManaSymbolSvg(
      "{W}",
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="45" fill="#F8F6D8"/></svg>',
    );
    expect(lookupManaSymbolSvg("{w}")).toContain("<svg");
    const svg = renderCardFrameSvg({
      kind: "card_face",
      layout: "normal",
      rarity: "common",
      face: {
        name: "Sunbeam",
        manaCost: "{W}",
        typeLine: "Instant",
        oracleText: "Gain 1 life.",
      },
    });
    expect(svg).toContain('fill="#F8F6D8"');
    clearManaSymbolSvgCache();
  });
});
