import { describe, expect, test } from "bun:test";
import { tablePerspective, beforeTilt, TILT_DEGREES, TILT_DISTANCE } from "./table-model";

/** Where a line drawn `drawn` pixels above the lower edge appears once the board leans. */
function afterTilt(drawn: number): number {
  const angle = (TILT_DEGREES * Math.PI) / 180;
  return (
    (drawn * Math.cos(angle) * TILT_DISTANCE) /
    (TILT_DISTANCE + drawn * Math.sin(angle))
  );
}

describe("the leaning board", () => {
  test("a line drawn where beforeTilt says appears where it was asked for", () => {
    for (const shown of [0, 54, 216, 480, 700])
      expect(afterTilt(beforeTilt(shown))).toBeCloseTo(shown, 6);
  });
  test("a higher line must be lifted by more than a lower one", () => {
    expect(beforeTilt(500) - 500).toBeGreaterThan(beforeTilt(216) - 216);
    expect(beforeTilt(216)).toBeGreaterThan(216);
  });
});

describe("canonical match seats", () => {
  test("every seat keeps its neighbours and views the same table from its side", () => {
    for (let count = 2; count <= 6; count++) {
      const seats = Array.from({ length: count }, (_, i) => String(i));
      const canonical = tablePerspective(seats, seats[0]!).slots;
      for (const player of canonical) {
        const { slots, roomReversed } = tablePerspective(seats, player.seatId);
        expect(roomReversed).toBe(player.top);
        expect(slots.find((s) => s.seatId === player.seatId)?.top).toBe(false);
        for (const [index, slot] of slots.entries()) {
          const original = canonical[index]!;
          expect(slot.seatId).toBe(original.seatId);
          expect(slot.top).toBe(original.top !== roomReversed);
          expect(slot.colOffset).toBeCloseTo(original.colOffset * (roomReversed ? -1 : 1));
        }
      }
    }
  });

});
