import { useCallback, useEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactElement } from "react";
import { RankedSearch, type QueuePlayer } from "./RankedSearch";
import { PlayDeckBox } from "./PlayDeckBox";
import type { PlayProps } from "./DeckShelfPage";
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
  const [sealHoverTilt, setSealHoverTilt] = useState<{
    readonly x: number;
    readonly y: number;
  } | null>(null);
  const sealPendingTiltRef = useRef<{
    readonly x: number;
    readonly y: number;
  } | null>(null);
  const sealTiltRafRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (sealTiltRafRef.current !== null) {
        window.cancelAnimationFrame(sealTiltRafRef.current);
      }
    };
  }, []);

  const handleSealPointerMove = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      if (event.pointerType === "touch") return;
      const rect = event.currentTarget.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      const x = (((event.clientX - rect.left) / rect.width) * 2 - 1) * 0.62;
      const y = (((event.clientY - rect.top) / rect.height) * 2 - 1) * 0.62;
      sealPendingTiltRef.current = { x, y };
      if (sealTiltRafRef.current === null) {
        sealTiltRafRef.current = window.requestAnimationFrame(() => {
          sealTiltRafRef.current = null;
          if (sealPendingTiltRef.current) {
            setSealHoverTilt(sealPendingTiltRef.current);
          }
        });
      }
    },
    [],
  );

  const handleSealPointerLeave = useCallback(() => {
    if (sealTiltRafRef.current !== null) {
      window.cancelAnimationFrame(sealTiltRafRef.current);
      sealTiltRafRef.current = null;
    }
    sealPendingTiltRef.current = null;
    setSealHoverTilt(null);
  }, []);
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
  const seats =
    activeSeatCount === 4 && deck.format.trim().toLowerCase() === "commander"
      ? "4-player cEDH"
      : activeSeatCount && activeSeatCount > 2
        ? `${activeSeatCount}-player`
        : null;
  const detail =
    find.unavailableReason ??
    (lengths === null
      ? "Checking availability…"
      : !canQueue
        ? `Unavailable for ${deck.format}`
        : // With only one length on offer there is no control to name it.
          [seats, hasBothLengths ? null : LENGTH_LABEL[length]]
            .filter(Boolean)
            .join(" · "));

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
          <PlayDeckBox appearance={deck.appearance} resting={isStarting} />
          <div className={s.identity}>
            <div className={s.title} title={deck.name}>
              {deck.name}
            </div>
            <div className={s.format}>{deck.format}</div>
          </div>
        </div>
        <div className={s.controls}>
          <div className={s.rank}>
            <div
              className={s.seal}
              onPointerMove={handleSealPointerMove}
              onPointerLeave={handleSealPointerLeave}
              onPointerCancel={handleSealPointerLeave}
            >
              <Portrait
                portrait={player?.portrait ?? null}
                sealId={seal}
                diameter={184}
                interactive3D={isStarting ? false : "preview"}
                hoverTilt={isStarting ? null : sealHoverTilt}
              />
            </div>
            <div className={s.rankMeta}>
              <div className={s.rankName}>{rank}</div>
              {detail && <div className={s.rankDetail}>{detail}</div>}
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
              className={s.action}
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
              treatment="form"
              icon={<Plus />}
              className={s.action}
              disabled={isStarting}
              data-ui-sound="menu"
              onClick={onCreateTable}
            >
              Create table
            </ActionButton>
          </div>
        </div>
      </div>
    </Dialog>
  );
}
