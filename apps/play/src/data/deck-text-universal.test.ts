import { describe, expect, test } from "bun:test";
import { parseDeckIntake } from "./deck-text";

describe("universal deck importer (Moxfield / Archidekt / MTGO / Arena)", () => {
  test("parses Moxfield foil/etched markers and Arena headers cleanly", () => {
    const input = `About
Name Izzet Murktide

Deck
4 Lightning Bolt (M11) 146 *F*
2 Ragavan, Nimble Pilferer (MH2) 138 *E*
4 Expressive Iteration (STX)

Sideboard
2 Flusterstorm (MH1) 52
`;
    const parsed = parseDeckIntake(input);
    expect(parsed.status).toBe("success");
    if (parsed.status !== "success") return;
    expect(parsed.lines.map((l) => [l.section, l.quantity, l.name, l.printingHint])).toEqual([
      ["main", "4", "Lightning Bolt", { setCode: "M11", collectorNumber: "146" }],
      ["main", "2", "Ragavan, Nimble Pilferer", { setCode: "MH2", collectorNumber: "138" }],
      ["main", "4", "Expressive Iteration", null],
      ["sideboard", "2", "Flusterstorm", { setCode: "MH1", collectorNumber: "52" }],
    ]);
  });

  test("parses Archidekt inline categories/tags in any order, bare Arena Name, and MTGO SB: lines", () => {
    const input = `About
Name
Author Tester

1x Atraxa, Praetors' Voice (c16) 28 [Commander{top}] ^Have,#37d67a^
1x Sol Ring (cmm) 410 [Ramp,Artifact] *F*
1x Rhystic Study (wot) 25 [Maybeboard]
SB: 2 Pyroblast
`;
    const parsed = parseDeckIntake(input);
    expect(parsed.status).toBe("success");
    if (parsed.status !== "success") return;
    expect(
      parsed.lines.map((l) => [l.section, l.quantity, l.name, l.printingHint]),
    ).toEqual([
      [
        "commander",
        "1",
        "Atraxa, Praetors' Voice",
        { setCode: "c16", collectorNumber: "28" },
      ],
      ["main", "1", "Sol Ring", { setCode: "cmm", collectorNumber: "410" }],
      [
        "considering",
        "1",
        "Rhystic Study",
        { setCode: "wot", collectorNumber: "25" },
      ],
      ["sideboard", "2", "Pyroblast", null],
    ]);
  });
});
