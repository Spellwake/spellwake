import type { ReactElement } from "react";
import { designPixels } from "@spellwake/ui";
import {
  useOpenAccountSettings,
  useOpenCosmetics,
  useOpenPolicy,
  useOpenReportBug,
} from "../../account/AccountOverlays";
import { GlobalUtilityCluster } from "../../components/shell/GlobalUtilityCluster";
import { useHeaderAccount } from "../../components/shell/header-account";
import {
  useMessagesParam,
  useMessagingUnreadCount,
  useUpdates,
} from "../../messaging/MessagesOverlay";
import * as shell from "../../components/shell/shell.css";
import * as hud from "./match-hud.css";
import * as s from "./match.css";

/**
 * Top-right global utility pair during a live match or replay:
 * identical proportions and positioning to the normal application header's
 * Notifications/Messages + 27-seal Account avatar controls, without the coin balance.
 */
export function MatchGlobalTrailing({
  onLeaveTable,
}: {
  onLeaveTable?: () => void;
}): ReactElement {
  const [messages, setMessages] = useMessagesParam();
  const updates = useUpdates();
  const account = useHeaderAccount();
  const openAccountSettings = useOpenAccountSettings();
  const { openCosmetics } = useOpenCosmetics();
  const openPolicy = useOpenPolicy();
  const openReportBug = useOpenReportBug();

  const newUpdates = useMessagingUnreadCount(updates);
  const isMessagesOpen = Boolean(messages);

  return (
    <div className={s.matchGlobalTrailing}>
      <GlobalUtilityCluster
        username={account.username}
        identity={account.identity}
        portraitDiameter={48}
        portraitWrapClassName={shell.portrait}
        messagesIconSize={designPixels(22)}
        messagesStrokeWidth={1.65}
        messagesButtonClassName={hud.circleHudAction}
        unreadDotClassName={shell.newDot}
        accountButtonClassName={shell.account}
        isMessagesOpen={isMessagesOpen}
        newUpdates={newUpdates}
        onToggleMessages={() => void setMessages(isMessagesOpen ? null : "open")}
        onViewProfile={openAccountSettings}
        onOpenCosmetics={openCosmetics}
        onOpenPolicy={openPolicy}
        onOpenReportBug={openReportBug}
        onLeaveTable={onLeaveTable ?? null}
      />
    </div>
  );
}
