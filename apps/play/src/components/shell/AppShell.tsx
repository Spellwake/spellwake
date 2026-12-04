import { useEffect, useRef, useState, type ReactElement } from "react";
import { preloadCubeBoxModel, preloadDeckBoxAssets } from "@spellwake/deck-box";
import { FeedbackMessages, OverlayPresentation } from "@spellwake/ui";
import { useLocation, useNavigate, useOutlet } from "react-router-dom";
import { AnimatePresence, MotionConfig, motion } from "motion/react";
import { backdropArt } from "../../lib/backdrop-art";
import { useRandomNonbasicBackdrop } from "../../lib/random-backdrop-art";
import {
  useDeviceClass,
  useOrientation,
  useShellLayout,
} from "../../lib/display-scale";
import { motionLanguage as m } from "../../lib/motion";
import { useFrameMode } from "../../routes/frame-mode";
import {
  NativeAuthReturn,
  useIsAccountRestricted,
  useIsEnteringAccount,
} from "../../routes/entry/EntryRoutes";
import {
  destinationFor,
  pageTitleFor,
  travelDirection,
} from "../../routes/navigation";
import {
  AccountOverlays,
  useOpenAccountSettings,
  useOpenCosmetics,
  useOpenPolicy,
} from "../../account/AccountOverlays";
import { AppHeader } from "./AppHeader";
import { ActiveSessionBar } from "./ActiveSessionBar";
import {
  MessagesOverlay,
  useMessagesParam,
  useMessagingUnreadCount,
  useUpdates,
} from "../../messaging/MessagesOverlay";
import { useHeaderAccount } from "./header-account";
import { Backdrop } from "./Backdrop";
import { CompactNavigation, CompactSections } from "./CompactNavigation";
import { SectionRail } from "./SectionRail";
import { useShellNotifications } from "./use-shell-notifications";
import { useActiveSystemEvent } from "./use-active-system-event";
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
  const routeFrame = useFrameMode();
  // Until the account has settled, the screen is an entry step and shows no navigation.
  const isEntering = useIsEnteringAccount();
  // An account awaiting deletion is held outside the app, with no navigation.
  const isRestricted = useIsAccountRestricted();
  const frame = isEntering || isRestricted ? "focus" : routeFrame;
  const openAccountSettings = useOpenAccountSettings();
  const { openCosmetics, openDefaults } = useOpenCosmetics();
  const openPolicy = useOpenPolicy();
  const accountButton = useRef<HTMLButtonElement>(null);
  const messagesButton = useRef<HTMLButtonElement>(null);
  const [messages, setMessages] = useMessagesParam();
  const updates = useUpdates();
  const newUpdates = useMessagingUnreadCount(updates);
  const shellNotifications = useShellNotifications(
    location.pathname,
    updates,
    !isEntering && !isRestricted,
  );
  const activeSystemEvent = useActiveSystemEvent();
  const destination = destinationFor(location.pathname);
  useEffect(() => {
    const isEntryRoute =
      location.pathname.startsWith("/sign-in") ||
      location.pathname.startsWith("/sign-up") ||
      location.pathname.startsWith("/onboarding") ||
      location.pathname.startsWith("/username");
    document.title =
      isEntering && !isEntryRoute
        ? "Spellwake \u2013 Sign In"
        : pageTitleFor(location.pathname);
  }, [location.pathname, isEntering]);

  // Warm the shared 3D deck box and cube box models + leather PBR maps immediately
  // so opening or switching back to Decks/Cubes feels instantaneous.
  useEffect(() => {
    const base = import.meta.env.BASE_URL;
    void preloadDeckBoxAssets(`${base}models/deck-box-leather.glb?bend=1`, base).catch(
      () => undefined,
    );
    void preloadCubeBoxModel(`${base}models/cube_fatpack_box.glb`).catch(
      () => undefined,
    );
  }, []);
  const previous = useRef(location.pathname);
  const direction = travelDirection(previous.current, location.pathname);
  previous.current = location.pathname;
  const isCompact = useShellLayout() === "compact";
  // On a phone every dialog rises from the bottom edge as a drawer.
  const overlays = useDeviceClass() === "phone" ? "drawer" : "dialog";
  // A phone on its side keeps its sections in the header to save a row of height.
  const sectionPlacement =
    useOrientation() === "landscape" ? "inline" : "below";
  const hasChrome = frame === "browse";
  const hasRail =
    hasChrome && !isCompact && (destination?.sections.length ?? 0) > 0;
  const hasDock = hasChrome && isCompact;
  const account = useHeaderAccount();
  const [hasSignOutFailed, setHasSignOutFailed] = useState(false);
  useEffect(() => {
    if (!hasSignOutFailed) return;
    const timer = window.setTimeout(() => setHasSignOutFailed(false), 4000);
    return () => window.clearTimeout(timer);
  }, [hasSignOutFailed]);
  // An accepted sign-out needs nothing more here: the account gate sees the
  // session end and shows sign-in.
  const signOut = account.signOut;
  const onSignOut = signOut
    ? (): void =>
        void signOut().then((isSignedOut) => {
          if (isSignedOut) void navigate("/sign-in", { replace: true });
          else setHasSignOutFailed(true);
        })
    : null;
  const randomBackdrop = useRandomNonbasicBackdrop(backdropArt === null);
  const activeBackdrop = backdropArt ?? randomBackdrop;
  return (
    <MotionConfig reducedMotion="user">
      <OverlayPresentation value={overlays}>
        <div className={s.scene} data-frame-mode={frame}>
          <NativeAuthReturn />
          {frame !== "immersive" && <Backdrop art={activeBackdrop} />}
          {hasChrome && (
            <motion.div
              initial={{ opacity: 0, y: -10 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{
                duration: 0.24,
                ease: m.ease.arrive,
              }}
              style={{ position: "relative", zIndex: 2 }}
            >
              <AppHeader
                current={destination}
                coins={account.coins}
                username={account.username}
                identity={account.identity}
                accountRef={accountButton}
                onViewProfile={openAccountSettings}
                onOpenCosmetics={openCosmetics}
                onOpenDefaults={openDefaults}
                onOpenPolicy={openPolicy}
                onToggleMessages={() =>
                  void setMessages(messages ? null : "open")
                }
                isMessagesOpen={!!messages}
                newUpdates={newUpdates}
                messagesRef={messagesButton}
                destinationNotifications={
                  shellNotifications.destinationNotifications
                }
                activeSystemEvent={activeSystemEvent}
                hasAccountNotification={
                  shellNotifications.hasAccountNotification
                }
                accountCommandNotifications={
                  shellNotifications.accountCommandNotifications
                }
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
                  sectionNotifications={shellNotifications.sectionNotifications}
                />
              )}
              <ActiveSessionBar />
            </motion.div>
          )}
          <div className={s.workspace}>
            {/*
              One rail stays mounted while any destination has one: it slides
              in only when it first appears. Between destinations its sections
              change in place with a short fade, so two rails never share the
              width and nothing beside them jumps.
            */}
            <AnimatePresence initial={false}>
              {hasRail && destination && (
                <motion.div
                  key="rail"
                  className={s.railSlot}
                  data-frame="rail"
                  initial={{ opacity: 0, x: -m.travel }}
                  animate={{ opacity: 1, x: 0 }}
                  exit={{
                    opacity: 0,
                    transition: { duration: m.duration.feedback },
                  }}
                  transition={{
                    duration: m.duration.scene,
                    ease: m.ease.arrive,
                  }}
                >
                  <div key={destination.id} className={s.railSections}>
                    <SectionRail
                      destination={destination}
                      sectionNotifications={
                        shellNotifications.sectionNotifications
                      }
                    />
                  </div>
                </motion.div>
              )}
            </AnimatePresence>
            <main
              className={hasDock ? `${s.stage} ${s.stageBesideDock}` : s.stage}
            >
              <motion.div
                key={location.pathname}
                className={s.page}
                initial={{ opacity: 0, x: direction * 10 }}
                animate={{ opacity: 1, x: 0 }}
                transition={{
                  duration: 0.2,
                  ease: [0.22, 1, 0.36, 1],
                }}
              >
                {outlet}
              </motion.div>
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
          {!isEntering && <AccountOverlays accountButton={accountButton} />}
          {!isEntering && (
            <MessagesOverlay trigger={messagesButton} updates={updates} />
          )}
          <FeedbackMessages
            label="Account messages"
            presentation="toast"
            items={
              hasSignOutFailed
                ? [
                    {
                      id: "sign-out-failed",
                      text: "Couldn’t sign out.",
                      onDismiss: () => setHasSignOutFailed(false),
                    },
                  ]
                : []
            }
          />
        </div>
      </OverlayPresentation>
    </MotionConfig>
  );
}
