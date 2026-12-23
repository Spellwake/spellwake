import { expect, test } from "bun:test";
import {
  playerCastOfferSchema, playerCommandSchema, playerTargetPageRequestSchema, playerTargetPageSchema,
  type PlayerSnapshot, type PlayerTarget,
} from "@spellwake/application-contracts";
import { backCast, beginCast, castTargets, chooseCastTarget, finishCastGroup, mapCastOffers } from "../match/cast-draft";
import { expandTargetPage, readContinuations } from "../match/target-pages";
import { paymentOffer } from "../match/automatic-payment";

function sample() {
  const a: PlayerTarget = { kind: "object", handle: "one" };
  const b: PlayerTarget = { kind: "object", handle: "two" };
  const row = (first: PlayerTarget, last: PlayerTarget) => [
    ...Array.from({ length: 8 }, () => [first]), [last],
  ];
  const late = row(b, a);
  const focused = late.map((_, i) => {
    const prefix = [...late.slice(0, i), []];
    const witnesses = (i === 8 ? [a] : [a, b]).map(next => {
      const chosen = i === 0 && next === a ? row(a, b) : row(b, a);
      chosen[i] = [next];
      return chosen;
    });
    return { prefix, pages: [{ plans: witnesses, cursor: null }] };
  });
  return {
    basis: {
      gameId: "f4444444-4444-4444-8444-444444444444",
      contextId: "f5555555-5555-4555-8555-555555555555", epoch: "0", revision: "4",
    },
    viewerSeatId: "f6666666-6666-4666-8666-666666666666",
    offer: { source: "source", useSlotTargets: true, targetPlans: [row(a, b)], targetQuery: 0 },
    focused, late,
  };
}

test("a ninth group follows the original first pick through undo, payment and submission", async () => {
  const path = process.env.SPELLWAKE_WIDE_GROUP_OUTPUT;
  const { basis, viewerSeatId, offer: input, focused, late }: ReturnType<typeof sample> =
    path ? await Bun.file(path).json() : sample();
  const offer = playerCastOfferSchema.parse(input);
  const query = offer.targetQuery!;
  expect(offer.targetPlans).not.toContainEqual(late);
  const base = { basis, viewerSeatId, castOffers: [offer], visibleObjects: [] } as unknown as PlayerSnapshot;
  const started = beginCast(mapCastOffers([offer], true), offer.source);
  if (started.kind !== "draft") throw Error("Missing grouped offer");
  let draft = started.draft;
  for (const [index, { prefix, pages }] of focused.entries()) {
    expect(draft.groups).toEqual(prefix);
    let view = base;
    let cursor = 0;
    await readContinuations(base, { query, groups: prefix }, async request => {
      expect(playerTargetPageRequestSchema.parse(request).prefix).toEqual(prefix);
      return playerTargetPageSchema.parse({ basis, viewerSeatId, query, ...pages[cursor++] });
    }, plans => { view = expandTargetPage(base, query, plans); }, new AbortController().signal);
    const offers = mapCastOffers(view.castOffers!, true);
    const available = castTargets(offers, draft);
    expect(available).toHaveLength(index === 8 ? 1 : 2);
    if (index === 8) {
      expect(chooseCastTarget(offers, draft, late[0]![0]!).kind).toBe("ignored");
      expect(finishCastGroup(offers[0]!, draft).kind).toBe("ignored");
    }
    const picked = chooseCastTarget(offers, draft, late[index]![0]!);
    if (picked.kind !== "draft") throw Error("Missing next click");
    const undo = backCast(picked.draft);
    if (undo.kind !== "draft") throw Error("Missing undo");
    expect(undo.draft.groups).toEqual(prefix);
    const next = finishCastGroup(offers[0]!, picked.draft);
    if (index < 8) {
      if (next.kind !== "draft") throw Error("Premature submission");
      draft = next.draft;
    } else {
      if (next.kind !== "submit" || next.action.kind !== "cast-with-resources") throw Error("Missing cast");
      expect(next.action.slotTargets).toEqual(late);
      expect(paymentOffer(view, next.action)).toBeTruthy();
      expect(playerCommandSchema.safeParse({ requestId: viewerSeatId, basis, action: next.action }).success).toBe(true);
    }
  }
  expect(focused).toHaveLength(9);
});

test("wide continuations use the command envelope and reject overlong input", () => {
  const { basis, viewerSeatId, offer, late } = sample();
  const cursor = { picks: late.map(() => [0]), slot: 9, next: 0, triedEnd: false };
  const request = { basis, viewerSeatId, query: 0, prefix: late, cursor };
  expect(playerTargetPageRequestSchema.safeParse(request).success).toBe(true);
  const tooMany = Array.from({ length: 1001 }, () => []);
  expect(playerCastOfferSchema.safeParse({ ...offer, targetPlans: [tooMany] }).success).toBe(false);
  expect(playerTargetPageRequestSchema.safeParse({ ...request, prefix: tooMany }).success).toBe(false);
  expect(playerTargetPageRequestSchema.safeParse({ ...request, cursor: { ...cursor, picks: tooMany } }).success).toBe(false);
  expect(playerTargetPageRequestSchema.safeParse({ ...request, cursor: { ...cursor, slot: 1001 } }).success).toBe(false);
});
