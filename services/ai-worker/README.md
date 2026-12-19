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

3. **Per-Seat Durable Object (`src/session-do.ts`) & Dynamic Worker Code Mode (`src/code-mode.ts`)**
   - `SeatSessionDO` preserves per-`(gameId, seatId)` isolate affinity, turn count, and prompt-cache key locality across all 5 decision boundaries (`priority`, `required-decision`, `draft-pick`, `limited-deckbuild`, `sideboard`).
   - When Cloudflare's `LOADER` (`[[worker_loaders]]`) binding is configured, `SeatSessionDO` runs **Code Mode**: the LLM can author and run sandboxed JavaScript inside an ephemeral V8 Dynamic Worker isolate (`globalOutbound: null`, zero secrets) equipped with the typed `spellwake` SDK (`getState()`, `probe(candidates)`, `screenshot({ view, targetSeatId, width, height })`, `inspectCard(query)`, `validateDeck(plan)`).
   - Captured player-perspective PNG screenshots from `POST /v1/internal/ai/screenshot` are attached as multimodal `input_image` blocks on the next Responses API turn, preserving strict hidden-information parity (own hand, public zones, stack, draft pack, limited pool, sideboard, and only revealed opponent hand cards).

4. **LLM Client (`src/llm-client.ts`), Probe Client (`src/probe-client.ts`) & Screenshot Client (`src/screenshot-client.ts`)**
   - `src/llm-client.ts` invokes the ChatGPT OAuth Codex, OpenAI Responses, or Gemini API with multimodal `input_text` + `input_image` content, strict JSON schema output, `prompt_cache_key`, and tier-appropriate model + reasoning effort (`normal` -> `medium`, `advanced` -> `high`, with per-request `modelOverride`/`effortOverride` support).
   - `src/probe-client.ts` calls `POST {SPELLWAKE_API_URL}/v1/internal/ai/probe` for read-only dry-run action legality checks without touching custody secrets.
   - `src/screenshot-client.ts` calls `POST {SPELLWAKE_API_URL}/v1/internal/ai/screenshot` for read-only seat-scoped player-perspective PNG screenshots.

## Configuration

| Variable / Secret | Required | Default | Purpose |
| --- | --- | --- | --- |
| `SPELLWAKE_AI_CHATGPT_AUTH_JSON` | Yes (preferred) | — | ChatGPT OAuth `auth.json` (raw JSON or base64) for `https://chatgpt.com/backend-api/codex/responses` |
| `OPENAI_API_KEY` | Optional fallback | — | Direct OpenAI Responses API secret (used when `SPELLWAKE_AI_CHATGPT_AUTH_JSON` is unset) |
| `SPELLWAKE_AI_WORKER_TOKEN` | Recommended | — | Shared Bearer token enforced on `POST /v1/ai/decide` |
| `CHATGPT_CODEX_BASE_URL` | No | `https://chatgpt.com/backend-api/codex` | ChatGPT OAuth Codex Responses API base URL |
| `OPENAI_BASE_URL` | No | `https://api.openai.com/v1` | OpenAI Responses API base URL (fallback mode) |
| `AI_MODEL_NORMAL` | No | `gpt-6.1-terra` | Model for `normal` tier (`reasoning.effort = "medium"`) |
| `AI_MODEL_ADVANCED` | No | `gpt-6.3-astra` | Model for `advanced` tier (`reasoning.effort = "high"`, supports per-request override) |
| `SPELLWAKE_API_URL` | No | — | Authoritative Spellwake API base URL for `/v1/internal/ai/probe` and `/v1/internal/ai/screenshot` |
| `SPELLWAKE_AI_PROBE_TOKEN` | No | — | Optional Bearer token for `/v1/internal/ai/probe` and `/v1/internal/ai/screenshot` |
| `AI_CODE_MODE` | No | enabled when `LOADER` bound | Set to `off` to disable Dynamic Worker Code Mode and use single-shot JSON mode |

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
