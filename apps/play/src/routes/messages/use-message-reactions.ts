import { useCallback, useEffect, useState } from "react";
import {
  MESSAGE_REACTION_EMOJIS,
  messageReactionListSchema,
  type MessageReactionEmoji,
  type MessageReactionScope,
  type MessageReactionSummary,
} from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer, useAccountSummary } from "../../data/account";

const reactionOrder = (emoji: MessageReactionEmoji): number =>
  MESSAGE_REACTION_EMOJIS.indexOf(emoji);

/**
 * Applies WhatsApp / iMessage 1-reaction-per-player semantics optimistically:
 * clicking your active emoji removes it; clicking another swaps to it.
 */
export function applyOptimisticReaction(
  current: readonly MessageReactionSummary[],
  emoji: MessageReactionEmoji,
  currentUsername?: string | null,
): MessageReactionSummary[] {
  const me = currentUsername?.trim() || "You";
  const next: MessageReactionSummary[] = [];
  let alreadyHadTarget = false;

  for (const item of current) {
    if (item.reactedByMe) {
      if (item.emoji === emoji) {
        alreadyHadTarget = true;
      }
      const nextCount = item.count - 1;
      if (nextCount > 0) {
        next.push({
          ...item,
          count: nextCount,
          reactedByMe: false,
          reactors: item.reactors.filter((name) => name !== me && name !== "You"),
        });
      }
    } else {
      next.push(item);
    }
  }

  if (!alreadyHadTarget) {
    const existingIndex = next.findIndex((item) => item.emoji === emoji);
    if (existingIndex >= 0) {
      const existing = next[existingIndex]!;
      next[existingIndex] = {
        ...existing,
        count: existing.count + 1,
        reactedByMe: true,
        reactors: existing.reactors.includes(me)
          ? existing.reactors
          : [...existing.reactors, me].slice(0, 20),
      };
    } else {
      next.push({
        emoji,
        count: 1,
        reactedByMe: true,
        reactors: [me],
      });
    }
  }

  return next.sort((a, b) => reactionOrder(a.emoji) - reactionOrder(b.emoji));
}

/** Formats reactor names for the sculpted smoked-glass chip tooltip. */
export function formatReactorTooltip(
  reaction: MessageReactionSummary,
  currentUsername?: string | null,
): string {
  const me = currentUsername?.trim();
  const names: string[] = [];
  let sawMe = false;

  for (const raw of reaction.reactors) {
    if (me && raw === me) {
      if (!sawMe) {
        names.unshift("You");
        sawMe = true;
      }
    } else if (raw === "You") {
      if (!sawMe) {
        names.unshift("You");
        sawMe = true;
      }
    } else if (!names.includes(raw)) {
      names.push(raw);
    }
  }
  if (reaction.reactedByMe && !sawMe) {
    names.unshift("You");
  }

  const extra = reaction.count - names.length;
  if (names.length === 0) {
    return `${reaction.count} ${reaction.count === 1 ? "reaction" : "reactions"}`;
  }
  if (extra > 0) {
    return `${names.join(", ")} +${extra} more`;
  }
  return names.join(", ");
}

/** Safely parses optional reaction arrays attached to raw event-detail message rows. */
export function parseRawReactions(raw: unknown): MessageReactionSummary[] {
  if (!Array.isArray(raw) || raw.length === 0) return [];
  const parsed = messageReactionListSchema.safeParse(raw);
  return parsed.success ? parsed.data : [];
}

/**
 * Shared optimistic message-reaction controller across all five chat surfaces.
 * Keeps a lightweight local override map for instant feedback and reconciles
 * with the authoritative `POST /v1/chat/reactions` response.
 */
export function useMessageReactions(
  scope: MessageReactionScope,
  options?: {
    /** Key identifying the active thread/match/event; resets local overrides on switch. */
    contextKey?: string | null;
    /** Optional callback fired after server reconciliation (e.g. invalidate query cache). */
    onReconciled?: () => void;
  },
) {
  const { state, services } = useAccount();
  const accountSummary = useAccountSummary();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  const currentUsername = accountSummary.data?.username ?? null;
  const contextKey = options?.contextKey ?? null;
  const onReconciled = options?.onReconciled;

  const [overrides, setOverrides] = useState<
    Record<string, readonly MessageReactionSummary[]>
  >({});

  useEffect(() => {
    setOverrides({});
  }, [scope, contextKey]);

  const resolveReactions = useCallback(
    (
      messageId: string,
      serverReactions?: readonly MessageReactionSummary[],
    ): readonly MessageReactionSummary[] => {
      if (Object.prototype.hasOwnProperty.call(overrides, messageId)) {
        return overrides[messageId] ?? [];
      }
      return serverReactions ?? [];
    },
    [overrides],
  );

  const toggleReaction = useCallback(
    async (
      messageId: string,
      emoji: MessageReactionEmoji,
      serverReactions?: readonly MessageReactionSummary[],
    ) => {
      if (!owner || !services) return;
      const base =
        overrides[messageId] ?? serverReactions ?? ([] as const);
      const optimistic = applyOptimisticReaction(base, emoji, currentUsername);

      setOverrides((prev) => ({ ...prev, [messageId]: optimistic }));

      try {
        const bearer = await ownerBearer(services, owner);
        if (!bearer) {
          setOverrides((prev) => {
            const next = { ...prev };
            delete next[messageId];
            return next;
          });
          return;
        }
        const response = await services.api.toggleMessageReaction(
          bearer,
          scope,
          messageId,
          emoji,
        );
        if (response.status === "success") {
          setOverrides((prev) => ({
            ...prev,
            [messageId]: response.data.reactions,
          }));
          onReconciled?.();
        } else {
          setOverrides((prev) => {
            const next = { ...prev };
            delete next[messageId];
            return next;
          });
        }
      } catch {
        setOverrides((prev) => {
          const next = { ...prev };
          delete next[messageId];
          return next;
        });
      }
    },
    [owner, services, overrides, currentUsername, scope, onReconciled],
  );

  return {
    currentUsername,
    canReact: Boolean(owner && services),
    resolveReactions,
    toggleReaction,
  };
}
