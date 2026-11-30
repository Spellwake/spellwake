import { useMemo, useState } from "react";
import { atom, useAtom, useAtomValue } from "jotai";
import { atomWithStorage } from "jotai/utils";
import {
  formatRankLabel,
  getUnlockedPatreonTiers,
  parsePatreonTier,
  parsePortraitBadgeSelection,
  parseRankTier,
  pickHighestRank,
  rankToSealId,
  resolvePortraitSealId,
  type PatreonTier,
  type PortraitSealId,
  type RankBadgeInput,
} from "@spellwake/rank-emblem/spec";
import { useBuilderCatalogue } from "../data/builder-catalogue";
import { failed, succeeded, type Outcome } from "../decks/deck-sources";
import type {
  AccountSettingsSource,
  ArtChoice,
  BadgeChoice,
  OwnIdentity,
  PatreonLink,
  PublicProfileSource,
  PurchaseRow,
  RankRow,
} from "./account-sources";
import { CENTRED, type PortraitCrop } from "./portrait-crop";
import { seal2dUrl } from "./seal-assets";

/**
 * The local preview of an account: a stand-in person whose picture, badge and
 * Patreon link are kept in this browser. Nothing here reaches an account, a
 * payment provider or Patreon's records.
 */
export const DEMO_USERNAME = "Planeswalker";

/** Default Magic: The Gathering card portrait shown until the player picks another card. */
const DEFAULT_PORTRAIT_ART: ArtChoice = {
  id: "Serra Angel",
  name: "Serra Angel",
  artist: "Greg Staples",
  artUrl:
    "https://cards.scryfall.io/art_crop/front/b/8/b8c5e74c-96e7-4a1f-93b7-14d776fe4b2d.jpg?1787563091",
};

type DemoProfile = {
  art: ArtChoice | null;
  crop: PortraitCrop;
  badge: BadgeChoice;
  patreon: Exclude<PatreonLink, "unknown">;
  patreonTier?: PatreonTier | null;
};
const demoProfileAtom = atomWithStorage<DemoProfile>(
  "spellwake:account:demo:v1",
  {
    art: DEFAULT_PORTRAIT_ART,
    crop: CENTRED,
    badge: "none",
    patreon: "unlinked",
    patreonTier: null,
  },
);
/** Kept only until the page reloads, so the preview cannot lock itself out. */
const demoDeletionAtom = atom<"none" | "requested">("none");

const DEMO_OWN_RANKS: readonly RankBadgeInput[] = [
  { tier: "diamond", division: 1, rating: 1875 },
  { tier: "bronze", division: 1, rating: 1050 },
];
const DEMO_HIGHEST_RANK = pickHighestRank(DEMO_OWN_RANKS);

const rank = (
  name: string,
  rating = 1240,
): { name: string; emblemUrl: string } => {
  const tier = parseRankTier(name);
  if (!tier) {
    return {
      name,
      emblemUrl: seal2dUrl("default-unbadged"),
    };
  }
  const sealId = rankToSealId({ tier, rating });
  const resolved = pickHighestRank([{ tier, rating }]);
  return {
    name: formatRankLabel(tier, resolved?.division ?? null),
    emblemUrl: seal2dUrl(sealId),
  };
};
const record = (
  wins: number,
  losses: number,
  draws = 0,
): RankRow["record"] => ({ wins, losses, draws });

const PURCHASES: readonly PurchaseRow[] = [
  ["Midnight sleeve", "2026-11-01", "$2.99 USD", "Paid"],
  ["Stormglass dice", "2026-11-02", "$3.00 USD", "Pending"],
  ["Forest sleeve", "2026-11-02", "$1.00 USD", "Refunded"],
  ["Moonstone back", "2026-11-03", "$1.00 USD", "Reversed"],
  ["Ember sleeve", "2026-11-05", "$2.99 USD", "Paid"],
  ["Twilight sleeve", "2026-11-08", "$4.99 USD", "Canceled"],
  ["Ivory dice", "2026-11-11", "$3.00 USD", "Paid"],
  ["Windswept Castle playmat", "2026-11-14", "$3.99 USD", "Paid"],
  ["Storm sleeve", "2026-11-17", "$2.99 USD", "Paid"],
].map(([item, date, amount, status], index) => ({
  id: `preview-purchase-${index + 1}`,
  item,
  date: `${date}T12:00:00Z`,
  amount,
  status,
})) as PurchaseRow[];
const PURCHASE_PAGE = 4;

const done = (): Promise<Outcome> => Promise.resolve(succeeded(undefined));
/** Long enough for a working notice to be read. */
const pause = (): Promise<void> =>
  new Promise((resolve) => window.setTimeout(resolve, 600));

/** The preview person's picture and badge, for the header. */
export function useDemoIdentity(): OwnIdentity {
  const profile = useAtomValue(demoProfileAtom);
  const art =
    profile.art && !profile.art.artUrl.includes("f949cbb1")
      ? profile.art
      : DEFAULT_PORTRAIT_ART;
  const activeTier: PatreonTier | null =
    profile.patreon === "active"
      ? (parsePatreonTier(profile.patreonTier) ?? "archmage")
      : null;
  const badge = parsePortraitBadgeSelection(profile.badge, activeTier);
  const sealId = resolvePortraitSealId({
    context: "profile",
    selectedBadge: badge,
    activePatreonTier: activeTier,
    highestRank: DEMO_HIGHEST_RANK,
  });
  const formatRankSeals: Record<string, PortraitSealId> = {
    commander: rankToSealId({ tier: "diamond", rating: 1860 }),
    standard: rankToSealId({ tier: "platinum", rating: 1620 }),
    modern: rankToSealId({ tier: "gold", rating: 1380 }),
    pioneer: rankToSealId({ tier: "silver", rating: 1255 }),
    pauper: rankToSealId({ tier: "bronze", rating: 1060 }),
  };
  return {
    portrait: { artUrl: art.artUrl, crop: profile.crop },
    badge,
    sealId,
    formatRankSeals,
  };
}

export function useDemoAccountSettings(): AccountSettingsSource {
  const [profile, setProfile] = useAtom(demoProfileAtom);
  const [deletion, setDeletion] = useAtom(demoDeletionAtom);
  const { catalogue, hasFailed } = useBuilderCatalogue();
  const [query, setQuery] = useState("");
  const [pages, setPages] = useState(1);
  const results = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return (catalogue?.cards ?? [])
      .filter((card) => card.name.toLowerCase().includes(needle))
      .sort((a, b) => a.name.localeCompare(b.name))
      .map((card) => ({
        id: card.name,
        name: card.name,
        artist: card.artist,
        artUrl: card.artUrl,
      }));
  }, [catalogue, query]);
  const shown = PURCHASES.slice(0, pages * PURCHASE_PAGE);
  const activeArt = profile.art ?? DEFAULT_PORTRAIT_ART;
  const activeTier: PatreonTier | null =
    profile.patreon === "active"
      ? (parsePatreonTier(profile.patreonTier) ?? "archmage")
      : null;
  const badge = parsePortraitBadgeSelection(profile.badge, activeTier);
  const sealId = resolvePortraitSealId({
    context: "profile",
    selectedBadge: badge,
    activePatreonTier: activeTier,
    highestRank: DEMO_HIGHEST_RANK,
  });
  return {
    status: "ready",
    username: DEMO_USERNAME,
    portrait: { artUrl: activeArt.artUrl, crop: profile.crop },
    badge,
    sealId,
    picture: {
      search: {
        query,
        setQuery,
        state: hasFailed ? "failed" : catalogue ? "ready" : "loading",
        results,
      },
      save: async (art, crop) => {
        await pause();
        setProfile((current) => ({ ...current, art, crop }));
        return succeeded(undefined);
      },
    },
    badges: {
      activePatreonTier: activeTier,
      highestRank: DEMO_HIGHEST_RANK,
      save: async (nextBadge) => {
        await pause();
        if (nextBadge.startsWith("patreon:")) {
          const req = parsePatreonTier(nextBadge.slice("patreon:".length));
          if (!req || !activeTier || !getUnlockedPatreonTiers(activeTier).includes(req)) {
            return failed("Couldn’t save badge.");
          }
        }
        setProfile((current) => ({ ...current, badge: nextBadge }));
        return succeeded(undefined);
      },
    },
    patreon: {
      link: profile.patreon,
      tier: activeTier,
      // Stands in for the round trip through Patreon's own authorisation.
      connect: async () => {
        await pause();
        setProfile((current) => ({
          ...current,
          patreon: "active",
          patreonTier: "archmage",
        }));
        return succeeded(undefined);
      },
      manage: () => {
        window.open(
          "https://www.patreon.com/settings/memberships",
          "_blank",
          "noopener",
        );
        return done();
      },
      isLinking: false,
      problem: null,
      dismissProblem: () => undefined,
    },
    billing: {
      // There is no hosted billing page to open from a preview.
      manage: null,
      purchases: {
        state: "ready",
        rows: shown,
        loadMore:
          shown.length < PURCHASES.length
            ? () => setPages((count) => count + 1)
            : null,
      },
    },
    deletion: {
      state: deletion,
      request: async () => {
        await pause();
        setDeletion("requested");
        return succeeded(undefined);
      },
    },
  };
}

const SEASON = "Oct–Dec 2026";
/** Stand-in players the preview can show a profile for. */
const PLAYERS: Readonly<
  Record<
    string,
    {
      username: string;
      art: string | null;
      canMessage: boolean;
      ranks: RankRow[];
    }
  >
> = {
  emberfox: {
    username: "EmberFox",
    art: "Goblin Guide",
    canMessage: true,
    ranks: [
      {
        format: "Modern",
        tier: rank("Mythic"),
        rating: 2216,
        record: record(40, 12),
      },
      {
        format: "Standard",
        tier: rank("Gold"),
        rating: 1420,
        record: record(18, 12),
      },
      {
        format: "Commander",
        tier: rank("Silver"),
        rating: 1240,
        record: record(12, 8),
      },
    ],
  },
  mosswitch: {
    username: "Mosswitch",
    art: "Aether Vial",
    canMessage: false,
    ranks: [
      {
        format: "Modern",
        tier: rank("Mythic"),
        rating: 2132,
        record: record(35, 15),
      },
      {
        format: "Standard",
        tier: rank("Diamond"),
        rating: 1688,
        record: record(27, 14, 1),
      },
      {
        format: "Commander",
        tier: rank("Platinum"),
        rating: 1502,
        record: record(22, 16),
      },
      {
        format: "Legacy",
        tier: rank("Gold"),
        rating: 1384,
        record: record(14, 11),
      },
      {
        format: "Pioneer",
        tier: rank("Gold"),
        rating: 1310,
        record: record(11, 9, 2),
      },
      {
        format: "Pauper",
        tier: rank("Silver"),
        rating: 1205,
        record: record(9, 8),
      },
      {
        format: "Vintage",
        tier: rank("Bronze"),
        rating: 1040,
        record: record(3, 6),
      },
      { format: "Premodern", tier: null, rating: 1000, record: record(0, 0) },
    ],
  },
  moonwatcher: {
    username: "Moonwatcher",
    art: "Conspicuous Snoop",
    canMessage: false,
    ranks: [],
  },
  // A long name, to hold the layout to its reserved column.
  archivist: {
    username: "Grand_Archivist_of_the_Ninth",
    art: null,
    canMessage: true,
    ranks: [
      {
        format: "Modern",
        tier: rank("Platinum"),
        rating: 1544,
        record: record(21, 17),
      },
    ],
  },
};

/**
 * A preview profile by ID. `me` is the preview person's own public profile.
 * Any other unknown ID is an unavailable player.
 */
export function useDemoPublicProfile(playerId: string): PublicProfileSource {
  const own = useAtomValue(demoProfileAtom);
  const { catalogue, hasFailed } = useBuilderCatalogue();
  if (playerId === "me") {
    const activeTier: PatreonTier | null =
      own.patreon === "active"
        ? (parsePatreonTier(own.patreonTier) ?? "archmage")
        : null;
    const badge = parsePortraitBadgeSelection(own.badge, activeTier);
    const sealId = resolvePortraitSealId({
      context: "profile",
      selectedBadge: badge,
      activePatreonTier: activeTier,
      highestRank: DEMO_HIGHEST_RANK,
    });
    return {
      status: "ready",
      username: DEMO_USERNAME,
      portrait: own.art ? { artUrl: own.art.artUrl, crop: own.crop } : null,
      badge,
      sealId,
      season: SEASON,
      ranks: [
        {
          format: "Commander",
          tier: rank("Diamond", 1875),
          rating: 1875,
          record: record(26, 9),
        },
        {
          format: "Modern",
          tier: rank("Bronze", 1050),
          rating: 1050,
          record: record(8, 7),
        },
      ],
      isStale: false,
      message: null,
    };
  }
  const player = PLAYERS[playerId];
  if (!player) return { status: "unavailable" };
  if (!catalogue && !hasFailed) return { status: "loading" };
  const art = catalogue?.cards.find((card) => card.name === player.art);
  const badge: BadgeChoice =
    playerId === "emberfox"
      ? "patreon:benefactor"
      : playerId === "mosswitch"
        ? "rank"
        : "none";
  const highestRank = pickHighestRank(
    player.ranks
      .filter((r) => r.tier !== null)
      .map((r) => ({ tier: r.tier!.name.split(" ")[0] ?? "", rating: r.rating })),
  );
  const sealId = resolvePortraitSealId({
    context: "profile",
    selectedBadge: badge,
    activePatreonTier: playerId === "emberfox" ? "benefactor" : null,
    highestRank,
  });
  return {
    status: "ready",
    username: player.username,
    portrait: art ? { artUrl: art.artUrl, crop: CENTRED } : null,
    badge,
    sealId,
    season: SEASON,
    ranks: player.ranks,
    isStale: false,
    // Messaging is not built, so the conversation cannot open yet.
    message: player.canMessage
      ? () => Promise.resolve(failed("Couldn’t open conversation."))
      : null,
  };
}
