# Spellwake AI Worker (`ai-worker-v2`)

Cloudflare Dynamic Worker + per-seat Durable Object (`SeatSessionDO`) implementing the canonical `ai-worker-v2` decision protocol defined in [`packages/application-contracts/src/ai-worker.ts`](../../packages/application-contracts/src/ai-worker.ts) and consumed by Rust's `WorkerDecisionProvider` in [`services/application/src/ai_runtime/worker_provider.rs`](../application/src/ai_runtime/worker_provider.rs).

## Architecture

1. **Authoritative Rust Host (`NativeGameRuntime` + `LegalActionSurface` + `AiScheduler`)**
   - Rust remains the sole rules, state-custody, and legal-action authority.
   - `LegalActionSurface` computes the exact human-parity legal action surface and strict JSON response schema (`responseSchema`) for each priority or required-decision boundary.
   - `AiScheduler` manages pass delegation (`delegatePass`, `wake`, `maxSkips`) so AI seats only invoke the worker when an interesting trigger fires.
   - Worker isolates never receive controller custody secrets.

2. **Cloudflare Worker Entrypoint (`src/index.ts`)**
   - `GET /health` returns `{ ok: true, protocolVersion: "ai-worker-v2" }`.
   - `POST /v1/ai/decide` enforces constant-time Bearer auth (when `SPELLWAKE_AI_WORKER_TOKEN` is set), verifies `X-Spellwake-Protocol: ai-worker-v2`, strictly validates the request body with `aiWorkerDecisionRequestSchema`, routes to `SeatSessionDO` keyed by `X-Spellwake-Game-Seat` (`{gameId}:{seatId}`), and validates the response with `aiWorkerDecisionResponseSchema`.

3. **Per-Seat Durable Object (`src/session-do.ts`) & Dynamic Worker Loader**
   - `SeatSessionDO` preserves per-`(gameId, seatId)` isolate affinity, turn count, and prompt-cache key locality.
   - When Cloudflare's `LOADER` (`[[worker_loaders]]`) binding and `AI_STRATEGY_ISOLATE_MODULE` are configured, `SeatSessionDO` can execute a sandboxed Dynamic Worker isolate (`globalOutbound: null`) before/instead of direct LLM invocation.

4. **LLM Client (`src/llm-client.ts`) & Read-Only Probe Client (`src/probe-client.ts`)**
   - `src/llm-client.ts` calls OpenAI's `/v1/responses` endpoint with `request.prompt.system`, `request.prompt.user`, `request.responseSchema` verbatim (`strict: true`), `prompt_cache_key`, and tier-appropriate model + reasoning effort (`normal` -> `medium`, `advanced` -> `xhigh`).
   - `src/probe-client.ts` calls `POST {SPELLWAKE_API_URL}/v1/internal/ai/probe` to dry-run candidate `PlayerAction`s against the Rust rules engine without touching custody secrets.

## Configuration

| Variable / Secret | Required | Default | Purpose |
| --- | --- | --- | --- |
| `SPELLWAKE_AI_CHATGPT_AUTH_JSON` | Yes (preferred) | — | ChatGPT OAuth `auth.json` (raw JSON or base64) for `https://chatgpt.com/backend-api/codex/responses` |
| `OPENAI_API_KEY` | Optional fallback | — | Direct OpenAI Responses API secret (used when `SPELLWAKE_AI_CHATGPT_AUTH_JSON` is unset) |
| `SPELLWAKE_AI_WORKER_TOKEN` | Recommended | — | Shared Bearer token enforced on `POST /v1/ai/decide` |
| `CHATGPT_CODEX_BASE_URL` | No | `https://chatgpt.com/backend-api/codex` | ChatGPT OAuth Codex Responses API base URL |
| `OPENAI_BASE_URL` | No | `https://api.openai.com/v1` | OpenAI Responses API base URL (fallback mode) |
| `AI_MODEL_NORMAL` | No | `gpt-6.1-terra` | Model for `normal` tier (`reasoning.effort = "medium"`) |
| `AI_MODEL_ADVANCED` | No | `gpt-6.2-astra` | Model for `advanced` tier (`reasoning.effort = "xhigh"`) |
| `SPELLWAKE_API_URL` | No | — | Authoritative Spellwake API base URL for `/v1/internal/ai/probe` |
| `SPELLWAKE_AI_PROBE_TOKEN` | No | — | Optional Bearer token for `/v1/internal/ai/probe` |

## Local Development & Verification

```bash
# Type-check
bun x tsc --noEmit -p services/ai-worker/tsconfig.json

# Unit tests
bun test services/ai-worker/src/worker.test.ts

# Local Cloudflare Workers dev server
cd services/ai-worker && bun run dev

# Deploy to Cloudflare
cd services/ai-worker && bun run deploy
```
