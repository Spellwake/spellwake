import type { ReactElement, ReactNode } from "react";
import { Check, ImageJelly } from "@spellwake/ui/icons";
import { SplitStageBackdrop, Tooltip } from "@spellwake/ui";
import { WorkbenchEmptyCard } from "../stage";
import { CardPreviewStage } from "../../routes/cards/CardPreviewStage";
import { toArtCropUrl } from "../../data/scryfall-images";
import * as s from "../../routes/builder/builder.css";

export type ShowcaseBadgeState = {
  isActive: boolean;
  activeTooltip: string;
  inactiveTooltip: string;
  activeAriaLabel: string;
  inactiveAriaLabel: string;
  onActivate: () => void;
};

export type InspectorCardPreview = {
  url: string | null;
  name: string;
  finish?: string | null;
  setCode?: string | null;
  layout?: string | null;
  collectorNumber?: string | null;
  promoTypes?: readonly string[] | null;
  hideFinishTag?: boolean;
};

export type BuilderInspectorPaneProps = {
  ariaLabel?: string;
  /** Full card image or art_crop URL used for the ambient split-stage backdrop. */
  backdropUrl: string | null | undefined;
  /** Optional top-left showcase / face card toggle badge. */
  showcase?: ShowcaseBadgeState | null;
  /** Optional top-right legality / issue badge. */
  issueBadge?: ReactNode;
  /** True when a card or entry is currently selected. */
  hasSelection: boolean;
  /** Card preview data when metadata is loaded; null falls back to quiet title or empty card. */
  preview: InspectorCardPreview | null;
  /** Fallback card name shown if an entry is selected before metadata resolves. */
  fallbackName?: string | null;
  /** Controls rendered below the card preview (QuantityControl, moves, PrintingPicker, roles/tags). */
  children?: ReactNode;
};

/**
 * Shared left-hand card inspector pane for Deck Builder and Cube Builder:
 * SplitStageBackdrop, unified showcase/face-card Tooltip badge, CardPreviewStage,
 * and domain action slots.
 */
export function BuilderInspectorPane({
  ariaLabel = "Selected card",
  backdropUrl,
  showcase,
  issueBadge,
  hasSelection,
  preview,
  fallbackName,
  children,
}: BuilderInspectorPaneProps): ReactElement {
  return (
    <section
      className={`${s.pane} ${s.inspectorPane}`}
      aria-label={ariaLabel}
    >
      <SplitStageBackdrop artUrl={toArtCropUrl(backdropUrl ?? null)} />
      {showcase && (
        <Tooltip
          text={
            showcase.isActive
              ? showcase.activeTooltip
              : showcase.inactiveTooltip
          }
          placement="right"
          className={s.faceBadge}
          data-active={showcase.isActive ? "true" : undefined}
          aria-label={
            showcase.isActive
              ? showcase.activeAriaLabel
              : showcase.inactiveAriaLabel
          }
          aria-pressed={showcase.isActive}
          onClick={() => {
            if (!showcase.isActive) showcase.onActivate();
          }}
        >
          {showcase.isActive ? (
            <Check aria-hidden="true" />
          ) : (
            <ImageJelly aria-hidden="true" />
          )}
        </Tooltip>
      )}
      {issueBadge}
      <div className={s.inspector}>
        {!hasSelection ? (
          <WorkbenchEmptyCard />
        ) : (
          <div className={s.inspectorCardMotion}>
            <CardPreviewStage
              url={preview?.url ?? null}
              name={preview?.name ?? fallbackName ?? ""}
              finish={preview?.finish || "Nonfoil"}
              setCode={preview?.setCode}
              layout={preview?.layout}
              collectorNumber={preview?.collectorNumber}
              promoTypes={preview?.promoTypes ?? null}
              hideFinishTag={preview ? (preview.hideFinishTag ?? false) : true}
              pending={!preview || !preview.url}
              size="builder"
            />
            {children}
          </div>
        )}
      </div>
    </section>
  );
}
