import assert from "node:assert/strict";
import { isDeepStrictEqual } from "node:util";
import { setTimeout as wait } from "node:timers/promises";

// Response body listeners may complete out of order. Follow each real issued
// cursor instead of treating a sorted set of visible steps as a complete read.
function checkPage(data, asked, owner) {
  assert(isDeepStrictEqual(data.query, asked), "history query changed");
  const checkView = (view) => {
    assert.equal(view.viewerSeatId, owner);
    assert.equal(view.basis.gameId, asked.gameId);
    assert.equal(view.basis.contextId, asked.contextId);
  };
  if (asked.cursor) checkView(asked.cursor);
  assert.equal(data.viewerSeatId, owner);
  checkView(data.scannedThrough);
  const after = BigInt(asked.cursor?.throughEventSequence ?? "0");
  const through = BigInt(data.scannedThrough.throughEventSequence);
  assert.equal(typeof data.hasMore, "boolean");
  assert(through >= after && (!data.hasMore || through > after), "history stalled");
  assert(data.events.length <= Number(asked.limit));
  let previous = after;
  for (const event of data.events) {
    checkView(event);
    const sequence = BigInt(event.eventSequence);
    assert(sequence > previous && sequence <= through, "event outside scan");
    previous = sequence;
  }
  return through;
}

function checkTimeline(pages, checks) {
  const byStart = new Map();
  for (const page of pages) {
    const key = page.query.cursor?.token ?? null;
    const previous = byStart.get(key);
    if (previous) assert(isDeepStrictEqual(previous, page), "conflicting history retry");
    byStart.set(key, page);
  }
  let cursor = null;
  let count = 0;
  for (;;) {
    const key = cursor?.token ?? null;
    const page = byStart.get(key);
    assert(page, "incomplete history chain");
    assert(isDeepStrictEqual(cursor, page.query.cursor), "history anchor changed");
    byStart.delete(key);
    count++;
    cursor = page.scannedThrough;
    if (!page.hasMore) break;
  }
  assert.equal(byStart.size, 0, "disconnected history page");
  for (const [position] of checks)
    assert(BigInt(position) <= BigInt(cursor.throughEventSequence), "early history end");
  return { count, through: cursor.throughEventSequence };
}

// Only the foreground laboratory supervisor may restart the service. Keep
// the browser's next issued-cursor request intact until the same isolated
// endpoint has demonstrably gone away and returned with native play enabled.
function checkRestartLab(web, env, args) {
  assert.equal(web, "http://127.0.0.1:6204");
  assert.equal(env.SPELLWAKE_TEST_API_PORT, "18109");
  assert.equal(env.SPELLWAKE_TEST_SUPABASE_PORT, "47481");
  assert.match(env.SPELLWAKE_TEST_LAB_PROJECT ?? "", /^spellwake-audit-[a-f0-9]{8,24}$/);
  assert(args.includes("--prepublish") && !args.includes("--retry-history"));
}

const restartOrigin = "http://127.0.0.1:18109";
async function checkHealth() {
  try {
    const response = await fetch(restartOrigin + "/health", {
      signal: AbortSignal.timeout(2000),
      redirect: "error",
      credentials: "omit",
      cache: "no-store",
      headers: { connection: "close" },
    });
    const body = await response.json();
    return response.status === 200 && body.status === "success" &&
      body.data?.service === "spellwake-application" && body.data?.gameplayEnabled === true
      ? "up" : "unknown";
  } catch (error) {
    return error?.cause?.code === "ECONNREFUSED" ? "down" : "unknown";
  }
}

async function waitForRestart(request, owner, health = checkHealth, pause = wait, now = Date.now) {
  const query = request.postDataJSON();
  assert.equal(request.method(), "POST");
  assert.match(query.gameId, /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/);
  assert.equal(request.url(), restartOrigin + "/v1/games/" + query.gameId + "/history");
  assert.equal(query.cursor.viewerSeatId, owner);
  assert.equal(query.cursor.basis.gameId, query.gameId);
  assert.equal(query.cursor.basis.contextId, query.contextId);
  assert(BigInt(query.cursor.throughEventSequence) > 0n);
  assert.equal(await health(), "up", "expected a healthy isolated API before interruption");
  const deadline = now() + 95_000;
  console.log("ARCHIVE_RESTART_READY");
  for (const state of ["down", "up"]) {
    let count = 0;
    while (count < 2) {
      assert(now() < deadline, "isolated service did not transition to " + state);
      await pause(300);
      count = await health() === state ? count + 1 : 0;
    }
    console.log(state === "down" ? "ARCHIVE_RESTART_DOWN" : "ARCHIVE_RESTART_UP");
  }
  assert(isDeepStrictEqual(query, request.postDataJSON()), "history cursor changed while paused");
}

// Keep full and historical frames in separate namespaces even when the same
// player requests the same position twice during a disclosure switch.
export async function checkArchive(
  ctx,
  a,
  matchId,
  checks,
  { perspective, bothModes = false, renderHands = false, retryHistory = false, refreshSession = false } = {},
) {
  const { row, seats, has, label, bt, eventually, capture, web } = ctx;

  const owner = perspective ?? row(a).viewerSeatId;
  const steps = new Set(),
    frames = new Map();
  const renderedHands = async (a, o) => {
    const labels = await a
      .locator('button[aria-label*="hand"]')
      .evaluateAll((bs) => bs.map((b) => b.getAttribute("aria-label")));
    for (const u of o.players) {
      const seat = await a
        .locator('button[data-camera-seat="' + u.seatId + '"]')
        .evaluateAll((bs) => bs[0]?.getAttribute("aria-label"));
      if (u.eliminated) {
        if (!seat?.endsWith(", eliminated")) return false;
        continue;
      }
      if (!seat?.includes(", " + u.life + " life")) return false;
      const name = seat.match(/^View (.+?) board,/u)?.[1];
      if (!name) return false;
      const z = o.zones.find(
        (z) => z.zoneType === "hand" && z.ownerSeatId === u.seatId,
      );
      const names = labels
        .filter((x) => x.endsWith(", in " + name + " hand"))
        .sort();
      const expected = (z.objects ?? [])
        .map(
          (h) =>
            o.visibleObjects.find((x) => x.handle === h)?.identity
              ?.characteristics?.name +
            ", in " +
            name +
            " hand",
        )
        .sort();
      if (
        names.length !== expected.length ||
        names.some((label, i) => label !== expected[i])
      )
        return false;
      const hidden = labels.filter((x) => x === name + " hand card").length;
      if (hidden !== Number(z.hiddenCount ?? 0)) return false;
    }
    return true;
  };
  const errors = [], history = [];
  // Inject only the first read. Every subsequent page and all replay
  // snapshots must come from the real service in this same session.
  const historyPath = "**/v1/games/*/history";
  const restart = process.argv.includes("--restart-history") && seats[0] === a;
  if (restart) checkRestartLab(web, process.env, process.argv);
  let paused, resumed = false;
  const holdCursor = async route => {
    const request = route.request();
    if (paused || request.method() !== "POST" || !request.postDataJSON()?.cursor)
      return route.continue();
    paused = request;
    try {
      await waitForRestart(request, owner);
      await route.continue();
    } catch {
      errors.push(new Error("Isolated history restart failed"));
      await route.abort().catch(() => {});
    }
  };
  let interrupted, retried = false, observed = false;
  const interrupt = async (route) => {
    if (route.request().method() !== "POST" || interrupted) return route.continue();
    interrupted = route.request();
    await route.fulfill({
      status: 503,
      headers: { "access-control-allow-origin": new URL(web).origin },
      json: {
        status: "error",
        code: "unavailable",
        message: "Application service is temporarily unavailable",
      },
    });
  };
  const parseFrame = async (r) => {
    if (
      !r.url().includes("/v1/games/") ||
      !["/history", "/replay"].some((path) => r.url().endsWith(path))
    )
      return;
    if (retryHistory && r.request() === interrupted && r.status() === 503) {
      observed = true;
      return;
    }
    if (!r.ok()) {
      errors.push(new Error("Archive response " + r.status()));
      return;
    }
    try {
      const { data } = await r.json();
      if (r.url().includes("/history")) {
        if (retryHistory && !retried) {
          assert(observed);
          assert.equal(r.url(), interrupted.url());
          assert.deepEqual(r.request().postDataJSON(), interrupted.postDataJSON());
          retried = true;
          console.log("PASS same-session history retry", seats.indexOf(a));
        }
        checkPage(data, r.request().postDataJSON(), owner);
        if (restart && r.request() === paused) resumed = true;
        history.push(data);
        for (const e of data.events) steps.add(String(e.eventSequence));
      }
      if (r.url().includes("/replay")) {
        const asked = r.request().postDataJSON();
        assert.equal(asked.perspectiveSeatId, owner);
        assert.deepEqual(data.request, asked);
        assert.equal(data.snapshot.viewerSeatId, owner);
        assert.equal(data.snapshot.throughEventSequence, asked.atEventSequence);
        const through = checkPage(data.history, asked.history, owner);
        const target = BigInt(asked.atEventSequence);
        assert(through <= target, "history extends past requested replay snapshot");
        assert.equal(data.history.hasMore, through < target);
        console.log(
          "received",
          asked.mode,
          asked.atEventSequence,
          (await r.body()).length,
          "bytes",
          data.history.events.length,
          "events through",
          data.history.scannedThrough.throughEventSequence,
        );
        frames.set(
          data.request.mode + ":" + data.snapshot.throughEventSequence,
          data.snapshot,
        );
      }
    } catch (error) {
      errors.push(error);
    }
  };
  const pending = new Set();
  const listener = (r) => {
    const job = parseFrame(r);
    pending.add(job);
    void job.finally(() => pending.delete(job));
  };
  if (retryHistory) await a.route(historyPath, interrupt);
  if (restart) await a.route(historyPath, holdCursor);
  a.on("response", listener);
  try {
    // Use only the isolated lab's disposable seat. Change its SDK expiry
    // marker before navigation so the real auth service must rotate the
    // session. Never read credentials out of the page or stub auth.
    if (refreshSession) {
      const auth = new URL("http://127.0.0.1:" + (process.env.SPELLWAKE_TEST_SUPABASE_PORT ?? "55431"));
      assert.equal(new URL(a.url()).origin, web);
      await a.evaluate(async (host) => {
        const key = "spellwake.auth.v1:" + host;
        await navigator.locks.request("spellwake.auth-storage.v1:" + key, () => {
          const session = JSON.parse(localStorage.getItem(key));
          if (!Number.isFinite(session?.expires_at)) throw Error("Missing local expiry marker");
          session.expires_at = Math.floor(Date.now() / 1000) - 60;
          localStorage.setItem(key, JSON.stringify(session));
        });
      }, auth.host);
      const refreshed = a.waitForResponse((response) => {
        const u = new URL(response.url());
        return u.origin === auth.origin && u.pathname === "/auth/v1/token" &&
          u.searchParams.get("grant_type") === "refresh_token" &&
          response.request().method() === "POST";
      });
      const [response] = await Promise.all([refreshed, a.goto(web + "/league/history/" + matchId, {waitUntil: "commit"})]);
      assert.equal(response.status(), 200);
      console.log("PASS lab session refresh before history", seats.indexOf(a));
    } else {
      await a.goto(web + "/league/history/" + matchId, {waitUntil: "commit"});
    }
    const slider = a.getByLabel("Replay position", { exact: true });
    const failed = a.getByLabel("Replay unavailable", { exact: true });
    await slider.or(failed).first().waitFor({ timeout: 1250000 });
    if (await failed.isVisible()) throw Error(await failed.innerText());
    if (await has("View the whole table", a))
      await label("View the whole table", a);
    const visibility = bt("Full information", a);
    if (
      bothModes &&
      (await visibility.getAttribute("aria-pressed")) === "false"
    )
      await visibility.click();
    if (bothModes) {
      await eventually(
        "completed disclosure enabled",
        async () => (await visibility.getAttribute("aria-pressed")) === "true",
      );
      for (const [pos, check] of checks) {
        const index = [...steps]
          .sort((a, b) => Number(a) - Number(b))
          .indexOf(String(pos));
        assert(index >= 0);
        await slider.fill(String(index));
        const key = "completed-full-information:" + pos;
        await eventually("completed board", () => frames.has(key));
        const o = frames.get(key);
        assert.equal(o.viewerSeatId, owner);
        for (const u of o.players) {
          assert(
            o.zones.find(
              (z) => z.zoneType === "hand" && z.ownerSeatId === u.seatId,
            )?.objects,
          );
        }
        if (renderHands)
          await eventually("full hand labels and life totals", () =>
            renderedHands(a, o),
          );
        await check(o, a, true);
        await capture("revealed-" + pos, a);
        console.log(
          "full",
          pos,
          o.players.map((u) => u.life),
          o.visibleObjects.length,
        );
      }
    }
    if (
      (await visibility.isVisible()) &&
      (await visibility.getAttribute("aria-pressed")) === "true"
    ) {
      await visibility.click();
      await eventually(
        "private disclosure enabled",
        async () => (await visibility.getAttribute("aria-pressed")) === "false",
      );
      if (bothModes)
        await eventually("private frame after switching", () =>
          frames.has("historical-seat:" + checks.at(-1)[0]),
        );
    }
    for (const [pos, check] of checks) {
      const index = [...steps]
        .sort((a, b) => Number(a) - Number(b))
        .indexOf(String(pos));
      assert(index >= 0, "missing event " + pos);
      await slider.fill(String(index));
      await eventually("archive frame " + pos, () =>
        frames.has("historical-seat:" + pos),
      );
      const snapshot = frames.get("historical-seat:" + pos);
      assert.equal(snapshot.viewerSeatId, owner);
      if (renderHands)
        await eventually("private hand labels and life totals", () =>
          renderedHands(a, snapshot),
        );
      await wait(1200);
      await check(snapshot, a, false);
      if (bothModes) await capture("private-" + pos, a);
      console.log("replay", seats.indexOf(a), pos);
    }
  } finally {
    a.off("response", listener);
    if (retryHistory) await a.unroute(historyPath, interrupt);
    if (restart) await a.unroute(historyPath, holdCursor);
    await Promise.all(pending);
    if (errors.length)
      throw new AggregateError(errors, "Invalid archive response");
  }
  const { count, through } = checkTimeline(history, checks);
  console.log("PASS issued cursor chain", seats.indexOf(a), count, "pages through", through);
  if (restart) {
    assert(resumed, "expected the original history continuation after restart");
    console.log("PASS archive restart resumed issued cursor");
  }
  if (retryHistory) assert(retried, "expected a successful retry after the injected outage");
}
