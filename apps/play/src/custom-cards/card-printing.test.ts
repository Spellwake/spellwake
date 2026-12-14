import { describe, expect, it } from "bun:test";
import {
  CUSTOM_FOIL_FINISHES,
  hydrateImportedPrintingAndSet,
  updatePrintingStyle,
  BUILTIN_SET_ICONS,
  PICKER_BUILTIN_SET_ICONS,
  buildSpellwakeSetSymbolPath,
  createDefaultPrinting,
  nextAvailableCollectorNumber,
  resolveBuiltinSetIconId,
} from "./card-printing";

import { FOIL_FINISH_SPECS, ORIGINAL_FRAME_FOIL, parseCardTreatment } from "../cosmetics/card-foils";

describe("studio foil printing", () => {
  it("offers every material and resolves each label to its own shader", () => {
    for (const spec of Object.values(FOIL_FINISH_SPECS)) {
      expect(CUSTOM_FOIL_FINISHES.some(({ value }) => value === spec.label)).toBe(true);
      expect(parseCardTreatment(spec.label).finish).toBe(spec.id);
    }
  });

  it("selects the retro frame, survives import, and never stamps the wrong layout", () => {
    const original = updatePrintingStyle(createDefaultPrinting(), { finish: ORIGINAL_FRAME_FOIL }, "normal");
    expect(original.frameStyle).toBe("retro");
    expect(parseCardTreatment(original.finish).originalFrame).toBe("custom-star");
    const { printing } = hydrateImportedPrintingAndSet({
      cardId: "a", existingSets: [], imported: { finish: original.finish, faces: [{}] },
    });
    expect(printing.frameStyle).toBe("retro");
    expect(printing.finish).toBe(original.finish);
    expect(updatePrintingStyle(original, {}, "split").finish).toBe("Traditional Foil");
    expect(updatePrintingStyle(original, { frameStyle: "modern" }, "normal").finish).toBe("Traditional Foil");
    expect(updatePrintingStyle(original, { finish: "Nonfoil" }, "normal").frameStyle).toBe("retro");
  });
});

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

describe("Spellwake built-in set symbol", () => {
  it("scales 60x70 upper and lower ribbon paths into centered 24x24 coordinates", () => {
    const result = buildSpellwakeSetSymbolPath([
      "M30,0 C60,35 30,70 0,35z",
      "M0,0z",
      "M30,35 L30,70z",
      "M0,0z",
    ]);
    expect(result).toBe("M12,0 C22.29,12 12,24 1.71,12z M12,12 L12,24z");
  });

  it("returns null when packaged logo paths are unavailable", () => {
    expect(buildSpellwakeSetSymbolPath(null)).toBeNull();
  });

  it("exposes 9 picker icons and resolves the spellwake icon id", () => {
    expect(PICKER_BUILTIN_SET_ICONS).toHaveLength(9);
    expect(resolveBuiltinSetIconId("spellwake")).toBe("spellwake");
    expect(BUILTIN_SET_ICONS.some((icon) => icon.id === "spellwake")).toBe(true);
    expect(BUILTIN_SET_ICONS.some((icon) => icon.id === "gem")).toBe(true);
  });
});
