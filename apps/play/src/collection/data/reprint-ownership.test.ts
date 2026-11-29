import { describe, expect, test } from "bun:test";
import {
  otherPrintingLabel,
  otherPrintingsOwned,
  type OwnedCard,
} from "../card-sources";

function makeCard(
  printings: Array<{ id: string; copies: number; setCode: string }>,
): OwnedCard {
  const total = printings.reduce((acc, p) => acc + p.copies, 0);
  return {
    id: "oracle-resplendent-angel",
    name: "Resplendent Angel",
    copies: total,
    printings: printings.map((p) => ({
      id: p.id,
      setCode: p.setCode,
      setName: p.setCode,
      number: "1",
      finish: "Nonfoil",
      rarity: "mythic",
      copies: p.copies,
      faceUrl: null,
      backUrl: null,
    })),
    type: "Creature - Angel",
    rules: null,
    manaValue: 3,
    colors: ["W"],
    identity: ["W"],
    legality: { standard: "legal" },
  };
}

describe("cross-printing ownership helpers", () => {
  test("reports zero when only the viewed printing is owned", () => {
    const card = makeCard([{ id: "m19-1", copies: 4, setCode: "M19" }]);
    expect(otherPrintingsOwned(card, "m19-1")).toEqual({
      copies: 0,
      printingCount: 0,
    });
    expect(otherPrintingLabel(card, "m19-1")).toBeNull();
  });

  test("surfaces copies owned in other printings for paper-true legality clarity", () => {
    const card = makeCard([
      { id: "m19-1", copies: 3, setCode: "M19" },
      { id: "lci-1", copies: 1, setCode: "LCI" },
      { id: "sld-1", copies: 2, setCode: "SLD" },
    ]);
    expect(otherPrintingsOwned(card, "lci-1")).toEqual({
      copies: 5,
      printingCount: 2,
    });
    expect(otherPrintingLabel(card, "lci-1")).toBe(
      "Also own 5 in 2 other printings",
    );

    const twoPrintings = makeCard([
      { id: "m19-1", copies: 1, setCode: "M19" },
      { id: "lci-1", copies: 2, setCode: "LCI" },
    ]);
    expect(otherPrintingLabel(twoPrintings, "lci-1")).toBe(
      "Also own 1 in another printing",
    );
  });
});
