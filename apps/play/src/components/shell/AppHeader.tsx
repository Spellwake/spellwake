import { COIN_ICON_SRC } from "../../lib/coin-asset";
import { useState, type ReactElement, type ReactNode } from "react";
import NumberFlow from "@number-flow/react";
import { Link } from "react-router-dom";
import { motion } from "motion/react";
import {
  CoinAmount,
  NotificationDot,
  useAllowsControlMotion,
} from "@spellwake/ui";
import { destinations, type Destination } from "../../routes/navigation";
import { usePrefetchRoute } from "../../routes/route-preload";
import { GlobalUtilityCluster } from "./GlobalUtilityCluster";
import { SpellwakeLogo } from "./SpellwakeLogo";
import type { ActiveSystemEventSummary } from "./use-active-system-event";
import * as s from "./shell.css";

/** Desktop destinations with one gold marker that glides smoothly on a spring. */
export function DestinationNav<Id extends string>({
  items,
  label,
  currentId,
  prefetchRoute,
  notifications,
  activeSystemEvent,
  onJoinSystemEvent,
}: {
  items: readonly { id: Id; label: string; path: string }[];
  label: string;
  currentId: Id | undefined;
  prefetchRoute?: (path: string) => void;
  notifications?: Partial<Record<Id, boolean>> | undefined;
  activeSystemEvent?: ActiveSystemEventSummary | null | undefined;
  onJoinSystemEvent?: ((event: ActiveSystemEventSummary) => void) | undefined;
}): ReactElement {
  const animate = useAllowsControlMotion();
  return (
    <nav className={s.destinationNav} aria-label={label}>
      {items.map((destination) => {
        const isCurrent = destination.id === currentId;
        const hasNotification = Boolean(notifications?.[destination.id]);
        return (
          <Link
            key={destination.id}
            to={destination.path}
            className={s.destinationLink}
            aria-current={isCurrent ? "page" : undefined}
            onPointerEnter={() => prefetchRoute?.(destination.path)}
            onFocus={() => prefetchRoute?.(destination.path)}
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
      {activeSystemEvent &&
        (onJoinSystemEvent && !activeSystemEvent.to ? (
          <button
            type="button"
            className={s.liveEventBadge}
            onClick={() => onJoinSystemEvent(activeSystemEvent)}
          >
            <span className={s.liveEventLabel}>{activeSystemEvent.title}</span>
            <span className={s.liveEventAction}>Join</span>
          </button>
        ) : (
          <Link
            to={activeSystemEvent.to ?? `/events/${activeSystemEvent.id}#join`}
            className={s.liveEventBadge}
          >
            <span className={s.liveEventLabel}>{activeSystemEvent.title}</span>
            <span className={s.liveEventAction}>Join</span>
          </Link>
        ))}
    </nav>
  );
}

/** Shared top bar, including the animated home link and its divider. */
export function HeaderFrame({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}): ReactElement {
  const [logoHovered, setLogoHovered] = useState(false);
  return (
    <header
      className={className ? `${s.header} ${className}` : s.header}
      data-frame="header"
    >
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
      {children}
    </header>
  );
}

/** Application header shared by every device layout. Compact layouts hide the destination labels. */
export function AppHeader({
  current,
  coins,
  destinationNotifications,
  activeSystemEvent,
  onJoinSystemEvent,
  onSignOut,
  hasDestinations,
  children,
}: {
  current: Destination | undefined;
  coins: number | null;
  /** Top-level destinations that currently have pending attention. */
  destinationNotifications?: Partial<Record<Destination["id"], boolean>>;
  /** Active joinable system event surfaced as a quick-join badge beside League. */
  activeSystemEvent?: ActiveSystemEventSummary | null;
  /** Opens the join confirmation dialog in-place over the current screen. */
  onJoinSystemEvent?: ((event: ActiveSystemEventSummary) => void) | undefined;
  /** Null where there is no account to leave, which keeps Sign out off the menu. */
  onSignOut: (() => void) | null;
  /** False on compact layouts, where the dock carries the destinations. */
  hasDestinations: boolean;
  /** Navigation that shares the header, between the mark and the account actions. */
  children?: ReactNode;
}): ReactElement {
  const prefetchRoute = usePrefetchRoute();
  return (
    <HeaderFrame>
      {hasDestinations && (
        <DestinationNav
          items={destinations}
          label="Application"
          currentId={current?.id}
          prefetchRoute={prefetchRoute}
          notifications={destinationNotifications}
          activeSystemEvent={activeSystemEvent}
          onJoinSystemEvent={onJoinSystemEvent}
        />
      )}
      {children}
      <GlobalUtilityCluster onSignOut={onSignOut}>
        <span className={s.balance}>
          <CoinAmount
            amount={coins}
            iconSrc={COIN_ICON_SRC}
            renderDigits={(n) => <NumberFlow value={n} />}
          />
        </span>
      </GlobalUtilityCluster>
    </HeaderFrame>
  );
}
