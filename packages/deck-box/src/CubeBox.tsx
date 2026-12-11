import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import {
  captureBoxSnapshot,
  getBoxSnapshot,
  setBoxSnapshot,
} from "./box-snapshot-cache";
import type { CubeTrimMode } from "./cube-art-palette";
import type { CubeBoxMotion } from "./cube-box-motion";
import {
  createViewportResource,
  type ViewportResource,
} from "./viewport-resource";

export type CubeBoxProps = {
  name: string;
  /** Showcase card artwork URL (2:1 cropped onto the lid wrap), or null for default wrap + 24k gold trim. */
  faceArt: string | null;
  modelUrl: string;
  trimMode?: CubeTrimMode;
  onInspect: () => void;
  className?: string;
  stageClassName?: string;
  statusClassName?: string;
};

/** Accessible cube shelf trigger around the viewport-bounded 3D Fat Pack Cube Box renderer. */
export function CubeBox({
  name,
  faceArt,
  modelUrl,
  trimMode = "gold",
  onInspect,
  className,
  stageClassName,
  statusClassName,
}: CubeBoxProps): ReactElement {
  const host = useRef<HTMLSpanElement>(null);
  const lifetime = useRef<ViewportResource<CubeBoxMotion> | null>(null);
  const hoverMountTimer = useRef<number | null>(null);
  const isOpen = useRef(false);
  const faceArtRef = useRef(faceArt);
  faceArtRef.current = faceArt;
  const trimModeRef = useRef(trimMode);
  trimModeRef.current = trimMode;
  const [status, setStatus] = useState<"loading" | "ready" | "error">(
    "loading",
  );
  const [hasPainted, setHasPainted] = useState(false);
  const snapshotKey = useMemo(
    () => `cube|${modelUrl}|${trimMode}|${faceArt ?? ""}`,
    [modelUrl, trimMode, faceArt],
  );
  const snapshotKeyRef = useRef(snapshotKey);
  snapshotKeyRef.current = snapshotKey;
  const [cachedSnapshot, setCachedSnapshot] = useState<string | null>(() =>
    getBoxSnapshot(snapshotKey),
  );
  // Stay on the instant cached snapshot until pointer hover or keyboard focus so
  // returning to Cubes mounts zero WebGL scenes.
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
    let initialFaceArt: string | null = null;
    let initialTrimMode: CubeTrimMode = "sampled";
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
    const resource = createViewportResource<CubeBoxMotion>({
      parallel: false,
      load: async (signal) => {
        const { mountCubeBoxMotion } = await import("./cube-box-motion");
        signal.throwIfAborted();
        initialFaceArt = faceArtRef.current;
        initialTrimMode = trimModeRef.current;
        return mountCubeBoxMotion(element, modelUrl, {
          faceArt: initialFaceArt,
          trimMode: initialTrimMode,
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
        if (trimModeRef.current !== initialTrimMode) {
          handle.setTrimMode(trimModeRef.current);
        }
        if (faceArtRef.current !== initialFaceArt) {
          handle.setFaceArt(faceArtRef.current);
        }
        if (isOpen.current) handle.setOpen(true);
        setStatus("ready");
      },
      onError: (error) => {
        console.error("Unable to load cube storage box.", error);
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
      if (hoverMountTimer.current !== null) {
        window.clearTimeout(hoverMountTimer.current);
        hoverMountTimer.current = null;
      }
      observer.disconnect();
      resource.dispose();
      lifetime.current = null;
    };
  }, [modelUrl, wants3D]);

  useEffect(() => {
    lifetime.current?.current()?.setFaceArt(faceArt);
  }, [faceArt]);

  useEffect(() => {
    lifetime.current?.current()?.setTrimMode(trimMode);
  }, [trimMode]);

  function open(value: boolean, deferMount = false): void {
    isOpen.current = value;
    if (hoverMountTimer.current !== null) {
      window.clearTimeout(hoverMountTimer.current);
      hoverMountTimer.current = null;
    }
    if (value && !wants3D) {
      if (deferMount) {
        hoverMountTimer.current = window.setTimeout(() => {
          hoverMountTimer.current = null;
          if (isOpen.current) setWants3D(true);
        }, 90);
      } else {
        setWants3D(true);
      }
    }
    lifetime.current?.current()?.setOpen(value);
  }

  return (
    <button
      type="button"
      className={className}
      aria-label={`Inspect ${name}`}
      onPointerEnter={(event) => {
        if (event.pointerType !== "touch") open(true, true);
      }}
      onPointerLeave={() => open(false)}
      onFocus={() => open(true, false)}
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
            ? "Preview unavailable · Open cube"
            : "Loading cube box…"}
        </span>
      )}
    </button>
  );
}
