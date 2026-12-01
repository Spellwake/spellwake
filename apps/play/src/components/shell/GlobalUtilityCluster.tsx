import type { ReactElement, Ref, RefObject } from "react";
import {
  CircleUserRound,
  Handshake,
  LogOut,
  Palette,
  Settings,
} from "@spellwake/ui/icons";
import { ActionMenu, type MenuCommand } from "@spellwake/ui";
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
}: {
  username: string | null;
  canSignOut?: boolean;
  canLeaveTable?: boolean;
}): MenuCommand[] {
  return [
    {
      id: VIEW_PROFILE,
      label: username ?? "View profile",
      ...(username ? { detail: "View profile" } : {}),
      leading: <CircleUserRound />,
    },
    {
      id: COSMETICS,
      label: "Cosmetics",
      leading: <Palette />,
      dividerBefore: true,
    },
    { id: DEFAULTS, label: "Default settings", leading: <Settings /> },
    {
      id: POLICY,
      label: "Policy & Commitment",
      leading: <Handshake />,
      dividerBefore: true,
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
        newUpdates > 0 ? `Messages, ${newUpdates} new updates` : "Messages"
      }
      aria-expanded={isMessagesOpen}
      onClick={onToggleMessages}
    >
      <svg
        xmlns="http://www.w3.org/2000/svg"
        viewBox="0 0 640 640"
        width={messagesIconSize}
        height={messagesIconSize}
        fill="currentColor"
        aria-hidden="true"
      >
        <path
          transform="translate(640 0) scale(-1 1)"
          d="M64 416L64 192C64 139 107 96 160 96L480 96C533 96 576 139 576 192L576 416C576 469 533 512 480 512L360 512C354.8 512 349.8 513.7 345.6 516.8L230.4 603.2C226.2 606.3 221.2 608 216 608C202.7 608 192 597.3 192 584L192 512L160 512C107 512 64 469 64 416z"
        />
      </svg>
      {!messagesWrapClassName && newUpdates > 0 && (
        <span className={unreadDotClassName} aria-hidden="true" />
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
            <span className={unreadDotClassName} aria-hidden="true" />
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
            aria-label="Account"
          >
            {portraitWrapClassName ? (
              <span className={portraitWrapClassName}>{portraitNode}</span>
            ) : (
              portraitNode
            )}
          </button>
        }
      />
    </>
  );
}
