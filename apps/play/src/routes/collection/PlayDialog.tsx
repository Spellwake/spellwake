import { useRef, useState, type ReactElement } from "react";
import { RankedSearch, type QueuePlayer } from "./RankedSearch";
import { DeckBoxStill } from "@spellwake/deck-box";
import type { PlayProps } from "./DeckShelfPage";
import { DECK_BOX_MODEL_URL } from "../../lib/deck-box-model";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  portraitSealLabel,
} from "@spellwake/rank-emblem/spec";
import {
  ActionButton,
  Dialog,
  RadioGroup,
  SplitStageBackdrop,
} from "@spellwake/ui";
import { Plus } from "@spellwake/ui/icons";
import { Portrait } from "../../account/Portrait";
import {
  LENGTH_LABEL,
  type FindMatchSource,
  type MatchLength,
} from "../../play/find-match";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import {
  measurePlayDialog,
  useRankedMotion,
  type PlayOrigin,
} from "./ranked-motion";
import * as s from "./play-dialog.css";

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
  player?: QueuePlayer | undefined;
  /** Opens the table creation dialog for this deck. */
  onCreateTable: () => void;
  onClose: () => void;
}): ReactElement {
  const [stopping, setStopping] = useState(false);
  const dialog = useRef<HTMLDivElement>(null);
  const [origin, setOrigin] = useState<PlayOrigin>();
  const motion = useRankedMotion();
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

  if (find.phase === "searching" || find.phase === "found") {
    return (
      <RankedSearch
        motion={motion}
        origin={find.terms ? origin : undefined}
        find={find}
        deck={deck}
        player={player}
        stopping={stopping}
        onCancel={() => {
          if (stopping || find.phase !== "searching") return;
          setStopping(true);
          void find.cancel().finally(() => {
            setStopping(false);
            onClose();
          });
        }}
      />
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
      <div ref={dialog} className={s.split} data-motion={motion}>
        <div className={s.showcase}>
          <SplitStageBackdrop artUrl={deck.appearance.faceArt} />
          <span className={s.showcaseGlow} aria-hidden="true" />
          <DeckBoxStill
            className={s.box}
            appearance={deck.appearance}
            modelUrl={DECK_BOX_MODEL_URL}
            artworkUrl={import.meta.env.BASE_URL}
          />
        </div>
        <div className={s.controls}>
          <div className={s.heading}>
            <div className={s.formatEyebrow}>{deck.format}</div>
            <div className={s.title} title={deck.name}>
              {deck.name}
            </div>
          </div>
          <div className={s.rankCard}>
            <Portrait
              portrait={player?.portrait ?? null}
              sealId={seal}
              diameter={54}
            />
            <div className={s.rankMeta}>
              <div className={s.rankName}>{rank}</div>
              {detail && <div className={s.rankDetail}>{detail}</div>}
            </div>
          </div>
          {hasBothLengths && (
            <div className={s.lengthSection}>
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
            </div>
          )}
          <div className={s.actions}>
            <ActionButton
              emphasis="primary"
              treatment="form"
              className={s.primary}
              pending={isStarting}
              disabled={!canQueue}
              onClick={() => {
                setOrigin(
                  motion && dialog.current
                    ? measurePlayDialog(dialog.current)
                    : undefined,
                );
                find.find(length, true);
              }}
            >
              Play ranked
            </ActionButton>
            <ActionButton
              treatment="compact-form"
              className={s.secondary}
              disabled={isStarting}
              data-ui-sound="menu"
              onClick={onCreateTable}
            >
              <Plus className={s.plus} aria-hidden="true" />
              <span>Create table</span>
            </ActionButton>
          </div>
        </div>
      </div>
    </Dialog>
  );
}
