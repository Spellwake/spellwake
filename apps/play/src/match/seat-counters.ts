import type { PlayerSnapshot } from "@spellwake/application-contracts";

export type SeatCounterTone =
  | "poison"
  | "energy"
  | "experience"
  | "rad"
  | "neutral";

export interface DisplaySeatCounter {
  readonly key: string;
  readonly label: string;
  readonly count: string;
  readonly tone: SeatCounterTone;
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
  readonly counters: readonly DisplaySeatCounter[];
  readonly mana: readonly {
    readonly symbol: string;
    readonly label: string;
    readonly count: string;
  }[];
}

/** The pool already includes restricted mana. Keep exact counts for both the strip and its accessible label. */
export function collectSeatResources(
  player: Pick<Seat, "counters" | "poison" | "manaPool" | "eliminated">,
): SeatResources {
  if (player.eliminated) return { counters: [], mana: [] };
  return {
    counters: collectPlayerCounters(player),
    mana: player.manaPool
      .filter(({ amount }) => isPositiveCount(amount))
      .map(({ color, amount }) => ({ ...manaSymbols[color], count: amount })),
  };
}
