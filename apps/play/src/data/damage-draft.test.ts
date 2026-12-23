import { describe, expect, test } from "bun:test";
import {
  playerSnapshotSchema,
  validPlayerChoice,
} from "@spellwake/application-contracts";
import {
  adjustDamage,
  amountsOf,
  canConfirmDamage,
  canMinus,
  canPlus,
  damageAssignments,
  reconcileDamage,
  selectSource,
  setDamageAmount,
  sourceComplete,
  startDamage,
  suggestDamage,
  type DamageDomain,
} from "../match/damage-draft";
import {
  PREVIEW_SEATS,
  previewResolveTop,
  previewScene,
  type PreviewScene,
} from "../match/preview-table";

const object = (handle: string) => ({ kind: "object" as const, handle });
const alex = PREVIEW_SEATS[1].seatId;

/** One attacker with four damage, blocked by two creatures. */
const split: DamageDomain = {
  kind: "combat-damage",
  sources: [
    { source: "angel", targets: [object("a"), object("b")], total: "4" },
  ],
};
/** Two attackers, each blocked by two creatures of a different player. */
const two: DamageDomain = {
  kind: "combat-damage",
  sources: [
    { source: "angel", targets: [object("a"), object("b")], total: "4" },
    { source: "bears", targets: [object("c"), object("d")], total: "2" },
  ],
};
/** A six-power trampler blocked by a creature that four damage destroys. */
const trample: DamageDomain = {
  kind: "combat-damage",
  sources: [
    {
      source: "dreadmaw",
      targets: [object("a"), { kind: "seat", seatId: alex }],
      total: "6",
      trampleLethal: [{ blocker: "a", amount: "4" }],
    },
  ],
};
test("trample clears blockers before damage reaches a battle or planeswalker", () => {
  const domain: DamageDomain = {
    ...trample,
    sources: [{ ...trample.sources[0]!, targets: [object("permanent"), object("a")], defendingObject: "permanent" }],
  };
  const source = domain.sources[0]!;
  const draft = startDamage(domain);
  expect(amountsOf(draft, source)).toEqual([2n, 4n]);
  expect(canPlus(draft, source, 0)).toBe(false);
  expect(canConfirmDamage({ ...draft, amounts: new Map([["dreadmaw", [3n, 3n]]]) }, domain)).toBe(false);
});

test("a single-recipient source moves all points together and rejects split replies", () => {
  const source = { ...split.sources[0]!, singleRecipientOnly: true };
  const domain = { ...split, sources: [source] };
  const draft = startDamage(domain);
  expect(canMinus(draft, source, 0)).toBe(false);
  const moved = adjustDamage(draft, domain, "angel", 1, 1);
  expect(amountsOf(moved, source)).toEqual([0n, 4n]);
  expect(canConfirmDamage(moved, domain)).toBe(true);
  expect(canConfirmDamage({ ...draft, amounts: new Map([["angel", [2n, 2n]]]) }, domain)).toBe(false);
});

const press = (
  domain: DamageDomain,
  presses: readonly (readonly [
    source: string,
    target: number,
    delta: 1 | -1,
  ])[],
  from = startDamage(domain),
) =>
  presses.reduce(
    (draft, [source, target, delta]) =>
      adjustDamage(draft, domain, source, target, delta),
    from,
  );
const amounts = (
  domain: DamageDomain,
  draft: ReturnType<typeof startDamage>,
  source = 0,
) => [...amountsOf(draft, domain.sources[source]!)];

describe("the suggested split", () => {
  test("puts everything on the first target, ready to confirm", () => {
    const draft = startDamage(split);
    expect(amounts(split, draft)).toEqual([4n, 0n]);
    expect(draft.active).toBe("angel");
    expect(canConfirmDamage(draft, split)).toBe(true);
  });

  test("a trampler gives each blocker lethal and the player the rest", () => {
    expect(suggestDamage(trample.sources[0]!)).toEqual([4n, 2n]);
    // Short of lethal, nothing reaches the player.
    expect(suggestDamage({ ...trample.sources[0]!, total: "3" })).toEqual([
      3n, 0n,
    ]);
  });
});

describe("pressing minus and plus", () => {
  test("plus on a full split moves one point from another target (DA-02)", () => {
    const once = press(split, [["angel", 1, 1]]);
    expect(amounts(split, once)).toEqual([3n, 1n]);
    expect(amounts(split, press(split, [["angel", 1, 1]], once))).toEqual([
      2n, 2n,
    ]);
  });

  test("minus leaves a point unassigned, and Confirm waits for it (DA-03)", () => {
    const draft = press(split, [["angel", 0, -1]]);
    expect(amounts(split, draft)).toEqual([3n, 0n]);
    expect(canConfirmDamage(draft, split)).toBe(false);
    // Plus takes from the unassigned point before any other target.
    expect(amounts(split, press(split, [["angel", 1, 1]], draft))).toEqual([
      3n, 1n,
    ]);
    expect(amounts(split, press(split, [["angel", 0, 1]], draft))).toEqual([
      4n, 0n,
    ]);
  });

  test("minus stops at zero and plus stops when nothing can be spared", () => {
    const draft = startDamage(split);
    const source = split.sources[0]!;
    expect(canMinus(draft, source, 1)).toBe(false);
    expect(canPlus(draft, source, 0)).toBe(false);
    expect(press(split, [["angel", 1, -1]], draft)).toBe(draft);
    expect(press(split, [["angel", 0, 1]], draft)).toBe(draft);
  });

  test("the last target that can spare a point gives it", () => {
    const three: DamageDomain = {
      kind: "combat-damage",
      sources: [
        {
          source: "angel",
          targets: [object("a"), object("b"), object("c")],
          total: "4",
        },
      ],
    };
    const second = press(three, [["angel", 1, 1]]);
    expect(amounts(three, second)).toEqual([3n, 1n, 0n]);
    // Raising the third takes from the second, the last with a point to spare.
    expect(amounts(three, press(three, [["angel", 2, 1]], second))).toEqual([
      3n, 0n, 1n,
    ]);
  });
});

describe("several sources", () => {
  test("each keeps its own split, and no point crosses between them (DA-04 to DA-06)", () => {
    const start = startDamage(two);
    const bears = selectSource(start, two, "bears");
    expect(bears.active).toBe("bears");
    const edited = press(two, [["bears", 1, 1]], bears);
    expect(amounts(two, edited, 0)).toEqual([4n, 0n]);
    expect(amounts(two, edited, 1)).toEqual([1n, 1n]);
    // Going back to the first source keeps both.
    const back = selectSource(edited, two, "angel");
    expect(amounts(two, back, 1)).toEqual([1n, 1n]);
    expect(canConfirmDamage(back, two)).toBe(true);
  });

  test("Confirm waits while any source is incomplete", () => {
    const draft = press(two, [["bears", 0, -1]]);
    expect(sourceComplete(draft, two.sources[0]!)).toBe(true);
    expect(sourceComplete(draft, two.sources[1]!)).toBe(false);
    expect(canConfirmDamage(draft, two)).toBe(false);
  });

  test("a source that is not offered is never selected", () => {
    const draft = startDamage(two);
    expect(selectSource(draft, two, "elsewhere")).toBe(draft);
  });
});

describe("trample (DA-07)", () => {
  const source = trample.sources[0]!;
  test("the player may take more only from damage beyond lethal", () => {
    const draft = startDamage(trample);
    // The blocker holds exactly lethal, so nothing can move to the player.
    expect(canPlus(draft, source, 1)).toBe(false);
    // More may go back onto the blocker from the player.
    expect(amounts(trample, press(trample, [["dreadmaw", 0, 1]]))).toEqual([
      5n, 1n,
    ]);
  });

  test("a split that tramples over less than lethal cannot be confirmed", () => {
    const under = press(trample, [["dreadmaw", 0, -1]]);
    expect(amounts(trample, under)).toEqual([3n, 2n]);
    expect(canConfirmDamage(under, trample)).toBe(false);
    // The freed point may only go back onto the blocker.
    expect(canPlus(under, source, 1)).toBe(false);
    expect(canPlus(under, source, 0)).toBe(true);
  });
});

test("a trampler may repair multiple points below lethal one at a time", () => {
  const short = press(trample, [["dreadmaw", 0, -1], ["dreadmaw", 0, -1]]);
  expect(canPlus(short, trample.sources[0]!, 1)).toBe(false);
  const first = press(trample, [["dreadmaw", 0, 1]], short);
  expect(amounts(trample, first)).toEqual([3n, 2n]);
  expect(canConfirmDamage(first, trample)).toBe(false);
  const repaired = press(trample, [["dreadmaw", 0, 1]], first);
  expect(canConfirmDamage(repaired, trample)).toBe(true);
});

describe("what Confirm sends", () => {
  /** Whether the player-view contract accepts a scene's split as its answer. */
  const accepted = (
    scene: PreviewScene,
    presses: Parameters<typeof press>[1] = [],
  ): boolean => {
    const table = previewScene(scene);
    const decision = table.decisions[0];
    if (decision?.domain.kind !== "combat-damage") return false;
    const domain = decision.domain;
    const named = presses.map(
      ([at, target, delta]) =>
        [domain.sources[Number(at)]!.source, target, delta] as const,
    );
    return validPlayerChoice(
      decision,
      {
        requestId: "00000000-0000-4000-8000-000000000301",
        basis: decision.basis,
        action: {
          kind: "choose",
          decision: decision.decision,
          response: {
            kind: "combat-damage",
            assignments: damageAssignments(press(domain, named), domain),
          },
        },
      },
      table.viewerSeatId,
      table.players.map((player) => player.seatId),
    );
  };

  test("the wire admits an object defender but rejects damage past an underassigned blocker", () => {
    const table = previewScene("trample");
    const decision = table.decisions[0]!;
    if (decision.domain.kind !== "combat-damage") throw Error("Expected combat damage");
    const source = decision.domain.sources[0]!;
    const blocker = source.trampleLethal![0]!.blocker;
    const defender = table.visibleObjects.find(o => o.handle !== blocker && o.handle !== source.source)!.handle;
    source.targets = [object(blocker), object(defender)];
    source.defendingObject = defender;
    const accepts = (points: number) => validPlayerChoice(decision, {
      requestId: "00000000-0000-4000-8000-000000000301",
      basis: decision.basis,
      action: { kind: "choose", decision: decision.decision, response: {
        kind: "combat-damage",
        assignments: damageAssignments({
          active: source.source,
          amounts: new Map([[source.source, [BigInt(points), BigInt(source.total) - BigInt(points)]]]),
        }, decision.domain as DamageDomain),
      } },
    }, table.viewerSeatId, table.players.map(p => p.seatId));
    expect(playerSnapshotSchema.safeParse(table).success).toBe(true);
    expect(accepts(0)).toBe(false);
    expect(accepts(1)).toBe(true);
    source.singleRecipientOnly = true;
    expect(accepts(1)).toBe(false);
    expect(accepts(Number(source.total))).toBe(true);
    source.defendingObject = blocker;
    expect(playerSnapshotSchema.safeParse(table).success).toBe(false);
  });

  test("every source together, with no row for a target given nothing", () => {
    const draft = press(two, [["bears", 1, 1]]);
    expect(damageAssignments(draft, two)).toEqual([
      { source: "angel", target: object("a"), amount: "4" },
      { source: "bears", target: object("c"), amount: "1" },
      { source: "bears", target: object("d"), amount: "1" },
    ]);
  });

  test("the suggested and the adjusted splits are ones the contract accepts", () => {
    expect(accepted("damage")).toBe(true);
    expect(accepted("damage", [["0", 1, 1]])).toBe(true);
    expect(accepted("damage-two", [["1", 1, 1]])).toBe(true);
    expect(accepted("trample")).toBe(true);
    expect(accepted("trample", [["0", 0, 1]])).toBe(true);
  });

  test("a split left incomplete is one the contract refuses", () => {
    expect(accepted("damage", [["0", 0, -1]])).toBe(false);
  });
});

describe("the game changing under the same decision", () => {
  test("a source offered as before keeps its split", () => {
    const draft = press(two, [["angel", 1, 1]]);
    const again: DamageDomain = structuredClone(two);
    expect(reconcileDamage(draft, two, again)).toEqual({
      draft,
      changed: false,
    });
  });

  test("a source whose targets changed starts from its suggestion", () => {
    const draft = selectSource(press(two, [["angel", 1, 1]]), two, "bears");
    const next: DamageDomain = {
      kind: "combat-damage",
      sources: [{ source: "angel", targets: [object("a")], total: "4" }],
    };
    const result = reconcileDamage(draft, two, next);
    expect(result.changed).toBe(true);
    expect(amounts(next, result.draft)).toEqual([4n]);
    // The source that left is no longer the active one.
    expect(result.draft.active).toBe("angel");
  });
});

describe("the preview scenes", () => {
  const scenes: PreviewScene[] = [
    "attack",
    "block",
    "damage",
    "damage-two",
    "trample",
    "stack",
    "stack-long",
    "stack-waiting",
  ];
  test.each(scenes)("%s is a snapshot the contract accepts", (scene) => {
    const result = playerSnapshotSchema.safeParse(previewScene(scene));
    expect(result.error?.issues ?? []).toEqual([]);
  });

  test("damage scenes offer the sources the designs show", () => {
    const sources = (scene: PreviewScene) => {
      const domain = previewScene(scene).decisions[0]?.domain;
      return domain?.kind === "combat-damage" ? domain.sources : [];
    };
    expect(sources("damage").map((source) => source.total)).toEqual(["4"]);
    expect(sources("damage-two").map((source) => source.total)).toEqual([
      "4",
      "2",
    ]);
    expect(suggestDamage(sources("trample")[0]!)).toEqual([1n, 5n]);
  });

  test("resolving takes the newest item, and its damage lands", () => {
    const table = previewScene("stack");
    expect(table.stack.map((entry) => entry.label)).toEqual([
      "Lightning Bolt",
      "Shock",
    ]);
    const you = table.viewerSeatId;
    const life = (snapshot: typeof table) =>
      snapshot.players.find((player) => player.seatId === you)?.life;
    const shocked = previewResolveTop(table);
    expect(shocked.stack.map((entry) => entry.label)).toEqual([
      "Lightning Bolt",
    ]);
    expect(Number(life(shocked))).toBe(Number(life(table)) - 2);
    // The Bolt destroys the creature it targets; both go to graveyards.
    const target = table.stack[0]!.targets[0]!;
    const bolted = previewResolveTop(shocked);
    expect(bolted.stack).toEqual([]);
    expect(target.kind).toBe("object");
    if (target.kind !== "object") return;
    expect(
      bolted.visibleObjects.find((entry) => entry.handle === target.handle)
        ?.zone,
    ).toBe("zone-graveyard-s1");
    expect(playerSnapshotSchema.safeParse(bolted).success).toBe(true);
    expect(playerSnapshotSchema.safeParse(shocked).success).toBe(true);
  });
});

test("the controls reach every legal blocker, planeswalker and player allocation", () => {
  const domain: DamageDomain = {
    kind: "combat-damage",
    sources: [{
      source: "attacker", total: "7", defendingObject: "walker",
      targets: [object("blocker"), object("walker"), { kind: "seat", seatId: alex }],
      trampleLethal: [{ blocker: "blocker", amount: "2" }, { blocker: "walker", amount: "3" }],
    }],
  };
  const source = domain.sources[0]!;
  const initial = startDamage(domain);
  expect(amountsOf(initial, source)).toEqual([2n, 3n, 2n]);
  const pending = [initial];
  const visited = new Set<string>();
  const submitted = new Set<string>();
  while (pending.length) {
    const draft = pending.pop()!;
    const key = amountsOf(draft, source).join(",");
    if (visited.has(key)) continue;
    visited.add(key);
    if (canConfirmDamage(draft, domain)) submitted.add(key);
    for (const index of [0, 1, 2]) {
      for (const delta of [-1, 1] as const) {
        pending.push(adjustDamage(draft, domain, source.source, index, delta));
      }
    }
  }
  const legal = new Set<string>();
  for (let blocker = 2; blocker <= 7; blocker++) {
    for (let loyalty = 0; loyalty <= 7 - blocker; loyalty++) {
      const player = 7 - blocker - loyalty;
      if (player === 0 || loyalty >= 3) legal.add([blocker, loyalty, player].join(","));
    }
  }
  expect(submitted).toEqual(legal);
});

test("a damage split beyond safe integers keeps all digits through suggestion, editing and submission", () => {
  const table = previewScene("trample");
  const decision = table.decisions[0]!;
  if (decision.domain.kind !== "combat-damage") throw Error("Expected combat damage");
  const domain = decision.domain;
  const source = domain.sources[0]!;
  const floor = 9007199254740993n;
  const overflow = 10n ** 40n;
  source.total = String(floor + overflow);
  source.trampleLethal![0]!.amount = String(floor);
  expect(playerSnapshotSchema.safeParse(table).success).toBe(true);
  const draft = startDamage(domain);
  expect(canConfirmDamage(draft, domain)).toBe(true);
  const blocker = source.targets.findIndex(t => t.kind === "object");
  const player = source.targets.findIndex(t => t.kind === "seat");
  expect(amountsOf(draft, source)[blocker]).toBe(floor);
  expect(amountsOf(draft, source)[player]).toBe(overflow);
  const moved = adjustDamage(draft, domain, source.source, blocker, 1);
  expect(amountsOf(moved, source)[player]).toBe(overflow - 1n);
  expect(amountsOf(moved, source)[blocker]).toBe(floor + 1n);
  expect(canConfirmDamage(moved, domain)).toBe(true);
  const short = adjustDamage(draft, domain, source.source, blocker, -1);
  expect(canConfirmDamage(short, domain)).toBe(false);
  expect(canPlus(short, source, player)).toBe(false);
  const accepts = (assignments: ReturnType<typeof damageAssignments>) => validPlayerChoice(decision, {
    requestId: "00000000-0000-4000-8000-000000000301",
    basis: decision.basis,
    action: { kind: "choose", decision: decision.decision, response: { kind: "combat-damage", assignments } },
  }, table.viewerSeatId, table.players.map(p => p.seatId));
  expect(accepts(damageAssignments(short, domain))).toBe(false);
  expect(accepts(damageAssignments(moved, domain))).toBe(true);
  const edited = setDamageAmount(draft, domain, source.source, player, "5");
  expect(canConfirmDamage(edited, domain)).toBe(false);
  const final = setDamageAmount(edited, domain, source.source, blocker, String(floor + overflow - 5n));
  const rows = damageAssignments(final, domain);
  expect(canConfirmDamage(final, domain)).toBe(true);
  expect(accepts(rows)).toBe(true);
  expect(rows.find(r => r.target.kind === "seat")?.amount).toBe("5");
  expect(rows.find(r => r.target.kind === "object")?.amount).toBe(String(floor + overflow - 5n));
  for (const text of ["-1", "1e5", "3.2", String(floor + overflow + 1n)]) {
    expect(setDamageAmount(final, domain, source.source, player, text)).toBe(final);
  }
  const changed = structuredClone(domain);
  changed.sources[0]!.total = String(floor + overflow + 1n);
  const reset = reconcileDamage(final, domain, changed);
  expect(reset.changed).toBe(true);
  expect(amountsOf(reset.draft, changed.sources[0]!)[player]).toBe(overflow + 1n);
});

test("every legal split is reachable without mixing the ordinary and unblocked routes", () => {
  const seat = { kind: "seat" as const, seatId: alex };
  const a = object("a"), b = object("b");
  for (const rule of ["blocked", "trample", "walker"]) {
    const source: DamageDomain["sources"][number] = {
      source: "source", total: "5", targets: [a, b, seat],
      alternative: rule === "walker"
        ? { ordinary: [a, b], unblocked: [b, seat], loyalty: "3" }
        : { ordinary: rule === "trample" ? [a, b, seat] : [a, b], unblocked: [seat] },
      ...(rule === "walker"
        ? { defendingObject: "b", trampleLethal: [{ blocker: "a", amount: "3" }] }
        : rule === "trample"
          ? { trampleLethal: [{ blocker: "a", amount: "1" }, { blocker: "b", amount: "2" }] }
          : {}),
    };
    const domain: DamageDomain = { kind: "combat-damage", sources: [source] };
    const start = startDamage(domain);
    const expected = new Set<string>(), reached = new Set<string>(), visited = new Set<string>();
    for (let one = 0; one <= 5; one++) {
      for (let two = 0; two <= 5 - one; two++) {
        const player = 5 - one - two;
        const legal = rule === "walker"
          ? (one === 0 && two >= 3) || (player === 0 && one >= 3)
          : player === 0 || player === 5 || (rule === "trample" && one >= 1 && two >= 2);
        const amounts = [BigInt(one), BigInt(two), BigInt(player)];
        if (legal) expected.add(amounts.join(","));
        expect(canConfirmDamage({ ...start, amounts: new Map([[source.source, amounts]]) }, domain)).toBe(legal);
      }
    }
    const pending = [start];
    while (pending.length) {
      const current = pending.pop()!;
      const key = amountsOf(current, source).join(",");
      if (visited.has(key)) continue;
      visited.add(key);
      if (canConfirmDamage(current, domain)) reached.add(key);
      for (let position = 0; position < 3; position++) {
        for (const change of [-1, 1] as const) {
          pending.push(adjustDamage(current, domain, source.source, position, change));
        }
      }
    }
    expect([...reached].sort()).toEqual([...expected].sort());
    if (rule === "blocked") {
      const bypass = adjustDamage(start, domain, source.source, 2, 1);
      expect(amountsOf(bypass, source)).toEqual([0n, 0n, 5n]);
    }
  }
});
