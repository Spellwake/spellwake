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
  readonly handle: string;
  readonly commanderName: string;
  readonly ownerSeatId: string;
  readonly amount: number;
}

export const COMMANDER_DAMAGE_LETHAL = 21;
const COMMANDER_DAMAGE_DANGER = 15;

/** Collect all non-zero commander combat damage dealt to `targetSeatId` (optionally filtered to `ownerSeatId`), highest first (CR 903.10a). */
export function collectCommanderDamage(
  visibleObjects: readonly PlayerSnapshot["visibleObjects"][number][] | undefined,
  targetSeatId: string | undefined,
  ownerSeatId?: string,
): readonly CommanderDamageEntry[] {
  if (!visibleObjects?.length || !targetSeatId) return [];
  const entries: CommanderDamageEntry[] = [];
  for (const obj of visibleObjects) {
    if (ownerSeatId && obj.ownerSeatId !== ownerSeatId) continue;
    const hit = obj.commander?.combatDamage.find((row) => row.seatId === targetSeatId);
    if (!hit || !isPositiveCount(hit.amount)) continue;
    const amount = Number(hit.amount);
    if (!Number.isFinite(amount) || amount <= 0) continue;
    const commanderName =
      obj.identity.kind === "known"
        ? obj.identity.characteristics.name
        : "Commander";
    entries.push({
      handle: obj.handle,
      commanderName,
      ownerSeatId: obj.ownerSeatId,
      amount,
    });
  }
  entries.sort((a, b) => b.amount - a.amount || a.commanderName.localeCompare(b.commanderName));
  return entries;
}

/**
 * Collect commander combat damage between `seatId` and `focusedSeatId`:
 * - Focused seat itself renders no ambiguous self-summary (`[]`).
 * - Every other seat shows damage `focusedSeatId`'s commander dealt to it (`direction: "dealt"`)
 *   and damage its commander dealt to `focusedSeatId` (`direction: "taken"`).
 */
export function collectRelativeCommanderDamage(
  visibleObjects: readonly PlayerSnapshot["visibleObjects"][number][] | undefined,
  seatId: string | undefined,
  focusedSeatId: string | undefined,
  seatNames?: ReadonlyMap<string, string>,
): readonly DisplaySeatCounter[] {
  if (!visibleObjects?.length || !seatId || !focusedSeatId || seatId === focusedSeatId) {
    return [];
  }
  const seatLabel = seatNames?.get(seatId) ?? "Player";
  const focusedLabel = seatNames?.get(focusedSeatId) ?? "Player";
  const items: DisplaySeatCounter[] = [];

  const dealtHits = collectCommanderDamage(visibleObjects, seatId, focusedSeatId);
  if (dealtHits.length > 0) {
    const highest = dealtHits[0]!.amount;
    const breakdown = dealtHits
      .map((entry) => `${entry.commanderName} ${entry.amount}/${COMMANDER_DAMAGE_LETHAL}`)
      .join(" · ");
    items.push({
      key: "commander-dealt",
      label: "Commander damage dealt",
      count: `${highest}/${COMMANDER_DAMAGE_LETHAL}`,
      tone: highest >= COMMANDER_DAMAGE_DANGER ? "commander-danger" : "commander",
      direction: "dealt",
      detail: `${focusedLabel} dealt ${breakdown} commander damage to ${seatLabel}`,
    });
  }

  const takenHits = collectCommanderDamage(visibleObjects, focusedSeatId, seatId);
  if (takenHits.length > 0) {
    const highest = takenHits[0]!.amount;
    const breakdown = takenHits
      .map((entry) => `${entry.commanderName} ${entry.amount}/${COMMANDER_DAMAGE_LETHAL}`)
      .join(" · ");
    items.push({
      key: "commander-taken",
      label: "Commander damage taken",
      count: `${highest}/${COMMANDER_DAMAGE_LETHAL}`,
      tone: highest >= COMMANDER_DAMAGE_DANGER ? "commander-danger" : "commander",
      direction: "taken",
      detail: `${seatLabel} dealt ${breakdown} commander damage to ${focusedLabel}`,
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
  }[];
}

/** The pool already includes restricted mana. Keep exact counts for both the strip and its accessible label. */
export function collectSeatResources(
  player: Pick<Seat, "counters" | "poison" | "manaPool" | "eliminated"> & {
    readonly seatId?: string;
  },
  visibleObjects?: readonly PlayerSnapshot["visibleObjects"][number][],
  focusedSeatId?: string,
  seatNames?: ReadonlyMap<string, string>,
): SeatResources {
  if (player.eliminated) return { commanderDamage: [], counters: [], mana: [] };
  const counters: DisplaySeatCounter[] = [...collectPlayerCounters(player)];
  const commanderDamage = collectRelativeCommanderDamage(
    visibleObjects,
    player.seatId,
    focusedSeatId,
    seatNames,
  );
  return {
    commanderDamage,
    counters,
    mana: player.manaPool
      .filter(({ amount }) => isPositiveCount(amount))
      .map(({ color, amount }) => ({ ...manaSymbols[color], count: amount })),
  };
}
