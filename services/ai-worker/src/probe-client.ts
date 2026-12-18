/**
 * Read-only dry-run probe client calling `POST {SPELLWAKE_API_URL}/v1/internal/ai/probe`.
 * Validates both outbound request and inbound response strictly against
 * `@spellwake/application-contracts` and never touches controller custody secrets.
 */
import {
  AI_WORKER_GAME_SEAT_HEADER,
  AI_WORKER_PROBE_PATH,
  AI_WORKER_PROTOCOL_HEADER,
  AI_WORKER_PROTOCOL_VERSION,
  aiWorkerProbeRequestSchema,
  aiWorkerProbeResponseSchema,
  type AiWorkerProbeRequest,
  type AiWorkerProbeResponse,
} from "../../../packages/application-contracts/src/ai-worker.ts";
import { parseValidatedBaseUrl, type Env } from "./cf-env.ts";

export interface ProbeClientOptions {
  fetchImpl?: typeof fetch;
}

export class ProbeClientError extends Error {
  readonly status: number;
  readonly code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.name = "ProbeClientError";
    this.status = status;
    this.code = code;
  }
}

/**
 * Dry-run candidate `PlayerAction`s against the authoritative Rust rules engine
 * without mutating game state or handling custody secrets.
 */
export async function probeCandidateActions(
  request: AiWorkerProbeRequest,
  env: Env,
  options?: ProbeClientOptions,
): Promise<AiWorkerProbeResponse> {
  const parsedRequest = aiWorkerProbeRequestSchema.safeParse(request);
  if (!parsedRequest.success) {
    throw new ProbeClientError(
      400,
      "invalid_probe_request",
      "Probe request failed ai-worker-v2 schema validation",
    );
  }

  const rawApiUrl = env.SPELLWAKE_API_URL?.trim();
  if (!rawApiUrl) {
    throw new ProbeClientError(
      503,
      "missing_spellwake_api_url",
      "SPELLWAKE_API_URL is not configured",
    );
  }

  let baseUrl: string;
  try {
    baseUrl = parseValidatedBaseUrl(rawApiUrl, "SPELLWAKE_API_URL");
  } catch {
    throw new ProbeClientError(
      500,
      "invalid_spellwake_api_url",
      "SPELLWAKE_API_URL configuration is invalid",
    );
  }

  const validated = parsedRequest.data;
  const endpoint = `${baseUrl}${AI_WORKER_PROBE_PATH}`;
  const headers: Record<string, string> = {
    "Content-Type": "application/json",
    [AI_WORKER_PROTOCOL_HEADER]: AI_WORKER_PROTOCOL_VERSION,
    [AI_WORKER_GAME_SEAT_HEADER]: `${validated.gameId}:${validated.seatId}`,
  };

  const probeToken =
    env.SPELLWAKE_AI_PROBE_TOKEN?.trim() ||
    env.SPELLWAKE_AI_WORKER_TOKEN?.trim();
  if (probeToken && probeToken.length > 0) {
    headers.Authorization = `Bearer ${probeToken}`;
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
    throw new ProbeClientError(
      502,
      "probe_transport_error",
      "Failed to reach Spellwake probe endpoint",
    );
  }

  if (!response.ok) {
    throw new ProbeClientError(
      response.status >= 500 ? 502 : response.status,
      "probe_http_error",
      `Spellwake probe endpoint returned HTTP ${response.status}`,
    );
  }

  let payload: unknown;
  try {
    payload = await response.json();
  } catch {
    throw new ProbeClientError(
      502,
      "malformed_probe_response",
      "Spellwake probe endpoint returned non-JSON response",
    );
  }

  const parsedResponse = aiWorkerProbeResponseSchema.safeParse(payload);
  if (!parsedResponse.success) {
    throw new ProbeClientError(
      502,
      "malformed_probe_response",
      "Spellwake probe response failed ai-worker-v2 schema validation",
    );
  }

  return parsedResponse.data;
}
