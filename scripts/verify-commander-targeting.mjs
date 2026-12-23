// Run with node scripts/verify-commander-targeting.mjs against bun run local:dev.
// Requires a native Commander catalogue, development controls and the local test inbox.
// This creates six disposable accounts and one private match on the local service.
// Add --ordered --prepublish and set SPELLWAKE_TEST_LAB_PROJECT to check
// ordered damage and portable archive retention before the first history visit.
// --ordered --large-ordered checks 36 eligible targets through the compact relation.
// --ordered --decoys adds fifteen battlefield artifacts outside the damage domain.
// Combine --ordered --large-ordered --decoys --prepublish --all-readers to seek
// the long archive in both modes on all seats, two opposing readers at once.
// --restart-history needs a local supervisor watching ARCHIVE_RESTART_READY
// and ARCHIVE_RESTART_DOWN. Do not combine with --retry-history.
// Set SPELLWAKE_TEST_LAB_PROJECT to the isolated lab ID to check token positions for --nine or --paid-x.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { setTimeout as wait } from "node:timers/promises";
import { localTable, waitForPortableArchive } from "./multiplayer-browser.mjs";
await localTable(
  {},
  async ({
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
    act,
    hands,
    deal,
    develop,
    hand,
    concede,
    respond,
    others,
    views,
  }) => {
    const largeOrdered = process.argv.includes("--large-ordered");
    if (largeOrdered) assert(process.argv.includes("--ordered"));
    const allReaders = process.argv.includes("--all-readers");
    if (allReaders) assert(largeOrdered && process.argv.includes("--prepublish"));
    if (process.argv.includes("--restart-history")) assert(allReaders);
    const contributions = largeOrdered ? 5 : 2;
    const units = (o) =>
      o.visibleObjects.filter(
        (c) => c.identity?.characteristics?.name === "Soldier Token",
      );
    const byId = (o, t) => o.visibleObjects.find((c) => c.handle === t.handle);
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
    // At the same table, the host chooses to play first. Every opening hand is basic lands.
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
    await deal();
    console.log("Private match", p.url());
    // The opener pays into join forces. All players decline additional contributions.
    // During upkeep Pass is already visible, but a phase change would empty
    // the fixture's mana pool before the sorcery becomes legal.
    await eventually(
      "active main phase",
      () =>
        row(p)?.turn?.phase === "precombat-main" &&
        row(p).turn.prioritySeatIds.includes(row(p).viewerSeatId),
    );
    await develop(["Alliance of Arms"], { White: contributions + 1 });
    await eventually("payable sorcery", () =>
      row(p).castOffers?.some((offer) =>
        row(p).visibleObjects.some(
          (object) =>
            object.handle === offer.source &&
            object.identity?.characteristics?.name === "Alliance of Arms",
        ),
      ),
    );
    await hand("Alliance of Arms");
    // The client may pass on the setup spell before a browser click lands.
    // Require the actual contribution prompt on either path.
    await eventually("join forces or priority", async () =>
      (await has("Yes")) || (await has("Resolve")),
    );
    if (!(await has("Yes"))) {
      await bt("Resolve").click({ timeout: 4000 }).catch(async (error) => {
        if (!(await has("Yes")) && (await has("Resolve")) && (await bt("Resolve").isEnabled().catch(() => false))) {
          throw error;
        }
      });
    }
    await until("Yes");
    await respond("Yes");
    for (let i = 0; i < contributions; i++) await label("One more: Chosen number");
    await label("Confirm");
    await label("Pay");
    await others("No", seats.slice(1));
    await others("Confirm", seats);
    await until("Pass");
    // Keep priority on our own spells while the six views and a reconnect
    // are checked. With no payable response the client otherwise auto-passes.
    if (await has("Set stop on Main 1")) await label("Set stop on Main 1");
    await until("Main 1 (stop set)");
    if (process.argv.includes("--ordered")) {
      const decoys = process.argv.includes("--decoys") ? 15 : 0;
      const inert = "Darksteel Relic";
      const relics = (view) => view.visibleObjects.filter((card) =>
        card.identity?.characteristics?.name === inert &&
        view.zones.some((zone) => zone.handle === card.zone && zone.zoneType === "battlefield"),
      );
      if (decoys) {
        // 33 visible players and permanents yield 1,056 ordered off-diagonal
        // pairs. Only 18 of them can take damage. Keep all 306 legal pairs.
        await develop(Array(decoys).fill(inert), { Red: 1 });
        for (let i = 1; i <= decoys; ++i) {
          await until("Pass");
          const copies = p.getByRole("button", { name: inert + ", in your hand", exact: true });
          assert.equal(await copies.count(), decoys + 1 - i);
          await copies.last().click();
          const actions = p.getByRole("group", { name: "Actions for " + inert });
          if (await actions.waitFor({ state: "visible", timeout: 2500 }).then(() => true).catch(() => false)) {
            await actions.getByRole("button", { name: /^(Confirm|Cast|Play)/ }).click();
            await actions.waitFor({ state: "hidden", timeout: 5000 }).catch(() => {});
          }
          await until("Resolve");
          await label("Resolve");
          await eventually("artifact " + i + " resolved", () =>
            seats.every(a => row(a) && !row(a).stack.length && relics(row(a)).length === i),
          );
          console.log("Ineligible battlefield artifacts", i);
        }
        await capture("ordered-decoys");
      }
      const arc = () =>
        row(p).castOffers?.find((offer) =>
          row(p).visibleObjects.some(
            (o) =>
              o.handle === offer.source &&
              o.identity?.characteristics?.name === "Arc Trail",
          ),
        );
      // Measure the snapshots the browser actually received. Keep the
      // setup controls and gameplay clicks separate from service waits.
      const times = {};
      const started = performance.now();
      const mark = name => { times[name] ??= Math.round(performance.now() - started); };
      const requests = new Map();
      const observePost = request => {
        if (request.method() === "POST" && /\/v1\/games\/[^/]+\/(developer|commands)/.test(request.url())) {
          const name = "post" + requests.size;
          requests.set(request, name);
          mark(name);
        }
      };
      const observeResponse = response => {
        const name = requests.get(response.request());
        if (name) mark(name + "Response");
      };
      p.on("request", observePost);
      p.on("response", observeResponse);
      const watch = setInterval(() => {
        const view = row(p);
        if (view.visibleObjects.some(o => o.identity?.characteristics?.name === "Arc Trail")) mark("cardVisible");
        const mana = view.players.find(u => u.seatId === view.viewerSeatId).manaPool;
        if (mana.reduce((n, m) => n + Number(m.amount), 0) >= 2) mark("manaVisible");
        if (arc()) mark("offerVisible");
      }, 50);
      try {
        await develop(["Arc Trail"], { Red: decoys ? 1 : 2 });
        mark("settingsClosedAndPassReady");
        await eventually("ordered damage offer", () => !!arc());
        mark("offerVisible");
      } finally {
        clearInterval(watch);
        p.off("request", observePost);
        p.off("response", observeResponse);
        console.log("Ordered setup milestones (ms from opening developer controls)", JSON.stringify(times));
      }
      const before = row(p);
      const key = (t) => t.handle ?? t.seatId;
      const candidates = [
        ...before.players.map((u) => u.seatId),
        ...units(before).map((o) => o.handle),
      ];
      assert.equal(new Set(candidates).size, 6 * (1 + contributions));
      assert.equal(relics(before).length, decoys);
      const [left, right] = arc().slots;
      if (largeOrdered) {
        assert.equal(left.secondTargetMasks?.length, candidates.length);
        for (const words of left.secondTargetMasks) {
          assert.equal(words.length, Math.ceil(candidates.length / 32));
          assert.equal(words.at(-1) >>> (candidates.length % 32), 0);
        }
      }
      const pairs = left.secondTargetMasks
        ? left.targets.flatMap((first, i) =>
          right.targets.flatMap((second, j) =>
            (left.secondTargetMasks[i][j >>> 5] & (1 << (j & 31))) !== 0
              ? [key(first) + "/" + key(second)] : []))
        : left.tuples.map((tuple) => tuple.map(key).join("/"));
      const expected = candidates.flatMap((a) =>
        candidates.filter((b) => b !== a).map((b) => a + "/" + b),
      );
      assert.deepEqual(pairs.sort(), expected.sort());
      const players = arc()
        .slots[0].targets.filter((t) => t.kind === "seat")
        .map((t) => t.seatId);
      const first = players.at(-1);
      const second = players.at(-2);
      const pick = async (seat) => {
        await p.locator('[data-camera-seat="' + seat + '"]').click();
        await wait(450);
      };
      if (await has("View the whole table"))
        await label("View the whole table");
      const decision = performance.now();
      await hand("Arc Trail");
      await eventually("ordered target buttons", async () =>
        await p.locator('[data-camera-seat="' + second + '"][aria-label^="Target "]').count() > 0);
      console.log("Ordered hand click to target controls (ms)", Math.round(performance.now() - decision));
      await pick(second);
      await label("Undo");
      await pick(first);
      await capture("ordered-second");
      const finalChoice = performance.now();
      await p.locator('[data-camera-seat="' + second + '"]').click();
      await until("Resolve");
      console.log("Ordered last click to stack control (ms)", Math.round(performance.now() - finalChoice));
      assert.deepEqual(row(p).stack[0].targets.map(key), [first, second]);
      assert(
        !row(p)
          .players.find((u) => u.seatId === row(p).viewerSeatId)
          .manaPool.some((m) => Number(m.amount)),
      );
      const orderedStack = row(p).throughEventSequence;
      await capture("ordered-stack");
      await label("Resolve");
      await until("Pass");
      await eventually("all six see ordered damage", () =>
        seats.every((a) => {
          const view = row(a);
          return (
            !view.stack.length &&
            units(view).length === 6 * contributions &&
            relics(view).length === decoys &&
            view.players.every(
              (u) =>
                Number(u.life) ===
                Number(before.players.find((x) => x.seatId === u.seatId).life) -
                  (u.seatId === first ? 2 : u.seatId === second ? 1 : 0),
            )
          );
        }),
      );
      await capture("ordered-result");
      console.log(
        "PASS ordered tuples",
        pairs.length,
        "distinct pairs, six agreeing views",
      );
      if (largeOrdered) {
        const { checkArchive } = await import("./multiplayer-archive.mjs");
        const match = new URL(p.url()).searchParams.get("match");
        const resolved = row(p).throughEventSequence;
        const verify = (stack) => async (o, _, full) => {
          assert.equal(o.players.length, 6);
          assert.equal(units(o).length, 6 * contributions);
          assert.equal(o.stack.length, stack ? 1 : 0);
          if (stack) assert.deepEqual(o.stack[0].targets.map(key), [first, second]);
          for (const u of o.players) {
            const hand = o.zones.find(z => z.zoneType === "hand" && z.ownerSeatId === u.seatId);
            assert.equal(Boolean(hand.objects), full || o.viewerSeatId === u.seatId);
            const hit = u.seatId === first ? 2 : u.seatId === second ? 1 : 0;
            assert.equal(+u.life, 40 - (stack ? 0 : hit));
          }
        };
        const owners = seats.map(a => row(a).viewerSeatId);
        assert.equal(new Set(owners).size, 6);
        assert.deepEqual(new Set(owners), new Set(before.players.map(u => u.seatId)));
        const verified = new Set();
        let reads = 0;
        const observeRead = request => {
          if (/\/v1\/games\/[^/]+\/(history|replay)$/.test(request.url())) reads++;
        };
        for (const a of seats) a.on("request", observeRead);
        for (const a of seats.slice(1)) await concede(a);
        await p.getByText("You won", {exact:true}).waitFor();
        if (!allReaders) await Promise.all(seats.slice(1).map(a => a.close()));
        if (process.argv.includes("--prepublish")) {
          await waitForPortableArchive(before.basis, eventually);
          assert.equal(reads, 0);
        }
        for (const a of seats) a.off("request", observeRead);
        const inspect = async (a, index) => {
          const seen = new Set();
          const check = stack => async (o, page, full) => {
            assert.equal(page, a);
            assert.equal(o.viewerSeatId, owners[index]);
            assert.equal(o.basis.gameId, before.basis.gameId);
            assert.equal(o.basis.contextId, before.basis.contextId);
            assert.equal(relics(o).length, decoys);
            await verify(stack)(o, page, full);
            seen.add(String(stack) + "/" + full);
          };
          await checkArchive({
            row, seats, has, label, bt, eventually, web,
            capture: index === 0 ? capture : (name, seat) => capture("seat-" + index + "-" + name, seat),
          }, a, match, [[Number(orderedStack), check(true)], [Number(resolved), check(false)]], {
            perspective: owners[index], bothModes: true, renderHands: true,
            retryHistory: index === 0 && process.argv.includes("--retry-history"),
            refreshSession: index === 1 && process.argv.includes("--refresh-session"),
          });
          assert.equal(seen.size, 4, "expected two positions in both modes");
          verified.add(owners[index]);
          console.log("PASS ordered archive seat", index, "both modes", orderedStack, resolved);
        };
        if (allReaders) {
          // A real process restart must occur before the other readers begin.
          const width = process.argv.includes("--restart-history") ? 1 : 2;
          for (let i = 0; i < seats.length; i += width)
            await Promise.all(seats.slice(i, i + width).map((page, j) => inspect(page, i + j)));
          assert.deepEqual(verified, new Set(owners));
        } else await inspect(p, 0);
        console.log("PASS large ordered cast and replay", orderedStack, resolved);
        return;
      }
    }
    if (process.argv.includes("--variable")) {
      await develop(["Downpour"], { Blue: 2 });
      const quote = () =>
        row(p).castOffers?.find(
          (o) => o.slots?.length === 3 && o.slots[0].minimum === 0,
        );
      await eventually("up to three independent creatures", () => !!quote());
      const before = row(p);
      const candidates = quote().slots[0].targets;
      const requested = [1, 2, 6];
      const sent = [];
      const observe = (r) => {
        if (!r.url().includes("/v1/games/") || r.method() !== "POST") return;
        function inspect(o) {
          if (!o || typeof o !== "object") return;
          if (o.permanentTargets?.length === requested.length)
            sent.push(
              o.permanentTargets.map(
                (t) => candidates.findIndex((v) => v.handle === t.handle) + 1,
              ),
            );
          else Object.values(o).forEach(inspect);
        }
        inspect(r.postDataJSON());
      };
      p.on("request", observe);
      assert.equal(candidates.length, 12);
      if (await has("View the whole table"))
        await label("View the whole table");
      await wait(1000);
      await hand("Downpour");
      const pickTarget = async (index) => {
        await p
          .locator(
            '[data-anchor="card:' +
              candidates[index - 1].handle +
              '"] button[data-board-card]',
          )
          .first()
          .click({ timeout: 7000 });
        await wait(500);
      };
      await pickTarget(1);
      await pickTarget(2);
      await capture("variable-two");
      await pickTarget(6);
      await until("Resolve");
      const locations = row(p).stack[0].targets;
      assert.equal(locations.length, 3);
      assert.equal(new Set(locations.map((t) => t.handle)).size, 3);
      const counts = (view, objects) =>
        view.players.map(
          (player) =>
            objects.filter((o) => o.controllerSeatId === player.seatId).length,
        );
      p.off("request", observe);
      assert.deepEqual(sent, [requested]);
      const expected = counts(
        before,
        requested.map((i) => byId(before, candidates[i - 1])),
      );
      assert.deepEqual(
        counts(
          row(p),
          locations.map((t) => byId(row(p), t)),
        ),
        expected,
      );
      await capture("variable-stack");
      await label("Resolve");
      await until("Pass");
      await eventually("six agreeing tapped boards", () =>
        seats.every((a) => {
          const o = row(a);
          return (
            o.stack.length === 0 &&
            units(o).length === 12 &&
            JSON.stringify(
              counts(
                o,
                units(o).filter((c) => c.tapped),
              ),
            ) === JSON.stringify(expected)
          );
        }),
      );
      assert(
        !row(p)
          .players.find((x) => x.seatId === row(p).viewerSeatId)
          .manaPool.some((x) => x.color === "blue" && Number(x.amount) > 0),
      );
      console.log("Downpour resolved on three distinct tokens", expected);
      await capture("variable-end");
    }
    const targetCount = process.argv.includes("--nine") ? 9 : 6;
    const paidX = targetCount === 9 || process.argv.includes("--paid-x");
    const spell = paidX ? "Word of Binding" : "Hex";
    const funds = paidX ? targetCount + 2 : 6;
    const targetRoute = (view) =>
      view.castOffers
        ?.flatMap((offer) =>
          paidX
            ? (offer.xChoices ?? []).filter(
                (price) => Number(price.x) === targetCount,
              )
            : [offer],
        )
        .find(
          (offer) =>
            (offer.slots?.[0]?.maximum ?? offer.slots?.length) === targetCount,
        );
    await develop([spell], { Black: funds });
    await eventually(
      "twelve tokens and the selected target count",
      () =>
        seats.every((a) => row(a) && units(row(a)).length === 12) &&
        !!targetRoute(row(p)),
    );
    const baseView = row(p);
    const offer = targetRoute(baseView);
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
    const order =
      targetCount === 9 ? [2, 4, 6, 8, 12, 10, 11, 9, 7] : [2, 4, 6, 8, 12, 10];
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
    await hand(spell);
    if (paidX) {
      await until("Increase Value of X");
      assert(await bt("Increase Value of X").isDisabled());
      await label("Decrease Value of X");
      await label("Increase Value of X");
      await capture("paid-x");
      await label("Continue");
    }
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
      if (o.permanentTargets?.length === targetCount)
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
    for (const i of order.slice(5)) await pick(i);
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
    checkPrivate(baseView, funds);
    const checkFrame = (o, onStack) => {
      checkPrivate(o, 0);
      const survivors = onStack ? units(baseView) : remaining;
      assert.deepEqual(
        counts(units(o)),
        onStack || paidX ? all : counts(remaining),
      );
      // Cross-view handles are intentionally opaque. Tapped state also
      // distinguishes otherwise identical creatures under the same controller.
      const tapped = (objects) => counts(objects.filter((card) => card.tapped));
      const expected =
        !onStack && paidX
          ? counts([...victims, ...remaining.filter((card) => card.tapped)])
          : tapped(survivors);
      assert.deepEqual(tapped(units(o)), expected);
      assert.equal(o.stack.length, onStack ? 1 : 0);
      if (onStack) {
        const t = o.stack[0].targets;
        assert.equal(t.length, targetCount);
        assert.equal(new Set(t.map((t) => t.handle)).size, targetCount);
        const actual = t.map((t) => byId(o, t));
        assert(actual.every((u) => units(o).includes(u)));
        assert.deepEqual(counts(actual), counts(victims));
        assert.deepEqual(tapped(actual), tapped(victims));
      }
    };
    const agree = async (onStack) => {
      await eventually("agreement across six seats", async () => {
        if (
          !seats.every(
            (a) =>
              row(a)?.stack.length === (onStack ? 1 : 0) &&
              units(row(a)).length === (onStack || paidX ? 12 : 6),
          )
        )
          return false;
        if (new Set(seats.map((a) => row(a).throughEventSequence)).size !== 1)
          return false;
        return (await both(arrows)).every(
          (n) => n === (onStack ? targetCount : 0),
        );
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
      spell,
      perSeatSelections: counts(victims),
      perSeatSurvivors: paidX ? all : counts(remaining),
    });
    const matchId = new URL(p.url()).searchParams.get("match");
    let replayRequests = 0;
    for (const seat of seats) {
      seat.on("request", (request) => {
        if (new URL(request.url()).pathname.endsWith("/replay")) replayRequests++;
      });
    }
    for (const a of seats.slice(1)) await concede(a);
    await p.getByText("You won", { exact: true }).waitFor();
    await Promise.all(seats.slice(1).map((a) => a.close()));

    if (process.argv.includes("--prepublish")) {
      await waitForPortableArchive(baseView.basis, eventually);
      assert.equal(replayRequests, 0);
      console.log("PASS game archived before first replay request");
    }
    // Use the finished game's own history and seek through the replay control.
    const steps = new Set(),
      frames = new Map(),
      replayErrors = [];
    const pending = new Set();
    const parseFrame = async (r) => {
      if (
        !r.url().includes("/v1/games/") ||
        !["/history", "/replay"].some((path) => r.url().endsWith(path))
      )
        return;
      if (!r.ok()) {
        replayErrors.push(new Error("Archive response " + r.status()));
        return;
      }
      try {
        const { data } = await r.json();
        if (r.url().includes("/history"))
          for (const e of data.events) steps.add(e.eventSequence);
        if (r.url().includes("/replay")) {
          const asked = r.request().postDataJSON();
          assert.deepEqual(data.request, asked);
          assert.equal(asked.perspectiveSeatId, playerIds[0]);
          assert.equal(data.snapshot.viewerSeatId, playerIds[0]);
          assert.equal(
            data.snapshot.throughEventSequence,
            asked.atEventSequence,
          );
          frames.set(asked.mode + ":" + asked.atEventSequence, data.snapshot);
        }
      } catch (error) {
        replayErrors.push(error);
      }
    };
    const observe = (response) => {
      const job = parseFrame(response);
      pending.add(job);
      void job.finally(() => pending.delete(job));
      return job;
    };
    p.on("response", observe);
    await p.goto(web + "/league/history/" + matchId, { waitUntil: "commit" });
    const slider = p.getByLabel("Replay position", { exact: true });
    const failed = p.getByLabel("Replay unavailable", { exact: true });
    await slider.or(failed).first().waitFor({ timeout: 1250000 });
    // A private retry can hide failure of the initial full-table publication.
    if (await failed.isVisible()) throw Error(await failed.innerText());
    // Completed games may open with every hand revealed. This check verifies
    // the original participant's view, even if a full frame arrives later.
    const visibility = bt("Full information");
    if (process.argv.includes("--ordered")) {
      assert.equal(await visibility.getAttribute("aria-pressed"), "true");
      await Promise.all(pending);
      const ordered = [...steps].sort((a, b) => Number(a) - Number(b));
      const last = ordered.at(-1);
      assert(Number(last) > Number(resultStep));
      for (const seq of [stackStep, resultStep, last]) {
        const index = ordered.indexOf(seq);
        assert(index >= 0);
        await slider.fill(String(index));
        const key = "completed-full-information:" + seq;
        await eventually("full archive " + seq, () =>
          replayErrors.length || frames.has(key),
        );
        assert.deepEqual(replayErrors, []);
        const frame = frames.get(key);
        const hands = frame.zones.filter((z) => z.zoneType === "hand");
        assert.equal(hands.length, 6);
        assert(hands.every((zone) => zone.objects));
        assert.equal(frame.stack.length, seq === stackStep ? 1 : 0);
        if (seq === stackStep)
          assert.equal(new Set(frame.stack[0].targets.map((t) => t.handle)).size, targetCount);
        if (seq !== last)
          assert.equal(units(frame).length, seq === stackStep ? 12 : 6);
        console.log("Full replay", seq, "six hands visible");
      }
      await visibility.click();
      const key = "historical-seat:" + last;
      await eventually("private terminal archive", () =>
        replayErrors.length || frames.has(key),
      );
      assert.deepEqual(replayErrors, []);
      const hands = frames.get(key).zones.filter((z) => z.zoneType === "hand");
      assert.equal(hands.length, 6);
      for (const zone of hands) {
        if (zone.ownerSeatId === playerIds[0]) assert(zone.objects);
        else assert(!zone.objects);
      }
      console.log("Private replay", last, "only the viewer's hand visible");
    }

    if (
      (await visibility.isVisible()) &&
      (await visibility.getAttribute("aria-pressed")) === "true"
    ) {
      await visibility.click();
      await eventually(
        "participant view",
        () =>
          replayErrors.length ||
          [...frames.keys()].some((key) => key.startsWith("historical-seat:")),
      );
      assert.deepEqual(replayErrors, []);
      await slider.waitFor({ timeout: 60000 });
    }
    if (await has("View the whole table")) await label("View the whole table");
    await Promise.all(pending);
    for (const [seq, onStack] of [
      [stackStep, true],
      [resultStep, false],
    ]) {
      await slider.waitFor({ timeout: 60000 });
      const index = [...steps]
        .sort((a, b) => Number(a) - Number(b))
        .indexOf(seq);
      assert(index >= 0, "missing event " + seq);
      await slider.fill(String(index));
      const key = "historical-seat:" + seq;
      await eventually(
        "archive frame " + seq,
        () => replayErrors.length || frames.has(key),
      );
      assert.deepEqual(replayErrors, []);
      checkFrame(frames.get(key), onStack);
      await eventually("replay board " + seq, async () => {
        // A tapped token's accessible label can include its state. Compare
        // every rendered battlefield anchor with the issued replay handles.
        const expected = units(frames.get(key))
          .map((o) => "card:" + o.handle)
          .sort();
        const rendered = await p
          .locator(
            '[data-anchor^="card:"] button[data-board-card][data-zone="battlefield"]:not([data-pile])[aria-label*="Soldier Token"]',
          )
          .evaluateAll((nodes) =>
            nodes.map((n) => n.closest("[data-anchor]").dataset.anchor).sort(),
          );
        return (
          JSON.stringify(rendered) === JSON.stringify(expected) &&
          (await arrows(p)) === (onStack ? targetCount : 0)
        );
      });
      await capture(onStack ? "archive-stack" : "archive-end");
      console.log("Replay", seq, "arrows", await arrows(p));
    }
    p.off("response", observe);
    await Promise.all(pending);
    assert.deepEqual(replayErrors, []);
    if (
      paidX &&
      !process.argv.includes("--variable") &&
      process.env.SPELLWAKE_TEST_LAB_PROJECT
    ) {
      const { gameId, contextId } = baseView.basis;
      execFileSync(
        process.platform === "win32" ? "python" : "python3",
        [
          fileURLToPath(
            new URL("./verify_target_identities.py", import.meta.url),
          ),
          process.env.SPELLWAKE_TEST_LAB_PROJECT,
          gameId,
          contextId,
          String(stackStep),
          String(resultStep),
          "tap",
          ...order.map(String),
        ],
        { stdio: "inherit" },
      );
    }
    console.log("PASS • six client views, reconnect and replay");
  },
);
