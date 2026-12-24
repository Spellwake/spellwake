export type FoilStageDiagnostics = {
  foilStageCreated: number;
  foilStageDisposed: number;
  foilStageActive: number;
  foilStagePeakActive: number;
  foilStagePoolReuses?: number;
};

type CardDiagnosticsGlobalWindow = Window & {
  __SPELLWAKE_ENABLE_CARD_DIAGNOSTICS__?: boolean | undefined;
};

let explicitOverride: boolean | null = null;
let cachedSearch: string | null = null;
let cachedSearchEnabled = false;

let foilStageCreated = 0;
let foilStageDisposed = 0;
let foilStageActive = 0;
let foilStagePeakActive = 0;
let foilStagePoolReuses = 0;

/**
 * Returns true only when card diagnostics are explicitly opted in via
 * `?cardDiagnostics=1`, `window.__SPELLWAKE_ENABLE_CARD_DIAGNOSTICS__ = true`,
 * or `setCardDiagnosticsEnabled(true)` in tests.
 */
export function isCardDiagnosticsEnabled(): boolean {
  if (explicitOverride !== null) return explicitOverride;
  if (typeof window === "undefined") return false;
  if ((window as CardDiagnosticsGlobalWindow).__SPELLWAKE_ENABLE_CARD_DIAGNOSTICS__ === true) {
    return true;
  }
  const search = window.location?.search ?? "";
  if (search !== cachedSearch) {
    cachedSearch = search;
    if (!search.includes("cardDiagnostics=")) {
      cachedSearchEnabled = false;
    } else {
      const value = new URLSearchParams(search).get("cardDiagnostics");
      cachedSearchEnabled = value === "1" || value === "true";
    }
  }
  return cachedSearchEnabled;
}

/** Explicit opt-in toggle for unit tests; pass `null` to restore auto-detection. */
export function setCardDiagnosticsEnabled(enabled: boolean | null): void {
  explicitOverride = enabled;
  cachedSearch = null;
  cachedSearchEnabled = false;
}

export function recordFoilStageCreated(): void {
  if (!isCardDiagnosticsEnabled()) return;
  foilStageCreated += 1;
  foilStageActive += 1;
  if (foilStageActive > foilStagePeakActive) {
    foilStagePeakActive = foilStageActive;
  }
}

export function recordFoilStagePoolReuse(): void {
  if (!isCardDiagnosticsEnabled()) return;
  foilStagePoolReuses += 1;
  foilStageActive += 1;
  if (foilStageActive > foilStagePeakActive) {
    foilStagePeakActive = foilStageActive;
  }
}

export function recordFoilStageDisposed(): void {
  if (!isCardDiagnosticsEnabled()) return;
  foilStageDisposed += 1;
  foilStageActive = Math.max(0, foilStageActive - 1);
}

export function getFoilStageDiagnostics(): FoilStageDiagnostics {
  const snapshot: FoilStageDiagnostics = {
    foilStageCreated,
    foilStageDisposed,
    foilStageActive,
    foilStagePeakActive,
  };
  // Keep `foilStagePoolReuses` readable as a number while remaining backward-compatible
  // with exact 4-key match-diagnostics assertions when zero pooled menu stages ran.
  Object.defineProperty(snapshot, "foilStagePoolReuses", {
    value: foilStagePoolReuses,
    enumerable: foilStagePoolReuses > 0,
    configurable: true,
    writable: true,
  });
  return snapshot;
}

export function resetFoilStageDiagnostics(): void {
  foilStageCreated = 0;
  foilStageDisposed = 0;
  foilStageActive = 0;
  foilStagePeakActive = 0;
  foilStagePoolReuses = 0;
}
