import * as THREE from "three";
import type { Model3DSubject } from "@spellwake/stage-3d";
import {
  d20Landing,
  dieLanding,
  type CosmeticDice3DSpec,
  type DieSides,
} from "./cosmetic-dice-3d";
import { contactMap } from "./opening-roll";
import {
  dieRadii,
  tablePieces,
  type TablePiece,
} from "./table-dice-layout";
import { buildTableDice } from "./table-dice-set";

export type DicePreviewPiece = TablePiece;

export type DicePreviewInput = {
  dragX: number;
  dragY: number;
  /** Click-to-roll request; null coordinates roll the D20 (keyboard trigger). */
  rollRequest: {
    seq: number;
    ndcX: number | null;
    ndcY: number | null;
  } | null;
  /** Current pointer position in NDC (`[-1, 1]`) for hover cursor feedback. */
  hoverNdc: { x: number; y: number } | null;
  onToss?: (piece: TablePiece, contact: number, settle: number) => void;
  onHoverChange?: (piece: TablePiece | null) => void;
};

const SIDES_BY_PIECE = {
  d20: 20,
  d12: 12,
  d10: 10,
  d8: 8,
  d6: 6,
  d4: 4,
  coin: 2,
} as const satisfies Record<TablePiece, DieSides | 2>;

// Same cohesive resting cluster used on the live match tabletop, centered cleanly.
const PREVIEW_CLUSTER: Readonly<Record<TablePiece, readonly [number, number]>> = {
  d20: [0, 0],
  d12: [-1.18, 0.14],
  d10: [-0.82, -1.16],
  d8: [0.46, -1.2],
  d6: [1.18, 0.02],
  d4: [-0.52, 1.08],
  coin: [0.64, 1.08],
};

const RESTING_YAW: Readonly<Record<TablePiece, number>> = {
  d20: -0.1,
  d12: 0.22,
  d10: -0.28,
  d8: 0.16,
  d6: -0.22,
  d4: 0.26,
  coin: 0.08,
};

const FLOOR_Y = 0.018;
const LOOK_Y = 0.18;
const CLUSTER_BOUND_RADIUS = 2.08;
const UP = new THREE.Vector3(0, 1, 0);
const DOWN = new THREE.Vector3(0, -1, 0);

const FACES_BY_PIECE = new Map<TablePiece, readonly THREE.Vector3[]>(
  tablePieces.map((key) => {
    if (key === "coin") return [key, [DOWN, UP]] as const;
    const sides = SIDES_BY_PIECE[key];
    return [
      key,
      Array.from({ length: sides }, (_, i) =>
        UP.clone().applyQuaternion(dieLanding(sides, i + 1).invert()),
      ),
    ] as const;
  }),
);

type TossAnimation = {
  from: THREE.Quaternion;
  to: THREE.Quaternion;
  axis: THREE.Vector3;
  angle: number;
  elapsed: number;
  duration: number;
};

type PreviewPiece = {
  key: TablePiece;
  mesh: THREE.Group;
  shadow: THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial>;
  home: THREE.Vector3;
  toss?: TossAnimation;
};

const scratchBox = new THREE.Box3();
const scratchRay = new THREE.Raycaster();
const scratchNdc = new THREE.Vector2();
const scratchSphere = new THREE.Sphere();
const scratchHit = new THREE.Vector3();

function supportY(mesh: THREE.Group): number {
  mesh.updateMatrixWorld(true);
  return mesh.position.y - scratchBox.setFromObject(mesh, true).min.y + FLOOR_Y;
}

function restingQuaternion(normal: THREE.Vector3, yaw: number): THREE.Quaternion {
  const pose = new THREE.Quaternion().setFromUnitVectors(normal, DOWN);
  return pose.premultiply(new THREE.Quaternion().setFromAxisAngle(UP, yaw));
}

function updateShadow(piece: PreviewPiece, lift: number): void {
  piece.shadow.position.set(piece.mesh.position.x, FLOOR_Y - 0.002, piece.mesh.position.z);
  piece.shadow.material.opacity = 0.78 / (1 + lift * 2.2);
  piece.shadow.scale.setScalar(dieRadii[piece.key] * (1 + lift * 0.28));
}

function startToss(piece: PreviewPiece): void {
  const { key, mesh } = piece;
  const from = mesh.quaternion.clone();
  const currentBottom = DOWN.clone().applyQuaternion(from.clone().invert());
  const candidates = FACES_BY_PIECE.get(key)!.filter(
    (normal) => normal.dot(currentBottom) < 0.98,
  );
  const picked =
    candidates[Math.floor(Math.random() * candidates.length)] ??
    FACES_BY_PIECE.get(key)![0]!;
  const to = restingQuaternion(picked, Math.random() * Math.PI * 2);
  const turn = to.clone().multiply(from.clone().invert());
  const axis = new THREE.Vector3(turn.x, turn.y, turn.z);
  if (axis.lengthSq() < 1e-6) axis.set(1, 0.25, 0.1).normalize();
  else axis.normalize();
  const angle =
    2 * Math.acos(THREE.MathUtils.clamp(turn.w, -1, 1)) +
    Math.PI * (key === "coin" ? 4 : 2);
  // Match the approved release -> contact -> settle audio stems seamlessly:
  // dice-release (0.292s) + dice-contact (0.334s) -> settle at ~0.63s;
  // coin-release (0.372s) + coin-contact (0.193s) -> settle at ~0.56s.
  piece.toss = {
    from,
    to,
    axis,
    angle,
    elapsed: 0,
    duration: key === "coin" ? 0.38 : 0.31,
  };
}

function stepToss(piece: PreviewPiece, dt: number, reduced: boolean): void {
  const toss = piece.toss;
  if (!toss) return;
  toss.elapsed += dt;
  const isCoin = piece.key === "coin";
  const bounceSpan = isCoin ? 0.34 : 0.72;
  const lastSpan = isCoin ? 0.14 : 0.31;
  const time = reduced ? 3 : Math.max(0, toss.elapsed / toss.duration);
  const t = Math.min(time, 1);
  const bounce = THREE.MathUtils.clamp((time - 1) / bounceSpan, 0, 1);
  const last = THREE.MathUtils.clamp((time - 1 - bounceSpan) / lastSpan, 0, 1);
  const lift =
    (isCoin ? 4.2 : 3.4) * t * (1 - t) +
    0.34 * bounce * (1 - bounce) +
    0.06 * last * (1 - last);
  const rock =
    t < 1
      ? -0.095 * t * t
      : -0.095 * Math.cos(bounce * 2 * Math.PI) * (1 - bounce);
  piece.mesh.quaternion
    .setFromAxisAngle(toss.axis, toss.angle * t + rock)
    .multiply(toss.from);
  if (last === 1) {
    piece.mesh.quaternion.copy(toss.to);
    piece.home.y = supportY(piece.mesh);
    delete piece.toss;
  }
  piece.mesh.position.y = piece.home.y + lift;
  if (piece.mesh.position.y < dieRadii[piece.key] + FLOOR_Y) {
    piece.mesh.position.y = Math.max(piece.mesh.position.y, supportY(piece.mesh));
  }
  updateShadow(piece, lift);
}

export async function createDicePreview(
  spec: CosmeticDice3DSpec,
  input: DicePreviewInput,
): Promise<Model3DSubject> {
  const built = buildTableDice(spec);
  try {
    await built.ready;
  } catch (error) {
    built.dispose();
    throw error;
  }

  const root = new THREE.Group();
  const shadowGeo = new THREE.PlaneGeometry(2.75, 2.75);
  const shadowTexture = contactMap();

  const pieces: PreviewPiece[] = tablePieces.map((key) => {
    const mesh = built[key]!;
    const [x, z] = PREVIEW_CLUSTER[key];
    const shadow = new THREE.Mesh(
      shadowGeo,
      new THREE.MeshBasicMaterial({
        map: shadowTexture,
        transparent: true,
        depthWrite: false,
      }),
    );
    shadow.rotation.x = -Math.PI / 2;

    if (key === "d20") {
      mesh.quaternion
        .copy(d20Landing(20))
        .premultiply(new THREE.Quaternion().setFromAxisAngle(UP, RESTING_YAW[key]));
    } else if (key === "coin") {
      mesh.quaternion.setFromAxisAngle(UP, RESTING_YAW[key]);
    } else if (key === "d4") {
      // A tetrahedron's opposite of a face is a sharp vertex; align one
      // triangular face flat against the table so the D4 rests naturally on its base.
      mesh.quaternion.copy(
        restingQuaternion(FACES_BY_PIECE.get("d4")![0]!, RESTING_YAW.d4),
      );
    } else {
      const sides = SIDES_BY_PIECE[key];
      mesh.quaternion
        .copy(dieLanding(sides, sides))
        .premultiply(new THREE.Quaternion().setFromAxisAngle(UP, RESTING_YAW[key]));
    }

    mesh.position.set(x, 0, z);
    root.add(mesh, shadow);

    const piece: PreviewPiece = {
      key,
      mesh,
      shadow,
      home: new THREE.Vector3(x, 0, z),
    };
    piece.home.y = supportY(mesh);
    mesh.position.y = piece.home.y;
    updateShadow(piece, 0);
    return piece;
  });

  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
  let activeCamera: THREE.PerspectiveCamera | null = null;
  let lastAspect = 0;
  let camDistance = 7.4;
  let camYaw = 0.14;
  let camPitch = 0.94;
  let lastRollSeq = input.rollRequest?.seq ?? 0;
  let lastHoverKey: TablePiece | null = null;
  let lastHoverX = Number.NaN;
  let lastHoverY = Number.NaN;
  let elapsed = 0;

  function frameForAspect(camera: THREE.PerspectiveCamera, aspect: number): void {
    lastAspect = aspect;
    camera.fov = 34;
    const halfVFov = THREE.MathUtils.degToRad(camera.fov / 2);
    const tanV = Math.tan(halfVFov);
    const tanH = tanV * Math.max(0.45, aspect);
    const distV = CLUSTER_BOUND_RADIUS / tanV;
    const distH = CLUSTER_BOUND_RADIUS / tanH;
    camDistance = Math.max(distV, distH) * 1.08;
    camera.updateProjectionMatrix();
    applyCameraPose(camera);
  }

  function applyCameraPose(camera: THREE.PerspectiveCamera): void {
    const horiz = camDistance * Math.cos(camPitch);
    camera.position.set(
      horiz * Math.sin(camYaw),
      LOOK_Y + camDistance * Math.sin(camPitch),
      horiz * Math.cos(camYaw),
    );
    camera.lookAt(0, LOOK_Y, 0);
    camera.updateMatrixWorld();
  }

  function pickPiece(ndcX: number, ndcY: number): PreviewPiece | null {
    if (!activeCamera) return null;
    scratchNdc.set(ndcX, ndcY);
    scratchRay.setFromCamera(scratchNdc, activeCamera);

    let bestMeshPiece: PreviewPiece | null = null;
    let bestMeshDist = Infinity;
    let bestSpherePiece: PreviewPiece | null = null;
    let bestSphereDist = Infinity;

    for (const piece of pieces) {
      scratchSphere.set(piece.mesh.position, dieRadii[piece.key] * 1.15);
      const hitPoint = scratchRay.ray.intersectSphere(scratchSphere, scratchHit);
      if (!hitPoint) continue;
      const sphereDist = activeCamera.position.distanceToSquared(hitPoint);
      if (sphereDist < bestSphereDist) {
        bestSphereDist = sphereDist;
        bestSpherePiece = piece;
      }
      const hits = scratchRay.intersectObject(piece.mesh, true);
      if (hits.length > 0 && hits[0]!.distance < bestMeshDist) {
        bestMeshDist = hits[0]!.distance;
        bestMeshPiece = piece;
      }
    }
    return bestMeshPiece ?? bestSpherePiece;
  }

  return {
    object: root,
    configureCamera: (camera, w, h) => {
      activeCamera = camera;
      camera.aspect = w / Math.max(1, h);
      frameForAspect(camera, camera.aspect);
    },
    update: (_, __, dt) => {
      const clampedDt = Math.min(dt, 0.05);

      if (activeCamera && Math.abs(activeCamera.aspect - lastAspect) > 1e-3) {
        frameForAspect(activeCamera, activeCamera.aspect);
        lastHoverX = Number.NaN;
      }

      if (input.dragX || input.dragY) {
        camYaw -= input.dragX * 0.009;
        camPitch = THREE.MathUtils.clamp(
          camPitch + input.dragY * 0.007,
          0.42,
          1.38,
        );
        input.dragX = 0;
        input.dragY = 0;
        if (activeCamera) applyCameraPose(activeCamera);
        // Re-check hover when camera rotates under a stationary cursor.
        lastHoverX = Number.NaN;
      }

      const req = input.rollRequest;
      if (req && req.seq !== lastRollSeq) {
        lastRollSeq = req.seq;
        const target =
          req.ndcX === null || req.ndcY === null
            ? pieces[0]!
            : pickPiece(req.ndcX, req.ndcY);
        if (target) {
          startToss(target);
          const isCoin = target.key === "coin";
          const contact = reduced.matches ? 0.1 : isCoin ? 0.37 : 0.3;
          const settle = reduced.matches ? 0.18 : isCoin ? 0.56 : 0.63;
          input.onToss?.(target.key, contact, settle);
          if (!reduced.matches) built.shake(SIDES_BY_PIECE[target.key]);
        }
      }

      for (const piece of pieces) {
        if (piece.toss) stepToss(piece, clampedDt, reduced.matches);
      }

      const hover = input.hoverNdc;
      if (!hover) {
        if (lastHoverKey !== null) {
          lastHoverKey = null;
          lastHoverX = Number.NaN;
          lastHoverY = Number.NaN;
          input.onHoverChange?.(null);
        }
      } else if (hover.x !== lastHoverX || hover.y !== lastHoverY) {
        lastHoverX = hover.x;
        lastHoverY = hover.y;
        const hit = pickPiece(hover.x, hover.y)?.key ?? null;
        if (hit !== lastHoverKey) {
          lastHoverKey = hit;
          input.onHoverChange?.(hit);
        }
      }

      if (!reduced.matches) elapsed += clampedDt;
      built.animate(elapsed, built.d20.quaternion);
    },
    dispose: () => {
      for (const piece of pieces) {
        piece.shadow.material.dispose();
      }
      shadowGeo.dispose();
      shadowTexture.dispose();
      built.dispose();
    },
  };
}
