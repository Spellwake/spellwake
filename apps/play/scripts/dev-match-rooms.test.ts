import { expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { devMatchRooms } from "./dev-match-rooms";

test("local selection is shared by match, survives reconnects and rejects invalid writes", async () => {
  const directory = mkdtempSync(join(tmpdir(), "spellwake-room-test-"));
  let changes = 0;
  const createStore = () => devMatchRooms(directory, () => { changes++; });
  let store = createStore();
  const catalog = { rooms: [{ id: "attic" }, { id: "cafe" }] };
  const server = createServer((req, res) => store(req, res, catalog));
  try {
    await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("No local port");
    const origin = "http://127.0.0.1:" + address.port;
    const url = origin + "/catalog.json";
    const read = async (match: string) => (await fetch(url + "?match=" + match)).json();
    const set = async (room: string, from = origin) =>
      (await fetch(url + "?match=m1&room=" + room, { method: "PUT", headers: { origin: from } })).status;

    expect(await (await fetch(url)).json()).toEqual(catalog);
    expect(await read("m1")).toEqual({ ...catalog, matchRoom: "auto" });
    expect(await set("cafe")).toBe(204);
    store = createStore();
    expect(await read("m1")).toEqual({ ...catalog, matchRoom: "cafe" });
    expect(await read("m2")).toEqual({ ...catalog, matchRoom: "auto" });
    expect(await set("missing")).toBe(400);
    expect(await set("attic", "https://other.example")).toBe(403);
    expect(await read("m1")).toEqual({ ...catalog, matchRoom: "cafe" });
    catalog.rooms.pop();
    expect(await read("m1")).toEqual({ ...catalog, matchRoom: "auto" });
    expect(changes).toBe(1);
    expect(await set("auto")).toBe(204);
    expect(await read("m1")).toEqual({ ...catalog, matchRoom: "auto" });
    expect(changes).toBe(2);
  } finally {
    server.closeAllConnections();
    server.close();
    rmSync(directory, { recursive: true, force: true });
  }
});
