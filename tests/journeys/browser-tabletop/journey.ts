/**
 * Journey 5: Full-System Browser UI, Silent AI Cooldown Privacy & Responsive Audit.
 *
 * Uses the shared loopback Playwright harness (`apps/play/scripts/playwright-harness.ts`)
 * against the real `apps/play` Vite application in headless Chromium across both
 * desktop (1440x900) and mobile (390x844):
 *   1. Connected Lobby with AI seat & active Basic Bot cooldown (`basicCooldown: true`):
 *      - Renders "Basic Bots are cooling down · Available tomorrow" status notice.
 *      - Never discloses silent Basic cap numbers (35 / 50 / 75 / 120 / 250) anywhere in DOM text.
 *      - Actually clicks "Copy invite link", verifies POST /invitations fires once and `#invite=`
 *        fragment is copied to clipboard while Basic Bots cool down.
 *   2. Connected Lobby when Basic Bot is NOT cooling down (`basicCooldown: false`) + Benefactor
 *      `displayUnlimited: true` UI label:
 *      - Hides Basic Bot cooldown notice completely when not cooling down.
 *      - Displays "Advanced Bot: Unlimited" for Benefactor with zero `250` cap leak.
 *   3. Core authenticated route walk on desktop (1440x900): Decks, real `/market/listings`,
 *      Custom Cards (`/open-play/custom-cards` -> "Create card"), and Account modal (`?account=patreon`
 *      -> `role="dialog"` + "Not linked" -> `Escape` closes dialog and clears `?account=`),
 *      verifying real `page.url()`, zero `pageerror`, zero `console.error`, and zero HTTP 4xx/5xx.
 *   4. Mobile (390x844) connected lobby with AI cooldown + Decks + Account modal:
 *      - Zero horizontal overflow (`scrollWidth <= innerWidth + 1`) and zero console/page errors.
 *   5. Unauthenticated / expired-token guest navigation fails closed cleanly to `/sign-in`
 *      with zero app chrome (`header[data-frame="header"]`) and zero errors.
 *
 * Usage: node tests/journeys/browser-tabletop/journey.ts
 */
import {
  apiError,
  apiFail,
  apiSuccess,
  assertCondition,
  makeUuid,
  withPlayE2eRuntime,
  type ApiReply,
} from "../../../apps/play/scripts/playwright-harness.ts";

const SUBJECT = makeUuid(1);
const ACCOUNT = makeUuid(2);
const SESSION_ID = makeUuid(3);
const STANDARD = { id: makeUuid(10), key: "standard", name: "Standard" };
const GOBLINS = makeUuid(40);
const GOBLINS_REV = makeUuid(60);
const PROFILE = makeUuid(94);
const CONFIG_ID = makeUuid(96);
const AI_ROOM = makeUuid(410);
const CLASSIC_BACK = makeUuid(53);
const CLASSIC_SLEEVE = makeUuid(54);
const IVORY_DICE = makeUuid(55);
const INVITE_TOKEN = `${"J".repeat(42)}A`;
const OWNER_TOKEN = "stand-in-journey5-access-token";

const APPEARANCE = {
  backId: CLASSIC_BACK,
  sleeveId: CLASSIC_SLEEVE,
  diceId: IVORY_DICE,
  playmatId: null,
};

const SILENT_CAP_REGEX = /\b(?:35|50|75|120|250)\b/;

await withPlayE2eRuntime(
  "journey5-browser-tabletop",
  { authPort: 59961, apiPort: 59962 },
  async (runtime) => {
    const buildAnswer = (opts: {
      basicCooldown: boolean;
      displayUnlimited?: boolean;
    }) => {
      const unlimited = opts.displayUnlimited ?? false;
      return (
        method: string,
        url: URL,
        _body: unknown,
        bearer: string,
      ): ApiReply => {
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
        if (method === "GET" && path === "/v1/onboarding") {
          return apiSuccess({ completed: true });
        }
        if (method === "GET" && path === "/v1/account") {
          return apiSuccess({
            accountId: ACCOUNT,
            username: "JourneyTester",
            state: "active",
            appearanceRevision: "1",
            defaults: APPEARANCE,
            wallet: { owned: "4500", held: "0", available: "4500" },
          });
        }
        if (method === "GET" && path === "/v1/account/restrictions") {
          return apiSuccess({ restrictions: [] });
        }
        if (method === "GET" && path === "/v1/account/profile") {
          return apiSuccess({
            accountId: ACCOUNT,
            cardArtProfile: null,
            supporter: unlimited,
          });
        }
        if (method === "GET" && path === "/v1/account/patreon") {
          return apiSuccess({
            accountId: ACCOUNT,
            linked: unlimited,
            active: unlimited,
            supporter: unlimited,
            tier: unlimited
              ? { id: makeUuid(88), name: "Benefactor", rank: 5 }
              : null,
          });
        }
        if (method === "GET" && path === "/v1/account/ai-quota") {
          return apiSuccess({
            accountId: ACCOUNT,
            tierName: unlimited ? "Benefactor" : "Free",
            displayUnlimited: unlimited,
            dailyLimit: unlimited ? null : 3,
            usedToday: 1,
            remainingToday: unlimited ? null : 2,
            normalUnlimited: true,
            basicCooldown: opts.basicCooldown,
            resetsAt: "2026-12-13T00:00:00.000000Z",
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
        if (method === "GET" && path === "/v1/inventory") {
          return apiSuccess({ items: [], nextCursor: null });
        }
        if (method === "GET" && path === "/v1/sets") {
          return apiSuccess({ items: [], nextCursor: null });
        }
        if (
          method === "GET" &&
          (path === "/v1/market" ||
            path === "/v1/market/listings" ||
            path === "/v1/market/buy-orders" ||
            path === "/v1/packs/products")
        ) {
          return apiSuccess({ accountId: ACCOUNT, items: [], nextCursor: null });
        }
        if (method === "GET" && path === "/v1/supply/shop") {
          return apiSuccess({ pools: [] });
        }
        if (method === "GET" && path === "/v1/custom-cards") {
          return apiSuccess({
            accountId: ACCOUNT,
            activeCount: 0,
            activeLimit: 250,
            items: [],
            nextCursor: null,
          });
        }
        if (method === "GET" && path === "/v1/decks") {
          return apiSuccess({
            items: [
              {
                id: GOBLINS,
                name: "Goblins",
                mode: "collection",
                currentRevisionId: GOBLINS_REV,
                format: STANDARD,
                appearance: APPEARANCE,
              },
            ],
            nextCursor: null,
          });
        }
        if (method === "GET" && path === "/v1/table-profiles") {
          return apiSuccess({
            accountId: ACCOUNT,
            items: [
              {
                id: PROFILE,
                key: "free_for_all",
                minimumSeats: "2",
                seatCapacity: "4",
                hasMatchmaking: false,
              },
            ],
            nextCursor: null,
          });
        }
        if (method === "GET" && path === `/v1/rooms/${AI_ROOM}`) {
          return apiSuccess({
            accountId: ACCOUNT,
            room: {
              id: AI_ROOM,
              hostId: ACCOUNT,
              formatId: STANDARD.id,
              profileId: PROFILE,
              mode: "collection",
              competitive: false,
              visibility: "private",
              state: "lobby",
              revision: "1",
              structure: "bo1",
              configurationId: CONFIG_ID,
              targetSeatCount: "3",
              countdownAt: null,
            },
            slots: {
              items: [
                {
                  id: makeUuid(411),
                  accountId: ACCOUNT,
                  seatIndex: "0",
                  controllerKind: "human",
                  ready: false,
                  deckRevisionId: GOBLINS_REV,
                },
                {
                  id: makeUuid(412),
                  accountId: null,
                  seatIndex: "1",
                  controllerKind: "ai",
                  ready: true,
                  deckRevisionId: null,
                },
              ],
              nextCursor: null,
            },
          });
        }
        if (method === "GET" && path === `/v1/rooms/${AI_ROOM}/ai-status`) {
          return apiSuccess({
            accountId: ACCOUNT,
            roomId: AI_ROOM,
            items: [],
            nextCursor: null,
          });
        }
        if (method === "GET" && path === `/v1/rooms/${AI_ROOM}/ai`) {
          return apiSuccess({
            accountId: ACCOUNT,
            roomId: AI_ROOM,
            items: [],
            nextCursor: null,
          });
        }
        if (method === "GET" && path === `/v1/rooms/${AI_ROOM}/detail`) {
          return apiSuccess({
            accountId: ACCOUNT,
            room: {
              id: AI_ROOM,
              formatKey: "standard",
              allowCustomCards: false,
              shareHostDecks: false,
            },
            slots: [],
          });
        }
        if (method === "GET" && path === "/v1/me/active-session") {
          return apiSuccess({ active: null });
        }
        if (method === "GET" && path === "/v1/social/status") {
          return apiSuccess({
            accountId: ACCOUNT,
            unreadMessages: "0",
            pendingRequests: "0",
          });
        }
        if (method === "GET" && path === `/v1/players/${ACCOUNT}/summary`) {
          return apiSuccess({
            accountId: ACCOUNT,
            username: "JourneyTester",
            supporter: unlimited,
            supporterTier: unlimited ? "benefactor" : null,
            highestRank: null,
            selectedBadge: null,
          });
        }
        if (method === "GET" && path === `/v1/rooms/${AI_ROOM}/configuration`) {
          return apiSuccess({
            accountId: ACCOUNT,
            roomId: AI_ROOM,
            revision: "1",
            profileId: PROFILE,
            structure: "bo1",
            teams: [],
          });
        }
        if (method === "POST" && path === "/v1/quests/sync") {
          return apiSuccess({ items: [], nextCursor: null });
        }
        if (method === "POST" && path === `/v1/rooms/${AI_ROOM}/invitations`) {
          return apiSuccess({
            resourceId: makeUuid(499),
            token: INVITE_TOKEN,
          });
        }
        if (
          method === "GET" &&
          (path === "/v1/friends" ||
            path === "/v1/rooms/invitations" ||
            path === "/v1/notifications" ||
            path === "/v1/events" ||
            path === "/v1/events/calendar" ||
            path === "/v1/trades" ||
            path === "/v1/predictions" ||
            path === "/v1/social/threads" ||
            path === "/v1/seasons" ||
            path === "/v1/quests" ||
            path === "/v1/quests/sync" ||
            path === "/v1/cards")
        ) {
          return apiSuccess({ items: [], nextCursor: null });
        }
        return apiError(`Unhandled route: ${method} ${path}`, 404);
      };
    };

    const runJourneyCheck = async (
      name: string,
      fn: () => Promise<void>,
    ): Promise<void> => {
      await runtime.runCheck(name, async () => {
        await fn();
        console.log(`JOURNEY_PASS: ${name}`);
      });
    };

    const isExpectedPrivateAssetNoise = (text: string): boolean =>
      /^Failed to load resource:\s*(net::ERR_FAILED|the server responded with a status of 404)/i.test(
        text.trim(),
      ) || /GLTFLoader/i.test(text);

    const isPrivateRuntimeMediaUrl = (url: string): boolean =>
      /\.(?:glb|gltf|webp|png|jpg|jpeg|svg|woff2?|mp3|ogg|wav)(?:\?|$)/i.test(url);

    const attachGuards = (
      page: Awaited<ReturnType<typeof runtime.browser.newPage>>,
      opts?: { allowApi401?: boolean },
    ) => {
      const pageErrors: string[] = [];
      const consoleErrors: string[] = [];
      const httpFailures: string[] = [];
      page.on("pageerror", (err) => pageErrors.push(err.message));
      page.on("console", (msg) => {
        if (msg.type() === "error" && !isExpectedPrivateAssetNoise(msg.text())) {
          consoleErrors.push(msg.text());
        }
      });
      page.on("response", (resp) => {
        const url = resp.url();
        const status = resp.status();
        if (status < 400) return;
        if (opts?.allowApi401 && status === 401) return;
        if (url.startsWith(runtime.origin) && status === 404 && isPrivateRuntimeMediaUrl(url)) {
          return;
        }
        if (
          url.startsWith(runtime.origin) ||
          url.startsWith(runtime.apiOrigin)
        ) {
          httpFailures.push(`${status} ${url}`);
        }
      });
      return {
        assertClean: (ctx: string) => {
          assertCondition(
            pageErrors.length === 0,
            `${ctx} pageerror(s): ${pageErrors.join("; ")}`,
          );
          assertCondition(
            consoleErrors.length === 0,
            `${ctx} console.error(s): ${consoleErrors.join("; ")}`,
          );
          assertCondition(
            httpFailures.length === 0,
            `${ctx} HTTP 4xx/5xx failure(s): ${httpFailures.join("; ")}`,
          );
        },
      };
    };

    // 1. Desktop (1440x900) Connected Lobby with Basic Bot cooldown active:
    //    - Shows gentle tomorrow cooldown notice
    //    - NEVER leaks 35/50/75/120/250 anywhere in visible text
    //    - Clicking "Copy invite link" actually posts /invitations & copies #invite= fragment!
    await runJourneyCheck(
      "Step 1 Desktop Lobby displays Basic Bot cooldown notice without cap leakage and live Copy invite link works for friends",
      async () => {
        await runtime.withAuthedPage(
          {
            token: OWNER_TOKEN,
            subject: SUBJECT,
            viewport: { width: 1440, height: 900 },
            answer: buildAnswer({ basicCooldown: true }),
            extraRoutes: async (context) => {
              await context.grantPermissions([
                "clipboard-read",
                "clipboard-write",
              ]);
            },
          },
          async ({ page, sent }) => {
            const guards = attachGuards(page);
            await page.goto(`${runtime.origin}/collection/lobby?room=${AI_ROOM}`);
            const statusNotice = page.getByRole("status").filter({
              hasText: /Basic Bots are cooling down/i,
            });
            await statusNotice.waitFor({ state: "visible", timeout: 15_000 });
            const noticeText = await statusNotice.innerText();
            assertCondition(
              /Available tomorrow/i.test(noticeText),
              `Expected 'Available tomorrow' in cooldown notice, got: ${noticeText}`,
            );

            const bodyText = await page.evaluate(() => document.body.innerText);
            assertCondition(
              !SILENT_CAP_REGEX.test(bodyText),
              `SECURITY: Silent Basic Bot cap number leaked in Lobby DOM text: ${bodyText}`,
            );

            const inviteBtn = page.getByRole("button", {
              name: /Copy invite link/i,
            });
            await inviteBtn.waitFor({ state: "visible", timeout: 10_000 });
            assertCondition(
              await inviteBtn.isEnabled(),
              "Copy invite link must remain enabled during Basic Bot cooldown",
            );
            await inviteBtn.click();
            await page
              .getByText(/Invite link copied/i)
              .waitFor({ state: "visible", timeout: 10_000 });
            assertCondition(
              sent(`/v1/rooms/${AI_ROOM}/invitations`).length === 1,
              "Expected exactly 1 POST /invitations when clicking Copy invite link",
            );
            const copied = await page.evaluate(() =>
              navigator.clipboard.readText(),
            );
            assertCondition(
              copied.includes(`#invite=${INVITE_TOKEN}`),
              `Expected #invite= fragment token in copied link, got: ${copied}`,
            );
            guards.assertClean("Step 1");
          },
        );
      },
    );

    // 2. Desktop Lobby: basicCooldown=false hides notice completely + Benefactor displayUnlimited=true shows "Unlimited" with zero 250 leak!
    await runJourneyCheck(
      "Step 2 Desktop Lobby hides Basic cooldown when unreached and renders Benefactor Unlimited without leaking 250",
      async () => {
        await runtime.withAuthedPage(
          {
            token: OWNER_TOKEN,
            subject: SUBJECT,
            viewport: { width: 1440, height: 900 },
            answer: buildAnswer({ basicCooldown: false, displayUnlimited: true }),
          },
          async ({ page }) => {
            const guards = attachGuards(page);
            await page.goto(`${runtime.origin}/collection/lobby?room=${AI_ROOM}`);
            await page
              .getByText(/Advanced Bot: Unlimited/i)
              .waitFor({ state: "visible", timeout: 15_000 });

            const cooldownCount = await page
              .getByText(/Basic Bots are cooling down/i)
              .count();
            assertCondition(
              cooldownCount === 0,
              `Expected 0 Basic Bot cooldown notices when basicCooldown=false, found ${cooldownCount}`,
            );

            const bodyText = await page.evaluate(() => document.body.innerText);
            assertCondition(
              !SILENT_CAP_REGEX.test(bodyText),
              `SECURITY: Silent cap number leaked in Benefactor Lobby DOM: ${bodyText}`,
            );
            guards.assertClean("Step 2");
          },
        );
      },
    );

    // 3. Desktop Core App Route Walk (Decks, real /market/listings, /open-play/custom-cards, Account modal + Escape close):
    //    verifies exact URL (no silent catch-all redirect!), real page content, zero console/page/HTTP errors!
    await runJourneyCheck(
      "Step 3 Desktop real route walk (Decks, /market/listings, Custom Cards, Account modal + Escape) verified cleanly",
      async () => {
        await runtime.withAuthedPage(
          {
            token: OWNER_TOKEN,
            subject: SUBJECT,
            viewport: { width: 1440, height: 900 },
            answer: buildAnswer({ basicCooldown: false }),
          },
          async ({ page }) => {
            const guards = attachGuards(page);

            // Decks
            await page.goto(`${runtime.origin}/collection/decks`);
            await page.getByText("Goblins").first().waitFor({ state: "visible", timeout: 15_000 });
            assertCondition(
              page.url().includes("/collection/decks"),
              `Unexpected Decks URL: ${page.url()}`,
            );

            // Real Market Listings route (/market/listings)
            await page.goto(`${runtime.origin}/market/listings`);
            await page
              .getByRole("region", { name: "Market", exact: true })
              .waitFor({ state: "visible", timeout: 15_000 });
            assertCondition(
              page.url().includes("/market/listings"),
              `Market route silently redirected away from /market/listings: ${page.url()}`,
            );

            // Custom Cards Studio real page content (NOT sidebar link!)
            await page.goto(`${runtime.origin}/open-play/custom-cards`);
            await page
              .getByRole("button", { name: /Create card/i })
              .or(page.getByText(/No custom cards yet/i))
              .first()
              .waitFor({ state: "visible", timeout: 15_000 });
            assertCondition(
              page.url().includes("/open-play/custom-cards"),
              `Custom Cards route redirected: ${page.url()}`,
            );

            // Account modal opens with role="dialog" + "Not linked", and Escape closes it cleanly!
            await page.goto(`${runtime.origin}/collection/decks?account=patreon`);
            const dialog = page.getByRole("dialog", { name: "Account", exact: true });
            await dialog.waitFor({ state: "visible", timeout: 15_000 });
            await dialog.getByText("Not linked", { exact: true }).waitFor({ state: "visible", timeout: 10_000 });
            await page.keyboard.press("Escape");
            await dialog.waitFor({ state: "hidden", timeout: 10_000 });
            await page.waitForFunction(
              () => !window.location.search.includes("account="),
              undefined,
              { timeout: 10_000 },
            );

            guards.assertClean("Step 3");
          },
        );
      },
    );

    // 4. Mobile (390x844) Zero Horizontal Overflow Audit across Lobby (cooldown), Decks & Account dialog!
    await runJourneyCheck(
      "Step 4 Mobile (390x844) Lobby (AI cooldown), Decks, and Account modal render with zero horizontal overflow or errors",
      async () => {
        await runtime.withAuthedPage(
          {
            token: OWNER_TOKEN,
            subject: SUBJECT,
            viewport: { width: 390, height: 844 },
            answer: buildAnswer({ basicCooldown: true }),
          },
          async ({ page }) => {
            const guards = attachGuards(page);
            const mobileRoutes = [
              { path: `/collection/lobby?room=${AI_ROOM}`, expectText: /Basic Bots are cooling down/i },
              { path: "/collection/decks", expectText: /Goblins/i },
              { path: "/collection/decks?account=patreon", expectText: /Not linked/i },
            ];
            for (const route of mobileRoutes) {
              await page.goto(`${runtime.origin}${route.path}`);
              await page
                .getByText(route.expectText)
                .first()
                .waitFor({ state: "visible", timeout: 15_000 });
              const metrics = await page.evaluate(() => ({
                scrollWidth: document.documentElement.scrollWidth,
                innerWidth: window.innerWidth,
              }));
              assertCondition(
                metrics.scrollWidth <= metrics.innerWidth + 1,
                `Mobile horizontal overflow on ${route.path}: scrollWidth=${metrics.scrollWidth} > innerWidth=${metrics.innerWidth}`,
              );
            }
            guards.assertClean("Step 4");
          },
        );
      },
    );

    // 5. Unauthenticated / expired-token guest fails closed to /sign-in with real sign-in UI & zero app chrome!
    await runJourneyCheck(
      "Step 5 Unauthenticated and expired-session guest navigation fails closed to /sign-in without exposing app shell",
      async () => {
        await runtime.withGuestPage(
          {
            viewport: { width: 1440, height: 900 },
            seedSession: { token: "expired-rejected-token", subject: SUBJECT },
            answer: () => apiFail({ session: "unauthorized" }, 401),
            serveAuth: async (route) => {
              await route.fulfill({
                status: 401,
                contentType: "application/json",
                body: JSON.stringify({ error: "invalid_grant" }),
              });
            },
          },
          async ({ page }) => {
            const pageErrors: string[] = [];
            page.on("pageerror", (err) => pageErrors.push(err.message));

            await page.goto(`${runtime.origin}/collection/decks`);
            await page
              .getByRole("button", { name: /Google|Continue|Sign in/i })
              .or(page.getByRole("heading", { name: /Sign in/i }))
              .first()
              .waitFor({ state: "visible", timeout: 15_000 });
            const appHeaderCount = await page
              .locator('header[data-frame="header"]')
              .count();
            assertCondition(
              appHeaderCount === 0,
              `Expected 0 signed-in app headers on unauthenticated gate, found ${appHeaderCount}`,
            );
            const bodyText = await page.evaluate(() => document.body.innerText);
            assertCondition(
              !/JourneyTester/i.test(bodyText) && !/Goblins/i.test(bodyText),
              "Unauthenticated guest page must not expose protected account or deck data",
            );
            assertCondition(
              pageErrors.length === 0,
              `Uncaught pageerror(s) for guest: ${pageErrors.join("; ")}`,
            );
          },
        );
      },
    );

    runtime.finish();
  },
);
