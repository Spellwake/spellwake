import { expect, test } from "bun:test";
import { ApplicationApi } from "./application-api";
import { parseDeckIntake } from "./deck-text";
import {
  assembleDeckImport,
  mergeDeckEntries,
  resolveDeckLines,
} from "./deck-resolution";

const id = "10000000-0000-4000-8000-000000000001";
const other = "20000000-0000-4000-8000-000000000001";
const printing = {
  id: other,
  definitionId: id,
  externalPrintingRef: "source",
  rarity: "rare",
  finish: "foil",
  collectorNumber: "123a★/b",
  language: "en",
  set: { id, name: "Set", code: "tst" },
};

test("neutral intake preserves original lines, section and printing hints without allocating identities", () => {
  const source =
    "Deck\r\n2x Literal %_★ (TST) 123a★/b\r\nSideboard:\r\n1 Another";
  const result = parseDeckIntake(source);
  expect(result.status).toBe("success");
  if (result.status === "success") {
    expect(result.lines).toEqual([
      {
        line: 2,
        name: "Literal %_★",
        quantity: "2",
        section: "main",
        sourceText: "2x Literal %_★ (TST) 123a★/b",
        printingHint: { setCode: "TST", collectorNumber: "123a★/b" },
      },
      {
        line: 4,
        name: "Another",
        quantity: "1",
        section: "sideboard",
        sourceText: "1 Another",
        printingHint: null,
      },
    ]);
  }
  for (const invalid of [
    "1 Valid\nnot a card line",
    "0 Invalid",
    "01 Invalid",
    "1 Bad\0name",
    "Deck\nSideboard",
    "1 Card\n".repeat(1001),
  ])
    expect(parseDeckIntake(invalid).status).toBe("fail");
});

test("canonical resolution retains missing and ambiguous lines, deduplicates reads and never falls back from a printing hint", async () => {
  const intake = parseDeckIntake(
    "2 Unique\n3 Unique\n1 Missing\n1 Ambiguous\n1 Specific (TST) 123a★/b",
  );
  if (intake.status !== "success") throw new Error("fixture intake");
  const queries: string[] = [];
  const api = ApplicationApi.create("https://api.example", async (input) => {
    const url = new URL(String(input));
    const name = url.searchParams.get("query") ?? url.searchParams.get("name");
    queries.push(name ?? "");
    const items =
      name === "Unique"
        ? [{ id, name, oracleRef: "oracle" }]
        : name === "Ambiguous"
          ? [
              { id, name, oracleRef: "oracle" },
              { id: other, name, oracleRef: "other-oracle" },
            ]
          : [];
    return Response.json({
      status: "success",
      data: { items, nextCursor: null },
    });
  })!;
  const result = await resolveDeckLines(api, "owner", intake.lines);
  expect(result.map((row) => row.state)).toEqual([
    "resolved",
    "resolved",
    "missing",
    "ambiguous",
    "missing",
  ]);
  expect(queries.filter((name) => name === "Unique")).toHaveLength(1);
  expect(queries.filter((name) => name === "Specific")).toHaveLength(1);
  expect(result.map((row) => row.line.sourceText)).toEqual(
    intake.lines.map((line) => line.sourceText),
  );
  expect(assembleDeckImport(result).status).toBe("fail");
  expect(assembleDeckImport(result.slice(0, 2))).toEqual({
    status: "success",
    entries: [
      { definitionId: id, printingId: null, quantity: "5", section: "main" },
    ],
  });
});

test("printing resolution preserves its exact identity and distinguishes unavailable from missing", async () => {
  const intake = parseDeckIntake("1 Specific (TST) 123a★/b\n1 Offline");
  if (intake.status !== "success") throw new Error("fixture intake");
  const api = ApplicationApi.create("https://api.example", async (input) =>
    new URL(String(input)).pathname === "/v1/cards/printings"
      ? Response.json({
          status: "success",
          data: { items: [printing], nextCursor: null },
        })
      : Response.json(
          { status: "error", message: "Unavailable" },
          { status: 503 },
        ),
  )!;
  const result = await resolveDeckLines(api, "owner", intake.lines);
  expect(result[0]).toMatchObject({
    state: "resolved",
    identity: { definitionId: id, printingId: other },
  });
  expect(result[1]?.state).toBe("unavailable");
  expect(assembleDeckImport(result).status).toBe("fail");
});

test("canonical tuple merging uses exact arithmetic, preserves sections and rejects overflow atomically", () => {
  const entry = {
    definitionId: id,
    printingId: null,
    quantity: "9007199254740993",
    section: "main",
  };
  expect(mergeDeckEntries([entry, entry])).toEqual({
    status: "success",
    entries: [{ ...entry, quantity: "18014398509481986" }],
  });
  const original = [entry, { ...entry, quantity: "9".repeat(78) }];
  const copy = structuredClone(original);
  expect(mergeDeckEntries(original).status).toBe("fail");
  expect(original).toEqual(copy);
  const variants = [
    entry,
    { ...entry, section: "sideboard" },
    { ...entry, printingId: other },
  ];
  expect(mergeDeckEntries(variants)).toEqual({
    status: "success",
    entries: variants,
  });
  expect(mergeDeckEntries([{ ...entry, quantity: "abc" }]).status).toBe("fail");
});

test("batch name resolution preserves exact printingId for alternate/flavor printing names", async () => {
  const intake = parseDeckIntake(
    "1 Godzilla, King of the Monsters\n1 Lightning Bolt",
  );
  if (intake.status !== "success") throw new Error("fixture intake");
  const api = ApplicationApi.create("https://api.example", async (input) => {
    const url = new URL(String(input));
    if (url.pathname === "/v1/cards/resolve-names") {
      return Response.json({
        status: "success",
        data: {
          items: [
            {
              name: "Godzilla, King of the Monsters",
              state: "resolved",
              definitionId: id,
              printingId: other,
            },
            {
              name: "Lightning Bolt",
              state: "resolved",
              definitionId: other,
              printingId: null,
            },
          ],
        },
      });
    }
    return Response.json({ status: "error", message: "Unexpected" }, { status: 500 });
  })!;
  const result = await resolveDeckLines(api, "owner", intake.lines);
  expect(result[0]).toMatchObject({
    state: "resolved",
    identity: { definitionId: id, printingId: other },
  });
  expect(result[1]).toMatchObject({
    state: "resolved",
    identity: { definitionId: other, printingId: null },
  });
});

test("parenthetical alternate names resolve without breaking real parenthetical card names", async () => {
  const bfmId = "30000000-0000-4000-8000-000000000001";
  const rhysticId = "40000000-0000-4000-8000-000000000001";
  const stayWithMePrintId = "40000000-0000-4000-8000-000000000002";
  const fcaFoilPrintId = "40000000-0000-4000-8000-000000000003";
  const counterspellId = "50000000-0000-4000-8000-000000000001";
  const counterspellFlavorPrintId = "50000000-0000-4000-8000-000000000002";

  const intake = parseDeckIntake(
    [
      "1 B.F.M. (Big Furry Monster)",
      "1 Stay with Me (Rhystic Study)",
      "1 Rhystic Study (Stay with Me)",
      "1 Stay with Me (Rhystic Study) (FCA) 31 *F*",
      "1 Custom Proxy Label (Rhystic Study)",
      "1 Arcane Denial Reskin (Counterspell)",
    ].join("\n"),
  );
  if (intake.status !== "success") throw new Error("fixture intake");
  // Single-word 12-char oracle name in parens must NOT be misparsed as a set code.
  expect(intake.lines[5]?.printingHint).toBeNull();
  expect(intake.lines[5]?.name).toBe("Arcane Denial Reskin (Counterspell)");

  const api = ApplicationApi.create("https://api.example", async (input, init) => {
    const url = new URL(String(input));
    if (url.pathname === "/v1/cards/resolve-names") {
      const body = JSON.parse(String(init?.body ?? "{}")) as { names: string[] };
      const items = body.names.map((name) => {
        if (name === "B.F.M. (Big Furry Monster)") {
          return { name, state: "resolved", definitionId: bfmId, printingId: null };
        }
        if (name === "Stay with Me") {
          return {
            name,
            state: "resolved",
            definitionId: rhysticId,
            printingId: stayWithMePrintId,
          };
        }
        if (name === "Rhystic Study") {
          return { name, state: "resolved", definitionId: rhysticId, printingId: null };
        }
        if (name === "Arcane Denial Reskin") {
          return {
            name,
            state: "resolved",
            definitionId: counterspellId,
            printingId: counterspellFlavorPrintId,
          };
        }
        return { name, state: "missing", definitionId: null, printingId: null };
      });
      return Response.json({ status: "success", data: { items } });
    }
    if (url.pathname === "/v1/cards/printings") {
      const name = url.searchParams.get("name");
      const setCode = url.searchParams.get("setCode");
      const cn = url.searchParams.get("collectorNumber");
      if (name === "Stay with Me" && setCode === "FCA" && cn === "31") {
        return Response.json({
          status: "success",
          data: {
            items: [
              {
                ...printing,
                id: fcaFoilPrintId,
                definitionId: rhysticId,
                finish: "foil",
                collectorNumber: "31",
                flavorName: "Stay with Me",
                set: { id, name: "Final Fantasy", code: "FCA" },
              },
            ],
            nextCursor: null,
          },
        });
      }
      return Response.json({ status: "success", data: { items: [], nextCursor: null } });
    }
    return Response.json({ status: "error", message: "Unexpected" }, { status: 500 });
  })!;

  const resolved = await resolveDeckLines(api, "owner", intake.lines);
  expect(
    resolved.map((row) =>
      row.state === "resolved" ? row.identity : row.state,
    ),
  ).toEqual([
    { definitionId: bfmId, printingId: null },
    { definitionId: rhysticId, printingId: stayWithMePrintId },
    { definitionId: rhysticId, printingId: stayWithMePrintId },
    { definitionId: rhysticId, printingId: fcaFoilPrintId },
    { definitionId: rhysticId, printingId: null },
    { definitionId: counterspellId, printingId: counterspellFlavorPrintId },
  ]);
});

test("recovers 2–6 char parenthetical card/flavor names, prefers flavor match on set-only hints, and handles Oracle-first + finish hints", async () => {
  const hazmatId = "60000000-0000-4000-8000-000000000001";
  const kardurId = "60000000-0000-4000-8000-000000000002";
  const chuckyPrintId = "60000000-0000-4000-8000-000000000003";
  const furyId = "60000000-0000-4000-8000-000000000004";
  const ifritPrintId = "60000000-0000-4000-8000-000000000005";
  const zilorthaId = "60000000-0000-4000-8000-000000000006";
  const baseZilorthaPrintId = "60000000-0000-4000-8000-000000000007";
  const godzillaPrintId = "60000000-0000-4000-8000-000000000008";
  const rhysticId = "60000000-0000-4000-8000-000000000009";
  const pcyFoilPrintId = "60000000-0000-4000-8000-000000000010";
  const stayFoilPrintId = "60000000-0000-4000-8000-000000000011";

  const intake = parseDeckIntake(
    [
      "1 Hazmat Suit (Used)",
      "1 Kardur, Doomscourge (Chucky)",
      "1 Ifrit (Fury)",
      "1 Fury (Ifrit)",
      "1 Godzilla, King of the Monsters (IKO)",
      "1 Rhystic Study (Stay with Me) *F*",
    ].join("\n"),
  );
  if (intake.status !== "success") throw new Error("fixture intake");

  const api = ApplicationApi.create("https://api.example", async (input, init) => {
    const url = new URL(String(input));
    if (url.pathname === "/v1/cards/resolve-names") {
      const body = JSON.parse(String(init?.body ?? "{}")) as { names: string[] };
      const items = body.names.map((name) => {
        if (name === "Hazmat Suit (Used)") {
          return { name, state: "resolved", definitionId: hazmatId, printingId: null };
        }
        if (name === "Kardur, Doomscourge") {
          return { name, state: "resolved", definitionId: kardurId, printingId: null };
        }
        if (name === "Chucky") {
          return { name, state: "resolved", definitionId: kardurId, printingId: chuckyPrintId };
        }
        if (name === "Fury") {
          return { name, state: "resolved", definitionId: furyId, printingId: null };
        }
        if (name === "Ifrit") {
          return { name, state: "resolved", definitionId: furyId, printingId: ifritPrintId };
        }
        return { name, state: "missing", definitionId: null, printingId: null };
      });
      return Response.json({ status: "success", data: { items } });
    }
    if (url.pathname === "/v1/cards/printings") {
      const name = url.searchParams.get("name");
      const setCode = url.searchParams.get("setCode");
      if (name === "Godzilla, King of the Monsters" && setCode === "IKO") {
        // Simulate server returning both base #275 and reskin #375 in the same set.
        return Response.json({
          status: "success",
          data: {
            items: [
              {
                ...printing,
                id: baseZilorthaPrintId,
                definitionId: zilorthaId,
                finish: "nonfoil",
                collectorNumber: "275",
                flavorName: null,
                set: { id, name: "Ikoria", code: "IKO" },
              },
              {
                ...printing,
                id: godzillaPrintId,
                definitionId: zilorthaId,
                finish: "nonfoil",
                collectorNumber: "375",
                flavorName: "Godzilla, King of the Monsters",
                set: { id, name: "Ikoria", code: "IKO" },
              },
            ],
            nextCursor: null,
          },
        });
      }
      if (name === "Rhystic Study" && !setCode) {
        return Response.json({
          status: "success",
          data: {
            items: [
              {
                ...printing,
                id: pcyFoilPrintId,
                definitionId: rhysticId,
                finish: "foil",
                collectorNumber: "45",
                flavorName: null,
                set: { id, name: "Prophecy", code: "PCY" },
              },
            ],
            nextCursor: null,
          },
        });
      }
      if (name === "Stay with Me" && !setCode) {
        return Response.json({
          status: "success",
          data: {
            items: [
              {
                ...printing,
                id: stayFoilPrintId,
                definitionId: rhysticId,
                finish: "foil",
                collectorNumber: "31",
                flavorName: "Stay with Me",
                set: { id, name: "Final Fantasy", code: "FCA" },
              },
            ],
            nextCursor: null,
          },
        });
      }
      return Response.json({ status: "success", data: { items: [], nextCursor: null } });
    }
    return Response.json({ status: "error", message: "Unexpected" }, { status: 500 });
  })!;

  const resolved = await resolveDeckLines(api, "owner", intake.lines);
  expect(
    resolved.map((row) =>
      row.state === "resolved" ? row.identity : row.state,
    ),
  ).toEqual([
    { definitionId: hazmatId, printingId: null },
    { definitionId: kardurId, printingId: chuckyPrintId },
    { definitionId: furyId, printingId: ifritPrintId },
    { definitionId: furyId, printingId: ifritPrintId },
    { definitionId: zilorthaId, printingId: godzillaPrintId },
    { definitionId: rhysticId, printingId: stayFoilPrintId },
  ]);
});
