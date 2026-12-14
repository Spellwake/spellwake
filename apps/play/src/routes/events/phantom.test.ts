import { describe, expect, test } from "bun:test";
import { phantomSeatView } from "./phantom";

const card = {
  id: "bf92043e-e0d8-4e0c-ae86-87f32036e28c",
  name: "Test",
  quantity: 1,
  colors: ["W", "G"],
  manaCost: "{2}{W}{G}",
  manaValue: 4,
  typeLine: "Creature",
  rarity: "uncommon",
};

describe("scheduled phantom seat view", () => {
  test("lobby and nonparticipants have no pack", () => {
    expect(phantomSeatView(null)).toBeUndefined();
    expect(phantomSeatView({ label: "MYSTERY" })).toBeUndefined();
  });

  test("reconnecting preserves picks and expands duplicate pool copies", () => {
    const payload = {
      label: "Chaos Mix", packId: crypto.randomUUID(), packNumber: 2, pickNumber: 4,
      pack: [card], pool: [{ ...card, id: crypto.randomUUID(), quantity: 2 }],
    };
    const view = phantomSeatView(payload);
    expect(view?.pack[0]?.cost).toEqual(["2", "W", "G"]);
    expect(view?.pack[0]?.color).toBe("M");
    expect(view?.pool.length).toBe(2);
    expect(view?.pool[0]?.id).not.toBe(view?.pool[1]?.id);
    expect(view?.pool[1]?.id.split("/")[0]).toBe(payload.pool[0]!.id);
    expect(phantomSeatView(payload)).toEqual(view);
  });
});
