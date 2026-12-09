import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useAccount } from "../auth/AccountProvider";

type SeenMap = Record<string, number>;

const STORAGE_PREFIX = "spellwake:seen-collection:";

function storageKey(scope: "cards" | "packs", accountKey: string): string {
  return `${STORAGE_PREFIX}${scope}:${accountKey}`;
}

function readSeen(key: string): SeenMap | null {
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as unknown;
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return null;
    }
    return parsed as SeenMap;
  } catch {
    return null;
  }
}

function writeSeen(key: string, map: SeenMap): void {
  try {
    window.localStorage.setItem(key, JSON.stringify(map));
  } catch {
    // Storage quota or private mode: ignore silently.
  }
}

/**
 * Tracks newly acquired collection items (cards or sealed packs) per account.
 * - First visit with no baseline silently records existing items so nothing
 *   flashes false dots.
 * - Items added (or whose quantity increased) since the last baseline light up
 *   with a corner notification dot for the current visit.
 * - Hovering an item clears its dot immediately and records it as seen.
 * - Leaving the view marks all items shown during that visit as seen so they
 *   no longer show dots on the next visit.
 */
export function useNewCollectionItems(
  scope: "cards" | "packs",
  items: readonly { id: string; count: number }[],
  ready: boolean,
): {
  newIds: ReadonlySet<string>;
  dismissItem: (id: string) => void;
} {
  const { state } = useAccount();
  const accountKey =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session.accountId
      : "guest";
  const key = storageKey(scope, accountKey);

  const [newIds, setNewIds] = useState<ReadonlySet<string>>(() => new Set());
  const baselineRef = useRef<SeenMap | null>(null);
  const latestItemsRef = useRef<readonly { id: string; count: number }[]>(items);
  const readyRef = useRef(ready);
  latestItemsRef.current = items;
  readyRef.current = ready;

  const signature = useMemo(
    () => items.map((item) => `${item.id}:${item.count}`).join("|"),
    [items],
  );

  // Reset in-memory baseline when account or scope changes.
  useEffect(() => {
    baselineRef.current = null;
    setNewIds(new Set());
  }, [key]);

  useEffect(() => {
    if (!ready) return;
    const currentItems = latestItemsRef.current;

    if (baselineRef.current === null) {
      const stored = readSeen(key);
      if (stored === null) {
        // First time ever seeing this scope for this account: establish quiet baseline.
        const initial: SeenMap = {};
        for (const item of currentItems) initial[item.id] = item.count;
        baselineRef.current = initial;
        writeSeen(key, initial);
        setNewIds(new Set());
        return;
      }
      baselineRef.current = { ...stored };
    }

    const baseline = baselineRef.current;
    const fresh = new Set<string>();
    for (const item of currentItems) {
      const prev = baseline[item.id];
      if (prev === undefined || item.count > prev) {
        fresh.add(item.id);
      }
    }
    setNewIds(fresh);
  }, [key, ready, signature]);

  // Mark everything shown on this visit as seen once the user leaves the view.
  useEffect(() => {
    const flush = (): void => {
      if (!readyRef.current || baselineRef.current === null) return;
      const merged: SeenMap = { ...baselineRef.current };
      for (const item of latestItemsRef.current) {
        merged[item.id] = item.count;
      }
      baselineRef.current = merged;
      writeSeen(key, merged);
    };
    window.addEventListener("pagehide", flush);
    return () => {
      window.removeEventListener("pagehide", flush);
      flush();
    };
  }, [key]);

  const dismissItem = useCallback(
    (id: string) => {
      setNewIds((current) => {
        if (!current.has(id)) return current;
        const next = new Set(current);
        next.delete(id);
        return next;
      });
      const match = latestItemsRef.current.find((item) => item.id === id);
      if (match && baselineRef.current) {
        baselineRef.current = {
          ...baselineRef.current,
          [id]: match.count,
        };
        writeSeen(key, baselineRef.current);
      }
    },
    [key],
  );

  return { newIds, dismissItem };
}
