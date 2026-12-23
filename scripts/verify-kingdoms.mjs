// node scripts/verify-kingdoms.mjs against local:dev and the local test mailbox.
// SPELLWAKE_TEST_EVIDENCE optionally records seat labels, checkpoints and screenshots.
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { checkArchive } from "./multiplayer-archive.mjs";
import { localTable } from "./multiplayer-browser.mjs";

const evidence = process.env.SPELLWAKE_TEST_EVIDENCE;
if (evidence) await mkdir(evidence, { recursive: true });
const save = async (name, data) => {
  if (evidence)
    await writeFile(
      join(evidence, "kingrerun-" + name + ".json"),
      JSON.stringify(data, null, 2),
    );
};
// Pass the saved kingrerun-final.json to replay just the disclosure checks
// with a fresh local login on the same isolated project.
const allSeats = process.argv.includes("--all-seats");
const longHistory = process.argv[2] === "--long";
const resume =
  process.argv[2] && !longHistory
    ? JSON.parse(await readFile(process.argv[2], "utf8"))
    : null;
if (resume) {
  assert.match(resume.matchId, /^[0-9a-f-]{36}$/);
  assert.match(resume.returningSeat, /^\d{8}[0-5]$/);
  assert.equal(resume.own.length, 6);
}
function roleCheck(initial, own) {
  const outId = own[initial.indexOf("bandit")];
  const survivor = initial.lastIndexOf("bandit");
  const check = (o, stage) => {
    assert.deepEqual(o.players.map((u) => u.seatId).sort(), [...own].sort());
    for (const u of o.players) {
      const role = initial[own.indexOf(u.seatId)];
      const changed = stage >= 1 && (role === "king" || role === "usurper");
      const revealed =
        stage === 3 ||
        role === "king" ||
        changed ||
        (stage >= 2 && u.seatId === outId);
      const current = changed ? (role === "king" ? "usurper" : "king") : role;
      assert.equal(
        u.kingdomsRole ?? null,
        revealed || u.seatId === o.viewerSeatId ? current : null,
      );
      assert.equal(!!u.kingdomsRevealed, revealed);
      if (stage === 1 && role === "king") {
        assert.equal(+u.life, 1);
        assert(!u.eliminated);
      }
      assert.equal(
        u.eliminated,
        stage === 3
          ? u.seatId !== own[survivor]
          : stage === 2 && u.seatId === outId,
      );
    }
  };

  return check;
}
await localTable(
  {
    count: resume ? 1 : 6,
    returningSeat: resume?.returningSeat,
    prefix: "kingrerun",
  },
  async (ctx) => {
    const {
      p,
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
      lobby,
      web,
    } = ctx;
    const capture = async (name, a = p) => {
      console.log(
        new Date().toISOString(),
        name,
        seats.indexOf(a),
        row(a)?.throughEventSequence,
      );
      if (!evidence) return;
      await a
        .getByText("Preparing table", { exact: true })
        .waitFor({ state: "hidden", timeout: 60000 });
      await wait(600);
      await a.screenshot({
        path: join(evidence, "kingrerun-" + name + ".jpg"),
        quality: 90,
        timeout: 60000,
      });
    };
    async function inspectRole(page, title, name) {
      const word = title === "Usurper" ? "Swap" : "Win";
      const button = page.locator(
        `button[aria-label^="${title}, Kingdoms role. ${word} — "]`,
      );
      await button.waitFor();
      if (name === "former-king")
        assert.match(await button.getAttribute("aria-label"), /former King/);
      await button.click();
      const dialog = page.getByRole("dialog", { name: title, exact: true });
      await dialog.waitFor();
      const face = dialog.locator('[data-zoom-card] img[src^="blob:"]').first();
      await face.waitFor();
      await face.evaluate((image) => image.decode());
      assert.ok(await face.evaluate((image) => image.naturalWidth > 0));
      await capture(name, page);
      if (name === "role-usurper") await capture("inspect", page);
      await page.keyboard.press("Escape");
      await dialog.waitFor({ state: "hidden" });
    }
    const labels = (a) =>
      a.locator("[data-camera-seat]").evaluateAll((elements) =>
        elements.map((el) => ({
          seat: el.dataset.cameraSeat,
          label: el.ariaLabel,
          out: el.dataset.out === "true",
        })),
      );
    // A role known privately to a player must not appear in the public seat strip.
    // Compare against a snapshot that already passed the independent role oracle.
    const checkSeatStrip = async (page, snapshot) => {
      await eventually(
        "public roles in the seat strip",
        async () => {
          const ui = await labels(page);
          return (
            ui.length === 6 &&
            snapshot.players.every((player) => {
              const seat = ui.find((entry) => entry.seat === player.seatId);
              const role = seat?.label?.match(
                /, (king|knight|bandit|assassin|usurper), /,
              )?.[1];
              return (
                !!seat &&
                seat.out === player.eliminated &&
                role ===
                  (player.kingdomsRevealed ? player.kingdomsRole : undefined)
              );
            })
          );
        },
        60000,
      );
    };
    const report = async () =>
      Promise.all(
        seats.map(async (a) => ({
          seq: row(a)?.throughEventSequence,
          labels: await labels(a),
          screen: (await a.locator("body").innerText()).slice(0, 600),
        })),
      );
    try {
      async function checkReplay(
        challenger,
        { matchId, initial, own, opening, swap, departure, end },
        index = initial.indexOf("usurper"),
      ) {
        const check = roleCheck(initial, own);
        const archive = (page, match, checks) =>
          checkArchive(
            {
              ...ctx,
              capture: (name, seat) =>
                ctx.capture("seat-" + index + "-" + name, seat),
            },
            page,
            match,
            checks,
            {
              perspective: own[index],
              bothModes: true,
              renderHands: true,
            },
          );
        const archived = [];
        await archive(
          challenger,
          matchId,
          [opening, swap, departure, end].map((pos, i) => [
            pos,
            async (o, page, full) => {
              const mode = full
                ? "completed-full-information"
                : "historical-seat";
              check(o, i);
              await checkSeatStrip(page, o);
              const zones = o.zones.filter((z) => z.zoneType === "hand");
              assert.equal(zones.length, 6);
              for (const zone of zones) {
                const visible = full || zone.ownerSeatId === o.viewerSeatId;
                assert.equal(!!zone.objects, visible);
                if (!visible)
                  assert(!o.visibleObjects.some((c) => c.zone === zone.handle));
              }
              archived.push({
                pos,
                i,
                mode,
                seat: own.indexOf(o.viewerSeatId),
                roles: o.players.map((u) => [
                  own.indexOf(u.seatId),
                  u.kingdomsRole,
                  u.kingdomsRevealed,
                  u.eliminated,
                ]),
              });
              if (i < 2 && initial[index] === "usurper") {
                const title = i ? "King" : "Usurper";
                await inspectRole(
                  page,
                  title,
                  (full ? "full-" : "") + "past" + i,
                );
              }
            },
          ]),
        );

        assert.equal(archived.length, 8);
        await save(
          index === initial.indexOf("usurper") ? "archive" : "archive-" + index,
          archived,
        );
        console.log(
          "PASS archive seat",
          index,
          initial[index],
          "four positions in both modes",
        );
      }
      if (resume) {
        await checkReplay(p, resume, Number(resume.returningSeat.at(-1)));
        console.log("PASS Kingdoms replay after sign-in", resume.matchId);
        return;
      }
      const id = (a) => row(a).viewerSeatId;
      const player = (a, who = a) =>
        row(a).players.find((u) => u.seatId === id(who));
      const seq = (a = p) => Number(row(a).throughEventSequence);
      const concede = async (a, extend = false) => {
        const stable = () =>
          eventually(
            "priority has settled",
            async () => {
              const positions = seats.map(seq);
              await wait(2200);
              return seats.every((page, i) => seq(page) === positions[i]);
            },
            120000,
          );
        await stable();
        // Exercise a fresh long archive, with the same board and winner.
        // Use the seat holding priority and restore its exact original life.
        if (extend && seq(a) < 49) {
          const holder = seats.find(
            (page) =>
              row(page).turn?.prioritySeatIds.includes(id(page)) &&
              !player(page).eliminated,
          );
          assert(holder, "Expected a participant with priority");
          const total = Number(player(holder).life);
          await label("Settings", holder);
          await click("Developer", holder);
          const changeLife = async (next) => {
            await holder
              .getByLabel("Life total", { exact: true })
              .fill(String(next));
            await label("Set life", holder);
            await eventually(
              "life adjustment recorded",
              () => Number(player(holder).life) === next,
            );
          };
          for (let pair = 0; pair < 25 && seq(holder) < 49; pair++) {
            await changeLife(total + 1);
            await changeLife(total);
          }
          await label("Close Settings", holder);
          await settled(
            (page) =>
              seq(page) >= 49 && Number(player(page, holder).life) === total,
          );
          await stable();
        }
        await label("Settings", a);
        await label("Concede", a);
        const confirm = a
          .getByRole("dialog")
          .filter({ hasText: "Return to table" })
          .getByRole("button", { name: "Concede", exact: true });
        for (let i = 0; i < 3; i++) {
          const [reply] = await Promise.all([
            a.waitForResponse(
              (r) =>
                r.request().method() === "POST" &&
                r.url().endsWith("/commands") &&
                r.request().postDataJSON()?.action?.kind === "concede",
              { timeout: 90000 },
            ),
            confirm.click(),
          ]);
          const response = await reply.json();
          if (response.status === "success") {
            console.log(
              "conceded",
              seats.indexOf(a),
              response.data.basis.revision,
            );
            await until("Leave table", a);
            return;
          }
          if (response.data?.basis !== "stale" || i === 2)
            throw Error("Concession failed: " + JSON.stringify(response.data));
          console.log("stale concession after automatic pass", i + 1);
          await stable();
        }
      };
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

      await click("Free-for-All");
      await click("Kingdoms");
      await click("5 seats");
      await click("6 seats");
      await wait(600);
      await p
        .getByRole("button", { name: "Create table", exact: true })
        .last()
        .click();
      await until("Invite");
      await lobby();
      await capture("lobby");
      for (const a of seats) {
        await label("Ready", a);
        await wait(450);
      }
      await both((a) => until("Roll", a));
      await both((a) => label("Roll", a));

      await act(username(0));
      await deal({ reloadFirst: true });
      await settled((a) => row(a).players.length === 6);
      const initial = seats.map((a) => player(a).kingdomsRole);
      assert.deepEqual([...initial].sort(), [
        "assassin",
        "bandit",
        "bandit",
        "king",
        "knight",
        "usurper",
      ]);
      const king = seats[initial.indexOf("king")],
        challenger = seats[initial.indexOf("usurper")],
        out = seats[initial.indexOf("bandit")];
      const own = seats.map(id);
      const survivor = initial.lastIndexOf("bandit");
      console.log("roles", initial, p.url());
      const check = roleCheck(initial, own);
      const opening = seq();
      for (const a of seats) {
        check(row(a), 0);
        assert.equal(+player(a).life, a === king ? 50 : 40);
      }
      // Arm both stops before opening the role dialog. While it is closing it
      // consumes keyboard shortcuts, including the persistent Full Control chord.
      await Promise.all(
        [king, challenger].map(async (a) => {
          await until("Settings", a);
          await a.keyboard.press("Shift+Control");
          await a
            .getByText(/^Full Control/)
            .first()
            .waitFor();
        }),
      );
      await both((a) => checkSeatStrip(a, row(a)));
      await capture("secret", challenger);
      assert.deepEqual([...new Set(initial)].sort(), [
        "assassin",
        "bandit",
        "king",
        "knight",
        "usurper",
      ]);
      await Promise.all(
        [...new Set(initial)].map(async (role) => {
          const seat = seats[initial.indexOf(role)];
          const title = role[0].toUpperCase() + role.slice(1);
          await inspectRole(seat, title, "role-" + role);
        }),
      );

      let lowered = false;
      for (let window = 0; window < 16; window++) {
        const actor = await ctx.withButton("Pass");
        console.log("priority", seats.indexOf(actor), seq(actor));
        if (actor === king && !lowered) {
          await label("Settings", king);
          await click("Developer", king);
          await king.getByLabel("Life total", { exact: true }).fill("3");
          await label("Set life", king);
          await eventually(
            "King at three",
            () => Number(player(king).life) === 3,
          );
          await label("Close Settings", king);
          lowered = true;
        }
        if (actor === challenger && lowered) break;
        // An automatic pass may briefly render before the next seat gets priority.
        if (actor !== king && actor !== challenger) {
          await wait(900);
          if (
            !(await has("Pass", actor)) ||
            !(await bt("Pass", actor).isEnabled())
          )
            continue;
        }
        await label("Pass", actor);
        await wait(1200);
      }
      assert(lowered);
      await until("Pass", challenger);
      await label("Settings", challenger);
      await click("Developer", challenger);
      await challenger.getByPlaceholder("Search cards").fill("Lightning Bolt");
      await label("Give Lightning Bolt", challenger);
      await eventually("Lightning Bolt in hand", async () =>
        (await ctx.hands(challenger)).includes("Lightning Bolt"),
      );
      await challenger.getByLabel("Red mana", { exact: true }).fill("1");
      await label("Add mana", challenger);
      await eventually("red", () =>
        player(challenger).manaPool.some(
          (m) => m.color === "red" && Number(m.amount) === 1,
        ),
      );
      await label("Close Settings", challenger);
      await ctx.hand("Lightning Bolt", challenger);
      await challenger
        .getByRole("button", { name: /^Target .+, king, 3 life/ })
        .click();
      await capture("target", challenger);
      await Promise.all(
        [king, challenger].map((a) => a.keyboard.press("Shift+Control")),
      );
      await eventually(
        "crown transfer",
        async () => {
          for (const a of seats) {
            if (
              (await has("Resolve", a)) &&
              (await bt("Resolve", a).isEnabled())
            ) {
              await label("Resolve", a);
              await wait(1000);
              break;
            }
          }
          return seats.every((a) => player(a, king).kingdomsRole === "usurper");
        },
        180000,
      );
      for (const a of seats) check(row(a), 1);
      const swap = seq();
      await both((a) => checkSeatStrip(a, row(a)));
      await capture("swap", king);
      await inspectRole(king, "Usurper", "former-king");
      await inspectRole(challenger, "King", "new-king");
      const observer = seats[initial.indexOf("assassin")];
      await refresh(observer);
      check(row(observer), 1);
      await checkSeatStrip(observer, row(observer));
      await capture("rejoin", observer);
      await concede(out);
      await until(username(seats.indexOf(out)) + ", bandit, eliminated", king);
      await settled((a) => player(a, out).eliminated);
      const departure = seq(out);
      for (const a of seats) check(row(a), 2);
      await both((a) => checkSeatStrip(a, row(a)));
      await capture("reveal", king);
      const matchId = new URL(p.url()).searchParams.get("match");
      await concede(challenger, longHistory);

      await both(async (a, i) =>
        a
          .getByText(initial[i] === "bandit" ? "You won" : "You lost", {
            exact: true,
          })
          .waitFor({ timeout: 150000 }),
      );
      await settled((a) => row(a).players.every((u) => u.kingdomsRevealed));
      const end = seq(challenger);
      if (longHistory) assert(end >= 50, "Need at least 51 distinct cuts");
      for (const a of seats) {
        check(row(a), 3);
        assert.equal(seq(a), end);
      }
      const expected = initial.map((r) =>
        r === "king" ? "usurper" : r === "usurper" ? "king" : r,
      );
      await both(async (a, i) => {
        await eventually(
          "visible terminal role labels for seat " + i,
          async () => {
            const ui = await labels(a);
            return (
              ui.length === 6 &&
              own.every((seat, j) => {
                const entry = ui.find((x) => x.seat === seat);
                return (
                  entry?.label.includes(", " + expected[j] + ", ") &&
                  entry.out === (j !== survivor)
                );
              })
            );
          },
          60000,
        );
        await capture("seat" + i, a);
      });
      await save("final", {
        matchId,
        own,
        returningSeat: ctx.salt + seats.indexOf(challenger),
        date: new Date(),
        initial,
        opening,
        swap,
        departure,
        end,
        views: await report(),
      });
      await capture("credit", out);
      await label("Inspect board", observer);
      await capture("terminal-board", observer);
      const history = { matchId, initial, own, opening, swap, departure, end };
      await checkReplay(challenger, history);
      if (allSeats) {
        for (const [i, page] of seats.entries()) {
          if (page !== challenger) await checkReplay(page, history, i);
        }
      }
      console.log(
        "PASS six terminal boards, shared Bandit win and archive",
        matchId,
      );
    } catch (error) {
      await save("failed", await report());
      throw error;
    }
  },
);
