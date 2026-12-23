<div align="center">
  <a href="https://spellwake.com">
    <img src="https://app.spellwake.com/logo.svg" alt="Spellwake" width="84" />
  </a>
  <h1>Spellwake</h1>
  <p>
    An unofficial open-source digital tabletop for MTG.<br />
    In Open Play, play with friends and bots using any cards and decks you’d like.
  </p>
  <p>
    Our open-source rules engine is written in Rust and runs deterministically.
    Spellwake uses a Postgres 17 / Supabase API and a Three.js WebGL2 client built with React and Tauri.
  </p>
  <p>
    <a href="https://spellwake.com"><strong>Website</strong></a>
    &nbsp;&middot;&nbsp;
    <a href="https://app.spellwake.com"><strong>Play Now</strong></a>
    &nbsp;&middot;&nbsp;
    <a href="https://discord.gg/KBquKDGFuA"><strong>Discord</strong></a>
    &nbsp;&middot;&nbsp;
    <a href="https://patreon.spellwake.com/membership"><strong>Patreon</strong></a>
  </p>
  <p>
    <a href="https://github.com/Spellwake/spellwake/actions/workflows/tauri.yml"><img src="https://github.com/Spellwake/spellwake/actions/workflows/tauri.yml/badge.svg?branch=main" alt="Multi-OS Release" /></a>
    <a href="https://github.com/Spellwake/spellwake/actions/workflows/rust.yml"><img src="https://github.com/Spellwake/spellwake/actions/workflows/rust.yml/badge.svg?branch=main" alt="Rust" /></a>
    <a href="https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml"><img src="https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml/badge.svg?branch=main" alt="Application API" /></a>
    <a href="https://github.com/Spellwake/spellwake/actions/workflows/domain-health.yml"><img src="https://github.com/Spellwake/spellwake/actions/workflows/domain-health.yml/badge.svg?branch=main" alt="Domain Health" /></a>
    <a href="https://github.com/Spellwake/spellwake/actions/workflows/catalog-refresh.yml"><img src="https://github.com/Spellwake/spellwake/actions/workflows/catalog-refresh.yml/badge.svg?branch=main" alt="Catalog Refresh" /></a>
  </p>
  <p>
    <img src="https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-ast.svg" alt="Parser Strict Parse" />
    <img src="https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-engine.svg" alt="Rules Engine" />
    <img src="https://raw.githubusercontent.com/Spellwake/spellwake/badges/rules-engine-benchmarks.svg" alt="Rules Benchmarks" />
  </p>
</div>

## Getting Started

[Report a bug](https://github.com/Spellwake/spellwake/issues/new?template=bug_report.yml) or read the [contributing guide](CONTRIBUTING.md) for setup and testing instructions.

Use Bun 1.3.11 and the Rust toolchain pinned in `rust-toolchain.toml`. Runtime artwork is supplied separately and is not included in this repository.

```sh
bun install --frozen-lockfile
bun run play:check
bun run play:test
```

For Rust tests, [prepare the pinned vocabulary and run the workspace checks](CONTRIBUTING.md#check-your-change).

## Verification Pillars

Every test suite and benchmark manifest is registered under [`tests/`](tests/README.md) via [`tests/registry.json`](tests/registry.json) and reported automatically by CI (zero-test runs never report green):

| Pillar | What It Verifies | Status / Coverage |
| --- | --- | --- |
| **Oracle Parser (Stage 1)** | Strict parse (zero `ParseFailureAst`, `allow_tabletop_honor_system=false`), full-corpus audit, and permanent real-card semantic suite. | ![Parser Strict Parse](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-ast.svg) |
| **Rules Engine & Benchmarks (Stage 2/3)** | Full-corpus Stage 2 lowering across all canonical Scryfall buckets (including Tabletop Honor System, Stickers, Attractions, Planechase, Archenemy, Playtest, and Tokens), live `GameState` Stage 3 E2E regression suites, CR 613/616 layer/replacement stress tests, deterministic soak fuzzing, and declarative MTG interaction benchmarks (`tests/domains/rules-engine/benchmarks/`). | ![Rules Engine](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-engine.svg) ![Rules Benchmarks](https://raw.githubusercontent.com/Spellwake/spellwake/badges/rules-engine-benchmarks.svg) |
| **Application API & Postgres Integrity** | Isolated Postgres 17 RLS/RPC integrity, Stripe checkout/webhook settlement, Patreon linking/entitlements, matchmaking/rooms, trades/marketplace, predictions, cosmetics, AI system deck pool ingestion/reconciliation/lending, and offline AI bot quotas. | [![Application API](https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml) |
| **Frontend, 3D Tabletop & Browser E2E** | Strict TypeScript checks (`play:check`), Bun unit tests (`play:test`), Three.js WebGL2 tabletop benchmarks (`play:qualify-3d`), multi-viewport responsive layouts (`play:qualify-responsive`), and Playwright browser E2E suites per domain. | ![Rendering CI](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-rendering.svg) |

Run the permanent real-card semantic test suite, full-corpus Stage 1 / Stage 2 auditors, or the AI deck pool ingestion and lending edge-case suites locally:

```sh
RUST_MIN_STACK=134217728 cargo test --locked -p spellwake-oracle-compiler --test anti_gaming_integrity_gate --test v2_compositional_suite --test custom_card_composability_suite -- --nocapture
RUST_MIN_STACK=134217728 cargo run --locked --release -p spellwake-oracle-compiler --bin spellwake-oracle-audit -- audit-corpus --snapshot <oracle-cards.jsonl.gz> --vocab <creature-vocabulary.input.json> --max-critical 0
RUST_MIN_STACK=134217728 cargo run --locked --release -p spellwake-card-programs --bin spellwake-engine-audit -- --snapshot <default-cards.jsonl.gz> --vocab <creature-vocabulary.input.json>
cargo test --locked --manifest-path services/application/Cargo.toml --lib automation_sync::ai_pool
cargo test --locked --manifest-path services/application/Cargo.toml --lib ai_system_pool
cargo test --locked --manifest-path services/application/Cargo.toml --lib commander_brackets
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f services/application/supabase/tests/ai_deck_pool_edge_cases.sql
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f services/application/supabase/tests/event_bot_lending.sql
```

## Full-System Black-Box Journeys

Six end-to-end journeys exercise entire vertical slices of Spellwake against isolated Postgres 17 databases, compiled Rust services, and headless Chromium Playwright sessions (zero-test runs and missing hosted credentials never report green). Run locally with `python3 scripts/run_journeys.py --include-browser`:

| Journey | End-to-End Flow Verified | Status |
| --- | --- | --- |
| **Journey 1: Core Play & AI Bots** | Signup, deck creation, room & AI slot lifecycle, single-active-match guard, match open/win/consume, silent Basic Bot cooldown & friend-join bypass, Worker & UI contracts | ![Journey 1](https://raw.githubusercontent.com/Spellwake/spellwake/badges/journey-play-ai-core.svg) |
| **Journey 2: System Events & Limited AI** | Scheduled event lifecycle sweep (0-human cancel, unready boot + hold release, minimum-seat Advanced AI backfill), AI draft (`pick_and_burn`, `two_pick`), Sealed 40-card deckbuild, Bo3 sideboarding, Swiss payout & attendance reporting | ![Journey 2](https://raw.githubusercontent.com/Spellwake/spellwake/badges/journey-system-events.svg) |
| **Journey 3: Economy Loop** | Stripe checkout/webhook/paid/reversal/restoration, booster pack quote/buy/open, marketplace fair-market/lowest-ask/cancel/3%-fee conservation, Social friendship & P2P trade, prediction market matching & YES/NO/VOID settlement | ![Journey 3](https://raw.githubusercontent.com/Spellwake/spellwake/badges/journey-economy-loop.svg) |
| **Journey 4: Supporter & Custom Cards** | Patreon OAuth link & 5-tier refresh walk (`Initiate`..`Benefactor` -> Downgrade), silent Basic & visible Advanced AI cap scaling, cumulative tier cosmetics & reversal, Custom Card studio vault, RLS & Open Play Patron gate | ![Journey 4](https://raw.githubusercontent.com/Spellwake/spellwake/badges/journey-supporter-entitlements.svg) |
| **Journey 5: Browser & 3D Tabletop** | Headless Chromium Three.js WebGL2 tabletop draw calls & resize, connected lobby silent AI cooldown privacy, matchmaking invites & seat joins, desktop (`1440x900`) & mobile (`390x844`) zero-overflow route audit | ![Journey 5](https://raw.githubusercontent.com/Spellwake/spellwake/badges/journey-browser-tabletop.svg) |
| **Journey 6: Live Hosted Canary** | Live hosted Fly API `/health`, fail-closed unauthenticated `401` gates, Supabase Auth & Admin plane, live Postgres `app.format` catalog, hosted Web (`app.spellwake.com`), and Cloudflare AI Worker `/health` (honest `unknown` without hosted secrets) | ![Journey 6](https://raw.githubusercontent.com/Spellwake/spellwake/badges/journey-live-staging-canary.svg) |

## System Health

All 15 domain suites run automatically on `main` and daily CI (`badges` branch), covering Rust unit tests, isolated Postgres 17 RLS/RPC checks, and Playwright browser E2E suites.

| Domain | Scope | CI |
| --- | --- | --- |
| **Account & Auth** | OTP/OAuth sign-in, onboarding, sessions, preferences, deletion | ![Account & Auth](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-account-auth.svg) |
| **AI Bots** | Offline bot runtime, prompt/schema contracts, multi-format AI deck pool ingestion/selection/lending, Postgres quotas/slots | ![AI Bots](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-ai.svg) |
| **Cosmetics** | Card backs, sleeves, dice, playmats, wear/mat effects | ![Cosmetics](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-cosmetics.svg) |
| **Custom Cards** | Compiler, studio vault, set rules plugins, portable PNG/JSON export & import, Patron play gate | ![Custom Cards](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-custom-cards.svg) |
| **Decks & Collection** | Deck shelf/builder, imports, collection filters, pack opening | ![Decks & Collection](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-decks-collection.svg) |
| **League & Progression** | Seasons, ratings, leaderboards, daily quests, replays | ![League & Progression](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-league-progression.svg) |
| **Market** | Listings, direct trades, pack supply shop, inventory integrity | ![Market](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-market.svg) |
| **Matchmaking** | Queues, formats, lobbies, rooms, invitations | ![Matchmaking](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-matchmaking.svg) |
| **Oracle Parser** | Stage 1 compiler, real-card semantic suite, daily Scryfall audit | ![Oracle Parser](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-oracle-parser.svg) |
| **Patreon** | OAuth linking, webhooks, membership refresh, entitlements | ![Patreon](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-patreon.svg) |
| **Predictions** | Price ingestion, orders, settlement, browser E2E | ![Predictions](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-predictions.svg) |
| **Rendering** | 3D WebGL2 tabletop benchmarks, responsive UI, component gallery | ![Rendering](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-rendering.svg) |
| **Rules Engine** | Mechanics regression suites, Stage 3 E2E, CR 613/616 stress, soak fuzz, and interaction benchmarks | ![Rules Engine](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-rules-engine.svg) |
| **Social & Messaging** | Friends, direct messages, read receipts, match notifications | ![Social & Messaging](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-social.svg) |
| **Stripe** | Webhooks, checkout, settlement, billing portal, contracts | ![Stripe](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-stripe.svg) |

<details>
<summary>Hosted credentials for live checks</summary>

- **AI Bots**: `SPELLWAKE_AI_PROVIDER`, `SPELLWAKE_AI_CHATGPT_AUTH_JSON`, `SPELLWAKE_AI_ANTIGRAVITY_AUTH_JSON`, optional fallback `OPENAI_API_KEY` / `GEMINI_API_KEY`, `LANGFUSE_PUBLIC_KEY`, `LANGFUSE_SECRET_KEY`, `LANGFUSE_BASE_URL`
- **Hosted API & Storage**: `SPELLWAKE_SUPABASE_URL`, `SPELLWAKE_SUPABASE_PUBLISHABLE_KEY`, `SPELLWAKE_SUPABASE_SECRET_KEY`, `SPELLWAKE_APPLICATION_API_URL`, `SPELLWAKE_ROOM_INVITATION_KEY`, `SPELLWAKE_RECONCILE_SECRET`, `SPELLWAKE_PRICE_BUCKET`, `SPELLWAKE_CATALOGUE_BUCKET`
- **Patreon**: `SPELLWAKE_PATREON_CLIENT_ID`, `SPELLWAKE_PATREON_CLIENT_SECRET`, `SPELLWAKE_PATREON_REDIRECT_URI`, `SPELLWAKE_PATREON_WEBHOOK_SECRET`, `SPELLWAKE_PATREON_EVIDENCE_BUCKET`
- **Stripe**: `SPELLWAKE_STRIPE_SECRET_KEY`, `SPELLWAKE_STRIPE_WEBHOOK_SECRET`, `SPELLWAKE_STRIPE_API_VERSION`, `SPELLWAKE_STRIPE_EVIDENCE_BUCKET`
- **Live Hosted Canary (Journey 6)**: `SPELLWAKE_CANARY_API_URL`, `SPELLWAKE_SUPABASE_URL`, `SPELLWAKE_SUPABASE_SECRET_KEY`, optional `WEB_RELEASE_URL` (plus optional non-CAPTCHA staging credentials `SPELLWAKE_CANARY_SUPABASE_ANON_KEY`, `SPELLWAKE_CANARY_EMAIL`, `SPELLWAKE_CANARY_PASSWORD`)

</details>

<p align="center">
  <sub>Source code is licensed under the <a href="LICENSE">MIT License</a>; Spellwake branding, logos, and private artwork repositories are excluded.</sub><br />
  <sub>Spellwake is unofficial Fan Content permitted under the Fan Content Policy. Not approved/endorsed by Wizards. Portions of the materials used are property of Wizards of the Coast. &copy;Wizards of the Coast LLC.</sub>
</p>
