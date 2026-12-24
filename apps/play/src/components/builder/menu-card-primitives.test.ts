import { afterEach, describe, expect, test } from "bun:test";
import {
  computePhysicalCardTilt,
  computePhysicalFlipPose,
  normalizeCardPointer,
  resolveCardCursor,
} from "@spellwake/game-scene/physical-card";
import {
  cardPointer,
  cardTileTiltHandlers,
  cardTilt,
  computeMenuCardTilt,
  computeMenuFlipPose,
  resolveMenuCardCursor,
} from "../../routes/cards/card-tilt";
import {
  canFlipCardPreview,
  hidePromotedSourceElement,
  isContentWarningCard,
  resetContentWarningRevealsForTests,
  resolveCardFlipPreview,
  revealContentWarningCard,
  shouldBlurContentWarningCard,
} from "../../routes/cards/card-preview-policy";
import { buildBuilderZoomCard } from "./builder-card-preview";

const RAD_TO_DEG = 180 / Math.PI;

afterEach(() => {
  resetContentWarningRevealsForTests();
});

describe("unified menu card-tilt parity with @spellwake/game-scene/physical-card", () => {
  test("cardPointer delegates directly to normalizeCardPointer", () => {
    const rect = { left: 100, top: 200, width: 200, height: 280 };
    for (const [x, y] of [
      [100, 200],
      [200, 340],
      [300, 480],
      [50, 999],
    ] as const) {
      expect(cardPointer(rect, x, y)).toEqual(normalizeCardPointer(rect, x, y));
    }
  });

  test("computeMenuCardTilt matches computePhysicalCardTilt across browse and inspect modes", () => {
    for (const mode of ["browse", "inspect"] as const) {
      const expected = computePhysicalCardTilt(0.65, -0.4, {
        mode,
        reducedMotion: false,
      });
      const actual = computeMenuCardTilt(0.65, -0.4, {
        mode,
        reducedMotion: false,
      });

      expect(actual.pose.pitchRad).toBeCloseTo(expected.pitchRad, 10);
      expect(actual.pose.yawRad).toBeCloseTo(expected.yawRad, 10);
      expect(actual.pose.rollRad).toBeCloseTo(expected.rollRad, 10);
      expect(actual.pitchDeg).toBeCloseTo(expected.pitchRad * RAD_TO_DEG, 10);
      expect(actual.yawDeg).toBeCloseTo(expected.yawRad * RAD_TO_DEG, 10);
      expect(actual.scale).toBe(expected.scale);
      expect(actual.cssTransform).toContain(`rotateX(${actual.pitchDeg.toFixed(2)}deg)`);
      expect(actual.cssTransform).toContain(`rotateY(${actual.yawDeg.toFixed(2)}deg)`);
      // WebGL foil stage receives the exact same physical angle sign & magnitude.
      expect(actual.foilTiltX * 0.22).toBeCloseTo(expected.pitchRad, 5);
      expect(actual.foilTiltY * 0.28).toBeCloseTo(expected.yawRad, 5);
    }
  });

  test("reducedMotion yields identical zero tilt for both CSS and WebGL foil paths", () => {
    for (const mode of ["browse", "inspect"] as const) {
      const tilt = computeMenuCardTilt(0.9, -0.8, {
        mode,
        reducedMotion: true,
      });
      expect(tilt.reducedMotion).toBe(true);
      expect(tilt.pitchDeg).toBe(0);
      expect(tilt.yawDeg).toBe(0);
      expect(tilt.rollDeg).toBe(0);
      expect(tilt.cssTransform).toBe("");
      expect(tilt.foilTiltX).toBe(0);
      expect(tilt.foilTiltY).toBe(0);
    }
  });

  test("computeMenuFlipPose delegates to computePhysicalFlipPose with midpoint face swap and reducedMotion snap", () => {
    const mid = computeMenuFlipPose("back", 0.5, { reducedMotion: false });
    const physMid = computePhysicalFlipPose("back", 0.5, {
      reducedMotion: false,
    });
    expect(mid.pose.angleRad).toBeCloseTo(physMid.angleRad, 10);
    expect(mid.pose.liftZ).toBeCloseTo(physMid.liftZ, 10);
    expect(mid.scale).toBeGreaterThan(1);

    const pastMid = computeMenuFlipPose("back", 0.75, { reducedMotion: false });
    expect(pastMid.showBack).toBe(true);
    expect(pastMid.faceRotateYDeg).toBeLessThan(0);
    expect(pastMid.faceRotateYDeg).toBeGreaterThan(-90);

    const end = computeMenuFlipPose("back", 1, { reducedMotion: false });
    expect(end.showBack).toBe(true);
    expect(end.faceRotateYDeg).toBeCloseTo(0, 6);
    expect(end.cssTransform).toBe("");

    const reducedBefore = computeMenuFlipPose("back", 0.4, {
      reducedMotion: true,
    });
    const reducedAfter = computeMenuFlipPose("back", 0.5, {
      reducedMotion: true,
    });
    expect(reducedBefore.showBack).toBe(false);
    expect(reducedBefore.pose.liftZ).toBe(0);
    expect(reducedBefore.cssTransform).toBe("");
    expect(reducedAfter.showBack).toBe(true);
    expect(reducedAfter.pose.liftZ).toBe(0);
    expect(reducedAfter.cssTransform).toBe("");
  });

  test("resolveMenuCardCursor delegates to resolveCardCursor", () => {
    expect(resolveMenuCardCursor({ interactive: true })).toBe(
      resolveCardCursor({ targetKind: "card", interactive: true }),
    );
    expect(resolveMenuCardCursor({ held: true })).toBe("grabbing");
    expect(resolveMenuCardCursor({ disabled: true })).toBe("default");
  });

  test("cardTileTiltHandlers suppresses CSS tilt on foil tiles and active foil stages (zero double-tilt)", () => {
    const props = new Map<string, string>();
    const makeFakeTarget = (hasActiveFoilStage: boolean) =>
      ({
        dataset: {},
        style: {
          setProperty(key: string, value: string) {
            props.set(key, value);
          },
        },
        getBoundingClientRect: () => ({
          left: 0,
          top: 0,
          width: 200,
          height: 280,
        }),
        querySelector: (selector: string) =>
          hasActiveFoilStage && selector.includes("data-foil-stage-active")
            ? ({} as Element)
            : null,
      }) as unknown as HTMLElement;

    // 1. Foil tile with `disabled: true` clears CSS tilt variables.
    const foilHandlers = cardTileTiltHandlers({ scale: 1.035, disabled: true });
    foilHandlers.onPointerMove({
      pointerType: "mouse",
      clientX: 180,
      clientY: 20,
      currentTarget: makeFakeTarget(false),
    } as never);
    expect(props.get("--sw-tilt-x")).toBe("0deg");
    expect(props.get("--sw-tilt-y")).toBe("0deg");
    expect(props.get("--sw-tilt-scale")).toBe("1");

    // 2. Tile with live WebGL foil stage active also clears CSS tilt defensively.
    const autoHandlers = cardTileTiltHandlers({ scale: 1.035 });
    autoHandlers.onPointerMove({
      pointerType: "mouse",
      clientX: 180,
      clientY: 20,
      currentTarget: makeFakeTarget(true),
    } as never);
    expect(props.get("--sw-tilt-x")).toBe("0deg");
    expect(props.get("--sw-tilt-y")).toBe("0deg");
    expect(props.get("--sw-tilt-scale")).toBe("1");

    // 3. Nonfoil tile receives unified physical browse tilt and resets cleanly on leave.
    autoHandlers.onPointerMove({
      pointerType: "mouse",
      clientX: 200,
      clientY: 0,
      currentTarget: makeFakeTarget(false),
    } as never);
    expect(props.get("--sw-tilt-x")).toBe("7.00deg");
    expect(props.get("--sw-tilt-y")).toBe("8.00deg");
    expect(props.get("--sw-tilt-scale")).toBe("1.035");

    autoHandlers.onPointerLeave({
      currentTarget: makeFakeTarget(false),
    } as never);
    expect(props.get("--sw-tilt-x")).toBe("0deg");
    expect(props.get("--sw-tilt-y")).toBe("0deg");
    expect(props.get("--sw-tilt-scale")).toBe("1");
  });

  test("cardTilt refuses to double-tilt when an interactive foil stage is active", () => {
    const el = {
      dataset: { interactiveStage: "true" },
      style: { transform: "rotateX(5deg)", transition: "transform 90ms" },
      closest: () => null,
      querySelector: () => null,
    } as unknown as HTMLElement;
    const handlers = cardTilt({ current: el }, 1.02);
    handlers.onPointerMove({
      pointerType: "mouse",
      clientX: 180,
      clientY: 20,
      currentTarget: {
        getBoundingClientRect: () => ({
          left: 0,
          top: 0,
          width: 200,
          height: 280,
        }),
      },
    } as never);
    expect(el.style.transform).toBe("");
    expect(el.style.transition).toBe("");
  });
});

describe("single shared canFlipCardPreview & content-warning policy", () => {
  test("canFlipCardPreview resolves explicit backUrl, derives Scryfall DFC backUrl, and rejects identical URLs", () => {
    const frontScryfall =
      "https://cards.scryfall.io/normal/front/a/b/ab1234.jpg";
    const backScryfall =
      "https://cards.scryfall.io/normal/back/a/b/ab1234.jpg";

    expect(
      resolveCardFlipPreview({
        url: frontScryfall,
        backUrl: null,
        layout: "transform",
        name: "Delver of Secrets // Insectile Aberration",
      }),
    ).toEqual({
      layout: "transform",
      backUrl: backScryfall,
      canFlip: true,
    });

    expect(
      canFlipCardPreview({
        url: frontScryfall,
        backUrl: frontScryfall,
        layout: "transform",
      }),
    ).toBe(false);

    expect(
      canFlipCardPreview({
        url: frontScryfall,
        backUrl: null,
        layout: "normal",
        name: "Lightning Bolt",
      }),
    ).toBe(false);

    expect(
      canFlipCardPreview({
        url: "https://example.test/front.png",
        backUrl: "https://example.test/back.png",
        layout: "modal_dfc",
      }),
    ).toBe(true);
  });

  test("content-warning policy applies identically across canonical names, explicit flags, and reveal sync", () => {
    expect(isContentWarningCard("Crusade")).toBe(true);
    expect(isContentWarningCard("  INVOKE PREJUDICE ")).toBe(true);
    expect(isContentWarningCard("Lightning Bolt")).toBe(false);
    expect(isContentWarningCard("Custom Flagged Card", true)).toBe(true);

    expect(shouldBlurContentWarningCard("Crusade")).toBe(true);
    expect(shouldBlurContentWarningCard("crusade")).toBe(true);

    revealContentWarningCard("Crusade");
    expect(shouldBlurContentWarningCard("Crusade")).toBe(false);
    expect(shouldBlurContentWarningCard("crusade")).toBe(false);
    // Other canonical cards remain blurred until individually revealed.
    expect(shouldBlurContentWarningCard("Cleanse")).toBe(true);

    // DFC front-face reveal syncs with full "Front // Back" backdrop checks.
    expect(
      shouldBlurContentWarningCard("Front Face // Back Face", true),
    ).toBe(true);
    revealContentWarningCard("Front Face");
    expect(
      shouldBlurContentWarningCard("Front Face // Back Face", true),
    ).toBe(false);
  });
});

describe("tile promotion hide/restore and builder finish/flip propagation", () => {
  test("hidePromotedSourceElement deterministically hides and restores original styles & attribute", () => {
    const attrs = new Map<string, string>();
    const el = {
      style: { opacity: "0.95", pointerEvents: "auto" },
      hasAttribute: (name: string) => attrs.has(name),
      getAttribute: (name: string) => attrs.get(name) ?? null,
      setAttribute: (name: string, value: string) => {
        attrs.set(name, value);
      },
      removeAttribute: (name: string) => {
        attrs.delete(name);
      },
    } as unknown as HTMLElement;

    const restore = hidePromotedSourceElement(el);
    expect(el.style.opacity).toBe("0");
    expect(el.style.pointerEvents).toBe("none");
    expect(attrs.get("data-card-lifted")).toBe("true");

    restore();
    expect(el.style.opacity).toBe("0.95");
    expect(el.style.pointerEvents).toBe("auto");
    expect(attrs.has("data-card-lifted")).toBe(false);

    // Calling restore twice is a safe no-op.
    el.style.opacity = "0.5";
    restore();
    expect(el.style.opacity).toBe("0.5");
  });

  test("buildBuilderZoomCard propagates full printing finish, treatments, and derived DFC flip backUrl", () => {
    const frontUrl =
      "https://cards.scryfall.io/normal/front/1/2/123456.jpg";
    const zoomed = buildBuilderZoomCard({
      url: frontUrl,
      backUrl: null,
      name: "Fable of the Mirror-Breaker // Reflection of Kiki-Jiki",
      finish: "Galaxy Foil",
      setCode: "NEO",
      collectorNumber: "141",
      layout: "transform",
      typeLine: "Enchantment — Saga // Enchantment Creature — Goblin Shaman",
      rulesText: "Create a 2/2 red Goblin Shaman creature token.",
      promoTypes: ["galaxyfoil", "serialized"],
      serialNumber: "042 / 500",
      borderColor: "gold",
      squareCorners: true,
      contentWarning: false,
    });

    expect(zoomed.finish).toBe("Galaxy Foil");
    expect(zoomed.promoTypes).toEqual(["galaxyfoil", "serialized"]);
    expect(zoomed.serialNumber).toBe("042 / 500");
    expect(zoomed.borderColor).toBe("gold");
    expect(zoomed.squareCorners).toBe(true);
    expect(zoomed.backUrl).toBe(
      "https://cards.scryfall.io/normal/back/1/2/123456.jpg",
    );
    expect(zoomed.layout).toBe("transform");
  });
});
