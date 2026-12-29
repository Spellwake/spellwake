import type { TableOpening } from "@spellwake/application-contracts";
import type { OpeningLoad } from "../data/opening-load";
import { tablePerspective } from "./table-model";

export function loadingRows(ids: readonly string[], viewer?: string) {
  if (ids.length === 0) return { far: [], near: [] };
  const { slots } = tablePerspective(ids, viewer ?? "");
  const row = (top: boolean) =>
    slots
      .filter((slot) => slot.top === top)
      .sort((a, b) => a.colOffset - b.colOffset)
      .map((slot) => slot.seatId);
  return { far: row(true), near: row(false) };
}

/** The renderer can report full transfer before the room can actually be shown. */
export function roomProgress(fraction: number, loaded: boolean) {
  if (loaded) return 100;
  if (!Number.isFinite(fraction)) return 0;
  return Math.max(0, Math.min(99, Math.floor(fraction * 100)));
}

export function sharedOpeningReady(
  seats: TableOpening["seats"],
  status: OpeningLoad,
) {
  return seats.every(
    (seat) => !!seat.aiTier || status.progress[seat.seatId] === 100,
  );
}

export const readyMotionMs = 425;

/** Allow the room's bounded retry path to recover a stalled transfer or shader
 * link within the two-minute reservation. Never report readiness on a timer. */
export function watchOpeningProgress(progress: number, stalled: () => void, delayMs = 30_000) {
  if (progress >= 100) return () => {};
  const timer = setTimeout(stalled, delayMs);
  return () => clearTimeout(timer);
}
