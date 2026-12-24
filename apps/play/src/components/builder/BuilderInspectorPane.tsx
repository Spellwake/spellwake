import { useState, type ReactElement, type ReactNode } from "react";
import { Check, ImageJelly } from "@spellwake/ui/icons";
import {
  SplitStageBackdrop,
  Tooltip,
  useAllowsControlMotion,
} from "@spellwake/ui";
import { WorkbenchEmptyCard } from "../stage";
import type { ArtState } from "../../routes/cards/CardFace";
import { CardPreviewStage } from "../../routes/cards/CardPreviewStage";
import { useContentWarningBlurred } from "../../routes/cards/card-preview-policy";
import { toArtCropUrl } from "../../data/scryfall-images";
import {
  buildBuilderZoomCard,
  type InspectorCardPreview,
} from "./builder-card-preview";
import * as s from "../../routes/builder/builder.css";

export { buildBuilderZoomCard, type InspectorCardPreview };

export type ShowcaseBadgeState = {
  isActive: boolean;
  activeTooltip: string;
  inactiveTooltip: string;
  activeAriaLabel: string;
  inactiveAriaLabel: string;
  onActivate: () => void;
};

/** Keep the last loaded face underneath the next one until the new art covers it. */
function InspectorPreview({
  card,
}: {
  card: InspectorCardPreview;
}): ReactElement {
  const allowMotion = useAllowsControlMotion();
  const [shown, setShown] = useState<InspectorCardPreview | null>(null);
  const [outgoing, setOutgoing] = useState<InspectorCardPreview | null>(null);
  const waiting = Boolean(card.url && shown && shown.url !== card.url);
  const underneath = waiting ? shown : allowMotion && card.url ? outgoing : null;

  const onIncomingState = (state: ArtState) => {
    if (state === "loading") {
      setOutgoing(null);
      return;
    }
    // Failed artwork must reveal the selected card's own fallback.
    setOutgoing(state === "loaded" && allowMotion ? shown : null);
    setShown(state === "loaded" ? card : null);
  };

  return (
    <div className={s.previewStack} aria-busy={waiting}>
      {[underneath, card].map((face, index) => {
        if (!face) return null;
        const current = index === 1;
        const incoming = current && face.url !== shown?.url;
        return (
          <div
            key={face.url ?? "pending"}
            className={s.previewLayer}
            inert={!current || waiting}
            data-waiting={(current && waiting) || undefined}
            data-entering={(current && !waiting && !!underneath) || undefined}
            onAnimationEnd={(event) => {
              if (event.target === event.currentTarget) setOutgoing(null);
            }}
          >
            <CardPreviewStage
              {...face}
              finish={face.finish || "Nonfoil"}
              pending={!face.url}
              size="builder"
              interactiveFoil={current && !waiting}
              showControls={current}
              {...(incoming ? { onStateChange: onIncomingState } : {})}
            />
          </div>
        );
      })}
    </div>
  );
}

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
  const isContentWarningBlurred = useContentWarningBlurred(
    preview?.name ?? fallbackName ?? "",
    preview?.contentWarning,
  );
  return (
    <section
      className={`${s.pane} ${s.inspectorPane}`}
      aria-label={ariaLabel}
    >
      <SplitStageBackdrop
        artUrl={
          isContentWarningBlurred ? null : toArtCropUrl(backdropUrl ?? null)
        }
      />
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
            <InspectorPreview
              card={
                preview ?? {
                  url: null,
                  name: fallbackName ?? "",
                  hideFinishTag: true,
                }
              }
            />
            {children}
          </div>
        )}
      </div>
    </section>
  );
}
