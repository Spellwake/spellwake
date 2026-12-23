import { describe, expect, test } from "bun:test";
import { playerSnapshotSchema } from "@spellwake/application-contracts";
import { combatActions, railActions } from "../match/combat-actions";
import {
  attackCountIssue,
  attackTarget,
  attackTargets,
  attackWithAll,
  attackWithCreature,
  blockAttacker,
  blockTargets,
  blockWithCreature,
  canAttack,
  canBlock,
  canSkipAttack,
  canSkipBlock,
  cancelPending,
  eligibleAttackers,
  EMPTY_ATTACK,
  EMPTY_BLOCK,
  publishedAttackers,
  missingBlockers,
  canSelectBlocker,
  reconcileAttack,
  reconcileBlock,
  type AttackDomain,
  type BlockDomain,
} from "../match/combat-draft";
import {
  PREVIEW_SEATS,
  previewAttackDecision,
  previewBlockDecision,
  previewSnapshot,
} from "../match/preview-table";

const alex = { kind: "seat" as const, seatId: PREVIEW_SEATS[1].seatId };
const morgan = { kind: "seat" as const, seatId: PREVIEW_SEATS[2].seatId };
const walker = { kind: "object" as const, handle: "walker" };
const attack: AttackDomain = {
  kind: "attackers",
  choices: [
    { attacker: "bear", defenders: [alex, morgan, walker] },
    { attacker: "angel", defenders: [alex, morgan] },
  ],
  required: [],
};
const duel: AttackDomain = {
  ...attack,
  choices: attack.choices.map(({ attacker }) => ({
    attacker,
    defenders: [alex],
  })),
};

describe("declaring attackers", () => {
  test("a sole defender is assigned on the first click and toggles off on the second", () => {
    const draft = attackWithCreature(EMPTY_ATTACK, duel, "bear");
    expect(draft.pending).toBeNull();
    expect(draft.assigned.get("bear")).toEqual(alex);
    expect(attackWithCreature(draft, duel, "bear")).toEqual(EMPTY_ATTACK);
  });

  test("All Attack is an editable draft and respects single-attacker limits", () => {
    const all = attackWithAll(duel)!;
    expect(canAttack(all, duel)).toBe(true);
    expect([...all.assigned.keys()]).toEqual(["bear", "angel"]);
    expect(attackWithCreature(all, duel, "angel").assigned.size).toBe(1);
    const limited = {
      ...duel,
      singleAttacker: true,
      required: ["bear", "angel"],
    };
    expect(attackWithAll(limited)).toBeNull();
    expect(canAttack(all, limited)).toBe(false);
    const one = attackWithCreature(EMPTY_ATTACK, limited, "angel");
    expect(canAttack(one, limited)).toBe(true);
    expect([
      ...attackWithCreature(one, limited, "bear").assigned.keys(),
    ]).toEqual(["bear"]);
    expect(attackWithAll({ ...duel, choices: [] })).toBeNull();
  });

  test("only required contenders are eligible when a single creature can attack", () => {
    const limited = { ...duel, singleAttacker: true, required: ["angel"] };
    expect([...eligibleAttackers(EMPTY_ATTACK, limited)]).toEqual(["angel"]);
    expect(attackWithCreature(EMPTY_ATTACK, limited, "bear")).toBe(
      EMPTY_ATTACK,
    );
  });

  test("pending and assigned creatures share the remaining team places", () => {
    const limited = {
      ...attack, maxAttackers: 2,
      choices: [...attack.choices, { attacker: "elf", defenders: [alex, morgan] }],
    };
    expect(attackWithAll(limited)).toBeNull();
    const one = attackTarget(attackWithCreature(EMPTY_ATTACK, limited, "bear"), limited, alex);
    const two = attackWithCreature(one, limited, "angel");
    expect(eligibleAttackers(two, limited).has("elf")).toBeFalse();
    expect(attackWithCreature(two, limited, "elf")).toBe(two);
    expect(attackWithCreature(two, limited, "angel")).toEqual(one);
    const full = attackTarget(two, limited, morgan);
    expect(canAttack(full, limited)).toBeTrue();
    expect(attackWithCreature(full, limited, "elf")).toBe(full);
    const changed = { ...limited, maxAttackers: 1 };
    expect(attackTarget(two, changed, morgan)).toBe(two);
    expect(reconcileAttack(two, changed).draft).toEqual(one);
    expect(canAttack(full, changed)).toBeFalse();
    expect(attackCountIssue(full, changed)).toBe("Choose at most 1 attacker");
    const reduced = attackWithCreature(full, changed, "angel");
    expect(canAttack(reduced, changed)).toBeTrue();
    expect(eligibleAttackers(reduced, limited).has("elf")).toBeTrue();
    const exhausted = { ...changed, singleAttacker: true, maxAttackers: 0 };
    expect(eligibleAttackers(EMPTY_ATTACK, exhausted).size).toBe(0);
    expect(attackWithCreature(EMPTY_ATTACK, exhausted, "bear")).toBe(EMPTY_ATTACK);
    expect(canSkipAttack(exhausted)).toBeTrue();
    expect(attackCountIssue(EMPTY_ATTACK, exhausted)).toBe("No more attackers allowed");
  });

  test("even attacks may split across defenders while odd drafts remain editable", () => {
    const even = { ...attack, forbidOddAttackCount: true, requiresAttack: true };
    expect(canSkipAttack(even)).toBeFalse();
    expect(attackWithAll(even)?.pending?.size).toBe(2);
    const one = attackTarget(attackWithCreature(EMPTY_ATTACK, even, "bear"), even, alex);
    expect(one.assigned.size).toBe(1);
    expect(canAttack(one, even)).toBeFalse();
    expect(attackCountIssue(one, even)).toBe("Choose an even number of attackers");
    expect(eligibleAttackers(one, even).has("angel")).toBeTrue();
    const pair = attackTarget(attackWithCreature(one, even, "angel"), even, morgan);
    expect(canAttack(pair, even)).toBeTrue();
    expect(attackCountIssue(pair, even)).toBeNull();
    expect(attackWithCreature(pair, even, "angel")).toEqual(one);
    expect(attackWithAll({ ...even, choices: attack.choices.slice(0, 1) })).toBeNull();
  });

  test("forbidding positive even counts permits skipping and an intermediate pair", () => {
    const odd = { ...duel, forbidOddAttackCount: false };
    expect(canSkipAttack(odd)).toBeTrue();
    expect(attackWithAll(odd)).toBeNull();
    expect(attackWithAll({ ...attack, forbidOddAttackCount: false })).toBeNull();
    const squad = { ...odd, choices: [...duel.choices, { attacker: "elf", defenders: [alex] }] };
    const one = attackWithCreature(EMPTY_ATTACK, squad, "bear");
    expect(canAttack(one, squad)).toBeTrue();
    const pair = attackWithCreature(one, squad, "angel");
    expect(canAttack(pair, squad)).toBeFalse();
    expect(attackCountIssue(pair, squad)).toBe("Choose an odd number of attackers");
    const three = attackWithCreature(pair, squad, "elf");
    expect(canAttack(three, squad)).toBeTrue();
    expect(three).toEqual(attackWithAll(squad)!);
  });

  test("multiplayer All Attack waits for a shared legal defender", () => {
    const group = attackWithAll(attack)!;
    expect(group.pending).toEqual(new Set(["bear", "angel"]));
    expect(attackTargets(group, attack)).toEqual([alex, morgan]);
    expect(attackTarget(group, attack, walker)).toBe(group);
    expect(cancelPending(group)).toEqual(EMPTY_ATTACK);
    const all = attackTarget(group, attack, morgan);
    expect([...all.assigned.values()]).toEqual([morgan, morgan]);
    expect(canAttack(all, attack)).toBe(true);
  });

  test("a capped defender is never offered twice or to a group", () => {
    const cappedDefenders = [alex.seatId];
    expect(attackWithAll({ ...duel, cappedDefenders })).toBeNull();
    const constrained = { ...duel, cappedDefenders };
    const first = attackWithCreature(EMPTY_ATTACK, constrained, "angel");
    expect(eligibleAttackers(first, constrained).has("bear")).toBe(false);
    const capped = { ...attack, cappedDefenders };
    expect(attackTargets(attackWithAll(capped)!, capped)).toEqual([morgan]);
    const bear = attackTarget(
      attackWithCreature(EMPTY_ATTACK, capped, "bear"),
      capped,
      alex,
    );
    const next = attackWithCreature(bear, capped, "angel");
    expect(attackTargets(next, capped)).toEqual([morgan]);
    expect(attackTarget(next, capped, alex)).toBe(next);
    expect(canAttack(attackWithAll(duel)!, capped)).toBe(false);
  });

  test("each defender needs places for assignments plus the whole pending group", () => {
    const domain = {
      ...attack, choices: ["bear", "angel", "elf"].map(attacker => ({ attacker, defenders: [alex, walker] })),
      attackLimits: [{ defender: alex, maximum: 2 }, { defender: walker, maximum: 1 }],
    };
    expect(attackWithAll(domain)).toBeNull();
    const one = attackWithCreature(EMPTY_ATTACK, domain, "bear");
    expect(attackTargets(one, domain)).toEqual([alex, walker]);
    const pair = attackWithCreature(one, domain, "angel");
    expect(attackTargets(pair, domain)).toEqual([alex]);
    expect(eligibleAttackers(pair, domain).has("elf")).toBeFalse();
    expect(attackWithCreature(pair, domain, "elf")).toBe(pair);
    expect(attackWithCreature(pair, domain, "angel")).toEqual(one);
    expect(attackTarget(pair, domain, walker)).toBe(pair);
    const split = attackTarget(one, domain, alex);
    const next = attackWithCreature(split, domain, "angel");
    expect(eligibleAttackers(next, domain).has("elf")).toBeFalse();
    expect(attackWithCreature(next, domain, "elf")).toBe(next);
    const two = attackTarget(next, domain, alex);
    const last = attackWithCreature(two, domain, "elf");
    expect(attackTargets(last, domain)).toEqual([walker]);
    const legal = attackTarget(last, domain, walker);
    expect(canAttack(legal, domain)).toBeTrue();
    expect(canAttack(legal, { ...domain, maxAttackers: 2 })).toBeFalse();
    expect(canAttack(legal, { ...domain, forbidOddAttackCount: true })).toBeFalse();
    const reduced = { ...domain, cappedDefenders: [alex.seatId] };
    expect(canAttack(legal, reduced)).toBeFalse();
    expect(attackCountIssue(legal, reduced)).toBe("Too many attackers for one defender");
    expect(canAttack(attackWithCreature(legal, reduced, "bear"), reduced)).toBeTrue();
  });

  test("a full defender stays unavailable for required picks, replacements and All Attack", () => {
    const limits = [{ defender: alex, maximum: 0 }, { defender: walker, maximum: 1 }];
    const blocked = { ...duel, attackLimits: [limits[0]!] };
    expect(attackWithAll(blocked)).toBeNull();
    expect(eligibleAttackers(EMPTY_ATTACK, blocked).size).toBe(0);
    const single = {
      ...attack, singleAttacker: true, required: ["bear", "angel", "elf"], attackLimits: limits,
      choices: [
        { attacker: "bear", defenders: [alex] },
        { attacker: "angel", defenders: [walker] },
        { attacker: "elf", defenders: [walker] },
      ],
    };
    expect(eligibleAttackers(EMPTY_ATTACK, single)).toEqual(new Set(["angel", "elf"]));
    expect(attackWithCreature(EMPTY_ATTACK, single, "bear")).toBe(EMPTY_ATTACK);
    const angel = attackWithCreature(EMPTY_ATTACK, single, "angel");
    expect(attackWithCreature(angel, single, "bear")).toBe(angel);
    expect(eligibleAttackers(angel, single).has("elf")).toBeTrue();
    const elf = attackWithCreature(angel, single, "elf");
    expect([...elf.assigned.keys()]).toEqual(["elf"]);
    expect(canAttack(elf, single)).toBeTrue();
    expect(canAttack(elf, { ...single, attackLimits: [{ defender: walker, maximum: 0 }] })).toBeFalse();
  });

  test("All Attack checks both fixed and shared planeswalker assignments", () => {
    const attackLimits = [{ defender: walker, maximum: 2 }];
    const domain = {
      ...duel, attackLimits, choices: duel.choices.map(choice => ({ ...choice, defenders: [walker] })),
    };
    expect(attackWithAll(domain)?.assigned.size).toBe(2);
    expect(attackWithAll({ ...domain, attackLimits: [{ defender: walker, maximum: 1 }] })).toBeNull();
    const shared = {
      ...domain, choices: domain.choices.map(choice => ({ ...choice, defenders: [alex, walker] })),
      cappedDefenders: [alex.seatId],
    };
    const pending = attackWithAll(shared)!;
    expect(attackTargets(pending, shared)).toEqual([walker]);
    const narrowed = { ...shared, attackLimits: [{ defender: walker, maximum: 1 }] };
    expect(attackWithAll(narrowed)).toBeNull();
    expect(reconcileAttack(pending, narrowed).draft.pending).toBeNull();
  });

  test("select, then a player: one line, and the selection clears", () => {
    const selected = attackWithCreature(EMPTY_ATTACK, attack, "bear");
    expect(selected.pending).toEqual(new Set(["bear"]));
    expect(attackTargets(selected, attack)).toHaveLength(3);
    expect(canAttack(selected, attack)).toBe(false);
    const assigned = attackTarget(selected, attack, alex);
    expect(assigned.pending).toBeNull();
    expect(assigned.assigned.get("bear")).toEqual(alex);
    expect(canAttack(assigned, attack)).toBe(true);
  });

  test("a second attacker keeps the first; each has one defender", () => {
    let draft = attackTarget(
      attackWithCreature(EMPTY_ATTACK, attack, "bear"),
      attack,
      alex,
    );
    draft = attackWithCreature(draft, attack, "angel");
    // Attack waits while a creature has no defender.
    expect(canAttack(draft, attack)).toBe(false);
    draft = attackTarget(draft, attack, morgan);
    expect([...draft.assigned.keys()]).toEqual(["bear", "angel"]);
    expect(canAttack(draft, attack)).toBe(true);
  });

  test("three individual picks aim together, then split without disturbing earlier links", () => {
    const squad = {
      ...attack,
      choices: [...attack.choices, { attacker: "elf", defenders: [alex, walker] }],
    };
    const one = attackWithCreature(EMPTY_ATTACK, squad, "bear");
    const two = attackWithCreature(one, squad, "angel");
    const three = attackWithCreature(two, squad, "elf");
    expect(attackTargets(three, squad)).toEqual([alex]);
    expect(attackTarget(three, squad, morgan)).toBe(three);
    expect(canAttack(three, squad)).toBe(false);
    expect([...attackTarget(three, squad, alex).assigned.keys()]).toEqual([
      "bear", "angel", "elf",
    ]);
    const pair = attackWithCreature(three, squad, "angel");
    expect(attackTargets(pair, squad)).toEqual([alex, walker]);
    const assigned = attackTarget(pair, squad, walker);
    const last = attackWithCreature(assigned, squad, "angel");
    expect(cancelPending(last)).toEqual(assigned);
    const split = attackTarget(last, squad, morgan);
    expect([...split.assigned.values()]).toEqual([walker, walker, morgan]);
    expect(canAttack(split, squad)).toBe(true);
  });

  test("All Attack can be trimmed and never adds a new arrival on an update", () => {
    const group = attackWithAll(attack)!;
    const trimmed = attackWithCreature(group, attack, "angel");
    expect(attackTargets(trimmed, attack)).toEqual([alex, morgan, walker]);
    const updated = {
      ...attack,
      choices: [...attack.choices, { attacker: "elf", defenders: [alex] }],
    };
    expect(reconcileAttack(group, updated).changed).toBe(false);
    expect(attackTarget(group, updated, alex).assigned.has("elf")).toBe(false);
    const reduced = { ...attack, choices: attack.choices.slice(1) };
    expect(reconcileAttack(group, reduced).draft.pending).toBeNull();
    expect(attackTarget(group, reduced, alex)).toBe(group);
  });

  test("only legal additions are highlighted and a forced member cannot auto-assign the group", () => {
    const constrained = {
      ...attack,
      choices: [...attack.choices, { attacker: "elf", defenders: [alex] }],
    };
    const one = attackWithCreature(EMPTY_ATTACK, constrained, "bear");
    const two = attackWithCreature(one, constrained, "elf");
    expect(two.assigned.size).toBe(0);
    expect(attackTargets(two, constrained)).toEqual([alex]);
    const capped = { ...constrained, cappedDefenders: [alex.seatId] };
    expect(eligibleAttackers(one, capped).has("elf")).toBe(false);
    expect(attackWithCreature(one, capped, "elf")).toBe(one);
    expect(attackTargets(attackWithCreature(one, capped, "angel"), capped)).toEqual([morgan]);
    const limited = { ...attack, singleAttacker: true };
    expect(attackWithCreature(one, limited, "angel").pending).toEqual(new Set(["angel"]));
  });

  test("clicking an assigned creature removes only its assignment", () => {
    let draft = attackTarget(
      attackWithCreature(EMPTY_ATTACK, attack, "bear"),
      attack,
      alex,
    );
    draft = attackTarget(
      attackWithCreature(draft, attack, "angel"),
      attack,
      morgan,
    );
    draft = attackWithCreature(draft, attack, "angel");
    expect([...draft.assigned.keys()]).toEqual(["bear"]);
    expect(draft.pending).toBeNull();
  });

  test("clicking the selected creature again, or Escape, cancels the selection", () => {
    const selected = attackWithCreature(EMPTY_ATTACK, attack, "bear");
    expect(attackWithCreature(selected, attack, "bear").pending).toBeNull();
    expect(cancelPending(selected).pending).toBeNull();
  });

  test("an unoffered creature or defender changes nothing", () => {
    expect(attackWithCreature(EMPTY_ATTACK, attack, "wall")).toBe(EMPTY_ATTACK);
    const selected = attackWithCreature(EMPTY_ATTACK, attack, "angel");
    // The planeswalker is offered to the bear, not the angel.
    expect(attackTarget(selected, attack, walker)).toBe(selected);
    expect(attackTarget(EMPTY_ATTACK, attack, alex)).toBe(EMPTY_ATTACK);
  });

  test("a card can be the defender, kept apart from its controller", () => {
    const draft = attackTarget(
      attackWithCreature(EMPTY_ATTACK, attack, "bear"),
      attack,
      walker,
    );
    expect(draft.assigned.get("bear")).toEqual(walker);
  });

  test("a required attack can allow a choice of creatures without allowing a skip", () => {
    const collective: AttackDomain = { ...attack, requiresAttack: true };
    expect(canSkipAttack(collective)).toBe(false);
    expect(canSkipAttack({ ...collective, requiresAttack: false })).toBe(true);
    const draft = attackTarget(attackWithCreature(EMPTY_ATTACK, collective, "bear"), collective, alex);
    expect(canAttack(draft, collective)).toBe(true);
  });

  test("a creature that must attack blocks Attack and hides No Attacks", () => {
    const forced: AttackDomain = { ...attack, required: ["angel"] };
    const draft = attackTarget(
      attackWithCreature(EMPTY_ATTACK, forced, "bear"),
      forced,
      alex,
    );
    expect(canAttack(draft, forced)).toBe(false);
    expect(canSkipAttack(forced)).toBe(false);
    expect(canSkipAttack(attack)).toBe(true);
  });

  test("an update keeps what is still offered and never picks a new defender", () => {
    let draft = attackTarget(
      attackWithCreature(EMPTY_ATTACK, attack, "bear"),
      attack,
      morgan,
    );
    draft = attackTarget(
      attackWithCreature(draft, attack, "angel"),
      attack,
      alex,
    );
    const narrowed: AttackDomain = {
      ...attack,
      choices: [
        { attacker: "bear", defenders: [alex] },
        { attacker: "angel", defenders: [alex, morgan] },
      ],
    };
    const result = reconcileAttack(draft, narrowed);
    expect(result.changed).toBe(true);
    expect([...result.draft.assigned.keys()]).toEqual(["angel"]);
    expect(reconcileAttack(result.draft, narrowed).changed).toBe(false);
  });
});

const block: BlockDomain = {
  kind: "blockers",
  choices: [
    {
      blocker: "angel",
      attackers: ["ogre", "wolf"],
      minimum: "0",
      maximum: "1",
    },
    { blocker: "elf", attackers: ["ogre", "wolf"], minimum: "0", maximum: "1" },
    {
      blocker: "wall",
      attackers: ["ogre", "wolf"],
      minimum: "0",
      maximum: "2",
    },
  ],
  required: [],
};

describe("declaring blockers", () => {
  test("saturating one group keeps a late-only legal link and undo restores earlier links", () => {
    const attackers = Array.from({ length: 258 }, (_, i) => `enemy-${i}`);
    const domain = {
      ...block, choices: block.choices.map(row => ({ ...row, attackers })),
      blockLimits: attackers.slice(0, -1).map(attacker => ({ attacker, maximum: 2 })),
    };
    const filled = new Map([["angel", attackers.slice(0, -1)], ["elf", attackers.slice(0, -1)]]);
    domain.choices[0]!.maximum = "257";
    domain.choices[1]!.maximum = "257";
    const draft = blockWithCreature({ assigned: filled, pending: null }, domain, "wall");
    expect(blockTargets(draft, domain)).toEqual(["enemy-257"]);
    expect(blockAttacker(draft, domain, "enemy-256")).toBe(draft);
    expect(canBlock(blockAttacker(draft, domain, "enemy-257"), domain)).toBeTrue();
    expect(blockTargets(blockWithCreature(draft, domain, "angel"), domain)).toEqual(attackers);
  });
  test("a shared cap counts distinct blockers and leaves multi-block links editable", () => {
    const pair = { ...block, maxBlockers: 2 };
    const assign = (draft: typeof EMPTY_BLOCK, id: string) =>
      blockAttacker(blockWithCreature(draft, pair, id), pair, "ogre");
    const two = assign(assign(EMPTY_BLOCK, "angel"), "wall");
    expect(canSelectBlocker(two, pair, "elf")).toBe(false);
    expect(blockWithCreature(two, pair, "elf")).toBe(two);
    const extra = blockAttacker(two, pair, "wolf");
    expect(extra.assigned.get("wall")).toEqual(["ogre", "wolf"]);
    expect(canBlock(extra, pair)).toBe(true);
    const one = { ...pair, maxBlockers: 1 };
    expect(canBlock(extra, one)).toBe(false);
    const reset = reconcileBlock(extra, one);
    expect(reset.changed).toBe(true);
    expect([...reset.draft.assigned.keys()]).toEqual(["angel"]);
    expect(reset.draft.pending).toBeNull();
    const replace = blockWithCreature(reset.draft, one, "elf");
    expect([...replace.assigned]).toEqual([]);
    expect(canBlock(blockAttacker(replace, one, "wolf"), one)).toBe(true);
    expect(blockWithCreature(EMPTY_BLOCK, { ...pair, maxBlockers: 0 }, "elf")).toBe(EMPTY_BLOCK);
  });

  test("all groups started by a teammate must be finished even before the first local link", () => {
    const staged = { ...block, stagedAttackers: ["ogre", "wolf"], requiresBlock: true };
    const one = blockAttacker(blockWithCreature(EMPTY_BLOCK, staged, "wall"), staged, "wolf");
    expect(canSkipBlock(staged)).toBe(false);
    expect(missingBlockers(one, staged)).toEqual({ attacker: "ogre", missing: 1 });
    expect(canBlock(one, staged)).toBe(false);
    const both = blockAttacker(one, staged, "ogre");
    expect(canBlock(both, staged)).toBe(true);
    const extra = { ...staged, minimumIfBlocked: [{ attacker: "ogre", minimum: "2" }] };
    expect(missingBlockers(one, extra)).toEqual({ attacker: "ogre", missing: 2 });
    expect(canBlock(both, extra)).toBe(false);
    const last = blockAttacker(blockWithCreature(both, extra, "elf"), extra, "ogre");
    expect(canBlock(last, extra)).toBe(true);
  });
  test("competing mandatory blockers can choose either creature but cannot skip", () => {
    const limited = { ...block, atMostOneBlocker: ["ogre"], requiresBlock: true,
      choices: block.choices.map(choice => ({...choice, attackers: ["ogre"]})) };
    expect(canSkipBlock(limited)).toBe(false);
    for (const handle of ["angel", "elf"]) {
      const draft = blockWithCreature(EMPTY_BLOCK, limited, handle);
      expect(canBlock(blockAttacker(draft, limited, "ogre"), limited)).toBe(true);
    }
  });
  test("the cap follows one attacker across links and updates", () => {
    const limited = { ...block, atMostOneBlocker: ["ogre"] };
    const one = blockAttacker(blockWithCreature(EMPTY_BLOCK, limited, "angel"), limited, "ogre");
    const two = blockWithCreature(one, limited, "elf");
    expect(blockTargets(two,limited)).toEqual(["wolf"]);
    expect(blockAttacker(two,limited,"ogre")).toBe(two);
    expect(canBlock(blockAttacker(two,limited,"wolf"),limited)).toBe(true);
    const stale = blockAttacker(two,block,"ogre");
    expect(canBlock(stale,limited)).toBe(false);
    expect(reconcileBlock(stale,limited).draft.assigned).toEqual(one.assigned);
    const first = blockAttacker(blockWithCreature(EMPTY_BLOCK, limited, "angel"), limited, "wolf");
    const second = blockAttacker(blockWithCreature(first, limited, "elf"), limited, "wolf");
    expect(canBlock(second,limited)).toBe(true);
  });

  test("only reversible links remain offered at capacity and zero-capacity blockers stay idle", () => {
    const choices = [
      {
        blocker: "wall",
        attackers: ["ogre", "wolf", "bear"],
        minimum: "0",
        maximum: "2",
      },
    ];
    const limited = { ...block, choices };
    let draft = blockWithCreature(EMPTY_BLOCK, limited, "wall");
    draft = blockAttacker(draft, limited, "wolf");
    draft = blockAttacker(draft, limited, "ogre");
    expect(blockTargets(draft, limited)).toEqual(["wolf", "ogre"]);
    expect(blockAttacker(draft, limited, "bear")).toBe(draft);
    const unavailable = {
      ...block,
      choices: choices.map((c) => ({ ...c, maximum: "0" })),
    };
    expect(blockWithCreature(EMPTY_BLOCK, unavailable, "wall")).toBe(
      EMPTY_BLOCK,
    );
    expect(reconcileBlock(draft, unavailable).draft).toEqual(EMPTY_BLOCK);
  });

  test("select, then the attacking card: one link, selection clears", () => {
    const selected = blockWithCreature(EMPTY_BLOCK, block, "angel");
    expect(canBlock(selected, block)).toBe(false);
    const linked = blockAttacker(selected, block, "ogre");
    expect(linked.pending).toBeNull();
    expect(linked.assigned.get("angel")).toEqual(["ogre"]);
    expect(canBlock(linked, block)).toBe(true);
  });

  test("two blockers may share one attacker; removing one keeps the other", () => {
    let draft = blockAttacker(
      blockWithCreature(EMPTY_BLOCK, block, "angel"),
      block,
      "ogre",
    );
    draft = blockWithCreature(draft, block, "elf");
    expect(canBlock(draft, block)).toBe(false);
    draft = blockAttacker(draft, block, "ogre");
    expect(draft.assigned.size).toBe(2);
    draft = blockWithCreature(draft, block, "elf");
    expect([...draft.assigned.keys()]).toEqual(["angel"]);
  });

  test("a blocker of several stays selected while its links toggle", () => {
    let draft = blockWithCreature(EMPTY_BLOCK, block, "wall");
    draft = blockAttacker(draft, block, "ogre");
    expect(draft.pending).toBe("wall");
    // Block is allowed with a valid set, even while it stays selected.
    expect(canBlock(draft, block)).toBe(true);
    draft = blockAttacker(draft, block, "wolf");
    expect(draft.assigned.get("wall")).toEqual(["ogre", "wolf"]);
    draft = blockAttacker(draft, block, "wolf");
    expect(draft.assigned.get("wall")).toEqual(["ogre"]);
    // Escape leaves selection and keeps the links.
    expect(cancelPending(draft).assigned.get("wall")).toEqual(["ogre"]);
    // Clicking the blocker clears its whole set.
    expect(blockWithCreature(draft, block, "wall").assigned.size).toBe(0);
  });

  test("an ordinary blocker never gets a second link", () => {
    const linked = blockAttacker(
      blockWithCreature(EMPTY_BLOCK, block, "angel"),
      block,
      "ogre",
    );
    expect(blockAttacker(linked, block, "wolf")).toBe(linked);
  });

  test("the source's counts govern Block and No Blocks", () => {
    const forced: BlockDomain = { ...block, required: ["elf"] };
    const draft = blockAttacker(
      blockWithCreature(EMPTY_BLOCK, forced, "angel"),
      forced,
      "ogre",
    );
    expect(canBlock(draft, forced)).toBe(false);
    expect(canSkipBlock(forced)).toBe(false);
    // Menace: an attacker blocked at all needs two blockers.
    const menace: BlockDomain = {
      ...block,
      minimumIfBlocked: [{ attacker: "ogre", minimum: "2" }],
    };
    expect(canBlock(draft, menace)).toBe(false);
    const two = blockAttacker(
      blockWithCreature(draft, menace, "elf"),
      menace,
      "ogre",
    );
    expect(canBlock(two, menace)).toBe(true);
  });

  test("the attacks against you are read from what may be blocked", () => {
    expect(publishedAttackers(block)).toEqual(["ogre", "wolf"]);
  });

  test("an update drops links to attackers no longer offered", () => {
    const draft = blockAttacker(
      blockWithCreature(EMPTY_BLOCK, block, "angel"),
      block,
      "wolf",
    );
    const narrowed: BlockDomain = {
      ...block,
      choices: block.choices.map((choice) => ({
        ...choice,
        attackers: ["ogre"],
      })),
    };
    const result = reconcileBlock(draft, narrowed);
    expect(result.changed).toBe(true);
    expect(result.draft.assigned.size).toBe(0);
  });
});

describe("combat actions", () => {
  const actions = {
    busy: false,
    count: 0,
    canDeclare: false,
    choosing: false,
    onSkip: () => {},
    onUndo: () => {},
    onDeclare: () => {},
    onAll: () => {},
  };

  test("undo shares the cancel button during aim and after assigning blocks", () => {
    for (const draft of [{ choosing: true }, { count: 1 }]) {
      const ui = combatActions({ ...actions, ...draft, kind: "blockers" });
      const rail = railActions(ui);
      expect(rail.side?.onActivate).toBe(actions.onUndo);
      expect(rail.undo).toBe(rail.side!.onActivate);
      expect(rail.action === null).toBe(!!draft.choosing);
      expect(railActions(combatActions({ ...actions, ...draft, kind: "blockers", busy: true })).undo).toBeNull();
    }
  });

  test("undo never submits a skip or steps through a pending action", () => {
    const skip = { label: "Decline", onActivate: actions.onSkip };
    const secondary = { label: "Undo", onActivate: actions.onUndo };
    expect(railActions({ skip, secondary }).side).toBe(skip);
    expect(railActions({ skip, secondary }).undo).toBeNull();
    expect(railActions({ secondary: { ...secondary, pending: true } }).undo).toBeNull();
  });

  test("All Attack only drafts and the round button skips only if legal", () => {
    const initial = combatActions({ ...actions, kind: "attackers" });
    expect(initial.primary.label).toBe("All Attack");
    expect(initial.primary.onActivate).toBe(actions.onAll);
    expect(initial.secondary).toBeNull();
    expect(initial.skip?.label).toBe("Skip attacking");
    expect(initial.skip?.onActivate).toBe(actions.onSkip);
    const forced = combatActions({
      ...actions,
      kind: "attackers",
      onSkip: null,
    });
    expect(forced.skip).toBeNull();
    const restricted = combatActions({ ...actions, kind: "attackers", onAll: null });
    expect(restricted.primary.disabled).toBe(true);
    expect(restricted.skip?.onActivate).toBe(actions.onSkip);
  });

  for (const kind of ["attackers", "blockers"] as const) {
    test(`${kind} undo changes only the draft and never submits an empty declaration`, () => {
      const cancel = "Undo";
      const aiming = combatActions({ ...actions, kind, choosing: true });
      expect(aiming.primary.label).toBe(cancel);
      expect(aiming.primary.onActivate).toBe(actions.onUndo);
      expect(aiming.secondary).toBeNull();
      expect(aiming.skip).toBeFalsy();
      const selected = combatActions({
        ...actions,
        kind,
        count: 2,
        canDeclare: true,
      });
      expect(selected.primary.label).toBe(
        kind === "attackers" ? "2 Attackers" : "2 Blockers",
      );
      expect(selected.primary.onActivate).toBe(actions.onDeclare);
      if (kind === "attackers") {
        expect(selected.skip).toBeNull();
        expect(railActions(selected).undo).toBe(actions.onUndo);
        const pending = combatActions({ ...actions, kind, count: 2, choosing: true });
        expect(pending.skip).toBeNull();
        expect(pending.primary.onActivate).toBe(actions.onUndo);
      } else {
        expect(selected.secondary?.label).toBe(cancel);
        expect(selected.secondary?.onActivate).toBe(actions.onUndo);
      }
      const busy = combatActions({
        ...actions,
        kind,
        count: 2,
        canDeclare: true,
        busy: true,
      });
      expect(busy.primary.disabled).toBe(true);
      expect(busy.secondary?.disabled).toBe(true);
    });
  }

  test("activating a disabled count cannot dispatch an attack", () => {
    const even = { ...duel, forbidOddAttackCount: true };
    const draft = attackWithCreature(EMPTY_ATTACK, even, "bear");
    let submitted = false;
    const ui = combatActions({
      ...actions, kind: "attackers", count: draft.assigned.size,
      canDeclare: canAttack(draft, even), onDeclare: () => { submitted = true; },
    });
    expect(ui.primary.disabled).toBeTrue();
    ui.primary.onActivate();
    expect(submitted).toBeFalse();
    expect(railActions(ui).undo).toBe(actions.onUndo);
  });

  test("one blocker linked twice counts once and invalid declarations stay disabled", () => {
    const initial = combatActions({ ...actions, kind: "blockers" });
    expect(initial.primary.label).toBe("No Blocks");
    expect(initial.primary.onActivate).toBe(actions.onSkip);
    let draft = blockWithCreature(EMPTY_BLOCK, block, "wall");
    draft = blockAttacker(draft, block, "ogre");
    draft = blockAttacker(draft, block, "wolf");
    const counted = combatActions({
      ...actions,
      kind: "blockers",
      count: draft.assigned.size,
      canDeclare: canBlock(draft, { ...block, required: ["elf"] }),
    });
    expect(counted.primary.label).toBe("1 Blocker");
    expect(counted.primary.disabled).toBe(true);
    expect(counted.secondary?.onActivate).toBe(actions.onUndo);
  });
});

describe("the preview's combat", () => {
  test("its decisions are ones the player-view contract accepts", () => {
    const table = previewSnapshot();
    const attackDecision = previewAttackDecision(table)!;
    const blockDecision = previewBlockDecision(table, PREVIEW_SEATS[1].seatId)!;
    for (const decision of [attackDecision, blockDecision])
      expect(
        playerSnapshotSchema.safeParse({ ...table, decisions: [decision] })
          .success,
      ).toBe(true);
    expect(attackDecision.domain.kind).toBe("attackers");
    expect(blockDecision.domain.kind).toBe("blockers");
  });
});

test("the engine's collective plan and alternate blockers are reachable through ordinary picks", () => {
  const domain: BlockDomain = {
    kind: "blockers", requiresBlock: true, required: [],
    choices: ["one", "two", "three"].map(blocker => ({
      blocker, attackers: ["left", "right"], minimum: "0", maximum: "1",
    })),
    stagedPlan: [
      { blocker: "two", attackers: ["right"] },
      { blocker: "three", attackers: ["left"] },
    ],
  };
  expect(canSkipBlock(domain)).toBeFalse();
  for (const rows of [domain.stagedPlan!, [
    { blocker: "one", attackers: ["left"] },
    { blocker: "two", attackers: ["right"] },
  ]]) {
    let draft = EMPTY_BLOCK;
    for (const { blocker, attackers: [target] } of rows) {
      if (!target) throw new Error("Expected a blocker with an assigned attacker");
      draft = blockWithCreature(draft, domain, blocker);
      expect(blockTargets(draft, domain)).toContain(target);
      draft = blockAttacker(draft, domain, target);
    }
    expect(canBlock(draft, domain)).toBeTrue();
    expect([...draft.assigned]).toEqual(rows.map(({ blocker, attackers }) => [blocker, attackers]));
  }
});

test("a required maximum attack plan stays editable with shared capacities and parity", () => {
  const stagedPlan = [
    { attacker: "angel", defender: alex },
    { attacker: "bear", defender: morgan },
  ];
  const domain: AttackDomain = {
    ...attack, maxAttackers: 2, requiresAttack: true, stagedPlan,
    attackLimits: [{ defender: alex, maximum: 1 }], forbidOddAttackCount: true,
  };
  for (const rows of [stagedPlan, [...stagedPlan].reverse(), [
    { attacker: "angel", defender: morgan },
    { attacker: "bear", defender: alex },
  ]]) {
    let draft = EMPTY_ATTACK;
    for (const { attacker, defender } of rows) {
      expect(canAttack(draft, domain)).toBeFalse();
      draft = attackTarget(attackWithCreature(draft, domain, attacker), domain, defender);
    }
    expect(canAttack(draft, domain)).toBeTrue();
    expect([...draft.assigned]).toEqual(rows.map(({ attacker, defender }) => [attacker, defender]));
  }
});
