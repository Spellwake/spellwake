import type { z } from "zod";
import {
  deckEntrySchema,
  saveDeckSchema,
} from "@spellwake/application-contracts";
import type { ApplicationApi } from "./application-api";
import type { DeckTextLine } from "./deck-text";

export type DeckIdentity = { definitionId: string; printingId: string | null };
export type ResolvedDeckLine = { line: DeckTextLine } & (
  | {
      state: "resolved";
      identity: DeckIdentity;
      /** Set when `printingId` came from a bare/parenthetical alternate name (not an explicit set/finish hint). */
      implicitFlavorName?: string;
    }
  | { state: "missing" | "ambiguous" | "unavailable" }
);
type Entry = z.infer<typeof deckEntrySchema>;

function normalizeFlavorMatch(value: string | null | undefined): string {
  return (value ?? "")
    .trim()
    .toLowerCase()
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "");
}

/**
 * Split a parenthetical alternate-name format such as
 * `"Stay with Me (Rhystic Study)"` or `"Rhystic Study (Stay with Me)"` into
 * its outer and inner candidate names. Only used as a fallback after exact
 * lookup misses so real card names with parentheses (e.g.
 * `"B.F.M. (Big Furry Monster)"`, `"Erase (Not the Urza's Legacy One)"`)
 * always match verbatim first.
 */
export function splitParentheticalAlias(
  rawName: string,
): { outer: string; inner: string } | null {
  const trimmed = rawName.trim();
  const match = /^(.*\S)\s+\(([^()]{2,})\)$/.exec(trimmed);
  if (!match) return null;
  const outer = (match[1] ?? "").trim();
  const inner = (match[2] ?? "").trim();
  if (!outer || !inner || outer.toLowerCase() === inner.toLowerCase()) {
    return null;
  }
  return { outer, inner };
}

/** Resolve each exact name/hint once; batches plain names into /v1/cards/resolve-names when available. */
export async function resolveDeckLines(
  api: Pick<ApplicationApi, "cards" | "namedPrintings"> &
    Partial<Pick<ApplicationApi, "resolveCardNames">>,
  bearer: string,
  lines: readonly DeckTextLine[],
  signal?: AbortSignal,
): Promise<ResolvedDeckLine[]> {
  return resolveDeckLinesInternal(api, bearer, lines, signal, true);
}

async function resolveDeckLinesInternal(
  api: Pick<ApplicationApi, "cards" | "namedPrintings"> &
    Partial<Pick<ApplicationApi, "resolveCardNames">>,
  bearer: string,
  lines: readonly DeckTextLine[],
  signal: AbortSignal | undefined,
  allowParentheticalFallback: boolean,
): Promise<ResolvedDeckLine[]> {
  type Lookup =
    | Omit<Extract<ResolvedDeckLine, { state: "resolved" }>, "line">
    | { state: "missing" | "ambiguous" | "unavailable" };
  const key = (line: DeckTextLine) =>
    JSON.stringify([line.name, line.printingHint, line.finishHint ?? null]);
  const pickByFinish = <
    T extends {
      finish: string;
      collectorNumber?: string | null;
      flavorName?: string | null | undefined;
    },
  >(
    items: readonly T[],
    finishHint: DeckTextLine["finishHint"],
    queryName?: string,
  ): T | null => {
    if (items.length === 0) return null;
    const norm = (f: string) => f.trim().toLowerCase();
    // When the query explicitly named an alternate/flavor printing (e.g.
    // "Godzilla, King of the Monsters (IKO)"), prefer printings whose own
    // flavorName matches instead of falling back to a lower-numbered base card.
    const needle = normalizeFlavorMatch(queryName);
    const flavorMatched = needle
      ? items.filter((item) => {
          const fn = normalizeFlavorMatch(item.flavorName);
          if (!fn) return false;
          if (fn === needle) return true;
          const sep = fn.indexOf(" // ");
          return sep > 0 && fn.slice(0, sep).trim() === needle;
        })
      : [];
    const basePool = flavorMatched.length > 0 ? flavorMatched : items;
    const preferred =
      finishHint === "etched"
        ? basePool.filter((item) => norm(item.finish) === "etched")
        : finishHint === "foil"
          ? basePool.filter((item) => norm(item.finish) === "foil")
          : basePool.filter((item) => norm(item.finish) === "nonfoil");
    const pool = preferred.length > 0 ? preferred : basePool;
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
                identity: {
                  definitionId: item.definitionId,
                  printingId: item.printingId ?? null,
                },
                ...(item.printingId ? { implicitFlavorName: item.name } : {}),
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
              const picked = pickByFinish(
                result.data.items,
                line.finishHint,
                line.name,
              );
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
  const initial: ResolvedDeckLine[] = lines.map((line) => ({
    line,
    ...(results.get(key(line)) ?? { state: "unavailable" }),
  }));

  if (!allowParentheticalFallback) return initial;

  const finalRows = [...initial];

  // Recovery pass for 2–6 character parenthetical card/flavor names that
  // matched the set-only `(SET)` regex (e.g. "Hazmat Suit (Used)",
  // "Kardur, Doomscourge (Chucky)", "Ifrit (Fury)", "Fury (Ifrit)").
  // Because no real card printing matched that setCode, first try the
  // reconstructed literal name verbatim (for "Hazmat Suit (Used)"), and if
  // that still misses, feed it into the parenthetical alias fallback below.
  const setOnlyRecovery: {
    index: number;
    line: DeckTextLine;
    reconstructedName: string;
    outer: string;
    inner: string;
  }[] = [];
  for (let i = 0; i < finalRows.length; i += 1) {
    const row = finalRows[i]!;
    if (
      row.state === "missing" &&
      row.line.printingHint &&
      !row.line.printingHint.collectorNumber
    ) {
      const code = row.line.printingHint.setCode;
      const reconstructedName = `${row.line.name} (${code})`;
      setOnlyRecovery.push({
        index: i,
        line: { ...row.line, name: reconstructedName, printingHint: null },
        reconstructedName,
        outer: row.line.name,
        inner: code,
      });
    }
  }
  const aliasCandidates: {
    index: number;
    originalLine: DeckTextLine;
    lookupLine: DeckTextLine;
    outer: string;
    inner: string;
  }[] = [];
  if (setOnlyRecovery.length > 0) {
    const literalResolved = await resolveDeckLinesInternal(
      api,
      bearer,
      setOnlyRecovery.map((c) => c.line),
      signal,
      false,
    );
    for (let pos = 0; pos < setOnlyRecovery.length; pos += 1) {
      const candidate = setOnlyRecovery[pos]!;
      const lit = literalResolved[pos]!;
      if (lit.state === "resolved") {
        finalRows[candidate.index] = {
          line: finalRows[candidate.index]!.line,
          state: "resolved",
          identity: lit.identity,
          ...(lit.implicitFlavorName
            ? { implicitFlavorName: lit.implicitFlavorName }
            : {}),
        };
      } else if (lit.state === "missing") {
        aliasCandidates.push({
          index: candidate.index,
          originalLine: finalRows[candidate.index]!.line,
          lookupLine: candidate.line,
          outer: candidate.outer,
          inner: candidate.inner,
        });
      }
    }
  }

  // Fallback for parenthetical alternate-name exports/lists such as
  // "Stay with Me (Rhystic Study)" or "Rhystic Study (Stay with Me)" when the
  // full literal string wasn't a card name itself (preserving real names like
  // "B.F.M. (Big Furry Monster)" on pass 1).
  for (let i = 0; i < finalRows.length; i += 1) {
    const row = finalRows[i]!;
    if (row.state !== "missing") continue;
    if (row.line.printingHint && !row.line.printingHint.collectorNumber) continue;
    const split = splitParentheticalAlias(row.line.name);
    if (split) {
      aliasCandidates.push({
        index: i,
        originalLine: row.line,
        lookupLine: row.line,
        outer: split.outer,
        inner: split.inner,
      });
    }
  }
  if (aliasCandidates.length === 0) return finalRows;

  const outerResolved = await resolveDeckLinesInternal(
    api,
    bearer,
    aliasCandidates.map((c) => ({ ...c.lookupLine, name: c.outer })),
    signal,
    false,
  );

  // Also resolve `inner` when:
  // (a) `outer` missed or was ambiguous (e.g. unofficial nickname + canonical name in parens),
  // (b) `outer` resolved without a specific printing (e.g. "Rhystic Study (Stay with Me)")
  //     so we can upgrade to the alternate printing when `inner` matches the same card, or
  // (c) `outer` resolved with only a finish hint and no printing hint (e.g. "Rhystic Study (Stay with Me) *F*")
  //     so `inner` can pick the matching foil reskin printing when it resolves to the same card.
  const innerChecks: {
    candidatePos: number;
    line: DeckTextLine;
  }[] = [];
  for (let pos = 0; pos < aliasCandidates.length; pos += 1) {
    const candidate = aliasCandidates[pos]!;
    const outerResult = outerResolved[pos]!;
    if (outerResult.state === "missing" || outerResult.state === "ambiguous") {
      innerChecks.push({
        candidatePos: pos,
        line: { ...candidate.lookupLine, name: candidate.inner },
      });
    } else if (
      outerResult.state === "resolved" &&
      !candidate.lookupLine.printingHint &&
      (outerResult.identity.printingId === null ||
        Boolean(candidate.lookupLine.finishHint))
    ) {
      innerChecks.push({
        candidatePos: pos,
        line: {
          ...candidate.lookupLine,
          name: candidate.inner,
          printingHint: null,
        },
      });
    }
  }

  const innerResolved =
    innerChecks.length > 0
      ? await resolveDeckLinesInternal(
          api,
          bearer,
          innerChecks.map((c) => c.line),
          signal,
          false,
        )
      : [];
  const innerByPos = new Map<number, ResolvedDeckLine>();
  for (let i = 0; i < innerChecks.length; i += 1) {
    innerByPos.set(innerChecks[i]!.candidatePos, innerResolved[i]!);
  }

  for (let pos = 0; pos < aliasCandidates.length; pos += 1) {
    const candidate = aliasCandidates[pos]!;
    const outerResult = outerResolved[pos]!;
    const innerResult = innerByPos.get(pos);

    if (outerResult.state === "resolved") {
      const canUpgradeToInner =
        innerResult?.state === "resolved" &&
        innerResult.identity.definitionId === outerResult.identity.definitionId &&
        innerResult.identity.printingId !== null &&
        (outerResult.identity.printingId === null ||
          Boolean(
            !candidate.lookupLine.printingHint &&
              candidate.lookupLine.finishHint &&
              innerResult.identity.printingId !== outerResult.identity.printingId,
          ));
      if (canUpgradeToInner && innerResult.state === "resolved") {
        finalRows[candidate.index] = {
          line: candidate.originalLine,
          state: "resolved",
          identity: innerResult.identity,
          ...(innerResult.implicitFlavorName
            ? { implicitFlavorName: innerResult.implicitFlavorName }
            : {}),
        };
      } else {
        finalRows[candidate.index] = {
          line: candidate.originalLine,
          state: "resolved",
          identity: outerResult.identity,
          ...(outerResult.implicitFlavorName
            ? { implicitFlavorName: outerResult.implicitFlavorName }
            : {}),
        };
      }
    } else if (innerResult && innerResult.state !== "missing") {
      finalRows[candidate.index] =
        innerResult.state === "resolved"
          ? {
              line: candidate.originalLine,
              state: "resolved",
              identity: innerResult.identity,
              ...(innerResult.implicitFlavorName
                ? { implicitFlavorName: innerResult.implicitFlavorName }
                : {}),
            }
          : { line: candidate.originalLine, state: innerResult.state };
    } else if (outerResult.state === "ambiguous") {
      finalRows[candidate.index] = {
        line: candidate.originalLine,
        state: "ambiguous",
      };
    } else if (outerResult.state === "unavailable") {
      finalRows[candidate.index] = {
        line: candidate.originalLine,
        state: "unavailable",
      };
    }
  }
  return finalRows;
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
