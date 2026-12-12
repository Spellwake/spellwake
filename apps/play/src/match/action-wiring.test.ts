import { describe, expect, test } from "bun:test";
import {
  playerActionSchema,
  type PlayerObject,
  type PlayerSnapshot,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import {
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
  castPlayLabel,
  classifyAbility,
  detectSpecialActions,
  emblemLabel,
  formatFaceUpCost,
  isActivatableAbility,
  isActivatableEmblem,
  isPlayableFromZone,
  resolveObjectZoneType,
} from "./action-wiring";
import { layoutTable } from "./table-model";

const VIEWER_SEAT = "11111111-1111-4111-8111-111111111111";
const OPPONENT_SEAT = "22222222-2222-4222-8222-222222222222";
const GAME_ID = "33333333-3333-4333-8333-333333333333";
const CONTEXT_ID = "44444444-4444-4444-8444-444444444444";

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
    expect(cmdPlacement!.x).toBeGreaterThan(bfPlacement!.x);
    expect(cmdPlacement!.y).toBeGreaterThan(bfPlacement!.y);
  });

  test("partners share the near right, clear of each other, lands and the mirrored command zone", () => {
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
      expect(find("first").x - find("second").x).toBeGreaterThan(find("first").width);
      expect(find("second").x - find("land").x).toBeGreaterThan(find("land").width * 1.2);
      expect(find("opponent").x).toBeLessThan(stage.width / 2);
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
            "Disguise {3}\nForetell {1}{U}\nPlot {2}{U}\nSuspend 3—{U}\nChannel — {1}{G}, Discard Special Tester: Destroy target artifact.",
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

describe("activated ability classification & command construction", () => {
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
        kind: "activated",
        label: "-X: Deal X damage to target creature.",
      }),
    ).toEqual({ kind: "loyalty-x" });

    expect(
      classifyAbility(walker, {
        handle: "ab:7",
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

    expect(
      isActivatableAbility({
        handle: "ab:trig",
        kind: "triggered",
        label: "Whenever ~ enters, draw a card.",
      }),
    ).toBe(false);
    expect(
      isActivatableAbility({
        handle: "ab:cont",
        kind: "continuous",
        label: "Creatures you control get +1/+1.",
      }),
    ).toBe(false);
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
});
