import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import ts from "typescript";
import { computePhysicalCardTilt } from "@spellwake/game-scene/physical-card";
import type { ListingItem } from "../../market/listing-sources";
import {
  cardHasHoverFoilStage,
  clearElementTilt,
  shouldApplyTileCssTilt,
  unifiedTileTilt,
} from "../cards/card-tilt";
import {
  hasTradeOfferSlot,
  isSidewaysTradeCard,
  isTradeSlotLifted,
  makeTradeOfferSlotKey,
  shouldApplyTradeOfferTilt,
} from "../trade/trade-inspect-helpers";

const REPO_ROOT = resolve(import.meta.dir, "../../../../..");

function listFilesRecursive(dir: string): string[] {
  const entries = readdirSync(dir, { withFileTypes: true });
  const results: string[] = [];
  for (const entry of entries) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      results.push(...listFilesRecursive(full));
    } else if (
      entry.isFile() &&
      /\.(ts|tsx)$/.test(entry.name) &&
      !entry.name.endsWith(".test.ts")
    ) {
      results.push(full);
    }
  }
  return results;
}

describe("Unified browse-tile tilt and zero double-rotation on foils", () => {
  test("never attaches CSS tilt handlers to foil cards across Market, Predictions, Trade, and Custom Cards", () => {
    const ref = { current: null as HTMLElement | null };

    for (const foilCard of [
      { finish: "foil" },
      { finish: "Traditional Foil" },
      { finish: "Galaxy Foil" },
      { finish: "Extended Art · Surge Foil" },
      { finish: "Original Frame Foil" },
      { finish: "nonfoil", promoTypes: ["manafoil"] },
      { finish: "nonfoil", promoTypes: ["stepandcompleat"] },
      { finish: "nonfoil", serialNumber: "007 / 500" },
    ]) {
      expect(cardHasHoverFoilStage(foilCard)).toBe(true);
      expect(shouldApplyTileCssTilt({ isFoilCard: true })).toBe(false);
      expect(Object.keys(unifiedTileTilt(ref, { isFoilCard: true }))).toEqual([]);
    }
  });

  test("attaches unified cardTilt handlers to nonfoil cards and sealed stills", () => {
    const ref = { current: null as HTMLElement | null };

    expect(cardHasHoverFoilStage({ finish: "nonfoil" })).toBe(false);
    expect(cardHasHoverFoilStage({ finish: "Extended Art · Nonfoil" })).toBe(
      false,
    );
    expect(shouldApplyTileCssTilt({ isFoilCard: false })).toBe(true);

    const handlers = unifiedTileTilt(ref, { scale: 1.035, isFoilCard: false });
    expect(typeof handlers.onPointerMove).toBe("function");
    expect(typeof handlers.onPointerLeave).toBe("function");
    expect(typeof handlers.onPointerCancel).toBe("function");
  });

  test("clearElementTilt resets lingering inline transform and transition", () => {
    const fakeEl = {
      style: {
        transform: "perspective(1100px) rotateX(5deg)",
        transition: "transform 90ms ease-out",
      },
    } as unknown as HTMLElement;
    clearElementTilt(fakeEl);
    expect(fakeEl.style.transform).toBe("");
    expect(fakeEl.style.transition).toBe("");
  });
});

describe("Trading originating-card slot hiding and zero double-tilt", () => {
  test("hides only the exact inspected trade slot (side + lineId) and restores cleanly on dismiss", () => {
    const liftedReceive = makeTradeOfferSlotKey("receive", "card-shared-1");

    // Originating slot in You Receive is hidden while zoomed.
    expect(isTradeSlotLifted(liftedReceive, "receive", "card-shared-1")).toBe(
      true,
    );
    // Identical card ID in You Give stays visible.
    expect(isTradeSlotLifted(liftedReceive, "give", "card-shared-1")).toBe(
      false,
    );
    // Other cards in You Receive stay visible.
    expect(isTradeSlotLifted(liftedReceive, "receive", "card-other-2")).toBe(
      false,
    );

    // Dismissing inspection clears liftedSlotKey so the originating slot restores cleanly.
    expect(isTradeSlotLifted(null, "receive", "card-shared-1")).toBe(false);
  });

  test("detects when an inspected trade slot is removed from its originating side", () => {
    const received = [{ id: "card-a" }];
    const given = [{ id: "card-b" }];

    expect(hasTradeOfferSlot("receive:card-a", received, given)).toBe(true);
    expect(hasTradeOfferSlot("give:card-b", received, given)).toBe(true);
    expect(hasTradeOfferSlot("receive:card-b", received, given)).toBe(false);
    expect(hasTradeOfferSlot("give:card-a", received, given)).toBe(false);
  });

  test("disables CSS tilt on foil trade cards and on any lifted trade card", () => {
    const foilTradeCard: ListingItem = {
      kind: "card",
      cardId: "c1",
      name: "Lightning Bolt",
      setCode: "STA",
      setName: "Strixhaven Mystical Archive",
      number: "42",
      finish: "Etched Foil",
      layout: "normal",
      rarity: "rare",
      faceUrl: "https://example.test/bolt.jpg",
      artUrl: null,
      type: "Instant",
      rules: null,
      manaValue: 1,
      colors: ["R"],
      identity: ["R"],
      legality: null,
    };
    const nonfoilTradeCard: ListingItem = {
      ...foilTradeCard,
      cardId: "c2",
      finish: "nonfoil",
    };

    expect(
      shouldApplyTradeOfferTilt({ item: foilTradeCard, isLifted: false }),
    ).toBe(false);
    expect(
      shouldApplyTradeOfferTilt({ item: nonfoilTradeCard, isLifted: false }),
    ).toBe(true);
    expect(
      shouldApplyTradeOfferTilt({ item: nonfoilTradeCard, isLifted: true }),
    ).toBe(false);
  });

  test("identifies sideways trade cards (battle/split) for rotated inspection origin", () => {
    const battle: Extract<ListingItem, { kind: "card" }> = {
      kind: "card",
      cardId: "c3",
      name: "Invasion of Zendikar // Awakened Skyclave",
      setCode: "MOM",
      setName: "March of the Machine",
      number: "194",
      finish: "nonfoil",
      layout: "battle",
      rarity: "uncommon",
      faceUrl: "https://example.test/battle.jpg",
      artUrl: null,
      type: "Battle — Siege // Creature — Elemental",
      rules: null,
      manaValue: 4,
      colors: ["G"],
      identity: ["G"],
      legality: null,
    };
    const instant: Extract<ListingItem, { kind: "card" }> = {
      ...battle,
      cardId: "c4",
      name: "Counterspell",
      layout: "normal",
      type: "Instant",
    };

    expect(isSidewaysTradeCard(battle)).toBe(true);
    expect(isSidewaysTradeCard(instant)).toBe(false);
  });
});

describe("Zero-legacy tilt & landing-page primitive consolidation guards", () => {
  test("owned commerce, pack, trade, custom-card, and cosmetic routes contain zero legacy tiltHoverHandlers or --sw-tilt vars", () => {
    const ownedDirs = [
      join(REPO_ROOT, "apps/play/src/routes/packs"),
      join(REPO_ROOT, "apps/play/src/routes/market"),
      join(REPO_ROOT, "apps/play/src/routes/trade"),
      join(REPO_ROOT, "apps/play/src/routes/custom-cards"),
      join(REPO_ROOT, "apps/play/src/routes/cosmetics"),
    ];

    for (const dir of ownedDirs) {
      for (const file of listFilesRecursive(dir)) {
        const content = readFileSync(file, "utf8");
        expect(content).not.toContain("tiltHoverHandlers");
        expect(content).not.toContain("--sw-tilt-");
      }
    }
  });

  test("landing page hand-materials preserves exact full-viewport tanh inspection tilt via shared physical-card primitives", async () => {
    const handMaterials = readFileSync(
      join(REPO_ROOT, "apps/site/src/hand-materials.ts"),
      "utf8",
    );
    const handController = readFileSync(
      join(REPO_ROOT, "apps/site/src/hand.ts"),
      "utf8",
    );

    expect(handMaterials).toContain("@spellwake/game-scene/physical-card");
    expect(handMaterials).toContain("computePhysicalCardTilt");
    expect(handMaterials).toContain("createCardDragGripState");
    expect(handMaterials).toContain("updateCardDragGrip");
    expect(handMaterials).not.toContain("function sway(");

    // Opening bundle entry stays free of Three.js: parse static/dynamic imports
    // with the TypeScript AST AND inspect Bun's bundler metafile so no Three.js
    // or non-allowlisted game-scene module can contribute bytes to `hand.ts`.
    const collectAstModuleImports = (filePath: string, sourceText: string) => {
      const sf = ts.createSourceFile(filePath, sourceText, ts.ScriptTarget.Latest, true);
      const allSpecifiers: string[] = [];
      const runtimeSpecifiers: string[] = [];
      const visit = (node: ts.Node) => {
        if (ts.isImportDeclaration(node) && ts.isStringLiteral(node.moduleSpecifier)) {
          const spec = node.moduleSpecifier.text;
          allSpecifiers.push(spec);
          const clause = node.importClause;
          const isTypeOnly =
            clause !== undefined &&
            (clause.isTypeOnly ||
              (!clause.name &&
                clause.namedBindings !== undefined &&
                ts.isNamedImports(clause.namedBindings) &&
                clause.namedBindings.elements.length > 0 &&
                clause.namedBindings.elements.every((el) => el.isTypeOnly)));
          if (!isTypeOnly) runtimeSpecifiers.push(spec);
        } else if (
          ts.isExportDeclaration(node) &&
          node.moduleSpecifier &&
          ts.isStringLiteral(node.moduleSpecifier)
        ) {
          const spec = node.moduleSpecifier.text;
          allSpecifiers.push(spec);
          const isTypeOnly =
            node.isTypeOnly ||
            (node.exportClause !== undefined &&
              ts.isNamedExports(node.exportClause) &&
              node.exportClause.elements.length > 0 &&
              node.exportClause.elements.every((el) => el.isTypeOnly));
          if (!isTypeOnly) runtimeSpecifiers.push(spec);
        } else if (
          ts.isCallExpression(node) &&
          node.expression.kind === ts.SyntaxKind.ImportKeyword
        ) {
          const arg = node.arguments[0];
          const spec =
            arg && (ts.isStringLiteral(arg) || ts.isNoSubstitutionTemplateLiteral(arg))
              ? arg.text
              : `<dynamic:${arg ? arg.getText(sf) : ""}>`;
          allSpecifiers.push(spec);
          runtimeSpecifiers.push(spec);
        }
        ts.forEachChild(node, visit);
      };
      visit(sf);
      return { allSpecifiers, runtimeSpecifiers };
    };

    const handImports = collectAstModuleImports(
      join(REPO_ROOT, "apps/site/src/hand.ts"),
      handController,
    );
    const gameSceneImports = handImports.allSpecifiers.filter((spec) =>
      spec.startsWith("@spellwake/game-scene"),
    );
    expect(gameSceneImports).toEqual(["@spellwake/game-scene/physical-card/card-input"]);
    expect(
      handImports.allSpecifiers.some((spec) => spec === "three" || spec.startsWith("three/")),
    ).toBe(false);

    const cardInputPath = join(
      REPO_ROOT,
      "packages/game-scene/src/physical-card/card-input.ts",
    );
    const cardInputImports = collectAstModuleImports(
      cardInputPath,
      readFileSync(cardInputPath, "utf8"),
    );
    expect(cardInputImports.runtimeSpecifiers).toEqual([]);

    const bundledEntry = await Bun.build({
      entrypoints: [join(REPO_ROOT, "apps/site/src/hand.ts")],
      target: "browser",
      minify: false,
      metafile: true,
    });
    expect(bundledEntry.success).toBe(true);
    expect(bundledEntry.metafile).toBeDefined();
    const metaInputs = Object.keys(bundledEntry.metafile!.inputs).map((p) =>
      p.replace(/\\/g, "/"),
    );
    expect(metaInputs.length).toBeGreaterThan(0);
    expect(
      metaInputs.some(
        (p) =>
          /(?:^|\/)node_modules\/three\//.test(p) ||
          /(?:^|\/)three(?:\.module)?\.js$/.test(p),
      ),
    ).toBe(false);
    const bundledGameSceneInputs = metaInputs.filter((p) =>
      p.includes("packages/game-scene/"),
    );
    expect(bundledGameSceneInputs.length).toBe(1);
    expect(
      bundledGameSceneInputs.every((p) =>
        p.endsWith("packages/game-scene/src/physical-card/card-input.ts"),
      ),
    ).toBe(true);

    // Verify exact mathematical equivalence across both in-card and far-viewport pointer coordinates.
    const rad = Math.PI / 180;
    const TANH_1 = Math.tanh(1);
    const time = 2.75;
    const samples: ReadonlyArray<readonly [number, number]> = [
      [0, 0],
      [0.5, -0.4],
      [1.0, 1.0],
      [2.8, -3.4],
      [-5.0, 4.2],
    ];
    for (const [dx, dy] of samples) {
      const tilt = computePhysicalCardTilt(
        Math.atanh(Math.tanh(dx) * TANH_1),
        Math.atanh(Math.tanh(dy) * TANH_1),
        {
          mode: "inspect",
          timeSec: time,
          reducedMotion: false,
          maxPitchDeg: 13 / TANH_1,
          maxYawDeg: 12 / TANH_1,
        },
      );
      const expectedPitch = rad * (13 * Math.tanh(dy) + 3 * Math.sin(time * 1.21));
      const expectedYaw = rad * (12 * Math.tanh(dx) + 4 * Math.sin(time * 0.92));
      expect(Math.abs(-tilt.pitchRad - expectedPitch)).toBeLessThan(1e-12);
      expect(Math.abs(tilt.yawRad - expectedYaw)).toBeLessThan(1e-12);
    }
  });
});
