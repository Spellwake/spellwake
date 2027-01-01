import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import NumberFlow, { NumberFlowGroup } from "@number-flow/react";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  parseRankTier,
  pickHighestRank,
} from "@spellwake/rank-emblem/spec";
import {
  ActionButton,
  CoinAmount,
  Dialog,
  EmptyState,
} from "@spellwake/ui";
import { InspectorStage } from "../../components/stage";
import type { Portrait as PortraitData } from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";
import { StageEmpty } from "../../components/StageEmpty";
import { isLimitedFormat } from "../../data/formats";
import {
  highestSeasonPayout,
  playedOf,
  ratingText,
  recordShort,
  rewardOf,
  standingSealId,
  STARTING_RATING,
  tierLabelOf,
  tierOf,
  TIERS,
  type FormatRank,
  type LeagueSource,
  type TierSpec,
} from "../../league/league-sources";
import { useShellLayout } from "../../lib/display-scale";
import { COIN_ICON_SRC as COIN } from "../../lib/coin-asset";
import * as m from "../market/market.css";
import { GAP_COPY, LeagueNotice } from "./LeagueParts";
import * as s from "./season.css";

const DIVISION_NUMERALS = [
  { div: 4, label: "IV" },
  { div: 3, label: "III" },
  { div: 2, label: "II" },
  { div: 1, label: "I" },
] as const;

type TierTone =
  | "bronze"
  | "silver"
  | "gold"
  | "platinum"
  | "diamond"
  | "mythic"
  | "unranked";

function isLimitedRow(row: FormatRank): boolean {
  return (
    row.format.category === "limited" ||
    (!row.format.category && isLimitedFormat(row.format.name))
  );
}

function isUnplayed(row: FormatRank): boolean {
  return (
    row.record !== null &&
    playedOf(row.record) === 0 &&
    row.rating === STARTING_RATING &&
    !row.tier
  );
}

function tierToneOf(row: FormatRank, tier: TierSpec): TierTone {
  if (isUnplayed(row)) return "unranked";
  return tier.name.toLowerCase() as TierTone;
}

function sealForRow(row: FormatRank) {
  if (isUnplayed(row)) return DEFAULT_UNBADGED_SEAL_ID;
  return standingSealId(row.rating, row.tier);
}

function divisionOf(row: FormatRank, tier: TierSpec): number | null {
  if (isUnplayed(row) || tier.name === "Mythic") return null;
  const parsed = parseRankTier(tier.name);
  if (!parsed) return null;
  return pickHighestRank([{ tier: parsed, rating: row.rating }])?.division ?? 4;
}

function nextTierOf(tier: TierSpec): TierSpec | null {
  const index = TIERS.findIndex((entry) => entry.name === tier.name);
  return index >= 0 && index + 1 < TIERS.length ? TIERS[index + 1]! : null;
}

const DIVISION_BOUNDS: Record<
  Exclude<TierTone, "mythic" | "unranked">,
  readonly [number, number]
> = {
  bronze: [1000, 1100],
  silver: [1100, 1300],
  gold: [1300, 1500],
  platinum: [1500, 1700],
  diamond: [1700, 1900],
};

function divisionStepProgress(
  row: FormatRank,
  tier: TierSpec,
): {
  nextLabel: string | null;
  current: number;
  target: number;
  percent: number;
  highest: boolean;
} {
  if (isUnplayed(row)) {
    return {
      nextLabel: "Bronze IV",
      current: 0,
      target: tier.requiredMatches,
      percent: 0,
      highest: false,
    };
  }
  const tone = tier.name.toLowerCase() as TierTone;
  if (tone === "mythic" || tone === "unranked") {
    return {
      nextLabel: null,
      current: row.rating,
      target: row.rating,
      percent: 100,
      highest: true,
    };
  }
  const division = divisionOf(row, tier) ?? 4;
  const [tierLo, tierHi] = DIVISION_BOUNDS[tone];
  const stepSize = (tierHi - tierLo) / 4;
  const stepIndex = 4 - division; // 0 for IV, 1 for III, 2 for II, 3 for I
  const divLo = Math.round(tierLo + stepIndex * stepSize);
  const divHi = Math.round(tierLo + (stepIndex + 1) * stepSize);
  const span = Math.max(1, divHi - divLo);
  const percent = Math.max(
    4,
    Math.min(100, Math.round(((row.rating - divLo) / span) * 100)),
  );
  const nextTier = nextTierOf(tier);
  const nextLabel =
    division > 1
      ? `${tier.name} ${DIVISION_NUMERALS.find((d) => d.div === division - 1)?.label ?? ""}`
      : nextTier
        ? nextTier.name === "Mythic"
          ? "Mythic"
          : `${nextTier.name} IV`
        : null;
  return {
    nextLabel,
    current: row.rating,
    target: divHi,
    percent,
    highest: false,
  };
}

function computeRemaining(targetMs: number): {
  days: number;
  hours: number;
  minutes: number;
  seconds: number;
} | null {
  const diff = Math.floor((targetMs - Date.now()) / 1000);
  if (diff <= 0) return null;
  const days = Math.floor(diff / 86_400);
  const hours = Math.floor((diff % 86_400) / 3_600);
  const minutes = Math.floor((diff % 3_600) / 60);
  const seconds = diff % 60;
  return { days, hours, minutes, seconds };
}

export function SeasonCountdown({ endAt }: { endAt: string }): ReactElement | null {
  const targetMs = useMemo(() => {
    const parsed = Date.parse(endAt);
    return Number.isFinite(parsed) ? parsed : null;
  }, [endAt]);

  const [rem, setRem] = useState(() =>
    targetMs !== null ? computeRemaining(targetMs) : null,
  );

  useEffect(() => {
    if (targetMs === null) {
      setRem(null);
      return;
    }
    setRem(computeRemaining(targetMs));
    const timer = window.setInterval(() => {
      setRem(computeRemaining(targetMs));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [targetMs]);

  if (targetMs === null || rem === null) return null;

  return (
    <div
      className={s.countdownPill}
      aria-label={`Season ends in ${rem.days} days, ${rem.hours} hours, ${rem.minutes} minutes, ${rem.seconds} seconds`}
    >
      <span className={s.countdownLabel}>Ends in</span>
      <NumberFlowGroup>
        <span className={s.countdownUnits}>
          <span className={s.countdownUnit}>
            <NumberFlow value={rem.days} trend={-1} />
            <span className={s.countdownSuffix}>d</span>
          </span>
          <span className={s.countdownSep} aria-hidden="true">
            :
          </span>
          <span className={s.countdownUnit}>
            <NumberFlow
              value={rem.hours}
              trend={-1}
              format={{ minimumIntegerDigits: 2 }}
            />
            <span className={s.countdownSuffix}>h</span>
          </span>
          <span className={s.countdownSep} aria-hidden="true">
            :
          </span>
          <span className={s.countdownUnit}>
            <NumberFlow
              value={rem.minutes}
              trend={-1}
              format={{ minimumIntegerDigits: 2 }}
            />
            <span className={s.countdownSuffix}>m</span>
          </span>
          <span className={s.countdownSep} aria-hidden="true">
            :
          </span>
          <span className={s.countdownUnit}>
            <NumberFlow
              value={rem.seconds}
              trend={-1}
              format={{ minimumIntegerDigits: 2 }}
            />
            <span className={s.countdownSuffix}>s</span>
          </span>
        </span>
      </NumberFlowGroup>
    </div>
  );
}

function FormatCard({
  row,
  portrait,
  isPeakFormat,
  isSelected,
  onSelect,
}: {
  row: FormatRank;
  portrait: PortraitData | null;
  isPeakFormat: boolean;
  isSelected: boolean;
  onSelect: () => void;
}): ReactElement {
  const [hoverTilt, setHoverTilt] = useState<{
    readonly x: number;
    readonly y: number;
  } | null>(null);
  const [wants3D, setWants3D] = useState(false);
  const hoverTimerRef = useRef<number | null>(null);
  const pendingTiltRef = useRef<{ readonly x: number; readonly y: number } | null>(null);
  const tiltRafRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (hoverTimerRef.current !== null) window.clearTimeout(hoverTimerRef.current);
      if (tiltRafRef.current !== null) window.cancelAnimationFrame(tiltRafRef.current);
    };
  }, []);

  const unplayed = isUnplayed(row);
  const tier = tierOf(row.rating, row.tier);
  const tone = tierToneOf(row, tier);
  const step = divisionStepProgress(row, tier);
  const reward = rewardOf(row.rating, row.record, row.tier);

  const startHoverIntent = () => {
    if (wants3D || hoverTimerRef.current !== null) return;
    hoverTimerRef.current = window.setTimeout(() => {
      hoverTimerRef.current = null;
      setWants3D(true);
      if (pendingTiltRef.current) setHoverTilt(pendingTiltRef.current);
    }, 60);
  };

  const resetHover = () => {
    if (hoverTimerRef.current !== null) {
      window.clearTimeout(hoverTimerRef.current);
      hoverTimerRef.current = null;
    }
    if (tiltRafRef.current !== null) {
      window.cancelAnimationFrame(tiltRafRef.current);
      tiltRafRef.current = null;
    }
    pendingTiltRef.current = null;
    setHoverTilt(null);
    setWants3D(false);
  };

  return (
    <button
      type="button"
      className={s.formatCard}
      aria-pressed={isSelected}
      data-unranked={unplayed || undefined}
      onClick={onSelect}
      onPointerEnter={(event) => {
        if (event.pointerType === "touch") return;
        startHoverIntent();
      }}
      onPointerMove={(event) => {
        if (event.pointerType === "touch") return;
        const rect = event.currentTarget.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) return;
        const x = ((event.clientX - rect.left) / rect.width) * 2 - 1;
        const y = ((event.clientY - rect.top) / rect.height) * 2 - 1;
        pendingTiltRef.current = { x, y };
        if (!wants3D) {
          startHoverIntent();
          return;
        }
        if (tiltRafRef.current === null) {
          tiltRafRef.current = window.requestAnimationFrame(() => {
            tiltRafRef.current = null;
            if (pendingTiltRef.current) setHoverTilt(pendingTiltRef.current);
          });
        }
      }}
      onPointerLeave={resetHover}
      onPointerCancel={resetHover}
    >
      <span className={s.formatCardStage} data-tier={tone}>
        <span className={s.formatSealWrap}>
          <Portrait
            portrait={portrait}
            sealId={sealForRow(row)}
            diameter={204}
            interactive3D={wants3D ? "preview" : false}
            hoverTilt={wants3D ? hoverTilt : null}
          />
        </span>
      </span>

      <span className={s.formatCardBody}>
        <span className={s.formatTitleRow}>
          <span className={s.formatCardName}>{row.format.name}</span>
          <span className={s.tierPill} data-tier={tone}>
            {unplayed ? "Unranked" : tierLabelOf(row.rating, null, row.tier)}
          </span>
        </span>

        {!unplayed && (
          <span className={s.ladderMeter}>
            <span className={s.ladderTrack}>
              <span
                className={s.ladderFill}
                data-tier={tone}
                style={{ width: `${step.percent}%` }}
              />
            </span>
            <span className={s.ladderMetaRow}>
              <span>
                {step.highest
                  ? "Mythic"
                  : `${ratingText(step.current)} / ${ratingText(step.target)}`}
              </span>
              {step.nextLabel && <span>{step.nextLabel}</span>}
            </span>
          </span>
        )}

        <span className={s.formatCardFoot}>
          <span>
            {unplayed
              ? isLimitedRow(row)
                ? "Scheduled events"
                : "No matches yet"
              : recordShort(row.record)}
          </span>
          {!unplayed && (
            <span
              className={s.formatCardReward}
              data-muted={!isPeakFormat && reward === null ? "true" : undefined}
            >
              <CoinAmount amount={reward ?? tier.reward} iconSrc={COIN} />
            </span>
          )}
        </span>
      </span>
    </button>
  );
}

function FormatInspector({
  row,
  portrait,
  isPeakFormat,
  peak,
  onOpenEvents,
}: {
  row: FormatRank;
  portrait: PortraitData | null;
  isPeakFormat: boolean;
  peak: ReturnType<typeof highestSeasonPayout>;
  onOpenEvents?: (() => void) | undefined;
}): ReactElement {
  const unplayed = isUnplayed(row);
  const tier = tierOf(row.rating, row.tier);
  const tone = tierToneOf(row, tier);
  const step = divisionStepProgress(row, tier);
  const division = divisionOf(row, tier);

  const qualifiedReward = rewardOf(row.rating, row.record, row.tier);
  const displayCoins = qualifiedReward ?? tier.reward;
  const earnedOnRankUp = Math.floor((displayCoins * 40) / 100);
  const seasonCloseCoins = displayCoins - earnedOnRankUp;

  const played = row.record ? playedOf(row.record) : null;
  const isQualified = played !== null && played >= tier.requiredMatches;

  return (
    <div className={m.inspectorBody}>
      <div className={s.inspectorSealStage} data-tier={tone}>
        <Portrait
          portrait={portrait}
          sealId={sealForRow(row)}
          diameter={288}
          interactive3D
          label={`${row.format.name} rank portrait`}
        />
      </div>

      <header className={m.inspectorHeader}>
        <h2 className={m.inspectorTitle}>{row.format.name}</h2>
        <div className={s.inspectorBadgeRow}>
          <span className={s.tierPill} data-tier={tone}>
            {unplayed ? "Unranked" : tierLabelOf(row.rating, null, row.tier)}
          </span>
          {!unplayed && (
            <span className={s.ratingBadge}>{ratingText(row.rating)}</span>
          )}
          {isLimitedRow(row) && (
            <span className={s.formatBadge} data-tone="limited">
              Limited
            </span>
          )}
        </div>
      </header>

      {unplayed ? (
        <div className={s.unplayedCard}>
          <p className={s.unplayedCopy}>
            {isLimitedRow(row)
              ? `Rank up in scheduled ${row.format.name} events.`
              : "No matches played this season."}
          </p>
          {isLimitedRow(row) && onOpenEvents && (
            <ActionButton onClick={onOpenEvents}>
              View scheduled events
            </ActionButton>
          )}
        </div>
      ) : (
        <>
          <div className={m.bidAskCard}>
            <div className={m.bidAskHead}>
              <span className={m.bidAskLabel}>
                {step.highest ? "Mythic" : `Next · ${step.nextLabel ?? ""}`}
              </span>
              <span className={s.journeyDelta}>
                {step.highest
                  ? ratingText(row.rating)
                  : `${ratingText(step.current)} / ${ratingText(step.target)}`}
              </span>
            </div>

            <div className={s.ladderTrack}>
              <div
                className={s.ladderFill}
                data-tier={tone}
                style={{ width: `${step.percent}%` }}
              />
            </div>

            {division !== null && (
              <div className={s.divisionSteps} aria-label="Division progress">
                {DIVISION_NUMERALS.map((divStep) => {
                  const state =
                    divStep.div === division
                      ? "current"
                      : divStep.div > division
                        ? "passed"
                        : "upcoming";
                  return (
                    <span
                      key={divStep.label}
                      className={s.divisionStep}
                      data-state={state}
                    >
                      {divStep.label}
                    </span>
                  );
                })}
              </div>
            )}

            <div className={s.ladderMetaStrip}>
              <div className={s.ladderMetaCell}>
                <span className={s.ladderMetaLabel}>Record</span>
                <span
                  className={s.ladderMetaStrong}
                  data-muted={played === 0 ? "true" : undefined}
                >
                  {recordShort(row.record)}
                </span>
              </div>
              <div className={s.ladderMetaCell}>
                <span className={s.ladderMetaLabel}>Win Streak</span>
                <span
                  className={s.ladderMetaStrong}
                  data-accent={tier.winStreakBonus ? "true" : undefined}
                  data-muted={!tier.winStreakBonus ? "true" : undefined}
                >
                  {tier.winStreakBonus ? "2× bonus" : "Off"}
                </span>
              </div>
            </div>
          </div>

          <div
            className={s.rewardCard}
            data-qualified={isQualified ? "true" : undefined}
          >
            <div className={m.bidAskHead}>
              <span className={m.bidAskLabel}>
                {isQualified ? "Season Close Payout" : "Season Reward"}
              </span>
              {isPeakFormat ? (
                <span className={s.formatBadge} data-tone="peak">
                  Peak
                </span>
              ) : qualifiedReward !== null && peak ? (
                <span className={s.formatBadge}>
                  Covered · {peak.formatName}
                </span>
              ) : null}
            </div>

            <div className={s.rewardHeroRow}>
              <CoinAmount
                amount={isQualified ? seasonCloseCoins : displayCoins}
                iconSrc={COIN}
              />
              {!isQualified && played !== null && (
                <span className={s.rewardQualRatio}>
                  {played} / {tier.requiredMatches}
                </span>
              )}
            </div>

            {isQualified ? (
              <div className={s.nextMilestoneRow}>
                <span>Earned on rank-up</span>
                <span className={s.nextMilestoneRight}>
                  <CoinAmount amount={earnedOnRankUp} iconSrc={COIN} />
                </span>
              </div>
            ) : played !== null ? (
              <div className={s.qualBlock}>
                <div className={s.qualHead}>
                  <span>Qualification</span>
                  <span className={s.qualValue}>
                    {tier.requiredMatches - played}{" "}
                    {tier.requiredMatches - played === 1
                      ? "match"
                      : "matches"}{" "}
                    left
                  </span>
                </div>
                <div className={s.qualTrack}>
                  <div
                    className={s.qualFill}
                    style={{
                      width: `${Math.min(
                        100,
                        Math.round(
                          (played / Math.max(1, tier.requiredMatches)) * 100,
                        ),
                      )}%`,
                    }}
                  />
                </div>
              </div>
            ) : null}
          </div>
          {isLimitedRow(row) && onOpenEvents && (
            <div className={s.inspectorActionRow}>
              <ActionButton onClick={onOpenEvents}>
                View scheduled events
              </ActionButton>
            </div>
          )}
        </>
      )}
    </div>
  );
}

function SkeletonCards(): ReactElement {
  return (
    <div className={s.formatGrid} aria-hidden="true">
      {[0, 1, 2, 3, 4, 5].map((index) => (
        <div key={index} className={s.formatCardSkeleton}>
          <div
            style={{
              display: "flex",
              justifyContent: "center",
              padding: "20px 0 8px",
            }}
          >
            <span className={s.skeletonOrb} />
          </div>
          <span className={s.skeleton} style={{ width: "60%" }} />
          <span className={s.skeleton} style={{ width: "100%", height: 6 }} />
          <span className={s.skeleton} style={{ width: "45%" }} />
        </div>
      ))}
    </div>
  );
}

/**
 * League · This season: 3-wide showcase grid of every competitive Constructed
 * and Limited format framed around the player's own 3D portrait seal, paired
 * with a live rolling season countdown and a frosted right-side inspector.
 */
export function SeasonPage({
  source,
  portrait = null,
  onOpenEvents,
}: {
  source: LeagueSource;
  portrait?: PortraitData | null | undefined;
  onOpenEvents?: (() => void) | undefined;
}): ReactElement {
  const isCompact = useShellLayout() === "compact";
  const ranks = source.status === "ready" ? source.ranks : null;
  const rows = useMemo(() => {
    const raw = ranks?.rows ?? [];
    return [...raw].sort((a, b) => a.format.name.localeCompare(b.format.name));
  }, [ranks?.rows]);
  const peak = useMemo(() => highestSeasonPayout(rows), [rows]);

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [isInspecting, setIsInspecting] = useState(false);

  const selected = useMemo(() => {
    if (rows.length === 0) return null;
    if (selectedId) {
      const hit = rows.find((entry) => entry.format.id === selectedId);
      if (hit) return hit;
    }
    if (peak) {
      const peakRow = rows.find((entry) => entry.format.name === peak.formatName);
      if (peakRow) return peakRow;
    }
    return rows[0] ?? null;
  }, [rows, selectedId, peak]);

  useEffect(() => {
    if (!selected && isInspecting) setIsInspecting(false);
  }, [selected, isInspecting]);

  const isLoading =
    source.status === "loading" || ranks?.state === "loading";
  const showDesktopInspector = !isCompact && selected !== null;
  const seasonEndAt =
    source.status === "ready" ? (source.season?.endAt ?? null) : null;

  return (
    <section className={m.ledgerPage} aria-label="Ranking" role="region">
      <header className={s.seasonHeader}>
        <h1 className={s.seasonTitle}>
          {source.status === "ready" && source.season
            ? `Season ${source.season.label}`
            : "This Season"}
        </h1>

        <div className={s.headerRight}>
          {rows.length > 0 && peak && (
            <div className={s.seasonPeakPill}>
              <span className={s.seasonPeakLabel}>
                Peak · {peak.formatName}
              </span>
              <CoinAmount amount={peak.totalCoins} iconSrc={COIN} />
            </div>
          )}
          {seasonEndAt && <SeasonCountdown endAt={seasonEndAt} />}
        </div>
      </header>

      <div className={showDesktopInspector ? m.splitGrid : m.splitGridSolo}>
        <div className={m.productScroll}>
          {isLoading ? (
            <SkeletonCards />
          ) : source.status === "signed-out" ||
            source.status === "unregistered" ? (
            <StageEmpty>
              <EmptyState title={GAP_COPY[source.status]} />
            </StageEmpty>
          ) : source.status === "unavailable" ? (
            <StageEmpty>
              <EmptyState title="Your ranks are unavailable." />
            </StageEmpty>
          ) : rows.length > 0 ? (
            <div className={s.formatGrid}>
              {rows.map((row) => (
                <FormatCard
                  key={row.format.id}
                  row={row}
                  portrait={portrait}
                  isPeakFormat={peak?.formatName === row.format.name}
                  isSelected={selected?.format.id === row.format.id}
                  onSelect={() => {
                    setSelectedId(row.format.id);
                    if (isCompact) setIsInspecting(true);
                  }}
                />
              ))}
            </div>
          ) : (
            <div style={{ minHeight: 220 }} />
          )}
        </div>

        {showDesktopInspector && selected && (
          <InspectorStage
            label="Selected format"
            backdropArtUrl={portrait?.artUrl ?? null}
            selectionKey={selected.format.id}
          >
            <FormatInspector
              row={selected}
              portrait={portrait}
              isPeakFormat={peak?.formatName === selected.format.name}
              peak={peak}
              onOpenEvents={onOpenEvents}
            />
          </InspectorStage>
        )}
      </div>

      {isCompact && selected && (
        <Dialog
          open={isInspecting}
          title={selected.format.name}
          onClose={() => setIsInspecting(false)}
        >
          <FormatInspector
            row={selected}
            portrait={portrait}
            isPeakFormat={peak?.formatName === selected.format.name}
            peak={peak}
            onOpenEvents={
              onOpenEvents
                ? () => {
                    setIsInspecting(false);
                    onOpenEvents();
                  }
                : undefined
            }
          />
        </Dialog>
      )}

      <LeagueNotice source={source} />
    </section>
  );
}
