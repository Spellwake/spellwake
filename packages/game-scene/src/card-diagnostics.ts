import {
  getFoilStageDiagnostics,
  isCardDiagnosticsEnabled,
  resetFoilStageDiagnostics,
  setCardDiagnosticsEnabled,
  type FoilStageDiagnostics,
} from "@spellwake/booster-pack";

export {
  getFoilStageDiagnostics,
  isCardDiagnosticsEnabled,
  resetFoilStageDiagnostics,
  setCardDiagnosticsEnabled,
  type FoilStageDiagnostics,
};

export type CardTravelDiagnosticEvent = {
  actorInstanceId: number;
  materialInstanceId: number;
  visualId: string | null;
  reason: string;
  batchId: string | null;
  fromSpace: string;
  toSpace: string;
};

export type CardActorDiagnosticSnapshot = {
  key: string;
  actorInstanceId: number;
  materialInstanceId: number;
  zone: "hand" | "battlefield" | "pile" | "casting" | "stack" | "opening" | "decision" | "travel";
  visible: boolean;
  raised: boolean;
  faceDown: boolean;
  visualId?: string | null;
  visualIdentity: string | null;
  faceSourceKey: string;
  surfaceId: string;
  hasFoilLease: boolean;
  hasFaceDownOverlayMaterial: boolean;
  position: { x: number; y: number; z: number };
  rotation?: { x: number; y: number; z: number };
  velocity?: { x: number; y: number; z: number };
  rotateDeg?: number | null;
  inspected?: boolean;
  inspectReturning?: boolean;
  currentSpace?: "world" | "camera" | "foreground";
  motionMode?: string;
  scale: number;
};

export type LiveSceneDiagnosticsSnapshot = {
  actorsCreated: number;
  actorsDisposed: number;
  actorsPooled: number;
  poolReuses: number;
  activeActorCount: number;
  leavingActorCount: number;
  fullSceneRebuilds: number;
  hoverFastPathUpdates: number;
  lastMovementContinuityMode?: "forward" | "snapshot-reset" | "replay-seek" | null;
  lastMovementSequence?: string | null;
  lastMovementEventCount?: number;
  forwardMovementFramesProcessed?: number;
  resetMovementFramesProcessed?: number;
  transientTravelLaunched?: number;
  activeTransientTravelCount?: number;
  lifecycleEventsEmitted?: number;
  recentTravelEvents?: readonly CardTravelDiagnosticEvent[];
  activePileOriginPose?: { x: number; y: number; z: number } | null;
  memory: {
    geometries: number;
    textures: number;
    materials: number;
    programs: number;
  };
  ownedResources: {
    geometries: number;
    materials: number;
    textures: number;
  };
  actors: readonly CardActorDiagnosticSnapshot[];
  actorsByKey: Record<string, CardActorDiagnosticSnapshot>;
};

export type LibraryBackDiagnostics = {
  gpuReadbackCount: number;
  gpuReadbackTotalMs: number;
  dataUrlEncodeCount: number;
  dataUrlEncodeTotalMs: number;
  captureTotalMs: number;
};

export type CardDiagnosticsSnapshot = {
  timestampMs: number;
  sceneMounted: boolean;
  scene: LiveSceneDiagnosticsSnapshot | null;
  libraryBack: LibraryBackDiagnostics;
  foilStages: FoilStageDiagnostics;
};

export type SpellwakeCardDiagnosticsBridge = {
  readonly version: "1";
  getSnapshot(): CardDiagnosticsSnapshot;
  resetCounters(): void;
};

export const CARD_DIAGNOSTICS_WINDOW_KEY =
  "__SPELLWAKE_CARD_DIAGNOSTICS__" as const;

type CardDiagnosticsWindow = Window & {
  [CARD_DIAGNOSTICS_WINDOW_KEY]?: SpellwakeCardDiagnosticsBridge | undefined;
};

export type LiveSceneDiagnosticsProvider = {
  getSnapshot(): LiveSceneDiagnosticsSnapshot;
  resetCounters(): void;
};

let gpuReadbackCount = 0;
let gpuReadbackTotalMs = 0;
let dataUrlEncodeCount = 0;
let dataUrlEncodeTotalMs = 0;
let captureTotalMs = 0;

let activeSceneProvider: LiveSceneDiagnosticsProvider | null = null;
let installedBridge: SpellwakeCardDiagnosticsBridge | null = null;

export function recordLibraryBackCapture(
  readbackMs: number,
  encodeMs: number,
): void {
  if (!isCardDiagnosticsEnabled()) return;
  const safeReadback = Number.isFinite(readbackMs) ? Math.max(0, readbackMs) : 0;
  const safeEncode = Number.isFinite(encodeMs) ? Math.max(0, encodeMs) : 0;
  gpuReadbackCount += 1;
  gpuReadbackTotalMs += safeReadback;
  dataUrlEncodeCount += 1;
  dataUrlEncodeTotalMs += safeEncode;
  captureTotalMs += safeReadback + safeEncode;
}

export function getLibraryBackDiagnostics(): LibraryBackDiagnostics {
  return {
    gpuReadbackCount,
    gpuReadbackTotalMs: Number(gpuReadbackTotalMs.toFixed(3)),
    dataUrlEncodeCount,
    dataUrlEncodeTotalMs: Number(dataUrlEncodeTotalMs.toFixed(3)),
    captureTotalMs: Number(captureTotalMs.toFixed(3)),
  };
}

export function resetLibraryBackDiagnostics(): void {
  gpuReadbackCount = 0;
  gpuReadbackTotalMs = 0;
  dataUrlEncodeCount = 0;
  dataUrlEncodeTotalMs = 0;
  captureTotalMs = 0;
}

export function getCardDiagnosticsSnapshot(): CardDiagnosticsSnapshot {
  const scene = activeSceneProvider?.getSnapshot() ?? null;
  return {
    timestampMs:
      typeof performance !== "undefined" ? Number(performance.now().toFixed(3)) : Date.now(),
    sceneMounted: scene !== null,
    scene,
    libraryBack: getLibraryBackDiagnostics(),
    foilStages: getFoilStageDiagnostics(),
  };
}

export function resetCardDiagnosticsCounters(): void {
  activeSceneProvider?.resetCounters();
  resetLibraryBackDiagnostics();
  resetFoilStageDiagnostics();
}

/**
 * Register the active live match scene diagnostics provider and expose
 * `window.__SPELLWAKE_CARD_DIAGNOSTICS__` strictly when opt-in diagnostics
 * are enabled. Returns a cleanup callback for scene disposal.
 */
export function registerLiveSceneDiagnostics(
  provider: LiveSceneDiagnosticsProvider,
): () => void {
  if (!isCardDiagnosticsEnabled()) return () => undefined;

  activeSceneProvider = provider;
  if (typeof window !== "undefined") {
    const bridge: SpellwakeCardDiagnosticsBridge = {
      version: "1",
      getSnapshot: getCardDiagnosticsSnapshot,
      resetCounters: resetCardDiagnosticsCounters,
    };
    installedBridge = bridge;
    (window as CardDiagnosticsWindow)[CARD_DIAGNOSTICS_WINDOW_KEY] = bridge;
  }

  return () => {
    if (activeSceneProvider === provider) {
      activeSceneProvider = null;
    }
    if (
      typeof window !== "undefined" &&
      installedBridge !== null &&
      (window as CardDiagnosticsWindow)[CARD_DIAGNOSTICS_WINDOW_KEY] ===
        installedBridge &&
      activeSceneProvider === null
    ) {
      delete (window as CardDiagnosticsWindow)[CARD_DIAGNOSTICS_WINDOW_KEY];
      installedBridge = null;
    }
  };
}
