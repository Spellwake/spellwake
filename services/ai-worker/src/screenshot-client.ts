/**
 * Read-only player-perspective screenshot client calling
 * `POST {SPELLWAKE_API_URL}/v1/internal/ai/screenshot`.
 *
 * Strictly validates outbound request and inbound PNG response against
 * `@spellwake/application-contracts`. Never handles controller custody secrets.
 */
import {
  AI_WORKER_GAME_SEAT_HEADER,
  AI_WORKER_PROTOCOL_HEADER,
  AI_WORKER_PROTOCOL_VERSION,
  AI_WORKER_SCREENSHOT_PATH,
  aiWorkerScreenshotRequestSchema,
  aiWorkerScreenshotResponseSchema,
  type AiWorkerScreenshotRequest,
  type AiWorkerScreenshotResponse,
} from "../../../packages/application-contracts/src/ai-worker.ts";
import { parseValidatedBaseUrl, type Env } from "./cf-env.ts";

export interface ScreenshotClientOptions {
  fetchImpl?: typeof fetch;
}

export class ScreenshotClientError extends Error {
  readonly status: number;
  readonly code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.name = "ScreenshotClientError";
    this.status = status;
    this.code = code;
  }
}

/**
 * Request a strictly seat-scoped PNG screenshot of the AI's own perspective
 * (board, target seat board, overview, draft pack, limited deckbuild, or sideboard)
 * from the authoritative Rust backend.
 */
export async function capturePlayerScreenshot(
  request: AiWorkerScreenshotRequest,
  env: Env,
  options?: ScreenshotClientOptions,
): Promise<AiWorkerScreenshotResponse> {
  const parsedRequest = aiWorkerScreenshotRequestSchema.safeParse(request);
  if (!parsedRequest.success) {
    throw new ScreenshotClientError(
      400,
      "invalid_screenshot_request",
      "Screenshot request failed ai-worker-v2 schema validation",
    );
  }

  const rawApiUrl = env.SPELLWAKE_API_URL?.trim();
  if (!rawApiUrl) {
    throw new ScreenshotClientError(
      503,
      "missing_spellwake_api_url",
      "SPELLWAKE_API_URL is not configured",
    );
  }

  let baseUrl: string;
  try {
    baseUrl = parseValidatedBaseUrl(rawApiUrl, "SPELLWAKE_API_URL");
  } catch {
    throw new ScreenshotClientError(
      500,
      "invalid_spellwake_api_url",
      "SPELLWAKE_API_URL configuration is invalid",
    );
  }

  const validated = parsedRequest.data;
  const endpoint = `${baseUrl}${AI_WORKER_SCREENSHOT_PATH}`;
  const headers: Record<string, string> = {
    "Content-Type": "application/json",
    [AI_WORKER_PROTOCOL_HEADER]: AI_WORKER_PROTOCOL_VERSION,
  };
  if (validated.gameId) {
    headers[AI_WORKER_GAME_SEAT_HEADER] = `${validated.gameId}:${validated.seatId}`;
  }

  const token =
    env.SPELLWAKE_AI_PROBE_TOKEN?.trim() ||
    env.SPELLWAKE_AI_WORKER_TOKEN?.trim();
  if (token && token.length > 0) {
    headers.Authorization = `Bearer ${token}`;
  }

  const fetchImpl = options?.fetchImpl ?? fetch;
  let response: Response;
  try {
    response = await fetchImpl(endpoint, {
      method: "POST",
      headers,
      body: JSON.stringify(validated),
    });
  } catch {
    throw new ScreenshotClientError(
      502,
      "screenshot_transport_error",
      "Failed to reach Spellwake screenshot endpoint",
    );
  }

  if (!response.ok) {
    throw new ScreenshotClientError(
      response.status >= 500 ? 502 : response.status,
      "screenshot_http_error",
      `Spellwake screenshot endpoint returned HTTP ${response.status}`,
    );
  }

  let payload: unknown;
  try {
    payload = await response.json();
  } catch {
    throw new ScreenshotClientError(
      502,
      "malformed_screenshot_response",
      "Spellwake screenshot endpoint returned non-JSON response",
    );
  }

  const parsedResponse = aiWorkerScreenshotResponseSchema.safeParse(payload);
  if (!parsedResponse.success) {
    throw new ScreenshotClientError(
      502,
      "malformed_screenshot_response",
      "Spellwake screenshot response failed ai-worker-v2 schema validation",
    );
  }

  return parsedResponse.data;
}
