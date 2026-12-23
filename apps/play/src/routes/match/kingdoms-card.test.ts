import { expect, test } from "bun:test";
import { renderCardFrameSvg, resolveCardFrameSpec } from "@spellwake/card-renderer";
import { buildFrameInput } from "./CompositedTriggerCard";
import { kingdomFace, kingdomFrameInput } from "./kingdoms-card";

test("Kingdoms credits the exact print on private and revealed faces without collector defaults", () => {
  for (const [role, printing, artist] of [
    ["king", "0e259db1-14db-4314-998c-6a076a28d8cb", "Kieran Yanner"],
    ["knight", "642c6354-4dab-45c9-a1a6-57bd16f16e30", "Mark Zug"],
    ["bandit", "0ecbe097-ba51-42e5-957c-382eb66c08f0", "Paul Scott Canavan"],
    ["assassin", "d12e8109-8215-46b5-a0af-fe7e4b6b10b0", "Mark Zug"],
    ["usurper", "e568fd9d-5800-4eeb-87c6-7c33dc14f81d", "Matt Stewart"],
  ] as const) {
    for (const revealed of [false, true]) {
      const input = kingdomFrameInput(role, revealed);
      const word = role === "usurper" ? "Swap" : "Win";
      const plain = kingdomFace(role, revealed).oracleText;
      expect(plain).toStartWith(`${word} — `);
      expect(plain).not.toContain("*");
      expect(input.face.oracleText).toBe(plain.replace(word, `*${word}*`));
      if (role === "usurper") {
        expect(plain).toContain(revealed ? "former King" : "switch roles");
        expect(plain).toContain("only once");
      }
      expect(input.face.artUrl).toContain(printing);
      expect(input.face.artist).toBe(artist);
      for (const svg of [
        renderCardFrameSvg(input),
        renderCardFrameSvg({
          ...input,
          compositedFrameUrl: "data:image/png;base64,AA==",
          compositedFrameGeometry: resolveCardFrameSpec(input).geometry,
        }),
      ]) {
        expect(svg).toContain(">" + artist + "<");
        expect(svg).toContain(`<tspan font-style="italic">${word}</tspan><tspan> — `);
        expect(svg).not.toContain("SWK • EN");
        expect(svg).not.toContain(">001   C<");
      }
    }
  }
});

test("a composited ability with no illustrator keeps its footer empty", () => {
  const input = buildFrameInput({ name: "Ability", typeLine: "Ability", oracleText: "" }, "trigger");
  expect(renderCardFrameSvg(input)).not.toContain("SWK • EN");
});
