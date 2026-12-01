import { useId, type ReactElement } from "react";
import { Check, Mountain, RefreshCw, Sparkles, Swords } from "@spellwake/ui/icons";
import { motion } from "motion/react";
import { useAllowsControlMotion } from "@spellwake/ui";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import { questManaSymbols } from "../../play/quests";
import type { DailyQuest, QuestsSource } from "../../play/quest-sources";
import * as s from "./quest-strip.css";

const RING_RADIUS = 66;
const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;

function QuestCrest({ text }: { text: string }): ReactElement {
  const mana = questManaSymbols(text);
  if (mana.length > 0) {
    return (
      <span className={s.crest} aria-hidden="true">
        {mana.map((symbol) => (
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
  if (lower.includes("win") || lower.includes("attack") || lower.includes("destroy")) {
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
}: {
  quest: DailyQuest;
  index: number;
  /** Present only on the quest today's one swap may be spent on. */
  onReroll?: (() => void) | undefined;
  rerolling: boolean;
}): ReactElement {
  const animate = useAllowsControlMotion();
  const share = Math.min(1, quest.progress / Math.max(1, quest.target));
  const targetOffset = RING_CIRCUMFERENCE * (1 - share);
  const gradId = useId();
  const isHighTier = quest.rewardCoins >= 750;

  return (
    <motion.li
      className={s.medallion}
      data-done={quest.done}
      data-tier={isHighTier ? "high" : "standard"}
      aria-busy={rerolling}
      initial={animate ? { opacity: 0, y: 12, scale: 0.94 } : false}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      {...(animate ? { whileHover: { y: -4 } } : {})}
      transition={{
        duration: 0.28,
        ease: [0.22, 1, 0.36, 1],
        delay: index * 0.05,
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
              duration: animate ? 0.65 : 0,
              ease: [0.22, 1, 0.36, 1],
              delay: index * 0.06 + 0.08,
            }}
          />
        </svg>

        <div className={s.face}>
          <QuestCrest text={quest.text} />

          <span className={s.dialValue}>
            {quest.done ? (
              <Check aria-hidden="true" className={s.check} />
            ) : (
              <>
                <span className={s.dialNum}>{quest.progress}</span>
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
          {quest.rewardCoins}
        </span>

        {onReroll && (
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

/**
 * Option A: Celestial Brass Astrolabe Medallions along the bottom of the
 * Collection Play deck shelf, paired with today's Daily Wins tally.
 * Uses only official Scryfall mana SVG symbols and minimal Lucide glyphs.
 */
export function QuestStrip({
  source,
  place,
}: {
  source: QuestsSource;
  /** Each place shows on the screens it is for and is absent on the others. */
  place: "edge" | "list";
}): ReactElement | null {
  if (source.status !== "ready") return null;
  if (source.quests.length === 0) return null;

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
        <span className={s.hairline} aria-hidden="true" />
        <ul className={s.list}>
          {source.quests.map((quest, index) => {
            const canSwap = source.swappableIds.has(quest.id);
            return (
              <QuestMedallion
                key={quest.id}
                quest={quest}
                index={index}
                rerolling={source.swappingId === quest.id}
                onReroll={
                  canSwap ? () => source.swap(quest.id) : undefined
                }
              />
            );
          })}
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
