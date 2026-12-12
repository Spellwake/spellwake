import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { IncomingMessage, ServerResponse } from "node:http";

/** Local Vite only. The shared override is keyed by match, never by player.
 * No game snapshots, credentials or seat data enter this store. */
export function devMatchRooms(directory: string, changed: () => void) {
  return (request: IncomingMessage, response: ServerResponse, catalog: {
    [key: string]: unknown;
    rooms: readonly { id: string }[];
  }) => {
    const params = new URLSearchParams(request.url?.split("?")[1]);
    const match = params.get("match")?.trim();
    const fail = (code: number) => {
      response.statusCode = code;
      response.end();
    };
    if (!match) {
      if (request.method !== "GET") return fail(400);
      response.end(JSON.stringify(catalog));
      return;
    }
    if (match.length > 160) return fail(400);
    const path = join(directory, createHash("sha256").update(match).digest("hex"));
    if (request.method === "PUT") {
      if (request.headers.origin !== "http://" + request.headers.host &&
          request.headers.origin !== "https://" + request.headers.host) return fail(403);
      const choice = params.get("room");
      if (!choice || (choice !== "auto" && !catalog.rooms.some((room) => room.id === choice)))
        return fail(400);
      mkdirSync(directory, { recursive: true });
      writeFileSync(path, choice);
      changed();
      response.statusCode = 204;
      response.end();
      return;
    }
    if (request.method !== "GET") return fail(405);
    const saved = existsSync(path) ? readFileSync(path, "utf8") : null;
    const matchRoom = catalog.rooms.some((room) => room.id === saved) ? saved : "auto";
    response.end(JSON.stringify({ ...catalog, matchRoom }));
  };
}
