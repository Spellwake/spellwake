import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { Checkbox, MultiSelect, SelectMenu, TextField } from "@spellwake/ui";
import {
  CARD_COLORS,
  CARD_TYPES,
  COLOR_NAMES,
  RARITIES,
  RARITY_NAMES,
  type CardColor,
  type CardFacets,
  type CardQuery,
  type Rarity,
} from "../../collection/card-sources";
import { SetBadge } from "../../components/SetBadge";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import { useScryfallSets } from "../../data/scryfall-sets";
import * as s from "./cards.css";

const ALL_FORMATS = "All formats";
/**
 * Authoritative Spellwake paper-true constructed format catalog
 * (docs/formats-and-limited-plan.md). Explicitly excludes Arena-only digital
 * formats (Alchemy, Historic, Timeless, Brawl).
 */
const SPELLWAKE_FORMATS = [
  "Commander",
  "Standard",
  "Pioneer",
  "Modern",
  "Legacy",
  "Vintage",
  "Pauper",
  "Premodern",
  "Pre-FIRE Modern",
  "Canadian Highlander",
  "PreDH",
  "Pauper Commander",
  "Duel Commander",
  "Old School 93/94",
  "Oathbreaker",
] as const;
const toggle = <T,>(list: readonly T[], value: T): T[] =>
  list.includes(value)
    ? list.filter((item) => item !== value)
    : [...list, value];
/** A bound typed into the mana value fields: a whole number, or blank for any. */
const readBound = (text: string): number | null | "invalid" => {
  const trimmed = text.trim();
  if (trimmed === "") return null;
  return /^\d{1,2}$/.test(trimmed) ? Number(trimmed) : "invalid";
};

/**
 * The six facets, applied as they change. Facets the source cannot honour are
 * left out. A mana value range whose maximum is below its minimum says so and
 * keeps the last valid results until it is corrected.
 */
export function CardFilters({
  query,
  facets,
  sets,
  onChange,
  hideSets = false,
  customSetsOnly = false,
  setsHeading = "Set",
}: {
  query: CardQuery;
  facets: CardFacets;
  sets: readonly {
    key: string;
    name: string;
    code: string | null;
    iconUrl?: string | null;
  }[];
  onChange: (next: Partial<CardQuery>) => void;
  /** Hide the Set facet entirely. */
  hideSets?: boolean;
  /** Use only the caller-supplied `sets` (e.g. Custom Sets) without merging Scryfall sets. */
  customSetsOnly?: boolean;
  /** Optional heading for the Set facet (defaults to "Set"). */
  setsHeading?: string;
}): ReactElement {
  const id = useId();
  const [setSearch, setSetSearch] = useState("");
  const setListRef = useRef<HTMLDivElement>(null);
  useScrollTopOnChange(setListRef, setSearch);
  const [min, setMin] = useState(query.manaMin?.toString() ?? "");
  const [max, setMax] = useState(query.manaMax?.toString() ?? "");
  // Reset filters, or a removed chip, clears the typed bounds too.
  useEffect(() => {
    if (query.manaMin === null && query.manaMax === null) {
      setMin((text) => (readBound(text) === null ? text : ""));
      setMax((text) => (readBound(text) === null ? text : ""));
    }
  }, [query.manaMin, query.manaMax]);
  const low = readBound(min);
  const high = readBound(max);
  const rangeError =
    low === "invalid" || high === "invalid"
      ? "Enter a whole number."
      : low !== null && high !== null && high < low
        ? "Maximum must be at least minimum."
        : null;
  const applyRange = (nextMin: string, nextMax: string) => {
    const a = readBound(nextMin);
    const b = readBound(nextMax);
    if (a === "invalid" || b === "invalid") return;
    if (a !== null && b !== null && b < a) return;
    onChange({ manaMin: a, manaMax: b });
  };
  const scryfallSets = useScryfallSets();
  const allSets = useMemo(() => {
    if (customSetsOnly) {
      return sets.map((set) => ({
        key: set.key,
        name: set.name,
        code: set.code,
        iconUrl: set.iconUrl ?? null,
      }));
    }
    const scryfallByCode = new Map(
      scryfallSets.map((set) => [set.key.toUpperCase(), set] as const),
    );
    const byKey = new Map<
      string,
      { key: string; name: string; code: string | null; iconUrl?: string | null }
    >();
    // Enrich any local listing set whose name is just its 3-letter code
    // (e.g. "2X2" -> "Double Masters 2022", "2XM" -> "Double Masters")
    // using Scryfall's authoritative full set name.
    for (const set of sets) {
      const upper = set.key.toUpperCase();
      const sf = scryfallByCode.get(upper);
      const enrichedName =
        sf && (set.name === set.code || set.name.toUpperCase() === upper)
          ? sf.name
          : set.name;
      byKey.set(upper, {
        key: set.key,
        name: enrichedName,
        code: set.code ?? sf?.code ?? null,
        iconUrl: set.iconUrl ?? null,
      });
    }
    for (const set of scryfallSets) {
      if (!byKey.has(set.key)) {
        byKey.set(set.key, {
          key: set.key,
          name: set.name,
          code: set.code,
          iconUrl: null,
        });
      }
    }
    return [...byKey.values()];
  }, [sets, scryfallSets, customSetsOnly]);
  const needle = setSearch.trim().toLowerCase();
  const shownSets = useMemo(
    () =>
      allSets
        .filter(
          (set) =>
            set.name.toLowerCase().includes(needle) ||
            (set.code ?? "").toLowerCase().includes(needle),
        )
        .slice(0, needle ? 80 : 60),
    [allSets, needle],
  );

  return (
    <>
      {facets.formats && (
        <section className={s.facet} aria-labelledby={`${id}-format`}>
          <h3 className={s.facetLabel} id={`${id}-format`}>
            Format
          </h3>
          <div>
            <SelectMenu
              label="Format"
              value={query.format ?? ALL_FORMATS}
              options={[
                ALL_FORMATS,
                ...Array.from(
                  new Set([
                    ...SPELLWAKE_FORMATS,
                    ...facets.formats.filter(
                      (f) =>
                        !/^(alchemy|historic|timeless|brawl|standardbrawl)$/i.test(
                          f,
                        ),
                    ),
                  ]),
                ),
              ].map((value) => ({
                value,
                label: value,
              }))}
              onValueChange={(value) =>
                onChange({ format: value === ALL_FORMATS ? null : value })
              }
            />
          </div>
        </section>
      )}
      {!hideSets && (
        <section className={s.facet} aria-labelledby={`${id}-set`}>
          <h3 className={s.facetLabel} id={`${id}-set`}>
            {setsHeading}
          </h3>
          <TextField
            type="search"
            label={`Find ${setsHeading.toLowerCase()}s`}
            placeholder={`Find ${setsHeading.toLowerCase()}s…`}
            value={setSearch}
            onValueChange={setSetSearch}
            hideLabel
            treatment="compact-form"
          />
          {shownSets.length > 0 ? (
            <div
              ref={setListRef}
              className={s.setList}
              role="group"
              aria-label={`${setsHeading}s`}
            >
              {shownSets.map((set) => (
                <span key={set.key} className={s.setOption}>
                  <Checkbox
                    checked={query.sets.includes(set.key)}
                    label={set.name}
                    onCheckedChange={() =>
                      onChange({ sets: toggle(query.sets, set.key) })
                    }
                  />
                  {set.iconUrl ? (
                    <img
                      src={set.iconUrl}
                      alt=""
                      width={16}
                      height={16}
                      style={{ objectFit: "contain", opacity: 0.85 }}
                    />
                  ) : (
                    set.code &&
                    set.code !== set.name && (
                      <SetBadge setCode={set.code} setName={set.name} size="md" />
                    )
                  )}
                </span>
              ))}
            </div>
          ) : (
            <p className={s.quiet}>No sets found</p>
          )}
        </section>
      )}
      {facets.color && (
        <section className={s.facet} aria-labelledby={`${id}-color`}>
          <div className={s.facetHead}>
            <h3 className={s.facetLabel} id={`${id}-color`}>
              Color
            </h3>
            <div className={s.segments} role="radiogroup" aria-label="Match by">
              {(
                [
                  ["color", "Color"],
                  ["identity", "Color identity"],
                ] as const
              ).map(([mode, label]) => {
                const active = query.colorMode === mode;
                return (
                  <button
                    key={mode}
                    type="button"
                    role="radio"
                    aria-checked={active}
                    className={s.segment}
                    onClick={() => onChange({ colorMode: mode })}
                  >
                    <span className={s.segmentLabel}>{label}</span>
                  </button>
                );
              })}
            </div>
          </div>
          <div className={s.symbols} role="group" aria-label="Colors">
            {CARD_COLORS.map((color: CardColor) => (
              <button
                key={color}
                type="button"
                className={s.symbol}
                aria-pressed={query.colors.includes(color)}
                aria-label={COLOR_NAMES[color]}
                onClick={() =>
                  onChange({ colors: toggle(query.colors, color) })
                }
              >
                <img src={manaSymbolUrl(color)} alt="" />
              </button>
            ))}
            <button
              type="button"
              className={s.symbol}
              aria-pressed={query.colorless}
              aria-label="Colorless"
              onClick={() => onChange({ colorless: !query.colorless })}
            >
              <img src={manaSymbolUrl("C")} alt="" />
            </button>
          </div>
        </section>
      )}
      {facets.type && (
        <section className={s.facet} aria-labelledby={`${id}-type`}>
          <h3 className={s.facetLabel} id={`${id}-type`}>
            Card type
          </h3>
          <MultiSelect
            label="Card type"
            options={CARD_TYPES}
            values={query.types}
            placeholder="Any type"
            onValuesChange={(types) => onChange({ types })}
          />
        </section>
      )}
      {facets.rarity && (
        <section className={s.facet} aria-labelledby={`${id}-rarity`}>
          <h3 className={s.facetLabel} id={`${id}-rarity`}>
            Rarity
          </h3>
          <div className={s.rarities}>
            {RARITIES.map((rarity: Rarity) => (
              <Checkbox
                key={rarity}
                checked={query.rarities.includes(rarity)}
                label={RARITY_NAMES[rarity]}
                onCheckedChange={() =>
                  onChange({ rarities: toggle(query.rarities, rarity) })
                }
              />
            ))}
          </div>
        </section>
      )}
      {facets.manaValue && (
        <section className={s.facet} aria-labelledby={`${id}-mana`}>
          <h3 className={s.facetLabel} id={`${id}-mana`}>
            Mana value
          </h3>
          <div className={s.range}>
            <TextField
              label="Min"
              placeholder="Any"
              inputMode="numeric"
              value={min}
              onValueChange={(value) => {
                setMin(value);
                applyRange(value, max);
              }}
              treatment="compact-form"
              {...(rangeError ? { "aria-invalid": true } : {})}
            />
            <TextField
              label="Max"
              placeholder="Any"
              inputMode="numeric"
              value={max}
              onValueChange={(value) => {
                setMax(value);
                applyRange(min, value);
              }}
              treatment="compact-form"
              {...(rangeError ? { "aria-invalid": true } : {})}
            />
          </div>
          {rangeError && (
            <p className={s.rangeError} role="alert">
              {rangeError}
            </p>
          )}
        </section>
      )}
    </>
  );
}
