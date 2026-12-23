import { chromium } from "@playwright/test";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";
import { execFileSync } from "node:child_process";

export async function waitForPortableArchive({ gameId, contextId }, eventually) {
  const project = process.env.SPELLWAKE_TEST_LAB_PROJECT;
  assert.match(project ?? "", /^spellwake-audit-[a-f0-9]{8,24}$/);
  for (const id of [gameId, contextId])
    assert.match(id, /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/);
  // Observe the isolated lab only. No replay request may trigger publication.
  let previous;
  await eventually("portable manifest before visiting history", async () => {
    const status = execFileSync(
      "docker",
      [
        "exec", "supabase_db_" + project,
        "psql", "-X", "-U", "postgres", "-Atc",
        "select g.accepted_revision, g.state, m.state, " +
          "(select string_agg(h.kind||'='||h.state, ',' order by h.kind) from app.durable_handoff h where h.game_id=g.id), " +
          "(select count(*) from app.replay_manifest r where r.game_id=g.id " +
          `and r.context_id='${contextId}' and r.through_accepted_revision=g.accepted_revision) ` +
          `from app.game g join app.match m on m.id=g.match_id where g.id='${gameId}'`,
      ],
      { encoding: "utf8", timeout: 10000 },
    ).trim();
    if (previous !== status) console.log(new Date().toISOString(), gameId, status);
    previous = status;
    const [, game, match, , count] = status.split("|");
    if (count === "1") {
      assert.equal(game, "completed");
      assert.equal(match, "completed");
      return true;
    }
    assert.equal(count, "0");
    await wait(1500);
    return false;
  }, 600000);
}

export async function localTable(
  { count = 6, prefix = "pod", deck = true, returningSeat } = {},
  run,
) {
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
    // An isolated development stack can use another range while existing
    // matches keep their registered release. Only loopback ports may vary.
    const authPort = Number(process.env.SPELLWAKE_TEST_SUPABASE_PORT ?? 55431);
    assert(Number.isInteger(authPort) && authPort > 0 && authPort <= 65532);
    const inboxUrl = "http://127.0.0.1:" + (authPort + 3) + "/api/v1/";
    const seats = await Promise.all(
      Array.from({ length: count }, (_, i) =>
        b.newPage({
          viewport:
            i === 0
              ? { width: 1440, height: 900 }
              : { width: 1152, height: 720 },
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
      await a.mouse.move(400, 370);
      await wait(1900);
      // Let setup confirmations leave the table before recording player UI.
      await a
        .getByText(
          /^(?:Added \d+ (?:mana|.+ counters?)|.+ added to hand|Life set to \d+)\.$/,
        )
        .first()
        .waitFor({ state: "hidden", timeout: 20000 });
      await a.screenshot({
        path: join(evidence, "review-fixed-" + prefix + "-" + name + ".jpg"),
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
    const views = new Map();
    // Store only public priority for earlier cuts. Polling clients can skip cuts,
    // so combine observations from all the authenticated seats.
    const priorities = new Map();
    const track = (a, o) => {
      if (!o || typeof o !== "object") return;
      if (
        Array.isArray(o.visibleObjects) &&
        Array.isArray(o.zones) &&
        o.viewerSeatId
      ) {
        if (o.turn?.prioritySeatIds)
          priorities.set(
            Number(o.throughEventSequence),
            o.turn.prioritySeatIds,
          );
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
    // Observe fetch-based SSE in Chromium as well as the ordinary JSON responses.
    // No commands or additional reads are sent on behalf of a seat.
    const watchStream = async (a) => {
      const session = await a.context().newCDPSession(a),
        streams = new Map();
      const parse = (state, data) => {
        state.text += state.decoder.decode(Buffer.from(data, "base64"), {
          stream: true,
        });
        const lines = state.text.split("\n\n");
        state.text = lines.pop();
        for (const record of lines) {
          if (!record.startsWith("data:")) continue;
          const frame = JSON.parse(record.slice(5)).data?.snapshot;
          if (frame) track(a, frame);
        }
      };
      session.on(
        "Network.responseReceived",
        async ({ requestId, response }) => {
          if (!response.url.endsWith("/stream") || response.status !== 200)
            return;
          const state = { text: "", pending: [], decoder: new TextDecoder() };
          streams.set(requestId, state);
          try {
            const result = await session.send("Network.streamResourceContent", {
              requestId,
            });
            parse(state, result.bufferedData);
            for (const chunk of state.pending) parse(state, chunk);
            state.pending = null;
          } catch {
            streams.delete(requestId);
          }
        },
      );
      session.on("Network.dataReceived", ({ requestId, data }) => {
        const state = streams.get(requestId);
        if (!state || !data) return;
        if (state.pending) state.pending.push(data);
        else parse(state, data);
      });
      for (const event of ["Network.loadingFinished", "Network.loadingFailed"])
        session.on(event, ({ requestId }) => streams.delete(requestId));
      await session.send("Network.enable");
    };
    const config = async (a) => {
      await watchStream(a);
      // Keep Vite hot reloads from resetting seats mid-replay. Game streams
      // and explicit reconnects still go through the application service.
      await a.routeWebSocket(/^ws:\/\/127\.0\.0\.1:6204\/\?token=/, () => {});
      a.setDefaultTimeout(30000);
      await a.route("**/src/auth/services.ts*", async (route) => {
        const response = await route.fetch(),
          original = await response.text();
        if (!original.includes("127.0.0.1:55431")) return route.abort();
        const src = original.replaceAll(
          "127.0.0.1:55431",
          "127.0.0.1:" + authPort,
        );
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
    if (returningSeat) {
      assert.equal(count, 1);
      assert.match(returningSeat, /^\d{8}[0-5]$/);
    }
    const salt = returningSeat?.slice(0, -1) ?? String(Date.now()).slice(-8);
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
    const enterCode = async (a, i, previous = new Set()) => {
      let get = async (path) => (await fetch(inboxUrl + path)).json();
      let m;
      await eventually("mailbox", async () => {
        m = (await get("messages")).messages.find(
          (m) => m.To[0].Address === addr(i) && !previous.has(m.ID),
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
        .getByRole("dialog", { name: "Import deck" })
        .getByRole("button", { name: "Import", exact: true })
        .click();
    };
    const lobby = async () => {
      await label("Invite");
      const link = p.getByLabel("Invite link", { exact: true });
      await eventually(
        "invite URL",
        async () => (await link.inputValue()) !== "",
      );
      const inv = new URL(await link.inputValue());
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
    const deal = async ({ reloadFirst = false } = {}) => {
      let done = new Set();
      for (let i = 0; i < seats.length; i++) {
        let a;
        for (let t = 0; t < 275; t++) {
          let ready = await both(
            async (a) => !done.has(a) && (await has("Keep", a)),
          );
          a = seats[ready.indexOf(true)];
          if (a) break;
          await wait(440);
        }
        if (!a) throw Error("keep not ready");
        if (i === 0 && reloadFirst) {
          const opening = (snapshot) => ({
            viewer: snapshot.viewerSeatId,
            sequence: snapshot.throughEventSequence,
            roles: snapshot.players.map((u) => [u.seatId, u.kingdomsRole]),
            hand: snapshot.zones
              .filter((z) => z.zoneType === "hand")
              .map((z) => [z.ownerSeatId, z.visibility, z.objects?.length]),
          });
          const before = opening(row(a));
          const openingCards = () =>
            a
              .locator('[data-opening] button[aria-label="Swamp"]')
              .evaluateAll((nodes) => nodes.map((node) => node.ariaLabel));
          const drawn = await openingCards();
          assert.deepEqual(drawn, Array(7).fill("Swamp"));
          assert.equal(before.hand.length, seats.length);
          for (const [id, visibility, size] of before.hand) {
            assert.equal(
              visibility,
              id === before.viewer ? "visible" : "hidden",
            );
            if (id !== before.viewer) assert.equal(size, undefined);
            else assert.equal(size, 7);
          }
          views.delete(a);
          await a.reload({ waitUntil: "commit" });
          await until("Keep", a);
          await eventually(
            "original opening hand",
            async () => row(a) && (await openingCards()).length === 7,
          );
          assert.deepEqual(opening(row(a)), before);
          assert.deepEqual(await openingCards(), drawn);
          await capture("opening-reload", a);
          console.log(
            "Restored private opening decision",
            seats.indexOf(a),
            before.sequence,
          );
        }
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
    const develop = async (names, mana, seat = p) => {
      await until("Pass", seat);
      const openDev = async () => {
        if (!(await seat.getByPlaceholder("Search cards").isVisible().catch(() => false))) {
          if (!(await has("Close Settings", seat))) await label("Settings", seat);
          const devTab = seat.getByRole("tab", { name: "Developer", exact: true });
          await devTab.waitFor({ state: "visible", timeout: 30000 });
          await devTab.click();
          await seat
            .getByPlaceholder("Search cards")
            .waitFor({ state: "visible", timeout: 15000 })
            .catch(async () => {
              await devTab.click();
              await seat
                .getByPlaceholder("Search cards")
                .waitFor({ state: "visible", timeout: 15000 });
            });
        }
      };
      await openDev();
      for (const name of names) {
        let old = (await hands(seat)).filter((x) => x === name).length;
        await openDev();
        await seat.getByPlaceholder("Search cards").fill(name);
        await label("Give " + name, seat);
        await seat
          .getByRole("button", { name: name + ", in your hand", exact: true })
          .nth(old)
          .waitFor({ state: "attached", timeout: 90000 });
        await wait(720);
      }
      for (const [color, num] of Object.entries(mana)) {
        await openDev();
        await seat
          .getByLabel(color + " mana", { exact: true })
          .fill(String(num));
      }
      const amount = (color) => {
        const owner = row(seat)?.players.find(
          (s) => s.seatId === row(seat).viewerSeatId,
        );
        const key = color === "Colorless" ? "colourless" : color.toLowerCase();
        return (
          owner?.manaPool.reduce(
            (total, lot) =>
              lot.color === key ? total + Number(lot.amount) : total,
            0,
          ) ?? 0
        );
      };
      const expected = Object.entries(mana).map(([color, num]) => [
        color,
        amount(color) + num,
      ]);
      await click("Add mana", seat);
      await eventually("requested mana added to seat pool", () =>
        expected.every(([color, num]) => amount(color) === num),
      );
      await label("Close Settings", seat);
      await wait(1200);
      await until("Pass", seat);
    };
    const hand = async (name, a = p) => {
      await label(name + ", in your hand", a);
      const actions = a.getByRole("group", { name: "Actions for " + name });
      const opened = await actions
        .waitFor({ state: "visible", timeout: 2500 })
        .then(() => true)
        .catch(() => false);
      if (opened) {
        const castOrPlay = actions.getByRole("button", { name: /^(Cast|Play)/ });
        const confirm = actions.getByRole("button", { name: /^Confirm/ });
        if ((await castOrPlay.count()) > 0) {
          await castOrPlay.first().click();
          if ((await confirm.count()) > 0 && (await confirm.first().isVisible())) {
            await confirm.first().click();
          }
        } else {
          await confirm.first().click();
        }
        await actions.waitFor({ state: "hidden", timeout: 5000 }).catch(() => {});
      }
    };
    const others = async (s, players) => {
      let remaining = new Set(players);
      while (remaining.size) {
        let chosen;
        for (let i = 0; i < 100; i++) {
          chosen = (
            await Promise.all(
              [...remaining].map(async (a) =>
                (await has(s, a)) &&
                (await bt(s, a)
                  .isEnabled({ timeout: 1000 })
                  .catch(() => false))
                  ? a
                  : null,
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

    await both(config);
    await wait(2900);
    if (returningSeat) {
      const index = Number(returningSeat.at(-1));
      const inbox = await (await fetch(inboxUrl + "messages")).json();
      await p.locator("input").first().fill(addr(index));
      await label("Login with Email");
      await enterCode(p, index, new Set(inbox.messages.map((m) => m.ID)));
      await until("Import deck", p);
      return await run({
        web,
        seats,
        p,
        capture,
        bt,
        label,
        has,
        eventually,
        row,
      });
    }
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
      if (!deck) return;
      await a.goto(web + "/open-play/decks", { waitUntil: "commit" });
      await until("Import deck", a);
      await label("Import deck", a);
      await addDeck(a);
      await until("Remove commander", a);
      await label("Decks", a);
      await until("Play Untitled", a);
    });
    console.log(deck ? "Decks ready" : "Accounts ready");
    try {
      await run({
        salt,
        web,
        seats,
        p,
        q,
        capture,
        click,
        eventually,
        row,
        username,
        both,
        bt,
        label,
        has,
        until,
        lobby,
        withButton,
        act,
        hands,
        deal,
        develop,
        hand,
        concede,
        respond,
        others,
        views,
        priorities,
      });
    } catch (error) {
      if (evidence) {
        await mkdir(evidence, { recursive: true });
        await Promise.all(
          seats.map(async (page, i) => {
            if (page.isClosed()) return;
            const state = row(page);
            console.log(
              "Seat",
              i,
              "event",
              state?.throughEventSequence,
              "phase",
              state?.turn?.phase,
              "actions",
              await page.getByRole("button").evaluateAll((buttons) =>
                buttons
                  .filter((b) => !b.disabled)
                  .map((b) => b.ariaLabel || b.textContent)
                  .slice(-15),
              ),
            );
            await page.screenshot({
              path: join(
                evidence,
                "attempt-" + prefix + "-" + salt + "-" + i + ".jpg",
              ),
              timeout: 5000,
            });
          }),
        ).catch(() => {});
      }
      throw error;
    }
  } finally {
    await b.close();
  }
}
