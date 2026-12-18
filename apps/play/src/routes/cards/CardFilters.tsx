import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import {
  Checkbox,
  MultiSelect,
  RadioGroup,
  SelectMenu,
  SettingSwitch,
  TextField,
} from "@spellwake/ui";
import {
  CARD_COLORS,
  CARD_FINISHES,
  CARD_FINISH_LABELS,
  CARD_TYPES,
  COLOR_NAMES,
  RARITIES,
  RARITY_NAMES,
  type CardColor,
  type CardFacets,
  type CardFinishFilter,
  type CardQuery,
  type Rarity,
} from "../../collection/card-sources";
import {
  ALL_FORMATS_LABEL,
  FormatSelector,
} from "../../components/FormatSelector";
import { SetBadge } from "../../components/SetBadge";
import { cardTypeIcon } from "../../components/CardIcon";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import { CONSTRUCTED_FORMAT_NAMES } from "../../data/formats";
import { useScryfallSets } from "../../data/scryfall-sets";
import * as s from "./cards.css";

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
  hideUniversesBeyond = false,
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
  /** Hide the Universes Beyond switch when a parent renders it at the very end. */
  hideUniversesBeyond?: boolean;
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

  const formatChoices = useMemo(() => {
    if (!facets.formats) return null;
    const names = Array.from(
      new Set([...CONSTRUCTED_FORMAT_NAMES, ...facets.formats]),
    );
    return names.map((name) => ({ id: name, name }));
  }, [facets.formats]);

  return (
    <>
      {formatChoices && (
        <section className={s.facet} aria-labelledby={`${id}-format`}>
          <h3 className={s.facetLabel} id={`${id}-format`}>
            Format
          </h3>
          <div>
            <FormatSelector
              formats={formatChoices}
              scope="constructed"
              valueMode="name"
              includeAll
              value={query.format ?? ALL_FORMATS_LABEL}
              onValueChange={(value) =>
                onChange({ format: value === ALL_FORMATS_LABEL ? null : value })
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
                    <SetBadge
                      setCode={set.code}
                      setName={set.name}
                      iconUrl={set.iconUrl}
                      size="md"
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
            <RadioGroup
              treatment="segmented"
              segmentSize="compact"
              label="Match by"
              value={query.colorMode}
              onValueChange={(colorMode) => onChange({ colorMode })}
              options={[
                { value: "color", label: "Color" },
                { value: "identity", label: "Color identity" },
              ]}
            />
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
            optionIcon={cardTypeIcon}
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
      {facets.finish && (
        <section className={s.facet} aria-labelledby={`${id}-finish`}>
          <h3 className={s.facetLabel} id={`${id}-finish`}>
            Finish
          </h3>
          <div>
            <SelectMenu
              label="Finish"
              searchable
              value={query.finish}
              options={CARD_FINISHES.map((value) => ({
                value,
                label: CARD_FINISH_LABELS[value],
              }))}
              onValueChange={(value) =>
                onChange({ finish: value as CardFinishFilter })
              }
            />
          </div>
        </section>
      )}
      {facets.universesBeyond && !hideUniversesBeyond && (
        <section className={s.facet} aria-labelledby={`${id}-ub`}>
          <div className={s.facetSwitchRow}>
            <label
              className={s.facetSwitchLabel}
              id={`${id}-ub`}
              htmlFor={`${id}-ub-switch`}
            >
              Universes Beyond
            </label>
            <SettingSwitch
              id={`${id}-ub-switch`}
              label="Universes Beyond"
              checked={query.includeUniversesBeyond}
              onCheckedChange={(includeUniversesBeyond) =>
                onChange({ includeUniversesBeyond })
              }
            />
          </div>
        </section>
      )}
    </>
  );
}
