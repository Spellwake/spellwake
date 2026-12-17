import { BowArrow, Clock, Footprints, Snowflake, type LucideIcon } from "lucide-react";
import {
  BookSparkles, ClawMarks, Dove, Droplet, Eye, Fire, Ghost, Heart, Hourglass,
  Lock, Seedling, Shield, ShieldCheck, ShieldHalved, Skull, Sparkles, Sword,
  Swords, Wind, Zap, type IconComponent,
} from "@spellwake/ui/icons";
import type { PlayerObject } from "@spellwake/application-contracts";
import { battlefieldCounters, battlefieldStats } from "../../match/battlefield-stats";
import * as detail from "./card-overlays.css";
import * as s from "./match-table.css";

type Counter = ReturnType<typeof battlefieldCounters>["marks"][number];

// Presentation hints only. The snapshot owns the names, counts and effects.
const keywords = new Map<string, IconComponent | LucideIcon>([
  ["flying", Dove], ["reach", BowArrow], ["trample", Footprints],
  ["vigilance", Eye], ["deathtouch", Skull], ["lifelink", Heart],
  ["first strike", Sword], ["double strike", Swords], ["haste", Wind],
  ["hexproof", ShieldHalved], ["indestructible", ShieldCheck],
  ["menace", ClawMarks], ["shadow", Ghost], ["defender", Lock],
]);
const quantities = new Map<string, IconComponent | LucideIcon>([
  ["charge", Zap], ["ice", Snowflake], ["time", Hourglass], ["age", Clock],
  ["shield", Shield], ["stun", Sparkles], ["lore", BookSparkles],
  ["growth", Seedling], ["oil", Droplet], ["flame", Fire],
]);

function CounterMark({ mark, labeled = false }: { mark: Counter; labeled?: boolean }) {
  const keyword = keywords.get(mark.name);
  const Icon = keyword ?? quantities.get(mark.name);
  const signed = mark.tone !== "normal";
  return (
    <span className={s.counterMark} data-tone={mark.tone} data-counter={mark.name}>
      {mark.delta && (
        <span className={s.counterDelta}>
          {mark.count !== "1" && <span>{mark.count}× </span>}
          <span className={s.statPair}>
            <span data-tone={mark.delta.power.tone}>{mark.delta.power.value}</span>
            <span className={s.statSlash}>/</span>
            <span data-tone={mark.delta.toughness.tone}>{mark.delta.toughness.value}</span>
          </span>
        </span>
      )}
      {Icon && <Icon className={s.counterIcon} strokeWidth={2.6} />}
      {!mark.delta && (!keyword || mark.count !== "1") && (
        <span className={s.counterCount}>{signed ? mark.text : mark.count}</span>
      )}
      {!labeled && !mark.delta && !Icon && !signed && <span className={s.counterName}>{mark.name}</span>}
    </span>
  );
}

/** Keep row membership independent of camera zoom. Full names and counts
 * stay on the card button for inspection, including overflow. */
export function CardCounters({ marks }: { marks: readonly Counter[] }) {
  // A split modifier needs a whole row at table scale. Keep its two
  // signs visible and expose the complete list in the inspection panel.
  const wide = marks.find(mark => mark.delta);
  if (wide) {
    const rest = marks.filter(mark => mark !== wide);
    const more = rest.length > 2 || (rest.length > 1 && rest.some(mark => mark.delta));
    return (
      <span className={s.counterRow} data-card-counters="" aria-hidden="true"
        data-multiple={rest.length > 0 || undefined} data-stacked={rest.length > 0 || undefined}>
        {rest.length > 0 && (
          <span className={s.counterSummary}><span className={s.counterMark}>…{marks.length}</span></span>
        )}
        <span className={s.counterLine}><CounterMark mark={wide} /></span>
        {rest.length > 0 && (
          <span className={s.counterLine}>
            {more ? <span className={s.counterMark}>…{rest.length}</span> :
              rest.map(mark => <CounterMark key={mark.name} mark={mark} />)}
          </span>
        )}
      </span>
    );
  }
  const overflow = marks.length > 4;
  const visible = overflow ? marks.slice(0, 3) : marks;
  const stackNames = marks.length === 2 && marks.some(mark =>
    mark.tone === "normal" && !keywords.has(mark.name) && !quantities.has(mark.name));
  const split = stackNames ? 1 : 2;
  return (
    <span className={s.counterRow} data-card-counters="" aria-hidden="true"
      data-multiple={marks.length > 1 || undefined}
      data-stacked={visible.length > split || undefined}
    >
      {marks.length > 1 && (
        <span className={s.counterSummary}>
          <span className={s.counterMark}>…{marks.length}</span>
        </span>
      )}
      <span className={s.counterLine}>
        {visible.slice(0, split).map(mark => <CounterMark key={mark.name} mark={mark} />)}
      </span>
      {visible.length > split && (
        <span className={s.counterLine}>
          {visible.slice(split).map(mark => <CounterMark key={mark.name} mark={mark} />)}
          {overflow && <span className={s.counterMark}>…{marks.length - visible.length}</span>}
        </span>
      )}
    </span>
  );
}

type Stats = NonNullable<ReturnType<typeof battlefieldStats>>;

export function StatPair({ stats }: { stats: Stats }) {
  return (
    <span className={s.statPair}>
      <span data-tone={stats.powerTone}>{stats.power}</span>
      <span className={s.statSlash}>/</span>
      <span data-tone={stats.toughnessTone}>{stats.toughness}</span>
    </span>
  );
}

/** The card face shows the printed values. Explain only live changes, with
 * the complete list even for a card collapsed to a dot on the table. */
export function cardDetails(object: PlayerObject, onBattlefield: boolean) {
  const stats = onBattlefield ? battlefieldStats(object) : null;
  const { value, valueName, marks } = battlefieldCounters(object);
  const showValue = valueName && (onBattlefield || object.counters.some(c => c.name === valueName));
  if (!stats && !showValue && !marks.length) return null;

  return (
    <section className={detail.cardDetails} aria-label="Card details">
      {stats && (
        <div className={detail.reading}>
          Power / toughness
          <strong><StatPair stats={stats} /></strong>
        </div>
      )}
      {showValue && (
        <div className={detail.reading}>
          {valueName === "loyalty" ? "Loyalty" : "Defense"}
          <strong>{value}</strong>
        </div>
      )}
      {marks.length > 0 && (
        <div className={detail.legend}>
          <h2 className={detail.legendTitle}>Counters</h2>
          <ul className={detail.legendList}>
            {marks.map(mark => (
              <li className={detail.legendItem} key={mark.name}>
                <span aria-hidden="true"><CounterMark mark={mark} labeled /></span>
                <span className={detail.legendName}>
                  {mark.delta ? <><span className={s.srOnly}>{mark.count} {mark.name} </span>
                    {mark.count === "1" ? "counter" : "counters"}</> : mark.name}
                </span>
                {!mark.delta && <span className={s.srOnly}> {mark.count} {mark.count === "1" ? "counter" : "counters"}</span>}
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}
