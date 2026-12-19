# Rules Engine Declarative Benchmark Authoring Doctrine

Scaling Spellwake's declarative MTG rules-engine benchmark suite to **~16,500–25,500 deduplicated high-signal scenarios (and up to ~35,000 scenarios when intentionally expanding per-card phrasing breadth)** across `crates/contracts/catalogue-policy.v1.json` supported cards is **strictly high-leverage**—CI cost on public GitHub Actions is free, deterministic **8–12 shard pack-level LPT bin-packing** with lazy JSON loading keeps `dev` PR wall-clock around **~4.5–8.5 minutes** even at 25,000–35,000 cases, cohesive pack grouping (30–60 cases/pack) keeps uncompressed JSON around ~80–125 MB at 20k–25k cases (~155–195 MB at 35k), and declarative test fixtures have **zero impact on production engine complexity or runtime**.

**However, a massive benchmark suite only adds value if every scenario can reliably catch a broken engine implementation.** The single biggest risk at scale is **false confidence**: green tests that pass while the mechanic they claim to test is broken, missing, or short-circuited by runner heuristics.

Every engineer and automation authoring, migrating, or reviewing benchmarks in `tests/domains/rules-engine/benchmarks/` **must follow these 10 non-negotiable rules**:

---

## The 10 Non-Negotiable Benchmark Rules

### 1. Zero Prose-Driven Execution Semantics
- `title`, `summary`, `name`, `action.description`, and `invariants` are **human documentation only**.
- New benchmarks must **never** rely on the runner parsing natural-language descriptions to infer commander status, `X` values, copy donors, modal choices, replacement order, library padding, or attacker targets.
- Every game-affecting input must be an **explicit structured JSON field** (`is_commander`, `x_value`, `target`, `choices`, `counters`, `starting_life`, `table_variant`, `teams`, `range_of_influence`).
- **Litmus test:** Stripping all prose strings to `"step"` must produce the **exact same command and event trace**.

### 2. Expected Assertions Must Never Influence Setup
- Checkpoint assertions inspect state; they must **never** alter `GameSeed`, library padding, commander designation, or starting phase.
- If a test needs cards in a library, declare them explicitly in `initial_state.objects`.

### 3. Paired Positive & Negative Controls for Every Rule Boundary
- Testing only a rejection (`action-rejected`) proves nothing if the action was already illegal for an unrelated reason (e.g., pitching a colorless `Island` to `Force of Will` rejects even if `Yasharn` is broken).
- Testing only a success (`Myr Superion` cast with Elf mana) proves nothing if the restriction isn't enforced (must also test rejection with Forest mana).
- Every restriction, prohibition, tax, replacement, or visibility benchmark must include **both** sides of the boundary—or assert the exact distinguishing state change (e.g., an intermediate checkpoint showing state *before* a second effect reverses it).

### 4. Strict Schema, Persisted `strict_mode`, Explicit Operands, and Zero Silent Skips
- Every new benchmark pack MUST declare `"strict_mode": true` at the top level (legacy baseline packs default to `false` only when grandfathered), and `passing_declarative_benchmarks_pass_live_engine` MUST enforce `strict_mode` on every promoted pack so runner heuristics can never silently re-enable after promotion.
- The validator (`scripts/rules_benchmarks.py`) and runner (`rules_benchmarks_runner.rs`) must **fail loudly** on:
  - Missing or unrecognized assertion operands (e.g., `game-result` without valid `winner` or `result`, never silently passing on unknown keys like `draw: true`).
  - Integer overflows against Rust types (`team_id` outside `0..=255`, `range_of_influence` outside `1..=255`).
  - Unused card definitions in `cards` (zero dead card bloat).
  - Case `rules` entries absent from `rules_edition.cited_rules`.
  - Excluded non-engine card printings per `crates/contracts/catalogue-policy.v1.json` (`art_series`, `vanguard`, `digital`/non-paper Alchemy printings, `minigame`, excluded display/trophy sets). *(Official Un-sets `ugl`/`und`/`unf`/`unh`/`ust`, Acorn/Silver-border, `sunf` Sticker Sheets, Mystery Booster playtest `cmb1`/`cmb2`/`mb2`, Planechase `planar`, Archenemy `scheme`, and PvE Challenge decks ARE engine-supported and allowed!)*

### 5. Never Promote Without Live Strict Execution
- The normal CI gate (`passing_declarative_benchmarks_pass_live_engine`) intentionally skips `execution_status: "pending-engine"` files, and print-only audits do not fail CI.
- **Never** assume a green `cargo test` executed newly added `pending-engine` files.
- Always run the strict qualification harness (`qualify_selected_benchmarks_strict` with `SPELLWAKE_QUALIFY_BENCHMARKS=...`), which executes every selected case, fails nonzero if zero cases match or any case fails, and only promote files to `"passing"` with an honest `execution_receipt` once 100% of their cases pass live.
- **Hard `pending-engine` WIP cap (≤300–500 committed cases in-repo):** Never commit thousands of unexecuted `pending-engine` cases into the repository where schema/CR changes silently rot them. Keep unexecuted wave queues in staging/planning until actively being burned down to `passing`, and ensure every committed pending file tracks a concrete engine capability blocker.

### 6. Keep the Actual Rules Engine 100% Clean
- **Never** add card-specific hacks, test-only shortcuts, or fixture workarounds to `crates/engine/`.
- Engine changes driven by failing benchmarks must implement **general Comprehensive Rules semantics** through production-supported `GameCommand`s and state transitions.
- Runner conveniences stay strictly in test infrastructure (`crates/card_programs/tests/`).

### 7. Verify Every Cited CR Number Against the Pinned Edition & Plan Painless Migrations
- Always verify every cited Comprehensive Rules sub-number against the exact edition pinned in `rules_edition.edition` (currently `MTG Comprehensive Rules (2026-09-25)`). CR sub-rule numbering shifts across editions (e.g., reversing illegal actions is `733.1`, ending the turn is `724.1`, 2HG starting life is `810.4`, dependency loops are `613.8b`, indirect phasing is `702.26g`).
- At 10,000–35,000 scale, allow **per-pack `rules_edition` pinning** backed by a checked-in `tests/domains/rules-engine/benchmarks/cr-edition-map.json` + `scripts/migrate_cr_edition.py` so annual WotC CR renumberings never force 1,000-file churn commits—re-verify and update only packs citing substantively changed rules.

### 8. Verify Playable Card Data & Legal Initial States
- Card data resolved from bulk Scryfall snapshots must follow `crates/contracts/catalogue-policy.v1.json`: strictly filter out `Excluded` printings (`art_series`, `vanguard`, `digital`/non-paper/Alchemy, `minigame`, non-collector display memorabilia), while supporting all `Collectible` (including official Un-sets, Acorn/Silver-border, Sticker Sheets, and Mystery Booster playtest cards) and `InGameOnly` (`planar`, `scheme`, `token`, `emblem`, PvE challenge) engine objects.
- Direct battlefield seeding bypasses ETB triggers and ETB replacement counters: `0/0` creatures that enter with counters (like `Reyhan, Last of the Abzan` or Hydras) must explicitly seed their `counters` in `initial_state.objects` or they will die immediately to CR 704.5f SBAs.
- Respect phase transitions (CR 500.5 empties floating mana between steps—use lands/mana sources across step transitions).

### 9. Mutation-Test Every Assertion Family
- Whenever adding a new assertion kind to `rules_benchmarks_runner.rs`, add a negative-control mutation test proving that an intentionally wrong expected value **fails for the intended reason**.

### 10. Intentional Breadth (Up to 35,000 Target), Clean-Room Provenance & Pack-Level LPT Sharding
- **Intentional Per-Card Phrasing Breadth, Never Blind Boilerplate:** Because Spellwake compiles every card live through `oracle_compiler → v2_lowering → crates/engine`, intentionally going broad—testing distinct cards and multiple interaction angles on the same card—repeatedly catches parser, lowering, and trigger bugs that conservative suites miss. Every added scenario must still pass the **4-Question Admission Gate** (at least one must be true):
  1. Exercises a **distinct card, Oracle phrasing, or distinct interaction angle** not yet verified in live gameplay, OR
  2. Exercises a **distinct CR sub-rule, timing window, layer dependency, replacement chain, or multiplayer seat boundary**, OR
  3. Serves as a **paired negative/disruption control** for a positive scenario (Rule #3), OR
  4. Reproduces a **verified real-world bug report** (Spellwake report, MTGO/MTGA archive, or external engine regression).
  Prioritize Core CR / tournament-legal mechanics before Un-set/Playtest/Subgame novelty cards so production engine priorities stay clean.
- **Two-Tier 100%-Catalog Architecture (No JSON Bloat or Golden-File Lock-In):** Use **Tier A** (this curated `.benchmark.json` suite, up to ~35,000 scenarios) for every non-trivial card phrasing, multi-card interaction, CR sub-rule, collision pair, combo, and bug regression. Cover the remaining long-tail / functional-clone cards via **Tier B** (`crates/card_programs/tests/catalog_behavioral_probes.rs` — an automated Rust behavioral-probe harness reading the single canonical catalog, driving cards through `legal_actions()`, and asserting non-noop resolution + SBA/object-conservation invariants across all 34,911 cards in ~15 KB of Rust).
- **Clean-Room Provenance:** Author every benchmark scenario, setup, and assertion cleanly from the Comprehensive Rules and card oracle text; never paste third-party GPL, CC BY-NC-SA, or NC-restricted test code or question prose into MIT-licensed repository files.
- **Pack Density & Runner Modularization:** Group **30–60 related scenarios per `.benchmark.json` file** (~400–800 files at 20,000–35,000 cases, reusing shared `cards` definitions per pack). Keep `rules_benchmarks_runner.rs` modular under `crates/card_programs/tests/rules_benchmarks/` (`schema`, `cards`, `setup`, `actions`, `decisions`, `assertions`, `sharding`, `tests`).
- **Deterministic Pack-Level LPT Sharding & Completeness Guard:** Once the passing suite crosses ~2,000 cases, shard `passing_declarative_benchmarks_pass_live_engine` via `SPELLWAKE_BENCHMARK_SHARD=<1-based-idx>/<total>` across **8–12 shards** (respecting GitHub Free/Public's 20-concurrent-job cap) using **pack-level Longest-Processing-Time (LPT) bin-packing with lazy JSON loading** (parsing full JSON bodies ONLY for packs assigned to the active shard—cutting RAM by >10× and preserving `compiled_program_cache()` locality). Pair sharded CI runs with a mandatory fan-in completeness check (`SPELLWAKE_BENCHMARK_SHARD_RECEIPT`) proving all `N/N` shards ran on the identical corpus hash (or verified staging reuse) and `sum(executed_cases) == total_passing_cases`.
