// Run one live case at a time against local:dev with the development controls enabled.
// node scripts/verify-multiplayer.mjs planes | giant | emperor
// Set SPELLWAKE_TEST_EVIDENCE for JPEGs. The local mailbox creates new test accounts.
// Reopen an existing local archive with giant <evidence-file.json> after restarting the API.
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";
import { checkArchive } from "./multiplayer-archive.mjs";
import { verifyPermission } from "./multiplayer-permission.mjs";
import { verifyTeamAttack } from "./multiplayer-attack.mjs";
import { localTable } from "./multiplayer-browser.mjs";
const mode = process.argv[2];
const modes = {
  planes: "Free-for-All",
  giant: "Two-Headed Giant",
  emperor: "Emperor (3v3)",
};
assert(Object.hasOwn(modes, mode), "Select planes, giant or emperor");
// Use giant --first-attacks and giant --defer to exercise both tied declarations.
// giant --two-places checks a two-attacker limit with one already committed.
// giant --team-block-limit --prepublish requires automatic publication before any replay read.
// Append --retry-history to a giant attack scenario to interrupt the first seat’s initial history read.
// Append --refresh-session to exercise real session rotation for the second lab seat.
// giant --partial-limit checks a partially occupied limit on just one opponent.
// giant --paid-team cancels the second payment and redeclares. With --no-spare
// only the teammate with an untapped helper is eligible to attack.
// --team-block-limit and --team-menace verify staged blockers across both heads.
// --team-companion needs another creature to block. --team-required defers
// two simultaneous "must be blocked" obligations to the second teammate.
// --team-helper and --team-conflict stage Menace alongside a forced block
// with and without a separate creature available for Hollow Warrior.
const tie = mode === "giant" && [
  "--first-attacks", "--defer", "--two-places", "--partial-limit", "--paid-team", "--no-spare",
  "--team-helper", "--team-conflict",
  "--team-block-limit", "--team-menace", "--team-companion", "--team-required", "--permission",
].includes(process.argv[3])
  ? process.argv[3] : null;
const partial = tie === "--partial-limit" || (tie && tie.startsWith("--team-"));
const resume =
  mode === "giant" && !tie && process.argv[3]
    ? JSON.parse(await readFile(process.argv[3], "utf8"))
    : null;
if (resume) {
  assert.match(resume.matchId, /^[a-f0-9-]{36}$/);
  assert(resume.returningSeat);
  assert(resume.frames?.length >= 2);
}
await localTable(
  {
    count: resume ? 1 : mode === "giant" ? 4 : 6,
    prefix: resume ? "recheck" : mode,
    returningSeat: resume?.returningSeat,
  },
  async (ctx) => {
    const {
      p,
      q,
      seats,
      both,
      username,
      bt,
      label,
      until,
      click,
      has,
      act,
      deal,
      eventually,
      row,
      develop,
      hand,
      capture,
      lobby,
      concede,
      web,
    } = ctx;
    const archive = (page, match, checks) =>
      checkArchive(
        mode === "giant"
          ? {
              ...ctx,
              capture: (name, a) =>
                capture("seat-" + seats.indexOf(a) + "-" + name, a),
            }
          : ctx,
        page,
        match,
        checks,
        {
          perspective: resume?.owner,
          bothModes: mode === "giant",
          renderHands: mode === "giant",
          retryHistory: Boolean(tie && page === p && process.argv.includes("--retry-history")),
          refreshSession: Boolean(tie && page === q && process.argv.includes("--refresh-session")),
        },
      );
    const giantReplay = async (a, spec) => {
      await archive(
        a,
        spec.matchId,
        spec.frames.map(([pos, ours, theirs, terminal, hit]) => [
          pos,
          async (o, _, full) => {
            const viewer = o.players.find((u) => u.seatId === spec.owner);
            assert(viewer);
            const viewingTeam = o.players.find(
              (u) => u.seatId === o.viewerSeatId,
            ).teamId;
            assert.equal(o.players.length, 4);
            for (const u of o.players) {
              assert.equal(+u.life, u.teamId === viewer.teamId ? ours : theirs);
              assert.equal(
                u.eliminated,
                !!terminal && u.teamId === viewer.teamId,
              );
              const hand = o.zones.find(
                (z) => z.zoneType === "hand" && z.ownerSeatId === u.seatId,
              );
              assert(hand);
              assert.equal(!!hand.objects, full || u.teamId === viewingTeam);
            }
            if (hit)
              assert.deepEqual(
                o.visibleObjects
                  .flatMap((c) => c.commander?.combatDamage ?? [])
                  .map((h) => [h.seatId, +h.amount]),
                [[spec.owner, 2]],
              );
          },
        ]),
      );
    };
    if (resume) return await giantReplay(p, resume);
    const id = (a) => row(a).viewerSeatId;
    const player = (a, who = a) =>
      row(a).players.find((u) => u.seatId === id(who));
    const seq = (a = p) => Number(row(a).throughEventSequence);
    const settled = async (check) =>
      eventually(
        "agreement across seats",
        () => seats.every((a) => row(a) && check(a)),
        180000,
      );
    const refresh = async (a) => {
      const start = seq(a);
      ctx.views.delete(a);
      await a.reload({ waitUntil: "commit" });
      await until("Settings", a);
      await eventually("restored seat", () => row(a) && seq(a) >= start);
    };
    await label("Play Untitled");
    await click("Open");
    await click("Private");
    if (mode !== "planes") {
      await click("Free-for-All");
      await click(modes[mode]);
    }
    if (mode === "planes") {
      await click("4 seats");
      await click("6 seats");
    }
    if (mode === "planes") {
      await click("No");
      await click("Yes");
    }
    await wait(600);
    await p
      .getByRole("button", { name: "Create table", exact: true })
      .last()
      .click();
    await until("Invite");
    await lobby();
    await capture("lobby");
    let defenderIndex;
    if (partial) {
      // The invitees join concurrently. Use the first seat on the opposing
      // team, even when a different browser won the race for that seat.
      const firstOpponent = p.getByText(/^Team B \u00b7 2 \/ 2$/).locator("..")
        .locator("[data-seat]").first();
      const names = await firstOpponent.innerText();
      defenderIndex = seats.findIndex((_, i) => names.includes(username(i)));
      assert(defenderIndex > 0, "identify starting defender in the lobby");
    }
    for (const a of seats) {
      await label("Ready", a);
      await wait(450);
    }
    await both((a) => until("Roll", a));
    await both((a) => label("Roll", a));
    if (mode === "planes") {
      await act(username(0));
      await deal({ reloadFirst: true });
      await until("Pass");
      await settled((a) => row(a).players.length === 6);
      const die = p.getByRole("button", { name: /^Roll planar die for / });
      const mana = () =>
        player(p).manaPool.reduce((n, m) => n + Number(m.amount), 0);
      const active = async () =>
        (
          await p
            .locator('[aria-label*=", active planar card."]')
            .first()
            .getAttribute("aria-label")
        ).split(", active planar card.")[0];
      const faces = new Set();
      const unsupported = (reason) => {
        throw Error(
          "INCOMPLETE random Planechase case: " +
            reason +
            ". Re-run on a fresh table.",
        );
      };
      let triggerPos, triggerRolls, returnPos, changedPos;
      const owners = new Set(seats.map(id));
      assert.equal(owners.size, 6);
      const checkPrivacy = (o) => {
        const hands = o.zones.filter((z) => z.zoneType === "hand");
        assert.equal(hands.length, 6);
        assert.deepEqual(new Set(hands.map((z) => z.ownerSeatId)), owners);
        assert(owners.has(o.viewerSeatId));
        for (const z of hands) {
          const mine = z.ownerSeatId === o.viewerSeatId;
          assert.equal(z.visibility, mine ? "visible" : "hidden");
          if (mine) assert(Array.isArray(z.objects));
          else assert.equal(z.objects, undefined);
        }
      };
      const checkTrigger = (o) => {
        assert.equal(o.planechase.lastRoll, "chaos");
        assert.equal(o.planechase.rollsThisTurn, triggerRolls);
        assert(
          o.stack.some((s) => s.label === "Triggered ability"),
          "missing pending chaos trigger",
        );
      };
      const roll = async (c) => {
        const before = seq(),
          balance = mana(),
          start = await active();
        assert.equal(row(p).planechase.rollsThisTurn, c);
        assert.equal(
          await die.getAttribute("aria-label"),
          c ? "Roll planar die for " + c + " mana" : "Roll planar die for free",
        );
        await die.click();
        await eventually(
          "planar roll",
          () => seq() > before && row(p).planechase.nextRollCost === c + 1,
        );
        assert.equal(mana(), balance - c);
        const face = row(p).planechase.lastRoll;
        console.log({
          sequence: seq(),
          c,
          balance,
          remaining: mana(),
          face,
          start,
        });
        await capture("roll" + c);
        faces.add(face);
        if (face === "planeswalk") {
          await eventually(
            "plane change",
            async () => (await active()) !== start,
          );
          assert(row(p).planechase.departed.includes(start));
          changedPos = seq();
          await capture("change");
        }
      };
      await capture("start");
      await roll(0);
      if (row(p).stack.length || row(p).decisions.length)
        unsupported("opening roll requires a decision");
      for (const a of seats) checkPrivacy(row(a));
      await eventually("second roll needs mana", () => die.isDisabled());
      await develop(["Fervor"], { Red: 3, Black: 6 });
      await eventually("floating mana", () => mana() === 9);
      const first = seq() + 1;
      await hand("Fervor");
      await eventually("spell on stack", () => seq() >= first);
      assert.equal(mana(), 6);
      if (row(p).stack.length) {
        assert(await die.isDisabled());
        await capture("priority");
      }
      if ((await has("Resolve")) && (await bt("Resolve").isEnabled()))
        await bt("Resolve")
          .click({ timeout: 1200 })
          .catch(async (e) => {
            if (await has("Resolve")) throw e;
          });
      await eventually(
        "all passed",
        () => seq() === first + 6 && row(p).stack.length === 0,
        180000,
      );
      const order = row(p).players.map((u) => u.seatId);
      const start = order.indexOf(id(p));
      for (let offset = 0; offset < 6; offset++) {
        await eventually("priority at " + (first + offset), () =>
          ctx.priorities.has(first + offset),
        );
        assert.deepEqual(ctx.priorities.get(first + offset), [
          order[(start + offset) % 6],
        ]);
      }
      await until("Pass");
      await label("Set stop on Main 2");
      await label("Your commander Ayara, First of Locthwain, in command zone");
      await settled(
        (a) =>
          Number(player(a, q).life) === 39 && Number(player(a, p).life) === 41,
      );
      await until("Pass");
      await label("Pass");
      await eventually("attack", () => has("All Attack"), 240000);
      await label("Ayara, First of Locthwain");
      await label("Target " + username(1) + ", 39 life");
      await capture("marked");
      await label("1 Attacker");
      await settled((a) => Number(player(a, q).life) === 37);
      const hitCheck = () => {
        for (const a of seats) {
          let o = row(a),
            hits = o.visibleObjects.filter(
              (x) => x.commander?.combatDamage.length,
            );
          assert.equal(hits.length, 1);
          assert.equal(hits[0].ownerSeatId, row(p).viewerSeatId);
          assert.equal(
            hits[0].commander.combatDamage[0].seatId,
            row(q).viewerSeatId,
          );
          assert.equal(+hits[0].commander.combatDamage[0].amount, 2);
          assert.equal(+hits[0].commander.combatDamage[0].lossThreshold, 21);
          checkPrivacy(o);
          assert.equal(
            +o.players.find((u) => u.seatId === row(q).viewerSeatId).life,
            37,
          );
        }
      };
      hitCheck();
      const hitPos = seq();
      await capture("hit");
      await capture("received", q);
      await eventually(
        "second main",
        () => row(p).turn.step === "postcombat-main",
        240000,
      );
      await develop([], { Black: 210 });
      await eventually("mana for paid rolls", () => mana() === 210);

      for (
        let c = 1;
        c <= 20 && !(faces.has("chaos") && faces.has("planeswalk"));
        c++
      ) {
        const plane = await active();
        await roll(c);
        if (
          row(p).planechase.lastRoll === "chaos" &&
          plane === "Akoum" &&
          !returnPos
        ) {
          triggerRolls = c + 1;
          checkTrigger(row(p));
          const target = row(p).decisions[0];
          assert.equal(target?.kind, "trigger-target");
          assert.equal(target.domain.targets.length, 1);
          triggerPos = seq();
          await refresh(p);
          assert.equal(seq(), triggerPos);
          assert.equal(row(p).decisions[0]?.kind, "trigger-target");
          assert.equal(row(p).decisions[0].domain.targets.length, 1);
          checkTrigger(row(p));
          checkPrivacy(row(p));
          await capture("target-reload");
          await refresh(q);
          checkTrigger(row(q));
          checkPrivacy(row(q));
          assert(!row(q).decisions.some((d) => d.kind === "trigger-target"));
        }
        const decision = row(p).decisions?.[0];
        if (decision && seq() !== triggerPos)
          unsupported(plane + " " + decision.kind);
        if (
          decision?.kind === "trigger-target" &&
          decision.domain.targets.length === 1 &&
          (await has("Ayara, First of Locthwain, tapped"))
        ) {
          assert(await bt("Confirm").isDisabled());
          await label("Ayara, First of Locthwain, tapped");
          await capture("chaos");
          await label("Confirm");
        }
        if (row(p).stack.length) {
          await eventually(
            "priority or trigger resolution",
            async () => !row(p).stack.length || (await has("Resolve")),
            120000,
          );
          if (await has("Resolve")) await label("Resolve");
          await eventually(
            "trigger resolved",
            () => !row(p).stack.length,
            180000,
          );
        }
        if (row(p).decisions?.[0]?.kind === "return-commanders") {
          await label("Ayara, First of Locthwain");
          await capture("return");
          await label("Confirm");
          await until(
            "Your commander Ayara, First of Locthwain, in command zone",
          );
          returnPos = seq();
          hitCheck();
        }
        if (row(p).decisions.length && !returnPos)
          unsupported("new choice on " + plane);
        await until("Pass");
      }
      assert(
        faces.has("chaos") && faces.has("planeswalk"),
        "Random rolls did not cover both faces in 21 attempts",
      );
      if (!triggerPos || !returnPos || !changedPos)
        unsupported(
          "the random deck did not exercise Akoum destruction and return",
        );
      const charge = row(p).planechase.nextRollCost;
      await refresh(q);
      assert.equal(row(q).planechase.nextRollCost, charge);
      hitCheck();
      await capture("rejoin", q);
      const departed = seats[4],
        exit = id(departed);
      await concede(departed);
      await until(username(4) + ", eliminated");
      assert(Number(player(p).life) > 0);
      await capture("out");
      if (mana() < charge) {
        await develop([], { Black: charge });
        await eventually("extra roll payment", () => mana() >= charge);
      }
      await roll(charge);
      if (row(p).stack.length || row(p).decisions.length)
        unsupported("post-departure trigger requires follow-up");
      await settled(
        (a) =>
          player(a, departed).eliminated &&
          row(a).planechase.nextRollCost === charge + 1,
      );
      const last = seq(),
        matchId = new URL(p.url()).searchParams.get("match");
      for (const a of [seats[5], seats[2], seats[3], q]) await concede(a);
      await until("Leave table");
      const historical = [
        [
          triggerPos,
          async (o) => {
            checkTrigger(o);
            checkPrivacy(o);
          },
        ],
        [
          returnPos,
          async (o) => {
            assert(!o.stack.length);
            checkPrivacy(o);
            assert.equal(
              o.visibleObjects.find(
                (x) =>
                  x.ownerSeatId === id(p) && x.commander?.combatDamage.length,
              )?.commander.combatDamage[0].amount,
              "2",
            );
          },
        ],
        [
          hitPos,
          async (o) =>
            assert.equal(
              o.visibleObjects.find(
                (x) =>
                  x.ownerSeatId === id(p) && x.commander?.combatDamage.length,
              )?.commander.combatDamage[0].amount,
              "2",
            ),
        ],
        [
          last,
          async (o, a) => {
            assert(o.players.find((u) => u.seatId === exit).eliminated);
            assert.equal(o.planechase.nextRollCost, charge + 1);
            await capture("archive", a);
          },
        ],
      ];
      await archive(q, matchId, historical);
      // Each participant must see their own hand and only their own hand.
      for (const a of seats.filter((s) => s !== q)) {
        await archive(a, matchId, [
          [
            triggerPos,
            async (o) => {
              checkTrigger(o);
              assert.equal(
                o.zones.filter((z) => z.zoneType === "hand").length,
                6,
              );
              checkPrivacy(o);
              await capture("archive-seat-" + seats.indexOf(a), a);
            },
          ],
        ]);
      }
    }
    if (mode === "giant") {
      const failures = [];
      for (const a of seats)
        a.on("response", (r) => {
          if (
            r.url().endsWith("/commands") &&
            r.status() === 409 &&
            r.request().postDataJSON()?.action?.kind === "pass"
          )
            failures.push(r.status());
        });
      await act(username(partial ? defenderIndex : 0));
      await deal();
      await settled((a) => row(a).turn?.step === "precombat-main");
      const mate = seats.find(
        (a) => a !== p && player(a).teamId === player(p).teamId,
      );
      const enemy = partial ? seats[defenderIndex] : seats.find((a) => player(a).teamId !== player(p).teamId);
      assert(mate && enemy);
      if (!partial && await has("Main 1 (stop set)")) await label("Main 1 (stop set)");
      const ownTeam = player(p).teamId;
      const check = (o, ours, theirs) => {
        const viewer = o.players.find((u) => u.seatId === o.viewerSeatId);
        assert.equal(o.players.length, 4);
        for (const u of o.players) {
          assert(u.sharedTeamLife);
          assert.equal(+u.life, u.teamId === ownTeam ? ours : theirs);
          const zone = o.zones.find(
            (z) => z.zoneType === "hand" && z.ownerSeatId === u.seatId,
          );
          assert(zone);
          assert.equal(!!zone.objects, u.teamId === viewer.teamId);
        }
      };
      for (const a of seats) check(row(a), 60, 60);
      await capture("teams");
      if (tie === "--permission") return verifyPermission(ctx, { mate, enemy, id, seq, settled, refresh, check });
      if (tie) return verifyTeamAttack(ctx, {
        tie, mate, enemy, id, seq, settled, player, ownTeam, check, refresh, archive
      });
      await develop(["Fervor"], { Red: 3, Black: 9 });
      await until("Fervor, in " + username(0) + "\u2019s hand", mate);
      assert(!(await has("Fervor, in " + username(0) + "\u2019s hand", enemy)));
      await refresh(mate);
      await until("Fervor, in " + username(0) + "\u2019s hand", mate);
      await refresh(enemy);
      for (const a of seats) check(row(a), 60, 60);
      assert(!(await has("Fervor, in " + username(0) + "\u2019s hand", enemy)));
      await capture("reconnected", mate);
      const beforeCombat = seq();
      await hand("Swamp", mate);
      await until("Swamp", mate);
      if (await has("Pass", mate)) await label("Pass", mate);
      await eventually(
        "partial pass",
        () =>
          row(mate).turn.prioritySeatIds.length === 1 &&
          row(mate).turn.prioritySeatIds[0] === id(p),
      );
      await label("Swamp", mate);
      await until("Undo", mate);
      await capture("mana", mate);
      await label("Undo", mate);
      await label("Swamp", mate);
      await label("Add mana", mate);
      await eventually("mana committed", () =>
        player(mate).manaPool.some(
          (m) => m.color === "black" && +m.amount === 1,
        ),
      );
      // The teammate's mana update can arrive before the caster's own
      // hand action refreshes. A Pass button is present on both revisions.
      const manaRevision = seq(mate);
      await eventually(
        "priority after mana",
        async () =>
          seq(p) >= manaRevision &&
          player(p, mate).manaPool.some(
            (m) => m.color === "black" && +m.amount === 1,
          ) &&
          (await has("Pass", p)) &&
          (await bt("Pass", p).isEnabled()),
      );
      await hand("Fervor");
      await until("Fervor");
      await until("Pass");
      await label("Your commander Ayara, First of Locthwain, in command zone");
      await settled(
        (a) =>
          Number(player(a).life) === (player(a).teamId === ownTeam ? 61 : 58),
      );
      for (const a of seats) check(row(a), 61, 58);
      await until("Pass");
      await capture("life");
      await label("Set stop on Main 2");
      await label("Pass");
      await eventually("attack", () => has("All Attack"), 180000);
      await label("Ayara, First of Locthwain");
      const defenders = p.getByRole("button", {
        name: /^Target .+Shared life/,
      });
      await defenders.first().waitFor();
      assert.equal(await defenders.count(), 2);
      await capture("choices");
      const letter = String.fromCharCode(65 + player(enemy).teamId);
      await label(
        "Target " +
          username(seats.indexOf(enemy)) +
          ", Team " +
          letter +
          " \u00b7 Shared life, 58 life",
      );
      await label("1 Attacker");
      await settled((a) => Number(player(a, enemy).life) === 56);
      await eventually(
        "second main",
        () => row(p).turn.step === "postcombat-main",
        180000,
      );
      const team = seats.filter((a) => player(a).teamId === ownTeam).map(id);
      const opponents = seats
        .filter((a) => player(a).teamId !== ownTeam)
        .map(id);
      const timeline = [...ctx.priorities.entries()].sort(([a], [b]) => a - b);
      const passes = timeline.filter(([n]) => n > beforeCombat);
      const cycle = passes.some(
        ([n, holders]) =>
          holders.length === 2 &&
          team.every((s) => holders.includes(s)) &&
          ctx.priorities.get(n + 1)?.length === 1 &&
          ctx.priorities.get(n + 1)[0] === holders[1] &&
          opponents.every((s) => ctx.priorities.get(n + 2)?.includes(s)) &&
          ctx.priorities.get(n + 3)?.length === 1 &&
          ctx.priorities.get(n + 3)[0] === ctx.priorities.get(n + 2)[1],
      );
      assert(cycle, "missing ordered team priority cycle");
      await refresh(enemy);
      for (const a of seats) {
        const o = row(a);
        check(o, 61, 56);
        assert.deepEqual(
          o.visibleObjects
            .flatMap((c) => c.commander?.combatDamage ?? [])
            .map((h) => [h.seatId, +h.amount]),
          [[id(enemy), 2]],
        );
      }
      assert.deepEqual(failures, []);
      const pos = seq();
      await capture("hit");
      const matchId = new URL(p.url()).searchParams.get("match");
      await concede(enemy);
      await both((a) =>
        a
          .getByText(player(a).teamId === ownTeam ? "You won" : "You lost", {
            exact: true,
          })
          .waitFor({ timeout: 90000 }),
      );
      const fixture = {
        matchId,
        returningSeat: ctx.salt + seats.indexOf(enemy),
        owner: id(enemy),
        frames: [
          [beforeCombat, 60, 60, false, false],
          [pos, 56, 61, false, true],
        ],
      };
      if (process.env.SPELLWAKE_TEST_EVIDENCE)
        await writeFile(
          join(process.env.SPELLWAKE_TEST_EVIDENCE, "giant-replay.json"),
          JSON.stringify(fixture),
        );
      for (const seat of seats) {
        await giantReplay(seat, fixture);
        console.log(
          "PASS team archive both modes from seat",
          seats.indexOf(seat),
        );
      }
    }
    if (mode === "emperor") {
      await deal();
      await settled((a) => row(a).turn?.activeSeatIds.length);
      const pos = (a) => player(a).emperorPosition;
      const leader = seats.find((a) => id(a) === row(p).turn.activeSeatIds[0]);
      assert([1, 4].includes(pos(leader)));
      const offset = (i) => (pos(leader) + i + 6) % 6;
      const at = (i) => seats.find((a) => pos(a) === offset(i));
      const far = at(3),
        general = at(1),
        leaving = at(-1);
      const verifyRange = async (a, allowed, stage) => {
        const view = row(a);
        const expected = allowed.map(offset).sort();
        const resolve = (seat) =>
          view.players.find((u) => u.seatId === seat).emperorPosition;
        const targetIds = view.castOffers
          .find((c) => c.cost === "{R}")
          .targets.map((t) => resolve(t.seatId))
          .sort();
        const buttons = await a
          .locator('button[data-camera-seat][aria-label^="Target "]')
          .evaluateAll((nodes) =>
            nodes.map((x) => x.getAttribute("data-camera-seat")),
          );
        assert.deepEqual(targetIds, expected);
        assert.deepEqual(buttons.map(resolve).sort(), expected);
        console.log(stage, seq(a), targetIds);
        await capture(stage, a);
      };
      const give = async (a) => {
        await until("Pass", a);
        await label("Settings", a);
        await click("Developer", a);
        if (!(await ctx.hands(a)).includes("Lightning Bolt")) {
          await a.getByPlaceholder("Search cards").fill("Lightning Bolt");
          await label("Give Lightning Bolt", a);
          await eventually("Bolt", async () =>
            (await ctx.hands(a)).includes("Lightning Bolt"),
          );
        }
        await a.getByLabel("Red mana", { exact: true }).fill("1");
        await label("Add mana", a);
        await eventually("Red mana", () =>
          player(a).manaPool.some((m) => m.color === "red" && +m.amount > 0),
        );
        await label("Close Settings", a);
        await wait(900);
      };
      const open = async (a) => {
        await hand("Lightning Bolt", a);
        await until("Cancel", a);
      };
      const hold = async (a) => {
        await a.keyboard.press("Shift+Control");
        await a
          .getByText("Full Control (Ctrl + Shift)", { exact: true })
          .waitFor();
      };
      if (p !== leader && (await has("Main 1 (stop set)", p)))
        await label("Main 1 (stop set)", p);
      if (await has("Set stop on Main 1", leader))
        await label("Set stop on Main 1", leader);
      await eventually(
        "main phase",
        () =>
          row(leader).turn?.step === "precombat-main" &&
          row(leader).turn.prioritySeatIds.includes(id(leader)),
        240000,
      );
      await give(leader);
      await open(leader);
      await verifyRange(leader, [-2, -1, 0, 1, 2], "range");
      await label("Cancel", leader);
      await hold(general);
      await hold(leader);
      await label("Pass", leader);
      await give(general);
      await open(general);
      await verifyRange(general, [0, 1, 2], "general");
      await general
        .locator(
          'button[data-camera-seat="' + id(at(2)) + '"][aria-label^="Target "]',
        )
        .click();
      await until("Resolve", general);
      const initialBolt = seq(general);
      await capture("stack", general);
      await general.keyboard.press("Shift+Control");
      await until("Resolve", leader);
      await label("Resolve", leader);
      await eventually(
        "Bolt resolved",
        () => +player(leader, at(2)).life === 37,
        180000,
      );
      await until("Pass", leader);
      if (
        !player(leader).manaPool.some((m) => m.color === "red" && +m.amount > 0)
      )
        await give(leader);
      await concede(leaving);

      await refresh(leader);
      await open(leader);
      await verifyRange(leader, [-2, 0, 1, 2], "frozen");
      await label("Cancel", leader);
      await leader.keyboard.press("F6");
      await eventually(
        "discard at cleanup",
        () => has("Confirm", leader),
        480000,
      );
      await refresh(leader);
      const count = (await ctx.hands(leader)).length - 7;
      assert(count > 0);
      const lands = leader.getByRole("button", { name: "Swamp", exact: true });
      for (let i = 0; i < count; i++) {
        assert(await bt("Confirm", leader).isDisabled());
        await lands.nth(i).click();
        await wait(400);
      }
      await capture("discard", leader);
      await label("Confirm", leader);
      await eventually(
        "next turn",
        () => seats.some((a) => row(a).turn?.number === "2"),
        120000,
      );
      await wait(1200);
      await hold(leader);
      await give(leader);
      await open(leader);
      await verifyRange(leader, [-3, -2, 0, 1, 2], "next");
      await leader
        .locator(
          'button[data-camera-seat="' + id(far) + '"][aria-label^="Target "]',
        )
        .click();
      await until("Resolve", leader);
      const extendedBolt = seq(leader);
      await capture("extended", leader);
      await leader.keyboard.press("Shift+Control");
      await eventually(
        "opposing Emperor takes three",
        () => seats.some((a) => +player(a, far).life === 37),
        240000,
      );

      await settled(
        (a) =>
          +player(a, far).life === 37 &&
          +player(a, at(2)).life === 37 &&
          player(a, leaving).eliminated,
      );
      await until("Pass", general);
      const resolvedBolt = seq(leader);
      await capture("hit", leader);
      const win = player(leader).teamId;
      await concede(far);
      await both(async (a) => {
        await a
          .getByText(player(a).teamId === win ? "You won" : "You lost", {
            exact: true,
          })
          .waitFor({ timeout: 90000 });
        for (const u of seats.filter(
          (x) => player(x).teamId !== win || x === leaving,
        )) {
          await a
            .locator(
              'button[data-camera-seat="' + id(u) + '"][data-out="true"]',
            )
            .waitFor({ state: "attached" });
        }
      });
      await capture("win", leaving);
      await capture("loss", far);
      const match = new URL(leader.url()).searchParams.get("match");
      assert(match);
      await archive(
        leader,
        match,
        [
          [initialBolt, at(2)],
          [extendedBolt, far],
        ]
          .map(([step, recipient]) => [
            step,
            async (snapshot, page) => {
              assert.equal(snapshot.stack.length, 1);
              assert.deepEqual(
                snapshot.stack[0].targets.map((t) => t.seatId),
                [id(recipient)],
              );
              const departed = snapshot.players.find(
                (u) => u.seatId === id(leaving),
              );
              assert.equal(departed.eliminated, step === extendedBolt);
              await eventually(
                "historical targeting arrow",
                async () =>
                  (await page.locator("[data-stack-target-arrow]").count()) ===
                    1 &&
                  (await page
                    .locator(
                      `[data-stack-target-arrow$=":seat:${id(recipient)}"]`,
                    )
                    .count()) === 1,
              );
              await capture("archive-" + step, page);
            },
          ])
          .concat([
            [
              resolvedBolt,
              async (snapshot, page) => {
                assert.equal(snapshot.stack.length, 0);
                for (const seat of [far, at(2)])
                  assert.equal(
                    Number(
                      snapshot.players.find((u) => u.seatId === id(seat)).life,
                    ),
                    37,
                  );
                assert(
                  snapshot.players.find((u) => u.seatId === id(leaving))
                    .eliminated,
                );
                await eventually(
                  "historical arrows gone",
                  async () =>
                    (await page
                      .locator("[data-stack-target-arrow]")
                      .count()) === 0,
                );
                await capture("archive-resolved", page);
              },
            ],
          ]),
      );
      console.log(
        "PASS Emperor range, departure, cleanup, outcome and archive",
      );
    }
  },
);
