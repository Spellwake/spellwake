import { describe, expect, test } from "bun:test";
import {
  FORMAT_SHOWCASE_PRINTINGS,
  resolveFormatShowcaseCard,
  resolveFormatShowcaseSet,
} from "./pack-assets";

const EXPECTED_PRINTINGS: ReadonlyArray<
  readonly [string, string, string, string, "1993" | "2003" | "2015", string]
> = [
  ["standard", "Day of Judgment", "FDN", "140", "2015", "96e84bdc-8a9a-4c58-ba8b-9f052fd60069"],
  ["future", "Omniscience", "FDN", "161", "2015", "d33d91d0-1506-45e4-9def-975bf901815e"],
  ["pioneer", "Thoughtseize", "THS", "107", "2003", "65b7275a-5305-42e6-b5c3-8b88568b4e28"],
  ["modern", "Snapcaster Mage", "ISD", "78", "2003", "9e5b279e-4670-4a1e-87d0-3cab7e4f9e58"],
  ["legacy", "Force of Will", "ALL", "28", "1993", "9a879b60-4381-447d-8a5a-8e0b6a1d49ca"],
  ["vintage", "Black Lotus", "LEA", "232", "1993", "b0faa7f2-b547-42c4-a810-839da50dadfe"],
  ["commander", "Sol Ring", "CMD", "261", "2003", "71357a3d-9a9f-4ec6-8e01-1966b220206c"],
  ["pauper", "Counterspell", "ICE", "64", "1993", "aedbcbaa-40f0-485f-8427-778edc2d2ec0"],
  ["premodern", "Swords to Plowshares", "ICE", "54", "1993", "375fd2cb-443b-4be4-ad60-6d1a8e74f510"],
  ["oldschool", "Shivan Dragon", "LEA", "174", "1993", "fefbf149-f988-4f8b-9f53-56f5878116a6"],
  ["predh", "Elesh Norn, Grand Cenobite", "NPH", "9", "2003", "b66390d6-1649-4bfa-92d3-77664650d552"],
  ["oathbreaker", "Liliana of the Veil", "ISD", "105", "2003", "ac506c17-adc8-49c6-9d8d-43db7cb1ec9d"],
  ["paupercommander", "Gray Merchant of Asphodel", "THS", "89", "2003", "b06078ce-f534-4e16-9a70-d51620a33eb2"],
  ["duel", "Aragorn, King of Gondor", "LTC", "5", "2015", "1c7ac04c-8510-468b-aa6f-f249bde9ff87"],
  ["penny", "Storm Crow", "ALL", "36a", "1993", "a2d4ea78-16f1-46ac-8a60-db20c37aad5e"],
  ["tlr", "Geist of Saint Traft", "ISD", "213", "2003", "35b57113-b39a-460b-b4aa-02606b40bbd0"],
  ["crucible", "Nykthos, Shrine to Nyx", "THS", "223", "2003", "834b27a0-dfd7-4f96-8cde-cacac4b24acc"],
];

describe("hardcoded era-accurate format showcase printings", () => {
  test("covers all 17 supported formats with exact verified Scryfall printing IDs", () => {
    expect(Object.keys(FORMAT_SHOWCASE_PRINTINGS)).toHaveLength(17);
    for (const [key, name, set, collectorNumber, frame, scryfallId] of EXPECTED_PRINTINGS) {
      const entry = FORMAT_SHOWCASE_PRINTINGS[key];
      expect(entry).toBeDefined();
      expect(entry?.name).toBe(name);
      expect(entry?.set).toBe(set);
      expect(entry?.collectorNumber).toBe(collectorNumber);
      expect(entry?.frame).toBe(frame);
      expect(entry?.scryfallId).toBe(scryfallId);

      const resolved = resolveFormatShowcaseCard(key);
      expect(resolved.isSettled).toBe(true);
      expect(resolved.name).toBe(name);
      expect(resolved.artUrl).toBe(
        `https://cards.scryfall.io/art_crop/front/${scryfallId[0]}/${scryfallId[1]}/${scryfallId}.jpg`,
      );
      expect(resolved.faceUrl).toBe(
        `https://cards.scryfall.io/normal/front/${scryfallId[0]}/${scryfallId[1]}/${scryfallId}.jpg`,
      );
    }
  });

  test("resolves computed and display-name aliases synchronously", () => {
    expect(resolveFormatShowcaseCard("pre-fire-modern").name).toBe("Snapcaster Mage");
    expect(resolveFormatShowcaseCard("Pre-FIRE Modern").name).toBe("Snapcaster Mage");
    expect(resolveFormatShowcaseCard("canadian-highlander").name).toBe("Black Lotus");
    expect(resolveFormatShowcaseCard("Canadian Highlander").name).toBe("Black Lotus");
    expect(resolveFormatShowcaseCard("tiny-leaders-reborn").name).toBe("Geist of Saint Traft");
    expect(resolveFormatShowcaseCard("Tiny Leaders Reborn").name).toBe("Geist of Saint Traft");
    expect(resolveFormatShowcaseCard("future-standard").name).toBe("Omniscience");
    expect(resolveFormatShowcaseCard("Old School 93/94").name).toBe("Shivan Dragon");
    expect(resolveFormatShowcaseCard("Pauper Commander").name).toBe("Gray Merchant of Asphodel");
    expect(resolveFormatShowcaseCard("Duel Commander").name).toBe("Aragorn, King of Gondor");
    expect(resolveFormatShowcaseCard("Penny Dreadful").name).toBe("Storm Crow");
    expect(resolveFormatShowcaseSet("Modern")).toBe("ISD");
    expect(resolveFormatShowcaseSet("Commander")).toBe("CMD");
    expect(resolveFormatShowcaseSet("unknown-format")).toBeNull();
  });

  test("returns settled empty showcase for unknown or blank formats", () => {
    expect(resolveFormatShowcaseCard(null)).toEqual({
      isSettled: true,
      artUrl: null,
      faceUrl: null,
      name: null,
    });
    expect(resolveFormatShowcaseCard("unknown-format")).toEqual({
      isSettled: true,
      artUrl: null,
      faceUrl: null,
      name: null,
    });
  });
});
