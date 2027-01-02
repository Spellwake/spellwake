import { expect, test } from "bun:test";
import { BootReads, waitForStart } from "./boot-reads";

test("reconnect spreads owner reads without delaying authority or gameplay", () => {
  let now = 0;
  const reads = new BootReads(
    () => now,
    () => 0.5,
  );
  expect(reads.reserve("/v1/session")).toBeNull();
  expect(reads.reserve("/v1/events/one")).toBeNull();
  const paths = [
    "account",
    "decks",
    "inventory",
    "ranks",
    "cosmetics",
    "events",
    "social/status",
  ];
  expect(
    paths.map((path) => reads.reserve("/v1/" + path + "?limit=50")),
  ).toEqual([0, 110, 220, 330, 440, 550, 660]);
  now = 1_000;
  reads.complete(false);
  expect(reads.reserve("/v1/events")).toBe(750);
  reads.complete(false);
  expect(reads.reserve("/v1/decks")).toBe(1_500);
  now = 3_000;
  reads.complete(true);
  expect(reads.reserve("/v1/account")).toBe(0);
});

test("sign-out cancels a queued read before transport", async () => {
  const controller = new AbortController();
  const waiting = waitForStart(30_000, controller.signal);
  controller.abort();
  await expect(waiting).rejects.toThrow();
});

test("slow responses cap boot concurrency and skip cancelled waiters", async () => {
  const reads = new BootReads();
  const signal = new AbortController().signal;
  const releases = await Promise.all([
    reads.acquire(signal),
    reads.acquire(signal),
    reads.acquire(signal),
  ]);
  const cancel = new AbortController();
  const dropped = reads.acquire(cancel.signal);
  let started = false;
  const next = reads.acquire(signal).then((release) => {
    started = true;
    release();
  });
  cancel.abort();
  await expect(dropped).rejects.toThrow();
  expect(started).toBe(false);
  releases[0]();
  await next;
  expect(started).toBe(true);
  releases[1]();
  releases[2]();
});
