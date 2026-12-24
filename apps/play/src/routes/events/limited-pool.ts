import { eventCardPoolKey } from "./event-card-inspection";
import type { EventCard } from "./event-types";

/** Draft pools group identical printings. Distinct finishes/printings stay separate. */
export type PoolCard = EventCard & { poolKey?: string };
export function poolKey(card: PoolCard) {
  return eventCardPoolKey(card);
}

export function movePoolCopies(
  source: readonly PoolCard[],
  key: string,
  count: number | "all",
) {
  const moved: PoolCard[] = [];
  const remaining: PoolCard[] = [];
  for (const card of source) {
    if (poolKey(card) === key && (count === "all" || moved.length < count))
      moved.push(card);
    else remaining.push(card);
  }
  return { moved, remaining, exhausted: !remaining.some((card) => poolKey(card) === key) };
}
