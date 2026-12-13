import { useEffect, useState, type ReactElement } from "react";
import { DeckBoxStill } from "@spellwake/deck-box";
import { DECK_BOX_MODEL_URL, type PlayProps } from "./DeckShelfPage";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  portraitSealLabel,
  type PortraitSealId,
} from "@spellwake/rank-emblem/spec";
import { ActionButton, Dialog, RadioGroup, SplitStageBackdrop } from "@spellwake/ui";
import { Plus } from "@spellwake/ui/icons";
import type { Portrait as PortraitData } from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";
import {
  LENGTH_LABEL,
  type FindMatchSource,
  type MatchLength,
} from "../../play/find-match";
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

/** Collection decks can enter a ranked queue or host a table. */
export function PlayDialog({
  deck,
  find,
  player,
  onCreateTable,
  onClose,
}: {
  deck: PlayProps["deck"];
  find: FindMatchSource;
  /** Ranked matchmaking uses the seal for the selected format. */
  player?:
    | {
        portrait: PortraitData | null;
        formatRankSealId: PortraitSealId;
      }
    | undefined;
  /** Opens the table creation dialog for this deck. */
  onCreateTable: () => void;
  onClose: () => void;
}): ReactElement {
  const [stopping, setStopping] = useState(false);
  const [chosenLength, setChosenLength] = useState<MatchLength>("single");
  useToastFeedback(
    find.failure
      ? [{ id: "find-match-failure", tone: "error", text: find.failure }]
      : [],
  );
  const lengths = find.lengths;
  const hasBothLengths = !!(lengths?.single && lengths?.three);
  const length: MatchLength = hasBothLengths
    ? chosenLength
    : lengths?.single
      ? "single"
      : "three";
  const canQueue = !!lengths && (lengths.single || lengths.three);
  const activeSeatCount = find.seatCounts?.[length] ?? null;
  const isStarting = find.phase === "starting";

  const stop = (then?: () => void) => {
    setStopping(true);
    void find.cancel().then((canceled) => {
      setStopping(false);
      if (canceled) then?.();
    });
  };

  if (find.phase === "searching" || find.phase === "found") {
    const isFound = find.phase === "found";
    const queueSealId = player?.formatRankSealId ?? DEFAULT_UNBADGED_SEAL_ID;
    const searchingSeats =
      find.searchingSeatCount ?? (find.terms !== null ? activeSeatCount : null);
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
              {searchingSeats && searchingSeats > 2
                ? `Searching for ${searchingSeats - 1} opponents`
                : "Searching for an opponent"}{" "}
              {find.since !== null && <Elapsed since={find.since} />}
            </p>
          )}
        </div>
      </Dialog>
    );
  }

  const seal = player?.formatRankSealId ?? DEFAULT_UNBADGED_SEAL_ID;
  const rank =
    seal === DEFAULT_UNBADGED_SEAL_ID ? "No rank yet" : portraitSealLabel(seal);
  const detail =
    find.unavailableReason ??
    (lengths === null
      ? "Checking availability…"
      : !canQueue
        ? `Unavailable for ${deck.format}`
        : activeSeatCount === 4 &&
            deck.format.trim().toLowerCase() === "commander"
          ? "4-player cEDH"
          : activeSeatCount && activeSeatCount > 2
            ? `${activeSeatCount}-player`
            : null);

  return (
    <Dialog
      open
      chrome="bare"
      className={s.dialog}
      title={`Play ${deck.name}`}
      onClose={onClose}
      busy={isStarting}
    >
      <div className={s.split}>
        <div className={s.showcase}>
          <SplitStageBackdrop artUrl={deck.appearance.faceArt} />
          <DeckBoxStill
            className={s.box}
            appearance={deck.appearance}
            modelUrl={DECK_BOX_MODEL_URL}
            artworkUrl={import.meta.env.BASE_URL}
          />
        </div>
        <div className={s.controls}>
          <div className={s.heading}>
            <div className={s.title} title={deck.name}>
              {deck.name}
            </div>
            <div className={s.detail}>{deck.format}</div>
          </div>
          <div className={s.rank}>
            <Portrait
              portrait={player?.portrait ?? null}
              sealId={seal}
              diameter={78}
            />
            <div>
              <div className={s.rankName}>{rank}</div>
              {detail && <div className={s.detail}>{detail}</div>}
            </div>
          </div>
          {hasBothLengths && (
            <RadioGroup
              treatment="segmented"
              label="Match length"
              disabled={isStarting}
              value={length}
              onValueChange={setChosenLength}
              options={[
                { value: "single", label: LENGTH_LABEL.single },
                { value: "three", label: LENGTH_LABEL.three },
              ]}
            />
          )}
          <div className={s.actions}>
            <ActionButton
              emphasis="primary"
              treatment="form"
              className={s.primary}
              pending={isStarting}
              disabled={!canQueue}
              onClick={() => void find.find(length, true)}
            >
              Play ranked
            </ActionButton>
            <button
              type="button"
              className={s.create}
              disabled={isStarting}
              onClick={onCreateTable}
            >
              <Plus className={s.plus} aria-hidden="true" />
              Create table
            </button>
          </div>
        </div>
      </div>
    </Dialog>
  );
}
