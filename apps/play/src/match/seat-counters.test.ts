import { expect, test } from "bun:test";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { playerSnapshotSchema } from "@spellwake/application-contracts";
import { browsePile, revealedPiles } from "./browsed-pile";
import { previewSnapshot } from "./preview-table";
import { collectSeatResources, publicSeatRole } from "./seat-counters";

const snapshot = previewSnapshot(2);
const seat = snapshot.players[0]!;
const names = new Map(snapshot.players.map((player, index) => [player.seatId, `Player ${index + 1}`]));

test("team seats and revealed roles never use the private Kingdoms face as a public label", () => {
  const hidden = { ...seat, kingdomsRole: "usurper" as const, kingdomsRevealed: false };
  expect(publicSeatRole(hidden, undefined)).toBeUndefined();
  expect(publicSeatRole({ ...hidden, kingdomsRevealed: true }, undefined)).toBe("usurper");
  expect(publicSeatRole({ ...seat, emperorPosition: 4 }, undefined)).toBe("B · Emperor");
  expect(publicSeatRole({ ...seat, emperorPosition: 0 }, undefined)).toBe("A · General");
  expect(publicSeatRole({ ...seat, teamId: 0, teamPosition: 0 }, undefined)).toBe("Team A");
  expect(publicSeatRole({ ...seat, teamId: 0, teamPosition: 0, sharedTeamLife: true }, undefined))
    .toBe("Team A · Shared life");
  const mode = { seatId: seat.seatId, deckSize: 9, sharedLife: true, current: null, ongoing: [], departed: [] };
  expect(publicSeatRole(seat, mode)).toBe("Archenemy");
  expect(publicSeatRole(snapshot.players[1]!, mode)).toBe("Ally · Shared life");
  expect(publicSeatRole(snapshot.players[1]!, { ...mode, sharedLife: false })).toBe("Ally");
});

test("damage from commanders outside the visible zones survives with no private handle or face", () => {
  const recipient = snapshot.players[1]!;
  const hit = { seatId: recipient.seatId, amount: "15", lossThreshold: "21" };
  const owner = { ...seat, otherCommanderDamage: [hit, hit] };
  const players = [owner, recipient];
  expect(playerSnapshotSchema.safeParse({ ...snapshot, players }).success).toBe(true);
  const { commanderDamage } = collectSeatResources(recipient, [], owner.seatId, names, players);
  expect(commanderDamage[0]?.count).toEqual("15/21");
  expect(commanderDamage[0]?.detail).toContain("Commander 15/21 · Commander 15/21");
  const reverse = collectSeatResources(owner, [], recipient.seatId, names, players);
  expect(reverse.commanderDamage[0]?.direction).toBe("taken");
  expect(collectSeatResources(recipient, [], owner.seatId, names, snapshot.players).commanderDamage).toEqual([]);
});

test("commander damage uses the projected loss rule, including formats without a limit", () => {
  const recipient = snapshot.players[1]!;
  const hit = { seatId: recipient.seatId, amount: "12" };
  for (const [lossThreshold, count, tone] of [
    ["16", "12/16", "commander-danger"], [undefined, "12", "commander"],
  ] as const) {
    const damage = { ...hit, lossThreshold };
    const owner = { ...seat, otherCommanderDamage: [damage] };
    const players = [owner, recipient];
    expect(playerSnapshotSchema.safeParse({ ...snapshot, players }).success).toBe(true);
    const visible = { ...snapshot.visibleObjects[0]!, ownerSeatId: seat.seatId,
      commander: { commandZoneCasts: "1", combatDamage: [damage] } };
    expect(collectSeatResources(recipient, [visible], seat.seatId, names).commanderDamage[0])
      .toMatchObject({ count, tone });
    expect(collectSeatResources(recipient, [], seat.seatId, names, players).commanderDamage[0])
      .toMatchObject({ count, tone });
  }
});

test("a commander can hurt its owner and partner damage stays separate", () => {
  const other = snapshot.players[1]!;
  const card = snapshot.visibleObjects.find(o => o.identity.kind === "known")!;
  const stolen = {
    ...card, ownerSeatId: seat.seatId, controllerSeatId: other.seatId,
    commander: { commandZoneCasts: "1", combatDamage: [{ lossThreshold: "21", seatId: seat.seatId, amount: "16" }] },
  };
  const partner = {
    ...stolen, handle: "partner",
    commander: { commandZoneCasts: "0", combatDamage: [{ lossThreshold: "21", seatId: seat.seatId, amount: "6" }] },
  };
  const { commanderDamage } = collectSeatResources(seat, [partner, stolen], seat.seatId, names);
  expect(commanderDamage).toHaveLength(1);
  expect(commanderDamage[0]).toMatchObject({ direction: "taken", tone: "commander-danger", count: "16/21" });
  expect(commanderDamage[0]?.detail).toContain("6/21");
  expect(commanderDamage[0]?.detail).toContain("damage to Player 1");
  expect(commanderDamage[0]?.detail).not.toContain("Player 1 dealt");
  const hidden = { ...stolen, faceDown: "morph" as const };
  const masked = collectSeatResources(seat, [hidden], seat.seatId, names);
  expect(masked.commanderDamage[0]?.detail).toContain("Commander 16/21");
});

test("seat mana retains the pool total, restriction details and spend effects separately", () => {
  const { mana } = collectSeatResources({
    ...seat,
    manaPool: [{ color: "red", amount: "1234567890123456789" }, { color: "blue", amount: "1" }],
    restrictedMana: [
      { color: "red", amount: "1", restriction: "creature-spell-of-type", creatureType: "Elf" },
      { color: "red", amount: "1", restriction: "nth-spell-in-turn", spellNumber: 2 },
      { color: "red", amount: "1", restriction: "un-costs" },
      { color: "red", amount: "1", restriction: "spell-sharing-watermark-with-source", sourceWatermark: "guild" },
      { color: "red", amount: "1", restriction: "artifact-spell-or-ability",
        additionalRestriction: { restriction: "predicate", predicate: { allowAnySpell: true } } },
      { color: "red", amount: "2", restriction: "predicate", predicate: {
        spellClauses: [{ cardType: "creature", maxManaValue: 3 }],
        spendRider: { kind: { kind: "grant-keyword", keyword: { kind: "simple", keyword: "haste" }, untilEndOfTurn: true } },
      } },
    ],
    manaLots: [{ id: 1, amount: "1", color: "blue", effect: "retain-until-cleanup" }],
  });
  expect(mana.map((entry) => entry.count)).toEqual(["1234567890123456789", "1"]);
  expect(mana[0]?.restricted).toBe(true);
  expect(mana[0]?.detail).toContain("Elf");
  expect(mana[0]?.detail).toContain("spell number 2 this turn");
  expect(mana[0]?.detail).toContain("silver-bordered or acorn costs");
  expect(mana[0]?.detail).toContain("spell with the guild watermark");
  expect(mana[0]?.detail).toContain("(artifact spell or ability) and (any spell)");
  expect(mana[0]?.detail).toContain("mana value ≤ 3");
  expect(mana[0]?.detail).toContain("haste until end of turn");
  expect(mana[1]?.detail).toContain("retain until cleanup");
  expect(mana[1]?.restricted).toBe(false);
});

test("active designations and phased-out details respect hidden faces", () => {
  const other = snapshot.players[1]!;
  const player = { ...seat, monarch: true, cityBlessing: true, speed: 4, phasedOut: [
    { names: ["First", "Second"], faceDown: false, tapped: true, phaseInSeatId: other.seatId, loyalty: "3" },
    { names: ["Hidden"], faceDown: true, tapped: false, phaseInSeatId: seat.seatId, loyalty: null },
  ] };
  const { counters } = collectSeatResources(player, [], seat.seatId, names);
  expect(counters.map(({ key }) => key)).toEqual(["monarch", "city-blessing", "speed", "phased-out"]);
  expect(counters[2]?.count).toBe("4");
  expect(counters[3]?.count).toBe("2");
  expect(counters[3]?.detail).toContain("First // Second, tapped, 3 loyalty, phases in on Player 2");
  expect(counters[3]?.detail).toContain("Face-down permanent");
  expect(counters[3]?.detail).not.toContain("Hidden");
  expect(collectSeatResources({ ...player, eliminated: true }).counters).toEqual([]);
  expect(collectSeatResources({ ...seat, speed: 0 }).counters).toEqual([]);
});

test("reveal groups retain public face order and repeated names without duplicating the first search result", () => {
  const face: NonNullable<PlayerSnapshot["players"][number]["searchReveal"]> = {
    name: "First", typeLine: "Instant", rulesText: "Draw a card.", printedPower: null,
    printedToughness: null, printedLoyalty: null, manaCost: "{U}",
  };
  const single = { ...seat, searchReveal: face };
  expect(revealedPiles(single, "Player")[0]?.cards).toHaveLength(1);
  const groups = revealedPiles({
    ...single, searchReveals: [face, face], faceDownReveals: [face],
    cascadeReveals: [face, { ...face, name: "Second" }],
  }, "Player");
  expect(groups[2]?.title).toBe("Player · Revealed cards");
  expect(groups.map((row) => row.cards.length)).toEqual([2, 2, 1]);
  const cards = groups.flatMap((group) => browsePile(snapshot, group, names).cards);
  expect(cards.map((card) => card.revealedFace?.name)).toEqual(["First", "First", "First", "Second", "First"]);
  expect(new Set(cards.map((card) => card.id)).size).toBe(cards.length);
  expect(cards.every((card) => card.faceUp && !card.object && !card.playable)).toBe(true);
  expect(revealedPiles(seat, "Player")).toEqual([]);
});
