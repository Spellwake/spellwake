import { describe, expect, test } from "bun:test";
import {
  playerSnapshotSchema,
  validPlayerChoice,
} from "@spellwake/application-contracts";
import {
  adjustDamage,
  amountsOf,
  applySuggestedDamage,
  canConfirmDamage,
  canMinus,
  canPlus,
  damageAssignments,
  damageProbeStatus,
  reconcileDamage,
  selectSource,
  setDamageAmount,
  sourceComplete,
  startDamage,
  type DamageDomain,
  type DamageProbe,
} from "../match/damage-draft";
import {
  PREVIEW_SEATS,
  previewResolveTop,
  previewScene,
  type PreviewScene,
} from "../match/preview-table";

const object = (handle: string) => ({ kind: "object" as const, handle });
const alex = PREVIEW_SEATS[1].seatId;

const makeProbe = (
  canSubmit: boolean,
  extra: Partial<DamageProbe> = {},
): DamageProbe => ({
  viewerSeatId: PREVIEW_SEATS[0].seatId,
  basis: {
    gameId: PREVIEW_SEATS[0].seatId,
    contextId: PREVIEW_SEATS[1].seatId,
    epoch: "0",
    revision: "1",
  },
  requestId: PREVIEW_SEATS[0].seatId,
  kind: "combat-damage",
  decision: "dmg",
  canSubmit,
  suggestedAssignments: [],
  assignedTotals: [],
  remainingDamage: [],
  ...extra,
});

const split: DamageDomain = {
  kind: "combat-damage",
  sources: [
    { source: "angel", targets: [object("a"), object("b")], total: "4" },
  ],
};
const two: DamageDomain = {
  kind: "combat-damage",
  sources: [
    { source: "angel", targets: [object("a"), object("b")], total: "4" },
    { source: "bears", targets: [object("c"), object("d")], total: "2" },
  ],
};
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

describe("thin UI damage state + engine /decision-probe(combat-damage)", () => {
  test("initializes all points on first target and applies engine suggestedAssignments cleanly", () => {
    const draft = startDamage(split);
    expect(amounts(split, draft)).toEqual([4n, 0n]);
    expect(draft.active).toBe("angel");
    expect(canConfirmDamage(draft, split)).toBe(true);

    const applied = applySuggestedDamage(trample, [
      { source: "dreadmaw", target: object("a"), amount: "4" },
      { source: "dreadmaw", target: { kind: "seat", seatId: alex }, amount: "2" },
    ]);
    expect(amounts(trample, applied)).toEqual([4n, 2n]);
    expect(canConfirmDamage(applied, trample, makeProbe(true))).toBe(true);
  });

  test("engine probe gates trample/route confirmation and supplies structured status", () => {
    const draft = startDamage(trample);
    const badTrample = makeProbe(false, {
      trampleDeficits: [
        {
          source: "dreadmaw",
          blocker: "a",
          required: "4",
          assigned: "3",
          missing: "1",
        },
      ],
    });
    expect(canConfirmDamage(draft, trample, badTrample)).toBe(false);
    expect(damageProbeStatus(badTrample)).toBe(
      "Assign at least 4 lethal damage to blocker before trampling",
    );
    expect(
      damageProbeStatus(
        makeProbe(false, {
          reasons: [
            { kind: "mixed-unblocked-and-ordinary-route", source: "dreadmaw" },
          ],
        }),
      ),
    ).toBe("Assign damage to blockers or unblocked defender, not both");
  });

  test("a single-recipient source moves all points together", () => {
    const source = { ...split.sources[0]!, singleRecipientOnly: true };
    const domain = { ...split, sources: [source] };
    const draft = startDamage(domain);
    expect(canMinus(draft, source, 0)).toBe(false);
    const moved = adjustDamage(draft, domain, "angel", 1, 1);
    expect(amountsOf(moved, source)).toEqual([0n, 4n]);
    expect(canConfirmDamage(moved, domain)).toBe(true);
    expect(
      canConfirmDamage(
        { ...draft, amounts: new Map([["angel", [2n, 2n]]]) },
        domain,
      ),
    ).toBe(false);
  });
});

describe("pressing minus and plus", () => {
  test("plus on a full split moves one point from another target", () => {
    const once = press(split, [["angel", 1, 1]]);
    expect(amounts(split, once)).toEqual([3n, 1n]);
    expect(amounts(split, press(split, [["angel", 1, 1]], once))).toEqual([
      2n,
      2n,
    ]);
  });

  test("minus leaves a point unassigned, and Confirm waits for it", () => {
    const draft = press(split, [["angel", 0, -1]]);
    expect(amounts(split, draft)).toEqual([3n, 0n]);
    expect(canConfirmDamage(draft, split)).toBe(false);
    expect(amounts(split, press(split, [["angel", 1, 1]], draft))).toEqual([
      3n,
      1n,
    ]);
    expect(amounts(split, press(split, [["angel", 0, 1]], draft))).toEqual([
      4n,
      0n,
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
    expect(amounts(three, press(three, [["angel", 2, 1]], second))).toEqual([
      3n,
      0n,
      1n,
    ]);
  });
});

describe("several sources", () => {
  test("each keeps its own split, and no point crosses between them", () => {
    const start = startDamage(two);
    const bears = selectSource(start, two, "bears");
    expect(bears.active).toBe("bears");
    const edited = press(two, [["bears", 1, 1]], bears);
    expect(amounts(two, edited, 0)).toEqual([4n, 0n]);
    expect(amounts(two, edited, 1)).toEqual([1n, 1n]);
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

describe("what Confirm sends", () => {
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

  test("every source together, with no row for a target given nothing", () => {
    const draft = press(two, [["bears", 1, 1]]);
    expect(damageAssignments(draft, two)).toEqual([
      { source: "angel", target: object("a"), amount: "4" },
      { source: "bears", target: object("c"), amount: "1" },
      { source: "bears", target: object("d"), amount: "1" },
    ]);
  });

  test("splits pass structural wire validation", () => {
    expect(accepted("damage")).toBe(true);
    expect(accepted("damage", [["0", 1, 1]])).toBe(true);
    expect(accepted("damage-two", [["1", 1, 1]])).toBe(true);
    expect(accepted("trample")).toBe(true);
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

  test("a source whose targets changed resets cleanly", () => {
    const draft = selectSource(press(two, [["angel", 1, 1]]), two, "bears");
    const next: DamageDomain = {
      kind: "combat-damage",
      sources: [{ source: "angel", targets: [object("a")], total: "4" }],
    };
    const result = reconcileDamage(draft, two, next);
    expect(result.changed).toBe(true);
    expect(amounts(next, result.draft)).toEqual([4n]);
    expect(result.draft.active).toBe("angel");
  });
});

test("direct decimal entry preserves arbitrary-precision BigInt amounts", () => {
  const floor = 9007199254740993n;
  const overflow = 10n ** 40n;
  const domain: DamageDomain = {
    kind: "combat-damage",
    sources: [
      {
        source: "dreadmaw",
        targets: [object("a"), { kind: "seat", seatId: alex }],
        total: String(floor + overflow),
      },
    ],
  };
  const draft = startDamage(domain);
  const edited = setDamageAmount(draft, domain, "dreadmaw", 1, "5");
  expect(canConfirmDamage(edited, domain)).toBe(false);
  const final = setDamageAmount(
    edited,
    domain,
    "dreadmaw",
    0,
    String(floor + overflow - 5n),
  );
  expect(canConfirmDamage(final, domain)).toBe(true);
  const rows = damageAssignments(final, domain);
  expect(rows.find((r) => r.target.kind === "seat")?.amount).toBe("5");
  expect(rows.find((r) => r.target.kind === "object")?.amount).toBe(
    String(floor + overflow - 5n),
  );
  for (const text of ["-1", "1e5", "3.2", String(floor + overflow + 1n)]) {
    expect(setDamageAmount(final, domain, "dreadmaw", 1, text)).toBe(final);
  }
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
