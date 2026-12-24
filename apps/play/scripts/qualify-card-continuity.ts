/**
 * Automated physical actor-continuity and resource-lifetime qualification harness
 * for the live 3D match tabletop.
 *
 * Drives deterministic real-browser match interactions at an 800x600 CI viewport
 * with SwiftShader-safe timeouts and opt-in runtime diagnostics enabled:
 * 1. Hand hover sweep (7 cards): full scene rebuilds vs hover fast-path updates,
 *    frame times (median/p95/worst), and input-to-render latency.
 * 2. Battlefield hover: detects HTML overlay preview `<img>` spawns vs 3D actor lift.
 * 3. Card inspection (click + keyboard) & 50-cycle soak: actorInstanceId survival,
 *    material survival, overlay replacement detection, foil-card-stage allocations,
 *    and WebGL geometry/material/texture deltas across cycles.
 * 4. Graveyard browse -> inspect -> dismiss: detects FoldedStackBrowser DOM dialog
 *    close/reopen churn during inspection.
 * 5. Library open & scrub: measures synchronous GPU readback count/ms, PNG data URL
 *    encodes, click-to-open latency, and concealment preservation.
 * 6. Drag & cast -> stack -> resolve: traces originating hand actorInstanceId across
 *    Casting, Stack, and Battlefield resolution with realistic zone handle rotation.
 *
 * Modes:
 *   --baseline (default): proves every current defect signature is detected and
 *                         records full structured JSON baseline metrics.
 *   --strict [--phase=3|4|5|6|all]: enforces hard continuity & resource invariants.
 *
 * Usage:
 *   bun run play:qualify-card-continuity -- --baseline
 *   bun run play:qualify-card-continuity -- --strict --phase=3
 */
import type { BrowserContext, Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import type { PlayerObject, PlayerSnapshot } from "@spellwake/application-contracts";
import type { CardDiagnosticsSnapshot } from "@spellwake/game-scene";
import { previewSnapshot } from "../src/match/preview-table.ts";
import {
  evaluateContinuityReport,
  parseContinuityCliArgs,
  summarizeDistributionMs,
  type CardContinuityReport,
} from "../src/match/card-continuity-gates.ts";
import {
  CORS_HEADERS,
  apiError,
  apiFail,
  apiSuccess,
  assertCondition,
  makeUuid,
  withPlayE2eRuntime,
  type ApiReply,
} from "./playwright-harness.ts";

const CI_VIEWPORT = { width: 800, height: 600 } as const;

const SUBJECT = makeUuid(101);
const ACCOUNT = makeUuid(102);
const SESSION_ID = makeUuid(103);
const STANDARD = { id: makeUuid(110), key: "standard", name: "Standard" };
const MATCH_ID = makeUuid(2005);
const OWNER_TOKEN = "stand-in-card-continuity-token";
const APPEARANCE = {
  backId: "00000000-0000-4000-8000-000000000001",
  sleeveId: "e0000005-0001-4000-8000-000000000030",
  diceId: "00000000-0000-4000-8000-000000000015",
  playmatId: "e0000003-0001-4000-8000-000000000023",
  petId: "e0000007-0007-4000-8000-000000000001",
};

const CAST_SOURCE_HANDLE = "obj-hand-6";
const STACK_ROTATED_HANDLE = "obj-stack-piledriver-1";
const RESOLVED_BF_HANDLE = "obj-bf-piledriver-1";
const BF_HOVER_HANDLE = "obj-s1-goblin-guide-0";

type FixturePrinting = {
  cardName: string;
  typeLine: string;
  definitionId: string;
  printingId: string;
  externalPrintingRef: string;
  finish: "foil" | "nonfoil";
};

function crc32(bytes: Uint8Array): number {
  let crc = 0xffffffff;
  for (let i = 0; i < bytes.length; i += 1) {
    crc ^= bytes[i]!;
    for (let bit = 0; bit < 8; bit += 1) {
      crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
    }
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function pngChunk(type: string, data: Uint8Array): Buffer {
  const typeBuf = Buffer.from(type, "ascii");
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const body = Buffer.concat([typeBuf, data]);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(body), 0);
  return Buffer.concat([lenBuf, body, crcBuf]);
}

/** Generate a deterministic, valid card-proportioned RGB PNG in memory for offline tests. */
function generateCardArtPng(width = 126, height = 176): Buffer {
  const rowSize = 1 + width * 3;
  const raw = Buffer.alloc(rowSize * height);
  for (let y = 0; y < height; y += 1) {
    const rowStart = y * rowSize;
    raw[rowStart] = 0;
    const isBorder = y < 8 || y >= height - 8;
    const isArtBox = y >= 22 && y < 102;
    for (let x = 0; x < width; x += 1) {
      const px = rowStart + 1 + x * 3;
      const borderX = x < 8 || x >= width - 8;
      if (isBorder || borderX) {
        raw[px] = 22;
        raw[px + 1] = 20;
        raw[px + 2] = 24;
      } else if (isArtBox && x >= 12 && x < width - 12) {
        raw[px] = Math.min(255, 130 + ((x * 2 + y) % 90));
        raw[px + 1] = Math.min(255, 58 + ((y * 3) % 75));
        raw[px + 2] = Math.min(255, 42 + ((x + y) % 60));
      } else {
        raw[px] = 176;
        raw[px + 1] = 88;
        raw[px + 2] = 66;
      }
    }
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 2; // RGB
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;
  const compressed = deflateSync(raw, { level: 1 });
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", compressed),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

const LOCAL_CARD_ART_PNG = generateCardArtPng();
const LOCAL_SET_SVG = Buffer.from(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6" fill="#d8c8a0"/></svg>',
  "utf-8",
);

function buildContinuityFixture(): {
  snapshot: PlayerSnapshot;
  printings: readonly FixturePrinting[];
} {
  const base = previewSnapshot(2);
  const viewerSeat = base.viewerSeatId;
  const printingsByName = new Map<string, FixturePrinting>();
  let nextId = 5000;

  const ensurePrinting = (
    cardName: string,
    typeLine: string,
    preferFoil: boolean,
  ): FixturePrinting => {
    const existing = printingsByName.get(cardName);
    if (existing) return existing;
    nextId += 1;
    const entry: FixturePrinting = {
      cardName,
      typeLine,
      definitionId: makeUuid(nextId * 10 + 1),
      printingId: makeUuid(nextId * 10 + 2),
      externalPrintingRef: makeUuid(nextId * 10 + 3),
      finish: preferFoil ? "foil" : "nonfoil",
    };
    printingsByName.set(cardName, entry);
    return entry;
  };

  // Add a second & third card to the viewer's graveyard so the fan has multiple cards.
  const gyTemplate = base.visibleObjects.find((o) => o.handle === "obj-s1-gy-0")!;
  const extraGyCards: PlayerObject[] = [
    {
      ...gyTemplate,
      handle: "obj-s1-gy-1",
      identity: {
        kind: "known",
        definitionId: null,
        printingId: null,
        characteristics: {
          name: "Lightning Bolt",
          typeLine: "Instant",
          rulesText: "Lightning Bolt deals 3 damage to any target.",
          manaCost: "{R}",
          printedPower: null,
          printedToughness: null,
          printedLoyalty: null,
        },
        currentNames: ["Lightning Bolt"],
      },
    },
    {
      ...gyTemplate,
      handle: "obj-s1-gy-2",
      identity: {
        kind: "known",
        definitionId: null,
        printingId: null,
        characteristics: {
          name: "Goblin Guide",
          typeLine: "Creature — Goblin Scout",
          rulesText: "Haste",
          manaCost: "{R}",
          printedPower: "2",
          printedToughness: "2",
          printedLoyalty: null,
        },
        currentNames: ["Goblin Guide"],
      },
    },
  ];

  const allObjects = [...base.visibleObjects, ...extraGyCards].map((obj) => {
    if (obj.identity.kind !== "known") return obj;
    const name = obj.identity.characteristics.name;
    const isFoilCard =
      name === "Goblin Piledriver" ||
      name === "Goblin Guide" ||
      name === "Krenko, Mob Boss";
    const print = ensurePrinting(
      name,
      obj.identity.characteristics.typeLine,
      isFoilCard,
    );
    return {
      ...obj,
      identity: {
        ...obj.identity,
        definitionId: print.definitionId,
        printingId: print.printingId,
      },
    };
  });

  const zones = base.zones.map((zone) => {
    if (zone.handle === "zone-graveyard-s1" && zone.visibility === "visible") {
      return {
        ...zone,
        objects: [...zone.objects, "obj-s1-gy-1", "obj-s1-gy-2"],
      };
    }
    return zone;
  });

  const paySources = ["obj-s1-mountain-0", "obj-s1-mountain-1"];
  const snapshot: PlayerSnapshot = {
    ...base,
    visibleObjects: allObjects,
    zones,
    castOffers: [
      {
        source: CAST_SOURCE_HANDLE,
        cost: "{1}{R}",
        paySources,
        payment: { spend: [{ color: "red", amount: "2" }] },
      },
    ],
    players: base.players.map((p) =>
      p.seatId === viewerSeat ? { ...p, libraryCount: "40" } : p,
    ),
  };

  return {
    snapshot,
    printings: [...printingsByName.values()],
  };
}

const FIXTURE = buildContinuityFixture();
const BASE_SNAPSHOT = FIXTURE.snapshot;
let currentView: PlayerSnapshot = BASE_SNAPSHOT;
const GAME_ID = BASE_SNAPSHOT.basis.gameId;
const CONTEXT_ID = BASE_SNAPSHOT.basis.contextId;

const cursorPayload = {
  basis: BASE_SNAPSHOT.basis,
  viewerSeatId: BASE_SNAPSHOT.viewerSeatId,
  throughEventSequence: BASE_SNAPSHOT.throughEventSequence,
  token: "qualify-card-continuity-cursor-1",
};

const presentationPayload = {
  seats: BASE_SNAPSHOT.players.map((p) => ({
    seatId: p.seatId,
    appearance:
      p.seatId === BASE_SNAPSHOT.viewerSeatId
        ? APPEARANCE
        : { ...APPEARANCE, playmatId: null, petId: null, sleeveId: null },
  })),
};

const streamPayload = () => {
  const envelope = {
    status: "success",
    data: {
      kind: "snapshot",
      snapshot: currentView,
      cursor: {
        ...cursorPayload,
        basis: currentView.basis,
        throughEventSequence: currentView.throughEventSequence,
      },
      presentation: presentationPayload,
    },
  };
  return `data: ${JSON.stringify(envelope)}\n\n`;
};

const WEBGL_INSTRUMENTATION_SCRIPT = () => {
  const stats = {
    webgl2Contexts: 0,
    tabletopDrawCalls: 0,
    contextLost: false,
    renderer: null as string | null,
  };
  (window as unknown as Record<string, unknown>)["__spellwakeContinuityGl"] =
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
      const gl = ctx as WebGL2RenderingContext;
      try {
        const dbg = gl.getExtension("WEBGL_debug_renderer_info");
        stats.renderer = dbg
          ? String(gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL))
          : String(gl.getParameter(gl.RENDERER));
      } catch {
        // Ignore privacy-restricted renderer queries.
      }
      this.addEventListener("webglcontextlost", () => {
        stats.contextLost = true;
      });
      for (const methodName of [
        "drawArrays",
        "drawElements",
        "drawArraysInstanced",
        "drawElementsInstanced",
      ] as const) {
        const original = (gl as unknown as Record<string, unknown>)[methodName];
        if (typeof original === "function") {
          Object.defineProperty(gl, methodName, {
            configurable: true,
            value: (...args: unknown[]) => {
              if (isTabletop()) stats.tabletopDrawCalls += 1;
              return (original as (...a: unknown[]) => unknown).apply(gl, args);
            },
          });
        }
      }
    }
    return ctx;
  } as HTMLCanvasElement["getContext"];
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
      cursor: {
        ...cursorPayload,
        basis: currentView.basis,
        throughEventSequence: currentView.throughEventSequence,
      },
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
    const req = (body ?? {}) as {
      definitionIds?: string[];
      printingIds?: string[];
    };
    const requestedDefs = new Set(req.definitionIds ?? []);
    const requestedPrints = new Set(req.printingIds ?? []);
    const matchedCards = FIXTURE.printings
      .filter((p) => requestedDefs.has(p.definitionId))
      .sort((a, b) => a.definitionId.localeCompare(b.definitionId));
    const matchedPrintings = FIXTURE.printings
      .filter((p) => requestedPrints.has(p.printingId))
      .sort((a, b) => a.printingId.localeCompare(b.printingId));
    const setId = makeUuid(9901);
    return apiSuccess({
      cards: matchedCards.map((p) => ({
        id: p.definitionId,
        name: p.cardName,
        oracleRef: p.definitionId,
        typeLine: p.typeLine,
      })),
      printings: matchedPrintings.map((p, index) => ({
        id: p.printingId,
        definitionId: p.definitionId,
        externalPrintingRef: p.externalPrintingRef,
        rarity: "rare",
        finish: p.finish,
        collectorNumber: String(index + 1),
        language: "en",
        promoTypes: [],
        borderColor: "black",
        layout: "normal",
        squareCorners: false,
        backImageRef: null,
        set: {
          id: setId,
          name: "Core Set Fixture",
          code: "m10",
          iconSvgUrl: null,
        },
      })),
    });
  }
  return apiError(`Unhandled route: ${method} ${path}`, 404);
};

async function readDiagnostics(page: Page): Promise<CardDiagnosticsSnapshot> {
  const snap = await page.evaluate(() => {
    const bridge = (
      window as unknown as {
        __SPELLWAKE_CARD_DIAGNOSTICS__?: {
          getSnapshot: () => CardDiagnosticsSnapshot;
        };
      }
    ).__SPELLWAKE_CARD_DIAGNOSTICS__;
    return bridge ? bridge.getSnapshot() : null;
  });
  assertCondition(
    snap !== null && snap.scene !== null,
    "Expected window.__SPELLWAKE_CARD_DIAGNOSTICS__ with an active mounted scene",
  );
  return snap;
}

async function waitForTabletopReady(page: Page): Promise<void> {
  await page
    .locator("[data-match-table][data-room-id]:not([inert])")
    .waitFor({ timeout: 90_000 });
  await page.waitForFunction(
    () => {
      const gl = (
        window as unknown as {
          __spellwakeContinuityGl?: { tabletopDrawCalls: number };
        }
      ).__spellwakeContinuityGl;
      const diag = (
        window as unknown as {
          __SPELLWAKE_CARD_DIAGNOSTICS__?: {
            getSnapshot: () => CardDiagnosticsSnapshot;
          };
        }
      ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
      return (
        (gl?.tabletopDrawCalls ?? 0) > 0 &&
        diag?.sceneMounted === true &&
        (diag.scene?.activeActorCount ?? 0) > 0
      );
    },
    undefined,
    { timeout: 90_000 },
  );
  // Wait for catalogue printings & textures to settle on hand & battlefield actors.
  await page
    .waitForFunction(
      ({ castHandle, bfHandle }) => {
        const diag = (
          window as unknown as {
            __SPELLWAKE_CARD_DIAGNOSTICS__?: {
              getSnapshot: () => CardDiagnosticsSnapshot;
            };
          }
        ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
        const castActor = diag?.scene?.actorsByKey[castHandle];
        const bfActor = diag?.scene?.actorsByKey[bfHandle];
        return (
          Boolean(castActor?.faceSourceKey) &&
          !castActor!.faceSourceKey.startsWith("text:") &&
          Boolean(bfActor?.faceSourceKey) &&
          !bfActor!.faceSourceKey.startsWith("text:")
        );
      },
      { castHandle: CAST_SOURCE_HANDLE, bfHandle: BF_HOVER_HANDLE },
      { timeout: 15_000 },
    )
    .catch(async (error) => {
      const diag = await readDiagnostics(page);
      console.error("Card art wait failed", {
        castActor: diag.scene?.actorsByKey[CAST_SOURCE_HANDLE],
        bfActor: diag.scene?.actorsByKey[BF_HOVER_HANDLE],
        actorKeys: Object.keys(diag.scene?.actorsByKey ?? {}),
      });
      throw error;
    });
  await page.evaluate(
    () =>
      new Promise<void>((resolve) =>
        requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
      ),
  );
}

const cliOptions = parseContinuityCliArgs(process.argv.slice(2));
const matchUrl = (origin: string) =>
  `${origin}/match/${encodeURIComponent(GAME_ID)}?context=${encodeURIComponent(CONTEXT_ID)}&match=${encodeURIComponent(MATCH_ID)}&cardDiagnostics=1`;

await withPlayE2eRuntime(
  "card-continuity",
  { authPort: 59961, apiPort: 59962 },
  async (runtime) => {
    const wireMatchRoutes = async (context: BrowserContext): Promise<void> => {
      await context.addInitScript(WEBGL_INSTRUMENTATION_SCRIPT);
      await context.route("**/*.glb*", (route) => route.continue());
      await context.route("https://cards.scryfall.io/**", (route) =>
        route.fulfill({
          status: 200,
          headers: {
            ...CORS_HEADERS,
            "content-type": "image/png",
            "cache-control": "public, max-age=3600",
          },
          body: LOCAL_CARD_ART_PNG,
        }),
      );
      await context.route("https://svgs.scryfall.io/**", (route) =>
        route.fulfill({
          status: 200,
          headers: {
            ...CORS_HEADERS,
            "content-type": "image/svg+xml",
          },
          body: LOCAL_SET_SVG,
        }),
      );
      await context.route("https://api.scryfall.com/**", (route) =>
        route.fulfill({
          status: 200,
          headers: {
            ...CORS_HEADERS,
            "content-type": "application/json",
          },
          body: JSON.stringify({
            image_uris: {
              art_crop: "https://cards.scryfall.io/art_crop/front/0/0/offline-portrait.jpg",
            },
          }),
        }),
      );
      await context.addInitScript(() => {
        const original = window.fetch.bind(window);
        const fetchStream = async (
          input: RequestInfo | URL,
          init?: RequestInit,
        ) => {
          const response = await original(input, init);
          if (!response.headers.get("content-type")?.startsWith("text/event-stream")) {
            return response;
          }
          const first = new Uint8Array(await response.arrayBuffer());
          const encoder = new TextEncoder();
          let cleanup: () => void;
          const stream = new ReadableStream<Uint8Array>({
            start(controller) {
              controller.enqueue(first);
              const push = (event: Event) =>
                controller.enqueue(
                  encoder.encode((event as CustomEvent<string>).detail),
                );
              window.addEventListener("fixture-snapshot", push);
              const timer = window.setInterval(
                () => controller.enqueue(encoder.encode(": keepalive\n\n")),
                5000,
              );
              cleanup = () => {
                window.clearInterval(timer);
                window.removeEventListener("fixture-snapshot", push);
              };
              init?.signal?.addEventListener(
                "abort",
                () => {
                  cleanup();
                  if (controller.desiredSize !== null) controller.close();
                },
                { once: true },
              );
            },
            cancel() {
              cleanup();
            },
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

    let report!: CardContinuityReport;

    await runtime.withAuthedPage(
      {
        token: OWNER_TOKEN,
        subject: SUBJECT,
        viewport: { ...CI_VIEWPORT },
        answer,
        extraRoutes: wireMatchRoutes,
      },
      async ({ page }) => {
        await page.emulateMedia({ reducedMotion: "no-preference" });
        await page.goto(matchUrl(runtime.origin));
        await waitForTabletopReady(page);

        const glInfo = await page.evaluate(() => {
          const gl = (
            window as unknown as {
              __spellwakeContinuityGl?: { renderer: string | null };
            }
          ).__spellwakeContinuityGl;
          const renderer = gl?.renderer ?? null;
          return {
            renderer,
            isSoftwareRenderer:
              /swiftshader|llvmpipe|softpipe|software|basic render/i.test(
                renderer ?? "",
              ),
          };
        });

        // ── Scenario 1: Hand hover sweep (7 cards) ──────────────────────────
        const handHoverSweep = await (async () => {
          await page.mouse.move(40, 120);
          await page.evaluate(
            () =>
              new Promise<void>((r) =>
                requestAnimationFrame(() => requestAnimationFrame(() => r())),
              ),
          );

          const slots = await page
            .locator('button[data-zone="hand"]:enabled')
            .evaluateAll((nodes) =>
              nodes
                .map((node) => {
                  const r = node.getBoundingClientRect();
                  const anchor = node.parentElement?.getAttribute("data-anchor") ?? "";
                  const handle = anchor.startsWith("card:")
                    ? anchor.slice("card:".length)
                    : "";
                  return {
                    handle,
                    x: r.left + r.width / 2,
                    y: Math.min(window.innerHeight - 10, r.bottom - 10),
                  };
                })
                .filter((slot) => slot.handle.length > 0)
                .sort((a, b) => a.x - b.x),
            );
          const sweepTargets = slots.slice(0, 7);
          assertCondition(
            sweepTargets.length >= 7,
            `Expected at least 7 hand cards for hover sweep, found ${sweepTargets.length}`,
          );

          const before = await readDiagnostics(page);
          const frameIntervals: number[] = [];
          const inputToRenderSamples: number[] = [];

          // Record rAF intervals continuously while sweeping across all 7 cards.
          await page.evaluate(() => {
            const state = {
              active: true,
              intervals: [] as number[],
              last: performance.now(),
            };
            (window as unknown as Record<string, unknown>)["__hoverFrameSampler"] =
              state;
            const step = () => {
              const now = performance.now();
              state.intervals.push(now - state.last);
              state.last = now;
              if (state.active) requestAnimationFrame(step);
            };
            requestAnimationFrame(step);
          });

          for (const slot of sweepTargets) {
            const started = performance.now();
            await page.mouse.move(slot.x, slot.y);
            await page.waitForFunction(
              (handle: string) => {
                const diag = (
                  window as unknown as {
                    __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                      getSnapshot: () => CardDiagnosticsSnapshot;
                    };
                  }
                ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
                return diag?.scene?.actorsByKey[handle]?.raised === true;
              },
              slot.handle,
              { timeout: 10_000 },
            );
            // Wait one animation frame for the raised card render to commit.
            await page.evaluate(
              () => new Promise<void>((r) => requestAnimationFrame(() => r())),
            );
            inputToRenderSamples.push(performance.now() - started);
          }

          await page.mouse.move(40, 120);
          await page.evaluate(
            () =>
              new Promise<void>((r) =>
                requestAnimationFrame(() => requestAnimationFrame(() => r())),
              ),
          );

          const sampledFrames = await page.evaluate(() => {
            const state = (
              window as unknown as {
                __hoverFrameSampler?: { active: boolean; intervals: number[] };
              }
            ).__hoverFrameSampler;
            if (!state) return [];
            state.active = false;
            return state.intervals;
          });
          frameIntervals.push(...sampledFrames);

          const after = await readDiagnostics(page);
          return {
            cardsSwept: sweepTargets.length,
            fullSceneRebuildsDelta:
              after.scene!.fullSceneRebuilds - before.scene!.fullSceneRebuilds,
            hoverFastPathUpdatesDelta:
              after.scene!.hoverFastPathUpdates -
              before.scene!.hoverFastPathUpdates,
            actorsCreatedDelta:
              after.scene!.actorsCreated - before.scene!.actorsCreated,
            actorsDisposedDelta:
              after.scene!.actorsDisposed - before.scene!.actorsDisposed,
            frameTimesMs: summarizeDistributionMs(frameIntervals),
            inputToRenderLatencyMs: summarizeDistributionMs(inputToRenderSamples),
          };
        })();

        // ── Scenario 2: Battlefield hover ───────────────────────────────────
        const battlefieldHover = await (async () => {
          await page.mouse.move(40, 120);
          const before = await readDiagnostics(page);
          const actorBefore = before.scene!.actorsByKey[BF_HOVER_HANDLE] ?? null;
          assertCondition(
            actorBefore !== null,
            `Expected battlefield actor for ${BF_HOVER_HANDLE}`,
          );

          const bfButton = page
            .locator(`[data-anchor="card:${BF_HOVER_HANDLE}"] > button`)
            .first();
          const box = await bfButton.boundingBox();
          assertCondition(box !== null, `Missing bounding box for ${BF_HOVER_HANDLE}`);

          const hoverStart = performance.now();
          await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);

          // Wait up to 900ms to detect whether the 270ms HTML preview <img> spawns.
          let htmlPreviewImgSpawned = false;
          let htmlPreviewDelayMs: number | null = null;
          try {
            await page
              .locator("[data-match-table] > img")
              .first()
              .waitFor({ state: "visible", timeout: 900 });
            htmlPreviewImgSpawned = true;
            htmlPreviewDelayMs = Number((performance.now() - hoverStart).toFixed(2));
          } catch {
            htmlPreviewImgSpawned = false;
            htmlPreviewDelayMs = null;
          }

          const during = await readDiagnostics(page);
          const actorDuring = during.scene!.actorsByKey[BF_HOVER_HANDLE] ?? null;

          await page.mouse.move(40, 120);
          await page.evaluate(
            () =>
              new Promise<void>((r) =>
                requestAnimationFrame(() => requestAnimationFrame(() => r())),
              ),
          );
          const after = await readDiagnostics(page);
          const actorAfter = after.scene!.actorsByKey[BF_HOVER_HANDLE] ?? null;

          return {
            targetHandle: BF_HOVER_HANDLE,
            actorInstanceIdBefore: actorBefore.actorInstanceId,
            actorInstanceIdAfter: actorAfter?.actorInstanceId ?? null,
            actorVisibleDuringHover: actorDuring?.visible ?? false,
            actorRaisedDuringHover: actorDuring?.raised ?? false,
            htmlPreviewImgSpawned,
            htmlPreviewDelayMs,
            fullSceneRebuildsDelta:
              after.scene!.fullSceneRebuilds - before.scene!.fullSceneRebuilds,
          };
        })();

        // ── Scenario 3: Card inspection (click + keyboard) & 50-cycle soak ──
        const cardInspection = await (async () => {
          const targetLocator = page
            .locator(`[data-anchor="card:${CAST_SOURCE_HANDLE}"] > button`)
            .first();
          const inspectLocator = page
            .locator("[data-zoom-card], [data-physical-inspect]")
            .first();

          // 3A. Click inspection
          await page.mouse.move(40, 120);
          const beforeClick = await readDiagnostics(page);
          const actorBeforeClick =
            beforeClick.scene!.actorsByKey[CAST_SOURCE_HANDLE] ?? null;
          assertCondition(
            actorBeforeClick !== null,
            `Expected hand actor for ${CAST_SOURCE_HANDLE}`,
          );

          const clickStart = performance.now();
          await targetLocator.click({ timeout: 15_000 });
          await inspectLocator.waitFor({ state: "visible", timeout: 15_000 }).catch(() => {});
          const clickToInspectLatencyMs = Number(
            (performance.now() - clickStart).toFixed(2),
          );

          // Wait briefly for FoilCardCanvas's 16ms + rAF deferred stage mount if legacy overlay mounted;
          // for physical 3D inspection, settle two animation frames to verify zero foil stages spawn.
          const clickHasLegacyZoom = (await page.locator("[data-zoom-card]").count()) > 0;
          if (clickHasLegacyZoom) {
            await page
              .waitForFunction(
                (prevCreated: number) => {
                  const diag = (
                    window as unknown as {
                      __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                        getSnapshot: () => CardDiagnosticsSnapshot;
                      };
                    }
                  ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
                  return (diag?.foilStages.foilStageCreated ?? 0) > prevCreated;
                },
                beforeClick.foilStages.foilStageCreated,
                { timeout: 1_500 },
              )
              .catch(() => {});
          } else {
            await page.evaluate(
              () =>
                new Promise<void>((resolve) =>
                  requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
                ),
            );
          }

          const duringClick = await readDiagnostics(page);
          const actorDuringClick =
            duringClick.scene!.actorsByKey[CAST_SOURCE_HANDLE] ?? null;
          const clickDom = await page.evaluate(() => ({
            overlayDialogMounted:
              document.querySelector("dialog[open] [data-zoom-card]") !== null,
            zoomCardMounted: document.querySelector("[data-zoom-card]") !== null,
          }));

          const closeStart = performance.now();
          await page.keyboard.press("Escape");
          await inspectLocator.waitFor({ state: "hidden", timeout: 10_000 }).catch(() => {});
          await page.waitForFunction(
            (handle: string) => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              return diag?.scene?.actorsByKey[handle]?.visible === true;
            },
            CAST_SOURCE_HANDLE,
            { timeout: 10_000 },
          );
          const closeToRestoreLatencyMs = Number(
            (performance.now() - closeStart).toFixed(2),
          );
          const afterClick = await readDiagnostics(page);
          const actorAfterClick =
            afterClick.scene!.actorsByKey[CAST_SOURCE_HANDLE] ?? null;

          const clickInspect = {
            targetHandle: CAST_SOURCE_HANDLE,
            actorInstanceIdBefore: actorBeforeClick.actorInstanceId,
            actorMaterialIdBefore: actorBeforeClick.materialInstanceId,
            actorVisibleDuringInspect: actorDuringClick?.visible ?? false,
            actorInstanceIdAfterClose: actorAfterClick?.actorInstanceId ?? null,
            actorMaterialIdAfterClose: actorAfterClick?.materialInstanceId ?? null,
            overlayDialogMounted: clickDom.overlayDialogMounted,
            zoomCardMounted: clickDom.zoomCardMounted,
            foilStageCreatedDelta:
              duringClick.foilStages.foilStageCreated -
              beforeClick.foilStages.foilStageCreated,
            foilStageActiveDuringInspect: duringClick.foilStages.foilStageActive,
            clickToInspectLatencyMs,
            closeToRestoreLatencyMs,
          };

          // 3B. Keyboard inspection (focus button + Enter)
          const beforeKey = await readDiagnostics(page);
          const actorBeforeKey =
            beforeKey.scene!.actorsByKey[CAST_SOURCE_HANDLE] ?? null;
          await targetLocator.focus();
          const keyStart = performance.now();
          await page.keyboard.press("Enter");
          await inspectLocator.waitFor({ state: "visible", timeout: 15_000 }).catch(() => {});
          const keyToInspectLatencyMs = Number(
            (performance.now() - keyStart).toFixed(2),
          );
          const keyHasLegacyZoom = (await page.locator("[data-zoom-card]").count()) > 0;
          if (keyHasLegacyZoom) {
            await page
              .waitForFunction(
                (prevCreated: number) => {
                  const diag = (
                    window as unknown as {
                      __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                        getSnapshot: () => CardDiagnosticsSnapshot;
                      };
                    }
                  ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
                  return (diag?.foilStages.foilStageCreated ?? 0) > prevCreated;
                },
                beforeKey.foilStages.foilStageCreated,
                { timeout: 1_500 },
              )
              .catch(() => {});
          } else {
            await page.evaluate(
              () =>
                new Promise<void>((resolve) =>
                  requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
                ),
            );
          }

          const duringKey = await readDiagnostics(page);
          const actorDuringKey =
            duringKey.scene!.actorsByKey[CAST_SOURCE_HANDLE] ?? null;
          const keyDom = await page.evaluate(() => ({
            overlayDialogMounted:
              document.querySelector("dialog[open] [data-zoom-card]") !== null,
            zoomCardMounted: document.querySelector("[data-zoom-card]") !== null,
          }));
          await page.keyboard.press("Escape");
          await inspectLocator.waitFor({ state: "hidden", timeout: 10_000 }).catch(() => {});
          await page.waitForFunction(
            (handle: string) => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              return diag?.scene?.actorsByKey[handle]?.visible === true;
            },
            CAST_SOURCE_HANDLE,
            { timeout: 10_000 },
          );

          const keyboardInspect = {
            targetHandle: CAST_SOURCE_HANDLE,
            actorInstanceIdBefore: actorBeforeKey?.actorInstanceId ?? null,
            actorVisibleDuringInspect: actorDuringKey?.visible ?? false,
            overlayDialogMounted: keyDom.overlayDialogMounted,
            zoomCardMounted: keyDom.zoomCardMounted,
            foilStageCreatedDelta:
              duringKey.foilStages.foilStageCreated -
              beforeKey.foilStages.foilStageCreated,
            keyToInspectLatencyMs,
          };

          // 3C. 50-cycle open/close inspection soak
          const totalCycles = cliOptions.soakCycles;
          const warmupCycle = Math.min(5, totalCycles);
          // Use reduced-motion for the 50-cycle soak so close/open cycles don't
          // spend 25s waiting on exit animations, while still exercising every
          // inspection transition and Three.js resource check.
          await page.emulateMedia({ reducedMotion: "reduce" });
          const soakStartSnap = await readDiagnostics(page);
          let warmupSnap: CardDiagnosticsSnapshot = soakStartSnap;
          const openLatencies: number[] = [];
          const closeLatencies: number[] = [];
          let cyclesCompleted = 0;

          for (let cycle = 1; cycle <= totalCycles; cycle += 1) {
            const preCycle = await readDiagnostics(page);
            const tOpen = performance.now();
            await targetLocator.click({ timeout: 15_000 });
            await inspectLocator.waitFor({ state: "visible", timeout: 10_000 }).catch(() => {});
            openLatencies.push(performance.now() - tOpen);

            if (clickHasLegacyZoom) {
              // Allow FoilCardCanvas's 16ms + rAF mount timer to fire when present.
              await page
                .waitForFunction(
                  (prevCreated: number) => {
                    const diag = (
                      window as unknown as {
                        __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                          getSnapshot: () => CardDiagnosticsSnapshot;
                        };
                      }
                    ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
                    return (diag?.foilStages.foilStageCreated ?? 0) > prevCreated;
                  },
                  preCycle.foilStages.foilStageCreated,
                  { timeout: 300 },
                )
                .catch(() => {});
            } else {
              await page.evaluate(
                () =>
                  new Promise<void>((resolve) =>
                    requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
                  ),
              );
            }

            const tClose = performance.now();
            await page.keyboard.press("Escape");
            await inspectLocator.waitFor({ state: "hidden", timeout: 10_000 }).catch(() => {});
            await page.waitForFunction(
              (handle: string) => {
                const diag = (
                  window as unknown as {
                    __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                      getSnapshot: () => CardDiagnosticsSnapshot;
                    };
                  }
                ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
                return diag?.scene?.actorsByKey[handle]?.visible === true;
              },
              CAST_SOURCE_HANDLE,
              { timeout: 10_000 },
            );
            closeLatencies.push(performance.now() - tClose);
            cyclesCompleted = cycle;

            if (cycle === warmupCycle) {
              warmupSnap = await readDiagnostics(page);
            }
          }

          await page.emulateMedia({ reducedMotion: "no-preference" });
          const soakEndSnap = await readDiagnostics(page);

          const soak50Cycles = {
            cyclesCompleted,
            warmupCycle,
            foilStageCreatedDelta:
              soakEndSnap.foilStages.foilStageCreated -
              soakStartSnap.foilStages.foilStageCreated,
            foilStageDisposedDelta:
              soakEndSnap.foilStages.foilStageDisposed -
              soakStartSnap.foilStages.foilStageDisposed,
            foilStageActiveAfter: soakEndSnap.foilStages.foilStageActive,
            actorsCreatedDelta:
              soakEndSnap.scene!.actorsCreated -
              soakStartSnap.scene!.actorsCreated,
            actorsDisposedDelta:
              soakEndSnap.scene!.actorsDisposed -
              soakStartSnap.scene!.actorsDisposed,
            activeActorDelta:
              soakEndSnap.scene!.activeActorCount -
              soakStartSnap.scene!.activeActorCount,
            geometriesDelta:
              soakEndSnap.scene!.memory.geometries -
              soakStartSnap.scene!.memory.geometries,
            materialsDelta:
              soakEndSnap.scene!.memory.materials -
              soakStartSnap.scene!.memory.materials,
            texturesDelta:
              soakEndSnap.scene!.memory.textures -
              soakStartSnap.scene!.memory.textures,
            geometriesAfterWarmupDelta:
              soakEndSnap.scene!.memory.geometries -
              warmupSnap.scene!.memory.geometries,
            materialsAfterWarmupDelta:
              soakEndSnap.scene!.memory.materials -
              warmupSnap.scene!.memory.materials,
            texturesAfterWarmupDelta:
              soakEndSnap.scene!.memory.textures -
              warmupSnap.scene!.memory.textures,
            cycleOpenLatencyMs: summarizeDistributionMs(openLatencies),
            cycleCloseLatencyMs: summarizeDistributionMs(closeLatencies),
          };

          return { clickInspect, keyboardInspect, soak50Cycles };
        })();

        // ── Scenario 4: Graveyard open -> inspect -> dismiss ────────────────
        const graveyardBrowseInspect = await (async () => {
          const gyButton = page
            .locator(
              `button[data-board-card="${BASE_SNAPSHOT.viewerSeatId}"][data-pile="graveyard"]`,
            )
            .first();
          await gyButton.waitFor({ state: "visible", timeout: 15_000 });

          const pileDialogSelector =
            'dialog:has([role="listbox"][aria-orientation="horizontal"])';
          const physicalGySelector = '[data-physical-pile="graveyard"]';
          const openStart = performance.now();
          await gyButton.click({ timeout: 15_000 });
          const pileCard = page.locator('[data-pile-index="0"]').first();
          await pileCard.waitFor({ state: "visible", timeout: 15_000 });
          const openToFanLatencyMs = Number(
            (performance.now() - openStart).toFixed(2),
          );

          const openState = await page.evaluate(
            ({ dialogSel, physicalSel }: { dialogSel: string; physicalSel: string }) => {
              const dlg = document.querySelector<HTMLDialogElement>(dialogSel);
              const phys = document.querySelector<HTMLElement>(physicalSel);
              const cardEl = document.querySelector<HTMLElement>('[data-pile-index="0"]');
              return {
                foldedStackDialogMounted: Boolean(dlg && dlg.open),
                physicalPileMounted: Boolean(phys),
                cardKey: cardEl?.dataset.pileCardKey ?? null,
                zeroChromeViolations: phys
                  ? phys.querySelectorAll('h1, h2, h3, [role="tab"], button[aria-label="Close viewer"]').length
                  : 0,
              };
            },
            { dialogSel: pileDialogSelector, physicalSel: physicalGySelector },
          );
          if (openState.physicalPileMounted) {
            assertCondition(
              openState.zeroChromeViolations === 0,
              `Physical graveyard fan must render zero chrome (found ${openState.zeroChromeViolations} heading/tab/close elements)`,
            );
          }

          const beforeInspectDiag = await readDiagnostics(page);
          const pileActorBefore = openState.cardKey
            ? (beforeInspectDiag.scene?.actorsByKey[openState.cardKey] ?? null)
            : null;

          const inspectStart = performance.now();
          await pileCard.click({ timeout: 15_000 });
          const inspectLocator = page
            .locator("[data-physical-inspect], [data-zoom-card]")
            .first();
          await inspectLocator.waitFor({ state: "visible", timeout: 15_000 }).catch(() => {});
          const fanToInspectLatencyMs = Number(
            (performance.now() - inspectStart).toFixed(2),
          );

          const duringInspectDom = await page.evaluate(
            ({ dialogSel, physicalSel }: { dialogSel: string; physicalSel: string }) => {
              const dlg = document.querySelector<HTMLDialogElement>(dialogSel);
              const phys = document.querySelector<HTMLElement>(physicalSel);
              return {
                pileDialogOpen: Boolean(dlg && dlg.open),
                physicalPileVisible: Boolean(phys),
                inspectOverlayMounted:
                  document.querySelector("dialog[open] [data-zoom-card]") !== null,
              };
            },
            { dialogSel: pileDialogSelector, physicalSel: physicalGySelector },
          );
          if (openState.physicalPileMounted && pileActorBefore && openState.cardKey) {
            const duringInspectDiag = await readDiagnostics(page);
            const pileActorDuring =
              duringInspectDiag.scene?.actorsByKey[openState.cardKey] ?? null;
            assertCondition(
              pileActorDuring !== null &&
                pileActorDuring.visible &&
                pileActorDuring.actorInstanceId === pileActorBefore.actorInstanceId,
              `Graveyard inspected card must preserve the exact live 3D pile actor (${pileActorBefore.actorInstanceId} -> ${pileActorDuring?.actorInstanceId ?? "missing"})`,
            );
          }

          const pileDialogClosedDuringInspect = openState.foldedStackDialogMounted
            ? !duringInspectDom.pileDialogOpen
            : !duringInspectDom.physicalPileVisible;

          const dismissStart = performance.now();
          await page.keyboard.press("Escape");
          await inspectLocator.waitFor({ state: "hidden", timeout: 10_000 }).catch(() => {});
          await pileCard.waitFor({ state: "visible", timeout: 10_000 });
          const inspectDismissToFanLatencyMs = Number(
            (performance.now() - dismissStart).toFixed(2),
          );

          const pileDialogReopenedAfterInspect = await page.evaluate(
            (sel: string) => {
              const dlg = document.querySelector<HTMLDialogElement>(sel);
              return Boolean(dlg && dlg.open);
            },
            pileDialogSelector,
          );

          // Dismiss graveyard viewer cleanly before Scenario 5.
          await page.keyboard.press("Escape");
          await page
            .locator(`${physicalGySelector}, ${pileDialogSelector}`)
            .waitFor({ state: "hidden", timeout: 10_000 })
            .catch(() => {});

          return {
            foldedStackDialogMounted: openState.foldedStackDialogMounted,
            pileDialogClosedDuringInspect,
            pileDialogReopenedAfterInspect,
            inspectOverlayMounted: duringInspectDom.inspectOverlayMounted,
            openToFanLatencyMs,
            fanToInspectLatencyMs,
            inspectDismissToFanLatencyMs,
          };
        })();

        // ── Scenario 5: Library open & scrub ────────────────────────────────
        const libraryOpenScrub = await (async () => {
          const libButton = page.locator("button[data-home-library]").first();
          await libButton.waitFor({ state: "visible", timeout: 15_000 });

          const before = await readDiagnostics(page);
          const openStart = performance.now();
          await libButton.click({ timeout: 15_000 });

          const pileDialogSelector =
            'dialog:has([role="listbox"][aria-orientation="horizontal"])';
          const physicalLibSelector = '[data-physical-pile="library"]';
          const scrubSlider = page.locator('input[type="range"]').first();
          await scrubSlider.waitFor({ state: "visible", timeout: 15_000 });
          const clickToOpenLatencyMs = Number(
            (performance.now() - openStart).toFixed(2),
          );

          const afterOpen = await readDiagnostics(page);
          const libDom = await page.evaluate(
            ({ dialogSel, physicalSel }: { dialogSel: string; physicalSel: string }) => {
              const dlg = document.querySelector<HTMLDialogElement>(dialogSel);
              const phys = document.querySelector<HTMLElement>(physicalSel);
              return {
                foldedStackDialogMounted: Boolean(dlg && dlg.open),
                physicalLibraryMounted: Boolean(phys),
                zeroChromeViolations: phys
                  ? phys.querySelectorAll('h1, h2, h3, [role="tab"], button[aria-label="Close viewer"]').length
                  : 0,
              };
            },
            { dialogSel: pileDialogSelector, physicalSel: physicalLibSelector },
          );
          if (libDom.physicalLibraryMounted) {
            assertCondition(
              libDom.zeroChromeViolations === 0,
              `Physical library spread must render ONLY the scrub slider (found ${libDom.zeroChromeViolations} title/tab/close elements)`,
            );
          }

          // Scrub through the library with keyboard arrows on the slider.
          await scrubSlider.focus();
          let scrubSteps = 0;
          const initialVal = await scrubSlider.inputValue();
          for (let s = 0; s < 3; s += 1) {
            await page.keyboard.press("ArrowRight");
            scrubSteps += 1;
          }
          const afterVal = await scrubSlider.inputValue();
          const scrubCompleted = Number(afterVal) > Number(initialVal);

          const afterScrubDiag = await readDiagnostics(page);
          const hiddenCardsConcealed = await page.evaluate(() => {
            const items = Array.from(
              document.querySelectorAll<HTMLElement>('[role="option"][data-pile-index]'),
            );
            return (
              items.length > 0 &&
              items.every(
                (el) =>
                  el.getAttribute("data-hidden-face") === "true" &&
                  el.getAttribute("aria-label") === "Face-down card",
              )
            );
          }) &&
            (afterScrubDiag.scene?.actors
              .filter((a) => a.key.startsWith("lib:"))
              .every((a) => a.faceDown && a.faceSourceKey === "") ??
              true);

          // Dismiss library viewer cleanly before Scenario 6.
          await page.keyboard.press("Escape");
          await page
            .locator(`${physicalLibSelector}, ${pileDialogSelector}`)
            .waitFor({ state: "hidden", timeout: 10_000 })
            .catch(() => {});

          return {
            foldedStackDialogMounted: libDom.foldedStackDialogMounted,
            gpuReadbackCountDelta:
              afterOpen.libraryBack.gpuReadbackCount -
              before.libraryBack.gpuReadbackCount,
            gpuReadbackTotalMsDelta: Number(
              (
                afterOpen.libraryBack.gpuReadbackTotalMs -
                before.libraryBack.gpuReadbackTotalMs
              ).toFixed(3),
            ),
            dataUrlEncodeCountDelta:
              afterOpen.libraryBack.dataUrlEncodeCount -
              before.libraryBack.dataUrlEncodeCount,
            dataUrlEncodeTotalMsDelta: Number(
              (
                afterOpen.libraryBack.dataUrlEncodeTotalMs -
                before.libraryBack.dataUrlEncodeTotalMs
              ).toFixed(3),
            ),
            captureTotalMsDelta: Number(
              (
                afterOpen.libraryBack.captureTotalMs -
                before.libraryBack.captureTotalMs
              ).toFixed(3),
            ),
            clickToOpenLatencyMs,
            scrubCompleted,
            scrubSteps,
            hiddenCardsConcealed,
          };
        })();

        // ── Scenario 6: Drag & cast -> stack -> resolve ─────────────────────
        const dragCastStackResolve = await (async () => {
          const paySources = ["obj-s1-mountain-0", "obj-s1-mountain-1"];
          const batchUrl = `${runtime.apiOrigin}/v1/games/${GAME_ID}/cast-batch`;
          let finishCast!: () => void;
          const holdCast = new Promise<void>((resolve) => {
            finishCast = resolve;
          });

          const handCardObj = BASE_SNAPSHOT.visibleObjects.find(
            (o) => o.handle === CAST_SOURCE_HANDLE,
          )!;
          assertCondition(
            handCardObj !== undefined,
            `Missing fixture card ${CAST_SOURCE_HANDLE}`,
          );

          const buildStackSnapshot = (): PlayerSnapshot => ({
            ...BASE_SNAPSHOT,
            basis: { ...BASE_SNAPSHOT.basis, revision: "15" },
            throughEventSequence: "15",
            castOffers: [],
            movements: {
              fromEventSequence: BASE_SNAPSHOT.throughEventSequence,
              toEventSequence: "15",
              continuityMode: "forward",
              events: [
                {
                  eventSequence: "15",
                  batchId: "batch-cast-15",
                  category: "stack",
                  reason: "cast-commit",
                  breaksContinuity: false,
                  sources: [
                    {
                      handle: CAST_SOURCE_HANDLE,
                      zone: "hand",
                      ownerSeatId: BASE_SNAPSHOT.viewerSeatId,
                      controllerSeatId: BASE_SNAPSHOT.viewerSeatId,
                      visibility: "known",
                    },
                  ],
                  destinations: [
                    {
                      handle: STACK_ROTATED_HANDLE,
                      stackHandle: "stack-piledriver-1",
                      zone: "stack",
                      ownerSeatId: BASE_SNAPSHOT.viewerSeatId,
                      controllerSeatId: BASE_SNAPSHOT.viewerSeatId,
                      visibility: "known",
                    },
                  ],
                },
              ],
            },
            visibleObjects: [
              ...BASE_SNAPSHOT.visibleObjects
                .filter((o) => o.handle !== CAST_SOURCE_HANDLE)
                .map((o) =>
                  paySources.includes(o.handle) ? { ...o, tapped: true } : o,
                ),
              {
                ...handCardObj,
                handle: STACK_ROTATED_HANDLE,
                zone: "zone-stack",
                controllerSeatId: BASE_SNAPSHOT.viewerSeatId,
              },
            ],
            zones: BASE_SNAPSHOT.zones.map((z) =>
              z.visibility === "hidden"
                ? z
                : z.zoneType === "stack"
                  ? { ...z, objects: [...z.objects, STACK_ROTATED_HANDLE] }
                  : {
                      ...z,
                      objects: z.objects.filter(
                        (id) => id !== CAST_SOURCE_HANDLE,
                      ),
                    },
            ),
            players: BASE_SNAPSHOT.players.map((p) =>
              p.seatId !== BASE_SNAPSHOT.viewerSeatId
                ? p
                : { ...p, handCount: String(Number(p.handCount) - 1) },
            ),
            stack: [
              {
                handle: "stack-piledriver-1",
                controllerSeatId: BASE_SNAPSHOT.viewerSeatId,
                sourceObject: STACK_ROTATED_HANDLE,
                label: "Goblin Piledriver",
                targets: [],
                unavailableTargets: "0",
              },
            ],
          });

          const buildResolvedSnapshot = (): PlayerSnapshot => {
            const stackSnap = buildStackSnapshot();
            return {
              ...stackSnap,
              basis: { ...stackSnap.basis, revision: "16" },
              throughEventSequence: "16",
              movements: {
                fromEventSequence: "15",
                toEventSequence: "16",
                continuityMode: "forward",
                events: [
                  {
                    eventSequence: "16",
                    batchId: "batch-resolve-16",
                    category: "zone",
                    reason: "resolve-permanent",
                    breaksContinuity: false,
                    sources: [
                      {
                        handle: STACK_ROTATED_HANDLE,
                        stackHandle: "stack-piledriver-1",
                        zone: "stack",
                        ownerSeatId: BASE_SNAPSHOT.viewerSeatId,
                        controllerSeatId: BASE_SNAPSHOT.viewerSeatId,
                        visibility: "known",
                      },
                    ],
                    destinations: [
                      {
                        handle: RESOLVED_BF_HANDLE,
                        zone: "battlefield",
                        ownerSeatId: BASE_SNAPSHOT.viewerSeatId,
                        controllerSeatId: BASE_SNAPSHOT.viewerSeatId,
                        visibility: "known",
                      },
                    ],
                  },
                ],
              },
              visibleObjects: [
                ...stackSnap.visibleObjects.filter(
                  (o) => o.handle !== STACK_ROTATED_HANDLE,
                ),
                {
                  ...handCardObj,
                  handle: RESOLVED_BF_HANDLE,
                  zone: "zone-battlefield",
                  controllerSeatId: BASE_SNAPSHOT.viewerSeatId,
                  tapped: false,
                },
              ],
              zones: stackSnap.zones.map((z) =>
                z.visibility === "hidden"
                  ? z
                  : z.zoneType === "stack"
                    ? { ...z, objects: [] }
                    : z.zoneType === "battlefield"
                      ? { ...z, objects: [...z.objects, RESOLVED_BF_HANDLE] }
                      : z,
              ),
              stack: [],
            };
          };

          await page.route(batchUrl, async (route) => {
            if (route.request().method() !== "POST") return route.fallback();
            const { requestId } = route.request().postDataJSON().commands.at(-1);
            await holdCast;
            const snapshot = buildStackSnapshot();
            currentView = snapshot;
            await route.fulfill({
              headers: CORS_HEADERS,
              json: {
                status: "success",
                data: {
                  requestId,
                  basis: snapshot.basis,
                  actorSeatId: snapshot.viewerSeatId,
                  snapshot,
                },
              },
            });
          });

          try {
            await page.mouse.move(40, 120);
            const beforeCast = await readDiagnostics(page);
            const handActor =
              beforeCast.scene!.actorsByKey[CAST_SOURCE_HANDLE] ?? null;
            assertCondition(
              handActor !== null,
              `Expected hand 3D actor for ${CAST_SOURCE_HANDLE} before drag/cast`,
            );
            const handActorInstanceId = handActor.actorInstanceId;
            const handActorMaterialId = handActor.materialInstanceId;

            const cardBtn = page
              .locator(
                `[data-anchor="card:${CAST_SOURCE_HANDLE}"] > button[data-playable="true"]`,
              )
              .first();
            const slot = await cardBtn.boundingBox();
            assertCondition(slot !== null, "Missing hand card bounding box for cast");

            await page.mouse.move(
              slot.x + slot.width / 2,
              Math.min(CI_VIEWPORT.height - 14, slot.y + slot.height - 10),
            );
            await page.mouse.down();
            await page.mouse.move(
              CI_VIEWPORT.width / 2,
              CI_VIEWPORT.height * 0.42,
              { steps: 8 },
            );

            await Promise.all([
              page.waitForRequest(
                (req) => req.method() === "POST" && req.url() === batchUrl,
                { timeout: 20_000 },
              ),
              page.mouse.up(),
            ]);

            const castEl = page
              .locator(
                `[data-physical-cast="${CAST_SOURCE_HANDLE}"], [data-cast-handle="${CAST_SOURCE_HANDLE}"]`,
              )
              .first();
            await castEl.waitFor({ state: "visible", timeout: 15_000 }).catch(() => {});
            const castBox = await castEl.boundingBox();
            const domCastSourceMounted = await page.evaluate(() => {
              return (
                document.querySelector("[data-cast-handle]") !== null ||
                document.querySelector("[data-physical-cast] img") !== null
              );
            });

            const duringCasting = await readDiagnostics(page);
            const castingActorSnap =
              duringCasting.scene!.actors.find(
                (a) =>
                  a.actorInstanceId === handActorInstanceId &&
                  a.materialInstanceId === handActorMaterialId &&
                  a.visible,
              ) ?? null;
            const handActorSurvivedDuringCasting = castingActorSnap !== null;
            const handActorDisposedOnCasting =
              !duringCasting.scene!.actors.some(
                (a) => a.actorInstanceId === handActorInstanceId,
              ) &&
              duringCasting.scene!.actorsDisposed >
                beforeCast.scene!.actorsDisposed;

            // Release cast-batch -> spell commits to stack with rotated handle.
            finishCast();
            const stackLocator = page
              .locator('[data-physical-stack="1"], [data-match-stack="1"]')
              .first();
            await stackLocator.waitFor({ state: "visible", timeout: 15_000 }).catch(() => {});
            const stackFrontBox = await page
              .locator('[data-physical-stack="1"] [data-front]')
              .first()
              .boundingBox()
              .catch(() => null);
            const domCompactSpellStackMounted = await page.evaluate(() => {
              return (
                document.querySelector("[data-match-stack]") !== null ||
                document.querySelector("[data-physical-stack] img") !== null
              );
            });

            if (castBox && stackFrontBox && !domCastSourceMounted && !domCompactSpellStackMounted) {
              assertCondition(
                castBox.y - stackFrontBox.y > 20,
                `Expected distinct Casting (${castBox.y}) vs Stack (${stackFrontBox.y}) Foreground destinations even on empty stack`,
              );
            }

            const onStack = await readDiagnostics(page);
            const stackActorSnap =
              onStack.scene!.actors.find(
                (a) =>
                  a.actorInstanceId === handActorInstanceId &&
                  a.materialInstanceId === handActorMaterialId &&
                  a.visible,
              ) ?? null;
            const handActorSurvivedOnStack = stackActorSnap !== null;

            // Resolve spell onto battlefield with rotated handle via SSE snapshot.
            currentView = buildResolvedSnapshot();
            const detail = streamPayload();
            await page.evaluate((payload: string) => {
              window.dispatchEvent(
                new CustomEvent("fixture-snapshot", { detail: payload }),
              );
            }, detail);

            await page.waitForFunction(
              (handle: string) => {
                const diag = (
                  window as unknown as {
                    __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                      getSnapshot: () => CardDiagnosticsSnapshot;
                    };
                  }
                ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
                return Boolean(diag?.scene?.actorsByKey[handle]);
              },
              RESOLVED_BF_HANDLE,
              { timeout: 15_000 },
            );

            const afterResolve = await readDiagnostics(page);
            const resolvedActor =
              afterResolve.scene!.actorsByKey[RESOLVED_BF_HANDLE] ?? null;
            const resolvedActorInstanceId =
              resolvedActor?.actorInstanceId ?? null;
            const resolvedActorMaterialId =
              resolvedActor?.materialInstanceId ?? null;

            return {
              sourceHandHandle: CAST_SOURCE_HANDLE,
              stackSourceHandle: STACK_ROTATED_HANDLE,
              resolvedBattlefieldHandle: RESOLVED_BF_HANDLE,
              handActorInstanceId,
              handActorMaterialId,
              handActorSurvivedDuringCasting,
              handActorDisposedOnCasting,
              domCastSourceMounted,
              domCompactSpellStackMounted,
              handActorSurvivedOnStack,
              resolvedActorInstanceId,
              resolvedActorMaterialId,
              originatingActorSurvivedToDestination:
                resolvedActorInstanceId === handActorInstanceId,
              actorsCreatedDelta:
                afterResolve.scene!.actorsCreated -
                beforeCast.scene!.actorsCreated,
              actorsDisposedDelta:
                afterResolve.scene!.actorsDisposed -
                beforeCast.scene!.actorsDisposed,
            };
          } finally {
            finishCast();
            await page.unroute(batchUrl);
            currentView = BASE_SNAPSHOT;
          }
        })();

        report = {
          viewport: { ...CI_VIEWPORT },
          renderer: glInfo.renderer,
          isSoftwareRenderer: glInfo.isSoftwareRenderer,
          handHoverSweep,
          battlefieldHover,
          cardInspection,
          graveyardBrowseInspect,
          libraryOpenScrub,
          dragCastStackResolve,
        };
      },
    );

    const gates = evaluateContinuityReport(report, cliOptions);
    for (const gate of gates) {
      await runtime.runCheck(`[${gate.id}] ${gate.description}`, async () => {
        assertCondition(gate.pass, gate.detail);
      });
    }

    const passedCount = runtime.checks.filter((c) => c.pass).length;
    const failedCount = runtime.checks.length - passedCount;
    console.log(`\n${passedCount} pass\n${failedCount} fail`);
    console.log(
      JSON.stringify(
        {
          suite: "card-continuity",
          mode: cliOptions.mode,
          phases: cliOptions.phases,
          passed: failedCount === 0,
          total: runtime.checks.length,
          passedCount,
          failedCount,
          report,
          gates,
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
