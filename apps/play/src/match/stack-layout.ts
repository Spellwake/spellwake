import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import type { CastDraft, CastOffer } from "./cast-draft";

/** This local handle never enters a game command or the stack browser. */
export const PENDING_STACK_HANDLE = "cast:pending";

type Entry = PlayerSnapshot["stack"][number];

/** Last painted card bounds, in table-local CSS pixels. */
export type CastOrigin = { x: number; y: number; width?: number };

export function castOriginAtRelease(
  rect: { left: number; top: number; width: number; height: number } | undefined,
  x: number,
  y: number,
): CastOrigin {
  return rect && rect.width > 0 && rect.height > 0
    ? { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2, width: rect.width }
    : { x, y };
}

export type PendingSpell = {
  entry: Entry;
  zone: string;
  paySources: readonly string[];
  direct: boolean;
};

/** Capture the submitted choices before intermediate mana taps can change the offer. */
export function submittedSpell(
  draft: CastDraft,
  offer: CastOffer,
  source: Pick<PlayerObject, "zone">,
  viewerSeatId: string,
  direct: boolean,
): PendingSpell {
  return {
    zone: source.zone,
    paySources: offer.paySources,
    direct,
    entry: {
      handle: PENDING_STACK_HANDLE,
      controllerSeatId: viewerSeatId,
      sourceObject: draft.source,
      label: "Spell",
      unavailableTargets: "0",
      targets: offer.divide
        ? draft.shares.map(({ target }) => target)
        : draft.targets.flatMap((target) => (target ? [target] : [])),
    },
  };
}

/**
 * The source can have a new handle on the stack. Stop showing its local copy as
 * soon as it leaves the original zone, even if the command is still in flight.
 */
export function pendingInView(
  pending: PendingSpell | null,
  snapshot: Pick<PlayerSnapshot, "viewerSeatId" | "stack"> & {
    visibleObjects: readonly Pick<PlayerObject, "handle" | "zone">[];
  },
): PendingSpell | null {
  if (!pending || pending.entry.controllerSeatId !== snapshot.viewerSeatId)
    return null;
  const handle = pending.entry.sourceObject;
  return snapshot.visibleObjects.some(
    (object) => object.handle === handle && object.zone === pending.zone,
  ) && !snapshot.stack.some((entry) => entry.sourceObject === handle)
    ? pending
    : null;
}

/** Highlight only outstanding taps, including between two server-authored payments. */
export function remainingPaymentSources(
  handles: readonly string[],
  objects: readonly Pick<PlayerObject, "handle" | "tapped">[],
): readonly string[] {
  if (!handles.length) return [];
  const offered = new Set(handles);
  return objects
    .filter((object) => offered.has(object.handle) && !object.tapped)
    .map((object) => object.handle);
}

/** Link the top edges of overlapping faces without drawing across their art. */
export function stackLink(
  source: { left: number; top: number; width: number },
  target: { left: number; top: number; width: number },
): [[number, number], [number, number], [number, number], [number, number]] {
  const x = source.left + source.width * 0.62;
  const tx = target.left + target.width * 0.14;
  const crown = Math.max(
    4,
    Math.min(source.top, target.top) - source.width * 0.42,
  );
  return [
    [x, source.top + 2],
    [x, crown],
    [tx, crown],
    [tx, target.top + target.width * 0.09],
  ];
}
