import {
  samePlayerBasis,
  type PlayerCastCostOption,
  type PlayerPricePage,
  type PlayerPricePageRequest,
  type PlayerPricePosition,
  type PlayerPriceSelection,
  type PlayerSnapshot,
} from "@spellwake/application-contracts";

export type PricePageRead = (
  request: PlayerPricePageRequest,
  signal: AbortSignal,
) => Promise<PlayerPricePage | null>;

export interface LoadedPrices {
  source: string;
  options: readonly PlayerCastCostOption[];
  origins: ReadonlyMap<string, PlayerPriceSelection>;
  cursor: PlayerPricePosition | null;
  done: boolean;
}

const sameCursor = (
  a: PlayerPricePosition | null,
  b: PlayerPricePosition | null,
) => JSON.stringify(a) === JSON.stringify(b);

/**
 * Advance one non-empty page of validated cast prices on the exact active view.
 * Empty intermediate pages (rejected combinations before a late legal price)
 * keep advancing until either a legal option is found or the server proves
 * exhaustion with `cursor === null`.
 */
export async function readNextPricePage(
  snapshot: PlayerSnapshot,
  source: string,
  start: PlayerPricePosition | null,
  read: PricePageRead,
  signal: AbortSignal,
): Promise<{
  options: PlayerCastCostOption[];
  origins: Map<string, PlayerPriceSelection>;
  cursor: PlayerPricePosition | null;
} | null> {
  const { basis, viewerSeatId } = snapshot;
  let cursor = start;
  const options: PlayerCastCostOption[] = [];
  const origins = new Map<string, PlayerPriceSelection>();
  do {
    const selection: PlayerPriceSelection = { source, cursor };
    const page = await read({ basis, viewerSeatId, selection }, signal);
    if (signal.aborted) return null;
    if (
      !page ||
      page.source !== source ||
      page.viewerSeatId !== viewerSeatId ||
      !samePlayerBasis(page.basis, basis) ||
      !sameCursor(page.from, cursor) ||
      (page.cursor !== null && sameCursor(page.cursor, cursor))
    ) {
      throw Error("Stale price page");
    }
    for (const option of page.options) {
      if (!origins.has(option.id)) {
        origins.set(option.id, selection);
        options.push(option);
      }
    }
    cursor = page.cursor;
  } while (options.length === 0 && cursor !== null && !signal.aborted);
  return { options, origins, cursor };
}

export function appendLoadedPrices(
  previous: LoadedPrices | undefined,
  source: string,
  next: {
    options: readonly PlayerCastCostOption[];
    origins: ReadonlyMap<string, PlayerPriceSelection>;
    cursor: PlayerPricePosition | null;
  },
): LoadedPrices {
  const seen = new Set(previous?.options.map((o) => o.id) ?? []);
  const options = [...(previous?.options ?? [])];
  const origins = new Map(previous?.origins ?? []);
  for (const option of next.options) {
    if (seen.has(option.id)) continue;
    seen.add(option.id);
    options.push(option);
    const origin = next.origins.get(option.id);
    if (origin) origins.set(option.id, origin);
  }
  return {
    source,
    options,
    origins,
    cursor: next.cursor,
    done: next.cursor === null,
  };
}

/** Merge loaded price pages into the exact snapshot offer without losing base options. */
export function expandPricePages(
  snapshot: PlayerSnapshot,
  loaded: ReadonlyMap<string, LoadedPrices>,
): PlayerSnapshot {
  if (!loaded.size || !snapshot.castOffers?.length) return snapshot;
  let changed = false;
  const castOffers = snapshot.castOffers.map((offer) => {
    const entry = loaded.get(offer.source);
    if (!entry) return offer;
    changed = true;
    const base = offer.costOptions ?? [];
    const seen = new Set(base.map((o) => o.id));
    const merged = [...base];
    for (const option of entry.options) {
      if (!seen.has(option.id)) {
        seen.add(option.id);
        merged.push(option);
      }
    }
    const { hasMorePrices: _ignored, ...rest } = offer;
    return {
      ...rest,
      ...(merged.length ? { costOptions: merged } : {}),
      ...(!entry.done ? { hasMorePrices: true as const } : {}),
    };
  });
  return changed ? { ...snapshot, castOffers } : snapshot;
}
