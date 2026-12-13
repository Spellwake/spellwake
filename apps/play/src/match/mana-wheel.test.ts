import { expect, test } from "bun:test";
import { manaSectors, manaWheelPosition } from "./mana-wheel";

test("a dual land reads left to right without exchanging its ability handles", () => {
  const red = { handle: "first", symbol: "R" };
  const blue = { handle: "second", symbol: "U" };
  const [left, right] = manaSectors([red, blue]);
  expect(left?.option).toBe(blue);
  expect(right?.option).toBe(red);
  expect(left?.left).toBe("21%");
  expect(right?.left).toBe("79%");
});

test("white leads at noon and blue follows clockwise", () => {
  const sectors = manaSectors([..."GBURW"].map((symbol) => ({ symbol })));
  expect(sectors.map(({ option }) => option.symbol).join("")).toBe("WUBRG");
  expect(sectors[0]).toMatchObject({ left: "50%", top: "17%" });
  expect(parseFloat(sectors[1]!.left)).toBeGreaterThan(50);
  expect(parseFloat(sectors[1]!.top)).toBeLessThan(50);
});

test("a wheel stays above its source or flips below near the upper edge", () => {
  const source = { left: 1380, top: 480, width: 60, height: 140 };
  const desktop = manaWheelPosition(source, 1440, 810);
  expect(desktop.left + desktop.width / 2).toBeLessThan(1440);
  expect(desktop.top).toBeLessThan(source.top);
  const phone = manaWheelPosition({ ...source, left: 0, top: 40 }, 390, 844);
  expect(phone.top).toBeGreaterThan(40 + source.height);
  expect(phone.left - phone.width / 2).toBeGreaterThan(0);
});
