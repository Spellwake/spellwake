import type { ReactElement, ReactNode, RefObject } from "react";
import { Dialog } from "./Dialog";
import * as s from "./splitStageDialog.css";

export interface SplitStageBackdropProps {
  /** Optional artwork URL rendered softly blurred behind the preview subject. */
  artUrl?: string | null;
}

/**
 * Card backdrops must always use the card's artwork crop (`art_crop`), never
 * the full card frame (`normal`, `large`, `small`, `png`, `border_crop`).
 */
function normalizeBackdropArtUrl(url: string | null | undefined): string | null {
  if (!url) return null;
  return url.replace(
    /^(https:\/\/cards\.scryfall\.io\/)(?:normal|large|small|png|border_crop)(\/)/i,
    "$1art_crop$2",
  );
}

/**
 * Shared atmospheric artwork backdrop + obsidian vignette for the left preview
 * chamber of every Split Stage dialog. Falls back cleanly to the chamber's
 * deep obsidian radial surface when `artUrl` is absent.
 */
export function SplitStageBackdrop({
  artUrl,
}: SplitStageBackdropProps): ReactElement {
  const resolvedArtUrl = normalizeBackdropArtUrl(artUrl);
  return (
    <div className={s.backdrop} aria-hidden="true">
      {resolvedArtUrl && (
        <img
          key={resolvedArtUrl}
          className={s.backdropImage}
          src={resolvedArtUrl}
          crossOrigin="anonymous"
          alt=""
          draggable={false}
        />
      )}
      <span className={s.backdropVignette} />
    </div>
  );
}

export interface SplitStageDialogProps {
  open: boolean;
  /** Accessible dialog title (announced to screen readers). */
  title: string;
  onClose: () => void;
  busy?: boolean;
  /** Hide the top-right floating X when the controls pane provides its own Cancel link. */
  showCloseButton?: boolean;
  returnFocusRef?: RefObject<HTMLElement | null>;
  /** Optional artwork URL blurred behind the left showcase subject. */
  backdropArtUrl?: string | null;
  /** Optional badge pinned in the top-right corner of the left showcase chamber (e.g., Foil pill). */
  showcaseBadge?: ReactNode;
  /** Visual subject centered inside the darker left showcase chamber. */
  showcase: ReactNode;
  /** Controls, ledger, and actions rendered in the lighter right pane. */
  children: ReactNode;
  className?: string;
}

/**
 * Shared Two-Tone Split Stage dialog primitive: darker charcoal-gray showcase
 * chamber on the left (#10131a) with ambient artwork backdrop and lighter
 * smoked-obsidian controls pane on the right (#191d27), locked to a consistent
 * desktop footprint so multi-step flows never shift dimensions.
 */
export function SplitStageDialog({
  open,
  title,
  onClose,
  busy = false,
  showCloseButton = false,
  returnFocusRef,
  backdropArtUrl,
  showcaseBadge,
  showcase,
  children,
  className,
}: SplitStageDialogProps): ReactElement {
  const classes = [
    s.dialog,
    showCloseButton ? "" : s.noClose,
    className ?? "",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <Dialog
      open={open}
      title={title}
      chrome="bare"
      className={classes}
      busy={busy}
      {...(returnFocusRef ? { returnFocusRef } : {})}
      onClose={onClose}
    >
      <div className={s.grid}>
        <div className={s.showcase}>
          <SplitStageBackdrop artUrl={backdropArtUrl ?? null} />
          <span className={s.glow} aria-hidden="true" />
          {showcaseBadge && <div className={s.badge}>{showcaseBadge}</div>}
          <div className={s.stageContent}>{showcase}</div>
        </div>
        <div className={s.controls}>{children}</div>
      </div>
    </Dialog>
  );
}
