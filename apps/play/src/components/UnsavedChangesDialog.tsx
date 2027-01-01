import type { ReactElement } from "react";
import { ActionButton, Dialog } from "@spellwake/ui";
import * as u from "./utility-dialog.css";

export interface UnsavedChangesDialogProps {
  open: boolean;
  /** Display name of the unsaved item (e.g. "Untitled"). */
  itemName: string;
  /** Disables actions and prevents dismissing while a save is in flight. */
  isSaving?: boolean;
  /** Dismisses the dialog and keeps editing. */
  onClose: () => void;
  /** Discards unsaved changes and continues leaving. */
  onDiscard: () => void;
  /** Saves changes before leaving. */
  onSave: () => void;
}

/**
 * Shared confirmation modal shown when leaving a builder with unsaved edits.
 * Used across Deck Builder, Cube Builder, and Custom Card Builder so every
 * builder presents the exact same prompt and actions.
 */
export function UnsavedChangesDialog({
  open,
  itemName,
  isSaving = false,
  onClose,
  onDiscard,
  onSave,
}: UnsavedChangesDialogProps): ReactElement {
  return (
    <Dialog
      open={open}
      size="compact"
      className={u.shell}
      title="Unsaved changes"
      busy={isSaving}
      onClose={onClose}
      actions={
        <>
          <ActionButton
            treatment="form"
            className={u.secondaryAction}
            disabled={isSaving}
            onClick={onDiscard}
          >
            Discard
          </ActionButton>
          <ActionButton
            treatment="form"
            emphasis="primary"
            className={u.primaryAction}
            pending={isSaving}
            disabled={isSaving}
            onClick={onSave}
          >
            Save
          </ActionButton>
        </>
      }
    >
      <p className={u.lead}>
        Save your changes to <strong>{itemName}</strong>?
      </p>
    </Dialog>
  );
}
