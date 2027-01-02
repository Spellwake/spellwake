import {
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
  type DragEvent,
  type ReactElement,
} from "react";
import { Upload } from "@spellwake/ui/icons";
import { ActionButton, Dialog, SplitStageBackdrop } from "@spellwake/ui";
import type {
  CustomCardBorderColor,
  CustomCardCompileResult,
  CustomCardFileV1,
  CustomCardFrameEffect,
  CustomCardFrameStyle,
  CustomCardLayout,
  CustomCardRarity,
  CustomCardSecurityStamp,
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
import * as stage from "../../components/stage-dialog.css";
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
  onImport: (
    payload: ImportedStudioCardPayload,
    onProgress?: (title: string, detail?: string) => void,
  ) => Promise<{ ok: true } | { ok: false; message: string }>;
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
        ...(face.flavorName !== undefined
          ? { flavorName: face.flavorName }
          : {}),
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
 * Import card: the same shell, drop chamber and footer as Import deck and
 * Import cube. Once a card is chosen its own image lights the chamber.
 */
export function ImportCardModal({
  open,
  onClose,
  onImport,
  onRunVisionOcr,
}: ImportCardModalProps): ReactElement | null {
  const inputRef = useRef<HTMLInputElement | null>(null);
  const [dragging, setDragging] = useState(false);
  const [phase, setPhase] = useState<"idle" | "busy" | "error">("idle");
  const [statusTitle, setStatusTitle] = useState("Reading card…");
  const [statusDetail, setStatusDetail] = useState("Extracting rules & artwork");
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [previewImageUrl, setPreviewImageUrl] = useState<string | null>(null);

  const failImport = (message: string) => {
    setErrorMessage(message);
    setPhase("error");
  };

  useEffect(() => {
    return () => {
      if (previewImageUrl) URL.revokeObjectURL(previewImageUrl);
    };
  }, [previewImageUrl]);

  useEffect(() => {
    if (!open) {
      setPhase("idle");
      setStatusTitle("Reading card…");
      setStatusDetail("Extracting rules & artwork");
      setErrorMessage(null);
      setPreviewImageUrl((prev) => {
        if (prev) URL.revokeObjectURL(prev);
        return null;
      });
      setDragging(false);
    }
  }, [open]);

  if (!open) return null;

  const finishImport = async (payload: ImportedStudioCardPayload) => {
    setPhase("busy");
    const result = await onImport(payload, (title, detail) => {
      setStatusTitle(title);
      setStatusDetail(detail ?? "");
    });
    if (!result.ok) {
      failImport(result.message);
    }
  };

  const handleFile = async (file: File) => {
    setErrorMessage(null);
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
          setStatusTitle("Importing card…");
          setStatusDetail("Reading embedded Spellwake card data");
          await finishImport(fileToDraftPayload(extracted.card, "Spellwake PNG"));
          return;
        }
        if (extracted.kind === "invalid") {
          failImport(extracted.error);
          return;
        }
      }

      if (isImageFile) {
        setPhase("busy");
        setStatusTitle("Reading card…");
        setStatusDetail("Extracting rules & artwork");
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
          failImport(visionRes.message);
          return;
        }
        const vision = visionRes.data;
        const firstCard = vision.cards[0];
        if (!firstCard) {
          failImport(
            "No Magic card detected in this image. Upload a full card image or create a card manually.",
          );
          return;
        }
        const hasRecognizedCardContent = firstCard.faces.some((face) => {
          const name = face.name.trim();
          const typeLine = face.typeLine.trim();
          const hasName =
            name.length > 0 && name.toLowerCase() !== "untitled card";
          const hasSpecificType =
            typeLine.length > 0 && typeLine.toLowerCase() !== "creature";
          const hasRules = face.oracleText.trim().length > 0;
          const hasCost = (face.manaCost ?? "").trim().length > 0;
          const hasStats = [
            face.power,
            face.toughness,
            face.loyalty,
            face.defense,
          ].some((v) => (v ?? "").trim().length > 0);
          return hasName || hasSpecificType || hasRules || hasCost || hasStats;
        });
        if (!hasRecognizedCardContent) {
          failImport(
            "No Magic card detected in this image. Upload a full card image or create a card manually.",
          );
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
        await finishImport({
          sourceLabel: "Vision OCR",
          layout: firstCard.layout,
          rarity: firstCard.rarity,
          collectorNote: firstCard.collectorNote ?? null,
          faces,
          compile: firstCard.compiled,
          warnings: vision.warnings,
        });
        return;
      }

      failImport("Choose a .png, .jpg, or .webp file.");
    } catch (err) {
      failImport(
        err instanceof Error ? err.message : "Could not read that card file.",
      );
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

  const isBusy = phase === "busy";
  const isError = phase === "error";
  const stagedImageUrl = isBusy ? previewImageUrl : null;

  return (
    <Dialog
      open={open}
      title="Import card"
      className={s.shell}
      busy={isBusy}
      onClose={onClose}
      actions={
        <ActionButton
          treatment="form"
          className={stage.footerAction}
          disabled={isBusy}
          onClick={onClose}
        >
          Cancel
        </ActionButton>
      }
    >
      <div className={s.cardPanel}>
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
          data-scanning={isBusy ? "true" : undefined}
          data-staged={stagedImageUrl ? "true" : undefined}
          aria-invalid={isError || undefined}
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
          {stagedImageUrl && <SplitStageBackdrop artUrl={stagedImageUrl} />}
          {isBusy || stagedImageUrl ? (
            <div className={s.scanFrameWrap} aria-hidden="true">
              {isBusy && <span className={s.scanReticle} />}
              <div className={s.scanFrame}>
                {stagedImageUrl && (
                  <img
                    src={stagedImageUrl}
                    alt=""
                    className={s.scanThumb}
                    data-scanning={isBusy ? "true" : undefined}
                  />
                )}
                {isBusy && <span className={s.scanBeam} />}
              </div>
            </div>
          ) : (
            <span className={s.medallion} aria-hidden="true">
              <Upload />
            </span>
          )}
          <p className={s.dropTitle}>
            {isBusy
              ? statusTitle
              : isError
                ? "Import failed"
                : "Upload card file here"}
          </p>
          <p className={s.dropTypes}>
            {isBusy
              ? statusDetail
              : isError && errorMessage
                ? errorMessage
                : ".png, .jpg, .webp"}
          </p>
        </div>
      </div>
    </Dialog>
  );
}
