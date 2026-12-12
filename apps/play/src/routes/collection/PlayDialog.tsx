import { useEffect, useState, type ReactElement } from "react";
import { Medal, Users } from "@spellwake/ui/icons";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  type PortraitSealId,
} from "@spellwake/rank-emblem/spec";
import { ActionButton, Dialog } from "@spellwake/ui";
import type { Portrait as PortraitData } from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";
import type { PlayMode } from "../../decks/deck-sources";
import type { FindMatchSource, MatchLength } from "../../play/find-match";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import * as s from "./play-dialog.css";

/** The time spent searching, as "0:12". */
function Elapsed({ since }: { since: number }): ReactElement {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const tick = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(tick);
  }, []);
  const seconds = Math.max(0, Math.floor((now - since) / 1000));
  return (
    <span className={s.elapsed}>
      {Math.floor(seconds / 60)}:{String(seconds % 60).padStart(2, "0")}
    </span>
  );
}

/**
 * Simple two-option Play modal for a deck: jump straight into Ranked
 * matchmaking, or open Create table with this deck's format pre-selected.
 */
export function PlayDialog({
  deck,
  mode,
  find,
  player,
  onCreateTable,
  onClose,
}: {
  deck: { name: string; format: string };
  mode: PlayMode;
  find: FindMatchSource;
  /** Optional player portrait and seals; ranked matchmaking always uses formatRankSealId. */
  player?:
    | {
        portrait: PortraitData | null;
        equippedSealId: PortraitSealId;
        formatRankSealId: PortraitSealId;
      }
    | undefined;
  /** Opens the table creation dialog for this deck. */
  onCreateTable: () => void;
  onClose: () => void;
}): ReactElement {
  const [stopping, setStopping] = useState(false);
  useToastFeedback(
    find.failure
      ? [{ id: "find-match-failure", tone: "error", text: find.failure }]
      : [],
  );
  const lengths = find.lengths;
  const length: MatchLength = lengths?.single ? "single" : "three";
  const canQueue = !!lengths && (lengths.single || lengths.three);
  const isStarting = find.phase === "starting";

  const stop = (then?: () => void) => {
    setStopping(true);
    void find.cancel().finally(() => {
      setStopping(false);
      then?.();
    });
  };

  if (find.phase === "searching" || find.phase === "found") {
    const isFound = find.phase === "found";
    const queueSealId: PortraitSealId = player
      ? mode === "collection"
        ? player.formatRankSealId
        : player.equippedSealId
      : DEFAULT_UNBADGED_SEAL_ID;
    return (
      <Dialog
        open
        size="compact"
        title={isFound ? "Match found" : "Finding a ranked match"}
        {...(find.terms ? { subtitle: find.terms } : {})}
        // Closing the dialog ends the search with it; a found match is not left.
        onClose={() => (isFound ? undefined : stop(onClose))}
        busy={isFound || stopping}
        actions={
          isFound ? undefined : (
            <ActionButton pending={stopping} onClick={() => stop()}>
              Cancel search
            </ActionButton>
          )
        }
      >
        <div className={s.searching} role="status">
          {player ? (
            <Portrait
              portrait={player.portrait}
              sealId={queueSealId}
              diameter={78}
            />
          ) : (
            <span className={s.pulse} data-found={isFound} />
          )}
          {isFound ? (
            <p className={s.line}>Taking you to the table…</p>
          ) : (
            <p className={s.line}>
              Searching for an opponent{" "}
              {find.since !== null && <Elapsed since={find.since} />}
            </p>
          )}
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog
      open
      size="compact"
      title={`Play ${deck.name}`}
      subtitle={deck.format}
      onClose={onClose}
      busy={isStarting}
    >
      <div className={s.choices}>
        <button
          type="button"
          className={s.choice}
          disabled={isStarting || (lengths !== null && !canQueue)}
          onClick={() => void find.find(length, true)}
        >
          <Medal className={s.choiceIcon} aria-hidden="true" />
          <span className={s.choiceText}>
            <span className={s.choiceTitle}>Ranked</span>
            <span className={s.choiceHint}>
              {lengths !== null && !canQueue
                ? `Not available for ${deck.format} yet.`
                : "Competitive matchmaking."}
            </span>
          </span>
        </button>
        <button
          type="button"
          className={s.choice}
          disabled={isStarting}
          onClick={onCreateTable}
        >
          <Users className={s.choiceIcon} aria-hidden="true" />
          <span className={s.choiceText}>
            <span className={s.choiceTitle}>Create table</span>
            <span className={s.choiceHint}>
              Open a custom table with this deck.
            </span>
          </span>
        </button>
      </div>
    </Dialog>
  );
}
