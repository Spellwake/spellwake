import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import {
  PACK_CARD_SLOT_FRAME_SELECTOR,
  PACK_SEALED_SLOT_FRAME_SELECTOR,
  buildSealedGrantSquareRect,
  cardUsesWebGLStage,
  isSidewaysPackCard,
  measurePackCardSlot,
  resolvePackSlotFrameElement,
  shouldApplyPackSlotTilt,
} from "./pack-opening-helpers";

class FakeDOMRect {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
  readonly x: number;
  readonly y: number;
  readonly right: number;
  readonly bottom: number;

  constructor(x = 0, y = 0, width = 0, height = 0) {
    this.x = x;
    this.y = y;
    this.left = x;
    this.top = y;
    this.width = width;
    this.height = height;
    this.right = x + width;
    this.bottom = y + height;
  }

  toJSON() {
    return {
      x: this.x,
      y: this.y,
      left: this.left,
      top: this.top,
      width: this.width,
      height: this.height,
      right: this.right,
      bottom: this.bottom,
    };
  }
}

describe("PackOpening inspection origin continuity and single-tilt authority", () => {
  const originalDOMRect = globalThis.DOMRect;

  beforeEach(() => {
    (globalThis as unknown as { DOMRect: typeof FakeDOMRect }).DOMRect = FakeDOMRect;
  });

  afterEach(() => {
    if (originalDOMRect === undefined) {
      delete (globalThis as { DOMRect?: unknown }).DOMRect;
    } else {
      globalThis.DOMRect = originalDOMRect;
    }
  });

  test("resolves the exact same stationary slot frame for initial click and keyboard stepping", () => {
    const slotRect0 = new FakeDOMRect(120, 180, 184, 257) as unknown as DOMRect;
    const slotRect1 = new FakeDOMRect(320, 180, 184, 257) as unknown as DOMRect;
    const tiltedInnerRect1 = new FakeDOMRect(310, 165, 204, 275) as unknown as DOMRect;

    const frame0 = { getBoundingClientRect: () => slotRect0 } as unknown as Element;
    const frame1 = { getBoundingClientRect: () => slotRect1 } as unknown as Element;
    const tiltedButton1 = { getBoundingClientRect: () => tiltedInnerRect1 } as unknown as Element;

    const fakeList = {
      querySelectorAll(selector: string) {
        if (selector === PACK_CARD_SLOT_FRAME_SELECTOR) return [frame0, frame1];
        if (selector === "[data-card-slot]") return [frame0, tiltedButton1];
        return [];
      },
    } as unknown as ParentNode;

    const card = {
      name: "Snapcaster Mage",
      layout: "normal",
      typeLine: "Creature — Human Wizard",
    };

    // Initial click on slot 1 (even if fallbackRect differs) measures the stationary frame element.
    const clickMeasurement = measurePackCardSlot(fakeList, 1, card, tiltedInnerRect1);
    // Keyboard stepping (ArrowRight from 0 -> 1) measures the exact same stationary frame element.
    const stepMeasurement = measurePackCardSlot(fakeList, 1, card);

    expect(clickMeasurement).not.toBeNull();
    expect(stepMeasurement).toEqual(clickMeasurement);
    expect(stepMeasurement?.sourceRect).toBe(slotRect1);
    expect(stepMeasurement?.rotated).toBe(false);
  });

  test("identifies sideways pack cards (split/battle/room/planar) for rotated origin measurement", () => {
    expect(
      isSidewaysPackCard({
        name: "Lightning Bolt",
        layout: "normal",
        typeLine: "Instant",
      }),
    ).toBe(false);
    expect(
      isSidewaysPackCard({
        name: "Invasion of Zendikar // Awakened Skyclave",
        layout: "battle",
        typeLine: "Battle — Siege // Creature — Elemental",
      }),
    ).toBe(true);
    expect(
      isSidewaysPackCard({
        name: "Fire // Ice",
        layout: "split",
        typeLine: "Instant // Instant",
      }),
    ).toBe(true);
  });

  test("resolves stationary sealed grant frame identically for click and keyboard stepping", () => {
    const rect = new FakeDOMRect(400, 210, 184, 257) as unknown as DOMRect;
    const sealedFrame = { getBoundingClientRect: () => rect } as unknown as Element;
    const fakeList = {
      querySelectorAll(selector: string) {
        return selector === PACK_SEALED_SLOT_FRAME_SELECTOR ? [sealedFrame] : [];
      },
    } as unknown as ParentNode;

    const resolved = resolvePackSlotFrameElement(
      fakeList,
      PACK_SEALED_SLOT_FRAME_SELECTOR,
      0,
    );
    expect(resolved).toBe(sealedFrame);

    const boosterSquare = buildSealedGrantSquareRect(
      resolved!.getBoundingClientRect(),
      "booster_pack",
    );
    expect(boosterSquare.width).toBe(257);
    expect(boosterSquare.height).toBe(257);
    expect(boosterSquare.left + boosterSquare.width / 2).toBe(400 + 92);
    expect(boosterSquare.top + boosterSquare.height / 2).toBe(210 + 128.5);

    const boxSquare = buildSealedGrantSquareRect(
      resolved!.getBoundingClientRect(),
      "booster_box",
    );
    expect(boxSquare.width).toBe(184);
    expect(boxSquare.height).toBe(184);
  });

  test("disables slot CSS tilt on revealed foils, promo-foils, serialized, and special-border cards (zero double rotation)", () => {
    const nonfoil = { finish: "nonfoil" };
    const traditionalFoil = { finish: "foil" };
    const galaxyFoil = { finish: "Galaxy Foil" };
    const manaPromoFoil = { finish: "nonfoil", promoTypes: ["manafoil"] };
    const serialized = { finish: "nonfoil", serialNumber: "042 / 500" };
    const whiteBorder = { finish: "nonfoil", borderColor: "white" as const };
    const squareCorners = { finish: "nonfoil", squareCorners: true };

    expect(cardUsesWebGLStage(nonfoil)).toBe(false);
    expect(cardUsesWebGLStage(traditionalFoil)).toBe(true);
    expect(cardUsesWebGLStage(galaxyFoil)).toBe(true);
    expect(cardUsesWebGLStage(manaPromoFoil)).toBe(true);
    expect(cardUsesWebGLStage(serialized)).toBe(true);
    expect(cardUsesWebGLStage(whiteBorder)).toBe(true);
    expect(cardUsesWebGLStage(squareCorners)).toBe(true);

    // Face-down slots tilt until revealed; once revealed, WebGL stages own tilt exclusively.
    expect(
      shouldApplyPackSlotTilt({
        isUp: false,
        reduce: false,
        isLifted: false,
        card: traditionalFoil,
      }),
    ).toBe(true);
    expect(
      shouldApplyPackSlotTilt({
        isUp: true,
        reduce: false,
        isLifted: false,
        card: traditionalFoil,
      }),
    ).toBe(false);
    expect(
      shouldApplyPackSlotTilt({
        isUp: true,
        reduce: false,
        isLifted: false,
        card: manaPromoFoil,
      }),
    ).toBe(false);
    expect(
      shouldApplyPackSlotTilt({
        isUp: true,
        reduce: false,
        isLifted: false,
        card: serialized,
      }),
    ).toBe(false);
    expect(
      shouldApplyPackSlotTilt({
        isUp: true,
        reduce: false,
        isLifted: false,
        card: whiteBorder,
      }),
    ).toBe(false);
    expect(
      shouldApplyPackSlotTilt({
        isUp: true,
        reduce: false,
        isLifted: false,
        card: squareCorners,
      }),
    ).toBe(false);

    // Revealed nonfoil cards receive unified slot CSS tilt unless lifted or reduced-motion.
    expect(
      shouldApplyPackSlotTilt({
        isUp: true,
        reduce: false,
        isLifted: false,
        card: nonfoil,
      }),
    ).toBe(true);
    expect(
      shouldApplyPackSlotTilt({
        isUp: true,
        reduce: false,
        isLifted: true,
        card: nonfoil,
      }),
    ).toBe(false);
    expect(
      shouldApplyPackSlotTilt({
        isUp: true,
        reduce: true,
        isLifted: false,
        card: nonfoil,
      }),
    ).toBe(false);
  });
});
