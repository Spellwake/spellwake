import type { z } from "zod";
import type { deckEntrySchema } from "@spellwake/application-contracts";
import type { ApplicationApi } from "./application-api";
import {
  mergeDeckEntries,
  resolveDeckLines,
  type ResolvedDeckLine,
} from "./deck-resolution";
import { readDeckIntake, type DeckTextLine } from "./deck-text";

type Entry = z.infer<typeof deckEntrySchema>;
/** Total tries at looking cards up, the first included. */
const LOOKUP_ATTEMPTS = 3;

export type ImportEntries =
  | {
      status: "found";
      entries: Entry[];
      importedCount?: number;
      totalCount?: number;
      missingCount?: number;
      missingNames?: readonly string[];
      nameByDef?: ReadonlyMap<string, string>;
      /**
       * Map of `printingId -> flavorName` for printings that were inferred from
       * a bare/parenthetical alternate name (no explicit `(SET) CN` or finish hint),
       * so Collection Play can fill from owned foil/sibling printings cleanly.
       */
      flexibleFlavorPrintings?: ReadonlyMap<string, string>;
    }
  /** The catalogue could not be asked, which is not the same as a card being absent. */
  | { status: "unavailable" }
  /** The list is too long, or its cards together exceed a deck's limits. */
  | { status: "too-large" };

/**
 * The cards a deck list names that the catalogue knows, ready to import.
 *
 * Lines that cannot be read, and cards the catalogue does not know or cannot
 * tell apart, are left out without a word, as approved. A card whose named
 * printing is not found is kept without a printing rather than dropped. A
 * lookup that fails is retried, and still failing makes the whole import
 * fail: a card is never left out because the catalogue could not be asked.
 */
export type ImportEntriesOptions = {
  /**
   * When true (Collection Play), lines that explicitly requested a specific
   * printing or finish that could not be found are excluded instead of falling
   * back to an agnostic card lookup.
   */
  strictPrintingHints?: boolean;
};

export async function importEntries(
  api: Pick<ApplicationApi, "cards" | "namedPrintings"> &
    Partial<Pick<ApplicationApi, "resolveCardNames">>,
  bearer: string,
  text: string,
  pause: () => Promise<void> = () => Promise.resolve(),
  options: ImportEntriesOptions = {},
): Promise<ImportEntries> {
  let lines: DeckTextLine[];
  try {
    lines = readDeckIntake(text).lines;
  } catch {
    return { status: "too-large" };
  }
  const lookUp = async (
    wanted: readonly DeckTextLine[],
  ): Promise<ResolvedDeckLine[] | null> => {
    let resolved = await resolveDeckLines(api, bearer, wanted);
    for (
      let attempt = 1;
      attempt < LOOKUP_ATTEMPTS &&
      resolved.some((line) => line.state === "unavailable");
      attempt += 1
    ) {
      await pause();
      const retried = await resolveDeckLines(
        api,
        bearer,
        resolved
          .filter((line) => line.state === "unavailable")
          .map((line) => line.line),
      );
      let next = 0;
      resolved = resolved.map((line) =>
        line.state === "unavailable" ? (retried[next++] ?? line) : line,
      );
    }
    return resolved.some((line) => line.state === "unavailable")
      ? null
      : resolved;
  };
  const resolved = await lookUp(lines);
  if (!resolved) return { status: "unavailable" };
  // In Open Play, a named printing or finish hint that is not found falls back
  // to the card alone. In Collection Play (strictPrintingHints), it is excluded.
  const unprinted = options.strictPrintingHints
    ? []
    : resolved
        .filter(
          (line) =>
            line.state === "missing" &&
            (line.line.printingHint || line.line.finishHint),
        )
        .map((line) => ({
          ...line.line,
          printingHint: null,
          finishHint: null,
        }));
  const fallback = unprinted.length ? await lookUp(unprinted) : [];
  if (!fallback) return { status: "unavailable" };
  const allResolved = [...resolved, ...fallback];
  const explicitPrintingIds = new Set<string>();
  const flexibleFlavorPrintings = new Map<string, string>();
  for (const line of allResolved) {
    if (line.state !== "resolved" || !line.identity.printingId) continue;
    if (line.implicitFlavorName) {
      if (!explicitPrintingIds.has(line.identity.printingId)) {
        flexibleFlavorPrintings.set(
          line.identity.printingId,
          line.implicitFlavorName,
        );
      }
    } else {
      explicitPrintingIds.add(line.identity.printingId);
      flexibleFlavorPrintings.delete(line.identity.printingId);
    }
  }
  const missingNames: string[] = [];
  const nameByDef = new Map<string, string>();
  const resolvedNames = new Set<string>();
  for (const line of allResolved) {
    if (line.state === "resolved") {
      const trimmed = line.line.name.trim();
      if (trimmed) resolvedNames.add(trimmed.toLowerCase());
      if (!nameByDef.has(line.identity.definitionId)) {
        nameByDef.set(line.identity.definitionId, line.line.name);
      }
    }
  }
  for (const line of allResolved) {
    if (line.state !== "resolved") {
      const trimmed = line.line.name.trim();
      if (
        trimmed &&
        !resolvedNames.has(trimmed.toLowerCase()) &&
        !missingNames.includes(trimmed)
      ) {
        missingNames.push(trimmed);
      }
    }
  }
  const found = allResolved.flatMap((line) =>
    line.state === "resolved"
      ? [
          {
            ...line.identity,
            quantity: line.line.quantity,
            section: line.line.section,
          },
        ]
      : [],
  );
  const merged = mergeDeckEntries(found);
  if (merged.status !== "success") return { status: "too-large" };
  const totalCount = lines.reduce(
    (sum, line) => sum + (Number.parseInt(line.quantity, 10) || 0),
    0,
  );
  const importedCount = merged.entries.reduce(
    (sum, entry) => sum + (Number.parseInt(entry.quantity, 10) || 0),
    0,
  );
  return {
    status: "found",
    entries: merged.entries,
    importedCount,
    totalCount,
    missingCount: Math.max(0, totalCount - importedCount),
    ...(missingNames.length > 0 ? { missingNames } : {}),
    ...(nameByDef.size > 0 ? { nameByDef } : {}),
    ...(flexibleFlavorPrintings.size > 0 ? { flexibleFlavorPrintings } : {}),
  };
}

export type CollectionImportOwnership = {
  /** Owned printings per card definition (ordered by preference). */
  ownedPrintingsByDef: ReadonlyMap<
    string,
    readonly {
      printingId: string;
      available: number;
      flavorName?: string | null | undefined;
    }[]
  >;
  /** Canonical unlimited basic land printing ID per basic land definition (Plains, Island, Swamp, Mountain, Forest, Wastes). */
  unlimitedBasicPrintingByDef: ReadonlyMap<string, string>;
};

export function reconcileCollectionImportEntries(
  entries: readonly Entry[],
  ownership: CollectionImportOwnership,
  originalTotalCount?: number,
  flexibleFlavorPrintings?: ReadonlyMap<string, string>,
  nameByDef?: ReadonlyMap<string, string>,
): {
  entries: Entry[];
  importedCount: number;
  totalCount: number;
  missingCount: number;
  missingNames: string[];
} {
  const remainingByPrinting = new Map<string, number>();
  for (const printings of ownership.ownedPrintingsByDef.values()) {
    for (const p of printings) {
      if (p.available > 0) {
        remainingByPrinting.set(
          p.printingId,
          (remainingByPrinting.get(p.printingId) ?? 0) + p.available,
        );
      }
    }
  }
  const unlimitedPrintingIds = new Set(
    ownership.unlimitedBasicPrintingByDef.values(),
  );

  const isStrictPrinting = (e: Entry): boolean =>
    e.printingId !== null && !flexibleFlavorPrintings?.has(e.printingId);

  // Fill strict specific-printing requests first, then bare flavor-name
  // requests, then printing-agnostic lines so agnostic lines don't steal copies.
  const ordered = [
    ...entries.filter(isStrictPrinting),
    ...entries.filter(
      (e) => e.printingId !== null && Boolean(flexibleFlavorPrintings?.has(e.printingId)),
    ),
    ...entries.filter((e) => e.printingId === null),
  ];

  const kept: Entry[] = [];
  const missingNames: string[] = [];
  const recordMissing = (definitionId: string, shortfall: number) => {
    if (shortfall <= 0) return;
    const label = nameByDef?.get(definitionId);
    if (label && !missingNames.includes(label)) {
      missingNames.push(label);
    }
  };
  for (const entry of ordered) {
    const wanted = Number.parseInt(entry.quantity, 10) || 0;
    if (wanted <= 0) continue;

    if (entry.printingId !== null) {
      if (unlimitedPrintingIds.has(entry.printingId)) {
        kept.push(entry);
        continue;
      }
      const flexibleFlavor = flexibleFlavorPrintings?.get(entry.printingId);
      if (!flexibleFlavor) {
        const avail = remainingByPrinting.get(entry.printingId) ?? 0;
        const take = Math.min(wanted, avail);
        if (take > 0) {
          remainingByPrinting.set(entry.printingId, avail - take);
          kept.push({ ...entry, quantity: String(take) });
        }
        recordMissing(entry.definitionId, wanted - take);
        continue;
      }
      // Bare alternate-name line (e.g. "1 Eleven, the Mage" without "(SLD) 343"):
      // 1. Prefer the exact suggested printing,
      // 2. Then any other owned printing sharing that alternate flavorName (e.g. foil),
      // 3. Then any owned printing of the same canonical card (CR 201.3).
      let needed = wanted;
      const ownedList =
        ownership.ownedPrintingsByDef.get(entry.definitionId) ?? [];
      const flavorNeedle = flexibleFlavor.trim().toLowerCase();
      const matchesFlavor = (fn: string | null | undefined): boolean => {
        const norm = (fn ?? "").trim().toLowerCase();
        if (!norm) return false;
        if (norm === flavorNeedle) return true;
        const sep = norm.indexOf(" // ");
        return sep > 0 && norm.slice(0, sep).trim() === flavorNeedle;
      };
      const prioritized = [
        ...ownedList.filter((p) => p.printingId === entry.printingId),
        ...ownedList.filter(
          (p) => p.printingId !== entry.printingId && matchesFlavor(p.flavorName),
        ),
        ...ownedList.filter(
          (p) => p.printingId !== entry.printingId && !matchesFlavor(p.flavorName),
        ),
      ];
      for (const p of prioritized) {
        if (needed <= 0) break;
        const avail = remainingByPrinting.get(p.printingId) ?? 0;
        if (avail <= 0) continue;
        const take = Math.min(needed, avail);
        remainingByPrinting.set(p.printingId, avail - take);
        kept.push({
          ...entry,
          printingId: p.printingId,
          quantity: String(take),
        });
        needed -= take;
      }
      recordMissing(entry.definitionId, needed);
      continue;
    }

    // Printing-agnostic: fill from any owned printing of this card first.
    let needed = wanted;
    const ownedList =
      ownership.ownedPrintingsByDef.get(entry.definitionId) ?? [];
    for (const p of ownedList) {
      if (needed <= 0) break;
      const avail = remainingByPrinting.get(p.printingId) ?? 0;
      if (avail <= 0) continue;
      const take = Math.min(needed, avail);
      remainingByPrinting.set(p.printingId, avail - take);
      kept.push({
        ...entry,
        printingId: p.printingId,
        quantity: String(take),
      });
      needed -= take;
    }

    // For all 6 canonical basic lands (Plains, Island, Swamp, Mountain, Forest,
    // Wastes), fill any remaining copies from the unlimited canonical printing.
    if (needed > 0) {
      const unlimitedId = ownership.unlimitedBasicPrintingByDef.get(
        entry.definitionId,
      );
      if (unlimitedId) {
        kept.push({
          ...entry,
          printingId: unlimitedId,
          quantity: String(needed),
        });
        needed = 0;
      }
    }
    recordMissing(entry.definitionId, needed);
  }

  const merged = mergeDeckEntries(kept);
  const finalEntries = merged.status === "success" ? merged.entries : kept;
  const importedCount = finalEntries.reduce(
    (sum, entry) => sum + (Number.parseInt(entry.quantity, 10) || 0),
    0,
  );
  const totalCount =
    originalTotalCount ??
    entries.reduce(
      (sum, entry) => sum + (Number.parseInt(entry.quantity, 10) || 0),
      0,
    );
  return {
    entries: finalEntries,
    importedCount,
    totalCount,
    missingCount: Math.max(0, totalCount - importedCount),
    missingNames,
  };
}
