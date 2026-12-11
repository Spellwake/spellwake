import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import type { BoxAppearance } from "./box-appearance";
import type { BoxMotion } from "./box-motion";
import {
  captureBoxSnapshot,
  getBoxSnapshot,
  setBoxSnapshot,
} from "./box-snapshot-cache";
import type { BoxView } from "./box-view";
import {
  createViewportResource,
  type ViewportResource,
} from "./viewport-resource";

export type DeckBoxProps = {
  name: string;
  appearance: BoxAppearance;
  modelUrl: string;
  /** Public folder the host serves the leather maps, mana symbols and mark from. */
  artworkUrl: string;
  onInspect: () => void;
  view?: BoxView | undefined;
  className?: string;
  stageClassName?: string;
  statusClassName?: string;
};

/** Accessible collection trigger around the approved, viewport-bounded 3D renderer. */
export function DeckBox({
  name,
  appearance,
  modelUrl,
  artworkUrl,
  onInspect,
  view,
  className,
  stageClassName,
  statusClassName,
}: DeckBoxProps): ReactElement {
  const host = useRef<HTMLSpanElement>(null);
  const lifetime = useRef<ViewportResource<BoxMotion> | null>(null);
  const hoverMountTimer = useRef<number | null>(null);
  const isOpen = useRef(false);
  const appearanceRef = useRef(appearance);
  appearanceRef.current = appearance;
  const [status, setStatus] = useState<"loading" | "ready" | "error">(
    "loading",
  );
  const [hasPainted, setHasPainted] = useState(false);
  const azimuth = view?.azimuth;
  const elevation = view?.elevation;
  const appearanceKey = useMemo(
    () => JSON.stringify(appearance),
    [appearance],
  );
  const lastAppliedAppearanceKey = useRef<string | null>(null);
  const snapshotKey = useMemo(
    () =>
      `deck|${modelUrl}|${azimuth ?? ""}|${elevation ?? ""}|${appearanceKey}`,
    [modelUrl, azimuth, elevation, appearanceKey],
  );
  const snapshotKeyRef = useRef(snapshotKey);
  snapshotKeyRef.current = snapshotKey;
  const [cachedSnapshot, setCachedSnapshot] = useState<string | null>(() =>
    getBoxSnapshot(snapshotKey),
  );
  // When a cached resting snapshot already exists, stay on the 0ms <img> until
  // the user hovers or focuses this box so returning to Decks mounts 0 WebGL scenes.
  const [wants3D, setWants3D] = useState<boolean>(
    () => !getBoxSnapshot(snapshotKey),
  );
  useEffect(() => {
    const snap = getBoxSnapshot(snapshotKey);
    setCachedSnapshot(snap);
    if (!snap) setWants3D(true);
  }, [snapshotKey]);

  useEffect(() => {
    if (!wants3D) {
      setHasPainted(false);
      setStatus("ready");
      return;
    }
    setHasPainted(false);
    const element = host.current;
    if (!element) return;
    let initialAppearanceKey = "";
    let snapshotTimer: number | null = null;
    const scheduleSnapshot = (): void => {
      if (isOpen.current) return;
      if (getBoxSnapshot(snapshotKeyRef.current)) return;
      if (snapshotTimer !== null) window.clearTimeout(snapshotTimer);
      snapshotTimer = window.setTimeout(() => {
        snapshotTimer = null;
        if (isOpen.current || getBoxSnapshot(snapshotKeyRef.current)) return;
        const url = captureBoxSnapshot(element);
        if (url) {
          setBoxSnapshot(snapshotKeyRef.current, url);
          setCachedSnapshot(url);
        }
      }, 120);
    };
    const resource = createViewportResource<BoxMotion>({
      parallel: false,
      load: async (signal) => {
        const { mountBoxMotion } = await import("./box-motion");
        signal.throwIfAborted();
        const initialAppearance = appearanceRef.current;
        initialAppearanceKey = JSON.stringify(initialAppearance);
        return mountBoxMotion(element, modelUrl, {
          artworkUrl,
          collection: true,
          appearance: initialAppearance,
          view:
            azimuth !== undefined && elevation !== undefined
              ? { azimuth, elevation }
              : undefined,
          signal,
          onDraw: () => {
            setHasPainted(true);
            scheduleSnapshot();
          },
        });
      },
      onLoading: () => {
        setStatus("loading");
        setHasPainted(false);
      },
      onReady: (handle) => {
        // Avoid a redundant full 1024x2048 texture repaint if appearance did not change during load.
        const currentKey = JSON.stringify(appearanceRef.current);
        lastAppliedAppearanceKey.current = currentKey;
        if (currentKey !== initialAppearanceKey) {
          handle.setAppearance(appearanceRef.current);
        }
        if (isOpen.current) handle.setOpen(true);
        setStatus("ready");
      },
      onError: (error) => {
        console.error("Unable to load collection box.", error);
        setStatus("error");
      },
    });
    lifetime.current = resource;
    const observer = new IntersectionObserver(
      (entries) => {
        const entry = entries.find((candidate) => candidate.target === element);
        if (entry) resource.setVisible(entry.isIntersecting);
      },
      { rootMargin: "280px" },
    );
    observer.observe(element);
    return () => {
      if (snapshotTimer !== null) window.clearTimeout(snapshotTimer);
      observer.disconnect();
      resource.dispose();
      lifetime.current = null;
    };
  }, [wants3D, modelUrl, artworkUrl, azimuth, elevation]);

  useEffect(() => {
    if (lastAppliedAppearanceKey.current === appearanceKey) return;
    const handle = lifetime.current?.current();
    if (!handle) return;
    lastAppliedAppearanceKey.current = appearanceKey;
    handle.setAppearance(appearanceRef.current);
  }, [appearanceKey]);

  useEffect(() => {
    return () => {
      if (hoverMountTimer.current !== null) {
        window.clearTimeout(hoverMountTimer.current);
      }
    };
  }, []);

  function open(value: boolean): void {
    isOpen.current = value;
    if (hoverMountTimer.current !== null) {
      window.clearTimeout(hoverMountTimer.current);
      hoverMountTimer.current = null;
    }
    if (value && !wants3D) {
      // Short hover intent delay so sweeping cursor across cached boxes does not
      // queue 3D mounts for boxes the pointer immediately left.
      hoverMountTimer.current = window.setTimeout(() => {
        hoverMountTimer.current = null;
        if (isOpen.current) setWants3D(true);
      }, 90);
      return;
    }
    lifetime.current?.current()?.setOpen(value);
  }

  return (
    <button
      type="button"
      className={className}
      aria-label={`Inspect ${name}`}
      onPointerEnter={(event) => {
        if (event.pointerType !== "touch") open(true);
      }}
      onPointerLeave={() => open(false)}
      onFocus={() => open(true)}
      onBlur={() => open(false)}
      onClick={onInspect}
    >
      <span
        className={stageClassName}
        ref={host}
        aria-hidden="true"
        style={{ position: "relative" }}
      >
        {!hasPainted && cachedSnapshot && (
          <img
            src={cachedSnapshot}
            alt=""
            draggable={false}
            style={{
              position: "absolute",
              inset: 0,
              width: "100%",
              height: "100%",
              objectFit: "contain",
              pointerEvents: "none",
            }}
          />
        )}
      </span>
      {!hasPainted && !cachedSnapshot && (
        <span className={statusClassName} role="status">
          {status === "error"
            ? "Preview unavailable · Open deck"
            : "Loading deck box…"}
        </span>
      )}
    </button>
  );
}
