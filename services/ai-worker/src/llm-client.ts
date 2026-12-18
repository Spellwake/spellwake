/**
 * Zero-dependency `fetch`-based LLM Responses API client for the canonical
 * `ai-worker-v2` decision protocol.
 *
 * Supports two upstream authentication modes:
 * 1. ChatGPT OAuth (`SPELLWAKE_AI_CHATGPT_AUTH_JSON`, raw JSON or base64 of
 *    Codex `auth.json`) against `https://chatgpt.com/backend-api/codex/responses`
 *    (SSE streaming `response.completed` + automatic OAuth refresh on 401).
 * 2. Direct OpenAI API key (`OPENAI_API_KEY`) against `/v1/responses`.
 */
import {
  aiWorkerSchedulingSchema,
  type AiWorkerDecisionRequest,
  type AiWorkerScheduling,
  type AiWorkerTelemetry,
  type AiWorkerTier,
} from "../../../packages/application-contracts/src/ai-worker.ts";
import { parseValidatedBaseUrl, type Env } from "./cf-env.ts";

export const DEFAULT_OPENAI_BASE_URL = "https://api.openai.com/v1";
export const DEFAULT_GEMINI_BASE_URL =
  "https://generativelanguage.googleapis.com/v1beta";
export const DEFAULT_CHATGPT_CODEX_BASE_URL =
  "https://chatgpt.com/backend-api/codex";
export const DEFAULT_OPENAI_OAUTH_TOKEN_URL =
  "https://auth.openai.com/oauth/token";
const DEFAULT_CODEX_OAUTH_CLIENT_ID = "app_EMoamEEZ73f0CkXaXp7hrann";
const MAX_CHATGPT_AUTH_JSON_BYTES = 64 * 1024;
export const DEFAULT_AI_MODEL_NORMAL = "gpt-6.1-terra";
export const DEFAULT_AI_MODEL_ADVANCED = "gpt-6.3-astra";

export type TierReasoningEffort =
  | "low"
  | "medium"
  | "high"
  | "xhigh"
  | "max"
  | "ultra";

export interface TierModelSelection {
  model: string;
  effort: TierReasoningEffort;
}

export interface LlmDecisionOutput {
  plan: Record<string, unknown>;
  scheduling?: AiWorkerScheduling;
  telemetry: AiWorkerTelemetry;
}

export type LlmInputPart =
  | { type: "input_text"; text: string }
  | { type: "output_text"; text: string }
  | { type: "input_image"; image_url: string };

export interface LlmInputMessage {
  role: "system" | "user" | "assistant";
  content: LlmInputPart[];
}

export interface ResponsesJsonCallParams {
  tier: AiWorkerTier;
  system: string;
  messages: LlmInputMessage[];
  promptCacheKey: string;
  schemaName: string;
  schema: Record<string, unknown>;
  modelOverride?: string | null;
  effortOverride?: string | null;
}

export interface ResponsesJsonCallResult {
  parsed: Record<string, unknown>;
  telemetry: AiWorkerTelemetry;
}

export interface ChatGptOAuthTokens {
  accessToken: string;
  refreshToken?: string;
  accountId?: string;
  idToken?: string;
  seedFingerprint?: string;
}

export interface OAuthTokenStore {
  load(): Promise<ChatGptOAuthTokens | null>;
  save(tokens: ChatGptOAuthTokens): Promise<void>;
}

export interface LlmClientOptions {
  fetchImpl?: typeof fetch;
  workerIsolateId?: string;
  now?: () => number;
  oauthTokenStore?: OAuthTokenStore;
}

/**
 * Safe error surfaced from the LLM client without leaking API keys or raw
 * upstream error payloads.
 */
export class LlmClientError extends Error {
  readonly status: number;
  readonly code: string;
  readonly retryable: boolean;

  constructor(
    status: number,
    code: string,
    message: string,
    retryable: boolean,
  ) {
    super(message);
    this.name = "LlmClientError";
    this.status = status;
    this.code = code;
    this.retryable = retryable;
  }
}

function parseReasoningEffort(raw: string | null | undefined): TierReasoningEffort | null {
  if (!raw) return null;
  switch (raw.trim().toLowerCase()) {
    case "low":
      return "low";
    case "medium":
      return "medium";
    case "high":
      return "high";
    case "xhigh":
    case "extra-high":
    case "extra_high":
      return "xhigh";
    case "max":
      return "max";
    case "ultra":
      return "ultra";
    default:
      return null;
  }
}

export function selectTierConfig(
  tier: AiWorkerTier,
  env: Env,
  overrides?: {
    modelOverride?: string | null | undefined;
    effortOverride?: string | null | undefined;
  },
): TierModelSelection {
  const base: TierModelSelection =
    tier === "advanced"
      ? {
          model: env.AI_MODEL_ADVANCED?.trim() || DEFAULT_AI_MODEL_ADVANCED,
          effort: "xhigh",
        }
      : {
          model: env.AI_MODEL_NORMAL?.trim() || DEFAULT_AI_MODEL_NORMAL,
          effort: "medium",
        };
  const overrideModel = overrides?.modelOverride?.trim();
  const overrideEffort = parseReasoningEffort(overrides?.effortOverride);
  return {
    model: overrideModel && overrideModel.length > 0 ? overrideModel : base.model,
    effort: overrideEffort ?? base.effort,
  };
}

export function derivePromptCacheKey(request: AiWorkerDecisionRequest): string {
  const explicit = request.promptCacheKey?.trim();
  if (explicit && explicit.length > 0) {
    return explicit;
  }
  return `${request.gameId}:${request.seatId}:${request.tier}`;
}

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function asNonNegativeInt(value: unknown): number | undefined {
  if (
    typeof value === "number" &&
    Number.isInteger(value) &&
    value >= 0 &&
    Number.isSafeInteger(value)
  ) {
    return value;
  }
  return undefined;
}

export function hasValidPlanShape(plan: Record<string, unknown>): boolean {
  const hasActionObj = isPlainRecord(plan.action);
  const hasKindStr = typeof plan.kind === "string" && plan.kind.length > 0;
  const hasLimitedShape =
    Array.isArray(plan.pickItemIds) ||
    typeof plan.pickIndex === "number" ||
    Array.isArray(plan.mainboard) ||
    typeof plan.keepDeck === "boolean";
  return hasActionObj || hasKindStr || hasLimitedShape;
}

function extractResponsesOutputText(payload: unknown): string | null {
  if (!isPlainRecord(payload)) {
    return null;
  }

  if (
    typeof payload.output_text === "string" &&
    payload.output_text.trim().length > 0
  ) {
    return payload.output_text;
  }

  if (!Array.isArray(payload.output)) {
    return null;
  }

  for (const item of payload.output) {
    if (
      !isPlainRecord(item) ||
      item.type === "reasoning" ||
      !Array.isArray(item.content)
    ) {
      continue;
    }
    for (const part of item.content) {
      if (
        isPlainRecord(part) &&
        part.type === "output_text" &&
        typeof part.text === "string" &&
        part.text.trim().length > 0
      ) {
        return part.text;
      }
    }
  }

  for (const item of payload.output) {
    if (
      !isPlainRecord(item) ||
      item.type === "reasoning" ||
      !Array.isArray(item.content)
    ) {
      continue;
    }
    for (const part of item.content) {
      if (
        isPlainRecord(part) &&
        typeof part.text === "string" &&
        part.text.trim().length > 0
      ) {
        return part.text;
      }
    }
  }

  return null;
}

function extractScheduling(
  parsed: Record<string, unknown>,
): AiWorkerScheduling | undefined {
  if (parsed.scheduling !== undefined && parsed.scheduling !== null) {
    const validated = aiWorkerSchedulingSchema.safeParse(parsed.scheduling);
    if (!validated.success) {
      throw new LlmClientError(
        502,
        "malformed_llm_output",
        "LLM returned invalid scheduling payload",
        false,
      );
    }
    return validated.data;
  }

  const rawDelegatePass =
    parsed.delegate_pass !== undefined
      ? parsed.delegate_pass
      : parsed.delegatePass;
  if (rawDelegatePass === undefined) {
    return undefined;
  }

  const rawWake = parsed.wake;
  const rawMaxSkips =
    parsed.max_skips !== undefined ? parsed.max_skips : parsed.maxSkips;

  const candidate: Record<string, unknown> = {
    delegatePass: rawDelegatePass,
  };
  if (rawWake !== undefined) {
    candidate.wake = rawWake;
  }
  if (rawMaxSkips !== undefined) {
    candidate.maxSkips = rawMaxSkips;
  }

  const validated = aiWorkerSchedulingSchema.safeParse(candidate);
  if (!validated.success) {
    throw new LlmClientError(
      502,
      "malformed_llm_output",
      "LLM returned invalid pass-delegation scheduling fields",
      false,
    );
  }
  return validated.data;
}

function extractPlan(parsed: Record<string, unknown>): Record<string, unknown> {
  if (isPlainRecord(parsed.plan) && hasValidPlanShape(parsed.plan)) {
    return parsed.plan;
  }

  const plan: Record<string, unknown> = { ...parsed };
  delete plan.scheduling;

  if (!hasValidPlanShape(plan)) {
    throw new LlmClientError(
      502,
      "malformed_llm_output",
      "LLM plan missing action object or non-empty kind",
      false,
    );
  }
  return plan;
}

function extractTelemetry(
  payload: unknown,
  selection: TierModelSelection,
  latencyMs: number,
  workerIsolateId?: string,
): AiWorkerTelemetry {
  const payloadObj = isPlainRecord(payload) ? payload : {};
  const usageObj = isPlainRecord(payloadObj.usage) ? payloadObj.usage : {};
  const inputDetails = isPlainRecord(usageObj.input_tokens_details)
    ? usageObj.input_tokens_details
    : {};

  const reportedModel =
    typeof payloadObj.model === "string" && payloadObj.model.trim().length > 0
      ? payloadObj.model.trim()
      : selection.model;

  const telemetry: AiWorkerTelemetry = {
    model: reportedModel,
    effort: selection.effort,
    latencyMs: Math.max(0, Math.trunc(latencyMs)),
  };

  const inputTokens = asNonNegativeInt(usageObj.input_tokens);
  if (inputTokens !== undefined) {
    telemetry.inputTokens = inputTokens;
  }

  const outputTokens = asNonNegativeInt(usageObj.output_tokens);
  if (outputTokens !== undefined) {
    telemetry.outputTokens = outputTokens;
  }

  const cachedInputTokens = asNonNegativeInt(inputDetails.cached_tokens);
  if (cachedInputTokens !== undefined) {
    telemetry.cachedInputTokens = cachedInputTokens;
  }

  const isolateId = workerIsolateId?.trim();
  if (isolateId && isolateId.length > 0) {
    telemetry.workerIsolateId = isolateId;
  }

  return telemetry;
}

interface CachedSeedAuth {
  raw: string;
  seedFingerprint: string;
  seedTokens: ChatGptOAuthTokens;
}

let cachedSeedAuth: CachedSeedAuth | null = null;

async function resolveSeedAuth(raw: string): Promise<{
  seedFingerprint: string;
  seedTokens: ChatGptOAuthTokens;
}> {
  if (cachedSeedAuth !== null && cachedSeedAuth.raw === raw) {
    return {
      seedFingerprint: cachedSeedAuth.seedFingerprint,
      seedTokens: { ...cachedSeedAuth.seedTokens },
    };
  }
  const seedFingerprint = await computeSeedFingerprint(raw);
  const seedTokens: ChatGptOAuthTokens = {
    ...parseChatGptAuthJson(raw),
    seedFingerprint,
  };
  cachedSeedAuth = { raw, seedFingerprint, seedTokens };
  return {
    seedFingerprint,
    seedTokens: { ...seedTokens },
  };
}

async function computeSeedFingerprint(raw: string): Promise<string> {
  const bytes = new TextEncoder().encode(raw);
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
}

function decodeBase64Utf8(encoded: string): string | null {
  try {
    const normalized = encoded.replace(/\s+/g, "");
    const binary = atob(normalized);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) {
      bytes[i] = binary.charCodeAt(i);
    }
    return new TextDecoder().decode(bytes);
  } catch {
    return null;
  }
}

/**
 * Parse `SPELLWAKE_AI_CHATGPT_AUTH_JSON` (raw JSON or base64-encoded JSON)
 * into ChatGPT OAuth tokens without leaking token contents in errors.
 */
export function parseChatGptAuthJson(raw: string): ChatGptOAuthTokens {
  const trimmed = raw.trim();
  if (trimmed.length === 0) {
    throw new LlmClientError(
      503,
      "invalid_chatgpt_auth",
      "SPELLWAKE_AI_CHATGPT_AUTH_JSON is empty",
      false,
    );
  }
  if (trimmed.length > MAX_CHATGPT_AUTH_JSON_BYTES * 2) {
    throw new LlmClientError(
      500,
      "invalid_chatgpt_auth",
      "SPELLWAKE_AI_CHATGPT_AUTH_JSON exceeds size limit",
      false,
    );
  }

  let jsonText = trimmed;
  if (!trimmed.startsWith("{")) {
    const decoded = decodeBase64Utf8(trimmed);
    if (!decoded || !decoded.trim().startsWith("{")) {
      throw new LlmClientError(
        500,
        "invalid_chatgpt_auth",
        "SPELLWAKE_AI_CHATGPT_AUTH_JSON must be valid JSON or base64",
        false,
      );
    }
    jsonText = decoded.trim();
  }

  if (new TextEncoder().encode(jsonText).byteLength > MAX_CHATGPT_AUTH_JSON_BYTES) {
    throw new LlmClientError(
      500,
      "invalid_chatgpt_auth",
      "SPELLWAKE_AI_CHATGPT_AUTH_JSON exceeds 64 KiB limit",
      false,
    );
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(jsonText);
  } catch {
    throw new LlmClientError(
      500,
      "invalid_chatgpt_auth",
      "SPELLWAKE_AI_CHATGPT_AUTH_JSON is not valid JSON",
      false,
    );
  }

  if (!isPlainRecord(parsed) || !isPlainRecord(parsed.tokens)) {
    throw new LlmClientError(
      500,
      "invalid_chatgpt_auth",
      "SPELLWAKE_AI_CHATGPT_AUTH_JSON missing tokens object",
      false,
    );
  }

  const tokensObj = parsed.tokens;
  const accessToken =
    typeof tokensObj.access_token === "string"
      ? tokensObj.access_token.trim()
      : "";
  if (accessToken.length === 0) {
    throw new LlmClientError(
      500,
      "invalid_chatgpt_auth",
      "SPELLWAKE_AI_CHATGPT_AUTH_JSON missing access_token",
      false,
    );
  }

  const result: ChatGptOAuthTokens = { accessToken };
  if (
    typeof tokensObj.refresh_token === "string" &&
    tokensObj.refresh_token.trim().length > 0
  ) {
    result.refreshToken = tokensObj.refresh_token.trim();
  }
  if (
    typeof tokensObj.account_id === "string" &&
    tokensObj.account_id.trim().length > 0
  ) {
    result.accountId = tokensObj.account_id.trim();
  }
  if (
    typeof tokensObj.id_token === "string" &&
    tokensObj.id_token.trim().length > 0
  ) {
    result.idToken = tokensObj.id_token.trim();
  }
  return result;
}

function extractClientIdFromJwt(idToken: string | undefined): string {
  if (!idToken) {
    return DEFAULT_CODEX_OAUTH_CLIENT_ID;
  }
  const parts = idToken.split(".");
  const payloadPart = parts[1];
  if (!payloadPart) {
    return DEFAULT_CODEX_OAUTH_CLIENT_ID;
  }
  const base64 = payloadPart.replace(/-/g, "+").replace(/_/g, "/");
  const padded = base64 + "=".repeat((4 - (base64.length % 4)) % 4);
  const decoded = decodeBase64Utf8(padded);
  if (!decoded) {
    return DEFAULT_CODEX_OAUTH_CLIENT_ID;
  }
  try {
    const claims = JSON.parse(decoded) as unknown;
    if (!isPlainRecord(claims)) {
      return DEFAULT_CODEX_OAUTH_CLIENT_ID;
    }
    if (typeof claims.aud === "string" && claims.aud.trim().length > 0) {
      return claims.aud.trim();
    }
    if (
      Array.isArray(claims.aud) &&
      typeof claims.aud[0] === "string" &&
      claims.aud[0].trim().length > 0
    ) {
      return claims.aud[0].trim();
    }
  } catch {
    // Fall back to default client ID.
  }
  return DEFAULT_CODEX_OAUTH_CLIENT_ID;
}

async function refreshChatGptOAuthTokens(
  current: ChatGptOAuthTokens,
  fetchImpl: typeof fetch,
): Promise<ChatGptOAuthTokens | null> {
  if (!current.refreshToken) {
    return null;
  }
  const clientId = extractClientIdFromJwt(current.idToken);
  let res: Response;
  try {
    res = await fetchImpl(DEFAULT_OPENAI_OAUTH_TOKEN_URL, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
      },
      body: JSON.stringify({
        grant_type: "refresh_token",
        client_id: clientId,
        refresh_token: current.refreshToken,
      }),
    });
  } catch {
    return null;
  }

  if (!res.ok) {
    return null;
  }

  let data: unknown;
  try {
    data = await res.json();
  } catch {
    return null;
  }

  if (
    !isPlainRecord(data) ||
    typeof data.access_token !== "string" ||
    data.access_token.trim().length === 0
  ) {
    return null;
  }

  const refreshed: ChatGptOAuthTokens = {
    accessToken: data.access_token.trim(),
  };
  if (
    typeof data.refresh_token === "string" &&
    data.refresh_token.trim().length > 0
  ) {
    refreshed.refreshToken = data.refresh_token.trim();
  } else if (current.refreshToken) {
    refreshed.refreshToken = current.refreshToken;
  }
  if (current.accountId) {
    refreshed.accountId = current.accountId;
  }
  if (typeof data.id_token === "string" && data.id_token.trim().length > 0) {
    refreshed.idToken = data.id_token.trim();
  } else if (current.idToken) {
    refreshed.idToken = current.idToken;
  }
  return refreshed;
}

/**
 * Parse a Server-Sent Events (`text/event-stream`) payload from the ChatGPT
 * Codex Responses API and return the completed response object.
 */
export function parseResponsesSsePayload(sseText: string): unknown {
  const normalized = sseText.replace(/\r\n/g, "\n");
  const frames = normalized.split("\n\n");
  let completed: unknown = null;
  let deltaText = "";

  for (const frame of frames) {
    const trimmedFrame = frame.trim();
    if (trimmedFrame.length === 0) {
      continue;
    }
    const dataLines: string[] = [];
    for (const line of trimmedFrame.split("\n")) {
      if (line.startsWith("data:")) {
        dataLines.push(line.slice("data:".length).trimStart());
      }
    }
    if (dataLines.length === 0) {
      continue;
    }
    const dataStr = dataLines.join("\n").trim();
    if (dataStr === "[DONE]" || dataStr.length === 0) {
      continue;
    }
    let eventObj: unknown;
    try {
      eventObj = JSON.parse(dataStr);
    } catch {
      continue;
    }
    if (!isPlainRecord(eventObj)) {
      continue;
    }

    if (eventObj.type === "response.completed" && isPlainRecord(eventObj.response)) {
      completed = eventObj.response;
    } else if (
      eventObj.type === "response.output_text.delta" &&
      typeof eventObj.delta === "string"
    ) {
      deltaText += eventObj.delta;
    } else if (
      eventObj.type === "response.failed" ||
      eventObj.type === "error"
    ) {
      throw new LlmClientError(
        502,
        "upstream_stream_error",
        "Upstream LLM stream reported a failure",
        true,
      );
    }
  }

  if (completed !== null) {
    return completed;
  }
  if (deltaText.trim().length > 0) {
    return { output_text: deltaText };
  }
  throw new LlmClientError(
    502,
    "malformed_upstream_sse",
    "Upstream LLM SSE stream ended without a completed response",
    false,
  );
}

function classifyUpstreamHttpError(status: number): LlmClientError {
  if (status === 429) {
    return new LlmClientError(
      429,
      "upstream_rate_limited",
      "Upstream LLM rate limited the request",
      true,
    );
  }
  if (status === 408 || status === 504) {
    return new LlmClientError(
      504,
      "upstream_timeout",
      "Upstream LLM request timed out",
      true,
    );
  }
  if (status === 401) {
    return new LlmClientError(
      502,
      "upstream_auth_error",
      "Upstream LLM authentication failed",
      false,
    );
  }
  if (status === 403) {
    return new LlmClientError(
      502,
      "upstream_forbidden",
      "Upstream LLM rejected the Worker egress request (HTTP 403)",
      false,
    );
  }
  if (status >= 500) {
    return new LlmClientError(
      502,
      "upstream_server_error",
      "Upstream LLM returned a server error",
      true,
    );
  }
  return new LlmClientError(
    422,
    "upstream_rejected",
    "Upstream LLM rejected the request",
    false,
  );
}

async function parseUpstreamResponsePayload(response: Response): Promise<unknown> {
  const contentType = (response.headers.get("content-type") ?? "").toLowerCase();
  if (contentType.includes("text/event-stream")) {
    let text: string;
    try {
      text = await response.text();
    } catch {
      throw new LlmClientError(
        502,
        "malformed_upstream_sse",
        "Failed to read upstream SSE response",
        false,
      );
    }
    return parseResponsesSsePayload(text);
  }

  try {
    return await response.json();
  } catch {
    throw new LlmClientError(
      502,
      "malformed_upstream_json",
      "Upstream LLM returned non-JSON response",
      false,
    );
  }
}

function isGeminiModel(model: string): boolean {
  return model.trim().toLowerCase().startsWith("gemini");
}

function toGeminiThinkingLevel(effort: TierReasoningEffort): "LOW" | "MEDIUM" | "HIGH" {
  if (effort === "low") return "LOW";
  if (effort === "medium") return "MEDIUM";
  return "HIGH";
}

function extractGeminiOutputText(payload: unknown): string | null {
  if (!isPlainRecord(payload) || !Array.isArray(payload.candidates)) {
    return null;
  }
  for (const cand of payload.candidates) {
    if (!isPlainRecord(cand) || !isPlainRecord(cand.content) || !Array.isArray(cand.content.parts)) {
      continue;
    }
    for (const part of cand.content.parts) {
      if (!isPlainRecord(part) || part.thought === true) {
        continue;
      }
      if (typeof part.text === "string" && part.text.trim().length > 0) {
        return part.text.trim();
      }
    }
  }
  return null;
}

function extractGeminiTelemetry(
  payload: unknown,
  selection: TierModelSelection,
  latencyMs: number,
  workerIsolateId?: string,
): AiWorkerTelemetry {
  const payloadObj = isPlainRecord(payload) ? payload : {};
  const usageObj = isPlainRecord(payloadObj.usageMetadata) ? payloadObj.usageMetadata : {};
  const telemetry: AiWorkerTelemetry = {
    model: selection.model,
    effort: selection.effort,
    latencyMs: Math.max(0, Math.trunc(latencyMs)),
  };
  const inputTokens = asNonNegativeInt(usageObj.promptTokenCount);
  if (inputTokens !== undefined) telemetry.inputTokens = inputTokens;
  const outputTokens = asNonNegativeInt(usageObj.candidatesTokenCount);
  if (outputTokens !== undefined) telemetry.outputTokens = outputTokens;
  const cachedTokens = asNonNegativeInt(usageObj.cachedContentTokenCount);
  if (cachedTokens !== undefined) telemetry.cachedInputTokens = cachedTokens;
  const isolateId = workerIsolateId?.trim();
  if (isolateId && isolateId.length > 0) telemetry.workerIsolateId = isolateId;
  return telemetry;
}

function toGeminiContents(messages: LlmInputMessage[]): Array<{ role: string; parts: Array<Record<string, unknown>> }> {
  return messages
    .filter((m) => m.role !== "system")
    .map((m) => {
      const parts: Array<Record<string, unknown>> = [];
      for (const part of m.content) {
        if (part.type === "input_text" || part.type === "output_text") {
          parts.push({ text: part.text });
        } else if (part.type === "input_image") {
          const match = /^data:([^;]+);base64,(.+)$/.exec(part.image_url);
          if (match && match[1] && match[2]) {
            parts.push({
              inlineData: { mimeType: match[1], data: match[2] },
            });
          }
        }
      }
      return {
        role: m.role === "assistant" ? "model" : "user",
        parts,
      };
    });
}

/**
 * Invoke the upstream LLM API (Gemini API when a `gemini*` model is selected,
 * ChatGPT OAuth Codex Responses API, or direct OpenAI Responses API) with
 * multimodal `input_text` + `input_image` messages and strict JSON output.
 */
export async function invokeResponsesJson(
  params: ResponsesJsonCallParams,
  env: Env,
  options?: LlmClientOptions,
): Promise<ResponsesJsonCallResult> {
  const selection = selectTierConfig(params.tier, env, {
    modelOverride: params.modelOverride,
    effortOverride: params.effortOverride,
  });
  const geminiApiKey = env.GEMINI_API_KEY?.trim();
  const chatgptAuthRaw = env.SPELLWAKE_AI_CHATGPT_AUTH_JSON?.trim();
  const apiKey = env.OPENAI_API_KEY?.trim();
  const useGemini = isGeminiModel(selection.model);

  if (useGemini) {
    if (!geminiApiKey) {
      throw new LlmClientError(
        503,
        "missing_llm_credentials",
        "GEMINI_API_KEY is required when a Gemini model is selected",
        false,
      );
    }
    let geminiBaseUrl: string;
    try {
      geminiBaseUrl = parseValidatedBaseUrl(
        env.GEMINI_BASE_URL ?? DEFAULT_GEMINI_BASE_URL,
        "GEMINI_BASE_URL",
      );
    } catch {
      throw new LlmClientError(
        500,
        "invalid_gemini_base_url",
        "GEMINI_BASE_URL configuration is invalid",
        false,
      );
    }
    const now = options?.now ?? Date.now;
    const fetchImpl = options?.fetchImpl ?? fetch;
    const startedAt = now();
    const endpoint = `${geminiBaseUrl}/models/${encodeURIComponent(selection.model)}:generateContent`;
    const body = {
      systemInstruction: { parts: [{ text: params.system }] },
      contents: toGeminiContents(params.messages),
      generationConfig: {
        responseMimeType: "application/json",
        thinkingConfig: {
          thinkingLevel: toGeminiThinkingLevel(selection.effort),
        },
      },
    };
    let response: Response;
    try {
      response = await fetchImpl(endpoint, {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "x-goog-api-key": geminiApiKey,
        },
        body: JSON.stringify(body),
      });
    } catch {
      throw new LlmClientError(
        502,
        "upstream_transport_error",
        "Failed to reach upstream Gemini endpoint",
        true,
      );
    }
    if (!response.ok) {
      throw classifyUpstreamHttpError(response.status);
    }
    const payload = await parseUpstreamResponsePayload(response);
    const outputText = extractGeminiOutputText(payload);
    if (!outputText) {
      throw new LlmClientError(
        502,
        "missing_llm_output",
        "Upstream Gemini response contained no output text",
        false,
      );
    }
    let parsedOutput: unknown;
    try {
      parsedOutput = JSON.parse(outputText);
    } catch {
      throw new LlmClientError(
        502,
        "malformed_llm_output",
        "Upstream Gemini output text was not valid JSON",
        false,
      );
    }
    if (!isPlainRecord(parsedOutput)) {
      throw new LlmClientError(
        502,
        "malformed_llm_output",
        "Upstream Gemini output JSON must be an object",
        false,
      );
    }
    const latencyMs = Math.max(0, now() - startedAt);
    const telemetry = extractGeminiTelemetry(
      payload,
      selection,
      latencyMs,
      options?.workerIsolateId,
    );
    return { parsed: parsedOutput, telemetry };
  }

  if (!chatgptAuthRaw && !apiKey) {
    throw new LlmClientError(
      503,
      "missing_llm_credentials",
      "Neither SPELLWAKE_AI_CHATGPT_AUTH_JSON nor OPENAI_API_KEY is configured",
      false,
    );
  }

  const now = options?.now ?? Date.now;
  const fetchImpl = options?.fetchImpl ?? fetch;
  const startedAt = now();

  let response: Response;

  if (chatgptAuthRaw) {
    let codexBaseUrl: string;
    try {
      codexBaseUrl = parseValidatedBaseUrl(
        env.CHATGPT_CODEX_BASE_URL ?? DEFAULT_CHATGPT_CODEX_BASE_URL,
        "CHATGPT_CODEX_BASE_URL",
      );
    } catch {
      throw new LlmClientError(
        500,
        "invalid_chatgpt_codex_base_url",
        "CHATGPT_CODEX_BASE_URL configuration is invalid",
        false,
      );
    }

    const { seedFingerprint, seedTokens } = await resolveSeedAuth(chatgptAuthRaw);
    let activeTokens = seedTokens;
    if (options?.oauthTokenStore) {
      try {
        const cached = await options.oauthTokenStore.load();
        if (
          cached &&
          cached.accessToken.trim().length > 0 &&
          cached.seedFingerprint === seedFingerprint
        ) {
          activeTokens = cached;
        }
      } catch {
        // Non-fatal: fall back to seed tokens from secret.
      }
    }

    const endpoint = `${codexBaseUrl}/responses`;
    const body = {
      model: selection.model,
      instructions: params.system,
      input: params.messages.filter((m) => m.role !== "system"),
      store: false,
      stream: true,
      reasoning: { effort: selection.effort },
      prompt_cache_key: params.promptCacheKey,
      text: {
        format: {
          type: "json_schema",
          name: params.schemaName,
          strict: true,
          schema: params.schema,
        },
      },
    };

    const sendChatGptRequest = async (
      tokens: ChatGptOAuthTokens,
    ): Promise<Response> => {
      const headers: Record<string, string> = {
        "Content-Type": "application/json",
        Authorization: `Bearer ${tokens.accessToken}`,
        "OpenAI-Beta": "responses=experimental",
        Accept: "text/event-stream",
        originator: "codex_cli_rs",
        "User-Agent": "codex_cli_rs/0.116.0 (Linux 6.8; x86_64)",
      };
      if (tokens.accountId) {
        headers["chatgpt-account-id"] = tokens.accountId;
      }
      try {
        return await fetchImpl(endpoint, {
          method: "POST",
          headers,
          body: JSON.stringify(body),
        });
      } catch {
        throw new LlmClientError(
          502,
          "upstream_transport_error",
          "Failed to reach upstream LLM endpoint",
          true,
        );
      }
    };

    response = await sendChatGptRequest(activeTokens);

    if (response.status === 401 && activeTokens.refreshToken) {
      await response.body?.cancel().catch(() => {});
      const refreshed = await refreshChatGptOAuthTokens(activeTokens, fetchImpl);
      if (refreshed) {
        const stampedRefresh: ChatGptOAuthTokens = {
          ...refreshed,
          seedFingerprint,
        };
        if (options?.oauthTokenStore) {
          try {
            await options.oauthTokenStore.save(stampedRefresh);
          } catch {
            // Non-fatal: continue with refreshed token in memory.
          }
        }
        response = await sendChatGptRequest(stampedRefresh);
      }
    }
  } else {
    let baseUrl: string;
    try {
      baseUrl = parseValidatedBaseUrl(
        env.OPENAI_BASE_URL ?? DEFAULT_OPENAI_BASE_URL,
        "OPENAI_BASE_URL",
      );
    } catch {
      throw new LlmClientError(
        500,
        "invalid_openai_base_url",
        "OPENAI_BASE_URL configuration is invalid",
        false,
      );
    }

    const endpoint = `${baseUrl}/responses`;
    const body = {
      model: selection.model,
      reasoning: { effort: selection.effort },
      prompt_cache_key: params.promptCacheKey,
      input: [
        {
          role: "system",
          content: [{ type: "input_text", text: params.system }],
        },
        ...params.messages.filter((m) => m.role !== "system"),
      ],
      text: {
        format: {
          type: "json_schema",
          name: params.schemaName,
          strict: true,
          schema: params.schema,
        },
      },
    };

    try {
      response = await fetchImpl(endpoint, {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          Authorization: `Bearer ${apiKey!}`,
        },
        body: JSON.stringify(body),
      });
    } catch {
      throw new LlmClientError(
        502,
        "upstream_transport_error",
        "Failed to reach upstream LLM endpoint",
        true,
      );
    }
  }

  if (!response.ok) {
    throw classifyUpstreamHttpError(response.status);
  }

  const payload = await parseUpstreamResponsePayload(response);

  const outputText = extractResponsesOutputText(payload);
  if (!outputText) {
    throw new LlmClientError(
      502,
      "missing_llm_output",
      "Upstream LLM response contained no output text",
      false,
    );
  }

  let parsedOutput: unknown;
  try {
    parsedOutput = JSON.parse(outputText);
  } catch {
    throw new LlmClientError(
      502,
      "malformed_llm_output",
      "Upstream LLM output text was not valid JSON",
      false,
    );
  }

  if (!isPlainRecord(parsedOutput)) {
    throw new LlmClientError(
      502,
      "malformed_llm_output",
      "Upstream LLM output JSON must be an object",
      false,
    );
  }

  const latencyMs = Math.max(0, now() - startedAt);
  const telemetry = extractTelemetry(
    payload,
    selection,
    latencyMs,
    options?.workerIsolateId,
  );

  return { parsed: parsedOutput, telemetry };
}

/**
 * Invoke the upstream Responses API with `request.responseSchema` enforced
 * verbatim under `strict: true` JSON schema output.
 *
 * Uses ChatGPT OAuth (`SPELLWAKE_AI_CHATGPT_AUTH_JSON`) when configured,
 * falling back to `OPENAI_API_KEY`.
 */
export async function decideWithLlm(
  request: AiWorkerDecisionRequest,
  env: Env,
  options?: LlmClientOptions,
): Promise<LlmDecisionOutput> {
  const promptCacheKey = derivePromptCacheKey(request);
  const { parsed: parsedOutput, telemetry } = await invokeResponsesJson(
    {
      tier: request.tier,
      system: request.prompt.system,
      messages: [
        {
          role: "user",
          content: [{ type: "input_text", text: request.prompt.user }],
        },
      ],
      promptCacheKey,
      schemaName: "spellwake_compact_reply",
      schema: request.responseSchema,
      modelOverride: request.modelOverride ?? null,
      effortOverride: request.effortOverride ?? null,
    },
    env,
    options,
  );

  const scheduling = extractScheduling(parsedOutput);
  const plan = extractPlan(parsedOutput);

  const result: LlmDecisionOutput = {
    plan,
    telemetry,
  };
  if (scheduling !== undefined) {
    result.scheduling = scheduling;
  }
  return result;
}
