import { useEffect, useId, useState, type ReactElement } from "react";
import { SelectMenu, SettingSwitch, TextField } from "@spellwake/ui";
import type { CardQuery } from "../../collection/card-sources";
import {
  KIND_LABELS,
  readWhole,
  type ListingFacets,
  type ListingKind,
  type ListingQuery,
} from "../../market/listing-sources";
import { CardFilters } from "../cards/CardFilters";
import * as s from "../cards/cards.css";

const NO_CARD_FACETS = {
  formats: null,
  color: false,
  type: false,
  rarity: false,
  manaValue: false,
  finish: false,
  universesBeyond: true,
} as const;

/**
 * Listings' filters, applied as they change. Cards reuse Collection's card
 * filters and add Finish; every kind has Set and the total price. Card-only
 * facets show only while Cards is chosen.
 */
export function ListingFilters({
  query,
  facets,
  sets,
  onChange,
}: {
  query: ListingQuery;
  facets: ListingFacets;
  sets: readonly { key: string; name: string; code: string | null }[];
  onChange: (next: Partial<ListingQuery>) => void;
}): ReactElement {
  const id = useId();
  const showCardFacets = query.kind === "all" || query.kind === "cards";
  const [min, setMin] = useState(query.priceMin?.toString() ?? "");
  const [max, setMax] = useState(query.priceMax?.toString() ?? "");
  // Reset filters, or a removed chip, clears the typed bounds too.
  useEffect(() => {
    if (query.priceMin === null && query.priceMax === null) {
      setMin((text) => (readWhole(text) === null ? text : ""));
      setMax((text) => (readWhole(text) === null ? text : ""));
    }
  }, [query.priceMin, query.priceMax]);
  const low = readWhole(min);
  const high = readWhole(max);
  const rangeError =
    low === "invalid" || high === "invalid"
      ? "Enter a whole number."
      : low !== null && high !== null && high < low
        ? "Maximum must be at least minimum."
        : null;
  const applyRange = (nextMin: string, nextMax: string) => {
    const a = readWhole(nextMin);
    const b = readWhole(nextMax);
    if (a === "invalid" || b === "invalid") return;
    if (a !== null && b !== null && b < a) return;
    onChange({ priceMin: a, priceMax: b });
  };
  const cardQuery: CardQuery = { ...query, sort: "name-asc" };

  return (
    <>
      <section className={s.facet} aria-labelledby={`${id}-kind`}>
        <h3 className={s.facetLabel} id={`${id}-kind`}>
          Product type
        </h3>
        <div>
          <SelectMenu
            label="Product type"
            searchable
            value={query.kind}
            options={(Object.keys(KIND_LABELS) as ListingKind[]).map(
              (value) => ({ value, label: KIND_LABELS[value] }),
            )}
            onValueChange={(value) =>
              onChange({ kind: value as ListingKind })
            }
          />
        </div>
      </section>
      <CardFilters
        query={cardQuery}
        facets={showCardFacets ? facets : NO_CARD_FACETS}
        sets={sets}
        hideUniversesBeyond
        // Card filters never change the sort, which is Listings' own.
        onChange={(next) => onChange(next as Partial<Omit<CardQuery, "sort">>)}
      />
      <section className={s.facet} aria-labelledby={`${id}-price`}>
        <h3 className={s.facetLabel} id={`${id}-price`}>
          Price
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
      {(showCardFacets ? facets.universesBeyond : NO_CARD_FACETS.universesBeyond) && (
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
