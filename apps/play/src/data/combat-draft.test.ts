import { describe, expect, test } from "bun:test";
import {
  playerSnapshotSchema,
  type PlayerCombatProbe,
} from "@spellwake/application-contracts";
import { combatActions, railActions } from "../match/combat-actions";
import {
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
const probe = (
  canSubmit: boolean,
  extra: Partial<PlayerCombatProbe> = {},
): PlayerCombatProbe => ({
  viewerSeatId: PREVIEW_SEATS[0].seatId,
  basis: {
    gameId: PREVIEW_SEATS[0].seatId,
    contextId: PREVIEW_SEATS[1].seatId,
    epoch: "0",
    revision: "1",
  },
  decision: "combat",
  requestId: PREVIEW_SEATS[0].seatId,
  canSubmit,
  ...extra,
});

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

describe("declaring attackers (thin UI draft + engine /combat-probe)", () => {
  test("a sole defender is assigned on the first click and toggles off on the second", () => {
    const draft = attackWithCreature(EMPTY_ATTACK, duel, "bear");
    expect(draft.pending).toBeNull();
    expect(draft.assigned.get("bear")).toEqual(alex);
    expect(attackWithCreature(draft, duel, "bear")).toEqual(EMPTY_ATTACK);
  });

  test("All Attack is an editable draft and respects single-attacker UI mode", () => {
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
    const one = attackWithCreature(EMPTY_ATTACK, limited, "angel");
    expect(canAttack(one, limited, probe(true))).toBe(true);
    expect([
      ...attackWithCreature(one, limited, "bear").assigned.keys(),
    ]).toEqual(["bear"]);
    expect(attackWithAll({ ...duel, choices: [] })).toBeNull();
    expect(attackWithAll({ ...duel, maxAttackers: 0 })).toBeNull();
  });

  test("engine probe gates submission and remainingCaps narrows eligible highlights", () => {
    const full = attackWithAll(duel)!;
    expect(canAttack(full, duel, probe(true))).toBe(true);
    expect(canAttack(full, duel, probe(false))).toBe(false);
    expect(
      eligibleAttackers(
        EMPTY_ATTACK,
        attack,
        attackTargets(EMPTY_ATTACK, attack),
        probe(true, { remainingCaps: { maxAttackers: 0 } }),
      ).size,
    ).toBe(0);
    expect(canSkipAttack(attack, probe(false, { requiresDeclaration: true }))).toBe(false);
    expect(canSkipAttack(attack, probe(true, { requiresDeclaration: false }))).toBe(true);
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
      "bear",
      "angel",
      "elf",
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

describe("declaring blockers (thin UI draft + engine /combat-probe)", () => {
  test("engine probe gates blocker submission and remainingCaps controls selection", () => {
    const one = blockAttacker(
      blockWithCreature(EMPTY_BLOCK, block, "angel"),
      block,
      "ogre",
    );
    expect(canBlock(one, block, probe(true))).toBe(true);
    expect(canBlock(one, block, probe(false))).toBe(false);
    expect(
      canSelectBlocker(
        one,
        block,
        "elf",
        probe(true, { remainingCaps: { maxBlockers: 0 } }),
      ),
    ).toBe(false);
    expect(
      canSelectBlocker(
        one,
        block,
        "angel",
        probe(true, { remainingCaps: { maxBlockers: 0 } }),
      ),
    ).toBe(true);
    expect(canSkipBlock(block, probe(false, { requiresDeclaration: true }))).toBe(false);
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
    expect(canBlock(draft, block)).toBe(true);
    draft = blockAttacker(draft, block, "wolf");
    expect(draft.assigned.get("wall")).toEqual(["ogre", "wolf"]);
    draft = blockAttacker(draft, block, "wolf");
    expect(draft.assigned.get("wall")).toEqual(["ogre"]);
    expect(cancelPending(draft).assigned.get("wall")).toEqual(["ogre"]);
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
      expect(
        railActions(
          combatActions({ ...actions, ...draft, kind: "blockers", busy: true }),
        ).undo,
      ).toBeNull();
    }
  });

  test("undo never submits a skip or steps through a pending action", () => {
    const skip = { label: "Decline", onActivate: actions.onSkip };
    const secondary = { label: "Undo", onActivate: actions.onUndo };
    expect(railActions({ skip, secondary }).side).toBe(skip);
    expect(railActions({ skip, secondary }).undo).toBeNull();
    expect(
      railActions({ secondary: { ...secondary, pending: true } }).undo,
    ).toBeNull();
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
    const restricted = combatActions({
      ...actions,
      kind: "attackers",
      onAll: null,
    });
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
        const pending = combatActions({
          ...actions,
          kind,
          count: 2,
          choosing: true,
        });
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

  test("activating a probe-disabled declaration cannot dispatch an attack", () => {
    const draft = attackWithCreature(EMPTY_ATTACK, duel, "bear");
    let submitted = false;
    const ui = combatActions({
      ...actions,
      kind: "attackers",
      count: draft.assigned.size,
      canDeclare: canAttack(draft, duel, probe(false)),
      onDeclare: () => {
        submitted = true;
      },
    });
    expect(ui.primary.disabled).toBeTrue();
    ui.primary.onActivate();
    expect(submitted).toBeFalse();
    expect(railActions(ui).undo).toBe(actions.onUndo);
  });

  test("one blocker linked twice counts once and probe-rejected declarations stay disabled", () => {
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
      canDeclare: canBlock(draft, block, probe(false)),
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
