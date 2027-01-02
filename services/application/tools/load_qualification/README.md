# Mixed-workload capacity qualification

Run from the repository root with Python 3.11+ and uv. The test suite runs a
50-player HTTP/SSE smoke against an in-process loopback server, including an
opening choice, commands, reconnects, JSON, Markdown and failure injection.

```sh
tool=services/application/tools/load_qualification
module=services.application.tools.load_qualification
uv run --no-project --with-requirements "$tool/requirements.txt" python -m unittest -v "$module.test_qualification"
```

## Local Small run

Use Linux with a local Docker daemon, Bun, Cargo and the same native runtime
cache as [the interaction lab](../../../../scripts/interaction-lab.ts). This
includes the Commander manifest and pin, metadata, oracle catalogue, creature
vocabulary and the trusted data-only `local-catalog-seed.dump` from
[local reset](../../../../scripts/local-reset.ts). The harness never runs reset.
Install the [disposable project helper](../disposable_supabase.py)'s pinned
Supabase CLI 2.122.0 at `services/application/target/tools/supabase-v2.122.0/supabase`.
Allow at least 32768 file descriptors for the driver and proxy, plus enough
host memory for each replica's native catalogue.

```sh
cargo build --locked --release --manifest-path services/application/Cargo.toml --bin application_api
uv run --no-project --with-requirements "$tool/requirements.txt" python -m "$module" \
  --mode local-small --smoke --out-json smoke.json
uv run --no-project --with-requirements "$tool/requirements.txt" python -m "$module" \
  --mode local-small --replicas 3 --stages 1000,3000,6000,9000 \
  --burst-reconnect --out-json capacity.json > capacity.md
```

Every run owns a fresh UUID-named loopback Supabase project. The helper
applies repository migrations, verifies Docker ownership and listener bindings,
and stops the processes and removes the project and volumes on exit. Ctrl-C
interrupts provisioning before the async driver starts and runs the same
project cleanup as a normal exit. Private
CLI and API diagnostics remain under the ignored application target directory.
Only the new empty project's catalogue is restored. Before seeding accounts,
the harness limits Postgres to two CPUs, 2 GiB with no additional swap, 512 MiB
shared buffers and [90 connections](https://supabase.com/docs/guides/platform/compute-and-disk#database-connections).
Authenticated and anonymous statement timeouts are 8 s and 3 s respectively.

The proxy assigns distinct local client addresses and keeps both seats on one
RAM owner. The external moderation provider gets a loopback allow response for
synthetic names. The real Auth hook and verification flow issue distinct
sessions with a one-day lifetime and a raised local OTP quota. Players register
and import the multiplayer test deck (Ayara and 99 Swamps) via the API.
Up to 50 extra open tables keep the event directory populated. Setup and
catalogue compilation are outside the timed stages.

## Dedicated target

**This writes real presence, decks, tables and matches.** Provision a disposable
roster in an isolated environment with gameplay enabled. Use one fresh, active
account per player with a valid bearer lasting through the run, an owned legal
open Commander deck revision and no active game. Use the simple local test
deck so the driver can answer every decision. Supply the target's Commander
format ID and the `duel_1v1` v1 table profile ID. Store this JSON outside the
checkout with owner-only permissions. Repeat the player object up to peak CCU.

```json
{
  "formatId": "<format UUID>",
  "tableProfileRevisionId": "<profile UUID>",
  "players": [{"token": "<player bearer>", "deckRevisionId": "<revision UUID>"}]
}
```

```sh
uv run --no-project --with-requirements "$tool/requirements.txt" python -m "$module" \
  --mode target --api-url https://load.example --players "$ROSTER" \
  --smoke --burst-reconnect --out-json smoke.json
```

Only bare HTTPS origins and HTTP loopback are accepted. Redirects and ambient
HTTP proxies are disabled. Known production domains (including the Fly API
origin) and all non-loopback IPv4 and IPv6 literals require an explicit
`--allow-production`. Use canonical IP notation. The guard checks hostnames,
so verify the destination of any custom DNS alias before running.
Target mode never seeds, resets, or accesses a database.
Restore your dedicated environment between trials. Source-IP rate limits
apply to the driver, including the shared authenticated IP ceiling. A 429
invalidates the run. Check gateway limits before attributing it to Postgres.

## Reading a run

* The default ramp adds users over 120 seconds per stage. Earlier users and
  streams stay connected. The 180-second hold begins once all sessions are
  distinct and active and all expected streams deliver valid snapshots.
  Override with `--ramp-seconds` and `--seconds`. Smoke uses 50 users, a
  two-second ramp, faster browsing and actions, and a five-second hold.
* Each ten players contribute eight browsers and one two-seat game. Remaining
  players browse. Everyone sends presence on arrival and every 65 seconds.
  Browsers poll `/v1/events` every ten seconds plus response time and rotate
  through account, decks, inventory, cosmetics, varied card searches, shop and
  social status halfway between polls. They create a deck every 30 cycles.
* Pairs create, join and ready a table, wait for the five-second countdown,
  start the game and resolve play/draw. Both seats consume native POST streams.
  They keep hands, play offered lands, pass priority and answer simple decisions
  after 2–4 seconds. During each hold both streams must advance and each
  game must receive at least two acknowledgements matching the request ID,
  acting seat and successor basis. Allow enough hold time for both actions.
  A stream that stops advancing for 15 seconds trips the breaker even if
  keepalive comments continue.
* The optional halfway reconnect wave sends concurrent `GET /v1/session`
  requests for 10% of players against the eight session workers per replica.
  Each session must return the original active account. SSE streams stay open.
* Each route table covers ramp plus hold, including the final health and
  telemetry collection interval. Breaker windows continue across stage
  boundaries. Consecutive SQL deltas share one boundary snapshot.
  The JSON also splits out steady
  load and the reconnect wave. RPS counts completed HTTP responses and one
  handshake per stream. Latencies are nearest-rank milliseconds rounded up,
  through body completion or SSE headers. 429 and 503 are subsets of 4xx and
  5xx. Health probes are separate from traffic statistics.
* The breaker checks one-second windows, the stage, steady load and reconnect
  latency. Defaults are `--max-5xx-pct 0.5` and `--max-p95-ms 1500`.
  Health is checked before, during and after each stage. Failed prerequisites,
  rejected requests, transport errors, silent or dropped streams, invalid
  payloads and missing commands also fail closed. Exit 1 stops subsequent
  stages, cancels traffic and reports authenticated CCU at detection plus the
  failing route or largest contributor to the breached threshold.
* Local telemetry uses the owned container's Unix socket via Docker. No
  database credentials are needed. The report ranks ten statement deltas by
  execution time with query IDs and operation names, excluding raw SQL and
  unrelated roles. CPU, RAM and active/total connections are sampled peaks.
  Docker CPU can approach 200% across two cores.

A smoke run checks the driver. To qualify 9,000 CCU, repeat the entire ramp
and inspect the 9,000-player hold, 1,800 streams, 900 active games, error
rates and reconnect results. Keep the commit, snapshot, host and replica count
fixed across comparisons. Check generator and proxy saturation independently.
The local envelope approximates the database budget. Shared CPU scheduling,
disk IOPS, network latency, pooling and billing differ on hosted Supabase.
Confirm results in a dedicated hosted environment before making a capacity claim.
