import { isTauri } from "@tauri-apps/api/core";

/** Open an external URL in the system browser on native hosts, or a new tab on web. */
export async function openExternalUrl(url: string): Promise<void> {
  if (isTauri()) {
    try {
      const { openUrl } = await import("@tauri-apps/plugin-opener");
      await openUrl(url);
      return;
    } catch {
      // Fall back to browser window open if native opener is unavailable.
    }
  }
  window.open(url, "_blank", "noopener,noreferrer");
}
