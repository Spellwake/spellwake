import { expect, test } from "bun:test";
import { openSimulatorUrlWithRetry } from "./pwa-safari.ts";

test("openSimulatorUrlWithRetry retries transient openurl timeouts until success", async () => {
  let calls = 0;
  const delays: number[] = [];
  const logs: string[] = [];

  await openSimulatorUrlWithRetry(
    async () => {
      calls += 1;
      if (calls < 3) {
        throw new Error("NSPOSIXErrorDomain code=60 Operation timed out");
      }
    },
    {
      attempts: 3,
      delayMs: 25,
      sleep: async (ms) => {
        delays.push(ms);
      },
      log: (message) => {
        logs.push(message);
      },
    },
  );

  expect(calls).toBe(3);
  expect(delays).toEqual([25, 25]);
  expect(logs).toHaveLength(2);
});

test("openSimulatorUrlWithRetry stops immediately once the Safari probe settles", async () => {
  let calls = 0;
  let settled = false;

  await openSimulatorUrlWithRetry(
    async () => {
      calls += 1;
      settled = true;
      throw new Error("Operation timed out after probe posted");
    },
    {
      attempts: 3,
      delayMs: 25,
      isSettled: () => settled,
      sleep: async () => {
        throw new Error("should not sleep once settled");
      },
      log: () => {
        throw new Error("should not log once settled");
      },
    },
  );

  expect(calls).toBe(1);
});

test("openSimulatorUrlWithRetry rethrows after exhausting attempts", async () => {
  let calls = 0;

  await expect(
    openSimulatorUrlWithRetry(
      async () => {
        calls += 1;
        throw new Error("Simulator device failed to open URL");
      },
      {
        attempts: 2,
        delayMs: 10,
        sleep: async () => {},
        log: () => {},
      },
    ),
  ).rejects.toThrow("Simulator device failed to open URL");

  expect(calls).toBe(2);
});
