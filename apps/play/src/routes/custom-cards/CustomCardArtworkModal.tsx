import {
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
  type KeyboardEvent,
  type PointerEvent,
  type ReactElement,
} from "react";
import { Upload } from "@spellwake/ui/icons";
import {
  ActionButton,
  Dialog,
  RangeSlider,
  SplitStageBackdrop,
  toast,
} from "@spellwake/ui";
import { processFaceArtFile } from "../../custom-cards/art-processor";
import * as stage from "../../components/stage-dialog.css";
import * as s from "./custom-card-artwork.css";

export interface SelectedCustomCardArt {
  dataUrl: string;
  mimeType: "image/webp" | "image/png";
  base64: string;
  cropX: number;
  cropY: number;
  zoom: number;
}

/**
 * Custom Card artwork framing modal.
 * Opens immediately after choosing a local image file (or when reframing
 * existing card artwork): the card's art window on a stage lit by the same
 * picture, with zoom and the actions beside it.
 */
export function CustomCardArtworkModal({
  open,
  previewUrl,
  sourceBlob,
  initialCropX = 0,
  initialCropY = 0,
  initialZoom = 1,
  onReplaceFile,
  onClose,
  onConfirm,
}: {
  open: boolean;
  previewUrl: string | null;
  sourceBlob: Blob | null;
  initialCropX?: number;
  initialCropY?: number;
  initialZoom?: number;
  onReplaceFile: (file: File) => void;
  onClose: () => void;
  onConfirm: (art: SelectedCustomCardArt) => void;
}): ReactElement | null {
  const [cropX, setCropX] = useState(initialCropX);
  const [cropY, setCropY] = useState(initialCropY);
  const [zoom, setZoom] = useState(Math.max(1, initialZoom));
  const [isApplying, setIsApplying] = useState(false);

  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const dragRef = useRef<{ pointer: number; x: number; y: number } | null>(
    null,
  );

  useEffect(() => {
    if (open) {
      setCropX(initialCropX);
      setCropY(initialCropY);
      setZoom(Math.max(1, initialZoom));
      setIsApplying(false);
    }
  }, [open, previewUrl, initialCropX, initialCropY, initialZoom]);

  if (!open || !previewUrl) return null;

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

  const handleFileChange = (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (file) onReplaceFile(file);
  };

  const handleSave = async () => {
    setIsApplying(true);
    try {
      let blob: Blob;
      if (sourceBlob) {
        blob = sourceBlob;
      } else {
        const resp = await fetch(previewUrl);
        if (!resp.ok) throw new Error("Could not read artwork image.");
        blob = await resp.blob();
      }
      const processed = await processFaceArtFile(blob);
      onConfirm({
        dataUrl: processed.dataUrl,
        mimeType: processed.mimeType,
        base64: processed.base64,
        cropX: Number(cropX.toFixed(3)),
        cropY: Number(cropY.toFixed(3)),
        zoom: Number(zoom.toFixed(2)),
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
  const imgXPercent = (1 - effectiveZoom) * ((cropX + 1) / 2) * 100;
  const imgYPercent = (1 - effectiveZoom) * ((cropY + 1) / 2) * 100;

  return (
    <Dialog
      open={open}
      chrome="bare"
      className={s.dialog}
      title="Frame artwork"
      busy={isApplying}
      onClose={onClose}
    >
      <div className={s.split}>
        <div className={s.showcase}>
          <SplitStageBackdrop artUrl={previewUrl} />
          <div
            ref={stageRef}
            role="application"
            tabIndex={0}
            aria-label="Drag to position artwork"
            className={s.frame}
            data-applying={isApplying ? "true" : undefined}
            data-vaul-no-drag=""
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={onPointerUp}
            onPointerCancel={onPointerUp}
            onKeyDown={onKeyDown}
          >
            <img
              src={previewUrl}
              alt="Card artwork preview"
              draggable={false}
              className={s.art}
              style={{
                left: `${imgXPercent}%`,
                top: `${imgYPercent}%`,
                width: `${effectiveZoom * 100}%`,
                height: `${effectiveZoom * 100}%`,
              }}
            />
          </div>
        </div>
        <div className={stage.controls}>
          <div className={s.heading}>
            {/* The dialog already carries this name for assistive technology. */}
            <div className={stage.title} aria-hidden="true">
              Frame artwork
            </div>
            <div className={s.hint}>Drag to position</div>
          </div>
          <div className={s.zoom} data-vaul-no-drag="">
            <div className={s.zoomHead} aria-hidden="true">
              <span>Zoom</span>
              <span className={s.zoomValue}>{zoomPercent}%</span>
            </div>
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
          <div className={s.actions}>
            <input
              ref={fileInputRef}
              type="file"
              accept="image/png,image/jpeg,image/webp"
              hidden
              onChange={handleFileChange}
            />
            <ActionButton
              treatment="form"
              emphasis="primary"
              className={s.action}
              pending={isApplying}
              onClick={() => void handleSave()}
            >
              {isApplying ? "Saving…" : "Save artwork"}
            </ActionButton>
            <ActionButton
              treatment="form"
              className={s.action}
              icon={<Upload />}
              disabled={isApplying}
              onClick={() => fileInputRef.current?.click()}
            >
              Choose another image
            </ActionButton>
          </div>
        </div>
      </div>
    </Dialog>
  );
}
