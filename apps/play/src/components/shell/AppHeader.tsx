import {
  useState,
  type ReactElement,
  type ReactNode,
  type Ref,
  type RefObject,
} from "react";
import NumberFlow from "@number-flow/react";
import { Link, useNavigate } from "react-router-dom";
import { motion } from "motion/react";
import {
  CoinAmount,
  NotificationDot,
  designPixels,
  useAllowsControlMotion,
} from "@spellwake/ui";
import { destinations, type Destination } from "../../routes/navigation";
import { usePrefetchRoute } from "../../routes/route-preload";
import type { OwnIdentity } from "../../account/account-sources";
import { GlobalUtilityCluster } from "./GlobalUtilityCluster";
import { SpellwakeLogo } from "./SpellwakeLogo";
import type { ActiveSystemEventSummary } from "./use-active-system-event";
import * as s from "./shell.css";

const asset = (path: string): string => `${import.meta.env.BASE_URL}${path}`;

/** Desktop destinations with one gold marker that glides smoothly on a spring. */
function DestinationNav({
  current,
  notifications,
  activeSystemEvent,
}: {
  current: Destination | undefined;
  notifications?: Partial<Record<Destination["id"], boolean>> | undefined;
  activeSystemEvent?: ActiveSystemEventSummary | null | undefined;
}): ReactElement {
  const animate = useAllowsControlMotion();
  const prefetchRoute = usePrefetchRoute();
  return (
    <nav className={s.destinationNav} aria-label="Application">
      {destinations.map((destination) => {
        const isCurrent = destination.id === current?.id;
        const hasNotification = Boolean(notifications?.[destination.id]);
        return (
          <Link
            key={destination.id}
            to={destination.path}
            className={s.destinationLink}
            aria-current={isCurrent ? "page" : undefined}
            onPointerEnter={() => prefetchRoute(destination.path)}
            onFocus={() => prefetchRoute(destination.path)}
          >
            <span className={s.destinationLabel}>
              {destination.label}
              {hasNotification && (
                <NotificationDot
                  size="md"
                  placement="corner"
                  className={s.destinationDot}
                />
              )}
            </span>
            {isCurrent && (
              <motion.span
                aria-hidden="true"
                className={s.marker}
                initial={false}
                {...(animate ? { layoutId: "header-destination-marker" } : {})}
                transition={
                  animate
                    ? {
                        type: "spring",
                        stiffness: 420,
                        damping: 34,
                        mass: 0.8,
                      }
                    : { duration: 0 }
                }
              />
            )}
          </Link>
        );
      })}
      {activeSystemEvent && (
        <Link
          to={activeSystemEvent.to ?? `/events/${activeSystemEvent.id}`}
          className={s.liveEventBadge}
        >
          <span className={s.liveEventLabel}>{activeSystemEvent.title}</span>
          <span className={s.liveEventAction}>Join</span>
        </Link>
      )}
    </nav>
  );
}

/** Application header shared by every device layout. Compact layouts hide the destination labels. */
export function AppHeader({
  current,
  coins,
  username,
  identity,
  accountRef,
  onViewProfile,
  onOpenCosmetics,
  onOpenPolicy,
  onOpenReportBug,
  onToggleMessages,
  isMessagesOpen,
  newUpdates = 0,
  messagesRef,
  destinationNotifications,
  activeSystemEvent,
  hasAccountNotification = false,
  accountCommandNotifications,
  onSignOut,
  hasDestinations,
  children,
}: {
  current: Destination | undefined;
  coins: number | null;
  username: string | null;
  identity: OwnIdentity;
  /** The account control, so a dialog it leads to can hand focus back. */
  accountRef: Ref<HTMLButtonElement>;
  /** Opens Account settings at Profile. */
  onViewProfile: () => void;
  onOpenCosmetics: () => void;
  onOpenPolicy: () => void;
  onOpenReportBug: () => void;
  /** Opens or closes Messages under its button. */
  onToggleMessages: () => void;
  isMessagesOpen: boolean;
  /** Updates not yet seen; the Messages button carries a dot while there are any. */
  newUpdates?: number;
  messagesRef: RefObject<HTMLButtonElement | null>;
  /** Top-level destinations that currently have pending attention. */
  destinationNotifications?: Partial<Record<Destination["id"], boolean>>;
  /** Active joinable system event surfaced as a quick-join badge beside League. */
  activeSystemEvent?: ActiveSystemEventSummary | null;
  /** Shows a gold notification dot on the player portrait account trigger. */
  hasAccountNotification?: boolean;
  /** Account dropdown menu command IDs that currently have pending attention. */
  accountCommandNotifications?: Partial<Record<string, boolean>>;
  /** Null where there is no account to leave, which keeps Sign out off the menu. */
  onSignOut: (() => void) | null;
  /** False on compact layouts, where the dock carries the destinations. */
  hasDestinations: boolean;
  /** Navigation that shares the header, between the mark and the account actions. */
  children?: ReactNode;
}): ReactElement {
  const navigate = useNavigate();
  const [logoHovered, setLogoHovered] = useState(false);
  return (
    <header className={s.header} data-frame="header">
      <div className={s.headerBackdrop} aria-hidden="true" />
      <svg
        className={s.logoDip}
        viewBox="0 0 136 15"
        preserveAspectRatio="none"
        aria-hidden="true"
      >
        <path
          className={s.logoDipStroke}
          d="M 0,0.5 C 32,0.5 40,14 68,14 C 96,14 104,0.5 136,0.5"
          fill="none"
        />
      </svg>
      <Link
        to="/"
        className={s.logo}
        aria-label="Spellwake home"
        onMouseEnter={() => setLogoHovered(true)}
        onMouseLeave={() => setLogoHovered(false)}
        onFocus={() => setLogoHovered(true)}
        onBlur={() => setLogoHovered(false)}
      >
        <SpellwakeLogo active={logoHovered} className={s.logoMark} />
      </Link>
      {hasDestinations && (
        <DestinationNav
          current={current}
          notifications={destinationNotifications}
          activeSystemEvent={activeSystemEvent}
        />
      )}
      {children}
      <div className={s.headerActions}>
        <span className={s.balance}>
          <CoinAmount
            amount={coins}
            iconSrc={asset("coin.svg")}
            renderDigits={(n) => <NumberFlow value={n} />}
          />
        </span>
        <GlobalUtilityCluster
          username={username}
          identity={identity}
          portraitDiameter={66}
          portraitWrapClassName={s.portrait}
          messagesIconSize={designPixels(31)}
          messagesStrokeWidth={1.5}
          messagesButtonClassName={s.iconAction}
          unreadDotClassName={s.newDot}
          accountButtonClassName={s.account}
          accountDotClassName={s.accountDot}
          hasAccountNotification={hasAccountNotification}
          accountCommandNotifications={accountCommandNotifications}
          isMessagesOpen={isMessagesOpen}
          newUpdates={newUpdates}
          messagesRef={messagesRef}
          accountRef={accountRef}
          onToggleMessages={onToggleMessages}
          onViewProfile={onViewProfile}
          onOpenCosmetics={onOpenCosmetics}
          onOpenPolicy={onOpenPolicy}
          onOpenReportBug={onOpenReportBug}
          onSignOut={onSignOut}
          onFallbackNavigate={(command) => void navigate(command)}
        />
      </div>
    </header>
  );
}
