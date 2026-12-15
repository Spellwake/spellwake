import { describe, expect, it } from "bun:test";
import {
  isUnlimitedBasicLandPrinting,
  UNLIMITED_BASIC_LAND_PRINTINGS,
  unlimitedBasicLandForName,
} from "./unlimited-basic-lands.ts";

describe("unlimited basic land printings", () => {
  it("defines the exact six canonical nonfoil basic land printings", () => {
    expect(
      UNLIMITED_BASIC_LAND_PRINTINGS.map(
        (entry) => `${entry.name}: ${entry.setCode} ${entry.collectorNumber}`,
      ),
    ).toEqual([
      "Plains: FDN 273",
      "Island: FDN 274",
      "Swamp: FDN 276",
      "Mountain: FDN 278",
      "Forest: FDN 281",
      "Wastes: OGW 183a",
    ]);
  });

  it("matches canonical nonfoil printings case-insensitively", () => {
    expect(
      isUnlimitedBasicLandPrinting({
        setCode: "fdn",
        collectorNumber: "278",
        finish: "Nonfoil",
      }),
    ).toBe(true);
    expect(
      isUnlimitedBasicLandPrinting({
        setCode: "OGW",
        collectorNumber: "183A",
        finish: "nonfoil",
      }),
    ).toBe(true);
  });

  it("rejects foil versions and alternate printings of basic lands", () => {
    expect(
      isUnlimitedBasicLandPrinting({
        setCode: "FDN",
        collectorNumber: "278",
        finish: "Foil",
      }),
    ).toBe(false);
    expect(
      isUnlimitedBasicLandPrinting({
        setCode: "MDD",
        collectorNumber: "298",
        finish: "Nonfoil",
      }),
    ).toBe(false);
    expect(
      isUnlimitedBasicLandPrinting({
        setCode: "FDN",
        collectorNumber: "279",
        finish: "Nonfoil",
      }),
    ).toBe(false);
  });

  it("resolves canonical printings by basic land name", () => {
    expect(unlimitedBasicLandForName("Wastes")?.collectorNumber).toBe("183a");
    expect(unlimitedBasicLandForName("Lightning Bolt")).toBeNull();
  });
});
