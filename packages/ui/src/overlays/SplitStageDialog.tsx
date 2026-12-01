import type { ReactElement, ReactNode, RefObject } from "react";
import { Dialog } from "./Dialog";
import * as s from "./splitStageDialog.css";

export interface SplitStageDialogProps {
  open: boolean;
  /** Accessible dialog title (announced to screen readers). */
  title: string;
  onClose: () => void;
  busy?: boolean;
  /** Hide the top-right floating X when the controls pane provides its own Cancel link. */
  showCloseButton?: boolean;
  returnFocusRef?: RefObject<HTMLElement | null>;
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
 * chamber on the left (#10131a) and lighter smoked-obsidian controls pane on
 * the right (#191d27), locked to a consistent desktop footprint so multi-step
 * flows never shift dimensions.
 */
export function SplitStageDialog({
  open,
  title,
  onClose,
  busy = false,
  showCloseButton = false,
  returnFocusRef,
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
          <span className={s.glow} aria-hidden="true" />
          {showcaseBadge && <div className={s.badge}>{showcaseBadge}</div>}
          <div className={s.stageContent}>{showcase}</div>
        </div>
        <div className={s.controls}>{children}</div>
      </div>
    </Dialog>
  );
}
