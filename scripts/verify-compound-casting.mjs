// node scripts/verify-compound-casting.mjs against local:dev with developer controls.
// Creates two local accounts and a private duel. Set SPELLWAKE_TEST_EVIDENCE for captures.
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";
import { localTable, waitForPortableArchive } from "./multiplayer-browser.mjs";
import { expectCombatRead } from "./combat-probe.mjs";

const only = process.argv[2];
assert(
  !only ||
    [
      "division",
      "aftermath",
      "kickers",
      "classification",
      "loyalty",
      "discount",
      "blocking",
      "unpaid-block",
      "combat-tax",
      "mixed-tax",
      "trample",
      "naming",
      "named-copy",
      "entry-private",
      "developer-access",
      "developer-off",
      "free-attack",
      "paid-attack",
      "distinct",
      "uneven",
    ].includes(only),
  "Run the complete duel or select one of division, aftermath, kickers, classification, loyalty, discount, blocking, unpaid-block, combat-tax, mixed-tax, trample, naming, named-copy, entry-private, developer-access, developer-off, free-attack, paid-attack, distinct or uneven.",
);

// With combat-tax --prepublish, require retention even if everyone leaves.
let closedTable;
const recoverPayments = only === "combat-tax" && process.argv.includes("--recover-payments");
if (recoverPayments) assert(process.argv.includes("--prepublish"));
const cuts = [];
const visibleCombat = (snapshot, names) => snapshot.visibleObjects
  .filter(o => names.includes(o.identity?.characteristics?.name))
  .map(o => {
    const zone = snapshot.zones.find(z => z.handle === o.zone);
    return [o.identity.characteristics.name, zone.zoneType, zone.ownerSeatId, o.tapped];
  })
  .filter(([,zone]) => ["battlefield", "graveyard"].includes(zone))
  .sort((a,b) => JSON.stringify(a).localeCompare(JSON.stringify(b)));

async function verifyPaidReplay(salt, match, players) {
  for (const [i, viewer] of players.entries()) {
    await localTable({ count: 1, prefix: "compound", returningSeat: salt + i },
      async ({ p, web, bt, eventually, capture }) => {
        const frames = new Map(), events = new Set(), errors = [];
        p.on("response", async response => {
          const path = new URL(response.url()).pathname;
          if (!/\/v1\/games\/[^/]+\/(history|replay)$/.test(path)) return;
          try {
            assert(response.ok(), path + " " + response.status());
            const { data } = await response.json();
            if (path.endsWith("/history")) {
              for (const entry of data.events) events.add(entry.eventSequence);
            } else {
              assert.deepEqual(data.request, response.request().postDataJSON());
              assert.equal(data.snapshot.viewerSeatId, viewer);
              assert.equal(data.snapshot.throughEventSequence, data.request.atEventSequence);
              frames.set(data.request.mode + ":" + data.request.atEventSequence, data.snapshot);
            }
          } catch (error) { errors.push(error); }
        });
        await p.goto(web + "/league/history/" + match, { waitUntil: "commit" });
        const slider = p.getByLabel("Replay position", { exact: true });
        await slider.waitFor({ timeout: 120000 });
        const visibility = bt("Full information");
        if (await visibility.getAttribute("aria-pressed") === "true") await visibility.click();
        await eventually("participant replay", () => errors.length ||
          [...frames.keys()].some(k => k.startsWith("historical-seat:")));
        assert.deepEqual(errors, []);
        for (const cut of cuts) {
          const index = [...events].sort((a,b) => Number(a) - Number(b)).indexOf(cut.sequence);
          assert(index >= 0, "missing payment event " + cut.sequence);
          await slider.fill(String(index));
          const key = "historical-seat:" + cut.sequence;
          await eventually(key, () => errors.length || frames.has(key));
          assert.deepEqual(errors, []);
          const frame = frames.get(key);
          const hands = frame.zones.filter(z => z.zoneType === "hand");
          assert.equal(hands.length, players.length);
          for (const zone of hands) assert.equal(Boolean(zone.objects), zone.ownerSeatId === viewer);
          assert.deepEqual(visibleCombat(frame, cut.names), cut.board);
          assert.deepEqual(frame.players.map(p => [p.seatId, p.life]).sort(), cut.life);
          const payment = frame.decisions.find(d => d.domain.kind === "attack-cost");
          if (cut.pending && i === 0) {
            const cost = payment.domain.extraCosts[0];
            assert.equal(cost.kind, cut.kind);
            assert.deepEqual(cost.candidates.map(h => frame.visibleObjects.find(o => o.handle === h)
              ?.identity?.characteristics?.name).sort(), [...cut.names].sort());
          } else assert.equal(payment, undefined);
          console.log("Replay", i, cut.kind, cut.sequence, cut.pending ? "pending" : "result");
          if (cut.pending) await capture("combat-replay-" + cut.kind + "-" + i);
        }
        assert.deepEqual(errors, []);
      });
  }
  console.log("PASS both historical seats, each payment and result, private hands");
}
await localTable({ count: 2, prefix: "compound" }, async (ctx) => {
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
  } = ctx;
  const named = (name, zone, a = p) =>
    row(a)?.visibleObjects.find(
      (o) =>
        o.identity?.characteristics?.name === name &&
        row(a).zones.find((z) => z.handle === o.zone)?.zoneType === zone,
    );
  const board = (name) => {
    const card = named(name, "battlefield");
    assert(card, "Missing permanent " + name);
    return p
      .locator(
        '[data-anchor="card:' + card.handle + '"] button[data-board-card]',
      )
      .first();
  };
  const select = async (name) => {
    await board(name).click();
    await wait(500);
  };
  const mana = () =>
    row(p)
      .players.find((s) => s.seatId === row(p).viewerSeatId)
      .manaPool.reduce((sum, entry) => sum + Number(entry.amount), 0);
  const life = () =>
    Number(row(p).players.find((s) => s.seatId === row(q).viewerSeatId).life);
  let sent;
  p.on("request", (request) => {
    if (!request.url().includes("/v1/games/") || request.method() !== "POST")
      return;
    const observe = (value) => {
      if (!value || typeof value !== "object") return;
      if (value.kind === "cast-with-resources") sent = value;
      else Object.values(value).forEach(observe);
    };
    observe(request.postDataJSON());
  });
  const price = async (option) => {
    assert(option, "Missing complete price");
    await p.locator('button[data-choice="' + option.id + '"]').click();
    await label("Confirm");
  };
  const resolve = async (captureName, verify) => {
    await until("Resolve");
    await eventually(
      "one spell on the stack",
      () => row(p)?.stack.length === 1,
    );
    verify?.(row(p).stack[0]);
    if (captureName) await capture(captureName + "-stack");
    // Automatic priority can resolve the observed spell during a screenshot.
    if (row(p).stack.length && (await has("Resolve"))) await label("Resolve");
    await eventually("spell resolved", () => row(p)?.stack.length === 0);
    await wait(750);
  };
  const permanent = async (name) => {
    await hand(name);
    await resolve();
    await eventually("permanent " + name, () => named(name, "battlefield"));
    await until("Pass");
    console.log("Resolved", name);
  };
  let phase = "lobby";
  try {
    let refused = 0, denyPeer = true, refusedSearch = false;
    const denied = new Map();
    if (only === "developer-off") {
      assert.equal(process.env.SPELLWAKE_TEST_API_PORT, "18110");
      assert.equal(process.env.SPELLWAKE_TEST_SUPABASE_PORT, "47481");
      for (const page of seats) page.on("response", response => {
        const url = new URL(response.url());
        if (url.origin !== "http://127.0.0.1:18110" ||
            !/^\/v1\/games\/[^/]+\/developer$/.test(url.pathname) ||
            response.request().method() !== "POST") return;
        denied.set(page, [...(denied.get(page) ?? []), response.status()]);
      });
    }
    if (only === "developer-access") {
      // The peer sees the response from a service without the local route.
      // The host uses the real enabled service in the same running game.
      await q.route("**/v1/games/*/developer", async route => {
        if (!denyPeer) return route.continue();
        if (route.request().postDataJSON()?.query) refusedSearch = true;
        await route.fulfill({ status: 404, body: "" });
        refused++;
      });
    }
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

    if (only === "developer-off") {
      phase = only;
      const verify = async (page, name) => {
        await eventually("developer route unavailable " + name, () => denied.has(page));
        assert(denied.get(page).every(code => code === 404));
        await until("Settings", page);
        await label("Settings", page);
        const settings = page.getByRole("dialog").filter({ hasText: "Settings" });
        await settings.getByText("Controls", { exact: true }).waitFor();
        await settings.getByRole("tabpanel", { name: "Game" }).waitFor();
        await capture("developer-off-" + name, page);
        assert.equal(await settings.getByText("Developer", { exact: true }).count(), 0);
        assert.equal(await settings.getByRole("tabpanel", { name: "Developer", includeHidden: true }).count(), 0);
        assert.equal(await settings.getByPlaceholder("Search cards").count(), 0);
        await page.keyboard.press("Escape");
        await settings.waitFor({ state: "hidden" });
        console.log("PASS real service HTTP 404, no developer tab, panel or search", name);
      };
      await verify(p, "host");
      await verify(q, "peer");
      const before = row(q).viewerSeatId;
      denied.delete(q);
      await q.reload({waitUntil:"commit"});
      await verify(q, "reload");
      assert.equal(row(q).viewerSeatId, before);
      await concede(p);
      return;
    }
    if (only === "developer-access") {
      phase = only;
      await eventually("peer's capability read denied", () => refused > 0);
      await label("Settings", q);
      const peer = q.getByRole("dialog").filter({hasText: "Settings"});
      await peer.getByText("Controls", {exact:true}).waitFor();
      await label("Settings", p);
      await click("Developer", p);
      await p.getByPlaceholder("Search cards").waitFor();
      await capture("developer-local", p);
      await capture("developer-unavailable", q);
      assert.equal(await peer.getByText("Developer", {exact:true}).count(), 0);
      assert.equal(await peer.getByRole("tabpanel", {name:"Developer"}).count(), 0);
      assert.equal(await peer.getByPlaceholder("Search cards").count(), 0);
      const peerSearch = peer.getByPlaceholder("Search cards");
      const freeLook = peer.getByRole("switch", { name: "Free-Look camera" });
      const regrant = async () => {
        denyPeer = false;
        await q.bringToFront();
        await q.evaluate(() => window.dispatchEvent(new Event("visibilitychange")));
        await peer.getByText("Developer", { exact: true }).waitFor({ timeout: 12000 });
        assert.equal(await peerSearch.count(), 0, "a grant must not reopen an old panel");
        await peer.getByText("Developer", { exact: true }).click();
        await peerSearch.waitFor();
        assert.equal(await peerSearch.inputValue(), "");
        assert.equal(await freeLook.isChecked(), false);
      };
      await regrant();
      await freeLook.check();
      assert(await freeLook.isChecked());
      denyPeer = true;
      await peerSearch.fill("Forest");
      await eventually("denied nonempty developer search", () => refusedSearch, 10000);
      await peer.getByText("Developer", { exact: true }).waitFor({ state: "detached", timeout: 5000 });
      await peer.getByRole("tabpanel", { name: "Game" }).waitFor();
      assert.equal(await peerSearch.count(), 0);
      assert(await p.getByPlaceholder("Search cards").isVisible(), "peer revocation changed host");
      await capture("developer-revoked", q);
      await regrant();
      await capture("developer-regranted", q);
      console.log("PASS peer grant, revoked search, isolated host and clean regrant without reload");
      await both(a => a.keyboard.press("Escape"));
      await peer.waitFor({state:"hidden"});
      await concede(p);
      console.log("PASS enabled host and denied peer, including tab and panel absence");
      return;
    }

    if (only === "entry-private") {
      phase = only;
      const host = "Indominus Rex, Alpha";
      const chosen = "Ornithopter";
      const kept = "Memnite";
      await develop([host, kept, chosen], { Black: 2, Green: 2, Colorless: 1 });
      const player = row(p).viewerSeatId;
      const handZone = (a) => row(a).zones.find(z => z.zoneType === "hand" && z.ownerSeatId === player);
      const initial = handZone(p).objects.length;
      await hand(host);
      await until("Resolve");
      const [spell] = row(p).stack;
      assert(spell);
      assert.equal(mana(), 0);
      await label("Resolve");
      const pending = () => row(p).decisions.find(d => d.domain.prompt?.kind === "objects");
      const matchPane = p.locator('dialog[open][data-decision-stage]');
      const card = (name) => matchPane.getByRole("button", { name, exact: true });
      const privateView = async () => {
        await eventually("private discard selection", () => !!pending());
        await eventually("both seats at same revision", () =>
          row(p).throughEventSequence === row(q).throughEventSequence);
        const prompt = pending().domain.prompt;
        assert(prompt.hidden);
        assert.equal(Number(prompt.minimum), 0);
        assert.equal(Number(prompt.maximum), prompt.candidates.length);
        for (const name of [chosen, kept]) {
          assert(prompt.candidates.includes(named(name, "hand").handle));
          assert(!named(name, "hand", q));
          await card(name).waitFor();
        }
        assert.equal(handZone(q).objects, undefined);
        assert.equal(Number(handZone(q).hiddenCount), initial - 1);
        assert(!row(q).decisions.some(d => d.domain.prompt?.kind === "objects"));
      };
      await privateView();
      const sequence = row(p).throughEventSequence;
      await capture("entry-owner");
      await capture("entry-other", q);
      await p.reload({ waitUntil: "commit" });
      await privateView();
      assert.equal(row(p).throughEventSequence, sequence);
      await card(kept).click();
      assert.equal(await card(kept).getAttribute("aria-pressed"), "true");
      await card(kept).click();
      assert.equal(await card(kept).getAttribute("aria-pressed"), "false");
      await card(chosen).click();
      await capture("entry-discard");
      await label("Confirm (1)");
      await eventually("entered and discarded", () => seats.every(a =>
        named(host, "battlefield", a) && named(chosen, "graveyard", a)));
      if (await has("Resolve")) {
        await ctx.bt("Resolve").click({ timeout: 3000 }).catch(async (err) => {
          if (await has("Resolve") && await ctx.bt("Resolve").isEnabled().catch(() => false)) throw err;
        });
      }
      await eventually("draw exactly one", () =>
        handZone(p).objects.length === initial - 1 && row(p).stack.length === 0 &&
        Number(handZone(q).hiddenCount) === initial - 1);
      for (const seat of seats) {
        const current = named(host, "battlefield", seat);
        assert(current.publicProperties.keywords.includes("flying"));
        assert.equal(Number(current.counters.find(c => c.name.toLowerCase() === "flying")?.count), 1);
      }
      assert(named(kept, "hand") && !named(kept, "hand", q));
      await capture("entry-result");
      console.log("PASS private discard, reload, deselect, flying counter, exactly one draw");
      await concede(q);
      return;
    }
    if (only === "named-copy") {
      phase = only;
      const { verifyNamedCopy } = await import("./multiplayer-named-copy.mjs");
      await verifyNamedCopy(ctx, { named, board, permanent, mana });
      await concede(q);
      return;
    }
    if (only === "naming") {
      phase = only;
      const source = "Llanowar Elves";
      const lock = "Phyrexian Revoker";
      await develop(["Fervor", source, lock], { Red: 3, Green: 1, Black: 2 });
      await permanent("Fervor");
      await permanent(source);
      const manaAbility = () => named(source, "battlefield").abilities.find(a => a.kind === "mana");
      assert(manaAbility()?.manaColor || manaAbility()?.canActivate, "haste allows tapping before the lock");
      assert.equal(mana(), 2);
      await hand(lock);
      await until("Resolve");
      await label("Resolve");
      const search = p.getByPlaceholder("Search card names");
      await search.waitFor({ timeout: 30000 });
      const domain = row(p).decisions[0].domain;
      assert.equal(domain.prompt.kind, "card-name");
      assert.equal(domain.prompt.nonlandOnly, true);
      assert(domain.prompt.suggestedName);
      assert(!domain.options);
      assert(!row(q).decisions.some(d => d.domain.prompt?.kind === "card-name"));
      await search.fill("Mountain");
      await p.getByText("Choose a nonland card.", { exact: true }).waitFor();
      const confirm = p.getByRole("button", { name: "Confirm", exact: true }).last();
      assert(await confirm.isDisabled());
      await capture("name-restricted");
      await search.fill(source);
      await eventually("exact nonland selected", () => confirm.isEnabled());
      const prompt = p.locator('dialog[open][data-decision-stage]');
      assert.equal(await prompt.locator("[data-trigger-ready]").count(), 0,
        "an as-enters choice is not a triggered ability");
      // A source without a loaded print uses the shared plain-name fallback.
      await prompt.getByText(lock, { exact: true }).or(prompt.getByRole("img", { name: lock }))
        .first().waitFor({ state: "visible", timeout: 15000 });
      await capture("name-selected");
      await confirm.click();
      await until("Pass");
      await eventually("both players see the lock", () =>
        seats.every(a => named(lock, "battlefield", a) && named(source, "battlefield", a)));
      assert.equal(mana(), 0);
      const ability = manaAbility();
      assert(!ability?.manaColor && !ability?.canActivate && !ability?.castMana?.length);
      for (const seat of seats) {
        for (const z of row(seat).zones.filter(z => z.zoneType === "hand")) {
          assert.equal(Boolean(z.objects), z.ownerSeatId === row(seat).viewerSeatId);
        }
      }
      await capture("name-locked");
      console.log("PASS named nonland, disabled land, blocked mana and both private views");
      await concede(q);
      return;
    }
    if (only === "trample") {
      phase = only;
      const { verifyTrample } = await import("./multiplayer-trample.mjs");
      await verifyTrample(ctx, named, permanent);
      await concede(q);
      return;
    }
    if (only === "mixed-tax") {
      phase = only;
      const { verifyMixedTax } = await import("./multiplayer-mixed-tax.mjs");
      await verifyMixedTax(ctx, named, permanent);
      await concede(q);
      return;
    }
    if (only === "free-attack" || only === "paid-attack") {
      phase = only;
      const paid = only === "paid-attack";
      const seeker = "Seeker of Slaanesh";
      const dragon = "Exalted Dragon";
      const goblin = "Raging Goblin";
      await develop([seeker], { Red: 4 });
      await permanent(seeker);
      if (await has("Set stop on Main 1", q)) await label("Set stop on Main 1", q);
      const yieldTurn = async (page) => {
        await page.mouse.click(400, 370);
        await page.keyboard.press("Shift+F6");
      };
      await yieldTurn(p);
      await until("Pass", q);
      if (row(q).turn.number === "1") await yieldTurn(q);
      // The source has haste. Yielding priority still leaves the decision
      // whether to attack on the first player's own turn.
      await until("Skip attacking");
      await label("Skip attacking");
      await eventually("second player main", () => row(q).turn.number === "2" &&
        row(q).turn.phase === "precombat-main" &&
        row(q).turn.prioritySeatIds.includes(row(q).viewerSeatId), 150000);
      await eventually("defending player sees turn two", () => row(p).turn.number === "2");
      await yieldTurn(p);
      if (paid) {
        await hand("Swamp", q);
        await eventually("land available to sacrifice", () => named("Swamp", "battlefield", q));
      }
      const cards = paid ? ["Fervor", dragon] : [goblin];
      await develop(cards, paid ? { Red: 3, White: 6 } : { Red: 1 }, q);
      for (const card of cards) {
        await hand(card, q);
        await until("Resolve", q);
        await label("Resolve", q);
        await eventually("resolved " + card, () => named(card, "battlefield", q));
        await until("Pass", q);
      }
      await label("Set stop on Main 2", q);
      await label("Pass", q);
      await until("All Attack", q);
      const domain = row(q).decisions[0].domain;
      assert.equal(domain.kind, "attackers");
      assert.equal(domain.choices.length, 1);
      assert.equal(Boolean(domain.requiresAttack), !paid);
      assert.equal(await has("Skip attacking", q), paid);
      await capture(only + "-choice", q);
      if (paid) {
        await label("Skip attacking", q);
      } else {
        await label("All Attack", q);
        await wait(800);
        const target = "Target " + ctx.username(0) + ", 40 life";
        if (await has(target, q)) await label(target, q);
        await until("1 Attacker", q);
        await label("1 Attacker", q);
        await until("No Blocks");
        await label("No Blocks");
      }
      await eventually("agreed attack outcome", () => {
        return seats.every(a => row(a).turn.phase === "postcombat-main" &&
          Number(row(a).players.find(player => player.seatId === row(p).viewerSeatId)?.life) === (paid ? 40 : 39) &&
          (paid ? named("Swamp", "battlefield", a) && named(dragon, "battlefield", a)?.tapped === false :
            named(goblin, "battlefield", a)?.tapped === true));
      });
      await capture(only + "-result", q);
      console.log("PASS", only, "collective requirement, skip availability and both boards");
    }
    if (only === "blocking" || only === "combat-tax" || only === "unpaid-block") {
      const unpaid = only === "unpaid-block";
      const taxes = only === "combat-tax";
      phase = "mandatory block";
      const attacker = "Goblin Fire Fiend";
      const defender = "Memnite";
      const other = "Ornithopter";
      const warrior = "Hollow Warrior";
      const dragon = "Exalted Dragon";
      const cards = unpaid ? [warrior] : taxes ? [defender, other, warrior, dragon] : [defender, other, "Silent Arbiter"];
      if (taxes) {
        await hand("Swamp");
        await eventually("first land", () => named("Swamp", "battlefield"));
      }
      await develop(cards, taxes ? { White: 10 } : { Black: 4 });
      for (const card of cards) await permanent(card);
      const main = (a, turn) =>
        row(a).turn.number === String(turn) &&
        row(a).turn.phase === "precombat-main" &&
        row(a).turn.prioritySeatIds.includes(row(a).viewerSeatId);
      if (await has("Set stop on Main 1", q))
        await label("Set stop on Main 1", q);
      const yieldTurn = async (a) => {
        await a.mouse.click(400, 370);
        await a.keyboard.press("Shift+F6");
      };
      await yieldTurn(p);
      await until("Pass", q);
      if (main(q, 1)) await yieldTurn(q);
      await eventually("attacker main", () => main(q, 2), 150000);
      await eventually(
        "defender sees turn two",
        () => row(p).turn.number === "2",
      );
      await yieldTurn(p);
      await develop([attacker], { Red: 4 }, q);
      await hand(attacker, q);
      await until("Resolve", q);
      await label("Resolve", q);
      await until("Pass", q);
      await label("Set stop on Main 2", q);
      await label("Pass", q);
      await eventually("declare attacker", () => has("All Attack", q));
      await label("All Attack", q);
      await wait(800);
      if (await has("Target " + ctx.username(0) + ", 40 life", q))
        await label("Target " + ctx.username(0) + ", 40 life", q);
      await until("1 Attacker", q);
      if (unpaid) {
        phase = "unpaid block";
        await capture("unpaid-attack", q);
        const controller = row(p).viewerSeatId;
        // Handles are scoped to one snapshot. This duel has exactly one
        // known copy, so compare its definition, printing and controller.
        const soleWarrior = a => {
          const card = named(warrior, "battlefield", a);
          assert.equal(row(a).visibleObjects.filter(o =>
            o.identity?.characteristics?.name === warrior).length, 1);
          assert.equal(card.ownerSeatId, controller);
          assert.equal(card.controllerSeatId, controller);
          assert(card.identity.definitionId);
          assert.equal(card.tapped, false);
          return [card.identity.definitionId, card.identity.printingId];
        };
        const before = soleWarrior(p);
        assert.deepEqual(soleWarrior(q), before);
        await label("1 Attacker", q);
        await eventually("no payable blocks", async () => {
          assert(!row(p).decisions.some(d => ["blockers", "attack-cost"].includes(d.domain.kind)));
          assert(!(await has("Block")));
          return seats.every(a => row(a).turn.step === "postcombat-main") &&
            row(q).turn.prioritySeatIds.includes(row(q).viewerSeatId);
        });
        for (const a of seats) {
          assert.deepEqual(soleWarrior(a), before);
          assert.equal(named(attacker, "battlefield", a).tapped, true);
          for (const u of row(a).players) assert.equal(+u.life, u.seatId === controller ? 39 : 40);
        }
        await capture("unpaid-result", p);
        console.log("PASS two seats agree on unblocked damage, no helper, no payment");
        await concede(q);
        return;
      }
      await label("1 Attacker", q);
      await until("Block");
      assert(!(await has("No Blocks")));
      assert(await ctx.bt("Block").isDisabled());
      await capture("must-block");
      const chooseBlock = async (blocker) => {
        await select(blocker);
        await expectCombatRead(p, row(p), {
          kind: "blockers",
          assignments: [{
            blocker: named(blocker, "battlefield").handle,
            attackers: [named(attacker, "battlefield").handle],
          }],
        }, () => select(attacker));
        await until("1 Blocker");
        await eventually("block declaration accepted", () => ctx.bt("1 Blocker").isEnabled());
      };
      if (taxes) {
        const helpers = [other, defender, dragon];
        const lands = ["Swamp", "Plains"];
        const recordCut = (kind, names, pending) => {
          if (!recoverPayments) return;
          const frame = row(p);
          cuts.push({kind, names, pending, sequence: frame.throughEventSequence,
            board: visibleCombat(frame, names), life: frame.players.map(p => [p.seatId, p.life]).sort()});
          console.log("Payment cut", kind, frame.throughEventSequence, pending ? "pending" : "result");
        };
        const payment = async (kind, names) => {
          await eventually(kind + " objects", () => row(p)?.decisions[0]?.domain.kind === "attack-cost");
          if (recoverPayments) {
            const original = row(p);
            recordCut(kind, names, true);
            await p.reload({waitUntil:"commit"});
            await until("Confirm");
            await eventually("reconnected payment", () => row(p) !== original &&
              row(p)?.decisions[0]?.domain.kind === "attack-cost");
            assert.deepEqual(row(p).basis, original.basis);
            assert.deepEqual(visibleCombat(row(p), names), visibleCombat(original, names));
            console.log("Reconnected before paying", kind, row(p).throughEventSequence);
          }
          const [cost] = row(p).decisions[0].domain.extraCosts;
          assert.equal(cost.kind, kind);
          assert.equal(cost.count, 1);
          const offered = cost.candidates.map(id =>
            row(p).visibleObjects.find(o => o.handle === id)?.identity.characteristics.name);
          assert.deepEqual([...offered].sort(), [...names].sort());
          await until("Confirm");
          assert(await ctx.bt("Confirm").isDisabled());
          await capture("combat-" + kind + "-choices");
          await select(offered[0]);
          await until("Undo");
          await label("Undo");
          await eventually("payment undone", () => ctx.bt("Confirm").isDisabled());
          const chosen = offered.at(-1);
          await select(chosen);
          await capture("combat-" + kind + "-picked");
          await label("Confirm");
          console.log("Submitted", kind, chosen, "instead of", offered[0]);
          return chosen;
        };
        phase = "tap to block";
        await chooseBlock(warrior);
        await label("1 Blocker");
        const tapped = await payment("tap", helpers);
        await eventually("only the chosen helper tapped", () => seats.every(a =>
          named(attacker, "graveyard", a) &&
          [warrior, other, defender, dragon].every(name =>
            named(name, "battlefield", a)?.tapped === (name === tapped))));
        recordCut("tap", helpers, false);
        await capture("combat-tap-result");
        await eventually("second main after combat", () => row(q).turn.phase === "postcombat-main");
        if (await has("Main 1 (stop set)", q)) await label("Main 1 (stop set)", q);
        const discard = (await ctx.hands(q)).length - 7;
        await yieldTurn(q);
        if (discard > 0) {
          await eventually("cleanup discard", () => row(q)?.decisions[0]?.kind === "discard");
          await until("Confirm", q);
          for (let i = 0; i < discard; i++) {
            await q.getByRole("button", { name: "Swamp", exact: true }).nth(i).click();
            await wait(400);
          }
          await label("Confirm", q);
        }
        await eventually("third turn", () => main(p, 3), 150000);
        if (await has("Pass", q)) await yieldTurn(q);
        phase = "sacrifice to attack";
        await develop(["Plains"], { White: 1 });
        await hand("Plains");
        await eventually("second land", () => named("Plains", "battlefield"));
        if (await has("Set stop on Main 2")) await label("Set stop on Main 2");
        await eventually("ready for combat", async () =>
          (await has("All Attack")) || (await has("Pass") && await ctx.bt("Pass").isEnabled()));
        if (!(await has("All Attack"))) {
          await ctx.bt("Pass").click({ timeout: 2500 }).catch(async error => {
            // Restoring an active yield can advance the phase while the
            // previous priority button is disappearing.
            if (!(await has("All Attack"))) throw error;
          });
        }
        await eventually("declare dragon", () => has("All Attack"));
        await select(dragon);
        const target = "Target " + ctx.username(1) + ", 40 life";
        if (await has(target)) await label(target);
        await until("1 Attacker");
        await label("1 Attacker");
        const sacrificed = await payment("sacrifice", lands);
        const saved = sacrificed === "Plains" ? "Swamp" : "Plains";
        await eventually("both players see the right land and damage", async () => {
          if (await has("No Blocks", q)) await label("No Blocks", q);
          return seats.every(a => !named(sacrificed, "battlefield", a) &&
            row(a).visibleObjects.some(o => o.identity?.characteristics?.name === sacrificed &&
              row(a).zones.some(z => z.handle === o.zone && z.zoneType === "graveyard" &&
                z.ownerSeatId === row(p).viewerSeatId)) &&
            named(saved, "battlefield", a) && named(dragon, "battlefield", a)?.tapped &&
            Number(row(a).players.find(u => u.seatId === row(q).viewerSeatId)?.life) === 35);
        });
        recordCut("sacrifice", lands, false);
        await capture("combat-sacrifice-result");
        console.log("PASS block and attack object choices, undo, alternate objects, two agreeing boards");
      } else {
        await chooseBlock(other);
        await capture("first-block");
        await label("Undo");
        if (await has("Undo")) await label("Undo");
        await until("Block");
        assert(!(await has("No Blocks")));
        await chooseBlock(defender);
        await capture("second-block");
        await label("1 Blocker");
        await eventually(
          "combat finished",
          () =>
            seats.every(
              (a) =>
                named(defender, "graveyard", a) &&
                named(attacker, "graveyard", a) &&
                named(other, "battlefield", a) &&
                row(a).players.every((u) => Number(u.life) === 40),
            ),
          160000,
        );
        // Wait until priority has settled before opening the concession dialog.
        await eventually(
          "second main after combat",
          () =>
            row(q).turn.step === "postcombat-main" &&
            row(q).turn.prioritySeatIds.includes(row(q).viewerSeatId),
        );
        await capture("blocked");
        console.log(
          "PASS forced block with one blocker limit, undo, changed assignment and combat deaths",
        );
      }
    }
    if (only === "loyalty") {
      phase = "granted loyalty";
      const walker = "Wrenn and Six";
      const talent = "Elspeth's Talent";
      await develop([walker], { Red: 1, Green: 1 });
      await permanent(walker);
      const loyalty = (seat) =>
        Number(
          named(walker, "battlefield", seat)?.counters.find(
            (c) => c.name.toLowerCase() === "loyalty",
          )?.count,
        );
      assert.equal(loyalty(p), 3);
      await develop([talent], { White: 4 });
      await hand(talent);
      await select(walker);
      await resolve("talent");
      await until("Pass");
      const host = named(walker, "battlefield");
      assert.deepEqual(named(talent, "battlefield").attachedTo, {
        kind: "object",
        handle: host.handle,
      });
      console.log(
        "Granted",
        host.abilities.map((a) => a.oracleText ?? a.label),
      );
      await select(walker);
      const fan = p.locator('[data-pile-index][aria-label*="Wrenn and Six"]');
      if (await fan.count())
        await fan
          .first()
          .click({ button: "right", position: { x: 35, y: 120 } });
      const dialog = p.locator("dialog[open]").last();
      await dialog.waitFor();
      await capture("grant-options");
      const grant = dialog.getByRole("button", { name: /Soldier/i });
      assert.equal(await grant.count(), 1);
      await grant.click();
      await dialog
        .getByRole("button", { name: "Confirm", exact: true })
        .click();
      await eventually(
        "one loyalty paid before resolution",
        () =>
          seats.every((seat) => loyalty(seat) === 4) && row(p).stack.length > 0,
      );
      await capture("grant-paid");
      while (row(p).stack.length || row(p).decisions.length) {
        await eventually(
          "priority or ordering decision",
          async () =>
            !row(p).stack.length ||
            row(p).decisions.length ||
            ((await has("Resolve")) && (await ctx.bt("Resolve").isEnabled())),
        );
        if (!row(p).stack.length && !row(p).decisions.length) break;
        const position = row(p).throughEventSequence;
        const [decision] = row(p).decisions;
        if (decision) {
          assert.equal(decision.kind, "timestamp-order");
          assert.equal(decision.domain.objects.length, 3);
          assert.equal(new Set(decision.domain.objects).size, 3);
          await until("Confirm");
          await capture("grant-order");
          await label("Confirm");
        } else if (row(p).throughEventSequence === position) {
          await label("Resolve");
        }
        await eventually(
          "resolution progressed",
          () => row(p).throughEventSequence !== position,
        );
      }
      await eventually("three soldiers", () =>
        seats.every(
          (seat) =>
            row(seat).visibleObjects.filter(
              (o) => o.identity.characteristics?.name === "Soldier Token",
            ).length === 3,
        ),
      );
      await until("Pass");
      assert.equal(mana(), 0);
      const spent = named(walker, "battlefield").abilities;
      assert(spent.some((a) => a.oracleText?.includes("Soldier")));
      assert(!spent.some((a) => a.canActivate || a.activation));
      await capture("grant-done");
      await select(walker);
      if (await fan.count())
        await fan
          .first()
          .click({ button: "right", position: { x: 35, y: 120 } });
      await dialog.waitFor();
      assert.equal(
        await dialog
          .getByRole("button", { name: "Confirm", exact: true })
          .count(),
        0,
      );
      await p.keyboard.press("Escape");
      console.log(
        "PASS granted loyalty, three tokens, shared once-per-turn limit",
      );
    }
    if (only === "discount") {
      phase = "discounted face-up cost";
      const source = "Fugitive Codebreaker";
      await develop(["Shock"], { Red: 1 });
      await hand("Shock");
      await p
        .locator('[data-camera-seat="' + row(q).viewerSeatId + '"]')
        .click();
      await resolve();
      await until("Pass");
      assert(named("Shock", "graveyard"));
      await develop([source], { Red: 7 });
      const dialog = p.locator("dialog[open]").last();
      await ctx.bt(source + ", in your hand").click({ button: "right" });
      await dialog.getByRole("button", { name: /^Disguise/ }).click();
      await label("Confirm");
      await resolve();
      await until("Pass");
      const offers = () =>
        row(p).actionOffers.filter((o) => o.action.kind === "turn-face-up");
      assert.equal(mana(), 4);
      assert.equal(offers().length, 0);
      await develop([], { Red: 1 });
      assert.equal(mana(), 5);
      assert.equal(offers().length, 1);
      assert(!named(source, "battlefield", q));
      await board(source).click({ button: "right" });
      await dialog.waitFor();
      await dialog.getByRole("button", { name: /Turn face up/i }).waitFor();
      console.log("Quoted price", await dialog.innerText());
      await capture("discount");
      await label("Confirm");
      await eventually(
        "turn face up and trigger",
        () =>
          mana() === 0 &&
          named(source, "battlefield", q) &&
          row(p).stack.length === 1,
      );
      await capture("discount-paid");
      await label("Resolve");
      await eventually(
        "redraw three",
        () =>
          !row(p).stack.length &&
          Number(
            row(p).players.find((u) => u.seatId === row(p).viewerSeatId)
              .handCount,
          ) === 3,
      );
      await capture("discount-done");
      console.log("PASS reduced face-up cost and redraw");
    }
    if (only === "distinct") {
      phase = "distinct targets";
      await develop(["Memnite", "Grizzly Bears"], { Green: 2 });
      await permanent("Memnite");
      await permanent("Grizzly Bears");
      await develop(["Arc Trail"], { Red: 2 });
      const starting = life();
      const first = named("Grizzly Bears", "battlefield").handle;
      await hand("Arc Trail");
      await select("Memnite");
      await label("Undo");
      await select("Grizzly Bears");
      await capture("distinct-second");
      assert.equal(row(p).stack.length, 0);
      assert.equal(mana(), 2);
      await p
        .locator('[data-camera-seat="' + row(q).viewerSeatId + '"]')
        .click();
      await resolve("distinct", (entry) => {
        assert.equal(entry.targets.length, 2);
        // Handles rotate on commit. Check the selected object's old handle
        // in the request and its new handle on the accepted stack.
        assert(JSON.stringify(sent).includes(first));
        assert.equal(
          entry.targets[0].handle,
          named("Grizzly Bears", "battlefield").handle,
        );
        assert.equal(entry.targets[1].seatId, row(q).viewerSeatId);
        assert.equal(mana(), 0);
      });
      await eventually("ordered unequal damage", () =>
        seats.every(
          (a) =>
            named("Grizzly Bears", "graveyard", a) &&
            named("Memnite", "battlefield", a) &&
            named("Arc Trail", "graveyard", a) &&
            Number(
              row(a).players.find((u) => u.seatId === row(q).viewerSeatId).life,
            ) ===
              starting - 1,
        ),
      );
      await capture("distinct-result");
      console.log("PASS distinct damage targets after undo and re-selection");
    }
    const division = async () => {
      const uneven = only === "uneven";
      phase = "division";
      console.log("Checking", phase);
      await develop(["Memnite", "Ornithopter", "Grizzly Bears"], { Green: 2 });
      for (const name of ["Memnite", "Ornithopter", "Grizzly Bears"])
        await permanent(name);
      await develop(["Magma Opus"], { Colorless: 6, Blue: 1, Red: 1 });
      const opponent = row(q).viewerSeatId;
      const initialLife = life();
      const handle = (name) => named(name, "battlefield").handle;
      const bear = handle("Grizzly Bears");
      const taps = [handle("Ornithopter"), handle("Memnite")];
      assert.equal(mana(), 8);
      await hand("Magma Opus");
      await wait(800);
      if (await has("Cast")) await label("Cast");
      await select("Grizzly Bears");
      await p.locator('[data-camera-seat="' + opponent + '"]').click();
      await wait(500);
      assert.equal(await has("Confirm"), false);
      const more = p.getByRole("button", { name: /^Increase Damage to / });
      if (uneven) {
        const creature = p.getByRole("button", {
          name: /^Increase Damage to .*Grizzly Bears/i,
        });
        await creature.click();
        await creature.click();
      } else {
        await more.nth(0).click();
        await more.nth(1).click();
      }
      await capture(uneven ? "uneven-split" : "opus-split");
      await label("Confirm");
      await select("Memnite");
      await select("Memnite");
      assert.equal(row(p).stack.length, 0);
      await label("Undo");
      await select("Ornithopter");
      await capture("opus-aim");
      await select("Memnite");
      await resolve(uneven ? "uneven" : "opus", (entry) => {
        // Allocation and recipients travel together in the service's
        // candidate order, independent of the order the player clicked.
        assert.equal(sent.targetDivision.length, 2);
        assert.deepEqual(
          new Map(
            sent.slotTargets[0].map((t, i) => [
              t.handle ?? t.seatId,
              sent.targetDivision[i],
            ]),
          ),
          new Map([
            [bear, uneven ? 3 : 2],
            [opponent, uneven ? 1 : 2],
          ]),
        );
        assert.deepEqual(
          sent.slotTargets[0].map((t) => t.handle ?? t.seatId).sort(),
          [bear, opponent].sort(),
        );
        assert.deepEqual(
          sent.slotTargets[1].map((t) => t.handle),
          taps,
        );
        assert.equal(entry.targets.length, 4);
        assert(entry.targets.some((t) => t.seatId === opponent));
        assert.equal(mana(), 0);
      });
      await eventually(
        "allocated damage, two tapped permanents and a spent spell",
        () =>
          life() === initialLife - (uneven ? 1 : 2) &&
          named("Grizzly Bears", "graveyard") &&
          named("Magma Opus", "graveyard") &&
          named("Ornithopter", "battlefield")?.tapped &&
          named("Memnite", "battlefield")?.tapped &&
          named("Elemental Token", "battlefield"),
      );
      await capture(uneven ? "uneven-result" : "opus-result");
      console.log("PASS divided damage and a separate two-permanent group");
    };

    const aftermath = async () => {
      phase = "aftermath";
      console.log("Checking", phase);
      const initialLife = life();
      if (only) {
        await develop(["Grizzly Bears"], { Green: 2 });
        await permanent("Grizzly Bears");
      }
      await develop(["Cut // Ribbons"], { Red: 2 });
      await hand("Cut // Ribbons");
      await select(only ? "Grizzly Bears" : "Elemental Token");
      await resolve();
      await develop([], { Black: 4 });
      const prices = row(p)
        .castOffers.flatMap((o) => o.costOptions ?? [])
        .filter((o) => o.face === "split-right");
      assert.deepEqual(
        prices.map((o) => o.x),
        [0, 1, 2],
      );
      await label("Your graveyard");
      await p
        .getByRole("option", { name: "Cut // Ribbons", exact: true })
        .click();
      await until("Decrease Value of X");
      assert.equal(await has("Choose how to cast"), false);
      await label("Decrease Value of X");
      await label("Decrease Value of X");
      assert(await ctx.bt("Decrease Value of X").isDisabled());
      await label("Increase Value of X");
      await label("Increase Value of X");
      assert(await ctx.bt("Increase Value of X").isDisabled());
      await capture("ribbons-choices");
      await label("Cast");
      await resolve("ribbons", (entry) => {
        assert.equal(sent.face, "split-right");
        assert.equal(sent.chosenX, "2");
        assert.equal(entry.chosenX, "2");
        assert.equal(mana(), 0);
      });
      await eventually(
        "aftermath exile and life loss",
        () => named("Cut // Ribbons", "exile") && life() === initialLife - 2,
      );
      await capture("ribbons-result");
      console.log("PASS right face X = 2 from the graveyard");
    };

    const kickers = async () => {
      phase = "kickers";
      console.log("Checking", phase);
      await develop(
        only
          ? ["Ornithopter", "Chorus of the Conclave"]
          : ["Chorus of the Conclave"],
        { White: 4, Green: 4 },
      );
      if (only) await permanent("Ornithopter");
      await permanent("Chorus of the Conclave");
      await develop(["Thornscape Battlemage"], { Red: 1, White: 1, Green: 4 });
      const source = named("Thornscape Battlemage", "hand").handle;
      const options = row(p).castOffers.find(
        (o) => o.source === source,
      ).costOptions;
      for (let mask = 0; mask < 4; mask++) {
        for (const n of [0, 1])
          assert(
            options.some(
              (o) =>
                (o.additional ?? []).reduce(
                  (m, item) => m | (1 << item.index),
                  0,
                ) === mask && (o.intent?.counterMana ?? 0) === n,
            ),
            "Missing kicker/counter combination",
          );
      }
      await hand("Thornscape Battlemage");
      await until("Confirm");
      await capture("kicker-prices");
      await price(options.find((o) => o.additional?.length === 2 && !o.intent));
      await label("Increase Extra");
      await label("Undo");
      await label("Increase Extra");
      await capture("kicker-extra");
      await label("Cast");
      await resolve("kicker", () => {
        assert.deepEqual(sent.additional, [
          { index: 0, times: "1" },
          { index: 1, times: "1" },
        ]);
        assert.equal(sent.intent.counterMana, 1);
        assert.equal(mana(), 0);
      });
      await eventually("two enter triggers", () =>
        row(p).decisions.some(
          (d) => d.kind === "order-triggers" && d.domain.objects.length === 2,
        ),
      );
      const mage = named("Thornscape Battlemage", "battlefield");
      assert.equal(mage.publicProperties.power, "3");
      assert.equal(mage.publicProperties.toughness, "3");
      await capture("kicker-triggers");
      console.log("PASS both kickers, one counter and two enter triggers");
    };
    if (only === "classification") {
      phase = "classification";
      const spell = "Khorvath's Fury";
      const handSize = (page) =>
        row(page).zones.find(
          (zone) =>
            zone.zoneType === "hand" &&
            zone.ownerSeatId === row(page).viewerSeatId,
        ).objects.length;
      const ownCards = handSize(p);
      const opposingCards = handSize(q);
      const before = life();
      assert(ownCards > 0 && opposingCards > 0);
      await develop([spell], { Red: 5 });
      await hand(spell);
      await until("Resolve");
      await label("Resolve");
      const seen = new Set();
      for (let i = 0; i < seats.length; i++) {
        const subject = () =>
          row(p).decisions[0]?.domain.prompt?.perPlayerSeatId;
        await eventually(
          "next player classification",
          () => subject() && !seen.has(subject()),
        );
        const id = subject();
        const choice = id === row(p).viewerSeatId ? "Friend" : "Foe";
        seen.add(id);
        assert.equal(handSize(p), ownCards);
        assert.equal(handSize(q), opposingCards);
        assert.equal(life(), before);
        await p.getByRole("button", { name: choice, exact: true }).click();
        await capture("classify-" + i);
        await label("Confirm");
      }
      assert.deepEqual(
        seen,
        new Set(seats.map((page) => row(page).viewerSeatId)),
      );
      await eventually(
        "friend redraw and foe damage",
        () =>
          !row(p).decisions.length &&
          !row(p).stack.length &&
          handSize(p) === ownCards + 1 &&
          handSize(q) === opposingCards &&
          life() === before - opposingCards &&
          mana() === 0 &&
          seats.every((page) =>
            row(page).players.some(
              (player) =>
                player.seatId === row(q).viewerSeatId &&
                Number(player.life) === before - opposingCards,
            ),
          ),
      );
      await capture("classified");
      console.log(
        "PASS classifications before effects, friend drew",
        ownCards + 1,
        "foe lost",
        opposingCards,
      );
    }
    for (const [name, run] of Object.entries({
      division,
      aftermath,
      kickers,
    })) {
      if (!only || only === name || (only === "uneven" && name === "division"))
        await run();
    }
    if (process.argv.includes("--prepublish")) {
      const basis = row(p).basis;
      const match = new URL(p.url()).searchParams.get("match");
      const players = seats.map(a => row(a).viewerSeatId);
      const concession = q.waitForResponse((r) =>
        r.url().endsWith("/v1/games/" + basis.gameId + "/commands") &&
        r.request().method() === "POST" &&
        r.request().postDataJSON()?.action?.kind === "concede",
      ).then((r) => r.status(), () => null);
      let replayRequests = 0;
      for (const page of seats) {
        page.on("request", (r) => {
          if (/\/v1\/games\/[^/]+\/(history|replay)\b/.test(r.url())) replayRequests++;
        });
      }
      closedTable = async () => {
        const status = await concession;
        console.log("Concession status", status);
        assert.equal(status, 202);
        assert.equal(replayRequests, 0);
        await waitForPortableArchive(basis, eventually);
        if (recoverPayments) await verifyPaidReplay(ctx.salt, match, players);
        console.log("PASS archived after both players left, no history or replay request");
      };
    }
    await concede(q);
  } catch (error) {
    console.error(
      "Stopped at",
      phase,
      (await p.locator("body").innerText()).slice(-650),
    );
    const state = row(p);
    if (state) {
      console.log(
        "Position",
        state.players.map((s) => [s.life, s.manaPool]),
        state.visibleObjects.flatMap((o) => {
          const zone = state.zones.find((z) => z.handle === o.zone)?.zoneType;
          const name = o.identity?.characteristics?.name;
          return name && name !== "Swamp" ? [[zone, name, o.tapped]] : [];
        }),
        state.decisions?.map((d) => d.kind),
        state.stack?.length,
      );
    }
    await capture(phase + "-failure").catch(() => {});
    throw error;
  }
});

await closedTable?.();
