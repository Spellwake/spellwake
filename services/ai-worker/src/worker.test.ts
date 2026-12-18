import { describe, expect, test } from "bun:test";
import {
  AI_WORKER_DECIDE_PATH,
  AI_WORKER_GAME_SEAT_HEADER,
  AI_WORKER_PROBE_PATH,
  AI_WORKER_PROTOCOL_HEADER,
  AI_WORKER_PROTOCOL_VERSION,
  AI_WORKER_SCREENSHOT_PATH,
  aiWorkerDecisionResponseSchema,
  type AiWorkerDecisionRequest,
  type AiWorkerProbeRequest,
} from "../../../packages/application-contracts/src/ai-worker.ts";
import {
  constantTimeEqual,
  type DurableObjectId,
  type DurableObjectNamespace,
  type DurableObjectState,
  type DurableObjectStorage,
  type Env,
  type WorkerLoader,
  type WorkerLoaderCode,
} from "./cf-env.ts";
import { createWorkerHandler } from "./index.ts";
import {
  DEFAULT_OPENAI_OAUTH_TOKEN_URL,
  LlmClientError,
  parseChatGptAuthJson,
  parseResponsesSsePayload,
} from "./llm-client.ts";
import { probeCandidateActions, ProbeClientError } from "./probe-client.ts";
import { capturePlayerScreenshot } from "./screenshot-client.ts";
import { SeatSessionDO } from "./session-do.ts";

const GAME_ID = "11111111-1111-4111-8111-111111111111";
const OTHER_GAME_ID = "22222222-2222-4222-8222-222222222222";
const CONTEXT_ID = "33333333-3333-4333-8333-333333333333";
const SEAT_ID = "44444444-4444-4444-8444-444444444444";

const PRIORITY_SCHEMA = {
  type: "object",
  additionalProperties: false,
  required: ["action", "delegate_pass", "wake", "max_skips"],
  properties: {
    action: {
      type: "object",
      required: ["kind"],
      properties: {
        kind: { type: "string" },
        source: { type: "string" },
      },
    },
    delegate_pass: { type: "boolean" },
    wake: { type: "array", items: { type: "string" } },
    max_skips: { type: "integer", minimum: 0 },
  },
};

const REQUIRED_DECISION_SCHEMA = {
  type: "object",
  additionalProperties: false,
  required: ["action"],
  properties: {
    action: {
      type: "object",
      required: ["kind", "choice"],
      properties: {
        kind: { type: "string" },
        choice: { type: "string" },
      },
    },
  },
};

function makeDecisionRequest(
  overrides: Partial<AiWorkerDecisionRequest> = {},
): AiWorkerDecisionRequest {
  return {
    protocolVersion: AI_WORKER_PROTOCOL_VERSION,
    gameId: GAME_ID,
    seatId: SEAT_ID,
    tier: "normal",
    boundary: "priority",
    basis: {
      gameId: GAME_ID,
      contextId: CONTEXT_ID,
      epoch: "2",
      revision: "17",
    },
    prompt: {
      system: "You are a strong Magic: The Gathering player.",
      user: 'STATE:\n{"boundary":"priority","can_play_lands":["h1"]}',
      compactState: {
        boundary: "priority",
        can_play_lands: ["h1"],
        can_cast: [],
      },
    },
    responseSchema: PRIORITY_SCHEMA,
    context: {
      attempt: 1,
      maxAttempts: 3,
      previousRejection: null,
      ownRecent: ["play-land h1"],
    },
    promptCacheKey: `spellwake:normal:${GAME_ID}:${SEAT_ID}`,
    ...overrides,
  };
}

function makeDecideHttpRequest(
  body: unknown,
  headers: Record<string, string> = {},
): Request {
  return new Request(`https://ai.spellwake.workers.dev${AI_WORKER_DECIDE_PATH}`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      [AI_WORKER_PROTOCOL_HEADER]: AI_WORKER_PROTOCOL_VERSION,
      [AI_WORKER_GAME_SEAT_HEADER]: `${GAME_ID}:${SEAT_ID}`,
      ...headers,
    },
    body: typeof body === "string" ? body : JSON.stringify(body),
  });
}

function createInMemoryStorage(): DurableObjectStorage {
  const store = new Map<string, unknown>();
  return {
    async get<T = unknown>(key: string): Promise<T | undefined> {
      return store.get(key) as T | undefined;
    },
    async put<T = unknown>(key: string, value: T): Promise<void> {
      store.set(key, value);
    },
    async delete(key: string): Promise<boolean> {
      return store.delete(key);
    },
  };
}

function createMockDurableObjectNamespace(
  envForDo: Env,
  fetchImpl: typeof fetch,
): {
  namespace: DurableObjectNamespace;
  routedKeys: string[];
  forwardedHeaders: Headers[];
  instances: Map<string, SeatSessionDO>;
} {
  const routedKeys: string[] = [];
  const forwardedHeaders: Headers[] = [];
  const instances = new Map<string, SeatSessionDO>();

  const namespace: DurableObjectNamespace = {
    idFromName(name: string): DurableObjectId {
      routedKeys.push(name);
      return {
        name,
        toString: () => name,
      };
    },
    idFromString(id: string): DurableObjectId {
      return { toString: () => id };
    },
    newUniqueId(): DurableObjectId {
      return { toString: () => "unique-id" };
    },
    get(id: DurableObjectId) {
      const key = id.toString();
      let instance = instances.get(key);
      if (!instance) {
        const state: DurableObjectState = {
          id,
          storage: createInMemoryStorage(),
        };
        instance = new SeatSessionDO(state, envForDo, { fetchImpl });
        instances.set(key, instance);
      }
      return {
        id,
        async fetch(
          input: RequestInfo | URL,
          init?: RequestInit,
        ): Promise<Response> {
          const req =
            input instanceof Request ? input : new Request(input, init);
          forwardedHeaders.push(new Headers(req.headers));
          return instance.fetch(req);
        },
      };
    },
  };

  return { namespace, routedKeys, forwardedHeaders, instances };
}

describe("spellwake ai-worker (ai-worker-v2)", () => {
  test("GET /health returns ok + protocolVersion and rejects non-GET / unknown routes", async () => {
    const worker = createWorkerHandler();
    const res = await worker.fetch(
      new Request("https://ai.spellwake.workers.dev/health", { method: "GET" }),
      {},
    );
    expect(res.status).toBe(200);
    expect(res.headers.get(AI_WORKER_PROTOCOL_HEADER)).toBe(
      AI_WORKER_PROTOCOL_VERSION,
    );
    expect(await res.json()).toEqual({
      ok: true,
      protocolVersion: AI_WORKER_PROTOCOL_VERSION,
    });

    const badMethod = await worker.fetch(
      new Request("https://ai.spellwake.workers.dev/health", { method: "POST" }),
      {},
    );
    expect(badMethod.status).toBe(405);

    const notFound = await worker.fetch(
      new Request("https://ai.spellwake.workers.dev/unknown", { method: "GET" }),
      {},
    );
    expect(notFound.status).toBe(404);
  });

  test("enforces constant-time bearer auth when SPELLWAKE_AI_WORKER_TOKEN is set", async () => {
    expect(constantTimeEqual("secret-token", "secret-token")).toBe(true);
    expect(constantTimeEqual("secret-token", "secret-tokeN")).toBe(false);
    expect(constantTimeEqual("secret-token", "short")).toBe(false);

    let upstreamCalled = false;
    const mockFetch = (async () => {
      upstreamCalled = true;
      return new Response(
        JSON.stringify({
          output_text: JSON.stringify({
            action: { kind: "pass" },
            delegate_pass: false,
            wake: [],
            max_skips: 0,
          }),
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      );
    }) as unknown as typeof fetch;

    const worker = createWorkerHandler({ fetchImpl: mockFetch });
    const env: Env = {
      SPELLWAKE_AI_WORKER_TOKEN: "super-secret-worker-token-123",
      OPENAI_API_KEY: "sk-test-key",
    };

    const missingAuth = await worker.fetch(
      makeDecideHttpRequest(makeDecisionRequest()),
      env,
    );
    expect(missingAuth.status).toBe(401);
    expect(upstreamCalled).toBe(false);

    const wrongScheme = await worker.fetch(
      makeDecideHttpRequest(makeDecisionRequest(), {
        Authorization: "Basic super-secret-worker-token-123",
      }),
      env,
    );
    expect(wrongScheme.status).toBe(401);

    const wrongToken = await worker.fetch(
      makeDecideHttpRequest(makeDecisionRequest(), {
        Authorization: "Bearer super-secret-worker-token-999",
      }),
      env,
    );
    expect(wrongToken.status).toBe(401);
    const wrongBody = await wrongToken.text();
    expect(wrongBody).not.toContain("super-secret-worker-token-123");
    expect(upstreamCalled).toBe(false);

    const validAuth = await worker.fetch(
      makeDecideHttpRequest(makeDecisionRequest(), {
        Authorization: "Bearer super-secret-worker-token-123",
      }),
      env,
    );
    expect(validAuth.status).toBe(200);
    expect(upstreamCalled).toBe(true);

    // Empty or whitespace-only configured token must fail closed (401).
    const emptyConfigured = await worker.fetch(
      makeDecideHttpRequest(makeDecisionRequest(), {
        Authorization: "Bearer anything",
      }),
      { SPELLWAKE_AI_WORKER_TOKEN: "", OPENAI_API_KEY: "sk-test-key" },
    );
    expect(emptyConfigured.status).toBe(401);

    const whitespaceConfigured = await worker.fetch(
      makeDecideHttpRequest(makeDecisionRequest(), {
        Authorization: "Bearer    ",
      }),
      { SPELLWAKE_AI_WORKER_TOKEN: "   ", OPENAI_API_KEY: "sk-test-key" },
    );
    expect(whitespaceConfigured.status).toBe(401);
  });

  test("rejects missing/wrong protocol header, unknown fields, wrong version, and invalid invariants", async () => {
    const worker = createWorkerHandler();
    const env: Env = { OPENAI_API_KEY: "sk-test-key" };

    // Wrong protocol header
    const badHeaderReq = new Request(
      `https://ai.spellwake.workers.dev${AI_WORKER_DECIDE_PATH}`,
      {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          [AI_WORKER_PROTOCOL_HEADER]: "ai-worker-v1",
        },
        body: JSON.stringify(makeDecisionRequest()),
      },
    );
    expect((await worker.fetch(badHeaderReq, env)).status).toBe(400);

    // Invalid JSON
    expect(
      (await worker.fetch(makeDecideHttpRequest("{not-json"), env)).status,
    ).toBe(400);

    // Wrong protocolVersion in body
    expect(
      (
        await worker.fetch(
          makeDecideHttpRequest({
            ...makeDecisionRequest(),
            protocolVersion: "ai-worker-v1",
          }),
          env,
        )
      ).status,
    ).toBe(400);

    // Unknown field (e.g., leaked custody secret)
    expect(
      (
        await worker.fetch(
          makeDecideHttpRequest({
            ...makeDecisionRequest(),
            custodySecret: "never-allowed",
          }),
          env,
        )
      ).status,
    ).toBe(400);

    // Mismatched basis.gameId
    const baseReq = makeDecisionRequest();
    expect(
      (
        await worker.fetch(
          makeDecideHttpRequest({
            ...baseReq,
            basis: { ...baseReq.basis, gameId: OTHER_GAME_ID },
          }),
          env,
        )
      ).status,
    ).toBe(400);

    // Mismatched X-Spellwake-Game-Seat header
    expect(
      (
        await worker.fetch(
          makeDecideHttpRequest(baseReq, {
            [AI_WORKER_GAME_SEAT_HEADER]: `${OTHER_GAME_ID}:${SEAT_ID}`,
          }),
          env,
        )
      ).status,
    ).toBe(400);

    // Empty/whitespace X-Spellwake-Game-Seat header must fail closed (400)
    expect(
      (
        await worker.fetch(
          makeDecideHttpRequest(baseReq, {
            [AI_WORKER_GAME_SEAT_HEADER]: "   ",
          }),
          env,
        )
      ).status,
    ).toBe(400);
  });

  test("priority + required-decision round-trips with mocked OpenAI Responses API and scheduling triggers", async () => {
    const capturedCalls: Array<{
      url: string;
      auth: string | null;
      body: Record<string, unknown>;
    }> = [];

    let callIndex = 0;
    const mockFetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input.toString();
      const headers = new Headers(init?.headers);
      const body = JSON.parse(String(init?.body ?? "{}")) as Record<
        string,
        unknown
      >;
      capturedCalls.push({
        url,
        auth: headers.get("Authorization"),
        body,
      });

      callIndex += 1;
      if (callIndex === 1) {
        // Priority boundary with scheduling pass delegation + wake triggers
        return new Response(
          JSON.stringify({
            model: "gpt-6.1-terra",
            output_text: JSON.stringify({
              action: { kind: "play-land", source: "h1" },
              delegate_pass: true,
              wake: ["own_main", "stack_changed"],
              max_skips: 6,
            }),
            usage: {
              input_tokens: 2100,
              output_tokens: 42,
              input_tokens_details: { cached_tokens: 1850 },
            },
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }

      // Required-decision boundary using Responses API `output[]` with leading reasoning item
      return new Response(
        JSON.stringify({
          model: "gpt-6.3-astra",
          output: [
            {
              type: "reasoning",
              content: [
                {
                  type: "reasoning_text",
                  text: "Let me evaluate mode-1 versus mode-2.",
                },
              ],
            },
            {
              type: "message",
              content: [
                {
                  type: "output_text",
                  text: JSON.stringify({
                    action: { kind: "choose-mode", choice: "mode-1" },
                  }),
                },
              ],
            },
          ],
          usage: {
            input_tokens: 3400,
            output_tokens: 28,
            input_tokens_details: { cached_tokens: 2900 },
          },
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      );
    }) as unknown as typeof fetch;

    let clock = 1000;
    const worker = createWorkerHandler({
      fetchImpl: mockFetch,
      now: () => {
        clock += 125;
        return clock;
      },
    });
    const env: Env = {
      OPENAI_API_KEY: "sk-live-secret",
      OPENAI_BASE_URL: "https://api.openai.com/v1/",
    };

    // 1. Priority boundary (normal tier)
    const priorityReq = makeDecisionRequest({
      tier: "normal",
      boundary: "priority",
      promptCacheKey: undefined,
    });
    const priorityRes = await worker.fetch(
      makeDecideHttpRequest(priorityReq),
      env,
    );
    expect(priorityRes.status).toBe(200);
    expect(priorityRes.headers.get(AI_WORKER_PROTOCOL_HEADER)).toBe(
      AI_WORKER_PROTOCOL_VERSION,
    );
    const priorityJson = aiWorkerDecisionResponseSchema.parse(
      await priorityRes.json(),
    );
    expect(priorityJson.plan).toEqual({
      action: { kind: "play-land", source: "h1" },
      delegate_pass: true,
      wake: ["own_main", "stack_changed"],
      max_skips: 6,
    });
    expect(priorityJson.scheduling).toEqual({
      delegatePass: true,
      wake: ["own_main", "stack_changed"],
      maxSkips: 6,
    });
    expect(priorityJson.telemetry).toEqual({
      model: "gpt-6.1-terra",
      effort: "medium",
      latencyMs: 125,
      inputTokens: 2100,
      outputTokens: 42,
      cachedInputTokens: 1850,
      workerIsolateId: `worker-direct-${GAME_ID}:${SEAT_ID}`,
    });

    // Verify OpenAI Responses payload for priority call
    expect(capturedCalls[0]?.url).toBe("https://api.openai.com/v1/responses");
    expect(capturedCalls[0]?.auth).toBe("Bearer sk-live-secret");
    expect(capturedCalls[0]?.body.model).toBe("gpt-6.1-terra");
    expect(capturedCalls[0]?.body.reasoning).toEqual({ effort: "medium" });
    expect(capturedCalls[0]?.body.prompt_cache_key).toBe(
      `${GAME_ID}:${SEAT_ID}:normal`,
    );
    expect(capturedCalls[0]?.body.text).toEqual({
      format: {
        type: "json_schema",
        name: "spellwake_compact_reply",
        strict: true,
        schema: PRIORITY_SCHEMA,
      },
    });

    // 2. Required-decision boundary (advanced tier, explicit cache key)
    const requiredReq = makeDecisionRequest({
      tier: "advanced",
      boundary: "required-decision",
      responseSchema: REQUIRED_DECISION_SCHEMA,
      context: {
        attempt: 2,
        maxAttempts: 3,
        previousRejection: "invalid mode",
        ownRecent: [],
      },
      promptCacheKey: `custom-cache:${GAME_ID}:${SEAT_ID}`,
    });
    const requiredRes = await worker.fetch(
      makeDecideHttpRequest(requiredReq),
      env,
    );
    expect(requiredRes.status).toBe(200);
    const requiredJson = aiWorkerDecisionResponseSchema.parse(
      await requiredRes.json(),
    );
    expect(requiredJson.plan).toEqual({
      action: { kind: "choose-mode", choice: "mode-1" },
    });
    expect(requiredJson.scheduling).toBeUndefined();
    expect(requiredJson.telemetry?.model).toBe("gpt-6.3-astra");
    expect(requiredJson.telemetry?.effort).toBe("xhigh");
    expect(requiredJson.telemetry?.cachedInputTokens).toBe(2900);

    expect(capturedCalls[1]?.body.model).toBe("gpt-6.3-astra");
    expect(capturedCalls[1]?.body.reasoning).toEqual({ effort: "xhigh" });
    expect(capturedCalls[1]?.body.prompt_cache_key).toBe(
      `custom-cache:${GAME_ID}:${SEAT_ID}`,
    );
    expect(capturedCalls[1]?.body.text).toEqual({
      format: {
        type: "json_schema",
        name: "spellwake_compact_reply",
        strict: true,
        schema: REQUIRED_DECISION_SCHEMA,
      },
    });
  });

  test("routes POST /v1/ai/decide to SeatSessionDO by X-Spellwake-Game-Seat and preserves isolate affinity", async () => {
    const seenCacheKeys: string[] = [];
    const mockOpenAiFetch = (async (
      _input: RequestInfo | URL,
      init?: RequestInit,
    ) => {
      const body = JSON.parse(String(init?.body ?? "{}")) as Record<
        string,
        unknown
      >;
      seenCacheKeys.push(String(body.prompt_cache_key ?? ""));
      return new Response(
        JSON.stringify({
          model: "gpt-6.1-terra",
          output_text: JSON.stringify({
            action: { kind: "pass" },
            delegate_pass: true,
            wake: ["combat_attackers"],
            max_skips: 3,
          }),
          usage: {
            input_tokens: 900,
            output_tokens: 18,
            input_tokens_details: { cached_tokens: 800 },
          },
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      );
    }) as unknown as typeof fetch;

    const doEnv: Env = {
      OPENAI_API_KEY: "sk-do-test",
    };
    const { namespace, routedKeys, forwardedHeaders, instances } =
      createMockDurableObjectNamespace(doEnv, mockOpenAiFetch);

    const worker = createWorkerHandler();
    const env: Env = {
      SPELLWAKE_AI_WORKER_TOKEN: "worker-bearer-secret",
      SEAT_SESSIONS: namespace,
    };

    // Turn 1 with explicit cache key
    const res1 = await worker.fetch(
      makeDecideHttpRequest(
        makeDecisionRequest({ promptCacheKey: "sticky-seat-key-1" }),
        { Authorization: "Bearer worker-bearer-secret" },
      ),
      env,
    );
    expect(res1.status).toBe(200);
    const body1 = aiWorkerDecisionResponseSchema.parse(await res1.json());
    expect(body1.telemetry?.workerIsolateId).toBe(
      `do-seat-${GAME_ID}:${SEAT_ID}`,
    );
    expect(body1.scheduling).toEqual({
      delegatePass: true,
      wake: ["combat_attackers"],
      maxSkips: 3,
    });

    // Turn 2 without promptCacheKey should reuse sticky key from SeatSessionDO
    const res2 = await worker.fetch(
      makeDecideHttpRequest(
        makeDecisionRequest({ promptCacheKey: undefined }),
        { Authorization: "Bearer worker-bearer-secret" },
      ),
      env,
    );
    expect(res2.status).toBe(200);

    expect(routedKeys).toEqual([
      `${GAME_ID}:${SEAT_ID}`,
      `${GAME_ID}:${SEAT_ID}`,
    ]);
    // Authorization header must NOT be forwarded into the DO stub.
    expect(forwardedHeaders[0]?.get("Authorization")).toBeNull();
    expect(seenCacheKeys).toEqual(["sticky-seat-key-1", "sticky-seat-key-1"]);

    const session = instances.get(`${GAME_ID}:${SEAT_ID}`);
    expect(session?.getSessionSnapshot()).toEqual({
      isolateId: `do-seat-${GAME_ID}:${SEAT_ID}`,
      turnCount: 2,
      lastPromptCacheKey: "sticky-seat-key-1",
    });
  });

  test("SeatSessionDO invokes sandboxed LOADER Dynamic Worker isolate when configured", async () => {
    let capturedCode: WorkerLoaderCode | undefined;
    const mockLoader: WorkerLoader = {
      get(_id, getCode) {
        const codeOrPromise = getCode();
        if (!(codeOrPromise instanceof Promise)) {
          capturedCode = codeOrPromise;
        }
        return {
          getEntrypoint() {
            return {
              async fetch(): Promise<Response> {
                return new Response(
                  JSON.stringify({
                    protocolVersion: AI_WORKER_PROTOCOL_VERSION,
                    plan: { kind: "pass" },
                    scheduling: {
                      delegatePass: true,
                      wake: ["own_main"],
                      maxSkips: 5,
                    },
                  }),
                  {
                    status: 200,
                    headers: { "Content-Type": "application/json" },
                  },
                );
              },
            };
          },
        };
      },
    };

    const doState: DurableObjectState = {
      id: { toString: () => `${GAME_ID}:${SEAT_ID}` },
      storage: createInMemoryStorage(),
    };
    const seatDo = new SeatSessionDO(doState, {
      LOADER: mockLoader,
      AI_STRATEGY_ISOLATE_MODULE: "export default { fetch() {} };",
    });

    const res = await seatDo.fetch(
      makeDecideHttpRequest(makeDecisionRequest()),
    );
    expect(res.status).toBe(200);
    const parsed = aiWorkerDecisionResponseSchema.parse(await res.json());
    expect(parsed.plan).toEqual({ kind: "pass" });
    expect(parsed.scheduling?.delegatePass).toBe(true);
    expect(parsed.telemetry?.workerIsolateId).toBe(
      `do-seat-${GAME_ID}:${SEAT_ID}`,
    );
    expect(capturedCode?.globalOutbound).toBeNull();

    // Throwing LOADER maps cleanly to 502 strategy_isolate_error
    const throwingLoader: WorkerLoader = {
      get() {
        throw new Error("isolate failed to boot");
      },
    };
    const failingDo = new SeatSessionDO(doState, {
      LOADER: throwingLoader,
      AI_STRATEGY_ISOLATE_MODULE: "export default { fetch() {} };",
    });
    const failedRes = await failingDo.fetch(
      makeDecideHttpRequest(makeDecisionRequest()),
    );
    expect(failedRes.status).toBe(502);
    expect(await failedRes.json()).toEqual({
      error: "strategy_isolate_error",
      message: "Failed to invoke Dynamic Worker strategy isolate",
    });
  });

  test("maps non-retryable upstream 4xx to HTTP 422 without leaking secrets", async () => {
    const mockFetch = (async () =>
      new Response(JSON.stringify({ error: { message: "bad schema" } }), {
        status: 400,
        headers: { "Content-Type": "application/json" },
      })) as unknown as typeof fetch;

    const worker = createWorkerHandler({ fetchImpl: mockFetch });
    const res = await worker.fetch(makeDecideHttpRequest(makeDecisionRequest()), {
      OPENAI_API_KEY: "sk-never-leak-me",
    });
    expect(res.status).toBe(422);
    const bodyText = await res.text();
    expect(bodyText).not.toContain("sk-never-leak-me");
    expect(bodyText).not.toContain("bad schema");
  });

  test("probe-client performs validated read-only dry-run round-trip and fails closed on invalid inputs", async () => {
    const capturedProbeRequests: Array<{
      url: string;
      headers: Headers;
      body: Record<string, unknown>;
    }> = [];

    const mockFetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      capturedProbeRequests.push({
        url: typeof input === "string" ? input : input.toString(),
        headers: new Headers(init?.headers),
        body: JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>,
      });
      return new Response(
        JSON.stringify({
          results: [
            { index: 0, legal: true },
            {
              index: 1,
              legal: false,
              reason: "must resolve required decision first",
            },
          ],
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      );
    }) as unknown as typeof fetch;

    const env: Env = {
      SPELLWAKE_API_URL: "https://api.spellwake.example/",
      SPELLWAKE_AI_PROBE_TOKEN: "probe-token-abc",
    };

    const probeReq: AiWorkerProbeRequest = {
      gameId: GAME_ID,
      seatId: SEAT_ID,
      basis: {
        gameId: GAME_ID,
        contextId: CONTEXT_ID,
        epoch: "2",
        revision: "17",
      },
      candidates: [
        {
          kind: "play-land",
          source: "n1.aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
        },
        { kind: "pass" },
      ],
    };

    const probeRes = await probeCandidateActions(probeReq, env, {
      fetchImpl: mockFetch,
    });
    expect(probeRes.results).toEqual([
      { index: 0, legal: true },
      {
        index: 1,
        legal: false,
        reason: "must resolve required decision first",
      },
    ]);
    expect(capturedProbeRequests[0]?.url).toBe(
      `https://api.spellwake.example${AI_WORKER_PROBE_PATH}`,
    );
    expect(
      capturedProbeRequests[0]?.headers.get(AI_WORKER_PROTOCOL_HEADER),
    ).toBe(AI_WORKER_PROTOCOL_VERSION);
    expect(
      capturedProbeRequests[0]?.headers.get(AI_WORKER_GAME_SEAT_HEADER),
    ).toBe(`${GAME_ID}:${SEAT_ID}`);
    expect(capturedProbeRequests[0]?.headers.get("Authorization")).toBe(
      "Bearer probe-token-abc",
    );

    // Rejects unknown fields (such as custodySecret) before touching network.
    const countBefore = capturedProbeRequests.length;
    await expect(
      probeCandidateActions(
        {
          ...probeReq,
          custodySecret: "forbidden",
        } as unknown as AiWorkerProbeRequest,
        env,
        { fetchImpl: mockFetch },
      ),
    ).rejects.toThrow(ProbeClientError);
    expect(capturedProbeRequests.length).toBe(countBefore);

    // Fails closed on malformed probe response.
    const badFetch = (async () =>
      new Response(
        JSON.stringify({
          results: [{ index: 0, legal: true, extra: "nope" }],
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      )) as unknown as typeof fetch;

    await expect(
      probeCandidateActions(probeReq, env, { fetchImpl: badFetch }),
    ).rejects.toThrow(ProbeClientError);
  });
});

describe("ChatGPT OAuth mode (SPELLWAKE_AI_CHATGPT_AUTH_JSON)", () => {
  test("parses raw JSON and base64-encoded auth.json and rejects invalid payloads", () => {
    const raw = JSON.stringify({
      auth_mode: "chatgpt",
      tokens: {
        access_token: "oauth-access-1",
        refresh_token: "oauth-refresh-1",
        account_id: "acct-123",
        id_token: "header.payload.sig",
      },
    });
    const parsedRaw = parseChatGptAuthJson(raw);
    expect(parsedRaw).toEqual({
      accessToken: "oauth-access-1",
      refreshToken: "oauth-refresh-1",
      accountId: "acct-123",
      idToken: "header.payload.sig",
    });

    const parsedB64 = parseChatGptAuthJson(btoa(raw));
    expect(parsedB64).toEqual(parsedRaw);

    expect(() => parseChatGptAuthJson("")).toThrow(LlmClientError);
    expect(() => parseChatGptAuthJson("not-json-or-base64!!!")).toThrow(
      LlmClientError,
    );
    expect(() => parseChatGptAuthJson(JSON.stringify({ tokens: {} }))).toThrow(
      LlmClientError,
    );
  });

  test("routes to chatgpt.com Codex responses with SSE parsing and prefers OAuth over OPENAI_API_KEY", async () => {
    const capturedCalls: Array<{
      url: string;
      headers: Headers;
      body: Record<string, unknown>;
    }> = [];

    const sseBody = [
      `event: response.created\ndata: ${JSON.stringify({ type: "response.created", response: { id: "resp_1" } })}`,
      `event: response.output_text.delta\ndata: ${JSON.stringify({ type: "response.output_text.delta", delta: '{"action":{"kind":"pass"}}' })}`,
      `event: response.completed\ndata: ${JSON.stringify({
        type: "response.completed",
        response: {
          id: "resp_1",
          model: "gpt-6.1-terra",
          output: [
            {
              type: "message",
              role: "assistant",
              content: [
                {
                  type: "output_text",
                  text: JSON.stringify({
                    action: { kind: "play-land", source: "h1" },
                    delegate_pass: false,
                    wake: ["opponent_cast_or_activate"],
                    max_skips: 0,
                  }),
                },
              ],
            },
          ],
          usage: {
            input_tokens: 90,
            output_tokens: 24,
            input_tokens_details: { cached_tokens: 40 },
          },
        },
      })}`,
      "",
    ].join("\r\n\r\n");

    const mockFetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      capturedCalls.push({
        url: typeof input === "string" ? input : input.toString(),
        headers: new Headers(init?.headers),
        body: JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>,
      });
      return new Response(sseBody, {
        status: 200,
        headers: { "Content-Type": "text/event-stream; charset=utf-8" },
      });
    }) as unknown as typeof fetch;

    const worker = createWorkerHandler();
    const doEnv: Env = {
      SPELLWAKE_AI_WORKER_TOKEN: "worker-secret",
      SPELLWAKE_AI_CHATGPT_AUTH_JSON: JSON.stringify({
        auth_mode: "chatgpt",
        tokens: {
          access_token: "oauth-token-abc",
          refresh_token: "oauth-refresh-abc",
          account_id: "acct-xyz",
        },
      }),
      OPENAI_API_KEY: "sk-should-not-be-used",
    };
    const { namespace } = createMockDurableObjectNamespace(doEnv, mockFetch);
    const env: Env = {
      ...doEnv,
      SEAT_SESSIONS: namespace,
    };

    const res = await worker.fetch(
      makeDecideHttpRequest(makeDecisionRequest(), {
        Authorization: "Bearer worker-secret",
      }),
      env,
    );
    expect(res.status).toBe(200);
    const parsed = aiWorkerDecisionResponseSchema.parse(await res.json());
    expect(parsed.plan).toEqual({
      action: { kind: "play-land", source: "h1" },
      delegate_pass: false,
      wake: ["opponent_cast_or_activate"],
      max_skips: 0,
    });
    expect(parsed.telemetry?.model).toBe("gpt-6.1-terra");
    expect(parsed.telemetry?.inputTokens).toBe(90);
    expect(parsed.telemetry?.cachedInputTokens).toBe(40);
    expect(parsed.telemetry?.outputTokens).toBe(24);

    expect(capturedCalls).toHaveLength(1);
    expect(capturedCalls[0]?.url).toBe(
      "https://chatgpt.com/backend-api/codex/responses",
    );
    expect(capturedCalls[0]?.headers.get("Authorization")).toBe(
      "Bearer oauth-token-abc",
    );
    expect(capturedCalls[0]?.headers.get("chatgpt-account-id")).toBe("acct-xyz");
    expect(capturedCalls[0]?.body.instructions).toBe(
      "You are a strong Magic: The Gathering player.",
    );
    expect(capturedCalls[0]?.body.store).toBe(false);
    expect(capturedCalls[0]?.body.stream).toBe(true);
  });

  test("refreshes expired ChatGPT OAuth token on 401 and persists refreshed token in SeatSessionDO", async () => {
    const seenUrls: string[] = [];
    const seenAuthHeaders: string[] = [];

    const mockFetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input.toString();
      const headers = new Headers(init?.headers);
      seenUrls.push(url);
      if (url === DEFAULT_OPENAI_OAUTH_TOKEN_URL) {
        return new Response(
          JSON.stringify({
            access_token: "oauth-token-refreshed",
            refresh_token: "oauth-refresh-2",
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }

      const authHeader = headers.get("Authorization") ?? "";
      seenAuthHeaders.push(authHeader);
      if (authHeader === "Bearer oauth-token-expired") {
        return new Response(JSON.stringify({ error: "token_expired" }), {
          status: 401,
          headers: { "Content-Type": "application/json" },
        });
      }

      const sse = `event: response.completed\ndata: ${JSON.stringify({
        type: "response.completed",
        response: {
          model: "gpt-6.1-terra",
          output: [
            {
              type: "message",
              role: "assistant",
              content: [
                {
                  type: "output_text",
                  text: JSON.stringify({
                    action: { kind: "pass" },
                    delegate_pass: false,
                    wake: [],
                    max_skips: 0,
                  }),
                },
              ],
            },
          ],
          usage: { input_tokens: 12, output_tokens: 8 },
        },
      })}\n\n`;
      return new Response(sse, {
        status: 200,
        headers: { "Content-Type": "text/event-stream" },
      });
    }) as unknown as typeof fetch;

    const worker = createWorkerHandler();
    const doEnv: Env = {
      SPELLWAKE_AI_CHATGPT_AUTH_JSON: JSON.stringify({
        auth_mode: "chatgpt",
        tokens: {
          access_token: "oauth-token-expired",
          refresh_token: "oauth-refresh-1",
          account_id: "acct-refresh",
        },
      }),
    };
    const { namespace } = createMockDurableObjectNamespace(doEnv, mockFetch);
    const env: Env = {
      ...doEnv,
      SEAT_SESSIONS: namespace,
    };

    // Turn 1: hits 401 -> refreshes -> succeeds with refreshed token.
    const res1 = await worker.fetch(
      makeDecideHttpRequest(makeDecisionRequest()),
      env,
    );
    expect(res1.status).toBe(200);

    // Turn 2: reuses persisted refreshed token from DO storage without hitting 401 again.
    const res2 = await worker.fetch(
      makeDecideHttpRequest(makeDecisionRequest()),
      env,
    );
    expect(res2.status).toBe(200);

    expect(
      seenUrls.filter((u) => u === DEFAULT_OPENAI_OAUTH_TOKEN_URL),
    ).toHaveLength(1);
    expect(seenAuthHeaders).toEqual([
      "Bearer oauth-token-expired",
      "Bearer oauth-token-refreshed",
      "Bearer oauth-token-refreshed",
    ]);

    // Turn 3: rotating SPELLWAKE_AI_CHATGPT_AUTH_JSON invalidates cached DO tokens.
    doEnv.SPELLWAKE_AI_CHATGPT_AUTH_JSON = JSON.stringify({
      auth_mode: "chatgpt",
      tokens: {
        access_token: "oauth-token-rotated",
        refresh_token: "oauth-refresh-rotated",
        account_id: "acct-refresh",
      },
    });
    const res3 = await worker.fetch(
      makeDecideHttpRequest(makeDecisionRequest()),
      {
        ...doEnv,
        SEAT_SESSIONS: namespace,
      },
    );
    expect(res3.status).toBe(200);
    expect(seenAuthHeaders[3]).toBe("Bearer oauth-token-rotated");
  });

  test("parseResponsesSsePayload surfaces response.failed as LlmClientError", () => {
    const failedSse = `event: response.failed\ndata: ${JSON.stringify({
      type: "response.failed",
      response: { error: { message: "upstream boom" } },
    })}\n\n`;
    expect(() => parseResponsesSsePayload(failedSse)).toThrow(LlmClientError);
  });

  test("Dynamic Worker Code Mode runs sandboxed JS calling spellwake.probe + spellwake.screenshot and feeds PNG input_image to next LLM turn", async () => {
    const TARGET_OPP_SEAT = "55555555-5555-4555-8555-555555555555";
    const FAKE_PNG_B64 =
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    const capturedLlmBodies: Array<Record<string, unknown>> = [];
    const seenBridgeUrls: string[] = [];
    let llmCallCount = 0;

    const mockFetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input.toString();
      seenBridgeUrls.push(url);

      if (url.endsWith(AI_WORKER_PROBE_PATH)) {
        return new Response(
          JSON.stringify({
            results: [{ index: 0, legal: true }],
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }

      if (url.endsWith(AI_WORKER_SCREENSHOT_PATH)) {
        const body = JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>;
        expect(body.view).toBe("seat");
        expect(body.targetSeatId).toBe(TARGET_OPP_SEAT);
        return new Response(
          JSON.stringify({
            protocolVersion: AI_WORKER_PROTOCOL_VERSION,
            mimeType: "image/png",
            width: 960,
            height: 600,
            view: "seat",
            viewerSeatId: SEAT_ID,
            targetSeatId: TARGET_OPP_SEAT,
            imageBase64: FAKE_PNG_B64,
            caption: "OPPONENT BOARD: TURN 4 | MAIN 1",
          }),
          {
            status: 200,
            headers: {
              "Content-Type": "application/json",
              [AI_WORKER_PROTOCOL_HEADER]: AI_WORKER_PROTOCOL_VERSION,
            },
          },
        );
      }

      // Upstream OpenAI Responses API calls
      llmCallCount += 1;
      const body = JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>;
      capturedLlmBodies.push(body);

      if (llmCallCount === 1) {
        return new Response(
          JSON.stringify({
            model: "gpt-6.3-astra",
            usage: { input_tokens: 120, output_tokens: 45 },
            output_text: JSON.stringify({
              mode: "code",
              code: `
                const state = spellwake.getState();
                const probe = await spellwake.probe([{ kind: "pass" }]);
                const shot = await spellwake.screenshot({
                  view: "seat",
                  targetSeatId: "${TARGET_OPP_SEAT}",
                });
                console.log("captured", shot.imageId);
                return { boundary: state.boundary, legal0: probe.results[0].legal, shotCaption: shot.caption };
              `,
              decisionJson: null,
            }),
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }

      return new Response(
        JSON.stringify({
          model: "gpt-6.3-astra",
          usage: { input_tokens: 260, output_tokens: 30 },
          output_text: JSON.stringify({
            mode: "decision",
            code: null,
            decisionJson: JSON.stringify({
              action: { kind: "pass" },
              delegate_pass: false,
              wake: [],
              max_skips: 0,
            }),
          }),
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      );
    }) as unknown as typeof fetch;

    const loaderConfigs: WorkerLoaderCode[] = [];
    const executingLoader: WorkerLoader = {
      get(_id, getCode) {
        const code = getCode() as WorkerLoaderCode;
        loaderConfigs.push(code);
        return {
          getEntrypoint() {
            return {
              async fetch(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
                const req = input instanceof Request ? input : new Request(input, init);
                const sdkSrc = (code.modules["spellwake-sdk.js"] ?? "").replace(
                  /^export\s+/m,
                  "",
                );
                const entrySrc = (code.modules["entry.js"] ?? "")
                  .replace(/^import\s+\{[^}]+\}\s+from\s+["']\.\/spellwake-sdk\.js["'];\s*/m, "")
                  .replace(/export\s+default\s+/m, "return ");
                const modFactory = new Function(`${sdkSrc}\n${entrySrc}`);
                const mod = modFactory() as {
                  fetch: (r: Request, e: Record<string, unknown>) => Promise<Response>;
                };
                return mod.fetch(req, code.env ?? {});
              },
            };
          },
        };
      },
    };

    const worker = createWorkerHandler({ fetchImpl: mockFetch });
    const env: Env = {
      LOADER: executingLoader,
      OPENAI_API_KEY: "sk-test-code-mode",
      SPELLWAKE_API_URL: "https://api.spellwake.test",
      SPELLWAKE_AI_PROBE_TOKEN: "probe-secret-token",
    };

    const res = await worker.fetch(
      makeDecideHttpRequest(makeDecisionRequest({ tier: "advanced" })),
      env,
    );
    expect(res.status).toBe(200);
    const body = aiWorkerDecisionResponseSchema.parse(await res.json());

    // Verify sandboxed Dynamic Worker isolation (zero outbound internet, scoped bridge only)
    expect(loaderConfigs).toHaveLength(1);
    expect(loaderConfigs[0]?.globalOutbound).toBeNull();
    expect(Object.keys(loaderConfigs[0]?.env ?? {})).toEqual(["SPELLWAKE_BRIDGE"]);

    // Verify both probe and screenshot endpoints were hit via SPELLWAKE_BRIDGE
    expect(seenBridgeUrls.some((u) => u.endsWith(AI_WORKER_PROBE_PATH))).toBe(true);
    expect(seenBridgeUrls.some((u) => u.endsWith(AI_WORKER_SCREENSHOT_PATH))).toBe(true);

    // Verify turn 2 LLM input included the PNG as a multimodal input_image block
    expect(capturedLlmBodies).toHaveLength(2);
    const turn2Input = capturedLlmBodies[1]?.input as Array<{
      role: string;
      content: Array<{ type: string; image_url?: string }>;
    }>;
    const imagePart = turn2Input
      .flatMap((m) => m.content)
      .find((p) => p.type === "input_image");
    expect(imagePart?.image_url).toBe(`data:image/png;base64,${FAKE_PNG_B64}`);

    // Verify Code Mode telemetry counters
    expect(body.telemetry?.codeModeUsed).toBe(true);
    expect(body.telemetry?.codeExecutions).toBe(1);
    expect(body.telemetry?.screenshotsTaken).toBe(1);
    expect(body.telemetry?.probeCalls).toBe(1);
  });

  test("Dynamic Worker Code Mode supports draft-pick, limited-deckbuild, and sideboard boundaries", async () => {
    const executingLoader: WorkerLoader = {
      get(_id, getCode) {
        const code = getCode() as WorkerLoaderCode;
        return {
          getEntrypoint() {
            return {
              async fetch(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
                const req = input instanceof Request ? input : new Request(input, init);
                const sdkSrc = (code.modules["spellwake-sdk.js"] ?? "").replace(
                  /^export\s+/m,
                  "",
                );
                const entrySrc = (code.modules["entry.js"] ?? "")
                  .replace(/^import\s+\{[^}]+\}\s+from\s+["']\.\/spellwake-sdk\.js["'];\s*/m, "")
                  .replace(/export\s+default\s+/m, "return ");
                const mod = new Function(`${sdkSrc}\n${entrySrc}`)() as {
                  fetch: (r: Request, e: Record<string, unknown>) => Promise<Response>;
                };
                return mod.fetch(req, code.env ?? {});
              },
            };
          },
        };
      },
    };

    const mockFetch = (async () =>
      new Response(
        JSON.stringify({
          model: "gpt-6.3-astra",
          output_text: JSON.stringify({
            mode: "code",
            code: `
              const st = spellwake.getState();
              if (st.boundary === "draft-pick") {
                const bolts = spellwake.inspectCard("lightning");
                return { finalDecision: { pickItemIds: [bolts[0].id] } };
              }
              if (st.boundary === "limited-deckbuild") {
                const check = spellwake.validateDeck({
                  mainboard: Array.from({ length: 23 }, (_, i) => ({ cardName: "Card " + i, quantity: 1 })),
                  basics: { Mountain: 9, Forest: 8 },
                  minDeckSize: 40,
                });
                if (!check.valid) throw new Error(check.errors.join("; "));
                return {
                  finalDecision: {
                    mainboard: [{ cardName: "Lightning Bolt", quantity: 23 }],
                    sideboard: [],
                    basics: { Mountain: 9, Forest: 8 },
                  },
                };
              }
              return { finalDecision: { keepDeck: true, mainboard: [], sideboard: [] } };
            `,
            decisionJson: null,
          }),
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      )) as unknown as typeof fetch;

    const worker = createWorkerHandler({ fetchImpl: mockFetch });
    const env: Env = {
      LOADER: executingLoader,
      OPENAI_API_KEY: "sk-test-limited",
    };

    // 1. Draft pick boundary
    const draftRes = await worker.fetch(
      makeDecideHttpRequest(
        makeDecisionRequest({
          boundary: "draft-pick",
          prompt: {
            system: "Draft AI",
            user: "Pick 1 card",
            compactState: {
              boundary: "draft-pick",
              pack: [{ id: "item-bolt-1", name: "Lightning Bolt", manaCost: "{R}" }],
              pool: [],
            },
          },
          responseSchema: { type: "object", properties: { pickItemIds: { type: "array" } } },
        }),
      ),
      env,
    );
    expect(draftRes.status).toBe(200);
    const draftParsed = aiWorkerDecisionResponseSchema.parse(await draftRes.json());
    expect(draftParsed.plan.pickItemIds).toEqual(["item-bolt-1"]);

    // 2. Limited deckbuild boundary
    const deckRes = await worker.fetch(
      makeDecideHttpRequest(
        makeDecisionRequest({
          boundary: "limited-deckbuild",
          prompt: {
            system: "Deckbuild AI",
            user: "Build 40-card deck",
            compactState: { boundary: "limited-deckbuild", pool: [] },
          },
          responseSchema: { type: "object", properties: { mainboard: { type: "array" } } },
        }),
      ),
      env,
    );
    expect(deckRes.status).toBe(200);
    const deckParsed = aiWorkerDecisionResponseSchema.parse(await deckRes.json());
    expect(Array.isArray(deckParsed.plan.mainboard)).toBe(true);

    // 3. Sideboard boundary
    const sbRes = await worker.fetch(
      makeDecideHttpRequest(
        makeDecisionRequest({
          boundary: "sideboard",
          prompt: {
            system: "Sideboard AI",
            user: "Sideboard for game 2",
            compactState: { boundary: "sideboard", mainboard: [], sideboard: [] },
          },
          responseSchema: { type: "object", properties: { keepDeck: { type: "boolean" } } },
        }),
      ),
      env,
    );
    expect(sbRes.status).toBe(200);
    const sbParsed = aiWorkerDecisionResponseSchema.parse(await sbRes.json());
    expect(sbParsed.plan.keepDeck).toBe(true);
  });

  test("capturePlayerScreenshot validates schema and sends Bearer + protocol headers", async () => {
    const FAKE_PNG_B64 =
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
    let seenHeaders: Headers | null = null;
    const mockFetch = (async (_input: RequestInfo | URL, init?: RequestInit) => {
      seenHeaders = new Headers(init?.headers);
      return new Response(
        JSON.stringify({
          protocolVersion: AI_WORKER_PROTOCOL_VERSION,
          mimeType: "image/png",
          width: 720,
          height: 480,
          view: "draft",
          viewerSeatId: SEAT_ID,
          imageBase64: FAKE_PNG_B64,
          caption: "SPELLWAKE DRAFT | PACK 1 PICK 1",
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      );
    }) as unknown as typeof fetch;

    const shot = await capturePlayerScreenshot(
      { seatId: SEAT_ID, view: "draft", width: 720, height: 480 },
      {
        SPELLWAKE_API_URL: "https://api.spellwake.test",
        SPELLWAKE_AI_PROBE_TOKEN: "secret-shot-token",
      },
      { fetchImpl: mockFetch },
    );

    expect(shot.mimeType).toBe("image/png");
    expect(shot.width).toBe(720);
    expect(seenHeaders!.get("Authorization")).toBe("Bearer secret-shot-token");
    expect(seenHeaders!.get(AI_WORKER_PROTOCOL_HEADER)).toBe(AI_WORKER_PROTOCOL_VERSION);
  });

  test("Code Mode uses output_text for assistant history and unique isolate keys across revision=0 drafts", async () => {
    const seenIsolateKeys: string[] = [];
    const seenLlmBodies: Array<Record<string, unknown>> = [];
    let callIdx = 0;

    const trackingLoader: WorkerLoader = {
      get(key, factory) {
        seenIsolateKeys.push(key);
        return {
          getEntrypoint() {
            return {
              async fetch() {
                const def = await factory();
                return new Response(
                  JSON.stringify({ ok: true, result: { keyLen: def.mainModule.length }, logs: [] }),
                  { status: 200, headers: { "Content-Type": "application/json" } },
                );
              },
            };
          },
        };
      },
    };

    const mockFetch = (async (_input: RequestInfo | URL, init?: RequestInit) => {
      const body = JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>;
      seenLlmBodies.push(body);
      callIdx += 1;
      if (callIdx === 1) {
        return new Response(
          JSON.stringify({
            output_text: JSON.stringify({
              mode: "code",
              code: "return { pick: 1 };",
              decisionJson: null,
            }),
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (callIdx === 2) {
        return new Response(
          JSON.stringify({
            output_text: JSON.stringify({
              mode: "decision",
              code: null,
              decisionJson: JSON.stringify({ pickItemIds: ["item-1"], burnItemId: null }),
            }),
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      if (callIdx === 3) {
        return new Response(
          JSON.stringify({
            output_text: JSON.stringify({
              mode: "code",
              code: "return { pick: 2 };",
              decisionJson: null,
            }),
          }),
          { status: 200, headers: { "Content-Type": "application/json" } },
        );
      }
      return new Response(
        JSON.stringify({
          output_text: JSON.stringify({
            mode: "decision",
            code: null,
            decisionJson: JSON.stringify({ pickItemIds: ["item-2"], burnItemId: null }),
          }),
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      );
    }) as unknown as typeof fetch;

    const worker = createWorkerHandler({ fetchImpl: mockFetch });
    const env: Env = {
      LOADER: trackingLoader,
      OPENAI_API_KEY: "sk-test-coderegress",
    };

    const makeZeroRevDraft = () =>
      makeDecideHttpRequest(
        makeDecisionRequest({
          boundary: "draft-pick",
          basis: { gameId: GAME_ID, contextId: GAME_ID, epoch: "0", revision: "0" },
          responseSchema: { type: "object", properties: { pickItemIds: { type: "array" } } },
        }),
      );

    const r1 = await worker.fetch(makeZeroRevDraft(), env);
    expect(r1.status).toBe(200);
    const r2 = await worker.fetch(makeZeroRevDraft(), env);
    expect(r2.status).toBe(200);

    // Assistant turn in second LLM call MUST use output_text (OpenAI Responses API requirement)
    const secondInput = seenLlmBodies[1]?.input as Array<{
      role: string;
      content: Array<{ type: string }>;
    }>;
    const assistantMsg = secondInput.find((m) => m.role === "assistant");
    expect(assistantMsg?.content[0]?.type).toBe("output_text");

    // Distinct code snippets at basis.revision=0 MUST produce distinct isolate keys
    expect(seenIsolateKeys.length).toBe(2);
    expect(seenIsolateKeys[0]).not.toBe(seenIsolateKeys[1]);
  });

  test("Dynamic Worker Code Mode SDK provides calcCombat, getManaOpen, getDeckRemaining, and routes Gemini models", async () => {
    const executingLoader: WorkerLoader = {
      get(_id, getCode) {
        const code = getCode() as WorkerLoaderCode;
        return {
          getEntrypoint() {
            return {
              async fetch(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
                const req = input instanceof Request ? input : new Request(input, init);
                const sdkSrc = (code.modules["spellwake-sdk.js"] ?? "").replace(
                  /^export\s+/m,
                  "",
                );
                const entrySrc = (code.modules["entry.js"] ?? "")
                  .replace(/^import\s+\{[^}]+\}\s+from\s+["']\.\/spellwake-sdk\.js["'];\s*/m, "")
                  .replace(/export\s+default\s+/m, "return ");
                const mod = new Function(`${sdkSrc}\n${entrySrc}`)() as {
                  fetch: (r: Request, e: Record<string, unknown>) => Promise<Response>;
                };
                return mod.fetch(req, code.env ?? {});
              },
            };
          },
        };
      },
    };

    const capturedUrls: string[] = [];
    const capturedBodies: Array<Record<string, unknown>> = [];
    const mockFetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
      capturedUrls.push(url);
      if (typeof init?.body === "string") {
        capturedBodies.push(JSON.parse(init.body) as Record<string, unknown>);
      }
      return new Response(
        JSON.stringify({
          candidates: [
            {
              content: {
                parts: [
                  {
                    text: JSON.stringify({
                      mode: "code",
                      code: `
                        const combat = spellwake.calcCombat([
                          { attacker: "b1", blockers: ["e1"] },
                          { attacker: "b2", blockers: ["e2"] },
                        ]);
                        const mana = spellwake.getManaOpen();
                        const deck = spellwake.getDeckRemaining();
                        if (combat.damageToDefender !== 4) throw new Error("expected 4 trample/deathtouch damage, got " + combat.damageToDefender);
                        if (!combat.deadBlockers.includes("e1")) throw new Error("expected e1 to die to deathtouch");
                        if (combat.illegalBlocks.length !== 1) throw new Error("expected flying illegal block warning");
                        if (mana.opponents.opp.untapped_lands !== 2) throw new Error("missing opp mana open");
                        if (deck["Lightning Bolt"] !== 3) throw new Error("missing deck remaining");
                        return {
                          finalDecision: {
                            action: { kind: "pass" },
                            delegate_pass: true,
                            wake: ["opponent_cast", "opponent_end_step"],
                            max_skips: 8,
                          },
                        };
                      `,
                      decisionJson: null,
                    }),
                  },
                ],
              },
            },
          ],
          usageMetadata: {
            promptTokenCount: 420,
            candidatesTokenCount: 95,
            cachedContentTokenCount: 200,
          },
        }),
        { status: 200, headers: { "Content-Type": "application/json" } },
      );
    }) as unknown as typeof fetch;

    const worker = createWorkerHandler({ fetchImpl: mockFetch });
    const env: Env = {
      LOADER: executingLoader,
      GEMINI_API_KEY: "test-gemini-key",
    };

    const res = await worker.fetch(
      makeDecideHttpRequest(
        makeDecisionRequest({
          modelOverride: "gemini-4-neon",
          effortOverride: "high",
          prompt: {
            system: "Compact MTG guide",
            user: "STATE:{}",
            compactState: {
              boundary: "priority",
              mana_available: { red: 2 },
              opp_mana_open: { opp: { untapped_lands: 2, total: 2 } },
              own_library_remaining: { "Lightning Bolt": 3, Mountain: 14 },
              your_board: [
                { id: "b1", card: "Glissa", pt: "5/5", kw: ["deathtouch", "trample", "first strike"] },
                { id: "b2", card: "Wind Drake", pt: "2/2", kw: ["flying"] },
              ],
              opp_board: [
                { id: "e1", card: "Baloth", pt: "4/5", kw: [] },
                { id: "e2", card: "Bear", pt: "2/2", kw: [] },
              ],
            },
          },
        }),
      ),
      env,
    );

    expect(res.status).toBe(200);
    const body = aiWorkerDecisionResponseSchema.parse(await res.json());
    expect(body.plan.action).toEqual({ kind: "pass" });
    expect(body.scheduling?.wake).toEqual(["opponent_cast", "opponent_end_step"]);
    expect(body.telemetry?.model).toBe("gemini-4-neon");
    expect(body.telemetry?.effort).toBe("high");
    expect(body.telemetry?.codeModeUsed).toBe(true);
    expect(body.telemetry?.codeExecutions).toBe(1);
    expect(capturedUrls[0]).toContain("/models/gemini-4-neon:generateContent");
    const genCfg = capturedBodies[0]?.generationConfig as {
      thinkingConfig?: { thinkingLevel?: string };
    };
    expect(genCfg?.thinkingConfig?.thinkingLevel).toBe("HIGH");
  });
});
