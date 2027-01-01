import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import { Check, CheckToSlot, Plus, X } from "@spellwake/ui/icons";
import {
  ActionButton,
  Dialog,
  EmptyState,
  SplitStageBackdrop,
  TextField,
} from "@spellwake/ui";
import { useDeviceClass } from "../../lib/display-scale";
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

/** A set's symbol, cut from a flat tint so it takes the ink around it. */
function SetMark({
  url,
  className,
}: {
  url: string | null | undefined;
  className: string;
}): ReactElement | null {
  if (!url) return null;
  return (
    <span
      className={className}
      aria-hidden="true"
      style={{
        maskImage: `url("${url}")`,
        WebkitMaskImage: `url("${url}")`,
      }}
    />
  );
}

/** Set artwork that stays hidden until it can be drawn whole. */
function SetArt({
  url,
  className,
}: {
  url: string | null;
  className: string;
}): ReactElement | null {
  const [loadedUrl, setLoadedUrl] = useState<string | null>(null);
  if (!url) return null;
  return (
    <img
      src={url}
      alt=""
      aria-hidden="true"
      className={className}
      data-loaded={loadedUrl === url ? "true" : "false"}
      onLoad={() => setLoadedUrl(url)}
    />
  );
}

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
        <SetArt url={artUrl} className={v.cardArt} />
        <span className={v.cardScrim} aria-hidden="true" />
        <span className={v.cardCheck} aria-hidden="true">
          {checked && <Check size={13} strokeWidth={3} />}
        </span>
        <span className={v.cardFooter}>
          <span className={v.cardName}>{candidate.name}</span>
          {(symbol.url || metaParts.length > 0) && (
            <span className={v.cardMeta}>
              <SetMark url={symbol.url} className={v.cardSymbol} />
              {metaParts.length > 0 && <span>{metaParts.join(" · ")}</span>}
            </span>
          )}
        </span>
      </button>
    </li>
  );
}

/** A chosen set in its place on the ballot. Pressing it gives the place back. */
function BallotSlot({
  item,
  canEdit,
  onRemove,
}: {
  item: BallotCandidate;
  canEdit: boolean;
  onRemove: () => void;
}): ReactElement {
  const symbol = useSetSymbol(item.code, item.name);
  const fetchedArt = useSetBallotArt(item.code, !item.artUrl);
  const label = canEdit ? `Remove ${item.name}` : item.name;
  return (
    <button
      type="button"
      className={`${v.slot} ${v.slotFilled}`}
      disabled={!canEdit}
      aria-label={label}
      title={label}
      onClick={onRemove}
    >
      <SetArt url={item.artUrl ?? fetchedArt} className={v.slotArt} />
      <SetMark url={symbol.url} className={v.slotSymbol} />
      <span className={v.slotName}>{item.name}</span>
      <span className={v.slotCode}>
        {item.code ?? item.name.slice(0, 3).toUpperCase()}
      </span>
      {canEdit && <X aria-hidden="true" />}
    </button>
  );
}

/** A Crucible set that joins the drop without a vote. */
function IncludedSlot({ item }: { item: CrucibleAutoDropSet }): ReactElement {
  const symbol = useSetSymbol(item.code, item.name);
  const art = useSetBallotArt(item.code);
  return (
    <span
      className={v.slot}
      title={`${item.name} (${item.blockName}) — Auto-included for Crucible`}
    >
      <SetArt url={art} className={v.slotArt} />
      <SetMark url={symbol.url} className={v.slotSymbol} />
      <span className={v.slotName}>{item.name}</span>
      <span className={v.slotCode}>{item.code}</span>
    </span>
  );
}

function BallotResultCard({ row }: { row: BallotResult }): ReactElement {
  const fetchedArt = useSetBallotArt(row.code, !row.artUrl);
  const artUrl = row.artUrl ?? fetchedArt;
  const symbol = useSetSymbol(row.code, row.name);
  const bucketLabel =
    !row.isCrucibleAuto && row.bucket
      ? BALLOT_BUCKET_META[row.bucket].shortLabel
      : null;

  return (
    <li className={v.resultCard}>
      <SetArt url={artUrl} className={v.cardArt} />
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
            <SetMark url={symbol.url} className={v.cardSymbol} />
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

/**
 * The quarterly historical supply ballot: Premier (pick 2), Supplemental
 * (pick 2) and Deep-Cut (pick 1), paired with automatic Crucible rotation drops
 * when a new Crucible unit enters. The ballot and its one action fill the
 * chamber; the sets to choose from stand beside it.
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
  const saved = ballot.status === "ready" ? ballot.saved : [];
  const [choices, setChoices] = useState<readonly string[]>(saved);
  const [activeBucket, setActiveBucket] = useState<BallotBucket>("premier");
  const [query, setQuery] = useState("");
  const [isReadNoticeDismissed, setIsReadNoticeDismissed] = useState(false);
  const gridScrollRef = useRef<HTMLDivElement>(null);
  const isPhone = useDeviceClass() === "phone";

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
  const scheduleText = ready
    ? isResults
      ? `Drops on ${ready.nextDrop}`
      : ready.isOpen
        ? `Closes ${ready.closes} · Drops on ${ready.nextDrop}`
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

  // Offered on every category or none, so changing category never moves the sets.
  const showSearch = BALLOT_BUCKET_ORDER.some(
    (bucket) => candidatesByBucket[bucket].length > 8,
  );
  const searchLabel = `Search ${BALLOT_BUCKET_META[activeBucket].shortLabel} sets`;

  const isUnqualified = Boolean(
    ready && !isResults && !ready.qualifies && ready.isOpen,
  );
  const quietText =
    ballot.status === "unavailable"
      ? "Couldn't load the ballot."
      : ballot.status === "none"
        ? "No supply vote is open."
        : isUnqualified
          ? "Play a match to unlock voting."
          : null;
  const view = quietText
    ? "quiet"
    : ready && !isResults
      ? "ballot"
      : "hero";

  // The chamber takes its light from the last pick, or the first set on offer.
  const lastChoice = choices[choices.length - 1];
  const focalSet = isResults
    ? (votedResults[0] ?? includedResults[0] ?? null)
    : view === "ballot"
      ? ((lastChoice ? candidateById.get(lastChoice) : null) ??
        bucketItems[0] ??
        null)
      : null;
  const fetchedFocalArt = useSetBallotArt(
    focalSet?.code ?? null,
    open && focalSet !== null && !focalSet.artUrl,
  );

  return (
    <Dialog
      open={open}
      title={dialogTitle}
      chrome="bare"
      className={view === "quiet" ? `${v.dialog} ${v.dialogQuiet}` : v.dialog}
      busy={isFrozen}
      onClose={onClose}
      returnFocusRef={returnFocusRef}
    >
      <div className={v.split} data-view={view}>
        <div className={v.chamber} aria-hidden="true">
          <SplitStageBackdrop artUrl={focalSet?.artUrl ?? fetchedFocalArt} />
          <span className={v.chamberGlow} />
        </div>

        <div className={v.head}>
          {view !== "ballot" && (
            <span className={v.headMark} aria-hidden="true">
              <CheckToSlot />
            </span>
          )}
          <h3 className={v.title}>
            {seasonLabel
              ? `${seasonLabel} ${isResults ? "Supply Drop" : "Supply Drop Vote"}`
              : isResults
                ? "Supply Drop"
                : "Supply Drop Vote"}
          </h3>
          {scheduleText && <span className={v.detail}>{scheduleText}</span>}
        </div>

        {quietText ? (
          <div className={v.main}>
            <div className={v.centered}>
              <p className={v.quietTitle}>{quietText}</p>
            </div>
          </div>
        ) : !ready ? (
          <div className={v.main}>
            <div className={v.centered} role="status">
              <span className={s.spinner} aria-hidden="true" />
              <p className={v.quietBody}>Loading ballot…</p>
            </div>
          </div>
        ) : isResults ? (
          <div className={v.main}>
            <div className={v.results}>
              {votedResults.length > 0 && (
                <section className={v.resultsSection} aria-label="Voted sets">
                  <span className={v.eyebrow}>Community picks</span>
                  <ul className={v.resultsGrid}>
                    {votedResults.map((row) => (
                      <BallotResultCard key={row.setId ?? row.name} row={row} />
                    ))}
                  </ul>
                </section>
              )}
              {includedResults.length > 0 && (
                <section
                  className={
                    votedResults.length > 0
                      ? v.resultsIncludedSection
                      : v.resultsSection
                  }
                  aria-label="Included sets"
                >
                  <span className={v.eyebrow}>Included</span>
                  <ul className={v.resultsGrid}>
                    {includedResults.map((row) => (
                      <BallotResultCard key={row.code ?? row.name} row={row} />
                    ))}
                  </ul>
                </section>
              )}
            </div>
          </div>
        ) : (
          <>
            <div className={v.main}>
              <div
                className={v.tabs}
                role="tablist"
                aria-label="Ballot categories"
              >
                {BALLOT_BUCKET_ORDER.map((bucket) => {
                  const count = selectedByBucket[bucket].length;
                  const quota = BALLOT_BUCKET_QUOTAS[bucket];
                  const { shortLabel } = BALLOT_BUCKET_META[bucket];
                  return (
                    <button
                      key={bucket}
                      type="button"
                      role="tab"
                      aria-selected={activeBucket === bucket}
                      aria-label={`${shortLabel}, ${count} of ${quota} chosen`}
                      className={v.tab}
                      onClick={() => switchBucket(bucket)}
                    >
                      <span className={v.tabLabel}>{shortLabel}</span>
                      <span className={v.pips} aria-hidden="true">
                        {Array.from({ length: quota }, (_, at) => (
                          <span
                            key={at}
                            className={v.pip}
                            data-filled={at < count ? "" : undefined}
                          />
                        ))}
                      </span>
                    </button>
                  );
                })}
              </div>

              {showSearch && (
                <TextField
                  type="search"
                  label={searchLabel}
                  hideLabel
                  placeholder={`${searchLabel}…`}
                  treatment="compact-form"
                  value={query}
                  onValueChange={setQuery}
                  // A phone's keyboard would cover the ballot on arrival.
                  {...(isPhone ? {} : { "data-autofocus": "" })}
                />
              )}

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
                  <div className={v.centered}>
                    <EmptyState title="No matching sets" illustration="loupe" />
                  </div>
                )}
              </div>
            </div>

            <div className={v.slots} role="group" aria-label="Your ballot">
              {BALLOT_BUCKET_ORDER.map((bucket) => {
                const picked = selectedByBucket[bucket];
                const quota = BALLOT_BUCKET_QUOTAS[bucket];
                const emptyCount = Math.max(0, quota - picked.length);
                const { shortLabel } = BALLOT_BUCKET_META[bucket];
                return (
                  <div
                    key={bucket}
                    className={v.slotGroup}
                    data-quota={quota}
                    data-active={activeBucket === bucket ? "" : undefined}
                  >
                    <span className={v.slotLabel}>{shortLabel}</span>
                    <div className={v.slotList}>
                      {picked.map((item) => (
                        <BallotSlot
                          key={item.setId}
                          item={item}
                          canEdit={canEdit}
                          onRemove={() => removeChoice(item.setId)}
                        />
                      ))}
                      {Array.from({ length: emptyCount }, (_, at) => (
                        <button
                          key={`${bucket}-empty-${at}`}
                          type="button"
                          className={`${v.slot} ${v.slotEmpty}`}
                          aria-label={`Choose ${shortLabel} set`}
                          onClick={() => switchBucket(bucket)}
                        >
                          <Plus aria-hidden="true" />
                          <span className={v.slotName}>Choose set</span>
                        </button>
                      ))}
                    </div>
                  </div>
                );
              })}
              {ready.crucibleAutoDrop && (
                <div className={v.slotGroup} data-included="">
                  <span className={v.slotLabel}>Included</span>
                  <div className={v.slotList}>
                    {ready.crucibleAutoDrop.sets.map((autoSet) => (
                      <IncludedSlot key={autoSet.code} item={autoSet} />
                    ))}
                  </div>
                </div>
              )}
            </div>

            <div className={v.save}>
              {isUnconfirmed ? (
                <ActionButton
                  emphasis="primary"
                  treatment="form"
                  className={v.saveAction}
                  pending={save.isChecking}
                  pendingPlacement="start"
                  onClick={onCheck}
                >
                  {save.isChecking ? "Checking…" : "Check status"}
                </ActionButton>
              ) : (
                <ActionButton
                  emphasis="primary"
                  treatment="form"
                  className={v.saveAction}
                  pending={save?.kind === "pending"}
                  pendingPlacement="start"
                  disabled={!canSave}
                  onClick={() => onSave(choices)}
                >
                  {save?.kind === "pending" ? "Saving…" : "Save vote"}
                </ActionButton>
              )}
            </div>
          </>
        )}
      </div>
    </Dialog>
  );
}
