import { atomWithStorage } from "jotai/utils";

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
