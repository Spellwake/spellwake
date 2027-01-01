import { describe, expect, test } from "bun:test";
import type { PlayerObject } from "@spellwake/application-contracts";
import { previewSnapshot } from "./preview-table";
import { seatBoard } from "./table-model";
import { FOIL_ONLY_FINISHES } from "../cosmetics/card-foils";
import { customMatchPrint, matchPrint, missingCopyNames, visibleFaceUrl, visibleMatchPrints, visiblePrint } from "./match-prints";

const print = (finish: string, promoTypes?: string[]) =>
  matchPrint({
    externalPrintingRef: "12345678-1234-1234-1234-123456789abc",
    promoTypes,
    finish,
  });

function card(printingId: string | null): Pick<PlayerObject, "identity"> {
  return {
    identity: {
      kind: "known",
      definitionId: null,
      printingId,
      currentNames: ["Same card"],
      characteristics: {
        name: "Same card",
        typeLine: "Legendary Creature",
        manaCost: null,
        printedPower: null,
        printedToughness: null,
        printedLoyalty: null,
        rulesText: "",
      },
    },
  };
}

describe("match printings", () => {
  test("shared planar cards resolve English scans only for visible planes and phenomena", () => {
    const { identity } = card(null);
    if (identity.kind !== "known") throw new Error("expected revealed card");
    const prints = new Map();
    for (const [name, typeLine, printing] of [
      ["The Moonbase", "Plane — Moon", "b715df92-e504-4844-9d74-6f4965fd32ee"],
      ["Chaotic Aether", "Phenomenon", "36ab24d3-ca9d-4b9c-8c28-4dd1f05a2314"],
    ] as const) {
      const characteristics = { ...identity.characteristics, name, typeLine };
      const object = { identity: { ...identity, characteristics } };
      expect(visiblePrint(prints, object)?.url).toEndWith(`${printing}.jpg`);
      expect(visiblePrint(prints, { ...object, faceDown: "manifest" })).toBeUndefined();
      expect(visiblePrint(prints, { identity: {
        ...identity, characteristics: { ...characteristics, typeLine: "Creature" },
      } })).toBeUndefined();
    }
  });

  test("only a revealed custom revision receives its saved finish", () => {
    const object = card(null);
    if (object.identity.kind !== "known") throw new Error("expected revealed card");
    const prints = new Map([["custom:rev", customMatchPrint("Original Frame Foil", "blob:front")]]);
    expect(visiblePrint(prints, { identity: { ...object.identity, customCardRevisionId: "rev" } })
      ?.treatment.originalFrame).toBe("custom-star");
    expect(visiblePrint(prints, { identity: { kind: "concealed" } })).toBeUndefined();
  });
  test("the same legendary scan has independent plain and foil treatments", () => {
    const prints = new Map([
      ["a", print("nonfoil")],
      ["b", print("foil", ["galaxyfoil"])],
    ]);
    const plain = visiblePrint(prints, card("a"));
    const galaxy = visiblePrint(prints, card("b"));
    expect(plain?.url).toContain("/normal/front/1/2/");
    expect(galaxy?.url).toBe(plain?.url);
    expect(plain?.treatment.finish).toBe("nonfoil");
    expect(galaxy?.treatment.finish).toBe("galaxy");
  });

  test("the table and inspector receive the foil plate of the visible printing", () => {
    const printing = {
      externalPrintingRef: "0f7585c8-9e21-4eef-afc1-2852de23db2f",
      finish: "foil",
      set: { code: "ons" },
      layout: "normal",
      collectorNumber: "321",
    };
    const foil = matchPrint(printing);
    expect(foil.treatment.originalFrame).toBe("add-star");
    expect(foil.setCode).toBe("ons");
    expect(foil.layout).toBe("normal");
    expect(foil.collectorNumber).toBe("321");
    expect(matchPrint({ ...printing, finish: "nonfoil" }).treatment.originalFrame).toBeNull();
  });

  test("concealed, unknown and unprinted objects get no printing", () => {
    const prints = new Map([["a", print("foil")]]);
    expect(visiblePrint(prints, { identity: { kind: "concealed" } })).toBeUndefined();
    expect(visiblePrint(prints, card(null))).toBeUndefined();
    expect(visiblePrint(prints, card("b"))).toBeUndefined();
    expect(visiblePrint(prints, undefined)).toBeUndefined();
  });

  test("all table finishes retain the inspector treatment and variant", () => {
    for (const finish of FOIL_ONLY_FINISHES) {
      expect(print(finish).treatment.finish).toBe(finish);
    }
    expect(print("foil").treatment.finish).toBe("traditional");
    expect(print("foil", ["neoninkblue"]).treatment.neonColor).toBe("blue");
    expect(print("foil", ["manafoil"]).treatment.patternKind).toBe("mana_foil");
    expect(print("foil", ["stepandcompleat"]).treatment.patternKind).toBe("step_and_compleat");
  });

  test("resolves Scryfall backUrl for DFC and Battle layouts and preserves custom backUrl", () => {
    const battle = matchPrint({
      externalPrintingRef: "scryfall:12345678-1234-1234-1234-123456789abc",
      layout: "transform",
      finish: "nonfoil",
    });
    expect(battle.url).toBe(
      "https://cards.scryfall.io/normal/front/1/2/12345678-1234-1234-1234-123456789abc.jpg",
    );
    expect(battle.backUrl).toBe(
      "https://cards.scryfall.io/normal/back/1/2/12345678-1234-1234-1234-123456789abc.jpg",
    );
    expect(
      matchPrint({
        externalPrintingRef: "scryfall:12345678-1234-1234-1234-123456789abc",
        layout: "normal",
        finish: "nonfoil",
      }).backUrl,
    ).toBeNull();
    expect(
      customMatchPrint("nonfoil", "blob:front", "blob:back").backUrl,
    ).toBe("blob:back");
  });

  test("resolves promo set symbols via setSymbolImage and copied card prints for Clones without breaking DFCs", () => {
    const promo = matchPrint({
      externalPrintingRef: "12345678-1234-1234-1234-123456789abc",
      layout: "normal",
      finish: "nonfoil",
      set: { code: "pfdn" },
    });
    expect(promo.setIconUrl).toBe("https://svgs.scryfall.io/sets/fdn.svg");
    const secretLair = matchPrint({
      externalPrintingRef: "12345678-1234-1234-1234-123456789abc",
      layout: "normal",
      finish: "nonfoil",
      set: { code: "sld" },
    });
    expect(secretLair.setIconUrl).toBe("https://svgs.scryfall.io/sets/star.svg");

    const clonePrint = matchPrint({
      externalPrintingRef: "11111111-1111-1111-1111-111111111111",
      name: "Clone",
      layout: "normal",
      finish: "nonfoil",
    });
    const bearPrint = matchPrint({
      externalPrintingRef: "22222222-2222-2222-2222-222222222222",
      name: "Grizzly Bears",
      layout: "normal",
      finish: "nonfoil",
    });
    const dfcPrint = matchPrint({
      externalPrintingRef: "33333333-3333-3333-3333-333333333333",
      name: "Delver of Secrets // Insectile Aberration",
      layout: "transform",
      finish: "nonfoil",
    });
    const prints = new Map([
      ["clone-id", clonePrint],
      ["bear-id", bearPrint],
      ["name:grizzly bears", bearPrint],
      ["dfc-id", dfcPrint],
    ]);

    const baseClone = card("clone-id");
    if (baseClone.identity.kind !== "known") throw new Error("expected known");
    const cloneAsBear = {
      identity: {
        ...baseClone.identity,
        characteristics: { ...baseClone.identity.characteristics, name: "Grizzly Bears" },
      },
    };
    expect(visiblePrint(prints, cloneAsBear)).toBe(bearPrint);

    const baseDfc = card("dfc-id");
    if (baseDfc.identity.kind !== "known") throw new Error("expected known");
    const frontDfc = {
      identity: {
        ...baseDfc.identity,
        characteristics: { ...baseDfc.identity.characteristics, name: "Delver of Secrets" },
      },
    };
    const transformedDfc = {
      identity: {
        ...baseDfc.identity,
        characteristics: { ...baseDfc.identity.characteristics, name: "Insectile Aberration" },
      },
    };
    expect(visiblePrint(prints, transformedDfc)).toBe(dfcPrint);
    const oppositeFace = {
      name: "Delver of Secrets",
      typeLine: "Creature — Human Wizard",
      rulesText: "",
      manaCost: "{U}",
      printedPower: "1",
      printedToughness: "1",
      printedLoyalty: null,
    };
    expect(visibleFaceUrl(prints, frontDfc)).toBe(dfcPrint.url ?? undefined);
    expect(
      visibleFaceUrl(prints, {
        ...transformedDfc,
        transformFace: { backFaceUp: true, opposite: oppositeFace },
      }),
    ).toBe(dfcPrint.backUrl ?? undefined);
    expect(
      visibleFaceUrl(prints, {
        ...frontDfc,
        transformFace: { backFaceUp: false, opposite: oppositeFace },
      }),
    ).toBe(dfcPrint.url ?? undefined);
  });
});

describe("copied public faces", () => {
  const { identity } = card("host");
  if (identity.kind !== "known") throw Error("Expected revealed host");
  const host: ReturnType<typeof matchPrint> = { ...print("nonfoil"), cardName: identity.characteristics.name };
  const bird = "Hakka, Whispering Raven";
  const donor = matchPrint({
    name: "Alrund, God of the Cosmos // " + bird,
    layout: "modal_dfc",
    externalPrintingRef: "33333333-3333-3333-3333-333333333333",
    finish: "nonfoil",
  });
  const copy = {
    identity: { ...identity, characteristics: { ...identity.characteristics, name: bird } },
  };
  const alias = "name:" + bird.toLowerCase();

  test("reverse face on a single-faced host uses the copied side, then reverts", () => {
    const prints = new Map([["host", host]]);
    expect(missingCopyNames(prints, [copy, copy])).toEqual([bird]);
    expect(visiblePrint(prints, copy)).toBeUndefined();
    prints.set(alias, donor);
    expect(missingCopyNames(prints, [copy])).toEqual([]);
    const result = visiblePrint(prints, copy);
    expect(result?.url).toContain("/normal/back/");
    expect(result?.artCropUrl).toContain("/art_crop/back/");
    expect(result?.backUrl).toBeNull();
    expect(visiblePrint(prints, { identity })).toBe(host);
    expect(missingCopyNames(prints, [{ identity }])).toEqual([]);
    prints.set(alias, { ...host, cardName: bird + " alternate" });
    expect(visiblePrint(prints, copy)).toBeUndefined();
  });

  test("copy lookup respects visibility and does not infer missing physical labels", () => {
    const prints = new Map([["host", host]]);
    const hidden = [
      { identity: { kind: "concealed" } },
      { ...copy, faceDown: "manifest" },
      { ...copy, exiledFaceDown: true },
      { ...copy, foretoldOnTurn: "1" },
      { identity: { ...copy.identity, customCardRevisionId: "rev" } },
    ] as const;
    expect(missingCopyNames(prints, hidden)).toEqual([]);
    expect(missingCopyNames(new Map(), [copy])).toEqual([]);
    prints.set(alias, donor);
    for (const object of hidden) expect(visiblePrint(prints, object)).toBeUndefined();
  });

  test("a previous replay frame cannot supply aliases for a revoked face", () => {
    const cached = new Map([["donor", donor]]);
    const visible = card("donor");
    expect(visibleMatchPrints(cached, [visible]).get(alias)).toBe(donor);
    const concealed = { identity: { kind: "concealed" } } as const;
    expect(visibleMatchPrints(cached, [concealed]).size).toBe(0);
    expect(visibleMatchPrints(cached, []).size).toBe(0);
    const inspected = visibleMatchPrints(cached, [{ ...visible, faceDown: "morph" }]);
    expect(inspected.get("donor")).toBe(donor);
    expect(inspected.has(alias)).toBe(false);
  });

  test("prints for definition-only hosts and rules-created copies resolve independently", () => {
    const gameObject = (definitionId: string | null) => ({
      identity: { ...copy.identity, definitionId, printingId: null },
    });
    const prints = new Map([["def:physical", host]]);
    const objects = [gameObject("physical"), gameObject(null)];
    expect(missingCopyNames(prints, objects)).toEqual([bird]);
    prints.set(alias, donor);
    for (const object of objects) expect(visiblePrint(prints, object)?.url).toBe(donor.backUrl);
  });
});

describe("materialized token scans", () => {
  const snapshot = previewSnapshot();
  const source = seatBoard(snapshot, snapshot.viewerSeatId).front[0]!;
  const base = card(null).identity;
  if (base.kind !== "known") throw Error("Expected known card");
  const identity = {
    ...base, characteristics: { ...base.characteristics,
      name: "Saproling Token", typeLine: "Token Creature — Saproling",
      printedPower: "1", printedToughness: "1" },
  };
  const token: PlayerObject = { ...source, identity,
    publicProperties: { ...source.publicProperties!, colors: ["green"], power: "1", toughness: "1" } };
  const prints = new Map([["a", print("foil")]]);

  test("uses base P/T and an exact token identity even when buffed or damaged", () => {
    const scan = visiblePrint(prints, token);
    expect(scan?.url).toStartWith("https://cards.scryfall.io/normal/front/");
    expect(scan?.layout).toBe("token");
    const pumped = { ...token, damageMarked: "1",
      publicProperties: { ...token.publicProperties!, power: "5", toughness: "5" } };
    expect(visiblePrint(prints, pumped)).toBe(scan);
    expect(visiblePrint(prints, { ...token, publicProperties: { ...token.publicProperties!, colors: ["blue"] } })).toBeUndefined();
    expect(visiblePrint(prints, { ...token, identity: { ...identity,
      characteristics: { ...identity.characteristics, printedPower: "9" } } })).toBeUndefined();
  });

  test("explicit, custom and concealed identities never borrow a token image", () => {
    expect(visiblePrint(prints, { ...token, identity: { ...identity, printingId: "a" } })).toBe(prints.get("a"));
    expect(visiblePrint(prints, { ...token, identity: { ...identity, customCardRevisionId: "x" } })).toBeUndefined();
    expect(visiblePrint(prints, { ...token, faceDown: "morph" })).toBeUndefined();
    expect(visiblePrint(prints, { ...token, identity: { kind: "concealed" } })).toBeUndefined();
    expect(visiblePrint(prints, { ...token, identity: { ...identity, characteristics: {
      ...identity.characteristics, typeLine: "Creature — Saproling" } } })).toBeUndefined();
  });

  test("matches artifacts without stats and distinguishes token colors", () => {
    const treasure: PlayerObject = { ...token, identity: { ...identity, characteristics: {
      ...base.characteristics, name: "Treasure Token", typeLine: "Token Artifact — Treasure" } },
      publicProperties: { ...token.publicProperties!, cardTypes: ["artifact"], colors: [], power: null, toughness: null } };
    expect(visiblePrint(prints, treasure)?.layout).toBe("token");
    const bird = { ...identity, characteristics: { ...identity.characteristics,
      name: "Bird Token", typeLine: "Token Creature — Bird" } };
    const face = (color: "white" | "blue") => visiblePrint(prints, { identity: bird,
      publicProperties: { ...token.publicProperties!, colors: [color] } })?.url;
    expect(face("white")).toBeTruthy();
    expect(face("blue")).toBeTruthy();
    expect(face("white")).not.toBe(face("blue"));
  });

  test("preserves squareCorners and serialNumber treatment metadata in matchPrint", () => {
    const serialized = matchPrint({
      externalPrintingRef: "44444444-4444-4444-4444-444444444444",
      finish: "foil",
      borderColor: "gold",
      squareCorners: true,
      serialNumber: "042 / 500",
    });
    expect(serialized.squareCorners).toBe(true);
    expect(serialized.treatment.squareCorners).toBe(true);
    expect(serialized.treatment.borderColor).toBe("gold");
    expect(serialized.treatment.serialNumber).toBe("042 / 500");
    expect(serialized.treatment.finish).toBe("double_rainbow");
  });
});
