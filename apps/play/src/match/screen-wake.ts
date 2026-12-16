/** A visible table can keep a phone awake. Release even a late grant on exit. */
export function keepTableAwake(wakeLock: WakeLock, page: Document) {
  let held: WakeLockSentinel | undefined;
  let generation = 0;
  const sync = () => {
    const attempt = ++generation;
    if (page.visibilityState !== "visible") {
      void held?.release().catch(() => {});
      held = undefined;
      return;
    }
    if (held && !held.released) return;
    void wakeLock
      .request("screen")
      .then((lock) => {
        if (attempt === generation) held = lock;
        else void lock.release().catch(() => {});
      })
      .catch(() => {
        // Power saving or browser policy can decline the request.
      });
  };
  page.addEventListener("visibilitychange", sync);
  sync();
  return () => {
    page.removeEventListener("visibilitychange", sync);
    generation++;
    void held?.release().catch(() => {});
  };
}
