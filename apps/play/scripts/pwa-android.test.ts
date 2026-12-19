import { expect, test } from "bun:test";
import {
  interruptedAndroidAsset,
  waitForAndroidNetwork,
} from "./pwa-android.ts";

const advance = async () => {};

test("Android startup needs five stable seconds after the last network change", async () => {
  let probes = 0;
  await waitForAndroidNetwork(async () => ++probes !== 5, advance);
  expect(probes).toBe(11);
});

test("persistent offline, HTTP errors and unexpected failures stay fatal", async () => {
  await expect(
    waitForAndroidNetwork(async () => false, advance),
  ).rejects.toThrow("stable online");
  let attempts = 0;
  await expect(
    waitForAndroidNetwork(async () => {
      attempts++;
      throw Error("HTTP 404");
    }, advance),
  ).rejects.toThrow("HTTP 404");
  expect(attempts).toBe(1);
});

test("only a Chrome network change on a local launch asset can repeat the initial navigation", () => {
  const origin = "http://127.0.0.1:7654/";
  const asset = origin + "assets/entry.js";
  const changed = "net::ERR_NETWORK_CHANGED";
  expect(interruptedAndroidAsset(origin, asset, "script", changed)).toBe(true);
  expect(
    interruptedAndroidAsset(origin, asset, "script", "net::ERR_FAILED"),
  ).toBe(false);
  expect(interruptedAndroidAsset(origin, asset, "fetch", changed)).toBe(false);
  expect(
    interruptedAndroidAsset(origin, "https://example.org/a", "script", changed),
  ).toBe(false);
});
