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
      isStarted: () => calls === 3,
      sleep: async (ms) => {
        delays.push(ms);
      },
      log: (message) => {
        logs.push(message);
      },
    },
  );

  expect(calls).toBe(3);
  expect(delays).toHaveLength(60);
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
      isStarted: () => settled,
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
        isStarted: () => false,
        sleep: async () => {},
        log: () => {},
      },
    ),
  ).rejects.toThrow("Simulator device failed to open URL");

  expect(calls).toBe(2);
});

test("a successful openurl with no browser request is retried", async () => {
  let calls = 0;
  await openSimulatorUrlWithRetry(
    async () => {
      calls++;
    },
    {
      isStarted: () => calls === 2,
      sleep: async () => {},
      log: () => {},
    },
  );
  expect(calls).toBe(2);
});

test("a late browser request after a timeout prevents a second navigation", async () => {
  let calls = 0;
  let started = false;
  await openSimulatorUrlWithRetry(
    async () => {
      calls++;
      throw Error("Operation timed out");
    },
    {
      isStarted: () => started,
      sleep: async () => {
        started = true;
      },
    },
  );
  expect(calls).toBe(1);
});

test("successful commands alone cannot pass the Safari probe", async () => {
  await expect(
    openSimulatorUrlWithRetry(async () => {}, {
      isStarted: () => false,
      sleep: async () => {},
      log: () => {},
    }),
  ).rejects.toThrow("Safari did not request the probe URL");
});
