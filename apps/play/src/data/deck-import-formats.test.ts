import { describe, expect, test } from "bun:test";
import { deckTextFromFile } from "./deck-files";
import { readDeckIntake } from "./deck-text";
import { resolveDeckLines } from "./deck-resolution";
import type { ApplicationApi } from "./application-api";

describe("deck import formats", () => {
  test("parses MTGGoldfish annotated, foil (F), UUID/variant tags, and blank-line sideboard", () => {
    const raw = [
      "1 Ancestral Recall [2ED]",
      "3 Bilbo, Thief in the Night <019de565-8579-75ac-8bc2-26a2b92ccdc8> [HOB] (F)",
      "2 Force of Negation <borderless> [TLE] (F)",
      "1 Misty Rainforest <TDM Special Guest - dragonscale foil> [SPG] (F)",
      "4 Wasteland <155679> [PRM]",
      "1 Urza’s Saga <showcase> [MH2]",
      "",
      "2 Consign to Memory [MH3]",
      "1 Fatal Push <foil etched> [ACR]",
    ].join("\n");

    const parsed = readDeckIntake(raw);
    expect(parsed.errors).toEqual([]);
    expect(parsed.lines).toHaveLength(8);
    expect(parsed.lines[0]).toMatchObject({
      name: "Ancestral Recall",
      section: "main",
      printingHint: { setCode: "2ED" },
    });
    expect(parsed.lines[1]).toMatchObject({
      name: "Bilbo, Thief in the Night",
      section: "main",
      printingHint: { setCode: "HOB" },
      finishHint: "foil",
    });
    expect(parsed.lines[5]).toMatchObject({
      name: "Urza's Saga",
      section: "main",
      printingHint: { setCode: "MH2" },
    });
    expect(parsed.lines[6]).toMatchObject({
      name: "Consign to Memory",
      section: "sideboard",
      printingHint: { setCode: "MH3" },
    });
    expect(parsed.lines[7]).toMatchObject({
      name: "Fatal Push",
      section: "sideboard",
      printingHint: { setCode: "ACR" },
      finishHint: "etched",
    });
  });

  test("parses Moxfield, Archidekt, and EDHREC category headings without misrouting to sideboard", () => {
    const raw = [
      "Commander",
      "1 Atraxa, Praetors' Voice (2XM) 190 *F* (Commander)",
      "",
      "Creatures (2)",
      "1x Deepglow Skate (CMM) 86 [Counters]",
      "1 x Xantcha, Sleeper Agent (C18) 50",
      "",
      "Basics",
      "3 Island",
      "",
      "Tokens",
      "1 Treasure",
      "",
      "Considering",
      "1 Fire / Ice (MH2) 290 *E*",
    ].join("\n");

    const parsed = readDeckIntake(raw);
    expect(parsed.errors).toEqual([]);
    expect(parsed.lines.map((l) => [l.name, l.section, l.finishHint ?? null])).toEqual([
      ["Atraxa, Praetors' Voice", "commander", "foil"],
      ["Deepglow Skate", "main", null],
      ["Xantcha, Sleeper Agent", "main", null],
      ["Island", "main", null],
      ["Fire // Ice", "considering", "etched"],
    ]);
  });

  test("parses Moxfield/ManaBox CSV and Cockatrice .cod zones including Considering", () => {
    const csv = [
      '"Count","Name","Edition","Collector Number","Foil","Section"',
      '1,"Sol Ring","C21","263","","main"',
      '1,"Lightning Bolt","2X2","196","foil","main"',
      '1,"Delver of Secrets","","","","sideboard"',
      '1,"Fable of the Mirror-Breaker","","","","considering"',
    ].join("\n");
    const fromCsv = deckTextFromFile("export.csv", csv);
    expect(fromCsv.status).toBe("read");
    if (fromCsv.status !== "read") return;
    const csvLines = readDeckIntake(fromCsv.text);
    expect(csvLines.errors).toEqual([]);
    expect(csvLines.lines.map((l) => [l.name, l.section, l.finishHint ?? null])).toEqual([
      ["Sol Ring", "main", null],
      ["Lightning Bolt", "main", "foil"],
      ["Delver of Secrets", "sideboard", null],
      ["Fable of the Mirror-Breaker", "considering", null],
    ]);

    const cod =
      '<?xml version="1.0"?><cockatrice_deck version="1"><zone name="commander"><card number="1" name="Atraxa, Praetors&#39; Voice"/></zone><zone name="main"><card number="1" name="Sol Ring"/></zone><zone name="side"><card number="2" name="Consign to Memory"/></zone><zone name="maybeboard"><card number="1" name="Thoughtseize"/></zone></cockatrice_deck>';
    const fromCod = deckTextFromFile("deck.cod", cod);
    expect(fromCod.status).toBe("read");
    if (fromCod.status !== "read") return;
    const codLines = readDeckIntake(fromCod.text);
    expect(codLines.errors).toEqual([]);
    expect(codLines.lines.map((l) => [l.name, l.section])).toEqual([
      ["Atraxa, Praetors' Voice", "commander"],
      ["Sol Ring", "main"],
      ["Consign to Memory", "sideboard"],
      ["Thoughtseize", "considering"],
    ]);
  });

  test("prefers nonfoil by default when multiple finishes exist, and respects explicit foil/etched hints", async () => {
    const fakeApi: Pick<ApplicationApi, "cards" | "namedPrintings"> = {
      cards: async () => ({ status: "success", data: { items: [], nextCursor: null } }),
      namedPrintings: async () => ({
        status: "success",
        data: {
          items: [
            {
              id: "print-foil",
              definitionId: "def-1",
              externalPrintingRef: "ext-1",
              rarity: "rare",
              finish: "foil",
              collectorNumber: "196",
              language: "en",
              set: { id: "set-1", name: "Double Masters 2022", code: "2X2" },
            },
            {
              id: "print-nonfoil",
              definitionId: "def-1",
              externalPrintingRef: "ext-1",
              rarity: "rare",
              finish: "nonfoil",
              collectorNumber: "196",
              language: "en",
              set: { id: "set-1", name: "Double Masters 2022", code: "2X2" },
            },
            {
              id: "print-etched",
              definitionId: "def-1",
              externalPrintingRef: "ext-1",
              rarity: "rare",
              finish: "etched",
              collectorNumber: "196",
              language: "en",
              set: { id: "set-1", name: "Double Masters 2022", code: "2X2" },
            },
          ],
          nextCursor: null,
        },
      }),
    };

    const parsed = readDeckIntake(
      "1 Lightning Bolt (2X2) 196\n1 Lightning Bolt (2X2) 196 *F*\n1 Lightning Bolt (2X2) 196 *E*",
    );
    const resolved = await resolveDeckLines(fakeApi, "bearer", parsed.lines);
    expect(resolved.map((r) => (r.state === "resolved" ? r.identity.printingId : r.state))).toEqual([
      "print-nonfoil",
      "print-foil",
      "print-etched",
    ]);
  });

  test("preserves alternate flavor names from CSV Flavor Name columns when printing hint is absent", () => {
    const csv = [
      '"Count","Name","Flavor Name","Edition","Collector Number","Section"',
      '1,"Rhystic Study","Stay with Me","","","main"',
      '1,"Zilortha, Strength Incarnate","Godzilla, King of the Monsters","IKO","375","commander"',
    ].join("\n");
    const fromCsv = deckTextFromFile("flavor.csv", csv);
    expect(fromCsv.status).toBe("read");
    if (fromCsv.status !== "read") return;
    const parsed = readDeckIntake(fromCsv.text);
    expect(parsed.errors).toEqual([]);
    expect(parsed.lines).toMatchObject([
      {
        name: "Zilortha, Strength Incarnate",
        section: "commander",
        printingHint: { setCode: "IKO", collectorNumber: "375" },
      },
      {
        name: "Stay with Me",
        section: "main",
        printingHint: null,
      },
    ]);
  });
});
