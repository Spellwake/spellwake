import { useEffect } from "react";
import { atom, useSetAtom } from "jotai";

export type PageTitleOverride = {
  owner: symbol;
  title: string;
};

/**
 * Dynamic document-title override set by mounted entity routes (deck/cube/card
 * builders, events, trades, live matches, replays, and spectator views).
 * AppShell formats this as `<title> – Spellwake` and falls back to
 * `pageTitleFor(location.pathname)` when null or while the entry gate is shown.
 */
export const pageTitleOverrideAtom = atom<PageTitleOverride | null>(null);

/**
 * Publish a specific entity title for the active browser tab (e.g. deck name,
 * cube name, custom card name, event title, or opponent). Cleans up only when
 * this hook instance still owns the override, avoiding stale-unmount races.
 */
export function usePageTitle(title: string | null | undefined): void {
  const setOverride = useSetAtom(pageTitleOverrideAtom);

  useEffect(() => {
    const trimmed = title?.trim();
    if (!trimmed) return;
    const owner = Symbol("page-title");
    setOverride({ owner, title: trimmed });
    return () => {
      setOverride((current) => (current?.owner === owner ? null : current));
    };
  }, [setOverride, title]);
}
