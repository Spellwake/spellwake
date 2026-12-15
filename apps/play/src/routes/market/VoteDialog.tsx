import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import { useNavigate } from "react-router-dom";
import { Check, CheckToSlot, Search, X } from "@spellwake/ui/icons";
import {
  ActionButton,
  Dialog,
  EmptyState,
} from "@spellwake/ui";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import {
  BALLOT_BUCKET_META,
  BALLOT_BUCKET_ORDER,
  BALLOT_BUCKET_QUOTAS,
  BALLOT_LIMIT,
  type Ballot,
  type BallotBucket,
  type BallotCandidate,
  type BallotResult,
  type CrucibleAutoDropSet,
} from "../../market/supply-sources";
import { useSetBallotArt, useSetSymbol } from "../packs/pack-assets";
import * as s from "./supply.css";
import * as v from "./vote-dialog.css";

const sameChoices = (a: readonly string[], b: readonly string[]) =>
  a.length === b.length && a.every((id) => b.includes(id));

function BallotSetCard({
  candidate,
  checked,
  disabled,
  onToggle,
}: {
  candidate: BallotCandidate;
  checked: boolean;
  disabled: boolean;
  onToggle: () => void;
}): ReactElement {
  const cardRef = useRef<HTMLButtonElement>(null);
  const [isVisible, setIsVisible] = useState(false);
  const [artLoaded, setArtLoaded] = useState(false);

  useEffect(() => {
    const node = cardRef.current;
    if (!node || isVisible) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setIsVisible(true);
          observer.disconnect();
        }
      },
      { rootMargin: "220px 0px" },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [isVisible]);

  const fetchedArt = useSetBallotArt(
    candidate.code,
    isVisible && !candidate.artUrl,
  );
  const artUrl = candidate.artUrl ?? fetchedArt;
  const symbol = useSetSymbol(candidate.code, candidate.name);
  const metaParts = [candidate.code, candidate.releaseYear].filter(Boolean);

  return (
    <li className={v.cardItem}>
      <button
        ref={cardRef}
        type="button"
        role="checkbox"
        aria-checked={checked}
        disabled={disabled}
        className={v.card}
        onClick={onToggle}
      >
        {artUrl && (
          <img
            src={artUrl}
            alt=""
            aria-hidden="true"
            className={v.cardArt}
            data-loaded={artLoaded ? "true" : "false"}
            onLoad={() => setArtLoaded(true)}
          />
        )}
        <span className={v.cardScrim} aria-hidden="true" />
        <span className={v.cardCheck} aria-hidden="true">
          {checked && <Check size={14} strokeWidth={3} />}
        </span>
        <span className={v.cardFooter}>
          <span className={v.cardName}>
            {candidate.name}
          </span>
          {(symbol.url || metaParts.length > 0) && (
            <span className={v.cardMeta}>
              {symbol.url && (
                <span
                  className={v.cardSymbol}
                  aria-hidden="true"
                  style={{
                    maskImage: `url("${symbol.url}")`,
                    WebkitMaskImage: `url("${symbol.url}")`,
                  }}
                />
              )}
              {metaParts.length > 0 && <span>{metaParts.join(" · ")}</span>}
            </span>
          )}
        </span>
      </button>
    </li>
  );
}

function BallotSlotPill({
  item,
  canEdit,
  onRemove,
}: {
  item: BallotCandidate;
  canEdit: boolean;
  onRemove: () => void;
}): ReactElement {
  const symbol = useSetSymbol(item.code, item.name);
  return (
    <button
      type="button"
      className={v.filledSlot}
      disabled={!canEdit}
      title={`Remove ${item.name}`}
      onClick={onRemove}
    >
      {symbol.url && (
        <span
          className={v.slotSymbol}
          aria-hidden="true"
          style={{
            maskImage: `url("${symbol.url}")`,
            WebkitMaskImage: `url("${symbol.url}")`,
          }}
        />
      )}
      <span>{item.code ?? item.name.slice(0, 3).toUpperCase()}</span>
      {canEdit && <X size={11} aria-hidden="true" />}
    </button>
  );
}

function BallotResultCard({ row }: { row: BallotResult }): ReactElement {
  const [artLoaded, setArtLoaded] = useState(false);
  const fetchedArt = useSetBallotArt(row.code, !row.artUrl);
  const artUrl = row.artUrl ?? fetchedArt;
  const symbol = useSetSymbol(row.code, row.name);
  const bucketLabel =
    !row.isCrucibleAuto && row.bucket
      ? BALLOT_BUCKET_META[row.bucket].shortLabel
      : null;

  return (
    <li className={v.resultCard}>
      {artUrl && (
        <img
          src={artUrl}
          alt=""
          aria-hidden="true"
          className={v.cardArt}
          data-loaded={artLoaded ? "true" : "false"}
          onLoad={() => setArtLoaded(true)}
        />
      )}
      <span className={v.cardScrim} aria-hidden="true" />
      <div className={v.resultCardTop}>
        {bucketLabel ? (
          <span className={v.resultBucketTag}>{bucketLabel}</span>
        ) : (
          <span />
        )}
        {row.votes !== null && (
          <span className={v.resultVotes}>
            {row.votes.toLocaleString()} votes
          </span>
        )}
      </div>
      <div className={v.resultCardFooter}>
        <span className={v.resultCardName}>{row.name}</span>
        <div className={v.resultCardMetaRow}>
          <span className={v.cardMeta}>
            {symbol.url && (
              <span
                className={v.cardSymbol}
                aria-hidden="true"
                style={{
                  maskImage: `url("${symbol.url}")`,
                  WebkitMaskImage: `url("${symbol.url}")`,
                }}
              />
            )}
            <span>
              {[row.code, row.releaseYear].filter(Boolean).join(" · ")}
            </span>
          </span>
          {row.packs !== null && (
            <span className={v.resultPacks}>
              {row.packs.toLocaleString()} packs
            </span>
          )}
        </div>
      </div>
    </li>
  );
}

function CrucibleSlotPill({ item }: { item: CrucibleAutoDropSet }): ReactElement {
  const symbol = useSetSymbol(item.code, item.name);
  return (
    <span
      className={v.crucibleSlot}
      title={`${item.name} (${item.blockName}) — Auto-included for Crucible`}
    >
      {symbol.url && (
        <span
          className={v.slotSymbol}
          aria-hidden="true"
          style={{
            maskImage: `url("${symbol.url}")`,
            WebkitMaskImage: `url("${symbol.url}")`,
          }}
        />
      )}
      <span>{item.code}</span>
    </span>
  );
}

/**
 * Guided 3-step Quarterly Historical Supply Ballot:
 * 1. Premier (pick 2) -> 2. Supplemental (pick 2) -> 3. Deep-Cut (pick 1),
 * paired with automatic Crucible rotation drops when a new Crucible unit enters.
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
  const [activeBucket, setActiveBucket] = useState<BallotBucket>("premier");
  const [query, setQuery] = useState("");
  const [isReadNoticeDismissed, setIsReadNoticeDismissed] = useState(false);
  const gridScrollRef = useRef<HTMLDivElement>(null);

  const ready = ballot.status === "ready" ? ballot : null;
  const save = ready?.save ?? null;
  const isUnconfirmed = save?.kind === "unconfirmed";
  const isFrozen = save?.kind === "pending" || isUnconfirmed;
  const isResults = ready?.results != null;
  const canEdit = Boolean(ready?.canVote && !ready.readFailed && !isFrozen);

  const candidateById = useMemo(
    () =>
      new Map((ready?.candidates ?? []).map((c) => [c.setId, c] as const)),
    [ready?.candidates],
  );

  // Prune any previously saved set ID that was later excluded from votable candidates
  // (e.g., an embargoed Crucible set that was revealed mid-ballot) so voters are never ghost-locked.
  const eligibleSaved = useMemo(
    () =>
      candidateById.size > 0
        ? saved.filter((id) => candidateById.has(id))
        : saved,
    [saved, candidateById],
  );
  const eligibleSavedKey = eligibleSaved.join(",");
  const initializedForOpenRef = useRef(false);
  useEffect(() => {
    if (!open) {
      initializedForOpenRef.current = false;
      return;
    }
    if (!ready || initializedForOpenRef.current) return;
    initializedForOpenRef.current = true;
    setChoices(eligibleSavedKey ? eligibleSavedKey.split(",") : []);
    setActiveBucket("premier");
    setQuery("");
    setIsReadNoticeDismissed(false);
  }, [open, ready, eligibleSavedKey]);

  // If a mid-ballot Crucible reveal removes a previously chosen set from votable candidates
  // while the dialog is open, prune that ID from active choices without wiping other picks.
  useEffect(() => {
    if (!open || !ready || candidateById.size === 0) return;
    setChoices((current) => {
      const pruned = current.filter((id) => candidateById.has(id));
      return pruned.length === current.length ? current : pruned;
    });
  }, [open, ready, candidateById]);

  const candidatesByBucket = useMemo(() => {
    const map: Record<BallotBucket, BallotCandidate[]> = {
      premier: [],
      supplemental: [],
      deep_cut: [],
    };
    for (const candidate of ready?.candidates ?? []) {
      const bucket = candidate.bucket ?? "premier";
      map[bucket].push(candidate);
    }
    return map;
  }, [ready?.candidates]);

  const selectedByBucket = useMemo(() => {
    const map: Record<BallotBucket, BallotCandidate[]> = {
      premier: [],
      supplemental: [],
      deep_cut: [],
    };
    for (const id of choices) {
      const candidate = candidateById.get(id);
      if (!candidate) continue;
      map[candidate.bucket ?? "premier"].push(candidate);
    }
    return map;
  }, [choices, candidateById]);

  const bucketItems = candidatesByBucket[activeBucket];
  const needle = query.trim().toLowerCase();
  const visibleItems = useMemo(
    () =>
      needle
        ? bucketItems.filter((c) =>
            `${c.code ?? ""} ${c.name} ${c.releaseYear ?? ""}`
              .toLowerCase()
              .includes(needle),
          )
        : bucketItems,
    [bucketItems, needle],
  );

  const switchBucket = (bucket: BallotBucket) => {
    setActiveBucket(bucket);
    setQuery("");
    gridScrollRef.current?.scrollTo({ top: 0 });
  };

  const toggle = (candidate: BallotCandidate) => {
    if (!canEdit) return;
    setChoices((current) => {
      if (current.includes(candidate.setId)) {
        return current.filter((id) => id !== candidate.setId);
      }
      if (current.length >= BALLOT_LIMIT) return current;
      const bucket = candidate.bucket ?? "premier";
      const countInBucket = current.filter(
        (id) => (candidateById.get(id)?.bucket ?? "premier") === bucket,
      ).length;
      if (countInBucket >= BALLOT_BUCKET_QUOTAS[bucket]) return current;
      return [...current, candidate.setId];
    });
  };

  const removeChoice = (setId: string) => {
    if (!canEdit) return;
    setChoices((current) => current.filter((id) => id !== setId));
  };

  const seasonLabel = ready?.seasonLabel ?? null;
  const dialogTitle = isResults
    ? seasonLabel
      ? `${seasonLabel} Supply Drop`
      : "Supply Drop"
    : seasonLabel
      ? `${seasonLabel} Supply Drop Vote`
      : "Supply Drop Vote";
  const badgeText = ready
    ? isResults || ready.isOpen
      ? `Drops on ${ready.nextDrop}`
      : "Voting closed"
    : null;

  const votedResults = useMemo(() => {
    const bucketRank = (bucket?: BallotBucket) => {
      const idx = bucket ? BALLOT_BUCKET_ORDER.indexOf(bucket) : -1;
      return idx === -1 ? BALLOT_BUCKET_ORDER.length : idx;
    };
    return (ready?.results ?? [])
      .filter((row) => !row.isCrucibleAuto)
      .sort(
        (a, b) =>
          bucketRank(a.bucket) - bucketRank(b.bucket) ||
          (b.votes ?? -1) - (a.votes ?? -1) ||
          a.name.localeCompare(b.name),
      );
  }, [ready?.results]);
  const includedResults = useMemo(
    () => (ready?.results ?? []).filter((row) => row.isCrucibleAuto),
    [ready?.results],
  );

  const atTotalLimit = choices.length >= BALLOT_LIMIT;
  const canSave =
    canEdit &&
    choices.length > 0 &&
    !sameChoices(choices, ready?.saved ?? []);

  const messages = [
    ...(ready?.readFailed && !isReadNoticeDismissed
      ? [
          {
            id: "read",
            text: "Couldn't refresh the ballot.",
            onDismiss: () => setIsReadNoticeDismissed(true),
          },
        ]
      : []),
    ...(save?.kind === "rejected"
      ? [{ id: "save", tone: "error" as const, text: save.message }]
      : []),
  ];
  useToastFeedback(open ? messages : []);

  const showSearch = Boolean(
    ready && !isResults && ready.qualifies && bucketItems.length > 8,
  );

  return (
    <Dialog
      open={open}
      title={dialogTitle}
      titleBadge={
        badgeText ? <span className={v.dropBadge}>{badgeText}</span> : undefined
      }
      headerEnd={
        showSearch ? (
          <div className={v.searchWrap}>
            <Search className={v.searchIcon} aria-hidden="true" />
            <input
              type="search"
              className={v.searchInput}
              aria-label={`Search ${BALLOT_BUCKET_META[activeBucket].shortLabel} sets`}
              placeholder={`Search ${BALLOT_BUCKET_META[activeBucket].shortLabel} sets…`}
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              data-autofocus=""
            />
          </div>
        ) : undefined
      }
      size="wide"
      className={v.dialogWide}
      busy={isFrozen}
      onClose={onClose}
      returnFocusRef={returnFocusRef}
    >
      <div className={v.root}>

        {ballot.status === "loading" ? (
          <div className={v.quietState}>
            <span className={s.spinner} aria-hidden="true" />
            <p className={v.quietBody}>Loading ballot…</p>
          </div>
        ) : ballot.status === "unavailable" ? (
          <div className={v.quietState}>
            <CheckToSlot className={s.voteQuietIcon} aria-hidden="true" />
            <p className={v.quietTitle}>Couldn't load the ballot.</p>
          </div>
        ) : ballot.status === "none" ? (
          <div className={v.quietState}>
            <CheckToSlot className={s.voteQuietIcon} aria-hidden="true" />
            <p className={v.quietTitle}>No supply vote is open.</p>
          </div>
        ) : ready && isResults ? (
          <div className={v.resultsWrap}>
            {votedResults.length > 0 && (
              <section className={v.resultsSection} aria-label="Voted sets">
                <span className={v.resultsSectionLabel}>Community picks</span>
                <ul className={v.resultsGrid}>
                  {votedResults.map((row) => (
                    <BallotResultCard key={row.setId ?? row.name} row={row} />
                  ))}
                </ul>
              </section>
            )}
            {includedResults.length > 0 && (
              <section
                className={v.resultsIncludedSection}
                aria-label="Included sets"
              >
                <span className={v.resultsSectionLabel}>Included</span>
                <ul className={v.resultsGrid}>
                  {includedResults.map((row) => (
                    <BallotResultCard
                      key={row.code ?? row.name}
                      row={row}
                    />
                  ))}
                </ul>
              </section>
            )}
          </div>
        ) : ready && !ready.qualifies && ready.isOpen ? (
          <div className={v.quietState}>
            <CheckToSlot className={s.voteQuietIcon} aria-hidden="true" />
            <p className={v.quietTitle}>Play a match to unlock voting.</p>
            <ActionButton
              treatment="compact-form"
              onClick={() => {
                onClose();
                void navigate("/open-play");
              }}
            >
              Play a match
            </ActionButton>
          </div>
        ) : ready ? (
          <>
            <div
              className={v.stepBar}
              role="tablist"
              aria-label="Ballot categories"
            >
              {BALLOT_BUCKET_ORDER.map((bucket, index) => {
                const count = selectedByBucket[bucket].length;
                const quota = BALLOT_BUCKET_QUOTAS[bucket];
                const isSelected = activeBucket === bucket;
                const isComplete = count >= quota;
                return (
                  <button
                    key={bucket}
                    type="button"
                    role="tab"
                    aria-selected={isSelected}
                    className={v.stepTab}
                    onClick={() => switchBucket(bucket)}
                  >
                    <span
                      className={v.stepNum}
                      data-complete={isComplete ? "true" : undefined}
                      aria-hidden="true"
                    >
                      {isComplete ? (
                        <Check size={12} strokeWidth={3} />
                      ) : (
                        index + 1
                      )}
                    </span>
                    <span>{BALLOT_BUCKET_META[bucket].shortLabel}</span>
                    <span className={v.stepCount}>
                      {count} / {quota}
                    </span>
                  </button>
                );
              })}
            </div>

            <div ref={gridScrollRef} className={v.gridScroll}>
              {visibleItems.length > 0 ? (
                <ul
                  className={v.grid}
                  aria-label={`${BALLOT_BUCKET_META[activeBucket].shortLabel} sets`}
                >
                  {visibleItems.map((candidate) => {
                    const checked = choices.includes(candidate.setId);
                    const bucketFull =
                      selectedByBucket[activeBucket].length >=
                      BALLOT_BUCKET_QUOTAS[activeBucket];
                    const disabled =
                      !canEdit || (!checked && (atTotalLimit || bucketFull));
                    return (
                      <BallotSetCard
                        key={candidate.setId}
                        candidate={candidate}
                        checked={checked}
                        disabled={disabled}
                        onToggle={() => toggle(candidate)}
                      />
                    );
                  })}
                </ul>
              ) : (
                <div className={v.emptyText}>
                  <EmptyState title="No matching sets" illustration="loupe" />
                </div>
              )}
            </div>

            <footer className={v.dock}>
              <div className={v.dockGroups}>
                {BALLOT_BUCKET_ORDER.map((bucket) => {
                  const picked = selectedByBucket[bucket];
                  const quota = BALLOT_BUCKET_QUOTAS[bucket];
                  const emptyCount = Math.max(0, quota - picked.length);
                  return (
                    <div key={bucket} className={v.dockGroup}>
                      <span className={v.dockLabel}>
                        {BALLOT_BUCKET_META[bucket].shortLabel}
                      </span>
                      <div className={v.dockSlots}>
                        {picked.map((item) => (
                          <BallotSlotPill
                            key={item.setId}
                            item={item}
                            canEdit={canEdit}
                            onRemove={() => removeChoice(item.setId)}
                          />
                        ))}
                        {Array.from({ length: emptyCount }).map((_, idx) => (
                          <button
                            key={`${bucket}-empty-${idx}`}
                            type="button"
                            className={v.emptySlot}
                            aria-label={`Choose ${BALLOT_BUCKET_META[bucket].shortLabel} set`}
                            onClick={() => switchBucket(bucket)}
                          >
                            +
                          </button>
                        ))}
                      </div>
                    </div>
                  );
                })}
                {ready.crucibleAutoDrop && (
                  <div className={v.dockGroup}>
                    <span className={v.dockLabel}>Included</span>
                    <div className={v.dockSlots}>
                      {ready.crucibleAutoDrop.sets.map((autoSet) => (
                        <CrucibleSlotPill key={autoSet.code} item={autoSet} />
                      ))}
                    </div>
                  </div>
                )}
              </div>

              {isUnconfirmed ? (
                <button
                  type="button"
                  className={v.saveBtn}
                  disabled={save.isChecking}
                  onClick={onCheck}
                >
                  {save.isChecking ? "Checking…" : "Check status"}
                </button>
              ) : (
                <button
                  type="button"
                  className={v.saveBtn}
                  disabled={!canSave}
                  onClick={() => onSave(choices)}
                >
                  {save?.kind === "pending" ? "Saving…" : "Save vote"}
                </button>
              )}
            </footer>
          </>
        ) : null}
      </div>
    </Dialog>
  );
}
