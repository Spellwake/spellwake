import { Dialog, Divider } from "@spellwake/ui";
import { ChevronDown, CircleCheck } from "@spellwake/ui/icons";
import { DEFAULT_UNBADGED_SEAL_ID } from "@spellwake/rank-emblem/spec";
import { Portrait } from "../../account/Portrait";
import { usePublicPlayerIdentity } from "../../account/player-portrait";
import {
  durationLine,
  opponentsLine,
  OUTCOME_LABEL,
  type HistoryMatch,
  type HistoryOpponent,
} from "../../league/history-sources";
import { useMatchVerification } from "../../league/match-verification";
import * as h from "./history.css";

function OpponentChip({
  opponent,
  onProfile,
}: {
  opponent: HistoryOpponent;
  onProfile?: ((playerId: string) => void) | undefined;
}) {
  const identity = usePublicPlayerIdentity(opponent.playerId);
  const canOpen = Boolean(opponent.playerId && onProfile);
  return (
    <button
      type="button"
      className={h.detailOpponentBtn}
      disabled={!canOpen}
      onClick={() => {
        if (opponent.playerId && onProfile) onProfile(opponent.playerId);
      }}
    >
      <Portrait
        portrait={identity.portrait}
        sealId={opponent.sealId ?? identity.sealId ?? DEFAULT_UNBADGED_SEAL_ID}
        diameter={28}
        seed={opponent.playerId}
      />
      <span>{opponent.username}</span>
    </button>
  );
}

export function MatchDetails({
  match,
  onProfile,
  onClose,
}: {
  match: HistoryMatch;
  onProfile?: ((playerId: string) => void) | undefined;
  onClose: () => void;
}) {
  const verification = useMatchVerification(match.matchId);
  const played = new Date(match.startedAt).toLocaleString(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  });
  const isMultiplayer = match.opponents.length > 1;
  const opponentList: readonly HistoryOpponent[] =
    match.opponentDetails && match.opponentDetails.length > 0
      ? match.opponentDetails
      : match.opponents.map((username) => ({
          playerId: null,
          username,
          isDeleted: false,
          sealId: DEFAULT_UNBADGED_SEAL_ID,
        }));
  const formatLine = `${match.formatName}${match.ranked ? " · Ranked" : ""}`;

  return (
    <Dialog
      open
      title="Match details"
      size="compact"
      onClose={onClose}
      subtitle={played + " · " + durationLine(match.durationSec)}
    >
      <div className={h.details}>
        <div className={h.fact}>
          <strong>{isMultiplayer ? `${match.opponents.length} opponents` : opponentsLine(match.opponents)}</strong>
          <span className={h.outcomeText} data-outcome={match.outcome}>
            {OUTCOME_LABEL[match.outcome]}
            {match.games && ` · ${match.games.you}–${match.games.them}`}
          </span>
        </div>
        {match.deckName ? (
          <div className={h.fact}>
            <span>{match.deckName}</span>
            <span>{formatLine}</span>
          </div>
        ) : (
          <div className={h.fact}>
            <span>{formatLine}</span>
          </div>
        )}
        {isMultiplayer && (
          <div className={h.detailOpponents}>
            {opponentList.map((opp, idx) => (
              <OpponentChip
                key={opp.playerId ?? `${opp.username}-${idx}`}
                opponent={opp}
                onProfile={onProfile}
              />
            ))}
          </div>
        )}
        <Divider />
        <strong>Verification</strong>
        <div role="status" className={h.checks}>
          {verification.isLoading
            ? "Checking…"
            : !verification.data?.length
              ? "Verification unavailable"
              : verification.data.map(({ id, check }, index, games) => (
                  <div key={id} className={h.checks}>
                    {games.length > 1 && <strong>Game {index + 1}</strong>}
                    {!check ? (
                      "Verification unavailable"
                    ) : (
                      <>
                        {check.report.ok ? (
                          <>
                            <div className={h.fact}>
                              <span>Seed commitment</span>
                              <Verified />
                            </div>
                            {check.report.openingRollVerified && (
                              <div className={h.fact}>
                                <span>Opening d20 roll</span>
                                <Verified />
                              </div>
                            )}
                          </>
                        ) : (
                          <span className={h.failedCheck}>
                            {check.report.reason}
                          </span>
                        )}
                        <details className={h.commitment}>
                          <summary>
                            Commitment hash{" "}
                            <ChevronDown size={13} aria-hidden />
                          </summary>
                          <code>{check.commitment}</code>
                        </details>
                      </>
                    )}
                  </div>
                ))}
        </div>
      </div>
    </Dialog>
  );
}

function Verified() {
  return (
    <span className={h.verified}>
      <CircleCheck size={16} aria-hidden />
      Verified
    </span>
  );
}
