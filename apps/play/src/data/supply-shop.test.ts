import { expect, test } from "bun:test";
import { ApplicationApi } from "./application-api";

test("the full supply catalog can exceed 1 MiB while remaining bounded at 4 MiB", async () => {
  const product = {
    id: crypto.randomUUID(),
    skuKey: "test-kit",
    title: "Booster",
    productLine: "booster",
    physicalModelKind: "booster_pack",
    msrpUsdCents: 500,
    basePriceCoins: "1000",
    packEquivalentUnits: 1,
    availableQuantity: 10,
    unitQuoteCoins: "1000",
  };
  const pool = {
    poolId: crypto.randomUUID(),
    setCode: "TST",
    origin: "release",
    startingPackUnits: 10,
    remainingPackUnits: 10,
    unlockedPackUnits: 10,
    relativeSupplyRatioBps: 10000,
    products: Array(16).fill(product),
  };
  const payload = JSON.stringify({
    status: "success",
    data: { pools: Array(290).fill(pool) },
  });
  expect(payload.length).toBeGreaterThan(1024 * 1024);
  let body = payload;
  const api = ApplicationApi.create(
    "https://api.example",
    async () => new Response(body),
  )!;
  const result = await api.supplyShop("owner");
  expect(result.status).toBe("success");
  if (result.status === "success") expect(result.data.pools).toHaveLength(290);
  body = payload.padEnd(4 * 1024 * 1024 + 1);
  expect((await api.supplyShop("owner")).status).toBe("error");
});
