import { expect, test } from "bun:test";
import { playmatDataMaps } from "./playmat-data-maps";

test("seats share one decoded map and upload until the last playmat leaves", async () => {
  let uploads = 0;
  let closed = 0;
  const acquire = playmatDataMaps(
    { initTexture() { uploads++; } },
    16,
    async () => ({ width: 2048, height: 1280, close() { closed++; } }),
  );
  const first = acquire("normal");
  const second = acquire("normal");
  expect(first.texture).toBe(second.texture);
  first.release();
  first.release();
  await second.ready;
  expect(uploads).toBe(1);
  expect(second.texture.anisotropy).toBe(8);
  expect(closed).toBe(0);
  second.release();
  expect(closed).toBe(1);
  const replacement = acquire("normal");
  expect(replacement.texture).not.toBe(first.texture);
  await replacement.ready;
  replacement.release();
  expect(uploads).toBe(2);
  expect(closed).toBe(2);
});

test("a decode finishing after table disposal closes without touching WebGL", async () => {
  let uploads = 0;
  let closed = 0;
  const acquire = playmatDataMaps(
    { initTexture() { uploads++; } },
    4,
    async (_url, signal) => {
      await Promise.resolve();
      expect(signal.aborted).toBe(true);
      return { width: 2048, height: 1280, close() { closed++; } };
    },
  );
  const lease = acquire("orm");
  lease.release();
  await lease.ready;
  expect(uploads).toBe(0);
  expect(closed).toBe(1);
});
