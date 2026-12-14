import { expect, test } from "bun:test";
import { createDiceReactions } from "./dice-reactions";

test("each die and both sides of the coin react independently of the rest of the set", () => {
  const sizes = [20, 12, 10, 8, 6, 4, 2] as const;
  const set = createDiceReactions(false);
  const other = createDiceReactions(false);
  const pieces = sizes.map(set.forPiece);
  expect(set.forPiece(2)).toBe(pieces[6]!);
  for (const [i, sides] of sizes.entries()) {
    set.shake(sides);
    expect(set.animate(10 * i)).toBe(true);
    set.animate(10 * i + 0.5);
    for (const [j, piece] of pieces.entries()) {
      expect(piece.reaction.value.y).toBe(i === j ? 1 : 0);
      expect(piece.reaction.value.x).toBe(i === j ? 0.5 : 2.8);
    }
    expect(other.forPiece(sides).reaction.value.y).toBe(0);
    expect(set.animate(10 * i + 3)).toBe(false);
  }
});

test("rapid flips leave the previous reaction running on its own clock", () => {
  const set = createDiceReactions(true);
  const die = set.forPiece(20);
  const cube = set.forPiece(6);
  const coin = set.forPiece(2);
  set.animate(0);
  set.shake(20);
  set.animate(100);
  expect(die.movement.value.z).toBe(1);
  set.shake(6);
  set.animate(100.5);
  expect(die.reaction.value.x).toBe(0.5);
  expect(die.movement.value.z).toBeCloseTo(Math.exp(-0.5 * 1.55));
  expect(cube.movement.value.z).toBe(1);
  expect(coin.movement.value.z).toBe(0);
  set.shake(6);
  set.animate(101);
  expect(die.reaction.value.x).toBe(1);
  expect(cube.reaction.value.x).toBe(0);
  expect(set.animate(103)).toBe(true);
  expect(die.movement.value.z).toBe(0);
  expect(cube.movement.value.z).toBeGreaterThan(0);
  expect(set.animate(104)).toBe(false);
});
