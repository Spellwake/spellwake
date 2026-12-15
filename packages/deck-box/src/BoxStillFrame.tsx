import { useEffect, useState, type ReactElement } from "react";
import { getBoxSnapshot } from "./box-snapshot-cache";

/** Key each passive preview by its snapshot so a changed selection never paints the previous card. */
export function BoxStillFrame({
  snapshotKey,
  className,
  render,
}: {
  snapshotKey: string;
  className: string | undefined;
  render: () => Promise<string | null>;
}): ReactElement {
  const [src, setSrc] = useState(() => getBoxSnapshot(snapshotKey));
  useEffect(() => {
    if (src) return;
    let cancelled = false;
    void render().then((url) => {
      if (!cancelled && url) setSrc(url);
    });
    return () => {
      cancelled = true;
    };
  }, [src, render]);

  if (src) {
    return (
      <img
        src={src}
        alt=""
        aria-hidden="true"
        className={className}
        data-box-still="ready"
      />
    );
  }

  return (
    <span
      aria-hidden="true"
      className={className}
      data-box-still="loading"
      style={{
        display: "inline-block",
        borderRadius: "4px",
        background:
          "linear-gradient(160deg, rgba(255,255,255,0.08) 0%, rgba(255,255,255,0.02) 100%)",
        border: "1px solid rgba(255,255,255,0.09)",
      }}
    />
  );
}
