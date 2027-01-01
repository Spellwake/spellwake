/**
 * Runtime `<head>` SEO metadata synchronization for client-side SPA routes.
 * Keeps `<link rel="canonical">`, `<meta name="description">`, and
 * `<meta name="robots">` accurate across public pages (`/crucible`,
 * `/formats/:code`, `/agreement`, `/privacy`, `/terms`) and marks private
 * authenticated app routes as `noindex, nofollow`.
 */

const PLAY_ORIGIN = "https://app.spellwake.com";

const PUBLIC_DESCRIPTIONS: Record<string, string> = {
  "/": "For everyone. Free forever. Open source. In Open Play, play with friends and bots using any cards and decks you’d like. In Collection Play, build your collection and make decks from a limited card pool. Open packs and trade for cards with coins.",
  "/crucible":
    "Explore Crucible, Spellwake’s rotating Constructed format for Magic: The Gathering (MTG) with curated set blocks, ban lists, and live deckbuilding.",
  "/agreement":
    "Read Spellwake’s Community Agreement: free forever, no real-money card or coin sales, open-source rules engine, and player-first guidelines.",
  "/privacy":
    "Read how Spellwake handles account data, session security, and privacy across the web app and desktop clients.",
  "/terms":
    "Read Spellwake’s Terms & Conditions for the unofficial open-source MTG digital tabletop.",
};

function upsertMeta(name: string, content: string): void {
  if (typeof document === "undefined") return;
  let el = document.head.querySelector<HTMLMetaElement>(`meta[name="${name}"]`);
  if (!el) {
    el = document.createElement("meta");
    el.setAttribute("name", name);
    document.head.appendChild(el);
  }
  if (el.getAttribute("content") !== content) {
    el.setAttribute("content", content);
  }
}

function upsertCanonical(href: string): void {
  if (typeof document === "undefined") return;
  let el = document.head.querySelector<HTMLLinkElement>('link[rel="canonical"]');
  if (!el) {
    el = document.createElement("link");
    el.setAttribute("rel", "canonical");
    document.head.appendChild(el);
  }
  if (el.getAttribute("href") !== href) {
    el.setAttribute("href", href);
  }
}

export function syncDocumentMeta(
  pathname: string,
  options?: {
    description?: string | null;
    isPublicOverride?: boolean;
  },
): void {
  if (typeof document === "undefined") return;
  const normalized = pathname.replace(/\/+$/, "") || "/";
  const lower = normalized.toLowerCase();
  const isKnownPublic =
    options?.isPublicOverride === true ||
    Object.prototype.hasOwnProperty.call(PUBLIC_DESCRIPTIONS, lower) ||
    lower.startsWith("/formats/");

  const canonical =
    lower === "/" ? `${PLAY_ORIGIN}/` : `${PLAY_ORIGIN}${normalized}`;
  upsertCanonical(canonical);
  upsertMeta(
    "robots",
    isKnownPublic ? "index, follow, max-image-preview:large" : "noindex, nofollow",
  );

  const description =
    options?.description?.trim() || PUBLIC_DESCRIPTIONS[lower] || null;
  if (description) {
    upsertMeta("description", description);
  }
}
