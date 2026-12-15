/**
 * Cloudflare Dynamic Worker entrypoint implementing the canonical `ai-worker-v2`
 * HTTP contract (`GET /health`, `POST /v1/ai/decide`).
 */
import {
  AI_WORKER_DECIDE_PATH,
  AI_WORKER_GAME_SEAT_HEADER,
  AI_WORKER_PROTOCOL_HEADER,
  AI_WORKER_PROTOCOL_VERSION,
  aiWorkerDecisionRequestSchema,
  aiWorkerDecisionResponseSchema,
  type AiWorkerDecisionResponse,
} from "../../../packages/application-contracts/src/ai-worker.ts";
import {
  verifyBearerAuth,
  type Env,
  type ExecutionContext,
} from "./cf-env.ts";
import { runCodeModeDecision } from "./code-mode.ts";
import { LlmClientError, decideWithLlm } from "./llm-client.ts";
import { SeatSessionDO } from "./session-do.ts";

export { SeatSessionDO };
export type { Env, ExecutionContext } from "./cf-env.ts";
export { probeCandidateActions, ProbeClientError } from "./probe-client.ts";
export {
  capturePlayerScreenshot,
  ScreenshotClientError,
} from "./screenshot-client.ts";
export {
  runCodeModeDecision,
  buildCodeModeEntryModule,
  SPELLWAKE_SDK_MODULE_SOURCE,
} from "./code-mode.ts";
export {
  decideWithLlm,
  invokeResponsesJson,
  derivePromptCacheKey,
  selectTierConfig,
  LlmClientError,
} from "./llm-client.ts";

export interface WorkerHandlerOptions {
  fetchImpl?: typeof fetch;
  now?: () => number;
}

const HEALTH_PATH = "/health";

function jsonResponse(body: unknown, status: number): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": "application/json",
      [AI_WORKER_PROTOCOL_HEADER]: AI_WORKER_PROTOCOL_VERSION,
    },
  });
}

export function createWorkerHandler(options?: WorkerHandlerOptions) {
  return {
    async fetch(
      request: Request,
      env: Env,
      _ctx?: ExecutionContext,
    ): Promise<Response> {
      const url = new URL(request.url);

      if (url.pathname === HEALTH_PATH) {
        if (request.method !== "GET") {
          return jsonResponse({ error: "method_not_allowed" }, 405);
        }
        return jsonResponse(
          { ok: true, protocolVersion: AI_WORKER_PROTOCOL_VERSION },
          200,
        );
      }

      if (url.pathname !== AI_WORKER_DECIDE_PATH) {
        return jsonResponse({ error: "not_found" }, 404);
      }

      if (request.method !== "POST") {
        return jsonResponse({ error: "method_not_allowed" }, 405);
      }

      if (!verifyBearerAuth(request, env.SPELLWAKE_AI_WORKER_TOKEN)) {
        return jsonResponse({ error: "unauthorized" }, 401);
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

      const decisionRequest = parsedRequest.data;
      const expectedGameSeat = `${decisionRequest.gameId}:${decisionRequest.seatId}`;
      const rawHeaderGameSeat = request.headers.get(AI_WORKER_GAME_SEAT_HEADER);

      if (
        rawHeaderGameSeat !== null &&
        rawHeaderGameSeat.trim() !== expectedGameSeat
      ) {
        return jsonResponse(
          {
            error: "game_seat_mismatch",
            message: `${AI_WORKER_GAME_SEAT_HEADER} does not match request gameId:seatId`,
          },
          400,
        );
      }

      const gameSeatKey = expectedGameSeat;

      if (env.SEAT_SESSIONS) {
        try {
          const doId = env.SEAT_SESSIONS.idFromName(gameSeatKey);
          const stub = env.SEAT_SESSIONS.get(doId);
          // Never forward Authorization header to the DO stub.
          const doResponse = await stub.fetch(
            new Request(`https://seat-session.internal${AI_WORKER_DECIDE_PATH}`, {
              method: "POST",
              headers: {
                "Content-Type": "application/json",
                [AI_WORKER_PROTOCOL_HEADER]: AI_WORKER_PROTOCOL_VERSION,
                [AI_WORKER_GAME_SEAT_HEADER]: gameSeatKey,
              },
              body: JSON.stringify(decisionRequest),
            }),
          );

          if (!doResponse.ok) {
            let errBody: unknown = { error: "seat_session_error" };
            try {
              const candidate = await doResponse.json();
              if (
                typeof candidate === "object" &&
                candidate !== null &&
                !Array.isArray(candidate) &&
                typeof (candidate as Record<string, unknown>).error === "string"
              ) {
                const record = candidate as Record<string, unknown>;
                errBody =
                  typeof record.message === "string"
                    ? { error: record.error, message: record.message }
                    : { error: record.error };
              }
            } catch {
              // Fall back to generic safe error payload.
            }
            return jsonResponse(errBody, doResponse.status);
          }

          let rawDoResponse: unknown;
          try {
            rawDoResponse = await doResponse.json();
          } catch {
            return jsonResponse(
              {
                error: "malformed_seat_session_response",
                message: "Seat session returned non-JSON response",
              },
              502,
            );
          }

          const validatedDoResponse =
            aiWorkerDecisionResponseSchema.safeParse(rawDoResponse);
          if (!validatedDoResponse.success) {
            return jsonResponse(
              {
                error: "malformed_seat_session_response",
                message:
                  "Seat session response failed ai-worker-v2 schema validation",
              },
              502,
            );
          }

          return jsonResponse(validatedDoResponse.data, 200);
        } catch {
          return jsonResponse(
            {
              error: "seat_session_unavailable",
              message: "Failed to invoke seat session Durable Object",
            },
            502,
          );
        }
      }

      try {
        const llmOptions: {
          fetchImpl?: typeof fetch;
          workerIsolateId: string;
          now?: () => number;
        } = {
          workerIsolateId: `worker-direct-${gameSeatKey}`,
        };
        if (options?.fetchImpl !== undefined) {
          llmOptions.fetchImpl = options.fetchImpl;
        }
        if (options?.now !== undefined) {
          llmOptions.now = options.now;
        }

        const useCodeMode =
          env.LOADER !== undefined &&
          env.AI_CODE_MODE?.trim().toLowerCase() !== "off";

        const llmOutput = useCodeMode
          ? await runCodeModeDecision(
              decisionRequest,
              env,
              env.LOADER!,
              llmOptions,
            )
          : await decideWithLlm(decisionRequest, env, llmOptions);
        const responsePayload: AiWorkerDecisionResponse = {
          protocolVersion: AI_WORKER_PROTOCOL_VERSION,
          plan: llmOutput.plan,
          telemetry: llmOutput.telemetry,
        };
        if (llmOutput.scheduling !== undefined) {
          responsePayload.scheduling = llmOutput.scheduling;
        }

        const validated = aiWorkerDecisionResponseSchema.parse(responsePayload);
        return jsonResponse(validated, 200);
      } catch (err) {
        if (err instanceof LlmClientError) {
          return jsonResponse(
            { error: err.code, message: err.message },
            err.status,
          );
        }
        return jsonResponse({ error: "internal_error" }, 500);
      }
    },
  };
}

export default createWorkerHandler();
