import { expect, test } from "bun:test";
import {
  deriveLocalPresenceStatus,
  PRESENCE_IDLE_AWAY_MS,
} from "./social-presence";

test("deriveLocalPresenceStatus marks visible active sessions online and hidden or idle sessions away", () => {
  const now = 1_000_000;
  expect(
    deriveLocalPresenceStatus({
      isHidden: false,
      lastActivityAt: now - 10_000,
      now,
    }),
  ).toBe("online");
  expect(
    deriveLocalPresenceStatus({
      isHidden: true,
      lastActivityAt: now,
      now,
    }),
  ).toBe("away");
  expect(
    deriveLocalPresenceStatus({
      isHidden: false,
      lastActivityAt: now - PRESENCE_IDLE_AWAY_MS,
      now,
    }),
  ).toBe("away");
  expect(
    deriveLocalPresenceStatus({
      isHidden: false,
      lastActivityAt: now - PRESENCE_IDLE_AWAY_MS + 1,
      now,
    }),
  ).toBe("online");
});
