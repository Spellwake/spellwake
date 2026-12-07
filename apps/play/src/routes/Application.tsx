import type { ReactElement } from "react";
import {
  createBrowserRouter,
  Navigate,
  RouterProvider,
  type RouteObject,
} from "react-router-dom";
import { NuqsAdapter } from "nuqs/adapters/react-router/v7";
import { Toaster } from "@spellwake/ui";
import { AppShell } from "../components/shell/AppShell";
import { DeletionRecovery } from "../account/DeletionRecovery";
import { AccountProvider } from "../auth/AccountProvider";
import { CardsRoute, PacksRoute } from "../collection/CollectionRoutes";
import { DeckBuilderRoute, DeckShelfRoute } from "../decks/DeckRoutes";
import {
  EventsRoute,
  HistoryRoute,
  ReplayRoute,
  SeasonRoute,
  StandingsRoute,
} from "../league/LeagueRoutes";
import { LobbyRoute } from "../lobby/LobbyRoutes";
import {
  ListingsRoute,
  MyMarketRoute,
  PredictionsRoute,
  SupplyRoute,
} from "../market/MarketRoutes";
import { MatchRoute } from "../match/MatchRoutes";
import { SpectatorRoute } from "./match/SpectatorRoute";
import { TradeRoute } from "../trade/TradeRoutes";
import {
  AccountGate,
  AuthCallbackRoute,
  EntryRoute,
} from "./entry/EntryRoutes";
import type { FrameHandle } from "./frame-mode";
import { PatreonReturnRoute } from "./patreon/PatreonReturnRoute";
import {
  CustomCardBuilderRoute,
  CustomCardsStudioRoute,
} from "./custom-cards/CustomCardsStudioRoute";
import { CubeBuilderRoute } from "./cubes/CubeBuilderRoute";
import { CubeShelfRoute } from "./cubes/CubeShelfRoute";
import { UnifiedEventLobbyRoute } from "./events/UnifiedEventLobbyRoute";
import { EventDraftPage } from "./events/EventDraftPage";
import { EventDeckbuildPage } from "./events/EventDeckbuildPage";
import { TournamentHubPage } from "./events/TournamentHubPage";
import { OnboardingRoute } from "./onboarding/OnboardingRoute";
import { MilestonesPage } from "./league/MilestonesPage";
import { RouteErrorBoundary } from "./RouteErrorBoundary";

/** A screen of the signed-in app. In a configured build it waits behind account entry. */
const gated = (element: ReactElement): ReactElement => (
  <AccountGate>{element}</AccountGate>
);
const entry = { frame: "focus" } satisfies FrameHandle;
const immersive = { frame: "immersive" } satisfies FrameHandle;

/**
 * Development-only 3D tabletop game engine probes. A production build drops them.
 * DEMO_DATA_MUST_DELETE once live match wiring replaces local 3D engine harnesses.
 */
const probes: RouteObject[] = import.meta.env.DEV
  ? [
      {
        path: "probe/match",
        handle: immersive,
        lazy: async () => ({
          Component: (await import("./probes/MatchProbe")).MatchProbe,
        }),
      },
      {
        path: "probe/table",
        handle: immersive,
        lazy: async () => ({
          Component: (await import("./probes/MatchTableProbe")).MatchTableProbe,
        }),
      },
      {
        path: "probe/scene",
        handle: immersive,
        lazy: async () => ({
          Component: (await import("./probes/SceneHarnessProbe"))
            .SceneHarnessProbe,
        }),
      },
    ]
  : [];

const router = createBrowserRouter(
  [
    {
      element: <AppShell />,
      errorElement: <RouteErrorBoundary />,
      children: [
        { index: true, element: <Navigate to="/collection/decks" replace /> },
        {
          path: "open-play",
          element: <Navigate to="/open-play/decks" replace />,
        },
        {
          path: "open-play/decks",
          element: gated(<DeckShelfRoute mode="open" />),
        },
        {
          path: "open-play/cubes",
          element: gated(<CubeShelfRoute mode="open" />),
        },
        {
          path: "open-play/custom-cards",
          element: gated(<CustomCardsStudioRoute />),
        },
        {
          path: "open-play/custom-cards/new",
          element: gated(<CustomCardBuilderRoute />),
          handle: { frame: "focus" },
        },
        {
          path: "open-play/custom-cards/:cardId",
          element: gated(<CustomCardBuilderRoute />),
          handle: { frame: "focus" },
        },
        {
          path: "open-play/tables",
          element: gated(<UnifiedEventLobbyRoute mode="open" />),
        },
        {
          path: "collection/cubes",
          element: gated(<CubeShelfRoute mode="collection" />),
        },
        {
          path: "collection/tables",
          element: gated(<UnifiedEventLobbyRoute mode="collection" />),
        },
        {
          path: "cubes",
          element: <Navigate to="/collection/cubes" replace />,
        },
        {
          path: "cubes/:cubeId",
          handle: entry,
          element: gated(<CubeBuilderRoute />),
        },
        {
          path: "events/create",
          handle: entry,
          element: gated(<UnifiedEventLobbyRoute />),
        },
        {
          path: "events/:eventId",
          handle: entry,
          element: gated(<UnifiedEventLobbyRoute />),
        },
        {
          path: "events/:eventId/draft",
          handle: entry,
          element: gated(<EventDraftPage />),
        },
        {
          path: "events/:eventId/deckbuild",
          handle: entry,
          element: gated(<EventDeckbuildPage />),
        },
        {
          path: "events/:eventId/hub",
          handle: entry,
          element: gated(<TournamentHubPage />),
        },
        { path: "open-play/lobby", element: gated(<LobbyRoute mode="open" />) },
        {
          path: "collection/lobby",
          element: gated(<LobbyRoute mode="collection" />),
        },
        {
          path: "collection",
          element: <Navigate to="/collection/decks" replace />,
        },
        {
          path: "collection/decks",
          element: gated(<DeckShelfRoute mode="collection" />),
        },
        { path: "collection/cards", element: gated(<CardsRoute />) },
        { path: "collection/packs", element: gated(<PacksRoute />) },
        {
          path: "collection/trade/:personId",
          handle: entry,
          element: gated(<TradeRoute />),
        },
        { path: "market/listings", element: gated(<ListingsRoute />) },
        { path: "market/predictions", element: gated(<PredictionsRoute />) },
        { path: "market/supply", element: gated(<SupplyRoute />) },
        { path: "market/my-market", element: gated(<MyMarketRoute />) },
        { path: "league/events", element: gated(<EventsRoute />) },
        { path: "league/milestones", element: gated(<MilestonesPage />) },
        { path: "league/ranking", element: gated(<SeasonRoute />) },
        {
          path: "league/season",
          element: <Navigate to="/league/ranking" replace />,
        },
        { path: "league/standings", element: gated(<StandingsRoute />) },
        { path: "league/history", element: gated(<HistoryRoute />) },
        {
          path: "league/history/:matchId",
          handle: immersive,
          element: gated(<ReplayRoute />),
        },
        {
          path: "decks/import",
          element: <Navigate to="/collection/decks?import=true" replace />,
        },
        {
          path: "decks/:deckId",
          handle: entry,
          element: gated(<DeckBuilderRoute />),
        },
        {
          path: "sign-in",
          handle: entry,
          element: <EntryRoute mode="sign-in" />,
        },
        {
          path: "sign-up",
          handle: entry,
          element: <EntryRoute mode="sign-up" />,
        },
        {
          path: "auth/callback",
          handle: entry,
          element: <AuthCallbackRoute />,
        },
        { path: "username", handle: entry, element: <OnboardingRoute /> },
        { path: "onboarding", handle: entry, element: <OnboardingRoute /> },
        // Where Patreon returns a person. It only reopens Account settings.
        {
          path: "patreon/return",
          handle: entry,
          element: <PatreonReturnRoute />,
        },
        { path: "lobby", element: <Navigate to="/open-play/lobby" replace /> },
        { path: "match", handle: immersive, element: gated(<MatchRoute />) },
        {
          path: "match/:gameId",
          handle: immersive,
          element: gated(<MatchRoute />),
        },
        {
          path: "spectate",
          handle: immersive,
          element: gated(<SpectatorRoute />),
        },
        {
          path: "spectate/:matchId",
          handle: immersive,
          element: gated(<SpectatorRoute />),
        },
        // View profile and Account settings are one dialog, opened over a screen.
        {
          path: "profile",
          element: <Navigate to="/collection/decks?account=profile" replace />,
        },
        {
          path: "cosmetics",
          element: <Navigate to="/collection/decks?cosmetics=owned" replace />,
        },
        {
          path: "default-settings",
          element: <Navigate to="/collection/decks?cosmetics=owned" replace />,
        },
        {
          path: "account",
          element: <Navigate to="/collection/decks?account=profile" replace />,
        },
        ...probes,
        { path: "*", element: <Navigate to="/collection/decks" replace /> },
      ],
    },
  ],
  { basename: import.meta.env.BASE_URL.replace(/\/$/, "") || "/" },
);

/**
 * Routes for the shared browser and Tauri application. The account provider
 * owns the one query cache, so a change of sign-in clears every owner's data.
 */
export function Application(): ReactElement {
  return (
    <AccountProvider>
      <DeletionRecovery />
      <NuqsAdapter>
        <RouterProvider router={router} />
      </NuqsAdapter>
      <Toaster />
    </AccountProvider>
  );
}
