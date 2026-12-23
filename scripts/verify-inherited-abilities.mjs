// node scripts/verify-inherited-abilities.mjs against local:dev with developer controls.
// Use --x or --modal to isolate one donor type. Set SPELLWAKE_TEST_EVIDENCE for captures.
// The normal run gives the same permanent all three abilities at once.
// Use --priced for a separate duel comparing mandatory target-dependent costs.
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";
import { localTable } from "./multiplayer-browser.mjs";

const x = !process.argv.includes("--modal");
const modal = !process.argv.includes("--x");
const priced = process.argv.includes("--priced");
assert(x || modal, "Use either --x or --modal, or omit both to run together");
const source = "Necrotic Ooze";
const flyer = "Ornithopter";
const spider = "Silklash Spider";
const warrior = "Kargan Intimidator";
const discard = "One with Nothing";
const donors = [...(x ? [spider] : []), ...(modal ? [warrior, warrior] : [])];

async function checkPrices(ctx, names, zone, spend) {
  const {
    p,
    q,
    seats,
    row,
    bt,
    has,
    until,
    label,
    hand,
    develop,
    eventually,
    capture,
  } = ctx;
  const spell = "This Town Ain't Big Enough";
  const own = "Shield Sphere";
  const others = ["Memnite", flyer];
  const yieldTurn = async (seat) => {
    await seat.mouse.click(400, 370);
    await seat.keyboard.press("Shift+F6");
  };
  const actor = row(q).viewerSeatId;
  const mana = (seat) =>
    row(seat)
      .players.find((s) => s.seatId === actor)
      .manaPool.reduce((sum, lot) => sum + Number(lot.amount), 0);
  const card = (seat, name) =>
    zone(seat, "battlefield").find(
      (o) => o.identity?.characteristics?.name === name,
    );
  const play = async (seat, name) => {
    await hand(name, seat);
    await until("Resolve", seat);
    await label("Resolve", seat);
    await eventually(name + " in both views", () =>
      seats.every((a) => !!card(a, name)),
    );
    await until("Pass", seat);
  };
  const pick = async (name) => {
    const handle = card(q, name).handle;
    await q
      .locator('[data-anchor="card:' + handle + '"] button[data-board-card]')
      .first()
      .click();
    await wait(400);
  };
  await develop(others, { Blue: 1 });
  for (const name of others) await play(p, name);
  if (await has("Set stop on Main 1", q)) await label("Set stop on Main 1", q);
  await yieldTurn(p);
  await until("Pass", q);
  if (row(q).turn.number === "1") await yieldTurn(q);
  await eventually(
    "second player first main",
    () =>
      row(q).turn.number === "2" &&
      row(q).turn.phase === "precombat-main" &&
      row(q).turn.prioritySeatIds.includes(actor),
    150000,
  );
  await eventually("opponent sees turn two", () => row(p).turn.number === "2");
  await yieldTurn(p);
  await develop([own, spell], { Blue: 5 }, q);
  await play(q, own);
  console.log("Public board", names(q, "battlefield"));
  const posted = [];
  q.on("request", (req) => {
    if (req.method() !== "POST" || !req.url().includes("/v1/games/")) return;
    const watch = (obj) => {
      if (!obj || typeof obj !== "object") return;
      if (obj.kind === "cast-with-resources") posted.push(obj);
      else Object.values(obj).forEach(watch);
    };
    watch(req.postDataJSON());
  });
  for (const [index, other] of others.entries()) {
    if (index) await develop([spell], { Blue: 5 }, q);
    const source = zone(q, "hand").find(
      (o) => o.identity?.characteristics?.name === spell,
    );
    const offer = row(q).castOffers.find((o) => o.source === source.handle);
    console.log("Mandatory quotes", JSON.stringify(offer));
    assert.equal(offer.costOptions.length, 2);
    assert.equal(mana(q), 5);
    const full = offer.costOptions.find((o) => o.cost === "{4}{U}");
    const cheap = offer.costOptions.find((o) => o.cost === "{1}{U}");
    spend(full.payment, "blue", 5);
    spend(cheap.payment, "blue", 2);
    const handles = (names) => names.map((name) => card(q, name).handle);
    assert.deepEqual(
      full.slots[0].targets.map((t) => t.handle).sort(),
      handles(others.slice(index)).sort(),
    );
    assert.equal(full.slots[0].minimum, 0);
    assert.deepEqual(
      cheap.slots[0].targets.map((t) => t.handle).sort(),
      handles([...others.slice(index), own]).sort(),
    );
    assert.deepEqual(cheap.slots[0].requireEachOf, [
      [{ kind: "object", handle: card(q, own).handle }],
    ]);
    assert.equal(cheap.slots[0].minimum, 1);
    const chosen = index ? [other, own] : [other];
    const targets = handles(chosen);
    const price = index ? cheap : full;
    await hand(spell, q);
    await until("Cast", q);
    assert.equal(await q.getByRole("group", { name: "Choose how to cast" }).count(), 0);
    await capture("priced-" + index + "-offers", q);
    assert(await bt("Cast", q).isEnabled());
    await pick(other);
    assert(await bt("Cast", q).isEnabled(), "the current choice remains payable at full cost");
    if (index) {
      await label("Undo", q);
      await pick(other);
      await capture("priced-before-discount", q);
      await pick(own);
    } else {
      await label("Cast", q);
    }
    await until("Resolve", q);
    await eventually("both views show the priced spell", () =>
      seats.every((a) => row(a).stack.length === 1),
    );
    assert.equal(posted.length, index + 1);
    assert.equal(posted[index].source, source.handle);
    assert.deepEqual(
      posted[index].permanentTargets.map((t) => t.handle),
      targets,
    );
    spend(posted[index].payment, "blue", index ? 2 : 5);
    for (const seat of seats) {
      const [stack] = row(seat).stack;
      assert.equal(stack.controllerSeatId, actor);
      assert.deepEqual(
        stack.targets.map((t) => t.handle),
        chosen.map((name) => card(seat, name).handle),
      );
      assert.equal(mana(seat), index ? 3 : 0);
    }
    await capture("priced-" + index + "-stack", q);
    await label("Resolve", q);
    await until("Pass", q);
    await eventually("returned to the correct hands", () =>
      seats.every(
        (seat) =>
          !row(seat).stack.length &&
          !card(seat, other) &&
          Boolean(card(seat, own)) === !index,
      ),
    );
    for (const seat of seats) {
      assert.deepEqual(
        names(seat, "battlefield"),
        index ? [] : [flyer, own].sort(),
      );
      assert.equal(mana(seat), index ? 3 : 0);
      assert.equal(
        names(seat, "graveyard").filter((name) => name === spell).length,
        index + 1,
      );
      assert.equal(
        names(seat, "hand").includes(own),
        seat === q && index === 1,
      );
      for (const returned of others.slice(0, index + 1))
        assert.equal(names(seat, "hand").includes(returned), seat === p);
    }
    await capture("priced-" + index + "-resolved", q);
    console.log(
      "PASS",
      price.cost,
      chosen,
      "both views, private returns, remaining mana",
      mana(q),
    );
  }
}

await localTable({ count: 2, prefix: "inherited" }, async (ctx) => {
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
  const owner = () => row(p).viewerSeatId;
  const zone = (seat, kind) =>
    row(seat).visibleObjects.filter((obj) =>
      row(seat).zones.some((z) => z.handle === obj.zone && z.zoneType === kind),
    );
  const names = (seat, kind) =>
    zone(seat, kind)
      .map((obj) => obj.identity?.characteristics?.name)
      .sort();
  const ooze = (seat = p) =>
    zone(seat, "battlefield").find(
      (obj) => obj.identity?.characteristics?.name === source,
    );
  const mana = (seat) =>
    row(seat)
      .players.find((s) => s.seatId === owner())
      .manaPool.reduce((sum, lot) => sum + Number(lot.amount), 0);
  const spend = (payment, color, amount) => {
    assert.deepEqual(
      payment?.spend.map((lot) => [lot.color, Number(lot.amount)]),
      [[color, amount]],
      "wrong mana quote or submission",
    );
  };
  const submitted = [];
  p.on("request", (request) => {
    if (!request.url().includes("/v1/games/") || request.method() !== "POST")
      return;
    const visit = (value) => {
      if (!value || typeof value !== "object") return;
      if (
        ["activate-untargeted-x", "activate-modal-ability"].includes(value.kind)
      )
        submitted.push(value);
      else Object.values(value).forEach(visit);
    };
    visit(request.postDataJSON());
  });
  const select = async () => {
    await p
      .locator(
        '[data-anchor="card:' + ooze().handle + '"] button[data-board-card]',
      )
      .first()
      .click();
  };
  const actions = p.getByRole("group", { name: "Actions for " + source });
  const confirm = () =>
    actions.getByRole("button", { name: "Confirm", exact: true }).click();
  const modalOffers = (seat) =>
    (row(seat).actionOffers ?? [])
      .map((offer) => offer.action)
      .filter(
        (a) =>
          a.kind === "activate-modal-ability" && a.source === ooze(seat).handle,
      );
  const boosts = (used) => {
    const offers = modalOffers(p);
    const byDonor = new Map();
    for (const offer of offers) {
      spend(offer.payment, "red", 1);
      assert.equal(offer.modes.length, 1);
      const [{ mode, target }] = offer.modes;
      assert.deepEqual(
        target,
        mode === 0 ? null : { kind: "object", handle: ooze().handle },
      );
      if (!byDonor.has(offer.ability)) byDonor.set(offer.ability, []);
      byDonor.get(offer.ability).push(mode);
    }
    // Opaque handles are scoped to a view. In each view the two grants must
    // have separate histories. The board contains no Warrior for mode 2.
    const history = [...byDonor.values()]
      .map((modes) => modes.sort().join(","))
      .sort();
    assert.deepEqual(
      history,
      [
        ["0,1", "0,1"],
        ["0,1", "1"],
        ["1", "1"],
      ][used],
    );
    console.log("Available modes by grant", [...byDonor]);
    return offers.filter((offer) => offer.modes[0].mode === 0);
  };
  const pending = async (remaining, choice) => {
    await until("Resolve");
    await eventually("both seats see the same activation on the stack", () =>
      seats.every((seat) => row(seat).stack.length === 1),
    );
    for (const seat of seats) {
      const [entry] = row(seat).stack;
      assert.equal(entry.sourceObject, ooze(seat).handle);
      assert.equal(entry.controllerSeatId, owner());
      assert.deepEqual(entry.targets, []);
      assert.equal(mana(seat), remaining);
      if (choice === "x") assert.equal(Number(entry.chosenX), 2);
      else assert.deepEqual(entry.modes, [0]);
    }
    console.log("Payment and stack", choice, submitted.at(-1), remaining);
    await capture(choice + "-stack");
    await label("Resolve");
    await until("Pass");
  };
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
    console.log("Private duel", p.url(), priced ? "target prices" : donors);
    await eventually(
      "first main phase priority",
      () =>
        row(p)?.turn?.phase === "precombat-main" &&
        row(p).turn.prioritySeatIds.includes(owner()),
    );
    if (await has("Set stop on Main 1")) await label("Set stop on Main 1");
    if (priced) {
      phase = "priced";
      await checkPrices(ctx, names, zone, spend);
      await concede(p);
      return;
    }
    const life = (seat) =>
      row(seat)
        .players.map((s) => [s.seatId, s.life])
        .sort();
    const before = life(p);
    const bodies = x ? [flyer, source] : [source];
    phase = "permanents";
    await develop(bodies, { Black: 4 });
    for (const name of bodies) {
      await hand(name);
      await until("Resolve");
      await label("Resolve");
      await eventually(name, () => names(p, "battlefield").includes(name));
      await until("Pass");
    }
    assert.equal(mana(p), 0);
    phase = "discard";
    await develop([...donors, discard], { Black: 1 });
    const discarded = names(p, "hand");
    assert(discarded.includes(discard));
    assert(
      donors.every((name) => !names(q, "hand").includes(name)),
      "leaked donor",
    );
    await hand(discard);
    await until("Resolve");
    await label("Resolve");
    await eventually(
      "discard or simultaneous ordering",
      () =>
        row(p).decisions.some((d) => d.domain.kind === "ordering") ||
        names(p, "graveyard").length === discarded.length,
    );
    if (row(p).decisions.some((d) => d.domain.kind === "ordering")) {
      await until("Confirm");
      await label("Confirm");
    }
    await until("Pass");
    await eventually("public graveyards", () =>
      seats.every(
        (seat) => names(seat, "graveyard").length === discarded.length,
      ),
    );
    const board = async (used, killed, remaining) => {
      await eventually("resolved board for both players", () =>
        seats.every(
          (seat) =>
            !row(seat).stack.length &&
            ooze(seat)?.publicProperties?.power === String(4 + used),
        ),
      );
      for (const seat of seats) {
        assert.deepEqual(
          names(seat, "battlefield"),
          killed ? [source] : [...bodies].sort(),
        );
        assert.deepEqual(
          names(seat, "graveyard"),
          [...discarded, ...(killed ? [flyer] : [])].sort(),
        );
        assert.equal(ooze(seat).publicProperties.toughness, String(3 + used));
        assert.equal(ooze(seat).controllerSeatId, owner());
        assert.equal(mana(seat), remaining);
        assert.deepEqual(life(seat), before);
      }
      assert.deepEqual(modalOffers(q), []);
      assert(!ooze(q).abilities.some((a) => a.activation));
      console.log(
        "Both seats",
        4 + used,
        3 + used,
        "flyer destroyed",
        killed,
        "mana",
        remaining,
      );
    };
    await board(0, false, 0);
    if (x) {
      phase = "x";
      await develop([], { Green: 4 });
      const grants = ooze().abilities.filter(
        (ab) => ab.activation?.xChoices?.length,
      );
      assert.equal(grants.length, 1);
      const [grant] = grants;
      assert(grant.canActivate && grant.input.chosenX);
      const choices = grant.activation.xChoices;
      assert.deepEqual(
        choices.map((c) => c.x),
        [0, 1, 2],
      );
      for (const choice of choices) {
        spend(choice.payment, "green", 2 + choice.x);
        assert(!choice.targets?.length && !choice.taps?.length);
      }
      const handle = ooze().handle;
      await select();
      if (modal) {
        await actions
          .getByRole("button", { name: /damage to each creature with flying/i })
          .click();
        await confirm();
      }
      await until("Increase Value of X");
      assert(await bt("Decrease Value of X").isDisabled());
      await label("Increase Value of X");
      await label("Undo");
      assert(await bt("Decrease Value of X").isDisabled());
      await label("Increase Value of X");
      await label("Increase Value of X");
      assert(await bt("Increase Value of X").isDisabled());
      assert.equal(submitted.length, 0);
      await capture("x-choice");
      await label("Activate");
      await pending(0, "x");
      assert.equal(submitted.length, 1);
      assert.equal(submitted[0].kind, "activate-untargeted-x");
      assert.equal(submitted[0].source, handle);
      assert.equal(submitted[0].ability, grant.handle);
      assert.equal(Number(submitted[0].chosenX), 2);
      spend(submitted[0].payment, "green", 4);
      await board(0, true, 0);
      await capture("x-resolved", q);
      console.log("PASS inherited X, undo, exact payment and flying damage");
    }
    if (modal) {
      phase = "modal";
      // Red still pays either generic activation but cannot pay the Spider's GG.
      await develop([], { Red: 3 });
      for (let used = 0; used <= 2; used++) {
        phase = "modal-" + used;
        const offered = boosts(used);
        assert.equal(offered.length, 2 - used);
        await select();
        await actions.waitFor();
        const buffs = actions.getByRole("button", { name: /gets \+1\/\+1/i });
        assert.equal(await buffs.count(), 2 - used);
        assert.equal(
          await actions
            .getByRole("button", { name: /becomes a Coward/i })
            .count(),
          2,
        );
        await capture(phase + "-choices");
        if (!offered.length) {
          await actions
            .getByRole("button", { name: "Cancel", exact: true })
            .click();
          break;
        }
        await buffs.first().click();
        await confirm();
        await pending(2 - used, phase);
        assert.equal(submitted.length, Number(x) + used + 1);
        assert.deepEqual(submitted.at(-1), offered[0]);
        await board(used + 1, x, 2 - used);
      }
      await capture("modal-resolved", q);
      console.log(
        "PASS distinct modal grants, repeated mode excluded per donor, two boosts",
      );
    }
    await concede(q);
  } catch (error) {
    console.error(
      "Stopped at",
      phase,
      (await p.locator("body").innerText()).slice(-650),
      JSON.stringify(row(p) && ooze()?.abilities),
      JSON.stringify(row(p)?.stack),
    );
    await capture(phase + "-failure").catch(() => {});
    throw error;
  }
});
