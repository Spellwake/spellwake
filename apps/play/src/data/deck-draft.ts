import { DECK_TEXT_SECTIONS } from "./deck-text";
import {
  formatDeckMetadataHeader,
  type SpellwakeDeckMetadata,
} from "./spellwake-list-format";

export type DeckSection = (typeof DECK_TEXT_SECTIONS)[number];
/** A source's own identity for a card. Preview lists, which know cards by name alone, have none. */
export type CardRef = { definitionId: string; printingId: string | null };
/**
 * One row of a deck being edited. The builder works on names and quantities;
 * `card` rides along untouched so a source can save the exact card it supplied.
 */
export type DeckLine = {
  id: string;
  name: string;
  quantity: string;
  section: DeckSection;
  card?: CardRef;
  /** Open Play custom card revision identity (mutually exclusive with `card`). */
  customCardRevisionId?: string;
};
const row = (
  id: string,
  from: {
    name: string;
    card?: CardRef | undefined;
    customCardRevisionId?: string | undefined;
  },
  section: DeckSection,
): DeckLine => ({
  id,
  name: from.name,
  quantity: "1",
  section,
  ...(from.card ? { card: from.card } : {}),
  ...(from.customCardRevisionId
    ? { customCardRevisionId: from.customCardRevisionId }
    : {}),
});

/** The three ordinary sections the builder edits. Role sections are assigned separately. */
export const BUILDER_SECTIONS = ["main", "sideboard", "considering"] as const;
export type BuilderSection = (typeof BUILDER_SECTIONS)[number];

export type CardFacts = { type: string; manaValue: number | null };
export type DeckGroup = {
  label: string;
  /** Total copies in the group. Quantities are exact, so this is a bigint. */
  count: bigint;
  entries: DeckLine[];
};

const sameCard = (a: string, b: string): boolean =>
  a.trim().replaceAll("’", "'").toLowerCase() ===
  b.trim().replaceAll("’", "'").toLowerCase();

export const copiesOf = (entry: DeckLine): bigint => BigInt(entry.quantity);

/** Total copies in one section. */
export function sectionCount(
  entries: readonly DeckLine[],
  section: BuilderSection,
): bigint {
  return entries
    .filter((entry) => entry.section === section)
    .reduce((total, entry) => total + copiesOf(entry), 0n);
}

const sameLineIdentity = (
  entry: DeckLine,
  name: string,
  customCardRevisionId?: string,
  printingId?: string | null,
): boolean => {
  if (entry.customCardRevisionId || customCardRevisionId) {
    return entry.customCardRevisionId === customCardRevisionId;
  }
  if (!sameCard(entry.name, name)) return false;
  if (printingId !== undefined) {
    return (entry.card?.printingId ?? null) === (printingId ?? null);
  }
  return true;
};

/** Adds one copy to a section, merging into the card's existing row for the same printing. */
export function addCopy(
  entries: readonly DeckLine[],
  name: string,
  section: BuilderSection,
  newId: () => string,
  card?: CardRef,
  customCardRevisionId?: string,
): DeckLine[] {
  const existing = entries.find(
    (entry) =>
      entry.section === section &&
      sameLineIdentity(
        entry,
        name,
        customCardRevisionId,
        card?.printingId !== undefined ? card.printingId : undefined,
      ),
  );
  if (!existing)
    return [...entries, row(newId(), { name, card, customCardRevisionId }, section)];
  return entries.map((entry) =>
    entry === existing
      ? { ...entry, quantity: String(copiesOf(entry) + 1n) }
      : entry,
  );
}

/** Sets a row's copies. Zero or less removes the row. */
export function setCopies(
  entries: readonly DeckLine[],
  entryId: string,
  copies: bigint,
): DeckLine[] {
  if (copies <= 0n) return entries.filter((entry) => entry.id !== entryId);
  return entries.map((entry) =>
    entry.id === entryId ? { ...entry, quantity: String(copies) } : entry,
  );
}

/**
 * Moves every copy of a row to another section. If the same card + printing is
 * already there, the quantities merge into that row and the moved row disappears.
 */
export function moveAll(
  entries: readonly DeckLine[],
  entryId: string,
  to: BuilderSection,
): DeckLine[] {
  const moving = entries.find((entry) => entry.id === entryId);
  if (!moving || moving.section === to) return [...entries];
  const target = entries.find(
    (entry) =>
      entry.section === to &&
      sameLineIdentity(
        entry,
        moving.name,
        moving.customCardRevisionId,
        moving.card?.printingId ?? null,
      ),
  );
  if (!target)
    return entries.map((entry) =>
      entry === moving ? { ...entry, section: to } : entry,
    );
  return entries
    .filter((entry) => entry !== moving)
    .map((entry) =>
      entry === target
        ? { ...entry, quantity: String(copiesOf(entry) + copiesOf(moving)) }
        : entry,
    );
}

export type PrintingCapacity = {
  printingId: string;
  ownedCopies: number | null;
};

/**
 * Counts copies of `printingId` currently committed in active deck sections
 * (excluding `"considering"` maybeboard, matching `activeDeckCopiesOf`).
 */
function usedCopiesOfPrinting(
  entries: readonly DeckLine[],
  printingId: string,
  excludeEntryId?: string,
): bigint {
  let total = 0n;
  for (const entry of entries) {
    if (entry.section === "considering") continue;
    if (excludeEntryId && entry.id === excludeEntryId) continue;
    if (entry.card?.printingId === printingId) {
      total += copiesOf(entry);
    }
  }
  return total;
}

/** Inserts a new spillover/split row right after the last row of the same card in `section`. */
function insertAfterCardGroup(
  entries: DeckLine[],
  newRow: DeckLine,
): DeckLine[] {
  let lastIdx = -1;
  for (let i = 0; i < entries.length; i += 1) {
    const e = entries[i]!;
    if (e.section === newRow.section && sameCard(e.name, newRow.name)) {
      lastIdx = i;
    }
  }
  if (lastIdx < 0) return [...entries, newRow];
  const out = [...entries];
  out.splice(lastIdx + 1, 0, newRow);
  return out;
}

/**
 * Changes the printing of a deck line with smart auto-split and auto-condense:
 * - In Collection mode (for active deck sections, not `considering`), moves as
 *   many copies as are available of `targetPrintingId` (up to owned copies minus
 *   any already committed in active deck sections), keeping remaining copies on
 *   the original printing (or spilling across highest-owned printings if needed).
 * - If the same card + printing already exists in the same section, merges both
 *   rows together automatically.
 * - Never mutates any input `DeckLine` object in place.
 */
export function assignLinePrinting(params: {
  entries: readonly DeckLine[];
  entryId: string;
  definitionId: string;
  targetPrintingId: string;
  mode: "collection" | "open";
  availablePrintings: readonly PrintingCapacity[];
  newId: () => string;
}): { entries: DeckLine[]; selectedEntryId: string } {
  const {
    entries,
    entryId,
    definitionId,
    targetPrintingId,
    mode,
    availablePrintings,
    newId,
  } = params;
  const sourceIdx = entries.findIndex((e) => e.id === entryId);
  if (sourceIdx < 0) return { entries: [...entries], selectedEntryId: entryId };
  const source = entries[sourceIdx]!;
  const currentPrintingId = source.card?.printingId ?? null;
  if (currentPrintingId === targetPrintingId) {
    return { entries: [...entries], selectedEntryId: entryId };
  }

  const enforceCaps = mode === "collection" && source.section !== "considering";
  const totalCopies = copiesOf(source);
  let moveCount = totalCopies;
  if (enforceCaps) {
    const targetInfo = availablePrintings.find(
      (p) => p.printingId === targetPrintingId,
    );
    const owned = targetInfo?.ownedCopies;
    if (owned !== null && owned !== undefined) {
      const usedElsewhere = usedCopiesOfPrinting(
        entries,
        targetPrintingId,
        source.id,
      );
      const remainingCap = BigInt(owned) - usedElsewhere;
      if (remainingCap <= 0n) {
        return { entries: [...entries], selectedEntryId: entryId };
      }
      if (remainingCap < moveCount) {
        moveCount = remainingCap;
      }
    }
  }

  const existingTarget = entries.find(
    (entry) =>
      entry.id !== source.id &&
      entry.section === source.section &&
      sameLineIdentity(
        entry,
        source.name,
        source.customCardRevisionId,
        targetPrintingId,
      ),
  );

  // Full move (no split needed)
  if (moveCount >= totalCopies) {
    if (existingTarget) {
      const merged = entries
        .filter((e) => e.id !== source.id)
        .map((e) =>
          e.id === existingTarget.id
            ? { ...e, quantity: String(copiesOf(e) + totalCopies) }
            : e,
        );
      return { entries: merged, selectedEntryId: existingTarget.id };
    }
    const updated = entries.map((e) =>
      e.id === source.id
        ? { ...e, card: { definitionId, printingId: targetPrintingId } }
        : e,
    );
    return { entries: updated, selectedEntryId: source.id };
  }

  // Partial move (auto-split): keep source row in its original slot for leftover copies
  // (preferring `currentPrintingId` first, then spilling any remainder across highest-owned printings).
  const leftover = totalCopies - moveCount;
  const selectedEntryId = existingTarget ? existingTarget.id : newId();

  // Start with a fresh array where `existingTarget` (if present) gets `+moveCount`
  // and `source` is temporarily removed so we can re-place leftover cleanly in-place.
  let working: DeckLine[] = entries
    .filter((e) => e.id !== source.id)
    .map((e) =>
      existingTarget && e.id === existingTarget.id
        ? { ...e, quantity: String(copiesOf(e) + moveCount) }
        : e,
    );

  // If no existing target row, insert the new split row at `sourceIdx` (will sit right after source once leftover is re-inserted at `sourceIdx`).
  if (!existingTarget) {
    const splitRow: DeckLine = {
      id: selectedEntryId,
      name: source.name,
      quantity: String(moveCount),
      section: source.section,
      card: { definitionId, printingId: targetPrintingId },
    };
    working.splice(Math.min(sourceIdx, working.length), 0, splitRow);
  }

  let remaining = leftover;
  const candidateOrder: PrintingCapacity[] = [];
  if (currentPrintingId) {
    const existingInfo = availablePrintings.find(
      (p) => p.printingId === currentPrintingId,
    );
    candidateOrder.push(
      existingInfo ?? { printingId: currentPrintingId, ownedCopies: null },
    );
  }
  for (const p of availablePrintings) {
    if (p.printingId === targetPrintingId || p.printingId === currentPrintingId) {
      continue;
    }
    candidateOrder.push(p);
  }

  let reusedSourceId = false;
  let insertOffset = 0;
  for (const candidate of candidateOrder) {
    if (remaining <= 0n) break;
    let cap = remaining;
    if (enforceCaps && candidate.ownedCopies !== null) {
      const used = usedCopiesOfPrinting(working, candidate.printingId);
      const avail = BigInt(candidate.ownedCopies) - used;
      if (avail <= 0n) continue;
      if (avail < cap) cap = avail;
    }
    const existingIdx = working.findIndex(
      (e) =>
        e.section === source.section &&
        sameLineIdentity(
          e,
          source.name,
          source.customCardRevisionId,
          candidate.printingId,
        ),
    );
    if (existingIdx >= 0) {
      const prev = working[existingIdx]!;
      working = working.map((e, i) =>
        i === existingIdx ? { ...prev, quantity: String(copiesOf(prev) + cap) } : e,
      );
    } else {
      const id = !reusedSourceId ? source.id : newId();
      reusedSourceId = true;
      const newRow: DeckLine = {
        id,
        name: source.name,
        quantity: String(cap),
        section: source.section,
        card: { definitionId, printingId: candidate.printingId },
      };
      const pos = Math.min(sourceIdx + insertOffset, working.length);
      working = [...working.slice(0, pos), newRow, ...working.slice(pos)];
      insertOffset += 1;
    }
    remaining -= cap;
  }

  // Fallback if total owned copies were somehow less than `leftover` (e.g., stale/unowned card):
  // keep the unallocated remainder on `currentPrintingId` so no copies are ever silently dropped.
  if (remaining > 0n) {
    const existingIdx = working.findIndex(
      (e) =>
        e.section === source.section &&
        sameLineIdentity(
          e,
          source.name,
          source.customCardRevisionId,
          currentPrintingId,
        ),
    );
    if (existingIdx >= 0) {
      const prev = working[existingIdx]!;
      working = working.map((e, i) =>
        i === existingIdx
          ? { ...prev, quantity: String(copiesOf(prev) + remaining) }
          : e,
      );
    } else {
      const newRow: DeckLine = {
        id: !reusedSourceId ? source.id : newId(),
        name: source.name,
        quantity: String(remaining),
        section: source.section,
        card: { definitionId, printingId: currentPrintingId },
      };
      const pos = Math.min(sourceIdx + insertOffset, working.length);
      working = [...working.slice(0, pos), newRow, ...working.slice(pos)];
    }
  }

  return { entries: working, selectedEntryId };
}

/**
 * Allocates `delta > 0` additional copies of a card in `section`, preferring
 * `preferredPrintingId` (and `preferredEntryId` if given) up to owned capacity,
 * then spilling across `availablePrintings` in O(availablePrintings.length) time.
 * Never mutates input `DeckLine` objects in place.
 */
function allocateCopiesWithSpillover(params: {
  entries: readonly DeckLine[];
  name: string;
  section: DeckSection;
  definitionId: string;
  preferredEntryId: string | null;
  preferredPrintingId: string | null;
  customCardRevisionId?: string | undefined;
  delta: bigint;
  mode: "collection" | "open";
  availablePrintings: readonly PrintingCapacity[];
  newId: () => string;
}): { entries: DeckLine[]; added: bigint; touchedEntryId: string | null } {
  const {
    entries,
    name,
    section,
    definitionId,
    preferredEntryId,
    preferredPrintingId,
    customCardRevisionId,
    delta,
    mode,
    availablePrintings,
    newId,
  } = params;
  if (delta <= 0n) {
    return { entries: [...entries], added: 0n, touchedEntryId: preferredEntryId };
  }

  const enforceCaps = mode === "collection" && section !== "considering";
  let working: DeckLine[] = [...entries];
  let remaining = delta;
  let added = 0n;
  let touchedEntryId: string | null = preferredEntryId;

  const candidateOrder: PrintingCapacity[] = [];
  const firstPrintingId =
    preferredPrintingId ?? availablePrintings[0]?.printingId ?? null;
  if (firstPrintingId) {
    const info = availablePrintings.find((p) => p.printingId === firstPrintingId);
    if (info) {
      candidateOrder.push(info);
    } else if (!enforceCaps) {
      candidateOrder.push({ printingId: firstPrintingId, ownedCopies: null });
    }
  }
  for (const p of availablePrintings) {
    if (p.printingId !== firstPrintingId) candidateOrder.push(p);
  }

  for (const candidate of candidateOrder) {
    if (remaining <= 0n) break;
    let take = remaining;
    if (enforceCaps && candidate.ownedCopies !== null) {
      const used = usedCopiesOfPrinting(working, candidate.printingId);
      const avail = BigInt(candidate.ownedCopies) - used;
      if (avail <= 0n) continue;
      if (avail < take) take = avail;
    }

    // Check if another row in `section` ALREADY has `candidate.printingId`.
    const existingMatchIdx = working.findIndex(
      (e) =>
        e.section === section &&
        sameLineIdentity(e, name, customCardRevisionId, candidate.printingId),
    );
    const preferredIdx = preferredEntryId
      ? working.findIndex((e) => e.id === preferredEntryId)
      : -1;
    const preferredRow = preferredIdx >= 0 ? working[preferredIdx] : undefined;

    if (
      preferredRow &&
      preferredRow.card?.printingId === null &&
      candidate.printingId === firstPrintingId
    ) {
      // Promote an unset-printing preferred row onto `firstPrintingId`,
      // merging cleanly if another row already holds `firstPrintingId`.
      if (existingMatchIdx >= 0 && existingMatchIdx !== preferredIdx) {
        const target = working[existingMatchIdx]!;
        const combined = copiesOf(target) + copiesOf(preferredRow) + take;
        working = working
          .filter((_, i) => i !== preferredIdx)
          .map((e) =>
            e.id === target.id ? { ...e, quantity: String(combined) } : e,
          );
        touchedEntryId = target.id;
      } else {
        working = working.map((e, i) =>
          i === preferredIdx
            ? {
                ...e,
                quantity: String(copiesOf(e) + take),
                card: { definitionId, printingId: candidate.printingId },
              }
            : e,
        );
        touchedEntryId = preferredRow.id;
      }
    } else if (existingMatchIdx >= 0) {
      const target = working[existingMatchIdx]!;
      working = working.map((e, i) =>
        i === existingMatchIdx
          ? { ...target, quantity: String(copiesOf(target) + take) }
          : e,
      );
      if (!touchedEntryId) touchedEntryId = target.id;
    } else {
      const newRow: DeckLine = {
        id: newId(),
        name,
        quantity: String(take),
        section,
        card: { definitionId, printingId: candidate.printingId },
      };
      working = insertAfterCardGroup(working, newRow);
      if (!touchedEntryId) touchedEntryId = newRow.id;
    }

    remaining -= take;
    added += take;
  }

  return { entries: working, added, touchedEntryId };
}

/**
 * Sets a row's copies to `targetCopies`. When increasing in Collection mode beyond
 * the row's printing owned capacity, spills the extra copies across the next
 * highest-owned printings in O(availablePrintings.length) time (never loops 1-by-1).
 */
export function setLineCopiesWithSpillover(params: {
  entries: readonly DeckLine[];
  entryId: string;
  targetCopies: bigint;
  definitionId: string | null;
  mode: "collection" | "open";
  availablePrintings: readonly PrintingCapacity[];
  newId: () => string;
}): { entries: DeckLine[]; selectedEntryId: string; added: bigint } {
  const {
    entries,
    entryId,
    targetCopies,
    definitionId,
    mode,
    availablePrintings,
    newId,
  } = params;
  const source = entries.find((e) => e.id === entryId);
  if (!source) return { entries: [...entries], selectedEntryId: entryId, added: 0n };
  const current = copiesOf(source);
  if (
    targetCopies <= current ||
    mode !== "collection" ||
    source.section === "considering" ||
    !definitionId ||
    availablePrintings.length === 0
  ) {
    return {
      entries: setCopies(entries, entryId, targetCopies),
      selectedEntryId: entryId,
      added: targetCopies > current ? targetCopies - current : 0n,
    };
  }

  const res = allocateCopiesWithSpillover({
    entries,
    name: source.name,
    section: source.section,
    definitionId,
    preferredEntryId: source.id,
    preferredPrintingId: source.card?.printingId ?? null,
    customCardRevisionId: source.customCardRevisionId,
    delta: targetCopies - current,
    mode,
    availablePrintings,
    newId,
  });
  return {
    entries: res.entries,
    selectedEntryId: res.touchedEntryId ?? entryId,
    added: res.added,
  };
}

/**
 * Increments a deck line by 1 copy. In Collection mode, if the row's printing is
 * already at its owned limit across active deck sections, spills the new copy
 * onto the next highest-owned printing (merging into an existing row if present).
 */
export function incrementLineWithSpillover(params: {
  entries: readonly DeckLine[];
  entryId: string;
  definitionId: string | null;
  mode: "collection" | "open";
  availablePrintings: readonly PrintingCapacity[];
  newId: () => string;
}): { entries: DeckLine[]; selectedEntryId: string; added: bigint } {
  const source = params.entries.find((e) => e.id === params.entryId);
  if (!source) {
    return {
      entries: [...params.entries],
      selectedEntryId: params.entryId,
      added: 0n,
    };
  }
  return setLineCopiesWithSpillover({
    ...params,
    targetCopies: copiesOf(source) + 1n,
  });
}

/**
 * Adds 1 copy of a card from Search to `section`, respecting owned printing
 * capacities and spilling over to the next highest-owned printing in Collection mode.
 */
export function addCopyWithSpillover(params: {
  entries: readonly DeckLine[];
  name: string;
  section: BuilderSection;
  card?: CardRef | undefined;
  customCardRevisionId?: string | undefined;
  mode: "collection" | "open";
  availablePrintings: readonly PrintingCapacity[];
  newId: () => string;
}): { entries: DeckLine[]; added: bigint } {
  const {
    entries,
    name,
    section,
    card,
    customCardRevisionId,
    mode,
    availablePrintings,
    newId,
  } = params;
  if (
    mode !== "collection" ||
    section === "considering" ||
    !card?.definitionId ||
    availablePrintings.length === 0
  ) {
    return {
      entries: addCopy(
        entries,
        name,
        section,
        newId,
        card,
        customCardRevisionId,
      ),
      added: 1n,
    };
  }
  const res = allocateCopiesWithSpillover({
    entries,
    name,
    section,
    definitionId: card.definitionId,
    preferredEntryId: null,
    preferredPrintingId: card.printingId,
    customCardRevisionId,
    delta: 1n,
    mode,
    availablePrintings,
    newId,
  });
  return { entries: res.entries, added: res.added };
}

const TYPE_GROUPS = [
  ["Creature", "Creatures"],
  ["Artifact", "Artifacts"],
  ["Enchantment", "Enchantments"],
  ["Instant", "Instants"],
  ["Sorcery", "Sorceries"],
  ["Planeswalker", "Planeswalkers"],
  ["Battle", "Battles"],
  ["Land", "Lands"],
] as const;
const byName = new Intl.Collator("en", { sensitivity: "base" });

/** One section's rows, grouped by card type or mana value and sorted within each group. */
export function groupSection(
  entries: readonly DeckLine[],
  section: BuilderSection,
  options: { groupBy: "type" | "mana"; sortBy: "name" | "mana" },
  lookup: (name: string) => CardFacts | undefined,
): DeckGroup[] {
  const groups = new Map<string, DeckGroup & { order: number }>();
  for (const entry of entries) {
    if (entry.section !== section) continue;
    const facts = lookup(entry.name);
    const types = facts?.type.split(" — ")[0]?.split(" ") ?? [];
    const typeIndex = TYPE_GROUPS.findIndex(([type]) => types.includes(type));
    const label =
      options.groupBy === "mana"
        ? facts?.manaValue == null
          ? "Unknown mana value"
          : `Mana value ${facts.manaValue}`
        : (TYPE_GROUPS[typeIndex]?.[1] ?? "Other");
    const order =
      options.groupBy === "mana"
        ? (facts?.manaValue ?? Infinity)
        : typeIndex >= 0
          ? typeIndex
          : Infinity;
    const group = groups.get(label) ?? { label, order, count: 0n, entries: [] };
    group.entries.push(entry);
    group.count += copiesOf(entry);
    groups.set(label, group);
  }
  const manaOf = (entry: DeckLine): number =>
    lookup(entry.name)?.manaValue ?? Infinity;
  return [...groups.values()]
    .sort((a, b) => a.order - b.order)
    .map(({ label, count, entries: rows }) => ({
      label,
      count,
      entries: rows.sort(
        (a, b) =>
          (options.sortBy === "mana" ? manaOf(a) - manaOf(b) : 0) ||
          byName.compare(a.name, b.name),
      ),
    }));
}

/** The two single-card roles a deck may assign. */
export type DeckRole = "commander" | "companion";

/**
 * Assigns one copy to a role. From a deck row, that copy leaves its section.
 * From search, pass the card name and the copy is added directly to the role.
 * The caller checks eligibility and that the role is empty.
 */
export function assignRole(
  entries: readonly DeckLine[],
  source:
    | { entryId: string }
    | { name: string; card?: CardRef; customCardRevisionId?: string },
  role: DeckRole,
  newId: () => string,
): DeckLine[] {
  if ("name" in source) return [...entries, row(newId(), source, role)];
  const from = entries.find((entry) => entry.id === source.entryId);
  if (!from) return [...entries];
  return [
    ...setCopies(entries, from.id, copiesOf(from) - 1n),
    row(newId(), from, role),
  ];
}

/** Removes a card from its role and returns that copy to Main. */
export function clearRole(
  entries: readonly DeckLine[],
  entryId: string,
  newId: () => string,
): DeckLine[] {
  const assigned = entries.find((entry) => entry.id === entryId);
  if (!assigned) return [...entries];
  return addCopy(
    entries.filter((entry) => entry !== assigned),
    assigned.name,
    "main",
    newId,
    assigned.card,
    assigned.customCardRevisionId,
  );
}

const EXPORT_HEADINGS: readonly (readonly [DeckSection, string])[] = [
  ["commander", "Commander"],
  ["companion", "Companion"],
  ["main", "Deck"],
  ["sideboard", "Sideboard"],
  ["considering", "Considering"],
];

/**
 * The deck as a plain list for export. Sections and quantities are preserved,
 * with the set and collector number where a printing is known. A deck with
 * only main cards has no headings; any other section is named.
 */
export function exportDeckText(
  entries: readonly DeckLine[],
  printingOf: (
    line: DeckLine,
  ) => { set: string; number: string } | null | undefined = () => null,
  metadata?: SpellwakeDeckMetadata,
): string {
  const sections = EXPORT_HEADINGS.map(
    ([section, heading]) =>
      [heading, entries.filter((entry) => entry.section === section)] as const,
  ).filter(([, rows]) => rows.length > 0);
  const isMainOnly = sections.length === 1 && sections[0]?.[0] === "Deck";
  const body = sections
    .map(([heading, rows]) =>
      [
        ...(isMainOnly ? [] : [heading]),
        ...rows.map((entry) => {
          const printing = printingOf(entry);
          // The printing hint is added only where the card's record names one.
          return printing
            ? `${entry.quantity} ${entry.name} (${printing.set}) ${printing.number}`
            : `${entry.quantity} ${entry.name}`;
        }),
      ].join("\n"),
    )
    .join("\n\n");
  if (!metadata) return body;
  const header = formatDeckMetadataHeader(metadata);
  return body ? `${header}\n${body}` : header;
}

/**
 * Reconciles active deck sections (`commander`, `main`, `sideboard`) against
 * the player's currently owned printing quantities in Collection Play.
 *
 * Cards the player no longer owns (or exceeds their owned copy count for) are
 * trimmed or removed (preserving commander, then main, then sideboard).
 * Canonical unlimited basic lands and `considering` entries are preserved.
 */
export function reconcileCollectionDeckLines(
  entries: readonly DeckLine[],
  ownedByPrinting: ReadonlyMap<string, number>,
  isUnlimitedBasic: (line: DeckLine) => boolean,
  heldByPrinting?: ReadonlyMap<string, number>,
): {
  lines: DeckLine[];
  removedCopies: number;
  removedHeldCopies: number;
  removedUnownedCopies: number;
} {
  const sectionPriority = (section: DeckLine["section"]): number => {
    if (section === "commander") return 0;
    if (section === "main") return 1;
    if (section === "sideboard") return 2;
    return 3;
  };

  // Compute kept quantity per entry id in section priority order so mainboard
  // and commander keep copies before sideboard when partially owned.
  const remaining = new Map<string, bigint>();
  for (const [printingId, count] of ownedByPrinting) {
    if (Number.isSafeInteger(count) && count > 0) {
      remaining.set(printingId, BigInt(count));
    }
  }
  const remainingHeld = new Map<string, bigint>();
  if (heldByPrinting) {
    for (const [printingId, count] of heldByPrinting) {
      if (Number.isSafeInteger(count) && count > 0) {
        remainingHeld.set(printingId, BigInt(count));
      }
    }
  }

  const keptById = new Map<string, bigint>();
  let removedCopies = 0;
  let removedHeldCopies = 0;
  let removedUnownedCopies = 0;

  const activeOrdered = entries
    .filter((entry) => entry.section !== "considering")
    .sort((a, b) => sectionPriority(a.section) - sectionPriority(b.section));

  for (const entry of activeOrdered) {
    const qty = copiesOf(entry);
    if (isUnlimitedBasic(entry)) {
      keptById.set(entry.id, qty);
      continue;
    }
    const printingId = entry.card?.printingId ?? null;
    if (!printingId) {
      keptById.set(entry.id, 0n);
      removedCopies += Number(qty);
      removedUnownedCopies += Number(qty);
      continue;
    }
    const avail = remaining.get(printingId) ?? 0n;
    const keep = qty <= avail ? qty : avail;
    keptById.set(entry.id, keep);
    remaining.set(printingId, avail - keep);
    if (keep < qty) {
      const missing = qty - keep;
      const heldAvail = remainingHeld.get(printingId) ?? 0n;
      const fromHeld = missing <= heldAvail ? missing : heldAvail;
      remainingHeld.set(printingId, heldAvail - fromHeld);
      removedCopies += Number(missing);
      removedHeldCopies += Number(fromHeld);
      removedUnownedCopies += Number(missing - fromHeld);
    }
  }

  if (removedCopies === 0) {
    return {
      lines: [...entries],
      removedCopies: 0,
      removedHeldCopies: 0,
      removedUnownedCopies: 0,
    };
  }

  const nextLines: DeckLine[] = [];
  for (const entry of entries) {
    if (entry.section === "considering") {
      nextLines.push(entry);
      continue;
    }
    const keep = keptById.get(entry.id) ?? 0n;
    if (keep <= 0n) continue;
    nextLines.push(
      keep === copiesOf(entry) ? entry : { ...entry, quantity: String(keep) },
    );
  }
  return {
    lines: nextLines,
    removedCopies,
    removedHeldCopies,
    removedUnownedCopies,
  };
}

/**
 * Reconciles active deck sections (`commander`, `main`, `sideboard`) against
 * the player's currently owned printing quantities in Collection Play.
 *
 * Cards the player no longer owns (or exceeds their owned copy count for) are
 * trimmed or removed (preserving commander, then main, then sideboard).
 * Canonical unlimited basic lands and `considering` entries are preserved.
 */
export function reconcileCollectionDeckLines(
  entries: readonly DeckLine[],
  ownedByPrinting: ReadonlyMap<string, number>,
  isUnlimitedBasic: (line: DeckLine) => boolean,
  heldByPrinting?: ReadonlyMap<string, number>,
): {
  lines: DeckLine[];
  removedCopies: number;
  removedHeldCopies: number;
  removedUnownedCopies: number;
} {
  const sectionPriority = (section: DeckLine["section"]): number => {
    if (section === "commander") return 0;
    if (section === "main") return 1;
    if (section === "sideboard") return 2;
    return 3;
  };

  // Compute kept quantity per entry id in section priority order so mainboard
  // and commander keep copies before sideboard when partially owned.
  const remaining = new Map<string, bigint>();
  for (const [printingId, count] of ownedByPrinting) {
    if (Number.isSafeInteger(count) && count > 0) {
      remaining.set(printingId, BigInt(count));
    }
  }
  const remainingHeld = new Map<string, bigint>();
  if (heldByPrinting) {
    for (const [printingId, count] of heldByPrinting) {
      if (Number.isSafeInteger(count) && count > 0) {
        remainingHeld.set(printingId, BigInt(count));
      }
    }
  }

  const keptById = new Map<string, bigint>();
  let removedCopies = 0;
  let removedHeldCopies = 0;
  let removedUnownedCopies = 0;

  const activeOrdered = entries
    .filter((entry) => entry.section !== "considering")
    .sort((a, b) => sectionPriority(a.section) - sectionPriority(b.section));

  for (const entry of activeOrdered) {
    const qty = copiesOf(entry);
    if (isUnlimitedBasic(entry)) {
      keptById.set(entry.id, qty);
      continue;
    }
    const printingId = entry.card?.printingId ?? null;
    if (!printingId) {
      keptById.set(entry.id, 0n);
      removedCopies += Number(qty);
      removedUnownedCopies += Number(qty);
      continue;
    }
    const avail = remaining.get(printingId) ?? 0n;
    const keep = qty <= avail ? qty : avail;
    keptById.set(entry.id, keep);
    remaining.set(printingId, avail - keep);
    if (keep < qty) {
      const missing = qty - keep;
      const heldAvail = remainingHeld.get(printingId) ?? 0n;
      const fromHeld = missing <= heldAvail ? missing : heldAvail;
      remainingHeld.set(printingId, heldAvail - fromHeld);
      removedCopies += Number(missing);
      removedHeldCopies += Number(fromHeld);
      removedUnownedCopies += Number(missing - fromHeld);
    }
  }

  if (removedCopies === 0) {
    return {
      lines: [...entries],
      removedCopies: 0,
      removedHeldCopies: 0,
      removedUnownedCopies: 0,
    };
  }

  const nextLines: DeckLine[] = [];
  for (const entry of entries) {
    if (entry.section === "considering") {
      nextLines.push(entry);
      continue;
    }
    const keep = keptById.get(entry.id) ?? 0n;
    if (keep <= 0n) continue;
    nextLines.push(
      keep === copiesOf(entry) ? entry : { ...entry, quantity: String(keep) },
    );
  }
  return {
    lines: nextLines,
    removedCopies,
    removedHeldCopies,
    removedUnownedCopies,
  };
}

/**
 * The single-card role a card may take in a format, read from what is printed
 * on it: a companion ability, or a legendary creature in Commander. Anything
 * else, including a card with no record, has no role to offer.
 */
export function roleFor(
  card: { type: string; rules: string } | undefined,
  format: string,
): DeckRole | null {
  if (!card) return null;
  if (/^Companion\b/m.test(card.rules)) return "companion";
  const types = card.type.split(" — ")[0] ?? "";
  return format === "Commander" &&
    /\bLegendary\b/.test(types) &&
    /\bCreature\b/.test(types)
    ? "commander"
    : null;
}
