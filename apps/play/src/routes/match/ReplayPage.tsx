import type { ReactElement } from "react";
import {
  ActionButton,
  EmptyState,
  LoadingShape,
  LoadingState,
} from "@spellwake/ui";
import type { ReplaySource } from "../../match/replay-sources";
import { RequiredRoom } from "./RequiredRoom";
import { WatchGame } from "./WatchGame";
import * as s from "./replay.css";

export function ReplayPage({
  matchId,
  source,
  onBack,
}: {
  matchId: string;
  source: ReplaySource;
  onBack: () => void;
}): ReactElement {
  if (source.status === "ready" && source.snapshot) {
    const snapshot = source.snapshot;
    return (
      <RequiredRoom
        seed={matchId}
        seatCount={snapshot.players.length}
        onBack={onBack}
      >
        {(room) => (
          <WatchGame
            key={source.games[source.gameIndex]?.id ?? matchId}
            room={room}
            source={source}
            mode={{ kind: "replay" }}
            snapshot={snapshot}
            onBack={onBack}
          />
        )}
      </RequiredRoom>
    );
  }
  if (
    source.status === "loading" ||
    (source.status === "ready" && !source.notice)
  )
    return (
      <section className={s.empty} aria-label="Loading replay">
        <LoadingState label="Reading the match…">
          <div className={s.loadingStack}>
            <LoadingShape width={260} height={36} />
            <p className={s.loadingLabel} aria-hidden="true">
              Reading the match…
            </p>
          </div>
        </LoadingState>
        <ActionButton onClick={onBack}>Back</ActionButton>
      </section>
    );
  const canSwitch = source.status === "ready" && source.everyHand === true && source.steps > 0;
  return (
    <section className={s.empty} aria-label="Replay unavailable">
      <EmptyState
        title={
          source.status === "ready"
            ? (source.notice ?? "Replay unavailable")
            : "Replay unavailable"
        }
        action={<ActionButton onClick={onBack}>Back</ActionButton>}
      />
      {canSwitch && (
        <ActionButton onClick={() => source.setEveryHand(false)}>View from my seat</ActionButton>
      )}
      {source.status === "ready" &&
        source.games.map(
          (game, index) =>
            index !== source.gameIndex && (
              <ActionButton
                key={game.id}
                onClick={() => source.chooseGame(index)}
              >
                {game.label}
              </ActionButton>
            ),
        )}
    </section>
  );
}
