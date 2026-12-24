import { describe, expect, test } from "bun:test";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";

const REPO_ROOT = resolve(import.meta.dir, "../../../..");

function listSourceFiles(dir: string): string[] {
  const entries = readdirSync(dir, { withFileTypes: true });
  const results: string[] = [];
  for (const entry of entries) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      results.push(...listSourceFiles(full));
    } else if (
      entry.isFile() &&
      /\.(ts|tsx)$/.test(entry.name) &&
      !entry.name.endsWith(".test.ts") &&
      !entry.name.endsWith(".test.tsx")
    ) {
      results.push(full);
    }
  }
  return results;
}

/**
 * Strip line and block comments so regression assertions inspect executable
 * imports, types, JSX, and runtime code rather than explanatory doc comments.
 */
function stripComments(source: string): string {
  return source
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/^\s*\/\/.*$/gm, "");
}

describe("Zero-legacy unified physical card architecture", () => {
  test("every retired legacy card renderer, pile browser, and duplicate tilt file stays deleted", () => {
    const retiredFiles = [
      "apps/play/src/components/stage/tilt-hover.ts",
      "apps/play/src/routes/market/browse-tile-tilt.ts",
      "packages/game-scene/src/library-back.ts",
      "apps/play/src/routes/match/FoldedStackBrowser.tsx",
      "apps/play/src/routes/match/CardInspectOverlay.tsx",
      "apps/play/src/routes/match/MatchCardFace.tsx",
      "apps/play/src/routes/match/CompositedTriggerCard.tsx",
      "apps/play/src/routes/match/use-card-move.ts",
      "apps/play/src/match/opening-deal.ts",
      "apps/play/src/match/pile-layout.ts",
    ];

    for (const rel of retiredFiles) {
      expect(existsSync(join(REPO_ROOT, rel))).toBe(false);
    }
  });

  test("play app and game-scene contain zero references to retired tilt-hover or browse-tile-tilt modules", () => {
    const dirs = [
      join(REPO_ROOT, "apps/play/src"),
      join(REPO_ROOT, "packages/game-scene/src"),
    ];
    const forbidden = [
      "tilt-hover",
      "tiltHoverHandlers",
      "TiltHoverOptions",
      "browse-tile-tilt",
    ];

    for (const dir of dirs) {
      for (const file of listSourceFiles(dir)) {
        const code = stripComments(readFileSync(file, "utf8"));
        const rel = relative(REPO_ROOT, file);
        for (const token of forbidden) {
          expect(code.includes(token), `${rel} must not reference ${token}`).toBe(
            false,
          );
        }
      }
    }
  });

  test("card-tilt.ts is the sole card tilt authority backed by @spellwake/game-scene/physical-card", () => {
    const tiltFile = join(REPO_ROOT, "apps/play/src/routes/cards/card-tilt.ts");
    const tiltSource = readFileSync(tiltFile, "utf8");
    expect(tiltSource).toContain("@spellwake/game-scene/physical-card");
    expect(tiltSource).toContain("computePhysicalCardTilt");
    expect(tiltSource).toContain("computePhysicalFlipPose");
    expect(tiltSource).toContain("normalizeCardPointer");
    expect(tiltSource).toContain("resolveCardCursor");
    expect(tiltSource).toContain("export function cardTilt(");
    expect(tiltSource).toContain("export function cardTileTiltHandlers");
    expect(tiltSource).toContain("export function unifiedTileTilt(");

    const browseTileSource = readFileSync(
      join(REPO_ROOT, "apps/play/src/components/stage/BrowseTile.tsx"),
      "utf8",
    );
    expect(browseTileSource).toContain("cardTileTiltHandlers");
    expect(browseTileSource).toContain("../../routes/cards/card-tilt");

    const stageIndexSource = readFileSync(
      join(REPO_ROOT, "apps/play/src/components/stage/index.ts"),
      "utf8",
    );
    expect(stageIndexSource).not.toContain("tilt-hover");
    expect(stageIndexSource).not.toContain("tiltHoverHandlers");
  });

  test("live match routes and match model contain zero legacy DOM card replacements, cloning, or arrival heuristics", () => {
    const matchDirs = [
      join(REPO_ROOT, "apps/play/src/routes/match"),
      join(REPO_ROOT, "apps/play/src/match"),
    ];
    const diagnosticsFiles = new Set([
      "apps/play/src/match/card-continuity-gates.ts",
      "apps/play/src/match/card-diagnostics.ts",
    ]);
    const forbiddenTokens = [
      "CompactSpellStack",
      "OriginalCardFace",
      "CardZoomOverlay",
      "FoilCardCanvas",
      "CardPreviewStage",
      "StageZoomOverlay",
      "FoldedStackBrowser",
      "CardInspectOverlay",
      "MatchCardFace",
      "CompositedTriggerCard",
      "CastSource",
      "cloneNode(",
      "preparedFace",
      "hoverFace",
      "readingKey",
      "resolvingCard",
      "inspectingHandle",
      "use-card-move",
      "opening-deal",
      "pile-layout",
      "readRenderTargetPixels",
    ];

    for (const dir of matchDirs) {
      for (const file of listSourceFiles(dir)) {
        const rel = relative(REPO_ROOT, file).replace(/\\/g, "/");
        if (diagnosticsFiles.has(rel)) continue;
        const code = stripComments(readFileSync(file, "utf8"));
        for (const token of forbiddenTokens) {
          // CastSourceView is the zero-card-face view-model type consumed by PhysicalCastingChrome.
          if (token === "CastSource") {
            const withoutViewType = code.replace(/\bCastSourceView\b/g, "");
            expect(
              withoutViewType.includes("CastSource"),
              `${rel} must not contain legacy CastSource component`,
            ).toBe(false);
            continue;
          }
          // CompositedTriggerCardSpec is the pure 3D texture-rasterization data spec in trigger-card-spec.ts.
          if (token === "CompositedTriggerCard") {
            const withoutSpecType = code.replace(/\bCompositedTriggerCardSpec\b/g, "");
            expect(
              withoutSpecType.includes("CompositedTriggerCard"),
              `${rel} must not contain legacy DOM CompositedTriggerCard component`,
            ).toBe(false);
            continue;
          }
          expect(
            code.includes(token),
            `${rel} must not contain legacy token ${token}`,
          ).toBe(false);
        }
      }
    }
  });

  test("foil-card-stage remains dynamically code-split from startup and match table bundles", () => {
    const tableFoil = stripComments(
      readFileSync(
        join(REPO_ROOT, "packages/booster-pack/src/table-foil.ts"),
        "utf8",
      ),
    );
    expect(tableFoil).not.toContain("./foil-card-stage");

    const tableFoilPrint = stripComments(
      readFileSync(
        join(REPO_ROOT, "packages/booster-pack/src/table-foil-print.ts"),
        "utf8",
      ),
    );
    expect(tableFoilPrint).not.toContain("sharedWebGLStudio");

    const connectedCosmetics = stripComments(
      readFileSync(
        join(REPO_ROOT, "apps/play/src/cosmetics/connected-cosmetics.ts"),
        "utf8",
      ),
    );
    expect(connectedCosmetics).not.toMatch(/from\s+["']@spellwake\/game-scene["']/);
    expect(connectedCosmetics).toContain("@spellwake/game-scene/dice");
  });

  test("game-scene contains zero synchronous GPU pixel readbacks or retired library-back capture paths", () => {
    const sceneDir = join(REPO_ROOT, "packages/game-scene/src");
    for (const file of listSourceFiles(sceneDir)) {
      const rel = relative(REPO_ROOT, file).replace(/\\/g, "/");
      const code = stripComments(readFileSync(file, "utf8"));
      expect(
        code.includes("readRenderTargetPixels"),
        `${rel} must not perform synchronous GPU pixel readbacks`,
      ).toBe(false);
      expect(
        code.includes("captureLibraryBack"),
        `${rel} must not contain retired captureLibraryBack helper`,
      ).toBe(false);
      expect(
        code.includes("library-back"),
        `${rel} must not import retired library-back module`,
      ).toBe(false);
    }
  });
});
