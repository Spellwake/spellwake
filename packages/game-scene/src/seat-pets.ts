import * as T from "three";
import type { SeatPlaymatWorldPose } from "./seat-seals-3d";
import { WICK_ID, createWick, loadWick, wickVolume } from "./wick";

/** One shared volume per table. Only current, server-resolved seats get an instance. */
export function seatPets(
  scene: T.Scene,
  canvas: HTMLCanvasElement,
  camera: T.PerspectiveCamera,
  base: string,
  dirty: () => void,
) {
  const pets = new Map<string, ReturnType<typeof createWick>>();
  let volume: T.Data3DTexture | undefined;
  let loading = false;
  let dead = false;
  let pending: readonly SeatPlaymatWorldPose[] = [];
  let wake: ReturnType<typeof setTimeout> | undefined;
  function place() {
    if (!volume) return;
    for (const mat of pending) {
      let pet = pets.get(mat.seatId);
      if (!pet) {
        pet = createWick(volume, true);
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
    pending = mats.filter((m) => ids?.get(m.seatId) === WICK_ID);
    for (const [seat, pet] of pets) {
      if (!pending.some((m) => m.seatId === seat)) {
        pet.dispose();
        pets.delete(seat);
      }
    }
    if (!pending.length) return;
    if (volume) {
      place();
      return;
    }
    if (loading) return;
    loading = true;
    void loadWick(base)
      .then((bytes) => {
        if (dead) return;
        volume = wickVolume(bytes);
        place();
        dirty();
      })
      .catch(() => {
        loading = false;
      });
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
      // A near-overhead camera must still see a rising flame and the two glints.
      pet.root.quaternion.copy(camera.quaternion);
      pet.root.rotateX(0.24);
      active = pet.tick(now, reduced, 0, 0, offset) || active;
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
    volume?.dispose();
  }
  return { sync, update, dispose };
}
