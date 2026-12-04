import type { ReactElement, Ref, RefObject } from "react";
import {
  CircleUserRound,
  Handshake,
  LogOut,
  MessageSquare,
  Palette,
  Settings,
} from "@spellwake/ui/icons";
import { ActionMenu, NotificationDot, type MenuCommand } from "@spellwake/ui";
import type { OwnIdentity } from "../../account/account-sources";
import { Portrait } from "../../account/Portrait";

const VIEW_PROFILE = "view-profile";
const COSMETICS = "cosmetics";
const DEFAULTS = "default-settings";
const POLICY = "policy-commitment";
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
      ...(commandNotifications?.[VIEW_PROFILE] ? { hasNotification: true } : {}),
    },
    {
      id: COSMETICS,
      label: "Cosmetics",
      leading: <Palette />,
      dividerBefore: true,
      ...(commandNotifications?.[COSMETICS] ? { hasNotification: true } : {}),
    },
    {
      id: DEFAULTS,
      label: "Default settings",
      leading: <Settings />,
      ...(commandNotifications?.[DEFAULTS] ? { hasNotification: true } : {}),
    },
    {
      id: POLICY,
      label: "Policy & Commitment",
      leading: <Handshake />,
      dividerBefore: true,
      ...(commandNotifications?.[POLICY] ? { hasNotification: true } : {}),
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
            ...(!canLeaveTable ? { dividerBefore: true } : {}),
          },
        ]
      : []),
  ];
}

export interface GlobalUtilityClusterProps {
  username: string | null;
  identity: OwnIdentity;
  portraitDiameter: number;
  portraitWrapClassName?: string;
  messagesIconSize: number | string;
  messagesStrokeWidth?: number;
  messagesButtonClassName: string;
  messagesWrapClassName?: string;
  unreadDotClassName: string;
  accountButtonClassName: string;
  accountDotClassName?: string | undefined;
  hasAccountNotification?: boolean | undefined;
  accountCommandNotifications?: Partial<Record<string, boolean>> | undefined;
  isMessagesOpen: boolean;
  newUpdates?: number;
  messagesRef?: RefObject<HTMLButtonElement | null>;
  accountRef?: Ref<HTMLButtonElement>;
  onToggleMessages: () => void;
  onViewProfile: () => void;
  onOpenCosmetics: () => void;
  onOpenDefaults: () => void;
  onOpenPolicy: () => void;
  onSignOut?: (() => void) | null;
  onLeaveTable?: (() => void) | null;
  onFallbackNavigate?: (command: string) => void;
}

/**
 * Shared global utility controls: Messages button with unread indicator plus
 * the Account menu anchored on the player's 27-seal Portrait.
 */
export function GlobalUtilityCluster({
  username,
  identity,
  portraitDiameter,
  portraitWrapClassName,
  messagesIconSize,
  messagesButtonClassName,
  messagesWrapClassName,
  unreadDotClassName,
  accountButtonClassName,
  accountDotClassName,
  hasAccountNotification = false,
  accountCommandNotifications,
  isMessagesOpen,
  newUpdates = 0,
  messagesRef,
  accountRef,
  onToggleMessages,
  onViewProfile,
  onOpenCosmetics,
  onOpenDefaults,
  onOpenPolicy,
  onSignOut = null,
  onLeaveTable = null,
  onFallbackNavigate,
}: GlobalUtilityClusterProps): ReactElement {
  const messagesButton = (
    <button
      ref={messagesRef}
      type="button"
      data-messages-trigger="true"
      className={messagesButtonClassName}
      aria-label={
        newUpdates > 0
          ? `Messages and notifications, ${newUpdates} new updates`
          : "Messages and notifications"
      }
      aria-expanded={isMessagesOpen}
      onClick={onToggleMessages}
    >
      <MessageSquare
        size={messagesIconSize}
        style={{ transform: "scaleX(-1)" }}
        aria-hidden="true"
      />
      {!messagesWrapClassName && newUpdates > 0 && (
        <NotificationDot
          size="md"
          placement="corner"
          className={unreadDotClassName}
        />
      )}
    </button>
  );

  const portraitNode = (
    <Portrait
      portrait={identity.portrait}
      sealId={identity.sealId}
      diameter={portraitDiameter}
    />
  );

  return (
    <>
      {messagesWrapClassName ? (
        <span className={messagesWrapClassName}>
          {messagesButton}
          {newUpdates > 0 && (
            <NotificationDot
              size="md"
              placement="corner"
              className={unreadDotClassName}
            />
          )}
        </span>
      ) : (
        messagesButton
      )}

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
          else if (command === DEFAULTS) onOpenDefaults();
          else if (command === POLICY) onOpenPolicy();
          else onFallbackNavigate?.(command);
        }}
        trigger={
          <button
            ref={accountRef}
            type="button"
            className={accountButtonClassName}
            aria-label={
              hasAccountNotification ? "Account, new updates" : "Account"
            }
          >
            {portraitWrapClassName ? (
              <span className={portraitWrapClassName}>{portraitNode}</span>
            ) : (
              portraitNode
            )}
            {hasAccountNotification && (
              <NotificationDot
                size="md"
                placement="corner"
                className={accountDotClassName}
              />
            )}
          </button>
        }
      />
    </>
  );
}
