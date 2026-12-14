# Crucible Format Operations Guide

`formats/crucible/manifest.json` is the **single source of truth** for Spellwake's **Crucible** rotating 60-card format. It drives:

- **Public JSON API:** `GET /v1/formats/crucible` (unauthenticated, rate-limited to `1 req/min` per IP, `Cache-Control: public, max-age=60`)
- **Public Info Page:** `spellwake.com/crucible`
- **Card Legality Sync:** Automatically published into `app.card_legality` by the 6-hour `scryfall_catalog` automation sync whenever the active `seasonId` or `banlist.revision` changes
- **Curated AI Decks:** Hand-curated lists in `formats/crucible/decks/*.json`, ingested into `app.ai_system_pool_entry` (`sourceProvider: "curated_seed"`) by daily `ai_system_pool` sync and auto-pruned whenever cards rotate out or get banned

---

## Target Card Pool Sizing (Historical Standard Benchmarks)

| Era / Pool | Active Sets | Unique Legal Cards | Feel |
| :--- | :--- | :--- | :--- |
| Post-rotation classic Standard (Fall low) | 5 sets | ~1,100–1,300 | Tight, synergy-driven |
| **Golden-Age Peak Standard** (*ISD–RTR–M13*, *THS–RTR–M14*, *LRW–SHM–ALA*) | **6–8 sets** | **~1,500–1,850** | **Sweet spot (Crucible target)** |
| **Crucible Season 1** (*THS + LRW/SHM + M11*) | **8 sets** | **1,671 legal (0 banned)** | Dead center of Golden-Age Peak |
| Modern 3-Year Standard (2023+) | 12–18 sets | ~3,000–4,200+ | Often feels like Pioneer Lite |

Aim for **6–8 sets (~1,300–1,850 unique cards)** per season across **4 staggered rotation units** (~20–30% turnover per quarter; 12-month / 4-quarter lifespan per incoming unit). Seasons 1 and 2 share the inaugural pool. Season 1 includes the December launch and Q1 2027. The `continuation` in the same manifest entry advances the season ID, label, and start date on April 1. It preserves the active sets, bans, and watchlist. `endsAt` applies to the shared pool, so `rotationQueue` and `nextRotationAt` point to Season 3 on July 1, 2027.

---

## 1. Queueing a Future Quarter, Preemptive Bans & Watchlists

Crucible aligns with Spellwake's UTC calendar quarters (`Jan 1`, `Apr 1`, `Jul 1`, `Oct 1` at `00:00:00Z`).

1. Schedule embargoed quarters with the private Crucible releases API. Keep unrevealed set codes and rulings out of this repository.
2. A public `to_be_announced` placeholder contains only the blocks that stay legal. If the next season is still unannounced on rotation day, the current season remains active.
3. After activation, published changes can be folded into the baseline manifest.

This example uses a hypothetical Season 3 rotation.

```json
{
  "seasonId": "2027-q3",
  "seasonLabel": "Season 3 · Q3 2027",
  "effectiveAt": "2027-07-01T00:00:00Z",
  "endsAt": "2027-10-01T00:00:00Z",
  "status": "scheduled",
  "blocks": [
    {
      "slot": "block-c",
      "name": "Shadowmoor Block",
      "era": "2008",
      "rotatesOutLabel": "Season 4 · Q4 2027 (Oct 1, 2027)",
      "rotatesOutAt": "2027-10-01T00:00:00Z",
      "sets": [
        { "code": "SHM", "name": "Shadowmoor", "releasedAt": "2008-05-02" },
        { "code": "EVE", "name": "Eventide", "releasedAt": "2008-07-25" }
      ]
    },
    {
      "slot": "block-b",
      "name": "Lorwyn Block",
      "era": "2007–2008",
      "rotatesOutLabel": "Season 5 · Q1 2028 (Jan 1, 2028)",
      "sets": [
        { "code": "LRW", "name": "Lorwyn", "releasedAt": "2007-10-12" },
        { "code": "MOR", "name": "Morningtide", "releasedAt": "2008-02-01" }
      ]
    },
    {
      "slot": "block-a",
      "name": "Innistrad Block",
      "era": "2011–2012",
      "rotatesOutLabel": "Season 7 · Q3 2028 (Jul 1, 2028)",
      "rotatesOutAt": "2028-07-01T00:00:00Z",
      "sets": [
        { "code": "ISD", "name": "Innistrad", "releasedAt": "2011-09-30" },
        { "code": "DKA", "name": "Dark Ascension", "releasedAt": "2012-02-03" },
        { "code": "AVR", "name": "Avacyn Restored", "releasedAt": "2012-05-04" }
      ]
    },
    {
      "slot": "core",
      "name": "Magic 2011",
      "era": "2010",
      "rotatesOutLabel": "Season 6 · Q2 2028 (Apr 1, 2028)",
      "sets": [
        { "code": "M11", "name": "Magic 2011", "releasedAt": "2010-07-16" }
      ]
    }
  ],
  "banlist": {
    "revision": "crucible-2027-q3-v1",
    "effectiveAt": "2027-07-01T00:00:00Z",
    "entries": [
      {
        "cardName": "Example Preemptive Ban",
        "reason": "Short public rationale shown on /crucible and in the public API."
      }
    ]
  },
  "watchlist": {
    "revision": "crucible-2027-q3-watchlist-v1",
    "effectiveAt": "2027-07-01T00:00:00Z",
    "entries": [
      {
        "cardName": "Example Preemptive Watchlist Card",
        "priority": "high",
        "reason": "Legal on Day 0, but closely monitored for potential mid-season action."
      }
    ]
  },
  "notes": "Innistrad replaces Theros alongside Shadowmoor, Lorwyn, and Magic 2011."
}
```

**What happens automatically once deployed:**
- **Before `effectiveAt`:** `GET /v1/formats/crucible` and `spellwake.com/crucible` show the active `banlist` + `watchlist` AND every queued quarter under `rotationQueue` with automatically computed `rotatingOutBlocks`, `rotatingOutSetCodes`, `stayingBlocks`, `incomingBlocks`, `incomingSetCodes`, `preliminaryBanlist` (`entries`, `addedBans`, `removedBans`), and `preliminaryWatchlist` (`entries`, `addedWatchlist`, `removedWatchlist`).
- **At `effectiveAt` (`00:00 UTC` on quarter day):** The API and info page flip to the new season automatically. Within 6 hours (at the next `scryfall_catalog` sync—or immediately if you trigger a manual reconcile wake), Postgres publishes the new `card_legality` revision and daily `ai_system_pool` auto-prunes rotated decks. Any card moved from the watchlist onto the banlist automatically drops off `watchlist.entries`.

---

## 2. Mid-Season Instant Bans & Embargoed Drops

Crucible uses **instant** mid-season bans (no public "upcoming ban" countdown)—next-season preemptive bans live in `rotationQueue[].preliminaryBanlist`, while mid-season B&R changes go live immediately on drop:

- **Direct instant ban:** Edit the active season's `banlist.entries` in `formats/crucible/manifest.json`, bump `banlist.revision` (e.g., `crucible-2027-q1-v3`), and add an announcement.
- **Embargoed private-DB drop:** Schedule a `ban_update` release in Postgres with `publish_at == effective_at`. It stays completely invisible until `publish_at`, then atomically updates `banlist`, strips newly banned cards from `watchlist`, and posts the announcement.
- **Publish to Postgres immediately instead of waiting for the 6-hour `scryfall_catalog` cron:** Trigger a manual reconcile wake:

```sh
curl -X POST "https://spellwake-api.fly.dev/v1/internal/reconcile" \
  -H "Content-Type: application/json" \
  -H "x-spellwake-reconcile: $SPELLWAKE_RECONCILE_SECRET" \
  -d '{"domains":["scryfall_catalog","ai_system_pool"]}'
```

---

## 4. Adding or Updating Hand-Curated AI Decks

1. Add a JSON deck under `formats/crucible/decks/<slug>.json`. Starter lists have 60 cards and no sideboard. Competitive lists have 60 cards and a 15-card sideboard. Collection Play draws only from starter lists during welcome milestones.
2. Tag each starter list with `welcome` in `archetypeTags`. Untagged curated lists import as competitive. Add matching metadata to `"curatedDecks"` in `formats/crucible/manifest.json`. This section is omitted from the public API response.
3. Register the `include_str!` entry in `EMBEDDED_DECK_FILES` in `services/application/src/crucible_format.rs`.
4. Run `cargo test --locked --manifest-path services/application/Cargo.toml --lib crucible` to verify tier counts, deck sizes, copy limits and bans. Rebuild the API to refresh the embedded lists.
5. On the next daily `06:00 UTC` `ai_system_pool` sync (or manual reconcile wake), valid curated decks are admitted via `app.import_ai_pool_deck_v2` (`sourceProvider: "curated_seed"`), and any older curated decks that contain rotated-out or banned cards are automatically deactivated.
