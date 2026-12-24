import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import { resolveObjectZoneType } from "./action-wiring";
import type { browsePile } from "./browsed-pile";
import type {
  ReconciledMovementFrame,
  VisualCardId,
} from "./movement-reconciler";

export type BrowsedPileView = NonNullable<ReturnType<typeof browsePile>>;

export interface TrackedObjectInspectionState {
  readonly lastHandle: string | null;
  readonly lastSource: "table" | "pile" | null;
  readonly visualId: VisualCardId | null;
  readonly zoneKey: string | null;
}

export interface TrackedObjectInspectionResult {
  readonly object: PlayerObject | null;
  readonly reboundHandle: string | null;
  readonly shouldDismiss: boolean;
  readonly nextState: TrackedObjectInspectionState;
}

const EMPTY_STATE: TrackedObjectInspectionState = {
  lastHandle: null,
  lastSource: null,
  visualId: null,
  zoneKey: null,
};

export function createTrackedObjectInspectionState(): TrackedObjectInspectionState {
  return EMPTY_STATE;
}

function resolveInspectionZoneKey(
  snapshot: PlayerSnapshot,
  object: PlayerObject,
  source: "table" | "pile" | undefined,
  pileView: BrowsedPileView | null,
): string | null {
  if (source === "pile") {
    if (!pileView) return null;
    const stillVisibleInPile = pileView.cards.some(
      (entry) => entry.object?.handle === object.handle && entry.faceUp,
    );
    if (!stillVisibleInPile) return null;
    return `pile:${pileView.title}`;
  }
  const zoneType = resolveObjectZoneType(snapshot, object);
  if (!zoneType) return null;
  return `table:${zoneType}:${object.ownerSeatId}`;
}

/**
 * Pure resolver for tabletop, hand, or pile object inspection across routine
 * opaque server handle rotations via Phase 1 `VisualCardId`, while enforcing
 * zone stability:
 * - Never mutates `state` during render (safe under React `<StrictMode>`
 *   double-invocation and concurrent re-renders); callers commit `nextState`
 *   in an effect.
 * - If the inspected card stays in its inspected zone/pile and only its opaque
 *   handle rotates, seamlessly rebinds to the rotated handle.
 * - If the inspected card moves to a different zone (e.g. battlefield ->
 *   graveyard) or disappears, signals clean dismissal so the 3D scene redirects
 *   the physical actor smoothly to its authoritative destination.
 */
export function resolveTrackedObjectInspection(options: {
  snapshot: PlayerSnapshot;
  objectByHandle: ReadonlyMap<string, PlayerObject>;
  inspectedHandle: string | undefined;
  source: "table" | "pile" | undefined;
  pileView: BrowsedPileView | null;
  movementFrame: ReconciledMovementFrame | undefined;
  state: TrackedObjectInspectionState;
}): TrackedObjectInspectionResult {
  const {
    snapshot,
    objectByHandle,
    inspectedHandle,
    source,
    pileView,
    movementFrame,
    state,
  } = options;

  if (!inspectedHandle) {
    return {
      object: null,
      reboundHandle: null,
      shouldDismiss: false,
      nextState: EMPTY_STATE,
    };
  }

  const normalizedSource: "table" | "pile" = source ?? "table";
  const isNewSelection =
    inspectedHandle !== state.lastHandle ||
    normalizedSource !== state.lastSource;
  const direct = objectByHandle.get(inspectedHandle) ?? null;

  if (direct) {
    const nextZoneKey = resolveInspectionZoneKey(
      snapshot,
      direct,
      source,
      pileView,
    );
    if (!nextZoneKey) {
      return {
        object: null,
        reboundHandle: null,
        shouldDismiss: true,
        nextState: EMPTY_STATE,
      };
    }
    if (
      !isNewSelection &&
      state.zoneKey !== null &&
      nextZoneKey !== state.zoneKey
    ) {
      return {
        object: null,
        reboundHandle: null,
        shouldDismiss: true,
        nextState: EMPTY_STATE,
      };
    }
    return {
      object: direct,
      reboundHandle: null,
      shouldDismiss: false,
      nextState: {
        lastHandle: direct.handle,
        lastSource: normalizedSource,
        zoneKey: nextZoneKey,
        visualId:
          movementFrame?.objectVisualIds.get(direct.handle) ??
          (isNewSelection ? null : state.visualId),
      },
    };
  }

  // Handle rotated: recover via Phase 1 VisualCardId if the card stayed in the same zone/pile.
  if (!isNewSelection && state.visualId && movementFrame) {
    for (const candidate of snapshot.visibleObjects) {
      if (
        movementFrame.objectVisualIds.get(candidate.handle) !== state.visualId
      ) {
        continue;
      }
      const nextZoneKey = resolveInspectionZoneKey(
        snapshot,
        candidate,
        source,
        pileView,
      );
      if (
        nextZoneKey !== null &&
        (state.zoneKey === null || nextZoneKey === state.zoneKey)
      ) {
        return {
          object: candidate,
          reboundHandle: candidate.handle,
          shouldDismiss: false,
          nextState: {
            lastHandle: candidate.handle,
            lastSource: normalizedSource,
            zoneKey: nextZoneKey,
            visualId: state.visualId,
          },
        };
      }
      break;
    }
  }

  return {
    object: null,
    reboundHandle: null,
    shouldDismiss: true,
    nextState: EMPTY_STATE,
  };
}
