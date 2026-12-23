// Run node scripts/verify-morph-mana.mjs against local:dev with developer controls.
// Creates two local accounts and one private duel. Set SPELLWAKE_TEST_EVIDENCE for captures.
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";
import { localTable } from "./multiplayer-browser.mjs";
import { checkArchive } from "./multiplayer-archive.mjs";

await localTable({ count: 2, prefix: "morph-mana" }, async (ctx) => {
  const {
    p,
    q,
    seats,
    both,
    bt,
    click,
    label,
    until,
    withButton,
    has,
    lobby,
    deal,
    develop,
    row,
    views,
    eventually,
    capture,
    hand,
    hands,
    concede,
  } = ctx;
  await label("Play Untitled");
  await click("Open");
  await click("Private");
  await click("Free-for-All");
  await click("1v1 Duel");
  await wait(600);
  await p
    .getByRole("button", { name: "Create table", exact: true })
    .last()
    .click();
  await until("Invite");
  await lobby();
  for (const seat of seats) await label("Ready", seat);
  await both((seat) => until("Roll", seat));
  await both((seat) => label("Roll", seat));
  const chooser = await withButton("Play first");
  await label(chooser === p ? "Play first" : "Draw first", chooser);
  await deal();
  await eventually(
    "active main phase",
    () =>
      row(p)?.turn?.phase === "precombat-main" &&
      row(p).turn.prioritySeatIds.includes(row(p).viewerSeatId),
  );
  await until("Pass");
  const owner = row(p).viewerSeatId;
  const actor = (seat) =>
    row(seat).players.find((player) => player.seatId === owner);
  const name = (object) => object?.identity?.characteristics?.name;
  const byHandle = (seat, handle) =>
    row(seat).visibleObjects.find((o) => o.handle === handle);
  const board = (seat) =>
    row(seat).visibleObjects.filter((o) =>
      row(seat).zones.some(
        (zone) => zone.handle === o.zone && zone.zoneType === "battlefield",
      ),
    );
  const offers = (kind) =>
    (row(p).actionOffers ?? [])
      .map(({ action }) => action)
      .filter((action) => action.kind === kind);
  const resolve = async () => {
    await until("Resolve");
    await label("Resolve");
    await until("Pass");
  };
  const inspect = async (object, seat = p) => {
    await seat
      .locator(
        '[data-anchor="card:' + object.handle + '"] button[data-board-card]',
      )
      .click({ button: "right" });
  };
  const altar = "Ashnod's Altar";
  const morph = "Watcher of the Roost";
  const cards = ["Path to Exile", "Swords to Plowshares"];
  const dialog = p.locator("dialog[open]").last();
  const choose = (name) => dialog.getByRole("button", { name }).click();
  if (process.argv.includes("--permission")) {
    const source = "Lumbering Laundry";
    const concealed = (seat) => board(seat).find((o) => o.faceDown === "morph");
    const main = (seat, number) =>
      row(seat)?.turn?.number === String(number) &&
      row(seat).turn.phase === "precombat-main" &&
      row(seat).turn.prioritySeatIds.includes(row(seat).viewerSeatId);
    await develop([morph], { Black: 3 });
    await bt(morph + ", in your hand").click({ button: "right" });
    await choose(/^Morph\b/);
    await choose(/^Confirm$/);
    await resolve();
    await eventually(
      "opposing Morph is concealed",
      () =>
        concealed(q)?.identity.kind === "concealed" &&
        name(concealed(p)) === morph,
    );
    if (await has("Set stop on Main 1", q))
      await label("Set stop on Main 1", q);
    // Both players have a Main 1 stop. Yield only through the current turn.
    const yieldTurn = async (seat) => {
      await seat.mouse.click(400, 370);
      await seat.keyboard.press("Shift+F6");
    };
    console.log("Passing the turn with a concealed creature");
    await yieldTurn(p);
    // The other player's Main 1 stop also fires on the caster's turn.
    await until("Pass", q);
    if (main(q, 1)) await yieldTurn(q);
    await eventually("next player main phase", () => main(q, 2), 150000);
    await eventually("caster sees next turn", () => row(p).turn.number === "2");
    await yieldTurn(p);
    const recovery = process.argv.includes("--recovery");
    if (recovery) {
      await hand("Swamp", q);
      await until("Swamp", q);
    }
    console.log("Casting the permission source");
    await develop([source], { Black: 7 }, q);
    await label(source + ", in your hand", q);
    const chooser = q.locator("dialog[open]").last();
    await eventually(
      "normal cast or disguise",
      async () => (await chooser.isVisible()) || (await has("Resolve", q)),
    );
    if (await chooser.isVisible()) {
      await chooser
        .getByRole("button", { name: /^Cast\b/ })
        .first()
        .click();
      await chooser
        .getByRole("button", { name: "Confirm", exact: true })
        .click();
    }
    await until("Resolve", q);
    await label("Resolve", q);
    await until("Pass", q);
    const ability = board(q).find((o) => name(o) === source);
    assert(ability);
    assert.equal(concealed(q).identity.kind, "concealed");
    await inspect(concealed(q), q);
    const image = chooser.locator("[data-zoom-card] img").first();
    await image.waitFor();
    const back = await image.getAttribute("src");
    assert(back);
    const flip = chooser.getByRole("button", { name: /^Flip card/ });
    assert.equal(await flip.count(), 0);
    const before = row(q).throughEventSequence;
    await capture("before-permission", q);
    await q.keyboard.press("Escape");
    await chooser.waitFor({ state: "hidden" });
    await q
      .locator(
        '[data-anchor="card:' + ability.handle + '"] button[data-board-card]',
      )
      .click();
    await until("Resolve", q);
    assert.equal(concealed(q).identity.kind, "concealed");
    await label("Resolve", q);
    await eventually(
      "inspection granted without a second prompt",
      () => name(concealed(q)) === morph && !row(q).decisions.length,
    );
    const start = row(q).throughEventSequence;
    await inspect(concealed(q), q);
    await flip.waitFor();
    await image.waitFor();
    const front = await image.getAttribute("src");
    assert(front && front !== back);
    await capture("with-permission", q);
    await flip.click();
    await eventually(
      "flip shows the original back",
      async () => (await image.getAttribute("src")) === back,
    );
    await q.keyboard.press("f");
    await eventually(
      "flip shows the permitted front",
      async () => (await image.getAttribute("src")) === front,
    );
    await q.keyboard.press("Escape");
    await chooser.waitFor({ state: "hidden" });
    assert.equal(row(q).throughEventSequence, start);
    if (recovery) {
      views.delete(q);
      await q.reload({ waitUntil: "commit" });
      await until("Settings", q);
      await eventually(
        "permission restored",
        () =>
          row(q)?.throughEventSequence === start &&
          name(concealed(q)) === morph,
      );
      await until("Pass", q);
      console.log("PASS grant after reload", start);
    }
    const discardCount = (await hands(q)).length - 7;
    if (recovery) {
      assert.equal(discardCount, 0);
      // Cancel p's hard_eot yield on Turn 2 so Turn 2 pauses when q yields.
      await yieldTurn(p);
      await yieldTurn(q);
      await until("Pass", p);
      assert.equal(row(p).turn.number, "2");
      await inspect(concealed(q), q);
      await flip.waitFor({ timeout: 12000 });
      console.log("Observer left inspector open, permission still active");
      await yieldTurn(p);
    } else {
      await yieldTurn(q);
    }
    if (discardCount > 0) {
      await eventually("discard at cleanup", () => has("Confirm", q), 150000);
      const lands = q.getByRole("button", { name: "Swamp", exact: true });
      for (let i = 0; i < discardCount; i++) {
        assert(await bt("Confirm", q).isDisabled());
        await lands.nth(i).click();
        await wait(400);
      }
      await label("Confirm", q);
    }
    await eventually(
      "permission expires",
      () => main(p, 3) && concealed(q)?.identity.kind === "concealed",
      150000,
    );
    assert.equal(name(concealed(p)), morph);
    const expired = row(q).throughEventSequence;
    if (recovery) {
      await eventually(
        "old front dismissed",
        async () =>
          !(await chooser.isVisible()) ||
          ((await flip.count()) === 0 &&
            (await image.getAttribute("src")) === back),
      );
      if (await chooser.isVisible()) await q.keyboard.press("Escape");
      await chooser.waitFor({ state: "hidden" });
    }
    await inspect(concealed(q), q);
    await chooser.waitFor();
    await image.waitFor();
    assert.equal(await flip.count(), 0);
    assert.equal(await image.getAttribute("src"), back);
    await capture("after-permission", q);
    await q.keyboard.press("Escape");
    const match = new URL(p.url()).searchParams.get("match");
    await concede(q);
    console.log(
      "PASS inspection granted until end of turn, then concealed again",
    );
    if (recovery) {
      console.log("Archive", match, ctx.salt, before, start, expired);
      for (const viewer of seats) {
        const prefix = viewer === p ? "controller" : "observer";
        await checkArchive(
          { ...ctx, capture: (tag, seat) => capture(prefix + "-" + tag, seat) },
          viewer,
          match,
          [before, start, expired].map((position) => [
            position,
            async (frame, page, full) => {
              const card = frame.visibleObjects.find(
                (o) => o.faceDown === "morph",
              );
              assert(card);
              const known = full || viewer === p || position === start;
              assert.equal(name(card) === morph, known);
              assert.equal(card.identity.kind === "concealed", !known);
              await inspect(card, page);
              const preview = page.locator("dialog[open]").last();
              const art = preview.locator("[data-zoom-card] img").first();
              await art.waitFor();
              assert.equal(await art.getAttribute("src"), known ? front : back);
              const control = preview.getByRole("button", {
                name: /^Flip card/,
              });
              if (known) await control.waitFor();
              await capture(
                prefix +
                  "-inspect-" +
                  (full ? "revealed-" : "private-") +
                  position,
                page,
              );
              if (known) {
                await control.click();
                await eventually(
                  "replay flip",
                  async () => (await art.getAttribute("src")) === back,
                );
              } else {
                assert.equal(
                  await preview.getByText("Flip card", { exact: true }).count(),
                  0,
                );
                await page.keyboard.press("f");
                await wait(400);
                assert.equal(await art.getAttribute("src"), back);
              }
              await page.keyboard.press("Escape");
              await preview.waitFor({ state: "hidden" });
            },
          ]),
          { bothModes: true },
        );
        console.log("PASS replay permission", prefix);
      }
    }
    return;
  }
  if (process.argv.includes("--pending")) {
    const equipment = "Elven Bow";
    const creature = "Memnite";
    await develop([altar, creature, equipment], { Black: 3 });
    for (const card of [altar, creature]) {
      await hand(card);
      await resolve();
      await eventually("resolved " + card, () =>
        board(p).some((o) => name(o) === card),
      );
    }
    await develop([], { Green: 1 });
    await hand(equipment);
    await until("Resolve");
    await label("Resolve");
    await eventually("equipment on the board", () =>
      board(p).some((o) => name(o) === equipment),
    );
    if (!row(p).decisions?.length) {
      await until("Resolve");
      await label("Resolve");
    }
    await eventually("pending payment", () => row(p).decisions?.length);
    const rail = p.getByRole("region", {
      name: "Turn phase and priority controls",
    });
    const checkRail = async (assigned) => {
      await rail.getByRole("button", { name: "Pay", exact: true }).waitFor();
      await rail
        .getByRole("button", { name: "Skip payment", exact: true })
        .waitFor();
      await p
        .locator(
          '[data-payment-rail][data-required="2"][data-assigned="' +
            assigned +
            '"]',
        )
        .waitFor();
      assert.equal(await dialog.isVisible(), false);
    };
    await checkRail(0);
    await capture("pending-start");
    const decision = () => row(p).decisions[0];
    const original = decision().decision;
    console.log("Pending", decision().kind, decision().domain.kind);
    const pool = (seat) =>
      actor(seat).manaPool.reduce((sum, lot) => sum + Number(lot.amount), 0);
    assert.equal(pool(p), 0);
    const action = offers("activate-mana-with-cost-objects").find(
      (a) => name(byHandle(p, a.source)) === altar,
    );
    assert(action, "missing pending mana sacrifice offer");
    assert.equal(action.objects.length, 1);
    assert.equal(name(byHandle(p, action.objects[0])), creature);
    const chooseMana = async () => {
      await p
        .locator(
          '[data-anchor="card:' + action.source + '"] button[data-board-card]',
        )
        .click();
      await until("Confirm");
      assert(await bt("Confirm").isDisabled());
      await p
        .locator(
          '[data-anchor="card:' +
            action.objects[0] +
            '"] button[data-board-card]',
        )
        .click();
      assert(await bt("Confirm").isEnabled());
    };
    await chooseMana();
    await capture("pending-select");
    await label("Undo");
    await label("Cancel");
    await until("Pay");
    assert.equal(decision().decision, original);
    assert.equal(pool(p), 0);
    assert(await bt("Pay").isDisabled());
    await chooseMana();
    await label("Confirm");
    await eventually(
      "sacrifice keeps payment open",
      () =>
        decision() &&
        pool(p) === 2 &&
        seats.every((seat) => !board(seat).some((o) => name(o) === creature)),
    );
    await until("Pay");
    await checkRail(2);
    await capture("pending-ready");
    await label("Pay");
    await eventually("mana spent and token in play", () =>
      seats.every(
        (seat) =>
          pool(seat) === 0 &&
          !row(seat).decisions?.length &&
          board(seat).some(
            (token) =>
              name(token) === "Elf Warrior Token" &&
              board(seat).some(
                (o) =>
                  name(o) === equipment &&
                  o.attachedTo?.handle === token.handle,
              ),
          ),
      ),
    );
    await capture("pending-resolved");
    console.log(
      "PASS sacrifice for mana during payment, undo, cancel, pay and resolve",
    );
    await concede(q);
    return;
  }
  if (process.argv.includes("--restricted")) {
    const producer = "Qarsi Deceiver";
    const pool = (seat) =>
      actor(seat).manaPool.reduce((n, lot) => n + Number(lot.amount), 0);
    // Give each spell its exact price so generic costs cannot consume
    // the other spell's colored mana during fixture setup.
    await develop(["Fervor", producer, altar, morph], { Red: 3 });
    for (const card of ["Fervor", producer]) {
      if (card === producer) await develop([], { Blue: 2 });
      await hand(card);
      await resolve();
      await eventually("resolved " + card, () =>
        board(p).some((o) => name(o) === card),
      );
    }
    assert.equal(pool(p), 0);
    const permanent = () => board(p).find((o) => name(o) === producer);
    await p
      .locator(
        '[data-anchor="card:' +
          permanent().handle +
          '"] button[data-board-card]',
      )
      .click();
    await eventually(
      "one restricted mana",
      () => permanent()?.tapped && pool(p) === 1,
    );
    await develop([], { Black: 2 });
    const quoted = (card) =>
      row(p).castOffers?.some((o) => name(byHandle(p, o.source)) === card);
    const faceDown = () =>
      offers("cast-face-down").some(
        (a) => name(byHandle(p, a.source)) === morph,
      );
    await eventually(
      "restricted mana offered to morph",
      () => pool(p) === 3 && faceDown(),
    );
    assert(
      !quoted(altar),
      "Three mana including restricted mana must not pay for an artifact",
    );
    await bt(morph + ", in your hand").click({ button: "right" });
    await choose(/^Morph\b/);
    await capture("restricted-eligible");
    await choose(/^Confirm$/);
    await until("Resolve");
    assert.equal(pool(p), 0);
    await capture("restricted-paid");
    await resolve();
    await eventually("hidden face and spent mana in both views", () =>
      seats.every(
        (a) => board(a).some((o) => o.faceDown === "morph") && pool(a) === 0,
      ),
    );
    assert(!row(q).visibleObjects.some((o) => name(o) === morph));
    await capture("restricted-opponent", q);
    await develop([], { Black: 3 });
    await eventually("ordinary mana offered to artifact", () => quoted(altar));
    await hand(altar);
    await resolve();
    await eventually("artifact with unrestricted mana", () =>
      seats.every(
        (a) => board(a).some((o) => name(o) === altar) && pool(a) === 0,
      ),
    );
    await capture("restricted-control");
    console.log(
      "PASS restricted face-down payment, ordinary artifact control, hidden opponent view",
    );
    await concede(q);
    return;
  }
  await develop([altar], { Black: 3 });
  await hand(altar);
  await resolve();
  const large = process.argv.includes("--large");
  const extra = large ? Array(7).fill(cards[0]) : [];
  await develop([morph, ...extra, ...cards, "Forest"], { Black: 3 });
  await bt(morph + ", in your hand").click({ button: "right" });
  await choose(/^Morph\b/);
  await choose(/^Confirm$/);
  await resolve();
  const checkPrivate = async () => {
    await eventually(
      "morph private choices and opposing face-down object",
      () =>
        row(p) &&
        row(q) &&
        row(p).throughEventSequence === row(q).throughEventSequence &&
        board(q).some((o) => o.faceDown === "morph") &&
        offers("turn-face-up").length === (large ? 1 : 2),
    );
    if (large) {
      const list = row(p).actionOffers.find(
        (o) => o.action.kind === "turn-face-up",
      ).objectCandidates;
      assert.equal(new Set(list).size, 9);
      assert.deepEqual(list.map((h) => name(byHandle(p, h))).sort(), [
        ...extra,
        ...cards,
      ]);
    } else {
      assert.deepEqual(
        offers("turn-face-up")
          .map((a) => name(byHandle(p, a.selectedObjects[0])))
          .sort(),
        cards,
      );
    }
    assert(
      !row(q).visibleObjects.some(
        (o) => cards.includes(name(o)) || name(o) === morph,
      ),
    );
    assert(
      !row(q).actionOffers?.some(
        ({ action }) => action.kind === "turn-face-up",
      ),
    );
    assert(!actor(q).faceDownReveals?.length);
    const hidden = board(q).find((o) => o.faceDown === "morph");
    assert.equal(hidden.identity.kind, "concealed");
    assert(!hidden.faceUpOptions?.length);
  };
  await checkPrivate();
  const start = row(p).throughEventSequence;
  await inspect(
    board(q).find((o) => o.faceDown === "morph"),
    q,
  );
  const opponentDialog = q.locator("dialog[open]").last();
  await opponentDialog.waitFor();
  await opponentDialog.locator("[data-zoom-card]").waitFor();
  assert(!(await opponentDialog.innerText()).includes(morph));
  assert.equal(
    await opponentDialog.getByRole("button", { name: /^Flip card/ }).count(),
    0,
  );
  const concealedImage = opponentDialog.locator("[data-zoom-card] img").first();
  await concealedImage.waitFor();
  const concealedSrc = await concealedImage.getAttribute("src");
  assert(concealedSrc);
  await q.keyboard.press("f");
  await q.evaluate(
    () =>
      new Promise((done) =>
        requestAnimationFrame(() => requestAnimationFrame(() => done(true))),
      ),
  );
  assert.equal(await concealedImage.getAttribute("src"), concealedSrc);
  await capture("opponent-inspect", q);
  await q.keyboard.press("Escape");
  await opponentDialog.waitFor({ state: "hidden" });
  assert.equal(row(p).throughEventSequence, start);
  const pick = async (card) => {
    await inspect(board(p).find((o) => o.faceDown === "morph"));
    if (card === cards[0]) {
      await dialog.getByRole("button", { name: /^Flip card/ }).waitFor();
      const image = dialog.locator("[data-zoom-card] img").first();
      await image.waitFor();
      const front = await image.getAttribute("src");
      assert(front);
      assert.notEqual(front, concealedSrc);
      await capture("private-face");
      await choose(/^Flip card/);
      await eventually(
        "private flip",
        async () => (await image.getAttribute("src")) !== front,
      );
      await capture("private-back");
      await p.keyboard.press("f");
      await eventually(
        "private return",
        async () => (await image.getAttribute("src")) === front,
      );
      assert.equal(row(p).throughEventSequence, start);
      await checkPrivate();
    }
    await choose("Turn face up · Reveal 1");
    await choose(/^Confirm$/);
    await dialog.waitFor({ state: "hidden" });
    assert(await bt("Confirm").isDisabled());
    await hand(card);
    assert(await bt("Confirm").isEnabled());
  };
  await pick(cards[0]);
  await capture(large ? "domain-cancel" : "cancel");
  await p.keyboard.press("Control+z");
  assert(await bt("Confirm").isDisabled());
  await p.keyboard.press("Escape");
  await dialog.waitFor({ state: "hidden" });
  views.delete(p);
  await p.reload({ waitUntil: "commit" });
  await until("Pass");
  await checkPrivate();
  assert.equal(row(p).throughEventSequence, start);
  await pick(cards[1]);
  await capture(large ? "domain-choose-after-reload" : "choose-after-reload");
  await label("Confirm");
  await eventually("only the chosen face revealed to both players", () =>
    seats.every(
      (seat) =>
        actor(seat).faceDownReveals?.length &&
        board(seat).some((o) => name(o) === morph && !o.faceDown),
    ),
  );
  for (const seat of seats)
    assert.deepEqual(
      actor(seat).faceDownReveals.map((o) => o.name),
      [cards[1]],
    );
  assert(!row(q).visibleObjects.some((o) => cards.includes(name(o))));
  const life = Number(actor(p).life);
  await capture(large ? "domain-public-reveal" : "public-reveal", q);
  await resolve();
  await eventually(
    "life gain and mana activation",
    () =>
      seats.every((seat) => Number(actor(seat).life) === life + 2) &&
      offers("activate-mana-with-cost-objects").length === 1,
  );
  const action = offers("activate-mana-with-cost-objects")[0];
  assert.deepEqual(
    action.objects.map((h) => name(byHandle(p, h))),
    [morph],
  );
  assert.equal(name(byHandle(p, action.source)), altar);
  const pressCard = async (handle) => {
    await p
      .locator('[data-anchor="card:' + handle + '"] button[data-board-card]')
      .click();
  };
  const activate = async () => {
    await pressCard(action.source);
    await until("Confirm");
    assert.equal(await dialog.isVisible(), false);
    assert(await bt("Confirm").isDisabled());
    await pressCard(action.objects[0]);
    assert(await bt("Confirm").isEnabled());
  };
  await inspect(board(p).find((o) => name(o) === altar));
  await dialog.waitFor();
  assert.equal(await dialog.getByText(/— Watcher of the Roost/).count(), 0);
  await choose(/^Flip card/);
  await capture("ordinary-back");
  await choose(/^Show front/);
  await choose(/^Cancel$/);
  await dialog.waitFor({ state: "hidden" });
  const before = row(p).throughEventSequence;
  const poolBefore = actor(p).manaPool;
  assert(poolBefore.every((lot) => Number(lot.amount) === 0));
  await activate();
  await capture(large ? "domain-sacrifice" : "sacrifice");
  await label("Undo");
  assert(await bt("Confirm").isDisabled());
  await label("Cancel");
  await until("Pass");
  assert.equal(row(p).throughEventSequence, before);
  assert.deepEqual(actor(p).manaPool, poolBefore);
  await activate();
  await label("Confirm");
  await eventually("sacrifice and two colorless mana", () =>
    seats.every(
      (seat) =>
        !board(seat).some((o) => name(o) === morph) &&
        board(seat).some((o) => name(o) === altar) &&
        actor(seat).manaPool.some(
          (lot) => lot.color === "colourless" && lot.amount === "2",
        ),
    ),
  );
  await capture(large ? "domain-paid" : "paid");
  console.log(
    "PASS two-seat morph reveal, cancel, reload, life gain and mana sacrifice",
    start,
    row(p).throughEventSequence,
  );
  await concede(q);
});
