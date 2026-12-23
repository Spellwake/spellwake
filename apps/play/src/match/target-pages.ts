import { playerTargetKey, type PlayerCastOffer, type PlayerPriceSelection, type PlayerSnapshot, type PlayerTarget,
  type PlayerTargetPage, type PlayerTargetPageRequest } from "@spellwake/application-contracts";

export type TargetPrefix = { query: number; groups: PlayerTarget[][]; price?: PlayerPriceSelection | undefined };
type Plans = PlayerTarget[][][];
type Route = {targetQuery?: number | undefined; slots?: PlayerCastOffer["slots"]; targetPlans?: Plans | undefined};
type Read = (request: PlayerTargetPageRequest, signal: AbortSignal) => Promise<PlayerTargetPage | null>;

function matchesPrefix(plan: PlayerTarget[][], groups: PlayerTarget[][]) {
  return groups.every((row, i) => {
    const part = plan[i];
    return !!part && (i === groups.length - 1 || part.length === row.length) &&
      row.every((t, j) => part[j] && playerTargetKey(t) === playerTargetKey(part[j]!));
  });
}

// Retain one complete proof for each next click, including ending the current
// group. The amount of client memory does not depend on the product size.
export function nextWitnesses(groups: PlayerTarget[][]) {
  const rows = new Map<string, PlayerTarget[][]>();
  return (plans: Plans) => {
    const index = groups.length - 1;
    for (const plan of plans) {
      // The service searches under the exact prefix, even for unordered sets.
      // A later member of this completion cannot stand in for a different next click.
      if (index < 0 || !matchesPrefix(plan, groups)) continue;
      const next = plan[index]![groups[index]!.length];
      const key = next ? playerTargetKey(next) : "";
      if (!rows.has(key)) rows.set(key, plan);
    }
    return [...rows.values()];
  };
}

function samePriceSelection(
  a?: PlayerPriceSelection | null,
  b?: PlayerPriceSelection | null,
): boolean {
  if (!a && !b) return true;
  if (!a || !b || a.source !== b.source) return false;
  if (!a.cursor && !b.cursor) return true;
  if (!a.cursor || !b.cursor) return false;
  return (
    a.cursor.family === b.cursor.family &&
    a.cursor.values.length === b.cursor.values.length &&
    a.cursor.values.every((v, i) => v === b.cursor!.values[i])
  );
}

export async function readContinuations(
  snapshot: PlayerSnapshot, { query, groups, price }: TargetPrefix, read: Read,
  publish: (plans: Plans) => void, signal: AbortSignal,
) {
  const {basis, viewerSeatId} = snapshot;
  const collect = nextWitnesses(groups);
  let size = 0;
  let cursor: PlayerTargetPageRequest["cursor"] = null;
  do {
    const page: PlayerTargetPage | null = await read(
      {basis, viewerSeatId, query, cursor, prefix: groups, ...(price ? {price} : {})}, signal,
    );
    if (signal.aborted) return;
    if (!page || page.query !== query || page.viewerSeatId !== viewerSeatId ||
        page.basis.gameId !== basis.gameId || page.basis.contextId !== basis.contextId ||
        page.basis.epoch !== basis.epoch || page.basis.revision !== basis.revision ||
        !samePriceSelection(page.price, price) ||
        (page.cursor && JSON.stringify(page.cursor) === JSON.stringify(cursor))) throw Error("Stale target page");
    const plans = collect(page.plans);
    if (plans.length !== size) { publish(plans); size = plans.length; }
    cursor = page.cursor;
  } while (cursor && !signal.aborted);
}

function expand<T extends Route>(route: T, query: number, plans: Plans): T {
  if (route.targetQuery !== query || !plans.length) return route;
  if (!route.slots) return {...route, targetPlans: [...(route.targetPlans ?? []), ...plans]};
  const tuples = plans.map(p => p.flat());
  return {...route, slots: route.slots.map((slot, i) => {
    const unique = new Map(slot.targets.map(t => [playerTargetKey(t), t]));
    for (const row of tuples) {
      const target = row[i];
      if (target) unique.set(playerTargetKey(target), target);
    }
    return {...slot, targets: [...unique.values()],
      ...(i === 0 ? {tuples: [...(slot.tuples ?? []), ...tuples]} : {})};
  })};
}

export function expandTargetPage(
  snapshot: PlayerSnapshot,
  query: number,
  plans: Plans,
  price?: PlayerPriceSelection,
  origins?: ReadonlyMap<string, PlayerPriceSelection>,
): PlayerSnapshot {
  if (price) {
    return {
      ...snapshot,
      ...(snapshot.castOffers && {
        castOffers: snapshot.castOffers.map(offer => offer.source === price.source && offer.costOptions
          ? {
              ...offer,
              costOptions: offer.costOptions.map(x =>
                !origins || samePriceSelection(origins.get(x.id), price)
                  ? expand(x, query, plans)
                  : x,
              ),
            }
          : offer),
      }),
    };
  }
  const apply = (offer: PlayerCastOffer) => ({
    ...expand(offer, query, plans),
    ...(offer.xChoices && {xChoices: offer.xChoices.map(x => expand(x, query, plans))}),
    ...(offer.costOptions && {costOptions: offer.costOptions.map(x => expand(x, query, plans))}),
  });
  return {...snapshot,
    ...(snapshot.castOffers && {castOffers: snapshot.castOffers.map(apply)}),
    visibleObjects: snapshot.visibleObjects.map(obj => ({...obj,
      abilities: obj.abilities.map(a => a.activation ? {...a, activation: apply(a.activation)} : a),
    })),
  };
}
