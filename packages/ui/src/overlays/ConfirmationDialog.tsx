import type { ReactNode, RefObject } from "react";
import { ActionButton } from "../button/ActionButton";
import { Dialog } from "./Dialog";
import * as s from "./confirmation.css";

export interface ConfirmationActionsProps {
  cancelLabel: string;
  confirmLabel: string;
  tone?: "gold" | "danger";
  pending?: boolean;
  /**
   * Holds the dialog open with its terms while an outcome is unknown: the
   * secondary action, close, Escape and a press outside do nothing. The
   * primary action stays available, as Check status.
   */
  locked?: boolean;
  /** Disables the primary action, as when a known reason prevents it. */
  confirmDisabled?: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}

/** Secondary action first in both the visual and keyboard order. */
export function ConfirmationActions({
  cancelLabel,
  confirmLabel,
  tone = "gold",
  pending = false,
  locked = false,
  confirmDisabled = false,
  onCancel,
  onConfirm,
}: ConfirmationActionsProps) {
  return (
    <footer className={s.actions} data-tone={tone}>
      <ActionButton
        data-cancel=""
        disabled={pending || locked}
        onClick={onCancel}
      >
        {cancelLabel}
      </ActionButton>
      <ActionButton
        pending={pending}
        pendingPlacement="center"
        disabled={confirmDisabled}
        onClick={onConfirm}
      >
        {confirmLabel}
      </ActionButton>
    </footer>
  );
}

export interface ConfirmationDialogProps extends ConfirmationActionsProps {
  open: boolean;
  title: string;
  description?: ReactNode;
  children?: ReactNode;
  /** Legacy domain hint kept optional for call-site compatibility; all confirmations share one unified Dialog shell. */
  appearance?: "social" | "lobby" | "trade" | "match" | "market";
  compact?: boolean;
  /** Wide trade decision layout. */
  wide?: boolean;
  divider?: boolean;
  dismissOnBackdrop?: boolean;
  /** Explicit return target for menu-launched dialogs and pointer invokers in WebKit. */
  returnFocusRef?: RefObject<HTMLElement | null>;
}

/**
 * Unified confirmation modal backed by `<Dialog>` across desktop and phone.
 * Mount across open and close transitions; the owner runs the confirmed
 * command and supplies its pending/locked state.
 */
export function ConfirmationDialog({
  open,
  title,
  description,
  children,
  wide = false,
  dismissOnBackdrop = false,
  returnFocusRef,
  ...actions
}: ConfirmationDialogProps) {
  const busy = (actions.pending ?? false) || (actions.locked ?? false);
  function dismiss() {
    if (open && !busy) actions.onCancel();
  }
  return (
    <Dialog
      open={open}
      title={title}
      size={wide ? "standard" : "compact"}
      busy={busy}
      dismissOnBackdrop={dismissOnBackdrop}
      onClose={dismiss}
      {...(returnFocusRef ? { returnFocusRef } : {})}
    >
      {description && <p className={s.description}>{description}</p>}
      {children}
      <ConfirmationActions {...actions} />
    </Dialog>
  );
}
