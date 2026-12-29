import type { TradeSession } from "@spellwake/application-contracts";

type Version = Pick<TradeSession, "id" | "revision" | "state">;

/** A poll started before a write can arrive after its acknowledgment. */
export function latestTrade<T extends Version>(
  current: T | null,
  incoming: T,
): T {
  if (!current || current.id !== incoming.id) return incoming;
  if (
    current.state !== "active" ||
    BigInt(current.revision) > BigInt(incoming.revision)
  )
    return current;
  return incoming;
}
