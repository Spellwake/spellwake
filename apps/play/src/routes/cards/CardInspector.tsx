import { useEffect, useState, type ReactElement } from "react";
import { Check, RefreshCw, RotateCw } from "@spellwake/ui/icons";
import { ActionButton } from "@spellwake/ui";
import { InspectorArtStage, stageStyles } from "../../components/stage";
import {
  copiesLabel,
  otherPrintingLabel,
  printingLabel,
  type OwnedCard,
  type OwnedPrinting,
} from "../../collection/card-sources";
import { layoutRotationStep } from "../../cosmetics/card-foils";
import { toArtCropUrl } from "../../data/scryfall-images";
import type { ArtState } from "./CardFace";
import { CardPreviewStage } from "./CardPreviewStage";
import * as s from "./cards.css";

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
  const [isBack, setIsBack] = useState(false);
  const [rotated, setRotated] = useState(false);
  useEffect(() => {
    setIsBack(false);
    setRotated(false);
  }, [printing.id]);
  const shown =
    isBack && printing.backUrl ? printing.backUrl : printing.faceUrl;
  const rotationStep = layoutRotationStep(printing.layout, card.type);
  const activeRotation = rotated && rotationStep ? rotationStep : 0;

  return (
    <div
      className={stageStyles.inspectorBody}
      data-in-dialog={inDialog || undefined}
    >
      <InspectorArtStage>
        <CardPreviewStage
          url={shown}
          name={card.name}
          finish={printing.finish}
          promoTypes={printing.promoTypes}
          serialNumber={printing.serialNumber}
          borderColor={printing.borderColor}
          squareCorners={printing.squareCorners}
          rotation={activeRotation}
          flipped={isBack}
          size={inDialog ? "dialog" : "default"}
          reportStatus
          {...(onArtState ? { onStateChange: onArtState } : {})}
        />
      </InspectorArtStage>
      {(printing.backUrl || rotationStep) && (
        <span className={s.flip}>
          {printing.backUrl && (
            <ActionButton
              treatment="compact-form"
              icon={<RefreshCw />}
              onClick={() => setIsBack((back) => !back)}
            >
              Flip card
            </ActionButton>
          )}
          {rotationStep && (
            <ActionButton
              treatment="compact-form"
              icon={<RotateCw />}
              onClick={() => setRotated((value) => !value)}
            >
              {rotated ? "Reset orientation" : `Rotate ${rotationStep}°`}
            </ActionButton>
          )}
        </span>
      )}
      {!inDialog && (
        <div className={s.inspectorHeader}>
          <h2 className={stageStyles.inspectorTitle}>{card.name}</h2>
          <span
            className={s.copiesBadge}
            aria-label={copiesLabel(card.copies)}
          >
            ×{card.copies}
          </span>
        </div>
      )}
      {(() => {
        const otherNote = otherPrintingLabel(card, printing.id);
        return otherNote ? (
          <p className={s.otherPrintingsNote}>{otherNote}</p>
        ) : null;
      })()}
      <h3 className={s.printingsHeading} id={`printings-${card.id}`}>
        Owned printings
      </h3>
      <div
        className={s.rows}
        role="radiogroup"
        aria-labelledby={`printings-${card.id}`}
        onKeyDown={(event) => {
          // Arrow keys move between printings, as in any radio group.
          const step =
            event.key === "ArrowDown" || event.key === "ArrowRight"
              ? 1
              : event.key === "ArrowUp" || event.key === "ArrowLeft"
                ? -1
                : 0;
          if (!step) return;
          event.preventDefault();
          const index = card.printings.findIndex((p) => p.id === printing.id);
          const next =
            card.printings[
              (index + step + card.printings.length) % card.printings.length
            ];
          if (!next) return;
          onChoosePrinting(next);
          const target = event.currentTarget.querySelector<HTMLElement>(
            `[data-printing="${CSS.escape(next.id)}"]`,
          );
          target?.focus();
        }}
      >
        {card.printings.map((owned) => {
          const isChosen = owned.id === printing.id;
          const finishMeta = [
            owned.finish,
            owned.serialNumber ? `#${owned.serialNumber}` : null,
            owned.squareCorners ? "Square Corners" : null,
            owned.borderColor && owned.borderColor !== "black"
              ? `${owned.borderColor.charAt(0).toUpperCase()}${owned.borderColor.slice(1)} Border`
              : null,
          ]
            .filter(Boolean)
            .join(" · ");
          return (
            <button
              key={owned.id}
              type="button"
              role="radio"
              aria-checked={isChosen}
              tabIndex={isChosen ? 0 : -1}
              data-printing={owned.id}
              className={s.row}
              onClick={() => onChoosePrinting(owned)}
            >
              {isChosen ? (
                <Check className={s.tick} aria-hidden="true" />
              ) : (
                <span />
              )}
              {owned.faceUrl ? (
                <img
                  className={s.thumb}
                  src={toArtCropUrl(owned.faceUrl) ?? owned.faceUrl}
                  alt=""
                />
              ) : (
                <span className={s.thumbBlank} />
              )}
              <span className={s.rowText}>
                <span>{printingLabel(owned)}</span>
                <span>{finishMeta}</span>
              </span>
              <span
                className={s.rowCopies}
                aria-label={copiesLabel(owned.copies)}
              >
                ×{owned.copies}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}
