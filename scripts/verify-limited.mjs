// node scripts/verify-limited.mjs [draft|sealed] against bun run local:dev.
// node scripts/verify-limited.mjs --database runs the rollback-only SQL test.
// Uses two disposable accounts per private Open Play table, local test inbox,
// seeded M12 packs and a native release matching the running service. Draft
// uses Docker only to set the new host's lobby pick rules before play.
import { localTable } from "./multiplayer-browser.mjs";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";
const sql = (input) =>
  execFileSync(
    "docker",
    [
      "exec",
      "-i",
      "supabase_db_spellwake-application-local",
      "psql",
      "-X",
      "-v",
      "ON_ERROR_STOP=1",
      "-Atq",
      "-U",
      "postgres",
      "-d",
      "postgres",
    ],
    { input, encoding: "utf8" },
  ).trim();

function checkDatabase() {
  const bootstrap = readFileSync(
    "services/application/tests/bootstrap.sql",
    "utf8",
  );
  const test = readFileSync(
    "services/application/supabase/tests/limited_human_selection.sql",
    "utf8",
  );
  // Local GoTrue requires three more values than the minimal fixture schema.
  // Install only the two authority helpers inside the test's own transaction.
  const start = bootstrap.indexOf("CREATE SCHEMA test_fixture;");
  const end = bootstrap.indexOf("-- Native lifecycle fixtures");
  assert(start >= 0 && end > start && test.trimEnd().endsWith("ROLLBACK;"));
  const fixture = bootstrap
    .slice(start, end)
    .replace(
      "(session_id,authentication_method)",
      "(session_id,authentication_method,id,created_at,updated_at)",
    )
    .replace(
      "(p_session,'otp')",
      "(p_session,'otp',gen_random_uuid(),now(),now())",
    );
  sql(test.replace("BEGIN;", () => "BEGIN;\n" + fixture + "\n"));
  console.log("Draft and Sealed database checks passed. Fixtures rolled back.");
}
async function menu(p, name, value) {
  const field = p.getByRole("combobox", { name, exact: true });
  if ((await field.innerText()).trim() === value) return;
  await field.click();
  await p.getByRole("option").filter({ hasText: value }).first().click();
}

async function create({ p, label, click, until }, kind) {
  await label("Create table", p);
  await click("Limited", p);
  await menu(
    p,
    "Limited event",
    kind === "draft" ? "Booster Draft" : "Sealed Deck",
  );
  await menu(p, "Game Mode", "1v1 Duel");
  await menu(p, "Structure", "Single Game");
  await click("Open", p);
  await click("Private", p);
  const product = "2012 Core Set Booster Pack";
  await p
    .getByRole("combobox", { name: "Add booster pack", exact: true })
    .click();
  await p.getByRole("option").filter({ hasText: product }).first().click();
  const response = p.waitForResponse(
    (r) => r.request().method() === "POST" && r.url().endsWith("/v1/events"),
  );
  await p
    .getByRole("button", { name: "Create table", exact: true })
    .last()
    .click();
  const eventId = (await (await response).json()).data.eventId;
  assert.match(eventId, /^[0-9a-f-]{36}$/);
  await until("Invite", p);
  return eventId;
}
async function joinTable({ p, q, username, lobby, label }, eventId, kind) {
  if (kind === "draft") {
    assert.match(eventId, /^[0-9a-f-]{36}$/);
    assert.match(username(0), /^MaplePod\d{5}$/);
    const result = sql(`
      UPDATE app.event e SET draft_pick_mode='pick_and_burn', draft_picks_per_pack=2
      FROM app.account a
      WHERE e.id='${eventId}' AND a.id=e.host_account_id AND a.username='${username(0)}'
        AND e.origin='player' AND e.card_source='booster_draft' AND e.play_mode='open'
        AND e.state='lobby' AND e.visibility='invite_only' AND e.target_seats=2
      RETURNING e.id;
    `);
    assert.equal(result, eventId);
  }
  await lobby();
  for (const seat of [p, q]) await label("Ready", seat);
}

const poolNames = (v) =>
  v.pool.flatMap((c) => Array(c.quantity).fill(c.name)).sort();
const readPack = async (a, eventId) => {
  const res = await a.waitForResponse(
    async (r) => {
      if (
        !r.url().endsWith("/v1/events/" + eventId) ||
        !r.ok() ||
        r.request().method() !== "GET"
      )
        return false;
      try {
        return !!(await r.json()).data.event.phantom?.packId;
      } catch {
        return false;
      }
    },
    { timeout: 45000 },
  );
  return (await res.json()).data.event.phantom;
};
const send = async (a, button) => {
  const [r] = await Promise.all([
    a.waitForResponse(
      (r) => r.url().endsWith("/phantom") && r.request().method() === "POST",
    ),
    button.click(),
  ]);
  const json = await r.json();
  assert.equal(json.status, "success", JSON.stringify(json));
  return [r.request().postDataJSON(), json.data];
};
async function draft({ seats, both, bt, capture }, eventId) {
  const expected = [[], []];
  let remaining;
  let step = 0;
  while (step < 15) {
    const views = await both((a) => readPack(a, eventId));
    const [first, second] = views;
    assert.notEqual(first.packId, second.packId);
    const secondIds = new Set(
      [...second.pack, ...second.pool].map((c) => c.id),
    );
    for (const c of [...first.pack, ...first.pool])
      assert(!secondIds.has(c.id));
    const next = await both(async (a, i) => {
      const view = views[i];
      assert.deepEqual(poolNames(view), expected[i].sort());
      assert.equal(view.packCount, 3);
      assert.equal(view.packNumber, Math.floor(step / 5) + 1);
      assert.equal(view.pickNumber, (step % 5) + 1);
      assert.equal(view.pack.length, 15 - 3 * (step % 5));
      assert.equal(view.picksRequired, 2);
      assert.equal(view.burnRequired, true);
      if (step % 5)
        assert.deepEqual(
          view.pack.map((c) => c.id),
          remaining[1 - i],
        );
      const cards = a
        .getByRole("region", { name: "Pack cards" })
        .getByRole("button");
      const confirm = bt("Confirm pick", a);
      await cards.nth(view.pack.length - 1).waitFor();
      await wait(450);
      assert.equal(await cards.count(), view.pack.length);
      assert(await confirm.isDisabled());
      const [first, second, burn] = [
        view.pack.at(-1),
        view.pack[0],
        view.pack[1],
      ];
      await cards.last().click();
      await cards.first().click();
      assert(await confirm.isDisabled());
      await cards.nth(1).click();
      assert(await confirm.isEnabled());
      if (!step && !i) {
        await bt("Clear burn", a).click();
        assert(await confirm.isDisabled());
        await bt("Mark burn", a).click();
        assert(await confirm.isEnabled());
        await capture("draft-pick");
      }
      const [body, result] = await send(a, confirm);
      assert.deepEqual(body, {
        itemIds: [first.id, second.id],
        burnItemId: burn.id,
      });
      assert.equal(result.pickedCount, 2);
      assert.equal(result.burnedCount, 1);
      expected[i].push(first.name, second.name);
      return view.pack.slice(2, -1).map((c) => c.id);
    });
    remaining = next;
    console.log("Draft step", ++step, "both picks and burns verified");
    if (step === 2) await seats[1].reload({ waitUntil: "commit" });
  }
  return expected;
}

const readPool = async (a, eventId) => {
  const res = await a.waitForResponse(
    async (r) => {
      if (
        !r.url().endsWith("/v1/events/" + eventId) ||
        !r.ok() ||
        r.request().method() !== "GET"
      )
        return false;
      try {
        return (await r.json()).data.event.state === "deckbuilding";
      } catch {
        return false;
      }
    },
    { timeout: 45000 },
  );
  return (await res.json()).data.event.phantom;
};
async function build(
  { p, q, both, bt, capture, until },
  kind,
  eventId,
  expected,
) {
  const views = await both((a) => readPool(a, eventId));
  const revisions = [];
  const secondIds = new Set(views[1].pool.map((c) => c.id));
  for (const card of views[0].pool) assert(!secondIds.has(card.id));
  const initialSize = kind === "sealed" ? 90 : 30;
  await both(async (a, i) => {
    const view = views[i];
    assert.equal(view.packId, null);
    assert.equal(poolNames(view).length, initialSize);
    if (expected) assert.deepEqual(poolNames(view), expected[i].sort());
    await until("Submit", a);
    assert(
      await bt("Deck size " + initialSize + " of 40 minimum", a).isVisible(),
    );
    if (kind === "sealed" && !i) await capture("sealed-pool");
    for (let n = initialSize; n > 23; n--) {
      await a
        .getByRole("button", { name: /^(Remove|Decrease) / })
        .first()
        .click();
    }
    assert(await bt("Deck size 23 of 40 minimum", a).isVisible());
    const submit = bt("Submit", a);
    assert(await submit.isDisabled());
    assert.equal(await bt("Appearance", a).count(), 0);
    await bt("Inspect Island", a).click();
    await bt("Add to Main", a).waitFor();
    assert.equal(await bt("Add to Sideboard", a).count(), 0);
    await bt("Add to Main", a).click();
    const count = a.getByRole("textbox", {
      name: "Island in Main",
      exact: true,
    });
    for (const quantity of [40, 16]) {
      await count.fill(String(quantity));
      await count.press("Enter");
      await bt("Deck size " + (23 + quantity) + " of 40 minimum", a).waitFor();
    }
    assert(await bt("Deck size 39 of 40 minimum", a).isVisible());
    assert(await submit.isDisabled());
    await bt("Add Island to Main", a).click();
    assert(await bt("Deck size 40 of 40 minimum", a).isVisible());
    assert(await submit.isEnabled());
  });
  await capture(kind + "-deck");
  for (const [i, a] of [p, q].entries()) {
    const [submitted, ack] = await send(a, bt("Submit", a));
    assert.equal(submitted.itemIds.length, 23);
    assert.equal(submitted.basics.Island, 17);
    const allowed = new Map(views[i].pool.map((c) => [c.id, c.quantity]));
    for (const id of submitted.itemIds) {
      assert(allowed.get(id) > 0);
      allowed.set(id, allowed.get(id) - 1);
    }
    assert.match(ack.deckRevisionId, /^[\da-f-]{36}$/);
    revisions.push(ack.deckRevisionId);
    console.log(
      kind,
      "registered 23 owned cards and 17 basics",
      i,
      ack.deckRevisionId,
    );
    if (i === 0) {
      const waiting = a.getByText(
        /^Deck submitted\. Waiting for the other players/,
      );
      await waiting.waitFor();
      await a.reload({ waitUntil: "commit" });
      await waiting.waitFor();
      assert.equal(await bt("Submit", a).count(), 0);
      assert(await bt("Submit", q).isEnabled());
      await capture(kind + "-waiting");
      console.log(kind, "first registration stayed locked across reload");
    }
  }
  return revisions;
}

function verifyRegistrations(eventId, matchId, username, revisions) {
  assert.match(eventId, /^[\da-f-]{36}$/);
  assert.match(matchId, /^[\da-f-]{36}$/);
  const records = sql(`
    BEGIN READ ONLY;
    SELECT a.username, ep.deck_revision_id, s.source_revision_id
    FROM app.match m
    JOIN app.match_seat s ON s.match_id=m.id
    JOIN app.event_participant ep ON ep.event_id=m.event_id AND ep.account_id=s.account_id
    JOIN app.account a ON a.id=s.account_id
    WHERE m.id='${matchId}' AND m.event_id='${eventId}';
    ROLLBACK;
  `)
    .split(/\r?\n/)
    .sort();
  const expected = revisions
    .map((id, i) => [username(i), id, id].join("|"))
    .sort();
  assert.deepEqual(records, expected);
  console.log("Both accepted revisions match the event and match seats");
}

async function finishDuel({ p, q, seats, label, until, row, eventually }) {
  // Opening choices can be followed by several automatic passes. Do not submit
  // a concession against the position visible immediately after the last Keep.
  const settle = () =>
    eventually(
      "settled game after automatic passes",
      async () => {
        const cursors = seats.map((seat) => row(seat)?.throughEventSequence);
        await wait(1200);
        return seats.every(
          (seat, i) => row(seat)?.throughEventSequence === cursors[i],
        );
      },
      25000,
    );
  await settle();
  await label("Settings", p);
  await label("Concede", p);
  const confirm = p
    .getByRole("dialog")
    .filter({ hasText: "Return to table" })
    .getByRole("button", { name: "Concede", exact: true });
  for (let attempt = 1; attempt <= 3; attempt++) {
    const [response] = await Promise.all([
      p.waitForResponse(
        (r) =>
          r.request().method() === "POST" &&
          r.url().endsWith("/commands") &&
          r.request().postDataJSON()?.action?.kind === "concede",
      ),
      confirm.click(),
    ]);
    const result = await response.json();
    if (result.status === "success") break;
    if (result.data?.basis !== "stale" || attempt === 3) {
      throw Error("Concession failed: " + JSON.stringify(result.data));
    }
    console.log("Stale concession after automatic pass, retrying", attempt);
    await settle();
  }
  await Promise.all([until("Leave table", p), until("Leave table", q)]);
  await p.getByText("You lost", { exact: true }).waitFor();
  await q.getByText("You won", { exact: true }).waitFor();
}

async function play(
  {
    p,
    q,
    username,
    seats,
    has,
    label,
    until,
    act,
    both,
    others,
    capture,
    row,
    eventually,
  },
  kind,
  eventId,
  revisions,
) {
  await eventually(
    "host launch or opened table",
    async () => (await has("Resume start")) || (await has("Roll")),
  );
  if (await has("Resume start")) {
    await capture(kind + "-resume");
    await label("Resume start");
  }
  await both((a) => until("Roll", a));
  const matchId = new URL(p.url()).searchParams.get("match");
  assert.match(matchId, /^[\da-f-]{36}$/);
  assert.equal(new URL(q.url()).searchParams.get("match"), matchId);
  verifyRegistrations(eventId, matchId, username, revisions);
  await both((a) => label("Roll", a));
  await act("Play first");
  await others("Keep", seats);
  await eventually("both private views", () =>
    seats.every((a) => row(a)?.zones.some((z) => z.zoneType === "hand")),
  );
  await capture(kind + "-match");
  assert.notEqual(row(p).viewerSeatId, row(q).viewerSeatId);
  for (const a of seats) {
    const view = row(a);
    const hands = view.zones.filter((z) => z.zoneType === "hand");
    assert.equal(hands.length, 2);
    for (const hand of hands) {
      const own = hand.ownerSeatId === view.viewerSeatId;
      assert.equal(hand.visibility, own ? "visible" : "hidden");
      if (!own) {
        assert(!hand.objects);
        assert(!view.visibleObjects.some((c) => c.zone === hand.handle));
      }
    }
  }
  console.log(kind, "both players reached match", matchId);
  await finishDuel({ p, q, seats, label, until, row, eventually });
  console.log(kind, "completed");
}
const requested = process.argv.slice(2);
if (requested.length === 1 && requested[0] === "--database") {
  checkDatabase();
  process.exit(0);
}
for (const kind of requested.length ? requested : ["draft", "sealed"]) {
  assert(["draft", "sealed"].includes(kind), "Expected draft or sealed");
  await localTable({ count: 2, prefix: "limited", deck: false }, async (h) => {
    await h.both((a) =>
      a.goto(h.web + "/open-play/tables", { waitUntil: "commit" }),
    );
    await h.both((a) => h.until("Create table", a));
    const eventId = await create(h, kind);
    console.log(kind, "private event", eventId);
    await joinTable(h, eventId, kind);
    const expected = kind === "draft" ? await draft(h, eventId) : null;
    const revisions = await build(h, kind, eventId, expected);
    await play(h, kind, eventId, revisions);
  });
}
