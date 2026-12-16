import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import {
  skipToken,
  useIsMutating,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useLocation, useMatch, useNavigation } from "react-router-dom";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import type { DesktopUpdater } from "../../play/desktop-update";
import {
  explainUpdate,
  hasPendingWrite,
  type UpdateNotice,
} from "../../play/match-admission";
import { playerIsIdle, updateDestination } from "../../play/update-safety";
import { UpdateDialog, type RestartPrompt } from "./UpdateDialog";

const countdownMs = 10_000;
const laterMs = 5 * 60_000;

// The hub stays mounted between rounds and after the last table finishes.
// Observe its own poll without issuing a second request or treating a gap
// between pairings as the end of the tournament.
function useFinalStandings(accountId: string | null) {
  const eventId = useMatch("/events/:eventId/hub")?.params.eventId;
  const { data } = useQuery<{
    event: {
      id: string;
      state: string;
      tournament_structure: string;
      host_account_id?: string;
    };
    participants: { account_id?: string; is_self?: boolean }[];
  } | null>({
    queryKey: ["event-detail", eventId, accountId ?? "anon"],
    queryFn: skipToken,
  });
  if (!eventId || !accountId || !data) return false;
  const { event, participants } = data;
  return (
    event.id === eventId &&
    event.state === "completed" &&
    !!event.tournament_structure &&
    event.tournament_structure !== "single_match" &&
    (event.host_account_id === accountId ||
      participants.some(
        (seat) => seat.is_self || seat.account_id === accountId,
      ))
  );
}

function otherDialogOpen() {
  // Exempt only the restart prompt itself from the final safety check.
  return Array.from(
    document.querySelectorAll(
      '[role="dialog"], dialog[open], [aria-modal="true"]',
    ),
  ).some((dialog) => !dialog.querySelector("[data-restart-prompt]"));
}

export function DesktopUpdates({
  updater,
  browsing,
  notice,
}: {
  updater: DesktopUpdater;
  browsing: boolean;
  notice: UpdateNotice | null;
}) {
  const phase = useSyncExternalStore(updater.subscribe, updater.snapshot);
  const { state, services, isCurrentSession } = useAccount();
  const session = state.status === "ready" ? state.session : null;
  const location = useLocation();
  const finalStandings = useFinalStandings(session?.accountId ?? null);
  const canPromptHere =
    finalStandings || (browsing && updateDestination(location.pathname));
  const navigation = useNavigation();
  const client = useQueryClient();
  const mutations = useIsMutating();
  const [prompt, setPrompt] = useState<RestartPrompt | null>(null);
  const [checking, setChecking] = useState(false);
  const deferredUntil = useRef(0);

  useEffect(() => {
    const refresh = () => {
      void updater.refresh();
    };
    const resume = () => {
      if (!document.hidden) refresh();
    };
    refresh();
    const timer = window.setInterval(refresh, 5 * 60_000);
    window.addEventListener("online", refresh);
    window.addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", resume);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("online", refresh);
      window.removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", resume);
    };
  }, [updater]);

  useEffect(() => {
    if (phase === "install-failed") explainUpdate("install-failed");
    if (phase === "restart") explainUpdate("installed");
  }, [phase]);

  useEffect(() => {
    if (
      notice === "downloading" &&
      (phase === "ready" || phase === "download-failed")
    )
      explainUpdate(phase);
  }, [notice, phase]);

  useLayoutEffect(() => {
    // A new attempt to play should never leave the player waiting out Later.
    if (notice === "ready") deferredUntil.current = 0;
    if (
      phase !== "ready" ||
      notice ||
      !canPromptHere ||
      mutations ||
      !session?.accountId ||
      !services ||
      navigation.state !== "idle" ||
      location.search ||
      location.hash
    )
      return;

    const accountId = session.accountId;
    const controller = new AbortController();
    let timer: number;
    let generation = 0;
    const idle = () =>
      !controller.signal.aborted &&
      isCurrentSession(session) &&
      !document.hidden &&
      document.hasFocus() &&
      navigator.onLine &&
      window.location.pathname === location.pathname &&
      !window.location.search &&
      !window.location.hash &&
      !client.isMutating() &&
      !hasPendingWrite() &&
      !otherDialogOpen() &&
      !document.activeElement?.matches(
        "input, textarea, select, [contenteditable]",
      );
    const serverIdle = async () => {
      const token = await ownerBearer(services, session);
      const signal = AbortSignal.any([
        controller.signal,
        AbortSignal.timeout(30_000),
      ]);
      return idle() && playerIsIdle(services.api, token, accountId, signal);
    };
    const schedule = (delay: number) => {
      if (controller.signal.aborted || updater.snapshot() !== "ready") return;
      window.clearTimeout(timer);
      timer = window.setTimeout(
        () => {
          void attempt(generation);
        },
        Math.max(delay, deferredUntil.current - Date.now()),
      );
    };
    const attempt = async (start: number) => {
      const unchanged = () => start === generation && idle();
      if (
        !unchanged() ||
        !(await serverIdle().catch(() => false)) ||
        !unchanged()
      ) {
        if (start === generation) schedule(30_000);
        return;
      }
      let started = false;
      const restart = () => {
        if (started || start !== generation || controller.signal.aborted)
          return;
        started = true;
        window.clearTimeout(timer);
        setChecking(true);
        void updater.installWhenSafe(serverIdle, unchanged).finally(() => {
          if (start !== generation || controller.signal.aborted) return;
          setChecking(false);
          setPrompt(null);
          schedule(30_000);
        });
      };
      setPrompt({
        deadline: Date.now() + countdownMs,
        restart,
        postpone: () => {
          deferredUntil.current = Date.now() + laterMs;
          postpone();
        },
      });
      timer = window.setTimeout(restart, countdownMs);
    };
    const postpone = () => {
      generation++;
      setPrompt(null);
      setChecking(false);
      schedule(15_000);
    };
    const activity = (event: Event) => {
      // showModal itself moves focus off the previously active control.
      if (event.type === "blur" && event.target !== window) return;
      // The dialog owns its buttons, focus traversal, Escape and backdrop.
      if (
        event.target instanceof Element &&
        event.target.closest("dialog")?.querySelector("[data-restart-prompt]")
      )
        return;
      postpone();
    };
    const events = [
      "pointerdown",
      "keydown",
      "wheel",
      "blur",
      "offline",
      "visibilitychange",
    ];
    for (const event of events) window.addEventListener(event, activity, true);
    schedule(5_000);
    return () => {
      controller.abort();
      generation++;
      window.clearTimeout(timer);
      setPrompt(null);
      setChecking(false);
      for (const event of events)
        window.removeEventListener(event, activity, true);
    };
  }, [
    canPromptHere,
    client,
    isCurrentSession,
    location,
    mutations,
    navigation.state,
    notice,
    phase,
    services,
    session,
    updater,
  ]);
  return prompt ? <UpdateDialog prompt={prompt} checking={checking} /> : null;
}
