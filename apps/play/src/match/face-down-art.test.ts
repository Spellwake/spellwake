import { describe, expect, it } from "bun:test";
import { faceDownLabel, faceDownScryfallUrl } from "./face-down-art";

describe("face-down-art", () => {
  it("resolves canonical Scryfall reminder token printings for manifest, morph, and disguise", () => {
    expect(faceDownScryfallUrl("manifest")).toContain("01104ab1-84e1-4c78-853d-637c6554bdf9");
    expect(faceDownScryfallUrl("morph")).toContain("5430da88-b72e-4d64-bd3c-b21062cac1c2");
    expect(faceDownScryfallUrl("disguise")).toContain("241b3b6d-a25f-4a43-b5d6-1d1079e7e498");
    expect(faceDownScryfallUrl(null)).toBeUndefined();
    expect(faceDownScryfallUrl(undefined)).toBeUndefined();
  });

  it("maps face-down mechanics to human-readable zoom titles", () => {
    expect(faceDownLabel("manifest")).toBe("Manifest");
    expect(faceDownLabel("cloak")).toBe("Cloak");
    expect(faceDownLabel("forest")).toBe("Forest");
    expect(faceDownLabel("morph")).toBe("Morph");
    expect(faceDownLabel("disguise")).toBe("Disguise");
    expect(faceDownLabel(undefined)).toBe("Face-down card");
  });
});
