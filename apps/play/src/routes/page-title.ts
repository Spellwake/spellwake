/** Pure browser-tab title helpers (no UI/CSS imports so unit tests can import directly). */

const DESTINATION_LABELS: Record<string, string> = {
  "open-play": "Open Play",
  collection: "Collection",
  market: "Market",
  league: "League",
};

const SECTION_LABELS: Record<string, string> = {
  "/open-play/decks": "Decks",
  "/open-play/formats": "Formats",
  "/open-play/cubes": "Cubes",
  "/open-play/custom-cards": "Custom Cards",
  "/open-play/tables": "Tables",
  "/collection/decks": "Decks",
  "/collection/cards": "Cards",
  "/collection/packs": "Packs",
  "/collection/cubes": "Cubes",
  "/collection/tables": "Tables",
  "/market/listings": "Market",
  "/market/predictions": "Predictions",
  "/market/supply": "Supply",
  "/market/my-market": "My Activity",
  "/league/events": "Events",
  "/league/milestones": "Milestones",
  "/league/ranking": "Ranking",
  "/league/standings": "Standings",
  "/league/history": "History",
};

/** Format an app tab title with the specific page/item first and brand second. */
export function formatPageTitle(title: string | null | undefined): string {
  const trimmed = title?.trim();
  return trimmed ? `${trimmed} \u2013 Spellwake` : "Spellwake";
}

/** Public pages keep their own titles while protected routes show the entry screen. */
export function pageTitleFor(
  pathname: string,
  isEntering = false,
  isUnavailable = false,
): string {
  const segments = pathname.split("/").filter(Boolean);
  const [first, second, third] = segments;

  if (first?.toLowerCase() === "crucible") {
    return "Crucible \u2013 Where worlds collide";
  }
  if (first?.toLowerCase() === "formats" && second) {
    return formatPageTitle("Format");
  }
  if (first === "agreement") {
    return formatPageTitle("Community Agreement");
  }
  if (first === "privacy") {
    return formatPageTitle("Privacy Policy");
  }
  if (first === "terms") {
    return formatPageTitle("Terms & Conditions");
  }
  if (first === "policy") {
    return formatPageTitle("Policy & Terms");
  }

  let section: string | null;
  if (isUnavailable) {
    section = "Reconnecting";
  } else if (first === "sign-up") {
    section = "Sign Up";
  } else if (first === "onboarding" || first === "username") {
    section = "Onboarding";
  } else if (first === "sign-in" || isEntering) {
    section = "Sign In";
  } else if (first === "match") {
    section = "Game";
  } else if (first === "spectate") {
    section = "Spectate";
  } else if (first === "league" && second === "history" && third) {
    section = "Replay";
  } else if (first === "decks" && second) {
    section = second === "new" ? "New Deck" : "Deck Builder";
  } else if (first === "cubes" && second) {
    section = second === "new" ? "New Cube" : "Cube Builder";
  } else if (first === "open-play" && second === "custom-cards" && third) {
    section = third === "new" ? "New Custom Card" : "Custom Card";
  } else if (first === "collection" && second === "trade" && third) {
    section = "Trade";
  } else if (first === "moderation") {
    section = "Moderation";
  } else if (first === "events") {
    if (third === "draft") section = "Draft";
    else if (third === "deckbuild") section = "Deckbuild";
    else if (third === "hub") section = "Event";
    else section = "Table";
  } else {
    const normalized = pathname.replace(/\/+$/, "") || "/";
    section =
      SECTION_LABELS[normalized] ??
      (first ? (DESTINATION_LABELS[first] ?? null) : null);
  }

  return formatPageTitle(section);
}
