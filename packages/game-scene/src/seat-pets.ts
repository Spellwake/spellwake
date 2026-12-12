import * as T from "three";
import type { SeatPlaymatWorldPose } from "./seat-seals-3d";
import { petForId, type PetSpec, type SeatPet } from "./pets";

/** Share geometry and texture memory across matching seats, with independent poses. */
export function seatPets(
  scene: T.Scene,
  canvas: HTMLCanvasElement,
  camera: T.PerspectiveCamera,
  base: string,
  dirty: () => void,
) {
  const pets = new Map<string, SeatPet & { spec: PetSpec }>();
  const resources = new Map<PetSpec, Awaited<ReturnType<PetSpec["load"]>>>();
  const loading = new Set<PetSpec>();
  const pending = new Map<
    string,
    { mat: SeatPlaymatWorldPose; spec: PetSpec }
  >();
  let dead = false;
  let wake: ReturnType<typeof setTimeout> | undefined;

  function place(spec: PetSpec) {
    const shared = resources.get(spec);
    if (!shared) return;
    for (const { mat, spec: wanted } of pending.values()) {
      if (wanted !== spec) continue;
      let pet = pets.get(mat.seatId);
      if (!pet) {
        pet = { spec, ...shared.create() };
        scene.add(pet.root);
        pets.set(mat.seatId, pet);
      }
      const scale = T.MathUtils.clamp(mat.mh * 0.071, 0.5, 1.05);
      pet.root.scale.setScalar(scale);
      // The right-hand corner is clear of the portrait seal, hand and dice.
      const sign = mat.cz < 0 ? -1 : 1;
      pet.root.position.set(
        mat.cx + mat.mw * 0.5 - 1.8 * scale,
        0.06 + 0.38 * scale,
        mat.cz + sign * (mat.mh * 0.5 - (sign < 0 ? 2.86 : 1.73) * scale),
      );
    }
  }
  function sync(
    mats: readonly SeatPlaymatWorldPose[],
    ids?: ReadonlyMap<string, string>,
  ) {
    pending.clear();
    const needed = new Set<PetSpec>();
    for (const mat of mats) {
      const spec = petForId(ids?.get(mat.seatId));
      if (!spec) continue;
      pending.set(mat.seatId, { mat, spec });
      needed.add(spec);
    }
    for (const [seat, pet] of pets) {
      if (pending.get(seat)?.spec !== pet.spec) {
        pet.dispose();
        pets.delete(seat);
      }
    }
    for (const [spec, shared] of resources) {
      if (!needed.has(spec)) {
        shared.dispose();
        resources.delete(spec);
      }
    }
    for (const spec of needed) {
      if (resources.has(spec)) {
        place(spec);
      } else if (!loading.has(spec)) {
        loading.add(spec);
        void spec.load(base).then(
          (shared) => {
            loading.delete(spec);
            if (
              dead ||
              !Array.from(pending.values()).some((p) => p.spec === spec)
            ) {
              shared.dispose();
              return;
            }
            resources.set(spec, shared);
            place(spec);
            dirty();
          },
          () => loading.delete(spec),
        );
      }
    }
  }
  const ray = new T.Raycaster();
  const point = new T.Vector2();
  let press: { x: number; y: number } | undefined;
  function down(event: PointerEvent) {
    press =
      event.isPrimary && event.button === 0
        ? { x: event.clientX, y: event.clientY }
        : undefined;
  }
  function up(event: PointerEvent) {
    const start = press;
    press = undefined;
    if (
      !pets.size ||
      !start ||
      !event.isPrimary ||
      Math.hypot(start.x - event.clientX, start.y - event.clientY) > 5
    )
      return;
    const rect = canvas.getBoundingClientRect();
    point.set(
      ((event.clientX - rect.left) * 2) / rect.width - 1,
      1 - ((event.clientY - rect.top) * 2) / rect.height,
    );
    ray.setFromCamera(point, camera);
    const [nearest] = ray.intersectObjects(
      Array.from(pets.values(), (pet) => pet.pick),
      false,
    );
    if (!nearest) return;
    for (const pet of pets.values()) {
      if (pet.pick === nearest.object) {
        pet.flare(performance.now() / 1000);
        dirty();
        break;
      }
    }
  }
  canvas.addEventListener("pointerdown", down);
  canvas.addEventListener("pointerup", up);
  function update(now: number, reduced: boolean) {
    let active = false;
    let offset = 0;
    for (const pet of pets.values()) {
      // A near-overhead camera must still see the pet silhouette.
      pet.root.quaternion.copy(camera.quaternion);
      pet.root.rotateX(0.24);
      active = pet.tick(now, reduced, offset) || active;
      offset += 1.73;
    }
    if (active && wake === undefined) {
      wake = setTimeout(() => {
        wake = undefined;
        if (!dead && pets.size) dirty();
      }, 1000 / 30);
    }
  }
  function dispose() {
    dead = true;
    clearTimeout(wake);
    canvas.removeEventListener("pointerdown", down);
    canvas.removeEventListener("pointerup", up);
    for (const pet of pets.values()) pet.dispose();
    pets.clear();
    for (const shared of resources.values()) shared.dispose();
    resources.clear();
    pending.clear();
  }
  return { sync, update, dispose };
}
