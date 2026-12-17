import {
  createContext,
  useContext,
  type ReactElement,
  type Ref,
  type RefObject,
} from "react";
import { isTauri } from "@tauri-apps/api/core";
import {
  ArrowUpRight,
  CircleAlert,
  CircleUserRound,
  Discord,
  Download,
  Handshake,
  LogOut,
  MessageSquare,
  Palette,
  Patreon,
} from "@spellwake/ui/icons";
import {
  designPixels,
  ActionMenu,
  NotificationDot,
  type MenuCommand,
} from "@spellwake/ui";
import type { OwnIdentity } from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";
import { useMobileInstall } from "../../pwa/useMobileInstall";
import * as s from "./shell.css";

const VIEW_PROFILE = "view-profile";
const COSMETICS = "cosmetics";
const POLICY = "policy-commitment";
const REPORT_BUG = "report-bug";
const DISCORD = "discord";
const PATREON = "patreon";
const SIGN_OUT = "sign-out";
const INSTALL = "install";
const LEAVE_TABLE = "leave-table";

export const DISCORD_INVITE_URL = "https://discord.gg/KBquKDGFuA";
export const PATREON_MEMBERSHIP_URL = "https://patreon.spellwake.com/join";

async function openExternalUrl(url: string): Promise<void> {
  try {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(url);
  } catch {
    window.open(url, "_blank", "noopener,noreferrer");
  }
}

/**
 * Canonical account menu commands shared by the application header and the
 * immersive match/replay utility cluster.
 */
export function buildAccountCommands({
  username,
  canSignOut,
  canLeaveTable,
  canInstall,
  commandNotifications,
  useNativeExternalLinks = false,
}: {
  username: string | null;
  canSignOut?: boolean;
  canLeaveTable?: boolean;
  canInstall?: boolean;
  commandNotifications?: Partial<Record<string, boolean>> | undefined;
  /** When true (Tauri desktop), external links invoke the native opener instead of anchor navigation. */
  useNativeExternalLinks?: boolean;
}): MenuCommand[] {
  return [
    {
      id: VIEW_PROFILE,
      label: username ?? "View profile",
      ...(username ? { detail: "View profile" } : {}),
      leading: <CircleUserRound />,
      ...(commandNotifications?.[VIEW_PROFILE]
        ? { hasNotification: true }
        : {}),
    },
    {
      id: COSMETICS,
      label: "Cosmetics",
      leading: <Palette />,
      dividerBefore: true,
      ...(commandNotifications?.[COSMETICS] ? { hasNotification: true } : {}),
    },
    {
      id: REPORT_BUG,
      label: "Report bug",
      leading: <CircleAlert />,
    },
    {
      id: POLICY,
      label: "Policy & Terms",
      leading: <Handshake />,
      ...(commandNotifications?.[POLICY] ? { hasNotification: true } : {}),
    },
    ...(canInstall
      ? [{ id: INSTALL, label: "Install Spellwake", leading: <Download /> }]
      : []),
    {
      id: DISCORD,
      label: "Discord",
      leading: <Discord />,
      trailing: <ArrowUpRight />,
      dividerBefore: true,
      ...(useNativeExternalLinks ? {} : { href: DISCORD_INVITE_URL }),
    },
    {
      id: PATREON,
      label: "Patreon",
      leading: <Patreon />,
      trailing: <ArrowUpRight />,
      ...(useNativeExternalLinks ? {} : { href: PATREON_MEMBERSHIP_URL }),
    },
    ...(canLeaveTable
      ? [
          {
            id: LEAVE_TABLE,
            label: "Leave table",
            leading: <LogOut />,
            dividerBefore: true,
          },
        ]
      : []),
    ...(canSignOut
      ? [
          {
            id: SIGN_OUT,
            label: "Sign out",
            leading: <LogOut />,
            dividerBefore: !canLeaveTable,
          },
        ]
      : []),
  ];
}

interface UtilityBindings {
  username: string | null;
  identity: OwnIdentity;
  hasAccountNotification?: boolean | undefined;
  accountCommandNotifications?: Partial<Record<string, boolean>> | undefined;
  isMessagesOpen: boolean;
  newUpdates?: number;
  messagesRef: RefObject<HTMLButtonElement | null>;
  accountRef: Ref<HTMLButtonElement>;
  onToggleMessages: () => void;
  onViewProfile: () => void;
  onOpenCosmetics: () => void;
  onOpenPolicy: () => void;
  onOpenReportBug: () => void;
}

// The shell owns the overlay anchors and unread state in every frame.
export const GlobalUtilities = createContext<UtilityBindings | null>(null);

/** Keep the controls, their spacing and both notification dots identical across frames. */
export function GlobalUtilityCluster({
  children,
  onSignOut = null,
  onLeaveTable = null,
}: {
  /** Optional wallet shown just before the global controls in the browse header. */
  children?: ReactElement;
  onSignOut?: (() => void) | null;
  onLeaveTable?: (() => void) | null;
}): ReactElement {
  const bindings = useContext(GlobalUtilities);
  const install = useMobileInstall();
  if (!bindings)
    throw new Error("Global utilities require the application shell.");
  const {
    username,
    identity,
    hasAccountNotification,
    accountCommandNotifications,
    isMessagesOpen,
    newUpdates = 0,
    messagesRef,
    accountRef,
    onToggleMessages,
    onViewProfile,
    onOpenCosmetics,
    onOpenPolicy,
    onOpenReportBug,
  } = bindings;
  const useNativeExternalLinks = isTauri();
  return (
    <div className={s.headerActions}>
      {children}
      {install?.instructions}
      <button
        ref={messagesRef}
        type="button"
        data-messages-trigger="true"
        className={s.iconAction}
        aria-label={
          newUpdates > 0
            ? `Messages and notifications, ${newUpdates} new ${newUpdates === 1 ? "update" : "updates"}`
            : "Messages and notifications"
        }
        aria-expanded={isMessagesOpen}
        onClick={onToggleMessages}
      >
        <MessageSquare
          size={designPixels(31)}
          style={{ transform: "scaleX(-1)" }}
          aria-hidden="true"
        />
        {newUpdates > 0 && (
          <NotificationDot size="md" placement="corner" className={s.newDot} />
        )}
      </button>
      <ActionMenu
        label="Account"
        commands={buildAccountCommands({
          username,
          canSignOut: onSignOut !== null,
          canLeaveTable: onLeaveTable !== null,
          canInstall: !!install && !onLeaveTable,
          commandNotifications: accountCommandNotifications,
          useNativeExternalLinks,
        })}
        onCommand={(command) => {
          if (command === SIGN_OUT) onSignOut?.();
          else if (command === INSTALL) install?.open();
          else if (command === LEAVE_TABLE) onLeaveTable?.();
          else if (command === VIEW_PROFILE) onViewProfile();
          else if (command === COSMETICS) onOpenCosmetics();
          else if (command === POLICY) onOpenPolicy();
          else if (command === REPORT_BUG) onOpenReportBug();
          else if (command === DISCORD && useNativeExternalLinks)
            void openExternalUrl(DISCORD_INVITE_URL);
          else if (command === PATREON && useNativeExternalLinks)
            void openExternalUrl(PATREON_MEMBERSHIP_URL);
        }}
        trigger={
          <button
            ref={accountRef}
            type="button"
            className={s.account}
            aria-label={
              hasAccountNotification ? "Account, new updates" : "Account"
            }
          >
            <span className={s.portrait}>
              <Portrait
                portrait={identity.portrait}
                sealId={identity.sealId}
                diameter={66}
              />
            </span>
            {hasAccountNotification && (
              <NotificationDot
                size="md"
                placement="corner"
                className={s.accountDot}
              />
            )}
          </button>
        }
      />
    </div>
  );
}

/** Renders the global utility cluster when mounted inside AppShell; returns null in standalone previews/tests. */
export function OptionalGlobalUtilityCluster(props: {
  children?: ReactElement;
  onSignOut?: (() => void) | null;
  onLeaveTable?: (() => void) | null;
}): ReactElement | null {
  const bindings = useContext(GlobalUtilities);
  if (!bindings) return null;
  return <GlobalUtilityCluster {...props} />;
}
