import { describe, expect, it } from "bun:test";
import { createEmptyDraftFace } from "../../custom-cards/studio-draft";
import {
  applyLayoutDefaultsToFace0,
  createDefaultSecondFace,
  getLayoutFaceGuide,
  getPreviewRotation,
  isDefaultSecondFace,
} from "./layout-guides";

describe("custom card layout guides and smart defaults", () => {
  it("increments Saga chapters, Class levels, Leveler bands, and Station tiers cleanly", () => {
    const saga = getLayoutFaceGuide("saga", 0);
    const addChapter = saga.quickInserts[0]!;
    expect(addChapter.apply("")).toBe("I — ");
    expect(addChapter.apply("I — Draw a card.")).toBe("I — Draw a card.\nII — ");
    expect(addChapter.apply("I, II — Create a token.")).toBe(
      "I, II — Create a token.\nIII — ",
    );

    const cls = getLayoutFaceGuide("class", 0);
    const addLevel = cls.quickInserts[0]!;
    expect(addLevel.apply("Creatures have haste.")).toBe(
      "Creatures have haste.\n{1}{G}: Level 2\n",
    );
    expect(addLevel.apply("Base\n{1}{G}: Level 2\nBonus")).toBe(
      "Base\n{1}{G}: Level 2\nBonus\n{3}{G}: Level 3\n",
    );

    const leveler = getLayoutFaceGuide("leveler", 0);
    const addBand = leveler.quickInserts.find((q) => q.id === "leveler-band")!;
    const band1 = addBand.apply("Level up {1}");
    expect(band1).toContain("LEVEL 3-7\n4/4");
    const band2 = addBand.apply(band1);
    expect(band2).toContain("LEVEL 8+\n6/6");

    const station = getLayoutFaceGuide("station", 0);
    const addTier = station.quickInserts[0]!;
    const t1 = addTier.apply("Station");
    expect(t1).toBe("Station\n3+ | ");
    expect(addTier.apply(`${t1}Flying`)).toBe("Station\n3+ | Flying\n8+ | ");
  });

  it("applies layout defaults non-destructively while preserving custom user edits", () => {
    const untouched = createEmptyDraftFace("Untitled Card");

    const sagaFace = applyLayoutDefaultsToFace0(untouched, "saga");
    expect(sagaFace.typeLine).toBe("Enchantment — Saga");
    expect(sagaFace.oracleText).toContain("I — ");
    expect(sagaFace.power).toBeNull();

    const pwFace = applyLayoutDefaultsToFace0(sagaFace, "planeswalker");
    expect(pwFace.typeLine).toBe("Legendary Planeswalker");
    expect(pwFace.loyalty).toBe("4");
    expect(pwFace.oracleText).toContain("+1:");

    const protoFace = applyLayoutDefaultsToFace0(pwFace, "prototype");
    expect(protoFace.typeLine).toBe("Artifact Creature — Construct");
    expect(protoFace.prototypeManaCost).toBe("{1}{B}{B}");
    expect(protoFace.prototypePower).toBe("3");
    expect(protoFace.prototypeToughness).toBe("3");

    const customEdited = {
      ...untouched,
      typeLine: "Legendary Creature — Fox Samurai",
      manaCost: "{2}{W}{R}",
      oracleText: "First strike, bushido 2",
      power: "4",
      toughness: "3",
    };
    const switchedCustom = applyLayoutDefaultsToFace0(customEdited, "saga");
    expect(switchedCustom.typeLine).toBe("Legendary Creature — Fox Samurai");
    expect(switchedCustom.manaCost).toBe("{2}{W}{R}");
    expect(switchedCustom.oracleText).toBe("First strike, bushido 2");
    expect(switchedCustom.power).toBe("4");
    expect(switchedCustom.toughness).toBe("3");
  });

  it("builds tailored second faces for every two-face layout and guards user-edited second faces", () => {
    expect(createDefaultSecondFace("adventure").typeLine).toBe("Instant — Adventure");
    expect(createDefaultSecondFace("omen").typeLine).toBe("Sorcery — Omen");
    expect(createDefaultSecondFace("room").typeLine).toBe("Enchantment — Room");
    expect(createDefaultSecondFace("aftermath").oracleText).toContain("Aftermath");
    expect(createDefaultSecondFace("flip").power).toBe("3");
    expect(createDefaultSecondFace("modal_dfc").typeLine).toBe("Land");

    expect(isDefaultSecondFace(createDefaultSecondFace("adventure"))).toBe(true);
    expect(
      isDefaultSecondFace({
        ...createDefaultSecondFace("adventure"),
        name: "Swift End",
      }),
    ).toBe(false);
  });

  it("keeps normal layout clean with zero extra quick-insert buttons", () => {
    expect(getLayoutFaceGuide("normal", 0).quickInserts).toHaveLength(0);
    expect(getLayoutFaceGuide("adventure", 0).quickInserts).toHaveLength(0);
    expect(getLayoutFaceGuide("adventure", 1).quickInserts).toHaveLength(0);
  });

  it("auto-rotates landscape, aftermath, and flipped layouts upright for previewing", () => {
    expect(getPreviewRotation("plane", 0, "Plane — Dominaria")).toBe(90);
    expect(getPreviewRotation("phenomenon", 0, "Phenomenon")).toBe(90);
    expect(getPreviewRotation("room", 0, "Enchantment — Room")).toBe(90);
    expect(getPreviewRotation("split", 0, "Instant")).toBe(90);
    expect(getPreviewRotation("normal", 0, "Battle — Siege")).toBe(90);
    expect(getPreviewRotation("aftermath", 0, "Instant")).toBe(0);
    expect(getPreviewRotation("aftermath", 1, "Sorcery")).toBe(270);
    expect(getPreviewRotation("flip", 0, "Creature — Human Monk")).toBe(0);
    expect(getPreviewRotation("flip", 1, "Legendary Creature")).toBe(180);
    expect(getPreviewRotation("saga", 0, "Enchantment — Saga")).toBe(0);
  });
});
