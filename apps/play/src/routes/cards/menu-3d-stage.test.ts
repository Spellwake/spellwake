import { describe, expect, test } from "bun:test";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import {
  cardTileTiltHandlers,
  computeMenuCardTilt,
  computeMenuFlipPose,
} from "./card-tilt";
import { hidePromotedSourceElement } from "./card-preview-policy";

const REPO_ROOT = resolve(import.meta.dir, "../../../../..");

function stripComments(source: string): string {
  return source
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/^\s*\/\/.*$/gm, "");
}

describe("Unified pooled 3D menu card stage architecture", () => {
  test("FoilCardCanvas eliminates the 16ms setTimeout + rAF cold-mount delay and caches dynamic stage module", () => {
    const source = stripComments(
      readFileSync(
        join(REPO_ROOT, "apps/play/src/routes/cards/FoilCardCanvas.tsx"),
        "utf8",
      ),
    );

    // Zero artificial setTimeout mount delay.
    expect(source.includes("setTimeout")).toBe(false);
    // Uses the unified pooled physical menu card stage API.
    expect(source).toContain("mountPhysicalMenuCardStage");
    // Keeps foil-card-stage behind the dynamic loader and caches the resolved module.
    expect(source).toContain("loadFoilCardStage");
    expect(source).toContain("cachedStageModule");
    // Never statically imports foil-card-stage.
    expect(source).not.toMatch(/from\s+["'][^"']*foil-card-stage["']/);
    // Drives 180° DFC physical flip through computeMenuFlipPose (backed by computePhysicalFlipPose).
    expect(source).toContain("computeMenuFlipPose");
    expect(source).toContain("setFlipPose");
    // Respects UI reduced-motion consistently.
    expect(source).toContain("useAllowsControlMotion");
    expect(source).toContain("setReducedMotion");
  });

  test("CardFace, CardPreviewFace, CardPreviewStage, and CardZoomOverlay unify BOTH foil and non-foil inspection onto the shared 3D stage", () => {
    const cardFace = stripComments(
      readFileSync(
        join(REPO_ROOT, "apps/play/src/routes/cards/CardFace.tsx"),
        "utf8",
      ),
    );
    const previewFace = stripComments(
      readFileSync(
        join(REPO_ROOT, "apps/play/src/routes/cards/CardPreviewFace.tsx"),
        "utf8",
      ),
    );
    const previewStage = stripComments(
      readFileSync(
        join(REPO_ROOT, "apps/play/src/routes/cards/CardPreviewStage.tsx"),
        "utf8",
      ),
    );
    const zoomOverlay = stripComments(
      readFileSync(
        join(REPO_ROOT, "apps/play/src/routes/cards/CardZoomOverlay.tsx"),
        "utf8",
      ),
    );

    // CardFace must NOT split interactive inspection between non-foil CSS vs foil WebGL.
    expect(cardFace).not.toContain("needsWebGLStage");
    expect(cardFace).toContain("wantsInteractiveStage");
    expect(cardFace).toContain("stageFailed");
    expect(cardFace).toContain("data-physical-3d-stage");
    // Virtualized non-interactive gallery tiles remain 2D / cached stills until hovered (foils).
    expect(cardFace).toContain("wantsHoverFoilStage");

    // CardPreviewFace delegates physical 3D flips when on the pooled 3D stage (zero double-flip).
    expect(previewFace).toContain("usePhysical3DFlip");
    expect(previewFace).toContain("onStageFallbackChange");

    // CardPreviewStage & CardZoomOverlay pass front + back URLs and wear/border/serial parity.
    expect(previewStage).toContain("backUrl={resolvedBackUrl}");
    expect(previewStage).toContain("wearTier={wearTier}");
    expect(zoomOverlay).toContain("backUrl={resolvedBackUrl}");
    expect(zoomOverlay).toContain("wearTier={card.wearTier}");
    expect(zoomOverlay).toContain("hidePromotedSourceElement");
  });

  test("unified DFC flip and pointer tilt respect reducedMotion and prevent double-tilt when pooled 3D stage is active", () => {
    // Pointer tilt: active motion vs reducedMotion.
    const normalTilt = computeMenuCardTilt(0.75, -0.5, {
      mode: "inspect",
      reducedMotion: false,
    });
    expect(Math.abs(normalTilt.pitchDeg)).toBeGreaterThan(1);
    expect(Math.abs(normalTilt.yawDeg)).toBeGreaterThan(1);
    expect(Math.abs(normalTilt.foilTiltX)).toBeGreaterThan(0.1);
    expect(Math.abs(normalTilt.foilTiltY)).toBeGreaterThan(0.1);

    const reducedTilt = computeMenuCardTilt(0.75, -0.5, {
      mode: "inspect",
      reducedMotion: true,
    });
    expect(reducedTilt.pitchDeg).toBe(0);
    expect(reducedTilt.yawDeg).toBe(0);
    expect(reducedTilt.foilTiltX).toBe(0);
    expect(reducedTilt.foilTiltY).toBe(0);
    expect(reducedTilt.cssTransform).toBe("");

    // DFC 180° flip pose: smooth lift & rotation vs reducedMotion instant snap.
    const midFlip = computeMenuFlipPose("back", 0.5, { reducedMotion: false });
    expect(midFlip.pose.angleRad).toBeCloseTo(Math.PI / 2, 4);
    expect(midFlip.pose.liftZ).toBeGreaterThan(0.2);

    const endFlip = computeMenuFlipPose("back", 1, { reducedMotion: false });
    expect(endFlip.pose.angleRad).toBeCloseTo(Math.PI, 4);
    expect(endFlip.showBack).toBe(true);

    const reducedMidFlip = computeMenuFlipPose("back", 0.5, {
      reducedMotion: true,
    });
    expect(reducedMidFlip.pose.angleRad).toBeCloseTo(Math.PI, 4);
    expect(reducedMidFlip.pose.liftZ).toBe(0);

    // Zero double-tilt when an element hosts the pooled 3D physical stage.
    const cssVars = new Map<string, string>();
    const fakeTile = {
      dataset: { physicalMenuStage: "true" },
      querySelector: () => null,
      getBoundingClientRect: () => ({
        left: 0,
        top: 0,
        width: 240,
        height: 336,
      }),
      style: {
        setProperty: (k: string, v: string) => {
          cssVars.set(k, v);
        },
      },
    } as unknown as HTMLElement;

    const handlers = cardTileTiltHandlers({ mode: "browse" });
    handlers.onPointerMove({
      pointerType: "mouse",
      clientX: 220,
      clientY: 20,
      currentTarget: fakeTile,
    } as never);
    expect(cssVars.get("--sw-tilt-x")).toBe("0deg");
    expect(cssVars.get("--sw-tilt-y")).toBe("0deg");
    expect(cssVars.get("--sw-tilt-scale")).toBe("1");
  });

  test("hidePromotedSourceElement hides the originating tile cleanly while lifted and restores exact styles on dismiss", () => {
    const attrs = new Map<string, string>();
    const el = {
      style: { opacity: "0.95", pointerEvents: "auto" },
      hasAttribute: (k: string) => attrs.has(k),
      getAttribute: (k: string) => attrs.get(k) ?? null,
      setAttribute: (k: string, v: string) => {
        attrs.set(k, v);
      },
      removeAttribute: (k: string) => {
        attrs.delete(k);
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
  });

  test("foil-card-stage remains dynamically code-split with 0 static runtime importers in source and built dist assets", () => {
    const boosterIndex = stripComments(
      readFileSync(
        join(REPO_ROOT, "packages/booster-pack/src/index.ts"),
        "utf8",
      ),
    );
    // Must only contain `export type` from ./foil-card-stage and dynamic `import("./foil-card-stage")`.
    expect(boosterIndex).toContain('import("./foil-card-stage")');
    expect(boosterIndex).not.toMatch(
      /^\s*export\s+\{[^}]*\}\s+from\s+["']\.\/foil-card-stage["']/m,
    );
    expect(boosterIndex).not.toMatch(
      /^\s*import\s+(?!type\b)[^;\n]*from\s+["']\.\/foil-card-stage["']/m,
    );

    // If `apps/play/dist/assets` is built, verify zero static imports of the foil-card-stage chunk.
    const distAssetsDir = join(REPO_ROOT, "apps/play/dist/assets");
    if (existsSync(distAssetsDir)) {
      const files = readdirSync(distAssetsDir).filter((f) => f.endsWith(".js"));
      const foilStageChunks = files.filter((f) =>
        /^foil-card-stage-[^.]+\.js$/.test(f),
      );
      expect(foilStageChunks.length).toBeGreaterThan(0);

      for (const chunk of foilStageChunks) {
        const staticImporters: string[] = [];
        for (const file of files) {
          if (file === chunk) continue;
          const content = readFileSync(join(distAssetsDir, file), "utf8");
          // Static ES import statements reference `./foil-card-stage-...js` outside dynamic import() calls.
          const staticImportPattern = new RegExp(
            `(?:^|[;\\n])import\\s[^;\\n]*["']\\.\\/${chunk.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}["']`,
          );
          if (staticImportPattern.test(content)) {
            staticImporters.push(file);
          }
        }
        expect(
          staticImporters,
          `Expected 0 static importers of ${chunk} in apps/play/dist/assets`,
        ).toEqual([]);
      }
    }
  });
});
