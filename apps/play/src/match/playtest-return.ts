const SAFE_CUSTOM_CARD_RETURN_RE =
  /^\/open-play\/custom-cards(\/[0-9a-f-]{36})?(\?card=[0-9a-f-]{36})?$/i;

export function sanitizePlaytestReturnPath(raw: string | null | undefined): string | null {
  return raw && SAFE_CUSTOM_CARD_RETURN_RE.test(raw) ? raw : null;
}

// Rejoining a playtest opens the table by match alone, without the link it was
// launched from. Only one match can be active, so one remembered card is enough.
const key = "spellwake.playtest-return.v1";

export function rememberPlaytestReturn(matchId: string, path: string): void {
  try {
    localStorage.setItem(key, JSON.stringify({ matchId, path }));
  } catch {
    // Without storage the launch link still carries the way back.
  }
}

export function rememberedPlaytestReturn(matchId: string | null): string | null {
  if (!matchId) return null;
  try {
    const saved = JSON.parse(localStorage.getItem(key) ?? "null");
    return saved?.matchId === matchId ? sanitizePlaytestReturnPath(saved.path) : null;
  } catch {
    return null;
  }
}
