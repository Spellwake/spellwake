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
 *   bun run play:qualify-card-continuity -- --strict --swiftshader --soak-cycles=2
 */
import type { BrowserContext, Page } from "@playwright/test";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
import { deflateSync } from "node:zlib";
import type { PlayerObject, PlayerSnapshot } from "@spellwake/application-contracts";
import type { CardDiagnosticsSnapshot } from "@spellwake/game-scene";
import { previewSnapshot } from "../src/match/preview-table.ts";
import {
  evaluateContinuityReport,
  isSoftwareRenderer,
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
const REPLAY_MATCH_ID = makeUuid(2006);
const REPLAY_GAME_ID = makeUuid(2007);
const REPLAY_CONTEXT_ID = makeUuid(2008);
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
const IDENTICAL_GUIDE_SECOND_HANDLE = "obj-s1-goblin-guide-dup";
const TAPPED_BF_HANDLE = "obj-s1-mogg-war-marshal-2";
const TARGETED_CANCEL_HANDLE = "obj-hand-0";
const IMMEDIATE_CAST_HANDLE = "obj-hand-3";
const STACK_SECOND_INSTANT_HANDLE = "obj-hand-4";
const MID_LIFT_HAND_HANDLE = "obj-hand-2";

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

  // Add a second identical Goblin Guide on the viewer's battlefield for Scenario 14,
  // and mark Mogg War Marshal as tapped on the viewer's battlefield for Scenario 4.
  const guideTemplate = base.visibleObjects.find((o) => o.handle === BF_HOVER_HANDLE)!;
  const duplicateGuide: PlayerObject = {
    ...guideTemplate,
    handle: IDENTICAL_GUIDE_SECOND_HANDLE,
    tapped: false,
  };

  const allObjects = [...base.visibleObjects, duplicateGuide, ...extraGyCards].map((obj) => {
    const withTapped =
      obj.handle === TAPPED_BF_HANDLE ? { ...obj, tapped: true } : obj;
    if (withTapped.identity.kind !== "known") return withTapped;
    const name = withTapped.identity.characteristics.name;
    const isFoilCard =
      name === "Goblin Piledriver" ||
      name === "Goblin Guide" ||
      name === "Krenko, Mob Boss";
    const print = ensurePrinting(
      name,
      withTapped.identity.characteristics.typeLine,
      isFoilCard,
    );
    return {
      ...withTapped,
      identity: {
        ...withTapped.identity,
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
    if (zone.zoneType === "battlefield" && zone.visibility === "visible") {
      return {
        ...zone,
        objects: [...zone.objects, IDENTICAL_GUIDE_SECOND_HANDLE],
      };
    }
    return zone;
  });

  const opponentSeat = base.players.find((p) => p.seatId !== viewerSeat)!.seatId;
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
      {
        source: TARGETED_CANCEL_HANDLE,
        cost: "{R}",
        targets: [
          { kind: "object", handle: "obj-s2-krenko-mob-boss-0" },
          { kind: "seat", seatId: opponentSeat },
        ],
        paySources: ["obj-s1-mountain-0"],
        payment: { spend: [{ color: "red", amount: "1" }] },
      },
      {
        source: IMMEDIATE_CAST_HANDLE,
        cost: "{2}{R}",
        paySources: ["obj-s1-mountain-0", "obj-s1-mountain-1", "obj-s1-mountain-2"],
        payment: { spend: [{ color: "red", amount: "3" }] },
      },
      {
        source: STACK_SECOND_INSTANT_HANDLE,
        cost: "{R}",
        paySources: ["obj-s1-mountain-3"],
        payment: { spend: [{ color: "red", amount: "1" }] },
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
const VIEWER_SEAT = BASE_SNAPSHOT.viewerSeatId;
const OPPONENT_SEAT = BASE_SNAPSHOT.players.find((p) => p.seatId !== VIEWER_SEAT)!.seatId;

let reconnectRequestsObserved = 0;
const replayRequestsObserved: Array<{
  atEventSequence: string;
  fromEventSequence: string | null;
  mode: string;
}> = [];

function buildReplaySnapshot(
  seq: "1" | "2" | "3",
  fromSeq: string | null,
): PlayerSnapshot {
  const replayBasis = {
    gameId: REPLAY_GAME_ID,
    contextId: REPLAY_CONTEXT_ID,
    epoch: "1",
    revision: seq,
  };
  const guideObj = BASE_SNAPSHOT.visibleObjects.find((o) => o.handle === BF_HOVER_HANDLE)!;
  const chiefObj = BASE_SNAPSHOT.visibleObjects.find(
    (o) => o.handle === "obj-s1-goblin-chieftain-1",
  )!;
  if (seq === "1") {
    return {
      ...BASE_SNAPSHOT,
      basis: replayBasis,
      throughEventSequence: "1",
      castOffers: [],
      movements: {
        fromEventSequence: "1",
        toEventSequence: "1",
        continuityMode: "replay-seek",
        events: [],
        handleContinuity: [],
      },
    };
  }
  const removedHandles =
    seq === "2"
      ? new Set([BF_HOVER_HANDLE])
      : new Set([BF_HOVER_HANDLE, "obj-s1-goblin-chieftain-1"]);
  const gyAdditions: PlayerObject[] = [
    {
      ...guideObj,
      handle: "obj-replay-gy-guide",
      zone: "zone-graveyard-s1",
      controllerSeatId: null,
      tapped: false,
    },
    ...(seq === "3"
      ? [
          {
            ...chiefObj,
            handle: "obj-replay-gy-chief",
            zone: "zone-graveyard-s1",
            controllerSeatId: null,
            tapped: false,
          },
        ]
      : []),
  ];
  const isAdjacentForward =
    (seq === "2" && fromSeq === "1") || (seq === "3" && fromSeq === "2");
  const movedHandle = seq === "2" ? BF_HOVER_HANDLE : "obj-s1-goblin-chieftain-1";
  const destHandle = seq === "2" ? "obj-replay-gy-guide" : "obj-replay-gy-chief";
  return {
    ...BASE_SNAPSHOT,
    basis: replayBasis,
    throughEventSequence: seq,
    castOffers: [],
    visibleObjects: [
      ...BASE_SNAPSHOT.visibleObjects.filter((o) => !removedHandles.has(o.handle)),
      ...gyAdditions,
    ],
    zones: BASE_SNAPSHOT.zones.map((z) => {
      if (z.visibility !== "visible") return z;
      if (z.zoneType === "battlefield") {
        return {
          ...z,
          objects: z.objects.filter((h) => !removedHandles.has(h)),
        };
      }
      if (z.handle === "zone-graveyard-s1") {
        return {
          ...z,
          objects: [...z.objects, ...gyAdditions.map((o) => o.handle)],
        };
      }
      return z;
    }),
    movements: isAdjacentForward
      ? {
          fromEventSequence: fromSeq!,
          toEventSequence: seq,
          continuityMode: "forward",
          events: [
            {
              eventSequence: seq,
              batchId: `batch-replay-destroy-${seq}`,
              category: "zone",
              reason: "destroy",
              breaksContinuity: false,
              sources: [
                {
                  handle: movedHandle,
                  zone: "battlefield",
                  ownerSeatId: VIEWER_SEAT,
                  controllerSeatId: VIEWER_SEAT,
                  visibility: "known",
                },
              ],
              destinations: [
                {
                  handle: destHandle,
                  zone: "graveyard",
                  ownerSeatId: VIEWER_SEAT,
                  visibility: "known",
                },
              ],
            },
          ],
          handleContinuity: [],
        }
      : {
          fromEventSequence: seq,
          toEventSequence: seq,
          continuityMode: "replay-seek",
          events: [],
          handleContinuity: [],
        },
  };
}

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
  const seenWebgl2 = new WeakSet<WebGL2RenderingContext>();
  const stats = {
    webgl2Contexts: 0,
    tabletopDrawCalls: 0,
    readPixelsCount: 0,
    readPixelsMs: 0,
    dataUrlEncodeCount: 0,
    dataUrlEncodeMs: 0,
    contextLost: false,
    renderer: null as string | null,
  };
  (window as unknown as Record<string, unknown>)["__spellwakeContinuityGl"] =
    stats;

  // Instrument real canvas data-URL / blob encoding calls in the browser so the
  // zero-readback/zero-encode gate detects any unguarded production encoder.
  const origToDataURL = HTMLCanvasElement.prototype.toDataURL;
  HTMLCanvasElement.prototype.toDataURL = function (
    this: HTMLCanvasElement,
    ...args: Parameters<HTMLCanvasElement["toDataURL"]>
  ) {
    const t0 = performance.now();
    try {
      return origToDataURL.apply(this, args);
    } finally {
      stats.dataUrlEncodeCount += 1;
      stats.dataUrlEncodeMs += performance.now() - t0;
    }
  };
  const origToBlob = HTMLCanvasElement.prototype.toBlob;
  HTMLCanvasElement.prototype.toBlob = function (
    this: HTMLCanvasElement,
    callback: BlobCallback,
    type?: string,
    quality?: number,
  ) {
    const t0 = performance.now();
    stats.dataUrlEncodeCount += 1;
    return origToBlob.call(
      this,
      (blob) => {
        stats.dataUrlEncodeMs += performance.now() - t0;
        callback(blob);
      },
      type,
      quality,
    );
  };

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
    if (ctx && type === "webgl2") {
      const gl = ctx as WebGL2RenderingContext;
      if (!seenWebgl2.has(gl)) {
        seenWebgl2.add(gl);
        const isTabletop = () =>
          this.closest('[data-renderer="three-webgl2"]') !== null;
        stats.webgl2Contexts += 1;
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
        const origReadPixels = gl.readPixels;
        if (typeof origReadPixels === "function") {
          Object.defineProperty(gl, "readPixels", {
            configurable: true,
            value: (...args: unknown[]) => {
              const t0 = performance.now();
              try {
                return (origReadPixels as (...a: unknown[]) => unknown).apply(
                  gl,
                  args,
                );
              } finally {
                stats.readPixelsCount += 1;
                stats.readPixelsMs += performance.now() - t0;
              }
            },
          });
        }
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
    reconnectRequestsObserved += 1;
    return apiSuccess({
      snapshot: currentView,
      cursor: {
        ...cursorPayload,
        basis: currentView.basis,
        throughEventSequence: currentView.throughEventSequence,
        token: `qualify-card-continuity-cursor-${currentView.throughEventSequence}`,
      },
      receipts: [],
    });
  }
  if (method === "GET" && path === `/v1/matches/${REPLAY_MATCH_ID}`) {
    return apiSuccess({
      accountId: ACCOUNT,
      ownSeatId: VIEWER_SEAT,
      match: {
        id: REPLAY_MATCH_ID,
        formatId: STANDARD.id,
        profileId: makeUuid(111),
        mode: "open",
        competitive: false,
        structure: "bo1",
        state: "completed",
        revision: "3",
        startedAt: "2026-01-01T00:00:00Z",
        currentGameId: null,
        reservedGameId: null,
        availability: "available",
        availabilityRevision: "1",
      },
      result: {
        id: makeUuid(2009),
        outcome: "win",
        committedAt: "2026-01-01T00:05:00Z",
        rankingFormatId: null,
        rankSequence: null,
        winnerSeatIds: [VIEWER_SEAT],
        terminalKind: "game_outcome",
      },
    });
  }
  if (method === "GET" && path === `/v1/matches/${REPLAY_MATCH_ID}/games`) {
    return apiSuccess({
      accountId: ACCOUNT,
      matchId: REPLAY_MATCH_ID,
      items: [
        {
          id: REPLAY_GAME_ID,
          contextId: REPLAY_CONTEXT_ID,
          gameIndex: "0",
          state: "completed",
          acceptedRevision: "3",
          result: {
            id: makeUuid(2010),
            outcome: "win",
            winnerSeatIds: [VIEWER_SEAT],
            endReason: "life",
          },
        },
      ],
      nextCursor: null,
    });
  }
  if (method === "GET" && path === `/v1/matches/${REPLAY_MATCH_ID}/seats`) {
    return apiSuccess({
      accountId: ACCOUNT,
      matchId: REPLAY_MATCH_ID,
      items: [
        {
          id: VIEWER_SEAT,
          seatIndex: "0",
          controllerKind: "human",
          person: { accountId: ACCOUNT, username: "Planeswalker" },
          clock: null,
        },
        {
          id: OPPONENT_SEAT,
          seatIndex: "1",
          controllerKind: "human",
          person: { accountId: makeUuid(299), username: "Opponent" },
          clock: null,
        },
      ],
      nextCursor: null,
    });
  }
  if (method === "POST" && path === `/v1/games/${REPLAY_GAME_ID}/history`) {
    const query = (body ?? {}) as Record<string, unknown>;
    const basis3 = {
      gameId: REPLAY_GAME_ID,
      contextId: REPLAY_CONTEXT_ID,
      epoch: "1",
      revision: "3",
    };
    return apiSuccess({
      query,
      viewerSeatId: VIEWER_SEAT,
      hasMore: false,
      scannedThrough: {
        basis: basis3,
        viewerSeatId: VIEWER_SEAT,
        throughEventSequence: "3",
        token: "replay-scan-3",
      },
      events: [
        {
          basis: { ...basis3, revision: "1" },
          viewerSeatId: VIEWER_SEAT,
          eventSequence: "1",
          changes: [
            {
              kind: "turn",
              turn: {
                number: "1",
                activeSeatIds: [VIEWER_SEAT],
                prioritySeatIds: [VIEWER_SEAT],
                phase: "precombat-main",
                step: "precombat-main",
              },
            },
          ],
        },
        {
          basis: { ...basis3, revision: "2" },
          viewerSeatId: VIEWER_SEAT,
          eventSequence: "2",
          changes: [{ kind: "life", seatId: OPPONENT_SEAT, before: "17", after: "16" }],
        },
        {
          basis: basis3,
          viewerSeatId: VIEWER_SEAT,
          eventSequence: "3",
          changes: [{ kind: "life", seatId: OPPONENT_SEAT, before: "16", after: "15" }],
        },
      ],
    });
  }
  if (method === "POST" && path === `/v1/games/${REPLAY_GAME_ID}/replay`) {
    const req = (body ?? {}) as {
      atEventSequence?: string;
      fromEventSequence?: string;
      mode?: string;
      history?: Record<string, unknown>;
    };
    const atSeq = (req.atEventSequence === "2" || req.atEventSequence === "3"
      ? req.atEventSequence
      : "1") as "1" | "2" | "3";
    const fromSeq =
      typeof req.fromEventSequence === "string" ? req.fromEventSequence : null;
    replayRequestsObserved.push({
      atEventSequence: atSeq,
      fromEventSequence: fromSeq,
      mode: String(req.mode ?? "completed-full-information"),
    });
    const snapshot = buildReplaySnapshot(atSeq, fromSeq);
    const basis1 = {
      gameId: REPLAY_GAME_ID,
      contextId: REPLAY_CONTEXT_ID,
      epoch: "1",
      revision: "1",
    };
    return apiSuccess({
      request: req,
      releaseId: makeUuid(4040),
      schemaRevision: "spellwake-replay-v2",
      snapshot,
      history: {
        query: req.history ?? {
          gameId: REPLAY_GAME_ID,
          contextId: REPLAY_CONTEXT_ID,
          cursor: null,
          limit: "1",
        },
        viewerSeatId: VIEWER_SEAT,
        hasMore: atSeq !== "1",
        scannedThrough: {
          basis: basis1,
          viewerSeatId: VIEWER_SEAT,
          throughEventSequence: "1",
          token: "replay-frame-scan-1",
        },
        events: [
          {
            basis: basis1,
            viewerSeatId: VIEWER_SEAT,
            eventSequence: "1",
            changes: [{ kind: "life", seatId: VIEWER_SEAT, before: "20", after: "20" }],
          },
        ],
      },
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

// Board hit boxes follow the 3D projection at subpixel precision. Wait for a
// clickable center instead of requiring identical bounds on consecutive frames.
async function clickBoardButton(page: Page, selector: string): Promise<void> {
  const pointHandle = await page.waitForFunction(
    (selector) => {
      const button = document.querySelector<HTMLButtonElement>(selector);
      if (!button || button.matches(":disabled")) return null;
      const rect = button.getBoundingClientRect();
      const x = rect.left + rect.width / 2;
      const y = rect.top + rect.height / 2;
      return button.contains(document.elementFromPoint(x, y)) ? { x, y } : null;
    },
    selector,
    { timeout: 15_000 },
  );
  const point = await pointHandle.jsonValue();
  assertCondition(point !== null, `Missing clickable center for ${selector}`);
  await page.mouse.click(point.x, point.y);
  await pointHandle.dispose();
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
  { authPort: 59961, apiPort: 59962, swiftShader: cliOptions.swiftShader },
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
              const disconnect = () => {
                cleanup();
                if (controller.desiredSize !== null) controller.close();
              };
              window.addEventListener("fixture-snapshot", push);
              window.addEventListener("fixture-disconnect", disconnect);
              const timer = window.setInterval(
                () => controller.enqueue(encoder.encode(": keepalive\n\n")),
                5000,
              );
              cleanup = () => {
                window.clearInterval(timer);
                window.removeEventListener("fixture-snapshot", push);
                window.removeEventListener("fixture-disconnect", disconnect);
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
              __spellwakeContinuityGl?: {
                renderer: string | null;
                webgl2Contexts: number;
                contextLost: boolean;
              };
            }
          ).__spellwakeContinuityGl;
          const renderer = gl?.renderer ?? null;
          return {
            renderer,
            webgl2ContextsBaseline: gl?.webgl2Contexts ?? 0,
          };
        });
        if (cliOptions.swiftShader) {
          assertCondition(
            /swiftshader/i.test(glInfo.renderer ?? ""),
            `Requested SwiftShader, got ${glInfo.renderer ?? "unknown renderer"}`,
          );
        }
        const softwareRenderer = isSoftwareRenderer(glInfo.renderer);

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

          // Record rAF intervals & in-page pointer-to-render latency across both the
          // initial 7-card pass and the rapid continuous back-and-forth sweep.
          // Each latency sample waits for BOTH `actor.raised === true` AND a real
          // subsequent tabletop WebGL2 draw call so pre-render state flips never
          // masquerade as rendered frames.
          await page.evaluate(() => {
            const getTabletopDraws = () =>
              (
                window as unknown as {
                  __spellwakeContinuityGl?: { tabletopDrawCalls: number };
                }
              ).__spellwakeContinuityGl?.tabletopDrawCalls ?? 0;
            const state = {
              active: true,
              inRapidSweep: false,
              intervals: [] as number[],
              inputLatencies: [] as number[],
              rapidSweepLatencies: [] as number[],
              pendingHoverHandle: null as string | null,
              pendingHoverAt: 0,
              pendingDrawCallsAtInput: 0,
              pendingIsRapid: false,
              last: performance.now(),
              cleanup: () => {},
            };
            const onPointerOver = (ev: PointerEvent) => {
              const btn = (ev.target as Element | null)?.closest?.(
                'button[data-zone="hand"]:enabled',
              );
              const anchor = btn?.parentElement?.getAttribute("data-anchor") ?? "";
              if (!anchor.startsWith("card:")) return;
              const handle = anchor.slice("card:".length);
              if (handle && state.pendingHoverHandle !== handle) {
                state.pendingHoverHandle = handle;
                state.pendingHoverAt = performance.now();
                state.pendingDrawCallsAtInput = getTabletopDraws();
                state.pendingIsRapid = state.inRapidSweep;
              }
            };
            window.addEventListener("pointerover", onPointerOver, true);
            state.cleanup = () => {
              window.removeEventListener("pointerover", onPointerOver, true);
            };
            (window as unknown as Record<string, unknown>)["__hoverFrameSampler"] =
              state;
            const step = () => {
              const now = performance.now();
              state.intervals.push(now - state.last);
              state.last = now;
              if (state.pendingHoverHandle) {
                const diag = (
                  window as unknown as {
                    __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                      getSnapshot: () => CardDiagnosticsSnapshot;
                    };
                  }
                ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
                const drewAfterInput =
                  getTabletopDraws() > state.pendingDrawCallsAtInput;
                if (
                  drewAfterInput &&
                  diag?.scene?.actorsByKey[state.pendingHoverHandle]?.raised ===
                    true
                ) {
                  const elapsed = now - state.pendingHoverAt;
                  if (state.pendingIsRapid) {
                    state.rapidSweepLatencies.push(elapsed);
                  } else {
                    state.inputLatencies.push(elapsed);
                  }
                  state.pendingHoverHandle = null;
                }
              }
              if (state.active) requestAnimationFrame(step);
            };
            requestAnimationFrame(step);
          });

          for (const slot of sweepTargets) {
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
            // Wait two animation frames so the raised card draw commits and is sampled.
            await page.evaluate(
              () =>
                new Promise<void>((r) =>
                  requestAnimationFrame(() => requestAnimationFrame(() => r())),
                ),
            );
          }

          // Mark start of rapid continuous back-and-forth sweep across the 7-card fan.
          await page.evaluate(() => {
            const st = (
              window as unknown as {
                __hoverFrameSampler?: { inRapidSweep: boolean };
              }
            ).__hoverFrameSampler;
            if (st) st.inRapidSweep = true;
          });
          for (const slot of [...sweepTargets.slice().reverse(), ...sweepTargets]) {
            await page.mouse.move(slot.x, slot.y, { steps: 2 });
            await page.evaluate(
              () =>
                new Promise<void>((r) =>
                  requestAnimationFrame(() => requestAnimationFrame(() => r())),
                ),
            );
          }

          await page.mouse.move(40, 120);
          await page.evaluate(
            () =>
              new Promise<void>((r) =>
                requestAnimationFrame(() => requestAnimationFrame(() => r())),
              ),
          );

          const sampled = await page.evaluate(() => {
            const state = (
              window as unknown as {
                __hoverFrameSampler?: {
                  active: boolean;
                  intervals: number[];
                  inputLatencies: number[];
                  rapidSweepLatencies: number[];
                  cleanup: () => void;
                };
              }
            ).__hoverFrameSampler;
            if (!state) {
              return {
                intervals: [] as number[],
                inputLatencies: [] as number[],
                rapidSweepLatencies: [] as number[],
              };
            }
            state.active = false;
            state.cleanup();
            return {
              intervals: state.intervals,
              inputLatencies: state.inputLatencies,
              rapidSweepLatencies: state.rapidSweepLatencies,
            };
          });
          frameIntervals.push(...sampled.intervals);
          inputToRenderSamples.push(...sampled.inputLatencies);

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
            rapidSweepInputToRenderLatencyMs: summarizeDistributionMs(
              sampled.rapidSweepLatencies,
            ),
          };
        })();

        // This card has one cast offer. Primary click and Enter cast it, while
        // the pointer and keyboard context-menu gestures open inspection.
        const handInspectTarget = page
          .locator(`[data-anchor="card:${CAST_SOURCE_HANDLE}"] > button`)
          .first();
        const inspectHandCard = () =>
          handInspectTarget.click({ button: "right", timeout: 15_000 });

        // ── Scenario 2: Mid-lift interruption (hand hover + foreground inspect) ──
        const midLiftInterruption = await (async () => {
          const waitFrames = (count = 2) =>
            page.evaluate(
              (n: number) =>
                new Promise<void>((resolve) => {
                  let left = n;
                  const tick = () => {
                    left -= 1;
                    if (left <= 0) resolve();
                    else requestAnimationFrame(tick);
                  };
                  requestAnimationFrame(tick);
                }),
              count,
            );
          const speedOf = (
            vel?: { x: number; y: number; z: number } | undefined,
          ): number =>
            vel ? Number(Math.hypot(vel.x, vel.y, vel.z).toFixed(4)) : 0;

          // 2A. Hand hover mid-lift reversal
          await page.mouse.move(40, 120);
          await waitFrames(6);
          const handBeforeDiag = await readDiagnostics(page);
          const handBefore =
            handBeforeDiag.scene!.actorsByKey[MID_LIFT_HAND_HANDLE] ?? null;
          assertCondition(
            handBefore !== null,
            `Expected hand actor for ${MID_LIFT_HAND_HANDLE}`,
          );
          const restingY = handBefore.position.y;
          const handBtn = page
            .locator(`[data-anchor="card:${MID_LIFT_HAND_HANDLE}"] > button`)
            .first();
          const handBox = await handBtn.boundingBox();
          assertCondition(
            handBox !== null,
            `Missing bounding box for ${MID_LIFT_HAND_HANDLE}`,
          );

          await page.mouse.move(
            handBox.x + handBox.width / 2,
            Math.min(CI_VIEWPORT.height - 10, handBox.y + handBox.height - 10),
          );
          // Capture live mid-air pose & non-zero spring velocity before settle.
          const handMidHandle = await page.waitForFunction(
            ({ handle, restY }: { handle: string; restY: number }) => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              const a = diag?.scene?.actorsByKey[handle];
              if (!a || !a.raised) return null;
              const spd = a.velocity
                ? Math.hypot(a.velocity.x, a.velocity.y, a.velocity.z)
                : 0;
              if (a.position.y > restY + 0.004 && spd > 0.005) {
                return {
                  actorInstanceId: a.actorInstanceId,
                  y: a.position.y,
                  speed: Number(spd.toFixed(4)),
                };
              }
              return null;
            },
            { handle: MID_LIFT_HAND_HANDLE, restY: restingY },
            { timeout: 10_000, polling: "raf" },
          );
          const handMid = (await handMidHandle.jsonValue()) as {
            actorInstanceId: number;
            y: number;
            speed: number;
          };

          // Interrupt immediately mid-lift!
          await page.mouse.move(40, 120);
          await waitFrames(1);
          const firstReverseDiag = await readDiagnostics(page);
          const handFirstRev =
            firstReverseDiag.scene!.actorsByKey[MID_LIFT_HAND_HANDLE] ?? null;
          const firstReverseY = handFirstRev?.position.y ?? restingY;
          const handFirstReverseSpeed = speedOf(handFirstRev?.velocity);

          // Wait for smooth return to resting Y.
          await page.waitForFunction(
            ({ handle, restY }: { handle: string; restY: number }) => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              const a = diag?.scene?.actorsByKey[handle];
              return Boolean(
                a && !a.raised && Math.abs(a.position.y - restY) < 0.02,
              );
            },
            { handle: MID_LIFT_HAND_HANDLE, restY: restingY },
            { timeout: 10_000 },
          );
          const handAfterDiag = await readDiagnostics(page);
          const handAfter =
            handAfterDiag.scene!.actorsByKey[MID_LIFT_HAND_HANDLE] ?? null;
          const settledY = handAfter?.position.y ?? restingY;
          const handReversedSmoothly =
            handMid.y > restingY + 0.004 &&
            handMid.speed > 0 &&
            firstReverseY > restingY + 0.002 &&
            handFirstReverseSpeed > 0 &&
            Math.abs(settledY - restingY) < 0.02;

          // 2B. Foreground inspection mid-lift reversal
          await page.mouse.move(40, 120);
          await waitFrames(4);
          const inspectBeforeDiag = await readDiagnostics(page);
          const inspectBefore =
            inspectBeforeDiag.scene!.actorsByKey[CAST_SOURCE_HANDLE] ?? null;
          assertCondition(
            inspectBefore !== null,
            `Expected hand actor for ${CAST_SOURCE_HANDLE}`,
          );
          await inspectHandCard();
          const inspectMidHandle = await page.waitForFunction(
            (handle: string) => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              const a = diag?.scene?.actorsByKey[handle];
              if (!a || !a.inspected || a.currentSpace !== "foreground") {
                return null;
              }
              const spd = a.velocity
                ? Math.hypot(a.velocity.x, a.velocity.y, a.velocity.z)
                : 0;
              if (spd > 0.01) {
                return {
                  actorInstanceId: a.actorInstanceId,
                  scale: a.scale,
                  visible: a.visible,
                  speed: Number(spd.toFixed(4)),
                };
              }
              return null;
            },
            CAST_SOURCE_HANDLE,
            { timeout: 10_000, polling: "raf" },
          );
          const inspectMid = (await inspectMidHandle.jsonValue()) as {
            actorInstanceId: number;
            scale: number;
            visible: boolean;
            speed: number;
          };

          // Interrupt inspection mid-lift via Escape!
          await page.keyboard.press("Escape");
          await waitFrames(1);
          const inspectRevDiag = await readDiagnostics(page);
          const inspectRev =
            inspectRevDiag.scene!.actorsByKey[CAST_SOURCE_HANDLE] ?? null;
          const firstReverseScale = inspectRev?.scale ?? 0;
          const inspectFirstReverseSpeed = speedOf(inspectRev?.velocity);
          const inspectReturningOnFirstReverse = Boolean(
            inspectRev?.inspectReturning,
          );

          await page.waitForFunction(
            (handle: string) => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              const a = diag?.scene?.actorsByKey[handle];
              return Boolean(
                a &&
                  a.visible &&
                  !a.inspected &&
                  !a.inspectReturning &&
                  a.currentSpace === "camera",
              );
            },
            CAST_SOURCE_HANDLE,
            { timeout: 10_000 },
          );
          const inspectAfterDiag = await readDiagnostics(page);
          const inspectAfter =
            inspectAfterDiag.scene!.actorsByKey[CAST_SOURCE_HANDLE] ?? null;
          const inspectVisibleThroughout = Boolean(
            inspectMid.visible &&
              (inspectRev?.visible ?? false) &&
              (inspectAfter?.visible ?? false),
          );
          const inspectReversedSmoothly =
            inspectMid.speed > 0 &&
            inspectReturningOnFirstReverse &&
            inspectFirstReverseSpeed > 0 &&
            firstReverseScale > (inspectAfter?.scale ?? 0) + 0.01;

          return {
            handHover: {
              targetHandle: MID_LIFT_HAND_HANDLE,
              actorInstanceIdBefore: handBefore.actorInstanceId,
              actorInstanceIdDuring: handMid.actorInstanceId,
              actorInstanceIdAfter: handAfter?.actorInstanceId ?? null,
              materialInstanceIdBefore: handBefore.materialInstanceId,
              materialInstanceIdAfter: handAfter?.materialInstanceId ?? null,
              restingY,
              midAirY: handMid.y,
              firstReverseY,
              firstReverseSpeed: handFirstReverseSpeed,
              settledY,
              midAirSpeed: handMid.speed,
              reversedFromLivePoseWithoutSnap: handReversedSmoothly,
              fullSceneRebuildsDelta:
                handAfterDiag.scene!.fullSceneRebuilds -
                handBeforeDiag.scene!.fullSceneRebuilds,
              actorsCreatedDelta:
                handAfterDiag.scene!.actorsCreated -
                handBeforeDiag.scene!.actorsCreated,
              actorsDisposedDelta:
                handAfterDiag.scene!.actorsDisposed -
                handBeforeDiag.scene!.actorsDisposed,
            },
            foregroundInspect: {
              targetHandle: CAST_SOURCE_HANDLE,
              actorInstanceIdBefore: inspectBefore.actorInstanceId,
              actorInstanceIdDuring: inspectMid.actorInstanceId,
              actorInstanceIdAfter: inspectAfter?.actorInstanceId ?? null,
              materialInstanceIdBefore: inspectBefore.materialInstanceId,
              materialInstanceIdAfter: inspectAfter?.materialInstanceId ?? null,
              midAirScale: inspectMid.scale,
              firstReverseScale,
              firstReverseSpeed: inspectFirstReverseSpeed,
              inspectReturningOnFirstReverse,
              settledScale: inspectAfter?.scale ?? 0,
              midAirSpeed: inspectMid.speed,
              visibleThroughout: inspectVisibleThroughout,
              reversedFromLivePoseWithoutSnap: inspectReversedSmoothly,
              actorsCreatedDelta:
                inspectAfterDiag.scene!.actorsCreated -
                inspectBeforeDiag.scene!.actorsCreated,
              actorsDisposedDelta:
                inspectAfterDiag.scene!.actorsDisposed -
                inspectBeforeDiag.scene!.actorsDisposed,
            },
          };
        })();

        // ── Scenario 2B: Battlefield hover ──────────────────────────────────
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
          await inspectHandCard();
          await inspectLocator.waitFor({ state: "visible", timeout: 15_000 });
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

          // 3A-2: Inspect a foil battlefield permanent
          await page.mouse.move(40, 120);
          const beforeBfFoil = await readDiagnostics(page);
          const actorBeforeBfFoil =
            beforeBfFoil.scene!.actorsByKey[BF_HOVER_HANDLE] ?? null;
          assertCondition(
            actorBeforeBfFoil !== null,
            `Expected foil battlefield actor for ${BF_HOVER_HANDLE}`,
          );
          await clickBoardButton(page, `[data-anchor="card:${BF_HOVER_HANDLE}"] > button`);
          await inspectLocator.waitFor({ state: "visible", timeout: 15_000 }).catch(() => {});
          await page.waitForFunction(
            (handle: string) => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              const a = diag?.scene?.actorsByKey[handle];
              return Boolean(a && a.inspected && a.currentSpace === "foreground");
            },
            BF_HOVER_HANDLE,
            { timeout: 10_000 },
          );
          const duringBfFoil = await readDiagnostics(page);
          const actorDuringBfFoil =
            duringBfFoil.scene!.actorsByKey[BF_HOVER_HANDLE] ?? null;
          const bfFoilZoomMounted = await page.evaluate(
            () => document.querySelector("[data-zoom-card]") !== null,
          );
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
              const a = diag?.scene?.actorsByKey[handle];
              return Boolean(a && a.visible && !a.inspected && a.currentSpace === "world");
            },
            BF_HOVER_HANDLE,
            { timeout: 10_000 },
          );
          const afterBfFoil = await readDiagnostics(page);
          const actorAfterBfFoil =
            afterBfFoil.scene!.actorsByKey[BF_HOVER_HANDLE] ?? null;

          const foilBattlefieldInspect = {
            targetHandle: BF_HOVER_HANDLE,
            actorInstanceIdBefore: actorBeforeBfFoil.actorInstanceId,
            actorInstanceIdDuring: actorDuringBfFoil?.actorInstanceId ?? null,
            actorInstanceIdAfterClose: actorAfterBfFoil?.actorInstanceId ?? null,
            actorMaterialIdBefore: actorBeforeBfFoil.materialInstanceId,
            actorMaterialIdDuring: actorDuringBfFoil?.materialInstanceId ?? null,
            actorMaterialIdAfterClose: actorAfterBfFoil?.materialInstanceId ?? null,
            faceSourceKeyBefore: actorBeforeBfFoil.faceSourceKey,
            faceSourceKeyDuring: actorDuringBfFoil?.faceSourceKey ?? "",
            hasFoilLeaseBefore: actorBeforeBfFoil.hasFoilLease,
            hasFoilLeaseDuring: actorDuringBfFoil?.hasFoilLease ?? false,
            hasFoilLeaseAfterClose: actorAfterBfFoil?.hasFoilLease ?? false,
            actorVisibleDuringInspect: actorDuringBfFoil?.visible ?? false,
            enteredForegroundSpace: actorDuringBfFoil?.currentSpace === "foreground",
            zoomCardMounted: bfFoilZoomMounted,
            foilStageCreatedDelta:
              duringBfFoil.foilStages.foilStageCreated -
              beforeBfFoil.foilStages.foilStageCreated,
            actorsCreatedDelta:
              afterBfFoil.scene!.actorsCreated - beforeBfFoil.scene!.actorsCreated,
            actorsDisposedDelta:
              afterBfFoil.scene!.actorsDisposed - beforeBfFoil.scene!.actorsDisposed,
          };

          // 3A-3: Inspect a tapped battlefield permanent
          await page.mouse.move(40, 120);
          const beforeTapped = await readDiagnostics(page);
          const actorBeforeTapped =
            beforeTapped.scene!.actorsByKey[TAPPED_BF_HANDLE] ?? null;
          assertCondition(
            actorBeforeTapped !== null,
            `Expected tapped battlefield actor for ${TAPPED_BF_HANDLE}`,
          );
          await clickBoardButton(page, `[data-anchor="card:${TAPPED_BF_HANDLE}"] > button`);
          await inspectLocator.waitFor({ state: "visible", timeout: 15_000 }).catch(() => {});
          // Wait until foreground inspection rotates the tapped card cleanly upright.
          await page.waitForFunction(
            (handle: string) => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              const a = diag?.scene?.actorsByKey[handle];
              return Boolean(
                a &&
                  a.inspected &&
                  a.currentSpace === "foreground" &&
                  Math.abs(a.rotation?.z ?? 99) < 0.35,
              );
            },
            TAPPED_BF_HANDLE,
            { timeout: 10_000 },
          );
          const duringTapped = await readDiagnostics(page);
          const actorDuringTapped =
            duringTapped.scene!.actorsByKey[TAPPED_BF_HANDLE] ?? null;
          const tappedZoomMounted = await page.evaluate(
            () => document.querySelector("[data-zoom-card]") !== null,
          );

          await page.keyboard.press("Escape");
          await inspectLocator.waitFor({ state: "hidden", timeout: 10_000 }).catch(() => {});
          // Wait until the actor returns to battlefield world space and restores tapped orientation.
          await page.waitForFunction(
            (handle: string) => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              const a = diag?.scene?.actorsByKey[handle];
              return Boolean(
                a &&
                  a.visible &&
                  !a.inspected &&
                  !a.inspectReturning &&
                  a.currentSpace === "world" &&
                  Math.abs(a.rotation?.z ?? 0) > 1.0,
              );
            },
            TAPPED_BF_HANDLE,
            { timeout: 10_000 },
          );
          const afterTapped = await readDiagnostics(page);
          const actorAfterTapped =
            afterTapped.scene!.actorsByKey[TAPPED_BF_HANDLE] ?? null;

          const tappedPermanentInspect = {
            targetHandle: TAPPED_BF_HANDLE,
            actorInstanceIdBefore: actorBeforeTapped.actorInstanceId,
            actorInstanceIdDuring: actorDuringTapped?.actorInstanceId ?? null,
            actorInstanceIdAfterClose: actorAfterTapped?.actorInstanceId ?? null,
            actorMaterialIdBefore: actorBeforeTapped.materialInstanceId,
            actorMaterialIdDuring: actorDuringTapped?.materialInstanceId ?? null,
            actorMaterialIdAfterClose: actorAfterTapped?.materialInstanceId ?? null,
            restingRotateDegBefore: actorBeforeTapped.rotateDeg ?? null,
            restingAbsRotationZBefore: Number(
              Math.abs(actorBeforeTapped.rotation?.z ?? 0).toFixed(4),
            ),
            inspectAbsRotationZDuring: Number(
              Math.abs(actorDuringTapped?.rotation?.z ?? 0).toFixed(4),
            ),
            restoredAbsRotationZAfterClose: Number(
              Math.abs(actorAfterTapped?.rotation?.z ?? 0).toFixed(4),
            ),
            enteredForegroundSpace: actorDuringTapped?.currentSpace === "foreground",
            returnedToWorldSpace: actorAfterTapped?.currentSpace === "world",
            actorVisibleDuringInspect: actorDuringTapped?.visible ?? false,
            zoomCardMounted: tappedZoomMounted,
            foilStageCreatedDelta:
              duringTapped.foilStages.foilStageCreated -
              beforeTapped.foilStages.foilStageCreated,
            actorsCreatedDelta:
              afterTapped.scene!.actorsCreated - beforeTapped.scene!.actorsCreated,
            actorsDisposedDelta:
              afterTapped.scene!.actorsDisposed - beforeTapped.scene!.actorsDisposed,
          };

          // 3B. Keyboard inspection via the focused card's context menu
          const beforeKey = await readDiagnostics(page);
          const actorBeforeKey =
            beforeKey.scene!.actorsByKey[CAST_SOURCE_HANDLE] ?? null;
          await handInspectTarget.focus();
          const keyStart = performance.now();
          await page.keyboard.press("Shift+F10");
          await inspectLocator.waitFor({ state: "visible", timeout: 15_000 });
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
            await inspectHandCard();
            await inspectLocator.waitFor({ state: "visible", timeout: 10_000 });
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

          return {
            clickInspect,
            foilBattlefieldInspect,
            tappedPermanentInspect,
            keyboardInspect,
            soak50Cycles,
          };
        })();

        // ── Scenario 4: Graveyard open -> inspect -> dismiss ────────────────
        // Scene physics advances at most 50 ms per frame. Software WebGL can
        // take much longer to draw each frame, especially during pile travel.
        // Keep the measured frame budgets independent of these wait deadlines.
        const settleTimeout = (hardwareMs: number) =>
          softwareRenderer ? 45_000 : hardwareMs;
        const graveyardButton = `button[data-board-card="${VIEWER_SEAT}"][data-pile="graveyard"]`;
        const graveyardBrowseInspect = await (async () => {
          await page.locator(graveyardButton).first().waitFor({ state: "visible", timeout: 15_000 });

          const pileDialogSelector =
            'dialog:has([role="listbox"][aria-orientation="horizontal"])';
          const physicalGySelector = '[data-physical-pile="graveyard"]';
          // Install an in-page rAF observer BEFORE clicking the board graveyard pile
          // so we capture the very first frame the physical fan actor spawns, compare
          // its initial 3D position directly against the board pile's foreground-space
          // origin pose (`activePileOriginPose`), and track the exact same actorInstanceId
          // as it travels to its settled foreground fan destination.
          await page.evaluate(() => {
            const state = {
              active: true,
              origin3d: null as { x: number; y: number; z: number } | null,
              first: null as {
                key: string;
                actorInstanceId: number;
                pos3d: { x: number; y: number; z: number };
              } | null,
              last: null as {
                key: string;
                actorInstanceId: number;
                pos3d: { x: number; y: number; z: number };
              } | null,
              identityChanged: false,
              framesSinceFirst: 0,
              settledConsecutiveFrames: 0,
            };
            (window as unknown as Record<string, unknown>)["__gyEmergeTracker"] =
              state;
            const step = () => {
              const cardEl = document.querySelector<HTMLElement>('[data-pile-index="0"]');
              const cardKey = cardEl?.dataset.pileCardKey ?? null;
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              const actor = cardKey ? diag?.scene?.actorsByKey[cardKey] : undefined;
              const origin = diag?.scene?.activePileOriginPose ?? null;
              if (cardKey && actor && actor.zone === "pile" && origin) {
                const sample = {
                  key: cardKey,
                  actorInstanceId: actor.actorInstanceId,
                  pos3d: { ...actor.position },
                };
                if (!state.first) {
                  state.origin3d = { ...origin };
                  state.first = sample;
                } else {
                  state.framesSinceFirst += 1;
                  if (
                    sample.key !== state.first.key ||
                    sample.actorInstanceId !== state.first.actorInstanceId
                  ) {
                    state.identityChanged = true;
                  }
                  const prev = state.last?.pos3d ?? state.first.pos3d;
                  const stepDelta = Math.hypot(
                    sample.pos3d.x - prev.x,
                    sample.pos3d.y - prev.y,
                    sample.pos3d.z - prev.z,
                  );
                  const speed = Math.hypot(
                    actor.velocity?.x ?? 0,
                    actor.velocity?.y ?? 0,
                    actor.velocity?.z ?? 0,
                  );
                  if (
                    state.framesSinceFirst >= 6 &&
                    stepDelta < 0.002 &&
                    speed < 0.015
                  ) {
                    state.settledConsecutiveFrames += 1;
                  } else {
                    state.settledConsecutiveFrames = 0;
                  }
                }
                state.last = sample;
              }
              if (state.active) requestAnimationFrame(step);
            };
            requestAnimationFrame(step);
          });

          const openStart = performance.now();
          await clickBoardButton(page, graveyardButton);
          const pileCard = page.locator('[data-pile-index="0"]').first();
          await pileCard.waitFor({ state: "visible", timeout: 15_000 });
          const openToFanLatencyMs = Number(
            (performance.now() - openStart).toFixed(2),
          );
          await page.waitForFunction(
            () => {
              const st = (
                window as unknown as {
                  __gyEmergeTracker?: { settledConsecutiveFrames: number };
                }
              ).__gyEmergeTracker;
              return Boolean(st && st.settledConsecutiveFrames >= 3);
            },
            undefined,
            { timeout: settleTimeout(10_000) },
          );
          const emergeResult = await page.evaluate(() => {
            const st = (
              window as unknown as {
                __gyEmergeTracker?: {
                  active: boolean;
                  origin3d: { x: number; y: number; z: number } | null;
                  first: {
                    key: string;
                    actorInstanceId: number;
                    pos3d: { x: number; y: number; z: number };
                  } | null;
                  last: {
                    key: string;
                    actorInstanceId: number;
                    pos3d: { x: number; y: number; z: number };
                  } | null;
                  identityChanged: boolean;
                  settledConsecutiveFrames: number;
                };
              }
            ).__gyEmergeTracker;
            if (!st) return null;
            st.active = false;
            return {
              origin3d: st.origin3d,
              first: st.first,
              last: st.last,
              identityChanged: st.identityChanged,
              settled: st.settledConsecutiveFrames >= 3,
            };
          });
          const emergedFromBoardPile = Boolean(
            emergeResult?.origin3d &&
              emergeResult.first &&
              emergeResult.last &&
              emergeResult.settled &&
              !emergeResult.identityChanged &&
              emergeResult.first.actorInstanceId ===
                emergeResult.last.actorInstanceId &&
              (() => {
                const origin = emergeResult.origin3d;
                const first = emergeResult.first.pos3d;
                const last = emergeResult.last.pos3d;
                const originToFirst = Math.hypot(
                  first.x - origin.x,
                  first.y - origin.y,
                  first.z - origin.z,
                );
                const originToLast = Math.hypot(
                  last.x - origin.x,
                  last.y - origin.y,
                  last.z - origin.z,
                );
                const travel3d = Math.hypot(
                  last.x - first.x,
                  last.y - first.y,
                  last.z - first.z,
                );
                // First observed pose must start in the near half next to the
                // actual board graveyard origin in shared foreground 3D space,
                // then travel substantially outward toward the settled fan slot.
                return (
                  originToLast > 0.25 &&
                  originToFirst <= originToLast * 0.55 &&
                  travel3d >= originToLast * 0.35
                );
              })(),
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
          await inspectLocator.waitFor({ state: "visible", timeout: 15_000 });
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
          let inspectedActorPreserved = false;
          const graveyardActorCount = beforeInspectDiag.scene?.actors.filter(
            (a) => a.zone === "pile",
          ).length ?? 0;
          if (openState.physicalPileMounted && pileActorBefore && openState.cardKey) {
            const duringInspectDiag = await readDiagnostics(page);
            const pileActorDuring =
              duringInspectDiag.scene?.actorsByKey[openState.cardKey] ?? null;
            inspectedActorPreserved = Boolean(
              pileActorDuring !== null &&
                pileActorDuring.visible &&
                pileActorDuring.actorInstanceId === pileActorBefore.actorInstanceId,
            );
            assertCondition(
              inspectedActorPreserved,
              `Graveyard inspected card must preserve the exact live 3D pile actor (${pileActorBefore.actorInstanceId} -> ${pileActorDuring?.actorInstanceId ?? "missing"})`,
            );
          }

          const pileDialogClosedDuringInspect = openState.foldedStackDialogMounted
            ? !duringInspectDom.pileDialogOpen
            : !duringInspectDom.physicalPileVisible;

          const dismissStart = performance.now();
          await page.keyboard.press("Escape");
          await inspectLocator.waitFor({ state: "hidden", timeout: 10_000 });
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
            .waitFor({ state: "hidden", timeout: 10_000 });

          return {
            foldedStackDialogMounted: openState.foldedStackDialogMounted,
            pileDialogClosedDuringInspect,
            pileDialogReopenedAfterInspect,
            inspectOverlayMounted: duringInspectDom.inspectOverlayMounted,
            openToFanLatencyMs,
            fanToInspectLatencyMs,
            inspectDismissToFanLatencyMs,
            graveyardActorCount,
            inspectedActorPreserved,
            emergedFromBoardPile,
          };
        })();

        // ── Scenario 5: Library open & scrub ────────────────────────────────
        const libraryOpenScrub = await (async () => {
          const libButton = "button[data-home-library]";
          await page.locator(libButton).first().waitFor({ state: "visible", timeout: 15_000 });

          const before = await readDiagnostics(page);
          const glReadbackBefore = await page.evaluate(() => {
            const gl = (
              window as unknown as {
                __spellwakeContinuityGl?: {
                  readPixelsCount: number;
                  readPixelsMs: number;
                  dataUrlEncodeCount: number;
                  dataUrlEncodeMs: number;
                };
              }
            ).__spellwakeContinuityGl;
            return {
              readPixelsCount: gl?.readPixelsCount ?? 0,
              readPixelsMs: gl?.readPixelsMs ?? 0,
              dataUrlEncodeCount: gl?.dataUrlEncodeCount ?? 0,
              dataUrlEncodeMs: gl?.dataUrlEncodeMs ?? 0,
            };
          });
          const openStart = performance.now();
          await clickBoardButton(page, libButton);

          const pileDialogSelector =
            'dialog:has([role="listbox"][aria-orientation="horizontal"])';
          const physicalLibSelector = '[data-physical-pile="library"]';
          const scrubSlider = page.locator('input[type="range"]').first();
          await scrubSlider.waitFor({ state: "visible", timeout: 15_000 });
          const clickToOpenLatencyMs = Number(
            (performance.now() - openStart).toFixed(2),
          );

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

          const sliderValueText =
            (await scrubSlider.getAttribute("aria-valuetext")) ?? "";
          const countMatch = /\bof\s+(\d+)\b/.exec(sliderValueText);
          const sliderMax = Number(await scrubSlider.getAttribute("max"));
          const libraryCardCount = countMatch
            ? Number(countMatch[1])
            : Number.isFinite(sliderMax)
              ? Math.round(sliderMax) + 1
              : 0;

          // Newly mounted actors have zero velocity until the first scene tick.
          // Let the fan start moving before testing for a settled scrub baseline.
          await page.evaluate(
            () =>
              new Promise<void>((r) =>
                requestAnimationFrame(() => requestAnimationFrame(() => r())),
              ),
          );
          await page.waitForFunction(
            () => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              const pile = (diag?.scene?.actors ?? []).filter((a) => a.zone === "pile");
              if (pile.length === 0) return false;
              return pile.every(
                (a) =>
                  Math.hypot(
                    a.velocity?.x ?? 0,
                    a.velocity?.y ?? 0,
                    a.velocity?.z ?? 0,
                  ) < 0.02,
              );
            },
            undefined,
            { timeout: settleTimeout(10_000) },
          );

          // Scrub through the library with 5 confirmed keyboard increments while
          // sampling rAF intervals and tracking surviving actor displacement.
          await scrubSlider.focus();
          const beforeScrubActors = await page.evaluate(() => {
            const diag = (
              window as unknown as {
                __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                  getSnapshot: () => CardDiagnosticsSnapshot;
                };
              }
            ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
            return (diag?.scene?.actors ?? [])
              .filter((a) => a.zone === "pile")
              .map((a) => ({
                key: a.key,
                actorInstanceId: a.actorInstanceId,
                x: a.position.x,
                y: a.position.y,
                z: a.position.z,
              }));
          });
          await page.evaluate(() => {
            const state = { active: true, intervals: [] as number[], last: performance.now() };
            (window as unknown as Record<string, unknown>)["__libScrubSampler"] = state;
            const step = () => {
              const now = performance.now();
              state.intervals.push(now - state.last);
              state.last = now;
              if (state.active) requestAnimationFrame(step);
            };
            requestAnimationFrame(step);
          });
          let scrubSteps = 0;
          const initialVal = Number(await scrubSlider.inputValue());
          let prevVal = initialVal;
          for (let s = 0; s < 5; s += 1) {
            await page.keyboard.press("ArrowRight");
            await page.waitForFunction(
              (expectedMin: number) => {
                const input = document.querySelector<HTMLInputElement>('input[type="range"]');
                return input !== null && Number(input.value) >= expectedMin;
              },
              prevVal + 1,
              { timeout: 5_000 },
            );
            const nextVal = Number(await scrubSlider.inputValue());
            if (nextVal > prevVal) {
              scrubSteps += 1;
              prevVal = nextVal;
            }
            await page.evaluate(
              () => new Promise<void>((r) => requestAnimationFrame(() => r())),
            );
          }
          await page.evaluate(
            () =>
              new Promise<void>((r) =>
                requestAnimationFrame(() => requestAnimationFrame(() => r())),
              ),
          );
          const scrubIntervals = await page.evaluate(() => {
            const state = (
              window as unknown as {
                __libScrubSampler?: { active: boolean; intervals: number[] };
              }
            ).__libScrubSampler;
            if (!state) return [];
            state.active = false;
            return state.intervals;
          });
          const afterVal = Number(await scrubSlider.inputValue());
          const scrubCompleted = scrubSteps >= 5 && afterVal >= initialVal + 5;

          const afterScrubDiag = await readDiagnostics(page);
          const glReadbackAfter = await page.evaluate(() => {
            const gl = (
              window as unknown as {
                __spellwakeContinuityGl?: {
                  readPixelsCount: number;
                  readPixelsMs: number;
                  dataUrlEncodeCount: number;
                  dataUrlEncodeMs: number;
                };
              }
            ).__spellwakeContinuityGl;
            return {
              readPixelsCount: gl?.readPixelsCount ?? 0,
              readPixelsMs: gl?.readPixelsMs ?? 0,
              dataUrlEncodeCount: gl?.dataUrlEncodeCount ?? 0,
              dataUrlEncodeMs: gl?.dataUrlEncodeMs ?? 0,
            };
          });
          const beforeByKey = new Map(
            beforeScrubActors.map((a) => [a.key, a]),
          );
          let movedMatchingActorCount = 0;
          for (const a of (afterScrubDiag.scene?.actors ?? []).filter(
            (actor) => actor.zone === "pile",
          )) {
            const prev = beforeByKey.get(a.key);
            if (!prev || prev.actorInstanceId !== a.actorInstanceId) continue;
            if (
              Math.hypot(
                a.position.x - prev.x,
                a.position.y - prev.y,
                a.position.z - prev.z,
              ) > 0.02
            ) {
              movedMatchingActorCount += 1;
            }
          }
          const scrubActorsMoved = movedMatchingActorCount > 0;
          const scrubFrameTimesMs = summarizeDistributionMs(scrubIntervals);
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
            .waitFor({ state: "hidden", timeout: 10_000 });

          return {
            foldedStackDialogMounted: libDom.foldedStackDialogMounted,
            gpuReadbackCountDelta:
              afterScrubDiag.libraryBack.gpuReadbackCount -
              before.libraryBack.gpuReadbackCount +
              (glReadbackAfter.readPixelsCount -
                glReadbackBefore.readPixelsCount),
            gpuReadbackTotalMsDelta: Number(
              (
                afterScrubDiag.libraryBack.gpuReadbackTotalMs -
                before.libraryBack.gpuReadbackTotalMs +
                (glReadbackAfter.readPixelsMs - glReadbackBefore.readPixelsMs)
              ).toFixed(3),
            ),
            dataUrlEncodeCountDelta:
              afterScrubDiag.libraryBack.dataUrlEncodeCount -
              before.libraryBack.dataUrlEncodeCount +
              (glReadbackAfter.dataUrlEncodeCount -
                glReadbackBefore.dataUrlEncodeCount),
            dataUrlEncodeTotalMsDelta: Number(
              (
                afterScrubDiag.libraryBack.dataUrlEncodeTotalMs -
                before.libraryBack.dataUrlEncodeTotalMs +
                (glReadbackAfter.dataUrlEncodeMs -
                  glReadbackBefore.dataUrlEncodeMs)
              ).toFixed(3),
            ),
            captureTotalMsDelta: Number(
              (
                afterScrubDiag.libraryBack.captureTotalMs -
                before.libraryBack.captureTotalMs +
                (glReadbackAfter.readPixelsMs -
                  glReadbackBefore.readPixelsMs) +
                (glReadbackAfter.dataUrlEncodeMs -
                  glReadbackBefore.dataUrlEncodeMs)
              ).toFixed(3),
            ),
            clickToOpenLatencyMs,
            scrubCompleted,
            scrubSteps,
            hiddenCardsConcealed,
            libraryCardCount,
            scrubFrameTimesMs,
            scrubActorsMoved,
          };
        })();

        // Helper for monotonically advancing authoritative live snapshots across Scenarios 8–17.
        let liveSeqCounter = Number(BASE_SNAPSHOT.throughEventSequence);
        const allocLiveSeq = () => String(++liveSeqCounter);
        const pushSseSnapshot = async (next: PlayerSnapshot) => {
          currentView = next;
          const detail = streamPayload();
          await page.evaluate((payload: string) => {
            window.dispatchEvent(
              new CustomEvent("fixture-snapshot", { detail: payload }),
            );
          }, detail);
        };
        // No actors are moving on the frame before an SSE update either.
        // Require the expected movement sequence before sampling the outcome.
        const waitTravelSettled = async (sequence: string) => {
          await page.waitForFunction(
            (expectedSequence) => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              return (
                diag?.scene?.lastMovementSequence === expectedSequence &&
                diag.scene.activeTransientTravelCount === 0 &&
                diag.scene.leavingActorCount === 0
              );
            },
            sequence,
            { timeout: settleTimeout(15_000) },
          );
        };
        const dragHandCard = async (handle: string) => {
          await page.mouse.move(40, 120);
          const cardBtn = page
            .locator(
              `[data-anchor="card:${handle}"] > button[data-playable="true"]`,
            )
            .first();
          const slot = await cardBtn.boundingBox();
          assertCondition(slot !== null, `Missing hand card bounding box for ${handle}`);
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
          await page.mouse.up();
        };

        // ── Scenario 11: Cancel a targeted spell ────────────────────────────
        const cancelTargetedSpell = await (async () => {
          const before = await readDiagnostics(page);
          const handActor =
            before.scene!.actorsByKey[TARGETED_CANCEL_HANDLE] ?? null;
          assertCondition(
            handActor !== null,
            `Expected hand actor for targeted spell ${TARGETED_CANCEL_HANDLE}`,
          );
          await dragHandCard(TARGETED_CANCEL_HANDLE);
          const castEl = page
            .locator(
              `[data-physical-cast="${TARGETED_CANCEL_HANDLE}"], [data-cast-handle="${TARGETED_CANCEL_HANDLE}"]`,
            )
            .first();
          await castEl.waitFor({ state: "visible", timeout: 15_000 });
          const domCastSourceMounted = await page.evaluate(
            () =>
              document.querySelector("[data-cast-handle]") !== null ||
              document.querySelector("[data-physical-cast] img") !== null,
          );
          const during = await readDiagnostics(page);
          const castingActor =
            during.scene!.actors.find(
              (a) =>
                a.actorInstanceId === handActor.actorInstanceId && a.visible,
            ) ?? null;

          // Cancel via Escape and confirm exact same actor returns smoothly to hand slot.
          await page.keyboard.press("Escape");
          await castEl.waitFor({ state: "hidden", timeout: 10_000 });
          await page.waitForFunction(
            (handle: string) => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              const a = diag?.scene?.actorsByKey[handle];
              return Boolean(
                a && a.visible && a.zone === "hand" && a.currentSpace === "camera",
              );
            },
            TARGETED_CANCEL_HANDLE,
            { timeout: 10_000 },
          );
          const after = await readDiagnostics(page);
          const restored =
            after.scene!.actorsByKey[TARGETED_CANCEL_HANDLE] ?? null;
          return {
            sourceHandHandle: TARGETED_CANCEL_HANDLE,
            handActorInstanceIdBefore: handActor.actorInstanceId,
            handActorMaterialIdBefore: handActor.materialInstanceId,
            castingActorInstanceId: castingActor?.actorInstanceId ?? null,
            castingActorMaterialId: castingActor?.materialInstanceId ?? null,
            castingEnteredForeground: castingActor?.currentSpace === "foreground",
            domCastSourceMounted,
            restoredActorInstanceId: restored?.actorInstanceId ?? null,
            restoredActorMaterialId: restored?.materialInstanceId ?? null,
            restoredToHandZone:
              restored?.zone === "hand" && restored.currentSpace === "camera",
            actorsDisposedDelta:
              after.scene!.actorsDisposed - before.scene!.actorsDisposed,
          };
        })();

        // ── Scenarios 9, 8 & 13: Immediate cast -> Cast on occupied stack -> Resolve instant ──
        const { immediateServerCast, castWhileStackOccupied, resolveInstant } =
          await (async () => {
            const batchUrl = `${runtime.apiOrigin}/v1/games/${GAME_ID}/cast-batch`;
            const matronObj = BASE_SNAPSHOT.visibleObjects.find(
              (o) => o.handle === IMMEDIATE_CAST_HANDLE,
            )!;
            const shockObj = BASE_SNAPSHOT.visibleObjects.find(
              (o) => o.handle === STACK_SECOND_INSTANT_HANDLE,
            )!;
            let activeMode: "immediate" | "second" = "immediate";

            const buildImmediateStackSnap = (): PlayerSnapshot => {
              const prevSeq = currentView.throughEventSequence;
              const seq = allocLiveSeq();
              return {
                ...currentView,
                basis: { ...currentView.basis, revision: seq },
                throughEventSequence: seq,
                castOffers: currentView.castOffers?.filter(
                  (o) => o.source !== IMMEDIATE_CAST_HANDLE,
                ),
                movements: {
                  fromEventSequence: prevSeq,
                  toEventSequence: seq,
                  continuityMode: "forward",
                  events: [
                    {
                      eventSequence: seq,
                      batchId: `batch-imm-cast-${seq}`,
                      category: "stack",
                      reason: "cast-commit",
                      breaksContinuity: false,
                      sources: [
                        {
                          handle: IMMEDIATE_CAST_HANDLE,
                          zone: "hand",
                          ownerSeatId: VIEWER_SEAT,
                          controllerSeatId: VIEWER_SEAT,
                          visibility: "known",
                        },
                      ],
                      destinations: [
                        {
                          handle: "obj-stack-matron-1",
                          stackHandle: "stack-matron-1",
                          zone: "stack",
                          ownerSeatId: VIEWER_SEAT,
                          controllerSeatId: VIEWER_SEAT,
                          visibility: "known",
                        },
                      ],
                    },
                  ],
                  handleContinuity: [],
                },
                visibleObjects: [
                  ...currentView.visibleObjects.filter(
                    (o) => o.handle !== IMMEDIATE_CAST_HANDLE,
                  ),
                  {
                    ...matronObj,
                    handle: "obj-stack-matron-1",
                    zone: "zone-stack",
                    controllerSeatId: VIEWER_SEAT,
                  },
                ],
                zones: currentView.zones.map((z) =>
                  z.visibility !== "visible"
                    ? z
                    : z.zoneType === "stack"
                      ? { ...z, objects: [...z.objects, "obj-stack-matron-1"] }
                      : {
                          ...z,
                          objects: z.objects.filter(
                            (id) => id !== IMMEDIATE_CAST_HANDLE,
                          ),
                        },
                ),
                players: currentView.players.map((p) =>
                  p.seatId !== VIEWER_SEAT
                    ? p
                    : { ...p, handCount: String(Number(p.handCount) - 1) },
                ),
                stack: [
                  {
                    handle: "stack-matron-1",
                    controllerSeatId: VIEWER_SEAT,
                    sourceObject: "obj-stack-matron-1",
                    label: "Goblin Matron",
                    targets: [],
                    unavailableTargets: "0",
                  },
                ],
              };
            };

            const buildSecondStackSnap = (): PlayerSnapshot => {
              const prevSeq = currentView.throughEventSequence;
              const seq = allocLiveSeq();
              return {
                ...currentView,
                basis: { ...currentView.basis, revision: seq },
                throughEventSequence: seq,
                castOffers: currentView.castOffers?.filter(
                  (o) => o.source !== STACK_SECOND_INSTANT_HANDLE,
                ),
                movements: {
                  fromEventSequence: prevSeq,
                  toEventSequence: seq,
                  continuityMode: "forward",
                  events: [
                    {
                      eventSequence: seq,
                      batchId: `batch-stack-2nd-${seq}`,
                      category: "stack",
                      reason: "cast-commit",
                      breaksContinuity: false,
                      sources: [
                        {
                          handle: STACK_SECOND_INSTANT_HANDLE,
                          zone: "hand",
                          ownerSeatId: VIEWER_SEAT,
                          controllerSeatId: VIEWER_SEAT,
                          visibility: "known",
                        },
                      ],
                      destinations: [
                        {
                          handle: "obj-stack-shock-1",
                          stackHandle: "stack-shock-1",
                          zone: "stack",
                          ownerSeatId: VIEWER_SEAT,
                          controllerSeatId: VIEWER_SEAT,
                          visibility: "known",
                        },
                      ],
                    },
                  ],
                  // Rotate existing stack spell handles to verify continuity across rotation!
                  handleContinuity: [
                    {
                      previousHandle: "stack-matron-1",
                      currentHandle: "stack-matron-2",
                    },
                    {
                      previousHandle: "obj-stack-matron-1",
                      currentHandle: "obj-stack-matron-2",
                    },
                  ],
                },
                visibleObjects: [
                  ...currentView.visibleObjects
                    .filter(
                      (o) =>
                        o.handle !== STACK_SECOND_INSTANT_HANDLE &&
                        o.handle !== "obj-stack-matron-1",
                    ),
                  {
                    ...matronObj,
                    handle: "obj-stack-matron-2",
                    zone: "zone-stack",
                    controllerSeatId: VIEWER_SEAT,
                  },
                  {
                    ...shockObj,
                    handle: "obj-stack-shock-1",
                    zone: "zone-stack",
                    controllerSeatId: VIEWER_SEAT,
                  },
                ],
                zones: currentView.zones.map((z) =>
                  z.visibility !== "visible"
                    ? z
                    : z.zoneType === "stack"
                      ? {
                          ...z,
                          objects: ["obj-stack-matron-2", "obj-stack-shock-1"],
                        }
                      : {
                          ...z,
                          objects: z.objects.filter(
                            (id) => id !== STACK_SECOND_INSTANT_HANDLE,
                          ),
                        },
                ),
                players: currentView.players.map((p) =>
                  p.seatId !== VIEWER_SEAT
                    ? p
                    : { ...p, handCount: String(Number(p.handCount) - 1) },
                ),
                stack: [
                  {
                    handle: "stack-matron-2",
                    controllerSeatId: VIEWER_SEAT,
                    sourceObject: "obj-stack-matron-2",
                    label: "Goblin Matron",
                    targets: [],
                    unavailableTargets: "0",
                  },
                  {
                    handle: "stack-shock-1",
                    controllerSeatId: VIEWER_SEAT,
                    sourceObject: "obj-stack-shock-1",
                    label: "Shock",
                    targets: [],
                    unavailableTargets: "0",
                  },
                ],
              };
            };

            await page.route(batchUrl, async (route) => {
              if (route.request().method() !== "POST") return route.fallback();
              const { requestId } = route.request().postDataJSON().commands.at(-1);
              // Immediate (0ms hold!) authoritative command-view response!
              const snapshot =
                activeMode === "immediate"
                  ? buildImmediateStackSnap()
                  : buildSecondStackSnap();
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
              // ── Scenario 9: Immediate server response ──
              const beforeImm = await readDiagnostics(page);
              const immHandActor =
                beforeImm.scene!.actorsByKey[IMMEDIATE_CAST_HANDLE] ?? null;
              assertCondition(
                immHandActor !== null,
                `Expected hand actor for ${IMMEDIATE_CAST_HANDLE}`,
              );
              await dragHandCard(IMMEDIATE_CAST_HANDLE);
              await page
                .locator('[data-physical-stack="1"]')
                .waitFor({ state: "visible", timeout: 15_000 });
              const afterImm = await readDiagnostics(page);
              const immStackActor =
                afterImm.scene!.actorsByKey["stack-matron-1"] ?? null;
              const matchingOnStack = afterImm.scene!.actors.filter(
                (a) => a.actorInstanceId === immHandActor.actorInstanceId,
              ).length;
              const immDom = await page.evaluate(() => ({
                domCastSourceMounted:
                  document.querySelector("[data-cast-handle]") !== null ||
                  document.querySelector("[data-physical-cast] img") !== null,
                domCompactSpellStackMounted:
                  document.querySelector("[data-match-stack]") !== null ||
                  document.querySelector("[data-physical-stack] img") !== null,
              }));
              const immediateServerCast = {
                sourceHandHandle: IMMEDIATE_CAST_HANDLE,
                stackHandle: "stack-matron-1",
                handActorInstanceId: immHandActor.actorInstanceId,
                handActorMaterialId: immHandActor.materialInstanceId,
                stackActorInstanceId: immStackActor?.actorInstanceId ?? null,
                stackActorMaterialId: immStackActor?.materialInstanceId ?? null,
                matchingActorCountOnStack: matchingOnStack,
                domCastSourceMounted: immDom.domCastSourceMounted,
                domCompactSpellStackMounted: immDom.domCompactSpellStackMounted,
                actorsDisposedDelta:
                  afterImm.scene!.actorsDisposed -
                  beforeImm.scene!.actorsDisposed,
              };

              // ── Scenario 8: Cast while another spell is already on the stack ──
              activeMode = "second";
              const beforeSecond = await readDiagnostics(page);
              const existingStackBefore =
                beforeSecond.scene!.actorsByKey["stack-matron-1"] ?? null;
              const shockHandBefore =
                beforeSecond.scene!.actorsByKey[STACK_SECOND_INSTANT_HANDLE] ??
                null;
              assertCondition(
                existingStackBefore !== null && shockHandBefore !== null,
                "Expected both existing stack actor and Shock hand actor before Scenario 8",
              );
              await dragHandCard(STACK_SECOND_INSTANT_HANDLE);
              await page
                .locator('[data-physical-stack="2"]')
                .waitFor({ state: "visible", timeout: 15_000 });
              const afterSecond = await readDiagnostics(page);
              const existingStackAfter =
                afterSecond.scene!.actorsByKey["stack-matron-2"] ?? null;
              const shockStackAfter =
                afterSecond.scene!.actorsByKey["stack-shock-1"] ?? null;
              const domStackMounted = await page.evaluate(
                () =>
                  document.querySelector("[data-match-stack]") !== null ||
                  document.querySelector("[data-physical-stack] img") !== null,
              );
              const castWhileStackOccupied = {
                existingStackBeforeHandle: "stack-matron-1",
                existingStackAfterHandle: "stack-matron-2",
                newSpellHandHandle: STACK_SECOND_INSTANT_HANDLE,
                newSpellStackHandle: "stack-shock-1",
                existingActorInstanceIdBefore:
                  existingStackBefore.actorInstanceId,
                existingActorInstanceIdAfter:
                  existingStackAfter?.actorInstanceId ?? null,
                existingMaterialIdBefore:
                  existingStackBefore.materialInstanceId,
                existingMaterialIdAfter:
                  existingStackAfter?.materialInstanceId ?? null,
                newSpellActorInstanceIdBefore: shockHandBefore.actorInstanceId,
                newSpellActorInstanceIdOnStack:
                  shockStackAfter?.actorInstanceId ?? null,
                newSpellMaterialIdBefore: shockHandBefore.materialInstanceId,
                newSpellMaterialIdOnStack:
                  shockStackAfter?.materialInstanceId ?? null,
                physicalStackCountAfter: await page
                  .locator('[data-physical-stack="2"]')
                  .count()
                  .then((n) => (n > 0 ? 2 : 0)),
                domCompactSpellStackMounted: domStackMounted,
                actorsDisposedDelta:
                  afterSecond.scene!.actorsDisposed -
                  beforeSecond.scene!.actorsDisposed,
              };

              // ── Scenario 13: Resolve an instant (Stack -> owner's Graveyard) ──
              const shockOriginActorId = shockHandBefore.actorInstanceId;
              const shockOriginMaterialId = shockHandBefore.materialInstanceId;
              const prevSeqResolveInst = currentView.throughEventSequence;
              const resolveInstSeq = allocLiveSeq();
              await pushSseSnapshot({
                ...currentView,
                basis: { ...currentView.basis, revision: resolveInstSeq },
                throughEventSequence: resolveInstSeq,
                movements: {
                  fromEventSequence: prevSeqResolveInst,
                  toEventSequence: resolveInstSeq,
                  continuityMode: "forward",
                  events: [
                    {
                      eventSequence: resolveInstSeq,
                      batchId: `batch-resolve-instant-${resolveInstSeq}`,
                      category: "zone",
                      reason: "resolve-spell",
                      breaksContinuity: false,
                      sources: [
                        {
                          handle: "obj-stack-shock-1",
                          stackHandle: "stack-shock-1",
                          zone: "stack",
                          ownerSeatId: VIEWER_SEAT,
                          controllerSeatId: VIEWER_SEAT,
                          visibility: "known",
                        },
                      ],
                      destinations: [
                        {
                          handle: "obj-gy-shock-1",
                          zone: "graveyard",
                          ownerSeatId: VIEWER_SEAT,
                          visibility: "known",
                        },
                      ],
                    },
                  ],
                  handleContinuity: [],
                },
                visibleObjects: [
                  ...currentView.visibleObjects.filter(
                    (o) => o.handle !== "obj-stack-shock-1",
                  ),
                  {
                    ...shockObj,
                    handle: "obj-gy-shock-1",
                    zone: "zone-graveyard-s1",
                    controllerSeatId: null,
                  },
                ],
                zones: currentView.zones.map((z) =>
                  z.visibility !== "visible"
                    ? z
                    : z.zoneType === "stack"
                      ? { ...z, objects: ["obj-stack-matron-2"] }
                      : z.handle === "zone-graveyard-s1"
                        ? { ...z, objects: [...z.objects, "obj-gy-shock-1"] }
                        : z,
                ),
                stack: currentView.stack.filter(
                  (s) => s.handle !== "stack-shock-1",
                ),
              });
              await page
                .locator('[data-physical-stack="1"]')
                .waitFor({ state: "visible", timeout: 15_000 });
              await waitTravelSettled(resolveInstSeq);
              const afterInstant = await readDiagnostics(page);
              const instantTravel =
                [...(afterInstant.scene!.recentTravelEvents ?? [])]
                  .reverse()
                  .find((e) => e.reason === "resolve-spell") ?? null;
              const resolveInstant = {
                sourceHandHandle: STACK_SECOND_INSTANT_HANDLE,
                stackHandle: "stack-shock-1",
                resolvedGraveyardHandle: "obj-gy-shock-1",
                originatingActorInstanceId: shockOriginActorId,
                originatingMaterialId: shockOriginMaterialId,
                travelEventRecorded: instantTravel !== null,
                travelActorInstanceId: instantTravel?.actorInstanceId ?? null,
                travelMaterialId: instantTravel?.materialInstanceId ?? null,
                travelReason: instantTravel?.reason ?? null,
                activeTransientTravelAfterSettle:
                  afterInstant.scene!.activeTransientTravelCount ?? 0,
                graveyardContainsResolvedCard: currentView.zones.some(
                  (z) =>
                    z.handle === "zone-graveyard-s1" &&
                    z.visibility === "visible" &&
                    z.objects.includes("obj-gy-shock-1"),
                ),
              };

              // Cleanly resolve remaining Goblin Matron to battlefield so stack is empty for Scenario 10/12.
              const prevSeqMatron = currentView.throughEventSequence;
              const matronResSeq = allocLiveSeq();
              await pushSseSnapshot({
                ...currentView,
                basis: { ...currentView.basis, revision: matronResSeq },
                throughEventSequence: matronResSeq,
                movements: {
                  fromEventSequence: prevSeqMatron,
                  toEventSequence: matronResSeq,
                  continuityMode: "forward",
                  events: [
                    {
                      eventSequence: matronResSeq,
                      batchId: `batch-resolve-matron-${matronResSeq}`,
                      category: "zone",
                      reason: "resolve-permanent",
                      breaksContinuity: false,
                      sources: [
                        {
                          handle: "obj-stack-matron-2",
                          stackHandle: "stack-matron-2",
                          zone: "stack",
                          ownerSeatId: VIEWER_SEAT,
                          controllerSeatId: VIEWER_SEAT,
                          visibility: "known",
                        },
                      ],
                      destinations: [
                        {
                          handle: "obj-bf-matron-1",
                          zone: "battlefield",
                          ownerSeatId: VIEWER_SEAT,
                          controllerSeatId: VIEWER_SEAT,
                          visibility: "known",
                        },
                      ],
                    },
                  ],
                  handleContinuity: [],
                },
                visibleObjects: [
                  ...currentView.visibleObjects.filter(
                    (o) => o.handle !== "obj-stack-matron-2",
                  ),
                  {
                    ...matronObj,
                    handle: "obj-bf-matron-1",
                    zone: "zone-battlefield",
                    controllerSeatId: VIEWER_SEAT,
                    tapped: false,
                  },
                ],
                zones: currentView.zones.map((z) =>
                  z.visibility !== "visible"
                    ? z
                    : z.zoneType === "stack"
                      ? { ...z, objects: [] }
                      : z.zoneType === "battlefield"
                        ? { ...z, objects: [...z.objects, "obj-bf-matron-1"] }
                        : z,
                ),
                stack: [],
              });
              await page.waitForFunction(
                () => {
                  const diag = (
                    window as unknown as {
                      __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                        getSnapshot: () => CardDiagnosticsSnapshot;
                      };
                    }
                  ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
                  return Boolean(diag?.scene?.actorsByKey["obj-bf-matron-1"]);
                },
                undefined,
                { timeout: 15_000 },
              );

              return {
                immediateServerCast,
                castWhileStackOccupied,
                resolveInstant,
              };
            } finally {
              await page.unroute(batchUrl);
            }
          })();

        // ── Scenarios 10 & 12: Delayed server cast -> stack -> resolve creature ──
        const dragCastStackResolve = await (async () => {
          const paySources = ["obj-s1-mountain-0", "obj-s1-mountain-1"];
          const batchUrl = `${runtime.apiOrigin}/v1/games/${GAME_ID}/cast-batch`;

          const handCardObj = BASE_SNAPSHOT.visibleObjects.find(
            (o) => o.handle === CAST_SOURCE_HANDLE,
          )!;
          assertCondition(
            handCardObj !== undefined,
            `Missing fixture card ${CAST_SOURCE_HANDLE}`,
          );

          const buildStackSnapshot = (): PlayerSnapshot => {
            const prevSeq = currentView.throughEventSequence;
            const seq = allocLiveSeq();
            return {
              ...currentView,
              basis: { ...currentView.basis, revision: seq },
              throughEventSequence: seq,
              castOffers: [],
              movements: {
                fromEventSequence: prevSeq,
                toEventSequence: seq,
                continuityMode: "forward",
                events: [
                  {
                    eventSequence: seq,
                    batchId: `batch-cast-${seq}`,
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
                handleContinuity: [],
              },
              visibleObjects: [
                ...currentView.visibleObjects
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
              zones: currentView.zones.map((z) =>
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
              players: currentView.players.map((p) =>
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
            };
          };

          const buildResolvedSnapshot = (): PlayerSnapshot => {
            const stackSnap = currentView;
            const prevSeq = stackSnap.throughEventSequence;
            const seq = allocLiveSeq();
            return {
              ...stackSnap,
              basis: { ...stackSnap.basis, revision: seq },
              throughEventSequence: seq,
              movements: {
                fromEventSequence: prevSeq,
                toEventSequence: seq,
                continuityMode: "forward",
                events: [
                  {
                    eventSequence: seq,
                    batchId: `batch-resolve-${seq}`,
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
                handleContinuity: [],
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

          // SwiftShader can take longer to settle the caption than gameCastBatch's
          // 20s network deadline. Buffer the fixture's POST response immediately, then
          // hold delivery to the client without keeping the request open.
          const castGate = await page.evaluateHandle((url) => {
            const original = window.fetch;
            let release!: () => void;
            const held = new Promise<void>((resolve) => {
              release = resolve;
            });
            const gate = {
              buffered: false,
              release,
              restore: () => {
                window.fetch = original;
                release();
              },
            };
            const fetchCast = async (input: RequestInfo | URL, init?: RequestInit) => {
              const response = await original(input, init);
              if (response.url !== url || init?.method !== "POST") return response;
              const body = await response.arrayBuffer();
              gate.buffered = true;
              await held;
              return new Response(body, response);
            };
            Object.assign(window, { fetch: fetchCast });
            return gate;
          }, batchUrl);
          const snapshot = buildStackSnapshot();
          await page.route(batchUrl, async (route) => {
            if (route.request().method() !== "POST") return route.fallback();
            const { requestId } = route.request().postDataJSON().commands.at(-1);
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

            await dragHandCard(CAST_SOURCE_HANDLE);
            await page.waitForFunction((gate) => gate.buffered, castGate, { timeout: 20_000 });

            const castEl = page
              .locator(
                `[data-physical-cast="${CAST_SOURCE_HANDLE}"], [data-cast-handle="${CAST_SOURCE_HANDLE}"]`,
              )
              .first();
            await castEl.waitFor({ state: "visible", timeout: 15_000 });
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

            // Prove input stays responsive while the cast response is held.
            let inputResponsiveWhileHeld = false;
            const heldHoverTarget = page
              .locator(`[data-anchor="card:${BF_HOVER_HANDLE}"] > button`)
              .first();
            const heldTargetBox = await heldHoverTarget.boundingBox().catch(() => null);
            if (heldTargetBox) {
              await page.mouse.move(
                heldTargetBox.x + heldTargetBox.width / 2,
                heldTargetBox.y + heldTargetBox.height / 2,
              );
              await page
                .waitForFunction(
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
                  BF_HOVER_HANDLE,
                  // Allow several software frames for pointer input and the raised pose.
                  { timeout: softwareRenderer ? 12_000 : 3_000 },
                )
                .then(() => {
                  inputResponsiveWhileHeld = true;
                })
                .catch(() => {
                  inputResponsiveWhileHeld = false;
                });
              await page.mouse.move(40, 120);
            }

            // The casting caption tracks the moving card from its release point.
            // Measure its destination while the server response is still held.
            const castHost = await castEl.elementHandle();
            await castHost.waitForElementState("stable", { timeout: settleTimeout(15_000) });
            const castBox = await castHost.boundingBox();

            // Release cast-batch -> spell commits to stack with rotated handle.
            currentView = snapshot;
            await castGate.evaluate(({ release }) => release());
            const stackLocator = page
              .locator('[data-physical-stack="1"], [data-match-stack="1"]')
              .first();
            await stackLocator.waitFor({ state: "visible", timeout: 15_000 });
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
              inputResponsiveWhileHeld,
              actorsCreatedDelta:
                afterResolve.scene!.actorsCreated -
                beforeCast.scene!.actorsCreated,
              actorsDisposedDelta:
                afterResolve.scene!.actorsDisposed -
                beforeCast.scene!.actorsDisposed,
            };
          } finally {
            await castGate.evaluate(({ restore }) => restore());
            await castGate.dispose();
            await page.unroute(batchUrl);
          }
        })();

        // ── Scenario 14: Destroy several identical creatures ────────────────
        const destroyIdenticalCreatures = await (async () => {
          const secondRotatedHandle = "obj-s1-goblin-guide-surv";
          const before = await readDiagnostics(page);
          const firstActor = before.scene!.actorsByKey[BF_HOVER_HANDLE] ?? null;
          const secondActor =
            before.scene!.actorsByKey[IDENTICAL_GUIDE_SECOND_HANDLE] ?? null;
          assertCondition(
            firstActor !== null && secondActor !== null,
            "Expected two identical Goblin Guide battlefield actors for Scenario 14",
          );
          const guideObj = currentView.visibleObjects.find(
            (o) => o.handle === BF_HOVER_HANDLE,
          )!;
          const guide2Obj = currentView.visibleObjects.find(
            (o) => o.handle === IDENTICAL_GUIDE_SECOND_HANDLE,
          )!;

          // Step 14a: Destroy ONLY the first Goblin Guide while rotating the survivor's handle.
          const prevSeq1 = currentView.throughEventSequence;
          const seq1 = allocLiveSeq();
          await pushSseSnapshot({
            ...currentView,
            basis: { ...currentView.basis, revision: seq1 },
            throughEventSequence: seq1,
            movements: {
              fromEventSequence: prevSeq1,
              toEventSequence: seq1,
              continuityMode: "forward",
              events: [
                {
                  eventSequence: seq1,
                  batchId: `batch-destroy-dup-1-${seq1}`,
                  category: "zone",
                  reason: "destroy",
                  breaksContinuity: false,
                  sources: [
                    {
                      handle: BF_HOVER_HANDLE,
                      zone: "battlefield",
                      ownerSeatId: VIEWER_SEAT,
                      controllerSeatId: VIEWER_SEAT,
                      visibility: "known",
                    },
                  ],
                  destinations: [
                    {
                      handle: "obj-gy-guide-1",
                      zone: "graveyard",
                      ownerSeatId: VIEWER_SEAT,
                      visibility: "known",
                    },
                  ],
                },
              ],
              handleContinuity: [
                {
                  previousHandle: IDENTICAL_GUIDE_SECOND_HANDLE,
                  currentHandle: secondRotatedHandle,
                },
              ],
            },
            visibleObjects: [
              ...currentView.visibleObjects.filter(
                (o) =>
                  o.handle !== BF_HOVER_HANDLE &&
                  o.handle !== IDENTICAL_GUIDE_SECOND_HANDLE,
              ),
              { ...guide2Obj, handle: secondRotatedHandle },
              {
                ...guideObj,
                handle: "obj-gy-guide-1",
                zone: "zone-graveyard-s1",
                controllerSeatId: null,
                tapped: false,
              },
            ],
            zones: currentView.zones.map((z) =>
              z.visibility !== "visible"
                ? z
                : z.zoneType === "battlefield"
                  ? {
                      ...z,
                      objects: [
                        ...z.objects.filter(
                          (h) =>
                            h !== BF_HOVER_HANDLE &&
                            h !== IDENTICAL_GUIDE_SECOND_HANDLE,
                        ),
                        secondRotatedHandle,
                      ],
                    }
                  : z.handle === "zone-graveyard-s1"
                    ? { ...z, objects: [...z.objects, "obj-gy-guide-1"] }
                    : z,
            ),
          });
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
            secondRotatedHandle,
            { timeout: 15_000 },
          );
          await waitTravelSettled(seq1);
          const afterFirst = await readDiagnostics(page);
          const firstTravel =
            [...(afterFirst.scene!.recentTravelEvents ?? [])]
              .reverse()
              .find((e) => e.batchId === `batch-destroy-dup-1-${seq1}`) ?? null;
          const survivor =
            afterFirst.scene!.actorsByKey[secondRotatedHandle] ?? null;

          // Step 14b: Destroy the surviving second Goblin Guide!
          const prevSeq2 = currentView.throughEventSequence;
          const seq2 = allocLiveSeq();
          await pushSseSnapshot({
            ...currentView,
            basis: { ...currentView.basis, revision: seq2 },
            throughEventSequence: seq2,
            movements: {
              fromEventSequence: prevSeq2,
              toEventSequence: seq2,
              continuityMode: "forward",
              events: [
                {
                  eventSequence: seq2,
                  batchId: `batch-destroy-dup-2-${seq2}`,
                  category: "zone",
                  reason: "destroy",
                  breaksContinuity: false,
                  sources: [
                    {
                      handle: secondRotatedHandle,
                      zone: "battlefield",
                      ownerSeatId: VIEWER_SEAT,
                      controllerSeatId: VIEWER_SEAT,
                      visibility: "known",
                    },
                  ],
                  destinations: [
                    {
                      handle: "obj-gy-guide-2",
                      zone: "graveyard",
                      ownerSeatId: VIEWER_SEAT,
                      visibility: "known",
                    },
                  ],
                },
              ],
              handleContinuity: [],
            },
            visibleObjects: [
              ...currentView.visibleObjects.filter(
                (o) => o.handle !== secondRotatedHandle,
              ),
              {
                ...guide2Obj,
                handle: "obj-gy-guide-2",
                zone: "zone-graveyard-s1",
                controllerSeatId: null,
                tapped: false,
              },
            ],
            zones: currentView.zones.map((z) =>
              z.visibility !== "visible"
                ? z
                : z.zoneType === "battlefield"
                  ? {
                      ...z,
                      objects: z.objects.filter((h) => h !== secondRotatedHandle),
                    }
                  : z.handle === "zone-graveyard-s1"
                    ? { ...z, objects: [...z.objects, "obj-gy-guide-2"] }
                    : z,
            ),
          });
          await waitTravelSettled(seq2);
          const afterSecond = await readDiagnostics(page);
          const secondTravel =
            [...(afterSecond.scene!.recentTravelEvents ?? [])]
              .reverse()
              .find((e) => e.batchId === `batch-destroy-dup-2-${seq2}`) ?? null;

          const zeroIdentitySwaps =
            firstActor.actorInstanceId !== secondActor.actorInstanceId &&
            firstActor.visualId !== secondActor.visualId &&
            firstTravel?.actorInstanceId === firstActor.actorInstanceId &&
            firstTravel?.visualId === firstActor.visualId &&
            survivor?.actorInstanceId === secondActor.actorInstanceId &&
            survivor?.visualId === secondActor.visualId &&
            secondTravel?.actorInstanceId === secondActor.actorInstanceId &&
            secondTravel?.visualId === secondActor.visualId;

          return {
            firstHandle: BF_HOVER_HANDLE,
            secondHandle: IDENTICAL_GUIDE_SECOND_HANDLE,
            secondRotatedHandle,
            firstActorInstanceId: firstActor.actorInstanceId,
            secondActorInstanceId: secondActor.actorInstanceId,
            firstVisualId: firstActor.visualId ?? null,
            secondVisualId: secondActor.visualId ?? null,
            firstDestroyedTravelActorId: firstTravel?.actorInstanceId ?? null,
            firstDestroyedTravelVisualId: firstTravel?.visualId ?? null,
            survivorActorInstanceIdAfterFirst: survivor?.actorInstanceId ?? null,
            survivorVisualIdAfterFirst: survivor?.visualId ?? null,
            secondDestroyedTravelActorId: secondTravel?.actorInstanceId ?? null,
            secondDestroyedTravelVisualId: secondTravel?.visualId ?? null,
            zeroIdentitySwaps,
          };
        })();

        // ── Scenario 15: Resolve a board wipe + Live Pool Reuse ───────────
        const boardWipe = await (async () => {
          const victimHandles = [
            "obj-s1-goblin-chieftain-1",
            TAPPED_BF_HANDLE,
            RESOLVED_BF_HANDLE,
            "obj-s2-krenko-mob-boss-0",
          ];
          const before = await readDiagnostics(page);
          const poolReusesBefore = before.scene!.poolReuses;
          const expectedVictimIds = new Map<string, number>();
          for (const h of victimHandles) {
            const actor = before.scene!.actorsByKey[h];
            assertCondition(
              actor !== undefined,
              `Expected battlefield victim actor ${h} before board wipe`,
            );
            expectedVictimIds.set(h, actor.actorInstanceId);
          }
          const lifecycleBefore = before.scene!.lifecycleEventsEmitted ?? 0;
          const prevSeq = currentView.throughEventSequence;
          const seq = allocLiveSeq();
          const batchId = `batch-board-wipe-${seq}`;
          const victimSet = new Set(victimHandles);
          const victimObjs = victimHandles.map(
            (h) => currentView.visibleObjects.find((o) => o.handle === h)!,
          );
          const gyVictimObjs = victimObjs.map((obj, idx) => ({
            ...obj,
            handle: `obj-gy-wipe-${idx}`,
            zone:
              obj.ownerSeatId === VIEWER_SEAT
                ? "zone-graveyard-s1"
                : "zone-graveyard-s2",
            controllerSeatId: null,
            tapped: false,
          }));
          await pushSseSnapshot({
            ...currentView,
            basis: { ...currentView.basis, revision: seq },
            throughEventSequence: seq,
            movements: {
              fromEventSequence: prevSeq,
              toEventSequence: seq,
              continuityMode: "forward",
              events: victimObjs.map((obj, idx) => ({
                eventSequence: seq,
                batchId,
                category: "zone" as const,
                reason: "destroy" as const,
                breaksContinuity: false,
                sources: [
                  {
                    handle: obj.handle,
                    zone: "battlefield" as const,
                    ownerSeatId: obj.ownerSeatId,
                    ...(obj.controllerSeatId
                      ? { controllerSeatId: obj.controllerSeatId }
                      : {}),
                    visibility: "known" as const,
                  },
                ],
                destinations: [
                  {
                    handle: `obj-gy-wipe-${idx}`,
                    zone: "graveyard" as const,
                    ownerSeatId: obj.ownerSeatId,
                    visibility: "known" as const,
                  },
                ],
              })),
              handleContinuity: [],
            },
            visibleObjects: [
              ...currentView.visibleObjects.filter(
                (o) => !victimSet.has(o.handle),
              ),
              ...gyVictimObjs,
            ],
            zones: currentView.zones.map((z) => {
              if (z.visibility !== "visible") return z;
              if (z.zoneType === "battlefield") {
                return {
                  ...z,
                  objects: z.objects.filter((h) => !victimSet.has(h)),
                };
              }
              if (z.handle === "zone-graveyard-s1") {
                return {
                  ...z,
                  objects: [
                    ...z.objects,
                    ...gyVictimObjs
                      .filter((o) => o.ownerSeatId === VIEWER_SEAT)
                      .map((o) => o.handle),
                  ],
                };
              }
              if (z.handle === "zone-graveyard-s2") {
                return {
                  ...z,
                  objects: [
                    ...z.objects,
                    ...gyVictimObjs
                      .filter((o) => o.ownerSeatId === OPPONENT_SEAT)
                      .map((o) => o.handle),
                  ],
                };
              }
              return z;
            }),
          });
          await waitTravelSettled(seq);

          // Open and close graveyard once more to exercise CardActorPool reuse live on the pooled actors!
          await clickBoardButton(page, graveyardButton);
          await page
            .locator('[data-pile-index="0"]')
            .first()
            .waitFor({ state: "visible", timeout: 15_000 });
          await page.keyboard.press("Escape");
          await page
            .locator('[data-physical-pile="graveyard"]')
            .waitFor({ state: "hidden", timeout: 10_000 });
          await waitTravelSettled(seq);

          const after = await readDiagnostics(page);
          const wipeTravels = (after.scene!.recentTravelEvents ?? []).filter(
            (e) => e.batchId === batchId && e.reason === "destroy",
          );
          const expectedIdsSet = new Set(expectedVictimIds.values());
          const matchedActorIds = new Set(
            wipeTravels
              .map((e) => e.actorInstanceId)
              .filter((id) => expectedIdsSet.has(id)),
          );
          const allVictimsClearedFromBoard = victimHandles.every(
            (h) => !(h in after.scene!.actorsByKey),
          );

          return {
            batchId,
            victimCount: victimHandles.length,
            matchedTravelCount: wipeTravels.length,
            allVictimsSharedBatchId:
              wipeTravels.length === victimHandles.length &&
              wipeTravels.every((e) => e.batchId === batchId),
            allVictimActorIdsPreserved:
              matchedActorIds.size === expectedVictimIds.size,
            allVictimsClearedFromBoard,
            activeTransientTravelAfterSettle:
              after.scene!.activeTransientTravelCount ?? 0,
            leavingActorCountAfterSettle: after.scene!.leavingActorCount,
            lifecycleEventsDelta:
              (after.scene!.lifecycleEventsEmitted ?? 0) - lifecycleBefore,
            actorsPooledAfter: after.scene!.actorsPooled,
            poolReusesAfter: after.scene!.poolReuses,
            poolReusesDelta: after.scene!.poolReuses - poolReusesBefore,
          };
        })();

        // ── Scenario 17: Disconnect and reconnect ───────────────────────────
        const disconnectReconnect = await (async () => {
          const before = await readDiagnostics(page);
          const reconnectsBefore = reconnectRequestsObserved;
          const resetFramesBefore =
            before.scene!.resetMovementFramesProcessed ?? 0;
          const travelBefore = before.scene!.transientTravelLaunched ?? 0;
          const priorActiveHandles = currentView.visibleObjects
            .filter(
              (o) =>
                o.zone === "zone-battlefield" || o.zone === "zone-hand-you",
            )
            .map((o) => o.handle);

          // Rotate all active battlefield & hand handles in the authoritative reconnect snapshot.
          const seq = allocLiveSeq();
          const handleMap = new Map<string, string>();
          for (const obj of currentView.visibleObjects) {
            if (
              obj.zone === "zone-battlefield" ||
              obj.zone === "zone-hand-you"
            ) {
              handleMap.set(obj.handle, `reconn-${obj.handle}`);
            }
          }
          const remap = (h: string) => handleMap.get(h) ?? h;
          const reconnectSnap: PlayerSnapshot = {
            ...currentView,
            basis: { ...currentView.basis, revision: seq },
            throughEventSequence: seq,
            movements: {
              fromEventSequence: seq,
              toEventSequence: seq,
              continuityMode: "snapshot-reset",
              events: [],
              handleContinuity: [],
            },
            visibleObjects: currentView.visibleObjects.map((o) => ({
              ...o,
              handle: remap(o.handle),
              abilities: o.abilities.map((ab) => ({
                ...ab,
                handle: `${remap(o.handle)}:mana`,
              })),
            })),
            zones: currentView.zones.map((z) =>
              z.visibility !== "visible"
                ? z
                : { ...z, objects: z.objects.map(remap) },
            ),
            castOffers: [],
          };
          currentView = reconnectSnap;
          const expectedActiveHandles = [...handleMap.values()];
          const probeHandle = expectedActiveHandles[0]!;

          // Drop the live SSE stream to force real connected-match reconnect recovery!
          await page.evaluate(() => {
            window.dispatchEvent(new CustomEvent("fixture-disconnect"));
          });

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
            probeHandle,
            { timeout: 20_000 },
          );
          await waitTravelSettled(seq);

          const after = await readDiagnostics(page);
          const presentAuthoritativeHandlesCount = expectedActiveHandles.filter(
            (h) => h in after.scene!.actorsByKey,
          ).length;
          const orphanedPriorHandlesCount = priorActiveHandles.filter(
            (h) => h in after.scene!.actorsByKey,
          ).length;
          const activeActorIds = after.scene!.actors.map(
            (a) => a.actorInstanceId,
          );
          const duplicateActorInstanceIdsCount =
            activeActorIds.length - new Set(activeActorIds).size;

          return {
            reconnectRequestObserved:
              reconnectRequestsObserved > reconnectsBefore,
            reconnectContinuityMode:
              after.scene!.lastMovementContinuityMode ?? null,
            resetFramesDelta:
              (after.scene!.resetMovementFramesProcessed ?? 0) -
              resetFramesBefore,
            transientTravelDelta:
              (after.scene!.transientTravelLaunched ?? 0) - travelBefore,
            expectedActiveHandlesCount: expectedActiveHandles.length,
            presentAuthoritativeHandlesCount,
            orphanedPriorHandlesCount,
            duplicateActorInstanceIdsCount,
          };
        })();

        // Snapshot live-match WebGL2 context count & loss BEFORE navigating to the
        // replay document so match-page evidence is never wiped by navigation.
        const glAfterMatch = await page.evaluate(() => {
          const gl = (
            window as unknown as {
              __spellwakeContinuityGl?: {
                webgl2Contexts: number;
                contextLost: boolean;
              };
            }
          ).__spellwakeContinuityGl;
          return {
            webgl2Contexts: gl?.webgl2Contexts ?? 0,
            contextLost: Boolean(gl?.contextLost),
          };
        });

        // ── Scenario 16: Replay forward single-step & backward seek ─────────
        const replaySeekAndStep = await (async () => {
          replayRequestsObserved.length = 0;
          await page.goto(
            `${runtime.origin}/league/history/${encodeURIComponent(REPLAY_MATCH_ID)}?cardDiagnostics=1`,
          );
          await waitForTabletopReady(page);
          const initDiag = await readDiagnostics(page);
          const initialContinuityMode =
            initDiag.scene!.lastMovementContinuityMode ?? null;
          const guideBeforeReplay =
            initDiag.scene!.actorsByKey[BF_HOVER_HANDLE] ?? null;
          assertCondition(
            guideBeforeReplay !== null,
            `Expected ${BF_HOVER_HANDLE} on initial replay board`,
          );

          // Step 0 -> 1 (forward single-step seq "1" -> "2"): plays real forward movement!
          const fwdFramesBefore =
            initDiag.scene!.forwardMovementFramesProcessed ?? 0;
          const nextBtn = page.locator('button[aria-label="Next step"]').first();
          await nextBtn.waitFor({ state: "visible", timeout: 15_000 });
          await nextBtn.click();
          await page.waitForFunction(
            (handle: string) => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              return (
                diag?.scene?.lastMovementContinuityMode === "forward" &&
                diag?.scene?.lastMovementSequence === "2" &&
                !(handle in (diag?.scene?.actorsByKey ?? {}))
              );
            },
            BF_HOVER_HANDLE,
            { timeout: 15_000 },
          );
          await waitTravelSettled("2");
          const afterFwd1 = await readDiagnostics(page);
          const fwdReq1 =
            replayRequestsObserved.find((r) => r.atEventSequence === "2") ??
            null;
          const fwdTravelMatch = (afterFwd1.scene!.recentTravelEvents ?? []).some(
            (e) =>
              e.batchId === "batch-replay-destroy-2" &&
              e.actorInstanceId === guideBeforeReplay.actorInstanceId,
          );

          // Step 1 -> 2 (forward single-step seq "2" -> "3") so we can seek backward 2 -> 1
          // onto a previously forward-visited step (verifying cache isolation!).
          await nextBtn.click();
          await page.waitForFunction(
            () => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              return (
                diag?.scene?.lastMovementContinuityMode === "forward" &&
                diag?.scene?.lastMovementSequence === "3"
              );
            },
            undefined,
            { timeout: 15_000 },
          );
          await waitTravelSettled("3");

          // Seek backward 2 -> 1 (seq "3" -> "2"): MUST emit replay-seek with ZERO invented transitions!
          const beforeBackDiag = await readDiagnostics(page);
          const resetBeforeBack =
            beforeBackDiag.scene!.resetMovementFramesProcessed ?? 0;
          const travelBeforeBack =
            beforeBackDiag.scene!.transientTravelLaunched ?? 0;
          const reqCountBeforeBack = replayRequestsObserved.length;
          const prevBtn = page
            .locator('button[aria-label="Previous step"]')
            .first();
          await prevBtn.click();
          await page.waitForFunction(
            () => {
              const diag = (
                window as unknown as {
                  __SPELLWAKE_CARD_DIAGNOSTICS__?: {
                    getSnapshot: () => CardDiagnosticsSnapshot;
                  };
                }
              ).__SPELLWAKE_CARD_DIAGNOSTICS__?.getSnapshot();
              return (
                diag?.scene?.lastMovementContinuityMode === "replay-seek" &&
                diag?.scene?.lastMovementSequence === "2"
              );
            },
            undefined,
            { timeout: 15_000 },
          );
          await waitTravelSettled("2");
          const afterBackDiag = await readDiagnostics(page);
          const backReq =
            replayRequestsObserved.slice(reqCountBeforeBack).at(-1) ?? null;

          return {
            initialContinuityMode,
            forwardStepSentFromSequence: fwdReq1?.fromEventSequence ?? null,
            forwardStepContinuityMode:
              afterFwd1.scene!.lastMovementContinuityMode ?? null,
            forwardStepFramesDelta:
              (afterFwd1.scene!.forwardMovementFramesProcessed ?? 0) -
              fwdFramesBefore,
            forwardStepTravelOrContinuityObserved: fwdTravelMatch,
            backwardSeekRequestFired: backReq !== null,
            backwardSeekSentFromSequence: backReq?.fromEventSequence ?? null,
            backwardSeekContinuityMode:
              afterBackDiag.scene!.lastMovementContinuityMode ?? null,
            backwardSeekResetFramesDelta:
              (afterBackDiag.scene!.resetMovementFramesProcessed ?? 0) -
              resetBeforeBack,
            backwardSeekTransientTravelDelta:
              (afterBackDiag.scene!.transientTravelLaunched ?? 0) -
              travelBeforeBack,
            activeTransientTravelAfterBackwardSeek:
              afterBackDiag.scene!.activeTransientTravelCount ?? 0,
          };
        })();

        currentView = BASE_SNAPSHOT;

        const glAfterReplay = await page.evaluate(() => {
          const gl = (
            window as unknown as {
              __spellwakeContinuityGl?: {
                webgl2Contexts: number;
                contextLost: boolean;
              };
            }
          ).__spellwakeContinuityGl;
          return {
            webgl2Contexts: gl?.webgl2Contexts ?? 0,
            contextLost: Boolean(gl?.contextLost),
          };
        });

        const matchContextsDelta = Math.max(
          0,
          glAfterMatch.webgl2Contexts - glInfo.webgl2ContextsBaseline,
        );
        const replayContextsDelta = Math.max(0, glAfterReplay.webgl2Contexts - 1);

        report = {
          viewport: { ...CI_VIEWPORT },
          renderer: glInfo.renderer,
          isSoftwareRenderer: softwareRenderer,
          webgl2ContextsDelta: matchContextsDelta + replayContextsDelta,
          webgl2ContextLost:
            glAfterMatch.contextLost || glAfterReplay.contextLost,
          handHoverSweep,
          midLiftInterruption,
          battlefieldHover,
          cardInspection,
          graveyardBrowseInspect,
          libraryOpenScrub,
          dragCastStackResolve,
          castWhileStackOccupied,
          immediateServerCast,
          cancelTargetedSpell,
          resolveInstant,
          destroyIdenticalCreatures,
          boardWipe,
          replaySeekAndStep,
          disconnectReconnect,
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
    const summaryPayload = {
      suite: "card-continuity",
      mode: cliOptions.mode,
      phases: cliOptions.phases,
      passed: failedCount === 0,
      total: runtime.checks.length,
      passedCount,
      failedCount,
      report,
      gates,
    };
    const serialized = JSON.stringify(summaryPayload, null, 2);
    if (cliOptions.reportOut) {
      mkdirSync(dirname(cliOptions.reportOut), { recursive: true });
      writeFileSync(cliOptions.reportOut, serialized, "utf8");
    }
    console.log(`\n${passedCount} pass\n${failedCount} fail`);
    console.log(serialized);
    if (failedCount > 0) {
      process.exitCode = 1;
    }
  },
);
