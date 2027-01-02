import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { LoadingShape } from "@spellwake/ui";
import * as s from "./market.css";

export type VirtualPickerEntry =
  | {
      readonly kind: "group";
      readonly key: string;
      readonly label: string;
    }
  | {
      readonly kind: "item";
      readonly key: string;
      readonly render: () => ReactElement;
    };

const ITEM_HEIGHT_DPX = 78;
const GROUP_HEIGHT_DPX = 32;
const ROW_GAP_DPX = 2;
const OVERSCAN_ROWS = 6;
const PREFETCH_BUFFER_ROWS = 6;
const SKELETON_COUNT = 3;

function readScale(): number {
  if (typeof window === "undefined" || typeof document === "undefined") {
    return 1;
  }
  const rootPx = parseFloat(
    window.getComputedStyle(document.documentElement).fontSize,
  );
  return Number.isFinite(rootPx) && rootPx > 0 ? rootPx / 16 : 1;
}

function findStartIndex(offsets: readonly number[], targetY: number): number {
  let low = 0;
  let high = offsets.length - 1;
  while (low < high) {
    const mid = (low + high + 1) >>> 1;
    if (offsets[mid]! <= targetY) low = mid;
    else high = mid - 1;
  }
  return low;
}

/**
 * Windowed virtualized infinite picker list matching ArtworkPane's
 * VirtualArtworkGrid: mounts only visible rows + overscan buffer, handles
 * grouped product headers cleanly, and triggers `loadMore` as the scroll
 * window approaches the end.
 */
export function VirtualPickerList({
  entries,
  resetKey,
  ariaLabel,
  loadMore,
  isLoadingMore = false,
  empty,
}: {
  entries: readonly VirtualPickerEntry[];
  resetKey: string;
  ariaLabel: string;
  loadMore?: (() => void) | null;
  isLoadingMore?: boolean;
  empty: ReactElement;
}): ReactElement {
  const scrollerRef = useRef<HTMLDivElement>(null);
  const [viewportHeight, setViewportHeight] = useState(360);
  const [scale, setScale] = useState(readScale);
  const [scrollTop, setScrollTop] = useState(0);

  const itemHeight = ITEM_HEIGHT_DPX * scale;
  const groupHeight = GROUP_HEIGHT_DPX * scale;
  const rowGap = ROW_GAP_DPX * scale;

  const layout = useMemo(() => {
    const offsets: number[] = new Array(entries.length);
    const heights: number[] = new Array(entries.length);
    let y = 0;
    for (let i = 0; i < entries.length; i += 1) {
      offsets[i] = y;
      const h = entries[i]!.kind === "group" ? groupHeight : itemHeight;
      heights[i] = h;
      y += h + rowGap;
    }
    const baseHeight = entries.length > 0 ? y - rowGap : 0;
    const skeletonHeight = isLoadingMore
      ? SKELETON_COUNT * (itemHeight + rowGap)
      : 0;
    return {
      offsets,
      heights,
      totalHeight: baseHeight + skeletonHeight,
    };
  }, [entries, groupHeight, itemHeight, rowGap, isLoadingMore]);

  useLayoutEffect(() => {
    const node = scrollerRef.current;
    if (!node) return;
    const measure = (): void => {
      const nextHeight = node.clientHeight;
      if (nextHeight > 0) {
        setViewportHeight((prev) => (prev === nextHeight ? prev : nextHeight));
      }
      const nextScale = readScale();
      setScale((prev) => (Math.abs(prev - nextScale) < 1e-4 ? prev : nextScale));
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  const prevResetKeyRef = useRef(resetKey);
  useEffect(() => {
    if (prevResetKeyRef.current === resetKey) return;
    prevResetKeyRef.current = resetKey;
    const node = scrollerRef.current;
    if (node) node.scrollTop = 0;
    setScrollTop(0);
  }, [resetKey]);

  const { startIndex, endIndex } = useMemo(() => {
    if (entries.length === 0) return { startIndex: 0, endIndex: 0 };
    const rawStart = findStartIndex(layout.offsets, Math.max(0, scrollTop));
    const start = Math.max(0, rawStart - OVERSCAN_ROWS);
    const maxY = scrollTop + viewportHeight;
    let end = rawStart;
    while (end < entries.length && layout.offsets[end]! <= maxY) {
      end += 1;
    }
    return {
      startIndex: start,
      endIndex: Math.min(entries.length, end + OVERSCAN_ROWS),
    };
  }, [entries.length, layout.offsets, scrollTop, viewportHeight]);

  useEffect(() => {
    if (!loadMore || isLoadingMore || entries.length === 0) return;
    if (endIndex >= entries.length - PREFETCH_BUFFER_ROWS) {
      loadMore();
    }
  }, [endIndex, entries.length, loadMore, isLoadingMore]);

  const handleScroll = useCallback(() => {
    const node = scrollerRef.current;
    if (!node) return;
    setScrollTop(node.scrollTop);
  }, []);

  if (entries.length === 0) {
    return (
      <div
        ref={scrollerRef}
        className={s.splitPickerList}
        role="listbox"
        aria-label={ariaLabel}
      >
        {empty}
      </div>
    );
  }

  const visible = entries.slice(startIndex, endIndex);
  const showSkeletons = isLoadingMore && endIndex >= entries.length;
  const topOffset = layout.offsets[startIndex] ?? 0;

  return (
    <div
      ref={scrollerRef}
      className={s.splitPickerList}
      role="listbox"
      aria-label={ariaLabel}
      aria-busy={isLoadingMore}
      onScroll={handleScroll}
    >
      <div
        className={s.virtualPickerCanvas}
        style={{ height: `${layout.totalHeight}px` }}
      >
        <div
          className={s.virtualPickerWindow}
          style={{ transform: `translateY(${topOffset}px)` }}
        >
          {visible.map((entry, idx) => {
            const h = layout.heights[startIndex + idx]!;
            if (entry.kind === "group") {
              return (
                <div
                  key={entry.key}
                  className={s.pickerGroupLabel}
                  style={{ height: `${h}px` }}
                  role="presentation"
                >
                  {entry.label}
                </div>
              );
            }
            return (
              <div
                key={entry.key}
                className={s.virtualPickerSlot}
                style={{ height: `${h}px` }}
              >
                {entry.render()}
              </div>
            );
          })}
          {showSkeletons &&
            Array.from({ length: SKELETON_COUNT }, (_, idx) => (
              <div
                key={`picker-skeleton-${idx}`}
                className={s.virtualPickerSlot}
                style={{ height: `${itemHeight}px` }}
                aria-hidden="true"
              >
                <LoadingShape width="100%" height="100%" />
              </div>
            ))}
        </div>
      </div>
    </div>
  );
}
