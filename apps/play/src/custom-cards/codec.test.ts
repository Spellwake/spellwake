import { describe, expect, test } from "bun:test";
import type { CustomCardFileV1 } from "@spellwake/application-contracts";
import {
  crc32,
  embedMetadataInPng,
  extractMetadataFromPng,
  SPELLWAKE_PNG_ITXT_KEYWORD,
} from "./codec";

/** Construct a minimal valid 1x1 PNG buffer with proper IHDR + IDAT + IEND chunks. */
function makeMinimalPng(): Uint8Array {
  const sig = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]);
  const makeChunk = (type: string, data: Uint8Array) => {
    const out = new Uint8Array(12 + data.length);
    const dv = new DataView(out.buffer);
    dv.setUint32(0, data.length, false);
    for (let i = 0; i < 4; i += 1) out[4 + i] = type.charCodeAt(i);
    out.set(data, 8);
    dv.setUint32(8 + data.length, crc32(out.subarray(4, 8 + data.length)), false);
    return out;
  };
  const ihdr = new Uint8Array(13);
  const ihdrView = new DataView(ihdr.buffer);
  ihdrView.setUint32(0, 1, false);
  ihdrView.setUint32(4, 1, false);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  const ihdrChunk = makeChunk("IHDR", ihdr);
  const iendChunk = makeChunk("IEND", new Uint8Array(0));

  const out = new Uint8Array(sig.length + ihdrChunk.length + iendChunk.length);
  out.set(sig, 0);
  out.set(ihdrChunk, sig.length);
  out.set(iendChunk, sig.length + ihdrChunk.length);
  return out;
}

const SAMPLE_CARD: CustomCardFileV1 = {
  schema: "spellwake-custom-card-v1",
  layout: "normal",
  rarity: "rare",
  collectorNote: "014/250",
  faces: [
    {
      name: "Aetherblade Vanguard",
      manaCost: "{2}{U}{R}",
      typeLine: "Creature \u2014 Human Artificer",
      oracleText: "Flying, haste\nWhen Aetherblade Vanguard enters, draw a card.",
      flavorText: "Forged where lightning meets silence.",
      power: "3",
      toughness: "2",
      loyalty: null,
      defense: null,
      colorIndicator: null,
      frameAccent: "auto",
      art: {
        dataUrl: "data:image/png;base64,iVBORw0KGgo=",
        cropX: 0,
        cropY: -0.1,
        zoom: 1.15,
        artist: "Elena Vance",
      },
    },
  ],
};

describe("PNG iTXt codec", () => {
  test("round-trips lossless uncompressed PNG iTXt metadata and detects CRC tampering", () => {
    const basePng = makeMinimalPng();
    expect(extractMetadataFromPng(basePng)).toEqual({ kind: "none" });

    const embedded = embedMetadataInPng(basePng, SAMPLE_CARD);
    const extracted = extractMetadataFromPng(embedded);
    expect(extracted.kind).toBe("embedded");
    if (extracted.kind === "embedded") {
      expect(extracted.card.faces[0]?.name).toBe("Aetherblade Vanguard");
      expect(extracted.card.collectorNote).toBe("014/250");
    }

    // Re-embedding replaces any prior spellwake-card-v1 chunk instead of duplicating it.
    const updatedCard: CustomCardFileV1 = {
      ...SAMPLE_CARD,
      collectorNote: "015/250",
    };
    const reEmbedded = embedMetadataInPng(embedded, updatedCard);
    const reExtracted = extractMetadataFromPng(reEmbedded);
    expect(reExtracted.kind).toBe("embedded");
    if (reExtracted.kind === "embedded") {
      expect(reExtracted.card.collectorNote).toBe("015/250");
    }

    // Flip a byte inside the iTXt text payload to confirm CRC32 tamper detection.
    const tampered = new Uint8Array(embedded);
    const kwBytes = new TextEncoder().encode(SPELLWAKE_PNG_ITXT_KEYWORD);
    const kwIdx = tampered.findIndex((_, idx) =>
      kwBytes.every((b, j) => tampered[idx + j] === b),
    );
    expect(kwIdx).toBeGreaterThan(8);
    const targetIdx = kwIdx + kwBytes.length + 10;
    tampered[targetIdx] = (tampered[targetIdx] ?? 0) ^ 0x01;
    const tamperedResult = extractMetadataFromPng(tampered);
    expect(tamperedResult.kind).toBe("invalid");
  });

  test("preserves optional visual printing fields (frameStyle, borderColor, collector) in PNG iTXt round-trip", () => {
    const basePng = makeMinimalPng();
    const styledCard: CustomCardFileV1 = {
      ...SAMPLE_CARD,
      finish: "Original Frame Foil",
      frameStyle: "retro",
      borderColor: "gold",
      setCode: "QZH",
      collectorNumber: "042",
      setSymbolIconId: "crown",
    };
    const embedded = embedMetadataInPng(basePng, styledCard);
    const extracted = extractMetadataFromPng(embedded);
    expect(extracted.kind).toBe("embedded");
    if (extracted.kind === "embedded") {
      expect(extracted.card.finish).toBe("Original Frame Foil");
      expect(extracted.card.frameStyle).toBe("retro");
      expect(extracted.card.borderColor).toBe("gold");
      expect(extracted.card.setCode).toBe("QZH");
      expect(extracted.card.collectorNumber).toBe("042");
      expect(extracted.card.setSymbolIconId).toBe("crown");
      expect(extracted.card.faces[0]?.art?.artist).toBe("Elena Vance");
    }
  });

  test("strips legacy watermark property from older exported PNG iTXt payloads cleanly", () => {
    const basePng = makeMinimalPng();
    const embedded = embedMetadataInPng(basePng, SAMPLE_CARD);
    // Re-wrap a legacy JSON payload containing a deprecated watermark field directly into an iTXt chunk.
    const legacyPayload = JSON.stringify({ ...SAMPLE_CARD, watermark: "izzet" });
    const keywordBytes = new TextEncoder().encode("spellwake-card-v1");
    const textBytes = new TextEncoder().encode(legacyPayload);
    const data = new Uint8Array(keywordBytes.length + 5 + textBytes.length);
    data.set(keywordBytes, 0);
    data.set(textBytes, keywordBytes.length + 5);
    const typeBytes = new TextEncoder().encode("iTXt");
    const typeAndData = new Uint8Array(4 + data.length);
    typeAndData.set(typeBytes, 0);
    typeAndData.set(data, 4);
    const chunk = new Uint8Array(12 + data.length);
    const view = new DataView(chunk.buffer);
    view.setUint32(0, data.length, false);
    chunk.set(typeAndData, 4);
    view.setUint32(8 + data.length, crc32(typeAndData), false);
    const iendOffset = basePng.length - 12;
    const legacyPng = new Uint8Array(basePng.length + chunk.length);
    legacyPng.set(basePng.subarray(0, iendOffset), 0);
    legacyPng.set(chunk, iendOffset);
    legacyPng.set(basePng.subarray(iendOffset), iendOffset + chunk.length);

    expect(embedded.length).toBeGreaterThan(basePng.length);
    const extracted = extractMetadataFromPng(legacyPng);
    expect(extracted.kind).toBe("embedded");
    if (extracted.kind === "embedded") {
      expect("watermark" in extracted.card).toBe(false);
    }
  });

  test("preserves Batch C/D layouts, frameEffects, securityStamp, alias, and collector metadata in PNG iTXt round-trip", () => {
    const png = makeMinimalPng();
    const card: CustomCardFileV1 = {
      schema: "spellwake-custom-card-v1",
      layout: "prototype",
      rarity: "mythic",
      collectorNote: "BRO #231",
      frameStyle: "modern",
      borderColor: "black",
      frameEffects: ["universesbeyond", "lesson"],
      securityStamp: "triangle",
      setCode: "BRO",
      collectorNumber: "231",
      collectorTotal: "287",
      collectorLanguage: "EN",
      collectorCopyright: "SPELLWAKE STUDIO",
      setSymbolIconId: "gem",
      faces: [
        {
          name: "Phyrexian Fleshgorger",
          flavorName: "Mecha-Gorger",
          manaCost: "{7}",
          typeLine: "Artifact Creature \u2014 Phyrexian Wurm",
          oracleText: "Prototype {1}{B}{B} \u2014 3/3\nMenace, lifelink",
          power: "7",
          toughness: "5",
          loyalty: null,
          defense: null,
          prototypeManaCost: "{1}{B}{B}",
          prototypePower: "3",
          prototypeToughness: "3",
          flavorText: null,
          frameAccent: "artifact",
          art: null,
        },
      ],
    };
    const encoded = embedMetadataInPng(png, card);
    const extracted = extractMetadataFromPng(encoded);
    expect(extracted.kind).toBe("embedded");
    if (extracted.kind === "embedded") {
      expect(extracted.card.layout).toBe("prototype");
      expect(extracted.card.frameEffects).toEqual(["universesbeyond", "lesson"]);
      expect(extracted.card.securityStamp).toBe("triangle");
      expect(extracted.card.collectorTotal).toBe("287");
      expect(extracted.card.collectorLanguage).toBe("EN");
      expect(extracted.card.collectorCopyright).toBe("SPELLWAKE STUDIO");
      expect(extracted.card.faces[0]?.flavorName).toBe("Mecha-Gorger");
      expect(extracted.card.faces[0]?.prototypeManaCost).toBe("{1}{B}{B}");
      expect(extracted.card.faces[0]?.prototypePower).toBe("3");
      expect(extracted.card.faces[0]?.prototypeToughness).toBe("3");
    }
  });

  test("round-trips embedded rulesPlugin inside a valid pre-IEND PNG iTXt chunk", () => {
    const png = makeMinimalPng();
    const cardWithPlugin: CustomCardFileV1 = {
      ...SAMPLE_CARD,
      rulesPlugin: {
        creatureTypes: ["Investor"],
        customSubtypes: ["Relic"],
        customTokens: [
          {
            name: "Ammo",
            definition:
              'colorless Ammo artifact token with "{2}, {T}, Sacrifice this artifact: Draw a card."',
          },
        ],
        keywordMacros: [
          {
            keyword: "Overclock",
            parameter: "{1}{R}",
            expansion: "{param}: Target creature gets +2/+0 until end of turn.",
            inline: false,
          },
        ],
        engineHooks: [
          {
            kind: "spliceOntoActivatedAbility",
            keyword: "Spice",
            sourceSubtype: "Food",
            excludeManaAbilities: true,
            description: null,
          },
        ],
      },
    };
    const encoded = embedMetadataInPng(png, cardWithPlugin);
    // Verify the final 12 bytes are strictly the standard PNG IEND chunk (no trailing polyglot payload).
    const iendType = new TextDecoder().decode(
      encoded.slice(encoded.length - 8, encoded.length - 4),
    );
    expect(iendType).toBe("IEND");

    const extracted = extractMetadataFromPng(encoded);
    expect(extracted.kind).toBe("embedded");
    if (extracted.kind === "embedded") {
      expect(extracted.card.rulesPlugin).toEqual(cardWithPlugin.rulesPlugin);
    }
  });

  test("preserves backwards compatibility for Spellwake PNGs without rulesPlugin", () => {
    const png = makeMinimalPng();
    const encoded = embedMetadataInPng(png, SAMPLE_CARD);
    const extracted = extractMetadataFromPng(encoded);
    expect(extracted.kind).toBe("embedded");
    if (extracted.kind === "embedded") {
      expect(extracted.card.rulesPlugin).toBeUndefined();
    }
  });

  test("replaces existing iTXt chunk on re-export without duplicating chunks", () => {
    const png = makeMinimalPng();
    const first = embedMetadataInPng(png, {
      ...SAMPLE_CARD,
      rulesPlugin: {
        creatureTypes: ["OldType"],
        customSubtypes: [],
        customTokens: [],
        keywordMacros: [],
        engineHooks: [],
      },
    });
    const second = embedMetadataInPng(first, {
      ...SAMPLE_CARD,
      rulesPlugin: {
        creatureTypes: ["NewType"],
        customSubtypes: [],
        customTokens: [],
        keywordMacros: [],
        engineHooks: [],
      },
    });
    const extracted = extractMetadataFromPng(second);
    expect(extracted.kind).toBe("embedded");
    if (extracted.kind === "embedded") {
      expect(extracted.card.rulesPlugin?.creatureTypes).toEqual(["NewType"]);
    }
    // Confirm the old payload string is completely gone from the re-exported bytes.
    const rawText = new TextDecoder("latin1").decode(second);
    expect(rawText.includes("OldType")).toBe(false);
    expect(rawText.includes("NewType")).toBe(true);
  });

  test("rejects PNG with malformed or tampered rulesPlugin (unknown keys, control chars, over-cap)", () => {
    const png = makeMinimalPng();

    // Helper to build a valid-CRC PNG with arbitrary JSON inside an iTXt chunk
    const makeRawItxtPng = (
      jsonPayload: string,
      opts?: { keyword?: string; compressionFlag?: number },
    ): Uint8Array => {
      const encoder = new TextEncoder();
      const keyword = encoder.encode(opts?.keyword ?? "spellwake-card-v1");
      const text = encoder.encode(jsonPayload);
      const dataLen = keyword.length + 1 + 1 + 1 + 1 + 1 + text.length;
      const chunk = new Uint8Array(4 + 4 + dataLen + 4);
      const view = new DataView(chunk.buffer);
      view.setUint32(0, dataLen, false);
      chunk.set(encoder.encode("iTXt"), 4);
      let pos = 8;
      chunk.set(keyword, pos);
      pos += keyword.length;
      chunk[pos++] = 0; // null after keyword
      chunk[pos++] = opts?.compressionFlag ?? 0; // compression_flag
      chunk[pos++] = 0; // compression_method = 0
      chunk[pos++] = 0; // lang tag
      chunk[pos++] = 0; // translated keyword
      chunk.set(text, pos);
      // Compute valid IEEE CRC32 over type + data
      let crc = 0xffffffff;
      for (let i = 4; i < 8 + dataLen; i++) {
        crc ^= chunk[i]!;
        for (let b = 0; b < 8; b++) {
          crc = (crc & 1) !== 0 ? 0xedb88320 ^ (crc >>> 1) : crc >>> 1;
        }
      }
      view.setUint32(8 + dataLen, (crc ^ 0xffffffff) >>> 0, false);
      const iendStart = png.length - 12;
      const out = new Uint8Array(iendStart + chunk.length + 12);
      out.set(png.slice(0, iendStart), 0);
      out.set(chunk, iendStart);
      out.set(png.slice(iendStart), iendStart + chunk.length);
      return out;
    };

    // 1. Unknown key inside rulesPlugin
    const badUnknownKey = makeRawItxtPng(
      JSON.stringify({
        ...SAMPLE_CARD,
        rulesPlugin: { creatureTypes: ["Investor"], injectedScript: "alert(1)" },
      }),
    );
    expect(extractMetadataFromPng(badUnknownKey).kind).toBe("invalid");

    // 2. Control character injection inside creatureTypes
    const badControlChar = makeRawItxtPng(
      JSON.stringify({
        ...SAMPLE_CARD,
        rulesPlugin: { creatureTypes: ["Bad\u0000Type"] },
      }),
    );
    expect(extractMetadataFromPng(badControlChar).kind).toBe("invalid");

    // 3. Over-cap creatureTypes (> 64)
    const badOverCap = makeRawItxtPng(
      JSON.stringify({
        ...SAMPLE_CARD,
        rulesPlugin: {
          creatureTypes: Array.from({ length: 65 }, (_, i) => `Type${i}`),
        },
      }),
    );
    expect(extractMetadataFromPng(badOverCap).kind).toBe("invalid");

    // 4. Compressed iTXt (compression_flag = 1) WITH VALID CRC32 rejected specifically at the compression guard
    const compressedWithValidCrc = makeRawItxtPng(JSON.stringify(SAMPLE_CARD), {
      compressionFlag: 1,
    });
    const compressedRes = extractMetadataFromPng(compressedWithValidCrc);
    expect(compressedRes.kind).toBe("invalid");
    if (compressedRes.kind === "invalid") {
      expect(compressedRes.error).toMatch(/compressed/i);
    }

    // 5. Oversized iTXt (> 512 KiB) with valid CRC32 rejected
    const oversizedPayload = "x".repeat(512 * 1024 + 64);
    const oversizedPng = makeRawItxtPng(oversizedPayload);
    expect(extractMetadataFromPng(oversizedPng).kind).toBe("invalid");

    // 6. Non-Spellwake iTXt chunk (e.g. Description) returns { kind: "none" }
    const otherItxt = makeRawItxtPng("Just a Photoshop description", {
      keyword: "Description",
    });
    expect(extractMetadataFromPng(otherItxt)).toEqual({ kind: "none" });
  });

  test("round-trips two-faced card with rulesPlugin and accepts empty-array rulesPlugin", () => {
    const png = makeMinimalPng();
    const dfcCard: CustomCardFileV1 = {
      schema: "spellwake-custom-card-v1",
      layout: "transform",
      rarity: "mythic",
      collectorNote: null,
      rulesPlugin: {
        creatureTypes: ["Investor"],
        customSubtypes: [],
        customTokens: [],
        keywordMacros: [],
        engineHooks: [],
      },
      faces: [
        {
          name: "Day Broker",
          manaCost: "{1}{W}",
          typeLine: "Creature — Human",
          oracleText: "At the beginning of your upkeep, transform Day Broker.",
          power: "2",
          toughness: "2",
          loyalty: null,
          defense: null,
          flavorText: null,
          frameAccent: "auto",
          art: null,
        },
        {
          name: "Night Tycoon",
          manaCost: "",
          typeLine: "Creature — Investor",
          oracleText: "Flying",
          power: "4",
          toughness: "4",
          loyalty: null,
          defense: null,
          flavorText: null,
          frameAccent: "auto",
          art: null,
        },
      ],
    };
    const encodedDfc = embedMetadataInPng(png, dfcCard);
    const extractedDfc = extractMetadataFromPng(encodedDfc);
    expect(extractedDfc.kind).toBe("embedded");
    if (extractedDfc.kind === "embedded") {
      expect(extractedDfc.card.faces).toHaveLength(2);
      expect(extractedDfc.card.rulesPlugin?.creatureTypes).toEqual(["Investor"]);
    }

    const emptyPluginCard: CustomCardFileV1 = {
      ...SAMPLE_CARD,
      rulesPlugin: {
        creatureTypes: [],
        customSubtypes: [],
        customTokens: [],
        keywordMacros: [],
        engineHooks: [],
      },
    };
    const encodedEmpty = embedMetadataInPng(png, emptyPluginCard);
    const extractedEmpty = extractMetadataFromPng(encodedEmpty);
    expect(extractedEmpty.kind).toBe("embedded");
  });
});
