import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type ReactElement,
} from "react";
import { ArrowLeft } from "@spellwake/ui/icons";
import {
  ActionButton,
  LoadingShape,
  LoadingState,
  RangeSlider,
  TextField,
} from "@spellwake/ui";
import type {
  AccountSettingsSource,
  ArtChoice,
  Portrait as PortraitData,
} from "../../account/account-sources";
import { artPlacement } from "../../account/Portrait";
import * as portraitStyles from "../../account/portrait.css";
import {
  CENTRED,
  MAX_ZOOM,
  MIN_ZOOM,
  pannedCrop,
  zoomedCrop,
  type PortraitCrop,
} from "../../account/portrait-crop";
import { useCommand, type useNotice } from "./operation";
import * as s from "./account-modal.css";

type Picture = NonNullable<
  Extract<AccountSettingsSource, { status: "ready" }>["picture"]
>;

/** How far one arrow key moves the picture, as a share of the circle. */
const KEY_STEP = 0.04;
const USUAL_ASPECT = 626 / 457;
const SKELETON_TILES = [0, 1, 2, 3, 4, 5] as const;

/** Fixed CSS pixel geometry for exact zero-drift virtualized grid rows. */
const GRID_GAP_PX = 12;
const GRID_PAD_X_PX = 12;
const MIN_TILE_PX = 132;
const CAPTION_PX = 38;
const OVERSCAN_ROWS = 3;

/** Card art thumbnail with an obsidian skeleton shimmer until the image finishes loading. */
function ArtTileImage({ src }: { src: string }): ReactElement {
  const imgRef = useRef<HTMLImageElement>(null);
  const [isLoaded, setIsLoaded] = useState(false);

  useLayoutEffect(() => {
    const img = imgRef.current;
    if (img && img.complete && img.naturalWidth > 0) {
      setIsLoaded(true);
    } else {
      setIsLoaded(false);
    }
  }, [src]);

  return (
    <>
      {!isLoaded && (
        <span className={s.artImageSkeleton} aria-hidden="true">
          <LoadingShape width="100%" height="100%" />
        </span>
      )}
      <img
        ref={imgRef}
        src={src}
        crossOrigin="anonymous"
        alt=""
        loading="lazy"
        decoding="async"
        data-loaded={isLoaded || undefined}
        onLoad={() => setIsLoaded(true)}
        onError={() => setIsLoaded(true)}
      />
    </>
  );
}

/** Draggable circular crop stage with keyboard arrow support and live aspect detection. */
function CropStage({
  art,
  crop,
  aspect,
  disabled,
  onCrop,
  onAspect,
}: {
  art: ArtChoice;
  crop: PortraitCrop;
  aspect: number;
  disabled: boolean;
  onCrop: (next: (crop: PortraitCrop) => PortraitCrop) => void;
  onAspect: (aspect: number) => void;
}): ReactElement {
  const stage = useRef<HTMLDivElement>(null);
  const drag = useRef<{ pointer: number; x: number; y: number } | null>(null);
  const pendingDelta = useRef<{ dx: number; dy: number }>({ dx: 0, dy: 0 });
  const cropRaf = useRef<number | null>(null);

  useEffect(() => {
    stage.current?.focus({ preventScroll: true });
    return () => {
      if (cropRaf.current !== null) window.cancelAnimationFrame(cropRaf.current);
    };
  }, []);

  const flushCropDelta = (): void => {
    cropRaf.current = null;
    const { dx, dy } = pendingDelta.current;
    if (dx === 0 && dy === 0) return;
    pendingDelta.current = { dx: 0, dy: 0 };
    onCrop((current) => pannedCrop(current, dx, dy, aspect));
  };

  const onPointerDown = (event: PointerEvent<HTMLDivElement>): void => {
    if (disabled || !event.isPrimary || event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = {
      pointer: event.pointerId,
      x: event.clientX,
      y: event.clientY,
    };
  };

  const onPointerMove = (event: PointerEvent<HTMLDivElement>): void => {
    const from = drag.current;
    if (!from || from.pointer !== event.pointerId) return;
    const size = event.currentTarget.clientWidth;
    if (size === 0) return;
    const dx = (event.clientX - from.x) / size;
    const dy = (event.clientY - from.y) / size;
    drag.current = { ...from, x: event.clientX, y: event.clientY };
    pendingDelta.current.dx += dx;
    pendingDelta.current.dy += dy;
    if (cropRaf.current === null) {
      cropRaf.current = window.requestAnimationFrame(flushCropDelta);
    }
  };

  const endDrag = (): void => {
    drag.current = null;
    if (cropRaf.current !== null) {
      window.cancelAnimationFrame(cropRaf.current);
      flushCropDelta();
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    if (disabled) return;
    const step: Record<string, readonly [number, number]> = {
      ArrowLeft: [-KEY_STEP, 0],
      ArrowRight: [KEY_STEP, 0],
      ArrowUp: [0, -KEY_STEP],
      ArrowDown: [0, KEY_STEP],
    };
    const move = step[event.key];
    if (!move) return;
    event.preventDefault();
    onCrop((current) => pannedCrop(current, move[0], move[1], aspect));
  };

  return (
    <div
      ref={stage}
      className={s.cropStage}
      role="group"
      aria-label="Artwork framing. Drag or use arrow keys to reposition."
      data-vaul-no-drag=""
      tabIndex={0}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={endDrag}
      onPointerCancel={endDrag}
      onKeyDown={onKeyDown}
    >
      <img
        className={portraitStyles.art}
        src={art.artUrl}
        crossOrigin="anonymous"
        alt=""
        draggable={false}
        data-art-ready="true"
        style={artPlacement(crop, aspect)}
        onLoad={(event) => {
          const image = event.currentTarget;
          if (image.naturalWidth > 0 && image.naturalHeight > 0) {
            onAspect(image.naturalWidth / image.naturalHeight);
          }
        }}
      />
      <span className={s.cropShade} />
      <span className={s.cropGuide} />
    </div>
  );
}

/**
 * Windowed virtualized infinite grid: keeps only visible rows plus a small
 * overscan buffer mounted in the DOM so browsing thousands of artworks never
 * accumulates off-screen image nodes, and triggers pagination as the user nears
 * the bottom.
 */
function VirtualArtworkGrid({
  results,
  query,
  isBusy,
  loadMore,
  isLoadingMore,
  initialScrollTop,
  onScrollTopChange,
  onSelect,
}: {
  results: readonly ArtChoice[];
  query: string;
  isBusy: boolean;
  loadMore: (() => void) | null;
  isLoadingMore: boolean;
  initialScrollTop: number;
  onScrollTopChange: (scrollTop: number) => void;
  onSelect: (choice: ArtChoice) => void;
}): ReactElement {
  const scrollerRef = useRef<HTMLDivElement>(null);
  const [viewport, setViewport] = useState<{ width: number; height: number }>({
    width: 440,
    height: 360,
  });
  const [windowRows, setWindowRows] = useState<{
    startRow: number;
    endRow: number;
  }>({ startRow: 0, endRow: 6 });

  const innerWidth = Math.max(220, viewport.width - GRID_PAD_X_PX);
  const columns = Math.max(
    2,
    Math.floor((innerWidth + GRID_GAP_PX) / (MIN_TILE_PX + GRID_GAP_PX)),
  );
  const tileWidth = (innerWidth - GRID_GAP_PX * (columns - 1)) / columns;
  const artHeight = Math.ceil(tileWidth / USUAL_ASPECT);
  const tileHeight = artHeight + CAPTION_PX;
  const rowStep = tileHeight + GRID_GAP_PX;
  const totalRows = Math.ceil(results.length / columns);
  const displayRows = totalRows + (isLoadingMore ? 1 : 0);
  const totalHeight = Math.max(0, displayRows * rowStep - GRID_GAP_PX);

  const computeRange = useCallback(
    (scrollTop: number, viewHeight: number) => {
      const visibleStart = Math.floor(scrollTop / rowStep);
      const visibleEnd = Math.ceil((scrollTop + viewHeight) / rowStep);
      const startRow = Math.max(0, visibleStart - OVERSCAN_ROWS);
      const endRow = Math.min(displayRows, visibleEnd + OVERSCAN_ROWS);
      return { startRow, endRow };
    },
    [rowStep, displayRows],
  );

  // Measure viewport dimensions with ResizeObserver for responsive 2-3 column layout.
  useLayoutEffect(() => {
    const node = scrollerRef.current;
    if (!node) return;
    const measure = (): void => {
      const nextWidth = node.clientWidth;
      const nextHeight = node.clientHeight;
      if (nextWidth > 0 && nextHeight > 0) {
        setViewport((prev) =>
          prev.width === nextWidth && prev.height === nextHeight
            ? prev
            : { width: nextWidth, height: nextHeight },
        );
      }
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  // Restore scroll position when returning from the crop stage.
  useLayoutEffect(() => {
    const node = scrollerRef.current;
    if (!node || initialScrollTop <= 0) return;
    node.scrollTop = initialScrollTop;
    setWindowRows(computeRange(initialScrollTop, node.clientHeight || 360));
  }, [initialScrollTop, computeRange]);

  // Reset scroll to the top when the search query changes.
  const prevQueryRef = useRef(query);
  useEffect(() => {
    if (prevQueryRef.current === query) return;
    prevQueryRef.current = query;
    const node = scrollerRef.current;
    if (node) node.scrollTop = 0;
    onScrollTopChange(0);
    setWindowRows(computeRange(0, viewport.height));
  }, [query, onScrollTopChange, computeRange, viewport.height]);

  // Recompute visible window when result count or layout geometry changes.
  useEffect(() => {
    const scrollTop = scrollerRef.current?.scrollTop ?? 0;
    const next = computeRange(scrollTop, viewport.height);
    setWindowRows((prev) =>
      prev.startRow === next.startRow && prev.endRow === next.endRow
        ? prev
        : next,
    );
  }, [computeRange, viewport.height]);

  // Fetch the next Scryfall page automatically when approaching the bottom rows.
  useEffect(() => {
    if (!loadMore || isLoadingMore || totalRows === 0) return;
    if (windowRows.endRow >= totalRows - 3) {
      loadMore();
    }
  }, [windowRows.endRow, totalRows, loadMore, isLoadingMore]);

  const handleScroll = (): void => {
    const node = scrollerRef.current;
    if (!node) return;
    const scrollTop = node.scrollTop;
    onScrollTopChange(scrollTop);
    const next = computeRange(scrollTop, node.clientHeight);
    setWindowRows((prev) =>
      prev.startRow === next.startRow && prev.endRow === next.endRow
        ? prev
        : next,
    );
  };

  const startIndex = windowRows.startRow * columns;
  const endIndex = Math.min(results.length, windowRows.endRow * columns);
  const visibleItems = results.slice(startIndex, endIndex);
  const showBottomSkeletons = isLoadingMore && windowRows.endRow > totalRows;

  return (
    <div
      ref={scrollerRef}
      className={s.artScrollViewport}
      aria-busy={isBusy || isLoadingMore}
      onScroll={handleScroll}
    >
      <div className={s.artVirtualCanvas} style={{ height: `${totalHeight}px` }}>
        <div
          className={s.artVirtualWindow}
          style={{
            transform: `translateY(${windowRows.startRow * rowStep}px)`,
            gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`,
            gap: `${GRID_GAP_PX}px`,
          }}
        >
          {visibleItems.map((choice) => (
            <button
              key={choice.artUrl}
              type="button"
              className={s.artTile}
              style={{ height: `${tileHeight}px` }}
              onClick={() => onSelect(choice)}
            >
              <span
                className={s.artFrame}
                style={{ height: `${artHeight}px` }}
              >
                <ArtTileImage src={choice.artUrl} />
              </span>
              <span className={s.artCaption}>
                <span className={s.artName}>{choice.name}</span>
                {choice.artist && (
                  <span className={s.artArtist}>{choice.artist}</span>
                )}
              </span>
            </button>
          ))}

          {showBottomSkeletons &&
            Array.from({ length: columns }, (_, index) => (
              <div
                key={`more-skeleton-${index}`}
                className={s.artTile}
                style={{ height: `${tileHeight}px` }}
                aria-hidden="true"
              >
                <div
                  className={s.artSkeletonFrame}
                  style={{ height: `${artHeight}px` }}
                >
                  <LoadingShape width="100%" height="100%" />
                </div>
                <LoadingShape width="72%" height="13px" />
              </div>
            ))}
        </div>
      </div>
    </div>
  );
}

/**
 * In-place right-pane artwork picker: searches Scryfall card art in a windowed
 * infinite scroll grid, then frames and crops inline while streaming live
 * preview updates to the left portrait.
 */
export function ArtworkPane({
  picture,
  onPreviewChange,
  onBusyChange,
  onDone,
  onBack,
  say,
  clear,
}: {
  picture: Picture;
  onPreviewChange: (preview: PortraitData | null) => void;
  onBusyChange: (isBusy: boolean) => void;
  onDone: () => void;
  onBack: () => void;
  say: ReturnType<typeof useNotice>["say"];
  clear: () => void;
}): ReactElement {
  const { search } = picture;
  const [selectedArt, setSelectedArt] = useState<ArtChoice | null>(null);
  const [crop, setCrop] = useState<PortraitCrop>(CENTRED);
  const [aspect, setAspect] = useState(USUAL_ASPECT);
  const savedScrollTopRef = useRef(0);
  const command = useCommand();

  const { setQuery } = search;
  const hasFailed = search.state === "failed";

  useEffect(() => {
    if (hasFailed) say("Couldn’t load artwork.");
  }, [hasFailed, say]);

  useEffect(() => {
    onBusyChange(command.isBusy);
  }, [command.isBusy, onBusyChange]);

  useEffect(() => {
    return () => {
      setQuery("");
      onPreviewChange(null);
      onBusyChange(false);
    };
  }, [setQuery, onPreviewChange, onBusyChange]);

  useEffect(() => {
    if (selectedArt) {
      onPreviewChange({ artUrl: selectedArt.artUrl, crop });
    } else {
      onPreviewChange(null);
    }
  }, [selectedArt, crop, onPreviewChange]);

  const handleSave = (): void => {
    if (!selectedArt) return;
    void command
      .run(() => picture.save(selectedArt, crop))
      .then((outcome) => {
        if (outcome?.status === "success") {
          clear();
          onDone();
        } else if (outcome) {
          say(outcome.message);
        }
      });
  };

  const handleScrollTopChange = useCallback((nextScrollTop: number): void => {
    savedScrollTopRef.current = nextScrollTop;
  }, []);

  const zoomPercent = Math.round(crop.scale * 100);

  if (selectedArt) {
    return (
      <>
        <header className={s.subViewHeader}>
          <button
            type="button"
            className={s.backButton}
            disabled={command.isBusy}
            onClick={() => setSelectedArt(null)}
          >
            <ArrowLeft aria-hidden="true" size={16} strokeWidth={1.9} />
            Back
          </button>
          <span className={s.subViewDivider} aria-hidden="true" />
          <h3 className={s.subViewTitle}>{selectedArt.name}</h3>
        </header>

        <div className={s.subViewBody} data-picture-stage="crop">
          <div className={s.cropContainer}>
            <CropStage
              art={selectedArt}
              crop={crop}
              aspect={aspect}
              disabled={command.isBusy}
              onCrop={setCrop}
              onAspect={(next) => {
                setAspect(next);
                setCrop((current) => zoomedCrop(current, current.scale, next));
              }}
            />
            {selectedArt.artist && (
              <p className={s.cropCredit}>{selectedArt.artist}</p>
            )}
            <div className={s.cropControls} data-vaul-no-drag="">
              <RangeSlider
                label="Zoom"
                min={MIN_ZOOM * 100}
                max={MAX_ZOOM * 100}
                step={5}
                value={zoomPercent}
                valueText={`${zoomPercent}%`}
                showStepButtons
                disabled={command.isBusy}
                onValueChange={(value) =>
                  setCrop((current) => zoomedCrop(current, value / 100, aspect))
                }
              />
            </div>
          </div>

          <div className={s.subViewFooter}>
            <ActionButton
              treatment="compact-form"
              emphasis="primary"
              pending={command.isBusy}
              onClick={handleSave}
            >
              {command.isBusy ? "Saving…" : "Save"}
            </ActionButton>
          </div>
        </div>
      </>
    );
  }

  return (
    <>
      <header className={s.subViewHeader}>
        <button type="button" className={s.backButton} onClick={onBack}>
          <ArrowLeft aria-hidden="true" size={16} strokeWidth={1.9} />
          Account
        </button>
        <span className={s.subViewDivider} aria-hidden="true" />
        <h3 className={s.subViewTitle}>Change artwork</h3>
      </header>

      <div className={s.subViewBody} data-picture-stage="choose">
        <TextField
          className={s.artSearchField}
          label="Search artwork"
          hideLabel
          treatment="compact-form"
          placeholder="Search Magic cards…"
          type="search"
          data-autofocus=""
          autoComplete="off"
          spellCheck={false}
          enterKeyHint="search"
          value={search.query}
          onValueChange={search.setQuery}
        />

        {search.state === "loading" && search.results.length === 0 ? (
          <LoadingState label="Searching artwork">
            <div className={s.artGrid}>
              {SKELETON_TILES.map((tile) => (
                <div key={tile} className={s.artTile}>
                  <div className={s.artSkeletonFrame}>
                    <LoadingShape width="100%" height="100%" />
                  </div>
                  <LoadingShape width="72%" height="14px" />
                </div>
              ))}
            </div>
          </LoadingState>
        ) : search.state === "ready" && search.results.length === 0 ? (
          <div className={s.emptyBox} role="status">
            {search.query.trim().length > 0 && (
              <>
                <p className={s.emptyTitle}>No artwork found</p>
                <p className={s.emptySub}>Try another card name.</p>
              </>
            )}
          </div>
        ) : (
          <VirtualArtworkGrid
            results={search.results}
            query={search.query}
            isBusy={search.state === "loading"}
            loadMore={search.loadMore ?? null}
            isLoadingMore={Boolean(search.isLoadingMore)}
            initialScrollTop={savedScrollTopRef.current}
            onScrollTopChange={handleScrollTopChange}
            onSelect={(choice) => {
              setCrop(CENTRED);
              setAspect(USUAL_ASPECT);
              setSelectedArt(choice);
            }}
          />
        )}
      </div>
    </>
  );
}
