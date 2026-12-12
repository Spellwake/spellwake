import type { ReactElement } from "react";
import {
  ImportListDialog,
  type ImportListOutcome,
} from "../../components/ImportListDialog";
import { isCubeLink, normalizeCubeLink } from "../../data/deck-files";

const CUBE_FILE_TYPES = [".txt", ".csv", ".dck"] as const;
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
 * pasted Cube Cobra/Forge/XMage lists, public Cube Cobra links, and
 * `.txt`/`.csv`/`.dck` exports.
 */
export function ImportCubeDialog({
  onImport,
  onResolveLink,
  onClose,
}: {
  onImport: (
    text: string,
    suggestedName?: string,
  ) => Promise<{ ok: true } | { ok: false; message: string }>;
  onResolveLink: (
    url: string,
  ) => Promise<
    | { status: "ok"; name: string | null; text: string }
    | { status: "fail"; message: string }
  >;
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
      invalidFileMessage="Choose a .txt, .csv, or .dck file."
      link={{
        label: "Cube URL",
        placeholder: "cubecobra.com/cube/list/…",
        hint: "Supports public Cube Cobra links",
        validate: isCubeLink,
        invalidMessage: "Use a Cube Cobra link.",
        normalize: normalizeCubeLink,
        resolve: async (url) => {
          const resolved = await onResolveLink(url);
          if (resolved.status === "fail") return resolved;
          return {
            status: "ok",
            text: resolved.text,
            name: resolved.name ?? undefined,
          };
        },
      }}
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
