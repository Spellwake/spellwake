# Spellwake Testing and Benchmark Infrastructure

Spellwake keeps unit and crate integration tests colocated with their owning Cargo crates, services, and Bun workspaces, while organizing all domain suite manifests, subdomains, cross-system fixtures, reference comparisons, and declarative benchmarks under `tests/`.

## Directory Layout

```text
tests/
  README.md                        # This guide
  registry.json                    # Master index of all 15 domain suites and benchmark roots
  domains/                         # One directory per Spellwake domain
    patreon/suite.json             # Active: oauth-association, webhook-intake, membership-refresh, financial-integrity
    stripe/suite.json              # Active: webhooks, checkout, settlement, purchase contracts
    matchmaking/suite.json         # Active: intents, formats, lobbies, rooms, invitations
    predictions/suite.json         # Active: price ingestion, orders, publication, resolution
    market/suite.json              # Active: listings, trades, pack shop, inventory
    cosmetics/suite.json           # Active: card backs, sleeves, dice, playmats and pets
    account-auth/suite.json        # Active: sign-in-and-sessions, onboarding-and-profile, account-deletion
    decks-collection/suite.json    # Active: deck-shelf-and-builder, deck-import, card-collection, pack-opening
    custom-cards/suite.json        # Active: compiler-and-ast, studio-and-vault, export-and-import, patron-play-gate
    social/suite.json              # Active: friends-and-contacts, direct-messages, read-receipts-and-notifications
    league-progression/suite.json  # Active: standings-and-ranks, season-and-quests, match-history-and-replays
    rendering/suite.json           # Active: 3d-tabletop (WebGL2 benchmark), ui-responsive (12x3), component-gallery
    oracle-parser/suite.json       # Automated daily Scryfall polling + real-card semantic suite
    rules-engine/
      suite.json                   # Active: unit/layer tests, Stage 3 E2E suites, soak fuzz, and interaction benchmarks
      benchmarks/
        schema.json                # JSON Schema for declarative MTG rules interaction benchmarks
        casting-and-costs/
          affinity-x-converge-storm-stolen-miracle-and-mayhem-adventures.benchmark.json
          alternative-costs-601-2g-hickory-woodlot-and-keyword-granter-sac.benchmark.json
          cost-lockin-601-2f-and-phyrexian-compleated-601-2b.benchmark.json
          cost-reductions-kicker-sacrifice-led-and-workhorse-convoke.benchmark.json
          lier-adventures-flashback-x-mv-and-life-payment-locks.benchmark.json
          panglacial-wurm-selvala-rollback.benchmark.json
          payment-order-halo-fountain-permission-stacking-powerbalance-and-search.benchmark.json
          pre-cast-legality-split-jumpstart-and-cascade-layouts.benchmark.json
          trinisphere-kci-and-bone-splinters.benchmark.json
          villainous-choice-unless-costs-exotic-orchard-and-put-cast-play.benchmark.json
        combat-and-sba/
          bolt-the-tarmogoyf-and-sba-timing.benchmark.json
          combat-damage-division-arcbond-redirect-annihilator-and-poison-stacking.benchmark.json
          deathtouch-trample-lifelink-and-sba.benchmark.json
          double-strike-trample-indestructible-vs-protection-adeline-and-progenitus.benchmark.json
          exquisite-archangel-darkness-crystal-and-double-negative-sbas.benchmark.json
          firebending-combat-windows-goad-requirements-and-banding.benchmark.json
          flash-foliage-crafty-mobilize-creature-planeswalkers-and-attacking-puts.benchmark.json
          sba-loops-saga-assault-suit-role-tokens-and-soulless-one-cda.benchmark.json
          trample-damage-doubling-and-life-exchange-locks.benchmark.json
          trample-deathtouch-double-strike-vs-protection-and-sba-counters.benchmark.json
          undying-lki-sba-mid-combat-strike-and-siege-battles.benchmark.json
        copy-effects/
          bestow-three-dog-mutate-walkers-saga-mutate-and-copy-status.benchmark.json
          card-copy-zones-permanent-spell-tokens-and-panglacial-copy.benchmark.json
          clone-and-copyable-values.benchmark.json
          copiable-exceptions-face-down-layer1b-morph-mutate-and-tdfc-tokens.benchmark.json
          dfc-transform-copies-monstrous-designations-and-face-down-layer1a.benchmark.json
          paradigm-702-192a-panoptic-mirror-linked-and-cast-vs-resolution-choices.benchmark.json
          preparation-room-and-prototype-copy-semantics.benchmark.json
          princess-yue-orvar-mirage-saga-and-earthbending-copies.benchmark.json
          spell-copies-splice-overload-impending-and-ertais-meddling.benchmark.json
          thespians-stage-moon-and-copy-chain-layer1.benchmark.json
        layers-and-sagas/
          blood-moon-urborg-dependency-and-pt-switch.benchmark.json
          deadpool-layer3-text-swaps-swirl-and-volraths-licid.benchmark.json
          dralnus-crusade-non-transitive-dependency-devoid-kindred-and-layer3-vs-4.benchmark.json
          humility-opalescence-timestamps.benchmark.json
          kudo-layer7b-after-layer6-toph-dependency-and-color-timestamps.benchmark.json
          layer4-dependencies-gods-aetherspark-ashaya-and-magus-moon.benchmark.json
          layer6-timestamps-xui-fit-inkmoth-gravity-sphere-and-kardur-611-2c.benchmark.json
          layer7-sublayers-cdas-saga-tba-doubling-and-worldspine-hushbringer.benchmark.json
          read-ahead-sagas-mutual-dependency-and-counter-timestamps.benchmark.json
          static-timestamps-layer6-after-layer4-and-batching-text.benchmark.json
          stations-timestamps-bello-impending-and-xu-ifit-grist-306-5b.benchmark.json
          tifa-about-face-layer7d-keyword-counter-timestamps-and-arixmethes-toxicrene.benchmark.json
          urzas-saga-blood-moon.benchmark.json
        replacement-effects/
          academy-manufactor-token-replacements-and-miirym-sequential-doubling.benchmark.json
          collective-inferno-double-and-imposter-mech-redirect.benchmark.json
          draw-discard-dredge-and-prevention-ordering-replacements.benchmark.json
          etb-lookahead-god-devotion-echoing-deeps-hexproof-counters-and-exile-sacrifice.benchmark.json
          lookahead-614-12-volraths-shapeshifter-clone-and-multiversal-passage-blood-moon.benchmark.json
          quantum-riddler-alms-collector-pariah-sivvi-and-chains-sylvan-library.benchmark.json
          rain-of-gore-kalitas-and-angraths-marauders.benchmark.json
          ranar-samurai-crafty-cutpurse-brenard-manufactor-mobilize-and-rip-self-exile.benchmark.json
          replacement-priority-616-1-chain-and-unpreventable-615-12.benchmark.json
          rest-in-peace-and-doubling-season.benchmark.json
        stack-and-priority/
          extra-turns-lifo-leonin-arbiter-priority-and-target-counting.benchmark.json
          farewell-mode-order-pyroblast-vs-reb-lki-lifelink-and-branch-mana-triggers.benchmark.json
          manifest-priority-reset-deflecting-swat-redirect-and-beating-split-second.benchmark.json
          sequential-copy-fizzles-countered-sevinne-approach-and-no-priority-windows.benchmark.json
          split-second-and-apnap-triggers.benchmark.json
          ulalek-copy-order-and-aeon-engine-apnap.benchmark.json
          untargeted-resolution-choices-phasing-target-persistence-and-non-hexproof-protection.benchmark.json
        state-triggers-and-loops/
          caged-sun-mana-loop-and-transcendence-lichs-mastery.benchmark.json
          endangered-armodon-mandatory-loop.benchmark.json
          fragmented-loops-optional-exits-and-state-trigger-stifle.benchmark.json
        triggers-and-timing/
          cast-ownership-multi-storm-doppelgang-and-trigger-doublers.benchmark.json
          cleanup-commander-sba-overkill-lki-aetherspark-equipment-and-linked-spy-kit.benchmark.json
          cleanup-step-sba-before-necromancy-earthbend-negative-clamp-and-koh-linked-abilities.benchmark.json
          cleanup-step-triggers-zidane-mirage-tower-and-gitrog-orims-chant.benchmark.json
          cross-player-two-part-apnap-trigger-stacking.benchmark.json
          end-step-delayed-triggers-and-oblivion-ring.benchmark.json
          intervening-if-transform-limits-mutate-phage-and-valakut-mind-bend.benchmark.json
          look-back-triggers-delayed-control-and-cascade-exile.benchmark.json
          once-each-turn-limits-birgi-apnap-intervening-vs-trailing-if-and-cat-reflex.benchmark.json
          reflexive-persist-miracle-random-discard-braid-copy-and-linked-summation.benchmark.json
          token-exile-cavalier-vs-gerrard-yorion-steal-willbreaker-and-multiplayer-phasing.benchmark.json
          zone-change-triggers-leaves-graveyard-same-zone-shufflers-and-mayhem-devil.benchmark.json
        zones-and-special-actions/
          commander-zone-changes-commanderness-meld-and-mutate-traps.benchmark.json
          exile-ownership-re-exile-multiplayer-leave-and-aura-protection.benchmark.json
          instant-sorcery-battlefield-bars-suspended-lands-max-speed-and-lotus-vale.benchmark.json
          mdfc-graveyard-flicker-nameless-objects-animate-dead-stifle-and-suspend-haste.benchmark.json
          modern-special-actions-116-2-under-split-second.benchmark.json
          multiplayer-departure-800-4-phased-exilers-piles-700-3-and-bare-subtypes-109-2.benchmark.json
          name-stickers-across-public-zones-and-karn-restart-companions.benchmark.json
          ozolith-skullbriar-out-of-time-and-opposition-wurm.benchmark.json
          threaten-phasing-summoning-sickness-and-vraska-non-planeswalker-ugin.benchmark.json
          zone-transitions-and-instant-suspend.benchmark.json
    ai/suite.json                  # Hold gameplay AI expansion until rules engine completes; offline quota/slot checks active
  catalogue/                       # Card catalogue fixtures and health/refresh unit tests
  reference/                       # Forge and XMage reference harnesses, evidence, and guards
  scenarios/                       # Low-level projection expectation fixtures
  support/                         # Shared CI vocabulary preparation and Rust contract cases
```

## Single Source of Truth

`tests/registry.json` and `tests/domains/<slug>/suite.json` are the authoritative definition of every domain and subdomain's checks. `scripts/health_checks.py` reads these manifests directly instead of hardcoding domain test commands in Python, and `.github/workflows/domain-health.yml` runs both unit/Postgres checks and browser E2E suites (`--include-browser-e2e`).

Honesty invariants enforced across all suites and badges:

1. A command that runs zero tests never reports green; it degrades to `unknown`.
2. Unqualified domains or subdomains never render green; domains with an unqualified subdomain degrade to `local-partial` (yellow) while surfacing the exact gap in `unqualifiedSubdomains`.
3. Preemptive rules benchmarks with `execution_status: "pending-engine"` are validated strictly against `schema.json`, counted honestly as pending, and never marked `passing` without an execution receipt.

## Common Commands

Validate the test registry, all 15 domain/subdomain manifests, and all Rules Engine benchmark specs:

```sh
python3 scripts/rules_benchmarks.py --list
```

Run domain health checks for one or more domains (add `--include-browser-e2e` to run Playwright browser suites too):

```sh
python3 scripts/health_checks.py --domain patreon --domain stripe --skip-db --include-browser-e2e --output work/health-status.json
```

Run standalone Playwright browser E2E and rendering benchmark suites directly:

```sh
bun run play:qualify-patreon
bun run play:qualify-stripe
bun run play:qualify-matchmaking
bun run play:qualify-predictions
bun run play:qualify-market
bun run play:qualify-auth
bun run play:qualify-collection
bun run play:qualify-custom-cards
bun run play:qualify-social
bun run play:qualify-league
bun run play:qualify-responsive
bun run play:qualify-3d
bun run controls:smoke
```

Run the suite/registry/benchmark validator unit tests:

```sh
python3 -m unittest discover -s tests/catalogue -p 'test_*.py'
```

## AI Deck Pool Ingestion, Reconciliation & Lending Edge-Case Suites

Dynamic AI deck ingestion (`EDHREC`, `MTGJSON v5`, `MTGTop8`, `MTGGoldfish`, and `Archidekt`), deterministic Commander bracket floors, legality pruning/reconciliation, multi-format pool querying (`select_ai_pool_deck`), and host-to-AI deck lending are covered across both Rust unit tests and transactional Postgres 17 SQL suites (registered in `tests/domains/ai/suite.json`):

```sh
# Rust parser, bracket floor, and pool selector unit tests
cargo test --locked --manifest-path services/application/Cargo.toml --lib automation_sync::ai_pool
cargo test --locked --manifest-path services/application/Cargo.toml --lib ai_system_pool
cargo test --locked --manifest-path services/application/Cargo.toml --lib commander_brackets

# Postgres 17 transactional SQL edge-case suites (rolled back automatically)
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f services/application/supabase/tests/ai_deck_pool_edge_cases.sql
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f services/application/supabase/tests/event_bot_lending.sql
```

Coverage includes:
- Malformed JSONB cast safety (`import_ai_pool_deck_v2`, `select_ai_pool_deck`) and SQL privilege / `SECURITY DEFINER` `search_path` checks.
- Card-name normalization (diacritics, smart quotes, single-slash split cards, exact-name vs. DFC front-face priority, trailing backslash safety).
- Commander, Partner, Background, Planeswalker, DFC front-face, Pauper Commander rarity, Oathbreaker Planeswalker-only color identity, Tiny Leaders Reborn MV<=3 (fail-closed on `NULL`), Canadian Highlander 10-point manifest enforcement and points-revision pruning, Vintage restricted 1-of, and Oracle copy-limit exceptions.
- Deterministic Commander bracket floor clamping (Game Changers, MLD, extra turns, tutors, 2-card combos), pinned Commander legality reconciliation (`reconcile_ai_system_pool_legality`), `stage2_playable` deactivation, colorless `colorIdentity: []` filtering, UB toggles, Collection Welcome tier guards, and multi-bot host deck lending precedence without commander collisions.

## Adding a New Rules Engine Interaction Benchmark

1. Pick or create a `kebab-case` category folder under `tests/domains/rules-engine/benchmarks/` (for example, `layers-and-sagas/`, `stack-and-priority/`, `replacement-effects/`, `copy-effects/`, `combat-and-sba/`).
2. Add `<interaction-slug>.benchmark.json` matching `tests/domains/rules-engine/benchmarks/schema.json` with verified Scryfall `oracle_id`s, pinned MTG Comprehensive Rules citations, and alphabetically sorted `required_capabilities`.
3. Run `python3 scripts/rules_benchmarks.py --list` to verify schema compliance, CR citations, card references, and invariants.

### Running reported-card regressions

Run the complete reported-card category from the repository root:

```sh
python scripts/rules_benchmarks.py --category reported-cards --run-card-cases --list --output reported-card-results.json
```

Each result identifies the card, the precise interaction, its public source, and the native test. A failure identifies whether compilation stopped the case or a scenario assertion failed, and includes the native diagnostic. Exit code 1 means a scenario failed or the run could not be validated. An incomplete native run leaves the cases blocked. Without `--run-card-cases`, the registry command lists the native cases as ready. Domain health executes them on pushes, pull requests and the daily schedule, and includes the results in its archived JSON.

To add another regression, pin the card's Oracle faces in `domains/rules-engine/benchmarks/reported-cards/oracle-faces.json`, add a named Rust test to the adjacent `gameplay.rs`, and register the test, Oracle ID, source and expected behavior in `cases.json`. Give independent interactions separate test names, even when they share an Oracle ID. Run the category and inspect the affected case. The runner checks that the manifest and executed tests match exactly.

The original 63-card cohort uses Scryfall's November 30, 2026 Oracle snapshot (`oracle-cards-20261130100159.jsonl.gz`, SHA-256 `2304af3f79eda712a48eb89dbbbc8785585aafa524ffe4cb3a86b520829a7165`). The pinned subset and CI creature vocabulary support offline replay once Rust dependencies are available. The manifest preserves public report summaries where available. Several reports grouped cards under a symptom without supplying a game state. For those entries the scenario describes our representative regression. Results apply to the printed faces and two-seat engine state exercised by each test. Deck construction, multiplayer clients, and whole-card support require separate evidence.

The follow-up Oracle scenarios in `oracle_scenarios.rs` cover land-entry thresholds, mana production, landfall, life changes, token creation and counter replacements. Their manifest entries link to the card text used to derive the expected outcome. Tests with the same card may exercise different controllers, different mana sources or different starting zones. A single engine defect can fail several scenarios.
