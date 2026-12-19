// ADB reverse can serve loopback while the emulator is still switching networks.
// Chrome cancels in-flight module loads when the default network changes.
export async function waitForAndroidNetwork(
  probe: () => Promise<boolean>,
  pause = () => new Promise<void>((resolve) => setTimeout(resolve, 1000)),
) {
  let consecutive = 0;
  for (let attempt = 0; attempt < 45; attempt++) {
    if (attempt) await pause();
    consecutive = (await probe()) ? consecutive + 1 : 0;
    if (consecutive === 6) return;
  }
  throw Error("Android Chrome never reached a stable online state");
}

export function interruptedAndroidAsset(
  origin: string,
  url: string,
  resource: string,
  error?: string,
) {
  return (
    error === "net::ERR_NETWORK_CHANGED" &&
    new URL(url).origin === new URL(origin).origin &&
    ["document", "script", "stylesheet"].includes(resource)
  );
}
