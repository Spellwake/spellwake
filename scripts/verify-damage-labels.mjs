// node scripts/verify-damage-labels.mjs [lifelink|infect] against local:dev with developer controls.
// Two local accounts, one private duel. Set SPELLWAKE_TEST_EVIDENCE for captures.
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";
import { localTable } from "./multiplayer-browser.mjs";

const keyword = process.argv[2] ?? "lifelink";
assert(["lifelink", "infect"].includes(keyword));
const infect = keyword === "infect";
const tag = "(" + keyword + ")";
await localTable(
  { count: 2, prefix: "damage-labels-" + keyword },
  async (ctx) => {
    const {
      p,
      q,
      seats,
      row,
      both,
      label,
      click,
      has,
      until,
      eventually,
      capture,
      lobby,
      withButton,
      deal,
      develop,
      hand,
      concede,
      respond,
    } = ctx;
    const board = (name) =>
      row(p).visibleObjects.filter(
        (o) =>
          o.identity?.characteristics?.name === name &&
          row(p).zones.find((z) => z.handle === o.zone)?.zoneType ===
            "battlefield",
      );
    const life = (view, player) =>
      Number(
        row(view).players.find((s) => s.seatId === row(player).viewerSeatId)
          .life,
      );
    const permanent = async (name, target) => {
      const before = board(name).length;
      await hand(name);
      if (target) {
        await p
          .locator(
            '[data-anchor="card:' +
              board(target)[0].handle +
              '"] button[data-board-card]',
          )
          .first()
          .click();
        await wait(800);
        if (await has("Cast")) await label("Cast");
      }
      await until("Resolve");
      await label("Resolve");
      await eventually(
        name + " resolved",
        () => board(name).length === before + 1,
      );
      await until("Pass");
      console.log("Resolved", name);
    };
    let started = false;
    try {
      await label("Play Untitled");
      await click("Open");
      await click("Private");
      await click("Free-for-All");
      await click("1v1 Duel");
      await p.getByText("2 seats", { exact: true }).first().waitFor();
      await p
        .getByRole("button", { name: "Create table", exact: true })
        .last()
        .click();
      await until("Invite");
      await lobby();
      for (const seat of seats) {
        await label("Ready", seat);
        await wait(500);
      }
      await both((a) => until("Roll", a));
      await both((a) => label("Roll", a));
      const winner = await withButton("Play first");
      await label(winner === p ? "Play first" : "Draw first", winner);
      await deal();
      started = true;
      console.log("Private duel", p.url());
      await eventually(
        "first main",
        () =>
          row(p)?.turn?.phase === "precombat-main" &&
          row(p).turn.prioritySeatIds.includes(row(p).viewerSeatId),
      );
      const goblin = "Raging Goblin";
      const cards = [
        goblin,
        goblin,
        "Torbran, Thane of Red Fell",
        "Fiery Emancipation",
      ];
      await develop(cards, { Red: 12 });
      for (const card of cards) await permanent(card);
      const aura = infect ? "Phyresis" : "Lifelink";
      await develop([aura], infect ? { Black: 2 } : { White: 1 });
      await permanent(aura, goblin);
      const before = seats.map((a) => life(p, a));
      assert.equal(board(goblin).length, 2);
      await label("Set stop on Main 2");
      await label("Pass");
      await eventually("declare attackers", () => has("All Attack"));
      await label("All Attack");
      await wait(800);
      const target = "Target " + ctx.username(1) + ", " + before[1] + " life";
      if (await has(target)) await label(target);
      await until("2 Attackers");
      await capture("attack");
      await label("2 Attackers");
      const options = () => row(q)?.decisions[0]?.domain.options;
      await eventually("damage order", async () => {
        if (await has("No Blocks", q)) await label("No Blocks", q);
        return options()?.length === 4;
      });
      const initial = options();
      console.log(
        "Damage labels",
        initial.map((o) => o.label),
      );
      assert.equal(new Set(initial.map((o) => o.handle)).size, 4);
      assert.equal(new Set(initial.map((o) => o.label)).size, 4);
      for (const match of ["Multiply damage by 3", "Add 2 damage"]) {
        const choices = initial.filter((o) => o.label.includes(match));
        assert.equal(choices.length, 2);
        assert(
          choices.every(
            (o) => o.label.includes(goblin) && o.label.includes("(1)"),
          ),
        );
        assert.equal(choices.filter((o) => o.label.includes(tag)).length, 1);
        for (const choice of choices) await until(choice.label, q);
      }
      await capture("order", q);
      // Triple first on the enchanted Goblin (1*3+2 = 5), add first on its
      // twin ((1+2)*3 = 9). Swapping sources gives the wrong life or poison.
      for (let i = 0; i < 4 && options()?.length; ++i) {
        const current = options();
        const picked =
          i === 0
            ? current.find(
                (o) => o.label.includes(tag) && o.label.includes("Multiply"),
              )
            : i === 1
              ? current.find(
                  (o) =>
                    !o.label.includes(tag) && o.label.includes("Add 2 damage"),
                )
              : current[0];
        assert(picked);
        console.log("Choose", picked.label);
        await respond(picked.label, q);
        await eventually(
          "modifier applied",
          () => !options() || options().length < current.length,
        );
      }
      const poison = (view) =>
        Number(
          row(view).players.find((s) => s.seatId === row(q).viewerSeatId)
            .poison,
        );
      await eventually("both players see combat result", () =>
        seats.every(
          (a) =>
            life(a, p) === before[0] + (infect ? 0 : 5) &&
            life(a, q) === before[1] - (infect ? 9 : 14) &&
            poison(a) === (infect ? 5 : 0),
        ),
      );
      await capture("result");
      console.log(
        "PASS both views",
        before,
        "=>",
        seats.map((a) => life(q, a)),
        "poison",
        poison(q),
      );
    } catch (error) {
      for (const a of seats) {
        console.error(
          (await a.locator("body").innerText()).slice(-600),
          row(a)?.turn,
        );
        await capture("failure-" + seats.indexOf(a), a).catch(() => {});
      }
      throw error;
    } finally {
      if (started) await concede(q);
    }
  },
);
