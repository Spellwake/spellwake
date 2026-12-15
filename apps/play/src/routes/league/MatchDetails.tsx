import { Dialog, Divider } from "@spellwake/ui";
import { ChevronDown, CircleCheck } from "@spellwake/ui/icons";
import {
  durationLine,
  opponentsLine,
  OUTCOME_LABEL,
  type HistoryMatch,
} from "../../league/history-sources";
import { useMatchVerification } from "../../league/match-verification";
import * as h from "./history.css";

export function MatchDetails({
  match,
  onClose,
}: {
  match: HistoryMatch;
  onClose: () => void;
}) {
  const verification = useMatchVerification(match.matchId);
  const played = new Date(match.startedAt).toLocaleString(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  });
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
          <strong>{opponentsLine(match.opponents)}</strong>
          <span className={h.outcomeText} data-outcome={match.outcome}>
            {OUTCOME_LABEL[match.outcome]}
            {match.games && ` · ${match.games.you}–${match.games.them}`}
          </span>
        </div>
        <div className={h.fact}>
          <span>{match.deckName}</span>
          <span>
            {match.formatName}
            {match.ranked && " · Ranked"}
          </span>
        </div>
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
