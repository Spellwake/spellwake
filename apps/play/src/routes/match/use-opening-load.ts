import { useCallback, useEffect, useRef, useState } from "react";
import type { TableOpening } from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import type { OpeningLoad } from "../../data/opening-load";
import {
  peerWaitMs,
  readyMotionMs,
  roomProgress,
  sharedOpeningReady,
} from "../../match/opening-load";

/** Owned by the opening keyed to one game. Never gate an admitted game or a reconnect. */
export function useOpeningLoad(
  opening: TableOpening,
  reserved: boolean,
  motion: boolean,
) {
  const { services } = useAccount();
  const [fraction, update] = useState(0);
  const setFraction = useCallback((value: number) => {
    if (Number.isFinite(value)) update((previous) => Math.max(previous, value));
  }, []);
  const [loaded, setLoaded] = useState(false);
  const [status, setStatus] = useState<OpeningLoad | null>(null);
  const [unavailable, setUnavailable] = useState(false);
  const [expired, setExpired] = useState(false);
  const [released, setReleased] = useState(false);
  const progress = roomProgress(fraction, loaded);
  const latest = useRef(progress);
  useEffect(() => {
    latest.current = progress;
  }, [progress]);

  const sync =
    reserved &&
    !opening.fromPreviousGame &&
    !opening.firstSeatId &&
    opening.seats.filter((seat) => !seat.aiTier).length > 1
      ? services?.openingLoad
      : undefined;
  const gameId = opening.gameId;
  const complete = status !== null && sharedOpeningReady(opening.seats, status);

  // One request at a time. A slow or older client cannot hold the table indefinitely.
  useEffect(() => {
    if (!sync || expired || complete || unavailable || released) return;
    const controller = new AbortController();
    let timer: number | undefined;
    const poll = async () => {
      const sent = latest.current;
      const result = await sync(gameId, sent, controller.signal).catch(
        () => null,
      );
      if (controller.signal.aborted) return;
      if (!result) {
        setUnavailable(true);
        return;
      }
      setStatus(result);
      timer = window.setTimeout(
        poll,
        latest.current === 100 && sent < 100 ? 0 : 400,
      );
    };
    void poll();
    return () => {
      controller.abort();
      window.clearTimeout(timer);
    };
  }, [sync, gameId, complete, expired, unavailable, released]);

  useEffect(() => {
    if (!loaded || !sync || released || complete || unavailable) return;
    const timeout = window.setTimeout(() => setExpired(true), peerWaitMs);
    return () => window.clearTimeout(timeout);
  }, [loaded, sync, released, complete, unavailable]);

  useEffect(() => {
    if (!loaded || released || (sync && !complete && !expired && !unavailable))
      return;
    if (!motion || !reserved || opening.firstSeatId) {
      setReleased(true);
      return;
    }
    const timeout = window.setTimeout(() => setReleased(true), readyMotionMs);
    return () => window.clearTimeout(timeout);
  }, [
    loaded,
    released,
    sync,
    complete,
    expired,
    unavailable,
    motion,
    reserved,
    opening.firstSeatId,
  ]);

  return { setFraction, setLoaded, progress, status, released };
}
