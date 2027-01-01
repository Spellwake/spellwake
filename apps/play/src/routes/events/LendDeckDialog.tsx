import { useState } from "react";
import { ActionButton, Dialog } from "@spellwake/ui";
import {
  DeckMultiSelector,
  type DeckMultiOption,
} from "../../components/box-multi-selector/BoxMultiSelector";
import * as d from "./event-dialog.css";

export function LendDeckDialog({
  username,
  decks,
  lentIds,
  pending,
  disabled,
  onSave,
  onClose,
}: {
  username: string;
  decks: readonly DeckMultiOption[];
  lentIds: readonly string[];
  pending: boolean;
  disabled: boolean;
  onSave: (ids: readonly string[]) => Promise<boolean>;
  onClose: () => void;
}) {
  const [selection, setSelection] = useState(() => new Set(lentIds));
  const changed =
    selection.size !== lentIds.length ||
    lentIds.some((id) => !selection.has(id));

  return (
    <Dialog
      open
      title={`Lend decks to ${username}`}
      subtitle="Open Play"
      className={d.shell}
      busy={pending}
      onClose={onClose}
      actions={
        <>
          {decks.length > 0 && (
            <span className={d.footNote}>{selection.size} selected</span>
          )}
          <ActionButton treatment="form" disabled={pending} onClick={onClose}>
            Cancel
          </ActionButton>
          <ActionButton
            emphasis="primary"
            treatment="form"
            pending={pending}
            disabled={disabled || !changed}
            onClick={async () => {
              if (await onSave(Array.from(selection))) onClose();
            }}
          >
            Save
          </ActionButton>
        </>
      }
    >
      <div inert={pending}>
        <DeckMultiSelector
          decks={decks}
          selectedIds={selection}
          onChange={setSelection}
          emptyMessage="No eligible Open Play decks to lend"
        />
      </div>
    </Dialog>
  );
}
