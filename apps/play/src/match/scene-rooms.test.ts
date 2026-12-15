import { describe, expect, test } from "bun:test";
import { type RoomCatalog, type RoomCatalogEntry } from "@spellwake/game-scene";
import { resolveRoomMountRequest } from "./scene-rooms";

function makeCatalog(
  count: number,
  maxSeatsFor?: (index: number) => number,
): RoomCatalog {
  const rooms: RoomCatalogEntry[] = [];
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
    const first = resolveRoomMountRequest(
      "auto",
      catalog,
      "https://cdn.example/rooms",
      {
        seed: "match-abc-123",
        seatCount: 4,
      },
    );
    const second = resolveRoomMountRequest(
      "auto",
      { ...catalog, rooms: [...catalog.rooms].reverse() },
      "https://cdn.example/rooms",
      {
        seed: "match-abc-123",
        seatCount: 4,
      },
    );

    expect(first).toEqual(second);
    expect(first).not.toBeNull();
    expect(first?.manifestUrl).toBe(
      `https://cdn.example/rooms/${first?.roomId}/manifest.json`,
    );
    expect(first?.dracoPath).toBe("https://cdn.example/rooms/draco/");

    // Different match seeds distribute across many distinct rooms.
    const picked = new Set<string>();
    for (let i = 0; i < 60; i += 1) {
      const req = resolveRoomMountRequest(
        "auto",
        catalog,
        "https://cdn.example/rooms",
        {
          seed: `match-seed-${i}`,
          seatCount: 4,
        },
      );
      expect(req).not.toBeNull();
      if (req) picked.add(req.roomId);
    }
    expect(picked.size).toBeGreaterThan(40);
  });

  test("filters by seatCount so 6-player pods never land in 2-player rooms", () => {
    const catalog = makeCatalog(20, (index) => (index < 15 ? 2 : 6));
    for (let i = 0; i < 30; i += 1) {
      const req = resolveRoomMountRequest(
        "auto",
        catalog,
        "https://cdn.example/rooms",
        {
          seed: `pod-match-${i}`,
          seatCount: 6,
        },
      );
      const entry = catalog.rooms.find((room) => room.id === req?.roomId);
      expect(entry?.maxSeats).toBeGreaterThanOrEqual(6);
    }
  });

  test("honors explicit room pinning", () => {
    const catalog = makeCatalog(10);
    const pinned = resolveRoomMountRequest(
      "room-007",
      catalog,
      "https://cdn.example/rooms",
      {
        seed: "match-abc-123",
      },
    );
    expect(pinned?.roomId).toBe("room-007");
    expect(pinned?.manifestUrl).toBe(
      "https://cdn.example/rooms/room-007/manifest.json",
    );
  });

  test("rejects unavailable or unsuitable rooms without substitution", () => {
    const rooms = makeCatalog(2, () => 2);
    expect(resolveRoomMountRequest("auto", rooms, "")).toBeNull();
    expect(resolveRoomMountRequest("missing", rooms, "/rooms")).toBeNull();
    expect(
      resolveRoomMountRequest("auto", makeCatalog(0), "/rooms"),
    ).toBeNull();
    for (const id of ["auto", "random", "room-000"]) {
      expect(
        resolveRoomMountRequest(id, rooms, "/rooms", { seatCount: 6 }),
      ).toBeNull();
    }
    expect(
      resolveRoomMountRequest(
        "auto",
        { ...rooms, defaultRoomId: "missing" },
        "/rooms",
      ),
    ).toBeNull();
  });

  test("selects defaultRoomId when seed is absent", () => {
    const catalog = makeCatalog(10);
    const req = resolveRoomMountRequest(
      "auto",
      catalog,
      "https://cdn.example/rooms",
    );
    expect(req?.roomId).toBe("room-000");
  });
});
