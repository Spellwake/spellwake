import { waitToReconnect } from "./connection-heartbeat";

/** Only side-effect-free checks may run here. The owner disposes the read
 * when the declaration, player, offer or authoritative view changes. */
export function followDecisionRead<T>(
  read: (signal: AbortSignal) => Promise<T | null>,
  receive: (answer: T | null) => void,
  network: EventTarget = typeof window === "undefined" ? new EventTarget() : window,
) {
  const controller = new AbortController();
  const { signal } = controller;
  void (async () => {
    for (let delay = 500; !signal.aborted; delay = Math.min(delay * 2, 12_000)) {
      let answer: T | null = null;
      try {
        answer = await read(AbortSignal.any([signal, AbortSignal.timeout(10_000)]));
      } catch {
        // A lost reply is distinct from a valid negative answer.
      }
      if (signal.aborted) return;
      receive(answer);
      if (answer !== null) return;
      await waitToReconnect(signal, delay, network);
    }
  })();
  return () => controller.abort();
}
