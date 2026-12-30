import { atomWithStorage } from "jotai/utils";

/** Cached per-deck legality issues written by DeckBuilderPage and shown on DeckShelfPage. */
export type CachedDeckIssues = {
  formatId: string;
  revisionId: string | null;
  issues: string[];
};

export const deckIssuesCacheAtom = atomWithStorage<
  Record<string, CachedDeckIssues>
>("spellwake:decks:legality-issues:v1", {});

/** The format last chosen on each signed-in shelf. */
export const accountLastFormatAtoms = {
  open: atomWithStorage<string | null>(
    "spellwake:decks:last-format-id:open",
    null,
  ),
  collection: atomWithStorage<string | null>(
    "spellwake:decks:last-format-id:collection",
    null,
  ),
} as const;
