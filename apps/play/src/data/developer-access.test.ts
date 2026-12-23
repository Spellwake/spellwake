import { expect, test } from "bun:test";
import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { createStore } from "jotai";
import { developerAccessOptions, developerScope, revokeDeveloperAccess } from "../match/developer-access";
import { DEFAULT_DEV_SCENE_OPTIONS, DEFAULT_PREFERENCES, developerScene, readPreferences } from "../match/table-panels";

const live = {
  development: true, pageOrigin: "http://127.0.0.1:6204", apiOrigin: "http://localhost:6205",
  accountId: "owner", sessionId: "session", gameId: "game", contextId: "player",
  viewerSeatId: "seat", connection: 1, live: true, active: true,
};
const first = developerScope(live)!;

test("only a live local development seat may probe, including IPv6 loopback", () => {
  expect(first).toBeTruthy();
  expect(developerScope({ ...live, apiOrigin: "http://[::1]:6205" })).toBeTruthy();
  for (const denied of [
    { development: false }, { live: false }, { active: false },
    { apiOrigin: "https://localhost.invalid" }, { pageOrigin: "http://192.168.0.1" },
    { apiOrigin: "file://localhost" }, { pageOrigin: "invalid" },
  ]) {
    const scope = developerScope({ ...live, ...denied });
    expect(scope).toBeNull();
    expect(developerAccessOptions(scope, async () => true).enabled).toBe(false);
  }
  for (const key of ["accountId", "sessionId", "gameId", "contextId", "viewerSeatId"] as const) {
    expect(developerScope({ ...live, [key]: "other" })).not.toBe(first);
  }
});

test("a live reconnect rechecks both a previous allowance and a previous denial", async () => {
  for (const initial of [true, false]) {
    const client = new QueryClient();
    let allowed = initial;
    let calls = 0;
    const check = async () => { calls++; return allowed; };
    const observer = new QueryObserver(client, developerAccessOptions(first, check));
    const stop = observer.subscribe(() => {});
    try {
      await observer.refetch();
      expect(observer.getCurrentResult().data).toBe(initial);
      allowed = !initial;
      const next = developerScope({ ...live, connection: 2 });
      observer.setOptions(developerAccessOptions(next, check));
      expect(observer.getCurrentResult().data).toBeUndefined();
      await observer.refetch();
      expect(observer.getCurrentResult().data).toBe(!initial);
      expect(calls).toBe(2);
      revokeDeveloperAccess(client, first);
      expect(observer.getCurrentResult().data).toBe(!initial);
    } finally {
      stop();
      client.clear();
    }
  }
});

test("revocation wins over a late successful probe and a failed read closes access", async () => {
  const client = new QueryClient();
  const options = developerAccessOptions(first, async () => true);
  try {
    expect(await client.fetchQuery(options)).toBe(true);
    let finish!: (allowed: boolean) => void;
    const pending = client.fetchQuery(developerAccessOptions(first,
      () => new Promise<boolean>(resolve => { finish = resolve; }))).catch(() => null);
    revokeDeveloperAccess(client, first);
    finish(true);
    await pending;
    expect(client.getQueryData(options.queryKey)).toBe(false);
    expect(await client.fetchQuery(options)).toBe(true);
    expect(await client.fetchQuery(developerAccessOptions(first,
      async () => { throw new Error("Disconnected"); }))).toBe(false);
  } finally {
    client.clear();
  }
});

test("scene overrides do not follow viewers or survive loss of permission", () => {
  const store = createStore();
  const scene = developerScene(first)!;
  store.set(scene, { freeLook: true, showPerfHud: true, cameraAngle: "classic", graphicsQuality: "potato" });
  expect(developerScene(undefined)).toBeNull();
  expect(store.get(developerScene("another")!)).toEqual(DEFAULT_DEV_SCENE_OPTIONS);
  expect(store.get(developerScene(first)!)).toEqual(DEFAULT_DEV_SCENE_OPTIONS);
  expect(readPreferences({ master: 56, cameraAngle: "classic", graphicsQuality: "potato" }))
    .toEqual({ ...DEFAULT_PREFERENCES, master: 56 });
});
