import { useMemo, type ReactElement } from "react";
import {
  DeckBoxStill,
  DEFAULT_APPEARANCE,
  type BoxAppearance,
} from "@spellwake/deck-box";
import { SelectMenu, type SelectOption } from "@spellwake/ui";
import type { LobbyDeckOption } from "./TableLobbyView";
import * as s from "./table-lobby.css";

const DECK_BOX_MODEL_URL = `${import.meta.env.BASE_URL}models/deck-box-leather.glb?v=9c6e2b10`;
const DECK_BOX_ARTWORK_URL = import.meta.env.BASE_URL;

export function TableDeckPicker({
  decks,
  value,
  disabled,
  inLobby = false,
  onChange,
}: {
  decks: readonly LobbyDeckOption[];
  value: string;
  disabled: boolean;
  inLobby?: boolean;
  onChange: (revisionId: string) => void;
}): ReactElement {
  const deckOptions = useMemo<SelectOption[]>(
    () =>
      decks.map((d) => {
        const appearance: BoxAppearance = d.appearance ?? {
          ...DEFAULT_APPEARANCE,
          faceArt: d.showcaseArtUrl ?? null,
        };
        return {
          value: d.revisionId,
          label: d.name,
          disabled: Boolean(d.hasIssues),
          leading: (
            <DeckBoxStill
              appearance={appearance}
              modelUrl={DECK_BOX_MODEL_URL}
              artworkUrl={DECK_BOX_ARTWORK_URL}
              className={s.boxOptionStill}
            />
          ),
          ...(d.lentByHost
            ? {
                secondary: (
                  <span className={s.deckOptionMeta}>Borrowed from host</span>
                ),
              }
            : {}),
          ...(d.hasIssues
            ? {
                trailing: <span className={s.deckOptionIssue}>Issues</span>,
              }
            : {}),
        };
      }),
    [decks],
  );

  return (
    <SelectMenu
      label="Deck"
      variant={inLobby ? "toolbar" : "form"}
      searchable
      searchPlaceholder="Search decks…"
      placeholder="Select a deck…"
      emptyMessage={decks.length ? "No matching decks" : "No eligible decks"}
      menuOffset={inLobby ? 30 : 5}
      value={value}
      options={deckOptions}
      disabled={disabled}
      onValueChange={(revision) => {
        if (revision !== value) onChange(revision);
      }}
    />
  );
}
