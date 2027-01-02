import { Clock, Snowflake, type LucideIcon } from "lucide-react";
import { Droplet, Fire, Ghost, Ring, Seedling, Swords, type IconComponent } from "@spellwake/ui/icons";
import { cardIcons, counterIcons, keywordIcons } from "@spellwake/card-renderer/card-icons";
import { CardIcon, DefenseBadge, LoyaltyBadge } from "../../components/CardIcon";
import type { PlayerObject } from "@spellwake/application-contracts";
import { battlefieldCounters, battlefieldStats } from "../../match/battlefield-stats";
import * as detail from "./card-overlays.css";
import * as s from "./match-table.css";

type Counter = ReturnType<typeof battlefieldCounters>["marks"][number];

/** The font sets signs for lowercase, well below the middle of a numeral. */
export function Signed({ text }: { text: string }) {
  const sign = /^[+−×-]/.exec(text)?.[0];
  return sign ? <><span className={s.counterSign}>{sign}</span>{text.slice(1)}</> : <>{text}</>;
}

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
  if (mark.name === "loyalty") return <LoyaltyBadge value={mark.count} />;
  if (mark.name === "defense") return <DefenseBadge value={mark.count} />;
  const symbol = counterSymbol(mark.name);
  const Icon = otherIcons.get(mark.name);
  const keyword = (symbol || Icon) && keywords.has(mark.name);
  const signed = mark.tone !== "normal";
  return (
    <span className={s.counterMark} data-tone={mark.tone} data-counter={mark.name}>
      {mark.delta && (
        <span className={s.counterDelta}>
          {mark.count !== "1" && <span>{mark.count}<span className={s.counterSign}>×</span> </span>}
          <span className={s.statPair}>
            <span data-tone={mark.delta.power.tone}><Signed text={mark.delta.power.value} /></span>
            <span className={s.statSlash}>/</span>
            <span data-tone={mark.delta.toughness.tone}><Signed text={mark.delta.toughness.value} /></span>
          </span>
        </span>
      )}
      {symbol && <CardIcon name={symbol} className={s.counterIcon} sculpted />}
      {Icon && <Icon className={s.counterIcon} strokeWidth={2.6} />}
      {!mark.delta && (!keyword || mark.count !== "1") && (
        <span className={s.counterCount}>{signed ? <Signed text={mark.text} /> : mark.count}</span>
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

/** The printed P/T box, struck from the same brass as the loyalty and defense stamps. */
export function StatBadge({ stats }: { stats: Omit<Stats, "description"> }) {
  return (
    <span className={s.statBadge}>
      <span className={s.statPair}>
        <span data-tone={stats.powerTone}>{stats.power}</span>
        <span className={s.statSlash}>/</span>
        <span data-tone={stats.toughnessTone}>{stats.toughness}</span>
      </span>
    </span>
  );
}

const isProtector = (fact: string) => fact.startsWith("Protected by ");

/** Loyalty or Defense, for the foot of the panel. Both belong to the face in
 * play, so turning the card over to read its other side hides them. */
export function inspectedValue(
  object: PlayerObject,
  onBattlefield: boolean,
  facts: readonly string[] = [],
  flipped = false,
) {
  const { value, valueName } = battlefieldCounters(object);
  if (!valueName || flipped ||
      !(onBattlefield || object.counters.some(c => c.name === valueName))) return null;
  return {
    name: valueName,
    value: value ?? "0",
    // The protector explains who the Defense belongs to, so it sits under that label.
    note: valueName === "defense" ? facts.find(isProtector) : undefined,
  };
}

/** Closes the inspection panel, where the printed card keeps the same numbers. */
export function StatReading({ stats, value }: {
  stats: Omit<Stats, "description"> | null;
  value: ReturnType<typeof inspectedValue>;
}) {
  if (!stats && !value) return null;
  return (
    <dl className={detail.statReading}>
      {stats && (
        <div className={detail.reading}>
          <dt className={detail.readingLabel}>Power / Toughness</dt>
          <dd className={detail.readingValue}><StatBadge stats={stats} /></dd>
        </div>
      )}
      {value && (
        <div className={detail.reading}>
          <dt className={detail.readingLabel}>
            {value.name === "loyalty" ? "Loyalty" : "Defense"}
            {value.note && <span className={detail.readingNote}>{value.note}</span>}
          </dt>
          <dd className={detail.readingValue}>
            {value.name === "loyalty" ? <LoyaltyBadge value={value.value} /> : <DefenseBadge value={value.value} />}
          </dd>
        </div>
      )}
    </dl>
  );
}

/** The card face shows the printed values. Explain only live changes, with
 * the complete list even for a card collapsed to a dot on the table. Live power,
 * toughness, loyalty and defense are separate because they close the panel. */
export function cardDetails(
  object: PlayerObject,
  facts: readonly string[] = [],
) {
  const { valueName, marks } = battlefieldCounters(object);
  // The protector only ever reads beside Defense.
  const notes = valueName === "defense" ? facts.filter(fact => !isProtector(fact)) : facts;
  if (!marks.length && !notes.length) return null;

  return (
    <section className={detail.cardDetails} aria-label="Card details">
      {notes.length > 0 && (
        <ul className={detail.noteList}>
          {notes.map(note => <li className={detail.note} key={note}>{note}</li>)}
        </ul>
      )}
      {marks.length > 0 && (
        <div className={detail.legend}>
          <h2 className={detail.legendTitle}>Counters</h2>
          <ul className={detail.legendList}>
            {marks.map(mark => (
              <li className={detail.legendItem} key={mark.name}>
                <span className={detail.legendName}>
                  {mark.delta ? <><span className={s.srOnly}>{mark.count} {mark.name} </span>
                    {mark.count === "1" ? "Counter" : "Counters"}</> : mark.name}
                </span>
                <span className={detail.legendMark} aria-hidden="true"><CounterMark mark={mark} labeled /></span>
                {!mark.delta && <span className={s.srOnly}> {mark.count} {mark.count === "1" ? "counter" : "counters"}</span>}
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}
