import { expect, test } from "bun:test";
import {
  initialBidPrice,
  priceBand,
  productMatcher,
  suggestedOffer,
  formatDisplayTreatment,
} from "./market/order-draft";

test("market search matches all terms, including set and product kind", () => {
  const item = {
    kind: "pack",
    product: "Play Booster",
    setName: "Foundations",
    setCode: "FDN",
  } as const;
  expect(productMatcher("  Fdn  sealed BOOSTER ")(item)).toBe(true);
  expect(productMatcher("fdn ring")(item)).toBe(false);
  expect(formatDisplayTreatment("Nonfoil · Borderless")).toBe("Borderless");
  expect(
    suggestedOffer({
      assetId: "a",
      item,
      referenceUnitPrice: 100,
      highestBidPrice: 20,
    }),
  ).toBe("21");
});

test("bid defaults and restricted price limits preserve current pricing", () => {
  expect(initialBidPrice(null, 100)).toBe("90");
  expect(initialBidPrice(99, 100)).toBe("99");
  expect(initialBidPrice(20, 100)).toBe("21");
  expect(initialBidPrice(null, null)).toBe("");
  expect(priceBand(true, 100)).toEqual({ min: 60, max: 140 });
  expect(priceBand(false, 100)).toBeNull();
});
