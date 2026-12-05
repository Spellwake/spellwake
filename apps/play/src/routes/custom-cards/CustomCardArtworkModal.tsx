import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ChangeEvent,
  type KeyboardEvent,
  type PointerEvent,
  type ReactElement,
} from "react";
import { ArrowLeft, Upload } from "@spellwake/ui/icons";
import {
  ActionButton,
  Dialog,
  LoadingShape,
  LoadingState,
  RangeSlider,
  TextField,
  toast,
} from "@spellwake/ui";
import { useScryfallArtSearch } from "../../account/scryfall-art-search";
import { processFaceArtFile } from "../../custom-cards/art-processor";
import * as accountCss from "../account/account-modal.css";

export interface SelectedCustomCardArt {
  dataUrl: string;
  mimeType: "image/webp" | "image/png";
  base64: string;
  cropX: number;
  cropY: number;
  zoom: number;
  artist?: string | null;
}

type StagedArt = {
  previewUrl: string;
  sourceBlob: Blob | null;
  remoteUrl: string | null;
  name: string;
  artist: string | null;
};

const SKELETON_TILES = [0, 1, 2, 3, 4, 5] as const;

function ArtTileImg({ src }: { src: string }): ReactElement {
  const imgRef = useRef<HTMLImageElement>(null);
  const [loaded, setLoaded] = useState(false);

  useLayoutEffect(() => {
    const img = imgRef.current;
    if (img && img.complete && img.naturalWidth > 0) setLoaded(true);
    else setLoaded(false);
  }, [src]);

  return (
    <>
      {!loaded && (
        <span className={accountCss.artImageSkeleton} aria-hidden="true">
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
        data-loaded={loaded || undefined}
        onLoad={() => setLoaded(true)}
        onError={() => setLoaded(true)}
      />
    </>
  );
}

/**
 * Custom Card artwork picker & drag-to-pan framing modal.
 * Reuses the exact Account Artwork modal components, Scryfall search grid,
 * and `@spellwake/ui` `RangeSlider`, plus local image upload.
 */
export function CustomCardArtworkModal({
  open,
  currentArtUrl,
  initialCropX = 0,
  initialCropY = 0,
  initialZoom = 1,
  onClose,
  onConfirm,
}: {
  open: boolean;
  currentArtUrl: string | null;
  initialCropX?: number;
  initialCropY?: number;
  initialZoom?: number;
  onClose: () => void;
  onConfirm: (art: SelectedCustomCardArt) => void;
}): ReactElement | null {
  const [query, setQuery] = useState("");
  const [staged, setStaged] = useState<StagedArt | null>(null);
  const [cropX, setCropX] = useState(initialCropX);
  const [cropY, setCropY] = useState(initialCropY);
  const [zoom, setZoom] = useState(Math.max(1, initialZoom));
  const [isApplying, setIsApplying] = useState(false);

  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef<{ pointer: number; x: number; y: number } | null>(null);

  const search = useScryfallArtSearch(open ? query : "");

  useEffect(() => {
    if (!open) {
      setQuery("");
      setStaged(null);
      setIsApplying(false);
    }
  }, [open]);

  if (!open) return null;

  const clamp = (v: number, min: number, max: number) =>
    Math.min(max, Math.max(min, v));

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (isApplying || !event.isPrimary || event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    dragRef.current = {
      pointer: event.pointerId,
      x: event.clientX,
      y: event.clientY,
    };
  };

  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const active = dragRef.current;
    const box = stageRef.current?.getBoundingClientRect();
    if (!active || active.pointer !== event.pointerId || !box || box.width <= 0) {
      return;
    }
    const dx = (event.clientX - active.x) / box.width;
    const dy = (event.clientY - active.y) / box.height;
    dragRef.current = {
      pointer: event.pointerId,
      x: event.clientX,
      y: event.clientY,
    };
    const sensitivity = 2 / Math.max(1, zoom);
    setCropX((prev) => clamp(prev - dx * sensitivity, -1, 1));
    setCropY((prev) => clamp(prev - dy * sensitivity, -1, 1));
  };

  const onPointerUp = (event: PointerEvent<HTMLDivElement>) => {
    if (dragRef.current?.pointer === event.pointerId) {
      dragRef.current = null;
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (isApplying) return;
    const step = 0.08;
    if (event.key === "ArrowLeft") {
      event.preventDefault();
      setCropX((v) => clamp(v + step, -1, 1));
    } else if (event.key === "ArrowRight") {
      event.preventDefault();
      setCropX((v) => clamp(v - step, -1, 1));
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setCropY((v) => clamp(v + step, -1, 1));
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      setCropY((v) => clamp(v - step, -1, 1));
    }
  };

  const handleUploadFile = (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    const previewUrl = URL.createObjectURL(file);
    setCropX(0);
    setCropY(0);
    setZoom(1);
    setStaged({
      previewUrl,
      sourceBlob: file,
      remoteUrl: null,
      name: file.name,
      artist: null,
    });
  };

  const handleSave = async () => {
    if (!staged) return;
    setIsApplying(true);
    try {
      let blob: Blob;
      if (staged.sourceBlob) {
        blob = staged.sourceBlob;
      } else if (staged.remoteUrl) {
        const resp = await fetch(staged.remoteUrl);
        if (!resp.ok) throw new Error("Could not load selected artwork.");
        blob = await resp.blob();
      } else {
        throw new Error("No artwork selected.");
      }
      const processed = await processFaceArtFile(blob);
      onConfirm({
        dataUrl: processed.dataUrl,
        mimeType: processed.mimeType,
        base64: processed.base64,
        cropX: Number(cropX.toFixed(3)),
        cropY: Number(cropY.toFixed(3)),
        zoom: Number(zoom.toFixed(2)),
        artist: staged.artist,
      });
      onClose();
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Could not process artwork.",
      );
    } finally {
      setIsApplying(false);
    }
  };

  const zoomPercent = Math.round(zoom * 100);
  const effectiveZoom =
    cropX !== 0 || cropY !== 0 ? Math.max(zoom, 1.2) : zoom;
  const imgXPercent = ((1 - effectiveZoom) * ((cropX + 1) / 2)) * 100;
  const imgYPercent = ((1 - effectiveZoom) * ((cropY + 1) / 2)) * 100;

  return (
    <Dialog
      open={open}
      title={staged ? "Frame artwork" : "Change artwork"}
      size="wide"
      busy={isApplying}
      onClose={onClose}
      actions={
        staged ? (
          <>
            <ActionButton
              treatment="compact-form"
              icon={<ArrowLeft />}
              disabled={isApplying}
              onClick={() => setStaged(null)}
            >
              Back
            </ActionButton>
            <ActionButton
              treatment="compact-form"
              emphasis="primary"
              pending={isApplying}
              onClick={() => void handleSave()}
            >
              {isApplying ? "Saving…" : "Save artwork"}
            </ActionButton>
          </>
        ) : (
          <ActionButton treatment="compact-form" onClick={onClose}>
            Cancel
          </ActionButton>
        )
      }
    >
      {staged ? (
        <div
          style={{
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            gap: "16px",
            padding: "8px 0 4px",
          }}
        >
          <div
            ref={stageRef}
            role="application"
            tabIndex={0}
            aria-label="Drag to position artwork"
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={onPointerUp}
            onPointerCancel={onPointerUp}
            onKeyDown={onKeyDown}
            style={{
              position: "relative",
              width: "min(100%, 440px)",
              aspectRatio: "894 / 654",
              borderRadius: "10px",
              overflow: "hidden",
              border: "1px solid rgba(255, 255, 255, 0.16)",
              background: "#0d1117",
              cursor: isApplying ? "default" : "grab",
              touchAction: "none",
              userSelect: "none",
            }}
          >
            <img
              src={staged.previewUrl}
              alt={staged.name}
              draggable={false}
              style={{
                position: "absolute",
                left: `${imgXPercent}%`,
                top: `${imgYPercent}%`,
                width: `${effectiveZoom * 100}%`,
                height: `${effectiveZoom * 100}%`,
                objectFit: "cover",
                pointerEvents: "none",
              }}
            />
          </div>
          {staged.artist && (
            <p className={accountCss.cropCredit}>{staged.artist}</p>
          )}
          <div className={accountCss.cropControls} data-vaul-no-drag="">
            <RangeSlider
              label="Zoom"
              min={100}
              max={240}
              step={5}
              value={zoomPercent}
              valueText={`${zoomPercent}%`}
              showStepButtons
              disabled={isApplying}
              onValueChange={(value) => setZoom(value / 100)}
            />
          </div>
        </div>
      ) : (
        <div
          style={{
            display: "flex",
            flexDirection: "column",
            gap: "14px",
            minHeight: "420px",
            maxHeight: "62vh",
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: "10px" }}>
            <div style={{ flex: 1, minWidth: 0 }}>
              <TextField
                className={accountCss.artSearchField}
                label="Search artwork"
                hideLabel
                treatment="compact-form"
                placeholder="Search Magic cards…"
                type="search"
                data-autofocus=""
                autoComplete="off"
                spellCheck={false}
                enterKeyHint="search"
                value={query}
                onValueChange={setQuery}
              />
            </div>
            <input
              ref={fileInputRef}
              type="file"
              accept="image/png,image/jpeg,image/webp"
              hidden
              onChange={handleUploadFile}
            />
            <ActionButton
              treatment="compact-form"
              icon={<Upload />}
              onClick={() => fileInputRef.current?.click()}
            >
              Upload image
            </ActionButton>
            {currentArtUrl && (
              <ActionButton
                treatment="compact-form"
                onClick={() => {
                  setCropX(initialCropX);
                  setCropY(initialCropY);
                  setZoom(Math.max(1, initialZoom));
                  setStaged({
                    previewUrl: currentArtUrl,
                    sourceBlob: null,
                    remoteUrl: currentArtUrl,
                    name: "Current artwork",
                    artist: null,
                  });
                }}
              >
                Reframe current
              </ActionButton>
            )}
          </div>

          <div
            style={{
              flex: 1,
              minHeight: 0,
              overflowY: "auto",
              paddingRight: "4px",
            }}
            onScroll={(e) => {
              const el = e.currentTarget;
              if (
                search.loadMore &&
                !search.isLoadingMore &&
                el.scrollHeight - el.scrollTop - el.clientHeight < 260
              ) {
                search.loadMore();
              }
            }}
          >
            {search.state === "loading" && search.results.length === 0 ? (
              <LoadingState label="Searching artwork">
                <div className={accountCss.artGrid}>
                  {SKELETON_TILES.map((tile) => (
                    <div key={tile} className={accountCss.artTile}>
                      <div className={accountCss.artSkeletonFrame}>
                        <LoadingShape width="100%" height="100%" />
                      </div>
                      <LoadingShape width="72%" height="14px" />
                    </div>
                  ))}
                </div>
              </LoadingState>
            ) : search.state === "ready" && search.results.length === 0 ? (
              <div className={accountCss.emptyBox} role="status">
                <p className={accountCss.emptyTitle}>No artwork found</p>
                <p className={accountCss.emptySub}>Try another card name.</p>
              </div>
            ) : (
              <div className={accountCss.artGrid}>
                {search.results.map((choice) => (
                  <button
                    key={choice.id}
                    type="button"
                    className={accountCss.artTile}
                    onClick={() => {
                      setCropX(0);
                      setCropY(0);
                      setZoom(1);
                      setStaged({
                        previewUrl: choice.artUrl,
                        sourceBlob: null,
                        remoteUrl: choice.artUrl,
                        name: choice.name,
                        artist: choice.artist ?? null,
                      });
                    }}
                  >
                    <span className={accountCss.artFrame}>
                      <ArtTileImg src={choice.artUrl} />
                    </span>
                    <span className={accountCss.artCaption}>
                      <span className={accountCss.artName}>{choice.name}</span>
                      {choice.artist && (
                        <span className={accountCss.artArtist}>
                          {choice.artist}
                        </span>
                      )}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </div>
      )}
    </Dialog>
  );
}
