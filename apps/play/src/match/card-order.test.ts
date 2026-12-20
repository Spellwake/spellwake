import { expect, test } from "bun:test";
import { moved, orderedCardInsertion } from "./card-order";

const slots = (...ids: string[]) => ids.map((key, i) => ({ key, x: i * 100, y: 80 }));

test("moving the first trigger to third shifts cards and badges together", () => {
  const preview = orderedCardInsertion(slots("0","1","2"), "0", 195, 80)!;
  expect(preview.to).toBe(2);
  expect(preview.positions?.get("1")?.x).toBe(0);
  expect([0, 1, 2].map(preview.previewIndex)).toEqual([2, 0, 1]);
});

test("timestamp order uses actual selected indices even if filtered or out of order", () => {
  const preview = orderedCardInsertion(slots("4","1","3"), "4", 100, 79)!;
  expect(preview.to).toBe(1);
  expect(preview.positions).toBeNull();
  expect([4, 1, 3].map(preview.previewIndex)).toEqual([1, 2, 4]);
  expect(moved(["A","B","C","D","E"], 4, preview.to)).toEqual(["A","E","B","C","D"]);
  expect(moved(["A","B"], NaN, 1)).toEqual(["A","B"]);
});
