import { useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Dialog } from "@spellwake/ui";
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
import * as d from "../events/event-dialog.css";
import * as h from "./history.css";

function OpponentChip({
  opponent,
  isSolo = false,
  onProfile,
}: {
  opponent: HistoryOpponent;
  /** The only opponent, paired inline with "vs." beneath the result. */
  isSolo?: boolean;
  onProfile?: ((playerId: string) => void) | undefined;
}) {
  const identity = usePublicPlayerIdentity(opponent.playerId);
  const canOpen = Boolean(opponent.playerId && onProfile);
  return (
    <button
      type="button"
      className={h.detailOpponentBtn}
      data-solo={isSolo ? "true" : undefined}
      disabled={!canOpen}
      onClick={() => {
        if (opponent.playerId && onProfile) onProfile(opponent.playerId);
      }}
    >
      <Portrait
        portrait={identity.portrait}
        sealId={opponent.sealId ?? identity.sealId ?? DEFAULT_UNBADGED_SEAL_ID}
        diameter={isSolo ? 36 : 30}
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

  const soloOpponent = isMultiplayer ? undefined : opponentList[0];

  return (
    <Dialog
      open
      chrome="bare"
      title="Match details"
      size="compact"
      className={`${d.shell} ${h.detailsDialog}`}
      onClose={onClose}
    >
      <div className={h.detailHero}>
        <div className={h.detailResult} data-outcome={match.outcome}>
          <span>{OUTCOME_LABEL[match.outcome]}</span>
          {match.games && (
            <span className={h.detailScore}>
              {match.games.you}–{match.games.them}
            </span>
          )}
        </div>
        {soloOpponent ? (
          <div className={h.detailSoloRow}>
            <span className={h.detailVersus}>vs.</span>
            <OpponentChip opponent={soloOpponent} isSolo onProfile={onProfile} />
          </div>
        ) : (
          <div className={h.detailVersus}>
            {isMultiplayer
              ? `vs. ${match.opponents.length} opponents`
              : opponentsLine(match.opponents)}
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
      </div>
      <div className={h.details}>
        <dl className={d.ledger}>
          <div className={d.ledgerRow}>
            <dt>Format</dt>
            <dd>{formatLine}</dd>
          </div>
          {match.deckName && (
            <div className={d.ledgerRow}>
              <dt>Deck</dt>
              <dd>{match.deckName}</dd>
            </div>
          )}
          <div className={d.ledgerRow}>
            <dt>Played</dt>
            <dd>{played}</dd>
          </div>
          <div className={d.ledgerRow}>
            <dt>Duration</dt>
            <dd>{durationLine(match.durationSec)}</dd>
          </div>
        </dl>
        <section className={h.detailSection} aria-label="Verification">
          <h3 className={h.detailHeading}>Verification</h3>
          <div role="status" className={h.checks}>
            {verification.isLoading
              ? "Checking…"
              : !verification.data?.length
                ? "Verification unavailable"
                : verification.data.map(({ id, check }, index, games) => (
                    <div key={id} className={h.checkCard}>
                      {games.length > 1 && (
                        <div className={`${h.checkRow} ${h.checkGame}`}>
                          Game {index + 1}
                        </div>
                      )}
                      {!check ? (
                        <div className={h.checkRow}>
                          Verification unavailable
                        </div>
                      ) : (
                        <>
                          {check.report.ok ? (
                            <>
                              <div className={h.checkRow}>
                                <span>Seed commitment</span>
                                <Verified />
                              </div>
                              {check.report.openingRollVerified && (
                                <div className={h.checkRow}>
                                  <span>Opening d20 roll</span>
                                  <Verified />
                                </div>
                              )}
                            </>
                          ) : (
                            <div className={h.checkRow}>
                              <span className={h.failedCheck}>
                                {check.report.reason}
                              </span>
                            </div>
                          )}
                          <CommitmentHash hash={check.commitment} />
                        </>
                      )}
                    </div>
                  ))}
          </div>
        </section>
      </div>
    </Dialog>
  );
}

function CommitmentHash({ hash }: { hash: string }) {
  const [open, setOpen] = useState(false);
  return (
    <div className={h.commitment}>
      <button
        type="button"
        className={h.commitmentTrigger}
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        <span>Commitment hash</span>
        <ChevronDown
          size={13}
          aria-hidden="true"
          className={h.commitmentChevron}
          data-open={open ? "true" : undefined}
        />
      </button>
      <AnimatePresence initial={false}>
        {open && (
          <motion.div
            key="commitment-hash-body"
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}
            className={h.commitmentBody}
          >
            <code>{hash}</code>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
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
