import {
  useState,
  type ReactElement,
  type ReactNode,
  type Ref,
  type RefObject,
} from "react";
import { Link, useNavigate } from "react-router-dom";
import { motion } from "motion/react";
import {
  CoinAmount,
  designPixels,
  useAllowsControlMotion,
} from "@spellwake/ui";
import { destinations, type Destination } from "../../routes/navigation";
import type { OwnIdentity } from "../../account/account-sources";
import { GlobalUtilityCluster } from "./GlobalUtilityCluster";
import { SpellwakeLogo } from "./SpellwakeLogo";
import * as s from "./shell.css";

const asset = (path: string): string => `${import.meta.env.BASE_URL}${path}`;

/** Desktop destinations with one gold marker that glides smoothly on a spring. */
function DestinationNav({
  current,
}: {
  current: Destination | undefined;
}): ReactElement {
  const animate = useAllowsControlMotion();
  return (
    <nav className={s.destinationNav} aria-label="Application">
      {destinations.map((destination) => {
        const isCurrent = destination.id === current?.id;
        return (
          <Link
            key={destination.id}
            to={destination.path}
            className={s.destinationLink}
            aria-current={isCurrent ? "page" : undefined}
          >
            <span>{destination.label}</span>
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
  onOpenDefaults,
  onOpenPolicy,
  onToggleMessages,
  isMessagesOpen,
  newUpdates = 0,
  messagesRef,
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
  onOpenDefaults: () => void;
  onOpenPolicy: () => void;
  /** Opens or closes Messages under its button. */
  onToggleMessages: () => void;
  isMessagesOpen: boolean;
  /** Updates not yet seen; the Messages button carries a dot while there are any. */
  newUpdates?: number;
  messagesRef: RefObject<HTMLButtonElement | null>;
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
        <svg
          className={s.logoDip}
          viewBox="0 0 76 12"
          preserveAspectRatio="none"
          aria-hidden="true"
        >
          <path
            className={s.logoDipFill}
            d="M 0,0 L 76,0 C 60,0 54,10.5 38,10.5 C 22,10.5 16,0 0,0 Z"
          />
          <path
            className={s.logoDipStroke}
            d="M 0,0.5 C 16,0.5 22,10.5 38,10.5 C 54,10.5 60,0.5 76,0.5"
            fill="none"
          />
        </svg>
      </Link>
      {hasDestinations && <DestinationNav current={current} />}
      {children}
      <div className={s.headerActions}>
        <span className={s.balance}>
          <CoinAmount amount={coins} iconSrc={asset("coin.svg")} />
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
          isMessagesOpen={isMessagesOpen}
          newUpdates={newUpdates}
          messagesRef={messagesRef}
          accountRef={accountRef}
          onToggleMessages={onToggleMessages}
          onViewProfile={onViewProfile}
          onOpenCosmetics={onOpenCosmetics}
          onOpenDefaults={onOpenDefaults}
          onOpenPolicy={onOpenPolicy}
          onSignOut={onSignOut}
          onFallbackNavigate={(command) => void navigate(command)}
        />
      </div>
    </header>
  );
}
