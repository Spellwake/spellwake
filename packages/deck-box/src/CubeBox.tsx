import { useEffect, useRef, useState, type ReactElement } from "react";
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
  trimMode = "sampled",
  onInspect,
  className,
  stageClassName,
  statusClassName,
}: CubeBoxProps): ReactElement {
  const host = useRef<HTMLSpanElement>(null);
  const lifetime = useRef<ViewportResource<CubeBoxMotion> | null>(null);
  const isOpen = useRef(false);
  const faceArtRef = useRef(faceArt);
  faceArtRef.current = faceArt;
  const trimModeRef = useRef(trimMode);
  trimModeRef.current = trimMode;
  const [status, setStatus] = useState<"loading" | "ready" | "error">(
    "loading",
  );

  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const resource = createViewportResource<CubeBoxMotion>({
      load: async (signal) => {
        const { mountCubeBoxMotion } = await import("./cube-box-motion");
        signal.throwIfAborted();
        return mountCubeBoxMotion(element, modelUrl, {
          faceArt: faceArtRef.current,
          trimMode: trimModeRef.current,
          signal,
        });
      },
      onLoading: () => setStatus("loading"),
      onReady: (handle) => {
        handle.setTrimMode(trimModeRef.current);
        handle.setFaceArt(faceArtRef.current);
        handle.setOpen(isOpen.current);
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
      { rootMargin: "120px" },
    );
    observer.observe(element);
    return () => {
      observer.disconnect();
      resource.dispose();
      lifetime.current = null;
    };
  }, [modelUrl]);

  useEffect(() => {
    lifetime.current?.current()?.setFaceArt(faceArt);
  }, [faceArt]);

  useEffect(() => {
    lifetime.current?.current()?.setTrimMode(trimMode);
  }, [trimMode]);

  function open(value: boolean): void {
    isOpen.current = value;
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
      <span className={stageClassName} ref={host} aria-hidden="true" />
      {status !== "ready" && (
        <span className={statusClassName} role="status">
          {status === "error"
            ? "Preview unavailable · Open cube"
            : "Loading cube box…"}
        </span>
      )}
    </button>
  );
}
