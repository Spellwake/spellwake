import { describe, expect, test } from "bun:test";
import {
  applyZoomLiftedState,
  eventCardPoolKey,
  findBuilderEntryOriginElement,
  INITIAL_ORIGIN_ZOOM_STATE,
  normalizeCardBorderColor,
  originZoomReducer,
  resolveEventCardBackUrl,
  resolveEventCardFinish,
  resolveOriginRect,
  toEventCardZoomCard,
  toEventInspectorPreview,
  type OriginZoomState,
  type SealedZoomProduct,
} from "./event-card-inspection";

function fakeRect(x: number, y: number, width: number, height: number): DOMRect {
  return {
    x,
    y,
    width,
    height,
    top: y,
    left: x,
    right: x + width,
    bottom: y + height,
    toJSON() {
      return { x, y, width, height, top: y, left: x, right: x + width, bottom: y + height };
    },
  };
}

function fakeElement(rect: DOMRect, initialOpacity = "", initialPointer = ""): HTMLElement {
  const attrs = new Map<string, string>();
  const style = {
    opacity: initialOpacity,
    pointerEvents: initialPointer,
  };
  return {
    style,
    getBoundingClientRect: () => rect,
    setAttribute: (name: string, value: string) => {
      attrs.set(name, value);
    },
    getAttribute: (name: string) => attrs.get(name) ?? null,
    removeAttribute: (name: string) => {
      attrs.delete(name);
    },
  } as unknown as HTMLElement;
}

describe("event-card-inspection payload fidelity", () => {
  test("preserves full foil, etched, promo, border, and DFC printing metadata for Draft & Limited inspectors", () => {
    const dfcFront =
      "https://cards.scryfall.io/normal/front/a/b/ab123456-1234-1234-1234-1234567890ab.jpg";
    const preview = toEventInspectorPreview({
      name: "Fable of the Mirror-Breaker // Reflection of Kiki-Jiki",
      faceUrl: dfcFront,
      finish: "etched",
      setCode: "neo",
      collectorNumber: "381",
      layout: "transform",
      typeLine: "Enchantment — Saga // Enchantment Creature — Goblin Shaman",
      promoTypes: ["boosterfun", "surgefoil"],
      frameEffects: ["showcase"],
      borderColor: "borderless",
      fullArt: true,
      squareCorners: true,
      serialNumber: "042 / 500",
    });

    expect(preview.url).toBe(dfcFront);
    expect(preview.backUrl).toBe(dfcFront.replace("/front/", "/back/"));
    expect(preview.setCode).toBe("NEO");
    expect(preview.collectorNumber).toBe("381");
    expect(preview.layout).toBe("transform");
    expect(preview.promoTypes).toEqual(["boosterfun", "surgefoil"]);
    expect(preview.borderColor).toBe("borderless");
    expect(preview.squareCorners).toBe(true);
    expect(preview.serialNumber).toBe("042 / 500");
    expect(preview.finish).toContain("Foil");
    expect(preview.hideFinishTag).toBe(false);
  });

  test("omits finish tag cleanly when a card has no explicit finish or treatment metadata", () => {
    const preview = toEventInspectorPreview({
      name: "Lightning Bolt",
      faceUrl: "https://cards.scryfall.io/normal/front/1/2/1234.jpg",
      typeLine: "Instant",
    });

    expect(preview.finish).toBe("Nonfoil");
    expect(preview.hideFinishTag).toBe(true);
    expect(preview.backUrl).toBeNull();
  });

  test("preserves complete CardZoomCard fields and normalizes invalid border colors", () => {
    const zoomCard = toEventCardZoomCard({
      name: "Invasion of Ikoria // Zilortha, Apex of Ikoria",
      backName: "Zilortha, Apex of Ikoria",
      faceUrl: "https://cards.scryfall.io/normal/front/5/d/5d59c8f2.jpg",
      oracleText: "When Invasion of Ikoria enters, search your library.",
      finish: "foil",
      setCode: "mom",
      collectorNumber: "190",
      layout: "transform",
      typeLine: "Battle — Siege // Legendary Creature — Dinosaur",
      promoTypes: ["prerelease"],
      borderColor: "GOLD",
      squareCorners: true,
      serialNumber: "007 / 500",
    });

    expect(zoomCard).toMatchObject({
      url: "https://cards.scryfall.io/normal/front/5/d/5d59c8f2.jpg",
      backUrl: "https://cards.scryfall.io/normal/back/5/d/5d59c8f2.jpg",
      name: "Invasion of Ikoria // Zilortha, Apex of Ikoria",
      backName: "Zilortha, Apex of Ikoria",
      rulesText: "When Invasion of Ikoria enters, search your library.",
      setCode: "MOM",
      collectorNumber: "190",
      layout: "transform",
      borderColor: "gold",
      squareCorners: true,
      serialNumber: "007 / 500",
    });
    expect(zoomCard.finish).toContain("Foil");

    expect(normalizeCardBorderColor("silver")).toBe("silver");
    expect(normalizeCardBorderColor("purple")).toBeNull();
    expect(normalizeCardBorderColor(null)).toBeNull();
    expect(resolveEventCardFinish({ finish: null })).toBeNull();
    expect(
      resolveEventCardBackUrl({
        layout: "modal_dfc",
        faceUrl: "https://cards.scryfall.io/normal/front/1/2/1234.jpg",
      }),
    ).toBe("https://cards.scryfall.io/normal/back/1/2/1234.jpg");
  });

  test("resolveEventCardFinish is idempotent and preserves already-formatted treatments without upgrading nonfoils", () => {
    expect(resolveEventCardFinish({ finish: "Full Art · Nonfoil" })).toBe(
      "Full Art · Nonfoil",
    );
    expect(resolveEventCardFinish({ finish: "Full Art · Foil" })).toBe(
      "Full Art · Foil",
    );
    expect(resolveEventCardFinish({ finish: "Original Frame Foil" })).toBe(
      "Original Frame Foil",
    );
    // Already-formatted nonfoil treatments with promoTypes must never be misclassified as foil.
    expect(
      resolveEventCardFinish({
        finish: "Borderless · Nonfoil",
        promoTypes: ["manafoil"],
      }),
    ).toBe("Borderless · Nonfoil");

    const firstPass = resolveEventCardFinish({
      finish: "nonfoil",
      borderColor: "borderless",
      promoTypes: ["surgefoil"],
    });
    const secondPass = resolveEventCardFinish({
      finish: firstPass,
      borderColor: "borderless",
      promoTypes: ["surgefoil"],
    });
    expect(secondPass).toBe(firstPass);
  });

  test("eventCardPoolKey separates distinct finishes/printings while stacking identical copies", () => {
    const nonfoil = eventCardPoolKey({
      name: "Lightning Bolt",
      finish: "Nonfoil",
      setCode: "M10",
      collectorNumber: "146",
      faceUrl: "https://cards.scryfall.io/normal/front/a/b/bolt.jpg",
    });
    const foil = eventCardPoolKey({
      name: "Lightning Bolt",
      finish: "Foil",
      setCode: "M10",
      collectorNumber: "146",
      faceUrl: "https://cards.scryfall.io/normal/front/a/b/bolt.jpg",
    });
    const secondNonfoil = eventCardPoolKey({
      name: "Lightning Bolt",
      finish: "Nonfoil",
      setCode: "M10",
      collectorNumber: "146",
      faceUrl: "https://cards.scryfall.io/normal/front/a/b/bolt.jpg",
    });
    expect(nonfoil).toBe(secondNonfoil);
    expect(nonfoil).not.toBe(foil);

    // Cards without printing variant metadata continue grouping by plain card name.
    expect(eventCardPoolKey({ name: "Grizzly Bears" })).toBe("Grizzly Bears");
    // Explicit poolKey always wins (used by registered sideboard pools).
    expect(
      eventCardPoolKey({ name: "Island", poolKey: "reg:island:neo-295" }),
    ).toBe("reg:island:neo-295");
  });
});

describe("origin element resolution & rect capture", () => {
  test("findBuilderEntryOriginElement locates real rendered entry elements including special characters", () => {
    const entryId = "main:Lightning Bolt|foil|M10|146|https://example.test/bolt.jpg";
    const expectedEl = fakeElement(fakeRect(120, 240, 210, 294));
    let queriedSelector: string | null = null;
    const container = {
      querySelector: (selector: string) => {
        queriedSelector = selector;
        return expectedEl;
      },
    } as unknown as HTMLElement;

    const found = findBuilderEntryOriginElement(container, entryId);
    expect(found).toBe(expectedEl);
    expect(queriedSelector ?? "").toContain("data-entry-id=");
    expect(findBuilderEntryOriginElement(null, entryId)).toBeNull();
    expect(findBuilderEntryOriginElement(container, null)).toBeNull();
  });

  test("resolveOriginRect returns actual element rect and rejects empty/detached rects", () => {
    const realRect = fakeRect(48, 92, 180, 252);
    expect(resolveOriginRect(fakeElement(realRect))).toEqual(realRect);
    expect(resolveOriginRect(fakeElement(fakeRect(0, 0, 0, 0)))).toBeNull();
    expect(resolveOriginRect(null)).toBeNull();
  });
});

describe("unified origin-tracked zoom lifecycle", () => {
  const sampleCard = toEventCardZoomCard({
    name: "Sheoldred, the Apocalypse",
    faceUrl: "https://cards.scryfall.io/normal/front/d/6/sheoldred.jpg",
    finish: "foil",
    setCode: "DMU",
  });
  const sampleProduct: SealedZoomProduct = {
    setCode: "FDN",
    setName: "Foundations",
    title: "Foundations Play Booster",
    productLine: "play_booster",
    modelKind: "booster_pack",
  };

  test("lifts from actual element rect, preserves portalTarget & origin during return flight, and restores on exit_complete", () => {
    const el = fakeElement(fakeRect(320, 180, 190, 266));
    const dialogPortal = {} as Element;
    const rect = resolveOriginRect(el)!;

    const opened: OriginZoomState = originZoomReducer(INITIAL_ORIGIN_ZOOM_STATE, {
      type: "open_card",
      card: sampleCard,
      sourceEl: el,
      sourceKey: "league-event:evt-1",
      sourceRect: rect,
      origin: { dx: -80, dy: -40, scale: 0.45, width: 420 },
      portalTarget: dialogPortal,
    });
    expect(opened.active?.kind).toBe("card");
    expect(opened.closing).toBe(false);
    expect(opened.active?.portalTarget).toBe(dialogPortal);
    expect(opened.active?.kind === "card" ? opened.active.sourceRect : null).toEqual(rect);
    expect(opened.liftedEl).toBe(el);
    expect(opened.liftedKey).toBe("league-event:evt-1");

    // Closing keeps active (including portalTarget, sourceRect, and origin) and liftedEl
    // intact while setting closing=true so top-layer <dialog> FLIP return completes cleanly.
    const closing = originZoomReducer(opened, { type: "close" });
    expect(closing.closing).toBe(true);
    expect(closing.active).toBe(opened.active);
    expect(closing.active?.portalTarget).toBe(dialogPortal);
    expect(closing.liftedEl).toBe(el);
    expect(closing.liftedKey).toBe("league-event:evt-1");

    // Exit completion clears active/closing and restores originating element cleanly.
    const restored = originZoomReducer(closing, { type: "exit_complete" });
    expect(restored).toEqual(INITIAL_ORIGIN_ZOOM_STATE);
  });

  test("stale exit_complete does not restore a newly opened target, and reset clears deterministically", () => {
    const cardEl = fakeElement(fakeRect(100, 120, 66, 80));
    const packEl = fakeElement(fakeRect(220, 120, 66, 80));

    const withCard = originZoomReducer(INITIAL_ORIGIN_ZOOM_STATE, {
      type: "open_card",
      card: sampleCard,
      sourceEl: cardEl,
      sourceKey: "prize-card:1",
      sourceRect: resolveOriginRect(cardEl),
      origin: { dx: -200, dy: -100, scale: 0.2, width: 420 },
      portalTarget: null,
    });
    const switchedToPack = originZoomReducer(withCard, {
      type: "open_sealed",
      product: sampleProduct,
      sourceEl: packEl,
      sourceKey: "prize-sealed:2",
      origin: { dx: -100, dy: -100, scale: 0.2, width: 500 },
      portalTarget: null,
    });

    // Late exit_complete from the previous overlay must NOT clear the active pack lift.
    const afterStaleExit = originZoomReducer(switchedToPack, {
      type: "exit_complete",
    });
    expect(afterStaleExit).toBe(switchedToPack);
    expect(afterStaleExit.liftedEl).toBe(packEl);

    // Reset (e.g. changing modal event or advancing draft pack) clears everything.
    const reset = originZoomReducer(afterStaleExit, { type: "reset" });
    expect(reset).toEqual(INITIAL_ORIGIN_ZOOM_STATE);
  });

  test("applyZoomLiftedState hides originating DOM node and deterministically restores prior inline styles", () => {
    const el = fakeElement(fakeRect(40, 60, 190, 266), "0.95", "auto");
    const restore = applyZoomLiftedState(el);

    expect(el.getAttribute("data-zoom-lifted")).toBe("true");
    expect(el.style.opacity).toBe("0");
    expect(el.style.pointerEvents).toBe("none");

    restore();
    expect(el.getAttribute("data-zoom-lifted")).toBeNull();
    expect(el.style.opacity).toBe("0.95");
    expect(el.style.pointerEvents).toBe("auto");
  });
});
