// Two-Headed Giant. Shared attack limits and limits on individual defenders.
import assert from "node:assert/strict";
import { waitForPortableArchive } from "./multiplayer-browser.mjs";
import { expectCombatRead } from "./combat-probe.mjs";

export async function verifyTeamAttack(ctx, {
  tie, mate, enemy, id, seq, settled, player, ownTeam, check, refresh, archive
}) {
  const {p, seats, username, row, bt, until, label, hand, has, capture, develop, eventually, concede} = ctx;
  const allies = [p, mate];
  const creature = "Juggernaut";
  const two = tie === "--two-places";
  const partial = tie === "--partial-limit";
  const menace = tie === "--team-menace";
  const companion = tie === "--team-companion";
  const required = tie === "--team-required";
  const limit = tie === "--team-block-limit";
  const helper = tie === "--team-helper";
  const conflict = tie === "--team-conflict";
  const joint = helper || conflict;
  const teamBlocks = menace || limit || companion || required || joint;
  const walker = "Phyrexian Walker", raider = "Goblin Raider";
  const noSpare = tie === "--no-spare";
  const paid = noSpare || tie === "--paid-team";
  const warrior = "Hollow Warrior", spare = "Ornithopter";
  const bothAttack = two || partial;
  const first = bothAttack || tie === "--first-attacks";
  const branch = partial ? "partial" : two ? "remaining" : first ? "first" : "defer";
  const other = "Bloodrock Cyclops";
  const defenders = seats.filter(a => !allies.includes(a));
  const open = defenders.find(a => a !== enemy);
  const finalLife = 60 - (bothAttack ? 2 : 1) * 5 - (partial ? 3 : 0);
  const permanent = (o, controller, name) => o.visibleObjects.find(card =>
    card.identity?.characteristics?.name === name && card.controllerSeatId === controller &&
    o.zones.find(z => z.handle === card.zone)?.zoneType === "battlefield");
  const stop = async (a, phase) => {
    const text = "Set stop on " + phase;
    if (await has(text, a)) await label(text, a);
  };
  // A temporary stop can clear when both heads yield. The declaration
  // itself must already have been checked at the same cut on all screens.
  const releaseBlockStop = async page => {
    const stop = bt("Declare Blockers (stop set)", page);
    const left = () => row(page).turn.step !== "declare-blockers";
    if (!left()) {
      try {
        await stop.click({timeout: 2500});
      } catch (error) {
        if (!left()) throw error;
      }
    }
    console.log("Verified declaration, releasing stop", seq(page), row(page).turn.step);
  };
  const cast = async (a, cards, red, team) => {
    await develop(cards, { Red: red }, a);
    for (const name of cards) {
      await until(name + ", in your hand", a);
      await hand(name, a);
      const responded = new Set();
      await eventually("resolve " + name, async () => {
        if (permanent(row(a), id(a), name)) return true;
        for (const page of team) {
          const o = row(page);
          if (!o.stack.length || !o.turn.prioritySeatIds.includes(id(page))) continue;
          const key = id(page) + "/" + seq(page);
          if (responded.has(key)) continue;
          const button = await has("Resolve", page) ? "Resolve" : "Pass";
          if (await has(button, page) && await bt(button, page).isEnabled({ timeout: 500 }).catch(() => false)) {
            responded.add(key);
            await bt(button, page).click({timeout: 2000}).catch(async err => {
              if (seq(page) === Number(key.split("/")[1])) throw err;
            });
          }
        }
        return false;
      });
      await settled(page => permanent(row(page), id(a), name));
      console.log("Resolved", name, seats.indexOf(a));
    }
  };
  if (partial || teamBlocks) {
    assert(defenders.includes(enemy));
    assert.deepEqual(new Set(row(p).turn.activeSeatIds), new Set(defenders.map(id)));
    await stop(p, "Main 1");
    // Yield through the opposing turn while keeping our own main stop armed.
    await p.keyboard.press("Shift+F6");
    if (teamBlocks) {
      for (const page of defenders) {
        const cards = joint ? [walker, warrior, ...(helper ? [raider] : [])] :
          [walker, companion ? "Mogg Flunkies" : "Ornithopter"];
        if (limit && page === enemy) cards.unshift("Caverns of Despair");
        await cast(page, cards, helper ? 6 : 4, defenders);
      }
    } else await cast(enemy, ["Crawlspace"], 3, defenders);
    for (const page of defenders) {
      const handSize = () => row(page).zones.find(z =>
        z.zoneType === "hand" && z.ownerSeatId === id(page)).objects.length;
      if (handSize() > 7) {
        await hand("Swamp", page);
        await eventually("no cleanup discard", () => handSize() === 7);
      }
    }
    for (const page of defenders) await page.keyboard.press("Shift+F6");
    await settled(page => row(page).turn.step === "precombat-main" &&
      row(page).turn.activeSeatIds.includes(id(p)));
    await label("Main 1 (stop set)", p);
    await capture("partial-defender", enemy);
  }
  await stop(p, "Main 2");
  await stop(mate, "Main 2");
  const order = row(p).turn.activeSeatIds.map(seat => allies.find(page => id(page) === seat));
  assert.deepEqual(new Set(order.map(id)), new Set(allies.map(id)));
  // giant --team-block-limit --prepublish --long-archive. Use the developer panel to
  // extend history while holding the active main.
  // The pool drains before combat and no permanent or restriction is added.
  if (process.argv.includes("--long-archive")) {
    assert(limit && process.argv.includes("--prepublish"));
    const viewer = order[0];
    const start = seq(viewer);
    for (let i = 1; i <= 30; i++) {
      await develop([], { Colorless: 1 }, viewer);
      assert.equal(row(viewer).turn.step, "precombat-main");
      assert(seq(viewer) >= start + i);
    }
    console.log("PASS team archive setup", start, seq(viewer));
  }
  const attackNames = joint ? ["Goblin Trailblazer", "Goblin Fire Fiend"] :
    required ? ["Goblin Fire Fiend", "Fear of Being Hunted"] :
    [menace ? "Goblin Trailblazer" : "Goblin Piker", "Raging Goblin"];
  if (teamBlocks) {
    await cast(order[0], required ? attackNames : ["Fervor", ...attackNames], required ? 7 : joint ? 9 : 6, allies);
  } else for (const page of partial || paid ? order : allies) {
    if (paid) {
      await cast(page, noSpare && page === order[0] ? ["Fervor", warrior] :
        ["Fervor", warrior, spare], 7, allies);
    } else if (partial) {
      const second = page === order[1];
      await cast(page, second ? ["Fervor", creature, other] : ["Fervor", creature],
        second ? 10 : 7, allies);
    } else if (page === p) {
      await cast(page, ["Fervor", creature, two ? "Caverns of Despair" : "Silent Arbiter"], 11, allies);
    } else {
      await cast(page, two ? ["Fervor", creature, other] : ["Fervor", creature], two ? 10 : 7, allies);
    }
  }
  const passers = new Set();
  await eventually("first teammate declaration", async () => {
    if (allies.some(a => row(a).decisions[0]?.domain.kind === "attackers")) return true;
    for (const a of allies) {
      const key = id(a) + "/" + seq(a);
      if (!passers.has(key) && row(a).turn.prioritySeatIds.includes(id(a)) &&
          await has("Pass", a) && await bt("Pass", a).isEnabled({ timeout: 500 }).catch(() => false)) {
        passers.add(key);
        // Auto-pass may win the race once the partner passes. Ignore
        // only a vanished control on an already superseded revision.
        try {
          await bt("Pass", a).click({timeout: 2000});
        } catch (error) {
          if (error.name !== "TimeoutError" || key === id(a) + "/" + seq(a)) throw error;
        }
      }
    }
    return false;
  });
  const a = allies.find(page => row(page).decisions[0]?.domain.kind === "attackers");
  const b = allies.find(page => page !== a);
  if (two) assert(a === p, "the first seat stages one attacker");
  if (partial) assert(a === order[0], "active seat order determines the first attacker");
  const chosen = first ? a : b;
  const checks = [];
  if (teamBlocks) {
    const secondAttacker = attackNames[1];
    const firstBlocker = companion ? "Mogg Flunkies" : "Phyrexian Walker";
    const select = async (page, owner, name) => {
      const card = permanent(row(page), id(owner), name);
      assert(card, name);
      await page.locator('[data-anchor="card:' + card.handle + '"] button[data-board-card]').first().click();
    };
    const destination = "Target " + username(seats.indexOf(enemy)) + ", Team " +
      String.fromCharCode(65 + player(enemy).teamId) + " \u00b7 Shared life, 60 life";
    await until("Skip attacking", a);
    await label("All Attack", a);
    await until(destination, a);
    await expectCombatRead(a, row(a), {
      kind: "attackers",
      assignments: row(a).decisions[0].domain.choices.map(({ attacker }) => ({
        attacker, defender: { kind: "seat", seatId: id(enemy) },
      })),
    }, () => label(destination, a));
    await until("2 Attackers", a);
    await label("2 Attackers", a);
    await eventually("first blocking teammate", () =>
      defenders.some(page => row(page)?.decisions[0]?.domain.kind === "blockers"));
    const head = defenders.find(page => row(page)?.decisions[0]?.domain.kind === "blockers");
    const partner = defenders.find(page => page !== head);
    const cut = async (page, second) => {
      await eventually("block decision", () => row(page)?.decisions[0]?.domain.kind === "blockers");
      const at = seq(page), actor = id(page);
      await settled(page => seq(page) === at);
      const verify = (o, _, full) => {
        if (!full) check(o, 60, 60);
        if (o.viewerSeatId !== actor) return assert.equal(o.decisions.length, 0);
        const d = o.decisions[0].domain;
        assert.equal(d.kind, "blockers");
        assert.equal(o.combat?.attackers?.length, 2);
        assert.equal(d.choices.length, 2);
        assert.equal(Boolean(d.requiresBlock), !limit && !conflict && second);
        if (second && !limit && !conflict) {
          assert.equal(d.stagedPlan?.length, required || helper ? 2 : 1);
          for (const assignment of d.stagedPlan) {
            assert(d.choices.some(choice => choice.blocker === assignment.blocker &&
              assignment.attackers.every(target => choice.attackers.includes(target))));
          }
          if (required || helper) assert.deepEqual(new Set(d.stagedPlan.flatMap(row => row.attackers)),
            new Set(attackNames.map(name => permanent(o, id(a), name).handle)));
        }
        assert.deepEqual(d.stagedAttackers ?? [], (menace || helper) && second ?
          [permanent(o, id(a), attackNames[0]).handle] : []);
        if (limit) assert.equal(d.maxBlockers, second ? 1 : 2);
      };
      for (const seat of seats) verify(row(seat));
      if (second) {
        await refresh(page);
        verify(row(page));
      }
      checks.push([at, verify]);
      console.log("PASS block offer", tie, at, seats.indexOf(page));
      // Seat focus can leave an attacking permanent off camera. Use the
      // same overview toggle a player uses to connect opposing cards.
      if (await has("View the whole table", page)) {
        await label("View the whole table", page);
        await page.waitForTimeout(1100);
      }
    };
    await cut(head, false);
    await until("No Blocks", head);
    if (!required) {
      await select(head, head, firstBlocker);
      if (joint) {
        const at = seq(head);
        const link = (target, allowed) => expectCombatRead(head, row(head), {
          kind: "blockers",
          assignments: [{
            blocker: permanent(row(head), id(head), walker).handle,
            attackers: [permanent(row(head), id(a), target).handle],
          }],
        }, () => select(head, a, target), allowed);
        await link(attackNames[0], helper);
        if (conflict) {
          await head.getByText("Adjust blockers", { exact: true }).waitFor();
          assert(await bt("1 Blocker", head).isDisabled());
          assert.equal(seq(head), at);
          await capture("block-no-helper", head);
          await label("Undo", head);
          await link(secondAttacker, true);
        }
      } else await select(head, a, attackNames[0]);
      await until("1 Blocker", head);
      await eventually("first blocking seat approval", () => bt("1 Blocker", head).isEnabled());
    }
    await capture("block-first", head);
    await label(required ? "No Blocks" : "1 Blocker", head);
    await cut(partner, true);
    await stop(partner, "Declare Blockers");
    if (joint) {
      await jointBlocks(head, partner, select);
      return finish();
    }
    if (!limit) assert(!(await has("No Blocks", partner)));
    if (!companion) {
      await select(partner, partner, "Ornithopter");
      await select(partner, a, secondAttacker);
    }
    if (menace) {
      assert(!(await has("No Blocks", partner)));
      assert(!(await has("1 Blocker", partner) && await bt("1 Blocker", partner).isEnabled()));
      await capture("block-unfinished", partner);
      await select(partner, partner, "Ornithopter");
    }
    await select(partner, partner, "Phyrexian Walker");
    const assignment = (name, target) => ({
      blocker: permanent(row(partner), id(partner), name).handle,
      attackers: [permanent(row(partner), id(a), target).handle],
    });
    const checkWalker = (target, legal) => expectCombatRead(partner, row(partner), {
      kind: "blockers",
      assignments: [
        ...(required ? [assignment("Ornithopter", secondAttacker)] : []),
        assignment("Phyrexian Walker", target),
      ],
    }, () => select(partner, a, target), legal);
    if (required) {
      // Two legal links alone do not fulfill both attackers' requirements.
      const before = seq(partner);
      await checkWalker(secondAttacker, false);
      await partner.getByText("Adjust blockers", {exact: true}).waitFor();
      assert(await bt("2 Blockers", partner).isDisabled());
      assert.equal(seq(partner), before);
      await capture("block-adjust", partner);
      await label("Undo", partner);
      await until("1 Blocker", partner);
    }
    await checkWalker(menace || required ? attackNames[0] : secondAttacker, true);
    const confirm = required ? "2 Blockers" : "1 Blocker";
    await until(confirm, partner);
    await eventually("block declaration accepted", () => bt(confirm, partner).isEnabled());
    await capture("block-second", partner);
    await label(confirm, partner);
    await until("Pass", partner);
    const at = seq(partner);
    await settled(page => seq(page) === at);
    const verify = (o, _, full) => {
      if (!full) check(o, 60, 60);
      assert.equal(o.combat?.blockers?.length, 2);
      const links = required ? [[partner, "Phyrexian Walker"], [partner, "Ornithopter"]] :
        [[head, firstBlocker], [partner, "Phyrexian Walker"]];
      for (const [i, [page, name]] of links.entries()) {
        const blocker = permanent(o, id(page), name);
        const assignment = o.combat.blockers.find(link => link.blocker === blocker.handle);
        assert.deepEqual(assignment?.attackers, [permanent(o, id(a), attackNames[menace ? 0 : i]).handle]);
      }
    };
    for (const seat of seats) verify(row(seat));
    checks.push([at, verify]);
    await capture("block-declared", partner);
    await releaseBlockStop(partner);
    const result = (o, _, full) => {
      const life = menace ? 59 : 60;
      if (!full) check(o, 60, life);
      for (const u of o.players) assert.equal(+u.life, u.teamId === ownTeam ? 60 : life);
      for (const page of defenders) assert(permanent(o, id(page), "Phyrexian Walker"));
      if (required) assert(!permanent(o, id(partner), "Ornithopter"));
      if (companion) {
        assert(permanent(o, id(head), firstBlocker));
        assert(!permanent(o, id(a), attackNames[0]));
      }
      for (const name of attackNames.slice(companion ? 1 : 0)) assert(permanent(o, id(a), name).tapped);
    };
    await finishTeamDamage();
    for (const seat of seats) result(row(seat));
    checks.push([seq(), result]);
    await capture("block-result", a);
    console.log("PASS paired blocks, exact assignments and damage", tie, at, seq());
    return finish();
  }
  if (paid) {
    const payers = noSpare ? order.slice(1) : order;
    const prefix = noSpare ? "no-spare" : "paid-team";
    assert(a === payers[0], "a Warrior without its own helper cannot attack");
    const choose = async (page, name) => {
      const handle = permanent(row(page), id(page), name).handle;
      await page.locator('[data-anchor="card:' + handle + '"] button[data-board-card]').first().click();
    };
    const record = async (page, kind, tag, verify) => {
      await eventually(tag, () => row(page)?.decisions[0]?.domain.kind === kind);
      const at = seq(page), actor = id(page);
      await settled(x => seq(x) === at);
      const view = (o, _, full) => {
        if (!full) check(o, 60, 60);
        if (o.viewerSeatId === actor) {
          const d = o.decisions[0].domain;
          assert.equal(d.kind, kind);
          verify(o, d, actor);
        } else assert.equal(o.decisions.length, 0);
      };
      for (const x of seats) view(row(x));
      checks.push([at, view]);
      console.log("PASS", tag, seats.indexOf(page), at);
    };
    const tapped = (o, done) => {
      for (const page of order) {
        const seat = id(page);
        assert.equal(permanent(o, seat, warrior).tapped, done && payers.includes(page));
        if (payers.includes(page)) assert.equal(permanent(o, seat, spare).tapped, done);
        else assert.equal(permanent(o, seat, spare), undefined);
      }
    };
    const declare = async () => {
      for (const [i, page] of payers.entries()) {
        await record(page, "attackers", prefix + "-offer-" + i, (o, d, actor) => {
          tapped(o, false);
          assert(!d.requiresAttack);
          const offer = d.choices.find(c => c.attacker === permanent(o, actor, warrior).handle);
          assert.deepEqual(offer.prices.map(r => r.defender.seatId).sort(), defenders.map(id).sort());
          for (const r of offer.prices) assert.deepEqual(r.extraCosts, [{ kind: "tap", count: 1 }]);
        });
        await until("Skip attacking", page);
        await choose(page, warrior);
        const target = "Target " + username(seats.indexOf(defenders[i])) + ", Team " +
          String.fromCharCode(65 + player(enemy).teamId) + " \u00b7 Shared life, 60 life";
        await until(target, page);
        await label(target, page);
        await until("1 Attacker", page);
        await label("1 Attacker", page);
      }
    };
    const pay = async (page, cancel) => {
      const tag = prefix + (cancel ? "-restart" : "-payment-") + seats.indexOf(page);
      const verify = (o, d, actor) => {
        assert.equal(d.generic, "0");
        assert.equal(d.whitePhyrexian, "0");
        assert.deepEqual(d.extraCosts, [
          { kind: "tap", count: 1, candidates: [permanent(o, actor, spare).handle] },
        ]);
      };
      await record(page, "attack-cost", tag, verify);
      if (cancel || noSpare) {
        await refresh(page);
        verify(row(page), row(page).decisions[0].domain, id(page));
      }
      await until("Confirm", page);
      assert(await bt("Confirm", page).isDisabled());
      await choose(page, spare);
      await until("Undo", page);
      assert(await bt("Confirm", page).isEnabled());
      await label("Undo", page);
      await until("Cancel", page);
      assert(await bt("Confirm", page).isDisabled());
      if (cancel) {
        await capture(tag, page);
        await label("Cancel", page);
      } else {
        await choose(page, spare);
        await until("Undo", page);
        await capture(tag, page);
        await label("Confirm", page);
      }
    };
    const power = Number(permanent(row(p), id(a), warrior).publicProperties.power);
    assert(Number.isSafeInteger(power) && power > 0);
    const life = 60 - payers.length * power;
    if (!noSpare) {
      await declare();
      await pay(a, false);
      await pay(b, true);
      await settled(x => !permanent(row(x), id(a), warrior).tapped &&
        row(a).decisions[0]?.domain.kind === "attackers");
      for (const x of seats) tapped(row(x), false);
      await capture(prefix + "-restored", a);
    }
    await declare();
    for (const page of payers) await pay(page, false);
    await settled(x => Number(player(x, enemy).life) === life && row(x).turn.step === "postcombat-main");
    const result = (o, _, full) => {
      if (!full) check(o, 60, life);
      for (const u of o.players) assert.equal(+u.life, u.teamId === ownTeam ? 60 : life);
      tapped(o, true);
    };
    for (const x of seats) result(row(x));
    checks.push([seq(), result]);
    await capture(prefix + "-hit", a);
    console.log("PASS exact paid Warriors, helpers and team life", life, tie);
    return finish();
  }
  for (const [index, page] of [a,b].entries()) {
    await eventually("acting seat", () => row(page)?.decisions[0]?.domain.kind === "attackers");
    const at = seq(page);
    await settled(x => seq(x) === at);
    const seatId = id(page);
    const mandatory = partial || (index === 1 && (two || !first));
    const used = index === 1 && first && !bothAttack;
    const attacking = bothAttack || page === chosen;
    const verify = o => {
      if (o.viewerSeatId !== seatId) {
        assert.equal(o.decisions.length, 0);
        return;
      }
      const d = o.decisions[0].domain;
      assert.equal(d.kind, "attackers");
      assert.equal(Boolean(d.singleAttacker), !bothAttack);
      if (two) {
        assert.equal(d.maxAttackers, 2 - index);
        assert.equal(d.choices.length, index + 1);
      }
      if (partial) {
        assert.equal(d.maxAttackers, undefined);
        assert.deepEqual(d.attackLimits, [
          { defender: { kind: "seat", seatId: id(enemy) }, maximum: 2 - index },
        ]);
        assert.equal(d.choices.length, index + 1);
        for (const choice of d.choices) {
          assert.deepEqual(choice.defenders.map(t => t.seatId).sort(), defenders.map(id).sort());
        }
        assert.equal(Boolean(d.allowRestart), index === 1);
      }
      assert.equal(Boolean(d.requiresAttack), mandatory);
      assert.equal(d.required.length, mandatory && !bothAttack ? 1 : 0);
      assert.equal(d.choices.length === 0, used);
      if (!used) assert(d.choices.some(c => c.attacker === permanent(o, seatId, creature).handle));
    };
    for (const s of seats) verify(row(s));
    checks.push([at, async (o, _, full) => {
      verify(o);
      if (!full) check(o, 60, 60);
      else for (const viewer of o.players) assert.equal(+viewer.life, 60);
    }]);
    if (index === 1) {
      await refresh(page);
      verify(row(page));
      if (partial) await label("Set stop on Declare Attackers", a);
    }
    await until(mandatory ? (two ? "Attack" : "All Attack") : "Skip attacking", page);
    if (mandatory && two) {
      assert(!(await has("All Attack", page)));
      assert(!(await bt("Attack", page).isEnabled()));
    }
    assert.equal(await has("Skip attacking", page), !mandatory);
    await capture(branch + "-" + index, page);
    if (attacking) {
      const select = async name => {
        const card = permanent(row(page), seatId, name);
        await page.locator('[data-anchor="card:' + card.handle + '"] button[data-board-card]').first().click();
      };
      const letter = String.fromCharCode(65 + player(enemy).teamId);
      const target = who => "Target " + username(seats.indexOf(who)) + ", Team " +
        letter + " \u00b7 Shared life, 60 life";
      const destinations = async expected => {
        await until(target(open), page);
        const offered = await page.locator('button[data-camera-seat][aria-label^="Target "]')
          .evaluateAll(nodes => nodes.map(node => node.getAttribute("data-camera-seat")));
        assert.deepEqual(offered.sort(), expected.map(id).sort());
      };
      const split = partial && index === 1;
      if (split) {
        await label("All Attack", page);
        await destinations([open]);
        await capture("partial-pair", page);
        // Remove just the Cyclops. One creature can still attack Crawlspace.
        await select(other);
      } else await select(creature);
      if (partial) await destinations(defenders);
      await label(target(enemy), page);
      await until("1 Attacker", page);
      if (two && index === 1) await capture("remaining-picked", page);
      if (split) {
        await select(other);
        await destinations([open]);
        await capture("partial-last", page);
        await label(target(open), page);
        await until("2 Attackers", page);
        await capture("partial-split", page);
      }
      await label(split ? "2 Attackers" : "1 Attacker", page);
    } else await label("Skip attacking", page);
    console.log("Declared", index, at, attacking ? "attack" : "skip");
  }
  if (partial) {
    await until("Pass", a);
    const at = seq(a);
    await settled(page => seq(page) === at);
    const verifyAssignments = o => {
      assert.equal(o.combat?.attackers?.length, 3);
      for (const [page, name, destination] of [[a, creature, enemy], [b, creature, enemy], [b, other, open]]) {
        const card = permanent(o, id(page), name);
        const attack = o.combat.attackers.find(entry => entry.attacker === card.handle);
        assert.deepEqual(attack?.defender, { kind: "seat", seatId: id(destination) });
        assert.equal(card.tapped, true);
      }
      for (const u of o.players) assert.equal(+u.life, 60);
    };
    for (const page of seats) {
      verifyAssignments(row(page));
      check(row(page), 60, 60);
    }
    checks.push([at, async (o, _, full) => {
      verifyAssignments(o);
      if (!full) check(o, 60, 60);
    }]);
    await capture("partial-declared", a);
    await label("Declare Attackers (stop set)", a);
    console.log("PASS two attackers at Crawlspace and one at its teammate", at);
  }
  await settled(a => Number(player(a, enemy).life) === finalLife);
  await settled(a => row(a).turn.step === "postcombat-main");
  const chosenId = id(chosen);
  const pair = allies.map(id);
  const verifyHit = o => {
    for (const viewer of o.players) {
      assert.equal(+viewer.life, viewer.teamId === ownTeam ? 60 : finalLife);
    }
    for (const controller of pair) {
      assert.equal(permanent(o, controller, creature).tapped, bothAttack || controller === chosenId);
    }
    if (two) assert.equal(permanent(o, id(mate), other).tapped, false);
    if (partial) assert.equal(permanent(o, id(b), other).tapped, true);
  };
  for (const a of seats) { verifyHit(row(a)); check(row(a), 60, finalLife); }
  checks.push([seq(), async (o, _, full) => {
    verifyHit(o);
    if (!full) check(o, 60, finalLife);
  }]);
  await capture(branch + "-hit");
  console.log("PASS four seats agree on attackers and damage", 60 - finalLife, tie);
  return finish();

  async function jointBlocks(head, partner, select) {
    const [group, forced] = attackNames;
    if (conflict) {
      await until("No Blocks", partner);
      await label("No Blocks", partner);
    } else {
      assert(!(await has("No Blocks", partner)));
      await select(partner, partner, walker);
      await select(partner, a, forced);
      await select(partner, partner, warrior);
      await expectCombatRead(partner, row(partner), {
        kind: "blockers",
        assignments: [[walker, forced], [warrior, group]].map(([name, target]) => ({
          blocker: permanent(row(partner), id(partner), name).handle,
          attackers: [permanent(row(partner), id(a), target).handle],
        })),
      }, () => select(partner, a, group));
      await eventually("both blocks and payment are legal", async () =>
        await has("2 Blockers", partner) && await bt("2 Blockers", partner).isEnabled());
      await capture("block-joint", partner);
      await label("2 Blockers", partner);
      await until("Confirm", partner);
      const at = seq(partner);
      await settled(page => seq(page) === at);
      const payment = (o, _, full) => {
        if (!full) check(o, 60, 60);
        if (o.viewerSeatId !== id(partner)) return assert.equal(o.decisions.length, 0);
        const d = o.decisions[0].domain;
        assert.equal(d.kind, "attack-cost");
        assert.deepEqual(d.extraCosts, [{
          kind: "tap", count: 1, candidates: [permanent(o, id(partner), raider).handle],
        }]);
        assert.equal(permanent(o, id(partner), raider).tapped, false);
      };
      for (const seat of seats) payment(row(seat));
      checks.push([at, payment]);
      await refresh(partner);
      payment(row(partner));
      await until("Confirm", partner);
      assert(await bt("Confirm", partner).isDisabled());
      await select(partner, partner, raider);
      await until("Undo", partner);
      await label("Undo", partner);
      await eventually("block payment undone", () => bt("Confirm", partner).isDisabled());
      await select(partner, partner, raider);
      await capture("block-pay-helper", partner);
      await label("Confirm", partner);
    }
    await until("Pass", partner);
    const declaredAt = seq(partner);
    await settled(page => seq(page) === declaredAt);
    const checkPayments = o => {
      for (const seat of [head, partner]) {
        for (const name of [walker, warrior]) assert.equal(permanent(o, id(seat), name).tapped, false);
        if (helper) assert.equal(permanent(o, id(seat), raider).tapped, seat === partner);
      }
    };
    const declared = (o, _, full) => {
      if (!full) check(o, 60, 60);
      checkPayments(o);
      const links = helper ? [[head, walker, group], [partner, walker, forced], [partner, warrior, group]] :
        [[head, walker, forced]];
      assert.equal(o.combat?.blockers?.length, links.length);
      for (const [page, name, target] of links) {
        const blocker = permanent(o, id(page), name);
        assert.deepEqual(o.combat.blockers.find(r => r.blocker === blocker.handle)?.attackers,
          [permanent(o, id(a), target).handle]);
      }
    };
    for (const seat of seats) declared(row(seat));
    checks.push([declaredAt, declared]);
    await capture("block-joint-declared", partner);
    await releaseBlockStop(partner);
    await finishTeamDamage();
    const resolved = (o, _, full) => {
      const life = helper ? 60 : 58;
      if (!full) check(o, 60, life);
      for (const u of o.players) assert.equal(+u.life, u.teamId === ownTeam ? 60 : life);
      checkPayments(o);
      assert.equal(Boolean(permanent(o, id(a), group)), conflict);
      assert.equal(permanent(o, id(a), forced).tapped, true);
    };
    for (const page of seats) resolved(row(page));
    checks.push([seq(), resolved]);
    await capture("block-joint-result", partner);
    console.log("PASS team block obligation, Menace, tap resource and damage", tie, declaredAt, seq());
  }

  async function finishTeamDamage() {
    const confirmed = new Set();
    await eventually("all seats through combat damage", async () => {
      for (const page of seats) {
        const decision = row(page)?.decisions[0];
        if (decision?.domain.kind !== "combat-damage" || confirmed.has(decision.decision) ||
            !(await has("Confirm", page)) || !(await bt("Confirm", page).isEnabled())) continue;
        if (menace) {
          const o = row(page);
          const attacker = permanent(o, id(a), attackNames[0]);
          const assignment = decision.domain.sources.find(s => s.source === attacker?.handle);
          assert(assignment);
          assert.equal(+assignment.total, 2);
          const targets = assignment.targets.map(t => t.handle).sort();
          assert.deepEqual(targets, defenders.map(d => permanent(o, id(d), walker).handle).sort());
          await capture("block-damage", page);
        }
        confirmed.add(decision.decision);
        await label("Confirm", page);
        console.log("PASS confirmed combat damage", tie, seats.indexOf(page));
      }
      return seats.every(page => row(page).turn.step === "postcombat-main");
    }, 180000);
    if (menace) assert(confirmed.size > 0);
  }

  async function finish() {
    const match = new URL(p.url()).searchParams.get("match");
    const basis = row(p).basis;
    const owners = new Map(seats.map(page => [page, id(page)]));
    assert.equal(owners.size, 4);
    assert.deepEqual(new Set(owners.values()), new Set(row(p).players.map(u => u.seatId)));
    const verified = new Set();
    const prepublish = process.argv.includes("--prepublish");
    let reads = 0;
    const observe = request => {
      if (/\/v1\/games\/[^/]+\/(history|replay)$/.test(new URL(request.url()).pathname)) reads++;
    };
    if (prepublish) for (const page of seats) page.on("request", observe);
    await concede(enemy);
    await p.getByText("You won", {exact: true}).waitFor();
    if (prepublish) {
      await waitForPortableArchive(basis, eventually);
      for (const page of seats) page.off("request", observe);
      assert.equal(reads, 0, "A reader could have repaired failed automatic publication");
      console.log("PASS team archive published before first history or replay request");
    }
    const replaySeat = async page => {
      const owner = owners.get(page);
      const seen = new Set();
      assert(checks.length >= 2);
      await archive(page, match, checks.map(([position, check], index) => [
        position,
        async (o, reader, full) => {
          assert.equal(reader, page);
          assert.equal(o.viewerSeatId, owner);
          assert.equal(o.basis.gameId, basis.gameId);
          assert.equal(o.basis.contextId, basis.contextId);
          await check(o, reader, full);
          seen.add(index + "/" + full);
        },
      ]));
      assert.equal(seen.size, 2 * checks.length, "missing archive disclosure or position");
      verified.add(owner);
      console.log("PASS team declarations replay", seats.indexOf(page));
    };
    if (process.argv.includes("--retry-history")) {
      // Read as opponents in parallel. Only the first player experiences
      // an outage, but both must recover their own disclosure boundaries.
      await Promise.all([replaySeat(p), replaySeat(enemy)]);
      await Promise.all([replaySeat(mate), replaySeat(open)]);
      console.log("PASS concurrent opposing readers in both modes");
    } else {
      for (const page of seats) await replaySeat(page);
    }
    assert.deepEqual(verified, new Set(owners.values()));
  }
}
