import { rotationControl } from "./CardZoomOverlay";
import { useEffect, useState, type ReactElement, type ReactNode } from "react";
import { Check, RefreshCw } from "@spellwake/ui/icons";
import { ActionButton, SplitStageBackdrop } from "@spellwake/ui";
import { SetBadge } from "../../components/SetBadge";
import { TreatmentTagList } from "../../components/TreatmentTagList";
import { InspectorArtStage } from "../../components/stage";
import {
  copiesLabel,
  printingLabel,
  type OwnedCard,
  type OwnedPrinting,
} from "../../collection/card-sources";
import {
  zoomRotationStep,
  parseTreatmentTags,
} from "../../cosmetics/card-foils";
import { toArtCropUrl } from "../../data/scryfall-images";
import { resolveCardDisplayName } from "../../data/card-display-name";
import type { ArtState } from "./CardFace";
import { CardPreviewStage } from "./CardPreviewStage";
import {
  resolveCardFlipPreview,
  useContentWarningBlurred,
} from "./card-preview-policy";
import * as s from "./cards.css";

export interface CardPrintingRowItem {
  readonly id: string;
  readonly primaryLabel: ReactNode;
  readonly secondaryLabel: ReactNode;
  readonly thumbUrl: string | null;
  readonly copies?: number | undefined;
  readonly isUnlimitedBasic?: boolean | undefined;
  readonly blurThumb?: boolean | undefined;
}

function PrintingThumb({
  url,
  blurred = false,
}: {
  url: string | null;
  blurred?: boolean;
}): ReactElement {
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    setFailed(false);
  }, [url]);
  if (!url || failed) return <span className={s.thumbBlank} />;
  return (
    <img
      className={blurred ? `${s.thumb} ${s.faceImageBlurred}` : s.thumb}
      style={blurred ? { clipPath: "inset(0 round 6px)" } : undefined}
      src={url}
      alt=""
      decoding="async"
      onError={() => setFailed(true)}
    />
  );
}

/**
 * Shared Printings radio list used identically by Collection Cards and Custom
 * Cards inspectors so spacing, typography, thumbnails, and keyboard navigation
 * are 100% consistent.
 */
export function CardPrintingsList({
  headingId,
  items,
  selectedId,
  onSelect,
}: {
  headingId: string;
  items: readonly CardPrintingRowItem[];
  selectedId: string;
  onSelect: (id: string) => void;
}): ReactElement {
  return (
    <section className={s.printings} aria-labelledby={headingId}>
      <h3 className={s.printingsHeading} id={headingId}>
        Printings
      </h3>
      <div
        className={s.rows}
        role="radiogroup"
        aria-labelledby={headingId}
        onKeyDown={(event) => {
          const step =
            event.key === "ArrowDown" || event.key === "ArrowRight"
              ? 1
              : event.key === "ArrowUp" || event.key === "ArrowLeft"
                ? -1
                : 0;
          if (!step || items.length < 2) return;
          event.preventDefault();
          const index = items.findIndex((item) => item.id === selectedId);
          const next = items[(index + step + items.length) % items.length];
          if (!next) return;
          onSelect(next.id);
          const target = event.currentTarget.querySelector<HTMLElement>(
            `[data-printing="${CSS.escape(next.id)}"]`,
          );
          target?.focus();
        }}
      >
        {items.map((item) => {
          const isChosen = item.id === selectedId;
          return (
            <button
              key={item.id}
              type="button"
              role="radio"
              aria-checked={isChosen}
              tabIndex={isChosen ? 0 : -1}
              data-printing={item.id}
              className={s.row}
              onClick={() => onSelect(item.id)}
            >
              <PrintingThumb
                url={item.thumbUrl}
                blurred={Boolean(item.blurThumb)}
              />
              <span className={s.rowText}>
                <span>{item.primaryLabel}</span>
                {item.secondaryLabel && <span>{item.secondaryLabel}</span>}
              </span>
              {isChosen ? (
                <Check className={s.tick} aria-hidden="true" />
              ) : (
                <span />
              )}
              {item.isUnlimitedBasic ? (
                <span className={s.rowCopies} aria-label="Unlimited copies">
                  ×<span className={s.infinity}>∞</span>
                </span>
              ) : item.copies !== undefined ? (
                <span
                  className={s.rowCopies}
                  aria-label={copiesLabel(item.copies)}
                >
                  ×{item.copies}
                </span>
              ) : (
                <span />
              )}
            </button>
          );
        })}
      </div>
    </section>
  );
}

/**
 * The chosen card, read-only: its face large, its name and total copies, and
 * every owned printing with its own count. Choosing a printing changes the
 * face, never a count. Two-faced printings can be flipped; landscape/split/flip
 * layouts can be rotated 90 or 180 degrees.
 */
export function CardInspector({
  card,
  printing,
  onChoosePrinting,
  inDialog = false,
  onArtState,
}: {
  card: OwnedCard;
  printing: OwnedPrinting;
  onChoosePrinting: (printing: OwnedPrinting) => void;
  /** In a dialog the name and count are its title, so they are not repeated. */
  inDialog?: boolean;
  onArtState?: (state: ArtState) => void;
}): ReactElement {
  const [viewState, setViewState] = useState<{
    printingId: string;
    isBack: boolean;
    rotated: boolean;
  }>({ printingId: printing.id, isBack: false, rotated: false });
  const isBack = viewState.printingId === printing.id ? viewState.isBack : false;
  const rotated =
    viewState.printingId === printing.id ? viewState.rotated : false;
  const display = resolveCardDisplayName(card.name, printing.flavorName);
  const flipResolution = resolveCardFlipPreview({
    url: printing.faceUrl,
    backUrl: printing.backUrl,
    layout: printing.layout,
    rulesText: card.rules,
    name: card.name,
  });
  const layout = flipResolution.layout;
  const canFlip = flipResolution.canFlip;
  const effectiveBack = canFlip && isBack;
  const rotationStep = zoomRotationStep(layout, card.type, effectiveBack);
  const activeRotation = rotated && rotationStep ? rotationStep : 0;
  const { RotateIcon, rotationLabel } = rotationControl(
    rotationStep,
    activeRotation,
  );
  const isContentWarningBlurred = useContentWarningBlurred(card.name);
  const copies = card.isUnlimitedBasic
    ? "Unlimited copies"
    : copiesLabel(card.copies);
  const handleToggleFlip = (nextBack: boolean): void => {
    const keepRotated =
      rotated && Boolean(zoomRotationStep(layout, card.type, nextBack));
    setViewState({
      printingId: printing.id,
      isBack: nextBack,
      rotated: keepRotated,
    });
  };
  const handleSetRotated = (nextRotated: boolean): void => {
    setViewState({
      printingId: printing.id,
      isBack: effectiveBack,
      rotated: nextRotated,
    });
  };

  return (
    <div className={s.split} data-in-dialog={inDialog || undefined}>
      {inDialog && (
        <SplitStageBackdrop
          artUrl={
            isContentWarningBlurred ? null : toArtCropUrl(printing.faceUrl)
          }
        />
      )}
      <span className={s.showcaseGlow} aria-hidden="true" />
      <div className={s.showcase}>
        <InspectorArtStage>
          <CardPreviewStage
            url={printing.faceUrl}
            backUrl={flipResolution.backUrl}
            name={display.inlineText}
            finish={printing.finish}
            setCode={printing.setCode}
            collectorNumber={printing.number}
            layout={layout}
            typeLine={card.type}
            rulesText={card.rules}
            promoTypes={printing.promoTypes}
            serialNumber={printing.serialNumber}
            borderColor={printing.borderColor}
            squareCorners={printing.squareCorners}
            rotation={activeRotation}
            flipped={effectiveBack}
            onFlippedChange={canFlip ? handleToggleFlip : undefined}
            onRotationChange={(next) => handleSetRotated(next !== 0)}
            size={inDialog ? "dialog" : "default"}
            reportStatus
            {...(onArtState ? { onStateChange: onArtState } : {})}
          />
        </InspectorArtStage>
        {(canFlip || rotationStep) && (
          <span className={s.flip}>
            {canFlip && (
              <ActionButton
                treatment="compact-form"
                icon={<RefreshCw />}
                onClick={() => handleToggleFlip(!effectiveBack)}
              >
                {effectiveBack ? "Show front" : "Flip card"}
              </ActionButton>
            )}
            {rotationStep && (
              <ActionButton
                treatment="compact-form"
                icon={<RotateIcon />}
                onClick={() => handleSetRotated(!rotated)}
              >
                {rotated ? "Reset orientation" : rotationLabel}
              </ActionButton>
            )}
          </span>
        )}
        {!inDialog && (
          <div className={s.identity}>
            <h2 className={s.title}>{display.primary}</h2>
            <p className={s.identityMeta}>
              {display.oracleSubtitle
                ? `${display.oracleSubtitle} · ${copies}`
                : copies}
            </p>
          </div>
        )}
      </div>
      <div className={s.details}>
        <CardPrintingsList
          headingId={`printings-${card.id}`}
          selectedId={printing.id}
          items={card.printings.map((owned) => {
            const hasSet = Boolean(owned.setCode || owned.setName);
            const tags = [
              ...parseTreatmentTags(owned.finish),
              ...(owned.serialNumber ? [`#${owned.serialNumber}`] : []),
              ...(owned.squareCorners ? ["Square Corners"] : []),
              ...(owned.borderColor &&
              owned.borderColor !== "black" &&
              owned.borderColor !== "borderless"
                ? [
                    `${owned.borderColor.charAt(0).toUpperCase()}${owned.borderColor.slice(1)} Border`,
                  ]
                : []),
            ];
            const rowFlavor = resolveCardDisplayName(
              card.name,
              owned.flavorName,
            );
            return {
              id: owned.id,
              primaryLabel: (
                <span className={s.rowPrimary}>
                  {hasSet ? (
                    <SetBadge
                      setCode={owned.setCode}
                      setName={owned.setName}
                      variant="icon"
                      size="md"
                    />
                  ) : null}
                  {owned.number ? (
                    <>
                      {hasSet && <span aria-hidden="true">·</span>}
                      <span>{owned.number}</span>
                    </>
                  ) : !hasSet ? (
                    <span>{printingLabel(owned)}</span>
                  ) : null}
                  {rowFlavor.oracleSubtitle ? (
                    <>
                      <span aria-hidden="true">·</span>
                      <span className={s.rowFlavorName}>{rowFlavor.primary}</span>
                    </>
                  ) : null}
                </span>
              ),
              secondaryLabel:
                tags.length > 0 ? <TreatmentTagList tags={tags} /> : null,
              thumbUrl: owned.faceUrl
                ? (toArtCropUrl(owned.faceUrl) ?? owned.faceUrl)
                : null,
              blurThumb: isContentWarningBlurred,
              copies: owned.copies,
              ...(owned.isUnlimitedBasic ? { isUnlimitedBasic: true } : {}),
            };
          })}
          onSelect={(id) => {
            const found = card.printings.find((p) => p.id === id);
            if (found) onChoosePrinting(found);
          }}
        />
      </div>
    </div>
  );
}
