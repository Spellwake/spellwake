import { expect, test } from "bun:test";
import {
  deckTextFromFile,
  isCubeLink,
  isDeckLink,
  textFromCockatriceDeck,
  textFromDeckCsv,
  textFromMtgoDeck,
} from "./deck-files";
import { readDeckIntake } from "./deck-text";
import { parseForgeMetadataName } from "./spellwake-list-format";

test("a Magic Online deck reads as the same list pasted", () => {
  const xml = `<?xml version="1.0" encoding="utf-8"?>
<Deck xmlns:xsd="http://www.w3.org/2001/XMLSchema">
  <NetDeckID>0</NetDeckID>
  <Cards CatID="1" Quantity="4" Sideboard="false" Name="Lightning Bolt" Annotation="0" />
  <Cards CatID="2" Quantity="20" Sideboard="false" Name="Mountain" />
  <Cards CatID="3" Quantity="2" Sideboard="true" Name="Krenko&apos;s Command" />
  <Cards CatID="4" Quantity="x" Sideboard="false" Name="Broken" />
</Deck>`;
  expect(textFromMtgoDeck(xml)).toBe(
    "4 Lightning Bolt\n20 Mountain\n\nSideboard\n2 Krenko's Command",
  );
  const { lines } = readDeckIntake(textFromMtgoDeck(xml) ?? "");
  expect(lines.map((line) => [line.quantity, line.name, line.section])).toEqual(
    [
      ["4", "Lightning Bolt", "main"],
      ["20", "Mountain", "main"],
      ["2", "Krenko's Command", "sideboard"],
    ],
  );
});

test("a Cockatrice deck keeps its zones and leaves out tokens", () => {
  const xml = `<?xml version="1.0" encoding="UTF-8"?>
<cockatrice_deck version="1">
  <deckname>Goblins</deckname>
  <zone name="main">
    <card number="4" name="Goblin Guide"/>
    <card number='1' name='Krenko, Mob Boss'/>
  </zone>
  <zone name="side"><card number="3" name="Shock"/></zone>
  <zone name="tokens"><card number="1" name="Goblin"/></zone>
</cockatrice_deck>`;
  expect(textFromCockatriceDeck(xml)).toBe(
    "4 Goblin Guide\n1 Krenko, Mob Boss\n\nSideboard\n3 Shock",
  );
  expect(
    textFromCockatriceDeck(
      `\uFEFF<cockatrice_deck version="1"><zone name="Commander"><card number="1" name="Atraxa, Praetors&apos; Voice"/></zone><zone name="MAIN"><card number="0" name="Zero Card"/><card number="4" name="Fire // Ice"/></zone><zone name="Sideboard"><card number="2" name="Pyroblast"/></zone></cockatrice_deck>`,
    ),
  ).toBe(
    "Commander\n1 Atraxa, Praetors' Voice\n\nDeck\n4 Fire // Ice\n\nSideboard\n2 Pyroblast",
  );
});

test("a file is read by its kind, and anything else is refused", () => {
  expect(deckTextFromFile("list.TXT", "4 Shock")).toEqual({
    status: "read",
    text: "4 Shock",
  });
  expect(deckTextFromFile("deck.dek", "not a deck").status).toBe("unsupported");
  expect(deckTextFromFile("deck.cod", "<Deck/>").status).toBe("unsupported");
  expect(deckTextFromFile("deck.json", "{}").status).toBe("unsupported");
  expect(deckTextFromFile("noextension", "4 Shock").status).toBe("unsupported");
});

test("only public Moxfield and Archidekt deck addresses are accepted", () => {
  expect(isDeckLink("https://moxfield.com/decks/abc123")).toBe(true);
  expect(isDeckLink(" https://www.moxfield.com/decks/abc_123-XYZ/ ")).toBe(
    true,
  );
  expect(isDeckLink("https://archidekt.com/decks/7031486")).toBe(true);
  expect(
    isDeckLink("https://www.archidekt.com/decks/7031486/buffs_by_hans#Beats"),
  ).toBe(true);
  expect(isDeckLink("https://archidekt.com/decks/not-a-number")).toBe(false);
  expect(isDeckLink("https://archidekt.com/decks/7031486/slug/extra")).toBe(
    false,
  );
  expect(isDeckLink("https://tappedout.net/mtg-decks/goblins/")).toBe(false);
  expect(isDeckLink("https://example.com/deck")).toBe(false);
  expect(isDeckLink("http://moxfield.com/decks/abc123")).toBe(false);
  expect(isDeckLink("http://archidekt.com/decks/7031486")).toBe(false);
  expect(isDeckLink("https://moxfield.com/users/someone")).toBe(false);
  expect(isDeckLink("https://user:pw@moxfield.com/decks/abc")).toBe(false);
  expect(isDeckLink("https://archidekt.com:8443/decks/7031486")).toBe(false);
  expect(isDeckLink("moxfield.com/decks/abc")).toBe(true);
});

test("only public Cube Cobra cube links are accepted", () => {
  expect(
    isCubeLink(
      "https://cubecobra.com/cube/list/5b73c9bb-4928-4d6a-9580-30d5a718d925",
    ),
  ).toBe(true);
  expect(isCubeLink("https://www.cubecobra.com/c/modovintage/")).toBe(true);
  expect(isCubeLink("cubecobra.com/cube/overview/modovintage?view=spoiler")).toBe(
    true,
  );
  expect(isCubeLink("https://cubecobra.com/cube/playtest/My_Cube-1")).toBe(true);

  expect(isCubeLink("http://cubecobra.com/c/modovintage")).toBe(false);
  expect(isCubeLink("https://user:pw@cubecobra.com/c/modovintage")).toBe(false);
  expect(isCubeLink("https://cubecobra.com:8443/c/modovintage")).toBe(false);
  expect(isCubeLink("https://cubecobra.com/cube/api/cubeJSON/modovintage")).toBe(
    false,
  );
  expect(isCubeLink("https://cubecobra.com/cube/list/modovintage/extra")).toBe(
    false,
  );
  expect(isCubeLink("https://moxfield.com/decks/abc123")).toBe(false);
});

test("Forge .dck, XMage [SET:CN], and CubeCobra CSV maybeboard parse cleanly for decks", () => {
  const forgeDck = [
    "[metadata]",
    "Name=Forge Red Burn",
    "Description=Test deck",
    "[Commander]",
    "1 Krenko, Mob Boss|FDN",
    "[Main]",
    "2 Healer's Hawk|FDN",
    "1 Hinterland Sanctifier|FDN|[730]",
    "1 Sol Ring|CMM|1|+",
    "[Sideboard]",
    "1 [FDN:139] Cathar Commando",
    "[Maybeboard]",
    "1 Lightning Bolt|STA|1",
    "[Tokens]",
    "1 Goblin|FDN",
  ].join("\n");
  const fileRead = deckTextFromFile("draft.dck", forgeDck);
  expect(fileRead.status).toBe("read");
  const rawText = fileRead.status === "read" ? fileRead.text : "";
  expect(parseForgeMetadataName(rawText)).toBe("Forge Red Burn");
  const intake = readDeckIntake(rawText);
  expect(intake.errors).toHaveLength(0);
  expect(intake.lines).toHaveLength(6);
  expect(intake.lines[0]).toMatchObject({
    name: "Krenko, Mob Boss",
    quantity: "1",
    section: "commander",
    printingHint: { setCode: "FDN" },
  });
  expect(intake.lines[1]).toMatchObject({
    name: "Healer's Hawk",
    quantity: "2",
    section: "main",
    printingHint: { setCode: "FDN" },
  });
  expect(intake.lines[2]).toMatchObject({
    name: "Hinterland Sanctifier",
    printingHint: { setCode: "FDN", collectorNumber: "730" },
  });
  expect(intake.lines[3]).toMatchObject({
    name: "Sol Ring",
    section: "main",
    printingHint: { setCode: "CMM" },
    finishHint: "foil",
  });
  expect(intake.lines[4]).toMatchObject({
    name: "Cathar Commando",
    section: "sideboard",
    printingHint: { setCode: "FDN", collectorNumber: "139" },
  });
  expect(intake.lines[5]).toMatchObject({
    name: "Lightning Bolt",
    section: "considering",
    printingHint: { setCode: "STA" },
  });

  const csv = [
    "name,Set,Collector Number,maybeboard",
    "Healer's Hawk,fdn,142,false",
    "Time Vault,vma,287,true",
  ].join("\n");
  expect(textFromDeckCsv(csv)).toBe(
    "Deck\n1 Healer's Hawk (FDN) 142\n\nConsidering\n1 Time Vault (VMA) 287",
  );
});
