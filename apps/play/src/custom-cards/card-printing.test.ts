import { describe, expect, it } from "bun:test";
import {
  createDefaultPrinting,
  nextAvailableCollectorNumber,
} from "./card-printing";

describe("nextAvailableCollectorNumber", () => {
  it("starts at 001 for an empty set", () => {
    expect(
      nextAvailableCollectorNumber({
        setId: "set-a",
        printingsMap: {},
        currentCardId: null,
        currentPrintings: [],
      }),
    ).toBe("001");
  });

  it("increments sequentially after contiguous numbers", () => {
    const map = {
      c1: [createDefaultPrinting({ setId: "set-a", collectorNumber: "001" })],
      c2: [createDefaultPrinting({ setId: "set-a", collectorNumber: "002" })],
      c3: [createDefaultPrinting({ setId: "set-a", collectorNumber: "003" })],
      c4: [createDefaultPrinting({ setId: "set-a", collectorNumber: "004" })],
      c5: [createDefaultPrinting({ setId: "set-a", collectorNumber: "005" })],
    };
    expect(
      nextAvailableCollectorNumber({
        setId: "set-a",
        printingsMap: map,
        currentCardId: null,
        currentPrintings: [],
      }),
    ).toBe("006");
  });

  it("fills the lowest gap when numbers are missing", () => {
    const map = {
      c1: [createDefaultPrinting({ setId: "set-a", collectorNumber: "1" })],
      c2: [createDefaultPrinting({ setId: "set-a", collectorNumber: "002" })],
      c5: [createDefaultPrinting({ setId: "set-a", collectorNumber: "5" })],
      c6: [createDefaultPrinting({ setId: "set-a", collectorNumber: "006" })],
    };
    expect(
      nextAvailableCollectorNumber({
        setId: "set-a",
        printingsMap: map,
        currentCardId: null,
        currentPrintings: [],
      }),
    ).toBe("003");
  });

  it("parses collector numbers containing letters and ignores other sets", () => {
    const map = {
      c1: [createDefaultPrinting({ setId: "set-a", collectorNumber: "001a" })],
      c2: [createDefaultPrinting({ setId: "set-a", collectorNumber: "P02" })],
      c3: [createDefaultPrinting({ setId: "set-b", collectorNumber: "003" })],
      c4: [createDefaultPrinting({ setId: "set-a", collectorNumber: "004b" })],
    };
    expect(
      nextAvailableCollectorNumber({
        setId: "set-a",
        printingsMap: map,
        currentCardId: null,
        currentPrintings: [],
      }),
    ).toBe("003");
  });

  it("excludes the active printing being updated so switching back does not collide with itself", () => {
    const active = createDefaultPrinting({
      id: "p-active",
      setId: "set-a",
      collectorNumber: "002",
    });
    const map = {
      c1: [createDefaultPrinting({ setId: "set-a", collectorNumber: "001" })],
      "card-curr": [active],
    };
    expect(
      nextAvailableCollectorNumber({
        setId: "set-a",
        printingsMap: map,
        currentCardId: "card-curr",
        currentPrintings: [active],
        excludePrintingId: active.id,
      }),
    ).toBe("002");
  });
});
