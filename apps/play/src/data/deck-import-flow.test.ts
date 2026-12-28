import { expect, test } from "bun:test";
import { ApplicationApi } from "./application-api";
import {
  importEntries,
  reconcileCollectionImportEntries,
} from "./deck-import-flow";

const id = (n: number) =>
  `10000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const cards: Record<string, string> = {
  "Lightning Bolt": id(1),
  "Goblin Guide": id(2),
  Shock: id(3),
};
const printings: Record<string, string> = { "Lightning Bolt|MSC|806": id(11) };

/** A stand-in catalogue. `outage` names cards whose lookups fail that many times. */
function catalogue(outage: Record<string, number> = {}) {
  const failures = { ...outage };
  return ApplicationApi.create("https://api.example", async (input) => {
    const url = new URL(String(input));
    const name =
      url.searchParams.get("query") ?? url.searchParams.get("name") ?? "";
    if ((failures[name] ?? 0) > 0) {
      failures[name] = (failures[name] ?? 0) - 1;
      return new Response("down", { status: 503 });
    }
    const definition = cards[name];
    if (url.pathname === "/v1/cards/printings") {
      const key = `${name}|${url.searchParams.get("setCode")}|${url.searchParams.get("collectorNumber")}`;
      const printing = printings[key];
      return Response.json({
        status: "success",
        data: {
          items:
            printing && definition
              ? [
                  {
                    id: printing,
                    definitionId: definition,
                    externalPrintingRef: "ref",
                    rarity: "common",
                    finish: "nonfoil",
                    collectorNumber: url.searchParams.get("collectorNumber"),
                    language: "en",
                    set: {
                      id: id(90),
                      name: "Set",
                      code: (
                        url.searchParams.get("setCode") ?? ""
                      ).toLowerCase(),
                    },
                  },
                ]
              : [],
          nextCursor: null,
        },
      });
    }
    return Response.json({
      status: "success",
      data: {
        items: definition
          ? [{ id: definition, name, oracleRef: "oracle" }]
          : [],
        nextCursor: null,
      },
    });
  })!;
}

test("found cards are kept, unknown and unreadable lines are left out", async () => {
  const result = await importEntries(
    catalogue(),
    "owner",
    [
      "4 Lightning Bolt (MSC) 806",
      "2 Not A Real Card",
      "this line is not a card",
      "",
      "Sideboard",
      "3 Shock",
    ].join("\n"),
  );
  expect(result).toEqual({
    status: "found",
    importedCount: 7,
    missingCount: 2,
    missingNames: ["Not A Real Card"],
    nameByDef: new Map([
      [id(1), "Lightning Bolt"],
      [id(3), "Shock"],
    ]),
    totalCount: 9,
    entries: [
      {
        definitionId: id(1),
        printingId: id(11),
        quantity: "4",
        section: "main",
      },
      {
        definitionId: id(3),
        printingId: null,
        quantity: "3",
        section: "sideboard",
      },
    ],
  });
});

test("a card whose named printing is unknown is kept without a printing", async () => {
  const result = await importEntries(
    catalogue(),
    "owner",
    "1 Goblin Guide (ZZZ) 1",
  );
  expect(result).toEqual({
    status: "found",
    importedCount: 1,
    missingCount: 0,
    nameByDef: new Map([[id(2), "Goblin Guide"]]),
    totalCount: 1,
    entries: [
      { definitionId: id(2), printingId: null, quantity: "1", section: "main" },
    ],
  });
});

test("a lookup that fails is retried, and still failing fails the import", async () => {
  expect(
    await importEntries(catalogue({ Shock: 2 }), "owner", "3 Shock"),
  ).toMatchObject({ status: "found" });
  expect(
    await importEntries(catalogue({ Shock: 3 }), "owner", "3 Shock"),
  ).toEqual({ status: "unavailable" });
});

test("a list with no known cards imports as an empty deck", async () => {
  expect(
    await importEntries(catalogue(), "owner", "1 Nothing Here"),
  ).toMatchObject({
    status: "found",
    entries: [],
  });
});

test("reconcileCollectionImportEntries enforces exact requested printings, fills agnostic cards from owned printings, and never fails unlimited basics including Wastes", () => {
  const boltDef = id(1);
  const boltP1 = id(101);
  const boltP2 = id(102);
  const forestDef = id(2);
  const forestCollectible = id(201);
  const forestUnlimited = id(202);
  const wastesDef = id(3);
  const wastesUnlimited = id(301);

  const result = reconcileCollectionImportEntries(
    [
      // Specific printing requested, only 1 owned (1 missing — must NOT substitute boltP1)
      { definitionId: boltDef, printingId: boltP2, quantity: "2", section: "main" },
      // Printing-agnostic card: fills 3 from owned boltP1
      { definitionId: boltDef, printingId: null, quantity: "3", section: "main" },
      // Printing-agnostic Forest: fills 2 from owned collectible, then 10 from unlimited FDN 281
      { definitionId: forestDef, printingId: null, quantity: "12", section: "main" },
      // Printing-agnostic Wastes: 0 collectible owned, fills all 8 from unlimited OGW 183a
      { definitionId: wastesDef, printingId: null, quantity: "8", section: "main" },
    ],
    {
      ownedPrintingsByDef: new Map([
        [
          boltDef,
          [
            { printingId: boltP1, available: 3 },
            { printingId: boltP2, available: 1 },
          ],
        ],
        [forestDef, [{ printingId: forestCollectible, available: 2 }]],
      ]),
      unlimitedBasicPrintingByDef: new Map([
        [forestDef, forestUnlimited],
        [wastesDef, wastesUnlimited],
      ]),
    },
    25,
  );

  expect(result.importedCount).toBe(24);
  expect(result.missingCount).toBe(1);
  expect(result.entries).toEqual(
    expect.arrayContaining([
      { definitionId: boltDef, printingId: boltP2, quantity: "1", section: "main" },
      { definitionId: boltDef, printingId: boltP1, quantity: "3", section: "main" },
      { definitionId: forestDef, printingId: forestCollectible, quantity: "2", section: "main" },
      { definitionId: forestDef, printingId: forestUnlimited, quantity: "10", section: "main" },
      { definitionId: wastesDef, printingId: wastesUnlimited, quantity: "8", section: "main" },
    ]),
  );
});

test("reconcileCollectionImportEntries fills bare alternate-name imports from owned foil reskins or CR 201.3 equivalents while keeping explicit printings strict", () => {
  const cecilyDef = "90000000-0000-4000-8000-000000000001";
  const elevenNonfoil = "90000000-0000-4000-8000-000000000002";
  const elevenFoil = "90000000-0000-4000-8000-000000000003";
  const cecilyBase = "90000000-0000-4000-8000-000000000004";

  // Bare "1 Eleven, the Mage": player owns foil Eleven (not nonfoil), should prefer foil Eleven!
  const foilOwned = reconcileCollectionImportEntries(
    [{ definitionId: cecilyDef, printingId: elevenNonfoil, quantity: "1", section: "commander" }],
    {
      ownedPrintingsByDef: new Map([
        [
          cecilyDef,
          [
            { printingId: cecilyBase, available: 1, flavorName: null },
            { printingId: elevenFoil, available: 1, flavorName: "Eleven, the Mage" },
          ],
        ],
      ]),
      unlimitedBasicPrintingByDef: new Map(),
    },
    1,
    new Map([[elevenNonfoil, "Eleven, the Mage"]]),
  );
  expect(foilOwned.importedCount).toBe(1);
  expect(foilOwned.entries).toEqual([
    { definitionId: cecilyDef, printingId: elevenFoil, quantity: "1", section: "commander" },
  ]);

  // Bare "1 Eleven, the Mage": player only owns Cecily (CR 201.3 equivalent), still fills!
  const uwOwned = reconcileCollectionImportEntries(
    [{ definitionId: cecilyDef, printingId: elevenNonfoil, quantity: "1", section: "commander" }],
    {
      ownedPrintingsByDef: new Map([
        [cecilyDef, [{ printingId: cecilyBase, available: 1, flavorName: null }]],
      ]),
      unlimitedBasicPrintingByDef: new Map(),
    },
    1,
    new Map([[elevenNonfoil, "Eleven, the Mage"]]),
  );
  expect(uwOwned.importedCount).toBe(1);
  expect(uwOwned.entries).toEqual([
    { definitionId: cecilyDef, printingId: cecilyBase, quantity: "1", section: "commander" },
  ]);

  // Explicit "1 Eleven, the Mage (SLD) 343" (not in flexibleFlavorPrintings): stays strict!
  const explicitMissing = reconcileCollectionImportEntries(
    [{ definitionId: cecilyDef, printingId: elevenNonfoil, quantity: "1", section: "commander" }],
    {
      ownedPrintingsByDef: new Map([
        [
          cecilyDef,
          [
            { printingId: elevenFoil, available: 1, flavorName: "Eleven, the Mage" },
            { printingId: cecilyBase, available: 1, flavorName: null },
          ],
        ],
      ]),
      unlimitedBasicPrintingByDef: new Map(),
    },
    1,
  );
  expect(explicitMissing.importedCount).toBe(0);
  expect(explicitMissing.missingCount).toBe(1);
});
