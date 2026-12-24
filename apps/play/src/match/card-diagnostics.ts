import {
  CARD_DIAGNOSTICS_WINDOW_KEY,
  type CardActorDiagnosticSnapshot,
  type CardDiagnosticsSnapshot,
  type FoilStageDiagnostics,
  type LibraryBackDiagnostics,
  type LiveSceneDiagnosticsSnapshot,
  type SpellwakeCardDiagnosticsBridge,
} from "@spellwake/game-scene";

export {
  CARD_DIAGNOSTICS_WINDOW_KEY,
  type CardActorDiagnosticSnapshot,
  type CardDiagnosticsSnapshot,
  type FoilStageDiagnostics,
  type LibraryBackDiagnostics,
  type LiveSceneDiagnosticsSnapshot,
  type SpellwakeCardDiagnosticsBridge,
};

declare global {
  interface Window {
    __SPELLWAKE_ENABLE_CARD_DIAGNOSTICS__?: boolean | undefined;
    [CARD_DIAGNOSTICS_WINDOW_KEY]?: SpellwakeCardDiagnosticsBridge | undefined;
  }
}

/** Read the opt-in card diagnostics snapshot if diagnostics are enabled on `window`. */
export function readWindowCardDiagnostics(): CardDiagnosticsSnapshot | null {
  if (typeof window === "undefined") return null;
  return window[CARD_DIAGNOSTICS_WINDOW_KEY]?.getSnapshot() ?? null;
}
