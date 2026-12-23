// node scripts/verify-compound-casting.mjs trample [--unblocked | --loyalty-only]
// The defender and attacker each use the shared combat rail. The developer
// panel supplies cards and mana only, with no edits to the combat position.
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";

export async function verifyTrample(ctx, named, permanent) {
  const { p, q, seats, row, label, hand, has, until, eventually, bt, capture, develop } = ctx;
  const blocked = !process.argv.includes("--unblocked");
  const loyaltyOnly = process.argv.includes("--loyalty-only");
  assert(blocked || !loyaltyOnly);
  const prefix = "trample-" + (loyaltyOnly ? "loyalty" : blocked ? "blocked" : "open");
  const walker = "Wrenn and Six", blocker = "Ornithopter", attacker = "Thrasta, Tempest's Roar";
  const defender = row(p).viewerSeatId;
  const onBoard = (name, page = q) => named(name, "battlefield", page);
  const loyalty = page => Number(onBoard(walker, page)?.counters.find(
    c => c.name.toLowerCase() === "loyalty")?.count);
  const life = (page, seat) => Number(row(page).players.find(s => s.seatId === seat).life);
  const choose = async (name, page) => {
    const { handle } = onBoard(name, page);
    await page.locator('[data-anchor="card:' + handle + '"] button[data-board-card]').first().click();
    await wait(450);
  };
  const yieldTurn = async page => {
    await page.mouse.click(400, 370);
    await page.keyboard.press("Shift+F6");
  };
  const cards = blocked ? [walker, blocker] : [walker];
  await develop(cards, { Red: 1, Green: 1 });
  for (const name of cards) await permanent(name);
  await eventually("three loyalty on both clients", () => seats.every(a => loyalty(a) === 3));
  if (await has("Set stop on Main 1", q)) await label("Set stop on Main 1", q);
  await yieldTurn(p);
  await until("Pass", q);
  if (row(q).turn.number === "1") await yieldTurn(q);
  await eventually("attacker has priority on turn two", () => row(q).turn.number === "2" &&
    row(q).turn.phase === "precombat-main" &&
    row(q).turn.prioritySeatIds.includes(row(q).viewerSeatId), 150000);
  await eventually("both seats on turn two", () => row(p).turn.number === "2");
  await yieldTurn(p);
  await develop([attacker], { Green: 12 }, q);
  await hand(attacker, q);
  await until("Resolve", q);
  await label("Resolve", q);
  await eventually("attacker on the table", () => seats.every(a => onBoard(attacker, a)));
  await until("Pass", q);
  for (const seat of seats) assert.equal(onBoard(attacker, seat).publicProperties.power, "7");
  assert.equal(row(q).players.find(s => s.seatId === row(q).viewerSeatId)
    .manaPool.reduce((sum, lot) => sum + Number(lot.amount), 0), 0);
  if (await has("Set stop on Main 2", q)) await label("Set stop on Main 2", q);
  await label("Pass", q);
  await until("All Attack", q);
  await choose(attacker, q);
  await choose(walker, q);
  await until("1 Attacker", q);
  await label("1 Attacker", q);
  if (blocked) {
    await until("No Blocks");
    for (const seat of seats) assert.equal(onBoard(blocker, seat).publicProperties.toughness, "2");
    await choose(blocker, p);
    await choose(attacker, p);
    await until("1 Blocker");
    await label("1 Blocker");
  }
  await eventually("combat damage assignment", () => row(q).decisions[0]?.domain.kind === "combat-damage");
  await until("Confirm", q);
  const cut = row(q);
  await eventually("defender on the same cut", () => row(p).throughEventSequence === cut.throughEventSequence);
  assert.equal(row(p).decisions.length, 0);
  assert.equal(await q.locator("dialog[open][data-decision-stage]").count(), 0);
  const { sources } = cut.decisions[0].domain;
  assert.equal(sources.length, 1);
  const source = sources[0];
  const walkerHandle = onBoard(walker).handle;
  const blockerHandle = blocked ? onBoard(blocker).handle : null;
  assert.equal(source.source, onBoard(attacker).handle);
  assert.equal(source.defendingObject, walkerHandle);
  assert.equal(+source.total, 7);
  const floors = new Map([[walkerHandle, 3]]);
  if (blocked) floors.set(blockerHandle, 2);
  assert.equal(source.trampleLethal.length, floors.size);
  assert.deepEqual(new Map(source.trampleLethal.map(r => [r.blocker, +r.amount])), floors);
  const target = t => t.kind === "seat" ? t.seatId : t.handle;
  assert.deepEqual(source.targets.map(target).sort(), [...floors.keys(), defender].sort());
  const player = ctx.username(0);
  const points = async (name, amount) => {
    const pill = q.getByRole("group", { name: "Damage to " + name, exact: true });
    await eventually(name + " assigned " + amount, async () =>
      await pill.isVisible() && (await pill.innerText()).trim() === String(amount), 10000);
  };
  const excess = blocked ? 2 : 4;
  await points(player, excess);
  await points(walker, 3);
  if (blocked) await points(blocker, 2);
  await capture(prefix + "-suggested", q);
  const confirm = bt("Confirm", q);
  for (const name of cards) {
    await label("Decrease Damage to " + name, q);
    await eventually(name + " below lethal", () => confirm.isDisabled());
    assert(await bt("Increase Damage to " + player, q).isDisabled());
    assert.equal(row(q).throughEventSequence, cut.throughEventSequence);
    await label("Increase Damage to " + name, q);
    await eventually(name + " restored", () => confirm.isEnabled());
  }
  // Remove points explicitly to keep this independent of target ordering.
  if (loyaltyOnly) {
    for (let i = 0; i < 2; i++) await label("Decrease Damage to " + player, q);
    await label("Decrease Damage to " + walker, q);
    for (let i = 0; i < 3; i++) await label("Increase Damage to " + blocker, q);
  } else {
    await label("Decrease Damage to " + player, q);
    await label("Increase Damage to " + walker, q);
  }
  const toPlayer = loyaltyOnly ? 0 : excess - 1;
  const toWalker = loyaltyOnly ? 2 : 4;
  const toBlocker = loyaltyOnly ? 5 : 2;
  await points(player, toPlayer);
  await points(walker, toWalker);
  if (blocked) await points(blocker, toBlocker);
  assert(await confirm.isEnabled());
  await capture(prefix + "-edited", q);
  const submitted = [];
  q.on("request", request => {
    if (!request.url().includes("/v1/games/") || request.method() !== "POST") return;
    const observe = value => {
      if (!value || typeof value !== "object") return;
      if (value.kind === "combat-damage" && value.assignments) submitted.push(value.assignments);
      else Object.values(value).forEach(observe);
    };
    observe(request.postDataJSON());
  });
  const attackerSeat = cut.viewerSeatId;
  const starting = life(q, defender), own = life(q, attackerSeat);
  await confirm.click();
  if (blocked && !loyaltyOnly) {
    await eventually("defender orders both simultaneous deaths",
      () => row(p).decisions[0]?.kind === "order-graveyard");
    const order = row(p).decisions[0].domain;
    assert.equal(order.kind, "ordering");
    assert.deepEqual([...order.objects].sort(), [
      onBoard(walker, p).handle, onBoard(blocker, p).handle,
    ].sort());
    await until("Confirm", p);
    await capture(prefix + "-graveyard", p);
    await label("Confirm", p);
  }
  await eventually("both players agree after combat", () => seats.every(a =>
    row(a).turn.phase === "postcombat-main" && onBoard(attacker, a)?.tapped &&
    life(a, defender) === starting - toPlayer && life(a, attackerSeat) === own &&
    (!blocked || (named(blocker, "graveyard", a) && !onBoard(blocker, a))) &&
    (loyaltyOnly ? loyalty(a) === 1 : named(walker, "graveyard", a) && !onBoard(walker, a))));
  const expected = new Map([[walkerHandle, toWalker]]);
  if (blocked) expected.set(blockerHandle, toBlocker);
  if (toPlayer) expected.set(defender, toPlayer);
  assert.equal(submitted.length, 1);
  assert.equal(submitted[0].length, expected.size);
  assert(submitted[0].every(r => r.source === source.source));
  assert.deepEqual(new Map(submitted[0].map(r => [target(r.target), +r.amount])), expected);
  await capture(prefix + "-result", p);
  console.log("PASS", prefix, "submitted blocker/walker/player", blocked ? toBlocker : 0,
    toWalker, toPlayer, "both seats, life", starting, "->", starting - toPlayer);
}
