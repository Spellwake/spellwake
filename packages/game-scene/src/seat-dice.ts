import * as T from "three";
import {
  d20Landing, resolveDice3DSpec, dieLanding, type DieSides, type BuiltDice3DAssembly,
} from "./cosmetic-dice-3d";
import { contactMap, type OpeningRoll } from "./opening-roll";
import type { SeatPlaymatWorldPose } from "./seat-seals-3d";
import { buildTableDice } from "./table-dice-set";
import { dicePlacement, dieRadii, tablePieces, type TablePiece } from "./table-dice-layout";

const sidesByPiece = { d20: 20, d12: 12, d10: 10, d8: 8, d6: 6, d4: 4, coin: 2 } as const satisfies Record<TablePiece, DieSides | 2>;
const floor = 0.018;
const down = new T.Vector3(0, -1, 0);
const up = new T.Vector3(0, 1, 0);
// Use the numbered face orientations from the cosmetic renderer, including
// the tetrahedron, whose resting face is opposite a vertex.
const faces = new Map<TablePiece, readonly T.Vector3[]>(tablePieces.map(key => {
  if (key === "coin") return [key, [down, up]] as const;
  const sides = sidesByPiece[key];
  return [key, Array.from({ length: sides }, (_, i) =>
    up.clone().applyQuaternion(dieLanding(sides, i + 1).invert()))] as const;
}));
const box = new T.Box3();

/** One piece flipped by a click. The coin has two sides. */
export type TableDiceRoll = { readonly seatId: string; readonly sides: DieSides | 2 };

type Flip = {
  from: T.Quaternion;
  to: T.Quaternion;
  start: number;
  triggered?: boolean;
  axis: T.Vector3;
  angle: number;
  duration: number;
};
type Piece = {
  key: TablePiece;
  mesh: T.Group;
  shadow: T.Mesh<T.PlaneGeometry, T.MeshBasicMaterial>;
  home: T.Vector3;
  origin?: T.Vector3;
  flip?: Flip;
};
type SetOnTable = {
  assembly: BuiltDice3DAssembly;
  pieces: Piece[];
  viewer: boolean;
  style: string | undefined;
};

// Measure the actual bevels, coin rim or metal cage. Only needed at rest
// and near touchdown, where a rotating corner could go through the wood.
function support(mesh: T.Group) {
  return mesh.position.y - box.setFromObject(mesh, true).min.y + floor;
}

function shade({ mesh, shadow, key }: Piece, lift: number) {
  shadow.position.set(mesh.position.x, floor - 0.001, mesh.position.z);
  shadow.material.opacity = 0.82 / (1 + lift * 4);
  shadow.scale.setScalar(dieRadii[key] * (1 + lift * 0.36));
}

function orientation(normal: T.Vector3, yaw: number) {
  const pose = new T.Quaternion().setFromUnitVectors(normal, down);
  return pose.premultiply(new T.Quaternion().setFromAxisAngle(up, yaw));
}

// Cosmetic only. No game roll, network call or gameplay RNG is involved.
function toss(piece: Piece) {
  const { key, mesh } = piece;
  const from = mesh.quaternion.clone();
  const bottom = down.clone().applyQuaternion(from.clone().invert());
  const other = faces.get(key)!.filter(normal => normal.dot(bottom) < 0.98);
  const to = orientation(other[Math.floor(Math.random() * other.length)]!, Math.random() * 2 * Math.PI);
  const turn = to.clone().multiply(from.clone().invert());
  const axis = new T.Vector3(turn.x, turn.y, turn.z).normalize();
  const angle = 2 * Math.acos(T.MathUtils.clamp(turn.w, -1, 1)) + Math.PI * (key === "coin" ? 4 : 2);
  piece.flip = { from, to, axis, angle, start: performance.now(), duration: key === "coin" ? 490 : 430 };
}

function updateFlip(piece: Piece, flip: Flip, now: number, reduced: boolean) {
  const { mesh, home, key } = piece;
  const time = reduced ? 2 : Math.max(0, (now - flip.start) / flip.duration);
  const t = Math.min(time, 1);
  const bounce = T.MathUtils.clamp((time - 1) / 0.3, 0, 1);
  const last = T.MathUtils.clamp((time - 1.3) / 0.13, 0, 1);
  const lift = (key === "coin" ? 9.6 : 7.8) * t * (1 - t)
    + 0.62 * bounce * (1 - bounce) + 0.1 * last * (1 - last);
  const rock = t < 1 ? -0.095 * t * t : -0.095 * Math.cos(bounce * 2 * Math.PI) * (1 - bounce);
  mesh.quaternion.setFromAxisAngle(flip.axis, flip.angle * t + rock).multiply(flip.from);
  if (last === 1) {
    mesh.quaternion.copy(flip.to);
    home.y = support(mesh);
    delete piece.flip;
  }
  mesh.position.y = home.y + lift;
  if (mesh.position.y < dieRadii[key] + floor) mesh.position.y = Math.max(mesh.position.y, support(mesh));
  shade(piece, lift);
}

export function seatDice(
  parent: T.Group, canvas: HTMLCanvasElement, camera: T.Camera, dirty: () => void,
  canFlip: () => boolean,
  onMount?: (mesh: T.Group) => void,
  onRoll?: (roll: TableDiceRoll) => void,
) {
  const sets = new Map<string, SetOnTable>();
  const patch = new T.PlaneGeometry(2.86, 2.86);
  const map = contactMap();
  const group = new T.Group();
  group.name = "spellwake-seat-dice";
  parent.add(group);

  function mount(assembly: BuiltDice3DAssembly, viewer: boolean, style: string | undefined, arriving: boolean) {
    const pieces = tablePieces.map((key, index): Piece => {
      const mesh = assembly[key]!;
      const shadow = new T.Mesh(patch, new T.MeshBasicMaterial({ map, transparent: true, depthWrite: false }));
      shadow.rotation.x = -Math.PI / 2;
      const piece: Piece = { key, mesh, shadow, home: new T.Vector3() };
      if (key === "d20" && arriving) piece.origin = mesh.position.clone();
      else if (key === "d20") mesh.quaternion.copy(d20Landing(20));
      else mesh.quaternion.copy(orientation(faces.get(key)![0]!, index * 1.19));
      group.add(mesh, shadow);
      onMount?.(mesh);
      piece.home.y = support(mesh);
      return piece;
    });
    return { pieces, assembly, viewer, style };
  }

  function remove(id: string, set: SetOnTable) {
    for (const { mesh, shadow } of set.pieces) {
      group.remove(mesh, shadow);
      shadow.material.dispose();
    }
    set.assembly.dispose();
    sets.delete(id);
  }

  function sync(
    mats: readonly SeatPlaymatWorldPose[], styles: readonly {seatId: string; diceId?: string | undefined}[],
    room: string, reversed: boolean, opening?: OpeningRoll | null,
  ) {
    let changed = false;
    for (const [id, set] of sets) {
      if (opening || !mats.some(mat => mat.seatId === id)) remove(id, set);
    }
    for (const mat of mats) {
      const { seatId, isViewer } = mat;
      const style = styles.find(s => s.seatId === seatId)?.diceId;
      let set = sets.get(seatId);
      if (!set || set.style !== style) {
        if (set) remove(seatId, set);
        const arriving = opening?.takeSet(seatId);
        const spec = resolveDice3DSpec(style) ?? resolveDice3DSpec(isViewer ? "cream" : "charcoal")!;
        set = mount(arriving ?? buildTableDice(spec), isViewer, style, !!arriving);
        sets.set(seatId, set);
        const { assembly } = set;
        if (assembly.loading) {
          void assembly.ready.then(() => {
            if (sets.get(seatId)?.assembly === assembly) dirty();
          }, () => { /* The assembly reports failed textures. */ });
        }
        changed = true;
      }
      set.viewer = isViewer;
      const position = dicePlacement(room, mat, reversed, mats);
      for (const piece of set.pieces) {
        const { x, z } = position(piece.key);
        piece.home.x = x;
        piece.home.z = z;
        if (!piece.origin && !piece.flip) {
          piece.mesh.position.copy(piece.home);
          shade(piece, 0);
        }
      }
    }
    return changed;
  }

  // Lift first, carry above the arriving mats, then drop vertically into
  // the gap between the other dice. The D20 keeps its face and scale.
  function arrive(progress: number) {
    const travel = T.MathUtils.smoothstep(progress, 0.08, 0.72);
    for (const set of sets.values()) {
      const die = set.pieces[0]!;
      if (!die.origin) continue;
      const lift = 2.65 * T.MathUtils.smoothstep(progress, 0, 0.2)
        * (1 - T.MathUtils.smoothstep(progress, 0.72, 0.93));
      die.mesh.position.lerpVectors(die.origin, die.home, travel);
      die.mesh.position.y += lift;
      shade(die, lift);
      if (progress >= 1) delete die.origin;
    }
  }

  let press: { id: number; x: number; y: number; seatId: string; piece: Piece } | undefined;
  const ray = new T.Raycaster();
  const point = new T.Vector2();
  const sphere = new T.Sphere();
  function hit(event: PointerEvent) {
    if (!canFlip()) return;
    const rect = canvas.getBoundingClientRect();
    point.set((event.clientX - rect.left) * 2 / rect.width - 1, 1 - (event.clientY - rect.top) * 2 / rect.height);
    ray.setFromCamera(point, camera);
    for (const [seatId, set] of sets) {
      if (!set.viewer || set.assembly.loading) continue;
      for (const piece of set.pieces) {
        if (piece.flip || piece.origin) continue;
        sphere.set(piece.mesh.position, dieRadii[piece.key]);
        if (ray.ray.intersectsSphere(sphere) && ray.intersectObject(piece.mesh, true).length) return { seatId, piece };
      }
    }
    return undefined;
  }
  function move(event: PointerEvent) {
    if (press && Math.hypot(press.x - event.clientX, press.y - event.clientY) > 5) press = undefined;
    if (event.pointerType !== "touch") canvas.style.cursor = hit(event) ? "pointer" : "";
  }
  function start(event: PointerEvent) {
    if (!event.isPrimary || event.button !== 0) return;
    const target = hit(event);
    press = target ? { id: event.pointerId, x: event.clientX, y: event.clientY, ...target } : undefined;
  }
  function end(event: PointerEvent) {
    const start = press;
    press = undefined;
    if (!start || start.id !== event.pointerId || start.piece !== hit(event)?.piece) return;
    // Claim this tap before the overview reads the same release as a seat change.
    event.preventDefault();
    toss(start.piece);
    dirty();
    onRoll?.({ seatId: start.seatId, sides: sidesByPiece[start.piece.key] });
  }
  function cancel() { press = undefined; }
  canvas.addEventListener("pointermove", move);
  canvas.addEventListener("pointerdown", start);
  canvas.addEventListener("pointerup", end);
  canvas.addEventListener("pointercancel", cancel);

  function update(now: number, reduced: boolean) {
    let moved = false;
    for (const set of sets.values()) {
      for (const piece of set.pieces) {
        if (!piece.flip) continue;
        if (!piece.flip.triggered && !reduced) {
          set.assembly.shake(sidesByPiece[piece.key]);
          piece.flip.triggered = true;
        }
        updateFlip(piece, piece.flip, now, reduced);
        moved = true;
      }
      if (set.assembly.animate(reduced ? 0 : now / 1000, set.assembly.d20.quaternion) && !reduced) moved = true;
    }
    return moved;
  }
  function dispose() {
    canvas.removeEventListener("pointermove", move);
    canvas.removeEventListener("pointerdown", start);
    canvas.removeEventListener("pointerup", end);
    canvas.removeEventListener("pointercancel", cancel);
    for (const [id, set] of sets) remove(id, set);
    group.removeFromParent();
    patch.dispose();
    map.dispose();
  }
  return { sync, arrive, update, dispose };
}
