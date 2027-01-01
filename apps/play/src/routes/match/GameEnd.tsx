import { Activity, useEffect, useLayoutEffect, useRef, useState } from "react";
import { SpellwakeLogo } from "../../components/shell/SpellwakeLogo";
import { ActionButton } from "@spellwake/ui";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import type { GameResult, MatchSeries } from "../../match/match-sources";
import { scoreLine, timeLeft } from "../../match/match-series";
import { SideboardDialog, type SideboardArt } from "./Sideboard";
import * as s from "./game-end.css";

const titles = {
  won: ["You won", "Series won"],
  lost: ["You lost", "Series lost"],
  draw: ["Draw", "Series drawn"],
  "no-result": ["No result", "No result"],
} as const;

function titleOf(result: GameResult, series: MatchSeries | null) {
  return series?.next.kind === "over"
    ? titles[series.next.outcome][1]
    : titles[result.outcome][0];
}

function seriesLine({ score, gameNumber, next }: MatchSeries) {
  if (next.kind === "over")
    return score ? `Final score · ${score.you}–${score.them}` : null;
  return score
    ? `Game ${gameNumber} · ${scoreLine(score)}`
    : `Game ${gameNumber}`;
}

function NextGameTime({ deadline }: { deadline: string }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  return (
    <span className={s.nextTime}>Next game in {timeLeft(deadline, now)}</span>
  );
}

/** Inspecting the board is reversible and never advances the match. */
export function GameEndPanel({
  result,
  series,
  onReturn,
}: {
  result: GameResult;
  series: MatchSeries | null;
  onReturn: () => void;
}) {
  return (
    <div className={s.panel} role="group" aria-label="Game result">
      <p className={s.panelTitle}>{titleOf(result, series)}</p>
      {series?.next.kind === "deciding" && series.next.deadlineAt && (
        <NextGameTime deadline={series.next.deadlineAt} />
      )}
      <ActionButton treatment="form" onClick={onReturn}>
        Return to result
      </ActionButton>
    </div>
  );
}

type ResultProps = SideboardArt & {
  open: boolean;
  result: GameResult;
  series: MatchSeries | null;
  onView: () => void;
  onLeave: () => void;
};

/** The result and sideboarding share one modal. Escape steps back once. */
export function GameEndBand({
  open,
  result,
  series,
  onView,
  onLeave,
  ...art
}: ResultProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [editing, setEditing] = useState(false);
  const next = series?.next;
  const outcome = next?.kind === "over" ? next.outcome : result.outcome;
  const deciding = next?.kind === "deciding" ? next : null;
  const deck = deciding?.sideboard;
  const builder = !!(editing && deck);
  const title = titleOf(result, series);
  const line = series && seriesLine(series);
  const clock = deciding?.deadlineAt && (
    <NextGameTime deadline={deciding.deadlineAt} />
  );
  const busy = !!(deck?.pending || deciding?.readyPending);
  const deckError = deciding?.readyFailed || deck?.failure
    ? (deck?.failure ?? "Couldn’t confirm your deck choice.")
    : null;
  useToastFeedback(
    open && !builder && deckError
      ? [{ id: `game-end:${deckError}`, tone: "error", text: deckError }]
      : [],
  );

  useLayoutEffect(() => {
    const element = dialog.current;
    if (!open || !element) return;
    element.showModal();
    return () => element.close();
  }, [open]);
  useLayoutEffect(() => {
    // A key held at the end of play must not submit a deck or leave the table.
    if (open) dialog.current?.focus({ preventScroll: true });
    if (!builder) setEditing(false);
  }, [open, builder]);
  if (!open && !deck) return null;

  return (
    <dialog
      ref={dialog}
      className={s.scrim}
      data-builder={builder || undefined}
      data-outcome={builder ? undefined : outcome}
      aria-label={builder ? "Sideboard" : title}
      onCancel={(event) => {
        event.preventDefault();
        if (busy) return;
        if (builder) setEditing(false);
        else onView();
      }}
    >
      {series && deck?.cards && (
        <Activity mode={open && builder ? "visible" : "hidden"}>
          <SideboardDialog
            {...art}
            sideboard={deck}
            gameNumber={series.gameNumber + 1}
            clock={clock}
            onClose={() => setEditing(false)}
          />
        </Activity>
      )}
      {!builder && (
        <section className={s.band} data-outcome={outcome}>
          <div className={s.chamber}>
            <div className={s.aura} aria-hidden="true" />
            <div className={s.crest} aria-hidden>
              <SpellwakeLogo
                className={s.mark}
                active={next?.kind === "waiting"}
                mode={next?.kind === "waiting" ? "loader" : "interactive"}
              />
            </div>
            <h2 className={s.bandTitle} role="status">
              {title}
            </h2>
            {line && <p className={s.series}>{line}</p>}
            {(outcome === "no-result" || outcome === "lost") &&
              result.reason && <p className={s.reason}>{result.reason}</p>}
          </div>
          <div className={s.controls}>
            {next?.kind === "waiting" && (
              <p className={s.standing} role="status">
                Waiting for the next game…
              </p>
            )}
            {clock && <p className={s.standing}>{clock}</p>}
            <div className={s.bandActions}>
              <ActionButton
                treatment="form"
                disabled={busy}
                onClick={onView}
              >
                Inspect board
              </ActionButton>
              {(!next || next.kind === "over") && (
                <ActionButton
                  emphasis="primary"
                  treatment="form"
                  onClick={onLeave}
                >
                  Leave table
                </ActionButton>
              )}
              {deck?.retryRead && deciding?.ready && (
                <ActionButton
                  treatment="form"
                  disabled={busy}
                  onClick={deciding.ready}
                >
                  Keep deck
                </ActionButton>
              )}
              {deck?.retryStart && deck.edit && (
                <ActionButton
                  treatment="form"
                  disabled={busy}
                  onClick={() => {
                    deck.edit?.();
                    setEditing(true);
                  }}
                >
                  Edit sideboard
                </ActionButton>
              )}
              {deck?.retryRead ? (
                <ActionButton
                  emphasis="primary"
                  treatment="form"
                  pending={busy}
                  onClick={deck.retryRead}
                >
                  Retry sideboard
                </ActionButton>
              ) : deck?.retryStart ? (
                <ActionButton
                  emphasis="primary"
                  treatment="form"
                  pending={busy}
                  onClick={deck.retryStart}
                >
                  Retry start
                </ActionButton>
              ) : deck && !deck.cards ? (
                deciding?.ready ? (
                  <ActionButton
                    emphasis="primary"
                    treatment="form"
                    pending={busy}
                    onClick={deciding.ready}
                  >
                    Keep deck
                  </ActionButton>
                ) : (
                  <ActionButton
                    emphasis="primary"
                    treatment="form"
                    pending
                    pendingPlacement="start"
                    disabled
                  >
                    Reading match deck…
                  </ActionButton>
                )
              ) : deck?.cards?.length ? (
                <ActionButton
                  emphasis="primary"
                  treatment="form"
                  pending={busy}
                  onClick={() => setEditing(true)}
                >
                  Sideboard
                </ActionButton>
              ) : (
                deciding?.ready && (
                  <ActionButton
                    emphasis="primary"
                    treatment="form"
                    pending={busy}
                    onClick={deciding.ready}
                  >
                    Next game
                  </ActionButton>
                )
              )}
            </div>
          </div>
        </section>
      )}
    </dialog>
  );
}
