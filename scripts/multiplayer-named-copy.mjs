// node scripts/verify-compound-casting.mjs named-copy
// Developer controls establish the hand and pool. Both casts and activations
// use player controls. Look up handles again after every revision.
import assert from "node:assert/strict";

export async function verifyNamedCopy(ctx, { named, board, permanent, mana }) {
  const { p, q, seats, row, develop, until, label, eventually, capture } = ctx;
  const equipment = "Killer Cosplay";
  const blue = "Coral Merfolk";
  const green = "Grizzly Bears";
  const bird = "Hakka, Whispering Raven";
  const elf = "Elvish Visionary";
  const search = p.getByPlaceholder("Search card names", { exact: true });
  const confirm = p.getByRole("button", { name: "Confirm", exact: true }).last();
  const current = (seat, name) => {
    const snap = row(seat);
    return snap.visibleObjects.find((card) =>
      card.identity.currentNames?.includes(name) &&
      snap.zones.some((z) => z.handle === card.zone && z.zoneType === "battlefield"));
  };
  const attachment = (seat) => named(equipment, "battlefield", seat)?.attachedTo;
  const checkPileArt = async (name, side, captureName) => {
    const option = p.getByRole("option", { name, exact: true });
    await option.waitFor();
    const image = option.locator('img[src*="/normal/' + side + '/"]').first();
    await image.waitFor({ timeout: 20000 });
    await eventually("loaded image for " + name, () =>
      image.evaluate((element) => element.complete && element.naturalWidth > 0));
    await capture(captureName);
    console.log("Verified pile image", name, await image.getAttribute("src"));
  };
  const assertViews = async (name, power, toughness, flying) => {
    await eventually("both seats see " + name, () => seats.every((seat) => {
      const card = current(seat, name);
      return card && attachment(seat)?.handle === card.handle;
    }));
    for (const seat of seats) {
      const card = current(seat, name);
      assert.deepEqual(card.identity.currentNames, [name]);
      assert.equal(card.identity.characteristics.name, name);
      assert.equal(Number(card.publicProperties.power), power);
      assert.equal(Number(card.publicProperties.toughness), toughness);
      assert.equal(card.publicProperties.keywords.includes("flying"), flying);
      assert.equal(card.controllerSeatId, row(p).viewerSeatId);
      for (const zone of row(seat).zones.filter((z) => z.zoneType === "hand")) {
        assert.equal(Boolean(zone.objects), zone.ownerSeatId === row(seat).viewerSeatId);
      }
    }
  };

  await develop([equipment, blue, green], { Green: 1 });
  await permanent(equipment);
  await develop([], { Blue: 2 });
  await permanent(blue);
  await develop([], { Green: 2 });
  await permanent(green);
  assert.equal(mana(), 0);
  await develop([], { Colorless: 6 });

  for (const [host, choice, wrongColor, left] of [[blue, bird, elf, 3], [green, elf, bird, 0]]) {
    await until("Pass");
    const item = named(equipment, "battlefield");
    console.log("Equipping", host, "available mana", mana());
    assert(item.abilities.some((ability) => ability.canActivate), "equip must be payable");
    if (host === blue) {
      await board(equipment).click();
    } else {
      // Once attached the host and equipment share a pile. Use its card inspector.
      const anchor = '[data-anchor="card:' + item.attachedTo.handle + '"] button[data-board-card]';
      await p.locator(anchor).first().click();
      await checkPileArt(bird, "back", "name-copied-pile");
      const option = p.getByRole("option", { name: equipment, exact: true });
      await option.click({ button: "right", position: { x: 32, y: 116 } });
      const actions = p.getByRole("group", { name: "Actions for " + equipment });
      await actions.getByRole("button", { name: /Equip/i }).click();
      await actions.getByRole("button", { name: "Confirm", exact: true }).click();
    }
    await eventually("equip is targeting " + host, async () =>
      Boolean(await board(host).getAttribute("data-mark")));
    await board(host).click();
    await until("Resolve");
    assert.equal(mana(), left);
    const [equip] = row(p).stack;
    assert.deepEqual(equip.targets, [{ kind: "object", handle: named(host, "battlefield").handle }]);
    console.log("Verified equip target", host, "remaining mana", left);
    const before = row(p).throughEventSequence;
    await label("Resolve");
    await eventually("attachment and trigger", () =>
      row(p).throughEventSequence !== before && row(p).stack.length === 1 &&
      attachment(p)?.handle === current(p, host)?.handle);
    assert.deepEqual(row(p).stack[0].targets, []);
    if (host === green) {
      await eventually("copy expires on moving the equipment", () =>
        seats.every((seat) => current(seat, blue) && !current(seat, bird)));
      for (const seat of seats) {
        const original = current(seat, blue).publicProperties;
        assert.equal(Number(original.power), 2);
        assert.equal(Number(original.toughness), 1);
        assert(!original.keywords.includes("flying"));
      }
    }
    await until("Resolve");
    await label("Resolve");
    await search.waitFor();
    const prompt = row(p).decisions[0].domain.prompt;
    assert.equal(prompt.kind, "card-name");
    assert.equal(prompt.nameFilter.sameCostAsHost, true);
    assert(prompt.nameFilter.allowedNames.includes(choice));
    assert(!prompt.nameFilter.allowedNames.includes(wrongColor));
    assert(prompt.nameFilter.allowedNames.includes(prompt.suggestedName));
    assert(!row(q).decisions.some((d) => d.domain.prompt?.kind === "card-name"));
    console.log("Verified private naming domain", prompt.nameFilter.allowedNames.length, "includes", choice, "excludes", wrongColor);
    await search.fill(wrongColor);
    await p.getByText("No matching names.", { exact: true }).waitFor();
    assert(await confirm.isDisabled());
    await search.fill(choice);
    await p.getByRole("button", { name: choice, exact: true }).click();
    await capture(host === blue ? "name-modal-face" : "name-new-cost");
    await confirm.click();
    await until("Pass");
    if (host === blue) {
      await assertViews(bird, 2, 3, true);
      await capture("name-copied-face", q);
      await capture("name-copied-host");
    } else {
      await assertViews(elf, 1, 1, false);
      await capture("name-reverted");
      await board(elf).click();
      await checkPileArt(elf, "front", "name-reverted-pile");
      await p.keyboard.press("Escape");
    }
    assert.equal(mana(), left);
    console.log("PASS equip", host, "copy", choice, "remaining mana", left);
  }
}
