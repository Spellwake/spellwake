import { useEffect, useState, type ReactElement } from "react";
import { Check, Copy } from "@spellwake/ui/icons";
import { ActionButton, Dialog, toast } from "@spellwake/ui";
import { saveTextFile, textFileName } from "../../lib/save-text-file";
import * as s from "../../routes/builder/builder.css";

export type BuilderExportDialogProps = {
  open: boolean;
  /** Entity kind for labels and filenames ("deck" | "cube"). */
  kind: "deck" | "cube";
  /** Display name of the deck or cube, used for the downloaded `.txt` filename. */
  itemName: string;
  /** Formatted plain-text list to copy or download. */
  exportText: string;
  onClose: () => void;
};

/**
 * Shared export dialog for Deck Builder and Cube Builder:
 * read-only list preview, clipboard copy with inline confirmation,
 * and `.txt` file download.
 */
export function BuilderExportDialog({
  open,
  kind,
  itemName,
  exportText,
  onClose,
}: BuilderExportDialogProps): ReactElement {
  const [copyCount, setCopyCount] = useState(0);
  const copied = copyCount > 0;
  useEffect(() => {
    if (!copyCount) return;
    const timer = window.setTimeout(() => setCopyCount(0), 1800);
    return () => window.clearTimeout(timer);
  }, [copyCount]);
  const label = kind === "deck" ? "Deck" : "Cube";
  const isEmpty = exportText.trim().length === 0;

  return (
    <Dialog
      open={open}
      title={`Export ${kind}`}
      onClose={() => {
        setCopyCount(0);
        onClose();
      }}
      actions={
        <ActionButton
          treatment="compact-form"
          emphasis="primary"
          disabled={isEmpty}
          onClick={() =>
            void saveTextFile(textFileName(itemName, kind), exportText).then(
              (outcome) => {
                if (outcome === "saved") toast.success(`${label} list saved.`);
                if (outcome === "failed")
                  toast.error("Couldn’t save the file.");
              },
            )
          }
        >
          Download .txt
        </ActionButton>
      }
    >
      <div className={s.exportBox}>
        <button
          type="button"
          className={s.exportCopy}
          aria-label={copied ? `Copied ${kind} list` : `Copy ${kind} list`}
          title={copied ? "Copied" : `Copy ${kind} list`}
          data-copied={copied ? "true" : undefined}
          disabled={isEmpty}
          onClick={() => {
            void navigator.clipboard.writeText(exportText).then(
              () => setCopyCount((count) => count + 1),
              () => toast.error("Couldn’t copy list."),
            );
          }}
        >
          {copied ? <Check aria-hidden="true" /> : <Copy aria-hidden="true" />}
        </button>
        <textarea
          className={s.exportText}
          aria-label={`${label} list`}
          readOnly
          value={exportText || "No cards yet."}
          onFocus={(event) => event.currentTarget.select()}
        />
      </div>
    </Dialog>
  );
}
