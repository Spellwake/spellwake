import { describe, expect, test } from "bun:test";
import {
  addCopy,
  addCopyWithSpillover,
  assignLinePrinting,
  assignRole,
  clearRole,
  type DeckLine,
  exportDeckText,
  groupSection,
  incrementLineWithSpillover,
  moveAll,
  reconcileCollectionDeckLines,
  roleFor,
  sectionCount,
  setCopies,
  setLineCopiesWithSpillover,
} from "./deck-draft";
import { readDeckIntake } from "./deck-text";

const row = (
  id: string,
  name: string,
  quantity: string,
  section: DeckLine["section"] = "main",
): DeckLine => ({ id, name, quantity, section });
const facts: Record<string, { type: string; manaValue: number }> = {
  "Goblin Matron": { type: "Creature — Goblin", manaValue: 3 },
  "Skirk Prospector": { type: "Creature — Goblin", manaValue: 1 },
  Shock: { type: "Instant", manaValue: 1 },
  Mountain: { type: "Basic Land — Mountain", manaValue: 0 },
};
const lookup = (name: string) => facts[name];

describe("deck draft", () => {
  test("adding merges into the card's row in that section only", () => {
    const start = [row("a", "Shock", "3"), row("b", "Shock", "1", "sideboard")];
    const next = addCopy(start, "shock", "main", () => "new");
    expect(next).toHaveLength(2);
    expect(next[0]?.quantity).toBe("4");
    expect(next[1]?.quantity).toBe("1");
    expect(
      addCopy(start, "Mountain", "considering", () => "new"),
    ).toContainEqual(row("new", "Mountain", "1", "considering"));
  });

  test("zero copies removes the row and large counts stay exact", () => {
    const start = [row("a", "Shock", "1")];
    expect(setCopies(start, "a", 0n)).toEqual([]);
    const huge = 10n ** 30n;
    expect(setCopies(start, "a", huge)[0]?.quantity).toBe(String(huge));
  });

  test("moving every copy merges with the card already in the destination", () => {
    const start = [row("a", "Shock", "3"), row("b", "Shock", "2", "sideboard")];
    const merged = moveAll(start, "a", "sideboard");
    expect(merged).toEqual([row("b", "Shock", "5", "sideboard")]);
    expect(moveAll(start, "a", "considering")[0]).toEqual(
      row("a", "Shock", "3", "considering"),
    );
    expect(sectionCount(merged, "main")).toBe(0n);
    expect(sectionCount(merged, "sideboard")).toBe(5n);
  });

  test("groups follow type order and sort inside each group", () => {
    const entries = [
      row("1", "Mountain", "20"),
      row("2", "Shock", "4"),
      row("3", "Goblin Matron", "4"),
      row("4", "Skirk Prospector", "4"),
      row("5", "Unlisted Card", "1"),
      row("6", "Shock", "2", "sideboard"),
    ];
    const byType = groupSection(
      entries,
      "main",
      { groupBy: "type", sortBy: "name" },
      lookup,
    );
    expect(byType.map((group) => group.label)).toEqual([
      "Creatures",
      "Instants",
      "Lands",
      "Other",
    ]);
    expect(byType[0]?.count).toBe(8n);
    expect(byType[0]?.entries.map((entry) => entry.name)).toEqual([
      "Goblin Matron",
      "Skirk Prospector",
    ]);
    const byMana = groupSection(
      entries,
      "main",
      { groupBy: "type", sortBy: "mana" },
      lookup,
    );
    expect(byMana[0]?.entries[0]?.name).toBe("Skirk Prospector");
    expect(
      groupSection(
        entries,
        "main",
        { groupBy: "mana", sortBy: "name" },
        lookup,
      ).map((group) => group.label),
    ).toEqual([
      "Mana value 0",
      "Mana value 1",
      "Mana value 3",
      "Unknown mana value",
    ]);
  });

  test("a role takes one copy and returns it to Main when cleared", () => {
    const start = [row("a", "Krenko, Mob Boss", "2")];
    const assigned = assignRole(
      start,
      { entryId: "a" },
      "commander",
      () => "role",
    );
    expect(assigned).toEqual([
      row("a", "Krenko, Mob Boss", "1"),
      row("role", "Krenko, Mob Boss", "1", "commander"),
    ]);
    expect(clearRole(assigned, "role", () => "new")).toEqual([
      row("a", "Krenko, Mob Boss", "2"),
    ]);
    const last = assignRole(
      [row("a", "Krenko, Mob Boss", "1")],
      { entryId: "a" },
      "commander",
      () => "role",
    );
    expect(last).toEqual([row("role", "Krenko, Mob Boss", "1", "commander")]);
    expect(
      assignRole([], { name: "Krenko, Mob Boss" }, "commander", () => "role"),
    ).toEqual([row("role", "Krenko, Mob Boss", "1", "commander")]);
  });

  test("export keeps sections and quantities, with headings only when needed", () => {
    expect(
      exportDeckText([row("a", "Shock", "4"), row("b", "Mountain", "20")]),
    ).toBe("4 Shock\n20 Mountain");
    expect(
      exportDeckText([
        row("a", "Shock", "4"),
        row("b", "Abrade", "2", "sideboard"),
        row("c", "Krenko, Mob Boss", "1", "commander"),
      ]),
    ).toBe(
      "Commander\n1 Krenko, Mob Boss\n\nDeck\n4 Shock\n\nSideboard\n2 Abrade",
    );
  });

  test("export adds a printing hint only where the printing is known", () => {
    const printings: Record<string, { set: string; number: string }> = {
      "Lightning Bolt": { set: "MSC", number: "806" },
    };
    expect(
      exportDeckText(
        [row("a", "Lightning Bolt", "4"), row("b", "Mountain", "20")],
        ({ name }) => printings[name],
      ),
    ).toBe("4 Lightning Bolt (MSC) 806\n20 Mountain");
  });

  test("roles come from the printed card and the format", () => {
    const krenko = { type: "Legendary Creature — Goblin Warrior", rules: "" };
    const jegantha = {
      type: "Legendary Creature — Elemental Elk",
      rules:
        "Companion — No card in your starting deck has more than one of the same mana symbol in its mana cost.",
    };
    expect(roleFor(krenko, "Commander")).toBe("commander");
    expect(roleFor(krenko, "Modern")).toBeNull();
    expect(roleFor(jegantha, "Modern")).toBe("companion");
    expect(
      roleFor({ type: "Legendary Artifact", rules: "" }, "Commander"),
    ).toBeNull();
    expect(
      roleFor({ type: "Creature — Goblin", rules: "" }, "Commander"),
    ).toBeNull();
    expect(roleFor(undefined, "Commander")).toBeNull();
  });

  test("an exported list reads back through the importer unchanged", () => {
    const printings: Record<string, { set: string; number: string }> = {
      "Krenko, Mob Boss": { set: "DDT", number: "52" },
      "Mogg War Marshal": { set: "PLST", number: "DMR-131" },
      "Krenko's Command": { set: "CLU", number: "139" },
    };
    const text = exportDeckText(
      [
        row("a", "Krenko, Mob Boss", "1", "commander"),
        row("b", "Mogg War Marshal", "4"),
        row("c", "Mountain", "20"),
        row("d", "Krenko's Command", "2", "sideboard"),
        row("e", "Goblin Guide", "1", "considering"),
      ],
      ({ name }) => printings[name],
    );
    const { lines, errors } = readDeckIntake(text);
    expect(errors).toEqual([]);
    expect(
      lines.map(({ quantity, name, section, printingHint }) => ({
        quantity,
        name,
        section,
        printingHint,
      })),
    ).toEqual([
      {
        quantity: "1",
        name: "Krenko, Mob Boss",
        section: "commander",
        printingHint: { setCode: "DDT", collectorNumber: "52" },
      },
      {
        quantity: "4",
        name: "Mogg War Marshal",
        section: "main",
        printingHint: { setCode: "PLST", collectorNumber: "DMR-131" },
      },
      { quantity: "20", name: "Mountain", section: "main", printingHint: null },
      {
        quantity: "2",
        name: "Krenko's Command",
        section: "sideboard",
        printingHint: { setCode: "CLU", collectorNumber: "139" },
      },
      {
        quantity: "1",
        name: "Goblin Guide",
        section: "considering",
        printingHint: null,
      },
    ]);
  });

  test("a card's identity follows it through every edit", () => {
    const bolt = { definitionId: "d-bolt", printingId: "p-bolt" };
    const krenko = { definitionId: "d-krenko", printingId: null };
    const start: DeckLine[] = [
      { ...row("a", "Lightning Bolt", "2"), card: bolt },
    ];
    const added = addCopy(start, "Krenko, Mob Boss", "main", () => "b", krenko);
    expect(added[1]?.card).toEqual(krenko);
    const moved = moveAll(added, "a", "sideboard");
    expect(moved[0]).toMatchObject({ section: "sideboard", card: bolt });
    const led = assignRole(moved, { entryId: "b" }, "commander", () => "c");
    expect(led.find((line) => line.section === "commander")?.card).toEqual(
      krenko,
    );
    const back = clearRole(led, "c", () => "d");
    expect(back.find((line) => line.name === "Krenko, Mob Boss")).toMatchObject(
      {
        section: "main",
        card: krenko,
      },
    );
    expect(
      assignRole(
        [],
        { name: "Krenko, Mob Boss", card: krenko },
        "commander",
        () => "e",
      )[0]?.card,
    ).toEqual(krenko);
  });
});

describe("printing auto-split, auto-condense, and spillover", () => {
  const mkId = () => {
    let n = 0;
    return () => `gen-${++n}`;
  };
  const cardRow = (
    id: string,
    name: string,
    quantity: string,
    printingId: string | null,
    section: DeckLine["section"] = "main",
    definitionId = "def-bolt",
  ): DeckLine => ({
    id,
    name,
    quantity,
    section,
    card: { definitionId, printingId },
  });

  test("1. Collection exact-fit swap moves entire row and preserves selection", () => {
    const start = [cardRow("a", "Lightning Bolt", "3", "p-nonfoil")];
    const res = assignLinePrinting({
      entries: start,
      entryId: "a",
      definitionId: "def-bolt",
      targetPrintingId: "p-alt",
      mode: "collection",
      availablePrintings: [
        { printingId: "p-alt", ownedCopies: 4 },
        { printingId: "p-nonfoil", ownedCopies: 3 },
      ],
      newId: mkId(),
    });
    expect(res.selectedEntryId).toBe("a");
    expect(res.entries).toEqual([cardRow("a", "Lightning Bolt", "3", "p-alt")]);
  });

  test("2. Collection auto-split moves owned cap to foil and keeps remainder on original printing", () => {
    const start = [cardRow("a", "Lightning Bolt", "3", "p-nonfoil")];
    const res = assignLinePrinting({
      entries: start,
      entryId: "a",
      definitionId: "def-bolt",
      targetPrintingId: "p-foil",
      mode: "collection",
      availablePrintings: [
        { printingId: "p-nonfoil", ownedCopies: 3 },
        { printingId: "p-foil", ownedCopies: 1 },
      ],
      newId: mkId(),
    });
    expect(res.entries).toEqual([
      cardRow("a", "Lightning Bolt", "2", "p-nonfoil"),
      cardRow("gen-1", "Lightning Bolt", "1", "p-foil"),
    ]);
    expect(res.selectedEntryId).toBe("gen-1");
  });

  test("3. Collection auto-split with unset source printing waterfalls across multiple owned printings", () => {
    const start = [cardRow("a", "Lightning Bolt", "4", null)];
    const res = assignLinePrinting({
      entries: start,
      entryId: "a",
      definitionId: "def-bolt",
      targetPrintingId: "p-foil",
      mode: "collection",
      availablePrintings: [
        { printingId: "p-a", ownedCopies: 2 },
        { printingId: "p-b", ownedCopies: 2 },
        { printingId: "p-foil", ownedCopies: 1 },
      ],
      newId: mkId(),
    });
    expect(res.selectedEntryId).toBe("gen-1");
    expect(res.entries).toEqual([
      cardRow("a", "Lightning Bolt", "2", "p-a"),
      cardRow("gen-2", "Lightning Bolt", "1", "p-b"),
      cardRow("gen-1", "Lightning Bolt", "1", "p-foil"),
    ]);
  });

  test("4. Collection auto-condense merges matching printing in same section", () => {
    const start = [
      cardRow("a", "Lightning Bolt", "2", "p-nonfoil"),
      cardRow("b", "Lightning Bolt", "1", "p-foil"),
    ];
    const res = assignLinePrinting({
      entries: start,
      entryId: "b",
      definitionId: "def-bolt",
      targetPrintingId: "p-nonfoil",
      mode: "collection",
      availablePrintings: [
        { printingId: "p-nonfoil", ownedCopies: 3 },
        { printingId: "p-foil", ownedCopies: 1 },
      ],
      newId: mkId(),
    });
    expect(res.selectedEntryId).toBe("a");
    expect(res.entries).toEqual([
      cardRow("a", "Lightning Bolt", "3", "p-nonfoil"),
    ]);
  });

  test("5. Collection partial move + auto-condense merges available delta and keeps leftover", () => {
    const start = [
      cardRow("a", "Lightning Bolt", "2", "p-a"),
      cardRow("b", "Lightning Bolt", "2", "p-b"),
    ];
    const res = assignLinePrinting({
      entries: start,
      entryId: "b",
      definitionId: "def-bolt",
      targetPrintingId: "p-a",
      mode: "collection",
      availablePrintings: [
        { printingId: "p-a", ownedCopies: 3 },
        { printingId: "p-b", ownedCopies: 2 },
      ],
      newId: mkId(),
    });
    expect(res.selectedEntryId).toBe("a");
    expect(res.entries).toEqual([
      cardRow("a", "Lightning Bolt", "3", "p-a"),
      cardRow("b", "Lightning Bolt", "1", "p-b"),
    ]);
  });

  test("6. Collection swap is a no-op when target printing is exhausted across Main + Sideboard", () => {
    const start = [
      cardRow("a", "Lightning Bolt", "2", "p-foil", "main"),
      cardRow("b", "Lightning Bolt", "1", "p-foil", "sideboard"),
      cardRow("c", "Lightning Bolt", "1", "p-nonfoil", "main"),
    ];
    const res = assignLinePrinting({
      entries: start,
      entryId: "c",
      definitionId: "def-bolt",
      targetPrintingId: "p-foil",
      mode: "collection",
      availablePrintings: [
        { printingId: "p-foil", ownedCopies: 3 },
        { printingId: "p-nonfoil", ownedCopies: 2 },
      ],
      newId: mkId(),
    });
    expect(res.selectedEntryId).toBe("c");
    expect(res.entries).toEqual(start);
  });

  test("7. Collection swap never merges rows across Main and Sideboard", () => {
    const start = [
      cardRow("a", "Lightning Bolt", "1", "p-foil", "sideboard"),
      cardRow("b", "Lightning Bolt", "2", "p-nonfoil", "main"),
    ];
    const res = assignLinePrinting({
      entries: start,
      entryId: "b",
      definitionId: "def-bolt",
      targetPrintingId: "p-foil",
      mode: "collection",
      availablePrintings: [
        { printingId: "p-foil", ownedCopies: 3 },
        { printingId: "p-nonfoil", ownedCopies: 2 },
      ],
      newId: mkId(),
    });
    expect(res.selectedEntryId).toBe("b");
    expect(res.entries).toEqual([
      cardRow("a", "Lightning Bolt", "1", "p-foil", "sideboard"),
      cardRow("b", "Lightning Bolt", "2", "p-foil", "main"),
    ]);
  });

  test("8. Open Play swaps unlimited copies and still auto-condenses matching printings", () => {
    const start = [
      cardRow("a", "Lightning Bolt", "3", "p-a"),
      cardRow("b", "Lightning Bolt", "1", "p-b"),
    ];
    const res = assignLinePrinting({
      entries: start,
      entryId: "a",
      definitionId: "def-bolt",
      targetPrintingId: "p-b",
      mode: "open",
      availablePrintings: [
        { printingId: "p-a", ownedCopies: null },
        { printingId: "p-b", ownedCopies: null },
      ],
      newId: mkId(),
    });
    expect(res.selectedEntryId).toBe("b");
    expect(res.entries).toEqual([
      cardRow("b", "Lightning Bolt", "4", "p-b"),
    ]);
  });

  test("9. + increment spills across owned printings and stops when total owned is exhausted", () => {
    const printings = [
      { printingId: "p-a", ownedCopies: 2 },
      { printingId: "p-b", ownedCopies: 2 },
      { printingId: "p-foil", ownedCopies: 1 },
    ];
    const nextId = mkId();
    let entries: DeckLine[] = [cardRow("a", "Lightning Bolt", "2", "p-a")];

    entries = incrementLineWithSpillover({
      entries,
      entryId: "a",
      definitionId: "def-bolt",
      mode: "collection",
      availablePrintings: printings,
      newId: nextId,
    }).entries;
    expect(entries).toEqual([
      cardRow("a", "Lightning Bolt", "2", "p-a"),
      cardRow("gen-1", "Lightning Bolt", "1", "p-b"),
    ]);

    entries = incrementLineWithSpillover({
      entries,
      entryId: "a",
      definitionId: "def-bolt",
      mode: "collection",
      availablePrintings: printings,
      newId: nextId,
    }).entries;
    expect(entries).toEqual([
      cardRow("a", "Lightning Bolt", "2", "p-a"),
      cardRow("gen-1", "Lightning Bolt", "2", "p-b"),
    ]);

    entries = incrementLineWithSpillover({
      entries,
      entryId: "a",
      definitionId: "def-bolt",
      mode: "collection",
      availablePrintings: printings,
      newId: nextId,
    }).entries;
    expect(entries).toEqual([
      cardRow("a", "Lightning Bolt", "2", "p-a"),
      cardRow("gen-1", "Lightning Bolt", "2", "p-b"),
      cardRow("gen-2", "Lightning Bolt", "1", "p-foil"),
    ]);

    // Exhausted: no oversubscription
    const exhausted = incrementLineWithSpillover({
      entries,
      entryId: "a",
      definitionId: "def-bolt",
      mode: "collection",
      availablePrintings: printings,
      newId: nextId,
    }).entries;
    expect(exhausted).toEqual(entries);
  });

  test("10. Direct quantity typing (setLineCopiesWithSpillover) caps active printing and spills remainder", () => {
    const start = [cardRow("a", "Lightning Bolt", "1", "p-foil")];
    const res = setLineCopiesWithSpillover({
      entries: start,
      entryId: "a",
      targetCopies: 4n,
      definitionId: "def-bolt",
      mode: "collection",
      availablePrintings: [
        { printingId: "p-a", ownedCopies: 2 },
        { printingId: "p-b", ownedCopies: 2 },
        { printingId: "p-foil", ownedCopies: 1 },
      ],
      newId: mkId(),
    });
    expect(res.entries).toEqual([
      cardRow("a", "Lightning Bolt", "1", "p-foil"),
      cardRow("gen-1", "Lightning Bolt", "2", "p-a"),
      cardRow("gen-2", "Lightning Bolt", "1", "p-b"),
    ]);
  });

  test("11. Direct quantity decrease reduces or removes only the edited row", () => {
    const start = [
      cardRow("a", "Lightning Bolt", "2", "p-a"),
      cardRow("b", "Lightning Bolt", "1", "p-foil"),
    ];
    const reduced = setLineCopiesWithSpillover({
      entries: start,
      entryId: "a",
      targetCopies: 1n,
      definitionId: "def-bolt",
      mode: "collection",
      availablePrintings: [
        { printingId: "p-a", ownedCopies: 2 },
        { printingId: "p-foil", ownedCopies: 1 },
      ],
      newId: mkId(),
    }).entries;
    expect(reduced).toEqual([
      cardRow("a", "Lightning Bolt", "1", "p-a"),
      cardRow("b", "Lightning Bolt", "1", "p-foil"),
    ]);

    const removed = setLineCopiesWithSpillover({
      entries: reduced,
      entryId: "b",
      targetCopies: 0n,
      definitionId: "def-bolt",
      mode: "collection",
      availablePrintings: [],
      newId: mkId(),
    }).entries;
    expect(removed).toEqual([cardRow("a", "Lightning Bolt", "1", "p-a")]);
  });

  test("12. moveAll preserves distinct printings and merges identical printings in destination", () => {
    const start = [
      cardRow("a", "Lightning Bolt", "2", "p-nonfoil", "sideboard"),
      cardRow("b", "Lightning Bolt", "1", "p-foil", "main"),
      cardRow("c", "Lightning Bolt", "1", "p-nonfoil", "main"),
    ];
    const movedFoil = moveAll(start, "b", "sideboard");
    expect(movedFoil).toEqual([
      cardRow("a", "Lightning Bolt", "2", "p-nonfoil", "sideboard"),
      cardRow("b", "Lightning Bolt", "1", "p-foil", "sideboard"),
      cardRow("c", "Lightning Bolt", "1", "p-nonfoil", "main"),
    ]);
    const mergedNonfoil = moveAll(movedFoil, "c", "sideboard");
    expect(mergedNonfoil).toEqual([
      cardRow("a", "Lightning Bolt", "3", "p-nonfoil", "sideboard"),
      cardRow("b", "Lightning Bolt", "1", "p-foil", "sideboard"),
    ]);
  });

  test("13. addCopy merges same printing and keeps distinct printings separate", () => {
    const start = [cardRow("a", "Lightning Bolt", "2", "p-nonfoil")];
    const addedFoil = addCopy(
      start,
      "Lightning Bolt",
      "main",
      () => "b",
      { definitionId: "def-bolt", printingId: "p-foil" },
    );
    expect(addedFoil).toEqual([
      cardRow("a", "Lightning Bolt", "2", "p-nonfoil"),
      cardRow("b", "Lightning Bolt", "1", "p-foil"),
    ]);
    const addedNonfoil = addCopy(
      addedFoil,
      "Lightning Bolt",
      "main",
      () => "c",
      { definitionId: "def-bolt", printingId: "p-nonfoil" },
    );
    expect(addedNonfoil).toEqual([
      cardRow("a", "Lightning Bolt", "3", "p-nonfoil"),
      cardRow("b", "Lightning Bolt", "1", "p-foil"),
    ]);
  });

  test("14. Same-printing swap and unknown entryId are safe no-ops", () => {
    const start = [cardRow("a", "Lightning Bolt", "2", "p-a")];
    expect(
      assignLinePrinting({
        entries: start,
        entryId: "a",
        definitionId: "def-bolt",
        targetPrintingId: "p-a",
        mode: "collection",
        availablePrintings: [{ printingId: "p-a", ownedCopies: 2 }],
        newId: mkId(),
      }),
    ).toEqual({ entries: start, selectedEntryId: "a" });
    expect(
      assignLinePrinting({
        entries: start,
        entryId: "missing",
        definitionId: "def-bolt",
        targetPrintingId: "p-b",
        mode: "collection",
        availablePrintings: [{ printingId: "p-b", ownedCopies: 2 }],
        newId: mkId(),
      }),
    ).toEqual({ entries: start, selectedEntryId: "missing" });
  });

  test("15. Stale/unowned fallback never silently drops copies", () => {
    const start = [cardRow("a", "Lightning Bolt", "4", "p-old")];
    const res = assignLinePrinting({
      entries: start,
      entryId: "a",
      definitionId: "def-bolt",
      targetPrintingId: "p-foil",
      mode: "collection",
      availablePrintings: [
        { printingId: "p-foil", ownedCopies: 1 },
        { printingId: "p-old", ownedCopies: 1 },
      ],
      newId: mkId(),
    });
    const total = res.entries.reduce((sum, e) => sum + BigInt(e.quantity), 0n);
    expect(total).toBe(4n);
    expect(res.entries.find((e) => e.card?.printingId === "p-foil")?.quantity).toBe("1");
    expect(res.entries.find((e) => e.card?.printingId === "p-old")?.quantity).toBe("3");
  });

  test("16. All printing operations preserve immutability (never mutate input DeckLine objects)", () => {
    const a = Object.freeze(cardRow("a", "Lightning Bolt", "2", "p-a"));
    const b = Object.freeze(cardRow("b", "Lightning Bolt", "2", "p-b"));
    const start = Object.freeze([a, b]);
    const printings = [
      { printingId: "p-a", ownedCopies: 3 },
      { printingId: "p-b", ownedCopies: 2 },
    ];
    const swapped = assignLinePrinting({
      entries: start,
      entryId: "b",
      definitionId: "def-bolt",
      targetPrintingId: "p-a",
      mode: "collection",
      availablePrintings: printings,
      newId: mkId(),
    });
    expect(swapped.entries[0]?.quantity).toBe("3");
    expect(a.quantity).toBe("2");
    expect(b.quantity).toBe("2");
  });

  test("17. Huge typed quantity completes in O(P) time without hanging", () => {
    const start = [cardRow("a", "Mountain", "1", "p-mtn")];
    const t0 = performance.now();
    const res = setLineCopiesWithSpillover({
      entries: start,
      entryId: "a",
      targetCopies: 999_999_999n,
      definitionId: "def-mtn",
      mode: "collection",
      availablePrintings: [{ printingId: "p-mtn", ownedCopies: null }],
      newId: mkId(),
    });
    expect(performance.now() - t0).toBeLessThan(50);
    expect(res.entries).toEqual([cardRow("a", "Mountain", "999999999", "p-mtn")]);
  });

  test("18. considering section does not consume owned printing capacity for active deck sections", () => {
    const start = [
      cardRow("a", "Lightning Bolt", "1", "p-foil", "considering"),
      cardRow("b", "Lightning Bolt", "1", "p-nonfoil", "main"),
    ];
    const res = assignLinePrinting({
      entries: start,
      entryId: "b",
      definitionId: "def-bolt",
      targetPrintingId: "p-foil",
      mode: "collection",
      availablePrintings: [
        { printingId: "p-foil", ownedCopies: 1 },
        { printingId: "p-nonfoil", ownedCopies: 2 },
      ],
      newId: mkId(),
    });
    expect(res.entries).toEqual([
      cardRow("a", "Lightning Bolt", "1", "p-foil", "considering"),
      cardRow("b", "Lightning Bolt", "1", "p-foil", "main"),
    ]);
  });

  test("19. Incrementing a printingId:null row merges into existing row holding fallback printing", () => {
    const start = [
      cardRow("a", "Lightning Bolt", "1", "p-a"),
      cardRow("b", "Lightning Bolt", "1", null),
    ];
    const res = incrementLineWithSpillover({
      entries: start,
      entryId: "b",
      definitionId: "def-bolt",
      mode: "collection",
      availablePrintings: [{ printingId: "p-a", ownedCopies: 4 }],
      newId: mkId(),
    });
    expect(res.entries).toEqual([
      cardRow("a", "Lightning Bolt", "3", "p-a"),
    ]);
    expect(res.selectedEntryId).toBe("a");
  });

  test("20. addCopyWithSpillover from Search respects owned caps and spills across printings", () => {
    const printings = [
      { printingId: "p-foil", ownedCopies: 1 },
      { printingId: "p-a", ownedCopies: 2 },
    ];
    const nextId = mkId();
    let entries: DeckLine[] = [];

    // 1st add takes p-foil (1/1)
    let r = addCopyWithSpillover({
      entries,
      name: "Lightning Bolt",
      section: "main",
      card: { definitionId: "def-bolt", printingId: "p-foil" },
      mode: "collection",
      availablePrintings: printings,
      newId: nextId,
    });
    entries = r.entries;
    expect(r.added).toBe(1n);
    expect(entries).toEqual([cardRow("gen-1", "Lightning Bolt", "1", "p-foil")]);

    // 2nd add spills to p-a (1/2)
    r = addCopyWithSpillover({
      entries,
      name: "Lightning Bolt",
      section: "main",
      card: { definitionId: "def-bolt", printingId: "p-foil" },
      mode: "collection",
      availablePrintings: printings,
      newId: nextId,
    });
    entries = r.entries;
    expect(r.added).toBe(1n);
    expect(entries).toEqual([
      cardRow("gen-1", "Lightning Bolt", "1", "p-foil"),
      cardRow("gen-2", "Lightning Bolt", "1", "p-a"),
    ]);

    // 3rd add increments p-a (2/2)
    r = addCopyWithSpillover({
      entries,
      name: "Lightning Bolt",
      section: "main",
      card: { definitionId: "def-bolt", printingId: "p-foil" },
      mode: "collection",
      availablePrintings: printings,
      newId: nextId,
    });
    entries = r.entries;
    expect(r.added).toBe(1n);
    expect(entries).toEqual([
      cardRow("gen-1", "Lightning Bolt", "1", "p-foil"),
      cardRow("gen-2", "Lightning Bolt", "2", "p-a"),
    ]);

    // 4th add exhausted -> added 0n
    r = addCopyWithSpillover({
      entries,
      name: "Lightning Bolt",
      section: "main",
      card: { definitionId: "def-bolt", printingId: "p-foil" },
      mode: "collection",
      availablePrintings: printings,
      newId: nextId,
    });
    expect(r.added).toBe(0n);
    expect(r.entries).toEqual(entries);
  });

  test("21. Collection add with unowned default printingId spills to owned printings instead of adding unowned", () => {
    const res = addCopyWithSpillover({
      entries: [],
      name: "Lightning Bolt",
      section: "main",
      card: { definitionId: "def-bolt", printingId: "p-unowned-canonical" },
      mode: "collection",
      availablePrintings: [
        { printingId: "p-owned-foil", ownedCopies: 1 },
        { printingId: "p-owned-alt", ownedCopies: 2 },
      ],
      newId: mkId(),
    });
    expect(res.added).toBe(1n);
    expect(res.entries).toEqual([
      cardRow("gen-1", "Lightning Bolt", "1", "p-owned-foil"),
    ]);
  });

  test("22. reconcileCollectionDeckLines removes unowned cards, trims sideboard first, and preserves unlimited basics & considering", () => {
    const entries: DeckLine[] = [
      cardRow("c1", "Lightning Bolt", "2", "p-bolt", "main"),
      cardRow("c2", "Lightning Bolt", "2", "p-bolt", "sideboard"),
      cardRow("c3", "Gone Card", "3", "p-gone", "main"),
      cardRow("c4", "Forest", "10", "p-forest", "main"),
      cardRow("c5", "Wishlist Card", "2", "p-wish", "considering"),
    ];
    const owned = new Map<string, number>([["p-bolt", 3]]);
    const res = reconcileCollectionDeckLines(
      entries,
      owned,
      (line) => line.name === "Forest",
    );
    expect(res.removedCopies).toBe(4); // 1 Bolt trimmed from sideboard + 3 Gone Card removed
    expect(res.lines).toEqual([
      cardRow("c1", "Lightning Bolt", "2", "p-bolt", "main"),
      cardRow("c2", "Lightning Bolt", "1", "p-bolt", "sideboard"),
      cardRow("c4", "Forest", "10", "p-forest", "main"),
      cardRow("c5", "Wishlist Card", "2", "p-wish", "considering"),
    ]);
  });

  test("23. reconcileCollectionDeckLines preserves commander before main before sideboard", () => {
    const entries: DeckLine[] = [
      cardRow("s1", "Atraxa", "1", "p-atraxa", "sideboard"),
      cardRow("m1", "Atraxa", "2", "p-atraxa", "main"),
      cardRow("cmd", "Atraxa", "1", "p-atraxa", "commander"),
    ];
    const res = reconcileCollectionDeckLines(
      entries,
      new Map([["p-atraxa", 2]]),
      () => false,
    );
    expect(res.removedCopies).toBe(2);
    expect(res.lines).toEqual([
      cardRow("m1", "Atraxa", "1", "p-atraxa", "main"),
      cardRow("cmd", "Atraxa", "1", "p-atraxa", "commander"),
    ]);
  });

  test("24. reconcileCollectionDeckLines removes null-printing and unowned collectible basics, and is a no-op when fully owned", () => {
    const entries: DeckLine[] = [
      row("n1", "Unresolved Card", "2", "main"),
      cardRow("f1", "Forest", "3", "p-alpha-forest", "main"),
      cardRow("b1", "Shock", "2", "p-shock", "main"),
    ];
    const res = reconcileCollectionDeckLines(
      entries,
      new Map([["p-shock", 2]]),
      () => false,
    );
    expect(res.removedCopies).toBe(5);
    expect(res.lines).toEqual([cardRow("b1", "Shock", "2", "p-shock", "main")]);

    const noop = reconcileCollectionDeckLines(
      res.lines,
      new Map([["p-shock", 4]]),
      () => false,
    );
    expect(noop.removedCopies).toBe(0);
    expect(noop.lines).toEqual(res.lines);
  });
});
