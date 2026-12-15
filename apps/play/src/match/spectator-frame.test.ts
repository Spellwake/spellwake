import { describe, expect, test } from "bun:test";
import { previewSnapshot } from "./preview-table";
import { newestSpectatorFrame, retrySpectatorRead } from "./spectator-frame";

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

  test("only a revision race gets one immediate retry before polling resumes", async () => {
    for (const data of [{ basis: "stale" }, { cursor: "unavailable" }] as const) {
      const error: unknown = await newestSpectatorFrame(
        games, false, async () => ({ status: "fail", data }),
      ).catch((reason: unknown) => reason);
      expect(retrySpectatorRead(0, error)).toBe(true);
      expect(retrySpectatorRead(1, error)).toBe(false);
    }
    expect(retrySpectatorRead(0, new Error("offline"))).toBe(false);
    await expect(
      newestSpectatorFrame(games, false, async () => ({
        status: "fail",
        data: { basis: "stale" },
      })),
    ).rejects.toThrow("refresh");
  });

  test("a refusal with a stale or delayed marker cannot reuse an earlier frame", async () => {
    for (const marker of [{ basis: "stale" }, { game: "unavailable" }] as const) {
      let reads = 0;
      const frame = await newestSpectatorFrame(games, false, async () => {
        reads++;
        return { status: "fail", data: { ...marker, session: "unauthorized" } };
      });
      expect(frame).toBe("denied");
      expect(reads).toBe(1);
    }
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
