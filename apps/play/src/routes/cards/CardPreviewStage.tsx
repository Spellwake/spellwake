import type { ReactElement } from "react";
import type {
  CardBorderColor,
  NeonInkColor,
  PatternFoilKind,
} from "../../cosmetics/card-foils";
import { CardFace, type ArtState } from "./CardFace";
import * as s from "./card-preview-stage.css";

export type CardPreviewSize = "default" | "compact" | "dialog" | "builder";

/**
 * Canonical centered 3D card preview stage used across Collection, Deck
 * Builder, and Marketplace inspectors. Always mounts the interactive 3D WebGL2
 * card model with consistent breathing room so tilted corners never clip.
 */
export function CardPreviewStage({
  url,
  name,
  finish,
  promoTypes,
  neonColor,
  patternKind,
  serialNumber,
  borderColor,
  squareCorners = false,
  hideFinishTag = false,
  reportStatus = false,
  rotation = 0,
  size = "default",
  onStateChange,
}: {
  url: string | null;
  name: string;
  finish?: string | null | undefined;
  promoTypes?: readonly string[] | null | undefined;
  neonColor?: NeonInkColor | undefined;
  patternKind?: PatternFoilKind | undefined;
  serialNumber?: string | null | undefined;
  borderColor?: CardBorderColor | null | undefined;
  squareCorners?: boolean | undefined;
  hideFinishTag?: boolean;
  reportStatus?: boolean;
  rotation?: 0 | 90 | 180;
  size?: CardPreviewSize;
  onStateChange?: (state: ArtState) => void;
}): ReactElement {
  return (
    <div
      className={
        size === "compact"
          ? `${s.stage} ${s.stageCompact}`
          : size === "builder"
            ? `${s.stage} ${s.stageBuilder}`
            : s.stage
      }
    >
      <div
        className={s.frame}
        data-size={size !== "default" ? size : undefined}
        data-rotation={rotation || undefined}
      >
        <CardFace
          url={url}
          name={name}
          finish={finish}
          promoTypes={promoTypes}
          neonColor={neonColor}
          patternKind={patternKind}
          serialNumber={serialNumber}
          borderColor={borderColor}
          squareCorners={squareCorners}
          interactiveFoil
          hideFinishTag={hideFinishTag}
          reportStatus={reportStatus}
          loading="eager"
          {...(onStateChange ? { onStateChange } : {})}
        />
      </div>
    </div>
  );
}
