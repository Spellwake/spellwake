import {
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
  type DragEvent,
  type ReactElement,
} from "react";
import { Upload } from "@spellwake/ui/icons";
import { ActionButton, Dialog } from "@spellwake/ui";
import type {
  CustomCardBorderColor,
  CustomCardCompileResult,
  CustomCardFileV1,
  CustomCardFrameEffect,
  CustomCardFrameStyle,
  CustomCardLayout,
  CustomCardRarity,
  CustomCardSecurityStamp,
  CustomCardWatermark,
  CustomCardShowcaseFamily,
  SetRulesPlugin,
  VisionImportResult,
} from "@spellwake/application-contracts";
import { extractMetadataFromPng } from "../../custom-cards/codec";
import {
  prepareVisionOcrUpload,
  processFaceArtFile,
} from "../../custom-cards/art-processor";
import type { StudioDraftFace } from "../../custom-cards/studio-draft";
import * as s from "../import/import.css";

export interface ImportedStudioCardPayload {
  finish?: string;
  sourceLabel: string;
  layout: CustomCardLayout;
  rarity: CustomCardRarity;
  collectorNote: string | null;
  frameStyle?: CustomCardFrameStyle;
  showcaseFamily?: CustomCardShowcaseFamily | null;
  borderColor?: CustomCardBorderColor;
  frameEffects?: CustomCardFrameEffect[];
  securityStamp?: CustomCardSecurityStamp;
  watermark?: CustomCardWatermark | null;
  setCode?: string | null;
  collectorNumber?: string | null;
  collectorTotal?: string | null;
  collectorLanguage?: string | null;
  collectorCopyright?: string | null;
  setSymbolIconId?: string | null;
  rulesPlugin?: SetRulesPlugin;
  faces: StudioDraftFace[];
  compile?: CustomCardCompileResult;
  warnings: string[];
}

export interface ImportCardModalProps {
  open: boolean;
  onClose: () => void;
  onImport: (payload: ImportedStudioCardPayload) => void;
  /** Runs server-side Vision OCR in connected mode, or simulated preview OCR in preview mode. */
  onRunVisionOcr: (input: {
    sourceKind: "external_png" | "external_image";
    imageDataUrl: string;
    fileName: string;
  }) => Promise<
    { ok: true; data: VisionImportResult } | { ok: false; message: string }
  >;
}

function fileToDraftPayload(
  card: CustomCardFileV1,
  sourceLabel: string,
): ImportedStudioCardPayload {
  return {
    sourceLabel,
    layout: card.layout,
    rarity: card.rarity,
    collectorNote: card.collectorNote,
    ...(card.finish ? { finish: card.finish } : {}),
    ...(card.showcaseFamily ? { showcaseFamily: card.showcaseFamily } : {}),
    ...(card.frameStyle ? { frameStyle: card.frameStyle } : {}),
    ...(card.borderColor ? { borderColor: card.borderColor } : {}),
    ...(card.frameEffects && card.frameEffects.length > 0
      ? { frameEffects: card.frameEffects }
      : {}),
    ...(card.securityStamp ? { securityStamp: card.securityStamp } : {}),
    ...(card.watermark !== undefined ? { watermark: card.watermark } : {}),
    ...(card.setCode !== undefined ? { setCode: card.setCode } : {}),
    ...(card.collectorNumber !== undefined
      ? { collectorNumber: card.collectorNumber }
      : {}),
    ...(card.collectorTotal !== undefined
      ? { collectorTotal: card.collectorTotal }
      : {}),
    ...(card.collectorLanguage !== undefined
      ? { collectorLanguage: card.collectorLanguage }
      : {}),
    ...(card.collectorCopyright !== undefined
      ? { collectorCopyright: card.collectorCopyright }
      : {}),
    ...(card.setSymbolIconId !== undefined
      ? { setSymbolIconId: card.setSymbolIconId }
      : {}),
    ...(card.rulesPlugin ? { rulesPlugin: card.rulesPlugin } : {}),
    warnings: [],
    faces: card.faces.map((face) => {
      const art = face.art;
      const mimeType = art?.dataUrl.startsWith("data:image/png;")
        ? "image/png"
        : art
          ? "image/webp"
          : null;
      const comma = art ? art.dataUrl.indexOf(",") : -1;
      return {
        name: face.name,
        ...(face.flavorName !== undefined ? { flavorName: face.flavorName } : {}),
        manaCost: face.manaCost,
        typeLine: face.typeLine,
        oracleText: face.oracleText,
        power: face.power,
        toughness: face.toughness,
        loyalty: face.loyalty,
        defense: face.defense,
        ...(face.prototypeManaCost !== undefined
          ? { prototypeManaCost: face.prototypeManaCost }
          : {}),
        ...(face.prototypePower !== undefined
          ? { prototypePower: face.prototypePower }
          : {}),
        ...(face.prototypeToughness !== undefined
          ? { prototypeToughness: face.prototypeToughness }
          : {}),
        ...(face.backPowerToughness !== undefined
          ? { backPowerToughness: face.backPowerToughness }
          : {}),
        ...(face.reverseFaceHint !== undefined
          ? { reverseFaceHint: face.reverseFaceHint }
          : {}),
        colorIndicator: face.colorIndicator ?? null,
        flavorText: face.flavorText ?? "",
        frameAccent: face.frameAccent ?? "auto",
        artist: art?.artist ?? "",
        artUrl: art?.dataUrl ?? null,
        artMimeType: mimeType,
        artBase64: art && comma >= 0 ? art.dataUrl.slice(comma + 1) : null,
        copyFromRevisionId: null,
        cropX: art?.cropX ?? 0,
        cropY: art?.cropY ?? 0,
        zoom: art?.zoom ?? 1,
      };
    }),
  };
}

/**
 * Import card: uses the exact shared `import.css` shell, dropzone, typography,
 * and footer actions as `ImportDeckDialog` and `ImportCubeDialog`.
 */
export function ImportCardModal({
  open,
  onClose,
  onImport,
  onRunVisionOcr,
}: ImportCardModalProps): ReactElement | null {
  const inputRef = useRef<HTMLInputElement | null>(null);
  const [dragging, setDragging] = useState(false);
  const [phase, setPhase] = useState<"idle" | "reading-vision" | "ready" | "error">("idle");
  const [fileName, setFileName] = useState<string | null>(null);
  const [previewImageUrl, setPreviewImageUrl] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [staged, setStaged] = useState<ImportedStudioCardPayload | null>(null);

  useEffect(() => {
    return () => {
      if (previewImageUrl) URL.revokeObjectURL(previewImageUrl);
    };
  }, [previewImageUrl]);

  useEffect(() => {
    if (!open) {
      setPhase("idle");
      setFileName(null);
      setPreviewImageUrl((prev) => {
        if (prev) URL.revokeObjectURL(prev);
        return null;
      });
      setErrorMsg(null);
      setStaged(null);
      setDragging(false);
    }
  }, [open]);

  if (!open) return null;

  const handleFile = async (file: File) => {
    setErrorMsg(null);
    setStaged(null);
    setFileName(file.name);
    const lower = file.name.toLowerCase();
    const isImageFile =
      file.type === "image/png" ||
      file.type === "image/jpeg" ||
      file.type === "image/webp" ||
      lower.endsWith(".png") ||
      lower.endsWith(".jpg") ||
      lower.endsWith(".jpeg") ||
      lower.endsWith(".webp");
    setPreviewImageUrl((prev) => {
      if (prev) URL.revokeObjectURL(prev);
      return isImageFile ? URL.createObjectURL(file) : null;
    });

    try {
      if (file.type === "image/png" || lower.endsWith(".png")) {
        const bytes = new Uint8Array(await file.arrayBuffer());
        const extracted = extractMetadataFromPng(bytes);
        if (extracted.kind === "embedded") {
          setStaged(fileToDraftPayload(extracted.card, "Spellwake PNG"));
          setPhase("ready");
          return;
        }
        if (extracted.kind === "invalid") {
          setErrorMsg(extracted.error);
          setPhase("error");
          return;
        }
      }

      if (
        file.type === "image/png" ||
        file.type === "image/jpeg" ||
        file.type === "image/webp" ||
        lower.endsWith(".png") ||
        lower.endsWith(".jpg") ||
        lower.endsWith(".jpeg") ||
        lower.endsWith(".webp")
      ) {
        setPhase("reading-vision");
        const prepared = await prepareVisionOcrUpload(file);
        const visionRes = await onRunVisionOcr({
          sourceKind:
            file.type === "image/png" || lower.endsWith(".png")
              ? "external_png"
              : "external_image",
          imageDataUrl: `data:${prepared.mimeType};base64,${prepared.base64}`,
          fileName: file.name,
        });
        if (!visionRes.ok) {
          setErrorMsg(visionRes.message);
          setPhase("error");
          return;
        }
        const vision = visionRes.data;
        const firstCard = vision.cards[0];
        if (!firstCard) {
          setErrorMsg(
            "Couldn't read card fields from this image. Try a sharper crop or enter the card manually.",
          );
          setPhase("error");
          return;
        }
        const cropped = await processFaceArtFile(file, firstCard.artCropBox);
        const extractedArtist = firstCard.artist?.trim() ?? "";
        const faces: StudioDraftFace[] = firstCard.faces.map((face, idx) => ({
          name: face.name,
          manaCost: face.manaCost,
          typeLine: face.typeLine,
          oracleText: face.oracleText,
          power: face.power,
          toughness: face.toughness,
          loyalty: face.loyalty,
          defense: face.defense,
          colorIndicator: face.colorIndicator ?? null,
          flavorText: firstCard.flavorTexts[idx] ?? "",
          frameAccent: "auto",
          artist: extractedArtist,
          artUrl: idx === 0 ? cropped.dataUrl : null,
          artMimeType: idx === 0 ? cropped.mimeType : null,
          artBase64: idx === 0 ? cropped.base64 : null,
          copyFromRevisionId: null,
          cropX: 0,
          cropY: 0,
          zoom: 1,
        }));
        setStaged({
          sourceLabel: "Vision OCR",
          layout: firstCard.layout,
          rarity: firstCard.rarity,
          collectorNote: firstCard.collectorNote ?? null,
          faces,
          compile: firstCard.compiled,
          warnings: vision.warnings,
        });
        setPhase("ready");
        return;
      }

      setErrorMsg("Choose a .png, .jpg, or .webp file.");
      setPhase("error");
    } catch (err) {
      setErrorMsg(
        err instanceof Error ? err.message : "Could not read that card file.",
      );
      setPhase("error");
    }
  };

  const handleFileChange = (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (file) void handleFile(file);
  };

  const handleDrop = (event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    setDragging(false);
    const file = event.dataTransfer.files?.[0];
    if (file) void handleFile(file);
  };

  const isBusy = phase === "reading-vision";

  return (
    <Dialog
      open={open}
      title="Import card"
      className={s.shell}
      busy={isBusy}
      onClose={onClose}
      actions={
        <>
          <ActionButton
            className={s.action}
            disabled={isBusy}
            onClick={onClose}
          >
            Cancel
          </ActionButton>
          <ActionButton
            className={s.action}
            emphasis="primary"
            pending={isBusy}
            disabled={phase !== "ready" || !staged}
            onClick={() => {
              if (staged) onImport(staged);
            }}
          >
            Import card
          </ActionButton>
        </>
      }
    >
      <div className={s.body}>
        <div className={s.panel}>
          <input
            ref={inputRef}
            type="file"
            accept=".png,.jpg,.jpeg,.webp,image/png,image/jpeg,image/webp"
            className={s.hiddenInput}
            onChange={handleFileChange}
          />
          <div
            role="button"
            tabIndex={isBusy ? -1 : 0}
            aria-disabled={isBusy || undefined}
            aria-label="Upload card file here"
            className={s.dropClickable}
            data-over={dragging ? "true" : undefined}
            data-scanning={phase === "reading-vision" ? "true" : undefined}
            aria-invalid={phase === "error" || undefined}
            onClick={() => {
              if (!isBusy) inputRef.current?.click();
            }}
            onKeyDown={(event) => {
              if (!isBusy && (event.key === "Enter" || event.key === " ")) {
                event.preventDefault();
                inputRef.current?.click();
              }
            }}
            onDragOver={(event) => {
              event.preventDefault();
              if (!isBusy) setDragging(true);
            }}
            onDragLeave={() => setDragging(false)}
            onDrop={handleDrop}
          >
            {phase === "reading-vision" || (phase === "ready" && previewImageUrl) ? (
              <div className={s.scanFrameWrap} aria-hidden="true">
                {phase === "reading-vision" && <span className={s.scanReticle} />}
                <div className={s.scanFrame}>
                  {previewImageUrl && (
                    <img
                      src={previewImageUrl}
                      alt=""
                      className={s.scanThumb}
                      data-scanning={phase === "reading-vision" ? "true" : undefined}
                    />
                  )}
                  {phase === "reading-vision" && <span className={s.scanBeam} />}
                </div>
              </div>
            ) : (
              <Upload
                size={38}
                strokeWidth={1.5}
                className={s.dropIcon}
                aria-hidden="true"
              />
            )}
            <p className={s.dropTitle}>
              {phase === "reading-vision"
                ? "Reading card…"
                : phase === "ready" && staged
                  ? staged.faces.map((f) => f.name).join(" // ")
                  : "Upload card file here"}
            </p>
            <p className={s.dropTypes}>
              {phase === "reading-vision"
                ? "Extracting rules & artwork"
                : phase === "ready" && fileName
                  ? `${fileName} · ${staged?.sourceLabel ?? ""}`
                  : ".png, .jpg, .webp"}
            </p>
          </div>
          {phase === "error" && errorMsg && (
            <p className={s.errorMessage} role="alert">
              {errorMsg}
            </p>
          )}
        </div>
      </div>
    </Dialog>
  );
}
