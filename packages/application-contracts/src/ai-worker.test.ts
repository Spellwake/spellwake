import { describe, expect, test } from "bun:test";
import {
  AI_WORKER_DECIDE_PATH,
  AI_WORKER_GAME_SEAT_HEADER,
  AI_WORKER_PROBE_PATH,
  AI_WORKER_PROTOCOL_HEADER,
  AI_WORKER_PROTOCOL_VERSION,
  aiWorkerDecisionRequestSchema,
  aiWorkerDecisionResponseSchema,
  aiWorkerProbeRequestSchema,
  aiWorkerProbeResponseSchema,
} from "./index.ts";

const GAME_ID = "11111111-1111-4111-8111-111111111111";
const OTHER_GAME_ID = "22222222-2222-4222-8222-222222222222";
const CONTEXT_ID = "33333333-3333-4333-8333-333333333333";
const SEAT_ID = "44444444-4444-4444-8444-444444444444";

const VALID_BASIS = {
  gameId: GAME_ID,
  contextId: CONTEXT_ID,
  epoch: "2",
  revision: "17",
};

const VALID_DECISION_REQUEST = {
  protocolVersion: AI_WORKER_PROTOCOL_VERSION,
  gameId: GAME_ID,
  seatId: SEAT_ID,
  tier: "normal",
  boundary: "priority",
  basis: VALID_BASIS,
  prompt: {
    system: "You are a strong Magic: The Gathering player.",
    user: 'STATE:\n{"boundary":"priority"}',
    compactState: {
      boundary: "priority",
      can_play_lands: ["h1"],
      can_cast: [],
    },
  },
  responseSchema: {
    type: "object",
    required: ["action", "delegate_pass", "wake", "max_skips"],
  },
  context: {
    attempt: 1,
    maxAttempts: 3,
    previousRejection: null,
    ownRecent: ["play-land h1"],
  },
  promptCacheKey: `spellwake:normal:${GAME_ID}:${SEAT_ID}`,
};

describe("ai-worker-v2 contracts", () => {
  test("exports canonical protocol constants", () => {
    expect(AI_WORKER_PROTOCOL_VERSION).toBe("ai-worker-v2");
    expect(AI_WORKER_DECIDE_PATH).toBe("/v1/ai/decide");
    expect(AI_WORKER_PROBE_PATH).toBe("/v1/internal/ai/probe");
    expect(AI_WORKER_PROTOCOL_HEADER).toBe("X-Spellwake-Protocol");
    expect(AI_WORKER_GAME_SEAT_HEADER).toBe("X-Spellwake-Game-Seat");
  });

  test("accepts valid priority and required-decision requests", () => {
    const priority = aiWorkerDecisionRequestSchema.parse(VALID_DECISION_REQUEST);
    expect(priority.protocolVersion).toBe("ai-worker-v2");
    expect(priority.tier).toBe("normal");
    expect(priority.boundary).toBe("priority");

    const requiredDecision = aiWorkerDecisionRequestSchema.parse({
      ...VALID_DECISION_REQUEST,
      tier: "advanced",
      boundary: "required-decision",
      context: {
        attempt: 2,
        maxAttempts: 3,
        previousRejection: "illegal target e9",
        ownRecent: [],
      },
      promptCacheKey: undefined,
    });
    expect(requiredDecision.tier).toBe("advanced");
    expect(requiredDecision.boundary).toBe("required-decision");
    expect(requiredDecision.promptCacheKey).toBeUndefined();
  });

  test("rejects wrong protocol version, unknown fields, and invalid request invariants", () => {
    expect(
      aiWorkerDecisionRequestSchema.safeParse({
        ...VALID_DECISION_REQUEST,
        protocolVersion: "ai-worker-v1",
      }).success,
    ).toBe(false);

    expect(
      aiWorkerDecisionRequestSchema.safeParse({
        ...VALID_DECISION_REQUEST,
        extraSecret: "nope",
      }).success,
    ).toBe(false);

    expect(
      aiWorkerDecisionRequestSchema.safeParse({
        ...VALID_DECISION_REQUEST,
        prompt: {
          ...VALID_DECISION_REQUEST.prompt,
          unknownField: true,
        },
      }).success,
    ).toBe(false);

    expect(
      aiWorkerDecisionRequestSchema.safeParse({
        ...VALID_DECISION_REQUEST,
        basis: { ...VALID_BASIS, gameId: OTHER_GAME_ID },
      }).success,
    ).toBe(false);

    expect(
      aiWorkerDecisionRequestSchema.safeParse({
        ...VALID_DECISION_REQUEST,
        context: {
          attempt: 4,
          maxAttempts: 3,
          ownRecent: [],
        },
      }).success,
    ).toBe(false);

    expect(
      aiWorkerDecisionRequestSchema.safeParse({
        ...VALID_DECISION_REQUEST,
        seatId: "00000000-0000-0000-0000-000000000000",
      }).success,
    ).toBe(false);
  });

  test("accepts valid decision responses and rejects unknown fields or wrong version", () => {
    const full = aiWorkerDecisionResponseSchema.parse({
      protocolVersion: AI_WORKER_PROTOCOL_VERSION,
      plan: {
        kind: "play-land",
        source: "h1",
      },
      scheduling: {
        delegatePass: true,
        wake: ["own_main", "stack_changed"],
        maxSkips: 8,
      },
      telemetry: {
        model: "gpt-6.1-terra",
        effort: "medium",
        latencyMs: 412,
        inputTokens: 2100,
        outputTokens: 38,
        cachedInputTokens: 1850,
        workerIsolateId: "do-seat-4444-isolate-1",
      },
    });
    expect(full.scheduling?.delegatePass).toBe(true);
    expect(full.telemetry?.cachedInputTokens).toBe(1850);

    const minimal = aiWorkerDecisionResponseSchema.parse({
      protocolVersion: AI_WORKER_PROTOCOL_VERSION,
      plan: {
        action: { kind: "pass" },
        delegate_pass: true,
        wake: ["own_main"],
        max_skips: 4,
      },
    });
    expect(minimal.scheduling).toBeUndefined();
    expect(minimal.telemetry).toBeUndefined();

    expect(
      aiWorkerDecisionResponseSchema.safeParse({
        protocolVersion: "ai-worker-v99",
        plan: { kind: "pass" },
      }).success,
    ).toBe(false);

    expect(
      aiWorkerDecisionResponseSchema.safeParse({
        protocolVersion: AI_WORKER_PROTOCOL_VERSION,
        plan: { kind: "pass" },
        scheduling: { delegatePass: false, unexpected: 1 },
      }).success,
    ).toBe(false);

    expect(
      aiWorkerDecisionResponseSchema.safeParse({
        protocolVersion: AI_WORKER_PROTOCOL_VERSION,
        plan: { kind: "pass" },
        telemetry: { latencyMs: -5 },
      }).success,
    ).toBe(false);

    expect(
      aiWorkerDecisionResponseSchema.safeParse({
        protocolVersion: AI_WORKER_PROTOCOL_VERSION,
        plan: {},
      }).success,
    ).toBe(false);

    expect(
      aiWorkerDecisionResponseSchema.safeParse({
        protocolVersion: AI_WORKER_PROTOCOL_VERSION,
        plan: { kind: "" },
      }).success,
    ).toBe(false);

    // Explicit null on optional response fields aligns 1:1 with Rust serde Option<T>.
    const withNulls = aiWorkerDecisionResponseSchema.parse({
      protocolVersion: AI_WORKER_PROTOCOL_VERSION,
      plan: { kind: "pass" },
      scheduling: null,
      telemetry: {
        model: null,
        effort: null,
        latencyMs: null,
        inputTokens: null,
        outputTokens: null,
        cachedInputTokens: null,
        workerIsolateId: null,
      },
    });
    expect(withNulls.scheduling).toBeNull();
  });

  test("validates read-only dry-run probe request and response contracts", () => {
    const probeReq = aiWorkerProbeRequestSchema.parse({
      gameId: GAME_ID,
      seatId: SEAT_ID,
      basis: VALID_BASIS,
      candidates: [
        { kind: "play-land", source: "n1.aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa" },
        { kind: "pass" },
      ],
    });
    expect(probeReq.candidates).toHaveLength(2);

    const probeRes = aiWorkerProbeResponseSchema.parse({
      results: [
        { index: 0, legal: true },
        { index: 1, legal: false, reason: "must resolve required decision first" },
      ],
    });
    expect(probeRes.results[0]?.legal).toBe(true);
    expect(probeRes.results[1]?.reason).toBe(
      "must resolve required decision first",
    );

    expect(
      aiWorkerProbeRequestSchema.safeParse({
        gameId: GAME_ID,
        seatId: SEAT_ID,
        basis: VALID_BASIS,
        candidates: [],
      }).success,
    ).toBe(false);

    expect(
      aiWorkerProbeRequestSchema.safeParse({
        gameId: GAME_ID,
        seatId: SEAT_ID,
        basis: { ...VALID_BASIS, gameId: OTHER_GAME_ID },
        candidates: [{ kind: "pass" }],
      }).success,
    ).toBe(false);

    expect(
      aiWorkerProbeRequestSchema.safeParse({
        gameId: GAME_ID,
        seatId: SEAT_ID,
        basis: VALID_BASIS,
        candidates: [{ kind: "pass" }],
        custodySecret: "never-allowed",
      }).success,
    ).toBe(false);

    expect(
      aiWorkerProbeResponseSchema.safeParse({
        results: [{ index: 0, legal: true, extra: "nope" }],
      }).success,
    ).toBe(false);

    expect(
      aiWorkerProbeResponseSchema.safeParse({
        results: [{ index: 0, legal: true, reason: "" }],
      }).success,
    ).toBe(false);

    expect(
      aiWorkerProbeResponseSchema.safeParse({
        results: [{ index: 0, legal: true, reason: null }],
      }).success,
    ).toBe(true);
  });
});
