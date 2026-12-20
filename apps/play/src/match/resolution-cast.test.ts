import { expect, test } from "bun:test";
import {
  playerChoiceSchema, playerDecisionReferences, playerDecisionSchema, type PlayerDomain,
} from "@spellwake/application-contracts";
import { castFaceReady, castFaceReply, initialCastDraft, type CastFaceDomain } from "./decision-drafts";
import { previewSnapshot } from "./preview-table";
import {
  immediateSpell, resolutionManaOptions, resolutionRoutes, resolutionStages, resolutionTargets,
  resolutionXLimit, toggleResolutionMana,
} from "./resolution-cast";

test("a cast follows the current prompt's visible source through targets and reconnect", () => {
  const card = previewSnapshot(2).visibleObjects.find(object => object.identity.kind === "known")!;
  const objects = [{ ...card, handle: "card" }];
  const domain = {
    kind: "prompt-choice", category: "generic",
    prompt: { kind: "objects", candidates: ["card"], minimum: "0", maximum: "1", hidden: false },
  } satisfies PlayerDomain;
  const offer = (d: PlayerDomain) => immediateSpell({ castingSource: "card", domain: d }, objects);
  expect(offer(domain)).toMatchObject({ handle: "card", offer: true });
  expect(immediateSpell({ domain }, objects)).toBeUndefined();
  expect(offer({ ...domain, category: "search" })).toBeUndefined();
  for (const change of [{ hidden: true }, { minimum: "1" }, { candidates: ["a", "b"] }]) {
    expect(offer({ ...domain, prompt: { ...domain.prompt, ...change } })).toBeUndefined();
  }
  const next = {
    castingSource: "new",
    domain: { ...domain, prompt: { kind: "targets" as const, candidates: [seat], minimum: "1", maximum: "1" } },
  };
  expect(immediateSpell(next, objects)).toBeUndefined();
  expect(immediateSpell(next, [{ ...card, handle: "new", identity: { kind: "concealed" } }])).toBeUndefined();
  expect(immediateSpell(next, [...objects, { ...card, handle: "new" }])).toMatchObject({
    handle: "new", offer: false,
  });
});

const base = { spell: "spell", targetRequired: false, targets: [] };
const face = { ...base, kind: "cascade-cast" } satisfies CastFaceDomain;
const impulse = { ...base, kind: "impulse-cast", generic: "0", required: [] } satisfies CastFaceDomain;
const describe = () => ({ name: "Left // Right" });
const seat = { kind: "seat", seatId: "opponent" } as const;

test("the link on a target prompt must resolve to a visible object even without cast offers", () => {
  const viewer = "00000000-0000-0000-0000-000000000001";
  const prompt = playerDecisionSchema.parse({
    decision: "d", castingSource: "spell", kind: "prompt-choice", visibility: "responding-seat",
    basis: { gameId: viewer, contextId: "00000000-0000-0000-0000-000000000002", epoch: "1", revision: "3" },
    respondingSeatIds: [viewer], deadlineAt: null,
    domain: {
      kind: "prompt-choice", category: "generic",
      prompt: { kind: "targets", candidates: [{ kind: "seat", seatId: viewer }], minimum: "1", maximum: "1" },
    },
  });
  expect(playerDecisionReferences(prompt, new Set(["spell"]), new Set(), [viewer])).toBe(true);
  expect(playerDecisionReferences(prompt, new Set(["parent"]), new Set(), [viewer])).toBe(false);
});

test("the same optional offer preserves the selected face, even when only the other half is legal", () => {
  for (const left of [null, face]) {
    const split = { kind: "split-cast", left, right: face } satisfies PlayerDomain;
    const adventure = { kind: "adventure-cast", normal: left, adventure: face } satisfies PlayerDomain;
    const halves = resolutionRoutes(split, describe);
    const routes = resolutionRoutes(adventure, describe);
    expect(halves.map(route => route.id)).toEqual(left ? ["left", "right"] : ["right"]);
    expect(routes.map(route => route.id)).toEqual(left ? ["normal", "adventure"] : ["adventure"]);
    for (const route of [...halves, ...routes]) {
      const draft = initialCastDraft(route.face);
      expect(resolutionStages(route.face, draft)).toEqual([]);
      const reply = playerChoiceSchema.parse(castFaceReply(route.face, draft, [], route.variant));
      expect(reply.kind).toBe("cascade-cast");
      if (route.id === "adventure") expect(reply).toMatchObject({ adventure: true });
      else if (route.id !== "normal") expect(reply).toMatchObject({ face: "split-" + route.id });
    }
  }
});

test("a new alternate price bypasses the old hybrid and target choices", () => {
  const offer = {
    ...impulse, allowsAlternative: true, alternativeTargetless: true,
    alternativePrice: { generic: "1", required: [] },
    required: [{ color: "white", amount: "1" }],
    hybridSymbols: [{ first: "white", alternateColor: "blue", phyrexian: true }],
    targetRequired: true, targets: [seat],
  } satisfies CastFaceDomain;
  const draft = initialCastDraft(offer);
  expect(resolutionStages(offer, draft)).toEqual(["cost", { symbol: 0 }, { row: 0 }, "payment"]);
  draft.hybridChoices[0] = "third";
  expect(resolutionStages(offer, draft)).toEqual(["cost", { symbol: 0 }, { row: 0 }]);
  draft.useAlternative = true;
  draft.target = seat;
  expect(resolutionStages(offer, draft)).toEqual(["cost", "payment"]);
  const reply = castFaceReply(offer, draft, [{ color: "green", amount: 1 }]);
  expect(reply).toMatchObject({ useAlternative: true, target: null });
  expect(reply).not.toHaveProperty("hybridChoices");
});

test("resolution X counts a dual source once and uses the number of payable X symbols", () => {
  const offer = { ...impulse, allowsX: true, xManaSymbols: 2, generic: "1" };
  const draft = initialCastDraft(offer);
  const pool = [{ color: "red", amount: 3 }];
  const options = resolutionManaOptions([{
    source: "land", ability: "tap", name: "Dual", label: "Tap",
    castMana: [
      { chosenColor: "blue", produces: [{ color: "blue", amount: "2" }] },
      { chosenColor: "green", produces: [{ color: "green", amount: "2" }] },
    ],
  }]);
  expect(resolutionXLimit(offer, draft, [], [])).toBe(0);
  expect(resolutionXLimit(offer, draft, pool, options)).toBe(2);
  expect(resolutionXLimit({ ...offer, xManaSymbols: 0 }, draft, pool, options))
    .toBe(Number.MAX_SAFE_INTEGER);
  const [blue, green] = options;
  const first = toggleResolutionMana(options, [], blue!.id);
  const second = toggleResolutionMana(options, first, green!.id);
  expect(first).toEqual([blue!.id]);
  expect(second).toEqual([green!.id]);
  expect(toggleResolutionMana(options, second, green!.id)).toEqual([]);
  const paid = castFaceReply(offer, { ...draft, chosenX: "2" }, pool, undefined, [green!]);
  expect(paid).toMatchObject({ chosenX: "2", manaAbilities: [
    { source: "land", ability: "tap", color: "green" },
  ] });
});

test("repeated selected modes each retain their own target", () => {
  const second = { kind: "object", handle: "other" } as const;
  const offer = {
    ...impulse,
    modes: { minimum: 2, maximum: 2, allowRepeat: true,
      modes: [{ index: 0, targetRequired: true, targets: [seat, second] }] },
  } satisfies CastFaceDomain;
  const draft = initialCastDraft(offer);
  draft.modes = [{ mode: 0, targets: [] }, { mode: 0, targets: [] }];
  expect(resolutionStages(offer, draft)).toEqual(["modes", { row: 0 }, { row: 1 }]);
  const complete = resolutionTargets(offer, draft)!.update([[seat], [second]], []);
  expect(castFaceReady(offer, complete)).toBe(true);
  expect(castFaceReply(offer, complete, [])).toMatchObject({
    modes: [{ mode: 0, target: seat }, { mode: 0, target: second }],
  });
});
