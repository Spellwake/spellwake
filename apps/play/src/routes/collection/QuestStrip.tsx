import { useContext, useEffect, useRef, useState, type ReactElement } from "react";
import { QueryClientContext } from "@tanstack/react-query";
import {
  Cards,
  Fire,
  HatWizard,
  Heart,
  LayerGroup,
  Meteor,
  Moon,
  ShieldHalved,
  Skull,
  Sparkles,
  Swords,
  Trophy,
} from "@spellwake/ui/icons";
import { AnimatePresence, motion } from "motion/react";
import { sortMagicColors } from "@spellwake/application-contracts";
import { LoadingShape, LoadingState, toast, useAllowsControlMotion } from "@spellwake/ui";
import { cardTypes, cardIcons } from "@spellwake/card-renderer/card-icons";
import { CardIcon } from "../../components/CardIcon";
import { AstrolabeMedallion } from "../../components/medallion/AstrolabeMedallion";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import { questManaSymbols } from "../../play/quests";
import type { DailyQuest, QuestsSource } from "../../play/quest-sources";
import { PhoenixSwapCanvas, type PhoenixPhase } from "./PhoenixSwapCanvas";
import { formatCoinText } from "../../lib/coin-text";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import * as s from "./quest-strip.css";

const CELEBRATED_STORAGE_KEY = "spellwake:celebrated-quests:v1";
const CELEBRATE_DURATION_MS = 1900;
/** Shared across simultaneous responsive `<QuestStrip>` mounts (`list` + `edge`) so each completed quest toasts once. */
const toastedQuestIds = new Set<string>();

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

const questTypes = cardTypes.map(name => [
  name, name === "sorcery" ? /\bsorcer(?:y|ies)\b/ : new RegExp("\\b" + name + "s?\\b"),
] as const);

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
  const type = questTypes.find(([, pattern]) => pattern.test(lower))?.[0];
  if (type && cardIcons) {
    return (
      <span className={s.crest} aria-hidden="true">
        <CardIcon name={type} className={s.crestGlyph} />
      </span>
    );
  }
  const Glyph = lower.includes("multicolor") ? HatWizard
    : lower.includes("opponent's turn") ? Moon
    : lower.includes("mana value") ? Meteor
    : lower.includes("draw") ? Cards
    : lower.includes("token") ? LayerGroup
    : lower.includes("life") ? Heart
    : lower.includes("combat damage") ? Fire
    : lower.includes("counter") || lower.includes("nonland") ? ShieldHalved
    : lower.includes("destroy") || lower.includes("exile") ? Skull
    : lower.includes("attack") ? Swords
    : lower.includes("win") ? Trophy
    : Sparkles;
  return (
    <span className={s.crest} aria-hidden="true">
      <Glyph className={s.crestGlyph} />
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
  const isHighTier = quest.rewardCoins >= 750;

  return (
    <motion.li
      layout={animate ? "position" : false}
      className={s.medallion}
      data-done={quest.done}
      data-tier={isHighTier ? "high" : "standard"}
      data-phoenix={phoenixPhase}
      aria-busy={rerolling}
      initial={false}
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
      <AstrolabeMedallion
        crest={<QuestCrest text={quest.text} />}
        objective={quest.text}
        progress={quest.progress}
        target={quest.target}
        rewardCoins={quest.rewardCoins}
        state={quest.done ? "completed" : "active"}
        tier={isHighTier ? "high" : "standard"}
        animationIndex={index}
        celebrating={quest.done}
        phoenixPhase={phoenixPhase}
        overlay={
          phoenixPhase && animate ? (
            <PhoenixSwapCanvas
              phase={phoenixPhase}
              onBurnPeak={onPhoenixBurnPeak}
              onComplete={onPhoenixComplete}
            />
          ) : undefined
        }
        onSwap={onReroll}
        swapDisabled={rerolling}
      />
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

  const queryClient = useContext(QueryClientContext);

  useEffect(() => {
    const newlyDone = quests.filter(
      (q) => q.done && !celebratedIds.has(q.id),
    );
    if (newlyDone.length === 0) return;

    let toastedAny = false;
    for (const q of newlyDone) {
      if (toastedQuestIds.has(q.id)) continue;
      toastedQuestIds.add(q.id);
      toastedAny = true;
      toast.success(formatCoinText(`Quest complete · + ${q.rewardCoins} ¤`));
    }
    if (toastedAny) {
      void queryClient?.invalidateQueries({ queryKey: ["account-summary"] });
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
  }, [quests, celebratedIds, queryClient]);

  useToastFeedback(
    source.status === "ready" && source.notice
      ? [{ id: "quest-notice", tone: "error", text: source.notice }]
      : [],
  );

  if (source.status === "loading") {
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
          <LoadingState label="Loading daily quests">
            <ul className={s.list}>
              {[0, 1, 2].map((index) => (
                <li key={index} className={s.medallion}>
                  <LoadingShape shape="portrait" width="156px" height="156px" />
                </li>
              ))}
            </ul>
          </LoadingState>
        </div>
      </section>
    );
  }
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
    </section>
  );
}
