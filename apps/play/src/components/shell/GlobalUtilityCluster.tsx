import {
  createContext,
  useContext,
  type ReactElement,
  type Ref,
  type RefObject,
} from "react";
import {
  CircleAlert,
  CircleUserRound,
  Handshake,
  LogOut,
  MessageSquare,
  Palette,
} from "@spellwake/ui/icons";
import {
  designPixels,
  ActionMenu,
  NotificationDot,
  type MenuCommand,
} from "@spellwake/ui";
import type { OwnIdentity } from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";
import * as s from "./shell.css";

const VIEW_PROFILE = "view-profile";
const COSMETICS = "cosmetics";
const POLICY = "policy-commitment";
const REPORT_BUG = "report-bug";
const SIGN_OUT = "sign-out";
const LEAVE_TABLE = "leave-table";

/**
 * Canonical account menu commands shared by the application header and the
 * immersive match/replay utility cluster.
 */
export function buildAccountCommands({
  username,
  canSignOut,
  canLeaveTable,
  commandNotifications,
}: {
  username: string | null;
  canSignOut?: boolean;
  canLeaveTable?: boolean;
  commandNotifications?: Partial<Record<string, boolean>> | undefined;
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
      id: POLICY,
      label: "Policy & Terms",
      leading: <Handshake />,
      ...(commandNotifications?.[POLICY] ? { hasNotification: true } : {}),
    },
    {
      id: REPORT_BUG,
      label: "Report bug",
      leading: <CircleAlert />,
    },
    ...(canLeaveTable
      ? [
          {
            id: LEAVE_TABLE,
            label: "Leave table",
            leading: <LogOut />,
          },
        ]
      : []),
    ...(canSignOut
      ? [
          {
            id: SIGN_OUT,
            label: "Sign out",
            leading: <LogOut />,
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
  return (
    <div className={s.headerActions}>
      {children}
      <button
        ref={messagesRef}
        type="button"
        data-messages-trigger="true"
        className={s.iconAction}
        aria-label={
          newUpdates > 0
            ? `Messages and notifications, ${newUpdates} new updates`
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
          commandNotifications: accountCommandNotifications,
        })}
        onCommand={(command) => {
          if (command === SIGN_OUT) onSignOut?.();
          else if (command === LEAVE_TABLE) onLeaveTable?.();
          else if (command === VIEW_PROFILE) onViewProfile();
          else if (command === COSMETICS) onOpenCosmetics();
          else if (command === POLICY) onOpenPolicy();
          else if (command === REPORT_BUG) onOpenReportBug();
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
