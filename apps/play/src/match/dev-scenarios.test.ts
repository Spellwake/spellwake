import { describe, expect, test } from "bun:test";
import {
  buildDevScenario,
  DEV_MATCH_SCENARIOS,
  sliceSnapshotToPod,
} from "./dev-scenarios";
import { previewSnapshot } from "./preview-table";

describe("DEV top-level match scenario seeder", () => {
  test("builds valid PlayerSnapshots for all 10 curated Dev Director scenarios", () => {
    expect(DEV_MATCH_SCENARIOS).toHaveLength(10);
    for (const sc of DEV_MATCH_SCENARIOS) {
      const { snapshot, result } = buildDevScenario(sc.id, 6);
      expect(snapshot.players).toHaveLength(6);
      expect(snapshot.viewerSeatId).toBe(snapshot.players[0]!.seatId);
      if (sc.id === "victory") {
        expect(result?.outcome).toBe("won");
      } else if (sc.id === "defeat") {
        expect(result?.outcome).toBe("lost");
      } else {
        expect(result).toBeNull();
      }
      if (sc.id === "mulligan-hand") {
        expect(snapshot.decisions).toHaveLength(1);
        expect(snapshot.decisions[0]?.kind).toBe("mulligan");
        expect(snapshot.decisions[0]?.respondingSeatIds).toContain(
          snapshot.viewerSeatId,
        );
      }
    }
  });

  test("slices 6-seat snapshots cleanly down to 2P and 4P pods preserving zone invariants", () => {
    const full = previewSnapshot();
    for (const podSize of [2, 4, 6] as const) {
      const sliced = sliceSnapshotToPod(full, podSize);
      expect(sliced.players).toHaveLength(podSize);
      const seatIds = new Set(sliced.players.map((p) => p.seatId));
      for (const obj of sliced.visibleObjects) {
        expect(seatIds.has(obj.ownerSeatId)).toBe(true);
      }
      const handles = new Set(sliced.visibleObjects.map((o) => o.handle));
      for (const zone of sliced.zones) {
        if (zone.ownerSeatId !== null) {
          expect(seatIds.has(zone.ownerSeatId)).toBe(true);
        }
        if (zone.visibility === "visible") {
          for (const h of zone.objects) {
            expect(handles.has(h)).toBe(true);
          }
        }
      }
    }
  });
});
