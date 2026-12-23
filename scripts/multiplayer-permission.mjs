// node scripts/verify-multiplayer.mjs giant --permission [--watch]
// Only use the isolated local test stack. The delayed viewer is a fifth account.
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";
import { localTable } from "./multiplayer-browser.mjs";
import { checkArchive } from "./multiplayer-archive.mjs";

const morph = "Watcher of the Roost";
const source = "Lumbering Laundry";
const name = (object) => object?.identity?.characteristics?.name;
const permanent = (frame, predicate) => frame?.visibleObjects.find((item) =>
  predicate(item) && frame.zones.some((z) => z.handle === item.zone && z.zoneType === "battlefield"));
const hidden = (frame) => permanent(frame, (item) => item.faceDown === "morph");
const dialog = (page) => page.locator("dialog[open]").last();
const image = (page) => dialog(page).locator("[data-zoom-card] img").first();
const flip = (page) => dialog(page).getByRole("button", { name: /^Flip card/ });
const chip = (page, item) => page.locator('[data-anchor="card:' + item.handle + '"] button[data-board-card]');
const close = async (page) => {
  await page.keyboard.press("Escape");
  await dialog(page).waitFor({ state: "hidden" });
};
const focusBoard = async (page, card) => {
  await page.locator('[role="status"][data-ready="false"]').waitFor({ state: "hidden", timeout: 15000 }).catch(() => {});
  const button = chip(page, card);
  await button.waitFor({ state: "attached", timeout: 15000 });
  const inViewport = async () => {
    const vp = page.viewportSize();
    const box = await button.boundingBox().catch(() => null);
    return (
      Boolean(box && vp) &&
      box.x >= 0 &&
      box.y >= 0 &&
      box.x + box.width <= vp.width &&
      box.y + box.height <= vp.height
    );
  };
  if (!(await inViewport())) {
    const camera = page.locator('button[data-camera-seat="' + card.controllerSeatId + '"]');
    if (await camera.isVisible().catch(() => false) && await camera.isEnabled().catch(() => false)) {
      await camera.click();
      for (let i = 0; i < 20; i += 1) {
        if (await inViewport()) break;
        await wait(150);
      }
    }
  }
  return button;
};
const inspect = async (page, card) => {
  const button = await focusBoard(page, card);
  await button.click({ button: "right" });
  await image(page).waitFor();
};
function assertKnowledge(frame, known) {
  const card = hidden(frame);
  assert(card);
  assert.equal(card.identity.kind === "concealed", !known);
  assert.equal(name(card) === morph, known);
  return card;
}

export async function verifyPermission(ctx, helpers) {
  assert.match(process.env.SPELLWAKE_TEST_LAB_PROJECT ?? "", /^spellwake-audit-[a-f0-9]{24}$/);
  assert.equal(process.env.SPELLWAKE_TEST_API_PORT, "18109");
  assert.equal(process.env.SPELLWAKE_TEST_SUPABASE_PORT, "47481");
  const play = (observer) => exercisePermission(ctx, helpers, observer);
  if (!process.argv.includes("--watch")) return play(null);
  return localTable({ count: 1, deck: false, prefix: "permission-watch" }, play);
}

async function exercisePermission(ctx, { mate, enemy, id, seq, settled, refresh, check }, observer) {
  const { p, seats, row, has, label, bt, until, develop, eventually, capture, concede, hands } = ctx;
  const match = new URL(p.url()).searchParams.get("match");
  assert.match(match, /^[a-f0-9-]{36}$/);
  const controller = id(p);
  const opponents = seats.filter((a) => a !== p && a !== mate);
  const turn = row(p).turn.number;
  const record = async (granted) => {
    const position = seq();
    await settled((a) => seq(a) === position && row(a).stack.length === 0);
    for (const a of seats) {
      check(row(a), 60, 60);
      const card = assertKnowledge(row(a), a === p || (granted && a === mate));
      assert.equal(card.controllerSeatId, controller);
    }
    console.log("Permission cut", position, granted, "private views", seats.map((a) => hidden(row(a)).identity.kind));
    return position;
  };
  const resolve = async (description, done) => {
    const handled = new Set();
    await eventually(description, async () => {
      if (done()) return true;
      for (const a of seats) {
        if (!row(a)?.stack.length || !row(a).turn?.prioritySeatIds.includes(id(a))) continue;
        const position = seq(a);
        const key = id(a) + "/" + position;
        if (handled.has(key)) continue;
        if (await a.locator('[role="status"][data-ready="false"]').isVisible().catch(() => false)) continue;
        const action = (await has("Resolve", a)) ? "Resolve" : "Pass";
        if (await has(action, a) && await bt(action, a).isEnabled().catch(() => false)) {
          const clicked = await bt(action, a).click({ timeout: 2000 }).then(() => true).catch(() => false);
          if (clicked) handled.add(key);
        }
      }
      return false;
    }).catch((err) => {
      console.error("resolve timeout state", description, seats.map((a, i) => ({
        seat: i,
        seq: seq(a),
        stack: row(a)?.stack?.length,
        prio: row(a)?.turn?.prioritySeatIds,
        decisions: row(a)?.decisions?.map((d) => d.domain?.kind),
        hidden: hidden(row(a))?.identity,
      })));
      throw err;
    });
    await settled((a) => !row(a).stack.length);
  };
  const cast = async (a, card, amount, branch) => {
    await develop([card], { Black: amount }, a);
    await bt(card + ", in your hand", a).click({ button: "right" });
    await dialog(a).getByRole("button", { name: branch }).first().click();
    await dialog(a).getByRole("button", { name: "Confirm", exact: true }).click();
  };
  // Both heads have access to the hand. Only the controller sees the Morph
  // after the card changes zones until the other head receives a permission.
  await cast(p, morph, 3, /^Morph\b/);
  await resolve("Morph enters", () => name(hidden(row(p))) === morph);
  await cast(mate, source, 7, /^Cast\b/);
  const laundry = () => permanent(row(mate), (item) => name(item) === source);
  await resolve("Laundry enters", () => !!laundry());
  await until("Pass", mate);
  const before = await record(false);
  await inspect(mate, hidden(row(mate)));
  const back = await image(mate).getAttribute("src");
  assert(back);
  assert.equal(await flip(mate).count(), 0);
  await capture("permission-before", mate);
  await close(mate);
  if (observer) {
    await observer.p.goto(observer.web + "/spectate/" + match, { waitUntil: "commit" });
    await wait(16000);
  }
  if (await has("Set stop on Main 1", p)) await label("Set stop on Main 1", p);
  await (await focusBoard(mate, laundry())).click();
  await eventually("ability on stack", () => row(mate).stack.length > 0);
  assertKnowledge(row(mate), false);
  await refresh(mate);
  assertKnowledge(row(mate), false);
  assert(row(mate).stack.length);
  await resolve("grant resolves", () => name(hidden(row(mate))) === morph);
  if (await has("Main 1 (stop set)", p)) await label("Main 1 (stop set)", p);
  const start = await record(true);
  assert(start > before);
  await refresh(mate);
  assert.equal(seq(mate), start);
  await inspect(mate, assertKnowledge(row(mate), true));
  await flip(mate).waitFor();
  const front = await image(mate).getAttribute("src");
  assert(front && front !== back);
  await capture("permission-grant", mate);
  await flip(mate).click();
  await eventually("authorized flip to back", async () => await image(mate).getAttribute("src") === back);
  await mate.keyboard.press("f");
  await eventually("authorized flip to front", async () => await image(mate).getAttribute("src") === front);
  await close(mate);
  if (observer) await wait(16000);
  const checkInspector = async (page, frame, known, tag, save = capture) => {
    const card = assertKnowledge(frame, known);
    await inspect(page, card);
    const expected = known ? front : back;
    await eventually("correct face " + tag, async () => await image(page).getAttribute("src") === expected);
    if (known) await flip(page).waitFor();
    else assert.equal(await flip(page).count(), 0);
    await save(tag, page);
    await page.keyboard.press("f");
    await wait(500);
    assert.equal(await image(page).getAttribute("src"), back);
    await close(page);
  };
  for (const other of opponents) {
    await checkInspector(other, row(other), false, "permission-other-" + seats.indexOf(other));
  }
  for (const a of [p, mate]) assert((await hands(a)).length <= 7);
  if (await has("Set stop on Main 1", enemy)) await label("Set stop on Main 1", enemy);
  await mate.evaluate(() => document.activeElement instanceof HTMLElement && document.activeElement.blur());
  await mate.keyboard.press("Shift+F6");
  await inspect(mate, hidden(row(mate)));
  await flip(mate).waitFor();
  await p.evaluate(() => document.activeElement instanceof HTMLElement && document.activeElement.blur());
  await p.keyboard.press("Shift+F6");
  const passedOnTurn1 = new Set();
  await eventually("permission expires", async () => {
    if (
      row(enemy)?.turn?.number !== turn &&
      row(enemy).turn?.step === "precombat-main" &&
      hidden(row(mate))?.identity.kind === "concealed"
    ) {
      return true;
    }
    if (
      row(enemy)?.turn?.number === turn &&
      row(enemy)?.turn?.prioritySeatIds?.includes(id(enemy)) &&
      !passedOnTurn1.has(seq(enemy)) &&
      (await has("Pass", enemy)) &&
      (await bt("Pass", enemy).isEnabled().catch(() => false))
    ) {
      const s = seq(enemy);
      if (await bt("Pass", enemy).click({ timeout: 2000 }).then(() => true).catch(() => false)) {
        passedOnTurn1.add(s);
      }
    }
    return false;
  }, 180000);
  await eventually("left-open inspector revoked", async () =>
    !(await dialog(mate).isVisible()) || (await flip(mate).count() === 0 &&
      await image(mate).getAttribute("src") === back));
  if (await dialog(mate).isVisible()) await close(mate);
  const expired = await record(false);
  assert(expired > start);
  await refresh(mate);
  await checkInspector(mate, row(mate), false, "permission-expired");
  await checkInspector(p, row(p), true, "permission-controller");
  console.log("PASS four live views and grant expiry", match, before, start, expired);
  if (observer) {
    const watch = observer.p;
    const watchFrame = () => observer.row(watch);
    const watchSeq = () => Number(watchFrame()?.throughEventSequence);
    for (const [cut, untilCut] of [[before, start], [start, expired], [expired, Infinity]]) {
      await observer.eventually("delayed cut " + cut, () => watchSeq() >= cut, 390000);
      assert(watchSeq() < untilCut, "missed delayed permission window " + cut);
      if (cut === start) {
        observer.views.delete(watch);
        await watch.reload({ waitUntil: "commit" });
        await observer.eventually("restored delayed grant", () => watchSeq() >= start);
        assert(watchSeq() < expired);
      }
      const frame = watchFrame();
      assert.equal(frame.players.length, 4);
      assert(!frame.decisions.length && !frame.actionOffers?.length && !frame.castOffers?.length);
      assert(frame.zones.filter((z) => z.zoneType === "hand").every((zone) => zone.objects));
      await checkInspector(watch, frame, false, "delayed-" + cut, observer.capture);
      console.log("PASS delayed spectator", cut, frame.throughEventSequence);
    }
  }
  await concede(enemy);
  for (const seat of seats) {
    const prefix = "permission-" + seats.indexOf(seat);
    await checkArchive({ ...ctx, capture: (tag, a) => capture(prefix + "-" + tag, a) }, seat, match,
      [before, start, expired].map((position) => [
        position,
        async (frame, page, full) => {
          const known = full || seat === p || (seat === mate && position === start);
          await checkInspector(page, frame, known, prefix + (full ? "-full-" : "-private-") + position);
        },
      ]), { bothModes: true });
    console.log("PASS replay permission", prefix);
  }
  if (observer) {
    const watch = observer.p;
    await watch.goto(observer.web + "/league/history/" + match, {waitUntil: "commit"});
    await watch.getByLabel("Replay unavailable").waitFor();
    assert.equal(await watch.getByLabel("Replay position").count(), 0);
    await observer.capture("archive-unavailable");
    console.log("PASS spectator archive unavailable in browser");
  }
}
