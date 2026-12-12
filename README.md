# Spellwake

A browser and Tauri tabletop application powered by a deterministic Rust rules engine (100% Stage 1 Oracle Parser and Stage 2 Rules Engine coverage across all `34,992 / 34,992` canonical-policy cards), an application API backed by Postgres 17 / Supabase, and a Three.js WebGL2 tabletop client.

Use Bun 1.3.11 and the Rust toolchain pinned in `rust-toolchain.toml`. Run `bun install --frozen-lockfile`, `bun run play:check`, `bun run play:test`, and `cargo test --workspace` for source checks. Runtime artwork is supplied separately and is not included in this repository.

## Build & Card Support

[![Multi-OS Release](https://github.com/Spellwake/spellwake/actions/workflows/tauri.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/tauri.yml)
[![Rust](https://github.com/Spellwake/spellwake/actions/workflows/rust.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/rust.yml)
[![Application API](https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml)
[![Domain Health](https://github.com/Spellwake/spellwake/actions/workflows/domain-health.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/domain-health.yml)
[![Catalog Refresh](https://github.com/Spellwake/spellwake/actions/workflows/catalog-refresh.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/catalog-refresh.yml)

![Parser Strict Parse](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-ast.svg)
![Parser Pure Typed AST](https://raw.githubusercontent.com/Spellwake/spellwake/badges/parser-typed-ast.svg)
![Parser Audit](https://raw.githubusercontent.com/Spellwake/spellwake/badges/parser-audit-defects.svg)
![Rules Engine](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-engine.svg)
![Rules Benchmarks](https://raw.githubusercontent.com/Spellwake/spellwake/badges/rules-engine-benchmarks.svg)
![Stage 3 Qualified](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-qualified.svg)

## What We Test & What Passes

Every test suite and benchmark manifest is registered under [`tests/`](tests/README.md) via [`tests/registry.json`](tests/registry.json) and reported automatically by CI (zero-test runs and unqualified subdomains never report green):

| Pillar | What It Verifies | Status / Coverage |
| --- | --- | --- |
| **Oracle Parser (Stage 1)** | Strict parse (zero `ParseFailureAst`, `allow_tabletop_honor_system=false`), pure typed AST (zero opaque prose fallbacks), full-corpus structural/semantic audit (`0` critical defects), and permanent real-card semantic suite. | ![Parser Strict Parse](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-ast.svg) ![Parser Pure Typed AST](https://raw.githubusercontent.com/Spellwake/spellwake/badges/parser-typed-ast.svg) ![Parser Audit](https://raw.githubusercontent.com/Spellwake/spellwake/badges/parser-audit-defects.svg) |
| **Rules Engine & Benchmarks (Stage 2/3)** | Deterministic rules-engine regression tests, end-to-end playable card support, Stage 3 gameplay qualification, and declarative MTG interaction benchmarks (`tests/domains/rules-engine/benchmarks/`, tracked honestly as passing vs. pending). | ![Rules Engine](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-engine.svg) ![Rules Benchmarks](https://raw.githubusercontent.com/Spellwake/spellwake/badges/rules-engine-benchmarks.svg) ![Stage 3 Qualified](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-qualified.svg) |
| **Application API & Postgres Integrity** | Isolated Postgres 17 RLS/RPC integrity, Stripe checkout/webhook settlement, Patreon linking/entitlements, matchmaking/rooms, trades/marketplace, predictions, cosmetics, AI system deck pool ingestion/reconciliation/lending, and offline AI bot quotas. | [![Application API](https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml) |
| **Frontend, 3D Tabletop & Browser E2E** | Strict TypeScript checks (`play:check`), Bun unit tests (`play:test`), Three.js WebGL2 tabletop benchmarks (`play:qualify-3d`), multi-viewport responsive layouts (`play:qualify-responsive`), and Playwright browser E2E suites per domain. | ![Rendering local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-rendering.svg) |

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

All 15 domain suites (listed alphabetically) run automatically on `main` and daily CI (`badges` branch). Local CI runs unit, Postgres 17, and Playwright browser E2E checks; live checks require hosted secrets. Within Cosmetics, the `pets` subdomain remains unqualified (`partial` badge) until wired and approved.

| Domain | Scope | Local CI | Live |
| --- | --- | --- | --- |
| **Account & Auth** | OTP/OAuth sign-in, onboarding, sessions, preferences, deletion | ![Account & Auth local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-account-auth.svg) | ![Account & Auth live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-account-auth-live.svg) |
| **AI Bots** | Offline bot runtime, prompt/schema contracts, multi-format AI deck pool ingestion/selection/lending, Postgres quotas/slots | ![AI Bots local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-ai.svg) | ![AI Bots live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-ai-live.svg) |
| **Cosmetics** | Card backs, sleeves, dice, playmats, wear/mat effects (`pets` pending) | ![Cosmetics local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-cosmetics.svg) | ![Cosmetics live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-cosmetics-live.svg) |
| **Custom Cards** | Compiler, studio vault, set rules plugins, portable PNG/JSON export & import, Patron play gate | ![Custom Cards local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-custom-cards.svg) | ![Custom Cards live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-custom-cards-live.svg) |
| **Decks & Collection** | Deck shelf/builder, imports, collection filters, pack opening | ![Decks & Collection local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-decks-collection.svg) | ![Decks & Collection live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-decks-collection-live.svg) |
| **League & Progression** | Seasons, ratings, leaderboards, daily quests, replays | ![League & Progression local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-league-progression.svg) | ![League & Progression live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-league-progression-live.svg) |
| **Market** | Listings, direct trades, pack supply shop, inventory integrity | ![Market local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-market.svg) | ![Market live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-market-live.svg) |
| **Matchmaking** | Queues, formats, lobbies, rooms, invitations | ![Matchmaking local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-matchmaking.svg) | ![Matchmaking live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-matchmaking-live.svg) |
| **Oracle Parser** | Stage 1 compiler, real-card semantic suite, daily Scryfall audit | ![Oracle Parser local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-oracle-parser.svg) | ![Oracle Parser live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-oracle-parser-live.svg) |
| **Patreon** | OAuth linking, webhooks, membership refresh, entitlements | ![Patreon local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-patreon.svg) | ![Patreon live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-patreon-live.svg) |
| **Predictions** | Price ingestion, orders, settlement, browser E2E | ![Predictions local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-predictions.svg) | ![Predictions live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-predictions-live.svg) |
| **Rendering** | 3D WebGL2 tabletop benchmarks, responsive UI, component gallery | ![Rendering local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-rendering.svg) | ![Rendering live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-rendering-live.svg) |
| **Rules Engine** | Mechanics regression suite and interaction benchmarks | ![Rules Engine local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-rules-engine.svg) | ![Rules Engine live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-rules-engine-live.svg) |
| **Social & Messaging** | Friends, direct messages, read receipts, match notifications | ![Social & Messaging local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-social.svg) | ![Social & Messaging live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-social-live.svg) |
| **Stripe** | Webhooks, checkout, settlement, billing portal, contracts | ![Stripe local](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-stripe.svg) | ![Stripe live](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-stripe-live.svg) |

<details>
<summary>Hosted credentials for live checks</summary>

- **AI Bots**: `SPELLWAKE_AI_PROVIDER`, `OPENAI_API_KEY` / `ANTHROPIC_API_KEY` / `GEMINI_API_KEY`, `LANGFUSE_PUBLIC_KEY`, `LANGFUSE_SECRET_KEY`, `LANGFUSE_BASE_URL`
- **Hosted API & Storage**: `SPELLWAKE_SUPABASE_URL`, `SPELLWAKE_SUPABASE_PUBLISHABLE_KEY`, `SPELLWAKE_SUPABASE_SECRET_KEY`, `SPELLWAKE_APPLICATION_API_URL`, `SPELLWAKE_ROOM_INVITATION_KEY`, `SPELLWAKE_RECONCILE_SECRET`, `SPELLWAKE_PRICE_BUCKET`, `SPELLWAKE_CATALOGUE_BUCKET`
- **Patreon**: `SPELLWAKE_PATREON_CLIENT_ID`, `SPELLWAKE_PATREON_CLIENT_SECRET`, `SPELLWAKE_PATREON_REDIRECT_URI`, `SPELLWAKE_PATREON_WEBHOOK_SECRET`, `SPELLWAKE_PATREON_EVIDENCE_BUCKET`
- **Stripe**: `SPELLWAKE_STRIPE_SECRET_KEY`, `SPELLWAKE_STRIPE_WEBHOOK_SECRET`, `SPELLWAKE_STRIPE_API_VERSION`, `SPELLWAKE_STRIPE_EVIDENCE_BUCKET`
- **Live Hosted Canary (Journey 6)**: `SPELLWAKE_CANARY_API_URL`, `SPELLWAKE_SUPABASE_URL`, `SPELLWAKE_SUPABASE_SECRET_KEY`, optional `WEB_RELEASE_URL`, `SPELLWAKE_CANARY_AI_WORKER_URL` (plus optional non-CAPTCHA staging credentials `SPELLWAKE_CANARY_SUPABASE_ANON_KEY`, `SPELLWAKE_CANARY_EMAIL`, `SPELLWAKE_CANARY_PASSWORD`)

</details>

## License

Spellwake's original software and accompanying public documentation are available under the [MIT License](LICENSE), except where a separate license is identified. You may use, modify, redistribute, and sell copies of the covered code, including in closed-source forks, subject to the license's notice requirements.

The MIT grant excludes the Spellwake name, logos, and branding, as well as artwork, cosmetic assets, and internal documentation held in the separate private repositories. Third-party material, including dependencies, bundled fonts, and separately licensed tools, remains subject to its own terms. The license does not grant rights to Magic: The Gathering materials, including card images, symbols, and card text or data obtained from or attributed to third parties. Spellwake is an independent project and is not endorsed or sponsored by Wizards of the Coast.
