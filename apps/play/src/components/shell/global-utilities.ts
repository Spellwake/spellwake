import { createContext, type Ref, type RefObject } from "react";
import type { OwnIdentity } from "../../account/account-sources";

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
