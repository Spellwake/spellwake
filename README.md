<div align="center">
  <a href="https://spellwake.com">
    <img src="https://app.spellwake.com/logo.svg" alt="Spellwake" width="84" />
  </a>
  <h1>Spellwake</h1>
  <p>
    An unofficial digital tabletop for Magic: The Gathering, powered by a deterministic Rust rules engine,
    a Postgres 17 / Supabase API, and a Three.js WebGL2 client built with React and Tauri.
  </p>
  <p>
    <a href="https://spellwake.com"><strong>Website</strong></a>
    &nbsp;&middot;&nbsp;
    <a href="https://app.spellwake.com"><strong>Play Now</strong></a>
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

Use Bun 1.3.11 and the Rust toolchain pinned in `rust-toolchain.toml`. Runtime artwork is supplied separately and is not included in this repository.

```sh
bun install --frozen-lockfile
bun run play:check
bun run play:test
cargo test --workspace
```

## Verification Pillars

Every test suite and benchmark manifest is registered under [`tests/`](tests/README.md) via [`tests/registry.json`](tests/registry.json) and reported automatically by CI (zero-test runs never report green):

| Pillar | What It Verifies | Status / Coverage |
| --- | --- | --- |
| **Oracle Parser (Stage 1)** | Strict parse (zero `ParseFailureAst`, `allow_tabletop_honor_system=false`), full-corpus audit, and permanent real-card semantic suite. | ![Parser Strict Parse](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-ast.svg) |
| **Rules Engine & Benchmarks (Stage 2/3)** | Full-corpus Stage 2 lowering across all canonical Scryfall buckets (including Tabletop Honor System, Stickers, Attractions, Planechase, Archenemy, Playtest, and Tokens), live `GameState` Stage 3 E2E regression suites, CR 613/616 layer/replacement stress tests, deterministic soak fuzzing, and declarative MTG interaction benchmarks (`tests/domains/rules-engine/benchmarks/`). | ![Rules Engine](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-engine.svg) ![Rules Benchmarks](https://raw.githubusercontent.com/Spellwake/spellwake/badges/rules-engine-benchmarks.svg) |
| **Application API & Postgres Integrity** | Isolated Postgres 17 RLS/RPC integrity, Stripe checkout/webhook settlement, Patreon linking/entitlements, matchmaking/rooms, trades/marketplace, predictions, cosmetics, AI system deck pool ingestion/reconciliation/lending, and offline AI bot quotas. | [![Application API](https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml) |
| **Frontend, 3D Tabletop & Browser E2E** | Strict TypeScript checks (`play:check`), Bun unit tests (`play:test`), Three.js WebGL2 tabletop benchmarks (`play:qualify-3d`), multi-viewport responsive layouts (`play:qualify-responsive`), and Playwright browser E2E suites per domain. | ![Rendering CI](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-rendering.svg) |

Run the permanent real-card semantic suite, full-corpus Stage 1 / Stage 2 auditors, or the AI deck pool ingestion and lending edge-case suites locally:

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

---

<p align="center">
  <sub>Source code is licensed under the <a href="LICENSE">MIT License</a>; Spellwake branding, logos, and private artwork repositories are excluded.</sub><br />
  <sub>Spellwake is an independent project and is not affiliated with, endorsed, or sponsored by Wizards of the Coast.</sub>
</p>
