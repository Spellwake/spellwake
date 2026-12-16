import type { ActiveMatchSummary } from "@spellwake/application-contracts";

// A hint for a cold Home Screen launch, never a source of authority. No
// snapshots, game actions, invites, auth data or URLs are persisted here.
const key = "spellwake.last-table.v1";

export function rememberTable(accountId: string, matchId: string) {
  try {
    localStorage.setItem(key, JSON.stringify({ accountId, matchId }));
  } catch {
    // If storage is disabled the normal rejoin dialog is still available.
  }
}

export function lastTable(accountId: string): string | null {
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? "null");
    return saved?.accountId === accountId && typeof saved.matchId === "string" ? saved.matchId : null;
  } catch {
    return null;
  }
}

export function forgetTable() {
  try {
    localStorage.removeItem(key);
  } catch {
    // Storage may have been revoked since the table opened.
  }
}

export function canResumeTable(last: string | null, match?: ActiveMatchSummary | null) {
  return !!last && match?.state === "active" && match.matchId === last && !match.opening;
}
