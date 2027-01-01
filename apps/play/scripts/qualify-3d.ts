/**
 * Standalone Playwright real-browser 3D tabletop rendering benchmark for the
 * Rendering domain (`3d-tabletop` subdomain) and Journey 5 (`browser-tabletop`).
 *
 * Mounts the live Three.js WebGL2 tabletop match scene (`MatchRoute` -> `MatchPage` ->
 * `MatchTable` -> `mountLiveMatchScene`) via the real production `/match/:gameId` route
 * backed by an authenticated stand-in SSE snapshot stream (`previewSnapshot()`), and verifies:
 * 1. Scoped WebGL2 context initialization strictly on `[data-renderer="three-webgl2"] canvas`
 *    with real tabletop draw calls, zero context loss, loading screen dismissal, and projected
 *    battlefield/hand card hit targets + HUD.
 * 2. Real requestAnimationFrame frame-time telemetry (45 frames) with strictly increasing
 *    tabletop draw calls (proving Three.js actively renders frames).
 * 3. Live viewport resize (1440x900 -> 1024x768) resizing BOTH CSS box AND WebGL backing
 *    buffer (`canvas.width` / `canvas.height`) without context loss or overflow.
 * 4. Mobile viewport (390x844) mounts the 3D match canvas cleanly with tabletop draw calls,
 *    zero horizontal overflow, zero `pageerror`, and zero `console.error`.
 *
 * Usage: node apps/play/scripts/qualify-3d.ts
 */
import type { BrowserContext, Page } from "@playwright/test";
import { catalogueLabelsSchema } from "@spellwake/application-contracts";
import { previewResponses, previewScene, previewSnapshot } from "../src/match/preview-table.ts";
import {
  CORS_HEADERS,
  apiError,
  apiFail,
  apiSuccess,
  assertCondition,
  holdCastResponse,
  makeUuid,
  withPlayE2eRuntime,
  type ApiReply,
} from "./playwright-harness.ts";

type WebGlMetrics = {
  webgl2Contexts: number;
  drawCalls: number;
  tabletopContexts: number;
  tabletopDrawCalls: number;
  contextLost: boolean;
  renderer: string | null;
  vendor: string | null;
  isSoftwareRenderer: boolean;
};

const SUBJECT = makeUuid(1);
const ACCOUNT = makeUuid(2);
const SESSION_ID = makeUuid(3);
const STANDARD = { id: makeUuid(10), key: "standard", name: "Standard" };
const MATCH_ID = makeUuid(1005);
const OWNER_TOKEN = "stand-in-qualify-3d-token";
const APPEARANCE = {
  backId: "00000000-0000-4000-8000-000000000001",
  sleeveId: "e0000005-0001-4000-8000-000000000030",
  diceId: "00000000-0000-4000-8000-000000000015",
  playmatId: "e0000003-0001-4000-8000-000000000023",
  petId: "e0000007-0007-4000-8000-000000000001",
};

const SNAPSHOT = previewSnapshot();
const QUALIFY_SET_ID = makeUuid(99001);
const SYNTHETIC_CARD_PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
  "base64",
);
const SYNTHETIC_SET_SVG =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6" fill="#d4af37"/></svg>';
const QUALIFY_PRINTINGS = (() => {
  const cards: Array<{
    id: string;
    name: string;
    oracleRef: string;
    typeLine: string;
  }> = [];
  const printings: Array<{
    id: string;
    definitionId: string;
    externalPrintingRef: string;
    finish: string;
    language: string;
    promoTypes: string[];
    borderColor: string;
    squareCorners: boolean;
    layout: string;
    collectorNumber: string;
    rarity: string;
    set: { id: string; code: string; name: string };
  }> = [];
  const seen = new Set<string>();
  let seq = 8000;
  for (const obj of SNAPSHOT.visibleObjects) {
    if (obj.identity.kind !== "known") continue;
    const name = obj.identity.characteristics.name;
    if (seen.has(name)) continue;
    seen.add(name);
    seq += 1;
    const defId = obj.identity.definitionId ?? makeUuid(seq * 10 + 1);
    const printId = obj.identity.printingId ?? makeUuid(seq * 10 + 2);
    cards.push({
      id: defId,
      name,
      oracleRef: makeUuid(seq * 10 + 4),
      typeLine: obj.identity.characteristics.typeLine,
    });
    printings.push({
      id: printId,
      definitionId: defId,
      externalPrintingRef: makeUuid(seq * 10 + 3),
      finish: name === "Goblin Piledriver" ? "foil" : "nonfoil",
      language: "en",
      promoTypes: [],
      borderColor: "black",
      squareCorners: false,
      layout: "normal",
      collectorNumber: String(seq - 8000),
      rarity: "rare",
      set: { id: QUALIFY_SET_ID, code: "ONS", name: "Onslaught" },
    });
  }
  return catalogueLabelsSchema.parse({ cards, printings });
})();

const SNAPSHOT_WITH_PRINTS = {
  ...SNAPSHOT,
  visibleObjects: SNAPSHOT.visibleObjects.map((obj) => {
    if (obj.identity.kind !== "known") return obj;
    const objName = obj.identity.characteristics.name;
    const card = QUALIFY_PRINTINGS.cards.find((c) => c.name === objName);
    const print = card
      ? QUALIFY_PRINTINGS.printings.find((p) => p.definitionId === card.id)
      : undefined;
    if (!card || !print) return obj;
    return {
      ...obj,
      identity: {
        ...obj.identity,
        definitionId: card.id,
        printingId: print.id,
      },
    };
  }),
};

let currentView = SNAPSHOT_WITH_PRINTS;
const GAME_ID = SNAPSHOT.basis.gameId;
const CONTEXT_ID = SNAPSHOT.basis.contextId;

async function waitForTabletopDraw(page: Page): Promise<void> {
  await page.locator("[data-match-table][data-room-id]:not([inert])").waitFor({ timeout: 60_000 });
  const room = await page.locator("[data-match-table]").getAttribute("data-room-id");
  assertCondition(room === "floating-islands", "Expected Floating Islands, received " + room);
  await page.waitForFunction(
    () => {
      const stats = (window as Window & { __spellwakeWebGlStats?: WebGlMetrics })
        .__spellwakeWebGlStats;
      return (stats?.tabletopDrawCalls ?? 0) > 0;
    },
    undefined,
    { timeout: 60_000 },
  );
}

function quantile(values: number[], fraction: number): number {
  if (values.length === 0) return 0;
  const sorted = [...values].sort((a, b) => a - b);
  return (
    sorted[Math.min(sorted.length - 1, Math.floor((sorted.length - 1) * fraction))] ??
    0
  );
}

const WEBGL_INSTRUMENTATION_SCRIPT = () => {
  const stats = {
    webgl2Contexts: 0,
    drawCalls: 0,
    tabletopContexts: 0,
    tabletopDrawCalls: 0,
    contextLost: false,
    renderer: null as string | null,
    vendor: null as string | null,
  };
  (window as unknown as Record<string, unknown>)["__spellwakeWebGlStats"] =
    stats;

  const origGetContext = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (
    this: HTMLCanvasElement,
    type: string,
    attrs?: unknown,
  ) {
    const ctx = origGetContext.call(
      this,
      type as "webgl2",
      attrs as WebGLContextAttributes,
    );
    if (ctx && (type === "webgl2" || type === "webgl")) {
      const isTabletop = () =>
        this.closest('[data-renderer="three-webgl2"]') !== null;
      stats.webgl2Contexts += 1;
      if (isTabletop()) stats.tabletopContexts += 1;
      const gl = ctx as WebGL2RenderingContext;
      try {
        const dbg = gl.getExtension("WEBGL_debug_renderer_info");
        if (dbg) {
          stats.renderer = String(gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL));
          stats.vendor = String(gl.getParameter(dbg.UNMASKED_VENDOR_WEBGL));
        } else {
          stats.renderer = String(gl.getParameter(gl.RENDERER));
          stats.vendor = String(gl.getParameter(gl.VENDOR));
        }
      } catch {
        // Ignore privacy-restricted WebGL renderer queries.
      }
      this.addEventListener("webglcontextlost", () => {
        stats.contextLost = true;
      });
      const drawMethods = [
        "drawArrays",
        "drawElements",
        "drawArraysInstanced",
        "drawElementsInstanced",
      ] as const;
      for (const methodName of drawMethods) {
        const original = (gl as unknown as Record<string, unknown>)[methodName];
        if (typeof original === "function") {
          Object.defineProperty(gl, methodName, {
            configurable: true,
            value: (...args: unknown[]) => {
              stats.drawCalls += 1;
              if (isTabletop()) {
                if (stats.tabletopContexts === 0) stats.tabletopContexts = 1;
                stats.tabletopDrawCalls += 1;
              }
              return (original as (...a: unknown[]) => unknown).apply(gl, args);
            },
          });
        }
      }
    }
    return ctx;
  } as HTMLCanvasElement["getContext"];
};

const cursorPayload = {
  basis: SNAPSHOT.basis,
  viewerSeatId: SNAPSHOT.viewerSeatId,
  throughEventSequence: "1",
  token: "qualify-3d-cursor-1",
};

const presentationPayload = {
  seats: SNAPSHOT.players.map((p) => ({
    seatId: p.seatId,
    appearance: p.seatId === SNAPSHOT.viewerSeatId
      ? APPEARANCE
      : { ...APPEARANCE, playmatId: null, petId: null, sleeveId: null },
  })),
};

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
      username: "Planeswalker",
      state: "active",
      appearanceRevision: "1",
      defaults: APPEARANCE,
      wallet: { owned: "0", held: "0", available: "0" },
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
  if (method === "POST" && path === `/v1/games/${GAME_ID}/view`) {
    return apiSuccess({ snapshot: currentView });
  }
  if (method === "POST" && path === `/v1/games/${GAME_ID}/reconnect`) {
    return apiSuccess({
      kind: "snapshot",
      snapshot: currentView,
      cursor: { ...cursorPayload, basis: currentView.basis, throughEventSequence: currentView.throughEventSequence },
      presentation: presentationPayload,
    });
  }
  if (method === "GET" && path === `/v1/matches/${MATCH_ID}`) {
    return apiSuccess({
      accountId: ACCOUNT,
      match: {
        id: MATCH_ID,
        formatId: STANDARD.id,
        mode: "open",
        competitive: false,
        structure: "bo1",
        state: "active",
      },
    });
  }
  if (method === "GET" && path === `/v1/matches/${MATCH_ID}/games`) {
    return apiSuccess({
      accountId: ACCOUNT,
      matchId: MATCH_ID,
      items: [
        {
          id: GAME_ID,
          contextId: CONTEXT_ID,
          gameNumber: "1",
          state: "active",
          outcomeKind: null,
          winnerSeatIds: [],
        },
      ],
      nextCursor: null,
    });
  }
  if (method === "GET" && path === `/v1/matches/${MATCH_ID}/seats`) {
    return apiSuccess({
      accountId: ACCOUNT,
      matchId: MATCH_ID,
      items: [],
      nextCursor: null,
    });
  }
  if (
    method === "GET" &&
    (path === "/v1/decks" ||
      path === "/v1/purchases" ||
      path === "/v1/notifications" ||
      path === "/v1/friends" ||
      path === `/v1/matches/${MATCH_ID}/chat`)
  ) {
    return apiSuccess({ items: [], nextCursor: null });
  }
  if (method === "POST" && path === "/v1/catalogue/resolve") {
    const req =
      body && typeof body === "object"
        ? (body as { definitionIds?: unknown; printingIds?: unknown })
        : {};
    const requestedDefs = new Set(
      Array.isArray(req.definitionIds)
        ? req.definitionIds.filter((id): id is string => typeof id === "string")
        : [],
    );
    const requestedPrints = new Set(
      Array.isArray(req.printingIds)
        ? req.printingIds.filter((id): id is string => typeof id === "string")
        : [],
    );
    return apiSuccess({
      cards: QUALIFY_PRINTINGS.cards.filter((card) => requestedDefs.has(card.id)),
      printings: QUALIFY_PRINTINGS.printings.filter((printing) =>
        requestedPrints.has(printing.id),
      ),
    });
  }
  return apiError(`Unhandled route: ${method} ${path}`, 404);
};

const streamPayload = () => {
  const envelope = {
    status: "success",
    data: {
      kind: "snapshot",
      snapshot: currentView,
      cursor: { ...cursorPayload, basis: currentView.basis, throughEventSequence: currentView.throughEventSequence },
      presentation: presentationPayload,
    },
  };
  return `data: ${JSON.stringify(envelope)}\n\n`;
};

const isExpectedAssetConsoleNoise = (text: string): boolean =>
  /^Failed to load resource:\s*(net::ERR_FAILED|the server responded with a status of 404)/i.test(
    text.trim(),
  ) || /GLTFLoader/i.test(text);

const matchUrl = (origin: string) =>
  `${origin}/match/${encodeURIComponent(GAME_ID)}?context=${encodeURIComponent(CONTEXT_ID)}&match=${encodeURIComponent(MATCH_ID)}`;

await withPlayE2eRuntime(
  "rendering-3d-tabletop",
  { authPort: 59951, apiPort: 59952 },
  async (runtime) => {
    const telemetry: Record<string, unknown> = {
      glbAssetsAborted: false,
    };

    const wireMatchRoutes = async (context: BrowserContext): Promise<void> => {
      await context.addInitScript(WEBGL_INSTRUMENTATION_SCRIPT);
      // The shared harness blocks GLBs. This suite requires the actual room bundle.
      await context.route("**/*.glb*", (route) => route.continue());
      // Serve deterministic local artwork for synthetic fixture printings without network calls.
      await context.route("https://cards.scryfall.io/**", (route) =>
        route.fulfill({
          status: 200,
          headers: { ...CORS_HEADERS, "content-type": "image/png" },
          body: SYNTHETIC_CARD_PNG,
        }),
      );
      await context.route("https://svgs.scryfall.io/**", (route) =>
        route.fulfill({
          status: 200,
          headers: { ...CORS_HEADERS, "content-type": "image/svg+xml" },
          body: SYNTHETIC_SET_SVG,
        }),
      );
      // A fulfilled route closes immediately. Keep the fixture stream live so
      // that the real disconnect guard doesn't disable selection on the table.
      await context.addInitScript(() => {
        const original = window.fetch.bind(window);
        const fetchStream = async (input: RequestInfo | URL, init?: RequestInit) => {
          const response = await original(input, init);
          if (!response.headers.get("content-type")?.startsWith("text/event-stream")) return response;
          const first = new Uint8Array(await response.arrayBuffer());
          const encoder = new TextEncoder();
          let cleanup: () => void;
          const stream = new ReadableStream<Uint8Array>({
            start(controller) {
              controller.enqueue(first);
              const push = (event: Event) => controller.enqueue(encoder.encode((event as CustomEvent<string>).detail));
              window.addEventListener("fixture-snapshot", push);
              const timer = window.setInterval(() => controller.enqueue(encoder.encode(": keepalive\n\n")), 5000);
              cleanup = () => {
                window.clearInterval(timer);
                window.removeEventListener("fixture-snapshot", push);
              };
              init?.signal?.addEventListener("abort", () => {
                cleanup();
                if (controller.desiredSize !== null) controller.close();
              }, { once: true });
            },
            cancel() { cleanup(); },
          });
          return new Response(stream, { headers: response.headers });
        };
        Object.assign(window, { fetch: fetchStream });
      });
      await context.route(
        `${runtime.apiOrigin}/v1/games/${encodeURIComponent(GAME_ID)}/stream`,
        async (route) => {
          if (route.request().method() === "OPTIONS") {
            await route.fulfill({ status: 204, headers: CORS_HEADERS });
            return;
          }
          await route.fulfill({
            status: 200,
            headers: {
              ...CORS_HEADERS,
              "content-type": "text/event-stream; charset=utf-8",
              "cache-control": "no-cache",
            },
            body: streamPayload(),
          });
        },
      );
    };

    // Desktop 3D tabletop benchmark
    await runtime.withAuthedPage(
      {
        token: OWNER_TOKEN,
        subject: SUBJECT,
        viewport: { width: 1440, height: 900 },
        answer,
        extraRoutes: wireMatchRoutes,
      },
      async ({ page }) => {
        await runtime.runCheck(
          "3d tabletop waits for a usable catalog and recovers automatically",
          async () => {
            await page.route(
              "**/catalog.json*",
              (route) => route.fulfill({ json: { version: 1, rooms: [] } }),
            );
            await page.goto(matchUrl(runtime.origin));
            await page.getByRole("region", { name: "Room unavailable" }).waitFor({ timeout: 45_000 });
            await page.unroute("**/catalog.json*");
            assertCondition(
              (await page.locator("[data-match-table]").count()) === 0,
              "An unavailable room should not mount a playable table",
            );
            assertCondition(await page.getByRole("button", { name: "Retry" }).count() === 0,
              "Room recovery should not require a click");
          },
        );
        const pageErrors: string[] = [];
        const consoleErrors: string[] = [];
        page.on("pageerror", (err) => pageErrors.push(err.message));
        page.on("console", (msg) => {
          if (msg.type() === "error" && !isExpectedAssetConsoleNoise(msg.text())) {
            consoleErrors.push(msg.text());
          }
        });

        const canvas = page.locator('[data-renderer="three-webgl2"] canvas');
        await canvas.waitFor({ state: "visible", timeout: 90_000 }).catch(async (error) => {
          console.error("Table mount failed", {
            pageErrors,
            consoleErrors,
            room: await page.getByRole("region", { name: "Room unavailable" }).allTextContents(),
          });
          throw error;
        });

        await runtime.runCheck(
          "3d tabletop desktop: mounts scoped WebGL2 tabletop scene with real draw calls, projected cards, and zero errors",
          async () => {
            await waitForTabletopDraw(page);
            await page.getByRole("button", { name: "Settings", exact: true }).click({ timeout: 15000 });
            const settings = page.getByRole("dialog", { name: "Settings" });
            await settings.getByRole("tab", { name: "Controls" }).click({ timeout: 7000 });
            await page.keyboard.press("Escape");
            await settings.waitFor({ state: "hidden", timeout: 5000 });

            const box = await canvas.evaluate((element) => {
              const { width, height } = element.getBoundingClientRect();
              return { width, height };
            });
            assertCondition(
              box.width >= 600 && box.height >= 400,
              `Unexpected desktop 3D canvas bounds: ${JSON.stringify(box)}`,
            );
            // Verify projected 3D card hit buttons exist on battlefield and hand
            const bfCards = page.locator('button[data-zone="battlefield"]');
            const handCards = page.locator('button[data-zone="hand"]');
            await bfCards.first().waitFor({ state: "attached", timeout: 15_000 });
            const bfCount = await bfCards.count();
            const handCount = await handCards.count();
            assertCondition(
              bfCount > 0 && handCount > 0,
              `Expected projected 3D cards on battlefield & hand, saw bf=${bfCount} hand=${handCount}`,
            );

            const stats = await page.evaluate((): WebGlMetrics => {
              const raw = (window as unknown as Record<string, unknown>)[
                "__spellwakeWebGlStats"
              ] as {
                webgl2Contexts: number;
                drawCalls: number;
                tabletopContexts: number;
                tabletopDrawCalls: number;
                contextLost: boolean;
                renderer: string | null;
                vendor: string | null;
              };
              const isSoftwareRenderer =
                /swiftshader|llvmpipe|softpipe|software|basic render/i.test(
                  raw.renderer ?? "",
                );
              return { ...raw, isSoftwareRenderer };
            });
            telemetry["desktopWebGl"] = { ...stats, bfCount, handCount };
            assertCondition(
              stats.tabletopContexts >= 1,
              `Expected >= 1 scoped tabletop WebGL2 context, saw ${stats.tabletopContexts}`,
            );
            assertCondition(
              stats.tabletopDrawCalls > 0,
              `Expected scoped tabletop WebGL draw calls > 0, saw ${stats.tabletopDrawCalls}`,
            );
            assertCondition(
              !stats.contextLost,
              "WebGL context was lost during mount",
            );
            assertCondition(
              pageErrors.length === 0,
              `Uncaught page errors: ${pageErrors.join("; ")}`,
            );
            assertCondition(
              consoleErrors.length === 0,
              `Console errors: ${consoleErrors.join("; ")}`,
            );
          },
        );

        await runtime.runCheck(
          "3d hand hover follows adjacent slots and releases the previous card",
          async () => {
            const hand = page.locator('button[data-zone="hand"]:enabled');
            const slots = await hand.evaluateAll(cards => cards.map((card, index) => {
              const rect = card.getBoundingClientRect();
              return { index, x: rect.left + rect.width / 2, y: Math.min(innerHeight - 10, rect.bottom - 10) };
            }).sort((a, b) => a.x - b.x));
            assertCondition(slots.length >= 2, "Expected two accessible hand cards");
            const first = slots[Math.floor(slots.length / 2) - 1]!;
            const next = slots[Math.floor(slots.length / 2)]!;
            for (const slot of [first, next]) {
              await page.mouse.move(slot.x, slot.y);
              await page.waitForFunction(({ index }) => {
                const cards = document.querySelectorAll('button[data-zone="hand"]:enabled');
                return Array.from(cards).every((card, i) =>
                  (card.getBoundingClientRect().height > innerHeight * .36) === (i === index));
              }, slot, { timeout: 5000 });
            }
            await page.mouse.move(64, 200);
            await page.waitForFunction(() =>
              Array.from(document.querySelectorAll('button[data-zone="hand"]:enabled'))
                .every(card => card.getBoundingClientRect().height < innerHeight * .25),
              undefined, { timeout: 5000 });
          },
        );

        await runtime.runCheck(
          "3d tabletop desktop: renders the overview camera transition over 45 animation frames",
          async () => {
            const drawsBefore = await page.evaluate(
              () =>
                ((window as unknown as Record<string, unknown>)["__spellwakeWebGlStats"] as {
                  tabletopDrawCalls: number;
                }).tabletopDrawCalls,
            );
            // The renderer sleeps once the board settles. Exercise a real camera move.
            await page.getByRole("button", { name: "View the whole table" }).click();
            await page.locator('[data-match-table="overview"]').waitFor();
            const intervals = await page.evaluate(async () => {
              const samples: number[] = [];
              let prev = performance.now();
              for (let i = 0; i < 45; i += 1) {
                await new Promise<void>((resolveFrame) =>
                  requestAnimationFrame(() => resolveFrame()),
                );
                const now = performance.now();
                samples.push(now - prev);
                prev = now;
              }
              return samples;
            });
            const drawsAfter = await page.evaluate(
              () =>
                ((window as unknown as Record<string, unknown>)["__spellwakeWebGlStats"] as {
                  tabletopDrawCalls: number;
                }).tabletopDrawCalls,
            );
            const p50 = Number(quantile(intervals, 0.5).toFixed(2));
            const p95 = Number(quantile(intervals, 0.95).toFixed(2));
            telemetry["desktopFrameMs"] = {
              samples: intervals.length,
              p50,
              p95,
              tabletopDrawDelta: drawsAfter - drawsBefore,
            };
            assertCondition(
              intervals.length === 45 && Number.isFinite(p95) && p95 > 0,
              `Invalid frame interval telemetry: p50=${p50} p95=${p95}`,
            );
            assertCondition(
              drawsAfter > drawsBefore,
              `Tabletop draw calls did not increase during 45-frame rAF loop: before=${drawsBefore} after=${drawsAfter}`,
            );
            assertCondition(
              pageErrors.length === 0 && consoleErrors.length === 0,
              `Errors during rAF loop: page=${pageErrors.join("; ")} console=${consoleErrors.join("; ")}`,
            );
          },
        );

        await runtime.runCheck(
          "3d tabletop resize: resizes CSS box and WebGL backing buffer cleanly from 1440x900 to 1024x768",
          async () => {
            const before = await canvas.evaluate((el: HTMLCanvasElement) => ({
              cssW: el.getBoundingClientRect().width,
              bufW: el.width,
              bufH: el.height,
            }));
            await page.setViewportSize({ width: 1024, height: 768 });
            await page.waitForFunction(
              (prevBufW: number) => {
                const el = document.querySelector<HTMLCanvasElement>(
                  '[data-renderer="three-webgl2"] canvas',
                );
                return el !== null && el.width < prevBufW && el.width >= 500;
              },
              before.bufW,
              { timeout: 10_000 },
            );
            const after = await canvas.evaluate((el: HTMLCanvasElement) => ({
              cssW: el.getBoundingClientRect().width,
              bufW: el.width,
              bufH: el.height,
            }));
            const lost = await page.evaluate(() => {
              const raw = (window as unknown as Record<string, unknown>)[
                "__spellwakeWebGlStats"
              ] as { contextLost: boolean };
              return raw.contextLost;
            });
            assertCondition(!lost, "WebGL context lost during viewport resize");
            assertCondition(
              after.cssW < before.cssW &&
                after.cssW >= 500 &&
                after.bufW < before.bufW &&
                after.bufH < before.bufH,
              `Canvas CSS or backing buffer did not resize cleanly: before=${JSON.stringify(before)} after=${JSON.stringify(after)}`,
            );
            const overflow = await page.evaluate(
              () =>
                document.documentElement.scrollWidth >
                document.documentElement.clientWidth,
            );
            assertCondition(
              !overflow,
              "Horizontal overflow detected after 3D resize",
            );
            assertCondition(
              pageErrors.length === 0 && consoleErrors.length === 0,
              `Errors during resize: page=${pageErrors.join("; ")} console=${consoleErrors.join("; ")}`,
            );
          },
        );
        for (const mode of ["drag", "inspect", "quick"] as const) {
          const fromInspection = mode !== "drag";
          const quick = mode === "quick";
          await runtime.runCheck(
            quick ? "Fast acceptance continues the current cast flight"
              : fromInspection ? "Cast from inspection joins an occupied stack without jumping"
              : "hand right-click inspects, drag casts with automatic land taps and a labeled source",
            async () => {
              const table = fromInspection
                ? previewResponses(SNAPSHOT_WITH_PRINTS)
                : SNAPSHOT_WITH_PRINTS;
              const source = "obj-hand-6";
              const rotatedStackSource = "obj-stack-piledriver-rotated";
              const paySources = ["obj-s1-mountain-0", "obj-s1-mountain-1"];
              currentView = {
                ...table,
                castOffers: [{ source, cost: "{1}{R}", paySources,
                  payment: { spend: [{ color: "red", amount: "2" }] } }],
              };
              const batchUrl = `${runtime.apiOrigin}/v1/games/${GAME_ID}/cast-batch`;
              let castGate: Awaited<ReturnType<typeof holdCastResponse>> | undefined;
              await page.route(batchUrl, async route => {
                if (route.request().method() !== "POST") return route.fallback();
                const { requestId } = route.request().postDataJSON().commands.at(-1);
                const snapshot = {
                  ...table,
                  basis: { ...table.basis, revision: "15" },
                  throughEventSequence: "15",
                  movements: {
                    fromEventSequence: table.throughEventSequence,
                    toEventSequence: "15",
                    continuityMode: "forward" as const,
                    events: [
                      {
                        eventSequence: "15",
                        batchId: "qualify-3d-cast-15",
                        category: "stack" as const,
                        reason: "cast-commit" as const,
                        breaksContinuity: false,
                        sources: [
                          {
                            handle: source,
                            zone: "hand" as const,
                            ownerSeatId: table.viewerSeatId,
                            controllerSeatId: table.viewerSeatId,
                            visibility: "known" as const,
                          },
                        ],
                        destinations: [
                          {
                            handle: rotatedStackSource,
                            stackHandle: "stack-creature",
                            zone: "stack" as const,
                            ownerSeatId: table.viewerSeatId,
                            controllerSeatId: table.viewerSeatId,
                            visibility: "known" as const,
                          },
                        ],
                      },
                    ],
                    handleContinuity: [],
                  },
                  visibleObjects: table.visibleObjects.map(o => o.handle === source
                    ? { ...o, handle: rotatedStackSource, zone: "zone-stack" } : paySources.includes(o.handle) ? { ...o, tapped: true } : o),
                  zones: table.zones.map(z => z.visibility === "hidden" ? z : {
                    ...z, objects: z.zoneType === "stack" ? [...z.objects, rotatedStackSource] : z.objects.filter(id => id !== source),
                  }),
                  players: table.players.map(p => p.seatId !== table.viewerSeatId ? p
                    : { ...p, handCount: String(Number(p.handCount) - 1) }),
                  stack: [...table.stack, { handle: "stack-creature", controllerSeatId: table.viewerSeatId,
                    sourceObject: rotatedStackSource, label: "Goblin Piledriver", targets: [], unavailableTargets: "0" }],
                };
                await route.fulfill({
                  headers: CORS_HEADERS,
                  json: { status: "success", data: {
                    requestId, basis: snapshot.basis, actorSeatId: snapshot.viewerSeatId, snapshot,
                  } },
                });
              });
              try {
                await page.emulateMedia({ reducedMotion: "no-preference" });
                await page.reload();
                await waitForTabletopDraw(page);
                castGate = await holdCastResponse(page, batchUrl);
                // Interrupt each lift before it finishes. A stale projected top
                // can otherwise leave a normal-height button above the fan.
                const strips = await page.locator('button[data-zone="hand"]:enabled').evaluateAll(nodes =>
                  nodes.map(node => {
                    const r = node.getBoundingClientRect();
                    return { x: r.left + r.width / 2, y: Math.min(innerHeight, r.bottom) - 12,
                      anchor: node.parentElement?.getAttribute("data-anchor") };
                  }).sort((a, b) => a.x - b.x));
                assertCondition(strips.length >= 3, "No visible fan");
                for (const slot of [...strips, ...strips.slice().reverse()]) {
                  await page.mouse.move(slot.x, slot.y);
                  await page.evaluate(() => new Promise<void>(resolve => requestAnimationFrame(() => resolve())));
                }
                await page.mouse.move(60, 100);
                const missed = await page.evaluate(points => points.filter(({ x, y, anchor }) =>
                  !anchor || document.elementFromPoint(x, y)?.closest('button[data-zone="hand"]:enabled')
                    ?.parentElement?.getAttribute("data-anchor") !== anchor), strips);
                assertCondition(!missed.length, "Lost hand hit strips " + JSON.stringify(missed));
                const card = page.locator(`[data-anchor="card:${source}"] > button[data-playable="true"]`);
                const inspect = page.locator(`[data-physical-inspect="${source}"]`).first();
                assertCondition(await card.evaluate(el => getComputedStyle(el).cursor === "grab"),
                  "Hand card is missing the grab cursor");
                await card.click({ button: "right", timeout: 15_000 });
                await inspect.waitFor({ timeout: 15_000 });
                assertCondition(!await page.locator("[data-zoom-card]").count(),
                  "Tabletop inspection must use the physical 3D actor without mounting CardZoomOverlay");
                assertCondition(!await page.locator("[data-cast-handle], [data-physical-cast]").count(), "Inspecting started a cast");
                if (!fromInspection) {
                  const surface = inspect.locator("[data-physical-inspect-card]");
                  await surface.hover();
                  const box = await surface.boundingBox();
                  if (!box) throw new Error("Missing physical inspect hit surface");
                  for (const offset of [0, 2, 4]) {
                    await page.mouse.move(box.x + box.width * .75 + offset, box.y + box.height * .5);
                    const stable = await surface.evaluate(el =>
                      getComputedStyle(el).cursor === "grab" && el.matches(":hover"));
                    assertCondition(stable, "Mouse movement reset the physical inspected card surface");
                  }
                  await page.keyboard.press("Escape");
                  await inspect.waitFor({ state: "hidden", timeout: 10_000 });
                  await page.mouse.move(60, 100);
                  const slot = await card.boundingBox();
                  if (!slot) throw new Error("Lost the hand slot after inspection");
                  const { width, height } = page.viewportSize()!;
                  await page.mouse.move(slot.x + slot.width / 2, Math.min(height - 14, slot.y + slot.height - 10));
                  await page.mouse.down();
                  await page.mouse.move(width / 2, height * .42, { steps: 8 });
                  assertCondition(await page.evaluate(() =>
                    getComputedStyle(document.elementFromPoint(innerWidth / 2, innerHeight * .42)!).cursor === "grabbing"),
                    "Card lost the grabbing cursor during drag");
                }
                const [request] = await Promise.all([
                  page.waitForRequest(req => req.method() === "POST" && req.url() === batchUrl, { timeout: 20_000 }),
                  fromInspection
                    ? page.getByRole("button", { name: "Cast", exact: true }).click({ timeout: 20_000 })
                    : page.mouse.up(),
                ]);
                const actions = request.postDataJSON().commands.map((cmd: { action: { kind: string } }) => cmd.action.kind);
                await page.waitForFunction(gate => gate.buffered, castGate, { timeout: 20_000 });
                const cast = page.locator(`[data-physical-cast="${source}"]`).first();
                await cast.getByText("Casting", { exact: true }).waitFor({ timeout: 15_000 });
                assertCondition(!await page.locator("[data-cast-handle]").count(),
                  "Legacy DOM CastSource mounted during physical 3D casting");
                assertCondition(!await cast.locator("img").count(),
                  "Physical casting chrome must render zero DOM card face images");
                assertCondition(actions.join() === "activate-mana,activate-mana,cast-untargeted",
                  "Unexpected automatic payment sequence " + actions.join());
                assertCondition(!await page.getByText("Cost", { exact: true }).count(), "Unexpected cost pause");
                // The caption follows the actor from the drop point. Accept the
                // quick cast as it enters the rail, but measure settled poses otherwise.
                const castHost = await cast.elementHandle();
                await page.waitForFunction(el => el.getBoundingClientRect().x > innerWidth * .6,
                  castHost, { timeout: 15_000 });
                if (!quick) await castHost.waitForElementState("stable", { timeout: 15_000 });
                const castBox = await castHost.boundingBox();
                assertCondition(!!castBox && castBox.x > page.viewportSize()!.width * .6,
                  "Physical casting anchor out of right rail " + JSON.stringify(castBox));
                await castGate.evaluate(({ release }) => release());
                const selector = `[data-physical-stack="${table.stack.length + 1}"] [data-front]`;
                const front = page.locator(selector).first();
                await front.waitFor({ timeout: 15_000 });
                await inspect.waitFor({ state: "hidden", timeout: 10_000 });
                assertCondition(!await page.locator("[data-match-stack]").count(),
                  "Legacy DOM CompactSpellStack mounted during physical 3D stack");
                assertCondition(!await page.locator("[data-physical-stack] img").count(),
                  "Physical stack chrome must render zero DOM card face images");
                const after = await front.boundingBox();
                assertCondition(!!after, "Missing committed physical stack front slot");
                if (!fromInspection && castBox) {
                  // Casting and Stack are distinct Foreground destinations even on an empty stack.
                  assertCondition(castBox.y - after.y > 24,
                    "Expected distinct Casting -> Stack vertical separation on empty stack " +
                    JSON.stringify({ castBox, after }));
                }
              } finally {
                await castGate?.evaluate(({ restore }) => restore());
                await castGate?.dispose();
                await page.unrouteAll({ behavior: "wait" });
                currentView = SNAPSHOT_WITH_PRINTS;
              }
            },
          );
        }
        await runtime.runCheck(
          "attack selection is reversible and damage moves the original card toward its defender",
          async () => {
            const combat = previewScene("attack");
            const domain = combat.decisions[0]?.domain;
            if (domain?.kind !== "attackers") throw new Error("Missing attack fixture");
            const { attacker, defenders } = domain.choices[0]!;
            const defender = defenders[0]!;
            if (defender.kind !== "seat") throw new Error("Missing seat defender");
            currentView = combat;
            try {
              await page.emulateMedia({ reducedMotion: "no-preference" });
              await page.reload();
              await waitForTabletopDraw(page);
              const card = page.locator(`[data-anchor="card:${attacker}"] > button`).first();
              await card.waitFor({ state: "visible", timeout: 10000 });
              await card.click({ force: true, timeout: 10000 });
              await page.locator(`[data-anchor="card:${attacker}"] > button[aria-pressed="true"]`).waitFor({ timeout: 3000 });
              await card.click({ force: true, timeout: 10000 });
              await page.locator(`[data-anchor="card:${attacker}"] > button[aria-pressed="false"]`).waitFor({ timeout: 3000 });
              await page.mouse.move(40, 190);
              const home = await card.boundingBox();
              if (!home) throw new Error("Attack source disappeared");
              // The next stream snapshot publishes combat damage with an
              // authoritative forward movement batch so stationary handles
              // keep their VisualCardId and the original actor/DOM anchor lunges.
              currentView = {
                ...combat,
                basis: { ...combat.basis, revision: "13" },
                throughEventSequence: "13",
                decisions: [],
                turn: { ...combat.turn!, step: "combat-damage" },
                combat: { attackers: [{ attacker, defender }] },
                movements: {
                  continuityMode: "forward",
                  fromEventSequence: combat.throughEventSequence,
                  toEventSequence: "13",
                  events: [],
                  handleContinuity: [],
                },
              };
              await page.evaluate(
                ({ detail, attacker, home }) =>
                  new Promise<void>((resolve, reject) => {
                    const anchor = document.querySelector(`[data-anchor="card:${attacker}"]`);
                    const source = anchor?.querySelector("button");
                    if (!anchor || !source) {
                      reject(new Error("Attack source disappeared"));
                      return;
                    }
                    let sawLunge = false;
                    let maxDistance = 0;
                    let rafId = 0;
                    const started = performance.now();
                    const timeoutMs = 20_000;

                    const cleanup = () => {
                      observer.disconnect();
                      if (rafId) cancelAnimationFrame(rafId);
                    };

                    const sample = () => {
                      if (!source.isConnected) {
                        cleanup();
                        reject(new Error("Attack source DOM anchor was unmounted during combat damage"));
                        return true;
                      }
                      const r = source.getBoundingClientRect();
                      const distance = Math.hypot(
                        r.x - home.x + (r.width - home.width) / 2,
                        r.y - home.y + (r.height - home.height) / 2,
                      );
                      if (distance > maxDistance) maxDistance = distance;
                      if (!sawLunge && distance > home.height) {
                        sawLunge = true;
                      }
                      if (sawLunge && distance < home.height * 0.65) {
                        cleanup();
                        resolve();
                        return true;
                      }
                      if (performance.now() - started > timeoutMs) {
                        cleanup();
                        reject(
                          new Error(
                            `Combat lunge timed out (sawLunge=${sawLunge}, maxDistance=${maxDistance.toFixed(1)}, threshold=${home.height.toFixed(1)})`,
                          ),
                        );
                        return true;
                      }
                      return false;
                    };

                    const observer = new MutationObserver(() => {
                      sample();
                    });
                    observer.observe(anchor, { attributes: true, attributeFilter: ["style"] });

                    const tick = () => {
                      if (!sample()) {
                        rafId = requestAnimationFrame(tick);
                      }
                    };
                    rafId = requestAnimationFrame(tick);

                    // Dispatch synchronously after installing observers so slow
                    // software-rendered frames cannot miss the lunge peak.
                    window.dispatchEvent(new CustomEvent("fixture-snapshot", { detail }));
                  }),
                { detail: streamPayload(), attacker, home },
              );
            } finally {
              currentView = SNAPSHOT_WITH_PRINTS;
            }
          },
        );
      },
    );

    // Mobile 3D tabletop smoke benchmark
    await runtime.withAuthedPage(
      {
        token: OWNER_TOKEN,
        subject: SUBJECT,
        viewport: { width: 390, height: 844 },
        answer,
        extraRoutes: wireMatchRoutes,
      },
      async ({ page }) => {
        const pageErrors: string[] = [];
        const consoleErrors: string[] = [];
        page.on("pageerror", (err) => pageErrors.push(err.message));
        page.on("console", (msg) => {
          if (msg.type() === "error" && !isExpectedAssetConsoleNoise(msg.text())) {
            consoleErrors.push(msg.text());
          }
        });

        await runtime.runCheck(
          "3d tabletop mobile 390x844: mounts scoped WebGL canvas cleanly with tabletop draw calls and zero horizontal overflow",
          async () => {
            await page.goto(matchUrl(runtime.origin));
            const canvas = page.locator(
              '[data-renderer="three-webgl2"] canvas',
            );
            await canvas.waitFor({ state: "visible", timeout: 90_000 });
            await waitForTabletopDraw(page);
            const box = await canvas.boundingBox();
            const stats = await page.evaluate(() => {
              const raw = (window as unknown as Record<string, unknown>)[
                "__spellwakeWebGlStats"
              ] as { tabletopDrawCalls: number; contextLost: boolean };
              return {
                tabletopDrawCalls: raw.tabletopDrawCalls,
                contextLost: raw.contextLost,
                overflow:
                  document.documentElement.scrollWidth >
                  document.documentElement.clientWidth,
              };
            });
            telemetry["mobileWebGl"] = stats;
            assertCondition(
              box !== null && box.width >= 300 && box.height >= 300,
              `Unexpected mobile 3D canvas bounds: ${JSON.stringify(box)}`,
            );
            assertCondition(
              stats.tabletopDrawCalls > 0 && !stats.contextLost,
              `Mobile 3D render failed: ${JSON.stringify(stats)}`,
            );
            assertCondition(
              !stats.overflow,
              "Horizontal overflow detected on mobile 3D match tabletop",
            );
            assertCondition(
              pageErrors.length === 0 && consoleErrors.length === 0,
              `Mobile errors: page=${pageErrors.join("; ")} console=${consoleErrors.join("; ")}`,
            );
          },
        );
      },
    );

    const passedCount = runtime.checks.filter((c) => c.pass).length;
    const failedCount = runtime.checks.length - passedCount;
    console.log(`\n${passedCount} pass\n${failedCount} fail`);
    console.log(
      JSON.stringify(
        {
          suite: "rendering-3d-tabletop",
          passed: failedCount === 0,
          total: runtime.checks.length,
          passedCount,
          failedCount,
          telemetry,
          checks: runtime.checks,
        },
        null,
        2,
      ),
    );
    if (failedCount > 0) {
      process.exitCode = 1;
    }
  },
);
