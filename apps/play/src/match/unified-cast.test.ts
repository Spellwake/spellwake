import { describe, expect, test } from "bun:test";
import {
  playerChoiceSchema,
  playerCommandSchema,
  playerDecisionSchema,
  validPlayerChoice,
  type PlayerDomain,
  type PlayerSnapshot,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import {
  beginCast,
  chooseCastCostOption,
  chooseCastMode,
  chooseCastTarget,
  chooseCastX,
  confirmCastModes,
  immediateSpell,
  payCast,
  resolutionCastReply,
  resolutionDecisionToCastOffer,
  toggleResolutionManaChoice,
  type CastStep,
} from "./cast-draft";

const VIEWER = "11111111-1111-4111-8111-111111111111";
const OPPONENT = "22222222-2222-4222-8222-222222222222";
const BASIS = { gameId: VIEWER, contextId: OPPONENT, epoch: "0", revision: "1" };
const obj = (handle: string): PlayerTarget => ({ kind: "object", handle });

function makeSnapshot(manaPool: { color: "white" | "blue" | "black" | "red" | "green" | "colourless"; amount: string }[] = []): Pick<PlayerSnapshot, "players" | "viewerSeatId" | "visibleObjects"> {
  return {
    viewerSeatId: VIEWER,
    players: [
      {
        seatId: VIEWER,
        life: "20",
        poison: "0",
        counters: [],
        manaPool,
        handCount: "0",
        libraryCount: "40",
        eliminated: false,
      },
    ],
    visibleObjects: [],
  };
}

function wireValid(domain: PlayerDomain, reply: ReturnType<typeof resolutionCastReply>): boolean {
  const decision = playerDecisionSchema.parse({
    decision: "dec-cast",
    basis: BASIS,
    respondingSeatIds: [VIEWER],
    visibility: "responding-seat",
    kind: "optional-effect",
    deadlineAt: null,
    domain,
  });
  const parsed = playerChoiceSchema.parse(reply);
  const cmd = playerCommandSchema.parse({
    requestId: VIEWER,
    basis: BASIS,
    action: { kind: "choose", decision: "dec-cast", response: parsed },
  });
  return validPlayerChoice(decision, cmd, VIEWER, [VIEWER, OPPONENT]);
}

function expectDraft(step: CastStep) {
  if (step.kind !== "draft") throw new Error(`Expected draft, got ${step.kind}`);
  return step.draft;
}

describe("unified priority + mid-resolution casting pipeline in cast-draft.ts", () => {
  test("impulse-cast with X and target runs through the shared CastDraft pipeline", () => {
    const domain: Extract<PlayerDomain, { kind: "impulse-cast" }> = {
      kind: "impulse-cast",
      spell: "sp-blaze",
      targetRequired: true,
      targets: [obj("t1"), obj("t2")],
      generic: "0",
      required: [{ color: "red", amount: "1" }],
      allowsX: true,
    };
    const snap = makeSnapshot([{ color: "red", amount: "4" }]);
    const { offer, routes } = resolutionDecisionToCastOffer(
      domain,
      snap,
      () => ({ name: "Blaze" }),
      [],
    )!;
    const offers = [offer];
    const d1 = expectDraft(beginCast(offers, offer.source));
    expect(d1.stage).toBe("choose-x");
    const d2 = expectDraft(chooseCastX(offers, d1, 3));
    expect(d2.stage).toBe("target");
    const d3 = expectDraft(chooseCastTarget(offers, d2, obj("t2")));
    expect(d3.stage).toBe("payment");
    const done = payCast(offers, d3);
    expect(done.kind).toBe("submit");
    if (done.kind !== "submit") return;
    const reply = resolutionCastReply(domain, offer, done.draft, routes, snap, []);
    expect(reply).toMatchObject({
      kind: "impulse-cast",
      chosenX: "3",
      target: obj("t2"),
      payment: { spend: [{ color: "red", amount: "4" }] },
    });
    expect(wireValid(domain, reply)).toBe(true);
  });

  test("madness-cast with atomic color-choice manaAbilities produces a valid wire reply", () => {
    const domain: Extract<PlayerDomain, { kind: "madness-cast" }> = {
      kind: "madness-cast",
      spell: "sp-wurm",
      targetRequired: false,
      targets: [],
      generic: "0",
      required: [{ color: "green", amount: "1" }],
    };
    const snap = makeSnapshot([]);
    const manaChoice = {
      id: '["land-1","tap-1",0]',
      source: "land-1",
      ability: "tap-1",
      name: "Forest",
      label: "Tap Forest",
      output: {
        chosenColor: "green" as const,
        produces: [{ color: "green" as const, amount: "1" }],
      },
    };
    const selectedIds = toggleResolutionManaChoice([manaChoice], [], manaChoice.id);
    expect(selectedIds).toEqual([manaChoice.id]);
    const selected = [manaChoice].filter((c) => selectedIds.includes(c.id));
    const { offer, routes } = resolutionDecisionToCastOffer(
      domain,
      snap,
      () => ({ name: "Arrogant Wurm" }),
      [manaChoice],
    )!;
    const d1 = expectDraft(beginCast([offer], offer.source));
    expect(d1.stage).toBe("payment");
    const reply = resolutionCastReply(domain, offer, d1, routes, snap, selected);
    expect(reply).toMatchObject({
      kind: "madness-cast",
      payment: { spend: [{ color: "green", amount: "1" }] },
      manaAbilities: [{ source: "land-1", ability: "tap-1", color: "green" }],
    });
    expect(wireValid(domain, reply)).toBe(true);
  });

  test("split-cast and adventure-cast route through shared costOptions", () => {
    const split: Extract<PlayerDomain, { kind: "split-cast" }> = {
      kind: "split-cast",
      left: {
        kind: "cascade-cast",
        spell: "sp-split",
        targetRequired: false,
        targets: [],
      },
      right: {
        kind: "cascade-cast",
        spell: "sp-split",
        targetRequired: true,
        targets: [obj("t1")],
      },
    };
    const snap = makeSnapshot();
    const { offer, routes } = resolutionDecisionToCastOffer(
      split,
      snap,
      () => ({ name: "Fire // Ice" }),
      [],
    )!;
    const d1 = expectDraft(beginCast([offer], offer.source));
    expect(d1.stage).toBe("cost-option");
    const d2 = expectDraft(chooseCastCostOption([offer], d1, "right"));
    const done = chooseCastTarget([offer], d2, obj("t1"));
    expect(done.kind).toBe("submit");
    if (done.kind !== "submit") return;
    const reply = resolutionCastReply(split, offer, done.draft, routes, snap, []);
    expect(reply).toMatchObject({
      kind: "cascade-cast",
      face: "split-right",
      target: obj("t1"),
    });
    expect(wireValid(split, reply)).toBe(true);
  });

  test("free untargeted rebound/cascade/suspended casts expose immediateSpell handle", () => {
    const spellObj: PlayerSnapshot["visibleObjects"][number] = {
      handle: "sp-free",
      zone: "z:exile",
      ownerSeatId: VIEWER,
      controllerSeatId: VIEWER,
      identity: {
        kind: "known",
        definitionId: null,
        printingId: null,
        characteristics: {
          name: "Free Spell",
          typeLine: "Instant",
          rulesText: "Draw a card.",
          manaCost: null,
          printedPower: null,
          printedToughness: null,
          printedLoyalty: null,
        },
        currentNames: ["Free Spell"],
      },
      tapped: false,
      publicProperties: null,
      counters: [],
      abilities: [],
      damageMarked: "0",
      attachedTo: null,
    };
    const promptDomain: PlayerDomain = {
      kind: "prompt-choice",
      category: "generic",
      prompt: {
        kind: "objects",
        candidates: ["sp-free"],
        minimum: "0",
        maximum: "1",
        hidden: false,
      },
    };
    const preview = immediateSpell(
      { castingSource: "sp-free", domain: promptDomain },
      [spellObj],
    );
    expect(preview?.handle).toBe("sp-free");
    expect(preview?.offer).toBe(true);
  });

  test("modal impulse-cast selects modes and per-mode targets through unified pipeline", () => {
    const domain: Extract<PlayerDomain, { kind: "impulse-cast" }> = {
      kind: "impulse-cast",
      spell: "sp-charm",
      targetRequired: false,
      targets: [],
      generic: "0",
      required: [],
      modes: {
        minimum: 1,
        maximum: 1,
        allowRepeat: false,
        modes: [
          { index: 0, targetRequired: true, targets: [obj("t1")] },
          { index: 1, targetRequired: false, targets: [] },
        ],
      },
    };
    const snap = makeSnapshot();
    const { offer, routes } = resolutionDecisionToCastOffer(
      domain,
      snap,
      () => ({ name: "Charm" }),
      [],
    )!;
    const d1 = expectDraft(beginCast([offer], offer.source));
    const d2 = expectDraft(chooseCastMode([offer], d1, 0));
    const d3 = d2.stage === "mode" ? expectDraft(confirmCastModes([offer], d2)) : d2;
    const done = chooseCastTarget([offer], d3, obj("t1"));
    expect(done.kind).toBe("submit");
    if (done.kind !== "submit") return;
    const reply = resolutionCastReply(domain, offer, done.draft, routes, snap, []);
    expect(reply).toMatchObject({
      kind: "impulse-cast",
      modes: [{ mode: 0, target: obj("t1") }],
    });
    expect(wireValid(domain, reply)).toBe(true);
  });
});
