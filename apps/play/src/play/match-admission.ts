import type { ActiveSyncEventSummary } from "@spellwake/application-contracts";
import { desktopUpdater, type UpdatePhase } from "./desktop-update";
import { version } from "../../../../src-tauri/tauri.conf.json";

export const playVersion = version;

export type UpdateNotice =
  | "web-required"
  | "desktop-required"
  | "manual-required"
  | "tournament-active"
  | Exclude<UpdatePhase, "current" | "unchecked">
  | "installed";

declare global {
  interface WindowEventMap {
    "spellwake:update-needed": CustomEvent<UpdateNotice>;
  }
}

export function explainUpdate(
  detail: UpdateNotice = desktopUpdater
    ? "desktop-required"
    : import.meta.env.MODE === "tauri"
      ? "manual-required"
      : "web-required",
) {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent("spellwake:update-needed", { detail }));
}

let registration: ServiceWorkerRegistration | undefined;
let documentEntry: string | undefined;
export function trackWebRelease(value: ServiceWorkerRegistration | undefined, entry?: string) {
  registration = value;
  documentEntry = entry;
}

// Navigations use network HTML. After a reload the page can already run the
// staged build while an older tab keeps the previous worker in control.
function matchesStagedBuild(worker: ServiceWorker, entry: string) {
  return new Promise<boolean>((resolve) => {
    const { port1, port2 } = new MessageChannel();
    const finish = (matches: boolean) => {
      clearTimeout(timeout);
      port1.close();
      resolve(matches);
    };
    const timeout = setTimeout(() => finish(false), 1500);
    port1.onmessage = ({ data }) => finish(data === true);
    port1.onmessageerror = () => finish(false);
    try {
      worker.postMessage({ type: "spellwake:check-entry", entry }, [port2]);
    } catch {
      port2.close();
      finish(false);
    }
  });
}

let writes = 0;
export function trackWrite() {
  writes++;
  return () => {
    writes--;
  };
}

export function hasPendingWrite() {
  return writes > 0;
}

export function hasTournamentSeat(
  event: ActiveSyncEventSummary | null | undefined,
) {
  return (
    !!event &&
    event.tournamentStructure !== "single_match" &&
    (event.participantId !== null || (event.isHost && event.hostIsSpectator))
  );
}

const lobbyAction = /^\/v1\/events\/([^/]+)\/(start|ready)$/;

/** Only a live commitment to this exact tournament can outlast a release. */
export async function continuesTournament(
  path: string,
  readEvent: () => Promise<ActiveSyncEventSummary | null>,
) {
  const eventId = lobbyAction.exec(path)?.[1];
  if (!eventId) return false;
  const event = await readEvent();
  return event?.eventId === eventId && hasTournamentSeat(event);
}

/** A claimed queue seat is already committed. Its automatic room ready, game
 * commands, reconnects, sideboarding, draft picks and exits must keep working. */
export function isNewAdmission(method: string, path: string, body: unknown) {
  if (method !== "POST") return false;
  const input = body as Record<string, unknown> | undefined;
  if (path === "/v1/queue" || path === "/v1/events") return true;
  if (
    /^\/v1\/events\/([^/]+\/join|limited\/[^/]+\/enroll|swiss\/[^/]+\/register)$/.test(
      path,
    )
  )
    return true;
  const action = lobbyAction.exec(path)?.[2];
  if (action === "ready") return input?.ready === true;
  return !!action;
}

export async function admissionBlock(
  updater = desktopUpdater,
  web = registration,
): Promise<UpdateNotice | null> {
  if (web?.active && web.waiting) {
    const staged = web.waiting;
    if (
      !documentEntry ||
      !(await matchesStagedBuild(staged, documentEntry)) ||
      web.waiting !== staged
    ) return "web-required";
  }
  if (!updater) return null;
  await updater.refresh(true);
  const phase = updater.snapshot();
  if (phase === "current") return null;
  return phase === "unchecked" ? "unavailable" : phase;
}
