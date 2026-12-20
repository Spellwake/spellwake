import { expect, test } from "bun:test";
import { playerActionSchema } from "./player-actions.ts";
import { playerObjectSchema } from "./player-views.ts";

test("all native face-down kinds can be observed but only morph and disguise can be cast", () => {
  const seat = "00000000-0000-0000-0000-000000000001";
  const concealed = {
    handle: "o1", zone: "battlefield", ownerSeatId: seat, controllerSeatId: seat,
    identity: { kind: "concealed" }, publicProperties: null, tapped: false,
    counters: [], abilities: [], damageMarked: "0", attachedTo: null, faceDownOrder: "2",
  };
  for (const appearance of ["morph", "disguise", "manifest", "cloak", "forest"]) {
    expect(playerObjectSchema.parse({ ...concealed, faceDown: appearance }).faceDown).toBe(appearance);
    expect(playerActionSchema.safeParse({
      kind: "cast-face-down", source: "o1", payment: null, appearance,
    }).success).toBe(appearance === "morph" || appearance === "disguise");
  }
  expect(playerObjectSchema.safeParse({ ...concealed, faceDown: "unknown" }).success).toBe(false);
});
