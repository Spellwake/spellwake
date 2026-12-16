import { expect, test } from "bun:test";
import { keepTableAwake } from "./screen-wake";

function fakeScreen() {
  const page = Object.assign(new EventTarget(), { visibilityState: "visible" });
  const locks: { released: boolean }[] = [];
  const service = {
    async request(type: string) {
      expect(type).toBe("screen");
      const lock = {
        released: false,
        async release() {
          this.released = true;
        },
      };
      locks.push(lock);
      return lock;
    },
  };
  const stop = keepTableAwake(service as WakeLock, page as Document);
  const show = (visible: boolean) => {
    page.visibilityState = visible ? "visible" : "hidden";
    page.dispatchEvent(new Event("visibilitychange"));
  };
  return { locks, show, stop };
}

test("a visible table holds one screen lock and releases it on hide and exit", async () => {
  const { locks, show, stop } = fakeScreen();
  await Promise.resolve();
  show(true);
  expect(locks.length).toBe(1);
  show(false);
  expect(locks[0]?.released).toBe(true);
  show(true);
  await Promise.resolve();
  expect(locks[1]?.released).toBe(false);
  stop();
  expect(locks[1]?.released).toBe(true);
  show(true);
  expect(locks.length).toBe(2);
});

test("a grant arriving after the table closes is released", async () => {
  const { locks, stop } = fakeScreen();
  stop();
  await Promise.resolve();
  expect(locks[0]?.released).toBe(true);
});
