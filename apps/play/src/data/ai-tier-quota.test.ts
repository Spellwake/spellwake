import { describe, expect, test } from "bun:test";
import { aiQuotaStatusSchema } from "@spellwake/application-contracts";

const UUID_1 = "11111111-1111-4111-8111-111111111111";

describe("AI tier and daily quota contracts", () => {
  test("validates finite and unlimited AI quota responses", () => {
    const free = aiQuotaStatusSchema.parse({
      accountId: UUID_1,
      tierName: "Free",
      displayUnlimited: false,
      dailyLimit: 3,
      usedToday: 1,
      remainingToday: 2,
      normalUnlimited: true,
      resetsAt: "2026-11-23T00:00:00.000000Z",
    });
    expect(free.remainingToday).toBe(2);

    const benefactor = aiQuotaStatusSchema.parse({
      accountId: UUID_1,
      tierName: "Benefactor",
      displayUnlimited: true,
      dailyLimit: null,
      usedToday: 15,
      remainingToday: null,
      normalUnlimited: true,
      resetsAt: "2026-11-23T00:00:00.000000Z",
    });
    expect(benefactor.displayUnlimited).toBe(true);
    expect(benefactor.dailyLimit).toBeNull();
    expect(benefactor.basicCooldown).toBe(false);

    const cooled = aiQuotaStatusSchema.parse({
      accountId: UUID_1,
      tierName: "Free",
      displayUnlimited: false,
      dailyLimit: 3,
      usedToday: 3,
      remainingToday: 0,
      normalUnlimited: true,
      basicCooldown: true,
      resetsAt: "2026-11-23T00:00:00.000000Z",
    });
    expect(cooled.basicCooldown).toBe(true);
  });
});
