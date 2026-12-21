import { useEffect, useMemo, useRef, useState } from "react";
import { useQueries, useQuery } from "@tanstack/react-query";
import type { SocialPersonSummary } from "@spellwake/application-contracts";
import { usePublicPlayerIdentity } from "../account/player-portrait";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { useDebouncedValue } from "../lib/use-debounced-value";
import { failed, succeeded, type Outcome } from "../decks/deck-sources";
import {
  useDirectMessages,
  useSocialPeople,
  useSocialStatus,
} from "../data/social";
import {
  useSocialCommand,
  useSocialSlotCommand,
} from "../data/social-commands";
import { useSocialDraft } from "../data/social-draft";
import type { SocialIntent } from "../data/social-journal";
import type { SocialJournal } from "../data/social-recovery";
import { useMessageReactions } from "../routes/messages/use-message-reactions";
import {
  canSend,
  type Delivery,
  type MessagingPerson,
  type MessagingSource,
  type PersonAction,
  type ThreadEvent,
} from "./messaging-sources";

const COULDNT = "Couldn’t update this player.";
const UNCONFIRMED = "Couldn’t confirm the change.";
const SEND_REFUSED = "Couldn’t send message.";

const personFrom = (
  person: SocialPersonSummary,
  lastMessagePreview?: string | null,
): MessagingPerson => ({
  id: person.id,
  name: person.username,
  portrait: null,
  relationship:
    person.relationship === "incoming_request"
      ? "incoming"
      : person.relationship === "outgoing_request"
        ? "outgoing"
        : person.relationship,
  isBlocked: person.isBlocked,
  canContact: person.canContact,
  isDeleted: person.isDeleted,
  unread: Number(person.unreadMessages),
  presence:
    person.relationship === "friend" && !person.isBlocked && !person.isDeleted
      ? (person.presence ?? null)
      : null,
  preview:
    person.relationship === "incoming_request"
      ? "Friend request"
      : person.relationship === "outgoing_request"
        ? "Request sent"
        : (lastMessagePreview ?? null),
});

/** Runs one social command and settles to its journal, or null when no answer could be had. */
function settleWith(
  command: ReturnType<typeof useSocialCommand>,
  input: Parameters<ReturnType<typeof useSocialCommand>["run"]["mutate"]>[0],
): Promise<SocialJournal | null> {
  return new Promise((resolve) =>
    command.run.mutate(input, {
      onSuccess: (journal) => resolve(journal),
      onError: () => resolve(null),
    }),
  );
}

/**
 * The account's Messages. The rail and Requests come from the retained
 * threads projection; the open person from their own status; history from
 * their conversation, read in pages of sixteen. Each relationship change,
 * conversation opening, message and read acknowledgment is one journaled
 * command, and an unknown send keeps its text and offers Check delivery,
 * which asks about that same attempt. The projection carries no pictures,
 * trade or game cards, so none are shown.
 */
export function useConnectedMessaging(
  personId: string | null,
): MessagingSource {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  const threads = useSocialPeople("threads", "", true);
  const { hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage } = threads;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage && !isFetchNextPageError) {
      void fetchNextPage();
    }
  }, [hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage]);
  const [query, setQuery] = useState("");
  const trimmed = query.trim();
  const debouncedQuery = useDebouncedValue(trimmed, 220);
  const directory = useSocialPeople(
    "directory",
    debouncedQuery,
    debouncedQuery.length >= 3,
  );
  const status = useSocialStatus(personId, personId !== null);
  const [dismissed, setDismissed] = useState(false);
  const [delivery, setDelivery] = useState<Delivery>({ state: "idle" });
  const [localDrafts, setLocalDrafts] = useState<Record<string, string>>({});
  useEffect(() => setDelivery({ state: "idle" }), [personId]);

  const rawSummaries = useMemo(
    () => (threads.data?.pages ?? []).flatMap((page) => page.items),
    [threads.data],
  );
  const rawDirectorySummaries = useMemo(
    () => (directory.data?.pages ?? []).flatMap((page) => page.items),
    [directory.data],
  );

  // Fetch the latest message for the top visible active conversations (capped to
  // avoid unbounded N+1 storms for accounts with large friend lists).
  const conversationIds = useMemo(
    () =>
      [
        ...new Set(
          rawSummaries
            .map((p) => p.conversationId)
            .filter((id): id is string => id !== null),
        ),
      ].slice(0, 20),
    [rawSummaries],
  );
  const previewEntries = useQueries({
    queries: conversationIds.map((convId) => ({
      queryKey: ["dm-preview", owner?.accountId, convId],
      enabled: !!owner?.accountId && !!services,
      staleTime: 60_000,
      retry: 2,
      queryFn: async ({ signal }: { signal: AbortSignal }) => {
        if (!owner?.accountId || !services) return [convId, null] as const;
        const bearer = await ownerBearer(services, owner);
        const result = await services.api.directMessages(
          bearer,
          owner.accountId,
          convId,
          null,
          signal,
        );
        if (result.status !== "success") {
          throw new Error("Could not load preview.");
        }
        if (result.data.items.length === 0) {
          return [convId, null] as const;
        }
        const latest = [...result.data.items].sort(
          (a, b) =>
            b.sentAt.localeCompare(a.sentAt) || b.id.localeCompare(a.id),
        )[0];
        if (!latest) return [convId, null] as const;
        return [convId, latest.body] as const;
      },
    })),
    combine: (results) =>
      results.map(
        (r, index): readonly [string, string | null] => [
          conversationIds[index]!,
          r.isPending && r.fetchStatus === "fetching"
            ? ("\u00A0" as string)
            : (r.data?.[1] ?? null),
        ],
      ),
  });
  const previewQueries = useMemo(
    () => new Map(previewEntries),
    [previewEntries],
  );

  const people = useMemo(
    () =>
      rawSummaries.map((summary) =>
        personFrom(
          summary,
          summary.conversationId
            ? (previewQueries.get(summary.conversationId) ?? null)
            : null,
        ),
      ),
    [rawSummaries, previewQueries],
  );

  // Keep the selected person immediately populated from the known list while
  // useSocialStatus refreshes so switching profiles never flashes blank.
  const fallbackSummary = useMemo(
    () =>
      personId
        ? (rawSummaries.find((p) => p.id === personId) ??
            rawDirectorySummaries.find((p) => p.id === personId) ??
            null)
        : null,
    [personId, rawSummaries, rawDirectorySummaries],
  );
  const selected =
    (status.data?.person?.id === personId ? status.data.person : null) ??
    fallbackSummary;
  const activeIdentity = usePublicPlayerIdentity(selected?.id ?? null);
  const personHasConversation = useMemo(
    () =>
      new Set(
        rawSummaries
          .filter((summary) => summary.conversationId !== null)
          .map((summary) => summary.id),
      ),
    [rawSummaries],
  );
  const selectedPreview = selected?.conversationId
    ? (previewQueries.get(selected.conversationId) ?? null)
    : null;
  const person = useMemo(
    () =>
      selected
        ? {
            ...personFrom(selected, selectedPreview),
            portrait: activeIdentity.portrait,
          }
        : null,
    [selected, selectedPreview, activeIdentity.portrait],
  );
  const conversationId = selected?.conversationId ?? null;
  const messages = useDirectMessages(conversationId, conversationId !== null);
  const tradeSessions = useQuery({
    queryKey: ["trade-sessions", owner?.accountId ?? null],
    enabled: Boolean(owner && services && personId),
    refetchInterval: personId ? 5_000 : false,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const bearer = await ownerBearer(services, owner);
      if (!bearer) return [];
      const res = await services.api.tradeSessions(bearer, { limit: 30 }, signal);
      return res.status === "success" ? res.data.items : [];
    },
  });
  const tableInvites = useQuery({
    queryKey: ["table-invites-dm", owner?.accountId ?? null, personId ?? null],
    enabled: Boolean(owner && services && personId),
    refetchInterval: personId ? 5_000 : false,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !personId) return [];
      return await services.tableInvites.listWithFriend(personId, signal);
    },
  });
  const draft = useSocialDraft(conversationId);

  const friendship = useSocialCommand(
    personId ? { kind: "friendship", targetId: personId } : null,
  );
  const block = useSocialCommand(
    personId ? { kind: "block", targetId: personId } : null,
  );
  const openDm = useSocialCommand(
    personId ? { kind: "open_dm", targetId: personId } : null,
  );
  const sendDm = useSocialCommand(
    conversationId ? { kind: "send_dm", targetId: conversationId } : null,
  );
  const readDm = useSocialCommand(
    conversationId ? { kind: "read_dm", targetId: conversationId } : null,
  );
  const runSlot = useSocialSlotCommand();
  const reactionsController = useMessageReactions("conversation", {
    contextKey: conversationId,
    onReconciled: () => {
      void messages.refetch();
    },
  });

  const serverMessageReactionsById = useMemo(() => {
    const map = new Map<
      string,
      readonly import("@spellwake/application-contracts").MessageReactionSummary[]
    >();
    for (const page of messages.data?.pages ?? []) {
      for (const message of page.items) {
        if (message.reactions && message.reactions.length > 0) {
          map.set(message.id, message.reactions);
        }
      }
    }
    return map;
  }, [messages.data]);

  const events = useMemo((): ThreadEvent[] => {
    const all = (messages.data?.pages ?? []).flatMap((page) => page.items);
    const unique = new Map(all.map((message) => [message.id, message]));
    const msgEvents: ThreadEvent[] = [...unique.values()].map((message) => ({
      kind: "message",
      id: message.id,
      isMine: message.senderId === owner?.accountId,
      body: message.body,
      sentAt: message.sentAt,
      reactions: reactionsController.resolveReactions(
        message.id,
        message.reactions,
      ),
    }));
    const tradeEvents: ThreadEvent[] = personId
      ? (tradeSessions.data ?? [])
          .filter(
            (sess) =>
              sess.initiator.id === personId ||
              sess.counterparty.id === personId,
          )
          .map((sess) => ({
            kind: "trade" as const,
            id: sess.id,
            isMine: sess.initiator.id === owner?.accountId,
            state:
              sess.state === "active"
                ? ("open" as const)
                : sess.state === "completed"
                  ? ("completed" as const)
                  : ("canceled" as const),
            sentAt: sess.createdAt,
          }))
      : [];
    const tableInviteEvents: ThreadEvent[] = personId
      ? (tableInvites.data ?? []).map((inv) => ({
          kind: "game" as const,
          id: `table-invite:${inv.id}`,
          eventId: inv.eventId,
          isMine: inv.senderId === owner?.accountId,
          detail: inv.title,
          state: inv.state,
          sentAt: inv.sentAt,
        }))
      : [];
    return [...msgEvents, ...tradeEvents, ...tableInviteEvents].sort(
      (a, b) => a.sentAt.localeCompare(b.sentAt) || a.id.localeCompare(b.id),
    );
  }, [
    messages.data,
    owner?.accountId,
    personId,
    tradeSessions.data,
    tableInvites.data,
    reactionsController.resolveReactions,
  ]);

  // Seeing unread messages acknowledges exactly those, once settled.
  const acknowledged = useRef("");
  const acknowledging = useRef("");
  const readDmRef = useRef(readDm);
  readDmRef.current = readDm;
  const unseen = useMemo(
    () =>
      events
        .filter((event) => event.kind === "message" && !event.isMine)
        .slice(-16)
        .map((event) => event.id),
    [events],
  );
  const readKey =
    conversationId && unseen.length > 0
      ? `${conversationId}:${unseen.join(",")}`
      : "";
  useEffect(() => {
    if (!conversationId || !person || person.unread === 0 || !readKey) return;
    if (acknowledged.current === readKey || acknowledging.current === readKey)
      return;
    const command = readDmRef.current;
    if (command.journal.status === "unavailable") return;
    acknowledging.current = readKey;
    void (async () => {
      try {
        let prior =
          command.journal.status === "saved" ? command.journal.value : null;
        if (prior?.state === "unresolved") {
          prior = await settleWith(command, {
            type: "recover",
            expected: prior,
          });
          if (!prior || prior.state === "unresolved") {
            if (acknowledged.current === readKey) acknowledged.current = "";
            return;
          }
        }
        const result = await settleWith(command, {
          type: "submit",
          expected: prior,
          draft: {
            kind: "read",
            input: {
              requestId: crypto.randomUUID(),
              conversationId,
              messageIds: unseen,
            },
          },
        });
        if (result?.state === "accepted") {
          acknowledged.current = readKey;
        } else if (acknowledged.current === readKey) {
          acknowledged.current = "";
        }
      } finally {
        if (acknowledging.current === readKey) acknowledging.current = "";
      }
    })();
  }, [
    conversationId,
    person?.unread,
    readKey,
    unseen,
    readDm.journal.status,
    status.dataUpdatedAt,
  ]);

  /** Sends one social intent through its slot, settling an earlier unanswered one first. */
  const execute = async (
    command: ReturnType<typeof useSocialCommand>,
    intent: SocialIntent,
  ): Promise<
    | { status: "settled"; journal: SocialJournal }
    | { status: "failed"; outcome: Outcome }
  > => {
    if (command.journal.status === "unavailable")
      return { status: "failed", outcome: failed(COULDNT) };
    let prior =
      command.journal.status === "saved" ? command.journal.value : null;
    if (prior?.state === "unresolved") {
      prior = await settleWith(command, { type: "recover", expected: prior });
      if (!prior || prior.state === "unresolved")
        return { status: "failed", outcome: failed(UNCONFIRMED) };
    }
    const result = await settleWith(command, {
      type: "submit",
      expected: prior,
      draft: intent,
    });
    if (!result || result.state === "unresolved")
      return { status: "failed", outcome: failed(UNCONFIRMED) };
    return { status: "settled", journal: result };
  };
  const run = async (
    command: ReturnType<typeof useSocialCommand>,
    intent: SocialIntent,
  ): Promise<Outcome> => {
    const result = await execute(command, intent);
    if (result.status === "failed") return result.outcome;
    return result.journal.state === "accepted"
      ? succeeded(undefined)
      : failed(COULDNT);
  };
  const act = async (id: string, action: PersonAction): Promise<Outcome> => {
    if (!id) return failed(COULDNT);
    const requestId = crypto.randomUUID();
    const isBlock = action === "block" || action === "unblock";
    const intent: SocialIntent = isBlock
      ? {
          kind: "social",
          input: {
            kind: "block",
            command: {
              requestId,
              otherAccountId: id,
              blocked: action === "block",
            },
          },
        }
      : {
          kind: "social",
          input: {
            kind: "friendship",
            command: {
              requestId,
              otherAccountId: id,
              // Declining, cancelling and removing all end the friendship record.
              action:
                action === "add"
                  ? "request"
                  : action === "accept"
                    ? "accept"
                    : "remove",
            },
          },
        };
    const settleAccept = async (outcome: Outcome): Promise<Outcome> => {
      if (action !== "accept" || outcome.status === "success") return outcome;
      // Reconcile stale 409 "no incoming request to accept" if already accepted or withdrawn.
      const [refreshedThreads, refreshedStatus] = await Promise.all([
        threads.refetch(),
        id === personId ? status.refetch() : Promise.resolve(null),
      ]);
      const freshPerson =
        refreshedStatus?.data?.person?.id === id
          ? refreshedStatus.data.person
          : (refreshedThreads.data?.pages ?? [])
              .flatMap((page) => page.items)
              .find((item) => item.id === id);
      if (freshPerson?.relationship === "friend") {
        return succeeded(undefined);
      }
      return outcome;
    };
    if (id === personId) {
      return settleAccept(await run(isBlock ? block : friendship, intent));
    }
    const result = await runSlot(
      { kind: isBlock ? "block" : "friendship", targetId: id },
      intent,
    );
    if (!result || result.state === "unresolved") return failed(UNCONFIRMED);
    return settleAccept(
      result.state === "accepted" ? succeeded(undefined) : failed(COULDNT),
    );
  };

  const activePersonIdRef = useRef(personId);
  activePersonIdRef.current = personId;
  const setDeliveryIfActive = (
    forPersonId: string,
    next: Delivery,
  ) => {
    if (activePersonIdRef.current === forPersonId) setDelivery(next);
  };
  useEffect(() => {
    if (
      sendDm.journal.status === "saved" &&
      sendDm.journal.value.state === "unresolved"
    ) {
      const sent = sendDm.journal.value.command.intent;
      if (sent.kind === "social" && sent.input.kind === "send_dm") {
        const pendingBody = sent.input.command.body;
        const alreadyDelivered = events
          .slice(-10)
          .some((ev) => ev.kind === "message" && ev.isMine && ev.body === pendingBody);
        if (alreadyDelivered) {
          sendDm.clearStale();
          void draftClearSentRef.current(pendingBody, sent.input.command.conversationId);
          if (personId) {
            setLocalDrafts((current) =>
              current[personId]?.trim() === pendingBody
                ? { ...current, [personId]: "" }
                : current,
            );
          }
          setDelivery({ state: "idle" });
          return;
        }
      }
      setDelivery((current) =>
        current.state === "idle"
          ? { state: "unconfirmed", isChecking: false }
          : current,
      );
    }
  }, [sendDm, events, personId]);

  // Carry an unsent pre-conversation local draft into the durable conversation
  // draft if the other player sends the first message while the user is typing.
  const draftChangeRef = useRef(draft.change);
  draftChangeRef.current = draft.change;
  const draftClearSentRef = useRef(draft.clearSent);
  draftClearSentRef.current = draft.clearSent;
  const draftTextRef = useRef(draft.text);
  draftTextRef.current = draft.text;
  useEffect(() => {
    if (!personId || !conversationId) return;
    const pendingLocal = localDrafts[personId];
    if (!pendingLocal) return;
    if (!draftTextRef.current) {
      draftChangeRef.current(pendingLocal);
    }
    setLocalDrafts((current) => {
      if (!current[personId]) return current;
      const next = { ...current };
      delete next[personId];
      return next;
    });
  }, [personId, conversationId, localDrafts]);

  const text = conversationId
    ? draft.text || (localDrafts[personId ?? ""] ?? "")
    : (localDrafts[personId ?? ""] ?? "");
  const send = () => {
    if (!person || !personId || !canSend(text) || !person.canContact) return;
    if (delivery.state === "sending" || delivery.state === "unconfirmed")
      return;
    const sendingFor = personId;
    const rawDraft = text;
    const body = text.trim();
    if (!body) return;
    setDelivery({ state: "sending" });
    void (async () => {
      let target = conversationId;
      const openedFresh = target === null;
      if (!target) {
        // A first message opens the conversation, then is sent into it.
        const opened = await execute(openDm, {
          kind: "social",
          input: {
            kind: "open_dm",
            command: {
              requestId: crypto.randomUUID(),
              otherAccountId: sendingFor,
            },
          },
        });
        target =
          opened.status === "settled" && opened.journal.state === "accepted"
            ? opened.journal.ack.resourceId
            : null;
        if (!target) {
          setDeliveryIfActive(sendingFor, {
            state: "rejected",
            message: SEND_REFUSED,
          });
          return;
        }
        // Refresh conversation list so the effect above carries the local draft
        // into the newly opened conversation if the send is rejected or unconfirmed.
        await status.refetch();
      }
      const sendIntent: SocialIntent = {
        kind: "social",
        input: {
          kind: "send_dm",
          command: {
            requestId: crypto.randomUUID(),
            conversationId: target,
            body,
          },
        },
      };
      let result: SocialJournal | null;
      if (openedFresh) {
        result = await runSlot(
          { kind: "send_dm", targetId: target },
          sendIntent,
        );
      } else {
        const executed = await execute(sendDm, sendIntent);
        result = executed.status === "settled" ? executed.journal : null;
      }
      if (result?.state === "accepted") {
        // Only the exact text that was sent is cleared; a newer edit stays.
        // Use the live ref and resolved conversation id so a fresh open_dm
        // transition or conversation switch never invokes a stale null-cell closure.
        void draftClearSentRef.current(rawDraft, target);
        setLocalDrafts((current) =>
          current[sendingFor] === rawDraft
            ? { ...current, [sendingFor]: "" }
            : current,
        );
        setDeliveryIfActive(sendingFor, { state: "idle" });
      } else if (result?.state === "rejected") {
        setDeliveryIfActive(sendingFor, {
          state: "rejected",
          message: SEND_REFUSED,
        });
      } else {
        setDeliveryIfActive(sendingFor, {
          state: "unconfirmed",
          isChecking: false,
        });
      }
    })();
  };
  const checkDelivery = () => {
    const checkingFor = personId;
    const prior =
      sendDm.journal.status === "saved" ? sendDm.journal.value : null;
    if (!checkingFor || !prior || prior.state !== "unresolved")
      return setDelivery({ state: "idle" });
    setDelivery({ state: "unconfirmed", isChecking: true });
    void (async () => {
      const sent = prior.command.intent;
      const sentBody =
        sent.kind === "social" && sent.input.kind === "send_dm"
          ? sent.input.command.body
          : null;
      const sentConv =
        sent.kind === "social" && sent.input.kind === "send_dm"
          ? sent.input.command.conversationId
          : null;
      // First check whether the message is already present in the live thread
      // so we unlock immediately without risking duplicate delivery.
      const freshMessages = await messages.refetch().catch(() => null);
      const alreadyInThread =
        sentBody !== null &&
        (freshMessages?.data?.pages ?? [])
          .flatMap((page) => page.items)
          .slice(-10)
          .some((msg) => msg.senderId === owner?.accountId && msg.body === sentBody);
      if (alreadyInThread) {
        sendDm.clearStale();
        void draftClearSentRef.current(sentBody, sentConv ?? undefined);
        setLocalDrafts((current) =>
          current[checkingFor]?.trim() === sentBody
            ? { ...current, [checkingFor]: "" }
            : current,
        );
        setDeliveryIfActive(checkingFor, { state: "idle" });
        return;
      }
      const result = await settleWith(sendDm, {
        type: "recover",
        expected: prior,
      });
      if (result?.state === "accepted") {
        if (sentBody !== null) {
          void draftClearSentRef.current(sentBody, sentConv ?? undefined);
          setLocalDrafts((current) =>
            current[checkingFor]?.trim() === sentBody
              ? { ...current, [checkingFor]: "" }
              : current,
          );
        }
        setDeliveryIfActive(checkingFor, { state: "idle" });
      } else if (result?.state === "rejected") {
        setDeliveryIfActive(checkingFor, {
          state: "rejected",
          message: SEND_REFUSED,
        });
      } else {
        // Recovery confirmed no server receipt and the message is not in the thread:
        // clear the stuck journal entry so the thread is never permanently locked.
        sendDm.clearStale();
        setDeliveryIfActive(checkingFor, {
          state: "rejected",
          message: "Message wasn’t confirmed — you can try sending again.",
        });
      }
    })();
  };

  const activeLatestMessageBody = useMemo(() => {
    if (!conversationId) return null;
    for (let i = events.length - 1; i >= 0; i--) {
      const ev = events[i];
      if (ev && ev.kind === "message") return ev.body;
    }
    return null;
  }, [conversationId, events]);

  const syncedPeople = useMemo(
    () =>
      conversationId && activeLatestMessageBody !== null
        ? people.map((p) =>
            p.id === personId && p.relationship === "friend"
              ? { ...p, preview: activeLatestMessageBody }
              : p,
          )
        : people,
    [people, conversationId, activeLatestMessageBody, personId],
  );
  if (!owner) {
    if (state.status === "signed_out") return { status: "signed-out" };
    if (state.status === "ready" && state.session.state === "needs_registration")
      return { status: "unregistered" };
    if (state.status === "unavailable" || state.status === "rejected")
      return { status: "unavailable" };
    return { status: "loading" };
  }
  if (threads.isPending) return { status: "loading" };
  if (threads.isError && syncedPeople.length === 0) return { status: "unavailable" };
  const friends = syncedPeople.filter(
    (p) => p.relationship === "friend" && !p.isBlocked,
  );
  const requests = syncedPeople.filter(
    (p) =>
      p.isBlocked ||
      (p.relationship !== "friend" &&
        (p.relationship !== "none" ||
          p.preview !== null ||
          personHasConversation.has(p.id))),
  );
  return {
    status: "ready",
    friends,
    requests,
    attention: requests.filter(
      (p) => !p.isBlocked && (p.relationship === "incoming" || p.unread > 0),
    ).length,
    failure: threads.isError && !dismissed ? "Couldn’t load everyone." : null,
    dismissFailure: () => setDismissed(true),
    thread: person
      ? {
          person,
          state:
            conversationId === null
              ? "ready"
              : messages.isPending
                ? "loading"
                : messages.isError && events.length === 0
                  ? "failed"
                  : "ready",
          events,
          hasOlder: !!messages.hasNextPage,
          loadOlder: () => void messages.fetchNextPage(),
        }
      : null,
    search: {
      query,
      setQuery,
      state:
        trimmed.length < 3
          ? "idle"
          : debouncedQuery.length < 3 ||
              (directory.isPending && directory.fetchStatus === "fetching")
            ? "searching"
            : directory.isError && !directory.data
              ? "failed"
              : "ready",
      results:
        trimmed.length < 3
          ? []
          : rawDirectorySummaries.map((summary) => personFrom(summary)),
      retry: () => {
        void directory.refetch();
      },
    },
    draft: text,
    setDraft: (next) => {
      if (delivery.state === "rejected") setDelivery({ state: "idle" });
      if (conversationId) draft.change(next);
      else if (personId)
        setLocalDrafts((current) => ({ ...current, [personId]: next }));
    },
    delivery,
    send,
    checkDelivery,
    act,
    respond: null,
    currentUsername: reactionsController.currentUsername,
    toggleReaction:
      reactionsController.canReact && !person?.isBlocked
        ? (messageId, emoji) => {
            void reactionsController.toggleReaction(
              messageId,
              emoji,
              serverMessageReactionsById.get(messageId),
            );
          }
        : undefined,
  };
}
