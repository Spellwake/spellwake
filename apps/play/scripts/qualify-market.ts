/**
 * Standalone Playwright browser E2E qualification for the Market domain
 * (Listings, Pack Supply Shop, and Direct Trade).
 *
 * Uses the shared loopback Playwright harness (`playwright-harness.ts`) with
 * in-memory stand-in Economy, Market, Pack Supply, Inventory, and Catalogue APIs.
 *
 * Covers 8 scenarios across desktop (1440x900) and mobile (390x844):
 * 1. Market listing Buy recovers cleanly from a dropped reply via Check status without double-posting.
 * 2. Create listing appears under My activity, and Cancel listing confirms and removes it.
 * 3. Pack Supply dynamic quote (2 packs = 2003 coins) recovers cleanly from dropped reply via Check status.
 * 4. Unavailable connected Trade room shows Back only and sends zero economy commands.
 * 5. Mobile (390x844) Market Listings layout renders without horizontal overflow.
 * 6. Mobile (390x844) Pack Supply layout renders without horizontal overflow.
 * 7. Recover a purchase after the product leaves the shop.
 * 8. Recover a partial purchase against its original revision without another write.
 *
 * Usage: node apps/play/scripts/qualify-market.ts
 */
import {
  apiError,
  apiFail,
  apiSuccess,
  assertCondition,
  makeUuid,
  withPlayE2eRuntime,
  type ApiReply,
} from "./playwright-harness.ts";

const PARTIAL_BUY = `/v1/market/listings/${makeUuid(141)}/buy-partial`;
const SUBJECT = makeUuid(1);
const ACCOUNT = makeUuid(2);
const SESSION_ID = makeUuid(3);
const STANDARD = { id: makeUuid(10), key: "standard", name: "Standard" };
const BOLT = makeUuid(20);
const GUIDE = makeUuid(22);
const BOLT_PRINT = makeUuid(30);
const GUIDE_PRINT = makeUuid(32);
const CLASSIC_BACK = makeUuid(53);
const CLASSIC_SLEEVE = makeUuid(54);
const IVORY_DICE = makeUuid(55);
const PACK_ASSET = makeUuid(70);
const RECIPE = makeUuid(71);
const MIRA = makeUuid(95);
const ASH = makeUuid(140);
const OWNER_TOKEN = "stand-in-market-access-token";

const APPEARANCE = {
  backId: CLASSIC_BACK,
  sleeveId: CLASSIC_SLEEVE,
  diceId: IVORY_DICE,
  playmatId: null,
};

const CARDS = [
  { id: BOLT, name: "Lightning Bolt", oracleRef: "bolt" },
  { id: GUIDE, name: "Goblin Guide", oracleRef: "guide" },
];

const PRINTINGS = [
  {
    id: BOLT_PRINT,
    definitionId: BOLT,
    externalPrintingRef: "msc-806",
    rarity: "uncommon",
    finish: "nonfoil",
    collectorNumber: "806",
    language: "en",
    set: { id: makeUuid(31), name: "Secret Lair Commander", code: "msc" },
  },
  {
    id: GUIDE_PRINT,
    definitionId: GUIDE,
    externalPrintingRef: "zen-126",
    rarity: "uncommon",
    finish: "foil",
    collectorNumber: "126",
    language: "en",
    set: { id: makeUuid(33), name: "Zendikar", code: "zen" },
  },
];

type MarketLot = {
  id: string;
  seller: { id: string; username: string; isDeleted: boolean };
  assetId: string;
  asset: Record<string, string>;
  quantity: string;
  totalPrice: string;
  revision: string;
};

const inventoryItem = (
  n: number,
  assetId: string,
  owned: number,
  asset: Record<string, string>,
) => ({
  id: makeUuid(n),
  assetId,
  revision: "1",
  owned: String(owned),
  held: "0",
  available: String(owned),
  asset,
});

await withPlayE2eRuntime(
  "market",
  { authPort: 59989, apiPort: 59990 },
  async (runtime) => {
    const withMarketScenario = async (
      options: { viewport?: { width: number; height: number }; exhaustPool?: boolean },
      fn: (harness: {
        page: Awaited<ReturnType<typeof runtime.browser.newPage>>;
        sent: (path: string) => Record<string, unknown>[];
        setFault: (opts: { loseNext?: boolean; holdDisposition?: boolean }) => void;
      }) => Promise<void>,
    ): Promise<void> => {
      const holdings = { bolt: 3, guide: 1, packs: 2 };
      let packsSold = 0;
      const PACK_STOCK = 420;
      const packTotal = (qty: number) =>
        qty * 1000 + 3 * (qty * packsSold + (qty * (qty - 1)) / 2);
      let nextLot = 150;
      const marketLots: MarketLot[] = [
        {
          id: makeUuid(141),
          seller: { id: MIRA, username: "Mira", isDeleted: false },
          assetId: makeUuid(142),
          asset: { kind: "card", printingId: BOLT_PRINT },
          quantity: "4",
          totalPrice: "500",
          revision: "1",
        },
        {
          id: makeUuid(143),
          seller: { id: ASH, username: "Ash", isDeleted: false },
          assetId: makeUuid(144),
          asset: { kind: "pack", recipeId: RECIPE },
          quantity: "2",
          totalPrice: "6000",
          revision: "1",
        },
      ];
      const outcomes = new Map<string, unknown>();
      let loseNextMarketReply = false;
      let holdMarketDisposition = false;

      const answer = (
        method: string,
        url: URL,
        body: unknown,
        bearer: string,
      ): ApiReply => {
        if (bearer !== OWNER_TOKEN) {
          return apiFail({ session: "unauthorized" }, 401);
        }
        const path = url.pathname;
        const command = (body ?? {}) as Record<string, unknown>;
        if (method === "GET" && path === "/v1/session") {
          return apiSuccess({
            subjectId: SUBJECT,
            sessionId: SESSION_ID,
            method: "google",
            state: "active",
            accountId: ACCOUNT,
          });
        }
        if (method === "GET" && path === "/v1/account") {
          return apiSuccess({
            accountId: ACCOUNT,
            username: "Planeswalker",
            state: "active",
            appearanceRevision: "1",
            defaults: APPEARANCE,
            wallet: { owned: "14500", held: "0", available: "14500" },
          });
        }
        if (method === "GET" && path === "/v1/account/profile") {
          return apiSuccess({
            accountId: ACCOUNT,
            cardArtProfile: null,
            supporter: false,
          });
        }
        if (method === "GET" && path === "/v1/account/patreon") {
          return apiSuccess({
            accountId: ACCOUNT,
            linked: false,
            active: false,
            supporter: false,
            tier: null,
          });
        }
        if (method === "GET" && path === "/v1/formats") {
          return apiSuccess({ items: [STANDARD], nextCursor: null });
        }
        if (method === "GET" && path === "/v1/cosmetics") {
          return apiSuccess({ items: [], nextCursor: null });
        }
        if (method === "GET" && path === "/v1/purchases") {
          return apiSuccess({ items: [], nextCursor: null });
        }
        if (method === "GET" && path === "/v1/decks") {
          return apiSuccess({ items: [], nextCursor: null });
        }
        if (method === "GET" && path === "/v1/inventory") {
          return apiSuccess({
            items: [
              inventoryItem(80, makeUuid(75), holdings.bolt, {
                kind: "card",
                printingId: BOLT_PRINT,
              }),
              inventoryItem(81, makeUuid(76), holdings.guide, {
                kind: "card",
                printingId: GUIDE_PRINT,
              }),
              ...(holdings.packs > 0
                ? [
                    inventoryItem(82, PACK_ASSET, holdings.packs, {
                      kind: "pack",
                      recipeId: RECIPE,
                    }),
                  ]
                : []),
            ],
            nextCursor: null,
          });
        }
        if (method === "GET" && path === "/v1/sets") {
          return apiSuccess({
            items: [
              { id: makeUuid(74), name: "Foundations", code: "fdn" },
              { id: makeUuid(160), name: "15th Anniversary Cards", code: "p15a" },
            ],
            nextCursor: null,
          });
        }
        if (method === "POST" && path === "/v1/catalogue/resolve") {
          const wanted = command as {
            definitionIds?: string[];
            printingIds?: string[];
          };
          const defIds = wanted.definitionIds ?? [];
          const printIds = wanted.printingIds ?? [];
          return apiSuccess({
            cards: CARDS.filter((card) => defIds.includes(card.id)),
            printings: PRINTINGS.filter((printing) =>
              printIds.includes(printing.id),
            ),
          });
        }
        if (method === "GET" && path === "/v1/supply/shop") {
          if (options.exhaustPool && packsSold > 0) return apiSuccess({ pools: [] });
          return apiSuccess({
            pools: [{
              poolId: makeUuid(161),
              setCode: "FDN",
              setName: "Foundations",
              origin: "quarterly",
              startingPackUnits: PACK_STOCK,
              remainingPackUnits: PACK_STOCK - packsSold,
              unlockedPackUnits: PACK_STOCK - packsSold,
              relativeSupplyRatioBps: 10000,
              products: [{
                id: makeUuid(73),
                skuKey: "fdn-play",
                title: "Foundations Play Booster",
                productLine: "play_booster",
                physicalModelKind: "booster_pack",
                msrpUsdCents: 549,
                basePriceCoins: "1000",
                packEquivalentUnits: 1,
                availableQuantity: PACK_STOCK - packsSold,
                unitQuoteCoins: "1000",
              }],
            }],
          });
        }
        if (method === "GET" && path === "/v1/supply/shop/quote") {
          const quantity = Number(url.searchParams.get("quantity"));
          const remaining = PACK_STOCK - packsSold;
          return apiSuccess({
            quote: {
              poolId: makeUuid(161),
              policyId: makeUuid(161),
              sealedProductId: makeUuid(73),
              revision: "0",
              remaining: String(remaining),
              quantity: String(quantity),
              total: quantity > remaining ? null : String(packTotal(quantity)),
            },
          });
        }
        if (method === "GET" && path === "/v1/packs/products") {
          return apiSuccess({
            accountId: ACCOUNT,
            items: [
              {
                id: RECIPE,
                productId: makeUuid(73),
                setId: makeUuid(74),
                name: "Foundations Play Booster",
                setName: "Foundations",
                revisionRef: "foundations-1",
              },
            ],
            nextCursor: null,
          });
        }
        if (method === "POST" && path === PARTIAL_BUY) {
          const lot = marketLots.find((item) => item.id === makeUuid(141));
          if (!lot || command["expectedRevision"] !== lot.revision || command["quantity"] !== "2")
            return apiFail({ listing: "listing terms or state changed" });
          lot.quantity = "2";
          lot.revision = "2";
          lot.totalPrice = "250";
          const reply = apiSuccess({
            resourceId: lot.id,
            remainingQuantity: lot.quantity,
            feeCoins: "0",
          });
          outcomes.set(String(command["requestId"]), reply.body);
          if (loseNextMarketReply) {
            loseNextMarketReply = false;
            return apiError("Lost.", 503);
          }
          return reply;
        }
        if (method === "POST" && [
          "/v1/economy/commands/disposition",
          "/v1/supply/shop/buy/disposition",
          `${PARTIAL_BUY}/disposition`,
        ].includes(path)) {
          const inner = (command["command"] ?? command) as { requestId?: string };
          const known = holdMarketDisposition
            ? undefined
            : outcomes.get(inner.requestId ?? "");
          return apiSuccess(
            known === undefined
              ? { state: "unknown", response: null }
              : (known as { status: string }).status === "success"
                ? { state: "accepted", response: known }
                : { state: "rejected", response: known },
          );
        }
        if (method === "GET" && path === "/v1/market/listings") {
          const owned = url.searchParams.get("owned") === "true";
          const lots = marketLots.filter((lot) =>
            owned ? lot.seller.id === ACCOUNT : lot.seller.id !== ACCOUNT,
          );
          return apiSuccess({
            accountId: ACCOUNT,
            items: [...lots]
              .sort((a, b) => a.id.localeCompare(b.id))
              .map((lot) => ({
                id: lot.id,
                seller: null,
                assetId: lot.assetId,
                asset: lot.asset,
                quantity: lot.quantity,
                remainingQuantity: lot.quantity,
                totalPrice: lot.totalPrice,
                feeCoins: "0",
                state: "listed",
                revision: lot.revision,
                isOwnListing: lot.seller.id === ACCOUNT,
                participant: null,
              })),
            nextCursor: null,
          });
        }
        if (method === "POST" && path === "/v1/supply/shop/buy") {
          const quantity = Number(command["quantity"]);
          const total = packTotal(quantity);
          if (command["maxTotalCoins"] !== String(total))
            return apiFail({ price: "price changed" });
          packsSold += quantity;
          holdings.packs += quantity;
          const reply = apiSuccess({
            operationId: makeUuid(162),
            poolId: makeUuid(161),
            sealedProductId: makeUuid(73),
            quantity,
            totalCoins: String(total),
            remainingPackUnits: PACK_STOCK - packsSold,
          });
          outcomes.set(String(command["requestId"]), reply.body);
          if (loseNextMarketReply) {
            loseNextMarketReply = false;
            return apiError("Lost.", 503);
          }
          return reply;
        }
        if (
          method === "POST" &&
          path === "/v1/economy/commands" &&
          String(command["kind"]).startsWith("listing_")
        ) {
          const inner = command["command"] as Record<string, unknown> & {
            requestId: string;
          };
          const at = marketLots.findIndex(
            (lot) => lot.id === inner["listingId"],
          );
          let reply: ApiReply;
          if (command["kind"] === "listing_buy") {
            const lot = marketLots[at];
            if (
              !lot ||
              lot.revision !== inner["expectedRevision"] ||
              lot.totalPrice !== inner["expectedTotal"]
            ) {
              reply = apiFail({ listing: "listing terms or state changed" });
            } else {
              marketLots.splice(at, 1);
              reply = apiSuccess({ resourceId: lot.id });
            }
          } else if (command["kind"] === "listing_cancel") {
            const lot = marketLots[at];
            if (!lot || lot.seller.id !== ACCOUNT) {
              reply = apiFail({ listing: "listing unavailable" });
            } else {
              marketLots.splice(at, 1);
              reply = apiSuccess({ resourceId: lot.id });
            }
          } else {
            const lot = inner["lot"] as { assetId: string; quantity: string };
            const listingId = makeUuid(nextLot++);
            marketLots.push({
              id: listingId,
              seller: {
                id: ACCOUNT,
                username: "Planeswalker",
                isDeleted: false,
              },
              assetId: lot.assetId,
              asset:
                lot.assetId === PACK_ASSET
                  ? { kind: "pack", recipeId: RECIPE }
                  : {
                      kind: "card",
                      printingId:
                        lot.assetId === makeUuid(76) ? GUIDE_PRINT : BOLT_PRINT,
                    },
              quantity: lot.quantity,
              totalPrice: String(inner["totalPrice"]),
              revision: "1",
            });
            reply = apiSuccess({ resourceId: listingId });
          }
          outcomes.set(inner.requestId, reply.body);
          if (loseNextMarketReply) {
            loseNextMarketReply = false;
            return apiError("Lost.", 503);
          }
          return reply;
        }
        return apiError("No such route.", 404);
      };

      await runtime.withAuthedPage(
        {
          token: OWNER_TOKEN,
          subject: SUBJECT,
          viewport: options.viewport,
          answer,
        },
        async ({ page, sent }) => {
          await fn({
            page,
            sent,
            setFault: ({ loseNext, holdDisposition }) => {
              if (loseNext !== undefined) loseNextMarketReply = loseNext;
              if (holdDisposition !== undefined) {
                holdMarketDisposition = holdDisposition;
              }
            },
          });
        },
      );
    };

    await runtime.runCheck(
      "listing Buy recovers from dropped reply via Check status without re-submitting command",
      async () => {
        await withMarketScenario({}, async ({ page, sent, setFault }) => {
          await page.goto(`${runtime.origin}/market/listings`);
          await page.getByText("Lightning Bolt").first().waitFor();
          await page.getByRole("button", { name: "Max", exact: true }).click();
          const before = sent("/v1/economy/commands").length;
          setFault({ loseNext: true, holdDisposition: true });
          await page.getByRole("button", { name: "Buy 4 for 500" }).click();
          await page
            .getByText("Purchase unconfirmed. Check its status before buying again.")
            .waitFor();
          assertCondition(
            await page.getByRole("button", { name: "Decrease quantity" }).isDisabled(),
            "Quantity must stay fixed while delivery is unresolved",
          );
          setFault({ holdDisposition: false });
          await page.getByRole("button", { name: "Check status" }).click();
          await page.getByText("Purchased 4x Lightning Bolt.").waitFor();
          assertCondition(
            sent("/v1/economy/commands").length === before + 1,
            "Recovery must not dispatch a second listing_buy command",
          );
        });
      },
    );

    await runtime.runCheck(
      "partial Buy checks the original receipt after a dropped reply and revision change",
      async () => {
        await withMarketScenario({}, async ({ page, sent, setFault }) => {
          await page.goto(`${runtime.origin}/market/listings`);
          await page.getByText("Lightning Bolt").first().waitFor();
          await page.getByRole("button", { name: "Max", exact: true }).click();
          const decrease = page.getByRole("button", { name: "Decrease quantity" });
          await decrease.click();
          await decrease.click();
          setFault({ loseNext: true, holdDisposition: true });
          await page.getByRole("button", { name: "Buy 2 for 250" }).click();
          await page.getByText("Purchase unconfirmed. Check its status before buying again.").waitFor();
          assertCondition(await decrease.isDisabled(), "Partial quantity must stay fixed");
          setFault({ holdDisposition: false });
          await page.getByRole("button", { name: "Check status" }).click();
          await page.getByText("Purchased 2x Lightning Bolt.").waitFor();
          const writes = sent(PARTIAL_BUY);
          const lookup = sent(`${PARTIAL_BUY}/disposition`).at(-1);
          assertCondition(
            writes.length === 1 && sent("/v1/economy/commands").length === 0 &&
              lookup?.["requestId"] === writes[0]?.["requestId"] &&
              lookup?.["quantity"] === "2" && lookup["expectedRevision"] === "1",
            "Recovery must reuse the original request and terms without a second purchase",
          );
        });
      },
    );
    await runtime.runCheck(
      "Create listing appears under My activity and Cancel listing removes it after confirmation",
      async () => {
        await withMarketScenario({}, async ({ page }) => {
          await page.goto(`${runtime.origin}/market/listings`);
          await page.getByText("Lightning Bolt").first().waitFor();
          await page.getByRole("button", { name: "Create listing" }).first().click();
          const create = page.getByRole("dialog", { name: "Create listing" });
          await create.getByRole("button", { name: /Sell/ }).click();
          await create.getByRole("option", { name: /Lightning Bolt/ }).click();
          await create.getByRole("button", { name: "Continue" }).click();
          await create.getByRole("textbox", { name: "Price each" }).fill("300");
          await create.getByRole("button", { name: "List 1 for 300" }).click();
          await page.getByText("Listing created.").waitFor();
          await page.getByRole("link", { name: "My activity" }).click();
          const row = page.getByRole("row").filter({ hasText: "Lightning Bolt" });
          await row.getByRole("button", { name: "Cancel" }).click();
          const confirm = page.getByRole("dialog", { name: "Cancel listing" });
          await confirm.getByRole("button", { name: "Cancel listing", exact: true }).click();
          await page.getByText("No active listings", { exact: true }).waitFor();
        });
      },
    );

    await runtime.runCheck(
      "Pack Supply dynamic quote buys 2 packs for 2003 coins and recovers from dropped reply via Check status",
      async () => {
        await withMarketScenario({}, async ({ page, sent, setFault }) => {
          await page.goto(`${runtime.origin}/market/supply`);
          await page.getByText("420 / 420", { exact: true }).waitFor();
          const product = page.getByRole("complementary", { name: "Selected product" });
          await product.getByRole("button", { name: "Increase quantity" }).click();
          setFault({ loseNext: true, holdDisposition: true });
          await product.getByRole("button", { name: "Buy 2 for 2,003" }).click();
          await page.getByText("Purchase not confirmed.").waitFor();
          setFault({ holdDisposition: false });
          await product.getByRole("button", { name: "Check status" }).click();
          await page.getByText("Purchased 2x Foundations packs.").waitFor();
          const buys = sent("/v1/supply/shop/buy");
          const receipts = sent("/v1/supply/shop/buy/disposition");
          assertCondition(receipts.length > 0 && receipts.every((read) =>
            read["requestId"] === buys[0]?.["requestId"] && read["poolId"] === buys[0]?.["poolId"]
            && read["sealedProductId"] === buys[0]?.["sealedProductId"] && read["quantity"] === 2),
            "Status must read the original purchase and terms",
          );
          assertCondition(
            buys.length === 1 && buys[0]?.["maxTotalCoins"] === "2003",
            "Expected exactly one purchase at the quoted total of 2003 coins",
          );
        });
      },
    );

    await runtime.runCheck(
      "Reload recovers a purchase when the product has left the shop",
      async () => {
        await withMarketScenario({ exhaustPool: true }, async ({ page, sent, setFault }) => {
          await page.goto(`${runtime.origin}/market/supply`);
          const product = page.getByRole("complementary", { name: "Selected product" });
          await product.getByRole("button", { name: "Increase quantity" }).click();
          setFault({ loseNext: true, holdDisposition: true });
          await product.getByRole("button", { name: "Buy 2 for 2,003" }).click();
          await page.getByText("Purchase not confirmed.").waitFor();
          await page.reload();
          setFault({ holdDisposition: false });
          await page.getByRole("button", { name: "Check status" }).click();
          await page.getByText(/Purchased 2x (?:.+ )?packs\./).waitFor();
          assertCondition(sent("/v1/supply/shop/buy").length === 1, "Reload sent a second purchase");
        });
      },
    );

    await runtime.runCheck(
      "unavailable direct trade room renders Back only and dispatches zero economy commands",
      async () => {
        await withMarketScenario({}, async ({ page, sent }) => {
          const before = sent("/v1/economy/commands").length;
          await page.goto(`${runtime.origin}/collection/trade/mira`);
          await page.getByRole("button", { name: "Back" }).first().waitFor();
          assertCondition(
            (await page.getByRole("button", { name: "Ready" }).count()) === 0,
            "Unavailable trade room must not expose Ready button",
          );
          assertCondition(
            sent("/v1/economy/commands").length === before,
            "Unavailable trade room must not send economy commands",
          );
        });
      },
    );

    await runtime.runCheck(
      "mobile viewport (390x844) renders Market Listings without horizontal overflow",
      async () => {
        await withMarketScenario(
          { viewport: { width: 390, height: 844 } },
          async ({ page }) => {
            await page.goto(`${runtime.origin}/market/listings`);
            await page.getByText("Lightning Bolt").first().waitFor();
            const metrics = await page.evaluate(() => ({
              scrollWidth: document.documentElement.scrollWidth,
              clientWidth: document.documentElement.clientWidth,
            }));
            assertCondition(
              metrics.scrollWidth <= metrics.clientWidth,
              `Mobile Listings overflow: scrollWidth=${metrics.scrollWidth} > clientWidth=${metrics.clientWidth}`,
            );
          },
        );
      },
    );

    await runtime.runCheck(
      "mobile viewport (390x844) renders Pack Supply without horizontal overflow",
      async () => {
        await withMarketScenario(
          { viewport: { width: 390, height: 844 } },
          async ({ page }) => {
            await page.goto(`${runtime.origin}/market/supply`);
            await page.getByText("420 / 420", { exact: true }).waitFor();
            const metrics = await page.evaluate(() => ({
              scrollWidth: document.documentElement.scrollWidth,
              clientWidth: document.documentElement.clientWidth,
            }));
            assertCondition(
              metrics.scrollWidth <= metrics.clientWidth,
              `Mobile Supply overflow: scrollWidth=${metrics.scrollWidth} > clientWidth=${metrics.clientWidth}`,
            );
          },
        );
      },
    );

    runtime.finish();
  },
);
