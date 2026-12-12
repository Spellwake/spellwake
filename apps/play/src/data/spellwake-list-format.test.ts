import { describe, expect, test } from "bun:test";
import type { CosmeticItem, DefaultSelection } from "../cosmetics/cosmetic-sources";
import { exportDeckText, type DeckLine } from "./deck-draft";
import { readDeckIntake } from "./deck-text";
import {
  CUBE_CONSIDERING_TAG,
  formatCubeExportText,
  isCubeCobraCsvText,
  mergeImportedCubeRules,
  parseCubeMetadataHeader,
  parseCubePlainText,
  parseDeckMetadataHeader,
  resolveImportedAppearance,
} from "./spellwake-list-format";

const ownedCosmetics: CosmeticItem[] = [
  { id: "back-magic", kind: "back", name: "Classic Magic Back", look: null },
  { id: "back-midnight", kind: "back", name: "Spellwake Midnight Back", look: null },
  { id: "sleeve-obsidian", kind: "sleeve", name: "Obsidian Matte", look: null },
  { id: "dice-gold", kind: "dice", name: "Gold D20", look: null },
  { id: "dice-obsidian", kind: "dice", name: "Obsidian D20", look: null },
  { id: "playmat-velvet", kind: "playmat", name: "Velvet Mat", look: null },
];

const accountDefaults: DefaultSelection = {
  back: "back-midnight",
  sleeve: "sleeve-obsidian",
  dice: "dice-obsidian",
  playmat: "playmat-velvet",
  card_effect: null,
  sleeve_effect: null,
  playmat_effect: null,
  pet: null,
};

describe("spellwake list export/import format", () => {
  test("deck export with metadata round-trips through parseDeckMetadataHeader and readDeckIntake", () => {
    const lines: DeckLine[] = [
      { id: "1", name: "Atraxa, Praetors' Voice", quantity: "1", section: "commander" },
      { id: "2", name: "Sol Ring", quantity: "1", section: "main" },
      { id: "3", name: "Swords to Plowshares", quantity: "1", section: "considering" },
    ];
    const exported = exportDeckText(
      lines,
      (line) =>
        line.name === "Sol Ring" ? { set: "CMM", number: "410" } : null,
      {
        name: "Atraxa Superfriends",
        format: "Commander",
        formatId: "fmt-commander",
        faceCard: {
          name: "Atraxa, Praetors' Voice",
          setCode: "2XM",
          collectorNumber: "190",
        },
        appearance: {
          backId: "back-magic",
          sleeveId: "sleeve-obsidian",
          diceId: "dice-gold",
          playmatId: null,
        },
      },
    );

    expect(exported.startsWith("// spellwake:deck:v1 ")).toBe(true);

    const meta = parseDeckMetadataHeader(exported);
    expect(meta).toEqual({
      name: "Atraxa Superfriends",
      format: "Commander",
      formatId: "fmt-commander",
      faceCard: {
        name: "Atraxa, Praetors' Voice",
        setCode: "2XM",
        collectorNumber: "190",
      },
      appearance: {
        backId: "back-magic",
        sleeveId: "sleeve-obsidian",
        diceId: "dice-gold",
        playmatId: null,
      },
    });

    const intake = readDeckIntake(exported);
    expect(intake.errors).toHaveLength(0);
    expect(intake.lines).toHaveLength(3);
    expect(intake.lines[0]?.section).toBe("commander");
    expect(intake.lines[1]?.printingHint).toEqual({
      setCode: "CMM",
      collectorNumber: "410",
    });
    expect(intake.lines[2]?.section).toBe("considering");
  });

  test("cube export round-trips metadata, printings, tags, and Main/Considering", () => {
    const exported = formatCubeExportText({
      name: "Vintage Powered Cube",
      description: "Classic 360 powered list",
      faceCard: { name: "Black Lotus", setCode: "VMA", collectorNumber: "4" },
      rules: {
        isCommanderCube: false,
        draftMethod: "booster_draft",
        packCount: 3,
        packSize: 15,
        picksPerPass: 1,
        burnsPerPass: 1,
        collationMode: "random",
        collationSlots: null,
        minDeckSize: 40,
        startingLife: 20,
        unlimitedBasicLands: true,
      },
      appearance: accountDefaults,
      entries: [
        {
          name: "Black Lotus",
          quantity: 1,
          tags: ["power", "mana"],
          setCode: "vma",
          collectorNumber: "4",
        },
        {
          name: "Time Vault",
          quantity: 1,
          tags: [CUBE_CONSIDERING_TAG, "combo"],
          setCode: "vma",
          collectorNumber: "287",
        },
      ],
    });

    expect(exported.startsWith("// spellwake:cube:v1 ")).toBe(true);

    const meta = parseCubeMetadataHeader(exported);
    expect(meta?.name).toBe("Vintage Powered Cube");
    expect(meta?.faceCard).toEqual({
      name: "Black Lotus",
      setCode: "VMA",
      collectorNumber: "4",
    });
    expect(meta?.rules?.burnsPerPass).toBe(1);
    expect(meta?.appearance?.backId).toBe("back-midnight");

    const parsed = parseCubePlainText(exported);
    expect(parsed).toHaveLength(2);
    expect(parsed[0]).toMatchObject({
      name: "Black Lotus",
      quantity: 1,
      section: "main",
      tags: ["power", "mana"],
      printingHint: { setCode: "vma", collectorNumber: "4" },
    });
    expect(parsed[1]).toMatchObject({
      name: "Time Vault",
      quantity: 1,
      section: "considering",
      tags: ["combo"],
      printingHint: { setCode: "vma", collectorNumber: "287" },
    });
  });

  test("parseCubePlainText handles Moxfield, Archidekt, MTGO, and per-line [Maybeboard]", () => {
    const text = [
      "// External export",
      "1x Sol Ring (CMM) 410 *F* [Ramp]",
      "1 [VMA] Ancestral Recall #power",
      "1 Brainstorm (2XM) 44 ^Blue^ [Maybeboard]",
      "1 Lightning Bolt (LEA) 161",
    ].join("\n");

    const parsed = parseCubePlainText(text);
    expect(parsed).toHaveLength(4);
    expect(parsed[0]).toMatchObject({
      name: "Sol Ring",
      section: "main",
      tags: ["Ramp"],
      printingHint: { setCode: "cmm", collectorNumber: "410" },
    });
    expect(parsed[1]).toMatchObject({
      name: "Ancestral Recall",
      section: "main",
      tags: ["power"],
    });
    expect(parsed[2]).toMatchObject({
      name: "Brainstorm",
      section: "considering",
      printingHint: { setCode: "2xm", collectorNumber: "44" },
    });
    // Per-line [Maybeboard] must NOT leak onto the next line.
    expect(parsed[3]).toMatchObject({
      name: "Lightning Bolt",
      section: "main",
      printingHint: { setCode: "lea", collectorNumber: "161" },
    });
  });

  test("resolveImportedAppearance keeps owned items, respects explicit null, and falls back for unowned items", () => {
    const resolved = resolveImportedAppearance(
      {
        backId: "unowned-patreon-back",
        sleeveId: "unowned-store-sleeve",
        diceId: "dice-gold",
        playmatId: null,
      },
      ownedCosmetics,
      accountDefaults,
    );

    expect(resolved).toEqual({
      backId: "back-midnight", // unowned -> falls back to player's account default
      sleeveId: "sleeve-obsidian", // unowned -> falls back to player's account default
      diceId: "dice-gold", // owned -> preserved!
      playmatId: null, // explicit null -> preserved as None
      petId: null,
    });
  });

  test("pet imports preserve an owned override, explicit None and the account fallback", () => {
    const wick: CosmeticItem = { id: "wick", kind: "pet", name: "Wick", look: null };
    const owned = [...ownedCosmetics, wick];
    const defaults = { ...accountDefaults, pet: wick.id };
    expect(resolveImportedAppearance({ petId: wick.id }, owned, accountDefaults)?.petId).toBe(wick.id);
    expect(resolveImportedAppearance({ petId: null }, owned, defaults)?.petId).toBeNull();
    expect(resolveImportedAppearance({}, owned, defaults)?.petId).toBe(wick.id);
    expect(resolveImportedAppearance({ petId: wick.id }, ownedCosmetics, defaults)?.petId).toBeNull();
  });

  test("malformed or absent headers safely return null", () => {
    expect(parseDeckMetadataHeader("4 Lightning Bolt")).toBeNull();
    expect(parseDeckMetadataHeader("// spellwake:deck:v1 {not-json")).toBeNull();
    expect(parseCubeMetadataHeader("// spellwake:cube:v1 []")).toBeNull();
  });

  test("isCubeCobraCsvText detects CSV headers without false positives on plain text", () => {
    expect(isCubeCobraCsvText("name,CMC,Type,Color\nBlack Lotus,0,Artifact,")).toBe(
      true,
    );
    expect(isCubeCobraCsvText("// spellwake:cube:v1 {}\nMain\n1 Black Lotus")).toBe(
      false,
    );
  });

  test("mergeImportedCubeRules clamps picks and burns within packSize", () => {
    const merged = mergeImportedCubeRules({ packSize: 5, picksPerPass: 4, burnsPerPass: 4 });
    expect(merged.packSize).toBe(5);
    expect(merged.picksPerPass).toBe(4);
    expect(merged.burnsPerPass).toBe(1);
  });
});
