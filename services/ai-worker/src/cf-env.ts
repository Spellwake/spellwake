/**
 * Lightweight ambient Cloudflare Workers runtime interfaces and constant-time
 * Bearer authentication helpers. Keeps `services/ai-worker` zero-dependency so
 * `tsc --noEmit` and `bun test` work out of the box without lockfile churn.
 */

export interface Fetcher {
  fetch(input: RequestInfo | URL, init?: RequestInit): Promise<Response>;
}

export interface DurableObjectId {
  readonly name?: string;
  toString(): string;
}

export interface DurableObjectStub extends Fetcher {
  readonly id: DurableObjectId;
  readonly name?: string;
}

export interface DurableObjectNamespace {
  idFromName(name: string): DurableObjectId;
  idFromString(id: string): DurableObjectId;
  newUniqueId(): DurableObjectId;
  get(id: DurableObjectId): DurableObjectStub;
}

export interface DurableObjectStorage {
  get<T = unknown>(key: string): Promise<T | undefined>;
  put<T = unknown>(key: string, value: T): Promise<void>;
  delete(key: string): Promise<boolean>;
}

export interface DurableObjectState {
  readonly id: DurableObjectId;
  readonly storage: DurableObjectStorage;
  blockConcurrencyWhile?<T>(callback: () => Promise<T>): Promise<T>;
  waitUntil?(promise: Promise<unknown>): void;
}

export interface WorkerLoaderCode {
  compatibilityDate: string;
  mainModule: string;
  modules: Record<string, string>;
  env?: Record<string, unknown>;
  globalOutbound?: null | Fetcher;
}

export interface WorkerLoaderStub {
  getEntrypoint(name?: string): Fetcher;
}

export interface WorkerLoader {
  get(
    id: string,
    getCode: () => Promise<WorkerLoaderCode> | WorkerLoaderCode,
  ): WorkerLoaderStub;
}

export interface ExecutionContext {
  waitUntil(promise: Promise<unknown>): void;
  passThroughOnException(): void;
}

export interface Env {
  SEAT_SESSIONS?: DurableObjectNamespace;
  LOADER?: WorkerLoader;
  SPELLWAKE_AI_WORKER_TOKEN?: string;
  SPELLWAKE_AI_PROBE_TOKEN?: string;
  SPELLWAKE_AI_CHATGPT_AUTH_JSON?: string;
  CHATGPT_CODEX_BASE_URL?: string;
  OPENAI_API_KEY?: string;
  OPENAI_BASE_URL?: string;
  GEMINI_API_KEY?: string;
  GEMINI_BASE_URL?: string;
  SPELLWAKE_API_URL?: string;
  AI_MODEL_NORMAL?: string;
  AI_MODEL_ADVANCED?: string;
  AI_STRATEGY_ISOLATE_MODULE?: string;
  AI_CODE_MODE?: string;
}

const textEncoder = new TextEncoder();

/**
 * Constant-time UTF-8 string equality check without early exits on length or
 * byte mismatch.
 */
export function constantTimeEqual(a: string, b: string): boolean {
  const aBytes = textEncoder.encode(a);
  const bBytes = textEncoder.encode(b);
  const maxLen = Math.max(aBytes.length, bBytes.length);
  let diff = aBytes.length ^ bBytes.length;
  for (let i = 0; i < maxLen; i += 1) {
    diff |= (aBytes[i] ?? 0) ^ (bBytes[i] ?? 0);
  }
  return diff === 0;
}

/**
 * Verify `Authorization: Bearer <token>` using constant-time comparison when
 * `SPELLWAKE_AI_WORKER_TOKEN` is configured. Fails closed on missing,
 * malformed, or mismatched credentials.
 */
export function verifyBearerAuth(
  request: Request,
  configuredToken: string | undefined,
): boolean {
  if (configuredToken === undefined) {
    return true;
  }

  const expected = configuredToken.trim();
  if (expected.length === 0) {
    return false;
  }

  const header = request.headers.get("Authorization");
  if (!header || !header.startsWith("Bearer ")) {
    return false;
  }

  const presented = header.slice("Bearer ".length);
  if (presented.length === 0) {
    return false;
  }

  return constantTimeEqual(presented, expected);
}

/**
 * Validate an outbound HTTP(S) base URL without embedded credentials, query,
 * or fragment components.
 */
export function parseValidatedBaseUrl(rawUrl: string, label: string): string {
  const trimmed = rawUrl.trim().replace(/\/+$/, "");
  if (trimmed.length === 0) {
    throw new Error(`${label} cannot be empty`);
  }

  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    throw new Error(`${label} is not a valid URL`);
  }

  if (
    (parsed.protocol !== "http:" && parsed.protocol !== "https:") ||
    parsed.hostname.length === 0
  ) {
    throw new Error(`${label} must use http or https with a host`);
  }

  if (
    parsed.username.length > 0 ||
    parsed.password.length > 0 ||
    parsed.search.length > 0 ||
    parsed.hash.length > 0
  ) {
    throw new Error(
      `${label} must not include credentials, query, or fragment`,
    );
  }

  return trimmed;
}
