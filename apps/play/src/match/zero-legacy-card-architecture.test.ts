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
      "apps/play/src/routes/match/PermanentActions.tsx",
      "apps/play/src/routes/match/permanent-actions.css.ts",
      "apps/play/src/match/mana-wheel.ts",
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

  test("every module in packages/game-scene/src/physical-card/ has real non-test production callers (zero dead runtime abstractions)", () => {
    const physicalCardDir = join(
      REPO_ROOT,
      "packages/game-scene/src/physical-card",
    );
    const retiredDeadFiles = [
      "packages/game-scene/src/physical-card/actor-registry.ts",
      "packages/game-scene/src/physical-card/resource-manager.ts",
      "packages/game-scene/src/physical-card/resource-manager.test.ts",
    ];
    for (const rel of retiredDeadFiles) {
      expect(existsSync(join(REPO_ROOT, rel)), `${rel} must stay deleted`).toBe(
        false,
      );
    }

    const forbiddenDeadSymbols = [
      "CardActorRegistry",
      "PhysicalCardResourceManager",
      "CardMotionEngine",
      "createPhysicalCardRuntime",
    ];
    for (const file of listSourceFiles(physicalCardDir)) {
      const code = stripComments(readFileSync(file, "utf8"));
      const rel = relative(REPO_ROOT, file).replace(/\\/g, "/");
      for (const symbol of forbiddenDeadSymbols) {
        expect(
          code.includes(symbol),
          `${rel} must not contain unused dead runtime symbol ${symbol}`,
        ).toBe(false);
      }
    }

    // Gather all non-test production source files across game-scene (outside physical-card/),
    // apps/play/src, and apps/site/src.
    const productionFiles = [
      ...listSourceFiles(join(REPO_ROOT, "packages/game-scene/src")).filter(
        (f) => !f.replace(/\\/g, "/").includes("/physical-card/"),
      ),
      ...listSourceFiles(join(REPO_ROOT, "apps/play/src")),
      ...listSourceFiles(join(REPO_ROOT, "apps/site/src")),
    ];
    const productionCode = productionFiles
      .map((f) => stripComments(readFileSync(f, "utf8")))
      .join("\n");

    const physicalCardModules = listSourceFiles(physicalCardDir)
      .map((f) => relative(physicalCardDir, f).replace(/\\/g, "/"))
      .filter((rel) => rel !== "index.ts");

    expect(physicalCardModules.length).toBeGreaterThan(0);
    for (const modRel of physicalCardModules) {
      const stem = modRel.replace(/\.ts$/, "");
      const directImport =
        productionCode.includes(`./physical-card/${stem}`) ||
        productionCode.includes(`physical-card/${stem}`);
      expect(
        directImport,
        `physical-card/${modRel} must be imported by non-test production code`,
      ).toBe(true);
    }
  });

  test("@spellwake/ui, play match routes, and control-gallery contain zero legacy retired files or exports", () => {
    for (const rel of [
      "packages/ui/src/stack/CompactSpellStack.tsx",
      "packages/ui/src/stack/TargetConnection.tsx",
      "packages/ui/src/stack/TriggeredAbilityFace.tsx",
      "packages/ui/src/stack/stack.css.ts",
      "packages/ui/src/cards/OriginalCardFace.tsx",
      "packages/ui/src/cards/cards.css.ts",
      "packages/ui/src/identity/PlayerAvatar.tsx",
      "packages/ui/src/identity/identity.css.ts",
      "apps/play/src/routes/match/ActionSheet.tsx",
      "apps/play/src/routes/match/action-sheet.css.ts",
      "apps/play/src/routes/match/FireflySwarmCanvas.tsx",
      "apps/play/src/routes/match/spectator-connecting.css.ts",
    ]) {
      expect(existsSync(join(REPO_ROOT, rel)), `${rel} must remain deleted`).toBe(
        false,
      );
    }

    const uiIndex = stripComments(
      readFileSync(join(REPO_ROOT, "packages/ui/src/index.ts"), "utf8"),
    );
    expect(uiIndex).not.toContain("CompactSpellStack");
    expect(uiIndex).not.toContain("OriginalCardFace");

    for (const rel of [
      "apps/control-gallery/src/StackSpecimens.tsx",
      "apps/control-gallery/src/ModeSpecimens.tsx",
    ]) {
      const code = stripComments(readFileSync(join(REPO_ROOT, rel), "utf8"));
      expect(code, `${rel} must not reference CompactSpellStack`).not.toContain(
        "CompactSpellStack",
      );
      expect(code, `${rel} must not reference OriginalCardFace`).not.toContain(
        "OriginalCardFace",
      );
    }
  });

  test("live-match-scene uses production pooling, critically-damped spring velocity continuity, drag grip sway, hover structural equality, and idle inspect sleep", () => {
    const liveScene = stripComments(
      readFileSync(
        join(REPO_ROOT, "packages/game-scene/src/live-match-scene.ts"),
        "utf8",
      ),
    );
    expect(liveScene).toContain("CardActorPool");
    expect(liveScene).toContain("stepCriticallyDampedSpringVec3");
    expect(liveScene).toContain("springOmegaForProfile");
    expect(liveScene).toContain("createCardDragGripState");
    expect(liveScene).toContain("updateCardDragGrip");
    expect(liveScene).toContain("sameOpeningHandState");
    expect(liveScene).toContain("sameDecisionTrayState");
    expect(liveScene).toContain("actorHasLiveInspectEffect");
    // Ensure the old velocity-zeroing lerp fallback branch is permanently gone.
    expect(liveScene).not.toContain(
      "reducedMotion || isActivelyDragged || inHand || isInspecting || actor.inspectReturning",
    );

    const matchTable = stripComments(
      readFileSync(
        join(REPO_ROOT, "apps/play/src/routes/match/MatchTable.tsx"),
        "utf8",
      ),
    );
    expect(matchTable).toContain("interaction.beginPointerDown");
    expect(matchTable).toContain("interaction.handlePointerMove");
    expect(matchTable).toContain("effectiveOpeningHand");
    expect(matchTable).toContain("effectiveDecisionTray");

    for (const rel of [
      "apps/play/src/routes/match/PhysicalPileChrome.tsx",
      "apps/play/src/routes/match/OpeningHand.tsx",
      "apps/play/src/routes/match/PhysicalDecisionHost.tsx",
      "apps/play/src/routes/match/PhysicalInspectChrome.tsx",
      "apps/play/src/routes/cards/CardPreviewStage.tsx",
      "apps/site/src/hand.ts",
    ]) {
      const code = stripComments(readFileSync(join(REPO_ROOT, rel), "utf8"));
      expect(code, `${rel} must use CardInteractionController`).toContain(
        "CardInteractionController",
      );
      expect(code, `${rel} must route pointerdown via interaction controller`).toContain(
        "beginPointerDown",
      );
      expect(code, `${rel} must route pointermove via interaction controller`).toContain(
        "handlePointerMove",
      );
    }
  });

  test("cursor CSS and cursor resolution use a single canonical source of truth and zero legacy visualIdentity fallbacks remain", () => {
    for (const rel of [
      "apps/play/src/routes/match/match-table.css.ts",
      "apps/play/src/routes/match/card-overlays.css.ts",
      "apps/play/src/routes/match/decision-fields.css.ts",
      "apps/play/src/routes/match/match-hud.css.ts",
      "apps/play/src/routes/match/opening.css.ts",
    ]) {
      const code = stripComments(readFileSync(join(REPO_ROOT, rel), "utf8"));
      expect(code, `${rel} must spread CARD_CURSOR_SELECTORS`).toMatch(
        /\.\.\.\s*CARD_CURSOR_SELECTORS\b/,
      );
      expect(
        code,
        `${rel} must not inline duplicate [data-card-cursor="..."] CSS selectors`,
      ).not.toMatch(/\[data-card-cursor\s*=/);
    }

    for (const rel of [
      "apps/play/src/routes/match/DecisionCard.tsx",
      "apps/play/src/routes/match/OpeningHand.tsx",
      "apps/play/src/routes/match/PhysicalInspectChrome.tsx",
    ]) {
      const code = stripComments(readFileSync(join(REPO_ROOT, rel), "utf8"));
      expect(code, `${rel} must invoke resolveCardCursor(...)`).toMatch(
        /\bresolveCardCursor\s*\(/,
      );
      expect(code, `${rel} must not hardcode data-card-cursor="grab"`).not.toContain(
        'data-card-cursor="grab"',
      );
    }

    for (const rel of [
      "apps/play/src/routes/cards/CardFace.tsx",
      "apps/play/src/routes/cards/CardPreviewStage.tsx",
      "apps/play/src/routes/cards/CardZoomOverlay.tsx",
      "apps/play/src/routes/league/EventsPage.tsx",
    ]) {
      const code = stripComments(readFileSync(join(REPO_ROOT, rel), "utf8"));
      expect(code, `${rel} must invoke resolveMenuCardCursor(...)`).toMatch(
        /\bresolveMenuCardCursor\s*\(/,
      );
    }

    const matchTable = stripComments(
      readFileSync(
        join(REPO_ROOT, "apps/play/src/routes/match/MatchTable.tsx"),
        "utf8",
      ),
    );
    expect(
      matchTable,
      "MatchTable.tsx must not retain legacy visualIdentity fallback",
    ).not.toContain("visualIdentity");

    const liveScene = stripComments(
      readFileSync(
        join(REPO_ROOT, "packages/game-scene/src/live-match-scene.ts"),
        "utf8",
      ),
    );
    expect(
      liveScene,
      "live-match-scene.ts must not retain legacy card.visualIdentity fallback",
    ).not.toContain("card.visualIdentity");
    expect(
      liveScene,
      "live-match-scene.ts must not retain legacy actorsByIdentity fallback",
    ).not.toContain("actorsByIdentity");
  });
});
