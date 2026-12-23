// Two independent attacking creatures under a per-attacker mana tax.
// All player actions use the normal hand, board, undo and payment controls.
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";

export async function verifyMixedTax(ctx, named, permanent) {
  const { p, q, seats, row, label, hand, has, until, eventually, bt, capture, develop } = ctx;
  const dragon = "Exalted Dragon", warrior = "Hollow Warrior", elf = "Llanowar Elves";
  const spare = "Ornithopter", land = "Swamp", rock = "Thran Dynamo";
  const at = (name, a = q) => named(name, "battlefield", a);
  const choose = async name => {
    const card = at(name);
    await q.locator('[data-anchor="card:' + card.handle + '"] button[data-board-card]').first().click();
    await wait(450);
  };
  const yieldTurn = async a => {
    await a.mouse.click(400, 370);
    await a.keyboard.press("Shift+F6");
  };
  await develop(["Ghostly Prison"], { White: 3 });
  await permanent("Ghostly Prison");
  if (await has("Set stop on Main 1", q)) await label("Set stop on Main 1", q);
  await yieldTurn(p);
  await until("Pass", q);
  if (row(q).turn.number === "1") await yieldTurn(q);
  await eventually("second main", () => row(q).turn.number === "2" &&
    row(q).turn.phase === "precombat-main" &&
    row(q).turn.prioritySeatIds.includes(row(q).viewerSeatId), 150000);
  await eventually("opponent sees second turn", () => row(p).turn.number === "2");
  await yieldTurn(p);
  const cards = ["Fervor", dragon, warrior, spare, elf, rock];
  await develop(cards, { Red: 3, White: 6, Green: 1, Black: 8 }, q);
  for (const name of cards) {
    await hand(name, q);
    await until("Resolve", q);
    await label("Resolve", q);
    await eventually("resolved " + name, () => at(name));
    await until("Pass", q);
    console.log("Resolved", name);
  }
  await hand(land, q);
  await eventually("Swamp ready", () => at(land));
  await label("Set stop on Main 2", q);
  await label("Pass", q);
  const tax = () => row(q).decisions[0]?.domain;
  const decision = async () => eventually("pay for both", () => tax()?.kind === "attack-cost");
  const offer = (kind, expected) => {
    const slot = tax().extraCosts.find(c => c.kind === kind);
    assert.equal(slot.count, 1);
    assert.deepEqual(slot.candidates.map(h => row(q).visibleObjects.find(c =>
      c.handle === h).identity.characteristics.name).sort(), [...expected].sort());
  };
  const declare = async () => {
    await until("All Attack", q);
    assert(await has("Skip attacking", q));
    for (const name of [warrior, dragon]) {
      await choose(name);
      const target = "Target " + ctx.username(0) + ", 40 life";
      if (await has(target, q)) await label(target, q);
    }
    await until("2 Attackers", q);
    await label("2 Attackers", q);
    await decision();
    assert.equal(tax().generic, "4");
    assert.equal(tax().extraCosts.length, 2);
    offer("tap", [elf, spare]);
    offer("sacrifice", [land]);
    await q.locator('[data-payment-rail="combat"]').waitFor();
    assert.equal(await q.locator("dialog[open][data-decision-stage]").count(), 0);
    assert(await bt("Continue", q).isDisabled());
    assert.equal(row(p).decisions.length, 0);
  };
  const tapForMana = async name => {
    await choose(name);
    await eventually("mana source tapped", () => tax()?.kind === "attack-cost" && at(name).tapped);
    console.log("Activated", name);
  };
  await declare();
  await capture("mixed-initial", q);
  await tapForMana(elf);
  offer("tap", [spare]);
  await capture("mixed-elf", q);
  await label("Undo", q);
  await eventually("reversal restored helper", () => !at(elf).tapped && tax()?.kind === "attackers");
  await declare();
  await tapForMana(rock);
  await tapForMana(land);
  offer("sacrifice", [land]);
  await capture("mixed-funded", q);
  await label("Manage tapped mana", q);
  await q.locator('[data-reverse-mana]').waitFor();
  await q.locator('[data-reverse-mana] button').filter({ hasText: rock }).click();
  assert.equal(await q.locator('[data-reverse-mana] [aria-pressed="true"]').count(), 1);
  await label("Back", q);
  assert(at(land).tapped && at(rock).tapped);
  await label("Continue", q);
  await until("Confirm", q);
  assert(await bt("Confirm", q).isDisabled());
  await choose(spare);
  await label("Undo", q);
  await choose(elf);
  await choose(land);
  assert(await bt("Confirm", q).isEnabled());
  await capture("mixed-selected", q);
  await label("Confirm", q);
  // The printed 4/4 and 5/5 attack without blockers or other bonuses.
  const defender = row(p).viewerSeatId;
  await eventually("both seats see nine damage", () => seats.every(a =>
    row(a).turn.phase === "postcombat-main" &&
    row(a).players.every(u => +u.life === (u.seatId === defender ? 31 : 40))));
  for (const a of seats) {
    for (const name of [rock, dragon, warrior, elf]) assert.equal(at(name, a).tapped, true, name);
    assert.equal(at(spare, a).tapped, false);
    assert(!at(land, a));
    assert.equal(named(land, "graveyard", a).ownerSeatId, row(q).viewerSeatId);
    assert(!row(a).players.find(u => u.seatId === row(q).viewerSeatId).manaPool.some(m => +m.amount));
  }
  await capture("mixed-resolved", q);
  console.log("PASS changing helper eligibility, mana reversal, four mana, tap and sacrifice, nine damage");
}
