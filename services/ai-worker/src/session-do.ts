/**
 * Per-`(gameId, seatId)` Durable Object preserving isolate affinity, turn
 * count, and prompt-cache key locality across priority and required-decision
 * boundaries.
 */
import {
  AI_WORKER_DECIDE_PATH,
  AI_WORKER_GAME_SEAT_HEADER,
  AI_WORKER_PROTOCOL_HEADER,
  AI_WORKER_PROTOCOL_VERSION,
  aiWorkerDecisionRequestSchema,
  aiWorkerDecisionResponseSchema,
  type AiWorkerDecisionRequest,
  type AiWorkerDecisionResponse,
} from "../../../packages/application-contracts/src/ai-worker.ts";
import type { DurableObjectState, Env } from "./cf-env.ts";
import { runCodeModeDecision } from "./code-mode.ts";
import {
  LlmClientError,
  decideWithLlm,
  derivePromptCacheKey,
  type ChatGptOAuthTokens,
  type LlmClientOptions,
} from "./llm-client.ts";

export interface SeatSessionSnapshot {
  isolateId: string;
  turnCount: number;
  lastPromptCacheKey: string | null;
}

export interface SeatSessionOptions {
  fetchImpl?: typeof fetch;
  now?: () => number;
}

const SESSION_META_KEY = "seat_session_meta_v1";
const SESSION_NOTES_KEY = "seat_session_notes_v1";
const OAUTH_TOKENS_KEY = "chatgpt_oauth_tokens_v1";
const MAX_SESSION_NOTES_JSON_CHARS = 8_192;

interface PersistedSessionMeta {
  turnCount: number;
  lastPromptCacheKey: string | null;
}

function jsonResponse(body: unknown, status: number): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": "application/json",
      [AI_WORKER_PROTOCOL_HEADER]: AI_WORKER_PROTOCOL_VERSION,
    },
  });
}

export class SeatSessionDO {
  private readonly state: DurableObjectState;
  private readonly env: Env;
  private readonly fetchImpl: typeof fetch | undefined;
  private readonly now: (() => number) | undefined;
  private readonly isolateId: string;
  private hydratePromise: Promise<void> | null = null;
  private turnCount = 0;
  private lastPromptCacheKey: string | null = null;
  private sessionNotes: Record<string, unknown> = {};
  private cachedOAuthTokens: ChatGptOAuthTokens | null | undefined = undefined;
  private persistMetaChain: Promise<void> = Promise.resolve();

  constructor(
    state: DurableObjectState,
    env: Env,
    options?: SeatSessionOptions,
  ) {
    this.state = state;
    this.env = env;
    this.fetchImpl = options?.fetchImpl;
    this.now = options?.now;
    this.isolateId = `do-seat-${state.id.toString()}`;
  }

  getSessionSnapshot(): SeatSessionSnapshot {
    return {
      isolateId: this.isolateId,
      turnCount: this.turnCount,
      lastPromptCacheKey: this.lastPromptCacheKey,
    };
  }

  private hydrateIfNeeded(): Promise<void> {
    if (this.hydratePromise !== null) {
      return this.hydratePromise;
    }
    this.hydratePromise = (async () => {
      try {
        const saved =
          await this.state.storage.get<PersistedSessionMeta>(SESSION_META_KEY);
        if (
          saved &&
          typeof saved.turnCount === "number" &&
          Number.isFinite(saved.turnCount) &&
          saved.turnCount >= 0
        ) {
          this.turnCount = Math.trunc(saved.turnCount);
        }
        if (
          saved &&
          typeof saved.lastPromptCacheKey === "string" &&
          saved.lastPromptCacheKey.trim().length > 0
        ) {
          this.lastPromptCacheKey = saved.lastPromptCacheKey.trim();
        }
        const savedNotes =
          await this.state.storage.get<Record<string, unknown>>(SESSION_NOTES_KEY);
        if (
          savedNotes &&
          typeof savedNotes === "object" &&
          !Array.isArray(savedNotes)
        ) {
          this.sessionNotes = savedNotes;
        }
      } catch {
        // Non-fatal: continue with fresh in-memory session counters.
      }
    })();
    return this.hydratePromise;
  }

  private schedulePersistMeta(): Promise<void> {
    this.persistMetaChain = this.persistMetaChain
      .then(async () => {
        const meta: PersistedSessionMeta = {
          turnCount: this.turnCount,
          lastPromptCacheKey: this.lastPromptCacheKey,
        };
        await this.state.storage.put(SESSION_META_KEY, meta);
      })
      .catch(() => {
        // Non-fatal: isolate remains functional even if storage write fails.
      });
    return this.persistMetaChain;
  }

  private async saveSessionNotes(
    nextNotes: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const serialized = JSON.stringify(nextNotes);
    if (serialized.length > MAX_SESSION_NOTES_JSON_CHARS) {
      throw new Error(
        `Session notes exceed ${MAX_SESSION_NOTES_JSON_CHARS} byte limit`,
      );
    }
    const parsed = JSON.parse(serialized) as Record<string, unknown>;
    this.sessionNotes = parsed;
    try {
      await this.state.storage.put(SESSION_NOTES_KEY, parsed);
    } catch {
      // Keep in-memory copy even if DO storage write fails transiently.
    }
    return parsed;
  }

  private async tryStrategyIsolate(
    request: AiWorkerDecisionRequest,
  ): Promise<AiWorkerDecisionResponse | null> {
    const loader = this.env.LOADER;
    const strategyModule = this.env.AI_STRATEGY_ISOLATE_MODULE?.trim();
    if (!loader || !strategyModule) {
      return null;
    }

    const isolateKey = `spellwake-seat:${request.gameId}:${request.seatId}:${request.tier}`;
    let isolateResponse: Response;
    try {
      const stub = loader.get(isolateKey, () => ({
        compatibilityDate: "2026-01-01",
        mainModule: "strategy.js",
        modules: {
          "strategy.js": strategyModule,
        },
        // Sandboxed strategy isolate: zero outbound network access and no secrets.
        globalOutbound: null,
      }));

      const entrypoint = stub.getEntrypoint();
      isolateResponse = await entrypoint.fetch(
        new Request(`https://isolate.internal${AI_WORKER_DECIDE_PATH}`, {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            [AI_WORKER_PROTOCOL_HEADER]: AI_WORKER_PROTOCOL_VERSION,
            [AI_WORKER_GAME_SEAT_HEADER]: `${request.gameId}:${request.seatId}`,
          },
          body: JSON.stringify(request),
        }),
      );
    } catch {
      throw new LlmClientError(
        502,
        "strategy_isolate_error",
        "Failed to invoke Dynamic Worker strategy isolate",
        false,
      );
    }

    if (!isolateResponse.ok) {
      throw new LlmClientError(
        502,
        "strategy_isolate_error",
        "Dynamic Worker strategy isolate returned an error",
        false,
      );
    }

    let raw: unknown;
    try {
      raw = await isolateResponse.json();
    } catch {
      throw new LlmClientError(
        502,
        "strategy_isolate_malformed",
        "Dynamic Worker strategy isolate returned non-JSON payload",
        false,
      );
    }

    const parsed = aiWorkerDecisionResponseSchema.safeParse(raw);
    if (!parsed.success) {
      throw new LlmClientError(
        502,
        "strategy_isolate_malformed",
        "Dynamic Worker strategy isolate response failed ai-worker-v2 schema",
        false,
      );
    }

    const validated = parsed.data;
    return {
      ...validated,
      telemetry: {
        ...(validated.telemetry ?? {}),
        workerIsolateId:
          validated.telemetry?.workerIsolateId ?? this.isolateId,
      },
    };
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname !== AI_WORKER_DECIDE_PATH) {
      return jsonResponse({ error: "not_found" }, 404);
    }
    if (request.method !== "POST") {
      return jsonResponse({ error: "method_not_allowed" }, 405);
    }

    const protocolHeader = request.headers.get(AI_WORKER_PROTOCOL_HEADER);
    if (protocolHeader !== AI_WORKER_PROTOCOL_VERSION) {
      return jsonResponse(
        {
          error: "invalid_protocol_header",
          message: `Expected ${AI_WORKER_PROTOCOL_HEADER}: ${AI_WORKER_PROTOCOL_VERSION}`,
        },
        400,
      );
    }

    let rawBody: unknown;
    try {
      rawBody = await request.json();
    } catch {
      return jsonResponse(
        { error: "invalid_json", message: "Request body must be valid JSON" },
        400,
      );
    }

    const parsedRequest = aiWorkerDecisionRequestSchema.safeParse(rawBody);
    if (!parsedRequest.success) {
      return jsonResponse(
        {
          error: "invalid_request",
          message: "Request body failed ai-worker-v2 schema validation",
        },
        400,
      );
    }

    await this.hydrateIfNeeded();

    const decisionRequest = parsedRequest.data;
    const stickyCacheKey =
      decisionRequest.promptCacheKey?.trim() ||
      this.lastPromptCacheKey ||
      derivePromptCacheKey(decisionRequest);

    this.turnCount += 1;
    this.lastPromptCacheKey = stickyCacheKey;
    const persistPromise = this.schedulePersistMeta();
    if (typeof this.state.waitUntil === "function") {
      this.state.waitUntil(persistPromise);
    } else {
      await persistPromise;
    }

    const effectiveRequest: AiWorkerDecisionRequest = {
      ...decisionRequest,
      promptCacheKey: stickyCacheKey,
    };

    try {
      const isolateDecision = await this.tryStrategyIsolate(effectiveRequest);
      if (isolateDecision !== null) {
        const validatedIsolate =
          aiWorkerDecisionResponseSchema.parse(isolateDecision);
        return jsonResponse(validatedIsolate, 200);
      }

      const llmOptions: LlmClientOptions = {
        workerIsolateId: this.isolateId,
        oauthTokenStore: {
          load: async () => {
            if (this.cachedOAuthTokens !== undefined) {
              return this.cachedOAuthTokens;
            }
            const saved =
              await this.state.storage.get<ChatGptOAuthTokens>(OAUTH_TOKENS_KEY);
            this.cachedOAuthTokens = saved ?? null;
            return this.cachedOAuthTokens;
          },
          save: async (tokens: ChatGptOAuthTokens) => {
            this.cachedOAuthTokens = tokens;
            // Always await OAuth refresh writes so rotated single-use refresh tokens
            // are never lost on DO eviction.
            await this.state.storage.put(OAUTH_TOKENS_KEY, tokens);
          },
        },
      };
      if (this.fetchImpl !== undefined) {
        llmOptions.fetchImpl = this.fetchImpl;
      }
      if (this.now !== undefined) {
        llmOptions.now = this.now;
      }

      const useCodeMode =
        this.env.LOADER !== undefined &&
        this.env.AI_CODE_MODE?.trim().toLowerCase() !== "off";

      const llmOutput = useCodeMode
        ? await runCodeModeDecision(
            effectiveRequest,
            this.env,
            this.env.LOADER!,
            llmOptions,
            {
              getNotes: () => ({ ...this.sessionNotes }),
              setNotes: (notes) => this.saveSessionNotes(notes),
            },
          )
        : await decideWithLlm(effectiveRequest, this.env, llmOptions);

      const responsePayload: AiWorkerDecisionResponse = {
        protocolVersion: AI_WORKER_PROTOCOL_VERSION,
        plan: llmOutput.plan,
        telemetry: llmOutput.telemetry,
      };
      if (llmOutput.scheduling !== undefined) {
        responsePayload.scheduling = llmOutput.scheduling;
      }

      const validatedResponse =
        aiWorkerDecisionResponseSchema.parse(responsePayload);
      return jsonResponse(validatedResponse, 200);
    } catch (err) {
      if (err instanceof LlmClientError) {
        return jsonResponse(
          { error: err.code, message: err.message },
          err.status,
        );
      }
      return jsonResponse({ error: "internal_error" }, 500);
    }
  }
}
