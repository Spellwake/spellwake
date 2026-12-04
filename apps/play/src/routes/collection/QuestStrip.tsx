import { useEffect, useId, useRef, useState, type ReactElement } from "react";
import {
  Check,
  Mountain,
  RefreshCw,
  Sparkles,
  Swords,
} from "@spellwake/ui/icons";
import NumberFlow from "@number-flow/react";
import { AnimatePresence, motion } from "motion/react";
import { sortMagicColors } from "@spellwake/application-contracts";
import { toast, useAllowsControlMotion } from "@spellwake/ui";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import { questManaSymbols } from "../../play/quests";
import type { DailyQuest, QuestsSource } from "../../play/quest-sources";
import { PhoenixSwapCanvas, type PhoenixPhase } from "./PhoenixSwapCanvas";
import * as s from "./quest-strip.css";

const RING_RADIUS = 66;
const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;
const CELEBRATED_STORAGE_KEY = "spellwake:celebrated-quests:v1";
const CELEBRATE_DURATION_MS = 1900;

function readCelebratedIds(): Set<string> {
  try {
    const raw = window.localStorage.getItem(CELEBRATED_STORAGE_KEY);
    if (!raw) return new Set();
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return new Set();
    return new Set(parsed.filter((v): v is string => typeof v === "string"));
  } catch {
    return new Set();
  }
}

function writeCelebratedIds(ids: ReadonlySet<string>): void {
  try {
    const trimmed = Array.from(ids).slice(-40);
    window.localStorage.setItem(
      CELEBRATED_STORAGE_KEY,
      JSON.stringify(trimmed),
    );
  } catch {
    // Ignore storage quota or private-browsing failures.
  }
}

function QuestCrest({ text }: { text: string }): ReactElement {
  const mana = sortMagicColors(questManaSymbols(text));
  if (mana.length > 0) {
    const symbols = mana.length === 2 ? [`${mana[0]}/${mana[1]}`] : mana;
    return (
      <span className={s.crest} aria-hidden="true">
        {symbols.map((symbol) => (
          <img
            key={symbol}
            className={s.manaPip}
            src={manaSymbolUrl(symbol)}
            alt=""
          />
        ))}
      </span>
    );
  }
  const lower = text.toLowerCase();
  if (lower.includes("land")) {
    return (
      <span className={s.crest} aria-hidden="true">
        <Mountain className={s.crestGlyph} />
      </span>
    );
  }
  if (
    lower.includes("win") ||
    lower.includes("attack") ||
    lower.includes("destroy")
  ) {
    return (
      <span className={s.crest} aria-hidden="true">
        <Swords className={s.crestGlyph} />
      </span>
    );
  }
  return (
    <span className={s.crest} aria-hidden="true">
      <Sparkles className={s.crestGlyph} />
    </span>
  );
}

function QuestMedallion({
  quest,
  index,
  onReroll,
  rerolling,
  phoenixPhase,
  onPhoenixBurnPeak,
  onPhoenixComplete,
}: {
  quest: DailyQuest;
  index: number;
  /** Present only on quests today's 1 free daily swap may be spent on. */
  onReroll?: (() => void) | undefined;
  rerolling: boolean;
  phoenixPhase?: PhoenixPhase | undefined;
  onPhoenixBurnPeak?: (() => void) | undefined;
  onPhoenixComplete?: (() => void) | undefined;
}): ReactElement {
  const animate = useAllowsControlMotion();
  const share = Math.min(1, quest.progress / Math.max(1, quest.target));
  const targetOffset = RING_CIRCUMFERENCE * (1 - share);
  const gradId = useId();
  const isHighTier = quest.rewardCoins >= 750;

  return (
    <motion.li
      layout={animate ? "position" : false}
      className={s.medallion}
      data-done={quest.done}
      data-tier={isHighTier ? "high" : "standard"}
      data-phoenix={phoenixPhase}
      aria-busy={rerolling}
      initial={animate ? { opacity: 0, y: 12, scale: 0.92 } : false}
      animate={
        quest.done && animate
          ? { opacity: 1, y: 0, scale: [1, 1.07, 1.02] }
          : { opacity: 1, y: 0, scale: 1 }
      }
      exit={
        animate
          ? {
              opacity: 0,
              scale: 0.72,
              y: -14,
              transition: { duration: 0.42, ease: [0.22, 1, 0.36, 1] },
            }
          : { opacity: 0 }
      }
      transition={{
        duration: quest.done ? 0.55 : 0.28,
        ease: [0.22, 1, 0.36, 1],
        delay: phoenixPhase || quest.done ? 0 : index * 0.05,
      }}
    >
      <div
        className={s.dial}
        role="progressbar"
        aria-label={`${quest.text} (${quest.progress} of ${quest.target}, ${quest.rewardCoins} coins)`}
        aria-valuemin={0}
        aria-valuemax={quest.target}
        aria-valuenow={quest.progress}
      >
        {phoenixPhase && animate && (
          <PhoenixSwapCanvas
            phase={phoenixPhase}
            onBurnPeak={onPhoenixBurnPeak}
            onComplete={onPhoenixComplete}
          />
        )}

        <svg className={s.ringSvg} viewBox="0 0 148 148" aria-hidden="true">
          <defs>
            <linearGradient id={gradId} x1="0%" y1="0%" x2="100%" y2="100%">
              <stop offset="0%" stopColor="#fff4d0" />
              <stop offset="50%" stopColor="#e8c274" />
              <stop offset="100%" stopColor="#b98a3b" />
            </linearGradient>
          </defs>
          <circle
            className={s.ringTrack}
            cx="74"
            cy="74"
            r={RING_RADIUS}
            fill="none"
          />
          <motion.circle
            className={s.ringFill}
            cx="74"
            cy="74"
            r={RING_RADIUS}
            fill="none"
            stroke={`url(#${gradId})`}
            strokeDasharray={RING_CIRCUMFERENCE}
            initial={
              animate ? { strokeDashoffset: RING_CIRCUMFERENCE } : false
            }
            animate={{ strokeDashoffset: targetOffset }}
            transition={{
              duration: animate ? 0.72 : 0,
              ease: [0.22, 1, 0.36, 1],
              delay: index * 0.06 + 0.08,
            }}
          />
        </svg>

        <div className={s.face}>
          <QuestCrest text={quest.text} />

          <span className={s.dialValue}>
            {quest.done ? (
              <motion.span
                initial={animate ? { scale: 0.4, opacity: 0 } : false}
                animate={{ scale: 1, opacity: 1 }}
                transition={{ duration: 0.32, ease: [0.22, 1, 0.36, 1] }}
                style={{ display: "inline-flex" }}
              >
                <Check aria-hidden="true" className={s.check} />
              </motion.span>
            ) : (
              <>
                <span className={s.dialNum}>
                  <NumberFlow value={quest.progress} />
                </span>
                <span className={s.dialSlash}>/</span>
                <span className={s.dialTarget}>{quest.target}</span>
              </>
            )}
          </span>

          <span className={s.text} title={quest.text}>
            {quest.text}
          </span>
        </div>

        <span
          className={s.coinSeal}
          aria-label={`${quest.rewardCoins} coins reward`}
        >
          {quest.done ? `+${quest.rewardCoins}` : quest.rewardCoins}
        </span>

        {onReroll && !quest.done && (
          <button
            type="button"
            className={s.swap}
            aria-label={`Swap "${quest.text}" for another quest`}
            title="Swap quest"
            disabled={rerolling}
            onClick={onReroll}
          >
            <RefreshCw aria-hidden="true" />
          </button>
        )}
      </div>
    </motion.li>
  );
}

type SlotEntry = {
  /** Stable React key that survives in-place quest swaps without remounting. */
  slotKey: string;
  questId: string;
};

type PhoenixSwapState = {
  slotKey: string;
  oldQuest: DailyQuest;
  phase: PhoenixPhase;
  burnPeakReached: boolean;
};

/**
 * Reconcile incoming quests into stable slot positions. Because the server
 * orders quest rows by random UUID, swapping a quest would otherwise shuffle
 * the row and trigger layout jumps. When an active swap replaces `oldQuestId`
 * with a newly arrived quest ID, the new quest inherits the exact same slot
 * and React key in place.
 */
function reconcileSlots(
  prev: readonly SlotEntry[],
  visibleQuests: readonly DailyQuest[],
  swappingOldId: string | null,
): SlotEntry[] {
  const presentIds = new Set(visibleQuests.map((q) => q.id));
  const prevIds = new Set(prev.map((s) => s.questId));
  const addedIds = visibleQuests
    .map((q) => q.id)
    .filter((id) => !prevIds.has(id));

  let addedCursor = 0;
  const next: SlotEntry[] = [];

  for (const entry of prev) {
    if (presentIds.has(entry.questId)) {
      next.push(entry);
    } else if (
      swappingOldId !== null &&
      entry.questId === swappingOldId &&
      addedCursor < addedIds.length
    ) {
      // Replace the swapped quest in place, preserving its slot position and React key.
      next.push({
        slotKey: entry.slotKey,
        questId: addedIds[addedCursor]!,
      });
      addedCursor += 1;
    }
  }

  while (addedCursor < addedIds.length) {
    const id = addedIds[addedCursor]!;
    next.push({ slotKey: id, questId: id });
    addedCursor += 1;
  }

  return next;
}

/**
 * Celestial Brass Astrolabe Medallions along the bottom of the Collection Play
 * deck shelf. Uses official Scryfall mana SVGs, Font Awesome 7 icons, and
 * Number Flow for animated progress counters. Completed quests play a gold
 * celebration and disappear automatically.
 */
export function QuestStrip({
  source,
  place,
}: {
  source: QuestsSource;
  /** Each place shows on the screens it is for and is absent on the others. */
  place: "edge" | "list";
}): ReactElement | null {
  const [celebratedIds, setCelebratedIds] = useState<Set<string>>(() =>
    readCelebratedIds(),
  );
  const animate = useAllowsControlMotion();
  const [phoenixSlot, setPhoenixSlot] = useState<PhoenixSwapState | null>(null);
  const slotsRef = useRef<SlotEntry[]>([]);

  const quests = source.status === "ready" ? source.quests : [];
  const swappingId = source.status === "ready" ? source.swappingId : null;

  const visibleQuests = quests.filter(
    (q) => !q.done || !celebratedIds.has(q.id),
  );
  const questById = new Map(visibleQuests.map((q) => [q.id, q]));

  // Keep slot order and React keys stable across random-UUID quest swaps.
  const slots = reconcileSlots(
    slotsRef.current,
    visibleQuests,
    phoenixSlot?.oldQuest.id ?? swappingId,
  );
  slotsRef.current = slots;

  useEffect(() => {
    if (!phoenixSlot || phoenixSlot.phase !== "burning") return;
    const matchedSlot = slots.find((entry) => entry.slotKey === phoenixSlot.slotKey);
    const hasReplaced =
      matchedSlot !== undefined &&
      matchedSlot.questId !== phoenixSlot.oldQuest.id;

    if (hasReplaced && phoenixSlot.burnPeakReached) {
      setPhoenixSlot((prev) =>
        prev ? { ...prev, phase: "rebirth" } : null,
      );
      return;
    }

    // If the swap request finished without replacing the quest (e.g. failed/rejected),
    // cleanly extinguish the burn state once the burn sweep reaches its peak.
    if (!hasReplaced && swappingId === null && phoenixSlot.burnPeakReached) {
      setPhoenixSlot(null);
    }
  }, [phoenixSlot, slots, swappingId]);

  useEffect(() => {
    const newlyDone = quests.filter(
      (q) => q.done && !celebratedIds.has(q.id),
    );
    if (newlyDone.length === 0) return;

    for (const q of newlyDone) {
      toast.success(`Quest complete · +${q.rewardCoins} coins`);
    }

    const timer = window.setTimeout(() => {
      setCelebratedIds((prev) => {
        const next = new Set(prev);
        for (const q of newlyDone) next.add(q.id);
        writeCelebratedIds(next);
        return next;
      });
    }, CELEBRATE_DURATION_MS);

    return () => window.clearTimeout(timer);
  }, [quests, celebratedIds]);

  if (source.status !== "ready") return null;
  if (slots.length === 0) return null;

  return (
    <section
      className={s.strip}
      data-place={place}
      aria-label="Collection Play daily quests"
    >
      <div className={s.header}>
        <span className={s.headerRule} aria-hidden="true" />
        <span className={s.heading}>Daily Quests</span>
        <span className={s.headerRule} aria-hidden="true" />
      </div>

      <div className={s.railWrap}>
        <ul className={s.list}>
          <AnimatePresence initial={false}>
            {slots.map((entry, index) => {
              const liveQuest = questById.get(entry.questId);
              if (!liveQuest) return null;

              const isPhoenixSlot = phoenixSlot?.slotKey === entry.slotKey;
              const displayQuest =
                isPhoenixSlot && phoenixSlot.phase === "burning"
                  ? phoenixSlot.oldQuest
                  : liveQuest;
              const canSwap =
                source.swappableIds.has(displayQuest.id) && !isPhoenixSlot;

              return (
                <QuestMedallion
                  key={entry.slotKey}
                  quest={displayQuest}
                  index={index}
                  rerolling={
                    source.swappingId === displayQuest.id ||
                    (isPhoenixSlot && phoenixSlot.phase === "burning")
                  }
                  phoenixPhase={isPhoenixSlot ? phoenixSlot.phase : undefined}
                  onPhoenixBurnPeak={
                    isPhoenixSlot
                      ? () =>
                          setPhoenixSlot((prev) =>
                            prev ? { ...prev, burnPeakReached: true } : null,
                          )
                      : undefined
                  }
                  onPhoenixComplete={
                    isPhoenixSlot
                      ? () => {
                          setPhoenixSlot(null);
                        }
                      : undefined
                  }
                  onReroll={
                    canSwap
                      ? () => {
                          if (animate) {
                            setPhoenixSlot({
                              slotKey: entry.slotKey,
                              oldQuest: liveQuest,
                              phase: "burning",
                              burnPeakReached: false,
                            });
                          }
                          source.swap(liveQuest.id);
                        }
                      : undefined
                  }
                />
              );
            })}
          </AnimatePresence>
        </ul>
      </div>

      {source.notice && (
        <p className={s.notice} role="status">
          {source.notice}
        </p>
      )}
    </section>
  );
}
