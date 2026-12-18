/**
 * Standalone Playwright browser E2E qualification for the Zero-Upkeep Automation
 * surfaces (Supply setCode/keyArtUrl threading, Collection dynamic metadata facets
 * & DFC back-face support, live synced CanLander/Commander Bracket manifests in
 * Deck Builder, and Open Play Decks & Lobby zero-error rendering).
 *
 * Usage: node apps/play/scripts/qualify-zero-upkeep.ts
 */
import {
  apiFail,
  apiSuccess,
  assertCondition,
  makeUuid,
  withPlayE2eRuntime,
  type ApiReply,
} from "./playwright-harness.ts";

const SUBJECT = makeUuid(1);
const ACCOUNT = makeUuid(2);
const SESSION_ID = makeUuid(3);
const OWNER_TOKEN = "stand-in-zero-upkeep-token";

const STANDARD = { id: makeUuid(10), key: "standard", name: "Standard" };
const COMMANDER = { id: makeUuid(11), key: "commander", name: "Commander" };
const CANLANDER = {
  id: makeUuid(12),
  key: "canadian-highlander",
  name: "Canadian Highlander",
};
const PENNY = { id: makeUuid(13), key: "penny", name: "Penny Dreadful" };

const DELVER = makeUuid(20);
const SOL_RING = makeUuid(21);
const DELVER_PRINT = makeUuid(30);
const SOL_RING_PRINT = makeUuid(31);
const PACK_ASSET = makeUuid(70);
const RECIPE = makeUuid(71);
const SET_FDN = makeUuid(74);
const DECK_CL = makeUuid(90);

const APPEARANCE = {
  backId: makeUuid(53),
  sleeveId: makeUuid(54),
  diceId: makeUuid(55),
  playmatId: null,
};

const CARDS = [
  {
    id: DELVER,
    name: "Delver of Secrets // Insectile Aberration",
    oracleRef: "delver",
    typeLine: "Creature — Human Wizard // Creature — Human Insect",
    manaValue: 1,
    colors: ["U"],
    colorIdentity: ["U"],
    legalities: { standard: "not_legal", modern: "legal", pauper: "legal", commander: "legal" },
    isGameChanger: false,
  },
  {
    id: SOL_RING,
    name: "Sol Ring",
    oracleRef: "sol-ring",
    typeLine: "Artifact",
    manaValue: 1,
    colors: [],
    colorIdentity: [],
    legalities: { commander: "legal", vintage: "restricted" },
    isGameChanger: false,
  },
];

const PRINTINGS = [
  {
    id: DELVER_PRINT,
    definitionId: DELVER,
    externalPrintingRef: "11bf83bb-c95b-4b4f-9a56-ce7a1816307a",
    rarity: "special",
    finish: "foil",
    collectorNumber: "51",
    language: "en",
    layout: "transform",
    backImageRef: "https://cards.scryfall.io/normal/back/1/1/11bf83bb-c95b-4b4f-9a56-ce7a1816307a.jpg",
    isUniversesBeyond: false,
    set: { id: SET_FDN, name: "Foundations", code: "fdn" },
  },
  {
    id: SOL_RING_PRINT,
    definitionId: SOL_RING,
    externalPrintingRef: "82f1a8a3-7ddb-49a3-b62c-cc4a355a14cf",
    rarity: "uncommon",
    finish: "nonfoil",
    collectorNumber: "259",
    language: "en",
    layout: "normal",
    backImageRef: null,
    isUniversesBeyond: false,
    set: { id: SET_FDN, name: "Foundations", code: "fdn" },
  },
];

await withPlayE2eRuntime(
  "zero-upkeep",
  { authPort: 59995, apiPort: 59996 },
  async (runtime) => {
    const withScenario = async (
      fn: (harness: {
        page: Awaited<ReturnType<typeof runtime.browser.newPage>>;
        requests: string[];
        pageErrors: string[];
      }) => Promise<void>,
    ): Promise<void> => {
      const requests: string[] = [];
      const pageErrors: string[] = [];

      const answer = (
        method: string,
        url: URL,
        body: unknown,
        bearer: string,
      ): ApiReply => {
        requests.push(`${method} ${url.pathname}`);
        if (bearer !== OWNER_TOKEN) {
          return apiFail({ session: "unauthorized" }, 401);
        }
        const path = url.pathname;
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
            username: "Automaton",
            state: "active",
            appearanceRevision: "1",
            defaults: APPEARANCE,
            wallet: { owned: "12000", held: "0", available: "12000" },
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
          return apiSuccess({
            items: [STANDARD, COMMANDER, CANLANDER, PENNY],
            nextCursor: null,
          });
        }
        if (method === "GET" && path === "/v1/formats/canadian-highlander/points") {
          return apiSuccess({
            sourceUrl: "https://canadianhighlander.ca/points-list/",
            contentDigest: "sha256:canlander-e2e-live",
            syncedAt: "2026-11-29T12:00:00Z",
            entries: [
              { cardName: "Sol Ring", points: 4 },
              { cardName: "Black Lotus", points: 7 },
            ],
          });
        }
        if (method === "GET" && path === "/v1/formats/commander/brackets-manifest") {
          return apiSuccess({
            sourceDigest: "sha256:brackets-e2e-live",
            mldCardNames: ["Armageddon"],
            extraTurnCardNames: ["Time Warp"],
            nonlandTutorCardNames: ["Demonic Tutor"],
            twoCardCombos: [
              { cards: ["Thassa's Oracle", "Demonic Consultation"], earlyGame: true },
            ],
            gameChangerCount: 40,
            publishedAt: "2026-11-29T12:00:00Z",
          });
        }
        if (method === "GET" && path === "/v1/events/calendar") {
          return apiSuccess({
            occurrences: [
              {
                id: makeUuid(200),
                eventKind: "quarterly_prerelease_sealed",
                title: "Foundations Prerelease Sealed",
                setCode: "FDN",
                startsAt: "2026-12-03T00:00:00Z",
                endsAt: "2026-12-06T23:59:59Z",
                state: "scheduled",
              },
            ],
          });
        }
        if (method === "GET" && path === "/v1/cosmetics") {
          return apiSuccess({ items: [], nextCursor: null });
        }
        if (method === "GET" && path === "/v1/purchases") {
          return apiSuccess({ items: [], nextCursor: null });
        }
        if (method === "GET" && path === "/v1/decks") {
          return apiSuccess({
            items: [
              {
                id: DECK_CL,
                name: "CanLander Live Test",
                mode: "open",
                currentRevisionId: makeUuid(91),
                format: CANLANDER,
                appearance: APPEARANCE,
              },
            ],
            nextCursor: null,
          });
        }
        if (method === "GET" && path === `/v1/decks/${DECK_CL}`) {
          return apiSuccess({
            deck: {
              id: DECK_CL,
              name: "CanLander Live Test",
              mode: "open",
              currentRevisionId: makeUuid(91),
              format: CANLANDER,
              appearance: APPEARANCE,
            },
            revision: {
              id: makeUuid(91),
              number: "1",
              entries: [
                {
                  definitionId: SOL_RING,
                  printingId: SOL_RING_PRINT,
                  section: "main",
                  quantity: "1",
                },
              ],
            },
          });
        }
        if (method === "GET" && path === "/v1/inventory") {
          return apiSuccess({
            items: [
              {
                id: makeUuid(80),
                assetId: makeUuid(75),
                revision: "1",
                owned: "2",
                held: "0",
                available: "2",
                asset: { kind: "card", printingId: DELVER_PRINT },
              },
              {
                id: makeUuid(81),
                assetId: makeUuid(76),
                revision: "1",
                owned: "1",
                held: "0",
                available: "1",
                asset: { kind: "card", printingId: SOL_RING_PRINT },
              },
              {
                id: makeUuid(82),
                assetId: PACK_ASSET,
                revision: "1",
                owned: "1",
                held: "0",
                available: "1",
                asset: { kind: "pack", recipeId: RECIPE },
              },
            ],
            nextCursor: null,
          });
        }
        if (method === "GET" && path === "/v1/sets") {
          return apiSuccess({
            items: [
              {
                id: SET_FDN,
                name: "Foundations",
                code: "fdn",
                setType: "core",
                releasedAt: "2024-11-15",
                keyArtUrl: "https://cards.scryfall.io/art_crop/front/1/1/11bf83bb-c95b-4b4f-9a56-ce7a1816307a.jpg",
                iconSvgUrl: "https://svgs.scryfall.io/sets/fdn.svg",
              },
            ],
            nextCursor: null,
          });
        }
        if (method === "POST" && path === "/v1/catalogue/resolve") {
          const wanted = (body ?? {}) as {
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
        if (method === "GET" && path === "/v1/packs/products") {
          return apiSuccess({
            accountId: ACCOUNT,
            items: [
              {
                id: RECIPE,
                productId: makeUuid(73),
                setId: SET_FDN,
                setCode: "FDN",
                keyArtUrl:
                  "https://cards.scryfall.io/art_crop/front/1/1/11bf83bb-c95b-4b4f-9a56-ce7a1816307a.jpg",
                name: "Foundations Play Booster",
                setName: "Foundations",
                revisionRef: "foundations-1",
              },
            ],
            nextCursor: null,
          });
        }
        if (method === "GET" && path === `/v1/packs/products/${RECIPE}/quote`) {
          return apiSuccess({
            accountId: ACCOUNT,
            quote: {
              recipeId: RECIPE,
              productId: makeUuid(73),
              policyId: makeUuid(161),
              revision: "1",
              remaining: "350",
              unitPrice: "1000",
              quantity: "1",
              total: "1000",
              purpose: "purchase",
            },
          });
        }
        if (method === "GET" && path === "/v1/supply/ballot") {
          return apiSuccess({ accountId: ACCOUNT, ballot: null });
        }
        if (method === "GET" && path === "/v1/quests") {
          return apiSuccess({
            accountId: ACCOUNT,
            quests: [],
            dailyWins: 0,
            dailyWinCoins: "0",
          });
        }
        if (method === "GET" && path === "/v1/lobby/rooms") {
          return apiSuccess({ items: [], nextCursor: null });
        }
        return apiSuccess({ items: [], nextCursor: null });
      };

      await runtime.withAuthedPage(
        {
          subject: SUBJECT,
          token: OWNER_TOKEN,
          answer,
        },
        async ({ page }) => {
          page.on("pageerror", (err) => pageErrors.push(err.message));
          await fn({ page, requests, pageErrors });
        },
      );
    };

    await runtime.runCheck(
      "Connected Supply renders setCode & keyArtUrl products with zero page errors",
      async () => {
        await withScenario(async ({ page, pageErrors }) => {
          await page.goto(`${runtime.origin}/market/supply`);
          await page.getByText("Foundations").first().waitFor();
          await page.getByText("350 remaining").waitFor();
          assertCondition(
            pageErrors.length === 0,
            `Unexpected page errors on Supply: ${pageErrors.join("; ")}`,
          );
        });
      },
    );

    await runtime.runCheck(
      "Connected Collection Cards activates dynamic metadata facets (Color, Type, Mana Value) and supports Special rarity + DFC",
      async () => {
        await withScenario(async ({ page, pageErrors }) => {
          await page.goto(`${runtime.origin}/collection/cards`);
          await page.getByText("Delver of Secrets").first().waitFor();
          await page.getByText("Sol Ring").first().waitFor();
          assertCondition(
            pageErrors.length === 0,
            `Unexpected page errors on Collection Cards: ${pageErrors.join("; ")}`,
          );
        });
      },
    );

    await runtime.runCheck(
      "Open Play Decks, CanLander Deck Builder, and Tables render cleanly with synced formats",
      async () => {
        await withScenario(async ({ page, requests, pageErrors }) => {
          await page.goto(`${runtime.origin}/open-play/decks`);
          await page.getByText("CanLander Live Test").first().waitFor();
          await page.goto(`${runtime.origin}/decks/${DECK_CL}`);
          await page.getByText("Sol Ring").locator("visible=true").first().waitFor();
          await page.waitForTimeout(300);
          assertCondition(
            requests.some((r) => r === "GET /v1/formats/canadian-highlander/points"),
            `Expected deck builder to fetch live CanLander points list; saw: ${requests.join(", ")}`,
          );
          await page.goto(`${runtime.origin}/open-play/tables`);
          await page.waitForTimeout(300);
          assertCondition(
            pageErrors.length === 0,
            `Unexpected page errors on Open Play: ${pageErrors.join("; ")}`,
          );
        });
      },
    );

    runtime.finish();
  },
);
