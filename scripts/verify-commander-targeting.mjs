// Run with node scripts/verify-commander-targeting.mjs against bun run local:dev.
// Requires a native Commander catalogue, development controls and the local test inbox.
// This creates six disposable accounts and one private match on the local service.
import { chromium } from "@playwright/test";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";

const b = await chromium.launch({
  channel:
    process.env.SPELLWAKE_BROWSER_CHANNEL ||
    (process.platform === "win32" ? "msedge" : undefined),
  headless: true,
  args: ["--enable-unsafe-swiftshader"],
});
try {
  const web = "http://127.0.0.1:6204";
  const apiPort = process.env.SPELLWAKE_TEST_API_PORT;
  if (apiPort) assert(/^\d{1,5}$/.test(apiPort));
  const seats = await Promise.all(
    Array.from({ length: 6 }, (_, i) =>
      b.newPage({
        viewport:
          i === 0 ? { width: 1440, height: 900 } : { width: 1152, height: 720 },
      }),
    ),
  );
  const [p, q] = seats;
  const evidence = process.env.SPELLWAKE_TEST_EVIDENCE;
  const capture = async (name, a = p) => {
    if (!evidence) return;
    await mkdir(evidence, { recursive: true });
    await a
      .getByText("Preparing table", { exact: true })
      .waitFor({ state: "hidden", timeout: 45000 });
    if (await has("View the whole table", a))
      await label("View the whole table", a);
    await a.mouse.move(400, 370);
    await wait(1900);
    await a.screenshot({
      path: join(evidence, "review-fixed-pod-" + name + ".jpg"),
      quality: 90,
    });
  };

  const click = async (s, a = p) =>
    a.getByText(s, { exact: true }).first().click();
  const eventually = async (name, f, ms = 90000) => {
    const deadline = Date.now() + ms;
    while (Date.now() < deadline) {
      if (await f()) return;
      await wait(350);
    }
    throw Error("Timed out waiting for " + name);
  };
  const row = (a) => views.get(a);
  const units = (o) =>
    o.visibleObjects.filter(
      (c) => c.identity?.characteristics?.name === "Soldier Token",
    );
  const byId = (o, t) => o.visibleObjects.find((c) => c.handle === t.handle);
  const views = new Map();
  const track = (a, o) => {
    if (!o || typeof o !== "object") return;
    if (
      Array.isArray(o.visibleObjects) &&
      Array.isArray(o.zones) &&
      o.viewerSeatId
    ) {
      if (
        !views.has(a) ||
        Number(o.throughEventSequence) >=
          Number(views.get(a).throughEventSequence)
      )
        views.set(a, o);
      return;
    }
    for (let v of Object.values(o)) track(a, v);
  };
  const config = async (a) => {
    a.setDefaultTimeout(30000);
    await a.route("**/src/auth/services.ts*", async (route) => {
      const response = await route.fetch(),
        src = await response.text();
      if (!src.includes("127.0.0.1:55431")) return route.abort();
      await route.fulfill({
        response,
        body: apiPort
          ? src.replace(
              /(127\.0\.0\.1:)(?:18080|58080)\b/g,
              (_m, host) => host + apiPort,
            )
          : src,
      });
    });
    a.on("response", async (r) => {
      if (/\/v1\/(games|matches)\//.test(r.url()) && r.ok())
        try {
          track(a, await r.json());
        } catch {}
    });
    await a.goto(web + "/", { waitUntil: "commit" });
  };
  const salt = String(Date.now()).slice(-8);
  const username = (i) =>
    ["Maple", "Birch", "Oak", "Willow", "Pine", "Spruce"][i] +
    "Pod" +
    salt.slice(-5);
  const addr = (i) => "sixlab" + salt + i + "@example.com";
  const both = (f) => Promise.all(seats.map(f));
  const bt = (s, a = p) =>
    a.getByRole("button", { name: s, exact: true }).first();
  const label = (s, a = p) => bt(s, a).click();
  const has = async (s, a = p) => bt(s, a).isVisible();
  const until = async (s, a = p) => {
    await bt(s, a).waitFor({ timeout: 95000 });
    await wait(450);
  };
  const signup = async (a, i) => {
    await click("Sign up", a);
    await a
      .getByText("Sign up for Spellwake", { exact: true })
      .first()
      .waitFor();
    await wait(550);
    await a.locator("input").fill(addr(i));
    await wait(180);
    const sent = a
      .waitForResponse(
        (r) =>
          r.url().includes("/auth/v1/otp") && r.request().method() === "POST",
        { timeout: 15000 },
      )
      .catch(() => null);
    await a.locator("input").press("Enter");
    const res = await sent;
    if (!res?.ok())
      throw Error(
        "Local signup seat " +
          i +
          " HTTP " +
          res?.status() +
          " " +
          (await a.locator("body").innerText()).slice(0, 270),
      );
  };
  const enterCode = async (a, i) => {
    let get = async (path) =>
      (await fetch("http://127.0.0.1:55434/api/v1/" + path)).json();
    let m;
    await eventually("mailbox", async () => {
      m = (await get("messages")).messages.find(
        (m) => m.To[0].Address === addr(i),
      );
      return !!m;
    });
    if (!m) throw Error("waiting for local test mailbox " + i);
    let code = (await get("message/" + m.ID)).Text.match(/\b\d{6}\b/)[0];
    await a.locator("input").fill(code);
  };
  const addDeck = async (a) => {
    await a
      .locator("textarea")
      .fill("Commander\n1 Ayara, First of Locthwain\n\nDeck\n99 Swamp");
    await a
      .getByRole("button", { name: "Import deck", exact: true })
      .last()
      .click();
  };
  const host = async () => {
    await click("Open");
    await click("Private");
    await click("4 seats");
    await click("6 seats");
    await wait(530);
    await p
      .getByRole("button", { name: "Create table", exact: true })
      .last()
      .click();
    await until("Invite");
  };
  const lobby = async () => {
    await label("Invite");
    await wait(840);
    let inv = new URL(await p.locator("input").inputValue());
    await label("Close Invite to table");
    await Promise.all(
      seats.slice(1).map(async (a) => {
        await a.goto(web + inv.pathname + inv.search + inv.hash, {
          waitUntil: "commit",
        });
        await a
          .getByText("Join table", { exact: true })
          .first()
          .click({ timeout: 45000 });
        await until("Ready", a);
      }),
    );
  };
  const withButton = async (s, ms = 95000) => {
    const end = Date.now() + ms;
    while (Date.now() < end) {
      const enabled = await both(
        async (a) => (await has(s, a)) && (await bt(s, a).isEnabled()),
      );
      if (enabled.includes(true)) return seats[enabled.indexOf(true)];
      await wait(480);
    }
    throw Error("No enabled " + s);
  };
  const act = async (s, ms) => {
    const a = await withButton(s, ms);
    await label(s, a);
    await wait(850);
    return seats.indexOf(a);
  };
  const hands = async (a) =>
    a
      .locator('[aria-label$=", in your hand"]')
      .evaluateAll((es) =>
        es.map((e) => e.ariaLabel.split(", in your hand")[0]),
      );
  const dealSix = async () => {
    let done = new Set();
    for (let i = 0; i < 6; i++) {
      let a;
      for (let t = 0; t < 100; t++) {
        let ready = await both(
          async (a) => !done.has(a) && (await has("Keep", a)),
        );
        a = seats[ready.indexOf(true)];
        if (a) break;
        await wait(440);
      }
      if (!a) throw Error("keep not ready");
      if ((await has("Set stop on Main 1", a)) && a === p)
        await label("Set stop on Main 1", a);
      await label("Keep", a);
      done.add(a);
      console.log("kept", seats.indexOf(a));
    }
    await wait(3700);
    if (await has("Set stop on Main 1", p))
      await label("Set stop on Main 1", p);
  };
  const develop = async (names, mana) => {
    await until("Pass");
    await label("Settings");
    await click("Developer");
    for (const name of names) {
      let old = (await hands(p)).filter((x) => x === name).length;
      await p.getByPlaceholder("Search cards").fill(name);
      await label("Give " + name);
      await p
        .getByRole("button", { name: name + ", in your hand", exact: true })
        .nth(old)
        .waitFor({ state: "attached", timeout: 24000 });
      await wait(720);
    }
    for (const [color, num] of Object.entries(mana)) {
      await p.getByLabel(color + " mana", { exact: true }).fill(String(num));
    }
    await click("Add mana");
    await wait(3200);
    await label("Close Settings");
    await wait(1200);
    await until("Pass");
  };
  const hand = async (name) => label(name + ", in your hand");
  const others = async (s, players) => {
    let remaining = new Set(players);
    while (remaining.size) {
      let chosen;
      for (let i = 0; i < 100; i++) {
        chosen = (
          await Promise.all(
            [...remaining].map(async (a) =>
              (await has(s, a)) && (await bt(s, a).isEnabled()) ? a : null,
            ),
          )
        ).find(Boolean);
        if (chosen) break;
        await wait(390);
      }
      if (!chosen) throw Error("waiting for " + s);
      if (s === "No") await respond(s, chosen);
      else await label(s, chosen);
      remaining.delete(chosen);
      console.log(s, seats.indexOf(chosen));
      await wait(430);
    }
  };
  const concede = async (a) => {
    await label("Settings", a);
    await wait(600);
    await label("Concede", a);
    await wait(740);
    await label("Concede", a);
    await until("Leave table", a);
    await wait(1000);
  };
  const respond = async (s, a = p) => {
    await label(s, a);
    await wait(650);
    if ((await has("Confirm", a)) && (await bt("Confirm", a).isEnabled()))
      await label("Confirm", a);
  };

  // At the same table, the host chooses to play first. Every opening hand is basic lands.
  await both(config);
  await wait(2900);
  for (const [i, a] of seats.entries()) {
    await signup(a, i);
    await enterCode(a, i);
    console.log("Local seat", i);
  }
  await both(async (a, i) => {
    await a
      .getByText("Choose your username", { exact: true })
      .waitFor({ timeout: 85000 });
    await a.locator("input").first().fill(username(i));
    await wait(520 + i * 300);
    await label("Continue", a);
    await a
      .getByText("Two ways to play.", { exact: false })
      .waitFor({ timeout: 65000 })
      .catch(async () => {
        throw Error(
          "Onboarding " +
            i +
            " " +
            (await a.locator("body").innerText()).slice(-250),
        );
      });
    await label("Continue", a);
    await click("White", a);
    await click("Black", a);
    await label("Continue", a);
    await label("Enter Spellwake", a);
    await until("Import deck", a);
    await a.goto(web + "/open-play/decks", { waitUntil: "commit" });
    await label("Import deck", a);
    await addDeck(a);
    await until("Remove commander", a);
    await label("Decks", a);
    await until("Play Untitled", a);
  });
  console.log("Decks ready");
  await label("Play Untitled");
  await host();
  await lobby();
  for (const a of seats) {
    await label("Ready", a);
    await wait(450);
  }
  await both((a) => until("Roll", a));
  await both((a) => label("Roll", a));
  await act(username(0));
  await dealSix();
  console.log("Private match", p.url());
  // Pay two into join forces. All players decline additional contributions.
  await develop(["Alliance of Arms"], { White: 3 });
  await hand("Alliance of Arms");
  await until("Resolve");
  await label("Resolve");
  await respond("Yes");
  await label("One more: Chosen number");
  await label("One more: Chosen number");
  await label("Confirm");
  await label("Pay");
  await others("No", seats.slice(1));
  await others("Confirm", seats);
  await until("Pass");
  await develop(["Hex"], { Black: 6 });
  await eventually(
    "twelve tokens and the six-target offer",
    () =>
      seats.every((a) => row(a) && units(row(a)).length === 12) &&
      row(p).castOffers?.some((o) => o.slots?.length === 6),
  );
  const baseView = row(p);
  const offer = baseView.castOffers.find((o) => o.slots?.length === 6);
  const targets = offer.slots[0].targets;
  const playerIds = seats.map((a) => row(a).viewerSeatId);
  assert.equal(new Set(playerIds).size, 6);
  const counts = (os) =>
    playerIds.map((id) => os.filter((u) => u.controllerSeatId === id).length);
  const all = Array(6).fill(2);
  assert.deepEqual(counts(units(baseView)), all);
  assert.deepEqual(
    new Set(targets.map((t) => t.handle)),
    new Set(units(baseView).map((t) => t.handle)),
  );
  assert.equal(targets.length, 12);
  const order = [2, 4, 6, 8, 12, 10];
  const victims = order.map((i) => byId(baseView, targets[i - 1]));
  const remaining = units(baseView).filter((u) => !victims.includes(u));
  const ind = (i) =>
    p
      .locator(
        '[data-anchor="card:' +
          targets[i - 1].handle +
          '"] button[data-board-card]',
      )
      .first();
  const checkPicks = async (picks) => {
    await eventually("selected objects " + picks, async () =>
      (
        await Promise.all(
          targets.map(
            async (_, i) =>
              (await ind(i + 1).getAttribute("data-mark")) ===
              (picks.includes(i + 1) ? "linked" : "teal"),
          ),
        )
      ).every(Boolean),
    );
  };
  const pick = async (i) => {
    await ind(i).click({ timeout: 7000 });
    await wait(540);
  };
  if (await has("View the whole table")) await label("View the whole table");
  await wait(1100);
  await hand("Hex");
  await checkPicks([]);
  await wait(1200);
  for (let i = 1; i <= targets.length; i++)
    assert(
      await ind(i).evaluate((el) => {
        const r = el.getBoundingClientRect();
        return el.contains(
          document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2),
        );
      }),
      "obscured candidate " + i,
    );
  const sent = [];
  const findSix = (o) => {
    if (!o || typeof o !== "object") return;
    if (o.permanentTargets?.length === 6)
      sent.push(
        o.permanentTargets.map(
          (t) => targets.findIndex((v) => v.handle === t.handle) + 1,
        ),
      );
    else for (const v of Object.values(o)) findSix(v);
  };
  p.on("request", (r) => {
    if (r.url().includes("/v1/games/") && r.method() === "POST")
      try {
        findSix(r.postDataJSON());
      } catch {}
  });
  for (const i of [2, 4, 6, 8, 10]) await pick(i);
  await checkPicks([2, 4, 6, 8, 10]);
  assert(!(await bt("Cast").isEnabled()));
  await pick(2);
  await checkPicks([2, 4, 6, 8, 10]);
  assert.equal(sent.length, 0);
  await capture("run-five");
  await p.keyboard.press("Control+z");
  await checkPicks([2, 4, 6, 8]);
  await capture("run-undo");
  await pick(12);
  await checkPicks([2, 4, 6, 8, 12]);
  await pick(10);
  await until("Resolve");
  assert.deepEqual(sent, [order]);
  const arrows = (a) => a.locator("[data-stack-target-arrow]").count();
  const checkPrivate = (o, black) => {
    const hands = o.zones.filter((z) => z.zoneType === "hand");
    assert.equal(hands.length, 6);
    for (const z of hands) {
      const own = z.ownerSeatId === o.viewerSeatId;
      assert.equal(z.visibility, own ? "visible" : "hidden");
      if (!own) {
        assert(!z.objects);
        assert(!o.visibleObjects.some((c) => c.zone === z.handle));
      }
    }
    const caster = o.players.find((u) => u.seatId === playerIds[0]);
    assert.equal(
      Number(caster.manaPool.find((m) => m.color === "black")?.amount ?? 0),
      black,
    );
  };
  checkPrivate(baseView, 6);
  const checkFrame = (o, onStack) => {
    checkPrivate(o, 0);
    assert.deepEqual(counts(units(o)), onStack ? all : counts(remaining));
    assert.equal(o.stack.length, onStack ? 1 : 0);
    if (onStack) {
      const t = o.stack[0].targets;
      assert.equal(t.length, 6);
      assert.equal(new Set(t.map((t) => t.handle)).size, 6);
      const actual = t.map((t) => byId(o, t));
      assert(actual.every((u) => units(o).includes(u)));
      assert.deepEqual(counts(actual), counts(victims));
    }
  };
  const agree = async (onStack) => {
    await eventually("agreement across six seats", async () => {
      if (
        !seats.every(
          (a) =>
            row(a)?.stack.length === (onStack ? 1 : 0) &&
            units(row(a)).length === (onStack ? 12 : 6),
        )
      )
        return false;
      if (new Set(seats.map((a) => row(a).throughEventSequence)).size !== 1)
        return false;
      return (await both(arrows)).every((n) => n === (onStack ? 6 : 0));
    });
    for (const [index, a] of seats.entries()) {
      assert.equal(row(a).viewerSeatId, playerIds[index]);
      checkFrame(row(a), onStack);
    }
    return row(p).throughEventSequence;
  };
  const stackStep = await agree(true);
  await capture("run-stack");
  views.delete(q);
  await q.reload({ waitUntil: "commit" });
  await until("Settings", q);
  assert.equal(await agree(true), stackStep);
  console.log("Reload retained viewer, payment, targets and private hands");
  await capture("run-reconnect", q);
  await label("Resolve");
  await until("Pass");
  const resultStep = await agree(false);
  await capture("run-end");
  console.log({
    order,
    stackStep,
    resultStep,
    perSeatSurvivors: counts(remaining),
  });
  const matchId = new URL(p.url()).searchParams.get("match");
  for (const a of seats.slice(1)) await concede(a);
  await p.getByText("You won", { exact: true }).waitFor();
  await Promise.all(seats.slice(1).map((a) => a.close()));

  // Use the finished game's own history and seek through the replay control.
  const steps = new Set(),
    frames = new Map();
  p.on("response", async (r) => {
    if (!r.url().includes("/v1/games/") || !r.ok()) return;
    try {
      const { data } = await r.json();
      if (r.url().includes("/history"))
        for (const e of data.events) steps.add(e.eventSequence);
      if (r.url().includes("/replay"))
        frames.set(data.snapshot.throughEventSequence, data.snapshot);
    } catch {}
  });
  await p.goto(web + "/league/history/" + matchId, { waitUntil: "commit" });
  const slider = p.getByLabel("Replay position", { exact: true });
  await Promise.race([
    slider.waitFor({ timeout: 300000 }),
    p
      .getByText("Part of this game couldn’t be read.", { exact: true })
      .first()
      .waitFor({ timeout: 300000 })
      .then(async () => {
        await wait(3500);
        if (!(await slider.isVisible())) throw Error("Replay unavailable");
      }),
  ]);
  for (const [seq, onStack] of [
    [stackStep, true],
    [resultStep, false],
  ]) {
    await slider.waitFor({ timeout: 60000 });
    const index = [...steps].sort((a, b) => Number(a) - Number(b)).indexOf(seq);
    assert(index >= 0, "missing event " + seq);
    await slider.fill(String(index));
    await eventually("archive frame " + seq, () => frames.has(seq));
    assert.equal(frames.get(seq).viewerSeatId, playerIds[0]);
    checkFrame(frames.get(seq), onStack);
    await eventually(
      "replay board " + seq,
      async () =>
        (await p
          .locator('[aria-label$="Soldier Token"][data-board-card]')
          .count()) === (onStack ? 12 : 6) &&
        (await arrows(p)) === (onStack ? 6 : 0),
    );
    await capture(onStack ? "archive-stack" : "archive-end");
    console.log("Replay", seq, "arrows", await arrows(p));
  }
  console.log("PASS • six client views, reconnect and replay");
} finally {
  await b.close();
}
