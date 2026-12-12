import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { DEFAULT_CUBE_TRIM } from "./box-appearance";
import {
  captureBoxSnapshot,
  getBoxSnapshot,
  setBoxSnapshot,
} from "./box-snapshot-cache";
import { BOX_SNAPSHOT_WIDTH, cubeBoxSnapshotKey } from "./box-still";
import type { CubeTrimMode } from "./cube-art-palette";
import type { CubeBoxMotion } from "./cube-box-motion";
import {
  createViewportResource,
  type ViewportResource,
} from "./viewport-resource";

export type CubeBoxProps = {
  name: string;
  /** Showcase card artwork URL (automatically framed across the curved flap), or null for the Spellwake crest. */
  faceArt: string | null;
  modelUrl: string;
  trimMode?: CubeTrimMode;
  /** Omit for a focusable, non-navigating preview in Draft rules. */
  onInspect?: () => void;
  className?: string;
  stageClassName?: string;
  statusClassName?: string;
};

/** Accessible cube shelf trigger around the viewport-bounded 3D leather Cube case renderer. */
export function CubeBox({
  name,
  faceArt,
  modelUrl,
  trimMode = DEFAULT_CUBE_TRIM,
  onInspect,
  className,
  stageClassName,
  statusClassName,
}: CubeBoxProps): ReactElement {
  const statusId = useId();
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
    () => cubeBoxSnapshotKey(modelUrl, faceArt, trimMode),
    [modelUrl, trimMode, faceArt],
  );
  const snapshotKeyRef = useRef(snapshotKey);
  snapshotKeyRef.current = snapshotKey;
  const [cachedSnapshot, setCachedSnapshot] = useState<string | null>(() =>
    getBoxSnapshot(snapshotKey),
  );
  // Render cached snapshot immediately and only mount the 3D scene on hover/focus.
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
    let initialTrimMode: CubeTrimMode = trimModeRef.current;
    // Resizing a canvas clears it. Read the closed frame in the same draw
    // callback so a later resize can't put a transparent frame in the cache.
    const saveSnapshot = (): void => {
      if (isOpen.current || element.dataset.openProgress !== "0.0000") return;
      const key = snapshotKeyRef.current;
      if (getBoxSnapshot(key)) return;
      const url = captureBoxSnapshot(element, BOX_SNAPSHOT_WIDTH);
      if (url) {
        setBoxSnapshot(key, url);
        setCachedSnapshot(url);
      }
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
          onDraw: (cacheable) => {
            setHasPainted(true);
            if (cacheable) saveSnapshot();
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
      observer.disconnect();
      resource.dispose();
      lifetime.current = null;
    };
  }, [wants3D, modelUrl]);

  useEffect(() => {
    lifetime.current?.current()?.setFaceArt(faceArt);
  }, [faceArt]);

  useEffect(() => {
    lifetime.current?.current()?.setTrimMode(trimMode);
  }, [trimMode]);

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
      hoverMountTimer.current = window.setTimeout(() => {
        hoverMountTimer.current = null;
        if (isOpen.current) setWants3D(true);
      }, 90);
      return;
    }
    lifetime.current?.current()?.setOpen(value);
  }

  const showStatus = !hasPainted && !cachedSnapshot;
  const Container = onInspect ? "button" : "div";
  return (
    <Container
      {...(onInspect
        ? { type: "button" as const, onClick: onInspect }
        : { role: "img", tabIndex: 0 })}
      className={className}
      aria-label={onInspect ? `Inspect ${name}` : `${name} preview`}
      aria-describedby={showStatus ? statusId : undefined}
      onPointerEnter={(event) => {
        if (event.pointerType !== "touch") open(true);
      }}
      onPointerLeave={() => open(false)}
      onFocus={(event) => {
        if (event.currentTarget.matches(":focus-visible")) open(true);
      }}
      onBlur={() => open(false)}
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
      {showStatus && (
        <span
          id={statusId}
          className={statusClassName}
          data-state={status}
          role="status"
        >
          {status === "error"
            ? onInspect
              ? "Preview unavailable · Open cube"
              : "Preview unavailable"
            : "Loading cube box…"}
        </span>
      )}
    </Container>
  );
}
