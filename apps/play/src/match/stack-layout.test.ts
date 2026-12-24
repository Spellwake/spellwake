import { describe, expect, it } from "bun:test";
import { beginCast, type CastDraft, type CastOffer } from "./cast-draft";
import {
  castOriginAtRelease,
  pendingInView,
  PENDING_STACK_HANDLE,
  remainingPaymentSources,
  STACK_CARD,
  STACK_PEEK,
  stackColumn,
  stackDetails,
  stackFaceHandle,
  stackIdentity,
  stackTag,
  stackLink,
  stackVisibleBand,
  submittedSpell,
} from "./stack-layout";

describe("the right-hand card column", () => {
  const bounds = { width: 1440, height: 900, ceiling: 102, floor: 755, anchor: { center: 1318 }, availableWidth: 198 };
  it("positions the stack comfortably in the upper-center of the rail without counting the caption", () => {
    const { stack } = stackColumn({ ...bounds, count: 1, casting: false });
    expect(stack.y).toBeGreaterThanOrEqual(bounds.ceiling);
    expect(stack.y + STACK_CARD.height * stack.scale).toBeLessThanOrEqual(bounds.floor);
    expect(stack.x + STACK_CARD.width * stack.scale / 2).toBeCloseTo(bounds.anchor.center);
  });

  it("separates Casting and Stack destinations even when the stack is empty across desktop, short landscape, and portrait", () => {
    const { cast } = stackColumn({ ...bounds, count: 0, casting: true });
    const { stack } = stackColumn({ ...bounds, count: 1, casting: false });
    expect(stack.x).toBeCloseTo(cast.x);
    expect(stack.scale).toBeCloseTo(cast.scale);
    expect(cast.y - stack.y).toBeGreaterThan(80);

    // Short landscape (800x480) & compact portrait (390x844) must never collide or invert!
    const shortLandscape = { width: 800, height: 480, ceiling: 60, floor: 300, anchor: { right: 640 }, availableWidth: 160 };
    const slCast = stackColumn({ ...shortLandscape, count: 0, casting: true }).cast;
    const slStack = stackColumn({ ...shortLandscape, count: 1, casting: false }).stack;
    expect(slCast.y).toBeGreaterThan(slStack.y + 18);

    const portrait = { width: 390, height: 844, ceiling: 156, floor: 520, anchor: { right: 378 }, availableWidth: 111, compact: true };
    const pCast = stackColumn({ ...portrait, count: 0, casting: true }).cast;
    const pStack = stackColumn({ ...portrait, count: 1, casting: false }).stack;
    expect(pCast.y).toBeGreaterThan(pStack.y + 40);
  });

  it("anchors responses to the control row and fits every title above them", () => {
    for (const count of [1, 2, 6, 14]) {
      const { stack, cast } = stackColumn({ ...bounds, count, casting: true });
      expect(stack.x).toBe(cast.x);
      expect(stack.scale).toBe(cast.scale);
      expect(cast.y + STACK_CARD.height * cast.scale).toBeCloseTo(bounds.floor);
      const exposed = Math.min(count - 1, STACK_PEEK.most) * STACK_PEEK.y;
      expect(stack.y).toBeGreaterThanOrEqual(bounds.ceiling - 0.01);
      expect(stack.y + (STACK_CARD.height + exposed) * stack.scale).toBeLessThan(cast.y - 34);
    }
  });

  it("keeps both faces available in portrait during a response", () => {
    const phone = { width: 390, height: 844, floor: 570, ceiling: 156, anchor: { right: 378 }, availableWidth: 111, count: 2, compact: true };
    expect(stackColumn({ ...phone, casting: false }).stack.compactStack).toBeDefined();
    const { stack, cast } = stackColumn({ ...phone, casting: true });
    expect(stack.compactStack).toBeUndefined();
    expect(stack.y).toBeLessThan(cast.y);
    expect(stack.x + STACK_CARD.width * stack.scale).toBeCloseTo(phone.anchor.right);
  });
});

it("starts the flight at the painted face and falls back to a coalesced drop", () => {
  expect(castOriginAtRelease({ left: 60, top: 40, width: 240, height: 330 }, 192, 209))
    .toEqual({ x: 180, y: 205, width: 240 });
  expect(castOriginAtRelease(undefined, 192, 209)).toEqual({ x: 192, y: 209 });
});

const offer: CastOffer = {
  source: "spell",
  targets: null,
  cost: "{2}{R}",
  payment: "automatic",
  paySources: ["a", "b"],
};
it("follows public copies for art without reusing the original target or losing X", () => {
  const original = { handle: "spell", controllerSeatId: "seat", sourceObject: "card",
    targets: [], label: "Spell", unavailableTargets: "0" };
  const copy = { ...original, handle: "copy", sourceObject: null, copyOf: original.handle };
  const again = { ...copy, handle: "again", copyOf: copy.handle };
  expect(stackFaceHandle([original, copy, again], again)).toBe("card");
  expect(stackFaceHandle([copy, again], again)).toBeNull();
  expect(stackFaceHandle([{ ...copy, copyOf: again.handle }, again], again)).toBeNull();
  expect(stackTag(copy)).toBe("Copy");
  expect(stackTag({ ...copy, chosenX: "0" })).toBe("Copy · X = 0");
});

const object = { handle: offer.source, zone: "hand" };
const visible = { viewerSeatId: "viewer", stack: [], visibleObjects: [object] };
const draft: CastDraft = {
  source: object.handle,
  stage: "target",
  step: 0,
  modes: [],
  targets: [],
  shares: [],
};

describe("submitted spell presentation", () => {
  it("keeps variant-specific taps on the pending face", () => {
    const variant = { x: 2, targets: null, cost: "{2}{R}", paySources: ["a", "b", "c"] };
    const pending = submittedSpell({ ...draft, chosenX: 2 }, { ...offer, xChoices: [variant] }, object, "viewer", false);
    expect(pending.entry.chosenX).toBe("2");
    expect(pending.paySources).toEqual(variant.paySources);
  });

  it("keeps a direct cast visible without inventing a target or writing into the snapshot", () => {
    const step = beginCast([offer], object.handle);
    if (step.kind !== "submit") throw Error("expected direct cast");
    const pending = submittedSpell(step.draft, offer, object, "viewer", true);
    expect(pendingInView(pending, visible)).toBe(pending);
    expect(pending.entry.handle).toBe(PENDING_STACK_HANDLE);
    expect(pending.entry.sourceObject).toBe(object.handle);
    expect(pending.entry.targets).toEqual([]);
    expect(visible.stack).toHaveLength(0);
  });

  it("keeps the exact response target through intermediate mana taps", () => {
    const target = { kind: "stack", handle: "older" } as const;
    const pending = submittedSpell(
      { ...draft, targets: [target] },
      { ...offer, targets: [target] },
      object,
      "viewer",
      false,
    );
    const older = {
      ...pending.entry,
      handle: target.handle,
      sourceObject: "other",
      targets: [],
    };
    const view = { ...visible, stack: [older] };
    expect(pendingInView(pending, view)?.entry.targets).toEqual([target]);
    expect(
      remainingPaymentSources(pending.paySources, [
        { handle: "a", tapped: true },
        { handle: "b", tapped: false },
        { handle: "c", tapped: false },
      ]),
    ).toEqual(["b"]);
    expect(
      remainingPaymentSources([], [{ handle: "b", tapped: false }]),
    ).toEqual([]);
  });

  it("preserves divided targets and a mixture of board, seat and spell choices", () => {
    const targets = [
      { kind: "stack", handle: "countered" },
      { kind: "seat", seatId: "other" },
      { kind: "object", handle: "permanent" },
    ] as const;
    const pending = submittedSpell(
      { ...draft, targets },
      offer,
      object,
      "viewer",
      false,
    );
    expect(pending.entry.targets).toEqual([...targets]);
    const divided = submittedSpell(
      {
        ...draft,
        stage: "divide",
        shares: targets.map((target) => ({ target, amount: 1 })),
      },
      {
        ...offer,
        divide: { ask: "Divide", total: 3, minimum: 1, most: 3, targets },
      },
      object,
      "viewer",
      false,
    );
    expect(divided.entry.targets).toEqual([...targets]);
  });

  it("hands off immediately when the object moves or receives a new handle", () => {
    const pending = submittedSpell(draft, offer, object, "viewer", true);
    const authoritative = { ...pending.entry, handle: "stack-accepted" };
    expect(
      pendingInView(pending, { ...visible, stack: [authoritative] }),
    ).toBeNull();
    expect(
      pendingInView(pending, {
        ...visible,
        visibleObjects: [{ ...object, zone: "stack" }],
      }),
    ).toBeNull();
    expect(
      pendingInView(pending, {
        ...visible,
        visibleObjects: [{ handle: "fresh", zone: "stack" }],
        stack: [{ ...authoritative, sourceObject: "fresh" }],
      }),
    ).toBeNull();
    expect(
      pendingInView(pending, { ...visible, viewerSeatId: "next" }),
    ).toBeNull();
    expect(pendingInView(null, visible)).toBeNull();
  });

  it("preserves committed zero X, repeats and unavailable references without leaking handles", () => {
    const { entry } = submittedSpell(draft, offer, object, "viewer", false);
    expect(stackDetails({
      ...entry,
      chosenX: "0",
      modes: [2, 0, 2],
      visibleContributors: ["wolf", "unknown"],
      targets: [{ kind: "seat", seatId: "other" }, { kind: "seat", seatId: "other" }],
      unavailableTargets: "1",
    }, (id) => id === "wolf" ? "Wolf" : undefined, () => "Morgan")).toEqual([
      "X = 0", "Modes 3, 1, 3", "Contributed by Wolf", "Targeting Morgan, Morgan", "1 target unavailable",
    ]);
  });

  it("keeps separate committed values in every target name and never invents a value", () => {
    const { entry } = submittedSpell(draft, offer, object, "viewer", false);
    const stack = ["0", "6", "6"].map((chosenX, i) => ({ ...entry, chosenX, handle: String(i) }));
    expect(stackIdentity(stack, "0", new Map())).toBe("Spell · X = 0 · #3");
    expect(stackIdentity(stack, "1", new Map())).toBe("Spell · X = 6 · #2");
    expect(stackIdentity(stack, "2", new Map())).toBe("Spell · X = 6 · #1");
    expect(stackIdentity(stack, "gone", new Map())).toBeUndefined();
    expect(stackTag(entry)).toBeUndefined();
    expect(stackTag({ ...entry, modes: [2] })).toBe("Mode 3");
    expect(stackTag({ ...entry, modes: [2, 1] })).toBe("2 modes");
  });

  it("centers the link on the exposed stack title and drops clipped targets", () => {
    const card = { top: 70, bottom: 319 };
    expect(stackVisibleBand(card)).toEqual(card);
    expect(stackVisibleBand(card, 104)).toEqual({ top: 70, bottom: 104 });
    const clip = { top: 90, bottom: 402 };
    expect(stackVisibleBand(card, 104, clip)).toEqual({ top: 90, bottom: 104 });
    expect(stackVisibleBand(card, 88, clip)).toBeNull();
  });

  it("bends around the source tag on the way to the next title", () => {
    const source = { left: 1200, top: 260, ...STACK_CARD };
    const target = { ...source, top: 260 - STACK_PEEK.y, height: STACK_PEEK.y };
    const curve = stackLink(source, target);
    expect(curve[3]).toEqual([1289, 243]);
    for (let i = 0; i <= 100; i++) {
      const t = i / 100;
      const u = 1 - t;
      const weights = [u ** 3, 3 * t * u ** 2, 3 * t ** 2 * u, t ** 3];
      const at = (axis: 0 | 1) => curve.reduce((sum, p, j) => sum + p[axis] * weights[j]!, 0);
      if (at(1) >= 260 && at(1) <= 294) expect(at(0)).toBeLessThan(source.left - 80);
    }
  });

  it("links stack card centers and curves clear of overlapping faces", () => {
    const front = { left: 1200, top: 260, width: 178, height: 249 };
    const back = { left: 1160, top: 230, width: 205, height: 280 };
    const [start, first, second, end] = stackLink(front, back);
    expect(start).toEqual([1289, 384.5]);
    expect(end).toEqual([1262.5, 370]);
    expect(first[0]).toBeLessThan(back.left);
    expect(second[0]).toBeLessThan(back.left);
    expect(stackLink({ ...front, left: 8 }, { ...back, left: 8 })[1][0]).toBeGreaterThan(back.width);
  });
});
