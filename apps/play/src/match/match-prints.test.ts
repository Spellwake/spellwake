import { describe, expect, test } from "bun:test";
import type { PlayerObject } from "@spellwake/application-contracts";
import { FOIL_ONLY_FINISHES } from "../cosmetics/card-foils";
import { customMatchPrint, matchPrint, visiblePrint } from "./match-prints";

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
});
