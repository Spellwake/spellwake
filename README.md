# Spellwake

An unofficial digital tabletop for Magic: The Gathering, powered by a deterministic Rust rules engine, a Postgres 17 / Supabase API, and a Three.js WebGL2 client built with React and Tauri.

- **Website:** [spellwake.com](https://spellwake.com)
- **Web App:** [app.spellwake.com](https://app.spellwake.com)

Use Bun 1.3.11 and the Rust toolchain pinned in `rust-toolchain.toml`. Run `bun install --frozen-lockfile`, `bun run play:check`, `bun run play:test`, and `cargo test --workspace` for source checks. Runtime artwork is supplied separately and is not included in this repository.

## Build & Card Support

[![Multi-OS Release](https://github.com/Spellwake/spellwake/actions/workflows/tauri.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/tauri.yml)
[![Rust](https://github.com/Spellwake/spellwake/actions/workflows/rust.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/rust.yml)
[![Application API](https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml)
[![Domain Health](https://github.com/Spellwake/spellwake/actions/workflows/domain-health.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/domain-health.yml)
[![Catalog Refresh](https://github.com/Spellwake/spellwake/actions/workflows/catalog-refresh.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/catalog-refresh.yml)

![Parser Strict Parse](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-ast.svg)
![Rules Engine](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-engine.svg)
![Rules Benchmarks](https://raw.githubusercontent.com/Spellwake/spellwake/badges/rules-engine-benchmarks.svg)

## Verification Pillars

Every test suite and benchmark manifest is registered under [`tests/`](tests/README.md) via [`tests/registry.json`](tests/registry.json) and reported automatically by CI (zero-test runs never report green):

| Pillar | What It Verifies | Status / Coverage |
| --- | --- | --- |
| **Oracle Parser (Stage 1)** | Strict parse (zero `ParseFailureAst`, `allow_tabletop_honor_system=false`), full-corpus audit, and permanent real-card semantic suite. | ![Parser Strict Parse](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-ast.svg) |
| **Rules Engine & Benchmarks (Stage 2/3)** | Deterministic rules-engine regression tests, end-to-end playable card support, and declarative MTG interaction benchmarks (`tests/domains/rules-engine/benchmarks/`). | ![Rules Engine](https://raw.githubusercontent.com/Spellwake/spellwake/badges/card-support-engine.svg) ![Rules Benchmarks](https://raw.githubusercontent.com/Spellwake/spellwake/badges/rules-engine-benchmarks.svg) |
| **Application API & Postgres Integrity** | Isolated Postgres 17 RLS/RPC integrity, Stripe checkout/webhook settlement, Patreon linking/entitlements, matchmaking/rooms, trades/marketplace, predictions, cosmetics, and offline AI bot quotas. | [![Application API](https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml/badge.svg?branch=main)](https://github.com/Spellwake/spellwake/actions/workflows/application-api.yml) |
| **Frontend, 3D Tabletop & Browser E2E** | Strict TypeScript checks (`play:check`), Bun unit tests (`play:test`), Three.js WebGL2 tabletop benchmarks (`play:qualify-3d`), multi-viewport responsive layouts (`play:qualify-responsive`), and Playwright browser E2E suites per domain. | ![Rendering CI](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-rendering.svg) |

Run the permanent real-card semantic suite or full-corpus Stage 1 / Stage 2 auditors locally:

```sh
RUST_MIN_STACK=134217728 cargo test --locked -p spellwake-oracle-compiler --test anti_gaming_integrity_gate --test v2_compositional_suite --test custom_card_composability_suite -- --nocapture
RUST_MIN_STACK=134217728 cargo run --locked --release -p spellwake-oracle-compiler --bin spellwake-oracle-audit -- audit-corpus --snapshot <oracle-cards.jsonl.gz> --vocab <creature-vocabulary.input.json> --max-critical 0
RUST_MIN_STACK=134217728 cargo run --locked --release -p spellwake-card-programs --bin spellwake-engine-audit -- --snapshot <default-cards.jsonl.gz> --vocab <creature-vocabulary.input.json>
```

## System Health

All 15 domain suites run automatically on `main` and daily CI (`badges` branch), covering Rust unit tests, isolated Postgres 17 RLS/RPC checks, and Playwright browser E2E suites.

| Domain | Scope | CI |
| --- | --- | --- |
| **Account & Auth** | OTP/OAuth sign-in, onboarding, sessions, preferences, deletion | ![Account & Auth](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-account-auth.svg) |
| **AI Bots** | Offline bot runtime, prompt/schema contracts, Postgres quotas/slots | ![AI Bots](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-ai.svg) |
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
| **Rules Engine** | Mechanics regression suite and interaction benchmarks | ![Rules Engine](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-rules-engine.svg) |
| **Social & Messaging** | Friends, direct messages, read receipts, match notifications | ![Social & Messaging](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-social.svg) |
| **Stripe** | Webhooks, checkout, settlement, billing portal, contracts | ![Stripe](https://raw.githubusercontent.com/Spellwake/spellwake/badges/health-stripe.svg) |

---

Source code is licensed under the [MIT License](LICENSE); Spellwake branding, logos, and private artwork repositories are excluded.
Spellwake is an independent project and is not affiliated with, endorsed, or sponsored by Wizards of the Coast.
