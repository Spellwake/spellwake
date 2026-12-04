import type { ReactElement } from "react";
import {
  ImportListDialog,
  type ImportListOutcome,
} from "../../components/ImportListDialog";

const CUBE_FILE_TYPES = [".txt", ".csv"] as const;
const MAX_CUBE_FILE_BYTES = 2 * 1024 * 1024;

const PASTE_PLACEHOLDER = [
  "Paste your cube list…",
  "",
  "1 Black Lotus",
  "1 Ancestral Recall",
  "1 Lightning Bolt [burn]",
].join("\n");

/**
 * Import cube: thin wrapper over the shared ImportListDialog configured for
 * pasted CubeCobra/plain-text lists and .txt/.csv exports.
 */
export function ImportCubeDialog({
  onImport,
  onClose,
}: {
  onImport: (
    text: string,
    suggestedName?: string,
  ) => Promise<{ ok: true } | { ok: false; message: string }>;
  onClose: () => void;
}): ReactElement {
  return (
    <ImportListDialog
      title="Import cube"
      sourceLabel="Cube source"
      listLabel="Cube list"
      pastePlaceholder={PASTE_PLACEHOLDER}
      emptyPasteMessage="Paste a cube list."
      dropPrompt="Drop a cube file here"
      fileExtensions={CUBE_FILE_TYPES}
      maxFileBytes={MAX_CUBE_FILE_BYTES}
      invalidFileMessage="Choose a .txt or .csv file."
      onImport={async (text, suggestedName): Promise<ImportListOutcome> => {
        const outcome = await onImport(text, suggestedName);
        return outcome.ok
          ? { status: "ok" }
          : { status: "fail", message: outcome.message };
      }}
      onClose={onClose}
    />
  );
}
