import { describe, expect, test } from "bun:test";
import {
  PROCEDURAL_FELT_CATALOG_ENTRY,
  PROCEDURAL_FELT_ROOM_ID,
  type RoomCatalog,
  type RoomCatalogEntry,
} from "@spellwake/game-scene";
import { resolveRoomMountRequest } from "./scene-rooms";

function makeCatalog(count: number, maxSeatsFor?: (index: number) => number): RoomCatalog {
  const rooms: RoomCatalogEntry[] = [PROCEDURAL_FELT_CATALOG_ENTRY];
  for (let i = 0; i < count; i += 1) {
    const id = `room-${String(i).padStart(3, "0")}`;
    rooms.push({
      id,
      name: `Room ${i}`,
      maxSeats: maxSeatsFor ? maxSeatsFor(i) : 6,
      tableMode: "native",
      manifestPath: `${id}/manifest.json`,
    });
  }
  return {
    version: 1,
    defaultRoomId: "room-000",
    dracoPath: "draco/",
    rooms,
  };
}

describe("resolveRoomMountRequest", () => {
  test("deterministically selects a random baked room across 320 rooms for the same match seed", () => {
    const catalog = makeCatalog(320);
    const first = resolveRoomMountRequest("auto", catalog, "https://cdn.example/rooms", {
      seed: "match-abc-123",
      seatCount: 4,
    });
    const second = resolveRoomMountRequest("auto", catalog, "https://cdn.example/rooms", {
      seed: "match-abc-123",
      seatCount: 4,
    });

    expect(first).toEqual(second);
    expect(first.roomId).not.toBe(PROCEDURAL_FELT_ROOM_ID);
    expect(first.manifestUrl).toBe(`https://cdn.example/rooms/${first.roomId}/manifest.json`);
    expect(first.dracoPath).toBe("https://cdn.example/rooms/draco/");

    // Different match seeds distribute across many distinct rooms.
    const picked = new Set<string>();
    for (let i = 0; i < 60; i += 1) {
      const req = resolveRoomMountRequest("auto", catalog, "https://cdn.example/rooms", {
        seed: `match-seed-${i}`,
        seatCount: 4,
      });
      picked.add(req.roomId);
    }
    expect(picked.size).toBeGreaterThan(40);
  });

  test("filters by seatCount so 6-player pods never land in 2-player rooms", () => {
    const catalog = makeCatalog(20, (index) => (index < 15 ? 2 : 6));
    for (let i = 0; i < 30; i += 1) {
      const req = resolveRoomMountRequest("auto", catalog, "https://cdn.example/rooms", {
        seed: `pod-match-${i}`,
        seatCount: 6,
      });
      const entry = catalog.rooms.find((room) => room.id === req.roomId);
      expect(entry?.maxSeats).toBeGreaterThanOrEqual(6);
    }
  });

  test("honors explicit room pinning and procedural-felt fallback", () => {
    const catalog = makeCatalog(10);
    const pinned = resolveRoomMountRequest("room-007", catalog, "https://cdn.example/rooms", {
      seed: "match-abc-123",
    });
    expect(pinned.roomId).toBe("room-007");
    expect(pinned.manifestUrl).toBe("https://cdn.example/rooms/room-007/manifest.json");

    const felt = resolveRoomMountRequest(PROCEDURAL_FELT_ROOM_ID, catalog, "https://cdn.example/rooms", {
      seed: "match-abc-123",
    });
    expect(felt).toEqual({ roomId: PROCEDURAL_FELT_ROOM_ID });
  });

  test("falls back to defaultRoomId when seed is absent", () => {
    const catalog = makeCatalog(10);
    const req = resolveRoomMountRequest("auto", catalog, "https://cdn.example/rooms");
    expect(req.roomId).toBe("room-000");
  });
});
