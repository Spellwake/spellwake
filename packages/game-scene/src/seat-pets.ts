import * as T from "three";
import { MAT_DEPTH } from "./table-dimensions";
import { seatLanes, type SeatPlaymatWorldPose } from "./seat-seals-3d";
import { petForId, type PetSpec, type SeatPet } from "./pets";

export type TablePetInteraction = { readonly seatId: string; readonly petId: string };

/** Share geometry and texture memory across matching seats, with independent poses. */
export function seatPets(
  scene: T.Object3D,
  canvas: HTMLCanvasElement,
  camera: T.PerspectiveCamera,
  base: string,
  dirty: () => void,
  onMount?: (root: T.Object3D) => void,
  onInteract?: (pet: TablePetInteraction) => void,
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
        onMount?.(pet.root);
        scene.add(pet.root);
        pets.set(mat.seatId, pet);
      }
      pet.root.scale.setScalar(spec.table.scale * mat.mh / MAT_DEPTH);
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
    for (const [seatId, pet] of pets) {
      if (pet.pick === nearest.object) {
        // Claim this tap before the overview handles the same release as a seat change.
        event.preventDefault();
        const now = performance.now() / 1000;
        if (pet.isFlaring(now)) break;
        pet.flare(now);
        if (wake !== undefined) {
          clearTimeout(wake);
          wake = undefined;
        }
        dirty();
        onInteract?.({ seatId, petId: pet.spec.id });
        break;
      }
    }
  }
  canvas.addEventListener("pointerdown", down);
  canvas.addEventListener("pointerup", up);
  function update(now: number, reduced: boolean) {
    let active = false;
    let flaring = false;
    let offset = 0;
    const pitch = T.MathUtils.clamp(Math.PI / 2 + camera.rotation.x, 0, Math.PI / 2);
    for (const [seat, pet] of pets) {
      const { mat } = pending.get(seat)!;
      const { petX, petZ } = seatLanes(mat, pitch);
      const { yaw, turn, heel } = pet.spec.table;
      const lean = Math.max(0, Math.PI / 2 - pitch - 0.48);
      pet.root.position.set(petX, 0.09 + heel * pet.root.scale.x * Math.sin(lean), petZ);
      // Keep the models upright in perspective. In overhead views tip them
      // toward the lens so the face remains visible, with both rows looking in.
      pet.root.rotation.set(-lean, yaw - Math.sign(mat.cz) * turn, 0, "XYZ");
      active = pet.tick(now, reduced, offset) || active;
      if (pet.isFlaring(now)) flaring = true;
      offset += 1.73;
    }
    if (active) {
      // Follow the display through the few seconds of a click, so fast beats
      // like a chomp land on time. Idle breathes at 20 Hz. The wait restarts on
      // every frame, so a table that is already drawing never pays for extra ones.
      clearTimeout(wake);
      wake = setTimeout(
        () => {
          wake = undefined;
          if (!dead && pets.size) dirty();
        },
        flaring ? 1000 / 90 : 1000 / 20,
      );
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
