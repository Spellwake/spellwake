import type { ReactElement } from "react";
import { ActionButton, EmptyState } from "@spellwake/ui";
import type { ReplaySource } from "../../match/replay-sources";
import { MatchLoadingScreen } from "./MatchLoadingScreen";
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
        loading={
          <MatchLoadingScreen
            spectating
            snapshot={snapshot}
            seatNames={source.seatNames}
            title={source.formatName}
            statusLabel="Preparing table"
            onLeave={onBack}
            leaveLabel="Back"
          />
        }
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
      <MatchLoadingScreen
        spectating
        title="Replay"
        statusLabel="Reading the match…"
        onLeave={onBack}
        leaveLabel="Back"
      />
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
        action={<ActionButton treatment="compact-form" onClick={onBack}>Back</ActionButton>}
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
