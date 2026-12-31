import { useCallback, useEffect, useRef, useState } from "react";
import type { TableOpening } from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import type { OpeningLoad } from "../../data/opening-load";
import {
  readyMotionMs,
  roomProgress,
  sharedOpeningReady,
} from "../../match/opening-load";

/** Owned by the opening keyed to one game. Only the server can end preparation. */
export function useOpeningLoad(
  opening: TableOpening,
  reserved: boolean,
  motion: boolean,
  refresh: (() => void) | undefined,
  onCanceled: (gameId: string) => void,
) {
  const { services } = useAccount();
  const [fraction, update] = useState(0);
  const setFraction = useCallback((value: number) => {
    if (Number.isFinite(value)) update((previous) => Math.max(previous, value));
  }, []);
  const [loaded, setLoaded] = useState(false);
  const [status, setStatus] = useState<OpeningLoad | null>(null);
  const [retrying, setRetrying] = useState(false);
  const [released, setReleased] = useState(false);
  const progress = roomProgress(fraction, loaded);
  const latest = useRef({ progress, refresh });
  useEffect(() => {
    latest.current = { progress, refresh };
  }, [progress, refresh]);

  const { gameId, preparing } = opening;
  const sync = reserved && preparing ? services?.openingLoad : undefined;
  const complete = status !== null && sharedOpeningReady(opening.seats, status);

  // Restart immediately on successful renderer load. A missed report retries
  // while the session query independently checks for release or cancellation.
  useEffect(() => {
    if (!sync || complete) return;
    const controller = new AbortController();
    let timer: number | undefined;
    const poll = async () => {
      const signal = AbortSignal.any([
        controller.signal,
        AbortSignal.timeout(8000),
      ]);
      const result = await sync(gameId, latest.current.progress, signal).catch(
        () => null,
      );
      if (controller.signal.aborted) return;
      if (result?.canceled) {
        onCanceled(gameId);
        return;
      }
      setRetrying(!result);
      if (result) setStatus(result);
      timer = window.setTimeout(poll, loaded || !result ? 1000 : 400);
    };
    void poll();
    return () => {
      controller.abort();
      window.clearTimeout(timer);
    };
  }, [sync, gameId, complete, loaded, onCanceled]);

  useEffect(() => {
    if (complete && preparing) latest.current.refresh?.();
  }, [complete, preparing]);

  const chooserIsAi = Boolean(
    opening.seats.find((seat) => seat.seatId === opening.chooserSeatId)?.aiTier,
  );
  useEffect(() => {
    if (!loaded || released || preparing) return;
    if (!motion || !reserved || (opening.firstSeatId && !chooserIsAi)) {
      setReleased(true);
      return;
    }
    const timeout = window.setTimeout(() => setReleased(true), readyMotionMs);
    return () => window.clearTimeout(timeout);
  }, [loaded, released, preparing, motion, reserved, opening.firstSeatId, chooserIsAi]);

  return {
    setFraction,
    setLoaded,
    progress,
    status,
    released,
    retrying: preparing && (!sync || retrying),
  };
}
