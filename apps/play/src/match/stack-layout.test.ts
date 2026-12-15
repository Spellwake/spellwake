import { describe, expect, it } from "bun:test";
import { beginCast, type CastDraft, type CastOffer } from "./cast-draft";
import {
  castOriginAtRelease,
  pendingInView,
  PENDING_STACK_HANDLE,
  remainingPaymentSources,
  stackLink,
  submittedSpell,
} from "./stack-layout";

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

  it("arcs over the exposed corner of the older face and stays on screen", () => {
    const front = { left: 1200, top: 260, width: 178 };
    const back = { left: 1160, top: 230, width: 205 };
    const [start, first, second, end] = stackLink(front, back);
    expect(start[0]).toBeGreaterThan(front.left);
    expect(first[1]).toBeLessThan(back.top);
    expect(second[1]).toBeLessThan(back.top);
    expect(end[0]).toBeLessThan(front.left);
    expect(end[1]).toBeLessThan(front.top);
    expect(
      stackLink({ ...front, top: 55 }, { ...back, top: 30 })[1][1],
    ).toBeGreaterThanOrEqual(0);
  });
});
