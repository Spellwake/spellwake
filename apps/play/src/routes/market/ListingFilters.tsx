import { RangeFields } from "../cards/RangeFields";
import { useId, type ReactElement } from "react";
import { SelectMenu, SettingSwitch } from "@spellwake/ui";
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
        <RangeFields
          minimum={query.priceMin}
          maximum={query.priceMax}
          parse={readWhole}
          onChange={(priceMin, priceMax) => onChange({ priceMin, priceMax })}
        />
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
