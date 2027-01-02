import { expect, spyOn, test } from "bun:test";
import * as T from "three";
import { petForId } from "./pets";
import { seatPets } from "./seat-pets";

test("a pet claims its tap and leaves empty table taps and drags to navigation", async () => {
  const spec = petForId("e0000007-0007-4000-8000-000000000001")!;
  const scene = new T.Group();
  const camera = new T.PerspectiveCamera(50, 1, 0.1, 100);
  camera.position.z = 10;
  camera.updateMatrixWorld();
  const canvas = Object.assign(new EventTarget(), {
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 500, height: 500 }),
  }) as unknown as HTMLCanvasElement;
  const pick = new T.Mesh(new T.SphereGeometry(1), new T.MeshBasicMaterial());
  const root = new T.Group();
  root.add(pick);
  let casts = 0;
  const load = spyOn(spec, "load").mockResolvedValue({
    create: () => ({
      root,
      pick,
      tick: () => false,
      flare: () => {
        casts++;
      },
      isFlaring: () => false,
      dispose: () => root.removeFromParent(),
    }),
    dispose: () => {},
  });
  const heard: unknown[] = [];
  const pets = seatPets(scene, canvas, camera, "", () => {}, undefined, (pet) => heard.push(pet));
  function pointer(type: string, clientX: number) {
    const event = Object.assign(new Event(type, { cancelable: true }), {
      clientX,
      clientY: 250,
      button: 0,
      isPrimary: true,
    });
    canvas.dispatchEvent(event);
    return event.defaultPrevented;
  }
  try {
    pets.sync(
      [{ seatId: "self", cx: 0, cz: 6, mw: 20, mh: 12, isViewer: true }],
      new Map([["self", spec.id]]),
    );
    await Promise.resolve();
    scene.updateMatrixWorld(true);
    pointer("pointerdown", 250);
    expect(pointer("pointerup", 250)).toBe(true);
    pointer("pointerdown", 20);
    expect(pointer("pointerup", 20)).toBe(false);
    pointer("pointerdown", 210);
    expect(pointer("pointerup", 250)).toBe(false);
    expect(casts).toBe(1);
    // Each click is reported, even while the last one is still playing.
    pointer("pointerdown", 250);
    pointer("pointerup", 250);
    const click = { seatId: "self", petId: spec.id };
    expect(heard).toEqual([click, click]);
  } finally {
    pets.dispose();
    load.mockRestore();
    pick.geometry.dispose();
    pick.material.dispose();
  }
});
