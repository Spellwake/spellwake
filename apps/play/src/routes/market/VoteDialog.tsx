import {
  useEffect,
  useMemo,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import { useNavigate } from "react-router-dom";
import { Check } from "@spellwake/ui/icons";
import {
  ActionButton,
  Dialog,
  FeedbackMessages,
  SupplyIcon,
  TextField,
} from "@spellwake/ui";
import {
  BALLOT_BUCKET_META,
  BALLOT_BUCKET_ORDER,
  BALLOT_BUCKET_QUOTAS,
  BALLOT_LIMIT,
  type Ballot,
  type BallotBucket,
  type BallotCandidate,
} from "../../market/supply-sources";
import * as s from "./supply.css";

const sameChoices = (a: readonly string[], b: readonly string[]) =>
  a.length === b.length && a.every((id) => b.includes(id));

/**
 * Quarterly Historical Archive Supply Ballot (Macro v5):
 * New releases enter automatically on Pre-Prerelease Thursday (-8d 00:00 UTC).
 * Players vote across up to 7 archive slots:
 *   3 Premier + 2 Supplemental / Commander / Masters + 2 Deep-Cut (5+ yrs, 6-qtr cooldown).
 */
export function VoteDialog({
  open,
  ballot,
  onSave,
  onCheck,
  onClose,
  returnFocusRef,
}: {
  open: boolean;
  ballot: Ballot;
  onSave: (setIds: readonly string[]) => void;
  onCheck: () => void;
  onClose: () => void;
  returnFocusRef: RefObject<HTMLElement | null>;
}): ReactElement {
  const navigate = useNavigate();
  const saved = ballot.status === "ready" ? ballot.saved : [];
  const [choices, setChoices] = useState<readonly string[]>(saved);
  const [query, setQuery] = useState("");
  const [isReadNoticeDismissed, setIsReadNoticeDismissed] = useState(false);
  // Each opening starts from the saved choices with an empty search.
  const savedKey = saved.join(",");
  useEffect(() => {
    if (!open) return;
    setChoices(savedKey ? savedKey.split(",") : []);
    setQuery("");
    setIsReadNoticeDismissed(false);
  }, [open, savedKey]);

  const ready = ballot.status === "ready" ? ballot : null;
  const save = ready?.save ?? null;
  const isUnconfirmed = save?.kind === "unconfirmed";
  const isFrozen = save?.kind === "pending" || isUnconfirmed;
  const needle = query.trim().toLowerCase();

  const candidateById = useMemo(
    () =>
      new Map(
        (ready?.candidates ?? []).map((c) => [c.setId, c] as const),
      ),
    [ready?.candidates],
  );
  const hasBuckets = useMemo(
    () => (ready?.candidates ?? []).some((c) => c.bucket !== undefined),
    [ready?.candidates],
  );

  const bucketCounts = useMemo(() => {
    const counts: Record<BallotBucket, number> = {
      premier: 0,
      supplemental: 0,
      deep_cut: 0,
    };
    for (const id of choices) {
      const bucket = candidateById.get(id)?.bucket;
      if (bucket) counts[bucket] += 1;
    }
    return counts;
  }, [choices, candidateById]);

  const shown = useMemo(
    () =>
      (ready?.candidates ?? []).filter((candidate) =>
        `${candidate.code ?? ""} ${candidate.name}`
          .toLowerCase()
          .includes(needle),
      ),
    [ready?.candidates, needle],
  );

  const grouped = useMemo(() => {
    if (!hasBuckets) {
      return [{ bucket: null as BallotBucket | null, items: shown }];
    }
    return BALLOT_BUCKET_ORDER.map((bucket) => ({
      bucket,
      items: shown.filter((c) => (c.bucket ?? "premier") === bucket),
    })).filter((g) => g.items.length > 0);
  }, [hasBuckets, shown]);

  const isResults = ready?.results != null;
  const canEdit = !!ready?.canVote && !ready.readFailed && !isFrozen;
  const atTotalLimit = choices.length >= BALLOT_LIMIT;

  const isCandidateDisabled = (
    candidate: BallotCandidate,
    checked: boolean,
  ): boolean => {
    if (!canEdit) return true;
    if (checked) return false;
    if (atTotalLimit) return true;
    if (hasBuckets && candidate.bucket) {
      return bucketCounts[candidate.bucket] >= BALLOT_BUCKET_QUOTAS[candidate.bucket];
    }
    return false;
  };

  const body =
    ballot.status === "loading" ? (
      <>
        <div className={s.voteHead}>
          <span>Choose up to {BALLOT_LIMIT} archive sets (3 + 2 + 2)</span>
        </div>
        <TextField
          type="search"
          label="Search sets"
          placeholder="Search sets…"
          hideLabel
          treatment="compact-form"
          value=""
          onValueChange={() => undefined}
          disabled
        />
        <ul className={s.candidates} aria-hidden="true">
          {Array.from({ length: BALLOT_LIMIT }, (_, index) => (
            <li key={index} className={s.placeholder} />
          ))}
        </ul>
        <div className={s.voteFoot}>
          <span />
          <ActionButton className={s.saveVote} pending disabled>
            Save vote
          </ActionButton>
        </div>
      </>
    ) : ballot.status === "none" || ballot.status === "unavailable" ? (
      <div className={s.voteQuiet}>
        <SupplyIcon className={s.voteQuietIcon} aria-hidden="true" />
        <p>
          {ballot.status === "none"
            ? "No vote available"
            : "Account unavailable"}
        </p>
      </div>
    ) : isResults && ready ? (
      <>
        <p className={s.voteHead}>
          <span>
            {ready.results!.length} winning{" "}
            {ready.results!.length === 1 ? "set" : "sets"}
          </span>
        </p>
        <table className={s.results}>
          <thead>
            <tr>
              <th scope="col">Set</th>
              <th scope="col">Votes</th>
              <th scope="col">Packs</th>
            </tr>
          </thead>
          <tbody>
            {ready.results!.map((row) => (
              <tr key={row.name}>
                <th scope="row">{row.name}</th>
                <td>{row.votes}</td>
                <td>{row.packs}</td>
              </tr>
            ))}
          </tbody>
        </table>
        <p className={s.voteFootNote}>Next drop {ready.nextDrop}</p>
      </>
    ) : ready ? (
      <>
        {ready.readFailed && !isReadNoticeDismissed && (
          <FeedbackMessages
            label="Vote messages"
            presentation="inline"
            items={[
              {
                id: "read",
                text: "Couldn’t load voting.",
                onDismiss: () => setIsReadNoticeDismissed(true),
              },
            ]}
          />
        )}
        <div className={s.voteHead}>
          <span>
            {ready.isOpen
              ? "3 Premier · 2 Supplemental · 2 Deep-Cut (7 max)"
              : "Voting closed"}
          </span>
          <span>
            {ready.isOpen ? `Closes ${ready.closes}` : `Closed ${ready.closes}`}
          </span>
        </div>
        <p className={s.voteFootNote}>
          New Magic releases enter Collection Play automatically on
          Pre-Prerelease Thursday. This ballot allocates the 7 quarterly
          historical archive slots (3-quarter cooldown; 6-quarter cooldown &
          5+ years old for Deep-Cut).
        </p>
        {hasBuckets && (
          <div
            style={{
              display: "flex",
              flexWrap: "wrap",
              gap: "8px",
              fontSize: "12.5px",
              color: "#e7cf9f",
            }}
          >
            {BALLOT_BUCKET_ORDER.map((bucket) => (
              <span
                key={bucket}
                style={{
                  padding: "3px 9px",
                  borderRadius: "999px",
                  border: "1px solid rgba(215, 183, 124, 0.35)",
                  background: "rgba(18, 22, 32, 0.72)",
                }}
              >
                {BALLOT_BUCKET_META[bucket].shortLabel}: {bucketCounts[bucket]} /{" "}
                {BALLOT_BUCKET_QUOTAS[bucket]}
              </span>
            ))}
          </div>
        )}
        <TextField
          type="search"
          label="Search sets"
          placeholder="Search archive sets…"
          hideLabel
          treatment="compact-form"
          value={query}
          onValueChange={setQuery}
          disabled={ready.readFailed}
        />
        {grouped.length > 0 && shown.length > 0 ? (
          <div style={{ display: "flex", flexDirection: "column", gap: "12px" }}>
            {grouped.map((group) => (
              <div key={group.bucket ?? "all"}>
                {group.bucket && (
                  <p
                    style={{
                      margin: "0 0 6px",
                      fontSize: "12px",
                      letterSpacing: "0.06em",
                      textTransform: "uppercase",
                      color: "#c8b38a",
                    }}
                  >
                    {BALLOT_BUCKET_META[group.bucket].label} (
                    {bucketCounts[group.bucket]}/
                    {BALLOT_BUCKET_QUOTAS[group.bucket]}) ·{" "}
                    {BALLOT_BUCKET_META[group.bucket].rule}
                  </p>
                )}
                <ul className={s.candidates} aria-label="Candidate sets">
                  {group.items.map((candidate) => {
                    const checked = choices.includes(candidate.setId);
                    const disabled = isCandidateDisabled(candidate, checked);
                    return (
                      <li key={candidate.setId}>
                        <button
                          type="button"
                          role="checkbox"
                          aria-checked={checked}
                          disabled={disabled}
                          className={s.candidate}
                          onClick={() =>
                            setChoices((current) =>
                              checked
                                ? current.filter(
                                    (id) => id !== candidate.setId,
                                  )
                                : [...current, candidate.setId],
                            )
                          }
                        >
                          <span className={s.box} aria-hidden="true">
                            {checked && <Check />}
                          </span>
                          {candidate.code && (
                            <span className={s.candidateCode}>
                              {candidate.code}
                            </span>
                          )}
                          <span className={s.candidateName}>
                            {candidate.name}
                          </span>
                        </button>
                      </li>
                    );
                  })}
                </ul>
              </div>
            ))}
          </div>
        ) : (
          <p className={s.voteNoMatch} role="status">
            No matching sets
          </p>
        )}
        {isUnconfirmed && (
          <p className={s.stageLine} data-tone="unknown" role="status">
            Vote not confirmed.
          </p>
        )}
        {save?.kind === "rejected" && (
          <p className={s.stageLine} data-tone="known" role="status">
            {save.message}
          </p>
        )}
        <div className={s.voteFoot}>
          {ready.isOpen && !ready.qualifies ? (
            <>
              <span>
                Requires a mature account (7d + 25 PvP) and 5+ human Collection
                Play games this quarter.
              </span>
              <ActionButton
                className={s.saveVote}
                onClick={() => {
                  onClose();
                  void navigate("/collection/decks");
                }}
              >
                Collection Play
              </ActionButton>
            </>
          ) : (
            <>
              <span role="status">
                {choices.length} / {BALLOT_LIMIT} selected
              </span>
              {ready.isOpen ? (
                <ActionButton
                  className={s.saveVote}
                  pending={
                    save?.kind === "pending" ||
                    (isUnconfirmed && save.isChecking)
                  }
                  disabled={
                    !isUnconfirmed &&
                    (!canEdit || sameChoices(choices, ready.saved))
                  }
                  onClick={() => (isUnconfirmed ? onCheck() : onSave(choices))}
                >
                  {isUnconfirmed ? "Check status" : "Save vote"}
                </ActionButton>
              ) : (
                <span>Results pending</span>
              )}
            </>
          )}
        </div>
      </>
    ) : null;

  return (
    <Dialog
      open={open}
      title={isResults ? "Supply results" : "Quarterly Archive Ballot"}
      size="wide"
      busy={isFrozen}
      returnFocusRef={returnFocusRef}
      onClose={() => {
        if (!isFrozen) onClose();
      }}
    >
      <div className={s.vote}>{body}</div>
    </Dialog>
  );
}
