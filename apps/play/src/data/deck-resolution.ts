import type { z } from "zod";
import {
  deckEntrySchema,
  saveDeckSchema,
} from "@spellwake/application-contracts";
import type { ApplicationApi } from "./application-api";
import type { DeckTextLine } from "./deck-text";

export type DeckIdentity = { definitionId: string; printingId: string | null };
export type ResolvedDeckLine = { line: DeckTextLine } & (
  | { state: "resolved"; identity: DeckIdentity }
  | { state: "missing" | "ambiguous" | "unavailable" }
);
type Entry = z.infer<typeof deckEntrySchema>;

/** Resolve each exact name/hint once; batches plain names into /v1/cards/resolve-names when available. */
export async function resolveDeckLines(
  api: Pick<ApplicationApi, "cards" | "namedPrintings"> &
    Partial<Pick<ApplicationApi, "resolveCardNames">>,
  bearer: string,
  lines: readonly DeckTextLine[],
  signal?: AbortSignal,
): Promise<ResolvedDeckLine[]> {
  type Lookup =
    | Omit<Extract<ResolvedDeckLine, { state: "resolved" }>, "line">
    | { state: "missing" | "ambiguous" | "unavailable" };
  const key = (line: DeckTextLine) =>
    JSON.stringify([line.name, line.printingHint, line.finishHint ?? null]);
  const pickByFinish = <T extends { finish: string; collectorNumber?: string | null }>(
    items: readonly T[],
    finishHint: DeckTextLine["finishHint"],
  ): T | null => {
    if (items.length === 0) return null;
    const norm = (f: string) => f.trim().toLowerCase();
    const preferred =
      finishHint === "etched"
        ? items.filter((item) => norm(item.finish) === "etched")
        : finishHint === "foil"
          ? items.filter((item) => norm(item.finish) === "foil")
          : items.filter((item) => norm(item.finish) === "nonfoil");
    const pool = preferred.length > 0 ? preferred : items;
    if (pool.length === 1) return pool[0]!;
    return (
      [...pool].sort((a, b) =>
        (a.collectorNumber ?? "").localeCompare(b.collectorNumber ?? "", undefined, {
          numeric: true,
        }),
      )[0] ?? pool[0]!
    );
  };
  const pending = [
    ...new Map(lines.map((line) => [key(line), line])).entries(),
  ];
  const results = new Map<string, Lookup>();

  // Batch plain-name lines (no printing or finish hint) into chunks of 150 so a
  // 180-card Cube or 100-card Commander import takes 1–2 requests instead of 180.
  const remaining: typeof pending = [];
  if (typeof api.resolveCardNames === "function") {
    const plainLines: typeof pending = [];
    for (const entry of pending) {
      const [, line] = entry;
      if (!line.printingHint && !line.finishHint) plainLines.push(entry);
      else remaining.push(entry);
    }
    const BATCH_SIZE = 150;
    for (let offset = 0; offset < plainLines.length; offset += BATCH_SIZE) {
      const chunk = plainLines.slice(offset, offset + BATCH_SIZE);
      if (signal?.aborted) {
        for (const [id] of chunk) results.set(id, { state: "unavailable" });
        continue;
      }
      try {
        const res = await api.resolveCardNames(
          bearer,
          chunk.map(([, line]) => line.name),
          signal,
        );
        if (res.status === "success" && res.data.items.length === chunk.length) {
          for (let i = 0; i < chunk.length; i += 1) {
            const [id] = chunk[i]!;
            const item = res.data.items[i]!;
            if (item.state === "resolved" && item.definitionId) {
              results.set(id, {
                state: "resolved",
                identity: { definitionId: item.definitionId, printingId: null },
              });
            } else if (item.state === "ambiguous") {
              results.set(id, { state: "ambiguous" });
            } else {
              results.set(id, { state: "missing" });
            }
          }
          continue;
        }
      } catch {
        console.warn("deck_resolution code=batch_lookup_fallback");
      }
      // Fallback to per-card lookup if batch endpoint is unavailable.
      remaining.push(...chunk);
    }
  } else {
    remaining.push(...pending);
  }

  let cursor = 0;
  await Promise.all(
    Array.from({ length: Math.min(4, remaining.length) }, async () => {
      while (cursor < remaining.length) {
        const item = remaining[cursor++];
        if (!item) continue;
        const [id, line] = item;
        if (signal?.aborted) {
          results.set(id, { state: "unavailable" });
          continue;
        }
        try {
          if (line.printingHint || line.finishHint) {
            const result = await api.namedPrintings(
              bearer,
              line.name,
              {
                ...(line.printingHint?.setCode
                  ? { setCode: line.printingHint.setCode }
                  : {}),
                ...(line.printingHint?.collectorNumber
                  ? { collectorNumber: line.printingHint.collectorNumber }
                  : {}),
              },
              null,
              signal,
            );
            if (result.status !== "success")
              results.set(id, { state: "unavailable" });
            else {
              const picked = pickByFinish(result.data.items, line.finishHint);
              results.set(
                id,
                !picked
                  ? { state: "missing" }
                  : {
                      state: "resolved",
                      identity: {
                        definitionId: picked.definitionId,
                        printingId: picked.id,
                      },
                    },
              );
            }
          } else {
            const result = await api.cards(
              bearer,
              line.name,
              true,
              null,
              signal,
            );
            if (result.status !== "success")
              results.set(id, { state: "unavailable" });
            else {
              const first = result.data.items[0];
              results.set(
                id,
                !first
                  ? { state: "missing" }
                  : result.data.items.length !== 1 ||
                      result.data.nextCursor !== null
                    ? { state: "ambiguous" }
                    : {
                        state: "resolved",
                        identity: { definitionId: first.id, printingId: null },
                      },
              );
            }
          }
        } catch {
          console.warn("deck_resolution code=lookup_unavailable");
          results.set(id, { state: "unavailable" });
        }
      }
    }),
  );
  return lines.map((line) => ({
    line,
    ...(results.get(key(line)) ?? { state: "unavailable" }),
  }));
}

/** Combine repeated canonical tuples exactly, rejecting invalid input or overflow atomically. */
export function mergeDeckEntries(
  entries: readonly Entry[],
):
  | { status: "success"; entries: Entry[] }
  | { status: "fail"; message: string } {
  const combined = new Map<string, Entry>();
  for (const input of entries) {
    const parsed = deckEntrySchema.safeParse(input);
    if (!parsed.success)
      return {
        status: "fail",
        message: "Fix the deck entries before importing.",
      };
    const entry = parsed.data;
    const key = JSON.stringify([
      entry.definitionId,
      entry.printingId,
      entry.section,
    ]);
    const prior = combined.get(key);
    combined.set(
      key,
      prior
        ? {
            ...entry,
            quantity: String(BigInt(prior.quantity) + BigInt(entry.quantity)),
          }
        : entry,
    );
  }
  const result = saveDeckSchema.shape.entries.safeParse([...combined.values()]);
  return result.success
    ? { status: "success", entries: result.data }
    : {
        status: "fail",
        message: "The combined deck exceeds its entry or quantity limit.",
      };
}

/** An import is all-or-nothing; unresolved input is never silently omitted. */
export function assembleDeckImport(lines: readonly ResolvedDeckLine[]) {
  if (!lines.length || lines.some((line) => line.state !== "resolved"))
    return {
      status: "fail",
      message: "Resolve every card line before importing.",
    } as const;
  return mergeDeckEntries(
    lines.flatMap((line) =>
      line.state === "resolved"
        ? [
            {
              ...line.identity,
              quantity: line.line.quantity,
              section: line.line.section,
            },
          ]
        : [],
    ),
  );
}
