import { expect, test } from "bun:test";
import {
  kofiCheckoutSchema,
  kofiStartSchema,
  richCosmeticSchema,
} from "@spellwake/application-contracts";
import { authDestination } from "../auth/oauth";
import { purchaseOffer } from "../cosmetics/cosmetic-sources";
import { ApplicationApi } from "./application-api";

const cosmeticId = "00000000-0000-4000-8000-000000000056";
const listingId = "00000000-0000-4000-8000-000000000090";
const item = richCosmeticSchema.parse({
  id: cosmeticId,
  kind: "back",
  name: "Slate",
  description: null,
  assetRef: "slate",
  previewUrl: "",
  rarity: null,
  state: "active",
  priceCents: 500,
  priceCoins: null,
  owned: false,
  equipped: false,
});
const kofi = { kind: "kofi", listingId, priceCents: 300 } as const;

test("only explicit live offers sell a locked cosmetic", () => {
  expect(purchaseOffer(item, false).isSold).toBe(false);
  expect(purchaseOffer({ ...item, offer: null }, false).isSold).toBe(false);
  expect(purchaseOffer({ ...item, offer: kofi }, false)).toEqual({
    isSold: true,
    price: "$3",
    kofiListingId: listingId,
  });
  expect(purchaseOffer({ ...item, offer: kofi }, true).isSold).toBe(false);
  expect(purchaseOffer({ ...item, offer: { kind: "stripe" } }, false)).toEqual({
    isSold: true,
    price: "$5",
  });
  for (const offer of [null, kofi, { kind: "stripe" } as const]) {
    expect(purchaseOffer({ ...item, owned: true, offer }, false).isSold).toBe(
      false,
    );
  }
});

test("only validated Ko-fi product links open after adult confirmation", async () => {
  const input = { cosmeticId, listingId, adultConfirmed: true } as const;
  expect(
    kofiStartSchema.safeParse({ ...input, adultConfirmed: false }).success,
  ).toBe(false);
  for (const url of [
    "https://ko-fi.com.evil.example/s/a",
    "https://ko-fi.com/s/a?next=x",
    "http://ko-fi.com/s/a",
    "https://ko-fi.com/s/../admin",
  ]) {
    expect(kofiCheckoutSchema.safeParse({ url }).success).toBe(false);
  }
  const data = { url: "https://ko-fi.com/s/abc123" };
  const api = ApplicationApi.create(
    "https://api.example",
    async (url, init) => {
      expect(String(url)).toBe("https://api.example/v1/cosmetics/kofi/start");
      expect(JSON.parse(String(init?.body))).toEqual(input);
      return Response.json({ status: "success", data });
    },
  );
  expect(await api?.startKofi("bearer", input)).toEqual({
    status: "success",
    data,
  });
});

test("claims preserve a plain sign-in path and require separate preview and confirmation", async () => {
  expect(authDestination("/claim/kofi")).toBe("/claim/kofi");
  expect(authDestination("/claim/kofi#secret")).toBe("/collection");
  const token = "a".repeat(43);
  const calls: boolean[] = [];
  const api = ApplicationApi.create(
    "https://api.example",
    async (url, init) => {
      expect(String(url)).toBe("https://api.example/v1/cosmetics/kofi/claim");
      const input = JSON.parse(String(init?.body));
      expect(input.token).toBe(token);
      calls.push(input.confirm);
      return Response.json({
        status: "success",
        data: { names: ["Slate"], claimed: input.confirm },
      });
    },
  );
  for (const confirm of [false, true]) {
    expect(await api?.claimKofi("bearer", { token, confirm })).toEqual({
      status: "success",
      data: { names: ["Slate"], claimed: confirm },
    });
  }
  expect(calls).toEqual([false, true]);
});
