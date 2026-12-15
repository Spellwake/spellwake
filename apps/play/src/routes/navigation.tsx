import type { ReactElement } from "react";
import { Calendar, List, Scale, Swords, Trophy } from "@spellwake/ui/icons";
import {
  CardsIcon,
  CubesIcon,
  DecksIcon,
  HistoryIcon,
  ListingsIcon,
  PacksIcon,
  PredictionsIcon,
  SeasonIcon,
  StandingsIcon,
  SupplyIcon,
} from "@spellwake/ui";

export type SectionLink = {
  path: string;
  label: string;
  icon: ReactElement;
  placement?: "top" | "bottom";
};
export type Destination = {
  id: "open-play" | "collection" | "market" | "league";
  label: string;
  /** Where the destination opens. Sections remember nothing between visits yet. */
  path: string;
  /** Compact-layout glyph. Desktop destinations are labels only. */
  icon: ReactElement;
  sections: readonly SectionLink[];
};

/** Primary destinations in reading order. Route transitions follow this order. */
export const destinations: readonly Destination[] = [
  {
    id: "open-play",
    label: "Open Play",
    path: "/open-play/decks",
    icon: <Swords />,
    sections: [
      { path: "/open-play/decks", label: "Decks", icon: <DecksIcon /> },
      { path: "/open-play/cubes", label: "Cubes", icon: <CubesIcon /> },
      {
        path: "/open-play/custom-cards",
        label: "Custom Cards",
        icon: <CardsIcon />,
      },
      {
        path: "/open-play/tables",
        label: "Tables",
        icon: <Swords />,
        placement: "bottom",
      },
    ],
  },
  {
    id: "collection",
    label: "Collection",
    path: "/collection/decks",
    icon: <DecksIcon />,
    sections: [
      { path: "/collection/decks", label: "Decks", icon: <DecksIcon /> },
      { path: "/collection/cards", label: "Cards", icon: <CardsIcon /> },
      { path: "/collection/packs", label: "Packs", icon: <PacksIcon /> },
      { path: "/collection/cubes", label: "Cubes", icon: <CubesIcon /> },
      {
        path: "/collection/tables",
        label: "Tables",
        icon: <Swords />,
        placement: "bottom",
      },
    ],
  },
  {
    id: "market",
    label: "Market",
    path: "/market/listings",
    icon: <Scale />,
    sections: [
      { path: "/market/listings", label: "Market", icon: <ListingsIcon /> },
      {
        path: "/market/predictions",
        label: "Predictions",
        icon: <PredictionsIcon />,
      },
      { path: "/market/supply", label: "Supply", icon: <SupplyIcon /> },
      {
        path: "/market/my-market",
        label: "My activity",
        icon: <List />,
        placement: "bottom",
      },
    ],
  },
  {
    id: "league",
    label: "League",
    path: "/league/events",
    icon: <Trophy />,
    sections: [
      { path: "/league/events", label: "Events", icon: <Calendar /> },
      { path: "/league/milestones", label: "Milestones", icon: <Trophy /> },
      { path: "/league/ranking", label: "Ranking", icon: <SeasonIcon /> },
      {
        path: "/league/standings",
        label: "Standings",
        icon: <StandingsIcon />,
      },
      {
        path: "/league/history",
        label: "History",
        icon: <HistoryIcon />,
        placement: "bottom",
      },
    ],
  },
];

/** The destination that owns a pathname, if any. */
export function destinationFor(pathname: string): Destination | undefined {
  const head = pathname.split("/")[1];
  return destinations.find((destination) => destination.id === head);
}

/** Public pages keep their own titles while protected routes show the entry screen. */
export function pageTitleFor(pathname: string, isEntering = false): string {
  const segments = pathname.split("/").filter(Boolean);
  const [first, second, third] = segments;

  if (first?.toLowerCase() === "crucible") {
    return "Crucible \u2013 Where worlds collide";
  }
  if (first === "agreement") {
    return "Spellwake \u2013 Community Agreement";
  }
  if (first === "privacy") {
    return "Spellwake \u2013 Privacy Policy";
  }
  if (first === "terms") {
    return "Spellwake \u2013 Terms & Conditions";
  }
  if (first === "policy") {
    return "Spellwake \u2013 Policy & Terms";
  }

  let section: string | null = null;
  if (first === "sign-up") {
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
    section = "Deck Builder";
  } else if (first === "cubes" && second) {
    section = "Cube Builder";
  } else if (first === "events") {
    if (third === "draft") section = "Draft";
    else if (third === "deckbuild") section = "Deckbuild";
    else section = "Event";
  } else {
    section = destinationFor(pathname)?.label ?? null;
  }

  return section ? `Spellwake \u2013 ${section}` : "Spellwake";
}

/** Signed distance between two destinations in reading order. */
export function travelDirection(from: string, to: string): -1 | 0 | 1 {
  const start = destinations.findIndex((d) => d === destinationFor(from));
  const end = destinations.findIndex((d) => d === destinationFor(to));
  if (start < 0 || end < 0 || start === end) return 0;
  return end > start ? 1 : -1;
}
