import { type DivisionAmount, validDivision } from "@spellwake/application-contracts";
import {
  assignRequiredManaSpend,
  playerCounterKindKey,
  playerTargetKey,
  satisfiesManaSpend,
  type PlayerCounterKind,
  playerPromptNameSchema,
  validTargetSlots,
  type PlayerChoice,
  type PlayerDomain,
  type PlayerPayment,
  type PlayerTarget,
} from "@spellwake/application-contracts";
import { moved } from "./card-order";
export { moved };

/**
 * Answers a player builds up before sending: an order, a set of targets,
 * counters to remove, damage to prevent and a trigger's modes. Each draft
 * only ever holds what the game would accept, so the answer needs no second
 * check when it is sent.
 */
type Domain<Kind extends PlayerDomain["kind"]> = Extract<
  PlayerDomain,
  { kind: Kind }
>;
type Reply<Kind extends PlayerChoice["kind"]> = Extract<
  PlayerChoice,
  { kind: Kind }
>;
type CounterKind = Domain<"counter-removal">["available"][number]["kind"];

const has = (targets: readonly PlayerTarget[], target: PlayerTarget): boolean =>
  targets.some((other) => playerTargetKey(other) === playerTargetKey(target));

/** A chosen set of targets with one added or taken away, never past the most allowed. */
export function toggledTarget(
  domain: Domain<"target-list">,
  chosen: readonly PlayerTarget[],
  target: PlayerTarget,
): PlayerTarget[] {
  if (!has(domain.targets, target)) return [...chosen];
  if (has(chosen, target))
    return chosen.filter(
      (other) => playerTargetKey(other) !== playerTargetKey(target),
    );
  return chosen.length < Number(domain.maximum)
    ? [...chosen, target]
    : [...chosen];
}
export const targetListReady = (
  domain: Domain<"target-list">,
  chosen: readonly PlayerTarget[],
): boolean =>
  chosen.length >= Number(domain.minimum) &&
  chosen.length <= Number(domain.maximum);

/** Counters to remove, keyed by canonical counter kind key. */
export type CounterDraft = Readonly<Record<string, number>>;
const counterTotal = (draft: CounterDraft): number =>
  Object.values(draft).reduce((sum, count) => sum + count, 0);
function counterKindFromKey(key: string): PlayerCounterKind {
  if (key.startsWith("pt-delta:")) {
    const [power, toughness] = key.slice("pt-delta:".length).split("/").map(Number);
    return { "pt-delta": { power: power ?? 0, toughness: toughness ?? 0 } };
  }
  if (key.startsWith("custom:")) {
    return { custom: key.slice("custom:".length) };
  }
  return key as PlayerCounterKind;
}
/** One more or one fewer of a kind, within what the permanent has and the most that may go. */
export function counterStep(
  domain: Domain<"counter-removal">,
  draft: CounterDraft,
  kind: CounterKind,
  delta: 1 | -1,
): CounterDraft {
  const key = playerCounterKindKey(kind);
  const available =
    domain.available.find((entry) => playerCounterKindKey(entry.kind) === key)?.count ?? 0;
  const current = draft[key] ?? 0;
  const next = current + delta;
  if (next < 0 || next > available) return draft;
  if (delta > 0 && counterTotal(draft) >= domain.maximum) return draft;
  return { ...draft, [key]: next };
}
export const counterLeft = (
  domain: Domain<"counter-removal">,
  draft: CounterDraft,
): number => domain.maximum - counterTotal(draft);
export function counterReply(draft: CounterDraft): Reply<"counter-removal"> {
  return {
    kind: "counter-removal",
    counters: Object.entries(draft)
      .filter((entry): entry is [string, number] => (entry[1] ?? 0) > 0)
      .map(([key, count]) => ({ kind: counterKindFromKey(key), count })),
  };
}

/** Damage to prevent, by attempt. */
export type PreventionDraft = Readonly<Record<string, number>>;
const preventionTotal = (draft: PreventionDraft): number =>
  Object.values(draft).reduce((sum, amount) => sum + amount, 0);
/** How much of the required amount is still to be placed. */
export const preventionLeft = (
  domain: Domain<"prevention">,
  draft: PreventionDraft,
): number => Number(domain.required) - preventionTotal(draft);
/** One more or one fewer on an attempt, within its own most and the amount required. */
export function preventionStep(
  domain: Domain<"prevention">,
  draft: PreventionDraft,
  attempt: string,
  delta: 1 | -1,
): PreventionDraft {
  const most = Number(
    domain.attempts.find((entry) => entry.attempt === attempt)?.maximum ?? 0,
  );
  const next = (draft[attempt] ?? 0) + delta;
  if (next < 0 || next > most) return draft;
  if (delta > 0 && preventionLeft(domain, draft) <= 0) return draft;
  return { ...draft, [attempt]: next };
}
export function preventionReply(draft: PreventionDraft): Reply<"prevention"> {
  return {
    kind: "prevention",
    allocations: Object.entries(draft)
      .filter(([, amount]) => amount > 0)
      .map(([attempt, amount]) => ({ attempt, amount: String(amount) })),
  };
}

/** A trigger's chosen modes in the order chosen, each with its targets. */
export type ModesDraft = readonly {
  mode: number;
  targets: readonly PlayerTarget[];
}[];
type OfferedMode = Domain<"trigger-modes">["modes"][number];
/** How many targets a mode takes: none, exactly one, or a range. */
export const modeRange = (mode: OfferedMode): [number, number] =>
  mode.multiple ?? (mode.targetRequired ? [1, 1] : [0, 0]);

/** Undo one occurrence without disturbing targets on earlier picks. */
export function removedMode(draft: ModesDraft, index: number): ModesDraft {
  const last = draft.findLastIndex((entry) => entry.mode === index);
  return draft.filter((_, position) => position !== last);
}

/** A repeatable mode adds a fresh occurrence. A single-use mode toggles. */
export function toggledMode(
  domain: Domain<"trigger-modes">,
  draft: ModesDraft,
  index: number,
): ModesDraft {
  if (
    !(domain.allowRepeat && domain.maximum > 1) &&
    draft.some((entry) => entry.mode === index)
  )
    return removedMode(draft, index);
  if (
    !domain.modes.some((mode) => mode.index === index) ||
    draft.length >= domain.maximum
  )
    return draft;
  return [...draft, { mode: index, targets: [] }];
}
/** Distinct targets apply across all occurrences, including repeats of one mode. */
export function modeTargetOpen(
  domain: Domain<"trigger-modes">,
  draft: ModesDraft,
  index: number,
  target: PlayerTarget,
  position = draft.findIndex((entry) => entry.mode === index),
): boolean {
  const mode = domain.modes.find((offered) => offered.index === index);
  const entry = draft[position];
  if (!mode || entry?.mode !== index || !has(mode.targets, target))
    return false;
  if (has(entry.targets, target)) return true;
  const [, most] = modeRange(mode);
  return (
    (most === 1 || entry.targets.length < most) &&
    (!domain.distinctTargets ||
      !draft.some((other) => has(other.targets, target)))
  );
}
/** A chosen mode's target set or cleared. A single-target mode swaps its target. */
export function toggledModeTarget(
  domain: Domain<"trigger-modes">,
  draft: ModesDraft,
  index: number,
  target: PlayerTarget,
  position = draft.findIndex((entry) => entry.mode === index),
): ModesDraft {
  const mode = domain.modes.find((offered) => offered.index === index);
  if (!mode || !modeTargetOpen(domain, draft, index, target, position))
    return draft;
  const [, most] = modeRange(mode);
  return draft.map((entry, at) => {
    if (at !== position) return entry;
    if (has(entry.targets, target))
      return {
        ...entry,
        targets: entry.targets.filter(
          (other) => playerTargetKey(other) !== playerTargetKey(target),
        ),
      };
    if (most === 1) return { ...entry, targets: [target] };
    return { ...entry, targets: [...entry.targets, target] };
  });
}
export function modesReady(
  domain: Domain<"trigger-modes">,
  draft: ModesDraft,
): boolean {
  const used = new Set<string>();
  return (
    draft.length >= domain.minimum &&
    draft.length <= domain.maximum &&
    (domain.allowRepeat ||
      new Set(draft.map((entry) => entry.mode)).size === draft.length) &&
    draft.every((entry) => {
      const mode = domain.modes.find((offered) => offered.index === entry.mode);
      if (!mode) return false;
      const [least, most] = modeRange(mode);
      if (entry.targets.length < least || entry.targets.length > most)
        return false;
      if (!domain.distinctTargets) used.clear();
      for (const target of entry.targets) {
        const key = playerTargetKey(target);
        if (used.has(key) || !has(mode.targets, target)) return false;
        used.add(key);
      }
      return true;
    })
  );
}
export function modesReply(
  domain: Domain<"trigger-modes">,
  draft: ModesDraft,
): Reply<"trigger-modes"> {
  return {
    kind: "trigger-modes",
    modes: draft.map((entry) => {
      const mode = domain.modes.find((offered) => offered.index === entry.mode);
      // A mode that takes a range names its targets as a list; any other names one or none.
      return mode?.multiple
        ? { mode: entry.mode, target: null, targets: [...entry.targets] }
        : { mode: entry.mode, target: entry.targets[0] ?? null };
    }),
  };
}

/** The engine prices the declaration. Apply the same allocation controls
 * as other payments, leaving white mana available for mandatory symbols. */
export function combatManaQuote(
  domain: Domain<"attack-cost">,
  pool: readonly { color: string; amount: number }[],
  lifeSymbols: number,
): Domain<"payment"> | null {
  const phyrexian = Number(domain.whitePhyrexian);
  const total = Number(domain.generic) + phyrexian - lifeSymbols;
  if (!Number.isSafeInteger(total) || !Number.isSafeInteger(lifeSymbols) ||
      !Number.isSafeInteger(phyrexian) || lifeSymbols < 0 || lifeSymbols > phyrexian) return null;
  const white = phyrexian - lifeSymbols;
  const maximumSpend = pool.filter(({ amount }) => amount > 0)
    .map(({ color, amount }) => ({ color: color as ManaColor, amount: String(Math.min(total, amount)) }))
    .sort((a, b) => Number(a.color === "white") - Number(b.color === "white"));
  return {
    kind: "payment", allowDecline: true, total: String(total),
    minimumSpend: white ? [{ color: "white", amount: String(white) }] : [],
    maximumSpend,
    ...(domain.manaSpend ? { manaSpend: domain.manaSpend } : {}),
  };
}

export function attackCostPayment(
  domain: Domain<"attack-cost">,
  pool: readonly { color: string; amount: number }[],
  lifeSymbols: number,
  allocation?: PaymentDraft,
): Reply<"pay-attack-cost"> | null {
  const quote = combatManaQuote(domain, pool, lifeSymbols);
  if (!quote) return null;
  const draft = allocation ?? initialPaymentDraft(quote);
  if (!paymentReady(quote, draft)) return null;
  const { payment } = paymentReply(draft);
  if (Number(domain.whitePhyrexian) > lifeSymbols) {
    payment.spend.sort((a, b) => Number(b.color === "white") - Number(a.color === "white"));
  }
  return { kind: "pay-attack-cost", lifeSymbols: String(lifeSymbols), payment };
}

export type ManaColor = PlayerPayment["spend"][number]["color"];
export type ColoredMana = Exclude<ManaColor, "colourless">;

/** Parse a canonical decimal integer string (signed) for rules-integer domains. */
export function parseRulesInteger(raw: string): bigint | null {
  const trimmed = raw.trim();
  if (!/^-?\d+$/.test(trimmed)) return null;
  try {
    return BigInt(trimmed);
  } catch {
    return null;
  }
}

/** Parse a non-negative integer string for X-cost inputs. */
export function parseRulesCount(raw: string): bigint | null {
  const parsed = parseRulesInteger(raw);
  return parsed !== null && parsed >= 0n ? parsed : null;
}

/* -------------------------------------------------------------------------- */
/*  prompt-choice (all sub-domains and categories)                            */
/* -------------------------------------------------------------------------- */

export type PromptCategory = Domain<"prompt-choice">["category"];
export type PromptDomain = Domain<"prompt-choice">["prompt"];
export type PromptSubDomain<Kind extends PromptDomain["kind"]> = Extract<
  PromptDomain,
  { kind: Kind }
>;

const PROMPT_CATEGORY_LABELS: Record<PromptCategory, string | null> = {
  generic: null,
  "life-redistribution": "Redistribute life",
  "source-chosen-permanent": "Choose a permanent",
  guess: "Guess",
  modal: "Modal Choice",
  "villainous-choice": "Villainous Choice",
  dilemma: "Dilemma",
  vote: "Vote",
  "pile-split": "Pile Split",
  search: "Search",
  tribute: "Tribute",
  clash: "Clash",
  "tabletop-honor-system": "Tabletop Honor System",
  subgame: "Subgame",
  "physical-flip": "Physical Flip",
  custom: "Custom",
};

export function promptCategoryLabel(category: PromptCategory): string | null {
  return PROMPT_CATEGORY_LABELS[category];
}

export function promptObjectsToggle(
  prompt: PromptSubDomain<"objects">,
  chosen: readonly string[],
  handle: string,
): string[] {
  if (!prompt.candidates.includes(handle)) return [...chosen];
  if (chosen.includes(handle)) return chosen.filter((item) => item !== handle);
  const max = Number(prompt.maximum);
  if (chosen.length >= max) {
    if (max === 1) return [handle];
    return [...chosen];
  }
  return [...chosen, handle];
}

export function promptObjectsReady(
  prompt: PromptSubDomain<"objects">,
  chosen: readonly string[],
): boolean {
  return (
    BigInt(chosen.length) >= BigInt(prompt.minimum) &&
    BigInt(chosen.length) <= BigInt(prompt.maximum) &&
    new Set(chosen).size === chosen.length &&
    chosen.every((handle) => prompt.candidates.includes(handle))
  );
}

export function promptObjectsReply(
  chosen: readonly string[],
): Reply<"prompt-choice"> {
  return {
    kind: "prompt-choice",
    reply: { kind: "objects", objects: [...chosen] },
  };
}

export function promptTargetsToggle(
  prompt: PromptSubDomain<"targets">,
  chosen: readonly PlayerTarget[],
  target: PlayerTarget,
): PlayerTarget[] {
  if (!has(prompt.candidates, target)) return [...chosen];
  const key = playerTargetKey(target);
  if (has(chosen, target)) {
    return chosen.filter((item) => playerTargetKey(item) !== key);
  }
  const max = Number(prompt.maximum);
  if (chosen.length >= max) {
    if (max === 1) return [target];
    return [...chosen];
  }
  return [...chosen, target];
}

export function promptTargetsReady(
  prompt: PromptSubDomain<"targets">,
  chosen: readonly PlayerTarget[],
): boolean {
  const keys = new Set(chosen.map(playerTargetKey));
  return (
    BigInt(chosen.length) >= BigInt(prompt.minimum) &&
    BigInt(chosen.length) <= BigInt(prompt.maximum) &&
    keys.size === chosen.length &&
    chosen.every((target) => has(prompt.candidates, target))
  );
}

export function promptTargetsReply(
  chosen: readonly PlayerTarget[],
): Reply<"prompt-choice"> {
  return {
    kind: "prompt-choice",
    reply: { kind: "targets", targets: [...chosen] },
  };
}

export function promptPlayersToggle(
  prompt: PromptSubDomain<"players">,
  chosen: readonly string[],
  seatId: string,
): string[] {
  if (!prompt.seats.includes(seatId)) return [...chosen];
  if (chosen.includes(seatId)) return chosen.filter((item) => item !== seatId);
  if (chosen.length >= prompt.maximum) {
    if (prompt.maximum === 1) return [seatId];
    return [...chosen];
  }
  return [...chosen, seatId];
}

export function promptPlayersReady(
  prompt: PromptSubDomain<"players">,
  chosen: readonly string[],
): boolean {
  return (
    chosen.length >= prompt.minimum &&
    chosen.length <= prompt.maximum &&
    new Set(chosen).size === chosen.length &&
    chosen.every((seat) => prompt.seats.includes(seat))
  );
}

export function promptPlayersReply(
  chosen: readonly string[],
): Reply<"prompt-choice"> {
  return {
    kind: "prompt-choice",
    reply: { kind: "players", seats: [...chosen] },
  };
}

export function promptOptionsToggle(
  prompt: PromptSubDomain<"options">,
  chosen: readonly string[],
  handle: string,
): string[] {
  if (!prompt.options.some((opt) => opt.handle === handle)) return [...chosen];
  if (!prompt.allowRepeat) {
    if (chosen.includes(handle)) return chosen.filter((item) => item !== handle);
    if (chosen.length >= prompt.maximum) {
      if (prompt.maximum === 1) return [handle];
      return [...chosen];
    }
    return [...chosen, handle];
  }
  return chosen.length < prompt.maximum ? [...chosen, handle] : [...chosen];
}

export function promptOptionsStep(
  prompt: PromptSubDomain<"options">,
  chosen: readonly string[],
  handle: string,
  delta: 1 | -1,
): string[] {
  if (!prompt.options.some((opt) => opt.handle === handle)) return [...chosen];
  if (delta > 0) {
    if (chosen.length >= prompt.maximum) return [...chosen];
    if (!prompt.allowRepeat && chosen.includes(handle)) return [...chosen];
    return [...chosen, handle];
  }
  const index = chosen.lastIndexOf(handle);
  if (index === -1) return [...chosen];
  const next = [...chosen];
  next.splice(index, 1);
  return next;
}

export function promptOptionsReady(
  prompt: PromptSubDomain<"options">,
  chosen: readonly string[],
): boolean {
  return (
    chosen.length >= prompt.minimum &&
    chosen.length <= prompt.maximum &&
    (prompt.allowRepeat || new Set(chosen).size === chosen.length) &&
    chosen.every((handle) => prompt.options.some((opt) => opt.handle === handle))
  );
}

export function promptOptionsReply(
  chosen: readonly string[],
): Reply<"prompt-choice"> {
  return {
    kind: "prompt-choice",
    reply: { kind: "options", options: [...chosen] },
  };
}

export function promptNumberReady(
  prompt: PromptSubDomain<"number">,
  raw: string,
): boolean {
  const value = parseRulesInteger(raw);
  if (value === null) return false;
  return value >= BigInt(prompt.minimum) && value <= BigInt(prompt.maximum);
}

export function promptNumberReply(raw: string): Reply<"prompt-choice"> {
  const parsed = parseRulesInteger(raw);
  return {
    kind: "prompt-choice",
    reply: { kind: "number", value: (parsed ?? 0n).toString() },
  };
}

export function promptCardNameReady(raw: string): boolean {
  const trimmed = raw.trim();
  return playerPromptNameSchema.safeParse(trimmed).success;
}

export function promptCardNameReply(raw: string): Reply<"prompt-choice"> {
  return {
    kind: "prompt-choice",
    reply: { kind: "card-name", name: raw.trim() },
  };
}

export function promptTextReady(
  prompt: PromptSubDomain<"text" | "artist" | "artist-excluding">,
  raw: string,
): boolean {
  const trimmed = raw.trim();
  if (trimmed.length < 1 || trimmed.length > 1024 || trimmed.includes("\0")) {
    return false;
  }
  if (prompt.kind === "artist-excluding") {
    return trimmed.toLowerCase() !== prompt.excluded.trim().toLowerCase();
  }
  return true;
}

export function promptTextReply(raw: string): Reply<"prompt-choice"> {
  return {
    kind: "prompt-choice",
    reply: { kind: "text", value: raw.trim() },
  };
}

/** Partition assignment: candidate handle -> pile index (0..pileCount-1). */
export type PromptPartitionDraft = Readonly<Record<string, number>>;

export function initialPromptPartitionDraft(
  prompt: PromptSubDomain<"partition">,
): PromptPartitionDraft {
  const draft: Record<string, number> = {};
  prompt.candidates.forEach((handle, index) => {
    draft[handle] = index % prompt.pileCount;
  });
  return draft;
}

export function promptPartitionAssign(
  prompt: PromptSubDomain<"partition">,
  draft: PromptPartitionDraft,
  handle: string,
  pileIndex: number,
): PromptPartitionDraft {
  if (
    !prompt.candidates.includes(handle) ||
    !Number.isInteger(pileIndex) ||
    pileIndex < 0 ||
    pileIndex >= prompt.pileCount
  ) {
    return draft;
  }
  return { ...draft, [handle]: pileIndex };
}

export function promptPartitionPiles(
  prompt: PromptSubDomain<"partition">,
  draft: PromptPartitionDraft,
): string[][] {
  const piles: string[][] = Array.from({ length: prompt.pileCount }, () => []);
  for (const handle of prompt.candidates) {
    const pileIndex = draft[handle];
    if (
      pileIndex !== undefined &&
      Number.isInteger(pileIndex) &&
      pileIndex >= 0 &&
      pileIndex < prompt.pileCount
    ) {
      piles[pileIndex]!.push(handle);
    }
  }
  return piles;
}

export function promptPartitionReady(
  prompt: PromptSubDomain<"partition">,
  draft: PromptPartitionDraft,
): boolean {
  const piles = promptPartitionPiles(prompt, draft);
  const flat = piles.flat();
  return (
    piles.length === prompt.pileCount &&
    piles.every((pile) => pile.length >= prompt.minPerPile) &&
    flat.length === prompt.candidates.length
  );
}

export function promptPartitionReply(
  prompt: PromptSubDomain<"partition">,
  draft: PromptPartitionDraft,
): Reply<"prompt-choice"> {
  return {
    kind: "prompt-choice",
    reply: { kind: "partition", piles: promptPartitionPiles(prompt, draft) },
  };
}

/** Prompt distribution: candidate handle -> allocated share. */
export type PromptDistributeDraft = Readonly<Record<string, number>>;

export function promptDistributeLeft(
  prompt: PromptSubDomain<"distribute">,
  draft: PromptDistributeDraft,
): number {
  const assigned = prompt.candidates.reduce(
    (sum, handle) => sum + (draft[handle] ?? 0),
    0,
  );
  return prompt.total - assigned;
}

export function promptDistributeStep(
  prompt: PromptSubDomain<"distribute">,
  draft: PromptDistributeDraft,
  handle: string,
  delta: 1 | -1,
): PromptDistributeDraft {
  if (!prompt.candidates.includes(handle)) return draft;
  const current = draft[handle] ?? 0;
  const next = current + delta;
  if (next < 0 || next > 65535) return draft;
  if (delta > 0 && promptDistributeLeft(prompt, draft) <= 0) return draft;
  return { ...draft, [handle]: next };
}

export function promptDistributeReady(
  prompt: PromptSubDomain<"distribute">,
  draft: PromptDistributeDraft,
): boolean {
  return promptDistributeLeft(prompt, draft) === 0;
}

export function promptDistributeReply(
  prompt: PromptSubDomain<"distribute">,
  draft: PromptDistributeDraft,
): Reply<"prompt-choice"> {
  const allocations: [string, number][] = [];
  for (const handle of prompt.candidates) {
    const share = draft[handle] ?? 0;
    if (share > 0) allocations.push([handle, share]);
  }
  return {
    kind: "prompt-choice",
    reply: { kind: "distribution", allocations },
  };
}

/* -------------------------------------------------------------------------- */
/*  distribution                                                              */
/* -------------------------------------------------------------------------- */

/** Amount allocated per target, keyed by `playerTargetKey(target)`. */
export type DistributionDraft = Readonly<Record<string, number>>;

export function distributionLeft(
  domain: Domain<"distribution">,
  draft: DistributionDraft,
): number {
  const assigned = domain.targets.reduce(
    (sum, target) => sum + (draft[playerTargetKey(target)] ?? 0),
    0,
  );
  return Number(domain.required) - assigned;
}

export function distributionStep(
  domain: Domain<"distribution">,
  draft: DistributionDraft,
  target: PlayerTarget,
  delta: 1 | -1,
): DistributionDraft {
  if (!has(domain.targets, target)) return draft;
  const key = playerTargetKey(target);
  const current = draft[key] ?? 0;
  const minPer = Math.max(1, Number(domain.minimumPerTarget));
  const left = distributionLeft(domain, draft);
  if (delta > 0) {
    const step = current === 0 ? minPer : 1;
    if (left < step) return draft;
    return { ...draft, [key]: current + step };
  }
  if (current <= 0) return draft;
  const next = current <= minPer ? 0 : current - 1;
  return { ...draft, [key]: next };
}

export function distributionReady(
  domain: Domain<"distribution">,
  draft: DistributionDraft,
): boolean {
  const minPer = Number(domain.minimumPerTarget);
  return (
    distributionLeft(domain, draft) === 0 &&
    domain.targets.every((target) => {
      const amount = draft[playerTargetKey(target)] ?? 0;
      return amount === 0 || amount >= minPer;
    })
  );
}

export function distributionReply(
  domain: Domain<"distribution">,
  draft: DistributionDraft,
): Reply<"distribution"> {
  const allocations: Reply<"distribution">["allocations"] = [];
  for (const target of domain.targets) {
    const amount = draft[playerTargetKey(target)] ?? 0;
    if (amount > 0) allocations.push({ target, amount: String(amount) });
  }
  return { kind: "distribution", allocations };
}

/* -------------------------------------------------------------------------- */
/*  payment                                                                   */
/* -------------------------------------------------------------------------- */

export type PaymentDraft = Readonly<Partial<Record<ManaColor, number>>>;

const paymentMinOf = (domain: Domain<"payment">, color: ManaColor): number =>
  Number(domain.minimumSpend.find((entry) => entry.color === color)?.amount ?? "0");

const paymentMaxOf = (domain: Domain<"payment">, color: ManaColor): number =>
  Number(domain.maximumSpend.find((entry) => entry.color === color)?.amount ?? "0");

/** Resolution costs spend unrestricted mana. Spell-specific lots remain
 * in the visible pool but cannot fund a triggered payment. */
export function resolutionPool(
  pool: PlayerPayment["spend"],
  restricted: readonly { color: string; amount: string }[] = [],
) {
  return pool.map(({ color, amount }) => ({
    color,
    amount: Math.max(0, Number(amount) - restricted.reduce(
      (sum, lot) => lot.color === color ? sum + Number(lot.amount) : sum, 0,
    )),
  }));
}

/** The rules quote a ceiling for each color. A payment can use only what
 * the player has actually produced, even when the total is affordable. */
export function availablePayment(
  domain: Domain<"payment">, pool: readonly { color: string; amount: number }[],
) {
  const available = new Map(pool.map(p => [p.color, p.amount]));
  const limited = {
    ...domain,
    maximumSpend: domain.maximumSpend.map(entry => ({
      ...entry,
      amount: String(Math.max(0, Math.min(Number(entry.amount), available.get(entry.color) ?? 0))),
    })),
  };
  const generic = Number(domain.total) -
    domain.minimumSpend.reduce((sum, entry) => sum + Number(entry.amount), 0);
  const shortColor = !satisfiesManaSpend(
    domain.minimumSpend,
    limited.maximumSpend,
    domain.manaSpend,
  );
  const flexible = domain.manaSpend
    ? limited.maximumSpend.filter(entry => Number(entry.amount) > 0)
    : limited.maximumSpend.filter(
        entry => Number(entry.amount) > paymentMinOf(domain, entry.color),
      );
  const limitedTotal = limited.maximumSpend.reduce((sum, entry) => sum + Number(entry.amount), 0);
  // With no alternative assignment, the fixed payment is already filled.
  const adjustable = domain.manaSpend
    ? !shortColor && (domain.upTo || (flexible.length > 1 && limitedTotal > Number(domain.total)))
    : generic > 0 && (domain.upTo || (!shortColor && flexible.length > 1 &&
        flexible.reduce((sum, entry) => sum + Number(entry.amount) - paymentMinOf(domain, entry.color), 0) > generic));
  return { limited, generic, shortColor, rows: adjustable ? flexible : [] };
}

export function paymentTotal(draft: PaymentDraft): number {
  return Object.values(draft).reduce((sum, amount) => sum + (amount ?? 0), 0);
}

export function initialPaymentDraft(domain: Domain<"payment">): PaymentDraft {
  const next: Partial<Record<ManaColor, number>> = {};
  if (domain.manaSpend) {
    const avail = new Map<string, number>(
      domain.maximumSpend.map(entry => [entry.color, Number(entry.amount)]),
    );
    const assigned = assignRequiredManaSpend(
      domain.minimumSpend.map(entry => ({ color: entry.color, amount: Number(entry.amount) })),
      avail,
      domain.manaSpend,
    );
    let assignedTotal = 0;
    for (const entry of domain.maximumSpend) {
      const amt = assigned?.get(entry.color) ?? 0;
      next[entry.color] = amt;
      assignedTotal += amt;
    }
    if (!domain.upTo && assigned) {
      let remaining = Number(domain.total) - assignedTotal;
      for (const entry of domain.maximumSpend) {
        if (remaining <= 0) break;
        const current = next[entry.color] ?? 0;
        const room = Number(entry.amount) - current;
        const add = Math.min(remaining, room);
        if (add > 0) {
          next[entry.color] = current + add;
          remaining -= add;
        }
      }
    }
    return next;
  }
  for (const entry of domain.maximumSpend) {
    next[entry.color] = Math.min(Number(entry.amount), paymentMinOf(domain, entry.color));
  }
  if (!domain.upTo) {
    // Reserve the compulsory colors even when they have not been tapped yet.
    let remaining = Number(domain.total) - domain.minimumSpend.reduce((sum, entry) => sum + Number(entry.amount), 0);
    for (const entry of domain.maximumSpend) {
      if (remaining <= 0) break;
      const current = next[entry.color] ?? 0;
      const room = Number(entry.amount) - current;
      const add = Math.min(remaining, room);
      if (add > 0) {
        next[entry.color] = current + add;
        remaining -= add;
      }
    }
  }
  return next;
}

export function paymentStep(
  domain: Domain<"payment">,
  draft: PaymentDraft,
  color: ManaColor,
  delta: 1 | -1,
): PaymentDraft {
  const min = domain.manaSpend ? 0 : paymentMinOf(domain, color);
  const max = paymentMaxOf(domain, color);
  const current = draft[color] ?? min;
  const next = current + delta;
  if (next < min || next > max) return draft;
  if (delta > 0 && paymentTotal(draft) >= Number(domain.total)) return draft;
  return { ...draft, [color]: next };
}

export function paymentReady(
  domain: Domain<"payment">,
  draft: PaymentDraft,
): boolean {
  const sum = paymentTotal(draft);
  const required = Number(domain.total);
  const totalOk = domain.upTo ? sum <= required : sum === required;
  if (Object.entries(draft).some(([color, value]) => !Number.isSafeInteger(value) ||
      (value ?? 0) < 0 || (value && !domain.maximumSpend.some(entry => entry.color === color)))) return false;
  if (!totalOk) return false;
  const offered = Object.entries(draft)
    .filter(([, amount]) => (amount ?? 0) > 0)
    .map(([color, amount]) => ({ color, amount: String(amount) }));
  if (!satisfiesManaSpend(domain.minimumSpend, offered, domain.manaSpend)) return false;
  return domain.maximumSpend.every((entry) => {
    const value = draft[entry.color] ?? 0;
    const min = domain.manaSpend ? 0 : paymentMinOf(domain, entry.color);
    return value >= min && value <= Number(entry.amount);
  });
}

export function paymentReply(draft: PaymentDraft): Reply<"pay"> {
  const spend = (Object.entries(draft) as [ManaColor, number | undefined][])
    .filter(([, amount]) => (amount ?? 0) > 0)
    .map(([color, amount]) => ({ color, amount: String(amount) }));
  return { kind: "pay", payment: { spend } };
}

/* -------------------------------------------------------------------------- */
/*  library-search                                                            */
/* -------------------------------------------------------------------------- */

export type LibrarySearchDraft = {
  selected: string[];
  hand: string | null;
  graveyard: string | null;
  battlefield: boolean;
  colors: Readonly<Record<string, ColoredMana>>;
  reveals: Readonly<Record<string, string | null>>;
};

export function librarySearchMax(domain: Domain<"library-search">): number {
  // The supplied limit may narrow the wire format's cap. A look, for
  // example, can inspect several cards but accepts at most one choice.
  switch (domain.mode) {
    case "hand-batch":
    case "exile-batch":
      return domain.maximum ?? 3;
    case "divide-pile":
      return Math.min(domain.eligible.length, domain.maximum ?? domain.eligible.length);
    case "battlefield-timestamp-order":
      return Math.min(domain.eligible.length, domain.maximum ?? 2);
    case "battlefield-then-hand":
      return Math.min(2, domain.maximum ?? 2);
    case "hand-graveyard":
      return Math.min(2, domain.eligible.length);
    default:
      return Math.min(1, domain.maximum ?? 1);
  }
}

export function initialLibrarySearchDraft(
  domain: Domain<"library-search">,
): LibrarySearchDraft {
  const colors: Record<string, ColoredMana> = {};
  for (const offer of domain.entryColorOffers ?? []) {
    if (offer.colors[0]) colors[offer.object] = offer.colors[0];
  }
  const reveals: Record<string, string | null> = {};
  for (const offer of domain.entryRevealOffers ?? []) {
    reveals[offer.object] = null;
  }
  return {
    selected: [],
    hand: null,
    graveyard: null,
    battlefield: true,
    colors,
    reveals,
  };
}

/** The indices refer to the complete eligible list, regardless of filtering
 * or reordering in the picker. The engine supplies comparison groups. */
export function searchGroupAllowed(domain: Domain<"library-search">, handles: readonly string[]): boolean {
  const rule = domain.restriction;
  if (!rule || handles.length < 2) return true;
  if (rule.groups.length !== domain.eligible.length) return false;
  const seen = new Set<number>();
  for (const handle of handles) {
    const row = rule.groups[domain.eligible.findIndex(option => option.handle === handle)];
    if (!row || (!row.length && rule.kind === "different-powers")) return false;
    for (const id of row) {
      if (seen.has(id)) return false;
      seen.add(id);
    }
  }
  return true;
}

export function librarySearchToggle(
  domain: Domain<"library-search">,
  draft: LibrarySearchDraft,
  handle: string,
): LibrarySearchDraft {
  if (!domain.eligible.some((opt) => opt.handle === handle)) return draft;
  const max = librarySearchMax(domain);
  if (draft.selected.includes(handle)) {
    return {
      ...draft,
      selected: draft.selected.filter((item) => item !== handle),
    };
  }
  if (draft.selected.length >= max) {
    if (max === 1 && domain.mode !== "divide-pile") return { ...draft, selected: [handle] };
    return draft;
  }
  const selected = [...draft.selected, handle];
  return searchGroupAllowed(domain, selected) ? { ...draft, selected } : draft;
}

export function librarySearchSetHandGraveyard(
  domain: Domain<"library-search">,
  draft: LibrarySearchDraft,
  slot: "hand" | "graveyard",
  handle: string,
): LibrarySearchDraft {
  if (!domain.eligible.some((opt) => opt.handle === handle)) return draft;
  if (slot === "hand") {
    const nextHand = draft.hand === handle ? null : handle;
    const nextGraveyard = draft.graveyard === nextHand ? null : draft.graveyard;
    return { ...draft, hand: nextHand, graveyard: nextGraveyard };
  }
  const nextGraveyard = draft.graveyard === handle ? null : handle;
  const nextHand = draft.hand === nextGraveyard ? null : draft.hand;
  return { ...draft, hand: nextHand, graveyard: nextGraveyard };
}

export function librarySearchEntering(
  domain: Domain<"library-search">,
  draft: LibrarySearchDraft,
): string[] {
  return domain.mode === "battlefield-then-hand"
    ? draft.selected.slice(0, 1)
    : draft.selected;
}

export function librarySearchReady(
  domain: Domain<"library-search">,
  draft: LibrarySearchDraft,
): boolean {
  if (domain.mode === "hand-graveyard") {
    const expected = Math.min(2, domain.eligible.length);
    const chosen = [draft.hand, draft.graveyard].filter(
      (value): value is string => value !== null,
    );
    return (
      chosen.length === expected &&
      searchGroupAllowed(domain, chosen) &&
      (chosen.length === 0 || draft.hand !== null) &&
      new Set(chosen).size === chosen.length
    );
  }
  const max = librarySearchMax(domain);
  if (draft.selected.length > max || !searchGroupAllowed(domain, draft.selected)) return false;
  if (domain.required) {
    const minimum = domain.mode === "battlefield-timestamp-order" && domain.maximum !== undefined ? max : 1;
    if (draft.selected.length < minimum) return false;
  }
  if (new Set(draft.selected).size !== draft.selected.length ||
      draft.selected.some((handle) => !domain.eligible.some((option) => option.handle === handle))) return false;
  if (domain.mode === "battlefield-or-hand") return true;
  const entering = librarySearchEntering(domain, draft);
  for (const offer of domain.entryColorOffers ?? []) {
    if (entering.includes(offer.object)) {
      const chosenColor = draft.colors[offer.object];
      if (!chosenColor || !offer.colors.includes(chosenColor)) return false;
    }
  }
  for (const offer of domain.entryRevealOffers ?? []) {
    if (entering.includes(offer.object)) {
      const chosenCard = draft.reveals[offer.object] ?? null;
      if (chosenCard !== null && !offer.cards.includes(chosenCard)) return false;
    }
  }
  return true;
}

export function librarySearchReply(
  domain: Domain<"library-search">,
  draft: LibrarySearchDraft,
): PlayerChoice {
  if (domain.mode === "hand-graveyard") {
    return {
      kind: "search-hand-graveyard",
      hand: draft.hand,
      graveyard: draft.graveyard,
    };
  }
  if (domain.mode === "battlefield-or-hand") {
    const object = draft.selected[0] ?? null;
    return {
      kind: "search-to-destination",
      object,
      battlefield: object !== null && draft.battlefield,
    };
  }
  const entering = librarySearchEntering(domain, draft);
  const matchingColors = (domain.entryColorOffers ?? [])
    .filter((offer) => entering.includes(offer.object))
    .map((offer) => ({
      object: offer.object,
      color: draft.colors[offer.object] ?? offer.colors[0]!,
    }));
  const matchingReveals = (domain.entryRevealOffers ?? [])
    .filter((offer) => entering.includes(offer.object))
    .map((offer) => ({
      object: offer.object,
      card: draft.reveals[offer.object] ?? null,
    }));
  if (matchingReveals.length > 0) {
    return {
      kind: "search-with-entry-choices",
      objects: [...draft.selected],
      colors: matchingColors,
      reveals: matchingReveals,
    };
  }
  if (matchingColors.length > 0) {
    return {
      kind: "search-with-entry-colors",
      objects: [...draft.selected],
      colors: matchingColors,
    };
  }
  return { kind: "objects", objects: [...draft.selected] };
}

export type LibraryTopDraft = { top: string[]; other: string[] };

export function initialLibraryTopDraft(domain: Domain<"library-top">): LibraryTopDraft {
  return { top: domain.inspected.map(({ handle }) => handle), other: [] };
}

/** Keep each ordered pile intact when another card changes destinations. */
export function moveLibraryTopCard(
  draft: LibraryTopDraft,
  pile: keyof LibraryTopDraft,
  index: number,
  move: "earlier" | "later" | "transfer",
  insertAt?: number,
): LibraryTopDraft {
  const source = draft[pile];
  const handle = source[index];
  if (handle === undefined) return draft;
  if (move !== "transfer") {
    return { ...draft, [pile]: moved(source, index, index + (move === "earlier" ? -1 : 1)) };
  }
  const destination = pile === "top" ? "other" : "top";
  const receiving = [...draft[destination]];
  if (insertAt !== undefined && (!Number.isInteger(insertAt) || insertAt < 0 || insertAt > receiving.length))
    return draft;
  receiving.splice(insertAt ?? receiving.length, 0, handle);
  return {
    ...draft,
    [pile]: source.filter((_, i) => i !== index),
    [destination]: receiving,
  };
}

/** Scry uses draw order in both piles. Surveil chooses graveyard members only. */
export function libraryTopReply(
  draft: LibraryTopDraft,
  surveil: boolean,
): Reply<"scry"> | Reply<"surveil"> {
  return surveil
    ? { kind: "surveil", top: draft.top, graveyard: draft.other }
    : { kind: "scry", top: draft.top, bottom: draft.other };
}

/* -------------------------------------------------------------------------- */
/*  Cast-on-resolution domains                                                */
/* -------------------------------------------------------------------------- */

export type CastFaceDomain = Extract<
  PlayerDomain,
  {
    kind:
      | "impulse-cast"
      | "madness-cast"
      | "suspended-cast"
      | "rebound-cast"
      | "cascade-cast";
  }
>;

export type ResolutionCastDraft = {
  target: PlayerTarget | null;
  chosenX: string;
  useAlternative: boolean;
  fixedTargets: (PlayerTarget | null)[];
  permanentTargets: PlayerTarget[];
  slotTargets: PlayerTarget[][];
  targetDivision: DivisionAmount[];
  modes: ModesDraft;
  entwine?: boolean;
  hybridChoices: ("first" | "second" | "third")[];
};

export function initialCastDraft(face: CastFaceDomain): ResolutionCastDraft {
  return {
    target: null,
    chosenX: "0",
    useAlternative: false,
    fixedTargets:
      face.kind === "impulse-cast" && face.fixedTargets
        ? face.fixedTargets.map((slot) => (slot.length === 1 ? slot[0]! : null))
        : [],
    permanentTargets: [],
    slotTargets: face.targetSlots?.map(() => []) ?? [],
    targetDivision: [],
    modes: [],
    entwine: false,
    hybridChoices:
      face.kind === "impulse-cast" && face.hybridSymbols
        ? face.hybridSymbols.map(() => "first")
        : [],
  };
}

export function castFacePrice(
  face: CastFaceDomain,
  draft: Pick<ResolutionCastDraft, "chosenX" | "hybridChoices" | "useAlternative"> & {
    entwine?: boolean;
  },
) {
  if (face.kind !== "madness-cast" && face.kind !== "impulse-cast") return null;
  const useAlt = face.kind === "impulse-cast" && draft.useAlternative && !!face.alternativePrice;
  const price = useAlt && face.alternativePrice ? face.alternativePrice : face;
  let generic = Number(price.generic);
  const offset = useAlt ? face.alternativePrice?.genericOffset : face.genericOffset;
  if (offset !== undefined) {
    generic += Number(offset);
  }
  const multiplier = face.allowsX ? (price.xManaSymbols ?? face.xManaSymbols ?? 1) : 0;
  if (multiplier > 0) generic += multiplier * Number(parseRulesCount(draft.chosenX) ?? 0n);
  const amounts = new Map(price.required.map(({ color, amount }) => [color, Number(amount)]));
  if (face.kind === "impulse-cast" && !draft.useAlternative) {
    // Printed prices already contain the first side of every hybrid symbol.
    for (const [i, symbol] of (face.hybridSymbols ?? []).entries()) {
      const side = draft.hybridChoices[i] ?? "first";
      if (side === "first") continue;
      amounts.set(symbol.first, (amounts.get(symbol.first) ?? 0) - 1);
      if (side === "third" || symbol.secondIsLife) continue;
      const color = symbol.alternateColor;
      if (color) amounts.set(color, (amounts.get(color) ?? 0) + 1);
      else generic += 2;
    }
  }
  if (
    face.kind === "impulse-cast" &&
    !(draft.useAlternative && face.alternativeTargetless) &&
    draft.entwine &&
    face.modes?.entwineIndex !== undefined &&
    face.modes.entwinePrice
  ) {
    generic += Number(face.modes.entwinePrice.generic);
    for (const { color, amount } of face.modes.entwinePrice.required) {
      amounts.set(color, (amounts.get(color) ?? 0) + Number(amount));
    }
  }
  generic = Math.max(0, generic);
  const required = [...amounts].filter(([, amount]) => amount > 0);
  if (face.minimumTotal !== undefined) {
    const minTotal = Number(face.minimumTotal);
    const reqTotal = required.reduce((sum, [, amt]) => sum + amt, 0);
    if (generic + reqTotal < minTotal) {
      generic += minTotal - (generic + reqTotal);
    }
  }
  return generic || required.length ? { generic, required } : null;
}

export function castFacePayment(
  face: CastFaceDomain,
  pool: readonly { color: string; amount: number }[],
  useAlternative: boolean,
  draft?: Pick<ResolutionCastDraft, "chosenX" | "hybridChoices"> & {
    entwine?: boolean;
  },
  restricted: readonly { color: string; amount: number }[] = [],
): PlayerPayment | null {
  const price = castFacePrice(face, { ...(draft ?? initialCastDraft(face)), useAlternative });
  if (!price) return null;
  let { generic } = price;
  const restrictedByColor = new Map<string, number>();
  for (const row of restricted) {
    restrictedByColor.set(row.color, (restrictedByColor.get(row.color) ?? 0) + row.amount);
  }
  const left = new Map(pool.map((entry) => [entry.color, entry.amount]));
  const spend = new Map<string, number>();
  const take = (color: string, amount: number): number => {
    const taken = Math.min(amount, left.get(color) ?? 0);
    if (taken > 0) {
      left.set(color, (left.get(color) ?? 0) - taken);
      spend.set(color, (spend.get(color) ?? 0) + taken);
    }
    return taken;
  };
  const policy =
    face.kind === "impulse-cast" || face.kind === "madness-cast"
      ? face.manaSpend
      : undefined;
  const assignedRequired = assignRequiredManaSpend(
    price.required.map(([color, amount]) => ({ color, amount })),
    left,
    policy,
  );
  if (!assignedRequired) return null;
  for (const [color, needed] of assignedRequired) {
    if (take(color, needed) < needed) return null;
  }
  // Spend unrestricted mana for generic costs before touching restricted lots.
  for (const [color, remaining] of left) {
    if (generic <= 0) break;
    const free = Math.max(0, remaining - (restrictedByColor.get(color) ?? 0));
    if (free > 0) generic -= take(color, Math.min(generic, free));
  }
  for (const color of left.keys()) {
    if (generic <= 0) break;
    generic -= take(color, generic);
  }
  if (generic > 0) return null;
  return {
    spend: [...spend].map(([color, amount]) => ({
      color: color as ManaColor,
      amount: String(amount),
    })),
  };
}

export function castFaceReady(
  face: CastFaceDomain,
  draft: ResolutionCastDraft,
): boolean {
  if (face.allowsX && parseRulesCount(draft.chosenX) === null) return false;
  if (face.kind === "impulse-cast" && draft.useAlternative && face.alternativeTargetless) return true;
  if (face.targetSlots) return validTargetSlots(face.targetSlots, draft.slotTargets, draft.targetDivision);
  if (face.kind === "impulse-cast") {
    if (face.fixedTargets) {
      return (
        draft.fixedTargets.length === face.fixedTargets.length &&
        face.fixedTargets.every((slot, index) => {
          const picked = draft.fixedTargets[index];
          return picked !== null && picked !== undefined && has(slot, picked);
        })
      );
    }
    if (face.permanentTargets) {
      return (
        validDivision(draft.targetDivision, draft.permanentTargets.length, face.permanentTargets.divisionTotal) &&
        (face.permanentTargets.divisionTotal === undefined || draft.permanentTargets.length > 0) &&
        new Set(draft.permanentTargets.map(playerTargetKey)).size === draft.permanentTargets.length &&
        draft.permanentTargets.length >= face.permanentTargets.minimum &&
        draft.permanentTargets.length <= face.permanentTargets.maximum &&
        draft.permanentTargets.every((t) =>
          has(face.permanentTargets!.targets, t),
        )
      );
    }
    if (face.modes) {
      const m = face.modes;
      const entwined = Boolean(draft.entwine && m.entwineIndex !== undefined);
      const min = entwined ? m.modes.length : m.minimum;
      const max = entwined ? m.modes.length : m.maximum;
      if (draft.modes.length < min || draft.modes.length > max) {
        return false;
      }
      if (
        !m.allowRepeat &&
        new Set(draft.modes.map((entry) => entry.mode)).size !==
          draft.modes.length
      ) {
        return false;
      }
      return draft.modes.every((entry) => {
        const offered = m.modes.find((opt) => opt.index === entry.mode);
        if (!offered) return false;
        const [least, most] =
          offered.multiple ?? (offered.targetRequired ? [1, 1] : [0, 0]);
        return entry.targets.length >= least && entry.targets.length <= most &&
          entry.targets.every(target => has(offered.targets, target));
      });
    }
  }
  if (face.targetRequired) {
    return draft.target !== null && has(face.targets, draft.target);
  }
  return true;
}

export function castFaceReply(
  face: CastFaceDomain,
  draft: ResolutionCastDraft,
  pool: readonly { color: string; amount: number }[],
  variant?: { face?: "split-left" | "split-right"; adventure?: boolean },
  sources: readonly {
    source: string;
    ability: string;
    output: NonNullable<import("./action-wiring").DecisionManaSource["castMana"]>[number];
  }[] = [],
  restricted: readonly { color: string; amount: number }[] = [],
): PlayerChoice {
  const chosenX = face.allowsX
    ? (parseRulesCount(draft.chosenX) ?? 0n).toString()
    : undefined;
  const available = new Map(pool.map(({ color, amount }) => [color, amount]));
  const manaAbilities = sources.map(({ source, ability, output }) => {
    for (const { color, amount } of output.produces) {
      available.set(color, (available.get(color) ?? 0) + Number(amount));
    }
    return { source, ability, ...(output.chosenColor && { color: output.chosenColor }) };
  });
  const payment = castFacePayment(
    face,
    Array.from(available, ([color, amount]) => ({ color, amount })),
    draft.useAlternative,
    draft,
    restricted,
  );
  const activations = payment && manaAbilities.length ? { manaAbilities } : {};
  const variantFields = variant?.adventure
    ? { adventure: true as const }
    : variant?.face
      ? { face: variant.face }
      : {};

  if (face.kind === "impulse-cast") {
    const targetlessAlt = draft.useAlternative && !!face.alternativeTargetless;
    const entwined = Boolean(
      !targetlessAlt && draft.entwine && face.modes?.entwineIndex !== undefined,
    );
    const base: Reply<"impulse-cast"> = {
      kind: "impulse-cast",
      ...activations,
      ...variantFields,
      ...(chosenX !== undefined ? { chosenX } : {}),
      ...(draft.useAlternative ? { useAlternative: true } : {}),
      ...(entwined && face.modes?.entwineIndex !== undefined
        ? { additional: [{ index: face.modes.entwineIndex, times: "1" }] }
        : {}),
      ...(!draft.useAlternative &&
      face.hybridSymbols?.length &&
      draft.hybridChoices.length === face.hybridSymbols.length
        ? { hybridChoices: [...draft.hybridChoices] }
        : {}),
      ...(!targetlessAlt && face.targetSlots ? { slotTargets: draft.slotTargets } : {}),
      ...(!targetlessAlt && draft.targetDivision.length ? { targetDivision: draft.targetDivision } : {}),
      ...(!targetlessAlt && face.fixedTargets
        ? {
            fixedTargets: draft.fixedTargets.filter(
              (t): t is PlayerTarget => t !== null,
            ),
          }
        : {}),
      ...(!targetlessAlt && face.permanentTargets
        ? { permanentTargets: [...draft.permanentTargets] }
        : {}),
      ...(!targetlessAlt && face.modes
        ? {
            modes: draft.modes.map((entry) => {
              const offered = face.modes!.modes.find(
                (opt) => opt.index === entry.mode,
              );
              return offered?.multiple
                ? {
                    mode: entry.mode,
                    target: null,
                    targets: [...entry.targets],
                  }
                : { mode: entry.mode, target: entry.targets[0] ?? null };
            }),
          }
        : {}),
      target:
        targetlessAlt ||
        face.targetSlots ||
        face.fixedTargets ||
        face.permanentTargets ||
        face.modes
          ? null
          : face.targetRequired
            ? draft.target
            : null,
      payment,
    };
    return base;
  }

  const slotFields = face.targetSlots ? {
    slotTargets: draft.slotTargets,
    ...(draft.targetDivision.length ? { targetDivision: draft.targetDivision } : {}),
  } : {};
  if (face.kind === "madness-cast") {
    return {
      kind: "madness-cast",
      ...activations,
      ...variantFields,
      ...slotFields,
      ...(chosenX !== undefined ? { chosenX } : {}),
      target: face.targetRequired ? draft.target : null,
      payment,
    };
  }

  const kind = face.kind === "suspended-cast" ? "suspend-cast" : face.kind;
  return {
    kind,
    ...variantFields,
    ...slotFields,
    ...(chosenX !== undefined ? { chosenX } : {}),
    target: face.targetRequired ? draft.target : null,
    payment: null,
  };
}
