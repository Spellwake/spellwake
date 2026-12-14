import { describe, expect, test } from "bun:test";
import { previewSnapshot } from "./preview-table";
import { newestSpectatorFrame } from "./spectator-frame";

const games = [
  { id: "first", contextId: "one" },
  { id: "next", contextId: "two" },
];
const snapshot = previewSnapshot();
const success = { status: "success", data: snapshot } as const;
const delayed = { status: "fail", data: { game: "unavailable" } } as const;

describe("spectator feed", () => {
  test("continues the previous game until the next game is authorized", async () => {
    const requests: string[] = [];
    const frame = await newestSpectatorFrame(
      games,
      true,
      async (id, _, reveal) => {
        requests.push(id + (reveal ? " shown" : " hidden"));
        return id === "next" ? delayed : success;
      },
    );
    expect(requests).toEqual(["next shown", "first shown"]);
    expect(frame).toEqual({ gameId: "first", snapshot });
    expect(
      await newestSpectatorFrame(games, false, async (_, __, reveal) => {
        expect(reveal).toBe(false);
        return success;
      }),
    ).toEqual({ gameId: "next", snapshot });
  });

  test("a stale observation is retried on the next poll rather than treated as a denial", async () => {
    await expect(
      newestSpectatorFrame(games, false, async () => ({
        status: "fail",
        data: { basis: "stale" },
      })),
    ).rejects.toThrow("refresh");
  });

  test("separates the initial delay, refusal and transport failure", async () => {
    expect(await newestSpectatorFrame(games, false, async () => delayed)).toBe(
      "waiting",
    );
    let attempts = 0;
    expect(
      await newestSpectatorFrame(games, false, async () => {
        attempts++;
        return { status: "fail", data: { session: "unauthorized" } };
      }),
    ).toBe("denied");
    expect(attempts).toBe(1);
    await expect(
      newestSpectatorFrame(games, false, async () => ({
        status: "error",
        message: "offline",
      })),
    ).rejects.toThrow("refresh");
  });
});
