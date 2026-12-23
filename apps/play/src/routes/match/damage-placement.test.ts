import { expect, test } from "bun:test";
import { placeDamageControls } from "./damage-placement";

function rect(left: number, top: number, width: number, height: number) {
  return { left, top, width, height, right: left + width, bottom: top + height };
}

function table() {
  const rects = new Map([
    ["frame:hud-side", rect(1210, 770, 216, 120)],
    ["frame:hud-players", rect(480, 12, 480, 82)],
    ["seat-crest:foe", rect(690, 138, 60, 60)],
    ["seat-crest:self", rect(678, 705, 84, 84)],
    ["card:bear", rect(676, 520, 88, 84)],
  ]);
  return { width: 1440, height: 900, rects };
}

test("damage controls face the field and clear the recipient's life and art", () => {
  const { placed, unplaced } = placeDamageControls(
    ["seat:foe", "card:bear", "seat:self"], table(), 24,
  );
  expect(unplaced).toEqual([]);
  expect(placed.get("seat:foe")).toEqual({ x: 720, y: 242 });
  expect(placed.get("card:bear")).toEqual({ x: 720, y: 488 });
  expect(placed.get("seat:self")).toEqual({ x: 720, y: 673 });
});

test("only the missing recipient moves to the action rail", () => {
  const { placed, unplaced, list } = placeDamageControls(
    ["card:hidden", "seat:foe", "card:bear"], table(), 24,
  );
  expect(unplaced).toEqual(["card:hidden"]);
  expect(placed.size).toBe(2);
  expect(list.left + list.width).toBe(1202);
});

test("a compact card and a neighboring recipient use opposite edges", () => {
  const scene = table();
  scene.rects.set("card:token", rect(768, 520, 48, 84));
  const { placed, unplaced } = placeDamageControls(["card:bear", "card:token"], scene, 24);
  expect(unplaced).toEqual([]);
  expect(placed.get("card:token")).toEqual({ x: 792, y: 636 });
});

test("offscreen player follows their player bar and keeps the bottom dock free", () => {
  const { rects } = table();
  rects.set("seat-crest:foe", rect(-400, 30, 84, 84));
  rects.set("seat:foe", rect(86, 20, 120, 60));
  rects.set("frame:hud-side", rect(0, 650, 390, 180));
  const { placed, list } = placeDamageControls(
    ["seat:foe", "card:hidden"], { rects, width: 390, height: 844 }, 24,
  );
  expect(placed.get("seat:foe")).toEqual({ x: 146, y: 134 });
  expect(list.top + list.maxHeight).toBeLessThan(650);
});

test("a rail list clears controls and their recipients near the dock", () => {
  const scene = table();
  scene.rects.set("card:lower", rect(920, 786, 88, 84));
  scene.rects.set("card:upper", rect(920, 120, 88, 84));
  const { placed, list } = placeDamageControls(
    ["card:lower", "card:upper", "card:hidden"], scene, 0,
  );
  expect(placed.size).toBe(2);
  expect(list.top + list.maxHeight).toBeLessThan(placed.get("card:lower")!.y - 24);
  expect(list.top).toBeGreaterThan(placed.get("card:upper")!.y + 24);
});

test("a crowded portrait fallback absorbs covered controls as it grows", () => {
  const rects = new Map([
    ["frame:hud-side", rect(0, 650, 390, 180)],
    ["frame:hud-players", rect(0, 12, 390, 82)],
    ["seat-crest:foe", rect(165, 132, 60, 60)],
    ["card:bear", rect(151, 290, 88, 84)],
    ["seat-crest:self", rect(153, 490, 84, 84)],
  ]);
  const { placed, unplaced, list } = placeDamageControls(
    ["seat:foe", "card:bear", "seat:self", "card:hidden"], { rects, width: 390, height: 844 }, 24,
  );
  expect(unplaced).toEqual(["card:hidden", "seat:self"]);
  expect([...placed.keys()]).toEqual(["seat:foe", "card:bear"]);
  for (const { y } of placed.values()) expect(y + 24).toBeLessThan(list.top);
  expect(list.top + list.maxHeight).toBeLessThan(650);
});
