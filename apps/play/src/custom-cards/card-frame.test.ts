import { describe, expect, test } from "bun:test";
import { CUSTOM_CARD_SHOWCASE_FAMILIES, customCardFileV1Schema } from "@spellwake/application-contracts";
import {
  CARD_FONT_FAMILIES,
  CARD_HEIGHT,
  CARD_SHOWCASE_FAMILIES,
  CARD_WIDTH,
  computeSagaChapterLayout,
  supportsNyxFrame,
  SCRYFALL_SYMBOL_SVGS,
  fitSingleLineFontSize,
  lookupManaSymbolSvg,
  measureCardTextWidth,
  parseManaTokens,
  renderCardFrameSvg,
  resolveCardFrameSpec,
  resolveFramePalette,
} from "@spellwake/card-renderer";
import {
  buildCustomCardFrameInput,
  clonePrintingsForDuplication,
  createDefaultPrinting,
  createDefaultPrintingFromRevision,
  DEFAULT_CUSTOM_SET,
  hydrateImportedPrintingAndSet,
} from "./card-printing";
import { createEmptyDraftFace } from "./studio-draft";

describe("frame registration and printing metadata", () => {
  const spell = {
    kind: "card_face",
    rarity: "rare",
    layout: "normal",
    face: { name: "Arc", typeLine: "Instant", manaCost: "{U}", oracleText: "Draw a card." },
  } as const;

  test("Showcase families use their own plates, stat badges and stamp surrounds", () => {
    expect(CARD_SHOWCASE_FAMILIES).toEqual(CUSTOM_CARD_SHOWCASE_FAMILIES);
    const input = {
      ...spell, frameStyle: "showcase",
      face: { ...spell.face, typeLine: "Legendary Creature", power: "2", toughness: "3" },
    } as const;
    for (const showcaseFamily of CARD_SHOWCASE_FAMILIES) {
      const spec = resolveCardFrameSpec({ ...input, showcaseFamily });
      const plates = spec.layers.flatMap((l) => l.kind === "image" ? [l.asset] : []);
      const root = "showcase/" + showcaseFamily;
      expect(plates).toContain(root + "/card/U.webp");
      expect(plates).toContain(root + (showcaseFamily === "invocation" ? "/pt.webp" : "/pt/U.webp"));
      expect(plates.every((path) => path.startsWith(root + "/"))).toBe(true);
      expect(spec.geometry.showcaseFamily).toBe(showcaseFamily);
    }
    const unstamped = resolveCardFrameSpec({ ...input, showcaseFamily: "fable", securityStamp: "none" });
    expect(unstamped.layers).toContainEqual({ kind: "image", asset: "showcase/fable/nonstamp/U.webp" });
    const standard = resolveCardFrameSpec(input);
    expect(standard.layers[0]).toEqual({ kind: "image", asset: "showcase/base/U.webp" });
    expect(resolveCardFrameSpec({ ...spell, showcaseFamily: "ring" })).toEqual(resolveCardFrameSpec(spell));
  });

  test("two-color Showcase rails keep their colors and optional bars", () => {
    const input = {
      ...spell, frameStyle: "showcase", face: { ...spell.face, manaCost: "{U}{R}" },
    } as const;
    for (const showcaseFamily of ["memory", "fable", "stronghold", "ring", "invocation"] as const) {
      const spec = resolveCardFrameSpec({ ...input, showcaseFamily });
      expect(spec.layers[0]).toMatchObject({
        kind: "dual_split",
        leftAsset: "showcase/" + showcaseFamily + "/card/U.webp",
        rightAsset: "showcase/" + showcaseFamily + "/card/R.webp",
      });
    }
    for (const watermark of ["kolaghan", "firenation"]) {
      expect(resolveCardFrameSpec({ ...input, watermark }).layers).toContainEqual(
        expect.objectContaining({ kind: "watermark", asset: "watermarks/" + watermark + ".webp" }),
      );
    }
  });

  test("Read ahead and wrapped abilities do not create extra Saga chapters", () => {
    const text = "Read ahead (Choose a chapter.)\nI — Draw a card.\nThen discard a card.\nII, III — Scry 1.";
    const plan = computeSagaChapterLayout(text, [90, 170, 430, 1080]);
    expect(plan.rows.map((r) => r.chapLabel)).toEqual(["I", "II, III"]);
    expect(JSON.stringify(plan.rows[0]?.wrapped)).toContain("discard");
    const saga = {
      ...spell, layout: "saga",
      face: { ...spell.face, oracleText: text, typeLine: "Enchantment — Saga", manaCost: "{R}" },
    } as const;
    const { layers } = resolveCardFrameSpec(saga);
    expect(layers.map((l) => l.kind === "image" && l.asset)).toEqual([
      "corrections/saga-R.webp", "saga/chapters/1.webp", "saga/chapters/2.webp", "saga/chapters/3.webp",
    ]);
    const nyx = resolveCardFrameSpec({ ...saga, frameEffects: ["enchantment"] });
    expect(nyx.layers[0]).toMatchObject({ asset: "corrections/saga-nyx-R.webp" });
    expect(nyx.layers).toHaveLength(4);
    const dual = resolveCardFrameSpec({ ...saga, face: { ...saga.face, manaCost: "{U}{R}" } });
    expect(dual.layers[0]).toMatchObject({ leftAsset: "saga/base/U.webp", rightAsset: "corrections/saga-R.webp" });
    expect(dual.layers[1]).toMatchObject({ asset: "corrections/saga-gold.webp" });
  });

  test("full art and token plates agree on their type bar, symbol and rules panel", () => {
    const { geometry } = resolveCardFrameSpec({ ...spell, frameStyle: "full_art" });
    const token = resolveCardFrameSpec({ ...spell, layout: "token" }).geometry;
    expect(geometry.typeBaselineY).toBe(token.typeBaselineY);
    expect(geometry.rarityCenterY).toBe(token.rarityCenterY);
    expect(geometry.indicatorCenterY).toBe(token.indicatorCenterY);
    expect(geometry.rulesRect).toEqual(token.rulesRect);
  });

  test("the creator honors second-panel frame accents independently of the mana cost", () => {
    for (const layout of ["split", "room", "aftermath", "adventure", "omen", "flip"] as const) {
      const faces = [
        { ...createEmptyDraftFace("Arc"), ...spell.face },
        { ...createEmptyDraftFace("Glow"), manaCost: "{R}", typeLine: "Sorcery", oracleText: "Scry 1." },
      ];
      const make = (other: "G" | "R") => buildCustomCardFrameInput({
        layout, rarity: "rare", faceIndex: 1, faces, customSet: DEFAULT_CUSTOM_SET,
        printing: createDefaultPrinting({ frameAccents: ["U", other] }),
      });
      const input = make("G");
      expect(input.face.name).toBe("Arc");
      expect(input.secondaryFace?.manaCost).toBe("{R}");
      expect(input.secondaryFrameAccent).toBe("G");
      const spec = resolveCardFrameSpec(input);
      expect(JSON.stringify(spec.layers)).toContain(layout + "/base/G.webp");
      expect(spec.cacheKey).not.toBe(resolveCardFrameSpec(make("R")).cacheKey);
    }
  });

  test("colorless split halves keep split geometry, including the fuse bar", () => {
    const face = { ...spell.face, manaCost: "{3}", oracleText: "Draw a card.\nFuse" };
    const spec = resolveCardFrameSpec({ ...spell, layout: "split", face, secondaryFace: face });
    expect(spec.layers[0]).toMatchObject({
      leftAsset: "split/base/artifact.webp", rightAsset: "split/base/artifact.webp",
      fuseLeftAsset: "fuse/bar/artifact.webp", fuseRightAsset: "fuse/bar/artifact.webp",
    });
  });

  test("frame family and stamp overrides are independent", () => {
    const triangle = resolveCardFrameSpec({ ...spell, securityStamp: "triangle" });
    expect(triangle.layers[0]).toMatchObject({ asset: "modern/base/U.webp" });
    const classic = resolveCardFrameSpec({ ...spell, layout: "planeswalker", frameStyle: "modern_2003" });
    expect(classic.geometry.showHoloStamp).toBe(false);
    const station = { ...spell, layout: "station" } as const;
    expect(resolveCardFrameSpec({ ...station, frameStyle: "extended" }).layers[0])
      .toMatchObject({ asset: "extended/base/U.webp" });
    expect(resolveCardFrameSpec({ ...station, frameStyle: "borderless" }).layers[0])
      .toMatchObject({ asset: "borderless/base/U.webp" });
  });

  test("generic watermarks have independent silhouettes and artwork inputs", () => {
    for (const watermark of ["flame", "sphere"] as const) {
      expect(resolveCardFrameSpec({ ...spell, watermark }).layers).toContainEqual(
        expect.objectContaining({ kind: "watermark", asset: "builtin:" + watermark }),
      );
    }
  });

  test("imported Nyx metadata is canonical before validation and the toggle follows compatible layouts", () => {
    expect(customCardFileV1Schema.shape.frameEffects.parse(["enchantment"])).toEqual(["nyxtouched"]);
    expect(supportsNyxFrame(spell)).toBe(true);
    expect(supportsNyxFrame({ ...spell, layout: "saga" })).toBe(true);
    expect(supportsNyxFrame({ ...spell, frameStyle: "retro" })).toBe(false);
    expect(supportsNyxFrame({ ...spell, layout: "planeswalker" })).toBe(false);
  });
});

describe("unified 300-DPI SVG card frame engine", () => {
  test("hybrid Auras honor the printing's enchantment sides and the creator's Nyx setting", () => {
    const input = {
      kind: "card_face",
      layout: "normal",
      rarity: "common",
      face: { name: "Wild Oath", manaCost: "{1}{B/G}", typeLine: "Enchantment — Aura", oracleText: "Enchant creature" },
    } as const;
    const imported = hydrateImportedPrintingAndSet({
      cardId: "aura",
      existingSets: [DEFAULT_CUSTOM_SET],
      imported: { faces: [{}], frameEffects: ["enchantment", "nyxtouched"] },
    });
    expect(imported.printing.frameEffects).toEqual(["nyxtouched"]);
    expect(resolveCardFrameSpec(input).isEnchantment).toBe(false);
    for (const effect of ["enchantment", "nyxtouched"] as const) {
      const spec = resolveCardFrameSpec({ ...input, frameEffects: [effect] });
      expect(spec.layers).toContainEqual({
        kind: "dual_split",
        leftAsset: "nyx/sides/B.webp",
        rightAsset: "nyx/sides/G.webp",
        featherMask: "masks/right-half-feather.png",
      });
    }
  });

  test("the default Spellwake footer supplies its mark and respects other credits", () => {
    const input = {
      kind: "card_face",
      layout: "normal",
      rarity: "common",
      face: { name: "Wild Oath", manaCost: "{G}", typeLine: "Instant", oracleText: "Draw a card." },
    } as const;
    const mark = 'href="/logo.svg"';
    expect(renderCardFrameSvg(input)).toContain(mark);
    expect(renderCardFrameSvg({ ...input, collector: { setCode: "ABC" } })).toContain(mark);
    expect(renderCardFrameSvg({ ...input, collector: { copyright: "Other" } })).not.toContain(mark);
    expect(renderCardFrameSvg({ ...input, collector: { copyrightIconUrl: null } })).not.toContain(mark);
  });

  test("custom planeswalkers keep dual rails, gold bars and one shield per loyalty cost", () => {
    for (const frameStyle of ["modern", "borderless"] as const) {
      const input = buildCustomCardFrameInput({
        layout: "planeswalker",
        rarity: "mythic",
        faceIndex: 0,
        faces: [{
          ...createEmptyDraftFace("The Archivist"),
          manaCost: "{2}{U}{R}",
          typeLine: "Legendary Planeswalker — Archivist",
          loyalty: "3",
          oracleText: "You have no maximum hand size.\n+1: Draw a card.\n-X: Scry X.",
        }],
        printing: createDefaultPrinting({ frameStyle }),
        customSet: DEFAULT_CUSTOM_SET,
      });
      const { layers, geometry } = resolveCardFrameSpec(input);
      expect(layers[0]?.kind).toBe("dual_split");
      expect(layers.some((l) => l.kind === "image" && l.asset.endsWith("/gold.webp") && l.regions?.length === 2)).toBe(true);
      const shields = layers.flatMap((l) => l.kind === "image" && l.asset.includes("/loyalty/") ? [l.asset] : []);
      expect(shields).toEqual(["planeswalker/loyalty/plus.webp", "planeswalker/loyalty/minus.webp"]);
      const svg = renderCardFrameSvg({
        ...input, compositedFrameGeometry: geometry, compositedFrameUrl: "data:image/png;base64,AA==",
      });
      expect(svg).toContain(">+1</text>");
      expect(svg).toContain(">−X</text>");
      expect(svg).toContain("maximum hand size");
      if (frameStyle === "borderless") {
        const passiveX = svg.match(/<text x="([\d.]+)"[^>]*><tspan>You have/)?.[1];
        expect(Number(passiveX)).toBe(geometry.rulesRect[0]);
        const four = resolveCardFrameSpec({
          ...input, face: { ...input.face, oracleText: input.face.oracleText + "\n-6: Draw three cards." },
        });
        expect(four.geometry.typeBaselineY).toBe(geometry.typeBaselineY - 100);
        expect(four.geometry.rulesRect[3]).toBe(geometry.rulesRect[3] + 100);
        expect(four.geometry.loyaltyCenter).toEqual(geometry.loyaltyCenter);
      }
    }
  });

  test("portrait art fills a borderless card once and landscape crops extend behind the frame", () => {
    const input = {
      kind: "card_face", layout: "normal", rarity: "rare", frameStyle: "borderless",
      face: { name: "Echo", manaCost: "{U}", typeLine: "Instant", oracleText: "Draw a card." },
    } as const;
    const render = (artAspectRatio: number) => renderCardFrameSvg({
      ...input, compositedFrameGeometry: resolveCardFrameSpec(input).geometry,
      compositedFrameUrl: "data:image/png;base64,AA==",
      face: { ...input.face, artAspectRatio, artUrl: "data:image/jpeg;base64,AA==" },
    });
    expect(render(0.72)).not.toContain("-bleed)");
    expect(render(1.37)).toContain("-bleed)");
    expect(render(1.6)).toContain("-bleed)");
  });

  test("pre-M15 custom prints retain artist and collector details below the rules", () => {
    const input = buildCustomCardFrameInput({
      layout: "normal", rarity: "rare", faceIndex: 0, faces: [createEmptyDraftFace("Echo")],
      printing: createDefaultPrinting({
        frameStyle: "modern_2003", artist: "A. Smith", collectorNumber: "123",
        collectorLanguage: "FR", collectorCopyright: "Studio",
      }),
      customSet: DEFAULT_CUSTOM_SET,
    });
    const svg = renderCardFrameSvg({
      ...input, compositedFrameGeometry: resolveCardFrameSpec(input).geometry,
      compositedFrameUrl: "data:image/png;base64,AA==",
    });
    expect(svg).toContain('width="73" height="17" viewBox="0 0 1266 268"');
    expect(svg).toContain('>A. Smith</text>');
    expect(svg).not.toContain("Illus.");
    expect(svg).toMatch(/Studio.*FR.*123.*R<\/text>/);
    expect(svg).toContain("/logo.svg");
  });

  test("retro rules stay inside each master and clear the footer with or without stats", () => {
    for (const [manaCost, left] of [
      ["{W}", 118], ["{U}", 108], ["{B}", 122], ["{R}", 132], ["{G}", 122], ["{U}{R}", 108],
    ] as const) {
      const input = {
        kind: "card_face", layout: "normal", rarity: "rare", frameStyle: "retro",
        face: { name: "Warden", manaCost, typeLine: "Creature", oracleText: "Flying" },
      } as const;
      const { geometry } = resolveCardFrameSpec(input);
      const [artX, artY, artW, artH] = geometry.artRect;
      const aperture = [124, 147, 939, 802] as const;
      expect(artX).toBeLessThan(aperture[0]);
      expect(artY).toBeLessThan(aperture[1]);
      expect(artX + artW).toBeGreaterThan(aperture[2]);
      expect(artY + artH).toBeGreaterThan(aperture[3]);
      const [x, y, width, height] = geometry.rulesRect;
      expect(x).toBe(left);
      expect(x + width).toBe(1062 - left);
      expect(y + height).toBeLessThan(geometry.ptRect[1]);
      const baseline = (stats: boolean) => {
        const svg = renderCardFrameSvg({
          ...input, compositedFrameGeometry: geometry, compositedFrameUrl: "data:image/png;base64,AA==",
          face: { ...input.face, ...(stats ? { power: "2", toughness: "2" } : {}) },
        });
        return svg.match(/<text [^>]*y="([0-9.]+)"[^>]*><tspan>Flying</)?.[1];
      };
      expect(baseline(true)).toBeDefined();
      expect(baseline(true)).toBe(baseline(false));
    }
  });

  test("retro artifact creatures use their full art aperture, title badge and lining numerals", () => {
    const input = buildCustomCardFrameInput({
      layout: "normal", rarity: "rare", faceIndex: 0,
      faces: [{
        ...createEmptyDraftFace("Vault Guardian"), manaCost: "{11}",
        typeLine: "Artifact Creature — Construct", power: "10", toughness: "10",
      }],
      printing: createDefaultPrinting({ frameStyle: "retro", frameEffects: ["tombstone"] }),
    });
    const { layers, geometry } = resolveCardFrameSpec(input);
    expect(layers[0]).toMatchObject({
      asset: "retro/reprint/artifact.webp", fallback: { asset: "retro/base/artifact.webp" },
    });
    expect(geometry.artRect).toEqual([123, 146, 817, 658]);
    const svg = renderCardFrameSvg({
      ...input, compositedFrameGeometry: geometry, compositedFrameUrl: "data:image/png;base64,AA==",
    });
    expect(svg).toContain('translate(85 100)');
    expect(svg).toContain('x="114" y="120"');
    expect(svg).toContain(`font-family="${CARD_FONT_FAMILIES.body}" font-weight="700" font-size="62" fill="${geometry.ptInk}">10/10`);
  });

  test("a colored extended artifact keeps metal shoulders, colored pinlines and crown", () => {
    const input = {
      kind: "card_face", layout: "normal", frameStyle: "extended", rarity: "mythic",
      face: { name: "Lake Gate", manaCost: "{5}{G}", typeLine: "Legendary Artifact", oracleText: "" },
    } as const;
    const { layers } = resolveCardFrameSpec(input);
    expect(layers).toContainEqual({ kind: "image", asset: "extended/base/artifact.webp" });
    expect(layers).toContainEqual({
      kind: "image", asset: "extended/base/G.webp", regionMask: "masks/pinline.png",
    });
    expect(layers).toContainEqual({ kind: "image", asset: "crowns/standard/G.webp" });
    const overridden = resolveCardFrameSpec({ ...input, frameAccent: "G" });
    expect(overridden.layers[0]).toEqual({ kind: "image", asset: "extended/base/G.webp" });
    const ordinary = resolveCardFrameSpec({ ...input, face: { ...input.face, typeLine: "Enchantment" } });
    expect(ordinary.layers[0]).toEqual({ kind: "image", asset: "extended/base/G.webp" });
  });

  test("white-border 2003 spells have a continuous footer without a modern stamp", () => {
    const { layers, geometry } = resolveCardFrameSpec({
      kind: "card_face", layout: "normal", frameStyle: "modern_2003", borderColor: "white",
      rarity: "rare", face: { name: "Sunrise", manaCost: "{W}", typeLine: "Sorcery", oracleText: "" },
    });
    expect(layers).toEqual([
      { kind: "image", asset: "modern_2003/base/W.webp" },
      { kind: "image", asset: "borders/white.webp" },
    ]);
    expect(geometry.showHoloStamp).toBe(false);
  });

  test("art crops sit inside the larger transparent openings of tokens, lands and battles", () => {
    for (const [layout, frameStyle, typeLine, crop] of [
      ["token", "modern", "Token Creature — Spirit", [45, 173, 971, 809]],
      ["normal", "full_art", "Basic Land — Island", [86, 170, 891, 972]],
      ["transform", "modern", "Battle — Siege", [131, 151, 1308, 445]],
    ] as const) {
      const input = {
        kind: "card_face", layout, frameStyle, rarity: "rare",
        face: {
          name: "Horizon", manaCost: "", typeLine, oracleText: "",
          artUrl: "data:image/jpeg;base64,AA==",
        },
      } as const;
      const { geometry } = resolveCardFrameSpec(input);
      expect(geometry.illustrationRect).toEqual(crop);
      const [left, top, width, height] = geometry.artRect;
      const [x, y, w, h] = crop;
      expect(left).toBeLessThanOrEqual(x);
      expect(top).toBeLessThanOrEqual(y);
      expect(left + width).toBeGreaterThanOrEqual(x + w);
      expect(top + height).toBeGreaterThan(y + h);
      const svg = renderCardFrameSvg({
        ...input, compositedFrameGeometry: geometry, compositedFrameUrl: "data:image/png;base64,AA==",
      });
      expect(svg).toContain(`<rect x="${x}" y="${y}" width="${w}" height="${h}"`);
      expect(svg).not.toContain("-bleed)");
    }
  });

  test("modal cards use the opposite face for the reverse hint unless manually supplied", () => {
    const input = {
      kind: "card_face", layout: "modal_dfc", rarity: "rare",
      face: { name: "Day", typeLine: "Sorcery", oracleText: "Draw a card.", manaCost: "{U}" },
      secondaryFace: { name: "Night", typeLine: "Land", oracleText: "{T}: Add {U}.", manaCost: "" },
    } as const;
    const prepared = {
      ...input, compositedFrameGeometry: resolveCardFrameSpec(input).geometry,
      compositedFrameUrl: "data:image/png;base64,AA==",
    };
    expect(renderCardFrameSvg(prepared)).toContain(">Land</text>");
    expect(renderCardFrameSvg({
      ...prepared, face: { ...input.face, reverseFaceHint: { typeLine: "Custom" } },
    })).toContain(">Custom</text>");
  });

  test("any-color land frames retain the land texture under gold bars", () => {
    const { layers } = resolveCardFrameSpec({
      kind: "card_face", layout: "normal", rarity: "common", frameStyle: "modern",
      face: { name: "Harbor", typeLine: "Land", manaCost: "", oracleText: "{T}: Add one mana of any color." },
    });
    expect(layers[0]).toEqual({ kind: "image", asset: "modern/base/land.webp" });
    expect(layers).toContainEqual({
      kind: "image", asset: "modern/base/gold.webp", regionMask: "masks/pinline-and-bars.png",
    });
  });

  test("a modal land uses light lettering only on its dark reverse bars", () => {
    const input = {
      kind: "card_face", layout: "modal_dfc", rarity: "rare",
      face: { name: "Dawn", typeLine: "Land", manaCost: "", oracleText: "{T}: Add {R}." },
    } as const;
    const front = resolveCardFrameSpec({ ...input, faceIndex: 0 });
    const back = resolveCardFrameSpec({ ...input, faceIndex: 1 });
    expect(back.geometry.titleInk).toBe("#fff9ed");
    expect(back.geometry.typeInk).toBe(back.geometry.titleInk);
    expect(back.geometry.hasHeaderShadow).toBe(true);
    expect(front.geometry.titleInk).not.toBe(back.geometry.titleInk);
    expect(back.layers).toContainEqual(expect.objectContaining({
      kind: "dual_tint", regionMask: "masks/title-type-bars.png",
    }));
  });

  test("bundles all 84 clean Scryfall vector symbols", () => {
    expect(Object.keys(SCRYFALL_SYMBOL_SVGS).length).toBe(84);
    expect(lookupManaSymbolSvg("{U}")).toContain("<svg");
    expect(lookupManaSymbolSvg("{R}")).toContain("<svg");
    expect(lookupManaSymbolSvg("{T}")).toContain("<svg");
    expect(lookupManaSymbolSvg("{W/U}")).toContain("<svg");
  });

  test("resolves dual-color and explicit accent override palettes cleanly", () => {
    const izzet = resolveFramePalette(
      {
        name: "Aetherblade Vanguard",
        manaCost: "{2}{U}{R}",
        typeLine: "Creature \u2014 Human Artificer",
        oracleText: "Flying, haste",
      },
      "auto",
    );
    expect(izzet.key).toBe("UR");

    const forcedGold = resolveFramePalette(
      {
        name: "Aetherblade Vanguard",
        manaCost: "{2}{U}{R}",
        typeLine: "Creature \u2014 Human Artificer",
        oracleText: "Flying, haste",
      },
      "gold",
    );
    expect(forcedGold.key).toBe("gold");
  });

  test("renders 1062x1482 normal, planeswalker, saga, and stack_trigger SVGs safely", () => {
    expect(parseManaTokens("{2}{U}{R}")).toEqual(["{2}", "{U}", "{R}"]);

    const creatureSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      face: {
        name: "Aetherblade Vanguard",
        manaCost: "{2}{U}{R}",
        typeLine: "Creature \u2014 Human Artificer",
        oracleText:
          "Flying, haste\nWhen Aetherblade Vanguard enters, draw a card.",
        flavorText: "Forged in the quiet storm.",
        power: "3",
        toughness: "2",
        artist: "Elena Vance",
      },
    });
    expect(creatureSvg).toContain(`viewBox="0 0 ${CARD_WIDTH} ${CARD_HEIGHT}"`);
    expect(creatureSvg).toContain("Aetherblade Vanguard");
    expect(creatureSvg).toContain("3/2");
    expect(creatureSvg).toContain("Elena Vance");

    const pwSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "planeswalker",
      rarity: "mythic",
      face: {
        name: "Kael, Rift Weaver",
        manaCost: "{3}{U}",
        typeLine: "Legendary Planeswalker \u2014 Kael",
        oracleText:
          "+1: Draw a card.\n\u22122: Return target creature to its owner's hand.",
        loyalty: "4",
      },
    });
    expect(pwSvg).toContain("Kael, Rift Weaver");
    expect(pwSvg).toContain(">4<");

    const sagaSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "saga",
      rarity: "rare",
      face: {
        name: "Chronicle of the Spire",
        manaCost: "{2}{W}",
        typeLine: "Enchantment \u2014 Saga",
        oracleText:
          "I \u2014 Create a 1/1 Soldier token.\nII \u2014 Draw a card.",
      },
    });
    expect(sagaSvg).toContain("Chronicle of the Spire");
    expect(sagaSvg).toContain(">II<");

    const triggerSvg = renderCardFrameSvg({
      kind: "stack_trigger",
      name: "Aetherblade Vanguard",
      typeLabel: "Triggered ability",
      effect: "When Aetherblade Vanguard enters, draw a card.",
      illustrated: false,
    });
    expect(triggerSvg).toContain("Triggered ability");
    expect(triggerSvg).toContain("Aetherblade Vanguard");

    const fullCardArtTrigger = renderCardFrameSvg({
      kind: "stack_trigger",
      name: "Soul Warden",
      typeLabel: "Triggered ability",
      effect: "Gain 1 life.",
      artUrl: "https://example.invalid/soul-warden-card.jpg",
      artSourceKind: "full_card",
      illustrated: true,
      frameAccent: "W",
    });
    expect(fullCardArtTrigger).toContain("https://example.invalid/soul-warden-card.jpg");
    expect(fullCardArtTrigger).toContain("width=\"1158.2\"");

    const longMultiParagraphTrigger = renderCardFrameSvg({
      kind: "stack_trigger",
      name: "Omnath, Locus of Creation and Storms",
      typeLabel: "Triggered ability",
      effect: "First line of effect.\nSecond line with {W}{U}{R}{G} mana.",
      artUrl: "https://example.invalid/art.jpg",
      illustrated: true,
      frameAccent: "gold",
    });
    expect(longMultiParagraphTrigger).toContain("font-size=\"38\"");
    expect(longMultiParagraphTrigger).toContain("First line of effect.");
    expect(longMultiParagraphTrigger).toContain("Second line with");
    expect(longMultiParagraphTrigger).toContain("<svg x=");

    // XML escapes untrusted angle brackets so no injection is possible.
    const xssSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "normal",
      rarity: "common",
      face: {
        name: "<script>alert(1)</script>",
        typeLine: "Instant",
        oracleText: "Draw a card.",
      },
    });
    expect(xssSvg).not.toContain("<script>");
    expect(xssSvg).toContain("&lt;script&gt;");
  });

  test("resolves declarative frame stacks for dual-gold, hybrid, dual-land, legendary Nyx, and vehicles", () => {
    const dualGold = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      face: {
        name: "Niv-Mizzet, Parun",
        manaCost: "{U}{U}{U}{R}{R}{R}",
        typeLine: "Legendary Creature \u2014 Dragon Wizard",
        oracleText: "Flying",
        power: "5",
        toughness: "5",
      },
    });
    expect(dualGold.dualMode).toBe("dual_gold");
    expect(dualGold.primaryColor).toBe("U");
    expect(dualGold.secondaryColor).toBe("R");
    expect(dualGold.isLegendary).toBe(true);
    expect(dualGold.layers).toEqual([
      { kind: "image", asset: "modern/base/gold.webp" },
      {
        kind: "dual_split",
        leftAsset: "modern/base/U.webp",
        rightAsset: "modern/base/R.webp",
        featherMask: "masks/right-half-feather.png",
        regionMask: "masks/pinline.png",
      },
      {
        kind: "dual_split",
        leftAsset: "modern/base/U.webp",
        rightAsset: "modern/base/R.webp",
        featherMask: "masks/right-half-feather.png",
        regionMask: "masks/textbox.png",
        opacity: 0.78,
      },
      { kind: "image", asset: "borders/legendary-notch.webp" },
      {
        kind: "dual_split",
        leftAsset: "crowns/standard/U.webp",
        rightAsset: "crowns/standard/R.webp",
        featherMask: "masks/right-half-feather.png",
      },
      {
        kind: "dual_split",
        leftAsset: "holo-arch/U.webp",
        rightAsset: "holo-arch/R.webp",
        featherMask: "masks/right-half-feather.png",
      },
      {
        kind: "image",
        asset: "pt/gold.webp",
        rect: [793, 1317, 214, 106],
      },
    ]);

    const hybrid = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "uncommon",
      face: {
        name: "Boros Reckoner",
        manaCost: "{R/W}{R/W}{R/W}",
        typeLine: "Creature \u2014 Minotaur Wizard",
        oracleText: "{R/W}: Boros Reckoner gains first strike until end of turn.",
        power: "3",
        toughness: "3",
      },
    });
    expect(hybrid.dualMode).toBe("dual_hybrid");
    expect(hybrid.primaryColor).toBe("R");
    expect(hybrid.secondaryColor).toBe("W");
    expect(hybrid.layers[0]).toEqual({
      kind: "dual_split",
      leftAsset: "modern/base/R.webp",
      rightAsset: "modern/base/W.webp",
      featherMask: "masks/right-half-feather.png",
    });
    expect(hybrid.layers[1]).toEqual({
      kind: "image",
      asset: "modern/base/W.webp",
      regionMask: "masks/title-type-bars.png",
      opacity: 0.88,
    });
    expect(hybrid.layers[2]).toEqual({
      kind: "image",
      asset: "pt/W.webp",
      rect: [793, 1317, 214, 106],
    });

    const dualLand = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      face: {
        name: "Steam Vents",
        manaCost: null,
        typeLine: "Land \u2014 Island Mountain",
        oracleText: "({T}: Add {U} or {R}.)",
      },
    });
    expect(dualLand.dualMode).toBe("dual_land");
    expect(dualLand.primaryColor).toBe("U");
    expect(dualLand.secondaryColor).toBe("R");
    expect(dualLand.layers[1]).toMatchObject({
      kind: "dual_split",
      regionMask: "masks/pinline.png",
    });
    expect(dualLand.layers[2]).toMatchObject({
      kind: "dual_tint",
      regionMask: "masks/textbox.png",
      opacity: 0.62,
    });
    expect(dualLand.layers[3]).toEqual({
      kind: "dual_split",
      leftAsset: "holo-arch/U.webp",
      rightAsset: "holo-arch/R.webp",
      featherMask: "masks/right-half-feather.png",
    });

    const nyxGod = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "mythic",
      face: {
        name: "Thassa, Deep-Dwelling",
        manaCost: "{3}{U}",
        typeLine: "Legendary Enchantment Creature \u2014 God",
        oracleText: "Indestructible",
        power: "6",
        toughness: "5",
      },
    });
    expect(nyxGod.isEnchantment).toBe(true);
    expect(nyxGod.isLegendary).toBe(true);
    expect(nyxGod.layers.map((l) => (l.kind === "image" ? l.asset : l.kind))).toEqual([
      "modern/base/U.webp",
      "nyx/sides/U.webp",
      "borders/legendary-notch.webp",
      "crowns/nyx/U.webp",
      "holo-arch/U.webp",
      "pt/U.webp",
    ]);

    const vehicle = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      watermark: "crest",
      face: {
        name: "Smuggler's Copter",
        manaCost: "{2}",
        typeLine: "Artifact \u2014 Vehicle",
        oracleText: "Flying\nCrew 1",
        power: "3",
        toughness: "3",
      },
    });
    expect(vehicle.isVehicle).toBe(true);
    expect(vehicle.primaryColor).toBe("vehicle");
    expect(vehicle.layers[0]).toEqual({ kind: "image", asset: "modern/base/vehicle.webp" });
    expect(vehicle.layers[1]).toMatchObject({
      kind: "watermark",
      asset: "watermarks/crest.webp",
      tintLeft: "#8f7a62",
      opacity: 0.34,
    });
    expect(vehicle.layers[2]).toEqual({ kind: "image", asset: "holo-arch/vehicle.webp" });
    expect(vehicle.layers[3]).toEqual({
      kind: "image",
      asset: "pt/vehicle.webp",
      rect: [793, 1317, 214, 106],
    });

    // Planeswalker and Adventure masters have baked colored holo arches; never overlay holo-arch/*
    const pwSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "planeswalker",
      rarity: "mythic",
      face: {
        name: "Jace, the Mind Sculptor",
        manaCost: "{2}{U}{U}",
        typeLine: "Legendary Planeswalker \u2014 Jace",
        oracleText: "+2: Look at the top card.\n0: Draw three cards.",
        loyalty: "3",
      },
    });
    expect(pwSpec.layers.some((l) => l.kind === "image" && l.asset.startsWith("holo-arch/"))).toBe(
      false,
    );
    expect(pwSpec.geometry.loyaltyCenter).toEqual([934, 1367]);

    // Composited raster SVG embeds the frame image cleanly over the art window.
    const compositedSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "normal",
      rarity: "mythic",
      compositedFrameUrl: "data:image/png;base64,AAAA",
      compositedFrameGeometry: nyxGod.geometry,
      face: {
        name: "Thassa, Deep-Dwelling",
        manaCost: "{3}{U}",
        typeLine: "Legendary Enchantment Creature \u2014 God",
        oracleText: "Indestructible",
        power: "6",
        toughness: "5",
      },
    });
    expect(compositedSvg).toContain('href="data:image/png;base64,AAAA"');
    expect(compositedSvg).toContain("Thassa, Deep-Dwelling");
    expect(compositedSvg).toContain("6/5");
  });

  test("measures card text accurately, auto-italicizes reminder text, and separates flavor bars cleanly", () => {
    // Font metric measurement & single-line header fitting
    const shortW = measureCardTextWidth("Counterspell", 56, "display");
    const longW = measureCardTextWidth("Sheoldred, the Apocalypse", 56, "display");
    expect(shortW).toBeGreaterThan(220);
    expect(longW).toBeGreaterThan(shortW * 1.8);
    expect(fitSingleLineFontSize("Counterspell", 700, 56, 30, "display")).toBe(56);
    expect(
      fitSingleLineFontSize("A Very Long Legendary Creature Name Indeed", 420, 56, 30, "display"),
    ).toBeLessThan(56);

    // Auto-italic parenthetical reminder text + <tspan> batching + non-colliding flavor bar
    const steamVentsSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      face: {
        name: "Steam Vents",
        typeLine: "Land \u2014 Island Mountain",
        oracleText: "({T}: Add {U} or {R}.)\nAs Steam Vents enters, you may pay 2 life.",
        flavorText: "A massive new Izzet building project.",
      },
    });
    const svg = renderCardFrameSvg({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      compositedFrameUrl: "data:image/png;base64,AAAA",
      compositedFrameGeometry: steamVentsSpec.geometry,
      face: {
        name: "Steam Vents",
        typeLine: "Land \u2014 Island Mountain",
        oracleText: "({T}: Add {U} or {R}.)\nAs Steam Vents enters, you may pay 2 life.",
        flavorText: "A massive new Izzet building project.",
      },
    });
    expect(svg).toContain(CARD_FONT_FAMILIES.display);
    expect(svg).toContain(CARD_FONT_FAMILIES.body);
    expect(svg).toContain('<tspan font-style="italic">(</tspan>');
    expect(svg).toContain('<tspan font-style="italic">: Add </tspan>');
    expect(svg).toContain('<tspan font-style="italic">A massive new Izzet building project.</tspan>');

    // Verify flavor bar ruleY sits strictly above flavor text ascenders (clearance >= 14px)
    const ruleMatch = /cc-cut-f0[\s\S]*?<rect[^>]*y="([0-9.]+)"/.exec(svg);
    const flavorMatch = /<text[^>]*y="([0-9.]+)"[^>]*><tspan font-style="italic">A massive/.exec(svg);
    expect(ruleMatch).not.toBeNull();
    expect(flavorMatch).not.toBeNull();
    const ruleY = Number(ruleMatch![1]);
    const flavorBaselineY = Number(flavorMatch![1]);
    // At ~43px flavor text, capH is ~29px, so baseline - ruleY must exceed capH + 10px (>= 39px)
    expect(flavorBaselineY - ruleY).toBeGreaterThan(38);
  });

  test("renders authentic M15 2-line collector footer, Retro centered footer, dynamic PW shields, and Adventure alignment", () => {
    const m15Spec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "mythic",
      collectorNote: "M21 6",
      face: {
        name: "Baneslayer Angel",
        manaCost: "{3}{W}{W}",
        typeLine: "Creature \u2014 Angel",
        oracleText: "Flying, first strike, lifelink",
        power: "5",
        toughness: "5",
        artist: "Greg Staples",
      },
    });
    const m15Svg = renderCardFrameSvg({
      kind: "card_face",
      layout: "normal",
      rarity: "mythic",
      collectorNote: "M21 6",
      compositedFrameUrl: "data:image/png;base64,AAAA",
      compositedFrameGeometry: m15Spec.geometry,
      face: {
        name: "Baneslayer Angel",
        manaCost: "{3}{W}{W}",
        typeLine: "Creature \u2014 Angel",
        oracleText: "Flying, first strike, lifelink",
        power: "5",
        toughness: "5",
        artist: "Greg Staples",
      },
    });
    expect(m15Svg).toContain("006   M");
    expect(m15Svg).toContain("M21 \u2022 EN");
    expect(m15Svg).toContain("Greg Staples");
    expect(m15Svg).toContain("M1103,94.603");
    expect(m15Svg).toContain('rx="46" ry="23"');
    expect(m15Svg).toContain(CARD_FONT_FAMILIES.collector);
    expect(m15Svg).toContain(CARD_FONT_FAMILIES.smallCaps);
    expect(m15Svg).not.toContain("font-family=\"'Segoe UI'");

    const retroSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      frameStyle: "retro",
      face: {
        name: "Serra Angel",
        manaCost: "{3}{W}{W}",
        typeLine: "Creature \u2014 Angel",
        oracleText: "Flying, vigilance",
        power: "4",
        toughness: "4",
        artist: "Douglas Shuler",
      },
    });
    expect(retroSpec.geometry.typeBaselineY).toBe(867);
    const retroSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      frameStyle: "retro",
      compositedFrameUrl: "data:image/png;base64,AAAA",
      compositedFrameGeometry: retroSpec.geometry,
      face: {
        name: "Serra Angel",
        manaCost: "{3}{W}{W}",
        typeLine: "Creature \u2014 Angel",
        oracleText: "Flying, vigilance",
        power: "4",
        toughness: "4",
        artist: "Douglas Shuler",
      },
    });
    expect(retroSvg).toContain("Illus. Douglas Shuler");
    expect(retroSvg).toContain(CARD_FONT_FAMILIES.retro);

    // Dynamic bordered Planeswalker: 2 abilities + passive (no shield on passive!)
    const pwSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "planeswalker",
      rarity: "mythic",
      face: {
        name: "Narset, Parter of Veils",
        manaCost: "{1}{U}{U}",
        typeLine: "Legendary Planeswalker \u2014 Narset",
        oracleText:
          "Each opponent can't draw more than one card each turn.\n\u22122: Look at the top four cards of your library.",
        loyalty: "5",
      },
    });
    const pwSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "planeswalker",
      rarity: "mythic",
      compositedFrameUrl: "data:image/png;base64,AAAA",
      compositedFrameGeometry: pwSpec.geometry,
      face: {
        name: "Narset, Parter of Veils",
        manaCost: "{1}{U}{U}",
        typeLine: "Legendary Planeswalker \u2014 Narset",
        oracleText:
          "Each opponent can't draw more than one card each turn.\n\u22122: Look at the top four cards of your library.",
        loyalty: "5",
      },
    });
    // Exactly 1 metallic loyalty badge layer resolved (passive line skips badge)
    const loyaltyLayers = pwSpec.layers.filter(
      (l) => l.kind === "image" && l.asset.startsWith("planeswalker/loyalty/"),
    );
    expect(loyaltyLayers.length).toBe(1);
    expect(loyaltyLayers[0]).toMatchObject({ asset: "planeswalker/loyalty/minus.webp" });
    expect(pwSvg).toContain(">\u22122<");
  });

  test("wires Adventure/Split single-sided two-face inputs without swapping, plus collector, watermark, set symbol, and per-face accents", () => {
    const creatureFace = {
      ...createEmptyDraftFace("Bonecrusher Giant"),
      manaCost: "{2}{R}",
      typeLine: "Creature \u2014 Giant",
      oracleText: "Whenever Bonecrusher Giant becomes the target of a spell, it deals 2 damage.",
      power: "4",
      toughness: "3",
      frameAccent: "R" as const,
    };
    const adventureFace = {
      ...createEmptyDraftFace("Stomp"),
      manaCost: "{1}{R}",
      typeLine: "Instant \u2014 Adventure",
      oracleText: "Stomp deals 2 damage to any target.",
      power: null,
      toughness: null,
      frameAccent: "U" as const,
    };
    const printing = createDefaultPrinting({
      collectorNumber: "115",
      frameStyle: "modern",
      borderColor: "black",
      watermark: "flame",
      frameAccent: "R",
      frameAccents: ["R", "U"],
      artist: "Victor Adame Minguez",
    });

    // Editing faceIndex=1 ("Adventure") MUST NOT swap primary/secondary on single-sided two-face layouts!
    const advInput = buildCustomCardFrameInput({
      layout: "adventure",
      rarity: "rare",
      faces: [creatureFace, adventureFace],
      faceIndex: 1,
      printing,
      customSet: DEFAULT_CUSTOM_SET,
    });
    expect(advInput.faceIndex).toBe(0);
    expect(advInput.face.name).toBe("Bonecrusher Giant");
    expect(advInput.secondaryFace?.name).toBe("Stomp");
    expect(advInput.watermark).toBe("flame");
    expect(advInput.collector).toEqual({
      setCode: "CST",
      number: "115",
      language: "EN",
      copyright: "Spellwake",
      copyrightIconUrl: "/logo.svg",
    });
    expect(advInput.setSymbolPath).toBeTruthy();

    // Verify Adventure SVG typography & alignment: pure white Stomp / Instant — Adventure with no dark shadow,
    // left rules starting at x=89, right rules starting at x=567 (clear of book spine shadow), curly apostrophes,
    // and calibrated PT box center [913, 1381].
    const advSpec = resolveCardFrameSpec(advInput);
    expect(advSpec.geometry.artRect).toEqual([85, 170, 892, 651]);
    expect(advSpec.geometry.ptTextCenter).toEqual([913, 1381]);
    const advSvg = renderCardFrameSvg({
      ...advInput,
      compositedFrameUrl: "data:image/png;base64,AAAA",
      compositedFrameGeometry: advSpec.geometry,
      face: {
        ...advInput.face,
        oracleText: "Whenever Bonecrusher Giant becomes the target of a spell, it deals 2 damage to that spell's controller.",
        flavorText: "Not every tale ends in glory.",
      },
      secondaryFace: {
        ...advInput.secondaryFace!,
        oracleText: "Damage can't be prevented this turn. Stomp deals 2 damage to any target.",
      },
    });
    expect(advSvg).toContain('<text x="89" y="978"');
    expect(advSvg).toContain('<text x="90" y="1044"');
    expect(advSvg).toContain('fill="#ffffff">Stomp</text>');
    expect(advSvg).toContain('fill="#ffffff">Instant \u2014 Adventure</text>');
    expect(advSvg).not.toContain('fill="rgba(0,0,0,0.78)"');
    expect(advSvg).not.toContain('fill="rgba(0,0,0,0.72)"');
    expect(advSvg).toContain('x="89.0"');
    expect(advSvg).toContain('x="567.0"');
    expect(advSvg).toContain("can\u2019t");
    expect(advSvg).toContain("spell\u2019s");
    expect(advSvg).toContain('<text x="913" y="1381"');

    // Transform back face DOES flip to faceIndex=1 and uses per-face frameAccents[1]
    const dfcBackInput = buildCustomCardFrameInput({
      layout: "transform",
      rarity: "mythic",
      faces: [creatureFace, adventureFace],
      faceIndex: 1,
      printing,
      customSet: DEFAULT_CUSTOM_SET,
    });
    expect(dfcBackInput.faceIndex).toBe(1);
    expect(dfcBackInput.face.name).toBe("Stomp");
    expect(dfcBackInput.frameAccent).toBe("U");
  });

  test("hydrates imported PNG visual metadata, creates/reuses custom sets with icon id, and preserves back-face accents on revision fallback and duplication", () => {
    const importedResult = hydrateImportedPrintingAndSet({
      cardId: "card-import-1",
      existingSets: [DEFAULT_CUSTOM_SET],
      imported: {
        frameStyle: "showcase",
        showcaseFamily: "ring",
        borderColor: "gold",
        watermark: "dragon",
        setCode: "myx",
        collectorNumber: "042",
        setSymbolIconId: "crown",
        faces: [
          {
            frameAccent: "W",
            flavorText: "Dawn breaks.",
            artist: "Clara Voss",
            artUrl: "data:image/webp;base64,AAAA",
          },
          {
            frameAccent: "B",
            flavorText: "Night falls.",
            artist: "Clara Voss",
            artUrl: "blob:http://localhost/transient",
          },
        ],
      },
    });
    expect(importedResult.createdSet).not.toBeNull();
    expect(importedResult.createdSet!.code).toBe("MYX");
    expect(importedResult.createdSet!.builtinIconId).toBe("crown");
    expect(importedResult.printing.setId).toBe(importedResult.createdSet!.id);
    expect(importedResult.printing.collectorNumber).toBe("042");
    expect(importedResult.printing.frameStyle).toBe("showcase");
    expect(importedResult.printing.borderColor).toBe("gold");
    expect(importedResult.printing.watermark).toBe("dragon");
    expect(importedResult.printing.showcaseFamily).toBe("ring");
    expect(importedResult.printing.frameAccents).toEqual(["W", "B"]);
    expect(importedResult.printing.artDataUrls).toEqual([
      "data:image/webp;base64,AAAA",
      null,
    ]);

    // Existing set code (case-insensitive) reuses the existing CustomSet without duplicating it.
    const reusedSetResult = hydrateImportedPrintingAndSet({
      cardId: "card-import-2",
      existingSets: [DEFAULT_CUSTOM_SET],
      imported: {
        setCode: "cst",
        setSymbolIconId: "flame",
        faces: [{ frameAccent: "U" }],
      },
    });
    expect(reusedSetResult.createdSet).toBeNull();
    expect(reusedSetResult.printing.setId).toBe(DEFAULT_CUSTOM_SET.id);

    // Revision fallback preserves BOTH front and back visualFrameAccents.
    const fromRev = createDefaultPrintingFromRevision({
      cardId: "card-dfc-1",
      visualFrameAccents: ["W", "R"],
      flavorTexts: ["Front flavor", "Back flavor"],
      artist: "Nils Hamm",
    });
    expect(fromRev.frameAccent).toBe("W");
    expect(fromRev.frameAccents).toEqual(["W", "R"]);
    expect(fromRev.flavorTexts).toEqual(["Front flavor", "Back flavor"]);

    // Duplicating a card clones printings with fresh IDs, strips blob: URLs, and retains visual styles.
    const cloned = clonePrintingsForDuplication([
      {
        ...importedResult.printing,
        artDataUrls: ["blob:http://localhost/front", "data:image/png;base64,BBBB"],
      },
    ]);
    expect(cloned.length).toBe(1);
    expect(cloned[0]!.id).not.toBe(importedResult.printing.id);
    expect(cloned[0]!.frameStyle).toBe("showcase");
    expect(cloned[0]!.borderColor).toBe("gold");
    expect(cloned[0]!.watermark).toBe("dragon");
    expect(cloned[0]!.showcaseFamily).toBe("ring");
    expect(cloned[0]!.frameAccents).toEqual(["W", "B"]);
    expect(cloned[0]!.artDataUrls).toEqual([null, "data:image/png;base64,BBBB"]);
  });

  test("resolves mixed-layout DFC faces (Saga // Creature, Creature // Planeswalker, MDFC Planeswalker) and Token layout cleanly", () => {
    // Transform front face that is a Saga (e.g. Fable of the Mirror-Breaker)
    const sagaDfcSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "transform",
      faceIndex: 0,
      rarity: "rare",
      face: {
        name: "Fable of the Mirror-Breaker",
        manaCost: "{2}{R}",
        typeLine: "Enchantment \u2014 Saga",
        oracleText:
          "(As this Saga enters and after your draw step, add a lore counter.)\nI \u2014 Create a 2/2 red Goblin Shaman creature token.\nII \u2014 You may discard up to two cards. If you do, draw that many cards.\nIII \u2014 Exile this Saga, then return it to the battlefield transformed under your control.",
      },
    });
    expect(sagaDfcSpec.layout).toBe("saga");
    expect(sagaDfcSpec.layers[0]).toEqual({ kind: "image", asset: "saga/base/R.webp" });
    expect(sagaDfcSpec.layers.some((l) => l.kind === "image" && l.asset === "saga/chapters/1.webp")).toBe(true);

    // Transform back face that is a 3-ability Planeswalker (e.g. Jace, Telepath Unbound)
    const pwDfcSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "transform",
      faceIndex: 1,
      rarity: "mythic",
      face: {
        name: "Jace, Telepath Unbound",
        manaCost: null,
        typeLine: "Legendary Planeswalker \u2014 Jace",
        oracleText:
          "+1: Up to one target creature gets -2/-0 until your next turn.\n-3: You may cast target instant or sorcery card from your graveyard this turn.\n-9: You get an emblem.",
        loyalty: "5",
        colorIndicator: ["U"],
      },
    });
    expect(pwDfcSpec.layout).toBe("planeswalker");
    expect(pwDfcSpec.layers[0]).toEqual({ kind: "image", asset: "planeswalker/base3/U.webp" });
    expect(pwDfcSpec.layers.some((l) => l.kind === "image" && l.asset === "planeswalker/loyalty/plus.webp")).toBe(true);

    // Composited SVG for a Transform Planeswalker keeps the moon DFC badge aligned to the PW title bar (cy=93)
    const pwDfcSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "transform",
      faceIndex: 1,
      rarity: "mythic",
      face: {
        name: "Jace, Telepath Unbound",
        manaCost: null,
        typeLine: "Legendary Planeswalker \u2014 Jace",
        oracleText: "+1: Draw a card.\n-3: Counter target spell.",
        loyalty: "5",
        colorIndicator: ["U"],
      },
      compositedFrameUrl: "data:image/png;base64,AAAA",
      compositedFrameGeometry: pwDfcSpec.geometry,
    });
    expect(pwDfcSvg).toContain('transform="translate(0,-20.0)"');
    expect(pwDfcSvg).toContain("Jace, Telepath Unbound");

    // Modal DFC back face that is a Planeswalker (e.g. Tibalt, Cosmic Impostor)
    const mdfcPwSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "modal_dfc",
      faceIndex: 1,
      rarity: "mythic",
      face: {
        name: "Tibalt, Cosmic Impostor",
        manaCost: "{5}{B}{R}",
        typeLine: "Legendary Planeswalker \u2014 Tibalt",
        oracleText: "+2: Exile the top card of each player's library.\n-3: Exile target artifact or creature.\n-8: Exile all cards from all graveyards.",
        loyalty: "5",
      },
    });
    expect(mdfcPwSpec.layout).toBe("planeswalker");
    expect(mdfcPwSpec.layers[0]).toEqual({
      kind: "dual_split",
      leftAsset: "planeswalker/base3/B.webp",
      rightAsset: "planeswalker/base3/R.webp",
      featherMask: "masks/right-half-feather.png",
    });

    // Explicit and inferred Token layouts both resolve the full-art M21 Token frame
    const explicitToken = resolveCardFrameSpec({
      kind: "card_face",
      layout: "token",
      rarity: "common",
      face: {
        name: "Angel",
        typeLine: "Token Creature \u2014 Angel",
        oracleText: "Flying",
        power: "4",
        toughness: "4",
        colorIndicator: ["W"],
      },
    });
    expect(explicitToken.layout).toBe("token");
    expect(explicitToken.layers[0]).toEqual({ kind: "image", asset: "token/base/W.webp" });

    const inferredToken = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "common",
      face: {
        name: "Angel",
        typeLine: "Token Creature \u2014 Angel",
        oracleText: "Flying",
        power: "4",
        toughness: "4",
        colorIndicator: ["W"],
      },
    });
    expect(inferredToken.layout).toBe("token");
    expect(inferredToken.layers[0]).toEqual({ kind: "image", asset: "token/base/W.webp" });
  });

  test("resolves and renders Batch A layouts (Class, Case, Room, Emblem, Omen)", () => {
    // Class
    const classInput = {
      kind: "card_face" as const,
      layout: "class" as const,
      rarity: "rare" as const,
      face: {
        name: "Ranger Class",
        manaCost: "{1}{G}",
        typeLine: "Enchantment \u2014 Class",
        oracleText:
          "(Gain the next level as a sorcery to add its ability.)\nWhen this Class enters, create a 2/2 green Wolf creature token.\n{1}{G}: Level 2\nWhenever you attack, put a +1/+1 counter on target attacking creature.\n{3}{G}: Level 3\nYou may look at the top card of your library any time.",
      },
    };
    const classSpec = resolveCardFrameSpec(classInput);
    expect(classSpec.layout).toBe("class");
    expect(classSpec.layers[0]).toEqual({ kind: "image", asset: "class/base/G.webp" });
    const classSvg = renderCardFrameSvg({
      ...classInput,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: classSpec.geometry,
    });
    expect(classSvg).toContain("Ranger Class");
    expect(classSvg).toContain("Level 2");
    expect(classSvg).toContain("Level 3");

    // Case (also inferred from type line even if layout="normal")
    const caseInput = {
      kind: "card_face" as const,
      layout: "normal" as const,
      rarity: "rare" as const,
      face: {
        name: "Case of the Stashed Skeleton",
        manaCost: "{1}{B}",
        typeLine: "Enchantment \u2014 Case",
        oracleText:
          "When this Case enters, create a 2/1 black Skeleton creature token and suspect it.\nTo solve \u2014 You control no suspected Skeletons.\nSolved \u2014 {1}{B}, Sacrifice this Case: Search your library for a card.",
      },
    };
    const caseSpec = resolveCardFrameSpec(caseInput);
    expect(caseSpec.layout).toBe("case");
    expect(caseSpec.layers[0]).toEqual({ kind: "image", asset: "class/base/B.webp" });
    const caseSvg = renderCardFrameSvg({
      ...caseInput,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: caseSpec.geometry,
    });
    expect(caseSvg).toContain("Case of the Stashed Skeleton");
    expect(caseSvg).toContain("To solve");
    expect(caseSvg).toContain("Solved");

    // Room (dual-color landscape with splitX=776 and unlock reminder)
    const roomInput = {
      kind: "card_face" as const,
      layout: "split" as const,
      rarity: "rare" as const,
      face: {
        name: "Roaring Furnace",
        manaCost: "{1}{R}",
        typeLine: "Enchantment \u2014 Room",
        oracleText: "When you unlock this door, deal damage equal to cards in hand.",
      },
      secondaryFace: {
        name: "Steaming Sauna",
        manaCost: "{3}{U}{U}",
        typeLine: "Enchantment \u2014 Room",
        oracleText: "You have no maximum hand size.\nAt the beginning of your end step, draw a card.",
      },
    };
    const roomSpec = resolveCardFrameSpec(roomInput);
    expect(roomSpec.layout).toBe("room");
    expect(roomSpec.layers[0]).toEqual({
      kind: "split_halves",
      leftAsset: "room/base/R.webp",
      rightAsset: "room/base/U.webp",
      splitX: 776,
    });
    const roomSvg = renderCardFrameSvg({
      ...roomInput,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: roomSpec.geometry,
    });
    expect(roomSvg).toContain("Roaring Furnace");
    expect(roomSvg).toContain("Steaming Sauna");
    expect(roomSvg).toContain("You may cast either half.");

    // Emblem
    const emblemInput = {
      kind: "card_face" as const,
      layout: "emblem" as const,
      rarity: "common" as const,
      face: {
        name: "Elspeth, Knight-Errant Emblem",
        typeLine: "Emblem \u2014 Elspeth",
        oracleText: "Artifacts, creatures, enchantments, and lands you control have indestructible.",
      },
    };
    const emblemSpec = resolveCardFrameSpec(emblemInput);
    expect(emblemSpec.layout).toBe("emblem");
    expect(emblemSpec.layers[0]).toEqual({ kind: "image", asset: "emblem/base.webp" });
    const emblemSvg = renderCardFrameSvg({
      ...emblemInput,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: emblemSpec.geometry,
    });
    expect(emblemSvg).toContain(">Emblem<");
    expect(emblemSvg).toContain("Emblem \u2014 Elspeth");
    expect(emblemSvg).toContain("indestructible.");

    // Multi-paragraph Emblem with inline {T}/{R} mana symbols + italics
    const multiEmblemSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "emblem",
      rarity: "common",
      face: {
        name: "Koth Emblem",
        typeLine: "Emblem \u2014 Koth",
        oracleText: "Mountains you control have \"{T}: This land deals 1 damage to any target.\"\n(Reminder text stays italic.)",
      },
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: emblemSpec.geometry,
    });
    expect(multiEmblemSvg).toContain("Mountains you control");
    expect(multiEmblemSvg).toContain('font-style="italic"');

    // Mixed non-mana Class cost (e.g. "{2}{B}, Discard a card: Level 2")
    const mixedClassSvg = renderCardFrameSvg({
      ...classInput,
      face: {
        ...classInput.face,
        oracleText: "When this Class enters, draw a card.\n{2}{B}, Discard a card: Level 2\nCreatures get +1/+1.",
      },
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: classSpec.geometry,
    });
    expect(mixedClassSvg).toContain("Discard a card:");
    expect(mixedClassSvg).toContain("Level 2");

    // 2-color Room door resolves gold base + rotated -90 watermark in both doors
    const goldRoomSpec = resolveCardFrameSpec({
      ...roomInput,
      watermark: "izzet",
      face: {
        ...roomInput.face,
        manaCost: "{U}{R}",
      },
    });
    expect(goldRoomSpec.layers[0]).toEqual({
      kind: "split_halves",
      leftAsset: "room/base/gold.webp",
      rightAsset: "room/base/U.webp",
      splitX: 776,
    });
    const roomWatermarks = goldRoomSpec.layers.filter((l) => l.kind === "watermark");
    expect(roomWatermarks).toHaveLength(2);
    expect(roomWatermarks[0]?.rotationDeg).toBe(-90);

    // Omen (inferred from secondaryFace typeLine even when Scryfall reports layout="adventure")
    const omenInput = {
      kind: "card_face" as const,
      layout: "adventure" as const,
      rarity: "rare" as const,
      face: {
        name: "Bloomvine Regent",
        manaCost: "{3}{G}{G}",
        typeLine: "Creature \u2014 Dragon",
        oracleText: "Flying",
        power: "4",
        toughness: "5",
      },
      secondaryFace: {
        name: "Claim Territory",
        manaCost: "{2}{G}",
        typeLine: "Sorcery \u2014 Omen",
        oracleText: "Search your library for up to two basic Forest cards.",
      },
    };
    const omenSpec = resolveCardFrameSpec(omenInput);
    expect(omenSpec.layout).toBe("omen");
    expect(omenSpec.layers[0]).toEqual({ kind: "image", asset: "omen/base/G.webp" });
    const omenSvg = renderCardFrameSvg({
      ...omenInput,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: omenSpec.geometry,
    });
    expect(omenSvg).toContain("Bloomvine Regent");
    expect(omenSvg).toContain("Claim Territory");
    expect(omenSvg).toContain("Sorcery \u2014 Omen");
    expect(omenSvg).toContain(">4/5<");
  });

  test("resolves and renders Batch B layouts (Mutate, Prototype, Leveler, Aftermath, Flip, Station)", () => {
    // Mutate (inferred from oracleText even on layout="normal")
    const mutateInput = {
      kind: "card_face" as const,
      layout: "normal" as const,
      rarity: "rare" as const,
      face: {
        name: "Gemrazer",
        manaCost: "{3}{G}",
        typeLine: "Creature \u2014 Beast",
        oracleText: "Mutate {1}{G}{G} (If you cast this spell for its mutate cost, put it over or under target non-Human creature you own.)\nReach, trample",
        power: "4",
        toughness: "4",
      },
    };
    const mutateSpec = resolveCardFrameSpec(mutateInput);
    expect(mutateSpec.layout).toBe("mutate");
    expect(mutateSpec.layers[0]).toEqual({ kind: "image", asset: "modern/base/G.webp" });
    const mutateSvg = renderCardFrameSvg({
      ...mutateInput,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: mutateSpec.geometry,
    });
    expect(mutateSvg).toContain("Mutate");
    expect(mutateSvg).toContain("Reach, trample");

    // Prototype (inferred from oracleText, also supports explicit structured prototype fields)
    const protoInput = {
      kind: "card_face" as const,
      layout: "normal" as const,
      rarity: "mythic" as const,
      face: {
        name: "Phyrexian Fleshgorger",
        manaCost: "{7}",
        typeLine: "Artifact Creature \u2014 Phyrexian Wurm",
        oracleText: "Prototype {1}{B}{B} \u2014 3/3 (You may cast this spell with different mana cost, color, and size.)\nMenace, lifelink",
        power: "7",
        toughness: "5",
      },
    };
    const protoSpec = resolveCardFrameSpec(protoInput);
    expect(protoSpec.layout).toBe("prototype");
    const protoSvg = renderCardFrameSvg({
      ...protoInput,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: protoSpec.geometry,
    });
    expect(protoSvg).toContain("Prototype");
    expect(protoSvg).toContain(">3/3<");
    expect(protoSvg).toContain(">7/5<");

    // Leveler (must NOT match "Level up" as a LEVEL band)
    const levelerInput = {
      kind: "card_face" as const,
      layout: "normal" as const,
      rarity: "mythic" as const,
      face: {
        name: "Hexdrinker",
        manaCost: "{G}",
        typeLine: "Creature \u2014 Snake",
        oracleText: "Level up {1} ({1}: Put a level counter on this.)\nLEVEL 3-7\n4/4\nProtection from instants\nLEVEL 8+\n6/6\nProtection from everything",
        power: "2",
        toughness: "1",
      },
    };
    const levelerSpec = resolveCardFrameSpec(levelerInput);
    expect(levelerSpec.layout).toBe("leveler");
    expect(levelerSpec.layers[0]).toEqual({ kind: "image", asset: "leveler/base/G.webp" });
    expect(levelerSpec.layers.some((l) => l.kind === "image" && l.asset.startsWith("pt/"))).toBe(false);
    const levelerSvg = renderCardFrameSvg({
      ...levelerInput,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: levelerSpec.geometry,
    });
    expect(levelerSvg).toContain("Level up");
    expect(levelerSvg).toContain("3\u20137");
    expect(levelerSvg).toContain("8+");
    expect(levelerSvg).toContain(">2/1<");
    expect(levelerSvg).toContain(">4/4<");
    expect(levelerSvg).toContain(">6/6<");

    // Aftermath (inferred from layout="split" + secondaryFace Aftermath; supports dual-color vertical split)
    const aftermathInput = {
      kind: "card_face" as const,
      layout: "split" as const,
      rarity: "rare" as const,
      face: {
        name: "Prepare",
        manaCost: "{1}{W}",
        typeLine: "Instant",
        oracleText: "Untap target creature.",
      },
      secondaryFace: {
        name: "Fight",
        manaCost: "{3}{G}",
        typeLine: "Sorcery",
        oracleText: "Aftermath (Cast this spell only from your graveyard. Then exile it.)\nTarget creature you control fights target creature you don't control.",
      },
    };
    const aftSpec = resolveCardFrameSpec(aftermathInput);
    expect(aftSpec.layout).toBe("aftermath");
    expect(aftSpec.layers[0]).toEqual({
      kind: "split_vertical",
      topAsset: "aftermath/base/W.webp",
      bottomAsset: "aftermath/base/G.webp",
      splitY: 772,
    });
    const aftSvg = renderCardFrameSvg({
      ...aftermathInput,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: aftSpec.geometry,
    });
    expect(aftSvg).toContain("Prepare");
    expect(aftSvg).toContain("Fight");
    expect(aftSvg).toContain("Aftermath");

    // Flip (both upright top PT and 180deg inverted bottom PT)
    const flipInput = {
      kind: "card_face" as const,
      layout: "flip" as const,
      rarity: "rare" as const,
      face: {
        name: "Budoka Gardener",
        manaCost: "{1}{G}",
        typeLine: "Creature \u2014 Human Monk",
        oracleText: "{T}: Put a land card from your hand onto the battlefield.",
        power: "2",
        toughness: "1",
      },
      secondaryFace: {
        name: "Dokai, Weaver of Life",
        typeLine: "Legendary Creature \u2014 Human Monk",
        oracleText: "{4}{G}{G}, {T}: Create an X/X green Elemental creature token.",
        power: "3",
        toughness: "3",
      },
    };
    const flipSpec = resolveCardFrameSpec(flipInput);
    expect(flipSpec.layout).toBe("flip");
    expect(flipSpec.layers[0]).toEqual({ kind: "image", asset: "flip/base/G.webp" });
    expect(flipSpec.layers.filter((l) => l.kind === "image" && l.asset.startsWith("pt/"))).toHaveLength(2);
    const flipSvg = renderCardFrameSvg({
      ...flipInput,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: flipSpec.geometry,
    });
    expect(flipSvg).toContain("Budoka Gardener");
    expect(flipSvg).toContain("Dokai, Weaver of Life");
    expect(flipSvg).toContain(">2/1<");
    expect(flipSvg).toContain(">3/3<");

    // Station / Spacecraft (inferred from Spacecraft typeLine)
    const stationInput = {
      kind: "card_face" as const,
      layout: "normal" as const,
      rarity: "uncommon" as const,
      face: {
        name: "Atmospheric Greenhouse",
        manaCost: "{4}{G}",
        typeLine: "Artifact \u2014 Spacecraft",
        oracleText: "When this Spacecraft enters, put a +1/+1 counter on each creature you control.\nStation (Tap another creature you control: Put charge counters equal to its power on this Spacecraft.)\n8+ | Flying, trample",
        power: "5",
        toughness: "4",
      },
    };
    const stationSpec = resolveCardFrameSpec(stationInput);
    expect(stationSpec.layout).toBe("station");
    expect(stationSpec.layers[0]).toEqual({ kind: "image", asset: "station/base/G.webp" });
    const stationSvg = renderCardFrameSvg({
      ...stationInput,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: stationSpec.geometry,
    });
    expect(stationSvg).toContain("Atmospheric Greenhouse");
    expect(stationSvg).toContain(">8+<");
    expect(stationSvg).toContain("Flying, trample");
    expect(stationSvg).toContain(">5/4<");

    // Edge cases:
    // 1. Prototype with explicit structured fields and no Prototype line in oracleText
    const structuredProtoInput = {
      kind: "card_face" as const,
      layout: "normal" as const,
      rarity: "rare" as const,
      face: {
        name: "Steel Seraph",
        manaCost: "{6}",
        typeLine: "Artifact Creature \u2014 Angel",
        oracleText: "Flying",
        power: "5",
        toughness: "4",
        prototypeManaCost: "{1}{W}{W}",
        prototypePower: "3",
        prototypeToughness: "3",
      },
    };
    const structuredProtoSpec = resolveCardFrameSpec(structuredProtoInput);
    expect(structuredProtoSpec.layout).toBe("prototype");
    expect(
      structuredProtoSpec.layers.some((l) => l.kind === "image" && l.asset === "prototype/band/W.webp"),
    ).toBe(true);
    const structuredProtoSvg = renderCardFrameSvg({
      ...structuredProtoInput,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: structuredProtoSpec.geometry,
    });
    expect(structuredProtoSvg).toContain(">3/3<");
    expect(structuredProtoSvg).toContain(">5/4<");

    // 2. Leveler with mixed-case "Level 1-2" / "Level 12+"
    const mixedLevelerSvg = renderCardFrameSvg({
      ...levelerInput,
      face: {
        ...levelerInput.face,
        oracleText: "Level up {2}\nLevel 1-2\n3/3\nVigilance\nLevel 12+\n9/9\nIndestructible",
      },
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: levelerSpec.geometry,
    });
    expect(mixedLevelerSvg).toContain("1\u20132");
    expect(mixedLevelerSvg).toContain("12+");
    expect(mixedLevelerSvg).toContain(">9/9<");

    // 3. Station with 2 threshold rows & non-creature (no P/T)
    const twoTierStationSvg = renderCardFrameSvg({
      ...stationInput,
      face: {
        ...stationInput.face,
        oracleText: "Station\n2+ | Scry 1 at upkeep.\n10+ | Draw two cards.",
        power: null,
        toughness: null,
      },
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: stationSpec.geometry,
    });
    expect(twoTierStationSvg).toContain(">2+<");
    expect(twoTierStationSvg).toContain(">10+<");
    expect(twoTierStationSvg).toContain("Draw two cards.");

    // 4. Flip with non-creature secondary half (only 1 pt/ layer resolved)
    const nonCreatureFlipSpec = resolveCardFrameSpec({
      ...flipInput,
      secondaryFace: {
        name: "Autumn-Tail's Shrine",
        typeLine: "Legendary Enchantment",
        oracleText: "Creatures you control get +1/+1.",
      },
    });
    expect(nonCreatureFlipSpec.layers.filter((l) => l.kind === "image" && l.asset.startsWith("pt/"))).toHaveLength(1);

    // 5. Mutate with flavorText (flavor separator + italic flavor text below mutate band)
    const flavorMutateSvg = renderCardFrameSvg({
      ...mutateInput,
      face: {
        ...mutateInput.face,
        flavorText: "Crystals crackle along its spine.",
      },
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: mutateSpec.geometry,
    });
    expect(flavorMutateSvg).toContain("Crystals crackle along its spine.");
    expect(flavorMutateSvg).toContain('font-style="italic"');
  });

  test("resolves and renders Batch C treatments, stamps, DFC hints, eras, and {½}/{∞} symbols", () => {
    // {½} and {∞} symbols + ASCII aliases
    expect(lookupManaSymbolSvg("{½}")).toContain("<svg");
    expect(lookupManaSymbolSvg("{1/2}")).toBe(lookupManaSymbolSvg("{½}"));
    expect(lookupManaSymbolSvg("{half}")).toBe(lookupManaSymbolSvg("{½}"));
    expect(lookupManaSymbolSvg("{∞}")).toContain("<svg");
    expect(lookupManaSymbolSvg("{infinity}")).toBe(lookupManaSymbolSvg("{∞}"));

    // Snow + Devoid + Miracle + Companion + Universes Beyond frame routing
    const snowSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      face: { name: "Ice-Fang Coatl", manaCost: "{G}{U}", typeLine: "Snow Creature \u2014 Snake", oracleText: "Flash", power: "1", toughness: "1" },
    });
    expect(snowSpec.layers[0]).toEqual({ kind: "image", asset: "snow/base/gold.webp" });
    expect(snowSpec.layers[1]).toMatchObject({ kind: "dual_split", leftAsset: "snow/base/G.webp", rightAsset: "snow/base/U.webp", regionMask: "masks/pinline.png" });

    const devoidSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "common",
      face: { name: "Eldrazi Skyspawner", manaCost: "{2}{U}", typeLine: "Creature \u2014 Eldrazi Drone", oracleText: "Devoid (This card has no color.)\nFlying", power: "2", toughness: "1" },
    });
    expect(devoidSpec.layers[0]).toEqual({ kind: "image", asset: "devoid/base/U.webp" });
    expect(devoidSpec.layers.some((l) => l.kind === "image" && l.asset === "pt/colorless.webp")).toBe(true);

    // Plain Enchantments do not receive Nyx starfield unless dual-type or explicitly nyxtouched
    const plainEnchSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      face: { name: "Form of the Approach", manaCost: "{4}{W}", typeLine: "Enchantment", oracleText: "Test" },
    });
    expect(plainEnchSpec.isEnchantment).toBe(false);
    expect(plainEnchSpec.layers.some((l) => l.kind === "image" && l.asset.startsWith("nyx/"))).toBe(false);

    const miracleSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      face: { name: "Terminus", manaCost: "{4}{W}{W}", typeLine: "Sorcery", oracleText: "Put all creatures on the bottom.\nMiracle {W}" },
    });
    expect(miracleSpec.layers.some((l) => l.kind === "image" && l.asset === "miracle/W.webp")).toBe(true);

    const compSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      face: { name: "Lurrus", manaCost: "{1}{W/B}{W/B}", typeLine: "Legendary Creature \u2014 Cat Nightmare", oracleText: "Companion \u2014 Mana value 2 or less.", power: "3", toughness: "2" },
    });
    expect(compSpec.layers.some((l) => l.kind === "dual_split" && l.leftAsset === "crowns/companion/W.webp")).toBe(true);

    const ubInput = {
      kind: "card_face" as const,
      layout: "normal" as const,
      rarity: "mythic" as const,
      frameEffects: ["universesbeyond"] as const,
      securityStamp: "triangle" as const,
      face: { name: "The One Ring", manaCost: "{4}", typeLine: "Legendary Artifact", oracleText: "Indestructible" },
    };
    const ubSpec = resolveCardFrameSpec(ubInput);
    expect(ubSpec.layers[0]).toEqual({ kind: "image", asset: "ub/base/artifact.webp" });
    expect(ubSpec.layers.some((l) => l.kind === "image" && l.asset === "crowns/ub/artifact.webp")).toBe(true);
    const ubSvg = renderCardFrameSvg({ ...ubInput, compositedFrameUrl: "data:image/png;base64,AA==", compositedFrameGeometry: ubSpec.geometry });
    expect(ubSvg).toContain("stamp-grad");

    // Security stamps: acorn, heart, and none suppression
    const acornSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      securityStamp: "acorn",
      face: { name: "Acorn Test", manaCost: "{W}", typeLine: "Enchantment", oracleText: "Test" },
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: snowSpec.geometry,
    });
    expect(acornSvg).toContain("stamp-grad");
    const heartSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "normal",
      rarity: "rare",
      securityStamp: "heart",
      face: { name: "Heart Test", manaCost: "{W}", typeLine: "Enchantment", oracleText: "Test" },
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: snowSpec.geometry,
    });
    expect(heartSvg).toContain("stamp-grad");
    const noStampSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "normal",
      rarity: "mythic",
      securityStamp: "none",
      face: { name: "No Stamp", manaCost: "{W}", typeLine: "Enchantment", oracleText: "Test" },
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: snowSpec.geometry,
    });
    expect(noStampSvg).not.toContain("holo-grad");
    expect(noStampSvg).not.toContain("stamp-grad");

    // Lesson icon, Tombstone icon, Godzilla flavorName alias bar, MDFC hint pill, Transform back P/T peek
    const aliasHintSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "modal_dfc",
      rarity: "mythic",
      face: {
        name: "Zilortha, Strength Incarnate",
        flavorName: "Godzilla, King of the Monsters",
        manaCost: "{3}{R}{G}",
        typeLine: "Legendary Creature \u2014 Dinosaur",
        oracleText: "Trample",
        power: "7",
        toughness: "3",
        reverseFaceHint: { typeLine: "Land", manaHint: "{T}: Add {W}.", color: "W" },
      },
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: snowSpec.geometry,
    });
    expect(aliasHintSvg).toContain("Godzilla, King of the Monsters");
    expect(aliasHintSvg).toContain("Zilortha, Strength Incarnate");
    expect(aliasHintSvg).toContain(">Land<");

    const delverSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "transform",
      faceIndex: 0,
      rarity: "uncommon",
      face: {
        name: "Delver of Secrets",
        manaCost: "{U}",
        typeLine: "Creature \u2014 Human Wizard",
        oracleText: "Look at the top card.",
        power: "1",
        toughness: "1",
        backPowerToughness: "3/2",
      },
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: snowSpec.geometry,
    });
    expect(delverSvg).toContain(">3/2<");

    const lessonSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "normal",
      rarity: "common",
      frameEffects: ["lesson"],
      face: { name: "Environmental Sciences", manaCost: "{2}", typeLine: "Sorcery \u2014 Lesson", oracleText: "Search." },
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: snowSpec.geometry,
    });
    expect(lessonSvg).toContain("Environmental Sciences");

    const tombSvg = renderCardFrameSvg({
      kind: "card_face",
      layout: "normal",
      rarity: "uncommon",
      frameEffects: ["tombstone"],
      face: { name: "Flashback Test", manaCost: "{1}{B}", typeLine: "Sorcery", oracleText: "Flashback {3}{B}" },
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: snowSpec.geometry,
    });
    expect(tombSvg).toContain("A 10 10 0 0 1");

    // Frame Eras: modern_2003, future_sight, textless
    const mod03Spec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      frameStyle: "modern_2003",
      rarity: "uncommon",
      face: { name: "Lightning Helix", manaCost: "{R}{W}", typeLine: "Instant", oracleText: "Deal 3." },
    });
    expect(mod03Spec.layers[0]).toEqual({ kind: "image", asset: "modern_2003/base/gold.webp" });
    expect(mod03Spec.geometry.footerInk).toBe("#1d1a16");

    const futInput = {
      kind: "card_face" as const,
      layout: "normal" as const,
      frameStyle: "future_sight" as const,
      rarity: "rare" as const,
      face: { name: "Tarmogoyf", manaCost: "{1}{G}", typeLine: "Creature \u2014 Lhurgoyf", oracleText: "Power equals card types.", power: "*", toughness: "1+*" },
    };
    const futSpec = resolveCardFrameSpec(futInput);
    expect(futSpec.layers[0]).toEqual({ kind: "image", asset: "future_sight/base/G.webp" });
    expect(futSpec.geometry.titleInk).toBe("#f7f4ec");
    const futSvg = renderCardFrameSvg({
      ...futInput,
      compositedFrameUrl: "data:image/png;base64,AA==",
      compositedFrameGeometry: futSpec.geometry,
    });
    expect(futSvg.match(/<polygon points="/g)?.length ?? 0).toBeGreaterThanOrEqual(2);
    expect(futSvg).toContain(">/1+<");

    const futWhiteSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "normal",
      frameStyle: "future_sight",
      rarity: "rare",
      face: { name: "Aven Mindcensor", manaCost: "{2}{W}", typeLine: "Creature \u2014 Bird Wizard", oracleText: "Flash", power: "2", toughness: "1" },
    });
    expect(futWhiteSpec.geometry.titleInk).toBe("#110f0d");
    expect(futWhiteSpec.geometry.footerInk).toBe("#1d1a16");

    const textlessInput = {
      kind: "card_face" as const,
      layout: "normal" as const,
      frameStyle: "textless" as const,
      rarity: "rare" as const,
      face: { name: "Cryptic Command", manaCost: "{1}{U}{U}{U}", typeLine: "Instant", oracleText: "Choose two." },
    };
    const textlessSpec = resolveCardFrameSpec(textlessInput);
    expect(textlessSpec.layers[0]).toEqual({ kind: "image", asset: "textless/base/U.webp" });
    const textlessSvg = renderCardFrameSvg({ ...textlessInput, compositedFrameUrl: "data:image/png;base64,AA==", compositedFrameGeometry: textlessSpec.geometry });
    expect(textlessSvg).toContain("Cryptic Command");
    expect(textlessSvg).not.toContain("Choose two.");
  });

  test("resolves and renders Batch D specialty/multiplayer layouts (Meld, Dungeon, Plane, Phenomenon, Scheme, Conspiracy) and printing wiring", () => {
    const meldSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "meld",
      rarity: "mythic",
      face: { name: "Brisela, Voice of Nightmares", manaCost: null, typeLine: "Legendary Creature \u2014 Eldrazi Angel", oracleText: "Flying, first strike", power: "9", toughness: "10" },
    });
    expect(meldSpec.layers[0]).toEqual({ kind: "image", asset: "meld/base/colorless.webp" });
    expect(meldSpec.layers.some((l) => l.kind === "image" && l.asset === "pt/colorless.webp")).toBe(true);

    const dungeonInput = {
      kind: "card_face" as const,
      layout: "dungeon" as const,
      rarity: "common" as const,
      face: {
        name: "Lost Mine of Phandelver",
        manaCost: null,
        typeLine: "Dungeon",
        oracleText: "Cave Entrance \u2014 Scry 1.\nGoblin Lair \u2014 Create a Goblin. | Mine Tunnels \u2014 Create a Treasure.",
      },
    };
    const dungeonSpec = resolveCardFrameSpec(dungeonInput);
    expect(dungeonSpec.layers[0]).toEqual({ kind: "image", asset: "dungeon/base.webp" });
    const dungeonSvg = renderCardFrameSvg({ ...dungeonInput, compositedFrameUrl: "data:image/png;base64,AA==", compositedFrameGeometry: dungeonSpec.geometry });
    expect(dungeonSvg).toContain("Lost Mine of Phandelver");
    expect(dungeonSvg).toContain("Goblin Lair");
    expect(dungeonSvg).toContain("Mine Tunnels");

    const planeInput = {
      kind: "card_face" as const,
      layout: "plane" as const,
      rarity: "common" as const,
      face: {
        name: "Gavony",
        manaCost: null,
        typeLine: "Plane \u2014 Innistrad",
        oracleText: "All creatures have vigilance.\nWhenever chaos ensues, creatures you control gain indestructible until end of turn.",
      },
    };
    const planeSpec = resolveCardFrameSpec(planeInput);
    expect(planeSpec.layers[0]).toEqual({ kind: "battle_landscape", leftAsset: "planechase/base.webp" });
    const planeSvg = renderCardFrameSvg({ ...planeInput, compositedFrameUrl: "data:image/png;base64,AA==", compositedFrameGeometry: planeSpec.geometry });
    expect(planeSvg).toContain("Gavony");
    expect(planeSvg).toContain("Plane \u2014 Innistrad");

    const phenomSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "phenomenon",
      rarity: "common",
      face: { name: "Morphic Tide", manaCost: null, typeLine: "Phenomenon", oracleText: "When you encounter Morphic Tide, shuffle all permanents." },
    });
    expect(phenomSpec.layers[0]).toEqual({ kind: "battle_landscape", leftAsset: "planechase/base.webp" });

    const schemeSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "scheme",
      rarity: "common",
      face: { name: "All in Good Time", manaCost: null, typeLine: "Scheme", oracleText: "Take an extra turn after this one." },
    });
    expect(schemeSpec.layers[0]).toEqual({ kind: "image", asset: "scheme/base.webp" });

    const conspSpec = resolveCardFrameSpec({
      kind: "card_face",
      layout: "conspiracy",
      rarity: "rare",
      watermark: "crest",
      face: { name: "Backup Plan", manaCost: null, typeLine: "Conspiracy", oracleText: "Draw an additional hand of seven cards." },
    });
    expect(conspSpec.layers[0]).toEqual({ kind: "image", asset: "conspiracy/base.webp" });
    expect(conspSpec.layers.some((l) => l.kind === "watermark" && l.asset === "watermarks/crest.webp")).toBe(true);

    // Printing builder forwards frameEffects, securityStamp, alias, and collector metadata
    const printing = createDefaultPrinting({
      frameEffects: ["snow", "miracle"],
      securityStamp: "acorn",
      collectorNumber: "042",
      collectorTotal: "250",
      collectorLanguage: "JP",
      collectorCopyright: "CUSTOM SET",
    });
    const frameInput = buildCustomCardFrameInput({
      layout: "normal",
      rarity: "rare",
      faceIndex: 0,
      printing,
      faces: [
        {
          ...createEmptyDraftFace("Snow Miracle"),
          flavorName: "Frost Alias",
        },
      ],
    });
    expect(frameInput.frameEffects).toEqual(["snow", "miracle"]);
    expect(frameInput.securityStamp).toBe("acorn");
    expect(frameInput.face.flavorName).toBe("Frost Alias");
    expect(frameInput.collector).toMatchObject({
      number: "042",
      total: "250",
      language: "JP",
      copyright: "CUSTOM SET",
    });
  });
});
