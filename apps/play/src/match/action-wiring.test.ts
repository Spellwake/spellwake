import { abilityRulesText } from "./ability-rules";
import { describe, expect, test } from "bun:test";
import {
  playerActionSchema,
  type PlayerObject,
  type PlayerSnapshot,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import {
  availableBattlefieldManaSources,
  buildActivateEmblemAction,
  buildActivateLoyaltyXAction,
  buildActivateManaAction,
  buildActivatePermanentTargetsAction,
  buildActivateTargetedAbilityAction,
  buildActivateUntargetedAbilityAction,
  buildActivateUntargetedXAction,
  buildActivateWithCostObjectsAction,
  buildActivateWithCreaturesAction,
  buildCastFaceDownAction,
  buildCastTargetedAction,
  buildCastUntargetedAction,
  buildCycleAction,
  buildDiscardSpecialAction,
  buildForetellAction,
  buildNinjutsuAction,
  buildPlayLandAction,
  buildPlayLandWithEntryColorAction,
  buildPlayLandWithEntryRevealAction,
  buildPlotAction,
  buildSuspendAction,
  buildTransmuteAction,
  buildTurnFaceUpAction,
  canActivateManaDuringDecision,
  canPlayNow,
  castPlayLabel,
  classifyAbility,
  detectSpecialActions,
  emblemLabel,
  formatFaceUpCost,
  inspectionAbilities,
  isActivatableEmblem,
  isPlayableFromZone,
  manaAbilitiesOnPermanent,
  priorityWaitLabel,
  priorityWaitTooltip,
  resolveObjectZoneType,
  singleBattlefieldAbility,
  requiresSourceTap,
} from "./action-wiring";
import { combatTokenSlot, layoutTable } from "./table-model";
import { canFollowPayment, continuePayment, currentObject, paymentBatch, paymentOffer, paymentPreviewSources, paymentTaps, plannedColor } from "./automatic-payment";

const VIEWER_SEAT = "11111111-1111-4111-8111-111111111111";
const OPPONENT_SEAT = "22222222-2222-4222-8222-222222222222";
const GAME_ID = "33333333-3333-4333-8333-333333333333";
const CONTEXT_ID = "44444444-4444-4444-8444-444444444444";

test("the Pass slot uses a consistent wait label and names the responder in its hover tooltip", () => {
  const view = makeSnapshot([]);
  const names = new Map([[OPPONENT_SEAT, "Sapphire Warden"]]);
  expect(priorityWaitLabel(view, names)).toBeNull();
  expect(priorityWaitTooltip(view, names)).toBeNull();
  view.turn!.prioritySeatIds = [OPPONENT_SEAT];
  expect(priorityWaitLabel(view, names)).toBe("Waiting for opponent");
  expect(priorityWaitTooltip(view, names)).toBe("Sapphire Warden is thinking…");
  expect(priorityWaitLabel(view, new Map())).toBe("Waiting for opponent");
  expect(priorityWaitTooltip(view, new Map())).toBeNull();
  view.turn!.prioritySeatIds = [OPPONENT_SEAT, VIEWER_SEAT];
  expect(priorityWaitLabel(view, names)).toBeNull();
  view.turn!.prioritySeatIds = [];
  expect(priorityWaitLabel(view, names)).toBe("Waiting for play");
  expect(priorityWaitLabel({ ...view, turn: null }, names)).toBeNull();
});

test("a block link can keep its token slot without identifying a command target", () => {
  const view = (handles: string[]) => {
    const snapshot = makeSnapshot(handles.map((handle) => {
      const card = makeObject({ handle, zone: "z:bf", tapped: true });
      if (card.identity.kind === "known") card.identity.characteristics.typeLine = "Token Creature";
      return card;
    }));
    snapshot.turn!.phase = "combat";
    snapshot.turn!.step = "declare-blockers";
    return snapshot;
  };
  const before = view(["a", "b", "c"]);
  const now = view(["x", "y", "z"]);
  expect(currentObject(before, now, "b")).toBeUndefined();
  expect(combatTokenSlot(before, now, "b")?.handle).toBe("y");
  expect(combatTokenSlot(before, view(["x", "y"]), "b")).toBeUndefined();
  now.visibleObjects[0]!.tapped = false;
  expect(combatTokenSlot(before, now, "b")).toBeUndefined();
});

describe("authoritative mana steps", () => {
  test("batches the selected spell and target among identical copies without guessing after a tap", () => {
    const view = makeSnapshot([
      makeObject({ handle: "first", zone: "z:hand:v" }),
      makeObject({ handle: "second", zone: "z:hand:v" }),
      makeObject({ handle: "target1", zone: "z:bf" }),
      makeObject({ handle: "target2", zone: "z:bf" }),
      makeObject({ handle: "land", zone: "z:bf", abilities: [
        { kind: "mana", handle: "tap", label: "Mana ability" },
      ] }),
    ]);
    const action = { kind: "cast-targeted", source: "second", payment: null,
      target: { kind: "object", handle: "target2" } } as const;
    const payment = { spend: [{ amount: "1", color: "red" as const }] };
    const offer = { source: "second", cost: "{R}", payment, paySources: ["land"],
      taps: [{ source: "land", ability: "tap" }] };
    const taps = paymentTaps(view, offer)!;
    expect(canFollowPayment(view, action)).toBe(false);
    const batch = paymentBatch(view, action, offer, taps)!;
    expect(batch.map((step) => step.action)).toEqual([
      { kind: "activate-mana", source: "land", ability: "tap" },
      { ...action, payment },
    ]);
    expect(batch.map((step) => step.basis)).toEqual([view.basis, view.basis]);
    expect(batch[0]!.requestId).not.toBe(batch[1]!.requestId);
    expect(paymentBatch(view, action, { ...offer, source: "first" }, taps)).toBeNull();
    expect(paymentBatch(view, action, offer, [{ ...taps[0]!, chosenColor: "red" }])).toBeNull();
  });

  test("keeps a remaining source lit across a color choice until the new plan supersedes it", () => {
    const start = makeSnapshot([makeObject({ handle: "land1", zone: "z:bf" })]);
    const next = makeSnapshot([makeObject({ handle: "land2", zone: "z:bf" })]);
    next.basis.revision = "2";
    expect(paymentPreviewSources(start, next, "spell2", ["land1"])).toEqual(["land2"]);
    next.castOffers = [{ source: "spell2", cost: "{1}", paySources: [] }];
    expect(paymentPreviewSources(start, next, "spell2", ["land1"])).toEqual([]);
  });

  test("uses the verified ability even when it is second, stops on ambiguous legacy offers", () => {
    const land = makeObject({ handle: "land", zone: "z:bf", abilities: [
      { kind: "mana", handle: "white", label: "Mana ability" },
      { kind: "mana", handle: "blue", label: "Mana ability" },
    ] });
    const view = makeSnapshot([land]);
    const legacy = { source: "spell", cost: "{U}", paySources: ["land"] };
    const taps = [{ source: "land", ability: "blue" }];
    expect(paymentTaps(view, legacy)).toBeNull();
    expect(paymentTaps(view, { ...legacy, taps })).toEqual(taps);
    expect(paymentTaps(view, { ...legacy, taps: [{ source: "land", ability: "stale" }] })).toBeNull();
    expect(paymentTaps(view, { ...legacy, taps: [...taps, ...taps] })).toBeNull();
  });
  test("keeps a color prompt on the tapped permanent and refreshes the remaining payment", () => {
    const view = (id: string) => {
      const snap = makeSnapshot([
        makeObject({ handle: "spell" + id, zone: "z:hand:v" }),
        makeObject({ handle: "signet" + id, zone: "z:bf", tapped: id !== "1", abilities: [
          { kind: "mana", handle: "choose" + id, label: "Mana ability" },
        ] }),
      ]);
      snap.basis.revision = id;
      return snap;
    };
    const start = view("1"), choosing = view("2"), paid = view("3");
    start.castOffers = [{ source: "spell1", cost: "{U}", paySources: ["signet1"],
      taps: [{ source: "signet1", ability: "choose1", chosenColor: "blue" }] }];
    const action = { kind: "cast-untargeted", source: "spell1", payment: null } as const;
    expect(canFollowPayment(start, action)).toBe(true);
    const [tap] = paymentTaps(start, paymentOffer(start, action)!)!;
    expect(currentObject(start, choosing, tap!.source)?.handle).toBe("signet2");
    choosing.decisions = [{
      decision: "color2", visibility: "responding-seat", deadlineAt: null, kind: "mana-color",
      basis: choosing.basis, respondingSeatIds: [VIEWER_SEAT],
      domain: { kind: "options", query: null, options: [
        { handle: "r2", label: "Red" }, { handle: "u2", label: "Blue" },
      ] },
    }];
    expect(continuePayment(start, choosing, action)).toBeNull();
    expect(plannedColor(choosing.decisions[0]!, tap!)).toEqual({
      kind: "choose", decision: "color2", response: { kind: "option", option: "u2" },
    });
    const payment = { spend: [{ amount: "1", color: "blue" as const }] };
    paid.castOffers = [{ source: "spell3", cost: "{U}", paySources: [], payment }];
    const next = continuePayment(start, paid, action);
    expect(next).toEqual({ ...action, source: "spell3" });
    expect(paymentOffer(paid, next!)?.payment).toEqual(payment);
    expect(currentObject(start, paid, tap!.source)?.handle).toBe("signet3");
  });
  test("answers exactly the approved color, never an unrelated decision", () => {
    const decision: PlayerSnapshot["decisions"][number] = {
      decision: "color", visibility: "responding-seat", deadlineAt: null, kind: "mana-color",
      basis: makeSnapshot([]).basis, respondingSeatIds: [VIEWER_SEAT],
      domain: { kind: "options", query: null, options: [
        { handle: "u", label: "Blue" }, { handle: "b", label: "Black" },
      ] },
    };
    const tap = { source: "land", ability: "choose" };
    expect(plannedColor(decision, tap)).toBeNull();
    expect(plannedColor(decision, { ...tap, chosenColor: "red" })).toBeNull();
    expect(plannedColor(decision, { ...tap, chosenColor: "black" })).toEqual({
      kind: "choose", decision: "color", response: { kind: "option", option: "b" },
    });
    expect(plannedColor({ ...decision, kind: "mulligan" }, { ...tap, chosenColor: "black" })).toBeNull();
  });
  test("continues a targeted cast with fresh references and rejects duplicate or revoked targets", () => {
    const view = (suffix: string) => {
      const snap = makeSnapshot([
        makeObject({ handle: "spell" + suffix, zone: "z:hand:v" }),
        makeObject({ handle: "creature" + suffix, zone: "z:bf" }),
      ]);
      snap.castOffers = [{ source: "spell" + suffix, cost: "{U}",
        targets: [{ kind: "object", handle: "creature" + suffix }] }];
      return snap;
    };
    const before = view("1");
    const after = view("2");
    const action = { kind: "cast-targeted", source: "spell1", payment: null,
      target: { kind: "object", handle: "creature1" } } as const;
    expect(canFollowPayment(before, action)).toBe(true);
    expect(continuePayment(before, after, action)).toEqual({
      ...action, source: "spell2", target: { kind: "object", handle: "creature2" },
    });
    expect(continuePayment(before, { ...after, castOffers: [] }, action)).toBeNull();
    after.visibleObjects.push(makeObject({ handle: "another", zone: "z:bf" }));
    expect(continuePayment(before, after, action)).toBeNull();
    before.visibleObjects.push(makeObject({ handle: "copy", zone: "z:hand:v" }));
    expect(canFollowPayment(before, action)).toBe(false);
  });
  test("retains a specific standard ability and its verified payment after a tap", () => {
    const view = (suffix: string) => makeSnapshot([makeObject({
      handle: "source" + suffix, zone: "z:bf", abilities: [{
        kind: "activated-untargeted", handle: "buff" + suffix, label: "Activated ability",
        activation: { source: "source" + suffix, cost: "", payment: { spend: [{ amount: "1", color: "red" }] } },
      }],
    })]);
    const action = { kind: "activate-untargeted-ability", source: "source1", ability: "buff1", payment: null } as const;
    expect(continuePayment(view("1"), view("2"), action)).toEqual({
      ...action, source: "source2", ability: "buff2",
    });
  });
});

function makeObject(
  overrides: Partial<PlayerObject> & { handle: string; zone: string },
): PlayerObject {
  return {
    ownerSeatId: VIEWER_SEAT,
    controllerSeatId: VIEWER_SEAT,
    identity: {
      kind: "known",
      definitionId: null,
      printingId: null,
      characteristics: {
        name: "Test Card",
        typeLine: "Creature — Human",
        rulesText: "",
        manaCost: "{1}{W}",
        printedPower: "2",
        printedToughness: "2",
        printedLoyalty: null,
      },
      currentNames: ["Test Card"],
    },
    publicProperties: {
      cardTypes: ["creature"],
      supertypes: [],
      landTypes: [],
      creatureTypes: ["Human"],
      colors: ["white"],
      keywords: [],
      power: "2",
      toughness: "2",
    },
    tapped: false,
    counters: [],
    abilities: [],
    damageMarked: "0",
    attachedTo: null,
    ...overrides,
  };
}

function makeSnapshot(objects: PlayerObject[]): PlayerSnapshot {
  const byZone = (zoneHandle: string) =>
    objects.filter((o) => o.zone === zoneHandle).map((o) => o.handle);

  return {
    basis: {
      gameId: GAME_ID,
      contextId: CONTEXT_ID,
      epoch: "0",
      revision: "1",
    },
    viewerSeatId: VIEWER_SEAT,
    players: [
      {
        seatId: VIEWER_SEAT,
        life: "40",
        poison: "0",
        counters: [],
        manaPool: [],
        handCount: String(byZone("z:hand:v").length),
        libraryCount: String(byZone("z:lib:v").length),
        eliminated: false,
      },
      {
        seatId: OPPONENT_SEAT,
        life: "40",
        poison: "0",
        counters: [],
        manaPool: [],
        handCount: "0",
        libraryCount: "0",
        eliminated: false,
      },
    ],
    turn: {
      number: "3",
      activeSeatIds: [VIEWER_SEAT],
      prioritySeatIds: [VIEWER_SEAT],
      phase: "precombat-main",
      step: "precombat-main",
    },
    visibleObjects: objects,
    zones: [
      {
        handle: "z:bf",
        zoneType: "battlefield",
        ownerSeatId: null,
        visibility: "visible",
        objects: byZone("z:bf"),
        orderKnown: false,
      },
      {
        handle: "z:stack",
        zoneType: "stack",
        ownerSeatId: null,
        visibility: "visible",
        objects: [],
        orderKnown: true,
      },
      {
        handle: "z:exile",
        zoneType: "exile",
        ownerSeatId: null,
        visibility: "visible",
        objects: byZone("z:exile"),
        orderKnown: false,
      },
      {
        handle: "z:cmd",
        zoneType: "command",
        ownerSeatId: null,
        visibility: "visible",
        objects: byZone("z:cmd"),
        orderKnown: false,
      },
      {
        handle: "z:hand:v",
        zoneType: "hand",
        ownerSeatId: VIEWER_SEAT,
        visibility: "visible",
        objects: byZone("z:hand:v"),
        orderKnown: false,
      },
      {
        handle: "z:gy:v",
        zoneType: "graveyard",
        ownerSeatId: VIEWER_SEAT,
        visibility: "visible",
        objects: byZone("z:gy:v"),
        orderKnown: true,
      },
      {
        handle: "z:lib:v",
        zoneType: "library",
        ownerSeatId: VIEWER_SEAT,
        visibility: "visible",
        objects: byZone("z:lib:v"),
        orderKnown: true,
      },
      {
        handle: "z:hand:o",
        zoneType: "hand",
        ownerSeatId: OPPONENT_SEAT,
        visibility: "hidden",
        hiddenCount: "0",
      },
      {
        handle: "z:gy:o",
        zoneType: "graveyard",
        ownerSeatId: OPPONENT_SEAT,
        visibility: "visible",
        objects: [],
        orderKnown: true,
      },
      {
        handle: "z:lib:o",
        zoneType: "library",
        ownerSeatId: OPPONENT_SEAT,
        visibility: "hidden",
        hiddenCount: "0",
      },
    ],
    stack: [],
    decisions: [],
    throughEventSequence: "10",
  };
}

describe("non-hand zone playability & casting", () => {
  test("only a current offer makes a shortcut or land actionable", () => {
    const emptyOffers = new Set<string>();
    const commander = makeObject({ handle: "captain", zone: "z:cmd" });
    const exiled = makeObject({
      handle: "impulse",
      zone: "z:exile",
      mayPlayFromExile: true,
    });
    const land = makeObject({ handle: "mountain", zone: "z:hand:v" });
    land.publicProperties!.cardTypes = ["land"];
    const snapshot = makeSnapshot([commander, exiled, land]);
    for (const obj of [commander, exiled]) {
      expect(canPlayNow(obj, snapshot, emptyOffers)).toBe(false);
      expect(canPlayNow(obj, snapshot, new Set([obj.handle]))).toBe(true);
    }
    expect(canPlayNow(land, snapshot, emptyOffers)).toBe(true);
    expect(canPlayNow(land, { ...snapshot, turn: null }, emptyOffers)).toBe(
      false,
    );
    expect(
      canPlayNow(land, { ...snapshot, landPlayOffers: [] }, emptyOffers),
    ).toBe(false);
    expect(
      canPlayNow(
        land,
        { ...snapshot, landPlayOffers: [land.handle] },
        emptyOffers,
      ),
    ).toBe(true);
  });

  test("exile cards with play permissions, foretell, plot, warp, or castOffer are playable", () => {
    const emptyOffers = new Set<string>();
    const impulse = makeObject({
      handle: "obj:ex1",
      zone: "z:exile",
      mayPlayFromExile: true,
    });
    const freeExile = makeObject({
      handle: "obj:ex2",
      zone: "z:exile",
      mayCastFreeFromExile: true,
    });
    const foretold = makeObject({
      handle: "obj:ex3",
      zone: "z:exile",
      foretoldOnTurn: "2",
    });
    const plotted = makeObject({
      handle: "obj:ex4",
      zone: "z:exile",
      plottedOnTurn: "2",
    });
    const warped = makeObject({
      handle: "obj:ex5",
      zone: "z:exile",
      warpedOnTurn: "2",
    });
    const plainExiled = makeObject({ handle: "obj:ex6", zone: "z:exile" });

    expect(
      isPlayableFromZone(impulse, "exile", VIEWER_SEAT, emptyOffers, true),
    ).toBe(true);
    expect(
      isPlayableFromZone(freeExile, "exile", VIEWER_SEAT, emptyOffers, true),
    ).toBe(true);
    expect(
      isPlayableFromZone(foretold, "exile", VIEWER_SEAT, emptyOffers, true),
    ).toBe(true);
    expect(
      isPlayableFromZone(plotted, "exile", VIEWER_SEAT, emptyOffers, true),
    ).toBe(true);
    expect(
      isPlayableFromZone(warped, "exile", VIEWER_SEAT, emptyOffers, true),
    ).toBe(true);
    expect(
      isPlayableFromZone(plainExiled, "exile", VIEWER_SEAT, emptyOffers, true),
    ).toBe(false);
    expect(
      isPlayableFromZone(
        plainExiled,
        "exile",
        VIEWER_SEAT,
        new Set(["obj:ex6"]),
        true,
      ),
    ).toBe(true);

    expect(castPlayLabel(freeExile, "exile")).toBe("Cast free from exile");
    expect(castPlayLabel(foretold, "exile")).toBe("Cast foretold");
    expect(castPlayLabel(plotted, "exile")).toBe("Cast plotted");
    expect(castPlayLabel(warped, "exile")).toBe("Cast warped");
  });

  test("graveyard cards with flashback, escape, retrace, jump-start, disturb, or castOffer are playable", () => {
    const emptyOffers = new Set<string>();
    const flashback = makeObject({
      handle: "obj:gy1",
      zone: "z:gy:v",
      identity: {
        kind: "known",
        definitionId: null,
        printingId: null,
        characteristics: {
          name: "Faithless Looting",
          typeLine: "Sorcery",
          rulesText: "Draw two cards, then discard two cards.\nFlashback {2}{R}",
          manaCost: "{R}",
          printedPower: null,
          printedToughness: null,
          printedLoyalty: null,
        },
        currentNames: ["Faithless Looting"],
      },
    });
    const retrace = makeObject({
      handle: "obj:gy2",
      zone: "z:gy:v",
      publicProperties: {
        cardTypes: ["sorcery"],
        supertypes: [],
        landTypes: [],
        creatureTypes: [],
        colors: ["black"],
        keywords: ["retrace"],
        power: null,
        toughness: null,
      },
    });
    const ordinary = makeObject({ handle: "obj:gy3", zone: "z:gy:v" });

    expect(
      isPlayableFromZone(flashback, "graveyard", VIEWER_SEAT, emptyOffers, true),
    ).toBe(true);
    expect(
      isPlayableFromZone(retrace, "graveyard", VIEWER_SEAT, emptyOffers, true),
    ).toBe(true);
    expect(
      isPlayableFromZone(ordinary, "graveyard", VIEWER_SEAT, emptyOffers, true),
    ).toBe(false);
    expect(
      isPlayableFromZone(
        ordinary,
        "graveyard",
        VIEWER_SEAT,
        new Set(["obj:gy3"]),
        true,
      ),
    ).toBe(true);
    expect(castPlayLabel(flashback, "graveyard")).toBe("Cast from graveyard");
  });

  test("library top card with mayPlayFromLibrary is playable", () => {
    const topLib = makeObject({
      handle: "obj:lib1",
      zone: "z:lib:v",
      mayPlayFromLibrary: true,
    });
    const hiddenLib = makeObject({ handle: "obj:lib2", zone: "z:lib:v" });
    expect(
      isPlayableFromZone(topLib, "library", VIEWER_SEAT, new Set(), true),
    ).toBe(true);
    expect(
      isPlayableFromZone(hiddenLib, "library", VIEWER_SEAT, new Set(), true),
    ).toBe(false);
    expect(castPlayLabel(topLib, "library")).toBe("Cast from library");
  });

  test("commanders in command zone are placed with zone='command' (not 'battlefield') and are playable", () => {
    const commander = makeObject({
      handle: "obj:cmd1",
      zone: "z:cmd",
      commander: { commandZoneCasts: "1", combatDamage: [] },
    });
    const creature = makeObject({ handle: "obj:bf1", zone: "z:bf" });
    const snapshot = makeSnapshot([commander, creature]);

    expect(resolveObjectZoneType(snapshot, commander)).toBe("command");
    expect(
      isPlayableFromZone(commander, "command", VIEWER_SEAT, new Set(), true),
    ).toBe(true);
    expect(castPlayLabel(commander, "command")).toBe("Cast commander");

    const layout = layoutTable(
      snapshot,
      { kind: "seat", seatId: VIEWER_SEAT },
      { width: 1280, height: 720 },
    );
    const cmdPlacement = layout.placements.find(
      (p) => p.object?.handle === "obj:cmd1",
    );
    const bfPlacement = layout.placements.find(
      (p) => p.object?.handle === "obj:bf1",
    );
    expect(cmdPlacement?.zone).toBe("command");
    expect(bfPlacement?.zone).toBe("battlefield");
    expect(cmdPlacement!.x).toBeLessThan(bfPlacement!.x);
    expect(cmdPlacement!.y).toBeGreaterThan(bfPlacement!.y);
  });

  test("partners sit left of the local hand and the opposite commander mirrors them", () => {
    const creature = makeObject({ handle: "attacker", zone: "z:bf" });
    const snapshot = makeSnapshot([
      creature,
      makeObject({
        handle: "land", zone: "z:bf", tapped: true,
        publicProperties: { ...creature.publicProperties!, cardTypes: ["land"] },
      }),
      ...["first", "second"].map((handle) => makeObject({ handle, zone: "z:cmd" })),
      makeObject({ handle: "opponent", zone: "z:cmd", ownerSeatId: OPPONENT_SEAT }),
      makeObject({ handle: "opening", zone: "z:hand:v" }),
    ]);
    for (const stage of [{ width: 1280, height: 720 }, { width: 390, height: 844 }, { width: 844, height: 390 }]) {
      const { placements } = layoutTable(
        { ...snapshot, turn: null }, { kind: "seat", seatId: OPPONENT_SEAT }, stage,
      );
      const find = (key: string) => placements.find((p) => p.key === key)!;
      expect(find("first").inHandFan).toBe(true);
      expect(find("second").inHandFan).toBe(true);
      const joint = (find("opening").x - find("first").x) / find("opening").width;
      expect(joint).toBeGreaterThan(1);
      expect(joint).toBeLessThan(1.3);
      const overlap = (find("first").x - find("second").x) / find("first").width;
      expect(overlap).toBeGreaterThan(0.5);
      expect(overlap).toBeLessThan(0.85);
      expect(find("first").y).toBeGreaterThan(find("opening").y);
      expect(find("second").y).toBeGreaterThan(find("first").y);
      expect(find("second").x - find("second").width * 0.65).toBeGreaterThan(0);
      expect(find("opponent").inHandFan).toBeUndefined();
      expect(find("opponent").opponentFan).toBe(true);
      expect(find("opponent").x).toBeGreaterThan(stage.width / 2);
      expect(find("opponent").y).toBeLessThan(find("attacker").y);
      expect(find("opening").seatId).toBe(VIEWER_SEAT);
    }
  });
});

describe("special actions & land entry choices validate against playerActionSchema", () => {
  test("turn-face-up detected from object.faceUpOptions and validates", () => {
    const faceDownCreature = makeObject({
      handle: "obj:morph1",
      zone: "z:bf",
      faceDown: "morph",
      faceUpOptions: [
        {
          ability: 0,
          generic: "2",
          required: [{ color: "blue", amount: "1" }],
        },
      ],
    });
    expect(formatFaceUpCost(faceDownCreature.faceUpOptions![0]!)).toBe(
      "{2}{U}",
    );
    const actions = detectSpecialActions(
      faceDownCreature,
      "battlefield",
      VIEWER_SEAT,
    );
    expect(actions).toHaveLength(1);
    expect(actions[0]?.kind).toBe("turn-face-up");

    const cmd = buildTurnFaceUpAction("obj:morph1", 0);
    expect(playerActionSchema.safeParse(cmd).success).toBe(true);
  });

  test("cast-face-down (morph & disguise), foretell, plot, suspend, discard-special-action validate", () => {
    const morphCard = makeObject({
      handle: "obj:h1",
      zone: "z:hand:v",
      identity: {
        kind: "known",
        definitionId: null,
        printingId: null,
        characteristics: {
          name: "Willbender",
          typeLine: "Creature — Human Wizard",
          rulesText: "Morph {1}{U}",
          manaCost: "{1}{U}",
          printedPower: "1",
          printedToughness: "2",
          printedLoyalty: null,
        },
        currentNames: ["Willbender"],
      },
    });
    const multiSpecial = makeObject({
      handle: "obj:h2",
      zone: "z:hand:v",
      identity: {
        kind: "known",
        definitionId: null,
        printingId: null,
        characteristics: {
          name: "Special Tester",
          typeLine: "Sorcery",
          rulesText:
            "Disguise {3}\nForetell {1}{U}\nPlot {2}{U}\nSuspend 3—{U}\nYou may discard this card any time you could cast an instant.",
          manaCost: "{3}{U}",
          printedPower: null,
          printedToughness: null,
          printedLoyalty: null,
        },
        currentNames: ["Special Tester"],
      },
    });

    const morphSpecials = detectSpecialActions(morphCard, "hand", VIEWER_SEAT);
    expect(morphSpecials.map((s) => s.kind)).toContain("cast-face-down");

    const kinds = detectSpecialActions(multiSpecial, "hand", VIEWER_SEAT).map(
      (s) => s.kind,
    );
    expect(kinds).toContain("cast-face-down");
    expect(kinds).toContain("foretell");
    expect(kinds).toContain("plot");
    expect(kinds).toContain("suspend");
    expect(kinds).toContain("discard-special-action");

    for (const action of [
      buildCastFaceDownAction("obj:h1", "morph"),
      buildCastFaceDownAction("obj:h2", "disguise"),
      buildForetellAction("obj:h2"),
      buildPlotAction("obj:h2"),
      buildSuspendAction("obj:h2"),
      buildDiscardSpecialAction("obj:h2"),
      buildCastUntargetedAction("obj:h2"),
      buildCastTargetedAction("obj:h2", { kind: "seat", seatId: OPPONENT_SEAT }),
    ]) {
      const parsed = playerActionSchema.safeParse(action);
      expect(parsed.success).toBe(true);
    }
  });

  test("land entry choices (play-land, entry-color, entry-reveal) detected and validate", () => {
    const colorLand = makeObject({
      handle: "obj:land1",
      zone: "z:hand:v",
      publicProperties: {
        cardTypes: ["land"],
        supertypes: [],
        landTypes: [],
        creatureTypes: [],
        colors: [],
        keywords: [],
        power: null,
        toughness: null,
      },
      identity: {
        kind: "known",
        definitionId: null,
        printingId: null,
        characteristics: {
          name: "Thriving Isle",
          typeLine: "Land",
          rulesText: "As Thriving Isle enters, choose a color other than blue.",
          manaCost: null,
          printedPower: null,
          printedToughness: null,
          printedLoyalty: null,
        },
        currentNames: ["Thriving Isle"],
      },
    });
    const revealLand = makeObject({
      handle: "obj:land2",
      zone: "z:hand:v",
      publicProperties: {
        cardTypes: ["land"],
        supertypes: [],
        landTypes: [],
        creatureTypes: [],
        colors: [],
        keywords: [],
        power: null,
        toughness: null,
      },
      identity: {
        kind: "known",
        definitionId: null,
        printingId: null,
        characteristics: {
          name: "Port Town",
          typeLine: "Land",
          rulesText:
            "As Port Town enters, you may reveal a Plains or Island card from your hand.",
          manaCost: null,
          printedPower: null,
          printedToughness: null,
          printedLoyalty: null,
        },
        currentNames: ["Port Town"],
      },
    });

    expect(
      detectSpecialActions(colorLand, "hand", VIEWER_SEAT).map((s) => s.kind),
    ).toContain("play-land-with-entry-color");
    expect(
      detectSpecialActions(revealLand, "hand", VIEWER_SEAT).map((s) => s.kind),
    ).toContain("play-land-with-entry-reveal");

    for (const action of [
      buildPlayLandAction("obj:land1"),
      buildPlayLandWithEntryColorAction("obj:land1", "red"),
      buildPlayLandWithEntryRevealAction("obj:land2", "obj:h1"),
      buildPlayLandWithEntryRevealAction("obj:land2", null),
    ]) {
      expect(playerActionSchema.safeParse(action).success).toBe(true);
    }
  });
});

const input: NonNullable<PlayerObject["abilities"][number]["input"]> = {
  zones: ["battlefield"], tapsSource: false, chosenX: false, loyaltyX: false,
  needsTarget: false, multipleTargets: false, selectedCost: false,
};

test("the server binds wording to handles even for identical costs and reversed ordering", () => {
  const first = { handle: "a", kind: "activated-untargeted", label: "Activated ability",
    oracleText: "{1}: Draw a card.", input } as const;
  const second = { ...first, handle: "b", oracleText: "{1}: You gain 1 life." };
  const object = makeObject({handle: "source", zone: "z:bf", abilities: [second, first]});
  expect(inspectionAbilities(object, "battlefield", VIEWER_SEAT).map(abilityRulesText))
    .toEqual([second.oracleText, first.oracleText]);
  expect(abilityRulesText({ ...first, oracleText: undefined })).toBe(first.label);
  expect(classifyAbility(object, {...first, oracleText: "Create a token with “{X}: Tap target land.”"}))
    .toMatchObject({ kind: "direct", action: { ability: "a" } });
});

describe("activated ability classification & command construction", () => {
  const mana = { handle: "mana", kind: "mana", label: "Mana ability", input: { ...input, tapsSource: true } } as const;
  const island = makeObject({
    handle: "island",
    zone: "z:bf",
    publicProperties: {
      cardTypes: ["land"], supertypes: ["basic"], landTypes: ["Island"],
      colors: [], keywords: [], creatureTypes: [], power: null, toughness: null,
    },
    abilities: [mana, { handle: "trigger", kind: "triggered", label: "Triggered ability" }],
  });
  const click = (object: PlayerObject) => singleBattlefieldAbility(object, makeSnapshot([object]));

  test("primary click taps a single basic land and never repeats it when tapped", () => {
    expect(click(island)).toBe(mana);
    expect(classifyAbility(island, click(island)!)).toEqual({
      kind: "direct", action: { kind: "activate-mana", source: "island", ability: "mana" },
    });
    expect(click({ ...island, tapped: true })).toBeNull();
    expect(inspectionAbilities({ ...island, tapped: true }, "battlefield", VIEWER_SEAT)).toEqual([]);
  });

  test("no shortcut for the wrong zone, controller, exhausted or ambiguous abilities", () => {
    expect(click({ ...island, zone: "z:hand:v" })).toBeNull();
    expect(click({ ...island, controllerSeatId: OPPONENT_SEAT })).toBeNull();
    expect(click({ ...island, abilities: [{ ...mana, exhausted: true }] })).toBeNull();
    expect(click({ ...island, abilities: [mana, { ...mana, handle: "other" }] })).toBeNull();
    expect(click({ ...island, abilities: [] })).toBeNull();
  });

  test("one non-mana ability routes by native target kind even with identical labels", () => {
    const ability = { kind: "activated", handle: "aim", label: "Activated ability" } as const;
    const object = makeObject({ handle: "permanent", zone: "z:bf", abilities: [ability] });
    expect(classifyAbility(object, click(object)!)).toEqual({ kind: "target", multi: false });
    object.abilities = [{ ...ability, kind: "activated-untargeted" }];
    expect(classifyAbility(object, click(object)!)).toMatchObject({
      kind: "direct", action: { kind: "activate-untargeted-ability", source: "permanent" },
    });
  });

  test("a tapped permanent can still have a non-tap ability", () => {
    const sacrifice = { ...mana, input, oracleText: "Sacrifice this artifact: Add {C}." };
    const object = makeObject({ handle: "stone", zone: "z:bf", tapped: true, abilities: [sacrifice] });
    if (object.identity.kind !== "known") throw new Error("Expected a visible stone");
    object.identity.characteristics.rulesText = "Sacrifice this artifact: Add {C}.";
    expect(requiresSourceTap(sacrifice)).toBe(false);
    expect(click(object)).toBe(sacrifice);
    object.abilities = [mana];
    object.identity.characteristics.rulesText = "{T}: Add {C}.";
    expect(click(object)).toBeNull();
  });

  test("inspection separates hand abilities from permanent abilities and respects control", () => {
    const card = makeObject({
      handle: "obj:source",
      zone: "z:hand:v",
      abilities: [
        {
          handle: "fetch",
          kind: "activated-untargeted",
          label: "Activated ability",
        },
        { handle: "equip", kind: "activated", label: "Activated ability" },
        { handle: "mana", kind: "mana", label: "Mana ability" },
        { handle: "cycle", kind: "cycling", label: "Cycling {2}" },
        { handle: "transmute", kind: "transmute", label: "Transmute" },
        { handle: "ninja", kind: "ninjutsu", label: "Ninjutsu" },
        {
          handle: "used",
          kind: "activated",
          label: "Exhaust",
          exhausted: true,
        },
        {
          handle: "trigger",
          kind: "triggered",
          label: "Whenever this attacks",
        },
        { handle: "static", kind: "continuous", label: "Flying" },
      ],
    });
    const handles = (zone: Parameters<typeof inspectionAbilities>[1]) =>
      inspectionAbilities(card, zone, VIEWER_SEAT).map((a) => a.handle);
    expect(handles("hand")).toEqual(["cycle", "transmute", "ninja"]);
    expect(handles("battlefield")).toEqual(["fetch", "equip", "mana"]);
    expect(handles("command")).toEqual([]);
    expect(handles(null)).toEqual([]);
    expect(inspectionAbilities(card, "hand", OPPONENT_SEAT)).toEqual([]);
    expect(inspectionAbilities(card, "battlefield", OPPONENT_SEAT)).toEqual([]);
    const borrowed = { ...card, controllerSeatId: OPPONENT_SEAT };
    expect(inspectionAbilities(borrowed, "battlefield", VIEWER_SEAT)).toEqual(
      [],
    );
    expect(
      inspectionAbilities(borrowed, "battlefield", OPPONENT_SEAT),
    ).toHaveLength(3);
  });

  test("Channel is an activation, not a special discard, and commander ninjutsu survives", () => {
    const card = makeObject({ handle: "obj:source", zone: "z:hand:v" });
    if (card.identity.kind !== "known")
      throw new Error("Expected known test card");
    card.identity.characteristics.rulesText =
      "Channel — {1}{G}, Discard this card: Destroy target artifact.";
    card.abilities = [
      { handle: "channel", kind: "activated", label: "Activated ability", input: { ...input, zones: ["hand"] } },
      { handle: "mana", kind: "mana", label: "Mana ability" },
    ];
    expect(
      inspectionAbilities(card, "hand", VIEWER_SEAT).map((a) => a.handle),
    ).toEqual(["channel"]);
    expect(detectSpecialActions(card, "hand", VIEWER_SEAT)).toEqual([]);
    card.identity.characteristics.rulesText = "Commander ninjutsu {U}{B}";
    card.abilities = [{ handle: "ninja", kind: "ninjutsu", label: "Ninjutsu", input: { ...input, zones: ["hand", "command"] } }];
    expect(inspectionAbilities(card, "command", VIEWER_SEAT)).toEqual(
      card.abilities,
    );
  });

  test("classifies every ability kind accurately and filters triggered/continuous", () => {
    const walker = makeObject({
      handle: "obj:pw1",
      zone: "z:bf",
      publicProperties: {
        cardTypes: ["planeswalker"],
        supertypes: ["legendary"],
        landTypes: [],
        creatureTypes: [],
        colors: ["red"],
        keywords: [],
        power: null,
        toughness: null,
      },
    });

    expect(
      classifyAbility(walker, {
        handle: "ab:1",
        kind: "mana",
        label: "{T}: Add {R}.",
      }),
    ).toEqual({
      kind: "direct",
      action: buildActivateManaAction("obj:pw1", "ab:1"),
    });

    expect(
      classifyAbility(walker, {
        handle: "ab:2",
        kind: "cycling",
        label: "Cycling {2}",
      }),
    ).toEqual({
      kind: "direct",
      action: buildCycleAction("obj:pw1", "ab:2"),
    });

    expect(
      classifyAbility(walker, {
        handle: "ab:2x",
        input: { ...input, chosenX: true },
        kind: "cycling",
        label: "Cycling {X}",
      }),
    ).toEqual({ kind: "cycle-x" });

    expect(
      classifyAbility(walker, {
        handle: "ab:3",
        kind: "transmute",
        label: "Transmute {1}{U}{U}",
      }),
    ).toEqual({
      kind: "direct",
      action: buildTransmuteAction("obj:pw1", "ab:3"),
    });

    expect(
      classifyAbility(walker, {
        handle: "ab:4",
        kind: "ninjutsu",
        label: "Ninjutsu {U}{B}",
      }),
    ).toEqual({ kind: "ninjutsu" });

    expect(
      classifyAbility(walker, {
        handle: "ab:5",
        kind: "crew",
        label: "Crew 3",
      }),
    ).toEqual({ kind: "creatures", label: "Crew" });

    expect(
      classifyAbility(walker, {
        handle: "ab:6",
        input: { ...input, loyaltyX: true, needsTarget: true },
        kind: "activated",
        label: "-X: Deal X damage to target creature.",
      }),
    ).toEqual({ kind: "loyalty-x" });

    expect(
      classifyAbility(walker, {
        handle: "ab:7",
        input: { ...input, chosenX: true },
        kind: "activated-untargeted",
        label: "{X}{G}: Create X 1/1 Elf tokens.",
      }),
    ).toEqual({ kind: "untargeted-x" });

    expect(
      classifyAbility(walker, {
        handle: "ab:8",
        kind: "activated",
        label: "{1}{R}: Deal 2 damage to target creature.",
      }),
    ).toEqual({ kind: "target", multi: false });

    expect(
      classifyAbility(walker, {
        handle: "ab:9",
        kind: "tap-chosen-permanent",
        label: "Tap an untapped artifact you control: Draw a card.",
      }),
    ).toEqual({ kind: "cost-objects", needsTarget: false });

  });

  test("all constructed ability and emblem actions pass playerActionSchema", () => {
    const seatTarget: PlayerTarget = { kind: "seat", seatId: OPPONENT_SEAT };
    const objTarget: PlayerTarget = { kind: "object", handle: "obj:target1" };

    const actions = [
      buildActivateManaAction("obj:src", "ab:mana"),
      buildCycleAction("obj:src", "ab:cyc"),
      buildCycleAction("obj:src", "ab:cycx", 3),
      {
        kind: "cast-with-resources",
        source: "obj:gift",
        target: null,
        payment: null,
        resources: [],
        giftRecipientSeatId: OPPONENT_SEAT,
        stickerKicker: true,
      },
      buildTransmuteAction("obj:src", "ab:trans"),
      buildNinjutsuAction("obj:src", "ab:ninj", "obj:atk1"),
      buildActivateUntargetedAbilityAction("obj:src", "ab:untarg"),
      buildActivateTargetedAbilityAction("obj:src", "ab:targ", objTarget),
      buildActivatePermanentTargetsAction("obj:src", "ab:multi", [
        objTarget,
        seatTarget,
      ]),
      buildActivateUntargetedXAction("obj:src", "ab:x", 4),
      buildActivateLoyaltyXAction("obj:pw", "ab:lx", objTarget, 3),
      buildActivateWithCreaturesAction("obj:veh", "ab:crew", [
        "obj:c1",
        "obj:c2",
        "obj:c1", // deduplicated cleanly
      ]),
      buildActivateWithCostObjectsAction(
        "obj:src",
        "ab:cost",
        ["obj:sac1", "obj:sac1"],
        objTarget,
      ),
      buildActivateEmblemAction(0, "obj:c1"),
    ];

    for (const action of actions) {
      const result = playerActionSchema.safeParse(action);
      expect(result.success).toBe(true);
    }

    expect(
      isActivatableEmblem({ kind: "sacrifice-creature-gain-life-draw" }),
    ).toBe(true);
    expect(isActivatableEmblem({ kind: "loyalty-any-turn" })).toBe(false);
    expect(emblemLabel({ kind: "loyalty-any-turn" })).toBe(
      "Emblem: Loyalty any turn",
    );
  });

  test("permits mana activation during payment and cast-recovery decisions only", () => {
    const base = makeSnapshot([]).basis;
    const mk = (domain: PlayerSnapshot["decisions"][number]["domain"]): PlayerSnapshot["decisions"][number] => ({
      decision: "dec-1",
      visibility: "responding-seat",
      deadlineAt: null,
      kind: "resolution-payment",
      basis: base,
      respondingSeatIds: [VIEWER_SEAT],
      domain,
    });
    expect(canActivateManaDuringDecision(null)).toBe(false);
    expect(
      canActivateManaDuringDecision(
        mk({
          kind: "payment",
          minimumSpend: [],
          maximumSpend: [],
          total: "2",
          allowDecline: true,
        }),
      ),
    ).toBe(true);
    expect(
      canActivateManaDuringDecision(
        mk({ kind: "attack-cost", generic: "2", whitePhyrexian: "0" }),
      ),
    ).toBe(true);
    expect(
      canActivateManaDuringDecision(
        mk({ kind: "options", query: null, options: [{ handle: "o1", label: "Yes" }] }),
      ),
    ).toBe(false);

    const island = makeObject({
      handle: "obj:island",
      zone: "z:bf",
      identity: {
        kind: "known",
        definitionId: null,
        printingId: null,
        characteristics: {
          name: "Island",
          typeLine: "Basic Land — Island",
          rulesText: "{T}: Add {U}.",
          manaCost: null,
          printedPower: null,
          printedToughness: null,
          printedLoyalty: null,
        },
        currentNames: ["Island"],
      },
      abilities: [
        {
          handle: "ab:u",
          kind: "mana",
          label: "Add {U}",
          input: {
            zones: ["battlefield"],
            tapsSource: true,
            chosenX: false,
            needsTarget: false,
            multipleTargets: false,
            selectedCost: false,
            loyaltyX: false,
          },
        },
        { handle: "ab:nonmana", kind: "activated-untargeted", label: "Scry 1" },
      ],
    });
    const tappedIsland = makeObject({
      ...island,
      handle: "obj:tapped-island",
      tapped: true,
    });
    const oppIsland = makeObject({
      ...island,
      handle: "obj:opp-island",
      ownerSeatId: OPPONENT_SEAT,
      controllerSeatId: OPPONENT_SEAT,
    });
    const snapshot = makeSnapshot([island, tappedIsland, oppIsland]);
    expect(manaAbilitiesOnPermanent(island, snapshot).map((a) => a.handle)).toEqual(["ab:u"]);
    expect(manaAbilitiesOnPermanent(tappedIsland, snapshot)).toEqual([]);
    expect(manaAbilitiesOnPermanent(oppIsland, snapshot)).toEqual([]);
    expect(availableBattlefieldManaSources(snapshot)).toEqual([
      {
        source: "obj:island",
        ability: "ab:u",
        name: "Island",
        label: "Tap Island",
      },
    ]);
  });

  test("paymentOffer resolves exact costOption payment and taps by matching resources", () => {
    const snap = makeSnapshot([
      makeObject({ handle: "eaten", zone: "z:hand:v" }),
      makeObject({ handle: "token", zone: "z:bf" }),
      makeObject({ handle: "swamp", zone: "z:bf", abilities: [{ kind: "mana", handle: "tap-b", label: "Add {B}" }] }),
    ]);
    const sacPayment = { spend: [{ amount: "1", color: "black" as const }] };
    const manaPayment = { spend: [{ amount: "5", color: "black" as const }] };
    snap.castOffers = [
      {
        source: "eaten",
        cost: "{B}",
        costOptions: [
          {
            id: "sac:token",
            label: "Sacrifice Token",
            cost: "{B}",
            resources: [{ kind: "sacrifice-for-spell", source: "token" }],
            paySources: ["swamp"],
            taps: [{ source: "swamp", ability: "tap-b" }],
            payment: sacPayment,
          },
          {
            id: "pay-mana",
            label: "Pay {3}{B}",
            cost: "{3}{B}{B}",
            resources: [],
            paySources: [],
            taps: [],
            payment: manaPayment,
          },
        ],
      },
    ];
    const sacAction = {
      kind: "cast-with-resources" as const,
      source: "eaten",
      target: { kind: "object" as const, handle: "token" },
      payment: null,
      resources: [{ kind: "sacrifice-for-spell" as const, source: "token" }],
    };
    const payAction = {
      kind: "cast-with-resources" as const,
      source: "eaten",
      target: { kind: "object" as const, handle: "token" },
      payment: null,
      resources: [],
    };
    expect(paymentOffer(snap, sacAction)?.payment).toEqual(sacPayment);
    expect(paymentOffer(snap, sacAction)?.taps).toEqual([{ source: "swamp", ability: "tap-b" }]);
    expect(paymentOffer(snap, payAction)?.payment).toEqual(manaPayment);
  });
});
