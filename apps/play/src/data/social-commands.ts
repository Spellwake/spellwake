import { useCallback, useMemo } from "react";
import { atom, useAtomValue, useStore } from "jotai";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useAccount } from "../auth/AccountProvider";
import {
  createSocialJournal,
  socialIntentSchema,
  socialIntentSlot,
  type SocialIntent,
  type SocialSlot,
} from "./social-journal";
import { recoverSocialIntent, type SocialJournal } from "./social-recovery";
import type { DurableState } from "./durable-cell";
import { intentMutationFeedback } from "./intent-feedback";

const emptyJournalAtom = atom<DurableState<SocialJournal>>({ status: "empty" });

async function refreshSocialQueries(
  queries: ReturnType<typeof useQueryClient>,
  owner: { accountId: string; sessionId: string },
  origin: string,
  intent: SocialIntent,
): Promise<void> {
  // Read acknowledgments change counts, never history. Canceling a concurrent
  // history page load here would discard the user's Earlier messages action.
  const families =
    intent.kind === "read"
      ? ["social-directory", "social-threads", "social-status"]
      : [
          "social-directory",
          "social-threads",
          "direct-messages",
          "social-status",
        ];
  const invalidations = families.map((family) =>
    queries.invalidateQueries({
      queryKey: [family, owner.accountId, origin],
    }),
  );
  if (intent.kind !== "read") {
    invalidations.push(
      queries.invalidateQueries({
        queryKey: ["dm-preview", owner.accountId],
      }),
    );
  }
  if (
    intent.kind === "read" ||
    (intent.kind === "social" && intent.input.kind === "friendship")
  ) {
    invalidations.push(
      queries.invalidateQueries({
        queryKey: ["updates", owner.accountId, owner.sessionId],
      }),
    );
  }
  await Promise.all(invalidations);
}

/** Mutation observations belong to one slot and immutable attempt, never the next selected peer. */
export function socialMutationFeedback(
  input: Parameters<typeof recoverSocialIntent>[0] | undefined,
  slot: SocialSlot | null,
  journal: DurableState<SocialJournal>,
  pending: boolean,
  error: Error | null,
): { isPending: boolean; error: Error | null } {
  return intentMutationFeedback(
    input?.type === "submit" ? input.draft : input?.expected.command.intent,
    slot,
    journal,
    pending,
    error,
    socialIntentSchema,
    socialIntentSlot,
  );
}

/** Runs one social intent against an explicit slot created mid-action (such as a first DM). */
export function useSocialSlotCommand() {
  const { state, services, isCurrentSession } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  const atoms = useStore();
  const queries = useQueryClient();
  return useCallback(
    async (
      slot: SocialSlot,
      intent: SocialIntent,
    ): Promise<SocialJournal | null> => {
      if (!owner || !services) return null;
      try {
        const cell = createSocialJournal(
          services.api.origin,
          owner.accountId,
          owner.subjectId,
          slot,
          () => window.localStorage,
        );
        const current = atoms.get(cell.stateAtom);
        if (current.status === "unavailable") return null;
        let expected = current.status === "saved" ? current.value : null;
        const options = {
          journal: cell,
          owner,
          services,
          act: (
            action: Parameters<
              Parameters<typeof recoverSocialIntent>[1]["act"]
            >[0],
          ) => atoms.set(cell.actionAtom, action),
          isCurrent: () => isCurrentSession(owner),
          refresh: () =>
            refreshSocialQueries(queries, owner, services.api.origin, intent),
        };
        if (expected?.state === "unresolved") {
          expected = await recoverSocialIntent(
            { type: "recover", expected },
            options,
          );
          if (expected.state === "unresolved") return expected;
        }
        return await recoverSocialIntent(
          { type: "submit", expected, draft: intent },
          options,
        );
      } catch {
        console.warn("social_command code=outcome_unconfirmed");
        return null;
      }
    },
    [owner, services, atoms, queries, isCurrentSession],
  );
}

/** One immutable operation slot; saved commands are recovered only by an explicit action. */
export function useSocialCommand(slot: SocialSlot | null) {
  const { state, services, isCurrentSession } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  const atoms = useStore();
  const queries = useQueryClient();
  const cell = useMemo(
    () =>
      owner && services && slot
        ? createSocialJournal(
            services.api.origin,
            owner.accountId,
            owner.subjectId,
            slot,
            () => window.localStorage,
          )
        : null,
    [services, owner?.accountId, owner?.subjectId, slot?.kind, slot?.targetId],
  );
  const journal = useAtomValue<DurableState<SocialJournal>>(
    cell?.stateAtom ?? emptyJournalAtom,
  );
  const run = useMutation({
    mutationFn: async (input: Parameters<typeof recoverSocialIntent>[0]) => {
      if (!owner || !services || !cell)
        throw new Error("Choose a player first.");
      return recoverSocialIntent(input, {
        journal: cell,
        owner,
        services,
        act: (action) => atoms.set(cell.actionAtom, action),
        isCurrent: () => isCurrentSession(owner),
        refresh: async () => {
          const intent =
            input.type === "submit"
              ? input.draft
              : input.expected.command.intent;
          await refreshSocialQueries(
            queries,
            owner,
            services.api.origin,
            intent,
          );
        },
      });
    },
    onError: () => console.warn("social_command code=outcome_unconfirmed"),
  });
  const feedback = useMemo(
    () =>
      socialMutationFeedback(
        run.variables,
        cell?.slot ?? null,
        journal,
        run.isPending,
        run.error,
      ),
    [run.variables, cell, journal, run.isPending, run.error],
  );
  const clearStale = useCallback(() => {
    if (!cell) return;
    try {
      window.localStorage.removeItem(cell.key);
    } catch {
      // Ignore storage access errors.
    }
    atoms.set(cell.actionAtom, { type: "refresh" });
  }, [cell, atoms]);
  return { journal, clearStale, run: { mutate: run.mutate, ...feedback } };
}
