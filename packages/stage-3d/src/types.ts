import type * as THREE from "three";

export type StudioLightingPreset =
  | "studio"
  | "emblem"
  | "foil"
  | "dice"
  | "neutral";

export type Stage3DPointer = {
  /** Normalized horizontal pointer (-1 left to +1 right). */
  readonly x: number;
  /** Normalized vertical pointer (-1 bottom to +1 top). */
  readonly y: number;
  /** True while the user is actively hovering or dragging. */
  readonly active: boolean;
};

export type Stage3DCameraSpec = {
  readonly fov?: number;
  readonly position?: readonly [number, number, number];
  readonly lookAt?: readonly [number, number, number];
  readonly near?: number;
  readonly far?: number;
};

/**
 * Pure 3D subject adapter plugged into the unified `<Model3D>` component and
 * `renderModel3DStill` utility. Owns only its geometry, materials, and optional
 * per-frame update logic — never a `THREE.WebGLRenderer`.
 */
export interface Model3DSubject {
  /** Root object added to the shared studio scene. */
  readonly object: THREE.Object3D;
  /** Optional custom camera configuration; defaults to automatic bounding-box framing. */
  readonly configureCamera?: (
    camera: THREE.PerspectiveCamera,
    width: number,
    height: number,
  ) => void;
  /** Optional subject-specific lights added alongside the shared PMREM environment. */
  readonly lights?: readonly THREE.Light[];
  /** Optional tone mapping exposure override (defaults to 1.08). */
  readonly exposure?: number;
  /** Called on each active frame (hover, orbit, or auto-rotate). */
  readonly update?: (
    elapsedSec: number,
    pointer: Stage3DPointer,
    dtSec: number,
  ) => void;
  /** Release all GPU resources created by this subject. */
  readonly dispose: () => void;
}

export type Model3DSubjectFactory = (
  renderer: THREE.WebGLRenderer,
) => Model3DSubject | Promise<Model3DSubject>;

export type RenderModel3DStillOptions = {
  readonly width?: number;
  readonly height?: number;
  readonly cacheKey?: string;
  readonly lighting?: StudioLightingPreset;
  readonly exposure?: number;
  readonly camera?: Stage3DCameraSpec;
  readonly prioritize?: boolean;
  readonly signal?: AbortSignal;
};
