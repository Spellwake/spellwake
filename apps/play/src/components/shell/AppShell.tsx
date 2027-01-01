import { DECK_BOX_MODEL_URL } from "../../lib/deck-box-model";
import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { useAtomValue } from "jotai";
import { preloadCubeBoxAssets, preloadDeckBoxAssets } from "@spellwake/deck-box";
import { OverlayPresentation, toast } from "@spellwake/ui";
import { useLocation, useNavigate, useOutlet } from "react-router-dom";
import { MotionConfig } from "motion/react";
import { backdropArt } from "../../lib/backdrop-art";
import { useRandomNonbasicBackdrop } from "../../lib/random-backdrop-art";
import { UpdateNotices } from "./UpdateNotices";
import {
  useDeviceClass,
  useOrientation,
  useShellLayout,
} from "../../lib/display-scale";
import { FocusTask, useFrameHandle } from "../../routes/frame-mode";
import {
  NativeAuthReturn,
  useIsAccountRestricted,
  useIsAccountUnavailable,
  useIsEnteringAccount,
} from "../../routes/entry/EntryRoutes";
import { destinationFor, formatPageTitle, pageTitleFor } from "../../routes/navigation";
import { syncDocumentMeta } from "../../routes/document-meta";
import { pageTitleOverrideAtom } from "../../atoms/page-title";
import {
  AccountOverlays,
  useOpenAccountSettings,
  useOpenCosmetics,
  useOpenPolicy,
  useOpenReportBug,
} from "../../account/AccountOverlays";
import {
  installBugDiagnostics,
  recordBugRoute,
} from "../../lib/bug-diagnostics";
import { GlobalUtilities } from "./global-utilities";
import { AppHeader } from "./AppHeader";
import { ActiveSessionBar } from "./ActiveSessionBar";
import { AccountRestrictionsNotice } from "../../routes/moderation/AccountRestrictionsDialog";
import {
  MessagesOverlay,
  useMessagesParam,
  useMessagingUnreadCount,
  useUpdates,
} from "../../messaging/MessagesOverlay";
import { usePresenceHeartbeat } from "../../data/social-presence";
import { useHeaderAccount } from "./header-account";
import { Backdrop } from "./Backdrop";
import { CompactNavigation, CompactSections } from "./CompactNavigation";
import { SectionRail } from "./SectionRail";
import { useShellNotifications } from "./use-shell-notifications";
import {
  useActiveSystemEvent,
  type ActiveSystemEventSummary,
} from "./use-active-system-event";
import { SystemAnnouncements } from "./SystemAnnouncements";
import { loadWithRetry } from "../../routes/route-preload";

const LazySystemEventJoinOverlay = lazy(
  loadWithRetry(() =>
    import("./SystemEventJoinOverlay").then((m) => ({
      default: m.SystemEventJoinOverlay,
    })),
  ),
);
import { useGlobalGamepad } from "./use-global-gamepad";
import { PackAudio, useInterfaceAudio, useMenuOpening } from "../../audio/use-interface-audio";
import { useClientMusic } from "../../audio/use-client-music";
import * as s from "./shell.css";

/**
 * Frame shared by every signed-in screen. A route chooses how much of it to
 * keep: browsing screens get the header, sections and destinations; a focused
 * task keeps only the backdrop and brings its own task header; an immersive
 * screen owns the whole viewport.
 *
 * A screen change is one move: the outgoing page leaves quickly and the
 * incoming one arrives from the side its destination sits on.
 */
export function AppShell(): ReactElement {
  const location = useLocation();
  const navigate = useNavigate();
  const outlet = useOutlet();
  const routeHandle = useFrameHandle();
  const routeFrame = routeHandle.frame;
  // Until the account has settled, the screen is an entry step and shows no navigation.
  const isEntering = useIsEnteringAccount();
  const isUnavailable = useIsAccountUnavailable();
  // An account awaiting deletion is held outside the app, with no navigation.
  const isRestricted = useIsAccountRestricted();
  const [taskActive, setTaskActive] = useState(false);
  const task = useMemo(
    () => ({ active: taskActive, setActive: setTaskActive }),
    [taskActive],
  );
  const frame = isEntering || isRestricted || taskActive ? "focus" : routeFrame;
  const hasChrome = frame === "browse";
  useClientMusic({
    pathname: location.pathname,
    isEntering,
    isRestricted,
  });
  useGlobalGamepad({
    disabled: frame === "immersive",
    canNavigateBack:
      frame === "focus" &&
      routeHandle.allowBack !== false &&
      !isEntering &&
      !isRestricted &&
      !taskActive,
  });
  const openAccountSettings = useOpenAccountSettings();
  const { openCosmetics } = useOpenCosmetics();
  const openPolicy = useOpenPolicy();
  const openReportBug = useOpenReportBug();
  useEffect(() => {
    installBugDiagnostics();
  }, []);
  useEffect(() => {
    recordBugRoute(`${location.pathname}${location.search}`);
  }, [location.pathname, location.search]);
  const accountButton = useRef<HTMLButtonElement>(null);
  const messagesButton = useRef<HTMLButtonElement>(null);
  const [messages, setMessages] = useMessagesParam();
  const isMessagesOpen = Boolean(messages);
  const { onAction, playMenu, engine } = useInterfaceAudio(
    !isEntering && !isRestricted && !isUnavailable,
    location.pathname === "/collection/packs",
  );
  useMenuOpening(isMessagesOpen, playMenu);
  const [joiningSystemEvent, setJoiningSystemEvent] =
    useState<ActiveSystemEventSummary | null>(null);
  const onJoinTableInvite = useCallback(
    (eventId: string) => {
      void setMessages(null);
      setJoiningSystemEvent({ id: eventId, title: "Join Table" });
    },
    [setMessages],
  );
  const updates = useUpdates(
    isMessagesOpen,
    hasChrome || isMessagesOpen,
    onJoinTableInvite,
  );
  const newUpdates = useMessagingUnreadCount(
    updates,
    hasChrome,
    isMessagesOpen,
  );
  usePresenceHeartbeat(!isEntering && !isRestricted);
  const shellNotifications = useShellNotifications(
    location.pathname,
    updates,
    !isEntering && !isRestricted,
  );
  const activeSystemEvent = useActiveSystemEvent(hasChrome);
  const onJoinSystemEvent = useCallback(
    (event: ActiveSystemEventSummary) => {
      if (event.table?.isMember) {
        void navigate(`/events/${event.id}`);
        return;
      }
      setJoiningSystemEvent(event);
    },
    [navigate],
  );
  const destination = destinationFor(location.pathname);
  const pageTitleOverride = useAtomValue(pageTitleOverrideAtom);
  useEffect(() => {
    document.title =
      !isEntering && pageTitleOverride?.title
        ? formatPageTitle(pageTitleOverride.title)
        : pageTitleFor(location.pathname, isEntering, isUnavailable);
    syncDocumentMeta(location.pathname);
  }, [location.pathname, isEntering, isUnavailable, pageTitleOverride]);

  // On phones each shelf warms its own models. Keep the sign-in flow and a
  // returning player's table clear of speculative texture downloads.
  const device = useDeviceClass();
  const warmShelves = frame === "browse" && device !== "phone";
  useEffect(() => {
    if (!warmShelves) return;
    let cancelled = false;
    const warm = () => {
      if (cancelled) return;
      const base = import.meta.env.BASE_URL;
      void preloadDeckBoxAssets(
        DECK_BOX_MODEL_URL,
        base,
      ).catch(() => undefined);
      void preloadCubeBoxAssets(base).catch(
        () => undefined,
      );
    };
    if (typeof window.requestIdleCallback === "function") {
      const idleId = window.requestIdleCallback(warm, { timeout: 2500 });
      return () => {
        cancelled = true;
        window.cancelIdleCallback(idleId);
      };
    }
    const timer = window.setTimeout(warm, 1200);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [warmShelves]);
  const isCompact = useShellLayout() === "compact";
  // Page dialogs use drawers on phones. Update prompts sit above this provider.
  const overlays = device === "phone" ? "drawer" : "dialog";
  // A phone on its side keeps its sections in the header to save a row of height.
  const sectionPlacement =
    useOrientation() === "landscape" ? "inline" : "below";
  const hasRail =
    hasChrome && !isCompact && (destination?.sections.length ?? 0) > 0;
  const hasDock = hasChrome && isCompact;
  const account = useHeaderAccount();
  // An accepted sign-out needs nothing more here: the account gate sees the
  // session end and shows sign-in.
  const signOut = account.signOut;
  const onSignOut = signOut
    ? (): void =>
        void signOut().then((isSignedOut) => {
          if (isSignedOut) void navigate("/sign-in", { replace: true });
          else toast.error("Couldn’t sign out.", { id: "sign-out-failed" });
        })
    : null;
  const randomBackdrop = useRandomNonbasicBackdrop(backdropArt === null);
  const activeBackdrop = backdropArt ?? randomBackdrop;
  const onToggleMessages = useCallback(
    () => void setMessages(isMessagesOpen ? null : "open"),
    [isMessagesOpen, setMessages],
  );
  const utilities = useMemo(
    () => ({
      username: account.username,
      identity: account.identity,
      accountRef: accountButton,
      messagesRef: messagesButton,
      onViewProfile: openAccountSettings,
      onOpenCosmetics: openCosmetics,
      onOpenPolicy: openPolicy,
      onOpenReportBug: openReportBug,
      onToggleMessages,
      isMessagesOpen,
      newUpdates,
      hasAccountNotification: shellNotifications.hasAccountNotification,
      accountCommandNotifications:
        shellNotifications.accountCommandNotifications,
    }),
    [
      account.username,
      account.identity,
      openAccountSettings,
      openCosmetics,
      openPolicy,
      openReportBug,
      onToggleMessages,
      isMessagesOpen,
      newUpdates,
      shellNotifications.hasAccountNotification,
      shellNotifications.accountCommandNotifications,
    ],
  );
  return (
    <GlobalUtilities.Provider value={utilities}>
      <MotionConfig reducedMotion="user">
        <UpdateNotices browsing={frame === "browse"} immersive={frame === "immersive"} />
        <OverlayPresentation value={overlays}>
          <div
            className={s.scene}
            data-frame-mode={frame}
            onClickCapture={frame === "immersive" ? undefined : onAction}
          >
            <NativeAuthReturn />
            {frame !== "immersive" && <Backdrop art={activeBackdrop} />}
            {hasChrome && (
              <div style={{ position: "relative", zIndex: 2 }}>
                <AppHeader
                  current={destination}
                  coins={account.coins}
                  destinationNotifications={
                    shellNotifications.destinationNotifications
                  }
                  activeSystemEvent={activeSystemEvent}
                  onJoinSystemEvent={onJoinSystemEvent}
                  onSignOut={onSignOut}
                  hasDestinations={!isCompact}
                >
                  {isCompact && sectionPlacement === "inline" && (
                    <CompactSections
                      current={destination}
                      placement="inline"
                      sectionNotifications={
                        shellNotifications.sectionNotifications
                      }
                    />
                  )}
                </AppHeader>
                {isCompact && sectionPlacement === "below" && (
                  <CompactSections
                    current={destination}
                    placement="below"
                    sectionNotifications={
                      shellNotifications.sectionNotifications
                    }
                  />
                )}
                <ActiveSessionBar signOut={signOut} />
                <AccountRestrictionsNotice />
              </div>
            )}
            <div className={s.workspace}>
              {/*
              One rail stays mounted while any destination has one. Leaving
              browse mode for a focused builder removes the rail on the same
              frame as the route swap so the builder never mounts squeezed by
              260px and snaps left after an exit fade.
            */}
              {hasRail && destination && (
                <div className={s.railSlot} data-frame="rail">
                  <div className={s.railSections}>
                    <SectionRail
                      destination={destination}
                      sectionNotifications={
                        shellNotifications.sectionNotifications
                      }
                    />
                  </div>
                </div>
              )}
              <main
                className={
                  hasDock ? `${s.stage} ${s.stageBesideDock}` : s.stage
                }
              >
                {/*
                Avoid ancestor opacity/transform animations on s.page: any
                ancestor with opacity < 1 or transform creates a CSS Backdrop
                Root that blocks child backdrop-filter: blur(...) from sampling
                <Backdrop /> until the transition finishes (causing glass panes
                to flash transparent and then snap into blur).
              */}
                <div className={s.page}>
                  <FocusTask.Provider value={task}>
                    <PackAudio.Provider value={engine}>{outlet}</PackAudio.Provider>
                  </FocusTask.Provider>
                </div>
              </main>
            </div>
            {hasDock && (
              <CompactNavigation
                current={destination}
                destinationNotifications={
                  shellNotifications.destinationNotifications
                }
              />
            )}
            {/* Account settings and profiles belong to the signed-in app, not to account entry. */}
            {!isEntering && <AccountOverlays accountButton={accountButton} playMenu={playMenu} />}
            {!isEntering && (
              <MessagesOverlay
                trigger={messagesButton}
                updates={updates}
                onJoinTable={onJoinTableInvite}
              />
            )}
            {hasChrome && destination && !isMessagesOpen && (
              <SystemAnnouncements />
            )}
            {joiningSystemEvent && (
              <Suspense fallback={null}>
                <LazySystemEventJoinOverlay
                  event={joiningSystemEvent}
                  onClose={() => setJoiningSystemEvent(null)}
                />
              </Suspense>
            )}
          </div>
        </OverlayPresentation>
      </MotionConfig>
    </GlobalUtilities.Provider>
  );
}
