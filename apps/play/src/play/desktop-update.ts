/** Keep the verified bytes in the native updater until the player can restart. */
export interface DesktopPackage {
  download(): Promise<void>;
  install(): Promise<void>;
  close(): Promise<void>;
}

export type UpdatePhase =
  | "unchecked"
  | "current"
  | "unavailable"
  | "downloading"
  | "download-failed"
  | "ready"
  | "installing"
  | "install-failed"
  | "restart";

export class DesktopUpdater {
  private phase: UpdatePhase = "unchecked";
  private listeners = new Set<() => void>();
  private checking: Promise<void> | undefined;
  private staged?: DesktopPackage;
  private nextCheck = 0;
  private required = false;

  constructor(
    private readonly check: () => Promise<DesktopPackage | null>,
    private readonly restart: () => Promise<void>,
  ) {}

  snapshot = () => this.phase;
  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  private set(phase: UpdatePhase) {
    this.phase = phase;
    for (const listener of this.listeners) listener();
  }

  /** Only the release lookup can delay admission. Never wait for the payload. */
  refresh(force = false): Promise<void> {
    if (this.checking) return this.checking;
    if (
      this.staged ||
      this.phase === "downloading" ||
      this.phase === "install-failed" ||
      this.phase === "restart" ||
      (!force && Date.now() < this.nextCheck)
    )
      return Promise.resolve();
    this.checking = this.lookup().finally(() => {
      this.checking = undefined;
    });
    return this.checking;
  }

  private async lookup() {
    this.nextCheck = Date.now() + 30_000;
    try {
      const candidate = await this.check();
      if (!candidate) {
        // A transient older response must never undo a known update requirement.
        this.set(this.required ? "download-failed" : "current");
        return;
      }
      this.required = true;
      this.set("downloading");
      void this.stage(candidate);
    } catch {
      this.set(this.required ? "download-failed" : "unavailable");
    }
  }

  private async stage(candidate: DesktopPackage) {
    try {
      await candidate.download();
      this.staged = candidate;
      this.set("ready");
    } catch {
      await candidate.close().catch(() => {});
      this.nextCheck = Date.now() + 60_000;
      this.set("download-failed");
    }
  }

  /** The last session check and synchronous UI fence precede the native call.
   * On Windows, starting the installer can terminate this process immediately. */
  async installWhenSafe(
    serverIdle: () => Promise<boolean>,
    stillIdle: () => boolean,
  ) {
    if (this.phase !== "ready" || !this.staged || !stillIdle()) return;
    const candidate = this.staged;
    if (
      !(await serverIdle().catch(() => false)) ||
      this.phase !== "ready" ||
      !stillIdle()
    )
      return;
    this.set("installing");
    try {
      await candidate.install();
    } catch {
      // Never loop a failed installer or repeat an elevation prompt.
      this.set("install-failed");
      return;
    } finally {
      await candidate.close().catch(() => {});
    }
    this.set("restart");
    await this.restart().catch(() => {});
  }
}

export const desktopUpdater =
  import.meta.env.MODE === "tauri" &&
  import.meta.env.VITE_DESKTOP_UPDATES === "true"
    ? new DesktopUpdater(
        async () => {
          const { check } = await import("@tauri-apps/plugin-updater");
          const update = await check({ timeout: 12_000 });
          return (
            update && {
              download: () => update.download(undefined, { timeout: 300_000 }),
              install: () => update.install(),
              close: () => update.close(),
            }
          );
        },
        async () => (await import("@tauri-apps/plugin-process")).relaunch(),
      )
    : null;
