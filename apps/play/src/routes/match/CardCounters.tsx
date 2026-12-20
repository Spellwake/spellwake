import { Clock, Snowflake, type LucideIcon } from "lucide-react";
import { Droplet, Fire, Ghost, Ring, Seedling, Swords, type IconComponent } from "@spellwake/ui/icons";
import { cardIcons, counterIcons, keywordIcons } from "@spellwake/card-renderer/card-icons";
import { CardIcon, LoyaltyBadge } from "../../components/CardIcon";
import type { PlayerObject } from "@spellwake/application-contracts";
import { battlefieldCounters, battlefieldStats } from "../../match/battlefield-stats";
import * as detail from "./card-overlays.css";
import * as s from "./match-table.css";

type Counter = ReturnType<typeof battlefieldCounters>["marks"][number];

export function Designations({ card }: { card: PlayerObject }) {
  return (
    <span className={s.designations} aria-hidden="true">
      {card.ringBearer && <Ring size="1em" />}
      {card.goaded && <Swords size="1em" />}
      {card.spaceSector !== undefined && ["α", "β", "γ"][card.spaceSector]}
    </span>
  );
}

// Presentation hints only. The snapshot owns the names, counts and effects.
const symbols = new Map([...keywordIcons, ...counterIcons].map(name => [name.replaceAll("-", " "), name]));
const keywords = new Set([...keywordIcons.map(name => name.replaceAll("-", " ")), "shadow"]);
const otherIcons = new Map<string, IconComponent | LucideIcon>([
  ["shadow", Ghost], ["ice", Snowflake], ["age", Clock],
  ["growth", Seedling], ["oil", Droplet], ["flame", Fire],
]);

function counterSymbol(name: string) {
  return cardIcons && symbols.get(name);
}

function CounterMark({ mark, labeled = false }: { mark: Counter; labeled?: boolean }) {
  if (mark.name === "loyalty" && cardIcons && /^\d{1,2}$/.test(mark.count)) {
    return <LoyaltyBadge value={mark.count} />;
  }
  const symbol = counterSymbol(mark.name);
  const Icon = otherIcons.get(mark.name);
  const keyword = (symbol || Icon) && keywords.has(mark.name);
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
      {symbol && <CardIcon name={symbol} className={s.counterIcon} />}
      {Icon && <Icon className={s.counterIcon} strokeWidth={2.6} />}
      {!mark.delta && (!keyword || mark.count !== "1") && (
        <span className={s.counterCount}>{signed ? mark.text : mark.count}</span>
      )}
      {!labeled && !mark.delta && !symbol && !Icon && !signed && <span className={s.counterName}>{mark.name}</span>}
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
    mark.tone === "normal" && !counterSymbol(mark.name) && !otherIcons.has(mark.name));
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
export function cardDetails(
  object: PlayerObject,
  onBattlefield: boolean,
  bakedPt?: { bakedPower: string | null; bakedToughness: string | null } | null,
  facts: readonly string[] = [],
) {
  const stats = onBattlefield ? battlefieldStats(object, bakedPt) : null;
  const { value, valueName, marks } = battlefieldCounters(object);
  const showValue = valueName && (onBattlefield || object.counters.some(c => c.name === valueName));
  if (!stats && !showValue && !marks.length && !facts.length) return null;

  return (
    <section className={detail.cardDetails} aria-label="Card details">
      {facts.length > 0 && <div className={detail.inspectFacts}>{facts.join(" · ")}</div>}
      {stats && (
        <div className={detail.reading}>
          Power / toughness
          <strong><StatPair stats={stats} /></strong>
        </div>
      )}
      {showValue && (
        <div className={detail.reading}>
          {valueName === "loyalty" ? "Loyalty" : "Defense"}
          <strong>{valueName === "loyalty" && value !== null ? <LoyaltyBadge value={value} /> : value}</strong>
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
