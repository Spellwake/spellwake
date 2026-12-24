import { describe, expect, test } from "bun:test";
import type { PlayerObject, PlayerSnapshot } from "@spellwake/application-contracts";
import {
  MAX_STAGED_TAPS,
  flushStagedTap,
  previewStagedTaps,
  requiresCommittedManaBeforeDraft,
  stageableManaTap,
  validStagedTaps,
  withoutStagedTap,
} from "./staged-mana";

const VIEWER = "11111111-1111-4111-8111-111111111111";
const OPPONENT = "22222222-2222-4222-8222-222222222222";

function makeBasicLand(handle: string, color: "white" | "blue" | "black" | "red" | "green", tapped = false): PlayerObject {
  return {
    handle,
    zone: "z:bf",
    ownerSeatId: VIEWER,
    controllerSeatId: VIEWER,
    identity: {
      kind: "known",
      definitionId: null,
      printingId: null,
      characteristics: {
        name: "Basic Land",
        typeLine: "Basic Land",
        rulesText: "{T}: Add mana.",
        manaCost: null,
        printedPower: null,
        printedToughness: null,
        printedLoyalty: null,
      },
      currentNames: ["Basic Land"],
    },
    publicProperties: {
      cardTypes: ["land"],
      supertypes: ["basic"],
      landTypes: [],
      creatureTypes: [],
      colors: [],
      keywords: [],
      power: null,
      toughness: null,
    },
    tapped,
    counters: [],
    abilities: [
      {
        handle: `tap:${handle}`,
        kind: "mana",
        label: "Add mana",
        manaColor: color,
        canActivate: !tapped,
        input: {
          zones: ["battlefield"],
          tapsSource: true,
          chosenX: false,
          loyaltyX: false,
          needsTarget: false,
          multipleTargets: false,
          selectedCost: false,
        },
      },
    ],
    damageMarked: "0",
    attachedTo: null,
  };
}

function makeView(objects: PlayerObject[]): PlayerSnapshot {
  return {
    basis: { gameId: VIEWER, contextId: OPPONENT, epoch: "0", revision: "1" },
    viewerSeatId: VIEWER,
    throughEventSequence: "1",
    players: [
      {
        seatId: VIEWER,
        life: "20",
        poison: "0",
        counters: [],
        manaPool: [],
        handCount: "0",
        libraryCount: "40",
        eliminated: false,
      },
    ],
    zones: [
      {
        handle: "z:bf",
        zoneType: "battlefield",
        ownerSeatId: null,
        visibility: "visible",
        objects: objects.map((o) => o.handle),
        orderKnown: false,
      },
    ],
    visibleObjects: objects,
    stack: [],
    turn: {
      number: "1",
      activeSeatIds: [VIEWER],
      prioritySeatIds: [VIEWER],
      phase: "precombat-main",
      step: "precombat-main",
    },
    decisions: [],
  };
}

describe("reversible staged land-tap UX (zero client mana-rule math, zero 32-tap cap)", () => {
  test("stages more than 32 lands cleanly up to engine batch cap (64) with in-place preview and instant undo", () => {
    expect(MAX_STAGED_TAPS).toBe(64);
    const lands = Array.from({ length: 48 }, (_, i) =>
      makeBasicLand(`forest-${i}`, "green"),
    );
    const view = makeView(lands);
    const staged = lands.map((land) => stageableManaTap(land, `tap:${land.handle}`)!);
    expect(staged).toHaveLength(48);
    expect(validStagedTaps(view, staged)).toBe(true);

    // Preview rotates staged lands in-place without reordering land slots.
    const preview = previewStagedTaps(view, staged);
    expect(preview.visibleObjects.map((o) => o.handle)).toEqual(
      lands.map((o) => o.handle),
    );
    expect(preview.visibleObjects.every((o) => o.tapped)).toBe(true);
    expect(preview.players[0]!.manaPool).toEqual([{ color: "green", amount: "48" }]);

    // Undo reverses one tap immediately and restores its untapped visual state.
    const undone = withoutStagedTap(staged, "forest-17");
    expect(undone).toHaveLength(47);
    const afterUndo = previewStagedTaps(view, undone);
    expect(afterUndo.visibleObjects[17]!.tapped).toBe(false);
    expect(afterUndo.players[0]!.manaPool).toEqual([{ color: "green", amount: "47" }]);
    expect(flushStagedTap(undone)).toEqual({
      kind: "activate-mana",
      source: "forest-47",
      ability: "tap:forest-47",
    });
  });

  test("rejects non-stageable abilities (tapped, cost objects, unprojected canActivate)", () => {
    const tapped = makeBasicLand("tapped-land", "blue", true);
    expect(stageableManaTap(tapped, "tap:tapped-land")).toBeNull();

    const complex = makeBasicLand("altar", "red");
    complex.abilities[0]!.input!.selectedCost = true;
    expect(stageableManaTap(complex, "tap:altar")).toBeNull();

    expect(
      requiresCommittedManaBeforeDraft({
        kind: "activate-mana-with-payment",
        source: "filter",
        ability: "ab",
        payment: { spend: [] },
      }),
    ).toBe(true);
    expect(
      requiresCommittedManaBeforeDraft({
        kind: "cast-untargeted",
        source: "spell",
        payment: null,
      }),
    ).toBe(false);
  });
});
