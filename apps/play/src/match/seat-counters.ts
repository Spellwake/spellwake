import type { PlayerSnapshot } from "@spellwake/application-contracts";

export type SeatCounterTone =
  | "poison"
  | "energy"
  | "experience"
  | "rad"
  | "commander"
  | "commander-danger"
  | "neutral";

export type CommanderDamageDirection = "dealt" | "taken";

export interface DisplaySeatCounter {
  readonly key: string;
  readonly label: string;
  readonly count: string;
  readonly tone: SeatCounterTone;
  readonly direction?: CommanderDamageDirection;
  readonly detail?: string;
}

export interface CommanderDamageEntry {
  readonly handle?: string;
  readonly commanderName: string;
  readonly ownerSeatId: string;
  readonly amount: number;
  readonly lossThreshold: number | null;
}

function damageCount(entry: CommanderDamageEntry) {
  return entry.lossThreshold ? `${entry.amount}/${entry.lossThreshold}` : String(entry.amount);
}

function damageTone(entry: CommanderDamageEntry) {
  return entry.lossThreshold && entry.amount * 10 >= entry.lossThreshold * 7
    ? "commander-danger" : "commander";
}

/** Collect all non-zero commander combat damage dealt to `targetSeatId` (optionally filtered to `ownerSeatId`), highest first (CR 903.10a). */
export function collectCommanderDamage(
  visibleObjects: readonly PlayerSnapshot["visibleObjects"][number][] | undefined,
  targetSeatId: string | undefined,
  ownerSeatId?: string,
  players?: readonly Seat[],
): readonly CommanderDamageEntry[] {
  if (!targetSeatId) return [];
  const entries: CommanderDamageEntry[] = [];
  for (const owner of players ?? []) {
    if (ownerSeatId && owner.seatId !== ownerSeatId) continue;
    for (const hit of owner.otherCommanderDamage ?? []) {
      if (hit.seatId !== targetSeatId) continue;
      entries.push({ commanderName: "Commander", ownerSeatId: owner.seatId, amount: Number(hit.amount),
        lossThreshold: hit.lossThreshold ? Number(hit.lossThreshold) : null });
    }
  }
  for (const obj of visibleObjects ?? []) {
    if (ownerSeatId && obj.ownerSeatId !== ownerSeatId) continue;
    const hit = obj.commander?.combatDamage.find((row) => row.seatId === targetSeatId);
    if (!hit || !isPositiveCount(hit.amount)) continue;
    const amount = Number(hit.amount);
    if (!Number.isFinite(amount) || amount <= 0) continue;
    const commanderName =
      obj.identity.kind === "known" && !obj.faceDown && !obj.exiledFaceDown && !obj.foretoldOnTurn
        ? obj.identity.characteristics.name
        : "Commander";
    entries.push({
      handle: obj.handle,
      commanderName,
      ownerSeatId: obj.ownerSeatId,
      lossThreshold: hit.lossThreshold ? Number(hit.lossThreshold) : null,
      amount,
    });
  }
  entries.sort((a, b) => b.amount - a.amount || a.commanderName.localeCompare(b.commanderName));
  return entries;
}

/**
 * Collect commander combat damage between `seatId` and `focusedSeatId`:
 * - A commander controlled by someone else can damage its own owner.
 * - Every other seat shows damage `focusedSeatId`'s commander dealt to it (`direction: "dealt"`)
 *   and damage its commander dealt to `focusedSeatId` (`direction: "taken"`).
 */
export function collectRelativeCommanderDamage(
  visibleObjects: readonly PlayerSnapshot["visibleObjects"][number][] | undefined,
  seatId: string | undefined,
  focusedSeatId: string | undefined,
  seatNames?: ReadonlyMap<string, string>,
  players?: readonly Seat[],
): readonly DisplaySeatCounter[] {
  if (!seatId || !focusedSeatId) {
    return [];
  }
  const seatLabel = seatNames?.get(seatId) ?? "Player";
  const focusedLabel = seatNames?.get(focusedSeatId) ?? "Player";
  const items: DisplaySeatCounter[] = [];

  const dealtHits = seatId === focusedSeatId ? [] : collectCommanderDamage(visibleObjects, seatId, focusedSeatId, players);
  if (dealtHits.length > 0) {
    const highest = dealtHits[0]!;
    const breakdown = dealtHits
      .map((entry) => `${entry.commanderName} ${damageCount(entry)}`)
      .join(" · ");
    items.push({
      key: "commander-dealt",
      label: "Commander damage dealt",
      count: damageCount(highest),
      tone: damageTone(highest),
      direction: "dealt",
      detail: `Commander damage to ${seatLabel} from ${focusedLabel}’s ${breakdown}`,
    });
  }

  const takenHits = collectCommanderDamage(visibleObjects, focusedSeatId, seatId, players);
  if (takenHits.length > 0) {
    const highest = takenHits[0]!;
    const breakdown = takenHits
      .map((entry) => `${entry.commanderName} ${damageCount(entry)}`)
      .join(" · ");
    items.push({
      key: "commander-taken",
      label: "Commander damage taken",
      count: damageCount(highest),
      tone: damageTone(highest),
      direction: "taken",
      detail: `Commander damage to ${focusedLabel} from ${seatLabel}’s ${breakdown}`,
    });
  }

  return items;
}

const KNOWN_COUNTER_LABELS: Readonly<Record<string, string>> = {
  poison: "Poison",
  energy: "Energy",
  experience: "Experience",
  rad: "Rad",
  radiation: "Rad",
  ticket: "Ticket",
  tickets: "Ticket",
  acorn: "Acorn",
};

function formatCounterLabel(raw: string): string {
  const normalized = raw.trim().toLowerCase();
  if (KNOWN_COUNTER_LABELS[normalized]) {
    return KNOWN_COUNTER_LABELS[normalized]!;
  }
  return raw
    .trim()
    .replace(/[-_]+/g, " ")
    .replace(/\b\w/g, (char) => char.toUpperCase());
}

function counterTone(raw: string): SeatCounterTone {
  const normalized = raw.trim().toLowerCase();
  if (normalized === "poison") return "poison";
  if (normalized === "energy") return "energy";
  if (normalized === "experience") return "experience";
  if (normalized === "rad" || normalized === "radiation") return "rad";
  return "neutral";
}

function isPositiveCount(value: string): boolean {
  const trimmed = value.trim();
  if (!trimmed || trimmed === "0") return false;
  try {
    return BigInt(trimmed) > 0n;
  } catch {
    return Number(trimmed) > 0;
  }
}

/**
 * Collect all non-zero counters on a player seat (poison, energy, experience,
 * rad, ticket, etc.) without duplicating poison when reported in both fields.
 */
export function collectPlayerCounters(
  player:
    | Pick<PlayerSnapshot["players"][number], "poison" | "counters">
    | undefined,
): readonly DisplaySeatCounter[] {
  if (!player) return [];
  const items: DisplaySeatCounter[] = [];
  const seen = new Set<string>();
  for (const entry of player.counters) {
    if (!isPositiveCount(entry.count)) continue;
    const key = entry.name.trim().toLowerCase();
    if (!key || seen.has(key)) continue;
    seen.add(key);
    items.push({
      key,
      label: formatCounterLabel(entry.name),
      count: entry.count,
      tone: counterTone(entry.name),
    });
  }
  if (isPositiveCount(player.poison) && !seen.has("poison")) {
    items.unshift({
      key: "poison",
      label: "Poison",
      count: player.poison,
      tone: "poison",
    });
  }
  return items;
}

type Seat = PlayerSnapshot["players"][number];

export function isEmperor(player: Seat): boolean {
  return player.emperorPosition === 1 || player.emperorPosition === 4;
}

/** A viewer can privately know a Kingdoms role long before the seat reveals it. */
export function publicSeatRole(player: Seat, archenemy: PlayerSnapshot["archenemy"]) {
  const position = player.emperorPosition;
  if (position !== undefined)
    return `${position < 3 ? "A" : "B"} · ${isEmperor(player) ? "Emperor" : "General"}`;
  if (archenemy) {
    if (player.seatId === archenemy.seatId) return "Archenemy";
    return archenemy.sharedLife ? "Ally · Shared life" : "Ally";
  }
  if (player.teamPosition !== undefined && player.teamId !== undefined)
    return `Team ${String.fromCharCode(65 + player.teamId)}${player.sharedTeamLife ? " · Shared life" : ""}`;
  return player.kingdomsRevealed ? player.kingdomsRole : undefined;
}

export const manaSymbols = {
  white: { symbol: "W", label: "White mana" },
  blue: { symbol: "U", label: "Blue mana" },
  black: { symbol: "B", label: "Black mana" },
  red: { symbol: "R", label: "Red mana" },
  green: { symbol: "G", label: "Green mana" },
  colourless: { symbol: "C", label: "Colorless mana" },
} as const satisfies Record<
  Seat["manaPool"][number]["color"],
  { symbol: string; label: string }
>;

export interface SeatResources {
  readonly commanderDamage: readonly DisplaySeatCounter[];
  readonly counters: readonly DisplaySeatCounter[];
  readonly mana: readonly {
    readonly symbol: string;
    readonly label: string;
    readonly count: string;
    readonly detail?: string;
    readonly restricted?: boolean;
  }[];
}

type Restriction = NonNullable<Seat["restrictedMana"]>[number];
type Predicate = NonNullable<Restriction["predicate"]>;
type SpellClause = NonNullable<Predicate["spellClauses"]>[number];
type Rider = NonNullable<Predicate["spendRider"]>;
const words = (value: string) => value.replaceAll("-", " ");

function describeSpell(clause: SpellClause): string {
  const color = clause.colorRule;
  const qualities = [
    clause.supertype, clause.creatureType, clause.artifactSubtype, clause.enchantmentSubtype,
    clause.spellSubtype, clause.planeswalkerSubtype, clause.isAura && "Aura",
    clause.cardType, clause.excludeCardType && `excluding ${clause.excludeCardType}`,
    color && ("color" in color ? `${words(color.kind)} ${color.color}`
      : "count" in color ? `${color.count} colors` : words(color.kind)),
    clause.keyword, clause.castMode && words(clause.castMode), clause.noAbilities && "no abilities",
    clause.minManaValue !== undefined && `mana value ≥ ${clause.minManaValue}`,
    clause.maxManaValue !== undefined && `mana value ≤ ${clause.maxManaValue}`,
  ].filter(Boolean);
  return qualities.length ? `spell (${qualities.join(", ")})` : "any spell";
}

function describeRider(rider: Rider): string {
  const effect = rider.kind;
  let description = words(effect.kind);
  if ("amount" in effect) description += ` ${effect.amount}`;
  if (effect.kind === "grant-keyword") {
    const keyword = effect.keyword;
    const quality = "quality" in keyword ? keyword.quality : null;
    const extra = quality && ("color" in quality ? quality.color : "subtype" in quality
      ? quality.subtype : "cardType" in quality ? quality.cardType : words(quality.kind));
    description = "Grants " + (keyword.kind === "simple" ? words(keyword.keyword)
      : keyword.kind === "protection-from-subtype" ? `protection from ${keyword.excludeSubtype ? "non-" : ""}${keyword.subtype}`
      : [words(keyword.kind), extra].filter(Boolean).join(" "));
    if (effect.untilEndOfTurn) description += " until end of turn";
  }
  const spells = rider.spellClauses?.map(describeSpell).join(" or ");
  return spells ? `${description} on ${spells}` : description;
}

function describeRestriction(item: Restriction): string {
  const source = describeLimit(item);
  return item.additionalRestriction ? `(${source}) and (${describeLimit(item.additionalRestriction)})` : source;
}

function describeLimit(item: NonNullable<Restriction["additionalRestriction"]>): string {
  if (item.restriction === "nth-spell-in-turn") return "spell number " + item.spellNumber + " this turn";
  if (item.restriction === "un-costs") return "silver-bordered or acorn costs";
  if (item.restriction === "spell-sharing-watermark-with-source") {
    return item.sourceWatermark ? "spell with the " + item.sourceWatermark + " watermark" : "no matching source watermark";
  }
  const p = item.predicate;
  if (!p) return words(item.restriction)
    .replace("of type", item.creatureType ?? "of the chosen type")
    .replace("with min mana value", item.minManaValue === undefined
      ? "with a minimum mana value" : `with mana value ≥ ${item.minManaValue}`)
    .replace(/\bx\b/g, "X");
  const uses = [
    p.allowAnySpell && "any spell", ...(p.spellClauses ?? []).map(describeSpell),
    p.allowAnyAbility && "any ability",
    ...(p.abilityClauses ?? []).map((clause) => [
      clause.sourceColorless && "colorless", clause.sourceCreatureType, clause.sourceCardType,
      clause.kind && words(clause.kind), "ability",
    ].filter(Boolean).join(" ")),
    ...(p.specialActions ?? []).map(words),
    p.allowCostContainingColorless && "cost containing colorless mana",
    p.allowCostContainingX && "cost containing X",
  ].filter(Boolean);
  return [uses.join(" or "), p.disallowGeneric && "no generic costs",
    p.makesSpellUncounterable && "spell can’t be countered",
    p.spendRider && describeRider(p.spendRider)].filter(Boolean).join(" · ");
}

type ResourceSeat = Pick<Seat, "counters" | "poison" | "manaPool" | "eliminated" |
  "monarch" | "speed" | "cityBlessing" | "phasedOut" | "restrictedMana" | "manaLots"> & {
    readonly seatId?: string;
  };

/** The pool already includes restricted mana. Keep exact counts for both the strip and its accessible label. */
export function collectSeatResources(
  player: ResourceSeat,
  visibleObjects?: readonly PlayerSnapshot["visibleObjects"][number][],
  focusedSeatId?: string,
  seatNames?: ReadonlyMap<string, string>,
  players?: readonly Seat[],
): SeatResources {
  if (player.eliminated) return { commanderDamage: [], counters: [], mana: [] };
  const counters: DisplaySeatCounter[] = [...collectPlayerCounters(player)];
  if (player.monarch) counters.push({
    key: "monarch", label: "Monarch", count: "", tone: "neutral", detail: "Monarch",
  });
  if (player.cityBlessing) counters.push({
    key: "city-blessing", label: "City’s blessing", count: "", tone: "neutral", detail: "City’s blessing",
  });
  if (player.speed) counters.push({
    key: "speed", label: "Speed", count: String(player.speed), tone: "neutral", detail: `Speed ${player.speed}`,
  });
  if (player.phasedOut?.length) {
    const cards = player.phasedOut.map((card) => {
      const name = card.faceDown ? "Face-down permanent" : card.names.join(" // ") || "Permanent";
      const seat = seatNames?.get(card.phaseInSeatId);
      return [name, card.tapped && "tapped", card.loyalty !== null && `${card.loyalty} loyalty`,
        seat && `phases in on ${seat}’s turn`].filter(Boolean).join(", ");
    });
    counters.push({
      key: "phased-out", label: "Phased out", count: String(cards.length), tone: "neutral",
      detail: `${cards.length} phased out · ${cards.join(" · ")}`,
    });
  }
  const commanderDamage = collectRelativeCommanderDamage(
    visibleObjects,
    player.seatId,
    focusedSeatId,
    seatNames,
    players,
  );
  return {
    commanderDamage,
    counters,
    mana: player.manaPool
      .filter(({ amount }) => isPositiveCount(amount))
      .map(({ color, amount }) => {
        const restricted = player.restrictedMana?.filter((item) => item.color === color) ?? [];
        const lots = player.manaLots?.filter((lot) => lot.color === color) ?? [];
        const mana = { ...manaSymbols[color], count: amount };
        if (!restricted.length && !lots.length) return mana;
        const detail = [
          `${amount} ${mana.label}`,
          ...restricted.map((item) => `${item.amount} restricted to ${describeRestriction(item)}`),
          ...lots.map((lot) => `${lot.amount} with ${words(lot.effect)}`),
        ].join(" · ");
        return { ...mana, restricted: restricted.length > 0, detail };
      }),
  };
}
