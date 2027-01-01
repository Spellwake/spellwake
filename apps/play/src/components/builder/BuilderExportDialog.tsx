import { useEffect, useState, type ReactElement } from "react";
import { Check, Copy } from "@spellwake/ui/icons";
import { ActionButton, Dialog, toast } from "@spellwake/ui";
import { saveTextFile, textFileName } from "../../lib/save-text-file";
import * as stage from "../stage-dialog.css";
import * as s from "./builder-export.css";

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
 * the list fills a read-only chamber, with copy (confirmed in place) and
 * `.txt` download together in the footer.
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
      {...(itemName.trim() ? { subtitle: itemName } : {})}
      className={s.shell}
      onClose={() => {
        setCopyCount(0);
        onClose();
      }}
      actions={
        <>
          <ActionButton
            treatment="form"
            className={s.copy}
            icon={copied ? <Check /> : <Copy />}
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
            {copied ? "Copied" : "Copy"}
          </ActionButton>
          <ActionButton
            treatment="form"
            emphasis="primary"
            className={stage.footerAction}
            disabled={isEmpty}
            onClick={() =>
              void saveTextFile(textFileName(itemName, kind), exportText).then(
                (outcome) => {
                  if (outcome === "saved")
                    toast.success(`${label} list saved.`);
                  if (outcome === "failed")
                    toast.error("Couldn’t save the file.");
                },
              )
            }
          >
            Download .txt
          </ActionButton>
        </>
      }
    >
      <div className={stage.chamber}>
        <textarea
          className={stage.listText}
          aria-label={`${label} list`}
          readOnly
          value={exportText || "No cards yet."}
          onFocus={(event) => event.currentTarget.select()}
        />
      </div>
    </Dialog>
  );
}
