import { Suspense, lazy, useSyncExternalStore, type ReactElement } from "react";
import {
  createBrowserRouter,
  Navigate,
  RouterProvider,
} from "react-router-dom";
import { NuqsAdapter } from "nuqs/adapters/react-router/v7";
import { Toaster } from "@spellwake/ui";
import { AppShell } from "../components/shell/AppShell";
import { EmblemLoader } from "../components/shell/EmblemLoader";
import { DeletionRecovery } from "../account/DeletionRecovery";
import { AccountProvider } from "../auth/AccountProvider";
import { InstalledHome } from "../pwa/InstalledHome";
import { standalone, webHost } from "../pwa/runtime";
import { KofiClaimRoute } from "./cosmetics/KofiClaimRoute";
import { DeckBuilderRoute, DeckShelfRoute } from "../decks/DeckRoutes";
import {
  AccountGate,
  AuthCallbackRoute,
  DesktopChallengeRoute,
  EntryRoute,
} from "./entry/EntryRoutes";
import type { FrameHandle } from "./frame-mode";
import { RouteErrorBoundary } from "./RouteErrorBoundary";
import { routeLoaders } from "./route-preload";

const CardsRoute = lazy(() =>
  routeLoaders.collection().then((m) => ({ default: m.CardsRoute })),
);
const PacksRoute = lazy(() =>
  routeLoaders.collection().then((m) => ({ default: m.PacksRoute })),
);
const ListingsRoute = lazy(() =>
  routeLoaders.market().then((m) => ({ default: m.ListingsRoute })),
);
const MyMarketRoute = lazy(() =>
  routeLoaders.market().then((m) => ({ default: m.MyMarketRoute })),
);
const PredictionsRoute = lazy(() =>
  routeLoaders.market().then((m) => ({ default: m.PredictionsRoute })),
);
const SupplyRoute = lazy(() =>
  routeLoaders.market().then((m) => ({ default: m.SupplyRoute })),
);
const EventsRoute = lazy(() =>
  routeLoaders.league().then((m) => ({ default: m.EventsRoute })),
);
const HistoryRoute = lazy(() =>
  routeLoaders.league().then((m) => ({ default: m.HistoryRoute })),
);
const ReplayRoute = lazy(() =>
  routeLoaders.league().then((m) => ({ default: m.ReplayRoute })),
);
const SeasonRoute = lazy(() =>
  routeLoaders.league().then((m) => ({ default: m.SeasonRoute })),
);
const StandingsRoute = lazy(() =>
  routeLoaders.league().then((m) => ({ default: m.StandingsRoute })),
);
const MilestonesPage = lazy(() =>
  routeLoaders.milestones().then((m) => ({ default: m.MilestonesPage })),
);
const FormatsPage = lazy(() =>
  routeLoaders.formats().then((m) => ({ default: m.FormatsPage })),
);
const CubeShelfRoute = lazy(() =>
  routeLoaders.cubesShelf().then((m) => ({ default: m.CubeShelfRoute })),
);
const CubeBuilderRoute = lazy(() =>
  routeLoaders.cubesBuilder().then((m) => ({ default: m.CubeBuilderRoute })),
);
const CustomCardsStudioRoute = lazy(() =>
  routeLoaders.customCards().then((m) => ({ default: m.CustomCardsStudioRoute })),
);
const CustomCardBuilderRoute = lazy(() =>
  routeLoaders.customCards().then((m) => ({ default: m.CustomCardBuilderRoute })),
);
const UnifiedEventLobbyRoute = lazy(() =>
  routeLoaders.eventsLobby().then((m) => ({ default: m.UnifiedEventLobbyRoute })),
);
const EventDraftPage = lazy(() =>
  routeLoaders.eventsDraft().then((m) => ({ default: m.EventDraftPage })),
);
const EventDeckbuildPage = lazy(() =>
  routeLoaders.eventsDeckbuild().then((m) => ({ default: m.EventDeckbuildPage })),
);
const TournamentHubPage = lazy(() =>
  routeLoaders.eventsHub().then((m) => ({ default: m.TournamentHubPage })),
);
const TradeRoute = lazy(() =>
  routeLoaders.trade().then((m) => ({ default: m.TradeRoute })),
);
const MatchRoute = lazy(() =>
  routeLoaders.match().then((m) => ({ default: m.MatchRoute })),
);
const PlaytestMatchRoute = lazy(() =>
  routeLoaders.match().then((m) => ({ default: m.PlaytestMatchRoute })),
);
const SpectatorRoute = lazy(() =>
  routeLoaders.spectator().then((m) => ({ default: m.SpectatorRoute })),
);
const OnboardingRoute = lazy(() =>
  routeLoaders.onboarding().then((m) => ({ default: m.OnboardingRoute })),
);
const PatreonReturnRoute = lazy(() =>
  routeLoaders.patreonReturn().then((m) => ({ default: m.PatreonReturnRoute })),
);
const ModerationPage = lazy(() =>
  routeLoaders.moderation().then((m) => ({ default: m.ModerationPage })),
);
const CrucibleFormatPage = lazy(() =>
  routeLoaders.crucibleFormat().then((m) => ({ default: m.CrucibleFormatPage })),
);
const PublicFormatPage = lazy(() =>
  routeLoaders.publicFormat().then((m) => ({ default: m.PublicFormatPage })),
);
const PolicyPage = lazy(() =>
  routeLoaders.policy().then((m) => ({ default: m.PolicyPage })),
);

/** Wrap lazy route elements with a vertically centered quiet fallback so route chunks never stall the app shell. */
const lazyRoute = (element: ReactElement): ReactElement => (
  <Suspense
    fallback={
      <div
        style={{
          flex: 1,
          minHeight: 0,
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
        }}
      >
        <EmblemLoader label="Loading screen" tone="brand" />
      </div>
    }
  >
    {element}
  </Suspense>
);

/** A screen of the signed-in app. In a configured build it waits behind account entry. */
const gated = (element: ReactElement): ReactElement => (
  <AccountGate>{lazyRoute(element)}</AccountGate>
);
const entry = { frame: "focus" } satisfies FrameHandle;
const lockedFocus = { frame: "focus", allowBack: false } satisfies FrameHandle;
const immersive = { frame: "immersive" } satisfies FrameHandle;

const router = createBrowserRouter(
  [
    {
      element: <AppShell />,
      errorElement: <RouteErrorBoundary />,
      children: [
        webHost && standalone()
          ? { index: true, handle: entry, element: gated(<InstalledHome />) }
          : {
              index: true,
              element: <Navigate to="/collection/decks" replace />,
            },
        {
          path: "open-play",
          element: <Navigate to="/open-play/decks" replace />,
        },
        {
          path: "open-play/decks",
          element: gated(<DeckShelfRoute mode="open" />),
        },
        {
          path: "open-play/formats",
          element: gated(<FormatsPage />),
        },
        {
          path: "open-play/cubes",
          element: gated(<CubeShelfRoute key="cubes-open" mode="open" />),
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
          element: gated(
            <UnifiedEventLobbyRoute key="tables-open" mode="open" />,
          ),
        },
        {
          path: "collection/cubes",
          element: gated(
            <CubeShelfRoute key="cubes-collection" mode="collection" />,
          ),
        },
        {
          path: "collection/tables",
          element: gated(
            <UnifiedEventLobbyRoute
              key="tables-collection"
              mode="collection"
            />,
          ),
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
          path: "events/:eventId",
          handle: lockedFocus,
          element: gated(<UnifiedEventLobbyRoute />),
        },
        {
          path: "events/:eventId/draft",
          handle: lockedFocus,
          element: gated(<EventDraftPage />),
        },
        {
          path: "events/:eventId/deckbuild",
          handle: lockedFocus,
          element: gated(<EventDeckbuildPage />),
        },
        {
          path: "events/:eventId/hub",
          handle: lockedFocus,
          element: gated(<TournamentHubPage />),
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
          handle: lockedFocus,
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
        { path: "moderation", element: gated(<ModerationPage />) },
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
          path: "crucible",
          handle: immersive,
          element: lazyRoute(<CrucibleFormatPage />),
        },
        {
          path: "formats/:code",
          handle: immersive,
          element: lazyRoute(<PublicFormatPage />),
        },
        {
          path: "agreement",
          handle: entry,
          element: lazyRoute(<PolicyPage section="agreement" />),
        },
        {
          path: "privacy",
          handle: entry,
          element: lazyRoute(<PolicyPage section="privacy" />),
        },
        {
          path: "privacy/index.html",
          handle: entry,
          element: <Navigate to="/privacy" replace />,
        },
        {
          path: "terms",
          handle: entry,
          element: lazyRoute(<PolicyPage section="terms" />),
        },
        {
          path: "policy",
          handle: entry,
          element: lazyRoute(<PolicyPage section="agreement" />),
        },
        {
          path: "sign-in",
          handle: entry,
          element: <EntryRoute key="sign-in" mode="sign-in" />,
        },
        {
          path: "sign-up",
          handle: entry,
          element: <EntryRoute key="sign-up" mode="sign-up" />,
        },
        {
          path: "auth/callback",
          handle: entry,
          element: <AuthCallbackRoute />,
        },
        {
          path: "auth/desktop-challenge",
          handle: entry,
          element: <DesktopChallengeRoute />,
        },
        {
          path: "username",
          handle: entry,
          element: lazyRoute(<OnboardingRoute />),
        },
        {
          path: "onboarding",
          handle: entry,
          element: lazyRoute(<OnboardingRoute />),
        },
        {
          path: "claim/kofi",
          handle: entry,
          element: <KofiClaimRoute />,
        },
        // Where Patreon returns a person. It only reopens Account settings.
        {
          path: "patreon/return",
          handle: entry,
          element: lazyRoute(<PatreonReturnRoute />),
        },
        { path: "lobby", element: <Navigate to="/open-play/tables" replace /> },
        { path: "match", handle: immersive, element: gated(<MatchRoute />) },
        {
          path: "match/playtest",
          handle: immersive,
          element: gated(<PlaytestMatchRoute />),
        },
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
function inTable() {
  return /^\/(match|spectate)(\/|$)/.test(router.state.location.pathname);
}

export function Application(): ReactElement {
  const table = useSyncExternalStore(router.subscribe, inTable);
  return (
    <AccountProvider>
      <DeletionRecovery />
      <NuqsAdapter>
        <RouterProvider router={router} />
      </NuqsAdapter>
      <Toaster
        position={table ? "top-center" : "bottom-right"}
        {...(table && { offset: { top: 96 }, mobileOffset: { top: 144 } })}
      />
    </AccountProvider>
  );
}
