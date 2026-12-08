/**
 * Zero-dependency `fetch`-based OpenAI Responses API client (`/v1/responses`)
 * for the canonical `ai-worker-v2` decision protocol.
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
export const DEFAULT_AI_MODEL_NORMAL = "gpt-6.1-terra";
export const DEFAULT_AI_MODEL_ADVANCED = "gpt-6.2-astra";

export type TierReasoningEffort = "medium" | "xhigh";

export interface TierModelSelection {
  model: string;
  effort: TierReasoningEffort;
}

export interface LlmDecisionOutput {
  plan: Record<string, unknown>;
  scheduling?: AiWorkerScheduling;
  telemetry: AiWorkerTelemetry;
}

export interface LlmClientOptions {
  fetchImpl?: typeof fetch;
  workerIsolateId?: string;
  now?: () => number;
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

export function selectTierConfig(
  tier: AiWorkerTier,
  env: Env,
): TierModelSelection {
  if (tier === "advanced") {
    return {
      model: env.AI_MODEL_ADVANCED?.trim() || DEFAULT_AI_MODEL_ADVANCED,
      effort: "xhigh",
    };
  }
  return {
    model: env.AI_MODEL_NORMAL?.trim() || DEFAULT_AI_MODEL_NORMAL,
    effort: "medium",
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

function hasValidPlanShape(plan: Record<string, unknown>): boolean {
  const hasActionObj = isPlainRecord(plan.action);
  const hasKindStr = typeof plan.kind === "string" && plan.kind.length > 0;
  return hasActionObj || hasKindStr;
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

/**
 * Invoke the OpenAI Responses API (`/v1/responses`) with `request.responseSchema`
 * enforced verbatim under `strict: true` JSON schema output.
 */
export async function decideWithLlm(
  request: AiWorkerDecisionRequest,
  env: Env,
  options?: LlmClientOptions,
): Promise<LlmDecisionOutput> {
  const apiKey = env.OPENAI_API_KEY?.trim();
  if (!apiKey) {
    throw new LlmClientError(
      503,
      "missing_openai_api_key",
      "OPENAI_API_KEY is not configured",
      false,
    );
  }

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
  const selection = selectTierConfig(request.tier, env);
  const promptCacheKey = derivePromptCacheKey(request);
  const now = options?.now ?? Date.now;
  const fetchImpl = options?.fetchImpl ?? fetch;
  const startedAt = now();

  const body = {
    model: selection.model,
    reasoning: { effort: selection.effort },
    prompt_cache_key: promptCacheKey,
    input: [
      {
        role: "system",
        content: [{ type: "input_text", text: request.prompt.system }],
      },
      {
        role: "user",
        content: [{ type: "input_text", text: request.prompt.user }],
      },
    ],
    text: {
      format: {
        type: "json_schema",
        name: "spellwake_compact_reply",
        strict: true,
        schema: request.responseSchema,
      },
    },
  };

  let response: Response;
  try {
    response = await fetchImpl(endpoint, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${apiKey}`,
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

  if (response.status === 429) {
    throw new LlmClientError(
      429,
      "upstream_rate_limited",
      "Upstream LLM rate limited the request",
      true,
    );
  }
  if (response.status === 408 || response.status === 504) {
    throw new LlmClientError(
      504,
      "upstream_timeout",
      "Upstream LLM request timed out",
      true,
    );
  }
  if (response.status >= 500) {
    throw new LlmClientError(
      502,
      "upstream_server_error",
      "Upstream LLM returned a server error",
      true,
    );
  }
  if (!response.ok) {
    throw new LlmClientError(
      422,
      "upstream_rejected",
      "Upstream LLM rejected the request",
      false,
    );
  }

  let payload: unknown;
  try {
    payload = await response.json();
  } catch {
    throw new LlmClientError(
      502,
      "malformed_upstream_json",
      "Upstream LLM returned non-JSON response",
      false,
    );
  }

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

  const scheduling = extractScheduling(parsedOutput);
  const plan = extractPlan(parsedOutput);
  const latencyMs = Math.max(0, now() - startedAt);
  const telemetry = extractTelemetry(
    payload,
    selection,
    latencyMs,
    options?.workerIsolateId,
  );

  const result: LlmDecisionOutput = {
    plan,
    telemetry,
  };
  if (scheduling !== undefined) {
    result.scheduling = scheduling;
  }
  return result;
}
