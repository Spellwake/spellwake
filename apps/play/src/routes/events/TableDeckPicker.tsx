import { useMemo, type ReactElement } from "react";
import { DeckThumbnail } from "../../components/DeckThumbnail";
import { SelectMenu, type SelectOption } from "@spellwake/ui";
import type { LobbyDeckOption } from "./TableLobbyView";
import * as s from "./table-lobby.css";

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
        return {
          value: d.revisionId,
          label: d.name,
          disabled: Boolean(d.hasIssues),
          leading: <DeckThumbnail deck={d} className={s.boxOptionStill} />,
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
