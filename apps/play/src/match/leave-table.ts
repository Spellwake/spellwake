import type { ReadyMatch } from "./match-sources";

// sendAction can resolve without sending (lost stream) or without an ACK.
// Only the acknowledgement authorizes leaving. Never replay a concession.
export async function concedeAndLeave(
  table: Pick<ReadyMatch, "connectionState" | "commandPending" | "sendAction" | "onLeave">,
): Promise<boolean> {
  if (table.connectionState !== "live" || table.commandPending) return false;
  let accepted = false;
  try {
    await table.sendAction({ kind: "concede" }, () => {
      accepted = true;
      table.onLeave();
    });
  } catch {
    // The request may have committed before the connection failed.
  }
  return accepted;
}
