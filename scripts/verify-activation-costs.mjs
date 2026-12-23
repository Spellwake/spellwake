// node scripts/verify-activation-costs.mjs against local:dev with developer controls.
// Add --optional for successive targeted, untargeted and fizzled sacrifices.
// Creates two local accounts and a private duel. Set SPELLWAKE_TEST_EVIDENCE for captures.
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";
import { localTable } from "./multiplayer-browser.mjs";

await localTable({ count: 2, prefix: "activation" }, async (ctx) => {
  const {
    p,
    q,
    seats,
    row,
    both,
    label,
    click,
    has,
    bt,
    until,
    eventually,
    capture,
    lobby,
    withButton,
    deal,
    develop,
    hand,
    concede,
  } = ctx;
  const optional = process.argv.includes("--optional");
  const source = optional ? "Yawgmoth, Thran Physician" : "Tooth and Claw";
  const creatures = ["Memnite", "Ornithopter", "Shield Sphere"];
  const inZone = (seat, zone) =>
    row(seat).visibleObjects.filter((o) =>
      row(seat).zones.some((z) => z.handle === o.zone && z.zoneType === zone),
    );
  const card = (name, seat = p, zone = "battlefield") =>
    inZone(seat, zone).find((o) => o.identity?.characteristics?.name === name);
  const select = async (name) => {
    const obj = card(name);
    assert(obj, "Missing permanent " + name);
    await p
      .locator(
        '[data-anchor="card:' + obj.handle + '"] button[data-board-card]',
      )
      .first()
      .click();
    await wait(450);
  };
  const payments = [];
  p.on("request", (request) => {
    if (!request.url().includes("/v1/games/") || request.method() !== "POST")
      return;
    const observe = (value) => {
      if (!value || typeof value !== "object") return;
      if (value.kind === "activate-with-cost-objects") payments.push(value);
      else Object.values(value).forEach(observe);
    };
    observe(request.postDataJSON());
  });
  let phase = "lobby";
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
    console.log("Private duel", p.url());
    await eventually(
      "host priority in the first main phase",
      () =>
        row(p)?.turn?.phase === "precombat-main" &&
        row(p).turn.prioritySeatIds.includes(row(p).viewerSeatId),
    );

    if (await has("Set stop on Main 1")) await label("Set stop on Main 1");
    phase = "setup";
    await develop([...creatures, source], optional ? { Black: 4 } : { Red: 4 });
    for (const name of [...creatures, source]) {
      await hand(name);
      await until("Resolve");
      await label("Resolve");
      await eventually("permanent " + name, () => !!card(name));
      await until("Pass");
      console.log("Resolved", name);
    }
    phase = "quote";
    const ability = card(source).abilities.find(
      (a) => a.objectCostSteps?.length,
    );
    assert(ability?.canActivate, "Missing ordinary activation quote");
    assert.equal(ability.objectCostSteps.length, 1);
    const [step] = ability.objectCostSteps;
    assert.equal(step.kind, "sacrifice");
    assert.equal(step.count, optional ? 1 : 2);
    const pool = () =>
      row(p)
        .players.find((s) => s.seatId === row(p).viewerSeatId)
        .manaPool.reduce((sum, lot) => sum + Number(lot.amount), 0);
    assert.equal(pool(), 0, "four mana paid for permanent");
    const handles = creatures.map((name) => card(name).handle);
    assert.deepEqual(new Set(step.candidates), new Set(handles));
    await eventually("opponent sees source", () => !!card(source, q));
    assert(card(source, q).abilities.every((a) => !a.objectCostSteps));
    if (optional) {
      const life = (seat) =>
        Number(
          row(seat).players.find((s) => s.seatId === row(p).viewerSeatId).life,
        );
      const handSize = (seat) => {
        const zone = row(seat).zones.find(
          (z) => z.zoneType === "hand" && z.ownerSeatId === row(p).viewerSeatId,
        );
        return (zone.objects?.length ?? 0) + Number(zone.hiddenCount ?? 0);
      };
      const start = life(p);
      for (const [i, choice] of [1, null, 2].entries()) {
        phase = "optional-" + i;
        const ability = card(source).abilities.find(
          (a) => a.objectCostSteps?.length,
        );
        const [slot] = ability.activation.slots;
        const cost = card(creatures[i]).handle;
        const target =
          choice === null
            ? null
            : { kind: "object", handle: card(creatures[choice]).handle };
        assert.equal(slot.minimum, 0);
        assert.deepEqual(
          new Set(slot.targets.map((t) => t.handle)),
          new Set(creatures.slice(i).map((name) => card(name).handle)),
        );
        const before = handSize(p);
        await select(source);
        const actions = p.getByRole("group", { name: "Actions for " + source });
        await bt("Continue").or(actions).first().waitFor({ timeout: 12000 });
        assert(!(await actions.isVisible()), "Unpayable second ability opened the picker");
        assert(await bt("Continue").isDisabled());
        await select(creatures[i]);
        await label("Continue");
        await until("Confirm");
        assert(await bt("Confirm").isEnabled(), "zero targets should be legal");
        if (i === 0) {
          await select(creatures[i]);
          await label("Undo");
          await label("Back");
          await label("Continue");
        }
        if (choice !== null) await select(creatures[choice]);
        assert.equal(payments.length, i);
        await capture(phase + "-choice");
        await label("Confirm");
        await until("Resolve");
        assert.equal(payments.length, i + 1);
        assert.equal(payments[i].ability, ability.handle);
        assert.deepEqual(payments[i].objects, [cost]);
        assert.deepEqual(payments[i].target, target);
        assert.equal(payments[i].payment, null);
        assert.equal(row(p).stack.length, 1);
        const stack = row(p).stack[0];
        assert.equal(
          stack.targets.length + Number(stack.unavailableTargets),
          target ? 1 : 0,
        );
        if (i === 0)
          assert.equal(stack.targets[0].handle, card(creatures[choice]).handle);
        assert.equal(life(p), start - i - 1);
        assert.equal(handSize(p), before);
        assert(card(creatures[i], p, "graveyard"));
        await capture(phase + "-stack");
        await label("Resolve");
        await eventually(
          "both seats see sacrifice, life and draw outcome",
          () =>
            seats.every(
              (seat) =>
                !row(seat).stack.length &&
                card(creatures[i], seat, "graveyard") &&
                life(seat) === start - i - 1 &&
                handSize(seat) === before + Number(choice !== i) &&
                (i !== 0 ||
                  card(creatures[1], seat)?.publicProperties?.toughness ===
                    "1"),
            ),
        );
        await until("Pass");
        await capture(phase + "-resolved");
        console.log(
          "PASS optional sacrifice",
          creatures[i],
          "target",
          creatures[choice] ?? "none",
          "life",
          life(p),
          "cards drawn",
          handSize(p) - before,
        );
      }
      await concede(q);
      return;
    }
    phase = "selection";
    await select(source);
    await until("Confirm");
    assert(await bt("Confirm").isDisabled());
    await select(creatures[2]);
    await until("Undo");
    assert(await bt("Confirm").isDisabled());
    await capture("one");
    await select(creatures[1]);
    assert(await bt("Confirm").isEnabled());
    await label("Undo");
    await eventually("partial payment after undo", () =>
      bt("Confirm").isDisabled(),
    );
    assert.equal(payments.length, 0);
    await select(creatures[0]);
    assert(await bt("Confirm").isEnabled());
    await capture("two");
    phase = "payment";
    await label("Confirm");
    await eventually("simultaneous graveyard order", () =>
      row(p).decisions.some((d) => d.kind === "linked-return-order"),
    );
    const order = row(p).decisions.find(
      (d) => d.kind === "linked-return-order",
    );
    assert.equal(order.domain.kind, "ordering");
    assert.equal(order.domain.objects.length, 2);
    const orderedNames = order.domain.objects.map(
      (handle) =>
        row(p).visibleObjects.find((o) => o.handle === handle)?.identity
          ?.characteristics?.name,
    );
    assert.deepEqual(
      new Set(orderedNames),
      new Set([creatures[2], creatures[0]]),
    );
    console.log("Ordering selected cards", orderedNames);
    await until("Confirm");
    await capture("graveyard-order");
    await label("Confirm");
    await until("Resolve");
    assert.equal(payments.length, 1);
    assert.equal(payments[0].ability, ability.handle);
    assert.deepEqual(payments[0].objects, [handles[2], handles[0]]);
    const paid = (seat) =>
      card(creatures[0], seat, "graveyard") &&
      card(creatures[2], seat, "graveyard") &&
      card(creatures[1], seat) &&
      card(source, seat);
    assert(paid(p));
    assert.equal(pool(), 0);
    assert.equal(payments[0].payment, null);
    console.log("Paid two creatures, zero mana", creatures[2], creatures[0]);
    assert.equal(row(p).stack.length, 1);
    assert.equal(inZone(p, "battlefield").length, 2);
    await capture("stack");
    phase = "resolution";
    if (row(p).stack.length && (await has("Resolve"))) await label("Resolve");
    await eventually(
      "both seats see the two sacrifices and the 3/1 token",
      () =>
        seats.every(
          (seat) =>
            paid(seat) &&
            !row(seat).stack.length &&
            inZone(seat, "battlefield").length === 3 &&
            inZone(seat, "battlefield").some(
              (o) =>
                o.publicProperties?.power === "3" &&
                o.publicProperties.toughness === "1" &&
                o.controllerSeatId === row(p).viewerSeatId,
            ),
        ),
    );
    await capture("resolved");
    console.log(
      "PASS two distinct sacrifices, changed payment after undo, stack, both seats see 3/1",
    );
    await concede(q);
  } catch (error) {
    console.error(
      "Stopped at",
      phase,
      (await p.locator("body").innerText()).slice(-600),
    );
    await capture(phase + "-failure").catch(() => {});
    throw error;
  }
});
