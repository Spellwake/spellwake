import { describe, expect, test } from "bun:test";
import { scryfallImage, setSymbolImage } from "./scryfall-images";

test("Secret Lair and year-coded promo sets use the shared star, promo sets use their parent set symbol, and normal set codes stay intact", () => {
  expect(setSymbolImage("sld")).toBe("https://svgs.scryfall.io/sets/star.svg");
  expect(setSymbolImage("pl26")).toBe("https://svgs.scryfall.io/sets/star.svg");
  expect(setSymbolImage("pf27")).toBe("https://svgs.scryfall.io/sets/star.svg");
  expect(setSymbolImage("lmar")).toBe("https://svgs.scryfall.io/sets/star.svg");
  expect(setSymbolImage("blb")).toBe("https://svgs.scryfall.io/sets/blb.svg");
  expect(setSymbolImage("pblb")).toBe("https://svgs.scryfall.io/sets/blb.svg");
  expect(setSymbolImage("pmid")).toBe("https://svgs.scryfall.io/sets/mid.svg");
  expect(setSymbolImage("plst")).toBe("https://svgs.scryfall.io/sets/plst.svg");
});

describe("scryfallImage", () => {
  const id = "0000579f-7b35-4ed3-b44c-db2a538066fe";
  test("builds Scryfall's image path from the card ID", () => {
    expect(scryfallImage(id, "normal")).toBe(
      `https://cards.scryfall.io/normal/front/0/0/${id}.jpg`,
    );
    expect(scryfallImage(id, "art_crop")).toBe(
      `https://cards.scryfall.io/art_crop/front/0/0/${id}.jpg`,
    );
  });
  test("refuses anything that is not a card ID", () => {
    expect(scryfallImage("../etc", "normal")).toBeNull();
    expect(scryfallImage("not-a-uuid", "normal")).toBeNull();
    expect(scryfallImage(id.toUpperCase(), "normal")).toBe(
      `https://cards.scryfall.io/normal/front/0/0/${id}.jpg`,
    );
  });
});
