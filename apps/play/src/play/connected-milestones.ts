import { useCallback, useMemo } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { friendlyErrorMessage, friendlyFailMessage } from "../lib/friendly-errors";
import type {
  AbandonMilestoneResponse,
  LeagueMilestonesPayload,
  StartMilestoneResponse,
} from "../data/application-api";

export type MilestonesQueryState =
  | { readonly status: "idle" | "loading" | "unavailable" }
  | { readonly status: "ready"; readonly data: LeagueMilestonesPayload };

/**
 * Server-authoritative League Milestones state for the signed-in account.
 * Reads `/v1/league/milestones` and routes start/abandon mutations directly
 * through Postgres-enforced RPCs with atomic coin buy-in and step payouts.
 */
export function useConnectedMilestones(): {
  readonly state: MilestonesQueryState;
  readonly startMilestone: (offerId: string) => Promise<StartMilestoneResponse>;
  readonly isStarting: boolean;
  readonly abandonMilestone: (
    milestoneId: string,
  ) => Promise<AbandonMilestoneResponse>;
  readonly isAbandoning: boolean;
} {
  const queryClient = useQueryClient();
  const { state, services } = useAccount();
  const session = state.status === "ready" ? state.session : null;
  const owner = useMemo(
    () =>
      session?.accountId ? { ...session, accountId: session.accountId } : null,
    [session],
  );

  const queryKey = useMemo(
    () => ["league-milestones", owner?.accountId, owner?.sessionId] as const,
    [owner?.accountId, owner?.sessionId],
  );

  const query = useQuery({
    queryKey,
    enabled: !!owner && !!services,
    queryFn: async ({ signal }) => {
      if (!owner || !services) throw new Error("Account required.");
      const res = await services.api.leagueMilestones(
        await ownerBearer(services, owner),
        signal,
      );
      if (res.status !== "success") {
        throw new Error("Milestones unavailable.");
      }
      return res.data;
    },
  });

  const startMutation = useMutation({
    mutationFn: async (offerId: string) => {
      if (!owner || !services) {
        throw new Error("Sign in to start a milestone.");
      }
      const res = await services.api.startMilestone(
        await ownerBearer(services, owner),
        { offerId, requestId: crypto.randomUUID() },
      );
      if (res.status !== "success") {
        if (res.status === "fail") {
          const reason =
            res.data.coins === "insufficient"
              ? "Insufficient balance."
              : res.data.slots === "full"
                ? "You already have 2 active milestones."
                : res.data.offer === "already_started"
                  ? "This milestone was already started today."
                  : friendlyFailMessage(res.data, "Couldn’t start milestone.");
          throw new Error(reason);
        }
        throw new Error(
          friendlyErrorMessage(res.message, "Couldn’t start milestone."),
        );
      }
      return res.data;
    },
    onSuccess: async (data) => {
      queryClient.setQueryData(queryKey, data.milestones);
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["account-summary"] }),
        queryClient.invalidateQueries({ queryKey: ["economy-inventory"] }),
      ]);
    },
  });

  const abandonMutation = useMutation({
    mutationFn: async (milestoneId: string) => {
      if (!owner || !services) {
        throw new Error("Sign in to abandon a milestone.");
      }
      const res = await services.api.abandonMilestone(
        await ownerBearer(services, owner),
        milestoneId,
        { requestId: crypto.randomUUID() },
      );
      if (res.status !== "success") {
        throw new Error(
          res.status === "fail"
            ? friendlyFailMessage(res.data, "Couldn’t abandon milestone.")
            : friendlyErrorMessage(res.message, "Couldn’t abandon milestone."),
        );
      }
      return res.data;
    },
    onSuccess: (data) => {
      queryClient.setQueryData(queryKey, data.milestones);
    },
  });

  const startMilestone = useCallback(
    (offerId: string) => startMutation.mutateAsync(offerId),
    [startMutation],
  );

  const abandonMilestone = useCallback(
    (milestoneId: string) => abandonMutation.mutateAsync(milestoneId),
    [abandonMutation],
  );

  const queryState: MilestonesQueryState =
    !owner || !services
      ? { status: "idle" }
      : query.isPending
        ? { status: "loading" }
        : query.data
          ? { status: "ready", data: query.data }
          : { status: "unavailable" };

  return {
    state: queryState,
    startMilestone,
    isStarting: startMutation.isPending,
    abandonMilestone,
    isAbandoning: abandonMutation.isPending,
  };
}
