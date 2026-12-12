import { describe, expect, test } from "bun:test";
import type { PlayerObject } from "@spellwake/application-contracts";
import { FOIL_ONLY_FINISHES } from "../cosmetics/card-foils";
import { matchPrint, visiblePrint } from "./match-prints";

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
