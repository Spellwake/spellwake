import { useState, type ReactElement } from "react";
import { SelectMenu, type SelectOption } from "@spellwake/ui";
import {
  ImportListDialog,
  type ImportListOutcome,
} from "../../components/ImportListDialog";
import {
  DECK_FILE_TYPES,
  MAX_DECK_FILE_BYTES,
  deckTextFromFile,
  isDeckLink,
  normalizeDeckLink,
} from "../../data/deck-files";
import type { Outcome } from "../../decks/deck-sources";

const PASTE_PLACEHOLDER = [
  "Paste your deck list…",
  "",
  "4 Lightning Bolt",
  "1x Sol Ring (CMM) 410",
  "2 Ponder [LRW]",
].join("\n");

/**
 * Import deck: thin wrapper over the shared ImportListDialog configured for
 * pasted lists, Moxfield/Archidekt links, and .txt/.dek/.cod files.
 */
export function ImportDeckDialog({
  formats,
  initialFormatId,
  onImport,
  onResolveLink,
  onClose,
}: {
  formats?: readonly SelectOption[];
  initialFormatId?: string | undefined;
  onImport: (
    text: string,
    name?: string,
    formatId?: string,
  ) => Promise<Outcome>;
  onResolveLink: (
    url: string,
  ) => Promise<Outcome<{ name: string | null; text: string }>>;
  onClose: () => void;
}): ReactElement {
  const [selectedFormatId, setSelectedFormatId] = useState<string>(
    initialFormatId ?? formats?.[0]?.value ?? "",
  );
  const [hasPickedFormat, setHasPickedFormat] = useState(false);

  return (
    <ImportListDialog
      title="Import deck"
      sourceLabel="Deck source"
      listLabel="Deck list"
      pastePlaceholder={PASTE_PLACEHOLDER}
      emptyPasteMessage="Paste a deck list."
      dropPrompt="Drop a deck file here"
      fileExtensions={DECK_FILE_TYPES}
      maxFileBytes={MAX_DECK_FILE_BYTES}
      invalidFileMessage="Choose a .txt, .dek, .cod, .dec, .dck, .mwdeck, or .csv file."
      extraFields={
        formats && formats.length > 0 ? (
          <SelectMenu
            label="Format"
            placeholder="Select format…"
            value={selectedFormatId}
            options={formats}
            onValueChange={(next) => {
              setSelectedFormatId(next);
              setHasPickedFormat(true);
            }}
          />
        ) : undefined
      }
      parseFile={(filename, contents) => {
        const read = deckTextFromFile(filename, contents);
        return read.status === "read"
          ? { status: "ok", text: read.text }
          : { status: "fail" };
      }}
      link={{
        label: "Deck URL",
        placeholder: "Paste deck link…",
        hint: "Supports public Moxfield and Archidekt deck links",
        validate: isDeckLink,
        invalidMessage: "Use a Moxfield or Archidekt deck link.",
        normalize: normalizeDeckLink,
        resolve: async (url) => {
          const resolved = await onResolveLink(url);
          if (resolved.status === "fail") return resolved;
          return {
            status: "ok",
            text: resolved.value.text,
            name: resolved.value.name ?? undefined,
          };
        },
      }}
      onImport={async (text, name): Promise<ImportListOutcome> => {
        const outcome = await onImport(
          text,
          name,
          hasPickedFormat && selectedFormatId ? selectedFormatId : undefined,
        );
        return outcome.status === "fail" ? outcome : { status: "ok" };
      }}
      onClose={onClose}
    />
  );
}
