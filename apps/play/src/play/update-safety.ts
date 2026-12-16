import { queueEntrySchema } from "@spellwake/application-contracts";
import type { ApplicationApi } from "../data/application-api";

export function updateDestination(pathname: string) {
  return (
    /^\/(?:open-play|collection)\/(?:decks|tables)$/.test(pathname) ||
    pathname === "/league/events"
  );
}

/** Read through historical queue entries, then check the current session last.
 * Reserved tickets outlive their match, so the session owns that decision. */
export async function playerIsIdle(
  api: Pick<ApplicationApi, "queueState" | "readMyActiveSession">,
  bearer: string,
  accountId: string,
  signal: AbortSignal,
) {
  let cursor: string | null = null;
  while (!signal.aborted) {
    const page = await api.queueState(bearer, cursor, 100, signal);
    if (
      page.status !== "success" ||
      page.data.accountId !== accountId ||
      !Array.isArray(page.data.items)
    )
      return false;
    for (const item of page.data.items) {
      const entry = queueEntrySchema.safeParse(item);
      if (
        !entry.success ||
        entry.data.state === "queued" ||
        entry.data.state === "claimed"
      )
        return false;
    }
    const next = page.data.nextCursor;
    if (next === null) break;
    if (
      typeof next !== "string" ||
      !next ||
      (cursor && next <= cursor) ||
      next !== page.data.items.at(-1)?.id
    )
      return false;
    cursor = next;
  }
  if (signal.aborted) return false;
  const session = await api.readMyActiveSession(bearer, signal);
  return (
    !signal.aborted &&
    session.status === "success" &&
    session.data.activeMatch === null &&
    session.data.activeSyncEvent === null
  );
}
