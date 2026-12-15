import {
  useEffect,
  useId,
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
  assetBaseUrl: string;
  trimMode?: CubeTrimMode;
  /** Omit for a focusable, non-navigating preview in Draft rules. */
  onInspect?: () => void;
  className?: string;
  stageClassName?: string;
  statusClassName?: string;
};

/** Accessible cube shelf trigger around the viewport-bounded 3D leather Cube case renderer. */
export function CubeBox(props: CubeBoxProps): ReactElement {
  // Bind each drawing surface to one appearance. A late frame from a previous
  // request can never populate the selected artwork's snapshot.
  const snapshotKey = cubeBoxSnapshotKey(props.assetBaseUrl, props.faceArt, props.trimMode);
  return <MountedCubeBox key={snapshotKey} {...props} snapshotKey={snapshotKey} />;
}

function MountedCubeBox({
  snapshotKey,
  name,
  faceArt,
  assetBaseUrl,
  trimMode = DEFAULT_CUBE_TRIM,
  onInspect,
  className,
  stageClassName,
  statusClassName,
}: CubeBoxProps & { snapshotKey: string }): ReactElement {
  const statusId = useId();
  const host = useRef<HTMLSpanElement>(null);
  const lifetime = useRef<ViewportResource<CubeBoxMotion> | null>(null);
  const hoverMountTimer = useRef<number | null>(null);
  const isOpen = useRef(false);
  const [status, setStatus] = useState<"loading" | "ready" | "error">(
    "loading",
  );
  const [hasPainted, setHasPainted] = useState(false);
  const [cachedSnapshot, setCachedSnapshot] = useState<string | null>(() =>
    getBoxSnapshot(snapshotKey),
  );
  // Render cached snapshot immediately and only mount the 3D scene on hover/focus.
  const [wants3D, setWants3D] = useState<boolean>(
    () => !getBoxSnapshot(snapshotKey),
  );
  useEffect(() => {
    if (!wants3D) {
      setHasPainted(false);
      setStatus("ready");
      return;
    }
    setHasPainted(false);
    const element = host.current;
    if (!element) return;
    // Resizing a canvas clears it. Read the closed frame in the same draw
    // callback so a later resize can't put a transparent frame in the cache.
    let capturing = false;
    const saveSnapshot = async (signal: AbortSignal): Promise<void> => {
      if (isOpen.current || element.dataset.openProgress !== "0.0000") return;
      const key = snapshotKey;
      if (capturing || getBoxSnapshot(key)) return;
      capturing = true;
      const url = await captureBoxSnapshot(element, BOX_SNAPSHOT_WIDTH);
      capturing = false;
      if (url && !signal.aborted) {
        setBoxSnapshot(key, url);
        setCachedSnapshot(url);
      }
    };
    const resource = createViewportResource<CubeBoxMotion>({
      parallel: false,
      load: async (signal) => {
        const { mountCubeBoxMotion } = await import("./cube-box-motion");
        signal.throwIfAborted();
        return mountCubeBoxMotion(element, assetBaseUrl, {
          faceArt,
          trimMode,
          signal,
          onDraw: (cacheable) => {
            if (signal.aborted) return;
            setHasPainted(true);
            if (cacheable) void saveSnapshot(signal);
          },
        });
      },
      onLoading: () => {
        setStatus("loading");
        setHasPainted(false);
      },
      onReady: (handle) => {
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
  }, [wants3D, assetBaseUrl]);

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
