/**
 * Cloudflare Dynamic Worker Code Mode execution loop for Spellwake AI agents.
 *
 * Instead of relying solely on fixed JSON tool schemas, the LLM can write and
 * execute sandboxed JavaScript inside an ephemeral Cloudflare Dynamic Worker
 * isolate (`env.LOADER`, `globalOutbound: null`, zero secrets) equipped with
 * the typed `spellwake` SDK:
 *
 * - `spellwake.getState()` -> seat-scoped compact state, boundary, basis, tier
 * - `await spellwake.probe(candidates)` -> read-only dry-run rules legality check
 * - `await spellwake.screenshot({ view, targetSeatId, width, height })` ->
 *   player-perspective PNG screenshot (own board, opponent board, overview,
 *   draft pack, limited deckbuild, or sideboard) fed back visually as an
 *   `input_image` block on the next LLM turn
 * - `spellwake.inspectCard(query)` -> search visible cards across hand, board,
 *   stack, draft pack, pool, mainboard, and sideboard
 * - `spellwake.validateDeck(plan)` -> verify limited/constructed deck counts
 *
 * Rust `NativeGameRuntime` remains the sole rules and hidden-information
 * authority; the isolate never receives controller custody secrets or raw
 * outbound network access.
 */
import {
  aiWorkerProbeRequestSchema,
  aiWorkerSchedulingSchema,
  aiWorkerScreenshotViewSchema,
  type AiWorkerDecisionRequest,
  type AiWorkerScheduling,
  type AiWorkerScreenshotResponse,
  type AiWorkerScreenshotView,
  type AiWorkerTelemetry,
} from "../../../packages/application-contracts/src/ai-worker.ts";
import type { Env, Fetcher, WorkerLoader } from "./cf-env.ts";
import {
  LlmClientError,
  derivePromptCacheKey,
  hasValidPlanShape,
  invokeResponsesJson,
  type LlmClientOptions,
  type LlmDecisionOutput,
  type LlmInputMessage,
  type LlmInputPart,
} from "./llm-client.ts";
import { probeCandidateActions } from "./probe-client.ts";
import { capturePlayerScreenshot } from "./screenshot-client.ts";

export const MAX_CODE_MODE_STEPS = 3;
export const MAX_CODE_MODE_SCREENSHOTS = 3;
export const MAX_CODE_MODE_PROBES = 4;
const MAX_AGENT_CODE_CHARS = 16_384;
const MAX_RESULT_JSON_CHARS = 12_000;

interface CapturedScreenshotItem {
  imageId: string;
  response: AiWorkerScreenshotResponse;
}

interface BridgeTracker {
  probeCalls: number;
  screenshots: CapturedScreenshotItem[];
  pendingScreenshots: CapturedScreenshotItem[];
}

export interface CodeModeNotesStore {
  getNotes: () => Record<string, unknown>;
  setNotes: (notes: Record<string, unknown>) => Promise<Record<string, unknown>>;
}

interface IsolateExecPayload {
  ok: boolean;
  result?: unknown;
  logs: string[];
  error?: string;
}

/**
 * Sandboxed `spellwake-sdk.js` module injected into every Dynamic Worker
 * isolate. Communicates ONLY through the host-scoped `env.SPELLWAKE_BRIDGE`
 * Fetcher (with `globalOutbound: null` and zero credentials).
 */
export const SPELLWAKE_SDK_MODULE_SOURCE = `
export function createSpellwakeSdk(bridge, context) {
  function collectCards(node, out) {
    if (!node || typeof node !== "object") return;
    if (Array.isArray(node)) {
      for (const item of node) collectCards(item, out);
      return;
    }
    if (typeof node.name === "string") {
      out.push(node);
    }
    for (const val of Object.values(node)) {
      if (val && typeof val === "object") collectCards(val, out);
    }
  }

  return Object.freeze({
    getState() {
      return {
        gameId: context.gameId,
        seatId: context.seatId,
        tier: context.tier,
        boundary: context.boundary,
        basis: context.basis,
        state: context.compactState,
        context: context.decisionContext,
      };
    },

    getBoardSummary() {
      const s = context.compactState || {};
      return {
        turn: s.turn ?? null,
        players: Array.isArray(s.players) ? s.players : [],
        stack: Array.isArray(s.stack) ? s.stack : [],
        yourBoard: Array.isArray(s.your_board) ? s.your_board : [],
        allyBoard: Array.isArray(s.ally_board) ? s.ally_board : [],
        oppBoard: Array.isArray(s.opp_board) ? s.opp_board : [],
        hand: Array.isArray(s.hand) ? s.hand : [],
        yourGy: Array.isArray(s.your_gy) ? s.your_gy : [],
        oppGy: Array.isArray(s.opp_gy) ? s.opp_gy : [],
        exile: Array.isArray(s.exile) ? s.exile : [],
        command: Array.isArray(s.command) ? s.command : [],
        manaPool: Array.isArray(s.mana_pool) ? s.mana_pool : [],
        manaAvailable: s.mana_available ?? {},
      };
    },

    getReveals() {
      const s = context.compactState || {};
      return {
        knownOppHand: Array.isArray(s.known_opp_hand) ? s.known_opp_hand : [],
        visibleLibrary: Array.isArray(s.visible_library) ? s.visible_library : [],
        historicalReveals: Array.isArray(s.historical_reveals) ? s.historical_reveals : [],
      };
    },

    getHistory() {
      const s = context.compactState || {};
      const dc = context.decisionContext || {};
      return {
        publicHistory: Array.isArray(s.public_history) ? s.public_history : [],
        ownRecent: Array.isArray(dc.ownRecent)
          ? dc.ownRecent
          : Array.isArray(s.own_recent)
            ? s.own_recent
            : [],
        previousRejection: dc.previousRejection ?? s.previous_rejection ?? null,
      };
    },

    getDeckRemaining() {
      const s = context.compactState || {};
      return s.own_library_remaining && typeof s.own_library_remaining === "object"
        ? { ...s.own_library_remaining }
        : {};
    },

    getManaOpen() {
      const s = context.compactState || {};
      return {
        you: s.mana_available && typeof s.mana_available === "object" ? { ...s.mana_available } : {},
        opponents: s.opp_mana_open && typeof s.opp_mana_open === "object" ? { ...s.opp_mana_open } : {},
      };
    },

    /**
     * Exact deterministic MTG combat simulator (zero strategic bias).
     * Accepts attacker handle array (or { attacker, blockers } pairings) and
     * computes First Strike / Double Strike, Deathtouch, Trample, Lifelink,
     * Indestructible, Flying/Reach legality, and Menace checks.
     */
    calcCombat(plan) {
      const s = context.compactState || {};
      const byId = Object.create(null);
      for (const list of [s.your_board, s.ally_board, s.opp_board]) {
        if (!Array.isArray(list)) continue;
        for (const perm of list) {
          if (perm && typeof perm.id === "string") byId[perm.id] = perm;
        }
      }
      const parsePt = (perm) => {
        const pt = typeof perm?.pt === "string" ? perm.pt : "";
        const [pStr, tStr] = pt.split("/");
        const p = Number.parseInt(pStr, 10);
        const t = Number.parseInt(tStr, 10);
        const dmg = Number.parseInt(String(perm?.dmg ?? "0"), 10) || 0;
        const kws = new Set((Array.isArray(perm?.kw) ? perm.kw : []).map((k) => String(k).toLowerCase()));
        return {
          id: perm?.id ?? "",
          card: perm?.card ?? "",
          power: Number.isFinite(p) ? p : 0,
          toughness: Number.isFinite(t) ? t : 0,
          marked: dmg,
          kws,
        };
      };
      const pairs = Array.isArray(plan)
        ? plan.map((item) =>
            typeof item === "string"
              ? { attacker: item, blockers: [] }
              : { attacker: item.attacker, blockers: Array.isArray(item.blockers) ? item.blockers : [] },
          )
        : [];
      let damageToDefender = 0;
      let attackerLifegain = 0;
      let blockerLifegain = 0;
      const deadAttackers = [];
      const deadBlockers = [];
      const illegalBlocks = [];
      const perAttacker = [];

      for (const pair of pairs) {
        const atkPerm = byId[pair.attacker];
        if (!atkPerm) continue;
        const atk = parsePt(atkPerm);
        const blks = pair.blockers.map((id) => byId[id]).filter(Boolean).map(parsePt);
        for (const blk of blks) {
          if (atk.kws.has("flying") && !blk.kws.has("flying") && !blk.kws.has("reach")) {
            illegalBlocks.push({ attacker: atk.id, blocker: blk.id, reason: "missing_flying_or_reach" });
          }
        }
        if (atk.kws.has("menace") && blks.length === 1) {
          illegalBlocks.push({ attacker: atk.id, blocker: blks[0].id, reason: "menace_requires_two_blockers" });
        }
        if (blks.length === 0) {
          const hits = atk.kws.has("double strike") ? 2 : 1;
          const dealt = Math.max(0, atk.power) * hits;
          damageToDefender += dealt;
          if (atk.kws.has("lifelink")) attackerLifegain += dealt;
          perAttacker.push({ attacker: atk.id, unblocked: true, damageToDefender: dealt, attackerDies: false, deadBlockers: [] });
          continue;
        }
        let atkDmgTaken = atk.marked;
        let atkDeathtouched = false;
        const blkDmg = blks.map((b) => b.marked);
        const blkDeathtouched = blks.map(() => false);
        const atkDead = () => !atk.kws.has("indestructible") && (atkDeathtouched || atkDmgTaken >= atk.toughness);
        const blkDead = (i) => !blks[i].kws.has("indestructible") && (blkDeathtouched[i] || blkDmg[i] >= blks[i].toughness);

        const resolveStep = (isFirstStrike) => {
          const atkStrikes = isFirstStrike
            ? atk.kws.has("first strike") || atk.kws.has("double strike")
            : !atk.kws.has("first strike") || atk.kws.has("double strike");
          const atkAlive = !atkDead();
          let trampleOverflow = 0;
          if (atkAlive && atkStrikes && atk.power > 0) {
            let rem = atk.power;
            for (let i = 0; i < blks.length && rem > 0; i += 1) {
              if (blkDead(i)) continue;
              const lethal = atk.kws.has("deathtouch") ? 1 : Math.max(0, blks[i].toughness - blkDmg[i]);
              const assign = i === blks.length - 1 && !atk.kws.has("trample") ? rem : Math.min(rem, lethal);
              blkDmg[i] += assign;
              if (assign > 0 && atk.kws.has("deathtouch")) blkDeathtouched[i] = true;
              rem -= assign;
            }
            if (rem > 0 && atk.kws.has("trample")) {
              trampleOverflow += rem;
            }
            if (atk.kws.has("lifelink")) attackerLifegain += atk.power;
          }
          for (let i = 0; i < blks.length; i += 1) {
            const b = blks[i];
            const bStrikes = isFirstStrike
              ? b.kws.has("first strike") || b.kws.has("double strike")
              : !b.kws.has("first strike") || b.kws.has("double strike");
            if (!blkDead(i) && bStrikes && b.power > 0) {
              atkDmgTaken += b.power;
              if (b.kws.has("deathtouch")) atkDeathtouched = true;
              if (b.kws.has("lifelink")) blockerLifegain += b.power;
            }
          }
          damageToDefender += trampleOverflow;
        };

        const anyFirst = atk.kws.has("first strike") || atk.kws.has("double strike") || blks.some((b) => b.kws.has("first strike") || b.kws.has("double strike"));
        if (anyFirst) resolveStep(true);
        resolveStep(false);

        const aDies = atkDead();
        if (aDies) deadAttackers.push(atk.id);
        const dBlks = [];
        for (let i = 0; i < blks.length; i += 1) {
          if (blkDead(i)) {
            deadBlockers.push(blks[i].id);
            dBlks.push(blks[i].id);
          }
        }
        perAttacker.push({ attacker: atk.id, unblocked: false, attackerDies: aDies, deadBlockers: dBlks });
      }

      return {
        damageToDefender,
        attackerLifegain,
        blockerLifegain,
        deadAttackers,
        deadBlockers,
        illegalBlocks,
        perAttacker,
      };
    },

    getNotes() {
      return context.notes && typeof context.notes === "object"
        ? { ...context.notes }
        : {};
    },

    async setNotes(nextNotes) {
      if (!nextNotes || typeof nextNotes !== "object" || Array.isArray(nextNotes)) {
        throw new Error("setNotes(notes) requires a plain JSON object");
      }
      const res = await bridge.fetch("https://bridge.internal/notes", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ notes: nextNotes }),
      });
      const payload = await res.json();
      if (!res.ok) {
        throw new Error(payload?.error || "setNotes failed");
      }
      context.notes = payload.notes || {};
      return { ...context.notes };
    },

    async probe(candidates) {
      if (!Array.isArray(candidates) || candidates.length === 0) {
        throw new Error("probe(candidates) requires a non-empty array of PlayerAction objects");
      }
      const res = await bridge.fetch("https://bridge.internal/probe", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ candidates }),
      });
      const payload = await res.json();
      if (!res.ok) {
        throw new Error(payload?.error || "probe failed");
      }
      return payload;
    },

    async screenshot(options = {}) {
      const res = await bridge.fetch("https://bridge.internal/screenshot", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(options || {}),
      });
      const payload = await res.json();
      if (!res.ok) {
        throw new Error(payload?.error || "screenshot failed");
      }
      return payload;
    },

    inspectCard(query) {
      const needle = String(query || "").trim().toLowerCase();
      if (!needle) return [];
      const cards = [];
      collectCards(context.compactState, cards);
      return cards.filter((c) => {
        const hay = [c.name, c.typeLine, c.type_line, c.oracleText, c.oracle_text, c.manaCost, c.mana_cost, c.id, c.handle]
          .filter((v) => typeof v === "string")
          .join(" ")
          .toLowerCase();
        return hay.includes(needle);
      });
    },

    validateDeck(plan) {
      const mainboard = Array.isArray(plan?.mainboard) ? plan.mainboard : [];
      const sideboard = Array.isArray(plan?.sideboard) ? plan.sideboard : [];
      const basics = plan?.basics && typeof plan.basics === "object" ? plan.basics : {};
      const minDeckSize = typeof plan?.minDeckSize === "number" ? plan.minDeckSize : 40;
      const sumEntries = (arr) =>
        arr.reduce((acc, item) => acc + (typeof item?.quantity === "number" ? item.quantity : 1), 0);
      const basicTotal = Object.values(basics).reduce(
        (acc, n) => acc + (typeof n === "number" && n > 0 ? Math.trunc(n) : 0),
        0,
      );
      const mainCount = sumEntries(mainboard) + basicTotal;
      const sideCount = sumEntries(sideboard);
      const errors = [];
      if (mainCount < minDeckSize) {
        errors.push("Mainboard has " + mainCount + " cards; minimum is " + minDeckSize);
      }
      return {
        valid: errors.length === 0,
        mainboardCount: mainCount,
        sideboardCount: sideCount,
        basicLandCount: basicTotal,
        errors,
      };
    },
  });
}
`;

/**
 * Wrap LLM-authored JavaScript into an ES module that runs safely inside the
 * Dynamic Worker isolate and returns `{ ok, result, logs, error }`.
 */
export function buildCodeModeEntryModule(agentCode: string): string {
  return `
import { createSpellwakeSdk } from "./spellwake-sdk.js";

const AGENT_FN = async function (spellwake, console) {
${agentCode}
};

export default {
  async fetch(request, env) {
    const logs = [];
    const sandboxConsole = {
      log: (...args) => { if (logs.length < 32) logs.push(args.map((a) => typeof a === "string" ? a : JSON.stringify(a)).join(" ")); },
      warn: (...args) => { if (logs.length < 32) logs.push("WARN: " + args.map((a) => typeof a === "string" ? a : JSON.stringify(a)).join(" ")); },
      error: (...args) => { if (logs.length < 32) logs.push("ERR: " + args.map((a) => typeof a === "string" ? a : JSON.stringify(a)).join(" ")); },
    };
    try {
      const payload = await request.json();
      const spellwake = createSpellwakeSdk(env.SPELLWAKE_BRIDGE, payload);
      let result = await AGENT_FN(spellwake, sandboxConsole);
      if (typeof result === "function") {
        result = await result(spellwake);
      }
      return new Response(JSON.stringify({ ok: true, result: result ?? null, logs }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      return new Response(JSON.stringify({ ok: false, logs, error: msg }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      });
    }
  },
};
`;
}

const CODE_MODE_STEP_SCHEMA: Record<string, unknown> = {
  type: "object",
  additionalProperties: false,
  required: ["mode", "code", "decisionJson"],
  properties: {
    mode: {
      type: "string",
      enum: ["code", "decision"],
    },
    code: {
      type: ["string", "null"],
    },
    decisionJson: {
      type: ["string", "null"],
    },
  },
};

const CODE_MODE_SYSTEM_ADDENDUM = `

[SPELLWAKE DYNAMIC WORKER CODE MODE]
You are executing inside a sandboxed Cloudflare Dynamic Worker harness with a typed \`spellwake\` SDK.
On each turn, respond with JSON matching { "mode": "code" | "decision", "code": string | null, "decisionJson": string | null }:
- To inspect the game programmatically, dry-run actions, validate a deck, or request a player-perspective screenshot, reply with mode="code" and a JavaScript async function body in "code" (it receives \`spellwake\` and \`console\`, and its return value is returned to you).
  Available SDK methods:
  - spellwake.getState() -> { gameId, seatId, tier, boundary, basis, state, context }
  - spellwake.getBoardSummary() -> { turn, players, stack, yourBoard, allyBoard, oppBoard, hand, yourGy, oppGy, exile, command, manaPool, manaAvailable }
  - spellwake.getManaOpen() -> { you, opponents } (exact untapped mana and opponent open mana summary)
  - spellwake.getDeckRemaining() -> unordered map of cards remaining in your own deck (zero library-order disclosure)
  - spellwake.calcCombat([{ attacker, blockers: [...] }]) -> exact MTG combat math (First/Double Strike, Deathtouch, Trample, Lifelink, Flying/Reach, Menace, exact deaths & damage to defender)
  - spellwake.getReveals() -> { knownOppHand, visibleLibrary, historicalReveals } (all revealed opponent cards & visible library positions you lawfully know)
  - spellwake.getHistory() -> { publicHistory, ownRecent, previousRejection }
  - spellwake.getNotes() / await spellwake.setNotes(obj) -> read/persist your cross-turn strategic scratchpad across turns (already injected into your prompt when non-empty)
  - await spellwake.probe(candidates) -> { results: [{ index, legal, reason? }] } (read-only legality dry-run)
  - await spellwake.screenshot({ view?: "current" | "board" | "seat" | "overview" | "draft" | "deckbuild" | "sideboard", targetSeatId?: string, width?: number, height?: number }) -> captures a player-perspective PNG screenshot (strictly visible info only: your hand, battlefields, stack, revealed opponent cards, draft pack, limited deckbuild, or sideboard) and attaches the image to your next turn!
  - spellwake.inspectCard(query) -> array of matching visible cards
  - spellwake.validateDeck({ mainboard, sideboard?, basics?, minDeckSize? }) -> { valid, mainboardCount, sideboardCount, basicLandCount, errors }
  FAST-PATH (PREFER 1 TURN): If your code computes the best play and returns { finalDecision: <decision object> }, that decision is submitted immediately in 1 LLM call with zero extra round-trip!
- When you do not need code execution, reply directly with mode="decision", code=null, and decisionJson set to the exact JSON string matching the compact reply format.
`;

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function defaultScreenshotViewForBoundary(
  boundary: AiWorkerDecisionRequest["boundary"],
): AiWorkerScreenshotView {
  switch (boundary) {
    case "draft-pick":
      return "draft";
    case "limited-deckbuild":
      return "deckbuild";
    case "sideboard":
      return "sideboard";
    case "priority":
    case "required-decision":
      return "board";
  }
}

function createSpellwakeBridgeFetcher(
  request: AiWorkerDecisionRequest,
  env: Env,
  tracker: BridgeTracker,
  fetchImpl?: typeof fetch,
  notesStore?: CodeModeNotesStore,
): Fetcher {
  return {
    async fetch(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
      const req = input instanceof Request ? input : new Request(input, init);
      const url = new URL(req.url);

      if (url.pathname === "/probe") {
        if (tracker.probeCalls >= MAX_CODE_MODE_PROBES) {
          return new Response(
            JSON.stringify({
              error: `Probe budget exceeded (max ${MAX_CODE_MODE_PROBES} calls per decision)`,
            }),
            { status: 429, headers: { "Content-Type": "application/json" } },
          );
        }
        let body: unknown;
        try {
          body = await req.json();
        } catch {
          return new Response(JSON.stringify({ error: "Invalid JSON body" }), {
            status: 400,
            headers: { "Content-Type": "application/json" },
          });
        }
        const candidates = isPlainRecord(body) ? body.candidates : undefined;
        if (!Array.isArray(candidates) || candidates.length === 0) {
          return new Response(
            JSON.stringify({ error: "candidates must be a non-empty array" }),
            { status: 400, headers: { "Content-Type": "application/json" } },
          );
        }
        const parsedProbe = aiWorkerProbeRequestSchema.safeParse({
          gameId: request.gameId,
          seatId: request.seatId,
          basis: request.basis,
          candidates,
        });
        if (!parsedProbe.success) {
          return new Response(
            JSON.stringify({ error: "Invalid probe candidate PlayerAction shape" }),
            { status: 400, headers: { "Content-Type": "application/json" } },
          );
        }
        tracker.probeCalls += 1;
        try {
          const probeOpts = fetchImpl ? { fetchImpl } : undefined;
          const result = await probeCandidateActions(
            parsedProbe.data,
            env,
            probeOpts,
          );
          return new Response(JSON.stringify(result), {
            status: 200,
            headers: { "Content-Type": "application/json" },
          });
        } catch (err) {
          const msg = err instanceof Error ? err.message : "probe failed";
          return new Response(JSON.stringify({ error: msg }), {
            status: 502,
            headers: { "Content-Type": "application/json" },
          });
        }
      }

      if (url.pathname === "/screenshot") {
        if (tracker.screenshots.length >= MAX_CODE_MODE_SCREENSHOTS) {
          return new Response(
            JSON.stringify({
              error: `Screenshot budget exceeded (max ${MAX_CODE_MODE_SCREENSHOTS} per decision)`,
            }),
            { status: 429, headers: { "Content-Type": "application/json" } },
          );
        }
        let body: Record<string, unknown> = {};
        try {
          const parsed = await req.json();
          if (isPlainRecord(parsed)) {
            body = parsed;
          }
        } catch {
          body = {};
        }

        const rawView =
          typeof body.view === "string"
            ? body.view
            : defaultScreenshotViewForBoundary(request.boundary);
        const parsedView = aiWorkerScreenshotViewSchema.safeParse(rawView);
        const view: AiWorkerScreenshotView = parsedView.success
          ? parsedView.data
          : defaultScreenshotViewForBoundary(request.boundary);

        const isLimitedView =
          view === "draft" ||
          view === "deckbuild" ||
          view === "sideboard" ||
          request.boundary === "draft-pick" ||
          request.boundary === "limited-deckbuild" ||
          request.boundary === "sideboard";

        const screenshotReq: {
          gameId?: string;
          seatId: string;
          basis?: AiWorkerDecisionRequest["basis"];
          view: AiWorkerScreenshotView;
          targetSeatId?: string;
          width?: number;
          height?: number;
          snapshotContext?: Record<string, unknown>;
        } = {
          seatId: request.seatId,
          view,
        };

        if (!isLimitedView) {
          screenshotReq.gameId = request.gameId;
          screenshotReq.basis = request.basis;
        } else {
          const ctx: Record<string, unknown> = {
            boundary: request.boundary,
            ...request.prompt.compactState,
          };
          if (Array.isArray(body.mainboard)) ctx.mainboard = body.mainboard;
          if (Array.isArray(body.sideboard)) ctx.sideboard = body.sideboard;
          if (isPlainRecord(body.basics)) ctx.basics = body.basics;
          screenshotReq.snapshotContext = ctx;
        }

        if (typeof body.targetSeatId === "string" && body.targetSeatId.trim().length > 0) {
          screenshotReq.targetSeatId = body.targetSeatId.trim();
        }
        if (typeof body.width === "number" && Number.isInteger(body.width)) {
          screenshotReq.width = body.width;
        }
        if (typeof body.height === "number" && Number.isInteger(body.height)) {
          screenshotReq.height = body.height;
        }

        try {
          const shotOpts = fetchImpl ? { fetchImpl } : undefined;
          const shot = await capturePlayerScreenshot(screenshotReq, env, shotOpts);
          const imageId = `img-${tracker.screenshots.length + 1}`;
          const item: CapturedScreenshotItem = { imageId, response: shot };
          tracker.screenshots.push(item);
          tracker.pendingScreenshots.push(item);
          return new Response(
            JSON.stringify({
              imageId,
              view: shot.view,
              width: shot.width,
              height: shot.height,
              mimeType: shot.mimeType,
              caption: shot.caption,
              attachedToNextTurn: true,
            }),
            { status: 200, headers: { "Content-Type": "application/json" } },
          );
        } catch (err) {
          const msg = err instanceof Error ? err.message : "screenshot failed";
          return new Response(JSON.stringify({ error: msg }), {
            status: 502,
            headers: { "Content-Type": "application/json" },
          });
        }
      }

      if (url.pathname === "/notes") {
        let body: unknown;
        try {
          body = await req.json();
        } catch {
          return new Response(JSON.stringify({ error: "Invalid JSON body" }), {
            status: 400,
            headers: { "Content-Type": "application/json" },
          });
        }
        const rawNotes = isPlainRecord(body) ? body.notes : undefined;
        if (!isPlainRecord(rawNotes)) {
          return new Response(
            JSON.stringify({ error: "notes must be a plain JSON object" }),
            { status: 400, headers: { "Content-Type": "application/json" } },
          );
        }
        try {
          const saved = notesStore ? await notesStore.setNotes(rawNotes) : rawNotes;
          return new Response(JSON.stringify({ ok: true, notes: saved }), {
            status: 200,
            headers: { "Content-Type": "application/json" },
          });
        } catch (err) {
          const msg = err instanceof Error ? err.message : "setNotes failed";
          return new Response(JSON.stringify({ error: msg }), {
            status: 400,
            headers: { "Content-Type": "application/json" },
          });
        }
      }

      return new Response(JSON.stringify({ error: "unknown_bridge_route" }), {
        status: 404,
        headers: { "Content-Type": "application/json" },
      });
    },
  };
}

function fnv1aHex(input: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash.toString(16).padStart(8, "0");
}

async function executeCodeInDynamicWorker(
  loader: WorkerLoader,
  request: AiWorkerDecisionRequest,
  stepIndex: number,
  agentCode: string,
  bridge: Fetcher,
  notes: Record<string, unknown>,
): Promise<IsolateExecPayload> {
  if (agentCode.length > MAX_AGENT_CODE_CHARS) {
    return {
      ok: false,
      logs: [],
      error: `Agent code exceeds ${MAX_AGENT_CODE_CHARS} character limit`,
    };
  }

  const codeHash = fnv1aHex(agentCode);
  const isolateKey = `spellwake-code:${request.boundary}:${request.gameId}:${request.seatId}:${request.basis.revision}:a${request.context.attempt}:s${stepIndex}:${codeHash}`;
  const entryModule = buildCodeModeEntryModule(agentCode);

  const stub = loader.get(isolateKey, () => ({
    compatibilityDate: "2026-01-01",
    mainModule: "entry.js",
    modules: {
      "entry.js": entryModule,
      "spellwake-sdk.js": SPELLWAKE_SDK_MODULE_SOURCE,
    },
    env: {
      SPELLWAKE_BRIDGE: bridge,
    },
    // Strictly sandboxed V8 isolate: zero outbound internet access and zero secrets.
    globalOutbound: null,
  }));

  const entrypoint = stub.getEntrypoint();
  const res = await entrypoint.fetch(
    new Request("https://code-mode.internal/run", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        gameId: request.gameId,
        seatId: request.seatId,
        tier: request.tier,
        boundary: request.boundary,
        basis: request.basis,
        compactState: request.prompt.compactState,
        decisionContext: request.context,
        notes,
      }),
    }),
  );

  if (!res.ok) {
    return {
      ok: false,
      logs: [],
      error: `Dynamic Worker isolate returned HTTP ${res.status}`,
    };
  }

  let parsed: unknown;
  try {
    parsed = await res.json();
  } catch {
    return {
      ok: false,
      logs: [],
      error: "Dynamic Worker isolate returned non-JSON result",
    };
  }

  if (!isPlainRecord(parsed)) {
    return {
      ok: false,
      logs: [],
      error: "Dynamic Worker isolate returned malformed payload",
    };
  }

  const payloadOut: IsolateExecPayload = {
    ok: Boolean(parsed.ok),
    result: parsed.result,
    logs: Array.isArray(parsed.logs)
      ? parsed.logs.filter((x): x is string => typeof x === "string")
      : [],
  };
  if (typeof parsed.error === "string") {
    payloadOut.error = parsed.error;
  }
  return payloadOut;
}

function extractPlanAndScheduling(
  rawObj: Record<string, unknown>,
): { plan: Record<string, unknown>; scheduling?: AiWorkerScheduling } {
  let scheduling: AiWorkerScheduling | undefined;
  if (rawObj.scheduling !== undefined && rawObj.scheduling !== null) {
    const parsedSched = aiWorkerSchedulingSchema.safeParse(rawObj.scheduling);
    if (parsedSched.success) {
      scheduling = parsedSched.data;
    }
  } else if (
    rawObj.delegate_pass !== undefined ||
    rawObj.delegatePass !== undefined
  ) {
    const candidate: Record<string, unknown> = {
      delegatePass:
        rawObj.delegate_pass !== undefined
          ? rawObj.delegate_pass
          : rawObj.delegatePass,
    };
    if (rawObj.wake !== undefined) candidate.wake = rawObj.wake;
    if (rawObj.max_skips !== undefined) candidate.maxSkips = rawObj.max_skips;
    else if (rawObj.maxSkips !== undefined) candidate.maxSkips = rawObj.maxSkips;
    const parsedSched = aiWorkerSchedulingSchema.safeParse(candidate);
    if (parsedSched.success) {
      scheduling = parsedSched.data;
    }
  }

  let plan: Record<string, unknown>;
  if (isPlainRecord(rawObj.plan) && hasValidPlanShape(rawObj.plan)) {
    plan = rawObj.plan;
  } else {
    plan = { ...rawObj };
    delete plan.scheduling;
    if (!hasValidPlanShape(plan)) {
      throw new LlmClientError(
        502,
        "malformed_llm_output",
        "Code Mode final decision missing valid action, kind, or limited payload",
        false,
      );
    }
  }

  const out: { plan: Record<string, unknown>; scheduling?: AiWorkerScheduling } = {
    plan,
  };
  if (scheduling !== undefined) {
    out.scheduling = scheduling;
  }
  return out;
}

function mergeTelemetry(
  base: AiWorkerTelemetry | null,
  next: AiWorkerTelemetry,
  codeExecutions: number,
  screenshotsTaken: number,
  probeCalls: number,
): AiWorkerTelemetry {
  const merged: AiWorkerTelemetry = {
    model: next.model ?? base?.model,
    effort: next.effort ?? base?.effort,
    latencyMs: (base?.latencyMs ?? 0) + (next.latencyMs ?? 0),
    workerIsolateId: next.workerIsolateId ?? base?.workerIsolateId,
    codeModeUsed: true,
    codeExecutions,
    screenshotsTaken,
    probeCalls,
  };
  const inputTokens = (base?.inputTokens ?? 0) + (next.inputTokens ?? 0);
  if (inputTokens > 0) merged.inputTokens = inputTokens;
  const outputTokens = (base?.outputTokens ?? 0) + (next.outputTokens ?? 0);
  if (outputTokens > 0) merged.outputTokens = outputTokens;
  const cached = (base?.cachedInputTokens ?? 0) + (next.cachedInputTokens ?? 0);
  if (cached > 0) merged.cachedInputTokens = cached;
  return merged;
}

/**
 * Run a Cloudflare Dynamic Worker Code Mode decision turn.
 *
 * Allows the LLM to author and run JavaScript inside `env.LOADER` (`globalOutbound: null`)
 * calling `spellwake.probe(...)`, `spellwake.screenshot(...)`, `spellwake.inspectCard(...)`,
 * and `spellwake.validateDeck(...)`, with captured player-perspective PNG screenshots
 * passed directly into the next multimodal Responses API turn as `input_image` blocks.
 */
export async function runCodeModeDecision(
  request: AiWorkerDecisionRequest,
  env: Env,
  loader: WorkerLoader,
  options?: LlmClientOptions,
  notesStore?: CodeModeNotesStore,
): Promise<LlmDecisionOutput> {
  const promptCacheKey = derivePromptCacheKey(request);
  const tracker: BridgeTracker = {
    probeCalls: 0,
    screenshots: [],
    pendingScreenshots: [],
  };
  const bridge = createSpellwakeBridgeFetcher(
    request,
    env,
    tracker,
    options?.fetchImpl,
    notesStore,
  );

  const systemPrompt = `${request.prompt.system}${CODE_MODE_SYSTEM_ADDENDUM}`;
  const existingNotes = notesStore ? notesStore.getNotes() : {};
  const hasNotes = Object.keys(existingNotes).length > 0;
  const notesBlock = hasNotes
    ? `\n\nSESSION_NOTES:\n${JSON.stringify(existingNotes)}`
    : "";
  const isLimitedBoundary =
    request.boundary === "draft-pick" ||
    request.boundary === "limited-deckbuild" ||
    request.boundary === "sideboard";
  // Avoid dumping the large in-game JSON schema into every priority/decision user message
  // (the compact reply grammar is already in the cached static system prefix). Keep it
  // only for limited/sideboard boundaries whose schemas are small and boundary-specific.
  const schemaBlock = isLimitedBoundary
    ? `\n\nREQUIRED_FINAL_SCHEMA:\n${JSON.stringify(request.responseSchema)}`
    : "";
  const messages: LlmInputMessage[] = [
    {
      role: "user",
      content: [
        {
          type: "input_text",
          text: `${request.prompt.user}${notesBlock}${schemaBlock}`,
        },
      ],
    },
  ];

  let totalTelemetry: AiWorkerTelemetry | null = null;
  let codeExecutions = 0;

  for (let step = 0; step < MAX_CODE_MODE_STEPS; step += 1) {
    const turn = await invokeResponsesJson(
      {
        tier: request.tier,
        system: systemPrompt,
        messages,
        promptCacheKey,
        schemaName: "spellwake_code_mode_step",
        schema: CODE_MODE_STEP_SCHEMA,
        modelOverride: request.modelOverride ?? null,
        effortOverride: request.effortOverride ?? null,
      },
      env,
      options,
    );

    totalTelemetry = mergeTelemetry(
      totalTelemetry,
      turn.telemetry,
      codeExecutions,
      tracker.screenshots.length,
      tracker.probeCalls,
    );

    const mode = turn.parsed.mode;
    const code = typeof turn.parsed.code === "string" ? turn.parsed.code.trim() : "";
    const decisionJson =
      typeof turn.parsed.decisionJson === "string"
        ? turn.parsed.decisionJson.trim()
        : "";

    if (mode === "decision" && decisionJson.length > 0) {
      let decoded: unknown;
      try {
        decoded = JSON.parse(decisionJson);
      } catch {
        throw new LlmClientError(
          502,
          "malformed_llm_output",
          "Code Mode decisionJson was not valid JSON",
          false,
        );
      }
      if (!isPlainRecord(decoded)) {
        throw new LlmClientError(
          502,
          "malformed_llm_output",
          "Code Mode decisionJson must be a JSON object",
          false,
        );
      }
      const extracted = extractPlanAndScheduling(decoded);
      const out: LlmDecisionOutput = {
        plan: extracted.plan,
        telemetry: totalTelemetry,
      };
      if (extracted.scheduling !== undefined) {
        out.scheduling = extracted.scheduling;
      }
      return out;
    }

    if (mode === "code" && code.length > 0) {
      codeExecutions += 1;
      const exec = await executeCodeInDynamicWorker(
        loader,
        request,
        step,
        code,
        bridge,
        notesStore ? notesStore.getNotes() : {},
      );

      // Fast-path: if the sandboxed code directly returned { finalDecision: {...} },
      // validate and emit without spending another LLM round-trip.
      if (
        exec.ok &&
        isPlainRecord(exec.result) &&
        isPlainRecord(exec.result.finalDecision)
      ) {
        const extracted = extractPlanAndScheduling(exec.result.finalDecision);
        const finalTel: AiWorkerTelemetry = {
          ...totalTelemetry,
          codeModeUsed: true,
          codeExecutions,
          screenshotsTaken: tracker.screenshots.length,
          probeCalls: tracker.probeCalls,
        };
        const out: LlmDecisionOutput = {
          plan: extracted.plan,
          telemetry: finalTel,
        };
        if (extracted.scheduling !== undefined) {
          out.scheduling = extracted.scheduling;
        }
        return out;
      }

      messages.push({
        role: "assistant",
        content: [{ type: "output_text", text: JSON.stringify(turn.parsed) }],
      });

      const serializedExec = JSON.stringify({
        ok: exec.ok,
        result: exec.result ?? null,
        logs: exec.logs,
        error: exec.error ?? null,
      }).slice(0, MAX_RESULT_JSON_CHARS);

      const feedbackParts: LlmInputPart[] = [
        {
          type: "input_text",
          text: `CODE_EXECUTION_RESULT (step ${step + 1}/${MAX_CODE_MODE_STEPS}):\n${serializedExec}`,
        },
      ];

      // Attach any newly captured player-perspective PNG screenshots visually!
      const newShots = tracker.pendingScreenshots.splice(0);
      for (const item of newShots) {
        feedbackParts.push({
          type: "input_text",
          text: `[SCREENSHOT ${item.imageId} (${item.response.view}, ${item.response.width}x${item.response.height})]: ${item.response.caption}`,
        });
        feedbackParts.push({
          type: "input_image",
          image_url: `data:${item.response.mimeType};base64,${item.response.imageBase64}`,
        });
      }

      messages.push({
        role: "user",
        content: feedbackParts,
      });
      continue;
    }

    // If the model replied with a direct decision shape even without mode="decision", accept it.
    if (hasValidPlanShape(turn.parsed)) {
      const extracted = extractPlanAndScheduling(turn.parsed);
      const out: LlmDecisionOutput = {
        plan: extracted.plan,
        telemetry: totalTelemetry,
      };
      if (extracted.scheduling !== undefined) {
        out.scheduling = extracted.scheduling;
      }
      return out;
    }

    break;
  }

  // Final strict-schema turn after exhausting Code Mode execution budget.
  messages.push({
    role: "user",
    content: [
      {
        type: "input_text",
        text: "Code execution budget reached. Emit your final decision JSON now strictly matching the required response schema.",
      },
    ],
  });

  const finalTurn = await invokeResponsesJson(
    {
      tier: request.tier,
      system: request.prompt.system,
      messages,
      promptCacheKey,
      schemaName: "spellwake_compact_reply",
      schema: request.responseSchema,
      modelOverride: request.modelOverride ?? null,
      effortOverride: request.effortOverride ?? null,
    },
    env,
    options,
  );

  const mergedTelemetry = mergeTelemetry(
    totalTelemetry,
    finalTurn.telemetry,
    codeExecutions,
    tracker.screenshots.length,
    tracker.probeCalls,
  );
  const extracted = extractPlanAndScheduling(finalTurn.parsed);
  const out: LlmDecisionOutput = {
    plan: extracted.plan,
    telemetry: mergedTelemetry,
  };
  if (extracted.scheduling !== undefined) {
    out.scheduling = extracted.scheduling;
  }
  return out;
}
