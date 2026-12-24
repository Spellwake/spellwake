import * as THREE from "three";

/**
 * The three unified coordinate spaces sharing one match camera and renderer:
 * - `"world"`: Battlefield, piles, and combat anchored to the physical table.
 * - `"camera"`: Hand and command shortcuts attached to the camera frame.
 * - `"foreground"`: Inspection, casting, stack, and expanded piles on a
 *   camera-relative foreground plane.
 */
export type CardCoordinateSpace = "world" | "camera" | "foreground";

export interface CardPose {
  position: THREE.Vector3;
  quaternion: THREE.Quaternion;
  scale: THREE.Vector3;
}

export interface CardVelocity {
  linear: THREE.Vector3;
  angular: THREE.Vector3;
  scale: THREE.Vector3;
}

export interface CardPoseInput {
  position: THREE.Vector3 | readonly [number, number, number];
  quaternion?: THREE.Quaternion | undefined;
  scale?: THREE.Vector3 | number | readonly [number, number, number] | undefined;
}

export interface CardSpaceRoots {
  readonly world: THREE.Object3D;
  readonly camera: THREE.Object3D;
  readonly foreground: THREE.Object3D;
}

export interface CardSpaceRig extends CardSpaceRoots {
  readonly scene: THREE.Scene;
  readonly cameraNode: THREE.Camera;
  readonly foregroundDistance: number;
  updateMatrices(): void;
  getRoot(space: CardCoordinateSpace): THREE.Object3D;
  dispose(): void;
}

export interface CreateCardSpaceRigOptions {
  scene: THREE.Scene;
  camera: THREE.Camera;
  /** Optional existing world group (e.g., match boardGroup). Defaults to a new Group added to `scene`. */
  worldRoot?: THREE.Object3D | undefined;
  /** Optional existing camera-space group (e.g., match handGroup). Defaults to a new Group added to `camera`. */
  cameraRoot?: THREE.Object3D | undefined;
  /** Optional existing foreground group. Defaults to a new Group added to `camera`. */
  foregroundRoot?: THREE.Object3D | undefined;
  /** Default camera-local -Z distance for foreground presentations (inspection, casting, stack, expanded piles). */
  foregroundDistance?: number | undefined;
}

export interface SpaceTransferOptions {
  pose: CardPose;
  velocity?: CardVelocity | undefined;
  fromSpace: CardCoordinateSpace;
  toSpace: CardCoordinateSpace;
  roots: CardSpaceRoots;
}

export interface SpaceTransferResult {
  pose: CardPose;
  velocity: CardVelocity;
}

export interface MatrixTransferInput {
  pose: CardPose;
  velocity?: CardVelocity | undefined;
  sourceParentMatrixWorld: THREE.Matrix4;
  destParentMatrixWorld: THREE.Matrix4;
  destParentMatrixWorldInverse?: THREE.Matrix4 | undefined;
}

export function createCardPose(input?: CardPoseInput): CardPose {
  const position =
    input?.position instanceof THREE.Vector3
      ? input.position.clone()
      : input?.position
        ? new THREE.Vector3(input.position[0], input.position[1], input.position[2])
        : new THREE.Vector3();
  const quaternion = input?.quaternion
    ? input.quaternion.clone().normalize()
    : new THREE.Quaternion();
  let scale: THREE.Vector3;
  if (input?.scale instanceof THREE.Vector3) {
    scale = input.scale.clone();
  } else if (typeof input?.scale === "number") {
    scale = new THREE.Vector3(input.scale, input.scale, input.scale);
  } else if (Array.isArray(input?.scale)) {
    scale = new THREE.Vector3(input.scale[0], input.scale[1], input.scale[2]);
  } else {
    scale = new THREE.Vector3(1, 1, 1);
  }
  return { position, quaternion, scale };
}

export function cloneCardPose(pose: CardPose): CardPose {
  return {
    position: pose.position.clone(),
    quaternion: pose.quaternion.clone(),
    scale: pose.scale.clone(),
  };
}

export function copyCardPose(target: CardPose, source: CardPose): CardPose {
  target.position.copy(source.position);
  target.quaternion.copy(source.quaternion);
  target.scale.copy(source.scale);
  return target;
}

export function createZeroVelocity(): CardVelocity {
  return {
    linear: new THREE.Vector3(),
    angular: new THREE.Vector3(),
    scale: new THREE.Vector3(),
  };
}

export function cloneCardVelocity(velocity: CardVelocity): CardVelocity {
  return {
    linear: velocity.linear.clone(),
    angular: velocity.angular.clone(),
    scale: velocity.scale.clone(),
  };
}

export function copyCardVelocity(target: CardVelocity, source: CardVelocity): CardVelocity {
  target.linear.copy(source.linear);
  target.angular.copy(source.angular);
  target.scale.copy(source.scale);
  return target;
}

export function applyPoseToObject(object: THREE.Object3D, pose: CardPose): void {
  object.position.copy(pose.position);
  object.quaternion.copy(pose.quaternion);
  object.scale.copy(pose.scale);
  object.updateMatrix();
  if (object.parent) {
    object.matrixWorld.multiplyMatrices(object.parent.matrixWorld, object.matrix);
  } else {
    object.matrixWorld.copy(object.matrix);
  }
}

export function readPoseFromObject(object: THREE.Object3D, out?: CardPose): CardPose {
  const target = out ?? createCardPose();
  target.position.copy(object.position);
  target.quaternion.copy(object.quaternion);
  target.scale.copy(object.scale);
  return target;
}

export function getSpaceRoot(
  roots: CardSpaceRoots,
  space: CardCoordinateSpace,
): THREE.Object3D {
  switch (space) {
    case "world":
      return roots.world;
    case "camera":
      return roots.camera;
    case "foreground":
      return roots.foreground;
  }
}

/**
 * Create the three shared coordinate space groups anchored to one match scene
 * and one active camera.
 */
export function createCardSpaceRig(options: CreateCardSpaceRigOptions): CardSpaceRig {
  const { scene, camera } = options;
  const foregroundDistance = options.foregroundDistance ?? 4.8;

  const ownedWorld = !options.worldRoot;
  const ownedCamera = !options.cameraRoot;
  const ownedForeground = !options.foregroundRoot;

  const world = options.worldRoot ?? new THREE.Group();
  if (ownedWorld) {
    world.name = "physical-card-world-space";
    scene.add(world);
  }

  const cameraRoot = options.cameraRoot ?? new THREE.Group();
  if (ownedCamera) {
    cameraRoot.name = "physical-card-camera-space";
    camera.add(cameraRoot);
  }

  const foreground = options.foregroundRoot ?? new THREE.Group();
  if (ownedForeground) {
    foreground.name = "physical-card-foreground-space";
    foreground.position.set(0, 0, -foregroundDistance);
    camera.add(foreground);
  }

  // Ensure camera is attached to scene if not already parented, or keep caller's hierarchy.
  const updateMatrices = (): void => {
    scene.updateMatrixWorld(true);
    camera.updateMatrixWorld(true);
    world.updateWorldMatrix(true, false);
    cameraRoot.updateWorldMatrix(true, false);
    foreground.updateWorldMatrix(true, false);
  };

  updateMatrices();

  return {
    scene,
    cameraNode: camera,
    world,
    camera: cameraRoot,
    foreground,
    foregroundDistance,
    updateMatrices,
    getRoot(space: CardCoordinateSpace): THREE.Object3D {
      return getSpaceRoot(this, space);
    },
    dispose(): void {
      if (ownedWorld) world.removeFromParent();
      if (ownedCamera) cameraRoot.removeFromParent();
      if (ownedForeground) foreground.removeFromParent();
    },
  };
}

// Module-private scratch math objects for exact matrix transfer without leaking aliases.
const scratchLocalMatrix = new THREE.Matrix4();
const scratchWorldMatrix = new THREE.Matrix4();
const scratchDestInv = new THREE.Matrix4();
const scratchDestLocalMatrix = new THREE.Matrix4();
const scratchRelativeMatrix = new THREE.Matrix4();
const scratchRelativeLinear3 = new THREE.Matrix3();
const scratchSrcPos = new THREE.Vector3();
const scratchSrcQuat = new THREE.Quaternion();
const scratchSrcScale = new THREE.Vector3();
const scratchDstPos = new THREE.Vector3();
const scratchDstQuat = new THREE.Quaternion();
const scratchDstScale = new THREE.Vector3();
const scratchRelQuat = new THREE.Quaternion();

/**
 * Exact matrix-based pose and velocity transfer between two parent transforms.
 * Guarantees that `destParentMatrixWorld * compose(out.pose) === sourceParentMatrixWorld * compose(pose)`
 * with zero visual pop and zero DOM rectangle handoffs.
 */
export function transferPoseWithMatrices(input: MatrixTransferInput): SpaceTransferResult {
  const {
    pose,
    velocity,
    sourceParentMatrixWorld,
    destParentMatrixWorld,
    destParentMatrixWorldInverse,
  } = input;

  if (destParentMatrixWorldInverse) {
    scratchDestInv.copy(destParentMatrixWorldInverse);
  } else {
    scratchDestInv.copy(destParentMatrixWorld).invert();
  }

  scratchLocalMatrix.compose(pose.position, pose.quaternion, pose.scale);
  scratchWorldMatrix.multiplyMatrices(sourceParentMatrixWorld, scratchLocalMatrix);
  scratchDestLocalMatrix.multiplyMatrices(scratchDestInv, scratchWorldMatrix);

  const outPose = createCardPose();
  scratchDestLocalMatrix.decompose(outPose.position, outPose.quaternion, outPose.scale);
  outPose.quaternion.normalize();

  const outVelocity = velocity ? cloneCardVelocity(velocity) : createZeroVelocity();
  if (velocity) {
    scratchRelativeMatrix.multiplyMatrices(scratchDestInv, sourceParentMatrixWorld);
    scratchRelativeLinear3.setFromMatrix4(scratchRelativeMatrix);
    outVelocity.linear.applyMatrix3(scratchRelativeLinear3);

    sourceParentMatrixWorld.decompose(scratchSrcPos, scratchSrcQuat, scratchSrcScale);
    destParentMatrixWorld.decompose(scratchDstPos, scratchDstQuat, scratchDstScale);

    // Angular velocity transforms by the pure relative orientation between parent frames.
    scratchRelQuat.copy(scratchDstQuat).invert().multiply(scratchSrcQuat).normalize();
    outVelocity.angular.applyQuaternion(scratchRelQuat);

    // Scale velocity scales proportionally if parent groups have differing scale factors.
    outVelocity.scale.set(
      scratchDstScale.x !== 0 ? (velocity.scale.x * scratchSrcScale.x) / scratchDstScale.x : velocity.scale.x,
      scratchDstScale.y !== 0 ? (velocity.scale.y * scratchSrcScale.y) / scratchDstScale.y : velocity.scale.y,
      scratchDstScale.z !== 0 ? (velocity.scale.z * scratchSrcScale.z) / scratchDstScale.z : velocity.scale.z,
    );
  }

  return { pose: outPose, velocity: outVelocity };
}

/**
 * Compute the exact mathematically equivalent pose and velocity in `toSpace`
 * at the instant of handoff from `fromSpace`.
 */
export function transferPoseBetweenSpaces(
  options: SpaceTransferOptions,
): SpaceTransferResult {
  const { pose, velocity, fromSpace, toSpace, roots } = options;
  if (fromSpace === toSpace) {
    return {
      pose: cloneCardPose(pose),
      velocity: velocity ? cloneCardVelocity(velocity) : createZeroVelocity(),
    };
  }

  const sourceRoot = getSpaceRoot(roots, fromSpace);
  const destRoot = getSpaceRoot(roots, toSpace);
  sourceRoot.updateWorldMatrix(true, false);
  destRoot.updateWorldMatrix(true, false);

  return transferPoseWithMatrices({
    pose,
    velocity,
    sourceParentMatrixWorld: sourceRoot.matrixWorld,
    destParentMatrixWorld: destRoot.matrixWorld,
  });
}

/**
 * Reparent a persistent card `THREE.Group` across coordinate spaces while
 * keeping its exact world-space matrix and velocity continuous.
 */
export function reparentCardPreservingWorldPose(
  object: THREE.Object3D,
  fromSpace: CardCoordinateSpace,
  toSpace: CardCoordinateSpace,
  roots: CardSpaceRoots,
  velocity?: CardVelocity | undefined,
): SpaceTransferResult {
  const currentPose = readPoseFromObject(object);
  const transferred = transferPoseBetweenSpaces({
    pose: currentPose,
    velocity,
    fromSpace,
    toSpace,
    roots,
  });
  const destRoot = getSpaceRoot(roots, toSpace);
  if (object.parent !== destRoot) {
    destRoot.add(object);
  }
  applyPoseToObject(object, transferred.pose);
  object.updateWorldMatrix(false, true);
  return transferred;
}

/**
 * Compute the maximum absolute element-wise difference between two 4x4 matrices.
 * Useful for verifying pose continuity across coordinate space transfers.
 */
export function maxMatrixElementDelta(a: THREE.Matrix4, b: THREE.Matrix4): number {
  let maxDelta = 0;
  for (let i = 0; i < 16; i++) {
    const delta = Math.abs((a.elements[i] ?? 0) - (b.elements[i] ?? 0));
    if (delta > maxDelta) maxDelta = delta;
  }
  return maxDelta;
}

/**
 * Compose a local pose matrix multiplied by its coordinate space root's world matrix.
 */
export function computeWorldMatrixForSpacePose(
  pose: CardPose,
  space: CardCoordinateSpace,
  roots: CardSpaceRoots,
  out = new THREE.Matrix4(),
): THREE.Matrix4 {
  const root = getSpaceRoot(roots, space);
  root.updateWorldMatrix(true, false);
  const local = new THREE.Matrix4().compose(pose.position, pose.quaternion, pose.scale);
  return out.multiplyMatrices(root.matrixWorld, local);
}

/**
 * Compute a foreground-space anchor pose (normalized screen offset in `[-1, 1]`,
 * optional Z offset relative to the foreground plane, and uniform scale).
 */
export function computeForegroundPlanePose(
  camera: THREE.PerspectiveCamera,
  foregroundDistance: number,
  ndcX = 0,
  ndcY = 0,
  zOffset = 0,
  scale = 1,
): CardPose {
  const depth = Math.max(0.25, foregroundDistance - zOffset);
  const halfHeight = Math.tan(THREE.MathUtils.degToRad(camera.fov * 0.5)) * depth;
  const halfWidth = halfHeight * Math.max(0.1, camera.aspect);
  return createCardPose({
    position: new THREE.Vector3(ndcX * halfWidth, ndcY * halfHeight, zOffset),
    quaternion: new THREE.Quaternion(),
    scale,
  });
}
