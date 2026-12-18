import { describe, expect, test } from "bun:test";
import {
  playerCastOfferSchema,
  playerCardTypeSchema,
  playerKeywordSchema,
  playerSnapshotSchema,
  validPlayerSnapshot,
  type PlayerProjectionFacts,
  type PlayerSnapshot,
} from "./player-views.ts";

const GAME = "11111111-1111-4111-8111-111111111111";
const CONTEXT = "22222222-2222-4222-8222-222222222222";
const SEAT_A = "33333333-3333-4333-8333-333333333333";
const SEAT_B = "44444444-4444-4444-8444-444444444444";

function baseSnapshot(
  castOffers?: PlayerSnapshot["castOffers"],
): { snapshot: PlayerSnapshot; facts: PlayerProjectionFacts } {
  const basis = {
    gameId: GAME,
    contextId: CONTEXT,
    epoch: "0",
    revision: "1",
  };
  const snapshot: PlayerSnapshot = {
    basis,
    viewerSeatId: SEAT_A,
    players: [
      {
        seatId: SEAT_A,
        life: "20",
        poison: "0",
        counters: [],
        manaPool: [],
        handCount: "1",
        libraryCount: "0",
        eliminated: false,
      },
      {
        seatId: SEAT_B,
        life: "20",
        poison: "0",
        counters: [],
        manaPool: [],
        handCount: "0",
        libraryCount: "0",
        eliminated: false,
      },
    ],
    turn: {
      number: "1",
      activeSeatIds: [SEAT_A],
      prioritySeatIds: [SEAT_A],
      phase: "precombat-main",
      step: "precombat-main",
    },
    visibleObjects: [
      {
        handle: "obj-bolt",
        zone: "zone-hand-a",
        ownerSeatId: SEAT_A,
        controllerSeatId: null,
        identity: {
          kind: "known",
          definitionId: null,
          printingId: null,
          characteristics: {
            name: "Lightning Bolt",
            typeLine: "Instant",
            rulesText: "Lightning Bolt deals 3 damage to any target.",
            manaCost: "{R}",
            printedPower: null,
            printedToughness: null,
            printedLoyalty: null,
          },
          currentNames: ["Lightning Bolt"],
        },
        publicProperties: {
          cardTypes: ["instant"],
          supertypes: [],
          landTypes: [],
          creatureTypes: [],
          colors: ["red"],
          keywords: [],
          power: null,
          toughness: null,
        },
        tapped: false,
        counters: [],
        abilities: [],
        damageMarked: "0",
        attachedTo: null,
      },
      {
        handle: "obj-mountain",
        zone: "zone-bf",
        ownerSeatId: SEAT_A,
        controllerSeatId: SEAT_A,
        identity: {
          kind: "known",
          definitionId: null,
          printingId: null,
          characteristics: {
            name: "Mountain",
            typeLine: "Basic Land — Mountain",
            rulesText: "{T}: Add {R}.",
            manaCost: null,
            printedPower: null,
            printedToughness: null,
            printedLoyalty: null,
          },
          currentNames: ["Mountain"],
        },
        publicProperties: {
          cardTypes: ["land"],
          supertypes: ["basic"],
          landTypes: ["Mountain"],
          creatureTypes: [],
          colors: [],
          keywords: [],
          power: null,
          toughness: null,
        },
        tapped: false,
        counters: [],
        abilities: [
          { handle: "ab-red", kind: "mana", label: "Add {R}" },
        ],
        damageMarked: "0",
        attachedTo: null,
      },
    ],
    zones: [
      {
        handle: "zone-lib-a",
        zoneType: "library",
        ownerSeatId: SEAT_A,
        visibility: "hidden",
        hiddenCount: "0",
      },
      {
        handle: "zone-hand-a",
        zoneType: "hand",
        ownerSeatId: SEAT_A,
        visibility: "visible",
        objects: ["obj-bolt"],
        orderKnown: false,
      },
      {
        handle: "zone-gy-a",
        zoneType: "graveyard",
        ownerSeatId: SEAT_A,
        visibility: "visible",
        objects: [],
        orderKnown: true,
      },
      {
        handle: "zone-lib-b",
        zoneType: "library",
        ownerSeatId: SEAT_B,
        visibility: "hidden",
        hiddenCount: "0",
      },
      {
        handle: "zone-hand-b",
        zoneType: "hand",
        ownerSeatId: SEAT_B,
        visibility: "hidden",
        hiddenCount: "0",
      },
      {
        handle: "zone-gy-b",
        zoneType: "graveyard",
        ownerSeatId: SEAT_B,
        visibility: "visible",
        objects: [],
        orderKnown: true,
      },
      {
        handle: "zone-bf",
        zoneType: "battlefield",
        ownerSeatId: null,
        visibility: "visible",
        objects: ["obj-mountain"],
        orderKnown: false,
      },
      {
        handle: "zone-stack",
        zoneType: "stack",
        ownerSeatId: null,
        visibility: "visible",
        objects: [],
        orderKnown: true,
      },
      {
        handle: "zone-exile",
        zoneType: "exile",
        ownerSeatId: null,
        visibility: "visible",
        objects: [],
        orderKnown: false,
      },
      {
        handle: "zone-cmd",
        zoneType: "command",
        ownerSeatId: null,
        visibility: "visible",
        objects: [],
        orderKnown: false,
      },
    ],
    stack: [],
    decisions: [],
    ...(castOffers !== undefined ? { castOffers } : {}),
    throughEventSequence: "1",
  };
  const facts: PlayerProjectionFacts = {
    basis,
    viewer: SEAT_A,
    roster: [SEAT_A, SEAT_B],
    throughSequence: "1",
    visibleObjects: ["obj-bolt", "obj-mountain"],
    knownIdentities: ["obj-bolt", "obj-mountain"],
    orderedZones: ["zone-gy-a", "zone-gy-b", "zone-stack"],
    authorizedFullDisclosure: false,
    creatureTypeMembers: [],
    abilityBindings: [
      { source: "obj-mountain", handle: "ab-red", kind: "mana" },
    ],
  };
  return { snapshot, facts };
}

describe("playerCastOfferSchema and PlayerSnapshot.castOffers", () => {
  test("land offers distinguish no plays from an older snapshot and require unique visible handles", () => {
    const { snapshot, facts } = baseSnapshot([]);
    for (const landPlayOffers of [[], ["obj-mountain"]]) {
      const parsed = playerSnapshotSchema.parse({ ...snapshot, landPlayOffers });
      expect(validPlayerSnapshot(parsed, facts)).toBe(true);
    }
    for (const landPlayOffers of [["obj-missing"], ["obj-mountain", "obj-mountain"]]) {
      expect(validPlayerSnapshot({ ...snapshot, landPlayOffers }, facts)).toBe(false);
    }
  });

  test("parses and validates server-authored cast offers with targets, paySources, and payment", () => {
    const offer = playerCastOfferSchema.parse({
      source: "obj-bolt",
      targets: [{ kind: "seat", seatId: SEAT_B }],
      cost: "{R}",
      paySources: ["obj-mountain"],
      taps: [{ source: "obj-mountain", ability: "ab-red" }],
      payment: { spend: [{ color: "red", amount: "1" }] },
    });
    const { snapshot, facts } = baseSnapshot([offer]);
    const parsed = playerSnapshotSchema.parse(snapshot);
    expect(parsed.castOffers).toHaveLength(1);
    expect(validPlayerSnapshot(parsed, facts)).toBe(true);
    parsed.castOffers![0]!.taps![0]!.ability = "not-issued";
    expect(validPlayerSnapshot(parsed, facts)).toBe(false);
  });

  test("rejects cast offers referencing unknown objects, targets, or duplicate sources", () => {
    const unknownSource = baseSnapshot([
      { source: "obj-missing", cost: "{R}" },
    ]);
    expect(validPlayerSnapshot(unknownSource.snapshot, unknownSource.facts)).toBe(
      false,
    );

    const unknownPaySource = baseSnapshot([
      { source: "obj-bolt", cost: "{R}", paySources: ["obj-missing"] },
    ]);
    expect(
      validPlayerSnapshot(unknownPaySource.snapshot, unknownPaySource.facts),
    ).toBe(false);

    const unknownTarget = baseSnapshot([
      {
        source: "obj-bolt",
        cost: "{R}",
        targets: [{ kind: "object", handle: "obj-missing" }],
      },
    ]);
    expect(validPlayerSnapshot(unknownTarget.snapshot, unknownTarget.facts)).toBe(
      false,
    );

    const duplicate = baseSnapshot([
      { source: "obj-bolt", cost: "{R}" },
      { source: "obj-bolt", cost: "{R}" },
    ]);
    expect(validPlayerSnapshot(duplicate.snapshot, duplicate.facts)).toBe(false);
  });

  test("parses and validates multi-target slots, costOptions, resources, and combat state", () => {
    const offer = playerCastOfferSchema.parse({
      source: "obj-bolt",
      cost: "{1}{G}",
      slots: [
        { ask: "Choose a creature you control", targets: [{ kind: "object", handle: "obj-mountain" }] },
        { ask: "Choose a creature an opponent controls", targets: [{ kind: "seat", seatId: SEAT_B }] },
      ],
      useSlotTargets: true,
      resources: [{ kind: "discard-for-spell", source: "obj-mountain" }],
      costOptions: [
        {
          id: "sacrifice:obj-mountain",
          label: "Sacrifice Mountain",
          cost: "{B}",
          resources: [{ kind: "sacrifice-for-spell", source: "obj-mountain" }],
          targets: [{ kind: "seat", seatId: SEAT_B }],
          paySources: ["obj-mountain"],
          taps: [{ source: "obj-mountain", ability: "ab-red" }],
          payment: { spend: [{ color: "red", amount: "1" }] },
        },
        {
          id: "pay-mana:{3}{B}",
          label: "Pay {3}{B}",
          cost: "{3}{B}{B}",
          resources: [],
          targets: [{ kind: "seat", seatId: SEAT_B }],
          paySources: [],
        },
      ],
    });
    const { snapshot, facts } = baseSnapshot([offer]);
    const withCombat: PlayerSnapshot = {
      ...snapshot,
      combat: {
        attackers: [
          {
            attacker: "obj-mountain",
            defender: { kind: "seat", seatId: SEAT_B },
          },
        ],
        blockers: [
          {
            blocker: "obj-bolt",
            attackers: ["obj-mountain"],
          },
        ],
      },
    };
    const parsed = playerSnapshotSchema.parse(withCombat);
    expect(parsed.castOffers?.[0]?.useSlotTargets).toBe(true);
    expect(parsed.castOffers?.[0]?.costOptions).toHaveLength(2);
    expect(parsed.combat?.attackers).toHaveLength(1);
    expect(parsed.combat?.blockers).toHaveLength(1);
    expect(validPlayerSnapshot(parsed, facts)).toBe(true);

    // Invalid resource handle in costOptions must fail validation.
    const badCostOption = baseSnapshot([
      {
        ...offer,
        costOptions: [
          {
            id: "bad",
            label: "Sacrifice missing",
            cost: "{B}",
            resources: [{ kind: "sacrifice-for-spell", source: "obj-missing" }],
          },
        ],
      },
    ]);
    expect(validPlayerSnapshot(badCostOption.snapshot, badCostOption.facts)).toBe(
      false,
    );

    // Invalid blocker handle in combat must fail validation.
    const badCombat: PlayerSnapshot = {
      ...snapshot,
      combat: {
        attackers: [{ attacker: "obj-mountain", defender: { kind: "seat", seatId: SEAT_B } }],
        blockers: [{ blocker: "obj-missing", attackers: ["obj-mountain"] }],
      },
    };
    expect(validPlayerSnapshot(badCombat, facts)).toBe(false);
  });
});

test("public card types and casting keywords survive a projected view", () => {
  const types = ["stickers", "emblem", "plane", "phenomenon", "scheme", "conspiracy", "dungeon", "helper-card"];
  const keywords = [
    "damage-cannot-be-prevented", "protection-from-creature-subtype", "flashback", "escape",
    "foretell", "hexproof-from", "umbra-armor", "myriad", "undaunted", "sunburst",
    "bloodthirst", "any-protection", "any-landwalk",
  ];
  for (const type of types) expect(playerCardTypeSchema.parse(type)).toBe(type);
  for (const keyword of keywords) expect(playerKeywordSchema.parse(keyword)).toBe(keyword);
});
