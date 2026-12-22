import { describe, expect, test } from "bun:test";
import { SceneVfxManager, type BoardWipeVariant } from "./vfx";

function advanceUntilSettled(
  mgr: { readonly hasActive: boolean; step(dt: number): void },
  maxSeconds = 4,
  dt = 0.05,
): number {
  let elapsed = 0;
  while (mgr.hasActive && elapsed < maxSeconds) {
    mgr.step(dt);
    elapsed += dt;
  }
  return elapsed;
}


describe("SceneVfxManager", () => {
  test("card-destroy, card-exile, and card-bounce spawn restrained tabletop blooms and settle cleanly", () => {
    const vfx = new SceneVfxManager();
    expect(vfx.hasActive).toBe(false);

    expect(vfx.trigger({ kind: "card-destroy", at: { x: 2, z: -1 }, impactTier: "heavy" })).toBe(true);
    expect(vfx.trigger({ kind: "card-exile", at: { x: -3, z: 1.5 } })).toBe(true);
    expect(vfx.trigger({ kind: "card-bounce", at: { x: 0, z: 2 } })).toBe(true);
    expect(vfx.hasActive).toBe(true);

    advanceUntilSettled(vfx);
    expect(vfx.hasActive).toBe(false);
    expect(vfx.group.children.length).toBe(0);
    vfx.dispose();
  });

  test("counterspell, spell-cast, combat-strike, and life-gain animate and recycle cleanly", () => {
    const vfx = new SceneVfxManager();
    expect(vfx.trigger({ kind: "counterspell", at: { x: 0, z: 0 } })).toBe(true);
    expect(vfx.trigger({ kind: "spell-cast", from: { x: 0, z: 5 }, to: { x: 0, z: -3 } })).toBe(true);
    expect(vfx.trigger({ kind: "combat-strike", from: { x: -2, z: 3 }, to: { x: -2, z: -3 }, amount: 5 })).toBe(true);
    expect(vfx.trigger({ kind: "life-gain", at: { x: -4, z: 4 }, amount: 5 })).toBe(true);
    expect(vfx.hasActive).toBe(true);

    advanceUntilSettled(vfx);
    expect(vfx.hasActive).toBe(false);
    expect(vfx.group.children.length).toBe(0);
    vfx.dispose();
  });

  test.each<BoardWipeVariant>(["destroy", "exile", "bounce"])(
    "board-wipe (%s) sweeps cleanly across the tabletop and settles",
    (variant) => {
      const vfx = new SceneVfxManager();
      expect(
        vfx.trigger({
          kind: "board-wipe",
          variant,
          epicenter: { x: 0, z: 0 },
          targets: [{ x: -2, z: -2 }, { x: 2, z: 2 }],
        }),
      ).toBe(true);
      expect(vfx.hasActive).toBe(true);

      const settledIn = advanceUntilSettled(vfx, 4);
      expect(settledIn).toBeGreaterThan(0.35);
      expect(vfx.hasActive).toBe(false);
      expect(vfx.group.children.length).toBe(0);
      vfx.dispose();
    },
  );

  test("delayed effects stay hidden until their delay elapses", () => {
    const vfx = new SceneVfxManager();
    expect(
      vfx.trigger({
        kind: "combat-strike",
        from: { x: 0, z: 3 },
        to: { x: 0, z: -3 },
        amount: 6,
        delay: 0.25,
      }),
    ).toBe(true);

    vfx.step(0.1);
    expect(vfx.hasActive).toBe(true);
    expect(vfx.group.children.every((child) => child.visible === false)).toBe(true);

    vfx.step(0.2);
    expect(vfx.group.children.some((child) => child.visible === true)).toBe(true);
    advanceUntilSettled(vfx);
    expect(vfx.hasActive).toBe(false);
    vfx.dispose();
  });

  test("a strike impact lights the seam briefly and throws motes along the contact edge", () => {
    const vfx = new SceneVfxManager();
    const lights = vfx.lights.children as import("three").PointLight[];
    expect(lights.length).toBeGreaterThan(0);
    // Lights stay mounted, dark, so a hit never relinks the scene's shaders.
    expect(lights.every((light) => light.intensity === 0 && light.visible)).toBe(true);

    expect(
      vfx.impact({
        at: { x: 1, y: 0.25, z: -2 },
        dir: { x: 0, z: -1 },
        span: 2,
        flash: 1,
        sparks: 14,
        delay: 0.1,
      }),
    ).toBe(true);
    vfx.step(0.05);
    expect(lights.every((light) => light.intensity === 0)).toBe(true);
    vfx.step(0.06);
    const lit = lights.find((light) => light.intensity > 0)!;
    expect(lit).toBeDefined();
    expect(lit.position.y).toBeGreaterThan(0.25);

    // Motes travel sideways along the seam (x here), not in a ring or upward fountain.
    vfx.step(0.08);
    const sparks = vfx.group.children.find((child) => child.visible) as import("three").Points;
    const pos = sparks.geometry.getAttribute("position");
    let sideways = 0;
    let forward = 0;
    for (let i = 0; i < sparks.geometry.drawRange.count; i++) {
      sideways += Math.abs(pos.getX(i) - 1);
      forward += Math.abs(pos.getZ(i) + 2);
    }
    expect(sideways).toBeGreaterThan(forward);

    advanceUntilSettled(vfx);
    expect(vfx.hasActive).toBe(false);
    expect(vfx.group.children.length).toBe(0);
    expect(lights.every((light) => light.intensity === 0)).toBe(true);
    vfx.dispose();
  });

  test("reducedMotion and disabled graphics suppress triggers and clear active effects", () => {
    const vfx = new SceneVfxManager();
    expect(vfx.trigger({ kind: "card-destroy", at: { x: 0, z: 0 } })).toBe(true);
    expect(vfx.hasActive).toBe(true);

    vfx.configure({ enabled: true, reducedMotion: true });
    expect(vfx.hasActive).toBe(false);
    expect(vfx.trigger({ kind: "board-wipe", variant: "destroy", epicenter: { x: 0, z: 0 }, targets: [] })).toBe(false);

    vfx.configure({ enabled: false, reducedMotion: false });
    expect(vfx.trigger({ kind: "card-exile", at: { x: 0, z: 0 } })).toBe(false);
    vfx.dispose();
  });

  test("fastMode shortens effect duration", () => {
    const normal = new SceneVfxManager();
    normal.trigger({ kind: "damage-hit", at: { x: 0, z: 0 }, amount: 6 });
    const normalTime = advanceUntilSettled(normal, 4, 0.02);

    const fast = new SceneVfxManager();
    fast.configure({ enabled: true, reducedMotion: false, fastMode: true });
    fast.trigger({ kind: "damage-hit", at: { x: 0, z: 0 }, amount: 6 });
    const fastTime = advanceUntilSettled(fast, 4, 0.02);

    expect(fastTime).toBeLessThan(normalTime * 0.7);
    normal.dispose();
    fast.dispose();
  });
});
